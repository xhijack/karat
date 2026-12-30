//! Intermediate representation of a SELECT query (the counterpart of the pypika subset that `database/query.py:Engine`
//! uses), docs/m2/query.md 7.1 (FR-DB-1, FR-DB-4).
//!
//! The query engine first builds [`Term`]/[`Criterion`]/[`Join`], then derives two things from it:
//!
//! - the `sea-query` statement to run (D-6), with pypika's namespace rules
//!   (`QueryBuilder.get_sql`): a column is written `` `table`.`column` `` only if the query has a join or refers to a
//!   table outside FROM/JOIN (`_foreign_table`); a column of an aliased table always has a namespace (`Field.get_sql`);
//! - the list of column references per clause for the FR-DB-4 column allowlist (`mysqldb::check_columns`, M2-D8).

use super::flat;
use karat_core::limits::QUERY_CRITERIA_DEPTH;
use sea_query::{
    Alias, Asterisk, BinOper, Condition, Expr, ExprTrait, Func, LikeExpr, Query, SelectStatement,
};

/// Table in a query: `tab<doctype>`, or the alias of a link join (`tab_<DT>_<n>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableRef {
    pub doctype: String,
    pub alias: Option<String>,
}

impl TableRef {
    /// `frappe.qb.DocType(doctype)`.
    pub fn doctype(doctype: &str) -> Self {
        Self {
            doctype: doctype.to_owned(),
            alias: None,
        }
    }

    /// `frappe.qb.DocType(doctype).as_(alias)`.
    pub fn aliased(doctype: &str, alias: &str) -> Self {
        Self {
            doctype: doctype.to_owned(),
            alias: Some(alias.to_owned()),
        }
    }

    /// Table name in SQL (`Table.get_table_name`): the alias or `tab<doctype>`.
    pub fn sql_name(&self) -> String {
        self.alias
            .clone()
            .unwrap_or_else(|| crate::table_name(&self.doctype))
    }
}

/// Column reference. `table` None = `Field(name)` without a table (field/function alias in ORDER BY/GROUP BY).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub table: Option<TableRef>,
    pub name: String,
}

/// Arithmetic operator (`pypika.enums.Arithmetic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl ArithOp {
    /// `Arithmetic.value`.
    pub fn symbol(self) -> &'static str {
        match self {
            ArithOp::Add => "+",
            ArithOp::Sub => "-",
            ArithOp::Mul => "*",
            ArithOp::Div => "/",
        }
    }

    fn is_add_order(self) -> bool {
        matches!(self, ArithOp::Add | ArithOp::Sub)
    }

    /// `ArithmeticExpression.left_needs_parens(curr_op, left_op)` (pypika `terms.py`).
    pub fn left_needs_parens(self, left: Option<ArithOp>) -> bool {
        match left {
            None => false,
            Some(_) if self.is_add_order() => false,
            Some(l) => l.is_add_order(),
        }
    }

    /// `ArithmeticExpression.right_needs_parens(curr_op, right_op)`.
    pub fn right_needs_parens(self, right: Option<ArithOp>) -> bool {
        match right {
            None => false,
            Some(_) if self == ArithOp::Add => false,
            Some(_) if self == ArithOp::Div => true,
            Some(r) => r.is_add_order(),
        }
    }
}

/// Expression (`pypika.terms.Term`).
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Col(Column),
    /// `*` or `` `table`.* ``.
    Star(Option<TableRef>),
    /// Bind value.
    Val(sea_query::Value),
    /// SQL function `NAME(arg, ...)` (the name comes from `FUNCTION_MAPPING`, not from client input).
    Func {
        name: &'static str,
        args: Vec<Term>,
    },
    Arith {
        op: ArithOp,
        l: Box<Term>,
        r: Box<Term>,
    },
    /// SQL literal that the engine forms from a typed value, not client text (D-6): Python numbers (`str(1.5)`,
    /// `1e+20`), `true`/`false`, `null`, and the `EXTRACT` unit already validated with `^\w+$`. pypika writes
    /// numbers as they are (`ParameterizedValueWrapper` only binds str), so the MariaDB result type (DECIMAL for
    /// `1.5`) is the same as in the oracle.
    Lit(String),
}

impl Term {
    /// Column of table `t`.
    pub fn col(t: &TableRef, name: &str) -> Self {
        Term::Col(Column {
            table: Some(t.clone()),
            name: name.to_owned(),
        })
    }

    /// `Field(name)` without a table.
    pub fn bare(name: &str) -> Self {
        Term::Col(Column {
            table: None,
            name: name.to_owned(),
        })
    }

    pub fn val(v: impl Into<sea_query::Value>) -> Self {
        Term::Val(v.into())
    }

    /// `getattr(side, "operator", None)`: the top-level arithmetic operator.
    pub fn arith_op(&self) -> Option<ArithOp> {
        match self {
            Term::Arith { op, .. } => Some(*op),
            _ => None,
        }
    }

    /// `IFNULL(term, fallback)` (`functions.IfNull`).
    pub fn if_null(self, fallback: Term) -> Self {
        Term::Func {
            name: "IFNULL",
            args: vec![self, fallback],
        }
    }

    pub fn eq(self, r: Term) -> Criterion {
        Criterion::cmp(self, CmpOp::Eq, r)
    }

    pub fn ne(self, r: Term) -> Criterion {
        Criterion::cmp(self, CmpOp::Ne, r)
    }

    pub fn is_null(self) -> Criterion {
        Criterion::Null {
            l: self,
            negated: false,
        }
    }

    pub fn is_not_null(self) -> Criterion {
        Criterion::Null {
            l: self,
            negated: true,
        }
    }

    /// Column references in order of appearance (left to right).
    pub fn columns<'a>(&'a self, out: &mut Vec<&'a Column>) {
        match self {
            Term::Col(c) => out.push(c),
            Term::Star(_) | Term::Val(_) | Term::Lit(_) => {}
            Term::Func { args, .. } => args.iter().for_each(|a| a.columns(out)),
            Term::Arith { l, r, .. } => {
                l.columns(out);
                r.columns(out);
            }
        }
    }

    /// Functions or arithmetic nested more than `n` levels deep.
    fn deeper_than(&self, n: usize) -> bool {
        match self {
            Term::Func { args, .. } => n == 0 || args.iter().any(|a| a.deeper_than(n - 1)),
            Term::Arith { l, r, .. } => n == 0 || l.deeper_than(n - 1) || r.deeper_than(n - 1),
            _ => false,
        }
    }

    /// Referenced tables (columns and `table.*`).
    fn tables<'a>(&'a self, out: &mut Vec<&'a TableRef>) {
        match self {
            Term::Star(Some(t)) => out.push(t),
            Term::Star(None) | Term::Val(_) | Term::Lit(_) => {}
            Term::Col(c) => out.extend(c.table.as_ref()),
            Term::Func { args, .. } => args.iter().for_each(|a| a.tables(out)),
            Term::Arith { l, r, .. } => {
                l.tables(out);
                r.tables(out);
            }
        }
    }
}

/// Comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

/// Condition (`pypika.terms.Criterion`).
#[derive(Debug, Clone, PartialEq)]
pub enum Criterion {
    Cmp {
        l: Term,
        op: CmpOp,
        r: Term,
    },
    In {
        l: Term,
        values: Vec<Term>,
        negated: bool,
    },
    Like {
        l: Term,
        pattern: Term,
        negated: bool,
        /// `EscapedLikeCriterion` (`... ESCAPE '!'`).
        escape: Option<char>,
    },
    Between {
        l: Term,
        lo: Term,
        hi: Term,
    },
    Null {
        l: Term,
        negated: bool,
    },
    /// `Criterion.all(...)` / `a & b`.
    All(Vec<Criterion>),
    /// `Criterion.any(...)` / `a | b`.
    Any(Vec<Criterion>),
    /// `term.isin(SELECT name FROM tab<doctype> WHERE cond)` (permission condition of an aliased table).
    InSelect {
        l: Term,
        doctype: String,
        cond: Box<Criterion>,
    },
    /// Trusted Rust hook condition (D-6: static text + binds). Not checked by the allowlist.
    Raw(Condition),
    /// Expression as a condition (`query.where(term)`): the arithmetic filter `qty + 1` (`database/operator_map.py`
    /// `OPERATOR_MAP["+"]` = `operator.add`), true if its result is not 0.
    Expr(Term),
    /// pypika's `BasicCriterion(Matching.regex/ilike)` (`operator_map.py:func_regex`, `ilike`): MariaDB does not know
    /// `REGEX`/`ILIKE`, so the query is rejected with 1064 like the oracle (message text: DEV-23).
    Matching {
        l: Term,
        op: &'static str,
        r: Term,
    },
    /// Python list/dict values that pypika writes as they are (`` `qty`=[1,2] ``, `` IN ([1,2],3) ``): invalid SQL,
    /// which MariaDB rejects with 1064 (message text: DEV-23). `template` only holds static punctuation and keywords
    /// and `?`; `?` in first position = `l`, the rest are `values` in order (D-6: no client text in the SQL).
    Malformed {
        l: Term,
        template: String,
        values: Vec<Term>,
    },
}

impl Criterion {
    pub fn cmp(l: Term, op: CmpOp, r: Term) -> Self {
        Criterion::Cmp { l, op, r }
    }

    /// Column references in order of appearance (left to right; [`Criterion::Raw`] and subquery contents are skipped).
    pub fn columns<'a>(&'a self, out: &mut Vec<&'a Column>) {
        match self {
            Criterion::Cmp { l, r, .. } => {
                l.columns(out);
                r.columns(out);
            }
            Criterion::In { l, values, .. } => {
                l.columns(out);
                values.iter().for_each(|v| v.columns(out));
            }
            Criterion::Like { l, pattern, .. } => {
                l.columns(out);
                pattern.columns(out);
            }
            Criterion::Between { l, lo, hi } => {
                l.columns(out);
                lo.columns(out);
                hi.columns(out);
            }
            Criterion::Null { l, .. } | Criterion::InSelect { l, .. } | Criterion::Expr(l) => {
                l.columns(out)
            }
            Criterion::All(v) | Criterion::Any(v) => v.iter().for_each(|c| c.columns(out)),
            Criterion::Raw(_) => {}
            Criterion::Matching { l, r, .. } => {
                l.columns(out);
                r.columns(out);
            }
            Criterion::Malformed { l, values, .. } => {
                l.columns(out);
                values.iter().for_each(|v| v.columns(out));
            }
        }
    }

    /// Depth of the binary tree that the SQL writer builds: one condition is 1, each `AND`/`OR` connection adds one on
    /// top of its deepest side (pypika's `Criterion.all`/`any` and sea-query's `From<Condition> for Expr` both
    /// fold from the left).
    pub(crate) fn depth(&self) -> usize {
        match self {
            Criterion::All(v) | Criterion::Any(v) => folded_depth(v),
            Criterion::InSelect { cond, .. } => 1 + cond.depth(),
            _ => 1,
        }
    }

    /// Referenced tables, see [`Term::tables`].
    pub(crate) fn tables<'a>(&'a self, out: &mut Vec<&'a TableRef>) {
        match self {
            Criterion::Cmp { l, r, .. } => {
                l.tables(out);
                r.tables(out);
            }
            Criterion::In { l, values, .. } => {
                l.tables(out);
                values.iter().for_each(|v| v.tables(out));
            }
            Criterion::Like { l, pattern, .. } => {
                l.tables(out);
                pattern.tables(out);
            }
            Criterion::Between { l, lo, hi } => {
                l.tables(out);
                lo.tables(out);
                hi.tables(out);
            }
            Criterion::Null { l, .. } | Criterion::InSelect { l, .. } | Criterion::Expr(l) => {
                l.tables(out)
            }
            Criterion::All(v) | Criterion::Any(v) => v.iter().for_each(|c| c.tables(out)),
            Criterion::Raw(_) => {}
            Criterion::Matching { l, r, .. } => {
                l.tables(out);
                r.tables(out);
            }
            Criterion::Malformed { l, values, .. } => {
                l.tables(out);
                values.iter().for_each(|v| v.tables(out));
            }
        }
    }
}

/// Depth of the left fold of `v` (see [`Criterion::depth`]).
fn folded_depth(v: &[Criterion]) -> usize {
    let mut depth = 0;
    for c in v {
        depth = join_depth(depth, c.depth());
    }
    depth
}

/// Depth after a condition of depth `next` is joined to a group of depth `acc` (0 = no condition yet).
pub(crate) fn join_depth(acc: usize, next: usize) -> usize {
    if acc == 0 { next } else { acc.max(next) + 1 }
}

/// Kind of join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    /// `LEFT JOIN` (field child/link).
    Left,
    /// `JOIN` (the parent table for child permissions, `add_permission_conditions`).
    Inner,
}

/// One join (`query.left_join(table).on(...)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Join {
    pub kind: JoinKind,
    pub table: TableRef,
    pub on: Criterion,
}

/// One SELECT item.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub term: Term,
    pub alias: Option<String>,
}

/// ORDER BY direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Asc,
    Desc,
}

/// SELECT query as an AST.
#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    pub from: TableRef,
    pub select: Vec<Selected>,
    pub joins: Vec<Join>,
    /// `WHERE` (joined with AND).
    pub wheres: Vec<Criterion>,
    pub group_by: Vec<Term>,
    pub order_by: Vec<(Term, Dir)>,
    pub distinct: bool,
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

impl Select {
    pub fn new(doctype: &str) -> Self {
        Self {
            from: TableRef::doctype(doctype),
            select: Vec::new(),
            joins: Vec::new(),
            wheres: Vec::new(),
            group_by: Vec::new(),
            order_by: Vec::new(),
            distinct: false,
            limit: None,
            offset: None,
        }
    }

    /// Last depth guard (K-M6-36): the whole `WHERE` as one tree and the `ON` of each join, including conditions
    /// that `apply_filters` does not form (permissions). `RecursionError` above [`QUERY_CRITERIA_DEPTH`].
    pub(crate) fn check_depth(&self) -> super::QueryResult<()> {
        let on = self.joins.iter().map(|j| j.on.depth()).max().unwrap_or(0);
        if on.max(folded_depth(&self.wheres)) > QUERY_CRITERIA_DEPTH {
            return Err(super::bounds::too_deep());
        }
        Ok(())
    }

    /// `query.is_joined(table)`.
    pub fn is_joined(&self, table: &TableRef) -> bool {
        self.joins.iter().any(|j| &j.table == table)
    }

    /// Tables in FROM and JOIN.
    pub fn known_tables(&self) -> Vec<&TableRef> {
        std::iter::once(&self.from)
            .chain(self.joins.iter().map(|j| &j.table))
            .collect()
    }

    /// pypika's `with_namespace`: there is a join, or a reference to a table outside FROM/JOIN.
    pub fn with_namespace(&self) -> bool {
        if !self.joins.is_empty() {
            return true;
        }
        // `_foreign_table` is only set by `QueryBuilder.where` (`_validate_table`); `select`, `groupby`, and `orderby`
        // do not check it, so a column of a foreign table there is written without a namespace (observed in the oracle:
        // `group_by="`tabUser`.`name`"` -> `GROUP BY `name``).
        let mut refs = Vec::new();
        for w in &self.wheres {
            w.tables(&mut refs);
        }
        refs.iter().any(|t| **t != self.from)
    }

    /// Statement `sea-query`.
    pub fn statement(&self) -> SelectStatement {
        let r = Render {
            ns: self.with_namespace(),
        };
        let mut stmt = Query::select();
        match &self.from.alias {
            Some(a) => stmt.from_as(
                Alias::new(crate::table_name(&self.from.doctype)),
                Alias::new(a),
            ),
            None => stmt.from(Alias::new(self.from.sql_name())),
        };
        for s in &self.select {
            let e = r.term(&s.term);
            match &s.alias {
                Some(a) => stmt.expr_as(e, Alias::new(a)),
                None => stmt.expr(e),
            };
        }
        for j in &self.joins {
            let on = r.cond(&j.on);
            let table = Alias::new(crate::table_name(&j.table.doctype));
            let kind = match j.kind {
                JoinKind::Left => sea_query::JoinType::LeftJoin,
                JoinKind::Inner => sea_query::JoinType::Join,
            };
            match &j.table.alias {
                Some(a) => stmt.join_as(kind, table, Alias::new(a), on),
                None => stmt.join(kind, table, on),
            };
        }
        for c in r.wheres(&self.wheres) {
            stmt.cond_where(c);
        }
        if !self.group_by.is_empty() {
            stmt.add_group_by(self.group_by.iter().map(|g| r.term(g)));
        }
        for (t, d) in &self.order_by {
            let order = match d {
                Dir::Asc => sea_query::Order::Asc,
                Dir::Desc => sea_query::Order::Desc,
            };
            stmt.order_by_expr(r.term(t), order);
        }
        if self.distinct {
            stmt.distinct();
        }
        if let Some(l) = self.limit {
            stmt.limit(l);
        }
        if let Some(o) = self.offset {
            stmt.offset(o);
        }
        stmt
    }
}

/// Renderer from the AST to `sea-query`.
pub(crate) struct Render {
    /// `with_namespace`.
    pub ns: bool,
}

impl Render {
    pub fn term(&self, t: &Term) -> Expr {
        if t.deeper_than(flat::TREE_DEPTH) {
            return self.flat_term(t);
        }
        match t {
            Term::Col(c) => match &c.table {
                Some(tbl) if self.ns || tbl.alias.is_some() => {
                    Expr::col((Alias::new(tbl.sql_name()), Alias::new(&c.name)))
                }
                _ => Expr::col(Alias::new(&c.name)),
            },
            Term::Star(Some(tbl)) if self.ns => Expr::col((Alias::new(tbl.sql_name()), Asterisk)),
            Term::Star(_) => Expr::col(Asterisk),
            Term::Val(v) => Expr::val(v.clone()),
            Term::Lit(text) => Expr::cust(text.clone()),
            Term::Func { name, args } => {
                if let ("EXTRACT", [Term::Lit(unit), field]) = (*name, args.as_slice()) {
                    // `pypika.functions.Extract`: `EXTRACT(<unit> FROM <field>)`; the unit is already `^\w+$`.
                    return Expr::cust_with_expr(
                        format!("EXTRACT({unit} FROM ?)"),
                        self.term(field),
                    );
                }
                let args: Vec<Expr> = args.iter().map(|a| self.term(a)).collect();
                if *name == "IFNULL" && args.len() == 2 {
                    let mut it = args.into_iter();
                    if let (Some(a), Some(b)) = (it.next(), it.next()) {
                        return Expr::from(Func::if_null(a, b));
                    }
                    return Expr::val(sea_query::Value::String(None));
                }
                Expr::from(Func::cust(Alias::new(*name)).args(args))
            }
            Term::Arith { op, l, r } => {
                // Parentheses exactly as `pypika.terms.ArithmeticExpression.get_sql` (the pypika text that MariaDB
                // evaluates, including the DECIMAL precision of `a*b/c` without parentheses).
                let lp = op.left_needs_parens(l.arith_op());
                let rp = op.right_needs_parens(r.arith_op());
                let template = format!(
                    "{}{}{}",
                    if lp { "(?)" } else { "?" },
                    op.symbol(),
                    if rp { "(?)" } else { "?" }
                );
                Expr::cust_with_exprs(template, [self.term(l), self.term(r)])
            }
        }
    }

    fn single(e: Expr) -> Condition {
        Condition::all().add(e)
    }

    /// Condition ready for `cond_where`/`ON`.
    pub fn cond(&self, c: &Criterion) -> Condition {
        if c.depth() > flat::TREE_DEPTH {
            Self::single(self.flat_cond(c))
        } else {
            self.tree_cond(c)
        }
    }

    /// `WHERE` (joined with AND): attached in order through `cond_where`.
    pub fn wheres(&self, wheres: &[Criterion]) -> Vec<Condition> {
        if folded_depth(wheres) > flat::TREE_DEPTH {
            vec![Self::single(self.flat_wheres(wheres))]
        } else {
            wheres.iter().map(|w| self.tree_cond(w)).collect()
        }
    }

    pub(super) fn tree_cond(&self, c: &Criterion) -> Condition {
        match c {
            Criterion::Cmp { l, op, r } => {
                let (l, r) = (self.term(l), self.term(r));
                Self::single(match op {
                    CmpOp::Eq => l.eq(r),
                    CmpOp::Ne => l.ne(r),
                    CmpOp::Lt => l.lt(r),
                    CmpOp::Gt => l.gt(r),
                    CmpOp::Le => l.lte(r),
                    CmpOp::Ge => l.gte(r),
                })
            }
            Criterion::In { l, values, negated } => {
                let l = self.term(l);
                let vals: Vec<Expr> = values.iter().map(|v| self.term(v)).collect();
                Self::single(if *negated {
                    l.is_not_in(vals)
                } else {
                    l.is_in(vals)
                })
            }
            Criterion::Like {
                l,
                pattern,
                negated,
                escape,
            } => {
                let l = self.term(l);
                let e = match (pattern, escape) {
                    (Term::Val(sea_query::Value::String(Some(p))), Some(ch)) => {
                        let like = LikeExpr::new(p.clone()).escape(*ch);
                        if *negated {
                            l.not_like(like)
                        } else {
                            l.like(like)
                        }
                    }
                    _ => l.binary(
                        if *negated {
                            BinOper::NotLike
                        } else {
                            BinOper::Like
                        },
                        self.term(pattern),
                    ),
                };
                Self::single(e)
            }
            Criterion::Between { l, lo, hi } => {
                Self::single(self.term(l).between(self.term(lo), self.term(hi)))
            }
            Criterion::Null { l, negated } => {
                let l = self.term(l);
                Self::single(if *negated {
                    l.is_not_null()
                } else {
                    l.is_null()
                })
            }
            Criterion::All(v) => v
                .iter()
                .fold(Condition::all(), |acc, c| acc.add(self.tree_cond(c))),
            Criterion::Any(v) => v
                .iter()
                .fold(Condition::any(), |acc, c| acc.add(self.tree_cond(c))),
            Criterion::InSelect { l, doctype, cond } => {
                // Subquery `SELECT name FROM tab<doctype> WHERE ...`: a single table, no namespace.
                let inner = Render { ns: false };
                let sub = Query::select()
                    .column(Alias::new("name"))
                    .from(Alias::new(crate::table_name(doctype)))
                    .cond_where(inner.cond(cond))
                    .to_owned();
                Self::single(self.term(l).in_subquery(sub))
            }
            Criterion::Raw(c) => c.clone(),
            Criterion::Expr(t) => Self::single(self.term(t)),
            Criterion::Matching { l, op, r } => {
                Self::single(self.term(l).binary(BinOper::Custom(op), self.term(r)))
            }
            Criterion::Malformed {
                l,
                template,
                values,
            } => Self::single(Expr::cust_with_exprs(
                template.clone(),
                std::iter::once(self.term(l)).chain(values.iter().map(|v| self.term(v))),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::qb;

    #[test]
    fn namespace_only_with_join() {
        let main = TableRef::doctype("KT Simple");
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: None,
        });
        q.wheres
            .push(Term::col(&main, "status").eq(Term::val("Open")));
        assert_eq!(
            qb::build(&q.statement()).unwrap().0,
            "SELECT `name` FROM `tabKT Simple` WHERE `status` = ?"
        );
        let user = TableRef::aliased("User", "tab_User_1");
        q.joins.push(Join {
            kind: JoinKind::Left,
            table: user.clone(),
            on: Term::col(&user, "name").eq(Term::col(&main, "user")),
        });
        q.select.push(Selected {
            term: Term::col(&user, "full_name"),
            alias: Some("fn".into()),
        });
        q.order_by.push((Term::bare("fn"), Dir::Desc));
        assert_eq!(
            qb::build(&q.statement()).unwrap().0,
            "SELECT `tabKT Simple`.`name`, `tab_User_1`.`full_name` AS `fn` FROM `tabKT Simple` \
             LEFT JOIN `tabUser` AS `tab_User_1` ON `tab_User_1`.`name` = `tabKT Simple`.`user` \
             WHERE `tabKT Simple`.`status` = ? ORDER BY `fn` DESC"
        );
    }

    /// `` `tabUser`.`name` `` in a filter without a join: pypika marks `_foreign_table`, all columns get a namespace.
    #[test]
    fn foreign_table_triggers_namespace() {
        let main = TableRef::doctype("KT Simple");
        let mut q = Select::new("KT Simple");
        q.select.push(Selected {
            term: Term::col(&main, "name"),
            alias: None,
        });
        q.wheres
            .push(Term::col(&TableRef::doctype("User"), "name").eq(Term::val("x")));
        assert!(q.with_namespace());
        assert_eq!(
            qb::build(&q.statement()).unwrap().0,
            "SELECT `tabKT Simple`.`name` FROM `tabKT Simple` WHERE `tabUser`.`name` = ?"
        );
    }

    #[test]
    fn column_reference_order() {
        let main = TableRef::doctype("KT Simple");
        let c = Criterion::All(vec![
            Term::col(&main, "a")
                .if_null(Term::val(""))
                .eq(Term::val("x")),
            Criterion::Any(vec![
                Term::col(&main, "b").is_null(),
                Term::bare("c").eq(Term::col(&main, "d")),
            ]),
        ]);
        let mut cols = Vec::new();
        c.columns(&mut cols);
        let names: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d"]);
    }
}
