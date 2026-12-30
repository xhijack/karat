//! Document lifecycle, naming, validation, child tables, Version (FR-DOC-1/3/6/7/9/10, slice M1).
//!
//! Dynamic documents use [`karat_core::Document`]: `fields` replicates `Document.__dict__` (valid columns, values
//! from the client as is, plus the private keys `__islocal`, `__unsaved`, `localname`, ...), `children` per Table
//! fieldname. Modules:
//!
//! - [`serialize`]: `get_valid_dict` and `as_dict` (`no_nulls` for `getdoc`, nulls are kept for `savedocs`).
//! - [`load`]: `frappe.get_doc(doctype, name)` from the DB (normal table, Single, child table).
//! - [`lifecycle`]: `Document.insert` and `Document.save` (`_save`) for the action `Save` (M3: submit, cancel,
//!   discard); [`save`] re-exports both for M1/M2 callers.
//! - [`links`] (`_validate_links`), [`perm_write`] (write permlevel), [`naming`], [`validate`], [`version`],
//!   [`format`], [`num`], [`defaults`], [`db`]: the steps.
//! - [`flags`]: `Document._action` and `Document.flags` ([`Action`], [`DocFlags`]).
//!
//! M1 permission bypass: Administrator only (S-DOC-02, see [`perm_write`]). Python controllers are not run;
//! only DocTypes whose controller is empty are accepted ([`controller`], ADR 0004).
//!
//! M3 contract (`docs/m3/interfaces.md`): points filled by another stage are marked with the comment
//! `// M3 <stage>: <function>`.

pub mod activity_log;
pub mod backlinks;
pub mod cache_keys;
pub mod child;
pub mod collab;
pub mod comment;
pub mod communication;
pub mod contact;
pub mod controller;
pub mod copy;
pub mod custom;
pub mod custom_docperm;
pub mod custom_sidebar;
pub mod custom_workspace;
pub mod dashboards;
pub mod db;
pub mod defaults;
pub mod delete;
pub mod desk_widgets;
pub mod dispatch;
pub mod doc_events;
pub mod docshare;
pub mod docstatus;
pub mod doctype;
pub mod doctype_validate;
pub mod error_log;
pub mod event;
pub mod file;
pub mod flags;
pub mod form_tour;
pub mod format;
pub mod global_search;
pub mod global_search_settings;
pub mod guard;
pub mod has_role;
pub mod kanban_board;
pub mod language;
pub mod letter_head;
pub mod lifecycle;
pub mod like;
pub mod links;
pub mod list_filter;
pub mod load;
pub mod masters;
pub mod module_def;
pub mod module_onboarding;
pub mod naming;
pub mod nestedset;
pub mod note;
pub mod notification_log;
pub mod notification_settings;
pub mod num;
pub mod ops;
pub mod password;
pub mod perm_admin;
pub mod perm_log;
pub mod perm_write;
pub mod print_settings;
pub mod print_style;
pub mod pyval;
pub mod redact;
pub mod reminder;
pub mod rename;
pub mod report;
pub mod role;
pub mod rq_job;
pub mod rq_worker;
pub mod save;
pub mod scheduled_job_log;
pub mod scheduled_job_type;
pub mod serialize;
pub mod server_script;
pub mod shadow;
pub mod share;
pub mod sidebar_keys;
pub mod single;
pub mod submission_queue;
pub mod system_health_report;
pub mod system_settings;
pub mod tags;
pub mod todo;
pub mod translate;
pub mod user;
pub mod user_group;
pub mod user_permission;
pub mod validate;
pub mod validators;
pub mod version;
pub mod virtuals;
pub mod website_settings;
pub mod workflow;
pub mod workspace;
pub mod workspace_widgets;
pub mod xlsx;

use indexmap::IndexMap;
use karat_core::render::Wire;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::Arc;

pub use flags::{Action, DocFlags};
pub use load::{Loaded, get_doc};
pub use serialize::{AsDict, ValidDict, as_dict, get_valid_dict};

/// Meta of the parent DocType and its child tables (one level, like Frappe).
#[derive(Debug, Clone)]
pub struct Metas {
    pub parent: Arc<DocMeta>,
    by_name: HashMap<String, Arc<DocMeta>>,
}

impl Metas {
    /// `frappe.get_meta(doctype)` + the meta of every child DocType (`df.options` of Table fields).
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

    /// One meta without children (tests and simple DocTypes).
    pub fn single(meta: DocMeta) -> Self {
        let parent = Arc::new(meta);
        let mut by_name = HashMap::new();
        by_name.insert(parent.name.clone(), parent.clone());
        Self { parent, by_name }
    }

    /// Replace (or add) the meta of one DocType, including the parent when it has the same name. For tests with
    /// synthetic meta (`tests/child_db.rs`: child with a Password, K3); the request path always uses [`Metas::load`].
    pub fn set_meta(&mut self, meta: Arc<DocMeta>) {
        if meta.name == self.parent.name {
            self.parent = meta.clone();
        }
        self.by_name.insert(meta.name.clone(), meta);
    }

    /// Meta for `doctype` (the parent or one of the children).
    pub fn meta_of(&self, doctype: &str) -> FrappeResult<&Arc<DocMeta>> {
        self.by_name.get(doctype).ok_or_else(|| {
            FrappeError::internal(format!(
                "meta {doctype} was not loaded together with {}",
                self.parent.name
            ))
        })
    }
}

/// `parent` is one of the contents of `by_name`.
impl Wire for Metas {
    fn put(&self, out: &mut Vec<u8>) {
        self.parent.name.put(out);
        self.by_name.put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        let parent = String::take(input)?;
        let by_name: HashMap<String, Arc<DocMeta>> = Wire::take(input)?;
        Some(Self {
            parent: by_name.get(&parent)?.clone(),
            by_name,
        })
    }
}

/// `RESERVED_KEYWORDS` + cached properties of `Document` that do not enter `__dict__` through `update(d)`.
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

/// The document being saved with upstream's non-`__dict__` attributes (`_action`, `_doc_before_save`,
/// `_original_modified`, `flags`).
#[derive(Debug, Clone)]
pub struct DocState {
    pub doc: Document,
    pub metas: Metas,
    /// `self._action`.
    pub action: Option<Action>,
    /// `self._doc_before_save` (update: loaded `FOR UPDATE`).
    pub doc_before_save: Option<Document>,
    /// `self._original_modified`.
    pub original_modified: Value,
    /// `self.flags`.
    pub flags: DocFlags,
    /// The document is built from a client dict (`savedocs`): client keys can shadow `Document` methods ([`shadow`]).
    pub from_client: bool,
    /// The `save()` path used by [`shadow::reach`] (set by `savedocs` before `save`).
    pub shadow_path: Option<shadow::Path>,
    /// Response tail of the entry path ([`shadow::Tail`]).
    pub shadow_tail: shadow::Tail,
    /// Conditional methods whose call is already replicated ([`shadow::call`]).
    pub shadow_calls: Vec<&'static str>,
    /// Depth of the caller of `_validate` for the `RecursionError` limit of the email address parser (review finding
    /// L1b-31); set by the entry path (savedocs, `frappe.client.*`, REST).
    pub email_frames: validators::EmailFrames,
}

impl DocState {
    pub fn meta(&self) -> &DocMeta {
        &self.metas.parent
    }

    /// Frame limit of the email parser for `doc.save()` (`submit` = `doc.submit()`/`cancel()`) from an
    /// `/api/method` handler: a new document adds the frame `_save` -> `insert` (review finding L1b-31).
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

    /// A document that is already in memory (e.g. the result of [`get_doc`]) with the initial lifecycle state: without
    /// `_action`, default `flags`, not from the client. Then `self.__setup__()` of the controller class
    /// (`model/document.py: Document.init_from_dict` 477, `load_from_db` 545; [`controller::run_init`], M5-D1 c).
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
    /// `init_valid_columns`. A `doctype` that is not a string name fails in `get_controller` ([`non_str_doctype`]).
    pub async fn from_dict(ctx: &mut Ctx, data: Map<String, Json>) -> FrappeResult<Self> {
        Self::from_client_dict(ctx, data, None).await
    }

    /// [`DocState::from_dict`] for entry paths whose method order is recorded from construction on (`run_doc_method`,
    /// [`shadow::Path::RunDoc`]). Without `path` the construction order of `savedocs` applies, which includes
    /// `get_all_children`.
    pub async fn from_client_dict(
        ctx: &mut Ctx,
        data: Map<String, Json>,
        path: Option<shadow::Path>,
    ) -> FrappeResult<Self> {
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
        st.shadow_path = path;
        // `Document.__init__` calls init_child_tables, init_valid_columns, get, ... (DOC-9).
        let upto = if path.is_some() {
            "get_valid_columns"
        } else {
            "get_all_children"
        };
        shadow::reach(&st, upto)?;
        Ok(st)
    }

    /// `Document(**values)` with values that are already Python objects ([`Value`]): `Document.update(d)`
    /// ([`child::update_values`]; `_init_child` uses `self.name` from `d`), `init_child_tables` (non-computed Table
    /// fields that are not mentioned -> `[]`), `init_valid_columns`.
    pub async fn from_values(
        ctx: &mut Ctx,
        doctype: &str,
        values: IndexMap<String, Value>,
    ) -> FrappeResult<Self> {
        let metas = Metas::load(ctx, doctype).await?;
        let meta = metas.parent.clone();
        // `get_doc` calls `get_controller(doctype)` before `Document(**d)` (DOC-2).
        controller::check_requested_name(ctx, doctype, &meta).await?;
        let mut doc = Document::new(meta.name.clone());
        // `Document.__init__`: `self.name = None` before `update(d)`.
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

/// `get_controller(doctype)` for a `doctype` in a client dict that is not a string name (or an empty string)
/// (`model/document.py:get_controller`, `import_controller`, `load_doctype_module`). Always an error:
///
/// - list/dict: `doctype not in site_controllers` -> `TypeError` unhashable;
/// - float: `frappe.db.get_value("DocType", <float>, ...)` -> `ValueError: Unsupported filters type: float`;
/// - None and `""`: without a DocType row -> module Core;
/// - int/bool: `WHERE name = <number>` (MariaDB compares numerically, so 0/false matches the newest non-numeric
///   DocType name, `ORDER BY creation DESC`), the module of that DocType or Core;
///
/// then `ImportError` `Module import failed for <str(doctype)>, ...\nError: No module named
/// '<app>.<scrub(module)>.doctype.<scrub(cstr(doctype))>'`. A custom DocType that matches (upstream goes on with a
/// `Document` whose doctype is not a string) and a call outside the request pipeline are answered with D-4. JSON
/// numbers above u64 already became float when parsed (serde_json without `arbitrary_precision`), so they fall into
/// the float branch.
pub async fn non_str_doctype(ctx: &mut Ctx, doctype: &Json) -> FrappeError {
    match non_str_doctype_inner(ctx, doctype).await {
        Ok(e) | Err(e) => e,
    }
}

async fn non_str_doctype_inner(ctx: &mut Ctx, doctype: &Json) -> FrappeResult<FrappeError> {
    // (str(doctype), cstr(doctype), value of the `name` filter)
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
                // STUB S-DOC-12: a custom DocType that matches a non-string doctype (upstream goes on with a
                // `Document` with an int/bool doctype, Python behaviour outside the port).
                return Ok(FrappeError::not_implemented(format!(
                    "doctype {shown} matches a custom DocType"
                )));
            }
            if let Some(m) = row.get("module").filter(|m| !m.is_null()) {
                module = pyval::cstr(m);
            }
        }
    }
    let Some(package) = karat_meta::modules::doctype_package(ctx, &module, &text).await? else {
        // STUB S-DOC-12: the package name of the DocType module is only available inside the request pipeline
        // (`KARAT_APPS`).
        return Ok(FrappeError::not_implemented(format!(
            "module of DocType {shown} outside the request pipeline"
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

    /// Meta of KT Simple according to the `tabDocField` snapshot (document.md §2.1).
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
