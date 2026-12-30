//! List query engine: port of `frappe/database/query.py:Engine.get_query` (FR-DB-1, FR-DB-3, FR-DB-5) and
//! `frappe/model/qb_query.py:DatabaseQuery.execute` (used by `frappe.desk.reportview` and `frappe.get_list`/
//! `get_all`).
//!
//! - SQL is built by `sea-query` (D-6) and then run through [`crate::qb`]. Filter values always become bind
//!   parameters. Column names are matched against meta (FR-DB-4): the parser only accepts upstream's identifier shapes
//!   (`\w+`, `` `tabX`.`f` ``), then the column is checked against the permitted fields (Administrator) or the meta
//!   columns (`ignore_permissions`).
//! - [`QueryMode::Compat`] = `db_query_compat=True` (reportview, `frappe.get_list`/`get_all`): `ORDER BY` without a
//!   direction becomes ASC, a filter on a nullable column is wrapped in `IFNULL`, `None` for `in`/`not in` becomes
//!   `("",)`. [`QueryMode::Qb`] = plain `frappe.qb.get_query` (gaps C10).
//! - Single table: pypika does not write the column namespace if the query has only one table, so all columns
//!   are written without the table name.
//!
//! M1 scope (docs/m1/reportview.md §5): column fields (plain, `` `tabX`.`f` ``, alias), list/dict/scalar filters with
//! the operators `= != < > <= =< >= => like not like in not in is between`, `or_filters`, `order_by` (meta default,
//! explicit, empty), `group_by` columns, `limit`/`offset`, `distinct`. Since M2 filters are complete (stage S7,
//! `filters.rs`, `dates.rs`, `nested.rs`): every `apply_filters` shape including nested ones, every operator in
//! `OPERATOR_MAP`, nested set, `timespan`/`previous`/`next`, link/child in filters; the `frappe.db` utilities are in
//! `dbutil.rs`. `run=0` JSON: [`QueryError::NotRun`]. Permission answers (all users, M2 S9) come from
//! `karat_perm::PermEnv` through [`QueryPermission`].

pub mod ast;
mod bounds;
pub mod child_query;
pub mod dates;
pub mod dbutil;
pub mod dynamic;
mod engine;
pub mod env;
pub mod exec;
mod fields;
mod filters;
mod flat;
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

pub use engine::{
    Access, DEFAULT_ORDER_BY, FilterConditions, GetQuery, SelectQuery, check_filter_field,
    filter_conditions, get_query,
};
pub use env::{FixedPermission, QueryEnv, QueryPermission};
pub use exec::{QueryOutput, RunOpts};
pub use filters::validate_doctype;
pub use list::{DatabaseQuery, ExecuteArgs, run_list};
pub use perm::{
    administrator_doc_plan, administrator_doc_plan_for, match_condition, permitted_fields,
};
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
    /// `frappe.qb.get_query(...)` without compat.
    Qb,
}

/// Query engine error. Mapped to a Frappe exception with the status and `_server_messages` of upstream.
#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    /// `frappe.throw(message, exc, title=...)`: the red message goes into `_server_messages`.
    #[error("{message}")]
    Throw {
        exc: ExcType,
        message: String,
        title: Option<&'static str>,
    },
    /// `raise Exc(message)` without `msgprint` (e.g. Python's `ValueError`, `KeyError`, `TypeError`).
    #[error("{message}")]
    Raise { exc: ExcType, message: String },
    /// D-4: a query shape that Karat M1 has not ported yet (`Karat M1: <feature>`).
    #[error("Karat M1: {0}")]
    Unsupported(String),
    /// `DatabaseQuery.execute(run=False)` (`model/qb_query.py`): upstream returns the pypika `QueryBuilder`
    /// object instead of rows. Karat does not model it as data; the caller replicates the consequence (e.g.
    /// `reportview.get` -> `compress` -> `TypeError`). Without special handling that object ends up in the HTTP
    /// response: `json_handler` fails in `build_response` and then again in `report_error`, the exception escapes from
    /// `app.py:application`, and gunicorn answers a plain HTML 500 ([`FrappeError::uncaught()`]).
    #[error("DatabaseQuery.execute(run=False) returns a query object")]
    NotRun,
    #[error(transparent)]
    Db(#[from] DbError),
    /// The query is above a size or depth limit (`bounds.rs`, DEV-83). Separate from [`QueryError::Frappe`] so that the
    /// wrapper for nested filter errors does not copy the filters into the message.
    #[error(transparent)]
    Limit(Box<FrappeError>),
    /// Frappe exception from the query environment ([`QueryEnv`]: missing meta, permission error from
    /// `karat-perm`, D-4 for a hook that is not ported yet), passed on as it is.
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
            QueryError::Limit(e) => *e,
            QueryError::Frappe(f) => f,
        }
    }
}

// The `frappe.model` constants are in `karat_core::model` (M2 S1, FR-META-2); the M1 names are re-exported.
/// `frappe.model.core_doctypes_list` (`get_permitted_fields`).
pub use karat_core::model::CORE_DOCTYPES as MODEL_CORE_DOCTYPES;
/// `database/query.py:CORE_DOCTYPES` (`DOCTYPES_FOR_DOCTYPE` + an extra list): the default order is always
/// `creation DESC` and meta is not read for the date conversion.
pub use karat_core::model::is_query_core_doctype;
pub use karat_core::model::{DEFAULT_FIELDS, OPTIONAL_FIELDS};

/// `frappe.bold(x)`.
pub(crate) fn bold(x: &str) -> String {
    format!("<strong>{x}</strong>")
}
