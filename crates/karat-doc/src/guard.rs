//! Pagar fail-closed untuk efek samping simpan yang belum di-port (STUB S-DOC-08). Upstream menjalankannya dari
//! `Document.run_method` (`run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`,
//! `run_automations`) dan dari hook `doc_events["*"]` bawaan frappe (`assignment_rule.apply`,
//! `milestone_tracker.evaluate_milestone`, `process_workflow_actions`, `flow.triggers.dispatch`,
//! `apply_permissions_for_non_standard_user_type`, `attach_files_to_document`), plus `update_global_search`.
//! Semuanya no-op bila tidak ada baris konfigurasi untuk DocType itu; Karat menolak simpan (D-4) bila ada,
//! daripada diam-diam melewatinya.

use crate::controller::{self, Use};
use karat_core::{Ctx, DocMeta, FrappeError, FrappeResult, Value};

/// Satu query: konfigurasi aktif yang akan membuat upstream melakukan sesuatu saat DocType ini disimpan.
const GUARD_SQL: &str = "\
SELECT 'Notification' AS `src` FROM `tabNotification` WHERE `enabled` = 1 AND `document_type` = ? \
UNION ALL SELECT 'Webhook' FROM `tabWebhook` WHERE `enabled` = 1 AND `webhook_doctype` = ? \
UNION ALL SELECT 'Server Script' FROM `tabServer Script` WHERE `disabled` = 0 AND `script_type` = 'DocType Event' AND `reference_doctype` = ? \
UNION ALL SELECT 'Automation Flow' FROM `tabAutomation Flow` WHERE `enabled` = 1 AND `document_type` = ? \
UNION ALL SELECT 'Assignment Rule' FROM `tabAssignment Rule` WHERE `disabled` = 0 AND `document_type` = ? \
UNION ALL SELECT 'Milestone Tracker' FROM `tabMilestone Tracker` WHERE `disabled` = 0 AND `document_type` = ? \
UNION ALL SELECT 'Workflow' FROM `tabWorkflow` WHERE `is_active` = 1 AND `document_type` = ? \
UNION ALL SELECT 'Flow Trigger' FROM `tabFlow Trigger` WHERE `enabled` = 1 AND `event` = 'DocType Event' AND `target_doctype` = ? \
UNION ALL SELECT 'User Type' FROM `tabUser Type` WHERE `is_standard` = 0 \
LIMIT 1";

/// Periksa sebelum insert/update: controller, `doc_events` khusus DocType, global search, field Attach, dan
/// konfigurasi otomasi di DB.
pub async fn check_save(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    if !controller::is_plain(meta, use_) {
        // STUB S-DOC-01: controller Python DocType ini belum di-port.
        return Err(FrappeError::not_implemented(format!(
            "simpan {} (controller Python)",
            meta.name
        )));
    }
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if hooks
        .dict("doc_events")
        .is_some_and(|d| d.contains_key(&meta.name))
    {
        // STUB S-DOC-08: hook doc_events khusus DocType.
        return Err(FrappeError::not_implemented(format!(
            "doc_events untuk {}",
            meta.name
        )));
    }
    let searchable = meta.truthy("show_name_in_global_search")
        || meta.fields.iter().any(|f| f.truthy("in_global_search"));
    let attach = meta
        .fields
        .iter()
        .any(|f| matches!(f.fieldtype(), "Attach" | "Attach Image"));
    if searchable || attach {
        // STUB S-DOC-08: update_global_search, attach_files_to_document.
        return Err(FrappeError::not_implemented(format!(
            "simpan {} (global search atau field Attach)",
            meta.name
        )));
    }
    let dt = Value::from(meta.name.as_str());
    let params: Vec<Value> = std::iter::repeat_n(dt, 8).collect();
    let rows = karat_db::sql(&mut ctx.db, GUARD_SQL, &params).await?;
    if let Some(row) = rows.first() {
        let src = row.get("src").map(crate::pyval::cstr).unwrap_or_default();
        // STUB S-DOC-08: Notification, Webhook, Server Script, otomasi, Workflow, User Type non-standar.
        return Err(FrappeError::not_implemented(format!(
            "simpan {} dengan {src} aktif",
            meta.name
        )));
    }
    Ok(())
}
