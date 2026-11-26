//! The United Nations Security Council Consolidated List in its XML format.
//!
//! The format is read in one streaming pass. Every `INDIVIDUAL` and `ENTITY` holds all of its own
//! data, so each one becomes an entry as soon as its closing tag is read; nothing is kept between
//! entries.

mod comments;
mod parse;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 50_000;

/// The UN Security Council Consolidated List, `un-sc`.
pub struct UnSource {
    info: SourceInfo,
}

impl UnSource {
    /// The consolidated list at its public English XML download URL.
    pub fn new() -> Self {
        UnSource {
            info: SourceInfo {
                list: ListId::new("un-sc").expect("valid list id"),
                category: Category::Sanction,
                publisher: "United Nations Security Council".into(),
                title: "United Nations Security Council Consolidated List".into(),
                url: "https://scsanctions.un.org/resources/xml/en/consolidated.xml".into(),
                license: "United Nations; free reuse with attribution".into(),
            },
        }
    }
}

impl Default for UnSource {
    fn default() -> Self {
        UnSource::new()
    }
}

impl Source for UnSource {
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
