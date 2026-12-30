//! Client keys that shadow `Document` methods (review finding DOC-9).
//!
//! Upstream `frappe/model/document.py:Document.update` puts all keys of the client dict into `self.__dict__` except
//! `RESERVED_KEYWORDS`. An instance attribute shadows a class method, so when that method is first called on the
//! `savedocs` path a `TypeError: '<type>' object is not callable` (500) appears. This upstream bug, visible from
//! outside, is replicated (CLAUDE.md "Gaya port"): Karat calls [`reach`] at the equivalent lifecycle points, and the
//! first client key (in upstream's call order) that has been "called" up to that point is answered with a `TypeError`.
//!
//! The `savedocs` paths `Submit`/`Update`/`Cancel` ([`SUBMIT_INSERT`], [`SUBMIT`], [`UPDATE_AFTER_SUBMIT`], [`CANCEL`])
//! were recorded on 8 Dec 2026 (M3 S6) with `oracle/scripts/record_shadow.sh`: the same recorder, only for the client
//! document instance, DocType KT Ref Doc (submittable, one Table field without rows, empty controller), all writes
//! rolled back. Every name on the three submit paths was tested separately (a key with value `1` in the client dict):
//! all give `TypeError: 'int' object is not callable` except `update` (called before the client keys are set), which is
//! not included. The order depends on the shape of the document: a DocType without a Table field does not call
//! `update_child_table`, child rows add `extend`/`append`/`_init_child` during construction, a Select field calls `set`
//! earlier (the Save path of M2 was recorded with KT Simple). Paths that load the document from the DB (desk `cancel`,
//! `discard`, delete, `frappe.client.cancel`) have no client keys, so they are not checked.
//!
//! The orders in [`CONSTRUCTION`], [`INSERT`], and [`UPDATE`] were recorded from the oracle (7-8 Dec 2026, frappe
//! v16.63.1): every `Document`/`BaseDocument` method was wrapped by a recorder (also the event names passed to
//! `run_method`, e.g. `before_insert`, `validate`, `on_update`, `onload`, which are called too when they are in
//! `__dict__`), then `savedocs` of KT Simple (insert and update, Administrator) was run and rolled back. Every name was
//! checked separately: a key with value `1`, `0`, `None`, or `"x"` always gives
//! `TypeError: '<type>' object is not callable` on the path that contains it, and other names (193 attributes from
//! `dir(doc)` outside the fields, submit/cancel/discard events, `after_save`, `get_onload`, `localname`) do not change
//! the result. This list follows an empty controller (`controller::is_plain`); a controller ported later may call other
//! methods (M3/M6).

//!
//! Since K30 (review findings L1a-31, L1a-41, L1a-42) the order is no longer one static list per `savedocs` action:
//! [`Path`] distinguishes the entry paths (`frappe.client.insert`, REST `create_doc` and `update_doc`/`set_value`,
//! which set the keys after construction), [`Tail`] the response tail of the handler, and `order` adapts to the shape
//! of the document (Table fields, Single, Attach, Password). Methods that are only called under certain conditions
//! ([`CALLED_ONLY`]) count when Karat really replicates their call ([`call`]). A child row key that shadows a method is
//! answered with D-4, except for a field of the child DocType itself ([`child_key`]).
//!
//! The `run_doc_method` path ([`RunDoc`]) was recorded separately in M6 S6 (S-HTTP-21 b).

use crate::{Action, DocState};
use crate::{perm_write, pyval};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};

/// The `Document.save()` path: `insert()` when `__islocal` or without `name`, otherwise the update `_save()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Insert,
    Update,
    /// `savedocs` `Submit` of a new document.
    SubmitInsert,
    /// `savedocs` `Submit` of an existing draft.
    Submit,
    /// `savedocs` `Update` of a submitted document.
    UpdateAfterSubmit,
    /// `savedocs` `Cancel` (the client document is only constructed).
    Cancel,
    /// `frappe/client.py:insert_doc` -> `frappe.get_doc(dict).insert()` (`insert`, `insert_many`): construction with
    /// the client keys, then `insert()` without `save`/`_save` (review finding L1a-41).
    ClientInsert,
    /// `frappe/api/v1.py`/`v2.py` `create_doc`: `frappe.new_doc(doctype, **data)` builds the document from the template
    /// and then calls `update(data)`, so the construction methods are called before the client keys exist.
    RestCreate,
    /// The document is loaded from the DB, then `update(data)` and `save()`: REST v1/v2 `update_doc`,
    /// `frappe.client.set_value`.
    LoadedUpdate,
    /// `handler.py:run_doc_method` (v1, `docs`) and `api/v2.py:run_doc_method`: a document from the client dict, then
    /// `doc.run_method(method)`. The order is the same in both versions ([`RunDoc`]).
    RunDoc(RunDoc),
}

/// The method that `run_doc_method` runs on a client dict document, together with the shape of the document. The order
/// was recorded on 22 Dec 2026 from the oracle (`oracle/scripts/record_shadow_run_doc_method.sh`, KT Ref Doc, v1 and v2
/// are the same on all paths, rolled back): a shared prefix up to `run_method`, the method body, then the response
/// tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunDoc {
    /// Until `doc.run_method` is called: construction, permissions, `check_if_latest`.
    Prepare,
    /// `submit` on a new document.
    SubmitInsert,
    /// `submit` on a stored draft.
    Submit,
    /// `submit` on a submitted document.
    UpdateAfterSubmit,
    /// `cancel` on a stored document.
    Cancel,
    /// `cancel` on a new document (`_save` -> `insert`, always ends in `DocstatusTransitionError`).
    CancelInsert,
    Discard,
    AddComment,
    /// A whitelisted method of the controller class: the `Document` methods that its body calls were not recorded
    /// ([`unrecorded_key`]).
    Controller,
}

/// Response tail after the lifecycle: the instance methods that the handler calls to build the response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tail {
    /// `savedocs`: `run_onload`, then `send_updated_docs` (already at the end of the recorded savedocs lists).
    #[default]
    Savedocs,
    /// `copy_with_fieldlevel_read_permissions()`, then `as_dict()`: `frappe/client.py:insert/save/submit/set_value`,
    /// REST v2 `create_doc`, REST v1 `create_doc`/`update_doc` (`__json__` -> `as_dict`).
    CopyAsDict,
    /// REST v2 `update_doc`: `apply_fieldlevel_read_permissions()`, then `as_dict()`.
    ApplyAsDict,
}

/// Called while `frappe.get_doc(dict)` constructs the document (`Document.__init__`), the same on both paths.
pub const CONSTRUCTION: [&str; 5] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
];

/// Order of first calls in `savedocs` -> `Document.insert()`, then `send_updated_docs`. `get_valid_dict` comes
/// after `_sanitize_content` (review finding L1a-32): `model/document.py:_set_defaults` calls
/// `update_if_missing(frappe.new_doc(..., as_dict=True))`, so the first call on the client document only happens in
/// `_validate`; the M2 recording without an instance filter recorded the call on the `make_new_doc` template.
pub const INSERT: [&str; 65] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
    "save",
    "_save",
    "insert",
    "set",
    "_set_defaults",
    "is_new",
    "update_if_missing",
    "set_user_and_timestamp",
    "set_docstatus",
    "check_permission",
    "has_permission",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_method",
    "before_insert",
    "run_notifications",
    "set_new_name",
    "before_naming",
    "autoname",
    "set_parent_in_children",
    "validate_higher_perm_levels",
    "run_before_save_methods",
    "reset_seen",
    "before_validate",
    "validate",
    "before_save",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "db_insert",
    "reset_computed_child_tables",
    "after_insert",
    "delete_key",
    "run_post_save_methods",
    "on_update",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
];

/// Order of first calls in `savedocs` -> `Document._save()` (update), then `send_updated_docs`.
pub const UPDATE: [&str; 63] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
    "save",
    "_save",
    "check_if_locked",
    "get_signature",
    "_set_defaults",
    "is_new",
    "_restore_masked_fields_from_db",
    "check_permission",
    "has_permission",
    "set_user_and_timestamp",
    "set_docstatus",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "set_parent_in_children",
    "set_name_in_children",
    "validate_higher_perm_levels",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_before_save_methods",
    "reset_seen",
    "run_method",
    "before_validate",
    "run_notifications",
    "validate",
    "before_save",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "set",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "validate_set_only_once",
    "db_update",
    "update_children",
    "reset_computed_child_tables",
    "run_post_save_methods",
    "on_update",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
];

/// Order of first calls in `savedocs` action `Submit` of a new document: `submit()` -> `_submit()` -> `save()` ->
/// `insert()` with `_action` submit, then `run_onload`/`send_updated_docs`.
pub const SUBMIT_INSERT: [&str; 70] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
    "submit",
    "_submit",
    "save",
    "_save",
    "insert",
    "set",
    "_set_defaults",
    "is_new",
    "update_if_missing",
    "set_user_and_timestamp",
    "set_docstatus",
    "check_permission",
    "has_permission",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "_check_transition_permission",
    "get_doc_before_save",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_method",
    "before_insert",
    "run_notifications",
    "set_new_name",
    "before_naming",
    "autoname",
    "set_parent_in_children",
    "validate_higher_perm_levels",
    "run_before_save_methods",
    "reset_seen",
    "before_validate",
    "validate",
    "before_submit",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "db_insert",
    "reset_computed_child_tables",
    "after_insert",
    "delete_key",
    "run_post_save_methods",
    "on_update",
    "on_submit",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
];

/// Order of first calls in `savedocs` action `Submit` of an existing draft: `submit()` -> `_submit()` -> `_save()`.
pub const SUBMIT: [&str; 69] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
    "submit",
    "_submit",
    "save",
    "_save",
    "check_if_locked",
    "get_signature",
    "_set_defaults",
    "is_new",
    "_restore_masked_fields_from_db",
    "check_permission",
    "has_permission",
    "set_user_and_timestamp",
    "set_docstatus",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "_check_transition_permission",
    "get_doc_before_save",
    "set_parent_in_children",
    "set_name_in_children",
    "validate_higher_perm_levels",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_before_save_methods",
    "reset_seen",
    "run_method",
    "before_validate",
    "run_notifications",
    "validate",
    "before_submit",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "validate_set_only_once",
    "db_update",
    "update_children",
    "update_child_table",
    "reset_computed_child_tables",
    "run_post_save_methods",
    "on_update",
    "on_submit",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "set",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
];

/// Order of first calls in `savedocs` action `Update` (a submitted document; upstream is also `doc.submit()`):
/// `_save()` with `_action` update_after_submit, including `_validate_update_after_submit` (`as_dict`, `get_value`,
/// `cast`).
pub const UPDATE_AFTER_SUBMIT: [&str; 70] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
    "submit",
    "_submit",
    "save",
    "_save",
    "check_if_locked",
    "get_signature",
    "_set_defaults",
    "is_new",
    "_restore_masked_fields_from_db",
    "check_permission",
    "has_permission",
    "set_user_and_timestamp",
    "set_docstatus",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "_check_transition_permission",
    "get_doc_before_save",
    "set_parent_in_children",
    "set_name_in_children",
    "validate_higher_perm_levels",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_before_save_methods",
    "reset_seen",
    "run_method",
    "before_update_after_submit",
    "run_notifications",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "validate_set_only_once",
    "validate_update_after_submit",
    "_validate_update_after_submit",
    "as_dict",
    "get_value",
    "cast",
    "db_update",
    "update_children",
    "update_child_table",
    "reset_computed_child_tables",
    "run_post_save_methods",
    "on_update_after_submit",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "set",
    "onload",
    "apply_fieldlevel_read_permissions",
];

/// `savedocs` action `Cancel`: the document from the client dict is only constructed and then replaced by
/// `frappe.get_doc(doctype, name)` from the DB, so only these construction methods can be shadowed by client keys
/// (`update` was recorded first, but `BaseDocument.__init__` calls it before the client keys are set, the same as on
/// the submit paths).
pub const CANCEL: [&str; 3] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
];

/// Order of first calls after the client keys are set through `update(data)` on a document from `new_doc`, followed by
/// `insert()` (REST `create_doc`; also the body of `frappe.client.insert` after construction). Recorded on 11 Dec 2026
/// from the oracle (the recorder of `oracle/scripts/record_shadow.sh` with a marker for when the keys are set, KT
/// Simple, rolled back; review finding L1a-41): `get` and `get_all_children` are called later than in `savedocs`.
pub const REST_CREATE: [&str; 59] = [
    "insert",
    "set",
    "_set_defaults",
    "is_new",
    "get",
    "update_if_missing",
    "set_user_and_timestamp",
    "get_all_children",
    "set_docstatus",
    "check_permission",
    "has_permission",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_method",
    "before_insert",
    "run_notifications",
    "set_new_name",
    "before_naming",
    "autoname",
    "set_parent_in_children",
    "validate_higher_perm_levels",
    "run_before_save_methods",
    "reset_seen",
    "before_validate",
    "validate",
    "before_save",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "db_insert",
    "reset_computed_child_tables",
    "after_insert",
    "delete_key",
    "run_post_save_methods",
    "on_update",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
    "copy_with_fieldlevel_read_permissions",
    "as_dict",
];

/// Order of first calls after the client keys are set on a document loaded from the DB (`get_doc` -> `check_permission`
/// -> `update(data)` -> `save()`), REST v2 `update_doc` of KT Simple (recorded on 11 Dec 2026, review finding L1a-41).
/// `_save` calls `check_permission` again.
pub const LOADED_UPDATE: [&str; 61] = [
    "save",
    "_save",
    "get",
    "check_if_locked",
    "get_signature",
    "_set_defaults",
    "is_new",
    "_restore_masked_fields_from_db",
    "check_permission",
    "has_permission",
    "set_user_and_timestamp",
    "get_all_children",
    "set_docstatus",
    "check_if_latest",
    "load_doc_before_save",
    "check_docstatus_transition",
    "set_parent_in_children",
    "set_name_in_children",
    "validate_higher_perm_levels",
    "_validate_links",
    "_prefetch_link_values",
    "_get_link_names_to_prefetch",
    "get_invalid_links",
    "run_before_save_methods",
    "reset_seen",
    "run_method",
    "before_validate",
    "run_notifications",
    "validate",
    "before_save",
    "set_title_field",
    "_validate",
    "_validate_mandatory",
    "_get_missing_mandatory_fields",
    "_validate_data_fields",
    "_validate_selects",
    "set",
    "_validate_non_negative",
    "_fix_rating_value",
    "_validate_code_fields",
    "_sync_autoname_field",
    "_extract_images_from_text_editor",
    "_sanitize_content",
    "get_valid_dict",
    "_save_passwords",
    "validate_workflow",
    "_validate_length",
    "validate_set_only_once",
    "db_update",
    "update_children",
    "update_child_table",
    "reset_computed_child_tables",
    "run_post_save_methods",
    "on_update",
    "clear_cache",
    "notify_update",
    "save_version",
    "get_formatted",
    "on_change",
    "apply_fieldlevel_read_permissions",
    "as_dict",
];

/// Body of `Document.cancel()` on a submitted document through `run_doc_method` ([`RunDoc`] recording):
/// `_validate_links` returns without `get_invalid_links`, no `_validate`.
pub const RUN_CANCEL: [&str; 34] = [
    "cancel",
    "_cancel",
    "save",
    "_save",
    "check_if_locked",
    "get_signature",
    "_set_defaults",
    "_restore_masked_fields_from_db",
    "check_permission",
    "has_permission",
    "set_user_and_timestamp",
    "get_all_children",
    "set_docstatus",
    "set_parent_in_children",
    "set_name_in_children",
    "validate_higher_perm_levels",
    "_validate_links",
    "run_before_save_methods",
    "reset_seen",
    "before_cancel",
    "run_notifications",
    "set_title_field",
    "db_update",
    "get_valid_dict",
    "update_children",
    "update_child_table",
    "reset_computed_child_tables",
    "run_post_save_methods",
    "on_cancel",
    "check_no_back_links_exist",
    "clear_cache",
    "notify_update",
    "save_version",
    "on_change",
];

/// Body of `Document.cancel()` on a new document: `_save` -> `insert` up to `check_docstatus_transition(0 -> 2)`.
pub const RUN_CANCEL_INSERT: [&str; 11] = [
    "cancel",
    "_cancel",
    "save",
    "_save",
    "insert",
    "set",
    "_set_defaults",
    "update_if_missing",
    "set_user_and_timestamp",
    "get_all_children",
    "set_docstatus",
];

/// Body of `Document.discard()` through `run_doc_method` ([`RunDoc`] recording).
pub const RUN_DISCARD: [&str; 13] = [
    "discard",
    "check_if_locked",
    "get_signature",
    "set_user_and_timestamp",
    "get_all_children",
    "before_discard",
    "run_notifications",
    "db_set",
    "set",
    "get_doc_before_save",
    "before_change",
    "on_change",
    "on_discard",
];

/// `Document` methods that are not in the recordings (Administrator, no permission errors) but are called on the client
/// document for other users: `validate_higher_perm_levels`/`apply_fieldlevel_read_permissions` (`model/document.py`
/// 1206-1236, 1294-1342) and permission denials.
const OTHER_USER_CALLS: [&str; 6] = [
    "get_permlevel_access",
    "get_permissions",
    "has_permlevel_access_to",
    "mask_fields",
    "reset_values_if_no_permlevel_access",
    "raise_no_permission_to",
];

/// Methods that count as called only when Karat really replicates the call ([`call`] records it in
/// [`DocState::shadow_calls`]): construction of Table rows (`Document.update` -> `extend` -> `append` -> `_init_child`
/// when a Table field has rows), naming (`before_naming`/`autoname` are skipped for Prompt + `__newname`, a name that
/// is already set, autoincrement/UUID), `get_formatted` (`version.py:get_diff` for changed truthy new values), and
/// `delete_key` (`relink_mismatched_files` only for a document with `__temporary_name`).
pub const CALLED_ONLY: [&str; 7] = [
    "extend",
    "append",
    "_init_child",
    "before_naming",
    "autoname",
    "get_formatted",
    "delete_key",
];

/// The `save()` path for this document (`self.get("__islocal") or not self.get("name")`).
pub fn path_of(st: &DocState) -> Path {
    let has_name = st.doc.get("name").is_some_and(pyval::truthy);
    if st.is_new() || !has_name {
        Path::Insert
    } else {
        Path::Update
    }
}

/// Path for a `savedocs` action (`Save`, `Submit`, `Update`, `Cancel`). `Submit`/`Update` both call upstream's
/// `doc.submit()`; the path follows the action and whether the document is new or existing (action `Submit` on a
/// document that is already submitted, or `Update` on a draft, uses the order of its action, not that of the real
/// transition).
pub fn path_for_action(st: &DocState, action: &str) -> Path {
    let base = path_of(st);
    match action {
        "Submit" | "Update" if base == Path::Insert => Path::SubmitInsert,
        "Submit" => Path::Submit,
        "Update" => Path::UpdateAfterSubmit,
        "Cancel" => Path::Cancel,
        _ => base,
    }
}

/// Names of `savedocs` tail methods that are replaced by the response tail of another path ([`Tail`]).
const SAVEDOCS_TAIL: [&str; 6] = [
    "set",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
    "copy_with_fieldlevel_read_permissions",
    "has_value_changed",
];

/// One position in the call order: the method name and whether it only counts when its call was recorded
/// ([`CALLED_ONLY`]).
type Entry = (&'static str, bool);

/// Order of first calls for this document: the recorded list of the path, then adjustments for document shapes that the
/// KT Simple/KT Ref Doc recordings do not cover (review findings L1a-31, L1a-41, L1a-42):
///
/// - Table rows from the client: `extend`/`append`/`_init_child` at the very front (`Document.update`, 2373-2398);
/// - `update_child_table` only when the DocType has a Table field (`update_children`, 887-894);
/// - Single: `update_single` replaces `db_insert`/`db_update` (`insert`/`_save`, 733-734, 844-845);
/// - an Attach/Attach Image field: `has_value_changed`, then `get_doc_before_save` after `on_update`
///   (`core/doctype/file/utils.py:attach_files_to_document` 339-350);
/// - a Password field with a truthy value: `is_dummy_password` after `_save_passwords` (3475-3492);
/// - `delete_key` only when its call is replicated (`__temporary_name`, `relink_mismatched_files` 443-474);
/// - the response tail per entry path ([`Tail`]).
fn order(st: &DocState) -> Option<Vec<Entry>> {
    let base: Vec<&'static str> = match st.shadow_path {
        Some(Path::Insert) => INSERT.to_vec(),
        Some(Path::Update) => UPDATE.to_vec(),
        Some(Path::SubmitInsert) => SUBMIT_INSERT.to_vec(),
        Some(Path::Submit) => SUBMIT.to_vec(),
        Some(Path::UpdateAfterSubmit) => UPDATE_AFTER_SUBMIT.to_vec(),
        Some(Path::Cancel) => CANCEL.to_vec(),
        Some(Path::ClientInsert) => CONSTRUCTION[..3]
            .iter()
            .chain(&REST_CREATE)
            .copied()
            .collect(),
        Some(Path::RestCreate) => REST_CREATE.to_vec(),
        Some(Path::LoadedUpdate) => LOADED_UPDATE.to_vec(),
        Some(Path::RunDoc(run)) => run_doc_order(st, run),
        None if st.from_client => CONSTRUCTION.to_vec(),
        None => return None,
    };
    let meta = st.meta();
    let has_tables = !meta.table_fields(false).is_empty();
    let single = meta.issingle();
    let attach = meta
        .fields
        .iter()
        .any(|df| matches!(df.fieldtype(), "Attach" | "Attach Image"));
    let password = meta.fields.iter().any(|df| {
        df.fieldtype() == "Password"
            && df
                .fieldname()
                .and_then(|f| st.doc.get(f))
                .is_some_and(pyval::truthy)
    });
    let mut names: Vec<&'static str> = Vec::with_capacity(base.len() + 8);
    names.extend(["extend", "append", "_init_child"]);
    for name in base {
        match name {
            "update_child_table" if !has_tables => {}
            "db_insert" | "db_update" if single => names.push("update_single"),
            _ => names.push(name),
        }
        if name == "update_children" && has_tables && !names.contains(&"update_child_table") {
            names.push("update_child_table");
        }
        if name == "_save_passwords" && password {
            names.push("is_dummy_password");
        }
        if name == "on_update" && attach {
            names.push("has_value_changed");
            names.push("get_doc_before_save");
        }
        if name == "save_version" && !names.contains(&"get_formatted") {
            names.push("get_formatted");
        }
    }
    let tail: &[&'static str] = match st.shadow_tail {
        Tail::Savedocs => &[],
        Tail::CopyAsDict => &["copy_with_fieldlevel_read_permissions", "as_dict"],
        Tail::ApplyAsDict => &["apply_fieldlevel_read_permissions", "as_dict"],
    };
    if st.shadow_tail != Tail::Savedocs && st.shadow_path != Some(Path::Cancel) {
        while names.last().is_some_and(|n| SAVEDOCS_TAIL.contains(n)) {
            names.pop();
        }
        names.extend(tail);
    }
    let mut seen = std::collections::HashSet::new();
    Some(
        names
            .into_iter()
            .filter(|n| seen.insert(*n))
            .map(|n| (n, CALLED_ONLY.contains(&n)))
            .collect(),
    )
}

/// Order of the `run_doc_method` path ([`RunDoc`]). Prefix: `check_permission`/`has_permission` are only called on a
/// document that is not stored yet (a stored document uses `frappe.has_permission`; recorded by [`call`]), and
/// `_check_transition_permission` only when `check_if_latest` goes through a submit/cancel/update-after-submit
/// transition. The submit body uses the `savedocs` recording with `get_all_children` in `set_user_and_timestamp` (on
/// this path it is not called during construction) and without `run_onload`.
fn run_doc_order(st: &DocState, run: RunDoc) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = CONSTRUCTION[..3].to_vec();
    names.extend(["is_new", "get"]);
    if st.shadow_calls.contains(&"check_permission") {
        names.extend(["check_permission", "has_permission"]);
    }
    names.extend([
        "check_if_latest",
        "load_doc_before_save",
        "check_docstatus_transition",
    ]);
    if matches!(
        st.action,
        Some(Action::Submit | Action::UpdateAfterSubmit | Action::Cancel)
    ) {
        names.extend([
            "_check_transition_permission",
            "check_permission",
            "has_permission",
            "get_doc_before_save",
        ]);
    }
    names.push("run_method");
    let saved: &[&'static str] = match run {
        RunDoc::Prepare => return names,
        RunDoc::SubmitInsert => &SUBMIT_INSERT,
        RunDoc::Submit => &SUBMIT,
        RunDoc::UpdateAfterSubmit => &UPDATE_AFTER_SUBMIT,
        _ => &[],
    };
    for name in saved.iter().skip(CONSTRUCTION.len()) {
        names.push(name);
        match *name {
            "set_user_and_timestamp" => names.push("get_all_children"),
            "on_change" => break,
            _ => {}
        }
    }
    match run {
        RunDoc::Cancel => names.extend(RUN_CANCEL),
        RunDoc::CancelInsert => names.extend(RUN_CANCEL_INSERT),
        RunDoc::Discard => names.extend(RUN_DISCARD),
        RunDoc::AddComment => names.extend(["add_comment", "run_notifications"]),
        RunDoc::Controller => names.push("run_notifications"),
        _ => {}
    }
    names.extend([
        "apply_fieldlevel_read_permissions",
        "as_dict",
        "get_valid_dict",
    ]);
    names
}

/// `doc.run_method(method)` is about to run on the client document of `run_doc_method`: the [`RunDoc`] path follows the
/// method and the shape of the document (`check_if_latest` has already loaded the old document). A document without
/// client keys (`dt`/`dn`) does not change.
pub fn enter_run_doc(st: &mut DocState, method: &str) {
    if !matches!(st.shadow_path, Some(Path::RunDoc(_))) {
        return;
    }
    let new = path_of(st) == Path::Insert;
    let submitted = st
        .doc_before_save
        .as_ref()
        .and_then(|d| d.get("docstatus"))
        .is_some_and(|v| *v == karat_core::Value::Int(1));
    let run = if crate::ops::is_controller_method(st, method) {
        RunDoc::Controller
    } else {
        match method {
            "submit" if new => RunDoc::SubmitInsert,
            "submit" if submitted => RunDoc::UpdateAfterSubmit,
            "submit" => RunDoc::Submit,
            "cancel" if new => RunDoc::CancelInsert,
            "cancel" => RunDoc::Cancel,
            "discard" => RunDoc::Discard,
            "add_comment" => RunDoc::AddComment,
            _ => RunDoc::Controller,
        }
    };
    st.shadow_path = Some(Path::RunDoc(run));
}

/// `name` = a method of the controller class of DocType `meta` (not a function of its module): core classes according
/// to the manifest, or controller methods of a Rust app.
fn is_class_method(meta: &karat_core::DocMeta, name: &str) -> FrappeResult<bool> {
    if meta.custom() {
        return Ok(false);
    }
    if let Some(core) = crate::controller::core_manifest()?.get(&meta.name) {
        return Ok(["hook", "override", "method", "whitelisted"]
            .iter()
            .any(|kind| core.fingerprints.contains_key(&format!("{kind}:{name}"))));
    }
    Ok(match crate::controller::registry().status(meta) {
        crate::controller::Status::Ported(c) => c.methods().iter().any(|(n, _)| *n == name),
        _ => false,
    })
}

/// A client dict key of `run_doc_method` outside the recorded order that may shadow a method that is called, while the
/// recording does not guarantee that the method is not called:
///
/// - a `Document` method (`is_method`) when a method of the controller class runs, when the controller of the DocType
///   is not equivalent to `Document`, or when the method is only called for users other than Administrator
///   ([`OTHER_USER_CALLS`]);
/// - an event name when a method of the controller class runs: its body can save the document, and
///   `Document.run_method` (1562-1584) calls the value in `__dict__`. On other paths every event that is called is in
///   the recording;
/// - another method of the controller class of the DocType itself: the body of a controller method or a hook may call
///   it.
///
/// The caller answers D-4. The name of a DocType field is not a client shadow (`autoname` of Customize Form, `submit`
/// and `cancel` of Custom DocPerm, `precision` of Custom Field): `__dict__` holds its value in every document, so
/// upstream behaves the same as with a document from the DB. The exception is [`OTHER_USER_CALLS`], which are really
/// called. Other keys have no effect.
pub fn unrecorded_key(
    st: &DocState,
    user: &str,
    is_method: impl Fn(&str) -> bool,
) -> FrappeResult<Option<String>> {
    let Some(Path::RunDoc(run)) = st.shadow_path else {
        return Ok(None);
    };
    let Some(order) = order(st) else {
        return Ok(None);
    };
    let in_controller = run == RunDoc::Controller;
    let plain = !in_controller
        && matches!(
            crate::controller::registry().status(st.meta()),
            crate::controller::Status::Plain
        );
    for key in st.doc.fields.keys() {
        if order.iter().any(|(n, _)| n == key) {
            continue;
        }
        let other_user = user != "Administrator" && OTHER_USER_CALLS.contains(&key.as_str());
        let harmless = plain || st.meta().has_field(key);
        let hidden = if is_method(key) {
            other_user || !harmless
        } else if harmless {
            false
        } else if crate::controller::Event::from_name(key).is_some() {
            in_controller
        } else {
            is_class_method(st.meta(), key)?
        };
        if hidden {
            return Ok(Some(key.clone()));
        }
    }
    Ok(None)
}

/// All `Document` method names that client keys can shadow on one of the paths (for child rows, [`reach`]).
fn shadowable(name: &str) -> bool {
    [
        &CONSTRUCTION[..],
        &INSERT,
        &UPDATE,
        &SUBMIT_INSERT,
        &SUBMIT,
        &UPDATE_AFTER_SUBMIT,
        &REST_CREATE,
        &LOADED_UPDATE,
        &RUN_CANCEL,
        &RUN_DISCARD,
        &CALLED_ONLY,
        &[
            "update_single",
            "is_dummy_password",
            "has_value_changed",
            "copy_with_fieldlevel_read_permissions",
        ],
    ]
    .iter()
    .any(|list| list.contains(&name))
}

/// The first child row key that is named like a `Document` method (the call order per row is not recorded yet, review
/// finding L1a-31). A field of the child DocType itself is not a client shadow: `init_valid_columns` fills it in the
/// `__dict__` of every row, so `submit` and `cancel` of DocPerm are in every `permissions` row and saving a DocType
/// stays 200 (review S9 C-1). Child meta that is not loaded: its fields are not known, so its keys are still guarded.
fn child_key(st: &DocState) -> Option<&str> {
    let rows = st.doc.children.values().flatten();
    rows.flat_map(|r| r.fields.keys().map(move |k| (r, k.as_str())))
        .find(|(r, k)| {
            let is_field = |m: &std::sync::Arc<karat_core::DocMeta>| m.has_field(k);
            shadowable(k) && !st.metas.by_name.get(&r.doctype).is_some_and(is_field)
        })
        .map(|(_, k)| k)
}

/// The lifecycle has reached the first call of method `upto`: the first client key (in upstream order) that shadows a
/// method already called up to this point is answered with `TypeError: '<type>' object is not callable`. The order
/// comes from [`order`]; before the path is known only [`CONSTRUCTION`] is checked. Only active for documents with
/// client keys: `shadow_path` None and not `from_client` checks nothing.
///
/// A child row from the client with a key named like a `Document` method is answered with D-4 ([`child_key`]).
pub fn reach(st: &DocState, upto: &str) -> FrappeResult<()> {
    if st.from_client
        && let Some(key) = child_key(st)
    {
        // STUB S-HTTP-21: a child row key that shadows a `Document` method (the call order of rows is not recorded
        // yet).
        return Err(FrappeError::not_implemented(format!(
            "child row key {key:?} that hides a Document method"
        )));
    }
    let Some(order) = order(st) else {
        return Ok(());
    };
    let end = match order.iter().position(|(n, _)| *n == upto) {
        Some(end) => end,
        // Cancel path: all construction methods have already been called before any later point.
        None if st.shadow_path == Some(Path::Cancel) => order.len() - 1,
        None => return Ok(()),
    };
    for (name, called_only) in &order[..=end] {
        if *called_only && *name != upto && !st.shadow_calls.contains(name) {
            continue;
        }
        if let Some(v) = st.doc.fields.get(*name) {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not callable", pyval::py_type_name(v)),
            ));
        }
    }
    Ok(())
}

/// `frappe/utils/response.py:json_handler` on the `Document` returned by REST v1 `create_doc`/`update_doc`
/// (`frappe/api/v1.py` 42-63, review finding K32 L1a-3): `hasattr(obj, "__json__")`, then `obj.__json__()`.
///
/// The client key `__json__` goes into `__dict__` through `Document.update` (`model/document.py` 2373-2398; not in
/// `RESERVED_KEYWORDS`) and shadows the method `Document.__json__` (2338), so `as_json` fails with
/// `TypeError: '<type>' object is not callable` while serialising the response. That happens outside
/// `frappe.api.handle`, and `handle_exception`, which serialises again, fails again: the exception escapes to gunicorn
/// (500 HTML) and the transaction is not committed, so the result is [`FrappeError::uncaught`] (the pipeline rolls
/// back). Checked before `as_dict` (`__json__` calls `as_dict(no_nulls=True)`).
///
/// The object that is serialised is the result of `copy_with_fieldlevel_read_permissions()` (1238-1246): the document
/// itself for Administrator or for a document without field-level read restrictions, otherwise the copy
/// `get_doc(copy.deepcopy(self.as_dict()))`, which does not carry non-field keys, so no `TypeError`. Only REST v1: v2,
/// `frappe.client.*`, and `savedocs` return a dict.
pub async fn json_handler(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(value) = st.doc.fields.get("__json__") else {
        return Ok(());
    };
    let type_name = pyval::py_type_name(value);
    if ctx.user != "Administrator" && perm_write::has_fieldlevel_read_restrictions(ctx, st).await? {
        return Ok(());
    }
    Err(FrappeError::uncaught(
        ExcType::TypeError,
        format!("'{type_name}' object is not callable"),
    ))
}

/// Karat replicates the call of method `name`, which only happens for certain document shapes ([`CALLED_ONLY`]): it is
/// recorded and then checked like [`reach`].
pub fn call(st: &mut DocState, name: &'static str) -> FrappeResult<()> {
    if !st.shadow_calls.contains(&name) {
        st.shadow_calls.push(name);
    }
    reach(st, name)
}

/// `Document.update(d)` (`model/document.py` 2373-2398): for every Table field whose value in `d` is truthy,
/// `extend` -> `append` -> `_init_child` are called after the client keys are set (review finding L1a-31).
pub fn note_table_rows(st: &mut DocState, data: &serde_json::Map<String, serde_json::Value>) {
    let has_rows = st.meta().table_fields(true).iter().any(|df| {
        df.fieldname()
            .and_then(|f| data.get(f))
            .is_some_and(karat_core::pystr::truthy)
    });
    if has_rows {
        for name in ["extend", "append", "_init_child"] {
            if !st.shadow_calls.contains(&name) {
                st.shadow_calls.push(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `reach` points in Karat (savedocs, `save::insert`/`save`, `run_validate`, ...) must be in the order of their
    /// path; a name that is not found makes `reach` do nothing.
    #[test]
    fn reach_points_are_in_the_orders() {
        let common = [
            "get_all_children",
            "_save",
            "_set_defaults",
            "set_user_and_timestamp",
            "set_docstatus",
            "has_permission",
            "load_doc_before_save",
            "check_docstatus_transition",
            "get_invalid_links",
            "set_title_field",
            "_get_missing_mandatory_fields",
            "_validate_data_fields",
            "_validate_selects",
            "_validate_non_negative",
            "_validate_code_fields",
            "_sanitize_content",
            "_save_passwords",
            "_validate_length",
            "save_version",
            "on_change",
            "onload",
            "as_dict",
        ];
        for n in common {
            assert!(INSERT.contains(&n) && UPDATE.contains(&n), "{n}");
        }
        for n in ["insert", "autoname", "db_insert"] {
            assert!(INSERT.contains(&n), "{n}");
        }
        for n in ["validate_set_only_once", "db_update"] {
            assert!(UPDATE.contains(&n), "{n}");
        }
        assert_eq!(&INSERT[..5], &CONSTRUCTION);
        assert_eq!(&UPDATE[..5], &CONSTRUCTION);
        // Submit paths: the same lifecycle points, plus the events of each action.
        let submit_paths = [&SUBMIT_INSERT[..], &SUBMIT[..], &UPDATE_AFTER_SUBMIT[..]];
        for order in submit_paths {
            assert_eq!(&order[..5], &CONSTRUCTION);
            for n in common
                .iter()
                .filter(|n| !["before_save", "validate", "before_validate"].contains(n))
            {
                assert!(order.contains(n), "{n}");
            }
        }
        for n in [
            "before_submit",
            "on_submit",
            "submit",
            "_submit",
            "insert",
            "db_insert",
        ] {
            assert!(SUBMIT_INSERT.contains(&n), "{n}");
        }
        for n in [
            "before_submit",
            "on_submit",
            "db_update",
            "validate_set_only_once",
        ] {
            assert!(SUBMIT.contains(&n), "{n}");
        }
        for n in [
            "before_update_after_submit",
            "_validate_update_after_submit",
            "on_update_after_submit",
        ] {
            assert!(UPDATE_AFTER_SUBMIT.contains(&n), "{n}");
        }
        assert_eq!(&CANCEL[..], &CONSTRUCTION[..3]);
    }

    /// Finding L1a-32: `get_valid_dict` is first called on the client document in `_validate` after
    /// `_sanitize_content` (`model/document.py:_set_defaults` uses `new_doc(..., as_dict=True)`), so that key must
    /// not come before MandatoryError/permission/other validation errors on the insert path.
    #[test]
    fn insert_get_valid_dict_after_sanitize_content() {
        let pos = |n: &str| INSERT.iter().position(|x| *x == n);
        assert!(pos("get_valid_dict") > pos("_sanitize_content"));
        assert!(pos("get_valid_dict") < pos("_save_passwords"));
        let mut doc = karat_core::Document::new("KT Ref Doc");
        doc.set("__islocal", karat_core::Value::Int(1));
        doc.set("get_valid_dict", karat_core::Value::Int(1));
        let mut st = DocState::from_loaded(doc, crate::child::tests::ref_doc_metas());
        st.from_client = true;
        st.shadow_path = Some(Path::Insert);
        for upto in [
            "set_user_and_timestamp",
            "has_permission",
            "_validate_mandatory",
            "_sanitize_content",
        ] {
            assert!(reach(&st, upto).is_ok(), "{upto}");
        }
        let err = reach(&st, "_save_passwords").err();
        assert_eq!(
            err.map(|e| (e.exc, e.message)),
            Some((
                ExcType::TypeError,
                "'int' object is not callable".to_string()
            ))
        );
    }

    fn simple_metas(extra: &[(&str, &str)]) -> crate::Metas {
        let mut m = crate::child::tests::ref_doc_metas();
        let mut parent = karat_core::DocMeta::new("KT Simple");
        parent
            .attrs
            .insert("name".into(), karat_core::Value::from("KT Simple"));
        let mut fields = vec![("title", "Data")];
        fields.extend_from_slice(extra);
        parent.fields = fields
            .iter()
            .map(|(f, t)| {
                let mut v = indexmap::IndexMap::new();
                v.insert("fieldname".into(), karat_core::Value::from(*f));
                v.insert("fieldtype".into(), karat_core::Value::from(*t));
                karat_core::MetaRow::new("DocField", v)
            })
            .collect();
        m.parent = std::sync::Arc::new(parent);
        m
    }

    fn state(
        metas: crate::Metas,
        path: Path,
        tail: Tail,
        keys: &[(&str, karat_core::Value)],
    ) -> DocState {
        let mut doc = karat_core::Document::new(&metas.parent.name);
        for (k, v) in keys {
            doc.set(*k, v.clone());
        }
        let mut st = DocState::from_loaded(doc, metas);
        st.from_client = true;
        st.shadow_path = Some(path);
        st.shadow_tail = tail;
        st
    }

    fn type_error(r: FrappeResult<()>) -> bool {
        r.is_err_and(|e| e.exc == ExcType::TypeError)
    }

    /// Review finding L1a-41: the order per entry path and the response tail.
    #[test]
    fn order_per_entry_path() {
        use karat_core::Value::Int;
        let one = |k: &'static str| [(k, Int(1))];
        // frappe.client.insert: without save/_save/delete_key, tail copy_with + as_dict.
        for k in [
            "save",
            "_save",
            "delete_key",
            "onload",
            "apply_fieldlevel_read_permissions",
        ] {
            let st = state(
                simple_metas(&[]),
                Path::ClientInsert,
                Tail::CopyAsDict,
                &one(k),
            );
            assert!(reach(&st, "as_dict").is_ok(), "{k}");
        }
        for k in [
            "copy_with_fieldlevel_read_permissions",
            "as_dict",
            "init_child_tables",
        ] {
            let st = state(
                simple_metas(&[]),
                Path::ClientInsert,
                Tail::CopyAsDict,
                &one(k),
            );
            assert!(type_error(reach(&st, "as_dict")), "{k}");
        }
        // REST create/update: construction methods are called before the keys exist.
        for (path, tail) in [
            (Path::RestCreate, Tail::CopyAsDict),
            (Path::LoadedUpdate, Tail::ApplyAsDict),
            (Path::LoadedUpdate, Tail::CopyAsDict),
        ] {
            for k in [
                "init_child_tables",
                "init_valid_columns",
                "get_valid_columns",
            ] {
                let st = state(simple_metas(&[]), path, tail, &one(k));
                assert!(reach(&st, "as_dict").is_ok(), "{path:?} {k}");
            }
            let st = state(simple_metas(&[]), path, tail, &one("get_all_children"));
            assert!(type_error(reach(&st, "as_dict")), "{path:?}");
        }
        let v2 = |k| {
            state(
                simple_metas(&[]),
                Path::LoadedUpdate,
                Tail::ApplyAsDict,
                &one(k),
            )
        };
        assert!(type_error(reach(
            &v2("apply_fieldlevel_read_permissions"),
            "as_dict"
        )));
        assert!(reach(&v2("copy_with_fieldlevel_read_permissions"), "as_dict").is_ok());
        let v1 = |k| {
            state(
                simple_metas(&[]),
                Path::LoadedUpdate,
                Tail::CopyAsDict,
                &one(k),
            )
        };
        assert!(reach(&v1("apply_fieldlevel_read_permissions"), "as_dict").is_ok());
        assert!(type_error(reach(
            &v1("copy_with_fieldlevel_read_permissions"),
            "as_dict"
        )));
        assert!(type_error(reach(&v1("save"), "_save")));
        // client.submit: the savedocs tail (`set`/`onload`) is replaced by copy_with + as_dict.
        let sub = state(
            simple_metas(&[]),
            Path::Submit,
            Tail::CopyAsDict,
            &one("onload"),
        );
        assert!(reach(&sub, "as_dict").is_ok());
    }

    /// Review findings L1a-31/L1a-42: conditional entries depending on the shape of the document.
    #[test]
    fn order_by_document_shape() {
        use karat_core::Value::{Int, Str};
        let one = |k: &'static str| vec![(k, Int(1))];
        // update_child_table only when there is a Table field.
        let st = state(
            simple_metas(&[]),
            Path::Submit,
            Tail::Savedocs,
            &one("update_child_table"),
        );
        assert!(reach(&st, "as_dict").is_ok());
        let st = state(
            crate::child::tests::ref_doc_metas(),
            Path::Update,
            Tail::Savedocs,
            &one("update_child_table"),
        );
        assert!(type_error(reach(&st, "on_change")));
        // before_naming/autoname/get_formatted/extend only when the call is replicated.
        for k in [
            "before_naming",
            "autoname",
            "get_formatted",
            "extend",
            "_init_child",
        ] {
            let mut st = state(simple_metas(&[]), Path::Insert, Tail::Savedocs, &one(k));
            assert!(reach(&st, "as_dict").is_ok(), "{k}");
            st.shadow_calls.push(k);
            assert!(type_error(reach(&st, "as_dict")), "{k}");
        }
        // delete_key only when `relink_mismatched_files` calls it (`__temporary_name`).
        let mut st = state(
            simple_metas(&[]),
            Path::Insert,
            Tail::Savedocs,
            &one("delete_key"),
        );
        assert!(reach(&st, "as_dict").is_ok());
        assert!(type_error(call(&mut st, "delete_key")));
        // Attach: has_value_changed + get_doc_before_save after on_update.
        for k in ["has_value_changed", "get_doc_before_save"] {
            let st = state(simple_metas(&[]), Path::Insert, Tail::Savedocs, &one(k));
            assert!(reach(&st, "as_dict").is_ok(), "{k}");
            let st = state(
                simple_metas(&[("file", "Attach")]),
                Path::Insert,
                Tail::Savedocs,
                &one(k),
            );
            assert!(reach(&st, "on_update").is_ok(), "{k}");
            assert!(type_error(reach(&st, "save_version")), "{k}");
        }
        // Truthy Password: is_dummy_password after _save_passwords.
        let meta = || simple_metas(&[("password", "Password")]);
        let st = state(
            meta(),
            Path::Insert,
            Tail::Savedocs,
            &one("is_dummy_password"),
        );
        assert!(reach(&st, "as_dict").is_ok());
        let mut keys = one("is_dummy_password");
        keys.push(("password", Str("abc".into())));
        let st = state(meta(), Path::Insert, Tail::Savedocs, &keys);
        assert!(reach(&st, "_save_passwords").is_ok());
        assert!(type_error(reach(&st, "_validate_length")));
        // Child row with a key named like a method: D-4.
        let mut st = state(
            crate::child::tests::ref_doc_metas(),
            Path::Insert,
            Tail::Savedocs,
            &[],
        );
        let mut row = karat_core::Document::new("KT Ref Doc Item");
        row.set("db_insert", Int(1));
        st.doc.children.insert("items".into(), vec![row]);
        assert_eq!(
            reach(&st, "get_all_children").err().map(|e| e.exc),
            Some(ExcType::NotImplementedError)
        );
    }

    /// The `run_doc_method` orders are exactly those of the oracle recording of 22 Dec 2026
    /// (`oracle/scripts/record_shadow_run_doc_method.sh`, KT Ref Doc without Table rows).
    #[test]
    fn run_doc_method_order() {
        const HEAD: &str = "init_child_tables init_valid_columns get_valid_columns is_new get";
        const LATEST: &str = "check_if_latest load_doc_before_save check_docstatus_transition";
        const TRANSITION: &str =
            "_check_transition_permission check_permission has_permission get_doc_before_save";
        const LINKS: &str =
            "_validate_links _prefetch_link_values _get_link_names_to_prefetch get_invalid_links";
        const VALIDATE: &str = "_validate _validate_mandatory _get_missing_mandatory_fields \
             _validate_data_fields _validate_selects _validate_non_negative _fix_rating_value \
             _validate_code_fields _sync_autoname_field _extract_images_from_text_editor _sanitize_content \
             get_valid_dict _save_passwords validate_workflow _validate_length";
        const SAVED: &str = "clear_cache notify_update save_version on_change \
             apply_fieldlevel_read_permissions as_dict";
        const UPDATE: &str = "db_update update_children update_child_table \
             reset_computed_child_tables run_post_save_methods";
        const LOCKED: &str = "save _save check_if_locked get_signature _set_defaults \
             _restore_masked_fields_from_db";
        const DOCSTATUS: &str = "set_user_and_timestamp get_all_children set_docstatus";
        const CHILDREN: &str =
            "set_parent_in_children set_name_in_children validate_higher_perm_levels";

        // Conditional names that were not called on the recorded document (no Table rows, no Version, no
        // `__temporary_name`) are skipped, as in `reach`.
        let got = |run, action, calls: &[&'static str]| {
            let mut st = state(
                crate::child::tests::ref_doc_metas(),
                Path::RunDoc(run),
                Tail::Savedocs,
                &[],
            );
            st.action = action;
            st.shadow_calls = calls.to_vec();
            order(&st)
                .unwrap()
                .into_iter()
                .filter(|(n, called_only)| !called_only || calls.contains(n))
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        let want = |parts: &[&str]| {
            parts
                .iter()
                .flat_map(|p| p.split_whitespace())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            got(
                RunDoc::SubmitInsert,
                Some(Action::Save),
                &[
                    "check_permission",
                    "has_permission",
                    "before_naming",
                    "autoname"
                ]
            ),
            want(&[
                HEAD,
                "check_permission has_permission",
                LATEST,
                "run_method submit _submit save _save insert set _set_defaults update_if_missing",
                DOCSTATUS,
                "_check_transition_permission get_doc_before_save",
                LINKS,
                "before_insert run_notifications set_new_name before_naming autoname set_parent_in_children \
                 validate_higher_perm_levels run_before_save_methods reset_seen before_validate validate \
                 before_submit set_title_field",
                VALIDATE,
                "db_insert reset_computed_child_tables after_insert run_post_save_methods on_update on_submit",
                SAVED,
            ])
        );
        assert_eq!(
            got(RunDoc::Submit, Some(Action::Save), &[]),
            want(&[
                HEAD,
                LATEST,
                "run_method submit _submit",
                LOCKED,
                "check_permission has_permission",
                DOCSTATUS,
                "_check_transition_permission get_doc_before_save",
                CHILDREN,
                LINKS,
                "run_before_save_methods reset_seen before_validate run_notifications validate before_submit \
                 set_title_field",
                VALIDATE,
                "validate_set_only_once",
                UPDATE,
                "on_update on_submit",
                SAVED,
            ])
        );
        assert_eq!(
            got(
                RunDoc::UpdateAfterSubmit,
                Some(Action::UpdateAfterSubmit),
                &[]
            ),
            want(&[
                HEAD,
                LATEST,
                TRANSITION,
                "run_method submit _submit",
                LOCKED,
                DOCSTATUS,
                CHILDREN,
                LINKS,
                "run_before_save_methods reset_seen before_update_after_submit run_notifications set_title_field",
                VALIDATE,
                "validate_set_only_once validate_update_after_submit _validate_update_after_submit as_dict \
                 get_value cast",
                UPDATE,
                "on_update_after_submit clear_cache notify_update save_version on_change \
                 apply_fieldlevel_read_permissions",
            ])
        );
        assert_eq!(
            got(RunDoc::Cancel, Some(Action::UpdateAfterSubmit), &[]),
            want(&[
                HEAD,
                LATEST,
                TRANSITION,
                "run_method cancel _cancel",
                LOCKED,
                DOCSTATUS,
                CHILDREN,
                "_validate_links run_before_save_methods reset_seen before_cancel run_notifications \
                 set_title_field db_update get_valid_dict update_children update_child_table \
                 reset_computed_child_tables run_post_save_methods on_cancel check_no_back_links_exist",
                SAVED,
            ])
        );
        assert_eq!(
            got(RunDoc::Discard, Some(Action::Save), &[]),
            want(&[
                HEAD,
                LATEST,
                "run_method discard check_if_locked get_signature set_user_and_timestamp get_all_children \
                 before_discard run_notifications db_set set get_doc_before_save before_change on_change \
                 on_discard apply_fieldlevel_read_permissions as_dict get_valid_dict",
            ])
        );
        let comment = "run_method add_comment run_notifications apply_fieldlevel_read_permissions as_dict \
             get_valid_dict";
        assert_eq!(
            got(RunDoc::AddComment, Some(Action::Save), &[]),
            want(&[HEAD, LATEST, comment])
        );
        assert_eq!(
            got(
                RunDoc::AddComment,
                Some(Action::Save),
                &["extend", "append", "_init_child"]
            ),
            want(&["extend append _init_child", HEAD, LATEST, comment])
        );
    }

    /// A key that shadows nothing on that path is left alone (`get_all_children` in `add_comment`), except when the
    /// recording does not guarantee it: D-4 through [`unrecorded_key`].
    #[test]
    fn run_doc_method_key_outside_recording() {
        let metas = |module: &str| {
            let mut m = crate::child::tests::ref_doc_metas();
            let mut parent = karat_core::DocMeta::clone(&m.parent);
            parent
                .attrs
                .insert("module".into(), karat_core::Value::from(module));
            m.parent = std::sync::Arc::new(parent);
            m
        };
        let st = |run, key: &str| {
            state(
                metas("Karat Fixtures"),
                Path::RunDoc(run),
                Tail::Savedocs,
                &[(key, karat_core::Value::Int(1))],
            )
        };
        let unknown =
            |run, key: &str, user: &str| unrecorded_key(&st(run, key), user, |_| true).unwrap();
        assert!(
            reach(
                &st(RunDoc::AddComment, "get_all_children"),
                "get_valid_dict"
            )
            .is_ok()
        );
        assert!(type_error(reach(
            &st(RunDoc::Submit, "get_all_children"),
            "set_docstatus"
        )));
        for user in ["Administrator", "a@example.com"] {
            assert_eq!(unknown(RunDoc::AddComment, "rename", user), None);
            assert_eq!(unknown(RunDoc::Submit, "set_docstatus", user), None);
            assert_eq!(
                unknown(RunDoc::Controller, "save", user),
                Some("save".into())
            );
        }
        // A controller that is not equivalent to `Document`: its body can call any method.
        let mut unported = st(RunDoc::AddComment, "rename");
        unported.metas = metas("Core");
        assert_eq!(
            unrecorded_key(&unported, "Administrator", |_| true).unwrap(),
            Some("rename".into())
        );
        assert_eq!(
            unknown(RunDoc::Submit, "mask_fields", "Administrator"),
            None
        );
        assert_eq!(
            unknown(RunDoc::Submit, "mask_fields", "a@example.com"),
            Some("mask_fields".into())
        );
    }

    /// Review S9 C-1: `submit` and `cancel` are DocPerm fields, so the `permissions` rows of a DocType are not answered
    /// with D-4. Other keys named like a method, the same names in a child that does not have them, and rows without
    /// meta are still guarded.
    #[test]
    fn child_field_named_like_method_does_not_shadow() {
        let row = |doctype: &str, key: &str| {
            let mut st = state(
                crate::child::tests::ref_doc_metas(),
                Path::Insert,
                Tail::Savedocs,
                &[],
            );
            let mut perm = karat_core::DocMeta::new("DocPerm");
            perm.fields = ["role", "submit", "cancel"]
                .map(|f| {
                    let mut v = indexmap::IndexMap::new();
                    v.insert("fieldname".into(), karat_core::Value::from(f));
                    karat_core::MetaRow::new("DocField", v)
                })
                .to_vec();
            st.metas
                .by_name
                .insert("DocPerm".into(), std::sync::Arc::new(perm));
            let mut d = karat_core::Document::new(doctype);
            d.set("role", karat_core::Value::from("System Manager"));
            d.set(key, karat_core::Value::Int(1));
            st.doc.children.insert("permissions".into(), vec![d]);
            reach(&st, "insert").map_err(|e| e.exc)
        };
        for key in ["submit", "cancel"] {
            assert_eq!(row("DocPerm", key), Ok(()), "{key}");
        }
        for (doctype, key) in [
            ("DocPerm", "save"),
            ("DocPerm", "run_method"),
            ("KT Ref Doc Item", "submit"),
            ("Tanpa Meta", "cancel"),
        ] {
            assert_eq!(
                row(doctype, key),
                Err(ExcType::NotImplementedError),
                "{doctype} {key}"
            );
        }
    }

    /// Re-review S9 R-3: a DocType field with the same name as a `Document` method is not a shadow, also when the
    /// controller is not equivalent to `Document`. Without that field, and for methods that are called for other users,
    /// it stays D-4.
    #[test]
    fn parent_field_named_like_method_does_not_shadow() {
        let unknown = |doctype: &str, field: &str, key: &str, user: &str| {
            let mut metas = crate::child::tests::ref_doc_metas();
            let mut parent = karat_core::DocMeta::clone(&metas.parent);
            parent.name = doctype.into();
            let mut row = parent.fields[0].clone();
            row.set("fieldname", karat_core::Value::from(field));
            parent.fields.push(row);
            metas.parent = std::sync::Arc::new(parent);
            let keys = [(key, karat_core::Value::Int(1))];
            let st = state(
                metas,
                Path::RunDoc(RunDoc::AddComment),
                Tail::Savedocs,
                &keys,
            );
            unrecorded_key(&st, user, |_| true).unwrap().is_some()
        };
        for (doctype, key) in [
            ("Custom DocPerm", "submit"),
            ("Custom DocPerm", "cancel"),
            ("DocShare", "submit"),
            ("Custom Field", "precision"),
        ] {
            assert!(
                !unknown(doctype, key, key, "Administrator"),
                "{doctype} {key}"
            );
            assert!(
                unknown(doctype, "role", key, "Administrator"),
                "{doctype} {key} without a field"
            );
        }
        let user = "a@example.com";
        assert!(unknown(
            "Custom DocPerm",
            "mask_fields",
            "mask_fields",
            user
        ));
    }

    /// Event names and methods of the controller class also shadow calls that were not recorded (G1A-4), except when
    /// the name is a field of the DocType: `__dict__` holds the field value in every document (`autoname` of Customize
    /// Form).
    #[test]
    fn key_named_like_event_or_controller_method() {
        let unknown = |doctype: &str, run, key: &str| {
            let mut metas = crate::child::tests::ref_doc_metas();
            let mut parent = karat_core::DocMeta::clone(&metas.parent);
            parent.name = doctype.into();
            if doctype == "Customize Form" {
                let mut row = parent.fields[0].clone();
                row.set("fieldname", karat_core::Value::from("autoname"));
                parent.fields.push(row);
            }
            metas.parent = std::sync::Arc::new(parent);
            let keys = [(key, karat_core::Value::Int(1))];
            let st = state(metas, Path::RunDoc(run), Tail::Savedocs, &keys);
            unrecorded_key(&st, "Administrator", |_| false)
                .unwrap()
                .is_some()
        };
        for (doctype, key) in [
            ("File", "validate"),
            ("File", "on_change"),
            ("File", "save_file"),
            ("Customize Form", "set_property_setters"),
            ("Customize Form", "on_update"),
            ("Role", "replicate_role"),
        ] {
            assert!(unknown(doctype, RunDoc::Controller, key), "{doctype} {key}");
        }
        for (doctype, key) in [
            ("File", "catatan"),
            // A module function, not a class method.
            ("User", "generate_keys"),
            ("Customize Form", "autoname"),
        ] {
            assert!(
                !unknown(doctype, RunDoc::Controller, key),
                "{doctype} {key}"
            );
        }
        // Body of a `Document` method in a DocType with a controller: the events are in the recording or are not
        // called, the methods of its class can be called by a hook.
        assert!(unknown("File", RunDoc::Submit, "save_file"));
        assert!(!unknown("File", RunDoc::AddComment, "validate"));
    }

    #[test]
    fn orders_are_unique() {
        for order in [
            &INSERT[..],
            &UPDATE[..],
            &SUBMIT_INSERT[..],
            &SUBMIT[..],
            &UPDATE_AFTER_SUBMIT[..],
            &CANCEL[..],
            &REST_CREATE[..],
            &LOADED_UPDATE[..],
        ] {
            let mut seen = std::collections::HashSet::new();
            assert!(order.iter().all(|n| seen.insert(*n)));
        }
    }

    /// A `Ctx` against a private DB (`KARAT_TEST_SITES`, snapshot), or None (the test is skipped).
    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/resource/KT Simple", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        Some(ctx)
    }

    async fn client_doc(ctx: &mut Ctx, doc: serde_json::Value) -> DocState {
        let serde_json::Value::Object(map) = doc else {
            panic!("not an object")
        };
        let mut st = DocState::from_dict(ctx, map).await.unwrap();
        st.mark_client_keys(true);
        st.shadow_tail = Tail::CopyAsDict;
        st
    }

    /// K32 L1a-3: the client key `__json__` in a REST v1 response becomes a `TypeError` that escapes to gunicorn
    /// (`uncaught`) for Administrator and for users without field-level read restrictions; a restricted user (KT
    /// Validate masked for user_limited) receives a copy without that key. No DB writes.
    #[tokio::test]
    async fn json_handler_client_dunder_json_key() {
        let Some(mut admin) = db_ctx("Administrator").await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        for (value, ty) in [
            (serde_json::json!(1), "int"),
            (serde_json::json!("x"), "str"),
            (serde_json::Value::Null, "NoneType"),
            (serde_json::json!({}), "dict"),
        ] {
            let st = client_doc(
                &mut admin,
                serde_json::json!({"doctype": "KT Simple", "title": "e2e-s1-json", "__json__": value}),
            )
            .await;
            let err = json_handler(&mut admin, &st).await.unwrap_err();
            assert!(err.uncaught, "{ty}");
            assert_eq!(err.exc, ExcType::TypeError);
            assert_eq!(err.message, format!("'{ty}' object is not callable"));
        }
        let plain = client_doc(
            &mut admin,
            serde_json::json!({"doctype": "KT Simple", "title": "e2e-s1-json"}),
        )
        .await;
        assert!(json_handler(&mut admin, &plain).await.is_ok());

        let mut limited = db_ctx("user_limited@example.com").await.unwrap();
        let simple = client_doc(
            &mut limited,
            serde_json::json!({"doctype": "KT Simple", "title": "e2e-s1-json", "__json__": 1}),
        )
        .await;
        assert!(
            json_handler(&mut limited, &simple)
                .await
                .unwrap_err()
                .uncaught
        );
        let restricted = client_doc(
            &mut limited,
            serde_json::json!({"doctype": "KT Validate", "title": "e2e-s1-json", "__json__": 1}),
        )
        .await;
        assert!(json_handler(&mut limited, &restricted).await.is_ok());
        let admin_restricted = client_doc(
            &mut admin,
            serde_json::json!({"doctype": "KT Validate", "title": "e2e-s1-json", "__json__": 1}),
        )
        .await;
        assert!(json_handler(&mut admin, &admin_restricted).await.is_err());
    }
}
