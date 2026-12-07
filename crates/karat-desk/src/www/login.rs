//! `GET /login` (www §2.5, §3.1, §3.4): `www/login.py:get_context`, `sanitize_redirect`, lalu `TemplatePage`
//! (`www/login.html` -> `templates/web.html` -> `templates/base.html`).

use super::env::WwwEnv;
use super::page::Page;
use super::settings::{self, system_setting, truthy, website_setting};
use super::urlparse::urlparse;
use super::{RenderVars, add_csrf_token, query_arg, template_context};
use axum::http::StatusCode;
use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use serde_json::{Map, Value as Json, json};

/// `www/login.py:sanitize_redirect`: hanya domain sendiri. Path relatif diberi scheme dan host request;
/// netloc asing diganti path `/desk`.
pub fn sanitize_redirect(
    redirect: &str,
    request_host: &str,
    scheme: &str,
) -> Result<String, super::urlparse::UrlError> {
    if redirect.is_empty() {
        return Ok(String::new());
    }
    let parsed = urlparse(redirect)?;
    let mut out = parsed.clone();
    out.netloc = request_host.to_owned();
    out.scheme = scheme.to_owned();
    if !parsed.netloc.is_empty() {
        if request_host != parsed.netloc {
            out.path = "/desk".to_owned();
        } else {
            out.path = parsed.path.clone();
        }
    }
    Ok(out.geturl())
}

/// Logo (`core/doctype/navbar_settings/navbar_settings.py:get_app_logo`).
async fn get_app_logo(
    ctx: &mut Ctx,
    ws: &karat_core::SingleDoc,
    hooks: &Hooks,
) -> FrappeResult<Json> {
    if let Some(logo) = ws.get_str("app_logo").filter(|s| !s.is_empty()) {
        return Ok(Json::String(logo.to_owned()));
    }
    let navbar = karat_db::singles::get(&ctx.site, &mut ctx.db, "Navbar Settings").await?;
    if let Some(logo) = navbar.get_str("app_logo").filter(|s| !s.is_empty()) {
        return Ok(Json::String(logo.to_owned()));
    }
    let logos = hooks.list("app_logo_url");
    // logos[0] (IndexError bila kosong), logos[1] bila tepat dua.
    let logo = if logos.len() == 2 {
        logos.get(1)
    } else {
        logos.first()
    };
    // frappe selalu mendefinisikan app_logo_url, jadi cabang kosong tidak terjangkau.
    logo.cloned()
        .ok_or_else(|| FrappeError::internal("IndexError: list index out of range (app_logo_url)"))
}

/// `MetaTags(path, context).tags` tanpa Website Route Meta (dicek terpisah).
pub fn metatags(context: &Map<String, Json>, lang: &str) -> IndexMap<String, Json> {
    const METATAGS: [&str; 5] = ["title", "description", "image", "author", "published_on"];
    let mut tags: IndexMap<String, Json> = match context.get("metatags") {
        Some(Json::Object(m)) => m.clone().into_iter().collect(),
        _ => IndexMap::new(),
    };
    let present = |tags: &IndexMap<String, Json>, k: &str| tags.get(k).is_some_and(truthy);
    for key in METATAGS {
        if !present(&tags, key)
            && let Some(v) = context.get(key).filter(|v| truthy(v))
        {
            tags.insert(key.to_owned(), v.clone());
        }
    }
    if !present(&tags, "title") {
        tags.insert(
            "title".into(),
            context.get("name").cloned().unwrap_or(Json::Null),
        );
    }
    tags.insert("language".into(), Json::String(lang.to_owned()));
    if !tags.contains_key("og:type") {
        tags.insert("og:type".into(), json!("article"));
    }
    for key in METATAGS {
        if let Some(v) = tags.get(key).filter(|v| truthy(v)).cloned() {
            tags.insert(format!("og:{key}"), v);
        }
    }
    for key in METATAGS {
        if let Some(v) = tags.get(key).filter(|v| truthy(v)).cloned() {
            tags.insert(format!("twitter:{key}"), v);
        }
    }
    let card = if present(&tags, "image") {
        "summary_large_image"
    } else {
        "summary"
    };
    tags.insert("twitter:card".into(), json!(card));
    if let Some(v) = tags.shift_remove("published_on") {
        tags.insert("datePublished".into(), v);
    }
    tags
}

/// `GET /login`.
pub async fn render(ctx: &mut Ctx, endpoint: &str) -> FrappeResult<Page> {
    let host = ctx.request.netloc().unwrap_or_default();
    let scheme = ctx.request.scheme.clone();
    let redirect_to = match query_arg(ctx, "redirect-to") {
        Some(r) => Some(
            sanitize_redirect(&r, &host, &scheme)
                .map_err(|e| FrappeError::new(ExcType::ValueError, e.0))?,
        ),
        None => None,
    };

    if !ctx.is_guest() {
        let redirect_to = match redirect_to.filter(|r| !r.is_empty()) {
            Some(r) => r,
            None => {
                let user_type = karat_auth::session(ctx)
                    .and_then(|s| s.data.get("user_type"))
                    .and_then(Json::as_str)
                    .map(str::to_owned);
                let default_path = settings::get_default_path(ctx)
                    .await?
                    .filter(|p| !p.is_empty());
                match default_path {
                    Some(p) => p,
                    // www/login.py: Website User -> get_home_page(), selain itu "/desk".
                    None if user_type.as_deref() == Some("Website User") => {
                        karat_auth::home::get_home_page(ctx).await?
                    }
                    None => "/desk".to_owned(),
                }
            }
        };
        if redirect_to != "login" {
            return Ok(Page::redirect(
                endpoint,
                redirect_to,
                StatusCode::MOVED_PERMANENTLY,
            ));
        }
    }

    let www = WwwEnv::for_ctx(ctx).await?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let mut c = settings::website_context(ctx, &hooks, &www.manifest, true).await?;
    if let Some(Json::Object(extra)) = ctx.site.config.get("website_context") {
        for (k, v) in extra {
            c.insert(k.clone(), v.clone());
        }
    }
    let ws = settings::website_settings(ctx).await?;
    let ss = ctx.system_settings.clone();

    // TemplatePage.set_page_properties / update_context.
    c.insert("name".into(), json!("login"));
    c.insert("path".into(), json!(endpoint));
    c.insert("route".into(), json!(endpoint));
    c.insert("template".into(), json!("www/login.html"));
    c.insert("build_version".into(), json!(www.manifest.build_version()));
    c.insert("no_cache".into(), json!(true));

    // login.py:get_context (cabang Guest).
    c.insert("no_header".into(), json!(true));
    c.insert("for_test".into(), json!("login.html"));
    c.insert("title".into(), json!("Login"));
    c.insert("hide_login".into(), json!(true));
    c.insert("provider_logins".into(), json!([]));
    c.insert(
        "disable_signup".into(),
        json!(settings::cint_or(
            &website_setting(&ws, "disable_signup"),
            Some(0)
        )),
    );
    c.insert(
        "show_footer_on_login".into(),
        json!(settings::cint_or(
            &website_setting(&ws, "show_footer_on_login"),
            Some(0)
        )),
    );
    c.insert(
        "disable_user_pass_login".into(),
        json!(settings::cint_or(
            &system_setting(&ss, "disable_user_pass_login"),
            Some(0)
        )),
    );
    c.insert("logo".into(), get_app_logo(ctx, &ws, &hooks).await?);
    let app_name = [
        website_setting(&ws, "app_name"),
        system_setting(&ss, "app_name"),
    ]
    .into_iter()
    .find(truthy)
    .unwrap_or_else(|| json!("Frappe"));
    c.insert("app_name".into(), app_name);

    if !hooks.list("signup_form_template").is_empty() {
        // STUB S-WWW-11: hook signup_form_template.
        return Err(ctx.not_implemented("hook signup_form_template"));
    }
    let signup = www
        .render_bare("frappe/templates/signup.html", &ctx.lang)
        .map_err(|e| e.into_frappe(ctx))?;
    c.insert("signup_form_template".into(), Json::String(signup));

    let social = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabSocial Login Key` where `enable_social_login` = 1 limit 1",
        &[],
    )
    .await?;
    if !social.is_empty() {
        // STUB S-WWW-11: social login (client_secret terdekripsi, URL otorisasi OAuth2), SPEC M7.
        return Err(ctx.not_implemented("social login di /login"));
    }
    let ldap = karat_db::singles::get(&ctx.site, &mut ctx.db, "LDAP Settings").await?;
    if ldap.truthy("enabled") {
        // STUB S-WWW-11: LDAP (SPEC M7).
        return Err(ctx.not_implemented("LDAP di /login"));
    }
    let mut label = vec!["Email"];
    if truthy(&system_setting(&ss, "allow_login_using_mobile_number")) {
        label.push("Mobile");
    }
    if truthy(&system_setting(&ss, "allow_login_using_user_name")) {
        label.push("Username");
    }
    c.insert("login_label".into(), json!(label.join(" / ")));
    c.insert(
        "login_with_email_link".into(),
        system_setting(&ss, "login_with_email_link"),
    );
    c.insert(
        "developer_mode".into(),
        ctx.site
            .config
            .get("developer_mode")
            .cloned()
            .unwrap_or(Json::Null),
    );

    // BaseTemplatePage.post_process_context.
    let route_meta = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabWebsite Route Meta` where `name` = ? limit 1",
        &[Value::from(endpoint)],
    )
    .await?;
    if !route_meta.is_empty() {
        // STUB S-WWW-10: Website Route Meta (meta tag dari DB).
        return Err(ctx.not_implemented("Website Route Meta"));
    }
    let tags = metatags(&c, &ctx.lang);
    c.insert("metatags".into(), Json::Object(tags.into_iter().collect()));
    let base = hooks
        .strs("base_template")
        .last()
        .map_or("templates/base.html", |s| *s)
        .to_owned();
    c.insert("base_template_path".into(), json!(base));
    if let Some(prefix) = c
        .get("title_prefix")
        .and_then(Json::as_str)
        .map(str::to_owned)
        && !prefix.is_empty()
        && !"Login".starts_with(&prefix)
    {
        c.insert("title".into(), json!(format!("{prefix} - Login")));
    }
    if hooks.get("update_website_context").is_some() {
        // STUB S-WWW-05: hook update_website_context.
        return Err(ctx.not_implemented("hook update_website_context"));
    }
    if !c.contains_key("url_prefix") {
        c.insert("url_prefix".into(), json!(""));
    }
    c.insert("pathname".into(), json!(endpoint));
    c.insert("docs_base_url".into(), json!("/docs"));

    if ctx.lang != "en" {
        // STUB S-WWW-03: `_()` identitas; teks tetap bahasa Inggris.
        tracing::warn!(lang = %ctx.lang, "terjemahan template www belum ada, teks bahasa Inggris");
    }
    let value = template_context(&RenderVars::from_ctx(ctx), &c);
    let (html, preload) = www
        .render("www/login.html", value)
        .map_err(|e| e.into_frappe(ctx))?;
    if html.contains("{index}") || html.contains("{next}") {
        // STUB S-WWW-01: TemplatePage.update_toc (get_toc/get_next_link) belum di-port.
        return Err(ctx.not_implemented("update_toc"));
    }
    let html = add_csrf_token(ctx, html);
    let link = preload.link_header(&www.manifest.build_version());
    Ok(Page {
        status: StatusCode::OK,
        page_name: endpoint.to_owned(),
        mimetype: "text/html".into(),
        body: html,
        link,
        location: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redirect_seperti_oracle() {
        // www §3.4: path relatif menjadi URL absolut dengan host request.
        assert_eq!(
            sanitize_redirect("/desk/kt-simple", "oracle.localhost", "http").unwrap(),
            "http://oracle.localhost/desk/kt-simple"
        );
        assert_eq!(
            sanitize_redirect("/desk?x=1#f", "127.0.0.1:8021", "http").unwrap(),
            "http://127.0.0.1:8021/desk?x=1#f"
        );
        // Netloc asing: path diganti /desk.
        assert_eq!(
            sanitize_redirect("https://evil.com/steal", "oracle.localhost", "http").unwrap(),
            "http://oracle.localhost/desk"
        );
        // Netloc sama: path dipertahankan, scheme request.
        assert_eq!(
            sanitize_redirect("https://oracle.localhost/x", "oracle.localhost", "http").unwrap(),
            "http://oracle.localhost/x"
        );
        assert_eq!(
            sanitize_redirect("login", "h", "http").unwrap(),
            "http://h/login"
        );
        assert_eq!(sanitize_redirect("", "h", "http").unwrap(), "");
    }

    #[test]
    fn metatags_urutan_login() {
        let mut c = Map::new();
        c.insert("title".into(), json!("Login"));
        c.insert("name".into(), json!("login"));
        let tags = metatags(&c, "en");
        let keys: Vec<&str> = tags.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "title",
                "language",
                "og:type",
                "og:title",
                "twitter:title",
                "twitter:card"
            ]
        );
        assert_eq!(tags["twitter:card"], json!("summary"));
    }
}
