//! Controller Python (`get_controller(doctype)`) tidak dijalankan Karat. Daftar ini menentukan DocType yang
//! controller-nya diketahui kosong untuk event yang dipakai M1 (`onload`, `before_*`, `validate`, `on_update`,
//! `after_insert`, `on_change`), sehingga lifecycle tanpa controller sama dengan upstream.
//!
//! - DocType app `karat_fixtures` (modul `Karat Fixtures`): semua controller-nya `pass` (dicek di
//!   `oracle/apps/karat_fixtures`).
//! - DocType kustom (`custom=1`, bukan tree): memakai kelas `Document` dasar.
//! - `Version` hanya untuk insert internal dari `save_version` (controller-nya punya `onload` dan helper diff,
//!   tanpa event simpan).
//! - `Activity Log` hanya untuk insert internal dari [`crate::activity_log`] (controller `before_insert`/`validate`
//!   di-port di sana).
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
    use_ == Use::InternalInsert && matches!(meta.name.as_str(), "Version" | "Activity Log")
}

/// `get_controller(doctype)` (`model/document.py:import_controller`) untuk nama DocType persis seperti yang diminta
/// klien, setelah meta-nya ditemukan (`frappe.db.get_value("DocType", doctype, ...)` memakai kolasi MariaDB, jadi
/// beda huruf atau spasi di akhir tetap cocok). Untuk DocType non-kustom, upstream memuat modul
/// `<app>.<module>.doctype.<scrub(doctype)>` lalu kelas `doctype.replace(" ", "").replace("-", "")`; nama yang
/// berbeda dari nama kanonis gagal di salah satunya (temuan review DOC-2):
///
/// - `scrub` berbeda (mis. spasi di akhir): `ImportError` `load_doctype_module`, `Module import failed for ...` +
///   `Error: No module named '<paket>'`.
/// - `scrub` sama (beda huruf): kelas tidak ada -> `ImportError(doctype)`.
///
/// DocType kustom memakai `Document` tanpa import dan nama apa adanya (D-4, STUB S-DOC-01).
pub async fn check_requested_name(
    ctx: &mut karat_core::Ctx,
    requested: &str,
    meta: &DocMeta,
) -> karat_core::FrappeResult<()> {
    use karat_core::{ExcType, FrappeError};
    use karat_meta::modules::{doctype_package, scrub};
    if requested == meta.name {
        return Ok(());
    }
    if meta.custom() {
        // STUB S-DOC-01: DocType kustom diminta dengan nama beda huruf/spasi (upstream memakai nama itu apa adanya).
        return Err(FrappeError::not_implemented(format!(
            "DocType kustom {} diminta sebagai {requested:?}",
            meta.name
        )));
    }
    if scrub(requested) != scrub(&meta.name) {
        let module = meta.module().unwrap_or("Core").to_owned();
        let Some(package) = doctype_package(ctx, &module, requested).await? else {
            return Err(FrappeError::not_implemented(format!(
                "modul DocType {requested:?} di luar pipeline request"
            )));
        };
        return Err(FrappeError::new(
            ExcType::ImportError,
            format!(
                "Module import failed for {requested}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
            ),
        ));
    }
    let classname = |d: &str| d.replace([' ', '-'], "");
    if classname(requested) != classname(&meta.name) {
        return Err(FrappeError::new(ExcType::ImportError, requested));
    }
    Ok(())
}
