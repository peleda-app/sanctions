use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{
    EuSource,
    split::{Contact, candidates},
};

const FIXTURE: &[u8] = include_bytes!("../fixtures/fsf-1-1.xml");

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
    conformance(&EuSource::new(), FIXTURE);
}

#[test]
fn reads_entities() {
    let (meta, entries) = collect(&EuSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-07"));
    assert_eq!(meta.entries, 4);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 3);

    let org = &entries[0];
    assert_eq!(org.id.to_string(), "eu-fsf:EU.9001.12");
    assert_eq!(org.category, Category::Sanction);
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("Example Trading Company & Partners", NameKind::Primary),
            ("Пример Трейдинг", NameKind::Alias),
            ("Example Trading Co", NameKind::Alias),
            ("EXCO", NameKind::Weak),
        ]
    );
    assert_eq!(
        identifiers(org),
        [
            "email:info@example-trading.example",
            "email:sales@example.org",
            "domain:example-trading.example",
            "domain:example.org",
            "bic:EXAMPL2A",
            "registration:ru-inn:7700000009",
            "registration:ru-ogrn:1020000000008",
            "registration:ru-ogrn:302000000000002",
            "registration:xa-reg:0000000000",
            "registration:xb-tax:123456",
        ]
    );
    assert_eq!(countries(org), ["XA"]);
    assert_eq!(org.since.as_deref(), Some("2022-03-15"));
    assert_eq!(org.link, None);
    assert_eq!(org.programs, ["RUS", "UKR"]);

    let person = &entries[1];
    assert_eq!(person.id.to_string(), "eu-fsf:EU.9002.34");
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("Jane Q. Example", NameKind::Primary),
            ("Jane \"JQ\" Example", NameKind::Alias),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert_eq!(countries(person), ["XB"]);
    assert_eq!(person.programs, ["UKR"]);
    assert_eq!(person.since, None);

    let ship = &entries[2];
    assert_eq!(ship.kind, EntityKind::Organization);
    assert_eq!(names(ship), [("Example Star", NameKind::Primary)]);
    assert_eq!(identifiers(ship), ["imo:9876543"]);
    assert!(ship.countries.is_empty());
    assert!(ship.programs.is_empty());
    assert_eq!(ship.since, None);

    let russian = &entries[3];
    assert_eq!(russian.id.to_string(), "eu-fsf:EU.9006.90");
    assert_eq!(identifiers(russian), ["registration:ru-ogrn:1020000000008"]);
    assert_eq!(russian.since.as_deref(), Some("2025-06-30"));
}

#[test]
fn splits_contact_values() {
    let emails = |s: &str| candidates(s, Contact::Email);
    let webs = |s: &str| candidates(s, Contact::Website);
    assert_eq!(
        emails("a@example.org; b@example.org , c@example.org"),
        ["a@example.org", "b@example.org", "c@example.org"]
    );
    assert_eq!(
        emails("a@example.org and b@example.org / c@example.org  d@example.org"),
        [
            "a@example.org",
            "b@example.org",
            "c@example.org",
            "d@example.org"
        ]
    );
    assert_eq!(
        emails("jane@ example.org; jo@example. org; info@exam ple.org."),
        ["jane@example.org", "jo@example.org", "info@example.org"]
    );
    assert_eq!(
        emails("sa\u{ad}les@example.org; all offices worldwide"),
        ["sales@example.org"]
    );
    assert_eq!(
        webs("https://example.org/; www.example.com, example.net"),
        ["https://example.org/", "www.example.com", "example.net"]
    );
    assert_eq!(
        webs("https://exam ple.org/ www.example .com https://example.net/pa th"),
        [
            "https://example.org/",
            "www.example.com",
            "https://example.net/path"
        ]
    );
    assert_eq!(
        webs("Website: https ://example. org/ - example.com example.net"),
        ["https://example.org/", "example.com", "example.net"]
    );
    assert_eq!(webs("www.exam ple.org"), ["www.example.org"]);
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"<?xml version=\"1.0\"?><Sanctions></Sanctions>"[..],
        b"<export></export><export/>",
        b"<export><sanctionEntity euReferenceNumber=\"EU.1.1\"/>&unknown;</export>",
        b"<export><sanctionEntity euReferenceNumber=\"EU.&unknown;\"/></export>",
        b"<export><sanctionEntity></export>",
        b"<export><sanctionEntity euReferenceNumber=\"EU.1.1\">",
    ] {
        match collect(&EuSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
}

#[test]
fn invalid_utf8_is_malformed() {
    let input = b"<export><sanctionEntity euReferenceNumber=\"EU.1.1\"><nameAlias wholeName=\"\xff\"/></sanctionEntity></export>";
    assert!(matches!(
        collect(&EuSource::new(), &mut &input[..]),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn deep_nesting_is_refused() {
    let input = format!("<export>{}", "<a>".repeat(100));
    assert!(matches!(
        collect(&EuSource::new(), &mut input.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn info() {
    let info = EuSource::new().info().clone();
    assert_eq!(info.list.as_str(), "eu-fsf");
    assert_eq!(info.category, Category::Sanction);
    assert!(info.url.contains("xmlFullSanctionsList_1_1"));
}

fn count(source: &EuSource, input: &mut dyn std::io::BufRead) {
    let mut entries = 0u64;
    let mut kinds = std::collections::BTreeMap::new();
    let meta = source
        .parse(input, &mut |e| {
            entries += 1;
            for id in &e.identifiers {
                *kinds.entry(id.kind().as_str()).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    eprintln!("{}: {meta:?} identifiers {kinds:?}", source.info().list);
    assert!(meta.published.is_some());
    assert!(entries > 1_000, "{entries} entries");
    assert!(kinds.get("email").copied().unwrap_or(0) > 100);
}

#[test]
#[ignore = "downloads the live EU list"]
fn live() {
    let source = EuSource::new();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    count(&source, &mut input);
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "reads a local copy named by SANCTIONS_EU_FILE"]
fn local_copy() {
    let Ok(path) = std::env::var("SANCTIONS_EU_FILE") else {
        return;
    };
    let file = std::fs::File::open(path).expect("file opens");
    count(&EuSource::new(), &mut std::io::BufReader::new(file));
}

#[test]
fn skips_records_that_repeat_an_id() {
    let text = std::str::from_utf8(FIXTURE).unwrap();
    let start = text.find("<sanctionEntity ").unwrap();
    let end = text[start..].find("</sanctionEntity>").unwrap() + start + "</sanctionEntity>".len();
    let doubled = format!("{}{}{}", &text[..end], &text[start..end], &text[end..]);
    let (meta, entries) = collect(&EuSource::new(), &mut &FIXTURE[..]).unwrap();
    let (doubled_meta, doubled_entries) =
        collect(&EuSource::new(), &mut doubled.as_bytes()).unwrap();
    assert_eq!(doubled_entries, entries);
    assert_eq!(doubled_meta.entries, meta.entries);
    assert_eq!(doubled_meta.skipped_records, meta.skipped_records + 1);
}
