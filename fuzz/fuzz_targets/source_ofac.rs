#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_ofac::OfacSource;

static SOURCES: LazyLock<[OfacSource; 2]> =
    LazyLock::new(|| [OfacSource::sdn(), OfacSource::consolidated()]);

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    common::source(&SOURCES[usize::from(pick & 1)], rest);
});
