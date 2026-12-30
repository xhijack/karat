//! The Jinja environment of the print page (`utils/jinja.py`, `utils/safe_exec.py:render_safe_globals`) in
//! minijinja.
//!
//! Only what is registered and has been compared with Jinja2 is served (tests `jinja2_corpus` and
//! `random_templates_match_jinja2`, K-M6-101): filters and methods in [`super::ops`], tests in [`add_tests`], syntax
//! forms in [`super::rewrite`]. Anything else is D-4 with its name (STUB S-DESK-10), and so are missing attributes and
//! operations on `Markup` or on variables that do not exist ([`Special`]).
//!
//! There is no work limit here: this environment only lives in the render process ([`super::job`], K-M6-94).

use super::format_env::{self, SnapshotEnv};
use super::job::SiteData;
use super::layout::{self, Field, Layout};
use super::ops::{self, Group, concat, format_percent, items, number};
use super::py::{self, Num};
use super::rewrite::{self, Role, rewrite};
use crate::rest::{DocAttr, doc_attr};
use crate::search::translate::Translator;
use crate::www::env::{self, SourceFiles, resolve_class, unsupported, unsupported_feature};
use karat_core::json::py_float_repr;
use karat_core::model::{CHILD_TABLE_FIELDS, DEFAULT_FIELDS};
use karat_core::{AppFiles, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value as Kv};
use karat_doc::format::{FormatEnv, format_date_as, getdate_or};
use karat_doc::{num, pyval, serialize};
use karat_perm::fields::MaskedNames;
use minijinja::value::{
    DynObject, Enumerator, Kwargs, Object, ObjectRepr, Rest, Serde, Tuple, Value, ValueKind,
    ValueOrKwargs, from_args,
};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, State, functions, tests as builtin};
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::fmt::{self, Write as _};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const STANDARD: &str = "templates/print_formats/standard.html";

/// Document attributes that the standard templates read and that may be missing.
const OPTIONAL_ATTRS: [&str; 9] = [
    "absolute_value",
    "align_labels_right",
    "child_print_templates",
    "print_heading",
    "print_line_breaks",
    "print_section_headings",
    "print_templates",
    "select_print_heading",
    "sub_heading",
];

/// `dict` methods that take precedence over a key of the same name in `frappe._dict`.
pub(super) const DICT_METHODS: [&str; 11] = [
    "clear",
    "copy",
    "fromkeys",
    "get",
    "items",
    "keys",
    "pop",
    "popitem",
    "setdefault",
    "update",
    "values",
];

pub(super) const GLOBALS: [&str; 8] = [
    "_",
    "dict",
    "frappe",
    "get_visible_columns",
    "guess_mimetype",
    "namespace",
    "range",
    "resolve_class",
];

/// Other names that Frappe templates know but that are not ported yet: `render_safe_globals`,
/// `get_python_builtins`, `utils/jinja_globals.py`, and the Jinja2 built-ins. Names that start with `_` too.
const UNPORTED: [&str; 43] = [
    "FrappeClient",
    "abs",
    "all",
    "any",
    "args",
    "as_json",
    "bool",
    "bundled_asset",
    "caller",
    "cycler",
    "dev_server",
    "enumerate",
    "get_dom_id",
    "get_next_link",
    "get_toc",
    "html2text",
    "include_icons",
    "include_script",
    "include_style",
    "inspect",
    "is_rtl",
    "isinstance",
    "issubclass",
    "joiner",
    "json",
    "kwargs",
    "lipsum",
    "list",
    "log",
    "max",
    "min",
    "orjson",
    "run_script",
    "scrub",
    "self",
    "set",
    "sorted",
    "style",
    "sum",
    "tuple",
    "varargs",
    "web_block",
    "web_blocks",
];

type Compare = fn(&Value, &Value) -> Result<bool, Error>;

/// The filters that replace operators ([`super::rewrite`]) and the Jinja2 tests with the same meaning.
const COMPARE: [(&str, &[&str], Compare); 8] = [
    ("karat_eq", &["eq", "equalto", "=="], equals),
    ("karat_ne", &["ne", "!="], |a, b| Ok(!equals(a, b)?)),
    ("karat_lt", &["lt", "lessthan", "<"], |a, b| {
        Ok(order(a, b)?.is_lt())
    }),
    ("karat_le", &["le", "<="], |a, b| Ok(order(a, b)?.is_le())),
    ("karat_gt", &["gt", "greaterthan", ">"], |a, b| {
        Ok(order(a, b)?.is_gt())
    }),
    ("karat_ge", &["ge", ">="], |a, b| Ok(order(a, b)?.is_ge())),
    ("karat_in", &["in"], is_in),
    ("karat_not_in", &[], |a, b| Ok(!is_in(a, b)?)),
];

type TypeTest = fn(&Value) -> bool;

/// Tests on the type of one value.
const TYPE_TESTS: [(&str, TypeTest); 10] = [
    ("boolean", builtin::is_boolean),
    ("false", builtin::is_false),
    ("float", builtin::is_float),
    ("integer", builtin::is_integer),
    ("iterable", |v| {
        use ValueKind::{Iterable, Map, Seq, String, Undefined};
        matches!(v.kind(), Iterable | Map | Seq | String | Undefined)
    }),
    ("mapping", is_dict),
    ("none", Value::is_none),
    ("number", |v| {
        matches!(v.kind(), ValueKind::Number | ValueKind::Bool)
    }),
    ("string", builtin::is_string),
    ("true", builtin::is_true),
];

/// The filters and tests that are served besides [`ops::FILTERS`], [`ops::GENERATORS`], [`COMPARE`], and
/// [`TYPE_TESTS`].
const OTHER_FILTERS: [&str; 14] = [
    "capitalize",
    "e",
    "escape",
    "format",
    "lower",
    "map",
    "reject",
    "rejectattr",
    "safe",
    "select",
    "selectattr",
    "trim",
    "upper",
    "urlencode",
];
const OTHER_TESTS: [&str; 9] = [
    "defined",
    "divisibleby",
    "escaped",
    "even",
    "lower",
    "odd",
    "sequence",
    "undefined",
    "upper",
];

/// The filters that may be written in a template. Those that start with `karat_` are only inserted by [`rewrite`].
pub(super) fn is_filter(name: &str) -> bool {
    let own = ops::FILTERS.iter().chain(&ops::GENERATORS).map(|f| f.0);
    !name.starts_with("karat_") && (own.chain(OTHER_FILTERS).any(|n| n == name))
}

pub(super) fn is_test(name: &str) -> bool {
    let types = TYPE_TESTS.iter().map(|t| t.0).chain(OTHER_TESTS);
    let compares = COMPARE.iter().flat_map(|c| c.1).copied();
    types.chain(compares).any(|n| n == name)
}

type Fields = HashMap<String, Value>;

/// The document being printed with all the data that the templates read.
pub(super) struct Print {
    files: AppFiles,
    /// The app order for finding templates.
    apps: Vec<String>,
    doc: Document,
    meta: Arc<DocMeta>,
    masked: MaskedNames,
    access: Vec<Option<i64>>,
    values: Fields,
    rows: HashMap<String, Vec<Fields>>,
    format: Mutex<SnapshotEnv>,
    tr: Translator,
    user: String,
    /// A Frappe error that happened inside the render.
    failure: Mutex<Option<FrappeError>>,
    columns: Mutex<HashMap<String, Value>>,
    /// A template that `include`s or `import`s another template after it has set its own variables.
    includers: Mutex<BTreeSet<String>>,
}

impl fmt::Debug for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Print({})", self.doc.doctype)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Print {
    pub(super) fn new(
        files: AppFiles,
        site: SiteData,
        doc: Document,
        masked: MaskedNames,
        access: Vec<Option<i64>>,
    ) -> Arc<Self> {
        let fields = |d: &Document| -> Fields {
            d.fields
                .iter()
                .map(|(k, v)| (k.clone(), to_value(v)))
                .collect()
        };
        // `Document.init_child_tables`: a table without rows is an empty list, not `None`.
        let tables = site.metas.parent.table_fields(false);
        let tables = tables.iter().filter_map(|f| f.get_str("fieldname"));
        let mut rows: HashMap<_, _> = tables.map(|f| (f.to_owned(), Vec::new())).collect();
        let children = doc.children.iter();
        rows.extend(children.map(|(k, rows)| (k.clone(), rows.iter().map(fields).collect())));
        Arc::new(Self {
            values: fields(&doc),
            rows,
            files,
            apps: site.apps,
            doc,
            meta: site.metas.parent.clone(),
            masked,
            access,
            format: Mutex::new(SnapshotEnv::new(site.snapshot, site.metas)),
            tr: site.tr,
            user: site.user,
            failure: Mutex::new(None),
            columns: Mutex::new(HashMap::new()),
            includers: Mutex::default(),
        })
    }

    /// `doc` in the template.
    pub(super) fn doc_value(self: &Arc<Self>) -> Value {
        Value::from_object(DocObj {
            p: self.clone(),
            row: None,
        })
    }

    /// `meta` in the template.
    pub(super) fn meta_value(&self) -> Value {
        Value::from_object(MetaObj(self.meta.clone()))
    }

    /// Render `templates/print_formats/standard.html`.
    pub(super) fn render_standard(self: &Arc<Self>, context: Value) -> Result<String, Error> {
        self.render(STANDARD, true, context)
    }

    /// `frappe.render_template(source, context)`: `source` is the template content or its path.
    pub(super) fn render_user(
        self: &Arc<Self>,
        source: &str,
        context: Value,
    ) -> Result<String, Error> {
        self.render(source, is_path(source), context)
    }

    /// `jenv.from_string(source).render(context)` for a custom Print Format.
    pub(super) fn render_format(
        self: &Arc<Self>,
        source: &str,
        context: Value,
    ) -> Result<String, Error> {
        self.render(source, false, context)
    }

    fn render(self: &Arc<Self>, source: &str, path: bool, context: Value) -> Result<String, Error> {
        let env = environment(self);
        let rewritten;
        let template = if path {
            env.get_template(source)?
        } else {
            rewritten = rewrite(&normalized(source), Role::Page)?;
            env.template_from_named_str("<template>", &rewritten)?
        };
        let html = template.render(Value::from_object(Root {
            p: self.clone(),
            vars: context,
        }))?;
        match lock(&self.failure).is_some() {
            true => Err(own_failure()),
            false => Ok(html),
        }
    }

    fn fail(&self, e: FrappeError) -> Error {
        lock(&self.failure).get_or_insert(e);
        own_failure()
    }

    /// A render error becomes a request exception. Upstream raises `PrintFormatError` with the Python message and line
    /// number; here template errors and features outside the subset are both D-4.
    pub(super) fn frappe_error(&self, e: &Error) -> FrappeError {
        if let Some(own) = lock(&self.failure).take() {
            return match own.exc {
                ExcType::NotImplementedError | ExcType::ValidationError => own,
                // STUB S-DESK-10: a data error inside a template.
                _ => FrappeError::not_implemented(format!("Jinja Print Format: {}", own.message)),
            };
        }
        match unsupported_feature(e) {
            Some(feature) => FrappeError::not_implemented(feature),
            // STUB S-DESK-10: a syntax or render error of a template.
            None => FrappeError::not_implemented(format!("Jinja Print Format: {e:#}")),
        }
    }

    fn translate(&self, msg: &Value, context: Option<&Value>) -> Result<Value, Error> {
        if is_undefined(msg) || msg.is_none() {
            return Ok(msg.clone());
        }
        let context = match context {
            Some(c) if !c.is_none() && !c.is_undefined() => text(c)?,
            _ => String::new(),
        };
        let source = text(msg)?;
        let translated = format_env::translate(&self.tr, &source, &context);
        Ok(if translated == source {
            msg.clone()
        } else {
            Value::from(translated)
        })
    }

    fn wrap(self: &Arc<Self>, kind: Kind) -> Value {
        Value::from_object(Special {
            p: self.clone(),
            kind,
        })
    }

    /// Text filters whose result stays `Markup` if their input is `Markup`.
    fn text_filter(
        self: &Arc<Self>,
        v: &Value,
        filter: impl FnOnce(&str) -> String,
    ) -> Result<Value, Error> {
        let out = filter(&text(v)?);
        Ok(match special(v).and_then(Special::markup) {
            Some(_) => self.wrap(Kind::Markup(out)),
            None => Value::from(out),
        })
    }

    fn generator(self: &Arc<Self>, items: Vec<Value>) -> Value {
        Value::from_object(Generator {
            p: self.clone(),
            items: Mutex::new(Some(items)),
        })
    }

    /// `markupsafe.escape(v)`.
    fn escape(self: &Arc<Self>, v: Value) -> Result<Value, Error> {
        if special(&v).is_some_and(|s| s.markup().is_some()) {
            return Ok(v);
        }
        let html = karat_http::werkzeug::escape(&html_text(&v)?);
        Ok(self.wrap(Kind::Markup(html)))
    }

    fn visible_columns(&self, field: &str) -> Value {
        lock(&self.columns)
            .entry(field.to_owned())
            .or_insert_with(|| {
                let rows = self.doc.children.get(field).map_or(&[][..], Vec::as_slice);
                let meta = rows
                    .first()
                    .and_then(|r| lock(&self.format).doc_meta(&r.doctype).cloned());
                let columns = meta.map(|m| layout::visible_columns(rows, &m, &self.access));
                Value::from_iter(columns.unwrap_or_default().into_iter().map(df_value))
            })
            .clone()
    }
}

/// The Jinja2 lexer normalizes newlines.
fn normalized(source: &str) -> String {
    source.replace("\r\n", "\n").replace('\r', "\n")
}

/// Marks that the cause is in [`Print::failure`].
fn own_failure() -> Error {
    Error::new(ErrorKind::InvalidOperation, "Frappe error in the template")
}

/// The context of one render. Names that are neither here nor in [`GLOBALS`] are recognized when they are looked up
/// (K-M6-96), so a `set` inside an `if` and a macro that calls a later macro still work.
#[derive(Debug)]
struct Root {
    p: Arc<Print>,
    vars: Value,
}

impl Object for Root {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get_value_by_str(str_of(key)?)
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        // `get_item`: a missing `frappe._dict` attribute is `None`.
        let found = self.vars.get_item(&Value::from(name)).ok();
        let found = found.filter(|v| !v.is_undefined());
        if found.is_some() || GLOBALS.contains(&name) {
            return found;
        }
        let kind = match name.starts_with('_') || UNPORTED.contains(&name) {
            true => Kind::Unported(name.to_owned()),
            false => Kind::Missing(name.to_owned()),
        };
        Some(self.p.wrap(kind))
    }
}

#[derive(Debug)]
enum Kind {
    /// `markupsafe.Markup`: the result of the `e` and `safe` filters.
    Markup(String),
    /// A variable that Frappe does not know either (`DebugUndefined`).
    Missing(String),
    /// One of [`UNPORTED`].
    Unported(String),
    /// A missing value as a macro argument: `Value::UNDEFINED` there means that the argument was not written.
    Absent,
    /// The result of `a if b` when the condition is not met (`Undefined`, not `DebugUndefined`).
    Nothing,
}

/// A value that behaves differently in Jinja2 than its equivalent in minijinja. Only printing, truth testing, and
/// the filters and tests that open it first are replicated. Other operations (`+`, `[...]`, methods) always ask
/// [`Object::repr`] first; that is where D-4 is recorded, and a render that finishes still fails.
#[derive(Debug)]
pub(super) struct Special {
    p: Arc<Print>,
    kind: Kind,
}

pub(super) fn special(v: &Value) -> Option<&Special> {
    v.downcast_object_ref()
}

/// The content of a Python `str`: plain text or `Markup`.
pub(super) fn str_of(v: &Value) -> Option<&str> {
    special(v).map_or_else(|| v.as_str(), Special::markup)
}

pub(super) fn is_undefined(v: &Value) -> bool {
    v.is_undefined() || special(v).is_some_and(Special::is_absent)
}

fn has_undefined(v: &Value) -> bool {
    let is_list = || special(v).is_none() && v.kind() == ValueKind::Seq;
    let has_item = || {
        v.try_iter()
            .is_ok_and(|mut items| items.any(|v| has_undefined(&v)))
    };
    is_undefined(v) || (is_list() && has_item())
}

impl Special {
    fn markup(&self) -> Option<&str> {
        match &self.kind {
            Kind::Markup(s) => Some(s),
            _ => None,
        }
    }

    fn is_absent(&self) -> bool {
        matches!(self.kind, Kind::Missing(_) | Kind::Absent | Kind::Nothing)
    }

    /// `str(v)`; `None` for a function that is not ported yet.
    fn text(&self) -> Option<String> {
        match &self.kind {
            Kind::Markup(s) => Some(s.clone()),
            Kind::Missing(name) => Some(format!("{{{{ {name} }}}}")),
            Kind::Nothing => Some(String::new()),
            Kind::Unported(_) | Kind::Absent => None,
        }
    }

    fn feature(&self) -> String {
        match &self.kind {
            Kind::Markup(_) => {
                "Jinja Print Format: operation on the result of filter e or safe".into()
            }
            Kind::Missing(name) | Kind::Unported(name) => {
                format!("Jinja Print Format: variable {name}")
            }
            Kind::Absent | Kind::Nothing => {
                "Jinja Print Format: operation on a missing value".into()
            }
        }
    }

    fn refused(&self) -> Error {
        unsupported(self.feature())
    }

    fn refuse(&self) {
        self.p.fail(FrappeError::not_implemented(self.feature()));
    }
}

impl Object for Special {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        self.refuse();
        ObjectRepr::Plain
    }

    fn get_value_by_str(self: &Arc<Self>, _name: &str) -> Option<Value> {
        Some(Value::from(self.refused()))
    }

    /// A loop over a variable that does not exist is empty.
    fn enumerate(self: &Arc<Self>) -> Enumerator {
        if !self.is_absent() {
            self.refuse();
        }
        Enumerator::Empty
    }

    fn is_true(self: &Arc<Self>) -> bool {
        match &self.kind {
            Kind::Markup(s) => !s.is_empty(),
            Kind::Missing(_) | Kind::Absent | Kind::Nothing => false,
            Kind::Unported(_) => {
                self.refuse();
                false
            }
        }
    }

    fn call(self: &Arc<Self>, _state: &mut State<'_, '_>, _args: &[Value]) -> Result<Value, Error> {
        Err(self.refused())
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        _method: &str,
        _args: &[Value],
    ) -> Result<Value, Error> {
        Err(self.refused())
    }

    /// Called by built-in filters that turn their argument into text; printing itself uses [`text`].
    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.markup() {
            Some(s) => f.write_str(s),
            None => {
                self.refuse();
                Ok(())
            }
        }
    }
}

/// The result of a filter like `select`: a generator in Jinja2, always true even when empty and used up after one
/// read.
#[derive(Debug)]
pub(super) struct Generator {
    p: Arc<Print>,
    items: Mutex<Option<Vec<Value>>>,
}

pub(super) fn generator(v: &Value) -> Option<&Generator> {
    v.downcast_object_ref()
}

impl Generator {
    pub(super) fn take(&self) -> Result<Vec<Value>, Error> {
        let items = lock(&self.items).take();
        items.ok_or_else(|| {
            let feature = "Jinja Print Format: select or map result read twice";
            self.p.fail(FrappeError::not_implemented(feature))
        })
    }
}

impl Object for Generator {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Iterable
    }

    /// minijinja also calls this just to ask for the length, so the content is only taken when it is read.
    fn enumerate(self: &Arc<Self>) -> Enumerator {
        let (this, mut items) = (self.clone(), None);
        Enumerator::Iter(Box::new(std::iter::from_fn(move || {
            let items = items.get_or_insert_with(|| this.take().unwrap_or_default().into_iter());
            items.next()
        })))
    }

    fn is_true(self: &Arc<Self>) -> bool {
        true
    }
}

/// `utils/jinja.py:guess_is_path`.
fn is_path(template: &str) -> bool {
    !template.contains('\n')
        && template.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext,
                "html" | "css" | "scss" | "py" | "md" | "json" | "js" | "xml" | "txt"
            )
        })
}

/// The `get_rendered_template` context other than `doc` and `meta`.
pub(super) fn layout_value(layout: Layout) -> Value {
    let column = |fields: Vec<Field>| {
        let fields = Value::from_iter(fields.into_iter().map(df_value));
        Value::from_pairs([("fields", fields)])
    };
    Value::from_iter(layout.into_iter().map(|page| {
        Value::from_iter(page.into_iter().map(|s| {
            let mut section = vec![
                (
                    "columns",
                    Value::from_iter(s.columns.into_iter().map(column)),
                ),
                ("has_data", Value::from(s.has_data)),
            ];
            section.extend(s.label.map(|l| ("label", Value::from(l))));
            Value::from_pairs(section)
        }))
    }))
}

fn df_value(field: Field) -> Value {
    Value::from_object(DfObj(field))
}

/// Document values as in Python (dates stay date objects).
fn to_value(v: &Kv) -> Value {
    match v {
        Kv::Null => Value::from(()),
        Kv::Int(i) => Value::from(*i),
        Kv::Float(f) => Value::from(*f),
        Kv::Str(s) => Value::from(s.as_str()),
        Kv::Json(j) => Value::from(Serde(j)),
        Kv::Date(_) | Kv::Datetime(_) | Kv::Time(_) => Value::from_object(DateObj(v.clone())),
    }
}

/// The argument of `cint` and `flt`; for anything but text, numbers, and bool the result is always 0.
pub(super) fn from_value(v: &Value) -> Kv {
    if is_undefined(v) {
        return Kv::Null;
    }
    match v.kind() {
        ValueKind::String | ValueKind::Number | ValueKind::Bool => {
            pyval::from_json(&serde_json::to_value(v).unwrap_or(Json::Null))
        }
        _ => Kv::Null,
    }
}

/// `str(v)` Python.
pub(super) fn text(v: &Value) -> Result<String, Error> {
    if let Some(s) = v.as_str() {
        return Ok(s.to_owned());
    }
    if let Some(d) = v.downcast_object_ref::<DateObj>() {
        return Ok(d.text());
    }
    if let Some(s) = special(v) {
        return s.text().ok_or_else(|| s.refused());
    }
    let mut out = String::new();
    write_repr(&mut out, v)?;
    Ok(out)
}

/// `text` for `Markup(v)` and `escape(v)`: both call `v.__html__()`, and `frappe._dict` answers attributes that it
/// does not know with `None`, so Jinja2 raises an error.
fn html_text(v: &Value) -> Result<String, Error> {
    match v.downcast_object_ref::<DictObj>() {
        Some(_) => missing("frappe._dict", "__html__"),
        None => text(v),
    }
}

/// `dict` or `frappe._dict`. In minijinja, `loop`, `namespace`, and the result of `import` also have the form of a
/// `Map`.
pub(super) fn is_dict(v: &Value) -> bool {
    v.downcast_object_ref::<indexmap::IndexMap<Value, Value>>()
        .is_some()
        || v.downcast_object_ref::<DictObj>().is_some()
}

pub(super) fn is_tuple(v: &Value) -> bool {
    v.is_tuple() || v.downcast_object_ref::<Group>().is_some()
}

/// `repr(v)` Python.
pub(super) fn write_repr(out: &mut String, v: &Value) -> Result<(), Error> {
    match v.kind() {
        ValueKind::None => out.push_str("None"),
        ValueKind::Bool => out.push_str(if v.is_true() { "True" } else { "False" }),
        ValueKind::Number => match f64::try_from(v.clone()) {
            Ok(f) if !v.is_integer() => out.push_str(&py_float_repr(f)),
            _ => out.push_str(&v.to_string()),
        },
        ValueKind::String => {
            out.push_str(&karat_core::pyrepr::py_repr_str(
                v.as_str().unwrap_or_default(),
            ));
        }
        ValueKind::Seq => {
            let (open, close) = if is_tuple(v) { ('(', ')') } else { ('[', ']') };
            out.push(open);
            for (i, item) in v.try_iter()?.enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                write_repr(out, &item)?;
            }
            out.push_str(if is_tuple(v) && v.len() == Some(1) {
                ","
            } else {
                ""
            });
            out.push(close);
        }
        ValueKind::Map if is_dict(v) => {
            out.push('{');
            for (i, key) in v.try_iter()?.enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                write_repr(out, &key)?;
                out.push_str(": ");
                write_repr(out, &v.get_item(&key)?)?;
            }
            out.push('}');
        }
        // Upstream's `DebugUndefined` prints the cause, which is not known here.
        ValueKind::Undefined => {
            return Err(unsupported("Jinja Print Format: printing a missing value"));
        }
        _ => return Err(unsupported("Jinja Print Format: printing an object")),
    }
    Ok(())
}

/// `frappe`, `frappe.utils`, and `frappe.session`: a `dict` of which only a part exists here.
pub(super) fn is_partial(v: &Value) -> bool {
    v.downcast_object_ref::<FrappeObj>().is_some()
        || v.downcast_object_ref::<UtilsObj>().is_some()
        || v.downcast_object_ref::<SessionObj>().is_some()
}

/// The value for type tests: `Markup` is also `str`, and a variable that does not exist is `Undefined`.
fn plain(v: Value) -> Result<Value, Error> {
    if is_partial(&v) {
        return missing("frappe", "as a dict");
    }
    Ok(match special(&v) {
        None => v,
        Some(s) => match &s.kind {
            Kind::Markup(s) => Value::from(s.as_str()),
            Kind::Missing(_) | Kind::Absent | Kind::Nothing => Value::UNDEFINED,
            Kind::Unported(_) => return Err(s.refused()),
        },
    })
}

/// `a == b` Python.
pub(super) fn equals(a: &Value, b: &Value) -> Result<bool, Error> {
    // `Undefined` only equals another of the same class.
    let is_nothing = |v: &Value| special(v).is_some_and(|s| matches!(s.kind, Kind::Nothing));
    if is_undefined(a) && is_undefined(b) && is_nothing(a) != is_nothing(b) {
        return Ok(false);
    }
    let (a, b) = (plain(a.clone())?, plain(b.clone())?);
    match (a.kind(), b.kind()) {
        (ValueKind::Seq, ValueKind::Seq) => {
            if is_tuple(&a) != is_tuple(&b) || a.len() != b.len() {
                return Ok(false);
            }
            for (a, b) in a.try_iter()?.zip(b.try_iter()?) {
                if !equals(&a, &b)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (ValueKind::Map, ValueKind::Map) if is_dict(&a) && is_dict(&b) => {
            if a.len() != b.len() {
                return Ok(false);
            }
            for key in a.try_iter()? {
                let found = b.get_item(&key)?;
                let is_missing = found.is_undefined() && !is_in(&key, &b)?;
                if is_missing || !equals(&a.get_item(&key)?, &found)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        // `range`, `dict.items()`, and generators.
        (kind, other) if [kind, other].contains(&ValueKind::Iterable) => {
            Err(unsupported("Jinja Print Format: comparing an iterator"))
        }
        (ValueKind::Map | ValueKind::Plain, ValueKind::Map | ValueKind::Plain) => {
            let doc = |v: &Value| v.downcast_object_ref::<DocObj>().map(|d| d.row.clone());
            if let (Some(a), Some(b)) = (doc(&a), doc(&b)) {
                return Ok(a == b);
            }
            let is_date = |v: &Value| v.downcast_object_ref::<DateObj>().is_some();
            match is_date(&a) || is_date(&b) {
                true => Ok(a == b),
                false => Err(unsupported("Jinja Print Format: comparing an object")),
            }
        }
        _ => Ok(match (number(&a), number(&b)) {
            (Some(a), Some(b)) => a.order(b) == Some(Ordering::Equal),
            _ => a == b,
        }),
    }
}

/// The order of `a` and `b` for `<` and similar.
pub(super) fn order(a: &Value, b: &Value) -> Result<Ordering, Error> {
    let (a, b) = (plain(a.clone())?, plain(b.clone())?);
    if (a.kind(), b.kind()) == (ValueKind::Seq, ValueKind::Seq) && is_tuple(&a) == is_tuple(&b) {
        for (a, b) in a.try_iter()?.zip(b.try_iter()?) {
            if !equals(&a, &b)? {
                return order(&a, &b);
            }
        }
        return Ok(a.len().cmp(&b.len()));
    }
    let date = |v: &Value| v.downcast_object::<DateObj>();
    let numbers = number(&a).zip(number(&b));
    let found = match (date(&a), date(&b)) {
        (Some(a), Some(b)) => a.compare(&b),
        _ if numbers.is_some() => numbers.and_then(|(a, b)| a.order(b)),
        _ => a.as_str().zip(b.as_str()).map(|(a, b)| a.cmp(b)),
    };
    found.ok_or_else(|| unsupported("Jinja Print Format: order of two different types"))
}

/// `item in container` Python.
fn is_in(item: &Value, container: &Value) -> Result<bool, Error> {
    let container = plain(container.clone())?;
    if let Some(text) = container.as_str() {
        return match str_of(item) {
            Some(s) => Ok(text.contains(s)),
            None => Err(unsupported(
                "Jinja Print Format: something that is not text inside text",
            )),
        };
    }
    if is_dict(&container) {
        ops::hashed(item)?;
    }
    for member in items(&container)? {
        if equals(item, &member)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Templates are read through the www loader (installed apps from last to first, then frappe).
fn base(mut env: Environment<'static>, files: AppFiles, apps: Vec<String>) -> Environment<'static> {
    // On by default in debug builds: the error text would then contain the values of template variables.
    env.set_debug(false);
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.set_loader(move |name| env::load(&files, &SourceFiles::default(), &apps, name));
    env.set_formatter(|out, state, v| {
        if !matches!(state.auto_escape(), AutoEscape::None) {
            return Err(unsupported("Jinja Print Format: autoescape"));
        }
        match str_of(v) {
            Some(s) => out.write_str(s)?,
            None => out.write_str(&text(v)?)?,
        }
        Ok(())
    });
    env
}

/// Template css (`templates/styles/standard.css`, `templates/print_formats/preview_page.css`).
pub(super) fn render_css(
    files: &AppFiles,
    apps: &[String],
    name: &str,
    context: Value,
) -> FrappeResult<String> {
    let env = base(Environment::new(), files.clone(), apps.to_vec());
    env.get_template(name)
        .and_then(|t| t.render(context))
        // STUB S-DESK-10: an app file that replaces it and uses Frappe filters or functions.
        .map_err(|e| FrappeError::not_implemented(format!("{name}: {e:#}")))
}

/// The environment for one render: empty, then filled only with what is registered.
fn environment(p: &Arc<Print>) -> Environment<'static> {
    let mut env = base(Environment::empty(), p.files.clone(), p.apps.clone());
    env.set_unknown_method_callback(ops::method);
    let (files, apps) = (p.files.clone(), p.apps.clone());
    env.set_loader(move |name| {
        let role = IMPORTED.iter().find_map(|(_, prefix, role)| {
            let name = name.strip_prefix(prefix)?;
            Some((name, *role))
        });
        let (name, role) = role.unwrap_or((name, Role::Included));
        let source = env::load(&files, &SourceFiles::default(), &apps, name)?;
        let source = source.map(|source| rewrite(&normalized(&source), role));
        source.transpose()
    });
    env.add_function("range", |args: Rest<Value>| {
        let args: Option<Vec<isize>> = args.iter().map(ops::index).collect();
        match args.as_deref() {
            Some([stop]) => functions::range(*stop, None, None),
            Some([start, stop]) => functions::range(*start, Some(*stop), None),
            Some([start, stop, step]) => functions::range(*start, Some(*stop), Some(*step)),
            _ => Err(unsupported("Jinja Print Format: range(...)")),
        }
    });
    env.add_function(
        "dict",
        |args: Rest<Value>, kwargs: Kwargs| match &args[..] {
            [] => functions::dict(None, kwargs),
            [v] if is_dict(v) => functions::dict(Some(v.clone()), kwargs),
            _ => Err(unsupported("Jinja Print Format: dict(...)")),
        },
    );
    env.add_function("namespace", |args: Option<ValueOrKwargs>| match &args {
        Some(v) if !v.is_kwargs() => Err(unsupported("Jinja Print Format: namespace(...)")),
        _ => functions::namespace(args),
    });
    add_tests(&mut env);
    add_filters(&mut env, p);
    let print = p.clone();
    env.add_function(
        "_",
        move |msg: Value, lang: Option<Value>, context: Option<Value>, kwargs: Kwargs| {
            let lang = lang.or(kwargs.get("lang")?);
            let context = context.or(kwargs.get("context")?);
            kwargs.assert_all_used()?;
            if lang.is_some_and(|l| l.is_true() && l.as_str() != Some("en")) {
                return Err(unsupported("Jinja Print Format: _() with lang"));
            }
            print.translate(&msg, context.as_ref())
        },
    );
    env.add_function("resolve_class", |args: Rest<Value>| {
        match args.iter().any(has_undefined) {
            true => missing("resolve_class", "missing value"),
            false => resolve_class(args),
        }
    });
    env.add_function("guess_mimetype", |name: Value| {
        let (kind, encoding) = match name.as_str() {
            Some(s) => mime(s)?,
            None => {
                return Err(unsupported(
                    "Jinja Print Format: guess_mimetype of something that is not text",
                ));
            }
        };
        Ok(Value::from(Tuple::from(vec![
            Value::from(kind),
            Value::from(encoding),
        ])))
    });
    let print = p.clone();
    env.add_function(
        "get_visible_columns",
        move |rows: Value, _meta: Value, df: Value| {
            let field = df
                .downcast_object_ref::<DfObj>()
                .and_then(|d| d.0.df().fieldname());
            match (rows.downcast_object_ref::<RowsObj>(), field) {
                (Some(rows), Some(field)) if rows.field == field => {
                    Ok(print.visible_columns(field))
                }
                _ => Err(unsupported(
                    "Jinja Print Format: get_visible_columns on other data",
                )),
            }
        },
    );
    env.add_global("frappe", Value::from_object(FrappeObj(p.clone())));
    env
}

/// The `import` filter, the template name prefix that it sets, and how the template is used.
const IMPORTED: [(&str, &str, Role); 2] = [
    (rewrite::IMPORT, "import:", Role::AloneModule),
    (rewrite::IMPORT_CONTEXT, "import+:", Role::Module),
];

type TextFilter = fn(&str) -> String;

fn add_filters(env: &mut Environment<'_>, p: &Arc<Print>) {
    for (name, names, filter) in ops::FILTERS {
        env.add_filter(name, move |v: Value, args: Rest<Value>, kwargs: Kwargs| {
            filter(&v, &ops::bind(names, &args, &kwargs)?)
        });
    }
    for (name, names, filter) in ops::GENERATORS {
        let print = p.clone();
        env.add_filter(name, move |v: Value, args: Rest<Value>, kwargs: Kwargs| {
            let found = filter(&v, &ops::bind(names, &args, &kwargs)?)?;
            Ok::<_, Error>(print.generator(items(&found)?))
        });
    }
    let print = p.clone();
    env.add_filter(
        "map",
        move |state: &mut State<'_, '_>, v: Value, args: Rest<ValueOrKwargs>| {
            let args = args.into_values();
            let (args, kwargs): (&[Value], Kwargs) = from_args(&args)?;
            Ok::<_, Error>(print.generator(ops::map(state, &v, (args, &kwargs))?))
        },
    );
    for (name, how) in [
        ("select", (true, false)),
        ("selectattr", (true, true)),
        ("reject", (false, false)),
        ("rejectattr", (false, true)),
    ] {
        let print = p.clone();
        env.add_filter(
            name,
            move |state: &mut State<'_, '_>, v: Value, args: Rest<ValueOrKwargs>| {
                let args = args.into_values();
                let (args, kwargs): (&[Value], Kwargs) = from_args(&args)?;
                Ok::<_, Error>(print.generator(ops::select(state, &v, (args, &kwargs), how)?))
            },
        );
    }
    env.add_filter(rewrite::CONCAT, |v: Value, rest: Rest<Value>| {
        concat(&v, &rest)
    });
    env.add_filter(rewrite::KEY, |v: Value| ops::hashed(&v).map(|()| v));
    // `a < b < c`: operator names and their values alternate.
    env.add_filter(rewrite::CHAIN, |v: Value, rest: Rest<Value>| {
        let mut left = &v;
        for pair in rest.chunks(2) {
            let [symbol, right] = pair else { break };
            let found = COMPARE
                .iter()
                .find(|(name, ..)| symbol.as_str() == Some(*name));
            let Some((_, _, compare)) = found else { break };
            if !compare(left, right)? {
                return Ok(false);
            }
            left = right;
        }
        Ok::<_, Error>(true)
    });
    for filter in [rewrite::NAME, rewrite::NAME_MACRO] {
        let print = p.clone();
        env.add_filter(filter, move |state: &State, v: Value, has_names: bool| {
            let names = |v: &Value| {
                let is_list = v.kind() == ValueKind::Seq && v.is_true();
                Ok::<_, Error>(is_list && items(v)?.iter().all(|v| str_of(v).is_some()))
            };
            let mut includers = lock(&print.includers);
            if filter == rewrite::NAME_MACRO && includers.iter().any(|name| name != state.name()) {
                return Err(unsupported("Jinja Print Format: include inside a macro"));
            }
            if has_names {
                includers.insert(state.name().to_owned());
            }
            match str_of(&v) {
                Some(s) => Ok(Value::from(s)),
                None if names(&v)? => Ok(v),
                None => Err(unsupported("Jinja Print Format: include without a name")),
            }
        });
    }
    env.add_filter(rewrite::NAME_ALONE, |_: Value| {
        let feature = "Jinja Print Format: include inside a template imported without context";
        Err::<Value, _>(unsupported(feature))
    });
    env.add_filter(rewrite::TEXT, |v: Value| match str_of(&v) {
        Some(_) => Ok(v),
        None => Err(unsupported(
            "Jinja Print Format: filter block whose result is not text",
        )),
    });
    for (filter, prefix, _) in IMPORTED {
        let print = p.clone();
        env.add_filter(
            filter,
            move |state: &State, v: Value, has_names: Option<bool>| {
                if has_names == Some(true) {
                    lock(&print.includers).insert(state.name().to_owned());
                }
                match str_of(&v) {
                    Some(s) => Ok(format!("{prefix}{s}")),
                    None => Err(unsupported("Jinja Print Format: import without a name")),
                }
            },
        );
    }
    env.add_filter(rewrite::EXPORT, |v: Value, name: String| {
        let found = v.get_attr(&name)?;
        match found.is_undefined() {
            true => missing("import", &name),
            false => Ok(found),
        }
    });
    let print = p.clone();
    env.add_filter(rewrite::ARGUMENT, move |v: Value| match v.is_undefined() {
        true => print.wrap(Kind::Absent),
        false => v,
    });
    let print = p.clone();
    env.add_filter(rewrite::NOTHING, move |_: Value| print.wrap(Kind::Nothing));
    env.add_filter(
        rewrite::ABSENT,
        |state: &State<'_, '_>, empty: Value, name: String| match state.lookup(&name) {
            Some(v) if !is_undefined(&v) => missing("variable not visible yet in Jinja2", &name),
            _ => Ok(empty),
        },
    );
    env.add_filter("format", |v: Value, args: Rest<Value>| {
        format_percent(&text(&v)?, &args)
    });
    env.add_filter("urlencode", |v: Value| ops::quote(&v));
    for name in ["e", "escape"] {
        let print = p.clone();
        env.add_filter(name, move |v: Value| print.escape(v));
    }
    let print = p.clone();
    env.add_filter("safe", move |v: Value| {
        Ok::<_, Error>(print.wrap(Kind::Markup(html_text(&v)?)))
    });
    let filters: [(&str, TextFilter); 3] = [
        ("upper", str::to_uppercase),
        ("lower", str::to_lowercase),
        ("capitalize", py::capitalize),
    ];
    for (name, filter) in filters {
        let print = p.clone();
        env.add_filter(name, move |v: Value| print.text_filter(&v, filter));
    }
    let print = p.clone();
    env.add_filter("trim", move |v: Value, chars: Rest<Value>| {
        let chars = match &chars[..] {
            [] => None,
            [chars] if chars.is_none() => None,
            [chars] if str_of(chars).is_some() => str_of(chars),
            _ => return missing("trim", "chars"),
        };
        print.text_filter(&v, |s| match chars {
            Some(chars) => s.trim_matches(|c: char| chars.contains(c)).to_owned(),
            None => s.trim_matches(py::is_space).to_owned(),
        })
    });
}

/// Jinja2 tests (`is ...`, and names in `select` and similar).
fn add_tests(env: &mut Environment<'_>) {
    // `hasattr(v, "__html__")`, and `frappe._dict` answers any attribute.
    env.add_test("escaped", |v: Value| {
        let is_markup = special(&v).is_some_and(|s| s.markup().is_some());
        plain(v).map(|v| is_markup || v.downcast_object_ref::<DictObj>().is_some())
    });
    env.add_test("defined", |v: Value| !is_undefined(&v));
    env.add_test("undefined", |v: Value| is_undefined(&v));
    for (filter, names, compare) in COMPARE {
        env.add_filter(filter, move |a: Value, b: Value| compare(&a, &b));
        for name in names {
            env.add_test(*name, move |a: Value, b: Value| compare(&a, &b));
        }
    }
    for (name, test) in TYPE_TESTS {
        env.add_test(name, move |v: Value| plain(v).map(|v| test(&v)));
    }
    env.add_test("sequence", |v: Value| match plain(v)?.kind() {
        ValueKind::Map | ValueKind::Seq | ValueKind::String | ValueKind::Undefined => Ok(true),
        // A slice of a list also has this form.
        ValueKind::Iterable => Err(unsupported(
            "Jinja Print Format: is sequence on an iterator",
        )),
        _ => Ok(false),
    });
    for (name, test) in [
        ("lower", builtin::is_lower as fn(&Value) -> bool),
        ("upper", builtin::is_upper),
    ] {
        env.add_test(name, move |v: Value| {
            text(&v).map(|s| test(&Value::from(s)))
        });
    }
    // `v % by == rest`.
    let rest = |v: &Value, by: Num, rest: f64| match number(v).and_then(|v| v.rem(by)) {
        Some(found) => Ok(found.float() == rest),
        None => Err(unsupported("Jinja Print Format: remainder")),
    };
    env.add_test("odd", move |v: Value| rest(&v, Num::Int(2), 1.0));
    env.add_test("even", move |v: Value| rest(&v, Num::Int(2), 0.0));
    env.add_test("divisibleby", move |v: Value, by: Value| {
        match number(&by) {
            Some(by) => rest(&v, by, 0.0),
            None => Err(unsupported("Jinja Print Format: remainder")),
        }
    });
}

fn mime(name: &str) -> Result<(Option<String>, Option<String>), Error> {
    karat_doc::file::mime::guess_type(name)
        .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.message))
}

/// `utils/data.py:is_image`.
fn is_image(v: &Value) -> Result<bool, Error> {
    let name = str_of(v).unwrap_or_default();
    let name = name.split('?').next().unwrap_or_default();
    Ok(mime(name)?.0.is_some_and(|t| t.starts_with("image/")))
}

fn missing<T>(what: &str, name: &str) -> Result<T, Error> {
    Err(unsupported(format!("Jinja Print Format: {what}.{name}")))
}

/// `getattr` failed: a value that becomes an error as soon as it is used.
fn missing_value(what: &str, name: &str) -> Option<Value> {
    Some(Value::from(unsupported(format!(
        "Jinja Print Format: {what}.{name}"
    ))))
}

/// The document or one of its child rows.
#[derive(Debug)]
struct DocObj {
    p: Arc<Print>,
    /// Table field and row number.
    row: Option<(String, usize)>,
}

impl DocObj {
    fn document(&self) -> &Document {
        let row = |(field, i): &(String, usize)| self.p.doc.children.get(field)?.get(*i);
        self.row.as_ref().and_then(row).unwrap_or(&self.p.doc)
    }

    fn value(&self, name: &str) -> Option<Value> {
        match &self.row {
            Some((field, i)) => self.p.rows.get(field)?.get(*i)?.get(name).cloned(),
            None if self.p.rows.contains_key(name) => Some(Value::from_object(RowsObj {
                p: self.p.clone(),
                field: name.to_owned(),
            })),
            None => self.p.values.get(name).cloned(),
        }
    }

    fn meta(&self) -> Option<Arc<DocMeta>> {
        lock(&self.p.format)
            .doc_meta(&self.document().doctype)
            .cloned()
    }

    fn is_masked(&self, field: &str) -> bool {
        match &self.row {
            Some((table, _)) => self
                .p
                .masked
                .children
                .get(table)
                .is_some_and(|m| m.contains(field)),
            None => self.p.masked.parent.contains(field),
        }
    }

    fn get_formatted(&self, args: &[Value]) -> Result<Value, Error> {
        let (field, doc, kwargs): (String, Option<Value>, Kwargs) = from_args(args)?;
        let flag = |key: &str| {
            Ok::<_, Error>(
                kwargs
                    .get::<Option<Value>>(key)?
                    .is_some_and(|v| v.is_true()),
            )
        };
        let (translated, absolute) = (flag("translated")?, flag("absolute_value")?);
        kwargs.assert_all_used()?;
        if self.is_masked(&field) {
            return Ok(self.value(&field).unwrap_or_default());
        }
        let doc = doc.filter(Value::is_true);
        let parent = match &doc {
            Some(d) => match d.downcast_object_ref::<DocObj>() {
                Some(d) => d.document(),
                None => return missing("doc", "get_formatted(doc=...)"),
            },
            None => &self.p.doc,
        };
        let absolute = absolute || parent.get("absolute_value").is_some_and(pyval::truthy);
        format_env::get_formatted(
            &mut lock(&self.p.format),
            &self.p.tr,
            self.document(),
            parent,
            &field,
            translated,
            absolute,
        )
        .map(|v| to_value(&v))
        .map_err(|e| self.p.fail(e))
    }
}

impl Object for DocObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    /// `doc[key]` = `getattr(doc, key)`.
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get_value_by_str(str_of(key)?)
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        // `doc[df.options]` with empty options.
        if name.is_empty() {
            return None;
        }
        // The Jinja2 sandbox rejects attributes that start with `_`.
        if name.starts_with('_') {
            return missing_value("doc", name);
        }
        if let Some(v) = self.value(name) {
            return Some(v);
        }
        let meta = self.meta()?;
        match name {
            "doctype" => Some(Value::from(self.document().doctype.as_str())),
            // `Document.docstatus`: `DocStatus(cint(...))`.
            "docstatus" => Some(Value::from(0)),
            // `Document.init_valid_columns`.
            "idx" => Some(Value::from(0)),
            "meta" => Some(Value::from_object(MetaObj(meta))),
            "parent_doc" if self.row.is_some() => Some(self.p.doc_value()),
            _ if meta.has_field(name)
                || DEFAULT_FIELDS.contains(&name)
                || (self.row.is_some() && CHILD_TABLE_FIELDS.contains(&name)) =>
            {
                Some(Value::from(()))
            }
            _ if OPTIONAL_ATTRS.contains(&name) => None,
            // Not a field, and not a member of the controller class.
            _ if matches!(doc_attr(self.document(), &meta, name), Ok(DocAttr::Missing)) => None,
            _ => missing_value("doc", name),
        }
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        match method {
            "get" => {
                // `get(key, filters)`: a truthy text or number becomes the default, a falsy one is ignored.
                let (name, default): (Value, Option<Value>) = from_args(args)?;
                ops::hashed(&name)?;
                let default = default.filter(Value::is_true);
                if default.as_ref().is_some_and(|d| d.kind() == ValueKind::Map) {
                    return missing("doc", "get(filters=...)");
                }
                let name = str_of(&name);
                if name == Some("doctype") {
                    return Ok(Value::from(self.document().doctype.as_str()));
                }
                let found = name.and_then(|name| self.value(name)).or(default);
                Ok(found.unwrap_or_else(|| Value::from(())))
            }
            "get_formatted" => self.get_formatted(args),
            _ => missing("doc", method),
        }
    }
}

/// All rows of one child table.
#[derive(Debug)]
struct RowsObj {
    p: Arc<Print>,
    field: String,
}

impl Object for RowsObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Seq
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let i = key.as_usize()?;
        self.p.rows.get(&self.field)?.get(i)?;
        Some(Value::from_object(DocObj {
            p: self.p.clone(),
            row: Some((self.field.clone(), i)),
        }))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Seq(self.p.rows.get(&self.field).map_or(0, Vec::len))
    }
}

/// One DocField (`meta.get_field(...)`, layout content, or a table column).
#[derive(Debug)]
struct DfObj(Field);

impl Object for DfObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get_value_by_str(str_of(key)?)
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        match name {
            "start" => Some(Value::from(self.0.start)),
            "end" => Some(Value::from(self.0.end)),
            _ => self.0.df().get(name).map(to_value),
        }
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        match method {
            "get" => {
                // `BaseDocument.get`: a falsy default is ignored.
                let (name, default): (String, Option<Value>) = from_args(args)?;
                Ok(self
                    .get_value_by_str(&name)
                    .or(default.filter(Value::is_true))
                    .unwrap_or_else(|| Value::from(())))
            }
            _ => missing("docfield", method),
        }
    }
}

#[derive(Debug)]
struct MetaObj(Arc<DocMeta>);

impl MetaObj {
    fn field(&self, name: &str) -> Option<Value> {
        let index = self
            .0
            .fields
            .iter()
            .rposition(|f| f.fieldname() == Some(name))?;
        Some(df_value(Field::new(&self.0, index)))
    }
}

impl Object for MetaObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get_value_by_str(str_of(key)?)
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        match (name, self.0.get(name)) {
            ("name", _) => Some(Value::from(self.0.name.as_str())),
            ("fields", _) => Some(Value::from_iter(
                (0..self.0.fields.len()).map(|i| df_value(Field::new(&self.0, i))),
            )),
            (_, Some(v)) => Some(to_value(v)),
            _ => missing_value("meta", name),
        }
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        let name = args.first().and_then(Value::as_str).unwrap_or_default();
        match (method, args.len()) {
            ("get_field", 1) => Ok(self.field(name).unwrap_or_else(|| Value::from(()))),
            ("has_field", 1) => Ok(Value::from(self.0.has_field(name))),
            _ => missing("meta", method),
        }
    }
}

/// `date`, `datetime`, or `timedelta`; can only be printed, compared, and `strftime`d.
#[derive(Debug)]
struct DateObj(Kv);

impl DateObj {
    fn text(&self) -> String {
        match &self.0 {
            Kv::Time(td) => serialize::py_str_timedelta(*td),
            v => pyval::cstr(v),
        }
    }

    /// `strftime(format)`. Day and month names are in English, like the `C` locale of the Python process.
    fn strftime(&self, format: &str) -> Option<String> {
        let at = match &self.0 {
            Kv::Date(date) => date.midnight(),
            Kv::Datetime(at) => *at,
            _ => return None,
        };
        let (day, month) = (at.weekday().to_string(), at.month().to_string());
        let (mut out, mut chars) = (String::new(), format.chars());
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next()? {
                'd' => write!(out, "{:02}", at.day()),
                'm' => write!(out, "{:02}", u8::from(at.month())),
                'Y' if at.year() >= 1000 => write!(out, "{}", at.year()),
                'y' => write!(out, "{:02}", at.year().rem_euclid(100)),
                'a' => write!(out, "{}", day.get(..3)?),
                'A' => write!(out, "{day}"),
                'b' => write!(out, "{}", month.get(..3)?),
                'B' => write!(out, "{month}"),
                'j' => write!(out, "{:03}", at.ordinal()),
                'H' => write!(out, "{:02}", at.hour()),
                'I' => write!(out, "{:02}", (at.hour() + 11) % 12 + 1),
                'M' => write!(out, "{:02}", at.minute()),
                'S' => write!(out, "{:02}", at.second()),
                'f' => write!(out, "{:06}", at.microsecond()),
                'p' => write!(out, "{}", if at.hour() < 12 { "AM" } else { "PM" }),
                '%' => write!(out, "%"),
                _ => return None,
            }
            .ok()?;
        }
        Some(out)
    }

    /// The order of two values of the same type.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        match (&self.0, &other.0) {
            (Kv::Date(a), Kv::Date(b)) => Some(a.cmp(b)),
            (Kv::Datetime(a), Kv::Datetime(b)) => Some(a.cmp(b)),
            (Kv::Time(a), Kv::Time(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}

impl Object for DateObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        missing_value("date", name)
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        match (method, args) {
            ("strftime", [format]) => str_of(format)
                .and_then(|format| self.strftime(format))
                .map(Value::from)
                .ok_or_else(|| unsupported("Jinja Print Format: strftime with this format")),
            _ => Err(Error::from(ErrorKind::UnknownMethod)),
        }
    }

    fn is_true(self: &Arc<Self>) -> bool {
        pyval::truthy(&self.0)
    }

    fn custom_cmp(self: &Arc<Self>, other: &DynObject) -> Option<Ordering> {
        self.compare(other.downcast_ref()?)
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// `frappe._dict` (`doc` in a Letter Head): `doc.items` is the method, `doc["items"]` the field value.
#[derive(Debug)]
pub(super) struct DictObj(indexmap::IndexMap<String, Value>);

impl Object for DictObj {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.0.get(str_of(key)?).cloned()
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        if name.starts_with('_') || DICT_METHODS.contains(&name) {
            return missing_value("doc", name);
        }
        // `_dict.__getattr__ = dict.get`.
        Some(self.0.get(name).cloned().unwrap_or_else(|| Value::from(())))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.0.keys().map(|k| Value::from(k.as_str())).collect())
    }
}

/// `doc.as_dict()` as `frappe._dict`; dates stay date objects.
pub(super) fn dict_value(dict: &Map<String, Json>, doc: &Document) -> Value {
    let item = |(key, v): (&String, &Json)| {
        let value = match (v, doc.get(key), doc.children.get(key)) {
            (Json::Array(rows), _, Some(docs)) => {
                Value::from_iter(rows.iter().zip(docs).map(|(r, d)| match r {
                    Json::Object(r) => dict_value(r, d),
                    other => Value::from(Serde(other)),
                }))
            }
            (Json::String(_), Some(d @ (Kv::Date(_) | Kv::Datetime(_) | Kv::Time(_))), _) => {
                to_value(d)
            }
            _ => Value::from(Serde(v)),
        };
        (key.clone(), value)
    };
    Value::from_object(DictObj(dict.iter().map(item).collect()))
}

/// `frappe.session`; keys other than `user` are not ported yet.
#[derive(Debug)]
struct SessionObj(String);

impl Object for SessionObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        match str_of(key)? {
            "user" => Some(Value::from(self.0.as_str())),
            name => missing_value("frappe.session", name),
        }
    }
}

/// The `frappe` namespace in templates.
#[derive(Debug)]
struct FrappeObj(Arc<Print>);

impl Object for FrappeObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        match name {
            "session" => Some(Value::from_object(SessionObj(self.0.user.clone()))),
            "utils" => Some(Value::from_object(UtilsObj(self.0.clone()))),
            _ => missing_value("frappe", name),
        }
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        match method {
            "get_meta" => {
                let (doctype,): (String,) = from_args(args)?;
                match lock(&self.0.format).doc_meta(&doctype) {
                    Some(m) => Ok(Value::from_object(MetaObj(m.clone()))),
                    None => missing("frappe", &format!("get_meta({doctype})")),
                }
            }
            "render_template" => {
                let (template, context): (Value, Option<Value>) = from_args(args)?;
                if args.get(1).is_some_and(is_undefined) {
                    return missing(
                        "frappe",
                        "render_template with a context that is not a dict",
                    );
                }
                let template = match str_of(&template) {
                    Some(s) if !s.is_empty() => s.to_owned(),
                    _ if !template.is_true() => return Ok(Value::from("")),
                    _ => {
                        return missing(
                            "frappe",
                            "render_template with something that is not text",
                        );
                    }
                };
                if let Err(e) = check_template(&template) {
                    return Err(self.0.fail(e));
                }
                if let Some(context) = &context {
                    if !is_dict(context) {
                        return missing(
                            "frappe",
                            "render_template with a context that is not a dict",
                        );
                    }
                    for name in items(context)? {
                        if context.get_item(&name)?.is_undefined() {
                            return missing("frappe", "render_template with a missing value");
                        }
                    }
                }
                let context = context.unwrap_or_else(|| minijinja::context! {});
                self.0.render_user(&template, context).map(Value::from)
            }
            _ => missing("frappe", method),
        }
    }
}

/// `render_template`: `.__` is rejected unless `template` is a path.
pub(super) fn check_template(template: &str) -> FrappeResult<()> {
    if template.contains(".__") && !is_path(template) {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            "Illegal template",
        ));
    }
    Ok(())
}

/// `frappe.utils` in templates.
#[derive(Debug)]
struct UtilsObj(Arc<Print>);

impl UtilsObj {
    /// Date argument: `date`, `datetime`, a falsy value, or a text with a complete date (`2026-02-03`,
    /// `03/02/2026`). `dateutil` completes other texts with today's date.
    fn date(v: &Value) -> Result<Kv, Error> {
        let is_full = |text: &str| {
            let date = text.split([' ', 'T']).next().unwrap_or_default();
            let parts: Vec<&str> = date.split(['-', '/']).collect();
            let is_number = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            let is_year = |p: Option<&&str>| p.is_some_and(|p| p.len() == 4);
            let has_year = is_year(parts.first()) || is_year(parts.last());
            text.is_empty() || (parts.len() == 3 && has_year && parts.iter().all(is_number))
        };
        match (v.downcast_object_ref::<DateObj>(), str_of(v)) {
            (Some(DateObj(date @ (Kv::Date(_) | Kv::Datetime(_)))), _) => Ok(date.clone()),
            (None, Some(text)) if is_full(text) => Ok(Kv::from(text)),
            (None, None) if !v.is_true() => Ok(Kv::Null),
            _ => missing("frappe.utils", "date from this value"),
        }
    }

    /// `format_date(v, pattern)`; `formatdate` is its old name.
    fn format_date(&self, v: &Value, pattern: Option<&Value>) -> Result<Value, Error> {
        let pattern = match pattern.filter(|p| p.is_true()) {
            Some(p) => match str_of(p) {
                Some(p) => Some(p),
                None => return missing("frappe.utils", "formatdate with this format"),
            },
            None => None,
        };
        let env = lock(&self.0.format);
        let settings = env.settings();
        let pattern = pattern.unwrap_or(&settings.date_format);
        let text = format_date_as(settings, &Self::date(v)?, pattern);
        text.map(Value::from).map_err(|e| self.0.fail(e))
    }

    /// `getdate(v)`.
    fn getdate(&self, v: &Value) -> Result<Value, Error> {
        let env = lock(&self.0.format);
        let date = getdate_or(env.settings(), &Self::date(v)?, env.now().date());
        let date = date.map_err(|e| self.0.fail(e))?;
        Ok(to_value(&date.map_or(Kv::Null, Kv::Date)))
    }
}

impl Object for UtilsObj {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        missing_value("frappe.utils", name)
    }

    fn call_method(
        self: &Arc<Self>,
        _state: &mut State<'_, '_>,
        method: &str,
        args: &[Value],
    ) -> Result<Value, Error> {
        match (method, args) {
            ("is_image", [v]) => is_image(v).map(Value::from),
            ("cint", [v]) => ops::cint(v),
            ("flt", [v]) => Ok(Value::from(num::flt(&from_value(v)))),
            ("formatdate" | "format_date", [v]) => self.format_date(v, None),
            ("formatdate" | "format_date", [v, pattern]) => self.format_date(v, Some(pattern)),
            ("getdate", []) => self.getdate(&Value::from(())),
            ("getdate", [v]) => self.getdate(v),
            ("now_datetime", []) => Ok(to_value(&Kv::Datetime(lock(&self.0.format).now()))),
            ("today" | "nowdate", []) => {
                let today = Kv::Date(lock(&self.0.format).now().date());
                Ok(Value::from(pyval::cstr(&today)))
            }
            _ => missing("frappe.utils", method),
        }
    }
}

#[cfg(test)]
#[path = "tests/jinja_random.rs"]
mod random;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::format_env::Snapshot;
    use karat_core::MetaRow;
    use karat_doc::Metas;
    use serde_json::json;
    use time::macros::{date, datetime};

    const CORPUS: &str = include_str!("../../tests/data/print_jinja.json");

    /// Expressions answered with D-4 although Jinja2 prints them.
    const OUTSIDE: [&str; 6] = [
        "{'a':1}|json",
        "s|striptags",
        "dt < dtm.date()",
        "l|tojson",
        "dt.year",
        "d.nope",
    ];

    /// The same for whole templates: operations on the results of `e` and `safe`, on variables that do not exist, names
    /// that are not ported yet, and forms that [`rewrite`] rejects.
    const OUTSIDE_TEMPLATES: [&str; 31] = [
        "{{ '{:%d-%m-%Y}'.format(dt) }}",
        "{{ s|e + '<' }}",
        "{{ '<' + s|e }}",
        "{{ s|e + s|e }}",
        "{{ ('<b>{0}</b>'|safe).format(s) }}",
        "{{ ('<b>{x}</b>'|safe).format(x=s) }}",
        "{{ ('<b>%s</b>'|safe) % s }}",
        "{{ ('<'|safe).join([s, 'x']) }}",
        "{{ (s|e).replace('a', '<') }}",
        "{{ (s|e).upper()|e }}",
        "{{ (s|e) * 2 }}",
        "{{ (s|e)[:5] }}",
        "{{ (s|e)|length }}",
        "{{ (s|e)|list|length }}",
        "{{ [s|e] }}",
        "{% for c in 'ab'|e %}{{ c }}-{% endfor %}",
        "{{ nope|first }}",
        "{{ get_toc is defined }}{{ _foo }}{{ args is none }}",
        "{% if get_toc %}x{% endif %}",
        "{{ caller }}",
        "{{ loop }}",
        "{% include [nope, 'test/body.html'] %}",
        "{{ d.nope ~ 'x' }}",
        "{% for r in [] %}{% macro m() %}x{% endmacro %}{% else %}kosong{% endfor %}",
        "{% for x in [1] %}{% macro m() %}{% include 'test/body.html' %}{% endmacro %}{{ m() }}{% endfor %}",
        "{% set g = [1, 2]|select %}{% for x in g %}{{ x }}{% endfor %}|{% for x in g %}{{ x }}{% else %}habis{% endfor %}",
        "{{ [1, 2]|select is sequence }}",
        "{{ ([1, 2]|select) == [1, 2] }}",
        "{{ none is sameas none }}|{{ t is sameas true }}|{{ 1 is sameas true }}",
        "{{ range(3) }}",
        "{% for x in [{'c': [{'c': []}]}] recursive %}{{ loop.depth }}{{ loop(x.c) }}{% endfor %}",
    ];

    fn empty() -> Arc<Print> {
        print_in("/tidak/ada", DocMeta::new("ToDo"))
    }

    fn print_in(root: impl Into<std::path::PathBuf>, meta: DocMeta) -> Arc<Print> {
        let site = SiteData {
            apps: vec!["frappe".into()],
            user: "Administrator".into(),
            tr: Translator::identity(),
            metas: Metas::single(meta),
            snapshot: Snapshot::for_test(),
        };
        let doc = Document::new("ToDo");
        Print::new(
            AppFiles::new(root),
            site,
            doc,
            MaskedNames::default(),
            vec![Some(0)],
        )
    }

    fn values() -> Value {
        let int = |n: i64| to_value(&Kv::Int(n));
        let float = |n: f64| to_value(&Kv::Float(n));
        let json = |v: Json| to_value(&Kv::Json(v));
        let time = |d: i64, s: i64, us: i64| {
            to_value(&Kv::Time(
                time::Duration::days(d)
                    + time::Duration::seconds(s)
                    + time::Duration::microseconds(us),
            ))
        };
        minijinja::context! {
            n => to_value(&Kv::Null), t => json(json!(true)), f => json(json!(false)), i => int(7), z => int(0),
            fl => float(1.0), f2 => float(0.1), big => float(1e20), small => float(1e-7),
            s => "a<b>&\"'", e => "",
            l => json(json!([1, "x", null, 2.0, {"a": 1}])), d => json(json!({"k": null, "z": [true]})),
            dt => to_value(&Kv::Date(date!(2026 - 02 - 03))),
            dtm => to_value(&Kv::Datetime(datetime!(2026-02-03 04:05:06))),
            dtu => to_value(&Kv::Datetime(datetime!(2026-02-03 04:05:06.000_120))),
            td => time(0, 7 * 3600 + 8 * 60 + 9, 0), tdu => time(1, 5, 3),
        }
    }

    /// The output equals that of the oracle's Jinja2, or is D-4; it never differs silently.
    #[test]
    fn jinja2_corpus() {
        let corpus: Json = serde_json::from_str(CORPUS).unwrap();
        let (mut wrong, mut outside) = (Vec::new(), Vec::new());
        for case in corpus["values"].as_array().unwrap() {
            let (expr, expected) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
            let source = format!("{{{{ {expr} }}}}");
            match empty().render_format(&source, values()) {
                Ok(got) if got == expected => {}
                Ok(got) => wrong.push(format!("{expr}: {got:?}, Jinja2 {expected:?}")),
                Err(_) => outside.push(expr),
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(outside, OUTSIDE);
    }

    /// `frappe._dict`: a missing attribute is `None`, but the key is still missing.
    #[test]
    fn missing_dict_attributes() {
        let dict = Map::from_iter([("a".to_owned(), json!(1))]);
        let doc = dict_value(&dict, &Document::new("ToDo"));
        let html = empty().render_user(
            "{{ doc.a }}|{{ doc.b }}|{{ 'b' in doc }}",
            minijinja::context! { doc },
        );
        assert_eq!(html.unwrap(), "1|None|False");
    }

    /// The same for whole templates; `null` = Jinja2 fails too.
    #[test]
    fn jinja2_template_corpus() {
        let corpus: Json = serde_json::from_str(CORPUS).unwrap();
        let root = std::env::temp_dir().join(format!("karat-m6s14-{}", std::process::id()));
        for (name, source) in corpus["files"].as_object().unwrap() {
            let path = AppFiles::new(&root).app_path("frappe", name).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, source.as_str().unwrap()).unwrap();
        }
        let (mut wrong, mut outside) = (Vec::new(), Vec::new());
        for case in corpus["templates"].as_array().unwrap() {
            let (source, expected) = (case[0].as_str().unwrap(), case[1].as_str());
            let p = print_in(&root, DocMeta::new("ToDo"));
            let context = minijinja::context! { doc => p.doc_value(), ..values() };
            match p.render_format(source, context) {
                Ok(got) if Some(got.as_str()) == expected => {}
                Ok(got) => wrong.push(format!("{source}: {got:?}, Jinja2 {expected:?}")),
                Err(e) => {
                    let error = p.frappe_error(&e);
                    assert_eq!(error.exc, ExcType::NotImplementedError, "{source}");
                    if expected.is_some() {
                        println!("D-4 {source}: {}", error.message);
                        outside.push(source);
                    }
                }
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(outside, OUTSIDE_TEMPLATES);
    }

    /// A `doc` without child rows, and `get` on a DocField.
    #[test]
    fn empty_table_and_get_field() {
        let mut meta = DocMeta::new("ToDo");
        let row = [
            ("fieldname", "items"),
            ("fieldtype", "Table"),
            ("options", "ToDo Item"),
        ];
        let row = row.map(|(k, v)| (k.to_owned(), Kv::Str(v.to_owned())));
        meta.fields.push(MetaRow::new("DocField", row.into()));
        let p = print_in("/tidak/ada", meta);
        let source = "{{ doc.items }}|{{ doc.get('items')[0:2]|list }}|{% for r in doc.items %}x{% endfor %}\
                      |{{ df.get('label', '') }}|{{ df.get('label', 'x') }}|{{ df.get('fieldname', 'x') }}";
        let context = minijinja::context! {
            doc => p.doc_value(), df => MetaObj(p.meta.clone()).field("items").unwrap(),
        };
        let html = p.render_format(source, context).unwrap();
        assert_eq!(html, "[]|[]||None|x|items");
    }

    /// Every global name of Frappe templates is ported or answered with D-4.
    #[test]
    fn frappe_global_names() {
        let corpus: Json = serde_json::from_str(CORPUS).unwrap();
        let frappe: Vec<&str> = corpus["globals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect();
        let syntax = ["caller", "kwargs", "self", "varargs"];
        let mut known: Vec<&str> = GLOBALS.into_iter().chain(UNPORTED).collect();
        known.retain(|n| !syntax.contains(n) && *n != "_");
        known.sort_unstable();
        assert_eq!(known, frappe);
    }

    /// Whatever asks for the kind of a special value without opening it first makes the print D-4.
    #[test]
    fn special_value_kind_is_recorded() {
        let p = empty();
        let markup = p.wrap(Kind::Markup("x".into()));
        assert!(lock(&p.failure).is_none());
        let _ = markup.kind();
        assert!(lock(&p.failure).is_some());
    }

    #[test]
    fn text_methods() {
        let source = "{{ '{:>30}|{a:.2f}'.format('x', a=1.5) }}{{ ','.join(['a', 'b']) }}{{ [1.5, 2]|join('-') }}";
        let html = empty().render_format(source, values()).unwrap();
        assert_eq!(html, format!("{}x|1.50a,b1.5-2", " ".repeat(29)));
        // `cint` and `flt` on a list do not walk through its items.
        let source = "{{ l|int }}{{ frappe.utils.flt(l) }}";
        let html = empty().render_format(source, values()).unwrap();
        assert_eq!(html, "00.0");
    }

    #[test]
    fn attributes_outside_subset() {
        for source in [
            "{{ doc._doc }}",
            "{{ doc.__class__ }}",
            "{{ doc['__class__'] }}",
            "{{ doc.save() }}",
            "{{ frappe.db.sql('x') }}",
            "{{ frappe.get_doc('User', 'x') }}",
            "{{ frappe.conf }}",
            "{{ get_toc() }}",
            "{{ args }}",
            "{% if args %}{% endif %}",
            "{{ tidak_ada[:10] }}",
            "{% for r in tidak_ada[:5] %}{% endfor %}",
            "{{ tidak_ada.x }}",
            "{{ tidak_ada() }}",
            "{{ tidak_ada + 'x' }}",
            "{{ doc.tidak_ada }}",
        ] {
            let p = empty();
            let context = minijinja::context! { doc => p.doc_value() };
            let error = p.render_format(source, context).unwrap_err();
            let named = unsupported_feature(&error).is_some() || lock(&p.failure).is_some();
            assert!(named, "{source}: {error:#}");
        }
    }
}
