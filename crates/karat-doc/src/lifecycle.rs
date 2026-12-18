//! Orkestrasi lifecycle dokumen (FR-DOC-1, FR-DOC-2, FR-DOC-3, FR-DOC-6, FR-DOC-9): `Document.insert`, `save`
//! (`_save`), `submit`, `cancel`, `discard`, dan `db_set` (`model/document.py`). Urutan langkah mengikuti upstream
//! baris demi baris (docs/m3/lifecycle.md 2.3–2.8); event controller dan `doc_events` lewat
//! [`dispatch::run_method`], transisi `docstatus` lewat [`docstatus`] (M3-D6).
//!
//! Langkah milik modul lain dipanggil lewat modulnya ([`links`], [`perm_write`], [`validate::run_validate`],
//! [`naming`], [`version`], [`db`], [`single`]); titik yang diisi tahap M3 lain ditandai `// M3 <tahap>: <fungsi>`
//! (daftar di `docs/m3/interfaces.md` bagian 10). File ini milik S6 sejak gelombang 2.

use crate::controller::{self, Event, Use};
use crate::dispatch::{self, run_method};
use crate::flags::Action;
use crate::shadow;
use crate::validate::{self, PyDatetime};
use crate::{
    DocState, backlinks, child, db, defaults, docstatus, guard, links, load, naming, perm_write,
    pyval, single, version,
};
use karat_core::after_commit::{AfterCommit, Realtime};
use karat_core::messages::MsgPrint;
use karat_core::pyrepr::{PyArg, py_float_repr, py_repr_str, py_str_exc_args};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};

/// `frappe.flags.currently_saving`: `(doctype, name)` dokumen yang sedang disimpan di request ini (request-scoped,
/// `ctx.ext`). `db_set` dari hook post-save tidak menaikkan `modified` untuk dokumen di daftar ini.
#[derive(Debug, Default)]
struct CurrentlySaving(Vec<(String, Option<String>)>);

fn doc_name(doc: &Document) -> Option<String> {
    doc.get("name").filter(|v| !v.is_null()).map(pyval::cstr)
}

fn currently_saving_push(ctx: &mut Ctx, doctype: &str, name: Option<String>) {
    if ctx.ext.get::<CurrentlySaving>().is_none() {
        ctx.ext.insert(CurrentlySaving::default());
    }
    if let Some(list) = ctx.ext.get_mut::<CurrentlySaving>() {
        list.0.push((doctype.to_owned(), name));
    }
}

fn currently_saving_contains(ctx: &Ctx, doctype: &str, name: &Option<String>) -> bool {
    ctx.ext
        .get::<CurrentlySaving>()
        .is_some_and(|l| l.0.iter().any(|(d, n)| d == doctype && n == name))
}

fn currently_saving_remove(ctx: &mut Ctx, doctype: &str, name: &Option<String>) {
    if let Some(list) = ctx.ext.get_mut::<CurrentlySaving>()
        && let Some(pos) = list.0.iter().position(|(d, n)| d == doctype && n == name)
    {
        list.0.remove(pos);
    }
}

/// API controller Rust (lifecycle.md 2.17).
impl DocState {
    /// `Document.get_doc_before_save()`.
    pub fn get_doc_before_save(&self) -> Option<&Document> {
        self.doc_before_save.as_ref()
    }

    /// `Document.get_value_before_save(fieldname)`.
    pub fn get_value_before_save(&self, fieldname: &str) -> Option<&Value> {
        self.doc_before_save.as_ref()?.get(fieldname)
    }

    /// `Document.has_value_changed(fieldname)`: True tanpa dokumen lama; nilai lama datetime/date/timedelta
    /// membuat nilai baru dikonversi dulu (`get_datetime`/`getdate`/`get_timedelta`). Konversi yang gagal
    /// (upstream melempar) dianggap berubah.
    pub fn has_value_changed(&self, fieldname: &str) -> bool {
        let Some(previous) = self.doc_before_save.as_ref() else {
            return true;
        };
        let prev = previous.get(fieldname).cloned().unwrap_or(Value::Null);
        let cur = self.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        match &prev {
            Value::Datetime(p) => match validate::get_datetime(&cur) {
                Ok(Some(PyDatetime::Naive(c))) => *p != c,
                _ => true,
            },
            Value::Date(p) => match validate::get_datetime(&cur) {
                Ok(Some(PyDatetime::Naive(c))) => *p != c.date(),
                _ => true,
            },
            Value::Time(p) => match &cur {
                Value::Time(c) => p != c,
                other => crate::serialize::py_str_timedelta(*p) != pyval::cstr(other),
            },
            _ => !pyval::py_eq(&prev, &cur),
        }
    }
}

/// `doc.check_permission(ptype)` (`Document.check_permission`): dilewati bila `flags.ignore_permissions`; selain
/// itu `permissions.py:has_permission` nyata (`karat_perm::check_permission`, pesan dan flag upstream).
pub async fn check_permission(ctx: &mut Ctx, st: &DocState, ptype: &str) -> FrappeResult<()> {
    if st.flags.ignore_permissions {
        return Ok(());
    }
    karat_perm::check_permission(ctx, &st.doc, ptype).await
}

/// `Document._set_defaults()`: dokumen baru -> `update_if_missing(frappe.new_doc(doctype, as_dict=True))`, lalu
/// baris child baru (induk baru maupun lama) -> template child.
async fn set_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.is_new() {
        // M3 S9: defaults::new_doc_template (default `:DocType`, default user list, cache M3-D14).
        let template = defaults::new_doc_template(ctx, &st.metas.parent.clone()).await?;
        for (key, value) in template {
            // `self.get("doctype")` adalah atribut kelas yang selalu terisi.
            if key == "doctype" || value.is_null() {
                continue;
            }
            if st.doc.get(&key).is_none_or(Value::is_null) {
                st.doc.set(key, value);
            }
        }
    }
    child::set_children_defaults(ctx, st).await
}

/// `Document.set_user_and_timestamp()` (`document.py` 1037–1063).
fn set_user_and_timestamp(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.original_modified = st.doc.get("modified").cloned().unwrap_or(Value::Null);
    let keep = st.flags.keep_user_and_timestamp;
    let has = |doc: &Document, f: &str| doc.get(f).is_some_and(pyval::truthy);
    if !(keep && has(&st.doc, "modified")) {
        st.doc.set("modified", Value::Str(defaults::now_str(ctx)?));
        st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    }
    if st.is_new() && !(keep && has(&st.doc, "creation")) {
        let modified = st.doc.get("modified").cloned().unwrap_or(Value::Null);
        let modified_by = st.doc.get("modified_by").cloned().unwrap_or(Value::Null);
        st.doc.set("creation", modified);
        st.doc.set("owner", modified_by);
    }
    child::set_children_user_and_timestamp(st);
    let doctype = st.doc.doctype.clone();
    currently_saving_push(ctx, &doctype, doc_name(&st.doc));
    Ok(())
}

/// Properti `docstatus` (`DocStatus(value or 0)`, semantik `int()` Python, M3-D6).
fn docstatus_of(doc: &Document) -> FrappeResult<i64> {
    docstatus::docstatus_from_value(doc.get("docstatus").unwrap_or(&Value::Null))
}

/// `Document.set_docstatus()`: properti `docstatus` menormalkan nilainya ke int, lalu disalin ke semua child.
/// `DocStatus` subkelas `int` tak terbatas, jadi nilai di luar i64 lolos di sini (nilai klien dibiarkan, child
/// mendapat nilai yang sama) dan `ValidationError(("Invalid docstatus", n))` baru dilempar
/// `check_docstatus_transition`, setelah `check_permission` dan pemuatan `check_if_latest` (temuan review L1a-22).
fn set_docstatus(st: &mut DocState) -> FrappeResult<()> {
    let raw = st.doc.get("docstatus").cloned().unwrap_or(Value::Null);
    match docstatus::docstatus_value(&raw)? {
        Ok(d) => {
            st.doc.set("docstatus", Value::Int(d));
            child::set_children_docstatus(st, Value::Int(d));
        }
        Err(_) => child::set_children_docstatus(st, raw),
    }
    Ok(())
}

/// `Document.check_docstatus_transition(to_docstatus)` (`document.py` 1394–1432). Cabang `to_docstatus ==
/// CANCELLED` tidak membaca `self.docstatus`, jadi docstatus di luar i64 baru gagal di cabang 0/1.
async fn check_docstatus_transition(ctx: &mut Ctx, st: &mut DocState, to: i64) -> FrappeResult<()> {
    shadow::reach(st, "check_docstatus_transition")?;
    if docstatus::transition_is_noop(to) {
        return Ok(());
    }
    let current = if to == 2 { 0 } else { docstatus_of(&st.doc)? };
    let (action, ptype) = docstatus::transition(to, current)?;
    st.action = Some(action);
    if let Some(ptype) = ptype {
        // `Document._check_transition_permission` (`document.py` 1434–1437): nilai baru, lalu dokumen lama.
        shadow::reach(st, "_check_transition_permission")?;
        perm_write::check_transition_permission(ctx, st, ptype).await?;
    }
    Ok(())
}

/// `Document.load_doc_before_save(raise_exception)` (`document.py` 1744–1764). Tanpa `raise_exception`, dokumen
/// yang tidak ada hanya membuang pesan terakhir.
///
/// `frappe.get_doc(self.doctype, self.name, for_update=True)` memakai `name` apa adanya ([`load::get_doc_by`]: nama
/// int dibandingkan numerik oleh MariaDB); pesan `DoesNotExistError` memakai `str(name)` (`None` untuk nama kosong
/// None, jalur `run_doc_method` atas dokumen klien).
async fn load_doc_before_save(ctx: &mut Ctx, st: &mut DocState, raise: bool) -> FrappeResult<()> {
    st.doc_before_save = None;
    if st.is_new() {
        return Ok(());
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doctype = st.doc.doctype.clone();
    // `load::get_doc_by` memuat child `ORDER BY idx` dan `FOR UPDATE` per Table (S8).
    match load::get_doc_by(ctx, &doctype, &name, true).await? {
        Some(loaded) => st.doc_before_save = Some(loaded.doc),
        None if raise => {
            let shown = match &name {
                Value::Null => "None".to_owned(),
                other => pyval::cstr(other),
            };
            return Err(load::not_found(ctx, &doctype, &shown));
        }
        None => {}
    }
    Ok(())
}

/// `Document.check_if_latest()` (`document.py` 1361–1392). Dipakai juga `ops::check_if_latest` (panggilan
/// eksplisit `handler.py:run_doc_method` dan `api/v2.py:run_doc_method`).
pub(crate) async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    shadow::reach(st, "load_doc_before_save")?;
    load_doc_before_save(ctx, st, true).await?;
    if st.action.is_none() {
        st.action = Some(Action::Save);
    }
    let discard = st.action == Some(Action::Discard);
    let Some(previous) = st.doc_before_save.clone() else {
        if !discard {
            return check_docstatus_transition(ctx, st, 0).await;
        }
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'modified'",
        ));
    };
    let previous_modified = match previous.get("modified") {
        Some(v) if pyval::truthy(v) => validate::get_datetime(v)?,
        _ => None,
    };
    let original_modified = if pyval::truthy(&st.original_modified) {
        validate::get_datetime(&st.original_modified)?
    } else {
        None
    };
    if !same_datetime(previous_modified, original_modified) {
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        return Err(ctx.throw(
            ExcType::TimestampMismatchError,
            format!(
                "Error: {name} ({}) has been modified after you have opened it. Please refresh to get the latest document.",
                st.doc.doctype
            ),
        ));
    }
    if !st.meta().issingle() && !discard {
        let prev = docstatus_of(&previous)?;
        check_docstatus_transition(ctx, st, prev).await?;
    } else if st.meta().issingle() && !discard && docstatus_big(&st.doc)?.is_some() {
        // STUB S-DOC-20: docstatus di luar i64 pada Single (tanpa `check_docstatus_transition`, upstream menulis
        // `DocStatus` tak terbatas itu ke tabSingles).
        return Err(FrappeError::not_implemented(
            "docstatus di luar i64 pada Single",
        ));
    }
    Ok(())
}

/// Digit `docstatus` int Python di luar i64 (lihat [`set_docstatus`]), `None` untuk nilai dalam i64.
fn docstatus_big(doc: &Document) -> FrappeResult<Option<String>> {
    Ok(docstatus::docstatus_value(doc.get("docstatus").unwrap_or(&Value::Null))?.err())
}

/// `a != b` untuk hasil `get_datetime`: naive vs aware tidak pernah sama.
fn same_datetime(a: Option<PyDatetime>, b: Option<PyDatetime>) -> bool {
    match (a, b) {
        (Some(PyDatetime::Aware(x, ox)), Some(PyDatetime::Aware(y, oy))) => {
            x - time::Duration::seconds(i64::from(ox)) == y - time::Duration::seconds(i64::from(oy))
        }
        (a, b) => a == b,
    }
}

/// `str(x)` Python untuk nilai `as_dict()` di `str.format` (`set_title_field`); None bila repr belum di-port.
fn py_str_json(v: &Json) -> Option<String> {
    Some(match v {
        Json::Null => String::new(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => py_float_repr(n.as_f64().unwrap_or(0.0)),
        },
        Json::String(s) => s.clone(),
        Json::Array(_) | Json::Object(_) => return pyval::py_repr_json(v),
    })
}

/// `template.format(**values)` Python untuk nama field polos (`{title}`), `{{`/`}}`, dan konversi `!s`/`!r`.
/// Indeks posisi, atribut, item, dan format spec dijawab D-4.
pub fn py_format_kwargs(template: &str, values: &Map<String, Json>) -> FrappeResult<String> {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '}' => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    "Single '}' encountered in format string",
                ));
            }
            '{' => {
                let mut field = String::new();
                let mut closed = false;
                for f in chars.by_ref() {
                    if f == '}' {
                        closed = true;
                        break;
                    }
                    if f == '{' {
                        // STUB S-DOC-12: format spec bersarang di template `set_title_field`.
                        return Err(FrappeError::not_implemented(
                            "set_title_field dengan format spec",
                        ));
                    }
                    field.push(f);
                }
                if !closed {
                    return Err(FrappeError::new(
                        ExcType::ValueError,
                        "expected '}' before end of string",
                    ));
                }
                let (name, conv) = match field.split_once('!') {
                    Some((n, c)) => (n.to_owned(), Some(c.to_owned())),
                    None => (field.clone(), None),
                };
                if name.is_empty() || name.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(FrappeError::new(
                        ExcType::IndexError,
                        format!(
                            "Replacement index {} out of range for positional args tuple",
                            if name.is_empty() { "0" } else { name.as_str() }
                        ),
                    ));
                }
                if name.contains(['.', '[', ':'])
                    || conv.as_deref().is_some_and(|c| c.contains(':'))
                {
                    // STUB S-DOC-12: atribut, item, dan format spec di template `set_title_field`.
                    return Err(FrappeError::not_implemented(
                        "set_title_field dengan format spec",
                    ));
                }
                let Some(value) = values.get(&name) else {
                    return Err(FrappeError::new(
                        ExcType::KeyError,
                        karat_core::pyrepr::py_repr_str(&name),
                    ));
                };
                let text = match conv.as_deref() {
                    None | Some("s") => py_str_json(value),
                    Some("r") | Some("a") => match value {
                        Json::String(s) if s.is_ascii() => Some(karat_core::pyrepr::py_repr_str(s)),
                        Json::String(_) => None,
                        other => pyval::py_repr_json(other),
                    },
                    Some(other) => {
                        return Err(FrappeError::new(
                            ExcType::ValueError,
                            format!("Unknown conversion specifier {other}"),
                        ));
                    }
                };
                let Some(text) = text else {
                    // STUB S-DOC-12: repr Python non-ASCII/list di template `set_title_field`.
                    return Err(FrappeError::not_implemented(
                        "set_title_field dengan repr non-ASCII",
                    ));
                };
                out.push_str(&text);
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

/// `Document.set_title_field()` (`document.py` 1000–1018).
fn set_title_field(st: &mut DocState) -> FrappeResult<()> {
    shadow::reach(st, "set_title_field")?;
    let meta = st.metas.parent.clone();
    if meta.get_str("title_field") != Some("title") {
        return Ok(());
    }
    let Some(df) = meta.get_field("title") else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'options'",
        ));
    };
    let options = df.options().filter(|o| !o.is_empty()).map(str::to_owned);
    let default = df
        .get("default")
        .filter(|d| pyval::truthy(d))
        .map(pyval::cstr);
    let template = match (options, default) {
        (Some(o), _) => o,
        (None, Some(d)) if st.is_new() && !st.doc.get("title").is_some_and(pyval::truthy) => d,
        _ => return Ok(()),
    };
    let mut values = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    for v in values.values_mut() {
        if v.is_null() {
            *v = Json::String(String::new());
        }
    }
    let title = py_format_kwargs(&template, &values)?;
    st.doc.set("title", Value::Str(title));
    Ok(())
}

/// `Document.reset_seen()`: `frappe.db.set_value(doctype, name, "_seen", json.dumps([user]),
/// update_modified=False)`.
async fn reset_seen(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    if meta.truthy("track_seen") && !meta.issingle() && !st.is_new() {
        let seen =
            karat_core::json::py_json_dumps(&Json::Array(vec![Json::String(ctx.user.clone())]));
        let sql = format!(
            "UPDATE {} SET `_seen` = ? WHERE `name` = ?",
            karat_db::quote_ident(&karat_db::table_name(&meta.name))
        );
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        karat_db::execute(&mut ctx.db, &sql, &[Value::Str(seen), Value::Str(name)]).await?;
    }
    Ok(())
}

/// `Document.run_before_save_methods()` (`document.py` 1712–1742).
async fn run_before_save_methods(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    shadow::reach(st, "reset_seen")?;
    reset_seen(ctx, st).await?;
    let action = st.action;
    if matches!(action, Some(Action::Save | Action::Submit)) {
        run_method(ctx, st, Event::BeforeValidate).await?;
    }
    if st.flags.ignore_validate {
        return Ok(());
    }
    let events: &[Event] = match action {
        Some(Action::Save) => &[Event::Validate, Event::BeforeSave],
        Some(Action::Submit) => &[Event::Validate, Event::BeforeSubmit],
        Some(Action::Cancel) => &[Event::BeforeCancel],
        Some(Action::UpdateAfterSubmit) => &[Event::BeforeUpdateAfterSubmit],
        Some(Action::Discard) | None => &[],
    };
    for ev in events {
        run_method(ctx, st, *ev).await?;
    }
    set_title_field(st)
}

/// `Document.notify_update()` (`document.py` 1816–1836): `doc_update` dan `list_update` setelah commit (antrean
/// M3-D4). Item diterbitkan runner after-commit `karat-http` lewat `RealtimeSink` (FR-RT-3, M4-D10); room diresolusi
/// penerbit `karat-realtime` seperti `publish_realtime`: `doc:<doctype>/<name>` (`all` bila nama kosong) dan
/// `doctype:<doctype>`.
pub fn notify_update(ctx: &mut Ctx, st: &DocState) {
    let meta = st.meta();
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").map(Value::to_json).unwrap_or(Json::Null);
    let modified = st
        .doc
        .get("modified")
        .map(Value::to_json)
        .unwrap_or(Json::Null);
    let docname = doc_name(&st.doc);
    ctx.db.after_commit(AfterCommit::Realtime(Realtime {
        event: "doc_update".into(),
        message: json!({"modified": modified, "doctype": doctype, "name": name}),
        room: None,
        user: None,
        doctype: Some(doctype.clone()),
        docname,
    }));
    if !meta.truthy("read_only") && !meta.issingle() && !meta.istable() {
        ctx.db.after_commit(AfterCommit::Realtime(Realtime {
            event: "list_update".into(),
            message: json!({"doctype": doctype, "name": name, "user": ctx.user}),
            room: None,
            user: None,
            doctype: None,
            docname: None,
        }));
    }
}

/// `Document.run_post_save_methods()` (`document.py` 1766–1800).
async fn run_post_save_methods(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    match st.action {
        Some(Action::Save) => {
            run_method(ctx, st, Event::OnUpdate).await?;
        }
        Some(Action::Submit) => {
            run_method(ctx, st, Event::OnUpdate).await?;
            run_method(ctx, st, Event::OnSubmit).await?;
        }
        Some(Action::Cancel) => {
            run_method(ctx, st, Event::OnCancel).await?;
            // M3 S12: backlinks::check_no_back_links_exist (dilewati bila `flags.ignore_links`).
            backlinks::check_no_back_links_exist(ctx, st).await?;
        }
        Some(Action::UpdateAfterSubmit) => {
            run_method(ctx, st, Event::OnUpdateAfterSubmit).await?;
        }
        Some(Action::Discard) | None => {}
    }
    // clear_cache: Karat tidak meng-cache dokumen (bukan stub); Single dibuang single::update_single.
    if st.flags.notify_update {
        notify_update(ctx, st);
    }
    // M5 S9: `utils/global_search.py:update_global_search` (LPUSH `global_search_queue` sebelum commit).
    crate::global_search::update_global_search(ctx, st).await?;
    shadow::reach(st, "save_version")?;
    // M3 S11: version::save_version (diff child, amend, judul Link).
    version::save_version(ctx, st).await?;
    run_method(ctx, st, Event::OnChange).await?;
    let doctype = st.doc.doctype.clone();
    currently_saving_remove(ctx, &doctype, &doc_name(&st.doc));
    Ok(())
}

/// `frappe.get_cached_value("User", user, "follow_created_documents")`.
async fn follow_created_documents(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `follow_created_documents` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("follow_created_documents"))
        .is_some_and(pyval::truthy))
}

/// `Document.validate_amended_from()` (`document.py` 859–864) dan `copy_attachments_from_amended_from` (866–885).
async fn validate_amended_from(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let amended_from = st.doc.get("amended_from").cloned().unwrap_or(Value::Null);
    let table = karat_db::quote_ident(&karat_db::table_name(&st.doc.doctype));
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT `docstatus` FROM {table} WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1"
        ),
        std::slice::from_ref(&amended_from),
    )
    .await?;
    let cancelled = rows
        .first()
        .and_then(|r| r.get("docstatus"))
        .is_some_and(|v| matches!(v, Value::Int(2)));
    if !cancelled {
        // M3 S12: karat_core::urls::get_link_to_form untuk pesan "Amendment Not Allowed".
        let name = pyval::cstr(&amended_from);
        let link = karat_core::urls::get_link_to_form(ctx, &st.doc.doctype, Some(&name), None);
        return Err(ctx.throw_with(
            MsgPrint::new(format!(
                "{link} cannot be amended because it is not cancelled. Please cancel the document before creating an amendment."
            ))
            .title("Amendment Not Allowed")
            .indicator("red"),
        ));
    }
    crate::file::attach::copy_attachments_from_amended_from(ctx, st).await
}

/// `relink_mismatched_files(doc)` (`core/doctype/file/utils.py` 443–474): dokumen dengan `__temporary_name`
/// menautkan ulang File lampiran field Attach ([`crate::file::attach::relink_mismatched_files`]), lalu
/// `__temporary_name` dihapus.
async fn relink_mismatched_files(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.doc.get("__temporary_name").is_some_and(pyval::truthy) {
        return Ok(());
    }
    crate::file::attach::relink_mismatched_files(ctx, st).await?;
    // `doc.delete_key("__temporary_name")`: key klien `delete_key` menutupinya (temuan review L1a-42).
    shadow::call(st, "delete_key")?;
    st.doc.fields.shift_remove("__temporary_name");
    Ok(())
}

/// `Document.set_new_name(set_child_names=True)` (`document.py` 970–994) beserta hook `naming.set_new_name`.
///
/// `run_method("before_naming")` dijalankan di awal `naming.set_new_name` (tidak untuk cabang Prompt `__newname`).
/// `run_method("autoname")` upstream jalan setelah aturan penamaan dokumen bila nama masih kosong; Karat
/// memanggilnya sebelum [`naming::document_set_new_name`] kecuali untuk autoincrement, UUID, dan amendment (cabang
/// yang selalu `return` lebih dulu) serta Prompt yang sudah bernama (nama tidak dikosongkan). Satu-satunya efek
/// panggilan ini hari ini adalah D-4 fail-closed (tidak ada controller Ported yang mengklaim `autoname`), jadi D-4
/// bisa muncul pada DocType inti ber-`autoname` yang namanya diisi Document Naming Rule; lebih ketat, tidak pernah
/// lebih longgar. Baris child: `set_new_name(d)`
/// menjalankan `before_naming`/`autoname` milik baris, dicek fail-closed lewat [`dispatch::check_child_method`].
async fn set_new_name(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.name_set {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let autoname = meta.get_str("autoname").unwrap_or_default().to_owned();
    let prompt = autoname.eq_ignore_ascii_case("prompt")
        && st.doc.get("__newname").is_some_and(pyval::truthy);
    if !prompt {
        // `naming.set_new_name`: `before_naming` selalu, `autoname` hanya bila belum bernama; keduanya dilewati
        // untuk Prompt + `__newname` dan nama yang sudah diset (temuan review L1a-42).
        shadow::call(st, "before_naming")?;
        run_method(ctx, st, Event::BeforeNaming).await?;
        // `autoname.lower() not in ("prompt", "uuid")`: nama Prompt tidak dikosongkan, jadi `if not doc.name:
        // doc.run_method("autoname")` tidak jalan untuk Prompt yang sudah bernama (mis. `create_notification_settings`
        // mengisi `name = user` lalu `insert`; rekaman OE urutan hook User, M5 S17).
        let named_prompt = autoname.eq_ignore_ascii_case("prompt")
            && st.doc.get("name").is_some_and(pyval::truthy);
        let skips_autoname = naming::is_autoincremented(&meta)
            || autoname == "UUID"
            || named_prompt
            || st.doc.get("amended_from").is_some_and(pyval::truthy);
        if !skips_autoname {
            shadow::call(st, "autoname")?;
            run_method(ctx, st, Event::Autoname).await?;
        }
    }
    // M3 S7: naming::document_set_new_name (Prompt, seri, autoincrement, UUID, DNR, `format:`, amend).
    if name_with_instance_attrs(ctx, st).await? {
        check_child_naming(ctx, st, false).await?;
        child::set_new_name_in_children(ctx, st).await?;
    }
    Ok(())
}

/// Atribut instance yang sudah ada di `Document.__dict__` induk saat `insert` memanggil `set_new_name`
/// (`model/document.py:insert`: `set_user_and_timestamp` mengisi `_original_modified = self.modified`,
/// `check_if_latest` -> `load_doc_before_save` mengisi `_doc_before_save = None` lalu `_action`). Bagian seri
/// penamaan (`model/naming.py:parse_naming_series`, `doc.get(e, _sentinel) is not _sentinel`) membacanya seperti
/// field: `_action` -> `"save"`/`"submit"`, `_doc_before_save` dan `_original_modified` None dibuang (temuan review
/// L1c-22). Karat menyimpannya di [`DocState`], jadi selama penamaan induk nilainya dipasang di `doc.fields`
/// (menimpa key klien `_original_modified`, seperti upstream), lalu isi `fields` dipulihkan.
async fn name_with_instance_attrs(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<bool> {
    const ATTRS: [&str; 3] = ["_action", "_doc_before_save", "_original_modified"];
    let saved: Vec<(&str, Option<Value>)> = ATTRS
        .iter()
        .map(|k| (*k, st.doc.fields.get(*k).cloned()))
        .collect();
    let action = st.action.unwrap_or(Action::Save).as_str();
    st.doc.set("_action", Value::from(action));
    // `insert`: dokumen baru, `_doc_before_save` selalu None.
    st.doc.set("_doc_before_save", Value::Null);
    st.doc
        .set("_original_modified", st.original_modified.clone());
    let res = naming::document_set_new_name(ctx, st, false, None).await;
    for (key, value) in saved {
        match value {
            Some(v) => {
                st.doc.fields.insert(key.to_owned(), v);
            }
            None => {
                st.doc.fields.shift_remove(key);
            }
        }
    }
    res
}

/// `naming.set_new_name(d)` untuk baris child: `d.run_method("before_naming")` lalu `d.run_method("autoname")`
/// (nama baris dikosongkan dulu, jadi `autoname` selalu jalan untuk autoname selain Prompt/UUID). Semua baris
/// (`set_child_names` di insert) atau hanya baris tanpa nama (`set_name_in_children` di `_save`, `db_insert` baris
/// child). Baris child tidak punya controller Rust, jadi hanya pagar fail-closed [`dispatch::check_child_method`].
async fn check_child_naming(ctx: &mut Ctx, st: &DocState, only_unnamed: bool) -> FrappeResult<()> {
    let rows: Vec<String> = st
        .doc
        .children
        .values()
        .flatten()
        .filter(|r| !only_unnamed || !r.get("name").is_some_and(pyval::truthy))
        .map(|r| r.doctype.clone())
        .collect();
    for doctype in rows {
        let child_meta = st.metas.meta_of(&doctype)?.clone();
        dispatch::check_child_method(ctx, &child_meta, Event::BeforeNaming).await?;
        dispatch::check_child_method(ctx, &child_meta, Event::Autoname).await?;
    }
    Ok(())
}

/// `Document.insert()` (`document.py` 677–766).
pub async fn insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    insert_with(ctx, st, false).await
}

/// `Document.insert(ignore_if_duplicate=...)`: tabrakan primary key induk ditelan `db_insert(ignore_if_duplicate)`
/// dan sisa siklus insert tetap jalan (mis. `core/api/file.py:create_new_folder`, S10).
pub async fn insert_with(
    ctx: &mut Ctx,
    st: &mut DocState,
    ignore_if_duplicate: bool,
) -> FrappeResult<()> {
    // ADR 0004 varian D+ (K6): insert internal (`save_version`, feed Comment `Deleted`) memasang
    // `flags.internal_use`; tanpa itu pemakaian registri adalah `Save`.
    let use_ = st.flags.internal_use.unwrap_or(Use::Save);
    shadow::reach(st, "insert")?;
    // Override `SubmissionQueue.insert(to_be_queued_doc, action)` (M5 S20).
    crate::submission_queue::bind_insert(ctx, st)?;
    guard::check_save(ctx, &st.metas.clone(), use_).await?;
    st.doc.set("__islocal", Value::Json(Json::Bool(true)));
    shadow::reach(st, "_set_defaults")?;
    set_defaults(ctx, st).await?;
    shadow::reach(st, "set_user_and_timestamp")?;
    set_user_and_timestamp(ctx, st)?;
    shadow::reach(st, "set_docstatus")?;
    set_docstatus(st)?;
    shadow::reach(st, "has_permission")?;
    check_permission(ctx, st, "create").await?;
    check_if_latest(ctx, st).await?;
    check_action_status(st)?;
    shadow::reach(st, "get_invalid_links")?;
    links::validate_links(ctx, st).await?;
    run_method(ctx, st, Event::BeforeInsert).await?;
    set_new_name(ctx, st).await?;
    child::set_parent_in_children(st);
    // M3 S9: perm_write::validate_higher_perm_levels.
    perm_write::validate_higher_perm_levels(ctx, st).await?;
    st.flags.in_insert = true;
    run_before_save_methods(ctx, st).await?;
    // M3 S10: validate::run_validate (induk lalu tiap child).
    validate::run_validate(ctx, st).await?;
    set_docstatus(st)?;
    st.flags.in_insert = false;
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        single::update_single(ctx, st).await?;
    } else {
        shadow::reach(st, "db_insert")?;
        // M3 S7: db::db_insert (DuplicateEntryError/UniqueValidationError, M3-D9). M5 S7: `self.db_insert()` lewat
        // kelas controller (`DocController::db_insert`, mis. `User.db_insert`), bawaan `db::db_insert_opts`.
        match controller::controller_of(&meta) {
            Some(c) => c.db_insert(ctx, st, ignore_if_duplicate).await?,
            None => db::db_insert_opts(ctx, &mut st.doc, &meta, ignore_if_duplicate).await?,
        }
    }
    // `d.db_insert()` tiap baris child (juga untuk Single), kecuali induk virtual; baris yang belum bernama
    // (cabang Prompt `__newname`, REST v2 ber-`name`) dinamai `set_new_name(d)` di sana.
    if !st.metas.parent.is_virtual() {
        check_child_naming(ctx, st, true).await?;
    }
    child::insert_children(ctx, st).await?;
    run_method(ctx, st, Event::AfterInsert).await?;
    st.flags.in_insert = true;
    if st.doc.get("amended_from").is_some_and(pyval::truthy) {
        validate_amended_from(ctx, st).await?;
    }
    relink_mismatched_files(ctx, st).await?;
    run_post_save_methods(ctx, st).await?;
    st.flags.in_insert = false;
    st.doc.fields.shift_remove("__islocal");
    st.doc.fields.shift_remove("__unsaved");
    // `frappe.get_cached_value("User", frappe.session.user, "follow_created_documents")` lalu
    // `_follow_document(self.doctype, self.name, frappe.session.user)` (`model/document.py:insert` 763-765; M5 S14,
    // `collab::follow`). `in_migrate`/`in_install`/`in_setup_wizard` tidak pernah benar di Karat.
    if follow_created_documents(ctx).await? {
        let doctype = st.doc.doctype.clone();
        let name = doc_name(&st.doc).unwrap_or_default();
        let user = ctx.user.clone();
        crate::collab::follow::follow_document(ctx, &doctype, &name, &user).await?;
    }
    Ok(())
}

/// Pagar status controller untuk aksi hasil transisi (submit/cancel) setelah `check_if_latest`.
fn check_action_status(st: &DocState) -> FrappeResult<()> {
    match st.action {
        Some(Action::Submit) => guard::check_status(st.meta(), Use::Submit),
        Some(Action::Cancel) => guard::check_status(st.meta(), Use::Cancel),
        _ => Ok(()),
    }
}

/// `Document.save()` / `_save()` (`document.py` 798–857).
pub async fn save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.flags.ignore_version = false;
    shadow::reach(st, "_save")?;
    let has_name = st.doc.get("name").is_some_and(pyval::truthy);
    if st.is_new() || !has_name {
        return insert(ctx, st).await;
    }
    guard::check_save(ctx, &st.metas.clone(), Use::Save).await?;
    crate::submission_queue::check_if_locked(ctx, st)?;
    shadow::reach(st, "_set_defaults")?;
    set_defaults(ctx, st).await?;
    // M3 S9: perm_write::restore_masked_fields_from_db.
    shadow::reach(st, "_restore_masked_fields_from_db")?;
    perm_write::restore_masked_fields_from_db(ctx, st).await?;
    shadow::reach(st, "has_permission")?;
    check_permission(ctx, st, "write").await?;
    shadow::reach(st, "set_user_and_timestamp")?;
    set_user_and_timestamp(ctx, st)?;
    shadow::reach(st, "set_docstatus")?;
    set_docstatus(st)?;
    check_if_latest(ctx, st).await?;
    check_action_status(st)?;
    child::set_parent_in_children(st);
    check_child_naming(ctx, st, true).await?;
    child::set_name_in_children(ctx, st).await?;
    // M3 S9: perm_write::validate_higher_perm_levels.
    perm_write::validate_higher_perm_levels(ctx, st).await?;
    if st.action != Some(Action::Cancel) {
        shadow::reach(st, "get_invalid_links")?;
        links::validate_links(ctx, st).await?;
    }
    run_before_save_methods(ctx, st).await?;
    if st.action != Some(Action::Cancel) {
        // M3 S10: validate::run_validate.
        validate::run_validate(ctx, st).await?;
    }
    if st.action == Some(Action::UpdateAfterSubmit) {
        // M3 S10: validate::validate_update_after_submit (diisi di docstatus.rs sampai S10 memindahkannya).
        docstatus::validate_update_after_submit(ctx, st).await?;
    }
    set_docstatus(st)?;
    let meta = st.metas.parent.clone();
    if meta.issingle() {
        single::update_single(ctx, st).await?;
    } else {
        shadow::reach(st, "db_update")?;
        // M3 S7: db::db_update (Value Too Long, M3-D9).
        db::db_update(ctx, &st.doc, &meta).await?;
    }
    // `update_children` (DEV-25); `reset_computed_child_tables`: tanpa child virtual (S-DOC-07).
    child::update_children(ctx, st).await?;
    run_post_save_methods(ctx, st).await?;
    st.doc.fields.shift_remove("__unsaved");
    Ok(())
}

/// `Document.submit()` (`_submit`): `docstatus = 1` lalu `save()`.
pub async fn submit(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.doc.set("docstatus", Value::Int(1));
    save(ctx, st).await
}

/// `Document.cancel()` (`_cancel`): `docstatus = 2` lalu `save()`.
pub async fn cancel(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.doc.set("docstatus", Value::Int(2));
    save(ctx, st).await
}

/// `Document.discard()` (`document.py` 1675–1693).
pub async fn discard(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    guard::check_save(ctx, &st.metas.clone(), Use::Save).await?;
    st.action = Some(Action::Discard);
    crate::submission_queue::check_if_locked(ctx, st)?;
    set_user_and_timestamp(ctx, st)?;
    check_if_latest(ctx, st).await?;
    let ds = docstatus::docstatus_value(st.doc.get("docstatus").unwrap_or(&Value::Null))?;
    if ds != Ok(0) {
        let msg = "Only draft documents can be discarded";
        return Err(FrappeError::new(
            ExcType::ValidationError,
            match ds {
                Ok(n) => py_str_exc_args(&[PyArg::from(msg), PyArg::from(n)]),
                // `DocStatus` di luar i64: repr int Python = digitnya.
                Err(digits) => format!("({}, {digits})", py_repr_str(msg)),
            },
        ));
    }
    if !st.flags.ignore_permissions {
        let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
        let doctype = st.doc.doctype.clone();
        karat_perm::has_permission_or_throw(
            ctx,
            karat_perm::check::HasPerm::new(&doctype, "write").name(&name),
        )
        .await?;
    }
    run_method(ctx, st, Event::BeforeDiscard).await?;
    db_set(
        ctx,
        st,
        &[("docstatus", Value::Int(2))],
        DbSetOpts::default(),
    )
    .await?;
    st.action = None;
    run_method(ctx, st, Event::OnDiscard).await?;
    Ok(())
}

/// Argumen `Document.db_set(..., update_modified, notify)` (`commit` tidak didukung: Karat commit di akhir request).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DbSetOpts {
    pub update_modified: bool,
    pub notify: bool,
}

impl Default for DbSetOpts {
    fn default() -> Self {
        Self {
            update_modified: true,
            notify: false,
        }
    }
}

/// `Document.db_set(values, update_modified, notify)` (`document.py` 1838–1903): nilai di memori, `modified`
/// (kecuali dokumen sedang disimpan), `before_change`, `frappe.db.set_value`, `on_change`, tanpa Version.
pub async fn db_set(
    ctx: &mut Ctx,
    st: &mut DocState,
    values: &[(&str, Value)],
    opts: DbSetOpts,
) -> FrappeResult<()> {
    for (field, value) in values {
        st.doc.set(*field, value.clone());
    }
    let doctype = st.doc.doctype.clone();
    let name = doc_name(&st.doc);
    if opts.update_modified && !currently_saving_contains(ctx, &doctype, &name) {
        st.doc.set("modified", Value::Str(defaults::now_str(ctx)?));
        st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    }
    if st.doc_before_save.is_none() && !st.meta().istable() {
        load_doc_before_save(ctx, st, false).await?;
    }
    run_method(ctx, st, Event::BeforeChange).await?;
    let Some(name) = name else {
        return Ok(());
    };
    if st.meta().issingle() {
        // STUB S-DOC-12: `db_set` pada Single (`frappe.db.set_single_value`), hanya dari controller.
        return Err(FrappeError::not_implemented(format!(
            "db_set Single {doctype}"
        )));
    }
    let mut sets: Vec<(String, Value)> = values
        .iter()
        .map(|(f, v)| ((*f).to_owned(), single::single_value(v)))
        .map(|(f, v)| v.map(|v| (f, v)))
        .collect::<FrappeResult<_>>()?;
    if opts.update_modified {
        let get = |f: &str| st.doc.get(f).cloned().unwrap_or(Value::Null);
        sets.push(("modified".into(), get("modified")));
        sets.push(("modified_by".into(), get("modified_by")));
    }
    let assignments: Vec<String> = sets
        .iter()
        .map(|(f, _)| format!("{}=?", karat_db::quote_ident(f)))
        .collect();
    let sql = format!(
        "UPDATE {} SET {} WHERE `name`=?",
        karat_db::quote_ident(&karat_db::table_name(&doctype)),
        assignments.join(", ")
    );
    let mut params: Vec<Value> = sets.into_iter().map(|(_, v)| v).collect();
    params.push(Value::Str(name));
    karat_db::execute(&mut ctx.db, &sql, &params).await?;
    run_method(ctx, st, Event::OnChange).await?;
    if opts.notify {
        notify_update(ctx, st);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(t: &str, v: Json) -> Result<String, (ExcType, String)> {
        let Json::Object(m) = v else { panic!() };
        py_format_kwargs(t, &m).map_err(|e| (e.exc, e.message.clone()))
    }

    #[test]
    fn format_kwargs_python() {
        let v = json!({"title": "A", "qty": 3, "rate": 1.0, "status": "", "flag": true});
        assert_eq!(fmt("{title}-{qty}", v.clone()), Ok("A-3".into()));
        assert_eq!(
            fmt("{rate}|{status}|{flag}", v.clone()),
            Ok("1.0||True".into())
        );
        assert_eq!(fmt("{{x}} {title!r}", v.clone()), Ok("{x} 'A'".into()));
        assert_eq!(
            fmt("{nope}", v.clone()),
            Err((ExcType::KeyError, "'nope'".into()))
        );
        assert_eq!(
            fmt("{}", v.clone()).map_err(|e| e.0),
            Err(ExcType::IndexError)
        );
        assert_eq!(
            fmt("a}b", v.clone()),
            Err((
                ExcType::ValueError,
                "Single '}' encountered in format string".into()
            ))
        );
        assert_eq!(
            fmt("{title:>5}", v).map_err(|e| e.0),
            Err(ExcType::NotImplementedError)
        );
    }

    #[test]
    fn db_set_opts_default() {
        let o = DbSetOpts::default();
        assert!(o.update_modified && !o.notify);
    }
}
