//! M6 S2 (U11 option A', M6-D18, DEV-4, DEV-62): the Server Script gate answers like Frappe with
//! `server_script_enabled` off. The expected values were measured on the ephemeral oracle of this stage (22 Dec 2026,
//! `docs/m6/handoff-s02.md`), not inferred from the source.
//!
//! The scripts are planted in a request transaction that is rolled back when the `Ctx` is dropped;
//! `karat_perm::cache::bypass` makes the script map be read in that transaction without touching L1 or the shared
//! Redis. The rate limit counter uses a unique script name and its key is deleted at the end of the test.
//!
//! ```sh
//! KARAT_DB=karat_m6s02 KARAT_SITES_DIR=var/sites-karat_m6s02 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s02 cargo test -p karat-doc --test m6s02_server_script_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::controller::Use;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::server_script::{self, api_gate, doc_event_gate, scheduled_gate};
use karat_doc::{DocState, guard, lifecycle};
use karat_http::Registry;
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
    ctx.request_ip = Some("127.0.0.1".into());
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    Some(ctx)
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

/// One `tabServer Script` row; fields that are not given use the Frappe defaults.
#[derive(Default)]
struct Script<'a> {
    name: &'a str,
    script_type: &'a str,
    doctype: Option<&'a str>,
    event: Option<&'a str>,
    api_method: Option<&'a str>,
    allow_guest: i64,
    disabled: i64,
    /// `rate_limit_count` when `enable_rate_limit`.
    limit: Option<i64>,
}

async fn plant_row(ctx: &mut Ctx, s: Script<'_>) {
    let opt = |v: Option<&str>| v.map_or(Value::Null, Value::from);
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabServer Script` (`name`, `creation`, `modified`, `owner`, `modified_by`, `script_type`, \
         `reference_doctype`, `doctype_event`, `api_method`, `allow_guest`, `disabled`, `enable_rate_limit`, \
         `rate_limit_count`, `rate_limit_seconds`, `script`) \
         VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', ?, ?, ?, ?, ?, ?, ?, ?, 600, 'pass')",
        &[
            Value::from(s.name),
            Value::from(s.script_type),
            opt(s.doctype),
            opt(s.event),
            opt(s.api_method),
            Value::Int(s.allow_guest),
            Value::Int(s.disabled),
            Value::Int(i64::from(s.limit.is_some())),
            Value::Int(s.limit.unwrap_or(5)),
        ],
    )
    .await
    .unwrap();
    karat_perm::cache::bypass(ctx);
}

async fn event(ctx: &mut Ctx, name: &str, doctype: &str, event: &str) {
    plant_row(
        ctx,
        Script {
            name,
            script_type: "DocType Event",
            doctype: Some(doctype),
            event: Some(event),
            ..Script::default()
        },
    )
    .await;
}

fn guest(ctx: &mut Ctx) {
    ctx.set_user("Guest", Some("Website User".into()));
}

/// 403 `ServerScriptNotEnabled` with one red message titled "Server Scripts Disabled"; `message_log` is cleared.
#[track_caller]
fn assert_disabled(ctx: &mut Ctx, res: FrappeResult<impl std::fmt::Debug>) {
    let err = res.unwrap_err();
    assert_eq!(err.exc, ExcType::ServerScriptNotEnabled, "{err:?}");
    assert_eq!(err.http_status_code(), 403);
    assert!(
        err.exception_line().starts_with(
            "frappe.utils.safe_exec.ServerScriptNotEnabled: Server Scripts are disabled."
        ),
        "{}",
        err.exception_line()
    );
    let log = std::mem::take(&mut ctx.message_log);
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].title, "Server Scripts Disabled");
    assert_eq!(log[0].indicator.as_deref(), Some("red"));
}

/// An error without a message (`raise frappe.X`): `message_log` is empty.
#[track_caller]
fn assert_plain(ctx: &Ctx, res: FrappeResult<()>, exc: ExcType) {
    let err = res.unwrap_err();
    assert_eq!(err.exc, exc, "{err:?}");
    assert_eq!(err.message, "");
    assert!(ctx.message_log.is_empty(), "{:?}", ctx.message_log);
}

async fn insert(ctx: &mut Ctx, doc: Json) -> Result<DocState, FrappeError> {
    let Json::Object(doc) = doc else {
        panic!("not an object")
    };
    let mut st = DocState::from_dict(ctx, doc).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.map(|_| st)
}

async fn title_count(ctx: &mut Ctx, doctype: &str, title: &str) -> i64 {
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT COUNT(*) AS n FROM `tab{doctype}` WHERE `title` = ?"),
        &[Value::from(title)],
    )
    .await
    .unwrap();
    match rows[0].get("n") {
        Some(Value::Int(n)) => *n,
        other => panic!("{other:?}"),
    }
}

/// `ServerScript.execute_method` -> `execute_api_server_script`: the script type is checked before the Guest
/// permission, the Guest permission before `safe_exec`. A `disabled` script and another `cmd` (case-sensitive) go on to
/// `get_attr`.
#[tokio::test]
async fn api_check_order() {
    let mut ctx = db_ctx!();
    let api = |name, api_method, allow_guest, disabled| Script {
        name,
        script_type: "API",
        api_method: Some(api_method),
        allow_guest,
        disabled,
        ..Script::default()
    };
    plant_row(&mut ctx, api("m6s02-api", "m6s02_api", 0, 0)).await;
    plant_row(&mut ctx, api("m6s02-guest", "m6s02_guest", 1, 0)).await;
    plant_row(&mut ctx, api("m6s02-off", "m6s02_off", 1, 1)).await;
    plant_row(
        &mut ctx,
        Script {
            name: "m6s02-sched",
            script_type: "Scheduler Event",
            api_method: Some("m6s02_sched"),
            ..Script::default()
        },
    )
    .await;

    for cmd in ["frappe.ping", "m6s02_off", "M6S02_API", ""] {
        api_gate(&mut ctx, cmd).await.unwrap();
    }
    let res = api_gate(&mut ctx, "m6s02_api").await;
    assert_disabled(&mut ctx, res);
    let res = api_gate(&mut ctx, "m6s02_sched").await;
    assert_plain(&ctx, res, ExcType::DoesNotExistError);

    guest(&mut ctx);
    let res = api_gate(&mut ctx, "m6s02_api").await;
    assert_plain(&ctx, res, ExcType::PermissionError);
    let res = api_gate(&mut ctx, "m6s02_sched").await;
    assert_plain(&ctx, res, ExcType::DoesNotExistError);
    let res = api_gate(&mut ctx, "m6s02_guest").await;
    assert_disabled(&mut ctx, res);
}

/// `rate_limit(limit, seconds, endpoint="server_script:<name>")`: the counter per IP goes up before the other checks,
/// so all users share it; after the quota is used up 429 with `Retry-After`. Skipped without a request (job).
#[tokio::test]
async fn api_rate_limit() {
    let mut ctx = db_ctx!();
    let name = format!("m6s02-rl-{}", std::process::id());
    plant_row(
        &mut ctx,
        Script {
            name: &name,
            script_type: "API",
            api_method: Some("m6s02_rl"),
            limit: Some(2),
            ..Script::default()
        },
    )
    .await;
    let keys = format!("rl:server_script:{name}:*");
    ctx.site.cache.delete_pattern(&keys).await.unwrap();

    let admin = api_gate(&mut ctx, "m6s02_rl").await;
    let admin_ok = matches!(&admin, Err(e) if e.exc == ExcType::ServerScriptNotEnabled);
    guest(&mut ctx);
    ctx.message_log.clear();
    let second = api_gate(&mut ctx, "m6s02_rl").await;
    let third = api_gate(&mut ctx, "m6s02_rl").await;
    let retry = ctx.response_headers.get("retry-after").cloned();
    let log = std::mem::take(&mut ctx.message_log);
    let ttl = ctx
        .site
        .cache
        .raw_ttl(&format!("rl:server_script:{name}:127.0.0.1:600"))
        .await
        .unwrap();
    ctx.request_ip = None;
    let no_ip = api_gate(&mut ctx, "m6s02_rl").await;
    ctx.site.cache.delete_pattern(&keys).await.unwrap();

    assert!(admin_ok, "{admin:?}");
    assert_eq!(second.unwrap_err().exc, ExcType::PermissionError);
    let err = third.unwrap_err();
    assert_eq!(err.exc, ExcType::RateLimitExceededError);
    assert_eq!(err.http_status_code(), 429);
    assert_eq!(
        err.message,
        "You hit the rate limit because of too many requests. Please try after sometime."
    );
    assert_eq!(log.len(), 1, "{log:?}");
    assert!((590..=600).contains(&ttl), "TTL {ttl}");
    let retry: i64 = retry.unwrap().to_str().unwrap().parse().unwrap();
    assert!((590..=600).contains(&retry), "Retry-After {retry}");
    let err = no_ip.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(
        err.message,
        "Either key, IP flag, or User flag is required."
    );
}

/// `Document.run_method`: the script is answered at its event. "Before Save" (`validate`) comes before the mandatory
/// check; "After Save" (`on_update`) after it, so an invalid document is still `MandatoryError` 417. A script for
/// another event does not block.
#[tokio::test]
async fn document_events_at_their_points() {
    let mut ctx = db_ctx!();
    event(&mut ctx, "m6s02-del", "KT Simple", "Before Delete").await;
    let st = insert(
        &mut ctx,
        json!({"doctype": "KT Simple", "title": "m6s02-a"}),
    )
    .await
    .unwrap();
    let name = st.doc.get("name").cloned().unwrap();
    let res = delete_doc(&mut ctx, "KT Simple", &name, &DeleteOpts::default()).await;
    assert_disabled(&mut ctx, res);
    assert_eq!(title_count(&mut ctx, "KT Simple", "m6s02-a").await, 1);

    event(&mut ctx, "m6s02-save", "KT Simple", "Before Save").await;
    let res = insert(
        &mut ctx,
        json!({"doctype": "KT Simple", "title": "m6s02-b"}),
    )
    .await
    .map(|_| ());
    assert_disabled(&mut ctx, res);
    assert_eq!(title_count(&mut ctx, "KT Simple", "m6s02-b").await, 0);
    let res = insert(&mut ctx, json!({"doctype": "KT Simple"}))
        .await
        .map(|_| ());
    assert_disabled(&mut ctx, res);

    event(&mut ctx, "m6s02-after", "KT Validate", "After Save").await;
    let err = insert(&mut ctx, json!({"doctype": "KT Validate"}))
        .await
        .map(|_| ())
        .unwrap_err();
    assert_eq!(err.exc, ExcType::MandatoryError, "{err:?}");
    assert_eq!(err.http_status_code(), 417);
}

/// `run_server_script_for_doc_event` returns for events outside `EVENT_MAP`, `flags.in_install`, and
/// `flags.in_migrate`.
#[tokio::test]
async fn document_events_excluded() {
    let mut ctx = db_ctx!();
    event(&mut ctx, "m6s02-save", "KT Simple", "Before Save").await;
    for ev in [
        "on_change",
        "before_change",
        "before_save",
        "onload",
        "on_update",
    ] {
        doc_event_gate(&mut ctx, "KT Simple", ev).await.unwrap();
    }
    doc_event_gate(&mut ctx, "KT Parent", "validate")
        .await
        .unwrap();
    ctx.flags.in_migrate = true;
    doc_event_gate(&mut ctx, "KT Simple", "validate")
        .await
        .unwrap();
    ctx.flags.in_migrate = false;
    ctx.flags.in_install = Some("karat_fixtures".into());
    doc_event_gate(&mut ctx, "KT Simple", "validate")
        .await
        .unwrap();
    ctx.flags.in_install = None;
    let res = doc_event_gate(&mut ctx, "KT Simple", "validate").await;
    assert_disabled(&mut ctx, res);
}

/// [`guard::precheck_save`] only checks the events that the path is certain to run.
#[tokio::test]
async fn precheck_only_certain_events() {
    let mut ctx = db_ctx!();
    let version = karat_meta::get_meta(&mut ctx, "Version").await.unwrap();
    let share = karat_meta::get_meta(&mut ctx, "DocShare").await.unwrap();
    event(&mut ctx, "m6s02-ver", "Version", "After Insert").await;
    event(&mut ctx, "m6s02-shr", "DocShare", "After Insert").await;
    let res = guard::precheck_save(&mut ctx, &version, Use::InternalInsert).await;
    assert_disabled(&mut ctx, res);
    // `Save` can be an update: "After Insert" is only answered at its event.
    guard::precheck_save(&mut ctx, &share, Use::Save)
        .await
        .unwrap();
    event(&mut ctx, "m6s02-shr2", "DocShare", "After Save").await;
    let res = guard::precheck_save(&mut ctx, &share, Use::Save).await;
    assert_disabled(&mut ctx, res);
}

/// `get_permission_query_conditions` -> `ServerScript.get_permission_query_conditions`, also for Administrator.
#[tokio::test]
async fn permission_query() {
    let mut ctx = db_ctx!();
    plant_row(
        &mut ctx,
        Script {
            name: "m6s02-pq",
            script_type: "Permission Query",
            doctype: Some("KT Parent"),
            ..Script::default()
        },
    )
    .await;
    let res = karat_perm::hooks::permission_query_conditions(
        &mut ctx,
        "KT Parent",
        "tabKT Parent",
        false,
        "Administrator",
    )
    .await;
    assert_disabled(&mut ctx, res.map(|_| ()));
    server_script::permission_query_gate(&mut ctx, "KT Simple")
        .await
        .unwrap();
}

/// `ScheduledJobType.execute`: a missing script is skipped, another type `DoesNotExistError`, `disabled` is not
/// checked.
#[tokio::test]
async fn scheduler_event() {
    // Its own names: another test writes the same names in the opposite order and the two lock each other (1213).
    let mut ctx = db_ctx!();
    let row = |name, script_type, disabled| Script {
        name,
        script_type,
        disabled,
        ..Script::default()
    };
    plant_row(&mut ctx, row("m6s02-jadwal-sched", "Scheduler Event", 1)).await;
    plant_row(&mut ctx, row("m6s02-jadwal-api", "API", 0)).await;
    scheduled_gate(&mut ctx, "m6s02-tidak-ada").await.unwrap();
    let res = scheduled_gate(&mut ctx, "m6s02-jadwal-api").await;
    assert_plain(&ctx, res, ExcType::DoesNotExistError);
    let res = scheduled_gate(&mut ctx, "m6s02-jadwal-sched").await;
    assert_disabled(&mut ctx, res);
}

/// `add_authentication_log` does not go through `run_method`, but a script on Activity Log is still answered: in OE
/// every login fails with 403 while that script is active.
#[tokio::test]
async fn activity_log_login() {
    let mut ctx = db_ctx!();
    let log = || karat_http::AuthLog {
        subject: "Administrator logged in",
        user: "Administrator",
        operation: "Login",
        status: "Success",
    };
    karat_doc::activity_log::add_authentication_log(&mut ctx, log())
        .await
        .unwrap();
    for ev in [
        "Before Insert",
        "Before Validate",
        "Before Save",
        "After Insert",
        "After Save",
    ] {
        let mut ctx = db_ctx!();
        event(&mut ctx, "m6s02-al", "Activity Log", ev).await;
        let res = karat_doc::activity_log::add_authentication_log(&mut ctx, log()).await;
        assert_disabled(&mut ctx, res);
        let res = karat_doc::activity_log::precheck_authentication_log(&mut ctx).await;
        assert_disabled(&mut ctx, res);
    }
}

/// `server_script.enabled` (false, None without read permission) and `get_autocompletion_items` (S-MISC-06).
#[tokio::test]
async fn method_server_script() {
    let mut ctx = db_ctx!();
    let mut reg = Registry::new();
    server_script::register_http(&mut reg);
    let path = |m: &str| format!("frappe.core.doctype.server_script.server_script.{m}");
    let call = async |ctx: &mut Ctx, m: &str| {
        let spec = reg.get(&path(m)).unwrap().clone();
        let args = spec.bind(&Map::new()).unwrap();
        (spec.handler)(ctx, args).await.unwrap()
    };
    assert_eq!(call(&mut ctx, "enabled").await, Some(json!(false)));
    assert_eq!(
        call(&mut ctx, "get_autocompletion_items").await,
        Some(json!([]))
    );
    assert!(ctx.response_headers.get("cache-control").is_none());
    ctx.request = RequestHead::for_test(
        "GET",
        &format!("/api/method/{}", path("get_autocompletion_items")),
        &[],
    );
    call(&mut ctx, "get_autocompletion_items").await;
    assert_eq!(
        ctx.response_headers.get("cache-control").unwrap(),
        "private,max-age=600,stale-while-revalidate=21600"
    );
    ctx.set_user("user_limited@example.com", Some("System User".into()));
    assert_eq!(call(&mut ctx, "enabled").await, None);
    // Measured in OE on 22 Dec 2026: `{}` without `_server_messages` (`has_permission` without `throw` =
    // `print_logs=False`).
    assert!(ctx.message_log.is_empty(), "{:?}", ctx.message_log);
}
