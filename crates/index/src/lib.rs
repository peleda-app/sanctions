//! The index contract: answers which list entries a set of keys or names points at.
//!
//! An index is either a snapshot held in memory or the remote range API. Both answer exact key
//! lookups the same way; only an in-memory index can rank approximate name matches.

use async_trait::async_trait;
use sanctions_core::Key;
pub use sanctions_snapshot::RangeHit;

#[cfg(feature = "testing")]
pub mod testing;

/// Most keys one lookup may ask for; callers split larger sets.
pub const MAX_KEYS_PER_LOOKUP: usize = 512;

/// Why a lookup failed. Messages never carry keys, names or identifier values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IndexError {
    /// The index could not be reached or answered with an error.
    #[error("index unavailable: {0}")]
    Unavailable(String),
    /// The index did not answer before its deadline.
    #[error("index timed out")]
    Timeout,
    /// The index answered with something it should not have, such as a bucket of another prefix
    /// or a broken body.
    #[error("invalid answer: {0}")]
    Invalid(String),
    /// More keys or names than the limit in one call.
    #[error("too many keys in one lookup")]
    TooMany,
}

/// A key that points at one or more entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMatch {
    /// The key that was asked for.
    pub key: Key,
    /// Every entry it points at.
    pub hits: Vec<RangeHit>,
}

/// An approximate name match.
#[derive(Debug, Clone, PartialEq)]
pub struct NameMatch {
    /// Position of the name in the query.
    pub query: usize,
    /// The entry whose name resembles it.
    pub hit: RangeHit,
    /// Similarity between 0 and 1.
    pub similarity: f32,
}

/// Lookups in the lists.
///
/// Guarantees: `lookup` returns exactly the asked keys that point at entries, each once, in no
/// particular order; keys that point at nothing are absent. It never returns a hit for a key it
/// was not asked for. A remote index enforces its own deadline and reports `Timeout`; nothing is
/// cached beyond the implementation's configured cap. Safe to share between tasks.
#[async_trait]
pub trait Index: Send + Sync {
    /// Looks up at most [`MAX_KEYS_PER_LOOKUP`] keys.
    async fn lookup(&self, keys: &[Key]) -> Result<Vec<KeyMatch>, IndexError>;

    /// Finds listed names that resemble each of at most [`MAX_KEYS_PER_LOOKUP`] query names with
    /// at least `min_similarity`, best first per query. An index that cannot rank names returns
    /// nothing; exact name keys still go through [`Index::lookup`].
    async fn search_names(
        &self,
        names: &[String],
        min_similarity: f32,
    ) -> Result<Vec<NameMatch>, IndexError>;

    /// Whether [`Index::search_names`] can return anything.
    fn ranks_names(&self) -> bool;
}
