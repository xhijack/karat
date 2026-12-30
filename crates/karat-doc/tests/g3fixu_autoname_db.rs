//! G3-fix-u, K-M5-45 (b): `run_method("autoname")` at the upstream position of `frappe/model/naming.py:set_new_name`
//! 141-197, i.e. after Document Naming Rule and only when the name is still empty
//! (`if not doc.name: doc.run_method("autoname")`).
//!
//! - Property Setter (`autoname` is ported): Document Naming Rule wins over the fixed name
//!   `{doc_type}-{field_name}-{property}`; the old Karat locked the name in `autoname` (`flags.name_set`) and skipped
//!   the rule.
//! - Without a rule, a Property Setter still gets its name from `autoname` and then `validate_name` (control).
//!
//! The test's Document Naming Rule rows are committed (rules are read through a detached connection and the L1 cache,
//! `naming/rule.rs`) with a condition that only matches the test documents, and then deleted again (also at the start
//! of the test). The test documents are not committed (rollback when the `Ctx` is dropped), so the counter of the rule
//! does not move.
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
        _ => panic!("not an object"),
    }
}

const RULE_PS: &str = "g3fixu-dnr-ps";

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// Delete the test rule (and its conditions), then commit.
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

/// Insert the rule `rule` for `doctype` (prefix, 3 digits, counter 0) with one condition `field = value`.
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

/// One test (the committed rules are shared by both cases, in order, and cleaned up before the asserts).
#[tokio::test]
async fn g3fixu_autoname_after_document_naming_rule() {
    let Some(mut setup) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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

    // Property Setter: the rule wins over the fixed name.
    let mut c = ctx().await.unwrap();
    let ps = insert(&mut c, property_setter("G3FU label")).await;
    drop(c);
    // Control: without a matching rule, the name comes from `autoname`, then `validate_name`.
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
