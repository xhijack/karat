//! Lifecycle dokumen, naming, validasi, child table, Version (FR-DOC-1/3/6/7/9/10, slice M1).
//!
//! Dokumen dinamis memakai [`karat_core::Document`]: `fields` meniru `Document.__dict__` (valid column, nilai dari
//! klien apa adanya, plus key privat `__islocal`, `__unsaved`, `localname`, ...), `children` per fieldname Table.
//! Modul:
//!
//! - [`serialize`]: `get_valid_dict` dan `as_dict` (`no_nulls` untuk `getdoc`, null dipertahankan untuk `savedocs`).
//! - [`load`]: `frappe.get_doc(doctype, name)` dari DB (tabel biasa, Single, child table).
//! - [`lifecycle`]: `Document.insert` dan `Document.save` (`_save`) untuk action `Save` (M3: submit, cancel, discard);
//!   [`save`] mengekspor ulang keduanya untuk pemanggil M1/M2.
//! - [`links`] (`_validate_links`), [`perm_write`] (permlevel tulis), [`naming`], [`validate`], [`version`],
//!   [`format`], [`num`], [`defaults`], [`db`]: langkah-langkahnya.
//! - [`flags`]: `Document._action` dan `Document.flags` ([`Action`], [`DocFlags`]).
//!
//! Bypass permission M1: hanya Administrator (S-DOC-02, lihat [`perm_write`]). Controller Python tidak dijalankan;
//! DocType yang controller-nya kosong saja yang diterima ([`controller`], ADR 0004).
//!
//! Kontrak M3 (`docs/m3/interfaces.md`): titik yang diisi tahap lain ditandai komentar `// M3 <tahap>: <fungsi>`.

pub mod activity_log;
pub mod controller;
pub mod copy;
pub mod db;
pub mod defaults;
pub mod flags;
pub mod format;
pub mod guard;
pub mod lifecycle;
pub mod links;
pub mod load;
pub mod naming;
pub mod num;
pub mod perm_write;
pub mod pyval;
pub mod save;
pub mod serialize;
pub mod shadow;
pub mod validate;
pub mod version;

use indexmap::IndexMap;
use karat_core::meta::is_table_fieldtype;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::Arc;

pub use flags::{Action, DocFlags};
pub use load::{Loaded, get_doc};
pub use serialize::{AsDict, ValidDict, as_dict, get_valid_dict};

/// Meta DocType induk dan child table-nya (satu tingkat, seperti Frappe).
#[derive(Debug, Clone)]
pub struct Metas {
    pub parent: Arc<DocMeta>,
    by_name: HashMap<String, Arc<DocMeta>>,
}

impl Metas {
    /// `frappe.get_meta(doctype)` + meta setiap DocType child (`df.options` field Table).
    pub async fn load(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Self> {
        let parent = karat_meta::get_meta(ctx, doctype).await?;
        let mut by_name = HashMap::new();
        by_name.insert(parent.name.clone(), parent.clone());
        for df in parent.table_fields(true) {
            if let Some(child) = df.options().filter(|o| !o.is_empty())
                && !by_name.contains_key(child)
            {
                let m = karat_meta::get_meta(ctx, child).await?;
                by_name.insert(child.to_owned(), m);
            }
        }
        Ok(Self { parent, by_name })
    }

    /// Satu meta tanpa child (uji dan DocType sederhana).
    pub fn single(meta: DocMeta) -> Self {
        let parent = Arc::new(meta);
        let mut by_name = HashMap::new();
        by_name.insert(parent.name.clone(), parent.clone());
        Self { parent, by_name }
    }

    /// Meta untuk `doctype` (induk atau salah satu child).
    pub fn meta_of(&self, doctype: &str) -> FrappeResult<&Arc<DocMeta>> {
        self.by_name.get(doctype).ok_or_else(|| {
            FrappeError::internal(format!(
                "meta {doctype} tidak dimuat bersama {}",
                self.parent.name
            ))
        })
    }
}

/// `RESERVED_KEYWORDS` + cached property `Document` yang tidak masuk `__dict__` lewat `update(d)`.
const RESERVED_KEYWORDS: [&str; 11] = [
    "doctype",
    "flags",
    "_parent_doc",
    "_doc_before_save",
    "_action",
    "dont_update_if_missing",
    "meta",
    "permitted_fieldnames",
    "_weakref",
    "_table_fieldnames",
    "_non_computed_table_fieldnames",
];

/// Dokumen yang sedang disimpan beserta atribut non-`__dict__` upstream (`_action`, `_doc_before_save`,
/// `_original_modified`, `flags`).
#[derive(Debug, Clone)]
pub struct DocState {
    pub doc: Document,
    pub metas: Metas,
    /// `self._action`.
    pub action: Option<Action>,
    /// `self._doc_before_save` (update: dimuat `FOR UPDATE`).
    pub doc_before_save: Option<Document>,
    /// `self._original_modified`.
    pub original_modified: Value,
    /// `self.flags`.
    pub flags: DocFlags,
    /// Dokumen dibangun dari dict klien (`savedocs`): key klien bisa menutupi method `Document` ([`shadow`]).
    pub from_client: bool,
    /// Jalur `save()` yang dipakai [`shadow::reach`] (diisi `savedocs` sebelum `save`).
    pub shadow_path: Option<shadow::Path>,
}

impl DocState {
    pub fn meta(&self) -> &DocMeta {
        &self.metas.parent
    }

    /// `doc.is_new()` = `bool(self.get("__islocal"))`.
    pub fn is_new(&self) -> bool {
        self.doc.get("__islocal").is_some_and(pyval::truthy)
    }

    /// Dokumen yang sudah ada di memori (mis. hasil [`get_doc`]) dengan state lifecycle awal: tanpa `_action`,
    /// `flags` default, bukan dari klien.
    pub fn from_loaded(doc: Document, metas: Metas) -> Self {
        Self {
            doc,
            metas,
            action: None,
            doc_before_save: None,
            original_modified: Value::Null,
            flags: DocFlags::default(),
            from_client: false,
            shadow_path: None,
        }
    }

    /// `frappe.get_doc(dict)` (`get_doc_from_dict`): `Document(**data)` = `init_from_dict`, `init_child_tables`,
    /// `init_valid_columns`. Child table berisi baris belum didukung (STUB S-DOC-07).
    pub async fn from_dict(ctx: &mut Ctx, data: Map<String, Json>) -> FrappeResult<Self> {
        let doctype = match data.get("doctype") {
            None => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "\"doctype\" is a required key",
                ));
            }
            Some(Json::String(s)) if !s.is_empty() => s.clone(),
            Some(_) => {
                // STUB S-DOC-07: `doctype` bukan string (upstream gagal di `get_controller`).
                return Err(FrappeError::not_implemented("doctype bukan string"));
            }
        };
        let values = data
            .iter()
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        let mut st = Self::from_values(ctx, &doctype, values).await?;
        st.from_client = true;
        // `Document.__init__` memanggil init_child_tables, init_valid_columns, get, ... (DOC-9).
        shadow::reach(&st, "get_all_children")?;
        Ok(st)
    }

    /// `Document(**values)` dengan nilai yang sudah berupa objek Python ([`Value`]).
    pub async fn from_values(
        ctx: &mut Ctx,
        doctype: &str,
        values: IndexMap<String, Value>,
    ) -> FrappeResult<Self> {
        let metas = Metas::load(ctx, doctype).await?;
        let meta = metas.parent.clone();
        // `get_doc` memanggil `get_controller(doctype)` sebelum `Document(**d)` (DOC-2).
        controller::check_requested_name(ctx, doctype, &meta).await?;
        let mut doc = Document::new(meta.name.clone());
        // `Document.__init__`: `self.name = None` sebelum `update(d)`.
        doc.set("name", Value::Null);
        for (key, value) in values {
            if RESERVED_KEYWORDS.contains(&key.as_str()) {
                continue;
            }
            let is_table = meta
                .get_field(&key)
                .is_some_and(|df| is_table_fieldtype(df.fieldtype()));
            if is_table {
                match &value {
                    Value::Null => {}
                    Value::Json(Json::Array(rows)) if rows.is_empty() => {}
                    _ => {
                        // STUB S-DOC-07: simpan dokumen dengan baris child table.
                        return Err(FrappeError::not_implemented(format!(
                            "simpan child table {}.{key}",
                            meta.name
                        )));
                    }
                }
                doc.children.insert(key, Vec::new());
                continue;
            }
            doc.set(key, value);
        }
        for df in meta.table_fields(false) {
            if let Some(f) = df.fieldname() {
                doc.children.entry(f.to_owned()).or_default();
            }
        }
        load::init_valid_columns(&mut doc, &meta);
        Ok(Self::from_loaded(doc, metas))
    }

    /// `frappe.new_doc(doctype)` = `frappe.get_doc(get_new_doc(doctype))`.
    pub async fn new_doc(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Self> {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        let template = defaults::new_doc_template(ctx, &meta).await?;
        Self::from_values(ctx, doctype, template).await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn df(fieldname: &str, fieldtype: &str, extra: &[(&str, Value)]) -> karat_core::MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        v.insert(
            "label".into(),
            Value::from(match fieldname {
                "title" => "Title",
                "qty" => "Qty",
                "rate" => "Rate",
                "amount" => "Amount",
                "status" => "Status",
                "posting_date" => "Posting Date",
                "user" => "User",
                "notes" => "Notes",
                "secret_note" => "Secret Note",
                _ => "Column Break 1",
            }),
        );
        v.insert("parent".into(), Value::from("KT Simple"));
        for (k, val) in extra {
            v.insert((*k).into(), val.clone());
        }
        karat_core::MetaRow::new("DocField", v)
    }

    /// Meta KT Simple sesuai `tabDocField` snapshot (document.md §2.1).
    pub(crate) fn kt_simple_meta() -> DocMeta {
        let mut m = DocMeta::new("KT Simple");
        m.attrs.insert("name".into(), Value::from("KT Simple"));
        m.attrs.insert("autoname".into(), Value::from("hash"));
        m.attrs.insert("title_field".into(), Value::from("title"));
        m.attrs.insert("track_changes".into(), Value::Int(1));
        m.attrs.insert("istable".into(), Value::Int(0));
        m.attrs.insert("issingle".into(), Value::Int(0));
        m.fields = vec![
            df("title", "Data", &[("reqd", Value::Int(1))]),
            df("qty", "Int", &[]),
            df("rate", "Currency", &[]),
            df("amount", "Currency", &[("read_only", Value::Int(1))]),
            df(
                "status",
                "Select",
                &[
                    ("options", Value::from("Open\nClosed")),
                    ("default", Value::from("Open")),
                ],
            ),
            df("posting_date", "Date", &[]),
            df("user", "Link", &[("options", Value::from("User"))]),
            df("column_break_1", "Column Break", &[]),
            df("notes", "Text Editor", &[]),
            df("secret_note", "Data", &[("permlevel", Value::Int(1))]),
        ];
        m
    }
}
