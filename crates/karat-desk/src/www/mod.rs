//! Halaman web (FR-DESK-1, docs/m1/www.md): `/login`, `/desk`, `/desk/*`, `/website_script.js`, dan redirect
//! `website_redirects`. Port `frappe/website/serve.py:get_response`, `website/path_resolver.py:PathResolver`,
//! `website/page_renderers/template_page.py:TemplatePage`, dan `www/{login,desk,website_script}.py`.
//!
//! Template upstream dirender minijinja dari source app (D-3, D-10 SPEC, [`env`]). Routing statis: hanya
//! endpoint di atas yang punya renderer; path website lain dijawab D-4 (`S-WWW-01`). Aset `/assets/**` dan
//! perilaku nginx lain ada di `karat_http::nginx`.

pub mod assets;
pub mod desk;
pub mod env;
pub mod login;
pub mod page;
pub mod redirect;
pub mod settings;
pub mod urlparse;
pub mod website_script;

pub use env::{BootJson, WwwEnv, WwwError};
pub use page::{Page, PreloadAssets};

use axum::response::Response;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::{Registry, WebMatch};
use minijinja::value::{Kwargs, Serde, Value};
use serde_json::{Map, Value as Json};

/// Daftarkan renderer website untuk semua path GET/HEAD/POST di luar `/api` (cabang
/// `website.serve.get_response` di `app.py:application`).
pub fn register(reg: &mut Registry) {
    reg.web(WebMatch::Any, serve);
}

fn serve(ctx: &mut Ctx) -> BoxFuture<'_, Result<Response, FrappeError>> {
    Box::pin(async move { Ok(resolve(ctx).await?.into_response()) })
}

/// `PathResolver.path`: `path.strip("/ ")`.
pub fn strip_path(path: &str) -> &str {
    path.trim_matches(|c| c == '/' || c == ' ')
}

/// `website/serve.py:get_response` + `PathResolver.resolve` untuk endpoint yang di-port.
pub async fn resolve(ctx: &mut Ctx) -> FrappeResult<Page> {
    let path = strip_path(&ctx.request.path).to_owned();
    // "WARN: Hardcoded for better performance".
    if path == "desk" || path.starts_with("desk/") {
        return desk::render(ctx, "desk").await;
    }
    // Cache `website_404` Redis tidak ada (D-1).
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(page) = redirect::resolve_redirect(ctx, &hooks, &path).await? {
        return Ok(page);
    }
    if !hooks.list("website_path_resolver").is_empty() {
        // STUB S-WWW-01 (hook website_path_resolver tidak dipakai frappe maupun karat_fixtures).
        return Err(ctx.not_implemented("hook website_path_resolver"));
    }
    let endpoint = resolve_path(ctx, &path).await?;
    match endpoint.as_str() {
        "login" => login::render(ctx, &endpoint).await,
        "website_script.js" => website_script::render(ctx, &endpoint).await,
        "desk" => desk::render(ctx, "desk").await,
        // STUB S-WWW-01: renderer website lain (StaticPage, WebFormPage, DocumentPage, TemplatePage umum,
        // PrintPage, ListPage, NotFoundPage) belum di-port.
        _ => Err(ctx.not_implemented(format!("halaman web /{endpoint}"))),
    }
}

/// `path_resolver.py:resolve_path` untuk endpoint M1: `""`/`index` -> `get_home_page()`, akhiran `.html`
/// dibuang. `resolve_from_map` (`website_route_rules`) hanya memetakan path ke endpoint yang belum di-port
/// (`me`, `Help Article`, `studio`, `flow`), jadi tidak mengubah endpoint yang dilayani di sini.
async fn resolve_path(ctx: &mut Ctx, path: &str) -> FrappeResult<String> {
    let mut path = if path.is_empty() { "index" } else { path }.to_owned();
    if let Some(stem) = path.strip_suffix(".html") {
        path = stem.to_owned();
    }
    if path == "index" {
        path = get_home_page(ctx).await?;
    }
    Ok(path)
}

/// `website/utils.py:get_home_page` untuk Guest: hook home page app terpasang, lalu Website Settings
/// `home_page`, lalu `"login"`. User login: D-4 (`S-WWW-08`).
async fn get_home_page(ctx: &mut Ctx) -> FrappeResult<String> {
    if !ctx.is_guest() {
        // STUB S-WWW-08: home page user login (role home page, Portal Settings, default_workspace).
        return Err(ctx.not_implemented("home page untuk user login"));
    }
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    for hook in [
        "get_website_user_home_page",
        "website_user_home_page",
        "role_home_page",
        "home_page",
    ] {
        if hooks.get(hook).is_some() {
            // STUB S-WWW-08: hook home page (tidak ada di frappe maupun karat_fixtures).
            return Err(ctx.not_implemented(format!("hook {hook}")));
        }
    }
    let ws = settings::website_settings(ctx).await?;
    let home = ws
        .get_str("home_page")
        .filter(|s| !s.is_empty())
        .unwrap_or("login");
    Ok(home.trim_matches('/').to_owned())
}

/// Nilai request yang dibaca template di luar konteks halaman: namespace `frappe` (`session.user`,
/// `socketio_port`, `lang`) dan `frappe.local.lang` untuk `is_rtl`.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderVars {
    pub user: String,
    pub lang: String,
    /// `frappe.conf.socketio_port`.
    pub socketio_port: Option<Json>,
}

impl RenderVars {
    pub fn from_ctx(ctx: &Ctx) -> Self {
        Self {
            user: ctx.user.clone(),
            lang: ctx.lang.clone(),
            socketio_port: ctx.site.config.get("socketio_port").cloned(),
        }
    }
}

/// Konteks template: nilai JSON konteks halaman, `boot` sebagai [`BootJson`], namespace `frappe`, salinan
/// `_context_dict`, dan bahasa request untuk `is_rtl`.
pub fn template_context(vars: &RenderVars, map: &Map<String, Json>) -> Value {
    let mut m: IndexMap<Value, Value> = IndexMap::new();
    for (k, v) in map {
        let value = if k == "boot" {
            Value::from_object(BootJson(v.clone()))
        } else {
            Value::from(Serde(v))
        };
        m.insert(Value::from(k.as_str()), value);
    }
    let context_dict = Value::from(m.clone());
    m.insert(Value::from("_context_dict"), context_dict);
    m.insert(Value::from("frappe"), frappe_namespace(vars));
    m.insert(Value::from(env::LANG_VAR), Value::from(vars.lang.as_str()));
    Value::from(m)
}

/// Bagian `utils/safe_exec.py:render_safe_globals()["frappe"]` yang dipakai template M1.
fn frappe_namespace(vars: &RenderVars) -> Value {
    let mut utils: IndexMap<Value, Value> = IndexMap::new();
    utils.insert(
        Value::from("orjson_dumps"),
        Value::from_function(
            |v: Value, kwargs: Kwargs| -> Result<Value, minijinja::Error> {
                let _: Option<Value> = kwargs.get("default")?;
                let _: Option<Value> = kwargs.get("option")?;
                kwargs.assert_all_used()?;
                env::orjson_dumps_value(&v)
            },
        ),
    );
    utils.insert(
        Value::from("ceil"),
        Value::from_function(|v: f64| -> i64 { v.ceil() as i64 }),
    );
    let mut session: IndexMap<Value, Value> = IndexMap::new();
    session.insert(Value::from("user"), Value::from(vars.user.as_str()));
    let mut ns: IndexMap<Value, Value> = IndexMap::new();
    ns.insert(Value::from("session"), Value::from(session));
    ns.insert(
        Value::from("socketio_port"),
        vars.socketio_port
            .as_ref()
            .map_or_else(|| Value::from(()), |v| Value::from(Serde(v))),
    );
    ns.insert(Value::from("utils"), Value::from(utils));
    ns.insert(Value::from("json_handler"), Value::from(()));
    ns.insert(Value::from("lang"), Value::from(vars.lang.as_str()));
    Value::from(ns)
}

/// `base_template_page.py:add_csrf_token`: ganti `<!-- csrf_token -->` bila sesi punya data. Python f-string:
/// token None (Guest) tercetak `"None"`.
pub fn add_csrf_token(ctx: &Ctx, html: String) -> String {
    let Some(session) = karat_auth::session(ctx) else {
        return html;
    };
    if session.data.is_empty() {
        return html;
    }
    let token = karat_auth::csrf_token(ctx).unwrap_or_else(|| "None".to_owned());
    html.replace(
        "<!-- csrf_token -->",
        &format!("<script>frappe.csrf_token = \"{token}\";</script>"),
    )
}

/// Argumen query pertama (`request.args.get(name)`).
pub fn query_arg(ctx: &Ctx, name: &str) -> Option<String> {
    karat_http::form::parse_qsl(&ctx.request.query)
        .into_iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_path_seperti_python() {
        assert_eq!(strip_path("/desk/"), "desk");
        assert_eq!(strip_path("/ login "), "login");
        assert_eq!(strip_path("//"), "");
        assert_eq!(strip_path("/desk/kt-simple"), "desk/kt-simple");
    }
}
