//! Field dict fungsi SQL dan operator aritmetika: `database/query.py:SQLFunctionParser` (`is_function_dict`,
//! `is_operator_dict`, `_extract_dict_components`, `parse_function`, `parse_operator`,
//! `_parse_and_validate_argument`, `_validate_string_argument`, `_validate_alias`,
//! `_check_function_field_permission`), FR-DB-2.
//!
//! - `FUNCTION_MAPPING` (17 fungsi) dan `OPERATOR_MAPPING` (`ADD/SUB/MUL/DIV`). Pesan 417 persis upstream.
//! - Konstruktor kelas pypika/frappe dipanggil dengan argumen posisional, jadi jumlah argumen yang salah menjadi
//!   `TypeError` Python dengan nama kelas (`Sum.__init__() takes from 2 to 3 positional arguments but 4 were
//!   given`), dan argumen kedua fungsi satu-argumen menjadi **alias** (`{"SUM": ["qty", "'x'"]}` -> kolom `x`;
//!   alias bukan str memakai `str(x)` pypika: `"rate"`, `5`, `MAX("rate")`). Diamati di oracle 8 Des 2026.
//! - Nilai str menjadi parameter bind (`ParameterizedValueWrapper`); angka, `True`/`False`, dan `None` ditulis
//!   literal ([`Term::Lit`]), sehingga tipe hasil MariaDB sama (DECIMAL untuk `1.5`).
//! - `EXTRACT`: argumen pertama string tanpa kutip adalah nama field (jalur permission: 403 lebih dulu, gaps C6).
//!   Error render pypika (`get_function_sql`: field lalu `",".join`) ditunda sampai query dijalankan
//!   ([`FieldExpr::deferred`]).
//! - `is_aggregate` pypika (`resolve_is_aggregate`) dihitung untuk pemeriksaan `_name_field_injected` 417.

use super::ast::{ArithOp, TableRef, Term};
use super::fields::FieldCx;
use super::labels::{self, Style};
use super::py;
use super::{QueryError, QueryResult};
use karat_core::{BoxFuture, ExcType};
use serde_json::{Map, Value as Json};

/// Signature konstruktor kelas di `FUNCTION_MAPPING` (`inspect.signature(cls.__init__)` di oracle).
#[derive(Debug)]
pub(crate) struct FnSig {
    /// Key dict = nama fungsi SQL.
    pub key: &'static str,
    /// `__qualname__` kelas (`_StandardTimestamp` untuk `functions.Timestamp` MariaDB).
    class: &'static str,
    /// Parameter posisional setelah `self`.
    params: &'static [&'static str],
    required: usize,
    /// Indeks parameter `alias`; None = alias hanya lewat `**kwargs`.
    alias_at: Option<usize>,
    /// `*terms` (`Concat`).
    varargs: bool,
    /// `AggregateFunction` pypika (`is_aggregate = True`).
    aggregate: bool,
}

const fn sig(
    key: &'static str,
    class: &'static str,
    params: &'static [&'static str],
    required: usize,
    alias_at: Option<usize>,
    aggregate: bool,
) -> FnSig {
    FnSig {
        key,
        class,
        params,
        required,
        alias_at,
        varargs: false,
        aggregate,
    }
}

const TERM_ALIAS: &[&str] = &["term", "alias"];
const FIELD_ALIAS: &[&str] = &["field", "alias"];

/// `FUNCTION_MAPPING`.
static FUNCTIONS: [FnSig; 17] = [
    sig("COUNT", "Count", &["param", "alias"], 1, Some(1), true),
    sig("SUM", "Sum", TERM_ALIAS, 1, Some(1), true),
    sig("AVG", "Avg", TERM_ALIAS, 1, Some(1), true),
    sig("MAX", "Max", TERM_ALIAS, 1, Some(1), true),
    sig("MIN", "Min", TERM_ALIAS, 1, Some(1), true),
    sig("ABS", "Abs", TERM_ALIAS, 1, Some(1), true),
    sig(
        "EXTRACT",
        "Extract",
        &["date_part", "field", "alias"],
        2,
        Some(2),
        false,
    ),
    sig("LOCATE", "Locate", &["needle", "haystack"], 2, None, false),
    sig(
        "TIMESTAMP",
        "_StandardTimestamp",
        &["term", "time", "alias"],
        1,
        Some(2),
        false,
    ),
    sig("IFNULL", "IfNull", &["condition", "term"], 2, None, false),
    FnSig {
        key: "CONCAT",
        class: "Concat",
        params: &[],
        required: 0,
        alias_at: None,
        varargs: true,
        aggregate: false,
    },
    sig("NOW", "Now", &["alias"], 0, Some(0), false),
    sig("NULLIF", "NullIf", &["term", "condition"], 2, None, false),
    sig("MONTHNAME", "MonthName", FIELD_ALIAS, 1, Some(1), false),
    sig("QUARTER", "Quarter", FIELD_ALIAS, 1, Some(1), false),
    sig("MONTH", "Month", FIELD_ALIAS, 1, Some(1), false),
    sig("YEAR", "Year", FIELD_ALIAS, 1, Some(1), false),
];

/// `STAR_ALLOWED_FUNCTIONS`.
const STAR_ALLOWED: &str = "COUNT";

fn function_sig(key: &str) -> Option<&'static FnSig> {
    FUNCTIONS.iter().find(|f| f.key == key)
}

/// `OPERATOR_MAPPING`.
fn operator(key: &str) -> Option<ArithOp> {
    match key {
        "ADD" => Some(ArithOp::Add),
        "SUB" => Some(ArithOp::Sub),
        "MUL" => Some(ArithOp::Mul),
        "DIV" => Some(ArithOp::Div),
        _ => None,
    }
}

/// Key selain `as` (tidak peka huruf).
fn non_alias_keys(d: &Map<String, Json>) -> Vec<&str> {
    d.keys()
        .filter(|k| k.to_lowercase() != "as")
        .map(String::as_str)
        .collect()
}

/// `is_function_dict`.
pub(crate) fn is_function_dict(d: &Map<String, Json>) -> bool {
    matches!(non_alias_keys(d).as_slice(), [k] if function_sig(k).is_some())
}

/// `is_operator_dict`.
pub(crate) fn is_operator_dict(d: &Map<String, Json>) -> bool {
    matches!(non_alias_keys(d).as_slice(), [k] if operator(k).is_some())
}

fn invalid(message: impl Into<String>) -> QueryError {
    QueryError::throw(ExcType::ValidationError, message)
}

/// Angka Python hasil `json.loads` (int, float, bool).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Num {
    Int(String),
    Float(f64),
    Bool(bool),
}

impl Num {
    fn from_json(v: &Json) -> Option<Self> {
        match v {
            Json::Bool(b) => Some(Num::Bool(*b)),
            Json::Number(n) if n.is_f64() => n.as_f64().map(Num::Float),
            Json::Number(n) => Some(Num::Int(n.to_string())),
            _ => None,
        }
    }

    /// `ValueWrapper.get_value_sql`: bool -> `true`/`false`, angka `str(x)`.
    fn sql(&self) -> String {
        match self {
            Num::Int(s) => s.clone(),
            Num::Float(f) => karat_core::json::py_float_repr(*f),
            Num::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        }
    }

    /// `str(x)` Python.
    fn py_str(&self) -> String {
        match self {
            Num::Bool(true) => "True".into(),
            Num::Bool(false) => "False".into(),
            other => other.sql(),
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Num::Int(_) => "int",
            Num::Float(_) => "float",
            Num::Bool(_) => "bool",
        }
    }
}

/// Kelas objek pypika hasil parse (untuk pesan `TypeError ... expected str instance, X found`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// `Field` (`JSON.value` = None).
    Field,
    Func(&'static str),
    Arith,
}

/// Ekspresi pypika hasil parse.
#[derive(Debug, Clone)]
pub(crate) struct PExpr {
    term: Term,
    /// `is_aggregate` pypika.
    agg: Option<bool>,
    class: Class,
    /// Error render (`get_sql`) yang muncul saat query dijalankan.
    deferred: Option<(ExcType, String)>,
}

/// Hasil `_parse_and_validate_argument`.
#[derive(Debug, Clone)]
pub(crate) enum Arg {
    Num(Num),
    /// Literal berkutip (isi tanpa kutip).
    Str(String),
    None,
    /// `Star()` (`COUNT(*)`).
    Star,
    Expr(PExpr),
}

impl Arg {
    /// `Term.wrap_constant(arg)` di `Function.__init__`/`ValueWrapper` di operator.
    fn term(&self) -> Term {
        match self {
            Arg::Num(n) => Term::Lit(n.sql()),
            Arg::Str(s) => Term::val(s.clone()),
            Arg::None => Term::Lit("null".into()),
            Arg::Star => Term::Star(None),
            Arg::Expr(e) => e.term.clone(),
        }
    }

    /// `is_aggregate` argumen di dalam fungsi: `ValueWrapper` None, `NullValue`/`Field` False.
    fn agg_in_function(&self) -> Option<bool> {
        match self {
            Arg::Num(_) | Arg::Str(_) => None,
            Arg::None | Arg::Star => Some(false),
            Arg::Expr(e) => e.agg,
        }
    }

    /// `is_aggregate` operand operator: semua nilai mentah dibungkus `ValueWrapper` (None).
    fn agg_in_operator(&self) -> Option<bool> {
        match self {
            Arg::Expr(e) => e.agg,
            Arg::Star => Some(false),
            _ => None,
        }
    }

    fn deferred(&self) -> Option<&(ExcType, String)> {
        match self {
            Arg::Expr(e) => e.deferred.as_ref(),
            _ => None,
        }
    }

    /// `format_quotes(alias, quote)` = `str(alias)` untuk alias posisional; None = tanpa alias.
    fn alias_text(&self) -> Option<String> {
        match self {
            Arg::None => None,
            Arg::Num(n) => Some(n.py_str()),
            Arg::Str(s) => Some(s.clone()),
            Arg::Star => Some("*".into()),
            Arg::Expr(e) => Some(labels::render(&e.term, Style::py_str())),
        }
    }
}

/// `resolve_is_aggregate(values)`.
fn resolve_is_aggregate(values: &[Option<bool>]) -> Option<bool> {
    let known: Vec<bool> = values.iter().filter_map(|v| *v).collect();
    if known.is_empty() {
        None
    } else {
        Some(known.iter().all(|v| *v))
    }
}

/// Field SELECT dari dict fungsi/operator.
#[derive(Debug, Clone)]
pub(crate) struct FieldExpr {
    pub term: Term,
    /// Alias `as` dict atau alias posisional (`str(x)`); None = nama kolom dari label ekspresi.
    pub alias: Option<String>,
    pub aggregate: Option<bool>,
    /// Error render yang dilempar saat query dijalankan (`query.get_sql`).
    pub deferred: Option<(ExcType, String)>,
}

/// Daftar nama untuk pesan `missing N required positional arguments` CPython.
fn py_name_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// `TypeError` CPython untuk jumlah argumen posisional yang salah pada `cls.__init__`.
fn arity_error(s: &FnSig, given: usize) -> Option<QueryError> {
    if !s.varargs && given > s.params.len() {
        let max = s.params.len() + 1;
        let takes = if s.required == s.params.len() {
            format!("takes {max} positional arguments")
        } else {
            format!(
                "takes from {} to {max} positional arguments",
                s.required + 1
            )
        };
        return Some(QueryError::raise(
            ExcType::TypeError,
            format!(
                "{}.__init__() {takes} but {} were given",
                s.class,
                given + 1
            ),
        ));
    }
    if given < s.required {
        let missing = &s.params[given..s.required];
        let n = missing.len();
        return Some(QueryError::raise(
            ExcType::TypeError,
            format!(
                "{}.__init__() missing {n} required positional argument{}: {}",
                s.class,
                if n == 1 { "" } else { "s" },
                py_name_list(missing)
            ),
        ));
    }
    None
}

/// Nama tipe Python argumen di pesan `TypeError`/`AttributeError` render.
fn arg_type_name(a: &Arg) -> &'static str {
    match a {
        Arg::Num(n) => n.type_name(),
        Arg::Str(_) => "str",
        Arg::None => "NoneType",
        Arg::Star => "NoneType",
        Arg::Expr(e) => match e.class {
            Class::Field => "NoneType",
            Class::Func(c) => c,
            Class::Arith => "ArithmeticExpression",
        },
    }
}

/// `func_class(*args)` untuk argumen yang sudah di-parse.
fn construct(s: &'static FnSig, args: Vec<Arg>) -> QueryResult<(PExpr, Option<String>)> {
    if let Some(e) = arity_error(s, args.len()) {
        return Err(e);
    }
    let alias = s
        .alias_at
        .and_then(|i| args.get(i))
        .and_then(Arg::alias_text);
    let fn_args: Vec<Arg> = match s.alias_at {
        Some(i) => args.into_iter().take(i).collect(),
        None => args,
    };
    let (term, agg, deferred) = match s.key {
        "COUNT" => {
            // `Count.__init__`: `param == "*"` (str) -> `Star()`.
            let param = match &fn_args[..] {
                [Arg::Str(p)] if p == "*" => Arg::Star,
                [p] => p.clone(),
                _ => Arg::None,
            };
            let deferred = param.deferred().cloned();
            (
                Term::Func {
                    name: s.key,
                    args: vec![param.term()],
                },
                Some(true),
                deferred,
            )
        }
        "EXTRACT" => extract(&fn_args)?,
        "TIMESTAMP" => {
            // `_StandardTimestamp(term, time=None)`: `time` None -> satu argumen.
            let used: Vec<&Arg> = fn_args
                .iter()
                .enumerate()
                .filter(|(i, a)| *i == 0 || !matches!(a, Arg::None))
                .map(|(_, a)| a)
                .collect();
            func_of(s, &used)
        }
        _ => {
            let used: Vec<&Arg> = fn_args.iter().collect();
            func_of(s, &used)
        }
    };
    Ok((
        PExpr {
            term,
            agg,
            class: Class::Func(s.class),
            deferred,
        },
        alias,
    ))
}

/// Error render pypika yang ditunda (kelas, pesan).
type Deferred = (ExcType, String);

/// Ekspresi hasil konstruktor: term, `is_aggregate`, error render tertunda.
type Built = (Term, Option<bool>, Option<Deferred>);

/// `Function(name, *args)`: argumen dibungkus `wrap_constant`, `is_aggregate` dari argumen kecuali kelas agregat.
fn func_of(s: &'static FnSig, args: &[&Arg]) -> Built {
    let agg = if s.aggregate {
        Some(true)
    } else {
        let aggs: Vec<Option<bool>> = args.iter().map(|a| a.agg_in_function()).collect();
        resolve_is_aggregate(&aggs)
    };
    let deferred = args.iter().find_map(|a| a.deferred().cloned());
    (
        Term::Func {
            name: s.key,
            args: args.iter().map(|a| a.term()).collect(),
        },
        agg,
        deferred,
    )
}

/// `pypika.functions.Extract(date_part, field)`: `LiteralValue(date_part)` dan field di `FROM`.
fn extract(args: &[Arg]) -> QueryResult<Built> {
    let (date_part, field) = match args {
        [d, f] => (d, f),
        _ => {
            return Err(QueryError::unsupported(
                "EXTRACT dengan jumlah argumen lain",
            ));
        }
    };
    // `get_function_sql`: `get_special_params_sql` (field) lebih dulu, lalu `",".join(args)`.
    let field_term = match field {
        Arg::Star | Arg::Expr(_) => Some(field.term()),
        _ => None,
    };
    let mut deferred = match field_term {
        None => Some((
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'get_sql'",
                arg_type_name(field)
            ),
        )),
        Some(_) => field.deferred().cloned(),
    };
    let unit = match date_part {
        Arg::Str(u) => {
            if !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                u.clone()
            } else {
                // STUB S-QUERY-07: pypika menyisipkan teks `date_part` apa adanya ke SQL (LiteralValue); Karat
                // hanya menerima satu kata (D-6).
                return Err(QueryError::unsupported(format!(
                    "EXTRACT dengan date_part bukan satu kata ({})",
                    py::repr_str(u)
                )));
            }
        }
        other => {
            if deferred.is_none() {
                deferred = Some((
                    ExcType::TypeError,
                    format!(
                        "sequence item 0: expected str instance, {} found",
                        arg_type_name(other)
                    ),
                ));
            }
            "YEAR".to_owned()
        }
    };
    Ok((
        Term::Func {
            name: "EXTRACT",
            args: vec![
                Term::Lit(unit),
                field_term.unwrap_or_else(|| Term::Lit("null".into())),
            ],
        },
        // `Function.is_aggregate` dari `[LiteralValue]` (Term: False).
        Some(false),
        deferred,
    ))
}

/// Pengurai satu dict field (padanan `SQLFunctionParser(engine=self)`).
pub(crate) struct FnParser<'p, 'q> {
    pub cx: &'p mut FieldCx<'q>,
}

impl FnParser<'_, '_> {
    /// `_extract_dict_components(d, valid_keys, error_msg)`: nama, alias, argumen; alias divalidasi lebih dulu.
    fn components(d: &Map<String, Json>) -> QueryResult<(&str, Option<&Json>, &Json)> {
        let mut name = None;
        let mut alias = None;
        let mut args = &Json::Null;
        for (k, v) in d {
            if k.to_lowercase() == "as" {
                alias = Some(v);
            } else {
                name = Some(k.as_str());
                args = v;
            }
        }
        let name = name
            .ok_or_else(|| invalid("Invalid function or invalid field name dictionary format"))?;
        let alias = alias.filter(|a| py::truthy(a));
        if let Some(a) = alias {
            validate_alias(a)?;
        }
        Ok((name, alias, args))
    }

    /// `parse_function(function_dict)`.
    pub(crate) fn parse_function<'a>(
        &'a mut self,
        d: &'a Map<String, Json>,
    ) -> BoxFuture<'a, QueryResult<(PExpr, Option<String>)>> {
        Box::pin(async move {
            let (name, alias, args) = Self::components(d)?;
            let s = function_sig(name).ok_or_else(|| {
                invalid(format!(
                    "Unsupported function or invalid field name: {name}"
                ))
            })?;
            let (expr, positional_alias) = match args {
                Json::String(_) => {
                    let a = self.parse_argument(args, Some(s.key)).await?;
                    construct(s, vec![a])?
                }
                Json::Array(items) => {
                    let mut parsed = Vec::with_capacity(items.len());
                    for item in items {
                        parsed.push(self.parse_argument(item, Some(s.key)).await?);
                    }
                    construct(s, parsed)?
                }
                Json::Number(_) | Json::Bool(_) => {
                    let n = Num::from_json(args)
                        .ok_or_else(|| QueryError::unsupported("angka argumen fungsi"))?;
                    construct(s, vec![Arg::Num(n)])?
                }
                Json::Null => match construct(s, Vec::new()) {
                    Ok(v) => v,
                    Err(QueryError::Raise {
                        exc: ExcType::TypeError,
                        ..
                    }) => {
                        return Err(invalid(format!(
                            "Function {name} requires arguments but none were provided"
                        )));
                    }
                    Err(e) => return Err(e),
                },
                Json::Object(_) => {
                    return Err(invalid(format!(
                        "Invalid function argument type: {}. Only strings, numbers, lists, and None are allowed.",
                        py::type_name(args)
                    )));
                }
            };
            Ok(self.finish(expr, alias, positional_alias))
        })
    }

    /// `parse_operator(operator_dict)`.
    pub(crate) fn parse_operator<'a>(
        &'a mut self,
        d: &'a Map<String, Json>,
    ) -> BoxFuture<'a, QueryResult<(PExpr, Option<String>)>> {
        Box::pin(async move {
            let (name, alias, args) = Self::components(d)?;
            let op =
                operator(name).ok_or_else(|| invalid(format!("Unsupported operator: {name}")))?;
            let [l, r] = match args {
                Json::Array(items) if items.len() == 2 => [&items[0], &items[1]],
                _ => {
                    return Err(invalid(format!(
                        "Operator {name} requires exactly 2 arguments (left and right operands)"
                    )));
                }
            };
            let left = self.parse_argument(l, None).await?;
            let right = self.parse_argument(r, None).await?;
            let agg = resolve_is_aggregate(&[left.agg_in_operator(), right.agg_in_operator()]);
            let deferred = left
                .deferred()
                .cloned()
                .or_else(|| right.deferred().cloned());
            let expr = PExpr {
                term: Term::Arith {
                    op,
                    l: Box::new(operand(&left)),
                    r: Box::new(operand(&right)),
                },
                agg,
                class: Class::Arith,
                deferred,
            };
            Ok(self.finish(expr, alias, None))
        })
    }

    /// Alias `as` (`function_call.as_(alias)`, masuk `function_aliases`) mengalahkan alias posisional.
    fn finish(
        &mut self,
        expr: PExpr,
        alias: Option<&Json>,
        positional: Option<String>,
    ) -> (PExpr, Option<String>) {
        match alias.and_then(Json::as_str) {
            Some(a) => {
                self.cx.function_aliases.push(a.to_owned());
                (expr, Some(a.to_owned()))
            }
            None => (expr, positional),
        }
    }

    /// `_parse_and_validate_argument(arg, function_name)`.
    fn parse_argument<'a>(
        &'a mut self,
        arg: &'a Json,
        function: Option<&'static str>,
    ) -> BoxFuture<'a, QueryResult<Arg>> {
        Box::pin(async move {
            match arg {
                Json::Number(_) | Json::Bool(_) => Num::from_json(arg)
                    .map(Arg::Num)
                    .ok_or_else(|| QueryError::unsupported("angka argumen fungsi")),
                Json::String(s) => self.validate_string_argument(s, function).await,
                Json::Object(d) => {
                    if is_function_dict(d) {
                        let (e, _) = self.parse_function(d).await?;
                        Ok(Arg::Expr(e))
                    } else if is_operator_dict(d) {
                        let (e, _) = self.parse_operator(d).await?;
                        Ok(Arg::Expr(e))
                    } else {
                        Err(invalid(
                            "Invalid nested expression: dictionary must represent a function or operator",
                        ))
                    }
                }
                Json::Null => Ok(Arg::None),
                Json::Array(_) => Err(invalid(format!(
                    "Invalid argument type: {}. Only strings, numbers, dicts, and None are allowed.",
                    py::type_name(arg)
                ))),
            }
        })
    }

    /// `_validate_string_argument(arg, function_name)`.
    async fn validate_string_argument(
        &mut self,
        arg: &str,
        function: Option<&'static str>,
    ) -> QueryResult<Arg> {
        let arg = karat_core::pystr::py_strip(arg);
        if arg.is_empty() {
            return Err(invalid("Empty string arguments are not allowed"));
        }
        if arg == "*" {
            if function != Some(STAR_ALLOWED) {
                return Err(invalid(format!(
                    "'*' is only allowed in {STAR_ALLOWED} SQL function(s)"
                )));
            }
            return Ok(Arg::Star);
        }
        let chars: Vec<char> = arg.chars().collect();
        if chars.len() >= 2
            && (chars[0] == '\'' || chars[0] == '"')
            && chars[chars.len() - 1] == chars[0]
        {
            return Ok(Arg::Str(chars[1..chars.len() - 1].iter().collect()));
        }
        if arg.contains('`') {
            if let Some((table_doctype, field)) = super::fields::parse_backtick_field(arg)? {
                // `check_select_field_permission(table_name, field_name)` lalu `Table(f"tab{dt}")[f]`; K-M5-6: field
                // ber-mask ditolak (`FieldCx::check_function_field`).
                self.cx.check_function_field(&table_doctype, &field).await?;
                return Ok(Arg::Expr(PExpr {
                    term: Term::col(&TableRef::doctype(&table_doctype), &field),
                    agg: Some(false),
                    class: Class::Field,
                    deferred: None,
                }));
            }
            return Err(invalid_argument(arg));
        }
        if py::is_digit(arg) {
            // `int(arg)`: nol di depan hilang.
            let digits = arg.trim_start_matches('0');
            let digits = if digits.is_empty() { "0" } else { digits };
            return Ok(Arg::Num(Num::Int(digits.to_owned())));
        }
        if super::fields::is_simple_field(arg)? {
            // `_check_function_field_permission`: `check_select_field_permission(engine.doctype, arg)`; K-M5-6: field
            // ber-mask ditolak (`FieldCx::check_function_field`).
            let doctype = self.cx.doctype.to_owned();
            self.cx.check_function_field(&doctype, arg).await?;
            return Ok(Arg::Expr(PExpr {
                term: Term::col(self.cx.table, arg),
                agg: Some(false),
                class: Class::Field,
                deferred: None,
            }));
        }
        Err(invalid_argument(arg))
    }
}

fn invalid_argument(arg: &str) -> QueryError {
    invalid(format!(
        "Invalid argument format: {arg}. Only quoted string literals or simple field names are allowed."
    ))
}

/// Operand operator: nilai mentah dibungkus `ValueWrapper` (str jadi parameter, angka/None literal).
fn operand(a: &Arg) -> Term {
    a.term()
}

/// `_validate_alias(alias)`.
fn validate_alias(alias: &Json) -> QueryResult<()> {
    let Json::String(s) = alias else {
        return Err(invalid("Alias must be a string"));
    };
    let stripped = karat_core::pystr::py_strip(s);
    if stripped.is_empty() {
        return Err(invalid("Empty alias is not allowed"));
    }
    if !super::fields::is_simple_field(stripped)? {
        return Err(invalid(format!(
            "Invalid alias format: {stripped}. Alias must be a simple identifier."
        )));
    }
    Ok(())
}

/// Hasil akhir satu field dict fungsi/operator untuk SELECT.
pub(crate) fn field_expr(expr: PExpr, alias: Option<String>) -> FieldExpr {
    FieldExpr {
        term: expr.term,
        alias: alias.map(|a| labels::ifnull_to_coalesce(&a)),
        aggregate: expr.agg,
        deferred: expr.deferred,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pesan_arity_seperti_cpython() {
        let sum = function_sig("SUM").unwrap();
        let e = |r: Option<QueryError>| match r {
            Some(QueryError::Raise { message, .. }) => message,
            other => format!("{other:?}"),
        };
        assert_eq!(
            e(arity_error(sum, 3)),
            "Sum.__init__() takes from 2 to 3 positional arguments but 4 were given"
        );
        assert_eq!(
            e(arity_error(function_sig("LOCATE").unwrap(), 1)),
            "Locate.__init__() missing 1 required positional argument: 'haystack'"
        );
        assert_eq!(
            e(arity_error(function_sig("IFNULL").unwrap(), 0)),
            "IfNull.__init__() missing 2 required positional arguments: 'condition' and 'term'"
        );
        assert_eq!(
            e(arity_error(function_sig("LOCATE").unwrap(), 3)),
            "Locate.__init__() takes 3 positional arguments but 4 were given"
        );
        assert_eq!(
            e(arity_error(function_sig("COUNT").unwrap(), 0)),
            "Count.__init__() missing 1 required positional argument: 'param'"
        );
        assert!(arity_error(function_sig("CONCAT").unwrap(), 9).is_none());
        assert_eq!(py_name_list(&["a", "b", "c"]), "'a', 'b', and 'c'");
    }

    #[test]
    fn is_aggregate_seperti_pypika() {
        assert_eq!(resolve_is_aggregate(&[Some(true), None]), Some(true));
        assert_eq!(
            resolve_is_aggregate(&[Some(true), Some(false)]),
            Some(false)
        );
        assert_eq!(resolve_is_aggregate(&[None, None]), None);
        assert_eq!(resolve_is_aggregate(&[]), None);
    }

    #[test]
    fn dict_fungsi_dan_operator() {
        let d = |v: Json| match v {
            Json::Object(m) => m,
            _ => Map::new(),
        };
        assert!(is_function_dict(&d(
            serde_json::json!({"COUNT": "*", "AS": "c"})
        )));
        assert!(!is_function_dict(&d(serde_json::json!({"count": "*"}))));
        assert!(!is_function_dict(&d(
            serde_json::json!({"COUNT": "*", "SUM": "x"})
        )));
        assert!(is_operator_dict(&d(
            serde_json::json!({"ADD": [1, 2], "as": "s"})
        )));
        assert!(!is_operator_dict(&d(serde_json::json!({}))));
    }

    #[test]
    fn alias_posisional_str_python() {
        assert_eq!(
            Arg::Num(Num::Bool(true)).alias_text().as_deref(),
            Some("True")
        );
        assert_eq!(
            Arg::Num(Num::Int("5".into())).alias_text().as_deref(),
            Some("5")
        );
        assert_eq!(
            Arg::Num(Num::Float(1e20)).alias_text().as_deref(),
            Some("1e+20")
        );
        assert_eq!(Arg::Str("x".into()).alias_text().as_deref(), Some("x"));
        assert_eq!(Arg::None.alias_text(), None);
    }
}
