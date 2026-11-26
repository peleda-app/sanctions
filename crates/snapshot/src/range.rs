use std::collections::HashMap;

use sanctions_core::{BUCKETS, Category, EntityKind, EntryId, Key, MatchKind};
use serde::{Deserialize, Serialize};

use crate::{KeyedHit, SnapshotId};

/// Range responses are padded to a multiple of this many bytes, so their size does not tell how
/// many keys a bucket holds.
pub const RANGE_RESPONSE_BLOCK: usize = 4096;

/// What a key points at. Carries no names or identifier values.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RangeHit {
    /// The entry.
    pub entry: EntryId,
    /// Its category.
    pub category: Category,
    /// What it describes.
    pub entity: EntityKind,
    /// Which part of it the key was made from.
    pub matched: MatchKind,
    /// The key comes from an identifier linked from an open register, not from the list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub linked: bool,
}

/// One key and every entry it points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RangeRecord {
    /// The full key.
    pub key: Key,
    /// The entries, sorted, each once.
    pub hits: Vec<RangeHit>,
}

/// The body of one range response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RangeBucket {
    /// The 4 hex characters asked for.
    pub prefix: String,
    /// The snapshot the bucket was cut from.
    pub snapshot: SnapshotId,
    /// Every key of the bucket, sorted.
    pub records: Vec<RangeRecord>,
    /// Spaces that bring the response to a multiple of [`RANGE_RESPONSE_BLOCK`] bytes.
    #[serde(default)]
    pub pad: String,
}

#[derive(Debug, Clone, Copy)]
struct Packed {
    entry: u32,
    category: Category,
    entity: EntityKind,
    matched: MatchKind,
    linked: bool,
}

/// Every key of a snapshot, grouped into the [`BUCKETS`] range buckets. Held flat: one sorted
/// key array, small fixed-size hits, entry ids in one string, and offsets into them.
#[derive(Debug, Clone)]
pub struct RangeTable {
    snapshot: SnapshotId,
    keys: Vec<Key>,
    spans: Vec<u32>,
    hits: Vec<Packed>,
    ids: String,
    id_spans: Vec<u32>,
    buckets: Vec<u32>,
}

impl RangeTable {
    /// Groups keyed hits by key and keys by bucket.
    pub fn new(snapshot: SnapshotId, mut keyed: Vec<KeyedHit>) -> Self {
        keyed.sort_unstable_by(|a, b| a.key.cmp(&b.key).then_with(|| a.hit.cmp(&b.hit)));
        keyed.dedup();
        let mut keys = Vec::new();
        let mut spans = vec![0u32];
        let mut hits = Vec::with_capacity(keyed.len());
        let mut buckets = vec![0u32; BUCKETS + 1];
        let mut entries: HashMap<EntryId, u32> = HashMap::new();
        let mut ids = String::new();
        let mut id_spans = vec![0u32];
        for k in keyed {
            if keys.last() != Some(&k.key) {
                if !keys.is_empty() {
                    spans.push(hits.len() as u32);
                }
                buckets[usize::from(k.key.bucket()) + 1] += 1;
                keys.push(k.key);
            }
            let next = entries.len() as u32;
            let entry = *entries.entry(k.hit.entry).or_insert_with_key(|id| {
                use std::fmt::Write as _;
                write!(ids, "{id}").expect("writing to a string");
                id_spans.push(ids.len() as u32);
                next
            });
            hits.push(Packed {
                entry,
                category: k.hit.category,
                entity: k.hit.entity,
                matched: k.hit.matched,
                linked: k.hit.linked,
            });
        }
        drop(entries);
        ids.shrink_to_fit();
        keys.shrink_to_fit();
        spans.shrink_to_fit();
        hits.shrink_to_fit();
        id_spans.shrink_to_fit();
        if !keys.is_empty() {
            spans.push(hits.len() as u32);
        }
        for i in 1..buckets.len() {
            buckets[i] += buckets[i - 1];
        }
        RangeTable {
            snapshot,
            keys,
            spans,
            hits,
            ids,
            id_spans,
            buckets,
        }
    }

    fn bucket_range(&self, bucket: u16) -> std::ops::Range<usize> {
        let b = usize::from(bucket);
        self.buckets[b] as usize..self.buckets[b + 1] as usize
    }

    fn hits_of(&self, at: usize) -> Vec<RangeHit> {
        let mut out: Vec<RangeHit> = self.hits
            [self.spans[at] as usize..self.spans[at + 1] as usize]
            .iter()
            .map(|p| {
                let e = p.entry as usize;
                RangeHit {
                    entry: self.ids[self.id_spans[e] as usize..self.id_spans[e + 1] as usize]
                        .parse()
                        .expect("table holds valid entry ids"),
                    category: p.category,
                    entity: p.entity,
                    matched: p.matched,
                    linked: p.linked,
                }
            })
            .collect();
        out.sort();
        out
    }

    /// The snapshot the table was built from.
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }

    /// Number of distinct keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether there are no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The largest number of keys in one bucket.
    pub fn largest_bucket(&self) -> usize {
        self.buckets
            .windows(2)
            .map(|w| (w[1] - w[0]) as usize)
            .max()
            .unwrap_or(0)
    }

    /// The entries a key points at, if any.
    pub fn lookup(&self, key: &Key) -> Option<Vec<RangeHit>> {
        let range = self.bucket_range(key.bucket());
        let start = range.start;
        self.keys[range]
            .binary_search(key)
            .ok()
            .map(|i| self.hits_of(start + i))
    }

    /// One bucket, without padding.
    pub fn bucket(&self, bucket: u16) -> RangeBucket {
        RangeBucket {
            prefix: format!("{bucket:04x}"),
            snapshot: self.snapshot.clone(),
            records: self
                .bucket_range(bucket)
                .map(|at| RangeRecord {
                    key: self.keys[at],
                    hits: self.hits_of(at),
                })
                .collect(),
            pad: String::new(),
        }
    }

    /// One bucket as JSON, padded to a multiple of [`RANGE_RESPONSE_BLOCK`] bytes.
    pub fn response(&self, bucket: u16) -> Vec<u8> {
        let mut body = self.bucket(bucket);
        let base = serde_json::to_vec(&body).expect("bucket serializes").len();
        let target = base.div_ceil(RANGE_RESPONSE_BLOCK) * RANGE_RESPONSE_BLOCK;
        body.pad = " ".repeat(target - base);
        serde_json::to_vec(&body).expect("bucket serializes")
    }
}
