//! Splits the free-text contact values of the FSF file into single email addresses and websites.
//!
//! Values hold several addresses separated by `;`, `,`, `/`, `-`, `and` or plain spaces, and
//! single addresses are sometimes broken by stray spaces (`info@ example.org`,
//! `https://exam ple.org`). A piece after a space starts a new value only when the value before
//! it already looks complete.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Contact {
    Email,
    Website,
}

const INVISIBLE: [char; 5] = ['\u{ad}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}'];
const TRIM: &[char] = &['(', ')', '<', '>', '"', '\'', '.', ',', ';', ':'];

pub(crate) fn candidates(raw: &str, contact: Contact) -> Vec<String> {
    let cleaned: String = raw.chars().filter(|c| !INVISIBLE.contains(c)).collect();
    let mut out = Vec::new();
    for chunk in cleaned.split([';', ',', '|']) {
        let mut current = String::new();
        for piece in chunk.split_whitespace() {
            if is_boundary(piece) || is_label(piece) {
                flush(&mut current, &mut out);
            } else if !current.is_empty() && joins(&current, piece, contact) {
                current.push_str(piece);
            } else {
                flush(&mut current, &mut out);
                current.push_str(piece);
            }
        }
        flush(&mut current, &mut out);
    }
    out.retain(|v| match contact {
        Contact::Email => v.contains('@'),
        Contact::Website => v.contains('.'),
    });
    out
}

pub(crate) fn host_is_complete(value: &str) -> bool {
    let rest = value.split_once("://").map_or(value, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let dots = host.trim_end_matches('.').matches('.').count();
    dots >= 1 && !(dots == 1 && host.to_ascii_lowercase().starts_with("www."))
}

fn flush(current: &mut String, out: &mut Vec<String>) {
    let value = current.trim_matches(TRIM);
    if !value.is_empty() {
        out.push(value.to_string());
    }
    current.clear();
}

fn is_boundary(piece: &str) -> bool {
    matches!(piece, "/" | "-" | "–" | "—" | "&") || piece.eq_ignore_ascii_case("and")
}

fn is_label(piece: &str) -> bool {
    piece.ends_with(':') && !piece.contains(['.', '@', '/'])
}

fn joins(prev: &str, piece: &str, contact: Contact) -> bool {
    if prev.ends_with(['.', '@', '-', ':']) || piece.starts_with(['.', '@', ':', '/']) {
        return true;
    }
    match contact {
        Contact::Email => prev
            .rsplit_once('@')
            .is_some_and(|(_, domain)| !domain.contains('.')),
        Contact::Website => {
            let lower = piece.to_ascii_lowercase();
            if lower.starts_with("http") || lower.starts_with("www.") {
                return false;
            }
            !piece.contains('.') || !host_is_complete(prev)
        }
    }
}
