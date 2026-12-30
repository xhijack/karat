//! The [`karat_core::limits`] thresholds in the query engine. Deep cases run in a separate test process with a limited
//! stack: without the guard the stack runs out and that process dies, not the whole test run.

#![allow(clippy::unwrap_used)]

use super::super::ast::{ArithOp, CmpOp, Criterion, Render, Select, TableRef, Term};
use super::super::engine::{Access, GetQuery, get_query};
use super::super::testenv::{TestEnv, isolated};
use super::super::{QueryError, QueryMode};
use super::Parts;
use indexmap::IndexMap;
use karat_core::limits::{QUERY_CRITERIA_DEPTH, QUERY_EXPR_DEPTH, QUERY_PARTS};
use karat_core::{DocMeta, ExcType, FrappeError, MetaRow, Value as V};
use sea_query::{Condition, Expr, ExprTrait, Query};
use serde_json::{Value as Json, json};

/// The whole path (parse, criteria, render, sea-query, `Drop`) at the depth limit fits in a quarter of the runtime
/// thread stack (8 MiB, K-M6-31), even in a debug build.
const STACK: usize = 2 * 1024 * 1024;

fn meta() -> DocMeta {
    let mut m = DocMeta::new("KT Simple");
    for (f, ft) in [
        ("title", "Data"),
        ("qty", "Int"),
        ("status", "Data"),
        ("items", "Table"),
    ] {
        let mut v = IndexMap::new();
        v.insert("fieldname".to_owned(), V::from(f));
        v.insert("fieldtype".to_owned(), V::from(ft));
        v.insert("permlevel".to_owned(), V::Int(0));
        v.insert("options".to_owned(), V::from("KT Child"));
        m.fields.push(MetaRow::new("DocField", v));
    }
    m
}

/// SQL and bind count of one query on `KT Simple`, or its error.
fn build(
    fields: &Json,
    filters: Option<&Json>,
    or_filters: Option<&Json>,
) -> Result<(String, usize), FrappeError> {
    build_with(fields, filters, or_filters, None, None)
}

fn build_with(
    fields: &Json,
    filters: Option<&Json>,
    or_filters: Option<&Json>,
    order_by: Option<&Json>,
    group_by: Option<&Json>,
) -> Result<(String, usize), FrappeError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    rt.block_on(async {
        let mut child = DocMeta::new("KT Child");
        child.set_attr("istable", V::Int(1));
        let mut env = TestEnv::new(vec![meta(), child]);
        let empty = json!("");
        let mut q = GetQuery::new("KT Simple", fields);
        q.order_by = Some(order_by.unwrap_or(&empty));
        q.group_by = group_by;
        q.mode = QueryMode::Qb;
        q.access = Access::Perm;
        q.filters = filters;
        q.or_filters = or_filters;
        let built = get_query(&q, &mut env).await?;
        let (sql, params) = built.build().map_err(QueryError::from)?;
        Ok((sql, params.len()))
    })
}

fn filters(f: Json) -> Result<(String, usize), FrappeError> {
    build(&json!(["name"]), Some(&f), None)
}

fn cond() -> Json {
    json!(["name", "=", "x"])
}

fn flat(n: usize) -> Json {
    Json::Array(vec![cond(); n])
}

/// `[c, op, c, op, ...]` with `n` conditions.
fn chain(n: usize, ops: &[&str]) -> Json {
    let mut v = vec![cond()];
    for i in 1..n {
        v.push(json!(ops[i % ops.len()]));
        v.push(cond());
    }
    Json::Array(v)
}

/// `[[[c, op, c], op, c], ...]`, `n` operators deep.
fn nested(n: usize, ops: &[&str]) -> Json {
    let mut v = cond();
    for i in 0..n {
        v = json!([v, ops[i % ops.len()], cond()]);
    }
    v
}

/// Nesting on the right side: `[c, op, [c, op, [...]]]`.
fn nested_right(n: usize, ops: &[&str]) -> Json {
    let mut v = cond();
    for i in 0..n {
        v = json!([cond(), ops[i % ops.len()], v]);
    }
    v
}

#[track_caller]
fn recursion_error(r: Result<(String, usize), FrappeError>) {
    let e = r.unwrap_err();
    assert_eq!(e.exc, ExcType::RecursionError, "{}", e.message);
    assert_eq!(e.message, "maximum recursion depth exceeded");
    assert_eq!(e.http_status_code(), 500);
}

#[track_caller]
fn too_large(r: Result<(String, usize), FrappeError>) {
    let e = r.unwrap_err();
    assert_eq!(e.exc, ExcType::ValidationError, "{}", e.message);
    assert_eq!(e.http_status_code(), 417);
    assert!(e.message.contains("65535"), "{}", e.message);
}

const HEAD: &str = "SELECT `name` FROM `tabKT Simple` WHERE ";

#[test]
fn flat_filters() {
    isolated("query::bounds::tests::flat_filters", STACK, || {
        let n = QUERY_CRITERIA_DEPTH;
        let (sql, binds) = filters(flat(n)).unwrap();
        assert_eq!(
            sql,
            format!("{HEAD}{}", vec!["`name` = ?"; n].join(" AND "))
        );
        assert_eq!(binds, n);
        recursion_error(filters(flat(n + 1)));
        recursion_error(filters(flat(200_000)));
        let ors = flat(n);
        let (sql, _) = build(&json!(["name"]), None, Some(&ors)).unwrap();
        assert_eq!(sql, format!("{HEAD}{}", vec!["`name` = ?"; n].join(" OR ")));
        recursion_error(build(&json!(["name"]), None, Some(&flat(n + 1))));
        // `filters` and `or_filters` in one tree: `a AND ... AND (b OR ...)`.
        recursion_error(build(&json!(["name"]), Some(&flat(10)), Some(&ors)));
    });
}

#[test]
fn and_or_chains() {
    isolated("query::bounds::tests::and_or_chains", STACK, || {
        let n = QUERY_CRITERIA_DEPTH;
        let (sql, _) = filters(chain(n, &["and"])).unwrap();
        assert_eq!(
            sql,
            format!("{HEAD}{}", vec!["`name` = ?"; n].join(" AND "))
        );
        recursion_error(filters(chain(n + 1, &["and"])));
        assert_eq!(filters(chain(n, &["and", "or"])).unwrap().1, n);
        recursion_error(filters(chain(n + 1, &["and", "or"])));
        recursion_error(filters(chain(100_000, &["or"])));
        // An operator error at the end of a long list is not preceded by a tree as deep as the list.
        let mut bad = chain(100_000, &["and"]);
        bad.as_array_mut().unwrap().push(json!("and"));
        recursion_error(filters(bad));
    });
}

#[test]
fn nested_filters() {
    isolated("query::bounds::tests::nested_filters", STACK, || {
        let n = QUERY_CRITERIA_DEPTH;
        for make in [nested, nested_right] {
            assert_eq!(filters(make(n - 1, &["and", "or"])).unwrap().1, n);
            recursion_error(filters(make(n, &["and", "or"])));
        }
        // A level without a second operand: the shape error, not the depth error.
        let mut v = cond();
        for _ in 0..1_000 {
            v = json!([v, "and"]);
        }
        let e = filters(v).unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert!(
            e.message
                .ends_with("Filter condition missing after operator: and")
        );
    });
}

/// Wide but not deep is still served like upstream (40,000 conditions measured in OE).
#[test]
fn width_not_limited_by_depth() {
    isolated(
        "query::bounds::tests::width_not_limited_by_depth",
        STACK,
        || {
            let mut v = vec![chain(200, &["or"])];
            for _ in 1..200 {
                v.push(json!("and"));
                v.push(chain(200, &["or"]));
            }
            assert_eq!(filters(Json::Array(v)).unwrap().1, 40_000);
        },
    );
}

/// `_assign`/`_liked_by` `in`/`not in`: one filter becomes one condition per member.
#[test]
fn assign_members() {
    isolated("query::bounds::tests::assign_members", STACK, || {
        let n = QUERY_CRITERIA_DEPTH;
        for (field, op, like) in [
            ("_assign", "in", "LIKE"),
            ("_liked_by", "not in", "NOT LIKE"),
        ] {
            let list = |n: usize| json!([[field, op, vec!["a"; n]]]);
            let text = |n: usize| json!([[field, op, vec!["a"; n].join(",")]]);
            let (sql, binds) = filters(list(n)).unwrap();
            assert_eq!(binds, n);
            assert_eq!(sql.matches(like).count(), n);
            assert_eq!(filters(text(n)).unwrap().0, sql);
            recursion_error(filters(list(n + 1)));
            recursion_error(filters(text(n + 1)));
            recursion_error(filters(text(60_000)));
            too_large(filters(text(QUERY_PARTS + 1)));
        }
        // An empty member does not become a condition of its own.
        let blanks = format!("a{}", ",".repeat(5_000));
        assert_eq!(
            filters(json!([["_assign", "in", blanks]])).unwrap().1,
            5_001
        );
    });
}

#[test]
fn nested_functions() {
    isolated("query::bounds::tests::nested_functions", STACK, || {
        let make = |n: usize, name: &str| {
            let mut v = json!("qty");
            for _ in 0..n {
                v = json!({name: [v, 1]});
            }
            json!([v])
        };
        for (name, text) in [("IFNULL", "IFNULL("), ("ADD", "+1")] {
            let n = QUERY_EXPR_DEPTH;
            let (sql, _) = build(&make(n, name), None, None).unwrap();
            assert!(sql.matches(text).count() >= n, "{sql}");
            recursion_error(build(&make(n + 1, name), None, None));
        }
    });
}

#[test]
fn part_count() {
    let n = QUERY_PARTS;
    let name = json!(["name"]);
    // One condition and n - 1 values.
    assert_eq!(
        filters(json!([["name", "in", vec!["a"; n - 1]]]))
            .unwrap()
            .1,
        n - 1
    );
    too_large(filters(json!([["name", "in", vec!["a"; n]]])));
    too_large(filters(json!([["name", "in", vec!["a"; n].join(",")]])));
    too_large(filters(json!([["name", "not in", vec![json!(["a"]); n]]])));
    too_large(filters(json!({"name": ["in", vec!["a"; n]]})));
    too_large(filters(json!(vec!["a"; n])));
    // `fields`, function arguments, `ORDER BY`, and `GROUP BY`.
    let list = |n: usize| json!(vec!["name"; n].join(","));
    assert!(build(&list(20_000), None, None).is_ok());
    too_large(build(&list(n + 1), None, None));
    too_large(build(&json!(vec!["name"; n + 1]), None, None));
    too_large(build(&json!([{"CONCAT": vec!["name"; n]}]), None, None));
    // Operator operands: an `ADD` tree of depth 15 holds 2^15 - 1 operators, so one item and 65,534 operands.
    let sum = (0..15).fold(json!(1), |v, _| json!({"ADD": [v, v]}));
    assert!(build(&json!([sum]), None, None).is_ok());
    too_large(build(&json!(["name", sum]), None, None));
    // Child fields, `parent`, and `parentfield`, for every child query.
    let child = |n: usize| json!({"items": vec!["name"; n]});
    assert!(build(&json!(["name", child(20_000)]), None, None).is_ok());
    too_large(build(&json!(["name", child(n)]), None, None));
    assert!(build(&json!(vec![child(1); 1_000]), None, None).is_ok());
    too_large(build(&json!(vec![child(1); n / 3 + 1]), None, None));
    // `*` expands to every field that may be read.
    too_large(build(&json!(vec!["*"; n / 3]), None, None));
    assert!(build_with(&name, None, None, Some(&list(20_000)), None).is_ok());
    too_large(build_with(&name, None, None, Some(&list(n + 1)), None));
    assert!(build_with(&name, None, None, None, Some(&list(20_000))).is_ok());
    too_large(build_with(&name, None, None, None, Some(&list(n + 1))));
}

#[test]
fn value_counting() {
    let mut p = Parts(5);
    p.take_values(&json!([1, [2, 3], "a"])).unwrap();
    assert_eq!(p.0, 0);
    assert!(p.take_values(&json!([1])).is_err());
    let mut p = Parts(5);
    p.take_values(&json!("a,b,c,d,e,f,g")).unwrap();
    assert_eq!(p.0, 5);
}

/// Last guard: criteria that `apply_filters` does not form (permission conditions) are counted before the SQL is built.
/// Values, fields, and operators as deep as the deepest JSON that the request body accepts (1,024) always get an
/// answer.
#[test]
fn nested_values() {
    isolated("query::bounds::tests::nested_values", STACK, || {
        let deep = |object: bool| {
            (0..1_000).fold(json!("x"), |v, _| {
                if object { json!({"k": v}) } else { json!([v]) }
            })
        };
        for v in [deep(false), deep(true)] {
            for op in ["=", "in", "like", "between", "is", "zz"] {
                let _ = filters(json!([["title", op, v]]));
                let _ = filters(json!([[["title", op, v], "and", cond()], "or", cond()]));
                let _ = filters(json!({"title": [op, v]}));
            }
            let _ = filters(json!([[v, "=", "x"]]));
            let _ = filters(json!([["title", v, "x"]]));
            let _ = filters(json!([cond(), v, cond()]));
            let _ = filters(v.clone());
            let _ = build(&json!([{"IFNULL": [v, 1]}]), None, None);
            let _ = build(&json!([v]), None, None);
        }
    });
}

#[test]
fn select_guard() {
    let t = TableRef::doctype("KT Simple");
    let c = || Term::col(&t, "name").eq(Term::val("x"));
    let mut s = Select::new("KT Simple");
    s.wheres = vec![Criterion::Any(vec![c(); QUERY_CRITERIA_DEPTH])];
    assert!(s.check_depth().is_ok());
    s.wheres.push(c());
    assert!(s.check_depth().is_err());
}

/// Repeatable random number (xorshift) in `0..n`.
struct Rnd(u64);

impl Rnd {
    fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn term(&mut self, t: &TableRef, depth: usize) -> Term {
        const NAMES: [&str; 4] = ["IFNULL", "CONCAT", "SUM", "NOW"];
        const OPS: [ArithOp; 4] = [ArithOp::Add, ArithOp::Sub, ArithOp::Mul, ArithOp::Div];
        match self.next(if depth == 0 { 4 } else { 8 }) {
            0 => Term::col(t, "name"),
            1 => Term::val("x"),
            2 => Term::Lit("1.5".into()),
            3 => Term::Star(None),
            4 => Term::Func {
                name: "EXTRACT",
                args: vec![Term::Lit("YEAR".into()), self.term(t, depth - 1)],
            },
            5 => {
                let name = NAMES[self.next(4) as usize];
                let n = self.next(4);
                let args = (0..n).map(|_| self.term(t, depth - 1)).collect();
                Term::Func { name, args }
            }
            _ => Term::Arith {
                op: OPS[self.next(4) as usize],
                l: Box::new(self.term(t, depth - 1)),
                r: Box::new(self.term(t, depth - 1)),
            },
        }
    }

    /// Arbitrary hook conditions: `NOT`, `BETWEEN`, special text, subqueries, and nested groups.
    fn raw(&mut self) -> Condition {
        let c = || Expr::col("h");
        let any = || Condition::any().add(c().eq(1)).add(c().is_null());
        match self.next(9) {
            0 => Condition::all().add(c().eq("a").not()),
            1 => Condition::all().add(c().between(1, 2)),
            2 => Condition::all().add(c().not_between(1, 2)),
            3 => Condition::all().add(Expr::cust_with_values("h SOUNDS LIKE ?", ["a?b"])),
            4 => any(),
            5 => any().not(),
            6 => Condition::all().add(any()).add(c().ne("x")),
            7 => Condition::all().add(Expr::exists(Query::select().expr(1).from("u").take())),
            _ => Condition::all().add(c().is_in(["a", "b"])).not(),
        }
    }

    fn criterion(&mut self, t: &TableRef, depth: usize) -> Criterion {
        let l = self.term(t, 1);
        match self.next(if depth == 0 { 11 } else { 19 }) {
            10 => Criterion::Raw(self.raw()),
            0 => Criterion::cmp(l, CmpOp::Eq, Term::val(1i64)),
            1 => Criterion::cmp(l, CmpOp::Le, Term::col(t, "qty")),
            2 => Criterion::In {
                l,
                values: (0..self.next(3)).map(|_| Term::val("a")).collect(),
                negated: self.next(2) == 0,
            },
            3 => Criterion::Like {
                l,
                pattern: Term::val("a!%"),
                negated: self.next(2) == 0,
                escape: (self.next(2) == 0).then_some('!'),
            },
            4 => Criterion::Between {
                l,
                lo: Term::val(1i64),
                hi: Term::val(2i64),
            },
            5 => l.is_null(),
            6 => Criterion::Matching {
                l,
                op: "REGEX",
                r: Term::val("a"),
            },
            7 => Criterion::Malformed {
                l,
                template: "? = [?,?]".into(),
                values: vec![Term::val("a"), Term::val("b")],
            },
            8 => Criterion::InSelect {
                l,
                doctype: "User".into(),
                cond: Box::new(Term::col(t, "name").is_not_null()),
            },
            9 => Criterion::Expr(l),
            n => {
                let v = (0..self.next(4))
                    .map(|_| self.criterion(t, depth - 1))
                    .collect();
                if n % 2 == 0 {
                    Criterion::All(v)
                } else {
                    Criterion::Any(v)
                }
            }
        }
    }
}

/// The flat form writes the same SQL text and bind order as the sea-query tree, including where the parentheses go.
#[test]
fn flat_form_matches_tree() {
    let t = TableRef::doctype("KT Simple");
    let mut r = Rnd(0x2545_f491_4f6c_dd1d);
    let render = Render { ns: false };
    let text = |conds: Vec<sea_query::Condition>, field: sea_query::Expr| {
        let mut stmt = sea_query::Query::select();
        stmt.expr(field).from("t");
        for c in conds {
            stmt.cond_where(c);
        }
        crate::qb::build(&stmt).unwrap()
    };
    for _ in 0..20_000 {
        let wheres: Vec<_> = (0..1 + r.next(4))
            .map(|_| match r.criterion(&t, 3) {
                // `AND` groups from a hook: `parenthesized_hook_and_in_flat_form`.
                raw @ Criterion::Raw(_) => Criterion::Any(vec![raw]),
                c => c,
            })
            .collect();
        let field = r.term(&t, 4);
        let tree = wheres.iter().map(|w| render.tree_cond(w)).collect();
        let flat = vec![sea_query::Condition::all().add(render.flat_wheres(&wheres))];
        if wheres
            .iter()
            .all(|w| matches!(w, Criterion::All(v) if v.is_empty()))
        {
            continue;
        }
        assert_eq!(
            text(flat, render.flat_term(&field)),
            text(tree, render.term(&field)),
            "{wheres:?}"
        );
    }
}

/// The only text difference between the two forms: an `AND` group from a hook is written in parentheses in the flat
/// form.
#[test]
fn parenthesized_hook_and_in_flat_form() {
    let t = TableRef::doctype("KT Simple");
    let hook = Condition::all()
        .add(Expr::col("h").eq(1))
        .add(Expr::col("h").ne(2));
    let text = |n: usize| {
        let name = || Criterion::Cmp {
            l: Term::col(&t, "name"),
            op: CmpOp::Eq,
            r: Term::val("x"),
        };
        let mut wheres: Vec<_> = (0..n).map(|_| name()).collect();
        wheres.push(Criterion::Raw(hook.clone()));
        let mut stmt = Query::select();
        stmt.expr(1).from("t");
        for c in (Render { ns: false }).wheres(&wheres) {
            stmt.cond_where(c);
        }
        let (sql, params) = crate::qb::build(&stmt).unwrap();
        assert_eq!(params.len(), n + 3);
        sql
    };
    assert!(text(3).ends_with(" AND `name` = ? AND `h` = ? AND `h` <> ?"));
    assert!(text(200).ends_with(" AND `name` = ? AND (`h` = ? AND `h` <> ?)"));
}

/// Client text never becomes part of the template: a value with `?` stays a bound parameter in both forms, and function
/// names and `EXTRACT` units are only the known ones.
#[test]
fn client_text_does_not_enter_template() {
    let marks = "a?b ?? $1 `x` '";
    for n in [3, 200] {
        let mut v = vec![json!(["title", "like", marks]); n];
        v.push(json!(["title", "in", [marks, "?"]]));
        let fields = json!([{"IFNULL": ["title", "'a?b'"], "as": "v"}]);
        let (sql, params) = build(&fields, Some(&Json::Array(v)), None).unwrap();
        assert_eq!(sql.matches('?').count(), params, "{sql}");
        assert_eq!(params, n + 3);
        assert!(!sql.contains("a?b") && !sql.contains("$1"), "{sql}");
    }
    // Nested functions written flat.
    let deep = |mut inner: Json| {
        for _ in 0..40 {
            inner = json!({"IFNULL": [inner, "'?'"]});
        }
        build(&json!([inner]), None, None)
    };
    let (sql, params) = deep(json!({"EXTRACT": ["YEAR", "creation"]})).unwrap();
    assert!(sql.contains("EXTRACT(YEAR FROM `creation`)"), "{sql}");
    assert_eq!((sql.matches('?').count(), params), (40, 40));
    for unit in ["YEAR FROM ?) --", "?", "a b", "`x`", ""] {
        assert!(
            deep(json!({"EXTRACT": [unit, "creation"]})).is_err(),
            "{unit:?}"
        );
    }
    for name in ["IFNULL(?", "SLEEP", "?", "ifnull) --"] {
        assert!(deep(json!({name: ["creation"]})).is_err(), "{name:?}");
    }
}
