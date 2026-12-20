//! K-M5-63 c (lajur G4-fix-j): field Check berisi teks bilangan bulat sah 310..4.300 digit. Upstream
//! `model/document.py:get_valid_dict` menulis `1 if cint(value) else 0`, dan `frappe/utils/data.py:cint('1'*400)` adalah
//! `int` Python besar bukan nol, jadi oracle menyimpan 1. Sebelum G4-fix-j `cint` i64 Karat memberi 0 diam (`int()`
//! gagal di i64 lalu `float(s)` = inf). Kini `cint` jenuh dengan tanda yang sama (S-DOC-20); teks lebih dari 4.300 digit
//! bukan `int` Python dan tetap 0 (G3A-1).
//!
//! Semua uji di transaksi request yang di-rollback saat `Ctx` di-drop (tanpa commit). Nama dokumen unik per kasus
//! dan tidak ada kunci cache bersama yang diisi dari transaksi yang belum commit (aturan A9, K-M5-9).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g42 cargo test -p karat-doc --test g4fixj_cint_check
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati.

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

/// Kasus Check: teks dan nilai `1 if cint(value) else 0` Python.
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
async fn as_dict_check_int_besar() {
    let mut ctx = db_ctx!();
    for (i, (flag, want)) in cases().into_iter().enumerate() {
        let doc = json!({"doctype": "KT Types", "title": "g4fixj-cint", "flag": flag});
        let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
        let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
        assert_eq!(d.get("flag"), Some(&json!(want)), "kasus {i}");
    }
}

/// Insert lewat `lifecycle::insert` (jalur `POST /api/resource`): nilai `flag` di DB sama dengan oracle.
#[tokio::test]
async fn insert_check_int_besar() {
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
            .unwrap_or_else(|e| panic!("kasus {i}: {e:?}"));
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
        assert_eq!(got, Some(want), "kasus {i} DB");
    }
}

/// K-M5-82 d: `validate::cast_fieldtype` Int/Check (`_sync_autoname_field`, `Document.get_value` di update after
/// submit) = `cint(value)` Python tanpa batas. Hasil di luar i64 D-4 S-DOC-20 (sebelumnya jenuh diam ke `i64::MAX`);
/// teks lebih dari 4.300 digit bukan `int` Python, `float` inf, jadi 0 seperti oracle.
#[tokio::test]
async fn cast_fieldtype_int_check_di_luar_i64() {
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
                err.message.contains("S-DOC-20") || err.message.contains("di luar i64"),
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
