//! VW-4 (G4-fix-j wave 5b, K-M5-86): Int values of a Single outside i64. Upstream `database.py:get_single_value` ->
//! `utils/data.py:cast` -> `cint` and `model/document.py:_fix_numeric_types` -> `cint` give an exact Python `int`;
//! Karat answers D-4 S-DOC-20 (501), not a silently saturated `9223372036854775807` as before K-M5-86. Text of more
//! than 4,300 digits is not a Python `int` (`float` inf), so it is 0 on both sides. The five read entry points:
//! `frappe.client. get_single_value`, `frappe.client.get_value`, `frappe.desk.form.load.getdoc`,
//! `GET /api/resource/<dt>/<dn>` (`Endpoint::V1Read`), and `GET /api/v2/document/<dt>/<dn>` (`Endpoint::V2Read`).
//!
//! `max_items` of KT Single in `tabSingles` is changed in a test transaction that is rolled back (no commit); the
//! paths under test read `tabSingles` directly (`singles_dict`, `get_values_from_single`; `value_cache` per
//! transaction), and no shared cache key is filled from that transaction (rule A9, K-M5-9). Without
//! `KARAT_TEST_SITES` the tests are skipped.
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

/// `getdoc` writes `frappe.response["docs"]`.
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

/// Results of the five read entry points for the current `max_items` value.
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
async fn g4fixj_single_int_outside_i64_d4() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
                assert!(err.message.contains("outside i64"), "{door}: {err:?}");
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

/// VW-4, meta path: `Meta.apply_property_setters` -> `cast(property_type, value)` (`karat-meta` `loader.rs`). An
/// Int Property Setter outside i64 makes the meta of that DocType D-4 S-DOC-20 (reach: the whole DocType, not
/// silent; the residue is recorded in S-DOC-20), not a saturated `i64::MAX` in `columns`; 4,301 digits give 0 as
/// upstream. `load_meta` without cache, the test's Property Setter row in a transaction that is rolled back.
#[tokio::test]
async fn g4fixj_property_setter_int_outside_i64_d4() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
            assert!(err.message.contains("outside i64"), "{err:?}");
        }
    }
}
