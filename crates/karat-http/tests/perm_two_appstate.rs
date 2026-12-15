//! Invalidasi lintas proses untuk acceptance 2 (M5-D2 butir 2, M5-D11, plan S7): dua "proses" Karat (dua `AppState`
//! dengan registri `Sites`, epoch/L1, koneksi pool, dan bus pub/sub sendiri; registri method produksi
//! `karat_cli::registry()`) melayani site yang sama (DB dan Redis Karat sama). Proses A menulis lewat API tingkat
//! rendah (SQL langsung + pembuangan cache di titik upstream, lalu commit dan antrean after-commit), proses B menjawab
//! request HTTP:
//!
//! - **role**: Has Role dicabut/ditambah lalu `karat_auth::session::clear_user_cache(user)` (`cache_manager.py:
//!   clear_user_cache`, diulang sesudah commit, M5-D11 a): request **pertama** B sesudah commit sudah benar (hash
//!   Redis `roles` dibagi proses);
//! - **User Permission**: baris User Permission dibuat/dihapus lalu `clear_user_cache(user)` (padanan
//!   `UserPermission.on_update`/`on_trash`: `frappe.cache.hdel("user_permissions", user)`): request pertama B benar;
//! - **meta**: `tabDocType` berubah lalu `karat_meta::cache::clear_doctype_cache` (`frappe.clear_cache(doctype=...)`):
//!   L1 meta/form meta B benar sesudah pesan invalidasi `<db>|karat:invalidate` tiba (latensi dicetak, informatif;
//!   otoritatif hanya di gerbang/CI, M5-D11 e).
//!
//! Kasus jalur controller nyata (simpan User, Role, Custom DocPerm lewat `permission_manager`, User Permission)
//! ditambahkan S15, S17, S18 lewat hunk (plan bagian 9).
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test perm_two_appstate
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. User uji bernama acak (`s7two<hex>@example.com`, API key acak dengan
//! `api_secret` salinan `user_limited`, role KT User) di-commit lalu dihapus di akhir. Kunci Redis bersama yang
//! disentuh (aturan A9 review pembuka, K-M5-9; review G1 A10): field user itu di hash `roles`/`user_permissions` dan
//! `defaults::<user>`, `defaults::__default`, `defaults::__global` (`clear_user_cache` ->
//! `clear_defaults_cache`), serta lewat `clear_doctype_cache` semua kunci site yang memuat `KT Simple` atau
//! `KT Perm Target` (`delete_keys("*{dt}*")`) dan `notifications::*`. Syarat serial A9 terpenuhi karena biner ini
//! hanya berisi satu `#[tokio::test]` dan biner uji berjalan berurutan. Kasus meta meng-commit perubahan
//! `tabDocType.description` KT Simple selama polling B (paling lama ±10 detik) lalu memulihkannya; agen lain yang
//! membaca meta KT Simple dari DB yang sama dalam jendela itu melihat deskripsi uji. Interleaving commit dengan
//! pengisian ulang cache yang menjadi alasan pengulangan sesudah commit (M5-D11 a) dibuktikan uji unit antrean
//! after-commit, bukan uji ini.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::{AppConfig, AppState};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Satu proses Karat uji.
struct Proc {
    state: AppState,
    router: axum::Router,
}

fn start(sites: &Path) -> Proc {
    let state = AppState::new(
        AppConfig {
            sites: sites.to_owned(),
            // `var/sites-<db>` -> `var/apps`, `var/assets` (`scripts/karat-env.sh`).
            apps: sites
                .parent()
                .map_or_else(|| "var/apps".into(), |v| v.join("apps")),
            assets: sites
                .parent()
                .map_or_else(|| "var/assets".into(), |v| v.join("assets")),
            db_max_connections: 4,
            ..AppConfig::default()
        },
        karat_cli::registry(),
    )
    .unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Proc { state, router }
}

/// GET `path` ber-token di proses `p`: (status, body JSON).
async fn get(p: &Proc, path: &str, token: &str) -> (u16, Json) {
    let req = Request::builder()
        .method("GET")
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("authorization", format!("token {token}"))
        .body(Body::empty())
        .unwrap();
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

/// `Ctx` Administrator di proses `p` (tulisan tingkat rendah).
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

/// Commit transaksi `ctx` lalu jalankan antrean after-commit yang siap (`Invalidate::*`) seperti runner request.
async fn commit(ctx: &mut Ctx) {
    ctx.db.commit_and_chain().await.unwrap();
    let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
    karat_http::after_commit::run_ready(ctx, &make).await;
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// User uji: KT User, API key acak, `api_secret` (terenkripsi) disalin dari `user_limited` (`ktlimitedsec001`).
async fn create_user(ctx: &mut Ctx, user: &str, key: &str) {
    delete_user(ctx, user).await;
    exec(
        ctx,
        "INSERT INTO `tabUser` (`name`, `email`, `first_name`, `enabled`, `user_type`, `api_key`, `creation`, `modified`) \
         VALUES (?, ?, 'S7 Two', 1, 'System User', ?, NOW(6), NOW(6))",
        &[Value::from(user), Value::from(user), Value::from(key)],
    )
    .await;
    exec(
        ctx,
        "INSERT INTO `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
         SELECT 'User', ?, 'api_secret', `password`, `encrypted` FROM `__Auth` \
         WHERE `doctype` = 'User' AND `name` = 'user_limited@example.com' AND `fieldname` = 'api_secret'",
        &[Value::from(user)],
    )
    .await;
    add_role(ctx, user).await;
    commit(ctx).await;
}

async fn add_role(ctx: &mut Ctx, user: &str) {
    exec(
        ctx,
        "INSERT INTO `tabHas Role` (`name`, `parent`, `parenttype`, `parentfield`, `role`, `idx`, `creation`, `modified`) \
         VALUES (?, ?, 'User', 'roles', 'KT User', 1, NOW(6), NOW(6))",
        &[Value::from(format!("{user}-role")), Value::from(user)],
    )
    .await;
}

async fn delete_user(ctx: &mut Ctx, user: &str) {
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabUser Permission` WHERE `user` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        exec(ctx, sql, &[Value::from(user)]).await;
    }
    karat_auth::session::clear_user_cache(ctx, user)
        .await
        .unwrap();
    commit(ctx).await;
}

fn names(body: &Json) -> Vec<String> {
    body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn role_user_permission_dan_meta_lintas_proses() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let tag = karat_core::random::generate_hash(8).unwrap();
    let user = format!("s7two{tag}@example.com");
    let key = format!("s7two{tag}");
    let token = format!("{key}:ktlimitedsec001");
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    // Sisa run yang gagal di tengah (assert sebelum pembersihan) dan sudah lebih dari 1 jam.
    let stale = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `name` LIKE 's7two%@example.com' AND `creation` < NOW() - INTERVAL 1 HOUR",
        &[],
    )
    .await
    .unwrap();
    for row in stale {
        if let Some(Value::Str(old)) = row.get("name") {
            delete_user(&mut ctx, &old.clone()).await;
        }
    }
    create_user(&mut ctx, &user, &key).await;
    let list = "/api/resource/KT%20Simple?limit_page_length=0";

    // --- Role: B menghangatkan hash `roles`, A mencabut Has Role, request pertama B sudah 403.
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "{body}");
    let all = names(&body);
    assert!(all.len() > 1, "{body}");
    exec(
        &mut ctx,
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        &[Value::from(user.as_str())],
    )
    .await;
    karat_auth::session::clear_user_cache(&mut ctx, &user)
        .await
        .unwrap();
    commit(&mut ctx).await;
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 403, "role dicabut: {body}");
    add_role(&mut ctx, &user).await;
    karat_auth::session::clear_user_cache(&mut ctx, &user)
        .await
        .unwrap();
    commit(&mut ctx).await;
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "role kembali: {body}");
    assert_eq!(names(&body), all);

    // --- User Permission: dibatasi ke kt-simple-seed-1, lalu dicabut.
    exec(
        &mut ctx,
        "INSERT INTO `tabUser Permission` (`name`, `user`, `allow`, `for_value`, `apply_to_all_doctypes`, `creation`, `modified`) \
         VALUES (?, ?, 'KT Simple', 'kt-simple-seed-1', 1, NOW(6), NOW(6))",
        &[Value::from(format!("s7two{tag}-up")), Value::from(user.as_str())],
    )
    .await;
    karat_auth::session::clear_user_cache(&mut ctx, &user)
        .await
        .unwrap();
    commit(&mut ctx).await;
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(names(&body), ["kt-simple-seed-1"], "User Permission baru");
    exec(
        &mut ctx,
        "DELETE FROM `tabUser Permission` WHERE `user` = ?",
        &[Value::from(user.as_str())],
    )
    .await;
    karat_auth::session::clear_user_cache(&mut ctx, &user)
        .await
        .unwrap();
    commit(&mut ctx).await;
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(names(&body), all, "User Permission dicabut");

    // --- Meta: L1 form meta B segar sesudah pesan invalidasi (`clear_doctype_cache` di A).
    let meta_path = "/api/method/frappe.desk.form.load.getdoctype?doctype=KT%20Simple";
    let description = |body: &Json| body["docs"][0]["description"].as_str().map(str::to_owned);
    let (status, body) = get(&b, meta_path, &token).await;
    assert_eq!(status, 200, "{body}");
    let original = karat_db::sql(
        &mut ctx.db,
        "SELECT `description` FROM `tabDocType` WHERE `name` = 'KT Simple'",
        &[],
    )
    .await
    .unwrap()
    .into_iter()
    .next()
    .and_then(|r| r.get("description").cloned())
    .unwrap_or(Value::Null);
    let probe = format!("s7 probe {tag}");
    exec(
        &mut ctx,
        "UPDATE `tabDocType` SET `description` = ? WHERE `name` = 'KT Simple'",
        &[Value::from(probe.as_str())],
    )
    .await;
    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Simple")
        .await
        .unwrap();
    commit(&mut ctx).await;
    let t0 = Instant::now();
    let mut seen = None;
    while t0.elapsed() < Duration::from_secs(10) {
        let (status, body) = get(&b, meta_path, &token).await;
        assert_eq!(status, 200, "{body}");
        if description(&body).as_deref() == Some(probe.as_str()) {
            seen = Some(t0.elapsed());
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    exec(
        &mut ctx,
        "UPDATE `tabDocType` SET `description` = ? WHERE `name` = 'KT Simple'",
        &[original],
    )
    .await;
    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Simple")
        .await
        .unwrap();
    commit(&mut ctx).await;
    delete_user(&mut ctx, &user).await;
    let latency = seen.expect("meta B tidak pernah segar dalam 10 detik");
    // Informatif (M5-D11 e): latensi pub/sub lintas proses di host ini.
    eprintln!("latensi invalidasi meta A -> B: {} ms", latency.as_millis());
}

// ---------------------------------------------------------------------------------------------------------------
// M5 S15: Custom DocPerm lewat `permission_manager` (jalur controller nyata) di A, B benar sesudah pesan invalidasi
// ---------------------------------------------------------------------------------------------------------------

/// Proses uji S15 dengan registri komposisi `karat serve` (`karat_cli::composed_registry`: antrean job terpasang,
/// karena `delete_doc` meng-enqueue `delete_dynamic_links` sejak M5 S10).
fn s15_start(sites: &Path) -> Proc {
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

/// POST form ber-token di proses `p`: (status, body JSON).
async fn post_form(p: &Proc, path: &str, token: &str, form: &[(&str, &str)]) -> (u16, Json) {
    let body = form
        .iter()
        .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let req = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", format!("token {token}"))
        .body(Body::from(body))
        .unwrap();
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

/// `encodeURIComponent` sempit untuk nilai uji (huruf, angka, spasi).
fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_owned(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// User uji S15 dengan satu role (`api_secret` salinan `user_limited`, seperti [`create_user`]).
async fn s15_create_user(ctx: &mut Ctx, user: &str, key: &str, role: &str) {
    delete_user(ctx, user).await;
    exec(
        ctx,
        "INSERT INTO `tabUser` (`name`, `email`, `first_name`, `enabled`, `user_type`, `api_key`, `creation`, `modified`) \
         VALUES (?, ?, 'S15 PM', 1, 'System User', ?, NOW(6), NOW(6))",
        &[Value::from(user), Value::from(user), Value::from(key)],
    )
    .await;
    exec(
        ctx,
        "INSERT INTO `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
         SELECT 'User', ?, 'api_secret', `password`, `encrypted` FROM `__Auth` \
         WHERE `doctype` = 'User' AND `name` = 'user_limited@example.com' AND `fieldname` = 'api_secret'",
        &[Value::from(user)],
    )
    .await;
    exec(
        ctx,
        "INSERT INTO `tabHas Role` (`name`, `parent`, `parenttype`, `parentfield`, `role`, `idx`, `creation`, `modified`) \
         VALUES (?, ?, 'User', 'roles', ?, 1, NOW(6), NOW(6))",
        &[
            Value::from(format!("{user}-role")),
            Value::from(user),
            Value::from(role),
        ],
    )
    .await;
    commit(ctx).await;
}

/// Jejak tulis `permission_manager` milik user System Manager uji: Custom DocPerm `KT Perm Target` (kembali ke
/// DocPerm standar), Permission Log, dan Deleted Document yang ditulisnya.
async fn s15_cleanup(ctx: &mut Ctx, sysmgr: &str) {
    exec(
        ctx,
        "DELETE FROM `tabCustom DocPerm` WHERE `parent` = 'KT Perm Target'",
        &[],
    )
    .await;
    exec(
        ctx,
        "DELETE FROM `tabPermission Log` WHERE `owner` = ?",
        &[Value::from(sysmgr)],
    )
    .await;
    exec(
        ctx,
        "DELETE FROM `tabDeleted Document` WHERE `owner` = ? AND `deleted_doctype` = 'Custom DocPerm'",
        &[Value::from(sysmgr)],
    )
    .await;
    karat_meta::cache::clear_doctype_cache(ctx, "KT Perm Target")
        .await
        .unwrap();
    commit(ctx).await;
}

/// Tunggu sampai status GET `path` di B = `want` (≤ 10 detik); latensi sejak respons A dicetak (informatif, M5-D11 e).
async fn s15_eventually(b: &Proc, path: &str, token: &str, want: u16, what: &str) {
    let t0 = Instant::now();
    loop {
        let (status, body) = get(b, path, token).await;
        if status == want {
            eprintln!(
                "latensi Custom DocPerm A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "{what}: B tidak pernah {want} dalam 10 detik (terakhir {status} {body})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// `permission_manager.add/update/remove` di A (HTTP, user System Manager, controller Custom DocPerm `on_update` ->
/// `frappe.clear_cache(doctype=parent)` dan `clear_permissions_cache`) mengubah izin user ber-role KT Manager atas
/// `KT Perm Target` di B sesudah pesan invalidasi meta (plan bagian 3.2 S15, M5-D2 butir 2, M5-D11).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn custom_docperm_permission_manager_lintas_proses() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let tag = karat_core::random::generate_hash(8).unwrap();
    let sysmgr = format!("s15pm{tag}@example.com");
    let target = format!("s15tg{tag}@example.com");
    let sys_token = format!("s15pm{tag}:ktlimitedsec001");
    let tg_token = format!("s15tg{tag}:ktlimitedsec001");
    let a = s15_start(&sites);
    let b = s15_start(&sites);
    let mut ctx = admin_ctx(&a).await;
    let stale = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE (`name` LIKE 's15pm%@example.com' OR `name` LIKE 's15tg%@example.com') \
         AND `creation` < NOW() - INTERVAL 1 HOUR",
        &[],
    )
    .await
    .unwrap();
    for row in stale {
        if let Some(Value::Str(old)) = row.get("name") {
            let old = old.clone();
            s15_cleanup(&mut ctx, &old).await;
            delete_user(&mut ctx, &old).await;
        }
    }
    // Pristine tidak punya Custom DocPerm `KT Perm Target`; sisa run yang gagal di tengah dibuang dulu (aturan dari
    // run itu akan memberi KT Manager akses sebelum `add`).
    s15_cleanup(&mut ctx, &sysmgr).await;
    s15_create_user(&mut ctx, &sysmgr, &format!("s15pm{tag}"), "System Manager").await;
    s15_create_user(&mut ctx, &target, &format!("s15tg{tag}"), "KT Manager").await;
    let list = "/api/resource/KT%20Perm%20Target?limit_page_length=0";
    let pm = "/api/method/frappe.core.page.permission_manager.permission_manager";

    // B menghangatkan meta KT Perm Target (tanpa aturan KT Manager: 403).
    let (status, body) = get(&b, list, &tg_token).await;
    assert_eq!(status, 403, "sebelum add: {body}");

    let (status, body) = post_form(
        &a,
        &format!("{pm}.add"),
        &sys_token,
        &[
            ("parent", "KT Perm Target"),
            ("role", "KT Manager"),
            ("permlevel", "0"),
        ],
    )
    .await;
    assert_eq!(status, 200, "add: {body}");
    s15_eventually(&b, list, &tg_token, 200, "add read").await;

    let (status, body) = post_form(
        &a,
        &format!("{pm}.update"),
        &sys_token,
        &[
            ("doctype", "KT Perm Target"),
            ("role", "KT Manager"),
            ("permlevel", "0"),
            ("ptype", "read"),
            ("value", "0"),
        ],
    )
    .await;
    assert_eq!(status, 200, "update read 0: {body}");
    s15_eventually(&b, list, &tg_token, 403, "update read 0").await;

    let (status, body) = post_form(
        &a,
        &format!("{pm}.update"),
        &sys_token,
        &[
            ("doctype", "KT Perm Target"),
            ("role", "KT Manager"),
            ("permlevel", "0"),
            ("ptype", "read"),
            ("value", "1"),
        ],
    )
    .await;
    assert_eq!(status, 200, "update read 1: {body}");
    s15_eventually(&b, list, &tg_token, 200, "update read 1").await;

    let (status, body) = post_form(
        &a,
        &format!("{pm}.remove"),
        &sys_token,
        &[
            ("doctype", "KT Perm Target"),
            ("role", "KT Manager"),
            ("permlevel", "0"),
        ],
    )
    .await;
    assert_eq!(status, 200, "remove: {body}");
    s15_eventually(&b, list, &tg_token, 403, "remove").await;

    let (status, body) = post_form(
        &a,
        &format!("{pm}.reset"),
        &sys_token,
        &[("doctype", "KT Perm Target")],
    )
    .await;
    assert_eq!(status, 200, "reset: {body}");

    s15_cleanup(&mut ctx, &sysmgr).await;
    delete_user(&mut ctx, &sysmgr).await;
    delete_user(&mut ctx, &target).await;
}

// ---------------------------------------------------------------------------------------------------------------
// M5 G2-fix G2D-1 (K-M5-31, DEV-55): revoke Custom DocPerm lewat `permission_manager.update` di A tidak meninggalkan
// meta basi di L1 B. Penyebab review G2 (D5/D6): transaksi request B (REPEATABLE READ) sudah punya read view sebelum
// commit A (auth token membaca `tabUser` lewat `ctx.db`), lalu `get_meta` B sesudah pesan invalidasi tiba memuat meta
// dari read view lama dan menyimpannya ke L1 dengan stamp epoch yang sudah baru. Kasus memakai KT Series (Custom
// DocPerm fixture `KT User` read) dan user uji acak ber-role KT User; dua kasus lain di biner ini memakai KT Simple
// dan KT Perm Target, jadi Custom DocPerm yang diubah tidak bertabrakan. Akhir uji (juga sisa run gagal) memulihkan
// `read` = 1 lewat SQL lalu `clear_doctype_cache` (kunci Redis `*KT Series*` site uji, A9).
// ---------------------------------------------------------------------------------------------------------------

/// Pulihkan Custom DocPerm KT Series `KT User` (`read` 1, seperti fixture) dan buang Permission Log user uji.
async fn g2d1_cleanup(ctx: &mut Ctx, sysmgr: &str) {
    // Read view lama transaksi `ctx` (mis. dari antrean after-commit) membuat UPDATE baris yang diubah A gagal 1020.
    ctx.db.rollback_and_chain().await.unwrap();
    exec(
        ctx,
        "UPDATE `tabCustom DocPerm` SET `read` = 1 WHERE `parent` = 'KT Series' AND `role` = 'KT User' \
         AND `permlevel` = 0",
        &[],
    )
    .await;
    exec(
        ctx,
        "DELETE FROM `tabPermission Log` WHERE `owner` = ?",
        &[Value::from(sysmgr)],
    )
    .await;
    karat_meta::cache::clear_doctype_cache(ctx, "KT Series")
        .await
        .unwrap();
    commit(ctx).await;
}

/// `permission_manager.update(KT Series, KT User, 0, read, value)` di A sebagai System Manager uji.
async fn g2d1_set_read(a: &Proc, sys_token: &str, value: &str) {
    let (status, body) = post_form(
        a,
        "/api/method/frappe.core.page.permission_manager.permission_manager.update",
        sys_token,
        &[
            ("doctype", "KT Series"),
            ("role", "KT User"),
            ("permlevel", "0"),
            ("ptype", "read"),
            ("value", value),
        ],
    )
    .await;
    assert_eq!(status, 200, "update read {value}: {body}");
}

/// `Ctx` user `user` di proses `p` (transaksi seperti request B).
async fn user_ctx(p: &Proc, user: &str) -> Ctx {
    let mut ctx = admin_ctx(p).await;
    ctx.set_user(user, Some("System User".into()));
    ctx
}

/// Tunggu epoch `Meta` site di `p` naik dari `from` lalu tenang 300 ms (pesan sebelum dan sesudah commit sudah tiba).
async fn g2d1_wait_invalidated(p: &Proc, from: u64) {
    let site = p.state.sites.get(SITE).await.unwrap();
    let t0 = Instant::now();
    let mut last = site.epochs.current(karat_core::cache::CacheKind::Meta);
    let mut quiet = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let now = site.epochs.current(karat_core::cache::CacheKind::Meta);
        if now != last {
            last = now;
            quiet = Instant::now();
        }
        if last > from && quiet.elapsed() >= Duration::from_millis(300) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "pesan invalidasi meta tidak tiba di B dalam 10 detik (epoch {from} -> {last})"
        );
    }
}

/// Dua kasus G2D-1 mengubah baris Custom DocPerm yang sama, jadi dijalankan bergantian (uji di satu biner berjalan
/// paralel; tanpa kunci ini `permission_manager.update` satu kasus menjawab 1020 karena kasus lain).
static G2D1_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Proses A dan B serta System Manager dan user KT User uji ber-awalan `prefix` (unik per kasus).
struct G2d1Env {
    a: Proc,
    b: Proc,
    sysmgr: String,
    target: String,
    sys_token: String,
    tg_token: String,
}

impl G2d1Env {
    /// Bersihkan sisa run gagal ber-awalan sama (kunci [`G2D1_LOCK`] dipegang, jadi bukan milik run berjalan), lalu
    /// buat user uji baru.
    async fn new(sites: &Path, prefix: &str) -> Self {
        let tag = karat_core::random::generate_hash(8).unwrap();
        let env = Self {
            a: s15_start(sites),
            b: s15_start(sites),
            sysmgr: format!("{prefix}sm{tag}@example.com"),
            target: format!("{prefix}tg{tag}@example.com"),
            sys_token: format!("{prefix}sm{tag}:ktlimitedsec001"),
            tg_token: format!("{prefix}tg{tag}:ktlimitedsec001"),
        };
        let mut ctx = admin_ctx(&env.a).await;
        g2d1_purge(&mut ctx, prefix).await;
        g2d1_cleanup(&mut ctx, &env.sysmgr).await;
        s15_create_user(
            &mut ctx,
            &env.sysmgr,
            &format!("{prefix}sm{tag}"),
            "System Manager",
        )
        .await;
        s15_create_user(
            &mut ctx,
            &env.target,
            &format!("{prefix}tg{tag}"),
            "KT User",
        )
        .await;
        env
    }

    /// Pulihkan Custom DocPerm dan hapus user uji (juga sesudah badan uji panik).
    async fn teardown(&self) {
        let mut ctx = admin_ctx(&self.a).await;
        g2d1_cleanup(&mut ctx, &self.sysmgr).await;
        delete_user(&mut ctx, &self.sysmgr).await;
        delete_user(&mut ctx, &self.target).await;
    }
}

/// Jalankan badan uji G2D-1 di task sendiri supaya panik di tengah tetap diikuti teardown (user uji yang tertinggal
/// mengubah hasil uji DB lain di site yang sama, mis. `perm_db`), lalu teruskan panik atau periksa daftar basi.
async fn g2d1_run<F, Fut>(prefix: &str, body: F)
where
    F: FnOnce(Arc<G2d1Env>) -> Fut,
    Fut: std::future::Future<Output = Vec<String>> + Send + 'static,
{
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let _serial = G2D1_LOCK.lock().await;
    let env = Arc::new(G2d1Env::new(&sites, prefix).await);
    let res = tokio::spawn(body(env.clone())).await;
    env.teardown().await;
    match res {
        Ok(stale) => assert!(stale.is_empty(), "perubahan izin basi: {stale:#?}"),
        Err(e) => match e.try_into_panic() {
            Ok(p) => std::panic::resume_unwind(p),
            Err(e) => panic!("badan uji G2D-1 batal: {e}"),
        },
    }
}

/// Sisa run G2D-1 ber-awalan `prefix` yang gagal sebelum teardown (user uji dan Custom DocPerm KT Series).
async fn g2d1_purge(ctx: &mut Ctx, prefix: &str) {
    let stale = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `name` LIKE ? OR `name` LIKE ?",
        &[
            Value::from(format!("{prefix}sm%@example.com")),
            Value::from(format!("{prefix}tg%@example.com")),
        ],
    )
    .await
    .unwrap();
    for row in stale {
        if let Some(Value::Str(old)) = row.get("name") {
            let old = old.clone();
            g2d1_cleanup(ctx, &old).await;
            delete_user(ctx, &old).await;
        }
    }
}

/// Interleaving deterministik race G2D-1: B membuka transaksi dan membaca (read view R0), A mencabut `read` dan
/// meng-commit, pesan invalidasi tiba di B, lalu transaksi B yang sama memanggil `get_meta` (L1 kosong). Sebelum
/// perbaikan meta dari R0 (`read` 1) tersimpan di L1 B dan request B berikutnya 200 sampai TTL L1 600 detik; sesudah
/// perbaikan meta dimuat lewat read view segar (`karat_meta::get_meta_uncached`) sehingga request berikutnya 403.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g2d1_revoke_tidak_basi_dari_read_view_lama() {
    g2d1_run("g2dd", |env| async move {
        let list = "/api/resource/KT%20Series?limit_page_length=0";
        let b_site = env.b.state.sites.get(SITE).await.unwrap();
        let mut stale = Vec::new();
        for iter in 0..3 {
            g2d1_set_read(&env.a, &env.sys_token, "1").await;
            s15_eventually(&env.b, list, &env.tg_token, 200, "grant read").await;
            // Transaksi B dengan read view sebelum commit A.
            let mut bctx = user_ctx(&env.b, &env.target).await;
            karat_db::sql(
                &mut bctx.db,
                "SELECT `name` FROM `tabUser` WHERE `name` = ?",
                &[Value::from(env.target.as_str())],
            )
            .await
            .unwrap();
            let from = b_site.epochs.current(karat_core::cache::CacheKind::Meta);
            g2d1_set_read(&env.a, &env.sys_token, "0").await;
            g2d1_wait_invalidated(&env.b, from).await;
            let meta = karat_meta::get_meta(&mut bctx, "KT Series").await.unwrap();
            let read_in_meta = meta
                .permissions
                .iter()
                .any(|p| p.get_str("role") == Some("KT User") && p.get_int("read") != 0);
            bctx.db.rollback_and_chain().await.unwrap();
            drop(bctx);
            let (status, body) = get(&env.b, list, &env.tg_token).await;
            if status != 403 {
                stale.push(format!(
                    "iterasi {iter}: B {status} sesudah revoke (meta dari transaksi lama read={read_in_meta}) {body}"
                ));
            }
        }
        stale
    })
    .await;
}

/// Skenario reviewer G2 (D6) dengan pengulangan: empat task user uji terus GET list KT Series di B selama A memberi
/// dan mencabut `read` lewat `permission_manager.update`. Sesudah setiap perubahan dan jeda 1 detik, request B dan A
/// wajib sesuai (200 sesudah grant, 403 sesudah revoke). Review G2: revoke basi persisten 2/10 dan 1/10 sebelum
/// perbaikan; grant basi (403 tertinggal) adalah race yang sama ke arah sebaliknya. Keadaan basi dipulihkan dengan
/// `clear_doctype_cache` di A supaya iterasi berikutnya tetap bermakna. Jumlah iterasi `G2D1_ITER` (bawaan 6, sekitar
/// 20 detik); laju basi dicetak. Kode sebelum perbaikan: 9 dari 20 perubahan basi (`G2D1_ITER=10`, handoff-g2fix).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g2d1_revoke_serentak_di_bawah_beban() {
    let iterations: usize = std::env::var("G2D1_ITER")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    g2d1_run("g2dl", move |env| async move {
        let list = "/api/resource/KT%20Series?limit_page_length=0";
        s15_eventually(&env.b, list, &env.tg_token, 200, "awal").await;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut loaders = Vec::new();
        for _ in 0..4 {
            let (env, stop) = (env.clone(), stop.clone());
            loaders.push(tokio::spawn(async move {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = get(&env.b, list, &env.tg_token).await;
                    n += 1;
                }
                n
            }));
        }
        let mut ctx = admin_ctx(&env.a).await;
        let mut stale = Vec::new();
        let mut changes = 0;
        for iter in 0..iterations {
            for (value, want, what) in [("1", 200, "grant"), ("0", 403, "revoke")] {
                g2d1_set_read(&env.a, &env.sys_token, value).await;
                changes += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
                let (status_b, _) = get(&env.b, list, &env.tg_token).await;
                let (status_a, _) = get(&env.a, list, &env.tg_token).await;
                if status_b != want || status_a != want {
                    stale.push(format!(
                        "iterasi {iter} {what}: B {status_b}, A {status_a} 1 detik sesudahnya (harus {want})"
                    ));
                    // Pulihkan supaya iterasi berikutnya bermakna: invalidasi tanpa commit serentak.
                    ctx.db.rollback_and_chain().await.unwrap();
                    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Series")
                        .await
                        .unwrap();
                    commit(&mut ctx).await;
                    s15_eventually(&env.b, list, &env.tg_token, want, "pulih").await;
                }
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut requests = 0;
        for l in loaders {
            requests += l.await.unwrap();
        }
        eprintln!(
            "G2D-1 beban: {} dari {changes} perubahan izin basi, {requests} request beban di B",
            stale.len()
        );
        stale
    })
    .await;
}
