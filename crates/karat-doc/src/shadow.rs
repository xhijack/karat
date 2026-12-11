//! Key klien yang menutupi method `Document` (temuan review DOC-9).
//!
//! Upstream `frappe/model/document.py:Document.update` memasukkan semua key dict klien ke `self.__dict__` kecuali
//! `RESERVED_KEYWORDS`. Atribut instance menutupi method kelas, jadi saat method itu pertama kali dipanggil di
//! jalur `savedocs` muncul `TypeError: '<tipe>' object is not callable` (500). Bug upstream yang terlihat dari luar
//! ini ditiru (CLAUDE.md "Gaya port"): Karat memanggil [`reach`] di titik lifecycle yang setara, dan key klien
//! pertama (menurut urutan panggilan upstream) yang sudah "terpanggil" sampai titik itu dijawab `TypeError`.
//!
//! Jalur `savedocs` `Submit`/`Update`/`Cancel` ([`SUBMIT_INSERT`], [`SUBMIT`], [`UPDATE_AFTER_SUBMIT`],
//! [`CANCEL`]) direkam 8 Des 2026 (M3 S6) dengan `oracle/scripts/record_shadow.sh`: pencatat yang sama, hanya
//! untuk instance dokumen klien, DocType KT Ref Doc (submittable, satu field Table tanpa baris, controller kosong),
//! semua tulisan di-rollback. Setiap nama di ketiga jalur submit diuji terpisah (key bernilai `1` di dict klien):
//! semuanya `TypeError: 'int' object is not callable` kecuali `update` (dipanggil sebelum key klien terpasang),
//! yang tidak dimasukkan. Urutan bergantung pada bentuk dokumen: DocType tanpa field Table tidak memanggil
//! `update_child_table`, baris child menambah `extend`/`append`/`_init_child` saat konstruksi, field Select
//! memanggil `set` lebih awal (jalur Save M2 direkam dengan KT Simple). Jalur yang memuat dokumen dari DB (desk
//! `cancel`, `discard`, hapus, `frappe.client.cancel`) tidak punya key klien, jadi tidak diperiksa.
//!
//! Urutan di [`CONSTRUCTION`], [`INSERT`], dan [`UPDATE`] direkam dari oracle (7-8 Des 2026, frappe v16.63.1):
//! setiap method `Document`/`BaseDocument` dibungkus pencatat (juga nama event yang diteruskan ke `run_method`,
//! mis. `before_insert`, `validate`, `on_update`, `onload`, yang ikut dipanggil bila ada di `__dict__`) lalu
//! `savedocs` KT Simple (insert dan update, Administrator) dijalankan dan di-rollback. Setiap nama dicek terpisah:
//! key bernilai `1`, `0`, `None`, dan `"x"` selalu menghasilkan `TypeError: '<tipe>' object is not callable` di
//! jalur yang memuatnya, dan nama lain (193 atribut dari `dir(doc)` di luar field, event submit/cancel/discard,
//! `after_save`, `get_onload`, `localname`) tidak mengubah hasil. Daftar ini mengikuti controller kosong
//! (`controller::is_plain`); controller yang di-port kelak bisa memanggil method lain (M3/M6).

//!
//! Sejak K30 (temuan review L1a-31, L1a-41, L1a-42) urutannya tidak lagi satu daftar statis per aksi `savedocs`:
//! [`Path`] membedakan jalur masuk (`frappe.client.insert`, REST `create_doc` dan `update_doc`/`set_value` yang
//! memasang key sesudah konstruksi), [`Tail`] ekor respons handler, dan `order` menyesuaikan bentuk dokumen (field
//! Table, Single, Attach, Password). Method yang hanya dipanggil pada kondisi tertentu ([`CALLED_ONLY`]) dihitung
//! bila Karat benar-benar meniru panggilannya ([`call`]). Key baris child yang menutupi method dijawab D-4.

use crate::DocState;
use crate::{perm_write, pyval};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};

/// Jalur `Document.save()`: `insert()` bila `__islocal` atau tanpa `name`, selain itu `_save()` update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Insert,
    Update,
    /// `savedocs` `Submit` dokumen baru.
    SubmitInsert,
    /// `savedocs` `Submit` draft yang sudah ada.
    Submit,
    /// `savedocs` `Update` dokumen submitted.
    UpdateAfterSubmit,
    /// `savedocs` `Cancel` (dokumen klien hanya dibangun).
    Cancel,
    /// `frappe/client.py:insert_doc` -> `frappe.get_doc(dict).insert()` (`insert`, `insert_many`): konstruksi dengan
    /// key klien, lalu `insert()` tanpa `save`/`_save` (temuan review L1a-41).
    ClientInsert,
    /// `frappe/api/v1.py`/`v2.py` `create_doc`: `frappe.new_doc(doctype, **data)` membangun dokumen dari template lalu
    /// `update(data)`, jadi method konstruksi dipanggil sebelum key klien ada.
    RestCreate,
    /// Dokumen dimuat dari DB lalu `update(data)` dan `save()`: REST v1/v2 `update_doc`, `frappe.client.set_value`.
    LoadedUpdate,
}

/// Ekor respons sesudah lifecycle: method instance yang dipanggil handler untuk membangun respons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tail {
    /// `savedocs`: `run_onload` lalu `send_updated_docs` (sudah ada di ujung daftar rekaman savedocs).
    #[default]
    Savedocs,
    /// `copy_with_fieldlevel_read_permissions()` lalu `as_dict()`: `frappe/client.py:insert/save/submit/set_value`,
    /// REST v2 `create_doc`, REST v1 `create_doc`/`update_doc` (`__json__` -> `as_dict`).
    CopyAsDict,
    /// REST v2 `update_doc`: `apply_fieldlevel_read_permissions()` lalu `as_dict()`.
    ApplyAsDict,
}

/// Dipanggil saat `frappe.get_doc(dict)` membangun dokumen (`Document.__init__`), sama di kedua jalur.
pub const CONSTRUCTION: [&str; 5] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
    "get",
    "get_all_children",
];

/// Urutan panggilan pertama di `savedocs` -> `Document.insert()` lalu `send_updated_docs`. `get_valid_dict` ada
/// sesudah `_sanitize_content` (temuan review L1a-32): `model/document.py:_set_defaults` memanggil
/// `update_if_missing(frappe.new_doc(..., as_dict=True))`, jadi panggilan pertama pada dokumen klien baru terjadi di
/// `_validate`; rekaman M2 tanpa filter instance mencatat panggilan pada template `make_new_doc`.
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

/// Urutan panggilan pertama di `savedocs` -> `Document._save()` (update) lalu `send_updated_docs`.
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

/// Urutan panggilan pertama di `savedocs` action `Submit` dokumen baru: `submit()` -> `_submit()` -> `save()` ->
/// `insert()` dengan `_action` submit, lalu `run_onload`/`send_updated_docs`.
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

/// Urutan panggilan pertama di `savedocs` action `Submit` draft yang sudah ada: `submit()` -> `_submit()` -> `_save()`.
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

/// Urutan panggilan pertama di `savedocs` action `Update` (dokumen submitted; upstream juga `doc.submit()`):
/// `_save()` dengan `_action` update_after_submit, termasuk `_validate_update_after_submit` (`as_dict`, `get_value`, `cast`).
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

/// `savedocs` action `Cancel`: dokumen dari dict klien hanya dibangun lalu diganti `frappe.get_doc(doctype, name)` dari DB,
/// jadi hanya method konstruksi ini yang bisa tertutup key klien (`update` terekam lebih dulu, tetapi dipanggil
/// `BaseDocument.__init__` sebelum key klien terpasang, sama dengan jalur submit).
pub const CANCEL: [&str; 3] = [
    "init_child_tables",
    "init_valid_columns",
    "get_valid_columns",
];

/// Urutan panggilan pertama sesudah key klien terpasang lewat `update(data)` pada dokumen dari `new_doc` lalu
/// `insert()` (REST `create_doc`; juga badan `frappe.client.insert` sesudah konstruksi). Direkam 11 Des 2026 dari oracle
/// (pencatat `oracle/scripts/record_shadow.sh` dengan penanda saat key terpasang, KT Simple, di-rollback; temuan review
/// L1a-41): `get` dan `get_all_children` dipanggil lebih lambat daripada di `savedocs`.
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

/// Urutan panggilan pertama sesudah key klien terpasang pada dokumen yang dimuat dari DB (`get_doc` ->
/// `check_permission` -> `update(data)` -> `save()`), REST v2 `update_doc` KT Simple (rekaman 11 Des 2026, temuan review
/// L1a-41). `check_permission` dipanggil lagi oleh `_save`.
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

/// Method yang dipanggil hanya bila Karat benar-benar meniru panggilannya ([`call`] mencatatnya di
/// [`DocState::shadow_calls`]): konstruksi baris Table (`Document.update` -> `extend` -> `append` -> `_init_child` bila
/// field Table berisi baris), penamaan (`before_naming`/`autoname` dilewati untuk Prompt + `__newname`, nama yang sudah
/// diset, autoincrement/UUID), `get_formatted` (`version.py:get_diff` untuk nilai baru truthy yang berubah), dan
/// `delete_key` (`relink_mismatched_files` hanya untuk dokumen ber-`__temporary_name`).
pub const CALLED_ONLY: [&str; 7] = [
    "extend",
    "append",
    "_init_child",
    "before_naming",
    "autoname",
    "get_formatted",
    "delete_key",
];

/// Jalur `save()` untuk dokumen ini (`self.get("__islocal") or not self.get("name")`).
pub fn path_of(st: &DocState) -> Path {
    let has_name = st.doc.get("name").is_some_and(pyval::truthy);
    if st.is_new() || !has_name {
        Path::Insert
    } else {
        Path::Update
    }
}

/// Jalur untuk action `savedocs` (`Save`, `Submit`, `Update`, `Cancel`). `Submit`/`Update` keduanya memanggil
/// `doc.submit()` upstream; jalurnya mengikuti action dan dokumen baru/lama (action `Submit` pada dokumen yang
/// sudah submitted, atau `Update` pada draft, memakai urutan action-nya, bukan urutan aksi transisi sebenarnya).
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

/// Nama method `savedocs`-tail yang diganti ekor respons jalur lain ([`Tail`]).
const SAVEDOCS_TAIL: [&str; 6] = [
    "set",
    "onload",
    "apply_fieldlevel_read_permissions",
    "as_dict",
    "copy_with_fieldlevel_read_permissions",
    "has_value_changed",
];

/// Satu posisi di urutan panggilan: nama method dan apakah hanya dihitung bila panggilannya tercatat
/// ([`CALLED_ONLY`]).
type Entry = (&'static str, bool);

/// Urutan panggilan pertama untuk dokumen ini: daftar rekaman jalur, lalu penyesuaian bentuk dokumen yang tidak
/// tercakup rekaman KT Simple/KT Ref Doc (temuan review L1a-31, L1a-41, L1a-42):
///
/// - baris Table dari klien: `extend`/`append`/`_init_child` paling depan (`Document.update`, 2373-2398);
/// - `update_child_table` hanya bila DocType punya field Table (`update_children`, 887-894);
/// - Single: `update_single` menggantikan `db_insert`/`db_update` (`insert`/`_save`, 733-734, 844-845);
/// - field Attach/Attach Image: `has_value_changed` lalu `get_doc_before_save` sesudah `on_update`
///   (`core/doctype/file/utils.py:attach_files_to_document` 339-350);
/// - field Password bernilai truthy: `is_dummy_password` sesudah `_save_passwords` (3475-3492);
/// - `delete_key` hanya bila panggilannya ditiru (`__temporary_name`, `relink_mismatched_files` 443-474);
/// - ekor respons per jalur masuk ([`Tail`]).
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

/// Semua nama method `Document` yang bisa tertutup key klien di salah satu jalur (untuk baris child, [`reach`]).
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

/// Lifecycle sudah sampai panggilan pertama method `upto`: key klien pertama (urutan upstream) yang menutupi method
/// yang sudah terpanggil sampai titik ini dijawab `TypeError: '<tipe>' object is not callable`. Urutan dari [`order`];
/// sebelum jalur diketahui hanya [`CONSTRUCTION`] yang dicek. Hanya aktif untuk dokumen dengan key klien:
/// `shadow_path` None dan bukan `from_client` tidak memeriksa apa pun.
///
/// Baris child dari klien yang memuat key bernama method `Document` dijawab D-4 (urutan panggilan per baris belum
/// direkam, temuan review L1a-31).
pub fn reach(st: &DocState, upto: &str) -> FrappeResult<()> {
    if st.from_client {
        for rows in st.doc.children.values() {
            if let Some(key) = rows
                .iter()
                .flat_map(|r| r.fields.keys())
                .find(|k| shadowable(k))
            {
                // STUB S-HTTP-21: key baris child yang menutupi method `Document` (urutan panggilan baris belum
                // direkam).
                return Err(FrappeError::not_implemented(format!(
                    "key baris child {key:?} yang menutupi method Document"
                )));
            }
        }
    }
    let Some(order) = order(st) else {
        return Ok(());
    };
    let end = match order.iter().position(|(n, _)| *n == upto) {
        Some(end) => end,
        // Jalur Cancel: semua method konstruksi sudah terpanggil sebelum titik mana pun sesudahnya.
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

/// `frappe/utils/response.py:json_handler` atas `Document` yang dikembalikan REST v1 `create_doc`/`update_doc`
/// (`frappe/api/v1.py` 42-63, temuan review K32 L1a-3): `hasattr(obj, "__json__")` lalu `obj.__json__()`.
///
/// Key klien `__json__` masuk ke `__dict__` lewat `Document.update` (`model/document.py` 2373-2398; bukan
/// `RESERVED_KEYWORDS`) dan menutupi method `Document.__json__` (2338), jadi `as_json` gagal `TypeError: '<tipe>'
/// object is not callable` saat menserialisasi respons. Itu terjadi di luar `frappe.api.handle`, dan
/// `handle_exception` yang menserialisasi ulang gagal lagi: exception lolos ke gunicorn (500 HTML) dan transaksi tidak
/// di-commit, sehingga hasilnya [`FrappeError::uncaught`] (pipeline me-rollback). Dicek sebelum `as_dict`
/// (`__json__` memanggil `as_dict(no_nulls=True)`).
///
/// Objek yang diserialisasi adalah hasil `copy_with_fieldlevel_read_permissions()` (1238-1246): dokumen itu sendiri
/// untuk Administrator atau dokumen tanpa batasan baca field-level, selain itu salinan
/// `get_doc(copy.deepcopy(self.as_dict()))` yang tidak membawa key non-field, jadi tanpa `TypeError`. Hanya REST v1:
/// v2, `frappe.client.*`, dan `savedocs` mengembalikan dict.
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

/// Karat meniru panggilan method `name` yang hanya terjadi pada bentuk dokumen tertentu ([`CALLED_ONLY`]): dicatat
/// lalu diperiksa seperti [`reach`].
pub fn call(st: &mut DocState, name: &'static str) -> FrappeResult<()> {
    if !st.shadow_calls.contains(&name) {
        st.shadow_calls.push(name);
    }
    reach(st, name)
}

/// `Document.update(d)` (`model/document.py` 2373-2398): untuk setiap field Table yang nilainya truthy di `d`,
/// `extend` -> `append` -> `_init_child` dipanggil sesudah key klien terpasang (temuan review L1a-31).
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

    /// Titik `reach` di Karat (savedocs, `save::insert`/`save`, `run_validate`, ...) harus ada di urutan jalurnya;
    /// nama yang tidak ditemukan membuat `reach` diam.
    #[test]
    fn titik_reach_ada_di_urutan() {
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
        // Jalur submit: titik lifecycle yang sama, plus event aksi masing-masing.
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

    /// Temuan L1a-32: `get_valid_dict` pertama kali dipanggil pada dokumen klien di `_validate` sesudah
    /// `_sanitize_content` (`model/document.py:_set_defaults` memakai `new_doc(..., as_dict=True)`), jadi key itu
    /// tidak boleh mendahului MandatoryError/izin/validasi lain di jalur insert.
    #[test]
    fn get_valid_dict_insert_sesudah_sanitize_content() {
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

    /// Temuan review L1a-41: urutan per jalur masuk dan ekor respons.
    #[test]
    fn urutan_per_jalur_masuk() {
        use karat_core::Value::Int;
        let one = |k: &'static str| [(k, Int(1))];
        // frappe.client.insert: tanpa save/_save/delete_key, ekor copy_with + as_dict.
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
        // REST create/update: method konstruksi dipanggil sebelum key ada.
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
        // client.submit: ekor savedocs (`set`/`onload`) diganti copy_with + as_dict.
        let sub = state(
            simple_metas(&[]),
            Path::Submit,
            Tail::CopyAsDict,
            &one("onload"),
        );
        assert!(reach(&sub, "as_dict").is_ok());
    }

    /// Temuan review L1a-31/L1a-42: entri bersyarat menurut bentuk dokumen.
    #[test]
    fn urutan_menurut_bentuk_dokumen() {
        use karat_core::Value::{Int, Str};
        let one = |k: &'static str| vec![(k, Int(1))];
        // update_child_table hanya bila ada field Table.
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
        // before_naming/autoname/get_formatted/extend hanya bila panggilannya ditiru.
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
        // delete_key hanya bila `relink_mismatched_files` memanggilnya (`__temporary_name`).
        let mut st = state(
            simple_metas(&[]),
            Path::Insert,
            Tail::Savedocs,
            &one("delete_key"),
        );
        assert!(reach(&st, "as_dict").is_ok());
        assert!(type_error(call(&mut st, "delete_key")));
        // Attach: has_value_changed + get_doc_before_save sesudah on_update.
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
        // Password truthy: is_dummy_password sesudah _save_passwords.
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
        // Baris child dengan key bernama method: D-4.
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

    #[test]
    fn urutan_unik() {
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

    /// `Ctx` terhadap DB pribadi (`KARAT_TEST_SITES`, snapshot), atau None (uji dilewati).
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
            panic!("bukan objek")
        };
        let mut st = DocState::from_dict(ctx, map).await.unwrap();
        st.mark_client_keys(true);
        st.shadow_tail = Tail::CopyAsDict;
        st
    }

    /// K32 L1a-3: key klien `__json__` pada respons REST v1 menjadi `TypeError` yang lolos ke gunicorn
    /// (`uncaught`) untuk Administrator dan user tanpa batasan baca field-level; user dengan batasan (KT Validate
    /// ber-mask untuk user_limited) menerima salinan tanpa key itu. Tanpa tulisan DB.
    #[tokio::test]
    async fn json_handler_key_klien_dunder_json() {
        let Some(mut admin) = db_ctx("Administrator").await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
