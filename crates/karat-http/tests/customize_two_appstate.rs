//! Kewajiban M5-D11 (d) (K-M5-24, plan bagian 3.2 S16) dan K-M5-35: jalur tulis kustomisasi di proses A menjadi
//! pemanggil `karat_meta::cache::clear_doctype_cache` (C14), dan proses B (`AppState` kedua dengan registri `Sites`,
//! epoch/L1, pool, dan bus pub/sub sendiri; registri komposisi `karat serve`) melihat meta baru tanpa restart:
//!
//! - **save_customization** (`customize_form.py:CustomizeForm.save_customization` -> `add_custom_field` -> Custom Field
//!   `insert` -> `custom_field.py:CustomField.on_update` -> `frappe.clear_cache(doctype=dt)` +
//!   `frappe.db.updatedb(dt)`; akhir `save_customization`: `frappe.clear_cache(doctype=self.doc_type)`);
//! - **Property Setter** lewat REST: `property_setter.py:PropertySetter.on_update` (`frappe.clear_cache(doctype=
//!   self.doc_type)`) dan `on_trash` (idem);
//! - **Custom Field** lewat REST: `CustomField.on_update` dan `on_trash` (`frappe.clear_cache(doctype=self.dt)`);
//! - **trim_table** (K-M5-35, G2B-3): `customize_form.py:CustomizeForm.trim_table` -> `model/meta.py:trim_table`
//!   tidak memanggil `clear_cache`; Karat mengumumkan perubahan skema sesudah `DROP` sehingga L1 `table_columns` B
//!   segar (upstream: `client_cache.delete_value("table_columns::tab<dt>")` lewat client tracking);
//! - **updatedb gagal sebagian** (K-M5-35, G2B-3): Custom Field ber-fieldname 60 karakter dengan `search_index`: ADD
//!   COLUMN ter-commit lalu ADD INDEX `<fieldname>_index` gagal 1059 (`database/schema.py:DBTable.alter`); Custom Field
//!   sudah ter-commit lebih dulu oleh commit implisit DDL (`sql_ddl`), respons request galat, dan B tetap melihat
//!   field dan kolom baru.
//!
//! B diamati lewat HTTP (`frappe.desk.form.load.getdoctype`, L1 form meta) dan lewat `karat_meta::schema::
//! table_columns` di `Ctx` B (L1 skema). Latensi dicetak (informatif; otoritatif hanya di gerbang/CI, M5-D11 e).
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test customize_two_appstate
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. Penulis A: user fixture v5 `user_sysmgr@example.com` (System Manager,
//! API key `ktsysmgrkey0001`), jadi semua jejak tulis (Custom Field, Property Setter, Permission Log, Version, Deleted
//! Document, Comment `Deleted`) ber-`owner` user itu dan dibuang di awal dan akhir ([`cleanup`]); yang tersisa hanya
//! `tabUser.last_active` user itu (diperbarui setiap request ber-token, seperti upstream). Uji ini melakukan DDL atas
//! `tabKT Customize` (ADD/DROP kolom ber-awalan `custom_s16_` dan `s16two`), jadi hanya untuk DB pribadi tahap. Kunci
//! Redis bersama yang disentuh (aturan A9): lewat `clear_doctype_cache` semua kunci site yang memuat `KT Customize`
//! (`delete_keys("*{dt}*")`) dan `notifications::*`, serta antrean job `<db>|karat:jobs:*` (`delete_dynamic_links`
//! dari `delete_doc`). Syarat serial A9 terpenuhi karena biner ini hanya berisi satu `#[tokio::test]` dan biner uji
//! berjalan berurutan.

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
/// Batas tunggu B (detik), sama dengan `perm_two_appstate.rs`.
const WAIT_SECS: u64 = 10;

/// Satu proses Karat uji.
struct Proc {
    state: AppState,
    router: axum::Router,
}

/// Proses dengan registri komposisi `karat serve` (`karat_cli::composed_registry`: antrean job terpasang, karena
/// `delete_doc` meng-enqueue `delete_dynamic_links` sejak M5 S10).
fn start(sites: &Path) -> Proc {
    let apps = sites
        .parent()
        .map_or_else(|| "var/apps".into(), |v| v.join("apps"));
    let opts = karat_cli::GlobalOpts {
        site: None,
        sites: sites.to_owned(),
        apps: apps.clone(),
        verbose: false,
        force: false,
    };
    let state = AppState::new(
        AppConfig {
            sites: sites.to_owned(),
            apps,
            assets: sites
                .parent()
                .map_or_else(|| "var/assets".into(), |v| v.join("assets")),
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

/// `run_doc_method` Customize Form (`docs` JSON di form, seperti `frappe.call` Desk).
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

/// `Ctx` Administrator di proses `p`.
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

/// Commit transaksi `ctx` lalu jalankan antrean after-commit yang siap seperti runner request.
async fn commit(ctx: &mut Ctx) {
    ctx.db.commit_and_chain().await.unwrap();
    let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
    karat_http::after_commit::run_ready(ctx, &make).await;
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// Kolom uji yang masih ada di `tabKT Customize` (sisa run yang gagal di tengah).
fn is_test_column(c: &str) -> bool {
    c.starts_with("custom_s16_") || c.starts_with("s16two")
}

/// Buang jejak tulis `user_sysmgr` atas `KT Customize` dan kolom uji yang tersisa (DDL lewat `sql_ddl`), lalu
/// `clear_doctype_cache` agar semua proses memuat ulang.
async fn cleanup(ctx: &mut Ctx) {
    // Snapshot transaksi baru: baris yang diubah request A sesudah snapshot lama memberi 1020 bila ditulis.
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

/// Tunggu sampai `getdoctype KT Customize` di B memenuhi `pred` (≤ [`WAIT_SECS`]); latensi dicetak.
async fn meta_eventually(b: &Proc, what: &str, pred: impl Fn(&Json) -> bool) {
    let t0 = Instant::now();
    loop {
        let (status, body) = get(b, GETDOCTYPE).await;
        assert_eq!(status, 200, "{what}: {body}");
        if pred(&body) {
            eprintln!(
                "latensi meta A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: meta B tidak pernah segar dalam {WAIT_SECS} detik"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// L1 `table_columns(KT Customize)` B sedang terpakai: dua pembacaan berturut-turut memberi `Arc` yang sama (tanpa
/// pengumuman, B tetap memakai daftar ini walau skema DB berubah).
async fn assert_columns_cached(bctx: &mut Ctx, what: &str) {
    let first = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
    let second = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
    assert!(
        Arc::ptr_eq(&first, &second),
        "{what}: L1 table_columns B tidak terpakai"
    );
}

/// Tunggu sampai L1 `table_columns(KT Customize)` B memenuhi `pred` (≤ [`WAIT_SECS`]); latensi dicetak.
async fn columns_eventually(bctx: &mut Ctx, what: &str, pred: impl Fn(&[String]) -> bool) {
    let t0 = Instant::now();
    loop {
        let cols = karat_meta::schema::table_columns(bctx, DT).await.unwrap();
        if pred(&cols) {
            eprintln!(
                "latensi table_columns A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: table_columns B tidak pernah segar dalam {WAIT_SECS} detik (terakhir {cols:?})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Dokumen Customize Form minimal untuk method yang hanya membaca `doc_type` (`fetch_to_customize`, `trim_table`).
fn stub_docs() -> Json {
    json!({"name": "Customize Form", "doctype": "Customize Form", "__unsaved": 1, "doc_type": DT})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn customize_lintas_proses() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let tag = karat_core::random::generate_hash(6).unwrap();
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    let mut bctx = admin_ctx(&b).await;
    cleanup(&mut ctx).await;

    // B menghangatkan L1 form meta dan L1 skema.
    let (status, body) = get(&b, GETDOCTYPE).await;
    assert_eq!(status, 200, "{body}");
    let original_code_label = label_of(&body, "code").expect("field code KT Customize");
    assert_columns_cached(&mut bctx, "sebelum save_customization").await;

    // --- save_customization: tambah field Data seperti Desk (baris baru `is_custom_field = 1` tanpa fieldname).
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
    meta_eventually(&b, "save_customization tambah field", |m| {
        has_field(m, &cf_desk)
    })
    .await;
    columns_eventually(&mut bctx, "save_customization ADD COLUMN", |c| {
        c.contains(&cf_desk)
    })
    .await;

    // --- Property Setter lewat REST: on_update lalu on_trash.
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
        .expect("nama Property Setter")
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
    assert_eq!(status, 202, "hapus Property Setter: {body}");
    meta_eventually(&b, "Property Setter on_trash", |m| {
        label_of(m, "code").as_deref() == Some(original_code_label.as_str())
    })
    .await;

    // --- Custom Field lewat REST: on_update lalu on_trash (kolom tetap ada: yatim).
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
    assert_eq!(status, 202, "hapus Custom Field: {body}");
    meta_eventually(&b, "Custom Field on_trash", |m| !has_field(m, &cf_rest)).await;

    // --- trim_table (K-M5-35): L1 skema B dihangatkan dengan kolom yatim, lalu A membuang kolom tanpa clear_cache.
    columns_eventually(&mut bctx, "kolom yatim sesudah on_trash", |c| {
        c.contains(&cf_rest)
    })
    .await;
    assert_columns_cached(&mut bctx, "sebelum trim_table").await;
    let (status, body) = run_doc_method(&a, "trim_table", &stub_docs()).await;
    assert_eq!(status, 200, "trim_table: {body}");
    columns_eventually(&mut bctx, "trim_table DROP", |c| !c.contains(&cf_rest)).await;

    // --- updatedb gagal sebagian (K-M5-35): ADD COLUMN ter-commit, ADD INDEX 1059 (nama indeks > 64 karakter).
    let long = format!("s16two{tag}{}", "p".repeat(60 - 6 - tag.len()));
    assert_eq!(long.len(), 60);
    assert_columns_cached(&mut bctx, "sebelum updatedb gagal").await;
    let (status, body) = post_json(
        &a,
        "/api/resource/Custom%20Field",
        &json!({
            "dt": DT, "fieldname": long, "label": "S16 Panjang", "fieldtype": "Data", "search_index": 1
        }),
    )
    .await;
    assert!(
        status >= 400,
        "updatedb harus gagal (1059): {status} {body}"
    );
    assert!(body.to_string().contains("1059"), "{body}");
    columns_eventually(&mut bctx, "updatedb gagal: ADD COLUMN ter-commit", |c| {
        c.contains(&long)
    })
    .await;
    meta_eventually(&b, "updatedb gagal: Custom Field ter-commit", |m| {
        has_field(m, &long)
    })
    .await;

    // Pembersihan lewat jalur yang sama: hapus Custom Field (on_trash), trim_table, lalu jejak `user_sysmgr`.
    let (status, body) = delete(
        &a,
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{long}"))
        ),
    )
    .await;
    assert_eq!(status, 202, "hapus Custom Field panjang: {body}");
    let (status, body) = delete(
        &a,
        &format!(
            "/api/resource/Custom%20Field/{}",
            urlencode(&format!("{DT}-{cf_desk}"))
        ),
    )
    .await;
    assert_eq!(status, 202, "hapus Custom Field desk: {body}");
    let (status, body) = run_doc_method(&a, "trim_table", &stub_docs()).await;
    assert_eq!(status, 200, "trim_table akhir: {body}");
    columns_eventually(&mut bctx, "trim_table akhir", |c| {
        !c.iter().any(|x| is_test_column(x))
    })
    .await;
    meta_eventually(&b, "Custom Field uji terhapus", |m| {
        !has_field(m, &long) && !has_field(m, &cf_desk)
    })
    .await;
    cleanup(&mut ctx).await;
}
