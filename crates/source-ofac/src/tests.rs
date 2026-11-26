use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::OfacSource;

const FIXTURE: &[u8] = include_bytes!("../fixtures/sdn-advanced.xml");

fn names(e: &sanctions_core::Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn identifiers(e: &sanctions_core::Entry) -> Vec<String> {
    e.identifiers.iter().map(Identifier::to_string).collect()
}

#[test]
fn conforms() {
    conformance(&OfacSource::sdn(), FIXTURE);
    conformance(&OfacSource::consolidated(), FIXTURE);
}

#[test]
fn reads_parties() {
    let (meta, entries) = collect(&OfacSource::sdn(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-07"));
    assert_eq!(meta.entries, 4);
    assert_eq!(meta.skipped_records, 1);
    assert_eq!(meta.skipped_identifiers, 2);

    let org = &entries[0];
    assert_eq!(org.id.to_string(), "us-ofac-sdn:90001");
    assert_eq!(org.category, Category::Sanction);
    assert_eq!(org.kind, EntityKind::Organization);
    assert_eq!(
        names(org),
        [
            ("EXAMPLE TRADING COMPANY & PARTNERS", NameKind::Primary),
            ("EXAMPLE TRADING CO", NameKind::Alias),
            ("ПРИМЕР ТРЕЙДИНГ", NameKind::Alias),
            ("EXCO", NameKind::Weak),
        ]
    );
    assert_eq!(
        identifiers(org),
        [
            "email:info@example.org",
            "email:sales@example-trading.example",
            "domain:example-trading.example",
            "domain:shop.example.org",
            "crypto:0xabcdef0123456789abcdef0123456789abcdef01",
            "bic:EXAMPL2A",
            "lei:EXAMPLE0000000000184",
            "registration:fr-siren:000000001",
            "registration:gb-crn:00123456",
            "registration:ru-inn:7700000009",
            "registration:ru-ogrn:1020000000008",
            "registration:ru-reg:00000001",
            "registration:xa-reg:HRB1234",
            "registration:xb-tax:000102",
        ]
    );
    assert_eq!(org.since.as_deref(), Some("2019-05-06"));
    assert_eq!(
        org.link.as_deref(),
        Some("https://sanctionssearch.ofac.treas.gov/Details.aspx?id=90001")
    );
    let countries: Vec<_> = org.countries.iter().map(|c| c.as_str()).collect();
    assert_eq!(countries, ["XA", "XB"]);
    assert!(org.programs.is_empty());

    let person = &entries[1];
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(names(person), [("Jane Q. EXAMPLE", NameKind::Primary)]);
    assert!(person.identifiers.is_empty());
    assert_eq!(person.since, None);

    let vessel = &entries[2];
    assert_eq!(vessel.kind, EntityKind::Vessel);
    assert_eq!(names(vessel), [("EXAMPLE STAR", NameKind::Primary)]);
    assert_eq!(identifiers(vessel), ["imo:1234567"]);
    assert_eq!(vessel.since.as_deref(), Some("2024-12-31"));

    let russian = &entries[3];
    assert_eq!(russian.id.to_string(), "us-ofac-sdn:90005");
    assert_eq!(identifiers(russian), ["registration:ru-inn:770000000082"]);
    assert_eq!(russian.since, None);
}

#[test]
fn entries_wait_for_the_end_of_the_file() {
    let cut = FIXTURE
        .windows(b"<SanctionsEntries>".len())
        .position(|w| w == b"<SanctionsEntries>")
        .unwrap();
    let mut seen = 0;
    let result = OfacSource::sdn().parse(&mut &FIXTURE[..cut], &mut |_| {
        seen += 1;
        Ok(())
    });
    assert!(matches!(result, Err(SourceError::Malformed(_))));
    assert_eq!(seen, 0);
}

#[test]
fn consolidated_uses_its_own_list_id() {
    let (_, entries) = collect(&OfacSource::consolidated(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(entries[0].id.to_string(), "us-ofac-cons:90001");
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"<?xml version=\"1.0\"?><export></export>"[..],
        b"<Sanctions><Sanctions></Sanctions></Sanctions><Sanctions/>",
        b"<Sanctions>&unknown;</Sanctions>",
        b"<Sanctions><DistinctParties></Sanctions>",
    ] {
        match collect(&OfacSource::sdn(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
}

#[test]
fn deep_nesting_is_refused() {
    let input = format!("<Sanctions>{}", "<a>".repeat(100));
    assert!(matches!(
        collect(&OfacSource::sdn(), &mut input.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn info() {
    let info = OfacSource::sdn().info().clone();
    assert_eq!(info.list.as_str(), "us-ofac-sdn");
    assert!(info.url.ends_with("SDN_ADVANCED.XML"));
}

fn live(source: OfacSource) {
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let stdout = child.stdout.take().unwrap();
    let mut input = std::io::BufReader::new(stdout);
    let mut entries = 0u64;
    let mut kinds = std::collections::BTreeMap::new();
    let meta = source
        .parse(&mut input, &mut |e| {
            entries += 1;
            for id in &e.identifiers {
                *kinds.entry(id.kind().as_str()).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!("{}: {meta:?} identifiers {kinds:?}", source.info().list);
    assert!(meta.published.is_some());
    assert!(entries > 1_000, "{entries} entries");
    assert!(kinds.get("email").copied().unwrap_or(0) > 100);
}

#[test]
#[ignore = "downloads the live SDN list"]
fn live_sdn() {
    live(OfacSource::sdn());
}

#[test]
#[ignore = "downloads the live consolidated list"]
fn live_consolidated() {
    let source = OfacSource::consolidated();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let meta = source.parse(&mut input, &mut |_| Ok(())).expect("parses");
    assert!(child.wait().unwrap().success());
    eprintln!("{}: {meta:?}", source.info().list);
    assert!(meta.entries > 0);
}

#[test]
fn skips_records_that_repeat_an_id() {
    let text = std::str::from_utf8(FIXTURE).unwrap();
    let start = text.find("<DistinctParty ").unwrap();
    let end = text[start..].find("</DistinctParty>").unwrap() + start + "</DistinctParty>".len();
    let doubled = format!("{}{}{}", &text[..end], &text[start..end], &text[end..]);
    let (meta, entries) = collect(&OfacSource::sdn(), &mut &FIXTURE[..]).unwrap();
    let (doubled_meta, doubled_entries) =
        collect(&OfacSource::sdn(), &mut doubled.as_bytes()).unwrap();
    assert_eq!(doubled_entries, entries);
    assert_eq!(doubled_meta.entries, meta.entries);
    assert_eq!(doubled_meta.skipped_records, meta.skipped_records + 1);
}
