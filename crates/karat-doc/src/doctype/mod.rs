//! Controller of DocType `DocType` (`frappe/core/doctype/doctype/doctype.py`, class `DocType`, v16.63.1), `Ported`:
//! import of app files (M6 S7a, FR-CLI-2) and saves through Desk (M6 S9, FR-DESK-10).
//!
//! - `before_insert` (196-213): a System Manager DocPerm for a non-child DocType without permissions.
//! - `validate` (214-260): [`save::validate`], preceded by the D-4 pre-check ([`precheck`]) because a DocType save
//!   commits midway. The importer (`karat_cli::install::import_file`) sets `flags.ignore_validate`, so `validate`
//!   and everything that is filled only there (`can_change_name_type`, `before_update`,
//!   `update_fields_to_fetch_queries`) do not run on that path.
//! - `on_update` (560-608): sequence and type of `name`, `frappe.db.updatedb`, `make_repeatable`, `modified` of
//!   parents, [`make_module_and_roles`], `fetch_from`, [`index_hooks`], layouts, cache, global search.
//! - `check_pending_migration` (1144-1161), `get_permission_log_options` (552-558).
//! - `prepare_for_import` (889-909): `fields` in the order of `field_order`.
//! - `before_reload` (798-838): `naming_series` is kept as a Property Setter ([`crate::delete`] `for_reload`).
//!
//! `clear_cache` (`clear_computed_base_for`) has no effect: Karat does not cache `sidebar_computed_base` (M4-D6).
//! Rename is M7. Delete: [`crate::delete`] (without `on_trash` and `after_delete`, like the DocType branch of
//! `delete_doc.py`).

pub mod index_hooks;
mod precheck;
mod save;

use crate::controller::{ControllerRegistry, DocController, DocMethod, Event, PermLogOptions, Use};
use crate::custom::property_setter::{MakePs, make_property_setter};
use crate::{DocState, child, lifecycle, pyval};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::schema::DbTable;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "DocType";
const DOCTYPE_STATE: &str = "DocType State";

/// Claimed events (the DocType manifest without `after_delete`, `after_rename`, `before_rename`: rename is M7, and
/// `delete_doc` runs no document events for a DocType).
pub const EVENTS: &[Event] = &[Event::BeforeInsert, Event::Validate, Event::OnUpdate];

/// Methods that the class whitelists.
const METHODS: &[(&str, DocMethod)] = &[("check_pending_migration", save::check_pending_migration)];

/// Controller DocType.
pub struct DoctypeController;

/// Register DocType as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(DoctypeController));
}

impl DocController for DoctypeController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn method_params(&self, method: &str) -> Option<&'static [&'static str]> {
        METHODS.iter().any(|(m, _)| *m == method).then_some(&[])
    }

    /// `get_permission_log_options(event)`: a custom DocType, except for `after_delete`, logs `permissions` and three
    /// columns of every field; for a standard DocType `self._no_perm_log = True`.
    fn perm_log_options(&self, st: &DocState, ev: Event) -> Option<PermLogOptions> {
        if !truthy(st, "custom") || ev == Event::AfterDelete {
            return None;
        }
        Some(PermLogOptions {
            fields: Some(&[
                "permissions",
                "fields:fieldname,ignore_user_permissions,permlevel",
            ]),
            ..PermLogOptions::default()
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
                Event::BeforeInsert => before_insert(st)?,
                Event::Validate => save::validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "DoctypeController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn text(st: &DocState, field: &str) -> Option<String> {
    st.doc
        .get(field)
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
}

fn truthy(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

/// `before_insert` (196-213).
fn before_insert(st: &mut DocState) -> FrappeResult<()> {
    if let Some(row) = crate::doctype_validate::default_permission_row(&st.doc) {
        let metas = st.metas.clone();
        let row = Value::Json(Json::Object(row));
        child::append(&mut st.doc, &metas, "permissions", row)?;
    }
    Ok(())
}

/// `on_update` (560-608).
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    if st.flags.ignore_validate && !ctx.flags.in_import {
        // The caller skipped `validate`: the same pre-check, still before the first DDL.
        precheck::before_first_write(ctx, st).await?;
    }
    let pending = save::take_pending(ctx, &name);
    if pending.can_change_name_type {
        save::setup_autoincrement_and_sequence(ctx, st, &name).await?;
    }
    if let Err(e) = updatedb(ctx, st, &name).await {
        println!("\n\nThere was an issue while migrating the DocType: {name}\n");
        return Err(e);
    }
    if !st.flags.ignore_validate {
        save::make_repeatable(ctx, st, &name).await?;
    }
    if !ctx.flags.in_import {
        save::change_modified_of_parent(ctx, &name).await?;
    }
    let permissions = st.doc.children.get("permissions");
    let roles: Vec<String> = permissions
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("role").filter(|r| pyval::truthy(r)).map(pyval::cstr))
        .collect();
    let (domain, module) = (text(st, "restrict_to_domain"), text(st, "module"));
    make_module_and_roles(ctx, domain.as_deref(), module.as_deref(), &roles).await?;
    save::update_fields_to_fetch(ctx, st, &pending.fetch_queries).await?;
    // `developer_mode` export (582-592): D-4 S-DOC-23 in the pre-check.
    if !truthy(st, "custom") {
        index_hooks::on_doctype_update(ctx, &name).await?;
        if st.flags.in_insert {
            index_hooks::after_doctype_insert(ctx, &name).await?;
        }
    }
    check_doctype_layouts(ctx, &name).await?;
    // `desk/notifications.py:delete_notification_count_for`.
    let count = format!("notification_count:{name}");
    crate::cache_keys::delete(ctx, &[count.as_str()]).await?;
    crate::custom::clear_cache_for(ctx, Some(&name)).await?;
    let user = ctx.user.clone();
    karat_auth::session::clear_user_cache(ctx, &user).await?;
    // `hasattr(self, "before_update")`: filled only by `validate`.
    if ctx.flags.in_install.is_none() && !st.flags.ignore_validate {
        save::sync_global_search(ctx, st, &name).await?;
    }
    clear_linked_doctype_cache(ctx).await
}

/// `frappe.db.updatedb(self.name, Meta(self))`. Karat reads the meta again from the newly written rows, and that
/// requires the five child tables of DocType to exist already. `framework_mariadb.sql` has no `tabDocType State`
/// yet, and its file is imported first of all (`utils/install.py:before_install` 14): only at that moment the table
/// is created from the meta of the file ([`DocState::metas`]), then the general path runs.
async fn updatedb(ctx: &mut Ctx, st: &DocState, name: &str) -> FrappeResult<()> {
    if name == DOCTYPE_STATE
        && ctx.flags.in_install.is_some()
        && !karat_meta::schema::table_exists(ctx, name).await?
    {
        let meta = st.metas.meta_of(name)?.clone();
        let spec = karat_meta::schema::table_spec(ctx, &meta).await?;
        DbTable::new(spec, true).create(ctx).await?;
        crate::custom::clear_cache_for(ctx, Some(name)).await?;
    }
    karat_meta::schema::updatedb(ctx, name).await
}

/// `clear_linked_doctype_cache()` (doctype.py 2152-2153).
async fn clear_linked_doctype_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    crate::cache_keys::delete(
        ctx,
        &["linked_doctypes_without_ignore_user_permissions_enabled"],
    )
    .await
}

/// `sync_doctype_layouts` (610-619): DocType Layouts that point to this DocType are aligned. The table may not
/// exist yet (`ignore_ddl=True`).
async fn check_doctype_layouts(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    if !karat_meta::schema::table_exists(ctx, "DocType Layout").await? {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocType Layout` WHERE `document_type` = ? LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    // STUB S-DOC-12: `DocType Layout.sync_fields`, then `save` (controller not ported yet).
    Err(FrappeError::not_implemented(format!(
        "sync_doctype_layouts {doctype}"
    )))
}

/// `frappe.db.exists(doctype, name)` for a table that certainly exists.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SELECT `name` FROM {} WHERE `name` = ? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)])
        .await?
        .is_empty())
}

/// `make_module_and_roles(doc)` (2092-2137): Domain, Module Def, and Role that do not exist yet. Errors for a
/// missing document and for a table that is not created yet are swallowed like upstream (the import order of frappe
/// creates `tabRole` and `tabModule Def` along the way).
pub async fn make_module_and_roles(
    ctx: &mut Ctx,
    restrict_to_domain: Option<&str>,
    module: Option<&str>,
    permission_roles: &[String],
) -> FrappeResult<()> {
    match make_module_and_roles_inner(ctx, restrict_to_domain, module, permission_roles).await {
        Err(e) if e.exc == ExcType::DoesNotExistError || is_table_missing(&e) => Ok(()),
        other => other,
    }
}

/// `frappe.db.is_table_missing(e)` for an error that is already a [`FrappeError`] (`ProgrammingError (1146, ...)`).
fn is_table_missing(e: &FrappeError) -> bool {
    e.exc == ExcType::ProgrammingError && e.message.starts_with("(1146,")
}

async fn make_module_and_roles_inner(
    ctx: &mut Ctx,
    restrict_to_domain: Option<&str>,
    module: Option<&str>,
    permission_roles: &[String],
) -> FrappeResult<()> {
    if let Some(domain) = restrict_to_domain
        && !exists(ctx, "Domain", domain).await?
    {
        let mut values = IndexMap::new();
        values.insert("domain".to_owned(), Value::from(domain));
        let mut st = DocState::from_values(ctx, "Domain", values).await?;
        Box::pin(lifecycle::insert(ctx, &mut st)).await?;
    }
    if karat_meta::schema::table_exists(ctx, "Module Def").await? {
        let module = module.unwrap_or_default();
        crate::module_def::reclaim_module_name_for_its_app(ctx, module).await?;
        if !exists(ctx, "Module Def", module).await? {
            let app = crate::module_def::module_app(ctx, module).await?;
            let mut values = IndexMap::new();
            values.insert("module_name".to_owned(), Value::from(module));
            values.insert(
                "app_name".to_owned(),
                Value::from(app.as_deref().unwrap_or("frappe")),
            );
            let mut st = DocState::from_values(ctx, crate::module_def::DOCTYPE, values).await?;
            st.flags.ignore_mandatory = true;
            st.flags.ignore_permissions = true;
            st.flags.internal_use = Some(Use::InternalInsert);
            Box::pin(lifecycle::insert(ctx, &mut st)).await?;
        }
    }
    let mut roles: Vec<&str> = Vec::new();
    for role in permission_roles
        .iter()
        .map(String::as_str)
        .chain(karat_perm::roles::AUTOMATIC_ROLES)
    {
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    for role in roles {
        if !karat_meta::schema::table_exists(ctx, crate::role::DOCTYPE).await?
            || exists(ctx, crate::role::DOCTYPE, role).await?
        {
            continue;
        }
        let mut st = DocState::new_doc(ctx, crate::role::DOCTYPE).await?;
        st.doc.set("role_name", Value::from(role));
        st.doc.set("desk_access", Value::Int(1));
        st.flags.ignore_mandatory = true;
        st.flags.ignore_permissions = true;
        Box::pin(lifecycle::insert(ctx, &mut st)).await?;
    }
    Ok(())
}

/// `prepare_for_import(docdict)` (889-909): `fields` are arranged by `field_order`, rows that are not named there
/// are added at the end, then `field_order` is dropped.
pub fn prepare_for_import(doc: &mut Map<String, Json>) -> FrappeResult<()> {
    let order = doc.get("field_order").cloned().unwrap_or(Json::Null);
    if let Some(order) = order.as_array().filter(|o| !o.is_empty()) {
        let fields: Vec<Json> = doc
            .get("fields")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        let mut names: Vec<String> = Vec::with_capacity(fields.len());
        for f in &fields {
            // `f["fieldname"]`.
            match f.get("fieldname").and_then(Json::as_str) {
                Some(n) => names.push(n.to_owned()),
                None => return Err(FrappeError::new(ExcType::KeyError, "'fieldname'")),
            }
        }
        let first = |name: &str| names.iter().position(|n| n == name);
        let mut remaining = names.clone();
        let mut out = Vec::with_capacity(fields.len());
        for name in order.iter().filter_map(Json::as_str) {
            if let Some(i) = first(name) {
                out.push(fields[i].clone());
                if let Some(at) = remaining.iter().position(|r| r == name) {
                    remaining.remove(at);
                }
            }
        }
        for name in &remaining {
            if let Some(i) = first(name) {
                out.push(fields[i].clone());
            }
        }
        doc.insert("fields".to_owned(), Json::Array(out));
    }
    doc.shift_remove("field_order");
    Ok(())
}

/// `before_reload` (798-838): the stored options (and default) of `naming_series` become Property Setters before
/// the DocType is overwritten by its file, when it already has documents and that Property Setter does not exist
/// yet.
pub async fn before_reload(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if truthy(st, "issingle") && truthy(st, "istable") {
        return Ok(());
    }
    let Some(field) = st
        .doc
        .children
        .get("fields")
        .into_iter()
        .flatten()
        .find(|f| f.get("fieldname").and_then(pyval::as_str) == Some("naming_series"))
    else {
        return Ok(());
    };
    let (options, default) = (
        field.get("options").cloned().unwrap_or(Value::Null),
        field.get("default").cloned().unwrap_or(Value::Null),
    );
    let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
    if !karat_meta::schema::table_exists(ctx, &name).await? {
        return Ok(());
    }
    let any = format!(
        "SELECT `name` FROM {} LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(&name))
    );
    if karat_db::sql(&mut ctx.db, &any, &[]).await?.is_empty() {
        return Ok(());
    }
    let existing = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabProperty Setter` WHERE `doc_type` = ? AND `property` = 'options' \
         AND `field_name` = 'naming_series' LIMIT 1",
        &[Value::from(name.as_str())],
    )
    .await?;
    if !existing.is_empty() {
        return Ok(());
    }
    let mut setters = vec![("options", options)];
    if pyval::truthy(&default) {
        setters.push(("default", default));
    }
    for (property, value) in setters {
        let mut args = MakePs::new(&name, property, value);
        args.fieldname = Some("naming_series".to_owned());
        args.property_type = Some("Text".to_owned());
        args.validate_fields_for_doctype = false;
        make_property_setter(ctx, args).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn names(doc: &Map<String, Json>) -> Vec<&str> {
        doc["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["fieldname"].as_str().unwrap())
            .collect()
    }

    fn doc(v: Json) -> Map<String, Json> {
        v.as_object().unwrap().clone()
    }

    /// `prepare_for_import`: names in `field_order` that do not exist are skipped, the remaining fields follow, the key
    /// is dropped.
    #[test]
    fn fields_ordered_by_field_order() {
        let f = |n: &str| json!({"fieldname": n});
        let mut d = doc(json!({
            "field_order": ["c", "x", "a"],
            "fields": [f("a"), f("b"), f("c"), f("d")],
        }));
        prepare_for_import(&mut d).unwrap();
        assert_eq!(names(&d), ["c", "a", "b", "d"]);
        assert!(!d.contains_key("field_order"));
        // Without `field_order` (or with an empty one) the file order is kept.
        let mut d = doc(json!({"field_order": [], "fields": [f("b"), f("a")]}));
        prepare_for_import(&mut d).unwrap();
        assert_eq!(names(&d), ["b", "a"]);
        assert!(!d.contains_key("field_order"));
        let mut d = doc(json!({"field_order": ["a"], "fields": [{"label": "x"}]}));
        assert_eq!(
            prepare_for_import(&mut d).unwrap_err().exc,
            ExcType::KeyError
        );
    }
}
