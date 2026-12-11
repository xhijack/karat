//! Boot Desk dari DB nyata (FR-DESK-2, docs/m1/boot.md): urutan key boot segar oracle, isi `user` yang dibaca
//! router dan form Desk (J5, J6), cabang `last_known_versions` (gaps C6), guard stub S-BOOT-01..16, dan cache
//! `bootinfo` di Redis Karat (S13; urutan key varian cache, Redis tidak terjangkau).
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps` + `var/assets` (`make karat-env`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s5 KARAT_SITES_DIR=var/sites-s5 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s5 cargo test -p karat-desk --test boot_db
//! ```
//!
//! Semua tulisan terjadi di transaksi uji yang di-rollback. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_desk::boot;
use karat_http::ServerPaths;
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// Key boot segar oracle v16.63.1 untuk Administrator (rekaman boot.md Lampiran B), urutan sisip.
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

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let root = repo_root();
    if !root.join("var/apps/frappe/frappe/modules.txt").exists()
        || !root.join("var/assets/assets.json").exists()
    {
        eprintln!("var/apps atau var/assets tidak ada, dilewati");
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
    ctx.set_user("Administrator", Some("System User".into()));
    // Form meta (`__kanban_column_fields`, `masked_fields`) lewat `PermBridge`, dipasang pipeline di produksi.
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets"),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

fn strs(v: &Json) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn boot_administrator_seperti_oracle() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    // Cache bootinfo Redis (S13) dari run sebelumnya dibuang: boot pertama harus segar.
    ctx.site
        .cache
        .hdel(boot::BOOTINFO, &["Administrator"])
        .await
        .unwrap();
    // Snapshot: last_known_versions NULL -> boot menulisnya (C6); diulang dari keadaan itu.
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
    // J6: Administrator memegang semua tabRole; roles kosong membuat form baru tidak tampil.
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
    // Fixture v3 (M3-D16): KT Validate dan KT Ref Doc juga submittable; fixture v4 (G1) menambah KT Attach, KT Sub
    // Hash, dan KT Sub NoSubmit (boot oracle v4 Administrator). `load_user` memakai `list(set(...))`, jadi urutan
    // oracle mengikuti hash set Python per proses; yang dibandingkan isinya.
    let mut can_submit = strs(&user["can_submit"]);
    can_submit.sort_unstable();
    assert_eq!(
        can_submit,
        vec![
            "KT Attach",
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
    // KT Single: single dengan create jatuh ke cabang write (boot.md §2.6).
    assert!(strs(&user["can_write"]).contains(&"KT Single"));
    assert!(!strs(&user["can_create"]).contains(&"KT Single"));
    assert_eq!(user["user_permissions"], serde_json::json!({}));
    assert_eq!(user["impersonated_by"], Json::Null);
    // J2: dua sumber setup_complete.
    assert_eq!(b["sysdefaults"]["setup_complete"], Json::Bool(true));
    assert_eq!(user["defaults"]["setup_complete"], Json::String("0".into()));
    assert_eq!(b["setup_complete"], Json::Bool(true));
    assert_eq!(b["home_page"], Json::String("desktop".into()));
    assert_eq!(b["active_domains"], serde_json::json!([""]));
    assert_eq!(b["change_log"], serde_json::json!([]));
    assert_eq!(b["sitename"], Json::String(SITE.into()));
    // docs: Print Settings, meta Page + Has Role, Country default, Currency aktif.
    let docs = b["docs"].as_array().unwrap();
    assert_eq!(docs[0]["doctype"], Json::String(":Print Settings".into()));
    assert_eq!(docs[1]["name"], Json::String("Page".into()));
    assert_eq!(docs[2]["name"], Json::String("Has Role".into()));

    // C6: last_known_versions ditulis json.dumps(get_versions()) di transaksi request (tanpa commit di sini).
    let lkv = karat_db::sql(
        &mut ctx.db,
        "SELECT `last_known_versions` FROM `tabUser` WHERE `name` = 'Administrator'",
        &[],
    )
    .await
    .unwrap()[0]["last_known_versions"]
        .clone();
    let Value::Str(lkv) = lkv else {
        panic!("last_known_versions tidak ditulis: {lkv:?}")
    };
    assert!(
        lkv.starts_with(r#"{"frappe": {"title": "Frappe Framework", "description": "#),
        "{lkv}"
    );
    assert!(lkv.contains(r#""branch": "", "color": null, "logo": "/assets/frappe/images/frappe-framework-logo.svg", "version": "16.63.1"}"#));
    // Boot kedua dari cache bootinfo (sessions.py:get, infra.md 2.4): urutan key sama dengan boot segar kecuali
    // `change_log` diganti `from_cache`; di `user` ada `recent` ("null") sebelum key hook.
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
    // Bagian get_bootinfo identik dengan boot segar; key lain dihitung ulang.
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

/// `sessions.py:get` dengan Redis tidak terjangkau: boot selalu segar, `messages` berisi pesan Redis sebelum
/// `change_log`, dan `metadata_version` baru setiap boot (get/set ditelan).
#[tokio::test]
async fn boot_redis_tidak_terjangkau() {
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
    // Form meta (`__kanban_column_fields`, `masked_fields`) lewat `PermBridge`, dipasang pipeline di produksi.
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    let root = repo_root();
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets"),
        sites: PathBuf::new(),
    }));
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

#[tokio::test]
async fn guard_snapshot_cocok_dengan_db_snapshot() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let fp = boot::snapshot::guard_fingerprint(&mut ctx).await.unwrap();
    assert_eq!(fp, boot::snapshot::snapshot().unwrap().guard_sha256);
}

#[tokio::test]
async fn guard_menolak_keadaan_db_lain() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let versions = serde_json::json!({"frappe": "16.63.1", "karat_fixtures": "0.0.1"});
    let tz = Json::String("Asia/Jakarta".into());
    // User lain: D-4.
    let err = boot::snapshot::check_guard(
        &mut ctx,
        "user_limited@example.com",
        &versions,
        "en",
        Some(&tz),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    // DocType berpindah modul (canonical_shell/module_sidebars rekaman tidak berlaku lagi): D-4.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabDocType` SET `module` = 'Core' WHERE `name` = 'KT Simple'",
        &[],
    )
    .await
    .unwrap();
    let err = boot::snapshot::check_guard(&mut ctx, "Administrator", &versions, "en", Some(&tz))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    assert_eq!(err.http_status_code(), 501);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// DOC-2, BOOT-1: fingerprint guard dihitung ulang setiap boot. Baris `tabTranslation` yang muncul setelah boot
/// pertama lolos membuat boot berikutnya D-4 (bukan `__messages` rekaman), dan setelah baris itu hilang boot
/// lolos lagi (kegagalan tidak di-cache). Semua di transaksi uji yang di-rollback.
#[tokio::test]
async fn guard_dihitung_ulang_setiap_boot() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let versions = serde_json::json!({"frappe": "16.63.1", "karat_fixtures": "0.0.1"});
    let tz = Json::String("Asia/Jakarta".into());
    boot::snapshot::check_guard(&mut ctx, "Administrator", &versions, "en", Some(&tz))
        .await
        .unwrap();
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabTranslation` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
         `idx`, `contributed`, `language`, `source_text`, `translated_text`) VALUES ('karat-guard-uji', NOW(6), \
         NOW(6), 'Administrator', 'Administrator', 0, 0, 0, 'en', 'Search', 'Cari')",
        &[],
    )
    .await
    .unwrap();
    let err = boot::snapshot::check_guard(&mut ctx, "Administrator", &versions, "en", Some(&tz))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    assert_eq!(err.http_status_code(), 501);
    ctx.db.rollback_and_chain().await.unwrap();
    boot::snapshot::check_guard(&mut ctx, "Administrator", &versions, "en", Some(&tz))
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}
