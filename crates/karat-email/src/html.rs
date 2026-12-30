//! Email HTML: the templates `templates/emails/`, `email_body.py:get_formatted_html`, and the CSS inliner.

use crate::builder::{Account, Site};
use crate::inline_css;
use karat_core::email::SendMail;
use karat_core::markdown::{MarkdownError, markdown};
use karat_core::pyrepr::{PyArg, py_repr, py_repr_str};
use karat_core::pystr::{cint, is_py_space};
use karat_core::{AppFiles, FrappeError, FrappeResult};
use karat_http::ServerPaths;
use minijinja::value::{Enumerator, Kwargs, Object, ObjectRepr, Rest, Serde, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Template, UndefinedBehavior};
use minijinja_contrib::pycompat::unknown_method_callback;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// The names this environment provides.
const GLOBALS: [&str; 4] = ["_", "range", "dict", "namespace"];
/// Names that `get_safe_globals`, `jinja_globals`, and Jinja2 provide, but that are not ported yet.
const UNSUPPORTED: [&str; 45] = [
    "FrappeClient",
    "_dict",
    "abs",
    "all",
    "any",
    "args",
    "as_json",
    "bool",
    "bundled_asset",
    "cycler",
    "dev_server",
    "enumerate",
    "frappe",
    "get_dom_id",
    "get_next_link",
    "get_toc",
    "get_visible_columns",
    "guess_mimetype",
    "html2text",
    "include_icons",
    "include_script",
    "include_style",
    "inspect",
    "is_job_queued",
    "is_rtl",
    "isinstance",
    "issubclass",
    "joiner",
    "json",
    "lipsum",
    "list",
    "log",
    "max",
    "min",
    "orjson",
    "resolve_class",
    "run_script",
    "scrub",
    "set",
    "sorted",
    "style",
    "sum",
    "tuple",
    "web_block",
    "web_blocks",
];

/// Template loader (`utils/jinja.py:get_jloader`): installed apps from the last one, `frappe` at the end.
#[derive(Debug, Clone, Copy)]
pub struct Templates<'a> {
    /// The app sources and assets of the process; `apps` holds the templates, `assets` and `sites` give the inline
    /// images of emails.
    pub paths: &'a ServerPaths,
    /// `frappe.get_installed_apps()`.
    pub installed: &'a [String],
    /// `frappe.local.lang`: decides between the LTR and RTL CSS bundle. Filled in by the caller.
    pub lang: &'a str,
}

/// The email content before it goes into its frame ([`Templates::message`]). With `raw_html` the content is still a
/// template (`get_formatted_html`).
#[derive(Debug, Clone)]
pub struct Message<'a> {
    pub(crate) templates: Templates<'a>,
    pub(crate) html: String,
    /// The plain text of `mail.template`, if there is one.
    pub(crate) text: Option<String>,
}

impl<'a> Templates<'a> {
    /// `get_email_from_template(name, args)`: HTML and text (`.txt` if it exists).
    pub fn email(
        &self,
        name: &str,
        args: &Map<String, Json>,
    ) -> FrappeResult<(String, Option<String>)> {
        let html = self.file(&format!("templates/emails/{name}.html"), args)?;
        let text = self.load(&format!("templates/emails/{name}.txt"), args)?;
        Ok((html, text))
    }

    /// `frappe.get_template(path).render(args)`.
    fn file(&self, path: &str, args: &Map<String, Json>) -> FrappeResult<String> {
        self.load(path, args)?
            .ok_or_else(|| FrappeError::internal(format!("email template does not exist: {path}")))
    }

    fn load(&self, path: &str, args: &Map<String, Json>) -> FrappeResult<Option<String>> {
        let env = environment(self.paths.apps.clone(), self.installed);
        let rendered = match env.get_template(path) {
            Err(e) if e.kind() == ErrorKind::TemplateNotFound => return Ok(None),
            template => template.and_then(|template| render(&template, args)),
        };
        rendered.map(Some).map_err(|e| {
            unsupported(&e)
                .unwrap_or_else(|| FrappeError::internal(format!("template {path}: {e:#}")))
        })
    }

    /// The content of `mail.template`, or `mail.message`.
    pub(crate) fn message(self, mail: &SendMail) -> FrappeResult<Message<'a>> {
        let (html, text) = match &mail.template {
            Some(name) => self.email(name, &mail.args)?,
            None => {
                let message = mail.message.clone();
                (message.unwrap_or_else(|| "No Message".to_owned()), None)
            }
        };
        Ok(Message {
            templates: self,
            html,
            text,
        })
    }

    /// `get_formatted_html` for the `message` from [`Self::message`]. `unsubscribe`: HTML of the unsubscribe link.
    pub(crate) fn formatted(
        &self,
        mail: &SendMail,
        message: &str,
        account: &Account,
        site: &Site,
        unsubscribe: Option<&str>,
    ) -> FrappeResult<String> {
        let rendered = if mail.raw_html {
            message.to_owned()
        } else {
            let mut params = page(mail, site);
            let header = self.header(mail.header.as_ref())?;
            let is_branded = mail.with_container || header.is_some();
            let logo = account.brand_logo.as_ref().filter(|logo| !logo.is_empty());
            let logo = logo.or(site.app_logo.as_ref()).filter(|_| is_branded);
            let name = site.app_name.as_ref().filter(|_| is_branded);
            params.insert("brand_logo".to_owned(), json!(logo));
            params.insert("brand_name".to_owned(), json!(name));
            params.insert("with_container".to_owned(), json!(mail.with_container));
            params.insert("header".to_owned(), json!(header));
            params.insert("content".to_owned(), json!(message));
            params.insert("footer".to_owned(), json!(self.footer(account, site)?));
            let wrapper = mail.wrapper.as_deref();
            self.file(wrapper.unwrap_or("templates/emails/standard.html"), &params)?
        };
        let mut html = expand_relative_urls(&rendered, &site.url);
        if let Some(link) = unsubscribe {
            html = html.replace("<!--unsubscribe link here-->", link);
        }
        Ok(inline_css::inline(&html, mail.add_css, self.lang)?)
    }

    /// `get_header(header)`.
    fn header(&self, header: Option<&Json>) -> FrappeResult<Option<String>> {
        let (title, indicator) = match header {
            Some(Json::String(title)) if !title.is_empty() => (json!(title), Json::Null),
            Some(Json::Array(parts)) => match parts.as_slice() {
                [] => return Ok(None),
                [title] => (title.clone(), Json::Null),
                [title, indicator] => (title.clone(), indicator.clone()),
                _ => return Err(FrappeError::internal("email header: more than two values")),
            },
            _ => return Ok(None),
        };
        // The upstream default `get_hooks("app_title")[-1]`.
        let title = match title {
            Json::Null => json!("Frappe Framework"),
            Json::String(title) if title.is_empty() => json!("Frappe Framework"),
            title => title,
        };
        let mut args = Map::new();
        args.insert("header_title".to_owned(), title);
        args.insert("indicator".to_owned(), indicator);
        self.file("templates/emails/email_header.html", &args)
            .map(Some)
    }

    /// `get_footer(email_account)`.
    pub(crate) fn footer(&self, account: &Account, site: &Site) -> FrappeResult<String> {
        let mut args = Map::new();
        let address = ("sender_address", &site.footer_address);
        for (key, value) in [("email_account_footer", &account.footer), address] {
            if let Some(value) = value.as_ref().filter(|v| !v.is_empty()) {
                args.insert(key.to_owned(), json!(value));
            }
        }
        args.insert(
            "default_mail_footer".to_owned(),
            json!(site.default_mail_footer),
        );
        self.file("templates/emails/email_footer.html", &args)
    }
}

/// Values that all email frames read (`get_formatted_html`).
pub(crate) fn page(mail: &SendMail, site: &Site) -> Map<String, Json> {
    Map::from_iter([
        ("site_url".to_owned(), json!(site.url)),
        ("title".to_owned(), json!(mail.subject)),
        ("print_html".to_owned(), Json::Null),
        ("subject".to_owned(), json!(mail.subject)),
    ])
}

// --- Jinja environment ---

/// The Jinja2 lexer normalises line endings to `\n`.
pub(crate) fn newlines(source: &str) -> String {
    source.replace("\r\n", "\n").replace('\r', "\n")
}

/// `utils/jinja.py:_get_jenv` with its loader, for templates from app files; text written by users is rendered by
/// [`karat_desk::print::render_texts`]. No autoescape, `DebugUndefined`, Python `str()`. `_` returns its
/// text: there is no email translation yet.
pub(crate) fn environment(files: AppFiles, installed: &[String]) -> Environment<'static> {
    let mut env = Environment::new();
    let mut apps: Vec<String> = installed.iter().rev().cloned().collect();
    if !apps.iter().any(|app| app == "frappe") {
        apps.push("frappe".to_owned());
    }
    env.set_loader(move |name| {
        // `PrefixLoader`: `<app>/<path>`. A path that `AppFiles` rejects is treated as missing.
        let read = |app: &str, path: &str| files.read_to_string(app, path).ok().flatten();
        let prefixed = name
            .split_once('/')
            .filter(|(app, _)| apps.iter().any(|a| a == app));
        let source = prefixed
            .and_then(|(app, path)| read(app, path))
            .or_else(|| apps.iter().find_map(|app| read(app, name)));
        Ok(source.map(|source| newlines(&source)))
    });
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.set_undefined_behavior(UndefinedBehavior::Lenient);
    env.set_unknown_method_callback(unknown_method_callback);
    env.remove_global("debug");
    // A debug mode error prints all variables its template refers to, without a limit.
    env.set_debug(false);
    env.set_formatter(|out, _state, value| print(out, value));
    env.add_filter("e", escape);
    env.add_filter("escape", escape);
    env.add_filter("default", default);
    env.add_filter("d", default);
    env.add_filter("int", int);
    env.add_filter("markdown", |v: Value| {
        let text = match v.is_none() {
            true => None,
            false => Some(py_str(&v)?),
        };
        markdown(text.as_deref())
            .map_err(|e| Error::new(ErrorKind::InvalidOperation, "markdown").with_source(e))
    });
    env.add_test("defined", |v: &Value| !is_undefined(v));
    env.add_test("undefined", is_undefined);
    env.add_function("_", |args: Rest<Value>, kwargs: Kwargs| {
        let message = match args.first() {
            Some(message) => message.clone(),
            None => kwargs.get("msg")?,
        };
        Ok::<_, Error>(message)
    });
    env
}

pub(crate) fn render(
    template: &Template<'_, '_>,
    args: &Map<String, Json>,
) -> Result<String, Error> {
    let value = |(name, value): (&String, &Json)| (name.clone(), Value::from(Serde(value)));
    let mut vars: BTreeMap<String, Value> = args.iter().map(value).collect();
    for name in template.undeclared_variables(false) {
        if vars.contains_key(&name) || GLOBALS.contains(&name.as_str()) {
            continue;
        }
        if UNSUPPORTED.contains(&name.as_str()) {
            return Err(Error::new(ErrorKind::UnknownFunction, name));
        }
        let undefined = Value::from_object(DebugUndefined(name.clone()));
        vars.insert(name, undefined);
    }
    template.render(Value::from_pairs(vars))
}

/// Render errors that are not template mistakes: a filter or global that is not ported yet (D-4), and `markdown`
/// errors.
pub(crate) fn unsupported(e: &Error) -> Option<FrappeError> {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(e) = cause {
        match e.downcast_ref::<MarkdownError>() {
            Some(MarkdownError::Unsupported(what)) => {
                return Some(MarkdownError::Unsupported(what).into());
            }
            Some(MarkdownError::Sanitize(e)) => return Some((*e).into()),
            None => {}
        }
        let kind = e.downcast_ref::<Error>().map(Error::kind);
        if let Some(
            ErrorKind::UnknownFilter | ErrorKind::UnknownFunction | ErrorKind::UnknownTest,
        ) = kind
        {
            // STUB S-DOC-28
            return Some(FrappeError::not_implemented(format!("Jinja template: {e}")));
        }
        cause = e.source();
    }
    None
}

/// A variable that is not in the context (`jinja2.DebugUndefined`): printed as `{{ name }}`, falsy, empty when
/// iterated, and an error when its attribute is read.
#[derive(Debug)]
struct DebugUndefined(String);

impl Object for DebugUndefined {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Seq
    }

    fn get_value(self: &Arc<Self>, _key: &Value) -> Option<Value> {
        let message = format!("'{}' is undefined", self.0);
        Some(Error::new(ErrorKind::UndefinedError, message).into())
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Empty
    }

    fn is_true(self: &Arc<Self>) -> bool {
        false
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{{ {} }}}}", self.0)
    }
}

fn is_undefined(v: &Value) -> bool {
    v.is_undefined() || v.downcast_object_ref::<DebugUndefined>().is_some()
}

/// `jinja2.filters.do_default`, which also recognises [`DebugUndefined`].
fn default(v: Value, args: Rest<Value>, kwargs: Kwargs) -> Result<Value, Error> {
    let argument = |at: usize, name: &str| match args.get(at) {
        Some(v) => Ok(Some(v.clone())),
        None if kwargs.has(name) => kwargs.get(name).map(Some),
        None => Ok(None),
    };
    let other = argument(0, "default_value")?;
    let boolean = argument(1, "boolean")?;
    kwargs.assert_all_used()?;
    let is_missing = is_undefined(&v) || (boolean.is_some_and(|b| b.is_true()) && !v.is_true());
    Ok(match is_missing {
        true => other.unwrap_or_else(|| Value::from("")),
        false => v,
    })
}

/// `cint(v)` (`utils/jinja.py:set_filters`).
fn int(v: Value, args: Rest<Value>) -> Result<i64, Error> {
    if !args.is_empty() {
        // STUB S-DOC-28
        return Err(Error::new(ErrorKind::UnknownFilter, "int with arguments"));
    }
    Ok(match v.kind() {
        ValueKind::Bool | ValueKind::Number | ValueKind::String => {
            serde_json::to_value(&v).map_or(0, |v| cint(&v))
        }
        _ => 0,
    })
}

/// `str(v)` Python.
fn print(out: &mut dyn fmt::Write, v: &Value) -> Result<(), Error> {
    match v.as_str() {
        Some(text) => out.write_str(text)?,
        None if is_undefined(v) => write!(out, "{v}")?,
        None => print_repr(out, v)?,
    }
    Ok(())
}

/// `repr(v)` Python.
fn print_repr(out: &mut dyn fmt::Write, v: &Value) -> Result<(), Error> {
    let [open, close] = match v.kind() {
        _ if is_undefined(v) => return Ok(out.write_str("Undefined")?),
        ValueKind::Seq if v.is_tuple() && v.len() == Some(1) => ["(", ",)"],
        ValueKind::Seq if v.is_tuple() => ["(", ")"],
        ValueKind::Seq | ValueKind::Iterable => ["[", "]"],
        ValueKind::Map => ["{", "}"],
        ValueKind::String => {
            let text = py_repr_str(v.as_str().unwrap_or_default());
            return Ok(out.write_str(&text)?);
        }
        ValueKind::None | ValueKind::Bool | ValueKind::Number => {
            let json = serde_json::to_value(v).unwrap_or_default();
            let text = py_repr(&PyArg::from_json(&json));
            return Ok(out.write_str(&text)?);
        }
        _ => return Ok(write!(out, "{v}")?),
    };
    out.write_str(open)?;
    for (i, item) in v.try_iter()?.enumerate() {
        if i > 0 {
            out.write_str(", ")?;
        }
        print_repr(out, &item)?;
        if v.kind() == ValueKind::Map {
            out.write_str(": ")?;
            print_repr(out, &v.get_item(&item)?)?;
        }
    }
    Ok(out.write_str(close)?)
}

fn py_str(v: &Value) -> Result<String, Error> {
    let mut out = String::new();
    print(&mut out, v)?;
    Ok(out)
}

/// `markupsafe.escape(v)`.
fn escape(v: Value) -> Result<Value, Error> {
    match v.is_safe() {
        true => Ok(v),
        false => Ok(Value::from_safe_string(karat_http::werkzeug::escape(
            &py_str(&v)?,
        ))),
    }
}

// --- URL ---

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'')
}

fn ends_url(c: char) -> bool {
    matches!(c, '\'' | '"' | ' ' | '>')
}

/// `utils/data.py:expand_relative_urls` (`scrub_urls`).
pub(crate) fn expand_relative_urls(html: &str, site_url: &str) -> String {
    let site_url = site_url.strip_suffix('/').unwrap_or(site_url);
    let html = expand_attributes(html, site_url);
    expand_notations(&html, site_url)
}

fn push_url(out: &mut String, url: &str, site_url: &str) {
    if !["mailto", "data:", "tel:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
    {
        out.push_str(site_url);
        if !url.starts_with('/') {
            out.push('/');
        }
    }
    out.push_str(url);
}

/// `URLS_NOT_HTTP_TAG_PATTERN`: `(href|src)\s*=\s*['"]?` and a URL that does not start with `http`.
fn expand_attributes(html: &str, site_url: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut done = 0;
    for (at, name) in html
        .match_indices("href")
        .chain(html.match_indices("src"))
        .collect::<BTreeMap<_, _>>()
    {
        if at < done {
            continue;
        }
        let after = html[at + name.len()..].trim_start_matches(is_py_space);
        let Some(after) = after.strip_prefix('=') else {
            continue;
        };
        let value = after.trim_start_matches(is_py_space);
        let is_url =
            |url: &str| !url.starts_with("http") && !url.is_empty() && !url.starts_with(ends_url);
        let unquoted = value.strip_prefix(is_quote).unwrap_or(value);
        let url = if is_url(unquoted) {
            unquoted
        } else {
            // The regex backtracks to the previous space: other than a plain space, it is taken as the start of the
            // URL.
            let blank = &after[..after.len() - value.len()];
            match blank.char_indices().rfind(|(_, c)| *c != ' ') {
                Some((i, _)) => &after[i..],
                None => continue,
            }
        };
        let start = html.len() - url.len();
        let len = url.find(ends_url).unwrap_or(url.len());
        out.push_str(&html[done..start]);
        push_url(&mut out, &url[..len], site_url);
        done = start + len;
    }
    out.push_str(&html[done..]);
    out
}

/// `URL_NOTATION_PATTERN`: `:\s?url(['"]?...['"]?)`, plus ` !important` (an upstream workaround for wkhtmltopdf).
fn expand_notations(html: &str, site_url: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut done = 0;
    // The end of the last run of URL characters and the last `)` in it, so that they are not scanned again.
    let (mut end, mut close) = (0, None);
    for (at, open) in html.match_indices("url(") {
        let before = html.get(done..at).unwrap_or_default();
        let before = before.strip_suffix(is_py_space).unwrap_or(before);
        if !before.ends_with(':') {
            continue;
        }
        let url = &html[at + open.len()..];
        let url = url.strip_prefix(is_quote).unwrap_or(url);
        let start = html.len() - url.len();
        if start >= end {
            end = start + url.find(ends_url).unwrap_or(url.len());
            close = html[start..end].rfind(')').map(|n| start + n);
        }
        if url.starts_with("http") || start == end {
            continue;
        }
        let after = &html[end..];
        let (url_end, tail) = match after.strip_prefix(is_quote).filter(|t| t.starts_with(')')) {
            Some(_) => (end, end + 2),
            None => match close.filter(|close| *close > start) {
                Some(close) => (close, close + 1),
                None => continue,
            },
        };
        out.push_str(&html[done..start]);
        push_url(&mut out, &html[start..url_end], site_url);
        out.push_str(&html[url_end..tail]);
        out.push_str(" !important");
        done = tail;
    }
    out.push_str(&html[done..]);
    out
}
