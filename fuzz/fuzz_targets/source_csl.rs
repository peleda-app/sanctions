#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_csl::CslSource;

static SOURCE: LazyLock<CslSource> = LazyLock::new(|| CslSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
