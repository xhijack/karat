//! Document collaboration M5 S14 (FR-DESK-7, `docs/m5/plan.md` section 3.2 S14, M5-D13):
//!
//! - [`notification`]: `frappe/desk/doctype/notification_log/notification_log.py` (`enqueue_create_notification`,
//!   job `make_notification_logs`, `get_title`/`get_title_html`).
//! - [`follow`]: `frappe/desk/form/document_follow.py` (`_follow_document`, `_unfollow_document`,
//!   `is_document_followed`).
//! - [`mentions`]: `frappe/desk/notifications.py` (`extract_mentions`, `notify_mentions`; M5 S19).

pub mod follow;
pub mod mentions;
pub mod notification;

use crate::controller::ControllerRegistry;

/// Registration of the timeline I controller statuses (one line in [`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    // Document Follow `Plain`: class `DocumentFollow(Document): pass` (manifest without hook/init/override),
    // inserted by `document_follow.py:_follow_document` (M5-D17).
    reg.plain("Document Follow");
    crate::notification_log::register(reg);
    crate::docshare::register(reg);
    crate::todo::register(reg);
}
