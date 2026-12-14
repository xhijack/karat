//! Vektor emas zxcvbn-python 4.5.0 dari Python image oracle (`scripts/gen-zxcvbn-data.sh --golden`): teks
//! `json.dumps` hasil (tanpa `calc_time`/`password`) dibandingkan persis, termasuk tipe angka, repr float, int besar,
//! dan urutan key; exception upstream (`IndexError`, `ValueError`) dibandingkan sebagai teks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_zxcvbn::{MAX_LENGTH, zxcvbn};
use serde_json::Value;

const GOLDEN: &str = include_str!("data/golden.jsonl");

fn first_diff(a: &str, b: &str) -> String {
    let pos = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let ctx = |s: &str| {
        s.chars()
            .skip(pos.saturating_sub(80))
            .take(200)
            .collect::<String>()
    };
    format!("posisi {pos}\n  karat:  {}\n  python: {}", ctx(a), ctx(b))
}

#[test]
fn vektor_emas() {
    let mut failures = Vec::new();
    let mut total = 0;
    for line in GOLDEN.lines().filter(|l| !l.trim().is_empty()) {
        total += 1;
        let case: Value = serde_json::from_str(line).unwrap();
        let pw = case["password"].as_str().unwrap();
        // `password_strength.py:test_password_strength`: potong 128 karakter sebelum zxcvbn.
        let pw: String = pw.chars().take(MAX_LENGTH).collect();
        let inputs: Vec<String> = case["user_inputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let got = zxcvbn(&pw, &inputs);
        match (case.get("error"), got) {
            (Some(err), Err(e)) => {
                if err.as_str() != Some(e.to_string().as_str()) {
                    failures.push(format!("{pw:?}: exception {e} != {err}"));
                }
            }
            (Some(err), Ok(_)) => failures.push(format!("{pw:?}: Karat tidak gagal, Python {err}")),
            (None, Err(e)) => failures.push(format!("{pw:?}: Karat gagal {e}")),
            (None, Ok(s)) => {
                let mut v = s.to_py_value();
                v.dict_remove("calc_time");
                let ours = v.dumps();
                let theirs = case["result"].as_str().unwrap();
                if ours != theirs {
                    failures.push(format!("{pw:?}: {}", first_diff(&ours, theirs)));
                }
            }
        }
    }
    assert!(total >= 150, "vektor emas terlalu sedikit: {total}");
    assert!(
        failures.is_empty(),
        "{} dari {total} kasus beda:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
