//! The `/update-password` page (M5 S18, S-WWW-12 part (a), FR-DESK-9): the frappe `TemplatePage`
//! `www/update-password.html` with its module `www/update_password.py` (`no_cache = 1`, `get_context`). The
//! template is rendered from the app source through [`super::template_page::render`] (variant
//! `Ported::UpdatePassword`), like the other U3 pages; its form calls
//! `frappe.core.doctype.user.user.update_password` (the `old_password` branch for a logged-in user, the `key`
//! branch from a reset link) and `test_password_strength` through JS.

use karat_core::{Ctx, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json, json};

use super::settings::{self, truthy};

/// `www/update_password.py:get_context`: `no_breadcrumbs`, `parents` ("My Account" link to `/me`), and `logo`.
pub async fn get_context(ctx: &mut Ctx, c: &mut Map<String, Json>) -> FrappeResult<()> {
    c.insert("no_breadcrumbs".into(), json!(true));
    c.insert(
        "parents".into(),
        json!([{"name": "me", "title": "My Account"}]),
    );
    let logo = get_app_logo(ctx).await?;
    c.insert("logo".into(), logo);
    Ok(())
}

/// `core/doctype/navbar_settings/navbar_settings.py:get_app_logo`: `get_website_settings("app_logo")`, then
/// `get_cached_value("Navbar Settings", "Navbar Settings", "app_logo")`, then the `app_logo_url` hook (`logos[0]`,
/// or `logos[1]` when there are exactly two; `IndexError` when empty, unreachable because frappe always defines
/// it).
async fn get_app_logo(ctx: &mut Ctx) -> FrappeResult<Json> {
    let ws = settings::website_settings(ctx).await?;
    let logo = settings::website_setting(&ws, "app_logo");
    if truthy(&logo) {
        return Ok(logo);
    }
    let navbar = karat_db::singles::get(&ctx.site, &mut ctx.db, "Navbar Settings").await?;
    if let Some(logo) = navbar.get_str("app_logo").filter(|s| !s.is_empty()) {
        return Ok(Json::String(logo.to_owned()));
    }
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    pick_logo(hooks.list("app_logo_url"))
}

/// `logos[0]`, or `logos[1]` when `len(logos) == 2`.
fn pick_logo(logos: &[Json]) -> FrappeResult<Json> {
    let logo = if logos.len() == 2 {
        logos.get(1)
    } else {
        logos.first()
    };
    logo.cloned()
        .ok_or_else(|| FrappeError::internal("IndexError: list index out of range (app_logo_url)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_hook_like_get_app_logo() {
        let one = [json!("/a.svg")];
        let two = [json!("/a.svg"), json!("/b.svg")];
        let three = [json!("/a.svg"), json!("/b.svg"), json!("/c.svg")];
        assert_eq!(pick_logo(&one).ok(), Some(json!("/a.svg")));
        assert_eq!(pick_logo(&two).ok(), Some(json!("/b.svg")));
        assert_eq!(pick_logo(&three).ok(), Some(json!("/a.svg")));
        assert!(pick_logo(&[]).is_err());
    }

    #[test]
    fn frappe_endpoints_and_templates() {
        use super::super::template_page::Ported;
        let p = Ported::from_endpoint("update-password");
        assert_eq!(p, Some(Ported::UpdatePassword));
        assert_eq!(
            Ported::UpdatePassword.template(),
            "www/update-password.html"
        );
        assert_eq!(Ported::from_endpoint("update_password"), None);
    }
}
