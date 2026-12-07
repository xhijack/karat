//! `frappe/utils/data.py:cast(fieldtype, value)`: nilai Property Setter (`Meta.apply_property_setters`, karat-meta)
//! dan nilai `tabSingles` (`database/database.py:get_single_value`, `get_values_from_single`,
//! `get_singles_dict(cast=True)`, karat-db `query::dbutil`). Dipindah dari `karat-meta` (M2 S7) supaya karat-db
//! bisa memakainya; `karat_meta::cast` mengekspor ulang.
//!
//! Nilai Property Setter dan `tabSingles.value` selalu teks (kolom `text`) atau NULL.

use crate::Value;
use crate::pystr::cint_str;
use time::{Date, Duration, PrimitiveDateTime, Time};

/// Bentuk teks tanggal/waktu yang belum di-port (`dateutil.parser.parse`): STUB S-META-09.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cast {fieldtype} dari teks {text:?} (dateutil)")]
pub struct CastUnsupported {
    pub fieldtype: String,
    pub text: String,
}

/// `cast(fieldtype, value)`.
///
/// Date/Datetime/Time memakai `getdate`/`get_datetime`/`get_timedelta` yang mengurai teks dengan
/// `dateutil.parser.parse`. Karat hanya menerima bentuk ISO yang hasilnya pasti sama dengan dateutil
/// (`YYYY-MM-DD`, `YYYY-MM-DD[ T]H:M[:S[.f]]`, dan untuk Time juga `H:M[:S[.f]]`); teks lain (mis. `"1"` = tanggal
/// 1 bulan ini, `"Dec 7"`, teks rusak yang upstream tolak dengan `ValidationError`/`ParserError` atau jadikan
/// None) dijawab [`CastUnsupported`] (D-4, STUB S-META-09).
pub fn cast(fieldtype: &str, value: &Value) -> Result<Value, CastUnsupported> {
    let text = match value {
        Value::Str(s) => Some(s.as_str()),
        Value::Null => None,
        // Kolom teks tidak pernah memberi tipe lain; nilai bertipe dibiarkan apa adanya.
        other => return Ok(other.clone()),
    };
    let unsupported = |s: &str| CastUnsupported {
        fieldtype: fieldtype.to_owned(),
        text: s.to_owned(),
    };
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Value::Float(flt(text)),
        "Int" | "Check" => Value::Int(cint_sbool(text)),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Value::Str(text.unwrap_or_default().to_owned()),
        // `getdate(value)` bila truthy, selain itu `date(1, 1, 1)`.
        "Date" => match text.filter(|s| !s.is_empty()) {
            // STUB S-META-09: bentuk non-ISO (dateutil).
            Some(s) => Value::Date(parse_iso(s).ok_or_else(|| unsupported(s))?.0),
            None => Value::Date(year_one()),
        },
        // `get_datetime(value)` bila truthy, selain itu `datetime(1, 1, 1)`.
        "Datetime" => match text.filter(|s| !s.is_empty()) {
            // STUB S-META-09: bentuk non-ISO (dateutil).
            Some(s) => {
                let (date, time) = parse_iso(s).ok_or_else(|| unsupported(s))?;
                Value::Datetime(PrimitiveDateTime::new(date, time.unwrap_or(Time::MIDNIGHT)))
            }
            None => Value::Datetime(PrimitiveDateTime::new(year_one(), Time::MIDNIGHT)),
        },
        // `get_timedelta(value)`: `time = time or "0:0:0"`, jadi None dan `""` -> `timedelta(0)`
        // (docs/m2/meta.md 5.1 butir 7); teks lain lewat dateutil lalu jam/menit/detik hasilnya.
        "Time" => match text.filter(|s| !s.is_empty()) {
            None => Value::Time(Duration::ZERO),
            Some(s) => {
                let t = match parse_time(s.trim()) {
                    Some(t) => t,
                    // `2026-12-07` -> 00:00, `2026-12-07 01:02` -> 01:02.
                    None => parse_iso(s)
                        .ok_or_else(|| unsupported(s))?
                        .1
                        .unwrap_or(Time::MIDNIGHT),
                };
                let (h, m, sec, micro) = t.as_hms_micro();
                Value::Time(
                    Duration::hours(i64::from(h))
                        + Duration::minutes(i64::from(m))
                        + Duration::seconds(i64::from(sec))
                        + Duration::microseconds(i64::from(micro)),
                )
            }
        },
        _ => value.clone(),
    })
}

/// `datetime(1, 1, 1).date()`.
fn year_one() -> Date {
    Date::MIN.replace_year(1).unwrap_or(Date::MIN)
}

/// `flt(s)`: koma dibuang, `float(s)`, gagal -> 0.0.
pub fn flt(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let cleaned: String = s.chars().filter(|c| *c != ',').collect();
    py_float(cleaned.trim()).unwrap_or(0.0)
}

/// `float(str)` Python: menerima `inf`, `nan`, `1e3`, `_` di antara digit.
fn py_float(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let no_underscore: String = s.chars().filter(|c| *c != '_').collect();
    no_underscore.parse::<f64>().ok()
}

/// `cint(sbool(value))`.
pub fn cint_sbool(s: Option<&str>) -> i64 {
    let Some(s) = s else { return 0 };
    match s.to_lowercase().as_str() {
        "true" | "1" => 1,
        "false" | "0" => 0,
        _ => cint_str(s),
    }
}

/// `YYYY-MM-DD` (tahun empat digit) diikuti opsional `[ T]` + [`parse_time`] berjam 0..23. Spasi di tepi
/// diabaikan. None untuk bentuk lain.
fn parse_iso(s: &str) -> Option<(Date, Option<Time>)> {
    let s = s.trim();
    let (date_part, rest) = match s.find([' ', 'T']) {
        Some(i) => (s.get(..i)?, Some(s.get(i + 1..)?.trim_start())),
        None => (s, None),
    };
    let mut it = date_part.split('-');
    let (y, m, d) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || y.len() != 4 || !all_digits(y) || !all_digits(m) || !all_digits(d) {
        return None;
    }
    let date = Date::from_calendar_date(
        y.parse().ok()?,
        time::Month::try_from(m.parse::<u8>().ok()?).ok()?,
        d.parse().ok()?,
    )
    .ok()?;
    let time = match rest {
        None => None,
        Some(r) => Some(parse_time(r)?),
    };
    Some((date, time))
}

/// `H:M[:S[.f]]` dengan jam 0..23, menit dan detik 0..59, pecahan 1..6 digit (bentuk yang dateutil urai menjadi
/// waktu yang sama). None untuk bentuk lain.
fn parse_time(s: &str) -> Option<Time> {
    let mut parts = s.split(':');
    let h = parts.next()?;
    let m = parts.next()?;
    let sec = parts.next().unwrap_or("0");
    if parts.next().is_some() {
        return None;
    }
    let (sec, frac) = match sec.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => (sec, None),
    };
    for part in [h, m, sec] {
        if part.is_empty() || part.len() > 2 || !all_digits(part) {
            return None;
        }
    }
    let micro = match frac {
        None => 0,
        Some(f) if !f.is_empty() && f.len() <= 6 && all_digits(f) => {
            let padded = format!("{f:0<6}");
            padded.parse::<u32>().ok()?
        }
        Some(_) => return None,
    };
    Time::from_hms_micro(h.parse().ok()?, m.parse().ok()?, sec.parse().ok()?, micro).ok()
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn c(ft: &str, v: &str) -> Value {
        cast(ft, &Value::from(v)).unwrap()
    }

    #[test]
    fn cast_check_int() {
        assert_eq!(c("Check", "1"), Value::Int(1));
        assert_eq!(c("Check", "true"), Value::Int(1));
        assert_eq!(c("Check", "False"), Value::Int(0));
        assert_eq!(c("Int", " 12 "), Value::Int(12));
        assert_eq!(c("Int", "3.9"), Value::Int(3));
        assert_eq!(c("Int", "x"), Value::Int(0));
        assert_eq!(cast("Int", &Value::Null).unwrap(), Value::Int(0));
    }

    #[test]
    fn cast_float_dan_teks() {
        assert_eq!(c("Float", "1,000.5"), Value::Float(1000.5));
        assert_eq!(c("Currency", "abc"), Value::Float(0.0));
        assert_eq!(cast("Currency", &Value::Null).unwrap(), Value::Float(0.0));
        assert_eq!(cast("Data", &Value::Null).unwrap(), Value::from(""));
        assert_eq!(c("Select", "A\nB"), Value::from("A\nB"));
        // Tipe lain (Code, JSON, Read Only, ...) dibiarkan.
        assert_eq!(c("Code", "[1]"), Value::from("[1]"));
        assert_eq!(cast("Code", &Value::Null).unwrap(), Value::Null);
    }

    #[test]
    fn cast_tanggal_kosong_tahun_1() {
        let Value::Date(d) = c("Date", "") else {
            panic!("bukan Date");
        };
        assert_eq!((d.year(), u8::from(d.month()), d.day()), (1, 1, 1));
        assert!(matches!(
            c("Datetime", "2026-12-07 01:02:03.5"),
            Value::Datetime(_)
        ));
        assert_eq!(
            cast("Time", &Value::Null).unwrap(),
            Value::Time(Duration::ZERO)
        );
        assert_eq!(c("Time", ""), Value::Time(Duration::ZERO));
        assert_eq!(c("Time", "1:30:00"), Value::Time(Duration::minutes(90)));
        assert_eq!(
            c("Time", "2026-12-07 01:02"),
            Value::Time(Duration::minutes(62))
        );
        assert_eq!(c("Time", "2026-12-07"), Value::Time(Duration::ZERO));
    }

    #[test]
    fn non_iso_d4() {
        for (ft, v) in [
            ("Date", "1"),
            ("Date", "abc"),
            ("Date", "2026-12-07xyz"),
            ("Date", "26-12-07"),
            ("Datetime", "1:30:00"),
            ("Datetime", "2026-12-07 25:00"),
            ("Time", "abc"),
            ("Time", "5.7"),
            ("Time", "25:00:00"),
            ("Time", "1:30:00.1234567"),
        ] {
            assert!(cast(ft, &Value::from(v)).is_err(), "{ft} {v}");
        }
    }
}
