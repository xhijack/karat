//! Setup wizard (M6 S17, FR-DESK-1, FR-CLI-2): `frappe/desk/page/setup_wizard/setup_wizard.py` and
//! `install_fixtures.py`.
//!
//! | Method / job | Contents |
//! | --- | --- |
//! | `load_languages`, `load_user_details` | language options and the name of the person who signed up ([`read`]) |
//! | `load_messages(language)` | the site's default language and the wizard translations ([`read`]) |
//! | `setup_complete(args)` | submit of the Desk wizard ([`stages`]) |
//! | `complete_app_setup(...)` (`POST`) | setup without user data |
//! | `initialize_system_settings_and_user(...)` | System Settings and the first user |
//! | job `set_timezone(timezone)` | the time zone of Administrator and Guest |
//!
//! Behaviour:
//! - secret values in the wizard arguments are masked before they are logged ([`karat_doc::redact`]);
//! - stage texts and wizard translations in languages other than English stay English (S-DESK-07);
//! - only the frappe stages run: `setup_wizard_*` hooks of apps are rejected at start (K-M6-42);
//! - the result is committed before the `setup_wizard` lock is released, so a second submit that waits sees a
//!   complete setup.

mod args;
mod fixtures;
mod read;
pub(crate) mod stages;

pub(crate) use fixtures::update_global_search_doctypes as reset_global_search_doctypes;

use karat_auth::hooks::is_setup_complete;
use karat_core::config::FileLock;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::registry::{Atom, JobSpec};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};

/// Prefix path method `setup_wizard.py`.
const PY: &str = "frappe.desk.page.setup_wizard.setup_wizard";

/// Path job [`stages::set_timezone`].
const SET_TIMEZONE: &str = "frappe.desk.page.setup_wizard.setup_wizard.set_timezone";

/// The annotation `str | dict[str, Any]`.
const STR_OR_DICT: ParamType = ParamType::Union(&[Atom::Str, Atom::DictStrAny]);

/// The parameters of `complete_app_setup`, in declaration order.
const APP_SETUP_PARAMS: [(&str, ParamType); 6] = [
    ("country", ParamType::Str),
    ("currency", ParamType::Str),
    ("timezone", ParamType::Str),
    ("language", ParamType::Str),
    ("enable_telemetry", ParamType::Bool),
    ("allow_recording_first_session", ParamType::Bool),
];

fn done() -> MethodResult {
    Ok(Some(json!({ "status": "ok" })))
}

/// The condition for writing through the wizard: `frappe.only_for("System Manager")`.
async fn only_system_manager(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await
}

/// The `setup_wizard` lock, `None` if another submit still holds it. Earlier reads (session, setup status,
/// permissions) have already opened a read view that can be older than the submit that just released the lock, so
/// the transaction is ended here: the status is read again from the latest committed data, and MariaDB does not
/// reject the writes of the stages (1020, `innodb_snapshot_isolation`). The request has not written anything at
/// this point.
async fn lock(ctx: &mut Ctx) -> FrappeResult<Option<FileLock>> {
    let lock = karat_auth::hooks::setup_wizard_lock(ctx).await?;
    if lock.is_some() {
        ctx.db.rollback_and_chain().await?;
    }
    Ok(lock)
}

/// `setup_complete(args)`. A lock still held by another submit and a setup that is already complete both answer
/// `{"status": "ok"}`, so that Desk continues. Permission is checked before the lock: a lock that is not obtained
/// writes an Error Log.
fn setup_complete<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        if is_setup_complete(ctx).await? {
            return done();
        }
        only_system_manager(ctx).await?;
        let Some(_lock) = lock(ctx).await? else {
            return done();
        };
        if is_setup_complete(ctx).await? {
            return done();
        }
        let input = args::parse(ctx, args.get("args"))?;
        stages::process(ctx, &input).await?;
        done()
    })
}

/// `complete_app_setup(...)`. `site_requires_builtin_wizard()` is always `False`: frappe has no
/// `setup_wizard_stages`/`setup_wizard_complete` hooks and app hooks are rejected at start (K-M6-42).
fn complete_app_setup<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let Some(_lock) = lock(ctx).await? else {
            if is_setup_complete(ctx).await? {
                return done();
            }
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Setup is already in progress. Please try again in a moment.",
            ));
        };
        if is_setup_complete(ctx).await? {
            return done();
        }
        let input: Map<String, Json> = APP_SETUP_PARAMS
            .iter()
            .map(|(name, _)| {
                let v = args.get(name).cloned().unwrap_or(Json::Null);
                ((*name).to_owned(), v)
            })
            .collect();
        let input = args::parse(ctx, Some(&Json::Object(input)))?;
        stages::process(ctx, &input).await?;
        done()
    })
}

/// `initialize_system_settings_and_user(system_settings_data, user_data)`.
fn initialize_system_settings_and_user<'a>(
    ctx: &'a mut Ctx,
    args: Args,
) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut settings = stages::system_settings(ctx).await?;
        let complete = settings
            .doc
            .get("setup_complete")
            .is_some_and(|v| karat_core::pystr::cint(&v.to_json()) != 0);
        if complete {
            return Ok(None);
        }
        only_system_manager(ctx).await?;
        let data = args::parse(ctx, args.get("system_settings_data"))?;
        for key in ["language", "country", "currency", "time_zone"] {
            let value = data.get(key).cloned().unwrap_or(Json::Null);
            settings.doc.set(key, karat_doc::pyval::from_json(&value));
        }
        karat_doc::lifecycle::save(ctx, &mut settings).await?;
        stages::refresh_system_settings(ctx).await?;
        let user = args::parse(ctx, args.get("user_data"))?;
        stages::create_or_update_user(ctx, &user).await?;
        Ok(None)
    })
}

fn set_timezone_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        stages::set_timezone(ctx, kwargs.get("timezone")).await?;
        Ok(None)
    })
}

/// Registers the methods and jobs of this module.
pub fn register(reg: &mut Registry) {
    let p = |name: &str| format!("{PY}.{name}");
    reg.method(MethodSpec::new(&p("load_languages"), read::load_languages));
    reg.method(MethodSpec::new(
        &p("load_user_details"),
        read::load_user_details,
    ));
    reg.method(
        MethodSpec::new(&p("load_messages"), read::load_messages)
            .params(&[Param::required("language", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("setup_complete"), setup_complete)
            .params(&[Param::required("args", STR_OR_DICT)]),
    );
    let params: Vec<Param> = APP_SETUP_PARAMS
        .iter()
        .map(|(name, ty)| Param::optional(name, *ty))
        .collect();
    reg.method(
        MethodSpec::new(&p("complete_app_setup"), complete_app_setup)
            .methods(&["POST"])
            .params(&params),
    );
    reg.method(
        MethodSpec::new(
            &p("initialize_system_settings_and_user"),
            initialize_system_settings_and_user,
        )
        .params(&[
            Param::required("system_settings_data", STR_OR_DICT),
            Param::required("user_data", STR_OR_DICT),
        ]),
    );
    reg.job(JobSpec::new(SET_TIMEZONE, set_timezone_job));
}

/// The error for a `None` value tested with `in` (`" " in None`).
fn none_not_iterable() -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        "argument of type 'NoneType' is not a container or iterable",
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn method_spec() {
        let mut reg = Registry::new();
        register(&mut reg);
        for m in [
            "load_languages",
            "load_user_details",
            "load_messages",
            "setup_complete",
            "initialize_system_settings_and_user",
        ] {
            let spec = reg.get(&format!("{PY}.{m}")).unwrap();
            assert!(!spec.allow_guest, "{m}");
            assert!(
                spec.methods.allows("GET") && spec.methods.allows("POST"),
                "{m}"
            );
        }
        let app = reg.get(&format!("{PY}.complete_app_setup")).unwrap();
        assert!(app.methods.allows("POST") && !app.methods.allows("GET"));
        assert!(!app.allow_guest);
        assert!(reg.get_job(SET_TIMEZONE).is_some());
    }
}
