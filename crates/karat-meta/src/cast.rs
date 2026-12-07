//! `frappe/utils/data.py:cast(fieldtype, value)` untuk nilai Property Setter (`Meta.apply_property_setters`).
//!
//! Nilai Property Setter selalu teks (`tabProperty Setter.value` bertipe `text`) atau NULL.

use karat_core::Value;
use karat_core::pystr::cint_str;
use time::{Date, Duration, PrimitiveDateTime, Time};

/// `cast(fieldtype, value)`.
pub fn cast(fieldtype: &str, value: &Value) -> Value {
    let text = match value {
        Value::Str(s) => Some(s.as_str()),
        Value::Null => None,
        // Kolom teks tidak pernah memberi tipe lain; nilai bertipe dibiarkan apa adanya.
        other => return other.clone(),
    };
    match fieldtype {
        "Currency" | "Float" | "Percent" => Value::Float(flt(text)),
        "Int" | "Check" => Value::Int(cint_sbool(text)),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Value::Str(text.unwrap_or_default().to_owned()),
        "Date" => match text.filter(|s| !s.is_empty()) {
            // `getdate(value)`; teks yang tidak bisa diurai dibiarkan (upstream: dateutil, M1 tidak memakainya).
            Some(s) => parse_date(s).map_or_else(|| Value::Str(s.to_owned()), Value::Date),
            None => Value::Date(Date::MIN.replace_year(1).unwrap_or(Date::MIN)),
        },
        "Datetime" => match text.filter(|s| !s.is_empty()) {
            Some(s) => parse_datetime(s).map_or_else(|| Value::Str(s.to_owned()), Value::Datetime),
            None => Value::Datetime(PrimitiveDateTime::new(
                Date::MIN.replace_year(1).unwrap_or(Date::MIN),
                Time::MIDNIGHT,
            )),
        },
        // `get_timedelta(value)`: None/teks tak valid -> None.
        "Time" => text
            .and_then(parse_timedelta)
            .map_or(Value::Null, Value::Time),
        _ => value.clone(),
    }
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

fn parse_date(s: &str) -> Option<Date> {
    let s = s.trim();
    let head = s.get(..10)?;
    let mut it = head.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: u8 = it.next()?.parse().ok()?;
    let d: u8 = it.next()?.parse().ok()?;
    Date::from_calendar_date(y, time::Month::try_from(m).ok()?, d).ok()
}

/// `get_datetime` untuk bentuk `YYYY-MM-DD[ HH:MM[:SS[.ffffff]]]`.
fn parse_datetime(s: &str) -> Option<PrimitiveDateTime> {
    let s = s.trim();
    let date = parse_date(s)?;
    let rest = s.get(10..).unwrap_or("").trim_start_matches(['T', ' ']);
    if rest.is_empty() {
        return Some(date.midnight());
    }
    let td = parse_timedelta(rest)?;
    let micros = td.whole_microseconds();
    if !(0..86_400_000_000).contains(&micros) {
        return None;
    }
    let micros = micros as i64;
    let t = Time::from_hms_micro(
        (micros / 3_600_000_000) as u8,
        ((micros / 60_000_000) % 60) as u8,
        ((micros / 1_000_000) % 60) as u8,
        (micros % 1_000_000) as u32,
    )
    .ok()?;
    Some(PrimitiveDateTime::new(date, t))
}

/// `get_timedelta("HH:MM:SS[.ffffff]")`.
fn parse_timedelta(s: &str) -> Option<Duration> {
    let mut parts = s.trim().split(':');
    let h: i64 = parts.next()?.trim().parse().ok()?;
    let m: i64 = parts.next().unwrap_or("0").trim().parse().ok()?;
    let sec: f64 = parts.next().unwrap_or("0").trim().parse().ok()?;
    let micros = (sec * 1_000_000.0).round() as i64;
    Some(Duration::hours(h) + Duration::minutes(m) + Duration::microseconds(micros))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_check_int() {
        assert_eq!(cast("Check", &Value::from("1")), Value::Int(1));
        assert_eq!(cast("Check", &Value::from("true")), Value::Int(1));
        assert_eq!(cast("Check", &Value::from("False")), Value::Int(0));
        assert_eq!(cast("Int", &Value::from(" 12 ")), Value::Int(12));
        assert_eq!(cast("Int", &Value::from("3.9")), Value::Int(3));
        assert_eq!(cast("Int", &Value::from("x")), Value::Int(0));
        assert_eq!(cast("Int", &Value::Null), Value::Int(0));
    }

    #[test]
    fn cast_float_dan_teks() {
        assert_eq!(cast("Float", &Value::from("1,000.5")), Value::Float(1000.5));
        assert_eq!(cast("Currency", &Value::from("abc")), Value::Float(0.0));
        assert_eq!(cast("Currency", &Value::Null), Value::Float(0.0));
        assert_eq!(cast("Data", &Value::Null), Value::from(""));
        assert_eq!(cast("Select", &Value::from("A\nB")), Value::from("A\nB"));
        // Tipe lain (Code, JSON, Read Only, ...) dibiarkan.
        assert_eq!(cast("Code", &Value::from("[1]")), Value::from("[1]"));
        assert_eq!(cast("Code", &Value::Null), Value::Null);
    }

    #[test]
    fn cast_tanggal_kosong_tahun_1() {
        let Value::Date(d) = cast("Date", &Value::from("")) else {
            panic!("bukan Date");
        };
        assert_eq!((d.year(), u8::from(d.month()), d.day()), (1, 1, 1));
        assert!(matches!(
            cast("Datetime", &Value::from("2026-12-07 01:02:03.5")),
            Value::Datetime(_)
        ));
        assert_eq!(cast("Time", &Value::Null), Value::Null);
        assert_eq!(
            cast("Time", &Value::from("1:30:00")),
            Value::Time(Duration::minutes(90))
        );
    }
}
