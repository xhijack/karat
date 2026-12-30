//! Desk form (FR-DESK-3): `frappe.desk.form.load.getdoc` ([`load`]), `docinfo` ([`docinfo`]), and
//! `frappe.desk.form.save.savedocs` ([`save`]). The document lifecycle is in `karat-doc`.

pub mod docinfo;
pub mod linked_docs;
pub mod linked_job;
pub mod linked_with;
pub mod load;
pub mod save;
pub mod viewers;

pub fn register(reg: &mut karat_http::Registry) {
    docinfo::register(reg);
    linked_with::register(reg);
    linked_docs::register(reg);
    linked_job::register(reg);
    load::register(reg);
    save::register(reg);
    viewers::register(reg);
}
