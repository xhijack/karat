//! Nama kolom hasil untuk ekspresi SELECT tanpa alias (FR-DB-2, docs/m2/query.md 2.7 dan 7.3).
//!
//! Upstream tidak memberi alias pada fungsi/operator tanpa `as`; MariaDB menamai kolom dengan teks ekspresi
//! persis seperti dikirim. Teks itu adalah hasil `pypika.terms.Term.get_sql(quote_char="`", with_namespace=..)`
//! dengan nilai str sebagai parameter (`frappe/query_builder/terms.py:ParameterizedValueWrapper`), lalu
//! `database/database.py:Database.sql` mengganti `ifnull(` menjadi `coalesce(` (`IFNULL_PATTERN`) dan
//! mysqlclient menyisipkan nilai (`cursor.mogrify`: `'it\'s'`). Karat memakai prepared statement, jadi teks itu
//! dibangun ulang di sini dan dipasang sebagai alias eksplisit:
//!
//! - fungsi `NAME(arg,arg)` tanpa spasi (`Function.get_function_sql`), `EXTRACT(<satuan> FROM <field>)`;
//! - kolom `` `f` `` atau `` `tabX`.`f` `` bila query punya namespace (join/tabel asing) atau tabel ber-alias;
//! - aritmetika dengan aturan kurung `ArithmeticExpression.left_needs_parens/right_needs_parens`;
//! - angka `str(x)` Python, `true`/`false`, `null`;
//! - MariaDB memotong nama otomatis ke 255 karakter (diamati di oracle MariaDB 11.8.9).
//!
//! Gaya kedua ([`Style::py_str`]) meniru `str(term)` pypika (`quote_char='"'`, tanpa parameter): dipakai untuk
//! alias posisional yang bukan str (`{"SUM": ["qty", "rate"]}` -> alias `"rate"`, diamati di oracle).

use super::ast::Term;

/// Panjang maksimum nama kolom otomatis MariaDB untuk ekspresi tanpa alias.
const MAX_AUTO_NAME: usize = 255;

/// Gaya render teks ekspresi.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Style {
    quote: char,
    ns: bool,
    /// Teks SQL yang dikirim (nilai str dari mysqlclient); `false` = `str(term)` pypika.
    sent: bool,
}

impl Style {
    /// Teks SQL yang dikirim upstream (`with_namespace` = query punya join/tabel asing).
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

/// `_mysql.escape_string` (koneksi utf8mb4) lalu kutip tunggal: `connection.literal(str)`.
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

/// Nilai bind sebagai teks (`ValueWrapper.get_value_sql`).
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

/// Teks ekspresi gaya pypika.
pub(crate) fn render(t: &Term, st: Style) -> String {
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
        Term::Func { name, args } => {
            if let ("EXTRACT", [Term::Lit(unit), field]) = (*name, args.as_slice()) {
                return format!("EXTRACT({unit} FROM {})", render(field, st));
            }
            let parts: Vec<String> = args.iter().map(|a| render(a, st)).collect();
            format!("{name}({})", parts.join(","))
        }
        Term::Arith { op, l, r } => {
            let left = render(l, st);
            let right = render(r, st);
            let left = if op.left_needs_parens(l.arith_op()) {
                format!("({left})")
            } else {
                left
            };
            let right = if op.right_needs_parens(r.arith_op()) {
                format!("({right})")
            } else {
                right
            };
            format!("{left}{}{right}", op.symbol())
        }
    }
}

/// `IFNULL_PATTERN.sub("coalesce(", query)` (`re.compile(r"ifnull\(", flags=re.IGNORECASE)`): berlaku pada
/// seluruh teks SQL, termasuk alias yang tertulis di dalamnya.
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

/// Nama kolom hasil ekspresi tanpa alias: teks SQL terkirim, `coalesce(`, dipotong 255 karakter.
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

    /// Tabel docs/m2/query.md 2.7 dan probe oracle 8 Des 2026.
    #[test]
    fn label_seperti_oracle() {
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
    fn kurung_aritmetika_pypika() {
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
    fn str_pypika_dan_coalesce_dan_batas() {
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
