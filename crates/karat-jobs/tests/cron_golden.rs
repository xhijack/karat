//! Korpus emas croniter 6.0.0 (`tests/data/croniter.v6.0.0.json`, dibangkitkan `oracle/scripts/gen_croniter_golden.py`
//! di image oracle terpatok; FR-JOB-3, docs/m5/plan.md S11): untuk setiap ekspresi, sah/tidaknya `croniter(expr)`
//! (nama kelas exception sama persis) dan setiap `get_next(datetime, start_time=...)` (hasil atau kelas dan pesan
//! `CroniterBadDateError`) harus sama dengan `karat_jobs::cron`. Ekspresi `R` (acak) hanya dibandingkan sah/tidaknya,
//! lalu `get_next`-nya harus berhasil.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_jobs::cron::Cron;
use serde_json::Value as Json;
use time::PrimitiveDateTime;
use time::macros::format_description;

fn parse_start(s: &str) -> PrimitiveDateTime {
    let fmt =
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:6]");
    PrimitiveDateTime::parse(s, &fmt).unwrap_or_else(|e| panic!("start {s}: {e}"))
}

fn show(dt: PrimitiveDateTime) -> String {
    let fmt = format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    dt.format(&fmt).unwrap()
}

#[test]
fn korpus_croniter_sama_dengan_oracle() {
    let raw = include_str!("data/croniter.v6.0.0.json");
    let doc: Json = serde_json::from_str(raw).unwrap();
    assert_eq!(doc["croniter"], "6.0.0");
    let cases = doc["cases"].as_array().unwrap();
    assert!(cases.len() >= 400, "{}", cases.len());
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for case in cases {
        let expr = case["expr"].as_str().unwrap();
        let parsed = Cron::parse(expr);
        let valid = case["valid"].as_bool().unwrap();
        match (&parsed, valid) {
            (Ok(_), true) => {}
            (Err(e), false) => {
                let want = case["error"]["exc"].as_str().unwrap();
                if e.class_name() != want {
                    failures.push(format!(
                        "{expr:?}: kelas {} != {want} ({e})",
                        e.class_name()
                    ));
                }
                continue;
            }
            (Ok(_), false) => {
                failures.push(format!("{expr:?}: Karat sah, oracle {}", case["error"]));
                continue;
            }
            (Err(e), true) => {
                failures.push(format!(
                    "{expr:?}: Karat {} ({e}), oracle sah",
                    e.class_name()
                ));
                continue;
            }
        }
        let cron = parsed.unwrap();
        if case["random"].as_bool() == Some(true) {
            let _ = cron
                .get_next(parse_start("2026-12-07 07:49:46.614779"))
                .unwrap_or_else(|e| panic!("{expr:?} acak: {e}"));
            continue;
        }
        for n in case["next"].as_array().unwrap() {
            checked += 1;
            let start = parse_start(n["start"].as_str().unwrap());
            let got = cron.get_next(start);
            match (got, n.get("result").and_then(Json::as_str)) {
                (Ok(dt), Some(want)) if show(dt) == want => {}
                (Err(e), None) => {
                    let want = n["error"]["exc"].as_str().unwrap();
                    let msg = n["error"]["message"].as_str().unwrap();
                    if e.class_name() != want || e.to_string() != msg {
                        failures.push(format!(
                            "{expr:?} @ {start}: {} {e} != {want} {msg}",
                            e.class_name()
                        ));
                    }
                }
                (got, want) => failures.push(format!(
                    "{expr:?} @ {start}: Karat {:?}, oracle {:?} {}",
                    got.map(show),
                    want,
                    n.get("error").cloned().unwrap_or_default()
                )),
            }
        }
    }
    assert!(checked > 2000, "{checked}");
    assert!(
        failures.is_empty(),
        "{} beda:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
