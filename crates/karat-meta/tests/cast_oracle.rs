//! `karat_meta::cast::cast` dibandingkan dengan `frappe.utils.data.cast` oracle (500 kasus: 25 fieldtype x 20 nilai
//! Property Setter; docs/m2/meta.md 2.1). Fixture `tests/data/cast.oracle.json`, pembangkit `gen_cast_cases.py`.
//!
//! Setiap kasus wajib sama persis, kecuali Date/Datetime/Time dengan teks yang tidak berbentuk ISO: upstream
//! mengurainya dengan `dateutil` (hasilnya bergantung tanggal hari ini atau error), Karat menjawab D-4
//! (`CastUnsupported`, STUB S-META-09). Kasus seperti itu dihitung dan dibatasi supaya cakupan tidak menyusut
//! diam-diam.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::Value;
use karat_meta::cast::cast;
use serde_json::{Value as Json, json};

fn enc(v: &Value) -> Json {
    match v {
        Value::Null => json!({"t": "none", "v": null}),
        Value::Int(i) => json!({"t": "int", "v": i}),
        Value::Float(f) => json!({"t": "float", "v": f}),
        Value::Str(s) => json!({"t": "str", "v": s}),
        Value::Date(d) => json!({"t": "date", "v": d.to_string()}),
        Value::Datetime(dt) => {
            let base = format!(
                "{} {:02}:{:02}:{:02}",
                dt.date(),
                dt.hour(),
                dt.minute(),
                dt.second()
            );
            let micro = dt.microsecond();
            let text = if micro == 0 {
                base
            } else {
                format!("{base}.{micro:06}")
            };
            json!({"t": "datetime", "v": text})
        }
        Value::Time(d) => json!({"t": "timedelta", "v": d.whole_microseconds() as i64}),
        Value::Json(j) => json!({"t": "json", "v": j}),
    }
}

#[test]
fn cast_sama_dengan_oracle() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/cast.oracle.json");
    let cases: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(cases.len(), 500);
    let mut failures = Vec::new();
    let mut d4 = 0;
    for c in &cases {
        let ft = c["fieldtype"].as_str().unwrap();
        let input = match &c["value"] {
            Json::Null => Value::Null,
            Json::String(s) => Value::Str(s.clone()),
            other => panic!("nilai fixture tak dikenal {other}"),
        };
        match cast(ft, &input) {
            Ok(v) => {
                if enc(&v) != c["out"] {
                    failures.push(format!(
                        "{ft} {}: oracle {} karat {}",
                        c["value"],
                        c["out"],
                        enc(&v)
                    ));
                }
            }
            Err(e) => {
                assert!(
                    matches!(ft, "Date" | "Datetime" | "Time"),
                    "D-4 di luar tanggal/waktu: {ft} {} ({e})",
                    c["value"]
                );
                d4 += 1;
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // 12 teks non-ISO x Date/Datetime/Time, ditambah 3 teks jam saja (`1:30:00`, ...) untuk Date dan Datetime
    // (dateutil memakai tanggal hari ini). Turun = bagus, naik = regresi.
    assert!(d4 <= 42, "kasus D-4 bertambah: {d4}");
}
