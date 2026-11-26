use std::{cmp::Ordering, fmt};

use serde::{Deserialize, Serialize};

use crate::{Category, EntityKind, EntryId, IdentifierKind};

/// Whether the screened mail arrives or leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Mail received from outside.
    Inbound,
    /// Mail sent by the host's users.
    Outbound,
}

/// What the host should do with the mail. Ordered from the least to the most severe.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Nothing matched, or nothing the policy cares about.
    #[default]
    Pass,
    /// Deliver or send, and mark for review.
    Tag,
    /// Keep the mail back until a person decides.
    Hold,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Action::Pass => "pass",
            Action::Tag => "tag",
            Action::Hold => "hold",
        })
    }
}

/// What part of an entry matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// An email address.
    Email,
    /// A domain, directly or as the parent of a subdomain or an address.
    Domain,
    /// A digital currency address.
    Crypto,
    /// A SWIFT/BIC code.
    Bic,
    /// An IMO number.
    Imo,
    /// A Legal Entity Identifier.
    Lei,
    /// A registration number.
    Registration,
    /// A name.
    Name,
}

impl From<IdentifierKind> for MatchKind {
    fn from(kind: IdentifierKind) -> Self {
        match kind {
            IdentifierKind::Email => MatchKind::Email,
            IdentifierKind::Domain => MatchKind::Domain,
            IdentifierKind::Crypto => MatchKind::Crypto,
            IdentifierKind::Bic => MatchKind::Bic,
            IdentifierKind::Imo => MatchKind::Imo,
            IdentifierKind::Lei => MatchKind::Lei,
            IdentifierKind::Registration => MatchKind::Registration,
        }
    }
}

/// Where in the mail the matching value was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    /// The SMTP `MAIL FROM`.
    EnvelopeFrom,
    /// An SMTP `RCPT TO`.
    EnvelopeTo,
    /// The `From` header.
    From,
    /// The `Sender` header.
    Sender,
    /// The `Reply-To` header.
    ReplyTo,
    /// The `To` header.
    To,
    /// The `Cc` header.
    Cc,
    /// The `Bcc` header.
    Bcc,
    /// A text or HTML body part.
    Body,
    /// A text attachment.
    Attachment,
}

/// How strongly a hit matched.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    /// The normalized value equals a listed identifier or exact name key.
    Exact,
    /// A name resembles a listed name; similarity between 0 and 1.
    Approximate {
        /// Similarity, 1 meaning identical after normalization.
        similarity: f32,
    },
}

impl Strength {
    /// Whether the match is exact.
    pub fn is_exact(&self) -> bool {
        matches!(self, Strength::Exact)
    }

    fn rank(&self) -> f32 {
        match self {
            Strength::Exact => 2.0,
            Strength::Approximate { similarity } => similarity.clamp(0.0, 1.0),
        }
    }
}

/// One list entry that matched something in the mail.
///
/// Carries ids and kinds only, never the matching value itself, so a hit can be logged and stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// The entry that matched; its id also names the list.
    pub entry: EntryId,
    /// The entry's category.
    pub category: Category,
    /// What the entry describes.
    pub entity: EntityKind,
    /// What part of the entry matched.
    pub matched: MatchKind,
    /// Where in the mail the matching value was found.
    pub location: Location,
    /// How strongly it matched.
    pub strength: Strength,
    /// The identifier was linked to the entry from an open register such as Wikidata, not
    /// published by the list itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub linked: bool,
}

/// Actions for one category, by direction and by whether the match is exact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRule {
    /// Outgoing mail, exact match.
    pub outbound_exact: Action,
    /// Outgoing mail, approximate match.
    pub outbound_approximate: Action,
    /// Incoming mail, exact match.
    pub inbound_exact: Action,
    /// Incoming mail, approximate match.
    pub inbound_approximate: Action,
}

impl PolicyRule {
    const fn all(action: Action) -> Self {
        PolicyRule {
            outbound_exact: action,
            outbound_approximate: action,
            inbound_exact: action,
            inbound_approximate: action,
        }
    }

    fn action(&self, direction: Direction, exact: bool) -> Action {
        match (direction, exact) {
            (Direction::Outbound, true) => self.outbound_exact,
            (Direction::Outbound, false) => self.outbound_approximate,
            (Direction::Inbound, true) => self.inbound_exact,
            (Direction::Inbound, false) => self.inbound_approximate,
        }
    }
}

const HOLD_OUTBOUND_EXACT: PolicyRule = PolicyRule {
    outbound_exact: Action::Hold,
    inbound_approximate: Action::Pass,
    ..PolicyRule::all(Action::Tag)
};

const TAG_EXCEPT_INBOUND_NAMES: PolicyRule = PolicyRule {
    inbound_approximate: Action::Pass,
    ..PolicyRule::all(Action::Tag)
};

/// What each category means for the host: an action per category, direction and match strength.
///
/// The default holds outgoing mail on an exact `sanction` or `export_control` hit, ignores name
/// hits in incoming mail (common names match listed homonyms far too often to be worth a tag),
/// and tags everything else. Approximate matches below `min_similarity` are dropped from the verdict.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    /// Actions for `sanction` entries.
    pub sanction: PolicyRule,
    /// Actions for `export_control` entries.
    pub export_control: PolicyRule,
    /// Actions for `debarment` entries.
    pub debarment: PolicyRule,
    /// Actions for `insolvency` entries.
    pub insolvency: PolicyRule,
    /// Lowest similarity an approximate name match needs to count, between 0 and 1.
    pub min_similarity: f32,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            sanction: HOLD_OUTBOUND_EXACT,
            export_control: HOLD_OUTBOUND_EXACT,
            debarment: TAG_EXCEPT_INBOUND_NAMES,
            insolvency: TAG_EXCEPT_INBOUND_NAMES,
            min_similarity: 0.9,
        }
    }
}

impl Policy {
    /// The rule for a category.
    pub fn rule(&self, category: Category) -> &PolicyRule {
        match category {
            Category::Sanction => &self.sanction,
            Category::ExportControl => &self.export_control,
            Category::Debarment => &self.debarment,
            Category::Insolvency => &self.insolvency,
        }
    }

    /// Whether a hit is strong enough to count.
    pub fn counts(&self, hit: &Hit) -> bool {
        match hit.strength {
            Strength::Exact => true,
            Strength::Approximate { similarity } => similarity >= self.min_similarity,
        }
    }

    /// The action for one hit in mail going in `direction`; [`Action::Pass`] if it does not count.
    /// Name hits and hits on linked identifiers always take the approximate column, even when the
    /// key matched exactly: neither a name nor a link the publisher did not make holds mail.
    pub fn action(&self, hit: &Hit, direction: Direction) -> Action {
        if !self.counts(hit) {
            return Action::Pass;
        }
        let exact = hit.strength.is_exact() && hit.matched != MatchKind::Name && !hit.linked;
        self.rule(hit.category).action(direction, exact)
    }
}

/// The result of screening one mail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// Whether the mail was incoming or outgoing.
    pub direction: Direction,
    /// The most severe action any hit maps to.
    pub action: Action,
    /// Hits that count under the policy, most severe action first, then by entry, location and
    /// match kind; one per entry, location and match kind, keeping the strongest.
    pub hits: Vec<Hit>,
}

impl Verdict {
    /// Drops hits the policy does not count, keeps the strongest of duplicates, orders the rest
    /// and picks the action. No hits gives [`Action::Pass`].
    pub fn new(direction: Direction, mut hits: Vec<Hit>, policy: &Policy) -> Self {
        hits.retain(|h| policy.counts(h));
        let same = |a: &Hit, b: &Hit| {
            a.entry == b.entry && a.location == b.location && a.matched == b.matched
        };
        hits.sort_by(|a, b| {
            a.entry
                .cmp(&b.entry)
                .then(a.location.cmp(&b.location))
                .then(a.matched.cmp(&b.matched))
                .then(
                    b.strength
                        .rank()
                        .partial_cmp(&a.strength.rank())
                        .unwrap_or(Ordering::Equal),
                )
        });
        hits.dedup_by(|later, kept| same(later, kept));
        hits.sort_by_key(|h| std::cmp::Reverse(policy.action(h, direction)));
        let action = hits
            .iter()
            .map(|h| policy.action(h, direction))
            .max()
            .unwrap_or_default();
        Verdict {
            direction,
            action,
            hits,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(entry: &str, category: Category, location: Location, strength: Strength) -> Hit {
        Hit {
            entry: entry.parse().unwrap(),
            category,
            entity: EntityKind::Organization,
            matched: if strength.is_exact() {
                MatchKind::Email
            } else {
                MatchKind::Name
            },
            location,
            strength,
            linked: false,
        }
    }

    const NAME_95: Strength = Strength::Approximate { similarity: 0.95 };
    const NAME_50: Strength = Strength::Approximate { similarity: 0.5 };

    #[test]
    fn default_policy() {
        let p = Policy::default();
        let mut exact_name = hit(
            "uk-fcdo:1",
            Category::Sanction,
            Location::To,
            Strength::Exact,
        );
        exact_name.matched = MatchKind::Name;
        assert_eq!(p.action(&exact_name, Direction::Outbound), Action::Tag);
        let exact = hit(
            "uk-fcdo:1",
            Category::Sanction,
            Location::EnvelopeTo,
            Strength::Exact,
        );
        assert_eq!(p.action(&exact, Direction::Outbound), Action::Hold);
        assert_eq!(p.action(&exact, Direction::Inbound), Action::Tag);
        let mut linked = exact.clone();
        linked.linked = true;
        assert_eq!(p.action(&linked, Direction::Outbound), Action::Tag);
        let name = hit("uk-fcdo:1", Category::Sanction, Location::To, NAME_95);
        assert_eq!(p.action(&name, Direction::Outbound), Action::Tag);
        let weak = hit("uk-fcdo:1", Category::Sanction, Location::To, NAME_50);
        assert_eq!(p.action(&weak, Direction::Outbound), Action::Pass);
        let insolvent = hit(
            "fr-bodacc:9",
            Category::Insolvency,
            Location::EnvelopeTo,
            Strength::Exact,
        );
        assert_eq!(p.action(&insolvent, Direction::Outbound), Action::Tag);
    }

    #[test]
    fn verdict_dedups_orders_and_picks_action() {
        let hits = vec![
            hit(
                "wb-debarred:3",
                Category::Debarment,
                Location::From,
                Strength::Exact,
            ),
            hit("us-ofac-sdn:7", Category::Sanction, Location::To, NAME_95),
            hit(
                "us-ofac-sdn:7",
                Category::Sanction,
                Location::To,
                Strength::Approximate { similarity: 0.97 },
            ),
            hit(
                "us-ofac-sdn:7",
                Category::Sanction,
                Location::EnvelopeTo,
                Strength::Exact,
            ),
            hit("us-ofac-sdn:8", Category::Sanction, Location::Body, NAME_50),
        ];
        let v = Verdict::new(Direction::Outbound, hits, &Policy::default());
        assert_eq!(v.action, Action::Hold);
        let summary: Vec<_> = v
            .hits
            .iter()
            .map(|h| (h.entry.to_string(), h.location, h.strength))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "us-ofac-sdn:7".to_string(),
                    Location::EnvelopeTo,
                    Strength::Exact
                ),
                (
                    "us-ofac-sdn:7".to_string(),
                    Location::To,
                    Strength::Approximate { similarity: 0.97 }
                ),
                ("wb-debarred:3".to_string(), Location::From, Strength::Exact),
            ]
        );
    }

    #[test]
    fn empty_verdict_passes() {
        let v = Verdict::new(Direction::Inbound, Vec::new(), &Policy::default());
        assert_eq!(v.action, Action::Pass);
        assert!(v.hits.is_empty());
    }

    #[test]
    fn policy_config_overrides_defaults() {
        let p: Policy = serde_json::from_str(
            r#"{"insolvency":{"outbound_exact":"hold","outbound_approximate":"pass","inbound_exact":"pass","inbound_approximate":"pass"},"min_similarity":0.8}"#,
        )
        .unwrap();
        assert_eq!(p.insolvency.outbound_exact, Action::Hold);
        assert_eq!(p.sanction, Policy::default().sanction);
        assert_eq!(p.min_similarity, 0.8);
    }

    #[test]
    fn verdict_json_shape() {
        let v = Verdict::new(
            Direction::Outbound,
            vec![hit(
                "uk-fcdo:RUS0001",
                Category::Sanction,
                Location::EnvelopeTo,
                Strength::Exact,
            )],
            &Policy::default(),
        );
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["action"], "hold");
        assert_eq!(json["hits"][0]["entry"], "uk-fcdo:RUS0001");
        assert_eq!(json["hits"][0]["location"], "envelope_to");
        assert_eq!(json["hits"][0]["strength"], "exact");
        let back: Verdict = serde_json::from_value(json).unwrap();
        assert_eq!(back, v);
    }
}
