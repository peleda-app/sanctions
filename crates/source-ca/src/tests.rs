use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{
    CaSource,
    parse::{aliases, english, local_id},
};

const FIXTURE: &[u8] = include_bytes!("../fixtures/sema-lmes.xml");

fn names(e: &sanctions_core::Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn identifiers(e: &sanctions_core::Entry) -> Vec<String> {
    e.identifiers.iter().map(Identifier::to_string).collect()
}

#[test]
fn conforms() {
    conformance(&CaSource::new(), FIXTURE);
}

#[test]
fn reads_records() {
    let (meta, entries) = collect(&CaSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published, None);
    assert_eq!(meta.entries, 6);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 1);

    let ids: Vec<_> = entries.iter().map(|e| e.id.local()).collect();
    assert_eq!(
        ids,
        [
            "exampleland/1-part1/1",
            "exampleland/1-part2/2",
            "exampleland/1.1/3",
            "exampleland/1.1/4",
            "jeor/1",
            "exampleland/1-part1/1-2",
        ]
    );

    let person = &entries[0];
    assert_eq!(person.id.to_string(), "ca-sema:exampleland/1-part1/1");
    assert_eq!(person.category, Category::Sanction);
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("Jane Quinn EXAMPLE", NameKind::Primary),
            ("Jane Q. Example", NameKind::Alias),
            ("Джейн Пример", NameKind::Alias),
            ("Janet", NameKind::Weak),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert!(person.countries.is_empty());
    assert_eq!(person.programs, ["Exampleland"]);

    assert_eq!(entries[0].since.as_deref(), Some("2024-01-15"));
    assert_eq!(entries[0].link, None);
    let org = &entries[1];
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("Example Trading Company & Partners", NameKind::Primary),
            ("Example Trading Co, LLC", NameKind::Alias),
            ("ООО \"Пример\", ООО", NameKind::Alias),
            ("Example Holdings", NameKind::Alias),
        ]
    );

    let vessel = &entries[2];
    assert_eq!(vessel.kind, EntityKind::Vessel);
    assert_eq!(names(vessel), [("EXAMPLE STAR", NameKind::Primary)]);
    assert_eq!(identifiers(vessel), ["imo:1234567"]);

    assert_eq!(entries[2].since, None);
    let bad_imo = &entries[3];
    assert_eq!(bad_imo.kind, EntityKind::Vessel);
    assert!(bad_imo.identifiers.is_empty());

    let jeor = &entries[4];
    assert_eq!(names(jeor), [("John Example", NameKind::Primary)]);
    assert_eq!(
        jeor.programs,
        ["Justice for Example Officials Regulations (JEOR)"]
    );

    assert_eq!(
        names(&entries[5]),
        [("Sam Example-Other", NameKind::Primary)]
    );
}

#[test]
fn derives_ids() {
    assert_eq!(
        local_id("Russia", "1, Part 1", "94").as_deref(),
        Some("russia/1-part1/94")
    );
    assert_eq!(
        local_id("Myanmar (Burma)", "Part 2", "7").as_deref(),
        Some("myanmar-burma/part2/7")
    );
    assert_eq!(
        local_id("Some Regulations (SR)", "", "12").as_deref(),
        Some("sr/12")
    );
    assert_eq!(local_id("Russia", "1.1", " ").as_deref(), None);
    assert_eq!(local_id(&"a".repeat(70), "", "1"), None);
    assert_eq!(english(" Haiti / Haïti"), "Haiti");
    assert_eq!(english("Venezuela "), "Venezuela");
}

#[test]
fn splits_aliases() {
    assert_eq!(
        aliases("Example Co., LLC; Belarusian: Пример, Russian\u{a0}: Прыклад / (Other Example"),
        ["Example Co., LLC", "Пример", "Прыклад", "Other Example"]
    );
    assert_eq!(
        aliases("АО; and Example Farm Arabic: مثال; Former name: Old Example LLC"),
        ["Example Farm", "مثال", "Old Example LLC"]
    );
    assert_eq!(aliases("Example Plant: EP"), ["Example Plant: EP"]);
    assert!(aliases("  ").is_empty());
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"<?xml version=\"1.0\"?><export></export>"[..],
        b"<data-set></data-set><data-set/>",
        b"<data-set>&unknown;</data-set>",
        b"<data-set><record></data-set>",
        b"<data-set><record><Item-NumeroDarticle>\xff</Item-NumeroDarticle></record></data-set>",
    ] {
        match collect(&CaSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
}

#[test]
fn deep_nesting_is_refused() {
    let input = format!("<data-set>{}", "<a>".repeat(100));
    assert!(matches!(
        collect(&CaSource::new(), &mut input.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn info() {
    let info = CaSource::new().info().clone();
    assert_eq!(info.list.as_str(), "ca-sema");
    assert!(info.url.ends_with("sema-lmes.xml"));
}

#[test]
#[ignore = "downloads the live Canadian list"]
fn live() {
    let source = CaSource::new();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut kinds = std::collections::BTreeMap::new();
    let mut identifiers = 0u64;
    let mut names = 0u64;
    let meta = source
        .parse(&mut input, &mut |e| {
            *kinds.entry(format!("{:?}", e.kind)).or_insert(0u64) += 1;
            identifiers += e.identifiers.len() as u64;
            names += e.names.len() as u64;
            Ok(())
        })
        .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!(
        "{}: {meta:?} kinds {kinds:?} names {names} imo {identifiers}",
        source.info().list
    );
    assert!(meta.entries > 1_000, "{} entries", meta.entries);
    assert!(identifiers > 100);
}
