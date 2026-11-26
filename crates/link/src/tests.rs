use sanctions_core::{Category, EntityKind, Entry, EntryId, Identifier, Name, NameKind};

use crate::{Gleif, Labels, LinkError, Wikidata, labels_query, link};

const LEI_BANK: &str = "EXAMPLE0000000000184";
const LEI_OTHER: &str = "EXAMPLE0000000000281";

fn entry(local: &str, kind: EntityKind, name: &str, ids: Vec<Identifier>) -> Entry {
    let mut e = Entry::new(
        EntryId::new("us-ofac-sdn".parse().unwrap(), local).unwrap(),
        Category::Sanction,
        kind,
    );
    e.names.push(Name::new(name, NameKind::Primary).unwrap());
    e.identifiers = ids;
    e.tidy();
    e
}

fn gleif() -> Gleif {
    let csv = format!("LEI,BIC\r\n{LEI_BANK},EXAMPL2AXXX\r\nnot-a-lei,EXAMPL3B\r\n");
    Gleif::parse(&mut csv.as_bytes()).unwrap()
}

fn wikidata() -> Wikidata {
    let csv = format!(
        "i,lei,crn,siren,bic,w\n\
http://www.wikidata.org/entity/Q1,{LEI_BANK},,,,https://www.example-bank.example/\n\
http://www.wikidata.org/entity/Q1,{LEI_BANK},,,,https://vk.com/examplebank\n\
http://www.wikidata.org/entity/Q2,,123456,,,http://example-trading.example\n\
http://www.wikidata.org/entity/Q3,,,,EXAMPL9Z,\"https://unrelated.example/a,b\"\n\
http://www.wikidata.org/entity/Q4,{LEI_OTHER},,,,https://other.example\n"
    );
    Wikidata::parse(&mut csv.as_bytes()).unwrap()
}

fn labels() -> Labels {
    let mut l = Labels::default();
    let csv = "i,l\n\
http://www.wikidata.org/entity/Q1,Example Bank\n\
http://www.wikidata.org/entity/Q2,Example Trading\n\
http://www.wikidata.org/entity/Q3,Unrelated Power Utility\n";
    l.parse(&mut csv.as_bytes()).unwrap();
    l
}

fn linked(e: &Entry) -> Vec<(String, &str)> {
    e.linked
        .iter()
        .map(|l| (l.identifier.to_string(), l.via.as_str()))
        .collect()
}

#[test]
fn links_through_gleif_then_wikidata_with_name_check() {
    let g = gleif();
    assert_eq!(g.len(), 1);
    let w = wikidata();
    assert_eq!(w.len(), 4);
    let mut entries = vec![
        entry(
            "1",
            EntityKind::Organization,
            "Joint Stock Company Example Bank of Somewhere",
            vec![Identifier::bic("EXAMPL2A123").unwrap()],
        ),
        entry(
            "2",
            EntityKind::Unknown,
            "Example Trading Ltd",
            vec![Identifier::registration("gb-crn", "00123456").unwrap()],
        ),
        entry(
            "3",
            EntityKind::Organization,
            "Example Shipping Company",
            vec![Identifier::bic("EXAMPL9Z").unwrap()],
        ),
        entry(
            "4",
            EntityKind::Person,
            "Jane Example",
            vec![Identifier::lei(LEI_OTHER).unwrap()],
        ),
    ];
    let candidates = w.candidates(&entries, Some(&g));
    assert_eq!(candidates, ["Q1", "Q2", "Q3"]);
    let stats = link(&mut entries, Some(&g), Some((&w, &labels())));
    assert_eq!(
        linked(&entries[0]),
        [
            ("domain:example-bank.example".to_string(), "wikidata:Q1"),
            (format!("lei:{LEI_BANK}"), "gleif"),
        ]
    );
    assert_eq!(
        linked(&entries[1]),
        [("domain:example-trading.example".to_string(), "wikidata:Q2")]
    );
    assert!(entries[2].linked.is_empty());
    assert!(entries[3].linked.is_empty());
    assert_eq!(stats.gleif, 1);
    assert_eq!(stats.wikidata, 2);
    assert_eq!(stats.entries, 2);
    assert_eq!(stats.rejected_by_name, 1);
}

#[test]
fn relinking_replaces_old_links() {
    let mut entries = vec![entry(
        "1",
        EntityKind::Organization,
        "Example Bank",
        vec![Identifier::bic("EXAMPL2A").unwrap()],
    )];
    link(&mut entries, Some(&gleif()), None);
    assert_eq!(entries[0].linked.len(), 1);
    link(&mut entries, None, None);
    assert!(entries[0].linked.is_empty());
}

#[test]
fn queries_and_errors() {
    let q = labels_query(&["Q1".into(), "bad".into(), "Q22".into()]);
    assert!(q.contains("VALUES ?i { wd:Q1 wd:Q22 }"));
    assert!(matches!(
        Wikidata::parse(&mut "i,w\n".as_bytes()),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        Gleif::parse(&mut "LEI,BIC\n\"open".as_bytes()),
        Err(LinkError::Malformed(_))
    ));
    assert!(Gleif::parse(&mut "".as_bytes()).is_err());
}
