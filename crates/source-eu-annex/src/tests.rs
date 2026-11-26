use sanctions_core::{Category, EntityKind, Entry, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::{AnnexIvSource, MIN_ENTRIES};

const FIXTURE: &[u8] = include_bytes!("../fixtures/consolidated.html");

fn source() -> AnnexIvSource {
    AnnexIvSource::new().with_minimum(1)
}

fn names(e: &Entry) -> Vec<(&str, NameKind)> {
    e.names.iter().map(|n| (n.text(), n.kind())).collect()
}

fn identifiers(e: &Entry) -> Vec<String> {
    e.identifiers.iter().map(Identifier::to_string).collect()
}

fn countries(e: &Entry) -> Vec<&str> {
    e.countries.iter().map(|c| c.as_str()).collect()
}

#[test]
fn conforms() {
    conformance(&source(), FIXTURE);
}

#[test]
fn reads_rows() {
    let (meta, entries) = collect(&source(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-01"));
    assert_eq!(meta.entries, 6);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 2);
    let ids: Vec<_> = entries.iter().map(|e| e.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "eu-833-annex-iv:1",
            "eu-833-annex-iv:2",
            "eu-833-annex-iv:3",
            "eu-833-annex-iv:4",
            "eu-833-annex-iv:6",
            "eu-833-annex-iv:7",
        ]
    );
    for e in &entries {
        assert_eq!(e.category, Category::ExportControl);
        assert_eq!(e.kind, EntityKind::Unknown);
        assert_eq!(e.programs, ["Regulation (EU) No 833/2014, Annex IV"]);
        assert_eq!(
            e.link.as_deref(),
            Some("https://eur-lex.europa.eu/eli/reg/2014/833/eng#anx_IV")
        );
    }

    let first = &entries[0];
    assert_eq!(
        names(first),
        [
            ("JSC Example Instruments", NameKind::Primary),
            ("Акционерное Общество «Пример Приборы»", NameKind::Alias),
            ("АО «Пример Приборы»", NameKind::Alias),
            ("Example Instruments Concern", NameKind::Alias),
            ("Kontsern Primer", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(first),
        [
            "email:info@instruments.example.com",
            "domain:instruments.example.com",
            "registration:ru-inn:7700000001",
            "registration:ru-ogrn:1027700000001",
        ]
    );
    assert_eq!(countries(first), ["RU"]);
    assert_eq!(first.since.as_deref(), Some("2014-09-12"));

    let optics = &entries[1];
    assert_eq!(
        names(optics),
        [
            ("Example Optics Limited", NameKind::Primary),
            ("示例光学有限公司", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(optics),
        [
            "email:sales@optics.example.org",
            "registration:hk-reg:1234567",
        ]
    );
    assert_eq!(countries(optics), ["HK"]);
    assert_eq!(optics.since.as_deref(), Some("2026-04-24"));

    let trade = &entries[2];
    assert_eq!(
        names(trade),
        [
            ("Example Ticaret Ltd. Şti.", NameKind::Primary),
            ("Example Trade Company", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(trade),
        ["domain:trade.example.org", "registration:tr-tax:1234567890"]
    );
    assert_eq!(countries(trade), ["TR"]);
    assert_eq!(trade.since.as_deref(), Some("2023-02-01"));

    let person = &entries[3];
    assert_eq!(
        names(person),
        [
            ("Jane EXAMPLE", NameKind::Primary),
            ("Яна Пример", NameKind::Alias)
        ]
    );
    assert!(person.identifiers.is_empty());
    assert_eq!(countries(person), ["RU"]);
    assert_eq!(person.since.as_deref(), Some("2024-10-08"));

    let partners = &entries[4];
    assert_eq!(
        names(partners),
        [
            ("Example & Partners FZE", NameKind::Primary),
            ("Example Partners", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(partners),
        [
            "email:office@partners.example.com",
            "domain:partners.example.com",
            "registration:ae-tax:100000000000003",
        ]
    );
    assert_eq!(countries(partners), ["AE"]);
    assert_eq!(partners.since.as_deref(), Some("2025-12-16"));

    let machinery = &entries[5];
    assert_eq!(
        identifiers(machinery),
        ["registration:cn-reg:440300000000001"]
    );
    assert!(machinery.countries.is_empty());
}

#[test]
fn too_few_rows_is_malformed() {
    match collect(&AnnexIvSource::new(), &mut &FIXTURE[..]) {
        Err(SourceError::Malformed(m)) => {
            assert!(m.contains(&format!("fewer than {MIN_ENTRIES}")), "{m}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn rejects_other_pages() {
    let text = String::from_utf8(FIXTURE.to_vec()).unwrap();
    let without_annex = text.replace(">ANNEX IV<", ">ANNEX IVa<");
    let twice = text.replace(">ANNEX III<", ">ANNEX IV<");
    let no_rows = text.replace("<tr>", "<tx>").replace("</tr>", "</tx>");
    let header_only = format!(
        "{}</tbody></table></div></div></body></html>",
        &text[..text
            .find("<td valign=\"top\"><p class=\"tbl-norm\">1.</p>")
            .unwrap()]
    );
    for input in [
        without_annex.as_str(),
        twice.as_str(),
        no_rows.as_str(),
        header_only.as_str(),
        "<html><body><p class=\"title-annex-1\">ANNEX IV</p></body></html>",
        "{\"results\":[]}",
    ] {
        match collect(&source(), &mut input.as_bytes()) {
            Err(SourceError::Malformed(m)) => assert!(!m.contains("Example"), "{m}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn invalid_utf8_in_a_row_is_malformed() {
    let mut input = FIXTURE.to_vec();
    let at = input.windows(7).position(|w| w == b"Jane EX").unwrap();
    input[at] = 0xff;
    assert!(matches!(
        collect(&source(), &mut &input[..]),
        Err(SourceError::Malformed(_))
    ));
}

#[test]
fn sink_error_stops_the_parse() {
    let mut seen = 0;
    let stop = SourceError::Stopped("full".into());
    let result = source().parse(&mut &FIXTURE[..], &mut |_| {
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
        collect(&source(), &mut input),
        Err(SourceError::Read(_))
    ));
}

#[test]
fn info() {
    let info = AnnexIvSource::new().info().clone();
    assert_eq!(info.list.as_str(), "eu-833-annex-iv");
    assert_eq!(info.category, Category::ExportControl);
    assert_eq!(info.url, "https://eur-lex.europa.eu/eli/reg/2014/833/eng");
    assert!(info.license.contains("CC BY 4.0"));
}

#[test]
#[ignore = "downloads the live consolidated text of Regulation 833/2014 from EUR-Lex"]
fn live() {
    let source = AnnexIvSource::new();
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "600", &source.info().url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut identifiers = std::collections::BTreeMap::new();
    let mut by_country = std::collections::BTreeMap::new();
    let (mut with_country, mut with_since, mut names) = (0u64, 0u64, 0u64);
    let meta = source
        .parse(&mut input, &mut |e| {
            names += e.names.len() as u64;
            with_country += u64::from(!e.countries.is_empty());
            with_since += u64::from(e.since.is_some());
            for c in &e.countries {
                *by_country.entry(c.to_string()).or_insert(0u64) += 1;
            }
            for id in &e.identifiers {
                *identifiers.entry(id.kind().as_str()).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!(
        "{}: {meta:?}\nnames {names} with countries {with_country} with since {with_since}\n\
         identifiers {identifiers:?}\nby country {by_country:?}",
        source.info().list
    );
    assert!(meta.published.is_some());
    assert!(meta.entries >= MIN_ENTRIES);
}
