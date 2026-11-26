use std::collections::HashSet;

use sanctions_source::{Source, collect};

pub fn source(source: &dyn Source, data: &[u8]) {
    let Ok((publication, entries)) = collect(source, &mut &data[..]) else {
        return;
    };
    assert_eq!(publication.entries, entries.len() as u64);
    let list = &source.info().list;
    let mut ids = HashSet::new();
    for entry in &entries {
        assert_eq!(entry.id.list(), list);
        assert!(ids.insert(entry.id.clone()), "duplicate id {}", entry.id);
        assert!(!entry.names.is_empty() || !entry.identifiers.is_empty());
        let mut tidy = entry.clone();
        tidy.tidy();
        assert_eq!(&tidy, entry, "entry {} is not tidy", entry.id);
    }
    let (again, entries_again) = collect(source, &mut &data[..]).expect("second parse succeeds");
    assert_eq!(again, publication);
    assert_eq!(entries_again, entries);
}
