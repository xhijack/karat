//! `Ported` User controller (M5 S17, FR-DESK-9, M5-D12; ADR 0004 variant D+): `frappe/core/doctype/user/user.py`
//! (class `User`, v16.63.1).
//!
//! - `__setup__` (197-199): [`DocController::init`] sets `flags.ignore_save_passwords = ["new_password"]`
//!   (`validate.rs:save_passwords_doc` skips `new_password`; `api_secret` is still encrypted into `__Auth`).
//! - The insert/save hooks are in [`validate`] (`before_naming`, `autoname`, `before_insert`, `validate`) and
//!   [`update`] (`after_insert`, `on_update`, `send_password_notification`, `set_new_password`); their emails in
//!   [`mail`].
//! - `db_insert` override (892-910): [`DocController::db_insert`] with the savepoint `user_username` and 5 attempts
//!   when the username is derived from `first_name`.
//! - `onload` (214-222): `__onload.all_modules` when the session user has write permission at the permlevel of
//!   `block_modules`.
//! - `get_permission_log_options` (1053-1054): Permission Log for `role_profile_name`, `roles`, `module_profile`,
//!   `block_modules`.
//! - The class method `populate_role_profile_roles` (287-302) and the methods `add_roles`/`remove_roles` (826-838, used
//!   by `bulk_add_roles`/`bulk_remove_roles`, [`roles`]).
//! - `on_trash` (640-721): deleting a User pulls in M6/M7 DocTypes (Event, OAuth, Token Cache, Workflow Action, List
//!   Filter, Custom Sidebar, Dock, Note, User Invitation) and the RQ queue `long`; D-4 (STUB S-DOC-21, U4 a) after the
//!   `STANDARD_USERS` check, before any side effect.
//! - Rename (`before_rename`, `after_rename`) is not claimed: D-4 through the dispatcher (rename M7).
//!
//! Because `__setup__` is not empty, the manifest treats every event as hooked (variant D+); this controller claims all
//! events except rename, and events that the `User` class does not define do nothing (the File pattern, M4-D18).
//!
//! State between the hooks of a document: `self.__new_password` is stored in the private key `_User__new_password` (the
//! Python attribute name after name mangling; a key outside the meta never goes into `get_valid_dict`/`as_dict`, the
//! same as the upstream attribute, which a client's `Document.update` can also fill), `flags.username_from_first_name`
//! and `flags.email_sent` in private keys of the form `__karat_*`. Flags related to security
//! (`flags.ignore_password_policy`, `flags.no_welcome_mail`, `flags.skip_email_from_name`) can only be set by code
//! through [`UserSaveFlags`] in `ctx.ext`, never by the client.

#[cfg(test)]
mod db_tests;
pub mod mail;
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

/// Private key of `self.__new_password` (`_User__new_password`).
pub const NEW_PASSWORD_KEY: &str = "_User__new_password";

/// Private key of `self.flags.username_from_first_name`.
pub const USERNAME_FROM_FIRST_NAME_KEY: &str = "__karat_username_from_first_name";

/// Private key of `self.flags.email_sent`.
pub const EMAIL_SENT_KEY: &str = "__karat_email_sent";

/// All events except rename (see the module documentation).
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

/// The ported `@frappe.whitelist()` methods of the class (`run_doc_method`).
pub const METHODS: &[(&str, DocMethod)] = &[(
    "populate_role_profile_roles",
    populate_role_profile_roles_method,
)];

/// User save flags that only Rust code sets (the equivalent of `user.flags.ignore_password_policy`,
/// `user.flags.no_welcome_mail`, `user.flags.skip_email_from_name` upstream), kept in `ctx.ext` during one
/// save call through [`with_save_flags`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserSaveFlags {
    pub ignore_password_policy: bool,
    pub no_welcome_mail: bool,
    pub skip_email_from_name: bool,
}

/// The active User save flags (all `false` by default).
pub fn save_flags(ctx: &Ctx) -> UserSaveFlags {
    ctx.ext.get::<UserSaveFlags>().copied().unwrap_or_default()
}

/// Save a User document (`insert` when new, otherwise `save`) with [`UserSaveFlags`] set, then restore the
/// previous flags (also on error).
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

/// Register User as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(UserController));
}

/// `self.get(field)` as text (`None` when None or not a str).
pub(crate) fn doc_str(st: &DocState, field: &str) -> Option<String> {
    match st.doc.get(field) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Json(Json::String(s))) => Some(s.clone()),
        _ => None,
    }
}

/// `self.name` as text (empty when None).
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

/// Value of `field` of a child row as text (None when None/not a str).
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
                        "UserController does not claim {}",
                        ev.as_str()
                    )));
                }
                // No body in the `User` class (only `__setup__`, variant D+).
                _ => {}
            }
            Ok(None)
        })
    }

    /// `User.db_insert(ignore_if_duplicate)` (892-910): without `flags.username_from_first_name` the same as
    /// `Document.db_insert`; otherwise up to 5 attempts with the savepoint `user_username`: a `UniqueValidationError`
    /// whose `str(e.args[-1])` contains `username` (not the last attempt) -> rollback to the savepoint, the new
    /// messages are dropped (`del frappe.message_log[messages:]`), the username is raised (`base-1`, `base-2`, ...).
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

/// `"username" in str(e.args[-1])`: the last argument of `UniqueValidationError(doctype, name, e)` is
/// `IntegrityError(errno, message)`; Karat's error message is the repr of the tuple of the three (`db.rs:exc_args`), so
/// the search is limited to the `IntegrityError(...)` part so that a document name containing "username" does not
/// count.
fn integrity_part_mentions_username(message: &str) -> bool {
    message
        .find("IntegrityError(")
        .is_some_and(|i| message[i..].contains("username"))
}

/// `base, sep, number = self.username.rpartition("-")`; `f"{base}-{int(number) + 1}" if sep else
/// f"{self.username}-1"`. A failing `int(number)` (`ValueError`) is impossible on this path because the username from
/// `free_username` is always `base` or `base-<number>`; if it happens, Karat uses the branch without a number.
pub fn next_username(username: &str) -> String {
    match username.rsplit_once('-') {
        Some((base, number)) => match karat_core::pystr::py_int_str(number) {
            Some(n) => format!("{base}-{}", n.saturating_add(1)),
            None => format!("{username}-1"),
        },
        None => format!("{username}-1"),
    }
}

/// `User.onload` (214-222): when `has_permlevel_access_to("block_modules", permission_type="write")`,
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

/// `utils/modules.py:get_blockable_module_names(blocked)` (135-144): `set(blocked)` plus the `module_name` of
/// `get_modules_from_all_apps()` and Module Def with `custom=1`, then `sorted` (code point order, the same as UTF-8
/// byte order).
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
/// then D-4 before any other side effect (logout with a commit per session, deleting ToDo/Event/DocShare/OAuth/List
/// Filter, Custom Sidebar/Dock/Note/User Invitation, the RQ queue `long` in `validate_no_pending_owner_sweep`).
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    karat_auth::session::clear_user_cache(ctx, &name).await?;
    if is_standard_user(&name) {
        return Err(ctx.throw(
            karat_core::ExcType::ValidationError,
            format!("User {name} cannot be deleted"),
        ));
    }
    // STUB S-DOC-21: deleting a User (`User.on_trash`) pulls in M6/M7 DocTypes and the RQ queue `long` (U4 a,
    // named cost exception of M6); D-4 before the logout and any deletion.
    Err(FrappeError::not_implemented(
        "deleting User (User.on_trash)",
    ))
}

/// `@frappe.whitelist() populate_role_profile_roles` through `run_doc_method`.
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
    fn username_incremented_like_rpartition() {
        assert_eq!(next_username("john"), "john-1");
        assert_eq!(next_username("john-1"), "john-2");
        assert_eq!(next_username("john-doe"), "john-doe-1");
        assert_eq!(next_username("a-b-9"), "a-b-10");
        assert_eq!(next_username("x-"), "x--1");
    }

    #[test]
    fn username_searched_only_in_integrity_error_part() {
        let m = "('User', 'username@example.com', IntegrityError(1062, \"Duplicate entry 'x' for key 'email'\"))";
        assert!(!integrity_part_mentions_username(m));
        let m = "('User', 'a@example.com', IntegrityError(1062, \"Duplicate entry 'jo' for key 'username'\"))";
        assert!(integrity_part_mentions_username(m));
        assert!(!integrity_part_mentions_username("username"));
    }

    #[test]
    fn ported_is_registered_without_rename() {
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
    fn init_skips_new_password() {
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
