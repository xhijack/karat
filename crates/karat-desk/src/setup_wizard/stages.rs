//! The setup stages (`setup_wizard.py:process_setup_stages`): language and region, the first user, then the closing
//! stage. There are no app stages (K-M6-42), so upstream's `setup_wizard_completed_apps` and `set_missing_values`
//! never have an effect: frappe is not complete while these stages run.

use super::{SET_TIMEZONE, args, fixtures, none_not_iterable};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::jobs::EnqueueRequest;
use karat_core::pystr::{cint, truthy};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::dbutil;
use karat_doc::user::{self, STANDARD_USERS, UserSaveFlags};
use karat_doc::{DocState, pyval};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

const SYSTEM_SETTINGS: &str = "System Settings";

/// Roles that are not given to the first user (`_get_default_roles`, including `permissions.py:AUTOMATIC_ROLES`).
const SKIP_ROLES: [&str; 8] = [
    "Administrator",
    "Customer",
    "Supplier",
    "Partner",
    "Employee",
    "Guest",
    "All",
    "Desk User",
];

/// One stage: the status that is broadcast and the message on failure.
struct Stage {
    status: &'static str,
    fail_msg: &'static str,
}

const STAGES: [Stage; 2] = [
    Stage {
        status: "Saving your language and region",
        fail_msg: "We couldn't save your language and region",
    },
    Stage {
        status: "Almost done",
        fail_msg: "We couldn't finish setting things up",
    },
];

/// `number_format` per country from `frappe/geo/country_info.json` (the same copy as [`crate::misc`]).
static NUMBER_FORMATS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let all: Map<String, Json> =
        serde_json::from_str(include_str!("../../data/country_info.json")).unwrap_or_default();
    all.into_iter()
        .filter_map(|(country, info)| {
            let format = info.get("number_format")?.as_str()?.to_owned();
            Some((country, format))
        })
        .collect()
});

/// `process_setup_stages`, then the success part. On failure in any stage: the transaction is rolled back, the
/// arguments (masked) are written to `logs/setup-wizard.log`, an Error Log is created, and
/// `setup_wizard_failure_message` goes into the response.
pub async fn process(ctx: &mut Ctx, input: &Map<String, Json>) -> FrappeResult<()> {
    ctx.flags.in_setup_wizard = true;
    let res = run(ctx, input).await;
    ctx.flags.in_setup_wizard = false;
    res
}

async fn run(ctx: &mut Ctx, input: &Map<String, Json>) -> FrappeResult<()> {
    for (idx, stage) in STAGES.iter().enumerate() {
        progress(ctx, idx, stage.status).await;
        let res = match idx {
            0 => update_global_settings(ctx, input).await,
            _ => disable_future_access(ctx).await,
        };
        let res = match res {
            Ok(()) => mark_frappe_complete(ctx).await,
            Err(e) => Err(e),
        };
        if let Err(e) = res {
            return Err(failed(ctx, input, stage.fail_msg, e).await?);
        }
    }
    fixtures::install(ctx).await?;
    // `login_as_first_user`.
    if !ctx.site.config.truthy("developer_mode")
        && let Some(email) = args::text(input, "email")
    {
        karat_auth::login::login_as(ctx, email, None, None).await?;
    }
    let telemetry = i64::from(input.get("enable_telemetry").is_some_and(|v| cint(v) != 0));
    set_single(ctx, &[("enable_telemetry", Value::Int(telemetry))]).await?;
    commit(ctx).await
}

/// Commits before the `setup_wizard` lock is released, so the next lock holder reads the result right away; the
/// condition is the same as at the end of a request (`app.py:sync_database`).
/// The site cache is dropped once more so that no value refilled from old data stays behind.
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    if !karat_http::pipeline::UNSAFE_HTTP_METHODS.contains(&ctx.request.method.as_str()) {
        return Ok(());
    }
    ctx.db.commit_and_chain().await?;
    karat_meta::cache::clear_site_cache(ctx).await?;
    Ok(())
}

/// The `except` branch of `_process_setup_stages`; returns the error that is raised again. D-4 is raised as it is
/// after the rollback. An error from `log_error` itself replaces the original error, as upstream (e.g. an unknown
/// time zone: the site clock fails too).
async fn failed(
    ctx: &mut Ctx,
    input: &Map<String, Json>,
    fail_msg: &str,
    err: FrappeError,
) -> FrappeResult<FrappeError> {
    ctx.db.rollback_and_chain().await?;
    if err.exc == ExcType::NotImplementedError {
        return Ok(err);
    }
    log_setup_wizard_exception(ctx, input, &err);
    karat_doc::error_log::log_error(ctx, &format!("Setup failed: {fail_msg}"), &err).await?;
    ctx.set_response("setup_wizard_failure_message", Json::from(fail_msg));
    // The `email_setup_wizard_exception` hook (config `setup_wizard_exception_email`) is not run (DEV-98). Upstream
    // with an email account: its queue entry is rolled back with the request, so nothing is sent. Without an email
    // account: `OutgoingEmailError` replaces the original error and skips the three records above.
    Ok(err)
}

/// frappe's `setup_wizard_exception` hook, `log_setup_wizard_exception`: `<bench>/logs/setup-wizard.log` is
/// overwritten with the error and the wizard arguments. Secret values are masked; a file that cannot be
/// written is only logged.
fn log_setup_wizard_exception(ctx: &Ctx, input: &Map<String, Json>, err: &FrappeError) {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return;
    };
    let path = paths.sites.join("../logs/setup-wizard.log");
    let text = format!(
        "{err}\n{}",
        karat_doc::redact::redacted(&Json::Object(input.clone()))
    );
    let res = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(e) = res {
        tracing::warn!(path = %path.display(), error = %e, "cannot write setup-wizard.log");
    }
}

/// `frappe.publish_realtime("setup_task", {"progress": [idx, total], "stage_status": ...}, user=session.user)`.
async fn progress(ctx: &mut Ctx, idx: usize, status: &str) {
    let data = json!({ "progress": [idx, STAGES.len()], "stage_status": status });
    let msg = RealtimeMsg::new("setup_task", data).user(ctx.user.clone());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
}

/// `enable_setup_wizard_complete("frappe")`.
async fn mark_frappe_complete(ctx: &mut Ctx) -> FrappeResult<()> {
    set_value(
        ctx,
        "Installed Application",
        &json!({ "app_name": "frappe" }),
        ("is_setup_complete", Value::Int(1)),
    )
    .await
}

/// `get_language_code(lang)`.
pub async fn language_code(ctx: &mut Ctx, language: &Json) -> FrappeResult<Option<String>> {
    column(
        ctx,
        "SELECT `name` FROM `tabLanguage` WHERE `language_name` = ? ORDER BY `creation` DESC LIMIT 1",
        &pyval::from_json(language),
    )
    .await
    .map(|v| v.map(|v| pyval::cstr(&v)))
}

/// `update_global_settings(args)`. `set_default_language` is skipped for English; System Settings sets it by
/// itself. An unknown language removes the `lang` default, like `set_default_language(None)`.
async fn update_global_settings(ctx: &mut Ctx, input: &Map<String, Json>) -> FrappeResult<()> {
    if let Some(language) = input.get("language").filter(|v| truthy(v)).cloned()
        && language.as_str() != Some("English")
    {
        let code = language_code(ctx, &language).await?;
        set_default_language(ctx, code.as_deref()).await?;
    }
    karat_meta::cache::clear_site_cache(ctx).await?;
    update_system_settings(ctx, input).await?;
    refresh_system_settings(ctx).await?;
    create_or_update_user(ctx, input).await?;
    let mut job = EnqueueRequest::new(SET_TIMEZONE);
    job.enqueue_after_commit = true;
    job.kwargs.insert(
        "timezone".into(),
        input.get("timezone").cloned().unwrap_or(Json::Null),
    );
    ctx.enqueue(job).await?;
    Ok(())
}

/// `translate.py:set_default_language(lang)`.
pub async fn set_default_language(ctx: &mut Ctx, code: Option<&str>) -> FrappeResult<()> {
    let current = karat_doc::defaults::get_default(ctx, "lang").await?;
    let current = current.as_ref().and_then(Json::as_str);
    if current != code {
        let value = code.map_or(Value::Null, Value::from);
        karat_doc::system_settings::set_default(ctx, "lang", &value).await?;
    }
    ctx.lang = code.unwrap_or_default().to_owned();
    Ok(())
}

/// `frappe.get_doc("System Settings")`.
pub async fn system_settings(ctx: &mut Ctx) -> FrappeResult<DocState> {
    get_single(ctx, SYSTEM_SETTINGS).await
}

/// `frappe.get_single(doctype)`.
pub async fn get_single(ctx: &mut Ctx, doctype: &str) -> FrappeResult<DocState> {
    match karat_doc::load::get_doc(ctx, doctype, doctype, false).await? {
        Some(l) => Ok(DocState::from_loaded(l.doc, l.metas)),
        None => Err(karat_doc::load::not_found(ctx, doctype, doctype)),
    }
}

/// The rest of the request reads the System Settings and DefaultValues just written (site clock, `language` default
/// of the new user), like upstream's local cache, which is dropped every time the document is saved.
pub async fn refresh_system_settings(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_perm::cache::bypass(ctx);
    let site = ctx.site.clone();
    ctx.system_settings = karat_db::singles::get(&site, &mut ctx.db, SYSTEM_SETTINGS).await?;
    Ok(())
}

/// `update_system_settings(args)`.
async fn update_system_settings(ctx: &mut Ctx, input: &Map<String, Json>) -> FrappeResult<()> {
    let defaults = [
        ("float_precision", Value::Int(3)),
        ("rounding_method", Value::from("Banker's Rounding")),
        ("enable_scheduler", Value::Int(1)),
        ("backup_limit", Value::Int(3)),
    ];
    let language = match input.get("language") {
        Some(l) => language_code(ctx, l).await?,
        None => None,
    };
    let Some(country) = input.get("country").filter(|v| truthy(v)).cloned() else {
        // A site without a region still gets defaults, written directly: saving the document requires a time zone and
        // formats.
        set_single(ctx, &defaults).await?;
        return fill_required_system_settings(ctx, language.as_deref()).await;
    };
    // Fraction 0 is a currency format, not a number format.
    let number_format = match country.as_str().and_then(|c| NUMBER_FORMATS.get(c)) {
        Some(f) if f == "#.###" => "#.###,##",
        Some(f) if f != "#,###" => f.as_str(),
        _ => "#,###.##",
    };
    let country = pyval::from_json(&country);
    let given = |key: &str| input.get(key).map_or(Value::Null, pyval::from_json);
    let values = [
        ("country", country.clone()),
        ("language", Value::from(language.as_deref().unwrap_or("en"))),
        ("time_zone", given("timezone")),
        ("currency", given("currency")),
        ("number_format", Value::from(number_format)),
    ];
    let mut st = system_settings(ctx).await?;
    for (key, value) in defaults.into_iter().chain(values) {
        st.doc.set(key, value);
    }
    for field in ["date_format", "time_format"] {
        let query = format!("SELECT `{field}` FROM `tabCountry` WHERE `name` = ?");
        let value = column(ctx, &query, &country).await?;
        st.doc.set(field, value.unwrap_or(Value::Null));
    }
    karat_doc::lifecycle::save(ctx, &mut st).await?;
    if args::is_set(input, "allow_recording_first_session") {
        refresh_system_settings(ctx).await?;
        let now = karat_doc::defaults::now_str(ctx)?;
        karat_doc::system_settings::set_default(
            ctx,
            "session_recording_start",
            &Value::from(now.as_str()),
        )
        .await?;
    }
    Ok(())
}

/// `fill_required_system_settings(language)`: mandatory fields that are still empty get the value that the site is
/// using.
async fn fill_required_system_settings(ctx: &mut Ctx, language: Option<&str>) -> FrappeResult<()> {
    refresh_system_settings(ctx).await?;
    let settings = ctx.system_settings.clone();
    let runs_on = [
        ("language", language.unwrap_or("en")),
        ("time_zone", settings.time_zone()),
        ("date_format", "yyyy-mm-dd"),
        ("time_format", "HH:mm:ss"),
        ("number_format", "#,###.##"),
    ];
    let missing: Vec<(&str, Value)> = runs_on
        .into_iter()
        .filter(|(field, _)| settings.get_str(field).is_none_or(str::is_empty))
        .map(|(field, value)| (field, Value::from(value)))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    set_single(ctx, &missing).await
}

/// `create_or_update_user(args)`: only the user with that `email` is touched. An existing user gets a new name
/// through SQL; a new user is created through a permission-checked `insert` with all roles except [`SKIP_ROLES`].
pub async fn create_or_update_user(ctx: &mut Ctx, input: &Map<String, Json>) -> FrappeResult<()> {
    let Some(email) = input.get("email").filter(|v| truthy(v)) else {
        return Ok(());
    };
    let email = pyval::cstr(&pyval::from_json(email));
    let given = match input.get("full_name") {
        None => None,
        Some(Json::Null) => return Err(none_not_iterable()),
        Some(v) => Some(pyval::cstr(&pyval::from_json(v))),
    };
    let full_name = given.as_deref().unwrap_or_default();
    let (first_name, last_name) = full_name.split_once(' ').unwrap_or((full_name, ""));
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `first_name`, `last_name` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(email.as_str())],
    )
    .await?;
    if let Some(row) = rows.first() {
        let same = |field: &str, value: &str| row.get(field).and_then(Value::as_str) == Some(value);
        if !(same("first_name", first_name) && same("last_name", last_name)) {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabUser` SET `first_name` = ?, `last_name` = ?, `full_name` = ? WHERE `name` = ?",
                &[
                    Value::from(first_name),
                    Value::from(last_name),
                    // `args.get("full_name")` without a default: one that is not sent becomes NULL.
                    given.as_deref().map_or(Value::Null, Value::from),
                    Value::from(email.as_str()),
                ],
            )
            .await?;
            karat_auth::session::clear_user_cache(ctx, &email).await?;
        }
    } else {
        let mut st = DocState::new_doc(ctx, user::DOCTYPE).await?;
        st.doc.set("email", Value::from(email.as_str()));
        st.doc.set("first_name", Value::from(first_name));
        st.doc.set("last_name", Value::from(last_name));
        let roles = default_roles(ctx).await?;
        user::validate::append_roles(&mut st, &roles)?;
        user::validate::append_roles(&mut st, &["System Manager".to_owned()])?;
        let flags = UserSaveFlags {
            no_welcome_mail: true,
            ..UserSaveFlags::default()
        };
        user::with_save_flags(ctx, &mut st, flags).await?;
    }
    if let Some(pwd) = input.get("password").filter(|v| truthy(v)) {
        let pwd = pyval::cstr(&pyval::from_json(pwd));
        karat_auth::password::update_password(ctx, &email, &pwd, false).await?;
    }
    Ok(())
}

/// `_get_default_roles()`, in name order (upstream: a `set`, no order).
async fn default_roles(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(&mut ctx.db, "SELECT `name` FROM `tabRole`", &[]).await?;
    let names: BTreeSet<String> = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .filter(|n| !SKIP_ROLES.contains(n))
        .map(str::to_owned)
        .collect();
    Ok(names.into_iter().collect())
}

/// `run_post_setup_complete` -> `disable_future_access`, then `frappe.clear_cache()`.
async fn disable_future_access(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_doc::system_settings::set_default(ctx, "desktop:home_page", &Value::from("workspace"))
        .await?;
    karat_meta::cache::clear_doctype_cache(ctx, SYSTEM_SETTINGS).await?;
    set_single(ctx, &[("enable_onboarding", Value::Int(1))]).await?;
    let complete = karat_auth::hooks::is_setup_complete(ctx).await?;
    set_single(ctx, &[("setup_complete", Value::Int(i64::from(complete)))]).await?;
    karat_meta::cache::clear_site_cache(ctx).await?;
    Ok(())
}

/// Job `set_timezone(timezone=None)`.
pub async fn set_timezone(ctx: &mut Ctx, timezone: Option<&Json>) -> FrappeResult<()> {
    let Some(timezone) = timezone.filter(|v| truthy(v)) else {
        return Ok(());
    };
    set_value(
        ctx,
        user::DOCTYPE,
        &json!({ "name": ["in", STANDARD_USERS] }),
        ("time_zone", pyval::from_json(timezone)),
    )
    .await?;
    for name in STANDARD_USERS {
        karat_auth::session::clear_user_cache(ctx, name).await?;
    }
    Ok(())
}

/// The first column of the first row of a `query` with one parameter.
async fn column(ctx: &mut Ctx, query: &str, param: &Value) -> FrappeResult<Option<Value>> {
    let rows = karat_db::sql(&mut ctx.db, query, std::slice::from_ref(param)).await?;
    Ok(rows.first().and_then(|r| r.values().next()).cloned())
}

/// `frappe.db.set_value(doctype, filters, field, value)`.
async fn set_value(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    (field, value): (&str, Value),
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let mut log = Vec::new();
    let res = dbutil::set_value(
        &mut karat_meta::query_env::CtxEnv::new(ctx),
        &site,
        doctype,
        Some(filters),
        &[(field.to_owned(), value)],
        &dbutil::SetOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    Ok(res?)
}

/// `frappe.db.set_single_value("System Settings", values)`; the Single cache of other processes is dropped after
/// commit.
async fn set_single(ctx: &mut Ctx, values: &[(&str, Value)]) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let values: Vec<(String, Value)> = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    let mut log = Vec::new();
    let res = dbutil::set_single_value(
        &mut karat_meta::query_env::CtxEnv::new(ctx),
        &site,
        SYSTEM_SETTINGS,
        &values,
        &dbutil::SetOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    res?;
    let inv = Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, SYSTEM_SETTINGS));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_number_formats() {
        assert_eq!(
            NUMBER_FORMATS.get("India").map(String::as_str),
            Some("#,##,###.##")
        );
        assert!(NUMBER_FORMATS.values().any(|f| f == "#.###"));
        assert!(NUMBER_FORMATS.values().any(|f| f == "#,###"));
    }
}
