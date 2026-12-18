//! DEV-48 (K-M5-35, plan bagian 3.2 S16): method Customize Form yang menulis menuntut izin `write` Customize Form per
//! langkah, `fetch_to_customize` cukup `read`. Fixture tidak punya role ber-`read` tanpa `write` Customize Form, jadi
//! uji ini membuatnya lewat jalur controller nyata di proses A (`permission_manager.add` oleh System Manager:
//! `permissions.py:add_permission` -> `setup_custom_perms` menyalin DocPerm standar lalu Custom DocPerm `KT User`
//! `read` 1), lalu memeriksa izin `user_limited` (KT User) di proses B sesudah pesan invalidasi meta:
//!
//! - `fetch_to_customize`: 403 sebelum `add` (tanpa `read`, `handler.py:run_doc_method` -> `doc.check_permission`),
//!   200 sesudahnya;
//! - setiap method yang menulis ditolak 403 `PermissionError` (`customize_form.rs:require_write`) sebelum langkah
//!   pertama, dengan keadaan yang membuat upstream benar-benar menulis untuk user ini (tanpa cek izin di jalurnya):
//!   `save_customization` yang mengembalikan label `code` ke nilai DocField (upstream `customize_form.py:
//!   make_property_setter`: `delete_property_setter` lewat `frappe.db.delete`, lalu berhenti karena nilai sama dengan
//!   DocField, jadi Property Setter label terhapus dan di-commit tanpa cek izin), `reset_layout` atas Property Setter
//!   `field_order` (upstream: `frappe.db.delete`), dan `trim_table` atas kolom yatim (upstream: `DROP COLUMN`).
//!   Kedua Property Setter dan kolom tetap ada. `reset_to_defaults` juga 403 (upstream: `frappe.delete_doc` menuntut
//!   izin `delete`, jadi user ini ditolak di sana juga). Mengubah properti ke nilai baru atau menambah field ditolak
//!   upstream juga (`Document.insert` Property Setter/Custom Field menuntut `create`), jadi tidak dipakai di sini;
//! - `permission_manager.reset` di A: B kembali 403 untuk `fetch_to_customize`.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test customize_two_appstate_perm
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. Penyiap keadaan dan penulis izin: `user_sysmgr@example.com` (API key
//! `ktsysmgrkey0001`). Jejaknya (Custom DocPerm `Customize Form`, Property Setter dan Custom Field `KT Customize`,
//! Permission Log, Version, Deleted Document, Comment `Deleted`) serta kolom `custom_s16_perm_*` dibuang di awal dan
//! akhir ([`cleanup`]; juga jejak `user_limited` bila run sebelumnya memakai biner tanpa DEV-48). Sisa yang disengaja:
//! `tabUser.last_active`/`last_ip` kedua user (auth token, sama dengan uji HTTP lain). Uji ini melakukan
//! DDL atas `tabKT Customize`, jadi hanya untuk DB pribadi tahap atau DB CI. Kunci Redis bersama yang disentuh (aturan
//! A9): lewat `clear_doctype_cache` semua kunci site yang memuat `Customize Form` atau `KT Customize` dan
//! `notifications::*`, cache izin (`clear_permissions_cache`), serta antrean job `<db>|karat:jobs:*`
//! (`delete_dynamic_links` dari `delete_doc`). Biner ini hanya berisi satu fungsi uji dan biner uji berjalan
//! berurutan.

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
/// Batas tunggu B (detik), sama dengan `perm_two_appstate.rs`.
const WAIT_SECS: u64 = 10;

struct Proc {
    state: AppState,
    router: axum::Router,
}

/// Proses dengan registri komposisi `karat serve` (sama dengan `customize_two_appstate.rs`).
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

/// Request JSON ber-token System Manager (`Json::Null` = tanpa badan).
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

/// `run_doc_method` Customize Form (`docs` JSON di form, seperti `frappe.call` Desk).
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
    c.starts_with("custom_s16_perm_")
}

/// Pristine tidak punya Custom DocPerm `Customize Form` (izin hanya DocPerm standar System Manager) dan tidak punya
/// Property Setter `KT Customize`. Sisa run yang gagal di tengah serta jejak `user_sysmgr` dan `user_limited` atas
/// keduanya dibuang, kolom uji di-drop (lewat `sql_ddl`), lalu meta dan izin semua proses dimuat ulang.
async fn cleanup(ctx: &mut Ctx) {
    // Snapshot transaksi baru: baris yang diubah request A sesudah snapshot lama memberi 1020 bila ditulis.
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
        // `permission_manager.reset` -> `frappe.delete_doc` Custom DocPerm juga menulis Comment `Deleted`.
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

/// Jumlah Property Setter `KT Customize` yang memenuhi `cond` (snapshot baru).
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

/// Apakah `tabKT Customize` punya kolom `column` (L1 skema dibuang dulu supaya dibaca dari DB).
async fn has_column(ctx: &mut Ctx, column: &str) -> bool {
    ctx.db.rollback_and_chain().await.unwrap();
    karat_meta::schema::delete_table_columns(ctx, DT);
    karat_meta::schema::table_columns(ctx, DT)
        .await
        .unwrap()
        .iter()
        .any(|c| c == column)
}

/// Tunggu sampai `fetch_to_customize` `user_limited` di B memberi status `want` (≤ [`WAIT_SECS`]).
async fn fetch_eventually(b: &Proc, want: u16, what: &str) -> Json {
    let t0 = Instant::now();
    loop {
        let (status, body) =
            run_doc_method(b, LIMITED_TOKEN, "fetch_to_customize", &stub_docs()).await;
        if status == want {
            eprintln!(
                "latensi izin A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return body;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(WAIT_SECS),
            "{what}: B tidak pernah {want} dalam {WAIT_SECS} detik (terakhir {status} {body})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Dokumen Customize Form minimal untuk method yang hanya membaca `doc_type`.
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
async fn customize_form_write_per_langkah() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let tag = karat_core::random::generate_hash(6).unwrap();
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    cleanup(&mut ctx).await;

    // Keadaan yang membuat upstream menulis: Property Setter label `code`, Property Setter `field_order` (urutan
    // sekarang, jadi meta tidak berubah), dan kolom yatim (Custom Field dibuat lalu dihapus; `on_trash` tidak men-drop
    // kolom). Penulis: System Manager.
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
    assert_eq!(status, 202, "hapus Custom Field: {body}");
    assert!(has_column(&mut ctx, &orphan).await, "kolom yatim {orphan}");
    let field_order = "`property` = 'field_order'";
    assert_eq!(ps_count(&mut ctx, field_order, &[]).await, 1);
    let label_ps = "`field_name` = 'code' AND `property` = 'label' AND `value` = ?";
    let label_arg = [Value::from(ps_label.as_str())];
    assert_eq!(ps_count(&mut ctx, label_ps, &label_arg).await, 1);

    // B menghangatkan meta Customize Form: user_limited tanpa `read` ditolak `run_doc_method`.
    let (status, body) =
        run_doc_method(&b, LIMITED_TOKEN, "fetch_to_customize", &stub_docs()).await;
    assert_permission_error(status, &body, "fetch_to_customize sebelum add");

    // A: System Manager memberi KT User `read` Customize Form (tanpa `write`).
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

    // `save_customization` yang mengembalikan label `code` ke nilai DocField: upstream menghapus Property Setter label.
    let mut doc = fetched["docs"][0].clone();
    let code = doc["fields"]
        .as_array_mut()
        .expect("fields Customize Form")
        .iter_mut()
        .find(|f| f["fieldname"].as_str() == Some("code"))
        .expect("baris code");
    assert_eq!(code["label"].as_str(), Some(ps_label.as_str()), "{code}");
    code["label"] = json!(original_label);
    for (p, what) in [
        (&b, "save_customization di B"),
        (&a, "save_customization di A"),
    ] {
        let (status, body) = run_doc_method(p, LIMITED_TOKEN, "save_customization", &doc).await;
        assert_permission_error(status, &body, what);
        assert_eq!(
            ps_count(&mut ctx, label_ps, &label_arg).await,
            1,
            "{what}: Property Setter label harus tetap"
        );
    }

    for method in ["reset_to_defaults", "reset_layout", "trim_table"] {
        let (status, body) = run_doc_method(&b, LIMITED_TOKEN, method, &stub_docs()).await;
        assert_permission_error(status, &body, method);
        assert_eq!(
            ps_count(&mut ctx, field_order, &[]).await,
            1,
            "{method}: Property Setter field_order harus tetap"
        );
        assert_eq!(
            ps_count(&mut ctx, label_ps, &label_arg).await,
            1,
            "{method}: Property Setter label harus tetap"
        );
        assert!(
            has_column(&mut ctx, &orphan).await,
            "{method}: kolom yatim {orphan} harus tetap"
        );
    }

    // A: `permission_manager.reset` membuang Custom DocPerm; B kembali menolak `read`.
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
