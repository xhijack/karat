//! `database/query.py:Engine.get_query` untuk SELECT satu tabel.

use super::fields::{self, ClauseField, SelectItem};
use super::filters::{self, FilterCtx};
use super::perm::{self, Permitted};
use super::py;
use super::{OPTIONAL_FIELDS, QueryError, QueryMode, QueryResult};
use crate::{DbError, qb};
use karat_core::{DocMeta, ExcType, Value};
use sea_query::{Alias, Asterisk, Condition, Expr, Func, Order, Query, SelectStatement};
use serde_json::Value as Json;

/// `DefaultOrderBy` (`database/utils.py`): sentinel "pakai urutan meta".
pub const DEFAULT_ORDER_BY: &str = "KEEP_DEFAULT_ORDERING";

/// `ignore_permissions` / `user` Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access<'a> {
    /// `ignore_permissions=True` (`frappe.get_all`, query internal).
    Ignore,
    /// Permission diterapkan untuk user ini. M1: hanya Administrator (STUB S-QUERY-01); user lain D-4.
    User(&'a str),
}

/// Argumen `Engine.get_query(...)` untuk SELECT.
#[derive(Debug, Clone)]
pub struct GetQuery<'a> {
    /// Nama DocType seperti diminta (nama tabel `tab<doctype>`).
    pub doctype: &'a str,
    pub meta: &'a DocMeta,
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
    pub access: Access<'a>,
    pub mode: QueryMode,
    /// Argumen `parent_doctype` (None = absen). Upstream hanya memakainya bila truthy dan DocType child table.
    pub parent_doctype: Option<&'a Json>,
}

/// Query SELECT yang sudah dibangun (`frappe.qb` immutable query).
#[derive(Debug, Clone)]
pub struct SelectQuery {
    stmt: SelectStatement,
    /// `query._selects_own_name`: kolom `name` tabel utama (atau `*`) ikut di-SELECT.
    pub selects_own_name: bool,
}

impl SelectQuery {
    /// `query.select(DocType(dt)._comments)`: kolom tambahan di akhir SELECT.
    pub fn select_column(&mut self, column: &str) {
        self.stmt.column(Alias::new(column));
    }

    pub fn statement(&self) -> &SelectStatement {
        &self.stmt
    }

    /// Teks SQL dan parameter bind.
    pub fn build(&self) -> Result<(String, Vec<Value>), DbError> {
        qb::build(&self.stmt)
    }

    /// `frappe.qb.from_(partial_query).select(Count("*"))` (`reportview.get_count`):
    /// `SELECT COUNT(*) FROM (<query>) AS sq0`.
    pub fn count_statement(&self) -> SelectStatement {
        Query::select()
            .expr(Func::count(Expr::col(Asterisk)))
            .from_subquery(self.stmt.clone(), Alias::new("sq0"))
            .to_owned()
    }
}

struct Engine<'a> {
    q: &'a GetQuery<'a>,
    permitted: Option<Permitted>,
    field_aliases: Vec<String>,
    stmt: SelectStatement,
}

/// `Engine.get_query(table, fields, filters, ..., db_query_compat)` untuk SELECT.
pub fn get_query(q: &GetQuery) -> QueryResult<SelectQuery> {
    // `check_select_permission` + `permission_doctype`.
    let permitted = match q.access {
        Access::Ignore => None,
        Access::User("Administrator") => {
            // `self.parent_doctype = parent_doctype if parent_doctype and frappe.is_table(self.doctype)`: dengan
            // permission, field child dihitung dari permission parent (`get_permitted_fields(parenttype=...)`
            // menambah `child_table_fields`) dan tabel parent di-JOIN (`add_permission_conditions`).
            if q.meta.istable() && q.parent_doctype.is_some_and(py::truthy) {
                // STUB S-QUERY-01: child table dengan `parent_doctype` (permission parent) belum di-port.
                return Err(QueryError::unsupported(format!(
                    "query child table {} dengan parent_doctype",
                    q.doctype
                )));
            }
            Some(perm::administrator(q.meta, q.doctype))
        }
        Access::User(user) => {
            // STUB S-QUERY-01: permission jalur baca (role, permlevel, User Permission, if_owner, share,
            // permission_query_conditions) untuk user selain Administrator belum di-port.
            return Err(QueryError::unsupported(format!(
                "permission query list untuk user selain Administrator ({user})"
            )));
        }
    };
    let mut stmt = Query::select();
    stmt.from(Alias::new(crate::table_name(q.doctype)));
    let mut e = Engine {
        q,
        permitted,
        field_aliases: Vec::new(),
        stmt,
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
        e.stmt.limit(q.limit.unsigned_abs());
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
            e.stmt.limit(i64::MAX.unsigned_abs());
        }
        e.stmt.offset(q.offset.unsigned_abs());
    }
    if q.distinct {
        e.stmt.distinct();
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
    Ok(SelectQuery {
        stmt: e.stmt,
        selects_own_name,
    })
}

impl Engine<'_> {
    fn filter_ctx(&self) -> FilterCtx<'_> {
        FilterCtx {
            doctype: self.q.doctype,
            meta: self.q.meta,
            mode: self.q.mode,
            permitted: self.permitted.as_ref(),
        }
    }

    /// `apply_fields(fields)`: hasilnya `_selects_own_name`.
    fn apply_fields(&mut self) -> QueryResult<bool> {
        let parsed = fields::parse_fields(self.q.fields, self.q.doctype, self.q.meta)?;
        for f in &parsed {
            if let SelectItem::Column { alias: Some(a), .. } = f {
                self.field_aliases.push(a.clone());
            }
        }
        let mut items = Vec::new();
        for f in parsed {
            match (&self.permitted, &f) {
                (Some(_), SelectItem::Star) => {
                    // STUB S-QUERY-01: `*` dengan permission diekspansi dari `set` Python (urutan acak).
                    return Err(QueryError::unsupported("fields * dengan permission"));
                }
                (Some(p), SelectItem::Column { name, .. }) => {
                    // `apply_field_permissions`: field yang tidak diizinkan dibuang diam-diam.
                    if OPTIONAL_FIELDS.contains(&name.as_str()) || p.fields.contains(name) {
                        items.push(f);
                    }
                }
                (None, SelectItem::Column { name, .. }) => {
                    if !perm::is_known_column(self.q.meta, name) {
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
                    self.stmt.column(Asterisk);
                }
                SelectItem::Column { name, alias } => {
                    selects_own_name |= name == "name";
                    let col = Expr::col(Alias::new(name));
                    match alias {
                        Some(a) => self.stmt.expr_as(col, Alias::new(a)),
                        None => self.stmt.expr(col),
                    };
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
        for c in and {
            self.stmt.cond_where(c);
        }
        if !ors.is_empty() {
            let any = ors.into_iter().fold(Condition::any(), Condition::add);
            self.stmt.cond_where(any);
        }
        Ok(())
    }

    /// Kolom klausa ORDER BY/GROUP BY: alias tanpa cek, kolom dicek seperti filter.
    fn clause_expr(&self, field_name: &str, clause: &str) -> QueryResult<Expr> {
        match fields::parse_clause_field(
            field_name,
            clause,
            self.q.doctype,
            self.q.meta,
            &self.field_aliases,
        )? {
            ClauseField::Alias(a) => Ok(Expr::col(Alias::new(a))),
            ClauseField::Column(c) => {
                match &self.permitted {
                    Some(p) => perm::check_filter_field(self.q.meta, self.q.doctype, p, &c)?,
                    None if perm::is_known_column(self.q.meta, &c) => {}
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
                Ok(Expr::col(Alias::new(c)))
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
        self.stmt.add_group_by(exprs);
        Ok(())
    }

    fn direction(&self, dir: Option<&str>) -> Order {
        match self.q.mode {
            QueryMode::Compat if dir == Some("desc") => Order::Desc,
            QueryMode::Compat => Order::Asc,
            QueryMode::Qb if dir == Some("asc") => Order::Asc,
            QueryMode::Qb => Order::Desc,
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
        for (e, order) in parsed {
            self.stmt.order_by_expr(e, order);
        }
        Ok(())
    }

    /// `_apply_default_order_by()`: `get_doctype_sort_info` (CORE_DOCTYPES -> `creation DESC`).
    fn apply_default_order_by(&mut self) -> QueryResult<()> {
        let (sort_field, sort_order) = if super::is_query_core_doctype(self.q.doctype) {
            ("creation".to_owned(), "DESC".to_owned())
        } else {
            (
                self.q
                    .meta
                    .get_str("sort_field")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("creation")
                    .to_owned(),
                self.q
                    .meta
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
            self.stmt.order_by_expr(Expr::col(Alias::new(f)), dir);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::perm::tests::kt_simple;
    use super::*;
    use karat_core::Value as V;
    use serde_json::json;

    fn args<'a>(meta: &'a DocMeta, fields: &'a Json) -> GetQuery<'a> {
        GetQuery {
            doctype: "KT Simple",
            meta,
            fields,
            filters: None,
            or_filters: None,
            order_by: None,
            group_by: None,
            limit: 0,
            offset: 0,
            distinct: false,
            access: Access::User("Administrator"),
            mode: QueryMode::Compat,
            parent_doctype: None,
        }
    }

    fn sql(q: &GetQuery) -> (String, Vec<V>) {
        get_query(q).unwrap().build().unwrap()
    }

    #[test]
    fn query_har_list_view() {
        let m = kt_simple();
        let f = json!([
            "`tabKT Simple`.`name`",
            "`tabKT Simple`.`owner`",
            "`tabKT Simple`.`_assign`",
            "`tabKT Simple`.`title`",
            "`tabKT Simple`.`secret_note`"
        ]);
        let o = json!("`tabKT Simple`.`creation` desc");
        let mut q = args(&m, &f);
        q.order_by = Some(&o);
        q.limit = 20;
        let built = get_query(&q).unwrap();
        assert!(built.selects_own_name);
        assert_eq!(
            built.build().unwrap(),
            (
                "SELECT `name`, `owner`, `_assign`, `title`, `secret_note` FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT ?".into(),
                vec![V::Int(20)]
            )
        );
    }

    #[test]
    fn urutan_default_dan_kosong() {
        let m = kt_simple();
        let f = json!(["name"]);
        let q = args(&m, &f);
        assert_eq!(
            sql(&q).0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `creation` DESC"
        );
        let empty = json!("");
        let mut q = args(&m, &f);
        q.order_by = Some(&empty);
        assert_eq!(sql(&q).0, "SELECT `name` FROM `tabKT Simple`");
        let o = json!("title, qty desc");
        q.order_by = Some(&o);
        assert_eq!(
            sql(&q).0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `title` ASC, `qty` DESC"
        );
        q.mode = QueryMode::Qb;
        assert_eq!(
            sql(&q).0,
            "SELECT `name` FROM `tabKT Simple` ORDER BY `title` DESC, `qty` DESC"
        );
    }

    #[test]
    fn limit_offset_distinct_group() {
        let m = kt_simple();
        let f = json!(["status"]);
        let empty = json!("");
        let g = json!("`tabKT Simple`.`status`");
        let mut q = args(&m, &f);
        q.order_by = Some(&empty);
        q.offset = 3;
        assert_eq!(
            sql(&q),
            (
                "SELECT `status` FROM `tabKT Simple` LIMIT ? OFFSET ?".into(),
                vec![V::Int(i64::MAX), V::Int(3)]
            )
        );
        q.limit = 2;
        q.offset = 2;
        q.distinct = true;
        q.group_by = Some(&g);
        let built = get_query(&q).unwrap();
        assert!(!built.selects_own_name);
        assert_eq!(
            built.build().unwrap().0,
            "SELECT DISTINCT `status` FROM `tabKT Simple` GROUP BY `status` LIMIT ? OFFSET ?"
        );
        q.limit = -1;
        assert!(matches!(
            get_query(&q),
            Err(QueryError::Throw { exc: ExcType::TypeError, message, .. })
                if message == "Limit must be a non-negative integer"
        ));
    }

    #[test]
    fn field_tanpa_izin_dibuang_dan_kosong_jadi_name() {
        let mut m = kt_simple();
        m.permissions.retain(|p| p.get_int("permlevel") == 0);
        let f = json!(["secret_note", "doctype"]);
        let empty = json!("");
        let mut q = args(&m, &f);
        q.order_by = Some(&empty);
        assert_eq!(sql(&q).0, "SELECT `name` FROM `tabKT Simple`");
    }

    #[test]
    fn order_by_tanpa_izin_403() {
        let m = kt_simple();
        let f = json!(["name"]);
        let o = json!("nope asc");
        let mut q = args(&m, &f);
        q.order_by = Some(&o);
        assert!(matches!(
            get_query(&q),
            Err(QueryError::Throw { exc: ExcType::PermissionError, message, .. })
                if message == "You do not have permission to access field: <strong>KT Simple.nope</strong>"
        ));
    }

    #[test]
    fn get_all_tanpa_permission() {
        let m = kt_simple();
        let f = json!(["name", "title"]);
        let filters = json!({"name": ["in", ["a", "b"]]});
        let mut q = args(&m, &f);
        q.access = Access::Ignore;
        q.filters = Some(&filters);
        assert_eq!(
            sql(&q).0,
            "SELECT `name`, `title` FROM `tabKT Simple` WHERE `name` IN (?, ?) ORDER BY `creation` DESC"
        );
        let bad = json!(["nope"]);
        let q2 = GetQuery { fields: &bad, ..q };
        assert!(matches!(get_query(&q2), Err(QueryError::UnknownColumn(..))));
    }

    #[test]
    fn user_lain_d4() {
        let m = kt_simple();
        let f = json!(["name"]);
        let mut q = args(&m, &f);
        q.access = Access::User("user_limited@example.com");
        assert!(matches!(get_query(&q), Err(QueryError::Unsupported(_))));
    }

    /// QRY-2: child table dengan `parent_doctype` truthy dan permission diterapkan dijawab D-4 (upstream memakai
    /// permission parent dan menambah `child_table_fields`; dulu field child dibuang diam-diam). Tanpa
    /// permission, atau `parent_doctype` falsy, atau DocType bukan child table, argumen ini diabaikan upstream.
    #[test]
    fn child_dengan_parent_doctype_d4() {
        let mut child = kt_simple();
        child.set_attr("istable", V::Int(1));
        let f = json!(["name", "title"]);
        let parent = json!("Navbar Settings");
        let mut q = args(&child, &f);
        q.parent_doctype = Some(&parent);
        assert!(
            matches!(get_query(&q), Err(QueryError::Unsupported(m)) if m.contains("parent_doctype"))
        );
        let empty = json!("");
        q.parent_doctype = Some(&empty);
        assert!(get_query(&q).is_ok());
        q.parent_doctype = Some(&parent);
        q.access = Access::Ignore;
        assert!(get_query(&q).is_ok());
        let m = kt_simple();
        let mut q = args(&m, &f);
        q.parent_doctype = Some(&parent);
        assert!(get_query(&q).is_ok());
    }

    #[test]
    fn count_subquery() {
        let m = kt_simple();
        let f = json!(["`tabKT Simple`.name"]);
        let filters = json!([["name", "like", "kt-simple-seed-%"]]);
        let empty = json!(null);
        let mut q = args(&m, &f);
        q.filters = Some(&filters);
        q.order_by = Some(&empty);
        q.limit = 1001;
        let built = get_query(&q).unwrap();
        let (s, v) = qb::build(&built.count_statement()).unwrap();
        assert_eq!(
            s,
            "SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE ? LIMIT ?) AS `sq0`"
        );
        assert_eq!(v, vec![V::from("kt-simple-seed-%"), V::Int(1001)]);
    }
}
