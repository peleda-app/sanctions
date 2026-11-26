//! OFAC's advanced XML: the Specially Designated Nationals list and the consolidated non-SDN
//! lists, as published by the Sanctions List Service.
//!
//! The format is read in one pass. Reference values, locations and identity documents come before
//! the parties in the file, so the small lookup tables they need are filled first. Designation
//! dates come after the parties, so finished entries are held, at most [`MAX_ENTRIES`] of them,
//! and handed to the sink once the whole file has been read; a truncated file hands over none.

mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 200_000;

/// One OFAC list in advanced XML.
pub struct OfacSource {
    info: SourceInfo,
}

impl OfacSource {
    /// The Specially Designated Nationals and Blocked Persons list, `us-ofac-sdn`.
    pub fn sdn() -> Self {
        OfacSource::new(
            "us-ofac-sdn",
            "Specially Designated Nationals and Blocked Persons List",
            "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/SDN_ADVANCED.XML",
        )
    }

    /// The consolidated non-SDN lists (Sectoral Sanctions Identifications and others),
    /// `us-ofac-cons`.
    pub fn consolidated() -> Self {
        OfacSource::new(
            "us-ofac-cons",
            "Consolidated Sanctions List (non-SDN)",
            "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/CONS_ADVANCED.XML",
        )
    }

    fn new(list: &str, title: &str, url: &str) -> Self {
        OfacSource {
            info: SourceInfo {
                list: ListId::new(list).expect("valid list id"),
                category: Category::Sanction,
                publisher: "US Department of the Treasury, Office of Foreign Assets Control".into(),
                title: title.into(),
                url: url.into(),
                license: "Public domain (work of the US government)".into(),
            },
        }
    }
}

impl Source for OfacSource {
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
