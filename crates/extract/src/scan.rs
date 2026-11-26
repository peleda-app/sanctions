use sanctions_core::Identifier;

const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const BECH32_PREFIXES: [&str; 6] = ["bc1", "tb1", "ltc1", "bnb1", "zs1", "addr1"];

fn is_email_local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b".-_+%".contains(&b)
}

fn is_host(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'.' || b == b'-'
}

fn is_url_char(c: char) -> bool {
    !c.is_whitespace() && !"\"'<>()[]{}|\\^`".contains(c)
}

pub(crate) fn identifiers(text: &str) -> Vec<Identifier> {
    let mut out = Vec::new();
    emails(text, &mut out);
    urls(text, &mut out);
    tokens(text, &mut out);
    out
}

fn emails(text: &str, out: &mut Vec<Identifier>) {
    let b = text.as_bytes();
    for (at, _) in text.match_indices('@') {
        let mut start = at;
        while start > 0 && is_email_local(b[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < b.len() && is_host(b[end]) {
            end += 1;
        }
        while end > at + 1 && b[end - 1] == b'.' {
            end -= 1;
        }
        if start < at
            && end > at + 1
            && let Ok(id) = Identifier::email(&text[start..end])
        {
            out.push(id);
        }
    }
}

fn urls(text: &str, out: &mut Vec<Identifier>) {
    let lower = text.to_ascii_lowercase();
    for marker in ["http://", "https://", "www."] {
        for (i, _) in lower.match_indices(marker) {
            if marker == "www."
                && i > 0
                && (lower.as_bytes()[i - 1].is_ascii_alphanumeric()
                    || matches!(lower.as_bytes()[i - 1], b'/' | b'.' | b'@'))
            {
                continue;
            }
            let rest = &text[i..];
            let end = rest
                .char_indices()
                .find(|(_, c)| !is_url_char(*c))
                .map_or(rest.len(), |(j, _)| j);
            let candidate = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if let Ok(id) = Identifier::domain(candidate) {
                out.push(id);
            }
        }
    }
}

fn is_base58(s: &str) -> bool {
    s.bytes().all(|b| BASE58.contains(&b))
}

fn crypto_shape(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if BECH32_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return (14..=90).contains(&token.len())
            && (token == lower || token == token.to_ascii_uppercase());
    }
    let first = token.as_bytes()[0];
    match token.len() {
        25..=35 => b"13LMDXrTt".contains(&first) && is_base58(token),
        95 | 106 => b"48".contains(&first) && is_base58(token),
        _ => false,
    }
}

fn bic_shape(token: &str) -> bool {
    let b = token.as_bytes();
    (b.len() == 8 || b.len() == 11)
        && b[..6].iter().all(u8::is_ascii_uppercase)
        && b[6..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && b[4..6] != *b"XX"
}

fn tokens(text: &str, out: &mut Vec<Identifier>) {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    for (i, w) in words.iter().enumerate() {
        if w.len() > 128 {
            continue;
        }
        if w.eq_ignore_ascii_case("imo")
            && let Some(next) = words.get(i + 1)
            && next.len() == 7
            && let Ok(id) = Identifier::imo(next)
        {
            out.push(id);
            continue;
        }
        if w.len() >= 25 && crypto_shape(w) {
            if let Ok(id) = Identifier::crypto(w) {
                out.push(id);
            }
            continue;
        }
        if bic_shape(w)
            && let Ok(id) = Identifier::bic(w)
        {
            out.push(id);
        }
    }
}
