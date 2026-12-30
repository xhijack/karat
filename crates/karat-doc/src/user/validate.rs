//! Hooks before a User save: `before_naming` (201-204), `autoname` (206-212), `before_insert` (224-226) with
//! `throttle_user_creation` (1611-1616), and `validate` (233-278) with its helper methods
//! (`frappe/core/doctype/user/user.py`).

use super::{
    NEW_PASSWORD_KEY, USERNAME_FROM_FIRST_NAME_KEY, doc_name, doc_str, is_standard_user, row_str,
    save_flags,
};
use crate::{DocState, pyval};
use karat_core::html::{DisallowedTags, SanitizeOpts};
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};

/// `AttributeError: '<type>' object has no attribute 'strip'` for a value that is not a str.
fn no_strip(v: &Value) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!(
            "'{}' object has no attribute 'strip'",
            pyval::py_type_name(v)
        ),
    )
}

/// `s.strip().lower()` Python.
fn strip_lower(s: &str) -> String {
    karat_core::pystr::py_strip(s).to_lowercase()
}

/// `before_naming`: `if self.name and self.name not in STANDARD_USERS: self.name = self.name.strip().lower()`
/// (data import keeps the given name). A truthy name that is not a str: `AttributeError` in `.strip()`,
/// but a client name that is not a str was already rejected earlier (DEV-46), so that branch is simply ignored here.
pub fn before_naming(st: &mut DocState) {
    if let Some(name) = doc_str(st, "name")
        && !name.is_empty()
        && !is_standard_user(&name)
    {
        st.doc.set("name", Value::Str(strip_lower(&name)));
    }
}

/// `autoname` (`user.py` 206-212): `is_admin`/`is_guest` -> `self.name = self.first_name`; otherwise
/// `self.email = self.email.strip().lower()` and `self.name = self.email` (email None -> `AttributeError` 500 before
/// the mandatory check). Called by `naming::set_new_name_with_autoname` at the upstream position (after Document Naming
/// Rule, only when the name is still empty; K-M5-45 b); the hash when the name is still empty, `validate_name`, and the
/// names of child rows are done by the general naming afterwards.
pub fn autoname(st: &mut DocState) -> FrappeResult<()> {
    name_from_email(st)
}

/// Body of `User.autoname` (`user.py` 206-212).
fn name_from_email(st: &mut DocState) -> FrappeResult<()> {
    let flag = |k: &str| st.doc.get(k).is_some_and(pyval::truthy);
    if flag("is_admin") || flag("is_guest") {
        let first = st.doc.get("first_name").cloned().unwrap_or(Value::Null);
        st.doc.set("name", first);
        return Ok(());
    }
    let email = st.doc.get("email").cloned().unwrap_or(Value::Null);
    let email = match &email {
        Value::Str(s) | Value::Json(Json::String(s)) => strip_lower(s),
        other => return Err(no_strip(other)),
    };
    st.doc.set("email", Value::Str(email.clone()));
    st.doc.set("name", Value::Str(email));
    Ok(())
}

/// `frappe.db.get_creation_count("User", 60)`: `COUNT(name)` with `creation >= now_datetime() -
/// relativedelta(minutes=60)` (`database/database.py:get_creation_count`).
pub async fn created_past_hour(ctx: &mut Ctx) -> FrappeResult<i64> {
    let since = ctx.now()? - time::Duration::minutes(60);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(`name`) AS `n` FROM `tabUser` WHERE `creation` >= ?",
        &[Value::Datetime(since)],
    )
    .await?;
    let count = rows.first().and_then(|r| r.get("n"));
    Ok(count.and_then(Value::as_i64).unwrap_or(0))
}

/// `before_insert`: `self.flags.in_insert = True` (already set by the lifecycle), then `throttle_user_creation()`:
/// `frappe.db.get_creation_count("User", 60) > frappe.local.conf.get("throttle_user_limit", 60)` ->
/// `throw("Throttled")` (`frappe.flags.in_import` is never true in Karat).
pub async fn before_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.flags.in_insert = true;
    let count = created_past_hour(ctx).await?;
    let exceeded = match ctx.site.config.get("throttle_user_limit") {
        None => count > 60,
        Some(Json::Number(n)) => match n.as_i64() {
            Some(limit) => count > limit,
            None => (count as f64) > n.as_f64().unwrap_or(f64::INFINITY),
        },
        Some(Json::Bool(b)) => count > i64::from(*b),
        Some(other) => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'>' not supported between instances of 'int' and '{}'",
                    json_type_name(other)
                ),
            ));
        }
    };
    if exceeded {
        return Err(ctx.throw(ExcType::ValidationError, "Throttled"));
    }
    Ok(())
}

fn json_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `User.validate` (233-278), upstream order.
pub async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let flags = save_flags(ctx);
    // `if self.new_password: self.__new_password = self.new_password`; `self.new_password = ""`.
    if let Some(p) = st.doc.get("new_password").cloned()
        && pyval::truthy(&p)
    {
        st.doc.set(NEW_PASSWORD_KEY, p);
    }
    st.doc.set("new_password", Value::Str(String::new()));

    // `if not frappe.in_test: self.password_strength_test()`.
    password_strength_test(ctx, st, flags).await?;

    let name = doc_name(st);
    if !is_standard_user(&name) && !flags.skip_email_from_name {
        st.doc.set("email", Value::Str(name.clone()));
        // `validate_email_type(self.name)` = `validate_email_address(email, True)`.
        crate::validators::validate_email_address(&name)?;
    }

    if let Some(email) = st.doc.get("email").cloned()
        && pyval::truthy(&email)
    {
        let email = match &email {
            Value::Str(s) | Value::Json(Json::String(s)) => strip_lower(s),
            other => return Err(no_strip(other)),
        };
        st.doc.set("email", Value::Str(email.clone()));
        if st.has_value_changed("email") {
            validate_email_domain(ctx, &name, &email)?;
        }
    }

    move_role_profile_name_to_role_profiles(st)?;
    populate_role_profile_roles(ctx, st).await?;
    check_roles_added(ctx, st)?;
    set_system_user(ctx, st).await?;
    clean_name(st)?;
    set_full_name(st);
    // G3B-2 (K-M5-52): the Email Queue guard for the Security Alert email (`set_new_password` in `on_update`) is
    // checked before the first commit in the middle of a User save: `logout_user` in `check_enable_disable` (combined
    // save of `enabled=0` + `new_password`) and `clear_sessions` in `_update_password`.
    let new_password = st.doc.get(NEW_PASSWORD_KEY).is_some_and(pyval::truthy);
    if new_password && !st.flags.in_insert {
        super::mail::precheck(ctx).await?;
    }
    // K-M5-84 (VP-1, VP-2, VP-SK-1): the S-DOC-08 guard on the side writes of a User save (Notification Settings,
    // DocShare and the Comment "Shared", File, Version) is checked before the first commit point when this save can
    // reach it.
    if commit_point_possible(st) {
        let name = doc_name(st);
        super::side_writes::precheck(
            ctx,
            super::side_writes::SideWrites {
                user: &name,
                enabled: enabled(st),
                update: st.doc_before_save.is_some(),
                attach_files: attach_files_changed(st),
                extract_images: text_editor_data_url(st),
            },
        )
        .await?;
    }
    check_enable_disable(ctx, st).await?;
    ensure_unique_roles(st);
    ensure_unique_role_profiles(st);
    sync_role_profile_name(st);
    remove_all_roles_for_guest(st);
    validate_username(ctx, st).await?;
    remove_disabled_roles(ctx, st).await?;
    validate_user_email_inbox(ctx, st)?;
    if st
        .doc
        .children
        .get("user_emails")
        .is_some_and(|r| !r.is_empty())
    {
        ask_pass_update(ctx).await?;
    }
    validate_allowed_modules(ctx, st).await?;
    validate_user_image(ctx, st)?;
    set_time_zone(ctx, st);
    if st.doc.get("restrict_ip").is_some_and(pyval::truthy) {
        validate_ip_addr(st)?;
    }
    if doc_str(st, "language").as_deref() == Some("Loading...") {
        st.doc.set("language", Value::Null);
    }
    if let Some(app) = st.doc.get("default_app").cloned()
        && pyval::truthy(&app)
    {
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let app_s = pyval::cstr(&app);
        if !installed.contains(&app_s) {
            st.doc.set("default_app", Value::Str(String::new()));
        }
    }
    set_frappe_social_login_userid(ctx, st).await?;
    Ok(())
}

/// JSON value of Python `str(x)` for zxcvbn's `user_data`: None -> `null` (printed as `"None"` by
/// `test_password_strength`), a date as ISO text.
fn user_input(v: Option<&Value>) -> Json {
    match v {
        None | Some(Value::Null) => Json::Null,
        Some(other) => Json::String(pyval::cstr(other)),
    }
}

/// `password_strength_test` (912-923): skipped with `flags.ignore_password_policy`; when there is a `__new_password`,
/// `test_password_strength(pwd, user_data=(first_name, middle_name, last_name, email, birth_date))`, which fails when
/// `feedback` is truthy without `password_policy_validation_passed` -> `handle_password_test_fail`.
async fn password_strength_test(
    ctx: &mut Ctx,
    st: &DocState,
    flags: super::UserSaveFlags,
) -> FrappeResult<()> {
    if flags.ignore_password_policy {
        return Ok(());
    }
    let Some(pwd) = st.doc.get(NEW_PASSWORD_KEY).filter(|v| pyval::truthy(v)) else {
        return Ok(());
    };
    let pwd = pyval::cstr(pwd);
    let inputs: Vec<Json> = [
        "first_name",
        "middle_name",
        "last_name",
        "email",
        "birth_date",
    ]
    .iter()
    .map(|f| user_input(st.doc.get(f)))
    .collect();
    let result =
        karat_auth::password_policy::test_password_strength(ctx, &pwd, Some(&inputs)).await?;
    let feedback = result.get("feedback").cloned().unwrap_or(Json::Null);
    if karat_core::pystr::truthy(&feedback)
        && !feedback
            .get("password_policy_validation_passed")
            .is_some_and(karat_core::pystr::truthy)
    {
        return Err(karat_auth::password_policy::handle_password_test_fail(
            ctx, &feedback,
        ));
    }
    Ok(())
}

/// `validate_email_domain` (764-774): `STANDARD_USERS` are skipped (`frappe.in_test` is never true); the suffix
/// `.invalid` -> `InvalidEmailAddressError` `"{0} is not a valid email address."` with `frappe.bold`.
fn validate_email_domain(ctx: &mut Ctx, name: &str, email: &str) -> FrappeResult<()> {
    if is_standard_user(name) {
        return Ok(());
    }
    if email.ends_with(".invalid") {
        return Err(ctx.throw(
            ExcType::InvalidEmailAddressError,
            format!(
                "{} is not a valid email address.",
                crate::share::bold(email)
            ),
        ));
    }
    Ok(())
}

fn rows<'a>(st: &'a DocState, table: &str) -> &'a [Document] {
    st.doc.children.get(table).map_or(&[][..], Vec::as_slice)
}

/// `move_role_profile_name_to_role_profiles` (304-324): an old `role_profile_name` set by code is moved to the
/// `role_profiles` table (already there -> only cleared); `deprecation_warning` is only a log.
fn move_role_profile_name_to_role_profiles(st: &mut DocState) -> FrappeResult<()> {
    let Some(rp) = st
        .doc
        .get("role_profile_name")
        .cloned()
        .filter(pyval::truthy)
    else {
        return Ok(());
    };
    if !st.has_value_changed("role_profile_name") {
        return Ok(());
    }
    let rp_s = pyval::cstr(&rp);
    let exists = rows(st, "role_profiles")
        .iter()
        .any(|r| row_str(r, "role_profile").as_deref() == Some(rp_s.as_str()));
    if !exists {
        tracing::warn!(
            "The field `role_profile_name` is deprecated and will be removed in v16, use `role_profiles` child table instead."
        );
        let metas = st.metas.clone();
        crate::child::append(
            &mut st.doc,
            &metas,
            "role_profiles",
            Value::Json(json!({ "role_profile": rp_s })),
        )?;
    }
    st.doc.set("role_profile_name", Value::Null);
    Ok(())
}

/// `@frappe.whitelist() populate_role_profile_roles` (287-302): without `role_profiles` nothing happens;
/// `STANDARD_USERS` -> `role_profiles = []`; otherwise `roles` is filtered to the union of the roles of all Role
/// Profiles, then profile roles that are missing are added (`append_roles(*new_roles)`). Upstream iterates a Python
/// `set` (the order depends on the random hash per process); Karat adds them in name order (deterministic, same
/// content).
pub async fn populate_role_profile_roles(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if rows(st, "role_profiles").is_empty() {
        return Ok(());
    }
    if is_standard_user(&doc_name(st)) {
        st.doc.children.insert("role_profiles".into(), Vec::new());
        return Ok(());
    }
    let profiles: Vec<Value> = rows(st, "role_profiles")
        .iter()
        .map(|r| r.get("role_profile").cloned().unwrap_or(Value::Null))
        .collect();
    let mut new_roles: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for p in profiles {
        let name = pyval::cstr(&p);
        let Some(loaded) = crate::load::get_doc_by(ctx, "Role Profile", &p, false).await? else {
            return Err(crate::load::not_found(ctx, "Role Profile", &name));
        };
        for r in loaded
            .doc
            .children
            .get("roles")
            .map_or(&[][..], Vec::as_slice)
        {
            new_roles.insert(r.get("role").map(pyval::cstr).unwrap_or_default());
        }
    }
    if let Some(table) = st.doc.children.get_mut("roles") {
        table.retain(|r| row_str(r, "role").is_some_and(|role| new_roles.contains(&role)));
    }
    let list: Vec<String> = new_roles.into_iter().collect();
    append_roles(st, &list)
}

/// `append_roles(*roles)` (818-824): roles that are not in `roles` yet are added in order.
pub fn append_roles(st: &mut DocState, roles: &[String]) -> FrappeResult<()> {
    let current: std::collections::HashSet<String> = rows(st, "roles")
        .iter()
        .filter_map(|r| row_str(r, "role"))
        .collect();
    let metas = st.metas.clone();
    for role in roles {
        if current.contains(role) {
            continue;
        }
        crate::child::append(
            &mut st.doc,
            &metas,
            "roles",
            Value::Json(json!({ "role": role })),
        )?;
    }
    Ok(())
}

/// `check_roles_added` (1056-1069): a new user with `user_type` "System User" and no roles -> an orange msgprint "Newly
/// created user <b>x</b> has no roles enabled." with a `primary_action` to `{get_url()}?scroll_to=roles_html`.
fn check_roles_added(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if doc_str(st, "user_type").as_deref() != Some("System User")
        || !rows(st, "roles").is_empty()
        || !st.is_new()
    {
        return Ok(());
    }
    let name = doc_name(st);
    let url = karat_core::urls::form_uri(super::DOCTYPE, Some(&name));
    ctx.msgprint(
        MsgPrint::new(format!(
            "Newly created user {} has no roles enabled.",
            crate::share::bold(&name)
        ))
        .title("No Roles Specified")
        .indicator("orange")
        .primary_action(json!({
            "label": "Add Roles",
            "client_action": "frappe.set_route",
            "args": format!("{url}?scroll_to=roles_html"),
        })),
    )
}

/// `set_system_user` (445-456): non-standard User Type -> `user_type_mapper` or
/// `set_roles_and_modules_based_on_user_type` (D-4); otherwise `user_type` = "System User" when there is a role
/// with `desk_access` (`has_desk_access`), else "Website User".
pub(crate) async fn set_system_user(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let user_type = st.doc.get("user_type").cloned().unwrap_or(Value::Null);
    if pyval::truthy(&user_type) && !user_type_is_standard(ctx, &user_type).await? {
        let name = doc_name(st);
        match name.as_str() {
            "Administrator" => st.doc.set("user_type", Value::from("System User")),
            "Guest" => st.doc.set("user_type", Value::from("Website User")),
            _ => return Err(non_standard_user_type(&user_type)),
        }
        return Ok(());
    }
    let desk = has_desk_access(ctx, st).await?;
    st.doc.set(
        "user_type",
        Value::from(if desk { "System User" } else { "Website User" }),
    );
    Ok(())
}

/// `frappe.get_cached_value("User Type", user_type, "is_standard")` (does not exist -> None, falsy).
async fn user_type_is_standard(ctx: &mut Ctx, user_type: &Value) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `is_standard` FROM `tabUser Type` WHERE `name` = ?",
        &[Value::Str(pyval::cstr(user_type))],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("is_standard"))
        .is_some_and(pyval::truthy))
}

fn non_standard_user_type(user_type: &Value) -> FrappeError {
    // STUB S-DOC-08: non-standard User Type (`set_roles_and_modules_based_on_user_type`,
    // `user_type.py:update_modules_in_user`).
    FrappeError::not_implemented(format!("non-standard User Type {}", pyval::cstr(user_type)))
}

/// Condition of the D-4 S-DOC-08 of `set_system_user` for the stored User `user` (not in `STANDARD_USERS`, the stored
/// `user_type` is non-standard). Used by paths that save a User after a commit in the middle (`update_password`
/// endpoint: `_update_password` -> `clear_sessions`, then `reset_user_data` -> `save`) so that the D-4 falls before the
/// first commit (K-M5-52, sweep of G3-fix-u).
pub async fn user_type_d4_precheck(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if is_standard_user(user) {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `user_type` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    let Some(user_type) = rows
        .first()
        .and_then(|r| r.get("user_type").cloned())
        .filter(pyval::truthy)
    else {
        return Ok(());
    };
    if user_type_is_standard(ctx, &user_type).await? {
        return Ok(());
    }
    Err(non_standard_user_type(&user_type))
}

/// `has_desk_access` (473-482): `frappe.db.count(Role, desk_access == 1 & name in roles)`.
async fn has_desk_access(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let roles: Vec<Value> = rows(st, "roles")
        .iter()
        .map(|r| r.get("role").cloned().unwrap_or(Value::Null))
        .collect();
    if roles.is_empty() {
        return Ok(false);
    }
    let placeholders = vec!["?"; roles.len()].join(", ");
    let sql = format!(
        "SELECT COUNT(*) AS `n` FROM `tabRole` WHERE `desk_access` = 1 AND `name` IN ({placeholders})"
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &roles).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("n"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
        > 0)
}

/// `clean_name` (386-389): `sanitize_html(value, always_sanitize=True, disallowed_tags="*")` for each truthy
/// first/middle/ last name.
fn clean_name(st: &mut DocState) -> FrappeResult<()> {
    for field in ["first_name", "middle_name", "last_name"] {
        let Some(v) = st.doc.get(field).cloned().filter(pyval::truthy) else {
            continue;
        };
        let text = pyval::cstr(&v);
        let clean = karat_core::html::sanitize_html_with(
            &text,
            SanitizeOpts {
                always_sanitize: true,
                disallowed_tags: Some(DisallowedTags::All),
            },
        )
        .map_err(FrappeError::from)?;
        st.doc.set(field, Value::Str(clean));
    }
    Ok(())
}

/// `set_full_name` (391-392): `" ".join(p for p in [first, middle, last] if p)`.
fn set_full_name(st: &mut DocState) {
    let parts: Vec<String> = ["first_name", "middle_name", "last_name"]
        .iter()
        .filter_map(|f| st.doc.get(f).filter(|v| pyval::truthy(v)).map(pyval::cstr))
        .collect();
    st.doc.set("full_name", Value::Str(parts.join(" ")));
}

/// `cint(self.enabled)`.
fn enabled(st: &DocState) -> i64 {
    st.doc.get("enabled").map_or(0, crate::num::cint)
}

/// This User save can reach a commit point in the middle (J1, ADR 0003; K-M5-84): `check_enable_disable` ->
/// `logout_user` (`enabled` 0, not in `STANDARD_USERS`), `set_new_password`/insert -> `_update_password` with
/// `logout_all_sessions` (`clear_sessions(force=True)`), or `on_update` with a changed `user_type`
/// (`clear_sessions(force=True)`; `set_system_user` has already computed `user_type` above). Whether there are sessions
/// to delete is not checked (coarser precondition). Outside these cases the D-4 of the side writes falls before any
/// commit, so it is not checked earlier (the error order of the real path stays the same).
fn commit_point_possible(st: &DocState) -> bool {
    let disabling = enabled(st) == 0 && !is_standard_user(&doc_name(st));
    let new_password = st.doc.get(NEW_PASSWORD_KEY).is_some_and(pyval::truthy);
    let logout_all = st.doc.get("logout_all_sessions").is_some_and(pyval::truthy);
    disabling || (new_password && logout_all) || st.has_value_changed("user_type")
}

/// There is an Attach/Attach Image field with `has_value_changed` and a file URL as value (`attach_files_to_document`,
/// `core/doctype/file/utils.py` 339-405, `on_update` hook of all documents).
fn attach_files_changed(st: &DocState) -> bool {
    st.metas
        .parent
        .fields
        .iter()
        .filter(|f| matches!(f.fieldtype(), "Attach" | "Attach Image"))
        .filter_map(|f| f.fieldname())
        .any(|f| {
            st.has_value_changed(f) && st.doc.get(f).is_some_and(super::side_writes::attach_url)
        })
}

/// There is a Text Editor field that contains `<img src="data:...">`: `run_validate` ->
/// `_extract_images_from_text_editor` inserts a File after the commit point of `check_enable_disable` (sweep of the
/// general User save path, K-M5-84).
fn text_editor_data_url(st: &DocState) -> bool {
    st.metas
        .parent
        .fields
        .iter()
        .filter(|f| f.fieldtype() == "Text Editor")
        .filter_map(|f| f.fieldname())
        .any(|f| {
            st.doc
                .get(f)
                .is_some_and(super::side_writes::text_editor_data_url)
        })
}

/// `check_enable_disable` (394-405): `STANDARD_USERS` must not be disabled; disabled and there is a
/// `frappe.local.login_manager` -> `login_manager.logout(user=self.name)` (the `on_logout` hook for the session user,
/// then `clear_sessions(user)` with a commit per session, M5-D12 J1);
/// `toggle_notifications(name, enable=cint(enabled), ignore_permissions=True)`;
/// `disable_email_fields_if_user_disabled`.
async fn check_enable_disable(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    let on = enabled(st);
    if on == 0 && is_standard_user(&name) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("User {name} cannot be disabled"),
        ));
    }
    if on == 0 {
        karat_auth::login::logout_user(ctx, &name).await?;
    }
    toggle_notifications(ctx, &name, on).await?;
    if on == 0 {
        for f in ["thread_notify", "send_me_a_copy", "allowed_in_mentions"] {
            st.doc.set(f, Value::Int(0));
        }
    }
    Ok(())
}

/// `notification_settings.py:toggle_notifications(user, enable, ignore_permissions)` (132-141): document does not exist
/// -> `clear_last_message()` and return; `settings.enabled != enable` -> save with the new value.
async fn toggle_notifications(ctx: &mut Ctx, user: &str, enable: i64) -> FrappeResult<()> {
    let Some(loaded) =
        crate::load::get_doc(ctx, crate::notification_settings::DOCTYPE, user, false).await?
    else {
        return Ok(());
    };
    let mut ns = DocState::from_loaded(loaded.doc, loaded.metas);
    let cur = ns.doc.get("enabled").cloned().unwrap_or(Value::Null);
    if pyval::py_eq(&cur, &Value::Int(enable)) {
        return Ok(());
    }
    ns.doc.set("enabled", Value::Int(enable));
    ns.flags.ignore_permissions = true;
    Box::pin(crate::lifecycle::save(ctx, &mut ns)).await
}

/// `ensure_unique_roles` (850-855): rows without a role or duplicates are dropped (`exists.add(d.role)` also for an
/// empty role).
fn ensure_unique_roles(st: &mut DocState) {
    dedup_rows(st, "roles", "role", true);
}

/// `ensure_unique_role_profiles` (857-862): duplicate rows are dropped (an empty role profile is kept once).
fn ensure_unique_role_profiles(st: &mut DocState) {
    dedup_rows(st, "role_profiles", "role_profile", false);
}

fn dedup_rows(st: &mut DocState, table: &str, field: &str, drop_empty: bool) {
    let Some(rows) = st.doc.children.get_mut(table) else {
        return;
    };
    let mut seen: Vec<Value> = Vec::new();
    rows.retain(|r| {
        let v = r.get(field).cloned().unwrap_or(Value::Null);
        let keep = !(drop_empty && !pyval::truthy(&v)) && !seen.iter().any(|s| pyval::py_eq(s, &v));
        seen.push(v);
        keep
    });
}

/// `sync_role_profile_name` (326-328): `role_profiles[0].role_profile` or None.
fn sync_role_profile_name(st: &mut DocState) {
    let v = rows(st, "role_profiles")
        .first()
        .map(|r| r.get("role_profile").cloned().unwrap_or(Value::Null))
        .unwrap_or(Value::Null);
    st.doc.set("role_profile_name", v);
}

/// `remove_all_roles_for_guest` (840-842): Guest only keeps the row of the role `Guest`.
fn remove_all_roles_for_guest(st: &mut DocState) {
    if doc_name(st) != "Guest" {
        return;
    }
    if let Some(rows) = st.doc.children.get_mut("roles") {
        rows.retain(|r| row_str(r, "role").as_deref() == Some("Guest"));
    }
}

/// `frappe.scrub(txt)`: spaces and `-` become `_`, lower case.
pub fn scrub(txt: &str) -> String {
    karat_auth::hooks::scrub(txt)
}

/// `username_exists(username=None)` (944-945): `frappe.db.get_value("User", {"username": username or
/// self.username, "name": ("!=", self.name)})`.
async fn username_exists(
    ctx: &mut Ctx,
    st: &DocState,
    username: Option<&str>,
) -> FrappeResult<bool> {
    let u = match username.filter(|u| !u.is_empty()) {
        Some(u) => Value::from(u),
        None => st.doc.get("username").cloned().unwrap_or(Value::Null),
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `username` = ? AND `name` != ? ORDER BY `creation` DESC LIMIT 1",
        &[u, Value::Str(doc_name(st))],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `free_username(base)` (882-890): `base` when it is not used yet, otherwise `base-<max+1>` from the usernames `LIKE
/// 'base-%'` (`_`/`%` in `base` are still wildcards as upstream; only `\` is replaced by `_`).
async fn free_username(ctx: &mut Ctx, st: &DocState, base: &str) -> FrappeResult<String> {
    if !username_exists(ctx, st, Some(base)).await? {
        return Ok(base.to_owned());
    }
    let prefix = format!("{base}-");
    let pattern = format!("{}%", prefix.replace('\\', "_"));
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `username` FROM `tabUser` WHERE `username` LIKE ?",
        &[Value::Str(pattern)],
    )
    .await?;
    let mut max: i64 = 0;
    for r in rows {
        let Some(u) = r.get("username").filter(|v| !v.is_null()) else {
            continue;
        };
        let u = pyval::cstr(u);
        let n = u.rsplit_once('-').map_or(u.as_str(), |(_, n)| n);
        if !n.is_empty()
            && n.chars().all(karat_core::pystr::py_isdecimal)
            && let Some(v) = karat_core::pystr::py_int_str(n)
        {
            max = max.max(v);
        }
    }
    Ok(format!("{prefix}{}", max.saturating_add(1)))
}

/// `validate_username` (864-880).
async fn validate_username(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let has_username = st.doc.get("username").is_some_and(pyval::truthy);
    if !has_username
        && st.is_new()
        && let Some(first) = st.doc.get("first_name").cloned().filter(pyval::truthy)
    {
        let base = scrub(&pyval::cstr(&first));
        let username = free_username(ctx, st, &base).await?;
        st.doc.set("username", Value::Str(username));
        st.doc.set(USERNAME_FROM_FIRST_NAME_KEY, Value::Int(1));
    }
    let Some(username) = st.doc.get("username").cloned().filter(pyval::truthy) else {
        return Ok(());
    };
    let username = match &username {
        Value::Str(s) | Value::Json(Json::String(s)) => s.trim_matches([' ', '@']).to_owned(),
        other => return Err(no_strip(other)),
    };
    st.doc.set("username", Value::Str(username.clone()));
    if username_exists(ctx, st, None).await? {
        if doc_str(st, "user_type").as_deref() == Some("System User") {
            ctx.msgprint(MsgPrint::new(format!("Username {username} already exists")))?;
            suggest_username(ctx, st).await?;
        }
        st.doc.set("username", Value::Str(String::new()));
    }
    Ok(())
}

/// `suggest_username` (925-942): `scrub(first_name)`, then `scrub("{first} {last or ''}")`; there is a suggestion ->
/// msgprint "Suggested Username: {0}".
async fn suggest_username(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Option<String>> {
    let first = st
        .doc
        .get("first_name")
        .map(pyval::cstr)
        .unwrap_or_else(|| "None".to_owned());
    let last = st
        .doc
        .get("last_name")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
        .unwrap_or_default();
    let current = doc_str(st, "username").unwrap_or_default();
    let mut found = None;
    for candidate in [scrub(&first), scrub(&format!("{first} {last}"))] {
        if current != candidate && !username_exists(ctx, st, Some(&candidate)).await? {
            found = Some(candidate);
            break;
        }
    }
    if let Some(u) = &found {
        ctx.msgprint(MsgPrint::new(format!("Suggested Username: {u}")))?;
    }
    Ok(found)
}

/// `remove_disabled_roles` (844-848): role rows whose Role has `disabled=1` are dropped.
async fn remove_disabled_roles(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabRole` WHERE `disabled` = 1",
        &[],
    )
    .await?;
    let disabled: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("name").map(pyval::cstr))
        .collect();
    if let Some(table) = st.doc.children.get_mut("roles") {
        table.retain(|r| !row_str(r, "role").is_some_and(|role| disabled.contains(&role)));
    }
    Ok(())
}

/// `validate_user_email_inbox` (951-956): a duplicate Email Account in `user_emails` -> "Email Account added multiple
/// times".
fn validate_user_email_inbox(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let accounts: Vec<Value> = rows(st, "user_emails")
        .iter()
        .map(|r| r.get("email_account").cloned().unwrap_or(Value::Null))
        .collect();
    for (i, a) in accounts.iter().enumerate() {
        if accounts[..i].iter().any(|b| pyval::py_eq(a, b)) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Email Account added multiple times",
            ));
        }
    }
    Ok(())
}

/// `ask_pass_update()` (1241-1251): `set_default("email_user_password", ",".join(parent of the User Email rows with
/// awaiting_password=1 and used_oauth=0, distinct))` through `frappe.db.set_default` (`__default`).
pub async fn ask_pass_update(ctx: &mut Ctx) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT DISTINCT `parent` FROM `tabUser Email` WHERE `awaiting_password` = 1 AND `used_oauth` = 0",
        &[],
    )
    .await?;
    let list: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("parent").map(pyval::cstr))
        .collect();
    crate::system_settings::set_default(ctx, "email_user_password", &Value::Str(list.join(",")))
        .await
}

/// `validate_allowed_modules` (330-335): Module Profile -> `block_modules` is replaced by the modules of that profile.
async fn validate_allowed_modules(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let Some(profile) = st.doc.get("module_profile").cloned().filter(pyval::truthy) else {
        return Ok(());
    };
    let Some(loaded) = crate::load::get_doc_by(ctx, "Module Profile", &profile, false).await?
    else {
        return Err(crate::load::not_found(
            ctx,
            "Module Profile",
            &pyval::cstr(&profile),
        ));
    };
    let modules: Vec<Value> = loaded
        .doc
        .children
        .get("block_modules")
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|r| r.get("module").cloned().unwrap_or(Value::Null))
        .collect();
    st.doc.children.insert("block_modules".into(), Vec::new());
    let metas = st.metas.clone();
    for m in modules {
        crate::child::append(
            &mut st.doc,
            &metas,
            "block_modules",
            Value::Json(json!({ "module": m.to_json() })),
        )?;
    }
    Ok(())
}

/// `validate_user_image` (337-339): more than 2000 characters -> "Not a valid User Image.".
fn validate_user_image(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if let Some(img) = st.doc.get("user_image").filter(|v| pyval::truthy(v))
        && pyval::py_len(&pyval::cstr(img)) > 2000
    {
        return Err(ctx.throw(ExcType::ValidationError, "Not a valid User Image."));
    }
    Ok(())
}

/// `set_time_zone` (1049-1051): empty -> System Settings `time_zone`.
fn set_time_zone(ctx: &Ctx, st: &mut DocState) {
    if st.doc.get("time_zone").is_some_and(pyval::truthy) {
        return;
    }
    let tz = ctx
        .system_settings
        .get_str("time_zone")
        .map_or(Value::Null, Value::from);
    st.doc.set("time_zone", tz);
}

/// `validate_ip_addr` (1071-1072): `restrict_ip = ",".join(i.strip() for i in restrict_ip.strip().split(","))`.
fn validate_ip_addr(st: &mut DocState) -> FrappeResult<()> {
    let v = st.doc.get("restrict_ip").cloned().unwrap_or(Value::Null);
    let s = match &v {
        Value::Str(s) | Value::Json(Json::String(s)) => s.clone(),
        other => return Err(no_strip(other)),
    };
    let joined: Vec<&str> = karat_core::pystr::py_strip(&s)
        .split(',')
        .map(karat_core::pystr::py_strip)
        .collect();
    st.doc.set("restrict_ip", Value::Str(joined.join(",")));
    Ok(())
}

/// `set_frappe_social_login_userid` (974-998): the userid of the provider `frappe` is created once
/// (`generate_hash(length=39)`) and then forced to equal the stored value; extra `frappe` rows are dropped.
/// `STANDARD_USERS` are skipped.
async fn set_frappe_social_login_userid(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    if is_standard_user(&name) {
        return Ok(());
    }
    let mut stored: Option<Value> = None;
    if !st.is_new() {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `userid` FROM `tabUser Social Login` WHERE `parent` = ? AND `provider` = 'frappe' \
             ORDER BY `creation` DESC LIMIT 1",
            &[Value::Str(name.clone())],
        )
        .await?;
        stored = rows
            .first()
            .and_then(|r| r.get("userid").cloned())
            .filter(pyval::truthy);
    }
    let table = st.doc.children.entry("social_logins".into()).or_default();
    let frappe_idx: Vec<usize> = table
        .iter()
        .enumerate()
        .filter(|(_, r)| row_str(r, "provider").as_deref() == Some("frappe"))
        .map(|(i, _)| i)
        .collect();
    if let Some(stored) = stored {
        if let Some(&first) = frappe_idx.first() {
            if let Some(row) = table.get_mut(first) {
                row.set("userid", stored);
            }
            for &i in frappe_idx[1..].iter().rev() {
                table.remove(i);
            }
        } else {
            set_social_login_userid(st, Value::Str(String::new()), Some(stored))?;
        }
    } else if frappe_idx.is_empty() {
        let hash = karat_core::random::generate_hash(39).map_err(FrappeError::internal)?;
        set_social_login_userid(st, Value::Str(String::new()), Some(Value::Str(hash)))?;
    }
    Ok(())
}

/// `set_social_login_userid("frappe", userid)` (966-972).
fn set_social_login_userid(
    st: &mut DocState,
    _username: Value,
    userid: Option<Value>,
) -> FrappeResult<()> {
    let metas = st.metas.clone();
    crate::child::append(
        &mut st.doc,
        &metas,
        "social_logins",
        Value::Json(json!({
            "provider": "frappe",
            "userid": userid.map_or(Json::Null, |v| v.to_json()),
        })),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_lower_python() {
        assert_eq!(strip_lower("  Foo@Example.COM \n"), "foo@example.com");
    }

    #[test]
    fn json_type_names() {
        assert_eq!(json_type_name(&json!("x")), "str");
        assert_eq!(json_type_name(&json!([])), "list");
    }
}
