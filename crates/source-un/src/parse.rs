use std::{collections::HashSet, io::BufRead};

use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use sanctions_core::{Category, EntityKind, Entry, EntryId, Identifier, ListId, Name, NameKind};
use sanctions_source::{Publication, Sink, SourceError};

use crate::{MAX_ENTRIES, comments};

const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 64 * 1024;
const MAX_PER_ENTRY: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    ConsolidatedList,
    Individuals,
    Entities,
    Individual,
    Entity,
    ReferenceNumber,
    ListedOn,
    FirstName,
    SecondName,
    ThirdName,
    FourthName,
    UnListType,
    NameOriginalScript,
    Comments,
    Alias,
    Quality,
    AliasName,
    Address,
    Note,
    Other,
}

impl Tag {
    fn of(name: &str) -> Tag {
        match name {
            "CONSOLIDATED_LIST" => Tag::ConsolidatedList,
            "INDIVIDUALS" => Tag::Individuals,
            "ENTITIES" => Tag::Entities,
            "INDIVIDUAL" => Tag::Individual,
            "ENTITY" => Tag::Entity,
            "REFERENCE_NUMBER" => Tag::ReferenceNumber,
            "LISTED_ON" => Tag::ListedOn,
            "FIRST_NAME" => Tag::FirstName,
            "SECOND_NAME" => Tag::SecondName,
            "THIRD_NAME" => Tag::ThirdName,
            "FOURTH_NAME" => Tag::FourthName,
            "UN_LIST_TYPE" => Tag::UnListType,
            "NAME_ORIGINAL_SCRIPT" => Tag::NameOriginalScript,
            "COMMENTS1" => Tag::Comments,
            "INDIVIDUAL_ALIAS" | "ENTITY_ALIAS" => Tag::Alias,
            "QUALITY" => Tag::Quality,
            "ALIAS_NAME" => Tag::AliasName,
            "INDIVIDUAL_ADDRESS" | "ENTITY_ADDRESS" => Tag::Address,
            "NOTE" => Tag::Note,
            _ => Tag::Other,
        }
    }
}

#[derive(Default)]
struct Record {
    kind: Option<EntityKind>,
    reference: Option<String>,
    listed_on: Option<String>,
    parts: [String; 4],
    programme: Option<String>,
    original_script: Option<String>,
    aliases: Vec<(NameKind, String)>,
    quality: String,
    alias_name: String,
    notes: Vec<String>,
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
        let at = reader.buffer_position();
        match event {
            Event::Start(e) => parser.start(&e, at)?,
            Event::Empty(e) => {
                parser.start(&e, at)?;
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
                            SourceError::Malformed(format!("at byte {at}: unknown entity"))
                        })?
                        .to_string(),
                    Err(_) => {
                        return Err(SourceError::Malformed(format!(
                            "at byte {at}: bad character reference"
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
            "cut short before </CONSOLIDATED_LIST>".into()
        } else {
            "no <CONSOLIDATED_LIST> root".into()
        }));
    }
    Ok(parser.publication)
}

fn published(generated: &str) -> Option<String> {
    let date = generated.trim().get(..10)?;
    let shape = date.bytes().enumerate().all(|(i, c)| match i {
        4 | 7 => c == b'-',
        _ => c.is_ascii_digit(),
    });
    shape.then(|| date.to_string())
}

fn listed_on(text: &str) -> Option<String> {
    let date = published(text)?;
    let month: u32 = date[5..7].parse().ok()?;
    let day: u32 = date[8..10].parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(date)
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

    fn start(&mut self, e: &BytesStart, at: u64) -> Result<(), SourceError> {
        let tag = Tag::of(e.local_name().as_ref());
        let depth = self.stack.len();
        if depth == 0 {
            if self.root_seen || tag != Tag::ConsolidatedList {
                return Err(SourceError::Malformed("no <CONSOLIDATED_LIST> root".into()));
            }
            self.root_seen = true;
            let bad = || SourceError::Malformed(format!("at byte {at}: bad attribute"));
            if let Some(a) = e.try_get_attribute("dateGenerated").map_err(|_| bad())? {
                let value = a
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|_| bad())?;
                self.publication.published = published(&value);
            }
        }
        if depth >= MAX_DEPTH {
            return Err(SourceError::Malformed("nesting too deep".into()));
        }
        let parent = self.stack.last().copied();
        self.stack.push(tag);
        match (depth, tag, parent) {
            (2, Tag::Individual, Some(Tag::Individuals)) => {
                self.record = Some(Record {
                    kind: Some(EntityKind::Person),
                    ..Record::default()
                });
            }
            (2, Tag::Entity, Some(Tag::Entities)) => {
                self.record = Some(Record {
                    kind: Some(EntityKind::Organization),
                    ..Record::default()
                });
            }
            (
                3,
                Tag::ReferenceNumber
                | Tag::ListedOn
                | Tag::FirstName
                | Tag::SecondName
                | Tag::ThirdName
                | Tag::FourthName
                | Tag::UnListType
                | Tag::NameOriginalScript
                | Tag::Comments,
                _,
            )
            | (4, Tag::Quality | Tag::AliasName, Some(Tag::Alias))
            | (4, Tag::Note, Some(Tag::Address)) => {
                if self.record.is_some() {
                    self.capturing = true;
                    self.text.clear();
                }
            }
            (3, Tag::Alias, _) => {
                if let Some(r) = self.record.as_mut() {
                    r.quality.clear();
                    r.alias_name.clear();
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
        let depth = self.stack.len();
        if depth == 0 {
            self.root_closed = true;
            return Ok(());
        }
        if self.record.is_none() {
            return Ok(());
        }
        match (depth, tag) {
            (2, Tag::Individual | Tag::Entity) => return self.finish_record(),
            (3, Tag::Alias) => {
                if let Some(r) = self.record.as_mut() {
                    let kind = if r.quality.eq_ignore_ascii_case("low") {
                        NameKind::Weak
                    } else {
                        NameKind::Alias
                    };
                    for name in r.alias_name.split(';') {
                        if r.aliases.len() < MAX_PER_ENTRY && !name.trim().is_empty() {
                            r.aliases.push((kind, name.to_string()));
                        }
                    }
                }
                return Ok(());
            }
            _ => {}
        }
        if !self.capturing {
            return Ok(());
        }
        let text = self.take_text();
        let Some(r) = self.record.as_mut() else {
            return Ok(());
        };
        match tag {
            Tag::ReferenceNumber => r.reference = Some(text),
            Tag::ListedOn => r.listed_on = listed_on(&text),
            Tag::FirstName => r.parts[0] = text,
            Tag::SecondName => r.parts[1] = text,
            Tag::ThirdName => r.parts[2] = text,
            Tag::FourthName => r.parts[3] = text,
            Tag::UnListType => r.programme = Some(text),
            Tag::NameOriginalScript => r.original_script = Some(text),
            Tag::Quality => r.quality = text,
            Tag::AliasName => r.alias_name = text,
            Tag::Comments | Tag::Note if r.notes.len() < MAX_PER_ENTRY => r.notes.push(text),
            _ => {}
        }
        Ok(())
    }

    fn finish_record(&mut self) -> Result<(), SourceError> {
        let Some(record) = self.record.take() else {
            return Ok(());
        };
        let Some(id) = record
            .reference
            .as_deref()
            .and_then(|r| EntryId::new(self.list.clone(), r).ok())
        else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let mut entry = Entry::new(
            id,
            Category::Sanction,
            record.kind.unwrap_or(EntityKind::Unknown),
        );
        let primary = record
            .parts
            .iter()
            .filter(|p| !p.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let names = std::iter::once((NameKind::Primary, primary))
            .chain(record.original_script.map(|n| (NameKind::Alias, n)))
            .chain(record.aliases);
        for (kind, text) in names {
            if let Ok(name) = Name::new(&text, kind) {
                entry.names.push(name);
            }
        }
        if !entry.names.iter().any(|n| n.kind() == NameKind::Primary)
            && let Some(first) = entry.names.iter().position(|n| n.kind() == NameKind::Alias)
        {
            entry.names[first] =
                Name::new(entry.names[first].text(), NameKind::Primary).expect("valid name");
        }
        for note in &record.notes {
            for (kind, raw) in comments::identifiers(note) {
                match Identifier::parse(kind, &raw) {
                    Ok(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
                    Ok(_) => {}
                    Err(_) => self.publication.skipped_identifiers += 1,
                }
            }
        }
        entry.programs.extend(record.programme);
        entry.since = record.listed_on;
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
