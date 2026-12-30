//! Frappe's Jinja environment in minijinja (www §2.8, §5.4, §7.2; D-10 SPEC).
//!
//! The counterpart of `frappe/utils/jinja.py:_get_jenv` + `get_jenv`:
//!
//! - upstream templates are read from the app source (`KARAT_APPS`, D-3) with a loader like `_get_jloader`:
//!   `PrefixLoader({app: PackageLoader(app, ".")})`, then a `PackageLoader` per app, installed apps from the back
//!   (karat_fixtures, then frappe);
//! - no autoescape (Jinja2 `autoescape=False`), soft undefined (`DebugUndefined` only differs when
//!   printing a missing variable; the M1 HTML never does), `keep_trailing_newline=False`;
//! - Python methods (`.lower()`, `.format()`, `.get()`, ...) through `minijinja_contrib::pycompat`;
//! - Frappe filters (`set_filters`: `json`, `len`, `int`, `str`, `flt`; the `jinja` hook: `abs_url`) and the
//!   `frappe.utils.jinja_globals` functions (`include_script`, `include_style`, `include_icons`, `bundled_asset`,
//!   `is_rtl`, `resolve_class`, `web_block`), `_` (`frappe._`).
//!
//! One override: `templates/web.html` (a macro that contains `{% block %}` is inlined, minijinja rejects it).
//! The state per render (`frappe.local.preload_assets`) is kept as a `State` extension, not as a global.
//!
//! The environment is cached per site per process ([`WwwEnv::for_ctx`]) and rebuilt if one of these changes
//! (S-WWW-13 removed): the mtime of `assets.json`/`assets-rtl.json` (upstream: `client_cache` `assets_json`, which
//! `bench build`/`clear_cache` clears), the mtime of template files that have been loaded (Jinja2 `auto_reload`,
//! the template cache is checked with `uptodate()` on every `get_template`), the order of installed apps
//! (`_get_jloader`), or the `Www`/`All` epoch of this DB (cross-process invalidation messages and reconnects of the
//! pub/sub bus, M2-D4).

use super::assets::{AssetManifest, RTL_LANGUAGES};
use super::page::PreloadAssets;
use indexmap::IndexMap;
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{AppFiles, AppSource, Ctx, FrappeError};
use karat_http::AssetSource;
use minijinja::value::{Kwargs, Object, Rest, Serde, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, State, UndefinedBehavior};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Karat's override of `templates/web.html` (docs/m1/www.md §5.4).
const WEB_HTML: &str = include_str!("../../templates/web.html");

/// The prefix of the minijinja error detail for a feature that is not supported yet (translated to D-4).
const UNSUPPORTED: &str = "karat-unsupported:";

/// The name of the hidden context variable that holds `frappe.local.lang` (read by `is_rtl`, `bundled_asset`).
pub const LANG_VAR: &str = "__karat_lang";

/// The templates used by the M1 pages; compiled when the environment is created, so that a broken one is found
/// earlier.
pub const M1_TEMPLATES: [&str; 6] = [
    "www/desk.html",
    "www/login.html",
    "www/website_script.js",
    "templates/base.html",
    "templates/signup.html",
    "templates/includes/login/login.js",
];

#[derive(Debug, thiserror::Error)]
pub enum WwwError {
    #[error("template: {0:#}")]
    Template(#[from] minijinja::Error),
    #[error(transparent)]
    Assets(#[from] super::assets::AssetsError),
    #[error("Karat M1: {0}")]
    Unsupported(String),
}

impl WwwError {
    /// A render error becomes a request exception: a feature that is not supported yet -> D-4 (501), otherwise 500.
    pub fn into_frappe(self, ctx: &mut Ctx) -> FrappeError {
        match self {
            WwwError::Unsupported(feature) => ctx.not_implemented(feature),
            WwwError::Template(e) => match unsupported_feature(&e) {
                Some(feature) => ctx.not_implemented(feature),
                None => {
                    tracing::error!(error = %format!("{e:#}"), "template render failed");
                    FrappeError::internal(format!("{e:#}"))
                }
            },
            other => FrappeError::internal(other),
        }
    }
}

/// The D-4 feature raised by a template function ([`unsupported`]), looked up in the minijinja error chain.
pub(crate) fn unsupported_feature(err: &minijinja::Error) -> Option<String> {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(e) = cur {
        if let Some(mj) = e.downcast_ref::<minijinja::Error>()
            && let Some(detail) = mj.detail()
            && let Some(feature) = detail.strip_prefix(UNSUPPORTED)
        {
            return Some(feature.to_owned());
        }
        cur = e.source();
    }
    None
}

/// The minijinja error for a feature that Karat M1 does not support yet.
pub fn unsupported(feature: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorKind::InvalidOperation,
        format!("{UNSUPPORTED}{feature}"),
    )
}

/// The Jinja environment of one site.
pub struct WwwEnv {
    env: Environment<'static>,
    pub manifest: Arc<AssetManifest>,
    /// The app order of the loader ([`template_apps`]).
    apps: Vec<String>,
    /// The templates that the loader has loaded.
    sources: Arc<SourceFiles>,
}

impl std::fmt::Debug for WwwEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WwwEnv").finish_non_exhaustive()
    }
}

/// `_get_jloader`: the app order for finding templates (empty `template_apps` hook -> installed apps from
/// the back, frappe is guaranteed to be there).
pub fn template_apps(installed: &[String]) -> Vec<String> {
    let mut apps: Vec<String> = installed.iter().rev().cloned().collect();
    if !apps.iter().any(|a| a == "frappe") {
        apps.push("frappe".into());
    }
    apps
}

/// The file mtime (None if it is missing or cannot be read).
fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The source files that the environment has loaded, with their mtime when loaded (counterpart of Jinja2
/// `uptodate()`).
#[derive(Debug, Default)]
pub struct SourceFiles(Mutex<Vec<(PathBuf, Option<SystemTime>)>>);

impl SourceFiles {
    fn record(&self, path: PathBuf, modified: Option<SystemTime>) {
        let mut g = match self.0.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if !g.iter().any(|(p, _)| *p == path) {
            g.push((path, modified));
        }
    }

    /// All recorded files still have the same mtime.
    pub fn is_fresh(&self) -> bool {
        let g = match self.0.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        g.iter().all(|(path, m)| mtime(path) == *m)
    }

    pub fn len(&self) -> usize {
        match self.0.lock() {
            Ok(g) => g.len(),
            Err(p) => p.into_inner().len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `jinja2.loaders.split_template_path`, then a read from the app package. A path with `..` is not found. A file
/// that is found is recorded in `sources`.
fn read_template(
    files: &AppFiles,
    sources: &SourceFiles,
    app: &str,
    rel: &str,
) -> Result<Option<String>, Error> {
    if rel.split('/').any(|p| p == "..") {
        return Ok(None);
    }
    let rel: Vec<&str> = rel
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if rel.is_empty() {
        return Ok(None);
    }
    let rel = rel.join("/");
    // The mtime is taken before reading: a change between the two makes the environment rebuild once more. An embedded
    // template cannot change while the process lives, so only `Dir` sources are recorded. The full resolution of
    // `SystemTime` (not `AppFiles::mtime` in seconds) is used so that two edits in the same second are visible.
    let path = match files.source(app) {
        Some(AppSource::Dir(_)) => files.app_path(app, &rel).ok(),
        _ => None,
    };
    let modified = path.as_deref().and_then(mtime);
    match files.read_to_string(app, &rel) {
        Ok(Some(src)) => {
            if let Some(path) = path {
                sources.record(path, modified);
            }
            Ok(Some(src))
        }
        Ok(None) => Ok(None),
        Err(karat_core::apps::AppFilesError::Escape(_)) => Ok(None),
        Err(e) => Err(Error::new(ErrorKind::TemplateNotFound, e.to_string())),
    }
}

/// Loader `ChoiceLoader([PrefixLoader, PackageLoader...])`.
pub(crate) fn load(
    files: &AppFiles,
    sources: &SourceFiles,
    apps: &[String],
    name: &str,
) -> Result<Option<String>, Error> {
    if let Some((prefix, rest)) = name.split_once('/')
        && apps.iter().any(|a| a == prefix)
        && let Some(src) = read_template(files, sources, prefix, rest)?
    {
        return Ok(Some(src));
    }
    for app in apps {
        if let Some(src) = read_template(files, sources, app, name)? {
            return Ok(Some(src));
        }
    }
    Ok(None)
}

/// `frappe.local.lang` from the render context.
fn render_lang(state: &State) -> String {
    state
        .lookup(LANG_VAR)
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "en".to_owned())
}

/// `jinja_globals.is_rtl(rtl=None)`.
pub(crate) fn is_rtl_lang(lang: &str) -> bool {
    RTL_LANGUAGES.contains(&lang)
}

/// The `preload` argument (positional or keyword), default True.
fn preload_arg(positional: Option<Value>, kwargs: &Kwargs) -> Result<bool, Error> {
    let kw: Option<Value> = kwargs.get("preload")?;
    Ok(positional.or(kw).is_none_or(|v| v.is_true()))
}

/// `include_icons`: one line exactly as in `jinja_globals.py` (string concatenation, not an f-string).
pub fn icons_html(path: &str) -> String {
    let mut s = String::from("<script type=\"text/javascript\">fetch(`");
    s.push_str(path);
    s.push_str("?v=${window._version_number}`, {credentials: \"same-origin\"}).then((r) => r.text()).then((svg) => {let c = document.getElementById(\"all-symbols\"); c.insertAdjacentHTML(\"beforeend\", svg);});</script>");
    s
}

/// `frappe.utils.orjson_dumps(obj, default=frappe.json_handler)` for templates: [`BootJson`] is written directly
/// (int/float/null types and key order are kept), other values go through minijinja serialization.
pub fn orjson_dumps_value(v: &Value) -> Result<Value, Error> {
    if let Some(boot) = v.downcast_object_ref::<BootJson>() {
        return Ok(Value::from_safe_string(karat_core::json::orjson_dumps(
            &boot.0,
        )));
    }
    let json: Json = serde_json::to_value(v).map_err(|e| {
        Error::new(
            ErrorKind::InvalidOperation,
            "orjson_dumps: value cannot be serialized",
        )
        .with_source(e)
    })?;
    Ok(Value::from_safe_string(karat_core::json::orjson_dumps(
        &json,
    )))
}

/// The boot (`frappe.boot`) as a template object without a round-trip conversion (www §7.3).
#[derive(Debug)]
pub struct BootJson(pub Json);

impl Object for BootJson {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let k = key.as_str()?;
        self.0.get(k).map(|v| Value::from(Serde(v)))
    }

    fn is_true(self: &Arc<Self>) -> bool {
        self.0.as_object().is_some_and(|m| !m.is_empty())
    }
}

impl WwwEnv {
    /// Builds the environment for the app source `files` with the app order `apps` (see [`template_apps`]).
    pub fn new(
        files: AppFiles,
        apps: Vec<String>,
        manifest: Arc<AssetManifest>,
    ) -> Result<Self, WwwError> {
        let mut env = Environment::new();
        env.set_auto_escape_callback(|_| AutoEscape::None);
        env.set_undefined_behavior(UndefinedBehavior::Lenient);
        env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
        minijinja_contrib::add_to_environment(&mut env);
        env.add_template("templates/web.html", WEB_HTML)?;
        env.add_template("frappe/templates/web.html", WEB_HTML)?;
        let sources = Arc::new(SourceFiles::default());
        let loader_sources = sources.clone();
        let loader_apps = apps.clone();
        env.set_loader(move |name| load(&files, &loader_sources, &loader_apps, name));

        let m = manifest.clone();
        env.add_function(
            "include_script",
            move |state: &mut State,
                  path: String,
                  preload: Option<Value>,
                  kwargs: Kwargs|
                  -> Result<Value, Error> {
                let preload = preload_arg(preload, &kwargs)?;
                kwargs.assert_all_used()?;
                let path = m.bundled_asset(&path, is_rtl_lang(&render_lang(state)));
                if preload {
                    state
                        .get_or_insert_extension_with(PreloadAssets::default)
                        .script
                        .push(path.clone());
                }
                Ok(Value::from(format!(
                    "<script type=\"text/javascript\" src=\"{path}\"></script>"
                )))
            },
        );
        let m = manifest.clone();
        env.add_function(
            "include_style",
            move |state: &mut State,
                  path: String,
                  _rtl: Option<Value>,
                  preload: Option<Value>,
                  kwargs: Kwargs|
                  -> Result<Value, Error> {
                let _: Option<Value> = kwargs.get("rtl")?;
                let preload = preload_arg(preload, &kwargs)?;
                kwargs.assert_all_used()?;
                // include_style calls bundled_asset(path) without rtl: is_rtl(None) reads the request language.
                let path = m.bundled_asset(&path, is_rtl_lang(&render_lang(state)));
                if preload {
                    state
                        .get_or_insert_extension_with(PreloadAssets::default)
                        .style
                        .push(path.clone());
                }
                Ok(Value::from(format!(
                    "<link type=\"text/css\" rel=\"stylesheet\" href=\"{path}\">"
                )))
            },
        );
        let m = manifest.clone();
        env.add_function(
            "include_icons",
            move |state: &mut State,
                  path: String,
                  preload: Option<Value>,
                  kwargs: Kwargs|
                  -> Result<Value, Error> {
                let preload = preload_arg(preload, &kwargs)?;
                kwargs.assert_all_used()?;
                let path = m.bundled_asset(&path, is_rtl_lang(&render_lang(state)));
                if preload {
                    state
                        .get_or_insert_extension_with(PreloadAssets::default)
                        .icons
                        .push(path.clone());
                }
                Ok(Value::from(icons_html(&path)))
            },
        );
        let m = manifest.clone();
        env.add_function(
            "bundled_asset",
            move |state: &State, path: String, rtl: Option<Value>| -> String {
                let rtl = match rtl {
                    Some(v) if !v.is_none() && !v.is_undefined() => v.is_true(),
                    _ => is_rtl_lang(&render_lang(state)),
                };
                m.bundled_asset(&path, rtl)
            },
        );
        env.add_function("is_rtl", |state: &State, rtl: Option<Value>| -> Value {
            match rtl {
                Some(v) if !v.is_none() && !v.is_undefined() => v,
                _ => Value::from(is_rtl_lang(&render_lang(state))),
            }
        });
        // frappe._ : identity for languages without a catalog (STUB S-WWW-03).
        env.add_function(
            "_",
            |msg: Value, _rest: Rest<Value>, kwargs: Kwargs| -> Result<Value, Error> {
                let _: Option<Value> = kwargs.get("lang")?;
                let _: Option<Value> = kwargs.get("context")?;
                kwargs.assert_all_used()?;
                Ok(msg)
            },
        );
        env.add_function("resolve_class", resolve_class);
        env.add_function(
            "web_block",
            |state: &mut State,
             template: String,
             values: Option<Value>,
             kwargs: Kwargs|
             -> Result<Value, Error> {
                let kw: Option<Value> = kwargs.get("values")?;
                let mut extra = Vec::new();
                let keys: Vec<String> = kwargs
                    .args()
                    .filter(|k| *k != "values")
                    .map(str::to_owned)
                    .collect();
                for k in keys {
                    let v: Value = kwargs.get(&k)?;
                    extra.push((k, v));
                }
                kwargs.assert_all_used()?;
                web_block(state, &template, values.or(kw), &extra)
            },
        );
        env.add_function(
            "karat_unsupported",
            |feature: String| -> Result<Value, Error> { Err(unsupported(feature)) },
        );
        env.add_filter("abs_url", |path: Value| -> Value {
            match path.as_str() {
                Some(s) if !s.is_empty() => Value::from(super::assets::abs_url(s)),
                // abs_url(None/"") returns None.
                _ => Value::from(()),
            }
        });
        env.add_filter("len", |v: Value| -> Result<usize, Error> {
            v.len().ok_or_else(|| {
                Error::new(ErrorKind::InvalidOperation, "object of type has no len()")
            })
        });
        env.add_filter("json", |v: Value| -> Result<Value, Error> {
            let json: Json = serde_json::to_value(&v).map_err(|e| {
                Error::new(
                    ErrorKind::InvalidOperation,
                    "json: value cannot be serialized",
                )
                .with_source(e)
            })?;
            Ok(Value::from(karat_core::json::as_json(&json)))
        });
        // markupsafe.escape (Jinja2 `e`/`escape`): None -> "None", True/False, `&#34;`/`&#39;`; safe values are
        // passed on. The built-in minijinja escape differs (`&quot;`, `&#x27;`, `/` -> `&#x2f;`, `none`).
        // Jinja2 `do_urlencode` for text and dicts of text (`print_action_banner.html`).
        env.add_filter("urlencode", |v: Value| {
            let part = |v: &Value| karat_core::urls::quote(&v.to_string(), "").replace("%20", "+");
            match v.kind() {
                ValueKind::Undefined => Ok(String::new()),
                ValueKind::Map => {
                    let pair = |k: Value| Ok(format!("{}={}", part(&k), part(&v.get_item(&k)?)));
                    let pairs = v.try_iter()?.map(pair);
                    Ok(pairs.collect::<Result<Vec<_>, Error>>()?.join("&"))
                }
                _ => Ok(karat_core::urls::quote(&v.to_string(), "/")),
            }
        });
        env.add_filter("e", markup_escape);
        env.add_filter("escape", markup_escape);
        env.add_filter("int", |v: Value| -> i64 {
            let json: Json = serde_json::to_value(&v).unwrap_or(Json::Null);
            karat_core::pystr::cint(&json)
        });
        env.add_filter("str", |v: Value| -> String {
            if v.is_none() || v.is_undefined() {
                String::new()
            } else {
                v.to_string()
            }
        });
        env.add_filter("flt", |v: Value| -> f64 {
            v.as_str()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .or_else(|| f64::try_from(v.clone()).ok())
                .unwrap_or(0.0)
        });
        env.add_global("dev_server", Value::from(0));

        let www = Self {
            env,
            manifest,
            apps,
            sources,
        };
        for name in M1_TEMPLATES {
            www.env.get_template(name)?;
        }
        Ok(www)
    }

    /// The sources of this environment have not changed: `assets.json`/`assets-rtl.json` and all loaded templates
    /// still have the same mtime, and the app order of the loader is still `apps`.
    pub fn is_fresh(&self, apps: &[String]) -> bool {
        self.apps == apps && self.manifest.is_fresh() && self.sources.is_fresh()
    }

    /// The templates that the loader has loaded, with their mtime.
    pub fn sources(&self) -> &SourceFiles {
        &self.sources
    }

    /// Renders the template `name` with the context `ctx`; returns the HTML and `preload_assets`.
    pub fn render(&self, name: &str, ctx: Value) -> Result<(String, PreloadAssets), WwwError> {
        let tmpl = self.env.get_template(name)?;
        let captured = tmpl.render_captured(ctx)?;
        let preload = captured
            .state()
            .get_extension::<PreloadAssets>()
            .cloned()
            .unwrap_or_default();
        Ok((captured.output().to_owned(), preload))
    }

    /// `frappe.get_template(path).render()` without a context (e.g. `signup_form_template` in `login.py`).
    pub fn render_bare(&self, name: &str, lang: &str) -> Result<String, WwwError> {
        let tmpl = self.env.get_template(name)?;
        Ok(tmpl.render(minijinja::context! { __karat_lang => lang })?)
    }

    /// The environment for the site of this request: from the cache per site per process as long as its sources have
    /// not changed ([`WwwEnv::is_fresh`]) and the `Www`/`All` epoch has not gone up; otherwise it is rebuilt.
    pub async fn for_ctx(ctx: &mut Ctx) -> Result<Arc<WwwEnv>, FrappeError> {
        let slot = ctx.site.ext.get_or_default::<WwwSlot>();
        let epochs = ctx.site.epochs.clone();
        let Some(paths) = karat_http::ServerPaths::of(ctx) else {
            return Err(FrappeError::internal("ServerPaths is missing from ctx.ext"));
        };
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let apps = template_apps(&installed);
        if let Some(env) = slot.0.get(&epochs, WWW_ENV)
            && env.is_fresh(&apps)
        {
            return Ok(env);
        }
        let stamp = epochs.stamp(CacheKind::Www);
        let built = build(paths.apps.clone(), &paths.assets, &installed);
        let env = match built {
            Ok(env) => Arc::new(env),
            Err(e) => {
                tracing::error!(error = %e, "failed to create the www template environment");
                return Err(e.into_frappe(ctx));
            }
        };
        slot.0
            .insert(&epochs, stamp, WWW_ENV.to_owned(), env.clone());
        Ok(env)
    }
}

/// Builds a [`WwwEnv`] from the process sources.
pub fn build(
    apps: AppFiles,
    assets: &AssetSource,
    installed: &[String],
) -> Result<WwwEnv, WwwError> {
    let manifest = Arc::new(AssetManifest::load(assets)?);
    WwwEnv::new(apps, template_apps(installed), manifest)
}

/// The single key of the environment in [`WwwSlot`].
const WWW_ENV: &str = "www_env";

/// The environment per site (`Site::ext`), an L1 with the epoch [`CacheKind::Www`].
struct WwwSlot(EpochMap<Arc<WwwEnv>>);

impl Default for WwwSlot {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Www))
    }
}

/// `markupsafe.escape(value)`: `str(value)`, then `& < > " '` are escaped; `Markup` (a safe value) stays as it is.
pub fn markup_escape(v: Value) -> Value {
    if v.is_safe() {
        return v;
    }
    let s = if v.is_undefined() {
        String::new()
    } else if v.is_none() {
        "None".to_owned()
    } else if v.kind() == ValueKind::Bool {
        if v.is_true() { "True" } else { "False" }.to_owned()
    } else {
        v.to_string()
    };
    Value::from_safe_string(karat_http::werkzeug::escape(&s))
}

/// `jinja_globals.resolve_class(*classes)`.
pub(crate) fn resolve_class(args: Rest<Value>) -> Result<Value, Error> {
    let classes: Value = if args.len() == 1 {
        args[0].clone()
    } else {
        Value::from(args.0.clone())
    };
    resolve_class_value(&classes)
}

fn resolve_class_value(classes: &Value) -> Result<Value, Error> {
    let mut parts = Vec::new();
    match classes.kind() {
        ValueKind::None | ValueKind::Undefined => {}
        ValueKind::Bool if !classes.is_true() => {}
        ValueKind::Seq => {
            for class in classes.try_iter()? {
                parts.push(class_text(&resolve_class_value(&class)?)?);
            }
        }
        ValueKind::Map => {
            for class in classes.try_iter()? {
                if classes.get_item(&class)?.is_true() {
                    parts.push(class_text(&class)?);
                }
            }
        }
        _ => return Ok(classes.clone()),
    }
    Ok(Value::from(parts.join(" ").trim().to_owned()))
}

fn class_text(class: &Value) -> Result<String, Error> {
    match class.as_str() {
        Some(class) => Ok(class.to_owned()),
        None => Err(unsupported("resolve_class on content that is not text")),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// web_block (U4a, plan M4 S14): `utils/jinja_globals.py:web_block`/`web_blocks` ->
// `website/doctype/web_page/web_page.py:get_web_blocks_html` -> `extract_script_and_style_tags`.

/// The template of the Web Template "Standard Footer" (`website/web_template/standard_footer`, `standard=1`, `type`
/// Footer): `WebTemplate.get_template(standard=True)` reads this file.
const STANDARD_FOOTER_TEMPLATE: &str =
    "frappe/website/web_template/standard_footer/standard_footer.html";

/// The scripts and styles already printed per Web Template during one render (`frappe.flags.web_block_scripts` and
/// `web_block_styles`, deduplicated across `web_block` calls).
#[derive(Debug, Default)]
struct WebBlockFlags {
    scripts: Vec<String>,
    styles: Vec<String>,
}

/// `jinja_globals.web_block(template, values=None, **kwargs)` for one block. Only the Web Template "Standard
/// Footer" (block `footer` of `templates/base.html`) is ported; "Standard Navbar" (block `navbar`, on `/login` only
/// if `show_language_picker`) and other Web Templates as `navbar_template`/`footer_template` are answered with D-4
/// (STUB S-WWW-02).
fn web_block(
    state: &mut State,
    template: &str,
    values: Option<Value>,
    kwargs: &[(String, Value)],
) -> Result<Value, Error> {
    if template != "Standard Footer" {
        // STUB S-WWW-02: Web Templates other than Standard Footer (Standard Navbar, custom templates).
        return Err(unsupported(format!("web_block {template}")));
    }
    // `options = {"template": template, "values": values}; options.update(kwargs)`; `doc` is a Web Page Block with
    // defaults, then `doc.update(block)`.
    let values = match values {
        Some(v) if !v.is_none() && !v.is_undefined() => v,
        _ => Value::from(IndexMap::<Value, Value>::new()),
    };
    let mut block: IndexMap<Value, Value> = IndexMap::new();
    for (k, v) in [
        ("doctype", Value::from("Web Page Block")),
        ("web_template", Value::from(template)),
        ("web_template_values", values.clone()),
        ("add_top_padding", Value::from(1)),
        ("add_bottom_padding", Value::from(1)),
        ("add_container", Value::from(1)),
        ("hide_block", Value::from(0)),
        ("css_class", Value::from("")),
        ("template", Value::from(template)),
        ("values", values.clone()),
    ] {
        block.insert(Value::from(k), v);
    }
    for (k, v) in kwargs {
        block.insert(Value::from(k.as_str()), v.clone());
    }
    // `WebTemplate.render(values)`: `values.update({"values": values})`, then `frappe.render_template`. Upstream's
    // Jinja globals (`frappe`, the render language) come along from the page context.
    let mut ctx: IndexMap<Value, Value> = IndexMap::new();
    if let Ok(it) = values.try_iter() {
        for k in it {
            let v = values.get_item(&k).unwrap_or_default();
            ctx.insert(k, v);
        }
    }
    ctx.insert(Value::from("values"), values.clone());
    for global in ["frappe", LANG_VAR] {
        let key = Value::from(global);
        if !ctx.contains_key(&key)
            && let Some(v) = state.lookup(global)
        {
            ctx.insert(key, v);
        }
    }
    let env = state.env();
    let web_template_html = env
        .get_template(STANDARD_FOOTER_TEMPLATE)?
        .render(Value::from(ctx))?;
    let mut wrap: IndexMap<Value, Value> = IndexMap::new();
    wrap.insert(Value::from("web_block"), Value::from(block));
    wrap.insert(
        Value::from("web_template_html"),
        Value::from(web_template_html),
    );
    wrap.insert(Value::from("web_template_type"), Value::from("Footer"));
    if let Some(lang) = state.lookup(LANG_VAR) {
        wrap.insert(Value::from(LANG_VAR), lang);
    }
    let rendered = env
        .get_template("templates/includes/web_block.html")?
        .render(Value::from(wrap))?;
    let out = soup::extract_script_and_style_tags(&rendered);
    let mut html = out.html;
    let flags = state.get_or_insert_extension_with(WebBlockFlags::default);
    if !flags.scripts.iter().any(|t| t == template) {
        for s in &out.scripts {
            html.push_str(&format!(
                "<script data-web-template='{template}'>{}</script>",
                s.as_deref().unwrap_or("None")
            ));
        }
        flags.scripts.push(template.to_owned());
    }
    if !flags.styles.iter().any(|t| t == template) {
        for s in &out.styles {
            html.push_str(&format!(
                "<style data-web-template='{template}'>{}</style>",
                s.as_deref().unwrap_or("None")
            ));
        }
        flags.styles.push(template.to_owned());
    }
    Ok(Value::from(html))
}

/// `website_settings.py:modify_header_footer_items(items)`: every Top Bar Item row (`top_bar_items` or
/// `footer_items`, ordered by `idx`) gets empty `child_items`, then every row with a `parent_label` is added to
/// the `child_items` of the first row (list order, child rows included) that has the same `label`. The returned
/// list still contains all rows. Upstream links the same object (which can be a cycle if `label == parent_label`);
/// here the `child_items` of a child are cut at the second level, enough for the footer and navbar templates, which
/// only read one and two levels.
pub fn modify_header_footer_items(items: &[serde_json::Map<String, Json>]) -> Vec<Json> {
    let label = |m: &serde_json::Map<String, Json>, k: &str| -> Option<Json> {
        m.get(k).filter(|v| !v.is_null()).cloned()
    };
    // The parent index per row (the first row whose label equals parent_label).
    let parent_of: Vec<Option<usize>> = items
        .iter()
        .map(|item| {
            let parent = label(item, "parent_label").filter(karat_core::pystr::truthy)?;
            items
                .iter()
                .position(|top| top.get("label").cloned().unwrap_or(Json::Null) == parent)
        })
        .collect();
    let children = |i: usize| -> Vec<usize> {
        (0..items.len())
            .filter(|&c| parent_of[c] == Some(i))
            .collect()
    };
    let with_children = |i: usize, kids: Vec<Json>| -> Json {
        let mut m = items[i].clone();
        m.insert("child_items".into(), Json::Array(kids));
        Json::Object(m)
    };
    (0..items.len())
        .map(|i| {
            let kids = children(i)
                .into_iter()
                .map(|c| {
                    let grandkids = children(c)
                        .into_iter()
                        .map(|g| with_children(g, Vec::new()))
                        .collect();
                    with_children(c, grandkids)
                })
                .collect();
            with_children(i, kids)
        })
        .collect()
}

use karat_core::html::soup;

#[cfg(test)]
mod tests {
    use super::*;

    /// A Top Bar Item row for tests (the dict shape of an upstream child document).
    fn tbi(
        i: i64,
        label: &str,
        parent: Option<&str>,
        url: Option<&str>,
        right: i64,
        nt: i64,
    ) -> serde_json::Map<String, Json> {
        let v = serde_json::json!({
            "name": format!("tbi-{i}"), "idx": i, "label": label, "parent_label": parent, "url": url,
            "right": right, "open_in_new_tab": nt, "parent": "Website Settings", "parentfield": "footer_items",
            "parenttype": "Website Settings", "doctype": "Top Bar Item",
        });
        v.as_object().cloned().unwrap_or_default()
    }

    /// U4a (S14): `web_block("Standard Footer", values=..., add_container=0, ...)` for a filled Website Settings
    /// context (copyright, address, logo, `footer_powered`, grouped `footer_items`, left/right, missing parent, no
    /// URL, empty label, seven children) is byte for byte the same as the oracle. Golden: `jinja_globals.web_block` in
    /// the oracle container with `modify_header_footer_items` on the same `frappe._dict` (without writing to the DB).
    #[test]
    fn web_block_footer_golden_oracle() {
        let apps = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/assets");
        if !apps
            .join("frappe/frappe/templates/includes/footer/footer.html")
            .is_file()
            || !assets.join("assets.json").is_file()
        {
            eprintln!("var/apps or var/assets does not exist (make karat-env), skipped");
            return;
        }
        let www = build(
            AppFiles::new(apps),
            &assets.into(),
            &["frappe".into(), "karat_fixtures".into()],
        )
        .unwrap();
        type Case = (&'static str, (Json, Vec<serde_json::Map<String, Json>>));
        let cases: Vec<Case> = vec![
            (
                "lengkap",
                (
                    serde_json::json!({"copyright": "Karat & Co <b>2026</b>", "footer_address": "Jl. Uji 1<br>Jakarta &amp; sekitarnya", "footer_logo": "/files/logo.png", "footer_powered": "<a href='/x' class=\"b a\">Dibuat</a>"}),
                    vec![
                        tbi(1, "Produk", None, None, 0, 0),
                        tbi(
                            2,
                            "Karat",
                            Some("Produk"),
                            Some("https://karat.test/a?b=1&c=2"),
                            0,
                            1,
                        ),
                        tbi(3, "Dokumen", Some("Produk"), Some("/docs"), 0, 0),
                        tbi(4, "Tentang", None, Some("/about"), 0, 0),
                        tbi(5, "Kontak", None, Some("mailto:a@b.c"), 1, 1),
                        tbi(6, "Yatim", Some("Hilang"), Some("/y"), 0, 0),
                        tbi(7, "Tanpa URL", None, None, 0, 0),
                        tbi(8, "", None, Some("/kosong"), 0, 0),
                    ],
                ),
            ),
            (
                "copyright",
                (serde_json::json!({"copyright": "Karat"}), vec![]),
            ),
            (
                "alamat",
                (serde_json::json!({"footer_address": "Alamat saja"}), vec![]),
            ),
            (
                "tujuh_anak",
                (
                    serde_json::json!({}),
                    std::iter::once(tbi(1, "Grup", None, None, 0, 0))
                        .chain((2..9).map(|i| {
                            tbi(
                                i,
                                &format!("Anak {i}"),
                                Some("Grup"),
                                Some(&format!("/a{i}")),
                                0,
                                0,
                            )
                        }))
                        .collect(),
                ),
            ),
            (
                "kanan",
                (
                    serde_json::json!({}),
                    vec![
                        tbi(1, "Kiri", None, Some("/kiri"), 0, 0),
                        tbi(2, "Kanan", None, Some("/kanan"), 1, 0),
                    ],
                ),
            ),
        ];
        let golden: Vec<(&str, &str)> = vec![
            (
                "lengkap",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"><div>\n<img alt=\"Footer Logo\" class=\"footer-logo\" src=\"/files/logo.png\"/>\n</div></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-grouped-links\">\n<div class=\"row\">\n<div class=\"col-sm-2 footer-group\">\n<div data-label=\"Produk\">\n<h5 class=\"footer-group-label\">Produk</h5>\n<ul class=\"footer-group-links list-unstyled\"><li class=\"footer-child-item\" data-label=\"Karat\">\n<a href=\"https://karat.test/a?b=1&amp;c=2\" rel=\"noreferrer\" target=\"_blank\">Karat</a>\n</li><li class=\"footer-child-item\" data-label=\"Dokumen\">\n<a href=\"/docs\" rel=\"noreferrer\">Dokumen</a>\n</li></ul>\n</div>\n</div>\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\">\n<a class=\"footer-link\" href=\"/about\" rel=\"noreferrer\">Tentang</a>\n<a class=\"footer-link\" href=\"None\" rel=\"noreferrer\">Tanpa URL</a>\n</div>\n<div class=\"footer-col-right col-sm-6\">\n<a class=\"footer-link\" href=\"/mailto:a@b.c\" rel=\"noreferrer\" target=\"_blank\">Kontak</a>\n</div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n\t\t\t\n\t\t\t© Karat &amp; Co <b>2026</b>\n<br/>\n\t\t\tJl. Uji 1<br/>Jakarta &amp; sekitarnya\n\t\t\t\n\t\t</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n<a class=\"b a\" href=\"/x\">Dibuat</a>\n</div>\n</div>\n</div>\n</div>\n</footer>",
            ),
            (
                "copyright",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\"></div>\n<div class=\"footer-col-right col-sm-6\"></div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n\t\t\t\n\t\t\t© Karat\n\t\t\t\n\t\t\t\n\t\t</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>",
            ),
            (
                "alamat",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\"></div>\n<div class=\"footer-col-right col-sm-6\"></div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n\t\t\t\n\t\t\t\n\t\t\t\n\t\t\tAlamat saja\n\t\t\t\n\t\t</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>",
            ),
            (
                "tujuh_anak",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-grouped-links\">\n<div class=\"row\">\n<div class=\"col-sm-4 footer-group\">\n<div data-label=\"Grup\">\n<h5 class=\"footer-group-label\">Grup</h5>\n<ul class=\"footer-group-links list-unstyled\"><li class=\"footer-child-item\" data-label=\"Anak 2\">\n<a href=\"/a2\" rel=\"noreferrer\">Anak 2</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 3\">\n<a href=\"/a3\" rel=\"noreferrer\">Anak 3</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 4\">\n<a href=\"/a4\" rel=\"noreferrer\">Anak 4</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 5\">\n<a href=\"/a5\" rel=\"noreferrer\">Anak 5</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 6\">\n<a href=\"/a6\" rel=\"noreferrer\">Anak 6</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 7\">\n<a href=\"/a7\" rel=\"noreferrer\">Anak 7</a>\n</li><li class=\"footer-child-item\" data-label=\"Anak 8\">\n<a href=\"/a8\" rel=\"noreferrer\">Anak 8</a>\n</li></ul>\n</div>\n</div>\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\"></div>\n<div class=\"footer-col-right col-sm-6\"></div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>",
            ),
            (
                "kanan",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-grouped-links\">\n<div class=\"row\">\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\">\n<a class=\"footer-link\" href=\"/kiri\" rel=\"noreferrer\">Kiri</a>\n</div>\n<div class=\"footer-col-right col-sm-6\">\n<a class=\"footer-link\" href=\"/kanan\" rel=\"noreferrer\">Kanan</a>\n</div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>",
            ),
        ];
        let vars = crate::www::RenderVars {
            user: "Guest".into(),
            lang: "en".into(),
            socketio_port: None,
        };
        for (name, (ctx, rows)) in cases {
            let mut map = ctx.as_object().cloned().unwrap_or_default();
            map.insert(
                "footer_items".into(),
                Json::Array(modify_header_footer_items(&rows)),
            );
            let value = crate::www::template_context(&vars, &map);
            let html = www
                .env
                .render_str(
                    "{{ web_block('Standard Footer', values=dict(_context_dict), add_container=0, add_top_padding=0, add_bottom_padding=0) }}",
                    value,
                )
                .unwrap();
            let want = golden
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, h)| *h)
                .unwrap();
            assert_eq!(html, want, "{name}");
        }
    }

    /// Review G3 C-1: the Standard Footer web block with a `footer_address` nested 20,000 levels deep (Website Settings
    /// `address`) is rendered in a thread with a 2 MiB stack (the tokio worker default; before the fix it aborted at
    /// 5,000).
    #[test]
    fn web_block_footer_deeply_nested_address() {
        let apps = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
        let assets = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/assets");
        if !apps
            .join("frappe/frappe/templates/includes/footer/footer.html")
            .is_file()
            || !assets.join("assets.json").is_file()
        {
            eprintln!("var/apps or var/assets does not exist (make karat-env), skipped");
            return;
        }
        let html = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let www = build(
                    AppFiles::new(apps),
                    &assets.into(),
                    &["frappe".into(), "karat_fixtures".into()],
                )
                .unwrap();
                let vars = crate::www::RenderVars {
                    user: "Guest".into(),
                    lang: "en".into(),
                    socketio_port: None,
                };
                let mut map = serde_json::Map::new();
                map.insert(
                    "footer_address".into(),
                    Json::String("<div>".repeat(20_000)),
                );
                map.insert("footer_items".into(), Json::Array(Vec::new()));
                let value = crate::www::template_context(&vars, &map);
                www.env
                    .render_str(
                        "{{ web_block('Standard Footer', values=dict(_context_dict), add_container=0, add_top_padding=0, add_bottom_padding=0) }}",
                        value,
                    )
                    .unwrap()
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(
            html.starts_with("<footer class=\"web-footer\">"),
            "{}",
            &html[..80]
        );
        assert_eq!(html.matches("<div>").count(), 20_000);
        assert!(html.ends_with("</footer>"));
    }

    /// `modify_header_footer_items`: children are linked to the first row with the same label (other child rows
    /// included), all rows stay in the list, `child_items` is empty for rows without children.
    #[test]
    fn nested_header_footer_items() {
        let rows = vec![
            tbi(1, "A", None, None, 0, 0),
            tbi(2, "B", Some("A"), None, 0, 0),
            tbi(3, "C", Some("B"), None, 0, 0),
            tbi(4, "D", Some("Z"), None, 0, 0),
        ];
        let out = modify_header_footer_items(&rows);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0]["child_items"][0]["label"], "B");
        assert_eq!(out[0]["child_items"][0]["child_items"][0]["label"], "C");
        assert_eq!(out[1]["child_items"][0]["label"], "C");
        assert_eq!(out[2]["child_items"], serde_json::json!([]));
        assert_eq!(out[3]["child_items"], serde_json::json!([]));
    }

    #[test]
    fn icons_html_exact() {
        assert_eq!(
            icons_html("/a.svg"),
            "<script type=\"text/javascript\">fetch(`/a.svg?v=${window._version_number}`, {credentials: \"same-origin\"}).then((r) => r.text()).then((svg) => {let c = document.getElementById(\"all-symbols\"); c.insertAdjacentHTML(\"beforeend\", svg);});</script>"
        );
    }

    #[test]
    fn resolve_class_like_jinja_globals() {
        let v = Value::from(Serde(
            serde_json::json!([{"a": true, "b": false, "c": 1}, "x"]),
        ));
        let text = |v: Value| resolve_class(Rest(vec![v])).map(|v| v.to_string());
        assert_eq!(text(v).unwrap(), "a c x");
        assert_eq!(text(Value::from(())).unwrap(), "");
        assert_eq!(text(Value::from("k")).unwrap(), "k");
    }

    /// Loaded templates are recorded with their mtime; a changed mtime or a missing file = not fresh
    /// (counterpart of `uptodate()` of Jinja2 `auto_reload`).
    #[test]
    fn template_sources_recorded_and_checked() {
        let root = std::env::temp_dir().join(format!("karat-www-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("app_x/app_x/templates");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.html");
        std::fs::write(&f, "A").unwrap();
        let files = AppFiles::new(&root);
        let sources = SourceFiles::default();
        let apps = vec!["app_x".to_owned()];
        assert_eq!(
            load(&files, &sources, &apps, "templates/a.html").unwrap(),
            Some("A".into())
        );
        assert_eq!(
            load(&files, &sources, &apps, "app_x/templates/a.html").unwrap(),
            Some("A".into())
        );
        assert_eq!(
            load(&files, &sources, &apps, "templates/nope.html").unwrap(),
            None
        );
        assert_eq!(sources.len(), 1, "the same path is recorded once");
        assert!(sources.is_fresh());
        std::fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000))
            .unwrap();
        assert!(!sources.is_fresh());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn template_apps_from_the_back() {
        assert_eq!(
            template_apps(&["frappe".into(), "karat_fixtures".into()]),
            ["karat_fixtures", "frappe"]
        );
        assert_eq!(template_apps(&[]), ["frappe"]);
    }
}
