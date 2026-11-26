use sanctions_core::{CountryCode, Identifier};

const OGRN: &[&str] = &["ogrn", "ogrnip", "огрн", "огрнип"];
const INN: &[&str] = &["inn", "инн"];
const TAX: &[&str] = &["tin", "tax", "taxpayer"];
const RUSSIA: &[&str] = &["russia", "russian", "rf", "рф"];
const NEUTRAL: &[&str] = &[
    "russia",
    "russian",
    "rf",
    "рф",
    "registration",
    "number",
    "no",
    "state",
    "business",
];
const FOREIGN: &[&str] = &[
    "armenia",
    "belarus",
    "belarusian",
    "bin",
    "china",
    "georgia",
    "india",
    "iran",
    "kazakhstan",
    "kyrgyz",
    "kyrgyzstan",
    "thai",
    "turkey",
    "ukraine",
    "unp",
    "uzbekistan",
    "vat",
    "унн",
];

pub(crate) fn business_numbers(
    raw: &str,
    countries: &[CountryCode],
    out: &mut Vec<Identifier>,
    skipped: &mut u64,
    cap: usize,
) {
    let russian_entry = countries.iter().any(|c| c.as_str() == "RU");
    let british_entry = countries.iter().any(|c| c.as_str() == "GB");
    let mut words: Vec<String> = Vec::new();
    for token in raw.split(|c: char| !c.is_alphanumeric()) {
        if token.is_empty() {
            continue;
        }
        if !token.bytes().any(|b| b.is_ascii_digit()) {
            words.push(token.to_lowercase());
            continue;
        }
        let label = std::mem::take(&mut words);
        let has = |set: &[&str]| label.iter().any(|w| set.contains(&w.as_str()));
        let foreign = has(FOREIGN);
        let russian = russian_entry || has(RUSSIA);
        let digits = token.bytes().all(|b| b.is_ascii_digit());
        let parsed = if token.len() == 20
            && let Ok(id) = Identifier::lei(token)
        {
            Some(Ok(id))
        } else if has(OGRN) {
            Some(Identifier::registration("ru-ogrn", token))
        } else if russian
            && !foreign
            && (has(INN) || (has(TAX) && digits && matches!(token.len(), 10 | 12)))
        {
            Some(Identifier::registration("ru-inn", token))
        } else if british(&label, british_entry) && !foreign {
            Some(Identifier::registration("gb-crn", token))
        } else if has(&["uscc"]) || ["unified", "social", "credit"].iter().all(|w| has(&[*w])) {
            Some(Identifier::registration("cn-reg", token))
        } else if russian && digits && label.iter().all(|w| NEUTRAL.contains(&w.as_str())) {
            sanctions_core::russian_number(token).map(Ok)
        } else {
            None
        };
        match parsed {
            Some(Ok(id)) if out.len() < cap => out.push(id),
            Some(Ok(_)) | None => {}
            Some(Err(_)) => *skipped += 1,
        }
    }
}

fn british(label: &[String], british_entry: bool) -> bool {
    let has = |w: &str| label.iter().any(|l| l == w);
    (has("uk") && has("company"))
        || ((has("company") || has("companies")) && has("house"))
        || (british_entry && (has("crn") || (has("company") && has("number"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(raw: &str, countries: &[&str]) -> (Vec<String>, u64) {
        let countries: Vec<_> = countries
            .iter()
            .map(|c| CountryCode::new(c).unwrap())
            .collect();
        let mut out = Vec::new();
        let mut skipped = 0;
        business_numbers(raw, &countries, &mut out, &mut skipped, 1_000);
        (out.iter().map(Identifier::to_string).collect(), skipped)
    }

    #[test]
    fn labelled_russian_numbers() {
        assert_eq!(
            read(
                "INN - 7700000009 OGRN - 1020000000008 KPP - 770001001",
                &["RU"]
            ),
            (
                vec![
                    "registration:ru-inn:7700000009".into(),
                    "registration:ru-ogrn:1020000000008".into()
                ],
                0
            )
        );
        assert_eq!(
            read("Russia TIN: 770000000082", &[]),
            (vec!["registration:ru-inn:770000000082".into()], 0)
        );
        assert_eq!(read("OGRN: 12345", &["RU"]), (vec![], 1));
        assert_eq!(read("INN: 123456789", &["XA"]), (vec![], 0));
        assert_eq!(read("Kyrgyzstan INN: 12345678901234", &["RU"]), (vec![], 0));
        assert_eq!(read("Tax ID: 12345678", &["RU"]), (vec![], 0));
    }

    #[test]
    fn unlabelled_numbers_need_check_digits_and_russia() {
        assert_eq!(
            read("1020000000008", &["RU"]),
            (vec!["registration:ru-ogrn:1020000000008".into()], 0)
        );
        assert_eq!(
            read("Business registration number: 7700000009", &["RU"]),
            (vec!["registration:ru-inn:7700000009".into()], 0)
        );
        assert_eq!(read("1020000000001", &["RU"]), (vec![], 0));
        assert_eq!(read("1020000000008", &["XA"]), (vec![], 0));
        assert_eq!(read("BIK: 1020000000008", &["RU"]), (vec![], 0));
    }

    #[test]
    fn other_schemes() {
        assert_eq!(
            read("UK Company no. 123456", &[]),
            (vec!["registration:gb-crn:00123456".into()], 0)
        );
        assert_eq!(
            read("CRN: 01234567", &["GB"]),
            (vec!["registration:gb-crn:01234567".into()], 0)
        );
        assert_eq!(read("CRN: 01234567", &["XA"]), (vec![], 0));
        assert_eq!(
            read("USCC: 91000000EXAMPLE001", &[]),
            (vec!["registration:cn-reg:91000000EXAMPLE001".into()], 0)
        );
        assert_eq!(
            read("Legal Entity Identifier: example0000000000281 · 12345", &[]),
            (vec!["lei:EXAMPLE0000000000281".into()], 0)
        );
        assert_eq!(read("SWIFT/BIC - EXAMPL2A", &["RU"]), (vec![], 0));
    }
}
