//! The open database view of a snapshot: look entries up by id, search them by name or by any
//! identifier, filter, page, and export them as JSON lines or CSV.
//!
//! Search is for people and tools browsing the lists, not for screening mail: it is generous
//! with partial names (a one-word query finds every name containing that word) where the
//! screening engine is strict. Everything is in memory and immutable; build a new catalog for a
//! new snapshot.
//!
//! Entries are kept as their canonical JSON in one buffer and decoded only when a result, a page
//! or an export needs them; filters, identifiers and names are flat indexes beside it. A catalog
//! of a whole snapshot takes about the size of the snapshot body plus a few bytes per name token.

mod export;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher, Hash},
    ops::Range,
};

use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, IdentifierKind, ListId, NameKind,
};
use sanctions_snapshot::{
    ListMeta, PublicKey, RangeTable, Snapshot, SnapshotError, SnapshotId, keys_of,
};
use serde::{Deserialize, Serialize};

pub use export::{CSV_HEADER, write_csv, write_jsonl};

/// Most results one search returns.
pub const MAX_LIMIT: usize = 100;
/// Results returned when the query does not say.
pub const DEFAULT_LIMIT: usize = 20;
/// Longest accepted query text, in bytes.
pub const MAX_QUERY: usize = 256;
/// Tokens shared by more names than this are not used to find candidates while a rarer token
/// of the query is available.
pub const MAX_POSTING: usize = 5_000;
/// Most candidate names scored for one query.
pub const MAX_CANDIDATES: usize = 20_000;
/// Lowest [`sanctions_names::coverage`] of the query by a name for the name to be a result.
pub const MIN_COVERAGE: f32 = 0.86;

/// One search.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// A name, part of a name, or an identifier in any common spelling: email address, domain or
    /// URL, LEI, BIC, IMO number, digital currency address, `scheme:number` registration or a
    /// bare registration number. Cut to [`MAX_QUERY`] bytes.
    pub text: String,
    /// Only entries of this list.
    pub list: Option<ListId>,
    /// Only entries of this category.
    pub category: Option<Category>,
    /// Only entries of this kind.
    pub kind: Option<EntityKind>,
    /// Only entries linked to this country.
    pub country: Option<CountryCode>,
    /// Results to skip, for paging.
    pub offset: usize,
    /// Results to return, at most [`MAX_LIMIT`]; 0 means [`DEFAULT_LIMIT`].
    pub limit: usize,
}

/// What made an entry a result.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Matched {
    /// An identifier equal to the query, or the parent domain of the query.
    Identifier {
        /// The entry's identifier.
        identifier: Identifier,
        /// Linked from an open register rather than published by the list.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// A name that covers the query.
    Name {
        /// The entry's name, as written.
        name: String,
        /// Between 0 and 1.
        score: f32,
    },
    /// No query text: every entry passing the filters, in id order.
    Filter,
}

/// One result.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    /// The entry.
    pub entry: Entry,
    /// Why it was found.
    pub matched: Matched,
}

/// The answer to one search.
#[derive(Debug, Clone, Serialize)]
pub struct Results {
    /// Results passing the filters, before paging; capped by the candidate limits.
    pub total: usize,
    /// The page asked for, best first.
    pub results: Vec<Found>,
    /// The query text was taken as an identifier of this kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<IdentifierKind>,
}

/// One indexed name, as other indexes see it.
#[derive(Debug, Clone)]
pub struct NameRef<'a> {
    /// Position of the entry it belongs to, for [`Catalog::entry_at`] and friends.
    pub entry: usize,
    /// Its tokens, as [`sanctions_names::tokens`] gives them.
    pub tokens: Vec<&'a str>,
    /// Every spelling of the entry with these tokens is a weak alias.
    pub weak: bool,
}

#[derive(Debug, Clone, Copy)]
struct Meta {
    countries: u32,
    list: u16,
    country_count: u8,
    category: Category,
    kind: EntityKind,
}

const LINKED: u32 = 1 << 31;
const WEAK: u32 = 1 << 31;
const MAX_ENTRIES: usize = (1 << 31) - 1;

fn hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
}

fn equal_range(index: &[(u64, u32)], hash: u64) -> &[(u64, u32)] {
    let start = index.partition_point(|(h, _)| *h < hash);
    let end = index.partition_point(|(h, _)| *h <= hash);
    &index[start..end]
}

#[derive(Deserialize)]
struct IdOnly {
    id: EntryId,
}

/// Every entry of one snapshot, indexed for lookup and search.
pub struct Catalog {
    snapshot: SnapshotId,
    created: u64,
    lists: Vec<ListMeta>,
    list_ids: Vec<ListId>,
    blob: Vec<u8>,
    offsets: Vec<usize>,
    meta: Vec<Meta>,
    countries: Vec<CountryCode>,
    identifiers: Vec<(u64, u32)>,
    numbers: Vec<(u64, u32)>,
    token_text: String,
    token_spans: Vec<u32>,
    token_order: Vec<u32>,
    posting_spans: Vec<u32>,
    postings: Vec<u32>,
    name_entries: Vec<u32>,
    name_spans: Vec<u32>,
    name_tokens: Vec<u32>,
}

#[derive(Default)]
struct Builder {
    list_ids: Vec<ListId>,
    blob: Vec<u8>,
    offsets: Vec<usize>,
    meta: Vec<Meta>,
    countries: Vec<CountryCode>,
    identifiers: Vec<(u64, u32)>,
    numbers: Vec<(u64, u32)>,
    token_ids: HashMap<String, u32>,
    postings: Vec<Vec<u32>>,
    name_entries: Vec<u32>,
    name_spans: Vec<u32>,
    name_tokens: Vec<u32>,
}

impl Builder {
    fn push(&mut self, e: &Entry) {
        let at = self.meta.len();
        assert!(at < MAX_ENTRIES, "too many entries for one catalog");
        let at = at as u32;
        if self.offsets.is_empty() {
            self.offsets.push(0);
            self.name_spans.push(0);
        }
        serde_json::to_writer(&mut self.blob, e).expect("entry serializes");
        self.offsets.push(self.blob.len());
        if self.list_ids.last() != Some(e.id.list()) {
            self.list_ids.push(e.id.list().clone());
        }
        let countries = &e.countries[..e.countries.len().min(usize::from(u8::MAX))];
        self.meta.push(Meta {
            countries: self.countries.len() as u32,
            list: (self.list_ids.len() - 1) as u16,
            country_count: countries.len() as u8,
            category: e.category,
            kind: e.kind,
        });
        self.countries.extend_from_slice(countries);
        let own = e.identifiers.iter().map(|i| (i, 0));
        let linked = e.linked.iter().map(|l| (&l.identifier, LINKED));
        let mut numbers = HashSet::new();
        for (id, flag) in own.chain(linked) {
            self.identifiers.push((hash_of(id), at | flag));
            if id.kind() == IdentifierKind::Registration
                && let Some((_, number)) = id.value().split_once(':')
                && numbers.insert(number)
            {
                self.numbers.push((hash_of(number), at));
            }
        }
        let mut seen = HashSet::new();
        for n in &e.names {
            let tokens = sanctions_names::tokens(n.text());
            if tokens.is_empty() || !seen.insert(tokens.clone()) {
                continue;
            }
            let name_at = self.name_entries.len() as u32;
            let weak = if n.kind() == NameKind::Weak { WEAK } else { 0 };
            self.name_entries.push(at | weak);
            let mut unique = HashSet::new();
            for t in tokens {
                let next = self.token_ids.len() as u32;
                let id = *self.token_ids.entry(t).or_insert(next);
                if id == next {
                    self.postings.push(Vec::new());
                }
                self.name_tokens.push(id);
                if unique.insert(id) {
                    self.postings[id as usize].push(name_at);
                }
            }
            self.name_spans.push(self.name_tokens.len() as u32);
        }
    }

    fn finish(mut self, snapshot: SnapshotId, created: u64, lists: Vec<ListMeta>) -> Catalog {
        if self.offsets.is_empty() {
            self.offsets.push(0);
            self.name_spans.push(0);
        }
        let mut by_id: Vec<(String, u32)> = self.token_ids.into_iter().collect();
        by_id.sort_unstable_by_key(|(_, id)| *id);
        let mut token_text = String::new();
        let mut token_spans = vec![0u32];
        for (t, _) in &by_id {
            token_text.push_str(t);
            token_spans.push(token_text.len() as u32);
        }
        let mut token_order: Vec<u32> = (0..by_id.len() as u32).collect();
        token_order.sort_unstable_by(|a, b| by_id[*a as usize].0.cmp(&by_id[*b as usize].0));
        drop(by_id);
        let mut posting_spans = vec![0u32];
        let mut postings = Vec::with_capacity(self.postings.iter().map(Vec::len).sum());
        for p in self.postings {
            postings.extend_from_slice(&p);
            posting_spans.push(postings.len() as u32);
        }
        self.identifiers.sort_unstable();
        self.identifiers.dedup();
        self.numbers.sort_unstable();
        self.numbers.dedup();
        self.blob.shrink_to_fit();
        self.countries.shrink_to_fit();
        self.name_tokens.shrink_to_fit();
        token_text.shrink_to_fit();
        Catalog {
            snapshot,
            created,
            lists,
            list_ids: self.list_ids,
            blob: self.blob,
            offsets: self.offsets,
            meta: self.meta,
            countries: self.countries,
            identifiers: self.identifiers,
            numbers: self.numbers,
            token_text,
            token_spans,
            token_order,
            posting_spans,
            postings,
            name_entries: self.name_entries,
            name_spans: self.name_spans,
            name_tokens: self.name_tokens,
        }
    }
}

enum Pending {
    Identifier(Identifier, bool),
    Number(String),
    Name(u32, f32),
}

impl Catalog {
    /// Indexes a snapshot, taking ownership of its entries.
    pub fn new(snapshot: Snapshot) -> Self {
        let id = snapshot.id();
        Catalog::with_id(snapshot, id)
    }

    /// Like [`Catalog::new`] with the snapshot's id already known, as
    /// [`Snapshot::open_with_id`] gives it, which saves serializing the snapshot again.
    pub fn with_id(snapshot: Snapshot, id: SnapshotId) -> Self {
        let mut b = Builder::default();
        for e in &snapshot.entries {
            b.push(e);
        }
        b.finish(id, snapshot.created, snapshot.lists)
    }

    /// Opens sealed snapshot bytes straight into a catalog, one entry at a time, so the
    /// decoded snapshot is never held whole. Fails as [`Snapshot::open_each`] does.
    pub fn open(bytes: &[u8], trusted: Option<&PublicKey>) -> Result<Self, SnapshotError> {
        let mut b = Builder::default();
        let head = Snapshot::open_each(bytes, trusted, &mut |e| b.push(&e))?;
        if let Some(missing) = b
            .list_ids
            .iter()
            .find(|id| !head.lists.iter().any(|l| &l.list == *id))
        {
            return Err(SnapshotError::UnknownList(missing.to_string()));
        }
        Ok(b.finish(head.id, head.created, head.lists))
    }

    /// The snapshot the catalog was built from.
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }

    /// When that snapshot was built, Unix seconds.
    pub fn created(&self) -> u64 {
        self.created
    }

    /// The lists, sorted by id.
    pub fn lists(&self) -> &[ListMeta] {
        &self.lists
    }

    /// The metadata of one list.
    pub fn list(&self, id: &ListId) -> Option<&ListMeta> {
        self.lists.iter().find(|l| &l.list == id)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.meta.len()
    }

    /// No entries at all.
    pub fn is_empty(&self) -> bool {
        self.meta.is_empty()
    }

    /// The canonical JSON of the entry at a position (entries are sorted by id), as the
    /// snapshot holds it. Panics when `at` is not below [`Catalog::len`].
    pub fn json(&self, at: usize) -> &[u8] {
        &self.blob[self.offsets[at]..self.offsets[at + 1]]
    }

    /// The entry at a position, decoded. Panics when `at` is not below [`Catalog::len`].
    pub fn entry_at(&self, at: usize) -> Entry {
        serde_json::from_slice(self.json(at)).expect("catalog holds valid entries")
    }

    /// The id of the entry at a position, decoded without the rest of the entry.
    pub fn id_at(&self, at: usize) -> EntryId {
        serde_json::from_slice::<IdOnly>(self.json(at))
            .expect("catalog holds valid entries")
            .id
    }

    /// The category and kind of the entry at a position, without decoding it.
    pub fn kind_at(&self, at: usize) -> (Category, EntityKind) {
        let m = self.meta[at];
        (m.category, m.kind)
    }

    /// Every entry, sorted by id, decoded one at a time.
    pub fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        (0..self.len()).map(|at| self.entry_at(at))
    }

    /// One entry by id.
    pub fn get(&self, id: &EntryId) -> Option<Entry> {
        let mut lo = 0;
        let mut hi = self.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.id_at(mid).cmp(id) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(self.entry_at(mid)),
            }
        }
        None
    }

    /// The range buckets of the catalog's entries.
    pub fn range(&self) -> RangeTable {
        let mut keys = Vec::new();
        for e in self.entries() {
            keys.extend(keys_of(std::slice::from_ref(&e)));
        }
        RangeTable::new(self.snapshot.clone(), keys)
    }

    fn token(&self, id: u32) -> &str {
        let id = id as usize;
        &self.token_text[self.token_spans[id] as usize..self.token_spans[id + 1] as usize]
    }

    fn token_id(&self, token: &str) -> Option<u32> {
        self.token_order
            .binary_search_by(|id| self.token(*id).cmp(token))
            .ok()
            .map(|i| self.token_order[i])
    }

    fn posting(&self, id: u32) -> &[u32] {
        let id = id as usize;
        &self.postings[self.posting_spans[id] as usize..self.posting_spans[id + 1] as usize]
    }

    fn name_tokens(&self, name_at: u32) -> Vec<&str> {
        let n = name_at as usize;
        self.name_tokens[self.name_spans[n] as usize..self.name_spans[n + 1] as usize]
            .iter()
            .map(|t| self.token(*t))
            .collect()
    }

    fn name_ref(&self, name_at: u32) -> NameRef<'_> {
        let packed = self.name_entries[name_at as usize];
        NameRef {
            entry: (packed & !WEAK) as usize,
            tokens: self.name_tokens(name_at),
            weak: packed & WEAK != 0,
        }
    }

    /// Every indexed name: each distinct token list of each entry, strongest kind first.
    pub fn names(&self) -> impl Iterator<Item = NameRef<'_>> {
        (0..self.name_entries.len() as u32).map(|n| self.name_ref(n))
    }

    /// Number of indexed names.
    pub fn name_count(&self) -> usize {
        self.name_entries.len()
    }

    /// Names sharing at least one token with `tokens`, found through tokens that occur in at
    /// most `max_posting` names; at most `max_candidates`, in index order. For indexes that
    /// score names with their own rules.
    pub fn name_candidates(
        &self,
        tokens: &[String],
        max_posting: usize,
        max_candidates: usize,
    ) -> Vec<NameRef<'_>> {
        let mut at: Vec<u32> = tokens
            .iter()
            .filter_map(|t| self.token_id(t))
            .map(|id| self.posting(id))
            .filter(|p| p.len() <= max_posting)
            .flatten()
            .copied()
            .collect();
        at.sort_unstable();
        at.dedup();
        at.truncate(max_candidates);
        at.into_iter().map(|n| self.name_ref(n)).collect()
    }

    /// Entries per category, for overviews.
    pub fn count_by_category(&self) -> BTreeMap<Category, usize> {
        let mut out = BTreeMap::new();
        for m in &self.meta {
            *out.entry(m.category).or_default() += 1;
        }
        out
    }

    fn keep(&self, query: &Query, at: usize) -> bool {
        let m = self.meta[at];
        let countries = &self.countries
            [m.countries as usize..m.countries as usize + usize::from(m.country_count)];
        query
            .list
            .as_ref()
            .is_none_or(|l| &self.list_ids[usize::from(m.list)] == l)
            && query.category.is_none_or(|c| m.category == c)
            && query.kind.is_none_or(|k| m.kind == k)
            && query.country.is_none_or(|c| countries.contains(&c))
    }

    /// Runs one search. Identifier results come first, then names by score; ties keep id
    /// order. Never fails: a query that matches nothing returns no results. Only the page asked
    /// for is decoded.
    pub fn search(&self, query: &Query) -> Results {
        let mut text = query.text.trim();
        if text.len() > MAX_QUERY {
            let mut cut = MAX_QUERY;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text = &text[..cut];
        }
        let limit = match query.limit {
            0 => DEFAULT_LIMIT,
            n => n.min(MAX_LIMIT),
        };
        if text.is_empty() {
            let all: Vec<usize> = (0..self.len()).filter(|at| self.keep(query, *at)).collect();
            return Results {
                total: all.len(),
                results: all
                    .into_iter()
                    .skip(query.offset)
                    .take(limit)
                    .map(|at| Found {
                        entry: self.entry_at(at),
                        matched: Matched::Filter,
                    })
                    .collect(),
                identifier: None,
            };
        }
        let mut found: Vec<(u32, Pending, f32)> = Vec::new();
        let mut identifier = None;
        let mut seen = HashSet::new();
        for id in identifiers_in(text) {
            for candidate in expand(&id) {
                for &(_, packed) in equal_range(&self.identifiers, hash_of(&candidate)) {
                    let at = packed & !LINKED;
                    let linked = packed & LINKED != 0;
                    if seen.insert(at) {
                        identifier.get_or_insert(id.kind());
                        found.push((
                            at,
                            Pending::Identifier(candidate.clone(), linked),
                            2.0 - f32::from(u8::from(linked)) * 0.5,
                        ));
                    }
                }
            }
        }
        for n in registration_numbers(text) {
            for &(_, at) in equal_range(&self.numbers, hash_of(n.as_str())) {
                if seen.insert(at) {
                    identifier.get_or_insert(IdentifierKind::Registration);
                    found.push((at, Pending::Number(n.clone()), 1.9));
                }
            }
        }
        let tokens = sanctions_names::tokens(text);
        if !tokens.is_empty() {
            let mut best: HashMap<u32, (f32, u32)> = HashMap::new();
            for name_at in self.candidates(&tokens) {
                let n = self.name_ref(name_at);
                let coverage = sanctions_names::coverage(&tokens, &n.tokens);
                if coverage < MIN_COVERAGE {
                    continue;
                }
                let mut score =
                    0.7 * coverage + 0.3 * sanctions_names::similarity(&tokens, &n.tokens);
                if n.weak {
                    score *= 0.95;
                }
                let slot = best.entry(n.entry as u32).or_insert((score, name_at));
                if score > slot.0 {
                    *slot = (score, name_at);
                }
            }
            for (at, (score, name_at)) in best {
                if !seen.contains(&at) {
                    found.push((at, Pending::Name(name_at, score), score));
                }
            }
        }
        found.retain(|(at, _, _)| self.keep(query, *at as usize));
        found.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        Results {
            total: found.len(),
            results: found
                .into_iter()
                .skip(query.offset)
                .take(limit)
                .map(|(at, pending, _)| self.resolve(at as usize, pending))
                .collect(),
            identifier,
        }
    }

    fn resolve(&self, at: usize, pending: Pending) -> Found {
        let entry = self.entry_at(at);
        let matched = match pending {
            Pending::Identifier(identifier, linked) => Matched::Identifier { identifier, linked },
            Pending::Number(n) => entry
                .identifiers
                .iter()
                .chain(entry.linked.iter().map(|l| &l.identifier))
                .find(|i| {
                    i.kind() == IdentifierKind::Registration
                        && i.value().split_once(':').map(|(_, v)| v) == Some(n.as_str())
                })
                .map(|identifier| Matched::Identifier {
                    identifier: identifier.clone(),
                    linked: false,
                })
                .unwrap_or(Matched::Filter),
            Pending::Name(name_at, score) => {
                let indexed = self.name_tokens(name_at);
                let name = entry
                    .names
                    .iter()
                    .find(|n| sanctions_names::tokens(n.text()) == indexed)
                    .map(|n| n.text().to_string())
                    .unwrap_or_default();
                Matched::Name {
                    name,
                    score: (score * 1000.0).round() / 1000.0,
                }
            }
        };
        Found { entry, matched }
    }

    fn candidates(&self, tokens: &[String]) -> Vec<u32> {
        let mut lists: Vec<&[u32]> = tokens
            .iter()
            .filter_map(|t| self.token_id(t))
            .map(|id| self.posting(id))
            .collect();
        lists.sort_by_key(|l| l.len());
        let rare: Vec<&[u32]> = lists
            .iter()
            .copied()
            .filter(|l| l.len() <= MAX_POSTING)
            .collect();
        let chosen = if rare.is_empty() {
            lists.into_iter().take(1).collect()
        } else {
            rare
        };
        let mut out: Vec<u32> = chosen.into_iter().flatten().copied().collect();
        out.sort_unstable();
        out.dedup();
        out.truncate(MAX_CANDIDATES);
        out
    }

    /// Entries at the positions in `range`, as their canonical JSON bytes.
    pub fn json_range(&self, range: Range<usize>) -> impl Iterator<Item = &[u8]> {
        range.map(|at| self.json(at))
    }
}

fn identifiers_in(text: &str) -> Vec<Identifier> {
    let mut out = Vec::new();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if text.contains('@') {
        out.extend(Identifier::email(text));
    }
    if let Some((scheme, number)) = text.split_once(':')
        && scheme.contains('-')
    {
        out.extend(Identifier::registration(scheme, number));
    }
    out.extend(Identifier::lei(&compact));
    out.extend(Identifier::imo(text));
    out.extend(Identifier::bic(&compact));
    if compact.len() >= 25 {
        out.extend(Identifier::crypto(&compact));
    }
    if (text.contains('.') || text.contains("://")) && !text.contains(' ') {
        out.extend(Identifier::domain(text));
    }
    out
}

fn registration_numbers(text: &str) -> Vec<String> {
    let n: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !"-./".contains(*c))
        .collect::<String>()
        .to_ascii_uppercase();
    let digits = n.bytes().filter(u8::is_ascii_digit).count();
    if n.len() < 5 || n.len() > 32 || !n.bytes().all(|b| b.is_ascii_alphanumeric()) || digits < 4 {
        return Vec::new();
    }
    let mut out = vec![n.clone()];
    if digits == n.len() && n.len() < 8 {
        out.push(format!("{n:0>8}"));
    }
    out
}

fn expand(id: &Identifier) -> Vec<Identifier> {
    let mut out = vec![id.clone()];
    match id.kind() {
        IdentifierKind::Email => {
            if let Some(d) = id.domain_part() {
                out.extend(parent_domains(d));
            }
        }
        IdentifierKind::Domain => {
            out.extend(parent_domains(id.value()).into_iter().skip(1));
        }
        IdentifierKind::Bic => out.extend(id.bic_head_office()),
        _ => {}
    }
    out
}

fn parent_domains(host: &str) -> Vec<Identifier> {
    let mut out = Vec::new();
    let mut rest = host;
    loop {
        if let Ok(d) = Identifier::domain(rest) {
            out.push(d);
        }
        match rest.split_once('.') {
            Some((_, tail)) if tail.contains('.') => rest = tail,
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests;
