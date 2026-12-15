//! Method registry (FR-API-3) dan titik pasang crate fitur.
//!
//! Padanan `@frappe.whitelist(allow_guest, xss_safe, methods)` (`frappe/__init__.py:whitelist`) beserta
//! pengikatan argumen `frappe/__init__.py:get_newargs` dan validasi tipe
//! `frappe/utils/typing_validations.py:transform_parameter_types` (pydantic mode lax).
//!
//! Crate fitur mengekspor `pub fn register(reg: &mut Registry)`; `karat-cli` memanggil semuanya.

use crate::bridge::{ApiHandler, AuthEvents, Endpoint, PermBridge, RealtimeSink};
use crate::session::SessionLayer;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::Arc;

/// Hasil method whitelisted: `Some(v)` menjadi `{"message": v}`, `None` berarti tanpa `message`.
pub type MethodResult = Result<Option<Json>, FrappeError>;

/// Handler method. Pola penulisan:
///
/// ```text
/// fn get_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
///     Box::pin(async move { Ok(Some(json!(3))) })
/// }
/// ```
pub type MethodHandler = for<'a> fn(&'a mut Ctx, Args) -> BoxFuture<'a, MethodResult>;

/// Handler halaman web (cabang `website.serve.get_response` untuk GET/HEAD/POST di luar `/api`).
pub type WebHandler =
    for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>>;

/// Himpunan method HTTP yang diizinkan (`allowed_http_methods_for_whitelisted_func`).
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

    /// `@whitelist(methods=[...])`: GET tanpa QUERY menambah QUERY. Nama yang tidak dikenal diabaikan
    /// (tidak pernah cocok dengan request, sama seperti di upstream).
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

/// Tipe anotasi parameter (subset yang dipakai handler Karat). Validasi meniru pydantic lax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamType {
    /// Tanpa anotasi: tidak divalidasi.
    Any,
    Str,
    Int,
    Float,
    /// `bool` dengan `SLACK_DICT`: `int | bool | float`.
    Bool,
    Dict,
    List,
    /// `int | bool` (mis. `getdoctype(with_parent: int | bool = False)`): pydantic smart union mode lax, `int`
    /// dicoba dulu (`"1"`, `"1.0"`, `" 1 "` -> 1), lalu `bool` (`"true"`, `"yes"`, `"on"`, ...).
    IntOrBool,
    /// `str | list[dict[str, Any]]` (mis. `route_history.deferred_insert(routes)`): string apa adanya, atau list
    /// yang setiap elemennya objek JSON (key JSON selalu string). Selain itu ditolak dengan tipe nilai luar.
    StrOrListOfDict,
    /// `str | int` (mis. `getdoc(name: str | int)`): pydantic smart union mode lax. String apa adanya, int apa
    /// adanya, float bulat di dalam rentang int64 dan bool menjadi int; float pecahan, float di luar int64, list,
    /// dict, dan None ditolak (dicek ke oracle: `1.5`, `1e30`, `[]`, `{}`, `None` ditolak; `100.0` -> 100,
    /// `True` -> 1, `"1"` -> `"1"`).
    StrOrInt,
    /// Union umum `a | b | ...` (`TypeAdapter(a | b)` pydantic smart union, mode lax). Anggota dicoba strict dulu
    /// sesuai urutan, lalu lax sesuai urutan; teks tipe di pesan = anggota digabung ` | ` (str Python 3.14 untuk
    /// `types.UnionType`). Tabel koersi dicek ke pydantic oracle (docs/m2/api.md 2.5).
    Union(&'static [Atom]),
}

/// Anggota union pydantic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Atom {
    /// `str`: hanya string (lax pun tidak menerima angka atau bool).
    Str,
    /// `int`: strict hanya int; lax bool -> 0/1, float bulat dalam rentang int64, string angka (`" 1 "`, `"1.0"`).
    Int,
    /// `bool`: strict hanya bool; lax int/float 0/1, string `0/1/true/false/yes/no/on/off/t/f/y/n` (tanpa strip).
    Bool,
    /// `None`.
    None,
    /// `list` tanpa parameter.
    List,
    /// `list[a | b]`: setiap elemen divalidasi union dalam.
    ListOf(&'static [Atom]),
    /// `dict[str, typing.Any]` (key JSON selalu string).
    DictStrAny,
    /// `tuple` tanpa parameter (`tuple[Any, ...]`, K-M5-8; mis. `test_password_strength(user_data: tuple | None)`):
    /// strict hanya instance `tuple` (nilai JSON tidak pernah tuple), lax menerima `list` lalu diubah menjadi tuple;
    /// teks, angka, bool, dan dict ditolak (dicek ke oracle 15 Des 2026: `["x"]`, `[]`, `[[1, 2], {"a": 1}]`
    /// diterima; `"x"`, `1`, `1.5`, `true`, `{}`, `{"a": 1}` `FrappeTypeError`). Isi tidak divalidasi; nilai tetap
    /// array JSON.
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
            Atom::Tuple => "tuple".into(),
        }
    }

    /// Validasi satu anggota; `strict` = pass pertama smart union.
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
            Atom::DictStrAny => v.is_object().then(|| v.clone()),
            // pydantic-core `TupleValidator`: strict = `PyTuple` saja; lax juga list (dan set/deque/generator yang
            // tidak terwakili JSON).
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

/// Teks union seperti `str(a | b)` Python 3.14.
fn union_display(atoms: &[Atom]) -> String {
    atoms
        .iter()
        .map(|a| a.display())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Smart union pydantic: strict per anggota sesuai urutan, lalu lax sesuai urutan.
fn validate_union(atoms: &[Atom], v: &Json) -> Option<Json> {
    atoms
        .iter()
        .find_map(|a| a.validate(v, true))
        .or_else(|| atoms.iter().find_map(|a| a.validate(v, false)))
}

/// `int` lax dari string: spasi tepi dibuang, bilangan bulat atau desimal berpecahan nol (`"1.0"` -> 1).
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

/// Satu parameter fungsi Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub ty: ParamType,
    /// Tanpa nilai default.
    pub required: bool,
    /// Parameter setelah `*` (keyword-only).
    pub keyword_only: bool,
    /// Default `None`: tipe efektif `T | None` (pydantic menerima `None`, pesan error menulis `| None`).
    pub default_none: bool,
}

impl Param {
    /// Parameter posisional tanpa default.
    pub const fn required(name: &'static str, ty: ParamType) -> Param {
        Param {
            name,
            ty,
            required: true,
            keyword_only: false,
            default_none: false,
        }
    }

    /// Parameter dengan default `None` (tipe efektif `T | None`).
    pub const fn optional(name: &'static str, ty: ParamType) -> Param {
        Param {
            name,
            ty,
            required: false,
            keyword_only: false,
            default_none: true,
        }
    }

    /// Parameter dengan default bukan `None` yang tipenya sudah termasuk anotasi (mis. `with_parent: int | bool =
    /// False`): tidak wajib, tetapi `None` ditolak dan pesan error tanpa `| None`.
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

/// Argumen yang sudah diikat dan dikoersi untuk satu pemanggilan method.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args(pub Map<String, Json>);

impl Args {
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0.get(name)
    }

    /// Nilai string (None bila tidak ada, null, atau bukan string).
    pub fn str(&self, name: &str) -> Option<&str> {
        self.0.get(name).and_then(Json::as_str)
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        self.0.get(name).and_then(Json::as_i64)
    }

    /// Kebenaran Python (`bool(x)`), False bila tidak ada.
    pub fn truthy(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(karat_core::pystr::truthy)
    }

    pub fn into_map(self) -> Map<String, Json> {
        self.0
    }
}

/// Spesifikasi satu method whitelisted.
#[derive(Clone)]
pub struct MethodSpec {
    /// Path bertitik, mis. `frappe.desk.form.save.savedocs`.
    pub path: String,
    pub handler: MethodHandler,
    pub methods: MethodSet,
    pub allow_guest: bool,
    pub xss_safe: bool,
    pub params: Vec<Param>,
    /// Fungsi punya `**kwargs`: semua key `form_dict` diteruskan.
    pub kwargs: bool,
    /// `fn.__module__` (default: path tanpa segmen terakhir).
    pub py_module: String,
    /// `fn.__qualname__` (default: segmen terakhir).
    pub py_name: String,
    /// Fungsi tanpa `@frappe.whitelist` yang tetap bisa dipanggil lewat v1: `handler.py:execute_cmd` melewati
    /// `is_whitelisted`/`is_valid_http_method` bila `method == run_doc_method`. Jalur lain (v2 `handle_rpc_call`)
    /// menolaknya dengan 403 `not whitelisted` untuk semua user.
    pub unchecked: bool,
    /// Dekorator `@rate_limit(...)` (`frappe/rate_limiter.py:rate_limit` 104-191, M5-D14), bawaan `None`. Ditegakkan
    /// [`crate::rate_limit`] di antara [`MethodSpec::prepare_call`] dan [`MethodSpec::finish_call`], baik dari HTTP
    /// (`pipeline.rs:call_whitelisted`) maupun `frappe.call` di dalam proses (`api::Dispatcher`).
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

    /// `@rate_limit(...)` (lihat [`RateLimit`]).
    pub fn rate_limit(mut self, rl: RateLimit) -> Self {
        self.rate_limit = Some(rl);
        self
    }

    /// Lihat [`MethodSpec::unchecked`] (`handler.py:execute_cmd`: `if method != run_doc_method`).
    pub fn unchecked(mut self) -> Self {
        self.unchecked = true;
        self
    }

    /// `methods=[...]` (GET menambah QUERY).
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

    /// Parameter fungsi dalam urutan signature.
    pub fn params(mut self, params: &[Param]) -> Self {
        self.params = params.to_vec();
        self
    }

    pub fn kwargs(mut self) -> Self {
        self.kwargs = true;
        self
    }

    /// `fn.__module__` bila berbeda dari path (fungsi yang di-re-export, mis. `frappe.utils.data`).
    pub fn py_module(mut self, module: &str) -> Self {
        self.py_module = module.to_owned();
        self
    }

    /// `get_newargs` lalu `transform_parameter_types`, lalu cek argumen wajib (TypeError Python).
    pub fn bind(&self, form_dict: &Map<String, Json>) -> Result<Args, FrappeError> {
        self.call_bind(Vec::new(), form_dict)
    }

    /// `frappe.call(fn, *args, **kwargs)` (`frappe/__init__.py:call`): `get_newargs` atas `kwargs`, lalu wrapper
    /// `validate_argument_types` (`typing_validations.py:transform_parameter_types`: posisional digabung kwargs,
    /// kwargs menang, divalidasi sesuai urutan signature), lalu binding CPython `fn(*args, **newargs)`: `got
    /// multiple values for argument` untuk kwarg yang sudah terikat posisional, lalu kelebihan argumen posisional,
    /// lalu argumen wajib yang hilang.
    pub fn call_bind(
        &self,
        args: Vec<Json>,
        kwargs: &Map<String, Json>,
    ) -> Result<Args, FrappeError> {
        let prepared = self.prepare_call(args, kwargs)?;
        self.finish_call(prepared)
    }

    /// Fase 1 [`MethodSpec::call_bind`]: `get_newargs` lalu wrapper `validate_argument_types`
    /// (`typing_validations.py:transform_parameter_types`). Dekorator `@rate_limit` (M5 S8,
    /// [`crate::rate_limit::bind_checked`]) memeriksa counter di antara fase ini dan [`MethodSpec::finish_call`],
    /// karena `whitelist` memasang validasi tipe di luar `rate_limit.wrapper` (`frappe/__init__.py:whitelist.innerfn`).
    ///
    /// Argumen posisional dipetakan ke nama lewat `func.__code__.co_varnames[:co_argcount]` dengan `zip(...,
    /// strict=False)`: kelebihan argumen posisional tidak divalidasi di sini (TypeError CPython-nya di fase 2). Bila
    /// spec ber-`@rate_limit`, `func` adalah `rate_limit.wrapper(*args, **kwargs)` (`co_argcount` 0, `functools.wraps`
    /// tidak menyalin `__code__`), sehingga hanya kwargs yang divalidasi dan argumen posisional diteruskan apa adanya.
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
        // `arg_names` kosong untuk `rate_limit.wrapper` (lihat dok di atas).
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

    /// Fase 2 [`MethodSpec::call_bind`]: binding CPython `fn(*args, **newargs)` dengan urutan
    /// `ceval.c:initialize_locals` (`got multiple values for argument`, lalu kelebihan argumen posisional, lalu
    /// argumen wajib yang hilang). Di upstream berjalan di dalam `rate_limit.wrapper`, sesudah counter naik.
    pub fn finish_call(&self, prepared: PreparedCall) -> Result<Args, FrappeError> {
        let PreparedCall { pos_args, newargs } = prepared;
        let positional: Vec<&Param> = self.params.iter().filter(|p| !p.keyword_only).collect();
        let given = pos_args.len();
        // Binding CPython: posisional dulu (kelebihannya dilaporkan sesudah keyword), lalu keyword.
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

    /// `raise_type_error(func, arg, type, value)`: `FrappeTypeError` dengan nama tipe nilai `value_type`
    /// (`qualified_name(type(value))`, mis. `frappe.types.frappedict._dict` untuk hasil `frappe.parse_json`).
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

    /// Parameter bernama `name`.
    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == name)
    }
}

/// `TypeError: f() takes 2 positional arguments but 3 were given` (CPython `ceval.c:too_many_positional`): `from A
/// to N` bila ada parameter posisional ber-default, ` (and K keyword-only argument[s])` bila keyword-only sudah terikat,
/// `was` hanya untuk satu argumen tanpa keyword-only.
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

/// Teks tipe di pesan FrappeTypeError (Python 3.14 menampilkan Union sebagai `a | b`).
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

/// Validasi pydantic lax untuk subset tipe; `Err(())` bila nilai tidak bisa dikoersi.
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

/// pydantic-core `float_as_int` (lax `int` dari float): hingga, tanpa pecahan, dan di dalam rentang int64
/// (`i64::MIN < f < i64::MAX`, selain itu `int_parsing_size`).
fn float_as_int(f: f64) -> Option<i64> {
    // Batas dibandingkan sebagai f64 seperti pydantic-core; `as` tidak memotong karena f di dalam rentang.
    let ok = f.is_finite() && f.fract() == 0.0 && (i64::MIN as f64) < f && f < (i64::MAX as f64);
    ok.then_some(f as i64)
}

/// `TypeAdapter(int | bool)` lax (dicek ke oracle: `"1"`->1, `"1.0"`->1, `" 1 "`->1, `"true"`/`"yes"`/`"on"`->True,
/// `"1.5"`/`""`/`"abc"`/`None` ditolak, `1.0`->1, `True`->True).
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

/// `limit` yang callable (`limit()` dipanggil setiap request, mis. `get_password_reset_limit`).
pub type RateLimitFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<u64, FrappeError>>;

/// Argumen `limit` dekorator `rate_limit`: `int | Callable`.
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

/// Argumen dekorator `rate_limit(key=None, limit=5, seconds=24*60*60, methods="ALL", ip_based=True, endpoint=None,
/// user_based=False)` (`frappe/rate_limiter.py` 104-112). Kerangka S1 (M5-D1 e); penegakan S8.
#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    /// `key`: nama argumen `form_dict` yang ikut membentuk identitas.
    pub key: Option<&'static str>,
    pub limit: Limit,
    /// `seconds` (jendela, juga akhiran kunci cache).
    pub seconds: u64,
    /// `methods`: `None` = `"ALL"`, selain itu daftar method HTTP huruf besar.
    pub methods: Option<&'static [&'static str]>,
    pub ip_based: bool,
    pub user_based: bool,
    /// `endpoint`: nama counter bila bukan `"<fn.__module__>.<fn.__qualname__>"`.
    pub endpoint: Option<&'static str>,
}

/// Hasil fase 1 [`MethodSpec::prepare_call`] (argumen posisional dan `newargs` yang sudah divalidasi tipenya), masukan
/// fase 2 [`MethodSpec::finish_call`]. M5 S8.
#[derive(Debug, Clone)]
pub struct PreparedCall {
    pos_args: Vec<Json>,
    newargs: Map<String, Json>,
}

impl Default for RateLimit {
    /// Nilai bawaan signature `rate_limit` (`limit=5`, `seconds=86400`, `methods="ALL"`, `ip_based=True`).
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

/// Handler job antrean: `frappe.call(method, **kwargs)` di `execute_job` (`utils/background_jobs.py` 179-261).
/// `Some(v)` = nilai kembali (hasil RQ, juga nilai `enqueue(now=True)`).
pub type JobHandler =
    for<'a> fn(&'a mut Ctx, Map<String, Json>) -> BoxFuture<'a, Result<Option<Json>, FrappeError>>;

/// Spesifikasi satu job yang boleh dijalankan worker (M5-D1 a; padanan path bertitik yang diimpor `execute_job`).
/// Kerangka S1; pemakai pertama S5.
#[derive(Clone)]
pub struct JobSpec {
    /// Path bertitik method, mis. `frappe.desk.reportview.delete_bulk`.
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

/// Pencocok path halaman web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebMatch {
    /// Path persis, mis. `/login`.
    Exact(String),
    /// Prefix, mis. `/desk/` (menangkap semua sub-path).
    Prefix(String),
    /// Semua path GET/HEAD/POST yang tidak cocok dengan route lain (renderer website).
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("method {0} didaftarkan dua kali")]
    DuplicateMethod(String),
    #[error("job {0} didaftarkan dua kali")]
    DuplicateJob(String),
    #[error("JobQueue dipasang dua kali")]
    DuplicateJobQueue,
    #[error("SessionLayer dipasang dua kali")]
    DuplicateSessionLayer,
    /// Tanpa `SessionLayer` tidak ada sesi, cookie, maupun login; `karat serve` memasang `karat_auth::AuthLayer`.
    #[error("SessionLayer belum dipasang (karat_auth::register)")]
    MissingSessionLayer,
    /// GET/HEAD/POST di luar `/api` selalu masuk renderer website (`app.py:application` ->
    /// `website.serve.get_response`); `karat serve` memasang `karat_desk::www` sebagai `WebMatch::Any`.
    #[error("renderer website (WebMatch::Any) belum dipasang (karat_desk::register)")]
    MissingWebRenderer,
    #[error("route web {0:?} didaftarkan dua kali")]
    DuplicateWebRoute(WebMatch),
    #[error("PermBridge dipasang dua kali")]
    DuplicatePermBridge,
    #[error("AuthEvents dipasang dua kali")]
    DuplicateAuthEvents,
    #[error("RealtimeSink dipasang dua kali")]
    DuplicateRealtimeSink,
    #[error("endpoint API {0:?} didaftarkan dua kali")]
    DuplicateApiEndpoint(Endpoint),
    /// Endpoint REST baca tanpa handler (`karat-desk` belum mendaftarkannya).
    #[error("endpoint API {0:?} belum didaftarkan (karat_desk::register)")]
    MissingApiEndpoint(Endpoint),
}

/// Registry method, override, lapisan sesi, dan route halaman web.
#[derive(Default)]
pub struct Registry {
    methods: HashMap<String, Arc<MethodSpec>>,
    overrides: HashMap<String, String>,
    session: Option<Arc<dyn SessionLayer>>,
    web: Vec<(WebMatch, WebHandler)>,
    perm_bridge: Option<Arc<dyn PermBridge>>,
    auth_events: Option<Arc<dyn AuthEvents>>,
    realtime_sink: Option<Arc<dyn RealtimeSink>>,
    api_endpoints: HashMap<Endpoint, ApiHandler>,
    jobs: HashMap<String, Arc<JobSpec>>,
    job_queue: Option<Arc<dyn karat_core::jobs::JobQueue>>,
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
            .finish()
    }
}

impl Registry {
    /// Registry dengan method bawaan `karat-http` (`frappe.ping`).
    pub fn new() -> Self {
        let mut reg = Self::default();
        crate::builtin::register(&mut reg);
        reg
    }

    /// Daftarkan method. Duplikat dicatat dan menggagalkan [`crate::AppState::new`].
    pub fn method(&mut self, spec: MethodSpec) -> &mut Self {
        if self.methods.contains_key(&spec.path) {
            self.errors
                .push(RegistryError::DuplicateMethod(spec.path.clone()));
        } else {
            self.methods.insert(spec.path.clone(), Arc::new(spec));
        }
        self
    }

    /// Nama lain untuk method yang sama (mis. `ping` di `globals()` milik `frappe/handler.py`).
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

    /// Hook `override_whitelisted_methods`.
    pub fn override_whitelisted_method(&mut self, from: &str, to: &str) -> &mut Self {
        self.overrides.insert(from.to_owned(), to.to_owned());
        self
    }

    /// Pasang lapisan sesi (`karat-auth`). Hanya satu.
    pub fn session_layer(&mut self, layer: Arc<dyn SessionLayer>) -> &mut Self {
        if self.session.is_some() {
            self.errors.push(RegistryError::DuplicateSessionLayer);
        } else {
            self.session = Some(layer);
        }
        self
    }

    /// Pasang jembatan permission (`karat-perm`, M2-D7). Hanya satu.
    pub fn perm_bridge(&mut self, bridge: Arc<dyn PermBridge>) -> &mut Self {
        if self.perm_bridge.is_some() {
            self.errors.push(RegistryError::DuplicatePermBridge);
        } else {
            self.perm_bridge = Some(bridge);
        }
        self
    }

    /// Pasang penulis peristiwa autentikasi (Activity Log, `karat-doc`, M2-D7). Hanya satu.
    pub fn auth_events(&mut self, events: Arc<dyn AuthEvents>) -> &mut Self {
        if self.auth_events.is_some() {
            self.errors.push(RegistryError::DuplicateAuthEvents);
        } else {
            self.auth_events = Some(events);
        }
        self
    }

    /// Pasang penyalur realtime (`karat-realtime`, M4-D1). Hanya satu; tanpa ini
    /// [`crate::bridge::realtime_sink`] memakai [`crate::after_commit::DiscardSink`].
    pub fn realtime_sink(&mut self, sink: Arc<dyn RealtimeSink>) -> &mut Self {
        if self.realtime_sink.is_some() {
            self.errors.push(RegistryError::DuplicateRealtimeSink);
        } else {
            self.realtime_sink = Some(sink);
        }
        self
    }

    /// Daftarkan handler endpoint REST (`/api/resource`, `/api/v2/...`). Duplikat dicatat.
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

    /// Handler terdaftar untuk endpoint REST; None = belum di-port (router menjawab stub sempit).
    pub fn api_handler(&self, endpoint: Endpoint) -> Option<ApiHandler> {
        self.api_endpoints.get(&endpoint).copied()
    }

    /// Daftarkan handler halaman web.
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

    /// `frappe.override_whitelisted_method(cmd)`.
    pub fn resolve_override<'a>(&'a self, cmd: &'a str) -> &'a str {
        self.overrides.get(cmd).map_or(cmd, String::as_str)
    }

    pub fn session(&self) -> Option<&Arc<dyn SessionLayer>> {
        self.session.as_ref()
    }

    /// Handler web untuk `path`: persis, lalu prefix terpanjang, lalu `Any`.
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

    /// Renderer website umum (`WebMatch::Any`) sudah dipasang.
    pub fn has_web_renderer(&self) -> bool {
        self.web.iter().any(|(m, _)| *m == WebMatch::Any)
    }

    pub fn method_paths(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.methods.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    /// Daftarkan job antrean (M5-D1 a). Duplikat dicatat dan menggagalkan [`crate::AppState::new`].
    pub fn job(&mut self, spec: JobSpec) -> &mut Self {
        if self.jobs.contains_key(&spec.method) {
            self.errors
                .push(RegistryError::DuplicateJob(spec.method.clone()));
        } else {
            self.jobs.insert(spec.method.clone(), Arc::new(spec));
        }
        self
    }

    /// Job terdaftar untuk path bertitik `method` (dipakai pelaksana job dan `enqueue(now=True)`).
    pub fn get_job(&self, method: &str) -> Option<&Arc<JobSpec>> {
        self.jobs.get(method)
    }

    /// Semua job terdaftar (urutan tidak tentu). Dipakai komposisi untuk membangun antrean (`karat_jobs`, S5) yang
    /// menyimpan salinan registri job, sehingga antrean di `Registry` tidak perlu merujuk balik ke `AppState`.
    pub fn jobs(&self) -> impl Iterator<Item = &Arc<JobSpec>> {
        self.jobs.values()
    }

    /// Pasang antrean job site (M5-D9 g; pola [`Registry::realtime_sink`]): `karat-cli` memasang antrean
    /// `KARAT_JOBS_BACKEND` (`inline` S5; bawaan `redis` sejak S10) dan [`crate::bridge::install`] menaruhnya di `ctx.ext`
    /// setiap request dan `Ctx` job, sehingga `Ctx::enqueue` (`frappe.enqueue`) sampai ke antrean. Duplikat dicatat.
    pub fn job_queue(&mut self, queue: Arc<dyn karat_core::jobs::JobQueue>) -> &mut Self {
        if self.job_queue.is_some() {
            self.errors.push(RegistryError::DuplicateJobQueue);
        } else {
            self.job_queue = Some(queue);
        }
        self
    }

    /// Antrean job yang dipasang [`Registry::job_queue`]; None di uji/router tanpa komposisi `karat-cli`
    /// (`Ctx::enqueue` lalu gagal dengan galat komposisi bertipe `karat_core::jobs::queue_missing`).
    pub fn get_job_queue(&self) -> Option<&Arc<dyn karat_core::jobs::JobQueue>> {
        self.job_queue.as_ref()
    }

    /// Error pendaftaran yang tertunda.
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

    /// Kerangka M5-D1: registri job kosong, duplikat dicatat; `rate_limit` bawaan `None` dan nilai bawaan dekorator.
    #[test]
    fn kerangka_job_dan_rate_limit() {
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

    /// M5-D9 g (S5): satu antrean job per registri (duplikat dicatat); `jobs()` memberi semua `JobSpec`.
    #[test]
    fn antrean_job_tunggal_dan_daftar_job() {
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
    fn method_set_get_menambah_query() {
        let m = MethodSet::from_names(&["GET"]);
        assert!(m.allows("GET") && m.allows("QUERY") && !m.allows("POST"));
        let m = MethodSet::from_names(&["POST", "PUT"]);
        assert!(!m.allows("QUERY") && m.allows("PUT"));
        let d = MethodSet::DEFAULT;
        assert!(d.allows("QUERY") && d.allows("DELETE"));
        assert!(!d.allows("HEAD") && !d.allows("PATCH") && !d.allows("FOO"));
    }

    #[test]
    fn get_newargs_buang_key_asing() {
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
    fn argumen_wajib_hilang_typeerror() {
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
    fn tipe_salah_frappe_type_error() {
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
    fn int_or_bool_dengan_default() {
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

    /// DOC-10: `getdoc(doctype: str, name: str | int)`, nilai dicek ke oracle (`TypeAdapter(str | int)`).
    #[test]
    fn str_or_int_seperti_pydantic() {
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

    /// Tabel koersi `TypeAdapter(...).validate_python(v)` pydantic oracle (8 Des 2026, docs/m2/api.md 2.5).
    #[test]
    fn union_smart_seperti_pydantic() {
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

    /// `user_data: tuple | None` (K-M5-8, handoff-s06 bagian Registri; `typing_validations.py:
    /// transform_parameter_types`): list diterima (tetap array JSON), `None` diterima, teks/angka/bool/dict
    /// `FrappeTypeError` 417 berteks `tuple | None`. Validasi tipe mendahului cek argumen wajib, jadi
    /// `new_password` hilang bersama `user_data` salah tipe = 417, bukan `TypeError` 500 (dicek ke oracle
    /// `{"user_data": "x"}` 417, `{"user_data": ["x"]}` 500).
    #[test]
    fn tuple_atau_none_seperti_pydantic() {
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
        // Anggota union lain: strict `list` menang atas lax `tuple`; `tuple` sendiri tidak pernah strict.
        let v = |atoms: &[Atom], x: Json| validate_union(atoms, &x);
        assert_eq!(v(&[Atom::Tuple, Atom::Str], json!("a")), Some(json!("a")));
        assert_eq!(v(&[Atom::Tuple, Atom::List], json!([1])), Some(json!([1])));
        assert_eq!(Atom::Tuple.validate(&json!([1]), true), None);
        assert_eq!(union_display(&[Atom::Tuple, Atom::None]), "tuple | None");
    }

    /// `frappe.call(fn, *args, **kwargs)`: tipe divalidasi dulu (kwargs menang), lalu `got multiple values`.
    #[test]
    fn call_bind_posisional_dan_kwargs() {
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
        // Tipe kwarg yang salah dilaporkan sebelum `got multiple values`.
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

    /// Kelebihan argumen posisional: `zip(arg_names, args, strict=False)` di validasi tipe, lalu urutan
    /// `ceval.c:initialize_locals` (`multiple values` -> `too_many_positional` -> argumen hilang) dan teks
    /// `too_many_positional` CPython.
    #[test]
    fn call_bind_kelebihan_posisional() {
        let sp = MethodSpec::new("frappe.client.get_list", noop).params(&[
            Param::required("doctype", ParamType::Str),
            Param::with_default("limit_page_length", ParamType::Int),
        ]);
        let e = sp
            .call_bind(vec![json!(5), json!(1), json!(2)], &Map::new())
            .unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError, "tipe dulu");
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
    fn web_handler_persis_prefix_any() {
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
