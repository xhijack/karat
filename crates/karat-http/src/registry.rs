//! Method registry (FR-API-3) and the mounting points for feature crates.
//!
//! Counterpart of `@frappe.whitelist(allow_guest, xss_safe, methods)` (`frappe/__init__.py:whitelist`) with the
//! argument binding of `frappe/__init__.py:get_newargs` and the type validation of
//! `frappe/utils/typing_validations.py:transform_parameter_types` (pydantic lax mode).
//!
//! A feature crate exports `pub fn register(reg: &mut Registry)`; `karat-cli` calls all of them.

use crate::bridge::{ApiHandler, AuthEvents, Endpoint, MigrationGate, PermBridge, RealtimeSink};
use crate::session::SessionLayer;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::Arc;

/// The result of a whitelisted method: `Some(v)` becomes `{"message": v}`, `None` means no `message`.
pub type MethodResult = Result<Option<Json>, FrappeError>;

/// Method handler. How to write one:
///
/// ```text
/// fn get_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
///     Box::pin(async move { Ok(Some(json!(3))) })
/// }
/// ```
pub type MethodHandler = for<'a> fn(&'a mut Ctx, Args) -> BoxFuture<'a, MethodResult>;

/// The gate for Server Scripts of type API (`handler.py:execute_cmd` 73-75, `api/v2.py:handle_rpc_call` 42-44), called
/// with the `cmd` after override and before `get_attr`: `Err` if there is an active API Server Script for `cmd`. The
/// implementation is in `karat-doc` (`server_script::api_gate`), installed by the composition because `karat-http` is
/// below it.
pub type ApiGate = for<'a> fn(&'a mut Ctx, &'a str) -> BoxFuture<'a, Result<(), FrappeError>>;

/// Web page handler (the `website.serve.get_response` branch for GET/HEAD/POST outside `/api`).
pub type WebHandler =
    for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>>;

/// The set of allowed HTTP methods (`allowed_http_methods_for_whitelisted_func`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodSet(u16);

impl MethodSet {
    pub const GET: MethodSet = MethodSet(1);
    pub const POST: MethodSet = MethodSet(1 << 1);
    pub const PUT: MethodSet = MethodSet(1 << 2);
    pub const DELETE: MethodSet = MethodSet(1 << 3);
    pub const PATCH: MethodSet = MethodSet(1 << 4);
    pub const QUERY: MethodSet = MethodSet(1 << 5);
    pub const HEAD: MethodSet = MethodSet(1 << 6);
    pub const OPTIONS: MethodSet = MethodSet(1 << 7);
    /// Default `@whitelist()`: `("GET", "POST", "PUT", "DELETE", "QUERY")`.
    pub const DEFAULT: MethodSet = MethodSet(1 | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 5));

    const NAMES: [(&'static str, MethodSet); 8] = [
        ("GET", Self::GET),
        ("POST", Self::POST),
        ("PUT", Self::PUT),
        ("DELETE", Self::DELETE),
        ("PATCH", Self::PATCH),
        ("QUERY", Self::QUERY),
        ("HEAD", Self::HEAD),
        ("OPTIONS", Self::OPTIONS),
    ];

    /// `@whitelist(methods=[...])`: GET without QUERY adds QUERY. Unknown names are ignored
    /// (they never match a request, same as upstream).
    pub fn from_names(names: &[&str]) -> MethodSet {
        let mut bits = 0;
        for n in names {
            if let Some((_, m)) = Self::NAMES.iter().find(|(name, _)| name == n) {
                bits |= m.0;
            }
        }
        if bits & Self::GET.0 != 0 {
            bits |= Self::QUERY.0;
        }
        MethodSet(bits)
    }

    /// `request.method in allowed_methods`.
    pub fn allows(self, method: &str) -> bool {
        Self::NAMES
            .iter()
            .any(|(name, m)| *name == method && self.0 & m.0 != 0)
    }
}

/// Parameter annotation types (the subset that Karat handlers use). Validation follows pydantic lax mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamType {
    /// Without an annotation: not validated.
    Any,
    Str,
    Int,
    Float,
    /// `bool` with `SLACK_DICT`: `int | bool | float`.
    Bool,
    Dict,
    List,
    /// `int | bool` (e.g. `getdoctype(with_parent: int | bool = False)`): pydantic smart union in lax mode, `int`
    /// is tried first (`"1"`, `"1.0"`, `" 1 "` -> 1), then `bool` (`"true"`, `"yes"`, `"on"`, ...).
    IntOrBool,
    /// `str | list[dict[str, Any]]` (e.g. `route_history.deferred_insert(routes)`): a string as is, or a list in which
    /// every element is a JSON object (JSON keys are always strings). Anything else is rejected with the outer value
    /// type.
    StrOrListOfDict,
    /// `str | int` (e.g. `getdoc(name: str | int)`): pydantic smart union in lax mode. Strings as is, ints as is, whole
    /// floats inside the int64 range and bools become int; fractional floats, floats outside int64, lists, dicts, and
    /// None are rejected (checked against the oracle: `1.5`, `1e30`, `[]`, `{}`, `None` rejected; `100.0` -> 100,
    /// `True` -> 1, `"1"` -> `"1"`).
    StrOrInt,
    /// A general union `a | b | ...` (`TypeAdapter(a | b)`, pydantic smart union, lax mode). The members are first
    /// tried strict in order, then lax in order; the type text in messages = the members joined with ` | ` (Python 3.14
    /// str of `types.UnionType`). The coercion table was checked against the oracle's pydantic (docs/m2/api.md 2.5).
    Union(&'static [Atom]),
}

/// A pydantic union member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Atom {
    /// `str`: only strings (even lax does not accept numbers or bools).
    Str,
    /// `int`: strict only int; lax bool -> 0/1, whole floats inside the int64 range, numeric strings (`" 1 "`,
    /// `"1.0"`).
    Int,
    /// `bool`: strict only bool; lax int/float 0/1, strings `0/1/true/false/yes/no/on/off/t/f/y/n` (no strip).
    Bool,
    /// `None`.
    None,
    /// `list` without parameters.
    List,
    /// `list[a | b]`: every element is validated by the inner union.
    ListOf(&'static [Atom]),
    /// `dict[str, typing.Any]` (JSON keys are always strings).
    DictStrAny,
    /// `dict` without parameters; only its type text differs from [`Atom::DictStrAny`].
    Dict,
    /// `tuple` without parameters (`tuple[Any, ...]`, K-M5-8; e.g. `test_password_strength(user_data: tuple | None)`):
    /// strict only accepts `tuple` instances (a JSON value is never a tuple), lax accepts a `list` and turns it into a
    /// tuple; text, numbers, bools, and dicts are rejected (checked against the oracle, 15 Dec 2026: `["x"]`, `[]`,
    /// `[[1, 2], {"a": 1}]` accepted; `"x"`, `1`, `1.5`, `true`, `{}`, `{"a": 1}` `FrappeTypeError`). The content is
    /// not validated; the value stays a JSON array.
    Tuple,
}

impl Atom {
    fn display(self) -> String {
        match self {
            Atom::Str => "str".into(),
            Atom::Int => "int".into(),
            Atom::Bool => "bool".into(),
            Atom::None => "None".into(),
            Atom::List => "list".into(),
            Atom::ListOf(inner) => format!("list[{}]", union_display(inner)),
            Atom::DictStrAny => "dict[str, typing.Any]".into(),
            Atom::Dict => "dict".into(),
            Atom::Tuple => "tuple".into(),
        }
    }

    /// Validate one member; `strict` = the first pass of the smart union.
    fn validate(self, v: &Json, strict: bool) -> Option<Json> {
        match self {
            Atom::Str => v.is_string().then(|| v.clone()),
            Atom::None => v.is_null().then_some(Json::Null),
            Atom::List => v.is_array().then(|| v.clone()),
            Atom::ListOf(inner) => {
                let Json::Array(items) = v else {
                    return None;
                };
                items
                    .iter()
                    .map(|it| validate_union(inner, it))
                    .collect::<Option<Vec<Json>>>()
                    .map(Json::Array)
            }
            Atom::DictStrAny | Atom::Dict => v.is_object().then(|| v.clone()),
            // pydantic-core `TupleValidator`: strict = only `PyTuple`; lax also lists (and sets/deques/generators,
            // which JSON cannot represent).
            Atom::Tuple => (!strict && v.is_array()).then(|| v.clone()),
            Atom::Int => match v {
                Json::Number(n) if n.is_i64() || n.is_u64() => Some(v.clone()),
                _ if strict => None,
                Json::Bool(b) => Some(Json::from(i64::from(*b))),
                Json::Number(n) => n.as_f64().and_then(float_as_int).map(Json::from),
                Json::String(s) => lax_int_str(s).map(Json::from),
                _ => None,
            },
            Atom::Bool => match v {
                Json::Bool(_) => Some(v.clone()),
                _ if strict => None,
                Json::Number(n) => match n.as_f64() {
                    Some(0.0) => Some(Json::Bool(false)),
                    Some(1.0) => Some(Json::Bool(true)),
                    _ => None,
                },
                Json::String(s) => match s.to_ascii_lowercase().as_str() {
                    "0" | "false" | "no" | "off" | "f" | "n" => Some(Json::Bool(false)),
                    "1" | "true" | "yes" | "on" | "t" | "y" => Some(Json::Bool(true)),
                    _ => None,
                },
                _ => None,
            },
        }
    }
}

/// The union text as in Python 3.14 `str(a | b)`.
fn union_display(atoms: &[Atom]) -> String {
    atoms
        .iter()
        .map(|a| a.display())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Pydantic smart union: strict per member in order, then lax in order.
fn validate_union(atoms: &[Atom], v: &Json) -> Option<Json> {
    atoms
        .iter()
        .find_map(|a| a.validate(v, true))
        .or_else(|| atoms.iter().find_map(|a| a.validate(v, false)))
}

/// Lax `int` from a string: surrounding spaces are dropped, an integer or a decimal with a zero fraction (`"1.0"` ->
/// 1).
fn lax_int_str(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Ok(i) = t.parse::<i64>() {
        return Some(i);
    }
    if !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
        && let Ok(f) = t.parse::<f64>()
    {
        return float_as_int(f);
    }
    None
}

/// One parameter of a Python function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub ty: ParamType,
    /// Without a default value.
    pub required: bool,
    /// A parameter after `*` (keyword-only).
    pub keyword_only: bool,
    /// Default `None`: the effective type is `T | None` (pydantic accepts `None`, the error message writes `| None`).
    pub default_none: bool,
}

impl Param {
    /// A positional parameter without a default.
    pub const fn required(name: &'static str, ty: ParamType) -> Param {
        Param {
            name,
            ty,
            required: true,
            keyword_only: false,
            default_none: false,
        }
    }

    /// A parameter with default `None` (effective type `T | None`).
    pub const fn optional(name: &'static str, ty: ParamType) -> Param {
        Param {
            name,
            ty,
            required: false,
            keyword_only: false,
            default_none: true,
        }
    }

    /// A parameter with a default other than `None` whose type is covered by the annotation (e.g.
    /// `with_parent: int | bool = False`): not required, but `None` is rejected and the error message has no `| None`.
    pub const fn with_default(name: &'static str, ty: ParamType) -> Param {
        Param {
            name,
            ty,
            required: false,
            keyword_only: false,
            default_none: false,
        }
    }

    pub const fn keyword_only(mut self) -> Param {
        self.keyword_only = true;
        self
    }
}

/// Arguments already bound and coerced for one method call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args(pub Map<String, Json>);

impl Args {
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0.get(name)
    }

    /// A string value (None if absent, null, or not a string).
    pub fn str(&self, name: &str) -> Option<&str> {
        self.0.get(name).and_then(Json::as_str)
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        self.0.get(name).and_then(Json::as_i64)
    }

    /// Python truthiness (`bool(x)`), False if absent.
    pub fn truthy(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(karat_core::pystr::truthy)
    }

    pub fn into_map(self) -> Map<String, Json> {
        self.0
    }
}

/// The specification of one whitelisted method.
#[derive(Clone)]
pub struct MethodSpec {
    /// Dotted path, e.g. `frappe.desk.form.save.savedocs`.
    pub path: String,
    pub handler: MethodHandler,
    pub methods: MethodSet,
    pub allow_guest: bool,
    pub xss_safe: bool,
    pub params: Vec<Param>,
    /// The function has `**kwargs`: all `form_dict` keys are passed on.
    pub kwargs: bool,
    /// `fn.__module__` (default: the path without its last segment).
    pub py_module: String,
    /// `fn.__qualname__` (default: the last segment).
    pub py_name: String,
    /// A function without `@frappe.whitelist` that can still be called through v1: `handler.py:execute_cmd` skips
    /// `is_whitelisted`/`is_valid_http_method` if `method == run_doc_method`. Other paths (v2 `handle_rpc_call`)
    /// reject it with 403 `not whitelisted` for all users.
    pub unchecked: bool,
    /// The `@rate_limit(...)` decorator (`frappe/rate_limiter.py:rate_limit` 104-191, M5-D14), default `None`. Enforced
    /// by [`crate::rate_limit`] between [`MethodSpec::prepare_call`] and [`MethodSpec::finish_call`], both from HTTP
    /// (`pipeline.rs:call_whitelisted`) and for in-process `frappe.call` (`api::Dispatcher`).
    pub rate_limit: Option<RateLimit>,
}

impl std::fmt::Debug for MethodSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MethodSpec")
            .field("path", &self.path)
            .field("methods", &self.methods)
            .field("allow_guest", &self.allow_guest)
            .finish_non_exhaustive()
    }
}

impl MethodSpec {
    pub fn new(path: &str, handler: MethodHandler) -> Self {
        let (module, name) = path.rsplit_once('.').unwrap_or(("", path));
        Self {
            path: path.to_owned(),
            handler,
            methods: MethodSet::DEFAULT,
            allow_guest: false,
            xss_safe: false,
            params: Vec::new(),
            kwargs: false,
            py_module: module.to_owned(),
            py_name: name.to_owned(),
            unchecked: false,
            rate_limit: None,
        }
    }

    /// `@rate_limit(...)` (see [`RateLimit`]).
    pub fn rate_limit(mut self, rl: RateLimit) -> Self {
        self.rate_limit = Some(rl);
        self
    }

    /// See [`MethodSpec::unchecked`] (`handler.py:execute_cmd`: `if method != run_doc_method`).
    pub fn unchecked(mut self) -> Self {
        self.unchecked = true;
        self
    }

    /// `methods=[...]` (GET adds QUERY).
    pub fn methods(mut self, names: &[&str]) -> Self {
        self.methods = MethodSet::from_names(names);
        self
    }

    pub fn allow_guest(mut self) -> Self {
        self.allow_guest = true;
        self
    }

    pub fn xss_safe(mut self) -> Self {
        self.xss_safe = true;
        self
    }

    /// The function parameters in signature order.
    pub fn params(mut self, params: &[Param]) -> Self {
        self.params = params.to_vec();
        self
    }

    pub fn kwargs(mut self) -> Self {
        self.kwargs = true;
        self
    }

    /// `fn.__module__` if it differs from the path (a re-exported function, e.g. `frappe.utils.data`).
    pub fn py_module(mut self, module: &str) -> Self {
        self.py_module = module.to_owned();
        self
    }

    /// `get_newargs`, then `transform_parameter_types`, then the check for required arguments (Python TypeError).
    pub fn bind(&self, form_dict: &Map<String, Json>) -> Result<Args, FrappeError> {
        self.call_bind(Vec::new(), form_dict)
    }

    /// `frappe.call(fn, *args, **kwargs)` (`frappe/__init__.py:call`): `get_newargs` on `kwargs`, then the wrapper
    /// `validate_argument_types` (`typing_validations.py:transform_parameter_types`: positional arguments merged with
    /// kwargs, kwargs win, validated in signature order), then the CPython binding `fn(*args, **newargs)`:
    /// `got multiple values for argument` for a kwarg already bound positionally, then surplus positional arguments,
    /// then missing required arguments.
    pub fn call_bind(
        &self,
        args: Vec<Json>,
        kwargs: &Map<String, Json>,
    ) -> Result<Args, FrappeError> {
        let prepared = self.prepare_call(args, kwargs)?;
        self.finish_call(prepared)
    }

    /// Phase 1 of [`MethodSpec::call_bind`]: `get_newargs`, then the wrapper `validate_argument_types`
    /// (`typing_validations.py:transform_parameter_types`). The `@rate_limit` decorator (M5 S8,
    /// [`crate::rate_limit::bind_checked`]) checks the counter between this phase and [`MethodSpec::finish_call`],
    /// because `whitelist` puts the type validation outside `rate_limit.wrapper`
    /// (`frappe/__init__.py:whitelist.innerfn`).
    ///
    /// Positional arguments are mapped to names through `func.__code__.co_varnames[:co_argcount]` with
    /// `zip(..., strict=False)`: surplus positional arguments are not validated here (their CPython TypeError comes in
    /// phase 2). If the spec has `@rate_limit`, `func` is `rate_limit.wrapper(*args, **kwargs)` (`co_argcount` 0,
    /// `functools.wraps` does not copy `__code__`), so only kwargs are validated and positional arguments are passed on
    /// as they are.
    pub fn prepare_call(
        &self,
        args: Vec<Json>,
        kwargs: &Map<String, Json>,
    ) -> Result<PreparedCall, FrappeError> {
        let mut newargs: Map<String, Json> = if self.kwargs {
            kwargs.clone()
        } else {
            kwargs
                .iter()
                .filter(|(k, _)| self.params.iter().any(|p| p.name == k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        // "WARNING: This behaviour is now part of business logic in places, never remove."
        newargs.shift_remove("ignore_permissions");
        newargs.shift_remove("flags");

        let positional: Vec<&Param> = self.params.iter().filter(|p| !p.keyword_only).collect();
        // `arg_names` is empty for `rate_limit.wrapper` (see the doc above).
        let map_positional = self.rate_limit.is_none();
        let mut pos_args = args;
        if !(pos_args.is_empty() && newargs.is_empty()) {
            for p in &self.params {
                if p.ty == ParamType::Any {
                    continue;
                }
                let in_kwargs = newargs.contains_key(p.name);
                let pos_idx = positional
                    .iter()
                    .position(|q| q.name == p.name)
                    .filter(|i| map_positional && *i < pos_args.len());
                let value = match (in_kwargs, pos_idx) {
                    (true, _) => newargs.get(p.name),
                    (false, Some(i)) => pos_args.get(i),
                    (false, None) => None,
                };
                let Some(value) = value else {
                    continue;
                };
                match coerce(p, value) {
                    Ok(v) => {
                        if in_kwargs {
                            newargs.insert(p.name.to_owned(), v);
                        } else if let Some(i) = pos_idx {
                            pos_args[i] = v;
                        }
                    }
                    Err(()) => return Err(self.type_error(p, py_type_name(value))),
                }
            }
        }
        Ok(PreparedCall { pos_args, newargs })
    }

    /// Phase 2 of [`MethodSpec::call_bind`]: the CPython binding `fn(*args, **newargs)` in the order of
    /// `ceval.c:initialize_locals` (`got multiple values for argument`, then surplus positional arguments, then
    /// missing required arguments). Upstream runs it inside `rate_limit.wrapper`, after the counter is raised.
    pub fn finish_call(&self, prepared: PreparedCall) -> Result<Args, FrappeError> {
        let PreparedCall { pos_args, newargs } = prepared;
        let positional: Vec<&Param> = self.params.iter().filter(|p| !p.keyword_only).collect();
        let given = pos_args.len();
        // CPython binding: positional first (surplus ones are reported after keywords), then keywords.
        let mut bound: Map<String, Json> = Map::new();
        for (p, v) in positional.iter().zip(pos_args) {
            bound.insert(p.name.to_owned(), v);
        }
        for (k, v) in newargs {
            if bound.contains_key(&k) {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("{}() got multiple values for argument '{k}'", self.py_name),
                ));
            }
            bound.insert(k, v);
        }
        if given > positional.len() {
            let kwonly_given = self
                .params
                .iter()
                .filter(|p| p.keyword_only && bound.contains_key(p.name))
                .count();
            return Err(too_many_positional(
                &self.py_name,
                &positional,
                given,
                kwonly_given,
            ));
        }

        let missing_pos: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required && !p.keyword_only && !bound.contains_key(p.name))
            .map(|p| p.name)
            .collect();
        if !missing_pos.is_empty() {
            return Err(missing_error(&self.py_name, "positional", &missing_pos));
        }
        let missing_kw: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required && p.keyword_only && !bound.contains_key(p.name))
            .map(|p| p.name)
            .collect();
        if !missing_kw.is_empty() {
            return Err(missing_error(&self.py_name, "keyword-only", &missing_kw));
        }
        Ok(Args(bound))
    }

    /// `raise_type_error(func, arg, type, value)`: `FrappeTypeError` with the name of the value type `value_type`
    /// (`qualified_name(type(value))`, e.g. `frappe.types.frappedict._dict` for the result of `frappe.parse_json`).
    pub fn type_error(&self, p: &Param, value_type: &str) -> FrappeError {
        FrappeError::new(
            ExcType::FrappeTypeError,
            format!(
                "Argument '{}' in '{}.{}' should be of type '{}' but got '{}' instead.",
                p.name,
                self.py_module,
                self.py_name,
                type_display(p),
                value_type
            ),
        )
    }

    /// The parameter named `name`.
    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == name)
    }
}

/// `TypeError: f() takes 2 positional arguments but 3 were given` (CPython `ceval.c:too_many_positional`):
/// `from A to N` if there are positional parameters with a default, ` (and K keyword-only argument[s])` if keyword-only
/// ones are already bound, `was` only for one argument without keyword-only ones.
fn too_many_positional(
    fn_name: &str,
    positional: &[&Param],
    given: usize,
    kwonly_given: usize,
) -> FrappeError {
    let argcount = positional.len();
    let defcount = positional.iter().filter(|p| !p.required).count();
    let (sig, plural) = if defcount > 0 {
        (
            format!("from {} to {argcount}", argcount.saturating_sub(defcount)),
            true,
        )
    } else {
        (argcount.to_string(), argcount != 1)
    };
    let kwonly_sig = if kwonly_given > 0 {
        format!(
            " positional argument{} (and {kwonly_given} keyword-only argument{})",
            if given != 1 { "s" } else { "" },
            if kwonly_given != 1 { "s" } else { "" }
        )
    } else {
        String::new()
    };
    FrappeError::new(
        ExcType::TypeError,
        format!(
            "{fn_name}() takes {sig} positional argument{} but {given}{kwonly_sig} {} given",
            if plural { "s" } else { "" },
            if given == 1 && kwonly_given == 0 {
                "was"
            } else {
                "were"
            }
        ),
    )
}

/// `TypeError: f() missing 2 required positional arguments: 'a' and 'b'` (CPython `missing_arguments`).
fn missing_error(fn_name: &str, kind: &str, names: &[&str]) -> FrappeError {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    let list = match quoted.len() {
        1 => quoted[0].clone(),
        2 => format!("{} and {}", quoted[0], quoted[1]),
        n => format!("{}, and {}", quoted[..n - 1].join(", "), quoted[n - 1]),
    };
    let plural = if names.len() == 1 { "" } else { "s" };
    FrappeError::new(
        ExcType::TypeError,
        format!(
            "{fn_name}() missing {} required {kind} argument{plural}: {list}",
            names.len()
        ),
    )
}

/// `qualified_name(type(value))`.
fn py_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// The type text in FrappeTypeError messages (Python 3.14 shows a Union as `a | b`).
fn type_display(p: &Param) -> String {
    let base = match p.ty {
        ParamType::Any => "Any",
        ParamType::Str => "str",
        ParamType::Int => "int",
        ParamType::Float => "float",
        ParamType::Bool => "int | bool | float",
        ParamType::Dict => "dict",
        ParamType::List => "list",
        ParamType::IntOrBool => "int | bool",
        ParamType::StrOrListOfDict => "str | list[dict[str, typing.Any]]",
        ParamType::StrOrInt => "str | int",
        ParamType::Union(atoms) => return with_none(union_display(atoms), p.default_none),
    };
    with_none(base.to_owned(), p.default_none)
}

fn with_none(base: String, default_none: bool) -> String {
    if default_none {
        format!("{base} | None")
    } else {
        base
    }
}

/// Pydantic lax validation for the type subset; `Err(())` if the value cannot be coerced.
fn coerce(p: &Param, v: &Json) -> Result<Json, ()> {
    if v.is_null() && p.default_none {
        return Ok(Json::Null);
    }
    match p.ty {
        ParamType::Any => Ok(v.clone()),
        ParamType::Str => match v {
            Json::String(_) => Ok(v.clone()),
            _ => Err(()),
        },
        ParamType::Int => match v {
            Json::Number(n) if n.is_i64() || n.is_u64() => Ok(v.clone()),
            Json::Number(n) => match n.as_f64() {
                Some(f) if f.fract() == 0.0 && f.is_finite() => Ok(Json::from(f as i64)),
                _ => Err(()),
            },
            Json::Bool(b) => Ok(Json::from(i64::from(*b))),
            Json::String(s) => s.trim().parse::<i64>().map(Json::from).map_err(|_| ()),
            _ => Err(()),
        },
        ParamType::Float => match v {
            Json::Number(n) => n
                .as_f64()
                .and_then(serde_json::Number::from_f64)
                .map(Json::Number)
                .ok_or(()),
            Json::Bool(b) => Ok(Json::from(if *b { 1.0 } else { 0.0 })),
            Json::String(s) => s
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Json::Number)
                .ok_or(()),
            _ => Err(()),
        },
        ParamType::Bool => match v {
            Json::Bool(_) | Json::Number(_) => Ok(v.clone()),
            Json::String(s) => {
                let t = s.trim();
                if let Ok(i) = t.parse::<i64>() {
                    return Ok(Json::from(i));
                }
                match t.to_ascii_lowercase().as_str() {
                    "true" | "yes" | "on" | "t" | "y" => Ok(Json::Bool(true)),
                    "false" | "no" | "off" | "f" | "n" => Ok(Json::Bool(false)),
                    _ => t
                        .parse::<f64>()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map(Json::Number)
                        .ok_or(()),
                }
            }
            _ => Err(()),
        },
        ParamType::Dict => match v {
            Json::Object(_) => Ok(v.clone()),
            _ => Err(()),
        },
        ParamType::List => match v {
            Json::Array(_) => Ok(v.clone()),
            _ => Err(()),
        },
        ParamType::IntOrBool => coerce_int_or_bool(v),
        ParamType::StrOrListOfDict => match v {
            Json::String(_) => Ok(v.clone()),
            Json::Array(items) if items.iter().all(Json::is_object) => Ok(v.clone()),
            _ => Err(()),
        },
        ParamType::StrOrInt => match v {
            Json::String(_) => Ok(v.clone()),
            Json::Bool(b) => Ok(Json::from(i64::from(*b))),
            Json::Number(n) if n.is_i64() || n.is_u64() => Ok(v.clone()),
            Json::Number(n) => n.as_f64().and_then(float_as_int).map(Json::from).ok_or(()),
            _ => Err(()),
        },
        ParamType::Union(atoms) => validate_union(atoms, v).ok_or(()),
    }
}

/// pydantic-core `float_as_int` (lax `int` from float): finite, without a fraction, and inside the int64 range
/// (`i64::MIN < f < i64::MAX`, otherwise `int_parsing_size`).
fn float_as_int(f: f64) -> Option<i64> {
    // The bounds are compared as f64 like pydantic-core; `as` does not truncate because f is inside the range.
    let ok = f.is_finite() && f.fract() == 0.0 && (i64::MIN as f64) < f && f < (i64::MAX as f64);
    ok.then_some(f as i64)
}

/// `TypeAdapter(int | bool)` lax (checked against the oracle: `"1"`->1, `"1.0"`->1, `" 1 "`->1,
/// `"true"`/`"yes"`/`"on"`->True, `"1.5"`/`""`/`"abc"`/`None` rejected, `1.0`->1, `True`->True).
fn coerce_int_or_bool(v: &Json) -> Result<Json, ()> {
    match v {
        Json::Bool(_) => Ok(v.clone()),
        Json::Number(n) if n.is_i64() || n.is_u64() => Ok(v.clone()),
        Json::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.is_finite() => Ok(Json::from(f as i64)),
            _ => Err(()),
        },
        Json::String(s) => {
            let t = s.trim();
            if let Ok(i) = t.parse::<i64>() {
                return Ok(Json::from(i));
            }
            if let Ok(f) = t.parse::<f64>()
                && f.is_finite()
                && f.fract() == 0.0
                && !t.is_empty()
                && t.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
            {
                return Ok(Json::from(f as i64));
            }
            match t.to_ascii_lowercase().as_str() {
                "true" | "yes" | "on" | "t" | "y" => Ok(Json::Bool(true)),
                "false" | "no" | "off" | "f" | "n" => Ok(Json::Bool(false)),
                _ => Err(()),
            }
        }
        _ => Err(()),
    }
}

/// A callable `limit` (`limit()` is called on every request, e.g. `get_password_reset_limit`).
pub type RateLimitFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<u64, FrappeError>>;

/// The `limit` argument of the `rate_limit` decorator: `int | Callable`.
#[derive(Clone, Copy)]
pub enum Limit {
    Fixed(u64),
    Dynamic(RateLimitFn),
}

impl std::fmt::Debug for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Limit::Fixed(n) => f.debug_tuple("Fixed").field(n).finish(),
            Limit::Dynamic(_) => f.write_str("Dynamic(..)"),
        }
    }
}

/// The arguments of the decorator
/// `rate_limit(key=None, limit=5, seconds=24*60*60, methods="ALL", ip_based=True, endpoint=None, user_based=False)`
/// (`frappe/rate_limiter.py` 104-112). Skeleton S1 (M5-D1 e); enforcement S8.
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    /// `key`: the name of the `form_dict` argument that is part of the identity.
    pub key: Option<&'static str>,
    pub limit: Limit,
    /// `seconds` (the window, also the suffix of the cache key).
    pub seconds: u64,
    /// `methods`: `None` = `"ALL"`, otherwise a list of uppercase HTTP methods.
    pub methods: Option<&'static [&'static str]>,
    pub ip_based: bool,
    pub user_based: bool,
    /// `endpoint`: the counter name if it is not `"<fn.__module__>.<fn.__qualname__>"`.
    pub endpoint: Option<&'static str>,
}

/// The result of phase 1 [`MethodSpec::prepare_call`] (positional arguments and `newargs` with validated types), the
/// input of phase 2 [`MethodSpec::finish_call`]. M5 S8.
#[derive(Debug, Clone)]
pub struct PreparedCall {
    pos_args: Vec<Json>,
    newargs: Map<String, Json>,
}

impl Default for RateLimit {
    /// The default values of the `rate_limit` signature (`limit=5`, `seconds=86400`, `methods="ALL"`, `ip_based=True`).
    fn default() -> Self {
        Self {
            key: None,
            limit: Limit::Fixed(5),
            seconds: 24 * 60 * 60,
            methods: None,
            ip_based: true,
            user_based: false,
            endpoint: None,
        }
    }
}

/// Queue job handler: `frappe.call(method, **kwargs)` in `execute_job` (`utils/background_jobs.py` 179-261).
/// `Some(v)` = the return value (the RQ result, also the value of `enqueue(now=True)`).
pub type JobHandler =
    for<'a> fn(&'a mut Ctx, Map<String, Json>) -> BoxFuture<'a, Result<Option<Json>, FrappeError>>;

/// The specification of one job that the worker may run (M5-D1 a; counterpart of the dotted path that `execute_job`
/// imports). Skeleton S1; first user S5.
#[derive(Clone)]
pub struct JobSpec {
    /// The dotted path of the method, e.g. `frappe.desk.reportview.delete_bulk`.
    pub method: String,
    pub handler: JobHandler,
}

impl JobSpec {
    pub fn new(method: &str, handler: JobHandler) -> Self {
        Self {
            method: method.to_owned(),
            handler,
        }
    }
}

impl std::fmt::Debug for JobSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobSpec")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// Path matcher for web pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebMatch {
    /// An exact path, e.g. `/login`.
    Exact(String),
    /// A prefix, e.g. `/desk/` (catches all sub-paths).
    Prefix(String),
    /// All GET/HEAD/POST paths that match no other route (the website renderer).
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("method {0} registered twice")]
    DuplicateMethod(String),
    #[error("job {0} registered twice")]
    DuplicateJob(String),
    #[error("JobQueue installed twice")]
    DuplicateJobQueue,
    #[error("SessionLayer installed twice")]
    DuplicateSessionLayer,
    /// Without a `SessionLayer` there are no sessions, cookies, or login; `karat serve` installs
    /// `karat_auth::AuthLayer`.
    #[error("SessionLayer is not installed (karat_auth::register)")]
    MissingSessionLayer,
    /// GET/HEAD/POST outside `/api` always goes to the website renderer (`app.py:application` ->
    /// `website.serve.get_response`); `karat serve` installs `karat_desk::www` as `WebMatch::Any`.
    #[error("website renderer (WebMatch::Any) is not installed (karat_desk::register)")]
    MissingWebRenderer,
    #[error("web route {0:?} registered twice")]
    DuplicateWebRoute(WebMatch),
    #[error("PermBridge installed twice")]
    DuplicatePermBridge,
    #[error("AuthEvents installed twice")]
    DuplicateAuthEvents,
    #[error("RealtimeSink installed twice")]
    DuplicateRealtimeSink,
    #[error("Server Script API gate installed twice")]
    DuplicateApiGate,
    #[error("MigrationGate installed twice")]
    DuplicateMigrationGate,
    #[error("`karat execute` function {0} registered twice")]
    DuplicateCliFunction(String),
    #[error("API endpoint {0:?} registered twice")]
    DuplicateApiEndpoint(Endpoint),
    /// A REST read endpoint without a handler (`karat-desk` has not registered it).
    #[error("API endpoint {0:?} is not registered (karat_desk::register)")]
    MissingApiEndpoint(Endpoint),
}

/// Registry of methods, overrides, the session layer, and web page routes.
#[derive(Default)]
pub struct Registry {
    methods: HashMap<String, Arc<MethodSpec>>,
    /// `override_whitelisted_methods`: original method -> (app, replacement method), in registration order. App None
    /// applies to all sites.
    overrides: HashMap<String, Vec<(Option<String>, String)>>,
    session: Option<Arc<dyn SessionLayer>>,
    web: Vec<(WebMatch, WebHandler)>,
    perm_bridge: Option<Arc<dyn PermBridge>>,
    auth_events: Option<Arc<dyn AuthEvents>>,
    realtime_sink: Option<Arc<dyn RealtimeSink>>,
    api_endpoints: HashMap<Endpoint, ApiHandler>,
    jobs: HashMap<String, Arc<JobSpec>>,
    job_queue: Option<Arc<dyn karat_core::jobs::JobQueue>>,
    api_gate: Option<ApiGate>,
    migration_gate: Option<Arc<dyn MigrationGate>>,
    cli_functions: HashMap<String, MethodHandler>,
    errors: Vec<RegistryError>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("methods", &self.methods.len())
            .field("web", &self.web.len())
            .field("session", &self.session.is_some())
            .field("perm_bridge", &self.perm_bridge.is_some())
            .field("auth_events", &self.auth_events.is_some())
            .field("realtime_sink", &self.realtime_sink.is_some())
            .field("api_endpoints", &self.api_endpoints.len())
            .field("jobs", &self.jobs.len())
            .field("job_queue", &self.job_queue.is_some())
            .field("api_gate", &self.api_gate.is_some())
            .field("migration_gate", &self.migration_gate.is_some())
            .field("cli_functions", &self.cli_functions.len())
            .finish()
    }
}

impl Registry {
    /// A registry with the built-in methods of `karat-http` (`frappe.ping`).
    pub fn new() -> Self {
        let mut reg = Self::default();
        crate::builtin::register(&mut reg);
        reg
    }

    /// Register a method. Duplicates are recorded and fail [`crate::AppState::new`].
    pub fn method(&mut self, spec: MethodSpec) -> &mut Self {
        if self.methods.contains_key(&spec.path) {
            self.errors
                .push(RegistryError::DuplicateMethod(spec.path.clone()));
        } else {
            self.methods.insert(spec.path.clone(), Arc::new(spec));
        }
        self
    }

    /// Another name for the same method (e.g. `ping` in the `globals()` of `frappe/handler.py`).
    pub fn alias(&mut self, alias: &str, target: &str) -> &mut Self {
        if let Some(spec) = self.methods.get(target).cloned() {
            if self.methods.contains_key(alias) {
                self.errors
                    .push(RegistryError::DuplicateMethod(alias.to_owned()));
            } else {
                self.methods.insert(alias.to_owned(), spec);
            }
        }
        self
    }

    /// The `override_whitelisted_methods` hook for all sites.
    pub fn override_whitelisted_method(&mut self, from: &str, to: &str) -> &mut Self {
        self.push_override(None, from, to)
    }

    /// The `override_whitelisted_methods` hook of `app`: only applies to sites that have that app installed.
    pub fn app_override(&mut self, app: &str, from: &str, to: &str) -> &mut Self {
        self.push_override(Some(app.to_owned()), from, to)
    }

    fn push_override(&mut self, app: Option<String>, from: &str, to: &str) -> &mut Self {
        self.overrides
            .entry(from.to_owned())
            .or_default()
            .push((app, to.to_owned()));
        self
    }

    /// Install the session layer (`karat-auth`). Only one.
    pub fn session_layer(&mut self, layer: Arc<dyn SessionLayer>) -> &mut Self {
        if self.session.is_some() {
            self.errors.push(RegistryError::DuplicateSessionLayer);
        } else {
            self.session = Some(layer);
        }
        self
    }

    /// Install the permission bridge (`karat-perm`, M2-D7). Only one.
    pub fn perm_bridge(&mut self, bridge: Arc<dyn PermBridge>) -> &mut Self {
        if self.perm_bridge.is_some() {
            self.errors.push(RegistryError::DuplicatePermBridge);
        } else {
            self.perm_bridge = Some(bridge);
        }
        self
    }

    /// Install the writer of authentication events (Activity Log, `karat-doc`, M2-D7). Only one.
    pub fn auth_events(&mut self, events: Arc<dyn AuthEvents>) -> &mut Self {
        if self.auth_events.is_some() {
            self.errors.push(RegistryError::DuplicateAuthEvents);
        } else {
            self.auth_events = Some(events);
        }
        self
    }

    /// Install the realtime sink (`karat-realtime`, M4-D1). Only one; without it
    /// [`crate::bridge::realtime_sink`] uses [`crate::after_commit::DiscardSink`].
    pub fn realtime_sink(&mut self, sink: Arc<dyn RealtimeSink>) -> &mut Self {
        if self.realtime_sink.is_some() {
            self.errors.push(RegistryError::DuplicateRealtimeSink);
        } else {
            self.realtime_sink = Some(sink);
        }
        self
    }

    /// Register a REST endpoint handler (`/api/resource`, `/api/v2/...`). Duplicates are recorded.
    pub fn api_endpoint(&mut self, endpoint: Endpoint, handler: ApiHandler) -> &mut Self {
        match self.api_endpoints.entry(endpoint) {
            std::collections::hash_map::Entry::Occupied(_) => self
                .errors
                .push(RegistryError::DuplicateApiEndpoint(endpoint)),
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(handler);
            }
        }
        self
    }

    pub fn get_perm_bridge(&self) -> Option<&Arc<dyn PermBridge>> {
        self.perm_bridge.as_ref()
    }

    pub fn get_auth_events(&self) -> Option<&Arc<dyn AuthEvents>> {
        self.auth_events.as_ref()
    }

    pub fn get_realtime_sink(&self) -> Option<&Arc<dyn RealtimeSink>> {
        self.realtime_sink.as_ref()
    }

    /// The registered handler for a REST endpoint; None = not ported yet (the router answers with a narrow stub).
    pub fn api_handler(&self, endpoint: Endpoint) -> Option<ApiHandler> {
        self.api_endpoints.get(&endpoint).copied()
    }

    /// Register a web page handler.
    pub fn web(&mut self, matcher: WebMatch, handler: WebHandler) -> &mut Self {
        if self.web.iter().any(|(m, _)| *m == matcher) {
            self.errors.push(RegistryError::DuplicateWebRoute(matcher));
        } else {
            self.web.push((matcher, handler));
        }
        self
    }

    pub fn get(&self, path: &str) -> Option<&Arc<MethodSpec>> {
        self.methods.get(path)
    }

    /// The last registered override of `cmd`, without looking at the apps installed on the site.
    pub fn resolve_override<'a>(&'a self, cmd: &'a str) -> &'a str {
        self.overrides
            .get(cmd)
            .and_then(|targets| targets.last())
            .map_or(cmd, |(_, to)| to.as_str())
    }

    /// There is an override for `cmd` in this binary, so the installed apps must be read for
    /// [`Registry::site_override`].
    pub(crate) fn has_override(&self, cmd: &str) -> bool {
        self.overrides.contains_key(cmd)
    }

    /// `frappe.override_whitelisted_method(cmd)` (`frappe/__init__.py`) on a site with the apps `installed`: the last
    /// override in the order of `installed_apps` (`get_hooks`), or `cmd` itself.
    pub fn site_override<'a>(&'a self, cmd: &'a str, installed: &[String]) -> &'a str {
        let Some(targets) = self.overrides.get(cmd) else {
            return cmd;
        };
        let of = |app: Option<&String>| targets.iter().rev().find(|(a, _)| a.as_ref() == app);
        installed
            .iter()
            .rev()
            .find_map(|app| of(Some(app)))
            .or_else(|| of(None))
            .map_or(cmd, |(_, to)| to.as_str())
    }

    /// A method is registered in the module `module` (`<module>.<function>`).
    pub(crate) fn has_module(&self, module: &str) -> bool {
        self.methods.keys().any(|path| {
            path.strip_prefix(module)
                .and_then(|rest| rest.strip_prefix('.'))
                .is_some_and(|rest| !rest.contains('.'))
        })
    }

    pub fn session(&self) -> Option<&Arc<dyn SessionLayer>> {
        self.session.as_ref()
    }

    /// The web handler for `path`: exact, then the longest prefix, then `Any`.
    pub fn web_handler(&self, path: &str) -> Option<WebHandler> {
        if let Some((_, h)) = self
            .web
            .iter()
            .find(|(m, _)| matches!(m, WebMatch::Exact(p) if p == path))
        {
            return Some(*h);
        }
        let best = self
            .web
            .iter()
            .filter_map(|(m, h)| match m {
                WebMatch::Prefix(p) if path.starts_with(p.as_str()) => Some((p.len(), *h)),
                _ => None,
            })
            .max_by_key(|(len, _)| *len);
        if let Some((_, h)) = best {
            return Some(h);
        }
        self.web
            .iter()
            .find(|(m, _)| *m == WebMatch::Any)
            .map(|(_, h)| *h)
    }

    /// The general website renderer (`WebMatch::Any`) is installed.
    pub fn has_web_renderer(&self) -> bool {
        self.web.iter().any(|(m, _)| *m == WebMatch::Any)
    }

    pub fn method_paths(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.methods.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    /// Register a queue job (M5-D1 a). Duplicates are recorded and fail [`crate::AppState::new`].
    pub fn job(&mut self, spec: JobSpec) -> &mut Self {
        if self.jobs.contains_key(&spec.method) {
            self.errors
                .push(RegistryError::DuplicateJob(spec.method.clone()));
        } else {
            self.jobs.insert(spec.method.clone(), Arc::new(spec));
        }
        self
    }

    /// The registered job for the dotted path `method` (used by the job executor and `enqueue(now=True)`).
    pub fn get_job(&self, method: &str) -> Option<&Arc<JobSpec>> {
        self.jobs.get(method)
    }

    /// All registered jobs (in no particular order). Used by the composition to build the queue (`karat_jobs`, S5),
    /// which keeps a copy of the job registry, so that the queue in `Registry` does not have to refer back to
    /// `AppState`.
    pub fn jobs(&self) -> impl Iterator<Item = &Arc<JobSpec>> {
        self.jobs.values()
    }

    /// Install the site's job queue (M5-D9 g; the pattern of [`Registry::realtime_sink`]): `karat-cli` installs the
    /// queue of `KARAT_JOBS_BACKEND` (`inline` S5; default `redis` since S10) and [`crate::bridge::install`] puts it in
    /// `ctx.ext` for every request and job `Ctx`, so that `Ctx::enqueue` (`frappe.enqueue`) reaches the queue.
    /// Duplicates are recorded.
    pub fn job_queue(&mut self, queue: Arc<dyn karat_core::jobs::JobQueue>) -> &mut Self {
        if self.job_queue.is_some() {
            self.errors.push(RegistryError::DuplicateJobQueue);
        } else {
            self.job_queue = Some(queue);
        }
        self
    }

    /// The job queue installed by [`Registry::job_queue`]; None in tests/routers without the `karat-cli` composition
    /// (`Ctx::enqueue` then fails with the typed composition error `karat_core::jobs::queue_missing`).
    pub fn get_job_queue(&self) -> Option<&Arc<dyn karat_core::jobs::JobQueue>> {
        self.job_queue.as_ref()
    }

    /// Install the Server Script API gate ([`ApiGate`]). Only one; duplicates are recorded.
    pub fn api_gate(&mut self, gate: ApiGate) -> &mut Self {
        if self.api_gate.is_some() {
            self.errors.push(RegistryError::DuplicateApiGate);
        } else {
            self.api_gate = Some(gate);
        }
        self
    }

    pub fn get_api_gate(&self) -> Option<ApiGate> {
        self.api_gate
    }

    /// Install the site gate ([`MigrationGate`]). Only one; duplicates are recorded.
    pub fn migration_gate(&mut self, gate: Arc<dyn MigrationGate>) -> &mut Self {
        if self.migration_gate.is_some() {
            self.errors.push(RegistryError::DuplicateMigrationGate);
        } else {
            self.migration_gate = Some(gate);
        }
        self
    }

    pub fn get_migration_gate(&self) -> Option<&Arc<dyn MigrationGate>> {
        self.migration_gate.as_ref()
    }

    /// A function that only `karat execute` can call (`frappe/commands/utils.py:execute`), not HTTP.
    /// Duplicates are recorded.
    pub fn cli_function(&mut self, path: &str, handler: MethodHandler) -> &mut Self {
        if self.cli_functions.contains_key(path) {
            self.errors
                .push(RegistryError::DuplicateCliFunction(path.to_owned()));
        } else {
            self.cli_functions.insert(path.to_owned(), handler);
        }
        self
    }

    pub fn get_cli_function(&self, path: &str) -> Option<MethodHandler> {
        self.cli_functions.get(path).copied()
    }

    /// Pending registration errors.
    pub fn take_errors(&mut self) -> Vec<RegistryError> {
        std::mem::take(&mut self.errors)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn noop<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
        Box::pin(async { Ok(None) })
    }

    fn job_noop<'a>(
        _ctx: &'a mut Ctx,
        _kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
        Box::pin(async { Ok(None) })
    }

    /// Skeleton M5-D1: an empty job registry, duplicates are recorded; `rate_limit` is `None` by default, and the
    /// decorator defaults.
    #[test]
    fn job_and_rate_limit_skeleton() {
        let mut reg = Registry::default();
        assert!(reg.get_job("frappe.x.job").is_none());
        reg.job(JobSpec::new("frappe.x.job", job_noop));
        reg.job(JobSpec::new("frappe.x.job", job_noop));
        assert_eq!(reg.get_job("frappe.x.job").unwrap().method, "frappe.x.job");
        assert_eq!(
            reg.take_errors(),
            [RegistryError::DuplicateJob("frappe.x.job".into())]
        );
        assert!(spec().rate_limit.is_none());
        let rl = RateLimit::default();
        assert!(matches!(rl.limit, Limit::Fixed(5)));
        assert_eq!(
            (rl.seconds, rl.ip_based, rl.user_based),
            (86400, true, false)
        );
        let s = spec().rate_limit(RateLimit {
            limit: Limit::Fixed(10),
            seconds: 3600,
            methods: Some(&["POST"]),
            ..RateLimit::default()
        });
        assert_eq!(s.rate_limit.map(|r| r.seconds), Some(3600));
    }

    #[test]
    fn override_per_site() {
        let mut reg = Registry::new();
        reg.override_whitelisted_method("a.semua", "x.dasar")
            .app_override("app_a", "a.semua", "app_a.pertama")
            .app_override("app_a", "a.semua", "app_a.kedua")
            .app_override("app_b", "a.semua", "app_b.one")
            .app_override("app_b", "b.hanya", "app_b.two");
        let site = |cmd: &str, apps: &[&str]| {
            let apps: Vec<String> = apps.iter().map(|a| (*a).to_owned()).collect();
            reg.site_override(cmd, &apps).to_owned()
        };
        assert_eq!(site("a.semua", &["frappe"]), "x.dasar");
        assert_eq!(site("a.semua", &["frappe", "app_a"]), "app_a.kedua");
        assert_eq!(site("a.semua", &["app_b", "app_a"]), "app_a.kedua");
        assert_eq!(site("a.semua", &["app_a", "app_b"]), "app_b.one");
        assert_eq!(site("b.hanya", &["frappe", "app_a"]), "b.hanya");
        assert_eq!(site("b.hanya", &["app_b"]), "app_b.two");
        assert_eq!(site("frappe.ping", &["app_b"]), "frappe.ping");
        assert!(reg.has_override("b.hanya") && !reg.has_override("frappe.ping"));
        assert_eq!(reg.resolve_override("a.semua"), "app_b.one");
        assert_eq!(reg.resolve_override("frappe.ping"), "frappe.ping");
    }

    #[test]
    fn registered_modules() {
        let mut reg = Registry::default();
        reg.method(MethodSpec::new("app_a.api.v1.hello", noop));
        assert!(reg.has_module("app_a.api.v1"));
        assert!(!reg.has_module("app_a.api") && !reg.has_module("app_a.api.v"));
    }

    /// M6 sections 6 and 9: one Server Script gate, CLI functions are separate from HTTP methods, duplicates are
    /// recorded.
    #[test]
    fn api_gate_and_cli_functions() {
        fn gate<'a>(_ctx: &'a mut Ctx, _cmd: &'a str) -> BoxFuture<'a, Result<(), FrappeError>> {
            Box::pin(async { Ok(()) })
        }
        let mut reg = Registry::default();
        assert!(reg.get_api_gate().is_none());
        reg.api_gate(gate).cli_function("app.x.f", noop);
        assert!(reg.get_api_gate().is_some());
        assert!(reg.get_cli_function("app.x.f").is_some());
        assert!(reg.get("app.x.f").is_none());
        reg.api_gate(gate).cli_function("app.x.f", noop);
        assert_eq!(
            reg.take_errors(),
            [
                RegistryError::DuplicateApiGate,
                RegistryError::DuplicateCliFunction("app.x.f".into())
            ]
        );
    }

    /// R0A-15: one site gate per registry, installed into the `Ctx` by `bridge::install`.
    #[test]
    fn single_site_gate() {
        struct Gate;
        impl MigrationGate for Gate {
            fn check<'a>(
                &'a self,
                _ctx: &'a mut Ctx,
            ) -> BoxFuture<'a, karat_core::FrappeResult<crate::bridge::GateState>> {
                Box::pin(async { Ok(crate::bridge::GateState::Open) })
            }
            fn state<'a>(
                &'a self,
                _ctx: &'a mut Ctx,
            ) -> BoxFuture<'a, Arc<karat_core::patch_state::MigrationState>> {
                Box::pin(async { Arc::default() })
            }
        }
        let mut reg = Registry::default();
        assert!(reg.get_migration_gate().is_none());
        reg.migration_gate(Arc::new(Gate))
            .migration_gate(Arc::new(Gate));
        assert!(reg.get_migration_gate().is_some());
        assert_eq!(reg.take_errors(), [RegistryError::DuplicateMigrationGate]);
    }

    /// M5-D9 g (S5): one job queue per registry (duplicates are recorded); `jobs()` returns all `JobSpec`.
    #[test]
    fn single_job_queue_and_job_list() {
        struct Q;
        impl karat_core::jobs::JobQueue for Q {
            fn enqueue<'a>(
                &'a self,
                _ctx: &'a mut Ctx,
                _req: karat_core::jobs::EnqueueRequest,
            ) -> BoxFuture<'a, karat_core::FrappeResult<Option<karat_core::jobs::JobId>>>
            {
                Box::pin(async { Ok(None) })
            }
            fn push<'a>(
                &'a self,
                _site: &'a karat_core::Site,
                _env: karat_core::jobs::JobEnvelope,
            ) -> BoxFuture<'a, karat_core::FrappeResult<()>> {
                Box::pin(async { Ok(()) })
            }
        }
        let mut reg = Registry::default();
        assert!(reg.get_job_queue().is_none());
        reg.job(JobSpec::new("frappe.x.a", job_noop));
        reg.job(JobSpec::new("frappe.x.b", job_noop));
        let mut names: Vec<&str> = reg.jobs().map(|j| j.method.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["frappe.x.a", "frappe.x.b"]);
        reg.job_queue(Arc::new(Q));
        assert!(reg.get_job_queue().is_some());
        reg.job_queue(Arc::new(Q));
        assert_eq!(reg.take_errors(), [RegistryError::DuplicateJobQueue]);
    }

    fn spec() -> MethodSpec {
        MethodSpec::new("frappe.client.get_count", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::optional("filters", ParamType::Any),
            Param::optional("limit", ParamType::Int),
        ])
    }

    fn form(v: Json) -> Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => Map::new(),
        }
    }

    #[test]
    fn method_set_get_adds_query() {
        let m = MethodSet::from_names(&["GET"]);
        assert!(m.allows("GET") && m.allows("QUERY") && !m.allows("POST"));
        let m = MethodSet::from_names(&["POST", "PUT"]);
        assert!(!m.allows("QUERY") && m.allows("PUT"));
        let d = MethodSet::DEFAULT;
        assert!(d.allows("QUERY") && d.allows("DELETE"));
        assert!(!d.allows("HEAD") && !d.allows("PATCH") && !d.allows("FOO"));
    }

    #[test]
    fn get_newargs_drops_unknown_keys() {
        let args = spec()
            .bind(&form(
                json!({"doctype": "User", "x": 1, "flags": 1, "cmd": "c"}),
            ))
            .unwrap();
        assert_eq!(Json::Object(args.into_map()), json!({"doctype": "User"}));
        let kw = MethodSpec::new("a.b", noop).kwargs();
        let args = kw
            .bind(&form(
                json!({"a": 1, "ignore_permissions": 1, "cmd": "a.b"}),
            ))
            .unwrap();
        assert_eq!(Json::Object(args.into_map()), json!({"a": 1, "cmd": "a.b"}));
    }

    #[test]
    fn missing_required_argument_typeerror() {
        let e = spec().bind(&form(json!({"limit": "3"}))).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(e.http_status_code(), 500);
        assert_eq!(
            e.message,
            "get_count() missing 1 required positional argument: 'doctype'"
        );
        let two = MethodSpec::new("m.f", noop).params(&[
            Param::required("a", ParamType::Any),
            Param::required("b", ParamType::Any),
            Param::required("c", ParamType::Any),
        ]);
        assert_eq!(
            two.bind(&Map::new()).unwrap_err().message,
            "f() missing 3 required positional arguments: 'a', 'b', and 'c'"
        );
    }

    #[test]
    fn wrong_type_frappe_type_error() {
        let e = spec().bind(&form(json!({"doctype": ["a"]}))).unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        assert_eq!(e.http_status_code(), 417);
        assert_eq!(
            e.message,
            "Argument 'doctype' in 'frappe.client.get_count' should be of type 'str' but got 'list' instead."
        );
        assert!(e.pending_message.is_none());
        let args = spec()
            .bind(&form(json!({"doctype": "User", "limit": "3"})))
            .unwrap();
        assert_eq!(args.int("limit"), Some(3));
    }

    #[test]
    fn int_or_bool_with_default() {
        let sp = MethodSpec::new("frappe.desk.form.load.getdoctype", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default("with_parent", ParamType::IntOrBool),
        ]);
        let bind = |v: Json| {
            sp.bind(&form(json!({"doctype": "X", "with_parent": v})))
                .map(|a| a.get("with_parent").cloned())
        };
        assert_eq!(bind(json!("1")).unwrap(), Some(json!(1)));
        assert_eq!(bind(json!("0")).unwrap(), Some(json!(0)));
        assert_eq!(bind(json!("1.0")).unwrap(), Some(json!(1)));
        assert_eq!(bind(json!(" 1 ")).unwrap(), Some(json!(1)));
        assert_eq!(bind(json!("true")).unwrap(), Some(json!(true)));
        assert_eq!(bind(json!("Yes")).unwrap(), Some(json!(true)));
        assert_eq!(bind(json!(1.0)).unwrap(), Some(json!(1)));
        assert_eq!(bind(json!(true)).unwrap(), Some(json!(true)));
        for bad in [
            json!("abc"),
            json!("1.5"),
            json!(""),
            json!(null),
            json!(1.5),
        ] {
            let e = bind(bad).unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
        }
        assert_eq!(
            bind(json!("abc")).unwrap_err().message,
            "Argument 'with_parent' in 'frappe.desk.form.load.getdoctype' should be of type 'int | bool' but got 'str' instead."
        );
    }

    /// DOC-10: `getdoc(doctype: str, name: str | int)`, values checked against the oracle (`TypeAdapter(str | int)`).
    #[test]
    fn str_or_int_matches_pydantic() {
        let sp = MethodSpec::new("frappe.desk.form.load.getdoc", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::StrOrInt),
        ]);
        let bind = |v: Json| {
            sp.bind(&form(json!({"doctype": "X", "name": v})))
                .map(|a| a.get("name").cloned())
        };
        assert_eq!(bind(json!("1.5")).unwrap(), Some(json!("1.5")));
        assert_eq!(bind(json!(3)).unwrap(), Some(json!(3)));
        assert_eq!(bind(json!(-3)).unwrap(), Some(json!(-3)));
        assert_eq!(bind(json!(100.0)).unwrap(), Some(json!(100)));
        assert_eq!(bind(json!(-0.0)).unwrap(), Some(json!(0)));
        assert_eq!(
            bind(json!(9.2e18)).unwrap(),
            Some(json!(9_200_000_000_000_000_000_i64))
        );
        assert_eq!(bind(json!(true)).unwrap(), Some(json!(1)));
        assert_eq!(bind(json!(false)).unwrap(), Some(json!(0)));
        for (bad, ty) in [
            (json!(1.5), "float"),
            (json!(1e30), "float"),
            (json!(9_223_372_036_854_775_807.0_f64), "float"),
            (json!(-9_223_372_036_854_775_808.0_f64), "float"),
            (json!([]), "list"),
            (json!({"a": 1}), "dict"),
            (json!(null), "NoneType"),
        ] {
            let e = bind(bad).unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
            assert_eq!(e.http_status_code(), 417);
            assert_eq!(
                e.message,
                format!(
                    "Argument 'name' in 'frappe.desk.form.load.getdoc' should be of type 'str | int' but got \
                     '{ty}' instead."
                )
            );
        }
    }

    #[test]
    fn str_or_list_of_dict() {
        let sp = MethodSpec::new(
            "frappe.desk.doctype.route_history.route_history.deferred_insert",
            noop,
        )
        .params(&[Param::required("routes", ParamType::StrOrListOfDict)]);
        let bind = |v: Json| sp.bind(&form(json!({ "routes": v })));
        assert!(bind(json!("[]")).is_ok());
        assert!(bind(json!("")).is_ok());
        assert!(bind(json!([])).is_ok());
        assert!(bind(json!([{"route": "x", "extra": 1}])).is_ok());
        for (bad, got) in [
            (json!([1]), "list"),
            (json!([{}, "x"]), "list"),
            (json!({"a": 1}), "dict"),
            (json!(null), "NoneType"),
            (json!(5), "int"),
        ] {
            let e = bind(bad).unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
            assert_eq!(
                e.message,
                format!(
                    "Argument 'routes' in 'frappe.desk.doctype.route_history.route_history.deferred_insert' \
                     should be of type 'str | list[dict[str, typing.Any]]' but got '{got}' instead."
                )
            );
        }
    }

    /// Coercion table of `TypeAdapter(...).validate_python(v)` from the oracle's pydantic (8 Dec 2026, docs/m2/api.md
    /// 2.5).
    #[test]
    fn union_smart_matches_pydantic() {
        const INT_STR: &[Atom] = &[Atom::Int, Atom::Str];
        const BOOL_INT: &[Atom] = &[Atom::Bool, Atom::Int];
        const INT_BOOL: &[Atom] = &[Atom::Int, Atom::Bool];
        const FIELDS: &[Atom] = &[
            Atom::Str,
            Atom::ListOf(&[Atom::Str, Atom::DictStrAny]),
            Atom::None,
        ];
        const OR_FILTERS: &[Atom] = &[
            Atom::Str,
            Atom::ListOf(&[Atom::List]),
            Atom::DictStrAny,
            Atom::None,
        ];
        let v = |atoms: &[Atom], x: Json| validate_union(atoms, &x);
        assert_eq!(v(INT_STR, json!(true)), Some(json!(1)));
        assert_eq!(v(INT_STR, json!(2.0)), Some(json!(2)));
        assert_eq!(v(INT_STR, json!(1.5)), None);
        assert_eq!(v(INT_STR, json!(null)), None);
        assert_eq!(v(INT_STR, json!("1")), Some(json!("1")));
        assert_eq!(v(INT_STR, json!(1e30)), None);
        assert_eq!(v(BOOL_INT, json!(1)), Some(json!(1)));
        assert_eq!(v(BOOL_INT, json!(1.0)), Some(json!(true)));
        assert_eq!(v(BOOL_INT, json!(2.0)), Some(json!(2)));
        assert_eq!(v(BOOL_INT, json!("1")), Some(json!(true)));
        assert_eq!(v(BOOL_INT, json!("1.0")), Some(json!(1)));
        assert_eq!(v(BOOL_INT, json!(" 1 ")), Some(json!(1)));
        assert_eq!(v(BOOL_INT, json!("t")), Some(json!(true)));
        assert_eq!(v(BOOL_INT, json!("abc")), None);
        assert_eq!(v(BOOL_INT, json!("")), None);
        assert_eq!(v(INT_BOOL, json!("1")), Some(json!(1)));
        assert_eq!(v(INT_BOOL, json!(1.0)), Some(json!(1)));
        assert_eq!(v(INT_BOOL, json!("off")), Some(json!(false)));
        assert_eq!(
            v(FIELDS, json!(["a", {"b": 1}])),
            Some(json!(["a", {"b": 1}]))
        );
        assert_eq!(v(FIELDS, json!([1])), None);
        assert_eq!(v(FIELDS, json!(["a", ["b"]])), None);
        assert_eq!(v(FIELDS, json!({"a": 1})), None);
        assert_eq!(v(OR_FILTERS, json!([["a"]])), Some(json!([["a"]])));
        assert_eq!(v(OR_FILTERS, json!(["a"])), None);
        assert_eq!(v(OR_FILTERS, json!({})), Some(json!({})));
        assert_eq!(
            union_display(FIELDS),
            "str | list[str | dict[str, typing.Any]] | None"
        );
        assert_eq!(
            union_display(OR_FILTERS),
            "str | list[list] | dict[str, typing.Any] | None"
        );
    }

    /// `user_data: tuple | None` (K-M5-8, handoff-s06 section Registri;
    /// `typing_validations.py: transform_parameter_types`): a list is accepted (stays a JSON array), `None` is
    /// accepted, text/numbers/bools/dicts give `FrappeTypeError` 417 with the text `tuple | None`. Type validation
    /// comes before the check for required arguments, so a missing `new_password` together with a `user_data` of the
    /// wrong type = 417, not `TypeError` 500 (checked against the oracle: `{"user_data": "x"}` 417,
    /// `{"user_data": ["x"]}` 500).
    #[test]
    fn tuple_or_none_matches_pydantic() {
        let sp = MethodSpec::new("frappe.core.doctype.user.user.test_password_strength", noop)
            .params(&[
                Param::required("new_password", ParamType::Str),
                Param::optional("user_data", ParamType::Union(&[Atom::Tuple])),
            ]);
        for ok in [json!(["x"]), json!([]), json!([[1, 2], {"a": 1}])] {
            let args = sp
                .bind(&form(
                    json!({"new_password": "abc", "user_data": ok.clone()}),
                ))
                .unwrap();
            assert_eq!(args.get("user_data"), Some(&ok));
        }
        let args = sp
            .bind(&form(json!({"new_password": "abc", "user_data": null})))
            .unwrap();
        assert_eq!(args.get("user_data"), Some(&Json::Null));
        for (bad, got) in [
            (json!("x"), "str"),
            (json!(1), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!({}), "dict"),
            (json!({"a": 1}), "dict"),
        ] {
            let e = sp
                .bind(&form(json!({"new_password": "abc", "user_data": bad})))
                .unwrap_err();
            assert_eq!(e.exc, ExcType::FrappeTypeError);
            assert_eq!(e.http_status_code(), 417);
            assert_eq!(
                e.message,
                format!(
                    "Argument 'user_data' in 'frappe.core.doctype.user.user.test_password_strength' should be \
                     of type 'tuple | None' but got '{got}' instead."
                )
            );
        }
        let e = sp.bind(&form(json!({"user_data": "x"}))).unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        let e = sp.bind(&form(json!({"user_data": ["x"]}))).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "test_password_strength() missing 1 required positional argument: 'new_password'"
        );
        // Other union members: strict `list` wins over lax `tuple`; `tuple` itself is never strict.
        let v = |atoms: &[Atom], x: Json| validate_union(atoms, &x);
        assert_eq!(v(&[Atom::Tuple, Atom::Str], json!("a")), Some(json!("a")));
        assert_eq!(v(&[Atom::Tuple, Atom::List], json!([1])), Some(json!([1])));
        assert_eq!(Atom::Tuple.validate(&json!([1]), true), None);
        assert_eq!(union_display(&[Atom::Tuple, Atom::None]), "tuple | None");
    }

    /// `frappe.call(fn, *args, **kwargs)`: types are validated first (kwargs win), then `got multiple values`.
    #[test]
    fn call_bind_positional_and_kwargs() {
        let sp = MethodSpec::new("frappe.client.get_list", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default(
                "limit_page_length",
                ParamType::Union(&[Atom::Int, Atom::Str]),
            ),
        ]);
        let a = sp
            .call_bind(
                vec![json!("KT Simple")],
                &form(json!({"limit_page_length": true, "x": 1})),
            )
            .unwrap();
        assert_eq!(
            Json::Object(a.into_map()),
            json!({"doctype": "KT Simple", "limit_page_length": 1})
        );
        let e = sp
            .call_bind(
                vec![json!("KT Simple")],
                &form(json!({"doctype": "KT Simple"})),
            )
            .unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "get_list() got multiple values for argument 'doctype'"
        );
        // A kwarg with a wrong type is reported before `got multiple values`.
        let e = sp
            .call_bind(vec![json!("KT Simple")], &form(json!({"doctype": 5})))
            .unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        let e = sp.call_bind(vec![json!(5)], &Map::new()).unwrap_err();
        assert_eq!(
            e.message,
            "Argument 'doctype' in 'frappe.client.get_list' should be of type 'str' but got 'int' instead."
        );
    }

    /// Surplus positional arguments: `zip(arg_names, args, strict=False)` in the type validation, then the order of
    /// `ceval.c:initialize_locals` (`multiple values` -> `too_many_positional` -> missing arguments) and CPython's
    /// `too_many_positional` text.
    #[test]
    fn call_bind_too_many_positional() {
        let sp = MethodSpec::new("frappe.client.get_list", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default("limit_page_length", ParamType::Int),
        ]);
        let e = sp
            .call_bind(vec![json!(5), json!(1), json!(2)], &Map::new())
            .unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError, "type first");
        let e = sp
            .call_bind(
                vec![json!("a"), json!(1), json!(2)],
                &form(json!({"doctype": "b"})),
            )
            .unwrap_err();
        assert_eq!(
            e.message,
            "get_list() got multiple values for argument 'doctype'"
        );
        let e = sp
            .call_bind(vec![json!("a"), json!(1), json!(2)], &Map::new())
            .unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "get_list() takes from 1 to 2 positional arguments but 3 were given"
        );
        let one = MethodSpec::new("x.y.f", noop).params(&[Param::required("a", ParamType::Any)]);
        assert_eq!(
            one.call_bind(vec![json!(1), json!(2)], &Map::new())
                .unwrap_err()
                .message,
            "f() takes 1 positional argument but 2 were given"
        );
        let none = MethodSpec::new("x.y.g", noop);
        assert_eq!(
            none.call_bind(vec![json!(1)], &Map::new())
                .unwrap_err()
                .message,
            "g() takes 0 positional arguments but 1 was given"
        );
        let kw = MethodSpec::new("x.y.h", noop).params(&[
            Param::required("a", ParamType::Any),
            Param::with_default("k", ParamType::Any).keyword_only(),
        ]);
        assert_eq!(
            kw.call_bind(vec![json!(1), json!(2)], &form(json!({"k": 1})))
                .unwrap_err()
                .message,
            "h() takes 1 positional argument but 2 positional arguments (and 1 keyword-only argument) were given"
        );
    }

    #[test]
    fn web_handler_exact_prefix_any() {
        fn h<'a>(
            _ctx: &'a mut Ctx,
        ) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
            Box::pin(async { Err(FrappeError::not_implemented("x")) })
        }
        let mut reg = Registry::default();
        assert!(reg.web_handler("/desk").is_none());
        reg.web(WebMatch::Prefix("/desk/".into()), h);
        reg.web(WebMatch::Exact("/desk".into()), h);
        assert!(reg.web_handler("/desk").is_some());
        assert!(reg.web_handler("/desk/kt-simple").is_some());
        assert!(reg.web_handler("/login").is_none());
        reg.web(WebMatch::Any, h);
        assert!(reg.web_handler("/login").is_some());
        reg.web(WebMatch::Any, h);
        assert_eq!(reg.take_errors().len(), 1);
    }
}
