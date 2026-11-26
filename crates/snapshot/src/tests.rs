use sanctions_core::{
    Category, EntityKind, Entry, EntryId, Identifier, Key, ListId, MatchKind, Name, NameKind,
};

use crate::{
    Delta, ListMeta, RANGE_RESPONSE_BLOCK, RangeBucket, SecretKey, Snapshot, SnapshotError,
};

fn meta(list: &str) -> ListMeta {
    ListMeta {
        list: ListId::new(list).unwrap(),
        category: Category::Sanction,
        publisher: "Example Publisher".into(),
        title: "Example List".into(),
        url: "https://example.org/list.xml".into(),
        license: "Example Licence".into(),
        published: Some("2026-01-02".into()),
        fetched: 1_700_000_000,
        entries: 0,
    }
}

fn entry(id: &str, name: &str, email: Option<&str>) -> Entry {
    let mut e = Entry::new(
        id.parse::<EntryId>().unwrap(),
        Category::Sanction,
        EntityKind::Organization,
    );
    e.names.push(Name::new(name, NameKind::Primary).unwrap());
    e.names.push(Name::new("EXCO", NameKind::Weak).unwrap());
    if let Some(email) = email {
        e.identifiers.push(Identifier::email(email).unwrap());
    }
    e
}

fn snapshot() -> Snapshot {
    Snapshot::new(
        1_700_000_100,
        vec![meta("list-b"), meta("list-a")],
        vec![
            entry("list-b:2", "Jane Example", None),
            entry(
                "list-a:1",
                "Example Trading Company",
                Some("sales@example.org"),
            ),
            entry("list-a:1", "Duplicate", None),
        ],
    )
    .unwrap()
}

fn key() -> SecretKey {
    SecretKey::from_seed([7; 32])
}

#[test]
fn canonical_order_and_id() {
    let s = snapshot();
    let ids: Vec<_> = s.entries.iter().map(|e| e.id.to_string()).collect();
    assert_eq!(ids, ["list-a:1", "list-b:2"]);
    assert_eq!(s.entries[0].names[0].text(), "Example Trading Company");
    assert_eq!(s.lists[0].list.as_str(), "list-a");
    assert_eq!(s.id(), snapshot().id());
    assert_eq!(s.id().as_str().len(), 64);
}

#[test]
fn unknown_list_is_refused() {
    let err = Snapshot::new(
        0,
        vec![meta("list-a")],
        vec![entry("list-z:1", "X Y", None)],
    );
    assert_eq!(err, Err(SnapshotError::UnknownList("list-z:1".into())));
}

#[test]
fn sealed_round_trip_and_signatures() {
    let s = snapshot();
    let sealed = s.seal(Some(&key()));
    assert!(sealed.starts_with(b"sanctions-snapshot/1\ned25519 "));
    assert_eq!(Snapshot::open(&sealed, Some(&key().public())).unwrap(), s);
    assert_eq!(Snapshot::open(&sealed, None).unwrap(), s);

    let other = SecretKey::from_seed([8; 32]).public();
    assert_eq!(
        Snapshot::open(&sealed, Some(&other)),
        Err(SnapshotError::BadSignature)
    );
    let mut tampered = sealed.clone();
    let last = tampered.len() - 2;
    tampered[last] ^= 1;
    assert!(Snapshot::open(&tampered, Some(&key().public())).is_err());

    let unsigned = s.seal(None);
    assert_eq!(
        Snapshot::open(&unsigned, Some(&key().public())),
        Err(SnapshotError::BadSignature)
    );
    assert_eq!(Snapshot::open(&unsigned, None).unwrap(), s);
    assert!(matches!(
        Snapshot::open(b"garbage", None),
        Err(SnapshotError::Malformed(_))
    ));
    assert!(matches!(
        Delta::open(&sealed, None),
        Err(SnapshotError::Malformed(_))
    ));
}

#[test]
fn keys_text_round_trip() {
    let k = key();
    assert_eq!(
        SecretKey::from_hex(&k.to_hex()).unwrap().public(),
        k.public()
    );
    let p = k.public().to_string();
    assert_eq!(p.parse::<crate::PublicKey>().unwrap(), k.public());
    assert!("zz".parse::<crate::PublicKey>().is_err());
    assert_eq!(format!("{k:?}"), "SecretKey(..)");
}

#[test]
fn deltas_apply_and_check() {
    let old = snapshot();
    let new = Snapshot::new(
        1_700_000_200,
        vec![meta("list-a"), meta("list-b")],
        vec![
            entry(
                "list-a:1",
                "Example Trading Company",
                Some("info@example.org"),
            ),
            entry("list-a:3", "New Example", None),
        ],
    )
    .unwrap();
    let delta = old.delta_to(&new);
    assert_eq!(delta.removed.len(), 1);
    assert_eq!(delta.upserted.len(), 2);
    let sealed = delta.seal(Some(&key()));
    let opened = Delta::open(&sealed, Some(&key().public())).unwrap();
    assert_eq!(old.apply(&opened).unwrap(), new);
    assert_eq!(new.apply(&opened), Err(SnapshotError::DeltaMismatch));
    let mut forged = opened.clone();
    forged.upserted.pop();
    assert_eq!(old.apply(&forged), Err(SnapshotError::DeltaMismatch));
}

#[test]
fn keys_cover_identifiers_and_strong_names() {
    let s = snapshot();
    let keys = s.keys();
    let email = Key::of(&Identifier::email("sales@example.org").unwrap());
    assert!(
        keys.iter()
            .any(|k| k.key == email && k.hit.matched == MatchKind::Email)
    );
    let name = sanctions_names::key("trading example company").unwrap();
    assert!(
        keys.iter()
            .any(|k| k.key == name && k.hit.matched == MatchKind::Name)
    );
    assert!(sanctions_names::key("EXCO").is_none());
    assert_eq!(keys.len(), 3);
}

#[test]
fn range_lookup_and_padded_responses() {
    let s = snapshot();
    let table = s.range();
    assert_eq!(table.len(), 3);
    let email = Key::of(&Identifier::email("SALES@example.org").unwrap());
    let hits = table.lookup(&email).unwrap();
    assert_eq!(hits[0].entry.to_string(), "list-a:1");
    assert!(
        table
            .lookup(&Key::of(&Identifier::email("x@example.org").unwrap()))
            .is_none()
    );

    let body = table.response(email.bucket());
    assert_eq!(body.len() % RANGE_RESPONSE_BLOCK, 0);
    let parsed: RangeBucket = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed.prefix, email.prefix());
    assert_eq!(parsed.snapshot, s.id());
    assert!(parsed.records.iter().any(|r| r.key == email));
    let empty = table.response(email.bucket().wrapping_add(1));
    assert_eq!(empty.len(), RANGE_RESPONSE_BLOCK);
}

#[test]
fn entries_stream_from_sealed_bytes() {
    let s = snapshot();
    let k = key();
    let sealed = s.seal(Some(&k));
    let mut seen = Vec::new();
    let head = Snapshot::open_each(&sealed, Some(&k.public()), &mut |e| seen.push(e)).unwrap();
    assert_eq!(seen, s.entries);
    assert_eq!(head.id, s.id());
    assert_eq!(head.created, s.created);
    assert_eq!(head.lists, s.lists);
    assert_eq!(
        Snapshot::open_each(&sealed, Some(&key_other().public()), &mut |_| {}),
        Err(SnapshotError::BadSignature)
    );

    let body = |format: u32, entries: &[Entry]| {
        let text = format!(
            "{{\"format\":{format},\"created\":1,\"lists\":{},\"entries\":{}}}",
            serde_json::to_string(&s.lists).unwrap(),
            serde_json::to_string(entries).unwrap()
        );
        crate::seal::seal("snapshot", text.as_bytes(), None)
    };
    let mut reversed = s.entries.clone();
    reversed.reverse();
    assert!(matches!(
        Snapshot::open_each(&body(1, &reversed), None, &mut |_| {}),
        Err(SnapshotError::Malformed(m)) if m.contains("out of order")
    ));
    assert!(Snapshot::open_each(&body(1, &s.entries), None, &mut |_| {}).is_ok());
    assert!(Snapshot::open_each(&body(99, &s.entries), None, &mut |_| {}).is_err());
}

fn key_other() -> SecretKey {
    SecretKey::from_seed([9; 32])
}

#[test]
fn streamed_deltas_equal_built_ones() {
    let old = snapshot();
    let mut entries = old.entries.clone();
    entries.remove(0);
    entries[0]
        .names
        .push(Name::new("Example Holding", NameKind::Alias).unwrap());
    entries.push(entry("list-b:9", "Example Newcomer", None));
    let new = Snapshot::new(old.created + 1, old.lists.clone(), entries).unwrap();
    let streamed = new
        .delta_from_sealed(&new.id(), &old.seal(None), None)
        .unwrap();
    assert_eq!(streamed, old.delta_to(&new));
    assert_eq!(old.apply(&streamed).unwrap(), new);
}
