//! A fixture snapshot and the conformance suite every index runs.

use sanctions_core::{
    Category, EntityKind, Entry, Identifier, Key, ListId, MatchKind, Name, NameKind,
};
use sanctions_snapshot::{ListMeta, Snapshot};

use crate::{Index, IndexError, MAX_KEYS_PER_LOOKUP};

/// A small snapshot of invented entries every index is built from in the suite.
pub fn fixture() -> Snapshot {
    let list = ListId::new("example-list").expect("valid");
    let mut org = Entry::new(
        "example-list:1".parse().expect("valid"),
        Category::Sanction,
        EntityKind::Organization,
    );
    org.names
        .push(Name::new("Example Trading Company", NameKind::Primary).expect("valid"));
    org.names
        .push(Name::new("Exampletrade Holding", NameKind::Alias).expect("valid"));
    org.identifiers
        .push(Identifier::email("sales@example.org").expect("valid"));
    org.identifiers
        .push(Identifier::domain("example-trading.example").expect("valid"));
    let mut person = Entry::new(
        "example-list:2".parse().expect("valid"),
        Category::ExportControl,
        EntityKind::Person,
    );
    person
        .names
        .push(Name::new("Mohammed Example Khalidi", NameKind::Primary).expect("valid"));
    person
        .identifiers
        .push(Identifier::email("sales@example.org").expect("valid"));
    let meta = ListMeta {
        list,
        category: Category::Sanction,
        publisher: "Example Publisher".into(),
        title: "Example List".into(),
        url: "https://example.org/list.xml".into(),
        license: "Example Licence".into(),
        published: None,
        fetched: 0,
        entries: 2,
    };
    Snapshot::new(0, vec![meta], vec![org, person]).expect("valid snapshot")
}

/// Checks an index built from [`fixture`]. `ranks_names` says whether the implementation is
/// expected to rank approximate names.
pub async fn conformance(index: &dyn Index, ranks_names: bool) {
    assert_eq!(index.ranks_names(), ranks_names);
    let shared = Key::of(&Identifier::email("Sales@Example.org").expect("valid"));
    let domain = Key::of(&Identifier::domain("example-trading.example").expect("valid"));
    let missing = Key::of(&Identifier::email("nobody@example.org").expect("valid"));
    let name = sanctions_names::key("COMPANY EXAMPLE TRADING").expect("tokens");

    let mut found = index
        .lookup(&[shared, missing, domain, name, shared])
        .await
        .expect("lookup");
    found.sort_by_key(|m| m.key);
    let keys: Vec<Key> = found.iter().map(|m| m.key).collect();
    let mut expected = vec![shared, domain, name];
    expected.sort();
    assert_eq!(
        keys, expected,
        "only asked keys that point at entries, each once"
    );
    let shared_hits = &found.iter().find(|m| m.key == shared).expect("shared").hits;
    let ids: Vec<String> = shared_hits.iter().map(|h| h.entry.to_string()).collect();
    assert_eq!(ids, ["example-list:1", "example-list:2"]);
    assert!(shared_hits.iter().all(|h| h.matched == MatchKind::Email));
    let name_hits = &found.iter().find(|m| m.key == name).expect("name").hits;
    assert_eq!(name_hits[0].matched, MatchKind::Name);

    assert!(index.lookup(&[]).await.expect("empty lookup").is_empty());
    let too_many = vec![missing; MAX_KEYS_PER_LOOKUP + 1];
    assert_eq!(index.lookup(&too_many).await, Err(IndexError::TooMany));

    let names = vec![
        "Muhammad Example Al-Khalidi".to_string(),
        "Unrelated Person".to_string(),
    ];
    let matches = index.search_names(&names, 0.9).await.expect("search");
    if ranks_names {
        assert!(matches.iter().any(|m| m.query == 0
            && m.hit.entry.to_string() == "example-list:2"
            && m.similarity >= 0.9));
        assert!(matches.iter().all(|m| m.query == 0 && m.similarity >= 0.9));
    } else {
        assert!(matches.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use sanctions_core::Key;
    use sanctions_snapshot::KeyedHit;

    use super::{conformance, fixture};
    use crate::{Index, IndexError, KeyMatch, MAX_KEYS_PER_LOOKUP, NameMatch};

    struct Linear {
        keys: Vec<KeyedHit>,
        extra: Option<Key>,
    }

    impl Linear {
        fn new(extra: Option<Key>) -> Self {
            Linear {
                keys: fixture().keys(),
                extra,
            }
        }
    }

    #[async_trait]
    impl Index for Linear {
        async fn lookup(&self, keys: &[Key]) -> Result<Vec<KeyMatch>, IndexError> {
            if keys.len() > MAX_KEYS_PER_LOOKUP {
                return Err(IndexError::TooMany);
            }
            let mut asked: Vec<Key> = keys.iter().copied().chain(self.extra).collect();
            asked.sort();
            asked.dedup();
            Ok(asked
                .into_iter()
                .filter_map(|key| {
                    let mut hits: Vec<_> = self
                        .keys
                        .iter()
                        .filter(|k| k.key == key)
                        .map(|k| k.hit.clone())
                        .collect();
                    hits.sort();
                    hits.dedup();
                    (!hits.is_empty()).then_some(KeyMatch { key, hits })
                })
                .collect())
        }

        async fn search_names(&self, _: &[String], _: f32) -> Result<Vec<NameMatch>, IndexError> {
            Ok(Vec::new())
        }

        fn ranks_names(&self) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn a_plain_index_over_the_fixture_conforms() {
        conformance(&Linear::new(None), false).await;
    }

    #[tokio::test]
    #[should_panic(expected = "only asked keys")]
    async fn an_index_answering_unasked_keys_fails() {
        let extra = sanctions_names::key("Mohammed Example Khalidi").expect("tokens");
        assert!(fixture().keys().iter().any(|k| k.key == extra));
        conformance(&Linear::new(Some(extra)), false).await;
    }
}
