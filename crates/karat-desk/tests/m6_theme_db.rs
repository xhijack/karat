//! The Karat theme on real pages (DEV-120, K-M6-129): on without config, off with `karat_theme` 0, and its order
//! relative to the Frappe CSS and the user's CSS. The Studio menu follows the same switch (DEV-121).
//!
//! Needs a private DB like `boot_db.rs`; does not write to the DB (the test transaction is discarded). Without
//! `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, SystemClock};
use karat_desk::www::{Page, desk, login};
use karat_http::ServerPaths;
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const THEME: &str = "/assets/karat/css/graphite.css?v=";
const WHITE: &str = "/assets/karat/css/paper.css?v=";
/// The Studio icon in the rail (`dock/frappe/frappe.json`), only in boot when its menu is shown.
const STUDIO: &str = "\"studio-soft\"";

/// A copy of the test site's config with `extra` on top; `null` removes a key, also from the shared config.
fn sites_with(name: &str, extra: &Json) -> Option<PathBuf> {
    let from = PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?);
    let to = std::env::temp_dir().join(format!("karat-m6tema-{name}-{}", std::process::id()));
    std::fs::create_dir_all(to.join(SITE)).unwrap();
    for file in [
        PathBuf::from("common_site_config.json"),
        Path::new(SITE).join("site_config.json"),
    ] {
        let text = std::fs::read_to_string(from.join(&file)).unwrap();
        let mut conf: Json = serde_json::from_str(&text).unwrap();
        let map = conf.as_object_mut().unwrap();
        for (k, v) in extra.as_object().unwrap() {
            map.remove(k);
            if !v.is_null() && file.starts_with(SITE) {
                map.insert(k.clone(), v.clone());
            }
        }
        std::fs::write(to.join(&file), conf.to_string()).unwrap();
    }
    Some(to)
}

/// `/desk` as Administrator and `/login` as Guest with config `extra`. `chosen`: the look Administrator chose,
/// stored in a transaction that is discarded.
async fn pages(name: &str, extra: Json, chosen: Option<&str>) -> Option<(Page, Page)> {
    // Two tests that store `karat_look` of the same user at the same time lock each other.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _serial = SERIAL.lock().await;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sites = sites_with(name, &extra)?;
    let site = karat_db::Sites::new(sites.clone()).get(SITE).await.unwrap();
    let mut out = Vec::new();
    for (user, kind, path) in [
        ("Administrator", "System User", "/desk"),
        ("Guest", "Website User", "/login"),
    ] {
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site.clone(),
            RequestHead::for_test("GET", path, &[("host", SITE)]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(user, Some(kind.into()));
        // An existing token is not written to `tabSessions` again.
        ctx.ext.insert(karat_auth::Session {
            sid: user.into(),
            local_sid: user.into(),
            user: user.into(),
            data: serde_json::Map::from_iter([("csrf_token".into(), json!("uji"))]),
            update_in_cache: false,
        });
        ctx.ext
            .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
        ctx.ext.insert(Arc::new(ServerPaths {
            apps: AppFiles::new(root.join("var/apps")),
            assets: root.join("var/assets").into(),
            sites: PathBuf::new(),
        }));
        karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
        // The cached boot holds the menu according to the `karat_theme` of the previous test.
        let cache = ctx.site.cache.clone();
        cache
            .hdel(karat_desk::boot::BOOTINFO, &[user])
            .await
            .unwrap();
        if let Some(look) = chosen.filter(|_| user != "Guest") {
            let look = karat_core::Value::from(look);
            karat_doc::defaults::set_default(&mut ctx, "karat_look", &look, user, None)
                .await
                .unwrap();
        }
        out.push(if user == "Guest" {
            login::render(&mut ctx, "login").await.unwrap()
        } else {
            desk::render(&mut ctx, "desk").await.unwrap()
        });
        cache
            .hdel(karat_desk::boot::BOOTINFO, &[user])
            .await
            .unwrap();
    }
    std::fs::remove_dir_all(&sites).unwrap();
    let login = out.pop()?;
    Some((out.pop()?, login))
}

/// Stylesheet URLs in `html`, in order.
fn styles(html: &str) -> Vec<&str> {
    html.split("rel=\"stylesheet\" href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect()
}

#[tokio::test]
async fn on_without_config_and_loses_to_user_css() {
    let extra = json!({"karat_theme": null, "app_include_css": ["/files/milik-user.css"]});
    let Some((desk, login)) = pages("nyala", extra, None).await else {
        return;
    };
    let css = styles(&desk.body);
    let theme = css.iter().position(|u| u.starts_with(THEME)).unwrap();
    assert!(
        css[..theme].iter().any(|u| u.contains("/desk.bundle.")),
        "{css:?}"
    );
    assert_eq!(css[theme + 1..], ["/files/milik-user.css"]);
    assert!(desk.link.unwrap().contains(THEME));
    assert!(
        desk.body
            .contains("\"/assets/karat/island/graphite/frappe/dist/")
    );
    assert_eq!(desk.body.matches("/assets/karat/js/look.js?v=").count(), 1);
    assert!(!login.body.contains("/assets/karat/js/"));
    // DEV-121: Studio does not exist in Karat, so neither does its menu. Other modules stay.
    assert!(!desk.body.contains(STUDIO));
    assert!(desk.body.contains("\"flow-soft\""));

    // `login.bundle.css` is written by the page body, after `head`.
    let css = styles(&login.body);
    let theme = css.iter().position(|u| u.starts_with(THEME)).unwrap();
    assert!(css[theme - 1].contains("/website.bundle."), "{css:?}");
}

/// DEV-122: the user's choice only applies to their own pages; login uses the site default.
#[tokio::test]
async fn user_chosen_look_and_site_default() {
    let Some((desk, login)) = pages("pilih", json!({"karat_theme": 1}), Some("paper")).await else {
        return;
    };
    assert!(styles(&desk.body).iter().any(|u| u.starts_with(WHITE)));
    assert!(!desk.body.contains(THEME));
    assert!(
        desk.body
            .contains("\"/assets/karat/island/paper/frappe/dist/")
    );
    assert!(login.body.contains(THEME));

    let site = json!({"karat_theme": "paper"});
    let (desk, login) = pages("site", site, Some("tidak-ada")).await.unwrap();
    for page in [desk, login] {
        assert!(page.body.contains(WHITE), "{}", page.page_name);
        assert!(!page.body.contains(THEME), "{}", page.page_name);
    }
}

#[tokio::test]
async fn off_with_zero() {
    let Some((desk, login)) = pages("mati", json!({"karat_theme": 0}), Some("paper")).await else {
        return;
    };
    assert!(desk.body.contains(STUDIO));
    for page in [desk, login] {
        assert!(!page.body.contains("/assets/karat/"), "{}", page.page_name);
    }
}
