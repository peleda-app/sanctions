#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_core::Entry;
use sanctions_index::testing::fixture;
use sanctions_link::{Gleif, Labels, Wikidata, link};

static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| fixture().entries);

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let mut entries = ENTRIES.clone();
    match pick % 3 {
        0 => {
            if let Ok(gleif) = Gleif::parse(&mut &rest[..]) {
                let once = link(&mut entries, Some(&gleif), None);
                let mut again = ENTRIES.clone();
                assert_eq!(link(&mut again, Some(&gleif), None), once);
                assert_eq!(again, entries);
            }
        }
        1 => {
            if let Ok(wikidata) = Wikidata::parse(&mut &rest[..]) {
                let _ = wikidata.candidates(&entries, None);
                link(&mut entries, None, Some((&wikidata, &Labels::default())));
            }
        }
        _ => {
            let mut labels = Labels::default();
            if labels.parse(&mut &rest[..]).is_ok() {
                link(&mut entries, None, Some((&Wikidata::default(), &labels)));
            }
        }
    }
    for entry in &entries {
        let mut tidy = entry.clone();
        tidy.tidy();
        assert_eq!(&tidy, entry);
    }
});
