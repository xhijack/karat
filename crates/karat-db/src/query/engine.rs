//! `database/query.py:Engine.get_query` for a single-table SELECT.

use super::ast::{Criterion, Join, JoinKind, Render, Select, Selected, TableRef, Term};
use super::child_query::ChildSlot;
use super::dynamic::LinkAliases;
use super::env::QueryEnv;
use super::filters::{self, FilterCtx};
use super::mysqldb::{self, TableColumns};
use super::perm;
use super::plan::{
    CondPlan, CondRequest, DocPlan, DocPlanRequest, PermPlan, PermTable, PlanRequest,
};
use super::py;
use super::{QueryError, QueryMode, QueryResult, bold};
use super::{fields, labels, order};
use crate::{DbError, qb};
use karat_core::{DocMeta, ExcType, Value};
use sea_query::{Alias, Asterisk, Expr, Func, Query, SelectStatement};
use serde_json::Value as Json;
use std::sync::Arc;

/// `DefaultOrderBy` (`database/utils.py`): sentinel "use the order of the meta".
pub const DEFAULT_ORDER_BY: &str = "KEEP_DEFAULT_ORDERING";

/// `ignore_permissions` Engine (M2-D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// `ignore_permissions=True` (`frappe.get_all`, query internal).
    Ignore,
    /// Permissions are applied for `QueryPermission::user` (also Administrator); `env.perm()` must be set.
    Perm,
}

/// Arguments of `Engine.get_query(...)` for SELECT.
#[derive(Debug, Clone)]
pub struct GetQuery<'a> {
    /// DocType name as requested (table name `tab<doctype>`).
    pub doctype: &'a str,
    /// `fields` (str, list, or falsy = `name`).
    pub fields: &'a Json,
    /// `filters` (`None`/`null` = no filter).
    pub filters: Option<&'a Json>,
    pub or_filters: Option<&'a Json>,
    /// `order_by`: `None` = the argument is absent (`DefaultOrderBy`); a falsy value = no `ORDER BY`.
    pub order_by: Option<&'a Json>,
    pub group_by: Option<&'a Json>,
    /// Already `cint`; 0 = no LIMIT.
    pub limit: i64,
    pub offset: i64,
    /// Python truth value of the `distinct` argument (no `sbool`).
    pub distinct: bool,
    pub access: Access,
    pub mode: QueryMode,
    /// The `parent_doctype` argument (None = absent). Upstream only uses it if it is truthy and the DocType is a child
    /// table.
    pub parent_doctype: Option<&'a Json>,
    /// `reference_doctype` (User Permission `applicable_for` for the `name` field).
    pub reference_doctype: Option<&'a str>,
    /// The `ignore_user_permissions` argument.
    pub ignore_user_permissions: bool,
}

impl<'a> GetQuery<'a> {
    /// Default Engine arguments for `doctype` (`fields` = `name`, no filter, permissions applied, compat).
    pub fn new(doctype: &'a str, fields: &'a Json) -> Self {
        Self {
            doctype,
            fields,
            filters: None,
            or_filters: None,
            order_by: None,
            group_by: None,
            limit: 0,
            offset: 0,
            distinct: false,
            access: Access::Perm,
            mode: QueryMode::Compat,
            parent_doctype: None,
            reference_doctype: None,
            ignore_user_permissions: false,
        }
    }
}

/// SELECT query that is already built (`frappe.qb` immutable query).
#[derive(Debug, Clone)]
pub struct SelectQuery {
    ast: Select,
    /// Columns of the tables in FROM/JOIN (FR-DB-4 allowlist).
    columns: TableColumns,
    /// `query._selects_own_name`: the `name` column of the main table (or `*`) is in the SELECT.
    pub selects_own_name: bool,
    /// `query._name_field_injected`: `name` was injected for a child query and is dropped from the result.
    pub name_field_injected: bool,
    /// `query._doctype` (only if permissions are applied): DocType for `mask_fields`.
    pub mask_doctype: Option<String>,
    /// `meta.get_masked_fields(parenttype)` for the session user (from `DocPlan.masked`).
    pub masked: Vec<super::plan::MaskedField>,
    /// LIMIT/OFFSET outside `BIGINT UNSIGNED` as literal text (pypika writes it as it is; MariaDB
    /// rejects it with 1064, QRY-3).
    literal_limit: Option<(String, Option<String>)>,
    /// `query._child_queries` (`{table_field: [fields]}`), run after the main query (`exec::run`).
    pub child_queries: Vec<ChildSlot>,
    /// Python error while pypika renders the SQL (`query.get_sql()` in `execute_query`), e.g. `EXTRACT` with an
    /// argument that is not a field: raised before the SQL is sent.
    deferred: Option<(ExcType, String)>,
}

impl SelectQuery {
    /// LIMIT and OFFSET are written as decimal literals (`LIMIT <l> [OFFSET <o>]`) instead of binds, for Python
    /// numbers above 2^64-1 that upstream passes on to MariaDB (pypika `LIMIT n OFFSET m`).
    pub fn set_literal_limit(&mut self, limit: String, offset: Option<String>) {
        self.ast.limit = None;
        self.ast.offset = None;
        self.literal_limit = Some((limit, offset));
    }

    /// SQL text and bind parameters to execute (including a literal LIMIT).
    pub fn sql(&self) -> Result<(String, Vec<Value>), DbError> {
        let (mut sql, params) = self.build()?;
        if let Some((l, o)) = &self.literal_limit {
            // D-6: only digits from Python's `cint`, not client text.
            sql.push_str(&format!(" LIMIT {l}"));
            if let Some(o) = o {
                sql.push_str(&format!(" OFFSET {o}"));
            }
        }
        Ok((sql, params))
    }

    /// `query.select(DocType(dt)._comments)`: an extra column at the end of the SELECT.
    pub fn select_column(&mut self, column: &str) {
        let term = Term::col(&self.ast.from, column);
        self.ast.select.push(Selected { term, alias: None });
    }

    /// `query.where(criterion)` on a finished query (`desk/treeview.py:_get_children`, `desk/calendar.py:get_events`).
    /// Its columns still go through [`Self::check_columns`]; the caller checks the field permission
    /// ([`check_filter_field`]).
    pub fn and_where(&mut self, criterion: Criterion) {
        self.ast.wheres.push(criterion);
    }

    /// AST query.
    pub fn ast(&self) -> &Select {
        &self.ast
    }

    /// Statement `sea-query`.
    pub fn statement(&self) -> SelectStatement {
        self.ast.statement()
    }

    /// Column allowlist before the SQL is sent: an imitation of MariaDB error 1054 (FR-DB-4, M2-D8). A pypika render
    /// error (the SQL does not exist yet) goes first.
    pub fn check_columns(&self) -> QueryResult<()> {
        if let Some((exc, message)) = &self.deferred {
            return Err(QueryError::raise(*exc, message.clone()));
        }
        mysqldb::check_columns(&self.ast, &self.columns)
    }

    /// SQL text and bind parameters.
    pub fn build(&self) -> Result<(String, Vec<Value>), DbError> {
        qb::build(&self.statement())
    }

    /// `frappe.qb.from_(partial_query).select(Count("*"))` (`reportview.get_count`):
    /// `SELECT COUNT(*) FROM (<query>) AS sq0`.
    pub fn count_statement(&self) -> SelectStatement {
        Query::select()
            .expr(Func::count(Expr::col(Asterisk)))
            .from_subquery(self.statement(), Alias::new("sq0"))
            .to_owned()
    }
}

/// Permissions applied to one call (`apply_permissions`).
pub(crate) struct Applied {
    pub(crate) plan: PermPlan,
    /// `_get_cached_permitted_fields(doctype, parent_doctype, get_permission_type(doctype))`
    /// (`apply_field_permissions`).
    pub(crate) select: Arc<DocPlan>,
    /// `doc_plan(doctype)` without a parent: `check_filter_field_permission(self.doctype, f)`.
    pub(crate) filter: Arc<DocPlan>,
}

pub(crate) struct Engine<'a> {
    pub(crate) q: &'a GetQuery<'a>,
    pub(crate) meta: Arc<DocMeta>,
    pub(crate) applied: Option<Applied>,
    pub(crate) field_aliases: Vec<String>,
    pub(crate) table: TableRef,
    pub(crate) sel: Select,
    /// `query._name_field_injected` (child query without `name` in fields; set together with `ChildQuery`).
    pub(crate) name_field_injected: bool,
    /// `Engine.link_table_aliases`/`link_table_counts`: the link join aliases are shared by fields, filters, and
    /// clauses.
    pub(crate) link_aliases: LinkAliases,
    /// `Engine.function_aliases` (the `as` aliases of functions/operators, used by ORDER BY/GROUP BY).
    pub(crate) function_aliases: Vec<String>,
    /// `query._child_queries`.
    pub(crate) child_queries: Vec<ChildSlot>,
    /// Tables that already have `table.*` (`QueryBuilder._select_star_tables`).
    pub(crate) star_tables: Vec<TableRef>,
    /// `any(getattr(f, "is_aggregate", False) for f in self.fields)`.
    pub(crate) aggregate: bool,
    /// First pypika render error of the SELECT fields.
    pub(crate) deferred: Option<(ExcType, String)>,
}

/// `frappe.get_meta(doctype)` through the environment; a missing DocType -> `DoesNotExistError` like
/// `model/meta.py:load_doctype_from_file`/`get_meta`.
pub(crate) async fn require_meta(
    env: &mut dyn QueryEnv,
    doctype: &str,
) -> QueryResult<Arc<DocMeta>> {
    match env.meta(doctype).await? {
        Some(m) => Ok(m),
        None => Err(QueryError::Frappe(
            karat_core::FrappeError::throw(
                ExcType::DoesNotExistError,
                format!("DocType {doctype} not found"),
            )
            .with_doctype("DocType"),
        )),
    }
}

/// `_raise_permission_error(doctype)`.
pub(crate) fn insufficient_permission(doctype: &str) -> QueryError {
    QueryError::throw_titled(
        ExcType::PermissionError,
        format!("Insufficient Permission for {}", bold(doctype)),
        "Permission Error",
    )
}

/// `env.perm()` must exist for [`Access::Perm`].
pub(crate) fn perm_of(env: &mut dyn QueryEnv) -> QueryResult<&mut dyn super::QueryPermission> {
    env.perm().ok_or_else(|| {
        QueryError::unsupported("query engine with permission but without a permission provider")
    })
}

/// The query engine's filter field check (`check_filter_field_permission`: permlevel and mask, [`perm::check_field`])
/// for callers that add their own condition through [`SelectQuery::and_where`].
pub async fn check_filter_field(
    doctype: &str,
    fieldname: &str,
    env: &mut dyn QueryEnv,
) -> QueryResult<()> {
    let meta = require_meta(env, doctype).await?;
    let plan = perm_of(env)?
        .doc_plan(DocPlanRequest {
            doctype,
            parenttype: None,
            ptype: None,
        })
        .await?;
    perm::check_field(&meta, doctype, &plan, fieldname, true)
}

/// Start of `Engine.get_query` with permissions: `parent_doctype`, `check_select_permission`, and the field plan.
async fn apply_permissions(q: &GetQuery<'_>, env: &mut dyn QueryEnv) -> QueryResult<Applied> {
    let parent = q.parent_doctype.filter(|p| py::truthy(p)).map(py::str_of);
    let plan = perm_of(env)?
        .plan(PlanRequest {
            doctype: q.doctype,
            parent_doctype: parent.as_deref(),
            reference_doctype: q.reference_doctype,
            ignore_user_permissions: q.ignore_user_permissions,
        })
        .await?;
    if !plan.has_select {
        return Err(insufficient_permission(q.doctype));
    }
    let select = perm_of(env)?
        .doc_plan(DocPlanRequest {
            doctype: q.doctype,
            parenttype: plan.parent_doctype.as_deref(),
            ptype: Some(plan.ptype),
        })
        .await?;
    let filter = perm_of(env)?
        .doc_plan(DocPlanRequest {
            doctype: q.doctype,
            parenttype: None,
            ptype: None,
        })
        .await?;
    Ok(Applied {
        plan,
        select,
        filter,
    })
}

/// G2D-2 (K-M5-33, DEV-45): a `SELECT DISTINCT` that contains a column masked for the session user is rejected like a
/// GROUP BY on that field (`You do not have permission to access field`, 403). Masked values are masked after the
/// query, but DISTINCT merges rows by the original value, so the row count reveals that two documents have equal
/// values. Upstream (`database/query.py:Engine._check_field_permission`) allows it. `SELECT *` is not checked: the
/// `name` column is selected too, so DISTINCT never merges rows.
async fn reject_masked_distinct(e: &Engine<'_>, env: &mut dyn QueryEnv) -> QueryResult<()> {
    if e.applied.is_none() {
        return Ok(());
    }
    let mut cols: Vec<super::ast::Column> = Vec::new();
    for s in &e.sel.select {
        let mut refs = Vec::new();
        s.term.columns(&mut refs);
        cols.extend(refs.into_iter().cloned());
    }
    for c in &cols {
        if order::masked_column(e, env, c).await? {
            let doctype = c.table.as_ref().map_or(e.q.doctype, |t| t.doctype.as_str());
            return Err(perm::no_field_permission(doctype, &c.name));
        }
    }
    Ok(())
}

/// `Engine.get_query(table, fields, filters, ..., db_query_compat)` for SELECT.
pub async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv) -> QueryResult<SelectQuery> {
    let mut e = Engine::new(q, env).await?;
    let selects_own_name = fields::apply_fields(&mut e, env).await?;
    e.apply_where(env).await?;

    if q.limit != 0 {
        if q.limit < 0 {
            return Err(QueryError::throw(
                ExcType::TypeError,
                "Limit must be a non-negative integer",
            ));
        }
        e.sel.limit = Some(q.limit.unsigned_abs());
    }
    if q.offset != 0 {
        if q.offset < 0 {
            return Err(QueryError::throw(
                ExcType::TypeError,
                "Offset must be a non-negative integer",
            ));
        }
        if q.limit == 0 {
            // MariaDB needs LIMIT before OFFSET. Upstream uses MAX_LIMIT (2^64 - 1); Karat's bind value is of type i64,
            // so i64::MAX is used. No table is that large, so the result is the same.
            e.sel.limit = Some(i64::MAX.unsigned_abs());
        }
        e.sel.offset = Some(q.offset.unsigned_abs());
    }
    if q.distinct {
        reject_masked_distinct(&e, env).await?;
        e.sel.distinct = true;
    }
    if let Some(g) = q.group_by.filter(|g| py::truthy(g)) {
        order::apply_group_by(&mut e, env, g).await?;
    }
    match q.order_by {
        None => order::apply_default_order_by(&mut e),
        Some(o) if !py::truthy(o) => {}
        Some(Json::String(s)) if s == DEFAULT_ORDER_BY => order::apply_default_order_by(&mut e),
        Some(o) => order::apply_order_by(&mut e, env, o).await?,
    }
    add_permission_conditions(&mut e, env).await?;
    // `_name_field_injected` with distinct/group_by/an aggregate: rows without `name` cannot be mapped to children.
    if e.name_field_injected && (q.distinct || q.group_by.is_some_and(py::truthy) || e.aggregate) {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            "Child table fields need 'name' in `fields` when using distinct or aggregate queries.",
        ));
    }
    // Column name of an expression without an alias = the pypika SQL text (the namespace is final after all joins).
    let ns = e.sel.with_namespace();
    for s in &mut e.sel.select {
        if s.alias.is_none() && !matches!(s.term, Term::Col(_) | Term::Star(_)) {
            s.alias = Some(labels::label(&s.term, ns));
        }
    }
    e.sel.check_depth()?;
    let columns = table_columns(env, &e.sel).await?;
    let (mask_doctype, masked) = match &e.applied {
        Some(a) => (Some(q.doctype.to_owned()), a.select.masked.clone()),
        None => (None, Vec::new()),
    };
    Ok(SelectQuery {
        ast: e.sel,
        columns,
        selects_own_name,
        name_field_injected: e.name_field_injected,
        mask_doctype,
        masked,
        literal_limit: None,
        child_queries: e.child_queries,
        deferred: e.deferred,
    })
}

/// Result of [`filter_conditions`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FilterConditions {
    /// Conditions ready to combine, their columns with a table; empty = no conditions.
    pub sql: String,
    pub params: Vec<Value>,
    /// Tables (`tab...`) that the conditions refer to, without the main table.
    pub tables: Vec<String>,
}

/// `Engine.build_filter_conditions` after `Engine.get_query(doctype, db_query_compat=True)`
/// (`desk/reportview.py:get_filters_cond` without a match condition): the DocType permission and the filter fields are
/// checked, but the row permission conditions are not included. The caller adds its own tables and row permissions.
pub async fn filter_conditions(
    doctype: &str,
    filters: &Json,
    env: &mut dyn QueryEnv,
) -> QueryResult<FilterConditions> {
    let fields = Json::from("name");
    let mut q = GetQuery::new(doctype, &fields);
    get_query(&q, env).await?;
    q.filters = Some(filters);
    let mut e = Engine::new(&q, env).await?;
    e.apply_where(env).await?;
    e.sel.check_depth()?;
    let columns = table_columns(env, &e.sel).await?;
    mysqldb::check_columns(&e.sel, &columns)?;
    let mut out = FilterConditions::default();
    let mut refs = Vec::new();
    for w in &e.sel.wheres {
        w.tables(&mut refs);
    }
    for table in refs.into_iter().filter(|t| **t != e.table) {
        let name = table.sql_name();
        if !out.tables.contains(&name) {
            out.tables.push(name);
        }
    }
    let mut stmt = Query::select().expr(Expr::cust("1")).to_owned();
    for cond in (Render { ns: true }).wheres(&e.sel.wheres) {
        stmt.cond_where(cond);
    }
    let (sql, params) = qb::build(&stmt)?;
    if let Some(cond) = sql.strip_prefix("SELECT 1 WHERE ") {
        out.sql = format!("({cond})");
        out.params = params;
    }
    Ok(out)
}

/// `Engine.add_permission_conditions`: the permission conditions as one criterion joined with AND after
/// `filters`/`or_filters`. Child with a parent that is not Single: `JOIN tab<parent> ON child.parent = parent.name`
/// and conditions on the parent table; Single parent: no join and no conditions (`has_permission` already checked).
async fn add_permission_conditions(e: &mut Engine<'_>, env: &mut dyn QueryEnv) -> QueryResult<()> {
    let Some(plan) = e.applied.as_ref().map(|a| a.plan.clone()) else {
        return Ok(());
    };
    let table = match plan.permission_table {
        PermTable::SingleParent => return Ok(()),
        PermTable::Own => e.table.clone(),
        PermTable::JoinParent => {
            let parent = TableRef::doctype(&plan.permission_doctype);
            e.sel.joins.push(Join {
                kind: JoinKind::Inner,
                table: parent.clone(),
                on: Term::col(&e.table, "parent").eq(Term::col(&parent, "name")),
            });
            parent
        }
    };
    // `get_queried_tables` without the main table (argument of the Server Script Permission Query).
    let main = crate::table_name(e.q.doctype);
    let other_tables: Vec<String> = e
        .sel
        .known_tables()
        .iter()
        .map(|t| t.sql_name())
        .filter(|t| *t != main)
        .collect();
    let table_name = table.sql_name();
    let cond = perm_of(env)?
        .conditions(CondRequest {
            doctype: &plan.permission_doctype,
            table: &table_name,
            aliased: false,
            reference_doctype: plan.reference_doctype.as_deref(),
            ignore_user_permissions: plan.ignore_user_permissions,
            other_tables: &other_tables,
        })
        .await?;
    match cond {
        CondPlan::Unrestricted => {}
        CondPlan::Restricted(c) => {
            let crit = perm::perm_criterion(&c, &e.sel.known_tables());
            e.sel.wheres.push(crit);
        }
        CondPlan::Denied => return Err(insufficient_permission(&plan.permission_doctype)),
    }
    Ok(())
}

/// Columns of every table in FROM/JOIN (`frappe.db.get_table_columns`); missing tables are skipped.
async fn table_columns(env: &mut dyn QueryEnv, sel: &Select) -> QueryResult<TableColumns> {
    let mut out = TableColumns::new();
    for t in sel.known_tables() {
        if let Some(cols) = env.table_columns(&t.doctype).await? {
            out.insert(t.sql_name(), cols);
        }
    }
    Ok(out)
}

impl<'a> Engine<'a> {
    /// Start of `Engine.get_query`: DocType permission and meta, before fields and filters.
    async fn new(q: &'a GetQuery<'a>, env: &mut dyn QueryEnv) -> QueryResult<Self> {
        let applied = match q.access {
            Access::Ignore => None,
            Access::Perm => Some(apply_permissions(q, env).await?),
        };
        Ok(Self {
            q,
            meta: require_meta(env, q.doctype).await?,
            applied,
            field_aliases: Vec::new(),
            table: TableRef::doctype(q.doctype),
            sel: Select::new(q.doctype),
            name_field_injected: false,
            link_aliases: LinkAliases::default(),
            function_aliases: Vec::new(),
            child_queries: Vec::new(),
            star_tables: Vec::new(),
            aggregate: false,
            deferred: None,
        })
    }

    /// `apply_filters(filters)`, then `apply_or_filters(or_filters)` (filters.rs, stage S7).
    async fn apply_where(&mut self, env: &mut dyn QueryEnv) -> QueryResult<()> {
        let parent = self
            .applied
            .as_ref()
            .and_then(|a| a.plan.parent_doctype.clone());
        let cx = FilterCtx {
            doctype: self.q.doctype,
            table: &self.table,
            meta: &self.meta,
            mode: self.q.mode,
            apply_permissions: self.applied.is_some(),
            parent_doctype: parent.as_deref(),
            reference_doctype: self.q.reference_doctype,
            ignore_user_permissions: self.q.ignore_user_permissions,
        };
        filters::apply_where(
            &cx,
            &mut self.sel,
            &mut self.link_aliases,
            env,
            self.q.filters,
            self.q.or_filters,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::perm::tests::kt_simple;
    use super::super::testenv::TestEnv;
    use super::*;
    use karat_core::Value as V;
    use serde_json::json;

    fn env() -> TestEnv {
        TestEnv::new(vec![kt_simple()])
    }

    fn args(fields: &Json) -> GetQuery<'_> {
        GetQuery::new("KT Simple", fields)
    }

    async fn sql(q: &GetQuery<'_>, env: &mut TestEnv) -> (String, Vec<V>) {
        get_query(q, env).await.unwrap().build().unwrap()
    }

    #[tokio::test]
    async fn har_list_view_query() {
        let mut env = env();
        let f = json!([
            "`tabKT Simple`.`name`",
            "`tabKT Simple`.`owner`",
            "`tabKT Simple`.`_assign`",
            "`tabKT Simple`.`title`",
            "`tabKT Simple`.`secret_note`"
        ]);
        let o = json!("`tabKT Simple`.`creation` desc");
        let mut q = args(&f);
        q.order_by = Some(&o);
        q.limit = 20;
        let built = get_query(&q, &mut env).await.unwrap();
        assert!(built.selects_own_name);
        assert_eq!(
            built.build().unwrap(),
            (
                "SELECT `name`, `owner`, `_assign`, `title`, `secret_note` FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT ?".into(),
                vec![V::Int(20)]
            )
        );
    }

    #[tokio::test]
    async fn default_and_empty_order() {
        let mut env = env();
        let f = json!(["name"]);
        let q = args(&f);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `creation` DESC"
        );
        let empty = json!("");
        let mut q = args(&f);
        q.order_by = Some(&empty);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple`"
        );
        let o = json!("title, qty desc");
        q.order_by = Some(&o);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `title` ASC, `qty` DESC"
        );
        q.mode = QueryMode::Qb;
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `title` DESC, `qty` DESC"
        );
    }

    #[tokio::test]
    async fn limit_offset_distinct_group() {
        let mut env = env();
        let f = json!(["status"]);
        let empty = json!("");
        let g = json!("`tabKT Simple`.`status`");
        let mut q = args(&f);
        q.order_by = Some(&empty);
        q.offset = 3;
        assert_eq!(
            sql(&q, &mut env).await,
            (
                "SELECT `status` FROM `tabKT Simple` LIMIT ? OFFSET ?".into(),
                vec![V::Int(i64::MAX), V::Int(3)]
            )
        );
        q.limit = 2;
        q.offset = 2;
        q.distinct = true;
        q.group_by = Some(&g);
        let built = get_query(&q, &mut env).await.unwrap();
        assert!(!built.selects_own_name);
        assert_eq!(
            built.build().unwrap().0,
            "SELECT DISTINCT `status` FROM `tabKT Simple` GROUP BY `status` LIMIT ? OFFSET ?"
        );
        q.limit = -1;
        assert!(matches!(
            get_query(&q, &mut env).await,
            Err(QueryError::Throw { exc: ExcType::TypeError, message, .. })
                if message == "Limit must be a non-negative integer"
        ));
    }

    #[tokio::test]
    async fn unpermitted_fields_dropped_and_empty_becomes_name() {
        let mut m = kt_simple();
        m.permissions.retain(|p| p.get_int("permlevel") == 0);
        let mut env = TestEnv::new(vec![m]);
        let f = json!(["secret_note", "doctype"]);
        let empty = json!("");
        let mut q = args(&f);
        q.order_by = Some(&empty);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple`"
        );
    }

    #[tokio::test]
    async fn order_by_without_permission_403() {
        let mut env = env();
        let f = json!(["name"]);
        let o = json!("nope asc");
        let mut q = args(&f);
        q.order_by = Some(&o);
        assert!(matches!(
            get_query(&q, &mut env).await,
            Err(QueryError::Throw { exc: ExcType::PermissionError, message, .. })
                if message == "You do not have permission to access field: <strong>KT Simple.nope</strong>"
        ));
    }

    #[tokio::test]
    async fn get_all_without_permission() {
        let mut env = env().ignore();
        let f = json!(["name", "title"]);
        let filters = json!({"name": ["in", ["a", "b"]]});
        let mut q = args(&f);
        q.access = Access::Ignore;
        q.filters = Some(&filters);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name`, `title` FROM `tabKT Simple` WHERE `name` IN (?, ?) ORDER BY `creation` DESC"
        );
        // An unknown column passes the build; the allowlist rejects it before the SQL is sent (imitation of MariaDB
        // 1054).
        let bad = json!(["nope"]);
        let o = json!("Title desc");
        let q2 = GetQuery {
            fields: &bad,
            order_by: Some(&o),
            ..q
        };
        let built = get_query(&q2, &mut env).await.unwrap();
        let e = karat_core::FrappeError::from(built.check_columns().unwrap_err());
        assert_eq!(
            e.exception_line(),
            "MySQLdb.OperationalError: (1054, \"Unknown column 'nope' in 'SELECT'\")"
        );
        assert!(e.pending_message.is_none());
    }

    /// `Access::Perm` without a permission provider is not a silent `ignore_permissions`.
    #[tokio::test]
    async fn perm_without_provider_d4() {
        let mut env = env().ignore();
        let f = json!(["name"]);
        let q = args(&f);
        assert!(matches!(
            get_query(&q, &mut env).await,
            Err(QueryError::Unsupported(_))
        ));
    }

    /// `check_select_permission` from the plan: `has_select` false -> 403 titled `Permission Error` before the fields.
    #[tokio::test]
    async fn plan_without_select_403() {
        use super::super::env::FixedPermission;
        use super::super::plan::{PermTable, PlanType};
        let fixed = FixedPermission {
            user: "user_limited@example.com".into(),
            plan: PermPlan {
                user: "user_limited@example.com".into(),
                doctype: "KT Simple".into(),
                parent_doctype: None,
                has_select: false,
                permission_doctype: "KT Simple".into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs: Default::default(),
            conds: Default::default(),
        };
        let mut env = env().fixed(fixed);
        let f = json!(["nope"]);
        let e = karat_core::FrappeError::from(get_query(&args(&f), &mut env).await.unwrap_err());
        assert_eq!(e.exc, ExcType::PermissionError);
        assert_eq!(
            e.message,
            "Insufficient Permission for <strong>KT Simple</strong>"
        );
        assert!(e.pending_message.is_some());
    }

    #[tokio::test]
    async fn missing_doctype_404() {
        let mut env = env().ignore();
        let f = json!(["name"]);
        let mut q = GetQuery::new("Nope", &f);
        q.access = Access::Ignore;
        let e = karat_core::FrappeError::from(get_query(&q, &mut env).await.unwrap_err());
        assert_eq!(e.exc, ExcType::DoesNotExistError);
        assert_eq!(e.message, "DocType Nope not found");
        assert_eq!(e.doctype.as_deref(), Some("DocType"));
    }

    #[tokio::test]
    async fn count_subquery() {
        let mut env = env();
        let f = json!(["`tabKT Simple`.name"]);
        let filters = json!([["name", "like", "kt-simple-seed-%"]]);
        let empty = json!(null);
        let mut q = args(&f);
        q.filters = Some(&filters);
        q.order_by = Some(&empty);
        q.limit = 1001;
        let built = get_query(&q, &mut env).await.unwrap();
        let (s, v) = qb::build(&built.count_statement()).unwrap();
        assert_eq!(
            s,
            "SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE ? LIMIT ?) AS `sq0`"
        );
        assert_eq!(v, vec![V::from("kt-simple-seed-%"), V::Int(1001)]);
    }

    use super::super::env::FixedPermission;
    use super::super::plan::{MaskedField, PermCond, PlanType};
    use std::collections::HashMap;

    /// Meta of KT Parent (Link `simple` to KT Simple, Table `items`) and its child KT Child.
    fn kt_parent_child() -> (DocMeta, DocMeta) {
        use indexmap::IndexMap;
        let row = |pairs: &[(&str, V)]| {
            let mut v = IndexMap::new();
            for (k, val) in pairs {
                v.insert((*k).to_owned(), val.clone());
            }
            karat_core::MetaRow::new("DocField", v)
        };
        let mut parent = DocMeta::new("KT Parent");
        for (f, ft, opt) in [
            ("title", "Data", ""),
            ("simple", "Link", "KT Simple"),
            ("total", "Int", ""),
            ("items", "Table", "KT Child"),
        ] {
            parent.fields.push(row(&[
                ("fieldname", V::from(f)),
                ("fieldtype", V::from(ft)),
                ("options", V::from(opt)),
                ("permlevel", V::Int(0)),
            ]));
        }
        let mut child = DocMeta::new("KT Child");
        child.set_attr("istable", V::Int(1));
        for (f, ft) in [("item", "Data"), ("qty", "Int")] {
            child.fields.push(row(&[
                ("fieldname", V::from(f)),
                ("fieldtype", V::from(ft)),
                ("permlevel", V::Int(0)),
            ]));
        }
        (parent, child)
    }

    fn doc_plan(doctype: &str, parenttype: Option<&str>, permitted: &[&str]) -> Arc<DocPlan> {
        Arc::new(DocPlan {
            doctype: doctype.into(),
            parenttype: parenttype.map(str::to_owned),
            ptype: PlanType::Read,
            has_permissions: true,
            permitted: permitted.iter().map(|s| (*s).to_owned()).collect(),
            filterable: permitted.iter().map(|s| (*s).to_owned()).collect(),
            permlevel_access: vec![Some(0)],
            readable: true,
            masked: Vec::<MaskedField>::new(),
        })
    }

    /// `FixedPermission` of user_perm: the permitted fields and the conditions for table `table`.
    fn user_perm(
        doctype: &str,
        parent: Option<&str>,
        permitted: &[&str],
        table: &str,
        cond: CondPlan,
    ) -> FixedPermission {
        let mut docs = HashMap::new();
        docs.insert(
            (
                doctype.to_owned(),
                parent.map(str::to_owned),
                Some(PlanType::Read),
            ),
            doc_plan(doctype, parent, permitted),
        );
        docs.insert(
            (doctype.to_owned(), None, None),
            doc_plan(doctype, None, permitted),
        );
        let perm_dt = parent.unwrap_or(doctype);
        let mut conds = HashMap::new();
        conds.insert((perm_dt.to_owned(), table.to_owned()), cond);
        FixedPermission {
            user: "user_perm@example.com".into(),
            plan: PermPlan {
                user: "user_perm@example.com".into(),
                doctype: doctype.into(),
                parent_doctype: parent.map(str::to_owned),
                has_select: true,
                permission_doctype: perm_dt.into(),
                permission_table: if parent.is_some() {
                    PermTable::JoinParent
                } else {
                    PermTable::Own
                },
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs,
            conds,
        }
    }

    fn up(table: &str, column: &str, docs: &[&str]) -> PermCond {
        PermCond::UserPerm {
            table: table.into(),
            column: column.into(),
            docs: docs.iter().map(|d| (*d).to_owned()).collect(),
            strict: false,
        }
    }

    /// perm.md 4: user_perm on KT Simple, non-strict UP on `name`.
    #[tokio::test]
    async fn main_table_user_permission_condition() {
        let fixed = user_perm(
            "KT Simple",
            None,
            &["name", "title", "secret_note"],
            "tabKT Simple",
            CondPlan::Restricted(up("tabKT Simple", "name", &["kt-simple-seed-1"])),
        );
        let mut env = env().fixed(fixed);
        let f = json!(["name", "title", "secret_note"]);
        assert_eq!(
            sql(&args(&f), &mut env).await,
            (
                "SELECT `name`, `title`, `secret_note` FROM `tabKT Simple` WHERE IFNULL(`name`, ?) = ? OR `name` IN (?) ORDER BY `creation` DESC".into(),
                vec![V::from(""), V::from(""), V::from("kt-simple-seed-1")]
            )
        );
    }

    /// perm.md 4: filters + or_filters + UP on two documents: the permission conditions are ANDed last, in parentheses.
    #[tokio::test]
    async fn conditions_after_filters_and_or_filters() {
        let (parent, child) = kt_parent_child();
        let fixed = user_perm(
            "KT Parent",
            None,
            &["name", "title", "simple", "total"],
            "tabKT Parent",
            CondPlan::Restricted(up(
                "tabKT Parent",
                "simple",
                &["kt-simple-seed-1", "kt-simple-seed-3"],
            )),
        );
        let mut env = TestEnv::new(vec![parent, child]).fixed(fixed);
        let f = json!(["name"]);
        let filters = json!({"title": "a"});
        let ors = json!([["title", "=", "b"], ["total", "=", 1]]);
        let mut q = GetQuery::new("KT Parent", &f);
        q.filters = Some(&filters);
        q.or_filters = Some(&ors);
        q.mode = QueryMode::Qb;
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Parent` WHERE `title` = ? AND (`title` = ? OR `total` = ?) \
             AND (IFNULL(`simple`, ?) = ? OR `simple` IN (?, ?)) ORDER BY `creation` DESC"
        );
    }

    /// perm.md 4: KT Child with `parent_doctype`: `JOIN tab<parent>`, conditions on the parent, columns with a
    /// namespace.
    #[tokio::test]
    async fn child_joins_parent_and_parent_conditions() {
        let (parent, child) = kt_parent_child();
        let fixed = user_perm(
            "KT Child",
            Some("KT Parent"),
            &["name", "item"],
            "tabKT Parent",
            CondPlan::Restricted(up("tabKT Parent", "simple", &["kt-simple-seed-1"])),
        );
        let mut env = TestEnv::new(vec![parent, child]).fixed(fixed);
        let f = json!(["name", "item"]);
        let p = json!("KT Parent");
        let mut q = GetQuery::new("KT Child", &f);
        q.parent_doctype = Some(&p);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `tabKT Child`.`name`, `tabKT Child`.`item` FROM `tabKT Child` \
             JOIN `tabKT Parent` ON `tabKT Child`.`parent` = `tabKT Parent`.`name` \
             WHERE IFNULL(`tabKT Parent`.`simple`, ?) = ? OR `tabKT Parent`.`simple` IN (?) \
             ORDER BY `tabKT Child`.`creation` DESC"
        );
    }

    /// perm.md 4 simulation S1: owner constraint, then share; a hook as a Rust condition; without a role -> share only;
    /// without a role and without a share -> 403 for `permission_doctype`.
    #[tokio::test]
    async fn owner_share_hook_and_denied() {
        let owner_or_share = PermCond::Any(vec![
            PermCond::All(vec![PermCond::OwnerEq {
                table: "tabKT Simple".into(),
                user: "user_limited@example.com".into(),
            }]),
            PermCond::NameIn {
                table: "tabKT Simple".into(),
                names: vec!["kt-simple-seed-2".into()],
            },
        ]);
        let fixed = user_perm(
            "KT Simple",
            None,
            &["name"],
            "tabKT Simple",
            CondPlan::Restricted(owner_or_share),
        );
        let mut env = TestEnv::new(vec![kt_simple()]).fixed(fixed);
        let f = json!(["name"]);
        let filters = json!([["name", "like", "kt-%"]]);
        let empty = json!("");
        let mut q = args(&f);
        q.filters = Some(&filters);
        q.order_by = Some(&empty);
        assert_eq!(
            sql(&q, &mut env).await,
            (
                "SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE ? AND (`owner` = ? OR `name` IN (?))"
                    .into(),
                vec![
                    V::from("kt-%"),
                    V::from("user_limited@example.com"),
                    V::from("kt-simple-seed-2")
                ]
            )
        );

        let hook = sea_query::Condition::all().add(sea_query::ExprTrait::eq(
            sea_query::Expr::col((Alias::new("tabKT Simple"), Alias::new("owner"))),
            "user_limited@example.com",
        ));
        let fixed = user_perm(
            "KT Simple",
            None,
            &["name"],
            "tabKT Simple",
            CondPlan::Restricted(PermCond::Expr(hook)),
        );
        let mut env = TestEnv::new(vec![kt_simple()]).fixed(fixed);
        assert_eq!(
            sql(&q, &mut env).await.0,
            "SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE ? AND `tabKT Simple`.`owner` = ?"
        );

        let fixed = user_perm(
            "KT Simple",
            None,
            &["name"],
            "tabKT Simple",
            CondPlan::Denied,
        );
        let mut env = TestEnv::new(vec![kt_simple()]).fixed(fixed);
        let e = karat_core::FrappeError::from(get_query(&q, &mut env).await.unwrap_err());
        assert_eq!(e.exc, ExcType::PermissionError);
        assert_eq!(
            e.message,
            "Insufficient Permission for <strong>KT Simple</strong>"
        );
    }

    /// Hook for an aliased table: `alias.name IN (SELECT name FROM tab<dt> WHERE ...)` without a namespace inside.
    #[tokio::test]
    async fn name_in_select_for_aliased_table() {
        let t = TableRef::aliased("User", "tab_User_1");
        let c = PermCond::NameInSelect {
            table: "tab_User_1".into(),
            doctype: "User".into(),
            cond: Box::new(PermCond::NameIn {
                table: "tabUser".into(),
                names: vec!["a".into()],
            }),
        };
        let crit = perm::perm_criterion(&c, &[&t]);
        let r = super::super::ast::Render { ns: true };
        let mut stmt = Query::select();
        stmt.column(Asterisk)
            .from(Alias::new("tabKT Simple"))
            .cond_where(r.cond(&crit));
        assert_eq!(
            qb::build(&stmt).unwrap().0,
            "SELECT * FROM `tabKT Simple` WHERE `tab_User_1`.`name` IN (SELECT `name` FROM `tabUser` WHERE `name` IN (?))"
        );
    }
}
