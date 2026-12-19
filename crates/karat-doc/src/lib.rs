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
pub mod backlinks;
pub mod child;
pub mod collab;
pub mod comment;
pub mod contact;
pub mod controller;
pub mod copy;
pub mod custom;
pub mod custom_docperm;
pub mod db;
pub mod defaults;
pub mod delete;
pub mod desk_widgets;
pub mod dispatch;
pub mod doc_events;
pub mod docshare;
pub mod docstatus;
pub mod doctype_validate;
pub mod error_log;
pub mod file;
pub mod flags;
pub mod format;
pub mod global_search;
pub mod guard;
pub mod has_role;
pub mod lifecycle;
pub mod like;
pub mod links;
pub mod load;
pub mod module_onboarding;
pub mod naming;
pub mod notification_log;
pub mod notification_settings;
pub mod num;
pub mod ops;
pub mod password;
pub mod perm_admin;
pub mod perm_log;
pub mod perm_write;
pub mod pyval;
pub mod report;
pub mod role;
pub mod save;
pub mod scheduled_job_log;
pub mod scheduled_job_type;
pub mod serialize;
pub mod shadow;
pub mod share;
pub mod single;
pub mod submission_queue;
pub mod system_settings;
pub mod tags;
pub mod todo;
pub mod user;
pub mod user_group;
pub mod user_permission;
pub mod validate;
pub mod validators;
pub mod version;
pub mod virtuals;
pub mod website_settings;

use indexmap::IndexMap;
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

    /// Ganti (atau tambah) meta satu DocType, termasuk induk bila namanya sama. Untuk uji dengan meta sintetis
    /// (`tests/child_db.rs`: child ber-Password, K3); jalur request selalu memakai [`Metas::load`].
    pub fn set_meta(&mut self, meta: Arc<DocMeta>) {
        if meta.name == self.parent.name {
            self.parent = meta.clone();
        }
        self.by_name.insert(meta.name.clone(), meta);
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
    /// Ekor respons jalur masuk ([`shadow::Tail`]).
    pub shadow_tail: shadow::Tail,
    /// Method bersyarat yang panggilannya sudah ditiru ([`shadow::call`]).
    pub shadow_calls: Vec<&'static str>,
    /// Kedalaman pemanggil `_validate` untuk batas `RecursionError` parser alamat email (temuan review L1b-31);
    /// diisi jalur masuk (savedocs, `frappe.client.*`, REST).
    pub email_frames: validators::EmailFrames,
}

impl DocState {
    pub fn meta(&self) -> &DocMeta {
        &self.metas.parent
    }

    /// Batas frame parser email untuk `doc.save()` (`submit` = `doc.submit()`/`cancel()`) dari handler
    /// `/api/method`: dokumen baru menambah frame `_save` -> `insert` (temuan review L1b-31).
    pub fn email_frames_for(&self, submit: bool) -> validators::EmailFrames {
        use validators::EmailFrames as F;
        let new = shadow::path_of(self) == shadow::Path::Insert;
        match (submit, new) {
            (false, false) => F::Save,
            (false, true) => F::SaveNew,
            (true, false) => F::Submit,
            (true, true) => F::SubmitNew,
        }
    }

    /// `doc.is_new()` = `bool(self.get("__islocal"))`.
    pub fn is_new(&self) -> bool {
        self.doc.get("__islocal").is_some_and(pyval::truthy)
    }

    /// Dokumen yang sudah ada di memori (mis. hasil [`get_doc`]) dengan state lifecycle awal: tanpa `_action`,
    /// `flags` default, bukan dari klien. Lalu `self.__setup__()` kelas controller (`model/document.py:
    /// Document.init_from_dict` 477, `load_from_db` 545; [`controller::run_init`], M5-D1 c).
    pub fn from_loaded(doc: Document, metas: Metas) -> Self {
        let mut st = Self {
            doc,
            metas,
            action: None,
            doc_before_save: None,
            original_modified: Value::Null,
            flags: DocFlags::default(),
            from_client: false,
            shadow_path: None,
            shadow_tail: shadow::Tail::Savedocs,
            shadow_calls: Vec::new(),
            email_frames: validators::EmailFrames::Save,
        };
        controller::run_init(&mut st);
        st
    }

    /// `frappe.get_doc(dict)` (`get_doc_from_dict`): `Document(**data)` = `init_from_dict`, `init_child_tables`,
    /// `init_valid_columns`. `doctype` yang bukan nama string gagal di `get_controller` ([`non_str_doctype`]).
    pub async fn from_dict(ctx: &mut Ctx, data: Map<String, Json>) -> FrappeResult<Self> {
        let doctype = match data.get("doctype") {
            None => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "\"doctype\" is a required key",
                ));
            }
            Some(Json::String(s)) if !s.is_empty() => s.clone(),
            Some(other) => return Err(non_str_doctype(ctx, other).await),
        };
        let values = data
            .iter()
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        let mut st = Self::from_values(ctx, &doctype, values).await?;
        st.from_client = true;
        shadow::note_table_rows(&mut st, &data);
        // `Document.__init__` memanggil init_child_tables, init_valid_columns, get, ... (DOC-9).
        shadow::reach(&st, "get_all_children")?;
        Ok(st)
    }

    /// `Document(**values)` dengan nilai yang sudah berupa objek Python ([`Value`]): `Document.update(d)`
    /// ([`child::update_values`]; `_init_child` memakai `self.name` dari `d`), `init_child_tables` (field Table
    /// non-computed yang tidak disebut -> `[]`), `init_valid_columns`.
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
        child::update_values(&mut doc, &metas, values)?;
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

/// `get_controller(doctype)` untuk `doctype` dict klien yang bukan nama string (atau string kosong)
/// (`model/document.py:get_controller`, `import_controller`, `load_doctype_module`). Selalu error:
///
/// - list/dict: `doctype not in site_controllers` -> `TypeError` unhashable;
/// - float: `frappe.db.get_value("DocType", <float>, ...)` -> `ValueError: Unsupported filters type: float`;
/// - None dan `""`: tanpa baris DocType -> modul Core;
/// - int/bool: `WHERE name = <angka>` (MariaDB membandingkan numerik, jadi 0/false cocok dengan nama DocType
///   non-numerik terbaru, `ORDER BY creation DESC`), modul DocType itu atau Core;
///
/// lalu `ImportError` `Module import failed for <str(doctype)>, ...\nError: No module named
/// '<app>.<scrub(module)>.doctype.<scrub(cstr(doctype))>'`. DocType kustom yang cocok (upstream lanjut dengan
/// `Document` ber-doctype bukan string) dan pemanggilan di luar pipeline request dijawab D-4. Angka JSON di atas
/// u64 sudah menjadi float saat di-parse (serde_json tanpa `arbitrary_precision`), jadi jatuh ke cabang float.
pub async fn non_str_doctype(ctx: &mut Ctx, doctype: &Json) -> FrappeError {
    match non_str_doctype_inner(ctx, doctype).await {
        Ok(e) | Err(e) => e,
    }
}

async fn non_str_doctype_inner(ctx: &mut Ctx, doctype: &Json) -> FrappeResult<FrappeError> {
    // (str(doctype), cstr(doctype), nilai filter `name`)
    let (shown, text, lookup): (String, String, Option<Value>) = match doctype {
        Json::Array(_) | Json::Object(_) => {
            let t = if doctype.is_array() { "list" } else { "dict" };
            return Ok(FrappeError::new(
                ExcType::TypeError,
                format!("cannot use '{t}' as a dict key (unhashable type: '{t}')"),
            ));
        }
        Json::Number(n) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => (i.to_string(), i.to_string(), Some(Value::Int(i))),
            (None, Some(u)) => (u.to_string(), u.to_string(), None),
            (None, None) => {
                return Ok(FrappeError::new(
                    ExcType::ValueError,
                    "Unsupported filters type: float",
                ));
            }
        },
        Json::Bool(b) => {
            let t = if *b { "True" } else { "False" };
            (t.to_owned(), t.to_owned(), Some(Value::Int(i64::from(*b))))
        }
        Json::Null => ("None".to_owned(), String::new(), None),
        Json::String(s) => (s.clone(), s.clone(), None),
    };
    let mut module = "Core".to_owned();
    if let Some(name) = lookup {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `module`, `custom` FROM `tabDocType` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
            &[name],
        )
        .await?;
        if let Some(row) = rows.first() {
            if row.get("custom").is_some_and(pyval::truthy) {
                // STUB S-DOC-12: DocType kustom yang cocok dengan doctype bukan string (upstream lanjut dengan
                // `Document` ber-doctype int/bool, perilaku Python di luar port).
                return Ok(FrappeError::not_implemented(format!(
                    "doctype {shown} cocok dengan DocType kustom"
                )));
            }
            if let Some(m) = row.get("module").filter(|m| !m.is_null()) {
                module = pyval::cstr(m);
            }
        }
    }
    let Some(package) = karat_meta::modules::doctype_package(ctx, &module, &text).await? else {
        // STUB S-DOC-12: nama paket modul DocType hanya tersedia di dalam pipeline request (`KARAT_APPS`).
        return Ok(FrappeError::not_implemented(format!(
            "modul DocType {shown} di luar pipeline request"
        )));
    };
    Ok(FrappeError::new(
        ExcType::ImportError,
        format!(
            "Module import failed for {shown}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
        ),
    ))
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
