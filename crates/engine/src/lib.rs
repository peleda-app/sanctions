//! Screens one mail: extracts identifiers and names, looks them up in an index, applies the
//! policy and returns the verdict.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use sanctions_core::{
    Direction, Hit, Identifier, IdentifierKind, Key, Location, MatchKind, Policy, Strength, Verdict,
};
use sanctions_extract::{Envelope, extract};
use sanctions_index::{Index, IndexError, MAX_KEYS_PER_LOOKUP};
use serde::{Deserialize, Serialize};

/// Default deadline for all index calls of one check.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(5);

/// Why a check gave no verdict.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The index failed or timed out. The engine never guesses a verdict without the lists; the
    /// host decides whether to deliver, hold or retry.
    #[error(transparent)]
    Index(#[from] IndexError),
}

/// A verdict and how complete the screening was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// The verdict.
    #[serde(flatten)]
    pub verdict: Verdict,
    /// Whether extraction hit a cap and part of the mail was not screened.
    pub truncated: bool,
    /// Whether display names were also matched approximately; false against an index that only
    /// knows exact keys.
    pub approximate_names: bool,
    /// Identifiers and names screened.
    pub screened: usize,
}

/// The engine. Cheap to clone and safe to share.
#[derive(Clone)]
pub struct Engine {
    index: Arc<dyn Index>,
    policy: Policy,
    deadline: Duration,
}

impl Engine {
    /// An engine over an index with a policy and [`DEFAULT_DEADLINE`].
    pub fn new(index: Arc<dyn Index>, policy: Policy) -> Self {
        Engine {
            index,
            policy,
            deadline: DEFAULT_DEADLINE,
        }
    }

    /// Replaces the deadline for the index calls of one check.
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    /// The policy in use.
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Screens one mail. Hits carry ids and locations only, never the values that matched.
    pub async fn check(
        &self,
        direction: Direction,
        envelope: &Envelope,
        message: &[u8],
    ) -> Result<Report, EngineError> {
        let extracted = extract(envelope, message);
        let mut wanted: BTreeMap<Key, BTreeSet<Location>> = BTreeMap::new();
        for f in &extracted.identifiers {
            for id in expand(&f.identifier) {
                wanted.entry(Key::of(&id)).or_default().insert(f.location);
            }
        }
        for n in &extracted.names {
            if let Some(key) = sanctions_names::key(&n.name) {
                wanted.entry(key).or_default().insert(n.location);
            }
        }
        let names: Vec<String> = extracted.names.iter().map(|n| n.name.clone()).collect();
        let approximate = self.index.ranks_names() && !names.is_empty();
        let keys: Vec<Key> = wanted.keys().copied().collect();
        let index = self.index.clone();
        let min = self.policy.min_similarity;
        let lookups = async move {
            let mut matches = Vec::new();
            for chunk in keys.chunks(MAX_KEYS_PER_LOOKUP) {
                matches.extend(index.lookup(chunk).await?);
            }
            let similar = if approximate {
                index.search_names(&names, min).await?
            } else {
                Vec::new()
            };
            Ok::<_, IndexError>((matches, similar))
        };
        let (matches, similar) = tokio::time::timeout(self.deadline, lookups)
            .await
            .map_err(|_| IndexError::Timeout)??;

        let mut hits = Vec::new();
        for m in matches {
            let Some(locations) = wanted.get(&m.key) else {
                continue;
            };
            for h in m.hits {
                for location in locations {
                    hits.push(Hit {
                        entry: h.entry.clone(),
                        category: h.category,
                        entity: h.entity,
                        matched: h.matched,
                        location: *location,
                        strength: Strength::Exact,
                        linked: h.linked,
                    });
                }
            }
        }
        for s in similar {
            let Some(name) = extracted.names.get(s.query) else {
                continue;
            };
            hits.push(Hit {
                entry: s.hit.entry,
                category: s.hit.category,
                entity: s.hit.entity,
                matched: MatchKind::Name,
                location: name.location,
                strength: Strength::Approximate {
                    similarity: s.similarity,
                },
                linked: false,
            });
        }
        Ok(Report {
            verdict: Verdict::new(direction, hits, &self.policy),
            truncated: extracted.truncated,
            approximate_names: approximate,
            screened: extracted.identifiers.len() + extracted.names.len(),
        })
    }
}

/// An identifier and what else it should match: parent domains of a domain down to two labels,
/// the head office of a branch BIC.
fn expand(id: &Identifier) -> Vec<Identifier> {
    let mut out = vec![id.clone()];
    match id.kind() {
        IdentifierKind::Domain => {
            let labels: Vec<&str> = id.value().split('.').collect();
            for start in 1..labels.len().saturating_sub(1) {
                if let Ok(parent) = Identifier::domain(&labels[start..].join(".")) {
                    out.push(parent);
                }
            }
        }
        IdentifierKind::Bic => out.extend(id.bic_head_office()),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests;
