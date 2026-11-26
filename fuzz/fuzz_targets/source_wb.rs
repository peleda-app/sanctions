#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_wb::WbSource;

static SOURCE: LazyLock<WbSource> = LazyLock::new(|| WbSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
