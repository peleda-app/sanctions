//! Annex IV of Council Regulation (EU) No 833/2014: natural and legal persons, entities and
//! bodies that support Russia's military and industrial complex, read from the consolidated text
//! of the regulation on EUR-Lex.
//!
//! The consolidated text is one HTML page of about 10 MB holding the whole regulation. It is read
//! in one streaming pass: everything before the `ANNEX IV` heading is skipped, each row of the
//! annex table becomes an entry as soon as it ends, and the rest of the page is read only to
//! check that it is complete. Memory stays bounded by one row plus the set of row numbers already
//! seen, which the entry limit caps.

mod country;
mod html;
mod parse;
mod row;

use std::io::BufRead;

use sanctions_core::{Category, ListId};
use sanctions_source::{Publication, Sink, Source, SourceError, SourceInfo};

/// Most entries one publication may hold.
pub const MAX_ENTRIES: u64 = 10_000;

/// Fewest entries a publication must yield before it is accepted. The annex has held more than
/// 900 rows since 2025; far fewer means the page or its markup changed, and publishing the
/// result would silently drop entries.
pub const MIN_ENTRIES: u64 = 100;

/// Where the current consolidated text is served: the ELI of the regulation without a version
/// date, which EUR-Lex resolves to the latest consolidated version.
pub const URL: &str = "https://eur-lex.europa.eu/eli/reg/2014/833/eng";

const LINK: &str = "https://eur-lex.europa.eu/eli/reg/2014/833/eng#anx_IV";
const PROGRAMME: &str = "Regulation (EU) No 833/2014, Annex IV";

/// Annex IV of Regulation (EU) No 833/2014, `eu-833-annex-iv`.
///
/// Every entry is `export_control` and of unknown kind: the annex lists persons and companies
/// in one table without saying which is which. Entry ids are the annex's row numbers, stable as
/// long as the Union keeps its numbering. A page without an `ANNEX IV` heading, without rows, cut
/// short before `</html>` or yielding fewer than the minimum number of entries is
/// [`SourceError::Malformed`].
pub struct AnnexIvSource {
    info: SourceInfo,
    minimum: u64,
}

impl AnnexIvSource {
    /// The annex at [`URL`], requiring at least [`MIN_ENTRIES`] entries.
    pub fn new() -> Self {
        AnnexIvSource {
            info: SourceInfo {
                list: ListId::new("eu-833-annex-iv").expect("valid list id"),
                category: Category::ExportControl,
                publisher: "Council of the European Union, via EUR-Lex (Publications Office)"
                    .into(),
                title: "Council Regulation (EU) No 833/2014, Annex IV".into(),
                url: URL.into(),
                license: "CC BY 4.0 (EUR-Lex consolidated texts, © European Union; reuse under \
                          Commission Decision 2011/833/EU)"
                    .into(),
            },
            minimum: MIN_ENTRIES,
        }
    }

    /// The same source accepting a publication with at least `entries` entries, for fixtures and
    /// partial copies of the page.
    pub fn with_minimum(mut self, entries: u64) -> Self {
        self.minimum = entries;
        self
    }
}

impl Default for AnnexIvSource {
    fn default() -> Self {
        AnnexIvSource::new()
    }
}

impl Source for AnnexIvSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn parse(
        &self,
        input: &mut dyn BufRead,
        sink: &mut Sink<'_>,
    ) -> Result<Publication, SourceError> {
        parse::parse(&self.info.list, self.minimum, input, sink)
    }
}

#[cfg(test)]
mod tests;
