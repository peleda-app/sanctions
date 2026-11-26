//! The European Commission's consolidated list of persons, groups and entities subject to EU
//! financial sanctions, in the Financial Sanctions Files (FSF) XML format 1.1.
//!
//! The format is read in one streaming pass. Almost all data sits in attributes, and every
//! `sanctionEntity` holds all of its own data, so each one becomes an entry as soon as its closing
//! tag is read; nothing is kept between entries.

mod parse;
mod split;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 100_000;

/// The EU consolidated financial sanctions list, `eu-fsf`.
pub struct EuSource {
    info: SourceInfo,
}

impl EuSource {
    /// The consolidated list at its public FSF download URL.
    pub fn new() -> Self {
        EuSource {
            info: SourceInfo {
                list: ListId::new("eu-fsf").expect("valid list id"),
                category: Category::Sanction,
                publisher: "European Commission".into(),
                title: "Consolidated list of persons, groups and entities subject to EU financial sanctions".into(),
                url: "https://webgate.ec.europa.eu/fsd/fsf/public/files/xmlFullSanctionsList_1_1/content?token=dG9rZW4tMjAxNw".into(),
                license: "Reuse authorised under Commission Decision 2011/833/EU".into(),
            },
        }
    }
}

impl Default for EuSource {
    fn default() -> Self {
        EuSource::new()
    }
}

impl Source for EuSource {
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
