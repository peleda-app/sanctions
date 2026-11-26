use sanctions_core::{
    Category, CountryCode, EntityKind, Entry, EntryId, Identifier, ListId, Name, NameKind,
    Register, registration_in, russian_number,
};
use sanctions_source::Publication;

use crate::{LINK, PROGRAMME, country};

const MAX_PER_ENTRY: usize = 1_000;
const NAME_LABELS: [&str; 9] = [
    "chinese company name",
    "local names",
    "local name",
    "alsiases",
    "aliases",
    "alias",
    "a.k.a.",
    "a.k.a",
    "aka",
];
const TRIM: &[char] = &['(', ')', '<', '>', '"', '\'', ',', ';', ':', '[', ']'];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Address,
    Website,
    Email,
    Registration,
}

const FIELDS: [(&str, Option<Field>); 17] = [
    ("address(es)", Some(Field::Address)),
    ("addresses", Some(Field::Address)),
    ("address", Some(Field::Address)),
    ("place of registration", Some(Field::Address)),
    ("websites", Some(Field::Website)),
    ("website", Some(Field::Website)),
    ("web site", Some(Field::Website)),
    ("e-mails", Some(Field::Email)),
    ("e-mail", Some(Field::Email)),
    ("emails", Some(Field::Email)),
    ("email", Some(Field::Email)),
    ("registration numbers", Some(Field::Registration)),
    ("registration number", Some(Field::Registration)),
    ("registration no", Some(Field::Registration)),
    ("telephone", None),
    ("phone", None),
    ("fax", None),
];

/// Collapses whitespace and removes the consolidation markers EUR-Lex puts in the text
/// (`►M43`, `►C15`, `▼B`, `◄`).
pub(crate) fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '◄' => out.push(' '),
            '►' | '▼' => {
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                while chars.peek().is_some_and(char::is_ascii_uppercase) {
                    chars.next();
                }
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn number(text: &str) -> Option<u32> {
    let digits = text.trim().trim_end_matches('.');
    (!digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

pub(crate) fn entry(
    list: &ListId,
    number: u32,
    cells: &[Vec<String>],
    publication: &mut Publication,
) -> Option<Entry> {
    let id = EntryId::new(list.clone(), &number.to_string()).ok()?;
    let mut entry = Entry::new(id, Category::ExportControl, EntityKind::Unknown);
    if let Some(cell) = cells.get(1) {
        add_names(&mut entry, cell);
    }
    if let Some(cell) = cells.get(2) {
        add_details(&mut entry, cell, publication);
    }
    entry.since = cells
        .get(3)
        .and_then(|cell| cell.iter().find_map(|p| date(p)));
    if entry.names.is_empty() && entry.identifiers.is_empty() {
        return None;
    }
    entry.programs.push(PROGRAMME.into());
    entry.link = Some(LINK.into());
    Some(entry)
}

fn add_names(entry: &mut Entry, cell: &[String]) {
    let mut values: Vec<String> = Vec::new();
    for (i, paragraph) in cell.iter().enumerate() {
        let mut segments = split_labels(paragraph);
        if i > 0
            && let Some((false, text)) = segments.first_mut()
            && let Some((label, rest)) = text.split_once(':')
            && label.len() <= 30
            && label.chars().all(|c| c.is_alphabetic() || c == ' ')
        {
            *text = rest.trim().to_string();
        }
        for (labelled, text) in segments {
            if labelled {
                values.extend(text.split(';').map(str::to_string));
            } else {
                values.push(text);
            }
        }
    }
    for value in values {
        for name in
            split_bracket(value.trim_matches(|c: char| c.is_whitespace() || c == ';' || c == ','))
        {
            if entry.names.len() >= MAX_PER_ENTRY || !name.chars().any(char::is_alphanumeric) {
                continue;
            }
            let kind = if entry.names.is_empty() {
                NameKind::Primary
            } else {
                NameKind::Alias
            };
            if let Ok(name) = Name::new(name, kind) {
                entry.names.push(name);
            }
        }
    }
}

fn split_labels(paragraph: &str) -> Vec<(bool, String)> {
    let lower = paragraph.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut start = 0;
    let mut labelled = false;
    let mut at = 0;
    while at < lower.len() {
        let boundary = at == 0 || lower[..at].ends_with(char::is_whitespace);
        let found = boundary
            .then(|| {
                NAME_LABELS.iter().find_map(|label| {
                    let rest = lower[at..].strip_prefix(label)?;
                    let colon = rest.len() - rest.trim_start().len();
                    rest.trim_start()
                        .starts_with(':')
                        .then_some(at + label.len() + colon + 1)
                })
            })
            .flatten();
        if let Some(end) = found {
            let text = paragraph[start..at].trim();
            if !text.is_empty() {
                out.push((labelled, text.to_string()));
            }
            labelled = true;
            start = end;
            at = end;
        } else {
            at += lower[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    let text = paragraph[start..].trim();
    if !text.is_empty() {
        out.push((labelled, text.to_string()));
    }
    out
}

fn split_bracket(name: &str) -> Vec<&str> {
    if !name.ends_with(')') {
        return vec![name];
    }
    let mut depth = 0usize;
    for (i, c) in name.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    let outer = name[..i].trim();
                    let inner = name[i + 1..name.len() - 1].trim();
                    if outer.is_empty() {
                        return vec![inner];
                    }
                    let keep = inner.split_whitespace().count() >= 2 || inner.chars().count() >= 6;
                    return if keep {
                        vec![outer, inner]
                    } else {
                        vec![outer]
                    };
                }
            }
            _ => {}
        }
    }
    vec![name]
}

fn add_details(entry: &mut Entry, cell: &[String], publication: &mut Publication) {
    let mut first_country: Option<CountryCode> = None;
    let mut registrations = Vec::new();
    for paragraph in cell {
        let lower = paragraph.to_ascii_lowercase();
        let (field, value) = match FIELDS.iter().find(|(label, _)| lower.starts_with(label)) {
            Some((label, field)) => {
                let value = paragraph[label.len()..].trim_start();
                (*field, value.strip_prefix(':').unwrap_or(value).trim())
            }
            None if !lower.chars().take(40).any(|c| c == ':') => {
                (Some(Field::Address), paragraph.as_str())
            }
            None => continue,
        };
        match field {
            Some(Field::Address) => {
                for address in value.split(';') {
                    if let Some(code) = country::of(address) {
                        first_country.get_or_insert(code);
                        if entry.countries.len() < MAX_PER_ENTRY {
                            entry.countries.push(code);
                        }
                    }
                }
            }
            Some(Field::Website) => {
                for candidate in tokens(value).filter(|t| t.contains('.') && !t.contains('@')) {
                    let id = site_is_own(candidate)
                        .then(|| Identifier::domain(candidate).ok())
                        .flatten();
                    push(entry, publication, id);
                }
            }
            Some(Field::Email) => {
                for candidate in tokens(value).filter(|t| t.contains('@')) {
                    push(entry, publication, Identifier::email(candidate).ok());
                }
            }
            Some(Field::Registration) => registrations.push(value.to_string()),
            None => {}
        }
    }
    for value in registrations {
        for piece in value.replace("),", ");").split(';') {
            if let Some((register, number, hint)) = registration(piece) {
                let id = match first_country.or(hint) {
                    Some(cc) => registration_in(cc.as_str(), register, &number).ok(),
                    None => russian_number(&number),
                };
                push(entry, publication, id);
            }
        }
    }
}

fn tokens(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|c: char| c.is_whitespace() || c == ';' || c == ',')
        .map(|t| t.trim_matches(TRIM).trim_end_matches('.'))
        .filter(|t| !t.is_empty())
}

fn site_is_own(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path = rest.split_once('/').map_or("", |(_, p)| p);
    if path.contains(['?', '#']) {
        return false;
    }
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    match (segments.next(), segments.next()) {
        (None, _) => true,
        (Some(one), None) => one.len() <= 12,
        _ => false,
    }
}

fn registration(piece: &str) -> Option<(Register, String, Option<CountryCode>)> {
    let mut label = String::new();
    let mut number = String::new();
    let mut depth = 0usize;
    for c in piece.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => label.push(c),
            _ => number.push(c),
        }
        if c == '(' || c == ')' {
            label.push(' ');
        }
    }
    if let Some((prefix, rest)) = number.clone().split_once(':') {
        label.push(' ');
        label.push_str(prefix);
        number = rest.to_string();
    }
    let mut words = number.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        if word.chars().any(|c| c.is_ascii_digit()) {
            break;
        }
        label.push(' ');
        label.push_str(word);
        words.next();
    }
    let number: String = words.collect::<Vec<_>>().join(" ");
    let number = number.trim_matches(|c: char| TRIM.contains(&c) || c == '.' || c.is_whitespace());
    if number.is_empty() {
        return None;
    }
    let label = label.to_lowercase();
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let register = if has(&["tax", "inn", "tin", "trn", "gst", "gstin", "pan", "vat"]) {
        Register::Tax
    } else {
        Register::Company
    };
    let hint = if label.contains("hong kong") {
        Some("HK")
    } else if label.contains("china") || label.contains("unified social credit") || has(&["uscc"]) {
        Some("CN")
    } else if label.contains("united arab emirates") {
        Some("AE")
    } else if has(&["inn", "ogrn", "russia"]) {
        Some("RU")
    } else {
        None
    };
    Some((
        register,
        number.to_string(),
        hint.and_then(|c| CountryCode::new(c).ok()),
    ))
}

fn date(text: &str) -> Option<String> {
    let mut parts = text.trim().trim_end_matches('.').split('.');
    let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let num = |s: &str, max: usize| {
        (!s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let (d, m, y) = (num(d.trim(), 2)?, num(m.trim(), 2)?, num(y.trim(), 4)?);
    ((1..=31).contains(&d) && (1..=12).contains(&m) && (1990..=2999).contains(&y))
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

fn push(entry: &mut Entry, publication: &mut Publication, id: Option<Identifier>) {
    match id {
        Some(id) if entry.identifiers.len() < MAX_PER_ENTRY => entry.identifiers.push(id),
        Some(_) => {}
        None => publication.skipped_identifiers += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_markers() {
        assert_eq!(clean(" ►C15  24.4.2026 ◄ "), "24.4.2026");
        assert_eq!(clean("▼M43 Example\u{a0}Name"), "Example Name");
    }

    #[test]
    fn splits_labels() {
        assert_eq!(
            split_labels("Example Ltd. Local name: Пример A.k.a.: Ex; Exa"),
            [
                (false, "Example Ltd.".to_string()),
                (true, "Пример".to_string()),
                (true, "Ex; Exa".to_string()),
            ]
        );
        assert_eq!(
            split_labels("Askari Example"),
            [(false, "Askari Example".to_string())]
        );
        assert_eq!(
            split_labels("Ümlaut Example AKA : Other"),
            [
                (false, "Ümlaut Example".to_string()),
                (true, "Other".to_string())
            ]
        );
    }

    #[test]
    fn splits_brackets() {
        assert_eq!(split_bracket("Example Plant (EXPL)"), ["Example Plant"]);
        assert_eq!(
            split_bracket("Example Plant (ООО «Пример»)"),
            ["Example Plant", "ООО «Пример»"]
        );
        assert_eq!(
            split_bracket("Example (Private) Ltd."),
            ["Example (Private) Ltd."]
        );
    }

    #[test]
    fn reads_registrations() {
        let r = |s| registration(s).map(|(k, n, _)| (k == Register::Tax, n));
        assert_eq!(
            r("7700000000 (Tax ID/INN)"),
            Some((true, "7700000000".into()))
        );
        assert_eq!(r("Cr. No. 1234567"), Some((false, "1234567".into())));
        assert_eq!(
            r("USCC no. 91000000MA0000000X"),
            Some((false, "91000000MA0000000X".into()))
        );
        assert_eq!(
            r("(TRN): 100000000000003"),
            Some((true, "100000000000003".into()))
        );
        assert_eq!(r(" "), None);
        let hint = |s| {
            registration(s)
                .and_then(|(_, _, c)| c)
                .map(|c| c.to_string())
        };
        assert_eq!(
            hint("1 (China Company Registration Number)").as_deref(),
            Some("CN")
        );
        assert_eq!(hint("1 (Hong Kong Company Number)").as_deref(), Some("HK"));
        assert_eq!(hint("1 (Tax ID/INN)").as_deref(), Some("RU"));
        assert_eq!(hint("1 (BRN)"), None);
    }

    #[test]
    fn judges_websites() {
        assert!(site_is_own("https://www.example.org/"));
        assert!(site_is_own("example.org/en"));
        assert!(!site_is_own("http://example.org/about/company/341"));
        assert!(!site_is_own("http://example.org/?id=1"));
    }

    #[test]
    fn reads_dates() {
        assert_eq!(date("12.9.2014").as_deref(), Some("2014-09-12"));
        assert_eq!(date("24.04.2026").as_deref(), Some("2026-04-24"));
        assert_eq!(date("32.1.2020"), None);
        assert_eq!(date("2020"), None);
    }
}
