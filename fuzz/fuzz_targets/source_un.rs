#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_un::UnSource;

static SOURCE: LazyLock<UnSource> = LazyLock::new(|| UnSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
