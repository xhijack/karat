//! Precheck of the "side writes of a User save" without the documents (K-M5-84; review G4 section 6 VP-1, VP-2,
//! VP-SK-1; ADR 0003 section "Perluasan K-M5-70"; G4-fix-u wave 5b).
//!
//! Saving a User (`frappe/core/doctype/user/user.py`) writes documents of other DocTypes through the full lifecycle,
//! and a configuration based S-DOC-08 guard ([`crate::guard::GUARD_SQL`]: Notification, Webhook, Automation Flow,
//! Assignment Rule, Milestone Tracker, Workflow, Flow Trigger, non-standard User Type) on those DocTypes is answered
//! with D-4 when the write happens, and a DocType Event Server Script on them is answered with 403
//! ([`crate::server_script::doc_event_gate`], M6 S2). The User save path has commit points in the middle (J1, ADR
//! 0003):
//!
//! 1. `User.validate` -> `check_enable_disable` (395-405) -> `login_manager.logout(user)` -> `frappe/sessions.py:
//!    clear_sessions`/`delete_session` (commit `chain=True`);
//! 2. `User.on_update` -> `send_password_notification` -> `set_new_password` (407-412) -> `_update_password`
//!    (`frappe/utils/password.py:update_password` -> `clear_sessions(force=True)`);
//! 3. `User.on_update` (341-380) with a changed `user_type` -> `clear_sessions(user, force=True)`;
//! 4. the `update_password` endpoint (1130-1182): `_update_password`, then `reset_user_data` -> `user_doc.save()`.
//!
//! Side writes that fall after those points, in the order of the real path:
//!
//! - Notification Settings: `check_enable_disable` ->
//!   `frappe/desk/doctype/notification_settings/ notification_settings.py:toggle_notifications` (132-141) saves the
//!   existing document when its `enabled` differs from `cint(User.enabled)`;
//! - DocShare: `on_update` -> `share_with_self` (484-490) -> `frappe/share.py:add_docshare` (`DocShare.save`, an insert
//!   when there is no self-share yet), and that insert -> `DocShare.after_insert` (`docshare.py` 72-80) -> the Comment
//!   "Shared" (`Document.add_comment`, internal insert);
//! - File: `Document._validate` -> `_extract_images_from_text_editor` (`frappe/utils/file_manager.py`/
//!   `frappe/core/doctype/file/utils.py:extract_images_from_html` 255-312) for a Text Editor field (`email_signature`)
//!   that contains `<img src="data:...">` (File insert in `run_validate`, after point 1; found in the sweep of the
//!   general User save path), and `doc_events["*"]["on_update"]`
//!   `frappe/core/doctype/file/utils.py:attach_files_to_document` (339-405) for an Attach/Attach Image field that
//!   changed to a file URL (File insert; its error goes to `log_error` -> Error Log insert);
//! - Version: `Document.run_post_save_methods` -> `save_version` (User has `track_changes`, also the Version of the
//!   Notification Settings and DocShare that are saved again);
//! - Workflow Action: `doc_events["*"]["on_update"]` `process_workflow_actions` when there is an active Workflow for
//!   User (M6 S15; internal insert, K-M6-86).
//!
//! [`precheck`] runs [`crate::guard::precheck_save`] (controller status, all `GUARD_SQL` sources, and Server Scripts)
//! for each of those writes before the first commit point, so a 501 or 403 no longer comes after deleted sessions, a
//! changed password, or committed User/Has Role rows. The conditions for Version and File are deliberately coarser than
//! the real path (the Version diff is only known after the save; the handler skips a File that is already attached):
//! the rule of ADR 0003 uses a coarser precondition when the exact condition is only known after a commit.

use super::is_standard_user;
use crate::controller::Use;
use crate::{guard, pyval};
use karat_core::{Ctx, DocMeta, FrappeResult, Value};
use std::sync::Arc;

/// Side writes of one User save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideWrites<'a> {
    /// Name of the User being saved.
    pub user: &'a str,
    /// The `cint(self.enabled)` that `toggle_notifications` uses.
    pub enabled: i64,
    /// The User document is already stored (`_doc_before_save` exists): `save_version` writes a Version when there is a
    /// diff.
    pub update: bool,
    /// There is an Attach/Attach Image field that changed to a file URL (`attach_files_to_document` inserts a File).
    pub attach_files: bool,
    /// There is a Text Editor field that contains `<img src="data:...">` (`_extract_images_from_text_editor` inserts a
    /// File).
    pub extract_images: bool,
}

async fn meta(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<DocMeta>> {
    Ok(karat_meta::get_meta(ctx, doctype).await?)
}

/// `enabled` of the Notification Settings of `user` (None when the document does not exist; `toggle_notifications` then
/// returns).
async fn notification_settings_enabled(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<Value>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `enabled` FROM `tabNotification Settings` WHERE `name` = ? LIMIT 1",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows
        .first()
        .map(|r| r.get("enabled").cloned().unwrap_or(Value::Null)))
}

/// D-4 S-DOC-08 precheck for all side writes of the User save `w` (see the module documentation), without side effects.
/// Called by `User.validate` before `check_enable_disable` when the save can reach a commit point in the middle
/// ([`super::validate`]), and by the `update_password` endpoint before `_update_password` (`karat-desk`
/// `user_admin/account.rs:update_password_d4_precheck`).
pub async fn precheck(ctx: &mut Ctx, w: SideWrites<'_>) -> FrappeResult<()> {
    let mut version = false;
    // `toggle_notifications(self.name, enable=cint(self.enabled))`: saves only when the value differs.
    if let Some(cur) = notification_settings_enabled(ctx, w.user).await?
        && !pyval::py_eq(&cur, &Value::Int(w.enabled))
    {
        let ns = meta(ctx, crate::notification_settings::DOCTYPE).await?;
        guard::precheck_save(ctx, &ns, Use::Save).await?;
        version |= ns.truthy("track_changes");
    }
    // `share_with_self`: `add_docshare(..., write=1, share=1, flags={"ignore_share_permission": True})`.
    if !is_standard_user(w.user) {
        let docshare = meta(ctx, "DocShare").await?;
        guard::precheck_save(ctx, &docshare, Use::Save).await?;
        let name = Value::from(w.user);
        let exists = crate::share::get_share_name(ctx, super::DOCTYPE, &name, Some(w.user), 0)
            .await?
            .is_some();
        if exists {
            version |= docshare.truthy("track_changes");
        } else {
            // `DocShare.after_insert` -> `add_comment("Shared", ...)`.
            let comment = meta(ctx, "Comment").await?;
            guard::precheck_save(ctx, &comment, Use::InternalInsert).await?;
        }
    }
    if w.extract_images || w.attach_files {
        // `_save_file` / `attach_files_to_document`: `File.save(ignore_permissions=True)` on a new document.
        let file = meta(ctx, "File").await?;
        guard::precheck_save(ctx, &file, Use::Save).await?;
    }
    if w.attach_files {
        // `except Exception: doc.log_error("Error Attaching File")`; in read-only mode `log_error` goes through
        // `deferred_insert` without a guard.
        if !ctx.flags.read_only {
            let error_log = meta(ctx, crate::error_log::DOCTYPE).await?;
            guard::precheck_save(ctx, &error_log, Use::InternalInsert).await?;
        }
    }
    if w.update {
        let user = meta(ctx, super::DOCTYPE).await?;
        version |= user.truthy("track_changes");
    }
    if crate::workflow::active(ctx, super::DOCTYPE)
        .await?
        .is_some()
    {
        let action = meta(ctx, crate::workflow::action::DOCTYPE).await?;
        guard::precheck_save(ctx, &action, Use::InternalInsert).await?;
    }
    if version {
        let v = meta(ctx, "Version").await?;
        guard::precheck_save(ctx, &v, Use::InternalInsert).await?;
    }
    Ok(())
}

/// Attach/Attach Image value that makes `attach_files_to_document` link a File (`utils.py` 353-358):
/// `value.startswith(("/files", "/private/files", "http://", "https://"))`. The handler rejects a value that is not a
/// str with `AttributeError` as upstream (not D-4), so it does not count here.
pub fn attach_url(value: &Value) -> bool {
    pyval::truthy(value)
        && pyval::as_str(value).is_some_and(|s| {
            ["/files", "/private/files", "http://", "https://"]
                .iter()
                .any(|p| s.starts_with(p))
        })
}

/// The tag `<img ... src="data:...">` that `extract_images_from_html` looks for (`utils.py` 255-312, regex
/// `<img[^>]*src\s*=\s*["'](?=data:)(.*?)["']`, the same as `crate::file::attach`). Coarser than the real path: a data
/// URL with empty base64 (upstream leaves it alone) or broken base64 (`#broken-image`, no File) counts too.
static DATA_URL_IMG: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"<img[^>]*src[\s\x1c-\x1f]*=[\s\x1c-\x1f]*["']data:"#).ok()
});

/// Text Editor value that makes `_extract_images_from_text_editor` insert a File (see [`DATA_URL_IMG`]). A regex
/// that cannot be built counts as "yes" (coarser precondition, fail-closed).
pub fn text_editor_data_url(value: &Value) -> bool {
    pyval::as_str(value)
        .is_some_and(|s| !s.is_empty() && DATA_URL_IMG.as_ref().is_none_or(|re| re.is_match(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_url_like_extract_images_from_html() {
        for (v, want) in [
            (
                Value::from(r#"<p><img src="data:image/png;base64,iVBORw0KGgo="></p>"#),
                true,
            ),
            (
                Value::from(r#"<img alt="x" src = 'data:image/png;base64,AAAA'>"#),
                true,
            ),
            (Value::from(r#"<img src="/files/a.png">"#), false),
            (Value::from("data:image/png;base64,AAAA"), false),
            (Value::from(""), false),
            (Value::Null, false),
        ] {
            assert_eq!(text_editor_data_url(&v), want, "{v:?}");
        }
    }

    #[test]
    fn attachment_url_like_attach_files_to_document() {
        for (v, want) in [
            (Value::from("/files/a.png"), true),
            (Value::from("/private/files/a.png"), true),
            (Value::from("https://example.com/a.png"), true),
            (Value::from("http://example.com/a.png"), true),
            (Value::from("files/a.png"), false),
            (Value::from(""), false),
            (Value::Null, false),
            (Value::Int(1), false),
        ] {
            assert_eq!(attach_url(&v), want, "{v:?}");
        }
    }
}
