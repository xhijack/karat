//! `DocMeta`: the effective meta of one DocType (`frappe.model.meta.Meta`) and its serialisation (`_serialize`).
//!
//! This type only holds data and the rules for the JSON shape; loading from the DB, `sort_fields`, property setters,
//! and the cache are in the crate `karat-meta`. Its representation mirrors the `__dict__` of the Python object because
//! the order of the JSON keys (orjson, insertion order) follows the order of those attributes (docs/m1/meta.md §2.1,
//! §2.4):
//!
//! - [`MetaRow`]: one child document (DocField, DocPerm, Custom DocPerm, DocType Action/Link/State) as
//!   is, DB columns in the ordinal order of the table, plus attributes that are set later (`is_custom_field`,
//!   `added`) at the end.
//! - [`DocMeta`]: `doctype`, the `tabDocType` columns (ordinal order, `name` first), five child lists, extra
//!   attributes from DocType-level Property Setters, then `is_large_table`.
//!
//! The pure `Meta.get_*` helpers (docs/m2/meta.md 2.3) are [`DocMeta`] methods without a DB: those that need a user
//! (roles) get the data from the caller (`karat-perm`), those that need the parent's meta get an `Option<&DocMeta>`.

use crate::model::default_field_label;
use crate::value::Value;
use indexmap::IndexMap;
use serde_json::{Map, Value as Json};
use std::sync::{Arc, OnceLock};

// The `frappe.model` constants have moved to [`crate::model`] (M2, FR-META-2); re-exported here so that the M1 imports
// `karat_core::meta::X` keep working. New code imports from `karat_core::model`.
pub use crate::model::{
    CHILD_TABLE_FIELDS, DATA_FIELDTYPES, DOCTYPE_TABLE_FIELDS, DOCTYPES_FOR_DOCTYPE,
    META_DEFAULT_FIELDS, NO_VALUE_FIELDS, SPECIAL_DOCTYPES, TABLE_FIELDS, is_data_fieldtype,
    is_no_value_fieldtype, is_table_fieldtype,
};

/// `model/meta.py:_serialize`: an attribute value is kept if it is `None` (only with `no_nulls=False`) or
/// `isinstance(value, str | int | float | datetime)`. `bool` counts as `int`. `date` and `timedelta` are not
/// subclasses of `datetime`, so they are skipped; so are dicts and lists of non-documents.
pub fn serializable(v: &Value, no_nulls: bool) -> Option<Json> {
    match v {
        Value::Null => (!no_nulls).then_some(Json::Null),
        Value::Int(_) | Value::Float(_) | Value::Str(_) | Value::Datetime(_) => Some(v.to_json()),
        Value::Date(_) | Value::Time(_) => None,
        Value::Json(j) => match j {
            Json::Null => (!no_nulls).then_some(Json::Null),
            Json::Bool(_) | Json::Number(_) | Json::String(_) => Some(j.clone()),
            Json::Array(_) | Json::Object(_) => None,
        },
    }
}

/// One child document of a meta (the `Document` made by `_init_child`): `doctype` and then the attributes in `__dict__`
/// order.
#[derive(Debug, Clone, PartialEq)]
pub struct MetaRow {
    /// `"DocField"`, `"DocPerm"`, `"Custom DocPerm"`, `"DocType Link"`, ...
    pub doctype: String,
    /// Attributes after `doctype` (DB columns starting with `name`, then attributes that are set later).
    pub values: IndexMap<String, Value>,
}

impl MetaRow {
    pub fn new(doctype: impl Into<String>, values: IndexMap<String, Value>) -> Self {
        Self {
            doctype: doctype.into(),
            values,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// Text value (None if missing, null, or not text).
    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.values.get(key) {
            Some(Value::Str(s)) => Some(s),
            Some(Value::Json(Json::String(s))) => Some(s),
            _ => None,
        }
    }

    /// `cint(d.get(key))`.
    pub fn get_int(&self, key: &str) -> i64 {
        value_cint(self.values.get(key))
    }

    /// `bool(d.get(key))`.
    pub fn truthy(&self, key: &str) -> bool {
        value_truthy(self.values.get(key))
    }

    /// `Document.set(key, value)` for a scalar attribute: an existing key is replaced in place, a new key goes at the
    /// end.
    pub fn set(&mut self, key: impl Into<String>, value: Value) {
        self.values.insert(key.into(), value);
    }

    pub fn name(&self) -> Option<&str> {
        self.get_str("name")
    }

    pub fn fieldname(&self) -> Option<&str> {
        self.get_str("fieldname")
    }

    pub fn fieldtype(&self) -> &str {
        self.get_str("fieldtype").unwrap_or("")
    }

    pub fn options(&self) -> Option<&str> {
        self.get_str("options")
    }

    /// `getattr(df, "is_custom_field", False)`.
    pub fn is_custom_field(&self) -> bool {
        self.truthy("is_custom_field")
    }

    /// `_serialize(child, no_nulls, is_child=True)`.
    pub fn to_json(&self, no_nulls: bool) -> Map<String, Json> {
        let mut out = Map::new();
        out.insert("doctype".into(), Json::String(self.doctype.clone()));
        for (k, v) in &self.values {
            if k == "doctype" {
                continue;
            }
            if let Some(j) = serializable(v, no_nulls) {
                out.insert(k.clone(), j);
            }
        }
        out
    }
}

/// `cint` for [`Value`].
pub fn value_cint(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(i)) => *i,
        Some(Value::Float(f)) if f.is_finite() => f.trunc() as i64,
        Some(Value::Str(s)) => crate::pystr::cint_str(s),
        Some(Value::Json(j)) => crate::pystr::cint(j),
        _ => 0,
    }
}

/// `bool(x)` for [`Value`].
pub fn value_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Float(f)) => *f != 0.0,
        Some(Value::Str(s)) => !s.is_empty(),
        Some(Value::Date(_) | Value::Datetime(_)) => true,
        Some(Value::Time(d)) => !d.is_zero(),
        Some(Value::Json(j)) => crate::pystr::truthy(j),
    }
}

/// Effective meta of one DocType (`frappe.get_meta(doctype)`).
#[derive(Debug, Clone, PartialEq)]
pub struct DocMeta {
    /// `meta.name` (the value from the DB, may differ in case from the name requested).
    pub name: String,
    /// `tabDocType` columns in ordinal order (`name` first), after DocType-level Property Setters.
    pub attrs: IndexMap<String, Value>,
    pub fields: Vec<MetaRow>,
    pub permissions: Vec<MetaRow>,
    pub actions: Vec<MetaRow>,
    pub links: Vec<MetaRow>,
    pub states: Vec<MetaRow>,
    /// New attributes from DocType-level Property Setters (e.g. `field_order`, `links_order`), in order of application.
    pub extra_attrs: IndexMap<String, Value>,
    /// `None` for special doctypes (the key is missing from the JSON).
    pub is_large_table: Option<bool>,
    /// `get_table_columns(self.name)` (ordinal order) for a special doctype whose table exists; filled in by the
    /// loader, used by [`DocMeta::valid_columns`]. `None` for other DocTypes (and for a special doctype without a
    /// table, only during install). Not serialised.
    pub table_columns: Option<Arc<Vec<String>>>,
}

/// Field returned by a meta helper, either a DocField row or a synthetic upstream `frappe._dict`
/// (`Meta.standard_set_once_fields`, the field `name` in `get_global_search_fields`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldRef<'a> {
    Row(&'a MetaRow),
    Std {
        fieldname: &'static str,
        fieldtype: &'static str,
        label: Option<&'static str>,
    },
}

impl<'a> FieldRef<'a> {
    pub fn fieldname(&self) -> Option<&'a str> {
        match self {
            FieldRef::Row(r) => r.fieldname(),
            FieldRef::Std { fieldname, .. } => Some(fieldname),
        }
    }

    pub fn fieldtype(&self) -> &'a str {
        match self {
            FieldRef::Row(r) => r.fieldtype(),
            FieldRef::Std { fieldtype, .. } => fieldtype,
        }
    }

    /// `df.get("label")`.
    pub fn label(&self) -> Option<&'a str> {
        match self {
            FieldRef::Row(r) => r.get_str("label"),
            FieldRef::Std { label, .. } => *label,
        }
    }
}

/// `df.permlevel` / `perm.permlevel` as a Python value for set membership: the column `permlevel` is an
/// int in the DB, NULL is kept as `None` (docs/m2/meta.md pitfall 8: do not normalise it to 0). Any other
/// non-int value is treated like NULL.
pub fn permlevel_of(row: &MetaRow) -> Option<i64> {
    match row.get("permlevel") {
        Some(Value::Int(i)) => Some(*i),
        Some(Value::Float(f)) if f.is_finite() && f.fract() == 0.0 => Some(*f as i64),
        Some(Value::Json(Json::Bool(b))) => Some(i64::from(*b)),
        Some(Value::Json(Json::Number(n))) => n.as_i64(),
        _ => None,
    }
}

/// `model/meta.py:_get_fetch_from_link_fieldname(df)`: the part before the first dot of `fetch_from`, if the field
/// has a value and `fetch_from` contains a dot.
pub fn fetch_from_link_fieldname(df: &MetaRow) -> Option<&str> {
    if is_no_value_fieldtype(df.fieldtype()) {
        return None;
    }
    let fetch_from = df.get_str("fetch_from").filter(|s| !s.is_empty())?;
    fetch_from.split_once('.').map(|(link, _)| link)
}

/// `model/document.py:DOCTYPE_TABLE_FIELDS` as meta rows: `_dict(fieldname=..., options=...)` without other keys
/// (`fieldtype` and `is_virtual` empty), in upstream order (M6 V7).
fn doctype_table_rows() -> &'static [MetaRow] {
    static ROWS: OnceLock<Vec<MetaRow>> = OnceLock::new();
    ROWS.get_or_init(|| {
        DOCTYPE_TABLE_FIELDS
            .iter()
            .map(|(fieldname, options)| {
                let mut values = IndexMap::new();
                values.insert("fieldname".to_owned(), Value::from(*fieldname));
                values.insert("options".to_owned(), Value::from(*options));
                MetaRow::new("DocField", values)
            })
            .collect()
    })
}

impl DocMeta {
    /// An empty meta named `name` (used by the loader and tests).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            attrs: IndexMap::new(),
            fields: Vec::new(),
            permissions: Vec::new(),
            actions: Vec::new(),
            links: Vec::new(),
            states: Vec::new(),
            extra_attrs: IndexMap::new(),
            is_large_table: None,
            table_columns: None,
        }
    }

    /// `meta.get(key)`: a DocType column or an extra attribute.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.extra_attrs.get(key).or_else(|| self.attrs.get(key))
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Value::Str(s)) => Some(s),
            Some(Value::Json(Json::String(s))) => Some(s),
            _ => None,
        }
    }

    pub fn truthy(&self, key: &str) -> bool {
        value_truthy(self.get(key))
    }

    /// `Meta.set(key, value)` for a scalar attribute: an existing column is replaced in place, a new attribute goes to
    /// [`DocMeta::extra_attrs`].
    pub fn set_attr(&mut self, key: &str, value: Value) {
        if let Some(slot) = self.attrs.get_mut(key) {
            *slot = value;
        } else {
            self.extra_attrs.insert(key.to_owned(), value);
        }
    }

    pub fn istable(&self) -> bool {
        self.truthy("istable")
    }

    pub fn issingle(&self) -> bool {
        self.truthy("issingle")
    }

    pub fn is_virtual(&self) -> bool {
        self.truthy("is_virtual")
    }

    pub fn is_submittable(&self) -> bool {
        self.truthy("is_submittable")
    }

    /// `meta.custom`: a DocType made by a user (no source file).
    pub fn custom(&self) -> bool {
        self.truthy("custom")
    }

    pub fn module(&self) -> Option<&str> {
        self.get_str("module")
    }

    pub fn is_special(&self) -> bool {
        SPECIAL_DOCTYPES.contains(&self.name.as_str())
    }

    /// Child list by DocType fieldname (`fields`, `permissions`, `actions`, `links`, `states`).
    pub fn child_list(&self, fieldname: &str) -> Option<&Vec<MetaRow>> {
        match fieldname {
            "fields" => Some(&self.fields),
            "permissions" => Some(&self.permissions),
            "actions" => Some(&self.actions),
            "links" => Some(&self.links),
            "states" => Some(&self.states),
            _ => None,
        }
    }

    pub fn child_list_mut(&mut self, fieldname: &str) -> Option<&mut Vec<MetaRow>> {
        match fieldname {
            "fields" => Some(&mut self.fields),
            "permissions" => Some(&mut self.permissions),
            "actions" => Some(&mut self.actions),
            "links" => Some(&mut self.links),
            "states" => Some(&mut self.states),
            _ => None,
        }
    }

    /// `meta.get_field(fieldname)` (`_fields[fieldname]`: the last entry wins if a name is duplicated).
    pub fn get_field(&self, fieldname: &str) -> Option<&MetaRow> {
        self.fields
            .iter()
            .rev()
            .find(|f| f.fieldname() == Some(fieldname))
    }

    pub fn has_field(&self, fieldname: &str) -> bool {
        self.get_field(fieldname).is_some()
    }

    /// `meta.get_table_fields(include_computed)`: fields of type Table/Table MultiSelect. For `DocType`, upstream uses
    /// `model/document.py:DOCTYPE_TABLE_FIELDS` (`model/meta.py:init_field_caches`, a `_dict` with only `fieldname` and
    /// `options`), not DocFields: the five synthetic rows [`doctype_table_rows`] (M6 V7).
    pub fn table_fields(&self, include_computed: bool) -> Vec<&MetaRow> {
        if self.name == "DocType" {
            return doctype_table_rows().iter().collect();
        }
        self.fields
            .iter()
            .filter(|f| is_table_fieldtype(f.fieldtype()))
            .filter(|f| include_computed || f.get_int("is_virtual") == 0)
            .collect()
    }

    /// `meta._table_doctypes` / `_non_computed_table_doctypes`: fieldname -> doctype child.
    pub fn table_doctypes(&self, include_computed: bool) -> IndexMap<String, String> {
        if self.name == "DocType" {
            return DOCTYPE_TABLE_FIELDS
                .iter()
                .map(|(f, d)| ((*f).to_owned(), (*d).to_owned()))
                .collect();
        }
        self.table_fields(include_computed)
            .into_iter()
            .map(|f| {
                (
                    f.fieldname().unwrap_or_default().to_owned(),
                    f.options().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    /// `model/meta.py:Meta._valid_columns` (`get_valid_columns`). For a special doctype whose table exists
    /// ([`DocMeta::table_columns`] filled in by the loader): the table's columns in ordinal order without `_comments`
    /// (DocType has 89 columns, including `_last_update`, `colour`, `_user_tags`; finding QRY-1 of the M1 review).
    /// Otherwise `default_fields` + fieldnames of a data type that are not virtual (+ `parent*` for a child).
    pub fn valid_columns(&self) -> Vec<String> {
        if self.is_special()
            && let Some(cols) = &self.table_columns
        {
            return cols.iter().filter(|c| *c != "_comments").cloned().collect();
        }
        let mut out: Vec<String> = META_DEFAULT_FIELDS
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        out.extend(
            self.fields
                .iter()
                .filter(|f| !f.truthy("is_virtual") && is_data_fieldtype(f.fieldtype()))
                .filter_map(|f| f.fieldname().map(str::to_owned)),
        );
        if self.istable() {
            out.extend(CHILD_TABLE_FIELDS.iter().map(|s| (*s).to_owned()));
        }
        out
    }

    /// `meta._valid_fields` (`get_valid_fields`): like [`DocMeta::valid_columns`] without filtering out virtual
    /// fields. This order determines the key order of `Document.as_dict`.
    pub fn valid_fields(&self) -> Vec<String> {
        let mut out: Vec<String> = META_DEFAULT_FIELDS
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        out.extend(
            self.fields
                .iter()
                .filter(|f| is_data_fieldtype(f.fieldtype()))
                .filter_map(|f| f.fieldname().map(str::to_owned)),
        );
        if self.istable() {
            out.extend(CHILD_TABLE_FIELDS.iter().map(|s| (*s).to_owned()));
        }
        out
    }

    /// `self.get("fields", {"fieldtype": ft})`.
    fn fields_of_type<'a>(&'a self, fieldtype: &'a str) -> impl Iterator<Item = &'a MetaRow> + 'a {
        self.fields
            .iter()
            .filter(move |f| f.fieldtype() == fieldtype)
    }

    /// `Meta.get_link_fields`: `fieldtype == "Link"` and `options != "[Select]"` (options None passes).
    pub fn link_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Link")
            .filter(|f| f.options() != Some("[Select]"))
            .collect()
    }

    /// `Meta.get_dynamic_link_fields`.
    pub fn dynamic_link_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Dynamic Link").collect()
    }

    /// `Meta.get_data_fields`.
    pub fn data_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Data").collect()
    }

    /// `Meta.get_phone_fields`.
    pub fn phone_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Phone").collect()
    }

    /// `Meta.get_select_fields`: `Select` with `options not in ("[Select]", "Loading...")` (None passes).
    pub fn select_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Select")
            .filter(|f| !matches!(f.options(), Some("[Select]" | "Loading...")))
            .collect()
    }

    /// `Meta.get_image_fields` (`Attach Image`).
    pub fn image_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Attach Image").collect()
    }

    /// `Meta.get_code_fields`.
    pub fn code_fields(&self) -> Vec<&MetaRow> {
        self.fields_of_type("Code").collect()
    }

    /// `Meta.get_custom_fields`: the rows from Custom Field.
    pub fn custom_fields(&self) -> Vec<&MetaRow> {
        self.fields.iter().filter(|f| f.is_custom_field()).collect()
    }

    /// `Meta.get_search_fields`: `(search_fields or "name").split(",")` and then `strip()`, `name` is added if
    /// missing. Duplicates and unknown names are not removed.
    pub fn search_fields(&self) -> Vec<String> {
        let raw = self
            .get_str("search_fields")
            .filter(|s| !s.is_empty())
            .unwrap_or("name");
        let mut out: Vec<String> = raw.split(',').map(|s| s.trim().to_owned()).collect();
        if !out.iter().any(|f| f == "name") {
            out.push("name".to_owned());
        }
        out
    }

    /// `Meta.get_select_fieldnames(with_virtual_fields)`: the search fields, plus `title_field` if
    /// `show_title_field_in_link`; a title field with a permlevel (or a virtual one with `with_virtual = false`) is
    /// instead removed from the list.
    pub fn select_fieldnames(&self, with_virtual: bool) -> Vec<String> {
        let mut fieldnames = self.search_fields();
        let title = if self.truthy("show_title_field_in_link") {
            self.get_str("title_field")
                .filter(|s| !s.is_empty())
                .and_then(|t| self.get_field(t))
        } else {
            None
        };
        let Some(title) = title else {
            return fieldnames;
        };
        let title_name = title.fieldname().unwrap_or_default();
        if title.truthy("permlevel") || (title.truthy("is_virtual") && !with_virtual) {
            fieldnames.retain(|f| f != title_name);
            return fieldnames;
        }
        if !fieldnames.iter().any(|f| f == title_name) {
            fieldnames.push(title_name.to_owned());
        }
        fieldnames
    }

    /// `Meta.get_title_field`: `title_field` if truthy, then `"title"` if that field exists, then `"name"`.
    pub fn title_field(&self) -> String {
        if let Some(t) = self.get_str("title_field").filter(|s| !s.is_empty()) {
            return t.to_owned();
        }
        if self.has_field("title") {
            return "title".to_owned();
        }
        "name".to_owned()
    }

    /// `Meta.get_list_fields`: `name` + `in_list_view` fields of a data type, + the attribute `title_field` (not
    /// `get_title_field`) at the end if missing.
    pub fn list_fields(&self) -> Vec<String> {
        let mut out = vec!["name".to_owned()];
        out.extend(
            self.fields
                .iter()
                .filter(|d| d.truthy("in_list_view") && is_data_fieldtype(d.fieldtype()))
                .filter_map(|d| d.fieldname().map(str::to_owned)),
        );
        if let Some(t) = self.get_str("title_field").filter(|s| !s.is_empty())
            && !out.iter().any(|f| f == t)
        {
            out.push(t.to_owned());
        }
        out
    }

    /// `Meta.get_global_search_fields`: `in_global_search == 1` and not no-value, + the synthetic field
    /// `{fieldname: name, fieldtype: Data, label: Name}` if `show_name_in_global_search`.
    pub fn global_search_fields(&self) -> Vec<FieldRef<'_>> {
        let mut out: Vec<FieldRef<'_>> = self
            .fields
            .iter()
            .filter(|d| d.get_int("in_global_search") == 1 && !is_no_value_fieldtype(d.fieldtype()))
            .map(FieldRef::Row)
            .collect();
        if self.truthy("show_name_in_global_search") {
            out.push(FieldRef::Std {
                fieldname: "name",
                fieldtype: "Data",
                label: Some("Name"),
            });
        }
        out
    }

    /// `Meta.get_high_permlevel_fields`: `(df.permlevel or 0) > 0`, including breaks and Table.
    pub fn high_permlevel_fields(&self) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|d| d.get_int("permlevel") > 0)
            .collect()
    }

    /// `Meta.get_fieldnames_with_value(with_field_meta=True, with_virtual_fields)`: fields that are not
    /// `NO_VALUE_FIELDS` (unknown fieldtypes are included); virtual fields are removed unless `with_virtual`.
    pub fn fieldnames_with_value(&self, with_virtual: bool) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|d| {
                !is_no_value_fieldtype(d.fieldtype()) && (with_virtual || !d.truthy("is_virtual"))
            })
            .collect()
    }

    /// `Meta.get_set_only_once_fields`: `set_only_once == 1`, then `creation` (Datetime) and `owner` (Data) from
    /// `standard_set_once_fields` if that fieldname is not there yet.
    pub fn set_only_once_fields(&self) -> Vec<FieldRef<'_>> {
        let mut out: Vec<FieldRef<'_>> = self
            .fields
            .iter()
            .filter(|d| d.get_int("set_only_once") == 1)
            .map(FieldRef::Row)
            .collect();
        for (fieldname, fieldtype) in [("creation", "Datetime"), ("owner", "Data")] {
            if !out.iter().any(|f| f.fieldname() == Some(fieldname)) {
                out.push(FieldRef::Std {
                    fieldname,
                    fieldtype,
                    label: None,
                });
            }
        }
        out
    }

    /// `Meta.get_fields_to_fetch(link_fieldname)`: fields with `fetch_from` `"<link>.<x>"` for one link field,
    /// or (None) for all Link fields of this meta ([`DocMeta::link_fields`]).
    pub fn fields_to_fetch(&self, link_fieldname: Option<&str>) -> Vec<&MetaRow> {
        match link_fieldname {
            Some(link) => self
                .fields
                .iter()
                .filter(|d| fetch_from_link_fieldname(d) == Some(link))
                .collect(),
            None => {
                let links: Vec<&str> = self
                    .link_fields()
                    .into_iter()
                    .filter_map(MetaRow::fieldname)
                    .collect();
                self.fields
                    .iter()
                    .filter(|d| fetch_from_link_fieldname(d).is_some_and(|l| links.contains(&l)))
                    .collect()
            }
        }
    }

    /// `Meta.get_label(fieldname)`: the field's label as is (`None` if the label is NULL), then
    /// `DEFAULT_FIELD_LABELS`, then `"No Label"`.
    pub fn label(&self, fieldname: &str) -> Option<String> {
        if let Some(df) = self.get_field(fieldname) {
            return df.get_str("label").map(str::to_owned);
        }
        Some(
            default_field_label(fieldname)
                .unwrap_or("No Label")
                .to_owned(),
        )
    }

    /// `Meta.get_naming_series_options`: the `options` of field `naming_series` split on `\n` (`""` -> `[""]`), or
    /// `[]`.
    pub fn naming_series_options(&self) -> Vec<String> {
        match self.get_field("naming_series") {
            Some(df) => df
                .options()
                .unwrap_or("")
                .split('\n')
                .map(str::to_owned)
                .collect(),
            None => Vec::new(),
        }
    }

    /// `Meta.is_nested_set`: has the fields `lft` and `rgt`.
    pub fn is_nested_set(&self) -> bool {
        self.has_field("lft") && self.has_field("rgt")
    }

    /// `Meta.get_permissions(parenttype)`: a child table with a parenttype uses the permissions of the parent meta
    /// (the caller passes `parent` = `get_meta(parenttype)`), otherwise its own permissions.
    pub fn permissions_for<'a>(&'a self, parent: Option<&'a DocMeta>) -> &'a [MetaRow] {
        match parent {
            Some(p) if self.istable() => &p.permissions,
            _ => &self.permissions,
        }
    }

    /// `Meta.get_permlevel_access(permission_type, parenttype, user)` without a DB: unique permlevels (in order of
    /// appearance) from the rows of [`DocMeta::permissions_for`] whose `role` is in `roles` (`frappe.get_roles(user)`,
    /// passed by the caller) and `perm.get(ptype)` is truthy. `if_owner` rows are included. NULL is kept as `None`.
    pub fn permlevel_access(
        &self,
        ptype: &str,
        roles: &[String],
        parent: Option<&DocMeta>,
    ) -> Vec<Option<i64>> {
        let mut out: Vec<Option<i64>> = Vec::new();
        for perm in self.permissions_for(parent) {
            let role_ok = perm
                .get_str("role")
                .is_some_and(|r| roles.iter().any(|x| x == r));
            if role_ok && perm.truthy(ptype) {
                let level = permlevel_of(perm);
                if !out.contains(&level) {
                    out.push(level);
                }
            }
        }
        out
    }

    /// The pure part of `Meta.get_masked_fields(parenttype)`: fields with `mask` whose permlevel is not in
    /// `mask_access` (= [`DocMeta::permlevel_access`] `"mask"` for the session user). The Administrator rule (`[]`) and
    /// the cache per user are in the caller (`karat-perm`).
    pub fn masked_fields(&self, mask_access: &[Option<i64>]) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|df| df.truthy("mask") && !mask_access.contains(&permlevel_of(df)))
            .collect()
    }

    /// First part of `_serialize(meta, no_nulls)`: attributes in `__dict__` order up to `is_large_table`.
    /// Empty child lists are skipped here; [`DocMeta::finish_serialize`] sets them to `[]` at the end.
    /// `FormMeta` inserts its asset attributes between these two steps.
    pub fn serialize_attrs(&self, no_nulls: bool) -> Map<String, Json> {
        let mut out = Map::new();
        out.insert("doctype".into(), Json::String("DocType".into()));
        for (k, v) in &self.attrs {
            if let Some(j) = serializable(v, no_nulls) {
                out.insert(k.clone(), j);
            }
        }
        for (fieldname, _) in DOCTYPE_TABLE_FIELDS {
            let rows = self.child_list(fieldname).map_or(&[][..], Vec::as_slice);
            if !rows.is_empty() {
                out.insert(
                    fieldname.to_owned(),
                    Json::Array(
                        rows.iter()
                            .map(|r| Json::Object(r.to_json(no_nulls)))
                            .collect(),
                    ),
                );
            }
        }
        for (k, v) in &self.extra_attrs {
            if let Some(j) = serializable(v, no_nulls) {
                out.insert(k.clone(), j);
            }
        }
        if let Some(b) = self.is_large_table {
            out.insert("is_large_table".into(), Json::Bool(b));
        }
        out
    }

    /// Last step of `_serialize`: `fields`/`permissions`/`actions`/`links`/`states` that are still missing are set to
    /// `[]`.
    pub fn finish_serialize(out: &mut Map<String, Json>) {
        for (fieldname, _) in DOCTYPE_TABLE_FIELDS {
            if out.get(fieldname).is_none_or(Json::is_null) {
                out.insert(fieldname.to_owned(), Json::Array(Vec::new()));
            }
        }
    }

    /// `Meta.as_dict(no_nulls)` = `_serialize(self, no_nulls)`.
    pub fn to_json(&self, no_nulls: bool) -> Map<String, Json> {
        let mut out = self.serialize_attrs(no_nulls);
        Self::finish_serialize(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(doctype: &str, kv: &[(&str, Value)]) -> MetaRow {
        MetaRow::new(
            doctype,
            kv.iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        )
    }

    #[test]
    fn serializable_like_python() {
        assert_eq!(serializable(&Value::Null, true), None);
        assert_eq!(serializable(&Value::Null, false), Some(Json::Null));
        assert_eq!(serializable(&Value::Int(0), true), Some(json!(0)));
        assert_eq!(
            serializable(&Value::Str(String::new()), true),
            Some(json!(""))
        );
        assert_eq!(
            serializable(&Value::Json(json!(false)), true),
            Some(json!(false))
        );
        assert_eq!(serializable(&Value::Json(json!({"a": 1})), false), None);
        let d = time::Date::from_calendar_date(2026, time::Month::December, 7).unwrap();
        assert_eq!(serializable(&Value::Date(d), false), None);
        assert_eq!(
            serializable(&Value::Datetime(d.midnight()), true),
            Some(json!("2026-12-07 00:00:00"))
        );
    }

    #[test]
    fn empty_lists_move_to_end() {
        let mut m = DocMeta::new("X");
        m.attrs.insert("name".into(), Value::from("X"));
        m.attrs.insert("description".into(), Value::Null);
        m.attrs.insert("istable".into(), Value::Int(0));
        m.links.push(row(
            "DocType Link",
            &[("name", Value::from("l1")), ("hidden", Value::Int(0))],
        ));
        m.is_large_table = Some(false);
        let out = m.to_json(true);
        let keys: Vec<&str> = out.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "doctype",
                "name",
                "istable",
                "links",
                "is_large_table",
                "fields",
                "permissions",
                "actions",
                "states"
            ]
        );
        assert_eq!(
            out["links"],
            json!([{"doctype": "DocType Link", "name": "l1", "hidden": 0}])
        );
        let full = m.to_json(false);
        assert_eq!(full["description"], Json::Null);
    }

    #[test]
    fn special_without_is_large_table() {
        let m = DocMeta::new("DocType");
        assert!(m.is_special());
        assert!(!m.to_json(true).contains_key("is_large_table"));
    }

    #[test]
    fn valid_columns_child() {
        let mut m = DocMeta::new("C");
        m.attrs.insert("istable".into(), Value::Int(1));
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from("a")),
                ("fieldtype", Value::from("Data")),
            ],
        ));
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from("sb")),
                ("fieldtype", Value::from("Section Break")),
            ],
        ));
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", Value::from("v")),
                ("fieldtype", Value::from("Data")),
                ("is_virtual", Value::Int(1)),
            ],
        ));
        assert_eq!(
            m.valid_columns(),
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "a",
                "parent",
                "parentfield",
                "parenttype"
            ]
        );
        assert!(m.valid_fields().contains(&"v".to_owned()));
    }

    fn df(kv: &[(&str, Value)]) -> MetaRow {
        row("DocField", kv)
    }

    fn s(v: &str) -> Value {
        Value::from(v)
    }

    #[test]
    fn special_valid_columns_from_table_columns() {
        let mut m = DocMeta::new("Module Def");
        m.fields.push(df(&[
            ("fieldname", s("module_name")),
            ("fieldtype", s("Data")),
        ]));
        let cols = ["name", "creation", "module_name", "_user_tags", "_comments"];
        m.table_columns = Some(Arc::new(cols.iter().map(|c| (*c).to_owned()).collect()));
        assert_eq!(
            m.valid_columns(),
            ["name", "creation", "module_name", "_user_tags"]
        );
        // `valid_fields` still uses the field formula.
        assert_eq!(m.valid_fields().len(), 8);
        // Not special: the table columns are ignored.
        m.name = "KT Simple".into();
        assert_eq!(m.valid_columns().len(), 8);
    }

    #[test]
    fn helper_filter_field() {
        let mut m = DocMeta::new("X");
        m.attrs.insert("search_fields".into(), s("title, status"));
        m.attrs.insert("title_field".into(), s("title"));
        m.attrs
            .insert("show_title_field_in_link".into(), Value::Int(1));
        m.fields = vec![
            df(&[
                ("fieldname", s("title")),
                ("fieldtype", s("Data")),
                ("in_list_view", Value::Int(1)),
                ("in_global_search", Value::Int(1)),
            ]),
            df(&[
                ("fieldname", s("status")),
                ("fieldtype", s("Select")),
                ("options", s("A\nB")),
                ("permlevel", Value::Int(1)),
            ]),
            df(&[
                ("fieldname", s("sel")),
                ("fieldtype", s("Select")),
                ("options", s("[Select]")),
            ]),
            df(&[("fieldname", s("user")), ("fieldtype", s("Link"))]),
            df(&[
                ("fieldname", s("any")),
                ("fieldtype", s("Link")),
                ("options", s("[Select]")),
            ]),
            df(&[
                ("fieldname", s("user_name")),
                ("fieldtype", s("Data")),
                ("fetch_from", s("user.full_name")),
                ("set_only_once", Value::Int(1)),
            ]),
            df(&[
                ("fieldname", s("sb")),
                ("fieldtype", s("Section Break")),
                ("in_global_search", Value::Int(1)),
                ("fetch_from", s("user.x")),
                ("permlevel", Value::Int(2)),
            ]),
            df(&[
                ("fieldname", s("naming_series")),
                ("fieldtype", s("Select")),
                ("options", s("A-.##\nB-.##")),
            ]),
            df(&[
                ("fieldname", s("v")),
                ("fieldtype", s("Data")),
                ("is_virtual", Value::Int(1)),
            ]),
            df(&[("fieldname", s("odd")), ("fieldtype", s("Fancy Type"))]),
        ];
        let names = |rows: Vec<&MetaRow>| -> Vec<String> {
            rows.iter()
                .filter_map(|r| r.fieldname().map(str::to_owned))
                .collect()
        };
        assert_eq!(names(m.link_fields()), ["user"]);
        assert_eq!(names(m.select_fields()), ["status", "naming_series"]);
        assert_eq!(m.search_fields(), ["title", "status", "name"]);
        // title permlevel 0: added if missing (it is there already).
        assert_eq!(m.select_fieldnames(true), ["title", "status", "name"]);
        assert_eq!(m.title_field(), "title");
        assert_eq!(m.list_fields(), ["name", "title"]);
        let gs: Vec<_> = m
            .global_search_fields()
            .iter()
            .filter_map(FieldRef::fieldname)
            .collect();
        assert_eq!(gs, ["title"]);
        assert_eq!(names(m.high_permlevel_fields()), ["status", "sb"]);
        // Unknown fieldtypes count as "with a value"; virtual ones are removed unless requested.
        assert!(names(m.fieldnames_with_value(false)).contains(&"odd".to_owned()));
        assert!(!names(m.fieldnames_with_value(false)).contains(&"v".to_owned()));
        assert!(names(m.fieldnames_with_value(true)).contains(&"v".to_owned()));
        let once: Vec<_> = m
            .set_only_once_fields()
            .iter()
            .filter_map(FieldRef::fieldname)
            .collect();
        assert_eq!(once, ["user_name", "creation", "owner"]);
        assert_eq!(names(m.fields_to_fetch(None)), ["user_name"]);
        assert_eq!(names(m.fields_to_fetch(Some("user"))), ["user_name"]);
        assert_eq!(m.label("title"), None);
        assert_eq!(m.label("modified_by").as_deref(), Some("Last Updated By"));
        assert_eq!(m.label("zzz").as_deref(), Some("No Label"));
        assert_eq!(m.naming_series_options(), ["A-.##", "B-.##"]);
        assert!(!m.is_nested_set());
    }

    #[test]
    fn select_fieldnames_drops_permlevel_title() {
        let mut m = DocMeta::new("X");
        m.attrs.insert("search_fields".into(), s("title"));
        m.attrs.insert("title_field".into(), s("title"));
        m.attrs
            .insert("show_title_field_in_link".into(), Value::Int(1));
        m.fields = vec![df(&[
            ("fieldname", s("title")),
            ("fieldtype", s("Data")),
            ("permlevel", Value::Int(1)),
        ])];
        assert_eq!(m.select_fieldnames(true), ["name"]);
        // Without search_fields: only `name`; a title_field without a field -> not added.
        let mut m = DocMeta::new("Y");
        m.attrs.insert("title_field".into(), s("subject"));
        m.attrs
            .insert("show_title_field_in_link".into(), Value::Int(1));
        assert_eq!(m.select_fieldnames(true), ["name"]);
        assert_eq!(m.title_field(), "subject");
        assert_eq!(m.list_fields(), ["name", "subject"]);
    }

    #[test]
    fn permlevel_access_and_mask() {
        let perm = |role: &str, level: Value, read: i64, mask: i64| {
            row(
                "DocPerm",
                &[
                    ("role", s(role)),
                    ("permlevel", level),
                    ("read", Value::Int(read)),
                    ("mask", Value::Int(mask)),
                ],
            )
        };
        let mut parent = DocMeta::new("P");
        parent.permissions = vec![
            perm("KT User", Value::Int(0), 1, 0),
            perm("KT User", Value::Int(1), 1, 0),
            perm("KT User", Value::Int(0), 1, 1),
            perm("Other", Value::Int(2), 1, 1),
            perm("KT User", Value::Null, 1, 0),
        ];
        let roles = vec!["KT User".to_owned(), "All".to_owned()];
        assert_eq!(
            parent.permlevel_access("read", &roles, None),
            [Some(0), Some(1), None]
        );
        assert_eq!(parent.permlevel_access("mask", &roles, None), [Some(0)]);
        assert!(parent.permlevel_access("write", &roles, None).is_empty());

        // Child: without a parent it uses its own permissions (empty), with a parent those of the parent.
        let mut child = DocMeta::new("C");
        child.attrs.insert("istable".into(), Value::Int(1));
        assert!(child.permlevel_access("read", &roles, None).is_empty());
        assert_eq!(
            child.permlevel_access("read", &roles, Some(&parent)),
            [Some(0), Some(1), None]
        );
        // `get_permissions(parenttype)` ignores the parent for a non-child.
        assert_eq!(parent.permissions_for(Some(&child)).len(), 5);

        parent.fields = vec![
            df(&[
                ("fieldname", s("a")),
                ("permlevel", Value::Int(0)),
                ("mask", Value::Int(1)),
            ]),
            df(&[
                ("fieldname", s("b")),
                ("permlevel", Value::Int(1)),
                ("mask", Value::Int(1)),
            ]),
            df(&[
                ("fieldname", s("c")),
                ("permlevel", Value::Int(1)),
                ("mask", Value::Int(0)),
            ]),
            df(&[
                ("fieldname", s("d")),
                ("permlevel", Value::Null),
                ("mask", Value::Int(1)),
            ]),
        ];
        let access = parent.permlevel_access("mask", &roles, None);
        let masked: Vec<_> = parent
            .masked_fields(&access)
            .iter()
            .filter_map(|r| r.fieldname())
            .collect();
        // `None not in {0}`: a field with a NULL permlevel is masked too.
        assert_eq!(masked, ["b", "d"]);
    }

    /// V7: `get_table_fields()` of the `DocType` meta = `DOCTYPE_TABLE_FIELDS` (also without DocField rows), in line
    /// with `table_doctypes`.
    #[test]
    fn table_fields_doctype() {
        let m = DocMeta::new("DocType");
        for computed in [true, false] {
            let rows: Vec<(String, String)> = m
                .table_fields(computed)
                .into_iter()
                .map(|r| {
                    assert_eq!(r.get("fieldtype"), None);
                    (
                        r.fieldname().unwrap_or_default().to_owned(),
                        r.options().unwrap_or_default().to_owned(),
                    )
                })
                .collect();
            let doctypes: Vec<(String, String)> = m.table_doctypes(computed).into_iter().collect();
            assert_eq!(rows, doctypes);
            assert_eq!(rows.len(), 5);
            assert_eq!(rows[0], ("fields".to_owned(), "DocField".to_owned()));
        }
        assert!(DocMeta::new("X").table_fields(true).is_empty());
    }

    #[test]
    fn fetch_from_link() {
        let d = df(&[
            ("fieldtype", s("Data")),
            ("fetch_from", s("customer.customer_name")),
        ]);
        assert_eq!(fetch_from_link_fieldname(&d), Some("customer"));
        let d = df(&[("fieldtype", s("Data")), ("fetch_from", s("customer"))]);
        assert_eq!(fetch_from_link_fieldname(&d), None);
        let d = df(&[("fieldtype", s("HTML")), ("fetch_from", s("a.b"))]);
        assert_eq!(fetch_from_link_fieldname(&d), None);
    }
}
