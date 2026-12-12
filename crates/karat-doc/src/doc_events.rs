//! Handler `doc_events["*"]` bawaan frappe (`frappe/hooks.py:doc_events` 220–259) sebagai tabel no-op bersyarat
//! (M3-D3). Setiap baris [`STAR`] menyebut path handler, `path:baris` upstream, dan syarat yang membuatnya no-op.
//! Syarat berupa konfigurasi DB (Workflow, Assignment Rule, Flow Trigger, ...) dibaca dari hasil [`guard`] yang
//! di-cache; syarat lain (field Attach, hook `sqlite_search`, `get_permission_log_options`) diperiksa di sini.
//! Bila syaratnya tidak terpenuhi, handler menjawab D-4 alih-alih diam-diam melewati efek sampingnya.
//!
//! Handler didaftarkan ke registri ([`register`], dipanggil [`crate::controller::ControllerRegistry::builtin`]);
//! [`crate::dispatch::run_method`] memanggilnya dalam urutan manifest hooks.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocEventHandler, Event};
use crate::guard::{self, Source};
use crate::pyval;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;

/// Satu baris tabel handler `*`.
#[derive(Debug, Clone, Copy)]
pub struct StarHandler {
    /// Path bertitik di `hooks.py`.
    pub path: &'static str,
    /// `file:baris` definisi fungsi upstream (relatif paket `frappe/`).
    pub upstream: &'static str,
    /// Syarat no-op (dokumentasi).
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

/// Tabel handler `*` frappe v16.63.1.
pub const STAR: [StarHandler; 12] = [
    StarHandler {
        path: "frappe.flow.triggers.dispatch",
        upstream: "flow/triggers/triggers.py:20",
        noop_when: "event di luar DOC_EVENTS, DocType Flow, atau tanpa Flow Trigger aktif (guard)",
        handler: flow_dispatch,
    },
    StarHandler {
        path: "frappe.desk.notifications.clear_doctype_notifications",
        upstream: "desk/notifications.py:165",
        noop_when: "DocType tidak ada di notification_config.for_doctype",
        handler: clear_doctype_notifications,
    },
    StarHandler {
        path: "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
        upstream: "workflow/doctype/workflow_action/workflow_action.py:92",
        noop_when: "tanpa Workflow aktif untuk DocType (guard)",
        handler: process_workflow_actions,
    },
    StarHandler {
        path: "frappe.core.doctype.file.utils.attach_files_to_document",
        upstream: "core/doctype/file/utils.py:339",
        noop_when: "tidak ada field Attach/Attach Image yang berubah dengan nilai /files, /private/files, http(s)://",
        handler: attach_files_to_document,
    },
    StarHandler {
        path: "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
        upstream: "automation/doctype/assignment_rule/assignment_rule.py:278",
        noop_when: "log_types, atau tanpa Assignment Rule aktif (guard)",
        handler: assignment_rule_apply,
    },
    StarHandler {
        path: "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
        upstream: "automation/doctype/assignment_rule/assignment_rule.py:378",
        noop_when: "tanpa Assignment Rule aktif (guard)",
        handler: assignment_rule_update_due_date,
    },
    StarHandler {
        path: "frappe.core.doctype.user_type.user_type.apply_permissions_for_non_standard_user_type",
        upstream: "core/doctype/user_type/user_type.py:264",
        noop_when: "tanpa User Type non-standar (guard)",
        handler: apply_permissions_for_non_standard_user_type,
    },
    StarHandler {
        path: "frappe.core.doctype.permission_log.permission_log.make_perm_log",
        upstream: "core/doctype/permission_log/permission_log.py:34",
        noop_when: "dokumen tanpa atribut get_permission_log_options",
        handler: make_perm_log,
    },
    StarHandler {
        path: "frappe.search.sqlite_search.update_doc_index",
        upstream: "search/sqlite_search.py:1954",
        noop_when: "hook sqlite_search kosong",
        handler: sqlite_search_index,
    },
    StarHandler {
        path: "frappe.search.sqlite_search.delete_doc_index",
        upstream: "search/sqlite_search.py:1983",
        noop_when: "hook sqlite_search kosong",
        handler: sqlite_search_index,
    },
    StarHandler {
        path: "frappe.core.doctype.attachment_queue.attachment_queue.unlink_deleted_document",
        upstream: "core/doctype/attachment_queue/attachment_queue.py:129",
        noop_when: "meta tanpa enable_upload_first_workflow",
        handler: unlink_deleted_document,
    },
    StarHandler {
        path: "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone",
        upstream: "automation/doctype/milestone_tracker/milestone_tracker.py:45",
        noop_when: "log_types, atau tanpa Milestone Tracker aktif (guard)",
        handler: evaluate_milestone,
    },
];

/// Daftarkan [`STAR`] ke registri.
pub fn register(reg: &mut ControllerRegistry) {
    for row in STAR {
        reg.doc_event(row.path, row.handler);
    }
}

type Out<'a> = BoxFuture<'a, FrappeResult<Option<Json>>>;

/// Handler no-op selama sumber konfigurasi `src` tidak aktif untuk DocType ini.
async fn guarded(ctx: &mut Ctx, st: &DocState, src: Source) -> FrappeResult<Option<Json>> {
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

/// `frappe.core.notifications.get_notification_config` (satu-satunya `notification_config` frappe).
const NOTIFICATION_FOR_DOCTYPE: [&str; 5] = [
    "Error Log",
    "Communication",
    "ToDo",
    "Event",
    "Workflow Action",
];

/// DocType `for_doctype` yang cabang `delete_notification_count_for`-nya di-port (G3, permintaan 1 S9: insert Error Log
/// aksi massal K-2). DocType `for_doctype` lain tetap D-4 S-DOC-12.
const NOTIFICATION_COUNT_PORTED: [&str; 1] = ["Error Log"];

/// `desk/notifications.py:clear_doctype_notifications` (165-176): DocType di `get_notification_config().for_doctype`
/// -> `delete_notification_count_for` (161-162) = `frappe.cache.delete_key("notification_count:<dt>")`. Karat tidak
/// pernah menulis kunci itu (`get_notification_info` belum di-port), jadi penghapusan kunci berprefiks site di Redis
/// Karat setara; saringan `subscribed_documents` (`get_notification_config` per user) hanya menentukan apakah kunci
/// yang tidak ada itu dihapus, tanpa beda terlihat.
fn clear_doctype_notifications<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        let hooks = guard::hooks(ctx).await?;
        let foreign = hooks
            .strs("notification_config")
            .into_iter()
            .any(|p| p != "frappe.core.notifications.get_notification_config");
        let doctype = st.doc.doctype.as_str();
        if !foreign && NOTIFICATION_COUNT_PORTED.contains(&doctype) {
            let key = format!("notification_count:{doctype}");
            ctx.site.cache.delete(&[key.as_str()]).await?;
            return Ok(None);
        }
        if foreign || NOTIFICATION_FOR_DOCTYPE.contains(&doctype) {
            // STUB S-DOC-12: `delete_notification_count_for` (Redis `notification_count:<dt>`) dan
            // `notification_config` app lain.
            return Err(FrappeError::not_implemented(format!(
                "clear_doctype_notifications {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

fn process_workflow_actions<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move { guarded(ctx, st, Source::Workflow).await })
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
    Box::pin(async move { guarded(ctx, st, Source::AssignmentRule).await })
}

fn apply_permissions_for_non_standard_user_type<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _ev: Event,
) -> Out<'a> {
    Box::pin(async move { guarded(ctx, st, Source::UserType).await })
}

/// `make_perm_log`: `hasattr(doc, "get_permission_log_options")`. Key klien bernama sama ada di `__dict__`, jadi
/// `hasattr` benar dan pemanggilannya `TypeError`.
fn make_perm_log<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        if let Some(v) = st.doc.fields.get("get_permission_log_options") {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not callable", pyval::py_type_name(v)),
            ));
        }
        // Report (controller sempit `Ported`, K-1, S9 W8): `get_permission_log_options` -> `{"fields": ["roles"]}`
        // (`core/doctype/permission_log/permission_log.py:make_perm_log`; permintaan 2 S9, dipasang G3).
        if st.doc.doctype == crate::report::DOCTYPE {
            crate::report::make_perm_log(ctx, st).await?;
            return Ok(None);
        }
        let manifest = crate::controller::core_manifest()?;
        if manifest
            .get(&st.doc.doctype)
            .is_some_and(|c| c.perm_log || c.bases.iter().any(|b| b != "Document"))
        {
            // STUB S-DOC-12: Permission Log untuk DocType inti (`get_permission_log_options`).
            return Err(FrappeError::not_implemented(format!(
                "make_perm_log {}",
                st.doc.doctype
            )));
        }
        Ok(None)
    })
}

fn sqlite_search_index<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
    Box::pin(async move {
        let hooks = guard::hooks(ctx).await?;
        if !hooks.list("sqlite_search").is_empty() {
            // STUB S-DOC-08: indeks SQLite search (hook `sqlite_search` app).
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

    /// Setiap path `*` di hooks frappe punya baris, dan tidak ada baris ganda.
    #[test]
    fn tabel_lengkap_dan_unik() {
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
        // Sama dengan manifest hooks frappe (D-12): setiap path di `doc_events["*"]` ada di tabel dan sebaliknya.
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
    }
}
