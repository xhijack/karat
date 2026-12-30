//! The Karat theme on Desk and login pages (DEV-120, K-M6-129, docs/design-system.md): one stylesheet after the
//! Frappe CSS, and the CSS of the Vue Desk panels with the Karat tokens already in it. `karat_http::brand` serves
//! the files.

use karat_core::{Ctx, FrappeResult, SiteConfig};
use karat_http::brand::Look;
use serde_json::{Map, Value as Json};

/// `DefaultValue` key for the look the user chose (DEV-122), written by `look.js` through
/// `set_session_default_values`.
const USER_LOOK: &str = "karat_look";

/// `karat_theme` in the site config: on by default, `0` or `false` brings back the Frappe look.
pub fn enabled(config: &SiteConfig) -> bool {
    config.get("karat_theme").is_none()
        || (config.truthy("karat_theme") && config.int("karat_theme") != Some(0))
}

/// The site's default look: the look named in `karat_theme`, or Graphite. None when the theme is off.
fn site_look(config: &SiteConfig) -> Option<Look> {
    enabled(config).then(|| {
        config
            .str("karat_theme")
            .and_then(Look::from_name)
            .unwrap_or(Look::Graphite)
    })
}

/// The look for the session user: their own choice, or the site default. None when the theme is off.
pub async fn look(ctx: &mut Ctx) -> FrappeResult<Option<Look>> {
    let Some(site) = site_look(&ctx.site.config) else {
        return Ok(None);
    };
    let user = ctx.user.clone();
    let defaults = karat_doc::defaults::get_defaults(ctx, &user).await?;
    let chosen = karat_doc::defaults::first_of(defaults.get(USER_LOOK));
    let chosen = chosen.as_ref().and_then(Json::as_str);
    Ok(Some(chosen.and_then(Look::from_name).unwrap_or(site)))
}

/// Point the CSS of the Vue panels (`<name>.island.css`) in `assets_json` to the themed version.
pub fn retarget_islands(look: Look, assets: &mut Map<String, Json>) {
    for (key, value) in assets {
        if !key.ends_with(".island.css") {
            continue;
        }
        let themed = value
            .as_str()
            .and_then(|url| karat_http::brand::theme_island_css(look, url));
        if let Some(url) = themed {
            *value = Json::String(url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(v: Json) -> SiteConfig {
        let Json::Object(m) = v else {
            panic!("test config must be an object")
        };
        SiteConfig(m)
    }

    #[test]
    fn on_unless_turned_off() {
        for (on, look) in [
            (json!({}), Look::Graphite),
            (json!({"karat_theme": null}), Look::Graphite),
            (json!({"karat_theme": 1}), Look::Graphite),
            (json!({"karat_theme": "graphite"}), Look::Graphite),
            (json!({"karat_theme": "paper"}), Look::Paper),
            (json!({"karat_theme": "tidak-ada"}), Look::Graphite),
        ] {
            assert_eq!(site_look(&config(on.clone())), Some(look), "{on}");
        }
        for off in [json!(0), json!(false), json!("0")] {
            let c = json!({"karat_theme": off});
            assert!(!enabled(&config(c.clone())), "{c}");
            assert_eq!(site_look(&config(c)), None);
        }
    }

    #[test]
    fn only_vue_panel_css_is_redirected() {
        let Json::Object(mut assets) = json!({
            "frappe.chart.island.css": "/assets/frappe/dist/island/frappe.island.X.css",
            "frappe.chart.island.js": "/assets/frappe/dist/island/frappe.chart.island.X.js",
            "desk.bundle.css": "/assets/frappe/dist/css/desk.bundle.Y.css",
            "luar.island.css": "https://cdn.example.com/luar.island.Z.css",
        }) else {
            unreachable!()
        };
        let before = assets.clone();
        retarget_islands(Look::Paper, &mut assets);
        let chart = assets["frappe.chart.island.css"].as_str().unwrap();
        assert!(
            chart.starts_with(
                "/assets/karat/island/paper/frappe/dist/island/frappe.island.X.css?v="
            ),
            "{chart}"
        );
        for k in [
            "frappe.chart.island.js",
            "desk.bundle.css",
            "luar.island.css",
        ] {
            assert_eq!(assets[k], before[k], "{k}");
        }
    }
}
