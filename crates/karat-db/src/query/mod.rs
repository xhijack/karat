//! Mesin query list: port `frappe/database/query.py:Engine.get_query` (FR-DB-1, FR-DB-3, FR-DB-5) dan
//! `frappe/model/qb_query.py:DatabaseQuery.execute` (dipakai `frappe.desk.reportview` dan `frappe.get_list`/
//! `get_all`).
//!
//! - SQL dibangun `sea-query` (D-6) lalu dijalankan lewat [`crate::qb`]. Nilai filter selalu menjadi parameter
//!   bind. Nama kolom dicocokkan ke meta (FR-DB-4): parser hanya menerima bentuk identifier upstream (`\w+`,
//!   `` `tabX`.`f` ``), lalu kolom diperiksa terhadap field yang diizinkan (Administrator) atau kolom meta
//!   (`ignore_permissions`).
//! - [`QueryMode::Compat`] = `db_query_compat=True` (reportview, `frappe.get_list`/`get_all`): `ORDER BY` tanpa
//!   arah menjadi ASC, filter pada kolom nullable dibungkus `IFNULL`, `None` untuk `in`/`not in` menjadi
//!   `("",)`. [`QueryMode::Qb`] = `frappe.qb.get_query` biasa (gaps C10).
//! - Satu tabel: pypika tidak menulis namespace kolom bila query hanya punya satu tabel, jadi semua kolom
//!   ditulis tanpa nama tabel.
//!
//! Cakupan M1 (docs/m1/reportview.md §5): field kolom (polos, `` `tabX`.`f` ``, alias), filter list/dict/skalar
//! dengan operator `= != < > <= =< >= => like not like in not in is between`, `or_filters`, `order_by`
//! (default meta, eksplisit, kosong), `group_by` kolom, `limit`/`offset`, `distinct`. Bentuk lain upstream
//! (join child/link, filter bersarang, fungsi SQL dict, `timespan`, nested set, `regex`, ...) dijawab D-4
//! (`STUB S-QUERY-02`). Permission hanya untuk Administrator (`STUB S-QUERY-01`).

mod engine;
mod fields;
mod filters;
mod list;
mod perm;
pub mod py;

pub use engine::{Access, GetQuery, SelectQuery, get_query};
pub use list::{DatabaseQuery, ExecuteArgs, run_list};
pub use perm::permitted_fields;

use crate::DbError;
use karat_core::messages::MsgPrint;
use karat_core::{ExcType, FrappeError};

/// `db_query_compat` (gaps C10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryMode {
    /// `db_query_compat=True`: reportview, `frappe.get_list`, `frappe.get_all`.
    Compat,
    /// `frappe.qb.get_query(...)` tanpa compat.
    Qb,
}

/// Error mesin query. Dipetakan ke exception Frappe dengan status dan `_server_messages` seperti upstream.
#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    /// `frappe.throw(message, exc, title=...)`: pesan merah masuk `_server_messages`.
    #[error("{message}")]
    Throw {
        exc: ExcType,
        message: String,
        title: Option<&'static str>,
    },
    /// `raise Exc(message)` tanpa `msgprint` (mis. `ValueError`, `KeyError`, `TypeError` Python).
    #[error("{message}")]
    Raise { exc: ExcType, message: String },
    /// D-4: bentuk query yang belum di-port Karat M1 (`Karat M1: <fitur>`).
    #[error("Karat M1: {0}")]
    Unsupported(String),
    /// Kolom yang tidak ada di meta pada jalur tanpa cek permission (`ignore_permissions`). Upstream
    /// meneruskannya ke MariaDB (error 1054); Karat menolaknya sebelum SQL dibangun (FR-DB-4).
    #[error("(1054, \"Unknown column '{0}' in '{1}'\")")]
    UnknownColumn(String, &'static str),
    #[error(transparent)]
    Db(#[from] DbError),
}

pub type QueryResult<T> = Result<T, QueryError>;

impl QueryError {
    /// `frappe.throw(message, exc)`.
    pub fn throw(exc: ExcType, message: impl Into<String>) -> Self {
        QueryError::Throw {
            exc,
            message: message.into(),
            title: None,
        }
    }

    /// `frappe.throw(message, exc, title=title)`.
    pub fn throw_titled(exc: ExcType, message: impl Into<String>, title: &'static str) -> Self {
        QueryError::Throw {
            exc,
            message: message.into(),
            title: Some(title),
        }
    }

    /// `raise exc(message)`.
    pub fn raise(exc: ExcType, message: impl Into<String>) -> Self {
        QueryError::Raise {
            exc,
            message: message.into(),
        }
    }

    pub fn unsupported(feature: impl Into<String>) -> Self {
        QueryError::Unsupported(feature.into())
    }
}

impl From<py::PyErr> for QueryError {
    fn from(e: py::PyErr) -> Self {
        match e.exc {
            py::PyExc::TypeError => QueryError::raise(ExcType::TypeError, e.message),
            // `KeyError(1)`: `str(e)` = repr key.
            py::PyExc::KeyError => QueryError::raise(ExcType::KeyError, e.message),
            // `IndexError` tidak ada di `ExcType` (karat-core); STUB S-QUERY-02.
            py::PyExc::IndexError => QueryError::unsupported(format!("IndexError: {}", e.message)),
        }
    }
}

impl From<QueryError> for FrappeError {
    fn from(e: QueryError) -> Self {
        match e {
            QueryError::Throw {
                exc,
                message,
                title,
            } => {
                let mut m = MsgPrint::new(message.as_str()).raise(exc).indicator("red");
                if let Some(t) = title {
                    m = m.title(t);
                }
                let built = m.build();
                FrappeError {
                    exc,
                    message,
                    exc_id: built.exc_id.clone(),
                    status_override: None,
                    pending_message: Some(Box::new(built)),
                    doctype: None,
                }
            }
            QueryError::Raise { exc, message } => FrappeError::new(exc, message),
            QueryError::Unsupported(feature) => FrappeError::not_implemented(feature),
            e @ QueryError::UnknownColumn(..) => FrappeError::internal(e),
            QueryError::Db(db) => db.into(),
        }
    }
}

/// `frappe.model.default_fields`.
pub const DEFAULT_FIELDS: [&str; 8] = [
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];

/// `frappe.model.optional_fields`.
pub const OPTIONAL_FIELDS: [&str; 4] = ["_user_tags", "_assign", "_liked_by", "_seen"];

/// `frappe.model.core_doctypes_list` (`get_permitted_fields`).
pub const MODEL_CORE_DOCTYPES: [&str; 18] = [
    "DefaultValue",
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "User",
    "Role",
    "Has Role",
    "Page",
    "Module Def",
    "Print Format",
    "Report",
    "Customize Form",
    "Customize Form Field",
    "Property Setter",
    "Custom Field",
    "Client Script",
];

/// `database/query.py:CORE_DOCTYPES` (`DOCTYPES_FOR_DOCTYPE` + daftar tambahan): urutan default selalu
/// `creation DESC` dan meta tidak dibaca untuk konversi tanggal.
pub fn is_query_core_doctype(doctype: &str) -> bool {
    karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&doctype)
        || matches!(
            doctype,
            "Custom Field"
                | "Property Setter"
                | "Module Def"
                | "__Auth"
                | "__global_search"
                | "Singles"
                | "Sessions"
                | "Series"
        )
}

/// `frappe.bold(x)`.
pub(crate) fn bold(x: &str) -> String {
    format!("<strong>{x}</strong>")
}
