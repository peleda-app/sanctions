#![no_main]

use libfuzzer_sys::fuzz_target;
use sanctions_core::Identifier;
use sanctions_extract::{Envelope, extract};

fuzz_target!(|data: &[u8]| {
    let (head, message) = match data.iter().position(|&b| b == 0) {
        Some(at) => (&data[..at], &data[at + 1..]),
        None => (&[][..], data),
    };
    let head = String::from_utf8_lossy(head);
    let mut lines = head.lines();
    let envelope = Envelope {
        mail_from: lines.next().map(str::to_string),
        rcpt_to: lines.map(str::to_string).collect(),
    };
    let found = extract(&envelope, message);
    assert_eq!(extract(&envelope, message), found);
    for f in &found.identifiers {
        let value = f.identifier.value();
        assert_eq!(
            Identifier::parse(f.identifier.kind(), value).as_ref(),
            Ok(&f.identifier),
            "normalized {value:?} is stable",
        );
    }
});
