//! Finds labelled identifiers in the free-text comments and address notes of the UN list.
//!
//! The list has no identifier fields; a few comments name an email address, a `SWIFT` or
//! `SWIFT/BIC` code or an `IMO` number in running text. Only tokens with `@`, and codes within a
//! few words after their label, are taken.

use sanctions_core::IdentifierKind;

const LOOKAHEAD: usize = 3;
const TRIM: &[char] = &['(', ')', '[', ']', '<', '>', '"', '\'', '.', ',', ';', ':'];

pub(crate) fn identifiers(text: &str) -> Vec<(IdentifierKind, String)> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let bare = token.trim_matches(TRIM);
        if bare.contains('@') {
            out.push((IdentifierKind::Email, bare.to_string()));
            continue;
        }
        let (kind, shape): (IdentifierKind, fn(&str) -> bool) =
            if ["SWIFT", "SWIFT/BIC", "BIC"].contains(&bare.to_ascii_uppercase().as_str()) {
                (IdentifierKind::Bic, |s| {
                    matches!(s.len(), 8 | 11)
                        && s.bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                })
            } else if bare.eq_ignore_ascii_case("IMO") {
                (IdentifierKind::Imo, |s| {
                    s.len() == 7 && s.bytes().all(|b| b.is_ascii_digit())
                })
            } else {
                continue;
            };
        if let Some(value) = tokens[i + 1..]
            .iter()
            .take(LOOKAHEAD)
            .map(|t| t.trim_matches(TRIM))
            .find(|t| shape(t))
        {
            out.push((kind, value.to_string()));
        }
    }
    out
}
