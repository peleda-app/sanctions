//! The US Consolidated Screening List published by the International Trade Administration, in
//! its JSON form.
//!
//! The file is read in one streaming pass: each element of its `results` array becomes an entry
//! as soon as it is read. Records from OFAC lists are left out, since the OFAC source reads them
//! from their own publication. Memory stays bounded by one record plus the set of ids already
//! given out, which the entry limit caps.

mod guard;
mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 100_000;

/// The Consolidated Screening List without its OFAC lists, `us-csl`.
///
/// Entries are `export_control`, except those of the State Department's ITAR debarred list,
/// which are `debarment`.
pub struct CslSource {
    info: SourceInfo,
}

impl CslSource {
    /// The Consolidated Screening List at its official download URL.
    pub fn new() -> Self {
        CslSource {
            info: SourceInfo {
                list: ListId::new("us-csl").expect("valid list id"),
                category: Category::ExportControl,
                publisher: "US Department of Commerce, International Trade Administration".into(),
                title: "Consolidated Screening List".into(),
                url: "https://data.trade.gov/downloadable_consolidated_screening_list/v1/consolidated.json".into(),
                license: "Public domain (work of the US government)".into(),
            },
        }
    }
}

impl Default for CslSource {
    fn default() -> Self {
        CslSource::new()
    }
}

impl Source for CslSource {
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
