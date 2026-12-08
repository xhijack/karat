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
//! (default meta, eksplisit, kosong), `group_by` kolom, `limit`/`offset`, `distinct`. Sejak M2 filter lengkap
//! (tahap S7, `filters.rs`, `dates.rs`, `nested.rs`): semua bentuk `apply_filters` termasuk bersarang, semua
//! operator `OPERATOR_MAP`, nested set, `timespan`/`previous`/`next`, link/child di filter; utilitas `frappe.db`
//! ada di `dbutil.rs`. `run=0` JSON: [`QueryError::NotRun`]. Jawaban permission (semua user, M2 S9) datang
//! dari `karat_perm::PermEnv` lewat [`QueryPermission`].

pub mod ast;
pub mod child_query;
pub mod dates;
pub mod dbutil;
pub mod dynamic;
mod engine;
pub mod env;
pub mod exec;
mod fields;
mod filters;
mod functions;
mod labels;
mod list;
pub mod mysqldb;
pub mod nested;
mod order;
mod perm;
pub mod plan;
pub mod py;
#[cfg(test)]
mod testenv;

pub use engine::{Access, DEFAULT_ORDER_BY, GetQuery, SelectQuery, get_query};
pub use env::{FixedPermission, QueryEnv, QueryPermission};
pub use exec::{QueryOutput, RunOpts};
pub use filters::validate_doctype;
pub use list::{DatabaseQuery, ExecuteArgs, run_list};
pub use perm::{administrator_doc_plan, administrator_doc_plan_for, permitted_fields};
pub use plan::{
    CondPlan, CondRequest, DocPlan, DocPlanRequest, MaskedField, PermCond, PermPlan, PermTable,
    PlanRequest, PlanType,
};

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
    /// `DatabaseQuery.execute(run=False)` (`model/qb_query.py`): upstream mengembalikan objek `QueryBuilder`
    /// pypika alih-alih baris. Karat tidak memodelkannya sebagai data; pemanggil meniru akibatnya (mis.
    /// `reportview.get` -> `compress` -> `TypeError`). Tanpa penanganan khusus objek itu berakhir di respons
    /// HTTP: `json_handler` gagal di `build_response` lalu sekali lagi di `report_error`, exception lolos dari
    /// `app.py:application`, dan gunicorn menjawab 500 HTML polos ([`FrappeError::uncaught()`]).
    #[error("DatabaseQuery.execute(run=False) mengembalikan objek query")]
    NotRun,
    #[error(transparent)]
    Db(#[from] DbError),
    /// Exception Frappe dari lingkungan query ([`QueryEnv`]: meta tidak ada, error permission dari
    /// `karat-perm`, D-4 hook yang belum di-port), diteruskan apa adanya.
    #[error(transparent)]
    Frappe(#[from] FrappeError),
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
            py::PyExc::IndexError => QueryError::raise(ExcType::IndexError, e.message),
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
                    uncaught: false,
                }
            }
            QueryError::Raise { exc, message } => FrappeError::new(exc, message),
            QueryError::Unsupported(feature) => FrappeError::not_implemented(feature),
            QueryError::NotRun => FrappeError::uncaught(
                ExcType::TypeError,
                "Object of type QueryBuilder is not JSON serializable",
            ),
            QueryError::Db(db) => db.into(),
            QueryError::Frappe(f) => f,
        }
    }
}

// Konstanta `frappe.model` ada di `karat_core::model` (M2 S1, FR-META-2); nama M1 diekspor ulang.
/// `frappe.model.core_doctypes_list` (`get_permitted_fields`).
pub use karat_core::model::CORE_DOCTYPES as MODEL_CORE_DOCTYPES;
/// `database/query.py:CORE_DOCTYPES` (`DOCTYPES_FOR_DOCTYPE` + daftar tambahan): urutan default selalu
/// `creation DESC` dan meta tidak dibaca untuk konversi tanggal.
pub use karat_core::model::is_query_core_doctype;
pub use karat_core::model::{DEFAULT_FIELDS, OPTIONAL_FIELDS};

/// `frappe.bold(x)`.
pub(crate) fn bold(x: &str) -> String {
    format!("<strong>{x}</strong>")
}
