#![no_main]

mod common;

use std::{
    io::{Cursor, Write},
    sync::LazyLock,
};

use libfuzzer_sys::fuzz_target;
use sanctions_source_uk_ch::CompaniesHouseSource;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

static SOURCE: LazyLock<CompaniesHouseSource> = LazyLock::new(CompaniesHouseSource::new);

fn archive(csv: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("BasicCompanyDataAsOneFile-2026-03-01.csv", options)
        .expect("start file");
    zip.write_all(csv).expect("write file");
    zip.finish().expect("finish archive").into_inner()
}

fuzz_target!(|data: &[u8]| {
    if data.starts_with(b"PK") {
        common::source(&*SOURCE, data);
    } else {
        common::source(&*SOURCE, &archive(data));
    }
});
