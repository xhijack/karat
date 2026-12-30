//! `Ported` System Settings controller (M5 S9, the M5 part of S-DOC-12, gaps G4):
//! `frappe/core/doctype/system_settings/system_settings.py:SystemSettings`.
//!
//! - `validate`: password policy (`minimum_password_score`), the `session_expiry` format `hh:mm`, 2FA (turning it off:
//!   both bypasses 0; turning it on: `toggle_two_factor_auth` D-4 STUB S-HTTP-24, 2FA is M7),
//!   `force_user_to_reset_password` (marker for `on_update`), `validate_user_pass_login` (Social Login
//!   Key/LDAP/`login_with_email_link`), `validate_backup_limit`, `validate_file_extensions`,
//!   `validate_otp_sms_template`, `link_field_results_limit` (10 when empty, at most 50 + a message),
//!   `validate_snapshot_reports` (turning DuckDB Sync off is real; turning it on is D-4
//!   STUB S-HTTP-24), `validate_submission_queue_timeout`.
//! - `on_update`: `set_defaults` (every changed field with a value -> `frappe.db.set_default(field, value)` in
//!   `__default`, then `set_default_language(language)`), `clear_system_settings_cache`, and
//!   `update_last_reset_password_date`.
//!
//! `frappe.db.set_default` (`frappe/defaults.py:set_default`) writes a DefaultValue (`add_default`: a DefaultValue
//! document `insert(ignore_permissions=True)`, its controller is `pass`, so `Plain`), then `_clear_cache("__default")`
//! = a full `frappe.clear_cache()` ([`karat_meta::cache::clear_site_cache`]).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::lifecycle;
use crate::pyval;
use indexmap::IndexMap;
use karat_core::model::NO_VALUE_FIELDS;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "System Settings";

/// `MAX_SUBMISSION_QUEUE_TIMEOUT`.
const MAX_SUBMISSION_QUEUE_TIMEOUT: i64 = 3600;

/// Event controller (manifest `SystemSettings`: `validate`, `on_update`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];

/// Controller System Settings.
pub struct SystemSettingsController;

/// Register System Settings as `Ported` and DefaultValue as `Plain` (class `DefaultValue(Document): pass`, manifest
/// without hooks; used by `add_default`).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(SystemSettingsController));
    reg.plain("DefaultValue");
}

/// Marker `frappe.flags.update_last_reset_password_date` between `validate` and `on_update` (per request).
#[derive(Debug, Clone, Copy, Default)]
struct UpdateLastResetPasswordDate(bool);

fn get<'a>(st: &'a DocState, field: &str) -> Option<&'a Value> {
    st.doc.get(field).filter(|v| !v.is_null())
}

fn truthy(st: &DocState, field: &str) -> bool {
    get(st, field).is_some_and(pyval::truthy)
}

/// Python `cint(x)` for a document value.
fn cint(v: Option<&Value>) -> i64 {
    v.map_or(0, |v| karat_core::pystr::cint(&v.to_json()))
}

/// `cast_fieldtype("Check", v)` (`utils/data.py`, called by `database.py:get_single_value`): `cint(v)`. A raw Check
/// value of a Single from [`single_value`] must go through this before it is tested for truthiness: the text `'0'` from
/// `tabSingles` is 0, not truthy (G2E-1, K-M5-32).
fn check_value(raw: Option<&Value>) -> bool {
    cint(raw) != 0
}

/// Raw `frappe.db.get_single_value(doctype, field)` from `tabSingles` (request transaction), **without** a cast; Check
/// fields go through [`check_value`], Int fields through [`cint`].
async fn single_value(ctx: &mut Ctx, doctype: &str, field: &str) -> FrappeResult<Option<Value>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = ? AND `field` = ?",
        &[Value::from(doctype), Value::from(field)],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("value"))
        .filter(|v| !v.is_null())
        .cloned())
}

/// `SystemSettings.validate`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let enable_password_policy = cint(get(st, "enable_password_policy"));
    let minimum_password_score = cint(get(st, "minimum_password_score"));
    if enable_password_policy != 0 && minimum_password_score <= 0 {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Please select Minimum Password Score",
        ));
    } else if enable_password_policy == 0 {
        st.doc
            .set("minimum_password_score", Value::Str(String::new()));
    }
    if truthy(st, "session_expiry") {
        let expiry = get(st, "session_expiry")
            .map(pyval::cstr)
            .unwrap_or_default();
        let parts: Vec<&str> = expiry.split(':').collect();
        let ok = parts.len() == 2
            && (karat_core::pystr::cint_str(parts[0]) != 0
                || karat_core::pystr::cint_str(parts[1]) != 0);
        if !ok {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Session Expiry must be in format hh:mm",
            ));
        }
    }
    if st.has_value_changed("enable_two_factor_auth") {
        if truthy(st, "enable_two_factor_auth") {
            let sms = get(st, "two_factor_method").map(pyval::cstr).as_deref() == Some("SMS");
            if sms {
                let url = single_value(ctx, "SMS Settings", "sms_gateway_url").await?;
                if !url.as_ref().is_some_and(pyval::truthy) {
                    return Err(ctx.throw(
                        ExcType::ValidationError,
                        "Please setup SMS before setting it as an authentication method, via SMS Settings",
                    ));
                }
            }
            // STUB S-HTTP-24: turning 2FA on (`twofactor.py:toggle_two_factor_auth(True, roles=["All"])`), M7.
            return Err(FrappeError::not_implemented(
                "saving System Settings with enable_two_factor_auth (2FA)",
            ));
        }
        st.doc
            .set("bypass_2fa_for_retricted_ip_users", Value::Int(0));
        st.doc
            .set("bypass_restrict_ip_check_if_2fa_enabled", Value::Int(0));
    }
    let mut update_reset = false;
    if truthy(st, "force_user_to_reset_password") {
        let current = single_value(ctx, DOCTYPE, "force_user_to_reset_password").await?;
        if cint(current.as_ref()) == 0 {
            update_reset = true;
        }
    }
    ctx.ext.insert(UpdateLastResetPasswordDate(update_reset));
    validate_user_pass_login(ctx, st).await?;
    validate_backup_limit(ctx, st)?;
    validate_file_extensions(st);
    validate_otp_sms_template(ctx, st)?;
    if !truthy(st, "link_field_results_limit") {
        st.doc.set("link_field_results_limit", Value::Int(10));
    }
    if cint(get(st, "link_field_results_limit")) > 50 {
        st.doc.set("link_field_results_limit", Value::Int(50));
        let label = st
            .meta()
            .label("link_field_results_limit")
            .unwrap_or_default();
        ctx.msgprint(
            MsgPrint::new(format!("{label} can not be more than 50"))
                .alert()
                .indicator("yellow"),
        )?;
    }
    validate_snapshot_reports(ctx, st).await?;
    validate_submission_queue_timeout(ctx, st)
}

/// `validate_user_pass_login`.
async fn validate_user_pass_login(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !truthy(st, "disable_user_pass_login") {
        return Ok(());
    }
    let social = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabSocial Login Key` WHERE `enable_social_login` = 1 LIMIT 1",
        &[],
    )
    .await?;
    // `frappe.db.get_single_value("LDAP Settings", "enabled")` -> `cast_fieldtype("Check", v)` = `cint` (G2E-1).
    let ldap_enabled = check_value(
        single_value(ctx, "LDAP Settings", "enabled")
            .await?
            .as_ref(),
    );
    let social_enabled = !social.is_empty();
    if !(social_enabled || ldap_enabled || truthy(st, "login_with_email_link")) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Please enable atleast one Social Login Key or LDAP or Login With Email Link before disabling \
             username/password based login.",
        ));
    }
    Ok(())
}

/// `validate_backup_limit`: `not self.backup_limit or self.backup_limit < 1`.
fn validate_backup_limit(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let v = get(st, "backup_limit").cloned();
    let bad = match &v {
        None => true,
        Some(v) if !pyval::truthy(v) => true,
        Some(v) => cint(Some(v)) < 1,
    };
    if bad {
        ctx.msgprint(MsgPrint::new("Number of backups must be greater than zero.").alert())?;
        st.doc.set("backup_limit", Value::Int(1));
    }
    Ok(())
}

/// `validate_file_extensions`: `"\n".join(ext.strip().upper() for ext in value.strip().splitlines())`.
fn validate_file_extensions(st: &mut DocState) {
    if !truthy(st, "allowed_file_extensions") {
        return;
    }
    let raw = get(st, "allowed_file_extensions")
        .map(pyval::cstr)
        .unwrap_or_default();
    let joined = karat_core::pystr::splitlines(karat_core::pystr::py_strip(&raw))
        .into_iter()
        .map(|e| karat_core::pystr::py_strip(e).to_uppercase())
        .collect::<Vec<_>>()
        .join("\n");
    st.doc.set("allowed_file_extensions", Value::Str(joined));
}

/// `validate_otp_sms_template`.
fn validate_otp_sms_template(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let sms = get(st, "two_factor_method").map(pyval::cstr).as_deref() == Some("SMS");
    if !truthy(st, "enable_two_factor_auth") || !sms || !truthy(st, "otp_sms_template") {
        return Ok(());
    }
    let template = get(st, "otp_sms_template")
        .map(pyval::cstr)
        .unwrap_or_default();
    if !template.replace(' ', "").contains("{{otp}}") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "OTP SMS Template must contain <code>{{otp}}</code> placeholder to insert the OTP.",
        ));
    }
    Ok(())
}

/// `validate_snapshot_reports` + `snapshot_report_scheduler(enable, frequency)`: when `enable_snapshot_reports` or
/// `frequency` changes, `disable_duckdb_cron_job()` (deletes the Scheduled Job Type and Scheduler Event "DuckDB Sync"),
/// then `enable_duckdb_cron_job` when turned on.
async fn validate_snapshot_reports(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(old) = st.get_doc_before_save() else {
        return Ok(());
    };
    let changed = |f: &str| {
        let a = old.get(f).cloned().unwrap_or(Value::Null);
        let b = st.doc.get(f).cloned().unwrap_or(Value::Null);
        !pyval::py_eq(&a, &b)
    };
    if !changed("enable_snapshot_reports") && !changed("frequency") {
        return Ok(());
    }
    let events = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabScheduler Event` WHERE `scheduled_against` = 'DuckDB Sync' \
         ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    if let Some(event) = events.first().and_then(|r| r.get("name")).cloned() {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabScheduled Job Type` WHERE `scheduler_event` = ?",
            std::slice::from_ref(&event),
        )
        .await?;
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabScheduler Event` WHERE `name` = ?",
            &[event],
        )
        .await?;
    }
    if truthy(st, "enable_snapshot_reports") {
        // STUB S-HTTP-24: `enable_duckdb_cron_job` (insert Scheduler Event + Scheduled Job Type DuckDB Sync).
        return Err(FrappeError::not_implemented(
            "saving System Settings with enable_snapshot_reports (DuckDB Sync)",
        ));
    }
    Ok(())
}

/// `validate_submission_queue_timeout`.
fn validate_submission_queue_timeout(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if cint(get(st, "submission_queue_timeout")) > MAX_SUBMISSION_QUEUE_TIMEOUT {
        let label = st
            .meta()
            .label("submission_queue_timeout")
            .unwrap_or_default();
        return Err(ctx.throw_with(
            MsgPrint::new(format!(
                "{label} cannot be more than {MAX_SUBMISSION_QUEUE_TIMEOUT} seconds (1 hour)"
            ))
            .title("Invalid Submission Queue Timeout")
            .indicator("red"),
        ));
    }
    Ok(())
}

/// `frappe.db.set_default(key, value)` for `parent="__default"` (`frappe/defaults.py:set_default`): the old row is read
/// `FOR UPDATE`; same value (`defvalue == cstr(value)`) -> nothing happens; otherwise the old row is deleted and
/// `add_default` inserts a new DefaultValue (`None` -> only the delete), then `_clear_cache("__default")` = a full
/// `frappe.clear_cache()` and `clear_defaults_cache("__default")`.
pub async fn set_default(ctx: &mut Ctx, key: &str, value: &Value) -> FrappeResult<()> {
    const PARENT: &str = "__default";
    let current = karat_db::sql(
        &mut ctx.db,
        "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = ? AND `parent` = ? FOR UPDATE",
        &[Value::from(key), Value::from(PARENT)],
    )
    .await?;
    if let Some(row) = current.first() {
        let cur = row.get("defvalue").cloned().unwrap_or(Value::Null);
        if pyval::py_eq(&cur, &Value::Str(pyval::cstr(value))) {
            return Ok(());
        }
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabDefaultValue` WHERE `defkey` = ? AND `parent` = ?",
            &[Value::from(key), Value::from(PARENT)],
        )
        .await?;
        karat_perm::cache::bypass(ctx);
    } else if value.is_null() {
        return Ok(());
    }
    if !value.is_null() {
        let mut values = IndexMap::new();
        values.insert("parent".to_owned(), Value::from(PARENT));
        values.insert("parenttype".to_owned(), Value::from(PARENT));
        values.insert("parentfield".to_owned(), Value::from("system_defaults"));
        values.insert("defkey".to_owned(), Value::from(key));
        values.insert("defvalue".to_owned(), value.clone());
        let mut d = DocState::from_values(ctx, "DefaultValue", values).await?;
        d.flags.ignore_permissions = true;
        lifecycle::insert(ctx, &mut d).await?;
        // The rest of the request reads the defaults in its own transaction; a detached connection would fill the cache
        // with old values.
        karat_perm::cache::bypass(ctx);
    }
    crate::defaults::repeat_clear(ctx, PARENT);
    crate::custom::clear_cache_for(ctx, None).await?;
    // `frappe.clear_cache()` also drops `frappe.local.system_settings` (`cache_manager.py:clear_cache`), so
    // `now()` after this uses the time zone that was just written.
    let site = ctx.site.clone();
    ctx.system_settings = karat_db::singles::get(&site, &mut ctx.db, "System Settings").await?;
    clear_defaults_cache(ctx).await
}

/// `cache_manager.py:clear_defaults_cache("__default")`: `defaults::<user>` and `common_default_keys`.
async fn clear_defaults_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.site
        .cache
        .delete(&["defaults::__default", "defaults::__global"])
        .await
        .map_err(FrappeError::from)
}

/// `SystemSettings.on_update`.
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // set_defaults: meta field order.
    let changed: Vec<(String, Value)> = st
        .meta()
        .fields
        .iter()
        .filter(|df| !NO_VALUE_FIELDS.contains(&df.fieldtype()))
        .filter_map(|df| df.fieldname().map(str::to_owned))
        .filter(|f| st.has_value_changed(f))
        .map(|f| {
            let v = st.doc.get(&f).cloned().unwrap_or(Value::Null);
            (f, v)
        })
        .collect();
    for (field, value) in changed {
        set_default(ctx, &field, &value).await?;
    }
    if truthy(st, "language") {
        // `translate.py:set_default_language`: `frappe.db.get_default("lang") != lang` -> `set_default("lang")`.
        let lang = get(st, "language").cloned().unwrap_or(Value::Null);
        let current = crate::defaults::get_default(ctx, "lang").await?;
        let same = matches!((&current, &lang), (Some(Json::String(c)), Value::Str(l)) if c == l);
        if !same {
            set_default(ctx, "lang", &lang).await?;
        }
    }
    // clear_system_settings_cache.
    crate::cache_keys::delete(
        ctx,
        &[
            "document_cache::System Settings::System Settings",
            "system_settings",
            "time_zone",
        ],
    )
    .await?;
    let update = ctx
        .ext
        .get::<UpdateLastResetPasswordDate>()
        .is_some_and(|f| f.0);
    if update {
        let today = crate::defaults::now_str(ctx)?;
        let today = today.split(' ').next().unwrap_or_default().to_owned();
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabUser` SET `last_password_reset_date` = ? WHERE `last_password_reset_date` IS NULL",
            &[Value::Str(today)],
        )
        .await?;
    }
    Ok(())
}

impl DocController for SystemSettingsController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "SystemSettingsController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G2E-1: a raw `LDAP Settings.enabled` of `'0'` (oracle fixture) is not an active LDAP.
    #[test]
    fn single_check_is_cast() {
        assert!(!check_value(None));
        assert!(!check_value(Some(&Value::from("0"))));
        assert!(!check_value(Some(&Value::from(""))));
        assert!(!check_value(Some(&Value::from("abc"))));
        assert!(check_value(Some(&Value::from("1"))));
        assert!(check_value(Some(&Value::Int(1))));
    }

    #[test]
    fn cint_of_document_values() {
        assert_eq!(cint(None), 0);
        assert_eq!(cint(Some(&Value::from("2"))), 2);
        assert_eq!(cint(Some(&Value::Int(3))), 3);
        assert_eq!(cint(Some(&Value::from(""))), 0);
    }
}
