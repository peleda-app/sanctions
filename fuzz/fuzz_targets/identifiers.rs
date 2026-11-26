#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_catalog::{Catalog, Query};
use sanctions_core::{Identifier, IdentifierKind, Key, russian_number};
use sanctions_index::testing::fixture;

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| Catalog::new(fixture()));

const KINDS: [IdentifierKind; 7] = [
    IdentifierKind::Email,
    IdentifierKind::Domain,
    IdentifierKind::Crypto,
    IdentifierKind::Bic,
    IdentifierKind::Imo,
    IdentifierKind::Lei,
    IdentifierKind::Registration,
];

fn stable(id: &Identifier) {
    assert_eq!(
        Identifier::parse(id.kind(), id.value()).as_ref(),
        Ok(id),
        "normalized {:?} is stable",
        id.value()
    );
    assert_eq!(Key::of(id), Key::of(&id.clone()));
    let json = serde_json::to_vec(id).expect("identifier serializes");
    assert_eq!(
        &serde_json::from_slice::<Identifier>(&json).expect("round trip"),
        id
    );
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    for kind in KINDS {
        if let Ok(id) = Identifier::parse(kind, &text) {
            stable(&id);
            if let Some(head) = id.bic_head_office() {
                stable(&head);
            }
        }
    }
    if let Some(id) = russian_number(&text) {
        stable(&id);
    }
    let _ = serde_json::from_slice::<Identifier>(data);
    let tokens = sanctions_names::tokens(&text);
    let _ = sanctions_names::name_key(&text);
    let _ = sanctions_names::key(&text);
    let (a, b) = text.split_at(
        text.char_indices()
            .nth(text.chars().count() / 2)
            .map_or(0, |(i, _)| i),
    );
    let score = sanctions_names::jaro_winkler(a, b);
    assert!((0.0..=1.0).contains(&score), "score {score}");
    let _ = sanctions_names::similarity(&tokens, &tokens);
    let _ = CATALOG.search(&Query {
        text: text.into_owned(),
        ..Query::default()
    });
});
