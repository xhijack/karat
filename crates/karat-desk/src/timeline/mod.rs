//! Method whitelisted timeline I (M5 S14, FR-DESK-7, `docs/m5/plan.md` bagian 3.2 S14), satu modul per file upstream:
//!
//! - [`follow`]: `frappe/desk/form/document_follow.py` (`update_follow`, `follow_document`, `unfollow_document`).

pub mod follow;

pub fn register(reg: &mut karat_http::Registry) {
    follow::register(reg);
}
