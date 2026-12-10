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

use crate::DocState;
use crate::pyval;
use karat_core::{ExcType, FrappeError, FrappeResult};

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

/// Lifecycle sudah sampai panggilan pertama method `upto`: key klien pertama (urutan upstream) yang menutupi method
/// yang sudah terpanggil sampai titik ini dijawab `TypeError: '<tipe>' object is not callable`. Jalur memakai
/// [`DocState::shadow_path`]; sebelum jalur diketahui hanya [`CONSTRUCTION`] yang dicek. Hanya aktif untuk dokumen
/// dari klien (`savedocs`): `shadow_path` None dan `upto` di luar `CONSTRUCTION` tidak memeriksa apa pun.
pub fn reach(st: &DocState, upto: &str) -> FrappeResult<()> {
    let order: &[&str] = match st.shadow_path {
        Some(Path::Insert) => &INSERT,
        Some(Path::Update) => &UPDATE,
        Some(Path::SubmitInsert) => &SUBMIT_INSERT,
        Some(Path::Submit) => &SUBMIT,
        Some(Path::UpdateAfterSubmit) => &UPDATE_AFTER_SUBMIT,
        Some(Path::Cancel) => &CANCEL,
        None if st.from_client => &CONSTRUCTION,
        None => return Ok(()),
    };
    let end = match order.iter().position(|n| *n == upto) {
        Some(end) => end,
        // Jalur Cancel: semua method konstruksi sudah terpanggil sebelum titik mana pun sesudahnya.
        None if st.shadow_path == Some(Path::Cancel) => order.len() - 1,
        None => return Ok(()),
    };
    for name in &order[..=end] {
        if let Some(v) = st.doc.fields.get(*name) {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{}' object is not callable", pyval::py_type_name(v)),
            ));
        }
    }
    Ok(())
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

    #[test]
    fn urutan_unik() {
        for order in [
            &INSERT[..],
            &UPDATE[..],
            &SUBMIT_INSERT[..],
            &SUBMIT[..],
            &UPDATE_AFTER_SUBMIT[..],
            &CANCEL[..],
        ] {
            let mut seen = std::collections::HashSet::new();
            assert!(order.iter().all(|n| seen.insert(*n)));
        }
    }
}
