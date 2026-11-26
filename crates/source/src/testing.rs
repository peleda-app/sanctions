//! A fake source and the conformance suite every source runs.

use std::collections::HashSet;

use sanctions_core::{
    Category, EntityKind, Entry, EntryId, Identifier, IdentifierKind, ListId, Name, NameKind,
};

use crate::{Publication, Sink, Source, SourceError, SourceInfo, collect};

/// A source over a tiny line format, for tests of code that consumes sources.
///
/// ```text
/// # comments and blank lines are ignored
/// <local id>|<person|organization|vessel|aircraft|unknown>|<name>;<alias>...|<kind>:<value>,...
/// END <number of entries>
/// ```
///
/// The first name is primary, the rest are aliases. The `END` line is required, so a truncated
/// input is malformed.
pub struct FakeSource {
    info: SourceInfo,
}

impl FakeSource {
    /// A fake source for `list` with entries of `category`.
    pub fn new(list: &str, category: Category) -> Self {
        FakeSource {
            info: SourceInfo {
                list: ListId::new(list).expect("valid list id"),
                category,
                publisher: "Example Publisher".into(),
                title: "Example List".into(),
                url: "https://example.org/list.txt".into(),
                license: "Example Licence".into(),
            },
        }
    }
}

impl Source for FakeSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn parse(
        &self,
        input: &mut dyn std::io::BufRead,
        sink: &mut Sink<'_>,
    ) -> Result<Publication, SourceError> {
        let mut publication = Publication::default();
        let mut ended = false;
        let mut line = String::new();
        let mut number = 0u64;
        loop {
            line.clear();
            let read = input.read_line(&mut line).map_err(|e| match e.kind() {
                std::io::ErrorKind::InvalidData => {
                    SourceError::Malformed(format!("line {}: not UTF-8", number + 1))
                }
                kind => SourceError::Read(kind.to_string()),
            })?;
            if read == 0 {
                break;
            }
            number += 1;
            let text = line.trim();
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            if ended {
                return Err(SourceError::Malformed(format!(
                    "line {number}: data after END"
                )));
            }
            if let Some(count) = text.strip_prefix("END ") {
                let count: u64 = count
                    .parse()
                    .map_err(|_| SourceError::Malformed(format!("line {number}: bad END")))?;
                if count != publication.entries {
                    return Err(SourceError::Malformed(format!(
                        "line {number}: END count differs"
                    )));
                }
                ended = true;
                continue;
            }
            let fields: Vec<&str> = text.split('|').collect();
            let [local, kind, names, identifiers] = fields[..] else {
                return Err(SourceError::Malformed(format!(
                    "line {number}: expected 4 fields"
                )));
            };
            let Ok(id) = EntryId::new(self.info.list.clone(), local) else {
                publication.skipped_records += 1;
                continue;
            };
            let kind = match kind {
                "person" => EntityKind::Person,
                "organization" => EntityKind::Organization,
                "vessel" => EntityKind::Vessel,
                "aircraft" => EntityKind::Aircraft,
                "unknown" => EntityKind::Unknown,
                _ => return Err(SourceError::Malformed(format!("line {number}: bad kind"))),
            };
            let mut entry = Entry::new(id, self.info.category, kind);
            for (i, name) in names.split(';').enumerate() {
                let kind = if i == 0 {
                    NameKind::Primary
                } else {
                    NameKind::Alias
                };
                if let Ok(name) = Name::new(name, kind) {
                    entry.names.push(name);
                }
            }
            for item in identifiers.split(',').filter(|s| !s.is_empty()) {
                let parsed = item.split_once(':').and_then(|(k, v)| {
                    let kind = match k {
                        "email" => IdentifierKind::Email,
                        "domain" => IdentifierKind::Domain,
                        "crypto" => IdentifierKind::Crypto,
                        "bic" => IdentifierKind::Bic,
                        "imo" => IdentifierKind::Imo,
                        "lei" => IdentifierKind::Lei,
                        "registration" => IdentifierKind::Registration,
                        _ => return None,
                    };
                    Identifier::parse(kind, v).ok()
                });
                match parsed {
                    Some(id) => entry.identifiers.push(id),
                    None => publication.skipped_identifiers += 1,
                }
            }
            if entry.names.is_empty() && entry.identifiers.is_empty() {
                publication.skipped_records += 1;
                continue;
            }
            entry.tidy();
            sink(entry)?;
            publication.entries += 1;
        }
        if !ended {
            return Err(SourceError::Malformed("missing END".into()));
        }
        Ok(publication)
    }
}

/// Runs the conformance suite against `source` with a valid, non-empty `publication` in its format.
///
/// Panics with the broken guarantee. Checks: request headers are HTTP tokens with visible ASCII
/// values; the publication parses; every entry has the source's
/// list, a unique id, is tidy and has a name or identifier; the entry count matches; a second
/// parse is identical; empty, garbage and truncated inputs are malformed; a sink error stops the
/// parse and comes back unchanged.
pub fn conformance(source: &dyn Source, publication: &[u8]) {
    let info = source.info().clone();
    for (name, value) in source.headers() {
        assert!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)),
            "header name {name:?} is an HTTP token"
        );
        assert!(
            value.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
            "header {name} has a visible ASCII value"
        );
    }
    let (meta, entries) = collect(source, &mut &publication[..]).expect("valid publication parses");
    assert!(!entries.is_empty(), "valid publication has entries");
    assert_eq!(
        meta.entries,
        entries.len() as u64,
        "entry count matches the sink"
    );

    let mut ids = HashSet::new();
    for e in &entries {
        assert_eq!(
            e.id.list(),
            &info.list,
            "entry {} carries the source's list",
            e.id
        );
        assert!(ids.insert(e.id.clone()), "entry id {} is unique", e.id);
        assert!(
            !e.names.is_empty() || !e.identifiers.is_empty(),
            "entry {} has a name or identifier",
            e.id
        );
        let mut tidy = e.clone();
        tidy.tidy();
        assert_eq!(&tidy, e, "entry {} is tidy", e.id);
    }

    let (meta_again, again) = collect(source, &mut &publication[..]).expect("second parse");
    assert_eq!(meta_again, meta, "same publication metadata twice");
    assert_eq!(again, entries, "same entries twice");

    for (what, input) in [
        ("empty", &b""[..]),
        ("garbage", &b"\x00\xffnot a publication\n"[..]),
    ] {
        match collect(source, &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{what} input is malformed, got {other:?}"),
        }
    }

    let end = publication
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .expect("non-blank publication");
    for cut in [end, publication.len() / 2, publication.len() / 3] {
        match collect(source, &mut &publication[..cut]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!(
                "publication cut at {cut} of {} is malformed, got {other:?}",
                publication.len()
            ),
        }
    }

    let stop = SourceError::Stopped("conformance".into());
    let result = source.parse(&mut &publication[..], &mut |_| Err(stop.clone()));
    assert_eq!(result, Err(stop), "a sink error stops the parse unchanged");
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
# invented entries
1|organization|Example Trading Company;Example Trading Co|domain:https://www.example.org/,email:Sales@Example.org
2|person|Jane Example|
3|vessel|Example Star|imo:IMO 1234567,imo:1234568
4|unknown||
END 3
";

    #[test]
    fn fake_source_conforms() {
        conformance(
            &FakeSource::new("example-list", Category::Sanction),
            LIST.as_bytes(),
        );
    }

    #[test]
    fn fake_source_parses() {
        let source = FakeSource::new("example-list", Category::ExportControl);
        let (meta, entries) = collect(&source, &mut LIST.as_bytes()).unwrap();
        assert_eq!(meta.entries, 3);
        assert_eq!(meta.skipped_records, 1);
        assert_eq!(meta.skipped_identifiers, 1);
        assert_eq!(entries[0].id.to_string(), "example-list:1");
        assert_eq!(entries[0].category, Category::ExportControl);
        assert_eq!(
            entries[0].primary_name().unwrap().text(),
            "Example Trading Company"
        );
        let values: Vec<_> = entries[0]
            .identifiers
            .iter()
            .map(|i| i.to_string())
            .collect();
        assert_eq!(values, ["email:sales@example.org", "domain:example.org"]);
        assert_eq!(entries[2].identifiers.len(), 1);
    }
}
