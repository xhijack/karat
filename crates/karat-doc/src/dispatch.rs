//! Hook dispatcher (FR-DOC-2, M3-D3): counterpart of `Document.run_method` (`model/document.py` 1562–1583) and
//! `Document.hook` (1937–1985).
//!
//! Order per event:
//!
//! 1. [`shadow::reach`]: a client key with the same name as the method (`getattr(self, method)`, then called).
//! 2. Registry status ([`controller::Status`]): `Ported` runs the Rust controller; `Plain` is a no-op; `Internal`
//!    with a narrow controller ([`ControllerRegistry::internal_with`], ADR 0004 variant D+) runs that controller
//!    for the events it claims; the remaining `Internal` and `Unported` are a no-op only when the core controller
//!    manifest records the hook of that event as empty, otherwise D-4 (STUB S-DOC-12).
//! 3. `doc_events[doctype][event]`, then `doc_events["*"][event]` from the site's hooks manifest: registered paths
//!    ([`ControllerRegistry::doc_event`], table [`crate::doc_events`]) are run, other paths are D-4 (S-DOC-12).
//! 4. `run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, `run_automations`: a no-op while
//!    their configuration is not active ([`guard`], S-DOC-08); a Server Script active for this event is answered
//!    with 403 ([`crate::server_script::doc_event_gate`]).
//!
//! Return values are composed like `add_to_return_value`: `None` changes nothing, a dict is `update`d into
//! the previous result (a falsy result is replaced with `{}` first), other values overwrite it.

use crate::controller::{self, ControllerRegistry, Event, Status, Use};
use crate::guard::{self, Source};
use crate::{DocState, pyval, shadow};
use karat_core::ctx::RequestFlags;
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult};
use karat_http::pipeline::check_hook_app_installed;
use serde_json::{Map, Value as Json};

/// Event recorder for hook order tests (`tests/hook_order.rs`): called for every [`run_method`] before the
/// controller.
pub type Tracer = fn(doctype: &str, ev: Event);

static TRACER: std::sync::OnceLock<Tracer> = std::sync::OnceLock::new();

/// Install the recorder (once per process, tests only).
pub fn set_tracer(t: Tracer) -> bool {
    TRACER.set(t).is_ok()
}

/// `truthy` for a JSON value (Python's `bool(x)`).
fn json_truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

/// Python type name of a JSON value (for `AttributeError`).
fn json_py_type(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `add_to_return_value(self, new_return_value)`.
pub fn add_to_return_value(acc: &mut Option<Json>, new: Option<Json>) -> FrappeResult<()> {
    let new = match new {
        None | Some(Json::Null) => return Ok(()),
        Some(v) => v,
    };
    match new {
        Json::Object(map) => {
            if !acc.as_ref().is_some_and(json_truthy) {
                *acc = Some(Json::Object(Map::new()));
            }
            match acc {
                Some(Json::Object(target)) => {
                    target.extend(map);
                    Ok(())
                }
                Some(other) => Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'update'", json_py_type(other)),
                )),
                None => Err(FrappeError::internal("add_to_return_value")),
            }
        }
        other => {
            *acc = Some(other);
            Ok(())
        }
    }
}

/// Handler paths of `doc_events[key][ev]` from the hooks manifest (string or list).
fn hook_paths(doc_events: Option<&Map<String, Json>>, key: &str, ev: Event) -> Vec<String> {
    match doc_events
        .and_then(|d| d.get(key))
        .and_then(|m| m.get(ev.as_str()))
    {
        Some(Json::String(s)) => vec![s.clone()],
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// The controller of this DocType runs logic for `ev`: D-4 when it is not ported (ADR 0004 item 5).
fn controller_unported(meta: &DocMeta, ev: Event) -> FrappeError {
    // STUB S-DOC-12: Python controller hook of a core DocType that is not ported yet.
    FrappeError::not_implemented(format!("controller {}.{}", meta.name, ev.as_str()))
}

/// Step 2 without running the controller: `Some(controller)` for a `Ported` one that claims `ev`, or a narrow
/// `Internal` controller (K6) that claims `ev`.
fn controller_for(
    reg: &ControllerRegistry,
    meta: &DocMeta,
    ev: Event,
) -> FrappeResult<Option<std::sync::Arc<dyn controller::DocController>>> {
    match reg.status(meta) {
        Status::Plain => Ok(None),
        Status::Ported(c) => {
            if c.events().contains(&ev) {
                return Ok(Some(c));
            }
            let manifest = controller::core_manifest()?;
            if manifest.get(&meta.name).is_some_and(|c| c.has_hook(ev)) {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
        Status::Internal(_) => {
            if let Some(c) = reg.internal_controller(&meta.name)
                && c.events().contains(&ev)
            {
                return Ok(Some(c));
            }
            if controller::core_hook(&meta.name, ev)? {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
        Status::Unported => {
            if controller::core_hook(&meta.name, ev)? {
                return Err(controller_unported(meta, ev));
            }
            Ok(None)
        }
    }
}

/// Configuration sources that upstream does not read while this process flag is set (M6 S7a), per source:
///
/// - Notification: `document.py:run_notifications` 1592-1597 (`in_import and mute_emails`, `in_patch`,
///   `in_install`; `mute_emails` has no counterpart in [`RequestFlags`], so a normal import still checks its
///   configuration).
/// - Webhook: `integrations/doctype/webhook/__init__.py:run_webhooks` 40.
/// - Automation Flow: `automation_engine/dispatch.py` 58.
/// - Assignment Rule: `assignment_rule.py:apply` 281-286. `update_due_date` 380-389 also stops for `in_import` and
///   `in_migrate`; the guard combines both handlers, so only the flags that silence both are counted here
///   ([`crate::doc_events`] checks per handler).
/// - Milestone Tracker: `milestone_tracker.py:evaluate_milestone` 46-52.
/// - Flow Trigger: `flow/triggers/triggers.py:dispatch` 26 (`in_install_db` = the bootstrap stage, including
///   `in_install`).
/// - Workflow: `document.py:validate_workflow` 1139 (`in_install == "frappe"`); the handler
///   `process_workflow_actions` does not check the flag, but while frappe is being installed `installed_apps` is
///   still empty.
/// - User Type: `user_type.py:apply_permissions_for_non_standard_user_type` 266 (no table yet, or `in_migrate`);
///   frappe installation as for Workflow.
pub(crate) fn muted(flags: &RequestFlags, src: Source) -> bool {
    let install = flags.in_install.is_some();
    match src {
        Source::Notification => flags.in_patch || install,
        Source::Webhook => flags.in_import || flags.in_patch || install || flags.in_migrate,
        Source::AutomationFlow => install || flags.in_patch || flags.in_migrate,
        Source::AssignmentRule => flags.in_patch || install || flags.in_setup_wizard,
        Source::MilestoneTracker => install || flags.in_migrate || flags.in_setup_wizard,
        Source::FlowTrigger => install || flags.in_migrate,
        Source::Workflow => installing_frappe(flags),
        Source::UserType => flags.in_migrate || installing_frappe(flags),
    }
}

/// `frappe.flags.in_install == "frappe"`.
pub(crate) fn installing_frappe(flags: &RequestFlags) -> bool {
    flags.in_install.as_deref() == Some("frappe")
}

/// [`guard::active_config`] without the sources that are [`muted`]. When all are silenced (frappe installation) the
/// configuration is not read at all: the tables `tabNotification`, `tabWebhook`, etc. are created only in the
/// middle of that process.
pub(crate) async fn active_sources(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<Source>> {
    if Source::ALL.into_iter().all(|s| muted(&ctx.flags, s)) {
        return Ok(Vec::new());
    }
    let config = guard::active_config(ctx, doctype).await?;
    let flags = &ctx.flags;
    Ok(config
        .0
        .iter()
        .copied()
        .filter(|s| !muted(flags, *s))
        .collect())
}

/// [`guard::check_save`]/[`guard::check_delete`] (controller status, then configuration) with a configuration guard
/// that follows the process flags ([`active_sources`]).
pub(crate) async fn check_guard(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    guard::check_status(meta, use_)?;
    let sources = active_sources(ctx, &meta.name).await?;
    guard::check_sources(ctx, meta, use_, &sources).await
}

/// `run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, `run_automations` (document.py
/// 1579–1582): a no-op without active configuration, in upstream order. An active Notification, Webhook, and
/// Automation Flow = D-4 (S-DOC-08); an active Server Script for this event = 403 like Frappe with Server Scripts
/// off (DEV-62). For `onload` (`getdoc` dispatch since M5 S7) all four are a no-op whatever their configuration:
/// `run_notifications` returns for `method == "onload"`, `onload` is not in `webhook/__init__.py:supported_events`,
/// `server_script_utils.py:EVENT_MAP`, or `automation_engine/dispatch.py:METHOD_TRIGGER`.
async fn after_hooks(ctx: &mut Ctx, doctype: &str, ev: Event) -> FrappeResult<()> {
    if ev == Event::Onload {
        return Ok(());
    }
    let config = active_sources(ctx, doctype).await?;
    for src in [Source::Notification, Source::Webhook] {
        if config.contains(&src) {
            return Err(guard::config_not_implemented(doctype, src));
        }
    }
    crate::server_script::doc_event_gate(ctx, doctype, ev.as_str()).await?;
    if config.contains(&Source::AutomationFlow) {
        return Err(guard::config_not_implemented(
            doctype,
            Source::AutomationFlow,
        ));
    }
    Ok(())
}

/// Pre-check of `Document.db_set` without a document (K-M5-69, K-M5-70; review G4 G4B-1): the D-4 that
/// [`run_method`] answers with for `before_change` and `on_change` on DocType `meta` (`model/document.py:db_set`
/// 1838-1897) independently of the document: a controller hook that is not ported (S-DOC-12), a `doc_events` path
/// for the DocType or `*` without a Rust handler (S-DOC-12), [`after_hooks`] configuration (Notification, Webhook,
/// Automation Flow; S-DOC-08. Server Script has no `before_change`/`on_change` event), and an active Milestone
/// Tracker for the `*` `on_change` handler
/// `frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone` (`log_types` are excluded in
/// the handler; this pre-check is stricter for log DocTypes, so it stays fail-closed). Used by `reset_password`
/// before `get_user_doc` so that the response does not depend on the existence and status of the user.
pub async fn precheck_db_set(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()> {
    for ev in [Event::BeforeChange, Event::OnChange] {
        precheck_event(ctx, meta, ev).await?;
    }
    Ok(())
}

/// Pre-check of `Document.insert()` without a document (K-M5-70, M6 S7a), for documents that already have a name
/// (app files, Single): [`check_guard`], then the D-4 of every [`crate::lifecycle::insert`] event. `validate` =
/// without `flags.ignore_validate`. Used by the app installer before its first write, with the installation process
/// flag set.
pub async fn precheck_insert(
    ctx: &mut Ctx,
    meta: &DocMeta,
    use_: Use,
    validate: bool,
) -> FrappeResult<()> {
    check_guard(ctx, meta, use_).await?;
    for ev in [
        Event::BeforeInsert,
        Event::BeforeNaming,
        Event::BeforeValidate,
        Event::Validate,
        Event::BeforeSave,
        Event::AfterInsert,
        Event::OnUpdate,
        Event::OnChange,
    ] {
        if validate || !matches!(ev, Event::Validate | Event::BeforeSave) {
            precheck_event(ctx, meta, ev).await?;
        }
    }
    Ok(())
}

/// The D-4 of [`run_method`] for one event without running it. Same order: controller, `doc_events` handlers, then
/// [`after_hooks`].
async fn precheck_event(ctx: &mut Ctx, meta: &DocMeta, ev: Event) -> FrappeResult<()> {
    const EVALUATE_MILESTONE: &str =
        "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone";
    let reg = controller::registry();
    controller_for(reg, meta, ev)?;
    let hooks = guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let mut paths = hook_paths(doc_events, &meta.name, ev);
    paths.extend(hook_paths(doc_events, "*", ev));
    for path in paths {
        check_hook_app_installed(ctx, &path).await?;
        if reg.doc_event_handler(&path).is_none() {
            // STUB S-DOC-12: `doc_events` handler without a Rust implementation.
            return Err(FrappeError::not_implemented(format!(
                "doc_events {}.{}: {path}",
                meta.name,
                ev.as_str()
            )));
        }
        if path == EVALUATE_MILESTONE
            && active_sources(ctx, &meta.name)
                .await?
                .contains(&Source::MilestoneTracker)
        {
            return Err(guard::config_not_implemented(
                &meta.name,
                Source::MilestoneTracker,
            ));
        }
    }
    after_hooks(ctx, &meta.name, ev).await
}

/// `Document.run_method(ev)`.
pub async fn run_method(ctx: &mut Ctx, st: &mut DocState, ev: Event) -> FrappeResult<Option<Json>> {
    shadow::reach(st, ev.as_str())?;
    let meta = st.metas.parent.clone();
    if let Some(trace) = TRACER.get() {
        trace(&meta.name, ev);
    }
    let reg = controller::registry();
    let hooks = guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let mut paths = hook_paths(doc_events, &meta.name, ev);
    paths.extend(hook_paths(doc_events, "*", ev));
    // `Document.hook`: `frappe.get_attr(handler)` of all handlers before the controller method runs.
    for path in &paths {
        check_hook_app_installed(ctx, path).await?;
    }
    // `self.get("_return_value")`: a client key with the same name also becomes the initial value, then is `pop`ped at
    // the end.
    let mut acc: Option<Json> = st
        .doc
        .get("_return_value")
        .map(|v| v.to_json())
        .filter(|v| !v.is_null());
    if let Some(c) = controller_for(reg, &meta, ev)? {
        let out = c.run(ctx, st, ev).await?;
        add_to_return_value(&mut acc, out)?;
    }
    for path in paths {
        let Some(handler) = reg.doc_event_handler(&path) else {
            // STUB S-DOC-12: `doc_events` handler without a Rust implementation.
            return Err(FrappeError::not_implemented(format!(
                "doc_events {}.{}: {path}",
                meta.name,
                ev.as_str()
            )));
        };
        let out = handler(ctx, st, ev).await?;
        add_to_return_value(&mut acc, out)?;
    }
    st.doc.fields.shift_remove("_return_value");
    after_hooks(ctx, &meta.name, ev).await?;
    Ok(acc)
}

/// `run_method(ev)` for a child row (`set_new_name(d)`: `before_naming`, `autoname`): the child is built from a
/// dict without a Rust controller, so only a guard: D-4 when a controller, `doc_events`, or active configuration
/// for that child DocType would do something.
pub async fn check_child_method(ctx: &mut Ctx, child: &DocMeta, ev: Event) -> FrappeResult<()> {
    if let Some(trace) = TRACER.get() {
        trace(&child.name, ev);
    }
    let reg = controller::registry();
    if controller_for(reg, child, ev)?.is_some() {
        return Err(controller_unported(child, ev));
    }
    let hooks = guard::hooks(ctx).await?;
    let doc_events = hooks.dict("doc_events");
    let mut paths = hook_paths(doc_events, &child.name, ev);
    paths.extend(hook_paths(doc_events, "*", ev));
    if let Some(path) = paths.first() {
        // STUB S-DOC-12: `doc_events` handler for a child row.
        return Err(FrappeError::not_implemented(format!(
            "doc_events {}.{}: {path}",
            child.name,
            ev.as_str()
        )));
    }
    after_hooks(ctx, &child.name, ev).await
}

/// `bool(doc.get(key))` for a private document key (used by Rust controllers).
pub fn doc_flag(st: &DocState, key: &str) -> bool {
    st.doc.get(key).is_some_and(pyval::truthy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn add(acc: &mut Option<Json>, v: Option<Json>) -> Result<(), String> {
        add_to_return_value(acc, v).map_err(|e| e.message.clone())
    }

    #[test]
    fn return_value_composition() {
        let mut acc = None;
        add(&mut acc, None).ok();
        assert_eq!(acc, None);
        add(&mut acc, Some(json!({"a": 1}))).ok();
        add(&mut acc, Some(json!({"b": 2, "a": 3}))).ok();
        assert_eq!(acc, Some(json!({"a": 3, "b": 2})));
        add(&mut acc, None).ok();
        assert_eq!(acc, Some(json!({"a": 3, "b": 2})));
        // A non-dict overwrites.
        add(&mut acc, Some(json!(5))).ok();
        assert_eq!(acc, Some(json!(5)));
        // A dict after a truthy non-dict value: AttributeError.
        assert_eq!(
            add(&mut acc, Some(json!({"x": 1}))),
            Err("'int' object has no attribute 'update'".into())
        );
        // A dict after a falsy value: replaced with {} first.
        let mut acc = Some(json!(0));
        add(&mut acc, Some(json!({"x": 1}))).ok();
        assert_eq!(acc, Some(json!({"x": 1})));
        let mut acc = Some(json!([]));
        add(&mut acc, Some(json!({"y": 1}))).ok();
        assert_eq!(acc, Some(json!({"y": 1})));
    }

    /// Configuration sources silenced per flag (upstream references in [`muted`]).
    #[test]
    fn muted_sources_per_flag() {
        let list = |f: RequestFlags| -> Vec<Source> {
            Source::ALL.into_iter().filter(|s| muted(&f, *s)).collect()
        };
        assert!(list(RequestFlags::default()).is_empty());
        let install = |app: &str| RequestFlags {
            in_install: Some(app.into()),
            ..RequestFlags::default()
        };
        assert_eq!(list(install("frappe")).len(), Source::ALL.len());
        let other = list(install("uji"));
        assert!(!other.contains(&Source::Workflow) && !other.contains(&Source::UserType));
        assert_eq!(other.len(), Source::ALL.len() - 2);
        assert_eq!(
            list(RequestFlags {
                in_import: true,
                ..RequestFlags::default()
            }),
            vec![Source::Webhook]
        );
        assert_eq!(
            list(RequestFlags {
                in_migrate: true,
                ..RequestFlags::default()
            }),
            vec![
                Source::Webhook,
                Source::AutomationFlow,
                Source::MilestoneTracker,
                Source::FlowTrigger,
                Source::UserType
            ]
        );
        assert_eq!(
            list(RequestFlags {
                in_patch: true,
                ..RequestFlags::default()
            }),
            vec![
                Source::Notification,
                Source::Webhook,
                Source::AutomationFlow,
                Source::AssignmentRule
            ]
        );
    }

    #[test]
    fn string_and_list_hook_paths() {
        let d = json!({
            "*": {"on_update": ["a.b", "c.d"], "after_insert": "e.f"},
            "KT Simple": {"on_update": "g.h"}
        });
        let m = d.as_object();
        assert_eq!(hook_paths(m, "*", Event::OnUpdate), vec!["a.b", "c.d"]);
        assert_eq!(hook_paths(m, "*", Event::AfterInsert), vec!["e.f"]);
        assert_eq!(hook_paths(m, "KT Simple", Event::OnUpdate), vec!["g.h"]);
        assert!(hook_paths(m, "KT Simple", Event::Validate).is_empty());
        assert!(hook_paths(None, "*", Event::OnUpdate).is_empty());
    }

    fn meta(name: &str, module: &str) -> DocMeta {
        let mut m = DocMeta::new(name);
        m.attrs
            .insert("module".into(), karat_core::Value::from(module));
        m
    }

    /// The status decides D-4 per event from the manifest (Comment: `on_trash` not empty, `before_save` empty;
    /// `validate`/`after_insert`/`on_update`/`on_trash` are claimed by its controller).
    #[test]
    fn status_per_event_from_manifest() {
        let reg = ControllerRegistry::builtin();
        let fixture = meta("KT Simple", "Karat Fixtures");
        assert!(matches!(
            controller_for(&reg, &fixture, Event::Validate),
            Ok(None)
        ));
        let comment = meta("Comment", "Core");
        for ev in [Event::Validate, Event::AfterInsert, Event::OnUpdate] {
            let c = controller_for(&reg, &comment, ev)
                .ok()
                .flatten()
                .unwrap_or_else(|| panic!("Comment.{} without a controller", ev.as_str()));
            assert!(c.events().contains(&ev));
        }
        // M5 S19: Comment fully `Ported`, `on_trash` is claimed too.
        assert!(matches!(
            controller_for(&reg, &comment, Event::OnTrash),
            Ok(Some(_))
        ));
        assert!(matches!(
            controller_for(&reg, &comment, Event::BeforeSave),
            Ok(None)
        ));
        // Without a narrow controller (a registry without `internal_with`), the non-empty Comment events stay D-4.
        let mut bare = ControllerRegistry::default();
        bare.internal("Comment", &[controller::Use::InternalInsert]);
        assert!(controller_for(&bare, &comment, Event::Validate).is_err());
        // `internal` after `internal_with` keeps the controller.
        let mut re = ControllerRegistry::builtin();
        re.internal(
            "Comment",
            &[controller::Use::InternalInsert, controller::Use::Delete],
        );
        assert!(matches!(
            controller_for(&re, &comment, Event::Validate),
            Ok(Some(_))
        ));
        // Deleted Document: no controller, all hooks empty.
        let deleted = meta("Deleted Document", "Core");
        for ev in Event::ALL {
            assert!(
                matches!(controller_for(&reg, &deleted, ev), Ok(None)),
                "{ev:?}"
            );
        }
        let version = meta("Version", "Core");
        assert!(matches!(
            controller_for(&reg, &version, Event::OnUpdate),
            Ok(None)
        ));
        // M5 S19: `Version.onload` is a narrow `Internal(Load)` controller.
        assert!(matches!(
            controller_for(&reg, &version, Event::Onload),
            Ok(Some(_))
        ));
        // A DocType outside the manifest (another app) that is not ported: fail-closed.
        let other = meta("Sales Invoice", "Accounts");
        assert!(controller_for(&reg, &other, Event::BeforeSave).is_err());
    }
}
