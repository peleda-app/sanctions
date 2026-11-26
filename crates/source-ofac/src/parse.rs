use std::{
    collections::{HashMap, HashSet},
    io::BufRead,
};

use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, IdentifierKind, ListId, Name,
    NameKind, Register, registration_in, russian_number,
};
use sanctions_source::{Publication, Sink, SourceError};

use crate::MAX_ENTRIES;

const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 64 * 1024;
const MAX_TABLE: usize = 1_000_000;
const MAX_PER_ENTRY: usize = 1_000;
const DETAILS: &str = "https://sanctionssearch.ofac.treas.gov/Details.aspx?id=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Sanctions,
    DateOfIssue,
    Year,
    Month,
    Day,
    PartySubType,
    PartyType,
    FeatureType,
    NamePartType,
    CountryValues,
    Country,
    IdRegDocType,
    Reliability,
    Validity,
    Location,
    LocationCountry,
    IdRegDocument,
    IdRegistrationNo,
    DistinctParty,
    Profile,
    Identity,
    Alias,
    DocumentedName,
    NamePartValue,
    NamePartGroup,
    Feature,
    FeatureVersion,
    VersionDetail,
    VersionLocation,
    SanctionsEntry,
    EntryEvent,
    Date,
    Other,
}

impl Tag {
    fn of(name: &str) -> Tag {
        match name {
            "Sanctions" => Tag::Sanctions,
            "DateOfIssue" => Tag::DateOfIssue,
            "Year" => Tag::Year,
            "Month" => Tag::Month,
            "Day" => Tag::Day,
            "PartySubType" => Tag::PartySubType,
            "PartyType" => Tag::PartyType,
            "FeatureType" => Tag::FeatureType,
            "NamePartType" => Tag::NamePartType,
            "CountryValues" => Tag::CountryValues,
            "Country" => Tag::Country,
            "IDRegDocType" => Tag::IdRegDocType,
            "Reliability" => Tag::Reliability,
            "Validity" => Tag::Validity,
            "Location" => Tag::Location,
            "LocationCountry" => Tag::LocationCountry,
            "IDRegDocument" => Tag::IdRegDocument,
            "IDRegistrationNo" => Tag::IdRegistrationNo,
            "DistinctParty" => Tag::DistinctParty,
            "Profile" => Tag::Profile,
            "Identity" => Tag::Identity,
            "Alias" => Tag::Alias,
            "DocumentedName" => Tag::DocumentedName,
            "NamePartValue" => Tag::NamePartValue,
            "NamePartGroup" => Tag::NamePartGroup,
            "Feature" => Tag::Feature,
            "FeatureVersion" => Tag::FeatureVersion,
            "VersionDetail" => Tag::VersionDetail,
            "VersionLocation" => Tag::VersionLocation,
            "SanctionsEntry" => Tag::SanctionsEntry,
            "EntryEvent" => Tag::EntryEvent,
            "Date" => Tag::Date,
            _ => Tag::Other,
        }
    }

    fn captures_text(self) -> bool {
        matches!(
            self,
            Tag::Year
                | Tag::Month
                | Tag::Day
                | Tag::PartySubType
                | Tag::PartyType
                | Tag::FeatureType
                | Tag::NamePartType
                | Tag::IdRegDocType
                | Tag::Reliability
                | Tag::Validity
                | Tag::IdRegistrationNo
                | Tag::NamePartValue
                | Tag::VersionDetail
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeatureKind {
    Identifier(IdentifierKind),
    Location,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doc {
    Imo,
    Lei,
    Registration(Register),
}

impl Doc {
    fn of(name: &str) -> Option<Doc> {
        Some(match name {
            "Vessel Registration Identification" => Doc::Imo,
            "Legal Entity Number" => Doc::Lei,
            "Registration Number"
            | "Registration ID"
            | "Business Registration Number"
            | "Business Registration Document #"
            | "Company Number"
            | "UK Company Number"
            | "Commercial Registry Number"
            | "C.R. No."
            | "Romanian C.R."
            | "Certificate of Incorporation Number"
            | "Government Gazette Number"
            | "Public Registration Number"
            | "Chamber of Commerce Number"
            | "Istanbul Chamber of Comm. No."
            | "Dubai Chamber of Commerce Membership No."
            | "Registration Certificate Number (Dubai)"
            | "Folio Mercantil No."
            | "Matricula Mercantil No"
            | "Trade License No."
            | "Economic Register Number (CBLS)"
            | "Unified Social Credit Code (USCC)"
            | "United Social Credit Code Certificate (USCCC)"
            | "Central Registration System Number"
            | "Enterprise Number"
            | "Business Number"
            | "Entity Code"
            | "Organization Code"
            | "C.I.N."
            | "Russian State Individual Business Registration Number Pattern (OGRNIP)" => {
                Doc::Registration(Register::Company)
            }
            "Tax ID No."
            | "V.A.T. Number"
            | "NIT #"
            | "RUC #"
            | "RIF #"
            | "R.F.C."
            | "RFC"
            | "C.U.I.T."
            | "N.I.F."
            | "C.I.F."
            | "Fiscal Code"
            | "Italian Fiscal Code"
            | "Romanian Tax Registration"
            | "Paraguayan tax identification number"
            | "Numero Unico de Identificacao Tributaria (NUIT)"
            | "RTN"
            | "US FEIN" => Doc::Registration(Register::Tax),
            _ => return None,
        })
    }
}

struct Document {
    doc: Doc,
    country: Option<CountryCode>,
    number: String,
}

#[derive(Default)]
struct Reference {
    party_sub_types: HashMap<u32, (String, u32)>,
    party_types: HashMap<u32, String>,
    features: HashMap<u32, FeatureKind>,
    name_part_ranks: HashMap<u32, u8>,
    countries: HashMap<u32, CountryCode>,
    doc_types: HashMap<u32, Doc>,
    false_reliability: HashSet<u32>,
    fraudulent_validity: HashSet<u32>,
    location_countries: HashMap<u32, CountryCode>,
    docs_by_identity: HashMap<u32, Vec<Document>>,
}

struct Party {
    entry: Option<Entry>,
    profile: Option<u32>,
    identity_ok: bool,
    identity_ids: Vec<u32>,
    names: Vec<(NameKind, Vec<(u32, String)>)>,
    groups: HashMap<u32, u32>,
    alias_kind: NameKind,
    parts: Vec<(u32, String)>,
    part_group: u32,
    feature: FeatureKind,
    feature_ok: bool,
}

impl Party {
    fn new(entry: Option<Entry>) -> Self {
        Party {
            entry,
            profile: None,
            identity_ok: false,
            identity_ids: Vec::new(),
            names: Vec::new(),
            groups: HashMap::new(),
            alias_kind: NameKind::Alias,
            parts: Vec::new(),
            part_group: 0,
            feature: FeatureKind::Other,
            feature_ok: false,
        }
    }
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    reference: Reference,
    stack: Vec<Tag>,
    capturing: bool,
    text: String,
    id: Option<u32>,
    aux: Option<u32>,
    aux2: Option<u32>,
    iso: Option<String>,
    country: Option<CountryCode>,
    date: [Option<u32>; 3],
    event: [Option<u32>; 3],
    location: Option<u32>,
    party: Option<Party>,
    pending: Vec<Entry>,
    by_profile: HashMap<u32, usize>,
    seen: HashSet<String>,
    sanctioned: Option<u32>,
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
        reference: Reference::default(),
        stack: Vec::new(),
        capturing: false,
        text: String::new(),
        id: None,
        aux: None,
        aux2: None,
        iso: None,
        country: None,
        date: [None; 3],
        event: [None; 3],
        location: None,
        party: None,
        pending: Vec::new(),
        by_profile: HashMap::new(),
        seen: HashSet::new(),
        sanctioned: None,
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
            "cut short before </Sanctions>".into()
        } else {
            "no <Sanctions> root".into()
        }));
    }
    let [year, month, day] = parser.date;
    if let (Some(y), Some(m), Some(d)) = (year, month, day) {
        parser.publication.published = Some(format!("{y:04}-{m:02}-{d:02}"));
    }
    Ok(parser.publication)
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name)
        .ok()
        .flatten()
        .map(|a| a.value.into_owned())
}

fn num(e: &BytesStart, name: &str) -> Option<u32> {
    attr(e, name).and_then(|v| v.trim().parse().ok())
}

fn insert_capped<K: std::hash::Hash + Eq, V>(
    map: &mut HashMap<K, V>,
    key: K,
    value: V,
) -> Result<(), SourceError> {
    if map.len() >= MAX_TABLE && !map.contains_key(&key) {
        return Err(SourceError::Malformed("lookup table over its limit".into()));
    }
    map.insert(key, value);
    Ok(())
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
            if self.root_seen || tag != Tag::Sanctions {
                return Err(SourceError::Malformed("no <Sanctions> root".into()));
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
            Tag::PartySubType => {
                self.id = num(e, "ID");
                self.aux = num(e, "PartyTypeID");
            }
            Tag::PartyType
            | Tag::FeatureType
            | Tag::NamePartType
            | Tag::IdRegDocType
            | Tag::Reliability
            | Tag::Validity => self.id = num(e, "ID"),
            Tag::Country if parent == Some(Tag::CountryValues) => {
                if let (Some(id), Some(iso)) = (num(e, "ID"), attr(e, "ISO2")) {
                    self.id = Some(id);
                    self.iso = Some(iso);
                }
            }
            Tag::Location => self.location = num(e, "ID"),
            Tag::LocationCountry => {
                if let (Some(loc), Some(country)) = (self.location, num(e, "CountryID"))
                    && let Some(code) = self.reference.countries.get(&country).copied()
                {
                    insert_capped(&mut self.reference.location_countries, loc, code)?;
                }
            }
            Tag::IdRegDocument => {
                self.id = num(e, "IDRegDocTypeID");
                self.aux = num(e, "IdentityID");
                self.aux2 = num(e, "ValidityID");
                self.country = num(e, "IssuedBy-CountryID")
                    .and_then(|c| self.reference.countries.get(&c).copied());
            }
            Tag::DistinctParty => {
                let entry = attr(e, "FixedRef")
                    .and_then(|r| EntryId::new(self.list.clone(), r.trim()).ok())
                    .map(|id| Entry::new(id, Category::Sanction, EntityKind::Unknown));
                self.party = Some(Party::new(entry));
            }
            Tag::Profile => {
                let kind = num(e, "PartySubTypeID")
                    .map(|sub| self.entity_kind(sub))
                    .unwrap_or(EntityKind::Unknown);
                let profile = num(e, "ID");
                if let Some(p) = self.party.as_mut() {
                    p.profile = profile;
                    if let Some(entry) = p.entry.as_mut() {
                        entry.kind = kind;
                    }
                }
            }
            Tag::Identity => {
                if let Some(p) = self.party.as_mut() {
                    p.identity_ok = attr(e, "False").as_deref() != Some("true");
                    p.names.clear();
                    p.groups.clear();
                    if p.identity_ok
                        && let Some(id) = num(e, "ID")
                    {
                        p.identity_ids.push(id);
                    }
                }
            }
            Tag::Alias => {
                if let Some(p) = self.party.as_mut() {
                    p.alias_kind = if attr(e, "Primary").as_deref() == Some("true") {
                        NameKind::Primary
                    } else if attr(e, "LowQuality").as_deref() == Some("true") {
                        NameKind::Weak
                    } else {
                        NameKind::Alias
                    };
                }
            }
            Tag::DocumentedName => {
                if let Some(p) = self.party.as_mut() {
                    p.parts.clear();
                }
            }
            Tag::NamePartValue => {
                if let Some(p) = self.party.as_mut() {
                    p.part_group = num(e, "NamePartGroupID").unwrap_or(0);
                }
            }
            Tag::NamePartGroup => {
                if let (Some(p), Some(group), Some(kind)) =
                    (self.party.as_mut(), num(e, "ID"), num(e, "NamePartTypeID"))
                    && p.groups.len() < MAX_PER_ENTRY
                {
                    p.groups.insert(group, kind);
                }
            }
            Tag::Feature => {
                let kind = num(e, "FeatureTypeID")
                    .and_then(|t| self.reference.features.get(&t).copied())
                    .unwrap_or(FeatureKind::Other);
                if let Some(p) = self.party.as_mut() {
                    p.feature = kind;
                }
            }
            Tag::FeatureVersion => {
                let ok = num(e, "ReliabilityID")
                    .is_none_or(|r| !self.reference.false_reliability.contains(&r));
                if let Some(p) = self.party.as_mut() {
                    p.feature_ok = ok;
                }
            }
            Tag::VersionLocation => {
                let code = num(e, "LocationID")
                    .and_then(|l| self.reference.location_countries.get(&l).copied());
                if let (Some(p), Some(code)) = (self.party.as_mut(), code)
                    && p.feature == FeatureKind::Location
                    && p.feature_ok
                    && let Some(entry) = p.entry.as_mut()
                    && entry.countries.len() < MAX_PER_ENTRY
                {
                    entry.countries.push(code);
                }
            }
            Tag::SanctionsEntry => self.sanctioned = num(e, "ProfileID"),
            Tag::EntryEvent => self.event = [None; 3],
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), SourceError> {
        let Some(tag) = self.stack.pop() else {
            return Err(SourceError::Malformed("unbalanced end tag".into()));
        };
        let parent = self.stack.last().copied();
        let in_event = parent == Some(Tag::Date)
            && self.stack.len() >= 2
            && self.stack[self.stack.len() - 2] == Tag::EntryEvent;
        match tag {
            Tag::Sanctions => {
                self.root_closed = true;
                self.flush()?;
            }
            Tag::Year | Tag::Month | Tag::Day => {
                let text = self.take_text();
                let slot = match tag {
                    Tag::Year => 0,
                    Tag::Month => 1,
                    _ => 2,
                };
                if parent == Some(Tag::DateOfIssue) {
                    self.date[slot] = text.parse().ok();
                } else if in_event {
                    self.event[slot] = text.parse().ok();
                }
            }
            Tag::EntryEvent => self.finish_event(),
            Tag::SanctionsEntry => self.sanctioned = None,
            Tag::PartySubType => {
                let text = self.take_text();
                if let (Some(id), Some(party_type)) = (self.id.take(), self.aux.take()) {
                    insert_capped(&mut self.reference.party_sub_types, id, (text, party_type))?;
                }
            }
            Tag::PartyType => {
                let text = self.take_text();
                if let Some(id) = self.id.take() {
                    insert_capped(&mut self.reference.party_types, id, text)?;
                }
            }
            Tag::FeatureType => {
                let text = self.take_text();
                if let Some(id) = self.id.take() {
                    let kind = match text.as_str() {
                        "Email Address" => FeatureKind::Identifier(IdentifierKind::Email),
                        "Website" => FeatureKind::Identifier(IdentifierKind::Domain),
                        "SWIFT/BIC" => FeatureKind::Identifier(IdentifierKind::Bic),
                        "Location" => FeatureKind::Location,
                        t if t.starts_with("Digital Currency Address") => {
                            FeatureKind::Identifier(IdentifierKind::Crypto)
                        }
                        _ => FeatureKind::Other,
                    };
                    insert_capped(&mut self.reference.features, id, kind)?;
                }
            }
            Tag::NamePartType => {
                let text = self.take_text();
                if let Some(id) = self.id.take() {
                    let rank = match text.as_str() {
                        "First Name" => 0,
                        "Middle Name" => 1,
                        "Patronymic" => 2,
                        "Matronymic" => 3,
                        "Last Name" => 4,
                        "Maiden Name" => 5,
                        "Nickname" => 6,
                        _ => 7,
                    };
                    insert_capped(&mut self.reference.name_part_ranks, id, rank)?;
                }
            }
            Tag::Country => {
                if let (Some(id), Some(iso)) = (self.id.take(), self.iso.take())
                    && let Ok(code) = CountryCode::new(&iso)
                {
                    insert_capped(&mut self.reference.countries, id, code)?;
                }
            }
            Tag::IdRegDocType => {
                let text = self.take_text();
                if let Some(id) = self.id.take()
                    && let Some(doc) = Doc::of(&text)
                {
                    insert_capped(&mut self.reference.doc_types, id, doc)?;
                }
            }
            Tag::Reliability => {
                let text = self.take_text();
                if let Some(id) = self.id.take()
                    && text == "False"
                {
                    self.reference.false_reliability.insert(id);
                }
            }
            Tag::Validity => {
                let text = self.take_text();
                if let Some(id) = self.id.take()
                    && text == "Fraudulent"
                {
                    self.reference.fraudulent_validity.insert(id);
                }
            }
            Tag::Location => self.location = None,
            Tag::IdRegistrationNo => {
                let text = self.take_text();
                let doc = self
                    .id
                    .and_then(|t| self.reference.doc_types.get(&t).copied());
                let valid = self
                    .aux2
                    .is_none_or(|v| !self.reference.fraudulent_validity.contains(&v));
                if let Some(doc) = doc
                    && valid
                    && let Some(identity) = self.aux
                {
                    let docs = self.reference.docs_by_identity.entry(identity).or_default();
                    if docs.len() < MAX_PER_ENTRY {
                        docs.push(Document {
                            doc,
                            country: self.country,
                            number: text,
                        });
                    }
                    if self.reference.docs_by_identity.len() > MAX_TABLE {
                        return Err(SourceError::Malformed("lookup table over its limit".into()));
                    }
                }
            }
            Tag::IdRegDocument => {
                self.id = None;
                self.aux = None;
                self.aux2 = None;
                self.country = None;
            }
            Tag::NamePartValue => {
                let text = self.take_text();
                if let Some(p) = self.party.as_mut()
                    && p.parts.len() < MAX_PER_ENTRY
                {
                    p.parts.push((p.part_group, text));
                }
            }
            Tag::DocumentedName => {
                if let Some(p) = self.party.as_mut()
                    && p.identity_ok
                    && p.names.len() < MAX_PER_ENTRY
                {
                    let parts = std::mem::take(&mut p.parts);
                    p.names.push((p.alias_kind, parts));
                }
            }
            Tag::Identity => self.finish_identity(),
            Tag::VersionDetail => {
                let text = self.take_text();
                self.add_identifiers(&text);
            }
            Tag::DistinctParty => self.finish_party()?,
            _ => {
                if tag.captures_text() {
                    self.take_text();
                }
            }
        }
        Ok(())
    }

    fn entity_kind(&self, sub_type: u32) -> EntityKind {
        let Some((sub_name, party_type)) = self.reference.party_sub_types.get(&sub_type) else {
            return EntityKind::Unknown;
        };
        match sub_name.as_str() {
            "Vessel" => return EntityKind::Vessel,
            "Aircraft" => return EntityKind::Aircraft,
            _ => {}
        }
        match self
            .reference
            .party_types
            .get(party_type)
            .map(String::as_str)
        {
            Some("Individual") => EntityKind::Person,
            Some("Entity") => EntityKind::Organization,
            _ => EntityKind::Unknown,
        }
    }

    fn finish_identity(&mut self) {
        let ranks = &self.reference.name_part_ranks;
        let Some(p) = self.party.as_mut() else {
            return;
        };
        let names = std::mem::take(&mut p.names);
        let Some(entry) = p.entry.as_mut() else {
            return;
        };
        for (kind, mut parts) in names {
            parts.sort_by_key(|(group, _)| {
                p.groups
                    .get(group)
                    .and_then(|t| ranks.get(t))
                    .copied()
                    .unwrap_or(7)
            });
            let text = parts
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if entry.names.len() < MAX_PER_ENTRY
                && let Ok(name) = Name::new(&text, kind)
            {
                entry.names.push(name);
            }
        }
    }

    fn add_identifiers(&mut self, text: &str) {
        let Some(p) = self.party.as_mut() else {
            return;
        };
        let FeatureKind::Identifier(kind) = p.feature else {
            return;
        };
        if !p.feature_ok {
            return;
        }
        let Some(entry) = p.entry.as_mut() else {
            return;
        };
        let values: Vec<&str> = if kind == IdentifierKind::Bic {
            vec![text]
        } else {
            text.split(|c: char| c.is_whitespace() || c == ';' || c == ',')
                .filter(|s| !s.is_empty())
                .collect()
        };
        for value in values {
            match Identifier::parse(kind, value) {
                Ok(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
                Ok(_) => {}
                Err(_) => self.publication.skipped_identifiers += 1,
            }
        }
    }

    fn finish_party(&mut self) -> Result<(), SourceError> {
        let Some(party) = self.party.take() else {
            return Ok(());
        };
        let Some(mut entry) = party.entry else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        for identity in &party.identity_ids {
            for doc in self
                .reference
                .docs_by_identity
                .remove(identity)
                .unwrap_or_default()
            {
                let parsed = match (doc.doc, doc.country) {
                    (Doc::Imo, _) => Identifier::imo(&doc.number),
                    (Doc::Lei, _) => Identifier::lei(&doc.number),
                    (Doc::Registration(register), Some(country)) => {
                        registration_in(country.as_str(), register, &doc.number)
                    }
                    (Doc::Registration(_), None) => match russian_number(&doc.number) {
                        Some(id) if entry.countries.iter().any(|c| c.as_str() == "RU") => Ok(id),
                        _ => continue,
                    },
                };
                match parsed {
                    Ok(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
                    Ok(_) => {}
                    Err(_) => self.publication.skipped_identifiers += 1,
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
        if self.pending.len() as u64 >= MAX_ENTRIES {
            return Err(SourceError::TooManyEntries(MAX_ENTRIES));
        }
        entry.link = Some(format!("{DETAILS}{}", entry.id.local()));
        if let Some(profile) = party.profile {
            self.by_profile.insert(profile, self.pending.len());
        }
        self.pending.push(entry);
        Ok(())
    }

    fn finish_event(&mut self) {
        let [Some(y), Some(m), Some(d)] = std::mem::take(&mut self.event) else {
            return;
        };
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1000..=9999).contains(&y) {
            return;
        }
        let date = format!("{y:04}-{m:02}-{d:02}");
        if let Some(entry) = self
            .sanctioned
            .and_then(|p| self.by_profile.get(&p))
            .and_then(|&i| self.pending.get_mut(i))
            && entry.since.as_ref().is_none_or(|s| date < *s)
        {
            entry.since = Some(date);
        }
    }

    fn flush(&mut self) -> Result<(), SourceError> {
        self.by_profile.clear();
        for mut entry in std::mem::take(&mut self.pending) {
            entry.tidy();
            (self.sink)(entry)?;
            self.publication.entries += 1;
        }
        Ok(())
    }
}
