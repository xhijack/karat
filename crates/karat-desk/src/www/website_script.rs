//! `GET /website_script.js` (www §2.7, §3.5): `www/website_script.py:get_context` + template
//! `www/website_script.js`. The response is `public,max-age=300,...` (no cookies) when Website Settings, Website
//! Script, and the active Website Theme were not changed in the last 10 minutes.

use super::env::WwwEnv;
use super::page::Page;
use super::settings::{self, truthy, website_setting};
use super::{RenderVars, add_csrf_token, template_context};
use axum::http::{HeaderValue, StatusCode, header};
use karat_core::{Ctx, FrappeResult};
use serde_json::{Value as Json, json};
use time::{Duration, PrimitiveDateTime};

/// `website_script.py:cache_headers`.
pub const CACHE_HEADERS: &str = "public,max-age=300,stale-while-revalidate=10800";

/// `not_modified_recently(timestamp)`: `now_datetime() - 10 minutes > get_datetime(timestamp)`. An empty timestamp
/// means `get_datetime(None) == now_datetime()`, so it is never "old".
pub fn not_modified_recently(modified: Option<&str>, now: PrimitiveDateTime) -> bool {
    let ten_minutes_ago = now - Duration::minutes(10);
    let modified = match modified.filter(|s| !s.is_empty()) {
        Some(s) => match karat_auth::session::parse_datetime(s).or_else(|| parse_date(s)) {
            Some(dt) => dt,
            // Any other shape is unknown: treat it as just changed (no public cache, safe).
            None => return false,
        },
        None => now,
    };
    ten_minutes_ago > modified
}

/// `get_datetime("YYYY-MM-DD")` -> midnight.
fn parse_date(s: &str) -> Option<PrimitiveDateTime> {
    let mut parts = s.trim().split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(m.parse::<u8>().ok()?).ok()?;
    let date = time::Date::from_calendar_date(y.parse().ok()?, month, d.parse().ok()?).ok()?;
    Some(date.midnight())
}

/// `GET /website_script.js`.
pub async fn render(ctx: &mut Ctx, endpoint: &str) -> FrappeResult<Page> {
    let www = WwwEnv::for_ctx(ctx).await?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    // get_website_settings() also builds the web boot; this template does not use it.
    let mut c = settings::website_context(ctx, &hooks, &www.manifest, false).await?;
    if let Some(Json::Object(extra)) = ctx.site.config.get("website_context") {
        for (k, v) in extra {
            c.insert(k.clone(), v.clone());
        }
    }
    c.insert("name".into(), json!("website_script"));
    c.insert("path".into(), json!(endpoint));
    c.insert("route".into(), json!(endpoint));
    c.insert("template".into(), json!("www/website_script.js"));
    c.insert("build_version".into(), json!(www.manifest.build_version()));
    c.insert("base_template_path".into(), json!("www/website_script.js"));
    c.insert("no_cache".into(), json!(true));

    // website_script.py:get_context.
    let now = ctx.now()?;
    let ws = settings::website_settings(ctx).await?;
    let mut should_cache = not_modified_recently(ws.get_str("modified"), now);
    let script = karat_db::singles::get(&ctx.site, &mut ctx.db, "Website Script").await?;
    let mut javascript = script.get_str("javascript").unwrap_or("").to_owned();
    should_cache &= not_modified_recently(script.get_str("modified"), now);
    if let Some(theme) = settings::active_theme(ctx, &ws).await? {
        let js = theme
            .get("js")
            .and_then(Json::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if !js.is_empty() {
            javascript.push('\n');
            javascript.push_str(&js);
        }
        should_cache &= not_modified_recently(theme.get("modified").and_then(Json::as_str), now);
    }
    c.insert("javascript".into(), Json::String(javascript));
    if !ctx.site.config.truthy("developer_mode") {
        for k in ["google_analytics_id", "google_analytics_anonymize_ip"] {
            // get_setting: Website Settings or conf.
            let v = website_setting(&ws, k);
            let v = if truthy(&v) {
                v
            } else {
                ctx.site.config.get(k).cloned().unwrap_or(Json::Null)
            };
            c.insert(k.into(), v);
        }
    }
    if should_cache {
        ctx.response_headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(CACHE_HEADERS),
        );
    }
    c.insert("pathname".into(), json!(endpoint));
    c.insert("url_prefix".into(), json!(""));

    let value = template_context(&RenderVars::from_ctx(ctx), &c);
    let (body, preload) = www
        .render("www/website_script.js", value)
        .map_err(|e| e.into_frappe(ctx))?;
    let body = add_csrf_token(ctx, body);
    let link = preload.link_header(&www.manifest.build_version());
    Ok(Page {
        status: StatusCode::OK,
        page_name: endpoint.to_owned(),
        // set_content_type: mimetypes.guess_type("website_script.js") == "text/javascript".
        mimetype: "text/javascript".into(),
        body,
        link,
        location: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn ten_minute_heuristic() {
        let now = datetime!(2026-12-07 13:00:00);
        assert!(not_modified_recently(
            Some("2026-12-07 07:49:40.062795"),
            now
        ));
        assert!(!not_modified_recently(Some("2026-12-07 12:55:00"), now));
        assert!(!not_modified_recently(Some("2026-12-07 12:50:00"), now));
        assert!(not_modified_recently(
            Some("2026-12-07 12:49:59.999999"),
            now
        ));
        assert!(not_modified_recently(Some("2020-06-15"), now));
        assert!(!not_modified_recently(None, now));
    }
}
