//! What a mail reveals about its parties: addresses and domains from the envelope and the address
//! headers, display names, and identifiers written in the body and in text attachments.
//!
//! Pure and bounded: no I/O, a cap on everything collected and on the bytes scanned. Values are
//! normalized by `sanctions-core`; anything that fails normalization is dropped silently.

mod scan;

use std::collections::HashSet;

use mail_parser::MessageParser;
use sanctions_core::{Identifier, Location};
use serde::{Deserialize, Serialize};

/// Most identifiers collected from one mail.
pub const MAX_IDENTIFIERS: usize = 256;
/// Most display names collected from one mail.
pub const MAX_NAMES: usize = 64;
/// Most bytes of one body part or attachment scanned.
pub const MAX_SCAN_BYTES: usize = 1 << 20;
/// Most body parts and attachments scanned.
pub const MAX_PARTS: usize = 32;

/// What the SMTP conversation revealed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// The `MAIL FROM` address; empty or missing for the null reverse path.
    #[serde(default)]
    pub mail_from: Option<String>,
    /// Every `RCPT TO` address.
    #[serde(default)]
    pub rcpt_to: Vec<String>,
}

/// An identifier and where it was found.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    /// The normalized identifier.
    pub identifier: Identifier,
    /// Where it was found.
    pub location: Location,
}

/// A display name and the header it came from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FoundName {
    /// The name as written, whitespace collapsed.
    pub name: String,
    /// The header it came from.
    pub location: Location,
}

/// Everything extracted from one mail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    /// Identifiers, each once per location, in the order found: envelope, headers, body,
    /// attachments.
    pub identifiers: Vec<Found>,
    /// Display names, each once per location.
    pub names: Vec<FoundName>,
    /// Whether a cap was reached and something was left out.
    pub truncated: bool,
}

#[derive(Default)]
struct Collector {
    out: Extracted,
    seen_ids: HashSet<Found>,
    seen_names: HashSet<FoundName>,
}

impl Collector {
    fn identifier(&mut self, identifier: Identifier, location: Location) {
        let found = Found {
            identifier,
            location,
        };
        if self.seen_ids.contains(&found) {
            return;
        }
        if self.out.identifiers.len() >= MAX_IDENTIFIERS {
            self.out.truncated = true;
            return;
        }
        self.seen_ids.insert(found.clone());
        self.out.identifiers.push(found);
    }

    fn address(&mut self, raw: &str, location: Location) {
        if let Ok(email) = Identifier::email(raw) {
            if let Some(domain) = email.domain_part().and_then(|d| Identifier::domain(d).ok()) {
                self.identifier(email, location);
                self.identifier(domain, location);
            } else {
                self.identifier(email, location);
            }
        }
    }

    fn name(&mut self, raw: &str, location: Location) {
        let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.contains('@') || name.chars().count() > 256 {
            return;
        }
        let found = FoundName { name, location };
        if self.seen_names.contains(&found) {
            return;
        }
        if self.out.names.len() >= MAX_NAMES {
            self.out.truncated = true;
            return;
        }
        self.seen_names.insert(found.clone());
        self.out.names.push(found);
    }

    fn text(&mut self, text: &str, location: Location) {
        let mut end = text.len().min(MAX_SCAN_BYTES);
        if end < text.len() {
            self.out.truncated = true;
        }
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        for id in scan::identifiers(&text[..end]) {
            self.identifier(id, location);
        }
    }
}

/// Extracts identifiers and names from the envelope and the raw message. A message that does not
/// parse still yields what the envelope gives.
pub fn extract(envelope: &Envelope, message: &[u8]) -> Extracted {
    let mut c = Collector::default();
    if let Some(from) = envelope.mail_from.as_deref().filter(|f| !f.is_empty()) {
        c.address(from, Location::EnvelopeFrom);
    }
    for rcpt in &envelope.rcpt_to {
        c.address(rcpt, Location::EnvelopeTo);
    }
    let Some(parsed) = MessageParser::new().parse(message) else {
        return c.out;
    };
    let headers = [
        (parsed.from(), Location::From),
        (parsed.sender(), Location::Sender),
        (parsed.reply_to(), Location::ReplyTo),
        (parsed.to(), Location::To),
        (parsed.cc(), Location::Cc),
        (parsed.bcc(), Location::Bcc),
    ];
    for (list, location) in headers {
        let Some(list) = list else { continue };
        for addr in list.mailboxes() {
            if let Some(a) = addr.address() {
                c.address(a, location);
            }
            if let Some(n) = addr.name() {
                c.name(n, location);
            }
        }
    }
    let mut parts = 0usize;
    for body in parsed.text_bodies().chain(parsed.html_bodies()) {
        if parts >= MAX_PARTS {
            c.out.truncated = true;
            break;
        }
        parts += 1;
        c.text(&body, Location::Body);
    }
    for part in parsed.attachments() {
        if !part.is_text() {
            continue;
        }
        if parts >= MAX_PARTS {
            c.out.truncated = true;
            break;
        }
        parts += 1;
        if let Some(text) = part.text() {
            c.text(&text, Location::Attachment);
        }
    }
    c.out
}

#[cfg(test)]
mod tests;
