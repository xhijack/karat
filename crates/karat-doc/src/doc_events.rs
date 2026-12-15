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

/// Handler `doc_events` khusus DocType frappe (`hooks.py:doc_events` "Contact", "DocShare") yang dipagari M5 S7
/// (plan S7 "Pagar `doc_events` DocType M5"): no-op bersyarat seperti [`STAR`]; di luar syaratnya D-4.
pub const DOCTYPE_HANDLERS: [StarHandler; 3] = [
    StarHandler {
        path: "frappe.integrations.doctype.google_contacts.google_contacts.insert_contacts_to_google_contacts",
        upstream: "integrations/doctype/google_contacts/google_contacts.py:213",
        noop_when: "Google Contacts doc.google_contacts tidak ada, pulled_from_google_contacts, atau sync_with_google_contacts falsy",
        handler: insert_contacts_to_google_contacts,
    },
    StarHandler {
        path: "frappe.integrations.doctype.google_contacts.google_contacts.update_contacts_to_google_contacts",
        upstream: "integrations/doctype/google_contacts/google_contacts.py:256",
        noop_when: "Google Contacts doc.google_contacts tidak ada, modified == creation, atau sync_with_google_contacts falsy",
        handler: update_contacts_to_google_contacts,
    },
    StarHandler {
        path: "frappe.flow.doctype.flow_session.flow_session.on_share_removed",
        upstream: "flow/doctype/flow_session/flow_session.py:466",
        noop_when: "share_doctype bukan Flow Session",
        handler: flow_session_on_share_removed,
    },
];

/// Daftarkan [`STAR`] dan [`DOCTYPE_HANDLERS`] ke registri.
pub fn register(reg: &mut ControllerRegistry) {
    for row in STAR.into_iter().chain(DOCTYPE_HANDLERS) {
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

/// `desk/notifications.py:get_filters_for(doctype)` (234-238) atas `get_notification_config()` frappe
/// (`frappe/core/notifications.py` 7-16): filter "open" per DocType; nilai string (nama fungsi) -> None. Hook
/// `notification_config` app lain (digabung upstream) dijawab D-4. Dipakai `get_open_count` (M5 S7).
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
        // STUB S-DOC-12: `notification_config` app lain (`get_notification_config` menggabungkan hook semua app).
        return Err(FrappeError::not_implemented(format!(
            "get_filters_for {doctype}: notification_config app lain"
        )));
    }
    Ok(match doctype {
        "Error Log" => Some(serde_json::json!({"seen": 0})),
        "Communication" => {
            Some(serde_json::json!({"status": "Open", "communication_type": "Communication"}))
        }
        "Workflow Action" => Some(serde_json::json!({"status": "Open"})),
        // ToDo/Event: nama fungsi (`get_things_todo`, `get_todays_events`) -> None; DocType lain: `{}` -> falsy.
        _ => None,
    }
    .and_then(|v| v.as_object().cloned()))
}

/// DocType `for_doctype` yang cabang `delete_notification_count_for`-nya di-port (G3, permintaan 1 S9: insert Error Log
/// aksi massal K-2; M5 S7: ToDo, pagar `doc_events` DocType M5). Communication, Event, dan Workflow Action tetap D-4
/// S-DOC-12 (controller M6).
const NOTIFICATION_COUNT_PORTED: [&str; 2] = ["Error Log", "ToDo"];

/// `desk/notifications.py:clear_doctype_notifications` (165-176): DocType di `get_notification_config().for_doctype`
/// -> `delete_notification_count_for` (161-162) = `frappe.cache.delete_key("notification_count:<dt>")`, kunci yang
/// ditulis `get_notification_info` (M5 S14) per grup [`karat_core::cache::NOTIFICATION_COUNT_GROUPS`]. Saringan
/// `subscribed_documents` (`get_notification_config` user sesi) upstream hanya menentukan apakah kunci dihapus; Karat
/// menghapusnya untuk DocType [`NOTIFICATION_COUNT_PORTED`] tanpa melihat langganan (hanya lebih segar).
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

/// `make_perm_log` (`permission_log.py` 34-40, `on_update` dan `after_delete`): `hasattr(doc,
/// "get_permission_log_options")`. Key klien bernama sama ada di `__dict__`, jadi `hasattr` benar dan pemanggilannya
/// `TypeError`. Kelas controller Rust -> [`crate::perm_log::make_perm_log`]; kelas inti tanpa controller Rust yang
/// punya method itu (manifest `perm_log`) atau kelas dasar lain: D-4.
fn make_perm_log<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Out<'a> {
    Box::pin(async move {
        if let Some(v) = st.doc.fields.get("get_permission_log_options") {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not callable", pyval::py_type_name(v)),
            ));
        }
        // Kelas controller Rust: `get_permission_log_options` lewat `DocController::perm_log_options` (Report K-1;
        // controller M5 lain), jalur umum `crate::perm_log` (M5 S7).
        if crate::perm_log::make_perm_log(ctx, st, ev).await? {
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

/// `frappe.db.exists("Google Contacts", {"name": doc.google_contacts})`: nilai None/kosong tidak pernah cocok (`name`
/// tidak pernah NULL/kosong), jadi tanpa query; selain itu satu `SELECT` baca saja.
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

/// `google_contacts.py:insert_contacts_to_google_contacts` (213-253): keluar bila `not exists(Google Contacts) or
/// doc.pulled_from_google_contacts or not doc.sync_with_google_contacts`; selain itu sinkron ke Google API (D-4).
/// Tanpa pagar ini job `create_contact` sesudah setiap insert User gagal D-4 di worker (plan S7).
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
        // STUB S-DOC-12: sinkron Contact ke Google Contacts (googleapiclient `people().createContact`).
        Err(FrappeError::not_implemented(
            "insert_contacts_to_google_contacts (sinkron Google Contacts)",
        ))
    })
}

/// `google_contacts.py:update_contacts_to_google_contacts` (256-300): keluar bila `not exists(Google Contacts) or
/// doc.modified == doc.creation or not doc.sync_with_google_contacts`; selain itu sinkron (D-4).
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
        // STUB S-DOC-12: sinkron Contact ke Google Contacts (googleapiclient `people().updateContact`).
        Err(FrappeError::not_implemented(
            "update_contacts_to_google_contacts (sinkron Google Contacts)",
        ))
    })
}

/// `flow_session.py:on_share_removed` (466-469): hanya untuk DocShare atas `Flow Session` (`recheck_live_access`,
/// relay realtime Flow); selain itu no-op.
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
            // STUB S-DOC-08: `recheck_live_access` relay Flow Session (Flow Permanen (SPEC.md:73), non-goal Studio/Flow).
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
        // Handler khusus DocType: path ada di `doc_events[<DocType>]` frappe.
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

    /// Ctx uji atas DB pribadi (`KARAT_TEST_SITES`) sebagai Administrator; `None` bila env tidak ada.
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
            other => panic!("harus D-4: {other:?}"),
        }
    }

    /// Pagar ToDo (`desk/notifications.py:clear_doctype_notifications` -> `delete_notification_count_for`): kunci
    /// `notification_count:ToDo` site dihapus, tanpa D-4 (insert/simpan/hapus/rename ToDo).
    #[tokio::test]
    async fn todo_notification_count_dihapus() {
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
        // Communication tetap D-4 (controller M6).
        let mut st = state(&mut ctx, "Communication", &[]).await;
        assert!(
            d4(clear_doctype_notifications(&mut ctx, &mut st, Event::OnUpdate).await)
                .contains("Communication")
        );
    }

    /// Pagar Google Contacts (`google_contacts.py:insert_contacts_to_google_contacts`/`update_...`): no-op tanpa
    /// Google Contacts yang ada, bila `pulled_from_google_contacts`, bila `modified == creation` (update), atau tanpa
    /// `sync_with_google_contacts`; selain itu D-4. Baris Google Contacts uji di transaksi yang di-rollback.
    #[tokio::test]
    async fn google_contacts_no_op_bersyarat() {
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
        // Google Contacts tidak ada: no-op walau sync menyala.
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
        // update: modified == creation (insert) -> no-op; sesudahnya D-4.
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

    /// Pagar Flow Session (`flow_session.py:on_share_removed`): hapus DocShare selain Flow Session no-op.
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
