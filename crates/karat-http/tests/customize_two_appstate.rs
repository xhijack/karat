//! The obligation of M5-D11 (d) (K-M5-24, plan section 3.2 S16) and K-M5-35: the write paths of customization in
//! process A become callers of `karat_meta::cache::clear_doctype_cache` (C14), and process B (a second `AppState` with
//! its own `Sites` registry, epochs/L1, pool, and pub/sub bus; the composition registry of `karat serve`) sees the new
//! meta without a restart:
//!
//! - **save_customization** (`customize_form.py:CustomizeForm.save_customization` -> `add_custom_field` -> Custom Field
//!   `insert` -> `custom_field.py:CustomField.on_update` -> `frappe.clear_cache(doctype=dt)` +
//!   `frappe.db.updatedb(dt)`; the end of `save_customization`: `frappe.clear_cache(doctype=self.doc_type)`);
//! - **Property Setter** through REST: `property_setter.py:PropertySetter.on_update` (`frappe.clear_cache(doctype=
//!   self.doc_type)`) and `on_trash` (the same);
//! - **Custom Field** through REST: `CustomField.on_update` and `on_trash` (`frappe.clear_cache(doctype=self.dt)`);
//! - **trim_table** (K-M5-35, G2B-3): `customize_form.py:CustomizeForm.trim_table` -> `model/meta.py:trim_table` does
//!   not call `clear_cache`; Karat announces the schema change after the `DROP` so that the L1 `table_columns` of B is
//!   fresh (upstream: `client_cache.delete_value("table_columns::tab<dt>")` through client tracking);
//! - **updatedb that fails partway** (K-M5-35, G2B-3): a Custom Field with a fieldname of 60 characters and
//!   `search_index`: ADD COLUMN is committed, then ADD INDEX `<fieldname>_index` fails with 1059
//!   (`database/schema.py:DBTable.alter`); the Custom Field was already committed by the implicit commit of the DDL
//!   (`sql_ddl`), the response is an error, and B still sees the new field and column.
//!
//! B is observed over HTTP (`frappe.desk.form.load.getdoctype`, the L1 form meta) and through
//! `karat_meta::schema:: table_columns` in a `Ctx` of B (the L1 schema). Latencies are printed (informative; only
//! authoritative at the gate/CI, M5-D11 e).
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test customize_two_appstate
//! ```
//!
//! Without `KARAT_TEST_SITES` this test is skipped. The writer in A: the v5 fixture user `user_sysmgr@example.com`
//! (System Manager, API key `ktsysmgrkey0001`), so all write traces (Custom Field, Property Setter, Permission Log,
//! Version, Deleted Document, `Deleted` Comment) have that user as `owner` and are removed at the start and the end
//! ([`cleanup`]); all that remains is the `tabUser.last_active` of that user (updated by every request with a token, as
//! upstream). This test runs DDL on `tabKT Customize` (ADD/DROP of columns with the prefixes `custom_s16_` and
//! `s16two`), so it is only for a stage's private DB. The shared Redis keys that are touched (rule A9): through
//! `clear_doctype_cache` all site keys that contain `KT Customize` (`delete_keys("*{dt}*")`) and `notifications::*`,
//! and the job queue `<db>|karat:jobs:*` (`delete_dynamic_links` from `delete_doc`). The serial condition of A9 is met
//! because this binary only contains one `#[tokio::test]` and test binaries run in order.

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
const TOKEN: &str = "ktsysmgrkey0001:ktsysmgrsec0001";
const GETDOCTYPE: &str = "/api/method/frappe.desk.form.load.getdoctype?doctype=KT%20Customize";
const RUN_DOC_METHOD: &str = "/api/method/run_doc_method";
/// How long to wait for B (seconds), same as `perm_two_appstate.rs`.
const WAIT_SECS: u64 = 10;

/// One Karat test process.
struct Proc {
    state: AppState,
    router: axum::Router,
}

/// A process with the composition registry of `karat serve` (`karat_cli::composed_registry`: the job queue is
/// installed, because `delete_doc` enqueues `delete_dynamic_links` since M5 S10).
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

async fn send(p: &Proc, req: Request<Body>) -> (u16, Json) {
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

fn builder(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("authorization", format!("token {TOKEN}"))
}

async fn get(p: &Proc, path: &str) -> (u16, Json) {
    send(p, builder("GET", path).body(Body::empty()).unwrap()).await
}

async fn delete(p: &Proc, path: &str) -> (u16, Json) {
    send(p, builder("DELETE", path).body(Body::empty()).unwrap()).await
}

async fn post_json(p: &Proc, path: &str, body: &Json) -> (u16, Json) {
    let req = builder("POST", path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(p, req).await
}

/// `run_doc_method` of Customize Form (`docs` JSON in the form, like Desk's `frappe.call`).
async fn run_doc_method(p: &Proc, method: &str, docs: &Json) -> (u16, Json) {
    let body = format!(
        "method={}&docs={}",
        urlencode(method),
        urlencode(&docs.to_string())
    );
    let req = builder("POST", RUN_DOC_METHOD)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    send(p, req).await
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
    c.starts_with("custom_s16_") || c.starts_with("s16two")
}

/// Remove the write traces of `user_sysmgr` on `KT Customize` and the remaining test columns (DDL through `sql_ddl`),
/// then `clear_doctype_cache` so that all processes reload.
async fn cleanup(ctx: &mut Ctx) {
    // A new transaction snapshot: a row that request A changed after the old snapshot gives 1020 when it is written.
    ctx.db.rollback_and_chain().await.unwrap();
    let owner = [Value::from(SYSMGR)];
    for sql in [
        "DELETE FROM `tabCustom Field` WHERE `dt` = 'KT Customize' AND `owner` = ?",
        "DELETE FROM `tabProperty Setter` WHERE `doc_type` = 'KT Customize' AND `owner` = ?",
        "DELETE FROM `tabPermission Log` WHERE `for_document` = 'KT Customize' AND `owner` = ?",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` IN ('Custom Field', 'Property Setter') \
         AND `docname` LIKE 'KT Customize-%' AND `owner` = ?",
        "DELETE FROM `tabDeleted Document` WHERE `deleted_doctype` IN ('Custom Field', 'Property Setter') \
         AND `deleted_name` LIKE 'KT Customize-%' AND `owner` = ?",
        "DELETE FROM `tabComment` WHERE `comment_type` = 'Deleted' \
         AND `reference_doctype` IN ('Custom Field', 'Property Setter') AND `owner` = ?",
    ] {
        exec(ctx, sql, &owner).await;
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
    karat_meta::cache::clear_doctype_cache(ctx, DT)
        .await
        .unwrap();
    commit(ctx).await;
}

fn fields(body: &Json) -> &[Json] {
    body["docs"][0]["fields"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
}

fn has_field(body: &Json, fieldname: &str) -> bool {
    fields(body)
        .iter()
        .any(|f| f["fieldname"].as_str() == Some(fieldname))
}

fn label_of(body: &Json, fieldname: &str) -> Option<String> {
    fields(body)
        .iter()
        .find(|f| f["fieldname"].as_str() == Some(fieldname))
        .and_then(|f| f["label"].as_str().map(str::to_owned))
}

/// Wait until `getdoctype KT Customize` in B satisfies `pred` (≤ [`WAIT_SECS`]); the latency is printed.
async fn meta_eventually(b: &Proc, what: &str, pred: impl Fn(&Json) -> bool) {
    let t0 = Instant::now();
    loop {
        let (status, body) = get(b, GETDOCTYPE).await;
        assert_eq!(status, 200, "{what}: {body}");
        if pred(&body) {
            eprintln!(
                "meta latency A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: meta on B never became fresh within {WAIT_SECS} seconds"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The L1 `table_columns(KT Customize)` of B is in use: two reads in a row give the same `Arc` (without an
/// announcement, B keeps using this list although the DB schema changes).
async fn assert_columns_cached(bctx: &mut Ctx, what: &str) {
    let first = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
    let second = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
    assert!(
        Arc::ptr_eq(&first, &second),
        "{what}: L1 table_columns on B is not used"
    );
}

/// Wait until the L1 `table_columns(KT Customize)` of B satisfies `pred` (≤ [`WAIT_SECS`]); the latency is printed.
async fn columns_eventually(bctx: &mut Ctx, what: &str, pred: impl Fn(&[String]) -> bool) {
    let t0 = Instant::now();
    loop {
        let cols = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
        if pred(&cols) {
            eprintln!(
                "table_columns latency A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: table_columns on B never became fresh within {WAIT_SECS} seconds (last {cols:?})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A minimal Customize Form document for methods that only read `doc_type` (`fetch_to_customize`, `trim_table`).
fn stub_docs() -> Json {
    json!({"name": "Customize Form", "doctype": "Customize Form", "__unsaved": 1, "doc_type": DT})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn customize_across_processes() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let tag = karat_core::random::generate_hash(6).unwrap();
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    let mut bctx = admin_ctx(&b).await;
    cleanup(&mut ctx).await;

    // B warms up the L1 form meta and the L1 schema.
    let (status, body) = get(&b, GETDOCTYPE).await;
    assert_eq!(status, 200, "{body}");
    let original_code_label = label_of(&body, "code").expect("field code KT Customize");
    assert_columns_cached(&mut bctx, "before save_customization").await;

    // --- save_customization: add a Data field as Desk does (a new row with `is_custom_field = 1` and no fieldname).
    let (status, fetched) = run_doc_method(&a, "fetch_to_customize", &stub_docs()).await;
    assert_eq!(status, 200, "fetch_to_customize: {fetched}");
    let mut doc = fetched["docs"][0].clone();
    let label = format!("S16 Two {tag}");
    let cf_desk = format!("custom_s16_two_{tag}");
    let rows = doc["fields"].as_array_mut().expect("fields Customize Form");
    let idx = rows.len() + 1;
    rows.push(json!({
        "docstatus": 0, "doctype": "Customize Form Field", "__islocal": 1, "__unsaved": 1,
        "fieldtype": "Data", "label": label, "is_custom_field": 1, "parent": "Customize Form",
        "parentfield": "fields", "parenttype": "Customize Form", "idx": idx
    }));
    let (status, saved) = run_doc_method(&a, "save_customization", &doc).await;
    assert_eq!(status, 200, "save_customization: {saved}");
    meta_eventually(&b, "save_customization adds a field", |m| {
        has_field(m, &cf_desk)
    })
    .await;
    columns_eventually(&mut bctx, "save_customization ADD COLUMN", |c| {
        c.contains(&cf_desk)
    })
    .await;

    // --- Property Setter through REST: on_update, then on_trash.
    let ps_label = format!("Kode {tag}");
    let (status, body) = post_json(
        &a,
        "/api/resource/Property%20Setter",
        &json!({
            "doctype_or_field": "DocField", "doc_type": DT, "field_name": "code",
            "property": "label", "property_type": "Data", "value": ps_label
        }),
    )
    .await;
    assert_eq!(status, 200, "insert Property Setter: {body}");
    let ps_name = body["data"]["name"]
        .as_str()
        .expect("Property Setter name")
        .to_owned();
    meta_eventually(&b, "Property Setter on_update", |m| {
        label_of(m, "code").as_deref() == Some(ps_label.as_str())
    })
    .await;
    let (status, body) = delete(
        &a,
        &format!("/api/resource/Property%20Setter/{}", urlencode(&ps_name)),
    )
    .await;
    assert_eq!(status, 202, "delete Property Setter: {body}");
    meta_eventually(&b, "Property Setter on_trash", |m| {
        label_of(m, "code").as_deref() == Some(original_code_label.as_str())
    })
    .await;

    // --- Custom Field through REST: on_update, then on_trash (the column stays: orphaned).
    let cf_rest = format!("custom_s16_rest_{tag}");
    let (status, body) = post_json(
        &a,
        "/api/resource/Custom%20Field",
        &json!({
            "dt": DT, "label": format!("S16 Rest {tag}"), "fieldtype": "Int", "insert_after": "code"
        }),
    )
    .await;
    assert_eq!(status, 200, "insert Custom Field: {body}");
    assert_eq!(
        body["data"]["fieldname"].as_str(),
        Some(cf_rest.as_str()),
        "{body}"
    );
    meta_eventually(&b, "Custom Field on_update", |m| has_field(m, &cf_rest)).await;
    let (status, body) = delete(
        &a,
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{cf_rest}"))
        ),
    )
    .await;
    assert_eq!(status, 202, "delete Custom Field: {body}");
    meta_eventually(&b, "Custom Field on_trash", |m| !has_field(m, &cf_rest)).await;

    // --- trim_table (K-M5-35): the L1 schema of B is warmed up with the orphaned column, then A drops the column
    // without clear_cache.
    columns_eventually(&mut bctx, "orphan column after on_trash", |c| {
        c.contains(&cf_rest)
    })
    .await;
    assert_columns_cached(&mut bctx, "before trim_table").await;
    let (status, body) = run_doc_method(&a, "trim_table", &stub_docs()).await;
    assert_eq!(status, 200, "trim_table: {body}");
    columns_eventually(&mut bctx, "trim_table DROP", |c| !c.contains(&cf_rest)).await;

    // --- updatedb that fails partway (K-M5-35): ADD COLUMN committed, ADD INDEX 1059 (index name > 64 characters).
    let long = format!("s16two{tag}{}", "p".repeat(60 - 6 - tag.len()));
    assert_eq!(long.len(), 60);
    assert_columns_cached(&mut bctx, "before the failed updatedb").await;
    let (status, body) = post_json(
        &a,
        "/api/resource/Custom%20Field",
        &json!({
            "dt": DT, "fieldname": long, "label": "S16 Panjang", "fieldtype": "Data", "search_index": 1
        }),
    )
    .await;
    assert!(status >= 400, "updatedb must fail (1059): {status} {body}");
    assert!(body.to_string().contains("1059"), "{body}");
    columns_eventually(&mut bctx, "failed updatedb: ADD COLUMN committed", |c| {
        c.contains(&long)
    })
    .await;
    meta_eventually(&b, "failed updatedb: Custom Field committed", |m| {
        has_field(m, &long)
    })
    .await;

    // Cleanup through the same paths: delete the Custom Field (on_trash), trim_table, then the traces of `user_sysmgr`.
    let (status, body) = delete(
        &a,
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{long}"))
        ),
    )
    .await;
    assert_eq!(status, 202, "delete the long Custom Field: {body}");
    let (status, body) = delete(
        &a,
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{cf_desk}"))
        ),
    )
    .await;
    assert_eq!(status, 202, "delete the desk Custom Field: {body}");
    let (status, body) = run_doc_method(&a, "trim_table", &stub_docs()).await;
    assert_eq!(status, 200, "final trim_table: {body}");
    columns_eventually(&mut bctx, "final trim_table", |c| {
        !c.iter().any(|x| is_test_column(x))
    })
    .await;
    meta_eventually(&b, "test Custom Field deleted", |m| {
        !has_field(m, &long) && !has_field(m, &cf_desk)
    })
    .await;
    cleanup(&mut ctx).await;
}
