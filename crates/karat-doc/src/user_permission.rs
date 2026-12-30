//! `Ported` User Permission controller (M5 S18, FR-DESK-9, M5-D12; ADR 0004 variant D+):
//! `frappe/core/doctype/user_permission/user_permission.py` (class `UserPermission`, v16.63.1).
//!
//! - `validate` (35-37): `validate_user_permission` (duplicate, `DuplicateEntryError` 409), then
//!   `validate_default_permission` (overlapping defaults).
//! - `on_update`/`on_trash` (39-45): `frappe.cache.hdel("user_permissions", self.user)` and
//!   `frappe.publish_realtime("update_user_permissions", user=self.user, after_commit=True)`.
//! - `get_permission_log_options` (79-80) returns `None`: `make_perm_log` still calls `insert_perm_log`
//!   without option arguments, so the Permission Log holds all fields (`Some(PermLogOptions::default())`).
//!
//! Invalidation across processes (M5-D11 a, K-M5-31): `hdel` runs at the upstream point (before commit), then it is
//! repeated after commit and after rollback through `karat_auth::session::clear_user_cache(user)` (a superset: `hdel`
//! of all cache hashes of that user; precedent `role.rs:after_insert`), so that another process that refills
//! `user_permissions` between the drop and the commit does not keep a stale value. The writing request calls
//! [`karat_perm::cache::bypass`]: the rest of the request reads User Permission in its own transaction. Not a DEV: not
//! visible except that the data is fresher.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::perm_log::PermLogOptions;
use crate::{DocState, pyval};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, run_list};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "User Permission";

/// Events claimed (User Permission manifest: `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate, Event::OnTrash];

/// Name of the realtime event that makes Desk reload `get_current_user_permissions`.
pub const REALTIME_EVENT: &str = "update_user_permissions";

/// Controller User Permission.
pub struct UserPermissionController;

/// Register User Permission as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(UserPermissionController));
}

impl DocController for UserPermissionController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    /// `get_permission_log_options(event)`: `pass` (None) -> `insert_perm_log(doc, doc_before_save)` without options.
    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        Some(PermLogOptions::default())
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => {
                    validate_user_permission(ctx, st).await?;
                    validate_default_permission(ctx, st).await?;
                }
                Event::OnUpdate | Event::OnTrash => clear_and_notify(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "UserPermissionController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Field value as JSON (`self.get(field)`; missing = None).
fn field(st: &DocState, f: &str) -> Json {
    st.doc.get(f).map_or(Json::Null, Value::to_json)
}

/// `validate_user_permission` (47-63):
/// `frappe.get_all(self.doctype, filters={allow, for_value, user, "applicable_for": cstr(self.applicable_for),
/// apply_to_all_doctypes, "name": ["!=", self.name]}, limit=1)`; found -> `frappe.throw(_("User permission already
/// exists"), frappe.DuplicateEntryError)`. The engine translates the filter `applicable_for: ""` to `(applicable_for IS
/// NULL OR applicable_for = '')`, so NULL and `""` are equivalent (docs/m5/users.md 2.6).
async fn validate_user_permission(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let applicable_for = st
        .doc
        .get("applicable_for")
        .map_or_else(String::new, pyval::cstr);
    let a = ExecuteArgs::new()
        .set(
            "filters",
            json!({
                "allow": field(st, "allow"),
                "for_value": field(st, "for_value"),
                "user": field(st, "user"),
                "applicable_for": applicable_for,
                "apply_to_all_doctypes": field(st, "apply_to_all_doctypes"),
                "name": ["!=", field(st, "name")],
            }),
        )
        .set("limit", json!(1));
    let rows = run_list(&mut CtxEnv::new(ctx), DOCTYPE, a).await?;
    if rows.is_empty() {
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::DuplicateEntryError,
        "User permission already exists",
    ))
}

/// `validate_default_permission` (65-77): `is_default` -> `frappe.get_all(self.doctype, filters={allow, user,
/// "is_default": 1, "name": ["!=", self.name]}, or_filters={"applicable_for": cstr(self.applicable_for),
/// "apply_to_all_doctypes": 1}, limit=1)`; found -> `"{0} has already assigned default value for {1}."` with
/// `frappe.get_desk_link(self.doctype, overlap_exists[0].name)` (ValidationError).
async fn validate_default_permission(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !st.doc.get("is_default").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let applicable_for = st
        .doc
        .get("applicable_for")
        .map_or_else(String::new, pyval::cstr);
    let a = ExecuteArgs::new()
        .set(
            "filters",
            json!({
                "allow": field(st, "allow"),
                "user": field(st, "user"),
                "is_default": 1,
                "name": ["!=", field(st, "name")],
            }),
        )
        .set(
            "or_filters",
            json!({ "applicable_for": applicable_for, "apply_to_all_doctypes": 1 }),
        )
        .set("limit", json!(1));
    let rows = run_list(&mut CtxEnv::new(ctx), DOCTYPE, a).await?;
    let Some(first) = rows.first() else {
        return Ok(());
    };
    let other = first.get("name").map_or_else(String::new, pyval::cstr);
    let link = get_desk_link(ctx, &other).await?;
    let allow = st
        .doc
        .get("allow")
        .map_or_else(|| "None".to_owned(), py_str);
    Err(ctx.throw(
        ExcType::ValidationError,
        format!("{link} has already assigned default value for {allow}."),
    ))
}

/// Python `str(v)` for a field value (None -> `"None"`).
fn py_str(v: &Value) -> String {
    if matches!(v, Value::Null) {
        "None".to_owned()
    } else {
        pyval::cstr(v)
    }
}

/// `frappe.get_desk_link("User Permission", name)` (`frappe/__init__.py:get_desk_link` 1509-1532): title =
/// `get_value(doctype, name, meta.get_title_field())` (the title_field of User Permission = `user`), then
/// `<a href="/desk/{quoted(slug(doctype))}/{quote(cstr(name), safe="")}" style="font-weight: bold;">{_(doctype)}
/// {_(title)}</a>` (`_` is the identity for language en, S-MISC-05).
async fn get_desk_link(ctx: &mut Ctx, name: &str) -> FrappeResult<String> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `user` FROM `tabUser Permission` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    let title = rows
        .first()
        .and_then(|r| r.get("user"))
        .map_or_else(|| "None".to_owned(), py_str);
    Ok(desk_link_html(name, &title))
}

/// HTML shape of `get_desk_link` without `show_title_with_name` and `open_in_new_tab`.
fn desk_link_html(name: &str, title: &str) -> String {
    use karat_core::urls::{quote, quoted, slug};
    format!(
        "<a href=\"/desk/{}/{}\" style=\"font-weight: bold;\">{DOCTYPE} {title}</a>",
        quoted(&slug(DOCTYPE)),
        quote(name, "")
    )
}

/// `on_update`/`on_trash`: `frappe.cache.hdel("user_permissions", self.user)`, then `publish_realtime(
/// "update_user_permissions", user=self.user, after_commit=True)` (room `user:<user>`, `message` `{}`).
async fn clear_and_notify(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let user = st.doc.get("user").map_or_else(|| "None".to_owned(), py_str);
    ctx.site
        .cache
        .hdel("user_permissions", &[user.as_str()])
        .await
        .map_err(FrappeError::from)?;
    karat_perm::cache::bypass(ctx);
    // Repeat after commit/rollback (M5-D11 a; see the module documentation).
    karat_auth::session::clear_user_cache(ctx, &user).await?;
    karat_perm::cache::bypass(ctx);
    let msg = RealtimeMsg::new(REALTIME_EVENT, Json::Object(Map::new())).user(user.as_str());
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_as_ported() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    #[test]
    fn desk_link_like_get_desk_link() {
        assert_eq!(
            desk_link_html("abc 1/2", "u@example.com"),
            "<a href=\"/desk/user-permission/abc%201%2F2\" style=\"font-weight: bold;\">User Permission \
             u@example.com</a>"
        );
    }

    /// Pins the fingerprint of the ported logic (ADR 0004 variant D+ item 2): when the upstream body changes at a tag
    /// bump -> the test fails, check this module again.
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("User Permission in the manifest");
        assert_eq!(
            c.hooks,
            vec![
                "on_trash".to_owned(),
                "on_update".to_owned(),
                "validate".to_owned()
            ]
        );
        assert!(c.perm_log);
        for (key, want) in [
            ("hook:on_trash", "c0983b62b29d2c3e"),
            ("hook:on_update", "59f8b715157e310f"),
            ("hook:validate", "898eef2d861c52da"),
            ("method:get_permission_log_options", "37e7ad79305bb20e"),
            ("method:validate_default_permission", "cbe515e4d29664c4"),
            ("method:validate_user_permission", "49a1076b068509c5"),
            ("module:add_user_permissions", "af08dc9f0a448f93"),
            ("module:clear_user_permissions", "4a225f9daba49f85"),
            ("module:insert_user_perm", "244e7c685428b55b"),
            ("module:remove_applicable", "0b0c7a2a6fad1787"),
            ("module:remove_apply_to_all", "cb173874dc92ae32"),
            ("module:update_applicable", "3e0d2a4c5d3ebea5"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
