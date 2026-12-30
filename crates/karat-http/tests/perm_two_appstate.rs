//! Cross-process invalidation for acceptance 2 (M5-D2 item 2, M5-D11, plan S7): two Karat "processes" (two `AppState`
//! with their own `Sites` registry, epochs/L1, pool connections, and pub/sub bus; the production method registry
//! `karat_cli::registry()`) serve the same site (same DB and Karat Redis). Process A writes through a low level
//! API (direct SQL + cache drops at the upstream points, then commit and the after-commit queue), process B answers
//! HTTP requests:
//!
//! - **role**: a Has Role is revoked/added, then `karat_auth::session::clear_user_cache(user)`
//!   (`cache_manager.py: clear_user_cache`, repeated after the commit, M5-D11 a): the **first** request of B after the
//!   commit is already correct (the Redis hash `roles` is shared between processes);
//! - **User Permission**: a User Permission row is created/deleted, then `clear_user_cache(user)` (counterpart of
//!   `UserPermission.on_update`/`on_trash`: `frappe.cache.hdel("user_permissions", user)`): the first request of B is
//!   correct;
//! - **meta**: `tabDocType` changes, then `karat_meta::cache::clear_doctype_cache` (`frappe.clear_cache(doctype=...)`):
//!   the L1 meta/form meta of B is correct after the invalidation message `<db>|karat:invalidate` arrives (latency
//!   printed, informative; only authoritative at the gate/CI, M5-D11 e).
//!
//! Cases through the real controller paths (saving User, Role, Custom DocPerm through `permission_manager`, User
//! Permission) were added by S15, S17, S18 as hunks (plan section 9).
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-http --test perm_two_appstate
//! ```
//!
//! Without `KARAT_TEST_SITES` this test is skipped. The test user with a random name (`s7two<hex>@example.com`, a
//! random API key with the `api_secret` copied from `user_limited`, role KT User) is committed and then deleted at the
//! end. The shared Redis keys that are touched (rule A9 of the opening review, K-M5-9; review G1 A10): that user's
//! fields in the hashes `roles`/`user_permissions` and `defaults::<user>`, `defaults::__default`, `defaults::__global`
//! (`clear_user_cache` -> `clear_defaults_cache`), and through `clear_doctype_cache` all site keys that contain
//! `KT Simple` or `KT Perm Target` (`delete_keys("*{dt}*")`) and `notifications::*`. The serial condition of A9 is met
//! because this binary only contains one `#[tokio::test]` and test binaries run in order. The meta case commits a
//! change of the `tabDocType.description` of KT Simple while B is polled (at most ±10 seconds) and then restores it;
//! another agent that reads the meta of KT Simple from the same DB in that window sees the test description. The
//! interleaving of a commit with a cache refill, which is the reason to repeat the drop after the commit (M5-D11 a), is
//! proven by the unit tests of the after-commit queue, not by this test.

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

/// One Karat test process.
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
                .map_or_else(|| PathBuf::from("var/assets"), |v| v.join("assets"))
                .into(),
            db_max_connections: 4,
            ..AppConfig::default()
        },
        karat_cli::registry(),
    )
    .unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Proc { state, router }
}

/// GET `path` with a token in process `p`: (status, JSON body).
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

/// Administrator `Ctx` in process `p` (low level writes).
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

/// [`admin_ctx`] for cleanup. `Session.update` runs after the response; if it commits between the snapshot of `ctx` and
/// the DELETE of the same rows (`tabSessions`, `tabUser`), the cleanup stops with 1020 and what is left is read by
/// other tests in the same DB (K-M6-52).
async fn cleanup_ctx(p: &Proc) -> Ctx {
    if !karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await {
        eprintln!("work after the response still pending during test cleanup");
    }
    admin_ctx(p).await
}

/// Commit the transaction of `ctx`, then run the after-commit queue that is ready (`Invalidate::*`) like the request
/// runner.
async fn commit(ctx: &mut Ctx) {
    ctx.db.commit_and_chain().await.unwrap();
    let make = |c: &Ctx, user: &str| karat_http::after_commit::job_ctx(c, user);
    karat_http::after_commit::run_ready(ctx, &make).await;
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// Test user: KT User, random API key, `api_secret` (encrypted) copied from `user_limited` (`ktlimitedsec001`).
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

/// The names of a list as a sorted set: `/api/resource/<dt>?limit_page_length=0` without `order_by` uses SQL without
/// ORDER BY (same as the oracle, `frappe/model/db_query.py:DatabaseQuery.execute` with an empty `order_by` from
/// `frappe/api/v1.py:get_list`), so MariaDB does not determine the row order (K-M5-61 c, handoff-g3fixj).
fn name_set(body: &Json) -> Vec<String> {
    let mut v = names(body);
    v.sort();
    v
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
async fn role_user_permission_and_meta_across_processes() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let tag = karat_core::random::generate_hash(8).unwrap();
    let user = format!("s7two{tag}@example.com");
    let key = format!("s7two{tag}");
    let token = format!("{key}:ktlimitedsec001");
    let a = start(&sites);
    let b = start(&sites);
    let mut ctx = admin_ctx(&a).await;
    // What is left of a run that failed midway (an assert before the cleanup) more than 1 hour ago.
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

    // --- Role: B warms up the hash `roles`, A revokes the Has Role, the first request of B is already 403.
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "{body}");
    let all = name_set(&body);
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
    assert_eq!(status, 403, "role removed: {body}");
    add_role(&mut ctx, &user).await;
    karat_auth::session::clear_user_cache(&mut ctx, &user)
        .await
        .unwrap();
    commit(&mut ctx).await;
    let (status, body) = get(&b, list, &token).await;
    assert_eq!(status, 200, "role restored: {body}");
    assert_eq!(name_set(&body), all);

    // --- User Permission: restricted to kt-simple-seed-1, then revoked.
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
    assert_eq!(names(&body), ["kt-simple-seed-1"], "new User Permission");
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
    assert_eq!(name_set(&body), all, "User Permission removed");

    // --- Meta: the L1 form meta of B is fresh after the invalidation message (`clear_doctype_cache` in A).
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
    let latency = seen.expect("meta on B never became fresh within 10 seconds");
    // Informative (M5-D11 e): the cross-process pub/sub latency on this host.
    eprintln!(
        "meta invalidation latency A -> B: {} ms",
        latency.as_millis()
    );
}

// --------------------------------------------------------------------------------------------------------------- M5
// S15: Custom DocPerm through `permission_manager` (the real controller path) in A, B is correct after the invalidation
// message
// ---------------------------------------------------------------------------------------------------------------

/// S15 test process with the composition registry of `karat serve` (`karat_cli::composed_registry`: the job queue is
/// installed, because `delete_doc` enqueues `delete_dynamic_links` since M5 S10).
fn s15_start(sites: &Path) -> Proc {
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

/// POST a form with a token in process `p`: (status, JSON body).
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

/// A narrow `encodeURIComponent` for test values (letters, digits, spaces).
fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".to_owned(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// S15 test user with one role (`api_secret` copied from `user_limited`, like [`create_user`]).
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

/// The `permission_manager` write traces of the System Manager test user: Custom DocPerm `KT Perm Target` (back to the
/// standard DocPerm), Permission Log, and the Deleted Documents it wrote.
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

/// Wait until the status of GET `path` in B = `want` (≤ 10 seconds); the latency since A's response is printed
/// (informative, M5-D11 e).
async fn s15_eventually(b: &Proc, path: &str, token: &str, want: u16, what: &str) {
    let t0 = Instant::now();
    loop {
        let (status, body) = get(b, path, token).await;
        if status == want {
            eprintln!(
                "Custom DocPerm latency A -> B ({what}): {} ms",
                t0.elapsed().as_millis()
            );
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "{what}: B never answered {want} within 10 seconds (last {status} {body})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// `permission_manager.add/update/remove` in A (HTTP, a System Manager user, the Custom DocPerm controller `on_update`
/// -> `frappe.clear_cache(doctype=parent)` and `clear_permissions_cache`) changes the permissions of a user with the
/// role KT Manager on `KT Perm Target` in B after the meta invalidation message (plan section 3.2 S15, M5-D2 item 2,
/// M5-D11).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn custom_docperm_permission_manager_across_processes() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
    // The pristine state has no Custom DocPerm `KT Perm Target`; what is left of a run that failed midway is removed
    // first (the rules of that run would give KT Manager access before `add`).
    s15_cleanup(&mut ctx, &sysmgr).await;
    s15_create_user(&mut ctx, &sysmgr, &format!("s15pm{tag}"), "System Manager").await;
    s15_create_user(&mut ctx, &target, &format!("s15tg{tag}"), "KT Manager").await;
    let list = "/api/resource/KT%20Perm%20Target?limit_page_length=0";
    let pm = "/api/method/frappe.core.page.permission_manager.permission_manager";

    // B warms up the meta of KT Perm Target (without a KT Manager rule: 403).
    let (status, body) = get(&b, list, &tg_token).await;
    assert_eq!(status, 403, "before add: {body}");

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

// --------------------------------------------------------------------------------------------------------------- M5
// G2-fix G2D-1 (K-M5-31, DEV-55): revoking a Custom DocPerm through `permission_manager.update` in A leaves no stale
// meta in the L1 of B. The cause found in review G2 (D5/D6): B's request transaction (REPEATABLE READ) already had a
// read view from before A's commit (token auth reads `tabUser` through `ctx.db`), then B's `get_meta` after the
// invalidation message arrived loaded the meta from the old read view and stored it in L1 with an epoch stamp that was
// already new. The cases use KT Series (the fixture Custom DocPerm `KT User` read) and random test users with the role
// KT User; the two other cases in this binary use KT Simple and KT Perm Target, so the changed Custom DocPerms do not
// collide. The end of the test (also for what a failed run left) restores `read` = 1 through SQL and then
// `clear_doctype_cache` (the Redis keys `*KT Series*` of the test site, A9).
// ---------------------------------------------------------------------------------------------------------------

/// Restore the Custom DocPerm KT Series `KT User` (`read` 1, as in the fixture) and remove the Permission Log of the
/// test user.
async fn g2d1_cleanup(ctx: &mut Ctx, sysmgr: &str) {
    // An old read view of the transaction of `ctx` (e.g. from the after-commit queue) makes the UPDATE of a row that A
    // changed fail with 1020.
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

/// `permission_manager.update(KT Series, KT User, 0, read, value)` in A as the test System Manager.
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

/// A `Ctx` of user `user` in process `p` (a transaction like a request of B).
async fn user_ctx(p: &Proc, user: &str) -> Ctx {
    let mut ctx = admin_ctx(p).await;
    ctx.set_user(user, Some("System User".into()));
    ctx
}

/// Wait until the site's `Meta` epoch in `p` rises from `from` and is then quiet for 300 ms (the messages before and
/// after the commit have arrived).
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
            "the meta invalidation message did not reach B within 10 seconds (epoch {from} -> {last})"
        );
    }
}

/// Two G2D-1 cases change the same Custom DocPerm row, so they run one at a time (tests in one binary run in
/// parallel; without this lock the `permission_manager.update` of one case answers 1020 because of the other).
static G2D1_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Processes A and B, and the test System Manager and KT User with the prefix `prefix` (unique per case).
struct G2d1Env {
    a: Proc,
    b: Proc,
    sysmgr: String,
    target: String,
    sys_token: String,
    tg_token: String,
}

impl G2d1Env {
    /// Clean up what a failed run with the same prefix left (the lock [`G2D1_LOCK`] is held, so it does not belong to a
    /// running run), then create new test users.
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

    /// Restore the Custom DocPerm and delete the test users (also after the test body panicked).
    async fn teardown(&self) {
        let mut ctx = cleanup_ctx(&self.a).await;
        g2d1_cleanup(&mut ctx, &self.sysmgr).await;
        delete_user(&mut ctx, &self.sysmgr).await;
        delete_user(&mut ctx, &self.target).await;
    }
}

/// Run the body of a G2D-1 test in its own task so that a panic midway is still followed by the teardown (leftover test
/// users change the result of other DB tests on the same site, e.g. `perm_db`), then pass on the panic or check the
/// list of stale results.
async fn g2d1_run<F, Fut>(prefix: &str, body: F)
where
    F: FnOnce(Arc<G2d1Env>) -> Fut,
    Fut: std::future::Future<Output = Vec<String>> + Send + 'static,
{
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = G2D1_LOCK.lock().await;
    let env = Arc::new(G2d1Env::new(&sites, prefix).await);
    let res = tokio::spawn(body(env.clone())).await;
    env.teardown().await;
    match res {
        Ok(stale) => assert!(stale.is_empty(), "stale permission changes: {stale:#?}"),
        Err(e) => match e.try_into_panic() {
            Ok(p) => std::panic::resume_unwind(p),
            Err(e) => panic!("G2D-1 test body aborted: {e}"),
        },
    }
}

/// What a G2D-1 run with the prefix `prefix` that failed before its teardown left (test users and Custom DocPerm KT
/// Series).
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

/// A deterministic interleaving of the G2D-1 race: B opens a transaction and reads (read view R0), A revokes `read` and
/// commits, the invalidation message arrives in B, then the same transaction of B calls `get_meta` (empty L1). Before
/// the fix the meta from R0 (`read` 1) was stored in the L1 of B and B's next requests were 200 until the L1 TTL of 600
/// seconds; after the fix the meta is loaded through a fresh read view (`karat_meta::get_meta_uncached`), so the next
/// request is 403.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g2d1_revoke_not_stale_from_old_read_view() {
    g2d1_run("g2dd", |env| async move {
        let list = "/api/resource/KT%20Series?limit_page_length=0";
        let b_site = env.b.state.sites.get(SITE).await.unwrap();
        let mut stale = Vec::new();
        for iter in 0..3 {
            g2d1_set_read(&env.a, &env.sys_token, "1").await;
            s15_eventually(&env.b, list, &env.tg_token, 200, "grant read").await;
            // A transaction of B with a read view from before A's commit.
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
                    "iteration {iter}: B {status} after the revoke (meta from the old transaction read={read_in_meta}) {body}"
                ));
            }
        }
        stale
    })
    .await;
}

/// The scenario of reviewer G2 (D6) with repetition: four tasks of the test user keep sending GET list KT Series to B
/// while A grants and revokes `read` through `permission_manager.update`. After each change and a pause of 1 second,
/// requests to B and A must agree (200 after a grant, 403 after a revoke). Review G2: a persistent stale revoke in 2/10
/// and 1/10 before the fix; a stale grant (a 403 that stays) is the same race in the other direction. A stale state is
/// repaired with `clear_doctype_cache` in A so that the next iteration stays meaningful. The number of iterations is
/// `G2D1_ITER` (default 6, about 20 seconds); the stale rate is printed. The code before the fix: 9 of 20 changes stale
/// (`G2D1_ITER=10`, handoff-g2fix).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g2d1_concurrent_revoke_under_load() {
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
                        "iteration {iter} {what}: B {status_b}, A {status_a} 1 second later (expected {want})"
                    ));
                    // Repair so that the next iteration is meaningful: an invalidation without a concurrent commit.
                    ctx.db.rollback_and_chain().await.unwrap();
                    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Series")
                        .await
                        .unwrap();
                    commit(&mut ctx).await;
                    s15_eventually(&env.b, list, &env.tg_token, want, "restored").await;
                }
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut requests = 0;
        for l in loaders {
            requests += l.await.unwrap();
        }
        eprintln!(
            "G2D-1 load: {} of {changes} permission changes stale, {requests} load requests on B",
            stale.len()
        );
        stale
    })
    .await;
}

// --------------------------------------------------------------------------------------------------------------- M5
// S17: roles through the real controller paths in A (plan section 3.2 S17, M5-D2 item 2, M5-D11 a, K-M5-31). Saving a
// User (`frappe.client.save`, `User.on_update` -> `frappe.clear_cache(user=...)` = `clear_user_cache` repeated after
// the commit) that revokes/adds a Has Role, and `Role.disabled` (`frappe.client.set_value`, `role.py:disable_role` ->
// `remove_roles` = `DELETE` of Has Role + `frappe.clear_cache()`): the first request of B after A's response is already
// correct, because the Redis hash `roles` is shared between processes and dropped after the commit. The random test
// role gets a Custom DocPerm `KT Series` read (KT Series already has Custom DocPerms in the fixture, so the new row is
// additive); for that reason both S17 cases hold [`G2D1_LOCK`], like the G2D-1 cases, which also change Custom DocPerms
// of KT Series. The second case repeats the load pattern of G2D-1 (D6 of review G2) for the role cache: four GET tasks
// on B while A revokes/adds a Has Role by saving the User. The target user logs in with a password (a cookie session,
// not an API token): a request with a token writes `tabUser.last_active` after every response
// (`sessions.py:Session.update`, `last_updated` empty), so that saving the same User in A fails with 1020 (MariaDB
// snapshot isolation, the same behaviour upstream); a session only writes to the DB every 600 seconds. The target holds
// KT Custom Role (desk, without permission on KT Simple/KT Series) so that its `user_type` stays System User and its
// session is not removed by `clear_sessions(force)`. The document that is sent back has an empty `api_secret` (the
// column `tabUser.api_secret` of an SQL user is empty), so `_save_passwords` deletes its secret as upstream; for that
// reason the target does not use a token. The job `create_contact` (`User.on_update`) is recorded and then dropped by
// the test queue [`S17Queue`], so that no job stays in the site's Redis queue. The shared Redis keys that are touched
// (A9): the fields of the test user, Administrator, and the whole user hashes (`clear_user_cache_all` from
// `remove_roles`), and the keys `*KT Series*` through `clear_doctype_cache`.
// ---------------------------------------------------------------------------------------------------------------

/// A fixture desk role without permission on KT Simple/KT Series that the S17 target user always holds.
const KT_CUSTOM: &str = "KT Custom Role";

/// S17 test job queue: the name of an enqueued method is recorded, the job is never pushed to Redis.
#[derive(Default)]
struct S17Queue(std::sync::Mutex<Vec<String>>);

impl karat_core::jobs::JobQueue for S17Queue {
    fn enqueue<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        req: karat_core::jobs::EnqueueRequest,
    ) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<Option<karat_core::jobs::JobId>>> {
        Box::pin(async move {
            self.0.lock().unwrap().push(req.method.to_string());
            Ok(None)
        })
    }

    fn push<'a>(
        &'a self,
        _site: &'a karat_core::Site,
        _env: karat_core::jobs::JobEnvelope,
    ) -> karat_core::BoxFuture<'a, karat_core::FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

/// S17 test process: the production registry `karat_cli::registry()` with the queue [`S17Queue`].
fn s17_start(sites: &Path, queue: Arc<S17Queue>) -> Proc {
    let mut reg = karat_cli::registry();
    reg.job_queue(queue);
    let state = AppState::new(
        AppConfig {
            sites: sites.to_owned(),
            apps: sites
                .parent()
                .map_or_else(|| "var/apps".into(), |v| v.join("apps")),
            assets: sites
                .parent()
                .map_or_else(|| PathBuf::from("var/assets"), |v| v.join("assets"))
                .into(),
            db_max_connections: 4,
            ..AppConfig::default()
        },
        reg,
    )
    .unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Proc { state, router }
}

/// Processes A and B, the test System Manager, the target user (KT User), and the test role with the prefix `prefix`.
struct S17Env {
    a: Proc,
    b: Proc,
    queue: Arc<S17Queue>,
    sysmgr: String,
    target: String,
    role: String,
    sys_token: String,
    /// The session `sid` of the target user (login in B, used in A and B).
    sid: String,
}

impl S17Env {
    async fn new(sites: &Path, prefix: &str) -> Self {
        let tag = karat_core::random::generate_hash(8).unwrap();
        let queue = Arc::new(S17Queue::default());
        let env = Self {
            a: s17_start(sites, queue.clone()),
            b: s17_start(sites, queue.clone()),
            queue,
            sysmgr: format!("{prefix}sm{tag}@example.com"),
            target: format!("{prefix}tg{tag}@example.com"),
            role: format!("{prefix}role{tag}"),
            sys_token: format!("{prefix}sm{tag}:ktlimitedsec001"),
            sid: String::new(),
        };
        let mut env = env;
        let mut ctx = admin_ctx(&env.a).await;
        s17_purge(&mut ctx, prefix).await;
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
        // KT Custom Role (desk) and the password `Karat#Test1` (hash copied from `user_limited`).
        exec(
            &mut ctx,
            "INSERT INTO `tabHas Role` (`name`, `parent`, `parenttype`, `parentfield`, `role`, `idx`, `creation`, `modified`) \
             VALUES (?, ?, 'User', 'roles', 'KT Custom Role', 2, NOW(6), NOW(6))",
            &[
                Value::from(format!("{}-role2", env.target)),
                Value::from(env.target.as_str()),
            ],
        )
        .await;
        exec(
            &mut ctx,
            "INSERT INTO `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
             SELECT 'User', ?, 'password', `password`, `encrypted` FROM `__Auth` \
             WHERE `doctype` = 'User' AND `name` = 'user_limited@example.com' AND `fieldname` = 'password'",
            &[Value::from(env.target.as_str())],
        )
        .await;
        exec(
            &mut ctx,
            "INSERT INTO `tabRole` (`name`, `role_name`, `desk_access`, `creation`, `modified`) \
             VALUES (?, ?, 1, NOW(6), NOW(6))",
            &[
                Value::from(env.role.as_str()),
                Value::from(env.role.as_str()),
            ],
        )
        .await;
        exec(
            &mut ctx,
            "INSERT INTO `tabCustom DocPerm` (`name`, `parent`, `role`, `permlevel`, `read`, `creation`, `modified`) \
             VALUES (?, 'KT Series', ?, 0, 1, NOW(6), NOW(6))",
            &[
                Value::from(format!("{}-cdp", env.role)),
                Value::from(env.role.as_str()),
            ],
        )
        .await;
        karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Series")
            .await
            .unwrap();
        // `Role.after_insert`: the role list of Administrator changes.
        karat_auth::session::clear_user_cache(&mut ctx, "Administrator")
            .await
            .unwrap();
        commit(&mut ctx).await;
        env.sid = s17_login(&env.b, &env.target).await;
        env
    }

    async fn teardown(&self) {
        let mut ctx = cleanup_ctx(&self.a).await;
        s17_cleanup(&mut ctx, &self.sysmgr, &self.target, &self.role).await;
    }
}

/// Traces of the S17 tests: the test role (Role, Custom DocPerm, Has Role, Version), the test users (`delete_user` plus
/// DocShare `share_with_self`, Version, DefaultValue, Sessions), and the Permission Log written by the test System
/// Manager. Empty values are skipped (what a failed run left: `clear_user_cache("")` would drop all `user:*` keys of
/// the site).
async fn s17_cleanup(ctx: &mut Ctx, sysmgr: &str, target: &str, role: &str) {
    ctx.db.rollback_and_chain().await.unwrap();
    for (sql, v) in [
        ("DELETE FROM `tabCustom DocPerm` WHERE `role` = ?", role),
        ("DELETE FROM `tabHas Role` WHERE `role` = ?", role),
        (
            "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'Role' AND `docname` = ?",
            role,
        ),
        ("DELETE FROM `tabRole` WHERE `name` = ?", role),
        ("DELETE FROM `tabPermission Log` WHERE `owner` = ?", sysmgr),
    ] {
        if !v.is_empty() {
            exec(ctx, sql, &[Value::from(v)]).await;
        }
    }
    let users: Vec<&str> = [sysmgr, target]
        .into_iter()
        .filter(|u| !u.is_empty())
        .collect();
    for &user in &users {
        // Sessions in the DB and Redis (`clear_sessions(user, keep_current=False, force=True)`).
        karat_auth::session::clear_sessions(ctx, user, false, true)
            .await
            .unwrap();
        for sql in [
            "DELETE FROM `tabActivity Log` WHERE `user` = ?",
            "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
            "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
            "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
            "DELETE FROM `tabSessions` WHERE `user` = ?",
        ] {
            exec(ctx, sql, &[Value::from(user)]).await;
        }
    }
    karat_meta::cache::clear_doctype_cache(ctx, "KT Series")
        .await
        .unwrap();
    karat_auth::session::clear_user_cache(ctx, "Administrator")
        .await
        .unwrap();
    commit(ctx).await;
    for &user in &users {
        delete_user(ctx, user).await;
    }
}

/// What an S17 run with the prefix `prefix` that failed before its teardown left (the lock [`G2D1_LOCK`] is held).
async fn s17_purge(ctx: &mut Ctx, prefix: &str) {
    let users = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `name` LIKE ? OR `name` LIKE ?",
        &[
            Value::from(format!("{prefix}sm%@example.com")),
            Value::from(format!("{prefix}tg%@example.com")),
        ],
    )
    .await
    .unwrap();
    let roles = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabRole` WHERE `name` LIKE ?",
        &[Value::from(format!("{prefix}role%"))],
    )
    .await
    .unwrap();
    let name = |r: &karat_db::Row| match r.get("name") {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    for r in &roles {
        s17_cleanup(ctx, "", "", &name(r)).await;
    }
    for u in &users {
        s17_cleanup(ctx, &name(u), "", "").await;
    }
}

/// Run the body of an S17 test in its own task (teardown also after a panic), then check the list of stale results.
async fn s17_run<F, Fut>(prefix: &str, body: F)
where
    F: FnOnce(Arc<S17Env>) -> Fut,
    Fut: std::future::Future<Output = Vec<String>> + Send + 'static,
{
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = G2D1_LOCK.lock().await;
    let env = Arc::new(S17Env::new(&sites, prefix).await);
    let res = tokio::spawn(body(env.clone())).await;
    env.teardown().await;
    match res {
        Ok(stale) => assert!(stale.is_empty(), "stale role changes: {stale:#?}"),
        Err(e) => match e.try_into_panic() {
            Ok(p) => std::panic::resume_unwind(p),
            Err(e) => panic!("S17 test body aborted: {e}"),
        },
    }
}

/// `frappe.client.save` of the User document `user` in A (test System Manager) with the table `roles` = `roles`; the
/// document is read first through `frappe.client.get` (the latest `modified` for `check_if_latest`).
async fn s17_save_roles(a: &Proc, sys_token: &str, user: &str, roles: &[&str]) {
    let (status, body) = get(
        a,
        &format!(
            "/api/method/frappe.client.get?doctype=User&name={}",
            urlencode(user)
        ),
        sys_token,
    )
    .await;
    assert_eq!(status, 200, "client.get User: {body}");
    let mut doc = body["message"].clone();
    doc["roles"] = Json::Array(
        roles
            .iter()
            .map(|r| serde_json::json!({"doctype": "Has Role", "role": r}))
            .collect(),
    );
    let (status, body) = post_form(
        a,
        "/api/method/frappe.client.save",
        sys_token,
        &[("doc", doc.to_string().as_str())],
    )
    .await;
    assert_eq!(status, 200, "client.save User roles {roles:?}: {body}");
}

/// `frappe.client.set_value("Role", role, "disabled", value)` in A.
async fn s17_set_disabled(a: &Proc, sys_token: &str, role: &str, value: &str) {
    let (status, body) = post_form(
        a,
        "/api/method/frappe.client.set_value",
        sys_token,
        &[
            ("doctype", "Role"),
            ("name", role),
            ("fieldname", "disabled"),
            ("value", value),
        ],
    )
    .await;
    assert_eq!(status, 200, "Role disabled={value}: {body}");
}

/// `POST /api/method/login` (password `Karat#Test1`) in process `p`: the value of the `sid` cookie.
async fn s17_login(p: &Proc, user: &str) -> String {
    let body = format!("usr={}&pwd={}", urlencode(user), urlencode("Karat#Test1"));
    let req = Request::builder()
        .method("POST")
        .uri("/api/method/login")
        .header("host", SITE)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let sid = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.strip_prefix("sid="))
        .and_then(|c| c.split(';').next())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        status,
        200,
        "login {user}: {}",
        String::from_utf8_lossy(&bytes)
    );
    sid.expect("login without a sid cookie")
}

/// GET `path` with the cookie `sid` in process `p`: (status, JSON body).
async fn get_sid(p: &Proc, path: &str, sid: &str) -> (u16, Json) {
    let req = Request::builder()
        .method("GET")
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("cookie", format!("sid={sid}"))
        .body(Body::empty())
        .unwrap();
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

/// Wait for status `want` in B through the target session (≤ 10 seconds).
async fn s17_eventually(b: &Proc, path: &str, sid: &str, want: u16, what: &str) {
    let t0 = Instant::now();
    loop {
        let (status, body) = get_sid(b, path, sid).await;
        if status == want {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "{what}: B never answered {want} within 10 seconds (last {status} {body})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The first request to B (and A) after A's response: status `want` for `path`, otherwise recorded as stale.
async fn s17_check(env: &S17Env, path: &str, want: u16, what: &str, stale: &mut Vec<String>) {
    let (status_b, body_b) = get_sid(&env.b, path, &env.sid).await;
    let (status_a, _) = get_sid(&env.a, path, &env.sid).await;
    if status_b != want || status_a != want {
        stale.push(format!(
            "{what}: B {status_b}, A {status_a} on the first request (expected {want}) {body_b}"
        ));
    }
}

/// Saving a User that revokes/adds a Has Role, and `Role.disabled` in A; B is correct at the first request (completion
/// criteria of plan section 3.2 S17).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s17_role_user_save_and_role_disabled_across_processes() {
    s17_run("s17rl", |env| async move {
        let simple = "/api/resource/KT%20Simple?limit_page_length=0";
        let series = "/api/resource/KT%20Series?limit_page_length=0";
        let mut stale = Vec::new();
        // B warms up the hash `roles` (KT User).
        s17_check(&env, simple, 200, "initial KT User", &mut stale).await;
        s17_check(&env, series, 200, "initial KT User KT Series", &mut stale).await;

        // Save the User without the role: the Has Role KT User is revoked.
        s17_save_roles(&env.a, &env.sys_token, &env.target, &[KT_CUSTOM]).await;
        s17_check(&env, simple, 403, "save User, remove KT User", &mut stale).await;
        // Save the User with KT User again.
        s17_save_roles(&env.a, &env.sys_token, &env.target, &[KT_CUSTOM, "KT User"]).await;
        s17_check(&env, simple, 200, "save User, add KT User", &mut stale).await;

        // Only the test role (Custom DocPerm KT Series read): KT Series 200, KT Simple 403.
        s17_save_roles(
            &env.a,
            &env.sys_token,
            &env.target,
            &[KT_CUSTOM, env.role.as_str()],
        )
        .await;
        s17_check(
            &env,
            series,
            200,
            "save User with the test role",
            &mut stale,
        )
        .await;
        s17_check(
            &env,
            simple,
            403,
            "save User with the test role, KT Simple",
            &mut stale,
        )
        .await;
        // `Role.disabled` = 1: `remove_roles` deletes the Has Role of the test role from all users.
        s17_set_disabled(&env.a, &env.sys_token, &env.role, "1").await;
        s17_check(&env, series, 403, "Role.disabled 1", &mut stale).await;
        // Enabled again: the Has Role does not come back by itself (upstream), so it is added by saving the User.
        s17_set_disabled(&env.a, &env.sys_token, &env.role, "0").await;
        s17_check(
            &env,
            series,
            403,
            "Role.disabled 0 without Has Role",
            &mut stale,
        )
        .await;
        s17_save_roles(
            &env.a,
            &env.sys_token,
            &env.target,
            &[KT_CUSTOM, env.role.as_str()],
        )
        .await;
        s17_check(
            &env,
            series,
            200,
            "save User with the test role again",
            &mut stale,
        )
        .await;

        let jobs = env.queue.0.lock().unwrap().clone();
        assert!(
            jobs.iter()
                .any(|m| m == "frappe.core.doctype.user.user.create_contact"),
            "User.on_update did not enqueue create_contact: {jobs:?}"
        );
        stale
    })
    .await;
}

/// The load pattern of G2D-1 (D6 of review G2, K-M5-31) for the role cache: four tasks of the target user keep sending
/// GET list KT Simple to B while A revokes and adds the Has Role KT User by saving the User. After each save and a
/// pause of 1 second, requests to B and A must agree (403 after a revoke, 200 after an add). A stale state is repaired
/// with `clear_user_cache` in A. The number of iterations is `S17_ROLE_ITER` (default 6); the stale rate is printed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s17_role_concurrent_revoke_under_load() {
    let iterations: usize = std::env::var("S17_ROLE_ITER")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    s17_run("s17rb", move |env| async move {
        let list = "/api/resource/KT%20Simple?limit_page_length=0";
        s17_eventually(&env.b, list, &env.sid, 200, "awal").await;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut loaders = Vec::new();
        for _ in 0..4 {
            let (env, stop) = (env.clone(), stop.clone());
            loaders.push(tokio::spawn(async move {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = get_sid(&env.b, list, &env.sid).await;
                    n += 1;
                }
                n
            }));
        }
        let mut ctx = admin_ctx(&env.a).await;
        let mut stale = Vec::new();
        let mut changes = 0;
        for iter in 0..iterations {
            for (roles, want, what) in [
                (&[KT_CUSTOM][..], 403, "remove"),
                (&[KT_CUSTOM, "KT User"][..], 200, "add"),
            ] {
                s17_save_roles(&env.a, &env.sys_token, &env.target, roles).await;
                changes += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
                let (status_b, _) = get_sid(&env.b, list, &env.sid).await;
                let (status_a, _) = get_sid(&env.a, list, &env.sid).await;
                if status_b != want || status_a != want {
                    stale.push(format!(
                        "iteration {iter} {what}: B {status_b}, A {status_a} 1 second later (expected {want})"
                    ));
                    ctx.db.rollback_and_chain().await.unwrap();
                    karat_auth::session::clear_user_cache(&mut ctx, &env.target)
                        .await
                        .unwrap();
                    commit(&mut ctx).await;
                    s17_eventually(&env.b, list, &env.sid, want, "restored").await;
                }
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut requests = 0;
        for l in loaders {
            requests += l.await.unwrap();
        }
        eprintln!(
            "S17 role load: {} of {changes} role changes stale, {requests} load requests on B",
            stale.len()
        );
        stale
    })
    .await;
}

// --------------------------------------------------------------------------------------------------------------- S18
// (M5 wave 3, completion criteria of plan section 3.2 S18, M5-D2 item 2c, K-M5-31/K-M5-35): User Permission through the
// real controller paths in A (test System Manager, HTTP): `frappe.client.insert` and `frappe.client.delete` of a User
// Permission (`user_permission.py:UserPermission.on_update`/`on_trash`: `frappe.cache.hdel("user_permissions", user)` +
// realtime `update_user_permissions` after-commit; the repeated `clear_user_cache` after the commit, M5-D11 a),
// `add_user_permissions` (insert per DocType through the controller), and `clear_user_permissions` (a direct
// `frappe.db.delete` + a full `frappe.clear_cache()`). The first request to B (and A) through the target user's session
// after A's response already uses the new User Permission (the Redis hash `user_permissions` is shared between
// processes). The second case: the load pattern of G2D-1 (D6 of review G2) for the User Permission cache (the re-read
// after HSET, `karat_perm::user_perm::recheck_rows`, S17). Uses [`S17Env`] (test System Manager, target KT User + KT
// Custom Role, target session in B) and [`G2D1_LOCK`]. Additional traces beyond `s17_cleanup`: Version and Deleted
// Document of User Permission owned by the test System Manager. The shared Redis keys that are touched (A9): the target
// user's fields in `user_permissions`/`roles`/`defaults::*`, and `clear_user_permissions` drops the whole site cache of
// the test DB (`frappe.clear_cache()`; sessions still come from the DB).
// ---------------------------------------------------------------------------------------------------------------

/// List of KT Simple (names only, ordered by name) restricted by the target user's User Permission.
const S18_LIST: &str =
    "/api/resource/KT%20Simple?limit_page_length=0&order_by=name%20asc&fields=%5B%22name%22%5D";

/// The KT Simple names that the session `sid` sees in process `p`.
async fn s18_visible(p: &Proc, sid: &str) -> (u16, Vec<String>) {
    let (status, body) = get_sid(p, S18_LIST, sid).await;
    (status, names(&body))
}

/// `frappe.client.insert` of a User Permission `KT Simple` = `value` (apply_to_all) for `user` in A: the document name.
async fn s18_insert(a: &Proc, sys_token: &str, user: &str, value: &str) -> String {
    let doc = serde_json::json!({
        "doctype": "User Permission",
        "user": user,
        "allow": "KT Simple",
        "for_value": value,
        "apply_to_all_doctypes": 1,
    });
    let (status, body) = post_form(
        a,
        "/api/method/frappe.client.insert",
        sys_token,
        &[("doc", doc.to_string().as_str())],
    )
    .await;
    assert_eq!(status, 200, "insert User Permission {value}: {body}");
    body["message"]["name"].as_str().unwrap().to_owned()
}

/// `frappe.client.delete` of the User Permission `name` in A.
async fn s18_delete(a: &Proc, sys_token: &str, name: &str) {
    let (status, body) = post_form(
        a,
        "/api/method/frappe.client.delete",
        sys_token,
        &[("doctype", "User Permission"), ("name", name)],
    )
    .await;
    assert_eq!(status, 200, "delete User Permission {name}: {body}");
}

/// S18 traces of the test System Manager that `s17_cleanup` does not remove (Version and Deleted Document of User
/// Permission); the target's User Permissions are removed by `delete_user`. Empty values are skipped.
async fn s18_cleanup(ctx: &mut Ctx, sysmgr: &str) {
    if sysmgr.is_empty() {
        return;
    }
    ctx.db.rollback_and_chain().await.unwrap();
    for sql in [
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User Permission' AND `owner` = ?",
        "DELETE FROM `tabDeleted Document` WHERE `deleted_doctype` = 'User Permission' AND `owner` = ?",
    ] {
        exec(ctx, sql, &[Value::from(sysmgr)]).await;
    }
    commit(ctx).await;
}

/// Like [`s17_run`], plus [`s18_cleanup`] before the teardown and for what a failed run with the same prefix left.
async fn s18_run<F, Fut>(prefix: &str, body: F)
where
    F: FnOnce(Arc<S17Env>) -> Fut,
    Fut: std::future::Future<Output = Vec<String>> + Send + 'static,
{
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = G2D1_LOCK.lock().await;
    {
        let probe = start(&sites);
        let mut ctx = admin_ctx(&probe).await;
        let left = karat_db::sql(
            &mut ctx.db,
            "SELECT DISTINCT `owner` FROM `tabVersion` WHERE `ref_doctype` = 'User Permission' AND `owner` LIKE ?",
            &[Value::from(format!("{prefix}sm%@example.com"))],
        )
        .await
        .unwrap();
        for r in &left {
            if let Some(Value::Str(owner)) = r.get("owner") {
                s18_cleanup(&mut ctx, owner).await;
            }
        }
    }
    let env = Arc::new(S17Env::new(&sites, prefix).await);
    let res = tokio::spawn(body(env.clone())).await;
    {
        let mut ctx = cleanup_ctx(&env.a).await;
        s18_cleanup(&mut ctx, &env.sysmgr).await;
    }
    env.teardown().await;
    match res {
        Ok(stale) => assert!(stale.is_empty(), "stale User Permission: {stale:#?}"),
        Err(e) => match e.try_into_panic() {
            Ok(p) => std::panic::resume_unwind(p),
            Err(e) => panic!("S18 test body aborted: {e}"),
        },
    }
}

/// The first request to B and then A through the target session: status 200 and visible names = `want`, otherwise
/// recorded as stale.
async fn s18_check(env: &S17Env, want: &[String], what: &str, stale: &mut Vec<String>) {
    let (status_b, names_b) = s18_visible(&env.b, &env.sid).await;
    let (status_a, names_a) = s18_visible(&env.a, &env.sid).await;
    if status_b != 200 || status_a != 200 || names_b != want || names_a != want {
        stale.push(format!(
            "{what}: B {status_b} {names_b:?}, A {status_a} {names_a:?} on the first request (expected {want:?})"
        ));
    }
}

fn s18_names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// User Permission through the real controller paths in A; B is correct at the first request (completion criteria of
/// plan section 3.2 S18, plan 2c "the first request is correct for ... User Permission").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s18_user_permission_controller_across_processes() {
    s18_run("s18up", |env| async move {
        let mut stale = Vec::new();
        // B warms up the hash `user_permissions` of the target (without a User Permission: all of KT Simple).
        let (status, all) = s18_visible(&env.b, &env.sid).await;
        assert_eq!(status, 200, "initial KT Simple list");
        assert!(
            all.len() > 2 && all.iter().any(|n| n == "kt-simple-seed-1"),
            "incomplete KT Simple seed: {all:?}"
        );
        s18_check(&env, &all, "initial, without User Permission", &mut stale).await;

        let up2 = s18_insert(&env.a, &env.sys_token, &env.target, "kt-simple-seed-2").await;
        s18_check(
            &env,
            &s18_names(&["kt-simple-seed-2"]),
            "insert User Permission seed-2",
            &mut stale,
        )
        .await;

        let data = serde_json::json!({
            "user": env.target,
            "doctype": "KT Simple",
            "docname": "kt-simple-seed-1",
            "apply_to_all_doctypes": 1,
            "is_default": 0,
            "hide_descendants": 0,
            "applicable_doctypes": [],
        });
        let (status, body) = post_form(
            &env.a,
            "/api/method/frappe.core.doctype.user_permission.user_permission.add_user_permissions",
            &env.sys_token,
            &[("data", data.to_string().as_str())],
        )
        .await;
        assert_eq!(status, 200, "add_user_permissions: {body}");
        s18_check(
            &env,
            &s18_names(&["kt-simple-seed-1", "kt-simple-seed-2"]),
            "add_user_permissions seed-1",
            &mut stale,
        )
        .await;

        s18_delete(&env.a, &env.sys_token, &up2).await;
        s18_check(
            &env,
            &s18_names(&["kt-simple-seed-1"]),
            "delete User Permission seed-2",
            &mut stale,
        )
        .await;

        let (status, body) = post_form(
            &env.a,
            "/api/method/frappe.core.doctype.user_permission.user_permission.clear_user_permissions",
            &env.sys_token,
            &[("user", env.target.as_str()), ("for_doctype", "KT Simple")],
        )
        .await;
        assert_eq!(status, 200, "clear_user_permissions: {body}");
        assert_eq!(body["message"], 1, "clear_user_permissions count: {body}");
        s18_check(&env, &all, "clear_user_permissions", &mut stale).await;
        stale
    })
    .await;
}

/// The load pattern of G2D-1 (D6 of review G2, K-M5-31) for the User Permission cache: four tasks of the target session
/// keep sending GET list KT Simple to B while A inserts and deletes a User Permission through the controller. After
/// each change and a pause of 1 second, B and A must agree. A stale state is repaired with `clear_user_cache` in A. The
/// number of iterations is `S18_UP_ITER` (default 6); the stale rate is printed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn s18_user_permission_concurrent_under_load() {
    let iterations: usize = std::env::var("S18_UP_ITER")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    s18_run("s18ub", move |env| async move {
        let (status, all) = s18_visible(&env.b, &env.sid).await;
        assert_eq!(status, 200, "initial KT Simple list");
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut loaders = Vec::new();
        for _ in 0..4 {
            let (env, stop) = (env.clone(), stop.clone());
            loaders.push(tokio::spawn(async move {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = get_sid(&env.b, S18_LIST, &env.sid).await;
                    n += 1;
                }
                n
            }));
        }
        let mut ctx = admin_ctx(&env.a).await;
        let mut stale = Vec::new();
        let mut changes = 0;
        let only2 = s18_names(&["kt-simple-seed-2"]);
        for iter in 0..iterations {
            let name = s18_insert(&env.a, &env.sys_token, &env.target, "kt-simple-seed-2").await;
            for (step, want) in [("insert", &only2), ("delete", &all)] {
                if step == "delete" {
                    s18_delete(&env.a, &env.sys_token, &name).await;
                }
                changes += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
                let (status_b, names_b) = s18_visible(&env.b, &env.sid).await;
                let (status_a, names_a) = s18_visible(&env.a, &env.sid).await;
                if status_b != 200 || status_a != 200 || &names_b != want || &names_a != want {
                    stale.push(format!(
                        "iteration {iter} {step}: B {status_b} {} names, A {status_a} {} names 1 second later \
                         (expected {} names)",
                        names_b.len(),
                        names_a.len(),
                        want.len()
                    ));
                    ctx.db.rollback_and_chain().await.unwrap();
                    karat_auth::session::clear_user_cache(&mut ctx, &env.target)
                        .await
                        .unwrap();
                    commit(&mut ctx).await;
                }
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut requests = 0;
        for l in loaders {
            requests += l.await.unwrap();
        }
        eprintln!(
            "S18 User Permission load: {} of {changes} changes stale, {requests} load requests on B",
            stale.len()
        );
        stale
    })
    .await;
}

// ---------------------------------------------------------------------------------------------------------------
// G3-fix-a (G3-fix-u; D6 of review G2, review G3 4.3, handoff-s17 issues item 5): the fill-after-drop race of the Redis
// key `masked_fields::KT Types::::<user>` (`karat-perm/src/fields.rs:masked_fields`, `model/meta.py:get_masked_fields`
// without a TTL). A changes the `mask` permission of KT User on KT Types through `permission_manager.update`
// (`setup_custom_perms` copies DocPerm to Custom DocPerm, then `clear_doctype_cache` = drop `*KT Types*`, repeated
// after the commit); B reads the `masked_note` of `ktt-004` as a KT User test user (the real `0812-3456-7890` if `mask`
// is granted, `XXXXXXXX` if not). The teardown deletes the Custom DocPerms of KT Types (the fixture has none) and drops
// `*KT Types*` (A9).
// ---------------------------------------------------------------------------------------------------------------

/// List of KT Types `ktt-004` with `masked_note` (`/api/resource`, `fields` and `filters` encoded).
const G3FA_LIST: &str = "/api/resource/KT%20Types?fields=%5B%22name%22%2C%22masked_note%22%5D\
                         &filters=%5B%5B%22name%22%2C%22%3D%22%2C%22ktt-004%22%5D%5D";

/// The real value of `masked_note` of `ktt-004` (fixture v2).
const G3FA_REAL: &str = "0812-3456-7890";

/// `permission_manager.update(KT Types, KT User, 0, mask, value)` in A.
async fn g3fa_set_mask(a: &Proc, sys_token: &str, value: &str) {
    let (status, body) = post_form(
        a,
        "/api/method/frappe.core.page.permission_manager.permission_manager.update",
        sys_token,
        &[
            ("doctype", "KT Types"),
            ("role", "KT User"),
            ("permlevel", "0"),
            ("ptype", "mask"),
            ("value", value),
        ],
    )
    .await;
    assert_eq!(status, 200, "update mask {value}: {body}");
}

/// True if the `masked_note` that the test user sees in `p` is the real value (not masked).
async fn g3fa_unmasked(p: &Proc, token: &str) -> bool {
    let (status, body) = get(p, G3FA_LIST, token).await;
    assert_eq!(status, 200, "list KT Types: {body}");
    body["data"][0]["masked_note"].as_str() == Some(G3FA_REAL)
}

/// Restore the fixture permissions of KT Types (no Custom DocPerm) and drop `*KT Types*`.
async fn g3fa_cleanup(ctx: &mut Ctx, sysmgr: &str) {
    ctx.db.rollback_and_chain().await.unwrap();
    exec(
        ctx,
        "DELETE FROM `tabCustom DocPerm` WHERE `parent` = 'KT Types'",
        &[],
    )
    .await;
    exec(
        ctx,
        "DELETE FROM `tabPermission Log` WHERE `owner` = ?",
        &[Value::from(sysmgr)],
    )
    .await;
    karat_meta::cache::clear_doctype_cache(ctx, "KT Types")
        .await
        .unwrap();
    commit(ctx).await;
}

/// [`g2d1_run`] with the KT Types teardown after the body (also if the body panics).
async fn g3fa_run<F, Fut>(prefix: &str, body: F)
where
    F: FnOnce(Arc<G2d1Env>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Vec<String>> + Send + 'static,
{
    g2d1_run(prefix, move |env| async move {
        let mut ctx = admin_ctx(&env.a).await;
        g3fa_cleanup(&mut ctx, &env.sysmgr).await;
        let res = tokio::spawn(body(env.clone())).await;
        g3fa_cleanup(&mut ctx, &env.sysmgr).await;
        match res {
            Ok(stale) => stale,
            Err(e) => match e.try_into_panic() {
                Ok(p) => std::panic::resume_unwind(p),
                Err(e) => panic!("G3-fix-a test body aborted: {e}"),
            },
        }
    })
    .await;
}

/// A deterministic interleaving of the G3-fix-a race: a request of B already holds the meta of KT Types with `mask`
/// granted (read before A's commit), A revokes `mask` and commits (the keys `*KT Types*` are dropped after the commit,
/// the invalidation message arrives in B), then the same request of B computes `masked_fields` from its old meta and
/// fills Redis. Before the fix that key held `[]` (no masked fields) without a TTL, so that B's next requests read the
/// real value until the next invalidation; after the fix a recomputation from fresh meta drops that key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g3fixa_masked_fields_not_stale_after_discard() {
    g3fa_run("g3fd", |env| async move {
        let b_site = env.b.state.sites.get(SITE).await.unwrap();
        let mut stale = Vec::new();
        for iter in 0..3 {
            g3fa_set_mask(&env.a, &env.sys_token, "1").await;
            let t0 = Instant::now();
            while !g3fa_unmasked(&env.b, &env.tg_token).await {
                assert!(t0.elapsed() < Duration::from_secs(10), "mask grant not visible on B");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            // The meta of B's request with `mask` granted (L1 of B, before A's commit).
            let mut bctx = user_ctx(&env.b, &env.target).await;
            karat_http::bridge::install(&env.b.state.registry, &mut bctx);
            let meta = karat_meta::get_meta(&mut bctx, "KT Types").await.unwrap();
            let from = b_site.epochs.current(karat_core::cache::CacheKind::Meta);
            g3fa_set_mask(&env.a, &env.sys_token, "0").await;
            g2d1_wait_invalidated(&env.b, from).await;
            let masked = karat_http::bridge::masked_fields(&mut bctx, &meta, None)
                .await
                .unwrap();
            bctx.db.rollback_and_chain().await.unwrap();
            drop(bctx);
            if g3fa_unmasked(&env.b, &env.tg_token).await {
                stale.push(format!(
                    "iteration {iter}: B read the original value after the mask revoke (the filling request saw {} masked \
                     fields)",
                    masked.len()
                ));
            }
        }
        stale
    })
    .await;
}

/// The variant of `g2d1_concurrent_revoke_under_load` for masked fields (proposal G3-fix-a): four tasks of the test
/// user keep reading `masked_note` in B while A grants and revokes `mask`. After each change and a pause of 1 second, B
/// and A must agree (the real value after a grant, masked after a revoke). The number of iterations is `G2D1_ITER`
/// (default 6).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g3fixa_concurrent_mask_revoke_under_load() {
    let iterations: usize = std::env::var("G2D1_ITER")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    g3fa_run("g3fl", move |env| async move {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut loaders = Vec::new();
        for _ in 0..4 {
            let (env, stop) = (env.clone(), stop.clone());
            loaders.push(tokio::spawn(async move {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = get(&env.b, G3FA_LIST, &env.tg_token).await;
                    n += 1;
                }
                n
            }));
        }
        let mut ctx = admin_ctx(&env.a).await;
        let mut stale = Vec::new();
        let mut changes = 0;
        for iter in 0..iterations {
            for (value, want, what) in [("1", true, "grant"), ("0", false, "revoke")] {
                g3fa_set_mask(&env.a, &env.sys_token, value).await;
                changes += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
                let b = g3fa_unmasked(&env.b, &env.tg_token).await;
                let a = g3fa_unmasked(&env.a, &env.tg_token).await;
                if b != want || a != want {
                    stale.push(format!(
                        "iteration {iter} {what}: B original={b}, A original={a} 1 second later (expected {want})"
                    ));
                    ctx.db.rollback_and_chain().await.unwrap();
                    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Types")
                        .await
                        .unwrap();
                    commit(&mut ctx).await;
                }
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut requests = 0;
        for l in loaders {
            requests += l.await.unwrap();
        }
        eprintln!(
            "G3-fix-a load: {} of {changes} mask changes stale, {requests} load requests on B",
            stale.len()
        );
        stale
    })
    .await;
}
