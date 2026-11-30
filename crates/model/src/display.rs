//! Figures and dates as the cards write them, the same in every crate that
//! shows them.

/// "2,542".
pub fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// "3 releases", "1 release", "2 people".
pub fn plural(n: u32, word: &str) -> String {
    let count = thousands(n);
    match (n, word) {
        (1, _) => format!("{count} {word}"),
        (_, "person") => format!("{count} people"),
        _ => format!("{count} {word}s"),
    }
}

/// The UTC calendar date of unix seconds: (year, month 1-12, day 1-31).
pub fn civil(t: i64) -> (i64, u32, u32) {
    // Howard Hinnant's days-to-civil
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + i64::from(m <= 2),
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// Unix seconds at the start of a year, UTC.
pub fn year_start(y: i64) -> i64 {
    let y = y - 1;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    // March-based day of year of January 1st
    let doy = 306;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * 86_400
}

pub fn year(t: i64) -> i64 {
    civil(t).0
}

/// "02/22".
pub fn month_year_short(t: i64) -> String {
    let (y, m, _) = civil(t);
    format!("{m:02}/{:02}", y.rem_euclid(100))
}

/// "Feb 2022".
pub fn month_year(t: i64) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, _) = civil(t);
    format!(
        "{} {y}",
        NAMES
            .get((m as usize).saturating_sub(1))
            .copied()
            .unwrap_or("")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_figures_and_dates() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(2542), "2,542");
        assert_eq!(thousands(1_000_000), "1,000,000");
        assert_eq!(plural(1, "release"), "1 release");
        assert_eq!(plural(1200, "commit"), "1,200 commits");
        assert_eq!(plural(112, "person"), "112 people");
        assert_eq!(plural(1, "person"), "1 person");
        assert_eq!(civil(1_643_718_896), (2022, 2, 1));
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(month_year_short(1_643_718_896), "02/22");
        assert_eq!(month_year(1_643_718_896), "Feb 2022");
        for y in [1970, 2000, 2022, 2024, 2100] {
            assert_eq!(civil(year_start(y)), (y, 1, 1), "{y}");
            assert_eq!(civil(year_start(y) - 1).0, y - 1);
        }
    }
}
