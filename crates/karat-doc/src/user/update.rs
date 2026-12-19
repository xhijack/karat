//! Hook sesudah simpan User: `after_insert` (228-231), `on_update` (341-380), `send_password_notification` (492-521),
//! `set_new_password` (407-443), `_reset_password` (528-544), dan `send_welcome_mail_to_user`/`send_login_mail`
//! (565-638) sampai titik `frappe.sendmail` (`frappe/core/doctype/user/user.py`).
//!
//! Email: tanpa Email Account keluar (oracle tidak punya) `frappe.sendmail(..., send_now)` melempar
//! `OutgoingEmailError` di `get_outgoing_email_account`; `send_password_notification` menangkapnya (alert "Please
//! setup default outgoing Email Account...", Error Log "Unable to send new password notification" dengan isi `error`
//! gaya Karat, perluasan DEV-37). Email Account keluar ada -> D-4 (STUB S-AUTH-13, Email Queue M6).

use super::{EMAIL_SENT_KEY, NEW_PASSWORD_KEY, doc_name, is_standard_user, save_flags};
use crate::{DocState, pyval};
use karat_core::jobs::EnqueueRequest;
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};

/// Field User yang dibaca job `create_contact`.
pub const CONTACT_FIELDS: [&str; 7] = [
    "name",
    "email",
    "first_name",
    "last_name",
    "gender",
    "phone",
    "mobile_no",
];

/// Kunci `frappe.cache` daftar user mention (`desk/search.py:get_names_for_mentions` 570; G3C-3, K-M5-50).
pub const USERS_FOR_MENTIONS_KEY: &str = "users_for_mentions";

/// Path job `frappe.core.doctype.user.user.create_contact`.
pub const CREATE_CONTACT: &str = "frappe.core.doctype.user.user.create_contact";

/// Pesan `EmailAccount.find_outgoing(_raise_error=True)` tanpa akun keluar (dan alert pengganti
/// `send_password_notification`).
pub const NO_OUTGOING_MSG: &str =
    "Please setup default outgoing Email Account from Settings > Email Account";

/// `after_insert`: `create_notification_settings(self.name)`, `frappe.cache.delete_key("users_for_mentions")` dan
/// `delete_key("enabled_users")`.
pub async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    crate::notification_settings::create_notification_settings(ctx, &name).await?;
    delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY, "enabled_users"]).await
}

/// `frappe.cache.delete_key(k)` untuk kunci site (Redis tidak terjangkau: galat diteruskan seperti cache lain),
/// diulang sesudah commit dan sesudah rollback (M5-D11 a; G3C-3, K-M5-50): `users_for_mentions` dibaca ulang dan
/// disimpan tanpa TTL oleh `get_names_for_mentions` (`karat-desk` `search/mentions.rs`), jadi pengisi proses lain di
/// antara pembuangan ini dan commit tidak boleh meninggalkan daftar lama.
async fn delete_keys(ctx: &mut Ctx, keys: &[&str]) -> FrappeResult<()> {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    ctx.site
        .cache
        .delete(keys)
        .await
        .map_err(FrappeError::from)?;
    let inv = Invalidate::Keys(keys.iter().map(|k| (*k).to_owned()).collect());
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
    Ok(())
}

/// Awalan kunci cache info User B7 (`karat_auth::user`, padanan `document_cache::User::<name>`); dicocokkan dengan
/// uji `kunci_cache_info_user_sama_dengan_karat_auth`.
const USER_INFO_CACHE_PREFIX: &str = "karat:user_info:v1::";

/// `Document.clear_cache()` untuk User (`model/document.py:clear_document_cache`, dijalankan
/// `run_post_save_methods`): cache info User B7 dibuang sekarang dan diulang sesudah commit dan sesudah rollback
/// (`clear_in_redis` didaftarkan ke `after_commit`/`after_rollback`).
async fn clear_document_cache(ctx: &mut Ctx, name: &str) {
    use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
    karat_auth::user::clear_user_info_cache(&ctx.site.cache, Some(name)).await;
    let inv = Invalidate::Keys(vec![format!("{USER_INFO_CACHE_PREFIX}{name}")]);
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

/// `User.on_update` (341-380), urutan upstream.
pub async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    share_with_self(ctx, &name).await?;
    // `clear_notifications(user=self.name)` + `frappe.clear_cache(user=self.name)`: `clear_user_cache` memuat
    // keduanya dan mengulanginya sesudah commit/rollback (M5-D11 a).
    karat_auth::session::clear_user_cache(ctx, &name).await?;
    clear_document_cache(ctx, &name).await;
    let new_password = st
        .doc
        .get(NEW_PASSWORD_KEY)
        .cloned()
        .filter(pyval::truthy)
        .map(|v| pyval::cstr(&v));
    send_password_notification(ctx, st, new_password.as_deref()).await?;
    st.doc.set(NEW_PASSWORD_KEY, Value::Null);
    enqueue_create_contact(ctx, st).await?;

    if let Some(tz) = st.doc.get("time_zone").cloned().filter(pyval::truthy) {
        crate::defaults::set_default(ctx, "time_zone", &tz, &name, None).await?;
    }
    if st.has_value_changed("language") {
        set_locale_defaults(ctx, st, &name).await?;
    }
    if st.has_value_changed("enabled") {
        delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY, "enabled_users"]).await?;
    } else if st.has_value_changed("allowed_in_mentions") || st.has_value_changed("user_type") {
        delete_keys(ctx, &[USERS_FOR_MENTIONS_KEY]).await?;
    }
    if st.has_value_changed("user_type") {
        karat_auth::session::clear_sessions(ctx, &name, false, true).await?;
    }
    ensure_active_sessions(ctx, st).await
}

/// `cached_property active_sessions` (160-195) untuk dokumen yang tidak dimuat lewat `get_doc` (insert atau `save`
/// dari dict): upstream menghitungnya saat pertama dibaca, yaitu `as_dict()` respons sesudah `on_update`; Karat
/// menghitungnya di akhir `on_update` dengan penyedia [`crate::virtuals`] yang sama seperti `load::get_doc_by`
/// (sesudah `clear_sessions` di atas, jadi hasilnya sama). Dokumen yang dimuat sudah membawa barisnya.
async fn ensure_active_sessions(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    const FIELD: &str = "active_sessions";
    if st.doc.children.contains_key(FIELD) {
        return Ok(());
    }
    let Some(provider) = crate::virtuals::registry().get_child(super::DOCTYPE, FIELD) else {
        return Ok(());
    };
    let meta = st.metas.parent.clone();
    let Some(child_doctype) = meta
        .table_fields(true)
        .into_iter()
        .find(|df| df.fieldname() == Some(FIELD))
        .and_then(|df| df.options().map(str::to_owned))
    else {
        return Ok(());
    };
    let child_meta = st.metas.meta_of(&child_doctype)?.clone();
    let parent_value = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let rows = provider(ctx, &st.doc).await?;
    let mut children = Vec::with_capacity(rows.len());
    for mut child in rows {
        child.doctype.clone_from(&child_doctype);
        crate::load::init_valid_columns(&mut child, &child_meta);
        crate::child::adopt(&mut child, parent_value.clone(), &meta.name, FIELD)?;
        crate::child::push_row(&mut children, child);
    }
    st.doc.children.insert(FIELD.to_owned(), children);
    Ok(())
}

/// `share_with_self` (484-490): bukan `STANDARD_USERS` -> `frappe.share.add_docshare(doctype, name, name, write=1,
/// share=1, flags={"ignore_share_permission": True})`.
async fn share_with_self(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    if is_standard_user(name) {
        return Ok(());
    }
    crate::share::add_docshare(
        ctx,
        super::DOCTYPE,
        name,
        Some(name),
        crate::share::DocShareArgs {
            read: true,
            write: true,
            share: true,
            ..crate::share::DocShareArgs::default()
        },
        true,
    )
    .await?;
    Ok(())
}

/// `has_value_changed("language")`: Language terisi -> `set_default` per user untuk `date_format`, `time_format`,
/// `number_format`, `first_day_of_the_week` yang truthy di dokumen Language; kosong -> `clear_default(key,
/// parent=name)`.
async fn set_locale_defaults(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<()> {
    const KEYS: [&str; 4] = [
        "date_format",
        "time_format",
        "number_format",
        "first_day_of_the_week",
    ];
    match st.doc.get("language").cloned().filter(pyval::truthy) {
        Some(lang) => {
            let Some(loaded) = crate::load::get_doc_by(ctx, "Language", &lang, false).await? else {
                return Err(crate::load::not_found(ctx, "Language", &pyval::cstr(&lang)));
            };
            for key in KEYS {
                if let Some(v) = loaded.doc.get(key).cloned().filter(pyval::truthy) {
                    crate::defaults::set_default(ctx, key, &v, name, None).await?;
                }
            }
        }
        None => {
            for key in KEYS {
                crate::defaults::clear_default(
                    ctx,
                    crate::defaults::ClearDefault {
                        key: Some(key),
                        parent: Some(name),
                        ..crate::defaults::ClearDefault::default()
                    },
                )
                .await?;
            }
        }
    }
    Ok(())
}

/// `frappe.enqueue("frappe.core.doctype.user.user.create_contact", user=self, ignore_mandatory=True, now=False,
/// enqueue_after_commit=True)` (antrean `default`). Objek dokumen RQ di-pickle; Karat mengirim field yang dibaca
/// `create_contact` (`user.py` 1626-1700: `name`, `email`, `first_name`, `last_name`, `gender`, `phone`,
/// `mobile_no`), bukan `as_dict()`: User baru dari dict belum menghitung child virtual `active_sessions`, dan `as_dict`
/// dokumen seperti itu D-4 (baris registri S-DOC-16).
async fn enqueue_create_contact(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let mut user = Map::new();
    for f in CONTACT_FIELDS {
        let v = st.doc.get(f).cloned().unwrap_or(Value::Null);
        user.insert(f.to_owned(), v.to_json());
    }
    let mut req = EnqueueRequest::new(CREATE_CONTACT);
    req.enqueue_after_commit = true;
    let mut kwargs = Map::new();
    kwargs.insert("user".into(), Json::Object(user));
    kwargs.insert("ignore_mandatory".into(), Json::Bool(true));
    req.kwargs = kwargs;
    ctx.enqueue(req).await?;
    Ok(())
}

/// `send_password_notification(new_password)` (492-521). `OutgoingEmailError` dari jalur email ditangkap:
/// `clear_last_message()`, alert, `self.log_error("Unable to send new password notification")`.
async fn send_password_notification(
    ctx: &mut Ctx,
    st: &mut DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let res = send_password_notification_inner(ctx, st, new_password).await;
    match res {
        Err(e) if e.exc == ExcType::OutgoingEmailError => {
            // `frappe.clear_last_message()` membuang msgprint `frappe.throw` dari `find_outgoing`; galat Karat di
            // bawah tidak pernah menaruh pesan itu, jadi pesan lain tidak disentuh.
            ctx.msgprint(MsgPrint::new(NO_OUTGOING_MSG).alert())?;
            let name = doc_name(st);
            crate::error_log::log_error_with(
                ctx,
                crate::error_log::LogErrorArgs {
                    title: Some("Unable to send new password notification"),
                    reference_doctype: Some(super::DOCTYPE),
                    reference_name: Some(&name),
                    exc: Some(&e),
                    ..crate::error_log::LogErrorArgs::default()
                },
            )
            .await?;
            Ok(())
        }
        other => other,
    }
}

async fn send_password_notification_inner(
    ctx: &mut Ctx,
    st: &mut DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let name = doc_name(st);
    if !st.flags.in_insert {
        return set_new_password(ctx, st, new_password).await;
    }
    if is_standard_user(&name) {
        return Ok(());
    }
    let flags = save_flags(ctx);
    let send = st.doc.get("send_welcome_email").map_or(0, crate::num::cint) != 0;
    let welcome = !flags.no_welcome_mail && send && !crate::dispatch::doc_flag(st, EMAIL_SENT_KEY);
    if let Some(pwd) = new_password {
        // K-M5-52: D-4 email selamat datang diperiksa sebelum `_update_password` (commit tengah `clear_sessions` bila
        // tabSessions masih memuat sesi bernama user ini).
        if welcome {
            welcome_mail_d4(ctx, st).await?;
        }
        let logout_all = st.doc.get("logout_all_sessions").is_some_and(pyval::truthy);
        karat_auth::password::update_password(ctx, &name, pwd, logout_all).await?;
    }
    if welcome {
        send_welcome_mail_to_user(ctx, st).await?;
        st.doc.set(EMAIL_SENT_KEY, Value::Int(1));
        if ctx.user != "Guest" {
            ctx.msgprint(MsgPrint::new("Welcome email sent"))?;
        }
    }
    Ok(())
}

/// `set_new_password(new_password)` (407-443): password baru pada update -> `_update_password(...,
/// logout_all_sessions=self.logout_all_sessions)`; pengubah orang lain -> `enqueue_create_notification` Alert
/// "Your password was changed by {fullname}"; Email Account keluar ada -> email "Security Alert" (D-4).
async fn set_new_password(
    ctx: &mut Ctx,
    st: &DocState,
    new_password: Option<&str>,
) -> FrappeResult<()> {
    let Some(pwd) = new_password else {
        return Ok(());
    };
    if st.flags.in_insert {
        return Ok(());
    }
    let name = doc_name(st);
    // G3B-2 (K-M5-52): syarat D-4 Security Alert sudah ditolak di `User.validate` sebelum commit tengah pertama;
    // diulang di sini sebelum `_update_password` (commit tengah `clear_sessions`) untuk jalur yang tidak lewat
    // `validate`.
    security_alert_d4(ctx, st, pwd).await?;
    let logout_all = st.doc.get("logout_all_sessions").is_some_and(pyval::truthy);
    karat_auth::password::update_password(ctx, &name, pwd, logout_all).await?;
    if ctx.user != name {
        let session_user = ctx.user.clone();
        let fullname = crate::share::fullname(ctx, Some(&session_user)).await?;
        let doc = json!({
            "type": "Alert",
            "document_type": "User",
            "document_name": name,
            "from_user": session_user,
            "subject": format!("Your password was changed by {fullname}"),
        });
        crate::collab::notification::enqueue_create_notification(
            ctx,
            std::slice::from_ref(&name),
            &doc,
        )
        .await?;
    }
    Ok(())
}

/// Syarat D-4 email "Security Alert: Your password has been changed." `set_new_password` (407-443): password baru
/// pada update (bukan `in_insert`) dan Email Account keluar (`default_outgoing=1, awaiting_password=0`) ada.
/// G3B-2 (K-M5-52, aturan umum ADR 0003: D-4 di jalur bercommit tengah diperiksa sebelum commit pertama): dipanggil
/// `User.validate` sebelum `check_enable_disable` (commit tengah `logout_user`) dan `set_new_password` sebelum
/// `_update_password` (commit tengah `clear_sessions`), sehingga 501 tidak pernah menyusul sandi yang sudah berganti
/// atau sesi yang sudah terhapus.
pub async fn security_alert_d4(
    ctx: &mut Ctx,
    st: &DocState,
    new_password: &str,
) -> FrappeResult<()> {
    if new_password.is_empty() || st.flags.in_insert {
        return Ok(());
    }
    if outgoing_email_account_exists(ctx).await? {
        // STUB S-AUTH-13: email "Security Alert: Your password has been changed." bila Email Account keluar
        // (`default_outgoing=1, awaiting_password=0`) ada (Email Queue M6).
        return Err(FrappeError::not_implemented(
            "email Security Alert password diganti (Email Account keluar)",
        ));
    }
    Ok(())
}

/// `frappe.db.exists("Email Account", {"default_outgoing": 1, "awaiting_password": 0})`.
pub async fn outgoing_email_account_exists(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabEmail Account` WHERE `default_outgoing` = 1 AND `awaiting_password` = 0 LIMIT 1",
        &[],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `_reset_password(send_email=False)` (528-544): `key = frappe.generate_hash()` (56 karakter), `db_set(
/// "reset_password_key", sha256_hash(key))`, `db_set("last_reset_password_key_generated_on", now_datetime())`;
/// mengembalikan tautan `/update-password?key=<key>` absolut (`get_url(..., allow_header_override=False)`).
pub async fn reset_password(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<String> {
    let key = karat_core::random::generate_hash(56).map_err(FrappeError::internal)?;
    let hashed = karat_auth::session::hash_sid(&key);
    crate::lifecycle::db_set(
        ctx,
        st,
        &[("reset_password_key", Value::Str(hashed))],
        crate::lifecycle::DbSetOpts::default(),
    )
    .await?;
    let now = ctx.now()?;
    crate::lifecycle::db_set(
        ctx,
        st,
        &[("last_reset_password_key_generated_on", Value::Datetime(now))],
        crate::lifecycle::DbSetOpts::default(),
    )
    .await?;
    Ok(karat_core::urls::get_url(
        ctx,
        Some(&format!("/update-password?key={key}")),
    ))
}

/// `send_welcome_mail_to_user` (565-593): `_reset_password()` lebih dulu (kunci tertulis walau email gagal), lalu
/// `send_login_mail`: `enabled` 0 -> keluar tanpa email; `welcome_email_template` (Email Template, M6) -> D-4; Email
/// Account keluar ada -> D-4 (Email Queue M6); selain itu `frappe.sendmail(..., delayed=None)` = kirim sekarang ->
/// `OutgoingEmailError`.
async fn send_welcome_mail_to_user(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    reset_password(ctx, st).await?;
    if !st.doc.get("enabled").is_some_and(pyval::truthy) {
        return Ok(());
    }
    welcome_mail_d4(ctx, st).await?;
    Err(FrappeError::new(
        ExcType::OutgoingEmailError,
        NO_OUTGOING_MSG,
    ))
}

/// Syarat D-4 `send_login_mail` email selamat datang (User aktif): `welcome_email_template` (Email Template, M6) atau
/// Email Account keluar (Email Queue M6).
async fn welcome_mail_d4(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.doc.get("enabled").is_some_and(pyval::truthy) {
        return Ok(());
    }
    if ctx
        .system_settings
        .get_str("welcome_email_template")
        .is_some_and(|t| !t.is_empty())
    {
        // STUB S-AUTH-13: Email Template kustom email selamat datang (`welcome_email_template`, M6).
        return Err(FrappeError::not_implemented(
            "email selamat datang dengan welcome_email_template",
        ));
    }
    if crate::notification_log::has_outgoing_email_account(ctx).await? {
        // STUB S-AUTH-13: email selamat datang bila Email Account keluar ada (`frappe.sendmail` send_now, Email
        // Queue M6).
        return Err(FrappeError::not_implemented(
            "email selamat datang (Email Account keluar)",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kunci cache info User yang diulang sesudah commit/rollback sama dengan kunci `karat_auth::user`.
    #[tokio::test]
    async fn kunci_cache_info_user_sama_dengan_karat_auth() {
        let cache = karat_core::cache::SiteCache::memory("karat_test_s17_key");
        let key = format!("{USER_INFO_CACHE_PREFIX}u@example.com");
        cache.set(&key, &json!({"x": 1}), None).await.unwrap();
        karat_auth::user::clear_user_info_cache(&cache, Some("u@example.com")).await;
        assert_eq!(cache.get::<Json>(&key).await.unwrap(), None);
    }
}
