use std::{collections::HashSet, io::BufRead};

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, ListId, Name, NameKind,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::{MAX_ENTRIES, countries, regid};

const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 64 * 1024;
const MAX_PER_ENTRY: usize = 1_000;

/// Hosts shared by many unrelated users. A profile page there names the platform, not the
/// designated party, and a domain identifier would match all of the platform's mail.
pub(crate) const SHARED_HOSTS: &[&str] = &[
    "archive.org",
    "facebook.com",
    "fb.com",
    "github.com",
    "google.com",
    "instagram.com",
    "linkedin.com",
    "medium.com",
    "ok.ru",
    "sites.google.com",
    "t.me",
    "telegram.me",
    "telegram.org",
    "tiktok.com",
    "twitter.com",
    "vk.com",
    "vkontakte.ru",
    "wa.me",
    "web.archive.org",
    "whatsapp.com",
    "x.com",
    "youtu.be",
    "youtube.com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Designations,
    DateGenerated,
    Designation,
    DateDesignated,
    BusinessRegistrationNumber,
    UniqueId,
    Names,
    Name,
    NamePart(usize),
    NameType,
    AliasStrength,
    NonLatinName,
    RegimeName,
    IndividualEntityShip,
    EmailAddress,
    Website,
    ImoNumber,
    Nationality,
    AddressCountry,
    Flag,
    Other,
}

impl Tag {
    fn of(name: &str) -> Tag {
        match name {
            "Designations" => Tag::Designations,
            "DateGenerated" => Tag::DateGenerated,
            "Designation" => Tag::Designation,
            "UniqueID" => Tag::UniqueId,
            "DateDesignated" => Tag::DateDesignated,
            "BusinessRegistrationNumber" => Tag::BusinessRegistrationNumber,
            "Names" => Tag::Names,
            "Name" => Tag::Name,
            "Name1" => Tag::NamePart(0),
            "Name2" => Tag::NamePart(1),
            "Name3" => Tag::NamePart(2),
            "Name4" => Tag::NamePart(3),
            "Name5" => Tag::NamePart(4),
            "Name6" => Tag::NamePart(5),
            "NameType" => Tag::NameType,
            "AliasStrength" => Tag::AliasStrength,
            "NameNonLatinScript" => Tag::NonLatinName,
            "RegimeName" => Tag::RegimeName,
            "IndividualEntityShip" => Tag::IndividualEntityShip,
            "EmailAddress" => Tag::EmailAddress,
            "Website" => Tag::Website,
            "IMONumber" => Tag::ImoNumber,
            "Nationality" => Tag::Nationality,
            "AddressCountry" => Tag::AddressCountry,
            "CurrentBelievedFlagOfShip" => Tag::Flag,
            _ => Tag::Other,
        }
    }

    fn captures_text(self) -> bool {
        !matches!(
            self,
            Tag::Designations | Tag::Designation | Tag::Names | Tag::Name | Tag::Other
        )
    }
}

#[derive(Default)]
struct Record {
    id: Option<String>,
    kind: Option<EntityKind>,
    names: Vec<Name>,
    parts: [String; 6],
    name_type: String,
    strength: String,
    emails: Vec<String>,
    websites: Vec<String>,
    imos: Vec<String>,
    registrations: Vec<String>,
    since: Option<String>,
    countries: Vec<CountryCode>,
    programs: Vec<String>,
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    stack: Vec<Tag>,
    capturing: bool,
    text: String,
    record: Option<Record>,
    seen: HashSet<String>,
    root_seen: bool,
    root_closed: bool,
}

pub(crate) fn parse(
    list: &ListId,
    input: &mut dyn BufRead,
    sink: &mut Sink<'_>,
) -> Result<Publication, SourceError> {
    let mut reader = Reader::from_reader(input);
    reader.config_mut().check_end_names = true;
    let mut parser = Parser {
        list,
        sink,
        publication: Publication::default(),
        stack: Vec::new(),
        capturing: false,
        text: String::new(),
        record: None,
        seen: HashSet::new(),
        root_seen: false,
        root_closed: false,
    };
    let mut buf = Vec::new();
    loop {
        let event = reader.read_event_into(&mut buf).map_err(|e| match e {
            quick_xml::Error::Io(io) => SourceError::Read(io.kind().to_string()),
            other => {
                SourceError::Malformed(format!("at byte {}: {other}", reader.error_position()))
            }
        })?;
        match event {
            Event::Start(e) => parser.start(&e)?,
            Event::Empty(e) => {
                parser.start(&e)?;
                parser.end()?;
            }
            Event::End(_) => parser.end()?,
            Event::Text(t) => parser.push_text(&t.xml10_content()),
            Event::CData(t) => parser.push_text(&t.xml10_content()),
            Event::GeneralRef(r) => {
                let resolved = match r.resolve_char_ref() {
                    Ok(Some(c)) => c.to_string(),
                    Ok(None) => quick_xml::escape::resolve_predefined_entity(&r)
                        .ok_or_else(|| {
                            SourceError::Malformed(format!(
                                "at byte {}: unknown entity",
                                reader.buffer_position()
                            ))
                        })?
                        .to_string(),
                    Err(_) => {
                        return Err(SourceError::Malformed(format!(
                            "at byte {}: bad character reference",
                            reader.buffer_position()
                        )));
                    }
                };
                parser.push_text(&resolved);
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !parser.root_closed {
        return Err(SourceError::Malformed(if parser.root_seen {
            "cut short before </Designations>".into()
        } else {
            "no <Designations> root".into()
        }));
    }
    Ok(parser.publication)
}

/// `DD/MM/YYYY` as the UK list writes it, or `YYYY-MM-DD`, to `YYYY-MM-DD`.
fn date(text: &str) -> Option<String> {
    let text = text.trim();
    let (y, m, d) = if let Some((d, rest)) = text.split_once('/') {
        let (m, y) = rest.split_once('/')?;
        (y, m, d)
    } else {
        let mut it = text.get(..10)?.splitn(3, '-');
        (it.next()?, it.next()?, it.next()?)
    };
    let digits =
        |s: &str, n: usize| s.len() <= n && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if y.len() != 4 || !digits(y, 4) || !digits(m, 2) || !digits(d, 2) {
        return None;
    }
    let (y, m, d): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// Splits one email or website field into identifiers.
///
/// Values are separated by `,`, `;`, `|` and whitespace and lose surrounding brackets and quotes;
/// words without `.` or `@` (such as `and` or `Official web site:`) are ignored. A value with `@`
/// and no `/` is an email address, anything else a website, whichever field it sits in. A value the publisher broke with a stray space, such as
/// `info@example example.org`, fails as a whole: its failing head is counted once and the dotted
/// fragment after it is dropped with it, so the fragment never becomes a domain of its own.
pub(crate) fn contacts(raw: &str, out: &mut Vec<Identifier>, skipped: &mut u64) {
    for chunk in raw.split([',', ';', '|']) {
        let tokens: Vec<&str> = chunk.split_whitespace().collect();
        let mut i = 0;
        while i < tokens.len() {
            let token = tokens[i].trim_matches(|c: char| "()[]{}\"'«»“”".contains(c));
            i += 1;
            if !token.contains(['.', '@']) {
                continue;
            }
            match contact(token) {
                Some(id) => {
                    if out.len() < MAX_PER_ENTRY {
                        out.push(id);
                    }
                }
                None => {
                    *skipped += 1;
                    if tokens.get(i).is_some_and(|next| continues(next)) {
                        i += 1;
                    }
                }
            }
        }
    }
}

fn continues(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    token.contains('.')
        && !token.contains('@')
        && !lower.contains("://")
        && !lower.starts_with("http:")
        && !lower.starts_with("https:")
        && !lower.starts_with("www.")
}

fn contact(token: &str) -> Option<Identifier> {
    if token.contains('@') && !token.contains('/') {
        return Identifier::email(token).ok();
    }
    let id = Identifier::domain(token).ok()?;
    let value = id.value();
    let bare_www = value.starts_with("www.") && value.matches('.').count() == 1;
    (!bare_www && !SHARED_HOSTS.contains(&value)).then_some(id)
}

impl Parser<'_, '_> {
    fn push_text(&mut self, s: &str) {
        if self.capturing && self.text.len() + s.len() <= MAX_TEXT {
            self.text.push_str(s);
        }
    }

    fn take_text(&mut self) -> String {
        self.capturing = false;
        std::mem::take(&mut self.text).trim().to_string()
    }

    fn start(&mut self, e: &BytesStart) -> Result<(), SourceError> {
        let tag = Tag::of(e.local_name().as_ref());
        if self.stack.is_empty() {
            if self.root_seen || tag != Tag::Designations {
                return Err(SourceError::Malformed("no <Designations> root".into()));
            }
            self.root_seen = true;
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err(SourceError::Malformed("nesting too deep".into()));
        }
        let parent = self.stack.last().copied();
        self.stack.push(tag);
        if tag.captures_text() {
            self.capturing = true;
            self.text.clear();
        }
        match tag {
            Tag::Designation if parent == Some(Tag::Designations) => {
                self.record = Some(Record::default());
            }
            Tag::Name if parent == Some(Tag::Names) => {
                if let Some(r) = self.record.as_mut() {
                    r.parts = Default::default();
                    r.name_type.clear();
                    r.strength.clear();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), SourceError> {
        let Some(tag) = self.stack.pop() else {
            return Err(SourceError::Malformed("unbalanced end tag".into()));
        };
        let parent = self.stack.last().copied();
        let text = if tag.captures_text() {
            self.take_text()
        } else {
            String::new()
        };
        if tag == Tag::Designations {
            self.root_closed = true;
            return Ok(());
        }
        if tag == Tag::DateGenerated && parent == Some(Tag::Designations) {
            self.publication.published = date(&text);
            return Ok(());
        }
        if tag == Tag::Designation && parent == Some(Tag::Designations) {
            return self.finish();
        }
        let Some(r) = self.record.as_mut() else {
            return Ok(());
        };
        let push = |v: &mut Vec<String>, text: String| {
            if v.len() < MAX_PER_ENTRY && !text.is_empty() {
                v.push(text);
            }
        };
        match tag {
            Tag::UniqueId if parent == Some(Tag::Designation) => r.id = Some(text),
            Tag::DateDesignated if parent == Some(Tag::Designation) => r.since = date(&text),
            Tag::BusinessRegistrationNumber => push(&mut r.registrations, text),
            Tag::IndividualEntityShip if parent == Some(Tag::Designation) => {
                r.kind = Some(match text.to_ascii_lowercase().as_str() {
                    "individual" => EntityKind::Person,
                    "entity" => EntityKind::Organization,
                    "ship" => EntityKind::Vessel,
                    _ => EntityKind::Unknown,
                });
            }
            Tag::RegimeName if parent == Some(Tag::Designation) => push(&mut r.programs, text),
            Tag::NamePart(i) if parent == Some(Tag::Name) => r.parts[i] = text,
            Tag::NameType if parent == Some(Tag::Name) => r.name_type = text,
            Tag::AliasStrength if parent == Some(Tag::Name) => r.strength = text,
            Tag::Name if parent == Some(Tag::Names) => {
                let kind = match r.name_type.to_ascii_lowercase().as_str() {
                    "primary name" => NameKind::Primary,
                    "alias" if r.strength.to_ascii_lowercase().starts_with("low") => NameKind::Weak,
                    _ => NameKind::Alias,
                };
                let full = r
                    .parts
                    .iter()
                    .filter(|p| !p.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                if r.names.len() < MAX_PER_ENTRY
                    && let Ok(name) = Name::new(&full, kind)
                {
                    r.names.push(name);
                }
            }
            Tag::NonLatinName => {
                if r.names.len() < MAX_PER_ENTRY
                    && let Ok(name) = Name::new(&text, NameKind::Alias)
                {
                    r.names.push(name);
                }
            }
            Tag::EmailAddress => push(&mut r.emails, text),
            Tag::Website => push(&mut r.websites, text),
            Tag::ImoNumber => push(&mut r.imos, text),
            Tag::Nationality | Tag::AddressCountry | Tag::Flag => {
                if let Some(code) = countries::code(&text)
                    && r.countries.len() < MAX_PER_ENTRY
                {
                    r.countries.push(code);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), SourceError> {
        let Some(r) = self.record.take() else {
            return Ok(());
        };
        let id =
            r.id.as_deref()
                .and_then(|id| EntryId::new(self.list.clone(), id).ok());
        let Some(id) = id else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let mut entry = Entry::new(
            id,
            Category::Sanction,
            r.kind.unwrap_or(EntityKind::Unknown),
        );
        entry.names = r.names;
        let skipped = &mut self.publication.skipped_identifiers;
        for raw in &r.emails {
            contacts(raw, &mut entry.identifiers, skipped);
        }
        for raw in &r.websites {
            contacts(raw, &mut entry.identifiers, skipped);
        }
        for raw in &r.imos {
            match Identifier::imo(raw) {
                Ok(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
                Ok(_) => {}
                Err(_) => *skipped += 1,
            }
        }
        for raw in &r.registrations {
            regid::business_numbers(
                raw,
                &r.countries,
                &mut entry.identifiers,
                skipped,
                MAX_PER_ENTRY,
            );
        }
        entry.countries = r.countries;
        entry.programs = r.programs;
        entry.since = r.since;
        if entry.names.is_empty() && entry.identifiers.is_empty() {
            self.publication.skipped_records += 1;
            return Ok(());
        }
        if !self.seen.insert(entry.id.local().to_string()) {
            self.publication.skipped_records += 1;
            return Ok(());
        }
        if self.publication.entries >= MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        entry.tidy();
        (self.sink)(entry)?;
        self.publication.entries += 1;
        Ok(())
    }
}
