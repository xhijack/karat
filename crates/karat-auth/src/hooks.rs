//! Hook login dari manifest D-12 (FR-AUTH-1; docs/m2/auth.md 2.5): port `auth.py:LoginManager.run_trigger`
//! (`frappe.call(frappe.get_attr(method), login_manager=self)` per path, berurutan) dan `validate_auth_via_hooks`,
//! dengan implementasi Rust untuk path frappe:
//!
//! | Event | Path | Port |
//! | --- | --- | --- |
//! | `on_login` | `frappe.desk.doctype.note.note._get_unseen_notes` | [`unseen_notes`] |
//! | `on_session_creation` | `frappe.core.doctype.activity_log.feed.login_feed` | [`crate::feed::login_feed`] |
//! | | `frappe.core.doctype.user.user.notify_admin_access_to_system_manager` | no-op kecuali flag conf (email: S-AUTH-13) |
//! | | `frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup` | no-op kecuali setup otomatis (S-AUTH-13) |
//! | `on_logout` | `frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults` | [`clear_session_defaults`] |
//!
//! Path lain (app selain frappe) dijawab D-4 (STUB S-AUTH-14). frappe dan karat_fixtures tidak punya
//! `before_login` maupun `auth_hooks`.

use crate::session;
use karat_core::{Ctx, FrappeResult, Value};
use serde_json::{Map, Value as Json};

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
            notify_admin_access_to_system_manager(ctx, lm_user)
        }
        "frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup" => {
            complete_prefilled_setup(ctx).await
        }
        "frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults" => {
            clear_session_defaults(ctx).await
        }
        // STUB S-AUTH-14: hook login dari app lain belum punya port Rust (SDK app Rust, M6).
        other => Err(ctx.not_implemented(format!("hook login {other}"))),
    }
}

/// Prapemeriksaan D-4 [`run_trigger`] tanpa efek samping (K-M5-63 b, K-M5-70; aturan ADR 0003 "D-4 sebelum commit
/// tengah"): path tanpa port Rust (STUB S-AUTH-14) dan syarat D-4 path frappe yang di-port
/// (`notify_admin_access_to_system_manager`, `complete_prefilled_setup`; S-AUTH-13) serta pagar insert Activity Log
/// `login_feed` (S-DOC-08, K-M5-75; [`crate::feed::login_feed_d4_precheck`]) dengan pesan yang sama dengan jalur
/// nyata. Dipanggil sebelum commit pertama oleh pemanggil yang menjalankan hook ini sesudah commit tengah
/// (`login_as` sesudah `_update_password`, `on_session_creation` sesudah commit `Session.start`).
pub async fn trigger_d4_precheck(ctx: &mut Ctx, event: &str, lm_user: &str) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let paths: Vec<String> = hooks.strs(event).into_iter().map(str::to_owned).collect();
    for path in paths {
        match path.as_str() {
            "frappe.desk.doctype.note.note._get_unseen_notes"
            | "frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults" =>
                {}
            // K-M5-75: pagar insert Activity Log (S-DOC-08) di urutan hook yang sama dengan jalur nyata.
            "frappe.core.doctype.activity_log.feed.login_feed" => {
                crate::feed::login_feed_d4_precheck(ctx, lm_user).await?;
            }
            "frappe.core.doctype.user.user.notify_admin_access_to_system_manager" => {
                notify_admin_access_to_system_manager(ctx, lm_user)?;
            }
            "frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup" => {
                complete_prefilled_setup(ctx).await?;
            }
            // STUB S-AUTH-14: sama dengan [`call`].
            other => return Err(ctx.not_implemented(format!("hook login {other}"))),
        }
    }
    Ok(())
}

/// `auth.py:validate_auth_via_hooks`: `frappe.get_attr(auth_hook)()` per path `auth_hooks`.
pub async fn validate_auth_via_hooks(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(path) = hooks.strs("auth_hooks").first() {
        // STUB S-AUTH-14: auth_hooks app lain belum punya port Rust.
        return Err(ctx.not_implemented(format!("auth_hooks {path}")));
    }
    Ok(())
}

/// `note.py:_get_unseen_notes`: Note `notify_on_login` yang belum kedaluwarsa dan belum dilihat
/// `frappe.session.user`, disimpan ke `unseen_notes::<frappe.session.user>` tanpa TTL. Saat login hook ini jalan
/// sebelum sesi dibuat (user sesi masih Guest), saat logout untuk user yang keluar (docs/m2/auth.md jebakan 4).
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

/// `user.py:notify_admin_access_to_system_manager`: email ke System Manager saat Administrator login bila
/// `conf.notify_admin_access_to_system_manager`; selain itu no-op.
fn notify_admin_access_to_system_manager(ctx: &mut Ctx, lm_user: &str) -> FrappeResult<()> {
    if lm_user == "Administrator"
        && ctx
            .site
            .config
            .truthy("notify_admin_access_to_system_manager")
    {
        // STUB S-AUTH-13: frappe.sendmail ke System Manager (email, M6).
        return Err(ctx.not_implemented("notify_admin_access_to_system_manager (email)"));
    }
    Ok(())
}

/// `setup_wizard.py:complete_prefilled_setup`: no-op bila `get_prefilled_setup_args()` None. Cek hook
/// `setup_wizard_auto_complete` didahulukan (tanpa efek samping, hasil sama); bila ada dan setup belum selesai,
/// setup otomatis belum di-port.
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
    // STUB S-AUTH-13: complete_app_setup dari region tersimpan (setup wizard, M5).
    Err(ctx.not_implemented("complete_prefilled_setup (setup_wizard_auto_complete)"))
}

/// `frappe.is_setup_complete()`: semua `Installed Application` frappe/erpnext `is_setup_complete`.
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

/// `session_default_settings.py:clear_session_defaults`: untuk setiap baris Session Default (urutan `idx`),
/// `frappe.defaults.clear_user_default(frappe.scrub(ref_doctype))` untuk `frappe.session.user`.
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
                return Err(karat_core::FrappeError::new(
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

/// `frappe.scrub(txt)`: spasi dan `-` menjadi `_`, huruf kecil.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `defaults.py:clear_default(key, parent=user)`: cache defaults, `DELETE FROM tabDefaultValue` dengan filter yang
/// truthy (`key` kosong berarti semua default user itu terhapus, seperti upstream), lalu `clear_cache(user=parent)`.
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
            return Err(karat_core::FrappeError::new(
                karat_core::ExcType::Exception,
                "[clear_default] No key specified.",
            ));
        }
    }
    // Cache defaults Redis (M3-D14) miss dibaca lewat koneksi lepas yang belum melihat DELETE di atas: sisa request
    // membaca default/permission di transaksinya dan tidak mengisi ulang Redis dengan baris yang sudah dihapus.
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
    fn scrub_seperti_frappe() {
        assert_eq!(scrub("Sales Order"), "sales_order");
        assert_eq!(scrub("KT-Simple Doc"), "kt_simple_doc");
        assert_eq!(scrub(""), "");
    }
}
