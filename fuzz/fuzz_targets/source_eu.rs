#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_eu::EuSource;

static SOURCE: LazyLock<EuSource> = LazyLock::new(|| EuSource::new());

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
