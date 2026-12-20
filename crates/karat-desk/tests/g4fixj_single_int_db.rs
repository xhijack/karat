//! VW-4 (G4-fix-j gelombang 5b, K-M5-86): nilai Int Single di luar i64. Upstream `database.py:get_single_value` ->
//! `utils/data.py:cast` -> `cint` dan `model/document.py:_fix_numeric_types` -> `cint` memberi `int` Python tepat;
//! Karat menjawab D-4 S-DOC-20 (501), bukan `9223372036854775807` jenuh diam seperti sebelum K-M5-86. Teks lebih dari
//! 4.300 digit bukan `int` Python (`float` inf) sehingga 0 di kedua sisi. Lima pintu baca: `frappe.client.
//! get_single_value`, `frappe.client.get_value`, `frappe.desk.form.load.getdoc`, `GET /api/resource/<dt>/<dn>`
//! (`Endpoint::V1Read`), dan `GET /api/v2/document/<dt>/<dn>` (`Endpoint::V2Read`).
//!
//! `tabSingles` KT Single `max_items` diubah di transaksi uji yang di-rollback (tanpa commit); jalur yang diuji
//! membaca `tabSingles` langsung (`singles_dict`, `get_values_from_single`; `value_cache` per transaksi), tidak ada
//! kunci cache bersama yang diisi dari transaksi itu (aturan A9, K-M5-9). Tanpa `KARAT_TEST_SITES` uji dilewati.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g42 cargo test -p karat-desk --test g4fixj_single_int_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_http::{ApiArgs, Endpoint, Registry};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    Some(ctx)
}

async fn method(reg: &Registry, ctx: &mut Ctx, name: &str, form: Json) -> FrappeResult<Json> {
    let spec = reg.get(name).unwrap().clone();
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    Ok((spec.handler)(ctx, args).await?.unwrap_or(Json::Null))
}

async fn api(reg: &Registry, ctx: &mut Ctx, ep: Endpoint) -> FrappeResult<Json> {
    let handler = reg.api_handler(ep).unwrap();
    let args = ApiArgs(vec![
        ("doctype", "KT Single".to_owned()),
        ("name", "KT Single".to_owned()),
    ]);
    Ok(handler(ctx, args).await?.unwrap_or(Json::Null))
}

/// `getdoc` menulis `frappe.response["docs"]`.
async fn getdoc(reg: &Registry, ctx: &mut Ctx) -> FrappeResult<Json> {
    ctx.response.remove("docs");
    method(
        reg,
        ctx,
        "frappe.desk.form.load.getdoc",
        json!({"doctype": "KT Single", "name": "KT Single"}),
    )
    .await?;
    Ok(ctx.response.remove("docs").unwrap_or(Json::Null))
}

/// Hasil lima pintu baca untuk nilai `max_items` sekarang.
async fn read_all(reg: &Registry, ctx: &mut Ctx) -> Vec<(&'static str, FrappeResult<Json>)> {
    vec![
        (
            "get_single_value",
            method(
                reg,
                ctx,
                "frappe.client.get_single_value",
                json!({"doctype": "KT Single", "field": "max_items"}),
            )
            .await,
        ),
        (
            "get_value",
            method(
                reg,
                ctx,
                "frappe.client.get_value",
                json!({"doctype": "KT Single", "fieldname": "max_items"}),
            )
            .await,
        ),
        ("getdoc", getdoc(reg, ctx).await),
        ("api/resource", api(reg, ctx, Endpoint::V1Read).await),
        ("api/v2/document", api(reg, ctx, Endpoint::V2Read).await),
    ]
}

#[tokio::test]
async fn g4fixj_single_int_di_luar_i64_d4() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let set = |v: String| {
        (
            "UPDATE `tabSingles` SET `value` = ? WHERE `doctype` = 'KT Single' AND `field` = 'max_items'",
            v,
        )
    };
    let mut results = Vec::new();
    for (digits, d4) in [(25, true), (400, true), (4301, false)] {
        let (sql, v) = set("1".repeat(digits));
        karat_db::execute(&mut ctx.db, sql, &[Value::from(v.as_str())])
            .await
            .unwrap();
        results.push((digits, d4, read_all(&reg, &mut ctx).await));
    }
    ctx.db.rollback_and_chain().await.unwrap();
    for (digits, d4, outs) in results {
        for (door, out) in outs {
            if d4 {
                let err = out.expect_err(door);
                assert_eq!(
                    err.exc,
                    ExcType::NotImplementedError,
                    "{digits} digit {door}: {err:?}"
                );
                assert!(err.message.contains("di luar i64"), "{door}: {err:?}");
            } else {
                let got = out.unwrap_or_else(|e| panic!("{digits} digit {door}: {e:?}"));
                let text = got.to_string();
                let zero = match door {
                    "get_single_value" => got == json!(0),
                    _ => text.contains("\"max_items\":0"),
                };
                assert!(zero, "{digits} digit {door}: {text}");
            }
        }
    }
}

/// VW-4 jalur meta: `Meta.apply_property_setters` -> `cast(property_type, value)` (`karat-meta` `loader.rs`). Property
/// Setter Int di luar i64 membuat meta DocType itu D-4 S-DOC-20 (radius seluruh DocType, tidak diam; residu tercatat
/// di S-DOC-20), bukan `columns` jenuh `i64::MAX`; 4.301 digit 0 seperti upstream. `load_meta` tanpa cache, baris
/// Property Setter uji di transaksi yang di-rollback.
#[tokio::test]
async fn g4fixj_property_setter_int_di_luar_i64_d4() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut outs = Vec::new();
    for (i, digits) in [25usize, 400, 4301].into_iter().enumerate() {
        let name = format!("g4fixj-vw4-ps-{i}");
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabProperty Setter` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
             `idx`, `is_system_generated`, `doctype_or_field`, `doc_type`, `field_name`, `property`, \
             `property_type`, `value`) VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0, 0, \
             'DocField', 'KT Simple', 'title', 'columns', 'Int', ?)",
            &[Value::from(name.as_str()), Value::from("1".repeat(digits).as_str())],
        )
        .await
        .unwrap();
        let meta = karat_meta::loader::load_meta(&mut ctx, "KT Simple").await;
        outs.push((
            digits,
            meta.map(|m| m.get_field("title").and_then(|d| d.get("columns").cloned())),
        ));
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabProperty Setter` WHERE `name` = ?",
            &[Value::from(name.as_str())],
        )
        .await
        .unwrap();
    }
    ctx.db.rollback_and_chain().await.unwrap();
    for (digits, out) in outs {
        if digits == 4301 {
            assert_eq!(out.unwrap(), Some(Value::Int(0)), "{digits}");
        } else {
            let err = karat_core::FrappeError::from(out.unwrap_err());
            assert_eq!(err.exc, ExcType::NotImplementedError, "{digits}: {err:?}");
            assert!(err.message.contains("di luar i64"), "{err:?}");
        }
    }
}
