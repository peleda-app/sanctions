use crate::MAX_PER_ENTRY;

/// What one note in a record's additional information says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fact {
    Alias(String),
    Company(String),
    Tax(String),
}

const SKIP: &[&str] = &[
    "national id",
    "physical address",
    "but only",
    "as a successor",
];

const COMPANY: &[&str] = &[
    "registration number",
    "registration no",
    "registration #",
    "reg. no",
    "reg no",
    "reg, no",
    "cnpj",
];

const TAX: &[&str] = &["tax id no", "tax id", "tin no", "tin"];

const ORGANIZATION_ID: &[&str] = &["id no", "id"];

const ALIAS: &[&str] = &[
    "also doing business under",
    "also doing business as",
    "currently doing business as",
    "doing business under",
    "doing business as",
    "formerly operating as",
    "formerly known as",
    "previously known as",
    "currently known as",
    "now known as",
    "also known as",
    "also d/b/a",
    "d/b/a",
    "dba",
    "f/k/a",
    "f.k.a.",
    "f.k.a",
    "fka",
    "a.k.a.",
    "a.k.a",
    "aka",
    "formerly",
    "also",
];

const TITLES: &[&str] = &["mr", "mrs", "ms", "miss", "dr", "m/s", "messrs", "mrss"];

/// The rest of `text` after `prefix`, matched without case and ending at a word boundary.
fn after<'t>(text: &'t str, prefix: &str) -> Option<&'t str> {
    let head = text.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &text[prefix.len()..];
    let boundary = prefix.ends_with(|c: char| !c.is_alphanumeric())
        || !rest.starts_with(|c: char| c.is_alphanumeric());
    boundary.then_some(rest)
}

fn first_after<'t>(text: &'t str, prefixes: &[&str]) -> Option<&'t str> {
    prefixes.iter().find_map(|p| after(text, p))
}

fn trim_label(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || ".:;#,".contains(c))
}

fn trim_note(text: &str) -> &str {
    let text = text.trim_matches(|c: char| c.is_whitespace() || ",;:".contains(c));
    match text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        Some(inner) => inner.trim(),
        None => text,
    }
}

/// Without the leading courtesy titles (`Mr.`, `M/S`, `(Ms.)`) the list puts before names.
pub(crate) fn untitled(text: &str) -> &str {
    let mut text = text.trim();
    for _ in 0..2 {
        let inner = text.strip_prefix('(').unwrap_or(text);
        let Some(rest) = TITLES.iter().find_map(|t| {
            let rest = after(inner, t)?;
            let rest = rest.strip_prefix('.').unwrap_or(rest);
            let rest = if inner.len() < text.len() {
                rest.strip_prefix(')')?
            } else {
                rest
            };
            rest.starts_with(char::is_whitespace).then_some(rest)
        }) else {
            break;
        };
        text = rest.trim_start();
    }
    text
}

fn is_unified_code(text: &str) -> bool {
    text.len() == 18
        && text.starts_with(|c: char| c.is_ascii_digit())
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && text.bytes().filter(u8::is_ascii_digit).count() >= 10
}

fn without_footnotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '*' {
            while chars.peek().is_some_and(|c| *c == ' ') {
                chars.next();
            }
            while chars.peek().is_some_and(char::is_ascii_digit) {
                chars.next();
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits at top-level parentheses: each parenthesized group and each run of text between them
/// is one note. A run that is only an alias prefix takes the rest of the text with it, so `AKA
/// (Ms.) Jane Example` stays one note.
fn notes(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while out.len() < MAX_PER_ENTRY {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || ",;".contains(c));
        if rest.is_empty() {
            break;
        }
        if let Some(inner) = rest.strip_prefix('(') {
            let mut depth = 1usize;
            let end = inner.char_indices().find_map(|(i, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(i)
            });
            match end {
                Some(i) => {
                    out.push(&inner[..i]);
                    rest = &inner[i + 1..];
                }
                None => {
                    out.push(inner);
                    rest = "";
                }
            }
            continue;
        }
        let end = rest.find('(').unwrap_or(rest.len());
        let run = &rest[..end];
        if first_after(run.trim(), ALIAS).is_some_and(|r| trim_label(r).is_empty()) {
            out.push(rest);
            break;
        }
        out.push(run);
        rest = &rest[end..];
    }
    out
}

fn fact(note: &str, organization: bool) -> Option<Fact> {
    let note = trim_note(note);
    if note.is_empty() || first_after(note, SKIP).is_some() {
        return None;
    }
    if let Some(rest) = first_after(note, COMPANY) {
        let mut number = trim_label(rest);
        if let Some(r) = after(number, "uic") {
            number = trim_label(r);
        }
        return (!number.is_empty()).then(|| Fact::Company(number.to_string()));
    }
    if let Some(rest) = first_after(note, TAX) {
        let number = trim_label(rest);
        return (!number.is_empty()).then(|| Fact::Tax(number.to_string()));
    }
    if let Some(rest) = first_after(note, ORGANIZATION_ID) {
        let number = trim_label(rest);
        return (organization && !number.is_empty()).then(|| Fact::Company(number.to_string()));
    }
    if is_unified_code(note) {
        return Some(Fact::Company(note.to_string()));
    }
    let alias = first_after(note, ALIAS).map_or(note, |rest| trim_note(trim_label(rest)));
    let alias = alias.strip_prefix("and ").unwrap_or(alias);
    alias
        .chars()
        .any(char::is_alphabetic)
        .then(|| Fact::Alias(alias.to_string()))
}

/// The aliases and registration numbers in a record's free-text additional information.
/// Footnote markers (`*123`), scope notes and personal identity numbers are dropped; at most
/// [`MAX_PER_ENTRY`] notes are read.
pub(crate) fn facts(text: &str, organization: bool) -> Vec<Fact> {
    let text = without_footnotes(text);
    notes(&text)
        .into_iter()
        .filter_map(|n| fact(n, organization))
        .collect()
}

/// Whether a registration number the list gives is more than a placeholder: at least four
/// digits, not one digit repeated and not a run of counting digits.
pub(crate) fn plausible(number: &str) -> bool {
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return false;
    }
    let repeated = digits.bytes().all(|b| b == digits.as_bytes()[0]);
    let counting =
        "12345678901234567890".starts_with(digits.as_str()) && digits.len() == number.trim().len();
    !repeated && !counting
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alias(s: &str) -> Fact {
        Fact::Alias(s.into())
    }

    #[test]
    fn reads_notes() {
        assert_eq!(
            facts(
                "(f/k/a Example Old Works LLC) (Reg. No. 300000001)   *371",
                true
            ),
            [
                alias("Example Old Works LLC"),
                Fact::Company("300000001".into())
            ]
        );
        assert_eq!(
            facts(", also MR. JOHN EXAMPLE *258", false),
            [alias("MR. JOHN EXAMPLE")]
        );
        assert_eq!(
            facts("*294 AKA EXAMPLE GRAPHY COMPANY", true),
            [alias("EXAMPLE GRAPHY COMPANY")]
        );
        assert_eq!(
            facts("AKA (Ms.) Ir. Jane Example", false),
            [alias("(Ms.) Ir. Jane Example")]
        );
        assert_eq!(
            facts(
                "(示例建设有限公司)(91000000MA0000000X)(ID: 91000000MA0000000X)",
                true
            ),
            [
                alias("示例建设有限公司"),
                Fact::Company("91000000MA0000000X".into()),
                Fact::Company("91000000MA0000000X".into()),
            ]
        );
        assert_eq!(
            facts(
                "(Reg. No: UIC : 200000001) (TIN No. 300000002) (Tax ID: 91X)",
                true
            ),
            [
                Fact::Company("200000001".into()),
                Fact::Tax("300000002".into()),
                Fact::Tax("91X".into()),
            ]
        );
        assert_eq!(
            facts(
                "(NATIONAL ID: 1000000000000) (BUT ONLY FOR ITS OPERATIONS) Physical Address: 1 Example Road, and 45, 576 342",
                true
            ),
            []
        );
        assert_eq!(facts("(ID No. 401-000000-0001F)", false), []);
        assert_eq!(
            facts(
                "(f.k.a [Example Trading Co., Ltd.]) (formerly known as Example (doing business as (dba) Other",
                true
            ),
            [
                alias("Example Trading Co., Ltd."),
                alias("Example (doing business as (dba) Other"),
            ]
        );
        assert_eq!(
            facts("Tinto Example Ltd", true),
            [alias("Tinto Example Ltd")]
        );
    }

    #[test]
    fn strips_titles() {
        assert_eq!(untitled("MR. JOHN EXAMPLE"), "JOHN EXAMPLE");
        assert_eq!(untitled("M/S. EXAMPLE LIMITED"), "EXAMPLE LIMITED");
        assert_eq!(untitled("(Ms.) Ir. Jane Example"), "Ir. Jane Example");
        assert_eq!(untitled("MR. DR. JOHN EXAMPLE"), "JOHN EXAMPLE");
        assert_eq!(untitled("MRS"), "MRS");
        assert_eq!(untitled("MSC EXAMPLE"), "MSC EXAMPLE");
        assert_eq!(untitled("Drexample Ltd"), "Drexample Ltd");
    }

    #[test]
    fn placeholders() {
        assert!(plausible("0102000001"));
        assert!(plausible("RCCM-EX-2009-B-2056"));
        assert!(!plausible("123456"));
        assert!(!plausible("XXXX"));
        assert!(!plausible("C8"));
        assert!(!plausible("0000000"));
        assert!(plausible("1234567X"));
    }
}
