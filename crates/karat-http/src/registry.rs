//! Method registry (FR-API-3) dan titik pasang crate fitur.
//!
//! Padanan `@frappe.whitelist(allow_guest, xss_safe, methods)` (`frappe/__init__.py:whitelist`) beserta
//! pengikatan argumen `frappe/__init__.py:get_newargs` dan validasi tipe
//! `frappe/utils/typing_validations.py:transform_parameter_types` (pydantic mode lax).
//!
//! Crate fitur mengekspor `pub fn register(reg: &mut Registry)`; `karat-cli` memanggil semuanya.

use crate::bridge::{ApiHandler, AuthEvents, Endpoint, PermBridge};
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
        }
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
        let mut newargs: Map<String, Json> = if self.kwargs {
            form_dict.clone()
        } else {
            form_dict
                .iter()
                .filter(|(k, _)| self.params.iter().any(|p| p.name == k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        // "WARNING: This behaviour is now part of business logic in places, never remove."
        newargs.shift_remove("ignore_permissions");
        newargs.shift_remove("flags");

        if !newargs.is_empty() {
            for p in &self.params {
                if p.ty == ParamType::Any {
                    continue;
                }
                let Some(value) = newargs.get(p.name) else {
                    continue;
                };
                match coerce(p, value) {
                    Ok(v) => {
                        newargs.insert(p.name.to_owned(), v);
                    }
                    Err(()) => {
                        return Err(FrappeError::new(
                            ExcType::FrappeTypeError,
                            format!(
                                "Argument '{}' in '{}.{}' should be of type '{}' but got '{}' instead.",
                                p.name,
                                self.py_module,
                                self.py_name,
                                type_display(p),
                                py_type_name(value)
                            ),
                        ));
                    }
                }
            }
        }

        let missing_pos: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required && !p.keyword_only && !newargs.contains_key(p.name))
            .map(|p| p.name)
            .collect();
        if !missing_pos.is_empty() {
            return Err(missing_error(&self.py_name, "positional", &missing_pos));
        }
        let missing_kw: Vec<&str> = self
            .params
            .iter()
            .filter(|p| p.required && p.keyword_only && !newargs.contains_key(p.name))
            .map(|p| p.name)
            .collect();
        if !missing_kw.is_empty() {
            return Err(missing_error(&self.py_name, "keyword-only", &missing_kw));
        }
        Ok(Args(newargs))
    }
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
    };
    if p.default_none {
        format!("{base} | None")
    } else {
        base.to_owned()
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
    #[error("endpoint API {0:?} didaftarkan dua kali")]
    DuplicateApiEndpoint(Endpoint),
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
    api_endpoints: HashMap<Endpoint, ApiHandler>,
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
            .field("api_endpoints", &self.api_endpoints.len())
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
