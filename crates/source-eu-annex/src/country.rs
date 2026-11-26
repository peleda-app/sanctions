use sanctions_core::CountryCode;

const NAMES: &[(&str, &str)] = &[
    ("russian federation", "RU"),
    ("russia", "RU"),
    ("china", "CN"),
    ("hong kong", "HK"),
    ("macao", "MO"),
    ("macau", "MO"),
    ("taiwan", "TW"),
    ("türkiye", "TR"),
    ("turkiye", "TR"),
    ("turkey", "TR"),
    ("iran", "IR"),
    ("united arab emirates", "AE"),
    ("uae", "AE"),
    ("u.a.e", "AE"),
    ("india", "IN"),
    ("kyrgyz republic", "KG"),
    ("kyrgyzstan", "KG"),
    ("uzbekistan", "UZ"),
    ("vietnam", "VN"),
    ("viet nam", "VN"),
    ("kazakhstan", "KZ"),
    ("sri lanka", "LK"),
    ("serbia", "RS"),
    ("thailand", "TH"),
    ("armenia", "AM"),
    ("syria", "SY"),
    ("syrian arab republic", "SY"),
    ("singapore", "SG"),
    ("belarus", "BY"),
    ("ukraine", "UA"),
    ("malaysia", "MY"),
    ("cyprus", "CY"),
    ("tajikistan", "TJ"),
    ("turkmenistan", "TM"),
    ("azerbaijan", "AZ"),
    ("georgia", "GE"),
    ("mongolia", "MN"),
    ("israel", "IL"),
    ("egypt", "EG"),
    ("pakistan", "PK"),
    ("indonesia", "ID"),
    ("philippines", "PH"),
    ("japan", "JP"),
    ("republic of korea", "KR"),
    ("south korea", "KR"),
    ("democratic people's republic of korea", "KP"),
    ("democratic people’s republic of korea", "KP"),
    ("north korea", "KP"),
    ("dprk", "KP"),
    ("myanmar", "MM"),
    ("seychelles", "SC"),
    ("british virgin islands", "VG"),
    ("marshall islands", "MH"),
    ("panama", "PA"),
    ("liechtenstein", "LI"),
    ("switzerland", "CH"),
    ("germany", "DE"),
    ("estonia", "EE"),
    ("latvia", "LV"),
    ("lithuania", "LT"),
    ("poland", "PL"),
    ("finland", "FI"),
    ("bulgaria", "BG"),
    ("slovakia", "SK"),
    ("czech republic", "CZ"),
    ("czechia", "CZ"),
    ("netherlands", "NL"),
    ("united kingdom", "GB"),
    ("united states", "US"),
    ("canada", "CA"),
    ("brazil", "BR"),
    ("south africa", "ZA"),
    ("oman", "OM"),
    ("saudi arabia", "SA"),
    ("qatar", "QA"),
    ("bahrain", "BH"),
    ("kuwait", "KW"),
    ("iraq", "IQ"),
    ("lebanon", "LB"),
    ("jordan", "JO"),
    ("moldova", "MD"),
    ("montenegro", "ME"),
    ("north macedonia", "MK"),
    ("bosnia and herzegovina", "BA"),
    ("albania", "AL"),
    ("austria", "AT"),
    ("france", "FR"),
    ("italy", "IT"),
    ("spain", "ES"),
    ("greece", "GR"),
    ("hungary", "HU"),
    ("romania", "RO"),
    ("slovenia", "SI"),
    ("croatia", "HR"),
    ("belgium", "BE"),
    ("luxembourg", "LU"),
    ("ireland", "IE"),
    ("denmark", "DK"),
    ("sweden", "SE"),
    ("norway", "NO"),
    ("malta", "MT"),
    ("portugal", "PT"),
    ("australia", "AU"),
    ("new zealand", "NZ"),
    ("mexico", "MX"),
];

const CITIES: &[(&str, &str)] = &[
    ("moscow", "RU"),
    ("st. petersburg", "RU"),
    ("st petersburg", "RU"),
    ("saint petersburg", "RU"),
    ("shenzhen", "CN"),
    ("beijing", "CN"),
    ("shanghai", "CN"),
    ("new delhi", "IN"),
];

/// The country an address names: Hong Kong or Macao if mentioned, else the country name that
/// ends last in the address, else a few large cities. `None` when nothing is recognized.
pub(crate) fn of(address: &str) -> Option<CountryCode> {
    let lower = address.to_lowercase();
    let code = if find(&lower, "hong kong").is_some() {
        "HK"
    } else if find(&lower, "macao").is_some() || find(&lower, "macau").is_some() {
        "MO"
    } else {
        best(&lower, NAMES).or_else(|| best(&lower, CITIES))?
    };
    CountryCode::new(code).ok()
}

fn best(lower: &str, table: &[(&str, &'static str)]) -> Option<&'static str> {
    table
        .iter()
        .filter_map(|(name, code)| find(lower, name).map(|end| (end, name.len(), *code)))
        .max_by_key(|(end, len, _)| (*end, *len))
        .map(|(_, _, code)| code)
}

fn find(haystack: &str, needle: &str) -> Option<usize> {
    haystack.rmatch_indices(needle).find_map(|(at, _)| {
        let before = haystack[..at].chars().next_back();
        let after = haystack[at + needle.len()..].chars().next();
        let free = |c: Option<char>| c.is_none_or(|c| !c.is_alphabetic());
        (free(before) && free(after)).then_some(at + needle.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(address: &str) -> Option<String> {
        of(address).map(|c| c.to_string())
    }

    #[test]
    fn finds_countries() {
        assert_eq!(
            code("1 Example Str., Exampletown, Russian Federation").as_deref(),
            Some("RU")
        );
        assert_eq!(
            code("Office 2 Russian Federation266").as_deref(),
            Some("RU")
        );
        assert_eq!(
            code("Unit 1, Example Road, Kowloon, Hong Kong, China").as_deref(),
            Some("HK")
        );
        assert_eq!(
            code("No. 1, Example Road, People’s Republic of China").as_deref(),
            Some("CN")
        );
        assert_eq!(code("Argentina Sq, Tehran, Iran").as_deref(), Some("IR"));
        assert_eq!(
            code("1 Example Street, Singapore 000001").as_deref(),
            Some("SG")
        );
        assert_eq!(
            code("Pyongyang, Democratic People's Republic of Korea").as_deref(),
            Some("KP")
        );
        assert_eq!(
            code("1 Example Ave, Republic of Korea").as_deref(),
            Some("KR")
        );
        assert_eq!(code("Exampleville, Romania").as_deref(), Some("RO"));
        assert_eq!(code("194021 St. Petersburg").as_deref(), Some("RU"));
        assert_eq!(
            code("Example Free Zone, Dubai, U.A.E.").as_deref(),
            Some("AE")
        );
        assert_eq!(code("Nowhere Street 1"), None);
    }
}
