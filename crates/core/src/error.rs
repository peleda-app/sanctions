/// Invalid plain data handed to a `sanctions-core` constructor.
///
/// Values in errors are cut to 80 characters. They may be list data, never message content:
/// callers screening mail drop the value before logging.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// A list id is empty, too long, or not lowercase ASCII letters, digits and inner hyphens.
    #[error("invalid list id {0:?}")]
    InvalidListId(String),
    /// An entry id has no list part, or its local part is empty, too long or has forbidden characters.
    #[error("invalid entry id {0:?}")]
    InvalidEntryId(String),
    /// A name is empty after trimming or longer than the limit.
    #[error("invalid name")]
    InvalidName,
    /// A country code is not two ASCII letters.
    #[error("invalid country code {0:?}")]
    InvalidCountry(String),
    /// An identifier does not have the shape of its kind.
    #[error("invalid {kind} identifier {value:?}")]
    InvalidIdentifier {
        /// The kind that was asked for.
        kind: &'static str,
        /// The rejected input.
        value: String,
    },
    /// A key is not 64 hexadecimal characters.
    #[error("invalid key")]
    InvalidKey,
}

pub(crate) fn cut(value: &str) -> String {
    value.chars().take(80).collect()
}
