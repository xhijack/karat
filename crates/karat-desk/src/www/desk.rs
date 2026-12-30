//! `GET /desk` and `/desk/*` (www §2.4, §3.2, §3.3): `www/desk.py:get_context` + `www/desk.html`.
//!
//! - Guest: 301 to `/login?redirect-to=<quote_plus(path)>` (empty body, `X-Page-Name: desk`).
//! - Website User: `PermissionError`.
//! - Desk user: the session boot ([`session_boot`], filled by the boot stage), the CSRF token
//!   ([`karat_auth::get_or_create_csrf_token`], a commit in the middle of the request as upstream), then the shell
//!   `www/desk.html` through [`render_with_boot`].
//!
//! The Flow launcher insert (`after_request` hook `frappe.flow.launcher.add_to_page`) is not added (D-9,
//! DEV-9). Sentry (`enable_telemetry` + env `FRAPPE_SENTRY_DSN`) is never active in Karat.

use super::env::WwwEnv;
use super::page::{Page, PreloadAssets};
use super::settings::{self, system_setting, truthy, website_setting};
use super::template_page::ExceptionAttrs;
use super::urlparse::urlencode;
use super::{RenderVars, WwwError, add_csrf_token, template_context};
use axum::http::StatusCode;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::brand::{self, Look};
use karat_sdk::hooks::Hooks;
use serde_json::{Map, Value as Json, json};

/// `www/desk.py:get_context` for `/desk` and all `/desk/*`.
pub async fn render(ctx: &mut Ctx, page_name: &str) -> FrappeResult<Page> {
    if ctx.is_guest() {
        // frappe.response["status_code"] = 403 and the msgprint are not visible in the redirect response.
        let location = format!(
            "/login?{}",
            urlencode(&[("redirect-to", ctx.request.path.as_str())])
        );
        return Ok(Page::redirect(
            page_name,
            location,
            StatusCode::MOVED_PERMANENTLY,
        ));
    }
    let user_type = karat_auth::session(ctx)
        .and_then(|s| s.data.get("user_type"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    if user_type.as_deref() == Some("Website User") {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You are not permitted to access this page.",
        ));
    }
    let boot = session_boot(ctx).await?;
    render_with_boot(ctx, page_name, boot).await
}

/// `frappe.sessions.get()` (Desk boot, [`crate::boot::sessions_get`]) as wrapped by `www/desk.py:get_context`: a
/// boot exception becomes `SessionBootFailed` (500, `get_session_boot_failed_error`). If the schema is behind
/// (`is_schema_out_of_date`: MariaDB 1146 missing table or 1054 missing column) that exception carries the title
/// "This site needs a migration", a message, and the command `bench --site <site> migrate` ([`ExceptionAttrs`] in
/// `ctx.ext`, read by `ErrorPage`). D-4 (`NotImplementedError`) and exceptions that pass through to the server are
/// not wrapped, so that they stay visible.
pub async fn session_boot(ctx: &mut Ctx) -> FrappeResult<Json> {
    match crate::boot::sessions_get(ctx).await {
        Ok(boot) => Ok(boot),
        Err(e) if e.uncaught || e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => {
            tracing::error!(exc_type = e.exc.name(), error = %e, "session boot failed (SessionBootFailed)");
            let attrs = if is_schema_out_of_date(&e) {
                ExceptionAttrs {
                    title: Some("This site needs a migration".into()),
                    message: Some("Don't panic. Run this command and reload the page:".into()),
                    command: Some(format!("bench --site {} migrate", ctx.site.name)),
                }
            } else {
                ExceptionAttrs::default()
            };
            ctx.ext.insert(attrs);
            Err(FrappeError::new(ExcType::SessionBootFailed, ""))
        }
    }
}

/// `www/desk.py:is_schema_out_of_date`: `frappe.db.is_missing_table_or_column(e)` (MariaDB 1146
/// `ER_NO_SUCH_TABLE`, 1054 `ER_BAD_FIELD_ERROR`). Karat does not keep the `__cause__` chain; DB errors get
/// here as they are (`MySQLdb.ProgrammingError`/`OperationalError` with the message `(errno, ...)`).
pub fn is_schema_out_of_date(e: &FrappeError) -> bool {
    matches!(e.exc, ExcType::ProgrammingError | ExcType::OperationalError)
        && (e.message.starts_with("(1146,") || e.message.starts_with("(1054,"))
}

/// The rest of `desk.py:get_context` after boot: the CSRF token (created and committed if there is none), the
/// context, then the render of `www/desk.html`. For the boot stage: call it with the boot result of
/// `sessions.get()`.
pub async fn render_with_boot(ctx: &mut Ctx, page_name: &str, boot: Json) -> FrappeResult<Page> {
    // "this needs commit": sessions.get_csrf_token -> Session.update(force=True) -> commit.
    let csrf_token = karat_auth::get_or_create_csrf_token(ctx).await?;
    let www = WwwEnv::for_ctx(ctx).await?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let mut c = settings::website_context(ctx, &hooks, &www.manifest, false).await?;
    if let Some(Json::Object(extra)) = ctx.site.config.get("website_context") {
        for (k, v) in extra {
            c.insert(k.clone(), v.clone());
        }
    }
    let ws = settings::website_settings(ctx).await?;
    let app_name = [
        website_setting(&ws, "app_name"),
        system_setting(&ctx.system_settings, "app_name"),
    ]
    .into_iter()
    .find(truthy)
    .unwrap_or_else(|| json!("Frappe"));
    let look = super::theme::look(ctx).await?;
    let conf = |k: &str| ctx.site.config.get(k).cloned();
    let extra_js = conf("app_include_js");
    let extra_css = conf("app_include_css");
    let ga_id = conf("google_analytics_id").unwrap_or(Json::Null);
    let ga_anon = conf("google_analytics_anonymize_ip").unwrap_or(Json::Null);
    desk_context(
        &mut c,
        &DeskInputs {
            hooks: &hooks,
            build_version: www.manifest.build_version(),
            lang: ctx.lang.clone(),
            boot,
            csrf_token,
            app_name,
            conf_app_include_js: extra_js,
            conf_app_include_css: extra_css,
            look,
            google_analytics_id: ga_id,
            google_analytics_anonymize_ip: ga_anon,
        },
    )
    .map_err(|e| e.into_frappe(ctx))?;
    let vars = RenderVars::from_ctx(ctx);
    let (html, preload) = render_desk(&www, &vars, &c).map_err(|e| e.into_frappe(ctx))?;
    let html = add_csrf_token(ctx, html);
    let link = preload.link_header(&www.manifest.build_version());
    Ok(Page {
        status: StatusCode::OK,
        page_name: page_name.to_owned(),
        mimetype: "text/html".into(),
        body: html,
        link,
        location: None,
    })
}

/// The inputs of `desk.py:get_context` other than the website context.
pub struct DeskInputs<'a> {
    pub hooks: &'a Hooks,
    pub build_version: String,
    /// `frappe.local.lang`.
    pub lang: String,
    pub boot: Json,
    pub csrf_token: String,
    pub app_name: Json,
    /// `frappe.conf.get("app_include_js")`.
    pub conf_app_include_js: Option<Json>,
    pub conf_app_include_css: Option<Json>,
    /// Karat's look ([`super::theme::look`]): its stylesheet and the script for choosing it are loaded after those of
    /// the apps, before `app_include_css` and `app_include_js` of the site config.
    pub look: Option<Look>,
    pub google_analytics_id: Json,
    pub google_analytics_anonymize_ip: Json,
}

/// `hooks.get(k, []) + frappe.conf.get(k, [])` (list + list; another type is a TypeError in Python).
fn hooks_plus_conf(hooks: &Hooks, key: &str, conf: Option<&Json>) -> Result<Vec<Json>, WwwError> {
    let mut list = hooks.list(key).to_vec();
    match conf {
        None => {}
        Some(Json::Array(extra)) => list.extend(extra.iter().cloned()),
        Some(other) => {
            return Err(WwwError::Unsupported(format!(
                "conf {key} is not a list ({other})"
            )));
        }
    }
    Ok(list)
}

/// Fills the context of `desk.py:get_context` (`context.update({...})`) into `c`.
pub fn desk_context(c: &mut Map<String, Json>, input: &DeskInputs<'_>) -> Result<(), WwwError> {
    let mut app_include_js = hooks_plus_conf(
        input.hooks,
        "app_include_js",
        input.conf_app_include_js.as_ref(),
    )?;
    let mut app_include_css = hooks_plus_conf(
        input.hooks,
        "app_include_css",
        input.conf_app_include_css.as_ref(),
    )?;
    if let Some(look) = input.look {
        let at = input.hooks.list("app_include_css").len();
        app_include_css.insert(at, json!(brand::theme_css(look)));
        let at = input.hooks.list("app_include_js").len();
        app_include_js.insert(at, json!(brand::look_js()));
    }
    let app_include_icons = input.hooks.list("app_include_icons").to_vec();
    let rtl = super::assets::RTL_LANGUAGES.contains(&input.lang.as_str());
    let desk_theme = input
        .boot
        .get("desk_theme")
        .filter(|v| truthy(v))
        .cloned()
        .unwrap_or_else(|| json!("Light"));
    // TemplatePage.set_page_properties + update_context.
    c.insert("name".into(), json!("desk"));
    c.insert("path".into(), json!("desk"));
    c.insert("route".into(), json!("desk"));
    c.insert("template".into(), json!("www/desk.html"));
    c.insert("no_cache".into(), json!(1));
    c.insert("build_version".into(), json!(input.build_version));
    c.insert("app_include_js".into(), Json::Array(app_include_js));
    c.insert("app_include_css".into(), Json::Array(app_include_css));
    c.insert("app_include_icons".into(), Json::Array(app_include_icons));
    c.insert(
        "layout_direction".into(),
        json!(if rtl { "rtl" } else { "ltr" }),
    );
    c.insert("lang".into(), json!(input.lang));
    c.insert(
        "sounds".into(),
        Json::Array(input.hooks.list("sounds").to_vec()),
    );
    c.insert("boot".into(), input.boot.clone());
    c.insert("desk_theme".into(), desk_theme);
    c.insert("csrf_token".into(), json!(input.csrf_token));
    c.insert(
        "google_analytics_id".into(),
        input.google_analytics_id.clone(),
    );
    c.insert(
        "google_analytics_anonymize_ip".into(),
        input.google_analytics_anonymize_ip.clone(),
    );
    c.insert("app_name".into(), input.app_name.clone());
    c.insert("pathname".into(), json!("desk"));
    c.insert("url_prefix".into(), json!(""));
    Ok(())
}

/// Renders `www/desk.html` with a ready-made context (without DB access; used by the equivalence tests).
pub fn render_desk(
    www: &WwwEnv,
    vars: &RenderVars,
    context: &Map<String, Json>,
) -> Result<(String, PreloadAssets), WwwError> {
    www.render("www/desk.html", template_context(vars, context))
}

/// A D-4/500 error from the render becomes a `FrappeError` (used by callers outside the module).
pub fn render_error(ctx: &mut Ctx, e: WwwError) -> FrappeError {
    e.into_frappe(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outdated_schema_1146_1054() {
        assert!(is_schema_out_of_date(&FrappeError::mysqldb(
            1146,
            "Table 'x.tabFoo' doesn't exist"
        )));
        assert!(is_schema_out_of_date(&FrappeError::mysqldb(
            1054,
            "Unknown column 'x' in 'SELECT'"
        )));
        assert!(!is_schema_out_of_date(&FrappeError::mysqldb(
            1064, "syntax"
        )));
        assert!(!is_schema_out_of_date(&FrappeError::new(
            ExcType::ValidationError,
            "(1146, x)"
        )));
    }
}
