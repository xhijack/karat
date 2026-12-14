//! Kolaborasi dokumen M5 S14 (FR-DESK-7, `docs/m5/plan.md` bagian 3.2 S14, M5-D13):
//!
//! - [`notification`]: `frappe/desk/doctype/notification_log/notification_log.py` (`enqueue_create_notification`,
//!   job `make_notification_logs`, `get_title`/`get_title_html`).
//! - [`follow`]: `frappe/desk/form/document_follow.py` (`_follow_document`, `_unfollow_document`,
//!   `is_document_followed`).

pub mod follow;
pub mod notification;
