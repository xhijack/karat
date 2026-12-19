//! G3-fix-u, K-M5-45 (b): `run_method("autoname")` di posisi upstream `frappe/model/naming.py:set_new_name` 141-197,
//! yaitu sesudah Document Naming Rule dan hanya bila nama masih kosong (`if not doc.name: doc.run_method("autoname")`).
//!
//! - Property Setter (`autoname` di-port): Document Naming Rule menang atas nama tetap
//!   `{doc_type}-{field_name}-{property}`; Karat lama mengunci nama di `autoname` (`flags.name_set`) dan melewati aturan.
//! - Tanpa aturan, Property Setter tetap bernama dari `autoname` lalu `validate_name` (kontrol).
//!
//! Baris Document Naming Rule uji di-commit (aturan dibaca lewat koneksi lepas dan cache L1, `naming/rule.rs`) dengan
//! kondisi yang hanya cocok untuk dokumen uji, lalu dihapus lagi (juga di awal uji). Dokumen uji tidak di-commit
//! (rollback saat `Ctx` di-drop), jadi counter aturan tidak bergeser.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-doc --test g3fixu_autoname_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_doc::{DocState, lifecycle};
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

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("bukan objek"),
    }
}

const RULE_PS: &str = "g3fixu-dnr-ps";

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// Hapus aturan uji (dan kondisinya) lalu commit.
async fn cleanup(ctx: &mut Ctx) {
    exec(
        ctx,
        "DELETE FROM `tabDocument Naming Rule Condition` WHERE `parent` = ?",
        &[Value::from(RULE_PS)],
    )
    .await;
    exec(
        ctx,
        "DELETE FROM `tabDocument Naming Rule` WHERE `name` = ?",
        &[Value::from(RULE_PS)],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// Sisipkan aturan `rule` untuk `doctype` (prefix, 3 digit, counter 0) dengan satu kondisi `field = value`.
async fn insert_rule(
    ctx: &mut Ctx,
    rule: &str,
    doctype: &str,
    prefix: &str,
    field: &str,
    value: &str,
) {
    let now = Value::from("2026-12-19 12:00:00.000000");
    exec(
        ctx,
        "INSERT INTO `tabDocument Naming Rule` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
         `docstatus`, `idx`, `document_type`, `disabled`, `priority`, `prefix`, `counter`, `prefix_digits`) \
         VALUES (?, ?, ?, 'Administrator', 'Administrator', 0, 0, ?, 0, 0, ?, 0, 3)",
        &[
            Value::from(rule),
            now.clone(),
            now.clone(),
            Value::from(doctype),
            Value::from(prefix),
        ],
    )
    .await;
    exec(
        ctx,
        "INSERT INTO `tabDocument Naming Rule Condition` (`name`, `creation`, `modified`, `modified_by`, `owner`, \
         `docstatus`, `idx`, `field`, `condition`, `value`, `parent`, `parentfield`, `parenttype`) \
         VALUES (?, ?, ?, 'Administrator', 'Administrator', 0, 1, ?, '=', ?, ?, 'conditions', \
         'Document Naming Rule')",
        &[
            Value::from(format!("{rule}-c1")),
            now.clone(),
            now,
            Value::from(field),
            Value::from(value),
            Value::from(rule),
        ],
    )
    .await;
}

async fn insert(ctx: &mut Ctx, doc: Json) -> karat_core::FrappeResult<String> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st
        .doc
        .get("name")
        .map(|v| v.to_json())
        .map_or_else(String::new, |v| {
            v.as_str().map_or_else(|| v.to_string(), str::to_owned)
        }))
}

fn property_setter(value: &str) -> Json {
    json!({
        "doctype": "Property Setter",
        "doctype_or_field": "DocField",
        "doc_type": "KT Simple",
        "field_name": "title",
        "property": "label",
        "property_type": "Data",
        "value": value,
    })
}

/// Satu uji (aturan yang di-commit dipakai bersama kedua kasus, berurutan, lalu dibersihkan sebelum assert).
#[tokio::test]
async fn g3fixu_autoname_sesudah_document_naming_rule() {
    let Some(mut setup) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    cleanup(&mut setup).await;
    insert_rule(
        &mut setup,
        RULE_PS,
        "Property Setter",
        "G3FU-PS-",
        "value",
        "G3FU label",
    )
    .await;
    setup.db.commit_and_chain().await.unwrap();

    // Property Setter: aturan menang atas nama tetap.
    let mut c = ctx().await.unwrap();
    let ps = insert(&mut c, property_setter("G3FU label")).await;
    drop(c);
    // Kontrol: tanpa aturan yang cocok, nama dari `autoname` lalu `validate_name`.
    let mut c = ctx().await.unwrap();
    let ps_plain = insert(&mut c, property_setter("G3FU lain")).await;
    drop(c);
    cleanup(&mut setup).await;

    assert_eq!(ps.as_deref().map_err(|e| e.to_string()), Ok("G3FU-PS-001"));
    assert_eq!(
        ps_plain.as_deref().map_err(|e| e.to_string()),
        Ok("KT Simple-title-label")
    );
}
