#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_ca::CaSource;

static SOURCE: LazyLock<CaSource> = LazyLock::new(|| CaSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
