//! Lingkungan Jinja Frappe di minijinja (www §2.8, §5.4, §7.2; D-10 SPEC).
//!
//! Padanan `frappe/utils/jinja.py:_get_jenv` + `get_jenv`:
//!
//! - template upstream dibaca dari source app (`KARAT_APPS`, D-3) dengan loader seperti `_get_jloader`:
//!   `PrefixLoader({app: PackageLoader(app, ".")})` lalu `PackageLoader` per app, app terpasang dari belakang
//!   (karat_fixtures, lalu frappe);
//! - tanpa autoescape (Jinja2 `autoescape=False`), undefined lunak (`DebugUndefined` hanya beda saat
//!   mencetak variabel yang hilang; HTML M1 tidak pernah begitu), `keep_trailing_newline=False`;
//! - method Python (`.lower()`, `.format()`, `.get()`, ...) lewat `minijinja_contrib::pycompat`;
//! - filter Frappe (`set_filters`: `json`, `len`, `int`, `str`, `flt`; hook `jinja`: `abs_url`) dan fungsi
//!   `frappe.utils.jinja_globals` (`include_script`, `include_style`, `include_icons`, `bundled_asset`,
//!   `is_rtl`, `resolve_class`, `web_block`), `_` (`frappe._`).
//!
//! Satu override: `templates/web.html` (macro yang berisi `{% block %}` di-inline, ditolak minijinja).
//! State per render (`frappe.local.preload_assets`) disimpan sebagai extension `State`, bukan global.

use super::assets::{AssetManifest, RTL_LANGUAGES};
use super::page::PreloadAssets;
use karat_core::{AppFiles, Ctx, FrappeError};
use minijinja::value::{Kwargs, Object, Rest, Serde, Value};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, State, UndefinedBehavior};
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Override Karat untuk `templates/web.html` (docs/m1/www.md §5.4).
const WEB_HTML: &str = include_str!("../../templates/web.html");

/// Awalan detail error minijinja untuk fitur yang belum didukung (diterjemahkan ke D-4).
const UNSUPPORTED: &str = "karat-unsupported:";

/// Nama variabel konteks tersembunyi berisi `frappe.local.lang` (dibaca `is_rtl`, `bundled_asset`).
pub const LANG_VAR: &str = "__karat_lang";

/// Footer standar (`web_block("Standard Footer")`) seperti keluaran oracle setelah normalisasi BeautifulSoup
/// (www §5.2, 664 byte). STUB S-WWW-02.
const STANDARD_FOOTER: &str = "<footer class=\"web-footer\">\n<div class=\"container\">\n<div class=\"footer-logo-extension\">\n<div class=\"row\">\n<div class=\"text-left col-md-6\"></div>\n<div class=\"text-right col-md-6\">\n</div>\n</div>\n</div>\n<div class=\"footer-links\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6\"></div>\n<div class=\"footer-col-right col-sm-6\"></div>\n</div>\n</div>\n<div class=\"footer-info\">\n<div class=\"row\">\n<div class=\"footer-col-left col-sm-6 col-12\">\n</div>\n<div class=\"footer-col-right col-sm-6 col-12 footer-powered\">\n\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>";

/// Template yang dipakai halaman M1; dikompilasi saat lingkungan dibuat supaya rusak terdeteksi lebih awal.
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
    /// Error render menjadi exception request: fitur yang belum didukung -> D-4 (501), selain itu 500.
    pub fn into_frappe(self, ctx: &mut Ctx) -> FrappeError {
        match self {
            WwwError::Unsupported(feature) => ctx.not_implemented(feature),
            WwwError::Template(e) => match unsupported_feature(&e) {
                Some(feature) => ctx.not_implemented(feature),
                None => {
                    tracing::error!(error = %format!("{e:#}"), "render template gagal");
                    FrappeError::internal(format!("{e:#}"))
                }
            },
            other => FrappeError::internal(other),
        }
    }
}

/// Fitur D-4 yang dilempar fungsi template ([`unsupported`]), dicari di rantai error minijinja.
fn unsupported_feature(err: &minijinja::Error) -> Option<String> {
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

/// Error minijinja untuk fitur yang belum didukung Karat M1.
pub fn unsupported(feature: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorKind::InvalidOperation,
        format!("{UNSUPPORTED}{feature}"),
    )
}

/// Lingkungan Jinja satu site.
pub struct WwwEnv {
    env: Environment<'static>,
    pub manifest: Arc<AssetManifest>,
}

impl std::fmt::Debug for WwwEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WwwEnv").finish_non_exhaustive()
    }
}

/// `_get_jloader`: urutan app untuk mencari template (`template_apps` hook kosong -> app terpasang dari
/// belakang, frappe dijamin ada).
pub fn template_apps(installed: &[String]) -> Vec<String> {
    let mut apps: Vec<String> = installed.iter().rev().cloned().collect();
    if !apps.iter().any(|a| a == "frappe") {
        apps.push("frappe".into());
    }
    apps
}

/// `jinja2.loaders.split_template_path` lalu baca dari paket app. Path dengan `..` tidak ditemukan.
fn read_template(files: &AppFiles, app: &str, rel: &str) -> Result<Option<String>, Error> {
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
    match files.read_to_string(app, &rel.join("/")) {
        Ok(found) => Ok(found),
        Err(karat_core::apps::AppFilesError::Escape(_)) => Ok(None),
        Err(e) => Err(Error::new(ErrorKind::TemplateNotFound, e.to_string())),
    }
}

/// Loader `ChoiceLoader([PrefixLoader, PackageLoader...])`.
fn load(files: &AppFiles, apps: &[String], name: &str) -> Result<Option<String>, Error> {
    if let Some((prefix, rest)) = name.split_once('/')
        && apps.iter().any(|a| a == prefix)
        && let Some(src) = read_template(files, prefix, rest)?
    {
        return Ok(Some(src));
    }
    for app in apps {
        if let Some(src) = read_template(files, app, name)? {
            return Ok(Some(src));
        }
    }
    Ok(None)
}

/// `frappe.local.lang` dari konteks render.
fn render_lang(state: &State) -> String {
    state
        .lookup(LANG_VAR)
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "en".to_owned())
}

/// `jinja_globals.is_rtl(rtl=None)`.
fn is_rtl_lang(lang: &str) -> bool {
    RTL_LANGUAGES.contains(&lang)
}

/// Argumen `preload` (posisional atau kata kunci), default True.
fn preload_arg(positional: Option<Value>, kwargs: &Kwargs) -> Result<bool, Error> {
    let kw: Option<Value> = kwargs.get("preload")?;
    Ok(positional.or(kw).is_none_or(|v| v.is_true()))
}

/// `include_icons`: satu baris persis seperti `jinja_globals.py` (penggabungan string, bukan f-string).
pub fn icons_html(path: &str) -> String {
    let mut s = String::from("<script type=\"text/javascript\">fetch(`");
    s.push_str(path);
    s.push_str("?v=${window._version_number}`, {credentials: \"same-origin\"}).then((r) => r.text()).then((svg) => {let c = document.getElementById(\"all-symbols\"); c.insertAdjacentHTML(\"beforeend\", svg);});</script>");
    s
}

/// `frappe.utils.orjson_dumps(obj, default=frappe.json_handler)` untuk template: [`BootJson`] ditulis langsung
/// (tipe int/float/null dan urutan key terjaga), nilai lain lewat serialisasi minijinja.
pub fn orjson_dumps_value(v: &Value) -> Result<Value, Error> {
    if let Some(boot) = v.downcast_object_ref::<BootJson>() {
        return Ok(Value::from_safe_string(karat_core::json::orjson_dumps(
            &boot.0,
        )));
    }
    let json: Json = serde_json::to_value(v).map_err(|e| {
        Error::new(
            ErrorKind::InvalidOperation,
            "orjson_dumps: nilai tidak bisa diserialisasi",
        )
        .with_source(e)
    })?;
    Ok(Value::from_safe_string(karat_core::json::orjson_dumps(
        &json,
    )))
}

/// Boot (`frappe.boot`) sebagai objek template tanpa konversi bolak-balik (www §7.3).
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
    /// Bangun lingkungan untuk source app `files` dengan urutan app `apps` (lihat [`template_apps`]).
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
        env.set_loader(move |name| load(&files, &apps, name));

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
                // include_style memanggil bundled_asset(path) tanpa rtl: is_rtl(None) membaca bahasa request.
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
        // frappe._ : identitas untuk bahasa tanpa katalog (STUB S-WWW-03).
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
            |template: String, values: Option<Value>, kwargs: Kwargs| -> Result<Value, Error> {
                for k in ["add_container", "add_top_padding", "add_bottom_padding"] {
                    let _: Option<Value> = kwargs.get(k)?;
                }
                let kw: Option<Value> = kwargs.get("values")?;
                kwargs.assert_all_used()?;
                web_block(&template, values.or(kw))
            },
        );
        env.add_function(
            "karat_unsupported",
            |feature: String| -> Result<Value, Error> { Err(unsupported(feature)) },
        );
        env.add_filter("abs_url", |path: Value| -> Value {
            match path.as_str() {
                Some(s) if !s.is_empty() => Value::from(super::assets::abs_url(s)),
                // abs_url(None/"") mengembalikan None.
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
                    "json: nilai tidak bisa diserialisasi",
                )
                .with_source(e)
            })?;
            Ok(Value::from(karat_core::json::as_json(&json)))
        });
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

        let www = Self { env, manifest };
        for name in M1_TEMPLATES {
            www.env.get_template(name)?;
        }
        Ok(www)
    }

    /// Render template `name` dengan konteks `ctx`; kembalikan HTML dan `preload_assets`.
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

    /// `frappe.get_template(path).render()` tanpa konteks (mis. `signup_form_template` di `login.py`).
    pub fn render_bare(&self, name: &str, lang: &str) -> Result<String, WwwError> {
        let tmpl = self.env.get_template(name)?;
        Ok(tmpl.render(minijinja::context! { __karat_lang => lang })?)
    }

    /// Lingkungan untuk site request ini (dibuat sekali per site, D-1).
    // STUB S-WWW-13: template, assets.json, dan assets-rtl.json dimuat sekali per site per proses.
    pub async fn for_ctx(ctx: &mut Ctx) -> Result<Arc<WwwEnv>, FrappeError> {
        let slot = ctx.site.ext.get_or_default::<WwwSlot>();
        if let Ok(guard) = slot.0.read()
            && let Some(env) = guard.as_ref()
        {
            return Ok(env.clone());
        }
        let Some(paths) = karat_http::ServerPaths::of(ctx) else {
            return Err(FrappeError::internal("ServerPaths tidak ada di ctx.ext"));
        };
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let built = build(paths.apps.clone(), paths.assets.clone(), &installed);
        let env = match built {
            Ok(env) => Arc::new(env),
            Err(e) => {
                tracing::error!(error = %e, "lingkungan template www gagal dibuat");
                return Err(e.into_frappe(ctx));
            }
        };
        match slot.0.write() {
            Ok(mut g) => *g = Some(env.clone()),
            Err(p) => *p.into_inner() = Some(env.clone()),
        }
        Ok(env)
    }
}

/// Bangun [`WwwEnv`] dari direktori proses.
pub fn build(apps: AppFiles, assets: PathBuf, installed: &[String]) -> Result<WwwEnv, WwwError> {
    let manifest = Arc::new(AssetManifest::load(&assets)?);
    WwwEnv::new(apps, template_apps(installed), manifest)
}

/// Lingkungan per site (`Site::ext`).
#[derive(Default)]
struct WwwSlot(RwLock<Option<Arc<WwwEnv>>>);

/// `jinja_globals.resolve_class(*classes)`.
fn resolve_class(args: Rest<Value>) -> Value {
    let classes: Value = if args.len() == 1 {
        args[0].clone()
    } else {
        Value::from(args.0.clone())
    };
    resolve_class_value(&classes)
}

fn resolve_class_value(classes: &Value) -> Value {
    if classes.is_none() || classes.is_undefined() {
        return Value::from("");
    }
    if classes.kind() == minijinja::value::ValueKind::Bool && !classes.is_true() {
        return Value::from("");
    }
    match classes.kind() {
        minijinja::value::ValueKind::Seq => {
            let parts: Vec<String> = classes
                .try_iter()
                .map(|it| it.map(|c| resolve_class_value(&c).to_string()).collect())
                .unwrap_or_default();
            Value::from(parts.join(" ").trim().to_owned())
        }
        minijinja::value::ValueKind::Map => {
            let mut parts = Vec::new();
            if let Ok(it) = classes.try_iter() {
                for k in it {
                    if classes.get_item(&k).is_ok_and(|v| v.is_true()) {
                        parts.push(k.to_string());
                    }
                }
            }
            Value::from(parts.join(" ").trim().to_owned())
        }
        _ => classes.clone(),
    }
}

/// `jinja_globals.web_block(template, values=None, **kwargs)`. STUB S-WWW-02: hanya "Standard Footer" dengan
/// Website Settings fixture (tanpa footer_items, copyright, alamat, logo, `footer_powered`), dicetak sebagai
/// konstanta oracle. Selain itu D-4.
fn web_block(template: &str, values: Option<Value>) -> Result<Value, Error> {
    if template != "Standard Footer" {
        return Err(unsupported(format!("web_block {template}")));
    }
    let values = values.unwrap_or_else(|| Value::from(()));
    let has = |k: &str| values.get_attr(k).is_ok_and(|v| v.is_true());
    if has("footer_items")
        || has("copyright")
        || has("footer_address")
        || has("footer_logo")
        || has("footer_powered")
    {
        return Err(unsupported(
            "web_block Standard Footer dengan isi footer Website Settings",
        ));
    }
    Ok(Value::from(STANDARD_FOOTER))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_konstanta_664_byte() {
        assert_eq!(STANDARD_FOOTER.len(), 664);
    }

    #[test]
    fn icons_html_persis() {
        assert_eq!(
            icons_html("/a.svg"),
            "<script type=\"text/javascript\">fetch(`/a.svg?v=${window._version_number}`, {credentials: \"same-origin\"}).then((r) => r.text()).then((svg) => {let c = document.getElementById(\"all-symbols\"); c.insertAdjacentHTML(\"beforeend\", svg);});</script>"
        );
    }

    #[test]
    fn resolve_class_seperti_jinja_globals() {
        let v = Value::from(Serde(
            serde_json::json!([{"a": true, "b": false, "c": 1}, "x"]),
        ));
        assert_eq!(resolve_class(Rest(vec![v])).to_string(), "a c x");
        assert_eq!(resolve_class(Rest(vec![Value::from(())])).to_string(), "");
        assert_eq!(resolve_class(Rest(vec![Value::from("k")])).to_string(), "k");
    }

    #[test]
    fn template_apps_dari_belakang() {
        assert_eq!(
            template_apps(&["frappe".into(), "karat_fixtures".into()]),
            ["karat_fixtures", "frappe"]
        );
        assert_eq!(template_apps(&[]), ["frappe"]);
    }
}
