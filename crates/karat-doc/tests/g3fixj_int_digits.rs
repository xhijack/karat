//! G3A-1 second path (review G3, verification table G3A-1 item 5, K-M5-47): insert of a document whose Int field holds
//! text of more than 4,300 digits. Upstream `model/base_document.py:BaseDocument.get_valid_dict` runs `cint` on Int
//! fields (`frappe/utils/data.py:cint`: `int(s)` rejects > `sys.int_info.default_max_str_digits` digits,
//! `int(float(s))` = inf -> `OverflowError` -> 0), so `POST /api/resource/KT Simple {qty: '1'*4301}` in OE gives 200
//! with `qty` 0. Before G3A-1 Karat treated that text as an `int` outside i64 (`serialize.rs:cint_exact`, STUB
//! S-DOC-20) and answered 501. Text of up to 4,300 digits outside i64 stays D-4 S-DOC-20.
//!
//! All tests run in a request transaction that is rolled back when the `Ctx` is dropped (no commit).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g33 cargo test -p karat-doc --test g3fixj_int_digits
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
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

/// `qty` stored in the DB for the document `name` (the same transaction).
async fn qty_in_db(ctx: &mut Ctx, name: &Value) -> Option<i64> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `qty` FROM `tabKT Simple` WHERE `name` = ?",
        std::slice::from_ref(name),
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| r.get("qty"))
        .and_then(Value::as_i64)
}

/// Insert through `lifecycle::insert` (the `POST /api/resource` path): text of > 4,300 digits becomes 0 as in OE, 4,300
/// leading zeros become an ordinary value through `float`.
#[tokio::test]
async fn insert_int_over_4300_digits() {
    let mut ctx = db_ctx!();
    let cases = [
        (ones(4301), 0),
        (format!("-{}", ones(4301)), 0),
        (format!("{}1", "1_".repeat(4300)), 0),
        (format!("{}7", "0".repeat(4300)), 7),
        (format!("{}42", "0".repeat(4299)), 42),
    ];
    for (i, (qty, want)) in cases.into_iter().enumerate() {
        let title = format!("g3fixj-int-{i}");
        let mut st = DocState::from_dict(
            &mut ctx,
            obj(json!({"doctype": "KT Simple", "title": title, "qty": qty})),
        )
        .await
        .unwrap();
        lifecycle::insert(&mut ctx, &mut st)
            .await
            .unwrap_or_else(|e| panic!("case {i} ({} characters): {e:?}", qty.len()));
        let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
        assert_eq!(d.get("qty"), Some(&json!(want)), "case {i} as_dict");
        let name = st.doc.get("name").cloned().unwrap();
        assert_eq!(qty_in_db(&mut ctx, &name).await, Some(want), "case {i} DB");
    }
}

/// `as_dict` of an Int field with text of > 4,300 digits: 0 (D-4 S-DOC-20 before G3A-1).
#[tokio::test]
async fn as_dict_int_over_4300_digits() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "KT Types", "title": "g3fixj-cint", "count": ones(4301)});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
    assert_eq!(d.get("count"), Some(&json!(0)));
}

/// The limit stays: 4,300 digits is a Python `int` outside i64, still D-4 S-DOC-20 (no row left behind).
#[tokio::test]
async fn insert_int_4300_digits_still_d4() {
    let mut ctx = db_ctx!();
    let mut st = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Simple", "title": "g3fixj-int-batas", "qty": ones(4300)})),
    )
    .await
    .unwrap();
    let err = lifecycle::insert(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(
        err.message
            .contains("Int value outside i64 (unbounded Python int)"),
        "{}",
        err.message
    );
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(*) AS n FROM `tabKT Simple` WHERE `title` = 'g3fixj-int-batas'",
        &[],
    )
    .await
    .unwrap();
    assert_eq!(
        rows.first()
            .and_then(|r| r.get("n"))
            .and_then(Value::as_i64),
        Some(0)
    );
}
