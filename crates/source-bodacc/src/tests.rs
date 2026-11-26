use sanctions_core::{Category, EntityKind, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{BodaccSource, parse, rules::Tally};

const FIXTURE: &[u8] = include_bytes!("../fixtures/collective.json");

fn names(e: &sanctions_core::Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn link(id: &str) -> Option<String> {
    Some(format!(
        "https://www.bodacc.fr/pages/annonces-commerciales-detail/?q.id=id:{id}"
    ))
}

#[test]
fn conforms() {
    conformance(&BodaccSource::new(), FIXTURE);
}

#[test]
fn reads_companies() {
    let (meta, entries) = collect(&BodaccSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-06-26"));
    assert_eq!(meta.entries, 6);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 0);
    let locals: Vec<_> = entries.iter().map(|e| e.id.local()).collect();
    assert_eq!(
        locals,
        [
            "000000011",
            "000000022",
            "000000044",
            "000000088",
            "000000099",
            "000000112"
        ]
    );

    let open = &entries[0];
    assert_eq!(open.id.to_string(), "fr-bodacc:000000011");
    assert_eq!(open.category, Category::Insolvency);
    assert_eq!(open.kind, EntityKind::Organization);
    assert_eq!(
        names(open),
        [
            ("EXAMPLE BATIMENT", NameKind::Primary),
            ("EXB", NameKind::Alias)
        ]
    );
    assert_eq!(
        open.identifiers,
        [Identifier::registration("fr-siren", "000000011").unwrap()]
    );
    assert_eq!(open.countries.len(), 1);
    assert_eq!(open.countries[0].as_str(), "FR");
    assert_eq!(
        open.programs,
        ["Jugement d'ouverture de liquidation judiciaire"]
    );
    assert_eq!(open.since.as_deref(), Some("2026-03-02"));
    assert_eq!(open.link, link("A202600501101"));

    let converted = &entries[1];
    assert_eq!(
        converted.programs,
        ["Jugement de conversion en liquidation judiciaire"]
    );
    assert_eq!(converted.since.as_deref(), Some("2025-11-03"));
    assert_eq!(converted.link, link("A202600751202"));

    let gone = &entries[2];
    assert_eq!(
        gone.programs,
        ["Jugement de clôture pour insuffisance d'actif"]
    );
    assert_eq!(gone.since.as_deref(), Some("2025-06-02"));

    let ongoing = &entries[3];
    assert_eq!(names(ongoing), [("EXAMPLE SERVICES", NameKind::Primary)]);
    assert_eq!(ongoing.programs, ["Dépôt de l'état des créances"]);
    assert_eq!(ongoing.since, None);

    let extended = &entries[4];
    assert_eq!(names(extended), [("EXAMPLE HOLDING", NameKind::Primary)]);
    assert_eq!(
        extended.programs,
        ["Jugement d'extension de liquidation judiciaire"]
    );
    assert_eq!(extended.since.as_deref(), Some("2026-05-18"));

    let corrected = &entries[5];
    assert_eq!(
        names(corrected),
        [("EXAMPLE LOGISTIQUE FRANCE", NameKind::Primary)]
    );
    assert_eq!(corrected.since.as_deref(), Some("2026-05-05"));
    assert_eq!(corrected.link, link("A202600992202"));
}

#[test]
fn counts_rules() {
    let list = BodaccSource::new().info().list.clone();
    let (_, tally) = parse::parse(&list, &mut &FIXTURE[..], &mut |_| Ok(())).unwrap();
    assert_eq!(
        tally,
        Tally {
            notices: 21,
            natural_persons: 2,
            unregistered: 1,
            corrections: 2,
            companies: 11,
            kept_open: 4,
            kept_ongoing: 1,
            kept_gone: 1,
            dropped_closed: 1,
            dropped_plan: 1,
            dropped_gone: 1,
            dropped_ignored: 1,
            dropped_cancelled: 1,
        }
    );
}

#[test]
fn order_does_not_matter() {
    let text = std::str::from_utf8(FIXTURE).unwrap().trim();
    let inner = &text[1..text.len() - 1];
    let mut records: Vec<&str> = inner.split(",\n").collect();
    records.reverse();
    let reversed = format!("[{}]", records.join(",\n"));
    let source = BodaccSource::new();
    let (meta, entries) = collect(&source, &mut reversed.as_bytes()).unwrap();
    let (meta_sorted, sorted) = collect(&source, &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta, meta_sorted);
    assert_eq!(entries, sorted);
}

#[test]
fn empty_export() {
    let (meta, entries) = collect(&BodaccSource::new(), &mut &b"[]"[..]).unwrap();
    assert!(entries.is_empty());
    assert_eq!(meta.published, None);
}

#[test]
fn rejects_other_documents() {
    for input in [
        &b"{\"results\": []}"[..],
        b"[1, 2]",
        b"[{\"id\": 5}]",
        b"[] []",
        b"\"text\"",
    ] {
        match collect(&BodaccSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!(
                "{:?} is malformed, got {other:?}",
                String::from_utf8_lossy(input)
            ),
        }
    }
}

#[test]
fn rejects_invalid_utf8_and_long_strings() {
    let bad = b"[{\"id\": \"A\xff\"}]";
    assert!(matches!(
        collect(&BodaccSource::new(), &mut &bad[..]),
        Err(SourceError::Malformed(_))
    ));
    let long = format!("[{{\"id\": \"{}\"}}]", "A".repeat(70_000));
    assert!(matches!(
        collect(&BodaccSource::new(), &mut long.as_bytes()),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn read_errors() {
    struct Failing;
    impl std::io::Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("boom"))
        }
    }
    let mut input = std::io::BufReader::new(Failing);
    assert!(matches!(
        collect(&BodaccSource::new(), &mut input),
        Err(SourceError::Read(_))
    ));
}

#[test]
fn info_and_urls() {
    let source = BodaccSource::new();
    let info = source.info();
    assert_eq!(info.list.as_str(), "fr-bodacc");
    assert_eq!(info.category, Category::Insolvency);
    assert_eq!(info.license, "Licence Ouverte 2.0");
    assert!(info.url.contains("now%28months%3D-18%29"));
    assert_eq!(
        source.urls("2026-11-23"),
        [
            "https://bodacc-datadila.opendatasoft.com/api/explore/v2.1/catalog/datasets/annonces-commerciales/exports/json\
             ?select=id%2Cdateparution%2Ctypeavis%2Clistepersonnes%2Cjugement%2Cparutionavisprecedent\
             &where=familleavis%3D%27collective%27%20and%20dateparution%3E%3Ddate%272025-05-23%27\
             &order_by=dateparution%2Cid"
        ]
    );
    assert!(BodaccSource::with_window(6).urls("2026-11-23")[0].contains("date%272026-05-23%27"));
    assert_eq!(source.urls("not a date"), std::slice::from_ref(&info.url));
}

#[test]
#[ignore = "downloads about 375 MB (52 MB gzipped) of live BODACC notices"]
fn live() {
    let source = BodaccSource::new();
    let today = std::process::Command::new("date")
        .args(["-u", "+%F"])
        .output()
        .expect("date runs");
    let today = String::from_utf8(today.stdout).unwrap();
    let url = source.urls(today.trim()).remove(0);
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--compressed", "--max-time", "1800", &url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut with_since = 0u64;
    let mut with_alias = 0u64;
    let mut programs = std::collections::BTreeMap::new();
    let (meta, tally) = parse::parse(&source.info().list, &mut input, &mut |e| {
        with_since += u64::from(e.since.is_some());
        with_alias += u64::from(e.names.len() > 1);
        *programs.entry(e.programs.join(", ")).or_insert(0u64) += 1;
        Ok(())
    })
    .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!(
        "{}: {meta:?}\n{tally:#?}\nwith since {with_since}, with alias {with_alias}\nby programme {programs:#?}",
        source.info().list
    );
    assert!(meta.published.is_some());
    assert!(meta.entries > 10_000, "{} entries", meta.entries);
}
