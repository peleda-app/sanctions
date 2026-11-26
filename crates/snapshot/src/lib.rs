//! Snapshots of every list, signed deltas between them, and the range buckets the hosted service
//! publishes.
//!
//! A snapshot is canonical JSON: lists sorted by id, entries tidy and sorted by id, so the same
//! content always gives the same bytes and the same [`SnapshotId`]. On disk and on the wire it is
//! sealed: a format line, an ed25519 signature line (or `unsigned`), then the body.

mod range;
mod seal;
mod stream;

use std::collections::{BTreeMap, BTreeSet};

use sanctions_core::{Category, EntityKind, Entry, EntryId, Key, ListId, MatchKind, NameKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use range::{RANGE_RESPONSE_BLOCK, RangeBucket, RangeHit, RangeRecord, RangeTable};
pub use seal::{PublicKey, SecretKey};
pub use stream::SnapshotHead;

/// Version of the snapshot body and of the identifier normalization behind its keys.
pub const FORMAT: u32 = 1;

/// Why a snapshot or delta could not be built, opened or applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    /// The bytes are not a sealed snapshot or delta of a known format.
    #[error("malformed: {0}")]
    Malformed(String),
    /// A trusted key was given and the signature is missing or does not verify.
    #[error("signature missing or invalid")]
    BadSignature,
    /// An entry belongs to a list the snapshot does not describe.
    #[error("entry {0} has no list metadata")]
    UnknownList(String),
    /// The delta starts from another snapshot, or applying it did not give the snapshot it names.
    #[error("delta does not fit this snapshot")]
    DeltaMismatch,
    /// A key is not valid hex of the right length.
    #[error("invalid key")]
    InvalidKey,
}

/// The SHA-256 of a snapshot body, as 64 lowercase hex characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotId(String);

impl SnapshotId {
    fn of(body: &[u8]) -> Self {
        SnapshotId(hex(&Sha256::digest(body)))
    }

    /// The id as hex.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SnapshotId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a snapshot knows about one list: where it came from and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMeta {
    /// The list.
    pub list: ListId,
    /// The category of the list's entries.
    pub category: Category,
    /// Who publishes it.
    pub publisher: String,
    /// Its title.
    pub title: String,
    /// Where it was downloaded from.
    pub url: String,
    /// Its licence or reuse terms.
    pub license: String,
    /// The publication date the publisher states, `YYYY-MM-DD`.
    pub published: Option<String>,
    /// When it was downloaded, Unix seconds.
    pub fetched: u64,
    /// Entries taken from it.
    pub entries: u64,
}

/// Every entry of every list at one moment, with provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// [`FORMAT`] when built.
    pub format: u32,
    /// When it was built, Unix seconds.
    pub created: u64,
    /// The lists, sorted by id.
    pub lists: Vec<ListMeta>,
    /// The entries, tidy and sorted by id, one per id.
    pub entries: Vec<Entry>,
}

/// The changes between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    /// [`FORMAT`] when built.
    pub format: u32,
    /// The snapshot it applies to.
    pub from: SnapshotId,
    /// The snapshot applying it gives.
    pub to: SnapshotId,
    /// `created` of the newer snapshot.
    pub created: u64,
    /// The newer snapshot's lists.
    pub lists: Vec<ListMeta>,
    /// Entries gone from the newer snapshot.
    pub removed: Vec<EntryId>,
    /// Entries new or changed in the newer snapshot.
    pub upserted: Vec<Entry>,
}

/// One searchable key of an entry, as the index and the range API see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedHit {
    /// The key.
    pub key: Key,
    /// What it points at.
    pub hit: RangeHit,
}

impl Snapshot {
    /// Builds a snapshot: tidies entries, sorts lists and entries, keeps the first entry of each
    /// id, and refuses entries whose list is not described.
    pub fn new(
        created: u64,
        mut lists: Vec<ListMeta>,
        mut entries: Vec<Entry>,
    ) -> Result<Self, SnapshotError> {
        lists.sort_by(|a, b| a.list.cmp(&b.list));
        lists.dedup_by(|a, b| a.list == b.list);
        let known: BTreeSet<&ListId> = lists.iter().map(|l| &l.list).collect();
        if let Some(e) = entries.iter().find(|e| !known.contains(e.id.list())) {
            return Err(SnapshotError::UnknownList(e.id.to_string()));
        }
        for e in &mut entries {
            e.tidy();
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        entries.dedup_by(|a, b| a.id == b.id);
        Ok(Snapshot {
            format: FORMAT,
            created,
            lists,
            entries,
        })
    }

    /// The canonical JSON body.
    pub fn body(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("snapshot serializes")
    }

    /// The id of the canonical body.
    pub fn id(&self) -> SnapshotId {
        SnapshotId::of(&self.body())
    }

    /// The sealed bytes, signed when a key is given.
    pub fn seal(&self, key: Option<&SecretKey>) -> Vec<u8> {
        seal::seal("snapshot", &self.body(), key)
    }

    /// [`Snapshot::seal`] and [`Snapshot::id`] from one serialization of the body.
    pub fn seal_with_id(&self, key: Option<&SecretKey>) -> (Vec<u8>, SnapshotId) {
        let body = self.body();
        let id = SnapshotId::of(&body);
        (seal::seal("snapshot", &body, key), id)
    }

    /// Opens sealed bytes. With a trusted key the signature must verify; without one, the
    /// signature line is not checked.
    pub fn open(bytes: &[u8], trusted: Option<&PublicKey>) -> Result<Self, SnapshotError> {
        let body = seal::unseal("snapshot", bytes, trusted)?;
        let snapshot: Snapshot = serde_json::from_slice(body)
            .map_err(|e| SnapshotError::Malformed(format!("body: {e}")))?;
        if snapshot.format != FORMAT {
            return Err(SnapshotError::Malformed(format!(
                "format {} is not {FORMAT}",
                snapshot.format
            )));
        }
        Snapshot::new(snapshot.created, snapshot.lists, snapshot.entries)
    }

    /// Opens sealed bytes like [`Snapshot::open`] and also returns the id of the body as sealed,
    /// without serializing it again. Bodies written by [`Snapshot::seal`] are canonical, so this
    /// equals [`Snapshot::id`].
    pub fn open_with_id(
        bytes: &[u8],
        trusted: Option<&PublicKey>,
    ) -> Result<(Self, SnapshotId), SnapshotError> {
        let body = seal::unseal("snapshot", bytes, trusted)?;
        let id = SnapshotId::of(body);
        Ok((Snapshot::open(bytes, trusted)?, id))
    }

    /// Opens sealed bytes like [`Snapshot::open`] but hands the entries to `each` one at a time,
    /// tidy and in id order, without holding them all. The body must be canonical: lists before
    /// entries and entries strictly sorted by id, as [`Snapshot::seal`] writes them. On an error
    /// some entries may already have been handed over; the caller drops what it built.
    pub fn open_each(
        bytes: &[u8],
        trusted: Option<&PublicKey>,
        each: &mut dyn FnMut(Entry),
    ) -> Result<SnapshotHead, SnapshotError> {
        stream::open_each(bytes, trusted, each)
    }

    /// The metadata of one list.
    pub fn list(&self, id: &ListId) -> Option<&ListMeta> {
        self.lists.iter().find(|l| &l.list == id)
    }

    /// The changes that turn this snapshot into `newer`.
    pub fn delta_to(&self, newer: &Snapshot) -> Delta {
        let old: BTreeMap<&EntryId, &Entry> = self.entries.iter().map(|e| (&e.id, e)).collect();
        let new_ids: BTreeSet<&EntryId> = newer.entries.iter().map(|e| &e.id).collect();
        Delta {
            format: FORMAT,
            from: self.id(),
            to: newer.id(),
            created: newer.created,
            lists: newer.lists.clone(),
            removed: self
                .entries
                .iter()
                .filter(|e| !new_ids.contains(&e.id))
                .map(|e| e.id.clone())
                .collect(),
            upserted: newer
                .entries
                .iter()
                .filter(|e| old.get(&e.id) != Some(e))
                .cloned()
                .collect(),
        }
    }

    /// The delta from the sealed snapshot `older` to this one, whose id the caller already has.
    /// Reads `older` as a stream and merges it with this snapshot by id, so the older entries
    /// are never held together; equal to `Snapshot::open(older)?.delta_to(self)`. Fails as
    /// [`Snapshot::open_each`] does.
    pub fn delta_from_sealed(
        &self,
        id: &SnapshotId,
        older: &[u8],
        trusted: Option<&PublicKey>,
    ) -> Result<Delta, SnapshotError> {
        let new = &self.entries;
        let mut at = 0;
        let mut removed = Vec::new();
        let mut changed = vec![true; new.len()];
        let head = Snapshot::open_each(older, trusted, &mut |old| {
            while at < new.len() && new[at].id < old.id {
                at += 1;
            }
            if at < new.len() && new[at].id == old.id {
                changed[at] = new[at] != old;
                at += 1;
            } else {
                removed.push(old.id);
            }
        })?;
        Ok(Delta {
            format: FORMAT,
            from: head.id,
            to: id.clone(),
            created: self.created,
            lists: self.lists.clone(),
            removed,
            upserted: new
                .iter()
                .zip(changed)
                .filter(|(_, c)| *c)
                .map(|(e, _)| e.clone())
                .collect(),
        })
    }

    /// Applies a delta, checking that it starts here and ends at the snapshot it names.
    pub fn apply(&self, delta: &Delta) -> Result<Snapshot, SnapshotError> {
        if delta.from != self.id() {
            return Err(SnapshotError::DeltaMismatch);
        }
        let removed: BTreeSet<&EntryId> = delta.removed.iter().collect();
        let mut entries: BTreeMap<EntryId, Entry> = self
            .entries
            .iter()
            .filter(|e| !removed.contains(&e.id))
            .map(|e| (e.id.clone(), e.clone()))
            .collect();
        for e in &delta.upserted {
            entries.insert(e.id.clone(), e.clone());
        }
        let next = Snapshot::new(
            delta.created,
            delta.lists.clone(),
            entries.into_values().collect(),
        )?;
        if next.id() != delta.to {
            return Err(SnapshotError::DeltaMismatch);
        }
        Ok(next)
    }

    /// Every searchable key: see [`keys_of`].
    pub fn keys(&self) -> Vec<KeyedHit> {
        keys_of(&self.entries)
    }

    /// The range buckets of this snapshot.
    pub fn range(&self) -> RangeTable {
        RangeTable::new(self.id(), self.keys())
    }

    /// Entries per entity kind, for reports.
    pub fn count_by_kind(&self) -> BTreeMap<EntityKind, usize> {
        let mut out = BTreeMap::new();
        for e in &self.entries {
            *out.entry(e.kind).or_default() += 1;
        }
        out
    }
}

/// Every searchable key of some entries: each identifier, each linked identifier, and the exact
/// name key of each primary and alias name (weak aliases are left out).
pub fn keys_of(entries: &[Entry]) -> Vec<KeyedHit> {
    let mut out = Vec::new();
    for e in entries {
        let hit = |matched, linked| RangeHit {
            entry: e.id.clone(),
            category: e.category,
            entity: e.kind,
            matched,
            linked,
        };
        for id in &e.identifiers {
            out.push(KeyedHit {
                key: Key::of(id),
                hit: hit(MatchKind::from(id.kind()), false),
            });
        }
        for l in &e.linked {
            out.push(KeyedHit {
                key: Key::of(&l.identifier),
                hit: hit(MatchKind::from(l.identifier.kind()), true),
            });
        }
        let mut seen = BTreeSet::new();
        for n in e.names.iter().filter(|n| n.kind() != NameKind::Weak) {
            if let Some(key) = sanctions_names::key(n.text())
                && seen.insert(key)
            {
                out.push(KeyedHit {
                    key,
                    hit: hit(MatchKind::Name, false),
                });
            }
        }
    }
    out
}

impl Delta {
    /// The sealed bytes, signed when a key is given.
    pub fn seal(&self, key: Option<&SecretKey>) -> Vec<u8> {
        seal::seal(
            "delta",
            &serde_json::to_vec(self).expect("delta serializes"),
            key,
        )
    }

    /// Opens sealed bytes; with a trusted key the signature must verify.
    pub fn open(bytes: &[u8], trusted: Option<&PublicKey>) -> Result<Self, SnapshotError> {
        let body = seal::unseal("delta", bytes, trusted)?;
        let delta: Delta = serde_json::from_slice(body)
            .map_err(|e| SnapshotError::Malformed(format!("body: {e}")))?;
        if delta.format != FORMAT {
            return Err(SnapshotError::Malformed(format!(
                "format {} is not {FORMAT}",
                delta.format
            )));
        }
        Ok(delta)
    }
}

#[cfg(test)]
mod tests;
