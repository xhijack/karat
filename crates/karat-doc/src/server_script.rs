//! Fail-closed Server Script gate (M6 S2; U11 option A', M6-D18, DEV-4, DEV-62, S-DOC-08, S-MISC-06).
//!
//! Karat does not run Server Scripts. Every point that upstream ends in `frappe/utils/safe_exec.py:
//! safe_exec` answers like Frappe with `server_script_enabled` off (the `bench` default):
//! `ServerScriptNotEnabled` 403 ([`karat_core::server_script::not_enabled`]). All checks that run before
//! `safe_exec` still run in upstream order, so the client sees the same errors:
//!
//! - [`api_gate`]: `handler.py:execute_cmd` 73-75 and `api/v2.py:handle_rpc_call` 42-44 ->
//!   `handler.py:run_server_script` -> `server_script.py:ServerScript.execute_method` (the script's rate limit)
//!   -> `execute_api_server_script` (script type, Guest permission);
//! - [`doc_event_gate`]: `model/document.py:Document.run_method` 1581 ->
//!   `server_script_utils.py:run_server_script_for_doc_event`;
//! - [`permission_query_gate`]: `db_query.py`/`database/query.py:get_permission_query_conditions` (karat-perm);
//! - [`scheduled_gate`]: `scheduled_job_type.py:ScheduledJobType.execute` -> `ServerScript.execute_scheduled_method`.
//!
//! Active scripts are looked up in one map with an L1 ([`karat_perm::hooks::server_script_map`]). `safe_eval`
//! expressions (Workflow transition conditions, later Notification/Assignment Rule/Webhook) and Python Code fields are
//! not Server Scripts: upstream evaluates them without looking at `server_script_enabled`, so both stay D-4 501 with
//! their own IDs (S-DOC-24, S-DOC-14) and never go through this gate (gaps V11).

use karat_core::server_script::{is_enabled, not_enabled};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_http::rate_limit::RATE_LIMIT_MESSAGE;
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_perm::HasPerm;
use karat_perm::hooks::server_script_map;
use serde_json::{Value as Json, json};

pub use karat_perm::hooks::permission_query_gate;

/// DocType name.
pub const DOCTYPE: &str = "Server Script";

/// `EVENT_MAP` (`server_script_utils.py` 6-31): document method name -> `doctype_event` of the Server Script.
pub const EVENT_MAP: [(&str, &str); 24] = [
    ("before_insert", "Before Insert"),
    ("after_insert", "After Insert"),
    ("before_validate", "Before Validate"),
    ("validate", "Before Save"),
    ("on_update", "After Save"),
    ("before_rename", "Before Rename"),
    ("after_rename", "After Rename"),
    ("before_submit", "Before Submit"),
    ("on_submit", "After Submit"),
    ("before_cancel", "Before Cancel"),
    ("on_cancel", "After Cancel"),
    ("before_discard", "Before Discard"),
    ("on_discard", "After Discard"),
    ("on_trash", "Before Delete"),
    ("after_delete", "After Delete"),
    (
        "before_update_after_submit",
        "Before Save (Submitted Document)",
    ),
    ("on_update_after_submit", "After Save (Submitted Document)"),
    ("before_print", "Before Print"),
    ("on_payment_paid", "On Payment Paid"),
    ("on_payment_failed", "On Payment Failed"),
    ("on_payment_authorized", "On Payment Authorization"),
    ("on_payment_charge_processed", "On Payment Charge Processed"),
    (
        "on_payment_mandated_charge_processed",
        "On Payment Mandate Charge Processed",
    ),
    (
        "on_payment_mandate_acquisition_processed",
        "On Payment Mandate Acquisition Processed",
    ),
];

/// `EVENT_MAP.get(method)`.
pub fn event_label(method: &str) -> Option<&'static str> {
    EVENT_MAP
        .iter()
        .find(|(m, _)| *m == method)
        .map(|(_, label)| *label)
}

/// `run_server_script_for_doc_event(doc, method)`: 403 when there is an active DocType Event script for `doctype` and
/// this event. A method outside [`EVENT_MAP`] (`before_change`, `on_change`, `onload`, `autoname`, ...),
/// `flags.in_install`, and `flags.in_migrate` run nothing, also upstream.
pub async fn doc_event_gate(ctx: &mut Ctx, doctype: &str, method: &str) -> FrappeResult<()> {
    let Some(event) = event_label(method) else {
        return Ok(());
    };
    if ctx.flags.in_install.is_some() || ctx.flags.in_migrate {
        return Ok(());
    }
    if server_script_map(ctx)
        .await?
        .doc_event(doctype, event)
        .is_empty()
    {
        return Ok(());
    }
    Err(not_enabled(ctx))
}

/// The `tabServer Script` columns read by [`api_gate`] and [`scheduled_gate`].
struct Script {
    name: String,
    script_type: String,
    allow_guest: bool,
    enable_rate_limit: bool,
    rate_limit_count: i64,
    rate_limit_seconds: i64,
}

async fn load_script(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Script>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `script_type`, `allow_guest`, `enable_rate_limit`, `rate_limit_count`, `rate_limit_seconds` \
         FROM `tabServer Script` WHERE `name` = ? LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let text = |f: &str| row.get(f).map(crate::pyval::cstr).unwrap_or_default();
    let int = |f: &str| row.get(f).map_or(0, crate::num::cint);
    Ok(Some(Script {
        name: text("name"),
        script_type: text("script_type"),
        allow_guest: int("allow_guest") != 0,
        enable_rate_limit: int("enable_rate_limit") != 0,
        rate_limit_count: int("rate_limit_count"),
        rate_limit_seconds: int("rate_limit_seconds"),
    }))
}

/// API Server Script gate for `cmd` (after `override_whitelisted_methods`, before `get_attr`). `Ok(())` = there is no
/// script for `cmd`; otherwise always an error, in the order of `ServerScript.execute_method`: the script's rate limit
/// (429), a type that is not API (404), Guest without `allow_guest` (403 `PermissionError` without a message), then 403
/// `ServerScriptNotEnabled`. Scheduler Event or Workflow Task scripts whose `api_method` is set are answered here too
/// (404), because upstream's `_api` contains all of them ([`karat_perm::hooks::ServerScriptMap`]).
pub async fn api_gate(ctx: &mut Ctx, cmd: &str) -> FrappeResult<()> {
    let map = server_script_map(ctx).await?;
    let Some(name) = map.api(cmd) else {
        return Ok(());
    };
    // `frappe.get_cached_doc("Server Script", script_name)`.
    let Some(script) = load_script(ctx, name).await? else {
        return Err(crate::load::not_found(ctx, DOCTYPE, name));
    };
    if script.enable_rate_limit {
        rate_limit(ctx, &script).await?;
    }
    // `execute_api_server_script`: `raise frappe.DoesNotExistError` / `raise frappe.PermissionError` without a message.
    if script.script_type != "API" {
        return Err(FrappeError::new(ExcType::DoesNotExistError, ""));
    }
    if ctx.is_guest() && !script.allow_guest {
        return Err(FrappeError::new(ExcType::PermissionError, ""));
    }
    Err(not_enabled(ctx))
}

/// `rate_limit(limit=self.rate_limit_count or 5, seconds=self.rate_limit_seconds or 86400,
/// endpoint=f"server_script:{self.name}")` (`rate_limiter.py:rate_limit`, `ip_based=True`). The counter and message are
/// the same as [`karat_http::rate_limit::check`]; the endpoint is named after the script, so it cannot go through the
/// static `RateLimit`.
async fn rate_limit(ctx: &mut Ctx, script: &Script) -> FrappeResult<()> {
    // `if not frappe.request`: jobs and the CLI are skipped.
    if ctx.request.is_none() {
        return Ok(());
    }
    let or = |v: i64, default: i64| if v == 0 { default } else { v };
    let limit = or(script.rate_limit_count, 5);
    let seconds = or(script.rate_limit_seconds, 24 * 60 * 60);
    let Some(ip) = ctx.request_ip.clone().filter(|ip| !ip.is_empty()) else {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Either key, IP flag, or User flag is required.",
        ));
    };
    let Ok(expiry) = u64::try_from(seconds) else {
        // Redis rejects `SET ... EX <negative>` (`redis.exceptions.ResponseError`, 500).
        return Err(FrappeError::internal(
            "invalid expire time in 'set' command",
        ));
    };
    let key = format!("rl:server_script:{}:{ip}:{seconds}", script.name);
    let cache = ctx.site.cache.clone();
    cache.raw_set_nx_ex(&key, "0", expiry).await?;
    if cache.raw_incrby(&key, 1).await? <= limit {
        return Ok(());
    }
    let retry_after = cache.raw_ttl(&key).await?.max(1);
    ctx.response_headers
        .insert("retry-after", retry_after.into());
    Err(ctx.throw(ExcType::RateLimitExceededError, RATE_LIMIT_MESSAGE))
}

/// `frappe.db.get_value("Server Script", self.server_script)`, then `execute_scheduled_method()`: without a row
/// upstream runs nothing (job `Complete`); a type that is not Scheduler Event is `DoesNotExistError`; otherwise 403.
/// Upstream does not check `disabled`.
pub async fn scheduled_gate(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let Some(script) = load_script(ctx, name).await? else {
        return Ok(());
    };
    if script.script_type != "Scheduler Event" {
        return Err(FrappeError::new(ExcType::DoesNotExistError, ""));
    }
    Err(not_enabled(ctx))
}

/// Method path, which is also the condition of `@http_cache` (the request `path` contains it).
const AUTOCOMPLETION_ITEMS: &str =
    "frappe.core.doctype.server_script.server_script.get_autocompletion_items";

/// `@http_cache(max_age=10 * 60, stale_while_revalidate=6 * 60 * 60)`.
const AUTOCOMPLETION_CACHE_CONTROL: &str = "private,max-age=600,stale-while-revalidate=21600";

/// `enabled()`: `is_safe_exec_enabled()` for those who may read Server Script, otherwise None.
fn enabled<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        // `frappe/__init__.py:has_permission` without `throw`: `print_logs=False`, so a denial writes no message.
        if karat_perm::has_permission(ctx, HasPerm::new(DOCTYPE, "read").quiet()).await? {
            return Ok(Some(Json::Bool(is_enabled(ctx))));
        }
        Ok(None)
    })
}

/// `get_autocompletion_items()`: the list of names for the script editor.
fn get_autocompletion_items<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if ctx.request.method == "GET"
            && ctx.request.path.contains(AUTOCOMPLETION_ITEMS)
            && let Ok(value) = AUTOCOMPLETION_CACHE_CONTROL.parse()
        {
            ctx.response_headers.insert("cache-control", value);
        }
        // STUB S-MISC-06: the content of `get_safe_globals()` does not exist (Karat does not run Server Scripts).
        Ok(Some(json!([])))
    })
}

/// Method whitelisted `core/doctype/server_script/server_script.py`.
pub fn register_http(reg: &mut Registry) {
    reg.method(MethodSpec::new(
        "frappe.core.doctype.server_script.server_script.enabled",
        enabled,
    ));
    reg.method(MethodSpec::new(
        AUTOCOMPLETION_ITEMS,
        get_autocompletion_items,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::Event;

    /// The content of `EVENT_MAP` equals the upstream source (read when `reference/` exists).
    #[test]
    fn event_map_matches_upstream() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reference/frappe/frappe/core/doctype/server_script/server_script_utils.py"
        );
        let Ok(src) = std::fs::read_to_string(path) else {
            eprintln!("reference/frappe does not exist, skipped");
            return;
        };
        let body = src
            .split_once("EVENT_MAP = {")
            .and_then(|(_, r)| r.split_once('}'))
            .map(|(b, _)| b)
            .unwrap();
        let upstream: Vec<(String, String)> = body
            .lines()
            .filter_map(|l| {
                let (k, v) = l.trim().trim_end_matches(',').split_once(": ")?;
                Some((k.trim_matches('"').into(), v.trim_matches('"').into()))
            })
            .collect();
        let ours: Vec<(String, String)> = EVENT_MAP
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        assert_eq!(ours, upstream);
    }

    #[test]
    fn events_outside_map() {
        assert_eq!(event_label(Event::Validate.as_str()), Some("Before Save"));
        assert_eq!(event_label(Event::OnUpdate.as_str()), Some("After Save"));
        for ev in [
            Event::BeforeChange,
            Event::OnChange,
            Event::Onload,
            Event::BeforeNaming,
            Event::Autoname,
            Event::BeforeSave,
        ] {
            assert_eq!(event_label(ev.as_str()), None, "{ev:?}");
        }
    }
}
