use sanctions_core::{Identifier, IdentifierKind, Location};

use crate::{Envelope, MAX_IDENTIFIERS, extract, scan};

fn found(e: &crate::Extracted) -> Vec<(String, Location)> {
    e.identifiers
        .iter()
        .map(|f| (f.identifier.to_string(), f.location))
        .collect()
}

const MESSAGE: &str = "From: Jane Example <Jane@Example.org>\r\n\
To: \"Example Trading Company\" <sales@example-trading.example>, bob@example.com\r\n\
Cc: Someone <cc@example.net>\r\n\
Reply-To: replies@example.org\r\n\
Subject: Order\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Please pay to EXAMPL2AXXX or the wallet 0xAbCdEf0123456789aBcDeF0123456789AbCdEf01.\r\n\
Vessel IMO 1234567, see https://www.Example-Shipping.example/fleet?id=1.\r\n\
Write to ops@example-shipping.example. CONTRACT terms attached.\r\n\
--b1\r\n\
Content-Type: text/csv; name=\"order.csv\"\r\n\
Content-Disposition: attachment; filename=\"order.csv\"\r\n\
\r\n\
item,wallet\r\n\
1,bc1qexampleexampleexampleexample0\r\n\
--b1--\r\n";

#[test]
fn envelope_headers_body_and_attachments() {
    let envelope = Envelope {
        mail_from: Some("Jane@Example.org".into()),
        rcpt_to: vec!["sales@example-trading.example".into()],
    };
    let e = extract(&envelope, MESSAGE.as_bytes());
    let f = found(&e);
    let has = |s: &str, l: Location| f.contains(&(s.to_string(), l));
    assert!(has("email:jane@example.org", Location::EnvelopeFrom));
    assert!(has("domain:example.org", Location::EnvelopeFrom));
    assert!(has(
        "email:sales@example-trading.example",
        Location::EnvelopeTo
    ));
    assert!(has("email:jane@example.org", Location::From));
    assert!(has("email:sales@example-trading.example", Location::To));
    assert!(has("email:bob@example.com", Location::To));
    assert!(has("email:cc@example.net", Location::Cc));
    assert!(has("email:replies@example.org", Location::ReplyTo));
    assert!(has("bic:EXAMPL2A", Location::Body));
    assert!(has(
        "crypto:0xabcdef0123456789abcdef0123456789abcdef01",
        Location::Body
    ));
    assert!(has("imo:1234567", Location::Body));
    assert!(has("domain:example-shipping.example", Location::Body));
    assert!(has("email:ops@example-shipping.example", Location::Body));
    assert!(has(
        "crypto:bc1qexampleexampleexampleexample0",
        Location::Attachment
    ));
    assert!(has("bic:CONTRACT", Location::Body));
    assert!(!e.truncated);

    let names: Vec<(&str, Location)> = e
        .names
        .iter()
        .map(|n| (n.name.as_str(), n.location))
        .collect();
    assert!(names.contains(&("Jane Example", Location::From)));
    assert!(names.contains(&("Example Trading Company", Location::To)));
    assert!(names.contains(&("Someone", Location::Cc)));
}

#[test]
fn unparsable_message_keeps_envelope() {
    let envelope = Envelope {
        mail_from: Some(String::new()),
        rcpt_to: vec!["a@example.org".into(), "not an address".into()],
    };
    let e = extract(&envelope, b"");
    assert_eq!(
        found(&e),
        [
            ("email:a@example.org".to_string(), Location::EnvelopeTo),
            ("domain:example.org".to_string(), Location::EnvelopeTo),
        ]
    );
}

#[test]
fn caps_hold() {
    let body: String = (0..400).map(|i| format!("user{i}@example.org\n")).collect();
    let msg = format!("From: a@example.org\r\n\r\n{body}");
    let e = extract(&Envelope::default(), msg.as_bytes());
    assert_eq!(e.identifiers.len(), MAX_IDENTIFIERS);
    assert!(e.truncated);
}

#[test]
fn scanner_shapes() {
    let ids = scan::identifiers(
        "x@y nope@ @example.org mail me: a.b+c@sub.example.org. \
         wwwexample.org www.example.com/path, http://user@host.example:80/x \
         1BoatSLRHtKNngkdXEeobR76b53LETtpyT TNotARealAddressButBase58Shape12 \
         IMO 7654321 IMO1234567 imo: 1234567 ABCDXX12 abcdef12",
    );
    let s: Vec<String> = ids.iter().map(Identifier::to_string).collect();
    assert!(s.contains(&"email:a.b+c@sub.example.org".to_string()));
    assert!(s.contains(&"domain:example.com".to_string()));
    assert!(s.contains(&"domain:host.example".to_string()));
    assert!(!s.iter().any(|x| x == "domain:wwwexample.org"));
    assert!(s.contains(&"crypto:1BoatSLRHtKNngkdXEeobR76b53LETtpyT".to_string()));
    assert!(s.contains(&"imo:1234567".to_string()));
    assert!(!s.iter().any(|x| x.starts_with("imo:7654321")));
    assert!(!s.iter().any(|x| x.contains("ABCDXX12")));
    assert!(!s.iter().any(|x| x.contains("abcdef12")));
    let emails: Vec<String> = ids
        .iter()
        .filter(|i| i.kind() == IdentifierKind::Email)
        .map(Identifier::to_string)
        .collect();
    assert_eq!(
        emails,
        ["email:a.b+c@sub.example.org", "email:user@host.example"]
    );
}
