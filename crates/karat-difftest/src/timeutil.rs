//! Parsing timestamp untuk cek pergeseran (`ts_tolerance`) dan masa berlaku cookie.

use time::{Date, Month, PrimitiveDateTime, Time};

fn num<T: std::str::FromStr>(s: &str) -> Option<T> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn to_unix(date: Date, h: u8, m: u8, s: u8, nanos: u32) -> Option<f64> {
    let t = Time::from_hms_nano(h, m, s, nanos).ok()?;
    let ns = PrimitiveDateTime::new(date, t)
        .assume_utc()
        .unix_timestamp_nanos();
    // f64 cukup untuk selisih detik; presisi mikrodetik tidak dibutuhkan di sini.
    Some(ns as f64 / 1e9)
}

/// `YYYY-MM-DD HH:MM:SS[.ffffff]` atau dengan `T` (zona diabaikan: naive) ke detik.
pub fn parse_datetime(s: &str) -> Option<f64> {
    let s = s.trim_end_matches('Z');
    if s.len() < 19 {
        return None;
    }
    let (date, rest) = s.split_at(10);
    let mut d = date.split('-');
    let (y, mo, da) = (
        num::<i32>(d.next()?)?,
        num::<u8>(d.next()?)?,
        num::<u8>(d.next()?)?,
    );
    let rest = rest.strip_prefix([' ', 'T'])?;
    let (hms, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let mut t = hms.split(':');
    let (h, mi, se) = (
        num::<u8>(t.next()?)?,
        num::<u8>(t.next()?)?,
        num::<u8>(t.next()?)?,
    );
    let nanos = if frac.is_empty() {
        0
    } else {
        let digits: String = frac.chars().take(9).collect();
        let n: u32 = num(&digits)?;
        n * 10u32.pow(9 - u32::try_from(digits.len()).ok()?)
    };
    let date = Date::from_calendar_date(y, Month::try_from(mo).ok()?, da).ok()?;
    to_unix(date, h, mi, se, nanos)
}

/// HTTP-date `Mon, 14 Dec 2026 06:38:51 GMT` (juga varian `14-Dec-2026`) ke detik.
pub fn parse_http_date(s: &str) -> Option<f64> {
    let rest = s.split_once(", ")?.1;
    let rest = rest.strip_suffix(" GMT")?;
    let (date, hms) = rest.rsplit_once(' ')?;
    let parts: Vec<&str> = date.split([' ', '-']).collect();
    let [day, mon, year] = parts.as_slice() else {
        return None;
    };
    let month = match *mon {
        "Jan" => Month::January,
        "Feb" => Month::February,
        "Mar" => Month::March,
        "Apr" => Month::April,
        "May" => Month::May,
        "Jun" => Month::June,
        "Jul" => Month::July,
        "Aug" => Month::August,
        "Sep" => Month::September,
        "Oct" => Month::October,
        "Nov" => Month::November,
        "Dec" => Month::December,
        _ => return None,
    };
    let mut t = hms.split(':');
    let (h, mi, se) = (
        num::<u8>(t.next()?)?,
        num::<u8>(t.next()?)?,
        num::<u8>(t.next()?)?,
    );
    let date = Date::from_calendar_date(num(year)?, month, num(day)?).ok()?;
    to_unix(date, h, mi, se, 0)
}

/// Detik Unix sekarang (jam dinding host harness).
pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn datetime_variants() {
        let a = parse_datetime("2026-12-07 10:59:03.005858").unwrap();
        let b = parse_datetime("2026-12-07 10:59:03").unwrap();
        assert!((a - b - 0.005858).abs() < 1e-6);
        let c = parse_datetime("2026-12-07T03:59:03.005Z").unwrap();
        assert!((a - c - 7.0 * 3600.0 - 0.000858).abs() < 1e-6);
        assert_eq!(parse_datetime("2026-12-07"), None);
        assert_eq!(parse_datetime("2026-13-07 10:00:00"), None);
    }

    #[test]
    fn http_date() {
        let a = parse_http_date("Mon, 14 Dec 2026 06:38:51 GMT").unwrap();
        let b = parse_datetime("2026-12-14 06:38:51").unwrap();
        assert!((a - b).abs() < 1e-9);
        assert!(parse_http_date("Mon, 14-Dec-2026 06:38:51 GMT").is_some());
        assert_eq!(parse_http_date("Mon, 14 Foo 2026 06:38:51 GMT"), None);
    }
}
