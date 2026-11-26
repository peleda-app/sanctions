//! The Consolidated Canadian Autonomous Sanctions List published by Global Affairs Canada (the
//! Special Economic Measures Act and the Justice for Victims of Corrupt Foreign Officials Act), in
//! its XML form.
//!
//! The file is read in one streaming pass: each `<record>` becomes an entry as soon as its closing
//! tag is read. Memory stays bounded by one record plus the set of ids already given out, which
//! the entry limit caps.

mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 100_000;

/// The Consolidated Canadian Autonomous Sanctions List, `ca-sema`.
pub struct CaSource {
    info: SourceInfo,
}

impl CaSource {
    /// The consolidated list at its official download URL.
    pub fn new() -> Self {
        CaSource {
            info: SourceInfo {
                list: ListId::new("ca-sema").expect("valid list id"),
                category: Category::Sanction,
                publisher: "Global Affairs Canada".into(),
                title: "Consolidated Canadian Autonomous Sanctions List".into(),
                url: "https://www.international.gc.ca/world-monde/assets/office_docs/international_relations-relations_internationales/sanctions/sema-lmes.xml".into(),
                license: "Open Government Licence – Canada".into(),
            },
        }
    }
}

impl Default for CaSource {
    fn default() -> Self {
        CaSource::new()
    }
}

impl Source for CaSource {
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
