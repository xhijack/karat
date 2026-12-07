//! Representasi antara query SELECT (padanan subset pypika yang dipakai `database/query.py:Engine`), docs/m2/query.md
//! 7.1 (FR-DB-1, FR-DB-4).
//!
//! Mesin query membangun [`Term`]/[`Criterion`]/[`Join`] lebih dulu, lalu dua hal diturunkan darinya:
//!
//! - statement `sea-query` untuk eksekusi (D-6), dengan aturan namespace pypika
//!   (`QueryBuilder.get_sql`): kolom ditulis `` `tabel`.`kolom` `` hanya bila query punya join atau merujuk tabel
//!   di luar FROM/JOIN (`_foreign_table`); kolom tabel ber-alias selalu ber-namespace (`Field.get_sql`);
//! - daftar rujukan kolom per klausa untuk allowlist kolom FR-DB-4 (`mysqldb::check_columns`, M2-D8).

use sea_query::{
    Alias, Asterisk, BinOper, Condition, Expr, ExprTrait, Func, LikeExpr, Query, SelectStatement,
};

/// Tabel di query: `tab<doctype>`, atau alias join link (`tab_<DT>_<n>`).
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

    /// Nama tabel di SQL (`Table.get_table_name`): alias atau `tab<doctype>`.
    pub fn sql_name(&self) -> String {
        self.alias
            .clone()
            .unwrap_or_else(|| crate::table_name(&self.doctype))
    }
}

/// Rujukan kolom. `table` None = `Field(nama)` tanpa tabel (alias field/fungsi di ORDER BY/GROUP BY).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub table: Option<TableRef>,
    pub name: String,
}

/// Operator aritmetika (`pypika.enums.Arithmetic`).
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

/// Ekspresi (`pypika.terms.Term`).
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Col(Column),
    /// `*` atau `` `tabel`.* ``.
    Star(Option<TableRef>),
    /// Nilai bind.
    Val(sea_query::Value),
    /// Fungsi SQL `NAME(arg, ...)` (nama dari `FUNCTION_MAPPING`, bukan masukan klien).
    Func {
        name: &'static str,
        args: Vec<Term>,
    },
    Arith {
        op: ArithOp,
        l: Box<Term>,
        r: Box<Term>,
    },
    /// Literal SQL yang dibentuk mesin dari nilai bertipe, bukan teks klien (D-6): angka Python (`str(1.5)`,
    /// `1e+20`), `true`/`false`, `null`, dan satuan `EXTRACT` yang sudah divalidasi `^\w+$`. pypika menulis
    /// angka apa adanya (`ParameterizedValueWrapper` hanya mem-bind str), jadi tipe hasil MariaDB (DECIMAL untuk
    /// `1.5`) sama dengan oracle.
    Lit(String),
}

impl Term {
    /// Kolom tabel `t`.
    pub fn col(t: &TableRef, name: &str) -> Self {
        Term::Col(Column {
            table: Some(t.clone()),
            name: name.to_owned(),
        })
    }

    /// `Field(name)` tanpa tabel.
    pub fn bare(name: &str) -> Self {
        Term::Col(Column {
            table: None,
            name: name.to_owned(),
        })
    }

    pub fn val(v: impl Into<sea_query::Value>) -> Self {
        Term::Val(v.into())
    }

    /// `getattr(side, "operator", None)`: operator aritmetika tingkat atas.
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

    /// Rujukan kolom dalam urutan kemunculan (kiri ke kanan).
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

    /// Tabel yang dirujuk (kolom dan `tabel.*`).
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

/// Operator perbandingan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

/// Kondisi (`pypika.terms.Criterion`).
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
    /// `term.isin(SELECT name FROM tab<doctype> WHERE cond)` (kondisi permission tabel ber-alias).
    InSelect {
        l: Term,
        doctype: String,
        cond: Box<Criterion>,
    },
    /// Kondisi hook Rust tepercaya (D-6: teks statis + bind). Tidak diperiksa allowlist.
    Raw(Condition),
    /// Ekspresi sebagai kondisi (`query.where(term)`): filter aritmetika `qty + 1` (`database/operator_map.py`
    /// `OPERATOR_MAP["+"]` = `operator.add`), benar bila hasilnya bukan 0.
    Expr(Term),
    /// `BasicCriterion(Matching.regex/ilike)` pypika (`operator_map.py:func_regex`, `ilike`): `REGEX`/`ILIKE`
    /// tidak dikenal MariaDB, jadi query ditolak 1064 seperti oracle (teks pesan: DEV-23).
    Matching {
        l: Term,
        op: &'static str,
        r: Term,
    },
    /// Nilai list/dict Python yang ditulis pypika apa adanya (`` `qty`=[1,2] ``, `` IN ([1,2],3) ``): SQL tidak
    /// sah, MariaDB menolaknya 1064 (teks pesan: DEV-23). `template` hanya berisi tanda baca dan kata kunci statis
    /// serta `?`; `?` pertama = `l`, sisanya `values` berurutan (D-6: tidak ada teks klien di SQL).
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

    /// Rujukan kolom dalam urutan kemunculan (kiri ke kanan; [`Criterion::Raw`] dan isi subquery dilewati).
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

    fn tables<'a>(&'a self, out: &mut Vec<&'a TableRef>) {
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

/// Jenis join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    /// `LEFT JOIN` (field child/link).
    Left,
    /// `JOIN` (tabel parent untuk permission child, `add_permission_conditions`).
    Inner,
}

/// Satu join (`query.left_join(table).on(...)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Join {
    pub kind: JoinKind,
    pub table: TableRef,
    pub on: Criterion,
}

/// Satu item SELECT.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub term: Term,
    pub alias: Option<String>,
}

/// Arah ORDER BY.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Asc,
    Desc,
}

/// Query SELECT dalam bentuk AST.
#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    pub from: TableRef,
    pub select: Vec<Selected>,
    pub joins: Vec<Join>,
    /// `WHERE` (di-AND).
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

    /// `query.is_joined(table)`.
    pub fn is_joined(&self, table: &TableRef) -> bool {
        self.joins.iter().any(|j| &j.table == table)
    }

    /// Tabel di FROM dan JOIN.
    pub fn known_tables(&self) -> Vec<&TableRef> {
        std::iter::once(&self.from)
            .chain(self.joins.iter().map(|j| &j.table))
            .collect()
    }

    /// `with_namespace` pypika: ada join, atau ada rujukan ke tabel di luar FROM/JOIN.
    pub fn with_namespace(&self) -> bool {
        if !self.joins.is_empty() {
            return true;
        }
        // `_foreign_table` hanya diset `QueryBuilder.where` (`_validate_table`); `select`, `groupby`, dan
        // `orderby` tidak memeriksanya, jadi kolom tabel asing di sana ditulis tanpa namespace (diamati di oracle:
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
        for w in &self.wheres {
            stmt.cond_where(r.cond(w));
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

/// Renderer AST ke `sea-query`.
pub(crate) struct Render {
    /// `with_namespace`.
    pub ns: bool,
}

impl Render {
    pub fn term(&self, t: &Term) -> Expr {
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
                    // `pypika.functions.Extract`: `EXTRACT(<satuan> FROM <field>)`; satuan sudah `^\w+$`.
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
                // Kurung persis `pypika.terms.ArithmeticExpression.get_sql` (teks pypika yang dievaluasi
                // MariaDB, termasuk presisi DECIMAL `a*b/c` tanpa kurung).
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

    pub fn cond(&self, c: &Criterion) -> Condition {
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
                .fold(Condition::all(), |acc, c| acc.add(self.cond(c))),
            Criterion::Any(v) => v
                .iter()
                .fold(Condition::any(), |acc, c| acc.add(self.cond(c))),
            Criterion::InSelect { l, doctype, cond } => {
                // Subquery `SELECT name FROM tab<doctype> WHERE ...`: tabel tunggal, tanpa namespace.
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
    fn namespace_hanya_bila_ada_join() {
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

    /// `` `tabUser`.`name` `` di filter tanpa join: pypika menandai `_foreign_table`, semua kolom ber-namespace.
    #[test]
    fn tabel_asing_memicu_namespace() {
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
    fn urutan_rujukan_kolom() {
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
