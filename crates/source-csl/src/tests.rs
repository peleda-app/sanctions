use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::CslSource;

const FIXTURE: &[u8] = include_bytes!("../fixtures/consolidated.json");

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
    conformance(&CslSource::new(), FIXTURE);
}

#[test]
fn reads_records() {
    let (meta, entries) = collect(&CslSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-01"));
    assert_eq!(meta.entries, 4);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 3);

    let org = &entries[0];
    assert_eq!(org.id.to_string(), format!("us-csl:{}e1", "0".repeat(54)));
    assert_eq!(org.category, Category::ExportControl);
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("Example Electronics Trading Company", NameKind::Primary),
            ("Example Electronics Co", NameKind::Alias),
            ("EEC Trading", NameKind::Alias),
            ("Example Electrónica", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(org),
        [
            "email:sales@example-electronics.example",
            "domain:example-electronics.example",
        ]
    );
    assert_eq!(countries(org), ["CN", "GB", "HK", "TR"]);
    assert_eq!(org.since.as_deref(), Some("2020-01-01"));
    assert_eq!(org.link, None);
    assert_eq!(
        org.programs,
        ["Entity List (EL) - Bureau of Industry and Security"]
    );

    let person = &entries[1];
    assert_eq!(person.id.local(), format!("{}d1", "0".repeat(30)));
    assert_eq!(person.category, Category::ExportControl);
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("Jane Example", NameKind::Primary),
            ("Janet Example", NameKind::Alias),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert!(person.countries.is_empty());
    assert_eq!(person.programs, ["ITAR Debarred (DTC) - State Department"]);
    assert_eq!(person.since, None);

    let body = &entries[2];
    assert!(body.id.local().starts_with("h:"));
    assert_eq!(body.id.local().len(), 18);
    assert_eq!(body.category, Category::ExportControl);
    assert_eq!(body.kind, EntityKind::Unknown);
    assert_eq!(
        names(body),
        [(
            "Example Ministry of Defence of the Republic of Exampleland",
            NameKind::Primary
        )]
    );
    assert_eq!(countries(body), ["CN"]);
    assert_eq!(body.since.as_deref(), Some("2000-08-01"));
    assert_eq!(
        body.programs,
        [
            "Example Nonproliferation Act",
            "Nonproliferation Sanctions (ACN) - State Department"
        ]
    );

    let vessel = &entries[3];
    assert_eq!(vessel.kind, EntityKind::Vessel);
    assert_eq!(names(vessel), [("Example Star", NameKind::Primary)]);
    assert_eq!(
        identifiers(vessel),
        [
            "crypto:0xabcdef0123456789abcdef0123456789abcdef01",
            "bic:EXAMPL2A",
            "imo:9876543",
        ]
    );
    assert_eq!(countries(vessel), ["PA"]);
    assert_eq!(vessel.since, None);

    assert!(
        entries
            .iter()
            .all(|e| e.primary_name().unwrap().text() != "Example Sanctioned Holdings")
    );
}

#[test]
fn derived_ids_are_stable() {
    let id = |input: &str| {
        let (_, entries) = collect(&CslSource::new(), &mut input.as_bytes()).unwrap();
        entries[0].id.clone()
    };
    let a = id(r#"{"results":[{"source":"X","name":"A","id":"a b"}]}"#);
    let b = id(r#"{"results":[{"source":"Y","name":"B","id":"a b"}]}"#);
    let c = id(r#"{"results":[{"source":"X","name":"A","id":"a c"}]}"#);
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn alt_names_may_be_a_string() {
    let input = r#"{"results":[{"source":"Unverified List (UVL) - Bureau of Industry and Security",
        "name":"Example Optics","alt_names":"Example Optics Ltd; Optics Example","id":"x1"}]}"#;
    let (meta, entries) = collect(&CslSource::new(), &mut input.as_bytes()).unwrap();
    assert_eq!(meta.published, None);
    assert_eq!(
        names(&entries[0]),
        [
            ("Example Optics", NameKind::Primary),
            ("Example Optics Ltd", NameKind::Alias),
            ("Optics Example", NameKind::Alias),
        ]
    );
}

#[test]
fn rejects_other_documents() {
    let long = format!(
        r#"{{"results":[{{"name":"A","id":"1","remarks":"{}"}}]}}"#,
        "a".repeat(70_000)
    );
    for input in [
        &b"[]"[..],
        b"{}",
        b"{\"results\":{}}",
        b"{\"results\":null}",
        b"{\"results\":[],\"results\":[]}",
        b"{\"results\":[{\"name\":42,\"id\":\"1\"}]}",
        b"not json",
        b"{\"results\":[{\"name\":\"A\",\"id\":\"1\"}",
        b"{\"results\":[{\"name\":\"A\xff\",\"id\":\"1\"}]}",
        b"{\"results\":[{\"name\":\"A\",\"id\":\"1\",\"remarks\":\"\xed\xa0\x80\"}]}",
        b"{\"results\":[]} {}",
        b"{\"results\":[]} x",
        long.as_bytes(),
    ] {
        match collect(&CslSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(m)) => assert!(!m.contains("A\""), "{m}"),
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
    assert!(collect(&CslSource::new(), &mut &b"{\"results\":[]}\n"[..]).is_ok());
}

#[test]
fn errors_carry_no_content() {
    let input = br#"{"results":[{"name":["Jane Example"],"id":"1"}]}"#;
    match collect(&CslSource::new(), &mut &input[..]) {
        Err(SourceError::Malformed(m)) => assert!(!m.contains("Jane"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn sink_error_stops_the_parse() {
    let mut seen = 0;
    let stop = SourceError::Stopped("full".into());
    let result = CslSource::new().parse(&mut &FIXTURE[..], &mut |_| {
        seen += 1;
        if seen == 2 { Err(stop.clone()) } else { Ok(()) }
    });
    assert_eq!(result, Err(stop));
    assert_eq!(seen, 2);
}

#[test]
fn read_errors_are_reported() {
    struct Failing;
    impl std::io::Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::ConnectionReset.into())
        }
    }
    let mut input = std::io::BufReader::new(Failing);
    assert!(matches!(
        collect(&CslSource::new(), &mut input),
        Err(SourceError::Read(_))
    ));
}

#[test]
fn info() {
    let info = CslSource::new().info().clone();
    assert_eq!(info.list.as_str(), "us-csl");
    assert_eq!(info.category, Category::ExportControl);
    assert!(info.url.ends_with("consolidated.json"));
}

fn report(source: &CslSource, input: &mut dyn std::io::BufRead) {
    let mut by_source = std::collections::BTreeMap::new();
    let mut by_category = std::collections::BTreeMap::new();
    let mut by_kind = std::collections::BTreeMap::new();
    let mut identifiers = std::collections::BTreeMap::new();
    let mut with_country = 0u64;
    let meta = source
        .parse(input, &mut |e| {
            let list = e
                .programs
                .iter()
                .find(|p| p.contains(" - "))
                .cloned()
                .unwrap_or_default();
            *by_source.entry(list).or_insert(0u64) += 1;
            *by_category.entry(e.category.as_str()).or_insert(0u64) += 1;
            *by_kind.entry(format!("{:?}", e.kind)).or_insert(0u64) += 1;
            with_country += u64::from(!e.countries.is_empty());
            for id in &e.identifiers {
                *identifiers.entry(id.kind().as_str()).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    eprintln!(
        "{}: {meta:?}\nby source {by_source:#?}\nby category {by_category:?} kinds {by_kind:?} \
         identifiers {identifiers:?} with countries {with_country}",
        source.info().list
    );
    assert!(meta.published.is_some());
    assert!(meta.entries > 3_000, "{} entries", meta.entries);
    assert!(by_category.get("debarment").copied().unwrap_or(0) > 100);
    assert!(by_source.keys().all(|s| !s.contains("Treasury")));
}

#[test]
#[ignore = "downloads the live Consolidated Screening List"]
fn live() {
    let source = CslSource::new();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    report(&source, &mut input);
    assert!(child.wait().unwrap().success());
}
