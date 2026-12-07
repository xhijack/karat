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

/// Port `frappe/utils/data.py:format_timedelta`, termasuk quirk float-nya (gaps C13):
///
/// ```text
/// total_seconds = o.total_seconds()
/// hours, remainder = divmod(total_seconds, 3600)
/// minutes, seconds = divmod(remainder, 60)
/// rounded_seconds = round(seconds, 6); int_seconds = int(seconds)
/// seconds = int_seconds if rounded_seconds == int_seconds else rounded_seconds
/// return f"{int(hours):01}:{int(minutes):02}:{seconds:02}"
/// ```
///
/// `f"{float:02}"` memakai `repr()` (lebar minimum 2), sehingga 1 mikrodetik menjadi `0:00:1e-06`.
/// Nilai negatif mengikuti `divmod` Python (floor): -1 mikrodetik menjadi `-1:59:59.999999`.
pub fn format_timedelta(td: Duration) -> String {
    // timedelta.total_seconds(): pembagian int/int yang dibulatkan benar; |micros| < 2^53 untuk rentang TIME
    // MariaDB, sehingga cast ke f64 eksak.
    let total = td.whole_microseconds() as f64 / 1_000_000.0;
    let (hours, remainder) = py_float_divmod(total, 3600.0);
    let (minutes, seconds) = py_float_divmod(remainder, 60.0);
    let rounded = py_round(seconds, 6);
    let int_seconds = seconds.trunc();
    let seconds_str = if rounded == int_seconds {
        format!("{:02}", int_seconds as i64)
    } else {
        // repr float selalu memuat '.' atau 'e', jadi lebar minimum 2 tidak pernah menambah padding.
        crate::json::py_float_repr(rounded)
    };
    format!("{}:{:02}:{}", hours as i64, minutes as i64, seconds_str)
}

/// `divmod(x, y)` untuk float, port `Objects/floatobject.c:float_divmod`.
fn py_float_divmod(vx: f64, wx: f64) -> (f64, f64) {
    // `%` pada f64 Rust = fmod C.
    let mut modulo = vx % wx;
    let mut div = (vx - modulo) / wx;
    if modulo != 0.0 {
        if (wx < 0.0) != (modulo < 0.0) {
            modulo += wx;
            div -= 1.0;
        }
    } else {
        modulo = 0.0_f64.copysign(wx);
    }
    let floordiv = if div != 0.0 {
        let mut fd = div.floor();
        if div - fd > 0.5 {
            fd += 1.0;
        }
        fd
    } else {
        0.0_f64.copysign(vx / wx)
    };
    (floordiv, modulo)
}

/// `round(x, ndigits)` Python untuk float: dibulatkan benar lewat konversi desimal (half-even untuk seri
/// eksak), lalu di-parse kembali. Format presisi Rust juga eksak dan half-even.
fn py_round(x: f64, ndigits: usize) -> f64 {
    format!("{x:.ndigits$}").parse().unwrap_or(x)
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
        assert_eq!(format_timedelta(Duration::microseconds(1)), "0:00:1e-06");
        assert_eq!(
            format_timedelta(Duration::microseconds(-1)),
            "-1:59:59.999999"
        );
        assert_eq!(format_timedelta(Duration::seconds(-5400)), "-2:30:00");
    }

    #[test]
    fn nan_jadi_null() {
        assert_eq!(Value::Float(f64::NAN).to_json(), Json::Null);
    }

    #[test]
    fn float_tetap_float() {
        assert_eq!(Value::Float(3.0).to_json().to_string(), "3.0");
        assert_eq!(Value::Float(1000.5).to_json().to_string(), "1000.5");
    }
}
