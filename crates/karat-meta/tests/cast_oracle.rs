//! `karat_meta::cast::cast` compared with the oracle's `frappe.utils.data.cast` (500 cases: 25 fieldtypes x 20 Property
//! Setter values; docs/m2/meta.md 2.1). Fixture `tests/data/cast.oracle.json`, generator `gen_cast_cases.py`.
//!
//! Every case must be exactly equal, including Date/Datetime/Time with non-ISO text parsed by `dateutil`
//! ([`karat_core::dateutil`], M5 S23): the result depends on today's date in the oracle process when the fixture was
//! generated (7 Dec 2026, UTC), so the parse environment is pinned to that date; errors are compared by class.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::Value;
use karat_core::dateutil::ParseEnv;
use karat_meta::cast::cast;
use serde_json::{Value as Json, json};
use time::{Date, Month, PrimitiveDateTime, Time};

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
fn cast_matches_oracle() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/cast.oracle.json");
    let cases: Vec<Json> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(cases.len(), 500);
    let mut failures = Vec::new();
    // Default of `parser.parse` = today in the oracle process when the fixture was generated.
    let env = ParseEnv {
        default: PrimitiveDateTime::new(
            Date::from_calendar_date(2026, Month::December, 7).unwrap(),
            Time::MIDNIGHT,
        ),
        current_year: 2026,
    };
    for c in &cases {
        let ft = c["fieldtype"].as_str().unwrap();
        let input = match &c["value"] {
            Json::Null => Value::Null,
            Json::String(s) => Value::Str(s.clone()),
            other => panic!("unknown fixture value {other}"),
        };
        let got = match cast(ft, &input, &env) {
            Ok(v) => enc(&v),
            Err(e) => json!({"t": "error", "v": e.exc.name()}),
        };
        if got != c["out"] {
            failures.push(format!(
                "{ft} {}: oracle {} karat {got}",
                c["value"], c["out"]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
