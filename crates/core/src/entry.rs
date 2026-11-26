use std::{fmt, str::FromStr, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{Category, CoreError, Identifier, ListId, error::cut};

/// Longest accepted local part of an entry id, in bytes.
pub const MAX_LOCAL_ID_LEN: usize = 64;
/// Longest accepted name, in characters, after whitespace is collapsed.
pub const MAX_NAME_LEN: usize = 256;

/// The id of one entry: its list and the publisher's own id, written `us-ofac-sdn:12345`.
///
/// The local part is 1 to [`MAX_LOCAL_ID_LEN`] bytes of ASCII letters, digits and `.` `_` `-` `/` `:`.
/// Stable across publications as long as the publisher keeps its own ids. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EntryId {
    list: ListId,
    local: Arc<str>,
}

impl EntryId {
    /// Validates the publisher's id and joins it to a list.
    pub fn new(list: ListId, local: &str) -> Result<Self, CoreError> {
        let valid = !local.is_empty()
            && local.len() <= MAX_LOCAL_ID_LEN
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b));
        if valid {
            Ok(EntryId {
                list,
                local: local.into(),
            })
        } else {
            Err(CoreError::InvalidEntryId(cut(local)))
        }
    }

    /// The list the entry belongs to.
    pub fn list(&self) -> &ListId {
        &self.list
    }

    /// The publisher's own id.
    pub fn local(&self) -> &str {
        &self.local
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.list, self.local)
    }
}

impl FromStr for EntryId {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (list, local) = s
            .split_once(':')
            .ok_or_else(|| CoreError::InvalidEntryId(cut(s)))?;
        EntryId::new(ListId::new(list)?, local)
    }
}

impl TryFrom<String> for EntryId {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<EntryId> for String {
    fn from(value: EntryId) -> Self {
        value.to_string()
    }
}

/// What an entry describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// A natural person.
    Person,
    /// A company, government body, group or other legal entity.
    Organization,
    /// A ship.
    Vessel,
    /// An aircraft.
    Aircraft,
    /// The publisher does not say.
    Unknown,
}

/// How a publisher qualifies a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameKind {
    /// The main name of the entry.
    Primary,
    /// A good quality alias, former name or other spelling.
    Alias,
    /// A low quality alias the publisher itself flags as weak; matched only on demand.
    Weak,
}

/// A name of an entry as the publisher wrote it, with whitespace collapsed.
///
/// Guaranteed non-empty and at most [`MAX_NAME_LEN`] characters. Normalization for matching
/// happens elsewhere; this keeps the original spelling for display.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "RawName")]
pub struct Name {
    text: Arc<str>,
    kind: NameKind,
}

#[derive(Deserialize)]
struct RawName {
    text: String,
    kind: NameKind,
}

impl TryFrom<RawName> for Name {
    type Error = CoreError;

    fn try_from(raw: RawName) -> Result<Self, Self::Error> {
        Name::new(&raw.text, raw.kind)
    }
}

impl Name {
    /// Trims the text, collapses runs of whitespace to one space and validates the length.
    pub fn new(text: &str, kind: NameKind) -> Result<Self, CoreError> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || text.chars().count() > MAX_NAME_LEN {
            return Err(CoreError::InvalidName);
        }
        Ok(Name {
            text: text.into(),
            kind,
        })
    }

    /// The name as written by the publisher.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How the publisher qualifies it.
    pub fn kind(&self) -> NameKind {
        self.kind
    }
}

/// An ISO 3166-1 alpha-2 country code, uppercase.
///
/// Only the shape is checked: two ASCII letters. Publishers use codes for places that are not
/// sovereign states, and those are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CountryCode([u8; 2]);

impl CountryCode {
    /// Validates and uppercases a code.
    pub fn new(code: &str) -> Result<Self, CoreError> {
        match code.trim().as_bytes() {
            [a, b] if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() => Ok(CountryCode([
                a.to_ascii_uppercase(),
                b.to_ascii_uppercase(),
            ])),
            _ => Err(CoreError::InvalidCountry(cut(code))),
        }
    }

    /// The code as a string.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("ASCII letters")
    }
}

impl fmt::Display for CountryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for CountryCode {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        CountryCode::new(&value)
    }
}

impl From<CountryCode> for String {
    fn from(value: CountryCode) -> Self {
        value.to_string()
    }
}

/// One entry of one list: who or what is listed, under which category, and how to recognize it.
///
/// Fields are public plain data. [`Entry::tidy`] sorts and deduplicates the collections; sources
/// call it before handing an entry on, so equal entries compare equal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The entry's id, which also names its list.
    pub id: EntryId,
    /// What being on the list means.
    pub category: Category,
    /// What the entry describes.
    pub kind: EntityKind,
    /// Names, primary first after [`Entry::tidy`].
    #[serde(default)]
    pub names: Vec<Name>,
    /// Exactly matchable identifiers, normalized.
    #[serde(default)]
    pub identifiers: Vec<Identifier>,
    /// Countries the publisher links to the entry: nationality, registration, address.
    #[serde(default)]
    pub countries: Vec<CountryCode>,
    /// The publisher's sanctions programmes or legal bases, as written, such as `RUSSIA-EO14024`;
    /// for insolvency, the kind of proceedings, such as `Liquidation`.
    #[serde(default)]
    pub programs: Vec<String>,
    /// When the entry was listed or its proceedings opened, `YYYY-MM-DD`, if the publisher says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The publisher's own page for this entry, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Identifiers the publisher does not give but an open register links to the entry, such as
    /// the website Wikidata records for a company number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<LinkedIdentifier>,
}

/// An identifier linked to an entry from an open register rather than published by the list.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LinkedIdentifier {
    /// The identifier, normalized.
    pub identifier: Identifier,
    /// Where the link comes from, such as `wikidata:Q42` or `gleif`.
    pub via: String,
}

impl Entry {
    /// An entry with no names, identifiers, countries or programmes yet.
    pub fn new(id: EntryId, category: Category, kind: EntityKind) -> Self {
        Entry {
            id,
            category,
            kind,
            names: Vec::new(),
            identifiers: Vec::new(),
            countries: Vec::new(),
            programs: Vec::new(),
            since: None,
            link: None,
            linked: Vec::new(),
        }
    }

    /// Sorts names (primary, then alias, then weak; stable within a kind) and sorts and
    /// deduplicates identifiers, countries and programmes; drops linked identifiers the entry
    /// already publishes and keeps one link per identifier. A name repeated with the same text keeps
    /// its strongest kind.
    pub fn tidy(&mut self) {
        self.names.sort_by_key(|n| n.kind);
        let mut seen = std::collections::HashSet::new();
        self.names.retain(|n| seen.insert(n.text.clone()));
        self.identifiers.sort();
        self.identifiers.dedup();
        self.countries.sort();
        self.countries.dedup();
        self.programs.retain(|p| !p.trim().is_empty());
        for p in &mut self.programs {
            *p = p.trim().to_string();
        }
        self.programs.sort();
        self.programs.dedup();
        self.linked
            .retain(|l| !self.identifiers.contains(&l.identifier));
        self.linked.sort();
        self.linked.dedup_by(|a, b| a.identifier == b.identifier);
    }

    /// The primary name, or the first name of any kind.
    pub fn primary_name(&self) -> Option<&Name> {
        self.names
            .iter()
            .find(|n| n.kind == NameKind::Primary)
            .or_else(|| self.names.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> ListId {
        ListId::new("us-ofac-sdn").unwrap()
    }

    #[test]
    fn entry_ids_round_trip() {
        let id = EntryId::new(list(), "12345").unwrap();
        assert_eq!(id.to_string(), "us-ofac-sdn:12345");
        assert_eq!("us-ofac-sdn:12345".parse::<EntryId>().unwrap(), id);
        let eu: EntryId = "eu-fsf:EU.1234.56".parse().unwrap();
        assert_eq!(eu.local(), "EU.1234.56");
        let colon: EntryId = "un-sc:QDi.001:a".parse().unwrap();
        assert_eq!(colon.local(), "QDi.001:a");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<EntryId>(&json).unwrap(), id);
    }

    #[test]
    fn bad_entry_ids() {
        for bad in ["12345", "us-ofac-sdn:", "us-ofac-sdn:a b", "US:1"] {
            assert!(bad.parse::<EntryId>().is_err(), "{bad:?}");
        }
        assert!(EntryId::new(list(), &"9".repeat(65)).is_err());
    }

    #[test]
    fn names_collapse_whitespace() {
        let n = Name::new("  Example\t Trading \n Company ", NameKind::Alias).unwrap();
        assert_eq!(n.text(), "Example Trading Company");
        assert!(Name::new(" \n ", NameKind::Primary).is_err());
        assert!(Name::new(&"a".repeat(257), NameKind::Primary).is_err());
        assert!(serde_json::from_str::<Name>(r#"{"text":"  ","kind":"primary"}"#).is_err());
    }

    #[test]
    fn country_codes() {
        assert_eq!(CountryCode::new("ir").unwrap().as_str(), "IR");
        assert!(CountryCode::new("IRN").is_err());
        assert!(CountryCode::new("1A").is_err());
    }

    #[test]
    fn tidy_orders_and_dedups() {
        let mut e = Entry::new(
            EntryId::new(list(), "1").unwrap(),
            Category::Sanction,
            EntityKind::Organization,
        );
        e.names = vec![
            Name::new("Example Shipping", NameKind::Weak).unwrap(),
            Name::new("Example Holdings", NameKind::Primary).unwrap(),
            Name::new("Example Shipping", NameKind::Alias).unwrap(),
        ];
        e.identifiers = vec![
            Identifier::domain("example.org").unwrap(),
            Identifier::domain("https://www.example.org/").unwrap(),
        ];
        e.countries = vec![
            CountryCode::new("ir").unwrap(),
            CountryCode::new("IR").unwrap(),
        ];
        e.programs = vec![" IRAN ".into(), "IRAN".into(), "".into()];
        e.tidy();
        let names: Vec<_> = e.names.iter().map(|n| (n.text(), n.kind())).collect();
        assert_eq!(
            names,
            [
                ("Example Holdings", NameKind::Primary),
                ("Example Shipping", NameKind::Alias)
            ]
        );
        assert_eq!(e.identifiers.len(), 1);
        assert_eq!(e.countries.len(), 1);
        assert_eq!(e.programs, ["IRAN"]);
        assert_eq!(e.primary_name().unwrap().text(), "Example Holdings");
    }

    #[test]
    fn entry_json_round_trip() {
        let mut e = Entry::new(
            EntryId::new(list(), "7").unwrap(),
            Category::ExportControl,
            EntityKind::Person,
        );
        e.names
            .push(Name::new("Jane Example", NameKind::Primary).unwrap());
        e.identifiers
            .push(Identifier::email("jane@example.com").unwrap());
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(serde_json::from_str::<Entry>(&json).unwrap(), e);
    }
}
