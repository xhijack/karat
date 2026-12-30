//! `WHERE` filters (FR-DB-3): `database/query.py`: `Engine.apply_filters`, `apply_or_filters`, `apply_list_filters`,
//! `apply_dict_filters`, `_build_criterion_for_simple_filter`, `_parse_nested_filters`, `_condition_to_criterion`,
//! `_validate_and_prepare_filter_field`, `check_filter_field_permission`, `_get_is_set_empty_value`,
//! `_is_field_nullable`, `_get_ifnull_fallback`, `_should_apply_ifnull`, `_apply_datetime_field_filter_conversion`;
//! `database/operator_map.py`: `OPERATOR_MAP`, `func_in`, `func_not_in`, `func_between`, `func_is`, `func_regex`,
//! `ilike`; `database/utils.py:convert_to_value`.
//!
//! Filters are built **async** because upstream reads meta, permissions, and the DB in the middle of building a query:
//! automatic child joins (child meta), link/child fields (`LinkTableField`/`ChildTableField`, the target's permission
//! condition in `ON`), field permissions of another DocType, nested set (`lft/rgt` query). The order of the steps and
//! the error texts follow upstream, including Python errors (`KeyError`, `TypeError`, `ValueError`, `AttributeError`)
//! and values that pypika writes as they are so that MariaDB rejects them with 1064 ([`Criterion::Malformed`],
//! [`Criterion::Matching`]).

use super::ast::{ArithOp, CmpOp, Criterion, Select, TableRef, Term, join_depth};
use super::bounds::{Parts, too_deep};
use super::dates;
use super::dynamic::{self, DynamicField, LinkAliases, LinkPerm};
use super::engine::require_meta;
use super::env::QueryEnv;
use super::nested;
use super::perm;
use super::plan::DocPlanRequest;
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use karat_core::busy::Pace;
use karat_core::limits::QUERY_CRITERIA_DEPTH;
use karat_core::model::{
    CHILD_TABLE_FIELDS, DEFAULT_FIELDS, NUMERIC_FIELDTYPES, OPTIONAL_FIELDS, get_default_df,
    is_query_core_doctype,
};
use karat_core::{BoxFuture, DocMeta, ExcType, FrappeError};
use regex::Regex;
use serde_json::Value as Json;
use std::sync::{Arc, LazyLock};

/// Keys of `OPERATOR_MAP` (`database/operator_map.py`).
const OPERATOR_MAP: [&str; 21] = [
    "+", "=", "-", "!=", "<", ">", "<=", "=<", ">=", "=>", "/", "*", "in", "not in", "like",
    "ilike", "not like", "regex", "between", "is", "timespan",
];

/// `BACKTICK_FIELD_PARSE_REGEX` = ``^`tab([\w\s-]+)`\.(`?)(\w+)\2$`` (`$` in Python also matches before a final `\n`).
static BACKTICK_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^`tab([\w\s-]+)`\.(?:`(\w+)`|(\w+))\n?$").ok());

/// `SIMPLE_FIELD_PATTERN` = `^\w+$` (`re.match`: `$` also matches before a final `\n`).
static SIMPLE_FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\w+\n?$").ok());

fn re(r: &'static LazyLock<Option<Regex>>) -> QueryResult<&'static Regex> {
    r.as_ref()
        .ok_or_else(|| QueryError::unsupported("a filter regex pattern failed to compile"))
}

/// `frappe.qb.DocType(name)` -> `Base.validate_doctype` (`query_builder/builder.py`): `TABLE_NAME_PATTERN =
/// ^[\w -]*$` (ASCII; Python's `$` also matches before a final `\n`), otherwise `frappe.throw("Invalid DocType: X")`.
pub fn validate_doctype(name: &str) -> QueryResult<()> {
    let body = name.strip_suffix('\n').unwrap_or(name);
    if body
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b' ' | b'-'))
    {
        Ok(())
    } else {
        Err(QueryError::throw(
            ExcType::ValidationError,
            format!("Invalid DocType: {name}"),
        ))
    }
}

/// `frappe.get_meta(x)` for a filter DocType that is not str (`check_filter_field_permission` ->
/// `_check_field_permission`): `Meta(x)` loads `frappe.db.get_value("DocType", x, "*")`. Number/bool: there is no
/// row -> `DoesNotExistError` "DocType 5 not found"; list: `Meta.load_from_db` checks `self.name in
/// special_doctypes` -> `TypeError` unhashable. A dict becomes a `get_value` filter on `tabDocType` (loads the matching
/// DocType): D-4.
fn meta_of_non_str(v: &Json) -> QueryError {
    match v {
        Json::Array(_) => {
            // `Document.load_from_db` already did `frappe.throw("DocType ['a'] not found")` (the message is in
            // `message_log`) before `Meta.load_from_db` catches it and then fails with `TypeError` (a new exception
            // without an exc id).
            let mut e = FrappeError::throw(
                ExcType::DoesNotExistError,
                format!("DocType {} not found", py::str_of(v)),
            );
            e.exc = ExcType::TypeError;
            e.message = "cannot use 'list' as a set element (unhashable type: 'list')".into();
            e.exc_id = None;
            QueryError::Frappe(e)
        }
        // STUB S-QUERY-08: `frappe.get_meta(dict)` (DocType loaded through a dict filter) is not ported yet.
        Json::Object(_) => {
            QueryError::unsupported("DocType given as a dict in a four-element filter")
        }
        other => QueryError::Frappe(
            FrappeError::throw(
                ExcType::DoesNotExistError,
                format!("DocType {} not found", py::str_of(other)),
            )
            .with_doctype("DocType"),
        ),
    }
}

/// `TABLE_NAME_PATTERN.match(x)` on a value that is not str (`frappe.qb.DocType(x)`).
fn doctype_type_error(v: &Json) -> QueryError {
    QueryError::raise(
        ExcType::TypeError,
        format!(
            "expected string or bytes-like object, got '{}'",
            py::type_name(v)
        ),
    )
}

/// `filters[1].lower() in OPERATOR_MAP` (detection of the filter shape).
fn is_operator(op: &str) -> bool {
    OPERATOR_MAP.contains(&op.to_lowercase().as_str())
}

/// Filter context of one query (the `Engine` attributes that filters read).
pub(crate) struct FilterCtx<'a> {
    /// `self.doctype`.
    pub doctype: &'a str,
    /// Main table (`self.table`).
    pub table: &'a TableRef,
    /// Meta of the main DocType.
    pub meta: &'a Arc<DocMeta>,
    pub mode: QueryMode,
    /// `self.apply_permissions` (`env.perm()` must be set if true).
    pub apply_permissions: bool,
    /// `self.parent_doctype` (only if the main DocType is a child table).
    pub parent_doctype: Option<&'a str>,
    /// `self.reference_doctype` (permission condition of a link join).
    pub reference_doctype: Option<&'a str>,
    pub ignore_user_permissions: bool,
}

/// `apply_filters(filters)`, then `apply_or_filters(or_filters)`: the `filters` criteria are ANDed one by one into
/// `WHERE`, the `or_filters` are collected and then ORed into one criterion. Joins that link/child fields need
/// are added to `sel`.
pub(crate) async fn apply_where(
    cx: &FilterCtx<'_>,
    sel: &mut Select,
    links: &mut LinkAliases,
    env: &mut dyn QueryEnv,
    filters: Option<&Json>,
    or_filters: Option<&Json>,
) -> QueryResult<()> {
    let mut f = Filters {
        cx,
        sel,
        links,
        env,
        parts: Parts::default(),
    };
    if let Some(filters) = filters {
        let mut and = Joined::default();
        f.apply(filters, &mut and).await?;
        f.sel.wheres.extend(and.items);
    }
    if let Some(or_filters) = or_filters {
        let mut ors = Joined::default();
        f.apply(or_filters, &mut ors).await?;
        match ors.items.len() {
            0 => {}
            1 => f.sel.wheres.extend(ors.items),
            _ => f.sel.wheres.push(Criterion::Any(ors.items)),
        }
    }
    Ok(())
}

/// Criteria that will be joined into one tree, with the depth of that tree ([`Criterion::depth`]).
#[derive(Default)]
struct Joined {
    items: Vec<Criterion>,
    depth: usize,
}

impl Joined {
    /// `RecursionError` before the tree gets deeper than [`QUERY_CRITERIA_DEPTH`].
    fn push(&mut self, c: Criterion) -> QueryResult<()> {
        self.depth = join_depth(self.depth, c.depth());
        if self.depth > QUERY_CRITERIA_DEPTH {
            return Err(too_deep());
        }
        self.items.push(c);
        Ok(())
    }
}

/// One level of `_parse_nested_filters`: the list being read and the criterion joined so far.
struct Group<'j> {
    list: &'j [Json],
    next: usize,
    /// The last operator read was `or`.
    any: bool,
    acc: Option<(Criterion, usize)>,
}

impl<'j> Group<'j> {
    fn new(list: &'j [Json]) -> Self {
        Self {
            list,
            next: 0,
            any: false,
            acc: None,
        }
    }

    /// The next condition (after its operator is read), `None` if the list is used up.
    fn operand(&mut self) -> QueryResult<Option<&'j Json>> {
        let Some(item) = self.list.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        if self.next == 1 {
            if !item.is_array() {
                return Err(QueryError::throw(
                    ExcType::ValidationError,
                    format!(
                        "Invalid start for filter condition: {}. Expected a list or tuple.",
                        py::str_of(item)
                    ),
                ));
            }
            return Ok(Some(item));
        }
        self.any = match item.as_str().map(str::to_lowercase).as_deref() {
            Some("and") => false,
            Some("or") => true,
            _ => {
                return Err(QueryError::throw(
                    ExcType::ValidationError,
                    format!(
                        "Expected 'and' or 'or' operator, found: {}",
                        py::str_of(item)
                    ),
                ));
            }
        };
        let Some(next) = self.list.get(self.next) else {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                format!(
                    "Filter condition missing after operator: {}",
                    py::str_of(item)
                ),
            ));
        };
        self.next += 1;
        if !next.is_array() {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                format!(
                    "Invalid filter condition: {}. Expected a list or tuple.",
                    py::str_of(next)
                ),
            ));
        }
        Ok(Some(next))
    }

    /// Join condition `c` (left to right without precedence).
    fn join(&mut self, c: Criterion, depth: usize) -> QueryResult<()> {
        self.acc = Some(match self.acc.take() {
            None => (c, depth),
            Some((acc, acc_depth)) => {
                let depth = join_depth(acc_depth, depth);
                if depth > QUERY_CRITERIA_DEPTH {
                    return Err(too_deep());
                }
                let pair = vec![acc, c];
                let joined = if self.any {
                    Criterion::Any(pair)
                } else {
                    Criterion::All(pair)
                };
                (joined, depth)
            }
        });
        Ok(())
    }
}

/// `_condition_to_criterion`: a condition whose content is a nested list again (`[[...], "and", ...]`).
fn nested_group(condition: &Json) -> Option<&[Json]> {
    match condition {
        Json::Array(c) if c.len() >= 2 && c[1].is_string() && c[0].is_array() => Some(c),
        _ => None,
    }
}

/// Filter value during `_build_criterion_for_simple_filter`.
#[derive(Debug, Clone, PartialEq)]
enum V {
    /// Python value from `json.loads` + `convert_to_value`.
    Py(Json),
    /// Tuple made by upstream: `("",)` for an empty list/`None` in compat, `tuple(names)` for a name list filter, the
    /// `between` pair from the date conversion.
    Tuple(Vec<Json>),
}

impl V {
    fn is_none(&self) -> bool {
        matches!(self, V::Py(Json::Null))
    }

    /// `bool(_value)`.
    fn truthy(&self) -> bool {
        match self {
            V::Py(v) => py::truthy(v),
            V::Tuple(items) => !items.is_empty(),
        }
    }

    /// `isinstance(_value, list | tuple)`: its elements.
    fn seq(&self) -> Option<&[Json]> {
        match self {
            V::Py(Json::Array(items)) | V::Tuple(items) => Some(items),
            V::Py(_) => None,
        }
    }

    /// Value that pypika writes as one operand. The one-element tuple `('')` equals its scalar.
    fn operand(&self) -> Json {
        match self {
            V::Py(v) => v.clone(),
            V::Tuple(items) if items.len() == 1 => items[0].clone(),
            V::Tuple(items) => Json::Array(items.clone()),
        }
    }
}

/// `convert_to_value(o)`: bool -> int, dict -> `frappe.as_json(o)`.
fn convert_to_value(v: &Json) -> Json {
    match v {
        Json::Bool(b) => Json::from(i64::from(*b)),
        Json::Object(_) => Json::String(karat_core::json::as_json(v)),
        other => other.clone(),
    }
}

/// Scalar value as a bind (`ParameterizedValueWrapper`; numbers and `true`/`null` equal pypika's literals).
fn scalar(v: &Json) -> Term {
    Term::Val(match v {
        Json::Null => sea_query::Value::String(None),
        Json::Bool(b) => sea_query::Value::BigInt(Some(i64::from(*b))),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                sea_query::Value::BigInt(Some(i))
            } else if let Some(u) = n.as_u64() {
                sea_query::Value::BigUnsigned(Some(u))
            } else {
                sea_query::Value::Double(n.as_f64())
            }
        }
        Json::String(s) => sea_query::Value::String(Some(s.clone())),
        // Not called for list/dict (see `Lit`).
        Json::Array(_) | Json::Object(_) => sea_query::Value::String(None),
    })
}

fn is_scalar(v: &Json) -> bool {
    !matches!(v, Json::Array(_) | Json::Object(_))
}

/// pypika literal of a Python list/dict (`[1,2]`, `{'a': 1}`): invalid SQL, which MariaDB rejects with 1064. The
/// template only has punctuation and `?`; scalar values are still bound (D-6).
#[derive(Default)]
struct Lit {
    template: String,
    values: Vec<Term>,
}

impl Lit {
    fn of(v: &Json) -> Self {
        let mut l = Lit::default();
        l.push(v);
        l
    }

    fn push(&mut self, v: &Json) {
        match v {
            Json::Array(items) => {
                self.template.push('[');
                for (i, x) in items.iter().enumerate() {
                    if i > 0 {
                        self.template.push(',');
                    }
                    self.push(x);
                }
                self.template.push(']');
            }
            Json::Object(m) => {
                self.template.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        self.template.push_str(", ");
                    }
                    self.template.push_str("?: ");
                    self.values.push(Term::val(k.clone()));
                    self.push(x);
                }
                self.template.push('}');
            }
            other => {
                self.template.push('?');
                self.values.push(scalar(other));
            }
        }
    }
}

/// Binary criterion `l <op> v`; a list/dict `v` becomes the pypika literal that MariaDB rejects (1064).
fn binary(
    l: Term,
    sql_op: &'static str,
    v: &Json,
    ok: impl FnOnce(Term, Term) -> Criterion,
) -> Criterion {
    if is_scalar(v) {
        ok(l, scalar(v))
    } else {
        let lit = Lit::of(v);
        Criterion::Malformed {
            l,
            template: format!("? {sql_op} {}", lit.template),
            values: lit.values,
        }
    }
}

/// `table.name == name` (nested set query): a list/dict value becomes a pypika literal.
pub(crate) fn operand_eq(l: Term, v: &Json) -> Criterion {
    binary(l, "=", v, |l, r| Criterion::cmp(l, CmpOp::Eq, r))
}

/// Elements of `IN (...)`: all scalars become `Criterion::In`, otherwise a pypika literal.
fn in_list(l: Term, items: &[Json], negated: bool) -> Criterion {
    if items.iter().all(is_scalar) {
        Criterion::In {
            l,
            values: items.iter().map(scalar).collect(),
            negated,
        }
    } else {
        let mut lit = Lit::default();
        for (i, x) in items.iter().enumerate() {
            if i > 0 {
                lit.template.push(',');
            }
            lit.push(x);
        }
        Criterion::Malformed {
            l,
            template: format!(
                "? {} ({})",
                if negated { "NOT IN" } else { "IN" },
                lit.template
            ),
            values: lit.values,
        }
    }
}

/// `value.split(",")` for str, the elements for list/tuple, otherwise the iteration `TypeError`.
fn iterate_values(v: &V) -> QueryResult<Vec<Json>> {
    match v {
        V::Py(Json::String(s)) => Ok(s.split(',').map(|p| Json::String(p.to_owned())).collect()),
        V::Py(Json::Array(items)) | V::Tuple(items) => Ok(items.clone()),
        V::Py(other) => Err(QueryError::raise(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py::type_name(other)),
        )),
    }
}

/// `func_in`: `None` becomes `""`; if there is a `""`, `| key.isnull()`.
fn func_in(l: Term, value: &V) -> QueryResult<Criterion> {
    let items: Vec<Json> = iterate_values(value)?
        .into_iter()
        .map(|v| {
            if v.is_null() {
                Json::String(String::new())
            } else {
                v
            }
        })
        .collect();
    let has_empty = items.iter().any(|v| v.as_str() == Some(""));
    let isin = in_list(l.clone(), &items, false);
    Ok(if has_empty {
        Criterion::Any(vec![isin, l.is_null()])
    } else {
        isin
    })
}

/// `func_not_in`: str is split on commas, list/tuple as they are (`None` stays `NULL`); other values fail when pypika
/// walks the criterion (`AttributeError: '<type>' object has no attribute 'nodes_'`).
fn func_not_in(l: Term, value: &V) -> QueryResult<Criterion> {
    match value {
        V::Py(Json::String(_) | Json::Array(_)) | V::Tuple(_) => {
            Ok(in_list(l, &iterate_values(value)?, true))
        }
        V::Py(other) => Err(QueryError::raise(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'nodes_'",
                py::type_name(other)
            ),
        )),
    }
}

/// `func_between`: `key[slice(*value)]` (`slice(a)` -> `BETWEEN NULL AND a`, `slice(a, b, c)` -> `BETWEEN a AND
/// b`).
fn func_between(l: Term, value: &V) -> QueryResult<Criterion> {
    let items: Vec<Json> = match value {
        V::Py(Json::Array(items)) | V::Tuple(items) => items.clone(),
        V::Py(Json::String(s)) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        V::Py(other) => {
            return Err(QueryError::raise(
                ExcType::TypeError,
                format!(
                    "slice() argument after * must be an iterable, not {}",
                    py::type_name(other)
                ),
            ));
        }
    };
    let (lo, hi) = match items.as_slice() {
        [] => {
            return Err(QueryError::raise(
                ExcType::TypeError,
                "slice expected at least 1 argument, got 0",
            ));
        }
        [stop] => (Json::Null, stop.clone()),
        [start, stop] | [start, stop, _] => (start.clone(), stop.clone()),
        more => {
            return Err(QueryError::raise(
                ExcType::TypeError,
                format!("slice expected at most 3 arguments, got {}", more.len()),
            ));
        }
    };
    Ok(if is_scalar(&lo) && is_scalar(&hi) {
        Criterion::Between {
            l,
            lo: scalar(&lo),
            hi: scalar(&hi),
        }
    } else {
        let (a, b) = (Lit::of(&lo), Lit::of(&hi));
        Criterion::Malformed {
            l,
            template: format!("? BETWEEN {} AND {}", a.template, b.template),
            values: a.values.into_iter().chain(b.values).collect(),
        }
    })
}

/// `func_is(key, value, empty_value)`.
fn func_is(l: Term, value: &V, empty: &Empty) -> QueryResult<Criterion> {
    // `cstr(value).lower()`.
    let text = match value {
        V::Py(Json::Null) => String::new(),
        V::Py(v) => py::str_of(v),
        V::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(py::repr).collect();
            if parts.len() == 1 {
                format!("({},)", parts[0])
            } else {
                format!("({})", parts.join(", "))
            }
        }
    };
    let empty_term = |e: &Empty| match e {
        Empty::Zero => Term::val(0i64),
        Empty::Str(s) => Term::val(*s),
        Empty::Null => Term::Val(sea_query::Value::String(None)),
    };
    match text.to_lowercase().as_str() {
        "set" => Ok(match empty {
            Empty::Null => l.is_not_null(),
            e => l.ne(empty_term(e)),
        }),
        "not set" => Ok(match empty {
            Empty::Null => l.is_null(),
            e => Criterion::Any(vec![l.clone().is_null(), l.eq(empty_term(e))]),
        }),
        _ => Err(QueryError::raise(
            ExcType::ValueError,
            "`is` operator only supports `set` and `not set` as value",
        )),
    }
}

/// Empty value of `is set`/`is not set` (`IS_SET_EMPTY_VALUES`).
#[derive(Debug, Clone, PartialEq)]
enum Empty {
    /// `None`: only NULL is empty (Date/Datetime).
    Null,
    Str(&'static str),
    Zero,
}

/// `IS_SET_EMPTY_VALUES.get(fieldtype, "")`.
fn is_set_empty(fieldtype: Option<&str>) -> Empty {
    match fieldtype {
        Some(ft) if NUMERIC_FIELDTYPES.contains(&ft) || ft == "Rating" || ft == "Duration" => {
            Empty::Zero
        }
        Some("Time") => Empty::Str("00:00:00"),
        Some("Date" | "Datetime") => Empty::Null,
        _ => Empty::Str(""),
    }
}

/// `fallback_value == _value` Python (`0 == 0.0`).
fn fallback_eq(fallback: &Json, value: &V) -> bool {
    match (fallback, value) {
        (Json::String(a), V::Py(Json::String(b))) => a == b,
        (Json::Number(a), V::Py(Json::Number(b))) => a.as_f64() == b.as_f64(),
        _ => false,
    }
}

/// Result of `_validate_and_prepare_filter_field`: the column and the DocType of its table (`_get_field_doctype`).
struct Prepared {
    term: Term,
    doctype: String,
}

/// Filter builder of one query (`Engine` during `apply_filters`).
struct Filters<'a, 'q> {
    cx: &'a FilterCtx<'a>,
    sel: &'q mut Select,
    links: &'q mut LinkAliases,
    env: &'q mut dyn QueryEnv,
    /// Remaining budget for the conditions and values of `filters` + `or_filters`.
    parts: Parts,
}

impl Filters<'_, '_> {
    /// Meta of the DocType if it exists (`frappe.get_meta` inside a `try`).
    async fn meta_opt(&mut self, doctype: &str) -> QueryResult<Option<Arc<DocMeta>>> {
        if doctype == self.cx.doctype {
            return Ok(Some(self.cx.meta.clone()));
        }
        self.env.meta(doctype).await
    }

    /// `frappe.get_meta(doctype)` without `try`: missing -> `DoesNotExistError`.
    async fn meta_req(&mut self, doctype: &str) -> QueryResult<Arc<DocMeta>> {
        if doctype == self.cx.doctype {
            return Ok(self.cx.meta.clone());
        }
        require_meta(self.env, doctype).await
    }

    /// `check_filter_field_permission(doctype, fieldname, parent_doctype)`.
    async fn check_filter_field(
        &mut self,
        doctype: &str,
        fieldname: &str,
        parent: Option<&str>,
    ) -> QueryResult<()> {
        if !self.cx.apply_permissions || OPTIONAL_FIELDS.contains(&fieldname) {
            return Ok(());
        }
        let meta = self.meta_req(doctype).await?;
        let provider = self.env.perm().ok_or_else(|| {
            QueryError::unsupported("filter with permission but without a permission provider")
        })?;
        let plan = provider
            .doc_plan(DocPlanRequest {
                doctype,
                parenttype: parent,
                ptype: None,
            })
            .await?;
        perm::check_field(&meta, doctype, &plan, fieldname, true)
    }

    /// Table of DocType `doctype` (the main table if it is the same).
    fn table_of(&self, doctype: &str) -> TableRef {
        if doctype == self.cx.doctype {
            self.cx.table.clone()
        } else {
            TableRef::doctype(doctype)
        }
    }

    /// `_validate_and_prepare_filter_field(field, doctype)`.
    async fn prepare_field(
        &mut self,
        field: &Json,
        doctype: Option<&Json>,
    ) -> QueryResult<Prepared> {
        let f = match field {
            Json::String(s) => s.as_str(),
            Json::Array(_) | Json::Object(_) => {
                // `"`" in field` / `"." in field` checks list membership/dict keys, then the str method fails.
                let has = |needle: &str| match field {
                    Json::Array(items) => items.iter().any(|x| x.as_str() == Some(needle)),
                    Json::Object(m) => m.contains_key(needle),
                    _ => false,
                };
                let t = py::type_name(field);
                let msg = if has("`") {
                    (
                        ExcType::AttributeError,
                        format!("'{t}' object has no attribute 'strip'"),
                    )
                } else if has(".") {
                    (
                        ExcType::AttributeError,
                        format!("'{t}' object has no attribute 'lower'"),
                    )
                } else {
                    (
                        ExcType::TypeError,
                        format!("expected string or bytes-like object, got '{t}'"),
                    )
                };
                return Err(QueryError::raise(msg.0, msg.1));
            }
            other => {
                return Err(QueryError::raise(
                    ExcType::TypeError,
                    format!(
                        "argument of type '{}' is not a container or iterable",
                        py::type_name(other)
                    ),
                ));
            }
        };

        // `` `tabDocType`.`fieldname` ``: a column of that DocType without a join (another table fails with 1054 when
        // run).
        if f.contains('`') {
            let stripped = karat_core::pystr::py_strip(f);
            if let Some(caps) = re(&BACKTICK_FIELD)?.captures(stripped) {
                let table_doctype = caps.get(1).map_or("", |m| m.as_str()).to_owned();
                let name = caps
                    .get(2)
                    .or_else(|| caps.get(3))
                    .map_or("", |m| m.as_str())
                    .to_owned();
                self.check_filter_field(&table_doctype, &name, None).await?;
                validate_doctype(&table_doctype)?;
                return Ok(Prepared {
                    term: Term::col(&self.table_of(&table_doctype), &name),
                    doctype: table_doctype,
                });
            }
            return Err(QueryError::throw_titled(
                ExcType::ValidationError,
                format!("Filter fields have invalid backtick notation: {f}"),
                "Invalid Filter",
            ));
        }

        // `link_field.target` or `table_field.target` (without the `tabX.f` notation).
        if f.contains('.') {
            return match dynamic::parse(f, self.cx.doctype, self.cx.meta, false)? {
                Some(DynamicField::Link {
                    doctype: target,
                    fieldname,
                    link_fieldname,
                    ..
                }) => {
                    self.check_filter_field(&target, &fieldname, None).await?;
                    let perm = self.cx.apply_permissions.then_some(LinkPerm {
                        reference_doctype: self.cx.reference_doctype,
                        ignore_user_permissions: self.cx.ignore_user_permissions,
                    });
                    let table = dynamic::join_link(
                        self.sel,
                        self.links,
                        self.env,
                        perm,
                        &target,
                        &link_fieldname,
                    )
                    .await?;
                    Ok(Prepared {
                        term: Term::col(&table, &fieldname),
                        doctype: target,
                    })
                }
                Some(DynamicField::Child {
                    doctype: child,
                    fieldname,
                    parent_doctype,
                    parent_fieldname,
                    ..
                }) => {
                    self.check_filter_field(&child, &fieldname, Some(&parent_doctype))
                        .await?;
                    let table = dynamic::join_child(
                        self.sel,
                        &child,
                        &parent_doctype,
                        parent_fieldname.as_deref(),
                    );
                    Ok(Prepared {
                        term: Term::col(&table, &fieldname),
                        doctype: child,
                    })
                }
                None => Err(QueryError::throw_titled(
                    ExcType::ValidationError,
                    format!(
                        "Invalid filter field format: {f}. Use 'fieldname' or 'link_fieldname.target_fieldname'."
                    ),
                    "Invalid Filter",
                )),
            };
        }

        if !re(&SIMPLE_FIELD)?.is_match(f) {
            return Err(QueryError::throw_titled(
                ExcType::ValidationError,
                format!(
                    "Invalid characters in fieldname: {f}. Only letters, numbers, and underscores are allowed."
                ),
                "Invalid Filter",
            ));
        }

        let doctype_given = doctype.filter(|d| py::truthy(d));
        let parent_for_perm = doctype_given.and(self.cx.parent_doctype);
        if let Some(d_json) = doctype_given
            && d_json.as_str() != Some(self.cx.doctype)
        {
            let Some(d) = d_json.as_str() else {
                // Not a child table (`df.options == doctype` is never true): `check_filter_field_permission`
                // calls `frappe.get_meta(<not str>)` first, then `frappe.qb.DocType(<not str>)`.
                if self.cx.apply_permissions && !OPTIONAL_FIELDS.contains(&f) {
                    return Err(meta_of_non_str(d_json));
                }
                return Err(doctype_type_error(d_json));
            };
            // Child table of the main DocType -> join with `parentfield`; another DocType -> a column of that table
            // without a join.
            let parent_fieldname = self
                .cx
                .meta
                .table_doctypes(false)
                .into_iter()
                .find(|(_, options)| options == d)
                .map(|(fieldname, _)| fieldname);
            let Some(parent_fieldname) = parent_fieldname else {
                self.check_filter_field(d, f, parent_for_perm).await?;
                validate_doctype(d)?;
                return Ok(Prepared {
                    term: Term::col(&TableRef::doctype(d), f),
                    doctype: d.to_owned(),
                });
            };
            let main = self.cx.doctype;
            self.check_filter_field(d, f, Some(main)).await?;
            let table = dynamic::join_child(self.sel, d, main, Some(&parent_fieldname));
            return Ok(Prepared {
                term: Term::col(&table, f),
                doctype: d.to_owned(),
            });
        }

        // A field that is not in the main DocType is looked up in its child tables (automatic join), except for
        // CORE_DOCTYPES.
        let standard = DEFAULT_FIELDS.contains(&f)
            || OPTIONAL_FIELDS.contains(&f)
            || CHILD_TABLE_FIELDS.contains(&f);
        if !is_query_core_doctype(self.cx.doctype)
            && doctype_given.is_none()
            && !standard
            && !self.cx.meta.has_field(f)
        {
            for (fieldname, options) in self.cx.meta.table_doctypes(true) {
                let Some(child_meta) = self.env.meta(&options).await? else {
                    continue;
                };
                if child_meta.has_field(f) {
                    let main = self.cx.doctype;
                    self.check_filter_field(&options, f, Some(main)).await?;
                    let table = dynamic::join_child(self.sel, &options, main, Some(&fieldname));
                    return Ok(Prepared {
                        term: Term::col(&table, f),
                        doctype: options,
                    });
                }
            }
        }
        let target = doctype_given
            .and_then(Json::as_str)
            .unwrap_or(self.cx.doctype)
            .to_owned();
        self.check_filter_field(&target, f, parent_for_perm).await?;
        Ok(Prepared {
            term: Term::col(&self.table_of(&target), f),
            doctype: target,
        })
    }

    /// `_is_field_nullable(doctype, fieldname)`. Upstream reads the meta from `client_cache` (missing = nullable);
    /// Karat always reads the meta. A column that is treated as not nullable here really is NOT NULL in the Frappe
    /// schema, so the resulting rows are the same (docs/m1/reportview.md 6.13).
    async fn is_field_nullable(&mut self, doctype: &str, fieldname: &str) -> QueryResult<bool> {
        if matches!(fieldname, "name" | "modified" | "creation") {
            return Ok(false);
        }
        let Some(meta) = self.meta_opt(doctype).await? else {
            return Ok(true);
        };
        let Some(df) = meta.get_field(fieldname) else {
            return Ok(true);
        };
        if matches!(
            df.fieldtype(),
            "Check" | "Float" | "Int" | "Currency" | "Percent"
        ) {
            return Ok(false);
        }
        Ok(!df.truthy("not_nullable"))
    }

    /// `meta.get_field(fieldname).fieldtype` (no meta -> None).
    async fn df_fieldtype(
        &mut self,
        doctype: &str,
        fieldname: &str,
    ) -> QueryResult<Option<String>> {
        Ok(self
            .meta_opt(doctype)
            .await?
            .and_then(|m| m.get_field(fieldname).map(|df| df.fieldtype().to_owned())))
    }

    /// `_get_ifnull_fallback(doctype, fieldname)` as a Python value (`''` -> `""`, `0` -> int).
    async fn ifnull_fallback(&mut self, doctype: &str, fieldname: &str) -> QueryResult<Json> {
        let Some(meta) = self.meta_opt(doctype).await? else {
            return Ok(Json::String(String::new()));
        };
        let ft = match meta.get_field(fieldname) {
            Some(df) => Some(df.fieldtype().to_owned()),
            None => get_default_df(fieldname).map(|d| d.fieldtype.to_owned()),
        };
        Ok(match ft.as_deref() {
            Some("Date" | "Datetime") => Json::String("0001-01-01".into()),
            Some("Time") => Json::String("00:00:00".into()),
            Some("Float" | "Int" | "Currency" | "Percent" | "Check") => Json::from(0),
            _ => Json::String(String::new()),
        })
    }

    /// `_should_apply_ifnull(doctype, fieldname, operator, value)`.
    async fn should_apply_ifnull(
        &mut self,
        doctype: &str,
        fieldname: &str,
        op: &str,
        value: &V,
    ) -> QueryResult<bool> {
        if self.cx.mode != QueryMode::Compat || !self.is_field_nullable(doctype, fieldname).await? {
            return Ok(false);
        }
        if value.is_none() {
            return Ok(false);
        }
        let op = op.to_lowercase();
        if op == "like" || op == "is" {
            return Ok(false);
        }
        if op == "=" && value.truthy() {
            return Ok(false);
        }
        let ft = self.df_fieldtype(doctype, fieldname).await?;
        let is_datetime = matches!(ft.as_deref(), Some("Date" | "Datetime"));
        let is_cm = matches!(fieldname, "creation" | "modified");
        if (op == ">" || op == ">=" || op == "between") && (is_datetime || is_cm) {
            return Ok(false);
        }
        if op == "in" {
            return Ok(match value.seq() {
                Some(items) => items.iter().any(|v| v.is_null() || v.as_str() == Some("")),
                None => false,
            });
        }
        Ok(true)
    }

    /// `_get_is_set_empty_value(doctype, fieldname)`: `get_default_df(f) or get_meta(doctype).get_field(f)`.
    async fn is_set_empty_value(&mut self, doctype: &str, fieldname: &str) -> QueryResult<Empty> {
        if let Some(d) = get_default_df(fieldname) {
            return Ok(is_set_empty(Some(d.fieldtype)));
        }
        let ft = self.df_fieldtype(doctype, fieldname).await?;
        Ok(is_set_empty(ft.as_deref()))
    }

    /// `apply_filters(filters, collect)`.
    fn apply<'s>(
        &'s mut self,
        filters: &'s Json,
        out: &'s mut Joined,
    ) -> BoxFuture<'s, QueryResult<()>> {
        Box::pin(async move {
            match filters {
                Json::Null => Ok(()),
                v if py::is_filter_value(v) => {
                    let c = self
                        .build(
                            &Json::String("name".into()),
                            &V::Py(convert_to_value(v)),
                            &Json::String("=".into()),
                            None,
                        )
                        .await?;
                    out.push(c)
                }
                Json::Object(map) => {
                    for (field, value) in map {
                        out.push(self.dict_filter(field, value).await?)?;
                    }
                    Ok(())
                }
                Json::Array(list) => self.apply_list(filters, list, out).await,
                other => Err(QueryError::raise(
                    ExcType::ValueError,
                    format!("Unsupported filters type: {}", py::type_name(other)),
                )),
            }
        })
    }

    /// One key of `apply_dict_filters`: a list value is unpacked, `operator, value = value`.
    async fn dict_filter(&mut self, field: &str, value: &Json) -> QueryResult<Criterion> {
        self.parts.take_values(value)?;
        let (op, value) = match value {
            Json::Array(pair) if pair.len() == 2 => (pair[0].clone(), pair[1].clone()),
            Json::Array(pair) if pair.len() < 2 => {
                return Err(QueryError::raise(
                    ExcType::ValueError,
                    format!(
                        "not enough values to unpack (expected 2, got {})",
                        pair.len()
                    ),
                ));
            }
            Json::Array(pair) => {
                return Err(QueryError::raise(
                    ExcType::ValueError,
                    format!("too many values to unpack (expected 2, got {})", pair.len()),
                ));
            }
            other => (Json::String("=".into()), other.clone()),
        };
        self.build(
            &Json::String(field.to_owned()),
            &V::Py(convert_to_value(&value)),
            &op,
            None,
        )
        .await
    }

    /// The list branch of `apply_filters`.
    async fn apply_list(
        &mut self,
        filters: &Json,
        list: &[Json],
        out: &mut Joined,
    ) -> QueryResult<()> {
        if list.is_empty() {
            return Ok(());
        }
        // 1. One simple filter `[field, op, value]` or `[doctype, field, op, value]`.
        // STUB S-QUERY-06: the extra operators of the `filters_config` hook (`get_additional_filters_from_hooks`) are
        // not read; the ported hook manifests (frappe, karat_fixtures) do not define it.
        if (list.len() == 3 || list.len() == 4)
            && let Some(op) = list[1].as_str()
            && is_operator(op)
        {
            let c = self.list_filter(list).await?;
            return out.push(c);
        }
        // 2. List of names -> `name IN tuple(...)`.
        if list.iter().all(py::is_filter_value) {
            self.parts.take(list.len() + 1)?;
            let names = V::Tuple(list.iter().map(convert_to_value).collect());
            let c = self
                .build(
                    &Json::String("name".into()),
                    &names,
                    &Json::String("in".into()),
                    None,
                )
                .await?;
            return out.push(c);
        }
        // 3. Nested structure `[cond, op, cond, ...]` or `[[cond, op, cond]]`.
        let single_group = list.len() == 1
            && matches!(&list[0], Json::Array(inner)
                if inner.len() >= 3
                    && inner[1].as_str().is_some_and(|s| matches!(s.to_lowercase().as_str(), "and" | "or")));
        let nested = single_group
            || (list.len() >= 2
                && list[0].is_array()
                && list.iter().skip(1).step_by(2).any(Json::is_string))
            || list[0].is_string();
        if nested {
            // Single group `[[a, op, b]]`: `_condition_to_criterion(inner)` (not `_parse_nested_filters`), so
            // `[["qty", "and", 1]]` becomes "Invalid simple filter format".
            let res = match nested_group(&list[0]) {
                Some(inner) if single_group => self.parse_nested(inner).await,
                _ if single_group => self.simple_condition(&list[0]).await,
                _ => self.parse_nested(list).await,
            };
            return match res {
                Ok(c) => out.push(c),
                Err(e) => Err(self.nested_error(filters, e)),
            };
        }
        for item in list {
            match item {
                Json::Array(inner) => out.push(self.list_filter(inner).await?)?,
                Json::Object(_) => self.apply(item, out).await?,
                other => {
                    return Err(QueryError::raise(
                        ExcType::ValueError,
                        format!(
                            "Invalid item type in filter list: {}. Expected list, tuple, dict, or Criterion.",
                            py::type_name(other)
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// `apply_list_filters(filter)`.
    async fn list_filter(&mut self, list: &[Json]) -> QueryResult<Criterion> {
        self.take_filter(list)?;
        let eq = Json::String("=".into());
        match list {
            [field, value] => {
                self.build(field, &V::Py(convert_to_value(value)), &eq, None)
                    .await
            }
            [field, op, value] => {
                self.build(field, &V::Py(convert_to_value(value)), op, None)
                    .await
            }
            [doctype, field, op, value] | [doctype, field, op, value, _] => {
                self.build(field, &V::Py(convert_to_value(value)), op, Some(doctype))
                    .await
            }
            _ => Err(QueryError::raise(
                ExcType::ValueError,
                format!(
                    "Unknown filter format: {}",
                    py::repr(&Json::Array(list.to_vec()))
                ),
            )),
        }
    }

    /// Budget of one filter `[..., value]`: its condition and its values.
    fn take_filter(&mut self, filter: &[Json]) -> QueryResult<()> {
        self.parts.take(1)?;
        match filter {
            [_, value] | [_, _, value] | [_, _, _, value] | [_, _, _, value, _] => {
                self.parts.take_values(value)
            }
            _ => Ok(()),
        }
    }

    /// `_parse_nested_filters(nested_list)` and `_condition_to_criterion(condition)`. Nesting levels are kept on a
    /// heap stack, not by recursion; `list` is not empty.
    async fn parse_nested(&mut self, list: &[Json]) -> QueryResult<Criterion> {
        let mut open = vec![Group::new(list)];
        let mut pace = Pace::default();
        while let Some(group) = open.last_mut() {
            let (c, depth) = match group.operand()? {
                Some(condition) => {
                    if let Some(inner) = nested_group(condition) {
                        open.push(Group::new(inner));
                        continue;
                    }
                    pace.step().await;
                    let c = self.simple_condition(condition).await?;
                    let depth = c.depth();
                    (c, depth)
                }
                None => match open.pop().and_then(|g| g.acc) {
                    Some(done) => done,
                    None => (Criterion::All(Vec::new()), 0),
                },
            };
            match open.last_mut() {
                Some(group) => group.join(c, depth)?,
                None => return Ok(c),
            }
        }
        Ok(Criterion::All(Vec::new()))
    }

    /// A condition of `_condition_to_criterion` that is not nested.
    async fn simple_condition(&mut self, condition: &Json) -> QueryResult<Criterion> {
        let Json::Array(c) = condition else {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                format!(
                    "Invalid condition type in nested filters: <class '{}'>",
                    py::type_name(condition)
                ),
            ));
        };
        self.take_filter(c)?;
        let op_at = |i: usize| c[i].as_str().filter(|s| is_operator(s)).is_some();
        let (doctype, field, op, value) = match c.len() {
            3 if op_at(1) => (None, &c[0], c[1].clone(), &c[2]),
            4 if op_at(2) => (Some(&c[0]), &c[1], c[2].clone(), &c[3]),
            2 => (None, &c[0], Json::String("=".into()), &c[1]),
            _ => {
                return Err(QueryError::throw(
                    ExcType::ValidationError,
                    format!("Invalid simple filter format: {}", py::repr(condition)),
                ));
            }
        };
        self.build(field, &V::Py(convert_to_value(value)), &op, doctype)
            .await
    }

    /// `frappe.throw(_("Error parsing nested filters: {0}. {1}").format(filters, str(e)), exc=e)`: the same exception
    /// (the class stays) with the wrapper message. The message of the original `frappe.throw` went into `message_log`
    /// first ([`QueryEnv::log_message`]), then the wrapper message.
    fn nested_error(&mut self, filters: &Json, e: QueryError) -> QueryError {
        if matches!(e, QueryError::Unsupported(_) | QueryError::Limit(_)) {
            return e;
        }
        let mut inner = FrappeError::from(e);
        if let Some(m) = inner.pending_message.take() {
            self.env.log_message(*m);
        }
        let text = format!(
            "Error parsing nested filters: {}. {}",
            py::repr(filters),
            inner.message
        );
        let mut wrapped = FrappeError::throw(inner.exc, text);
        wrapped.doctype = inner.doctype;
        wrapped.status_override = inner.status_override;
        QueryError::Frappe(wrapped)
    }

    /// The operator must be str (`operator.lower()` on another value raises `AttributeError`), then
    /// `_build_criterion_for_simple_filter`.
    fn build<'s>(
        &'s mut self,
        field: &'s Json,
        value: &'s V,
        operator: &'s Json,
        doctype: Option<&'s Json>,
    ) -> BoxFuture<'s, QueryResult<Criterion>> {
        Box::pin(async move {
            let Json::String(op) = operator else {
                return Err(QueryError::raise(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'lower'",
                        py::type_name(operator)
                    ),
                ));
            };
            self.simple_filter(field, value.clone(), op, doctype).await
        })
    }

    /// `_build_criterion_for_simple_filter(field, value, operator, doctype)`.
    async fn simple_filter(
        &mut self,
        field: &Json,
        mut value: V,
        operator: &str,
        doctype: Option<&Json>,
    ) -> QueryResult<Criterion> {
        let prepared = self.prepare_field(field, doctype).await?;
        let field_str = field.as_str().unwrap_or("");
        // `doctype or self.doctype`: the DocType for meta (IFNULL, date conversion, nested set).
        let target_doctype = doctype
            .filter(|d| py::truthy(d))
            .and_then(Json::as_str)
            .unwrap_or(self.cx.doctype)
            .to_owned();
        let mut op = operator.to_owned();
        let assign_like = matches!(field_str, "_assign" | "_liked_by");

        // `in`/`not in` with a text value: one value per comma-separated piece (`take_filter` already counted lists).
        if let V::Py(Json::String(s)) = &value
            && matches!(op.to_lowercase().as_str(), "in" | "not in")
        {
            self.parts.take(s.matches(',').count() + 1)?;
        }

        // `_assign`/`_liked_by` with `in`/`not in`: OR/AND of the `=`/`!=` conditions per member.
        if assign_like && matches!(op.to_lowercase().as_str(), "in" | "not in") && value.truthy() {
            let values = iterate_values(&value)?;
            let members: Vec<&Json> = values.iter().filter(|v| py::truthy(v)).collect();
            if members.len() > QUERY_CRITERIA_DEPTH {
                return Err(too_deep());
            }
            if !members.is_empty() {
                let is_in = op.to_lowercase() == "in";
                let member_op = Json::String(if is_in { "=" } else { "!=" }.into());
                let mut parts = Vec::new();
                for m in members {
                    parts.push(
                        self.build(field, &V::Py(m.clone()), &member_op, doctype)
                            .await?,
                    );
                }
                let empties: Vec<Json> =
                    values.iter().filter(|v| !py::truthy(v)).cloned().collect();
                if !empties.is_empty() {
                    let op_json = Json::String(op.clone());
                    parts.push(
                        self.build(field, &V::Py(Json::Array(empties)), &op_json, doctype)
                            .await?,
                    );
                }
                return Ok(if is_in {
                    Criterion::Any(parts)
                } else {
                    Criterion::All(parts)
                });
            }
        }

        // `_assign`/`_liked_by` store a JSON list: `=`/`!=` become `like`/`not like` with an escaped pattern.
        let mut escape_like = false;
        if assign_like && (op == "=" || op == "!=") {
            op = if op == "=" { "like" } else { "not like" }.to_owned();
            if let V::Py(Json::String(s)) = &value
                && !s.is_empty()
            {
                let member = karat_core::json::py_json_dumps(&Json::String(s.clone()))
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_");
                value = V::Py(Json::String(format!("%{member}%")));
                escape_like = true;
            }
        }

        let lower = op.to_lowercase();
        if matches!(lower.as_str(), "timespan" | "previous" | "next") {
            let today = self.env.today()?;
            let week = self.env.first_day_of_week();
            value = match dates::get_date_range(&lower, &value.operand(), today, week)? {
                Some((a, b)) => V::Tuple(vec![
                    Json::String(dates::format_date(a)),
                    Json::String(dates::format_date(b)),
                ]),
                None => V::Py(Json::Null),
            };
            op = "between".into();
        }

        if op.to_lowercase() == "between" {
            if let Some(pair) = value.seq().filter(|p| p.len() == 2).map(<[Json]>::to_vec) {
                // `_apply_datetime_field_filter_conversion`: the field name after the last dot (backticks stay).
                let field_name = field_str.rsplit('.').next().unwrap_or(field_str);
                let datetime_df = if is_query_core_doctype(&target_doctype) {
                    false
                } else {
                    let meta = self.meta_req(&target_doctype).await?;
                    meta.get_field(field_name)
                        .is_some_and(|df| df.fieldtype() == "Datetime")
                };
                if matches!(field_name, "creation" | "modified") || datetime_df {
                    let today = self.env.today()?;
                    value = V::Tuple(vec![
                        dates::convert_type_for_between_filters(&pair[0], false, today)?,
                        dates::convert_type_for_between_filters(&pair[1], true, today)?,
                    ]);
                }
            } else if let V::Py(Json::String(_)) = &value {
                // `get_between_date_filter(value, df)`: the text itself is ignored, today.
                let meta = self.meta_req(&target_doctype).await?;
                let datetime_field = meta
                    .get_field(field_str)
                    .is_none_or(|df| df.fieldtype() == "Datetime");
                let (a, b) = dates::between_today(datetime_field, self.env.today()?);
                value = V::Tuple(vec![Json::String(a), Json::String(b)]);
            }
        }

        if !value.truthy() && value.seq().is_some() {
            value = V::Tuple(vec![Json::String(String::new())]);
        }
        let casefold = op.to_lowercase();
        if self.cx.mode == QueryMode::Compat
            && value.is_none()
            && matches!(casefold.as_str(), "in" | "not in")
        {
            value = V::Tuple(vec![Json::String(String::new())]);
        }

        if nested::NESTED_SET_OPERATORS.contains(&casefold.as_str()) {
            let lookup = self.meta_req(&target_doctype).await?;
            let ref_doctype = match lookup.get_field(field_str) {
                // `_df.options`: NULL (a field that is not a Link) makes `frappe.qb.DocType(None)` fail with
                // `TypeError`.
                Some(df) => match df.options() {
                    Some(o) => o.to_owned(),
                    None => return Err(doctype_type_error(&Json::Null)),
                },
                None => target_doctype.clone(),
            };
            validate_doctype(&ref_doctype)?;
            let nodes =
                nested::hierarchy_result(self.env, &ref_doctype, &value.operand(), &casefold)
                    .await?;
            self.parts.take(nodes.len())?;
            let nodes = if nodes.is_empty() {
                V::Tuple(vec![Json::String(String::new())])
            } else {
                V::Tuple(nodes)
            };
            return if nested::is_negated(&casefold) {
                func_not_in(prepared.term, &nodes)
            } else {
                func_in(prepared.term, &nodes)
            };
        }

        if casefold == "is" {
            let column = match &prepared.term {
                Term::Col(c) => c.name.clone(),
                _ => field_str.to_owned(),
            };
            let empty = self.is_set_empty_value(&prepared.doctype, &column).await?;
            return func_is(prepared.term, &value, &empty);
        }

        if !OPERATOR_MAP.contains(&casefold.as_str()) {
            return Err(QueryError::raise(
                ExcType::KeyError,
                py::repr_str(&casefold),
            ));
        }

        let filter_field_name = field_str.rsplit('.').next().unwrap_or(field_str);
        let mut left = prepared.term;

        if value.is_none() {
            return Ok(if casefold == "!=" {
                let fb = self
                    .ifnull_fallback(&target_doctype, filter_field_name)
                    .await?;
                Criterion::cmp(left, CmpOp::Ne, scalar(&fb))
            } else {
                left.is_null()
            });
        }

        if self
            .should_apply_ifnull(&target_doctype, filter_field_name, &op, &value)
            .await?
        {
            let fb = self
                .ifnull_fallback(&target_doctype, filter_field_name)
                .await?;
            if fallback_eq(&fb, &value) {
                if op == "=" {
                    let eq = binary(left.clone(), "=", &value.operand(), |l, r| l.eq(r));
                    return Ok(Criterion::Any(vec![left.is_null(), eq]));
                } else if op == "!=" {
                    return Ok(binary(left, "<>", &value.operand(), |l, r| l.ne(r)));
                }
            }
            if casefold == "not in"
                && let Some(items) = value.seq()
                && items.iter().any(Json::is_null)
            {
                let replaced = items
                    .iter()
                    .map(|v| if v.is_null() { fb.clone() } else { v.clone() })
                    .collect();
                value = V::Tuple(replaced);
            }
            left = left.if_null(scalar(&fb));
        }

        let v = value.operand();
        let cmp = |l: Term, sql: &'static str, op: CmpOp| {
            binary(l, sql, &v, |l, r| Criterion::cmp(l, op, r))
        };
        let arith = |l: Term, sql: &'static str, op: ArithOp| {
            binary(l, sql, &v, |l, r| {
                Criterion::Expr(Term::Arith {
                    op,
                    l: Box::new(l),
                    r: Box::new(r),
                })
            })
        };
        let crit = match casefold.as_str() {
            "=" => cmp(left, "=", CmpOp::Eq),
            "!=" => cmp(left, "<>", CmpOp::Ne),
            "<" => cmp(left, "<", CmpOp::Lt),
            ">" => cmp(left, ">", CmpOp::Gt),
            "<=" | "=<" => cmp(left, "<=", CmpOp::Le),
            ">=" | "=>" => cmp(left, ">=", CmpOp::Ge),
            "+" => arith(left, "+", ArithOp::Add),
            "-" => arith(left, "-", ArithOp::Sub),
            "*" => arith(left, "*", ArithOp::Mul),
            "/" => arith(left, "/", ArithOp::Div),
            "in" => func_in(left, &value)?,
            "not in" => func_not_in(left, &value)?,
            "like" | "not like" => {
                let negated = casefold == "not like";
                let sql = if negated { "NOT LIKE" } else { "LIKE" };
                binary(left, sql, &v, |l, pattern| Criterion::Like {
                    l,
                    pattern,
                    negated,
                    escape: (escape_like && v.is_string()).then_some('!'),
                })
            }
            "regex" | "ilike" => {
                let sql = if casefold == "regex" {
                    "REGEX"
                } else {
                    "ILIKE"
                };
                binary(left, sql, &v, |l, r| Criterion::Matching { l, op: sql, r })
            }
            "between" => func_between(left, &value)?,
            // `is` and `timespan` are already handled above.
            other => {
                return Err(QueryError::raise(ExcType::KeyError, py::repr_str(other)));
            }
        };
        Ok(crit)
    }
}

#[cfg(test)]
mod tests;
