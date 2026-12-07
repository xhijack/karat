//! Nilai dinamis satu field dokumen (D6) dan serialisasinya ke JSON yang sama dengan oracle.
//!
//! Oracle membentuk JSON respons dengan `orjson` + `OPT_PASSTHROUGH_DATETIME`, jadi tanggal dan waktu
//! lewat `frappe.utils.response.json_handler`: `str(obj)` untuk date/datetime/time, dan
//! `frappe.utils.data.format_timedelta` untuk `timedelta` (kolom MariaDB `time`). `Decimal` jadi `float`.

use serde_json::Value as Json;
use time::{Date, Duration, PrimitiveDateTime};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Str(String),
    Date(Date),
    Datetime(PrimitiveDateTime),
    /// Kolom `time` MariaDB dibaca Python sebagai `timedelta`: bisa negatif atau lebih dari 24 jam.
    Time(Duration),
    Json(Json),
}

impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Representasi JSON persis seperti respons oracle.
    pub fn to_json(&self) -> Json {
        match self {
            Value::Null => Json::Null,
            Value::Int(i) => Json::from(*i),
            Value::Float(f) => serde_json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
            Value::Str(s) => Json::String(s.clone()),
            Value::Date(d) => Json::String(py_str_date(d)),
            Value::Datetime(dt) => Json::String(py_str_datetime(dt)),
            Value::Time(td) => Json::String(format_timedelta(*td)),
            Value::Json(j) => j.clone(),
        }
    }

    /// Nilai sebagai teks untuk perbandingan dan kunci, seperti `cstr()` Frappe untuk tipe sederhana.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Str(s.to_owned())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(s)
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Value::Int(i)
    }
}

impl From<f64> for Value {
    fn from(f: f64) -> Self {
        Value::Float(f)
    }
}

/// `str(date)` Python: `YYYY-MM-DD`.
pub fn py_str_date(d: &Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

/// `str(datetime)` Python: mikrodetik hanya ditulis bila tidak nol.
pub fn py_str_datetime(dt: &PrimitiveDateTime) -> String {
    let base = format!(
        "{} {:02}:{:02}:{:02}",
        py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second()
    );
    match dt.microsecond() {
        0 => base,
        us => format!("{base}.{us:06}"),
    }
}

/// Port `frappe.utils.data.format_timedelta`: jam tanpa nol di depan, detik pecahan hanya bila ada.
pub fn format_timedelta(td: Duration) -> String {
    let micros = i64::try_from(td.whole_microseconds()).unwrap_or(i64::MAX);
    // Python: total_seconds() lalu divmod; untuk nilai negatif divmod membulatkan ke bawah.
    let total = micros as f64 / 1_000_000.0;
    let hours = (total / 3600.0).floor();
    let remainder = total - hours * 3600.0;
    let minutes = (remainder / 60.0).floor();
    let seconds = remainder - minutes * 60.0;
    let rounded = (seconds * 1_000_000.0).round() / 1_000_000.0;
    let int_seconds = seconds.trunc();
    let seconds_str = if rounded == int_seconds {
        format!("{:02}", int_seconds as i64)
    } else {
        // f"{float:02}" memakai repr float, lebar minimum 2.
        let s = format!("{rounded}");
        if s.len() < 2 { format!("{s:0>2}") } else { s }
    };
    format!("{}:{:02}:{}", hours as i64, minutes as i64, seconds_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datetime_seperti_str_python() {
        let d = Date::from_calendar_date(2026, time::Month::December, 7).unwrap();
        let dt = d.with_hms_micro(9, 5, 3, 0).unwrap();
        assert_eq!(py_str_datetime(&dt), "2026-12-07 09:05:03");
        let dt = d.with_hms_micro(9, 5, 3, 120).unwrap();
        assert_eq!(py_str_datetime(&dt), "2026-12-07 09:05:03.000120");
    }

    #[test]
    fn timedelta_seperti_format_timedelta() {
        assert_eq!(
            format_timedelta(Duration::seconds(9 * 3600 + 5 * 60)),
            "9:05:00"
        );
        assert_eq!(format_timedelta(Duration::seconds(26 * 3600)), "26:00:00");
        assert_eq!(format_timedelta(Duration::milliseconds(5500)), "0:00:5.5");
    }

    #[test]
    fn float_tetap_float() {
        assert_eq!(Value::Float(3.0).to_json().to_string(), "3.0");
        assert_eq!(Value::Float(1000.5).to_json().to_string(), "1000.5");
    }
}
