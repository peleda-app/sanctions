//! The World Bank listing of debarred and cross-debarred firms and individuals, in the JSON form
//! its procurement page loads.
//!
//! The document is read in one streaming pass: each record of its `ZPROCSUPP` array becomes an
//! entry as soon as it is read. Records whose period of ineligibility ended before the day the
//! record was last refreshed are left out. Memory stays bounded by one record plus the set of ids
//! already given out, which [`MAX_ENTRIES`] caps.

mod extra;
mod guard;
mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 50_000;

/// Most names, identifiers or programmes one record may contribute; extra ones are dropped.
pub const MAX_PER_ENTRY: usize = 64;

const URL: &str = "https://apigwext.worldbank.org/dvsvc/v1.0/json/APPLICATION/ADOBE_EXPRNCE_MGR/FIRM/SANCTIONED_FIRM";

const API_KEY: &str = "z9duUaFUiEUYSHs97CU38fcZO7ipOPvm";

/// World Bank debarred and cross-debarred firms and individuals, `wb-debarred`, as `debarment`
/// entries.
pub struct WbSource {
    info: SourceInfo,
}

impl WbSource {
    /// The listing at the World Bank API gateway endpoint its procurement page reads.
    pub fn new() -> Self {
        WbSource {
            info: SourceInfo {
                list: ListId::new("wb-debarred").expect("valid list id"),
                category: Category::Debarment,
                publisher: "World Bank Group".into(),
                title: "Debarred and cross-debarred firms and individuals".into(),
                url: URL.into(),
                license: "World Bank Group Terms and Conditions (no dataset licence stated; \
                          non-commercial use with attribution)"
                    .into(),
            },
        }
    }
}

impl Default for WbSource {
    fn default() -> Self {
        WbSource::new()
    }
}

impl Source for WbSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    /// The `apikey` header the World Bank publishes in its procurement page for anonymous
    /// access; without it the gateway answers 401.
    fn headers(&self) -> Vec<(String, String)> {
        vec![("apikey".into(), API_KEY.into())]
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
