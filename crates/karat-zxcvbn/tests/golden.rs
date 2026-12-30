//! Golden vectors of zxcvbn-python 4.5.0 from the Python of the oracle image (`scripts/gen-zxcvbn-data.sh --golden`):
//! the `json.dumps` text of the results (without `calc_time`/`password`) is compared exactly, including number types,
//! float repr, big ints, and key order; upstream exceptions (`IndexError`, `ValueError`) are compared as text.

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
    format!("position {pos}\n  karat:  {}\n  python: {}", ctx(a), ctx(b))
}

#[test]
fn golden_vectors() {
    let mut failures = Vec::new();
    let mut total = 0;
    for line in GOLDEN.lines().filter(|l| !l.trim().is_empty()) {
        total += 1;
        let case: Value = serde_json::from_str(line).unwrap();
        let pw = case["password"].as_str().unwrap();
        // `password_strength.py:test_password_strength`: cut to 128 characters before zxcvbn.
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
            (Some(err), Ok(_)) => {
                failures.push(format!("{pw:?}: Karat did not fail, Python {err}"))
            }
            (None, Err(e)) => failures.push(format!("{pw:?}: Karat failed {e}")),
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
    assert!(total >= 150, "too few golden vectors: {total}");
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
