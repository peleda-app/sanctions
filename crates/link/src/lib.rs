//! Links list entries to identifiers their publishers do not give, from open registers.
//!
//! - **GLEIF** BIC-to-LEI relationship file (CC0): an entry with a BIC gains the LEI of that
//!   bank, and one with an LEI gains its BICs. GLEIF maintains the mapping with SWIFT, so these
//!   links are taken as they are.
//! - **Wikidata** (CC0): an entry whose LEI, UK company number, SIREN or BIC is recorded on a
//!   Wikidata item gains the item's official websites (and its other identifiers), but only if
//!   one of the item's labels names the same company as one of the entry's names. Wikidata is
//!   edited by anyone and carries mistakes, such as a bank's BIC on an unrelated company.
//!
//! Only organizations and entries of unknown kind are linked. Linked identifiers are kept apart
//! from the publisher's own ([`Entry::linked`]) and never hold mail. No I/O: the caller downloads
//! the files and runs the queries this crate writes.

mod csv;

use std::{
    collections::{BTreeSet, HashMap},
    io::BufRead,
};

use sanctions_core::{EntityKind, Entry, Identifier, IdentifierKind, LinkedIdentifier};

/// Most rows read from one register file.
pub const MAX_ROWS: u64 = 2_000_000;
/// Most websites taken from one Wikidata item.
pub const MAX_SITES_PER_ITEM: usize = 4;
/// Most items one labels query asks for.
pub const LABELS_BATCH: usize = 300;
/// Lowest [`sanctions_names::containment`] between a Wikidata label and an entry name for the
/// item to count as the same company.
pub const MIN_NAME_MATCH: f32 = 0.88;

/// Where the GLEIF BIC-to-LEI relationship file is published: a zip holding one CSV.
pub const GLEIF_BIC_LEI_URL: &str = "https://mapping.gleif.org/api/v2/bic-lei/latest/download";
/// The Wikidata SPARQL endpoint.
pub const WIKIDATA_SPARQL_URL: &str = "https://query.wikidata.org/sparql";

/// The SPARQL query whose CSV result [`Wikidata::parse`] reads: every item with an official
/// website and an LEI, UK company number, SIREN or BIC. Truthy statements only, so deprecated
/// websites are left out.
pub const WIKIDATA_QUERY: &str = "SELECT ?i ?lei ?crn ?siren ?bic ?w WHERE { \
{ ?i wdt:P1278 ?lei } UNION { ?i wdt:P2622 ?crn } UNION { ?i wdt:P1616 ?siren } UNION { ?i wdt:P2627 ?bic } \
?i wdt:P856 ?w . }";

/// Why a register file could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// Not the expected CSV.
    #[error("malformed register file: {0}")]
    Malformed(String),
    /// Reading failed.
    #[error("read failed: {0}")]
    Read(String),
    /// More than [`MAX_ROWS`] rows.
    #[error("more than {MAX_ROWS} rows")]
    TooMany,
}

/// The GLEIF BIC-to-LEI relationships.
#[derive(Debug, Default)]
pub struct Gleif {
    links: HashMap<Identifier, Vec<Identifier>>,
    rows: u64,
}

impl Gleif {
    /// Reads the CSV inside the published zip (`LEI,BIC` header). Rows with an invalid LEI or
    /// BIC are skipped.
    pub fn parse(input: &mut dyn BufRead) -> Result<Self, LinkError> {
        let mut r = csv::Reader::new(input)?;
        let (lei_at, bic_at) = (r.column("lei")?, r.column("bic")?);
        let mut g = Gleif::default();
        while let Some(f) = r.next_fields()? {
            if r.row > MAX_ROWS {
                return Err(LinkError::TooMany);
            }
            let (Some(lei), Some(bic)) = (f.get(lei_at), f.get(bic_at)) else {
                continue;
            };
            let (Ok(lei), Ok(bic)) = (Identifier::lei(lei), Identifier::bic(bic)) else {
                continue;
            };
            g.rows += 1;
            g.links.entry(lei.clone()).or_default().push(bic.clone());
            g.links.entry(bic).or_default().push(lei);
        }
        Ok(g)
    }

    /// Valid relationships read.
    pub fn len(&self) -> u64 {
        self.rows
    }

    /// Whether none were read.
    pub fn is_empty(&self) -> bool {
        self.rows == 0
    }
}

struct Item {
    qid: Box<str>,
    keys: Vec<Identifier>,
    sites: Vec<Identifier>,
}

/// Wikidata items with an official website and an identifier lists also carry.
#[derive(Default)]
pub struct Wikidata {
    items: Vec<Item>,
    by_qid: HashMap<Box<str>, u32>,
    by_key: HashMap<Identifier, Vec<u32>>,
}

fn qid(uri: &str) -> Option<&str> {
    let q = uri.rsplit('/').next()?;
    (q.len() > 1 && q.starts_with('Q') && q[1..].bytes().all(|b| b.is_ascii_digit())).then_some(q)
}

impl Wikidata {
    /// Reads the CSV result of [`WIKIDATA_QUERY`]. Values that fail normalization, and websites
    /// on shared hosts, are skipped.
    pub fn parse(input: &mut dyn BufRead) -> Result<Self, LinkError> {
        let mut r = csv::Reader::new(input)?;
        let i_at = r.column("i")?;
        let w_at = r.column("w")?;
        let keyed = [
            (r.column("lei")?, IdentifierKind::Lei, ""),
            (r.column("crn")?, IdentifierKind::Registration, "gb-crn"),
            (r.column("siren")?, IdentifierKind::Registration, "fr-siren"),
            (r.column("bic")?, IdentifierKind::Bic, ""),
        ];
        let mut w = Wikidata::default();
        while let Some(f) = r.next_fields()? {
            if r.row > MAX_ROWS {
                return Err(LinkError::TooMany);
            }
            let Some(q) = f.get(i_at).and_then(|u| qid(u)) else {
                continue;
            };
            let at = match w.by_qid.get(q) {
                Some(&at) => at,
                None => {
                    let at = w.items.len() as u32;
                    w.items.push(Item {
                        qid: q.into(),
                        keys: Vec::new(),
                        sites: Vec::new(),
                    });
                    w.by_qid.insert(q.into(), at);
                    at
                }
            };
            let item = &mut w.items[at as usize];
            for (col, kind, scheme) in keyed {
                let Some(v) = f.get(col).filter(|v| !v.is_empty()) else {
                    continue;
                };
                let id = match kind {
                    IdentifierKind::Registration => Identifier::registration(scheme, v),
                    _ => Identifier::parse(kind, v),
                };
                if let Ok(id) = id
                    && !item.keys.contains(&id)
                {
                    item.keys.push(id.clone());
                    w.by_key.entry(id).or_default().push(at);
                }
            }
            if let Some(Ok(site)) = f.get(w_at).map(|v| Identifier::domain(v))
                && !item.sites.contains(&site)
                && item.sites.len() < MAX_SITES_PER_ITEM
            {
                item.sites.push(site);
            }
        }
        Ok(w)
    }

    /// Items read.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether none were read.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The ids of every item that some entry points at, sorted; fetch their labels with
    /// [`labels_query`] in batches of [`LABELS_BATCH`].
    pub fn candidates(&self, entries: &[Entry], gleif: Option<&Gleif>) -> Vec<String> {
        let mut out = BTreeSet::new();
        for e in entries.iter().filter(|e| linkable(e)) {
            for key in lookup_keys(e, gleif) {
                for &at in self.by_key.get(&key).into_iter().flatten() {
                    out.insert(self.items[at as usize].qid.to_string());
                }
            }
        }
        out.into_iter().collect()
    }
}

/// The SPARQL query for the labels and aliases of some items, in English, French, German and
/// Russian, answered as CSV with columns `i` and `l` for [`Labels::parse`].
pub fn labels_query(qids: &[String]) -> String {
    let values: Vec<String> = qids
        .iter()
        .filter(|q| qid(q).is_some())
        .map(|q| format!("wd:{q}"))
        .collect();
    format!(
        "SELECT ?i ?l WHERE {{ VALUES ?i {{ {} }} {{ ?i rdfs:label ?l }} UNION {{ ?i skos:altLabel ?l }} \
FILTER(LANG(?l) IN (\"en\",\"fr\",\"de\",\"ru\")) }}",
        values.join(" ")
    )
}

/// Labels of Wikidata items, tokenized for comparison.
#[derive(Default)]
pub struct Labels(HashMap<String, Vec<Vec<String>>>);

impl Labels {
    /// Adds the CSV result of one [`labels_query`].
    pub fn parse(&mut self, input: &mut dyn BufRead) -> Result<(), LinkError> {
        let mut r = csv::Reader::new(input)?;
        let (i_at, l_at) = (r.column("i")?, r.column("l")?);
        while let Some(f) = r.next_fields()? {
            if r.row > MAX_ROWS {
                return Err(LinkError::TooMany);
            }
            let (Some(q), Some(l)) = (f.get(i_at).and_then(|u| qid(u)), f.get(l_at)) else {
                continue;
            };
            let tokens = sanctions_names::tokens(l);
            if tokens.is_empty() {
                continue;
            }
            let labels = self.0.entry(q.to_string()).or_default();
            if !labels.contains(&tokens) {
                labels.push(tokens);
            }
        }
        Ok(())
    }

    /// Items with at least one label.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What [`link`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinkStats {
    /// Identifiers linked from GLEIF.
    pub gleif: u64,
    /// Identifiers linked from Wikidata.
    pub wikidata: u64,
    /// Entries that gained at least one linked identifier.
    pub entries: u64,
    /// Wikidata items an entry pointed at but whose labels named another company.
    pub rejected_by_name: u64,
}

fn linkable(e: &Entry) -> bool {
    matches!(e.kind, EntityKind::Organization | EntityKind::Unknown)
}

fn own_keys(e: &Entry) -> Vec<Identifier> {
    let mut out = Vec::new();
    for id in &e.identifiers {
        match id.kind() {
            IdentifierKind::Lei | IdentifierKind::Registration => out.push(id.clone()),
            IdentifierKind::Bic => {
                out.push(id.clone());
                out.extend(id.bic_head_office());
            }
            _ => {}
        }
    }
    out
}

fn gleif_links(e: &Entry, gleif: Option<&Gleif>) -> Vec<Identifier> {
    let Some(g) = gleif else { return Vec::new() };
    let mut out: Vec<Identifier> = own_keys(e)
        .iter()
        .flat_map(|k| g.links.get(k).into_iter().flatten().cloned())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn lookup_keys(e: &Entry, gleif: Option<&Gleif>) -> Vec<Identifier> {
    let mut keys = own_keys(e);
    keys.extend(gleif_links(e, gleif));
    keys.sort();
    keys.dedup();
    keys
}

/// Adds linked identifiers to every linkable entry and tidies it. Links an entry already had
/// are replaced, so the result depends only on the registers given.
pub fn link(
    entries: &mut [Entry],
    gleif: Option<&Gleif>,
    wikidata: Option<(&Wikidata, &Labels)>,
) -> LinkStats {
    let mut stats = LinkStats::default();
    for e in entries.iter_mut().filter(|e| linkable(e)) {
        let mut linked = Vec::new();
        for id in gleif_links(e, gleif) {
            linked.push(LinkedIdentifier {
                identifier: id,
                via: "gleif".into(),
            });
        }
        if let Some((w, labels)) = wikidata {
            let names: Vec<Vec<String>> = e
                .names
                .iter()
                .map(|n| sanctions_names::tokens(n.text()))
                .filter(|t| !t.is_empty())
                .collect();
            let mut items = BTreeSet::new();
            for key in lookup_keys(e, gleif) {
                items.extend(w.by_key.get(&key).into_iter().flatten().copied());
            }
            for at in items {
                let item = &w.items[at as usize];
                let same = labels.0.get(&*item.qid).is_some_and(|ls| {
                    ls.iter().any(|l| {
                        names
                            .iter()
                            .any(|n| sanctions_names::containment(l, n) >= MIN_NAME_MATCH)
                    })
                });
                if !same {
                    stats.rejected_by_name += 1;
                    continue;
                }
                let via = format!("wikidata:{}", item.qid);
                for id in item.sites.iter().chain(&item.keys) {
                    linked.push(LinkedIdentifier {
                        identifier: id.clone(),
                        via: via.clone(),
                    });
                }
            }
        }
        e.linked = linked;
        e.tidy();
        if !e.linked.is_empty() {
            stats.entries += 1;
        }
        for l in &e.linked {
            if l.via == "gleif" {
                stats.gleif += 1;
            } else {
                stats.wikidata += 1;
            }
        }
    }
    stats
}

#[cfg(test)]
mod tests;
