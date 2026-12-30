//! Onboarding in `get_desktop_page` (M5 S10, S-DESK-05 c; FR-DESK-2, docs/m4/boot.md section 7): the `onboarding`
//! blocks of a workspace become `{"label", "title", "items"}` per unfinished Module Onboarding, and an onboarding
//! whose mandatory steps are all done is marked complete through the `mark_as_completed` job after commit.
//!
//! Upstream:
//! - `desk/desktop.py:Workspace.get_onboarding_doc` and `get_onboardings` (without `handle_not_exist`:
//!   DoesNotExistError reaches `get_desktop_page`, which writes the Error Log "Workspace Missing" and then returns
//!   `{}`; mapped in [`super::desktop_page`]);
//! - `desk/doctype/module_onboarding/module_onboarding.py:ModuleOnboarding.get_allowed_roles`,
//!   `required_steps_done`, `check_completion` (`frappe.enqueue(self.mark_as_completed,
//!   enqueue_after_commit=True)`), `mark_as_completed`, `capture_onboarding_completed`;
//! - `desk/doctype/onboarding_step/onboarding_step.py:OnboardingStep.is_done`, `is_work_done`,
//!   `is_onboarding_done`, `get_record_filters`, `get_step_details`, `can_import`;
//! - the widget buttons (M6 S34, K-M6-115): `onboarding_step.py:get_onboarding_steps` and `throw_if_unfinished`,
//!   `desktop.py:update_onboarding_step`, `module_onboarding.py:can_update_step` and `update_completion`.
//!
//! The job: upstream pickles the document (bound method), so the worker saves the state at enqueue time with
//! `is_complete = True`. Karat carries `name` and `modified` at enqueue time; the handler loads the document again
//! and sets that `modified`, so `check_if_latest` rejects a document that changed in between, as upstream
//! (TimestampMismatchError). `is_complete` is set to Python `True` (a [`Value::Json`] bool), so Version records
//! `["is_complete", 0, true]` like the oracle. The `on_update` controller: `karat_doc::module_onboarding`.

use super::workspaces::{json_truthy, py_str};
use karat_core::jobs::EnqueueRequest;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, py};
use karat_doc::{AsDict, DocState, Loaded, lifecycle};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `f"{method.__module__}.{method.__qualname__}"` for `self.mark_as_completed` (the job path and the Error Log
/// `method`).
pub const MARK_AS_COMPLETED: &str =
    "frappe.desk.doctype.module_onboarding.module_onboarding.ModuleOnboarding.mark_as_completed";

const MODULE_ONBOARDING: &str = "Module Onboarding";
const ONBOARDING_STEP: &str = "Onboarding Step";
/// `module_onboarding.py:IMPLICIT_ROLE` / `get_allowed_roles`.
const IMPLICIT_ROLE: &str = "System Manager";

fn truthy(doc: &Document, field: &str) -> bool {
    karat_core::meta::value_truthy(doc.get(field))
}

/// The value of a text field; `None` for None/missing.
fn text(doc: &Document, field: &str) -> Option<String> {
    match doc.get(field) {
        None | Some(Value::Null) => None,
        Some(v) => Some(py_str(v)),
    }
}

/// `_(text)`: identity (S-DESK-07). `None` stays None.
fn translate(doc: &Document, field: &str) -> Json {
    text(doc, field).map_or(Json::Null, Json::String)
}

fn action(doc: &Document) -> String {
    text(doc, "action").unwrap_or_default()
}

fn rows<'a>(doc: &'a Document, field: &str) -> &'a [Document] {
    doc.children.get(field).map_or(&[][..], Vec::as_slice)
}

/// `frappe.get_doc(doctype, name)`: DoesNotExistError (`not found` message in message_log) if it does not exist.
async fn load(ctx: &mut Ctx, doctype: &str, name: Option<&Value>) -> FrappeResult<Loaded> {
    let name = match name {
        Some(Value::Str(s)) => s.clone(),
        _ => {
            // STUB S-DESK-05: `step`/`module_onboarding` is not str (None from a row that was inserted directly):
            // `frappe.get_doc(doctype, None)` loads the Single with the name of that doctype.
            return Err(ctx.not_implemented(format!(
                "get_desktop_page onboarding: frappe.get_doc({doctype}, name is not a str)"
            )));
        }
    };
    match karat_doc::get_doc(ctx, doctype, &name, false).await? {
        Some(l) => Ok(l),
        None => Err(karat_doc::load::not_found(ctx, doctype, &name)),
    }
}

/// `frappe.db.exists(doctype, name)` for a str name.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let sql = format!("SELECT `name` FROM `tab{doctype}` WHERE `name` = ? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(!rows.is_empty())
}

/// `frappe.db.get_value(doctype, name, field)` for a str name; None if there is no row.
async fn get_value(ctx: &mut Ctx, doctype: &str, name: &str, field: &str) -> FrappeResult<Json> {
    let sql = format!("SELECT `{field}` FROM `tab{doctype}` WHERE `name` = ? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get(field))
        .map_or(Json::Null, Value::to_json))
}

/// `get_onboardings()`: for each block name, `get_onboarding_doc`, then `{"label", "title", "items"}`.
pub(super) async fn onboardings(ctx: &mut Ctx, names: &[String]) -> FrappeResult<Vec<Json>> {
    let mut out = Vec::new();
    for name in names {
        let Some(loaded) = onboarding_doc(ctx, name).await? else {
            continue;
        };
        let mut items = Vec::new();
        for row in rows(&loaded.doc, "steps") {
            let optional = truthy(row, "is_optional");
            items.push(step_details(ctx, row.get("step"), optional).await?);
        }
        out.push(json!({
            "label": name,
            "title": translate(&loaded.doc, "title"),
            "items": items,
        }));
    }
    Ok(out)
}

/// `Workspace.get_onboarding_doc(onboarding)`.
async fn onboarding_doc(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Loaded>> {
    if !ctx.system_settings.truthy("enable_onboarding") {
        return Ok(None);
    }
    // A block can outlive the onboarding it refers to: the block is hidden, not its workspace.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `is_complete` FROM `tabModule Onboarding` WHERE `name` = ? LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    let complete = match rows.first().and_then(|r| r.get("is_complete")) {
        None => true,
        Some(v) => karat_core::meta::value_truthy(Some(v)),
    };
    if complete {
        return Ok(None);
    }
    let loaded = load(ctx, MODULE_ONBOARDING, Some(&Value::from(name))).await?;
    let user = ctx.user.clone();
    let user_roles = karat_perm::get_roles(ctx, &user).await?;
    if !allowed_roles(&loaded.doc)
        .iter()
        .any(|r| user_roles.contains(r))
    {
        return Ok(None);
    }
    if check_completion(ctx, &loaded.doc).await? {
        return Ok(None);
    }
    Ok(Some(loaded))
}

/// `ModuleOnboarding.get_allowed_roles()`: `allow_roles` plus System Manager (a None role never matches).
fn allowed_roles(doc: &Document) -> Vec<String> {
    let mut roles: Vec<String> = rows(doc, "allow_roles")
        .iter()
        .filter_map(|r| match r.get("role") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    if !roles.iter().any(|r| r == IMPLICIT_ROLE) {
        roles.push(IMPLICIT_ROLE.to_owned());
    }
    roles
}

/// `ModuleOnboarding.check_completion()`: mandatory steps done -> `is_complete = True` (only in memory) and
/// `frappe.enqueue(self.mark_as_completed, enqueue_after_commit=True)` (queue `default`, dropped if the request
/// does not commit, e.g. GET).
async fn check_completion(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if truthy(doc, "is_complete") {
        return Ok(true);
    }
    if required_steps_done(ctx, doc).await? {
        let mut job = EnqueueRequest::new(MARK_AS_COMPLETED);
        job.enqueue_after_commit = true;
        job.kwargs.insert(
            "name".into(),
            Json::String(doc.name().unwrap_or_default().to_owned()),
        );
        job.kwargs.insert(
            "modified".into(),
            doc.get("modified").map_or(Json::Null, Value::to_json),
        );
        ctx.enqueue(job).await?;
        return Ok(true);
    }
    Ok(false)
}

/// `ModuleOnboarding.required_steps_done()`: `all(...)` over the steps that are not optional, stops at the first
/// step that is not done (the steps after it are not loaded).
async fn required_steps_done(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    for row in rows(doc, "steps") {
        if truthy(row, "is_optional") {
            continue;
        }
        let step = load(ctx, ONBOARDING_STEP, row.get("step")).await?;
        if !is_done(ctx, &step.doc).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `OnboardingStep.is_done()`: `is_complete or is_skipped or is_work_done()`.
async fn is_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<bool> {
    if truthy(step, "is_complete") || truthy(step, "is_skipped") {
        return Ok(true);
    }
    Ok(is_work_done(ctx, step).await? == Some(true))
}

/// `OnboardingStep.is_work_done()`; `None` = there is nothing to read.
async fn is_work_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    if action(step) == "Complete Onboarding" {
        return is_onboarding_done(ctx, step).await;
    }
    record_work_done(ctx, step).await
}

/// The `is_work_done` branches other than "Complete Onboarding" (never call `is_onboarding_done`).
async fn record_work_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    let Some(doctype) = text(step, "reference_document").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !exists(ctx, "DocType", &doctype).await? {
        return Ok(None);
    }
    // Administrator, Guest, and the setup wizard user always exist: a user being there does not mean the team was
    // invited.
    if doctype == "User" {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let act = action(step);
    if act == "Create Entry" && !meta.issingle() {
        let mut filters = record_filters(step, &meta)?;
        if meta.is_submittable() {
            filters.insert("docstatus".into(), json!(1));
        }
        let args = ExecuteArgs::new()
            .set("filters", Json::Object(filters))
            .set("fields", json!(["name"]))
            .set("limit", json!(1));
        let found = karat_db::query::run_list(&mut CtxEnv::new(ctx), &doctype, args).await?;
        return Ok(Some(!found.is_empty()));
    }
    let field = text(step, "field").filter(|s| !s.is_empty());
    if act == "Update Settings"
        && truthy(step, "validate_action")
        && let Some(field) = field
        && meta.issingle()
    {
        let mut log = Vec::new();
        let value = {
            let mut env = CtxEnv::new(ctx);
            karat_db::query::dbutil::get_single_value(&mut env, &doctype, &field, true, &mut log)
                .await
        };
        ctx.debug_log.extend(log);
        let value = value.map_err(FrappeError::from)?;
        let want = text(step, "value_to_validate").unwrap_or_default();
        if want == "%" {
            return Ok(Some(karat_core::meta::value_truthy(Some(&value))));
        }
        return Ok(Some(py_str(&value) == want));
    }
    Ok(None)
}

/// `OnboardingStep.is_onboarding_done()`: read one level deep; a "Complete Onboarding" step in the target
/// onboarding counts only if it is ticked or skipped, so two onboardings that refer to each other do not loop.
async fn is_onboarding_done(ctx: &mut Ctx, step: &Document) -> FrappeResult<Option<bool>> {
    let Some(target) = text(step, "module_onboarding").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !exists(ctx, MODULE_ONBOARDING, &target).await? {
        return Ok(None);
    }
    let onboarding = load(ctx, MODULE_ONBOARDING, Some(&Value::from(target.as_str()))).await?;
    if truthy(&onboarding.doc, "is_complete") {
        return Ok(Some(true));
    }
    for row in rows(&onboarding.doc, "steps") {
        if truthy(row, "is_optional") {
            continue;
        }
        let inner = load(ctx, ONBOARDING_STEP, row.get("step")).await?;
        let flags = truthy(&inner.doc, "is_complete") || truthy(&inner.doc, "is_skipped");
        let done = if action(&inner.doc) == "Complete Onboarding" {
            flags
        } else {
            flags || record_work_done(ctx, &inner.doc).await? == Some(true)
        };
        if !done {
            return Ok(Some(false));
        }
    }
    Ok(Some(true))
}

/// `OnboardingStep.get_record_filters(meta)`: `route_options` (JSON) with keys that are fields of the DocType and
/// str/int/float values (bool too: a subclass of int).
fn record_filters(
    step: &Document,
    meta: &karat_core::meta::DocMeta,
) -> FrappeResult<Map<String, Json>> {
    let Some(raw) = text(step, "route_options").filter(|s| !s.is_empty()) else {
        return Ok(Map::new());
    };
    let Json::Object(options) = karat_core::json::parse_json(&Json::String(raw))? else {
        return Ok(Map::new());
    };
    Ok(options
        .into_iter()
        .filter(|(k, v)| {
            meta.has_field(k) && matches!(v, Json::String(_) | Json::Number(_) | Json::Bool(_))
        })
        .collect())
}

/// `get_step_details(name, is_optional)`.
async fn step_details(ctx: &mut Ctx, name: Option<&Value>, optional: bool) -> FrappeResult<Json> {
    let loaded = load(ctx, ONBOARDING_STEP, name).await?;
    let doc = &loaded.doc;
    let mut step = karat_doc::as_dict(doc, &loaded.metas, AsDict { no_nulls: false })?;
    step.insert("is_optional".into(), json!(i64::from(optional)));
    let title = translate(doc, "title");
    step.insert("label".into(), title.clone());
    step.insert("title".into(), title);
    for field in ["description", "action_label"] {
        let v = if truthy(doc, field) {
            translate(doc, field)
        } else {
            Json::Null
        };
        step.insert(field.into(), v);
    }
    let complete = truthy(doc, "is_complete") || is_work_done(ctx, doc).await? == Some(true);
    step.insert("is_complete".into(), json!(i64::from(complete)));
    match action(doc).as_str() {
        "Create Entry" => {
            let doctype = text(doc, "reference_document").unwrap_or_default();
            let is_submittable = get_value(ctx, "DocType", &doctype, "is_submittable").await?;
            if is_submittable.is_null() {
                // STUB S-DESK-05: a "Create Entry" step without an existing DocType (`get_value` None, then
                // `can_import` -> `frappe.get_meta` of a DocType that does not exist).
                return Err(ctx.not_implemented(format!(
                    "get_step_details Create Entry with a reference_document {doctype:?} that does not exist"
                )));
            }
            let import = can_import(ctx, &doctype, &is_submittable).await?;
            step.insert("is_submittable".into(), is_submittable);
            step.insert("can_import".into(), Json::Bool(import));
        }
        "Complete Onboarding" => {
            // The widget opens this module and shows its icon.
            let module = match text(doc, "module_onboarding") {
                Some(target) => get_value(ctx, MODULE_ONBOARDING, &target, "module").await?,
                None => Json::Null,
            };
            step.insert("module".into(), module);
        }
        _ => {}
    }
    Ok(Json::Object(step))
}

/// `can_import(doctype, is_submittable)`: not submittable, `allow_import`, and `frappe.has_permission(doctype,
/// "import")` (without a log).
async fn can_import(ctx: &mut Ctx, doctype: &str, is_submittable: &Json) -> FrappeResult<bool> {
    if json_truthy(Some(is_submittable)) {
        return Ok(false);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.truthy("allow_import") {
        return Ok(false);
    }
    karat_perm::has_permission(ctx, HasPerm::new(doctype, "import").quiet()).await
}

/// `utils/telemetry/pulse/client.py:is_enabled` (read by `capture_onboarding_completed`).
fn pulse_enabled(ctx: &Ctx) -> bool {
    let conf = &ctx.site.config;
    conf.truthy("pulse_api_key")
        && (conf.truthy("pulse_force_enabled")
            || (!conf.truthy("developer_mode") && ctx.system_settings.truthy("enable_telemetry")))
}

/// `telemetry.capture(...)` has no effect while Pulse is off. If it is on, `what` is rejected before anything is
/// written.
pub(super) fn refuse_pulse(ctx: &mut Ctx, what: &str) -> FrappeResult<()> {
    if pulse_enabled(ctx) {
        // STUB S-DESK-05: Pulse telemetry of onboarding steps and tours.
        return Err(ctx.not_implemented(format!("{what} capture (Pulse)")));
    }
    Ok(())
}

/// The Module Onboardings that contain the step `step`, in the default order of `frappe.get_all` (newest first).
/// [`update_completion`] depends on that order when one onboarding waits for another.
async fn onboardings_of(ctx: &mut Ctx, step: &str) -> FrappeResult<Vec<Value>> {
    let query = ExecuteArgs::new().set("fields", json!(["parent"])).set(
        "filters",
        json!({"parenttype": MODULE_ONBOARDING, "step": step}),
    );
    let mut env = CtxEnv::new(ctx);
    let rows = karat_db::query::run_list(&mut env, "Onboarding Step Map", query).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("parent").cloned())
        .collect())
}

/// `can_update_step(step)`: the session user has a role of one of the onboardings that contain the step. A step
/// outside every onboarding may not be marked by anyone.
async fn can_update_step(ctx: &mut Ctx, step: &str) -> FrappeResult<bool> {
    let onboardings = onboardings_of(ctx, step).await?;
    if onboardings.is_empty() {
        return Ok(false);
    }
    let roles = karat_perm::roles::session_roles(ctx).await?;
    if roles.iter().any(|r| r == IMPLICIT_ROLE) {
        return Ok(true);
    }
    let marks = vec!["?"; onboardings.len()].join(", ");
    let sql = format!(
        "SELECT `role` FROM `tabOnboarding Permission` \
         WHERE `parenttype` = 'Module Onboarding' AND `parent` IN ({marks})"
    );
    let allowed = karat_db::sql(&mut ctx.db, &sql, &onboardings).await?;
    Ok(allowed
        .iter()
        .filter_map(|r| r.get("role").and_then(Value::as_str))
        .any(|role| roles.iter().any(|r| r == role)))
}

async fn check_step(ctx: &mut Ctx, step: &str, message: &str) -> FrappeResult<()> {
    if can_update_step(ctx, step).await? {
        return Ok(());
    }
    Err(ctx.throw(ExcType::PermissionError, message))
}

/// `OnboardingStep.throw_if_unfinished()`: a step whose work reads as unfinished cannot be ticked.
async fn throw_if_unfinished(ctx: &mut Ctx, step: &Document) -> FrappeResult<()> {
    if is_work_done(ctx, step).await? != Some(false) {
        return Ok(());
    }
    let act = action(step);
    let message = if act == "Complete Onboarding" {
        let target = text(step, "module_onboarding").unwrap_or_default();
        let title = get_value(ctx, MODULE_ONBOARDING, &target, "title").await?;
        format!("Finish {} to finish this step.", py::str_of(&title))
    } else {
        let doctype = text(step, "reference_document").unwrap_or_default();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if act == "Update Settings" {
            let field = text(step, "field").unwrap_or_default();
            let label = karat_doc::validate::get_label(&meta, &field);
            format!("Set {label} in {doctype} to finish this step.")
        } else if meta.is_submittable() {
            format!("Submit a {doctype} to finish this step.")
        } else {
            format!("Create a {doctype} to finish this step.")
        }
    };
    Err(ctx.throw(ExcType::ValidationError, message))
}

/// `update_completion(step)`: the completion status of every onboarding that contains the step is computed again,
/// without `on_update`.
async fn update_completion(ctx: &mut Ctx, step: &str) -> FrappeResult<()> {
    for name in onboardings_of(ctx, step).await? {
        let loaded = load(ctx, MODULE_ONBOARDING, Some(&name)).await?;
        let done = required_steps_done(ctx, &loaded.doc).await?;
        if truthy(&loaded.doc, "is_complete") != done {
            let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
            let values = [("is_complete", Value::Int(i64::from(done)))];
            lifecycle::db_set(ctx, &mut st, &values, lifecycle::DbSetOpts::default()).await?;
        }
    }
    Ok(())
}

/// `desktop.py:update_onboarding_step(name, field, value)`: fields other than `is_skipped` and `is_complete` are
/// ignored.
fn update_onboarding_step(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let field = args.str("field").unwrap_or_default().to_owned();
        if !matches!(field.as_str(), "is_skipped" | "is_complete") {
            return Ok(None);
        }
        let name = args.get("name").map(py::str_of).unwrap_or_default();
        let denied = "You are not allowed to update this onboarding step";
        check_step(ctx, &name, denied).await?;
        let value = args.get("value").map_or(0, karat_core::pystr::cint);
        if field == "is_complete" && value != 0 {
            let step = load(ctx, ONBOARDING_STEP, Some(&Value::from(name.as_str()))).await?;
            throw_if_unfinished(ctx, &step.doc).await?;
        }
        refuse_pulse(ctx, "update_onboarding_step")?;
        let target = (ONBOARDING_STEP, name.as_str());
        super::dashboards::set_value(ctx, target, &field, Value::Int(value), true).await?;
        update_completion(ctx, &name).await?;
        Ok(None)
    })
}

/// `onboarding_step.py:get_onboarding_steps(ob_steps)`: only for a user who may mark all of those steps, because
/// their status tells whether documents exist that the user may not be allowed to read.
fn get_onboarding_steps(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let raw = args.get("ob_steps").cloned().unwrap_or_default();
        let Json::Array(rows) = karat_core::json::parse_json(&raw)? else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "ob_steps is not a list of steps",
            ));
        };
        let mut steps = Vec::with_capacity(rows.len());
        for row in &rows {
            let Json::Object(row) = row else {
                let kind = py::type_name(row);
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{kind}' object has no attribute 'get'"),
                ));
            };
            let step = row.get("step").map(py::str_of).unwrap_or_default();
            let denied = "You are not allowed to see this onboarding step";
            check_step(ctx, &step, denied).await?;
            steps.push((step, json_truthy(row.get("is_optional"))));
        }
        let mut out = Vec::with_capacity(steps.len());
        for (step, optional) in steps {
            out.push(step_details(ctx, Some(&Value::from(step)), optional).await?);
        }
        Ok(Some(Json::Array(out)))
    })
}

/// Handler of the `ModuleOnboarding.mark_as_completed()` job: `self.is_complete = True`,
/// `self.save(ignore_permissions=True)`, then `capture_onboarding_completed(self)` (no-op without Pulse).
fn mark_as_completed_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        if pulse_enabled(ctx) {
            // STUB S-DESK-05: Pulse telemetry `onboarding_completed` (checked before saving).
            return Err(
                ctx.not_implemented("mark_as_completed capture_onboarding_completed (Pulse)")
            );
        }
        let name = kwargs.get("name").and_then(Json::as_str).map(Value::from);
        let loaded = load(ctx, MODULE_ONBOARDING, name.as_ref()).await?;
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        if let Some(Json::String(modified)) = kwargs.get("modified") {
            st.doc.set("modified", Value::from(modified.as_str()));
        }
        st.doc.set("is_complete", Value::Json(Json::Bool(true)));
        st.flags.ignore_permissions = true;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut karat_http::Registry) {
    reg.job(karat_http::registry::JobSpec::new(
        MARK_AS_COMPLETED,
        mark_as_completed_job,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.onboarding_step.onboarding_step.get_onboarding_steps",
            get_onboarding_steps,
        )
        .params(&[Param::required(
            "ob_steps",
            ParamType::Union(&[Atom::Str, Atom::List]),
        )]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.desktop.update_onboarding_step",
            update_onboarding_step,
        )
        .params(&[
            Param::required("name", ParamType::Union(&[Atom::Str, Atom::Int])),
            Param::required("field", ParamType::Str),
            Param::required("value", ParamType::Union(&[Atom::Int, Atom::Str])),
        ]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::nav::desktop_page::desktop_page;

    /// Golden OE (oracle v16.63.1, 15 Dec 2026): `seed_sql` is inserted directly into the OE DB (a copy of the v5
    /// fixture), then `POST get_desktop_page` by user_limited, Administrator, and Administrator for the workspace
    /// `s10ob-ws-bad`; `version_data` and `job_error_norole` come from the OE DB after the worker ran
    /// `mark_as_completed`.
    const GOLDEN: &str = include_str!("onboarding.golden.json");

    fn golden() -> Json {
        serde_json::from_str(GOLDEN).unwrap()
    }

    /// Test `Ctx` (M5 S10): a private DB from a snapshot (`KARAT_TEST_SITES`), a random cache prefix (rule A9, K-M5-9),
    /// and an Inline test queue with the `mark_as_completed` job (the after-commit enqueue stays pending because the
    /// transaction is never committed; it is rolled back at the end).
    async fn db_ctx_as(user: &str) -> Option<(Ctx, karat_core::cache::SiteCache)> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s10onb_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        );
        let cache = karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix);
        if !cache.ping().await {
            return None;
        }
        // A9 on the failure path (G3-fix-b): the keys with the prefix are dropped when `Ctx` is dropped, also if the
        // test panics.
        let a9 = crate::misc::scheduler::tests::A9Keys::for_site(&site.config, &prefix);
        let site = std::sync::Arc::new(karat_core::Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            cache.clone(),
            site.epochs.clone(),
        ));
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.desktop.get_desktop_page",
                &[],
            ),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        let mut jobs = karat_http::Registry::default();
        register(&mut jobs);
        karat_jobs::testing::install(&mut ctx, &jobs);
        ctx.ext.insert(a9);
        Some((ctx, cache))
    }

    async fn seed(ctx: &mut Ctx, g: &Json) {
        for stmt in g["seed_sql"].as_array().unwrap() {
            karat_db::execute(&mut ctx.db, stmt.as_str().unwrap(), &[])
                .await
                .unwrap();
        }
    }

    async fn page(ctx: &mut Ctx, name: &str) -> Json {
        desktop_page(ctx, &json!({ "name": name })).await.unwrap()
    }

    async fn onboarding_row(ctx: &mut Ctx, name: &str) -> (i64, String) {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `is_complete`, `modified_by` FROM `tabModule Onboarding` WHERE `name` = ?",
            &[Value::from(name)],
        )
        .await
        .unwrap();
        let r = &rows[0];
        (
            r.get("is_complete").unwrap().to_json().as_i64().unwrap(),
            py_str(r.get("modified_by").unwrap()),
        )
    }

    fn job_kwargs(name: &str, modified: &str) -> Map<String, Json> {
        let mut m = Map::new();
        m.insert("name".into(), json!(name));
        m.insert("modified".into(), json!(modified));
        m
    }

    /// S-DESK-05 (c): onboarding in `get_desktop_page` equals the OE golden for user_limited (only the onboarding
    /// with role KT User, no enqueue) and Administrator (an open onboarding with 9 steps: Create Entry with
    /// `route_options`, submittable, User, `can_import`; View Report; Update Settings `1` and `%`; Complete Onboarding
    /// with `module`; a skipped step); an onboarding that is ready enqueues `mark_as_completed` after commit; an
    /// onboarding that is complete, missing, or without a role is not shown. The job: `is_complete` 1, Version
    /// `["is_complete", 0, true]`, an old `modified` -> TimestampMismatchError, an onboarding without `allow_roles` ->
    /// MandatoryError like the oracle.
    #[tokio::test]
    async fn onboarding_desktop_page_golden_oe_db() {
        let Some((mut ctx, cache)) = db_ctx_as("user_limited@example.com").await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
            return;
        };
        let g = golden();
        seed(&mut ctx, &g).await;
        if !ctx.system_settings.truthy("enable_onboarding") {
            ctx.db.rollback_and_chain().await.unwrap();
            cache.delete_pattern("*").await.unwrap();
            panic!("snapshot without System Settings.enable_onboarding");
        }

        // user_limited: only s10ob-onb-kt; the ready onboarding (role KT Manager) is not checked, so nothing is
        // enqueued.
        let out = page(&mut ctx, "s10ob-ws").await;
        assert_eq!(out["onboardings"], g["user_limited"]);
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 0);

        // Administrator: s10ob-onb-open and s10ob-onb-kt; s10ob-onb-done and s10ob-onb-norole enqueue the job.
        ctx.set_user("Administrator", Some("System User".into()));
        let out = page(&mut ctx, "s10ob-ws").await;
        assert_eq!(out["onboardings"], g["administrator"]);
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 2);

        // The job (run directly in the test transaction, user Administrator like the envelope `user`).
        let done = "s10ob-onb-done";
        let e = mark_as_completed_job(&mut ctx, job_kwargs(done, "2026-12-01 10:00:00.000001"))
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::TimestampMismatchError);
        assert_eq!(onboarding_row(&mut ctx, done).await.0, 0);
        mark_as_completed_job(&mut ctx, job_kwargs(done, "2026-12-01 10:00:01.200002"))
            .await
            .unwrap();
        assert_eq!(
            onboarding_row(&mut ctx, done).await,
            (1, "Administrator".to_owned())
        );
        let versions = karat_db::sql(
            &mut ctx.db,
            "SELECT `data` FROM `tabVersion` WHERE `ref_doctype` = 'Module Onboarding' AND `docname` = ?",
            &[Value::from(done)],
        )
        .await
        .unwrap();
        assert_eq!(versions.len(), 1);
        let data: Json = serde_json::from_str(&py_str(versions[0].get("data").unwrap())).unwrap();
        assert_eq!(data, g["version_data"]);
        let norole = "s10ob-onb-norole";
        let e = mark_as_completed_job(&mut ctx, job_kwargs(norole, "2026-12-01 10:00:01.200006"))
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::MandatoryError);
        assert_eq!(Json::String(e.message.clone()), g["job_error_norole"]);

        // After the job: same result (oracle: the second call is identical), only s10ob-onb-norole is enqueued again.
        let before = ctx.db.after_commit_queue().pending_len();
        let out = page(&mut ctx, "s10ob-ws").await;
        let after = ctx.db.after_commit_queue().pending_len();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(out["onboardings"], g["administrator"]);
        assert_eq!(after - before, 1);
    }

    /// The referenced Onboarding Step does not exist: DoesNotExistError from `get_onboardings` (without
    /// `handle_not_exist`) -> `{}`, the `not found` message stays in message_log, one Error Log "Workspace Missing" (OE
    /// golden).
    #[tokio::test]
    async fn onboarding_missing_step_workspace_missing_db() {
        let Some((mut ctx, cache)) = db_ctx_as("Administrator").await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
            return;
        };
        let g = golden();
        seed(&mut ctx, &g).await;
        let out = page(&mut ctx, "s10ob-ws-bad").await;
        let msgs: Vec<Json> = ctx.message_log.iter().map(|m| m.message.clone()).collect();
        // `tabError Log` is MyISAM and survives the rollback: take, then delete.
        let params = [
            Value::from("Workspace Missing"),
            Value::from("%Onboarding Step s10ob-hilang not found%"),
        ];
        let where_ = "FROM `tabError Log` WHERE `method` = ? AND `error` LIKE ?";
        let logs = karat_db::sql(&mut ctx.db, &format!("SELECT `name` {where_}"), &params)
            .await
            .unwrap();
        karat_db::execute(&mut ctx.db, &format!("DELETE {where_}"), &params)
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(out, g["bad_message"]);
        assert_eq!(Json::Array(msgs), g["bad_server_messages"]);
        assert_eq!(logs.len(), 1);
    }

    #[test]
    fn allowed_roles_always_include_system_manager() {
        let mut doc = Document::new(MODULE_ONBOARDING);
        assert_eq!(allowed_roles(&doc), vec![IMPLICIT_ROLE.to_owned()]);
        let mut row = Document::new("Onboarding Permission");
        row.set("role", "KT User");
        let mut none = Document::new("Onboarding Permission");
        none.set("role", Value::Null);
        let mut sm = Document::new("Onboarding Permission");
        sm.set("role", IMPLICIT_ROLE);
        doc.children
            .insert("allow_roles".into(), vec![row, none, sm]);
        assert_eq!(
            allowed_roles(&doc),
            vec!["KT User".to_owned(), IMPLICIT_ROLE.to_owned()]
        );
    }
}
