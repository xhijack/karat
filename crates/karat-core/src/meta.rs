//! `DocMeta`: meta efektif satu DocType (`frappe.model.meta.Meta`) dan serialisasinya (`_serialize`).
//!
//! Tipe ini hanya memegang data dan aturan bentuk JSON; pemuatan dari DB, `sort_fields`, property setter, dan
//! cache ada di crate `karat-meta`. Representasinya meniru `__dict__` objek Python karena urutan key JSON
//! (orjson, urutan sisip) mengikuti urutan atribut itu (docs/m1/meta.md §2.1, §2.4):
//!
//! - [`MetaRow`]: satu dokumen child (DocField, DocPerm, Custom DocPerm, DocType Action/Link/State) apa
//!   adanya, kolom DB dalam urutan ordinal tabelnya, ditambah atribut yang di-set belakangan (`is_custom_field`,
//!   `added`) di akhir.
//! - [`DocMeta`]: `doctype`, kolom `tabDocType` (urutan ordinal, `name` pertama), lima list child, atribut
//!   tambahan dari Property Setter level DocType, lalu `is_large_table`.

use crate::value::Value;
use indexmap::IndexMap;
use serde_json::{Map, Value as Json};

/// `frappe.model.table_fields`.
pub const TABLE_FIELDS: [&str; 2] = ["Table", "Table MultiSelect"];

/// `frappe.model.data_fieldtypes`: fieldtype yang punya kolom DB.
pub const DATA_FIELDTYPES: [&str; 34] = [
    "Currency",
    "Int",
    "Long Int",
    "Float",
    "Percent",
    "Check",
    "Small Text",
    "Long Text",
    "Code",
    "Text Editor",
    "Markdown Editor",
    "HTML Editor",
    "Date",
    "Datetime",
    "Time",
    "Text",
    "Data",
    "Link",
    "Dynamic Link",
    "Password",
    "Select",
    "Rating",
    "Read Only",
    "Attach",
    "Attach Image",
    "Signature",
    "Color",
    "Barcode",
    "Geolocation",
    "Duration",
    "Icon",
    "Phone",
    "Autocomplete",
    "JSON",
];

/// `frappe.model.no_value_fields`.
pub const NO_VALUE_FIELDS: [&str; 12] = [
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Table",
    "Table MultiSelect",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];

/// `frappe.model.child_table_fields`.
pub const CHILD_TABLE_FIELDS: [&str; 3] = ["parent", "parentfield", "parenttype"];

/// `Meta.default_fields` = `frappe.model.default_fields` tanpa `doctype`.
pub const META_DEFAULT_FIELDS: [&str; 7] = [
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];

/// `model/document.py:DOCTYPE_TABLE_FIELDS`: child table DocType (fieldname, doctype child), urutan upstream.
pub const DOCTYPE_TABLE_FIELDS: [(&str, &str); 5] = [
    ("fields", "DocField"),
    ("permissions", "DocPerm"),
    ("actions", "DocType Action"),
    ("links", "DocType Link"),
    ("states", "DocType State"),
];

/// `Meta.special_doctypes`: diproses minimal (tanpa property setter, sort, Custom DocPerm, `is_large_table`).
pub const SPECIAL_DOCTYPES: [&str; 7] = [
    "DocField",
    "DocPerm",
    "DocType",
    "Module Def",
    "DocType Action",
    "DocType Link",
    "DocType State",
];

/// `model/document.py:DOCTYPES_FOR_DOCTYPE`: DocType dan kelima child-nya.
pub const DOCTYPES_FOR_DOCTYPE: [&str; 6] = [
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
];

pub fn is_table_fieldtype(fieldtype: &str) -> bool {
    TABLE_FIELDS.contains(&fieldtype)
}

pub fn is_data_fieldtype(fieldtype: &str) -> bool {
    DATA_FIELDTYPES.contains(&fieldtype)
}

pub fn is_no_value_fieldtype(fieldtype: &str) -> bool {
    NO_VALUE_FIELDS.contains(&fieldtype)
}

/// `model/meta.py:_serialize`: nilai atribut dipertahankan bila `None` (hanya saat `no_nulls=False`) atau
/// `isinstance(value, str | int | float | datetime)`. `bool` termasuk `int`. `date` dan `timedelta` bukan
/// subkelas `datetime`, jadi dilewati; begitu juga dict dan list non-dokumen.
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

/// Satu dokumen child meta (`Document` hasil `_init_child`): `doctype` lalu atribut dalam urutan `__dict__`.
#[derive(Debug, Clone, PartialEq)]
pub struct MetaRow {
    /// `"DocField"`, `"DocPerm"`, `"Custom DocPerm"`, `"DocType Link"`, ...
    pub doctype: String,
    /// Atribut setelah `doctype` (kolom DB mulai `name`, lalu atribut yang di-set belakangan).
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

    /// Nilai teks (None bila tidak ada, null, atau bukan teks).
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

    /// `Document.set(key, value)` untuk atribut skalar: key lama diganti di tempat, key baru di akhir.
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

/// `cint` untuk [`Value`].
pub fn value_cint(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(i)) => *i,
        Some(Value::Float(f)) if f.is_finite() => f.trunc() as i64,
        Some(Value::Str(s)) => crate::pystr::cint_str(s),
        Some(Value::Json(j)) => crate::pystr::cint(j),
        _ => 0,
    }
}

/// `bool(x)` untuk [`Value`].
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

/// Meta efektif satu DocType (`frappe.get_meta(doctype)`).
#[derive(Debug, Clone, PartialEq)]
pub struct DocMeta {
    /// `meta.name` (nilai dari DB, bisa beda huruf dari nama yang diminta).
    pub name: String,
    /// Kolom `tabDocType` dalam urutan ordinal (`name` pertama), setelah Property Setter level DocType.
    pub attrs: IndexMap<String, Value>,
    pub fields: Vec<MetaRow>,
    pub permissions: Vec<MetaRow>,
    pub actions: Vec<MetaRow>,
    pub links: Vec<MetaRow>,
    pub states: Vec<MetaRow>,
    /// Atribut baru dari Property Setter level DocType (mis. `field_order`, `links_order`), urutan penerapan.
    pub extra_attrs: IndexMap<String, Value>,
    /// `None` untuk special doctypes (key tidak ada di JSON).
    pub is_large_table: Option<bool>,
}

impl DocMeta {
    /// Meta kosong bernama `name` (dipakai loader dan uji).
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
        }
    }

    /// `meta.get(key)`: kolom DocType atau atribut tambahan.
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

    /// `Meta.set(key, value)` untuk atribut skalar: kolom yang ada diganti di tempat, atribut baru di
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

    /// `meta.custom`: DocType buatan user (tanpa file source).
    pub fn custom(&self) -> bool {
        self.truthy("custom")
    }

    pub fn module(&self) -> Option<&str> {
        self.get_str("module")
    }

    pub fn is_special(&self) -> bool {
        SPECIAL_DOCTYPES.contains(&self.name.as_str())
    }

    /// List child menurut fieldname DocType (`fields`, `permissions`, `actions`, `links`, `states`).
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

    /// `meta.get_field(fieldname)` (`_fields[fieldname]`: entri terakhir menang bila nama ganda).
    pub fn get_field(&self, fieldname: &str) -> Option<&MetaRow> {
        self.fields
            .iter()
            .rev()
            .find(|f| f.fieldname() == Some(fieldname))
    }

    pub fn has_field(&self, fieldname: &str) -> bool {
        self.get_field(fieldname).is_some()
    }

    /// `meta.get_table_fields(include_computed)`: field bertipe Table/Table MultiSelect.
    pub fn table_fields(&self, include_computed: bool) -> Vec<&MetaRow> {
        if self.name == "DocType" {
            // `_table_fields` DocType = DOCTYPE_TABLE_FIELDS (bukan DocField), tidak punya baris MetaRow.
            return Vec::new();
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

    /// `meta._valid_columns` untuk DocType bukan special: `default_fields` + fieldname bertipe data yang tidak
    /// virtual (+ `parent*` untuk child). Special doctypes memakai kolom tabel (dihitung loader).
    pub fn valid_columns(&self) -> Vec<String> {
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

    /// `meta._valid_fields` (`get_valid_fields`): seperti [`DocMeta::valid_columns`] tanpa menyaring field
    /// virtual. Urutan ini menentukan urutan key `Document.as_dict`.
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

    /// Bagian pertama `_serialize(meta, no_nulls)`: atribut dalam urutan `__dict__` sampai `is_large_table`.
    /// List child yang kosong dilewati di sini; [`DocMeta::finish_serialize`] mengisinya `[]` di akhir.
    /// `FormMeta` menyisipkan atribut asetnya di antara kedua langkah ini.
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

    /// Langkah akhir `_serialize`: `fields`/`permissions`/`actions`/`links`/`states` yang belum ada diisi `[]`.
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
    fn serializable_seperti_python() {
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
    fn list_kosong_pindah_ke_belakang() {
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
    fn special_tanpa_is_large_table() {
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
}
