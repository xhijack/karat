//! Property Setter controller `Ported` (M5 S16, FR-DESK-8, M5-D10 e; ADR 0004 variant D+):
//! `frappe/custom/doctype/property_setter/property_setter.py`.
//!
//! - `autoname` (34-37): `"{doc_type}-{field_name or row_name or 'main'}-{property}"`.
//! - `validate` (39-48): `validate_fieldtype_change` (`naming_series`), `validate_decimal_length` (fresh meta from
//!   the cache, `frappe._dict(df.as_dict(), length=self.value)`), the old Property Setter for the same property is
//!   deleted when the document is new (`delete_property_setter`), then `frappe.clear_cache(doctype=self.doc_type)`.
//!   Karat addition (DEV-78): Int/Check values whose `cast` is outside i64 are rejected before that deletion
//!   ([`check_int_range`]).
//! - `on_trash` (50-51): `frappe.clear_cache(doctype=self.doc_type)`.
//! - `on_update` (69-76): `validate_fields_for_doctype(doc_type)` only when `flags.validate_fields_for_doctype`
//!   (set by `make_property_setter`; an insert through REST/savedocs does not set it). The flag is an upstream
//!   instance attribute; Karat keeps it in [`ValidateFieldsFlag`] (`ctx.ext`) during the `insert` from
//!   [`make_property_setter`].
//! - `get_permission_log_options` (78-86): only the properties `ignore_user_permissions`/`permlevel`.
//! - Module functions: [`make_property_setter`] (`frappe/__init__.py:make_property_setter` 1207-1260, also
//!   `property_setter.py:make_property_setter` 89-115), [`delete_property_setter`] (118-131,
//!   `_delete_property_setters` 183-187).

use super::{clear_cache_for, py_str, text};
use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::delete::{DeleteOpts, delete_doc};
use crate::doctype_validate::{Row, validate_decimal_length, validate_fields_for_doctype};
use crate::perm_log::PermLogOptions;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Property Setter";

/// Claimed events (Property Setter manifest: `autoname`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::Autoname,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `not_allowed_fieldtype_change`.
pub const NOT_ALLOWED_FIELDTYPE_CHANGE: &[&str] = &["naming_series"];

/// `ps.flags.validate_fields_for_doctype` during [`insert_validated`] (an upstream instance attribute,
/// read by `on_update`). Default (no value in `ctx.ext`) = not set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidateFieldsFlag(pub bool);

/// Controller Property Setter.
pub struct PropertySetterController;

/// Register Property Setter as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PropertySetterController));
}

impl DocController for PropertySetterController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    /// `get_permission_log_options(event)`: properties `ignore_user_permissions`/`permlevel` -> `{"for_doctype":
    /// "DocType", "for_document": self.doc_type, "fields": ("value", "property", "field_name")}`, otherwise
    /// `self._no_perm_log = True`.
    fn perm_log_options(&self, st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        let prop = text(st.doc.get("property"))?;
        if !matches!(prop, "ignore_user_permissions" | "permlevel") {
            return None;
        }
        Some(PermLogOptions {
            for_doctype: Some("DocType"),
            for_document: text(st.doc.get("doc_type")).map(str::to_owned),
            fields: Some(&["value", "property", "field_name"]),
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
                Event::Autoname => autoname(st),
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => {
                    let dt = text(st.doc.get("doc_type")).map(str::to_owned);
                    clear_cache_for(ctx, dt.as_deref()).await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "PropertySetterController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Property Setter name: `"{doctype}-{field}-{property}".format(doctype=doc_type, field=field_name or row_name or
/// "main", property=property)` (`str.format` uses `str()`: None -> "None").
pub fn ps_name(
    doc_type: Option<&Value>,
    field: Option<&Value>,
    row: Option<&Value>,
    prop: Option<&Value>,
) -> String {
    let field = [field, row]
        .into_iter()
        .flatten()
        .find(|v| crate::pyval::truthy(v))
        .map_or_else(|| "main".to_owned(), crate::pyval::cstr);
    format!("{}-{field}-{}", py_str(doc_type), py_str(prop))
}

/// `autoname`: the fixed name `{doc_type}-{field_name or row_name or "main"}-{property}`. Called by
/// `naming::set_new_name_with_autoname` at the upstream position (after Document Naming Rule, only when the name is
/// still empty; K-M5-45 b); `validate_name` is done by the general naming afterwards.
fn autoname(st: &mut DocState) {
    let name = ps_name(
        st.doc.get("doc_type"),
        st.doc.get("field_name"),
        st.doc.get("row_name"),
        st.doc.get("property"),
    );
    st.doc.set("name", Value::Str(name));
}

/// `validate_fieldtype_change`: `property == "fieldtype"` for `naming_series` is rejected.
pub fn validate_fieldtype_change(ctx: &mut Ctx, doc: &karat_core::Document) -> FrappeResult<()> {
    if text(doc.get("property")) == Some("fieldtype")
        && text(doc.get("field_name")).is_some_and(|f| NOT_ALLOWED_FIELDTYPE_CHANGE.contains(&f))
    {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "Field type cannot be changed for {}",
                py_str(doc.get("field_name"))
            ),
        ));
    }
    Ok(())
}

/// `PropertySetter.validate_decimal_length`: only `doctype_or_field == "DocField"` and `property == "length"`;
/// no meta field (cache) `df` -> skip; otherwise `validate_decimal_length(frappe._dict(df.as_dict(),
/// length=self.value), df)`.
async fn ps_validate_decimal_length(ctx: &mut Ctx, doc: &karat_core::Document) -> FrappeResult<()> {
    if text(doc.get("doctype_or_field")) != Some("DocField")
        || text(doc.get("property")) != Some("length")
    {
        return Ok(());
    }
    let dt = py_str(doc.get("doc_type"));
    let loaded = karat_meta::get_meta(ctx, &dt)
        .await
        .map_err(FrappeError::from);
    let meta = match loaded {
        Ok(meta) => meta,
        Err(e) if e.exc == ExcType::NotImplementedError => {
            return ps_validate_decimal_length_without_meta(ctx, doc, &dt).await;
        }
        Err(e) => return Err(e),
    };
    let Some(field_name) = text(doc.get("field_name")) else {
        return Ok(());
    };
    let Some(df) = meta.get_field(field_name) else {
        return Ok(());
    };
    let old: Row = df.values.clone();
    let mut new = old.clone();
    new.insert(
        "length".to_owned(),
        doc.get("value").cloned().unwrap_or(Value::Null),
    );
    validate_decimal_length(ctx, &new, Some(&old))
}

/// [`ps_validate_decimal_length`] when the meta of that DocType is D-4 (S-DOC-20: there is an Int/Check Property
/// Setter outside i64 from before DEV-78 or from Frappe). Without this branch a broken `length` Property Setter
/// cannot be repaired by saving, because its own check loads the broken meta. `fieldtype` is read from the field
/// row, and the old value counts as different, so the 21..65 limit of decimal fields still applies.
async fn ps_validate_decimal_length_without_meta(
    ctx: &mut Ctx,
    doc: &karat_core::Document,
    dt: &str,
) -> FrappeResult<()> {
    let Some(field_name) = text(doc.get("field_name")) else {
        return Ok(());
    };
    let mut fieldtype = super::docfield_value(ctx, dt, field_name, "fieldtype").await?;
    if fieldtype.is_none() {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `fieldtype` FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` = ? LIMIT 1",
            &[Value::from(dt), Value::from(field_name)],
        )
        .await?;
        fieldtype = rows.first().and_then(|r| r.get("fieldtype").cloned());
    }
    let mut row = Row::new();
    row.insert("fieldname".to_owned(), Value::from(field_name));
    row.insert("fieldtype".to_owned(), fieldtype.unwrap_or(Value::Null));
    row.insert(
        "length".to_owned(),
        doc.get("value").cloned().unwrap_or(Value::Null),
    );
    validate_decimal_length(ctx, &row, None)
}

/// DEV-78 rejection message. Karat text: upstream has no counterpart.
pub const INT_RANGE_MESSAGE: &str =
    "Value is outside the supported integer range (-9223372036854775808 to 9223372036854775807)";

/// `property_type` is Int/Check and `cast` of `str(value)` is outside i64 (DEV-78). Text that is not a number and
/// text longer than 4,300 digits become 0 like upstream, so they are not out of range.
pub(super) fn int_out_of_range(property_type: &str, value: Option<&Value>) -> bool {
    matches!(property_type, "Int" | "Check")
        && value
            .filter(|v| !matches!(v, Value::Null | Value::Int(_)))
            .is_some_and(|v| {
                karat_core::cast::cint_sbool_checked(Some(&crate::pyval::cstr(v))).is_err()
            })
}

/// DEV-78 rejection (417 `ValidationError`) for `property` of `doc_type`.
pub(super) fn int_range_error(ctx: &mut Ctx, doc_type: &str, property: &str) -> FrappeError {
    let msg = format!("{doc_type} <strong>{property}</strong>: {INT_RANGE_MESSAGE}");
    ctx.throw(ExcType::ValidationError, msg)
}

/// DEV-78 (K-M6-18): upstream accepts numbers of any size and `Meta.apply_property_setters` loads them as an
/// unbounded `int`. Karat's meta stores i64, so such a value makes every load of that DocType's meta answer with
/// D-4 (S-DOC-20). Karat rejects it on save.
fn check_int_range(ctx: &mut Ctx, doc: &karat_core::Document) -> FrappeResult<()> {
    let property_type = text(doc.get("property_type")).unwrap_or_default();
    if !int_out_of_range(property_type, doc.get("value")) {
        return Ok(());
    }
    let (dt, prop) = (py_str(doc.get("doc_type")), py_str(doc.get("property")));
    Err(int_range_error(ctx, &dt, &prop))
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    validate_fieldtype_change(ctx, &st.doc)?;
    ps_validate_decimal_length(ctx, &st.doc).await?;
    check_int_range(ctx, &st.doc)?;
    let doc_type = py_str(st.doc.get("doc_type"));
    if st.is_new() {
        let filters = PsFilters {
            doc_type: doc_type.clone(),
            property: text(st.doc.get("property")).map(str::to_owned),
            field_name: text(st.doc.get("field_name")).map(str::to_owned),
            row_name: text(st.doc.get("row_name")).map(str::to_owned),
            doctype_or_field: text(st.doc.get("doctype_or_field")).map(str::to_owned),
        };
        delete_property_setter(ctx, &filters).await?;
    }
    let dt = text(st.doc.get("doc_type")).map(str::to_owned);
    clear_cache_for(ctx, dt.as_deref()).await
}

async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let flagged = ctx.ext.get::<ValidateFieldsFlag>().is_some_and(|f| f.0);
    // `if frappe.flags.in_patch: self.flags.validate_fields_for_doctype = False`.
    if !st.flags.ignore_validate && flagged && !ctx.flags.in_patch {
        let dt = py_str(st.doc.get("doc_type"));
        validate_fields_for_doctype(ctx, &dt).await?;
    }
    Ok(())
}

/// Filters of `delete_property_setter(doc_type, property=None, field_name=None, row_name=None,
/// doctype_or_field=None)`: only truthy values enter the filter.
#[derive(Debug, Clone, Default)]
pub struct PsFilters {
    pub doc_type: String,
    pub property: Option<String>,
    pub field_name: Option<String>,
    pub row_name: Option<String>,
    pub doctype_or_field: Option<String>,
}

impl PsFilters {
    pub fn doctype(doc_type: &str) -> Self {
        Self {
            doc_type: doc_type.to_owned(),
            ..Self::default()
        }
    }
}

/// `delete_property_setter(...)` -> `_delete_property_setters(filters)`:
/// `frappe.get_all("Property Setter", filters, pluck="name")` (default order `creation desc`), then
/// `delete(ignore_permissions=True, force=True)` on every document (`on_trash` clears the cache of its DocType).
pub async fn delete_property_setter(ctx: &mut Ctx, f: &PsFilters) -> FrappeResult<()> {
    let mut sql = "SELECT `name` FROM `tabProperty Setter` WHERE `doc_type` = ?".to_owned();
    let mut params = vec![Value::from(f.doc_type.as_str())];
    for (col, v) in [
        ("property", &f.property),
        ("field_name", &f.field_name),
        ("row_name", &f.row_name),
        ("doctype_or_field", &f.doctype_or_field),
    ] {
        if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
            sql.push_str(&format!(" AND `{col}` = ?"));
            params.push(Value::from(v));
        }
    }
    sql.push_str(" ORDER BY `creation` DESC");
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    let names: Vec<Value> = rows.iter().filter_map(|r| r.get("name").cloned()).collect();
    let opts = DeleteOpts {
        force: true,
        ignore_permissions: true,
        ..DeleteOpts::default()
    };
    for name in names {
        delete_doc(ctx, DOCTYPE, &name, &opts).await?;
    }
    Ok(())
}

/// Arguments of `frappe.make_property_setter(args, ignore_validate=False, validate_fields_for_doctype=True,
/// is_system_generated=True, *, module=None)`.
#[derive(Debug, Clone)]
pub struct MakePs {
    pub doctype: Option<String>,
    pub doctype_or_field: Option<String>,
    pub fieldname: Option<String>,
    pub row_name: Option<String>,
    pub property: String,
    pub value: Value,
    pub property_type: Option<String>,
    pub ignore_validate: bool,
    pub validate_fields_for_doctype: bool,
    pub is_system_generated: bool,
    pub module: Option<String>,
}

impl MakePs {
    /// Upstream defaults: `validate_fields_for_doctype=True`, `is_system_generated=True`.
    pub fn new(doctype: &str, property: &str, value: Value) -> Self {
        Self {
            doctype: Some(doctype.to_owned()),
            doctype_or_field: None,
            fieldname: None,
            row_name: None,
            property: property.to_owned(),
            value,
            property_type: None,
            ignore_validate: false,
            validate_fields_for_doctype: true,
            is_system_generated: true,
            module: None,
        }
    }
}

/// `frappe.make_property_setter(args, ...)` (`frappe/__init__.py` 1207-1260): empty `doctype_or_field` ->
/// `DocField`, and `property_type` from the fieldtype of the DocField `DocField.<property>` (or `Data`); without
/// `doctype` -> every DocType that has a DocField named `fieldname`; per DocType `property_type` from the fieldtype
/// of that field when still empty; a new `__islocal` document (`create` permission on Property Setter of the
/// current user, without `ignore_permissions`), `validate_fieldtype_change()`, then `insert()`.
pub async fn make_property_setter(ctx: &mut Ctx, mut args: MakePs) -> FrappeResult<()> {
    if args.doctype_or_field.as_deref().is_none_or(str::is_empty) {
        args.doctype_or_field = Some("DocField".to_owned());
        if args.property_type.as_deref().is_none_or(str::is_empty) {
            let ft = super::docfield_value(ctx, "DocField", &args.property, "fieldtype").await?;
            args.property_type = Some(non_empty_text(ft).unwrap_or_else(|| "Data".to_owned()));
        }
    }
    let doctypes: Vec<String> = match args.doctype.as_deref().filter(|d| !d.is_empty()) {
        Some(d) => vec![d.to_owned()],
        None => {
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT DISTINCT `parent` FROM `tabDocField` WHERE `fieldname` = ?",
                &[args.fieldname.as_deref().map_or(Value::Null, Value::from)],
            )
            .await?;
            rows.iter()
                .filter_map(|r| {
                    r.get("parent")
                        .and_then(crate::pyval::as_str)
                        .map(str::to_owned)
                })
                .collect()
        }
    };
    for doctype in doctypes {
        if args.property_type.as_deref().is_none_or(str::is_empty) {
            let ft = match args.fieldname.as_deref() {
                Some(f) => super::docfield_value(ctx, &doctype, f, "fieldtype").await?,
                None => None,
            };
            args.property_type = Some(non_empty_text(ft).unwrap_or_else(|| "Data".to_owned()));
        }
        let opt = |v: &Option<String>| v.as_deref().map_or(Value::Null, Value::from);
        let mut values: IndexMap<String, Value> = IndexMap::new();
        values.insert("doctype_or_field".into(), opt(&args.doctype_or_field));
        values.insert("doc_type".into(), Value::from(doctype.as_str()));
        values.insert("module".into(), opt(&args.module));
        values.insert("field_name".into(), opt(&args.fieldname));
        values.insert("row_name".into(), opt(&args.row_name));
        values.insert("property".into(), Value::from(args.property.as_str()));
        values.insert("value".into(), args.value.clone());
        values.insert(
            "property_type".into(),
            Value::from(
                args.property_type
                    .as_deref()
                    .filter(|t| !t.is_empty())
                    .unwrap_or("Data"),
            ),
        );
        values.insert(
            "is_system_generated".into(),
            Value::Int(i64::from(args.is_system_generated)),
        );
        values.insert("__islocal".into(), Value::Int(1));
        let mut ps = DocState::from_values(ctx, DOCTYPE, values).await?;
        ps.flags.ignore_validate = args.ignore_validate;
        validate_fieldtype_change(ctx, &ps.doc)?;
        insert_validated(ctx, &mut ps, args.validate_fields_for_doctype).await?;
    }
    Ok(())
}

/// `insert` with `flags.validate_fields_for_doctype`; the previous value is restored on an error too.
pub(crate) async fn insert_validated(
    ctx: &mut Ctx,
    ps: &mut DocState,
    validate_fields: bool,
) -> FrappeResult<()> {
    let prev = ctx.ext.insert(ValidateFieldsFlag(validate_fields));
    let res = crate::lifecycle::insert(ctx, ps).await;
    match prev {
        Some(p) => {
            ctx.ext.insert(p);
        }
        None => {
            ctx.ext.remove::<ValidateFieldsFlag>();
        }
    }
    res
}

/// Non-empty text from a DB value.
fn non_empty_text(v: Option<Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) if !s.is_empty() => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn property_setter_name_follows_upstream_format() {
        let s = |x: &str| Some(Value::from(x));
        assert_eq!(
            ps_name(
                s("ToDo").as_ref(),
                s("status").as_ref(),
                None,
                s("hidden").as_ref()
            ),
            "ToDo-status-hidden"
        );
        assert_eq!(
            ps_name(
                s("ToDo").as_ref(),
                s("").as_ref(),
                s("row1").as_ref(),
                s("hidden").as_ref()
            ),
            "ToDo-row1-hidden"
        );
        assert_eq!(
            ps_name(
                s("ToDo").as_ref(),
                Some(&Value::Null),
                None,
                s("sort_field").as_ref()
            ),
            "ToDo-main-sort_field"
        );
        assert_eq!(ps_name(None, None, None, None), "None-main-None");
    }

    #[test]
    fn registered_as_ported() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        let ctl = PropertySetterController;
        assert_eq!(ctl.events(), EVENTS);
    }

    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let e = m.get(DOCTYPE).expect("Property Setter in the manifest");
        for (k, v) in [
            ("hook:autoname", "b18f7a744e8e0ca3"),
            ("hook:on_trash", "b9ac4a7262f04062"),
            ("hook:on_update", "b69919add7e924cb"),
            ("hook:validate", "07e14b991383171d"),
            ("method:get_permission_log_options", "2692f23c9799955e"),
            ("method:validate_decimal_length", "60debb7762bffcbe"),
            ("method:validate_fieldtype_change", "b055a2365ac6af1c"),
            ("module:delete_property_setter", "b271e5bf2ad0475e"),
            ("module:_delete_property_setters", "683fd68760c2a737"),
            ("module:make_property_setter", "3483219971867660"),
        ] {
            assert_eq!(e.fingerprints.get(k).map(String::as_str), Some(v), "{k}");
        }
        let mut hooks = e.hooks.clone();
        hooks.sort();
        assert_eq!(hooks, ["autoname", "on_trash", "on_update", "validate"]);
        assert!(e.perm_log);
    }
}
