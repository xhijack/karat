//! Login hooks from the D-12 manifest (FR-AUTH-1; docs/m2/auth.md 2.5): port of `auth.py:LoginManager.run_trigger`
//! (`frappe.call(frappe.get_attr(method), login_manager=self)` per path, in order) and `validate_auth_via_hooks`,
//! with Rust implementations for the frappe paths:
//!
//! | Event | Path | Port |
//! | --- | --- | --- |
//! | `on_login` | `frappe.desk.doctype.note.note._get_unseen_notes` | [`unseen_notes`] |
//! | `on_session_creation` | `frappe.core.doctype.activity_log.feed.login_feed` | [`crate::feed::login_feed`] |
//! | | `frappe.core.doctype.user.user.notify_admin_access_to_system_manager` | [`notify_admin_access_to_system_manager`] |
//! | | `frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup` | no-op; its hook is rejected at start (K-M6-42, S-CLI-06) |
//! | `on_logout` | `frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults` | [`clear_session_defaults`] |
//!
//! Paths of a Rust app run through `Callable::Login` ([`karat_sdk::app::apps`], FR-SDK-1); other paths (Python apps)
//! are answered with D-4 (STUB S-AUTH-14). frappe and karat_fixtures have neither `before_login` nor `auth_hooks`.

use crate::session;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use karat_core::email::SendMail;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_sdk::app::{Callable, apps, site_callable};
use serde_json::{Map, Value as Json, json};
use time::PrimitiveDateTime;

/// `UNSEEN_NOTES_KEY` (`desk/doctype/note/note.py`).
pub const UNSEEN_NOTES_KEY: &str = "unseen_notes::";

/// `LoginManager.run_trigger(event)`; `lm_user` = `login_manager.user`.
pub async fn run_trigger(ctx: &mut Ctx, event: &str, lm_user: &str) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let paths: Vec<String> = hooks.strs(event).into_iter().map(str::to_owned).collect();
    for path in paths {
        call(ctx, &path, lm_user).await?;
    }
    Ok(())
}

async fn call(ctx: &mut Ctx, path: &str, lm_user: &str) -> FrappeResult<()> {
    match path {
        "frappe.desk.doctype.note.note._get_unseen_notes" => unseen_notes(ctx).await,
        "frappe.core.doctype.activity_log.feed.login_feed" => {
            crate::feed::login_feed(ctx, lm_user).await
        }
        "frappe.core.doctype.user.user.notify_admin_access_to_system_manager" => {
            notify_admin_access_to_system_manager(ctx, lm_user).await
        }
        "frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup" => {
            complete_prefilled_setup(ctx).await
        }
        "frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults" => {
            clear_session_defaults(ctx).await
        }
        other => match site_callable(ctx, other).await? {
            Some(Callable::Login(hook)) => hook(ctx, lm_user).await,
            // STUB S-AUTH-14: login hook of an app that is not compiled into this binary.
            _ => Err(ctx.not_implemented(format!("hook login {other}"))),
        },
    }
}

/// D-4 precheck of [`run_trigger`] without side effects (K-M5-63 b, K-M5-70; the ADR 0003 rule "D-4 before a
/// mid-request commit"): paths without a Rust port (STUB S-AUTH-14), the D-4 condition of `complete_prefilled_setup`,
/// and the Activity Log insert guard of `login_feed` (S-DOC-08, K-M5-75; [`crate::feed::login_feed_d4_precheck`]), with
/// the same messages as the real path. Called before the first commit by callers that run these hooks after a
/// mid-request commit (`login_as` after `_update_password`, `on_session_creation` after the `Session.start` commit).
pub async fn trigger_d4_precheck(ctx: &mut Ctx, event: &str, lm_user: &str) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let paths: Vec<String> = hooks.strs(event).into_iter().map(str::to_owned).collect();
    for path in paths {
        match path.as_str() {
            "frappe.desk.doctype.note.note._get_unseen_notes"
            | "frappe.core.doctype.user.user.notify_admin_access_to_system_manager"
            | "frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults" =>
                {}
            // K-M5-75: the Activity Log insert guard (S-DOC-08) at the same place in the hook order as the real path.
            "frappe.core.doctype.activity_log.feed.login_feed" => {
                crate::feed::login_feed_d4_precheck(ctx, lm_user).await?;
            }
            "frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup" => {
                complete_prefilled_setup(ctx).await?;
            }
            other if matches!(apps().callable(other), Some(Callable::Login(_))) => {}
            // STUB S-AUTH-14: same as [`call`].
            other => return Err(ctx.not_implemented(format!("hook login {other}"))),
        }
    }
    Ok(())
}

/// `auth.py:validate_auth_via_hooks`: `frappe.get_attr(auth_hook)()` per path `auth_hooks`.
pub async fn validate_auth_via_hooks(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(path) = hooks.strs("auth_hooks").first() {
        // STUB S-AUTH-14: auth_hooks of other apps have no Rust port yet.
        return Err(ctx.not_implemented(format!("auth_hooks {path}")));
    }
    Ok(())
}

/// `note.py:_get_unseen_notes`: `notify_on_login` Notes that have not expired and that `frappe.session.user` has not
/// seen, stored in `unseen_notes::<frappe.session.user>` without a TTL. At login this hook runs before the session is
/// created (the session user is still Guest), at logout for the user who logs out (docs/m2/auth.md pitfall 4).
pub async fn unseen_notes(ctx: &mut Ctx) -> FrappeResult<()> {
    let user = ctx.user.clone();
    let now = session::frappe_now_str(&ctx.now()?);
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `title`, `content`, `notify_on_every_login` from `tabNote` \
         where `notify_on_login` = 1 and `expire_notification_on` > ? \
         and ? not in (select `nsb`.`user` from `tabNote Seen By` `nsb` where `nsb`.`parent` = `tabNote`.`name`)",
        &[Value::Str(now), Value::Str(user.clone())],
    )
    .await?;
    let notes: Vec<Json> = rows
        .into_iter()
        .map(|r| {
            Json::Object(
                r.into_iter()
                    .map(|(k, v)| (k, v.to_json()))
                    .collect::<Map<String, Json>>(),
            )
        })
        .collect();
    let key = format!("{UNSEEN_NOTES_KEY}{user}");
    ctx.site.cache.set(&key, &notes, None).await?;
    Ok(())
}

/// `user.py:notify_admin_access_to_system_manager`: email to System Managers when Administrator logs in, if
/// `conf.notify_admin_access_to_system_manager`; otherwise a no-op.
async fn notify_admin_access_to_system_manager(ctx: &mut Ctx, lm_user: &str) -> FrappeResult<()> {
    let enabled = ctx
        .site
        .config
        .truthy("notify_admin_access_to_system_manager");
    if lm_user != "Administrator" || !enabled {
        return Ok(());
    }
    // `get_system_managers()`.
    let sql = "SELECT `tabUser`.`full_name`, `tabUser`.`email` FROM `tabUser` \
               JOIN `tabHas Role` ON `tabHas Role`.`parent` = `tabUser`.`name` \
               WHERE `tabHas Role`.`parenttype` = 'User' AND `tabUser`.`enabled` = 1 \
               AND `tabHas Role`.`role` = 'System Manager' AND `tabUser`.`docstatus` < 2 \
               AND `tabUser`.`name` NOT IN ('Administrator', 'Guest') ORDER BY `tabUser`.`creation` DESC";
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
    let recipients = rows.iter().filter_map(|r| {
        let text = |field: &str| match r.get(field) {
            Some(Value::Str(text)) => Some(text.as_str()),
            _ => None,
        };
        Some(formataddr(
            text("full_name").unwrap_or_default(),
            text("email")?,
        ))
    });
    let time = medium_datetime(ctx.now()?);
    let args = json!({"date_and_time": time, "ip_address": ctx.request_ip});
    let mail = SendMail {
        recipients: recipients.collect(),
        subject: "Administrator Logged In".into(),
        template: Some("administrator_logged_in".into()),
        args: args.as_object().cloned().unwrap_or_default(),
        with_container: true,
        wrapper: Some("templates/emails/auth_email.html".into()),
        ..SendMail::default()
    };
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}

/// `email.utils.formataddr((name, email))`: a non-ASCII name becomes one encoded word, a name with special characters
/// is quoted. CR/LF in an ASCII name is left as Python leaves it, so the result is not a safe header value. The address
/// is not checked (Python raises `UnicodeEncodeError` for a non-ASCII address).
pub fn formataddr(name: &str, email: &str) -> String {
    if name.is_empty() {
        return email.to_owned();
    }
    if !name.is_ascii() {
        return format!("{} <{email}>", encoded_word(name));
    }
    let special = name.contains(|c| "[]\\()<>@,:;\".".contains(c));
    let quote = if special { "\"" } else { "" };
    let name = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("{quote}{name}{quote} <{email}>")
}

/// `Charset("utf-8").header_encode(text)` (RFC 2047): base64 if it is shorter than quoted-printable.
fn encoded_word(text: &str) -> String {
    let quoted = q_encode(text);
    if text.len().div_ceil(3) * 4 < quoted.len() {
        format!("=?utf-8?b?{}?=", STANDARD.encode(text))
    } else {
        format!("=?utf-8?q?{quoted}?=")
    }
}

/// `email.quoprimime._QUOPRI_HEADER_MAP`.
pub fn q_encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        match b {
            b' ' => out.push('_'),
            b if b.is_ascii_alphanumeric() || b"-!*+/".contains(&b) => out.push(b as char),
            b => out.push_str(&format!("={b:02X}")),
        }
        out
    })
}

/// Babel's `format_datetime(value, "medium")` for the `en` locale: `MMM d, y, h:mm:ss a`.
fn medium_datetime(t: PrimitiveDateTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS[usize::from(u8::from(t.month())) - 1];
    let (hour, period) = match t.hour() {
        0 => (12, "AM"),
        h @ 1..=11 => (h, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    format!(
        "{month} {}, {}, {hour}:{:02}:{:02}\u{202f}{period}",
        t.day(),
        t.year(),
        t.minute(),
        t.second()
    )
}

/// `setup_wizard.py:complete_prefilled_setup`: no-op if `get_prefilled_setup_args()` is None. The check of the
/// `setup_wizard_auto_complete` hook comes first (no side effects, same result). frappe does not have that hook and a
/// Rust app that brings it is rejected at start (K-M6-42), so the D-4 branch below is only a guard.
async fn complete_prefilled_setup(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if !hooks
        .list("setup_wizard_auto_complete")
        .iter()
        .any(karat_core::pystr::truthy)
    {
        return Ok(());
    }
    if ctx.site.config.truthy("skip_setup_wizard") || is_setup_complete(ctx).await? {
        return Ok(());
    }
    // STUB S-CLI-06: complete_app_setup from the stored region (app hook `setup_wizard_auto_complete`).
    Err(ctx.not_implemented("complete_prefilled_setup (setup_wizard_auto_complete)"))
}

/// `frappe.is_setup_complete()`: every frappe/erpnext `Installed Application` has `is_setup_complete`.
pub async fn is_setup_complete(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `is_setup_complete` from `tabInstalled Application` where `app_name` in ('frappe', 'erpnext')",
        &[],
    )
    .await?;
    Ok(rows.iter().all(|r| {
        r.get("is_setup_complete")
            .and_then(Value::as_i64)
            .is_some_and(|v| v != 0)
    }))
}

/// `filelock("setup_wizard", timeout=0.5)` (`setup_wizard.py:setup_complete`, `complete_app_setup`): the file lock
/// `<site>/locks/setup_wizard.lock`, which also holds between two Karat processes that serve the same site. `None` =
/// `LockTimeoutError`, after the Error Log "Filelock: Failed to aquire <path>" (`utils/synchronization.py:filelock`).
pub async fn setup_wizard_lock(
    ctx: &mut Ctx,
) -> FrappeResult<Option<karat_core::config::FileLock>> {
    const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(karat_http::bridge::missing(
            "ServerPaths for the setup wizard",
        ));
    };
    let dir = paths.sites.join(&ctx.site.name);
    let res = tokio::task::spawn_blocking(move || {
        karat_core::config::FileLock::acquire(&dir, "setup_wizard", TIMEOUT)
    })
    .await
    .map_err(FrappeError::internal)?;
    match res {
        Ok(lock) => Ok(Some(lock)),
        Err(e) => {
            let karat_core::config::ConfigError::LockTimeout { path, .. } = &e else {
                return Err(FrappeError::internal(e));
            };
            let title = format!("Filelock: Failed to aquire {}", path.display());
            karat_sdk::error_log::log_error(ctx, &title, &FrappeError::internal(&e)).await?;
            Ok(None)
        }
    }
}

/// `session_default_settings.py:clear_session_defaults`: for every Session Default row (`idx` order),
/// `frappe.defaults.clear_user_default(frappe.scrub(ref_doctype))` for `frappe.session.user`.
pub async fn clear_session_defaults(ctx: &mut Ctx) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `ref_doctype` from `tabSession Default` where `parent` = 'Session Default Settings' \
         and `parenttype` = 'Session Default Settings' and `parentfield` = 'session_defaults' order by `idx`",
        &[],
    )
    .await?;
    let user = ctx.user.clone();
    for r in rows {
        let ref_doctype = match r.get("ref_doctype") {
            Some(Value::Str(s)) => s.clone(),
            // frappe.scrub(None): `None.replace` -> AttributeError.
            Some(Value::Null) | None => {
                return Err(FrappeError::new(
                    karat_core::ExcType::AttributeError,
                    "'NoneType' object has no attribute 'replace'",
                ));
            }
            Some(other) => crate::util::cstr(&other.to_json()),
        };
        clear_default(ctx, &scrub(&ref_doctype), &user).await?;
    }
    Ok(())
}

/// `frappe.scrub(txt)`: spaces and `-` become `_`, lowercase.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `defaults.py:clear_default(key, parent=user)`: the defaults cache, `DELETE FROM tabDefaultValue` with the truthy
/// filters (an empty `key` means all defaults of that user are deleted, as upstream), then `clear_cache(user=parent)`.
pub async fn clear_default(ctx: &mut Ctx, key: &str, parent: &str) -> FrappeResult<()> {
    let cache = ctx.site.cache.clone();
    let parent_key = format!("defaults::{parent}");
    cache
        .delete(&[
            parent_key.as_str(),
            "defaults::__default",
            "defaults::__global",
        ])
        .await?;
    match (key.is_empty(), parent.is_empty()) {
        (false, false) => {
            karat_db::execute(
                &mut ctx.db,
                "delete from `tabDefaultValue` where `defkey` = ? and `parent` = ?",
                &[Value::from(key), Value::from(parent)],
            )
            .await?;
        }
        (true, false) => {
            karat_db::execute(
                &mut ctx.db,
                "delete from `tabDefaultValue` where `parent` = ?",
                &[Value::from(parent)],
            )
            .await?;
        }
        (false, true) => {
            karat_db::execute(
                &mut ctx.db,
                "delete from `tabDefaultValue` where `defkey` = ?",
                &[Value::from(key)],
            )
            .await?;
        }
        (true, true) => {
            return Err(FrappeError::new(
                karat_core::ExcType::Exception,
                "[clear_default] No key specified.",
            ));
        }
    }
    // A miss of the Redis defaults cache (M3-D14) is read through a detached connection that does not see the DELETE
    // above yet: the rest of the request reads defaults/permissions in its transaction and does not refill Redis with
    // deleted rows.
    karat_perm::cache::bypass(ctx);
    if !matches!(parent, "__default" | "__global") && !parent.is_empty() {
        session::clear_user_cache(ctx, parent).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medium_time_en() {
        let at = |h, m| {
            time::Date::from_calendar_date(2026, time::Month::December, 4)
                .and_then(|d| d.with_hms(h, m, 5))
                .map(medium_datetime)
        };
        assert_eq!(
            at(0, 7).ok().as_deref(),
            Some("Dec 4, 2026, 12:07:05\u{202f}AM")
        );
        assert_eq!(
            at(12, 0).ok().as_deref(),
            Some("Dec 4, 2026, 12:00:05\u{202f}PM")
        );
        assert_eq!(
            at(23, 59).ok().as_deref(),
            Some("Dec 4, 2026, 11:59:05\u{202f}PM")
        );
    }

    /// Values from `email.utils.formataddr` of CPython 3.10.
    #[test]
    fn address_with_name() {
        for (name, want) in [
            ("", "a@b.c"),
            ("Jane Doe", "Jane Doe <a@b.c>"),
            ("Doe, Jane", "\"Doe, Jane\" <a@b.c>"),
            ("J \"x\\y\" D", "\"J \\\"x\\\\y\\\" D\" <a@b.c>"),
            ("管理者", "=?utf-8?b?566h55CG6ICF?= <a@b.c>"),
            (
                "María de la Cruz Santos",
                "=?utf-8?q?Mar=C3=ADa_de_la_Cruz_Santos?= <a@b.c>",
            ),
        ] {
            assert_eq!(formataddr(name, "a@b.c"), want, "{name}");
        }
    }

    #[test]
    fn scrub_like_frappe() {
        assert_eq!(scrub("Sales Order"), "sales_order");
        assert_eq!(scrub("KT-Simple Doc"), "kt_simple_doc");
        assert_eq!(scrub(""), "");
    }
}
