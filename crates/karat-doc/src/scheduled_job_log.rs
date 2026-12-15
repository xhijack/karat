//! Scheduled Job Log `Plain` (M5 S11, M5-D17, FR-JOB-3; `frappe/core/doctype/scheduled_job_log/scheduled_job_log.py`):
//! kelas `ScheduledJobLog(Document)` tanpa hook maupun `__setup__` (manifest controller inti: `hooks` kosong, hanya
//! `@staticmethod clear_old_logs`, dipanggil `log_settings.run_log_clean_up` di M6). Baris disisipkan
//! `ScheduledJobType.update_scheduler_log` (`insert(ignore_permissions=True)`, status awal opsi Select pertama
//! `Scheduled`, lalu `db_set("status", "Start"/"Complete"/"Failed")` tanpa validasi Select) di
//! [`crate::scheduled_job_type`], dan dihapus `ScheduledJobType.on_trash`.

use crate::controller::ControllerRegistry;

/// Nama DocType.
pub const DOCTYPE: &str = "Scheduled Job Log";

/// Promosi `Plain` (ADR 0004 butir 7).
pub fn register(reg: &mut ControllerRegistry) {
    reg.plain(DOCTYPE);
}
