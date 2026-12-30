//! `Document._action` and `Document.flags` (`frappe/model/document.py`, docs/m3/lifecycle.md 2.15) for the document
//! that the lifecycle is processing. Its shape is locked by the M3 contract (`docs/m3/interfaces.md` section 6).
//!
//! Flags from the client never get in here: `flags` is one of the `RESERVED_KEYWORDS` in `Document.update`, and
//! REST v1/v2 `update_doc` and `bulk_update` drop the key `flags`. Flags are only set by Karat code (internal
//! inserts, API).
//!
//! `ignore_linked_doctypes` is **not** a flag: upstream reads it as a document attribute (`doc.get(...)`,
//! `model/delete_doc.py:get_linked_docs`), which the client can fill through `Document.update`. Karat reads it from
//! `DocState::doc` ([`crate::backlinks::IGNORE_LINKED_DOCTYPES`]); a Rust controller that replicates
//! `self.ignore_linked_doctypes = (...)` writes that key to the document (review finding L2-01).

use crate::controller::Use;
use serde_json::Value as Json;

/// `self._action`: set by `check_docstatus_transition` (`document.py` 1373–1422) and `discard` (1677).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Save,
    Submit,
    UpdateAfterSubmit,
    Cancel,
    Discard,
}

impl Action {
    /// Upstream string value (`"save"`, `"submit"`, `"update_after_submit"`, `"cancel"`, `"discard"`).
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

/// `doc.flags` read by the lifecycle (lifecycle.md 2.15). `Default`: all `false`/empty except `notify_update`
/// (`Document.notify_update` is skipped only when `flags.notify_update is False`).
#[derive(Debug, Clone, PartialEq)]
pub struct DocFlags {
    /// Skips `check_permission`, the second permission of a transition, `validate_higher_perm_levels`, the delete
    /// check.
    pub ignore_permissions: bool,
    /// Skips the events `validate`/`before_save`/`before_submit`/`before_cancel`/`before_update_after_submit` and
    /// `set_title_field`; `before_validate` and `_validate()` still run.
    pub ignore_validate: bool,
    /// `_validate_mandatory` is skipped.
    pub ignore_mandatory: bool,
    /// `_validate_links` and `check_no_back_links_exist` are skipped.
    pub ignore_links: bool,
    /// `save_version` is skipped. `save()` overwrites it with `frappe.in_test` (always `false` in Karat).
    pub ignore_version: bool,
    /// `validate_update_after_submit` is skipped.
    pub ignore_validate_update_after_submit: bool,
    /// Child DocTypes that `update_child_table` does not DELETE.
    pub ignore_children_type: Vec<String>,
    /// Keeps the existing `modified`/`creation`.
    pub keep_user_and_timestamp: bool,
    /// `False` skips `notify_update` in post-save.
    pub notify_update: bool,
    /// `set_new_name` is skipped (the name is already set, e.g. v2 `create_doc`).
    pub name_set: bool,
    /// Inside `insert()` (read by `run_notifications` and controllers).
    pub in_insert: bool,
    /// Being deleted (`delete_doc`).
    pub in_delete: bool,
    /// `delete_doc(ignore_on_trash=True)`.
    pub ignore_on_trash: bool,
    /// `delete_doc(force=True)`.
    pub force_delete: bool,
    /// `flags.updater_reference` (goes into the Version diff; creates a Version for an insert).
    pub updater_reference: Option<Json>,
    /// `flags.via_data_import` (column `data_import` of the Version diff).
    pub via_data_import: Option<Json>,
    /// `flags.notifications_executed` (`run_notifications`).
    pub notifications_executed: Vec<String>,
    /// Registry use for `insert` (ADR 0004 variant D+, K6): `None` = [`Use::Save`]. Karat's internal inserts
    /// (`save_version`, the `Deleted` feed Comment) set `Some(Use::InternalInsert)` together with `ignore_permissions`,
    /// so that an `Internal` DocType passes the status guard without a list of DocType names in `lifecycle.rs`.
    pub internal_use: Option<Use>,
    /// Instance attributes of the File controller (`content`, `decode`, `flags.new_file`, `flags.original_*`; S10,
    /// M4-D9).
    pub file: crate::file::FileFlags,
    /// `flags.ignore_save_passwords` (`model/document.py:_save_passwords` 3479-3484). Skeleton M5-D1 e (S1), enforced
    /// by S8 in `validate.rs:save_passwords_doc` for the parent document; child rows use their own flag upstream
    /// (`d._save_passwords()`), so in Karat it is always [`IgnoreSavePasswords::No`].
    pub ignore_save_passwords: IgnoreSavePasswords,
    /// `flags.skip_add_signature`: the Communication content is already complete, without an extra signature
    /// (composer).
    pub skip_add_signature: bool,
}

/// Value of `flags.ignore_save_passwords`: `True` (no Password field is saved) or a list of fieldnames that are
/// skipped (e.g. `User.__setup__`: `["new_password"]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum IgnoreSavePasswords {
    /// Without the flag (default): all Password fields are saved.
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
            skip_add_signature: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_action_text() {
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
