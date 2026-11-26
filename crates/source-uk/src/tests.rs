use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{UkSource, parse::contacts};

const FIXTURE: &[u8] = include_bytes!("../fixtures/uk-sanctions-list.xml");

fn names(e: &sanctions_core::Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn identifiers(e: &sanctions_core::Entry) -> Vec<String> {
    e.identifiers.iter().map(Identifier::to_string).collect()
}

fn countries(e: &sanctions_core::Entry) -> Vec<&str> {
    e.countries.iter().map(|c| c.as_str()).collect()
}

#[test]
fn conforms() {
    conformance(&UkSource::new(), FIXTURE);
}

#[test]
fn reads_designations() {
    let (meta, entries) = collect(&UkSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-07"));
    assert_eq!(meta.entries, 3);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 6);

    let org = &entries[0];
    assert_eq!(org.id.to_string(), "uk-fcdo:XEX0001");
    assert_eq!(org.category, Category::Sanction);
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("EXAMPLE TRADING COMPANY & PARTNERS", NameKind::Primary),
            ("Example Trading Co", NameKind::Alias),
            ("Example Holdings", NameKind::Alias),
            ("ПРИМЕР ТРЕЙДИНГ", NameKind::Alias),
            ("EXCO", NameKind::Weak),
        ]
    );
    assert_eq!(
        identifiers(org),
        [
            "email:info@example.org",
            "email:office@example-trading.example",
            "email:sales@example-trading.example",
            "domain:example-trading.example",
            "domain:example-web.example",
            "domain:shop.example.org",
            "lei:EXAMPLE0000000000378",
            "registration:gb-crn:00123456",
            "registration:ru-inn:7700000009",
            "registration:ru-ogrn:1020000000008",
        ]
    );
    assert_eq!(countries(org), ["IS"]);
    assert_eq!(org.since.as_deref(), Some("2024-01-15"));
    assert_eq!(org.link, None);
    assert_eq!(
        org.programs,
        ["The Example (Sanctions) (EU Exit) Regulations 2019"]
    );

    let person = &entries[1];
    assert_eq!(person.id.local(), "XEX0002");
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("Jane Q. EXAMPLE", NameKind::Primary),
            ("Janet EXAMPLE", NameKind::Alias),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert_eq!(countries(person), ["CY"]);
    assert_eq!(person.since.as_deref(), Some("2025-12-02"));

    let vessel = &entries[2];
    assert_eq!(vessel.kind, EntityKind::Vessel);
    assert_eq!(names(vessel), [("EXAMPLE STAR", NameKind::Primary)]);
    assert_eq!(identifiers(vessel), ["imo:1234567"]);
    assert_eq!(vessel.since, None);
    assert_eq!(countries(vessel), ["PA"]);
    assert_eq!(
        vessel.programs,
        ["The Other Example (Sanctions) Regulations 2023"]
    );
}

#[test]
fn splits_contact_fields() {
    let run = |raw: &str| {
        let mut out = Vec::new();
        let mut skipped = 0;
        contacts(raw, &mut out, &mut skipped);
        let out: Vec<_> = out.iter().map(Identifier::to_string).collect();
        (out, skipped)
    };
    assert_eq!(
        run("a@example.org,  b@example.org\u{a0}c@example.org"),
        (
            vec![
                "email:a@example.org".into(),
                "email:b@example.org".into(),
                "email:c@example.org".into()
            ],
            0
        )
    );
    assert_eq!(run("request@broken example.com"), (vec![], 1));
    assert_eq!(
        run("www.example.com (example.org)"),
        (
            vec!["domain:example.com".into(), "domain:example.org".into()],
            0
        )
    );
    assert_eq!(
        run("info@example.org"),
        (vec!["email:info@example.org".into()], 0)
    );
    assert_eq!(
        run("Social media: https://t.me/example and https://www.youtube.com/@example"),
        (vec![], 2)
    );
    assert_eq!(run("www.broken example.net/path"), (vec![], 1));
    assert_eq!(
        run("https://example.org/a?id=1@x http://example.net/x y"),
        (
            vec!["domain:example.org".into(), "domain:example.net".into()],
            0
        )
    );
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"<?xml version=\"1.0\"?><export></export>"[..],
        b"<Designations></Designations><Designations/>",
        b"<Designations>&unknown;</Designations>",
        b"<Designations><Designation></Designations>",
        b"<Designations><Designation><UniqueID>X\xff</UniqueID></Designation></Designations>",
    ] {
        match collect(&UkSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
}

#[test]
fn deep_nesting_is_refused() {
    let input = format!("<Designations>{}", "<a>".repeat(100));
    assert!(matches!(
        collect(&UkSource::new(), &mut input.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn duplicate_ids_are_skipped() {
    let one = "<Designation><UniqueID>XEX0001</UniqueID><Names><Name><Name6>A</Name6>\
               <NameType>Primary Name</NameType></Name></Names></Designation>";
    let input = format!("<Designations>{one}{one}</Designations>");
    let (meta, entries) = collect(&UkSource::new(), &mut input.as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(meta.skipped_records, 1);
    assert_eq!(meta.published, None);
}

#[test]
fn info() {
    let info = UkSource::new().info().clone();
    assert_eq!(info.list.as_str(), "uk-fcdo");
    assert!(info.url.ends_with("UK-Sanctions-List.xml"));
}

fn report(source: &UkSource, input: &mut dyn std::io::BufRead) {
    let mut kinds = std::collections::BTreeMap::new();
    let mut by_kind = std::collections::BTreeMap::new();
    let mut with_country = 0u64;
    let meta = source
        .parse(input, &mut |e| {
            *by_kind.entry(format!("{:?}", e.kind)).or_insert(0u64) += 1;
            with_country += u64::from(!e.countries.is_empty());
            for id in &e.identifiers {
                *kinds.entry(id.kind().as_str()).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    eprintln!(
        "{}: {meta:?} kinds {by_kind:?} identifiers {kinds:?} with countries {with_country}",
        source.info().list
    );
    assert!(meta.published.is_some());
    assert!(meta.entries > 1_000, "{} entries", meta.entries);
    assert!(kinds.get("email").copied().unwrap_or(0) > 100);
    assert!(kinds.get("imo").copied().unwrap_or(0) > 100);
}

#[test]
#[ignore = "downloads the live UK Sanctions List"]
fn live() {
    let source = UkSource::new();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    report(&source, &mut input);
    assert!(child.wait().unwrap().success());
}
