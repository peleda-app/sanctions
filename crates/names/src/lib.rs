//! Names for matching: normalization into tokens, exact name keys and similarity.
//!
//! Normalization transliterates to ASCII (Cyrillic, Greek, Arabic, CJK and others through
//! `deunicode`), folds case, splits on everything that is not a letter or digit, drops legal
//! forms, particles and one-letter initials, and removes apostrophes inside words. The exact name
//! key is the sorted distinct tokens joined by one space (at least two of them), so word order, case, diacritics, punctuation and
//! legal forms do not change it. Pure functions, no I/O, deterministic across platforms.

use sanctions_core::Key;

/// Most tokens kept from one name; later ones are dropped.
pub const MAX_TOKENS: usize = 16;
/// Longest name read, in bytes; the rest is ignored.
pub const MAX_INPUT: usize = 1024;

const STOPWORDS: &[&str] = &[
    "ab",
    "ad",
    "ag",
    "al",
    "and",
    "ao",
    "as",
    "bhd",
    "bin",
    "bint",
    "bv",
    "cjsc",
    "co",
    "company",
    "corp",
    "corporation",
    "de",
    "der",
    "des",
    "dmcc",
    "doo",
    "du",
    "eood",
    "el",
    "fzc",
    "fzco",
    "fze",
    "fzllc",
    "gmbh",
    "ibn",
    "inc",
    "incorporated",
    "jsc",
    "kft",
    "la",
    "le",
    "limited",
    "llc",
    "llp",
    "lp",
    "ltd",
    "nv",
    "oao",
    "of",
    "ojsc",
    "ooo",
    "oy",
    "pao",
    "pjsc",
    "plc",
    "pte",
    "pty",
    "sa",
    "sarl",
    "sas",
    "sdn",
    "spa",
    "sro",
    "srl",
    "the",
    "tov",
    "van",
    "von",
    "zao",
];

/// The tokens of a name, in their original order.
///
/// Empty when nothing is left after normalization. If dropping stopwords and initials would leave
/// nothing, they are kept, so `"Co"` or `"A B"` still have tokens.
pub fn tokens(name: &str) -> Vec<String> {
    let mut end = name.len().min(MAX_INPUT);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let ascii = deunicode::deunicode(&name[..end]).to_ascii_lowercase();
    let cleaned: String = ascii
        .chars()
        .filter(|c| *c != '\'' && *c != '`')
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let all: Vec<String> = cleaned
        .split_whitespace()
        .take(MAX_TOKENS)
        .map(str::to_string)
        .collect();
    let kept: Vec<String> = all
        .iter()
        .filter(|t| t.len() > 1 && !STOPWORDS.contains(&t.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() { all } else { kept }
}

/// Fewest distinct tokens a name needs to have an exact name key. One word alone ("Partner",
/// "Support") matches far too much.
pub const MIN_KEY_TOKENS: usize = 2;

/// The exact name key: distinct tokens sorted and joined by one space. `None` when the name has
/// fewer than [`MIN_KEY_TOKENS`] distinct tokens.
pub fn name_key(name: &str) -> Option<String> {
    let mut t = tokens(name);
    t.sort();
    t.dedup();
    if t.len() < MIN_KEY_TOKENS {
        return None;
    }
    Some(t.join(" "))
}

/// The lookup key of a name's exact name key. `None` when [`name_key`] is `None`.
pub fn key(name: &str) -> Option<Key> {
    name_key(name).map(|k| Key::of_name(&k))
}

/// Jaro-Winkler similarity of two ASCII tokens, between 0 and 1.
pub fn jaro_winkler(a: &str, b: &str) -> f32 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a == b {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let window = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut a_match = vec![false; a.len()];
    let mut b_match = vec![false; b.len()];
    let mut matches = 0usize;
    for (i, &ca) in a.iter().enumerate() {
        let lo = i.saturating_sub(window);
        let hi = (i + window + 1).min(b.len());
        for j in lo..hi {
            if !b_match[j] && b[j] == ca {
                a_match[i] = true;
                b_match[j] = true;
                matches += 1;
                break;
            }
        }
    }
    if matches == 0 {
        return 0.0;
    }
    let mut transpositions = 0usize;
    let mut j = 0usize;
    for (i, &ca) in a.iter().enumerate() {
        if !a_match[i] {
            continue;
        }
        while !b_match[j] {
            j += 1;
        }
        if ca != b[j] {
            transpositions += 1;
        }
        j += 1;
    }
    let m = matches as f32;
    let jaro =
        (m / a.len() as f32 + m / b.len() as f32 + (m - transpositions as f32 / 2.0) / m) / 3.0;
    let prefix = a.iter().zip(b).take(4).take_while(|(x, y)| x == y).count() as f32;
    jaro + prefix * 0.1 * (1.0 - jaro)
}

/// Similarity of two token lists, between 0 and 1: the lower of both directions of Monge-Elkan
/// over Jaro-Winkler, so each name must cover the other and a short name inside a longer one
/// scores low. Order does not matter; equal token sets give 1, no tokens give 0.
pub fn similarity<A: AsRef<str>, B: AsRef<str>>(a: &[A], b: &[B]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    directed(a, b).min(directed(b, a))
}

fn directed<A: AsRef<str>, B: AsRef<str>>(x: &[A], y: &[B]) -> f32 {
    x.iter()
        .map(|s| {
            y.iter()
                .map(|t| jaro_winkler(s.as_ref(), t.as_ref()))
                .fold(0.0, f32::max)
        })
        .sum::<f32>()
        / x.len() as f32
}

/// How well `query` is covered by `name`: for each query token the best Jaro-Winkler score
/// against the name's tokens, averaged, between 0 and 1. A one-word query found in a long name
/// scores 1. For search, where people type part of a name.
pub fn coverage<A: AsRef<str>, B: AsRef<str>>(query: &[A], name: &[B]) -> f32 {
    if query.is_empty() || name.is_empty() {
        return 0.0;
    }
    directed(query, name)
}

/// How well the shorter side is covered by the other: the higher of both Monge-Elkan
/// directions, between 0 and 1. "Example Bank" and "Example Bank of Somewhere" score 1. For
/// checking that two records name the same company, not for screening, where a short name
/// inside a long one must not match.
pub fn containment<A: AsRef<str>, B: AsRef<str>>(a: &[A], b: &[B]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    directed(a, b).max(directed(b, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_fold_and_drop_noise() {
        assert_eq!(
            tokens("EXAMPLE TRADING COMPANY & PARTNERS, LLC"),
            ["example", "trading", "partners"]
        );
        assert_eq!(tokens("Jane Q. O'Example"), ["jane", "oexample"]);
        assert_eq!(
            tokens("Société Générale d'Exemple"),
            ["societe", "generale", "dexemple"]
        );
        assert_eq!(tokens("ООО «Пример Трейдинг»"), ["primer", "treiding"]);
        assert_eq!(tokens("Co"), ["co"]);
        assert!(tokens(" ,. ").is_empty());
        assert_eq!(tokens(&"word ".repeat(40)).len(), MAX_TOKENS);
        assert!(!tokens(&"é".repeat(2000)).is_empty());
    }

    #[test]
    fn name_keys_ignore_order_case_and_forms() {
        let k = name_key("EXAMPLE, Jane").unwrap();
        assert_eq!(k, "example jane");
        assert_eq!(name_key("jane example"), Some(k));
        assert_eq!(
            name_key("Example Trading Ltd"),
            name_key("THE EXAMPLE TRADING LIMITED")
        );
        assert_eq!(key("Jane Example"), key("EXAMPLE Jane"));
        assert_ne!(key("Jane Example"), key("John Example"));
        assert!(key("...").is_none());
        assert!(key("Partner").is_none());
        assert!(key("Example Example").is_none());
    }

    #[test]
    fn jaro_winkler_known_values() {
        assert!((jaro_winkler("martha", "marhta") - 0.9611).abs() < 0.001);
        assert!((jaro_winkler("dwayne", "duane") - 0.84).abs() < 0.001);
        assert_eq!(jaro_winkler("abc", "abc"), 1.0);
        assert_eq!(jaro_winkler("abc", "xyz"), 0.0);
        assert_eq!(jaro_winkler("", "abc"), 0.0);
    }

    #[test]
    fn containment_and_coverage() {
        let short = tokens("Example Bank");
        let long = tokens("Example Bank of Somewhere");
        assert!(containment(&short, &long) > 0.99);
        assert!(containment(&long, &short) > 0.99);
        assert!(similarity(&short, &long) < 0.9);
        assert!(coverage(&short, &long) > 0.99);
        assert!(coverage(&long, &short) < 0.9);
        assert_eq!(coverage(&[] as &[String], &long), 0.0);
    }

    #[test]
    fn similarity_ranks_spellings() {
        let a = tokens("Mohammed Example Al-Khalidi");
        let b = tokens("Muhammad Example Khalidi");
        let c = tokens("Jane Sample");
        assert!(similarity(&a, &b) > 0.9, "{}", similarity(&a, &b));
        assert!(similarity(&a, &c) < 0.7, "{}", similarity(&a, &c));
        let short = tokens("Ali Example");
        let long = tokens("Ali Example Hassan Rahimi");
        assert!(
            similarity(&short, &long) < 0.8,
            "{}",
            similarity(&short, &long)
        );
        assert_eq!(similarity(&a, &a), 1.0);
        assert_eq!(similarity(&a, &[] as &[String]), 0.0);
        assert_eq!(similarity(&a, &b), similarity(&b, &a));
    }
}
