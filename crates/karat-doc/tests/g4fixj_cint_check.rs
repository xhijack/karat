//! K-M5-63 c (lane G4-fix-j): a Check field with valid integer text of 310..4,300 digits. Upstream
//! `model/document.py:get_valid_dict` writes `1 if cint(value) else 0`, and `frappe/utils/data.py:cint('1'*400)` is a
//! large non-zero Python `int`, so the oracle stores 1. Before G4-fix-j Karat's i64 `cint` silently gave 0 (`int()`
//! fails in i64, then `float(s)` = inf). Now `cint` saturates with the same sign (S-DOC-20); text of more than 4,300
//! digits is not a Python `int` and stays 0 (G3A-1).
//!
//! All tests run in a request transaction that is rolled back when the `Ctx` is dropped (no commit). The document name
//! is unique per case and no shared cache key is filled from an uncommitted transaction (rule A9, K-M5-9).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g42 cargo test -p karat-doc --test g4fixj_cint_check
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_doc::lifecycle;
use karat_doc::{AsDict, DocState};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

macro_rules! db_ctx {
    () => {
        match ctx().await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

fn ones(n: usize) -> String {
    "1".repeat(n)
}

/// Check cases: the text and the value of Python `1 if cint(value) else 0`.
fn cases() -> Vec<(String, i64)> {
    vec![
        (ones(400), 1),
        (format!("-{}", ones(400)), 1),
        (ones(4300), 1),
        (format!("{}1", "1_".repeat(399)), 1),
        ("0".repeat(400), 0),
        (format!("{}1", "0".repeat(399)), 1),
        (ones(4301), 0),
    ]
}

/// `as_dict` (`get_valid_dict`) KT Types `flag` (Check).
#[tokio::test]
async fn as_dict_large_int_check() {
    let mut ctx = db_ctx!();
    for (i, (flag, want)) in cases().into_iter().enumerate() {
        let doc = json!({"doctype": "KT Types", "title": "g4fixj-cint", "flag": flag});
        let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
        let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
        assert_eq!(d.get("flag"), Some(&json!(want)), "case {i}");
    }
}

/// Insert through `lifecycle::insert` (the `POST /api/resource` path): the value of `flag` in the DB equals the oracle.
#[tokio::test]
async fn insert_large_int_check() {
    let mut ctx = db_ctx!();
    for (i, (flag, want)) in cases().into_iter().enumerate() {
        let name = format!("g4fixj-cint-check-{i}");
        let mut st = DocState::from_dict(
            &mut ctx,
            obj(json!({"doctype": "KT Types", "name": name, "title": name, "flag": flag})),
        )
        .await
        .unwrap();
        lifecycle::insert(&mut ctx, &mut st)
            .await
            .unwrap_or_else(|e| panic!("case {i}: {e:?}"));
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `flag` FROM `tabKT Types` WHERE `name` = ?",
            &[Value::from(name.as_str())],
        )
        .await
        .unwrap();
        let got = rows
            .first()
            .and_then(|r| r.get("flag"))
            .and_then(Value::as_i64);
        assert_eq!(got, Some(want), "case {i} DB");
    }
}

/// K-M5-82 d: `validate::cast_fieldtype` for Int/Check (`_sync_autoname_field`, `Document.get_value` in update after
/// submit) = Python's unbounded `cint(value)`. A result outside i64 is D-4 S-DOC-20 (previously it saturated silently
/// to `i64::MAX`); text of more than 4,300 digits is not a Python `int`, `float` gives inf, so 0 like the oracle.
#[tokio::test]
async fn cast_fieldtype_int_check_outside_i64() {
    let ctx = db_ctx!();
    for ft in ["Int", "Check"] {
        for v in [
            ones(25),
            ones(400),
            format!("-{}", ones(400)),
            "1e30".into(),
        ] {
            let err = karat_doc::validate::cast_fieldtype(&ctx, ft, &Value::from(v.as_str()))
                .expect_err(ft);
            assert_eq!(
                err.exc,
                karat_core::ExcType::NotImplementedError,
                "{ft} {err:?}"
            );
            assert!(
                err.message.contains("S-DOC-20") || err.message.contains("outside i64"),
                "{err:?}"
            );
        }
        for (v, want) in [
            (ones(4301), 0),
            ("9223372036854775807".to_owned(), i64::MAX),
            (" 3.9 ".to_owned(), 3),
        ] {
            assert_eq!(
                karat_doc::validate::cast_fieldtype(&ctx, ft, &Value::from(v.as_str())).unwrap(),
                Value::Int(want),
                "{ft}"
            );
        }
    }
}
