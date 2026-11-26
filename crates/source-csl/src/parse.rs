use std::{collections::HashSet, fmt, io::BufRead, marker::PhantomData};

use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, IdentifierKind, ListId, Name,
    NameKind,
};
use sanctions_source::{Publication, Sink, SourceError};
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};

use crate::{MAX_ENTRIES, guard::Guard};

const MAX_PER_ENTRY: usize = 1_000;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Record {
    source: Option<String>,
    id: Option<String>,
    name: Option<String>,
    alt_names: Strings,
    #[serde(rename = "type")]
    kind: Option<String>,
    programs: Strings,
    addresses: Items<Address>,
    ids: Items<RawId>,
    nationalities: Strings,
    citizenships: Strings,
    country: Option<String>,
    start_date: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Address {
    country: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawId {
    #[serde(rename = "type")]
    kind: Option<String>,
    number: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SourceUsed {
    source: Option<String>,
    source_last_updated: Option<String>,
    last_imported: Option<String>,
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Key {
    Results,
    SourcesUsed,
    #[serde(other)]
    Other,
}

/// A list of up to [`MAX_PER_ENTRY`] items; `null` is empty and null items are dropped.
struct Items<T>(Vec<T>);

impl<T> Default for Items<T> {
    fn default() -> Self {
        Items(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Items<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Items<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list or null")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Items(Vec::new()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element::<Option<T>>()? {
                    if let Some(item) = item
                        && out.len() < MAX_PER_ENTRY
                    {
                        out.push(item);
                    }
                }
                Ok(Items(out))
            }
        }
        d.deserialize_any(V(PhantomData))
    }
}

/// Up to [`MAX_PER_ENTRY`] strings from a list, a single string or `null`.
#[derive(Default)]
struct Strings(Vec<String>);

impl<'de> Deserialize<'de> for Strings {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Strings;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list of strings, a string or null")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Strings(Vec::new()))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(Strings(vec![v.to_owned()]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
                Items::<String>::deserialize(de::value::SeqAccessDeserializer::new(seq))
                    .map(|items| Strings(items.0))
            }
        }
        d.deserialize_any(V)
    }
}

struct Parser<'a, 's> {
    list: &'a ListId,
    sink: &'a mut Sink<'s>,
    publication: Publication,
    seen: HashSet<String>,
    results: bool,
    updated: Option<String>,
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
        results: false,
        updated: None,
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
    parser.publication.published = parser.updated;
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
        C::Data => SourceError::Malformed(format!("{at}: not a Consolidated Screening List")),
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
        f.write_str("a Consolidated Screening List object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Key>()? {
            match key {
                Key::Results => {
                    if self.0.results {
                        return Err(self.0.fail(SourceError::Malformed("results twice".into())));
                    }
                    self.0.results = true;
                    map.next_value_seed(Results(&mut *self.0))?;
                }
                Key::SourcesUsed => {
                    let used: Items<SourceUsed> = map.next_value()?;
                    self.0.sources(&used.0);
                }
                Key::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if !self.0.results {
            return Err(self
                .0
                .fail(SourceError::Malformed("no results array".into())));
        }
        Ok(())
    }
}

struct Results<'p, 'a, 's>(&'p mut Parser<'a, 's>);

impl<'de> DeserializeSeed<'de> for Results<'_, '_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Results<'_, '_, '_> {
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

/// Whether a CSL `source` is one of OFAC's lists, which the OFAC source reads itself.
fn is_ofac(source: &str) -> bool {
    source.contains("Treasury Department") || source.contains("OFAC")
}

fn category(_source: &str) -> Category {
    Category::ExportControl
}

fn kind(raw: Option<&str>) -> EntityKind {
    match raw.map(|k| k.trim().to_ascii_lowercase()).as_deref() {
        Some("individual") => EntityKind::Person,
        Some("entity") => EntityKind::Organization,
        Some("vessel") => EntityKind::Vessel,
        Some("aircraft") => EntityKind::Aircraft,
        _ => EntityKind::Unknown,
    }
}

/// A name as written, or, when it is longer than a name may be, its head before the first `, `
/// or `. `: the list writes some government bodies as a name followed by a description.
fn name(text: &str, kind: NameKind) -> Option<Name> {
    Name::new(text, kind).ok().or_else(|| {
        let cut = [", ", ". "].iter().filter_map(|p| text.find(p)).min()?;
        Name::new(&text[..cut], kind).ok()
    })
}

/// Two-letter codes as written (`UK` is `GB`), and the few country names the list spells out.
fn country(raw: &str) -> Option<CountryCode> {
    let text = raw.trim();
    if text.len() == 2 {
        if text.eq_ignore_ascii_case("uk") {
            return CountryCode::new("GB").ok();
        }
        return CountryCode::new(text).ok();
    }
    let lower = text.to_lowercase().replace(['\u{92}', '\u{2019}'], "'");
    let code = match lower.as_str() {
        "turkiye" | "turkey" | "turkey (turkiye)" => "TR",
        "prc" | "people's republic of china" | "people's republic of china (prc)" => "CN",
        "dprk" => "KP",
        _ => return None,
    };
    CountryCode::new(code).ok()
}

fn identifier_kind(raw: &str) -> Option<IdentifierKind> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "email address" => Some(IdentifierKind::Email),
        "website" => Some(IdentifierKind::Domain),
        "swift/bic" => Some(IdentifierKind::Bic),
        "vessel registration identification" => Some(IdentifierKind::Imo),
        _ if lower.starts_with("digital currency address") => Some(IdentifierKind::Crypto),
        _ => None,
    }
}

/// `YYYY-MM-DD` from the start of an ISO 8601 timestamp.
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

/// `YYYY-MM-DD` from `YYYY-MM-DD…` or the US `M/D/YYYY`.
fn start_date(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(d) = date(text) {
        return Some(d);
    }
    let mut parts = text.splitn(3, '/');
    let (m, d, y) = (parts.next()?, parts.next()?, parts.next()?);
    let digits =
        |s: &str, n: usize| (1..=n).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(m, 2) || !digits(d, 2) || y.len() != 4 || !digits(y, 4) {
        return None;
    }
    let (m, d): (u32, u32) = (m.parse().ok()?, d.parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| format!("{y}-{m:02}-{d:02}"))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

impl Parser<'_, '_> {
    fn fail<E: de::Error>(&mut self, error: SourceError) -> E {
        self.stop = Some(error);
        E::custom("stopped")
    }

    fn sources(&mut self, used: &[SourceUsed]) {
        for s in used {
            if s.source.as_deref().is_some_and(is_ofac) {
                continue;
            }
            let Some(d) = s
                .source_last_updated
                .as_deref()
                .or(s.last_imported.as_deref())
                .and_then(date)
            else {
                continue;
            };
            if self.updated.as_ref().is_none_or(|u| d > *u) {
                self.updated = Some(d);
            }
        }
    }

    fn id(&self, raw: &str) -> Option<EntryId> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        EntryId::new(self.list.clone(), raw)
            .or_else(|_| {
                EntryId::new(
                    self.list.clone(),
                    &format!("h:{:016x}", fnv1a(raw.as_bytes())),
                )
            })
            .ok()
    }

    fn take(&mut self, r: Record) -> Result<(), SourceError> {
        let source = r.source.as_deref().map_or("", str::trim);
        if is_ofac(source) {
            return Ok(());
        }
        let Some(id) = r.id.as_deref().and_then(|id| self.id(id)) else {
            self.publication.skipped_records += 1;
            return Ok(());
        };
        let mut entry = Entry::new(id, category(source), kind(r.kind.as_deref()));
        if let Some(n) = r.name.as_deref().and_then(|n| name(n, NameKind::Primary)) {
            entry.names.push(n);
        }
        for alias in r.alt_names.0.iter().flat_map(|a| a.split(';')) {
            if entry.names.len() >= MAX_PER_ENTRY {
                break;
            }
            if let Some(n) = name(alias, NameKind::Alias) {
                entry.names.push(n);
            }
        }
        for raw in &r.ids.0 {
            let (Some(kind), Some(number)) = (
                raw.kind.as_deref().and_then(identifier_kind),
                raw.number.as_deref(),
            ) else {
                continue;
            };
            match Identifier::parse(kind, number) {
                Ok(id) => entry.identifiers.push(id),
                Err(_) => self.publication.skipped_identifiers += 1,
            }
        }
        entry.countries = r
            .addresses
            .0
            .iter()
            .filter_map(|a| a.country.as_deref())
            .chain(r.country.as_deref())
            .chain(r.nationalities.0.iter().map(String::as_str))
            .chain(r.citizenships.0.iter().map(String::as_str))
            .filter_map(country)
            .take(MAX_PER_ENTRY)
            .collect();
        if !source.is_empty() {
            entry.programs.push(source.to_string());
        }
        entry.programs.extend(r.programs.0);
        entry.since = r.start_date.as_deref().and_then(start_date);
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
