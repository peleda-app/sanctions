//! The UK Sanctions List published by the Foreign, Commonwealth and Development Office, in its
//! XML form.
//!
//! The file is read in one streaming pass: each `<Designation>` becomes an entry as soon as its
//! closing tag is read. Memory stays bounded by one designation plus the set of ids already given
//! out, which the entry limit caps.

mod countries;
mod parse;
mod regid;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 100_000;

/// The UK Sanctions List, `uk-fcdo`.
pub struct UkSource {
    info: SourceInfo,
}

impl UkSource {
    /// The UK Sanctions List at its official download URL.
    pub fn new() -> Self {
        UkSource {
            info: SourceInfo {
                list: ListId::new("uk-fcdo").expect("valid list id"),
                category: Category::Sanction,
                publisher: "UK Foreign, Commonwealth and Development Office".into(),
                title: "UK Sanctions List".into(),
                url: "https://sanctionslist.fcdo.gov.uk/docs/UK-Sanctions-List.xml".into(),
                license: "Open Government Licence v3.0".into(),
            },
        }
    }
}

impl Default for UkSource {
    fn default() -> Self {
        UkSource::new()
    }
}

impl Source for UkSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn parse(
        &self,
        input: &mut dyn BufRead,
        sink: &mut Sink<'_>,
    ) -> Result<Publication, SourceError> {
        parse::parse(&self.info.list, input, sink)
    }
}

#[cfg(test)]
mod tests;
