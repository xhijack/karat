//! Ekspor CSV Desk (FR-DESK-4, tahap S9): penulis CSV gaya modul `csv` CPython 3.14 (`Modules/_csv.c`:
//! `csv_writerow`, `join_append_data`) dan `frappe/utils/csvutils.py` (`escape_formula_injection`, `UnicodeWriter`,
//! `to_csv`, `build_csv_response`), dipakai `handler.py:run_doc_method` `as_csv` (S-HTTP-21 bagian `as_csv`).

use karat_core::{ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;

/// Konstanta `csv.QUOTE_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    Minimal,
    All,
    NonNumeric,
    None,
    Strings,
    NotNull,
}

impl Quoting {
    /// `csv.writer(quoting=n)`: 0..5, selain itu `TypeError: bad "quoting" value`.
    pub fn from_int(n: i64) -> FrappeResult<Self> {
        Ok(match n {
            0 => Quoting::Minimal,
            1 => Quoting::All,
            2 => Quoting::NonNumeric,
            3 => Quoting::None,
            4 => Quoting::Strings,
            5 => Quoting::NotNull,
            _ => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "bad \"quoting\" value",
                ));
            }
        })
    }
}

/// Satu sel `writerow` menurut jenis objek Python.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// `None`.
    None,
    /// Objek `PyNumber_Check` (int, float, bool, Decimal) dengan teks `str(x)`.
    Num(String),
    /// `str`.
    Str(String),
    /// Objek lain (tanggal, waktu, ...) dengan teks `str(x)`.
    Other(String),
}

/// `FORMULA_TRIGGER_CHARS` (`utils/csvutils.py`).
const FORMULA_TRIGGER_CHARS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// `escape_formula_injection(value)`: str berawalan karakter pemicu formula diberi awalan `'`.
pub fn escape_formula_injection(f: Field) -> Field {
    match f {
        Field::Str(s) if s.starts_with(FORMULA_TRIGGER_CHARS) => Field::Str(format!("'{s}")),
        other => other,
    }
}

/// `_csv.Error` CPython. `ExcType` belum punya kelas `_csv.Error` (karat-core, permintaan di handoff-s09), jadi
/// jalur ini fail-closed.
fn csv_error(msg: &str) -> FrappeError {
    // STUB S-DESK-03: `_csv.Error` (QUOTE_NONE yang butuh escape, rekaman satu sel kosong, baris bukan iterable).
    FrappeError::not_implemented(format!("_csv.Error: {msg}"))
}

/// `csv.writer(StringIO(), delimiter=..., quoting=...)` dengan `quotechar='"'`, `doublequote=True`, tanpa
/// `escapechar`, `lineterminator="\r\n"`.
#[derive(Debug)]
pub struct CsvWriter {
    delimiter: char,
    quoting: Quoting,
    out: String,
}

impl CsvWriter {
    pub fn new(delimiter: char, quoting: Quoting) -> Self {
        Self {
            delimiter,
            quoting,
            out: String::new(),
        }
    }

    /// `join_append_data`: salin teks, gandakan `"`, tandai kutip bila ada pemisah/kutip/CR/LF.
    fn append(&self, rec: &mut String, text: &str, mut quoted: bool) -> FrappeResult<()> {
        let mut body = String::with_capacity(text.len());
        for c in text.chars() {
            if c == self.delimiter || c == '"' || c == '\n' || c == '\r' {
                if self.quoting == Quoting::None {
                    return Err(csv_error("need to escape, but no escapechar set"));
                }
                if c == '"' {
                    body.push('"');
                }
                quoted = true;
            }
            body.push(c);
        }
        if quoted {
            rec.push('"');
            rec.push_str(&body);
            rec.push('"');
        } else {
            rec.push_str(&body);
        }
        Ok(())
    }

    /// `writer.writerow(row)`.
    pub fn writerow(&mut self, row: &[Field]) -> FrappeResult<()> {
        let mut rec = String::new();
        let mut null_field = false;
        for (i, field) in row.iter().enumerate() {
            if i > 0 {
                rec.push(self.delimiter);
            }
            let quoted = match self.quoting {
                Quoting::NonNumeric => !matches!(field, Field::Num(_)),
                Quoting::All => true,
                Quoting::Strings => matches!(field, Field::Str(_)),
                Quoting::NotNull => !matches!(field, Field::None),
                Quoting::Minimal | Quoting::None => false,
            };
            null_field = matches!(field, Field::None);
            let text = match field {
                Field::None => "",
                Field::Num(s) | Field::Str(s) | Field::Other(s) => s.as_str(),
            };
            self.append(&mut rec, text, quoted)?;
        }
        // Rekaman satu sel kosong tanpa kutip ditulis `""` (atau ditolak untuk QUOTE_NONE/STRINGS/NOTNULL).
        if !row.is_empty() && rec.is_empty() {
            if self.quoting == Quoting::None
                || (null_field && matches!(self.quoting, Quoting::Strings | Quoting::NotNull))
            {
                return Err(csv_error("single empty field record must be quoted"));
            }
            rec.push_str("\"\"");
        }
        self.out.push_str(&rec);
        self.out.push_str("\r\n");
        Ok(())
    }

    pub fn into_string(self) -> String {
        self.out
    }
}

/// Nama tipe Python nilai JSON (pesan error).
fn py_type(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

/// Iterasi Python atas nilai JSON (`for x in v`): list -> elemen, dict -> key, str -> karakter.
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(m) => Some(m.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// Sel `writerow` dari nilai JSON hasil method (`None`, bilangan, bool, str). List/dict di dalam sel (`str(x)` =
/// repr Python) tidak ditiru.
fn json_field(v: &Json) -> FrappeResult<Field> {
    Ok(match v {
        Json::Null => Field::None,
        Json::Bool(b) => Field::Num(if *b { "True" } else { "False" }.to_owned()),
        Json::Number(n) => Field::Num(match n.as_f64() {
            Some(f) if n.is_f64() => karat_core::pyrepr::py_float_repr(f),
            _ => n.to_string(),
        }),
        Json::String(s) => Field::Str(s.clone()),
        Json::Array(_) | Json::Object(_) => {
            // STUB S-DESK-03: `str(list/dict)` (repr Python) sebagai sel CSV `as_csv`.
            return Err(FrappeError::not_implemented(
                "csvutils.to_csv sel list/dict",
            ));
        }
    })
}

/// `csvutils.to_csv(data)`: `UnicodeWriter` (QUOTE_NONNUMERIC) per baris `for row in data`, setiap sel lewat
/// `escape_formula_injection`. Data/baris bukan iterable: `TypeError`/`_csv.Error` seperti CPython.
pub fn to_csv(data: &Json) -> FrappeResult<String> {
    let Some(rows) = py_iter(data) else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_type(data)),
        ));
    };
    let mut w = CsvWriter::new(',', Quoting::NonNumeric);
    for row in rows {
        let Some(cells) = py_iter(&row) else {
            return Err(csv_error(&format!(
                "iterable expected, not {}",
                py_type(&row)
            )));
        };
        let fields = cells
            .iter()
            .map(|c| json_field(c).map(escape_formula_injection))
            .collect::<FrappeResult<Vec<_>>>()?;
        w.writerow(&fields)?;
    }
    Ok(w.into_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(x: &str) -> Field {
        Field::Str(x.to_owned())
    }

    #[test]
    fn quote_nonnumeric_seperti_cpython() {
        let mut w = CsvWriter::new(',', Quoting::NonNumeric);
        w.writerow(&[s("a"), Field::Num("1".into()), Field::None, s("x\"y")])
            .ok();
        w.writerow(&[
            Field::Num("1.5".into()),
            s("a,b"),
            Field::Other("2026-01-01".into()),
        ])
        .ok();
        assert_eq!(
            w.into_string(),
            "\"a\",1,\"\",\"x\"\"y\"\r\n1.5,\"a,b\",\"2026-01-01\"\r\n"
        );
    }

    #[test]
    fn quote_minimal_dan_none() {
        let mut w = CsvWriter::new(';', Quoting::Minimal);
        w.writerow(&[s("a;b"), s("c"), s("l\nm")]).ok();
        w.writerow(&[s("")]).ok();
        assert_eq!(w.into_string(), "\"a;b\";c;\"l\nm\"\r\n\"\"\r\n");
        let mut w = CsvWriter::new(',', Quoting::None);
        assert!(w.writerow(&[s("a,b")]).is_err());
        assert!(w.writerow(&[s("")]).is_err());
        assert!(Quoting::from_int(9).is_err());
    }

    #[test]
    fn formula_dan_to_csv() {
        assert_eq!(escape_formula_injection(s("=1+1")), s("'=1+1"));
        assert_eq!(
            escape_formula_injection(Field::Num("-1".into())),
            Field::Num("-1".into())
        );
        let out = to_csv(&json!([["a", 1, 2.0, true, null], "xy"])).ok();
        assert_eq!(
            out.as_deref(),
            Some("\"a\",1,2.0,True,\"\"\r\n\"x\",\"y\"\r\n")
        );
        let e = to_csv(&json!([1])).err().map(|e| e.message);
        assert_eq!(
            e.as_deref(),
            Some("Karat M1: _csv.Error: iterable expected, not int")
        );
        assert!(to_csv(&json!(5)).is_err());
        assert!(to_csv(&json!([[[1]]])).is_err());
    }
}
