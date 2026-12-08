//! Tanggal filter mesin query (FR-DB-3): `utils/data.py:get_timespan_date_range`, `add_to_date` (relativedelta),
//! `get_first_day_of_week`, `get_last_day_of_week`, `get_first_day`, `get_last_day`, `get_quarter_start`,
//! `get_quarter_ending`, `get_year_start`, `get_year_ending`, `convert_type_for_between_filters`, `getdate`,
//! `get_datetime`; `model/db_query.py:get_date_range`, `get_between_date_filter`.
//!
//! "Hari ini" = `getdate()` (zona System Settings, [`super::QueryEnv::today`]); minggu dimulai
//! `first_day_of_the_week` System Settings ([`super::QueryEnv::first_day_of_week`]).
//!
//! Teks tanggal: `getdate` dan `get_datetime` memakai `date.fromisoformat`/`datetime.fromisoformat` (Python 3.14)
//! lalu jatuh ke `dateutil.parser.parse`. Karat mem-port bentuk ISO (`YYYY-MM-DD`, `YYYYMMDD`, tanggal minggu ISO,
//! jam `HH[:MM[:SS[.f]]]` atau ringkas, offset zona) dan menjawab bentuk lain D-4 (STUB S-QUERY-05).

use super::py;
use super::{QueryError, QueryResult};
use karat_core::ExcType;
use serde_json::Value as Json;
use time::{Date, Duration, Month, PrimitiveDateTime, Time, Weekday};

/// Batas bawah dan atas rentang tanggal (`tuple[date, date]`).
pub type DateRange = (Date, Date);

/// `date + relativedelta(days=n)`.
fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(Duration::days(n)).unwrap_or(d)
}

/// `date + relativedelta(months=n)`: tanggal dijepit ke akhir bulan (31 Jan + 1 bulan = 28/29 Feb).
fn add_months(d: Date, n: i32) -> Date {
    let total = d.year() * 12 + i32::from(u8::from(d.month())) - 1 + n;
    let year = total.div_euclid(12);
    let month_index = total.rem_euclid(12) + 1;
    let Some(month) = u8::try_from(month_index)
        .ok()
        .and_then(|m| Month::try_from(m).ok())
    else {
        return d;
    };
    let day = d.day().min(month.length(year));
    Date::from_calendar_date(year, month, day).unwrap_or(d)
}

/// `date + relativedelta(years=n)`: 29 Feb ke tahun bukan kabisat menjadi 28 Feb.
fn add_years(d: Date, n: i32) -> Date {
    add_months(d, n * 12)
}

/// `get_normalized_weekday_index`: Minggu = 0.
fn weekday_index(w: Weekday) -> i64 {
    i64::from(w.number_days_from_sunday())
}

/// `get_first_day_of_week(dt)` dengan awal minggu `start`.
fn first_day_of_week(d: Date, start: Weekday) -> Date {
    let current = weekday_index(d.weekday());
    let start = weekday_index(start);
    let offset = if current >= start {
        current - start
    } else {
        7 - (start - current)
    };
    add_days(d, -offset)
}

/// `get_last_day_of_week(dt)`.
fn last_day_of_week(d: Date, start: Weekday) -> Date {
    add_days(first_day_of_week(d, start), 6)
}

/// `get_first_day(dt)`.
fn first_day(d: Date) -> Date {
    d.replace_day(1).unwrap_or(d)
}

/// `get_last_day(dt)` = `get_first_day(dt, 0, 1) - 1 hari`.
fn last_day(d: Date) -> Date {
    add_days(add_months(first_day(d), 1), -1)
}

/// `get_quarter_start(dt)`.
fn quarter_start(d: Date) -> Date {
    let m = u8::from(d.month());
    let first = ((m - 1) / 3) * 3 + 1;
    Month::try_from(first)
        .ok()
        .and_then(|month| Date::from_calendar_date(d.year(), month, 1).ok())
        .unwrap_or(d)
}

/// `get_quarter_ending(dt)`: akhir kuartal pertama (Mar, Jun, Sep, Des) yang tidak lebih awal dari `dt`.
fn quarter_ending(d: Date) -> Date {
    for m in [Month::March, Month::June, Month::September, Month::December] {
        let Ok(start) = Date::from_calendar_date(d.year(), m, 1) else {
            continue;
        };
        let end = last_day(start);
        if d <= end {
            return end;
        }
    }
    d
}

/// `get_year_start(dt)`.
fn year_start(d: Date) -> Date {
    Date::from_calendar_date(d.year(), Month::January, 1).unwrap_or(d)
}

/// `get_year_ending(dt)`.
fn year_ending(d: Date) -> Date {
    Date::from_calendar_date(d.year(), Month::December, 31).unwrap_or(d)
}

/// `get_timespan_date_range(timespan)`: `None` untuk nilai yang tidak dikenal (peka huruf, juga nilai bukan str).
pub fn get_timespan_date_range(
    timespan: &str,
    today: Date,
    week_start: Weekday,
) -> Option<DateRange> {
    let t = today;
    let w = week_start;
    Some(match timespan {
        "last 7 days" => (add_days(t, -7), t),
        "last 14 days" => (add_days(t, -14), t),
        "last 30 days" => (add_days(t, -30), t),
        "last 90 days" => (add_days(t, -90), t),
        "last week" => {
            let d = add_days(t, -7);
            (first_day_of_week(d, w), last_day_of_week(d, w))
        }
        "last month" => {
            let d = add_months(t, -1);
            (first_day(d), last_day(d))
        }
        "last quarter" => {
            let d = add_months(t, -3);
            (quarter_start(d), quarter_ending(d))
        }
        "last 6 months" => (
            quarter_start(add_months(t, -6)),
            quarter_ending(add_months(t, -3)),
        ),
        "last year" => {
            let d = add_years(t, -1);
            (year_start(d), year_ending(d))
        }
        "yesterday" => {
            let d = add_days(t, -1);
            (d, d)
        }
        "today" => (t, t),
        "tomorrow" => {
            let d = add_days(t, 1);
            (d, d)
        }
        "this week" => (first_day_of_week(t, w), last_day_of_week(t, w)),
        "this month" => (first_day(t), last_day(t)),
        "this quarter" => (quarter_start(t), quarter_ending(t)),
        "this year" => (year_start(t), year_ending(t)),
        "next 7 days" => (t, add_days(t, 7)),
        "next 14 days" => (t, add_days(t, 14)),
        "next 30 days" => (t, add_days(t, 30)),
        "next week" => {
            let d = add_days(t, 7);
            (first_day_of_week(d, w), last_day_of_week(d, w))
        }
        "next month" => {
            let d = add_months(t, 1);
            (first_day(d), last_day(d))
        }
        "next quarter" => {
            let d = add_months(t, 3);
            (quarter_start(d), quarter_ending(d))
        }
        "next 6 months" => (
            quarter_start(add_months(t, 3)),
            quarter_ending(add_months(t, 6)),
        ),
        "next year" => {
            let d = add_years(t, 1);
            (year_start(d), year_ending(d))
        }
        _ => return None,
    })
}

/// `get_date_range(operator, value)` untuk `timespan`, `previous`, `next` (operator sudah huruf kecil). `previous`/
/// `next` memetakan nilai lewat `timespan_map`: nilai di luar peta -> `KeyError` (repr kunci), nilai list ->
/// `TypeError` (tidak hashable).
pub fn get_date_range(
    operator: &str,
    value: &Json,
    today: Date,
    week_start: Weekday,
) -> QueryResult<Option<DateRange>> {
    let timespan = if operator == "timespan" {
        match value {
            Json::String(s) => s.clone(),
            // `match timespan` tidak pernah cocok dengan nilai bukan str.
            _ => return Ok(None),
        }
    } else {
        let period = if operator == "previous" {
            "last"
        } else {
            "next"
        };
        let mapped = match value {
            Json::String(s) => match s.as_str() {
                "1 week" => Some("week"),
                "1 month" => Some("month"),
                "3 months" => Some("quarter"),
                "6 months" => Some("6 months"),
                "1 year" => Some("year"),
                _ => None,
            },
            Json::Array(_) | Json::Object(_) => {
                return Err(QueryError::raise(
                    ExcType::TypeError,
                    format!(
                        "cannot use '{0}' as a dict key (unhashable type: '{0}')",
                        py::type_name(value)
                    ),
                ));
            }
            _ => None,
        };
        let Some(mapped) = mapped else {
            return Err(QueryError::raise(ExcType::KeyError, py::repr(value)));
        };
        format!("{period} {mapped}")
    };
    Ok(get_timespan_date_range(&timespan, today, week_start))
}

/// `date.isoformat()` (`YYYY-MM-DD`), dipakai pypika untuk nilai `date`.
pub fn format_date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

/// `frappe.db.format_datetime(dt)` = `strftime("%Y-%m-%d %H:%M:%S.%f")`.
pub fn format_datetime(dt: PrimitiveDateTime) -> String {
    format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        format_date(dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    )
}

/// Jam awal (`datetime.time()`) atau akhir hari (`datetime.time(23, 59, 59, 999999)`).
pub fn bound_time(end_of_day: bool) -> Time {
    if end_of_day {
        Time::from_hms_micro(23, 59, 59, 999_999).unwrap_or(Time::MIDNIGHT)
    } else {
        Time::MIDNIGHT
    }
}

/// `get_between_date_filter(value, df)` untuk nilai teks: isi teks diabaikan, kedua batas = hari ini. Field
/// Datetime (juga field yang tidak ada di meta: `fieldtype` default `Datetime`) -> awal dan akhir hari; lainnya
/// `YYYY-MM-DD`.
pub fn between_today(datetime_field: bool, today: Date) -> (String, String) {
    if datetime_field {
        (
            format_datetime(PrimitiveDateTime::new(today, bound_time(false))),
            format_datetime(PrimitiveDateTime::new(today, bound_time(true))),
        )
    } else {
        (format_date(today), format_date(today))
    }
}

/// Satu angka berdigit tetap.
fn digits(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// `date.fromisoformat(s)` (Python 3.11+): `YYYY-MM-DD`, `YYYYMMDD`, `YYYY-Www[-D]`, `YYYYWww[D]`.
///
/// Hanya digit dan pemisah ASCII (oracle: `"２０２６-０１-０１"`, `"2026W1é"` ValueError). Teks non-ASCII ditolak
/// sebelum pemotongan per byte di bawah, yang mengandalkan setiap byte adalah satu karakter (RULE2-1/QRY2-6).
pub fn parse_iso_date(s: &str) -> Option<Date> {
    if !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    let year = i32::try_from(digits(s.get(..4)?, 4)?).ok()?;
    let rest = &s[4..];
    let calendar = |m: &str, d: &str| -> Option<Date> {
        let month = Month::try_from(u8::try_from(digits(m, 2)?).ok()?).ok()?;
        let day = u8::try_from(digits(d, 2)?).ok()?;
        Date::from_calendar_date(year, month, day).ok()
    };
    let week = |w: &str, d: Option<&str>| -> Option<Date> {
        let week = u8::try_from(digits(w, 2)?).ok()?;
        let day = match d {
            Some(d) => digits(d, 1)?,
            None => 1,
        };
        let weekday = match day {
            1 => Weekday::Monday,
            2 => Weekday::Tuesday,
            3 => Weekday::Wednesday,
            4 => Weekday::Thursday,
            5 => Weekday::Friday,
            6 => Weekday::Saturday,
            7 => Weekday::Sunday,
            _ => return None,
        };
        Date::from_iso_week_date(year, week, weekday).ok()
    };
    match b.len() {
        10 if b[4] == b'-' && b[7] == b'-' => calendar(&s[5..7], &s[8..10]),
        8 if rest.bytes().all(|c| c.is_ascii_digit()) => calendar(&s[4..6], &s[6..8]),
        8 if rest.starts_with("-W") => week(&s[6..8], None),
        10 if rest.starts_with("-W") && b[8] == b'-' => week(&s[6..8], Some(&s[9..10])),
        7 if rest.starts_with('W') => week(&s[5..7], None),
        8 if rest.starts_with('W') => week(&s[5..7], Some(&s[7..8])),
        _ => None,
    }
}

/// Bagian jam `datetime.fromisoformat`: `HH`, `HH:MM`, `HH:MM:SS`, `HHMM`, `HHMMSS`, pecahan `.`/`,` 1-6 digit,
/// lalu offset zona opsional (`Z`, `±HH[[:]MM[[:]SS[.f]]]`) yang dibuang (`strftime` tidak mencetak zona). Seperti
/// [`parse_iso_date`], hanya ASCII (oracle: `datetime.fromisoformat("2026-01-01 1é1")` ValueError).
fn parse_iso_time(s: &str) -> Option<Time> {
    if !s.is_ascii() {
        return None;
    }
    let (clock, _tz) = match s.find(['+', '-', 'Z']) {
        Some(i) => {
            let tz = &s[i..];
            let ok = tz == "Z" || {
                let t = tz[1..].replace(':', "");
                let (hm, frac) = t.split_once('.').unwrap_or((&t, ""));
                matches!(hm.len(), 2 | 4 | 6)
                    && hm.bytes().all(|c| c.is_ascii_digit())
                    && frac.bytes().all(|c| c.is_ascii_digit())
            };
            if !ok {
                return None;
            }
            (&s[..i], Some(tz))
        }
        None => (s, None),
    };
    let (hms, frac) = match clock.find(['.', ',']) {
        Some(i) => (&clock[..i], Some(&clock[i + 1..])),
        None => (clock, None),
    };
    let parts: Vec<u32> = if hms.contains(':') {
        let p: Vec<&str> = hms.split(':').collect();
        if p.len() > 3 {
            return None;
        }
        p.iter().map(|x| digits(x, 2)).collect::<Option<_>>()?
    } else {
        match hms.len() {
            2 | 4 | 6 => (0..hms.len() / 2)
                .map(|i| digits(&hms[i * 2..i * 2 + 2], 2))
                .collect::<Option<_>>()?,
            _ => return None,
        }
    };
    if frac.is_some() && parts.len() != 3 {
        return None;
    }
    let micro = match frac {
        Some(f) if (1..=6).contains(&f.len()) && f.bytes().all(|c| c.is_ascii_digit()) => {
            f.parse::<u32>().ok()? * 10u32.pow(6 - u32::try_from(f.len()).ok()?)
        }
        Some(_) => return None,
        None => 0,
    };
    let get = |i: usize| parts.get(i).copied().unwrap_or(0);
    Time::from_hms_micro(
        u8::try_from(get(0)).ok()?,
        u8::try_from(get(1)).ok()?,
        u8::try_from(get(2)).ok()?,
        micro,
    )
    .ok()
}

/// `datetime.fromisoformat(s)`: tanggal ISO, satu karakter pemisah (`sep`), lalu jam ISO.
fn parse_iso_datetime_sep(s: &str, sep: impl Fn(char) -> bool) -> Option<PrimitiveDateTime> {
    for (i, c) in s.char_indices() {
        if !sep(c) {
            continue;
        }
        if let (Some(d), Some(t)) = (
            parse_iso_date(&s[..i]),
            parse_iso_time(&s[i + c.len_utf8()..]),
        ) {
            return Some(PrimitiveDateTime::new(d, t));
        }
    }
    None
}

/// Teks tanggal di luar bentuk ISO yang di-port: upstream jatuh ke `dateutil.parser.parse`.
fn non_iso(value: &str) -> QueryError {
    // STUB S-QUERY-05: `dateutil.parser.parse` (format tanggal non-ISO) belum di-port.
    QueryError::unsupported(format!(
        "nilai between {} (format tanggal di luar ISO, dateutil)",
        py::repr_str(value)
    ))
}

/// `convert_type_for_between_filters(value, set_time)` pada nilai hasil JSON. Teks dengan spasi (setelah
/// `strip`) memakai `get_datetime` (jam dipertahankan), teks lain `getdate` (`""` = hari ini) lalu digabung dengan
/// awal/akhir hari. `0001-01-01...`/`0000-00-00...` -> `None`. Nilai bukan teks dikembalikan apa adanya.
pub fn convert_type_for_between_filters(
    value: &Json,
    end_of_day: bool,
    today: Date,
) -> QueryResult<Json> {
    let Json::String(s) = value else {
        return Ok(value.clone());
    };
    let invalid = |x: &str| x.starts_with("0001-01-01") || x.starts_with("0000-00-00");
    let stripped = karat_core::pystr::py_strip(s);
    let dt = if stripped.contains(' ') {
        // `get_datetime(value)`: `datetime.fromisoformat` (pemisah satu karakter apa pun); spasi tepi membuat
        // fromisoformat gagal lalu dateutil mengurai teks yang sama.
        if invalid(s) {
            return Ok(Json::Null);
        }
        let parsed = parse_iso_datetime_sep(s, |_| true)
            .or_else(|| parse_iso_datetime_sep(stripped, |c| c == ' ' || c == 'T'));
        parsed.ok_or_else(|| non_iso(s))?
    } else {
        // `getdate(value)`: kosong = hari ini; `date.fromisoformat`, lalu dateutil (`T<jam>` diterima, jamnya
        // dibuang oleh `.date()`).
        if s.is_empty() {
            PrimitiveDateTime::new(today, bound_time(end_of_day))
        } else if invalid(s) {
            return Ok(Json::Null);
        } else {
            let d = parse_iso_date(stripped)
                .or_else(|| parse_iso_datetime_sep(stripped, |c| c == 'T').map(|dt| dt.date()))
                .ok_or_else(|| non_iso(s))?;
            PrimitiveDateTime::new(d, bound_time(end_of_day))
        }
    };
    Ok(Json::String(format_datetime(dt)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::date;

    fn r(t: &str, today: Date, w: Weekday) -> Option<(String, String)> {
        get_timespan_date_range(t, today, w).map(|(a, b)| (format_date(a), format_date(b)))
    }

    fn s(a: &str, b: &str) -> Option<(String, String)> {
        Some((a.to_owned(), b.to_owned()))
    }

    /// Nilai oracle 7 Des 2026 (docs/m2/query.md 2.4.2, minggu mulai Minggu).
    #[test]
    fn timespan_seperti_oracle() {
        let t = date!(2026 - 12 - 07);
        let w = Weekday::Sunday;
        assert_eq!(r("last week", t, w), s("2026-11-29", "2026-12-05"));
        assert_eq!(r("last month", t, w), s("2026-11-01", "2026-11-30"));
        assert_eq!(r("last quarter", t, w), s("2026-07-01", "2026-09-30"));
        assert_eq!(r("last 6 months", t, w), s("2026-04-01", "2026-09-30"));
        assert_eq!(r("last year", t, w), s("2025-01-01", "2025-12-31"));
        assert_eq!(r("this week", t, w), s("2026-12-06", "2026-12-12"));
        assert_eq!(r("next 6 months", t, w), s("2027-01-01", "2027-06-30"));
        assert_eq!(r("next year", t, w), s("2027-01-01", "2027-12-31"));
        assert_eq!(r("last 7 days", t, w), s("2026-11-30", "2026-12-07"));
        assert_eq!(r("next 30 days", t, w), s("2026-12-07", "2027-01-06"));
        assert_eq!(r("yesterday", t, w), s("2026-12-06", "2026-12-06"));
        assert_eq!(r("this quarter", t, w), s("2026-10-01", "2026-12-31"));
        assert_eq!(r("next quarter", t, w), s("2027-01-01", "2027-03-31"));
        assert_eq!(r("next month", t, w), s("2027-01-01", "2027-01-31"));
        assert_eq!(r("Today", t, w), None);
        // Minggu mulai Senin: 7 Des 2026 hari Senin.
        assert_eq!(
            r("this week", t, Weekday::Monday),
            s("2026-12-07", "2026-12-13")
        );
        assert_eq!(
            r("last week", date!(2026 - 12 - 06), Weekday::Monday),
            s("2026-11-23", "2026-11-29")
        );
    }

    /// `relativedelta` menjepit tanggal ke akhir bulan; kabisat.
    #[test]
    fn akhir_bulan_dan_kabisat() {
        assert_eq!(
            r("last month", date!(2026 - 03 - 31), Weekday::Sunday),
            s("2026-02-01", "2026-02-28")
        );
        assert_eq!(
            r("last year", date!(2024 - 02 - 29), Weekday::Sunday),
            s("2023-01-01", "2023-12-31")
        );
        assert_eq!(add_years(date!(2024 - 02 - 29), 1), date!(2025 - 02 - 28));
        assert_eq!(add_months(date!(2026 - 01 - 31), 1), date!(2026 - 02 - 28));
        assert_eq!(
            add_months(date!(2026 - 01 - 15), -13),
            date!(2024 - 12 - 15)
        );
        assert_eq!(
            r("last quarter", date!(2026 - 05 - 31), Weekday::Sunday),
            s("2026-01-01", "2026-03-31")
        );
    }

    #[test]
    fn previous_next_dan_error() {
        let t = date!(2026 - 12 - 08);
        let w = Weekday::Sunday;
        let ok = get_date_range("previous", &json!("1 week"), t, w).unwrap();
        assert_eq!(ok, Some((date!(2026 - 11 - 29), date!(2026 - 12 - 05))));
        assert!(matches!(
            get_date_range("next", &json!("2 weeks"), t, w),
            Err(QueryError::Raise { exc: ExcType::KeyError, message }) if message == "'2 weeks'"
        ));
        assert!(matches!(
            get_date_range("next", &json!(5), t, w),
            Err(QueryError::Raise { exc: ExcType::KeyError, message }) if message == "5"
        ));
        assert!(matches!(
            get_date_range("next", &json!(null), t, w),
            Err(QueryError::Raise { exc: ExcType::KeyError, message }) if message == "None"
        ));
        assert!(matches!(
            get_date_range("next", &json!(["1 week"]), t, w),
            Err(QueryError::Raise { exc: ExcType::TypeError, message })
                if message == "cannot use 'list' as a dict key (unhashable type: 'list')"
        ));
        assert_eq!(
            get_date_range("timespan", &json!(["today"]), t, w).unwrap(),
            None
        );
    }

    #[test]
    fn between_seperti_oracle() {
        let t = date!(2026 - 12 - 08);
        let c = |v: Json, end: bool| convert_type_for_between_filters(&v, end, t).unwrap();
        assert_eq!(
            c(json!("2026-12-01"), false),
            json!("2026-12-01 00:00:00.000000")
        );
        assert_eq!(
            c(json!("2026-12-07 10:00"), true),
            json!("2026-12-07 10:00:00.000000")
        );
        assert_eq!(c(json!(""), false), json!("2026-12-08 00:00:00.000000"));
        assert_eq!(c(json!(""), true), json!("2026-12-08 23:59:59.999999"));
        assert_eq!(c(json!("0001-01-01"), false), json!(null));
        assert_eq!(c(json!(5), false), json!(5));
        assert_eq!(c(json!(true), false), json!(true));
        assert_eq!(
            c(json!("20261201"), false),
            json!("2026-12-01 00:00:00.000000")
        );
        assert_eq!(
            c(json!("2026-W49-1"), true),
            json!("2026-11-30 23:59:59.999999")
        );
        assert_eq!(
            c(json!("2026-12-01T10:00:00"), false),
            json!("2026-12-01 00:00:00.000000")
        );
        assert_eq!(
            c(json!("2026-12-07 10:00:00+07:00"), true),
            json!("2026-12-07 10:00:00.000000")
        );
        assert_eq!(
            c(json!(" 2026-12-01 "), false),
            json!("2026-12-01 00:00:00.000000")
        );
        assert_eq!(
            c(json!("2026-12-07 10"), true),
            json!("2026-12-07 10:00:00.000000")
        );
        assert_eq!(
            c(json!("2026-12-07 10:00:00.5"), true),
            json!("2026-12-07 10:00:00.500000")
        );
        assert!(matches!(
            convert_type_for_between_filters(&json!("Dec 7 2026"), false, t),
            Err(QueryError::Unsupported(_))
        ));
        assert!(matches!(
            convert_type_for_between_filters(&json!("01-12-2026"), false, t),
            Err(QueryError::Unsupported(_))
        ));
        assert_eq!(
            between_today(true, t),
            (
                "2026-12-08 00:00:00.000000".to_owned(),
                "2026-12-08 23:59:59.999999".to_owned()
            )
        );
        assert_eq!(
            between_today(false, t),
            ("2026-12-08".to_owned(), "2026-12-08".to_owned())
        );
    }

    /// RULE2-1/QRY2-6: teks non-ASCII tidak boleh membuat pemotongan per byte panik. `date.fromisoformat` dan bagian
    /// jam `datetime.fromisoformat` hanya menerima digit dan pemisah ASCII (oracle Python 3.14: `"2026W1é"`,
    /// `"2026W€"`, `"２０２６-０１-０１"` ValueError), jadi teks itu jatuh ke dateutil (D-4 STUB S-QUERY-05).
    #[test]
    fn non_ascii_tidak_panik() {
        let t = date!(2026 - 12 - 08);
        for s in [
            "2026W1é",
            "2026W€",
            "２０２６-０１-０１",
            "٢٠٢٦-١٢-٠١",
            "2026-W€",
            "2026é12-01",
        ] {
            assert_eq!(parse_iso_date(s), None, "{s}");
        }
        // SEC2-1 (duplikat RULE2-1/QRY2-6): "(é)" dicoba sebagai jam saat `T` di "2024-01-01 NT(é)" menjadi pemisah.
        for s in ["1é1", "é", "1€", "10:é0", "10:00+0é", "10:00.é", "(é)"] {
            assert_eq!(parse_iso_time(s), None, "{s}");
        }
        for s in [
            "2026W1é",
            "2026W€",
            "2026-01-01 1é1",
            "2026W1é 10:00",
            "2026W€T10:00",
            "2024W1é",
            "2024-01-01 1é1",
            "2024-01-01 NT(é)",
        ] {
            assert!(
                matches!(
                    convert_type_for_between_filters(&json!(s), false, t),
                    Err(QueryError::Unsupported(_))
                ),
                "{s}"
            );
        }
        // Pemisah tanggal-jam boleh karakter apa pun, juga non-ASCII (oracle: `datetime.fromisoformat(
        // "2026-01-01é10:00")` = 2026-01-01 10:00).
        assert_eq!(
            parse_iso_datetime_sep("2026-01-01é10:00", |_| true),
            Some(PrimitiveDateTime::new(
                date!(2026 - 01 - 01),
                Time::from_hms(10, 0, 0).unwrap()
            ))
        );
    }
}
