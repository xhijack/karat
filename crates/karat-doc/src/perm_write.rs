//! Permission jalur tulis di tingkat field (FR-DOC-4, FR-PERM jalur tulis): `Document.validate_higher_perm_levels`,
//! `_restore_masked_fields_from_db`, dan (M3) salinan respons dengan izin baca per field.
//!
//! Dipindah dari `save.rs` di tahap S1 M3 tanpa perubahan perilaku; diisi tahap S9 (`docs/m3/interfaces.md` bagian
//! 9).

use crate::DocState;
use karat_core::{Ctx, FrappeError, FrappeResult};

/// `Document.validate_higher_perm_levels()` (dan `_restore_masked_fields_from_db` saat save): Administrator dan
/// `flags.ignore_permissions` tidak terkena. User lain dijawab D-4 (STUB S-DOC-02) sampai reset nilai field
/// permlevel tinggi jalur tulis di-port (M3, FR-PERM jalur tulis).
///
/// Signature kontrak M3 (`docs/m3/interfaces.md` bagian 9): async dan `&mut` supaya S9 bisa membaca DB dan mereset
/// nilai tanpa mengubah pemanggil di `lifecycle.rs`.
pub async fn validate_higher_perm_levels(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.ignore_permissions || ctx.user == "Administrator" {
        return Ok(());
    }
    // STUB S-DOC-02: validate_higher_perm_levels/_restore_masked_fields_from_db untuk user selain Administrator.
    Err(FrappeError::not_implemented(format!(
        "simpan {} oleh user selain Administrator (validate_higher_perm_levels)",
        st.doc.doctype
    )))
}
