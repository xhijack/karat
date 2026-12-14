//! Validasi meta DocType (FR-DESK-8 prasyarat, dipakai ulang M6 FR-DESK-10; plan M5 bagian 3.2 S13).
//!
//! Port `frappe/core/doctype/doctype/doctype.py`: `validate_fields_for_doctype` (1349-1352), `validate_fields`
//! (1375-1938, 30 pemeriksaan dengan pesan persis), `validate_links_table_fieldnames`, `validate_series`,
//! `validate_autoincrement_autoname`, `validate_decimal_length`, `check_email_append_to`,
//! `get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts`. Pemakai: S16 (Custom Field, Property Setter,
//! Customize Form; `docs/m5/interfaces.md` bagian 10).

use karat_core::{Ctx, FrappeError, FrappeResult};

/// `doctype.py:validate_fields_for_doctype(doctype)`: meta segar (`frappe.get_meta(doctype, cached=False)`), lalu
/// `validate_links_table_fieldnames(meta)` dan `validate_fields(meta)`.
///
/// Kerangka commit pertama S13 (M5-D1 g, M5-D7 a): badan menyusul di commit S13 berikutnya; belum ada pemakai
/// (S16 di gelombang 3).
pub async fn validate_fields_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let _ = (ctx, doctype);
    Err(FrappeError::not_implemented(
        "doctype.validate_fields_for_doctype (kerangka S13)",
    ))
}
