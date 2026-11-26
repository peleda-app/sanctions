use std::{collections::HashSet, io::BufRead};

use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, IdentifierKind, ListId, Name,
    NameKind, Register, registration_in, russian_number,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::{
    MAX_ENTRIES,
    split::{Contact, candidates, host_is_complete},
};

const MAX_DEPTH: usize = 64;
const MAX_VALUE: usize = 64 * 1024;
const MAX_PER_ENTRY: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Export,
    SanctionEntity,
    SubjectType,
    NameAlias,
    Regulation,
    Citizenship,
    Address,
    ContactInfo,
    Identification,
    Other,
}

impl Tag {
    fn of(name: &str) -> Tag {
        match name {
            "export" => Tag::Export,
            "sanctionEntity" => Tag::SanctionEntity,
            "subjectType" => Tag::SubjectType,
            "nameAlias" => Tag::NameAlias,
            "regulation" => Tag::Regulation,
            "citizenship" => Tag::Citizenship,
            "address" => Tag::Address,
            "contactInfo" => Tag::ContactInfo,
            "identification" => Tag::Identification,
            _ => Tag::Other,
        }
    }
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    stack: Vec<Tag>,
    entry: Option<Entry>,
    unplaced: Vec<String>,
    seen: HashSet<String>,
    in_record: bool,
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
        entry: None,
        unplaced: Vec::new(),
        seen: HashSet::new(),
        in_record: false,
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
        let at = reader.buffer_position();
        match event {
            Event::Start(e) => parser.start(&e, at)?,
            Event::Empty(e) => {
                parser.start(&e, at)?;
                parser.end()?;
            }
            Event::End(_) => parser.end()?,
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(_)) => {}
                Ok(None) => {
                    if quick_xml::escape::resolve_predefined_entity(&r).is_none() {
                        return Err(SourceError::Malformed(format!(
                            "at byte {at}: unknown entity"
                        )));
                    }
                }
                Err(_) => {
                    return Err(SourceError::Malformed(format!(
                        "at byte {at}: bad character reference"
                    )));
                }
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !parser.root_closed {
        return Err(SourceError::Malformed(if parser.root_seen {
            "cut short before </export>".into()
        } else {
            "no <export> root".into()
        }));
    }
    Ok(parser.publication)
}

fn attr(e: &BytesStart, name: &str, at: u64) -> Result<Option<String>, SourceError> {
    let bad = || SourceError::Malformed(format!("at byte {at}: bad attribute {name}"));
    let Some(a) = e.try_get_attribute(name).map_err(|_| bad())? else {
        return Ok(None);
    };
    let value = a
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(|_| bad())?;
    let mut value = value.trim().to_string();
    if value.len() > MAX_VALUE {
        let mut end = MAX_VALUE;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        value.truncate(end);
    }
    Ok((!value.is_empty()).then_some(value))
}

fn date(text: &str) -> Option<String> {
    let date = published(text)?;
    let month: u32 = date[5..7].parse().ok()?;
    let day: u32 = date[8..10].parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(date)
}

fn published(generation_date: &str) -> Option<String> {
    let date = generation_date.get(..10)?;
    let b = date.as_bytes();
    let shape = b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        _ => c.is_ascii_digit(),
    });
    shape.then(|| date.to_string())
}

impl Parser<'_, '_> {
    fn start(&mut self, e: &BytesStart, at: u64) -> Result<(), SourceError> {
        let tag = Tag::of(e.local_name().as_ref());
        if self.stack.is_empty() {
            if self.root_seen || tag != Tag::Export {
                return Err(SourceError::Malformed("no <export> root".into()));
            }
            self.root_seen = true;
            if let Some(date) = attr(e, "generationDate", at)? {
                self.publication.published = published(&date);
            }
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err(SourceError::Malformed("nesting too deep".into()));
        }
        let depth = self.stack.len();
        let parent = self.stack.last().copied();
        self.stack.push(tag);
        if depth == 1 && tag == Tag::SanctionEntity {
            self.in_record = true;
            self.entry = attr(e, "euReferenceNumber", at)?
                .and_then(|r| EntryId::new(self.list.clone(), &r).ok())
                .map(|id| Entry::new(id, Category::Sanction, EntityKind::Unknown));
            self.unplaced.clear();
            if let Some(entry) = self.entry.as_mut() {
                entry.since = attr(e, "designationDate", at)?.as_deref().and_then(date);
            }
            return Ok(());
        }
        if !self.in_record || depth < 2 {
            return Ok(());
        }
        match (tag, parent) {
            (Tag::SubjectType, Some(Tag::SanctionEntity)) => {
                let kind = match attr(e, "code", at)?.as_deref() {
                    Some("person") => EntityKind::Person,
                    Some("enterprise") => EntityKind::Organization,
                    _ => EntityKind::Unknown,
                };
                if let Some(entry) = self.entry.as_mut() {
                    entry.kind = kind;
                }
            }
            (Tag::NameAlias, Some(Tag::SanctionEntity)) => self.add_name(e, at)?,
            (Tag::Regulation, Some(Tag::SanctionEntity)) => {
                if let Some(programme) = attr(e, "programme", at)?
                    && let Some(entry) = self.entry.as_mut()
                    && entry.programs.len() < MAX_PER_ENTRY
                {
                    entry.programs.push(programme);
                }
            }
            (Tag::Citizenship | Tag::Address, Some(Tag::SanctionEntity)) => {
                if let Some(code) = attr(e, "countryIso2Code", at)?
                    && let Ok(code) = CountryCode::new(&code)
                    && let Some(entry) = self.entry.as_mut()
                    && entry.countries.len() < MAX_PER_ENTRY
                {
                    entry.countries.push(code);
                }
            }
            (Tag::ContactInfo, Some(Tag::Address)) => {
                let contact = match attr(e, "key", at)?.as_deref() {
                    Some("EMAIL") => Contact::Email,
                    Some("WEB") => Contact::Website,
                    _ => return Ok(()),
                };
                if let Some(value) = attr(e, "value", at)? {
                    self.add_contact(&value, contact);
                }
            }
            (Tag::Identification, Some(Tag::SanctionEntity)) => self.add_document(e, at)?,
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), SourceError> {
        let Some(tag) = self.stack.pop() else {
            return Err(SourceError::Malformed("unbalanced end tag".into()));
        };
        match tag {
            Tag::Export if self.stack.is_empty() => self.root_closed = true,
            Tag::SanctionEntity if self.stack.len() == 1 => self.finish_record()?,
            _ => {}
        }
        Ok(())
    }

    fn add_name(&mut self, e: &BytesStart, at: u64) -> Result<(), SourceError> {
        let text = match attr(e, "wholeName", at)? {
            Some(whole) => whole,
            None => {
                let mut parts = Vec::new();
                for part in ["firstName", "middleName", "lastName"] {
                    parts.extend(attr(e, part, at)?);
                }
                parts.join(" ")
            }
        };
        let weak = attr(e, "strong", at)?.as_deref() == Some("false");
        let Some(entry) = self.entry.as_mut() else {
            return Ok(());
        };
        let kind = if weak {
            NameKind::Weak
        } else if entry.names.iter().any(|n| n.kind() == NameKind::Primary) {
            NameKind::Alias
        } else {
            NameKind::Primary
        };
        if entry.names.len() < MAX_PER_ENTRY
            && let Ok(name) = Name::new(&text, kind)
        {
            entry.names.push(name);
        }
        Ok(())
    }

    fn add_contact(&mut self, value: &str, contact: Contact) {
        let Some(entry) = self.entry.as_mut() else {
            return;
        };
        for candidate in candidates(value, contact) {
            let parsed = match contact {
                Contact::Email => Identifier::email(&candidate),
                Contact::Website if host_is_complete(&candidate) => Identifier::domain(&candidate),
                Contact::Website => {
                    self.publication.skipped_identifiers += 1;
                    continue;
                }
            };
            push_identifier(entry, &mut self.publication, parsed.ok());
        }
    }

    fn add_document(&mut self, e: &BytesStart, at: u64) -> Result<(), SourceError> {
        let document = match attr(e, "identificationTypeCode", at)?.as_deref() {
            Some("imo") => Document::Plain(IdentifierKind::Imo),
            Some("swiftbic") => Document::Plain(IdentifierKind::Bic),
            Some("regnumber") => Document::Registration(Some(Register::Company)),
            Some("fiscalcode" | "taxid") => Document::Registration(Some(Register::Tax)),
            Some("other") => Document::Registration(None),
            _ => return Ok(()),
        };
        if attr(e, "knownFalse", at)?.as_deref() == Some("true") {
            return Ok(());
        }
        let number = match attr(e, "number", at)? {
            Some(n) => n,
            None => match attr(e, "latinNumber", at)? {
                Some(n) => n,
                None => return Ok(()),
            },
        };
        let Some(entry) = self.entry.as_mut() else {
            return Ok(());
        };
        let country =
            attr(e, "countryIso2Code", at)?.filter(|c| c != "00" && CountryCode::new(c).is_ok());
        match (document, country) {
            (Document::Plain(kind), _) => push_identifier(
                entry,
                &mut self.publication,
                Identifier::parse(kind, &number).ok(),
            ),
            (Document::Registration(Some(register)), Some(country)) => push_identifier(
                entry,
                &mut self.publication,
                registration_in(&country, register, &number).ok(),
            ),
            (Document::Registration(None), Some(country)) => {
                if country.eq_ignore_ascii_case("RU")
                    && let Some(id) = russian_number(&number)
                {
                    push_identifier(entry, &mut self.publication, Some(id));
                }
            }
            (Document::Registration(_), None) => {
                if self.unplaced.len() < MAX_PER_ENTRY {
                    self.unplaced.push(number);
                }
            }
        }
        Ok(())
    }

    fn finish_record(&mut self) -> Result<(), SourceError> {
        self.in_record = false;
        let unplaced = std::mem::take(&mut self.unplaced);
        let Some(mut entry) = self.entry.take() else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        if entry.countries.iter().any(|c| c.as_str() == "RU") {
            for number in &unplaced {
                if let Some(id) = russian_number(number) {
                    push_identifier(&mut entry, &mut self.publication, Some(id));
                }
            }
        }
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

#[derive(Debug, Clone, Copy)]
enum Document {
    Plain(IdentifierKind),
    Registration(Option<Register>),
}

fn push_identifier(entry: &mut Entry, publication: &mut Publication, id: Option<Identifier>) {
    match id {
        Some(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
        Some(_) => {}
        None => publication.skipped_identifiers += 1,
    }
}
