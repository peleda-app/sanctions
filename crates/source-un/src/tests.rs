use sanctions_core::{Category, EntityKind, Identifier, IdentifierKind, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{UnSource, comments};

const FIXTURE: &[u8] = include_bytes!("../fixtures/consolidated.xml");

fn names(e: &sanctions_core::Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn identifiers(e: &sanctions_core::Entry) -> Vec<String> {
    e.identifiers.iter().map(Identifier::to_string).collect()
}

#[test]
fn conforms() {
    conformance(&UnSource::new(), FIXTURE);
}

#[test]
fn reads_individuals_and_entities() {
    let (meta, entries) = collect(&UnSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-07"));
    assert_eq!(meta.entries, 2);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 2);

    let person = &entries[0];
    assert_eq!(person.id.to_string(), "un-sc:QDi.901");
    assert_eq!(person.category, Category::Sanction);
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("JANE QUINCY EXAMPLE", NameKind::Primary),
            ("Джейн Пример", NameKind::Alias),
            ("Jane Exampel", NameKind::Alias),
            ("J. Q. Example", NameKind::Alias),
            ("Jane Q. Example", NameKind::Alias),
            ("Umm Example", NameKind::Weak),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert!(person.countries.is_empty());
    assert_eq!(person.programs, ["Al-Qaida"]);
    assert_eq!(person.since.as_deref(), Some("2026-01-10"));
    assert_eq!(person.link, None);

    let org = &entries[1];
    assert_eq!(org.id.to_string(), "un-sc:KPe.901");
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("EXAMPLE TRADING COMPANY & PARTNERS", NameKind::Primary),
            ("EXAMPLE TRADING CO", NameKind::Alias),
            ("EXAMPLE IMPORT CORPORATION", NameKind::Alias),
            ("EXCO", NameKind::Weak),
        ]
    );
    assert_eq!(
        identifiers(org),
        [
            "email:contact@example.com",
            "email:info@example-trading.example",
            "email:sales@example.org",
            "bic:EXAMPL2A",
            "imo:9876543",
        ]
    );
    assert_eq!(org.programs, ["DPRK"]);
    assert_eq!(org.since.as_deref(), Some("2015-07-01"));
}

#[test]
fn finds_labelled_identifiers_in_comments() {
    let found = |s: &str| comments::identifiers(s);
    assert_eq!(
        found("SWIFT: EXAMPL2A. Also BIC EXAMPL2A123, swift/bic: (EXAMPL3B)"),
        [
            (IdentifierKind::Bic, "EXAMPL2A".to_string()),
            (IdentifierKind::Bic, "EXAMPL2A123".to_string()),
            (IdentifierKind::Bic, "EXAMPL3B".to_string()),
        ]
    );
    assert_eq!(
        found("SWIFT code not provided. Ivanovich IMOVICH, IMO number:\n1234567."),
        [(IdentifierKind::Imo, "1234567".to_string())]
    );
    assert_eq!(
        found("IMO number unknown since 2020; contact: jane@example.org."),
        [(IdentifierKind::Email, "jane@example.org".to_string())]
    );
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"<?xml version=\"1.0\"?><export></export>"[..],
        b"<CONSOLIDATED_LIST></CONSOLIDATED_LIST><CONSOLIDATED_LIST/>",
        b"<CONSOLIDATED_LIST><INDIVIDUALS>&unknown;</INDIVIDUALS></CONSOLIDATED_LIST>",
        b"<CONSOLIDATED_LIST dateGenerated=\"&unknown;\"></CONSOLIDATED_LIST>",
        b"<CONSOLIDATED_LIST><INDIVIDUALS></CONSOLIDATED_LIST>",
        b"<CONSOLIDATED_LIST><INDIVIDUALS><INDIVIDUAL>",
    ] {
        match collect(&UnSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
}

#[test]
fn invalid_utf8_is_malformed() {
    let input = b"<CONSOLIDATED_LIST><INDIVIDUALS><INDIVIDUAL><FIRST_NAME>\xff</FIRST_NAME></INDIVIDUAL></INDIVIDUALS></CONSOLIDATED_LIST>";
    assert!(matches!(
        collect(&UnSource::new(), &mut &input[..]),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn deep_nesting_is_refused() {
    let input = format!("<CONSOLIDATED_LIST>{}", "<a>".repeat(100));
    assert!(matches!(
        collect(&UnSource::new(), &mut input.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn info() {
    let info = UnSource::new().info().clone();
    assert_eq!(info.list.as_str(), "un-sc");
    assert_eq!(info.category, Category::Sanction);
    assert!(info.url.ends_with("consolidated.xml"));
}

fn count(source: &UnSource, input: &mut dyn std::io::BufRead) {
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
    assert!(entries > 500, "{entries} entries");
}

#[test]
#[ignore = "downloads the live UN list"]
fn live() {
    let source = UnSource::new();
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
#[ignore = "reads a local copy named by SANCTIONS_UN_FILE"]
fn local_copy() {
    let Ok(path) = std::env::var("SANCTIONS_UN_FILE") else {
        return;
    };
    let file = std::fs::File::open(path).expect("file opens");
    count(&UnSource::new(), &mut std::io::BufReader::new(file));
}

#[test]
fn skips_records_that_repeat_an_id() {
    let text = std::str::from_utf8(FIXTURE).unwrap();
    let start = text.find("<INDIVIDUAL>").unwrap();
    let end = text[start..].find("</INDIVIDUAL>").unwrap() + start + "</INDIVIDUAL>".len();
    let doubled = format!("{}{}{}", &text[..end], &text[start..end], &text[end..]);
    let (meta, entries) = collect(&UnSource::new(), &mut &FIXTURE[..]).unwrap();
    let (doubled_meta, doubled_entries) =
        collect(&UnSource::new(), &mut doubled.as_bytes()).unwrap();
    assert_eq!(doubled_entries, entries);
    assert_eq!(doubled_meta.entries, meta.entries);
    assert_eq!(doubled_meta.skipped_records, meta.skipped_records + 1);
}
