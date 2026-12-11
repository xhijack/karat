//! `GET /desk` dan `/desk/*` (www §2.4, §3.2, §3.3): `www/desk.py:get_context` + `www/desk.html`.
//!
//! - Guest: 301 ke `/login?redirect-to=<quote_plus(path)>` (body kosong, `X-Page-Name: desk`).
//! - Website User: `PermissionError`.
//! - User Desk: boot sesi ([`session_boot`], diisi tahap boot), token CSRF ([`karat_auth::get_or_create_csrf_token`],
//!   commit di tengah request seperti upstream), lalu shell `www/desk.html` lewat [`render_with_boot`].
//!
//! Sisipan Flow launcher (hook `after_request` `frappe.flow.launcher.add_to_page`) tidak ditambahkan (D-9,
//! DEV-9). Sentry (`enable_telemetry` + env `FRAPPE_SENTRY_DSN`) tidak pernah aktif di Karat.

use super::env::WwwEnv;
use super::page::{Page, PreloadAssets};
use super::settings::{self, system_setting, truthy, website_setting};
use super::template_page::ExceptionAttrs;
use super::urlparse::urlencode;
use super::{RenderVars, WwwError, add_csrf_token, template_context};
use axum::http::StatusCode;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_sdk::hooks::Hooks;
use serde_json::{Map, Value as Json, json};

/// `www/desk.py:get_context` untuk `/desk` dan semua `/desk/*`.
pub async fn render(ctx: &mut Ctx, page_name: &str) -> FrappeResult<Page> {
    if ctx.is_guest() {
        // frappe.response["status_code"] = 403 dan msgprint tidak terlihat di respons redirect.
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

/// `frappe.sessions.get()` (boot Desk, [`crate::boot::sessions_get`]) dibungkus `www/desk.py:get_context`: exception
/// boot menjadi `SessionBootFailed` (500, `get_session_boot_failed_error`). Bila skema tertinggal
/// (`is_schema_out_of_date`: MariaDB 1146 tabel atau 1054 kolom hilang) exception itu membawa judul "This site
/// needs a migration", pesan, dan perintah `bench --site <site> migrate` ([`ExceptionAttrs`] di `ctx.ext`, dibaca
/// `ErrorPage`). D-4 (`NotImplementedError`) dan exception yang lolos ke server tidak dibungkus supaya tetap
/// terlihat.
pub async fn session_boot(ctx: &mut Ctx) -> FrappeResult<Json> {
    match crate::boot::sessions_get(ctx).await {
        Ok(boot) => Ok(boot),
        Err(e) if e.uncaught || e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => {
            tracing::error!(exc_type = e.exc.name(), error = %e, "boot sesi gagal (SessionBootFailed)");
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
/// `ER_NO_SUCH_TABLE`, 1054 `ER_BAD_FIELD_ERROR`). Karat tidak menyimpan rantai `__cause__`; error DB sampai ke
/// sini apa adanya (`MySQLdb.ProgrammingError`/`OperationalError` dengan pesan `(errno, ...)`).
pub fn is_schema_out_of_date(e: &FrappeError) -> bool {
    matches!(e.exc, ExcType::ProgrammingError | ExcType::OperationalError)
        && (e.message.starts_with("(1146,") || e.message.starts_with("(1054,"))
}

/// Lanjutan `desk.py:get_context` setelah boot: token CSRF (dibuat dan di-commit bila belum ada), konteks,
/// lalu render `www/desk.html`. Untuk tahap boot: panggil dengan boot hasil `sessions.get()`.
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

/// Masukan `desk.py:get_context` selain konteks website.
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
    pub google_analytics_id: Json,
    pub google_analytics_anonymize_ip: Json,
}

/// `hooks.get(k, []) + frappe.conf.get(k, [])` (list + list; tipe lain TypeError di Python).
fn hooks_plus_conf(hooks: &Hooks, key: &str, conf: Option<&Json>) -> Result<Vec<Json>, WwwError> {
    let mut list = hooks.list(key).to_vec();
    match conf {
        None => {}
        Some(Json::Array(extra)) => list.extend(extra.iter().cloned()),
        Some(other) => {
            return Err(WwwError::Unsupported(format!(
                "conf {key} bukan list ({other})"
            )));
        }
    }
    Ok(list)
}

/// Isi konteks `desk.py:get_context` (`context.update({...})`) ke `c`.
pub fn desk_context(c: &mut Map<String, Json>, input: &DeskInputs<'_>) -> Result<(), WwwError> {
    let app_include_js = hooks_plus_conf(
        input.hooks,
        "app_include_js",
        input.conf_app_include_js.as_ref(),
    )?;
    let app_include_css = hooks_plus_conf(
        input.hooks,
        "app_include_css",
        input.conf_app_include_css.as_ref(),
    )?;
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

/// Render `www/desk.html` dengan konteks jadi (tanpa akses DB; dipakai uji ekuivalensi).
pub fn render_desk(
    www: &WwwEnv,
    vars: &RenderVars,
    context: &Map<String, Json>,
) -> Result<(String, PreloadAssets), WwwError> {
    www.render("www/desk.html", template_context(vars, context))
}

/// Error D-4/500 dari render menjadi `FrappeError` (dipakai pemanggil di luar modul).
pub fn render_error(ctx: &mut Ctx, e: WwwError) -> FrappeError {
    e.into_frappe(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skema_tertinggal_1146_1054() {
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
