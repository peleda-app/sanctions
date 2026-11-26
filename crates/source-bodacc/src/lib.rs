//! Collective proceedings of French companies, from the BODACC open data published by DILA.
//!
//! The publication is an export of the `annonces-commerciales` dataset limited to the
//! `collective` family and to a window of recent notices. It is read in one streaming pass: each
//! notice is folded into a map keyed by SIREN, and once the whole export has been read the
//! companies whose latest judgment leaves them in proceedings become entries, in SIREN order.
//! Natural persons are never collected. Memory stays bounded by one notice plus the per-company
//! map, which [`MAX_COMPANIES`] caps.

mod date;
mod guard;
mod parse;
mod rules;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most companies one publication may name; also the most entries it may give.
pub const MAX_COMPANIES: usize = 500_000;

/// Months of notices the export asks for by default.
pub const WINDOW_MONTHS: u32 = 18;

/// Days a company closed for insufficient assets stays listed after the closing judgment,
/// counted back from the publication date.
pub const CLOSED_KEEP_DAYS: i64 = 183;

const EXPORT: &str = "https://bodacc-datadila.opendatasoft.com/api/explore/v2.1/catalog/datasets/annonces-commerciales/exports/json";
const FIELDS: &str = "id,dateparution,typeavis,listepersonnes,jugement,parutionavisprecedent";

/// BODACC collective proceedings, `fr-bodacc`, as `insolvency` entries of legal entities.
pub struct BodaccSource {
    info: SourceInfo,
    months: u32,
}

impl BodaccSource {
    /// Collective proceedings notices of the last [`WINDOW_MONTHS`] months.
    pub fn new() -> Self {
        BodaccSource::with_window(WINDOW_MONTHS)
    }

    /// Collective proceedings notices of the last `months` months (at least one).
    pub fn with_window(months: u32) -> Self {
        let months = months.max(1);
        BodaccSource {
            info: SourceInfo {
                list: ListId::new("fr-bodacc").expect("valid list id"),
                category: Category::Insolvency,
                publisher: "DILA, Bulletin officiel des annonces civiles et commerciales (BODACC)"
                    .into(),
                title: "Collective proceedings (procédures collectives)".into(),
                url: export_url(&format!("now(months=-{months})")),
                license: "Licence Ouverte 2.0".into(),
            },
            months,
        }
    }
}

impl Default for BodaccSource {
    fn default() -> Self {
        BodaccSource::new()
    }
}

fn export_url(since: &str) -> String {
    let filter = format!("familleavis='collective' and dateparution>={since}");
    format!(
        "{EXPORT}?select={}&where={}&order_by={}",
        encode(FIELDS),
        encode(&filter),
        encode("dateparution,id")
    )
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Source for BodaccSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    /// The export of notices published from the same day [`WINDOW_MONTHS`] (or the configured
    /// window) months before `today`; [`SourceInfo::url`], whose window is relative to the
    /// server's clock, if `today` is not a valid `YYYY-MM-DD` date.
    fn urls(&self, today: &str) -> Vec<String> {
        match date::months_before(today, self.months) {
            Some(start) => vec![export_url(&format!("date'{start}'"))],
            None => vec![self.info.url.clone()],
        }
    }

    fn parse(
        &self,
        input: &mut dyn BufRead,
        sink: &mut Sink<'_>,
    ) -> Result<Publication, SourceError> {
        parse::parse(&self.info.list, input, sink).map(|(publication, _)| publication)
    }
}

#[cfg(test)]
mod tests;
