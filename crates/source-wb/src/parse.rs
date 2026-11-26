use std::{collections::HashSet, fmt, io::BufRead};

use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, ListId, Name, NameKind, Register,
    registration_in,
};
use sanctions_source::{Publication, Sink, SourceError};
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};

use crate::{
    MAX_ENTRIES, MAX_PER_ENTRY,
    extra::{Fact, facts, plausible, untitled},
    guard::Guard,
};

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "SCREAMING_SNAKE_CASE")]
struct Record {
    supp_id: Option<RawId>,
    supp_name: Option<String>,
    supp_type_code: Option<String>,
    land1: Option<String>,
    inelig_flg: Option<String>,
    debar_from_date: Option<String>,
    debar_to_date: Option<String>,
    debar_reason: Option<String>,
    add_supp_info: Option<String>,
    register_id: Option<String>,
    last_refresh_date: Option<String>,
    upd_date: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawId {
    Number(u64),
    Text(String),
}

#[derive(Deserialize)]
enum Outer {
    #[serde(rename = "response")]
    Response,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
enum Inner {
    #[serde(rename = "ZPROCSUPP")]
    Records,
    #[serde(other)]
    Other,
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    seen: HashSet<String>,
    records: bool,
    refreshed: Option<String>,
    stop: Option<SourceError>,
}

pub(crate) fn parse(
    list: &ListId,
    input: &mut dyn BufRead,
    sink: &mut Sink<'_>,
) -> Result<Publication, SourceError> {
    let mut guard = Guard::new(input);
    let mut parser = Parser {
        list,
        sink,
        publication: Publication::default(),
        seen: HashSet::new(),
        records: false,
        refreshed: None,
        stop: None,
    };
    let result = {
        let mut de = serde_json::Deserializer::from_reader(&mut guard);
        Document(&mut parser)
            .deserialize(&mut de)
            .and_then(|()| de.end())
    };
    if let Err(e) = result {
        return Err(parser
            .stop
            .take()
            .or_else(|| guard.fault.take().map(SourceError::Malformed))
            .unwrap_or_else(|| classify(&e)));
    }
    parser.publication.published = parser.refreshed;
    Ok(parser.publication)
}

fn classify(e: &serde_json::Error) -> SourceError {
    use serde_json::error::Category as C;
    let at = format!("line {} column {}", e.line(), e.column());
    match e.classify() {
        C::Io => SourceError::Read(
            e.io_error_kind()
                .map_or_else(|| "unknown".into(), |k| k.to_string()),
        ),
        C::Eof => SourceError::Malformed(format!("cut short at {at}")),
        C::Syntax => SourceError::Malformed(e.to_string()),
        C::Data => SourceError::Malformed(format!("{at}: not a World Bank debarment listing")),
    }
}

struct Document<'p, 'a, 's>(&'p mut Parser<'a, 's>);

impl<'de> DeserializeSeed<'de> for Document<'_, '_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Document<'_, '_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object with a response")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Outer>()? {
            match key {
                Outer::Response => map.next_value_seed(Response(&mut *self.0))?,
                Outer::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if !self.0.records {
            return Err(self
                .0
                .fail(SourceError::Malformed("no ZPROCSUPP array".into())));
        }
        Ok(())
    }
}

struct Response<'p, 'a, 's>(&'p mut Parser<'a, 's>);

impl<'de> DeserializeSeed<'de> for Response<'_, '_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Response<'_, '_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a response object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Inner>()? {
            match key {
                Inner::Records => {
                    if self.0.records {
                        return Err(self
                            .0
                            .fail(SourceError::Malformed("ZPROCSUPP twice".into())));
                    }
                    self.0.records = true;
                    map.next_value_seed(Records(&mut *self.0))?;
                }
                Inner::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

struct Records<'p, 'a, 's>(&'p mut Parser<'a, 's>);

impl<'de> DeserializeSeed<'de> for Records<'_, '_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Records<'_, '_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(record) = seq.next_element::<Record>()? {
            if let Err(e) = self.0.take(record) {
                return Err(self.0.fail(e));
            }
        }
        Ok(())
    }
}

fn kind(raw: Option<&str>) -> EntityKind {
    match raw.map(str::trim) {
        Some("I") => EntityKind::Person,
        Some("F" | "C") => EntityKind::Organization,
        _ => EntityKind::Unknown,
    }
}

/// The record's country key; the list still uses the retired keys `ZR` and `YF` for the DR Congo
/// and Serbia.
fn country(raw: &str) -> Option<CountryCode> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "ZR" => CountryCode::new("CD").ok(),
        "YF" => CountryCode::new("RS").ok(),
        "UK" => CountryCode::new("GB").ok(),
        code => CountryCode::new(code).ok(),
    }
}

/// `YYYY-MM-DD` from the start of an ISO 8601 date or timestamp.
fn date(text: &str) -> Option<String> {
    let d = text.trim().get(..10)?;
    let b = d.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b[4] != b'-' || b[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return None;
    }
    let (m, day): (u32, u32) = (d[5..7].parse().ok()?, d[8..10].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&day)).then(|| d.to_string())
}

/// The origin bank of a cross-debarment, from grounds such as `Cross-Debarment:  ADB`.
fn cross_debarment(reason: &str) -> Option<&'static str> {
    let lower = reason.to_ascii_lowercase();
    if !lower.starts_with("cross") {
        return None;
    }
    let bank = lower.split_once(':')?.1.trim();
    Some(match bank {
        "adb" => "Cross-debarment: Asian Development Bank (ADB)",
        "afdb" => "Cross-debarment: African Development Bank (AfDB)",
        "ebrd" => "Cross-debarment: European Bank for Reconstruction and Development (EBRD)",
        "idb" => "Cross-debarment: Inter-American Development Bank (IDB)",
        _ => "Cross-debarment",
    })
}

impl Parser<'_, '_> {
    fn fail<E: de::Error>(&mut self, error: SourceError) -> E {
        self.stop = Some(error);
        E::custom("stopped")
    }

    fn take(&mut self, r: Record) -> Result<(), SourceError> {
        let refreshed = r
            .last_refresh_date
            .as_deref()
            .or(r.upd_date.as_deref())
            .and_then(date);
        if let Some(d) = &refreshed
            && self.refreshed.as_ref().is_none_or(|p| d > p)
        {
            self.refreshed = Some(d.clone());
        }
        let ended = match (r.debar_to_date.as_deref().and_then(date), &refreshed) {
            (Some(to), Some(on)) => to < *on,
            _ => false,
        };
        if ended {
            return Ok(());
        }
        let local = match &r.supp_id {
            Some(RawId::Number(n)) => Some(n.to_string()),
            Some(RawId::Text(t)) => Some(t.trim().to_string()),
            None => None,
        };
        let Some(id) = local
            .filter(|l| !l.is_empty())
            .and_then(|l| EntryId::new(self.list.clone(), &l).ok())
        else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let kind = kind(r.supp_type_code.as_deref());
        let mut entry = Entry::new(id, Category::Debarment, kind);
        if let Some(n) = r
            .supp_name
            .as_deref()
            .and_then(|n| Name::new(untitled(n), NameKind::Primary).ok())
        {
            entry.names.push(n);
        }
        let place = r.land1.as_deref().and_then(country);
        entry.countries.extend(place);
        let mut numbers = Vec::new();
        if let Some(raw) = r.register_id.as_deref().filter(|n| plausible(n)) {
            numbers.push((Register::Company, raw.to_string()));
        }
        let organization = kind != EntityKind::Person;
        for fact in facts(r.add_supp_info.as_deref().unwrap_or(""), organization) {
            match fact {
                Fact::Alias(text) => {
                    if entry.names.len() < MAX_PER_ENTRY
                        && let Ok(n) = Name::new(untitled(&text), NameKind::Alias)
                    {
                        entry.names.push(n);
                    }
                }
                Fact::Company(n) if plausible(&n) => numbers.push((Register::Company, n)),
                Fact::Tax(n) if plausible(&n) => numbers.push((Register::Tax, n)),
                Fact::Company(_) | Fact::Tax(_) => self.publication.skipped_identifiers += 1,
            }
        }
        for (register, number) in numbers.into_iter().take(MAX_PER_ENTRY) {
            match place.map(|c| registration_in(c.as_str(), register, &number)) {
                Some(Ok(id)) => entry.identifiers.push(id),
                _ => self.publication.skipped_identifiers += 1,
            }
        }
        let reason = r
            .debar_reason
            .as_deref()
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        match cross_debarment(&reason) {
            Some(program) => entry.programs.push(program.into()),
            None => {
                let program = if r.inelig_flg.as_deref().map(str::trim) == Some("X") {
                    "Cross-debarment"
                } else {
                    "World Bank debarment"
                };
                entry.programs.push(program.into());
                if !reason.is_empty() {
                    entry.programs.push(reason);
                }
            }
        }
        entry.since = r.debar_from_date.as_deref().and_then(date);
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
