use std::{fmt, str::FromStr, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{CoreError, error::cut};

/// Longest accepted list id, in bytes.
pub const MAX_LIST_ID_LEN: usize = 32;

/// The id of one published list, such as `us-ofac-sdn` or `uk-fcdo`.
///
/// Guaranteed to be 1 to [`MAX_LIST_ID_LEN`] bytes of `a-z`, `0-9` and `-`, starting with a letter
/// and not ending with `-`. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ListId(Arc<str>);

impl ListId {
    /// Validates an id.
    pub fn new(id: &str) -> Result<Self, CoreError> {
        let valid = !id.is_empty()
            && id.len() <= MAX_LIST_ID_LEN
            && id.starts_with(|c: char| c.is_ascii_lowercase())
            && !id.ends_with('-')
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if valid {
            Ok(ListId(id.into()))
        } else {
            Err(CoreError::InvalidListId(cut(id)))
        }
    }

    /// The id as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ListId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ListId {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ListId::new(s)
    }
}

impl TryFrom<String> for ListId {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        ListId::new(&value)
    }
}

impl From<ListId> for String {
    fn from(value: ListId) -> Self {
        value.0.to_string()
    }
}

/// What being on a list means. Policy decides actions by category, never by list.
///
/// Ordered from the most to the least severe; `snake_case` in config and output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// Asset freeze or prohibition of dealings.
    Sanction,
    /// Goods, software or technology need a licence or are denied.
    ExportControl,
    /// Excluded from public procurement or development bank projects.
    Debarment,
    /// Insolvency, liquidation or administration of a legal entity.
    Insolvency,
}

impl Category {
    /// Every category, most severe first.
    pub const ALL: [Category; 4] = [
        Category::Sanction,
        Category::ExportControl,
        Category::Debarment,
        Category::Insolvency,
    ];

    /// The `snake_case` name used in config and output.
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Sanction => "sanction",
            Category::ExportControl => "export_control",
            Category::Debarment => "debarment",
            Category::Insolvency => "insolvency",
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_ids() {
        for ok in ["us-ofac-sdn", "uk-fcdo", "eu-833-annex-iv", "a"] {
            assert_eq!(ListId::new(ok).unwrap().as_str(), ok);
        }
        for bad in ["", "US-OFAC", "1list", "list-", "list_id", &"a".repeat(33)] {
            assert!(ListId::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn list_id_validated_on_deserialize() {
        assert!(serde_json::from_str::<ListId>("\"Bad Id\"").is_err());
        let id: ListId = serde_json::from_str("\"un-sc\"").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"un-sc\"");
    }

    #[test]
    fn categories_serialize_snake_case() {
        let json = serde_json::to_string(&Category::ALL).unwrap();
        assert_eq!(
            json,
            r#"["sanction","export_control","debarment","insolvency"]"#
        );
        for c in Category::ALL {
            assert_eq!(serde_json::to_string(&c).unwrap(), format!("\"{c}\""));
        }
    }
}
