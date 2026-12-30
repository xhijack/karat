//! Custom Field controller `Ported` (M5 S16, FR-DESK-8, M5-D10 e, M5-D11 d; ADR 0004 variant D+):
//! `frappe/custom/doctype/custom_field/custom_field.py`.
//!
//! - `autoname` (131-133) and `before_insert` (167-168): [`set_fieldname`] (134-165), name `"{dt}-{fieldname}"`.
//! - `validate` (170-211): fresh meta (`get_meta(dt, cached=False)`) for a new document or `insert_after ==
//!   "append"` (duplicate fieldname, `idx` from `insert_after`), fieldtype changes (`CustomizeForm.
//!   allow_fieldtype_change`), empty fieldname, `translatable`, `check_fieldname_conflicts`,
//!   `validate_decimal_length`.
//! - `on_update` (213-223): `validate_fields_for_doctype(dt)` unless `flags.ignore_validate`, then
//!   `frappe.clear_cache(doctype=dt)` and `frappe.db.updatedb(dt)` (`frappe.flags.in_create_custom_fields` is
//!   never active on Karat's paths). The column is not dropped when the Custom Field is deleted (`on_trash`).
//! - `on_trash` (225-247): a Custom Field owned by Administrator can be deleted only by Administrator, the Property
//!   Setters of that field are deleted, DocType Layout rows that point to the field are dropped (saves the DocType
//!   Layout; its controller is not ported yet, so D-4 S-DOC-12 when there is one), then
//!   `frappe.clear_cache(doctype=dt)`.
//! - `get_permission_log_options` (263-276).
//! - Module functions: [`create_custom_field`] (305-325), [`rename_fieldname`] (405-437, DEV-49).

use super::property_setter::{PsFilters, delete_property_setter};
use super::{bold, clear_cache_for, py_str, text};
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::doctype_validate::{
    Row, check_fieldname_conflicts, validate_decimal_length, validate_fields_for_doctype,
};
use crate::perm_log::PermLogOptions;
use crate::{DocState, guard};
use indexmap::IndexMap;
use karat_core::pystr::{py_isalnum, py_isalpha, py_isdigit};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom Field";

/// Claimed events (Custom Field manifest: `autoname`, `before_insert`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::Autoname,
    Event::BeforeInsert,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `restricted` in `set_fieldname`.
pub const RESTRICTED: &[&str] = &[
    "name",
    "parent",
    "creation",
    "modified",
    "modified_by",
    "parentfield",
    "parenttype",
    "file_list",
    "flags",
    "docstatus",
];

/// Fieldtypes without a Permission Log (`get_permission_log_options`).
const NO_PERM_LOG_TYPES: &[&str] = &["Section Break", "Column Break", "Tab Break", "Fold"];

/// `frappe/model/docfield.py:supports_translation`.
pub fn supports_translation(fieldtype: &str) -> bool {
    ["Data", "Select", "Text", "Small Text", "Text Editor"].contains(&fieldtype)
}

/// Controller Custom Field.
pub struct CustomFieldController;

/// Register Custom Field as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomFieldController));
}

impl DocController for CustomFieldController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    /// `get_permission_log_options(event)`: except for `after_delete` and break fieldtypes -> `{"fields":
    /// ("ignore_user_permissions", "permlevel"), "for_doctype": "DocType", "for_document": self.dt}`; otherwise
    /// `self._no_perm_log = True`.
    fn perm_log_options(&self, st: &DocState, ev: Event) -> Option<PermLogOptions> {
        let ft = text(st.doc.get("fieldtype")).unwrap_or_default();
        if ev == Event::AfterDelete || NO_PERM_LOG_TYPES.contains(&ft) {
            return None;
        }
        Some(PermLogOptions {
            for_doctype: Some("DocType"),
            for_document: text(st.doc.get("dt")).map(str::to_owned),
            fields: Some(&["ignore_user_permissions", "permlevel"]),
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
                Event::Autoname => autoname(ctx, st).await?,
                Event::BeforeInsert => set_fieldname(ctx, &mut st.doc)?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "CustomFieldController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Fieldname from the label: space -> `_`, only `isdigit()`/`isalpha()`/`_` characters (Python Unicode predicates),
/// prefixed with `custom_`.
pub fn fieldname_from_label(label: &str) -> String {
    let body: String = label
        .replace(' ', "_")
        .chars()
        .filter(|c| py_isdigit(*c) || py_isalpha(*c) || *c == '_')
        .collect();
    format!("custom_{body}")
}

/// Final fieldname: `fieldname.lower()`, then a restricted name gets the suffix `1`.
pub fn normalize_fieldname(fieldname: &str) -> String {
    let lower = fieldname.to_lowercase();
    if RESTRICTED.contains(&lower.as_str()) {
        format!("{lower}1")
    } else {
        lower
    }
}

/// `CustomField.set_fieldname`: without a fieldname -> from the label (a break without a label:
/// `<fieldtype>_<random_string(5)>`; other types without a label: "Label is mandatory"); always lower case and not
/// a restricted name.
pub fn set_fieldname(ctx: &mut Ctx, doc: &mut karat_core::Document) -> FrappeResult<()> {
    if !doc.get("fieldname").is_some_and(crate::pyval::truthy) {
        let label = doc
            .get("label")
            .filter(|v| crate::pyval::truthy(v))
            .cloned();
        let label = match label {
            Some(l) => crate::pyval::cstr(&l),
            None => {
                let ft = text(doc.get("fieldtype")).unwrap_or_default().to_owned();
                if matches!(ft.as_str(), "Section Break" | "Column Break" | "Tab Break") {
                    format!("{ft}_{}", crate::naming::random_string(5)?)
                } else {
                    return Err(ctx.throw(ExcType::ValidationError, "Label is mandatory"));
                }
            }
        };
        doc.set("fieldname", Value::Str(fieldname_from_label(&label)));
    }
    let current = doc
        .get("fieldname")
        .map(crate::pyval::cstr)
        .unwrap_or_default();
    doc.set("fieldname", Value::Str(normalize_fieldname(&current)));
    Ok(())
}

/// `autoname`: `set_fieldname()`, `self.name = self.dt + "-" + self.fieldname`. Called by
/// `naming::set_new_name_with_autoname` at the upstream position (after Document Naming Rule, only when the name is
/// still empty; K-M5-45 b); `validate_name` is done by the general naming afterwards.
async fn autoname(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    set_fieldname(ctx, &mut st.doc)?;
    let Some(dt) = text(st.doc.get("dt")).map(str::to_owned) else {
        let t = crate::pyval::py_type_name(st.doc.get("dt").unwrap_or(&Value::Null));
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("unsupported operand type(s) for +: '{t}' and 'str'"),
        ));
    };
    let name = format!("{dt}-{}", py_str(st.doc.get("fieldname")));
    st.doc.set("name", Value::Str(name));
    Ok(())
}

/// The name that [`autoname`] will give a new Custom Field, without side effects. `None` = cannot be known yet:
/// `dt` is empty, or a break without a label (random suffix).
pub fn planned_name(doc: &karat_core::Document) -> Option<String> {
    let get = |key: &str| {
        doc.get(key)
            .filter(|v| crate::pyval::truthy(v))
            .map(crate::pyval::cstr)
    };
    let fieldname = match get("fieldname") {
        Some(f) => f,
        None => fieldname_from_label(&get("label")?),
    };
    Some(format!(
        "{}-{}",
        get("dt")?,
        normalize_fieldname(&fieldname)
    ))
}

/// `CustomizeForm.allow_fieldtype_change(old, new)`: both are in the same `ALLOWED_FIELDTYPE_CHANGE` group.
pub fn allow_fieldtype_change(old: &str, new: &str) -> bool {
    super::customize_form::ALLOWED_FIELDTYPE_CHANGE
        .iter()
        .any(|g| g.contains(&old) && g.contains(&new))
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let dt = py_str(st.doc.get("dt"));
    let is_new = st.is_new();
    let append = text(st.doc.get("insert_after")) == Some("append");
    if is_new || append {
        let meta = karat_meta::get_meta_uncached(ctx, &dt).await?;
        let fieldnames: Vec<Option<String>> = meta
            .fields
            .iter()
            .map(|df| df.fieldname().map(str::to_owned))
            .collect();
        let fieldname = text(st.doc.get("fieldname")).map(str::to_owned);
        if is_new && fieldnames.contains(&fieldname) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "A field with the name {} already exists in {dt}",
                    bold(st.doc.get("fieldname"))
                ),
            ));
        }
        if append {
            let last = fieldnames.last().cloned().flatten();
            st.doc
                .set("insert_after", last.map_or(Value::Null, Value::Str));
        }
        if let Some(after) = text(st.doc.get("insert_after"))
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            && let Some(i) = fieldnames
                .iter()
                .position(|f| f.as_deref() == Some(after.as_str()))
        {
            st.doc.set("idx", Value::Int(i as i64 + 1));
        }
    }
    let is_virtual = st.doc.get("is_virtual").is_some_and(crate::pyval::truthy);
    if !is_virtual && let Some(before) = st.doc_before_save.as_ref() {
        let old = text(before.get("fieldtype")).unwrap_or_default().to_owned();
        let new = text(st.doc.get("fieldtype")).unwrap_or_default().to_owned();
        if old != new && !allow_fieldtype_change(&old, &new) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "Fieldtype of {} in {dt} cannot be changed from {} to {}",
                    bold(st.doc.get("fieldname")),
                    py_str(before.get("fieldtype")),
                    py_str(st.doc.get("fieldtype"))
                ),
            ));
        }
    }
    if !st.doc.get("fieldname").is_some_and(crate::pyval::truthy) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Fieldname not set for Custom Field",
        ));
    }
    if st.doc.get("translatable").is_some_and(crate::pyval::truthy)
        && !supports_translation(text(st.doc.get("fieldtype")).unwrap_or_default())
    {
        st.doc.set("translatable", Value::Int(0));
    }
    let fieldname = text(st.doc.get("fieldname")).map(str::to_owned);
    check_fieldname_conflicts(ctx, &dt, fieldname.as_deref(), is_virtual).await?;
    let row: Row = st.doc.fields.clone();
    let before: Option<Row> = st.doc_before_save.as_ref().map(|d| d.fields.clone());
    validate_decimal_length(ctx, &row, before.as_ref())
}

async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let dt = py_str(st.doc.get("dt"));
    if !st.flags.ignore_validate {
        validate_fields_for_doctype(ctx, &dt).await?;
    }
    precheck_writes_after_ddl(ctx, st).await?;
    let dt_opt = text(st.doc.get("dt")).map(str::to_owned);
    clear_cache_for(ctx, dt_opt.as_deref()).await?;
    karat_meta::schema::updatedb(ctx, &dt).await
}

/// `updatedb` commits, while the Permission Log (`make_perm_log`), Version (old document), and Document Follow (new
/// document) are written after it: D-4 S-DOC-08 and the Server Script 403 on all three are answered here, while the
/// Custom Field row can still be rolled back (ADR 0003 "Perluasan K-M5-70").
async fn precheck_writes_after_ddl(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let mut doctypes = Vec::new();
    if st.doc_before_save.is_some() && st.meta().truthy("track_changes") {
        doctypes.push("Version");
    }
    if st.flags.in_insert && guard::follows_created_documents(ctx).await? {
        doctypes.push("Document Follow");
    }
    let mut logs = Vec::new();
    if CustomFieldController
        .perm_log_options(st, Event::OnUpdate)
        .is_some()
    {
        logs.push(guard::PERMISSION_LOG);
    }
    guard::precheck_after_ddl(ctx, &doctypes, &logs).await
}

async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if text(st.doc.get("owner")) == Some("Administrator") && ctx.user != "Administrator" {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "Custom Field {} is created by the Administrator and can only be deleted through the \
                 Administrator account.",
                bold(st.doc.get("label"))
            ),
        ));
    }
    let dt = py_str(st.doc.get("dt"));
    let mut f = PsFilters::doctype(&dt);
    f.field_name = text(st.doc.get("fieldname")).map(str::to_owned);
    delete_property_setter(ctx, &f).await?;
    remove_from_doctype_layouts(ctx, &dt, text(st.doc.get("fieldname"))).await?;
    let dt_opt = text(st.doc.get("dt")).map(str::to_owned);
    clear_cache_for(ctx, dt_opt.as_deref()).await
}

/// The D-4 that [`remove_from_doctype_layouts`] will answer with when Custom Fields `fieldnames` are deleted
/// (DocType Layout is not ported yet, S-DOC-12), for callers that have already committed DDL before that deletion.
pub(crate) async fn precheck_doctype_layouts(
    ctx: &mut Ctx,
    dt: &str,
    fieldnames: &[&str],
) -> FrappeResult<()> {
    for fieldname in fieldnames {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `l`.`name` FROM `tabDocType Layout` `l` INNER JOIN `tabDocType Layout Field` `f` \
             ON `f`.`parent` = `l`.`name` AND `f`.`parenttype` = 'DocType Layout' AND `f`.`parentfield` = 'fields' \
             WHERE `l`.`document_type` = ? AND `f`.`fieldname` = ? LIMIT 1",
            &[Value::from(dt), Value::from(*fieldname)],
        )
        .await?;
        if !rows.is_empty() {
            let meta = karat_meta::get_meta(ctx, "DocType Layout").await?;
            return guard::precheck_save(ctx, &meta, Use::Save).await;
        }
    }
    Ok(())
}

/// `frappe.get_all("DocType Layout", filters={"document_type": dt}, pluck="name")`, then the first `fields` row
/// with the same fieldname is dropped and the DocType Layout is saved (`layout_doc.save()`).
async fn remove_from_doctype_layouts(
    ctx: &mut Ctx,
    dt: &str,
    fieldname: Option<&str>,
) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocType Layout` WHERE `document_type` = ? ORDER BY `creation` DESC",
        &[Value::from(dt)],
    )
    .await?;
    let names: Vec<String> = rows
        .iter()
        .filter_map(|r| {
            r.get("name")
                .and_then(crate::pyval::as_str)
                .map(str::to_owned)
        })
        .collect();
    for name in names {
        let Some(loaded) = crate::load::get_doc(ctx, "DocType Layout", &name, false).await? else {
            continue;
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let rows = st.doc.children.entry("fields".to_owned()).or_default();
        let Some(pos) = rows.iter().position(|r| {
            r.get("fieldname")
                .and_then(crate::pyval::as_str)
                .is_some_and(|f| Some(f) == fieldname)
        }) else {
            continue;
        };
        rows.remove(pos);
        crate::lifecycle::save(ctx, &mut st).await?;
    }
    Ok(())
}

/// `create_custom_field(doctype, df, ignore_validate=False, is_system_generated=True)`: fieldname from
/// `frappe.scrub(label)` when empty; an existing Custom Field `{dt, fieldname}` -> `None`; otherwise
/// `frappe.get_doc({"doctype": "Custom Field", "dt", "permlevel": 0, "fieldtype": "Data", "hidden": 0,
/// "is_system_generated"})`, `update(df)`, `flags.ignore_validate`, `insert()`.
pub async fn create_custom_field(
    ctx: &mut Ctx,
    doctype: &str,
    mut df: IndexMap<String, Value>,
    ignore_validate: bool,
    is_system_generated: bool,
) -> FrappeResult<Option<DocState>> {
    let has_fieldname = df.get("fieldname").is_some_and(crate::pyval::truthy);
    if !has_fieldname
        && let Some(label) = df.get("label").filter(|v| crate::pyval::truthy(v)).cloned()
    {
        df.insert(
            "fieldname".into(),
            Value::Str(scrub(&crate::pyval::cstr(&label))),
        );
    }
    let fieldname = df.get("fieldname").cloned().unwrap_or(Value::Null);
    let exists = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype), fieldname],
    )
    .await?;
    if exists
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(crate::pyval::truthy)
    {
        return Ok(None);
    }
    let mut values: IndexMap<String, Value> = IndexMap::new();
    values.insert("dt".into(), Value::from(doctype));
    values.insert("permlevel".into(), Value::Int(0));
    values.insert("fieldtype".into(), Value::from("Data"));
    values.insert("hidden".into(), Value::Int(0));
    values.insert(
        "is_system_generated".into(),
        Value::Int(i64::from(is_system_generated)),
    );
    for (k, v) in df {
        values.insert(k, v);
    }
    let mut st = DocState::from_values(ctx, DOCTYPE, values).await?;
    st.flags.ignore_validate = ignore_validate;
    crate::lifecycle::insert(ctx, &mut st).await?;
    Ok(Some(st))
}

/// `frappe.scrub(txt)`: `txt.replace(" ", "_").replace("-", "_").lower()`.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `rename_fieldname(custom_field: str, fieldname: str)` (POST, `custom_field.py` 405-437):
/// `frappe.only_for("System Manager")`, `frappe.get_doc("Custom Field", custom_field)`, the new fieldname through
/// `set_fieldname`; a Custom Field with `is_system_generated` is rejected, an existing column named `fieldname`
/// (the raw argument) is rejected, the same fieldname -> toast "Old and new fieldnames are same."; then DEV-49 (U5
/// K4): `validate_column_name(new_fieldname)` before the DDL (upstream inserts it raw into
/// `ALTER TABLE ... CHANGE COLUMN`), `rename_column` when the old column exists (implicit commit through
/// `sql_ddl`), `db_set("fieldname", notify=True)`, `_update_fieldname_references` (`__Auth` for Password,
/// `insert_after` of other Custom Fields through `frappe.db.set_value`), success toast, `frappe.db.commit()`, full
/// `frappe.clear_cache()`.
pub async fn rename_fieldname(
    ctx: &mut Ctx,
    custom_field: &str,
    fieldname: &str,
) -> FrappeResult<()> {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, custom_field, false).await? else {
        return Err(crate::load::not_found(ctx, DOCTYPE, custom_field));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let parent_doctype = py_str(st.doc.get("dt"));
    let old_fieldname = text(st.doc.get("fieldname")).unwrap_or_default().to_owned();
    st.doc.set("fieldname", Value::from(fieldname));
    set_fieldname(ctx, &mut st.doc)?;
    let new_fieldname = text(st.doc.get("fieldname")).unwrap_or_default().to_owned();
    if st
        .doc
        .get("is_system_generated")
        .is_some_and(crate::pyval::truthy)
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "System Generated Fields can not be renamed",
        ));
    }
    if has_column(ctx, &parent_doctype, fieldname).await? {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Can not rename as column {fieldname} is already present on DocType."),
        ));
    }
    if old_fieldname == new_fieldname {
        ctx.msgprint(MsgPrint::new("Old and new fieldnames are same.").alert())?;
        return Ok(());
    }
    // DEV-49 (U5 K4): the new fieldname is validated before the DDL.
    karat_db::schema::validate_column_name(&new_fieldname)?;
    // `rename_column` commits: the D-4 that the later `db_set` answers with must fall here (ADR 0003, K-M5-70).
    let meta = st.metas.parent.clone();
    crate::dispatch::precheck_db_set(ctx, &meta).await?;
    if has_column(ctx, &parent_doctype, &old_fieldname).await? {
        karat_db::schema::rename_column(ctx, &parent_doctype, &old_fieldname, &new_fieldname)
            .await?;
    }
    crate::lifecycle::db_set(
        ctx,
        &mut st,
        &[("fieldname", Value::from(new_fieldname.as_str()))],
        crate::lifecycle::DbSetOpts {
            update_modified: true,
            notify: true,
        },
    )
    .await?;
    update_fieldname_references(ctx, &st, &old_fieldname, &new_fieldname).await?;
    ctx.msgprint(
        MsgPrint::new(format!("Custom field renamed to {fieldname} successfully.")).alert(),
    )?;
    super::commit(ctx).await?;
    karat_meta::cache::clear_site_cache(ctx).await?;
    Ok(())
}

/// `frappe.db.has_column(doctype, column)`: `column in get_table_columns(doctype)` (the table does not exist ->
/// `TableMissingError`).
pub async fn has_column(ctx: &mut Ctx, doctype: &str, column: &str) -> FrappeResult<bool> {
    let cols = karat_meta::schema::table_columns(ctx, doctype).await?;
    if cols.is_empty() {
        return Err(FrappeError::new(
            ExcType::ProgrammingError,
            format!("('DocType', {})", karat_core::pystr::repr_str(doctype)),
        ));
    }
    Ok(cols.iter().any(|c| c == column))
}

/// `_update_fieldname_references(field, old, new)`.
async fn update_fieldname_references(
    ctx: &mut Ctx,
    st: &DocState,
    old: &str,
    new: &str,
) -> FrappeResult<()> {
    let dt = py_str(st.doc.get("dt"));
    if text(st.doc.get("fieldtype")) == Some("Password") {
        karat_db::sql(
            &mut ctx.db,
            "UPDATE `__Auth` SET `fieldname` = ? WHERE `doctype` = ? AND `fieldname` = ?",
            &[Value::from(new), Value::from(dt.as_str()), Value::from(old)],
        )
        .await?;
    }
    // `frappe.db.set_value("Custom Field", {"insert_after": old, "dt": dt}, "insert_after", new)`: `modified` and
    // `modified_by` are updated too (`update_modified=True`).
    let now = crate::defaults::now_str(ctx)?;
    let user = ctx.user.clone();
    karat_db::sql(
        &mut ctx.db,
        "UPDATE `tabCustom Field` SET `insert_after` = ?, `modified` = ?, `modified_by` = ? \
         WHERE `insert_after` = ? AND `dt` = ?",
        &[
            Value::from(new),
            Value::Str(now),
            Value::Str(user),
            Value::from(old),
            Value::from(dt.as_str()),
        ],
    )
    .await?;
    Ok(())
}

/// `c.isalnum() or c == "_"` (the `custom_` fieldname in `CustomizeForm.add_custom_field`).
pub fn keep_alnum_underscore(s: &str) -> String {
    s.chars().filter(|c| py_isalnum(*c) || *c == '_').collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn fieldname_from_unicode_and_forbidden_label() {
        assert_eq!(fieldname_from_label("Kode Gudang"), "custom_Kode_Gudang");
        assert_eq!(
            normalize_fieldname("custom_Kode_Gudang"),
            "custom_kode_gudang"
        );
        // Non-ASCII letters/digits (Python Unicode predicates) are kept, punctuation is dropped.
        assert_eq!(fieldname_from_label("Café (Rp)"), "custom_Café_Rp");
        assert_eq!(fieldname_from_label("٣ x"), "custom_٣_x");
        assert_eq!(normalize_fieldname("Name"), "name1");
        assert_eq!(normalize_fieldname("docstatus"), "docstatus1");
        assert_eq!(normalize_fieldname("idx"), "idx");
        assert_eq!(keep_alnum_underscore("custom_a-b c!"), "custom_abc");
    }

    /// Same as the name that `set_fieldname` + `autoname` give; `None` when the name cannot be known yet.
    #[test]
    fn planned_names() {
        let doc = |values: &[(&str, &str)]| {
            let mut d = karat_core::Document::new(DOCTYPE);
            for (k, v) in values {
                d.set(*k, Value::from(*v));
            }
            planned_name(&d)
        };
        assert_eq!(
            doc(&[("dt", "KT Simple"), ("label", "Kode Gudang")]).as_deref(),
            Some("KT Simple-custom_kode_gudang")
        );
        assert_eq!(
            doc(&[("dt", "KT Simple"), ("label", "x"), ("fieldname", "Name")]).as_deref(),
            Some("KT Simple-name1")
        );
        assert_eq!(
            doc(&[("dt", "KT Simple"), ("fieldtype", "Tab Break")]),
            None
        );
        assert_eq!(doc(&[("label", "Kode")]), None);
    }

    #[test]
    fn fieldtype_change_per_group() {
        assert!(allow_fieldtype_change("Data", "Select"));
        assert!(allow_fieldtype_change("Text", "Long Text"));
        assert!(allow_fieldtype_change("Currency", "Percent"));
        assert!(!allow_fieldtype_change("Data", "Int"));
        assert!(!allow_fieldtype_change("Select", "Text"));
        assert!(allow_fieldtype_change("Table", "Table MultiSelect"));
    }

    #[test]
    fn scrub_like_frappe() {
        assert_eq!(scrub("Auto Repeat"), "auto_repeat");
        assert_eq!(scrub("A-B c"), "a_b_c");
    }

    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let e = m.get(DOCTYPE).expect("Custom Field in the manifest");
        for (k, v) in [
            ("hook:autoname", "f4537a58c3aeaaf7"),
            ("hook:before_insert", "012d2744061585c4"),
            ("hook:on_trash", "1c90683047e57f7a"),
            ("hook:on_update", "080a6efd8432e8ef"),
            ("hook:validate", "917ab25f7d3f8f75"),
            ("method:get_permission_log_options", "222b192c54a0cee0"),
            ("method:set_fieldname", "a6810043a9ed2e11"),
            ("module:create_custom_field", "8ed705244537c0eb"),
            ("module:get_fields_label", "bad034f8d0efdb24"),
            ("module:rename_fieldname", "be92e38cee78b7be"),
            ("module:_update_fieldname_references", "beb10d1897e72d71"),
        ] {
            assert_eq!(e.fingerprints.get(k).map(String::as_str), Some(v), "{k}");
        }
        let mut hooks = e.hooks.clone();
        hooks.sort();
        assert_eq!(
            hooks,
            [
                "autoname",
                "before_insert",
                "on_trash",
                "on_update",
                "validate"
            ]
        );
        assert!(e.perm_log);
    }
}
