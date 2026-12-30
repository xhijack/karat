//! Timestamp parsing for the drift check (`ts_tolerance`) and cookie lifetimes.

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
    // f64 is enough for differences in seconds; microsecond precision is not needed here.
    Some(ns as f64 / 1e9)
}

/// `YYYY-MM-DD HH:MM:SS[.ffffff]` or with `T` (the zone is ignored: naive) to seconds.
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

/// HTTP-date `Mon, 14 Dec 2026 06:38:51 GMT` (also the `14-Dec-2026` variant) to seconds.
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

/// Unix seconds now (wall clock of the harness host).
pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Largest time zone offset (seconds) between the site's wall clock and UTC, and the multiple of every zone offset.
const ZONE_MAX: f64 = 14.0 * 3600.0;
const ZONE_STEP: f64 = 900.0;
/// Slack (seconds) at both ends of [`is_within_run`].
const RUN_SLACK: f64 = 2.0;

/// True when the wall clock `x` (read as if it were UTC, [`parse_datetime`]) can fall inside `[start, end]` Unix in
/// some time zone. The site zone need not be known: every zone offset is a multiple of 15 minutes, at most 14
/// hours.
pub fn is_within_run(x: f64, start: f64, end: f64) -> bool {
    let (lo, hi) = (start - RUN_SLACK, end + RUN_SLACK);
    x >= lo - ZONE_MAX && x <= hi + ZONE_MAX && (x - lo).rem_euclid(ZONE_STEP) <= hi - lo
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn run_time_without_zone() {
        let at = |s: &str| parse_datetime(s).unwrap();
        // Run from 12:23:00Z to 12:23:10Z.
        let (start, end) = (at("2026-12-22 12:23:00"), at("2026-12-22 12:23:10"));
        let hit = |s: &str| is_within_run(at(s), start, end);
        // UTC, WIB, India (+5:30), Nepal (+5:45), and New York (-5).
        for s in [
            "12:23:05",
            "19:23:07.471358",
            "17:53:05",
            "18:08:05",
            "07:23:05",
        ] {
            assert!(hit(&format!("2026-12-22 {s}")), "{s}");
        }
        for s in [
            "2026-12-22 19:22:50",
            "2026-12-22 19:23:20",
            "2026-12-07 19:23:05",
            "2026-12-23 19:23:05",
        ] {
            assert!(!hit(s), "{s}");
        }
    }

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
