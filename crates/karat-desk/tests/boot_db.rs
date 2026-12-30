//! Desk boot from a real DB (FR-DESK-2, FR-DESK-6, docs/m1/boot.md, docs/m4/boot.md): key order of a fresh oracle
//! boot, the `user` content that the Desk router and forms read (J5, J6), the `last_known_versions` branch (gaps
//! C6), per-user navigation compared with the oracle boot corpus v4 (`tests/data/boot-nav_*.json`), `__messages`,
//! and the `bootinfo` cache in Karat's Redis (S13; key order of the cached variant, Redis unreachable).
//!
//! Needs a private DB with the snapshot and `var/apps` + `var/assets` (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s5 KARAT_SITES_DIR=var/sites-s5 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s5 cargo test -p karat-desk --test boot_db
//! ```
//!
//! All writes happen in test transactions that are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_desk::boot;
use karat_http::ServerPaths;
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// Keys of a fresh v16.63.1 oracle boot for Administrator (recorded in boot.md Appendix B), in insertion order.
const ORACLE_KEYS: [&str; 90] = [
    "user",
    "sitename",
    "sysdefaults",
    "server_date",
    "user_info",
    "page_info",
    "allowed_reports",
    "workspaces",
    "dashboards",
    "app_rail_host",
    "dock",
    "module_sidebars",
    "entity_module",
    "canonical_shell",
    "home_shell",
    "app_data",
    "studio_apps",
    "letter_heads",
    "active_domains",
    "all_domains",
    "doctype_layouts",
    "module_app",
    "code_only_module_heirs",
    "single_types",
    "nested_set_doctypes",
    "tree_view_doctypes",
    "home_page",
    "lang",
    "__messages",
    "timezone_info",
    "max_file_size",
    "file_chunk_size",
    "developer_mode",
    "socketio_port",
    "print_css",
    "home_folder",
    "navbar_settings",
    "notification_settings",
    "onboarding_tours",
    "time_zone",
    "docs",
    "versions",
    "error_report_email",
    "calendars",
    "treeviews",
    "has_awesomebar_search",
    "lang_dict",
    "success_action",
    "email_accounts",
    "all_accounts",
    "sms_gateway_enabled",
    "frequently_visited_links",
    "link_preview_doctypes",
    "additional_filters_config",
    "desk_settings",
    "app_logo_url",
    "link_title_doctypes",
    "link_settings",
    "web_form_request_forms",
    "translated_doctypes",
    "doctype_ptype_map",
    "subscription_conf",
    "is_fc_site",
    "cloud_settings",
    "is_v2_site",
    "enable_address_autocompletion",
    "setup_wizard_completed_apps",
    "desktop_icon_urls",
    "desktop_icon_style",
    "desktop_page",
    "custom_icons",
    "change_log",
    "metadata_version",
    "notes",
    "flow_enabled",
    "notification_unread_count",
    "assets_json",
    "ui_islands",
    "read_only",
    "telemetry_site_age",
    "telemetry_provider",
    "flow_supported_file_types",
    "disable_async",
    "setup_complete",
    "apps_data",
    "desk_theme",
    "has_app_updates",
    "show_external_link_warning",
    "show_gravatar_deletion_prompt",
    "show_new_navigation_prompt",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `bootinfo` cache (Karat's Redis, `boot::BOOTINFO` per user) is shared by all tests in this binary, which run
/// in parallel. A test that deletes a user's entry and then calls `sessions_get` can read a bootinfo that another
/// test has just written for the same user from its own DB state (S18b closing run `20261213T035846Z`:
/// `home_page_page_and_desktop` got the `home_page` "desktop" of `administrator_boot_like_oracle` after the
/// UPDATE of `desktop:home_page` in its transaction). Tests that use `sessions_get` hold this lock (the `SERIAL`
/// pattern of `pool_db.rs`, `auth_db.rs`).
static BOOT_SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    ctx_as("Administrator").await
}

async fn ctx_as(user: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let root = repo_root();
    if !root.join("var/apps/frappe/frappe/modules.txt").exists()
        || !root.join("var/assets/assets.json").exists()
    {
        eprintln!("var/apps or var/assets does not exist, skipped");
        return None;
    }
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/desk", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some("System User".into()));
    // Meta forms (`__kanban_column_fields`, `masked_fields`) go through `PermBridge`, which the pipeline sets in
    // production.
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    // M5 S10: boot reads `is_job_enqueued` (legacy_gravatar_cleanup) from the site's job queue; Inline test queue.
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    Some(ctx)
}

/// Navigation corpus of the oracle v4 boot per user (`tests/data/boot-nav-record.sh`).
fn nav_corpus(file: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("boot-nav_{file}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// The first difference between two JSON values, including object key order (boot is sent as is).
fn first_diff(path: &str, a: &Json, b: &Json) -> Option<String> {
    match (a, b) {
        (Json::Object(x), Json::Object(y)) => {
            let kx: Vec<&String> = x.keys().collect();
            let ky: Vec<&String> = y.keys().collect();
            if kx != ky {
                return Some(format!("{path}: key {kx:?} != {ky:?}"));
            }
            x.iter()
                .find_map(|(k, v)| first_diff(&format!("{path}.{k}"), v, &y[k]))
        }
        (Json::Array(x), Json::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: length {} != {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (v, w))| first_diff(&format!("{path}[{i}]"), v, w))
        }
        (Json::Number(x), Json::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some(format!("{path}: {a} != {b}")),
    }
}

fn strs(v: &Json) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn administrator_boot_like_oracle() {
    let _serial = BOOT_SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // The Redis bootinfo cache (S13) of an earlier run is dropped: the first boot must be fresh.
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    // Snapshot: last_known_versions NULL -> boot writes it (C6); start again from that state.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `last_known_versions` = NULL WHERE `name` = 'Administrator'",
        &[],
    )
    .await
    .unwrap();
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    let keys: Vec<&str> = b.as_object().unwrap().keys().map(String::as_str).collect();
    let expected: Vec<&str> = ORACLE_KEYS
        .iter()
        .copied()
        .filter(|k| {
            !matches!(*k, "developer_mode" | "socketio_port") || ctx.site.config.get(k).is_some()
        })
        .collect();
    assert_eq!(keys, expected);

    let user = &b["user"];
    let n_roles = karat_db::sql(&mut ctx.db, "SELECT COUNT(*) AS n FROM `tabRole`", &[])
        .await
        .unwrap()[0]["n"]
        .clone();
    // J6: Administrator holds every tabRole; with empty roles a new form does not show.
    assert_eq!(
        Value::Int(user["roles"].as_array().unwrap().len() as i64),
        n_roles
    );
    for key in [
        "can_create",
        "can_write",
        "can_read",
        "can_delete",
        "can_print",
        "can_email",
        "can_get_report",
        "can_export",
        "all_read",
        "can_search",
    ] {
        assert!(strs(&user[key]).contains(&"KT Simple"), "{key}");
    }
    // Fixture v3 (M3-D16): KT Validate and KT Ref Doc are submittable too; fixture v4 (G1) adds KT Attach, KT Sub
    // Hash, and KT Sub NoSubmit (oracle boot v4 of Administrator); fixture v5 (G1 M5) adds KT Queued Submit
    // (submittable, `queue_in_background`). `load_user` uses `list(set(...))`, so the oracle's order follows Python's
    // per-process set hash; the content is compared.
    let mut can_submit = strs(&user["can_submit"]);
    can_submit.sort_unstable();
    assert_eq!(
        can_submit,
        vec![
            "KT Attach",
            "KT Queued Submit",
            "KT Ref Doc",
            "KT Sub Hash",
            "KT Sub NoSubmit",
            "KT Submittable",
            "KT Validate"
        ]
    );
    for key in [
        "can_read",
        "can_create",
        "can_write",
        "can_search",
        "all_read",
    ] {
        assert!(!strs(&user[key]).contains(&"KT Child"), "{key}");
    }
    // KT Single: a single with create falls into the write branch (boot.md §2.6).
    assert!(strs(&user["can_write"]).contains(&"KT Single"));
    assert!(!strs(&user["can_create"]).contains(&"KT Single"));
    assert_eq!(user["user_permissions"], serde_json::json!({}));
    assert_eq!(user["impersonated_by"], Json::Null);
    // J2: the two sources of setup_complete.
    assert_eq!(b["sysdefaults"]["setup_complete"], Json::Bool(true));
    assert_eq!(user["defaults"]["setup_complete"], Json::String("0".into()));
    assert_eq!(b["setup_complete"], Json::Bool(true));
    assert_eq!(b["home_page"], Json::String("desktop".into()));
    assert_eq!(b["active_domains"], serde_json::json!([""]));
    assert_eq!(b["change_log"], serde_json::json!([]));
    assert_eq!(b["sitename"], Json::String(SITE.into()));
    // docs: Print Settings, meta Page + Has Role, default Country, enabled Currency.
    let docs = b["docs"].as_array().unwrap();
    assert_eq!(docs[0]["doctype"], Json::String(":Print Settings".into()));
    assert_eq!(docs[1]["name"], Json::String("Page".into()));
    assert_eq!(docs[2]["name"], Json::String("Has Role".into()));

    // C6: last_known_versions is written as json.dumps(get_versions()) in the request transaction (no commit here).
    let lkv = karat_db::sql(
        &mut ctx.db,
        "SELECT `last_known_versions` FROM `tabUser` WHERE `name` = 'Administrator'",
        &[],
    )
    .await
    .unwrap()[0]["last_known_versions"]
        .clone();
    let Value::Str(lkv) = lkv else {
        panic!("last_known_versions was not written: {lkv:?}")
    };
    assert!(
        lkv.starts_with(r#"{"frappe": {"title": "Frappe Framework", "description": "#),
        "{lkv}"
    );
    assert!(lkv.contains(r#""branch": "", "color": null, "logo": "/assets/frappe/images/frappe-framework-logo.svg", "version": "16.63.1"}"#));
    // Second boot, from the bootinfo cache (sessions.py:get, infra.md 2.4): the key order equals a fresh boot except
    // that `change_log` is replaced by `from_cache`; in `user` there is `recent` ("null") before the hook keys.
    let b2 = boot::sessions_get(&mut ctx).await.unwrap();
    let keys2: Vec<&str> = b2.as_object().unwrap().keys().map(String::as_str).collect();
    let expected2: Vec<&str> = expected
        .iter()
        .map(|k| if *k == "change_log" { "from_cache" } else { *k })
        .collect();
    assert_eq!(keys2, expected2);
    assert_eq!(b2["from_cache"], serde_json::json!(1));
    assert_eq!(b2["user"]["recent"], Json::String("null".into()));
    let user_keys =
        |b: &Json| -> Vec<String> { b["user"].as_object().unwrap().keys().cloned().collect() };
    let mut u1 = user_keys(&b);
    let n = u1.len();
    u1.insert(n - 2, "recent".into());
    assert_eq!(user_keys(&b2), u1);
    assert_eq!(b2["metadata_version"], b["metadata_version"]);
    // The get_bootinfo part is identical to a fresh boot; the other keys are computed again.
    for k in &expected {
        if !matches!(*k, "change_log" | "user") {
            assert_eq!(b2[k], b[k], "{k}");
        }
    }
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `sessions.py:get` with Redis unreachable: boot is always fresh, `messages` holds the Redis message before
/// `change_log`, and `metadata_version` is new on every boot (get/set are swallowed).
#[tokio::test]
async fn boot_with_redis_unreachable() {
    let _serial = BOOT_SERIAL.lock().await;
    let Some(ctx0) = ctx().await else {
        return;
    };
    let backend = Arc::new(karat_core::cache::MemoryBackend::default());
    backend.set_unreachable(true);
    let site = Arc::new(karat_core::Site::new(
        SITE,
        ctx0.site.config.clone(),
        ctx0.site.pool.clone(),
        karat_core::SiteCache::new(backend, "karat_redis_mati"),
        Arc::default(),
    ));
    drop(ctx0);
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/desk", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    // Meta forms (`__kanban_column_fields`, `masked_fields`) go through `PermBridge`, which the pipeline sets in
    // production.
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    let root = repo_root();
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    // M5 S10: Inline test queue for boot's `is_job_enqueued` (the job queue is not a cache: it stays set).
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    let keys: Vec<&str> = b.as_object().unwrap().keys().map(String::as_str).collect();
    let i = keys.iter().position(|k| *k == "messages").unwrap();
    assert_eq!(keys[i + 1], "change_log");
    assert_eq!(keys[i - 1], "custom_icons");
    assert_eq!(b["messages"], serde_json::json!([boot::REDIS_DOWN_MESSAGE]));
    let b2 = boot::sessions_get(&mut ctx).await.unwrap();
    assert!(b2.get("from_cache").is_none());
    assert_ne!(b2["metadata_version"], b["metadata_version"]);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Boot of `/desk` for every user of corpus v4 (Administrator, user_limited, user_perm, user_perm2): the key order
/// equals a fresh Administrator boot, and the navigation keys `load_desktop_data` + `code_only_module_heirs` are
/// exactly those of the oracle boot (M4-D6: S-BOOT-01..13 are no longer recorded). A counter makes sure that no
/// user is left out.
#[tokio::test]
async fn boot_navigation_per_user_like_oracle() {
    let _serial = BOOT_SERIAL.lock().await;
    const USERS: [(&str, &str); 4] = [
        ("administrator", "Administrator"),
        ("user_limited", "user_limited@example.com"),
        ("user_perm", "user_perm@example.com"),
        ("user_perm2", "user_perm2@example.com"),
    ];
    let mut compared = 0;
    for (file, user) in USERS {
        let Some(mut ctx) = ctx_as(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        ctx.site.cache.hdel(boot::BOOTINFO, &[user]).await.unwrap();
        let b = boot::sessions_get(&mut ctx).await.unwrap();
        let keys: Vec<&str> = b.as_object().unwrap().keys().map(String::as_str).collect();
        let expected: Vec<&str> = ORACLE_KEYS
            .iter()
            .copied()
            .filter(|k| {
                !matches!(*k, "developer_mode" | "socketio_port")
                    || ctx.site.config.get(k).is_some()
            })
            .collect();
        assert_eq!(keys, expected, "{user}");
        let corpus = nav_corpus(file);
        for (key, value) in corpus["keys"].as_object().unwrap() {
            if let Some(d) = first_diff(&format!("{file}.{key}"), value, &b[key]) {
                panic!("{d}");
            }
        }
        ctx.site.cache.hdel(boot::BOOTINFO, &[user]).await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        compared += 1;
    }
    assert_eq!(compared, USERS.len());
}

/// `boot.py:load_print_css` follows the Print Style, and `templates/styles/standard.css` comes from the last
/// installed app that has it (G1A-3, docs/m6/review-g1.md; `utils/jinja.py:_get_jloader`).
#[tokio::test]
async fn print_css_is_computed() {
    let _serial = BOOT_SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("karat-boot-css-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("app_css/app_css/templates/styles/standard.css");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, ".app { font: {{ font }} }").unwrap();
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: karat_http::layered_apps(dir.clone(), Vec::new()),
        assets: repo_root().join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    karat_db::globals::prime_installed_apps(&ctx.site, vec!["frappe".into()]);
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabPrint Style` SET `css` = '.uji {}' WHERE `name` = 'Redesign'",
        &[],
    )
    .await
    .unwrap();
    let user = ["Administrator"];
    ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
    let boot = boot::sessions_get(&mut ctx).await;
    ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
    let boot = boot.unwrap();
    let css = boot["print_css"].as_str().unwrap();
    assert!(
        css.starts_with("@media screen {") && css.ends_with("\n.uji {}"),
        "{css}"
    );
    karat_db::globals::prime_installed_apps(&ctx.site, vec!["frappe".into(), "app_css".into()]);
    let env = karat_desk::www::env::WwwEnv::for_ctx(&mut ctx)
        .await
        .unwrap();
    let context = minijinja::context! { font => "Uji" };
    let (css, _) = env
        .render("templates/styles/standard.css", context)
        .unwrap();
    assert_eq!(css, ".app { font: Uji }");
    std::fs::remove_dir_all(&dir).unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `__messages` of a fresh oracle boot (`scripts/record-boot.sh`).
fn recorded_messages() -> Json {
    let boot: Json = serde_json::from_str(include_str!("../data/boot-administrator.json")).unwrap();
    boot["keys"]["__messages"].clone()
}

/// V9: full Administrator boot for `installed_apps = ["frappe"]` with app files only from the embedded package (a
/// `karat new-site` site, M6 acceptance 1). The comparison with `bench new-site` belongs to S7b.
#[tokio::test]
async fn frappe_only_boot_from_embedded_pack() {
    let _serial = BOOT_SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    karat_db::globals::prime_installed_apps(&ctx.site, vec!["frappe".into()]);
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new()),
        assets: repo_root().join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    let user = ["Administrator"];
    ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
    let boot = boot::sessions_get(&mut ctx).await;
    ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
    let boot = boot.unwrap();
    assert_eq!(boot["versions"], serde_json::json!({"frappe": "16.63.1"}));
    assert_eq!(boot["__messages"], recorded_messages());
    let golden: Json = serde_json::from_str(include_str!("data/print_css.json")).unwrap();
    assert_eq!(boot["print_css"], golden["boot"]);
    // `boot.py:get_desktop_icon_urls`: the icon names of `public/` are in the package (K-M6-8).
    let icons = &boot["desktop_icon_urls"]["frappe"];
    for (variant, count) in [("subtle", 10), ("solid", 9)] {
        let urls = icons[variant].as_array().unwrap();
        assert_eq!(urls.len(), count, "{variant}");
        assert_eq!(
            urls[0],
            format!("assets/frappe/icons/desktop_icons/{variant}/automation.svg")
        );
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `translate.py:get_messages_for_boot`: Translation of the parent language, then of the language itself, then CLDR
/// country names for `en`. Without Translation the content equals the oracle boot. Boot in other languages stays
/// open (K-M6-116).
#[tokio::test]
async fn messages_from_translation() {
    let _serial = BOOT_SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let user = ["Administrator"];
    ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
    let mut messages = Vec::new();
    for lang in ["en", "id"] {
        // `boot.py:get_bootinfo` uses `set_user_lang`: the user's language, not the request's language.
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabUser` SET `language` = ? WHERE `name` = 'Administrator'",
            &[lang.into()],
        )
        .await
        .unwrap();
        let boot = boot::sessions_get(&mut ctx).await;
        ctx.site.cache.hdel(boot::BOOTINFO, &user).await.unwrap();
        let boot = boot.unwrap();
        assert_eq!(boot["lang"], lang);
        messages.push(boot["__messages"].clone());
    }
    assert_eq!(messages, [recorded_messages(), serde_json::json!({})]);
    for (name, lang, source, translated, context) in [
        ("karat-uji-1", "en", "Search", "Cari", None),
        ("karat-uji-2", "en", "Czech Republic", "Ceko", None),
        ("karat-uji-3", "pt", "Search", "Procurar", None),
        ("karat-uji-4", "pt", "Save", "Guardar", Some("Tombol")),
        ("karat-uji-5", "pt-BR", "Search", "Buscar", None),
    ] {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabTranslation` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
             `idx`, `contributed`, `language`, `source_text`, `translated_text`, `context`) VALUES (?, NOW(6), \
             NOW(6), 'Administrator', 'Administrator', 0, 0, 0, ?, ?, ?, ?)",
            &[
                name.into(),
                lang.into(),
                source.into(),
                translated.into(),
                context.map_or(karat_core::Value::Null, Into::into),
            ],
        )
        .await
        .unwrap();
    }
    use karat_desk::search::translate::dictionary;
    let en = dictionary(&mut ctx, "en").await.unwrap();
    assert_eq!(en["Search"], "Cari");
    assert_eq!(en["Czech Republic"], "Czechia");
    assert_eq!(
        Json::Object(dictionary(&mut ctx, "pt-BR").await.unwrap()),
        serde_json::json!({ "Search": "Buscar", "Save:Tombol": "Guardar" })
    );
    // Empty `source_text` with a `context`: a TypeError that is swallowed, the rest of the dictionary is not read.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabTranslation` SET `source_text` = NULL WHERE `name` = 'karat-uji-4'",
        &[],
    )
    .await
    .unwrap();
    assert!(dictionary(&mut ctx, "pt-BR").await.unwrap().is_empty());
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `custom_icon.py:get_symbols`: the Custom Icons of fixture v4 equal the oracle boot v4 (`kt4-icon-plain`,
/// `kt4-icon-stroke`, G1 recording), and an SVG changed in the DB is visible at once (no recording).
#[tokio::test]
async fn custom_icons_from_db() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let symbols = boot::custom_icon::get_symbols(&mut ctx).await.unwrap();
    assert_eq!(
        Json::Array(symbols),
        serde_json::json!([
            {
                "name": "kt4-icon-plain",
                "symbol": "<symbol viewBox=\"0 0 16 16\" id=\"icon-kt4-icon-plain\" stroke=\"none\"><rect x=\"2\" \
                           y=\"2\" width=\"12\" height=\"12\" fill=\"#2490ef\" /></symbol>"
            },
            {
                "name": "kt4-icon-stroke",
                "symbol": "<symbol viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" \
                           stroke-linecap=\"round\" stroke-linejoin=\"round\" id=\"icon-kt4-icon-stroke\"><circle \
                           cx=\"12\" cy=\"12\" r=\"10\" /><path d=\"M12 8v8\" /></symbol>"
            }
        ])
    );
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabCustom Icon` SET `svg` = '<svg xmlns=\"http://www.w3.org/2000/svg\"><g/></svg>' \
         WHERE `name` = 'kt4-icon-plain'",
        &[],
    )
    .await
    .unwrap();
    let symbols = boot::custom_icon::get_symbols(&mut ctx).await.unwrap();
    assert_eq!(
        symbols[0]["symbol"],
        Json::String("<symbol id=\"icon-kt4-icon-plain\" stroke=\"none\"><g /></symbol>".into())
    );
    // Broken SVG in the DB (past validate): an error like upstream's `ParseError`, not D-4.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabCustom Icon` SET `svg` = '<svg' WHERE `name` = 'kt4-icon-plain'",
        &[],
    )
    .await
    .unwrap();
    let err = boot::custom_icon::get_symbols(&mut ctx).await.unwrap_err();
    assert_ne!(err.exc, ExcType::NotImplementedError);
    // Internal DTD subset (also only through a row without validate): D-4 S-BOOT-30.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabCustom Icon` SET `svg` = '<!DOCTYPE svg [<!ENTITY e \"x\">]>\
         <svg xmlns=\"http://www.w3.org/2000/svg\">&e;</svg>' WHERE `name` = 'kt4-icon-plain'",
        &[],
    )
    .await
    .unwrap();
    let err = boot::custom_icon::get_symbols(&mut ctx).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    // Review G2 A-1: an SVG nested 5000 levels deep (passes upstream `CustomIcon.validate`) used to abort the process
    // (stack overflow). Now it is a `RecursionError` like upstream `_serialize_xml`, wrapped by
    // `www/desk.py:get_context` into `SessionBootFailed` per request; the next request in the same process still
    // works.
    let deep = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\">{}{}</svg>",
        "<g>".repeat(5000),
        "</g>".repeat(5000)
    );
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabCustom Icon` SET `svg` = ? WHERE `name` = 'kt4-icon-plain'",
        &[Value::Str(deep)],
    )
    .await
    .unwrap();
    let err = boot::custom_icon::get_symbols(&mut ctx).await.unwrap_err();
    assert_ne!(err.exc, ExcType::NotImplementedError);
    assert!(err.message.contains("RecursionError"), "{err}");
    let err = karat_desk::www::desk::session_boot(&mut ctx)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::SessionBootFailed);
    ctx.db.rollback_and_chain().await.unwrap();
    let symbols = boot::custom_icon::get_symbols(&mut ctx).await.unwrap();
    assert_eq!(symbols.len(), 2);
}

/// `boot.py:get_link_settings` equals the result of the upstream function on the oracle per user (computed
/// read-only with Python in the oracle backend container, then rollback; 12 Dec 2026): only User has
/// `show_image_in_link`, and `get_image_field` requires `read` permission (KT User does not have it). Boot calls it
/// only when `enable_combobox_link_field` is set (snapshot 0, so `{}`).
#[tokio::test]
async fn link_settings_like_oracle() {
    let _serial = BOOT_SERIAL.lock().await;
    let user_image = serde_json::json!({"User": {"image_field": "user_image"}});
    let cases = [
        ("Administrator", "System User", user_image.clone()),
        (
            "user_limited@example.com",
            "System User",
            serde_json::json!({}),
        ),
        (
            "user_perm@example.com",
            "System User",
            serde_json::json!({}),
        ),
        (
            "user_perm2@example.com",
            "System User",
            serde_json::json!({}),
        ),
        ("user_website@example.com", "Website User", user_image),
    ];
    for (user, user_type, want) in cases {
        let Some(mut ctx) = ctx_as(user).await else {
            return;
        };
        ctx.set_user(user, Some(user_type.into()));
        let got = boot::link_settings(&mut ctx).await.unwrap();
        assert_eq!(Json::Object(got), want, "{user}");
    }
    // Through boot: snapshot `enable_combobox_link_field = 0` -> `{}`; 1 -> get_link_settings.
    let Some(mut ctx) = ctx().await else {
        return;
    };
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    assert_eq!(b["link_settings"], serde_json::json!({}));
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    let mut ss = (*ctx.system_settings).clone();
    ss.values
        .insert("enable_combobox_link_field".into(), Some("1".into()));
    ctx.system_settings = Arc::new(ss);
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    assert_eq!(
        b["link_settings"],
        serde_json::json!({"User": {"image_field": "user_image"}})
    );
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `add_home_page`: the snapshot's `desktop:home_page` `workspace` is not a Page -> `"desktop"` without a Page
/// document. A Page that may be read goes into `docs` and becomes `home_page`; a Page without permission (System
/// Manager role) -> `"desktop"` and the message is cleared (`clear_last_message`).
#[tokio::test]
async fn home_page_page_and_desktop() {
    let _serial = BOOT_SERIAL.lock().await;
    for (user, page_expected) in [("Administrator", true), ("user_limited@example.com", false)] {
        let Some(mut ctx) = ctx_as(user).await else {
            return;
        };
        let pages = |b: &Json| -> Vec<String> {
            b["docs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["doctype"] == "Page")
                .map(|d| d["name"].as_str().unwrap().to_owned())
                .collect()
        };
        ctx.site.cache.hdel(boot::BOOTINFO, &[user]).await.unwrap();
        let b = boot::sessions_get(&mut ctx).await.unwrap();
        assert_eq!(b["home_page"], "desktop", "{user}");
        assert!(pages(&b).is_empty(), "{user}");
        ctx.site.cache.hdel(boot::BOOTINFO, &[user]).await.unwrap();
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabDefaultValue` SET `defvalue` = 'permission-manager' \
             WHERE `parent` = '__default' AND `defkey` = 'desktop:home_page'",
            &[],
        )
        .await
        .unwrap();
        let b = boot::sessions_get(&mut ctx).await.unwrap();
        if page_expected {
            assert_eq!(b["home_page"], "permission-manager");
            assert_eq!(pages(&b), ["permission-manager"]);
        } else {
            assert_eq!(b["home_page"], "desktop", "{user}");
            assert!(pages(&b).is_empty(), "{user}");
            assert!(ctx.message_log.is_empty(), "{:?}", ctx.message_log);
        }
        ctx.site.cache.hdel(boot::BOOTINFO, &[user]).await.unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
    }
}

/// `get_notification_settings` for `user_nosettings` (fixture v4, the only user without the document): the document
/// is made by `create_notification_settings` (name = user, email types = enabled Notification Types except the
/// `notification_skip_email_types` hook's `Alert`, default order), `flags.commit` is set, and boot contains it.
/// Read-only mode -> `DoesNotExistError`. The transaction is rolled back.
#[tokio::test]
async fn notification_settings_created_for_new_user() {
    let _serial = BOOT_SERIAL.lock().await;
    const USER: &str = "user_nosettings@example.com";
    let Some(mut ctx) = ctx_as(USER).await else {
        return;
    };
    let n = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabNotification Settings` WHERE `name` = ?",
        &[Value::from(USER)],
    )
    .await
    .unwrap()
    .len();
    assert_eq!(n, 0, "v4 snapshot: {USER} without Notification Settings");
    ctx.flags.read_only = true;
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
    let err = boot::sessions_get(&mut ctx).await.unwrap_err();
    assert_eq!(err.exc, ExcType::DoesNotExistError);
    ctx.flags.read_only = false;
    ctx.message_log.clear();
    assert!(!ctx.flags.commit);
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    assert!(ctx.flags.commit);
    let ns = &b["notification_settings"];
    assert_eq!(ns["name"], USER);
    assert_eq!(ns["owner"], USER);
    assert_eq!(ns["doctype"], "Notification Settings");
    let types: Vec<&str> = ns["email_notification_types"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["notification_type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["Share", "Assignment", "Energy Point", "Mention"]);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `notification_type`, `idx`, `parentfield`, `parenttype` FROM `tabNotification Type Preference` \
         WHERE `parent` = ? ORDER BY `idx`",
        &[Value::from(USER)],
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    // The next boot reads the existing document (does not create it again).
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
    let b2 = boot::sessions_get(&mut ctx).await.unwrap();
    assert_eq!(b2["notification_settings"], b["notification_settings"]);
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}
