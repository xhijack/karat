//! Scheduled Job Log `Plain` (M5 S11, M5-D17, FR-JOB-3; `frappe/core/doctype/scheduled_job_log/scheduled_job_log.py`):
//! the class `ScheduledJobLog(Document)` has no hooks and no `__setup__` (core controller manifest: `hooks` is empty,
//! only `@staticmethod clear_old_logs`, called by `log_settings.run_log_clean_up` in M6). Its rows are inserted by
//! `ScheduledJobType.update_scheduler_log` (`insert(ignore_permissions=True)`, the initial status is the first Select
//! option `Scheduled`, then `db_set("status", "Start"/"Complete"/"Failed")` without Select validation) in
//! [`crate::scheduled_job_type`], and deleted by `ScheduledJobType.on_trash`.

use crate::controller::ControllerRegistry;

/// DocType name.
pub const DOCTYPE: &str = "Scheduled Job Log";

/// Promotion to `Plain` (ADR 0004 item 7).
pub fn register(reg: &mut ControllerRegistry) {
    reg.plain(DOCTYPE);
}
