//! Controller Property Setter `Ported` (M5 S16, FR-DESK-8, M5-D10 e; ADR 0004 varian D+):
//! `frappe/custom/doctype/property_setter/property_setter.py`.
//!
//! - `autoname` (34-37): `"{doc_type}-{field_name or row_name or 'main'}-{property}"`.
//! - `validate` (39-49): `validate_fieldtype_change` (`naming_series`), `validate_decimal_length` (meta segar dari
//!   cache, `frappe._dict(df.as_dict(), length=self.value)`), Property Setter lama untuk properti yang sama dihapus
//!   bila dokumen baru (`delete_property_setter`), lalu `frappe.clear_cache(doctype=self.doc_type)`.
//! - `on_trash` (51-52): `frappe.clear_cache(doctype=self.doc_type)`.
//! - `on_update` (70-75): `validate_fields_for_doctype(doc_type)` hanya bila `flags.validate_fields_for_doctype`
//!   (dipasang `make_property_setter`; insert REST/savedocs tidak memasangnya). Flag itu atribut instance upstream;
//!   Karat menyimpannya di [`ValidateFieldsFlag`] (`ctx.ext`) selama `insert` dari [`make_property_setter`].
//! - `get_permission_log_options` (77-85): hanya properti `ignore_user_permissions`/`permlevel`.
//! - Fungsi modul: [`make_property_setter`] (`frappe/__init__.py:make_property_setter` 1207-1260, juga
//!   `property_setter.py:make_property_setter` 88-113), [`delete_property_setter`] (116-128,
//!   `_delete_property_setters` 186-190).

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

/// Event yang diklaim (manifest Property Setter: `autoname`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::Autoname,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `not_allowed_fieldtype_change`.
pub const NOT_ALLOWED_FIELDTYPE_CHANGE: &[&str] = &["naming_series"];

/// `ps.flags.validate_fields_for_doctype` selama `insert` dari [`make_property_setter`] (atribut instance upstream,
/// dibaca `on_update`). Bawaan (tanpa nilai di `ctx.ext`) = tidak dipasang.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidateFieldsFlag(pub bool);

/// Controller Property Setter.
pub struct PropertySetterController;

/// Daftarkan Property Setter `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PropertySetterController));
}

impl DocController for PropertySetterController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    /// `get_permission_log_options(event)`: properti `ignore_user_permissions`/`permlevel` -> `{"for_doctype":
    /// "DocType", "for_document": self.doc_type, "fields": ("value", "property", "field_name")}`, selain itu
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
                Event::Autoname => autoname(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => {
                    let dt = text(st.doc.get("doc_type")).map(str::to_owned);
                    clear_cache_for(ctx, dt.as_deref()).await?;
                }
                other => {
                    return Err(FrappeError::internal(format!(
                        "PropertySetterController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// Nama Property Setter: `"{doctype}-{field}-{property}".format(doctype=doc_type, field=field_name or row_name or
/// "main", property=property)` (`str.format` memakai `str()`: None -> "None").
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

/// `autoname`: nama tetap, lalu `validate_name` (`naming.set_new_name`). `run_method("autoname")` Karat jalan
/// sebelum `naming.document_set_new_name` (lifecycle.rs), jadi nama dikunci dengan `flags.name_set`.
async fn autoname(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = ps_name(
        st.doc.get("doc_type"),
        st.doc.get("field_name"),
        st.doc.get("row_name"),
        st.doc.get("property"),
    );
    let meta = st.metas.parent.clone();
    let name = crate::naming::validate_name_value(ctx, &meta, &Value::Str(name)).await?;
    st.doc.set("name", name);
    st.flags.name_set = true;
    Ok(())
}

/// `validate_fieldtype_change`: `property == "fieldtype"` untuk `naming_series` ditolak.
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

/// `PropertySetter.validate_decimal_length`: hanya `doctype_or_field == "DocField"` dan `property == "length"`;
/// field meta (cache) `df` tidak ada -> lewati; selain itu `validate_decimal_length(frappe._dict(df.as_dict(),
/// length=self.value), df)`.
async fn ps_validate_decimal_length(ctx: &mut Ctx, doc: &karat_core::Document) -> FrappeResult<()> {
    if text(doc.get("doctype_or_field")) != Some("DocField")
        || text(doc.get("property")) != Some("length")
    {
        return Ok(());
    }
    let dt = py_str(doc.get("doc_type"));
    let meta = karat_meta::get_meta(ctx, &dt).await?;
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
    validate_decimal_length(&new, Some(&old)).map_err(|f| f.into_error(ctx))
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    validate_fieldtype_change(ctx, &st.doc)?;
    ps_validate_decimal_length(ctx, &st.doc).await?;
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
    if !st.flags.ignore_validate && flagged {
        let dt = py_str(st.doc.get("doc_type"));
        validate_fields_for_doctype(ctx, &dt).await?;
    }
    Ok(())
}

/// Filter `delete_property_setter(doc_type, property=None, field_name=None, row_name=None, doctype_or_field=None)`:
/// hanya nilai yang truthy yang masuk filter.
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

/// `delete_property_setter(...)` -> `_delete_property_setters(filters)`: `frappe.get_all("Property Setter", filters,
/// pluck="name")` (urutan bawaan `creation desc`), lalu setiap dokumen `delete(ignore_permissions=True, force=True)`
/// (`on_trash` membersihkan cache DocType-nya).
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

/// Argumen `frappe.make_property_setter(args, ignore_validate=False, validate_fields_for_doctype=True,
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
    /// Bawaan upstream: `validate_fields_for_doctype=True`, `is_system_generated=True`.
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

/// `frappe.make_property_setter(args, ...)` (`frappe/__init__.py` 1207-1260): `doctype_or_field` kosong -> `DocField`
/// dan `property_type` dari fieldtype DocField `DocField.<property>` (atau `Data`); tanpa `doctype` -> setiap
/// DocType yang punya DocField bernama `fieldname`; per DocType `property_type` dari fieldtype field itu bila masih
/// kosong; dokumen baru `__islocal` (izin `create` Property Setter user sekarang, tanpa `ignore_permissions`),
/// `validate_fieldtype_change()`, lalu `insert()`.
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
        let prev = ctx
            .ext
            .insert(ValidateFieldsFlag(args.validate_fields_for_doctype));
        let res = crate::lifecycle::insert(ctx, &mut ps).await;
        match prev {
            Some(p) => {
                ctx.ext.insert(p);
            }
            None => {
                ctx.ext.remove::<ValidateFieldsFlag>();
            }
        }
        res?;
    }
    Ok(())
}

/// Teks tidak kosong dari nilai DB.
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
    fn nama_property_setter_mengikuti_format_upstream() {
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
    fn terdaftar_sebagai_ported() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        let ctl = PropertySetterController;
        assert_eq!(ctl.events(), EVENTS);
    }

    #[test]
    fn sidik_jari_upstream_dipin() {
        let m = crate::controller::core_manifest().expect("manifest");
        let e = m.get(DOCTYPE).expect("Property Setter di manifest");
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
