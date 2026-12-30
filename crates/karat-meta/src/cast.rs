//! `frappe/utils/data.py:cast(fieldtype, value)`: moved to [`karat_core::cast`] (M2 S7, also used by
//! `karat_db::query::dbutil` for `tabSingles` values); this module re-exports it for old callers.

pub use karat_core::cast::{cast, cint_sbool, flt};
