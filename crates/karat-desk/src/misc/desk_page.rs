//! `frappe/desk/desk_page.py:getpage` (`get`) dan `core/doctype/page/page.py` (`is_permitted`, `load_assets`,
//! `as_dict`, `get_island_name`), docs/m1/misc-realtime.md §2.2, §4.2. Dipanggil `views/pageview.js:with_page`
//! sekali per profil browser (hasilnya di-cache `localStorage["_page:<nama>"]`).
//!
//! Dokumen Page, `roles`, cek role, script/style dari file page, template HTML, island page `Frappe UI`, dan hook
//! `page_js` nyata. Template bertanda `<!-- jinja -->` page `desktop` frappe dirender Jinja (FR-DESK-6, S5a N6,
//! boot.md 2.10/W10): `desk/page/desktop/desktop.py:get_context` di-port, lalu `utils/jinja.py:render_template`
//! lewat minijinja dengan semantik lingkungan Frappe (`_get_jenv`: tanpa autoescape, `DebugUndefined`, filter `e`
//! MarkupSafe, `str()` Python untuk keluaran, `_` = `utils/translations.py:_`). Template Jinja page app lain
//! (`get_context` Python app itu) dijawab D-4 (STUB S-MISC-03, "Saat app").

use crate::boot::doc::cast_valid;
use crate::boot::query;
use karat_core::meta::value_truthy;
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry, ServerPaths};
use karat_meta::include::{html_to_js_template, render_include};
use karat_meta::modules::{module_app, scrub};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// Path method.
pub const METHOD: &str = "frappe.desk.desk_page.getpage";

/// Penanda template yang dirender Jinja di `Page.load_assets`.
const JINJA_MARKER: &str = "<!-- jinja -->";

/// `getpage(name: str)`: `frappe.response.docs.append(get(name))`, tanpa `message`.
fn getpage<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default().to_owned();
        let doc = get(ctx, &name).await?;
        ctx.set_response("docs", Json::Array(vec![Json::Object(doc)]));
        Ok(None)
    })
}

/// `desk_page.py:get(name)` (juga dipakai `boot.py:add_home_page`).
pub async fn get(ctx: &mut Ctx, name: &str) -> FrappeResult<Map<String, Json>> {
    // `frappe.get_doc("Page", name)` -> `load_from_db`: `get_value("Page", name, "*")` (collation DB: tidak peka
    // huruf besar; `self.name` menjadi nilai DB).
    let Some(row) = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabPage` WHERE `name` = ?",
        &[Value::from(name)],
    )
    .await?
    .into_iter()
    .next() else {
        // `DoesNotExistError(doctype="Page")`: `app.py:handle_exception` dibungkus
        // `permissions.py:handle_does_not_exist_error`, sehingga user tanpa read DocType Page menerima 403
        // (`karat_http::bridge::handle_does_not_exist_error` di pipeline).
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

/// Baris `tabPage` yang sudah dimuat.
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

/// Hasil `Page.load_assets`: atribut yang ditambahkan ke dokumen.
#[derive(Debug, Default)]
struct Assets {
    script: String,
    style: Option<String>,
    island: Option<String>,
    dynamic_page: bool,
}

/// `Page.is_permitted`: role dari `Has Role` dengan `parent = name` (tanpa `parenttype`, upstream apa adanya)
/// ditambah `Custom Role` page; kosong = boleh, selain itu irisan dengan `frappe.get_roles()`.
async fn is_permitted(ctx: &mut Ctx, page_name: &str) -> FrappeResult<bool> {
    let mut allowed = query::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ?",
        &[Value::from(page_name)],
    )
    .await?;
    allowed.extend(custom_allowed_roles(ctx, page_name).await?);
    if allowed.is_empty() {
        return Ok(true);
    }
    let user = ctx.user.clone();
    let roles = karat_perm::get_roles(ctx, &user).await?;
    Ok(roles.iter().any(|r| allowed.contains(r)))
}

/// `custom_role.py:get_custom_allowed_roles("page", name)`: `get_value("Custom Role", {"page": name}, "name")`
/// (urutan default) lalu `roles` dokumen itu.
async fn custom_allowed_roles(ctx: &mut Ctx, page_name: &str) -> FrappeResult<Vec<String>> {
    let order = query::default_order(ctx, "Custom Role").await?;
    let custom = query::pluck(
        ctx,
        &format!("SELECT `name` FROM `tabCustom Role` WHERE `page` = ? ORDER BY {order} LIMIT 1"),
        &[Value::from(page_name)],
    )
    .await?;
    let Some(custom) = custom.into_iter().next() else {
        return Ok(Vec::new());
    };
    query::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'Custom Role' \
         AND `parentfield` = 'roles' ORDER BY `idx` ASC",
        &[Value::from(custom)],
    )
    .await
}

/// `Page.load_assets`.
async fn load_assets(ctx: &mut Ctx, page: &Page) -> FrappeResult<Assets> {
    let mut assets = Assets::default();
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let Some(paths) = ServerPaths::of(ctx) else {
        return Err(FrappeError::internal("ServerPaths tidak ada di ctx"));
    };
    let apps = &paths.apps;
    let module = page.str("module").unwrap_or_default().to_owned();

    if page.str("type") == Some("Frappe UI") {
        // `get_island_name`: `island` atau `<app>.page.<name>` (`utils/island.py:page_island_name`); app tidak
        // terpasang -> None.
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
    // `get_module_path(module)` -> `modules/utils.py:get_module_app`: modul tanpa app (mis. Module Def kustom tanpa
    // folder) -> `frappe.throw(_("Module {} not found"), DoesNotExistError)` (`MetaError::ModuleNotFound`), tanpa
    // `doctype`, jadi `handle_does_not_exist_error` tidak menggantinya: 404.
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

    // `get_context` page Jinja dihitung sekali per request (upstream memanggilnya per file `.html` bertanda; hanya
    // membaca DB, hasilnya sama).
    let mut jinja: Option<JinjaInput> = None;
    // `for fname in os.listdir(path)`: urutan direktori apa adanya (`AppFiles::list_dir`).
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

    // `get_code_files_via_hooks("page_js", self.name)` per app terpasang, lalu `get_js(path)`.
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
            // `frappe.read_file(path)`: file tidak ada -> None, dilewati.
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

/// Masukan render template Jinja satu page: konteks `get_context` dan kamus `_()` bahasa render.
struct JinjaInput {
    context: Map<String, Json>,
    translations: HashMap<String, String>,
}

/// `Page.load_assets` untuk template bertanda `<!-- jinja -->`: `context = frappe._dict({})`, lalu
/// `frappe.get_attr("{app}.{module}.page.{page}.{page}.get_context")(context)`. Hanya page `desktop` frappe yang punya
/// `get_context` di-port (satu-satunya page frappe bertanda, boot.md 2.10).
async fn jinja_input(
    ctx: &mut Ctx,
    app: &str,
    module: &str,
    page_name: &str,
) -> FrappeResult<JinjaInput> {
    if !(app == "frappe" && scrub(module) == "desk" && page_name == "desktop") {
        // STUB S-MISC-03: `get_context` page Jinja app lain (kode Python app itu; D-12 "Saat app").
        return Err(ctx.not_implemented(format!(
            "getpage {page_name}: template Jinja page app {app} (get_context belum di-port)"
        )));
    }
    let context = desktop_get_context(ctx).await?;
    // `_()` di template memakai `translate.py:get_all_translations(frappe.local.lang)`.
    if ctx.lang != "en" {
        // STUB S-DESK-05: `_()` template page desktop untuk bahasa selain en (katalog `.mo` app; terjemahan M7).
        return Err(ctx.not_implemented(format!(
            "getpage desktop: render Jinja untuk bahasa {} (terjemahan)",
            ctx.lang
        )));
    }
    let translations = user_translations(ctx, "en").await?;
    Ok(JinjaInput {
        context,
        translations,
    })
}

/// `desk/page/desktop/desktop.py:get_context(context)`.
async fn desktop_get_context(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    if ctx.user == "Guest" {
        // `frappe.local.flags.redirect_location = "/app"; raise frappe.Redirect` (tanpa pesan, 301). Tidak terjangkau
        // dengan Has Role bawaan page desktop (`All`): Guest ditolak `Page.is_permitted` lebih dulu.
        return Err(FrappeError::new(ExcType::Redirect, ""));
    }
    let mut c = Map::new();
    // `frappe.get_single_value("Navbar Settings", "app_logo")`, kosong -> `frappe.get_hooks("app_logo_url",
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
        // `frappe.get_doc("Desktop Layout", frappe.session.user).layout or {}`; dokumen tidak ada ->
        // `DoesNotExistError` -> `frappe.clear_last_message()` dan `{}`.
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

/// `translate.py:get_user_translations(lang)`: `frappe.get_all("Translation", fields=["source_text",
/// "translated_text", "context"], filters={"language": lang})`, kunci `source_text` (ditambah `:context` bila
/// terisi); baris berikutnya menimpa kunci yang sama.
///
/// Untuk `en` kamus `get_all_translations` = terjemahan user ini ditimpa nama negara CLDR
/// (`get_translated_countries`); `en` tidak punya katalog app (`.csv`/`.mo`). Literal `_()` template desktop
/// bukan nama negara (uji `literal_template_desktop_bukan_nama_negara`), jadi hasil `_()`-nya sama.
async fn user_translations(ctx: &mut Ctx, lang: &str) -> FrappeResult<HashMap<String, String>> {
    let args = ExecuteArgs::new()
        .set(
            "fields",
            json!(["source_text", "translated_text", "context"]),
        )
        .set("filters", json!({ "language": lang }));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Translation", args).await?;
    let text = |r: &karat_db::Row, k: &str| match r.get(k) {
        None | Some(Value::Null) => None,
        Some(v) => Some(crate::nav::workspaces::py_str(v)),
    };
    let mut out = HashMap::new();
    for r in &rows {
        let context = text(r, "context").filter(|c| !c.is_empty());
        let Some(source) = text(r, "source_text") else {
            if context.is_some() {
                // `None + ":" + context` -> TypeError di dalam `with suppress(Exception)` `get_all_translations`:
                // kamus tidak mendapat terjemahan user sama sekali.
                return Ok(HashMap::new());
            }
            // Kunci None tidak pernah cocok dengan pesan str.
            continue;
        };
        let key = match context {
            Some(c) => format!("{source}:{c}"),
            None => source,
        };
        // Nilai None/"" falsy: sama dengan tidak ada (`if translated_string`), tetapi tetap menimpa nilai lama.
        match text(r, "translated_text") {
            Some(t) => out.insert(key, t),
            None => out.remove(&key),
        };
    }
    Ok(out)
}

/// `utils/jinja.py:render_template(template, context)` untuk isi template (bukan path): `safe_render` menolak
/// `.__`, lalu render di lingkungan Frappe ([`jinja::render`]).
fn render_template(ctx: &mut Ctx, template: &str, input: &JinjaInput) -> FrappeResult<String> {
    if template.contains(".__") {
        return Err(ctx.throw(ExcType::ValidationError, "Illegal template"));
    }
    jinja::render(template, &input.context, &input.translations).map_err(|e| match e {
        jinja::RenderError::Unsupported(feature) => {
            // STUB S-DESK-05: `_(msg, lang)` dengan bahasa selain en (terjemahan M7).
            ctx.not_implemented(format!("getpage desktop: {feature}"))
        }
        jinja::RenderError::Jinja(e) => {
            // Template frappe yang diterima Jinja2 tetapi ditolak minijinja adalah bug Karat (uji
            // `render_sama_dengan_jinja2`); `_throw_render_error` upstream tidak terjangkau dengan source terpatok.
            tracing::error!(error = %format!("{e:#}"), "render Jinja page gagal");
            FrappeError::internal(format!("render Jinja page: {e:#}"))
        }
    })
}

/// Lingkungan Jinja Frappe (`utils/jinja.py:_get_jenv`/`get_jenv`) untuk template page: `FrappeSandboxedEnvironment`
/// tanpa autoescape, `undefined=DebugUndefined`, `keep_trailing_newline=False`, keluaran `{{ x }}` = `str(x)` Python,
/// filter `e`/`escape` = `markupsafe.escape`, dan global `_` (`get_safe_globals`). Global lain (`frappe`, filter
/// `set_filters`, hook `jinja`) tidak dipakai template page desktop dan tidak disediakan.
mod jinja {
    use minijinja::value::{Kwargs, Object, Rest, Serde, Value, ValueKind};
    use minijinja::{AutoEscape, Environment, Error, ErrorKind, UndefinedBehavior};
    use serde_json::{Map, Value as Json};
    use std::collections::{BTreeMap, HashMap};
    use std::fmt;
    use std::sync::Arc;

    /// Awalan detail error minijinja untuk cabang D-4.
    const UNSUPPORTED: &str = "karat-unsupported:";

    /// Global yang bukan variabel konteks: `_` dan global bawaan minijinja.
    const GLOBALS: [&str; 5] = ["_", "range", "dict", "namespace", "debug"];

    #[derive(Debug)]
    pub(super) enum RenderError {
        /// Cabang yang belum di-port (D-4).
        Unsupported(String),
        /// Galat kompilasi/render minijinja.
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

    /// Variabel yang tidak ada di konteks (`jinja2.DebugUndefined`): dicetak `{{ nama }}`, falsy, dan
    /// `is defined` false.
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
        // Lexer Jinja2 menormalkan baris baru data template ke `newline_sequence` ("\n").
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

    /// `utils/translations.py:_(msg, lang=None, context=None)` dengan kamus bahasa render (`en`): kunci
    /// `msg.strip()` (dengan `:context` lebih dulu bila ada); tidak ada atau falsy -> `msg` asli.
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
                format!("{UNSUPPORTED}_() dengan lang {}", py_str(&lang)),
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

    /// `str.strip()` Python: whitespace Unicode ditambah pemisah U+001C..U+001F.
    fn py_strip(s: &str) -> &str {
        s.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
    }

    /// `markupsafe.escape(v)`: nilai `Markup` apa adanya, selain itu `str(v)` dengan `& < > " '` di-escape.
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

    /// `repr(v)` Python untuk nilai hasil JSON (None, bool, angka, str, list, dict).
    fn py_repr(v: &Value) -> String {
        match v.kind() {
            ValueKind::Undefined => py_str(v),
            ValueKind::None => "None".into(),
            ValueKind::Bool => if v.is_true() { "True" } else { "False" }.into(),
            ValueKind::String => str_repr(v.as_str().unwrap_or_default()),
            ValueKind::Seq | ValueKind::Iterable => {
                let items: Vec<String> = v
                    .try_iter()
                    .map(|it| it.map(|x| py_repr(&x)).collect())
                    .unwrap_or_default();
                format!("[{}]", items.join(", "))
            }
            ValueKind::Map => {
                let items: Vec<String> = v
                    .try_iter()
                    .map(|it| {
                        it.map(|k| {
                            let val = v.get_item(&k).unwrap_or(Value::UNDEFINED);
                            format!("{}: {}", py_repr(&k), py_repr(&val))
                        })
                        .collect()
                    })
                    .unwrap_or_default();
                format!("{{{}}}", items.join(", "))
            }
            _ => v.to_string(),
        }
    }

    /// `repr(str)` CPython: kutip tunggal kecuali teks memuat `'` tanpa `"`.
    fn str_repr(s: &str) -> String {
        let quote = if s.contains('\'') && !s.contains('"') {
            '"'
        } else {
            '\''
        };
        let mut out = String::with_capacity(s.len() + 2);
        out.push(quote);
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c == quote => {
                    out.push('\\');
                    out.push(c);
                }
                c if (c as u32) < 0x20 || c == '\u{7f}' => {
                    out.push_str(&format!("\\x{:02x}", c as u32));
                }
                c => out.push(c),
            }
        }
        out.push(quote);
        out
    }
}

/// `Page.as_dict()` = `Document.as_dict()` (null dipertahankan): `get_valid_dict`, `doctype`, child `roles`,
/// properti privat, lalu `script`, `style`, `content` dan `island` dari `_island`.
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
    // Kolom `content` tidak ada di `tabPage` v16: `self.get("content")` selalu None.
    d.insert("content".into(), Json::Null);
    if let Some(island) = &assets.island {
        d.insert("island".into(), Json::String(island.clone()));
    }
    Ok(d)
}

/// `get_valid_dict()` tanpa `ignore_nulls`: semua field valid dalam urutan `as_dict`, cast per fieldtype.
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
                // STUB S-MISC-03: field virtual (properti kelas) belum di-port; Page dan Has Role tidak punya.
                return Err(ctx.not_implemented(format!(
                    "as_dict {} dengan field virtual {fieldname}",
                    meta.name
                )));
            }
            value = cast_valid(df.fieldtype(), df.truthy("unique"), value);
        }
        d.insert(fieldname, value.to_json());
    }
    Ok(d)
}

/// Properti privat `as_dict` yang terisi (`_user_tags`, `_liked_by`; `__islocal` dkk. tidak ada pada dokumen DB).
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

    /// Korpus `scripts/record-page-desktop.sh`.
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
    fn render_sama_dengan_getpage_oracle_tiga_user() {
        // Render + `html_to_js_template` sama byte demi byte dengan `getpage?name=desktop` oracle per user.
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
    fn render_sama_dengan_jinja2() {
        // Kasus sintetis (escape, search_bar 0/None, Desktop Icons dengan `desktop_layout` str dan `{}`, kamus
        // `_()`) dirender Jinja2 oracle (`SandboxedEnvironment`, `DebugUndefined`).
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
    fn korpus_cocok_dengan_source_var_apps() {
        // Uji drift: source template di var/apps (salinan source app oracle) sama dengan korpus.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/desk/page/desktop");
        if !dir.is_dir() {
            return;
        }
        let c = corpus();
        for (fname, t) in c["templates"].as_object().expect("templates") {
            let bytes = std::fs::read(dir.join(fname)).expect("template ada");
            assert_eq!(
                String::from_utf8_lossy(&bytes),
                t["source"].as_str().unwrap_or_default(),
                "{fname}"
            );
        }
    }

    #[test]
    fn literal_template_desktop_bukan_nama_negara() {
        // Untuk `en`, `get_all_translations` = terjemahan user ditimpa nama negara CLDR (boot `__messages`,
        // S-BOOT-14). Literal `_()` template desktop tidak termasuk, jadi kamus user saja sudah setara.
        let boot =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/boot-administrator.json");
        let Ok(text) = std::fs::read_to_string(boot) else {
            return;
        };
        let boot: Json = serde_json::from_str(&text).expect("boot json");
        let countries = boot["keys"]["__messages"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(!countries.is_empty());
        let c = corpus();
        let mut literals = 0;
        for t in c["templates"].as_object().expect("templates").values() {
            let src = t["source"].as_str().unwrap_or_default();
            for part in src.split("_(\"").skip(1) {
                let lit = part.split('"').next().unwrap_or_default();
                literals += 1;
                assert!(!countries.contains_key(lit), "{lit}");
            }
        }
        assert!(literals >= 7);
    }

    #[test]
    fn terjemahan_underscore() {
        let mut tr = HashMap::new();
        tr.insert("Save".to_owned(), "Simpan".to_owned());
        tr.insert("Save:Tombol".to_owned(), "Simpan!".to_owned());
        tr.insert("Kosong".to_owned(), String::new());
        let ctx = Map::new();
        let r = |src: &str| jinja::render(src, &ctx, &tr).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(r("{{ _(\" Save \") }}"), "Simpan");
        assert_eq!(r("{{ _(\"Save\", context=\"Tombol\") }}"), "Simpan!");
        assert_eq!(r("{{ _(\"Save\", None, \"Lain\") }}"), "Simpan");
        // Nilai kosong falsy: pesan asli (tidak di-strip).
        assert_eq!(r("{{ _(\" Kosong\") }}"), " Kosong");
        assert_eq!(r("{{ _(\"Save\", \"en\") }}"), "Simpan");
        assert!(matches!(
            jinja::render("{{ _(\"Save\", \"de\") }}", &ctx, &tr),
            Err(jinja::RenderError::Unsupported(_))
        ));
    }

    #[test]
    fn keluaran_str_python_dan_debug_undefined() {
        let mut ctx = Map::new();
        ctx.insert("n".into(), Json::Null);
        ctx.insert("b".into(), json!(true));
        ctx.insert("i".into(), json!(3));
        ctx.insert(
            "d".into(),
            json!({"a": [1, "x'y", null, false], "q": "it's \"q\""}),
        );
        ctx.insert("s".into(), json!("<a href='x'>&</a>"));
        let tr = HashMap::new();
        let r = |src: &str| jinja::render(src, &ctx, &tr).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(r("{{ n }}|{{ b }}|{{ i }}"), "None|True|3");
        assert_eq!(
            r("{{ d }}"),
            r#"{'a': [1, "x'y", None, False], 'q': 'it\'s "q"'}"#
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
        // keep_trailing_newline=False dan normalisasi baris baru lexer Jinja2.
        assert_eq!(r("a\r\nb\n"), "a\nb");
    }
}
