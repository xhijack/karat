//! Antrean after-commit (M3-D4, gaps G7) lewat pipeline nyata terhadap DB: job jalan setelah commit akhir di
//! transaksi baru sebelum respons, dibuang saat rollback (termasuk GET), item yang sudah commit di tengah handler tetap
//! jalan walau request akhirnya gagal, job gagal tidak mengubah respons, invalidasi menaikkan epoch.
//!
//! Butuh DB pribadi, bukan `karat_dev`:
//!
//! ```text
//! FORCE=1 KARAT_DB=karat_m3s01 KARAT_SITES_DIR=var/sites-karat_m3s01 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s01 cargo test -p karat-http --test after_commit
//! ```
//!
//! Juga body mentah `RequestBody` (M3-D11) yang disimpan pipeline di `ctx.ext`.
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati. Tabel `karat_probe` dibuat di awal uji yang memakainya dan dibuang di
//! akhirnya, juga bila uji gagal ([`with_probe`], K-M5-17).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate, Job, Realtime};
use karat_core::cache::Invalidation;
use karat_core::{BoxFuture, CacheKind, Ctx, ExcType, FrappeResult, Value};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Registry, SessionLayer, WebMatch,
};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

struct GuestOnly;

impl SessionLayer for GuestOnly {
    fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

async fn insert_probe(ctx: &mut Ctx, id: &str) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "insert into karat_probe (id) values (?)",
        &[Value::from(id)],
    )
    .await?;
    Ok(())
}

/// Job: tulis `<id>` di transaksinya sendiri; bila `need` ada, hanya bila baris `need` sudah terlihat (commit
/// request); `fail` = tulis lalu gagal (harus di-rollback).
fn probe_job(id: String, need: Option<String>, fail: bool) -> AfterCommit {
    AfterCommit::Job(Job::new(
        "frappe.karat_test.probe_job",
        "Guest",
        move |ctx: &mut Ctx| {
            Box::pin(async move {
                if ctx.user != "Guest" {
                    return Err(ctx.throw(ExcType::ValidationError, "user job salah"));
                }
                if let Some(need) = need {
                    let rows = karat_db::sql(
                        &mut ctx.db,
                        "select count(*) as n from karat_probe where id = ?",
                        &[Value::from(need.as_str())],
                    )
                    .await?;
                    if rows[0]["n"] != Value::Int(1) {
                        return Ok(());
                    }
                }
                insert_probe(ctx, &id).await?;
                if fail {
                    return Err(ctx.throw(ExcType::ValidationError, "job gagal"));
                }
                Ok(())
            }) as BoxFuture<'_, FrappeResult<()>>
        },
    ))
}

fn enqueue<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let id = args.str("id").unwrap_or("").to_owned();
        insert_probe(ctx, &id).await?;
        ctx.db.after_commit(probe_job(
            format!("{id}-job"),
            Some(id.clone()),
            args.truthy("job_fail"),
        ));
        ctx.db.after_commit(AfterCommit::Realtime(Realtime {
            event: "doc_update".into(),
            message: serde_json::json!({"name": id}),
            room: None,
            user: None,
            doctype: Some("KT Simple".into()),
            docname: None,
        }));
        if args.truthy("invalidate") {
            ctx.db
                .after_commit(AfterCommit::Invalidate(Invalidate::Bus(Invalidation::new(
                    CacheKind::Www,
                ))));
        }
        if args.truthy("chain") {
            ctx.db.commit_and_chain().await?;
            ctx.db
                .after_commit(probe_job(format!("{id}-job2"), None, false));
            ctx.db
                .after_rollback(AfterRollback::Invalidate(Invalidate::Bus(
                    Invalidation::new(CacheKind::Www),
                )));
        }
        if args.truthy("fail") {
            return Err(ctx.throw(ExcType::ValidationError, "gagal"));
        }
        Ok(Some(serde_json::json!("ok")))
    })
}

/// Body mentah request apa adanya, plus `form_dict` hasil `make_form_dict` dari body yang sama.
fn body<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let raw = String::from_utf8_lossy(karat_http::request_body(ctx)).into_owned();
        Ok(Some(serde_json::json!({
            "raw": raw,
            "form": serde_json::Value::Object(ctx.form_dict.clone()),
        })))
    })
}

fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
}

async fn setup() -> Option<(AppState, axum::Router)> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(GuestOnly));
    reg.web(WebMatch::Any, web_any);
    reg.method(
        MethodSpec::new("frappe.karat_test.enqueue", enqueue)
            .kwargs()
            .allow_guest(),
    );
    reg.method(
        MethodSpec::new("frappe.karat_test.body", body)
            .kwargs()
            .allow_guest(),
    );
    let config = AppConfig {
        sites: PathBuf::from(sites),
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Some((state, router))
}

/// Uji biner ini yang memakai tabel probe berjalan bergantian, supaya `DROP` satu uji tidak memotong uji lain.
static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// K-M5-17 (`docs/m5/decisions.md`): `karat_probe` hanya ada selama `body` berjalan. Tabel dibuat lewat koneksi lepas
/// sebelum `body`, lalu dibuang sesudahnya, juga bila `body` panik (`body` berjalan sebagai task tersendiri; paniknya
/// diteruskan sesudah `DROP`). Dengan begitu DB uji (`karat_citest` di tahap `rust` `scripts/ci.sh`) tidak menyisakan
/// tabel di luar pristine, yang membuat `plan_reset` jatuh ke impor penuh (`restore:cadangan`). `lock_wait_timeout`
/// sesi DDL 30 detik: transaksi yang tertinggal karena panik menggagalkan `DROP`, bukan membuatnya macet. Job
/// after-commit uji ini selesai sebelum respons, jadi tidak ada penulis probe yang tersisa sesudah `body`.
async fn with_probe<F>(state: &AppState, body: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let _turn = PROBE_LOCK.lock().await;
    let site = state.sites.get(SITE).await.unwrap();
    let mut ddl = karat_db::detached::pool(&site)
        .acquire()
        .await
        .unwrap()
        .detach();
    for sql in [
        "set session lock_wait_timeout = 30",
        "create table if not exists karat_probe (id varchar(140) primary key)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body).await;
    let dropped = karat_db::execute_conn(&mut ddl, "drop table if exists karat_probe", &[]).await;
    if let Err(e) = outcome {
        if let Err(d) = &dropped {
            eprintln!("karat_probe tidak terbuang sesudah uji gagal: {d}");
        }
        match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("{e}"),
        }
    }
    dropped.unwrap();
}

async fn exists(state: &AppState, id: &str) -> bool {
    let site = state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let rows = karat_db::sql_conn(
        &mut conn,
        "select count(*) as n from karat_probe where id = ?",
        &[Value::from(id)],
    )
    .await
    .unwrap();
    rows[0]["n"] == Value::Int(1)
}

async fn call(router: &axum::Router, method: &str, query: &str) -> u16 {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/method/frappe.karat_test.enqueue?{query}"))
        .header("host", SITE)
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(req).await.unwrap().status().as_u16()
}

fn unique(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        karat_core::random::generate_hash(8).unwrap()
    )
}

/// Epoch `Www` naik oleh invalidasi uji lain (bus): uji yang memeriksa kenaikannya berjalan bergantian.
static EPOCH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn www_epoch(state: &AppState) -> u64 {
    let site = state.sites.get(SITE).await.unwrap();
    site.epochs.current(CacheKind::Www)
}

/// POST: job jalan setelah commit akhir (melihat baris request), sebelum respons kembali.
#[tokio::test]
async fn job_setelah_commit_sebelum_respons() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-post");
        assert_eq!(call(&router, "POST", &format!("id={id}")).await, 200);
        assert!(exists(&state, &id).await);
        assert!(
            exists(&state, &format!("{id}-job")).await,
            "job harus sudah jalan saat respons diterima dan melihat commit request"
        );
    })
    .await;
}

/// GET di-rollback: antrean tertunda dibuang, job tidak jalan. (Epoch tidak dibandingkan sama: bus Redis proses ini
/// juga menerima invalidasi uji lain secara asinkron; semantik buang/siap diuji unit di `karat_core::after_commit`.)
#[tokio::test]
async fn get_dirollback_job_dibuang() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-get");
        assert_eq!(
            call(&router, "GET", &format!("id={id}&invalidate=1")).await,
            200
        );
        assert!(!exists(&state, &id).await);
        assert!(!exists(&state, &format!("{id}-job")).await);
    })
    .await;
}

/// Commit di tengah handler lalu error: job sebelum commit jalan, job sesudahnya dibuang, `after_rollback` jalan.
#[tokio::test]
async fn commit_di_tengah_lalu_gagal() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let _guard = EPOCH_LOCK.lock().await;
        let id = unique("ac-chain");
        let before = www_epoch(&state).await;
        assert_eq!(
            call(&router, "POST", &format!("id={id}&chain=1&fail=1")).await,
            417
        );
        assert!(exists(&state, &id).await, "commit di tengah handler tetap");
        assert!(
            exists(&state, &format!("{id}-job")).await,
            "job sebelum commit jalan"
        );
        assert!(
            !exists(&state, &format!("{id}-job2")).await,
            "job sesudah commit dibuang"
        );
        assert!(
            www_epoch(&state).await > before,
            "after_rollback dijalankan"
        );
    })
    .await;
}

/// Commit di tengah handler lalu sukses: kedua job jalan.
#[tokio::test]
async fn commit_di_tengah_lalu_sukses() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-chain-ok");
        assert_eq!(
            call(&router, "POST", &format!("id={id}&chain=1")).await,
            200
        );
        assert!(exists(&state, &format!("{id}-job")).await);
        assert!(exists(&state, &format!("{id}-job2")).await);
    })
    .await;
}

/// Job gagal: tulisannya di-rollback, respons tetap 200, request tetap commit.
#[tokio::test]
async fn job_gagal_tidak_mengubah_respons() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-jobfail");
        assert_eq!(
            call(&router, "POST", &format!("id={id}&job_fail=1")).await,
            200
        );
        assert!(exists(&state, &id).await);
        assert!(
            !exists(&state, &format!("{id}-job")).await,
            "tulisan job gagal di-rollback"
        );
    })
    .await;
}

/// Invalidasi setelah commit menaikkan epoch L1.
#[tokio::test]
async fn invalidasi_setelah_commit() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let _guard = EPOCH_LOCK.lock().await;
        let id = unique("ac-inv");
        let before = www_epoch(&state).await;
        assert_eq!(
            call(&router, "POST", &format!("id={id}&invalidate=1")).await,
            200
        );
        assert!(www_epoch(&state).await > before);
    })
    .await;
}

/// `run_ready` langsung: job yang meng-enqueue job lain diproses FIFO di `Ctx` barunya sendiri.
#[tokio::test]
async fn job_berantai_fifo() {
    let Some((state, _router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    with_probe(&state.clone(), async move {
        let site = state.sites.get(SITE).await.unwrap();
        let settings = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let head = karat_core::RequestHead::new(
            "POST",
            "/api/method/x",
            None,
            axum::http::HeaderMap::new(),
            None,
        );
        let mut ctx = Ctx::new(
            site.clone(),
            head,
            Arc::new(karat_core::SystemClock),
            settings,
        );
        let id = unique("ac-nested");
        let inner = id.clone();
        ctx.db.after_commit(AfterCommit::Job(Job::new(
            "frappe.karat_test.outer",
            "Guest",
            move |ctx: &mut Ctx| {
                Box::pin(async move {
                    insert_probe(ctx, &inner).await?;
                    ctx.db.after_commit(probe_job(
                        format!("{inner}-inner"),
                        Some(inner.clone()),
                        false,
                    ));
                    Ok(())
                }) as BoxFuture<'_, FrappeResult<()>>
            },
        )));
        ctx.db.commit_and_chain().await.unwrap();
        karat_http::after_commit::run_ready(&mut ctx, &karat_http::after_commit::job_ctx).await;
        assert!(exists(&state, &id).await);
        assert!(exists(&state, &format!("{id}-inner")).await);
        assert_eq!(ctx.db.after_commit_queue().ready_len(), 0);
    })
    .await;
}

/// `RequestBody`: body mentah tersedia di handler tanpa mengubah `form_dict`.
#[tokio::test]
async fn body_mentah_di_ctx() {
    let Some((_state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let raw = r#"{"doc": {"doctype": "KT Simple", "title": "x"}, "n": 1}"#;
    let req = Request::builder()
        .method("POST")
        .uri("/api/method/frappe.karat_test.body")
        .header("host", SITE)
        .header("content-type", "application/json")
        .body(Body::from(raw))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["message"]["raw"], raw);
    assert_eq!(json["message"]["form"]["n"], 1);
    assert_eq!(json["message"]["form"]["doc"]["title"], "x");
}
