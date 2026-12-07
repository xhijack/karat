//! `frappe/utils/data.py:cast(fieldtype, value)`: dipindah ke [`karat_core::cast`] (M2 S7, dipakai juga
//! `karat_db::query::dbutil` untuk nilai `tabSingles`); modul ini mengekspor ulang untuk pemanggil lama.

pub use karat_core::cast::{CastUnsupported, cast, cint_sbool, flt};
