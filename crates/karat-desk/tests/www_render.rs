//! Uji ekuivalensi render template upstream (www §7.6): HTML Karat dibandingkan byte demi byte dengan HTML
//! oracle yang disimpan (`tests/data/*.oracle.html`, ditangkap 7 Des 2026 dari oracle v16.63.1).
//!
//! - `login.oracle.html`: `GET /login` Guest apa adanya. Boot web diambil dari HTML itu sendiri dan disuntikkan
//!   ke konteks, sehingga serialisasi boot (orjson) ikut diuji.
//! - `desk.oracle.html`: `GET /desk` Administrator dengan JSON boot diganti `__BOOT__`, token CSRF `__CSRF__`,
//!   dan sisipan Flow launcher dibuang (DEV-9).
//!
//! Template dibaca dari source app (`KARAT_APPS`, default `var/apps`) dan aset dari `KARAT_ASSETS` (default
//! `var/assets`), hasil `make karat-env`. Tanpa direktori itu uji dilewati.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::AppFiles;
use karat_desk::www::env::{WwwEnv, build};
use karat_desk::www::{RenderVars, template_context};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;

fn workspace_dir(env: &str, default: &str) -> PathBuf {
    std::env::var_os(env).map_or_else(
        || {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(default)
        },
        PathBuf::from,
    )
}

fn www() -> Option<WwwEnv> {
    let apps = workspace_dir("KARAT_APPS", "var/apps");
    let assets = workspace_dir("KARAT_ASSETS", "var/assets");
    if !apps.join("frappe/frappe/www/login.html").is_file() || !assets.join("assets.json").is_file()
    {
        eprintln!("var/apps atau var/assets tidak ada (make karat-env), dilewati");
        return None;
    }
    Some(
        build(
            AppFiles::new(apps),
            assets,
            &["frappe".into(), "karat_fixtures".into()],
        )
        .unwrap(),
    )
}

fn vars(user: &str) -> RenderVars {
    RenderVars {
        user: user.into(),
        lang: "en".into(),
        // common_site_config oracle: socketio_port 9000; base.html mencetak `frappe.socketio_port or 9000`.
        socketio_port: Some(json!(9000)),
    }
}

/// Posisi dan konteks byte pertama yang berbeda, untuk pesan gagal yang terbaca.
fn first_diff(a: &str, b: &str) -> String {
    let pos = a
        .bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let lo = pos.saturating_sub(80);
    let ctx = |s: &str| s.get(lo..(pos + 80).min(s.len())).unwrap_or("").to_owned();
    format!(
        "beda di byte {pos} (karat {} byte, oracle {} byte)\nkarat : {:?}\noracle: {:?}",
        a.len(),
        b.len(),
        ctx(a),
        ctx(b)
    )
}

#[test]
fn login_identik_dengan_oracle() {
    let Some(www) = www() else { return };
    let oracle = include_str!("data/login.oracle.html");
    let start = oracle.find("frappe.boot = ").unwrap() + "frappe.boot = ".len();
    let end = start + oracle[start..].find('\n').unwrap();
    let boot: Json = serde_json::from_str(&oracle[start..end]).unwrap();
    assert_eq!(boot["sitename"], "oracle.localhost");

    let hooks = karat_sdk::hooks::get_hooks(&["frappe", "karat_fixtures"]).unwrap();
    let signup = www
        .render_bare("frappe/templates/signup.html", "en")
        .unwrap();
    let mut c = Map::new();
    // get_website_settings() untuk Website Settings fixture.
    c.insert("top_bar_items".into(), json!([]));
    c.insert("footer_items".into(), json!([]));
    c.insert("disable_signup".into(), json!(1));
    c.insert(
        "web_include_js".into(),
        Json::Array(hooks.list("web_include_js").to_vec()),
    );
    c.insert(
        "web_include_css".into(),
        Json::Array(hooks.list("web_include_css").to_vec()),
    );
    c.insert(
        "web_include_icons".into(),
        Json::Array(hooks.list("web_include_icons").to_vec()),
    );
    c.insert(
        "theme".into(),
        json!({"name": "Standard", "theme_url": "/assets/css/standard_style.css"}),
    );
    c.insert(
        "favicon".into(),
        json!("/assets/frappe/images/frappe-favicon.svg"),
    );
    c.insert("boot".into(), boot);
    // TemplatePage + login.py:get_context.
    c.insert("name".into(), json!("login"));
    c.insert("path".into(), json!("login"));
    c.insert("route".into(), json!("login"));
    c.insert("template".into(), json!("www/login.html"));
    c.insert("build_version".into(), json!(www.manifest.build_version()));
    c.insert("no_header".into(), json!(true));
    c.insert("for_test".into(), json!("login.html"));
    c.insert("title".into(), json!("Login"));
    c.insert("hide_login".into(), json!(true));
    c.insert("provider_logins".into(), json!([]));
    c.insert("show_footer_on_login".into(), json!(0));
    c.insert("disable_user_pass_login".into(), json!(0));
    c.insert(
        "logo".into(),
        json!("/assets/frappe/images/frappe-framework-logo.svg"),
    );
    c.insert("app_name".into(), json!("Frappe"));
    c.insert("signup_form_template".into(), json!(signup));
    c.insert("login_label".into(), json!("Email"));
    c.insert("login_with_email_link".into(), json!(1));
    let tags = karat_desk::www::login::metatags(&c, "en");
    c.insert("metatags".into(), Json::Object(tags.into_iter().collect()));
    c.insert("base_template_path".into(), json!("templates/base.html"));
    c.insert("url_prefix".into(), json!(""));
    c.insert("pathname".into(), json!("login"));

    let (html, preload) = www
        .render("www/login.html", template_context(&vars("Guest"), &c))
        .unwrap();
    let html = html.replace(
        "<!-- csrf_token -->",
        "<script>frappe.csrf_token = \"None\";</script>",
    );
    assert!(!html.contains("{{"), "variabel template tidak terdefinisi");
    assert!(html == oracle, "{}", first_diff(&html, oracle));
    // Header Link oracle (www §3.1).
    assert_eq!(
        preload.link_header(&www.manifest.build_version()).unwrap(),
        "</assets/frappe/dist/css/website.bundle.KMSTKB73.css>; rel=preload; as=style,</assets/frappe/dist/css/login.bundle.VI46WCZ6.css>; rel=preload; as=style,</assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js>; rel=preload; as=script,</website_script.js>; rel=preload; as=script,</assets/frappe/icons/lucide/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/timeless/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/espresso/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin"
    );
}

#[test]
fn desk_identik_dengan_oracle() {
    let Some(www) = www() else { return };
    let oracle = include_str!("data/desk.oracle.html");
    let hooks = karat_sdk::hooks::get_hooks(&["frappe", "karat_fixtures"]).unwrap();
    let mut c = Map::new();
    c.insert(
        "favicon".into(),
        json!("/assets/frappe/images/frappe-favicon.svg"),
    );
    karat_desk::www::desk::desk_context(
        &mut c,
        &karat_desk::www::desk::DeskInputs {
            hooks: &hooks,
            build_version: www.manifest.build_version(),
            lang: "en".into(),
            boot: json!({"lang": "en", "desk_theme": "Light"}),
            csrf_token: "__CSRF__".into(),
            app_name: json!("Frappe"),
            conf_app_include_js: None,
            conf_app_include_css: None,
            google_analytics_id: Json::Null,
            google_analytics_anonymize_ip: Json::Null,
        },
    )
    .unwrap();
    let (html, preload) =
        karat_desk::www::desk::render_desk(&www, &vars("Administrator"), &c).unwrap();
    let html = html.replace(
        r#"frappe.boot = {"lang":"en","desk_theme":"Light"};"#,
        "frappe.boot = __BOOT__;",
    );
    assert!(html == oracle, "{}", first_diff(&html, oracle));
    // www §2.10: 12 dari 15 link muat dalam 1000 byte.
    let link = preload.link_header(&www.manifest.build_version()).unwrap();
    assert_eq!(link.split(",<").count(), 12);
    assert!(link.len() <= 1000);
    assert!(link.ends_with("</assets/frappe/icons/timeless/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin"));
}
