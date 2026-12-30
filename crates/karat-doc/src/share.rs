//! `frappe/share.py` (M5 S14, C1 single owner of DocShare, M5-D13): `add_docshare` (used by `assign_to._add`,
//! S17 `share_with_self`, S19), `set_docshare_permission`, `check_share_permission`, `validate_user_access`,
//! `get_share_name`, and the share `notify_assignment`. The whitelisted methods (`frappe.share.add`, `set_permission`,
//! `get_users`) are in `karat-desk/src/timeline/share.rs`; the DocShare controller is in [`crate::docshare`].
//!
//! The flag `doc.flags.ignore_share_permission` (upstream argument `flags`) is carried as a scoped marker in
//! `ctx.ext` ([`IgnoreSharePermission`]) during the DocShare `save()`/`delete()` that this module runs, because
//! `DocFlags` belongs to another stage; the DocShare controller reads it through [`ignore_share_permission`].

use crate::DocState;
use crate::collab::{follow, notification};
use crate::pyval;
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_perm::check::{HasPerm, has_permission};

/// Rights given by `add_docshare` (keyword arguments `read, write, submit, share, everyone, notify`). `read` is always
/// 1 upstream ("always add read, since you are adding!").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocShareArgs {
    pub read: bool,
    pub write: bool,
    pub submit: bool,
    pub share: bool,
    pub everyone: bool,
    pub notify: bool,
}

/// The `cint(...)` values of the `add_docshare` arguments as is (the whitelisted method accepts `str | bool | int`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharePerms {
    pub write: i64,
    pub submit: i64,
    pub share: i64,
    pub everyone: i64,
    pub notify: i64,
    /// The `kwargs` for a DocType's custom ptypes (`get_doctype_ptype_map()[doctype]`, e.g. `User: impersonate`):
    /// `(ptype, cint(value))` for each ptype present in kwargs.
    pub custom: Vec<(String, i64)>,
}

impl From<DocShareArgs> for SharePerms {
    fn from(a: DocShareArgs) -> Self {
        Self {
            write: i64::from(a.write),
            submit: i64::from(a.submit),
            share: i64::from(a.share),
            everyone: i64::from(a.everyone),
            notify: i64::from(a.notify),
            custom: Vec::new(),
        }
    }
}

/// Marker `doc.flags.ignore_share_permission` for the DocShare that this module is saving/deleting.
#[derive(Debug, Clone, Copy, Default)]
pub struct IgnoreSharePermission(pub bool);

/// `self.flags.ignore_share_permission` for the DocShare controller.
pub fn ignore_share_permission(ctx: &Ctx) -> bool {
    ctx.ext.get::<IgnoreSharePermission>().is_some_and(|f| f.0)
}

/// Set the marker; return the previous value for [`restore_flag`].
fn set_flag(ctx: &mut Ctx, on: bool) -> Option<IgnoreSharePermission> {
    ctx.ext.insert(IgnoreSharePermission(on))
}

fn restore_flag(ctx: &mut Ctx, prev: Option<IgnoreSharePermission>) {
    match prev {
        Some(p) => {
            ctx.ext.insert(p);
        }
        None => {
            ctx.ext.remove::<IgnoreSharePermission>();
        }
    }
}

/// `frappe.utils.get_fullname(user)`: `None`/empty -> the session user.
pub async fn fullname(ctx: &mut Ctx, user: Option<&str>) -> FrappeResult<String> {
    let user = match user {
        Some(u) if !u.is_empty() => u.to_owned(),
        _ => ctx.user.clone(),
    };
    karat_auth::feed::get_fullname(ctx, &user).await
}

/// `frappe.bold(text)`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `validate_user_access(user, label)` (`share.py` 50-57): when the session user's User Permissions on the DocType
/// `User` hide `user`, the same error as for a user that does not exist:
/// `LinkValidationError: Could not find {label}: {user}`.
pub async fn validate_user_access(
    ctx: &mut Ctx,
    user: Option<&str>,
    label: &str,
) -> FrappeResult<()> {
    let session = ctx.user.clone();
    let perms = karat_perm::user_perm::get_user_permissions(ctx, &session).await?;
    let allowed = karat_perm::user_perm::get_allowed_docs_for_doctype(perms.get("User"), "User");
    if let Some(u) = user.filter(|u| !u.is_empty())
        && !allowed.is_empty()
        && !allowed.iter().any(|a| a.as_deref() == Some(u))
    {
        return Err(ctx.throw(
            ExcType::LinkValidationError,
            format!("Could not find {label}: {u}"),
        ));
    }
    Ok(())
}

/// `get_share_name(doctype, name, user, everyone)` (231-241): `frappe.db.get_value("DocShare", {...})` (the first
/// row in the default order of DocShare `creation desc`).
pub async fn get_share_name(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    user: Option<&str>,
    everyone: i64,
) -> FrappeResult<Option<String>> {
    let rows = if everyone != 0 {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocShare` WHERE `everyone` = 1 AND `share_name` = ? AND `share_doctype` = ? \
             ORDER BY `creation` DESC LIMIT 1",
            &[name.clone(), Value::from(doctype)],
        )
        .await?
    } else {
        // `{"user": None}` -> `user IS NULL` (`frappe.db.get_value` filter None).
        match user {
            Some(u) => {
                karat_db::sql(
                    &mut ctx.db,
                    "SELECT `name` FROM `tabDocShare` WHERE `user` = ? AND `share_name` = ? AND `share_doctype` = ? \
                     ORDER BY `creation` DESC LIMIT 1",
                    &[Value::from(u), name.clone(), Value::from(doctype)],
                )
                .await?
            }
            None => {
                karat_db::sql(
                    &mut ctx.db,
                    "SELECT `name` FROM `tabDocShare` WHERE `user` IS NULL AND `share_name` = ? AND `share_doctype` = ? \
                     ORDER BY `creation` DESC LIMIT 1",
                    &[name.clone(), Value::from(doctype)],
                )
                .await?
            }
        }
    };
    Ok(rows.first().and_then(|r| r.get("name")).map(pyval::cstr))
}

/// Document name as text for `has_permission(doc=name)` and messages.
fn name_text(name: &Value) -> String {
    pyval::cstr(name)
}

/// `check_share_permission(doctype, name, permissions=None, custom_perms=None)` (244-278). `permissions` = pairs
/// `(ptype, cint(value))`; empty = `None`.
pub async fn check_share_permission(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    permissions: &[(String, i64)],
    custom_perms: Option<&[String]>,
) -> FrappeResult<()> {
    let name_s = name_text(name);
    // `frappe.has_permission(doctype, ptype="share", doc=name)`.
    if !has_permission(ctx, HasPerm::new(doctype, "share").name(&name_s).quiet()).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            format!("No permission to share {doctype} {name_s}"),
        ));
    }
    if permissions.is_empty() {
        return Ok(());
    }
    let mut restricted: Vec<String> = ["read", "write", "submit"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    match custom_perms {
        Some(c) => restricted.extend(c.iter().cloned()),
        None => {
            let map = karat_perm::rights::doctype_ptype_map(ctx).await?;
            restricted.extend(map.get(doctype).cloned().unwrap_or_default());
        }
    }
    // `frappe.get_doc(doctype, name)`: not found -> DoesNotExistError.
    let Some(loaded) = crate::load::get_doc_by(ctx, doctype, name, false).await? else {
        return Err(crate::load::not_found(ctx, doctype, &name_s));
    };
    for ptype in &restricted {
        let wanted = permissions
            .iter()
            .find(|(p, _)| p == ptype)
            .is_some_and(|(_, v)| *v != 0);
        if wanted
            && !has_permission(ctx, HasPerm::new(doctype, ptype).doc(&loaded.doc).quiet()).await?
        {
            return Err(ctx.throw(
                ExcType::PermissionError,
                format!(
                    "You cannot share `{ptype}` on {doctype} `{name_s}` as you do not have `{ptype}` permission on `{doctype}`"
                ),
            ));
        }
    }
    Ok(())
}

/// `get_title(doctype, docname, title_field=None)` (`notification_log.py` 121-127): `meta.get_title_field()`
/// (`title_field`, then the field `title`, then `name`); `name` -> docname; otherwise the field value or docname.
pub async fn get_title(ctx: &mut Ctx, doctype: &str, docname: &Value) -> FrappeResult<String> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let mut field = meta
        .attrs
        .get("title_field")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    if field.is_none() && meta.has_field("title") {
        field = Some("title".to_owned());
    }
    let field = field.unwrap_or_else(|| "name".to_owned());
    if field == "name" {
        return Ok(pyval::cstr(docname));
    }
    let sql = format!(
        "SELECT {} AS v FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&field),
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(docname)).await?;
    Ok(match rows.first().and_then(|r| r.get("v")) {
        Some(v) if pyval::truthy(v) => pyval::cstr(v),
        _ => pyval::cstr(docname),
    })
}

/// `get_title_html(title)`.
pub fn get_title_html(title: &str) -> String {
    format!("<b class=\"subject-title\">{title}</b>")
}

/// `notify_assignment(shared_by, doctype, doc_name, everyone, notify=0)` (`share.py` 281-302): a `Share` Notification
/// Log to the user who receives the share (the first argument, its upstream name is misleading) through a job.
pub async fn notify_assignment(
    ctx: &mut Ctx,
    shared_by: &str,
    doctype: &str,
    doc_name: &Value,
    everyone: i64,
    notify: i64,
) -> FrappeResult<()> {
    if shared_by.is_empty()
        || doctype.is_empty()
        || !pyval::truthy(doc_name)
        || everyone != 0
        || notify == 0
    {
        return Ok(());
    }
    let title = get_title(ctx, doctype, doc_name).await?;
    let reference_user = fullname(ctx, None).await?;
    let message = format!(
        "{} shared a document {} {} with you",
        bold(&reference_user),
        bold(doctype),
        get_title_html(&title)
    );
    let doc = serde_json::json!({
        "type": "Share",
        "document_type": doctype,
        "subject": message,
        "document_name": doc_name.to_json(),
        "from_user": ctx.user.clone(),
    });
    let users = notification::split_users(shared_by);
    notification::enqueue_create_notification(ctx, &users, &doc).await
}

/// `frappe.get_cached_value("User", user, field)` truthy.
async fn user_flag(ctx: &mut Ctx, user: &str, field: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT {} AS v FROM `tabUser` WHERE `name` = ?",
        karat_db::quote_ident(field)
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(user)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("v"))
        .is_some_and(pyval::truthy))
}

/// Save the DocShare with the marker `ignore_share_permission` (`doc.flags.update(flags)`).
async fn save_docshare(ctx: &mut Ctx, st: &mut DocState, ignore_share: bool) -> FrappeResult<()> {
    let prev = set_flag(ctx, ignore_share);
    let r = if st.is_new() {
        Box::pin(crate::lifecycle::insert(ctx, st)).await
    } else {
        Box::pin(crate::lifecycle::save(ctx, st)).await
    };
    restore_flag(ctx, prev);
    r
}

/// `add_docshare(doctype, name, user=None, read=1, write=0, submit=0, share=0, everyone=0, flags=None, notify=0,
/// **kwargs)` (`share.py` 60-101) with the `cint` values as is.
pub async fn add_docshare_with(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    user: Option<&str>,
    perms: &SharePerms,
    ignore_share_permission: bool,
) -> FrappeResult<DocState> {
    let user = match user {
        Some(u) if !u.is_empty() => u.to_owned(),
        _ => ctx.user.clone(),
    };
    let mut share_perms: Vec<(String, i64)> = vec![
        ("read".to_owned(), 1),
        ("write".to_owned(), perms.write),
        ("submit".to_owned(), perms.submit),
        ("share".to_owned(), perms.share),
    ];
    let map = karat_perm::rights::doctype_ptype_map(ctx).await?;
    let custom_perms: Vec<String> = map.get(doctype).cloned().unwrap_or_default();
    if !perms.custom.is_empty() {
        for ptype in &custom_perms {
            if let Some((_, v)) = perms.custom.iter().find(|(p, _)| p == ptype) {
                share_perms.push((ptype.clone(), *v));
            }
        }
    }
    if !ignore_share_permission {
        check_share_permission(ctx, doctype, name, &share_perms, Some(&custom_perms)).await?;
    }
    let mut st = match get_share_name(ctx, doctype, name, Some(&user), perms.everyone).await? {
        Some(share_name) => {
            match crate::load::get_doc(ctx, "DocShare", &share_name, false).await? {
                Some(l) => DocState::from_loaded(l.doc, l.metas),
                None => return Err(crate::load::not_found(ctx, "DocShare", &share_name)),
            }
        }
        None => {
            let mut st = DocState::new_doc(ctx, "DocShare").await?;
            st.doc.set("user", Value::from(user.as_str()));
            st.doc.set("share_doctype", Value::from(doctype));
            st.doc.set("share_name", name.clone());
            st.doc.set("everyone", Value::Int(perms.everyone));
            st
        }
    };
    for (k, v) in &share_perms {
        st.doc.set(k.as_str(), Value::Int(*v));
    }
    st.flags.ignore_permissions = true;
    save_docshare(ctx, &mut st, ignore_share_permission).await?;
    notify_assignment(ctx, &user, doctype, name, perms.everyone, perms.notify).await?;
    let name_s = name_text(name);
    if (user != name_s || doctype != "User")
        && user_flag(ctx, &user, "follow_shared_documents").await?
    {
        follow::follow_document(ctx, doctype, &name_s, &user).await?;
    }
    Ok(st)
}

/// `add_docshare(...)` (wave 2 interface, interfaces.md section 10); `ignore_permissions` =
/// `flags={"ignore_share_permission": True}`.
pub async fn add_docshare(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    user: Option<&str>,
    args: DocShareArgs,
    ignore_permissions: bool,
) -> FrappeResult<Document> {
    let st = add_docshare_with(
        ctx,
        doctype,
        &Value::from(name),
        user,
        &SharePerms::from(args),
        ignore_permissions,
    )
    .await?;
    Ok(st.doc)
}

/// `set_docshare_permission(doctype, name, user, permission_to, value=1, everyone=0, flags=None)` (126-160).
/// Raw `value` (`str | bool | int`): the permission check uses `{permission_to: value}` when `cint(value)`, then
/// `value = int(value)` after `get_share_name` (upstream error order). `None` = the share no longer exists (or never
/// existed).
#[allow(clippy::too_many_arguments)]
pub async fn set_docshare_permission(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    user: Option<&str>,
    permission_to: &str,
    value: &serde_json::Value,
    everyone: i64,
    ignore_share_permission: bool,
) -> FrappeResult<Option<DocState>> {
    if !ignore_share_permission {
        let v = karat_core::pystr::cint(value);
        let permissions: Vec<(String, i64)> = if v != 0 {
            vec![(permission_to.to_owned(), v)]
        } else {
            Vec::new()
        };
        check_share_permission(ctx, doctype, name, &permissions, None).await?;
    }
    let share_name = get_share_name(ctx, doctype, name, user, everyone).await?;
    let value = py_int(value)?;
    let Some(share_name) = share_name else {
        if value == 0 {
            return Ok(None);
        }
        // `add_docshare(doctype, name, user, everyone=everyone, **{permission_to: 1}, flags=flags)`.
        match permission_to {
            "doctype" | "name" | "user" => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("add_docshare() got multiple values for argument '{permission_to}'"),
                ));
            }
            "everyone" | "flags" => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "add_docshare() got multiple values for keyword argument '{permission_to}'"
                    ),
                ));
            }
            _ => {}
        }
        let mut perms = SharePerms {
            everyone,
            ..SharePerms::default()
        };
        match permission_to {
            "read" => {}
            "write" => perms.write = 1,
            "submit" => perms.submit = 1,
            "share" => perms.share = 1,
            "notify" => perms.notify = 1,
            other => perms.custom.push((other.to_owned(), 1)),
        }
        let st = Box::pin(add_docshare_with(
            ctx,
            doctype,
            name,
            user,
            &perms,
            ignore_share_permission,
        ))
        .await?;
        return Ok(Some(st));
    };
    let Some(loaded) = crate::load::get_doc(ctx, "DocShare", &share_name, false).await? else {
        return Err(crate::load::not_found(ctx, "DocShare", &share_name));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.flags.ignore_permissions = true;
    st.doc.set(permission_to, Value::Int(value));
    if value == 0 && permission_to == "read" {
        for f in ["read", "write", "submit", "share"] {
            st.doc.set(f, Value::Int(0));
        }
    }
    save_docshare(ctx, &mut st, ignore_share_permission).await?;
    let any = ["read", "write", "submit", "share"]
        .iter()
        .any(|f| st.doc.get(f).is_some_and(pyval::truthy));
    if !any {
        // `share.delete()` = `frappe.delete_doc(..., ignore_permissions=False, flags=share.flags)`: the flags carry
        // `ignore_permissions=True` (set above) and `ignore_share_permission`.
        let opts = crate::delete::DeleteOpts {
            ignore_permissions: true,
            ..crate::delete::DeleteOpts::default()
        };
        let prev = set_flag(ctx, ignore_share_permission);
        let r = Box::pin(crate::delete::delete_doc(
            ctx,
            "DocShare",
            &Value::from(share_name.as_str()),
            &opts,
        ))
        .await;
        restore_flag(ctx, prev);
        r?;
        return Ok(None);
    }
    Ok(Some(st))
}

/// Python `int(value)` for `value: str | bool | int` (`set_docshare_permission`: `value = int(value)`): text through
/// `int()` base 10 (failure -> `ValueError: invalid literal for int() with base 10: '<repr>'`).
pub fn py_int(value: &serde_json::Value) -> FrappeResult<i64> {
    use serde_json::Value as J;
    match value {
        J::Bool(b) => Ok(i64::from(*b)),
        J::Number(n) => n
            .as_i64()
            .ok_or_else(|| FrappeError::new(ExcType::ValueError, format!("int() is not i64: {n}"))),
        J::String(s) => karat_core::pystr::py_int_str(s).ok_or_else(|| {
            FrappeError::new(
                ExcType::ValueError,
                format!(
                    "invalid literal for int() with base 10: {}",
                    karat_core::pyrepr::py_repr_str(s)
                        .chars()
                        .take(200)
                        .collect::<String>()
                ),
            )
        }),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{other}'"
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn int_python() {
        assert_eq!(py_int(&json!("1")).unwrap(), 1);
        assert_eq!(py_int(&json!(" 0 ")).unwrap(), 0);
        assert_eq!(py_int(&json!(true)).unwrap(), 1);
        assert_eq!(py_int(&json!(0)).unwrap(), 0);
        let e = py_int(&json!("true")).unwrap_err();
        assert_eq!(e.exc, ExcType::ValueError);
        assert_eq!(e.message, "invalid literal for int() with base 10: 'true'");
    }

    #[test]
    fn notification_text() {
        assert_eq!(bold("A"), "<strong>A</strong>");
        assert_eq!(get_title_html("t"), "<b class=\"subject-title\">t</b>");
        let p = SharePerms::from(DocShareArgs {
            write: true,
            notify: true,
            ..DocShareArgs::default()
        });
        assert_eq!((p.write, p.submit, p.notify), (1, 0, 1));
    }
}
