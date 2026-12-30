//! `frappe/utils/data.py:cast(fieldtype, value)`: Property Setter values (`Meta.apply_property_setters`, karat-meta)
//! and `tabSingles` values (`database/database.py:get_single_value`, `get_values_from_single`,
//! `get_singles_dict(cast=True)`, karat-db `query::dbutil`). Moved out of `karat-meta` (M2 S7) so that karat-db
//! can use it; `karat_meta::cast` re-exports it.
//!
//! Property Setter values and `tabSingles.value` are always text (a `text` column) or NULL.

use crate::Value;
use crate::dateutil::{ParseEnv, data};
use crate::error::{FrappeError, FrappeResult};
use crate::pystr::{PyInt, cint_str, cint_str_big};
use time::{Date, PrimitiveDateTime, Time};

/// `cast(fieldtype, value)`.
///
/// Date/Datetime/Time use `getdate`/`get_datetime`/`get_timedelta` (`utils/data.py`) on top of [`crate::dateutil`]:
/// `fromisoformat`, then `dateutil.parser.parse` with the process environment `env` (e.g. `"1"` = the 1st of this
/// month, `"Dec 7"`); broken text becomes a `ValidationError` (Date, "... is not a valid date string."), a
/// `ParserError` (Datetime), or None (Time), like upstream. A Datetime with a zone becomes the text `str(dt)` (every
/// user of Property Setter and `tabSingles` values only reads `str`: `json_handler`, `cstr`).
pub fn cast(fieldtype: &str, value: &Value, env: &ParseEnv) -> FrappeResult<Value> {
    let text = match value {
        Value::Str(s) => Some(s.as_str()),
        Value::Null => None,
        // A text column never gives another type; a typed value is left as is.
        other => return Ok(other.clone()),
    };
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Value::Float(flt(text)),
        "Int" | "Check" => Value::Int(cint_sbool_checked(text)?),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Value::Str(text.unwrap_or_default().to_owned()),
        // `getdate(value)` if truthy, otherwise `date(1, 1, 1)`.
        "Date" => match text.filter(|s| !s.is_empty()) {
            Some(s) => data::getdate(s, env, false)?.map_or(Value::Null, Value::Date),
            None => Value::Date(year_one()),
        },
        // `get_datetime(value)` if truthy, otherwise `datetime(1, 1, 1)`.
        "Datetime" => match text.filter(|s| !s.is_empty()) {
            Some(s) => match data::get_datetime(s, env)? {
                None => Value::Null,
                Some(p) if !p.tz.is_aware() => Value::Datetime(p.naive),
                Some(p) => Value::Str(p.py_str()?),
            },
            None => Value::Datetime(PrimitiveDateTime::new(year_one(), Time::MIDNIGHT)),
        },
        // `get_timedelta(value)`: `time = time or "0:0:0"`, so None and `""` -> `timedelta(0)`
        // (docs/m2/meta.md 5.1 item 7); other text goes through dateutil (any error -> None).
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

/// `flt(s)`: commas removed, `float(s)`, failure -> 0.0.
pub fn flt(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let cleaned: String = s.chars().filter(|c| *c != ',').collect();
    py_float(cleaned.trim()).unwrap_or(0.0)
}

/// Python's `float(str)`: accepts `inf`, `nan`, `1e3`, `_` between digits.
fn py_float(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let no_underscore: String = s.chars().filter(|c| *c != '_').collect();
    no_underscore.parse::<f64>().ok()
}

/// `cint(sbool(value))`. `cint(sbool(value))` for [`cast`] (VW-4, K-M5-86): Python's unlimited `int` is visible from
/// outside (`database.py:get_single_value` -> `cast`, `Meta.apply_property_setters` -> `cast`), so a result outside i64
/// is D-4 S-DOC-20, not the saturated value of [`cint_sbool`]. Text of more than 4,300 digits is not a Python `int`,
/// `float` gives inf, so 0.
pub fn cint_sbool_checked(s: Option<&str>) -> FrappeResult<i64> {
    match s.map(|t| (t, t.to_lowercase())) {
        None => Ok(0),
        Some((_, l)) if l == "true" || l == "1" => Ok(1),
        Some((_, l)) if l == "false" || l == "0" => Ok(0),
        Some((t, _)) => match cint_str_big(t) {
            PyInt::Small(i) => Ok(i),
            // STUB S-DOC-20: `cint` outside i64 in `cast` (`tabSingles` values, Property Setter).
            PyInt::Big(_) => Err(FrappeError::not_implemented(
                "cint value outside i64 (unbounded Python int)",
            )),
        },
    }
}

/// Saturating `cint(sbool(value))` (for users that only read "not zero", e.g. `restore`).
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

    /// VW-4 (K-M5-86): Python's `cast("Int"/"Check", v)` = `cint(sbool(v))`, an exact big int; Karat answers D-4
    /// S-DOC-20 outside i64 (it used to saturate silently to `i64::MAX`), 4,301 digits give 0 like upstream.
    #[test]
    fn cast_int_check_outside_i64_d4() {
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
        // The saturating users stay.
        assert_eq!(cint_sbool(Some(&"1".repeat(400))), i64::MAX);
    }

    /// Clock of the oracle process when karat-meta's `cast.oracle.json` was generated (7 Dec 2026).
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
    fn cast_float_and_text() {
        assert_eq!(c("Float", "1,000.5"), Value::Float(1000.5));
        assert_eq!(c("Currency", "abc"), Value::Float(0.0));
        assert_eq!(
            cast("Currency", &Value::Null, &env()).unwrap(),
            Value::Float(0.0)
        );
        assert_eq!(cast("Data", &Value::Null, &env()).unwrap(), Value::from(""));
        assert_eq!(c("Select", "A\nB"), Value::from("A\nB"));
        // Other types (Code, JSON, Read Only, ...) are left alone.
        assert_eq!(c("Code", "[1]"), Value::from("[1]"));
        assert_eq!(cast("Code", &Value::Null, &env()).unwrap(), Value::Null);
    }

    #[test]
    fn cast_empty_date_year_1() {
        let Value::Date(d) = c("Date", "") else {
            panic!("not a Date");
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

    /// Non-ISO text through `dateutil` (used to be D-4 S-META-09): values of karat-meta's `cast.oracle.json`.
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
