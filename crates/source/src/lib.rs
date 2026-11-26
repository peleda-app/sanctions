//! The source contract: one published list, read as a stream of entries.
//!
//! A source knows one publisher's format. It does no I/O of its own: the caller fetches the
//! publication and hands over a reader, so the same source parses a live download, a cached file
//! or a fixture. Parsing is synchronous and CPU bound; async callers run it on a blocking thread.
//!
//! Besides the trait, its types and its error, the contract carries one helper, [`collect`], which
//! only drives [`Source::parse`] into a `Vec`; it adds no behaviour a source could differ on.

use std::io::BufRead;

use sanctions_core::{Category, Entry, ListId};

#[cfg(feature = "testing")]
pub mod testing;

/// What a source reads and under which terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    /// The id every entry of this source carries.
    pub list: ListId,
    /// The category of the source's entries. A source whose publication mixes categories
    /// reports the most severe one here and sets each entry's own.
    pub category: Category,
    /// Who publishes the list, such as `US Treasury, OFAC`.
    pub publisher: String,
    /// The list's title as the publisher names it.
    pub title: String,
    /// Where the current publication is downloaded from.
    pub url: String,
    /// The licence or reuse terms, short, such as `Open Government Licence v3.0`.
    pub license: String,
}

/// What a finished parse saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Publication {
    /// The publication date the publisher states, `YYYY-MM-DD`, if the format carries one.
    pub published: Option<String>,
    /// Entries handed to the sink.
    pub entries: u64,
    /// Records skipped because they had no usable name and no usable identifier, or an id the
    /// format could not give.
    pub skipped_records: u64,
    /// Identifiers dropped because they failed normalization; the rest of their entry is kept.
    pub skipped_identifiers: u64,
}

/// Why a parse stopped.
///
/// Messages carry a reason and a position, never record content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The input is not a publication of this format, is not in its character encoding, or is
    /// cut short.
    #[error("malformed publication: {0}")]
    Malformed(String),
    /// Reading the input failed.
    #[error("read failed: {0}")]
    Read(String),
    /// The publication has more entries than the source's limit.
    #[error("more than {0} entries")]
    TooManyEntries(u64),
    /// The sink refused an entry; the parse stopped there.
    #[error("stopped by the sink: {0}")]
    Stopped(String),
}

/// Receives entries one at a time. Returning an error stops the parse, and the source returns
/// that same error.
pub type Sink<'a> = dyn FnMut(Entry) -> Result<(), SourceError> + 'a;

/// One publisher's list format.
///
/// Guarantees, checked by [`testing::conformance`]:
/// - every entry carries [`SourceInfo::list`] and an id unique within the publication;
/// - every entry is [tidy](Entry::tidy) and has at least one name or identifier;
/// - the same input gives the same entries in the same order;
/// - malformed or truncated input returns [`SourceError::Malformed`] and never panics; entries
///   already handed to the sink stay with the caller, who discards them;
/// - memory stays bounded by one record and the source's own limits, whatever the input size.
pub trait Source: Send + Sync {
    /// What this source reads.
    fn info(&self) -> &SourceInfo;

    /// Where to download the publication on `today` (`YYYY-MM-DD`), best first; the caller tries
    /// each until one answers. For publishers whose file name carries a date or whose export
    /// takes a date window. Defaults to [`SourceInfo::url`].
    fn urls(&self, today: &str) -> Vec<String> {
        let _ = today;
        vec![self.info().url.clone()]
    }

    /// Request headers, as name and value pairs, that the caller sends with every download from
    /// [`Source::urls`]. For publishers whose download answers only with a header they publish
    /// themselves for anonymous access, such as a public API key; never a secret of the
    /// deployment. Names are HTTP header tokens and values are visible ASCII. Defaults to none.
    fn headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Reads one whole publication from `input`, handing each entry to `sink` as soon as it is
    /// complete.
    fn parse(
        &self,
        input: &mut dyn BufRead,
        sink: &mut Sink<'_>,
    ) -> Result<Publication, SourceError>;
}

/// Parses a whole publication into memory. For tests and small lists; large lists go through a
/// sink that writes them out.
pub fn collect(
    source: &dyn Source,
    input: &mut dyn BufRead,
) -> Result<(Publication, Vec<Entry>), SourceError> {
    let mut entries = Vec::new();
    let publication = source.parse(input, &mut |e| {
        entries.push(e);
        Ok(())
    })?;
    Ok((publication, entries))
}
