//! Encoder JSON (D-11). Tiga keluarga encoder upstream yang keluarannya terlihat dari luar:
//!
//! | Fungsi | Upstream | Dipakai untuk |
//! | --- | --- | --- |
//! | [`orjson_dumps`] | `frappe/utils/data.py:orjson_dumps` (orjson, `OPT_PASSTHROUGH_DATETIME \| OPT_NON_STR_KEYS`) | respons API (`utils/response.py:as_json`), boot (`www/desk.html`), `_server_messages` |
//! | [`as_json_compact`] | `frappe/__init__.py:as_json(obj, indent=None, separators=(",", ":"))` | `tabSessions.sessiondata`, `Version.data` |
//! | [`as_json`] | `frappe/__init__.py:as_json(obj)` (indent 1) | tempat lain yang memakai default |
//! | [`py_json_dumps`] | `json.dumps(obj)` default | `user_settings`, `last_known_versions` |
//!
//! Aturan yang diuji terhadap keluaran Python oracle (`tests/data/json_fixtures.json`):
//!
//! - orjson: kompak, urutan sisip, UTF-8 mentah, float format ryu dengan `+` pada pangkat positif
//!   (`1e+16`, `0.00001`, `1e-6`), NaN dan Infinity menjadi `null`.
//! - `json.dumps`/`frappe.as_json`: `ensure_ascii` (`\uXXXX` huruf kecil, pasangan surrogate di atas BMP), float
//!   `repr()` Python (`1e-05`, `1e+16`), `sort_keys` hanya untuk `frappe.as_json`.
//!
//! Input berupa `serde_json::Value`, yang dengan fitur `preserve_order` (aktif workspace-wide) menyimpan urutan
//! sisip seperti dict Python. `Value` tidak bisa memuat NaN; NaN dari [`crate::Value::Float`] sudah menjadi
//! `null` di `Value::to_json`, seperti orjson.

use serde_json::{Number, Value as Json};

#[derive(Clone, Copy)]
enum FloatStyle {
    /// orjson: ryu, pangkat positif dengan `+`, desimal biasa untuk -5 <= e10 <= 15.
    Orjson,
    /// `float.__repr__` Python.
    PyRepr,
}

#[derive(Clone, Copy)]
struct Style {
    item_sep: &'static str,
    key_sep: &'static str,
    indent: Option<usize>,
    sort_keys: bool,
    ensure_ascii: bool,
    float: FloatStyle,
}

const ORJSON: Style = Style {
    item_sep: ",",
    key_sep: ":",
    indent: None,
    sort_keys: false,
    ensure_ascii: false,
    float: FloatStyle::Orjson,
};

const AS_JSON_COMPACT: Style = Style {
    item_sep: ",",
    key_sep: ":",
    indent: None,
    sort_keys: true,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

const AS_JSON: Style = Style {
    item_sep: ",",
    key_sep: ": ",
    indent: Some(1),
    sort_keys: true,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

const PY_JSON_DUMPS: Style = Style {
    item_sep: ", ",
    key_sep: ": ",
    indent: None,
    sort_keys: false,
    ensure_ascii: true,
    float: FloatStyle::PyRepr,
};

/// `frappe.utils.orjson_dumps(obj, default=json_handler)`: encoder respons API dan boot.
pub fn orjson_dumps(v: &Json) -> String {
    encode(v, ORJSON)
}

/// `frappe.as_json(obj, indent=None, separators=(",", ":"))`: key terurut, kompak, `ensure_ascii`.
pub fn as_json_compact(v: &Json) -> String {
    encode(v, AS_JSON_COMPACT)
}

/// `frappe.as_json(obj)` dengan default upstream: `indent=1`, `separators=(",", ": ")`, key terurut,
/// `ensure_ascii`.
pub fn as_json(v: &Json) -> String {
    encode(v, AS_JSON)
}

/// `json.dumps(obj)` Python dengan argumen default: `", "`/`": "`, urutan sisip, `ensure_ascii`.
pub fn py_json_dumps(v: &Json) -> String {
    encode(v, PY_JSON_DUMPS)
}

fn encode(v: &Json, style: Style) -> String {
    let mut out = String::new();
    write_value(&mut out, v, style, 0);
    out
}

fn newline_indent(out: &mut String, style: Style, level: usize) {
    if let Some(width) = style.indent {
        out.push('\n');
        for _ in 0..width * level {
            out.push(' ');
        }
    }
}

fn write_value(out: &mut String, v: &Json, style: Style, level: usize) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(n) => write_number(out, n, style.float),
        Json::String(s) => write_str(out, s, style.ensure_ascii),
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(style.item_sep);
                }
                newline_indent(out, style, level + 1);
                write_value(out, item, style, level + 1);
            }
            newline_indent(out, style, level);
            out.push(']');
        }
        Json::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            let mut entries: Vec<(&String, &Json)> = map.iter().collect();
            if style.sort_keys {
                // Urutan byte UTF-8 sama dengan urutan code point (perbandingan str Python).
                entries.sort_by(|a, b| a.0.cmp(b.0));
            }
            out.push('{');
            for (i, (k, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(style.item_sep);
                }
                newline_indent(out, style, level + 1);
                write_str(out, k, style.ensure_ascii);
                out.push_str(style.key_sep);
                write_value(out, item, style, level + 1);
            }
            newline_indent(out, style, level);
            out.push('}');
        }
    }
}

fn write_number(out: &mut String, n: &Number, float: FloatStyle) {
    if let Some(i) = n.as_i64() {
        out.push_str(&i.to_string());
    } else if let Some(u) = n.as_u64() {
        out.push_str(&u.to_string());
    } else if let Some(f) = n.as_f64() {
        match float {
            FloatStyle::Orjson => out.push_str(&orjson_float(f)),
            FloatStyle::PyRepr => out.push_str(&py_float_repr(f)),
        }
    }
}

/// Escape string seperti orjson (`ensure_ascii = false`) atau `json.dumps` (`ensure_ascii = true`).
/// Keduanya memakai bentuk pendek `\b \t \n \f \r` dan `\u00XX` huruf kecil untuk kontrol lain.
fn write_str(out: &mut String, s: &str, ensure_ascii: bool) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => push_u_escape(out, c as u32),
            // json.dumps(ensure_ascii=True): semua di luar ' '..'~' di-escape, termasuk DEL (0x7f).
            c if ensure_ascii && !(' '..='~').contains(&c) => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    push_u_escape(out, u32::from(*unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_u_escape(out: &mut String, unit: u32) {
    out.push_str(&format!("\\u{unit:04x}"));
}

/// Digit terpendek yang round-trip dan pangkat desimalnya: `v = 0.d1d2… × 10^decpt`.
/// `{:e}` Rust menghasilkan representasi terpendek yang round-trip (sama dengan ryu dan `repr()` Python).
fn shortest_digits(f: f64) -> (String, i32) {
    let s = format!("{:e}", f.abs());
    let (mantissa, exp) = s.split_once('e').unwrap_or((s.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    (digits, exp + 1)
}

fn push_fixed(out: &mut String, digits: &str, decpt: i32) {
    let len = digits.len() as i32;
    if decpt <= 0 {
        out.push_str("0.");
        for _ in 0..-decpt {
            out.push('0');
        }
        out.push_str(digits);
    } else if decpt >= len {
        out.push_str(digits);
        for _ in 0..decpt - len {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        let (int, frac) = digits.split_at(decpt as usize);
        out.push_str(int);
        out.push('.');
        out.push_str(frac);
    }
}

fn push_sci(out: &mut String, digits: &str, decpt: i32, plus: bool, min_exp_digits: usize) {
    let (first, rest) = digits.split_at(1);
    out.push_str(first);
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out.push('e');
    let e = decpt - 1;
    if e < 0 {
        out.push('-');
    } else if plus {
        out.push('+');
    }
    out.push_str(&format!("{:0min_exp_digits$}", e.unsigned_abs()));
}

/// Float seperti orjson 3.11 (ryu): `1e+16`, `0.00001`, `1e-6`, `100.0`; non-finite menjadi `null`.
pub fn orjson_float(f: f64) -> String {
    if !f.is_finite() {
        return "null".to_owned();
    }
    let mut out = String::new();
    if f.is_sign_negative() {
        out.push('-');
    }
    if f == 0.0 {
        out.push_str("0.0");
        return out;
    }
    let (digits, decpt) = shortest_digits(f);
    // ryu pretty::format64: desimal biasa bila -5 < decpt <= 16.
    if -5 < decpt && decpt <= 16 {
        push_fixed(&mut out, &digits, decpt);
    } else {
        push_sci(&mut out, &digits, decpt, true, 1);
    }
    out
}

/// `float.__repr__` Python: notasi ilmiah bila `decpt <= -4` atau `decpt > 16`, pangkat minimal dua digit
/// (`1e-05`, `1e+16`), `.0` untuk bilangan bulat, `nan`/`inf`/`-inf`.
pub fn py_float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".to_owned();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    let mut out = String::new();
    if f.is_sign_negative() {
        out.push('-');
    }
    if f == 0.0 {
        out.push_str("0.0");
        return out;
    }
    let (digits, decpt) = shortest_digits(f);
    if decpt <= -4 || decpt > 16 {
        push_sci(&mut out, &digits, decpt, true, 2);
    } else {
        push_fixed(&mut out, &digits, decpt);
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn float_orjson_dan_repr() {
        for (f, orj, repr) in [
            (1e16, "1e+16", "1e+16"),
            (1e-5, "0.00001", "1e-05"),
            (1e-6, "1e-6", "1e-06"),
            (0.0001, "0.0001", "0.0001"),
            (100.0, "100.0", "100.0"),
            (-0.0, "-0.0", "-0.0"),
            (1e15, "1000000000000000.0", "1000000000000000.0"),
            (
                1.2345678901234568e17,
                "1.2345678901234568e+17",
                "1.2345678901234568e+17",
            ),
            (5e-324, "5e-324", "5e-324"),
            (1000.5, "1000.5", "1000.5"),
        ] {
            assert_eq!(orjson_float(f), orj, "orjson {f:e}");
            assert_eq!(py_float_repr(f), repr, "repr {f:e}");
        }
        assert_eq!(orjson_float(f64::NAN), "null");
        assert_eq!(py_float_repr(f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn urutan_sisip_dan_sort_keys() {
        let v: Json = serde_json::from_str(r#"{"b":1,"a":[1,2.5],"é":"x"}"#).unwrap();
        assert_eq!(orjson_dumps(&v), r#"{"b":1,"a":[1,2.5],"é":"x"}"#);
        assert_eq!(as_json_compact(&v), r#"{"a":[1,2.5],"b":1,"\u00e9":"x"}"#);
        assert_eq!(
            py_json_dumps(&v),
            r#"{"b": 1, "a": [1, 2.5], "\u00e9": "x"}"#
        );
        assert_eq!(as_json(&json!({"a": []})), "{\n \"a\": []\n}");
    }
}
