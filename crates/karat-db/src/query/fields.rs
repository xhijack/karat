//! `SELECT` fields (`database/query.py`: `Engine.apply_fields`, `parse_fields`, `_parse_single_field_item`,
//! `parse_string_field`, `apply_field_permissions`, `_check_field_permission`, `_validate_select_field`,
//! `DynamicTableField.parse`), FR-DB-1, FR-DB-2.
//!
//! - Shapes: falsy, str with commas (`COMMA_PATTERN`), list (`None` items are skipped, str with commas is split), `*`,
//!   digits, `f as a` (the alias is stripped of ``
//!   ` " ' ``), `` `tabX`.`f` ``/`tabX.f`, `link.f`/`table.f`/`tabChild.f` (join, [`super::dynamic`]),
//!   function/operator dicts ([`super::functions`]), and child query dicts ([`super::child_query`]).
//! - `apply_field_permissions` (only if permissions are applied): fields that are not permitted are dropped silently,
//!   `*` is expanded from `DocPlan.permitted` (meta order; upstream `set`, DEV-14), child/link fields by the plan of
//!   their table, child queries are filtered to the permitted child fields. Everything dropped -> `SELECT name`.
//! - pypika `_select_field`: after `table.*` is selected, other fields of that table are not added and those already
//!   there are dropped.
//!
//! Upstream's regex patterns are ported to the crate `regex`; backreference (`(`?)(\w+)\2`) is written as an
//! equivalent alternation because both ends of the pattern are anchored.

use super::ast::{Selected, TableRef, Term};
use super::bounds::Parts;
use super::child_query::{ChildQuery, ChildSlot};
use super::dynamic::{self, DynamicField, LinkPerm};
use super::engine::{Engine, perm_of, require_meta};
use super::env::QueryEnv;
use super::functions::{self, FieldExpr, FnParser};
use super::perm;
use super::plan::{DocPlan, DocPlanRequest, PlanType};
use super::py;
use super::{OPTIONAL_FIELDS, QueryError, QueryResult};
use karat_core::busy::Pace;
use karat_core::meta::{is_table_fieldtype, permlevel_of};
use karat_core::{DocMeta, ExcType};
use regex::Regex;
use serde_json::Value as Json;
use std::sync::{Arc, LazyLock};

/// `ALLOWED_FIELD_PATTERN`.
static ALLOWED_FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(`[\w\s-]+`|\w+)\.)?(`\w+`|\w+)(?:\s+as\s+(?:`[\w\s-]+`|'[\w\s:-]+'|\w+))?$",
    )
    .ok()
});

/// `FIELD_PARSE_REGEX` = `^(?:(`?)(tab[\w\s-]+)\1\.)?(`?)(\w+)\3$`.
static FIELD_PARSE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:`(tab[\w\s-]+)`|(tab[\w\s-]+))\.)?(?:`(\w+)`|(\w+))$").ok()
});

/// `BACKTICK_FIELD_PARSE_REGEX` = ``^`tab([\w\s-]+)`\.(`?)(\w+)\2$``.
static BACKTICK_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^`tab([\w\s-]+)`\.(?:`(\w+)`|(\w+))$").ok());

/// `FUNCTION_CALL_PATTERN` (ASCII).
static FUNCTION_CALL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)^\s*[a-zA-Z_][a-zA-Z0-9_]*\s*\(").ok());

/// `SIMPLE_FIELD_PATTERN`.
static SIMPLE_FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\w+$").ok());

/// `re.split(r"\s+as\s+", field, flags=re.IGNORECASE)`.
static AS_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)\s+as\s+").ok());

fn re(r: &'static LazyLock<Option<Regex>>) -> QueryResult<&'static Regex> {
    r.as_ref()
        .ok_or_else(|| QueryError::unsupported("a query engine regex pattern failed to compile"))
}

/// `SIMPLE_FIELD_PATTERN.match(s)`.
pub(crate) fn is_simple_field(s: &str) -> QueryResult<bool> {
    Ok(re(&SIMPLE_FIELD)?.is_match(s))
}

/// One `fields` item from `parse_fields`.
#[derive(Debug, Clone)]
pub(crate) enum FieldItem {
    /// `self.table.star`.
    Star,
    /// `Field` from `parse_string_field`: the main table (`table` None) or `DocType(X)` from `tabX.f`.
    Column {
        table: Option<String>,
        name: String,
        alias: Option<String>,
    },
    /// `ChildTableField`/`LinkTableField`.
    Dynamic(DynamicField),
    /// SQL function/operator dict.
    Expr(FieldExpr),
    /// Child query dict `{table_field: [fields]}` (`ChildQuery`); a field that is not a Table = a half-built object.
    Child(ChildSlot),
}

/// `COMMA_PATTERN.split(s)` (`,\s*(?![^()]*\))`): commas outside parentheses, with the spaces after them. Linear: the
/// position of the next parenthesis (`paren`) only moves forward.
pub(crate) fn split_commas(s: &str) -> impl Iterator<Item = &str> {
    let mut start = Some(0);
    let mut paren = 0;
    std::iter::from_fn(move || {
        let begin = start?;
        let mut from = begin;
        while let Some(i) = s[from..].find(',') {
            let comma = from + i;
            let next = s.len() - s[comma + 1..].trim_start().len();
            if paren < next {
                paren = s[next..].find(['(', ')']).map_or(s.len(), |p| next + p);
            }
            // Lookahead `[^()]*\)`: the first parenthesis character ahead is `)`.
            if s.as_bytes().get(paren) == Some(&b')') {
                from = comma + 1;
                continue;
            }
            start = Some(next);
            return Some(&s[begin..comma]);
        }
        start = None;
        Some(&s[begin..])
    })
}

/// `f.strip() for f in COMMA_PATTERN.split(s) if f.strip()`.
fn split_stripped(s: &str) -> impl Iterator<Item = &str> {
    split_commas(s)
        .map(karat_core::pystr::py_strip)
        .filter(|f| !f.is_empty())
}

/// `<class 'int'>` for the `Invalid field type` message.
fn py_class(v: &Json) -> String {
    format!("<class '{}'>", py::type_name(v))
}

/// `_validate_select_field(field)`.
pub(crate) fn validate_select_field(field: &str) -> QueryResult<&str> {
    if field == "*" || py::is_digit(field) {
        return Ok(field);
    }
    if re(&FUNCTION_CALL)?.is_match(field) {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!(
                "SQL functions are not allowed as strings in SELECT: {field}. Use dict syntax like {{'COUNT': '*'}} instead."
            ),
        ));
    }
    if re(&ALLOWED_FIELD)?.is_match(field) {
        return Ok(field);
    }
    Err(QueryError::throw(
        ExcType::PermissionError,
        format!(
            "Invalid field format for SELECT: {field}. Field names must be simple, backticked, table-qualified, aliased, or '*'."
        ),
    ))
}

/// `Engine.parse_string_field(field)`.
pub(crate) fn parse_string_field(field: &str, doctype: &str) -> QueryResult<FieldItem> {
    if field == "*" {
        return Ok(FieldItem::Star);
    }
    let mut alias = None;
    let mut field_part = field.to_owned();
    if field.to_lowercase().contains(" as ") {
        let parts: Vec<&str> = re(&AS_SPLIT)?.split(field).collect();
        if parts.len() > 1 {
            field_part = karat_core::pystr::py_strip(parts[0]).to_owned();
            alias = Some(
                karat_core::pystr::py_strip(parts[1])
                    .trim_matches(|c| c == '`' || c == '"' || c == '\'')
                    .to_owned(),
            );
        }
    }
    let Some(caps) = re(&FIELD_PARSE)?.captures(&field_part) else {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!("Could not parse field: {field}"),
        ));
    };
    let table = caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str());
    let name = caps
        .get(3)
        .or_else(|| caps.get(4))
        .map_or("", |m| m.as_str())
        .to_owned();
    // `DocType(doctype_name)[field]`: a table named after the main doctype = the main table (pypika `Table.__eq__`).
    let table = table
        .map(|t| t.strip_prefix("tab").unwrap_or(t))
        .filter(|t| *t != doctype)
        .map(str::to_owned);
    Ok(FieldItem::Column {
        table,
        name,
        alias: alias.filter(|a| !a.is_empty()),
    })
}

/// `_parse_backtick_field_notation(field)`: `` `tabDocType`.`field` `` -> (doctype, field).
pub(crate) fn parse_backtick_field(field: &str) -> QueryResult<Option<(String, String)>> {
    Ok(re(&BACKTICK_FIELD)?.captures(field.trim()).map(|caps| {
        (
            caps.get(1).map_or("", |m| m.as_str()).to_owned(),
            caps.get(2)
                .or_else(|| caps.get(3))
                .map_or("", |m| m.as_str())
                .to_owned(),
        )
    }))
}

/// Field parse context of one `Engine.get_query`: the main DocType, the environment, and the permission plan.
pub(crate) struct FieldCx<'a> {
    pub doctype: &'a str,
    pub table: &'a TableRef,
    pub meta: &'a Arc<DocMeta>,
    /// `doc_plan(doctype)` without a parent if permissions are applied (None = `ignore_permissions`).
    pub filter_plan: Option<Arc<DocPlan>>,
    pub env: &'a mut dyn QueryEnv,
    /// `Engine.function_aliases` (alias `as` fungsi/operator).
    pub function_aliases: Vec<String>,
    /// Remaining budget for `fields` items and their function arguments.
    pub parts: Parts,
}

impl FieldCx<'_> {
    /// `Engine._check_field_permission(doctype, fieldname, parent_doctype, for_filtering)`.
    pub(crate) async fn check_permission(
        &mut self,
        doctype: &str,
        parent: Option<&str>,
        fieldname: &str,
        for_filtering: bool,
    ) -> QueryResult<()> {
        let Some(main_plan) = self.filter_plan.clone() else {
            return Ok(());
        };
        check_field_permission(
            self.env,
            (self.doctype, self.meta, &main_plan),
            doctype,
            parent,
            fieldname,
            for_filtering,
        )
        .await
    }
}

impl FieldCx<'_> {
    /// `_check_function_field_permission` / `check_select_field_permission(doctype, field)` for the argument of a
    /// function or arithmetic operator (`SQLFunctionParser._parse_and_validate_argument`), plus K-M5-6 (DEV-45
    /// extended): an argument that is masked for the session user is rejected like a field of an unreadable permlevel.
    /// The value of an expression cannot be masked safely: `mask_field_value` leaves falsy values alone, so
    /// `LOCATE('0812', masked_note)` (0 or `XXXXXXXX`), `NULLIF(masked_note, guess)`, or `SUB(masked_amount, x)` still
    /// recovers the value.
    pub(crate) async fn check_function_field(
        &mut self,
        doctype: &str,
        fieldname: &str,
    ) -> QueryResult<()> {
        self.check_permission(doctype, None, fieldname, false)
            .await?;
        let Some(main_plan) = self.filter_plan.clone() else {
            return Ok(());
        };
        if OPTIONAL_FIELDS.contains(&fieldname) {
            return Ok(());
        }
        let masked = if doctype == self.doctype {
            main_plan.is_masked(fieldname)
        } else {
            perm_of(self.env)?
                .doc_plan(DocPlanRequest {
                    doctype,
                    parenttype: None,
                    ptype: None,
                })
                .await?
                .is_masked(fieldname)
        };
        if masked {
            return Err(perm::no_field_permission(doctype, fieldname));
        }
        Ok(())
    }
}

/// `Engine._check_field_permission` with permissions applied; `main` = (main doctype, meta, the plan of
/// `doc_plan(doctype)`), reused without asking again if `doctype` = the main one without a parent.
pub(crate) async fn check_field_permission(
    env: &mut dyn QueryEnv,
    main: (&str, &Arc<DocMeta>, &Arc<DocPlan>),
    doctype: &str,
    parent: Option<&str>,
    fieldname: &str,
    for_filtering: bool,
) -> QueryResult<()> {
    if OPTIONAL_FIELDS.contains(&fieldname) {
        return Ok(());
    }
    let (main_doctype, main_meta, main_plan) = main;
    if doctype == main_doctype && parent.is_none() {
        return perm::check_field(main_meta, doctype, main_plan, fieldname, for_filtering);
    }
    // `frappe.get_meta(doctype)` first (a missing DocType -> DoesNotExistError).
    let meta = require_meta(env, doctype).await?;
    let plan = perm_of(env)?
        .doc_plan(DocPlanRequest {
            doctype,
            parenttype: parent,
            ptype: None,
        })
        .await?;
    perm::check_field(&meta, doctype, &plan, fieldname, for_filtering)
}

/// Python's `str.isupper()`: there is a cased letter and all of them are upper case.
fn py_isupper(s: &str) -> bool {
    let mut cased = false;
    for c in s.chars() {
        if c.is_lowercase() {
            return false;
        }
        if c.is_uppercase() {
            cased = true;
        }
    }
    cased
}

/// `Engine.parse_fields(fields)`.
pub(crate) async fn parse_fields(
    cx: &mut FieldCx<'_>,
    fields: &Json,
) -> QueryResult<Vec<FieldItem>> {
    if !py::truthy(fields) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut pace = Pace::default();
    match fields {
        Json::String(s) => {
            for f in split_stripped(s) {
                pace.step().await;
                out.extend(text_field(f, cx)?);
            }
        }
        Json::Array(items) => {
            for item in items {
                pace.step().await;
                match item {
                    Json::Null => {}
                    Json::String(s) if s.contains(',') => {
                        for f in split_stripped(s) {
                            pace.step().await;
                            out.extend(text_field(f, cx)?);
                        }
                    }
                    Json::String(s) => out.extend(text_field(s, cx)?),
                    Json::Object(d) => {
                        cx.parts.take(1)?;
                        dict_field(d, cx, &mut out).await?;
                    }
                    other => {
                        return Err(QueryError::throw(
                            ExcType::ValidationError,
                            format!("Invalid field type: {}", py_class(other)),
                        ));
                    }
                }
            }
        }
        _ => {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                "Fields must be a string, list, tuple, pypika Field, or pypika Function",
            ));
        }
    }
    Ok(out)
}

/// One text item of `parse_fields`; `None` for empty text.
fn text_field(s: &str, cx: &mut FieldCx<'_>) -> QueryResult<Option<FieldItem>> {
    cx.parts.take(1)?;
    let sanitized = validate_select_field(karat_core::pystr::py_strip(s))?;
    if sanitized.is_empty() {
        return Ok(None);
    }
    parse_single_field_item(sanitized, cx).map(Some)
}

/// One dict item of `parse_fields`: SQL function, operator, or child query `{fieldname: [child_fields]}`.
async fn dict_field(
    d: &serde_json::Map<String, Json>,
    cx: &mut FieldCx<'_>,
    out: &mut Vec<FieldItem>,
) -> QueryResult<()> {
    if functions::is_function_dict(d) || functions::is_operator_dict(d) {
        let (e, alias) = FnParser { cx }.parse(d).await?;
        out.push(FieldItem::Expr(functions::field_expr(e, alias)));
        return Ok(());
    }
    for (child_field, child_fields) in d {
        if py_isupper(child_field) {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                format!("Unsupported function or operator: {child_field}"),
            ));
        }
        let Json::Array(list) = child_fields else {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                format!("Child query fields for '{child_field}' must be a list or tuple."),
            ));
        };
        // `parent` and `parentfield` are requested too; one `SELECT` per child query.
        cx.parts.take(list.len() + 1)?;
        out.push(FieldItem::Child(child_query(cx, child_field, list)?));
    }
    Ok(())
}

/// `ChildQuery(fieldname, fields, parent_doctype)`: a missing field -> `AttributeError` (`field.fieldtype`),
/// a field that is not a Table -> an object without attributes.
fn child_query(cx: &FieldCx<'_>, fieldname: &str, fields: &[Json]) -> QueryResult<ChildSlot> {
    let Some(df) = cx.meta.get_field(fieldname) else {
        return Err(QueryError::raise(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'fieldtype'",
        ));
    };
    if !is_table_fieldtype(df.fieldtype()) {
        return Ok(ChildSlot::Half);
    }
    Ok(ChildSlot::Full(ChildQuery {
        fieldname: fieldname.to_owned(),
        fields: fields.to_vec(),
        parent_doctype: cx.doctype.to_owned(),
        doctype: df.options().unwrap_or_default().to_owned(),
        masked: None,
    }))
}

/// `_parse_single_field_item(field)` for a string that is already validated.
fn parse_single_field_item(field: &str, cx: &FieldCx<'_>) -> QueryResult<FieldItem> {
    match dynamic::parse(field, cx.doctype, cx.meta, true)? {
        Some(d) => Ok(FieldItem::Dynamic(d)),
        None => parse_string_field(field, cx.doctype),
    }
}

/// `apply_field_permissions()`.
async fn apply_field_permissions(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    fields: Vec<FieldItem>,
) -> QueryResult<Vec<FieldItem>> {
    let Some(applied) = e.applied.as_ref() else {
        return Ok(fields);
    };
    let ptype = applied.plan.ptype;
    let select = applied.select.clone();
    let main = applied.filter.clone();
    let doctype = e.q.doctype;
    let mut allowed = Vec::new();
    let mut expanded = Parts::default();
    for field in fields {
        match field {
            FieldItem::Dynamic(DynamicField::Child {
                doctype: ref child,
                fieldname: ref f,
                parent_fieldname: ref pf,
                ..
            }) => {
                if ptype == PlanType::Select {
                    continue;
                }
                if let Some(pf) = pf
                    && !main.has_permlevel(e.meta.get_field(pf).and_then(permlevel_of_opt))
                {
                    continue;
                }
                let plan = perm_of(env)?
                    .doc_plan(DocPlanRequest {
                        doctype: child,
                        parenttype: Some(doctype),
                        ptype: None,
                    })
                    .await?;
                if plan.is_permitted(f) {
                    allowed.push(field);
                }
            }
            FieldItem::Dynamic(DynamicField::Link {
                doctype: ref target,
                fieldname: ref f,
                link_fieldname: ref lf,
                ..
            }) => {
                if !select.is_permitted(lf) {
                    continue;
                }
                let plan = perm_of(env)?
                    .doc_plan(DocPlanRequest {
                        doctype: target,
                        parenttype: None,
                        ptype: None,
                    })
                    .await?;
                if plan.readable && plan.is_permitted(f) {
                    allowed.push(field);
                }
            }
            FieldItem::Child(ChildSlot::Full(mut cq)) => {
                if ptype == PlanType::Select {
                    continue;
                }
                let level = e.meta.get_field(&cq.fieldname).and_then(permlevel_of_opt);
                if !main.has_permlevel(level) {
                    continue;
                }
                let plan = perm_of(env)?
                    .doc_plan(DocPlanRequest {
                        doctype: &cq.doctype,
                        parenttype: Some(doctype),
                        ptype: None,
                    })
                    .await?;
                let mut kept = Vec::new();
                for f in &cq.fields {
                    match f {
                        Json::String(s) => {
                            if plan.is_permitted(s) {
                                kept.push(f.clone());
                            }
                        }
                        Json::Array(_) | Json::Object(_) => {
                            // `f in child_permitted_fields` (set) in CPython 3.14.
                            let t = py::type_name(f);
                            return Err(QueryError::raise(
                                ExcType::TypeError,
                                format!(
                                    "cannot use '{t}' as a set element (unhashable type: '{t}')"
                                ),
                            ));
                        }
                        _ => {}
                    }
                }
                cq.fields = kept;
                if !cq.fields.is_empty() {
                    // `mask_child_query_fields`: `get_masked_fields(parenttype)` of the session user (CORE_DOCTYPES
                    // have no mask).
                    cq.masked = Some(plan.masked.clone());
                    allowed.push(FieldItem::Child(ChildSlot::Full(cq)));
                }
            }
            FieldItem::Child(ChildSlot::Half) => {
                if ptype == PlanType::Select {
                    continue;
                }
                return Err(QueryError::raise(
                    ExcType::AttributeError,
                    "'ChildQuery' object has no attribute 'fieldname'",
                ));
            }
            FieldItem::Star => {
                // `self.parse_fields(list(permitted_fields_set))`: each name once, in plan order (DEV-14).
                expanded.take(select.permitted.len())?;
                let mut seen: Vec<&str> = Vec::new();
                for f in &select.permitted {
                    if seen.contains(&f.as_str()) {
                        continue;
                    }
                    seen.push(f);
                    allowed.push(FieldItem::Column {
                        table: None,
                        name: f.clone(),
                        alias: None,
                    });
                }
            }
            FieldItem::Column { ref name, .. } => {
                if OPTIONAL_FIELDS.contains(&name.as_str()) || select.is_permitted(name) {
                    allowed.push(field);
                }
            }
            FieldItem::Expr(_) => allowed.push(field),
        }
    }
    Ok(allowed)
}

/// `df.permlevel` (NULL is kept).
fn permlevel_of_opt(df: &karat_core::MetaRow) -> Option<i64> {
    permlevel_of(df)
}

/// pypika `_select_field`: columns of a table that already has `table.*` are not added; `table.*` drops that table's
/// columns.
fn select_field(e: &mut Engine<'_>, table: &TableRef, term: Term, alias: Option<String>) {
    if e.star_tables.contains(table) {
        return;
    }
    if let Term::Star(Some(t)) = &term {
        e.sel.select.retain(|s| match &s.term {
            Term::Col(c) => c.table.as_ref() != Some(t),
            Term::Star(Some(st)) => st != t,
            _ => true,
        });
        e.star_tables.push(t.clone());
    }
    e.sel.select.push(Selected { term, alias });
}

/// `Engine.apply_fields(fields)`: its result is `_selects_own_name`.
pub(crate) async fn apply_fields(e: &mut Engine<'_>, env: &mut dyn QueryEnv) -> QueryResult<bool> {
    let parsed = {
        let mut cx = FieldCx {
            doctype: e.q.doctype,
            table: &e.table,
            meta: &e.meta,
            filter_plan: e.applied.as_ref().map(|a| a.filter.clone()),
            env,
            function_aliases: Vec::new(),
            parts: Parts::default(),
        };
        let parsed = parse_fields(&mut cx, e.q.fields).await?;
        e.function_aliases.extend(cx.function_aliases);
        parsed
    };
    for f in &parsed {
        let alias = match f {
            FieldItem::Column { alias, .. } => alias.as_deref(),
            FieldItem::Dynamic(d) => d.alias(),
            _ => None,
        };
        if let Some(a) = alias.filter(|a| !a.is_empty()) {
            e.field_aliases.push(a.to_owned());
        }
    }
    let mut fields = apply_field_permissions(e, env, parsed).await?;
    if fields.is_empty() {
        fields.push(FieldItem::Column {
            table: None,
            name: "name".into(),
            alias: None,
        });
    }
    e.aggregate = fields
        .iter()
        .any(|f| matches!(f, FieldItem::Expr(x) if x.aggregate == Some(true)));

    let mut has_select_field = false;
    let mut has_child_queries = false;
    let mut has_name_field = false;
    let mut selects_own_name = false;
    let main = e.table.clone();
    for field in fields {
        match field {
            FieldItem::Dynamic(d) => {
                let table = match &d {
                    DynamicField::Child {
                        doctype,
                        parent_doctype,
                        parent_fieldname,
                        ..
                    } => dynamic::join_child(
                        &mut e.sel,
                        doctype,
                        parent_doctype,
                        parent_fieldname.as_deref(),
                    ),
                    DynamicField::Link {
                        doctype,
                        link_fieldname,
                        ..
                    } => {
                        let perm = e.applied.as_ref().map(|a| LinkPerm {
                            reference_doctype: a.plan.reference_doctype.as_deref(),
                            ignore_user_permissions: a.plan.ignore_user_permissions,
                        });
                        dynamic::join_link(
                            &mut e.sel,
                            &mut e.link_aliases,
                            env,
                            perm,
                            doctype,
                            link_fieldname,
                        )
                        .await?
                    }
                };
                let alias = d.alias().filter(|a| !a.is_empty()).map(str::to_owned);
                let term = Term::col(&table, d.fieldname());
                select_field(e, &table, term, alias);
                has_select_field = true;
            }
            FieldItem::Child(slot) => {
                e.child_queries.push(slot);
                has_child_queries = true;
            }
            FieldItem::Star => {
                select_field(e, &main, Term::Star(Some(main.clone())), None);
                has_select_field = true;
                has_name_field = true;
                selects_own_name = true;
            }
            FieldItem::Column { table, name, alias } => {
                let table = table.map_or_else(|| main.clone(), |t| TableRef::doctype(&t));
                let is_source_name = name == "name";
                if is_source_name && alias.as_deref().is_none_or(|a| a == "name") {
                    has_name_field = true;
                }
                if is_source_name && table == main {
                    selects_own_name = true;
                }
                select_field(e, &table, Term::col(&table, &name), alias);
                has_select_field = true;
            }
            FieldItem::Expr(x) => {
                if e.deferred.is_none() {
                    e.deferred = x.deferred.clone();
                }
                // Without an alias: column name = the SQL text label, set at the end of `get_query` (engine.rs).
                e.sel.select.push(Selected {
                    term: x.term,
                    alias: x.alias,
                });
                has_select_field = true;
            }
        }
    }
    if !has_select_field {
        select_field(e, &main, Term::col(&main, "name"), None);
        has_name_field = true;
        selects_own_name = true;
    }
    if has_child_queries && !has_name_field {
        select_field(e, &main, Term::col(&main, "name"), None);
        e.name_field_injected = true;
    }
    Ok(selects_own_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::{MetaRow, Value};
    use serde_json::json;

    fn meta() -> DocMeta {
        let mut m = DocMeta::new("KT Simple");
        for (f, ft, opt) in [
            ("title", "Data", ""),
            ("user", "Link", "User"),
            ("items", "Table", "KT Child"),
        ] {
            let mut v = indexmap::IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(f));
            v.insert("fieldtype".to_owned(), Value::from(ft));
            v.insert("options".to_owned(), Value::from(opt));
            m.fields.push(MetaRow::new("DocField", v));
        }
        m
    }

    fn col(name: &str, alias: Option<&str>) -> (Option<String>, String, Option<String>) {
        (None, name.into(), alias.map(str::to_owned))
    }

    async fn parse(f: Json) -> QueryResult<Vec<FieldItem>> {
        let m = Arc::new(meta());
        let table = TableRef::doctype("KT Simple");
        let mut env = super::super::testenv::TestEnv::new(vec![meta()]).ignore();
        let mut cx = FieldCx {
            doctype: "KT Simple",
            table: &table,
            meta: &m,
            filter_plan: None,
            env: &mut env,
            function_aliases: Vec::new(),
            parts: Parts::default(),
        };
        parse_fields(&mut cx, &f).await
    }

    fn columns(items: &[FieldItem]) -> Vec<(Option<String>, String, Option<String>)> {
        items
            .iter()
            .filter_map(|i| match i {
                FieldItem::Column { table, name, alias } => {
                    Some((table.clone(), name.clone(), alias.clone()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn commas_outside_parentheses() {
        assert_eq!(split_commas("a, b,c").collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(
            split_commas("count(a, b), c").collect::<Vec<_>>(),
            ["count(a, b)", "c"]
        );
        assert_eq!(split_commas("a,").collect::<Vec<_>>(), ["a", ""]);
    }

    /// Every text of up to six characters from the separator alphabet is compared with a forward search from each
    /// comma.
    #[test]
    fn commas_match_forward_search() {
        fn naive(s: &str) -> Vec<String> {
            let chars: Vec<char> = s.chars().collect();
            let (mut parts, mut cur, mut i) = (Vec::new(), String::new(), 0);
            while i < chars.len() {
                if chars[i] == ',' {
                    let next = (i + 1..chars.len())
                        .find(|&j| !chars[j].is_whitespace())
                        .unwrap_or(chars.len());
                    if chars[next..].iter().find(|c| matches!(c, '(' | ')')) != Some(&')') {
                        parts.push(std::mem::take(&mut cur));
                        i = next;
                        continue;
                    }
                }
                cur.push(chars[i]);
                i += 1;
            }
            parts.push(cur);
            parts
        }
        let abc = ["a", ",", " ", "(", ")", "\u{a0}"];
        for len in 0..=6u32 {
            for mut n in 0..abc.len().pow(len) {
                let mut s = String::new();
                for _ in 0..len {
                    s.push_str(abc[n % abc.len()]);
                    n /= abc.len();
                }
                assert_eq!(split_commas(&s).collect::<Vec<_>>(), naive(&s), "{s:?}");
            }
        }
    }

    #[tokio::test]
    async fn har_fields_and_aliases() {
        let f = json!([
            "`tabKT Simple`.`name`",
            "title",
            "`title` as t",
            "`tabKT Simple`.`title` AS 't x'",
            "`tabKT Simple`.title as y",
            null,
            "*"
        ]);
        let items = parse(f).await.unwrap();
        assert_eq!(
            columns(&items),
            [
                col("name", None),
                col("title", None),
                col("title", Some("t")),
                col("title", Some("t x")),
                col("title", Some("y")),
            ]
        );
        assert!(matches!(items.last(), Some(FieldItem::Star)));
        assert_eq!(
            columns(&parse(json!("name, title")).await.unwrap()),
            [col("name", None), col("title", None)]
        );
        assert!(parse(json!(null)).await.unwrap().is_empty());
        // `` `tabKT-X`.f ``: not a child pattern (hyphen), so a Field of another table.
        assert_eq!(
            columns(&parse(json!(["`tabKT-X`.f"])).await.unwrap()),
            [(Some("KT-X".into()), "f".into(), None)]
        );
    }

    #[tokio::test]
    async fn fields_rejected_like_upstream() {
        let err = |r: QueryResult<Vec<FieldItem>>| match r {
            Err(QueryError::Throw { exc, message, .. }) => (exc, message),
            Err(QueryError::Raise { exc, message }) => (exc, message),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            err(parse(json!(["count(name)"])).await),
            (
                ExcType::ValidationError,
                "SQL functions are not allowed as strings in SELECT: count(name). Use dict syntax like {'COUNT': '*'} instead.".into()
            )
        );
        assert_eq!(
            err(parse(json!(["a b c"])).await).0,
            ExcType::PermissionError
        );
        assert_eq!(
            err(parse(json!(["name", ""])).await).0,
            ExcType::PermissionError
        );
        assert_eq!(
            err(parse(json!(["tabKT Simple.title"])).await).0,
            ExcType::PermissionError
        );
        assert_eq!(
            err(parse(json!(["title.x"])).await).1,
            "Could not parse field: title.x"
        );
        assert_eq!(
            err(parse(json!([5])).await).1,
            "Invalid field type: <class 'int'>"
        );
        assert_eq!(
            err(parse(json!([[1]])).await).1,
            "Invalid field type: <class 'list'>"
        );
        assert_eq!(
            err(parse(json!(5)).await).1,
            "Fields must be a string, list, tuple, pypika Field, or pypika Function"
        );
        assert_eq!(
            err(parse(json!([{"FOO": ["x"]}])).await).1,
            "Unsupported function or operator: FOO"
        );
        assert_eq!(
            err(parse(json!([{"count": "*"}])).await).1,
            "Child query fields for 'count' must be a list or tuple."
        );
        assert_eq!(
            err(parse(json!([{"nope": ["x"]}])).await),
            (
                ExcType::AttributeError,
                "'NoneType' object has no attribute 'fieldtype'".into()
            )
        );
    }

    #[tokio::test]
    async fn dynamic_and_child_query() {
        let items = parse(json!(["user.full_name as fn", "`tabKT Child`.`qty`", {"items": ["qty"]}, {"title": ["x"]}]))
            .await
            .unwrap();
        assert!(
            matches!(&items[0], FieldItem::Dynamic(DynamicField::Link { alias: Some(a), .. }) if a == "fn")
        );
        assert!(matches!(
            &items[1],
            FieldItem::Dynamic(DynamicField::Child {
                parent_fieldname: None,
                ..
            })
        ));
        assert!(
            matches!(&items[2], FieldItem::Child(ChildSlot::Full(cq)) if cq.doctype == "KT Child")
        );
        assert!(matches!(&items[3], FieldItem::Child(ChildSlot::Half)));
    }

    #[test]
    fn isupper_python() {
        assert!(py_isupper("COUNT"));
        assert!(py_isupper("ADD_1"));
        assert!(!py_isupper("_1"));
        assert!(!py_isupper("Items"));
    }
}
