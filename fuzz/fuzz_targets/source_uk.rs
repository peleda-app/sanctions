#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_uk::UkSource;

static SOURCE: LazyLock<UkSource> = LazyLock::new(|| UkSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
