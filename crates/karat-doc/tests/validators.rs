//! Golden corpus of the Data validators (FR-DOC-3, M3 S10) against the output of the oracle interpreter (Python 3.14,
//! frappe v16.63.1): `email.utils.getaddresses` strict, `split_emails`, `validate_email_address`, `validate_name`,
//! `validate_phone_number`, `urllib.parse.urlparse`, `validate_url`, `is_valid_iban`, `validate_iban`, and the
//! character tables (`\w`, IGNORECASE, NFKC).
//!
//! Regenerate the corpus with (read only, without a site/DB):
//!
//! ```text
//! docker compose -p karat-oracle exec -T backend bash -lc \
//!   'cd /home/frappe/frappe-bench/sites && ../env/bin/python -I - 2>/dev/null' \
//!   < crates/karat-doc/tests/data/validators_gen.py > crates/karat-doc/tests/data/validators.oracle.json
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use karat_doc::validators::{self, NFKC_NETLOC_DANGER, PY_WORD_RANGES};
use serde_json::{Value as Json, json};

fn corpus() -> Json {
    let raw = include_str!("data/validators.oracle.json");
    serde_json::from_str(raw).unwrap()
}

fn cases<'a>(c: &'a Json, key: &str) -> &'a Vec<Json> {
    c[key].as_array().unwrap_or_else(|| panic!("key {key}"))
}

fn input(case: &Json) -> &str {
    case["in"].as_str().unwrap()
}

/// Compare the result of the generator's `run()` (`ok`, `throw` + `exc`, or `error` + `message`) with the Rust result.
fn check_outcome<T: Into<Json> + std::fmt::Debug>(
    what: &str,
    case: &Json,
    got: FrappeResult<T>,
) -> Vec<String> {
    let mut failures = Vec::new();
    let input = input(case);
    match (case.get("ok"), case.get("throw"), got) {
        (Some(want), _, Ok(v)) => {
            let v: Json = v.into();
            if &v != want {
                failures.push(format!("{what}({input:?}): ok {v} != {want}"));
            }
        }
        (None, Some(msg), Err(e)) => {
            let want_exc = case["exc"].as_str().unwrap();
            if e.message != msg.as_str().unwrap() || e.exc.name() != want_exc {
                failures.push(format!(
                    "{what}({input:?}): throw {:?} {:?} != {want_exc} {msg}",
                    e.exc, e.message
                ));
            }
            if e.exception_line().is_empty() {
                failures.push(format!("{what}({input:?}): empty exception"));
            }
        }
        (None, None, Err(e)) => {
            let want_exc = case["error"].as_str().unwrap();
            let want_msg = case["message"].as_str().unwrap();
            if e.message != want_msg || e.exc.name() != want_exc {
                failures.push(format!(
                    "{what}({input:?}): error {:?} {:?} != {want_exc} {want_msg:?}",
                    e.exc, e.message
                ));
            }
        }
        (_, _, got) => failures.push(format!("{what}({input:?}): {got:?} vs {case}")),
    }
    failures
}

fn assert_no_failures(failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn interpreter_version() {
    let c = corpus();
    assert_eq!(c["python"], "3.14.8");
    assert_eq!(c["unicode"], "16.0.0");
}

#[test]
fn getaddresses_strict() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "getaddresses") {
        let got = validators::getaddresses(input(case)).unwrap();
        let got: Json = got.into_iter().map(|(n, a)| json!([n, a])).collect();
        if got != case["out"] {
            failures.push(format!("{:?}: {got} != {}", input(case), case["out"]));
        }
    }
    assert_no_failures(failures);
}

#[test]
fn email_match_pattern() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "email_match") {
        let got = validators::email_match(input(case));
        if Json::Bool(got) != case["match"] {
            failures.push(format!("{:?}: {got}", input(case)));
        }
    }
    assert_no_failures(failures);
}

#[test]
fn validate_email_address() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "validate_email_address") {
        failures.extend(check_outcome(
            "validate_email_address",
            case,
            validators::validate_email_address(input(case)),
        ));
    }
    assert_no_failures(failures);
}

#[test]
fn split_emails() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "split_emails") {
        let got: Json = validators::split_emails(input(case)).into();
        if got != case["out"] {
            failures.push(format!("{:?}: {got} != {}", input(case), case["out"]));
        }
    }
    assert_no_failures(failures);
}

#[test]
fn validate_name() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "validate_name") {
        failures.extend(check_outcome(
            "validate_name",
            case,
            validators::validate_name(&Value::from(input(case))),
        ));
    }
    assert_no_failures(failures);
}

#[test]
fn validate_phone_number() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "validate_phone_number") {
        failures.extend(check_outcome(
            "validate_phone_number",
            case,
            validators::validate_phone_number(&Value::from(input(case))),
        ));
    }
    assert_no_failures(failures);
}

#[test]
fn urlparse() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "urlparse") {
        let got = validators::urlparse(input(case));
        let want_ok = case.get("scheme").is_some();
        match got {
            Ok(p) if want_ok => {
                let got = json!({"scheme": p.scheme, "netloc": p.netloc, "path": p.path, "params": p.params});
                let want = json!({"scheme": case["scheme"], "netloc": case["netloc"], "path": case["path"],
                    "params": case["params"]});
                if got != want {
                    failures.push(format!("{:?}: {got} != {want}", input(case)));
                }
            }
            Err(m) if !want_ok => {
                if m != case["message"].as_str().unwrap() {
                    failures.push(format!("{:?}: {m:?} != {}", input(case), case["message"]));
                }
            }
            other => failures.push(format!("{:?}: {other:?} vs {case}", input(case))),
        }
    }
    assert_no_failures(failures);
}

#[test]
fn validate_url() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "validate_url") {
        failures.extend(check_outcome(
            "validate_url",
            case,
            validators::validate_url(&Value::from(input(case))),
        ));
    }
    assert_no_failures(failures);
}

#[test]
fn iban() {
    let c = corpus();
    let mut failures = Vec::new();
    for case in cases(&c, "is_valid_iban") {
        let got: FrappeResult<bool> = Ok(validators::is_valid_iban(input(case)));
        failures.extend(check_outcome("is_valid_iban", case, got));
    }
    for case in cases(&c, "validate_iban") {
        failures.extend(check_outcome(
            "validate_iban",
            case,
            validators::validate_iban(&Value::from(input(case))),
        ));
    }
    assert_no_failures(failures);
}

fn ranges_json(r: &[(u32, u32)]) -> Json {
    r.iter().map(|(a, b)| json!([a, b])).collect()
}

/// The `\w` and NFKC tables in `validators.rs` equal the tables of the oracle interpreter.
#[test]
fn character_tables() {
    let c = corpus();
    assert_eq!(ranges_json(PY_WORD_RANGES), c["word_ranges"]);
    assert_eq!(ranges_json(NFKC_NETLOC_DANGER), c["nfkc_netloc_danger"]);
    assert_eq!(c["nfkc_compose_danger"], json!([]));
    let extra: Json = validators::IGNORECASE_EXTRA
        .iter()
        .map(|ch| json!(u32::from(*ch)))
        .collect();
    assert_eq!(c["email_atom_non_ascii"], extra);
    assert_eq!(c["email_alnum_non_ascii"], extra);
}

/// A value that is not a `str` in a Data field with options: `AttributeError` at the `str` method that upstream calls
/// (`name.strip`, `x.decode` in `urllib.parse._coerce_args`, `iban.replace`), `str()` for Phone.
#[test]
fn non_text_values() {
    let err = |r: FrappeResult<bool>| -> FrappeError { r.unwrap_err() };
    let e = err(validators::validate_name(&Value::Int(5)));
    assert_eq!(e.exc, ExcType::AttributeError);
    assert_eq!(e.message, "'int' object has no attribute 'strip'");
    let e = err(validators::validate_url(&Value::Json(json!([1]))));
    assert_eq!(e.message, "'list' object has no attribute 'decode'");
    let e = err(validators::validate_iban(&Value::Json(json!(true))));
    assert_eq!(e.message, "'bool' object has no attribute 'replace'");
    let e = err(validators::validate_phone_number(&Value::Json(
        json!({"a": "é"}),
    )));
    assert_eq!(e.message, "{'a': 'é'} is not a valid Phone Number");
    assert!(validators::validate_phone_number(&Value::Int(812)).unwrap());
    assert_eq!(
        validators::split_emails(&validators::py_cstr(&Value::Float(1.5))),
        ["1.5"]
    );
}
