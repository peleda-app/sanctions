use std::{fmt, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{CoreError, error::cut};

/// The kind of an exactly matchable identifier.
///
/// The `snake_case` name is part of every [`crate::Key`], so it never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentifierKind {
    /// An email address.
    Email,
    /// A domain name; also matches its subdomains.
    Domain,
    /// A digital currency address, without its chain.
    Crypto,
    /// A SWIFT/BIC code.
    Bic,
    /// An IMO ship identification number.
    Imo,
    /// An ISO 17442 Legal Entity Identifier.
    Lei,
    /// A company or tax registration number under a named national scheme.
    Registration,
}

impl IdentifierKind {
    /// The `snake_case` name used in keys, config and output.
    pub fn as_str(self) -> &'static str {
        match self {
            IdentifierKind::Email => "email",
            IdentifierKind::Domain => "domain",
            IdentifierKind::Crypto => "crypto",
            IdentifierKind::Bic => "bic",
            IdentifierKind::Imo => "imo",
            IdentifierKind::Lei => "lei",
            IdentifierKind::Registration => "registration",
        }
    }
}

impl fmt::Display for IdentifierKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An exactly matchable identifier in normalized form.
///
/// Every constructor normalizes, so two spellings of the same identifier are equal and give the
/// same [`crate::Key`]. Deserialization normalizes again, so stored data cannot bypass the rules.
/// The normalization of each kind is documented on its constructor and never changes without a
/// new snapshot format version. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "RawIdentifier")]
pub struct Identifier {
    kind: IdentifierKind,
    value: Arc<str>,
}

#[derive(Deserialize)]
struct RawIdentifier {
    kind: IdentifierKind,
    value: String,
}

impl TryFrom<RawIdentifier> for Identifier {
    type Error = CoreError;

    fn try_from(raw: RawIdentifier) -> Result<Self, Self::Error> {
        Identifier::parse(raw.kind, &raw.value)
    }
}

const MAX_EMAIL_LEN: usize = 254;
const MAX_LOCAL_PART_LEN: usize = 64;
const MAX_DOMAIN_LEN: usize = 253;
const MIN_CRYPTO_LEN: usize = 20;
const MAX_CRYPTO_LEN: usize = 128;
const MAX_REGISTRATION_LEN: usize = 32;
const MAX_SCHEME_LEN: usize = 12;
const BECH32_PREFIXES: [&str; 6] = ["bc1", "tb1", "ltc1", "bnb1", "zs1", "addr1"];

/// Hosts shared by many unrelated parties: social networks, messengers, hosting and blog
/// platforms, web archives and free mail providers. A listed party's page on one of them says
/// nothing about everyone else there, so these hosts and their subdomains are never domain
/// identifiers. Sorted.
pub const SHARED_HOSTS: &[&str] = &[
    "126.com",
    "163.com",
    "aol.com",
    "archive.org",
    "archive.ph",
    "bk.ru",
    "blogspot.com",
    "facebook.com",
    "fb.com",
    "github.com",
    "github.io",
    "gmail.com",
    "gmx.de",
    "gmx.net",
    "google.com",
    "googlemail.com",
    "hotmail.com",
    "icloud.com",
    "inbox.ru",
    "instagram.com",
    "linkedin.com",
    "list.ru",
    "live.com",
    "livejournal.com",
    "mail.ru",
    "me.com",
    "medium.com",
    "narod.ru",
    "ok.ru",
    "outlook.com",
    "proton.me",
    "protonmail.com",
    "qq.com",
    "rambler.ru",
    "t.me",
    "telegram.me",
    "telegram.org",
    "tiktok.com",
    "tilda.ws",
    "tumblr.com",
    "twitter.com",
    "ucoz.ru",
    "vk.com",
    "vk.ru",
    "vkontakte.ru",
    "wa.me",
    "whatsapp.com",
    "wix.com",
    "wixsite.com",
    "wordpress.com",
    "x.com",
    "yahoo.com",
    "yandex.com",
    "yandex.ru",
    "youtu.be",
    "youtube.com",
];

/// Whether a normalized host is one of [`SHARED_HOSTS`] or a subdomain of one.
pub fn is_shared_host(host: &str) -> bool {
    SHARED_HOSTS
        .iter()
        .any(|s| host == *s || host.strip_suffix(s).is_some_and(|rest| rest.ends_with('.')))
}

impl Identifier {
    /// Normalizes `raw` as an identifier of `kind`.
    pub fn parse(kind: IdentifierKind, raw: &str) -> Result<Self, CoreError> {
        match kind {
            IdentifierKind::Email => Identifier::email(raw),
            IdentifierKind::Domain => Identifier::domain(raw),
            IdentifierKind::Crypto => Identifier::crypto(raw),
            IdentifierKind::Bic => Identifier::bic(raw),
            IdentifierKind::Imo => Identifier::imo(raw),
            IdentifierKind::Lei => Identifier::lei(raw),
            IdentifierKind::Registration => {
                let (scheme, number) =
                    raw.split_once(':')
                        .ok_or_else(|| CoreError::InvalidIdentifier {
                            kind: "registration",
                            value: cut(raw),
                        })?;
                Identifier::registration(scheme, number)
            }
        }
    }

    /// An email address: trimmed, without surrounding `<>` or a `mailto:` prefix, lowercased,
    /// domain in IDNA ASCII form. The local part is otherwise kept: dots and `+` tags are not
    /// removed, since their meaning depends on the provider.
    pub fn email(raw: &str) -> Result<Self, CoreError> {
        let invalid = || CoreError::InvalidIdentifier {
            kind: "email",
            value: cut(raw),
        };
        let mut s = raw.trim();
        s = s.strip_prefix('<').unwrap_or(s);
        s = s.strip_suffix('>').unwrap_or(s);
        if let Some(rest) = strip_prefix_ignore_case(s, "mailto:") {
            s = rest;
        }
        let (local, domain) = s.rsplit_once('@').ok_or_else(invalid)?;
        let local_ok = !local.is_empty()
            && local.len() <= MAX_LOCAL_PART_LEN
            && local
                .chars()
                .all(|c| !c.is_whitespace() && !c.is_control() && !"<>()[],;:@\\\"".contains(c));
        if !local_ok {
            return Err(invalid());
        }
        let domain = normalize_host(domain, false).ok_or_else(invalid)?;
        let value = format!("{}@{domain}", local.to_lowercase());
        if value.len() > MAX_EMAIL_LEN {
            return Err(invalid());
        }
        Ok(Identifier {
            kind: IdentifierKind::Email,
            value: value.into(),
        })
    }

    /// A domain name: the host of a URL or a bare name, without scheme, user, port, path, query or
    /// trailing dot, lowercased, in IDNA ASCII form, with leading `www.` labels removed while two
    /// labels remain, so normalizing again changes nothing. At least two labels of `a-z`, `0-9`
    /// and inner `-`; IP addresses are refused, and so are [`SHARED_HOSTS`] and their subdomains.
    pub fn domain(raw: &str) -> Result<Self, CoreError> {
        let value = normalize_host(raw, true)
            .filter(|h| !is_shared_host(h))
            .ok_or_else(|| CoreError::InvalidIdentifier {
                kind: "domain",
                value: cut(raw),
            })?;
        Ok(Identifier {
            kind: IdentifierKind::Domain,
            value: value.into(),
        })
    }

    /// A digital currency address without its chain: trimmed, without a URI scheme such as
    /// `bitcoincash:`, 20 to 128 ASCII letters and digits. Hex addresses (`0x…`), bech32 addresses
    /// (`bc1…`, `ltc1…` and other known prefixes) and addresses that had a URI scheme are
    /// lowercased, since their encodings ignore case; other encodings such as base58 are kept as
    /// written.
    pub fn crypto(raw: &str) -> Result<Self, CoreError> {
        let mut s = raw.trim();
        let mut fold = false;
        if let Some((scheme, rest)) = s.split_once(':')
            && !scheme.is_empty()
            && scheme.bytes().all(|b| b.is_ascii_alphabetic())
        {
            s = rest;
            fold = true;
        }
        let lower = s.to_ascii_lowercase();
        fold |= lower.starts_with("0x") || BECH32_PREFIXES.iter().any(|p| lower.starts_with(p));
        let valid = (MIN_CRYPTO_LEN..=MAX_CRYPTO_LEN).contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_alphanumeric());
        if !valid {
            return Err(CoreError::InvalidIdentifier {
                kind: "crypto",
                value: cut(raw),
            });
        }
        Ok(Identifier {
            kind: IdentifierKind::Crypto,
            value: if fold { lower.into() } else { s.into() },
        })
    }

    /// A SWIFT/BIC code: uppercase without whitespace; four letters of bank code, two letters of
    /// country, two letters or digits of location and an optional three of branch. An 11-character
    /// code with branch `XXX` is the head office and becomes its 8-character form.
    pub fn bic(raw: &str) -> Result<Self, CoreError> {
        let s: String = raw
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let b = s.as_bytes();
        let valid = (b.len() == 8 || b.len() == 11)
            && b[..6].iter().all(u8::is_ascii_uppercase)
            && b[6..].iter().all(u8::is_ascii_alphanumeric);
        if !valid {
            return Err(CoreError::InvalidIdentifier {
                kind: "bic",
                value: cut(raw),
            });
        }
        let value = if s.ends_with("XXX") && s.len() == 11 {
            &s[..8]
        } else {
            &s
        };
        Ok(Identifier {
            kind: IdentifierKind::Bic,
            value: value.into(),
        })
    }

    /// An IMO ship identification number: an optional `IMO` prefix, then seven digits whose last
    /// is the check digit (the sum of the first six weighted 7 down to 2, modulo 10).
    pub fn imo(raw: &str) -> Result<Self, CoreError> {
        let invalid = || CoreError::InvalidIdentifier {
            kind: "imo",
            value: cut(raw),
        };
        let mut s = raw.trim();
        if let Some(rest) = strip_prefix_ignore_case(s, "imo") {
            s = rest.trim_start_matches(|c: char| c == ':' || c == '.' || c.is_whitespace());
        }
        let d = s.as_bytes();
        if d.len() != 7 || !d.iter().all(u8::is_ascii_digit) {
            return Err(invalid());
        }
        let sum: u32 = d[..6]
            .iter()
            .zip((2..=7).rev())
            .map(|(c, w)| u32::from(c - b'0') * w)
            .sum();
        if sum % 10 != u32::from(d[6] - b'0') {
            return Err(invalid());
        }
        Ok(Identifier {
            kind: IdentifierKind::Imo,
            value: s.into(),
        })
    }

    /// A Legal Entity Identifier: 20 letters and digits, uppercase, whitespace removed, with
    /// valid ISO 7064 MOD 97-10 check digits.
    pub fn lei(raw: &str) -> Result<Self, CoreError> {
        let s: String = raw
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let valid = s.len() == 20 && s.bytes().all(|b| b.is_ascii_alphanumeric()) && {
            let mut rem = 0u32;
            for b in s.bytes() {
                let v = if b.is_ascii_digit() {
                    u32::from(b - b'0')
                } else {
                    u32::from(b - b'A') + 10
                };
                rem = if v >= 10 {
                    (rem * 100 + v) % 97
                } else {
                    (rem * 10 + v) % 97
                };
            }
            rem == 1
        };
        if !valid {
            return Err(CoreError::InvalidIdentifier {
                kind: "lei",
                value: cut(raw),
            });
        }
        Ok(Identifier {
            kind: IdentifierKind::Lei,
            value: s.into(),
        })
    }

    /// A registration number under a scheme, written `scheme:NUMBER`.
    ///
    /// The scheme is a lowercase ISO 3166-1 country code, `-` and 1 to 9 lowercase letters or
    /// digits naming the register, such as `gb-crn` (UK Companies House), `fr-siren`, `ru-ogrn`,
    /// `ru-inn`, or `xx-reg` for a registration number of unknown type in country `xx`. The
    /// number is uppercased with spaces, `-`, `.` and `/` removed, and must be 1 to 32 letters
    /// and digits. Scheme rules: `gb-crn` pads all-digit numbers to 8 digits and wants 8
    /// characters; `fr-siren` wants 9 digits and takes the first 9 of a 14-digit SIRET; `ru-ogrn`
    /// wants 13 or 15 digits; `ru-inn` 10 or 12 digits.
    pub fn registration(scheme: &str, number: &str) -> Result<Self, CoreError> {
        let invalid = || CoreError::InvalidIdentifier {
            kind: "registration",
            value: cut(&format!("{scheme}:{number}")),
        };
        let scheme = scheme.trim().to_ascii_lowercase();
        let scheme_ok = scheme.len() <= MAX_SCHEME_LEN
            && scheme.split_once('-').is_some_and(|(cc, reg)| {
                cc.len() == 2
                    && cc.bytes().all(|b| b.is_ascii_lowercase())
                    && !reg.is_empty()
                    && reg
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            });
        if !scheme_ok {
            return Err(invalid());
        }
        let mut n: String = number
            .chars()
            .filter(|c| !c.is_whitespace() && !"-./".contains(*c))
            .collect::<String>()
            .to_ascii_uppercase();
        if n.is_empty()
            || n.len() > MAX_REGISTRATION_LEN
            || !n.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(invalid());
        }
        let digits = n.bytes().all(|b| b.is_ascii_digit());
        let ok = match scheme.as_str() {
            "gb-crn" => {
                if digits && n.len() < 8 {
                    n = format!("{n:0>8}");
                }
                n.len() == 8
            }
            "fr-siren" => {
                if digits && n.len() == 14 {
                    n.truncate(9);
                }
                digits && n.len() == 9
            }
            "ru-ogrn" => digits && (n.len() == 13 || n.len() == 15),
            "ru-inn" => digits && (n.len() == 10 || n.len() == 12),
            _ => true,
        };
        if !ok {
            return Err(invalid());
        }
        Ok(Identifier {
            kind: IdentifierKind::Registration,
            value: format!("{scheme}:{n}").into(),
        })
    }

    /// The kind.
    pub fn kind(&self) -> IdentifierKind {
        self.kind
    }

    /// The normalized value.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The domain of an email address, or the domain itself; `None` for other kinds.
    pub fn domain_part(&self) -> Option<&str> {
        match self.kind {
            IdentifierKind::Email => self.value.rsplit_once('@').map(|(_, d)| d),
            IdentifierKind::Domain => Some(&self.value),
            _ => None,
        }
    }

    /// The head office form of an 11-character BIC; `None` for 8-character BICs and other kinds.
    pub fn bic_head_office(&self) -> Option<Identifier> {
        (self.kind == IdentifierKind::Bic && self.value.len() == 11).then(|| Identifier {
            kind: IdentifierKind::Bic,
            value: self.value[..8].into(),
        })
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind, self.value)
    }
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .filter(|p| p.eq_ignore_ascii_case(prefix))
        .map(|_| &s[prefix.len()..])
}

fn normalize_host(raw: &str, strip_www: bool) -> Option<String> {
    let mut s = raw.trim();
    if let Some((scheme, rest)) = s.split_once(':')
        && !scheme.is_empty()
        && scheme.bytes().all(|b| b.is_ascii_alphabetic())
        && rest.starts_with('/')
    {
        s = rest.trim_start_matches('/');
    }
    s = s.split(['/', '?', '#']).next().unwrap_or("");
    if let Some((_, host)) = s.rsplit_once('@') {
        s = host;
    }
    if s.starts_with('[') {
        return None;
    }
    if let Some((host, port)) = s.rsplit_once(':')
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        s = host;
    }
    s = s.strip_suffix('.').unwrap_or(s);
    if s.is_empty() {
        return None;
    }
    let mut host = idna::domain_to_ascii(s).ok()?;
    while strip_www && host.starts_with("www.") && host.matches('.').count() >= 2 {
        host.drain(..4);
    }
    let labels: Vec<&str> = host.split('.').collect();
    let valid = host.len() <= MAX_DOMAIN_LEN
        && labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && !labels
            .last()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()));
    valid.then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email(s: &str) -> String {
        Identifier::email(s).unwrap().value().to_string()
    }

    fn domain(s: &str) -> String {
        Identifier::domain(s).unwrap().value().to_string()
    }

    #[test]
    fn emails() {
        assert_eq!(
            email(" Jane.Doe+Orders@Example.COM "),
            "jane.doe+orders@example.com"
        );
        assert_eq!(email("<jane@example.com>"), "jane@example.com");
        assert_eq!(email("MAILTO:jane@example.com"), "jane@example.com");
        assert_eq!(email("info@bücher.example"), "info@xn--bcher-kva.example");
        assert_eq!(
            email("info@mail.www.example.org."),
            "info@mail.www.example.org"
        );
        assert_eq!(email("info@www.example.org"), "info@www.example.org");
        assert_eq!(email("ü@example.org"), "ü@example.org");
        assert_eq!(email("Üser@example.org"), "üser@example.org");
        for bad in [
            "",
            "jane",
            "@example.com",
            "jane@",
            "ja ne@example.com",
            "jane@localhost",
            "jane@1.2.3.4",
        ] {
            assert!(Identifier::email(bad).is_err(), "{bad:?}");
        }
        assert!(Identifier::email(&format!("{}@example.com", "a".repeat(65))).is_err());
    }

    #[test]
    fn domains() {
        assert_eq!(domain("Example.ORG"), "example.org");
        assert_eq!(domain("www.example.org"), "example.org");
        assert_eq!(
            domain("https://user@www.Example.org:8443/path?q=1#x"),
            "example.org"
        );
        assert_eq!(domain("http://shop.example.co.uk/"), "shop.example.co.uk");
        assert_eq!(domain("example.org."), "example.org");
        assert_eq!(domain("https:/www.example.org"), "example.org");
        assert_eq!(domain("example.org:8080/path"), "example.org");
        assert_eq!(domain("www.www.example.org"), "example.org");
        assert_eq!(domain("www.www.example"), "www.example");
        assert_eq!(domain("www.org"), "www.org");
        assert_eq!(domain("пример.example"), "xn--e1afmkfd.example");
        for shared in [
            "https://vk.com/example",
            "t.me",
            "sites.google.com/view/x",
            "m.facebook.com",
            "bank.yandex.ru",
        ] {
            assert!(Identifier::domain(shared).is_err(), "{shared:?}");
        }
        assert_eq!(domain("notvk.com"), "notvk.com");
        assert_eq!(email("someone@gmail.com"), "someone@gmail.com");
        assert!(SHARED_HOSTS.windows(2).all(|w| w[0] < w[1]));
        for bad in [
            "",
            "localhost",
            "192.0.2.1",
            "http://[2001:db8::1]/",
            "-bad.example",
            "a..example",
            "under_score.example",
        ] {
            assert!(Identifier::domain(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn crypto_addresses() {
        let c = |s: &str| Identifier::crypto(s).unwrap().value().to_string();
        assert_eq!(
            c("0xAbCdEf0123456789aBcDeF0123456789AbCdEf01"),
            "0xabcdef0123456789abcdef0123456789abcdef01"
        );
        assert_eq!(
            c("BC1QEXAMPLEEXAMPLEEXAMPLEEXAMPLE0"),
            "bc1qexampleexampleexampleexample0"
        );
        assert_eq!(
            c("1ExampLeBase58AddressKeepsCase"),
            "1ExampLeBase58AddressKeepsCase"
        );
        assert_eq!(
            c("bitcoincash:QPEXAMPLEEXAMPLEEXAMPLEEXAMPLE00"),
            "qpexampleexampleexampleexample00"
        );
        for bad in ["", "short", "0x12345 6789012345678901234", &"a".repeat(129)] {
            assert!(Identifier::crypto(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn bics() {
        let b = |s: &str| Identifier::bic(s).unwrap();
        assert_eq!(b("exam pl2a").value(), "EXAMPL2A");
        assert_eq!(b("EXAMPL2AXXX").value(), "EXAMPL2A");
        let branch = b("EXAMPL2A123");
        assert_eq!(branch.value(), "EXAMPL2A123");
        assert_eq!(branch.bic_head_office().unwrap(), b("EXAMPL2A"));
        assert!(b("EXAMPL2A").bic_head_office().is_none());
        for bad in ["", "EXAMPL2", "EXAMPL2A1", "EXAMP12A", "EXAMPL2A12345"] {
            assert!(Identifier::bic(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn imo_numbers() {
        assert_eq!(Identifier::imo("IMO 1234567").unwrap().value(), "1234567");
        assert_eq!(Identifier::imo("imo:1234567").unwrap().value(), "1234567");
        assert_eq!(Identifier::imo("1234567").unwrap().value(), "1234567");
        assert!(Identifier::imo("ü1234567").is_err());
        for bad in ["1234568", "123456", "IMO 12345670", "12a4567"] {
            assert!(Identifier::imo(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn leis() {
        let valid = "5493001KJTIIGC8Y1R12";
        assert_eq!(
            Identifier::lei(" 5493 001kjtiigc8y1r12").unwrap().value(),
            valid
        );
        for bad in [
            "5493001KJTIIGC8Y1R13",
            "5493001KJTIIGC8Y1R1",
            "",
            "5493001KJTIIGC8Y1R1!",
        ] {
            assert!(Identifier::lei(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn registrations() {
        let r = |s: &str, n: &str| Identifier::registration(s, n).unwrap().value().to_string();
        assert_eq!(r("GB-CRN", "123456"), "gb-crn:00123456");
        assert_eq!(r("gb-crn", "sc 123456"), "gb-crn:SC123456");
        assert_eq!(r("fr-siren", "123 456 789"), "fr-siren:123456789");
        assert_eq!(r("fr-siren", "123 456 789 00012"), "fr-siren:123456789");
        assert_eq!(r("ru-ogrn", "1027700000000"), "ru-ogrn:1027700000000");
        assert_eq!(r("xx-reg", "ab-12/3"), "xx-reg:AB123");
        for (s, n) in [
            ("gb-crn", "SC1234567"),
            ("fr-siren", "12345678"),
            ("ru-inn", "123"),
            ("gb", "1"),
            ("gbr-crn", "1"),
            ("gb-", "1"),
            ("gb-crn", ""),
            ("gb-crn", "ü1"),
        ] {
            assert!(Identifier::registration(s, n).is_err(), "{s}:{n}");
        }
        let parsed = Identifier::parse(IdentifierKind::Registration, "gb-crn:123").unwrap();
        assert_eq!(parsed.to_string(), "registration:gb-crn:00000123");
        assert!(Identifier::parse(IdentifierKind::Registration, "123").is_err());
    }

    #[test]
    fn domain_parts() {
        let e = Identifier::email("jane@example.com").unwrap();
        assert_eq!(e.domain_part(), Some("example.com"));
        let d = Identifier::domain("example.org").unwrap();
        assert_eq!(d.domain_part(), Some("example.org"));
        assert_eq!(Identifier::imo("1234567").unwrap().domain_part(), None);
    }

    #[test]
    fn deserialization_normalizes() {
        let id: Identifier =
            serde_json::from_str(r#"{"kind":"domain","value":"https://WWW.Example.org/"}"#)
                .unwrap();
        assert_eq!(id, Identifier::domain("example.org").unwrap());
        assert!(serde_json::from_str::<Identifier>(r#"{"kind":"imo","value":"1234568"}"#).is_err());
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#"{"kind":"domain","value":"example.org"}"#);
    }

    #[test]
    fn domain_normalization_is_idempotent() {
        let once = Identifier::domain("www.www.example.org").unwrap();
        assert_eq!(Identifier::domain(once.value()).unwrap(), once);
        let json = serde_json::to_string(&once).unwrap();
        assert_eq!(serde_json::from_str::<Identifier>(&json).unwrap(), once);
    }
}
