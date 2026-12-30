//! Result column names of SELECT expressions without an alias (FR-DB-2, docs/m2/query.md 2.7 and 7.3).
//!
//! Upstream gives no alias to a function/operator without `as`; MariaDB names the column after the expression text
//! exactly as it was sent. That text is the result of `pypika.terms.Term.get_sql(quote_char="`", with_namespace=..)`
//! with str values as parameters (`frappe/query_builder/terms.py:ParameterizedValueWrapper`), then
//! `database/database.py:Database.sql` replaces `ifnull(` with `coalesce(` (`IFNULL_PATTERN`) and
//! mysqlclient inserts the values (`cursor.mogrify`: `'it\'s'`). Karat uses prepared statements, so the text is
//! rebuilt here and set as an explicit alias:
//!
//! - functions `NAME(arg,arg)` without spaces (`Function.get_function_sql`), `EXTRACT(<unit> FROM <field>)`;
//! - columns `` `f` `` or `` `tabX`.`f` `` if the query has a namespace (join/foreign table) or the table is aliased;
//! - arithmetic with the parenthesis rules of `ArithmeticExpression.left_needs_parens/right_needs_parens`;
//! - numbers as `str(x)` Python, `true`/`false`, `null`;
//! - MariaDB cuts automatic names to 255 characters (observed in the oracle's MariaDB 11.8.9).
//!
//! The second style ([`Style::py_str`]) replicates `str(term)` pypika (`quote_char='"'`, no parameters): used for a
//! positional alias that is not str (`{"SUM": ["qty", "rate"]}` -> alias `"rate"`, observed in the oracle).

use super::ast::Term;
use super::flat::{Bit, walk};

/// Maximum length of MariaDB's automatic column name for an expression without an alias.
const MAX_AUTO_NAME: usize = 255;

/// Render style of the expression text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Style {
    quote: char,
    ns: bool,
    /// The SQL text that is sent (str values from mysqlclient); `false` = pypika's `str(term)`.
    sent: bool,
}

impl Style {
    /// The SQL text that upstream sends (`with_namespace` = the query has a join/foreign table).
    pub(crate) fn sql(ns: bool) -> Self {
        Self {
            quote: '`',
            ns,
            sent: true,
        }
    }

    /// `str(term)` pypika: `Term.__str__` = `get_sql(quote_char='"')`.
    pub(crate) fn py_str() -> Self {
        Self {
            quote: '"',
            ns: false,
            sent: false,
        }
    }
}

/// `_mysql.escape_string` (utf8mb4 connection), then single quotes: `connection.literal(str)`.
pub(crate) fn mysql_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\u{1a}' => out.push_str("\\Z"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn quoted(q: char, s: &str) -> String {
    format!("{q}{s}{q}")
}

/// Bind value as text (`ValueWrapper.get_value_sql`).
fn value_text(v: &sea_query::Value, st: Style) -> String {
    use sea_query::Value as V;
    match v {
        V::String(Some(s)) if st.sent => mysql_literal(s),
        V::String(Some(s)) => quoted('\'', s),
        V::Bool(Some(b)) => if *b { "true" } else { "false" }.to_owned(),
        V::TinyInt(Some(i)) => i.to_string(),
        V::SmallInt(Some(i)) => i.to_string(),
        V::Int(Some(i)) => i.to_string(),
        V::BigInt(Some(i)) => i.to_string(),
        V::TinyUnsigned(Some(i)) => i.to_string(),
        V::SmallUnsigned(Some(i)) => i.to_string(),
        V::Unsigned(Some(i)) => i.to_string(),
        V::BigUnsigned(Some(i)) => i.to_string(),
        V::Float(Some(f)) => karat_core::json::py_float_repr(f64::from(*f)),
        V::Double(Some(f)) => karat_core::json::py_float_repr(*f),
        _ => "null".to_owned(),
    }
}

/// Expression text in pypika style.
pub(crate) fn render(t: &Term, st: Style) -> String {
    let mut out = String::new();
    walk(t, ",", |bit| match bit {
        Bit::Text(s) => out.push_str(s),
        Bit::Leaf(t) => out.push_str(&leaf_text(t, st)),
    });
    out
}

fn leaf_text(t: &Term, st: Style) -> String {
    let q = st.quote;
    match t {
        Term::Col(c) => match &c.table {
            Some(tbl) if st.ns || tbl.alias.is_some() => {
                format!("{}.{}", quoted(q, &tbl.sql_name()), quoted(q, &c.name))
            }
            _ => quoted(q, &c.name),
        },
        Term::Star(Some(tbl)) if st.ns => format!("{}.*", quoted(q, &tbl.sql_name())),
        Term::Star(_) => "*".to_owned(),
        Term::Val(v) => value_text(v, st),
        Term::Lit(text) => text.clone(),
        // Taken apart by [`walk`].
        Term::Func { .. } | Term::Arith { .. } => String::new(),
    }
}

/// `IFNULL_PATTERN.sub("coalesce(", query)` (`re.compile(r"ifnull\(", flags=re.IGNORECASE)`): applies to the
/// whole SQL text, including an alias written inside it.
pub(crate) fn ifnull_to_coalesce(s: &str) -> String {
    const PAT: &[u8] = b"ifnull(";
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = 0;
    while i + PAT.len() <= bytes.len() {
        if bytes[i..i + PAT.len()].eq_ignore_ascii_case(PAT) {
            out.push_str(&s[last..i]);
            out.push_str("coalesce(");
            i += PAT.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Result column name of an expression without an alias: the SQL text as sent, `coalesce(`, cut to 255 characters.
pub(crate) fn label(t: &Term, ns: bool) -> String {
    let text = ifnull_to_coalesce(&render(t, Style::sql(ns)));
    match text.char_indices().nth(MAX_AUTO_NAME) {
        Some((i, _)) => text[..i].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::super::ast::{ArithOp, TableRef};
    use super::*;

    fn col(name: &str) -> Term {
        Term::col(&TableRef::doctype("KT Simple"), name)
    }

    fn func(name: &'static str, args: Vec<Term>) -> Term {
        Term::Func { name, args }
    }

    fn arith(op: ArithOp, l: Term, r: Term) -> Term {
        Term::Arith {
            op,
            l: Box::new(l),
            r: Box::new(r),
        }
    }

    /// The table of docs/m2/query.md 2.7 and the oracle probe of 8 Dec 2026.
    #[test]
    fn labels_like_oracle() {
        assert_eq!(
            label(&func("COUNT", vec![Term::Star(None)]), false),
            "COUNT(*)"
        );
        assert_eq!(label(&func("SUM", vec![col("qty")]), false), "SUM(`qty`)");
        assert_eq!(
            label(
                &func("IFNULL", vec![col("posting_date"), Term::val("x")]),
                false
            ),
            "coalesce(`posting_date`,'x')"
        );
        assert_eq!(
            label(
                &func(
                    "CONCAT",
                    vec![col("title"), Term::val(" - "), col("status")]
                ),
                false
            ),
            "CONCAT(`title`,' - ',`status`)"
        );
        assert_eq!(
            label(&func("COUNT", vec![col("name")]), true),
            "COUNT(`tabKT Simple`.`name`)"
        );
        assert_eq!(
            label(
                &func("CONCAT", vec![col("title"), Term::val("it's")]),
                false
            ),
            "CONCAT(`title`,'it\\'s')"
        );
        assert_eq!(
            label(
                &func("EXTRACT", vec![Term::Lit("YEAR".into()), col("creation")]),
                false
            ),
            "EXTRACT(YEAR FROM `creation`)"
        );
        assert_eq!(
            label(
                &func("IFNULL", vec![col("title"), Term::Lit("null".into())]),
                false
            ),
            "coalesce(`title`,null)"
        );
    }

    #[test]
    fn pypika_arithmetic_parentheses() {
        let one = || Term::Lit("1".into());
        let two = || Term::Lit("2".into());
        let cases = [
            (arith(ArithOp::Add, col("qty"), one()), "`qty`+1"),
            (
                arith(ArithOp::Mul, arith(ArithOp::Add, col("qty"), one()), two()),
                "(`qty`+1)*2",
            ),
            (
                arith(
                    ArithOp::Sub,
                    col("qty"),
                    arith(ArithOp::Sub, col("rate"), one()),
                ),
                "`qty`-(`rate`-1)",
            ),
            (
                arith(
                    ArithOp::Div,
                    col("qty"),
                    arith(ArithOp::Mul, col("rate"), two()),
                ),
                "`qty`/(`rate`*2)",
            ),
            (
                arith(
                    ArithOp::Add,
                    col("qty"),
                    arith(ArithOp::Add, col("rate"), one()),
                ),
                "`qty`+`rate`+1",
            ),
            (
                arith(
                    ArithOp::Mul,
                    col("qty"),
                    arith(ArithOp::Div, col("rate"), two()),
                ),
                "`qty`*`rate`/2",
            ),
            (
                arith(
                    ArithOp::Div,
                    col("rate"),
                    func("NULLIF", vec![col("qty"), Term::Lit("0".into())]),
                ),
                "`rate`/NULLIF(`qty`,0)",
            ),
            (
                arith(ArithOp::Sub, col("qty"), Term::Lit("-1".into())),
                "`qty`--1",
            ),
        ];
        for (t, want) in cases {
            assert_eq!(label(&t, false), want);
        }
    }

    #[test]
    fn pypika_str_and_coalesce_and_limits() {
        assert_eq!(
            render(&func("MAX", vec![col("rate")]), Style::py_str()),
            "MAX(\"rate\")"
        );
        assert_eq!(render(&Term::val("x"), Style::py_str()), "'x'");
        assert_eq!(
            ifnull_to_coalesce("IfNull(a,IFNULL(b,c))"),
            "coalesce(a,coalesce(b,c))"
        );
        let long = func("CONCAT", (0..45).map(|_| col("title")).collect());
        let l = label(&long, false);
        assert_eq!(l.chars().count(), 255);
        assert!(l.starts_with("CONCAT(`title`,"));
    }
}
