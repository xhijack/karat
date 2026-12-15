//! Halaman `/update-password` (M5 S18, S-WWW-12 bagian (a), FR-DESK-9): `TemplatePage` frappe
//! `www/update-password.html` beserta modul `www/update_password.py` (`no_cache = 1`, `get_context`). Template
//! dirender dari source app lewat [`super::template_page::render`] (varian `Ported::UpdatePassword`), sama seperti
//! halaman U3 lain; form-nya memanggil `frappe.core.doctype.user.user.update_password` (cabang `old_password` untuk
//! user login, cabang `key` dari tautan reset) dan `test_password_strength` lewat JS.

use karat_core::{Ctx, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json, json};

use super::settings::{self, truthy};

/// `www/update_password.py:get_context`: `no_breadcrumbs`, `parents` (tautan "My Account" ke `/me`), dan `logo`.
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

/// `core/doctype/navbar_settings/navbar_settings.py:get_app_logo`: `get_website_settings("app_logo")`, lalu
/// `get_cached_value("Navbar Settings", "Navbar Settings", "app_logo")`, lalu hook `app_logo_url` (`logos[0]`, atau
/// `logos[1]` bila tepat dua; `IndexError` bila kosong, tidak terjangkau karena frappe selalu mendefinisikannya).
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

/// `logos[0]`, atau `logos[1]` bila `len(logos) == 2`.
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
    fn logo_hook_seperti_get_app_logo() {
        let one = [json!("/a.svg")];
        let two = [json!("/a.svg"), json!("/b.svg")];
        let three = [json!("/a.svg"), json!("/b.svg"), json!("/c.svg")];
        assert_eq!(pick_logo(&one).ok(), Some(json!("/a.svg")));
        assert_eq!(pick_logo(&two).ok(), Some(json!("/b.svg")));
        assert_eq!(pick_logo(&three).ok(), Some(json!("/a.svg")));
        assert!(pick_logo(&[]).is_err());
    }

    #[test]
    fn endpoint_dan_template_frappe() {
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
