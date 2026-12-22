//! The timestamps a memory carries: written in one fixed form, read in any
//! RFC 3339 form a person may have typed.

/// `YYYY-MM-DDTHH:MM:SS.sssZ`.
pub fn format_utc_millis(epoch_ms: u64) -> String {
    let secs = epoch_ms / 1000;
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let of_day = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60,
        epoch_ms % 1000
    )
}

/// Fraction digits kept past nanoseconds. RFC 3339 sets no limit, and what is
/// kept here goes into a list cursor, which has to stay short.
const MAX_FINER_DIGITS: usize = 32;

/// The instant as nanoseconds since the Unix epoch, then the fraction digits
/// past those with trailing zeros dropped, so that the pair orders as the
/// instants do. Timestamps are ordered by this and never as text: `…00Z` sorts
/// after `…00.500Z` as text (`Z` > `.`), and an offset moves the clock face
/// without moving the instant.
pub fn parse_rfc3339_utc(text: &str) -> Option<(i128, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let number = |from: usize, len: usize| {
        bytes.get(from..from + len)?.iter().try_fold(0i64, |n, &c| {
            c.is_ascii_digit().then(|| n * 10 + i64::from(c - b'0'))
        })
    };
    let (year, month, day) = (number(0, 4)?, number(5, 2)?, number(8, 2)?);
    let (hour, minute, second) = (number(11, 2)?, number(14, 2)?, number(17, 2)?);
    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut at = 19;
    let mut nanos = 0;
    let mut finer = "";
    if bytes[at] == b'.' {
        let digits = bytes[at + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits == 0 {
            return None;
        }
        let whole = digits.min(9);
        nanos = number(at + 1, whole)? * 10i64.pow(9 - whole as u32);
        // Digits are one byte each, so these are character boundaries.
        finer =
            text[at + 1 + whole..at + 1 + digits.min(9 + MAX_FINER_DIGITS)].trim_end_matches('0');
        at += 1 + digits;
    }
    let offset = match bytes.get(at..)? {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let (hours, minutes) = (number(at + 1, 2)?, number(at + 4, 2)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = hours * 3600 + minutes * 60;
            if *sign == b'-' { -seconds } else { seconds }
        }
        _ => return None,
    };
    let seconds =
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset;
    let instant = i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
    Some((instant, finer))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

// Both conversions are Howard Hinnant's, over eras of 400 years starting in March.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instant(text: &str) -> (i128, &str) {
        parse_rfc3339_utc(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn nanos(text: &str) -> i128 {
        instant(text).0
    }

    #[test]
    fn formats_with_a_fixed_width() {
        assert_eq!(format_utc_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_utc_millis(951_827_696_007),
            "2000-02-29T12:34:56.007Z"
        );
        assert_eq!(
            format_utc_millis(1_798_761_599_999),
            "2026-12-31T23:59:59.999Z"
        );
    }

    #[test]
    fn what_is_formatted_parses_back() {
        for ms in [0, 1, 951_827_696_007, 1_798_761_599_999, 4_102_444_800_000] {
            assert_eq!(nanos(&format_utc_millis(ms)), i128::from(ms) * 1_000_000);
        }
    }

    #[test]
    fn orders_by_instant_where_text_would_not() {
        let (whole, half) = ("2026-12-22T10:00:00Z", "2026-12-22T10:00:00.500Z");
        assert!(
            whole > half,
            "the trap: as text the earlier one sorts later"
        );
        assert!(nanos(whole) < nanos(half));
        assert_eq!(nanos("2026-12-22T19:00:00+09:00"), nanos(whole));
        assert_eq!(nanos("2026-12-22T05:30:00-04:30"), nanos(whole));
        assert_eq!(nanos(whole) + 1, nanos("2026-12-22T10:00:00.000000001z"));
    }

    #[test]
    fn a_fraction_finer_than_nanoseconds_still_orders() {
        let ascending = [
            "2026-01-01T00:00:00.123456789Z",
            "2026-01-01T00:00:00.1234567891Z",
            "2026-01-01T00:00:00.12345678912Z",
            "2026-01-01T00:00:00.1234567892Z",
            "2026-01-01T00:00:00.12345679Z",
        ];
        assert!(ascending.map(instant).is_sorted_by(|a, b| a < b));
        assert_eq!(nanos(ascending[1]), nanos(ascending[0]));
        assert_eq!(
            instant("2026-01-01T00:00:00.1234567890000Z"),
            instant(ascending[0])
        );
        let long = format!("2026-01-01T00:00:00.{}Z", "1".repeat(100_000));
        assert_eq!(instant(&long).1.len(), MAX_FINER_DIGITS);
    }

    #[test]
    fn refuses_what_is_not_a_timestamp() {
        for bad in [
            "",
            "2026-12-22",
            "2026-12-22 10:00:00Z",
            "2026-12-22T10:00:00",
            "2026-13-01T10:00:00Z",
            "2026-02-29T10:00:00Z",
            "2026-12-22T24:00:00Z",
            "2026-12-22T10:00:00.Z",
            "2026-12-22T10:00:00.123456789x1Z",
            "2026-12-22T10:00:00+0900",
            "2026-12-22T10:00:00Z ",
            "２０２６-12-22T10:00:00Z",
        ] {
            assert_eq!(parse_rfc3339_utc(bad), None, "{bad:?}");
        }
    }
}
