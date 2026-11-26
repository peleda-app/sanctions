#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_catalog::Catalog;
use sanctions_index::testing::fixture;
use sanctions_snapshot::{Delta, RangeBucket, SecretKey, Snapshot};

static BASE: LazyLock<Snapshot> = LazyLock::new(fixture);
static KEY: LazyLock<SecretKey> = LazyLock::new(|| SecretKey::from_seed([7; 32]));
static SEALED: LazyLock<Vec<u8>> = LazyLock::new(|| BASE.seal(None));
static SIGNED: LazyLock<Vec<u8>> = LazyLock::new(|| BASE.seal(Some(&KEY)));
static SMALLER: LazyLock<Delta> = LazyLock::new(|| {
    let mut smaller = BASE.clone();
    smaller.entries.pop();
    smaller.lists[0].entries -= 1;
    BASE.delta_to(&smaller)
});
static DELTA: LazyLock<Vec<u8>> = LazyLock::new(|| SMALLER.seal(None));
static SIGNED_DELTA: LazyLock<Vec<u8>> = LazyLock::new(|| SMALLER.seal(Some(&KEY)));

fn splice(base: &[u8], data: &[u8]) -> Vec<u8> {
    let Some((head, patch)) = data.split_at_checked(3) else {
        return base.to_vec();
    };
    let at = usize::from(u16::from_le_bytes([head[0], head[1]])) % (base.len() + 1);
    let cut = usize::from(head[2]).min(base.len() - at);
    [&base[..at], patch, &base[at + cut..]].concat()
}

fn open(data: &[u8]) {
    if let Ok(signed) = Snapshot::open(data, Some(&KEY.public())) {
        assert_eq!(signed, *BASE);
    }
    if let Ok(snapshot) = Snapshot::open(data, None) {
        let reopened = Snapshot::open(&snapshot.seal(None), None).expect("sealed snapshot opens");
        assert_eq!(reopened, snapshot);
        let mut streamed = Vec::new();
        if Snapshot::open_each(data, None, &mut |e| streamed.push(e)).is_ok() {
            assert_eq!(streamed, snapshot.entries);
        }
        let _ = snapshot.range();
        let _ = BASE.delta_to(&snapshot);
        let _ = Catalog::new(snapshot);
    } else {
        let _ = Snapshot::open_each(data, None, &mut |_| {});
    }
    if let Ok(signed) = Delta::open(data, Some(&KEY.public())) {
        assert_eq!(signed, *SMALLER);
    }
    if let Ok(delta) = Delta::open(data, None) {
        let _ = BASE.apply(&delta);
    }
    let _ = serde_json::from_slice::<RangeBucket>(data);
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    match pick % 5 {
        0 => open(rest),
        1 => open(&splice(&SEALED, rest)),
        2 => open(&splice(&DELTA, rest)),
        3 => open(&splice(&SIGNED, rest)),
        _ => open(&splice(&SIGNED_DELTA, rest)),
    }
});
