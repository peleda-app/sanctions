use std::{collections::HashSet, io::BufRead};

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use sanctions_core::{
    Category, EntityKind, Entry, EntryId, Identifier, ListId, MAX_LOCAL_ID_LEN, Name, NameKind,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::MAX_ENTRIES;

const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 64 * 1024;
const MAX_PER_ENTRY: usize = 1_000;

const LABELS: &[&str] = &[
    "arabic",
    "belarusian",
    "belarussian",
    "burmese",
    "chinese",
    "cyrillic",
    "english",
    "farsi",
    "french",
    "hebrew",
    "korean",
    "latin",
    "persian",
    "russian",
    "ukrainian",
    "former name",
];

const CONNECTORS: &[&str] = &["and ", "or ", "also "];

const LEGAL_FORMS: &[&str] = &[
    "AG", "AO", "BV", "CJSC", "CO", "CO LTD", "CORP", "DMCC", "FZCO", "FZE", "GMBH", "INC", "JSC",
    "LLC", "LLP", "LP", "LTD", "OAO", "OJSC", "OOO", "PJSC", "PLC", "PTE LTD", "SA", "SAS", "SRL",
    "АО", "АОЗТ", "ЗАО", "НАО", "ОАО", "ООО", "ПАО", "ФГУП",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    DataSet,
    Record,
    Country,
    LastName,
    GivenName,
    Aliases,
    EntityOrShip,
    ShipImo,
    TitleOrShipType,
    Schedule,
    Item,
    DateOfListing,
    Other,
}

impl Tag {
    fn of(name: &str) -> Tag {
        if name == "data-set" {
            return Tag::DataSet;
        }
        match name.split('-').next().unwrap_or("") {
            "record" => Tag::Record,
            "Country" => Tag::Country,
            "LastName" => Tag::LastName,
            "GivenName" => Tag::GivenName,
            "Aliases" => Tag::Aliases,
            "EntityOrShip" => Tag::EntityOrShip,
            "ShipIMONumber" => Tag::ShipImo,
            "TitleOrShipType" => Tag::TitleOrShipType,
            "Schedule" => Tag::Schedule,
            "Item" => Tag::Item,
            "DateOfListing" => Tag::DateOfListing,
            _ => Tag::Other,
        }
    }

    fn field(self) -> Option<usize> {
        match self {
            Tag::Country => Some(0),
            Tag::LastName => Some(1),
            Tag::GivenName => Some(2),
            Tag::Aliases => Some(3),
            Tag::EntityOrShip => Some(4),
            Tag::ShipImo => Some(5),
            Tag::TitleOrShipType => Some(6),
            Tag::Schedule => Some(7),
            Tag::Item => Some(8),
            Tag::DateOfListing => Some(9),
            _ => None,
        }
    }
}

type Record = [String; 10];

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
            "cut short before </data-set>".into()
        } else {
            "no <data-set> root".into()
        }));
    }
    Ok(parser.publication)
}

/// The English half of a bilingual `English / Français` value.
pub(crate) fn english(text: &str) -> String {
    let head = text.split(" / ").next().unwrap_or("");
    head.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// The id of a record: its programme, schedule and item, such as `russia/1-part1/94`.
///
/// The programme becomes its parenthesized acronym when it has one (`… Regulations (JVCFOR)` →
/// `jvcfor`), else a slug of its English name. `None` when the item is missing or the id would be
/// longer than an entry id allows.
pub(crate) fn local_id(program: &str, schedule: &str, item: &str) -> Option<String> {
    let acronym = program
        .split('(')
        .skip(1)
        .filter_map(|s| s.split_once(')').map(|(inner, _)| inner.trim()))
        .find(|s| s.len() >= 2 && s.bytes().all(|b| b.is_ascii_uppercase()));
    let program = match acronym {
        Some(a) => a.to_ascii_lowercase(),
        None => slug(program),
    };
    let schedule: String = schedule.chars().filter(|c| !c.is_whitespace()).collect();
    let schedule = slug(&schedule);
    let item = slug(item);
    if item.is_empty() {
        return None;
    }
    let id = [program, schedule, item]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    (id.len() <= MAX_LOCAL_ID_LEN).then_some(id)
}

fn is_legal_form(piece: &str) -> bool {
    let bare: String = piece
        .chars()
        .filter(|c| !matches!(c, '.' | '"' | '\'' | '«' | '»' | '“' | '”'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase();
    LEGAL_FORMS.contains(&bare.as_str())
}

/// Splits a piece at labels such as `Russian:` or `Former name:`, wherever they stand.
fn split_labels(piece: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, _) in piece.match_indices(':') {
        let head = piece[start..at].trim_end();
        let label = LABELS.iter().find_map(|l| {
            let cut = head.len().checked_sub(l.len())?;
            let tail = head.get(cut..)?;
            let bounded = head[..cut]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            (tail.eq_ignore_ascii_case(l) && bounded).then_some(cut)
        });
        if let Some(cut) = label {
            out.push(&head[..cut]);
            start = at + 1;
        }
    }
    out.push(&piece[start..]);
    out
}

fn clean(piece: &str) -> String {
    let mut s = piece.trim();
    while let Some(c) = CONNECTORS
        .iter()
        .find(|c| s.get(..c.len()).is_some_and(|h| h.eq_ignore_ascii_case(c)))
    {
        s = s[c.len()..].trim_start();
    }
    if s.starts_with('(') && !s.contains(')') {
        s = s[1..].trim();
    }
    if s.ends_with(')') && !s.contains('(') {
        s = s[..s.len() - 1].trim();
    }
    if is_legal_form(s) {
        return String::new();
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Splits the free-text aliases field into names.
///
/// Aliases are separated by `;`, `,`, ` / ` and labels such as `Russian:`, `Arabic:` or
/// `Former name:`. A piece that is only a legal form (`LLC`, `ООО`) stays with the name before it,
/// or is dropped when there is none; a leading `and`, `or` or `also` and an unbalanced bracket are
/// removed.
pub(crate) fn aliases(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(';') {
        let mut pieces: Vec<String> = Vec::new();
        for piece in part.split(',').flat_map(|p| p.split(" / ")) {
            let piece = piece.trim();
            if is_legal_form(piece)
                && let Some(last) = pieces.last_mut()
            {
                last.push_str(", ");
                last.push_str(piece);
                continue;
            }
            pieces.push(piece.to_string());
        }
        for piece in &pieces {
            for segment in split_labels(piece) {
                let name = clean(segment);
                if !name.is_empty() && out.len() < MAX_PER_ENTRY {
                    out.push(name);
                }
            }
        }
    }
    out
}

fn date(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    let (month, day): (u32, u32) = (
        text.get(5..7)?.parse().ok()?,
        text.get(8..10)?.parse().ok()?,
    );
    (shape && (1..=12).contains(&month) && (1..=31).contains(&day)).then(|| text.to_string())
}

impl Parser<'_, '_> {
    fn push_text(&mut self, s: &str) {
        if self.capturing && self.text.len() + s.len() <= MAX_TEXT {
            self.text.push_str(s);
        }
    }

    fn start(&mut self, e: &BytesStart) -> Result<(), SourceError> {
        let tag = Tag::of(e.local_name().as_ref());
        if self.stack.is_empty() {
            if self.root_seen || tag != Tag::DataSet {
                return Err(SourceError::Malformed("no <data-set> root".into()));
            }
            self.root_seen = true;
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err(SourceError::Malformed("nesting too deep".into()));
        }
        let parent = self.stack.last().copied();
        self.stack.push(tag);
        if tag == Tag::Record && parent == Some(Tag::DataSet) {
            self.record = Some(Default::default());
        }
        if tag.field().is_some() && parent == Some(Tag::Record) {
            self.capturing = true;
            self.text.clear();
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), SourceError> {
        let Some(tag) = self.stack.pop() else {
            return Err(SourceError::Malformed("unbalanced end tag".into()));
        };
        let parent = self.stack.last().copied();
        match tag {
            Tag::DataSet => self.root_closed = true,
            Tag::Record if parent == Some(Tag::DataSet) => self.finish()?,
            _ => {
                if let Some(i) = tag.field()
                    && parent == Some(Tag::Record)
                {
                    self.capturing = false;
                    let text = std::mem::take(&mut self.text).trim().to_string();
                    if let Some(r) = self.record.as_mut() {
                        r[i] = text;
                    }
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), SourceError> {
        let Some(r) = self.record.take() else {
            return Ok(());
        };
        let [
            country,
            last,
            given,
            alias_field,
            entity,
            imo,
            ship_type,
            schedule,
            item,
            listed,
        ] = r;
        let program = english(&country);
        let Some(base) = local_id(&program, &schedule, &item) else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let mut local = base.clone();
        let mut n = 2;
        while self.seen.contains(&local) {
            local = format!("{base}-{n}");
            n += 1;
        }
        let Ok(id) = EntryId::new(self.list.clone(), &local) else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let (kind, primary) = if !entity.is_empty() {
            let vessel = !imo.is_empty() || !ship_type.is_empty();
            let kind = if vessel {
                EntityKind::Vessel
            } else {
                EntityKind::Organization
            };
            (kind, entity)
        } else if !given.is_empty() || !last.is_empty() {
            (EntityKind::Person, format!("{given} {last}"))
        } else {
            (EntityKind::Unknown, String::new())
        };
        let mut entry = Entry::new(id, Category::Sanction, kind);
        if let Ok(name) = Name::new(&primary, NameKind::Primary) {
            entry.names.push(name);
        }
        for alias in aliases(&alias_field) {
            let single = !alias.contains(char::is_whitespace);
            let name_kind = if kind == EntityKind::Person && single {
                NameKind::Weak
            } else {
                NameKind::Alias
            };
            if entry.names.len() < MAX_PER_ENTRY
                && let Ok(name) = Name::new(&alias, name_kind)
            {
                entry.names.push(name);
            }
        }
        if !imo.is_empty() {
            match Identifier::imo(&imo) {
                Ok(id) => entry.identifiers.push(id),
                Err(_) => self.publication.skipped_identifiers += 1,
            }
        }
        if !program.is_empty() {
            entry.programs.push(program);
        }
        entry.since = date(&listed);
        if entry.names.is_empty() && entry.identifiers.is_empty() {
            self.publication.skipped_records += 1;
            return Ok(());
        }
        if self.publication.entries >= MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        self.seen.insert(local);
        entry.tidy();
        (self.sink)(entry)?;
        self.publication.entries += 1;
        Ok(())
    }
}
