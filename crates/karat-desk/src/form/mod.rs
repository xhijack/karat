//! Form Desk (FR-DESK-3): `frappe.desk.form.load.getdoc` ([`load`]), `docinfo` ([`docinfo`]), dan
//! `frappe.desk.form.save.savedocs` ([`save`]). Lifecycle dokumen ada di `karat-doc`.

pub mod docinfo;
pub mod linked_with;
pub mod load;
pub mod save;
pub mod viewers;

pub fn register(reg: &mut karat_http::Registry) {
    docinfo::register(reg);
    linked_with::register(reg);
    load::register(reg);
    save::register(reg);
    viewers::register(reg);
}
