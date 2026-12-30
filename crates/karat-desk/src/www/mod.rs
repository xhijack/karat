//! Web pages (FR-DESK-1, docs/m1/www.md, docs/m4/www.md): `/login`, `/desk`, `/desk/*`, `/website_script.js`,
//! the `website_redirects` redirects, and since M4 the pages `404`, `error`, `message`, `logout`, `me` (`/profile`)
//! with `NotFoundPage`, `NotPermittedPage`, and `ErrorPage` ([`template_page`]). Since M6 `/printview` and
//! `/<DocType>/<name>` are served by [`crate::print::page`]. A port of `frappe/website/serve.py:
//! get_response`/`handle_exception`, `website/path_resolver.py:PathResolver.resolve`/`resolve_path`/
//! `resolve_from_map`, and `www/{login,desk,website_script}.py`.
//!
//! Upstream templates are rendered by minijinja from the app source (D-3, D-10 SPEC, [`env`]). Paths that
//! another website renderer can render (Studio App, `StaticPage`, `WebFormPage`, `DocumentPage`, `TemplatePage`
//! outside the M4-D7 list, `ListPage`) are answered with D-4 (S-WWW-12, website module non-goal `SPEC.md:74`);
//! paths that no renderer can render are answered with `NotFoundPage`. The assets `/assets/**` and other nginx
//! behavior are in `karat_http::nginx`.

pub mod assets;
pub mod desk;
pub mod env;
pub mod login;
pub mod page;
pub mod redirect;
pub mod settings;
pub mod template_page;
pub mod theme;
pub mod update_password;
pub mod urlparse;
pub mod website_script;

pub use env::{BootJson, WwwEnv, WwwError};
pub use page::{Page, PreloadAssets};

use axum::response::Response;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value as DbValue};
use karat_http::response::PageRequest;
use karat_http::{Registry, WebMatch};
use karat_sdk::hooks::Hooks;
use minijinja::value::{Kwargs, Serde, Value};
use serde_json::{Map, Value as Json};
use template_page::{ErrorInit, Ported, TemplateFile};

/// Registers the website renderer for all GET/HEAD/POST paths outside `/api` (the
/// `website.serve.get_response` branch of `app.py:application`), and also `as_page` and the `ErrorPage` of
/// `app.py:handle_exception` through [`PageRequest`].
pub fn register(reg: &mut Registry) {
    reg.web(WebMatch::Any, serve);
}

fn serve(ctx: &mut Ctx) -> BoxFuture<'_, Result<Response, FrappeError>> {
    Box::pin(async move {
        let page = match karat_http::response::take_page_request(ctx) {
            None => {
                let path = ctx.request.path.clone();
                get_response(ctx, &path, None).await?
            }
            Some(PageRequest::Route {
                route,
                http_status_code,
            }) => get_response(ctx, &route, http_status_code).await?,
            Some(PageRequest::Error {
                http_status_code,
                title,
                message,
                traceback,
            }) => {
                template_page::error_page(
                    ctx,
                    ErrorInit {
                        http_status_code,
                        title: Some(title),
                        message: Some(message),
                        command: None,
                        traceback,
                    },
                )
                .await?
            }
        };
        Ok(page.into_response())
    })
}

/// `PathResolver.path`: `path.strip("/ ")`.
pub fn strip_path(path: &str) -> &str {
    path.trim_matches(|c| c == '/' || c == ' ')
}

/// The renderer chosen by `PathResolver.resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Renderer {
    /// `TemplatePage("desk")` (hardcoded, also the endpoint `desk` from `get_home_page()`).
    Desk,
    /// `RedirectPage` (`website_redirects`, `route_redirects`).
    Redirect(Page),
    /// `TemplatePage("login")`.
    Login,
    /// `TemplatePage("website_script.js")`.
    WebsiteScript,
    /// `TemplatePage` of a ported page.
    Template(Ported),
    /// `PrintPage`: DocType and document name.
    Print(String, String),
    /// `NotFoundPage(endpoint)`.
    NotFound,
}

/// `website/serve.py:get_response(path, http_status_code)`: resolve, then render; exceptions from both go to
/// [`handle_exception`]. D-4 (`NotImplementedError`) is not turned into a page, so that it stays visible as 501.
pub async fn get_response(
    ctx: &mut Ctx,
    path: &str,
    http_status_code: Option<u16>,
) -> FrappeResult<Page> {
    let mut endpoint = path.to_owned();
    let result = match resolve(ctx, path).await {
        Ok((ep, renderer)) => {
            endpoint = ep;
            render(ctx, renderer, http_status_code).await
        }
        Err(e) => Err(e),
    };
    match result {
        Ok(page) => Ok(page),
        Err(e) => handle_exception(ctx, e, &endpoint).await,
    }
}

/// `website/serve.py:handle_exception` (wrapped by `permissions.py:handle_does_not_exist_error`):
/// `PermissionError` -> `NotPermittedPage`, `PageDoesNotExistError` -> `NotFoundPage`, otherwise
/// `ErrorPage(exception=e)`.
pub async fn handle_exception(
    ctx: &mut Ctx,
    err: FrappeError,
    endpoint: &str,
) -> FrappeResult<Page> {
    if err.uncaught || err.exc == ExcType::NotImplementedError || err.exc == ExcType::Redirect {
        return Err(err);
    }
    let err = karat_http::bridge::handle_does_not_exist_error(ctx, err).await;
    if err.exc.is_a(ExcType::PermissionError) {
        return template_page::not_permitted(ctx, endpoint, &err.message).await;
    }
    if err.exc.is_a(ExcType::PageDoesNotExistError) {
        return template_page::not_found(ctx, None).await;
    }
    let init = template_page::error_init_from(ctx, &err);
    template_page::error_page(ctx, init).await
}

async fn render(
    ctx: &mut Ctx,
    renderer: Renderer,
    http_status_code: Option<u16>,
) -> FrappeResult<Page> {
    match renderer {
        Renderer::Desk => desk::render(ctx, "desk").await,
        Renderer::Redirect(page) => Ok(page),
        Renderer::Login => login::render(ctx, "login").await,
        Renderer::WebsiteScript => website_script::render(ctx, "website_script.js").await,
        Renderer::Template(p) => {
            let page = template_page::template_page(ctx, p, http_status_code).await?;
            template_page::render(ctx, page).await
        }
        Renderer::Print(doctype, name) => {
            // `PrintPage.render`: there is no file `<DocType>/<name>`, so only its arguments differ from `/printview`.
            ctx.form_dict
                .insert("doctype".into(), Json::String(doctype));
            ctx.form_dict.insert("name".into(), Json::String(name));
            let mut page =
                template_page::template_page(ctx, Ported::Printview, http_status_code).await?;
            page.file = None;
            template_page::render(ctx, page).await
        }
        Renderer::NotFound => template_page::not_found(ctx, None).await,
    }
}

/// `PathResolver.resolve` (without the `website_404` cache, DEV-32): endpoint and renderer.
async fn resolve(ctx: &mut Ctx, path: &str) -> FrappeResult<(String, Renderer)> {
    let path = strip_path(path).to_owned();
    // "WARN: Hardcoded for better performance".
    if path == "desk" || path.starts_with("desk/") {
        return Ok(("desk".into(), Renderer::Desk));
    }
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    if let Some(page) = redirect::resolve_redirect(ctx, &hooks, &path).await? {
        let location = page.location.clone().unwrap_or_default();
        return Ok((location, Renderer::Redirect(page)));
    }
    if !hooks.list("website_path_resolver").is_empty() {
        // STUB S-WWW-12: the website_path_resolver hook (frappe and karat_fixtures do not use it).
        return Err(ctx.not_implemented("hook website_path_resolver"));
    }
    let endpoint = resolve_path(ctx, &hooks, &path).await?;
    let conf = &ctx.site.config;
    if !(conf.truthy("developer_mode") || conf.truthy("allow_tests"))
        && is_frappe_test_fixture(ctx, &endpoint).await?
    {
        return Ok((endpoint, Renderer::NotFound));
    }
    if let Some(renderer) = probe_before_template(ctx, &hooks, &endpoint).await? {
        // STUB S-WWW-12: website renderers outside the M4-D7 list (Studio App, StaticPage, WebFormPage, DocumentPage).
        return Err(ctx.not_implemented(format!("web page /{endpoint} ({renderer})")));
    }
    if let Some(file) = template_page::find_template(ctx, &endpoint).await?
        && !file.is_python()
    {
        return match template_renderer(&endpoint, &file) {
            Some(r) => Ok((endpoint, r)),
            None => {
                // STUB S-WWW-12: TemplatePage outside the ported pages.
                Err(ctx.not_implemented(format!("web page /{endpoint} (TemplatePage)")))
            }
        };
    }
    if let Some((doctype, name)) = print_page(ctx, &endpoint).await? {
        return Ok((endpoint, Renderer::Print(doctype, name)));
    }
    if is_list_page(ctx, &endpoint).await? {
        // STUB S-WWW-12: ListPage.
        return Err(ctx.not_implemented(format!("web page /{endpoint} (ListPage)")));
    }
    Ok((endpoint, Renderer::NotFound))
}

/// Karat's renderer for a ported frappe template file.
fn template_renderer(endpoint: &str, file: &TemplateFile) -> Option<Renderer> {
    if file.app != "frappe" {
        return None;
    }
    let expect = |rel: &str| (file.template_path == rel).then_some(());
    Some(match endpoint {
        "login" => {
            expect("www/login.html")?;
            Renderer::Login
        }
        "website_script.js" => {
            expect("www/website_script.js")?;
            Renderer::WebsiteScript
        }
        "desk" => {
            expect("www/desk.html")?;
            Renderer::Desk
        }
        other => {
            let p = Ported::from_endpoint(other)?;
            expect(&p.template())?;
            Renderer::Template(p)
        }
    })
}

/// `path_resolver.py:_is_frappe_test_fixture`.
async fn is_frappe_test_fixture(ctx: &mut Ctx, endpoint: &str) -> FrappeResult<bool> {
    if endpoint != "_test" && !endpoint.starts_with("_test/") {
        return Ok(false);
    }
    let (files, _) = template_page::app_files(ctx).await?;
    // os.path.normpath + commonpath: a `..` that leaves www is not a fixture.
    if endpoint.split('/').any(|p| p == "..") {
        return Ok(false);
    }
    Ok(["", ".html", ".md", "/index.html", "/index.md"]
        .iter()
        .any(|s| files.exists("frappe", &format!("www/{endpoint}{s}"))))
}

/// `hooks.page_renderer` frappe (`hooks.py`).
const STUDIO_RENDERER: &str = "frappe.studio.doctype.studio_app.studio_app.StudioAppRenderer";

/// Renderers before `TemplatePage` that might be able to render `endpoint`: the `page_renderer` hook (Studio App
/// with the route of the first or second segment; renderers of other apps always), `StaticPage` (binary files in
/// `www`), `WebFormPage` (a published Web Form whose route is a prefix of the path), `DocumentPage` (a document
/// with a route in a DocType with `has_web_view`, a Web Page with `dynamic_route`). A superset of upstream:
/// permission conditions and `condition_field` are not checked.
async fn probe_before_template(
    ctx: &mut Ctx,
    hooks: &Hooks,
    endpoint: &str,
) -> FrappeResult<Option<&'static str>> {
    for renderer in hooks.strs("page_renderer") {
        if renderer != STUDIO_RENDERER {
            return Ok(Some("page_renderer"));
        }
        let segs: Vec<&str> = endpoint.split('/').take(2).collect();
        for seg in segs {
            if exists(
                ctx,
                "select `name` from `tabStudio App` where `route` = ? limit 1",
                seg,
            )
            .await?
            {
                return Ok(Some("StudioAppRenderer"));
            }
        }
    }
    let ext = endpoint.rsplit_once('.').map_or("", |(_, e)| e);
    const UNSUPPORTED_STATIC: [&str; 10] = [
        "css", "html", "js", "json", "md", "py", "pyc", "pyo", "txt", "xml",
    ];
    if !UNSUPPORTED_STATIC.contains(&ext) && !endpoint.split('/').any(|p| p == "..") {
        let (files, installed) = template_page::app_files(ctx).await?;
        for app in installed.iter() {
            let rel = format!("www/{endpoint}");
            if files.exists(app, &rel)
                && !files.is_dir(app, &rel)
                && let Ok(Some(bytes)) = files.read(app, &rel)
                && template_page::is_binary(&bytes)
            {
                return Ok(Some("StaticPage"));
            }
        }
    }
    let forms = karat_db::sql(
        &mut ctx.db,
        "select `route` from `tabWeb Form` where `published` = 1",
        &[],
    )
    .await?;
    for r in forms {
        let route = match r.get("route") {
            Some(DbValue::Str(s)) => s.clone(),
            _ => "None".to_owned(),
        };
        if endpoint.starts_with(&route) || endpoint.starts_with(&format!("/{route}")) {
            return Ok(Some("WebFormPage"));
        }
    }
    let doctypes = karat_db::sql(
        &mut ctx.db,
        "select `name`, `is_virtual` from `tabDocType` where `has_web_view` = 1",
        &[],
    )
    .await?;
    for r in doctypes {
        let Some(DbValue::Str(dt)) = r.get("name") else {
            continue;
        };
        if matches!(r.get("is_virtual"), Some(DbValue::Int(1))) {
            return Ok(Some("DocumentPage"));
        }
        let sql = format!(
            "select `name` from {} where `route` = ? limit 1",
            karat_db::quote_ident(&format!("tab{dt}"))
        );
        match karat_db::sql(&mut ctx.db, &sql, &[DbValue::from(endpoint)]).await {
            Ok(rows) if !rows.is_empty() => return Ok(Some("DocumentPage")),
            Ok(_) => {}
            Err(e) => {
                // `except Exception as e: if not frappe.db.is_missing_column(e): raise e` (MariaDB 1054).
                let e = FrappeError::from(e);
                if !e.message.starts_with("(1054,") {
                    return Err(e);
                }
            }
        }
    }
    // `get_dynamic_web_pages()`: Web Pages with `dynamic_route` (superset: the published status is not checked).
    let dynamic = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabWeb Page` where `dynamic_route` = 1 limit 1",
        &[],
    )
    .await?;
    if !dynamic.is_empty() {
        return Ok(Some("DocumentPage"));
    }
    Ok(None)
}

/// `PrintPage.can_render`: `<DocType>/<name>` with the exact DocType name.
async fn print_page(ctx: &mut Ctx, endpoint: &str) -> FrappeResult<Option<(String, String)>> {
    let Some((doctype, name)) = endpoint.split_once('/') else {
        return Ok(None);
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabDocType` where `name` = ?",
        &[DbValue::from(doctype)],
    )
    .await?;
    let found = rows
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(|v| matches!(v, DbValue::Str(s) if s == doctype));
    Ok(found.then(|| (doctype.to_owned(), name.to_owned())))
}

/// `ListPage`: a DocType with `has_web_view`, or a standard DocType whose controller has `get_list_context`.
async fn is_list_page(ctx: &mut Ctx, endpoint: &str) -> FrappeResult<bool> {
    if endpoint.is_empty() || endpoint == "Web Page" {
        return Ok(false);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `has_web_view`, `custom`, `module` from `tabDocType` where `name` = ?",
        &[DbValue::from(endpoint)],
    )
    .await?;
    let Some(r) = rows.into_iter().next() else {
        return Ok(false);
    };
    let flag = |k: &str| matches!(r.get(k), Some(DbValue::Int(1)));
    if flag("has_web_view") {
        return Ok(true);
    }
    if flag("custom") {
        return Ok(false);
    }
    let s = |k: &str| match r.get(k) {
        Some(DbValue::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let (name, module) = (s("name"), s("module"));
    let app_rows = karat_db::sql(
        &mut ctx.db,
        "select `app_name` from `tabModule Def` where `name` = ?",
        &[DbValue::from(module.as_str())],
    )
    .await?;
    let app = match app_rows.first().and_then(|r| r.get("app_name")) {
        Some(DbValue::Str(a)) => a.clone(),
        _ => return Ok(true),
    };
    let scrub = |s: &str| s.to_lowercase().replace([' ', '-'], "_");
    let rel = format!(
        "{}/doctype/{}/{}.py",
        scrub(&module),
        scrub(&name),
        scrub(&name)
    );
    let (files, _) = template_page::app_files(ctx).await?;
    let rust = karat_sdk::app::apps().get(&app).is_some();
    Ok(controller_may_list(&files, &app, &rel, rust))
}

/// `load_doctype_module(doctype)`, then `hasattr(module, "get_list_context")`
/// (`list_renderer.py:ListPage.can_render`). Also `true` if the answer cannot be known: a missing Python app module
/// makes upstream raise ImportError, not `False`.
///
/// Two kinds of missing files whose answer is known: a Rust app (`rust`) simply has no Python modules, and modules
/// that are excluded from the embedded package (K-M6-11) do not contain `get_list_context` (test
/// `excluded_modules`).
fn controller_may_list(files: &karat_core::AppFiles, app: &str, rel: &str, rust: bool) -> bool {
    if files.excluded(app, rel) {
        return false;
    }
    match files.read_to_string(app, rel) {
        Ok(Some(src)) => src.contains("def get_list_context"),
        Ok(None) => !rust,
        Err(_) => true,
    }
}

async fn exists(ctx: &mut Ctx, sql: &str, arg: &str) -> FrappeResult<bool> {
    Ok(!karat_db::sql(&mut ctx.db, sql, &[DbValue::from(arg)])
        .await?
        .is_empty())
}

/// `path_resolver.py:resolve_path`: `""`/`index` -> `get_home_page()`, the suffix `.html` is dropped,
/// `frappe.local.path` is filled, then `resolve_from_map`.
async fn resolve_path(ctx: &mut Ctx, hooks: &Hooks, path: &str) -> FrappeResult<String> {
    let mut path = if path.is_empty() { "index" } else { path }.to_owned();
    if let Some(stem) = path.strip_suffix(".html") {
        path = stem.to_owned();
    }
    if path == "index" {
        path = get_home_page(ctx).await?;
    }
    let local_path = path.clone();
    karat_http::response::update_web_local(ctx, |l| l.path = Some(local_path));
    if path != "index" {
        path = resolve_from_map(ctx, hooks, &path).await?;
    }
    Ok(path)
}

/// One rule `werkzeug.routing.Rule(from_route, endpoint=to_route)`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RouteRule {
    from: String,
    to: String,
}

/// A part of `from_route`: static text, `<name>` (`UnicodeConverter`, `[^/]+`), or `<path:name>` (`[^/].*?`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum RulePart {
    Static(String),
    Segment(String),
    Path(String),
}

/// Splits `from_route`; converters other than the default and `path`, or converter arguments, are not supported
/// (None).
fn parse_rule(from: &str) -> Option<Vec<RulePart>> {
    let mut parts = Vec::new();
    let mut rest = from;
    while let Some(start) = rest.find('<') {
        if start > 0 {
            parts.push(RulePart::Static(rest[..start].to_owned()));
        }
        let end = rest[start..].find('>')? + start;
        let inner = &rest[start + 1..end];
        match inner.split_once(':') {
            None => parts.push(RulePart::Segment(inner.to_owned())),
            Some(("path", name)) => parts.push(RulePart::Path(name.to_owned())),
            Some(_) => return None,
        }
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        parts.push(RulePart::Static(rest.to_owned()));
    }
    Some(parts)
}

/// Matches `url` (starting with `/`) against the parts of the rule; returns the dynamic arguments if it matches.
fn match_rule(parts: &[RulePart], url: &str) -> Option<Vec<(String, String)>> {
    fn go(parts: &[RulePart], url: &str, args: &mut Vec<(String, String)>) -> bool {
        let Some((first, rest)) = parts.split_first() else {
            return url.is_empty();
        };
        match first {
            RulePart::Static(s) => url
                .strip_prefix(s.as_str())
                .is_some_and(|u| go(rest, u, args)),
            RulePart::Segment(name) => {
                let max = url.find('/').unwrap_or(url.len());
                for end in (1..=max).rev() {
                    args.push((name.clone(), url[..end].to_owned()));
                    if go(rest, &url[end..], args) {
                        return true;
                    }
                    args.pop();
                }
                false
            }
            RulePart::Path(name) => {
                if url.starts_with('/') || url.is_empty() {
                    return false;
                }
                for end in 1..=url.len() {
                    if !url.is_char_boundary(end) {
                        continue;
                    }
                    args.push((name.clone(), url[..end].to_owned()));
                    if go(rest, &url[end..], args) {
                        return true;
                    }
                    args.pop();
                }
                false
            }
        }
    }
    let mut args = Vec::new();
    go(parts, url, &mut args).then_some(args)
}

/// `path_resolver.py:resolve_from_map` (the `website_route_rules` hook and the routes of `has_web_view` DocTypes,
/// then `router.py:evaluate_dynamic_routes`): the endpoint of the matching rule, dynamic arguments go to
/// `form_dict` and `frappe.local.no_cache`. Patterns that cannot be matched the way werkzeug does (other
/// converters, `defaults`, rules that end with `/`, more than one matching rule, `//` that werkzeug merges) are
/// answered with D-4.
async fn resolve_from_map(ctx: &mut Ctx, hooks: &Hooks, path: &str) -> FrappeResult<String> {
    let mut rules: Vec<RouteRule> = Vec::new();
    for r in hooks.list("website_route_rules") {
        let from = r.get("from_route").and_then(Json::as_str);
        let to = r.get("to_route").and_then(Json::as_str);
        let (Some(from), Some(to)) = (from, to) else {
            // STUB S-WWW-12: a website_route_rules rule without from_route/to_route text.
            return Err(ctx.not_implemented("non-standard website_route_rules"));
        };
        if r.get("defaults").is_some_and(karat_core::pystr::truthy) {
            // STUB S-WWW-12: `defaults` of a route rule.
            return Err(ctx.not_implemented("website_route_rules with defaults"));
        }
        rules.push(RouteRule {
            from: from.to_owned(),
            to: to.to_owned(),
        });
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `route` from `tabDocType` where `has_web_view` = 1",
        &[],
    )
    .await?;
    for r in rows {
        if let (Some(DbValue::Str(name)), Some(DbValue::Str(route))) =
            (r.get("name"), r.get("route"))
            && !route.is_empty()
        {
            rules.push(RouteRule {
                from: format!("/{}", route.trim_matches('/')),
                to: name.clone(),
            });
        }
    }
    let url = format!("/{path}");
    let mut hits: Vec<(&RouteRule, Vec<(String, String)>)> = Vec::new();
    for rule in &rules {
        let Some(parts) = parse_rule(&rule.from) else {
            // STUB S-WWW-12: werkzeug converters other than the default and `path`.
            return Err(ctx.not_implemented(format!("route website {}", rule.from)));
        };
        if rule.from.ends_with('/') && rule.from.len() > 1 {
            // STUB S-WWW-12: `strict_slashes` (RequestRedirect to the path with `/`).
            return Err(ctx.not_implemented(format!("route website {}", rule.from)));
        }
        if url.contains("//") && match_rule(&parts, &merge_slashes(&url)).is_some() {
            // STUB S-WWW-12: werkzeug `merge_slashes` (RequestRedirect 308).
            return Err(ctx.not_implemented(format!("route website {url}")));
        }
        if let Some(args) = match_rule(&parts, &url) {
            hits.push((rule, args));
        }
    }
    if hits.len() > 1 {
        // STUB S-WWW-12: the matching order of the werkzeug Map for overlapping rules.
        return Err(
            ctx.not_implemented(format!("website route /{path} matches more than one rule"))
        );
    }
    let Some((rule, args)) = hits.pop() else {
        return Ok(path.to_owned());
    };
    if !args.is_empty() {
        karat_http::response::update_web_local(ctx, |l| l.no_cache = true);
        for (k, v) in args {
            ctx.form_dict.insert(k, Json::String(v));
        }
    }
    Ok(rule.to.clone())
}

fn merge_slashes(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        if c == '/' && out.ends_with('/') {
            continue;
        }
        out.push(c);
    }
    out
}

/// `website/utils.py:get_home_page()` (port in `karat_auth::home`, Redis cache `home_page` per user).
async fn get_home_page(ctx: &mut Ctx) -> FrappeResult<String> {
    karat_auth::home::get_home_page(ctx).await
}

/// Request values that templates read outside the page context: the `frappe` namespace (`session.user`,
/// `socketio_port`, `lang`) and `frappe.local.lang` for `is_rtl`.
#[derive(Debug, Clone, PartialEq, Default)]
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

/// DB values that templates read through `frappe.*` while rendering (minijinja cannot wait for an async query),
/// fetched by the page renderer before the render: `frappe.db.get_single_value(doctype, field)` and
/// `frappe.utils.get_user_info_for_avatar(user)`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Prefetch {
    pub singles: Vec<((String, String), Json)>,
    pub avatars: Vec<(String, Json)>,
}

/// `utils/data.py:get_abbr(string, max_len=2)`.
pub fn get_abbr(s: &str, max_len: usize) -> String {
    let mut abbr = String::new();
    for part in s.split(' ') {
        if abbr.chars().count() < max_len
            && let Some(c) = part.chars().next()
        {
            abbr.push(c);
        }
    }
    if abbr.is_empty() { "?".into() } else { abbr }
}

/// The template context: the JSON values of the page context, `boot` as [`BootJson`], the `frappe` namespace, a
/// copy of `_context_dict`, and the request language for `is_rtl`.
pub fn template_context(vars: &RenderVars, map: &Map<String, Json>) -> Value {
    template_context_with(vars, &Prefetch::default(), map)
}

/// [`template_context`] with [`Prefetch`] values for `frappe.db.get_single_value` and
/// `frappe.utils.get_user_info_for_avatar`.
pub fn template_context_with(
    vars: &RenderVars,
    prefetch: &Prefetch,
    map: &Map<String, Json>,
) -> Value {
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
    m.insert(Value::from("frappe"), frappe_namespace(vars, prefetch));
    m.insert(Value::from(env::LANG_VAR), Value::from(vars.lang.as_str()));
    Value::from(m)
}

/// The part of `utils/safe_exec.py:render_safe_globals()["frappe"]` that the M1 templates use.
fn frappe_namespace(vars: &RenderVars, prefetch: &Prefetch) -> Value {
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
    let avatars = prefetch.avatars.clone();
    utils.insert(
        Value::from("get_user_info_for_avatar"),
        Value::from_function(move |user: String| -> Result<Value, minijinja::Error> {
            match avatars.iter().find(|(u, _)| *u == user) {
                Some((_, info)) => Ok(Value::from(Serde(info))),
                // STUB S-WWW-12: calls outside the prefetched values of the ported pages.
                None => Err(env::unsupported(format!(
                    "frappe.utils.get_user_info_for_avatar({user}) in a template"
                ))),
            }
        }),
    );
    utils.insert(
        Value::from("get_abbr"),
        Value::from_function(|s: Value, max_len: Option<usize>| -> String {
            let s = if s.is_none() || s.is_undefined() {
                String::new()
            } else {
                s.to_string()
            };
            get_abbr(&s, max_len.unwrap_or(2))
        }),
    );
    let singles = prefetch.singles.clone();
    let mut db: IndexMap<Value, Value> = IndexMap::new();
    db.insert(
        Value::from("get_single_value"),
        Value::from_function(
            move |doctype: String, field: String| -> Result<Value, minijinja::Error> {
                match singles
                    .iter()
                    .find(|((d, f), _)| *d == doctype && *f == field)
                {
                    Some((_, v)) => Ok(Value::from(Serde(v))),
                    // STUB S-WWW-12: calls outside the prefetched values of the ported pages.
                    None => Err(env::unsupported(format!(
                        "frappe.db.get_single_value({doctype}, {field}) in a template"
                    ))),
                }
            },
        ),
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
    ns.insert(Value::from("db"), Value::from(db));
    ns.insert(Value::from("json_handler"), Value::from(()));
    ns.insert(Value::from("lang"), Value::from(vars.lang.as_str()));
    Value::from(ns)
}

/// `base_template_page.py:add_csrf_token`: replaces `<!-- csrf_token -->` if the session has data. Python f-string:
/// a None token (Guest) is printed as `"None"`.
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

/// The first query argument (`request.args.get(name)`).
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
    fn abbr_like_frappe() {
        assert_eq!(get_abbr("User Terbatas", 2), "UT");
        assert_eq!(get_abbr("Jenny Jane Doe", 3), "JJD");
        assert_eq!(get_abbr("  a", 2), "a");
        assert_eq!(get_abbr("", 2), "?");
    }

    #[test]
    fn werkzeug_route_rules() {
        let p = parse_rule("/kb/<category>").unwrap();
        assert_eq!(
            match_rule(&p, "/kb/x"),
            Some(vec![("category".into(), "x".into())])
        );
        assert_eq!(match_rule(&p, "/kb/x/y"), None);
        assert_eq!(match_rule(&p, "/kb/"), None);
        let p = parse_rule("/studio/<path:app_path>").unwrap();
        assert_eq!(
            match_rule(&p, "/studio/a/b"),
            Some(vec![("app_path".into(), "a/b".into())])
        );
        assert_eq!(match_rule(&p, "/studio"), None);
        let p = parse_rule("/profile").unwrap();
        assert_eq!(match_rule(&p, "/profile"), Some(vec![]));
        assert_eq!(match_rule(&p, "/Profile"), None);
        assert!(parse_rule("/x/<int:id>").is_none());
        assert_eq!(merge_slashes("/kb//x"), "/kb/x");
    }

    #[test]
    fn strip_path_like_python() {
        assert_eq!(strip_path("/desk/"), "desk");
        assert_eq!(strip_path("/ login "), "login");
        assert_eq!(strip_path("//"), "");
        assert_eq!(strip_path("/desk/kt-simple"), "desk/kt-simple");
    }

    const SMS_LOG: &str = "core/doctype/sms_log/sms_log.py";

    /// `ListPage.can_render`: a Rust app without Python modules, a Python app whose module is missing, and an existing
    /// module.
    #[test]
    fn list_page_by_controller_module() {
        let dir = std::env::temp_dir().join(format!("karat-m6s06-www-{}", std::process::id()));
        let module = dir.join("uji/uji/m/doctype");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(
            module.join("ada.py"),
            "def get_list_context(context):\n\tpass\n",
        )
        .unwrap();
        std::fs::write(module.join("tanpa.py"), "class X:\n\tpass\n").unwrap();
        // A symlink out of the app root = read error (`AppFilesError::Escape`).
        std::os::unix::fs::symlink("/etc/hostname", module.join("rusak.py")).unwrap();
        let files = karat_core::AppFiles::new(&dir);
        let may = |name: &str, rust| {
            controller_may_list(&files, "uji", &format!("m/doctype/{name}.py"), rust)
        };
        for rust in [false, true] {
            assert!(may("ada", rust));
            assert!(!may("tanpa", rust));
            assert!(may("rusak", rust), "a read error stays D-4");
        }
        assert!(may("hilang", false), "an upstream ImportError stays D-4");
        assert!(!may("hilang", true));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// DocType controllers that are excluded from the package (K-M6-11) are answered "without `get_list_context`"
    /// without reading their content. The list is pinned here, and the content is checked if the upstream checkout is
    /// there; both fail if a new tag makes that answer wrong.
    #[test]
    fn excluded_modules() {
        let pack = karat_upstream::frappe_app();
        let controllers: Vec<&str> = pack
            .excluded()
            .iter()
            .copied()
            .filter(|p| p.contains("/doctype/") && p.ends_with(".py"))
            .collect();
        assert_eq!(
            controllers,
            [SMS_LOG],
            "check get_list_context of the new files"
        );
        let files = karat_core::AppFiles::layered(
            std::env::temp_dir().join("karat-m6s06-tidak-ada"),
            vec![("frappe".to_owned(), pack)],
        );
        assert!(!controller_may_list(&files, "frappe", SMS_LOG, false));
        assert!(controller_may_list(
            &files,
            "frappe",
            "core/doctype/x/x.py",
            false
        ));
        let upstream =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/frappe/frappe");
        if !upstream.is_dir() {
            eprintln!(
                "reference/frappe does not exist: the content of excluded files is not checked"
            );
            return;
        }
        for path in controllers {
            let src = std::fs::read_to_string(upstream.join(path)).unwrap();
            assert!(!src.contains("get_list_context"), "{path}");
        }
    }
}
