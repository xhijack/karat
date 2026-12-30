//! Frappe's built-in `doc_events["*"]` handlers (`frappe/hooks.py:doc_events` 220–259) as a table of conditional
//! no-ops (M3-D3). Every [`STAR`] row names the handler path, the upstream `path:line`, and the condition that
//! makes it a no-op. Conditions on DB configuration (Workflow, Assignment Rule, Flow Trigger, ...) are read from
//! the cached [`guard`] result; other conditions (Attach fields, the `sqlite_search` hook,
//! `get_permission_log_options`) are checked here. When its condition is not met, a handler answers with D-4
//! instead of silently skipping its side effects.
//!
//! The handlers are registered in the registry ([`register`], called by
//! [`crate::controller::ControllerRegistry::builtin`]); [`crate::dispatch::run_method`] calls them in the order of
//! the hooks manifest.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocEventHandler, Event};
use crate::guard::{self, Source};
use crate::pyval;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;

/// One row of the `*` handler table.
#[derive(Debug, Clone, Copy)]
pub struct StarHandler {
    /// Dotted path in `hooks.py`.
    pub path: &'static str,
    /// `file:line` of the upstream function definition (relative to the `frappe/` package).
    pub upstream: &'static str,
    /// No-op condition (documentation).
    pub noop_when: &'static str,
    pub handler: DocEventHandler,
}

/// `frappe.model.log_types` (`model/__init__.py` 127–142).
const LOG_TYPES: [&str; 14] = [
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// Table of the `*` handlers of frappe v16.63.1.
pub const STAR: [StarHandler; 12] = [
    StarHandler {
        path: "frappe.flow.triggers.dispatch",
        upstream: "flow/triggers/triggers.py:20",
        noop_when: "event outside DOC_EVENTS, a Flow DocType, or no active Flow Trigger (guard)",
        handler: flow_dispatch,
    },
    StarHandler {
        path: "frappe.desk.notifications.clear_doctype_notifications",
        upstream: "desk/notifications.py:165",
        noop_when: "the DocType is not in notification_config.for_doctype",
        handler: clear_doctype_notifications,
    },
    StarHandler {
        path: "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
        upstream: "workflow/doctype/workflow_action/workflow_action.py:92",
        noop_when: "no active Workflow for the DocType (guard)",
        handler: process_workflow_actions,
    },
    StarHandler {
        path: "frappe.core.doctype.file.utils.attach_files_to_document",
        upstream: "core/doctype/file/utils.py:339",
        noop_when: "no Attach/Attach Image field changed with a value of /files, /private/files, http(s)://",
        handler: attach_files_to_document,
    },
    StarHandler {
        path: "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
        upstream: "automation/doctype/assignment_rule/assignment_rule.py:278",
        noop_when: "log_types, or no active Assignment Rule (guard)",
        handler: assignment_rule_apply,
    },
    StarHandler {
        path: "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
        upstream: "automation/doctype/assignment_rule/assignment_rule.py:378",
        noop_when: "no active Assignment Rule (guard)",
        handler: assignment_rule_update_due_date,
    },
    StarHandler {
        path: "frappe.core.doctype.user_type.user_type.apply_permissions_for_non_standard_user_type",
        upstream: "core/doctype/user_type/user_type.py:264",
        noop_when: "no non-standard User Type (guard)",
        handler: apply_permissions_for_non_standard_user_type,
    },
    StarHandler {
        path: "frappe.core.doctype.permission_log.permission_log.make_perm_log",
        upstream: "core/doctype/permission_log/permission_log.py:34",
        noop_when: "document without the get_permission_log_options attribute",
        handler: make_perm_log,
    },
    StarHandler {
        path: "frappe.search.sqlite_search.update_doc_index",
        upstream: "search/sqlite_search.py:1954",
        noop_when: "the sqlite_search hook is empty",
        handler: sqlite_search_index,
    },
    StarHandler {
        path: "frappe.search.sqlite_search.delete_doc_index",
        upstream: "search/sqlite_search.py:1983",
        noop_when: "the sqlite_search hook is empty",
        handler: sqlite_search_index,
    },
    StarHandler {
        path: "frappe.core.doctype.attachment_queue.attachment_queue.unlink_deleted_document",
        upstream: "core/doctype/attachment_queue/attachment_queue.py:129",
        noop_when: "meta without enable_upload_first_workflow",
        handler: unlink_deleted_document,
    },
    StarHandler {
        path: "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone",
        upstream: "automation/doctype/milestone_tracker/milestone_tracker.py:45",
        noop_when: "log_types, or no active Milestone Tracker (guard)",
        handler: evaluate_milestone,
    },
];

/// Frappe's DocType-specific `doc_events` handlers (`hooks.py:doc_events` "Contact", "DocShare", "Event") guarded
/// in M5 S7 (plan S7 "Pagar `doc_events` DocType M5"): conditional no-ops like [`STAR`]; outside their condition
/// D-4.
pub const DOCTYPE_HANDLERS: [StarHandler; 8] = [
    StarHandler {
        path: "frappe.cache_manager.build_domain_restricted_doctype_cache",
        upstream: "cache_manager.py:263",
        noop_when: "always: Karat does not read the `domain_restricted_doctypes` key (the list is computed per request)",
        handler: build_domain_restricted_cache,
    },
    StarHandler {
        path: "frappe.cache_manager.build_domain_restricted_page_cache",
        upstream: "cache_manager.py:280",
        noop_when: "always: Karat does not read the `domain_restricted_pages` key (the list is computed per request)",
        handler: build_domain_restricted_cache,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_contacts.google_contacts.insert_contacts_to_google_contacts",
        upstream: "integrations/doctype/google_contacts/google_contacts.py:213",
        noop_when: "Google Contacts doc.google_contacts does not exist, pulled_from_google_contacts, or sync_with_google_contacts falsy",
        handler: insert_contacts_to_google_contacts,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_contacts.google_contacts.update_contacts_to_google_contacts",
        upstream: "integrations/doctype/google_contacts/google_contacts.py:256",
        noop_when: "Google Contacts doc.google_contacts does not exist, modified == creation, or sync_with_google_contacts falsy",
        handler: update_contacts_to_google_contacts,
    },
    StarHandler {
        path: "frappe.flow.doctype.flow_session.flow_session.on_share_removed",
        upstream: "flow/doctype/flow_session/flow_session.py:466",
        noop_when: "share_doctype is not Flow Session",
        handler: flow_session_on_share_removed,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_calendar.google_calendar.insert_event_in_google_calendar",
        upstream: "integrations/doctype/google_calendar/google_calendar.py:445",
        noop_when: "Google Calendar doc.google_calendar does not exist, pulled_from_google_calendar, or sync_with_google_calendar falsy",
        handler: google_calendar,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_calendar.google_calendar.update_event_in_google_calendar",
        upstream: "integrations/doctype/google_calendar/google_calendar.py:509",
        noop_when: "Google Calendar doc.google_calendar does not exist, modified == creation, or sync_with_google_calendar falsy",
        handler: google_calendar,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_calendar.google_calendar.delete_event_from_google_calendar",
        upstream: "integrations/doctype/google_calendar/google_calendar.py:595",
        noop_when: "Google Calendar doc.google_calendar does not exist or has no push_to_google_calendar",
        handler: google_calendar,
    },
];

/// Register [`STAR`] and [`DOCTYPE_HANDLERS`] in the registry.
pub fn register(reg: &mut ControllerRegistry) {
    for row in STAR.into_iter().chain(DOCTYPE_HANDLERS) {
        reg.doc_event(row.path, row.handler);
    }
}

type Out<'a> = BoxFuture<'a, FrappeResult<Option<Json>>>;

/// `cache_manager.py:build_domain_restricted_doctype_cache`/`..._page_cache` (`DocType.on_update`,
/// `Page.on_update`): upstream refills the Redis keys that `desk/desk_views.py` reads; Karat computes those lists
/// per request (`karat_desk::nav`) and does not read the keys, so there is nothing to build.
fn build_domain_restricted_cache<'a>(
    _ctx: &'a mut Ctx,
    _st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async { Ok(None) })
}

/// A no-op handler while configuration source `src` is not active for this DocType or is silenced by a process flag
/// ([`crate::dispatch::muted`]).
async fn guarded(ctx: &mut Ctx, st: &DocState, src: Source) -> FrappeResult<Option<Json>> {
    if crate::dispatch::muted(&ctx.flags, src) {
        return Ok(None);
    }
    let doctype = st.doc.doctype.clone();
    let config = guard::active_config(ctx, &doctype).await?;
    if config.has(src) {
        return Err(guard::config_not_implemented(&doctype, src));
    }
    Ok(None)
}

fn flow_dispatch<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Out<'a> {
    Box::pin(async move {
        // `DOC_EVENTS` (triggers.py:16).
        let doc_event = matches!(
            ev,
            Event::AfterInsert
                | Event::OnUpdate
                | Event::OnSubmit
                | Event::OnCancel
                | Event::OnTrash
        );
        let flow_doctype = matches!(
            st.doc.doctype.as_str(),
            "Flow Run" | "Flow Trigger" | "Flow Agent" | "Flow Tool" | "Flow Model"
        );
        if !doc_event || flow_doctype {
            return Ok(None);
        }
        guarded(ctx, st, Source::FlowTrigger).await
    })
}

/// `frappe.core.notifications.get_notification_config` (frappe's only `notification_config`).
const NOTIFICATION_FOR_DOCTYPE: [&str; 5] = [
    "Error Log",
    "Communication",
    "ToDo",
    "Event",
    "Workflow Action",
];

/// `desk/notifications.py:get_filters_for(doctype)` (234-238) over frappe's `get_notification_config()`
/// (`frappe/core/notifications.py` 7-16): the "open" filter per DocType; a string value (function name) -> None. A
/// `notification_config` hook of another app (merged upstream) is answered with D-4. Used by `get_open_count` (M5
/// S7).
pub async fn notification_filters_for(
    ctx: &mut Ctx,
    doctype: &str,
) -> FrappeResult<Option<serde_json::Map<String, Json>>> {
    let hooks = guard::hooks(ctx).await?;
    if hooks
        .strs("notification_config")
        .into_iter()
        .any(|p| p != "frappe.core.notifications.get_notification_config")
    {
        // STUB S-DOC-12: `notification_config` of another app (`get_notification_config` merges the hooks of all apps).
        return Err(FrappeError::not_implemented(format!(
            "get_filters_for {doctype}: notification_config of another app"
        )));
    }
    Ok(match doctype {
        "Error Log" => Some(serde_json::json!({"seen": 0})),
        "Communication" => {
            Some(serde_json::json!({"status": "Open", "communication_type": "Communication"}))
        }
        "Workflow Action" => Some(serde_json::json!({"status": "Open"})),
        // ToDo/Event: a function name (`get_things_todo`, `get_todays_events`) -> None; other DocTypes: `{}` -> falsy.
        _ => None,
    }
    .and_then(|v| v.as_object().cloned()))
}

/// `desk/notifications.py:clear_doctype_notifications` (165-176): a DocType in
/// `get_notification_config().for_doctype` -> `delete_notification_count_for` (161-162) =
/// `frappe.cache.delete_key("notification_count:<dt>")`, the key that `get_notification_info` (M5 S14) writes per
/// group in [`karat_core::cache::NOTIFICATION_COUNT_GROUPS`]. Upstream's `subscribed_documents` filter
/// (`get_notification_config` of the session user) only decides whether the key is deleted; Karat deletes it for
/// DocTypes in [`NOTIFICATION_FOR_DOCTYPE`] regardless of the subscription (only fresher).
fn clear_doctype_notifications<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        let hooks = guard::hooks(ctx).await?;
        let foreign = hooks
            .strs("notification_config")
            .into_iter()
            .any(|p| p != "frappe.core.notifications.get_notification_config");
        let doctype = st.doc.doctype.as_str();
        if !foreign && NOTIFICATION_FOR_DOCTYPE.contains(&doctype) {
            let key = format!("notification_count:{doctype}");
            crate::cache_keys::delete(ctx, &[key.as_str()]).await?;
            return Ok(None);
        }
        if foreign {
            // STUB S-DOC-12: `notification_config` of another app.
            return Err(FrappeError::not_implemented(format!(
                "clear_doctype_notifications {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

fn process_workflow_actions<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Out<'a> {
    Box::pin(async move {
        crate::workflow::action::process_workflow_actions(ctx, st, ev).await?;
        Ok(None)
    })
}

/// `attach_files_to_document` (`core/doctype/file/utils.py` 339–405): [`crate::file::attach`].
fn attach_files_to_document<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        crate::file::attach::attach_files_to_document(ctx, st).await?;
        Ok(None)
    })
}

fn assignment_rule_apply<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        if LOG_TYPES.contains(&st.doc.doctype.as_str()) {
            return Ok(None);
        }
        guarded(ctx, st, Source::AssignmentRule).await
    })
}

fn assignment_rule_update_due_date<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move {
        // `assignment_rule.py:update_due_date` 380-389 (`in_patch`, `in_install`, `in_setup_wizard`: `guarded`).
        if ctx.flags.in_migrate || ctx.flags.in_import {
            return Ok(None);
        }
        guarded(ctx, st, Source::AssignmentRule).await
    })
}

fn apply_permissions_for_non_standard_user_type<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move { guarded(ctx, st, Source::UserType).await })
}

/// `make_perm_log` (`permission_log.py` 34-40, `on_update` and `after_delete`):
/// `hasattr(doc, "get_permission_log_options")`. A client key with the same name is in `__dict__`, so `hasattr` is
/// true and calling it is a `TypeError`. A Rust controller class -> [`crate::perm_log::make_perm_log`]; a core
/// class without a Rust controller that has the method (`perm_log` in the manifest) or another base class: D-4.
/// During app installation and migration `insert_perm_log` (50-52) writes nothing for any DocType.
fn make_perm_log<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Out<'a> {
    Box::pin(async move {
        if let Some(v) = st.doc.fields.get("get_permission_log_options") {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not callable", pyval::py_type_name(v)),
            ));
        }
        if ctx.flags.in_install.is_some() || ctx.flags.in_migrate {
            return Ok(None);
        }
        // Rust controller class: `get_permission_log_options` through `DocController::perm_log_options` (Report K-1;
        // other M5 controllers), the general path `crate::perm_log` (M5 S7).
        if crate::perm_log::make_perm_log(ctx, st, ev).await? {
            return Ok(None);
        }
        let manifest = crate::controller::core_manifest()?;
        if manifest
            .get(&st.doc.doctype)
            .is_some_and(|c| c.perm_log || c.bases.iter().any(|b| b != "Document"))
        {
            // STUB S-DOC-12: Permission Log for a core DocType (`get_permission_log_options`).
            return Err(FrappeError::not_implemented(format!(
                "make_perm_log {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

/// `frappe.db.exists("Google Contacts", {"name": doc.google_contacts})`: a None/empty value never matches (`name`
/// is never NULL/empty), so no query; otherwise one read-only `SELECT`.
async fn google_contacts_exists(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let Some(name) = st
        .doc
        .get("google_contacts")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
    else {
        return Ok(false);
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabGoogle Contacts` WHERE `name` = ? LIMIT 1",
        &[karat_core::Value::Str(name)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `google_contacts.py:insert_contacts_to_google_contacts` (213-253): returns when `not exists(Google Contacts) or
/// doc.pulled_from_google_contacts or not doc.sync_with_google_contacts`; otherwise syncs to the Google API (D-4).
/// Without this guard the job `create_contact` after every User insert fails with D-4 in the worker (plan S7).
fn insert_contacts_to_google_contacts<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move {
        if !google_contacts_exists(ctx, st).await?
            || dispatch_flag(st, "pulled_from_google_contacts")
            || !dispatch_flag(st, "sync_with_google_contacts")
        {
            return Ok(None);
        }
        // STUB S-DOC-12: sync of a Contact to Google Contacts (googleapiclient `people().createContact`).
        Err(FrappeError::not_implemented(
            "insert_contacts_to_google_contacts (Google Contacts sync)",
        ))
    })
}

/// `google_contacts.py:update_contacts_to_google_contacts` (256-300): returns when `not exists(Google Contacts) or
/// doc.modified == doc.creation or not doc.sync_with_google_contacts`; otherwise syncs (D-4).
fn update_contacts_to_google_contacts<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move {
        let same = st.doc.get("modified") == st.doc.get("creation");
        if !google_contacts_exists(ctx, st).await?
            || same
            || !dispatch_flag(st, "sync_with_google_contacts")
        {
            return Ok(None);
        }
        // STUB S-DOC-12: sync of a Contact to Google Contacts (googleapiclient `people().updateContact`).
        Err(FrappeError::not_implemented(
            "update_contacts_to_google_contacts (Google Contacts sync)",
        ))
    })
}

/// `google_calendar.py:insert_event_in_google_calendar`, `update_event_in_google_calendar`, and
/// `delete_event_from_google_calendar`: only the branch without sync.
fn google_calendar<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Out<'a> {
    Box::pin(async move {
        let synced = match ev {
            Event::OnTrash => true,
            Event::AfterInsert => {
                dispatch_flag(st, "sync_with_google_calendar")
                    && !dispatch_flag(st, "pulled_from_google_calendar")
            }
            _ => {
                dispatch_flag(st, "sync_with_google_calendar")
                    && st.doc.get("modified") != st.doc.get("creation")
            }
        };
        let Some(calendar) = st.doc.get("google_calendar").filter(|v| pyval::truthy(v)) else {
            return Ok(None);
        };
        if !synced {
            return Ok(None);
        }
        let push = match ev {
            Event::OnTrash => " AND `push_to_google_calendar`=1",
            _ => "",
        };
        let sql = format!("SELECT `name` FROM `tabGoogle Calendar` WHERE `name`=?{push} LIMIT 1");
        let calendar = calendar.clone();
        if karat_db::sql(&mut ctx.db, &sql, &[calendar])
            .await?
            .is_empty()
        {
            return Ok(None);
        }
        // STUB S-DOC-12: sync of an Event to Google Calendar (googleapiclient `events()`).
        Err(FrappeError::not_implemented(
            "Event sync to Google Calendar",
        ))
    })
}

/// `flow_session.py:on_share_removed` (466-469): only for a DocShare on `Flow Session` (`recheck_live_access`,
/// Flow realtime relay); otherwise a no-op.
fn flow_session_on_share_removed<'a>(
    _ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move {
        let is_flow = st
            .doc
            .get("share_doctype")
            .is_some_and(|v| pyval::as_str(v) == Some("Flow Session"));
        if is_flow {
            // STUB S-DOC-08: `recheck_live_access` of the Flow Session relay (Flow is Permanen (SPEC.md:73), a
            // Studio/Flow non-goal).
            return Err(FrappeError::not_implemented(
                "on_share_removed Flow Session (recheck_live_access)",
            ));
        }
        Ok(None)
    })
}

/// `bool(doc.<field>)`.
fn dispatch_flag(st: &DocState, key: &str) -> bool {
    st.doc.get(key).is_some_and(pyval::truthy)
}

fn sqlite_search_index<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        let hooks = guard::hooks(ctx).await?;
        if !hooks.list("sqlite_search").is_empty() {
            // STUB S-DOC-08: SQLite search index (the `sqlite_search` hook of an app).
            return Err(FrappeError::not_implemented(format!(
                "sqlite_search {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

fn unlink_deleted_document<'a>(_ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        if st.meta().truthy("enable_upload_first_workflow") {
            // STUB S-DOC-17: Attachment Queue (`unlink_deleted_document`).
            return Err(FrappeError::not_implemented(format!(
                "unlink_deleted_document {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

fn evaluate_milestone<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        if LOG_TYPES.contains(&st.doc.doctype.as_str()) {
            return Ok(None);
        }
        guarded(ctx, st, Source::MilestoneTracker).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Every `*` path in frappe's hooks has a row, and there are no duplicate rows.
    #[test]
    fn table_is_complete_and_unique() {
        let mut seen = HashSet::new();
        for row in STAR {
            assert!(seen.insert(row.path), "{}", row.path);
            assert!(row.path.starts_with("frappe."));
            assert!(row.upstream.contains(".py:"));
        }
        let reg = ControllerRegistry::builtin();
        for row in STAR {
            assert!(reg.doc_event_handler(row.path).is_some(), "{}", row.path);
        }
        // Same as frappe's hooks manifest (D-12): every path in `doc_events["*"]` is in the table and vice versa.
        let hooks = karat_sdk::hooks::app_hooks("frappe").expect("hooks frappe");
        let star = hooks
            .dict("doc_events")
            .and_then(|d| d.get("*"))
            .and_then(Json::as_object)
            .expect("doc_events *");
        let mut paths = HashSet::new();
        for (ev, v) in star {
            assert!(Event::from_name(ev).is_some(), "{ev}");
            let items: Vec<&str> = match v {
                Json::String(s) => vec![s.as_str()],
                Json::Array(a) => a.iter().filter_map(Json::as_str).collect(),
                other => panic!("{other}"),
            };
            paths.extend(items);
        }
        assert_eq!(paths, seen);
        // DocType-specific handlers: the path is in frappe's `doc_events[<DocType>]`.
        let all = hooks.dict("doc_events").expect("doc_events");
        for row in DOCTYPE_HANDLERS {
            assert!(reg.doc_event_handler(row.path).is_some(), "{}", row.path);
            let found = all
                .iter()
                .filter(|(dt, _)| dt.as_str() != "*")
                .any(|(_, evs)| {
                    evs.as_object().is_some_and(|m| {
                        m.values().any(|v| match v {
                            Json::String(s) => s == row.path,
                            Json::Array(a) => a.iter().any(|x| x.as_str() == Some(row.path)),
                            _ => false,
                        })
                    })
                });
            assert!(found, "{}", row.path);
        }
    }

    /// Test Ctx on a private DB (`KARAT_TEST_SITES`) as Administrator; `None` when the env is not set.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    async fn state(ctx: &mut Ctx, doctype: &str, values: &[(&str, karat_core::Value)]) -> DocState {
        let values = values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        DocState::from_values(ctx, doctype, values)
            .await
            .expect("from_values")
    }

    fn d4(r: FrappeResult<Option<Json>>) -> String {
        match r {
            Err(e) if e.exc == ExcType::NotImplementedError => e.message.clone(),
            other => panic!("must be D-4: {other:?}"),
        }
    }

    /// ToDo guard (`desk/notifications.py:clear_doctype_notifications` -> `delete_notification_count_for`): the site
    /// key `notification_count:ToDo` is deleted, without D-4 (insert/save/delete/rename of ToDo).
    #[tokio::test]
    async fn todo_notification_count_deleted() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        let key = "notification_count:ToDo";
        ctx.site.cache.set(key, &5, None).await.expect("set");
        let mut st = state(&mut ctx, "ToDo", &[("description", "s7".into())]).await;
        for ev in [
            Event::OnUpdate,
            Event::OnCancel,
            Event::OnTrash,
            Event::AfterRename,
        ] {
            let out = clear_doctype_notifications(&mut ctx, &mut st, ev).await;
            assert!(matches!(out, Ok(None)), "{ev:?}: {out:?}");
        }
        assert!(!ctx.site.cache.exists(key).await.expect("exists"));
    }

    /// Google Contacts guard (`google_contacts.py:insert_contacts_to_google_contacts`/`update_...`): a no-op without an
    /// existing Google Contacts, with `pulled_from_google_contacts`, with `modified == creation` (update), or without
    /// `sync_with_google_contacts`; otherwise D-4. The test Google Contacts row lives in a transaction that is rolled
    /// back.
    #[tokio::test]
    async fn google_contacts_conditional_no_op() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        use karat_core::Value as V;
        let mut plain = state(&mut ctx, "Contact", &[("first_name", "s7".into())]).await;
        assert!(matches!(
            insert_contacts_to_google_contacts(&mut ctx, &mut plain, Event::AfterInsert).await,
            Ok(None)
        ));
        assert!(matches!(
            update_contacts_to_google_contacts(&mut ctx, &mut plain, Event::OnUpdate).await,
            Ok(None)
        ));
        // Google Contacts does not exist: a no-op even when sync is on.
        let mut missing = state(
            &mut ctx,
            "Contact",
            &[
                ("google_contacts", "s7-gc-tidak-ada".into()),
                ("sync_with_google_contacts", V::Int(1)),
            ],
        )
        .await;
        assert!(matches!(
            insert_contacts_to_google_contacts(&mut ctx, &mut missing, Event::AfterInsert).await,
            Ok(None)
        ));
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabGoogle Contacts` (`name`, `creation`, `modified`, `owner`, `modified_by`) VALUES ('s7-gc', NOW(), NOW(), 'Administrator', 'Administrator')",
            &[],
        )
        .await
        .expect("insert Google Contacts");
        let ts = V::from("2026-12-14 07:00:00.000001");
        let mut synced = state(
            &mut ctx,
            "Contact",
            &[
                ("google_contacts", "s7-gc".into()),
                ("sync_with_google_contacts", V::Int(1)),
                ("creation", ts.clone()),
                ("modified", ts.clone()),
            ],
        )
        .await;
        assert!(
            d4(insert_contacts_to_google_contacts(&mut ctx, &mut synced, Event::AfterInsert).await)
                .contains("Google Contacts")
        );
        // update: modified == creation (insert) -> no-op; afterwards D-4.
        assert!(matches!(
            update_contacts_to_google_contacts(&mut ctx, &mut synced, Event::OnUpdate).await,
            Ok(None)
        ));
        synced
            .doc
            .set("modified", V::from("2026-12-14 07:00:01.000001"));
        assert!(
            d4(update_contacts_to_google_contacts(&mut ctx, &mut synced, Event::OnUpdate).await)
                .contains("Google Contacts")
        );
        synced.doc.set("pulled_from_google_contacts", V::Int(1));
        assert!(matches!(
            insert_contacts_to_google_contacts(&mut ctx, &mut synced, Event::AfterInsert).await,
            Ok(None)
        ));
        synced.doc.set("sync_with_google_contacts", V::Int(0));
        assert!(matches!(
            update_contacts_to_google_contacts(&mut ctx, &mut synced, Event::OnUpdate).await,
            Ok(None)
        ));
        ctx.db.rollback_and_chain().await.expect("rollback");
    }

    /// Flow Session guard (`flow_session.py:on_share_removed`): deleting a DocShare of anything but Flow Session is a
    /// no-op.
    #[tokio::test]
    async fn flow_session_share_removed() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        let mut st = state(
            &mut ctx,
            "DocShare",
            &[("share_doctype", "KT Simple".into())],
        )
        .await;
        assert!(matches!(
            flow_session_on_share_removed(&mut ctx, &mut st, Event::OnTrash).await,
            Ok(None)
        ));
        st.doc
            .set("share_doctype", karat_core::Value::from("Flow Session"));
        assert!(
            d4(flow_session_on_share_removed(&mut ctx, &mut st, Event::OnTrash).await)
                .contains("Flow Session")
        );
    }
}
