//! Tanggal filter mesin query (FR-DB-3): `utils/data.py:get_timespan_date_range`, `add_to_date` (relativedelta),
//! `get_first_day_of_week`, `get_last_day_of_week`, `get_first_day`, `get_last_day`, `get_quarter_start`,
//! `get_quarter_ending`, `get_year_start`, `get_year_ending`, `convert_type_for_between_filters`, `getdate`,
//! `get_datetime`; `model/db_query.py:get_date_range`, `get_between_date_filter`.
//!
//! "Hari ini" = `getdate()` (zona System Settings, [`super::QueryEnv::today`]); minggu dimulai
//! `first_day_of_the_week` System Settings ([`super::QueryEnv::first_day_of_week`]).
//!
//! Teks tanggal: `getdate` dan `get_datetime` memakai `date.fromisoformat`/`datetime.fromisoformat` (Python 3.14)
//! lalu jatuh ke `dateutil.parser.parse` ([`karat_core::dateutil`]).

use super::py;
use super::{QueryError, QueryResult};
use karat_core::ExcType;
use karat_core::dateutil::{ParseEnv, data};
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

/// `date.fromisoformat(s)` CPython 3.14 ([`karat_core::dateutil::iso::date_fromisoformat`]): `YYYY-MM-DD`,
/// `YYYYMMDD`, `YYYY-Www[-D]`, `YYYYWww[D]` pada 7, 8, atau 10 byte UTF-8 (teks non-ASCII gagal per byte, oracle:
/// `"２０２６-０１-０１"`, `"2026W1é"` ValueError; RULE2-1/QRY2-6).
pub fn parse_iso_date(s: &str) -> Option<Date> {
    karat_core::dateutil::iso::date_fromisoformat(s)
}

/// `convert_type_for_between_filters(value, set_time)` pada nilai hasil JSON dengan jam proses
/// ([`ParseEnv::process`]: `default` `dateutil.parser.parse` = hari ini waktu lokal proses oracle, UTC). Lihat
/// [`convert_type_for_between_filters_env`].
pub fn convert_type_for_between_filters(
    value: &Json,
    end_of_day: bool,
    today: Date,
) -> QueryResult<Json> {
    convert_type_for_between_filters_env(value, end_of_day, today, &ParseEnv::process())
}

/// `convert_type_for_between_filters(value, set_time)` (`utils/data.py`): teks dengan spasi (setelah `strip`)
/// memakai `get_datetime` (jam dipertahankan, `ParserError` 500 lolos), teks lain `getdate` (`""` = hari ini; teks
/// rusak `ValidationError` 417 "... is not a valid date string.") lalu digabung dengan awal/akhir hari
/// ([`karat_core::dateutil::data::convert_type_for_between_filters`]). `0001-01-01...`/`0000-00-00...` -> `None`.
/// Nilai bukan teks dikembalikan apa adanya. Hasil datetime diformat `frappe.db.format_datetime` (`strftime` tanpa
/// zona: offset datetime ber-zona dibuang).
pub fn convert_type_for_between_filters_env(
    value: &Json,
    end_of_day: bool,
    today: Date,
    env: &ParseEnv,
) -> QueryResult<Json> {
    let Json::String(s) = value else {
        return Ok(value.clone());
    };
    let parsed = data::convert_type_for_between_filters(s, bound_time(end_of_day), today, env)?;
    Ok(parsed.map_or(Json::Null, |p| Json::String(format_datetime(p.naive))))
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

    /// Lingkungan proses oracle pada `today` (UTC).
    fn env(t: Date) -> ParseEnv {
        ParseEnv {
            default: PrimitiveDateTime::new(t, Time::MIDNIGHT),
            current_year: t.year(),
        }
    }

    #[test]
    fn between_seperti_oracle() {
        let t = date!(2026 - 12 - 08);
        let conv = |v: Json, end: bool| convert_type_for_between_filters_env(&v, end, t, &env(t));
        let c = |v: Json, end: bool| conv(v, end).unwrap();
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
        // `dateutil` (dulu D-4 S-QUERY-05): berspasi -> `get_datetime` (jam tidak diperluas ke akhir hari),
        // `01-12-2026` = 12 Januari 2026 (`dayfirst` False), `date.fromisoformat` tidak memeriksa sisa teks.
        assert_eq!(
            c(json!("Dec 7 2026"), true),
            json!("2026-12-07 00:00:00.000000")
        );
        assert_eq!(
            c(json!("01-12-2026"), false),
            json!("2026-01-12 00:00:00.000000")
        );
        assert_eq!(
            c(json!("20261207xx"), true),
            json!("2026-12-07 23:59:59.999999")
        );
        assert_eq!(
            c(json!("Dec 7"), false),
            json!("2026-12-07 00:00:00.000000")
        );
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
    /// `"2026W€"`, `"２０２６-０１-０１"` ValueError), jadi teks itu jatuh ke dateutil: tanpa spasi `getdate`
    /// (`ValidationError` 417), berspasi `get_datetime` (`ParserError` 500), seperti skenario
    /// `read/filter_shape/between_non_ascii`.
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
        let exc = |s: &str| match convert_type_for_between_filters_env(&json!(s), false, t, &env(t))
        {
            Err(QueryError::Frappe(e)) => Some((e.exc, e.message)),
            _ => None,
        };
        for s in ["2026W1é", "2026W€", "2024W1é", "2026W€T10:00"] {
            assert_eq!(
                exc(s),
                Some((
                    ExcType::ValidationError,
                    format!("<strong>{s}</strong> is not a valid date string.")
                )),
                "{s}"
            );
        }
        for s in [
            "2026-01-01 1é1",
            "2026W1é 10:00",
            "2024-01-01 1é1",
            "2024-01-01 NT(é)",
        ] {
            assert_eq!(
                exc(s),
                Some((ExcType::ParserError, format!("Unknown string format: {s}"))),
                "{s}"
            );
        }
        // Tanpa spasi: `getdate`, dan `date.fromisoformat` hanya menerima 7/8/10 byte (korpus `dateutil`).
        assert_eq!(
            exc("2026-01-01é10:00"),
            Some((
                ExcType::ValidationError,
                "<strong>2026-01-01é10:00</strong> is not a valid date string.".to_owned()
            ))
        );
    }
}
