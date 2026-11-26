/// A `YYYY-MM-DD` date as the number `YYYYMMDD`, if it is a real calendar date.
pub(crate) fn compact(text: &str) -> Option<u32> {
    let (y, m, d) = parts(text)?;
    Some(y * 10_000 + m * 100 + d)
}

/// `YYYYMMDD` back to `YYYY-MM-DD`.
pub(crate) fn text(compact: u32) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        compact / 10_000,
        compact / 100 % 100,
        compact % 100
    )
}

/// Days from 1970-01-01 to a `YYYYMMDD` date.
pub(crate) fn days(compact: u32) -> i64 {
    let (y, m, d) = (
        i64::from(compact / 10_000),
        i64::from(compact / 100 % 100),
        i64::from(compact % 100),
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `months` months before `today`, clamped to the end of a shorter month.
pub(crate) fn months_before(today: &str, months: u32) -> Option<String> {
    let (y, m, d) = parts(today)?;
    let index = (y * 12 + m - 1).checked_sub(months)?;
    let (y, m) = (index / 12, index % 12 + 1);
    if y == 0 {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{:02}", d.min(month_days(y, m))))
}

fn parts(text: &str) -> Option<(u32, u32, u32)> {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let number = |r: std::ops::Range<usize>| -> Option<u32> {
        b[r.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| text[r].parse().ok())?
    };
    let (y, m, d) = (number(0..4)?, number(5..7)?, number(8..10)?);
    (y > 0 && (1..=12).contains(&m) && (1..=month_days(y, m)).contains(&d)).then_some((y, m, d))
}

fn month_days(y: u32, m: u32) -> u32 {
    match m {
        2 if (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(compact("2026-02-28"), Some(20_260_228));
        assert_eq!(compact("2026-02-29"), None);
        assert_eq!(compact("2024-02-29"), Some(20_240_229));
        assert_eq!(compact("2026-13-01"), None);
        assert_eq!(compact("2026-1-01"), None);
        assert_eq!(compact("2026-01-01T00"), None);
        assert_eq!(text(20_260_105), "2026-01-05");
        assert_eq!(days(19_700_101), 0);
        assert_eq!(days(20_260_301) - days(20_260_228), 1);
        assert_eq!(days(20_250_101) - days(20_240_101), 366);
    }

    #[test]
    fn months() {
        assert_eq!(
            months_before("2026-11-23", 18).as_deref(),
            Some("2025-05-23")
        );
        assert_eq!(
            months_before("2026-08-31", 18).as_deref(),
            Some("2025-02-28")
        );
        assert_eq!(
            months_before("2026-01-15", 1).as_deref(),
            Some("2025-12-15")
        );
        assert_eq!(months_before("2026-02-30", 1), None);
        assert_eq!(months_before("today", 18), None);
    }
}
