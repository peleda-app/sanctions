use crate::{CoreError, Identifier};

/// Which national register a published number belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Register {
    /// A company or business register (OGRN, Companies House, SIREN, Handelsregister).
    Company,
    /// A tax register (INN, VAT, TIN).
    Tax,
}

/// Turns a number a publisher labels with a country and a register into a registration
/// identifier. Known schemes (`ru-ogrn`, `ru-inn`, `gb-crn`, `fr-siren`) are checked and
/// normalized; anything else becomes `<cc>-reg` or `<cc>-tax`. A trailing `(note)`, a leading
/// `Label:` and a country prefix on tax numbers are dropped. Fails only when the country code
/// or the number cannot form an identifier.
pub fn registration_in(
    country: &str,
    register: Register,
    raw: &str,
) -> Result<Identifier, CoreError> {
    let cc = country.trim().to_ascii_lowercase();
    let mut number = clean(raw);
    if register == Register::Tax
        && let Some(rest) = number.strip_prefix(cc.to_ascii_uppercase().as_str())
        && rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
    {
        number = rest.trim_start();
    }
    let compact: String = number
        .chars()
        .filter(|c| !c.is_whitespace() && !"-./".contains(*c))
        .collect();
    let digits = !compact.is_empty() && compact.bytes().all(|b| b.is_ascii_digit());
    let scheme = match (cc.as_str(), register) {
        ("ru", Register::Company) if digits && matches!(compact.len(), 13 | 15) => {
            "ru-ogrn".to_string()
        }
        ("ru", Register::Tax) if digits && matches!(compact.len(), 10 | 12) => "ru-inn".to_string(),
        ("fr", Register::Company) if digits && matches!(compact.len(), 9 | 14) => {
            "fr-siren".to_string()
        }
        ("ru", _) => match russian_number(number) {
            Some(id) => return Ok(id),
            None if register == Register::Company => "ru-reg".to_string(),
            None => "ru-tax".to_string(),
        },
        ("gb", Register::Company) => match Identifier::registration("gb-crn", number) {
            Ok(id) => return Ok(id),
            Err(_) => "gb-reg".to_string(),
        },
        (_, Register::Company) => format!("{cc}-reg"),
        (_, Register::Tax) => format!("{cc}-tax"),
    };
    Identifier::registration(&scheme, number)
}

fn clean(raw: &str) -> &str {
    let mut number = raw.trim();
    if number.ends_with(')')
        && let Some(open) = number.rfind('(')
        && open > 0
    {
        number = number[..open].trim_end();
    }
    if let Some((label, rest)) = number.split_once(':')
        && !label.is_empty()
        && label.chars().all(|c| c.is_alphabetic() || c == ' ')
    {
        number = rest.trim_start();
    }
    number
}

/// Reads an unlabelled Russian number by its check digits: an OGRN (13 or 15 digits) or an INN
/// (10 or 12 digits). Returns `None` when no check digit matches.
pub fn russian_number(raw: &str) -> Option<Identifier> {
    let compact: String = clean(raw)
        .chars()
        .filter(|c| !c.is_whitespace() && !"-./".contains(*c))
        .collect();
    let d: Vec<u64> = compact
        .bytes()
        .map(|b| b.is_ascii_digit().then(|| u64::from(b - b'0')))
        .collect::<Option<_>>()?;
    let scheme = if ogrn_ok(&d) {
        "ru-ogrn"
    } else if inn_ok(&d) {
        "ru-inn"
    } else {
        return None;
    };
    Identifier::registration(scheme, &compact).ok()
}

fn ogrn_ok(d: &[u64]) -> bool {
    let modulus = match d.len() {
        13 => 11,
        15 => 13,
        _ => return false,
    };
    let (body, check) = d.split_at(d.len() - 1);
    let rem = body.iter().fold(0u64, |acc, x| (acc * 10 + x) % modulus);
    rem % 10 == check[0]
}

fn inn_ok(d: &[u64]) -> bool {
    let digit = |weights: &[u64]| weights.iter().zip(d).map(|(w, x)| w * x).sum::<u64>() % 11 % 10;
    match d.len() {
        10 => digit(&[2, 4, 10, 3, 5, 9, 4, 6, 8]) == d[9],
        12 => {
            digit(&[7, 2, 4, 10, 3, 5, 9, 4, 6, 8]) == d[10]
                && digit(&[3, 7, 2, 4, 10, 3, 5, 9, 4, 6, 8]) == d[11]
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(cc: &str, register: Register, raw: &str) -> String {
        registration_in(cc, register, raw)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| "invalid".into())
    }

    #[test]
    fn schemes_by_country() {
        use Register::{Company, Tax};
        assert_eq!(
            reg("RU", Company, "1020000000001"),
            "registration:ru-ogrn:1020000000001"
        );
        assert_eq!(
            reg("RU", Company, "02000001"),
            "registration:ru-reg:02000001"
        );
        assert_eq!(
            reg("RU", Tax, "7700000001"),
            "registration:ru-inn:7700000001"
        );
        assert_eq!(reg("RU", Tax, "77000001"), "registration:ru-tax:77000001");
        assert_eq!(
            reg("RU", Tax, "1020000000008"),
            "registration:ru-ogrn:1020000000008"
        );
        assert_eq!(
            reg("RU", Company, "7700000009"),
            "registration:ru-inn:7700000009"
        );
        assert_eq!(
            reg("RU", Company, "7700000001"),
            "registration:ru-reg:7700000001"
        );
        assert_eq!(reg("GB", Company, "123456"), "registration:gb-crn:00123456");
        assert_eq!(
            reg("GB", Company, "SC12345678"),
            "registration:gb-reg:SC12345678"
        );
        assert_eq!(
            reg("FR", Company, "123 456 789 00012"),
            "registration:fr-siren:123456789"
        );
        assert_eq!(
            reg("FR", Company, "RCS B 123"),
            "registration:fr-reg:RCSB123"
        );
        assert_eq!(reg("XA", Tax, "XA 123-45"), "registration:xa-tax:12345");
        assert_eq!(
            reg("XA", Company, "HRB 1234 (Example)"),
            "registration:xa-reg:HRB1234"
        );
        assert_eq!(
            reg("XA", Company, "CUD: A2020"),
            "registration:xa-reg:A2020"
        );
        assert_eq!(reg("00", Company, "1234"), "invalid");
        assert_eq!(reg("XA", Company, "#1"), "invalid");
    }

    #[test]
    fn russian_checksums() {
        let ids = |raw: &str| russian_number(raw).map(|id| id.to_string());
        assert_eq!(
            ids("1020000000008").as_deref(),
            Some("registration:ru-ogrn:1020000000008")
        );
        assert_eq!(
            ids("302000000000002").as_deref(),
            Some("registration:ru-ogrn:302000000000002")
        );
        assert_eq!(
            ids("7700000009").as_deref(),
            Some("registration:ru-inn:7700000009")
        );
        assert_eq!(
            ids("770000000082").as_deref(),
            Some("registration:ru-inn:770000000082")
        );
        assert_eq!(ids("1020000000001"), None);
        assert_eq!(ids("7700000001"), None);
        assert_eq!(
            ids("7700000009 (Russia)").as_deref(),
            Some("registration:ru-inn:7700000009")
        );
        assert_eq!(ids("12345"), None);
        assert_eq!(ids("77A0000001"), None);
    }
}
