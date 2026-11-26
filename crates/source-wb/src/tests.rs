use sanctions_core::{Category, EntityKind, Entry, Identifier, NameKind};
use sanctions_source::{Source, SourceError, collect, testing::conformance};

use crate::WbSource;

const FIXTURE: &[u8] = include_bytes!("../fixtures/sanctioned.json");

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
    conformance(&WbSource::new(), FIXTURE);
}

#[test]
fn reads_records() {
    let (meta, entries) = collect(&WbSource::new(), &mut &FIXTURE[..]).unwrap();
    assert_eq!(meta.published.as_deref(), Some("2026-11-23"));
    assert_eq!(meta.entries, 5);
    assert_eq!(meta.skipped_records, 3);
    assert_eq!(meta.skipped_identifiers, 2);
    let ids: Vec<_> = entries.iter().map(|e| e.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "wb-debarred:100001",
            "wb-debarred:100002",
            "wb-debarred:100003",
            "wb-debarred:100007",
            "wb-debarred:100008",
        ]
    );

    let firm = &entries[0];
    assert_eq!(firm.category, Category::Debarment);
    assert_eq!(firm.kind, EntityKind::Organization);
    assert_eq!(
        names(firm),
        [
            ("EXAMPLE CONSTRUCTION LLC", NameKind::Primary),
            ("EXAMPLE OLD WORKS LLC", NameKind::Alias),
        ]
    );
    assert_eq!(identifiers(firm), ["registration:ua-reg:300000001"]);
    assert_eq!(countries(firm), ["UA"]);
    assert_eq!(firm.since.as_deref(), Some("2015-03-10"));
    assert_eq!(
        firm.programs,
        [
            "Procurement Guidelines, 1.14(a)(ii)-(iii)",
            "World Bank debarment"
        ]
    );
    assert_eq!(firm.link, None);

    let person = &entries[1];
    assert_eq!(person.kind, EntityKind::Person);
    assert_eq!(
        names(person),
        [
            ("JOHN EXAMPLE", NameKind::Primary),
            ("JOHN EXÁMPLE", NameKind::Alias),
        ]
    );
    assert!(person.identifiers.is_empty());
    assert_eq!(countries(person), ["PE"]);
    assert_eq!(
        person.programs,
        ["Consultant Guidelines, 1.22(a)(ii)", "World Bank debarment"]
    );

    let cross = &entries[2];
    assert_eq!(
        names(cross),
        [
            ("EXAMPLE ENGINEERING CO., LTD.", NameKind::Primary),
            ("示例工程有限公司", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(cross),
        ["registration:cn-reg:91000000MA0000000X"]
    );
    assert_eq!(
        cross.programs,
        ["Cross-debarment: Asian Development Bank (ADB)"]
    );
    assert_eq!(cross.since.as_deref(), Some("2024-01-02"));

    let unknown = &entries[3];
    assert_eq!(unknown.kind, EntityKind::Unknown);
    assert_eq!(countries(unknown), ["CD"]);
    assert_eq!(
        identifiers(unknown),
        ["registration:cd-reg:RCCMEX2009B2056"]
    );
    assert_eq!(
        unknown.programs,
        ["Cross-debarment: European Bank for Reconstruction and Development (EBRD)"]
    );

    let affiliate = &entries[4];
    assert_eq!(affiliate.kind, EntityKind::Organization);
    assert_eq!(
        names(affiliate),
        [
            ("EXAMPLE HOLDINGS LIMITED", NameKind::Primary),
            ("Example Group", NameKind::Alias),
        ]
    );
    assert_eq!(
        identifiers(affiliate),
        [
            "registration:gb-crn:SL023412",
            "registration:gb-tax:300000002"
        ]
    );
    assert_eq!(
        affiliate.programs,
        [
            "Controlled Affiliate of a Sanctioned Entity.",
            "World Bank debarment"
        ]
    );

    assert!(
        entries
            .iter()
            .all(|e| e.primary_name().unwrap().text() != "EXAMPLE EXPIRED SUPPLIES")
    );
}

#[test]
fn ended_periods_are_left_out() {
    let input = br#"{"response":{"ZPROCSUPP":[
        {"SUPP_ID":1,"SUPP_NAME":"A","DEBAR_TO_DATE":"2026-11-22","LAST_REFRESH_DATE":"2026-11-23T01:00:00Z"},
        {"SUPP_ID":2,"SUPP_NAME":"B","DEBAR_TO_DATE":"2026-11-23","LAST_REFRESH_DATE":"2026-11-23T01:00:00Z"},
        {"SUPP_ID":"3","SUPP_NAME":"C","DEBAR_TO_DATE":"2020-01-01"}]}}"#;
    let (meta, entries) = collect(&WbSource::new(), &mut &input[..]).unwrap();
    assert_eq!(meta.skipped_records, 0);
    let ids: Vec<_> = entries.iter().map(|e| e.id.local()).collect();
    assert_eq!(ids, ["2", "3"]);
}

#[test]
fn rejects_other_documents() {
    let long = format!(
        r#"{{"response":{{"ZPROCSUPP":[{{"SUPP_ID":1,"SUPP_NAME":"{}"}}]}}}}"#,
        "a".repeat(70_000)
    );
    for input in [
        &b"[]"[..],
        b"{}",
        b"{\"response\":{}}",
        b"{\"response\":[]}",
        b"{\"response\":{\"ZPROCSUPP\":null}}",
        b"{\"response\":{\"ZPROCSUPP\":[],\"ZPROCSUPP\":[]}}",
        b"{\"response\":{\"ZPROCSUPP\":[{\"SUPP_ID\":1,\"SUPP_NAME\":42}]}}",
        b"not json",
        b"{\"response\":{\"ZPROCSUPP\":[{\"SUPP_ID\":1,\"SUPP_NAME\":\"A\"}",
        b"{\"response\":{\"ZPROCSUPP\":[{\"SUPP_ID\":1,\"SUPP_NAME\":\"A\xff\"}]}}",
        b"{\"response\":{\"ZPROCSUPP\":[]}} x",
        long.as_bytes(),
    ] {
        match collect(&WbSource::new(), &mut &input[..]) {
            Err(SourceError::Malformed(_)) => {}
            other => panic!("{:?}: {other:?}", String::from_utf8_lossy(input)),
        }
    }
    assert!(
        collect(
            &WbSource::new(),
            &mut &b"{\"response\":{\"ZPROCSUPP\":[]}}\n"[..]
        )
        .is_ok()
    );
}

#[test]
fn errors_carry_no_content() {
    let input = br#"{"response":{"ZPROCSUPP":[{"SUPP_ID":1,"SUPP_NAME":["Jane Example"]}]}}"#;
    match collect(&WbSource::new(), &mut &input[..]) {
        Err(SourceError::Malformed(m)) => assert!(!m.contains("Jane"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn sink_error_stops_the_parse() {
    let mut seen = 0;
    let stop = SourceError::Stopped("full".into());
    let result = WbSource::new().parse(&mut &FIXTURE[..], &mut |_| {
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
        collect(&WbSource::new(), &mut input),
        Err(SourceError::Read(_))
    ));
}

#[test]
fn info() {
    let source = WbSource::new();
    let info = source.info();
    assert_eq!(info.list.as_str(), "wb-debarred");
    assert_eq!(info.category, Category::Debarment);
    assert!(info.url.starts_with("https://apigwext.worldbank.org/"));
    assert_eq!(source.headers().len(), 1);
    assert_eq!(source.headers()[0].0, "apikey");
}

#[test]
#[ignore = "downloads the live World Bank debarment listing"]
fn live() {
    let source = WbSource::new();
    let mut args = vec!["-sSfL".to_string(), "--max-time".into(), "300".into()];
    for (name, value) in source.headers() {
        args.push("-H".into());
        args.push(format!("{name}: {value}"));
    }
    args.push(source.info().url.clone());
    let mut child = std::process::Command::new("curl")
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("curl runs");
    let mut input = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut programs = std::collections::BTreeMap::new();
    let mut kinds = std::collections::BTreeMap::new();
    let mut schemes = std::collections::BTreeMap::new();
    let (mut aliases, mut with_since) = (0u64, 0u64);
    let meta = source
        .parse(&mut input, &mut |e| {
            let program = e
                .programs
                .iter()
                .find(|p| p.starts_with("Cross") || p.starts_with("World Bank"))
                .cloned()
                .unwrap_or_default();
            *programs.entry(program).or_insert(0u64) += 1;
            *kinds.entry(format!("{:?}", e.kind)).or_insert(0u64) += 1;
            aliases += e
                .names
                .iter()
                .filter(|n| n.kind() == NameKind::Alias)
                .count() as u64;
            with_since += u64::from(e.since.is_some());
            for id in &e.identifiers {
                let text = id.to_string();
                let scheme = text
                    .rsplit_once(':')
                    .map_or(text.clone(), |(s, _)| s.into());
                *schemes.entry(scheme).or_insert(0u64) += 1;
            }
            Ok(())
        })
        .expect("live publication parses");
    assert!(child.wait().unwrap().success());
    eprintln!(
        "wb-debarred: {meta:?}\nprograms {programs:#?}\nkinds {kinds:?} aliases {aliases} \
         with since {with_since}\nidentifiers {schemes:?}"
    );
    assert!(meta.published.is_some());
    assert!(meta.entries > 500, "{} entries", meta.entries);
}
