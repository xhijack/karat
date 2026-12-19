//! G3A-1 jalur kedua (review G3 tabel verifikasi G3A-1 butir 5, K-M5-47): insert dokumen dengan field Int berisi teks
//! lebih dari 4.300 digit. Upstream `model/base_document.py:BaseDocument.get_valid_dict` meng-`cint` field Int
//! (`frappe/utils/data.py:cint`: `int(s)` menolak > `sys.int_info.default_max_str_digits` digit, `int(float(s))` = inf
//! -> `OverflowError` -> 0), jadi `POST /api/resource/KT Simple {qty: '1'*4301}` di OE 200 dengan `qty` 0. Sebelum
//! G3A-1 Karat menganggap teks itu `int` di luar i64 (`serialize.rs:cint_exact`, STUB S-DOC-20) dan menjawab 501.
//! Teks sampai 4.300 digit di luar i64 tetap D-4 S-DOC-20.
//!
//! Semua uji di transaksi request yang di-rollback saat `Ctx` di-drop (tanpa commit).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g33 cargo test -p karat-doc --test g3fixj_int_digits
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati.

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
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
                return;
            }
        }
    };
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

fn ones(n: usize) -> String {
    "1".repeat(n)
}

/// `qty` tersimpan di DB untuk dokumen `name` (transaksi yang sama).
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

/// Insert lewat `lifecycle::insert` (jalur `POST /api/resource`): teks > 4.300 digit menjadi 0 seperti OE, nol di
/// depan sebanyak 4.300 lewat `float` menjadi nilai biasa.
#[tokio::test]
async fn insert_int_lebih_dari_4300_digit() {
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
            .unwrap_or_else(|e| panic!("kasus {i} ({} karakter): {e:?}", qty.len()));
        let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
        assert_eq!(d.get("qty"), Some(&json!(want)), "kasus {i} as_dict");
        let name = st.doc.get("name").cloned().unwrap();
        assert_eq!(qty_in_db(&mut ctx, &name).await, Some(want), "kasus {i} DB");
    }
}

/// `as_dict` field Int dengan teks > 4.300 digit: 0 (sebelum G3A-1 D-4 S-DOC-20).
#[tokio::test]
async fn as_dict_int_lebih_dari_4300_digit() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "KT Types", "title": "g3fixj-cint", "count": ones(4301)});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
    assert_eq!(d.get("count"), Some(&json!(0)));
}

/// Batas tetap: 4.300 digit adalah `int` Python di luar i64, tetap D-4 S-DOC-20 (tanpa baris tersisa).
#[tokio::test]
async fn insert_int_4300_digit_tetap_d4() {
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
            .contains("nilai Int di luar i64 (int Python tak terbatas)"),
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
