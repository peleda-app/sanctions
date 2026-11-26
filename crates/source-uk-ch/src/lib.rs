//! Companies in insolvency proceedings from the UK Companies House Free Company Data Product.
//!
//! The publication is one zip archive holding one CSV file of every live company on the
//! register. The archive is read in one streaming pass: its first entry is inflated as it is
//! read and parsed one CSV record at a time, and only companies whose status names insolvency
//! proceedings become entries. Memory stays bounded by one record plus the set of company
//! numbers already given out, which the entry limit caps.

mod guard;
mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 500_000;

/// Longest accepted CSV record, in bytes as written, quotes included.
pub const MAX_RECORD: usize = 64 * 1024;

const DOWNLOAD: &str = "https://download.companieshouse.gov.uk";

/// Companies House companies in liquidation, administration, receivership or a voluntary
/// arrangement, `uk-ch-insolvency`.
///
/// Every entry is an `insolvency` organization identified by its company number.
pub struct CompaniesHouseSource {
    info: SourceInfo,
}

impl CompaniesHouseSource {
    /// The Free Company Data Product at its official download site.
    pub fn new() -> Self {
        CompaniesHouseSource {
            info: SourceInfo {
                list: ListId::new("uk-ch-insolvency").expect("valid list id"),
                category: Category::Insolvency,
                publisher: "UK Companies House".into(),
                title: "Free Company Data Product: companies in insolvency".into(),
                url: format!("{DOWNLOAD}/en_output.html"),
                license: "Open Government Licence v3.0".into(),
            },
        }
    }
}

impl Default for CompaniesHouseSource {
    fn default() -> Self {
        CompaniesHouseSource::new()
    }
}

/// The archive of the month `today` (`YYYY-MM-DD`) falls in, then that of the month before: the
/// publisher names each snapshot after the first day of its month, puts it up within five
/// working days of the month's start and removes the previous one. An unreadable `today` gives
/// the download page.
fn urls(today: &str, fallback: &str) -> Vec<String> {
    let parsed = today.get(..7).and_then(|ym| {
        let (y, m) = ym.split_once('-')?;
        let (y, m): (u32, u32) = (y.parse().ok()?, m.parse().ok()?);
        ((1000..=9999).contains(&y) && (1..=12).contains(&m)).then_some((y, m))
    });
    let Some((y, m)) = parsed else {
        return vec![fallback.to_string()];
    };
    let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    [(y, m), (py, pm)]
        .iter()
        .map(|(y, m)| format!("{DOWNLOAD}/BasicCompanyDataAsOneFile-{y:04}-{m:02}-01.zip"))
        .collect()
}

impl Source for CompaniesHouseSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn urls(&self, today: &str) -> Vec<String> {
        urls(today, &self.info.url)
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
