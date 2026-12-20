//! `frappe/utils/data.py:cast(fieldtype, value)`: nilai Property Setter (`Meta.apply_property_setters`, karat-meta)
//! dan nilai `tabSingles` (`database/database.py:get_single_value`, `get_values_from_single`,
//! `get_singles_dict(cast=True)`, karat-db `query::dbutil`). Dipindah dari `karat-meta` (M2 S7) supaya karat-db
//! bisa memakainya; `karat_meta::cast` mengekspor ulang.
//!
//! Nilai Property Setter dan `tabSingles.value` selalu teks (kolom `text`) atau NULL.

use crate::Value;
use crate::dateutil::{ParseEnv, data};
use crate::error::{FrappeError, FrappeResult};
use crate::pystr::{PyInt, cint_str, cint_str_big};
use time::{Date, PrimitiveDateTime, Time};

/// `cast(fieldtype, value)`.
///
/// Date/Datetime/Time memakai `getdate`/`get_datetime`/`get_timedelta` (`utils/data.py`) atas
/// [`crate::dateutil`]: `fromisoformat` lalu `dateutil.parser.parse` dengan lingkungan proses `env` (mis. `"1"` =
/// tanggal 1 bulan ini, `"Dec 7"`); teks rusak menjadi `ValidationError` (Date, "... is not a valid date string."),
/// `ParserError` (Datetime), atau None (Time), seperti upstream. Datetime ber-zona menjadi teks `str(dt)` (semua
/// pemakai nilai Property Setter dan `tabSingles` hanya membaca `str`: `json_handler`, `cstr`).
pub fn cast(fieldtype: &str, value: &Value, env: &ParseEnv) -> FrappeResult<Value> {
    let text = match value {
        Value::Str(s) => Some(s.as_str()),
        Value::Null => None,
        // Kolom teks tidak pernah memberi tipe lain; nilai bertipe dibiarkan apa adanya.
        other => return Ok(other.clone()),
    };
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Value::Float(flt(text)),
        "Int" | "Check" => Value::Int(cint_sbool_checked(text)?),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Value::Str(text.unwrap_or_default().to_owned()),
        // `getdate(value)` bila truthy, selain itu `date(1, 1, 1)`.
        "Date" => match text.filter(|s| !s.is_empty()) {
            Some(s) => data::getdate(s, env, false)?.map_or(Value::Null, Value::Date),
            None => Value::Date(year_one()),
        },
        // `get_datetime(value)` bila truthy, selain itu `datetime(1, 1, 1)`.
        "Datetime" => match text.filter(|s| !s.is_empty()) {
            Some(s) => match data::get_datetime(s, env)? {
                None => Value::Null,
                Some(p) if !p.tz.is_aware() => Value::Datetime(p.naive),
                Some(p) => Value::Str(p.py_str()?),
            },
            None => Value::Datetime(PrimitiveDateTime::new(year_one(), Time::MIDNIGHT)),
        },
        // `get_timedelta(value)`: `time = time or "0:0:0"`, jadi None dan `""` -> `timedelta(0)`
        // (docs/m2/meta.md 5.1 butir 7); teks lain lewat dateutil (galat apa pun -> None).
        "Time" => {
            data::get_timedelta(text.unwrap_or_default(), env).map_or(Value::Null, Value::Time)
        }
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
/// `cint(sbool(value))` untuk [`cast`] (VW-4, K-M5-86): `int` Python tanpa batas terlihat dari luar
/// (`database.py:get_single_value` -> `cast`, `Meta.apply_property_setters` -> `cast`), jadi hasil di luar i64 D-4
/// S-DOC-20, bukan nilai jenuh [`cint_sbool`]. Teks lebih dari 4.300 digit bukan `int` Python, `float` inf, jadi 0.
pub fn cint_sbool_checked(s: Option<&str>) -> FrappeResult<i64> {
    match s.map(|t| (t, t.to_lowercase())) {
        None => Ok(0),
        Some((_, l)) if l == "true" || l == "1" => Ok(1),
        Some((_, l)) if l == "false" || l == "0" => Ok(0),
        Some((t, _)) => match cint_str_big(t) {
            PyInt::Small(i) => Ok(i),
            // STUB S-DOC-20: `cint` di luar i64 di `cast` (nilai `tabSingles`, Property Setter).
            PyInt::Big(_) => Err(FrappeError::not_implemented(
                "nilai cint di luar i64 (int Python tak terbatas)",
            )),
        },
    }
}

/// `cint(sbool(value))` jenuh (pemakai yang hanya membaca "bukan nol", mis. `restore`).
pub fn cint_sbool(s: Option<&str>) -> i64 {
    let Some(s) = s else { return 0 };
    match s.to_lowercase().as_str() {
        "true" | "1" => 1,
        "false" | "0" => 0,
        _ => cint_str(s),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ExcType;
    use time::Duration;

    /// VW-4 (K-M5-86): `cast("Int"/"Check", v)` Python = `cint(sbool(v))` int besar tepat; Karat D-4 S-DOC-20 di luar
    /// i64 (sebelumnya jenuh diam ke `i64::MAX`), 4.301 digit 0 seperti upstream.
    #[test]
    fn cast_int_check_di_luar_i64_d4() {
        let env = ParseEnv::process();
        let ones = |n: usize| Value::from("1".repeat(n).as_str());
        for ft in ["Int", "Check"] {
            for v in [
                ones(25),
                ones(400),
                Value::from("-12345678901234567890"),
                Value::from("1e30"),
            ] {
                let e = cast(ft, &v, &env).unwrap_err();
                assert_eq!(e.exc, ExcType::NotImplementedError, "{ft} {e:?}");
            }
            assert_eq!(cast(ft, &ones(4301), &env).unwrap(), Value::Int(0));
            assert_eq!(
                cast(ft, &Value::from("9223372036854775807"), &env).unwrap(),
                Value::Int(i64::MAX)
            );
            assert_eq!(cast(ft, &Value::from("True"), &env).unwrap(), Value::Int(1));
            assert_eq!(
                cast(ft, &Value::from(" 3.9 "), &env).unwrap(),
                Value::Int(3)
            );
            assert_eq!(cast(ft, &Value::Null, &env).unwrap(), Value::Int(0));
        }
        // Pemakai jenuh tetap.
        assert_eq!(cint_sbool(Some(&"1".repeat(400))), i64::MAX);
    }

    /// Jam proses oracle saat `cast.oracle.json` karat-meta dibangkitkan (7 Des 2026).
    fn env() -> ParseEnv {
        ParseEnv {
            default: PrimitiveDateTime::new(
                Date::from_calendar_date(2026, time::Month::December, 7).unwrap(),
                Time::MIDNIGHT,
            ),
            current_year: 2026,
        }
    }

    fn c(ft: &str, v: &str) -> Value {
        cast(ft, &Value::from(v), &env()).unwrap()
    }

    #[test]
    fn cast_check_int() {
        assert_eq!(c("Check", "1"), Value::Int(1));
        assert_eq!(c("Check", "true"), Value::Int(1));
        assert_eq!(c("Check", "False"), Value::Int(0));
        assert_eq!(c("Int", " 12 "), Value::Int(12));
        assert_eq!(c("Int", "3.9"), Value::Int(3));
        assert_eq!(c("Int", "x"), Value::Int(0));
        assert_eq!(cast("Int", &Value::Null, &env()).unwrap(), Value::Int(0));
    }

    #[test]
    fn cast_float_dan_teks() {
        assert_eq!(c("Float", "1,000.5"), Value::Float(1000.5));
        assert_eq!(c("Currency", "abc"), Value::Float(0.0));
        assert_eq!(
            cast("Currency", &Value::Null, &env()).unwrap(),
            Value::Float(0.0)
        );
        assert_eq!(cast("Data", &Value::Null, &env()).unwrap(), Value::from(""));
        assert_eq!(c("Select", "A\nB"), Value::from("A\nB"));
        // Tipe lain (Code, JSON, Read Only, ...) dibiarkan.
        assert_eq!(c("Code", "[1]"), Value::from("[1]"));
        assert_eq!(cast("Code", &Value::Null, &env()).unwrap(), Value::Null);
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
            cast("Time", &Value::Null, &env()).unwrap(),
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

    /// Teks non-ISO lewat `dateutil` (dulu D-4 S-META-09): nilai `cast.oracle.json` karat-meta.
    #[test]
    fn non_iso_dateutil() {
        let date =
            |y, m, d| Date::from_calendar_date(y, time::Month::try_from(m).unwrap(), d).unwrap();
        assert_eq!(c("Date", "1"), Value::Date(date(2026, 12, 1)));
        assert_eq!(c("Date", "1:30:00"), Value::Date(date(2026, 12, 7)));
        assert_eq!(
            c("Datetime", "1:30:00"),
            Value::Datetime(PrimitiveDateTime::new(
                date(2026, 12, 7),
                Time::from_hms(1, 30, 0).unwrap()
            ))
        );
        assert_eq!(c("Time", "abc"), Value::Null);
        assert_eq!(c("Time", "5.7"), Value::Time(Duration::ZERO));
        assert_eq!(c("Time", "25:00:00"), Value::Time(Duration::hours(25)));
        let e = cast("Date", &Value::from("abc"), &env()).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::ValidationError,
                "<strong>abc</strong> is not a valid date string."
            )
        );
        let e = cast("Datetime", &Value::from("abc"), &env()).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::ParserError, "Unknown string format: abc")
        );
        assert_eq!(
            c("Datetime", "2026-12-07 10:00 +0530"),
            Value::from("2026-12-07 10:00:00+05:30")
        );
    }
}
