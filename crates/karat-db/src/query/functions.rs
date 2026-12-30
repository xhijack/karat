//! Dict fields for SQL functions and arithmetic operators: `database/query.py:SQLFunctionParser` (`is_function_dict`,
//! `is_operator_dict`, `_extract_dict_components`, `parse_function`, `parse_operator`,
//! `_parse_and_validate_argument`, `_validate_string_argument`, `_validate_alias`,
//! `_check_function_field_permission`), FR-DB-2.
//!
//! - `FUNCTION_MAPPING` (17 functions) and `OPERATOR_MAPPING` (`ADD/SUB/MUL/DIV`). The 417 messages are exactly
//!   upstream's.
//! - The pypika/frappe class constructors are called with positional arguments, so a wrong argument count becomes a
//!   Python `TypeError` with the class name (`Sum.__init__() takes from 2 to 3 positional arguments but 4 were given`),
//!   and the second argument of a one-argument function becomes the **alias** (`{"SUM": ["qty", "'x'"]}` -> column `x`;
//!   an alias that is not str uses pypika's `str(x)`: `"rate"`, `5`, `MAX("rate")`). Observed in the oracle 8 Dec 2026.
//! - A str value becomes a bind parameter (`ParameterizedValueWrapper`); numbers, `True`/`False`, and `None` are
//!   written as literals ([`Term::Lit`]), so the MariaDB result type is the same (DECIMAL for `1.5`).
//! - `EXTRACT`: a first argument that is a string without quotes is a field name (permission path: 403 first, gaps C6).
//!   A pypika render error (`get_function_sql`: the field, then `",".join`) is deferred until the query runs
//!   ([`FieldExpr::deferred`]).
//! - pypika's `is_aggregate` (`resolve_is_aggregate`) is computed for the `_name_field_injected` 417 check.

use super::ast::{ArithOp, TableRef, Term};
use super::bounds::too_deep;
use super::fields::FieldCx;
use super::labels::{self, Style};
use super::py;
use super::{QueryError, QueryResult};
use karat_core::ExcType;
use karat_core::busy::Pace;
use karat_core::limits::QUERY_EXPR_DEPTH;
use serde_json::{Map, Value as Json};

/// Constructor signatures of the classes in `FUNCTION_MAPPING` (`inspect.signature(cls.__init__)` in the oracle).
#[derive(Debug)]
pub(crate) struct FnSig {
    /// Dict key = SQL function name.
    pub key: &'static str,
    /// `__qualname__` of the class (`_StandardTimestamp` for MariaDB's `functions.Timestamp`).
    class: &'static str,
    /// Positional parameters after `self`.
    params: &'static [&'static str],
    required: usize,
    /// Index of the `alias` parameter; None = the alias only comes through `**kwargs`.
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

/// Keys other than `as` (case insensitive).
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

/// Python number from `json.loads` (int, float, bool).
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

    /// `ValueWrapper.get_value_sql`: bool -> `true`/`false`, numbers `str(x)`.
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

/// Class of the parsed pypika object (for the message `TypeError ... expected str instance, X found`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// `Field` (`JSON.value` = None).
    Field,
    Func(&'static str),
    Arith,
}

/// Parsed pypika expression.
#[derive(Debug)]
pub(crate) struct PExpr {
    term: Term,
    /// `is_aggregate` pypika.
    agg: Option<bool>,
    class: Class,
    /// Render error (`get_sql`) that appears when the query runs.
    deferred: Option<(ExcType, String)>,
}

/// Result of `_parse_and_validate_argument`.
#[derive(Debug)]
pub(crate) enum Arg {
    Num(Num),
    /// Quoted literal (content without the quotes).
    Str(String),
    None,
    /// `Star()` (`COUNT(*)`).
    Star,
    Expr(PExpr),
}

impl Arg {
    /// `Term.wrap_constant(arg)` in `Function.__init__`/`ValueWrapper` in operators.
    fn into_term(self) -> Term {
        match self {
            Arg::Num(n) => Term::Lit(n.sql()),
            Arg::Str(s) => Term::val(s),
            Arg::None => Term::Lit("null".into()),
            Arg::Star => Term::Star(None),
            Arg::Expr(e) => e.term,
        }
    }

    /// `is_aggregate` of an argument inside a function: `ValueWrapper` None, `NullValue`/`Field` False.
    fn agg_in_function(&self) -> Option<bool> {
        match self {
            Arg::Num(_) | Arg::Str(_) => None,
            Arg::None | Arg::Star => Some(false),
            Arg::Expr(e) => e.agg,
        }
    }

    /// `is_aggregate` of an operator operand: all raw values are wrapped in `ValueWrapper` (None).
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

    /// `format_quotes(alias, quote)` = `str(alias)` for a positional alias; None = no alias.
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

/// SELECT field from a function/operator dict.
#[derive(Debug, Clone)]
pub(crate) struct FieldExpr {
    pub term: Term,
    /// The dict's `as` alias or the positional alias (`str(x)`); None = the column name comes from the expression
    /// label.
    pub alias: Option<String>,
    pub aggregate: Option<bool>,
    /// Render error raised when the query runs (`query.get_sql`).
    pub deferred: Option<(ExcType, String)>,
}

/// List of names for CPython's `missing N required positional arguments` message.
fn py_name_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// CPython's `TypeError` for a wrong number of positional arguments to `cls.__init__`.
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

/// Python type name of an argument in the render `TypeError`/`AttributeError` message.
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

/// `func_class(*args)` for arguments that are already parsed.
fn construct(s: &'static FnSig, mut args: Vec<Arg>) -> QueryResult<(PExpr, Option<String>)> {
    if let Some(e) = arity_error(s, args.len()) {
        return Err(e);
    }
    let alias = s
        .alias_at
        .and_then(|i| args.get(i))
        .and_then(Arg::alias_text);
    if let Some(i) = s.alias_at {
        args.truncate(i);
    }
    let (term, agg, deferred) = match s.key {
        "COUNT" => {
            // `Count.__init__`: `param == "*"` (str) -> `Star()`.
            let param = match args.pop() {
                Some(Arg::Str(p)) if p == "*" => Arg::Star,
                Some(p) => p,
                None => Arg::None,
            };
            let deferred = param.deferred().cloned();
            (
                Term::Func {
                    name: s.key,
                    args: vec![param.into_term()],
                },
                Some(true),
                deferred,
            )
        }
        "EXTRACT" => extract(args)?,
        "TIMESTAMP" => {
            // `_StandardTimestamp(term, time=None)`: `time` None -> one argument.
            if matches!(args.get(1), Some(Arg::None)) {
                args.truncate(1);
            }
            func_of(s, args)
        }
        _ => func_of(s, args),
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

/// Deferred pypika render error (class, message).
type Deferred = (ExcType, String);

/// Expression from a constructor: the term, `is_aggregate`, the deferred render error.
type Built = (Term, Option<bool>, Option<Deferred>);

/// `Function(name, *args)`: arguments are wrapped by `wrap_constant`, `is_aggregate` from the arguments except for
/// aggregate classes.
fn func_of(s: &'static FnSig, args: Vec<Arg>) -> Built {
    let agg = if s.aggregate {
        Some(true)
    } else {
        let aggs: Vec<Option<bool>> = args.iter().map(Arg::agg_in_function).collect();
        resolve_is_aggregate(&aggs)
    };
    let deferred = args.iter().find_map(|a| a.deferred().cloned());
    (
        Term::Func {
            name: s.key,
            args: args.into_iter().map(Arg::into_term).collect(),
        },
        agg,
        deferred,
    )
}

/// `pypika.functions.Extract(date_part, field)`: `LiteralValue(date_part)` and the field in `FROM`.
fn extract(args: Vec<Arg>) -> QueryResult<Built> {
    let Ok([date_part, field]) = <[Arg; 2]>::try_from(args) else {
        return Err(QueryError::unsupported(
            "EXTRACT with another number of arguments",
        ));
    };
    // `get_function_sql`: `get_special_params_sql` (the field) first, then `",".join(args)`.
    let mut deferred = match &field {
        Arg::Star | Arg::Expr(_) => field.deferred().cloned(),
        other => Some((
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'get_sql'",
                arg_type_name(other)
            ),
        )),
    };
    let field_term = match field {
        Arg::Star | Arg::Expr(_) => field.into_term(),
        _ => Term::Lit("null".into()),
    };
    let unit = match &date_part {
        Arg::Str(u) => {
            if !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                u.clone()
            } else {
                // STUB S-QUERY-07: pypika inserts the `date_part` text into the SQL as it is (LiteralValue); Karat
                // only accepts a single word (D-6).
                return Err(QueryError::unsupported(format!(
                    "EXTRACT with a date_part that is not one word ({})",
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
            args: vec![Term::Lit(unit), field_term],
        },
        // `Function.is_aggregate` of `[LiteralValue]` (Term: False).
        Some(false),
        deferred,
    ))
}

/// Function or operator dict whose arguments are being parsed.
struct Open<'a> {
    head: Head,
    alias: Option<&'a Json>,
    rest: std::slice::Iter<'a, Json>,
    args: Vec<Arg>,
}

enum Head {
    /// `bare` = the argument is `None` (no arguments).
    Func {
        sig: &'static FnSig,
        bare: bool,
    },
    Op(ArithOp),
}

/// Parser of one dict field (the counterpart of `SQLFunctionParser(engine=self)`).
pub(crate) struct FnParser<'p, 'q> {
    pub cx: &'p mut FieldCx<'q>,
}

impl FnParser<'_, '_> {
    /// `_extract_dict_components(d, valid_keys, error_msg)`: name, alias, arguments; the alias is validated first.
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

    /// `parse_function(function_dict)` or `parse_operator(operator_dict)`. Nested dicts are kept on a heap stack,
    /// not by recursion, and are limited by [`QUERY_EXPR_DEPTH`].
    pub(crate) async fn parse(
        &mut self,
        d: &Map<String, Json>,
    ) -> QueryResult<(PExpr, Option<String>)> {
        let mut stack: Vec<Open<'_>> = Vec::new();
        let mut current = self.open(d)?;
        let mut pace = Pace::default();
        loop {
            pace.step().await;
            let Some(arg) = current.rest.next() else {
                let (expr, alias) = self.close(current)?;
                let Some(mut outer) = stack.pop() else {
                    return Ok((expr, alias));
                };
                outer.args.push(Arg::Expr(expr));
                current = outer;
                continue;
            };
            if let Json::Object(d) = arg {
                if !is_function_dict(d) && !is_operator_dict(d) {
                    return Err(invalid(
                        "Invalid nested expression: dictionary must represent a function or operator",
                    ));
                }
                if stack.len() + 2 > QUERY_EXPR_DEPTH {
                    return Err(too_deep());
                }
                let inner = self.open(d)?;
                stack.push(std::mem::replace(&mut current, inner));
                continue;
            }
            let function = match current.head {
                Head::Func { sig, .. } => Some(sig.key),
                Head::Op(_) => None,
            };
            let arg = self.parse_argument(arg, function).await?;
            current.args.push(arg);
        }
    }

    /// Start of `parse_function`/`parse_operator`: the name, alias, and shape of the arguments.
    fn open<'a>(&mut self, d: &'a Map<String, Json>) -> QueryResult<Open<'a>> {
        let (name, alias, args) = Self::components(d)?;
        if is_operator_dict(d) {
            let op =
                operator(name).ok_or_else(|| invalid(format!("Unsupported operator: {name}")))?;
            return match args {
                Json::Array(items) if items.len() == 2 => {
                    self.cx.parts.take(2)?;
                    Ok(Open {
                        head: Head::Op(op),
                        alias,
                        rest: items.iter(),
                        args: Vec::with_capacity(2),
                    })
                }
                _ => Err(invalid(format!(
                    "Operator {name} requires exactly 2 arguments (left and right operands)"
                ))),
            };
        }
        let sig = function_sig(name).ok_or_else(|| {
            invalid(format!(
                "Unsupported function or invalid field name: {name}"
            ))
        })?;
        let items = match args {
            Json::String(_) | Json::Number(_) | Json::Bool(_) => std::slice::from_ref(args),
            Json::Array(items) => items,
            Json::Null => &[],
            Json::Object(_) => {
                return Err(invalid(format!(
                    "Invalid function argument type: {}. Only strings, numbers, lists, and None are allowed.",
                    py::type_name(args)
                )));
            }
        };
        self.cx.parts.take(items.len())?;
        Ok(Open {
            head: Head::Func {
                sig,
                bare: args.is_null(),
            },
            alias,
            rest: items.iter(),
            args: Vec::with_capacity(items.len()),
        })
    }

    /// End of `parse_function`/`parse_operator`: the pypika object from the parsed arguments.
    fn close(&mut self, open: Open<'_>) -> QueryResult<(PExpr, Option<String>)> {
        let Open {
            head, alias, args, ..
        } = open;
        let (expr, positional) = match head {
            Head::Func { sig, bare } => match construct(sig, args) {
                Ok(v) => v,
                Err(QueryError::Raise {
                    exc: ExcType::TypeError,
                    ..
                }) if bare => {
                    return Err(invalid(format!(
                        "Function {} requires arguments but none were provided",
                        sig.key
                    )));
                }
                Err(e) => return Err(e),
            },
            Head::Op(op) => (arithmetic(op, args)?, None),
        };
        Ok(self.finish(expr, alias, positional))
    }

    /// The `as` alias (`function_call.as_(alias)`, stored in `function_aliases`) beats the positional alias.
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

    /// `_parse_and_validate_argument(arg, function_name)` for arguments other than dicts.
    async fn parse_argument(
        &mut self,
        arg: &Json,
        function: Option<&'static str>,
    ) -> QueryResult<Arg> {
        match arg {
            Json::Number(_) | Json::Bool(_) => Num::from_json(arg)
                .map(Arg::Num)
                .ok_or_else(|| QueryError::unsupported("function argument number")),
            Json::String(s) => self.validate_string_argument(s, function).await,
            Json::Null => Ok(Arg::None),
            Json::Array(_) | Json::Object(_) => Err(invalid(format!(
                "Invalid argument type: {}. Only strings, numbers, dicts, and None are allowed.",
                py::type_name(arg)
            ))),
        }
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
                // `check_select_field_permission(table_name, field_name)`, then `Table(f"tab{dt}")[f]`; K-M5-6: a
                // masked field is rejected (`FieldCx::check_function_field`).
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
            // `int(arg)`: leading zeros disappear.
            let digits = arg.trim_start_matches('0');
            let digits = if digits.is_empty() { "0" } else { digits };
            return Ok(Arg::Num(Num::Int(digits.to_owned())));
        }
        if super::fields::is_simple_field(arg)? {
            // `_check_function_field_permission`: `check_select_field_permission(engine.doctype, arg)`; K-M5-6: a
            // masked field is rejected (`FieldCx::check_function_field`).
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

/// `ArithmeticExpression(operator, left, right)`: raw values are wrapped in `ValueWrapper` (str becomes a parameter,
/// numbers/None literals).
fn arithmetic(op: ArithOp, args: Vec<Arg>) -> QueryResult<PExpr> {
    let Ok([left, right]) = <[Arg; 2]>::try_from(args) else {
        return Err(QueryError::unsupported("operator without two operands"));
    };
    let agg = resolve_is_aggregate(&[left.agg_in_operator(), right.agg_in_operator()]);
    let deferred = left
        .deferred()
        .cloned()
        .or_else(|| right.deferred().cloned());
    Ok(PExpr {
        term: Term::Arith {
            op,
            l: Box::new(left.into_term()),
            r: Box::new(right.into_term()),
        },
        agg,
        class: Class::Arith,
        deferred,
    })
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

/// Final result of one function/operator dict field for SELECT.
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
    fn arity_messages_like_cpython() {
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
    fn is_aggregate_like_pypika() {
        assert_eq!(resolve_is_aggregate(&[Some(true), None]), Some(true));
        assert_eq!(
            resolve_is_aggregate(&[Some(true), Some(false)]),
            Some(false)
        );
        assert_eq!(resolve_is_aggregate(&[None, None]), None);
        assert_eq!(resolve_is_aggregate(&[]), None);
    }

    #[test]
    fn function_and_operator_dicts() {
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
    fn positional_alias_python_str() {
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
