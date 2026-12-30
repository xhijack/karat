//! `frappe/desk/desk_page.py:getpage` (`get`) and `core/doctype/page/page.py` (`is_permitted`, `load_assets`,
//! `as_dict`, `get_island_name`), docs/m1/misc-realtime.md §2.2, §4.2. Called by `views/pageview.js:with_page`
//! once per browser profile (the result is cached in `localStorage["_page:<name>"]`).
//!
//! The Page document, `roles`, role check, script/style from the page files, HTML template, `Frappe UI` page
//! islands, and the `page_js` hook are real. The template of frappe's `desktop` page, marked `<!-- jinja -->`, is
//! rendered with Jinja (FR-DESK-6, S5a N6, boot.md 2.10/W10): `desk/page/desktop/desktop.py:get_context` is ported,
//! then `utils/jinja.py:render_template` runs through minijinja with the semantics of the Frappe environment
//! (`_get_jenv`: no autoescape, `DebugUndefined`, the MarkupSafe `e` filter, Python `str()` for output, `_` =
//! `utils/translations.py:_`). Jinja page templates of other apps (the Python `get_context` of that app) are
//! answered with D-4 (STUB S-MISC-03, "With the app").

use crate::boot::doc::cast_valid;
use crate::boot::query;
use crate::nav::workspaces::{CustomRoleField, custom_allowed_roles};
use crate::search::translate::Translator;
use karat_core::meta::value_truthy;
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry, ServerPaths};
use karat_meta::include::{html_to_js_template, render_include};
use karat_meta::modules::{module_app, scrub};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// Path method.
pub const METHOD: &str = "frappe.desk.desk_page.getpage";

/// Marker of templates that `Page.load_assets` renders with Jinja.
const JINJA_MARKER: &str = "<!-- jinja -->";

/// `getpage(name: str)`: `frappe.response.docs.append(get(name))`, without `message`.
fn getpage<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default().to_owned();
        let doc = get(ctx, &name).await?;
        ctx.set_response("docs", Json::Array(vec![Json::Object(doc)]));
        Ok(None)
    })
}

/// `desk_page.py:get(name)` (also used by `boot.py:add_home_page`).
pub async fn get(ctx: &mut Ctx, name: &str) -> FrappeResult<Map<String, Json>> {
    // `frappe.get_doc("Page", name)` -> `load_from_db`: `get_value("Page", name, "*")` (DB collation: not case
    // sensitive; `self.name` becomes the DB value).
    let Some(row) = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabPage` WHERE `name` = ?",
        &[Value::from(name)],
    )
    .await?
    .into_iter()
    .next() else {
        // `DoesNotExistError(doctype="Page")`: `app.py:handle_exception` is wrapped in
        // `permissions.py:handle_does_not_exist_error`, so a user without read on DocType Page gets 403
        // (`karat_http::bridge::handle_does_not_exist_error` in the pipeline).
        return Err(karat_doc::load::not_found(ctx, "Page", name));
    };
    let page = Page::from_row(row);
    if !is_permitted(ctx, &page.name).await? {
        ctx.set_response("403", json!(1));
        let title = page.str("title").filter(|t| !t.is_empty()).unwrap_or(name);
        return Err(FrappeError::new(
            ExcType::PermissionError,
            format!("No read permission for Page {title}"),
        ));
    }
    let assets = load_assets(ctx, &page).await?;
    let mut docs = as_dict(ctx, &page, &assets).await?;
    if assets.dynamic_page {
        docs.insert("_dynamic_page".into(), json!(1));
    }
    Ok(docs)
}

/// A loaded `tabPage` row.
struct Page {
    name: String,
    row: karat_db::Row,
}

impl Page {
    fn from_row(row: karat_db::Row) -> Self {
        let name = match row.get("name") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        Self { name, row }
    }

    fn str(&self, field: &str) -> Option<&str> {
        match self.row.get(field) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// The result of `Page.load_assets`: the attributes added to the document.
#[derive(Debug, Default)]
struct Assets {
    script: String,
    style: Option<String>,
    island: Option<String>,
    dynamic_page: bool,
}

/// `Page.is_permitted`: roles from `Has Role` with `parent = name` (without `parenttype`, as upstream) plus the
/// page's `Custom Role`; empty = allowed, otherwise the intersection with `frappe.get_roles()`.
async fn is_permitted(ctx: &mut Ctx, page_name: &str) -> FrappeResult<bool> {
    let mut allowed = query::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ?",
        &[Value::from(page_name)],
    )
    .await?;
    allowed.extend(custom_allowed_roles(ctx, CustomRoleField::Page, page_name).await?);
    if allowed.is_empty() {
        return Ok(true);
    }
    let user = ctx.user.clone();
    let roles = karat_perm::get_roles(ctx, &user).await?;
    Ok(roles.iter().any(|r| allowed.contains(r)))
}

/// `Page.load_assets`.
async fn load_assets(ctx: &mut Ctx, page: &Page) -> FrappeResult<Assets> {
    let mut assets = Assets::default();
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let Some(paths) = ServerPaths::of(ctx) else {
        return Err(FrappeError::internal("ServerPaths is missing from ctx"));
    };
    let apps = &paths.apps;
    let module = page.str("module").unwrap_or_default().to_owned();

    if page.str("type") == Some("Frappe UI") {
        // `get_island_name`: `island` or `<app>.page.<name>` (`utils/island.py:page_island_name`); app not installed ->
        // None.
        assets.island = match page.str("island").filter(|s| !s.is_empty()) {
            Some(island) => Some(island.to_owned()),
            None => module_app(apps, &installed, &module)
                .ok()
                .filter(|app| installed.contains(app))
                .map(|app| format!("{app}.page.{}", page.name)),
        };
        return Ok(assets);
    }

    let page_name = scrub(&page.name);
    // `get_module_path(module)` -> `modules/utils.py:get_module_app`: a module without an app (e.g. a custom Module
    // Def without a folder) -> `frappe.throw(_("Module {} not found"), DoesNotExistError)`
    // (`MetaError::ModuleNotFound`), without `doctype`, so `handle_does_not_exist_error` does not replace it: 404.
    let app = module_app(apps, &installed, &module)?;
    let dir = format!("{}/page/{page_name}", scrub(&module));

    if let Some(js) = apps
        .read_to_string(&app, &format!("{dir}/{page_name}.js"))
        .map_err(FrappeError::internal)?
    {
        assets.script = render_include(apps, &js)?;
        assets
            .script
            .push_str(&format!("\n\n//# sourceURL={page_name}.js"));
    }
    if let Some(css) = apps
        .read_to_string(&app, &format!("{dir}/{page_name}.css"))
        .map_err(FrappeError::internal)?
    {
        assets.style = Some(css);
    }

    // `get_context` of a Jinja page is computed once per request (upstream calls it for each marked `.html` file; it
    // only reads the DB, the result is the same).
    let mut jinja: Option<JinjaInput> = None;
    // `for fname in os.listdir(path)`: the directory order as it is (`AppFiles::list_dir`).
    let files = apps
        .list_dir(&app, &dir)
        .map_err(FrappeError::internal)?
        .unwrap_or_default();
    for fname in files.iter().filter(|f| f.ends_with(".html")) {
        let Some(bytes) = apps
            .read(&app, &format!("{dir}/{fname}"))
            .map_err(FrappeError::internal)?
        else {
            continue;
        };
        let template = String::from_utf8_lossy(&bytes).into_owned();
        let template = if template.contains(JINJA_MARKER) {
            let input = match jinja.take() {
                Some(i) => i,
                None => jinja_input(ctx, &app, &module, &page_name).await?,
            };
            let out = render_template(ctx, &template, &input)?;
            jinja = Some(input);
            out
        } else {
            template
        };
        let js = html_to_js_template(fname, &template)?;
        assets.script = js + &assets.script;
        assets.dynamic_page = true;
    }

    // `get_code_files_via_hooks("page_js", self.name)` for each installed app, then `get_js(path)`.
    for app_name in installed.iter() {
        let hooks = karat_sdk::hooks::app_hooks(app_name).map_err(FrappeError::internal)?;
        let Some(map) = hooks.dict("page_js") else {
            continue;
        };
        let files: Vec<&Json> = match map.get(&page.name) {
            Some(Json::Array(items)) => items.iter().collect(),
            Some(other) => vec![other],
            None => Vec::new(),
        };
        for f in files.into_iter().filter_map(Json::as_str) {
            // `frappe.read_file(path)`: missing file -> None, skipped.
            if let Some(js) = apps
                .read_to_string(app_name, f.trim_matches('/'))
                .map_err(FrappeError::internal)?
                && !js.is_empty()
            {
                assets.script.push_str("\n\n");
                assets.script.push_str(&render_include(apps, &js)?);
            }
        }
    }
    Ok(assets)
}

/// Input for rendering the Jinja template of one page: the `get_context` context and the `_()` dictionary of the
/// render language.
struct JinjaInput {
    context: Map<String, Json>,
    translations: HashMap<String, String>,
}

/// `Page.load_assets` for a template marked `<!-- jinja -->`: `context = frappe._dict({})`, then
/// `frappe.get_attr("{app}.{module}.page.{page}.{page}.get_context")(context)`. Only frappe's `desktop` page has a
/// ported `get_context` (the only marked frappe page, boot.md 2.10).
async fn jinja_input(
    ctx: &mut Ctx,
    app: &str,
    module: &str,
    page_name: &str,
) -> FrappeResult<JinjaInput> {
    if !(app == "frappe" && scrub(module) == "desk" && page_name == "desktop") {
        // STUB S-MISC-03: `get_context` of Jinja pages of other apps (Python code of that app; D-12 "With the app").
        return Err(ctx.not_implemented(format!(
            "getpage {page_name}: Jinja page template of app {app} (get_context is not ported yet)"
        )));
    }
    let context = desktop_get_context(ctx).await?;
    // `_()` in the template uses `translate.py:get_all_translations(frappe.local.lang)`.
    let translations = Translator::load(ctx, "getpage desktop").await?.into_map();
    Ok(JinjaInput {
        context,
        translations,
    })
}

/// `desk/page/desktop/desktop.py:get_context(context)`.
async fn desktop_get_context(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    if ctx.user == "Guest" {
        // `frappe.local.flags.redirect_location = "/app"; raise frappe.Redirect` (no message, 301). Not reachable with
        // the standard Has Role of the desktop page (`All`): `Page.is_permitted` rejects Guest first.
        return Err(FrappeError::new(ExcType::Redirect, ""));
    }
    let mut c = Map::new();
    // `frappe.get_single_value("Navbar Settings", "app_logo")`, empty -> `frappe.get_hooks("app_logo_url",
    // app_name="frappe")[0]`.
    let logo = query::single_value(ctx, "Navbar Settings", "app_logo").await?;
    let brand_logo = if karat_core::pystr::truthy(&logo) {
        logo
    } else {
        let hooks = karat_sdk::hooks::app_hooks("frappe").map_err(FrappeError::internal)?;
        match hooks.list("app_logo_url").first() {
            Some(v) => v.clone(),
            None => {
                return Err(FrappeError::new(
                    ExcType::IndexError,
                    "list index out of range",
                ));
            }
        }
    };
    c.insert("brand_logo".into(), brand_logo);
    // `frappe.get_cached_value("User", frappe.session.user, "search_bar")`.
    let user = ctx.user.clone();
    let search_bar = karat_db::sql(
        &mut ctx.db,
        "SELECT `search_bar` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user.as_str())],
    )
    .await?
    .into_iter()
    .next()
    .and_then(|r| r.get("search_bar").map(Value::to_json))
    .unwrap_or(Json::Null);
    c.insert("show_search_bar".into(), search_bar);
    if crate::nav::desktop_icons::is_desktop_icons_page(ctx).await? {
        // `frappe.get_doc("Desktop Layout", frappe.session.user).layout or {}`; missing document ->
        // `DoesNotExistError` -> `frappe.clear_last_message()` and `{}`.
        let layout = karat_db::sql(
            &mut ctx.db,
            "SELECT `layout` FROM `tabDesktop Layout` WHERE `name` = ?",
            &[Value::from(user.as_str())],
        )
        .await?
        .into_iter()
        .next()
        .and_then(|r| r.get("layout").map(Value::to_json));
        let layout = match layout {
            Some(v) if karat_core::pystr::truthy(&v) => v,
            _ => json!({}),
        };
        c.insert("desktop_layout".into(), layout);
    }
    Ok(c)
}

/// `utils/jinja.py:render_template(template, context)` for template content (not a path): `safe_render` rejects
/// `.__`, then it renders in the Frappe environment ([`jinja::render`]).
fn render_template(ctx: &mut Ctx, template: &str, input: &JinjaInput) -> FrappeResult<String> {
    if template.contains(".__") {
        return Err(ctx.throw(ExcType::ValidationError, "Illegal template"));
    }
    jinja::render(template, &input.context, &input.translations).map_err(|e| match e {
        jinja::RenderError::Unsupported(feature) => {
            // STUB S-DESK-05: `_(msg, lang)` with a language other than en (M7 translations).
            ctx.not_implemented(format!("getpage desktop: {feature}"))
        }
        jinja::RenderError::Jinja(e) => {
            // A frappe template that Jinja2 accepts but minijinja rejects is a Karat bug (test
            // `render_matches_jinja2`); upstream's `_throw_render_error` is not reachable with the pinned source.
            tracing::error!(error = %format!("{e:#}"), "Jinja page render failed");
            FrappeError::internal(format!("render Jinja page: {e:#}"))
        }
    })
}

/// Frappe's Jinja environment (`utils/jinja.py:_get_jenv`/`get_jenv`) for page templates:
/// `FrappeSandboxedEnvironment` without autoescape, `undefined=DebugUndefined`, `keep_trailing_newline=False`,
/// output `{{ x }}` = Python `str(x)`, filter `e`/`escape` = `markupsafe.escape`, and the global `_`
/// (`get_safe_globals`). The other globals (`frappe`, the `set_filters` filter, the `jinja` hook) are not used by
/// the desktop page template and are not provided.
mod jinja {
    use minijinja::value::{Kwargs, Object, Rest, Serde, Value, ValueKind};
    use minijinja::{AutoEscape, Environment, Error, ErrorKind, UndefinedBehavior};
    use serde_json::{Map, Value as Json};
    use std::collections::{BTreeMap, HashMap};
    use std::fmt;
    use std::sync::Arc;

    /// Prefix of the minijinja error detail for the D-4 branch.
    const UNSUPPORTED: &str = "karat-unsupported:";

    /// Globals that are not context variables: `_` and minijinja's built-in globals.
    const GLOBALS: [&str; 5] = ["_", "range", "dict", "namespace", "debug"];

    #[derive(Debug)]
    pub(super) enum RenderError {
        /// A branch that is not ported yet (D-4).
        Unsupported(String),
        /// A minijinja compile/render error.
        Jinja(Error),
    }

    impl From<Error> for RenderError {
        fn from(e: Error) -> Self {
            let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(&e);
            while let Some(err) = cur {
                if let Some(mj) = err.downcast_ref::<Error>()
                    && let Some(feature) = mj.detail().and_then(|d| d.strip_prefix(UNSUPPORTED))
                {
                    return RenderError::Unsupported(feature.to_owned());
                }
                cur = err.source();
            }
            RenderError::Jinja(e)
        }
    }

    /// A variable that is not in the context (`jinja2.DebugUndefined`): printed as `{{ name }}`, falsy, and
    /// `is defined` is false.
    #[derive(Debug)]
    struct DebugUndefined(String);

    impl Object for DebugUndefined {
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

    /// `compiled_template.render(context)`.
    pub(super) fn render(
        source: &str,
        context: &Map<String, Json>,
        translations: &HashMap<String, String>,
    ) -> Result<String, RenderError> {
        // The Jinja2 lexer normalizes newlines in template data to `newline_sequence` ("\n").
        let source = source.replace("\r\n", "\n").replace('\r', "\n");
        let mut env = Environment::new();
        env.set_auto_escape_callback(|_| AutoEscape::None);
        env.set_undefined_behavior(UndefinedBehavior::Lenient);
        env.set_formatter(|out, _state, value| {
            out.write_str(&py_str(value))?;
            Ok(())
        });
        env.add_filter("e", escape);
        env.add_filter("escape", escape);
        env.add_test("defined", |v: &Value| !is_undefined(v));
        env.add_test("undefined", |v: &Value| is_undefined(v));
        let tr = translations.clone();
        env.add_function("_", move |args: Rest<Value>, kwargs: Kwargs| {
            translate(&tr, &args, &kwargs)
        });
        let tmpl = env.template_from_str(&source)?;
        let mut vars: BTreeMap<String, Value> = context
            .iter()
            .map(|(k, v)| (k.clone(), Value::from(Serde(v))))
            .collect();
        for name in tmpl.undeclared_variables(false) {
            if !vars.contains_key(&name) && !GLOBALS.contains(&name.as_str()) {
                let undefined = Value::from_object(DebugUndefined(name.clone()));
                vars.insert(name, undefined);
            }
        }
        Ok(tmpl.render(Value::from_pairs(vars))?)
    }

    /// `utils/translations.py:_(msg, lang=None, context=None)` with the dictionary of the render language (`en`): key
    /// `msg.strip()` (with `:context` first if there is one); missing or falsy -> the original `msg`.
    fn translate(
        tr: &HashMap<String, String>,
        args: &[Value],
        kwargs: &Kwargs,
    ) -> Result<Value, Error> {
        let pick = |i: usize, key: &str| -> Result<Option<Value>, Error> {
            match args.get(i) {
                Some(v) => Ok(Some(v.clone())),
                None => kwargs.get::<Option<Value>>(key),
            }
        };
        let Some(msg) = pick(0, "msg")? else {
            return Err(Error::new(
                ErrorKind::MissingArgument,
                "_() missing 1 required positional argument: 'msg'",
            ));
        };
        let lang = pick(1, "lang")?;
        let context = pick(2, "context")?;
        kwargs.assert_all_used()?;
        if let Some(lang) = lang.filter(Value::is_true)
            && py_str(&lang) != "en"
        {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("{UNSUPPORTED}_() with lang {}", py_str(&lang)),
            ));
        }
        let text = py_strip(&py_str(&msg)).to_owned();
        if let Some(c) = context.filter(Value::is_true)
            && let Some(t) = tr
                .get(&format!("{text}:{}", py_str(&c)))
                .filter(|t| !t.is_empty())
        {
            return Ok(Value::from(t.clone()));
        }
        if let Some(t) = tr.get(&text).filter(|t| !t.is_empty()) {
            return Ok(Value::from(t.clone()));
        }
        Ok(msg)
    }

    /// Python `str.strip()`: Unicode whitespace plus the separators U+001C..U+001F.
    fn py_strip(s: &str) -> &str {
        s.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
    }

    /// `markupsafe.escape(v)`: a `Markup` value as it is, otherwise `str(v)` with `& < > " '` escaped.
    fn escape(v: Value) -> Value {
        if v.is_safe() {
            return v;
        }
        Value::from_safe_string(escape_str(&py_str(&v)))
    }

    pub(super) fn escape_str(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&#34;"),
                '\'' => out.push_str("&#39;"),
                c => out.push(c),
            }
        }
        out
    }

    /// `str(v)` Python.
    pub(super) fn py_str(v: &Value) -> String {
        if let Some(u) = v.downcast_object_ref::<DebugUndefined>() {
            return format!("{{{{ {} }}}}", u.0);
        }
        match v.kind() {
            ValueKind::Undefined => String::new(),
            ValueKind::String => v.as_str().unwrap_or_default().to_owned(),
            _ => py_repr(v),
        }
    }

    /// Python `repr(v)` for a value that came from JSON (None, bool, number, str, list, dict).
    fn py_repr(v: &Value) -> String {
        let mut out = String::new();
        write_repr(&mut out, v);
        out
    }

    /// All levels write to one `out`, so the cost is the length of the result, not multiplied by its depth.
    fn write_repr(out: &mut String, v: &Value) {
        match v.kind() {
            ValueKind::Undefined => out.push_str(&py_str(v)),
            ValueKind::None => out.push_str("None"),
            ValueKind::Bool => out.push_str(if v.is_true() { "True" } else { "False" }),
            ValueKind::String => out.push_str(&karat_core::pyrepr::py_repr_str(
                v.as_str().unwrap_or_default(),
            )),
            ValueKind::Seq | ValueKind::Iterable => {
                out.push('[');
                for (i, x) in v.try_iter().into_iter().flatten().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_repr(out, &x);
                }
                out.push(']');
            }
            ValueKind::Map => {
                out.push('{');
                for (i, k) in v.try_iter().into_iter().flatten().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_repr(out, &k);
                    out.push_str(": ");
                    write_repr(out, &v.get_item(&k).unwrap_or(Value::UNDEFINED));
                }
                out.push('}');
            }
            _ => out.push_str(&v.to_string()),
        }
    }
}

/// `Page.as_dict()` = `Document.as_dict()` (nulls are kept): `get_valid_dict`, `doctype`, child `roles`,
/// private properties, then `script`, `style`, `content` and `island` from `_island`.
async fn as_dict(ctx: &mut Ctx, page: &Page, assets: &Assets) -> FrappeResult<Map<String, Json>> {
    let meta = karat_meta::get_meta(ctx, "Page").await?;
    let mut d = valid_dict(ctx, &meta, &page.row)?;
    d.insert("doctype".into(), json!("Page"));
    for (fieldname, child_doctype) in meta.table_doctypes(true) {
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC",
            karat_db::quote_ident(&karat_db::table_name(&child_doctype))
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[
                Value::from(page.name.as_str()),
                Value::from("Page"),
                Value::from(fieldname.as_str()),
            ],
        )
        .await?;
        let mut children = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut c = valid_dict(ctx, &child_meta, row)?;
            c.insert("doctype".into(), Json::String(child_doctype.clone()));
            private_properties(&mut c, row);
            children.push(Json::Object(c));
        }
        d.insert(fieldname, Json::Array(children));
    }
    private_properties(&mut d, &page.row);
    d.insert("script".into(), Json::String(assets.script.clone()));
    d.insert(
        "style".into(),
        assets.style.clone().map_or(Json::Null, Json::String),
    );
    // `tabPage` in v16 has no `content` column: `self.get("content")` is always None.
    d.insert("content".into(), Json::Null);
    if let Some(island) = &assets.island {
        d.insert("island".into(), Json::String(island.clone()));
    }
    Ok(d)
}

/// `get_valid_dict()` without `ignore_nulls`: all valid fields in `as_dict` order, cast per fieldtype.
fn valid_dict(
    ctx: &mut Ctx,
    meta: &DocMeta,
    row: &karat_db::Row,
) -> FrappeResult<Map<String, Json>> {
    let mut d = Map::new();
    for fieldname in meta.valid_fields() {
        let mut value = row.get(&fieldname).cloned().unwrap_or(Value::Null);
        if let Some(df) = meta.get_field(&fieldname) {
            if df.truthy("is_virtual") {
                // STUB S-MISC-03: virtual fields (class properties) are not ported yet; Page and Has Role have none.
                return Err(ctx.not_implemented(format!(
                    "as_dict {} with virtual field {fieldname}",
                    meta.name
                )));
            }
            value = cast_valid(df.fieldtype(), df.truthy("unique"), value);
        }
        d.insert(fieldname, value.to_json());
    }
    Ok(d)
}

/// The private `as_dict` properties that are set (`_user_tags`, `_liked_by`; a DB document has no `__islocal`
/// etc.).
fn private_properties(d: &mut Map<String, Json>, row: &karat_db::Row) {
    for key in ["_user_tags", "_liked_by"] {
        if let Some(v) = row.get(key)
            && value_truthy(Some(v))
        {
            d.insert(key.to_owned(), v.to_json());
        }
    }
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist(allow_guest=True)`, `name: str`.
    reg.method(
        MethodSpec::new(METHOD, getpage)
            .params(&[Param::required("name", ParamType::Str)])
            .allow_guest(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Corpus from `scripts/record-page-desktop.sh`.
    const CORPUS: &str = include_str!("../../tests/data/desktop_page_jinja.json");

    fn corpus() -> Json {
        serde_json::from_str(CORPUS).expect("tests/data/desktop_page_jinja.json valid")
    }

    fn source(c: &Json, fname: &str) -> String {
        c["templates"][fname]["source"]
            .as_str()
            .expect("source template")
            .to_owned()
    }

    fn ctx_map(v: &Json) -> Map<String, Json> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn render_matches_oracle_getpage_for_three_users() {
        // Render + `html_to_js_template` is byte-for-byte equal to the oracle's `getpage?name=desktop` per user.
        let c = corpus();
        let users = c["getpage"].as_array().expect("getpage");
        assert_eq!(users.len(), 3);
        for u in users {
            assert_eq!(u["lang"], "en");
            assert_eq!(u["desktop_page"], "Apps");
            let context = ctx_map(&u["context"]);
            for (fname, js) in u["js"].as_object().expect("js") {
                let out = jinja::render(&source(&c, fname), &context, &HashMap::new())
                    .unwrap_or_else(|e| panic!("{fname}: {e:?}"));
                let got = html_to_js_template(fname, &out).expect("html_to_js_template");
                assert_eq!(
                    got,
                    js.as_str().unwrap_or_default(),
                    "{} {fname}",
                    u["user"]
                );
            }
        }
    }

    #[test]
    fn render_matches_jinja2() {
        // Synthetic cases (escape, search_bar 0/None, Desktop Icons with `desktop_layout` as str and `{}`, the
        // `_()` dictionary) rendered by the oracle's Jinja2 (`SandboxedEnvironment`, `DebugUndefined`).
        let c = corpus();
        let cases = c["jinja2"].as_array().expect("jinja2");
        assert!(cases.len() >= 7);
        for case in cases {
            let context = ctx_map(&case["context"]);
            let tr: HashMap<String, String> = case["translations"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                        .collect()
                })
                .unwrap_or_default();
            for (fname, want) in case["out"].as_object().expect("out") {
                let got = jinja::render(&source(&c, fname), &context, &tr)
                    .unwrap_or_else(|e| panic!("{fname}: {e:?}"));
                assert_eq!(
                    got,
                    want.as_str().unwrap_or_default(),
                    "{} {fname}",
                    case["name"]
                );
            }
        }
    }

    #[test]
    fn corpus_matches_var_apps_source() {
        // Drift test: the template source in var/apps (a copy of the oracle's source app) equals the corpus.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/desk/page/desktop");
        if !dir.is_dir() {
            return;
        }
        let c = corpus();
        for (fname, t) in c["templates"].as_object().expect("templates") {
            let bytes = std::fs::read(dir.join(fname)).expect("the template exists");
            assert_eq!(
                String::from_utf8_lossy(&bytes),
                t["source"].as_str().unwrap_or_default(),
                "{fname}"
            );
        }
    }

    #[test]
    fn underscore_translation() {
        let mut tr = HashMap::new();
        tr.insert("Save".to_owned(), "Simpan".to_owned());
        tr.insert("Save:Tombol".to_owned(), "Simpan!".to_owned());
        tr.insert("Kosong".to_owned(), String::new());
        let ctx = Map::new();
        let r = |src: &str| jinja::render(src, &ctx, &tr).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(r("{{ _(\" Save \") }}"), "Simpan");
        assert_eq!(r("{{ _(\"Save\", context=\"Tombol\") }}"), "Simpan!");
        assert_eq!(r("{{ _(\"Save\", None, \"Lain\") }}"), "Simpan");
        // An empty value is falsy: the original message (not stripped).
        assert_eq!(r("{{ _(\" Kosong\") }}"), " Kosong");
        assert_eq!(r("{{ _(\"Save\", \"en\") }}"), "Simpan");
        assert!(matches!(
            jinja::render("{{ _(\"Save\", \"de\") }}", &ctx, &tr),
            Err(jinja::RenderError::Unsupported(_))
        ));
    }

    #[test]
    fn python_str_output_and_debug_undefined() {
        let mut ctx = Map::new();
        ctx.insert("n".into(), Json::Null);
        ctx.insert("b".into(), json!(true));
        ctx.insert("i".into(), json!(3));
        ctx.insert(
            "d".into(),
            json!({"a": [1, "x'y", null, false], "q": "it's \"q\"", "e": [[], {}]}),
        );
        ctx.insert("s".into(), json!("<a href='x'>&</a>"));
        let tr = HashMap::new();
        let r = |src: &str| jinja::render(src, &ctx, &tr).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(r("{{ n }}|{{ b }}|{{ i }}"), "None|True|3");
        assert_eq!(
            r("{{ d }}"),
            r#"{'a': [1, "x'y", None, False], 'q': 'it\'s "q"', 'e': [[], {}]}"#
        );
        assert_eq!(r("{{ s |e }}"), "&lt;a href=&#39;x&#39;&gt;&amp;&lt;/a&gt;");
        assert_eq!(
            r("{{ s |e |e }}"),
            "&lt;a href=&#39;x&#39;&gt;&amp;&lt;/a&gt;"
        );
        assert_eq!(
            r("{{ hilang }}|{{ hilang |e }}"),
            "{{ hilang }}|{{ hilang }}"
        );
        assert_eq!(
            r(
                "{% if hilang is defined %}a{% endif %}{% if hilang %}b{% endif %}{% if hilang is undefined %}c{% endif %}"
            ),
            "c"
        );
        // keep_trailing_newline=False and the newline normalization of the Jinja2 lexer.
        assert_eq!(r("a\r\nb\n"), "a\nb");
    }

    /// `repr` of a text inside a list uses the same CPython rules as the rest of Karat.
    #[test]
    fn repr_of_unprintable_text() {
        let list = minijinja::Value::from(vec!["é\u{a0}\u{200b}"]);
        assert_eq!(jinja::py_str(&list), "['é\\xa0\\u200b']");
    }

    /// The deepest content is copied once, not once per level: 1,000 levels are almost as fast as the content alone.
    /// The test stack is made larger because minijinja values use much stack per level; JSON from a client is at most
    /// 128 levels deep.
    #[test]
    fn repr_proportional_to_its_output() {
        let work = || {
            use minijinja::Value;
            let leaf = Value::from(vec!["x".repeat(1024 * 1024)]);
            let deep = (0..1_000).fold(leaf.clone(), |v, i| {
                if i % 2 == 0 {
                    Value::from(vec![v])
                } else {
                    Value::from_pairs([("k", v)])
                }
            });
            let fastest = |v| {
                let run = |_| {
                    let start = std::time::Instant::now();
                    let text = jinja::py_str(v);
                    (start.elapsed(), text.len())
                };
                (0..3).map(run).min().unwrap()
            };
            let ((leaf, short), (deep, long)) = (fastest(&leaf), fastest(&deep));
            println!(
                "TIME repr {} us, its content only {} us",
                deep.as_micros(),
                leaf.as_micros()
            );
            assert_eq!(long, short + 500 * "[]".len() + 500 * "{'k': }".len());
            assert!(deep < leaf * 3, "{deep:?} {leaf:?}");
        };
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(work)
            .unwrap()
            .join()
            .unwrap();
    }
}
