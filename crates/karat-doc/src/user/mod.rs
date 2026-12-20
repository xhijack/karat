//! Controller User `Ported` (M5 S17, FR-DESK-9, M5-D12; ADR 0004 varian D+): `frappe/core/doctype/user/user.py`
//! (kelas `User`, v16.63.1).
//!
//! - `__setup__` (197-199): [`DocController::init`] memasang `flags.ignore_save_passwords = ["new_password"]`
//!   (`validate.rs:save_passwords_doc` melewati `new_password`; `api_secret` tetap dienkripsi ke `__Auth`).
//! - Hook insert/simpan di [`validate`] (`before_naming`, `autoname`, `before_insert`, `validate`) dan [`update`]
//!   (`after_insert`, `on_update`, `send_password_notification`, `set_new_password`, `_reset_password`).
//! - `db_insert` override (892-910): [`DocController::db_insert`] dengan savepoint `user_username` dan 5 percobaan bila
//!   username diturunkan dari `first_name`.
//! - `onload` (214-222): `__onload.all_modules` bila user sesi punya hak tulis permlevel field `block_modules`.
//! - `get_permission_log_options` (1053-1054): Permission Log untuk `role_profile_name`, `roles`, `module_profile`,
//!   `block_modules`.
//! - Method kelas `populate_role_profile_roles` (287-302) dan metode `add_roles`/`remove_roles` (826-838, dipakai
//!   `bulk_add_roles`/`bulk_remove_roles`, [`roles`]).
//! - `on_trash` (640-721): hapus User menyeret DocType M6/M7 (Event, OAuth, Token Cache, Workflow Action, List Filter,
//!   Custom Sidebar, Dock, Note, User Invitation) dan antrean RQ `long`; D-4 (STUB S-DOC-21, U4 a) sesudah pemeriksaan
//!   `STANDARD_USERS`, sebelum efek samping apa pun.
//! - Rename (`before_rename`, `after_rename`) tidak diklaim: D-4 lewat dispatcher (rename M7).
//!
//! Karena `__setup__` tidak kosong, manifest menganggap semua event ber-hook (varian D+); controller ini mengklaim semua
//! event kecuali rename, dan event yang tidak didefinisikan kelas `User` tidak melakukan apa pun (pola File, M4-D18).
//!
//! State antarhook dokumen: `self.__new_password` disimpan di key privat `_User__new_password` (nama atribut Python
//! hasil name mangling; key di luar meta tidak pernah masuk `get_valid_dict`/`as_dict`, sama seperti atribut upstream
//! yang juga bisa diisi `Document.update` klien), `flags.username_from_first_name` dan `flags.email_sent` di key privat
//! bergaya `__karat_*`. Flag yang menyangkut keamanan (`flags.ignore_password_policy`, `flags.no_welcome_mail`,
//! `flags.skip_email_from_name`) hanya bisa dipasang kode lewat [`UserSaveFlags`] di `ctx.ext`, tidak pernah dari
//! klien.

#[cfg(test)]
mod db_tests;
pub mod roles;
pub mod side_writes;
pub mod update;
pub mod validate;

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::perm_log::PermLogOptions;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "User";

/// `frappe.STANDARD_USERS`.
pub const STANDARD_USERS: [&str; 2] = ["Guest", "Administrator"];

/// Key privat `self.__new_password` (`_User__new_password`).
pub const NEW_PASSWORD_KEY: &str = "_User__new_password";

/// Key privat `self.flags.username_from_first_name`.
pub const USERNAME_FROM_FIRST_NAME_KEY: &str = "__karat_username_from_first_name";

/// Key privat `self.flags.email_sent`.
pub const EMAIL_SENT_KEY: &str = "__karat_email_sent";

/// Semua event kecuali rename (lihat dokumentasi modul).
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::BeforeNaming,
    Event::Autoname,
    Event::BeforeValidate,
    Event::Validate,
    Event::BeforeSave,
    Event::BeforeSubmit,
    Event::BeforeCancel,
    Event::BeforeUpdateAfterSubmit,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnSubmit,
    Event::OnCancel,
    Event::OnUpdateAfterSubmit,
    Event::OnChange,
    Event::OnTrash,
    Event::AfterDelete,
    Event::BeforeDiscard,
    Event::OnDiscard,
    Event::BeforeChange,
    Event::Onload,
];

/// Method kelas `@frappe.whitelist()` yang di-port (`run_doc_method`).
pub const METHODS: &[(&str, DocMethod)] = &[(
    "populate_role_profile_roles",
    populate_role_profile_roles_method,
)];

/// Flag simpan User yang hanya dipasang kode Rust (padanan `user.flags.ignore_password_policy`,
/// `user.flags.no_welcome_mail`, `user.flags.skip_email_from_name` di upstream), disimpan di `ctx.ext` selama satu
/// panggilan simpan lewat [`with_save_flags`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserSaveFlags {
    pub ignore_password_policy: bool,
    pub no_welcome_mail: bool,
    pub skip_email_from_name: bool,
}

/// Flag simpan User yang aktif (bawaan semua `false`).
pub fn save_flags(ctx: &Ctx) -> UserSaveFlags {
    ctx.ext.get::<UserSaveFlags>().copied().unwrap_or_default()
}

/// Simpan (`insert` bila baru, selain itu `save`) dokumen User dengan [`UserSaveFlags`] terpasang, lalu kembalikan
/// flag sebelumnya (juga saat galat).
pub async fn with_save_flags(
    ctx: &mut Ctx,
    st: &mut DocState,
    flags: UserSaveFlags,
) -> FrappeResult<()> {
    let prev = ctx.ext.insert(flags);
    let res = if st.is_new() {
        Box::pin(crate::lifecycle::insert(ctx, st)).await
    } else {
        Box::pin(crate::lifecycle::save(ctx, st)).await
    };
    match prev {
        Some(p) => {
            ctx.ext.insert(p);
        }
        None => {
            ctx.ext.remove::<UserSaveFlags>();
        }
    }
    res
}

/// Controller User.
#[derive(Debug, Default, Clone, Copy)]
pub struct UserController;

/// Daftarkan User `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(UserController));
}

/// `self.get(field)` sebagai teks (`None` bila None atau bukan str).
pub(crate) fn doc_str(st: &DocState, field: &str) -> Option<String> {
    match st.doc.get(field) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Json(Json::String(s))) => Some(s.clone()),
        _ => None,
    }
}

/// `self.name` sebagai teks (kosong bila None).
pub(crate) fn doc_name(st: &DocState) -> String {
    st.doc
        .get("name")
        .map(crate::pyval::cstr)
        .unwrap_or_default()
}

/// `self.name in STANDARD_USERS`.
pub(crate) fn is_standard_user(name: &str) -> bool {
    STANDARD_USERS.contains(&name)
}

/// Nilai baris child `field` sebagai teks (None bila None/bukan str).
pub(crate) fn row_str(row: &karat_core::Document, field: &str) -> Option<String> {
    match row.get(field) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Json(Json::String(s))) => Some(s.clone()),
        _ => None,
    }
}

impl DocController for UserController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    /// `__setup__`: `self.flags.ignore_save_passwords = ["new_password"]`.
    fn init(&self, st: &mut DocState) {
        st.flags.ignore_save_passwords =
            crate::flags::IgnoreSavePasswords::Fields(vec!["new_password".to_owned()]);
    }

    /// `get_permission_log_options`: `{"fields": ("role_profile_name", "roles", "module_profile", "block_modules")}`.
    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        Some(PermLogOptions {
            for_doctype: None,
            for_document: None,
            fields: Some(&[
                "role_profile_name",
                "roles",
                "module_profile",
                "block_modules",
            ]),
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeNaming => validate::before_naming(st),
                Event::Autoname => validate::autoname(st)?,
                Event::BeforeInsert => validate::before_insert(ctx, st).await?,
                Event::Validate => validate::validate(ctx, st).await?,
                Event::AfterInsert => update::after_insert(ctx, st).await?,
                Event::OnUpdate => update::on_update(ctx, st).await?,
                Event::Onload => onload(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                Event::BeforeRename | Event::AfterRename => {
                    return Err(FrappeError::internal(format!(
                        "UserController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
                // Tanpa badan di kelas `User` (hanya `__setup__`, varian D+).
                _ => {}
            }
            Ok(None)
        })
    }

    /// `User.db_insert(ignore_if_duplicate)` (892-910): tanpa `flags.username_from_first_name` sama dengan
    /// `Document.db_insert`; selain itu sampai 5 percobaan dengan savepoint `user_username`: `UniqueValidationError`
    /// yang `str(e.args[-1])`-nya memuat `username` (bukan percobaan terakhir) -> rollback ke savepoint, pesan baru
    /// dibuang (`del frappe.message_log[messages:]`), username dinaikkan (`base-1`, `base-2`, ...).
    fn db_insert<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ignore_if_duplicate: bool,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            let meta = st.metas.parent.clone();
            if !crate::dispatch::doc_flag(st, USERNAME_FROM_FIRST_NAME_KEY) {
                return crate::db::db_insert_opts(ctx, &mut st.doc, &meta, ignore_if_duplicate)
                    .await;
            }
            for attempt in 0..5 {
                let messages = ctx.message_log.len();
                ctx.db
                    .savepoint("user_username")
                    .await
                    .map_err(FrappeError::from)?;
                match crate::db::db_insert_opts(ctx, &mut st.doc, &meta, ignore_if_duplicate).await
                {
                    Ok(()) => {
                        ctx.db
                            .release_savepoint("user_username")
                            .await
                            .map_err(FrappeError::from)?;
                        return Ok(());
                    }
                    Err(e) => {
                        if attempt == 4
                            || e.exc != karat_core::ExcType::UniqueValidationError
                            || !integrity_part_mentions_username(&e.message)
                        {
                            return Err(e);
                        }
                        ctx.db
                            .rollback_to("user_username")
                            .await
                            .map_err(FrappeError::from)?;
                        ctx.message_log.truncate(messages);
                        let username = doc_str(st, "username").unwrap_or_default();
                        st.doc.set("username", Value::Str(next_username(&username)));
                    }
                }
            }
            Ok(())
        })
    }
}

/// `"username" in str(e.args[-1])`: argumen terakhir `UniqueValidationError(doctype, name, e)` adalah
/// `IntegrityError(errno, pesan)`; pesan galat Karat adalah repr tuple ketiganya (`db.rs:exc_args`), jadi pencarian
/// dibatasi ke bagian `IntegrityError(...)` supaya nama dokumen yang memuat "username" tidak ikut dihitung.
fn integrity_part_mentions_username(message: &str) -> bool {
    message
        .find("IntegrityError(")
        .is_some_and(|i| message[i..].contains("username"))
}

/// `base, sep, number = self.username.rpartition("-")`; `f"{base}-{int(number) + 1}" if sep else
/// f"{self.username}-1"`. `int(number)` yang gagal (`ValueError`) tidak mungkin di jalur ini karena username dari
/// `free_username` selalu `base` atau `base-<angka>`; bila terjadi, Karat memakai cabang tanpa angka.
pub fn next_username(username: &str) -> String {
    match username.rsplit_once('-') {
        Some((base, number)) => match karat_core::pystr::py_int_str(number) {
            Some(n) => format!("{base}-{}", n.saturating_add(1)),
            None => format!("{username}-1"),
        },
        None => format!("{username}-1"),
    }
}

/// `User.onload` (214-222): bila `has_permlevel_access_to("block_modules", permission_type="write")`,
/// `set_onload("all_modules", get_blockable_module_names(blocked=[d.module for d in self.block_modules]))`.
async fn onload(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    let permlevel = meta
        .get_field("block_modules")
        .map(|df| df.get_int("permlevel"))
        .unwrap_or(0);
    let access = karat_perm::fields::doc_permlevel_access(ctx, &st.doc, &meta, "write").await?;
    if !access.contains(&Some(permlevel)) {
        return Ok(());
    }
    let blocked: Vec<String> = st
        .doc
        .children
        .get("block_modules")
        .map(|rows| {
            rows.iter()
                .map(|r| r.get("module").map(crate::pyval::cstr).unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    let modules = get_blockable_module_names(ctx, &blocked).await?;
    set_onload(
        st,
        "all_modules",
        Json::Array(modules.into_iter().map(Json::String).collect()),
    );
    Ok(())
}

/// `Document.set_onload(key, value)`: `__onload[key] = value`.
pub(crate) fn set_onload(st: &mut DocState, key: &str, value: Json) {
    let mut onload = match st.doc.get("__onload") {
        Some(Value::Json(Json::Object(m))) => m.clone(),
        _ => Map::new(),
    };
    onload.insert(key.to_owned(), value);
    st.doc.set("__onload", Value::Json(Json::Object(onload)));
}

/// `utils/modules.py:get_blockable_module_names(blocked)` (135-144): `set(blocked)` ditambah `module_name`
/// `get_modules_from_all_apps()` dan Module Def `custom=1`, lalu `sorted` (urutan titik kode, sama dengan urutan byte
/// UTF-8).
pub async fn get_blockable_module_names(
    ctx: &mut Ctx,
    blocked: &[String],
) -> FrappeResult<Vec<String>> {
    let mut names: std::collections::BTreeSet<String> = blocked.iter().cloned().collect();
    for m in karat_perm::hooks::desk::modules_from_all_apps(ctx).await? {
        names.insert(m.module_name);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabModule Def` WHERE `custom` = 1",
        &[],
    )
    .await?;
    for r in rows {
        if let Some(v) = r.get("name") {
            names.insert(crate::pyval::cstr(v));
        }
    }
    Ok(names.into_iter().collect())
}

/// `User.on_trash` (640-721): `frappe.clear_cache(user=self.name)`, `STANDARD_USERS` -> `User {0} cannot be deleted`,
/// lalu D-4 sebelum efek samping lain (logout dengan commit per sesi, hapus ToDo/Event/DocShare/OAuth/List Filter,
/// Custom Sidebar/Dock/Note/User Invitation, antrean RQ `long` di `validate_no_pending_owner_sweep`).
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    karat_auth::session::clear_user_cache(ctx, &name).await?;
    if is_standard_user(&name) {
        return Err(ctx.throw(
            karat_core::ExcType::ValidationError,
            format!("User {name} cannot be deleted"),
        ));
    }
    // STUB S-DOC-21: hapus User (`User.on_trash`) menyeret DocType M6/M7 dan antrean RQ `long` (U4 a,
    // pengecualian biaya bernama M6); D-4 sebelum logout dan penghapusan apa pun.
    Err(FrappeError::not_implemented("hapus User (User.on_trash)"))
}

/// `@frappe.whitelist() populate_role_profile_roles` lewat `run_doc_method`.
fn populate_role_profile_roles_method<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        validate::populate_role_profile_roles(ctx, st).await?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_dinaikkan_seperti_rpartition() {
        assert_eq!(next_username("john"), "john-1");
        assert_eq!(next_username("john-1"), "john-2");
        assert_eq!(next_username("john-doe"), "john-doe-1");
        assert_eq!(next_username("a-b-9"), "a-b-10");
        assert_eq!(next_username("x-"), "x--1");
    }

    #[test]
    fn username_hanya_dicari_di_bagian_integrity_error() {
        let m = "('User', 'username@example.com', IntegrityError(1062, \"Duplicate entry 'x' for key 'email'\"))";
        assert!(!integrity_part_mentions_username(m));
        let m = "('User', 'a@example.com', IntegrityError(1062, \"Duplicate entry 'jo' for key 'username'\"))";
        assert!(integrity_part_mentions_username(m));
        assert!(!integrity_part_mentions_username("username"));
    }

    #[test]
    fn terdaftar_ported_tanpa_rename() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        let events = reg.ported_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, DOCTYPE);
        assert!(!events[0].1.contains(&Event::BeforeRename));
        assert!(!events[0].1.contains(&Event::AfterRename));
        assert_eq!(events[0].1.len(), Event::ALL.len() - 2);
    }

    #[test]
    fn init_melewati_new_password() {
        let mut st = DocState::from_loaded(
            karat_core::Document::new(DOCTYPE),
            crate::Metas::single(karat_core::DocMeta::new(DOCTYPE)),
        );
        UserController.init(&mut st);
        assert_eq!(
            st.flags.ignore_save_passwords,
            crate::flags::IgnoreSavePasswords::Fields(vec!["new_password".to_owned()])
        );
    }
}
