//! A streaming HTML tokenizer just good enough for EUR-Lex pages: tags, text, character
//! references, comments and raw `script`/`style` content. Memory is bounded by [`MAX_TAG`].

use std::io::BufRead;

use sanctions_source::SourceError;

/// Longest tag kept, in bytes; the rest of a longer tag is read and dropped.
pub(crate) const MAX_TAG: usize = 4 * 1024;
const MAX_REFERENCE: usize = 12;

pub(crate) trait Handler {
    fn start(&mut self, name: &str, attrs: &str) -> Result<(), SourceError>;
    fn end(&mut self, name: &str) -> Result<(), SourceError>;
    fn text(&mut self, bytes: &[u8]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    Reference,
    TagOpen,
    Tag(u8),
    Comment(u8),
    Raw(usize),
}

struct Lexer<'h> {
    handler: &'h mut dyn Handler,
    state: State,
    tag: Vec<u8>,
    reference: Vec<u8>,
    raw: &'static [u8],
}

pub(crate) fn run(input: &mut dyn BufRead, handler: &mut dyn Handler) -> Result<(), SourceError> {
    let mut lexer = Lexer {
        handler,
        state: State::Text,
        tag: Vec::new(),
        reference: Vec::new(),
        raw: b"",
    };
    loop {
        let chunk = input
            .fill_buf()
            .map_err(|e| SourceError::Read(e.kind().to_string()))?;
        if chunk.is_empty() {
            return Ok(());
        }
        for &b in chunk {
            lexer.step(b)?;
        }
        let n = chunk.len();
        input.consume(n);
    }
}

impl Lexer<'_> {
    fn step(&mut self, b: u8) -> Result<(), SourceError> {
        match self.state {
            State::Text => match b {
                b'<' => {
                    self.tag.clear();
                    self.state = State::TagOpen;
                }
                b'&' => {
                    self.reference.clear();
                    self.state = State::Reference;
                }
                _ => self.handler.text(&[b]),
            },
            State::Reference => {
                if b == b';' {
                    match decode(&self.reference) {
                        Some(c) => self.handler.text(c.encode_utf8(&mut [0; 4]).as_bytes()),
                        None => {
                            self.handler.text(b"&");
                            self.handler.text(&self.reference);
                            self.handler.text(b";");
                        }
                    }
                    self.state = State::Text;
                } else if self.reference.len() < MAX_REFERENCE
                    && (b.is_ascii_alphanumeric() || b == b'#')
                {
                    self.reference.push(b);
                } else {
                    self.handler.text(b"&");
                    self.handler.text(&self.reference);
                    self.state = State::Text;
                    return self.step(b);
                }
            }
            State::TagOpen => {
                if b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?') {
                    self.tag.push(b);
                    self.state = State::Tag(0);
                } else {
                    self.handler.text(b"<");
                    self.state = State::Text;
                    return self.step(b);
                }
            }
            State::Tag(quote) => {
                if quote == 0 && b == b'>' {
                    self.state = State::Text;
                    return self.emit();
                }
                let quote = match (quote, b) {
                    (0, b'"' | b'\'') => b,
                    (q, c) if q == c => 0,
                    (q, _) => q,
                };
                if self.tag.len() < MAX_TAG {
                    self.tag.push(b);
                }
                self.state = if self.tag == b"!--" {
                    State::Comment(0)
                } else {
                    State::Tag(quote)
                };
            }
            State::Comment(dashes) => {
                self.state = match b {
                    b'>' if dashes >= 2 => State::Text,
                    b'-' => State::Comment(dashes.saturating_add(1)),
                    _ => State::Comment(0),
                };
            }
            State::Raw(matched) => {
                let lower = b.to_ascii_lowercase();
                let matched = if lower == self.raw[matched] {
                    matched + 1
                } else {
                    usize::from(b == b'<')
                };
                if matched == self.raw.len() {
                    self.tag.clear();
                    self.tag.extend_from_slice(&self.raw[1..]);
                    self.state = State::Tag(0);
                } else {
                    self.state = State::Raw(matched);
                }
            }
        }
        Ok(())
    }

    fn emit(&mut self) -> Result<(), SourceError> {
        let tag = std::mem::take(&mut self.tag);
        let result = self.dispatch(&tag);
        self.tag = tag;
        result
    }

    fn dispatch(&mut self, tag: &[u8]) -> Result<(), SourceError> {
        let text = String::from_utf8_lossy(tag);
        if let Some(rest) = text.strip_prefix('/') {
            let name = tag_name(rest);
            return self.handler.end(&name);
        }
        if text.starts_with(['!', '?']) {
            return Ok(());
        }
        let name = tag_name(&text);
        let attrs = &text[name.len()..];
        self.handler.start(&name, attrs)?;
        if !attrs.trim_end().ends_with('/') {
            self.raw = match name.as_str() {
                "script" => b"</script",
                "style" => b"</style",
                _ => return Ok(()),
            };
            self.state = State::Raw(0);
        }
        Ok(())
    }
}

fn tag_name(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn decode(reference: &[u8]) -> Option<char> {
    let text = std::str::from_utf8(reference).ok()?;
    if let Some(number) = text.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| *c != '\0');
    }
    Some(match text {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "times" => '×',
        _ => return None,
    })
}

/// The value of attribute `name` in the raw attribute text of a tag, entities left as written.
pub(crate) fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let key_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (v, tail) = match after.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = &after[1..];
                    match body.find(q) {
                        Some(end) => (&body[..end], &body[end + 1..]),
                        None => (body, ""),
                    }
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], &after[end..])
                }
            };
            value = v;
            rest = tail;
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(value);
        }
        if key.is_empty() {
            rest = rest.get(1..).unwrap_or("");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Handler for Log {
        fn start(&mut self, name: &str, attrs: &str) -> Result<(), SourceError> {
            self.0.push(format!("<{name}{attrs}>"));
            Ok(())
        }
        fn end(&mut self, name: &str) -> Result<(), SourceError> {
            self.0.push(format!("</{name}>"));
            Ok(())
        }
        fn text(&mut self, bytes: &[u8]) {
            match self.0.last_mut() {
                Some(last) if !last.starts_with('<') => {
                    last.push_str(&String::from_utf8_lossy(bytes))
                }
                _ => self.0.push(String::from_utf8_lossy(bytes).into_owned()),
            }
        }
    }

    #[test]
    fn tokenizes() {
        let input = "<!DOCTYPE html><P Class='a'>x &amp; y &#x41;&#66; &bogus; a < b &c</p>\
            <!-- <p>no</p> --><script>if (a<b) { '</p>' }</SCRIPT><br/>";
        let mut log = Log::default();
        run(&mut input.as_bytes(), &mut log).unwrap();
        assert_eq!(
            log.0,
            [
                "<p Class='a'>",
                "x & y AB &bogus; a < b &c",
                "</p>",
                "<script>",
                "</script>",
                "<br/>",
            ]
        );
    }

    #[test]
    fn reads_attributes() {
        let attrs = r#" property="eli:date_document" content='2026-01-02' hidden data-x=y/"#;
        assert_eq!(attr(attrs, "property"), Some("eli:date_document"));
        assert_eq!(attr(attrs, "content"), Some("2026-01-02"));
        assert_eq!(attr(attrs, "hidden"), Some(""));
        assert_eq!(attr(attrs, "data-x"), Some("y/"));
        assert_eq!(attr(attrs, "class"), None);
    }

    #[test]
    fn long_tags_are_cut() {
        let input = format!("<img src=\"{}\"><p>x</p>", "a".repeat(MAX_TAG * 3));
        let mut log = Log::default();
        run(&mut input.as_bytes(), &mut log).unwrap();
        assert_eq!(log.0[1..], ["<p>", "x", "</p>"]);
        assert!(log.0[0].len() <= MAX_TAG + 2);
    }
}
