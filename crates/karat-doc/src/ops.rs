//! Document operations for the write API (M3 S13, `docs/m3/interfaces.md` section 9 `ops`):
//!
//! - [`new_doc_with`]: `frappe.new_doc(doctype, **kwargs)` (`model/document.py:new_doc`,
//!   `model/create_new.py:get_new_doc`), with the kwargs `parent_doc`, `parentfield`, `as_dict` that it swallows;
//! - [`get_doc_for_update`]: `frappe.get_doc(doctype, name, for_update=True)`;
//! - `DocState::update`: `Document.update(d)`;
//! - [`run_whitelisted`] / [`run_method_on`]: `Document.run_method(method, **kwargs)` for the whitelisted `Document`
//!   methods (`submit`, `cancel`, `discard`, `add_comment`) and the whitelisted methods of ported controllers,
//!   used by `execute_doc_method` and `run_doc_method` (signature: [`method_params`], G3-fix-u K-M5-45 a);
//! - [`check_if_latest`]: the explicit `doc.check_if_latest()` of `run_doc_method`.

use crate::{DocState, defaults, lifecycle, load, pyval, shadow};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// Result of `frappe.new_doc(...)`. The shape of the variants follows the contract in `interfaces.md` section 9 (a
/// single-use value that the caller takes apart at once, so the variant size does not matter).
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum NewDoc {
    /// A new `Document` (template + kwargs).
    Doc(DocState),
    /// Truthy `as_dict`: `get_new_doc` returns a `frappe._dict`, not a `Document`. Any attribute the caller reads
    /// (e.g. `.insert`) is `_dict.get(name)`; see [`not_callable`].
    AsDict,
}

/// `TypeError: '<type>' object is not callable` for `frappe._dict(...).<attr>()` (`_dict.__getattr__ = dict.get`):
/// `value` = the content of the kwargs key with the name of that attribute (None when absent).
pub fn not_callable(value: Option<&Json>) -> FrappeError {
    let t = value.map_or("NoneType", karat_db::query::py::type_name);
    FrappeError::new(ExcType::TypeError, format!("'{t}' object is not callable"))
}

/// The `ImportError` of `get_controller(doctype)` for a DocType that does not exist
/// (`load_doctype_module(doctype, "Core")`).
async fn import_error(ctx: &mut Ctx, doctype: &str) -> FrappeError {
    match karat_meta::modules::doctype_package(ctx, "Core", doctype).await {
        Ok(Some(package)) => FrappeError::new(
            ExcType::ImportError,
            format!(
                "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
            ),
        ),
        Ok(None) => FrappeError::not_implemented(format!(
            "module of DocType {doctype:?} outside the request pipeline"
        )),
        Err(e) => e.into(),
    }
}

/// `frappe.get_meta(doctype)` on the `get_doc`/`new_doc` path: upstream runs `get_controller` first, so a
/// DocType that does not exist becomes an `ImportError`, not a `DoesNotExistError`.
async fn meta_or_import_error(
    ctx: &mut Ctx,
    doctype: &str,
) -> FrappeResult<std::sync::Arc<karat_core::DocMeta>> {
    match karat_meta::get_meta(ctx, doctype).await {
        Ok(m) => Ok(m),
        Err(e) => {
            let e: FrappeError = e.into();
            if e.exc.is_a(ExcType::DoesNotExistError) {
                return Err(import_error(ctx, doctype).await);
            }
            Err(e)
        }
    }
}

/// `frappe.new_doc(doctype, *, parent_doc=None, parentfield=None, as_dict=False, **kwargs)` with `data` as the
/// kwargs (`create_doc` v1/v2: the caller has already popped `doctype`).
///
/// `get_new_doc`: the template (`make_new_doc`, `ImportError` for an unknown DocType), then
/// `set_dynamic_default_values(doc, parent_doc, parentfield)`. A `parent_doc` from the body is always a JSON object,
/// not a `Document`: when truthy, `parent_doc.get(<ref>)` (a field with a `:DocType` default) or `parent_doc.name`
/// fails with `AttributeError` (a dict has `get`, so the lookup of its dynamic default still runs first). A truthy
/// `parentfield` goes into the template. Truthy `as_dict` -> [`NewDoc::AsDict`]. Otherwise
/// `frappe.get_doc(template).update(kwargs)`.
pub async fn new_doc_with(
    ctx: &mut Ctx,
    doctype: &str,
    mut data: Map<String, Json>,
) -> FrappeResult<NewDoc> {
    let parent_doc = data.shift_remove("parent_doc");
    let parentfield = data.shift_remove("parentfield");
    let as_dict = data.shift_remove("as_dict");
    let meta = meta_or_import_error(ctx, doctype).await?;
    let mut template = defaults::new_doc_template(ctx, &meta).await?;
    if let Some(parent) = parent_doc.filter(karat_core::pystr::truthy) {
        let dynamic = meta.fields.iter().any(|df| {
            df.get_str("default")
                .is_some_and(|d| d.starts_with(':') && df.fieldname().is_some())
        });
        let t = karat_db::query::py::type_name(&parent);
        if let Json::Object(fields) = &parent {
            if dynamic {
                // `parent_doc.get(ref_fieldname)`, then `frappe.db.get_value(...)` for every `:DocType` default.
                let mut p = Document::new(t);
                for (k, v) in fields {
                    p.set(k.clone(), pyval::from_json(v));
                }
                defaults::new_doc_template_for(ctx, &meta, Some(&p), None).await?;
            }
        } else if dynamic {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{t}' object has no attribute 'get'"),
            ));
        }
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{t}' object has no attribute 'name'"),
        ));
    }
    if let Some(pf) = parentfield.filter(karat_core::pystr::truthy) {
        template.insert("parentfield".into(), pyval::from_json(&pf));
    }
    if as_dict.as_ref().is_some_and(karat_core::pystr::truthy) {
        return Ok(NewDoc::AsDict);
    }
    let mut st = DocState::from_values(ctx, doctype, template).await?;
    st.update(ctx, &data).await?;
    Ok(NewDoc::Doc(st))
}

/// `frappe.get_doc(doctype, name, for_update=True)`: `get_controller` (`ImportError` for an unknown DocType),
/// then `load_from_db` with `FOR UPDATE` (parent and children). Not found -> `DoesNotExistError`
/// "`{doctype} {name} not found`" with `doctype`.
///
/// Single: a requested str/int name is kept as in `rest::get_doc` (review G2 B-2, G3 write verification):
/// `Document.__init__` sets `self.name = args[1]`, the Single `load_from_db` only overwrites keys present in
/// tabSingles, then `update_single` (`model/document.py` 1020-1035) writes that `name` to tabSingles. Oracle:
/// `PUT /api/resource/KT Single V4/x` stores the row `name` = `x`. For a Single, a name of another type stays the
/// DocType name.
pub async fn get_doc_for_update(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
) -> FrappeResult<DocState> {
    let meta = meta_or_import_error(ctx, doctype).await?;
    let key = match name {
        Json::String(s) => Value::from(s.as_str()),
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        _ if meta.issingle() => Value::from(doctype),
        other => {
            // STUB S-HTTP-21: `frappe.get_doc(doctype, name, for_update=True)` with a name that is not str/int (an edge
            // of FR-API-1; the REST path always gives a str from the path).
            return Err(FrappeError::not_implemented(format!(
                "get_doc for_update with a name of type {}",
                karat_db::query::py::type_name(other)
            )));
        }
    };
    match load::get_doc_by(ctx, doctype, &key, true).await? {
        Some(loaded) => Ok(DocState::from_loaded(loaded.doc, loaded.metas)),
        None => {
            let shown = match name {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            };
            Err(load::not_found(ctx, doctype, &shown))
        }
    }
}

impl DocState {
    /// `Document.update(d)` (`model/document.py` 2373–2398): keys outside `RESERVED_KEYWORDS` go into `__dict__` (JSON
    /// values become Python objects, [`pyval::from_json`]); a Table field that is mentioned gets its rows replaced.
    pub async fn update(&mut self, _ctx: &mut Ctx, data: &Map<String, Json>) -> FrappeResult<()> {
        let values = data
            .iter()
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        shadow::note_table_rows(self, data);
        crate::child::update_values(&mut self.doc, &self.metas, values)
    }

    /// The document receives client keys through [`DocState::update`] and then `insert()` (`direct_insert`, REST
    /// `create_doc`) or `save()`: keys that shadow a `Document` method are checked in the order of the `savedocs` path
    /// ([`shadow`]). A direct `insert()` never calls `save`/`_save`, so those two keys are dropped from the document
    /// (not visible in the DB or in `as_dict`).
    pub fn mark_client_keys(&mut self, direct_insert: bool) {
        self.from_client = true;
        if direct_insert {
            self.doc.fields.shift_remove("save");
            self.doc.fields.shift_remove("_save");
            // `frappe.new_doc(doctype, **data)`: the construction methods were already called before the client keys
            // are set (review finding L1a-41).
            self.shadow_path = Some(shadow::Path::RestCreate);
        } else {
            // `get_doc` from the DB, then `update(data)` and `save()`.
            self.shadow_path = Some(shadow::Path::LoadedUpdate);
        }
    }
}

/// Result of `doc.run_method(method, ...)` for a whitelisted `Document` method.
#[derive(Debug, Clone, PartialEq)]
pub enum RunResult {
    /// `None` (e.g. `discard`).
    None,
    /// The document itself (`submit`/`cancel` return `self.save()`): serialised by the caller when the response
    /// is built (v1 `as_dict(no_nulls=True)`).
    SelfDoc,
    /// Any other value (composed by `add_to_return_value` of the hooks).
    Value(Json),
}

/// `Document.run_method(method, **kwargs)` (`model/document.py` 1562–1584) for the whitelisted `Document` methods
/// that are ported: `submit`, `cancel` (return `self`), `discard` (`None`), and the whitelisted methods
/// of ported controller classes (`DocController::methods`, e.g. `File.optimize_file`).
///
/// - argument binding first ([`run_method_binding_error`]): the kwargs `self`/`method` clash with the positional
///   parameters of `run_method`;
/// - `method` starts with `_` -> `Exception`;
/// - other kwargs keys are rejected by a method without parameters
///   (`Document.submit() got an unexpected keyword argument ...`); a method with parameters ([`method_params`]:
///   `Role.replicate_role`, `Document.add_comment`) receives the kwargs and checks the types itself (whitelist
///   `validate_argument_types`), then the CPython binding (G3-fix-u, K-M5-45 a);
/// - `Document.hook`: `doc_events[doctype][method]` + `doc_events["*"][method]`, then `run_notifications`,
///   `run_webhooks`, `run_server_script_for_doc_event`, `run_automations` (for a method name that is not an event only
///   a `Method` Notification can be active: the active configuration guard, as in `dispatch::run_method`).
pub async fn run_method_on(
    ctx: &mut Ctx,
    st: &mut DocState,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<RunResult> {
    if let Some(err) = run_method_binding_error(&kwargs) {
        return Err(err);
    }
    if method.starts_with('_') {
        return Err(FrappeError::new(
            ExcType::Exception,
            "Run method is for hooks, avoid usage on internal methods",
        ));
    }
    // Whitelisted methods of ported controller classes (`DocController::methods`, e.g. `File.optimize_file`, review
    // G4 A-1); the controller class overrides `Document` in the MRO.
    let controller_method = controller_method(st, method);
    if controller_method.is_none()
        && !matches!(method, "submit" | "cancel" | "discard" | "add_comment")
    {
        // STUB S-HTTP-21: other whitelisted `Document` methods (`rename` M7) and the methods of controllers that are
        // not ported yet (M6) do not run yet.
        return Err(FrappeError::not_implemented(format!(
            "run_method {}.{method}",
            st.doc.doctype
        )));
    }
    let Some(params) = doc_method_params(st, method) else {
        // STUB S-HTTP-21: a method of a ported controller without a signature line in `method_params`.
        return Err(FrappeError::not_implemented(format!(
            "run_method {}.{method} (signature)",
            st.doc.doctype
        )));
    };
    if params.is_empty()
        && let Some(key) = kwargs.keys().next()
    {
        let class = if controller_method.is_some() {
            st.doc.doctype.replace([' ', '-'], "")
        } else {
            "Document".to_owned()
        };
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("{class}.{method}() got an unexpected keyword argument '{key}'"),
        ));
    }
    // `Document.hook(fn)`: the `doc_events` handlers for this method name run after the method.
    let doctype = st.doc.doctype.clone();
    let hooks = crate::guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let handler = [doctype.as_str(), "*"].iter().find_map(|key| {
        doc_events
            .and_then(|d| d.get(*key))
            .and_then(|m| m.get(method))
            .filter(|h| karat_core::pystr::truthy(h))
            .cloned()
    });
    if let Some(h) = handler {
        // STUB S-HTTP-21: `doc_events` handlers for the name of a whitelisted method (`submit`/`cancel`/`discard`);
        // upstream runs them after the method (the result is merged by `add_to_return_value`).
        return Err(FrappeError::not_implemented(format!(
            "doc_events {doctype}.{method}: {h}"
        )));
    }
    let out = match (controller_method, method) {
        (Some(f), _) => match f(ctx, st, kwargs).await? {
            Some(v) => RunResult::Value(v),
            None => RunResult::None,
        },
        (None, "add_comment") => RunResult::Value(add_comment_method(ctx, st, &kwargs).await?),
        (None, "submit") => {
            lifecycle::submit(ctx, st).await?;
            RunResult::SelfDoc
        }
        (None, "cancel") => {
            lifecycle::cancel(ctx, st).await?;
            RunResult::SelfDoc
        }
        (None, _) => {
            // `discard`: `check_if_locked()`, `set_user_and_timestamp()` before the first check that can fail.
            shadow::reach(st, "get_all_children")?;
            lifecycle::discard(ctx, st).await?;
            RunResult::None
        }
    };
    shadow::reach(st, "run_notifications")?;
    // `run_notifications(method)`: a `Method` Notification can match; webhooks, Server Scripts, and automations only
    // for event names.
    let config = crate::guard::active_config(ctx, &doctype).await?;
    if config.has(crate::guard::Source::Notification) {
        return Err(crate::guard::config_not_implemented(
            &doctype,
            crate::guard::Source::Notification,
        ));
    }
    Ok(out)
}

/// The ported controller for this document.
fn ported(st: &DocState) -> Option<std::sync::Arc<dyn crate::controller::DocController>> {
    match crate::controller::registry().status(st.meta()) {
        crate::controller::Status::Ported(c) => Some(c),
        _ => None,
    }
}

/// Whitelisted method of a ported controller class for `method` (`DocController::methods`; the controller class
/// overrides `Document` in the MRO).
fn controller_method(st: &DocState, method: &str) -> Option<crate::controller::DocMethod> {
    ported(st)?
        .methods()
        .iter()
        .find(|(n, _)| *n == method)
        .map(|(_, f)| *f)
}

/// Whether [`run_method_on`] runs a `method` that belongs to the controller class, not to `Document`.
pub(crate) fn is_controller_method(st: &DocState, method: &str) -> bool {
    controller_method(st, method).is_some()
}

/// Signature of the method that [`run_method_on`] will run on `st` (`inspect.signature(method_obj)` in
/// `handler.py:run_doc_method`): `DocController::method_params` (Rust apps), then [`method_params`]. `None` = Karat
/// does not run it yet, D-4 in [`run_method_on`].
pub fn doc_method_params(st: &DocState, method: &str) -> Option<&'static [&'static str]> {
    let controller = controller_method(st, method).is_some();
    if controller && let Some(params) = ported(st).and_then(|c| c.method_params(method)) {
        return Some(params);
    }
    method_params(&st.doc.doctype, method, controller)
}

/// Parameters of a whitelisted method except `self` (upstream `inspect.signature`, declaration order), for the methods
/// of ported controllers (`DocController::methods`) and the `Document` methods run by [`run_method_on`]. Used by
/// `handler.py:run_doc_method` (v1: no parameters -> `run_method(method)`, a parameter `args` or an `args` that is not
/// a dict -> one positional argument, otherwise `**args`) and `api/v2.py:get_newargs` (keys that are not parameters are
/// dropped). `None` = the signature is not recorded yet (fail-closed D-4 S-HTTP-21 a).
pub fn method_params(
    doctype: &str,
    method: &str,
    controller: bool,
) -> Option<&'static [&'static str]> {
    if !controller {
        // `model/document.py`: `submit`/`cancel`/`discard(self)` (1665-1679), `add_comment` (2065-2072).
        return match method {
            "submit" | "cancel" | "discard" => Some(&[]),
            "add_comment" => Some(&["comment_type", "text", "comment_email", "comment_by"]),
            _ => None,
        };
    }
    match (doctype, method) {
        // `role.py:Role.replicate_role(self, cur_role: str, new_role: str)` (91-92).
        ("Role", "replicate_role") => Some(&["cur_role", "new_role"]),
        // `user.py:populate_role_profile_roles(self)`, `file.py:optimize_file(self)`,
        // `submission_queue.py:unlock_doc(self)`, the methods of `customize_form.py` (all of them only `self`).
        ("User", "populate_role_profile_roles")
        | ("File", "optimize_file")
        | ("Submission Queue", "unlock_doc")
        | ("Module Onboarding", "reset_progress")
        | (
            "Customize Form",
            "fetch_to_customize" | "save_customization" | "reset_to_defaults" | "reset_layout"
            | "trim_table",
        ) => Some(&[]),
        _ => None,
    }
}

/// DEV-58 PermissionError message for a `comment_type` other than "Comment" from a caller other than Administrator.
pub fn add_comment_type_denied(comment_type: &str) -> String {
    format!("Not permitted to add a comment of type {comment_type}")
}

/// DEV-58 (K-M5-71, U5 K12; review G4 G4B-4), fail-safe: `Document.add_comment` through a whitelisted door
/// (`run_doc_method` v1/v2, REST `execute_doc_method` v1/v2; all of them through [`run_method_on`]) for a caller other
/// than Administrator rejects a `comment_type` other than "Comment" (PermissionError before anything is written) and
/// forces `comment_email` = the session user and `comment_by` = `get_fullname()` of the session user, like
/// `frappe/desk/form/utils.py:add_comment` (27-50). Upstream `model/document.py:Document.add_comment` (2066-2087) takes
/// the three values from the client with `ignore_permissions`, and read permission is enough for
/// `handler.py:run_doc_method`, so a reader of the document can write a Comment in the name of another user.
/// Administrator keeps parity (the client's values).
async fn add_comment_author(
    ctx: &mut Ctx,
    comment_type: &str,
    comment_email: Option<&str>,
    comment_by: Option<&str>,
) -> FrappeResult<(Option<String>, Option<String>)> {
    if ctx.user == "Administrator" {
        return Ok((
            comment_email.map(str::to_owned),
            comment_by.map(str::to_owned),
        ));
    }
    if comment_type != "Comment" {
        return Err(ctx.throw(
            ExcType::PermissionError,
            add_comment_type_denied(comment_type),
        ));
    }
    let user = ctx.user.clone();
    let full_name = karat_auth::feed::get_fullname(ctx, &user).await?;
    Ok((Some(user), Some(full_name)))
}

/// `Document.add_comment(self, comment_type: str = "Comment", text: str | None = None, comment_email: str | None =
/// None, comment_by: str | None = None)` (`model/document.py` 2065-2087) through `run_method`: the whitelist
/// `validate_argument_types` first (annotation order), then the CPython binding, then a Comment insert with
/// `ignore_permissions` (the result is the `Document` Comment, serialised by `json_handler` with
/// `as_dict(no_nulls=True)`).
async fn add_comment_method(
    ctx: &mut Ctx,
    st: &mut DocState,
    kwargs: &Map<String, Json>,
) -> FrappeResult<Json> {
    const PARAMS: [&str; 4] = ["comment_type", "text", "comment_email", "comment_by"];
    if let Some(v) = kwargs.get("comment_type")
        && !v.is_string()
    {
        return Err(FrappeError::new(
            ExcType::FrappeTypeError,
            format!(
                "Argument 'comment_type' in 'frappe.model.document.Document.add_comment' should be of type 'str' but \
                 got '{}' instead.",
                karat_db::query::py::type_name(v)
            ),
        ));
    }
    // `text`/`comment_email`/`comment_by: str | None = None`: the union type `Union[str | None, NoneType]`, its
    // `qualified_name` = `str | None` (module `typing`, observed in the oracle image v16.63.1, Python 3.14).
    for k in &PARAMS[1..] {
        if let Some(v) = kwargs.get(*k)
            && !(v.is_string() || v.is_null())
        {
            return Err(FrappeError::new(
                ExcType::FrappeTypeError,
                format!(
                    "Argument '{k}' in 'frappe.model.document.Document.add_comment' should be of type 'str | None' \
                     but got '{}' instead.",
                    karat_db::query::py::type_name(v)
                ),
            ));
        }
    }
    if let Some(key) = kwargs.keys().find(|k| !PARAMS.contains(&k.as_str())) {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("Document.add_comment() got an unexpected keyword argument '{key}'"),
        ));
    }
    let text_of = |k: &str| kwargs.get(k).and_then(Json::as_str);
    let comment_type = text_of("comment_type").unwrap_or("Comment");
    let (comment_email, comment_by) = add_comment_author(
        ctx,
        comment_type,
        text_of("comment_email"),
        text_of("comment_by"),
    )
    .await?;
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doctype = st.doc.doctype.clone();
    let comment = crate::comment::add_comment(
        ctx,
        &doctype,
        &name,
        comment_type,
        text_of("text"),
        comment_email.as_deref(),
        comment_by.as_deref(),
    )
    .await?;
    Ok(Json::Object(crate::as_dict(
        &comment.doc,
        &comment.metas,
        crate::AsDict { no_nulls: true },
    )?))
}

/// CPython argument binding for `doc.run_method(method, **kwargs)` (signature `model/document.py:
/// Document.run_method(self, method, *args, **kwargs)`, review finding L3-05): `self` and `method` are already filled
/// by position, so the **first** kwargs key, in their order, that equals one of them becomes
/// `TypeError: Document.run_method() got multiple values for argument '<key>'` before the method body runs. Other
/// keys (including earlier ones) go into `**kwargs` and are not reported here.
pub fn run_method_binding_error(kwargs: &Map<String, Json>) -> Option<FrappeError> {
    let key = kwargs
        .keys()
        .find(|k| matches!(k.as_str(), "self" | "method"))?;
    Some(FrappeError::new(
        ExcType::TypeError,
        format!("Document.run_method() got multiple values for argument '{key}'"),
    ))
}

/// Contract of `interfaces.md` section 9: [`run_method_on`], with the document itself serialised by
/// `as_dict(no_nulls=True)` (the `frappe.response` shape for a `Document`).
pub async fn run_whitelisted(
    ctx: &mut Ctx,
    st: &mut DocState,
    method: &str,
    kwargs: Map<String, Json>,
) -> FrappeResult<Option<Json>> {
    Ok(match run_method_on(ctx, st, method, kwargs).await? {
        RunResult::None => None,
        RunResult::Value(v) => Some(v),
        RunResult::SelfDoc => Some(Json::Object(crate::as_dict(
            &st.doc,
            &st.metas,
            crate::AsDict { no_nulls: true },
        )?)),
    })
}

/// `doc.check_if_latest()` as called directly by `handler.py:run_doc_method` and `api/v2.py:run_doc_method`
/// (`document.py` 1361–1392) before the method runs: `load_doc_before_save(raise_exception=True)`, `_action`
/// defaults to `save`, the DB `modified` is compared with `_original_modified`, then `check_docstatus_transition`. One
/// implementation shared with the save path (`lifecycle.rs:check_if_latest`, K22).
pub async fn check_if_latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    lifecycle::check_if_latest(ctx, st).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binding(kwargs: Json) -> Option<String> {
        let Json::Object(map) = kwargs else {
            panic!("not an object");
        };
        run_method_binding_error(&map).map(|e| {
            assert_eq!(e.exc, ExcType::TypeError);
            e.message
        })
    }

    #[test]
    fn run_method_binding_first_clashing_key() {
        let msg = |k: &str| format!("Document.run_method() got multiple values for argument '{k}'");
        assert_eq!(binding(json!({})), None);
        assert_eq!(binding(json!({"x": 1, "y": 2})), None);
        assert_eq!(binding(json!({"self": 1})), Some(msg("self")));
        assert_eq!(binding(json!({"x": 1, "self": 1})), Some(msg("self")));
        assert_eq!(
            binding(json!({"method": 2, "self": 1})),
            Some(msg("method"))
        );
        assert_eq!(binding(json!({"self": 1, "method": 2})), Some(msg("self")));
        assert_eq!(binding(json!({"y": 0, "method": "x"})), Some(msg("method")));
    }

    #[test]
    fn not_callable_messages() {
        assert_eq!(
            not_callable(None).message,
            "'NoneType' object is not callable"
        );
        assert_eq!(
            not_callable(Some(&json!("x"))).message,
            "'str' object is not callable"
        );
        assert_eq!(
            not_callable(Some(&json!(1.5))).message,
            "'float' object is not callable"
        );
        assert_eq!(not_callable(Some(&json!(null))).exc, ExcType::TypeError);
    }
}
