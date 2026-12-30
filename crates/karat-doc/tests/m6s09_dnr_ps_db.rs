//! M6 S9 phase 1: the Document Naming Rule controller (`naming/rule.rs`) and rejecting Property Setter Int/Check values
//! outside i64 (DEV-78, `custom/property_setter.rs`, `custom/customize_form.rs`).
//!
//! The messages and order of Document Naming Rule were measured on the ephemeral oracle of this stage (22 Dec 2026,
//! scenario `scenarios/write/naming/dnr_property_setter_controller.yaml`, `docs/m6/handoff-s09.md`). The DEV-78
//! rejection has no upstream equivalent; what was measured there is only the values that must still be accepted.
//!
//! All writes use a transaction that is rolled back, except [`committed_rule_visible_to_other_request`], which
//! commits one rule (its condition only matches the test documents) and then deletes it again.
//!
//! ```sh
//! KARAT_DB=karat_m6s09 KARAT_SITES_DIR=var/sites-karat_m6s09 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-doc --test m6s09_dnr_ps_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, Invalidate};
use karat_core::{CacheKind, Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::custom::customize_form;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{AsDict, DocState, lifecycle};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const DNR: &str = "Document Naming Rule";
const PS: &str = "Property Setter";
const DT: &str = "KT Simple";

/// The tests in this file use the same Property Setter names, and one test commits a rule (which invalidates the L1 of
/// all requests); they run one after another.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    Some(request(sites.get("karat.localhost").await.unwrap()).await)
}

/// An Administrator request on `site`.
async fn request(site: Arc<karat_core::Site>) -> Ctx {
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
    // Deleting a document enqueues `delete_dynamic_links`; the job is not run here.
    let mut reg = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    ctx
}

/// Another request in the same process: the same `Site`, so its L1 and epoch are shared (a new `Sites` registry has its
/// own L1, so the invalidation would not be tested).
async fn another_request(ctx: &Ctx) -> Ctx {
    request(ctx.site.clone()).await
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

async fn insert(ctx: &mut Ctx, doc: Json) -> Result<String, FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st.doc.name().unwrap_or_default().to_owned())
}

/// Load `doctype/name`, apply `set`, save (`frappe.get_doc(...).update(set).save()`).
async fn update(ctx: &mut Ctx, doctype: &str, name: &str, set: Json) -> Result<(), FrappeError> {
    let loaded = karat_doc::get_doc(ctx, doctype, name, false)
        .await?
        .expect("the document exists");
    let mut doc = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default())?;
    doc.extend(obj(set));
    let mut st = DocState::from_dict(ctx, doc).await?;
    lifecycle::save(ctx, &mut st).await
}

async fn remove(ctx: &mut Ctx, doctype: &str, name: &str) -> Result<(), FrappeError> {
    delete_doc(ctx, doctype, &Value::from(name), &DeleteOpts::default())
        .await
        .map(|_| ())
}

async fn rows(ctx: &mut Ctx, sql: &str, params: &[Value]) -> Vec<karat_db::Row> {
    karat_db::sql(&mut ctx.db, sql, params).await.unwrap()
}

/// Runs the transaction's ready queue like the karat-http runner: `Bus` raises the L1 epoch of this process.
fn run_ready(ctx: &mut Ctx) -> Vec<CacheKind> {
    let mut kinds = Vec::new();
    for item in ctx.db.take_ready() {
        if let AfterCommit::Invalidate(Invalidate::Bus(m)) = item {
            ctx.site.epochs.bump(m.kind);
            kinds.push(m.kind);
        }
    }
    kinds
}

// --- Document Naming Rule ---

fn rule(prefix: &str, conditions: Json) -> Json {
    json!({
        "doctype": DNR, "document_type": DT, "priority": 77, "prefix": prefix, "prefix_digits": 3,
        "conditions": conditions,
    })
}

fn cond(field: &str, value: &str) -> Json {
    json!({"field": field, "condition": "=", "value": value})
}

fn simple(title: &str) -> Json {
    json!({"doctype": DT, "title": title})
}

fn assert_throw(e: &FrappeError, message: &str) {
    assert_eq!(e.exc, ExcType::ValidationError, "{e:?}");
    assert_eq!(e.message, message);
}

const M: &str = "is not a field of doctype <strong>KT Simple</strong>";

/// `validate_fields_in_conditions`: a new document and a changed `document_type` check the conditions; other saves do
/// not.
#[tokio::test]
async fn condition_fields_checked_when_document_type_changes() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let foreign = json!([cond("title", "x"), cond("tidak_ada", "x")]);
    let e = insert(&mut ctx, rule("KTS9-", foreign.clone()))
        .await
        .unwrap_err();
    assert_throw(&e, &format!("<strong>tidak_ada</strong> {M}"));
    // Standard fields are not in `meta.fields`.
    let e = insert(&mut ctx, rule("KTS9-", json!([cond("owner", "x")])))
        .await
        .unwrap_err();
    assert_throw(&e, &format!("<strong>owner</strong> {M}"));

    let name = insert(&mut ctx, rule("KTS9-", json!([cond("title", "s9-a")])))
        .await
        .unwrap();
    // Unchanged `document_type`: a foreign condition is accepted.
    update(&mut ctx, DNR, &name, json!({"conditions": foreign}))
        .await
        .unwrap();
    let e = update(
        &mut ctx,
        DNR,
        &name,
        json!({"document_type": "KT Submittable"}),
    )
    .await
    .unwrap_err();
    assert_throw(
        &e,
        "<strong>tidak_ada</strong> is not a field of doctype <strong>KT Submittable</strong>",
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `validate_duplicate`: the same priority and set of conditions is rejected; an inactive rule, another priority, other
/// conditions, and `in_fixtures` are accepted; activating a duplicate rule is rejected.
#[tokio::test]
async fn duplicate_rule_rejected() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let c = json!([cond("title", "s9-a"), cond("status", "Open")]);
    let reversed = json!([cond("status", "Open"), cond("title", "s9-a")]);
    let first = insert(&mut ctx, rule("KTS9-", c.clone())).await.unwrap();

    let duplicate = |v: Json| rule("KTS9B-", v);
    let e = insert(&mut ctx, duplicate(reversed.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::ValidationError);
    assert!(
        e.message.starts_with("Document Naming Rule <a href=\"")
            && e.message.ends_with(&format!(
                ">{first}</a> already has the same priority and conditions"
            )),
        "{}",
        e.message
    );

    let mut inactive = duplicate(c.clone());
    inactive["disabled"] = json!(1);
    let off = insert(&mut ctx, inactive).await.unwrap();
    let e = update(&mut ctx, DNR, &off, json!({"disabled": 0}))
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::ValidationError);

    let mut with_priority = duplicate(c.clone());
    with_priority["priority"] = json!(78);
    insert(&mut ctx, with_priority).await.unwrap();
    insert(&mut ctx, duplicate(json!([cond("title", "s9-a")])))
        .await
        .unwrap();

    ctx.flags.in_fixtures = true;
    insert(&mut ctx, duplicate(c)).await.unwrap();
    ctx.flags.in_fixtures = false;
    // Saving the rule itself is not a duplicate (`name != self.name`).
    let own = insert(&mut ctx, rule("KTS9C-", json!([cond("status", "Closed")])))
        .await
        .unwrap();
    update(&mut ctx, DNR, &own, json!({"prefix": "KTS9D-"}))
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// An uncommitted rule is used in the same transaction, does not go into L1, and is gone after the rollback. L1 is
/// filled first so that dropping it is really tested.
#[tokio::test]
async fn uncommitted_rule_and_rollback() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut another = another_request(&ctx).await;
    let hash = insert(&mut ctx, simple("s9-tx")).await.unwrap();
    assert!(!hash.starts_with("KTS9T-"), "{hash}");
    let name = insert(&mut ctx, rule("KTS9T-", json!([cond("title", "s9-tx")])))
        .await
        .unwrap();
    assert_eq!(
        insert(&mut ctx, simple("s9-tx")).await.unwrap(),
        "KTS9T-001"
    );
    // Another request in the same process does not see that rule.
    let n = insert(&mut another, simple("s9-tx")).await.unwrap();
    assert!(!n.starts_with("KTS9T-"), "{n}");
    another.db.rollback_and_chain().await.unwrap();

    update(&mut ctx, DNR, &name, json!({"prefix": "KTS9U-"}))
        .await
        .unwrap();
    assert_eq!(
        insert(&mut ctx, simple("s9-tx")).await.unwrap(),
        "KTS9U-002"
    );
    remove(&mut ctx, DNR, &name).await.unwrap();
    let n = insert(&mut ctx, simple("s9-tx")).await.unwrap();
    assert!(!n.starts_with("KTS9"), "{n}");

    ctx.db.rollback_and_chain().await.unwrap();
    assert!(
        run_ready(&mut ctx).contains(&CacheKind::Meta),
        "invalidation after a rollback"
    );
    let n = insert(&mut another, simple("s9-tx")).await.unwrap();
    assert!(!n.starts_with("KTS9"), "{n}");
    another.db.rollback_and_chain().await.unwrap();
}

/// After the commit, another request whose L1 already holds the old list uses the new rule; after it is deleted, no
/// longer.
#[tokio::test]
async fn committed_rule_visible_to_other_request() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut another = another_request(&ctx).await;
    let q = "SELECT `name` FROM `tabDocument Naming Rule` WHERE `prefix` = 'KTS9K-'";
    for r in rows(&mut ctx, q, &[]).await {
        let name = r["name"].to_json().as_str().unwrap_or_default().to_owned();
        remove(&mut ctx, DNR, &name).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    run_ready(&mut ctx);

    let before = insert(&mut another, simple("s9-commit")).await.unwrap();
    another.db.rollback_and_chain().await.unwrap();
    let name = insert(
        &mut ctx,
        rule("KTS9K-", json!([cond("title", "s9-commit")])),
    )
    .await
    .unwrap();
    // Another request refills L1 from the old committed data between the save and the commit.
    let in_between = insert(&mut another, simple("s9-commit")).await.unwrap();
    another.db.rollback_and_chain().await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let kinds = run_ready(&mut ctx);
    let after = insert(&mut another, simple("s9-commit")).await.unwrap();
    another.db.rollback_and_chain().await.unwrap();

    remove(&mut ctx, DNR, &name).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    run_ready(&mut ctx);
    let removed = insert(&mut another, simple("s9-commit")).await.unwrap();
    another.db.rollback_and_chain().await.unwrap();

    assert!(!before.starts_with("KTS9K-"), "{before}");
    assert!(!in_between.starts_with("KTS9K-"), "{in_between}");
    assert!(kinds.contains(&CacheKind::Meta), "{kinds:?}");
    assert_eq!(after, "KTS9K-001");
    assert!(!removed.starts_with("KTS9K-"), "{removed}");
}

/// DEV-79: a rule that was moved to another DocType no longer names documents of the old DocType. Upstream `on_update`
/// only drops the rule list of the new DocType, so in OE (22 Dec 2026) documents of the old DocType are still named by
/// that rule.
#[tokio::test]
async fn rule_moved_to_other_doctype() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let name = insert(&mut ctx, rule("KTS9P-", json!([]))).await.unwrap();
    assert_eq!(
        insert(&mut ctx, simple("s9-pindah")).await.unwrap(),
        "KTS9P-001"
    );
    update(&mut ctx, DNR, &name, json!({"document_type": "KT Public"}))
        .await
        .unwrap();
    let n = insert(&mut ctx, simple("s9-pindah")).await.unwrap();
    assert!(!n.starts_with("KTS9P-"), "{n}");
    let n = insert(
        &mut ctx,
        json!({"doctype": "KT Public", "title": "s9-pindah"}),
    )
    .await
    .unwrap();
    assert_eq!(n, "KTS9P-002");
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

/// `prefix_digits` has no limit: a name of 140 characters is accepted, anything longer (also a width above `u16::MAX`)
/// is rejected by the `name` column with a MariaDB `DataError` as upstream, not a panic (scenario
/// `dnr_property_setter_digits.yaml`).
#[tokio::test]
async fn prefix_digits_exceed_name_column() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    for (digits, accepted) in [(134, true), (135, false), (65_535, false), (70_000, false)] {
        let mut r = rule("KTS9W-", json!([]));
        r["prefix_digits"] = json!(digits);
        insert(&mut ctx, r).await.unwrap();
        let outcome = insert(&mut ctx, simple("s9-lebar")).await;
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx);
        match outcome {
            Ok(name) => {
                assert!(accepted, "{digits}");
                assert_eq!(name, format!("KTS9W-{}1", "0".repeat(digits - 1)));
                assert_eq!(name.len(), 140);
            }
            Err(e) => {
                assert!(!accepted, "{digits}: {e:?}");
                assert_eq!(e.exc, ExcType::MySqlDataError, "{e:?}");
                assert!(
                    e.message.contains("Data too long for column 'name'"),
                    "{}",
                    e.message
                );
            }
        }
    }
}

// --- Property Setter outside i64 (DEV-78) ---

fn ps(property: &str, property_type: &str, value: &str) -> Json {
    json!({
        "doctype": PS, "doctype_or_field": "DocField", "doc_type": DT, "field_name": "title",
        "property": property, "property_type": property_type, "value": value,
    })
}

const PS_NAME: &str = "KT Simple-title-length";

async fn stored(ctx: &mut Ctx, name: &str) -> Option<String> {
    let r = rows(
        ctx,
        "SELECT `value` FROM `tabProperty Setter` WHERE `name` = ?",
        &[Value::from(name)],
    )
    .await;
    r.first()
        .and_then(|r| r["value"].to_json().as_str().map(str::to_owned))
}

async fn length_in_meta(ctx: &mut Ctx) -> Result<i64, FrappeError> {
    let meta = karat_meta::get_meta_uncached(ctx, DT).await?;
    Ok(karat_core::meta::value_cint(
        meta.get_field("title").and_then(|f| f.get("length")),
    ))
}

fn assert_range(e: &FrappeError, property: &str) {
    assert_throw(
        e,
        &format!(
            "KT Simple <strong>{property}</strong>: Value is outside the supported integer range \
             (-9223372036854775808 to 9223372036854775807)"
        ),
    );
}

/// Limit values of K-M6-18: i64::MIN and i64::MAX are accepted and read back exactly; one beyond them, 25 digits, 4,300
/// digits, and the float form are rejected; text that is not a number and 4,301 digits become 0 (measured in OE).
#[tokio::test]
async fn i64_boundary_values() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let ones = |n: usize| "1".repeat(n);
    for (value, want) in [
        ("9223372036854775807".to_owned(), i64::MAX),
        ("-9223372036854775808".to_owned(), i64::MIN),
        (ones(4301), 0),
        ("abc".to_owned(), 0),
        (String::new(), 0),
        ("  12 ".to_owned(), 12),
        ("1_000".to_owned(), 1000),
        ("true".to_owned(), 1),
    ] {
        insert(&mut ctx, ps("length", "Int", &value))
            .await
            .unwrap_or_else(|e| panic!("{value:.30}: {e:?}"));
        assert_eq!(length_in_meta(&mut ctx).await.unwrap(), want, "{value:.30}");
    }
    let before = stored(&mut ctx, PS_NAME).await;
    assert_eq!(before.as_deref(), Some("true"));
    for value in [
        "9223372036854775808".to_owned(),
        "-9223372036854775809".to_owned(),
        ones(25),
        ones(4300),
        "1e30".to_owned(),
    ] {
        for (property, ty) in [("length", "Int"), ("bold", "Check")] {
            let e = insert(&mut ctx, ps(property, ty, &value))
                .await
                .expect_err(&format!("{value:.30} {ty}"));
            assert_range(&e, property);
        }
    }
    // The old Property Setter is not deleted by a rejected new document, even when the transaction has not been rolled
    // back yet.
    assert_eq!(stored(&mut ctx, PS_NAME).await, before);
    assert_eq!(length_in_meta(&mut ctx).await.unwrap(), 1);
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

/// Only `property_type` Int/Check is checked, also at DocType level and when an old document is saved again.
#[tokio::test]
async fn only_int_check_and_change_path() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let big = "99999999999999999999";
    for ty in ["Data", "Small Text", "Float", "Long Int"] {
        insert(&mut ctx, ps("description", ty, big))
            .await
            .unwrap_or_else(|e| panic!("{ty}: {e:?}"));
    }
    let mut dt = ps("max_attachments", "Int", big);
    dt["doctype_or_field"] = json!("DocType");
    dt["field_name"] = Json::Null;
    let e = insert(&mut ctx, dt).await.unwrap_err();
    assert_range(&e, "max_attachments");

    let name = insert(&mut ctx, ps("length", "Int", "200")).await.unwrap();
    let e = update(&mut ctx, PS, &name, json!({"value": big}))
        .await
        .unwrap_err();
    assert_range(&e, "length");
    assert_eq!(stored(&mut ctx, &name).await.as_deref(), Some("200"));
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

/// Write the Property Setter row `field_name.property` like Frappe (without Karat's check), in this transaction.
async fn plant_row(ctx: &mut Ctx, field_name: &str, property: &str) -> String {
    let mut doc = ps(property, "Int", "30");
    doc["field_name"] = json!(field_name);
    let name = insert(ctx, doc).await.unwrap();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabProperty Setter` SET `value` = '99999999999999999999' WHERE `name` = ?",
        &[Value::from(name.as_str())],
    )
    .await
    .unwrap();
    karat_meta::cache::clear_doctype_cache(ctx, DT)
        .await
        .unwrap();
    name
}

/// An old row outside i64 (from Frappe) stays D-4 S-DOC-20 when the meta is loaded, and can still be corrected to a
/// valid value or deleted. For `length`, `validate` itself loads the meta that gives that D-4.
#[tokio::test]
async fn old_rows_can_be_fixed_and_deleted() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    for property in ["length", "columns"] {
        let name = plant_row(&mut ctx, "title", property).await;
        let e = length_in_meta(&mut ctx).await.unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError, "{property}");
        update(&mut ctx, PS, &name, json!({"value": "40"}))
            .await
            .unwrap_or_else(|e| panic!("fix {property}: {e:?}"));
        assert_eq!(stored(&mut ctx, &name).await.as_deref(), Some("40"));
        length_in_meta(&mut ctx).await.unwrap();

        let name = plant_row(&mut ctx, "title", property).await;
        assert!(length_in_meta(&mut ctx).await.is_err());
        // A new document for the same property replaces the old row (`delete_property_setter`).
        insert(&mut ctx, ps(property, "Int", "50")).await.unwrap();
        assert_eq!(stored(&mut ctx, &name).await.as_deref(), Some("50"));
        length_in_meta(&mut ctx).await.unwrap();

        let name = plant_row(&mut ctx, "title", property).await;
        remove(&mut ctx, PS, &name)
            .await
            .unwrap_or_else(|e| panic!("delete {property}: {e:?}"));
        assert_eq!(stored(&mut ctx, &name).await, None);
        length_in_meta(&mut ctx).await.unwrap();
    }
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

/// The decimal length limit is still checked although the meta is D-4: `length` 100 on a Currency field whose row is
/// broken is rejected.
#[tokio::test]
async fn currency_length_fix_still_limited() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let name = plant_row(&mut ctx, "rate", "length").await;
    let e = update(&mut ctx, PS, &name, json!({"value": "100"}))
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::ValidationError, "{e:?}");
    assert!(
        e.message.ends_with("must be between 21 and 65"),
        "{}",
        e.message
    );
    update(&mut ctx, PS, &name, json!({"value": "30"}))
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

/// `validate_decimal_length` returns early during install and migrate (`doctype.py:validate_decimal_length`).
#[tokio::test]
async fn decimal_length_skipped_during_install_and_migrate() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut doc = ps("length", "Int", "100");
    doc["field_name"] = json!("rate");
    let e = insert(&mut ctx, doc.clone()).await.unwrap_err();
    assert!(
        e.message.ends_with("must be between 21 and 65"),
        "{}",
        e.message
    );
    ctx.flags.in_migrate = true;
    insert(&mut ctx, doc.clone()).await.unwrap();
    ctx.flags.in_migrate = false;
    ctx.flags.in_install = Some("karat_fixtures".into());
    insert(&mut ctx, doc).await.unwrap();
    ctx.flags.in_install = None;
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}

// --- Customize Form (DEV-78) ---

/// Customize Form of `dt` after `fetch_to_customize`.
async fn customize(ctx: &mut Ctx, dt: &str) -> DocState {
    let mut st = DocState::new_doc(ctx, "Customize Form").await.unwrap();
    st.doc.set("doc_type", Value::from(dt));
    customize_form::fetch_to_customize(ctx, &mut st)
        .await
        .unwrap();
    st
}

/// Property Setters, Custom Fields, and table columns of `dt`.
async fn state(ctx: &mut Ctx, dt: &str) -> Vec<Vec<karat_db::Row>> {
    let mut out = Vec::new();
    for (q, p) in [
        (
            "SELECT `name`, `value` FROM `tabProperty Setter` WHERE `doc_type` = ? ORDER BY `name`",
            dt.to_owned(),
        ),
        (
            "SELECT `name`, `fieldtype` FROM `tabCustom Field` WHERE `dt` = ? ORDER BY `name`",
            dt.to_owned(),
        ),
        (
            "SELECT `COLUMN_NAME` FROM `information_schema`.`COLUMNS` WHERE `TABLE_SCHEMA` = DATABASE() \
             AND `TABLE_NAME` = ? ORDER BY `ORDINAL_POSITION`",
            format!("tab{dt}"),
        ),
    ] {
        out.push(rows(ctx, q, &[Value::from(p.as_str())]).await);
    }
    out
}

fn child<'a>(st: &'a mut DocState, key: &str, i: usize) -> &'a mut karat_core::Document {
    st.doc.children.get_mut(key).unwrap().get_mut(i).unwrap()
}

fn index_of(st: &DocState, fieldname: &str) -> usize {
    st.doc.children["fields"]
        .iter()
        .position(|r| r.get("fieldname") == Some(&Value::from(fieldname)))
        .unwrap()
}

/// One Customize Form request that adds a Custom Field (ALTER TABLE, implicit commit) and also sets a value
/// outside i64 for a DocType property, a field row, or `hidden` of a Link row: 417 and no new Custom Field, column, or
/// Property Setter, also without relying on the rollback.
#[tokio::test]
async fn customize_form_rejected_before_first_write() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let q = "SELECT `parent` FROM `tabDocType Link` WHERE `custom` = 0 AND `parenttype` = 'DocType' \
             AND `parent` IN (SELECT `name` FROM `tabDocType` WHERE `issingle` = 0 AND `istable` = 0 \
             AND `custom` = 0) ORDER BY `parent` LIMIT 50";
    let berlink = rows(&mut ctx, q, &[])
        .await
        .iter()
        .map(|r| r["parent"].to_json().as_str().unwrap().to_owned())
        .find(|dt| !karat_core::model::CORE_DOCTYPES.contains(&dt.as_str()))
        .expect("standard DocType with a DocType Link");
    let big = Value::from("99999999999999999999");
    for (dt, place, property) in [
        (DT.to_owned(), "doctype", "max_attachments"),
        (DT.to_owned(), "fields", "columns"),
        (DT.to_owned(), "fields", "bold"),
        (berlink, "links", "hidden"),
    ] {
        let before = state(&mut ctx, &dt).await;
        let mut st = customize(&mut ctx, &dt).await;
        match place {
            "doctype" => st.doc.set(property, big.clone()),
            "fields" => {
                let i = index_of(&st, "title");
                child(&mut st, "fields", i).set(property, big.clone());
            }
            other => child(&mut st, other, 0).set(property, big.clone()),
        }
        let mut new = karat_core::Document::new("Customize Form Field");
        for (k, v) in [
            ("fieldname", Value::from("custom_s9_uji")),
            ("label", Value::from("S9 Uji")),
            ("fieldtype", Value::from("Data")),
            ("is_custom_field", Value::Int(1)),
        ] {
            new.set(k, v);
        }
        st.doc.children.get_mut("fields").unwrap().push(new);
        let e = customize_form::save_customization(&mut ctx, &mut st)
            .await
            .expect_err(&format!("{dt} {place}.{property}"));
        let without_rollback = state(&mut ctx, &dt).await;
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx);
        assert_eq!(e.exc, ExcType::ValidationError, "{e:?}");
        assert!(
            e.message
                .contains(&format!("<strong>{property}</strong>: Value is outside")),
            "{}",
            e.message
        );
        assert_eq!(without_rollback, before, "{dt} {place}.{property}");
    }
}

/// A numeric JSON value (not text) outside i64 is rejected too: upstream stores `1e20` as the text `1e20`.
#[tokio::test]
async fn customize_form_json_numbers() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    for (property, value) in [
        ("bold", json!(1e20)),
        ("permlevel", json!(18_446_744_073_709_551_615_u64)),
    ] {
        let mut st = customize(&mut ctx, DT).await;
        let i = index_of(&st, "title");
        child(&mut st, "fields", i).set(property, karat_doc::pyval::from_json(&value));
        let e = customize_form::save_customization(&mut ctx, &mut st)
            .await
            .expect_err(property);
        assert_range(&e, property);
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx);
    }
}

/// Non-text DocType properties through Customize Form (A-1): `validate_series` and `check_email_append_to` call `str`
/// methods on that JSON value, so the Python exception is the same as upstream and nothing is stored.
#[tokio::test]
async fn customize_form_non_text_properties() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let before = state(&mut ctx, DT).await;
    for (set, message) in [
        (
            json!({"autoname": 5}),
            "'int' object has no attribute 'startswith'",
        ),
        (
            json!({"autoname": ["hash"]}),
            "'list' object has no attribute 'startswith'",
        ),
        (
            json!({"email_append_to": 1, "subject_field": 5}),
            "'int' object has no attribute 'strip'",
        ),
        (
            json!({"email_append_to": 1, "sender_field": true}),
            "'bool' object has no attribute 'strip'",
        ),
    ] {
        let mut st = customize(&mut ctx, DT).await;
        for (k, v) in obj(set) {
            st.doc.set(k, karat_doc::pyval::from_json(&v));
        }
        let e = customize_form::save_customization(&mut ctx, &mut st)
            .await
            .expect_err(message);
        ctx.db.rollback_and_chain().await.unwrap();
        run_ready(&mut ctx);
        assert_eq!(e.exc, ExcType::AttributeError, "{e:?}");
        assert_eq!(e.message, message);
        assert_eq!(state(&mut ctx, DT).await, before);
    }
}

/// Values outside i64 that will not be written are not rejected: without any change Customize Form can still be saved.
#[tokio::test]
async fn customize_form_without_changes_still_accepted() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let before = state(&mut ctx, DT).await;
    let mut st = customize(&mut ctx, DT).await;
    customize_form::save_customization(&mut ctx, &mut st)
        .await
        .unwrap();
    assert_eq!(state(&mut ctx, DT).await, before);
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
}
