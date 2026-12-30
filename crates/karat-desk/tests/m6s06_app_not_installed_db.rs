//! Hooks of a Rust app that point to a function of another app (M6 S6, FR-SDK-1; `frappe/__init__.py:get_attr`): as
//! long as the app that owns the function is not installed on the site, the answer is `AppNotInstalledError` and
//! the function does not run. `apps.py:get_apps` catches that error per `add_to_apps_screen` entry (G1A-1).
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test m6s06_app_not_installed_db
//! ```
//!
//! The list of installed apps is filled in the cache of the test process; the test transaction is rolled back.
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used)]

use karat_core::{
    BoxFuture, Ctx, Document, ExcType, FrappeResult, RequestHead, SystemClock, Value,
};
use karat_db::query::plan::PermCond;
use karat_doc::DocState;
use karat_doc::controller::{self, ControllerRegistry, Event};
use karat_sdk::app::{AppCallables, AppDef, AppSet, Callable, install_apps, site_callable};
use karat_sdk::report::ReportRegistry;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Once};

static CALLS: AtomicUsize = AtomicUsize::new(0);
static SCREEN: AtomicUsize = AtomicUsize::new(0);

fn called<T>(value: T) -> FrappeResult<T> {
    CALLS.fetch_add(1, Ordering::SeqCst);
    Ok(value)
}

fn login<'a>(_: &'a mut Ctx, _: &'a str) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async { called(()) })
}

fn boot<'a>(_: &'a mut Ctx, _: &'a mut Map<String, Json>) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async { called(()) })
}

fn permission<'a>(_: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async { called(true) })
}

/// `has_permission` of the app screen of `app_a` itself: its answer depends on the user.
fn screen<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        SCREEN.fetch_add(1, Ordering::SeqCst);
        Ok(ctx.user == "Administrator")
    })
}

fn doc_permission<'a>(
    _: &'a mut Ctx,
    _: &'a Document,
    _: &'a str,
    _: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async { called(true) })
}

fn condition<'a>(
    _: &'a mut Ctx,
    _: &'a str,
    _: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async { called(None) })
}

fn mark<'a>(
    _: &'a mut Ctx,
    _: &'a mut DocState,
    _: Event,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async { called(None) })
}

fn app(name: &'static str, hooks: Json, callables: AppCallables) -> AppDef {
    AppDef {
        name,
        title: "Uji",
        version: "0.0.1",
        files: karat_upstream::frappe_app(),
        hooks,
        patches: Vec::new(),
        dashboards: Vec::new(),
        form_grid_templates: Vec::new(),
        callables,
        reports: ReportRegistry::default(),
    }
}

/// Except for `screen`, all functions that the hooks of `app_a` point to belong to `app_b`; `app_luar` is not in
/// this binary.
fn install() {
    static DONE: Once = Once::new();
    DONE.call_once(install_once);
}

fn install_once() {
    let hooks = json!({
        "before_login": ["app_b.h.login"],
        "add_to_apps_screen": [
            { "title": "B", "route": "/b", "has_permission": "app_b.h.permission" },
            { "title": "Luar", "route": "/luar", "has_permission": "app_luar.h.permission" },
            { "title": "A", "route": "/a", "has_permission": "app_a.h.screen" },
        ],
        "has_permission": { "KT Simple": "app_b.h.doc_permission" },
        "permission_query_conditions": { "KT Simple": "app_b.h.condition" },
        "doc_events": { "KT Simple": { "validate": "app_b.h.mark" } },
    });
    let mut callables = AppCallables::default();
    for (path, callable) in [
        ("app_b.h.login", Callable::Login(login)),
        ("app_b.h.boot", Callable::Boot(boot)),
        ("app_b.h.permission", Callable::AppPermission(permission)),
        (
            "app_b.h.doc_permission",
            Callable::HasPermission(doc_permission),
        ),
        ("app_b.h.condition", Callable::QueryCondition(condition)),
    ] {
        callables.insert(path, callable).unwrap();
    }
    let mut set = AppSet::default();
    let mut own = AppCallables::default();
    own.insert("app_a.h.screen", Callable::AppPermission(screen))
        .unwrap();
    set.insert(app("app_a", hooks, own)).unwrap();
    set.insert(app("app_b", json!({}), callables)).unwrap();
    let hooks =
        json!({ "add_to_apps_screen": [{ "title": "C", "has_permission": "app_c.h.belum" }] });
    set.insert(app("app_c", hooks, AppCallables::default()))
        .unwrap();
    assert!(install_apps(set).is_ok());
    let mut controllers = ControllerRegistry::builtin();
    controllers.doc_event("app_b.h.mark", mark);
    assert!(controller::install(controllers).is_ok());
}

/// The result of every kind of hook in `app_a`, with the hook name.
async fn run_hooks(ctx: &mut Ctx) -> Vec<(&'static str, FrappeResult<()>)> {
    let mut out = Vec::new();
    let r = karat_auth::hooks::run_trigger(ctx, "before_login", "Administrator").await;
    out.push(("before_login", r));
    let r = karat_auth::apps::call_app_permission(ctx, "app_b.h.permission").await;
    out.push(("add_to_apps_screen", r.map(|_| ())));
    let data = json!({ "doctype": "KT Simple", "title": "uji app_b" });
    let data = data.as_object().unwrap().clone();
    let mut st = DocState::from_dict(ctx, data).await.unwrap();
    let r = karat_perm::hooks::call_has_permission(
        ctx,
        "app_b.h.doc_permission",
        &st.doc,
        "read",
        "Administrator",
    );
    out.push(("has_permission", r.await.map(|_| ())));
    let r = karat_perm::hooks::call_query_conditions(
        ctx,
        "app_b.h.condition",
        "Administrator",
        "KT Simple",
    );
    out.push(("permission_query_conditions", r.await.map(|_| ())));
    let r = karat_doc::dispatch::run_method(ctx, &mut st, Event::Validate).await;
    out.push(("doc_events", r.map(|_| ())));
    let r = match site_callable(ctx, "app_b.h.boot").await {
        Ok(Some(Callable::Boot(hook))) => hook(ctx, &mut Map::new()).await,
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e),
    };
    out.push(("extend_bootinfo", r));
    out
}

async fn context() -> Option<Ctx> {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    install();
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), ss);
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

fn installed(ctx: &Ctx, apps: &[&str]) {
    let apps = apps.iter().map(|a| (*a).to_owned()).collect();
    karat_db::globals::prime_installed_apps(&ctx.site, apps);
}

async fn set_installed(ctx: &Ctx, value: &str) {
    let mut c = karat_db::detached::pool(&ctx.site).acquire().await.unwrap();
    karat_db::execute_conn(
        &mut c,
        "UPDATE `tabDefaultValue` SET `defvalue` = ? WHERE `parent` = '__global' AND `defkey` = 'installed_apps'",
        &[Value::from(value)],
    )
    .await
    .unwrap();
}

/// `karat_doc::guard::hooks` reads `installed_apps` from the DB into its own cache, not from what [`installed`]
/// fills. The value in the DB is restored before the result is checked.
async fn load_doc_events(ctx: &mut Ctx) {
    set_installed(ctx, r#"["frappe", "karat_fixtures", "app_a"]"#).await;
    let hooks = karat_doc::guard::hooks(ctx).await;
    set_installed(ctx, r#"["frappe", "karat_fixtures"]"#).await;
    let hooks = hooks.unwrap();
    assert!(hooks.dict("doc_events").unwrap().contains_key("KT Simple"));
}

#[tokio::test(flavor = "multi_thread")]
async fn hooks_to_app_that_is_not_installed() {
    let Some(mut ctx) = context().await else {
        return;
    };
    load_doc_events(&mut ctx).await;
    installed(&ctx, &["frappe", "karat_fixtures", "app_a"]);
    for (hook, result) in run_hooks(&mut ctx).await {
        let e = result.err().unwrap_or_else(|| panic!("{hook} ran"));
        assert_eq!(e.exc, ExcType::AppNotInstalledError, "{hook}: {e:?}");
        assert_eq!(e.message, "App app_b is not installed", "{hook}");
    }
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    // An app outside the binary: the same upstream error, not D-4.
    let e = karat_auth::apps::call_app_permission(&mut ctx, "app_luar.h.permission").await;
    assert_eq!(e.unwrap_err().exc, ExcType::AppNotInstalledError);

    installed(&ctx, &["frappe", "karat_fixtures", "app_a", "app_b"]);
    for (hook, result) in run_hooks(&mut ctx).await {
        assert!(result.is_ok(), "{hook}: {result:?}");
    }
    assert_eq!(CALLS.load(Ordering::SeqCst), 6);
}

/// Error Log rows of `get_apps` for one path. The table is MyISAM: the rollback of the test transaction does not
/// cover it.
async fn error_logs(ctx: &mut Ctx, path: &str) -> usize {
    karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabError Log` WHERE `method` = ?",
        &[Value::from(format!(
            "Failed to call has_permission hook ({path}) for app_a"
        ))],
    )
    .await
    .unwrap()
    .len()
}

async fn clear_error_logs(ctx: &mut Ctx) {
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabError Log` WHERE `method` LIKE 'Failed to call has_permission hook (%) for app_a'",
        &[],
    )
    .await
    .unwrap();
}

/// `frappe/apps.py:get_apps` (36-73): `AppNotInstalledError` from `frappe.get_attr(has_permission_path)` is one of
/// the errors that the per-entry `try` catches, so that entry is skipped with one Error Log and the other entries
/// stay. The result is `@request_cache` (`utils/caching.py:54-66`) without a user key. A path of an installed app
/// without an implementation is still D-4.
#[tokio::test(flavor = "multi_thread")]
async fn get_apps_skips_failing_entries() {
    let Some(mut ctx) = context().await else {
        return;
    };
    clear_error_logs(&mut ctx).await;
    installed(&ctx, &["frappe", "karat_fixtures", "app_a"]);
    karat_auth::apps::hooks_d4_precheck(&mut ctx, "Administrator", true)
        .await
        .unwrap();
    let routes =
        |apps: Vec<Json>| -> Vec<Json> { apps.into_iter().map(|a| a["route"].clone()).collect() };
    for user in ["Administrator", "user_limited@example.com"] {
        ctx.set_user(user, Some("System User".into()));
        let apps = karat_auth::apps::get_apps(&mut ctx).await.unwrap();
        assert_eq!(routes(apps), ["/a"], "{user}");
    }
    let logs = (
        error_logs(&mut ctx, "app_b.h.permission").await,
        error_logs(&mut ctx, "app_luar.h.permission").await,
    );
    clear_error_logs(&mut ctx).await;
    assert_eq!(logs, (1, 1));
    assert_eq!(SCREEN.load(Ordering::SeqCst), 1);

    let mut ctx = context().await.unwrap();
    installed(&ctx, &["frappe", "app_c"]);
    let e = karat_auth::apps::get_apps(&mut ctx).await.unwrap_err();
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
}
