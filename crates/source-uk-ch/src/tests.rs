use std::io::{Cursor, Write};

use sanctions_core::{Category, EntityKind, Entry, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::{CompaniesHouseSource, MAX_RECORD};

const NAME: &str = "BasicCompanyDataAsOneFile-2026-03-01.csv";
const CSV: &[u8] = include_bytes!("../fixtures/BasicCompanyDataAsOneFile-2026-03-01.csv");

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn fixture() -> Vec<u8> {
    archive(&[(NAME, CSV)])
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

fn malformed(input: &[u8]) -> String {
    match collect(&CompaniesHouseSource::new(), &mut &input[..]) {
        Err(SourceError::Malformed(reason)) => reason,
        other => panic!("expected malformed, got {other:?}"),
    }
}

#[test]
fn conforms() {
    conformance(&CompaniesHouseSource::new(), &fixture());
}

#[test]
fn reads_records() {
    let (meta, entries) = collect(&CompaniesHouseSource::new(), &mut &fixture()[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-03-01"));
    assert_eq!(meta.entries, 6);
    assert_eq!(meta.skipped_records, 2);
    assert_eq!(meta.skipped_identifiers, 0);
    for e in &entries {
        assert_eq!(e.category, Category::Insolvency);
        assert_eq!(e.kind, EntityKind::Organization);
        assert_eq!(e.since, None);
        assert!(e.linked.is_empty());
    }

    let ids: Vec<&str> = entries.iter().map(|e| e.id.local()).collect();
    assert_eq!(
        ids,
        [
            "00012345", "SC123456", "NI012345", "FC012345", "00001234", "OC300001"
        ]
    );

    let first = &entries[0];
    assert_eq!(first.id.to_string(), "uk-ch-insolvency:00012345");
    assert_eq!(
        names(first),
        [
            ("EXAMPLE TRADING LIMITED", NameKind::Primary),
            ("EXAMPLE TRADERS LIMITED", NameKind::Alias),
            ("EXAMPLE TRADING (2010) LIMITED", NameKind::Alias),
        ]
    );
    assert_eq!(identifiers(first), ["registration:gb-crn:00012345"]);
    assert_eq!(countries(first), ["GB"]);
    assert_eq!(first.programs, ["Liquidation"]);
    assert_eq!(
        first.link.as_deref(),
        Some("https://find-and-update.company-information.service.gov.uk/company/00012345")
    );

    assert_eq!(entries[1].programs, ["In Administration"]);
    assert_eq!(identifiers(&entries[1]), ["registration:gb-crn:SC123456"]);
    assert_eq!(
        entries[2].programs,
        ["Live but Receiver Manager on at least one charge"]
    );
    assert_eq!(countries(&entries[2]), ["GB"]);

    let overseas = &entries[3];
    assert_eq!(countries(overseas), ["US"]);
    assert_eq!(
        overseas.programs,
        ["VOLUNTARY ARRANGEMENT / RECEIVER MANAGER"]
    );

    let padded = &entries[4];
    assert_eq!(
        names(padded),
        [("EXAMPLE, \"WIDGETS\" LIMITED", NameKind::Primary)]
    );
    assert_eq!(identifiers(padded), ["registration:gb-crn:00001234"]);
    assert_eq!(countries(padded), ["GB"]);
    assert_eq!(padded.programs, ["RECEIVERSHIP"]);

    let nameless = &entries[5];
    assert!(nameless.names.is_empty());
    assert_eq!(identifiers(nameless), ["registration:gb-crn:OC300001"]);
    assert_eq!(countries(nameless), ["GB"]);
    assert_eq!(
        nameless.programs,
        ["In Administration/Administrative Receiver"]
    );
}

#[test]
fn ignores_later_entries_and_undated_names() {
    let input = archive(&[("companies.csv", CSV), ("readme.txt", b"not data")]);
    let (meta, entries) = collect(&CompaniesHouseSource::new(), &mut &input[..]).unwrap();
    assert_eq!(meta.published, None);
    assert_eq!(entries.len(), 6);
}

#[test]
fn rejects_other_archives() {
    assert!(malformed(&archive(&[("data.txt", CSV)])).contains("not a CSV"));
    assert!(malformed(&archive(&[])).contains("no file"));
    assert!(malformed(&archive(&[(NAME, b"a,b,c\n1,2,3\n")])).contains("header"));
    assert!(malformed(&archive(&[(NAME, b"")])).contains("header"));
    assert!(!malformed(CSV).is_empty());
}

#[test]
fn rejects_invalid_utf8() {
    let mut csv = CSV.to_vec();
    let at = csv.windows(7).position(|w| w == b"EXAMPLE").unwrap();
    csv[at] = 0xff;
    assert!(malformed(&archive(&[(NAME, &csv)])).contains("not UTF-8"));
}

#[test]
fn rejects_overlong_records() {
    let header = CSV.split(|&b| b == b'\n').next().unwrap();
    let mut csv = header.to_vec();
    csv.extend_from_slice(b"\n\"");
    csv.resize(csv.len() + MAX_RECORD + 1, b'A');
    csv.extend_from_slice(b"\"\n");
    assert!(malformed(&archive(&[(NAME, &csv)])).contains("64 KiB"));
}

#[test]
fn rejects_corrupt_data() {
    let mut input = fixture();
    let start = 30 + NAME.len() + 20;
    for b in &mut input[start..start + 40] {
        *b ^= 0x5a;
    }
    malformed(&input);
}

#[test]
fn read_errors() {
    struct Failing(Vec<u8>);
    impl std::io::Read for Failing {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Err(std::io::Error::other("boom"));
            }
            let n = buf.len().min(self.0.len()).min(64);
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0.drain(..n);
            Ok(n)
        }
    }
    let input = fixture();
    for keep in [0, 40, input.len() / 2, input.len() - 4] {
        let mut reader = std::io::BufReader::new(Failing(input[..keep].to_vec()));
        assert!(
            matches!(
                collect(&CompaniesHouseSource::new(), &mut reader),
                Err(SourceError::Read(_))
            ),
            "failure after {keep} bytes"
        );
    }
}

#[test]
fn urls() {
    let source = CompaniesHouseSource::new();
    let base = "https://download.companieshouse.gov.uk/BasicCompanyDataAsOneFile-";
    assert_eq!(
        source.urls("2026-11-23"),
        [
            format!("{base}2026-11-01.zip"),
            format!("{base}2026-10-01.zip")
        ]
    );
    assert_eq!(
        source.urls("2027-01-03"),
        [
            format!("{base}2027-01-01.zip"),
            format!("{base}2026-12-01.zip")
        ]
    );
    assert_eq!(source.urls("soon"), [source.info().url.clone()]);
    assert_eq!(source.urls("2026-13-01"), [source.info().url.clone()]);
}

#[test]
fn info() {
    let info = CompaniesHouseSource::new().info().clone();
    assert_eq!(info.list.as_str(), "uk-ch-insolvency");
    assert_eq!(info.category, Category::Insolvency);
    assert_eq!(info.license, "Open Government Licence v3.0");
}

#[test]
#[ignore = "downloads the live Free Company Data Product (about 500 MB)"]
fn live() {
    let source = CompaniesHouseSource::new();
    let today = std::process::Command::new("date")
        .args(["-u", "+%F"])
        .output()
        .expect("date runs");
    let today = String::from_utf8(today.stdout).unwrap();
    let url = source
        .urls(today.trim())
        .into_iter()
        .find(|url| {
            std::process::Command::new("curl")
                .args(["-sSfIL", "--max-time", "60", url])
                .output()
                .is_ok_and(|o| o.status.success())
        })
        .expect("a current publication");
    let mut child = std::process::Command::new("curl")
        .args(["-sSfL", "--max-time", "3600", &url])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut by_status = std::collections::BTreeMap::new();
    let mut countries = std::collections::BTreeMap::new();
    let mut aliases = 0u64;
    let meta = source
        .parse(&mut input, &mut |e| {
            *by_status.entry(e.programs[0].clone()).or_insert(0u64) += 1;
            for c in &e.countries {
                *countries.entry(c.to_string()).or_insert(0u64) += 1;
            }
            aliases += e
                .names
                .iter()
                .filter(|n| n.kind() == NameKind::Alias)
                .count() as u64;
            Ok(())
        })
        .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!(
        "{}: {meta:?}\nby status {by_status:#?}\ncountries {countries:?}\naliases {aliases}",
        source.info().list
    );
    assert!(meta.published.is_some());
    assert!(meta.entries > 50_000, "{} entries", meta.entries);
    assert!(by_status.keys().all(|s| !s.starts_with("Active")));
}
