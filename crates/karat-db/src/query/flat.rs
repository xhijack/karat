//! Flat SQL form for deep conditions and expressions (K-M6-36). sea-query folds `n` conditions into a binary tree of
//! depth `n`, then copies, writes, and drops that tree recursively; the stack it uses follows the number of conditions.
//! Here a condition or expression deeper than [`TREE_DEPTH`] is walked with a stack on the heap and written as one
//! template (`(? AND ?) OR ?`) with its leaves in `values`. The SQL text and bind order are the same as the tree form,
//! including where the parentheses go (sea-query's `binary_expr`), except for an `AND` group from a hook
//! ([`Criterion::Raw`]), which gets a pair of parentheses; tested in `bounds/tests.rs`.
//!
//! The template only has punctuation, keywords, static function names, and validated `EXTRACT` units (D-6).

use super::ast::{Criterion, Render, Term};
use sea_query::{BinOper, Expr};

/// Depth that is still written through the sea-query tree.
pub(super) const TREE_DEPTH: usize = 32;

/// Pieces of the expression in writing order.
pub(super) enum Bit<'a> {
    Text(&'a str),
    /// Column, value, literal, or `*`.
    Leaf(&'a Term),
}

/// Walk `t` from left to right without recursion: `NAME(arg<sep>arg)`, `EXTRACT(<unit> FROM <field>)`, and
/// arithmetic with the parentheses of `pypika.terms.ArithmeticExpression.get_sql`.
pub(super) fn walk<'a>(t: &'a Term, sep: &'static str, mut emit: impl FnMut(Bit<'a>)) {
    let mut open = vec![Bit::Leaf(t)];
    while let Some(bit) = open.pop() {
        match bit {
            Bit::Leaf(Term::Func { name, args }) => {
                emit(Bit::Text(name));
                emit(Bit::Text("("));
                open.push(Bit::Text(")"));
                let args = match (*name, args.as_slice()) {
                    ("EXTRACT", [Term::Lit(unit), field]) => {
                        emit(Bit::Text(unit));
                        emit(Bit::Text(" FROM "));
                        std::slice::from_ref(field)
                    }
                    (_, args) => args,
                };
                for (i, a) in args.iter().enumerate().rev() {
                    open.push(Bit::Leaf(a));
                    if i > 0 {
                        open.push(Bit::Text(sep));
                    }
                }
            }
            Bit::Leaf(Term::Arith { op, l, r }) => {
                side(&mut open, r, op.right_needs_parens(r.arith_op()));
                open.push(Bit::Text(op.symbol()));
                side(&mut open, l, op.left_needs_parens(l.arith_op()));
            }
            other => emit(other),
        }
    }
}

/// One side of an arithmetic expression, in parentheses if `parens`.
fn side<'a>(open: &mut Vec<Bit<'a>>, t: &'a Term, parens: bool) {
    if parens {
        open.extend([Bit::Text(")"), Bit::Leaf(t), Bit::Text("(")]);
    } else {
        open.push(Bit::Leaf(t));
    }
}

/// Template and its leaves (`?` in order).
#[derive(Default)]
struct Flat {
    template: String,
    leaves: Vec<Expr>,
}

impl Flat {
    fn leaf(&mut self, e: Expr) {
        self.template.push('?');
        self.leaves.push(e);
    }

    fn expr(self) -> Expr {
        Expr::cust_with_exprs(self.template, self.leaves)
    }
}

/// Conditions that are not written yet.
enum Step<'a> {
    Text(&'static str),
    /// Condition and its place: `None` at the root, otherwise its outer operator and whether it is the first operand.
    Cond(&'a Criterion, Option<(BinOper, bool)>),
}

/// A group with one condition equals that condition (`From<Condition> for Expr`).
fn unwrap_single(mut c: &Criterion) -> &Criterion {
    while let Criterion::All(v) | Criterion::Any(v) = c
        && let [one] = v.as_slice()
    {
        c = one;
    }
    c
}

/// Operand `e` of `AND`/`OR` is written without parentheses (sea-query's `binary_expr`: a precedence that is certainly
/// higher, or the same left operator).
fn bare_operand(e: &Expr, outer: BinOper, first: bool) -> bool {
    use BinOper as B;
    match e {
        Expr::Binary(_, op, _) => {
            matches!(
                op,
                B::Equal
                    | B::NotEqual
                    | B::SmallerThan
                    | B::GreaterThan
                    | B::SmallerThanOrEqual
                    | B::GreaterThanOrEqual
                    | B::In
                    | B::NotIn
                    | B::Like
                    | B::NotLike
                    | B::Is
                    | B::IsNot
                    | B::Add
                    | B::Sub
                    | B::Mul
                    | B::Div
                    | B::Mod
            ) || (first && *op == outer)
        }
        Expr::Column(_)
        | Expr::Tuple(_)
        | Expr::Constant(_)
        | Expr::FunctionCall(_)
        | Expr::Value(_)
        | Expr::Keyword(_)
        | Expr::Case(_)
        | Expr::SubQuery(_, _) => true,
        _ => false,
    }
}

impl Render {
    /// Expression `t` as one template.
    pub(super) fn flat_term(&self, t: &Term) -> Expr {
        let mut out = Flat::default();
        walk(t, ", ", |bit| match bit {
            Bit::Text(s) => out.template.push_str(s),
            Bit::Leaf(t) => out.leaf(self.term(t)),
        });
        out.expr()
    }

    /// Condition `c` as one template.
    pub(super) fn flat_cond(&self, c: &Criterion) -> Expr {
        self.flatten(vec![Step::Cond(c, None)])
    }

    /// The ANDed `wheres` as one template. `cond_where` merges the content of an `All` into a `WHERE` that is already
    /// `All`.
    pub(super) fn flat_wheres(&self, wheres: &[Criterion]) -> Expr {
        let mut items: Vec<&Criterion> = Vec::with_capacity(wheres.len());
        for (i, w) in wheres.iter().enumerate() {
            match w {
                Criterion::All(v) if i != 1 || !matches!(wheres[0], Criterion::Any(_)) => {
                    items.extend(v);
                }
                _ => items.push(w),
            }
        }
        match items.as_slice() {
            [one] => self.flat_cond(one),
            items => {
                let mut open = Vec::with_capacity(items.len() * 2);
                push_operands(&mut open, items.iter().copied(), BinOper::And);
                self.flatten(open)
            }
        }
    }

    fn flatten(&self, mut open: Vec<Step<'_>>) -> Expr {
        let mut out = Flat::default();
        while let Some(step) = open.pop() {
            let (c, place) = match step {
                Step::Text(s) => {
                    out.template.push_str(s);
                    continue;
                }
                Step::Cond(c, place) => (unwrap_single(c), place),
            };
            let (items, op) = match c {
                Criterion::All(v) if !v.is_empty() => (v, BinOper::And),
                Criterion::Any(v) if !v.is_empty() => (v, BinOper::Or),
                leaf => {
                    let e = Expr::from(self.tree_cond(leaf));
                    let parens =
                        place.is_some_and(|(outer, first)| !bare_operand(&e, outer, first));
                    if parens {
                        out.template.push('(');
                    }
                    out.leaf(e);
                    if parens {
                        out.template.push(')');
                    }
                    continue;
                }
            };
            if place.is_some_and(|(outer, first)| !first || outer != op) {
                out.template.push('(');
                open.push(Step::Text(")"));
            }
            push_operands(&mut open, items.iter(), op);
        }
        out.expr()
    }
}

/// Push `items` (separated by `op`) so that the first one is written first.
fn push_operands<'a>(
    open: &mut Vec<Step<'a>>,
    items: impl DoubleEndedIterator<Item = &'a Criterion> + ExactSizeIterator,
    op: BinOper,
) {
    let text = if op == BinOper::And { " AND " } else { " OR " };
    for (i, c) in items.enumerate().rev() {
        open.push(Step::Cond(c, Some((op, i == 0))));
        if i > 0 {
            open.push(Step::Text(text));
        }
    }
}
