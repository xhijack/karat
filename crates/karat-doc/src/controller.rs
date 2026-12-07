//! Controller Python (`get_controller(doctype)`) tidak dijalankan Karat. Daftar ini menentukan DocType yang
//! controller-nya diketahui kosong untuk event yang dipakai M1 (`onload`, `before_*`, `validate`, `on_update`,
//! `after_insert`, `on_change`), sehingga lifecycle tanpa controller sama dengan upstream.
//!
//! - DocType app `karat_fixtures` (modul `Karat Fixtures`): semua controller-nya `pass` (dicek di
//!   `oracle/apps/karat_fixtures`).
//! - DocType kustom (`custom=1`, bukan tree): memakai kelas `Document` dasar.
//! - `Version` hanya untuk insert internal dari `save_version` (controller-nya punya `onload` dan helper diff,
//!   tanpa event simpan).
//!
//! DocType lain dijawab D-4 (STUB S-DOC-01) sampai controller-nya di-port (M3/M6, SDK).

use karat_core::DocMeta;

/// Untuk apa dokumen dipakai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// `getdoc`: `run_onload`, tanpa event lain.
    Load,
    /// `savedocs`: insert/update dari klien.
    Save,
    /// Insert internal Karat (mis. Version dari `save_version`).
    InternalInsert,
}

/// Controller DocType ini setara `Document` dasar untuk pemakaian `use_`.
pub fn is_plain(meta: &DocMeta, use_: Use) -> bool {
    if meta.module() == Some("Karat Fixtures") {
        return true;
    }
    if meta.custom() && !meta.truthy("is_tree") {
        return true;
    }
    use_ == Use::InternalInsert && meta.name == "Version"
}
