#![no_main]

mod common;

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use sanctions_source_eu_annex::AnnexIvSource;

static SOURCE: LazyLock<AnnexIvSource> = LazyLock::new(|| AnnexIvSource::new().with_minimum(1));

fuzz_target!(|data: &[u8]| common::source(&*SOURCE, data));
