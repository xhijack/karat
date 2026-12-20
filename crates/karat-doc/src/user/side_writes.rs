//! Prapemeriksaan "tulisan sampingan simpan User" tanpa dokumen (K-M5-84; review G4 bagian 6 VP-1, VP-2, VP-SK-1;
//! ADR 0003 bagian "Perluasan K-M5-70"; G4-fix-u gelombang 5b).
//!
//! Simpan User (`frappe/core/doctype/user/user.py`) menulis dokumen DocType lain lewat lifecycle penuh, dan pagar
//! S-DOC-08 berbasis konfigurasi ([`crate::guard::GUARD_SQL`]: Notification, Webhook, Server Script, Automation Flow,
//! Assignment Rule, Milestone Tracker, Workflow, Flow Trigger, User Type non-standar) atas DocType itu dijawab D-4 saat
//! tulisan itu terjadi. Jalur simpan User punya titik commit tengah (J1, ADR 0003):
//!
//! 1. `User.validate` -> `check_enable_disable` (395-405) -> `login_manager.logout(user)` -> `frappe/sessions.py:
//!    clear_sessions`/`delete_session` (commit `chain=True`);
//! 2. `User.on_update` -> `send_password_notification` -> `set_new_password` (407-412) -> `_update_password`
//!    (`frappe/utils/password.py:update_password` -> `clear_sessions(force=True)`);
//! 3. `User.on_update` (341-380) dengan `user_type` berubah -> `clear_sessions(user, force=True)`;
//! 4. endpoint `update_password` (1130-1182): `_update_password` lalu `reset_user_data` -> `user_doc.save()`.
//!
//! Tulisan sampingan yang jatuh sesudah titik itu, dengan urutan jalur nyata:
//!
//! - Notification Settings: `check_enable_disable` -> `frappe/desk/doctype/notification_settings/
//!   notification_settings.py:toggle_notifications` (132-141) menyimpan dokumen yang ada bila `enabled`-nya berbeda dari
//!   `cint(User.enabled)`;
//! - DocShare: `on_update` -> `share_with_self` (484-490) -> `frappe/share.py:add_docshare` (`DocShare.save`, insert
//!   bila self-share belum ada), dan insert itu -> `DocShare.after_insert` (`docshare.py` 72-80) -> Comment "Shared"
//!   (`Document.add_comment`, insert internal);
//! - File: `Document._validate` -> `_extract_images_from_text_editor` (`frappe/utils/file_manager.py`/
//!   `frappe/core/doctype/file/utils.py:extract_images_from_html` 255-312) untuk field Text Editor (`email_signature`)
//!   yang memuat `<img src="data:...">` (insert File di `run_validate`, sesudah titik 1; temuan sapuan jalur simpan User
//!   umum), dan `doc_events["*"]["on_update"]` `frappe/core/doctype/file/utils.py:attach_files_to_document` (339-405)
//!   untuk field Attach/Attach Image yang berubah ke URL file (insert File; galatnya `log_error` -> insert Error Log);
//! - Version: `Document.run_post_save_methods` -> `save_version` (User `track_changes`, juga Version Notification
//!   Settings dan DocShare yang tersimpan ulang).
//!
//! [`precheck`] menjalankan [`crate::guard::precheck_save`] (status controller dan semua sumber `GUARD_SQL`) untuk
//! setiap tulisan itu sebelum titik commit pertama, sehingga 501 tidak lagi menyusul sesi yang terhapus, sandi yang
//! berganti, atau baris User/Has Role yang ter-commit. Syarat Version dan File sengaja lebih kasar dari jalur nyata
//! (diff Version baru diketahui sesudah simpan; File yang sudah terlampir dilewati handler): aturan ADR 0003 memakai
//! prasyarat yang lebih kasar bila syarat persisnya baru diketahui sesudah commit.

use super::is_standard_user;
use crate::controller::Use;
use crate::{guard, pyval};
use karat_core::{Ctx, DocMeta, FrappeResult, Value};
use std::sync::Arc;

/// Tulisan sampingan satu simpan User.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideWrites<'a> {
    /// Nama User yang disimpan.
    pub user: &'a str,
    /// `cint(self.enabled)` yang dipakai `toggle_notifications`.
    pub enabled: i64,
    /// Dokumen User sudah tersimpan (`_doc_before_save` ada): `save_version` menulis Version bila ada diff.
    pub update: bool,
    /// Ada field Attach/Attach Image yang berubah ke URL file (`attach_files_to_document` meng-insert File).
    pub attach_files: bool,
    /// Ada field Text Editor yang memuat `<img src="data:...">` (`_extract_images_from_text_editor` meng-insert File).
    pub extract_images: bool,
}

async fn meta(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<DocMeta>> {
    Ok(karat_meta::get_meta(ctx, doctype).await?)
}

/// `enabled` Notification Settings `user` (None bila dokumennya tidak ada; `toggle_notifications` lalu keluar).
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

/// Prapemeriksaan D-4 S-DOC-08 untuk semua tulisan sampingan simpan User `w` (lihat dokumentasi modul), tanpa efek
/// samping. Dipanggil `User.validate` sebelum `check_enable_disable` bila simpan itu bisa mencapai titik commit tengah
/// ([`super::validate`]) dan endpoint `update_password` sebelum `_update_password`
/// (`karat-desk` `user_admin/account.rs:update_password_d4_precheck`).
pub async fn precheck(ctx: &mut Ctx, w: SideWrites<'_>) -> FrappeResult<()> {
    let mut version = false;
    // `toggle_notifications(self.name, enable=cint(self.enabled))`: simpan hanya bila nilainya berbeda.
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
        // `_save_file` / `attach_files_to_document`: `File.save(ignore_permissions=True)` atas dokumen baru.
        let file = meta(ctx, "File").await?;
        guard::precheck_save(ctx, &file, Use::Save).await?;
    }
    if w.attach_files {
        // `except Exception: doc.log_error("Error Attaching File")`; di mode baca-saja `log_error` lewat
        // `deferred_insert` tanpa pagar.
        if !ctx.flags.read_only {
            let error_log = meta(ctx, crate::error_log::DOCTYPE).await?;
            guard::precheck_save(ctx, &error_log, Use::InternalInsert).await?;
        }
    }
    if w.update {
        let user = meta(ctx, super::DOCTYPE).await?;
        version |= user.truthy("track_changes");
    }
    if version {
        let v = meta(ctx, "Version").await?;
        guard::precheck_save(ctx, &v, Use::InternalInsert).await?;
    }
    Ok(())
}

/// Nilai Attach/Attach Image yang membuat `attach_files_to_document` menautkan File (`utils.py` 353-358):
/// `value.startswith(("/files", "/private/files", "http://", "https://"))`. Nilai bukan str ditolak handler dengan
/// `AttributeError` seperti upstream (bukan D-4), jadi tidak dihitung di sini.
pub fn attach_url(value: &Value) -> bool {
    pyval::truthy(value)
        && pyval::as_str(value).is_some_and(|s| {
            ["/files", "/private/files", "http://", "https://"]
                .iter()
                .any(|p| s.starts_with(p))
        })
}

/// Tag `<img ... src="data:...">` yang dicari `extract_images_from_html` (`utils.py` 255-312, regex
/// `<img[^>]*src\s*=\s*["'](?=data:)(.*?)["']`, sama dengan `crate::file::attach`). Lebih kasar dari jalur nyata: data
/// URL dengan base64 kosong (dibiarkan upstream) atau rusak (`#broken-image`, tanpa File) ikut dihitung.
static DATA_URL_IMG: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"<img[^>]*src[\s\x1c-\x1f]*=[\s\x1c-\x1f]*["']data:"#).ok()
});

/// Nilai Text Editor yang membuat `_extract_images_from_text_editor` meng-insert File (lihat [`DATA_URL_IMG`]). Regex
/// yang gagal dibangun dihitung "ya" (prasyarat lebih kasar, fail-closed).
pub fn text_editor_data_url(value: &Value) -> bool {
    pyval::as_str(value)
        .is_some_and(|s| !s.is_empty() && DATA_URL_IMG.as_ref().is_none_or(|re| re.is_match(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_url_seperti_extract_images_from_html() {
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
    fn url_lampiran_seperti_attach_files_to_document() {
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
