//! `database/query.py:Engine.get_query` untuk SELECT satu tabel.

use super::ast::{Criterion, Dir, Select, Selected, TableRef, Term};
use super::env::QueryEnv;
use super::fields::{self, ClauseField, SelectItem};
use super::filters::{self, FilterCtx};
use super::mysqldb::{self, TableColumns};
use super::perm;
use super::plan::{DocPlan, DocPlanRequest, PermPlan, PlanRequest};
use super::py;
use super::{OPTIONAL_FIELDS, QueryError, QueryMode, QueryResult, bold};
use crate::{DbError, qb};
use karat_core::{DocMeta, ExcType, Value};
use sea_query::{Alias, Asterisk, Expr, Func, Query, SelectStatement};
use serde_json::Value as Json;
use std::sync::Arc;

/// `DefaultOrderBy` (`database/utils.py`): sentinel "pakai urutan meta".
pub const DEFAULT_ORDER_BY: &str = "KEEP_DEFAULT_ORDERING";

/// `ignore_permissions` Engine (M2-D6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// `ignore_permissions=True` (`frappe.get_all`, query internal).
    Ignore,
    /// Permission diterapkan untuk `QueryPermission::user` (juga Administrator); `env.perm()` wajib berisi.
    Perm,
}

/// Argumen `Engine.get_query(...)` untuk SELECT.
#[derive(Debug, Clone)]
pub struct GetQuery<'a> {
    /// Nama DocType seperti diminta (nama tabel `tab<doctype>`).
    pub doctype: &'a str,
    /// `fields` (str, list, atau falsy = `name`).
    pub fields: &'a Json,
    /// `filters` (`None`/`null` = tanpa filter).
    pub filters: Option<&'a Json>,
    pub or_filters: Option<&'a Json>,
    /// `order_by`: `None` = argumen absen (`DefaultOrderBy`); nilai falsy = tanpa `ORDER BY`.
    pub order_by: Option<&'a Json>,
    pub group_by: Option<&'a Json>,
    /// Sudah `cint`; 0 = tanpa LIMIT.
    pub limit: i64,
    pub offset: i64,
    /// Kebenaran Python argumen `distinct` (tidak di-`sbool`).
    pub distinct: bool,
    pub access: Access,
    pub mode: QueryMode,
    /// Argumen `parent_doctype` (None = absen). Upstream hanya memakainya bila truthy dan DocType child table.
    pub parent_doctype: Option<&'a Json>,
    /// `reference_doctype` (User Permission `applicable_for` untuk field `name`).
    pub reference_doctype: Option<&'a str>,
    /// Argumen `ignore_user_permissions`.
    pub ignore_user_permissions: bool,
}

impl<'a> GetQuery<'a> {
    /// Argumen default Engine untuk `doctype` (`fields` = `name`, tanpa filter, permission diterapkan, compat).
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

/// Query SELECT yang sudah dibangun (`frappe.qb` immutable query).
#[derive(Debug, Clone)]
pub struct SelectQuery {
    ast: Select,
    /// Kolom tabel di FROM/JOIN (allowlist FR-DB-4).
    columns: TableColumns,
    /// `query._selects_own_name`: kolom `name` tabel utama (atau `*`) ikut di-SELECT.
    pub selects_own_name: bool,
}

impl SelectQuery {
    /// `query.select(DocType(dt)._comments)`: kolom tambahan di akhir SELECT.
    pub fn select_column(&mut self, column: &str) {
        let term = Term::col(&self.ast.from, column);
        self.ast.select.push(Selected { term, alias: None });
    }

    /// AST query.
    pub fn ast(&self) -> &Select {
        &self.ast
    }

    /// Statement `sea-query`.
    pub fn statement(&self) -> SelectStatement {
        self.ast.statement()
    }

    /// Allowlist kolom sebelum SQL dikirim: tiruan error 1054 MariaDB (FR-DB-4, M2-D8).
    pub fn check_columns(&self) -> QueryResult<()> {
        mysqldb::check_columns(&self.ast, &self.columns)
    }

    /// Teks SQL dan parameter bind.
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

/// Permission yang diterapkan pada satu pemanggilan (`apply_permissions`).
struct Applied {
    #[allow(dead_code)]
    plan: PermPlan,
    /// `_get_cached_permitted_fields(doctype, parent_doctype, get_permission_type(doctype))`
    /// (`apply_field_permissions`).
    select: Arc<DocPlan>,
    /// `doc_plan(doctype)` tanpa parent: `check_filter_field_permission(self.doctype, f)`.
    filter: Arc<DocPlan>,
}

struct Engine<'a> {
    q: &'a GetQuery<'a>,
    meta: Arc<DocMeta>,
    applied: Option<Applied>,
    field_aliases: Vec<String>,
    table: TableRef,
    sel: Select,
}

/// `frappe.get_meta(doctype)` lewat lingkungan; DocType tidak ada -> `DoesNotExistError` seperti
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

/// `env.perm()` wajib ada untuk [`Access::Perm`].
fn perm_of(env: &mut dyn QueryEnv) -> QueryResult<&mut dyn super::QueryPermission> {
    env.perm().ok_or_else(|| {
        QueryError::unsupported("mesin query dengan permission tanpa penyedia permission")
    })
}

/// Awal `Engine.get_query` dengan permission: `parent_doctype`, `check_select_permission`, dan rencana field.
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

/// `Engine.get_query(table, fields, filters, ..., db_query_compat)` untuk SELECT.
pub async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv) -> QueryResult<SelectQuery> {
    let applied = match q.access {
        Access::Ignore => None,
        Access::Perm => Some(apply_permissions(q, env).await?),
    };
    let meta = require_meta(env, q.doctype).await?;
    let mut e = Engine {
        q,
        meta,
        applied,
        field_aliases: Vec::new(),
        table: TableRef::doctype(q.doctype),
        sel: Select::new(q.doctype),
    };
    let selects_own_name = e.apply_fields()?;
    e.apply_where()?;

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
            // MariaDB butuh LIMIT sebelum OFFSET. Upstream memakai MAX_LIMIT (2^64 - 1); nilai bind Karat
            // bertipe i64, jadi dipakai i64::MAX. Tidak ada tabel sebesar itu, hasilnya sama.
            e.sel.limit = Some(i64::MAX.unsigned_abs());
        }
        e.sel.offset = Some(q.offset.unsigned_abs());
    }
    if q.distinct {
        e.sel.distinct = true;
    }
    if let Some(g) = q.group_by.filter(|g| py::truthy(g)) {
        e.apply_group_by(g)?;
    }
    match q.order_by {
        None => e.apply_default_order_by()?,
        Some(o) if !py::truthy(o) => {}
        Some(Json::String(s)) if s == DEFAULT_ORDER_BY => e.apply_default_order_by()?,
        Some(o) => e.apply_order_by(o)?,
    }
    // `add_permission_conditions`: Administrator tidak mendapat kondisi tambahan (role penuh, tanpa User
    // Permission). Hook `permission_query_conditions` dicek pemanggil (karat-desk reportview).
    let columns = table_columns(env, &e.sel).await?;
    Ok(SelectQuery {
        ast: e.sel,
        columns,
        selects_own_name,
    })
}

/// Kolom setiap tabel di FROM/JOIN (`frappe.db.get_table_columns`); tabel yang tidak ada dilewati.
async fn table_columns(env: &mut dyn QueryEnv, sel: &Select) -> QueryResult<TableColumns> {
    let mut out = TableColumns::new();
    for t in sel.known_tables() {
        if let Some(cols) = env.table_columns(&t.doctype).await? {
            out.insert(t.sql_name(), cols);
        }
    }
    Ok(out)
}

impl Engine<'_> {
    fn filter_ctx(&self) -> FilterCtx<'_> {
        FilterCtx {
            doctype: self.q.doctype,
            table: &self.table,
            meta: &self.meta,
            mode: self.q.mode,
            filter_plan: self.applied.as_ref().map(|a| &*a.filter),
        }
    }

    /// `apply_fields(fields)`: hasilnya `_selects_own_name`.
    fn apply_fields(&mut self) -> QueryResult<bool> {
        let parsed = fields::parse_fields(self.q.fields, self.q.doctype, &self.meta)?;
        for f in &parsed {
            if let SelectItem::Column { alias: Some(a), .. } = f {
                self.field_aliases.push(a.clone());
            }
        }
        let mut items = Vec::new();
        for f in parsed {
            match (&self.applied, &f) {
                (Some(_), SelectItem::Star) => {
                    // STUB S-QUERY-01: `*` dengan permission diekspansi dari `set` Python (urutan acak).
                    return Err(QueryError::unsupported("fields * dengan permission"));
                }
                (Some(a), SelectItem::Column { name, .. }) => {
                    // `apply_field_permissions`: field yang tidak diizinkan dibuang diam-diam.
                    if OPTIONAL_FIELDS.contains(&name.as_str()) || a.select.is_permitted(name) {
                        items.push(f);
                    }
                }
                (None, SelectItem::Column { name, .. }) => {
                    if !perm::is_known_column(&self.meta, name) {
                        return Err(QueryError::UnknownColumn(name.clone(), "field list"));
                    }
                    items.push(f);
                }
                (None, SelectItem::Star) => items.push(f),
            }
        }
        if items.is_empty() {
            items.push(SelectItem::Column {
                name: "name".into(),
                alias: None,
            });
        }
        let mut selects_own_name = false;
        for item in items {
            match item {
                SelectItem::Star => {
                    selects_own_name = true;
                    self.sel.select.push(Selected {
                        term: Term::Star(Some(self.table.clone())),
                        alias: None,
                    });
                }
                SelectItem::Column { name, alias } => {
                    selects_own_name |= name == "name";
                    self.sel.select.push(Selected {
                        term: Term::col(&self.table, &name),
                        alias,
                    });
                }
            }
        }
        Ok(selects_own_name)
    }

    /// `apply_filters(filters)` lalu `apply_or_filters(or_filters)`.
    fn apply_where(&mut self) -> QueryResult<()> {
        let cx = self.filter_ctx();
        let mut and = Vec::new();
        if let Some(f) = self.q.filters {
            filters::apply_filters(&cx, f, &mut and)?;
        }
        let mut ors = Vec::new();
        if let Some(f) = self.q.or_filters {
            filters::apply_filters(&cx, f, &mut ors)?;
        }
        self.sel.wheres.extend(and);
        if !ors.is_empty() {
            self.sel.wheres.push(Criterion::Any(ors));
        }
        Ok(())
    }

    /// Kolom klausa ORDER BY/GROUP BY: alias tanpa cek, kolom dicek seperti filter.
    fn clause_expr(&self, field_name: &str, clause: &str) -> QueryResult<Term> {
        match fields::parse_clause_field(
            field_name,
            clause,
            self.q.doctype,
            &self.meta,
            &self.field_aliases,
        )? {
            ClauseField::Alias(a) => Ok(Term::bare(&a)),
            ClauseField::Column(c) => {
                match &self.applied {
                    Some(a) => perm::check_field(&self.meta, self.q.doctype, &a.filter, &c, true)?,
                    None if perm::is_known_column(&self.meta, &c) => {}
                    None => {
                        return Err(QueryError::UnknownColumn(
                            c,
                            if clause == "Order By" {
                                "order clause"
                            } else {
                                "group statement"
                            },
                        ));
                    }
                }
                Ok(Term::col(&self.table, &c))
            }
        }
    }

    /// `apply_group_by(group_by)`.
    fn apply_group_by(&mut self, group_by: &Json) -> QueryResult<()> {
        let Json::String(g) = group_by else {
            return Err(QueryError::throw(
                ExcType::TypeError,
                "Group By must be a string",
            ));
        };
        let mut exprs = Vec::new();
        for part in g.split(',') {
            let f = part.trim();
            if f.is_empty() {
                continue;
            }
            exprs.push(self.clause_expr(f, "Group By")?);
        }
        self.sel.group_by.extend(exprs);
        Ok(())
    }

    fn direction(&self, dir: Option<&str>) -> Dir {
        match self.q.mode {
            QueryMode::Compat if dir == Some("desc") => Dir::Desc,
            QueryMode::Compat => Dir::Asc,
            QueryMode::Qb if dir == Some("asc") => Dir::Asc,
            QueryMode::Qb => Dir::Desc,
        }
    }

    /// `apply_order_by(order_by)` untuk string eksplisit.
    fn apply_order_by(&mut self, order_by: &Json) -> QueryResult<()> {
        let Json::String(o) = order_by else {
            return Err(QueryError::throw(
                ExcType::TypeError,
                "Order By must be a string",
            ));
        };
        let mut parsed = Vec::new();
        for (field, dir) in fields::split_order_declarations(o) {
            let order = self.direction(dir.as_deref());
            parsed.push((self.clause_expr(&field, "Order By")?, order));
        }
        self.sel.order_by.extend(parsed);
        Ok(())
    }

    /// `_apply_default_order_by()`: `get_doctype_sort_info` (CORE_DOCTYPES -> `creation DESC`).
    fn apply_default_order_by(&mut self) -> QueryResult<()> {
        let (sort_field, sort_order) = if super::is_query_core_doctype(self.q.doctype) {
            ("creation".to_owned(), "DESC".to_owned())
        } else {
            (
                self.meta
                    .get_str("sort_field")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("creation")
                    .to_owned(),
                self.meta
                    .get_str("sort_order")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("DESC")
                    .to_owned(),
            )
        };
        let mut specs: Vec<(String, String)> = Vec::new();
        if sort_field.contains(',') {
            for spec in sort_field.split(',') {
                let mut parts = spec.split_whitespace();
                if let Some(f) = parts.next() {
                    let rest: Vec<&str> = parts.collect();
                    let order = if rest.is_empty() {
                        sort_order.to_lowercase()
                    } else {
                        rest.join(" ").to_lowercase()
                    };
                    specs.push((f.to_owned(), order));
                }
            }
        } else {
            specs.push((sort_field, sort_order.to_lowercase()));
        }
        for (f, order) in specs {
            // Kolom dari meta (`sort_field`), tanpa cek permission seperti upstream; tetap harus identifier
            // (FR-DB-4).
            if !fields::is_simple_field(&f)? {
                // STUB S-QUERY-02: `sort_field` meta yang bukan identifier (ekspresi SQL).
                return Err(QueryError::unsupported(format!(
                    "sort_field meta bukan identifier ({f})"
                )));
            }
            let dir = self.direction(Some(order.as_str()));
            self.sel.order_by.push((Term::col(&self.table, &f), dir));
        }
        Ok(())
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
    async fn query_har_list_view() {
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
    async fn urutan_default_dan_kosong() {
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
    async fn field_tanpa_izin_dibuang_dan_kosong_jadi_name() {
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
    async fn order_by_tanpa_izin_403() {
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
    async fn get_all_tanpa_permission() {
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
        let bad = json!(["nope"]);
        let q2 = GetQuery { fields: &bad, ..q };
        assert!(matches!(
            get_query(&q2, &mut env).await,
            Err(QueryError::UnknownColumn(..))
        ));
    }

    /// `Access::Perm` tanpa penyedia permission bukan `ignore_permissions` diam-diam.
    #[tokio::test]
    async fn perm_tanpa_penyedia_d4() {
        let mut env = env().ignore();
        let f = json!(["name"]);
        let q = args(&f);
        assert!(matches!(
            get_query(&q, &mut env).await,
            Err(QueryError::Unsupported(_))
        ));
    }

    /// `check_select_permission` dari plan: `has_select` false -> 403 berjudul `Permission Error` sebelum field.
    #[tokio::test]
    async fn plan_tanpa_select_403() {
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
    async fn doctype_tidak_ada_404() {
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
}
