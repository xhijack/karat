//! `Document._action` dan `Document.flags` (`frappe/model/document.py`, docs/m3/lifecycle.md 2.15) untuk dokumen yang
//! sedang diproses lifecycle. Bentuknya dikunci kontrak M3 (`docs/m3/interfaces.md` bagian 6).
//!
//! Flag dari klien tidak pernah masuk ke sini: `flags` termasuk `RESERVED_KEYWORDS` di `Document.update`, dan REST
//! v1/v2 `update_doc` serta `bulk_update` membuang key `flags`. Flag hanya diset kode Karat (insert internal, API).
//!
//! `ignore_linked_doctypes` **bukan** flag: upstream membacanya sebagai atribut dokumen (`doc.get(...)`,
//! `model/delete_doc.py:get_linked_docs`), yang bisa diisi klien lewat `Document.update`. Karat membacanya dari
//! `DocState::doc` ([`crate::backlinks::IGNORE_LINKED_DOCTYPES`]); controller Rust yang meniru
//! `self.ignore_linked_doctypes = (...)` menulis key itu ke dokumen (temuan review L2-01).

use crate::controller::Use;
use serde_json::Value as Json;

/// `self._action`: diisi `check_docstatus_transition` (`document.py` 1373–1422) dan `discard` (1677).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Save,
    Submit,
    UpdateAfterSubmit,
    Cancel,
    Discard,
}

impl Action {
    /// Nilai string upstream (`"save"`, `"submit"`, `"update_after_submit"`, `"cancel"`, `"discard"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Save => "save",
            Action::Submit => "submit",
            Action::UpdateAfterSubmit => "update_after_submit",
            Action::Cancel => "cancel",
            Action::Discard => "discard",
        }
    }
}

/// `doc.flags` yang dibaca lifecycle (lifecycle.md 2.15). `Default`: semua `false`/kosong kecuali `notify_update`
/// (`Document.notify_update` hanya dilewati bila `flags.notify_update is False`).
#[derive(Debug, Clone, PartialEq)]
pub struct DocFlags {
    /// Melewati `check_permission`, transisi izin kedua, `validate_higher_perm_levels`, cek hapus.
    pub ignore_permissions: bool,
    /// Melewati event `validate`/`before_save`/`before_submit`/`before_cancel`/`before_update_after_submit` dan
    /// `set_title_field`; `before_validate` dan `_validate()` tetap jalan.
    pub ignore_validate: bool,
    /// `_validate_mandatory` dilewati.
    pub ignore_mandatory: bool,
    /// `_validate_links` dan `check_no_back_links_exist` dilewati.
    pub ignore_links: bool,
    /// `save_version` dilewati. `save()` menimpanya dengan `frappe.in_test` (selalu `false` di Karat).
    pub ignore_version: bool,
    /// `validate_update_after_submit` dilewati.
    pub ignore_validate_update_after_submit: bool,
    /// Child DocType yang tidak di-DELETE di `update_child_table`.
    pub ignore_children_type: Vec<String>,
    /// Mempertahankan `modified`/`creation` yang ada.
    pub keep_user_and_timestamp: bool,
    /// `False` melewati `notify_update` di post-save.
    pub notify_update: bool,
    /// `set_new_name` dilewati (nama sudah diset, mis. v2 `create_doc`).
    pub name_set: bool,
    /// Sedang di dalam `insert()` (dibaca `run_notifications` dan controller).
    pub in_insert: bool,
    /// Sedang dihapus (`delete_doc`).
    pub in_delete: bool,
    /// `delete_doc(ignore_on_trash=True)`.
    pub ignore_on_trash: bool,
    /// `delete_doc(force=True)`.
    pub force_delete: bool,
    /// `flags.updater_reference` (masuk diff Version; membuat Version untuk insert).
    pub updater_reference: Option<Json>,
    /// `flags.via_data_import` (kolom `data_import` diff Version).
    pub via_data_import: Option<Json>,
    /// `flags.notifications_executed` (`run_notifications`).
    pub notifications_executed: Vec<String>,
    /// Pemakaian registri untuk `insert` (ADR 0004 varian D+, K6): `None` = [`Use::Save`]. Insert internal Karat
    /// (`save_version`, feed Comment `Deleted`) memasang `Some(Use::InternalInsert)` bersama `ignore_permissions`,
    /// sehingga DocType `Internal` lolos pagar status tanpa daftar nama DocType di `lifecycle.rs`.
    pub internal_use: Option<Use>,
    /// Atribut instance controller File (`content`, `decode`, `flags.new_file`, `flags.original_*`; S10, M4-D9).
    pub file: crate::file::FileFlags,
    /// `flags.ignore_save_passwords` (`model/document.py:_save_passwords` 3479-3484). Kerangka M5-D1 e (S1), ditegakkan
    /// S8 di `validate.rs:save_passwords_doc` untuk dokumen induk; baris child memakai flag miliknya sendiri di upstream
    /// (`d._save_passwords()`), jadi di Karat selalu [`IgnoreSavePasswords::No`].
    pub ignore_save_passwords: IgnoreSavePasswords,
}

/// Nilai `flags.ignore_save_passwords`: `True` (tidak ada field Password yang disimpan) atau daftar fieldname yang
/// dilewati (mis. `User.__setup__`: `["new_password"]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum IgnoreSavePasswords {
    /// Tanpa flag (bawaan): semua field Password disimpan.
    #[default]
    No,
    /// `flags.ignore_save_passwords is True`.
    All,
    /// `flags.ignore_save_passwords = [fieldname, ...]`.
    Fields(Vec<String>),
}

impl Default for DocFlags {
    fn default() -> Self {
        Self {
            ignore_permissions: false,
            ignore_validate: false,
            ignore_mandatory: false,
            ignore_links: false,
            ignore_version: false,
            ignore_validate_update_after_submit: false,
            ignore_children_type: Vec::new(),
            keep_user_and_timestamp: false,
            notify_update: true,
            name_set: false,
            in_insert: false,
            in_delete: false,
            ignore_on_trash: false,
            force_delete: false,
            updater_reference: None,
            via_data_import: None,
            notifications_executed: Vec::new(),
            internal_use: None,
            file: crate::file::FileFlags::default(),
            ignore_save_passwords: IgnoreSavePasswords::No,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_teks_upstream() {
        let all = [
            (Action::Save, "save"),
            (Action::Submit, "submit"),
            (Action::UpdateAfterSubmit, "update_after_submit"),
            (Action::Cancel, "cancel"),
            (Action::Discard, "discard"),
        ];
        for (a, s) in all {
            assert_eq!(a.as_str(), s);
        }
    }

    #[test]
    fn default_notify_update_true() {
        let f = DocFlags::default();
        assert!(f.notify_update);
        assert!(!f.ignore_permissions && !f.name_set && !f.in_insert);
        assert!(f.ignore_children_type.is_empty() && f.updater_reference.is_none());
        assert_eq!(f.internal_use, None);
        assert_eq!(f.ignore_save_passwords, IgnoreSavePasswords::No);
    }
}
