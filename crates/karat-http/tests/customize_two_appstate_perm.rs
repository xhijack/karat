//! DEV-48 (K-M5-35, plan section 3.2 S16): Customize Form methods that write require the `write` permission on
//! Customize Form per step, `read` is enough for `fetch_to_customize`. The fixture has no role with `read` but without
//! `write` on Customize Form, so this test creates one through the real controller path in process A
//! (`permission_manager.add` by a System Manager: `permissions.py:add_permission` -> `setup_custom_perms` copies the
//! standard DocPerm, then a Custom DocPerm `KT User` `read` 1), and then checks the permissions of `user_limited` (KT
//! User) in process B after the meta invalidation message:
//!
//! - `fetch_to_customize`: 403 before `add` (without `read`, `handler.py:run_doc_method` -> `doc.check_permission`),
//!   200 after it;
//! - every method that writes is rejected with 403 `PermissionError` (`customize_form.rs:require_write`) before the
//!   first step, in a state in which upstream would really write for this user (no permission check on its path):
//!   `save_customization` that sets the label of `code` back to the DocField value (upstream
//!   `customize_form.py: make_property_setter`: `delete_property_setter` through `frappe.db.delete`, then it stops
//!   because the value equals the DocField, so the label Property Setter is deleted and committed without a permission
//!   check), `reset_layout` on a `field_order` Property Setter (upstream: `frappe.db.delete`), and `trim_table` on an
//!   orphaned column (upstream: `DROP COLUMN`). Both Property Setters and the column still exist. `reset_to_defaults`
//!   is 403 too (upstream: `frappe.delete_doc` requires the `delete` permission, so this user is rejected there as
//!   well). Changing a property to a new value or adding a field is rejected upstream too (`Document.insert` of a
//!   Property Setter/Custom Field requires `create`), so that is not used here;
//! - `permission_manager.reset` in A: B returns to 403 for `fetch_to_customize`.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test customize_two_appstate_perm
//! ```
//!
//! Without `KARAT_TEST_SITES` this test is skipped. The state is prepared and the permissions are written by
//! `user_sysmgr@example.com` (API key `ktsysmgrkey0001`). Its traces (Custom DocPerm `Customize Form`, Property Setter
//! and Custom Field `KT Customize`, Permission Log, Version, Deleted Document, `Deleted` Comment) and the columns
//! `custom_s16_perm_*` are removed at the start and the end ([`cleanup`]; also the traces of `user_limited` if an
//! earlier run used a binary without DEV-48). Left behind on purpose: the `tabUser.last_active`/`last_ip` of both users
//! (token auth, same as other HTTP tests). This test runs DDL on `tabKT Customize`, so it is only for a stage's private
//! DB or the CI DB. The shared Redis keys that are touched (rule A9): through `clear_doctype_cache` all site keys that
//! contain `Customize Form` or `KT Customize` and `notifications::*`, the permission cache (`clear_permissions_cache`),
//! and the job queue `<db>|karat:jobs:*` (`delete_dynamic_links` from `delete_doc`). This binary only contains one test
//! function and test binaries run in order.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::{AppConfig, AppState};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const DT: &str = "KT Customize";
const SYSMGR: &str = "user_sysmgr@example.com";
const SYSMGR_TOKEN: &str = "ktsysmgrkey0001:ktsysmgrsec0001";
const LIMITED: &str = "user_limited@example.com";
const LIMITED_TOKEN: &str = "ktlimitedkey001:ktlimitedsec001";
const RUN_DOC_METHOD: &str = "/api/method/run_doc_method";
const PM: &str = "/api/method/frappe.core.page.permission_manager.permission_manager";
/// How long to wait for B (seconds), same as `perm_two_appstate.rs`.
const WAIT_SECS: u64 = 10;

struct Proc {
    state: AppState,
    router: axum::Router,
}

/// A process with the composition registry of `karat serve` (same as `customize_two_appstate.rs`).
fn start(sites: &Path) -> Proc {
    let apps = sites
        .parent()
        .map_or_else(|| "var/apps".into(), |v| v.join("apps"));
    let opts = karat_cli::GlobalOpts {
        site: None,
        sites: sites.to_owned(),
        apps: apps.clone(),
        assets: PathBuf::from("var/assets"),
        verbose: false,
        force: false,
    };
    let state = AppState::new(
        AppConfig {
            sites: sites.to_owned(),
            apps,
            assets: sites
                .parent()
                .map_or_else(|| PathBuf::from("var/assets"), |v| v.join("assets"))
                .into(),
            db_max_connections: 4,
            ..AppConfig::default()
        },
        karat_cli::composed_registry(&opts).unwrap(),
    )
    .unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Proc { state, router }
}

async fn read_response(p: &Proc, req: Request<Body>) -> (u16, Json) {
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

fn builder(method: &str, path: &str, token: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("authorization", format!("token {token}"))
}

/// A JSON request with a System Manager token (`Json::Null` = no body).
async fn send_json(p: &Proc, method: &str, path: &str, body: &Json) -> (u16, Json) {
    let b = builder(method, path, SYSMGR_TOKEN);
    let req = if body.is_null() {
        b.body(Body::empty()).unwrap()
    } else {
        b.header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    read_response(p, req).await
}

async fn post_form(p: &Proc, path: &str, token: &str, body: String) -> (u16, Json) {
    let req = builder("POST", path, token)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    read_response(p, req).await
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `run_doc_method` of Customize Form (`docs` JSON in the form, like Desk's `frappe.call`).
async fn run_doc_method(p: &Proc, token: &str, method: &str, docs: &Json) -> (u16, Json) {
    let body = form(&[("method", method), ("docs", &docs.to_string())]);
    post_form(p, RUN_DOC_METHOD, token, body).await
}

/// `encodeURIComponent`.
fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => (b as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Administrator `Ctx` in process `p`.
async fn admin_ctx(p: &Proc) -> Ctx {
    let site = p.state.sites.get(SITE).await.unwrap();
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
    ctx
}

/// Commit the transaction of `ctx`, then run the after-commit queue that is ready, like the request runner.
async fn commit(ctx: &mut Ctx) {
    ctx.db.commit_and_chain().await.unwrap();
    let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
    karat_http::after_commit::run_ready(ctx, &make).await;
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// Test columns that still exist in `tabKT Customize` (left by a run that failed midway).
fn is_test_column(c: &str) -> bool {
    c.starts_with("custom_s16_perm_")
}

/// The pristine state has no Custom DocPerm `Customize Form` (permissions only from the standard System Manager
/// DocPerm) and no Property Setter `KT Customize`. What is left of a run that failed midway and the traces of
/// `user_sysmgr` and `user_limited` on both are removed, the test columns are dropped (through `sql_ddl`), then the
/// meta and permissions of all processes are reloaded.
async fn cleanup(ctx: &mut Ctx) {
    // A new transaction snapshot: a row that request A changed after the old snapshot gives 1020 when it is written.
    ctx.db.rollback_and_chain().await.unwrap();
    let owners = [Value::from(SYSMGR), Value::from(LIMITED)];
    exec(
        ctx,
        "DELETE FROM `tabCustom DocPerm` WHERE `parent` = 'Customize Form'",
        &[],
    )
    .await;
    for sql in [
        "DELETE FROM `tabCustom Field` WHERE `dt` = 'KT Customize' AND `owner` IN (?, ?)",
        "DELETE FROM `tabProperty Setter` WHERE `doc_type` = 'KT Customize' AND `owner` IN (?, ?)",
        "DELETE FROM `tabPermission Log` WHERE `for_document` IN ('Customize Form', 'KT Customize') \
         AND `owner` IN (?, ?)",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` IN ('Custom Field', 'Property Setter') \
         AND `docname` LIKE 'KT Customize-%' AND `owner` IN (?, ?)",
        "DELETE FROM `tabDeleted Document` WHERE (`deleted_doctype` IN ('Custom Field', 'Property Setter') \
         AND `deleted_name` LIKE 'KT Customize-%' OR `deleted_doctype` = 'Custom DocPerm' \
         AND `data` LIKE '%Customize Form%') AND `owner` IN (?, ?)",
        // `permission_manager.reset` -> `frappe.delete_doc` of a Custom DocPerm also writes a `Deleted` Comment.
        "DELETE FROM `tabComment` WHERE `comment_type` = 'Deleted' \
         AND `reference_doctype` IN ('Custom Field', 'Property Setter', 'Custom DocPerm') \
         AND `owner` IN (?, ?)",
    ] {
        exec(ctx, sql, &owners).await;
    }
    commit(ctx).await;
    karat_meta::schema::delete_table_columns(ctx, DT);
    let leftover: Vec<String> = karat_meta::schema::table_columns(ctx, DT)
        .await
        .unwrap()
        .iter()
        .filter(|c| is_test_column(c))
        .cloned()
        .collect();
    if !leftover.is_empty() {
        karat_db::schema::drop_columns(ctx, DT, &leftover)
            .await
            .unwrap();
    }
    karat_meta::schema::delete_table_columns(ctx, DT);
    for dt in ["Customize Form", DT] {
        karat_meta::cache::clear_doctype_cache(ctx, dt)
            .await
            .unwrap();
    }
    commit(ctx).await;
}

/// The number of Property Setters of `KT Customize` that satisfy `cond` (new snapshot).
async fn ps_count(ctx: &mut Ctx, cond: &str, params: &[Value]) -> i64 {
    ctx.db.rollback_and_chain().await.unwrap();
    let mut all = vec![Value::from(DT)];
    all.extend_from_slice(params);
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT COUNT(*) AS `n` FROM `tabProperty Setter` WHERE `doc_type` = ? AND {cond}"
        ),
        &all,
    )
    .await
    .unwrap();
    match rows.first().and_then(|r| r.get("n")) {
        Some(Value::Int(n)) => *n,
        other => panic!("COUNT Property Setter: {other:?}"),
    }
}

/// Whether `tabKT Customize` has the column `column` (the L1 schema is dropped first so that it is read from the DB).
async fn has_column(ctx: &mut Ctx, column: &str) -> bool {
    ctx.db.rollback_and_chain().await.unwrap();
    karat_meta::schema::delete_table_columns(ctx, DT);
    karat_meta::schema::table_columns(ctx, DT)
        .await
        .unwrap()
        .iter()
        .any(|c| c == column)
}

/// Wait until `fetch_to_customize` of `user_limited` in B gives status `want` (≤ [`WAIT_SECS`]).
async fn fetch_eventually(b: &Proc, want: u16, what: &str) -> Json {
    let t0 = Instant::now();
    loop {
        let (status, body) =
            run_doc_method(b, LIMITED_TOKEN, "fetch_to_customize", &stub_docs()).await;
        if status == want {
            eprintln!(
                "permission latency A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return body;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: B never answered {want} within {WAIT_SECS} seconds (last {status} {body})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A minimal Customize Form document for methods that only read `doc_type`.
fn stub_docs() -> Json {
    json!({"name": "Customize Form", "doctype": "Customize Form", "__unsaved": 1, "doc_type": DT})
}

fn assert_permission_error(status: u16, body: &Json, what: &str) {
    assert_eq!(status, 403, "{what}: {body}");
    assert_eq!(
        body["exc_type"].as_str(),
        Some("PermissionError"),
        "{what}: {body}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn customize_form_write_per_step() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let tag = karat_core::random::generate_hash(6).unwrap();
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    cleanup(&mut ctx).await;

    // A state in which upstream writes: a Property Setter for the label of `code`, a `field_order` Property Setter (the
    // current order, so the meta does not change), and an orphaned column (a Custom Field is created and then deleted;
    // `on_trash` does not drop the column). Writer: System Manager.
    let (status, fetched) =
        run_doc_method(&a, SYSMGR_TOKEN, "fetch_to_customize", &stub_docs()).await;
    assert_eq!(status, 200, "fetch_to_customize System Manager: {fetched}");
    let rows = fetched["docs"][0]["fields"]
        .as_array()
        .expect("fields Customize Form");
    let order: Vec<Json> = rows.iter().map(|f| f["fieldname"].clone()).collect();
    let original_label = rows
        .iter()
        .find(|f| f["fieldname"].as_str() == Some("code"))
        .and_then(|f| f["label"].as_str())
        .expect("label code")
        .to_owned();
    let ps_label = format!("Kode S16 {tag}");
    let (status, body) = send_json(
        &a,
        "POST",
        "/api/resource/Property%20Setter",
        &json!({
            "doctype_or_field": "DocField", "doc_type": DT, "field_name": "code",
            "property": "label", "property_type": "Data", "value": ps_label
        }),
    )
    .await;
    assert_eq!(status, 200, "insert Property Setter label: {body}");
    let (status, body) = send_json(
        &a,
        "POST",
        "/api/resource/Property%20Setter",
        &json!({
            "doctype_or_field": "DocType", "doc_type": DT, "property": "field_order",
            "property_type": "Data", "value": Json::Array(order).to_string()
        }),
    )
    .await;
    assert_eq!(status, 200, "insert Property Setter field_order: {body}");
    let orphan = format!("custom_s16_perm_{tag}");
    let (status, body) = send_json(
        &a,
        "POST",
        "/api/resource/Custom%20Field",
        &json!({"dt": DT, "label": format!("S16 Perm {tag}"), "fieldtype": "Data"}),
    )
    .await;
    assert_eq!(status, 200, "insert Custom Field: {body}");
    assert_eq!(
        body["data"]["fieldname"].as_str(),
        Some(orphan.as_str()),
        "{body}"
    );
    let (status, body) = send_json(
        &a,
        "DELETE",
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{orphan}"))
        ),
        &Json::Null,
    )
    .await;
    assert_eq!(status, 202, "delete Custom Field: {body}");
    assert!(
        has_column(&mut ctx, &orphan).await,
        "orphan column {orphan}"
    );
    let field_order = "`property` = 'field_order'";
    assert_eq!(ps_count(&mut ctx, field_order, &[]).await, 1);
    let label_ps = "`field_name` = 'code' AND `property` = 'label' AND `value` = ?";
    let label_arg = [Value::from(ps_label.as_str())];
    assert_eq!(ps_count(&mut ctx, label_ps, &label_arg).await, 1);

    // B warms up the meta of Customize Form: user_limited without `read` is rejected by `run_doc_method`.
    let (status, body) =
        run_doc_method(&b, LIMITED_TOKEN, "fetch_to_customize", &stub_docs()).await;
    assert_permission_error(status, &body, "fetch_to_customize before add");

    // A: the System Manager gives KT User `read` on Customize Form (without `write`).
    let (status, body) = post_form(
        &a,
        &format!("{PM}.add"),
        SYSMGR_TOKEN,
        form(&[
            ("parent", "Customize Form"),
            ("role", "KT User"),
            ("permlevel", "0"),
        ]),
    )
    .await;
    assert_eq!(status, 200, "permission_manager.add: {body}");
    let fetched = fetch_eventually(&b, 200, "add read").await;

    // A `save_customization` that sets the label of `code` back to the DocField value: upstream deletes the label
    // Property Setter.
    let mut doc = fetched["docs"][0].clone();
    let code = doc["fields"]
        .as_array_mut()
        .expect("fields Customize Form")
        .iter_mut()
        .find(|f| f["fieldname"].as_str() == Some("code"))
        .expect("code row");
    assert_eq!(code["label"].as_str(), Some(ps_label.as_str()), "{code}");
    code["label"] = json!(original_label);
    for (p, what) in [
        (&b, "save_customization on B"),
        (&a, "save_customization on A"),
    ] {
        let (status, body) = run_doc_method(p, LIMITED_TOKEN, "save_customization", &doc).await;
        assert_permission_error(status, &body, what);
        assert_eq!(
            ps_count(&mut ctx, label_ps, &label_arg).await,
            1,
            "{what}: the label Property Setter must stay"
        );
    }

    for method in ["reset_to_defaults", "reset_layout", "trim_table"] {
        let (status, body) = run_doc_method(&b, LIMITED_TOKEN, method, &stub_docs()).await;
        assert_permission_error(status, &body, method);
        assert_eq!(
            ps_count(&mut ctx, field_order, &[]).await,
            1,
            "{method}: the field_order Property Setter must stay"
        );
        assert_eq!(
            ps_count(&mut ctx, label_ps, &label_arg).await,
            1,
            "{method}: the label Property Setter must stay"
        );
        assert!(
            has_column(&mut ctx, &orphan).await,
            "{method}: orphan column {orphan} must stay"
        );
    }

    // A: `permission_manager.reset` removes the Custom DocPerm; B rejects `read` again.
    let (status, body) = post_form(
        &a,
        &format!("{PM}.reset"),
        SYSMGR_TOKEN,
        form(&[("doctype", "Customize Form")]),
    )
    .await;
    assert_eq!(status, 200, "permission_manager.reset: {body}");
    fetch_eventually(&b, 403, "reset").await;

    cleanup(&mut ctx).await;
}
