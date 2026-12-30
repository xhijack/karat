//! Writing the permission rules of Role Permission Manager (M5 S15, FR-DESK-9, docs/m5/users.md 2.5):
//!
//! | Function | Upstream |
//! | --- | --- |
//! | [`setup_custom_perms`], [`copy_perms`] | `frappe/permissions.py:setup_custom_perms` 701-705, `copy_perms` 748-753 |
//! | [`add_permission`] | `permissions.py:add_permission` 708-745 |
//! | [`update_permission_property`] | `permissions.py:update_permission_property` 674-698 |
//! | [`reset_perms`] | `permissions.py:reset_perms` 756-762 |
//! | [`validate_permissions_for_doctype`] | `core/doctype/doctype/doctype.py:validate_permissions_for_doctype` 1949-1958 |
//! | [`clear_permissions_cache`] | `doctype.py:clear_permissions_cache` 1961-1967 |
//! | [`validate_permissions`] | `doctype.py:validate_permissions` 1970-2104 |
//!
//! `validate_permissions_for_doctype` is **narrow**: upstream loads the DocType document
//! (`frappe.get_doc("DocType", dt)`, the DocType controller is not ported yet, S-DOC-12), then only uses the header
//! (`issingle`, `is_submittable`, `allow_import`, `custom`) and the child rows `permissions` = **standard DocPerm**
//! (not the Custom DocPerm that was just changed; docs/m5/users.md J9, replicated), `validate_permissions` on those
//! rows, `perm.db_update()` per row, then `clear_permissions_cache`. Karat reads the header from `tabDocType` and the
//! rows from `tabDocPerm` (order `idx`, like `load_children_from_db`), and writes back the columns that
//! `validate_permissions` changes (upstream writes the other columns with the same values).

use crate::{DocState, delete, lifecycle};
use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeResult, MsgPrint, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, run_list};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

const CUSTOM_DOCPERM: &str = crate::custom_docperm::DOCTYPE;
/// `permissions.py:ALL_USER_ROLE`, `SYSTEM_USER_ROLE`.
const ALL_USER_ROLE: &str = "All";
const SYSTEM_USER_ROLE: &str = "Desk User";
/// `permissions.py:AUTOMATIC_ROLES`.
const AUTOMATIC_ROLES: [&str; 4] = ["Guest", "All", "Desk User", "Administrator"];

/// `frappe.db.exists("Custom DocPerm", dict(parent=parent))`.
async fn custom_docperm_exists(ctx: &mut Ctx, parent: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom DocPerm` WHERE `parent` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(parent)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `setup_custom_perms(parent)`: no Custom DocPerm for that DocType yet -> [`copy_perms`] and `True`; otherwise
/// `None` (false).
pub async fn setup_custom_perms(ctx: &mut Ctx, parent: &str) -> FrappeResult<bool> {
    if custom_docperm_exists(ctx, parent).await? {
        return Ok(false);
    }
    copy_perms(ctx, parent).await?;
    Ok(true)
}

/// `copy_perms(parent)`: every row of `frappe.get_all("DocPerm", fields="*", filters=dict(parent=parent))` (default
/// order of `get_all`) -> `frappe.new_doc("Custom DocPerm").update(d).insert(ignore_permissions=True)`. The `name`,
/// `creation`, and `owner` of the DocPerm row are replaced by `set_new_name` (autoname hash) and
/// `set_user_and_timestamp`; `idx`, the rights, `if_owner`, `mask`, `impersonate` are copied;
/// `parentfield`/`parenttype` are not columns of Custom DocPerm.
pub async fn copy_perms(ctx: &mut Ctx, parent: &str) -> FrappeResult<()> {
    let args = ExecuteArgs::new()
        .set("fields", json!("*"))
        .set("filters", json!({ "parent": parent }));
    let rows = run_list(&mut CtxEnv::new(ctx), "DocPerm", args).await?;
    for d in rows {
        let mut st = DocState::new_doc(ctx, CUSTOM_DOCPERM).await?;
        let values: IndexMap<String, Value> = d.into_iter().collect();
        crate::child::update_values(&mut st.doc, &st.metas, values)?;
        st.flags.ignore_permissions = true;
        lifecycle::insert(ctx, &mut st).await?;
    }
    Ok(())
}

/// `frappe.db.get_value("Custom DocPerm", filters)` = the name of the first rule `ORDER BY creation DESC`
/// (`database.py:get_values`, `order_by="creation"`).
async fn first_custom_docperm(
    ctx: &mut Ctx,
    parent: &str,
    role: &Json,
    permlevel: &Json,
    if_owner: Option<&Json>,
) -> FrappeResult<Option<String>> {
    let names = custom_docperms(ctx, parent, role, permlevel, if_owner, true).await?;
    Ok(names.into_iter().next())
}

/// `frappe.db.get_values("Custom DocPerm", {parent, role, permlevel[, if_owner]})` (`ORDER BY creation DESC`).
async fn custom_docperms(
    ctx: &mut Ctx,
    parent: &str,
    role: &Json,
    permlevel: &Json,
    if_owner: Option<&Json>,
    first_only: bool,
) -> FrappeResult<Vec<String>> {
    let mut sql = String::from(
        "SELECT `name` FROM `tabCustom DocPerm` WHERE `parent` = ? AND `role` = ? AND `permlevel` = ?",
    );
    let mut params = vec![
        Value::from(parent),
        crate::pyval::from_json(role),
        crate::pyval::from_json(permlevel),
    ];
    if let Some(v) = if_owner {
        sql.push_str(" AND `if_owner` = ?");
        params.push(crate::pyval::from_json(v));
    }
    sql.push_str(" ORDER BY `creation` DESC");
    if first_only {
        sql.push_str(" LIMIT 1");
    }
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect())
}

/// `add_permission(doctype, role, permlevel=0, ptype=None)`: `setup_custom_perms`; when a rule
/// `(parent, role, permlevel, if_owner=0)` already exists -> alert "Rule for this doctype, role, permlevel and if-owner
/// combination already exists." and done; otherwise
/// `frappe.get_doc({"doctype": "Custom DocPerm", "__islocal": 1, "parent": doctype, "parenttype": "DocType",
/// "parentfield": "permissions", "role": role, "permlevel": permlevel, ptype: 1}) .save()` (checks the session user's
/// `create` permission), then [`validate_permissions_for_doctype`]. Returns the rule name.
pub async fn add_permission(
    ctx: &mut Ctx,
    doctype: &str,
    role: &Json,
    permlevel: &Json,
    ptype: Option<&str>,
) -> FrappeResult<Option<String>> {
    setup_custom_perms(ctx, doctype).await?;
    if first_custom_docperm(ctx, doctype, role, permlevel, Some(&json!(0)))
        .await?
        .is_some()
    {
        ctx.msgprint(
            MsgPrint::new(
                "Rule for this doctype, role, permlevel and if-owner combination already exists.",
            )
            .alert(),
        )?;
        return Ok(None);
    }
    let ptype = ptype.filter(|p| !p.is_empty()).unwrap_or("read");
    let mut values: IndexMap<String, Value> = IndexMap::new();
    values.insert("__islocal".into(), Value::Int(1));
    values.insert("parent".into(), Value::from(doctype));
    values.insert("parenttype".into(), Value::from("DocType"));
    values.insert("parentfield".into(), Value::from("permissions"));
    values.insert("role".into(), crate::pyval::from_json(role));
    values.insert("permlevel".into(), crate::pyval::from_json(permlevel));
    values.insert(ptype.to_owned(), Value::Int(1));
    let mut st = DocState::from_values(ctx, CUSTOM_DOCPERM, values).await?;
    lifecycle::save(ctx, &mut st).await?;
    validate_permissions_for_doctype(ctx, doctype, false, false).await?;
    Ok(st.doc.name().map(str::to_owned))
}

/// `update_permission_property(doctype, role, permlevel, ptype, value=None, validate=True, if_owner=0)`:
/// `setup_custom_perms`, then the **newest** rule `(parent, role, permlevel)` without an `if_owner` filter
/// (docs/m5/users.md J10, replicated) gets `{ptype: value}` through
/// [`crate::custom_docperm::update_custom_docperm`], then [`validate_permissions_for_doctype`] when `validate`.
/// Returns the result of `setup_custom_perms` (`True` when just copied).
pub async fn update_permission_property(
    ctx: &mut Ctx,
    doctype: &str,
    role: &Json,
    permlevel: &Json,
    ptype: &str,
    value: &Json,
    validate: bool,
) -> FrappeResult<bool> {
    let out = setup_custom_perms(ctx, doctype).await?;
    if let Some(name) = first_custom_docperm(ctx, doctype, role, permlevel, None).await? {
        let mut values = Map::new();
        values.insert(ptype.to_owned(), value.clone());
        crate::custom_docperm::update_custom_docperm(ctx, &name, &values).await?;
    }
    if validate {
        validate_permissions_for_doctype(ctx, doctype, false, false).await?;
    }
    Ok(out)
}

/// `frappe.delete_doc("Custom DocPerm", name, ignore_permissions=True, force=True)`.
async fn delete_custom_docperm(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let opts = delete::DeleteOpts {
        force: true,
        ignore_permissions: true,
        ..Default::default()
    };
    delete::delete_doc(ctx, CUSTOM_DOCPERM, &Value::from(name), &opts).await?;
    Ok(())
}

/// Body of `permission_manager.remove` after `only_for`: `setup_custom_perms`; delete all rules `(parent, role,
/// permlevel, if_owner)`; when no rule is left for that DocType -> throw "There must be atleast one permission
/// rule." with the title "Cannot Remove" (the rollback also undoes the copy made by `setup_custom_perms`, J11); then
/// `validate_permissions_for_doctype(doctype, for_remove=True, alert=True)`.
pub async fn remove_permission(
    ctx: &mut Ctx,
    doctype: &str,
    role: &Json,
    permlevel: &Json,
    if_owner: &Json,
) -> FrappeResult<()> {
    setup_custom_perms(ctx, doctype).await?;
    for name in custom_docperms(ctx, doctype, role, permlevel, Some(if_owner), false).await? {
        delete_custom_docperm(ctx, &name).await?;
    }
    if !custom_docperm_exists(ctx, doctype).await? {
        return Err(ctx.throw_with(
            MsgPrint::new("There must be atleast one permission rule.").title("Cannot Remove"),
        ));
    }
    validate_permissions_for_doctype(ctx, doctype, true, true).await
}

/// `desk/notifications.py:delete_notification_count_for(doctype)`: `frappe.cache.delete_key("notification_count:"
/// + doctype)`.
async fn delete_notification_count_for(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let key = format!("notification_count:{doctype}");
    crate::cache_keys::delete(ctx, &[key.as_str()]).await
}

/// `reset_perms(doctype)`: `delete_notification_count_for`, then delete all Custom DocPerm of that DocType
/// (`frappe.get_all(..., pluck="name")`, default order; `force`, `ignore_permissions`).
pub async fn reset_perms(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    delete_notification_count_for(ctx, doctype).await?;
    let args = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set("filters", json!({ "parent": doctype }));
    let rows = run_list(&mut CtxEnv::new(ctx), CUSTOM_DOCPERM, args).await?;
    for r in rows {
        if let Some(Value::Str(name)) = r.get("name") {
            let name = name.clone();
            delete_custom_docperm(ctx, &name).await?;
        }
    }
    Ok(())
}

/// `clear_permissions_cache(doctype)`: `frappe.clear_cache(doctype=doctype)`, `delete_notification_count_for`, and
/// `clear_user_cache()` without a user (all `user_cache_keys` hashes, `defaults::*`, `clear_global_cache`).
pub async fn clear_permissions_cache(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    karat_meta::cache::clear_doctype_cache(ctx, doctype).await?;
    delete_notification_count_for(ctx, doctype).await?;
    karat_auth::session::clear_user_cache_all(ctx).await?;
    Ok(())
}

/// The DocType document header that `validate_permissions` reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocTypeHeader {
    pub name: String,
    pub issingle: bool,
    pub is_submittable: bool,
    pub allow_import: bool,
    pub custom: bool,
}

/// Session context of `validate_permission_for_all_role`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValidateEnv {
    pub is_administrator: bool,
    /// `frappe.get_all("Role", filters={"is_custom": 1})` (only read for a custom DocType).
    pub custom_roles: Vec<String>,
}

/// Result of [`validate_permissions`]: the messages that do not raise (in order of appearance) and the numbers of the
/// changed rows (columns written back by `db_update`).
#[derive(Debug, Clone, Default)]
pub struct Validated {
    pub messages: Vec<MsgPrint>,
    pub changed: Vec<(usize, Vec<String>)>,
}

/// `cint(d.<key>)` on a DocPerm row.
fn cint(row: &IndexMap<String, Value>, key: &str) -> i64 {
    karat_core::meta::value_cint(row.get(key))
}

fn s(row: &IndexMap<String, Value>, key: &str) -> String {
    match row.get(key) {
        Some(Value::Str(v)) => v.clone(),
        Some(Value::Null) | None => "None".to_owned(),
        Some(other) => crate::pyval::cstr(other),
    }
}

/// `permlevel` as Python text (`str(d.permlevel)`: int -> number).
fn level_text(row: &IndexMap<String, Value>) -> String {
    match row.get("permlevel") {
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Null) | None => "None".to_owned(),
        Some(other) => crate::pyval::cstr(other),
    }
}

/// `doctype.py:validate_permissions(doctype, for_remove, alert)` on the `permissions` rows (pure; the rows are changed
/// in place). `Err(message, title)` = `frappe.throw` (ValidationError).
pub fn validate_permissions(
    header: &DocTypeHeader,
    permissions: &mut [IndexMap<String, Value>],
    for_remove: bool,
    alert: bool,
    env: &ValidateEnv,
) -> Result<Validated, (String, Option<String>)> {
    let mut out = Validated::default();
    if permissions.is_empty() && alert {
        out.messages.push(
            MsgPrint::new("No Permissions Specified")
                .alert()
                .indicator("orange"),
        );
    }
    let get_txt = |d: &IndexMap<String, Value>| {
        format!(
            "For {} at level {} in {} in row {}",
            s(d, "role"),
            level_text(d),
            s(d, "parent"),
            cint(d, "idx")
        )
    };
    let doctype_str = format!("DocType ({})", header.name);
    for i in 0..permissions.len() {
        let mut changed: Vec<String> = Vec::new();
        // `if not d.permlevel: d.permlevel = 0`.
        if cint(&permissions[i], "permlevel") == 0
            && !matches!(permissions[i].get("permlevel"), Some(Value::Int(0)))
        {
            permissions[i].insert("permlevel".into(), Value::Int(0));
            changed.push("permlevel".into());
        }
        let d = permissions[i].clone();
        // check_atleast_one_set
        if ["select", "read", "write", "submit", "cancel", "create"]
            .iter()
            .all(|k| cint(&d, k) == 0)
        {
            return Err((format!("{}: No basic permissions set", get_txt(&d)), None));
        }
        if !for_remove {
            // check_double: role, permlevel, and if_owner equal those of another row.
            let similar = permissions.iter().enumerate().any(|(j, p)| {
                j != i
                    && p.get("role") == d.get("role")
                    && cint(p, "permlevel") == cint(&d, "permlevel")
                    && cint(p, "if_owner") == cint(&d, "if_owner")
            });
            if similar {
                return Err((
                    format!(
                        "{}: Only one rule allowed with the same Role, Level and If Owner",
                        get_txt(&d)
                    ),
                    None,
                ));
            }
            // check_permission_dependency
            if cint(&d, "cancel") != 0 && cint(&d, "submit") == 0 {
                return Err((
                    format!("{}: Cannot set Cancel without Submit", get_txt(&d)),
                    None,
                ));
            }
            if (cint(&d, "submit") != 0 || cint(&d, "cancel") != 0 || cint(&d, "amend") != 0)
                && cint(&d, "write") == 0
            {
                return Err((
                    format!(
                        "{}: Cannot set Submit, Cancel, Amend without Write",
                        get_txt(&d)
                    ),
                    None,
                ));
            }
            if cint(&d, "amend") != 0 && cint(&d, "write") == 0 {
                return Err((
                    format!("{}: Cannot set Amend without Cancel", get_txt(&d)),
                    None,
                ));
            }
            if cint(&d, "import") != 0 && cint(&d, "create") == 0 {
                return Err((
                    format!("{}: Cannot set Import without Create", get_txt(&d)),
                    None,
                ));
            }
            // check_if_submittable
            if cint(&d, "submit") != 0 && !header.is_submittable {
                return Err((
                    format!(
                        "{}: Cannot set Assign Submit if not Submittable",
                        get_txt(&d)
                    ),
                    None,
                ));
            } else if cint(&d, "amend") != 0 && !header.is_submittable {
                return Err((
                    format!(
                        "{}: Cannot set Assign Amend if not Submittable",
                        get_txt(&d)
                    ),
                    None,
                ));
            }
            // check_if_importable
            if cint(&d, "import") != 0 && !header.allow_import {
                return Err((
                    format!(
                        "{}: Cannot set import as {} is not importable",
                        get_txt(&d),
                        doctype_str
                    ),
                    None,
                ));
            }
        }
        // check_level_zero_is_set
        let role = s(&d, "role");
        if cint(&d, "permlevel") > 0 && role != ALL_USER_ROLE && role != SYSTEM_USER_ROLE {
            let has_zero = permissions.iter().enumerate().any(|(j, p)| {
                j != i && p.get("role") == d.get("role") && cint(p, "permlevel") == 0
            });
            if !has_zero {
                return Err((
                    format!(
                        "{}: Permission at level 0 must be set before higher levels are set",
                        get_txt(&d)
                    ),
                    None,
                ));
            }
            for invalid in ["create", "submit", "cancel", "amend"] {
                if cint(&permissions[i], invalid) != 0 {
                    permissions[i].insert(invalid.into(), Value::Int(0));
                    changed.push(invalid.into());
                }
            }
        }
        // remove_rights_for_single
        if header.issingle && cint(&permissions[i], "report") != 0 {
            out.messages
                .push(MsgPrint::new("Report cannot be set for Single types"));
            for k in ["report", "import", "export"] {
                permissions[i].insert(k.into(), Value::Int(0));
                changed.push(k.into());
            }
        }
        // validate_permission_for_all_role
        if !env.is_administrator && header.custom {
            let bad = AUTOMATIC_ROLES.contains(&role.as_str()) || env.custom_roles.contains(&role);
            if bad {
                return Err((
                    format!(
                        "Row # {}: Non administrator user can not set the role <strong>{}</strong> to the custom \
                         doctype",
                        cint(&d, "idx"),
                        role
                    ),
                    Some("Permissions Error".into()),
                ));
            }
        }
        if !changed.is_empty() {
            changed.dedup();
            out.changed.push((i, changed));
        }
    }
    Ok(out)
}

/// Narrow `validate_permissions_for_doctype(doctype, for_remove=False, alert=False)` (see the module introduction).
pub async fn validate_permissions_for_doctype(
    ctx: &mut Ctx,
    doctype: &str,
    for_remove: bool,
    alert: bool,
) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `issingle`, `is_submittable`, `allow_import`, `custom` FROM `tabDocType` WHERE `name` = ?",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(h) = rows.first() else {
        // `frappe.get_doc("DocType", doctype)`: `DoesNotExistError` "DocType <dt> not found".
        return Err(crate::load::not_found(ctx, "DocType", doctype));
    };
    let truthy = |r: &Row, k: &str| karat_core::meta::value_cint(r.get(k)) != 0;
    let header = DocTypeHeader {
        name: match h.get("name") {
            Some(Value::Str(n)) => n.clone(),
            _ => doctype.to_owned(),
        },
        issingle: truthy(h, "issingle"),
        is_submittable: truthy(h, "is_submittable"),
        allow_import: truthy(h, "allow_import"),
        custom: truthy(h, "custom"),
    };
    let mut perms: Vec<IndexMap<String, Value>> = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabDocPerm` WHERE `parent` = ? AND `parenttype` = 'DocType' AND `parentfield` = 'permissions' \
         ORDER BY `idx` ASC",
        &[Value::from(header.name.as_str())],
    )
    .await?
    .into_iter()
    .map(|r| r.into_iter().collect())
    .collect();
    let env = ValidateEnv {
        is_administrator: ctx.user == "Administrator",
        custom_roles: if header.custom && ctx.user != "Administrator" {
            let a = ExecuteArgs::new()
                .set("filters", json!({ "is_custom": 1 }))
                .set("fields", json!(["name"]));
            run_list(&mut CtxEnv::new(ctx), "Role", a)
                .await?
                .into_iter()
                .filter_map(|r| match r.get("name") {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        },
    };
    let validated = match validate_permissions(&header, &mut perms, for_remove, alert, &env) {
        Ok(v) => v,
        Err((msg, title)) => {
            let mut m = MsgPrint::new(msg);
            if let Some(t) = title {
                m = m.title(t);
            }
            return Err(ctx.throw_with(m.raise(ExcType::ValidationError)));
        }
    };
    for m in validated.messages {
        ctx.msgprint(m)?;
    }
    // `perm.db_update()` per row: changed columns are written back (the other columns keep the same values).
    for (i, cols) in validated.changed {
        let Some(row) = perms.get(i) else { continue };
        let sets: Vec<String> = cols
            .iter()
            .map(|c| format!("{} = ?", karat_db::quote_ident(c)))
            .collect();
        let mut params: Vec<Value> = cols
            .iter()
            .map(|c| row.get(c).cloned().unwrap_or(Value::Null))
            .collect();
        params.push(row.get("name").cloned().unwrap_or(Value::Null));
        let sql = format!(
            "UPDATE `tabDocPerm` SET {} WHERE `name` = ?",
            sets.join(", ")
        );
        karat_db::sql(&mut ctx.db, &sql, &params).await?;
    }
    clear_permissions_cache(ctx, &header.name).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(role: &str, level: i64, idx: i64, perms: &[(&str, i64)]) -> IndexMap<String, Value> {
        let mut r = IndexMap::new();
        r.insert("name".into(), Value::from(format!("p{idx}").as_str()));
        r.insert("parent".into(), Value::from("KT X"));
        r.insert("idx".into(), Value::Int(idx));
        r.insert("role".into(), Value::from(role));
        r.insert("permlevel".into(), Value::Int(level));
        for k in [
            "select", "read", "write", "create", "submit", "cancel", "amend", "report", "import",
            "export", "if_owner",
        ] {
            r.insert(k.into(), Value::Int(0));
        }
        for (k, v) in perms {
            r.insert((*k).into(), Value::Int(*v));
        }
        r
    }

    fn header() -> DocTypeHeader {
        DocTypeHeader {
            name: "KT X".into(),
            ..Default::default()
        }
    }

    fn admin() -> ValidateEnv {
        ValidateEnv {
            is_administrator: true,
            custom_roles: Vec::new(),
        }
    }

    #[test]
    fn no_basic_rights_and_duplicate_rules() {
        let mut p = vec![row("KT User", 0, 1, &[("report", 1)])];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert_eq!(
            e.0,
            "For KT User at level 0 in KT X in row 1: No basic permissions set"
        );
        let mut p = vec![
            row("KT User", 0, 1, &[("read", 1)]),
            row("KT User", 0, 2, &[("read", 1)]),
        ];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert_eq!(
            e.0,
            "For KT User at level 0 in KT X in row 1: Only one rule allowed with the same Role, Level and If Owner"
        );
        // for_remove skips check_double.
        assert!(validate_permissions(&header(), &mut p, true, false, &admin()).is_ok());
    }

    #[test]
    fn submittable_and_import_dependencies() {
        let mut p = vec![row("KT User", 0, 1, &[("read", 1), ("cancel", 1)])];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert!(e.0.ends_with("Cannot set Cancel without Submit"));
        let mut p = vec![row(
            "KT User",
            0,
            1,
            &[("read", 1), ("write", 1), ("submit", 1)],
        )];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert!(e.0.ends_with("Cannot set Assign Submit if not Submittable"));
        let mut p = vec![row(
            "KT User",
            0,
            1,
            &[("read", 1), ("create", 1), ("import", 1)],
        )];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert_eq!(
            e.0,
            "For KT User at level 0 in KT X in row 1: Cannot set import as DocType (KT X) is not importable"
        );
        let mut p = vec![row("KT User", 0, 1, &[("read", 1), ("import", 1)])];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert!(e.0.ends_with("Cannot set Import without Create"));
    }

    #[test]
    fn high_level_needs_level_zero_and_rights_dropped() {
        let mut p = vec![row("KT User", 1, 1, &[("read", 1), ("create", 1)])];
        let e = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap_err();
        assert!(e.0.ends_with("Permission at level 0 must be set before higher levels are set"));
        let mut p = vec![
            row("KT User", 0, 1, &[("read", 1)]),
            row("KT User", 1, 2, &[("read", 1), ("create", 1)]),
        ];
        let v = validate_permissions(&header(), &mut p, false, false, &admin()).unwrap();
        assert_eq!(v.changed, vec![(1, vec!["create".to_owned()])]);
        assert_eq!(p[1].get("create"), Some(&Value::Int(0)));
        // The roles `All` and `Desk User` do not need level 0.
        let mut p = vec![row("All", 1, 1, &[("read", 1)])];
        assert!(validate_permissions(&header(), &mut p, false, false, &admin()).is_ok());
    }

    #[test]
    fn single_report_and_empty_alert() {
        let h = DocTypeHeader {
            issingle: true,
            ..header()
        };
        let mut p = vec![row(
            "KT User",
            0,
            1,
            &[("read", 1), ("report", 1), ("export", 1)],
        )];
        let v = validate_permissions(&h, &mut p, false, false, &admin()).unwrap();
        assert_eq!(v.messages.len(), 1);
        assert_eq!(p[0].get("export"), Some(&Value::Int(0)));
        let v = validate_permissions(&h, &mut [], false, true, &admin()).unwrap();
        assert_eq!(v.messages.len(), 1);
    }

    /// An Administrator Ctx on a private DB (`KARAT_TEST_SITES`); None = skipped.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        // `delete_doc` enqueues `delete_dynamic_links` (M5 S10): the Inline test queue contains the karat-doc jobs.
        let mut jobs = karat_http::Registry::default();
        crate::delete::register_jobs(&mut jobs);
        karat_jobs::testing::install(&mut ctx, &jobs);
        Some(ctx)
    }

    async fn count(ctx: &mut Ctx, sql: &str) -> i64 {
        let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
        rows.first()
            .and_then(|r| r.values().next())
            .map(|v| karat_core::meta::value_cint(Some(v)))
            .unwrap_or_default()
    }

    /// `setup_custom_perms` copies every DocPerm of `KT Perm Target` to Custom DocPerm (new hash name; `idx`, role,
    /// permlevel, rights, `if_owner`, `mask` are copied; a Permission Log `Added` per row), and does not copy again the
    /// second time. Does not read the meta of `KT Perm Target` in an uncommitted transaction (rule A9: the cache is
    /// only dropped). The transaction is rolled back.
    #[tokio::test]
    async fn setup_custom_perms_copies_columns_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let logs = "SELECT COUNT(*) FROM `tabPermission Log` WHERE `for_document` = 'KT Perm Target' \
                    AND `status` = 'Added' AND `reference_type` = 'Custom DocPerm'";
        let logs_before = count(&mut ctx, logs).await;
        assert!(
            setup_custom_perms(&mut ctx, "KT Perm Target")
                .await
                .unwrap()
        );
        assert!(
            !setup_custom_perms(&mut ctx, "KT Perm Target")
                .await
                .unwrap()
        );
        let cols = "`role`, `permlevel`, `idx`, `read`, `write`, `create`, `delete`, `submit`, `cancel`, `amend`, \
                    `report`, `export`, `import`, `share`, `print`, `email`, `if_owner`, `select`, `mask`, `impersonate`";
        let standard = karat_db::sql(
            &mut ctx.db,
            &format!(
                "SELECT {cols} FROM `tabDocPerm` WHERE `parent` = 'KT Perm Target' ORDER BY `idx`"
            ),
            &[],
        )
        .await
        .unwrap();
        let custom = karat_db::sql(
            &mut ctx.db,
            &format!("SELECT {cols} FROM `tabCustom DocPerm` WHERE `parent` = 'KT Perm Target' ORDER BY `idx`"),
            &[],
        )
        .await
        .unwrap();
        assert_eq!(standard.len(), 2);
        assert_eq!(custom, standard);
        assert_eq!(
            count(
                &mut ctx,
                "SELECT COUNT(*) FROM `tabCustom DocPerm` c JOIN `tabDocPerm` d ON c.`name` = d.`name` \
                 WHERE c.`parent` = 'KT Perm Target'"
            )
            .await,
            0,
            "the DocPerm name is not reused"
        );
        assert_eq!(count(&mut ctx, logs).await - logs_before, 2);
        ctx.db.rollback_and_chain().await.unwrap();
        assert_eq!(
            count(
                &mut ctx,
                "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `parent` = 'KT Perm Target'"
            )
            .await,
            0
        );
    }

    /// `permission_manager.remove` on the last rule (KT Restricted has one DocPerm): the copy of `setup_custom_perms`
    /// and the delete happen first, then `ValidationError` "There must be atleast one permission rule." with the title
    /// "Cannot Remove" (J11); after the rollback no Custom DocPerm, Deleted Document, or Permission Log is left.
    #[tokio::test]
    async fn remove_last_rule_rollback_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let e = remove_permission(
            &mut ctx,
            "KT Restricted",
            &json!("System Manager"),
            &json!(0),
            &json!(0),
        )
        .await
        .unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(e.message, "There must be atleast one permission rule.");
        let last = ctx.message_log.last().map(|m| m.to_json()).unwrap();
        assert_eq!(last["title"], json!("Cannot Remove"));
        // Before the rollback: the copied rule is deleted, Deleted Document and the Permission Log `Removed` are
        // written.
        assert_eq!(
            count(
                &mut ctx,
                "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `parent` = 'KT Restricted'"
            )
            .await,
            0
        );
        let removed = "SELECT COUNT(*) FROM `tabPermission Log` WHERE `for_document` = 'KT Restricted' \
                       AND `status` = 'Removed'";
        assert_eq!(count(&mut ctx, removed).await, 1);
        ctx.db.rollback_and_chain().await.unwrap();
        for sql in [
            "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `parent` = 'KT Restricted'",
            "SELECT COUNT(*) FROM `tabPermission Log` WHERE `for_document` = 'KT Restricted'",
            "SELECT COUNT(*) FROM `tabDeleted Document` WHERE `deleted_doctype` = 'Custom DocPerm' \
             AND `data` LIKE '%KT Restricted%'",
        ] {
            assert_eq!(count(&mut ctx, sql).await, 0, "{sql}");
        }
    }

    #[test]
    fn automatic_role_on_custom_doctype_for_non_admin() {
        let h = DocTypeHeader {
            custom: true,
            ..header()
        };
        let env = ValidateEnv {
            is_administrator: false,
            custom_roles: vec!["KT Custom Role".into()],
        };
        let mut p = vec![row("All", 0, 3, &[("read", 1)])];
        let e = validate_permissions(&h, &mut p, false, false, &env).unwrap_err();
        assert_eq!(
            e,
            (
                "Row # 3: Non administrator user can not set the role <strong>All</strong> to the custom doctype"
                    .to_owned(),
                Some("Permissions Error".to_owned())
            )
        );
        let mut p = vec![row("KT Custom Role", 0, 1, &[("read", 1)])];
        assert!(validate_permissions(&h, &mut p, false, false, &env).is_err());
        assert!(validate_permissions(&h, &mut p, false, false, &admin()).is_ok());
    }
}
