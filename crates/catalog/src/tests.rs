use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, IdentifierKind,
    LinkedIdentifier, ListId, Name, NameKind,
};
use sanctions_snapshot::{ListMeta, Snapshot};

use crate::{CSV_HEADER, Catalog, Matched, Query, write_csv, write_jsonl};

fn meta(list: &str, category: Category) -> ListMeta {
    ListMeta {
        list: list.parse().unwrap(),
        category,
        publisher: "Example Publisher".into(),
        title: "Example list".into(),
        url: "https://example.org/list".into(),
        license: "public domain".into(),
        published: Some("2026-11-01".into()),
        fetched: 0,
        entries: 0,
    }
}

fn entry(id: &str, category: Category, kind: EntityKind, names: &[&str]) -> Entry {
    let mut e = Entry::new(id.parse::<EntryId>().unwrap(), category, kind);
    for (i, n) in names.iter().enumerate() {
        let kind = if i == 0 {
            NameKind::Primary
        } else {
            NameKind::Alias
        };
        e.names.push(Name::new(n, kind).unwrap());
    }
    e
}

fn catalog() -> Catalog {
    Catalog::new(snapshot())
}

fn snapshot() -> Snapshot {
    let mut bank = entry(
        "us-ofac-sdn:1",
        Category::Sanction,
        EntityKind::Organization,
        &[
            "Public Joint Stock Company Example Bank",
            "Example Bank PJSC",
        ],
    );
    bank.identifiers = vec![
        Identifier::bic("EXAMPL2A").unwrap(),
        Identifier::domain("example-bank.example").unwrap(),
        Identifier::registration("xx-reg", "1027700000001").unwrap(),
    ];
    bank.countries = vec![CountryCode::new("XX").unwrap()];
    bank.linked = vec![LinkedIdentifier {
        identifier: Identifier::lei("EXAMPLE0000000000184").unwrap(),
        via: "gleif".into(),
    }];
    let mut trading = entry(
        "uk-ch-insolvency:00123456",
        Category::Insolvency,
        EntityKind::Organization,
        &["Example Trading Limited"],
    );
    trading.identifiers = vec![Identifier::registration("gb-crn", "123456").unwrap()];
    trading.programs = vec!["Liquidation".into()];
    trading.since = Some("2026-10-01".into());
    let person = entry(
        "us-ofac-sdn:2",
        Category::Sanction,
        EntityKind::Person,
        &["Jane Example"],
    );
    let csl = entry(
        "us-csl:9",
        Category::ExportControl,
        EntityKind::Organization,
        &["Example Electronics Trading, Co."],
    );
    Snapshot::new(
        1,
        vec![
            meta("us-ofac-sdn", Category::Sanction),
            meta("uk-ch-insolvency", Category::Insolvency),
            meta("us-csl", Category::ExportControl),
        ],
        vec![bank, trading, person, csl],
    )
    .unwrap()
}

fn ids(c: &Catalog, q: Query) -> Vec<String> {
    c.search(&q)
        .results
        .iter()
        .map(|f| f.entry.id.to_string())
        .collect()
}

fn text(t: &str) -> Query {
    Query {
        text: t.into(),
        ..Query::default()
    }
}

#[test]
fn finds_by_partial_name() {
    let c = catalog();
    assert_eq!(ids(&c, text("example bank")), ["us-ofac-sdn:1"]);
    assert_eq!(ids(&c, text("Exampel Bank")), ["us-ofac-sdn:1"]);
    let trading = ids(&c, text("example trading"));
    assert_eq!(trading.len(), 2);
    assert!(trading.contains(&"uk-ch-insolvency:00123456".to_string()));
    assert!(ids(&c, text("nothing like it")).is_empty());
    let r = c.search(&text("example bank"));
    assert!(matches!(&r.results[0].matched, Matched::Name { score, .. } if *score > 0.8));
}

#[test]
fn finds_by_identifiers() {
    let c = catalog();
    for q in [
        "EXAMPL2AXXX",
        "exampl2a",
        "https://www.example-bank.example/about",
        "mail.example-bank.example",
        "someone@example-bank.example",
        "1027700000001",
        "xx-reg:1027700000001",
    ] {
        assert_eq!(ids(&c, text(q)), ["us-ofac-sdn:1"], "{q}");
    }
    let lei = c.search(&text("EXAMPLE0000000000184"));
    assert_eq!(lei.identifier, Some(IdentifierKind::Lei));
    assert!(matches!(
        &lei.results[0].matched,
        Matched::Identifier { linked: true, .. }
    ));
    assert_eq!(ids(&c, text("123456")), ["uk-ch-insolvency:00123456"]);
    assert_eq!(
        ids(&c, text("gb-crn:00123456")),
        ["uk-ch-insolvency:00123456"]
    );
}

#[test]
fn filters_and_pages() {
    let c = catalog();
    let only = |q: Query| ids(&c, q);
    assert_eq!(
        only(Query {
            text: "example".into(),
            category: Some(Category::Insolvency),
            ..Query::default()
        }),
        ["uk-ch-insolvency:00123456"]
    );
    assert_eq!(
        only(Query {
            kind: Some(EntityKind::Person),
            ..Query::default()
        }),
        ["us-ofac-sdn:2"]
    );
    assert_eq!(
        only(Query {
            list: Some(ListId::new("us-csl").unwrap()),
            ..Query::default()
        }),
        ["us-csl:9"]
    );
    assert_eq!(
        only(Query {
            country: Some(CountryCode::new("xx").unwrap()),
            ..Query::default()
        }),
        ["us-ofac-sdn:1"]
    );
    let all = c.search(&Query {
        limit: 2,
        offset: 1,
        ..Query::default()
    });
    assert_eq!(all.total, 4);
    assert_eq!(all.results.len(), 2);
    assert_eq!(c.search(&text(&"a".repeat(10_000))).total, 0);
}

#[test]
fn lookup_and_counts() {
    let c = catalog();
    let id: EntryId = "us-csl:9".parse().unwrap();
    assert_eq!(c.get(&id).unwrap().id, id);
    assert!(c.get(&"us-csl:10".parse().unwrap()).is_none());
    assert_eq!(c.count_by_category()[&Category::Sanction], 2);
    assert_eq!(c.lists().len(), 3);
}

#[test]
fn exports() {
    let c = catalog();
    let mut jsonl = Vec::new();
    write_jsonl(&mut jsonl, &c, 0..c.len()).unwrap();
    let lines: Vec<&str> = std::str::from_utf8(&jsonl).unwrap().lines().collect();
    assert_eq!(lines.len(), 4);
    let first: Entry = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first, c.entry_at(0));

    let mut csv = Vec::new();
    write_csv(&mut csv, &c, 0..c.len(), true).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    let rows: Vec<&str> = csv.lines().collect();
    assert_eq!(rows[0], CSV_HEADER);
    assert_eq!(rows.len(), 5);
    assert!(csv.contains("\"Example Electronics Trading, Co.\""));
    assert!(csv.contains("lei:EXAMPLE0000000000184 (gleif)"));
    assert!(csv.contains(
        "uk-ch-insolvency:00123456,uk-ch-insolvency,insolvency,organization,Example Trading Limited,,registration:gb-crn:00123456,,,Liquidation,2026-10-01,"
    ));
}

#[test]
fn opens_sealed_bytes_like_a_snapshot() {
    let snapshot = snapshot();
    let sealed = snapshot.seal(None);
    let opened = Catalog::open(&sealed, None).unwrap();
    let built = Catalog::new(snapshot.clone());
    assert_eq!(opened.snapshot(), &snapshot.id());
    assert_eq!(opened.snapshot(), built.snapshot());
    assert_eq!(opened.entries().collect::<Vec<_>>(), snapshot.entries);
    assert_eq!(opened.name_count(), built.name_count());
    assert_eq!(opened.range().len(), snapshot.range().len());
    assert_eq!(
        ids(&opened, text("example bank")),
        ids(&built, text("example bank"))
    );
    assert_eq!(opened.id_at(1), snapshot.entries[1].id,);
    assert!(Catalog::open(&sealed[..sealed.len() - 10], None).is_err());
}
