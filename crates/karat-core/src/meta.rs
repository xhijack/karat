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
//!
//! Helper murni `Meta.get_*` (docs/m2/meta.md 2.3) ada sebagai method [`DocMeta`] tanpa DB: yang butuh user
//! (roles) menerima data dari pemanggil (`karat-perm`), yang butuh meta parent menerima `Option<&DocMeta>`.

use crate::model::default_field_label;
use crate::value::Value;
use indexmap::IndexMap;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

// Konstanta `frappe.model` dipindah ke [`crate::model`] (M2, FR-META-2); diekspor ulang di sini supaya impor M1
// `karat_core::meta::X` tetap jalan. Kode baru mengimpor dari `karat_core::model`.
pub use crate::model::{
    CHILD_TABLE_FIELDS, DATA_FIELDTYPES, DOCTYPE_TABLE_FIELDS, DOCTYPES_FOR_DOCTYPE,
    META_DEFAULT_FIELDS, NO_VALUE_FIELDS, SPECIAL_DOCTYPES, TABLE_FIELDS, is_data_fieldtype,
    is_no_value_fieldtype, is_table_fieldtype,
};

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
    /// `get_table_columns(self.name)` (urutan ordinal) untuk special doctype yang tabelnya ada; diisi loader,
    /// dipakai [`DocMeta::valid_columns`]. `None` untuk DocType lain (dan special doctype tanpa tabel, hanya
    /// saat install). Tidak diserialisasi.
    pub table_columns: Option<Arc<Vec<String>>>,
}

/// Field hasil helper meta yang bisa berupa baris DocField atau `frappe._dict` sintetis upstream
/// (`Meta.standard_set_once_fields`, field `name` di `get_global_search_fields`).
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

/// `df.permlevel` / `perm.permlevel` sebagai nilai Python untuk keanggotaan himpunan: kolom `permlevel` bertipe
/// int di DB, NULL dipertahankan sebagai `None` (docs/m2/meta.md jebakan 8: jangan dinormalkan ke 0). Nilai
/// non-int lain diperlakukan seperti NULL.
pub fn permlevel_of(row: &MetaRow) -> Option<i64> {
    match row.get("permlevel") {
        Some(Value::Int(i)) => Some(*i),
        Some(Value::Float(f)) if f.is_finite() && f.fract() == 0.0 => Some(*f as i64),
        Some(Value::Json(Json::Bool(b))) => Some(i64::from(*b)),
        Some(Value::Json(Json::Number(n))) => n.as_i64(),
        _ => None,
    }
}

/// `model/meta.py:_get_fetch_from_link_fieldname(df)`: bagian sebelum titik pertama `fetch_from`, bila field
/// bernilai dan `fetch_from` memuat titik.
pub fn fetch_from_link_fieldname(df: &MetaRow) -> Option<&str> {
    if is_no_value_fieldtype(df.fieldtype()) {
        return None;
    }
    let fetch_from = df.get_str("fetch_from").filter(|s| !s.is_empty())?;
    fetch_from.split_once('.').map(|(link, _)| link)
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
            table_columns: None,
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

    /// `model/meta.py:Meta._valid_columns` (`get_valid_columns`). Special doctype yang tabelnya ada
    /// ([`DocMeta::table_columns`] diisi loader): kolom tabel dalam urutan ordinal tanpa `_comments` (DocType 89
    /// kolom termasuk `_last_update`, `colour`, `_user_tags`; temuan review M1 QRY-1). Selain itu
    /// `default_fields` + fieldname bertipe data yang tidak virtual (+ `parent*` untuk child).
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

    /// `self.get("fields", {"fieldtype": ft})`.
    fn fields_of_type<'a>(&'a self, fieldtype: &'a str) -> impl Iterator<Item = &'a MetaRow> + 'a {
        self.fields
            .iter()
            .filter(move |f| f.fieldtype() == fieldtype)
    }

    /// `Meta.get_link_fields`: `fieldtype == "Link"` dan `options != "[Select]"` (options None lolos).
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

    /// `Meta.get_select_fields`: `Select` dengan `options not in ("[Select]", "Loading...")` (None lolos).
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

    /// `Meta.get_custom_fields`: baris dari Custom Field.
    pub fn custom_fields(&self) -> Vec<&MetaRow> {
        self.fields.iter().filter(|f| f.is_custom_field()).collect()
    }

    /// `Meta.get_search_fields`: `(search_fields or "name").split(",")` lalu `strip()`, `name` ditambahkan bila
    /// belum ada. Duplikat dan nama tak dikenal tidak dibuang.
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

    /// `Meta.get_select_fieldnames(with_virtual_fields)`: search fields, ditambah `title_field` bila
    /// `show_title_field_in_link`; title field ber-permlevel (atau virtual saat `with_virtual = false`) justru
    /// dibuang dari daftar.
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

    /// `Meta.get_title_field`: `title_field` truthy, lalu `"title"` bila field itu ada, lalu `"name"`.
    pub fn title_field(&self) -> String {
        if let Some(t) = self.get_str("title_field").filter(|s| !s.is_empty()) {
            return t.to_owned();
        }
        if self.has_field("title") {
            return "title".to_owned();
        }
        "name".to_owned()
    }

    /// `Meta.get_list_fields`: `name` + field `in_list_view` bertipe data, + atribut `title_field` (bukan
    /// `get_title_field`) di akhir bila belum ada.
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

    /// `Meta.get_global_search_fields`: `in_global_search == 1` dan bukan no-value, + field sintetis
    /// `{fieldname: name, fieldtype: Data, label: Name}` bila `show_name_in_global_search`.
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

    /// `Meta.get_high_permlevel_fields`: `(df.permlevel or 0) > 0`, termasuk break dan Table.
    pub fn high_permlevel_fields(&self) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|d| d.get_int("permlevel") > 0)
            .collect()
    }

    /// `Meta.get_fieldnames_with_value(with_field_meta=True, with_virtual_fields)`: field yang bukan
    /// `NO_VALUE_FIELDS` (fieldtype tak dikenal ikut); field virtual dibuang kecuali `with_virtual`.
    pub fn fieldnames_with_value(&self, with_virtual: bool) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|d| {
                !is_no_value_fieldtype(d.fieldtype()) && (with_virtual || !d.truthy("is_virtual"))
            })
            .collect()
    }

    /// `Meta.get_set_only_once_fields`: `set_only_once == 1`, lalu `creation` (Datetime) dan `owner` (Data) dari
    /// `standard_set_once_fields` bila fieldname itu belum ada.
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

    /// `Meta.get_fields_to_fetch(link_fieldname)`: field ber-`fetch_from` `"<link>.<x>"` untuk satu field link,
    /// atau (None) untuk semua field Link meta ini ([`DocMeta::link_fields`]).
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

    /// `Meta.get_label(fieldname)`: label field apa adanya (`None` bila label field NULL), lalu
    /// `DEFAULT_FIELD_LABELS`, lalu `"No Label"`.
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

    /// `Meta.get_naming_series_options`: `options` field `naming_series` dipecah `\n` (`""` -> `[""]`), atau `[]`.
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

    /// `Meta.is_nested_set`: punya field `lft` dan `rgt`.
    pub fn is_nested_set(&self) -> bool {
        self.has_field("lft") && self.has_field("rgt")
    }

    /// `Meta.get_permissions(parenttype)`: child table dengan parenttype memakai permission meta parent
    /// (pemanggil memberi `parent` = `get_meta(parenttype)`), selain itu permission sendiri.
    pub fn permissions_for<'a>(&'a self, parent: Option<&'a DocMeta>) -> &'a [MetaRow] {
        match parent {
            Some(p) if self.istable() => &p.permissions,
            _ => &self.permissions,
        }
    }

    /// `Meta.get_permlevel_access(permission_type, parenttype, user)` tanpa DB: permlevel unik (urutan
    /// kemunculan) dari baris [`DocMeta::permissions_for`] yang `role`-nya ada di `roles` (`frappe.get_roles(user)`,
    /// diberi pemanggil) dan `perm.get(ptype)` truthy. Baris `if_owner` ikut. NULL dipertahankan sebagai `None`.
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

    /// Bagian murni `Meta.get_masked_fields(parenttype)`: field ber-`mask` yang permlevel-nya tidak ada di
    /// `mask_access` (= [`DocMeta::permlevel_access`] `"mask"` untuk session user). Aturan Administrator (`[]`) dan
    /// cache per user ada di pemanggil (`karat-perm`).
    pub fn masked_fields(&self, mask_access: &[Option<i64>]) -> Vec<&MetaRow> {
        self.fields
            .iter()
            .filter(|df| df.truthy("mask") && !mask_access.contains(&permlevel_of(df)))
            .collect()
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

    fn df(kv: &[(&str, Value)]) -> MetaRow {
        row("DocField", kv)
    }

    fn s(v: &str) -> Value {
        Value::from(v)
    }

    #[test]
    fn valid_columns_special_dari_kolom_tabel() {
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
        // `valid_fields` tetap rumus field.
        assert_eq!(m.valid_fields().len(), 8);
        // Bukan special: kolom tabel diabaikan.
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
        // title permlevel 0: ditambahkan bila belum ada (sudah ada).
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
        // Fieldtype tak dikenal ikut "bernilai"; virtual dibuang kecuali diminta.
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
    fn select_fieldnames_title_permlevel_dibuang() {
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
        // Tanpa search_fields: `name` saja; title_field tanpa field -> tidak ditambah.
        let mut m = DocMeta::new("Y");
        m.attrs.insert("title_field".into(), s("subject"));
        m.attrs
            .insert("show_title_field_in_link".into(), Value::Int(1));
        assert_eq!(m.select_fieldnames(true), ["name"]);
        assert_eq!(m.title_field(), "subject");
        assert_eq!(m.list_fields(), ["name", "subject"]);
    }

    #[test]
    fn permlevel_access_dan_mask() {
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

        // Child: tanpa parent memakai permission sendiri (kosong), dengan parent memakai milik parent.
        let mut child = DocMeta::new("C");
        child.attrs.insert("istable".into(), Value::Int(1));
        assert!(child.permlevel_access("read", &roles, None).is_empty());
        assert_eq!(
            child.permlevel_access("read", &roles, Some(&parent)),
            [Some(0), Some(1), None]
        );
        // `get_permissions(parenttype)` untuk non-child mengabaikan parent.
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
        // `None not in {0}`: field ber-permlevel NULL ikut di-mask.
        assert_eq!(masked, ["b", "d"]);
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
