//! An index over a snapshot held in memory: exact keys through the snapshot's range table, and
//! approximate names through the catalog's token index, scored with the strict screening rules.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use sanctions_catalog::Catalog;
use sanctions_core::{Key, MatchKind};
use sanctions_index::{Index, IndexError, KeyMatch, MAX_KEYS_PER_LOOKUP, NameMatch, RangeHit};
use sanctions_snapshot::{RangeTable, Snapshot};

/// Tokens shared by more listed names than this are too common to find candidates by.
pub const MAX_POSTING: usize = 2_000;
/// Most candidate names scored for one query name.
pub const MAX_CANDIDATES: usize = 5_000;
/// Most approximate matches returned for one query name.
pub const MAX_MATCHES_PER_NAME: usize = 20;

/// A snapshot in memory. Immutable once built; replace it to update.
///
/// Approximate search covers primary and alias names with at least two tokens; weak aliases
/// and one-word names only match through their exact name key, since alone they match too much.
/// Shares its catalog and range table with whoever else serves the same snapshot.
pub struct MemoryIndex {
    table: Arc<RangeTable>,
    catalog: Arc<Catalog>,
}

impl MemoryIndex {
    /// Builds the key table and catalog of a copy of a snapshot.
    pub fn new(snapshot: &Snapshot) -> Self {
        MemoryIndex::from_catalog(Arc::new(Catalog::new(snapshot.clone())))
    }

    /// Builds the key table of a catalog.
    pub fn from_catalog(catalog: Arc<Catalog>) -> Self {
        MemoryIndex {
            table: Arc::new(catalog.range()),
            catalog,
        }
    }

    /// Uses a range table and a catalog already built from the same snapshot.
    pub fn with_table(table: Arc<RangeTable>, catalog: Arc<Catalog>) -> Self {
        MemoryIndex { table, catalog }
    }

    /// Distinct keys in the table.
    pub fn keys(&self) -> usize {
        self.table.len()
    }

    /// Names in the approximate index.
    pub fn names(&self) -> usize {
        self.catalog
            .names()
            .filter(|n| !n.weak && n.tokens.len() >= 2)
            .count()
    }

    fn search_one(&self, query: usize, name: &str, min: f32, out: &mut Vec<NameMatch>) {
        let tokens = sanctions_names::tokens(name);
        if tokens.len() < 2 {
            return;
        }
        let mut best: HashMap<usize, f32> = HashMap::new();
        for n in self
            .catalog
            .name_candidates(&tokens, MAX_POSTING, MAX_CANDIDATES)
        {
            if n.weak || n.tokens.len() < 2 {
                continue;
            }
            let similarity = sanctions_names::similarity(&tokens, &n.tokens);
            if similarity < min {
                continue;
            }
            let slot = best.entry(n.entry).or_insert(similarity);
            if *slot < similarity {
                *slot = similarity;
            }
        }
        let mut found: Vec<NameMatch> = best
            .into_iter()
            .map(|(at, similarity)| {
                let (category, entity) = self.catalog.kind_at(at);
                NameMatch {
                    query,
                    hit: RangeHit {
                        entry: self.catalog.id_at(at),
                        category,
                        entity,
                        matched: MatchKind::Name,
                        linked: false,
                    },
                    similarity,
                }
            })
            .collect();
        found.sort_by(|a, b| {
            b.similarity
                .total_cmp(&a.similarity)
                .then_with(|| a.hit.entry.cmp(&b.hit.entry))
        });
        found.truncate(MAX_MATCHES_PER_NAME);
        out.extend(found);
    }
}

#[async_trait]
impl Index for MemoryIndex {
    async fn lookup(&self, keys: &[Key]) -> Result<Vec<KeyMatch>, IndexError> {
        if keys.len() > MAX_KEYS_PER_LOOKUP {
            return Err(IndexError::TooMany);
        }
        let mut seen = HashSet::new();
        Ok(keys
            .iter()
            .filter(|k| seen.insert(**k))
            .filter_map(|k| self.table.lookup(k).map(|hits| KeyMatch { key: *k, hits }))
            .collect())
    }

    async fn search_names(
        &self,
        names: &[String],
        min_similarity: f32,
    ) -> Result<Vec<NameMatch>, IndexError> {
        if names.len() > MAX_KEYS_PER_LOOKUP {
            return Err(IndexError::TooMany);
        }
        let mut out = Vec::new();
        for (i, n) in names.iter().enumerate() {
            self.search_one(i, n, min_similarity, &mut out);
        }
        Ok(out)
    }

    fn ranks_names(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sanctions_index::testing::{conformance, fixture};

    #[tokio::test]
    async fn conforms() {
        conformance(&MemoryIndex::new(&fixture()), true).await;
    }

    #[tokio::test]
    async fn one_word_queries_do_not_rank() {
        let index = MemoryIndex::new(&fixture());
        assert_eq!(index.names(), 3);
        let found = index
            .search_names(&["Example".to_string()], 0.5)
            .await
            .unwrap();
        assert!(found.is_empty());
    }

    #[tokio::test]
    async fn best_match_per_entry() {
        let index = MemoryIndex::new(&fixture());
        let found = index
            .search_names(&["Example Trading Co".to_string()], 0.8)
            .await
            .unwrap();
        let ids: Vec<String> = found.iter().map(|m| m.hit.entry.to_string()).collect();
        assert_eq!(ids, ["example-list:1"]);
        assert!(found[0].similarity > 0.95);
    }
}
