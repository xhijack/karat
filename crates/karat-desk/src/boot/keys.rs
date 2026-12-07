//! Fungsi per key boot (`boot.py`, `sessions.py`, dan modul upstream yang dipanggilnya). Urutan pemanggilan ada di
//! [`super::get_bootinfo`] dan [`super::sessions_get`].

use super::{BootState, defaults, doc, query};
use crate::www;
use karat_core::{Ctx, FrappeResult, Value};
use query::{pluck, rows_json};
use serde_json::{Map, Value as Json, json};
use std::sync::Mutex;

/// `utils/island.py:ISLAND_JS_SUFFIX`.
const ISLAND_JS_SUFFIX: &str = ".island.js";

/// 25 MiB (`core/api/file.py`).
const DEFAULT_FILE_SIZE: i64 = 25 * 1024 * 1024;

/// `translate.py:get_user_lang(user)`: `User.language`, `System Settings.language`, `frappe.local.lang`, `"en"`.
pub(super) async fn get_user_lang(ctx: &mut Ctx, user: &str) -> FrappeResult<String> {
    let lang = pluck(
        ctx,
        "SELECT `language` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?
    .into_iter()
    .next()
    .filter(|s| !s.is_empty());
    Ok(lang
        .or_else(|| {
            ctx.system_settings
                .get_str("language")
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| Some(ctx.lang.clone()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "en".into()))
}

/// `frappe.is_setup_complete()`: semua `Installed Application.is_setup_complete` untuk frappe/erpnext truthy
/// (`all([])` = True).
pub(super) async fn is_setup_complete(ctx: &mut Ctx) -> FrappeResult<bool> {
    let values = query::pluck_json(
        ctx,
        "SELECT `is_setup_complete` FROM `tabInstalled Application` WHERE `app_name` IN ('frappe', 'erpnext')",
        &[],
    )
    .await?;
    Ok(values.iter().all(karat_core::pystr::truthy))
}

/// Nilai `frappe.conf` (config site gabungan).
pub(super) fn conf(ctx: &Ctx, key: &str) -> Option<Json> {
    ctx.site.config.get(key).cloned()
}

/// `frappe.get_system_settings(key)` dengan tipe doc (Check/Int int, lainnya teks atau None).
pub(super) fn ss_value(ctx: &Ctx, key: &str) -> Json {
    www::settings::system_setting(&ctx.system_settings, key)
}

/// `utils/data.py:get_system_timezone`.
pub(super) fn system_timezone(ctx: &Ctx) -> String {
    ctx.system_settings
        .get_str("time_zone")
        .filter(|s| !s.is_empty())
        .unwrap_or("Asia/Kolkata")
        .to_owned()
}

/// `load_conf_settings`.
pub(super) fn load_conf_settings(ctx: &Ctx, b: &mut Map<String, Json>) {
    let ss_max = query::cint(&ss_value(ctx, "max_file_size")) * 1024 * 1024;
    let conf_max = conf(ctx, "max_file_size").map_or(0, |v| query::cint(&v));
    let max = [ss_max, conf_max]
        .into_iter()
        .find(|n| *n != 0)
        .unwrap_or(DEFAULT_FILE_SIZE);
    b.insert("max_file_size".into(), Json::from(max));
    let chunk = conf(ctx, "file_chunk_size")
        .map(|v| query::cint(&v))
        .filter(|n| *n != 0)
        .unwrap_or(DEFAULT_FILE_SIZE);
    b.insert("file_chunk_size".into(), Json::from(chunk));
    for key in [
        "developer_mode",
        "socketio_port",
        "socketio_backend",
        "file_watcher_port",
    ] {
        if let Some(v) = conf(ctx, key) {
            b.insert(key.into(), v);
        }
    }
}

/// `metadata_version` (`client_cache`, `cache_manager.py:reset_metadata_version`): hash acak 56 hex yang dibuat
/// sekali per site per proses (D-1, STUB S-BOOT-24).
pub(super) fn metadata_version(ctx: &Ctx) -> FrappeResult<String> {
    // STUB S-BOOT-24
    #[derive(Default)]
    struct MetadataVersion(Mutex<Option<String>>);
    let cell = ctx.site.ext.get_or_default::<MetadataVersion>();
    let mut guard = match cell.0.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if let Some(v) = guard.as_ref() {
        return Ok(v.clone());
    }
    let v = karat_core::random::generate_hash(56).map_err(karat_core::FrappeError::internal)?;
    *guard = Some(v.clone());
    Ok(v)
}

/// `note.py:get_unseen_notes()`. Upstream membaca cache yang diisi hook `on_login` (`_get_unseen_notes`); Karat
/// menjalankan query yang sama saat boot (STUB S-BOOT-23).
pub(super) async fn unseen_notes(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<Json>> {
    // STUB S-BOOT-23
    let now = Value::Datetime(ctx.now()?);
    let rows = rows_json(
        ctx,
        "SELECT `name`, `title`, `content`, `notify_on_every_login` FROM `tabNote` \
         WHERE `notify_on_login` = 1 AND `expire_notification_on` > ? \
         AND ? NOT IN (SELECT `nsb`.`user` FROM `tabNote Seen By` `nsb` WHERE `nsb`.`parent` = `tabNote`.`name`)",
        &[now, Value::from(user)],
    )
    .await?;
    Ok(rows.into_iter().map(Json::Object).collect())
}

/// `flow/lib/model.py:is_enabled()`.
pub(super) async fn flow_enabled(ctx: &mut Ctx) -> FrappeResult<bool> {
    let providers = pluck(
        ctx,
        "SELECT `name` FROM `tabFlow Provider` WHERE `enabled` = 1",
        &[],
    )
    .await?;
    let models = karat_db::sql(
        &mut ctx.db,
        "SELECT `provider`, `model_id`, `api_key`, `base_url` FROM `tabFlow Model` WHERE `enabled` = 1 AND `embedding` = 0",
        &[],
    )
    .await?;
    let ready = models.iter().any(|m| {
        let s = |k: &str| {
            m.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let provider = {
            let p = s("provider");
            if p.is_empty() {
                s("model_id")
                    .split('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            } else {
                p
            }
        };
        !s("api_key").is_empty() || !s("base_url").is_empty() || providers.contains(&provider)
    });
    if ready {
        return Ok(true);
    }
    let grove = pluck(
        ctx,
        "SELECT `name` FROM `tabFlow Provider` WHERE `name` = 'grove' LIMIT 1",
        &[],
    )
    .await?;
    if !grove.is_empty() {
        return Ok(false);
    }
    // _first_key(conf): ai_keys[0] berupa dict dengan gateway_url dan api_key.
    let first_key = conf(ctx, "ai_keys")
        .and_then(|v| v.as_array().and_then(|a| a.first().cloned()))
        .is_some_and(|e| {
            e.get("gateway_url").is_some_and(karat_core::pystr::truthy)
                && e.get("api_key").is_some_and(karat_core::pystr::truthy)
        });
    Ok(first_key)
}

/// `utils/island.py:get_ui_islands()`: nama island dari key `assets_json` berakhiran `.island.js`, untuk app
/// terpasang, terurut.
pub fn ui_islands(assets: &Map<String, Json>, installed: &[String]) -> Vec<String> {
    let mut names: Vec<String> = assets
        .iter()
        .filter_map(|(key, url)| {
            let name = key.strip_suffix(ISLAND_JS_SUFFIX)?;
            let app = match name.split_once(".page.") {
                Some((app, _)) => Some(app.to_owned()),
                None => url
                    .as_str()
                    .and_then(|u| u.strip_prefix("/assets/"))
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(app, _)| app.to_owned()),
            }?;
            installed.contains(&app).then(|| name.to_owned())
        })
        .collect();
    names.sort();
    names
}

/// `utils/telemetry/__init__.py:add_bootinfo`.
pub(super) async fn telemetry_add_bootinfo(
    ctx: &mut Ctx,
    b: &mut Map<String, Json>,
) -> FrappeResult<()> {
    b.insert("telemetry_site_age".into(), site_age(ctx).await?);
    b.insert("telemetry_provider".into(), json!([]));
    // pulse/client.py:is_enabled: pulse_api_key di config dan (pulse_force_enabled atau telemetri aktif).
    let pulse = conf(ctx, "pulse_api_key").is_some_and(|v| karat_core::pystr::truthy(&v))
        && (conf(ctx, "pulse_force_enabled").is_some_and(|v| karat_core::pystr::truthy(&v))
            || (!conf(ctx, "developer_mode").is_some_and(|v| karat_core::pystr::truthy(&v))
                && query::cint(&ss_value(ctx, "enable_telemetry")) != 0));
    if pulse {
        // STUB S-BOOT-22: telemetri Pulse.
        return Err(ctx.not_implemented("boot telemetri Pulse"));
    }
    Ok(())
}

/// `telemetry.site_age()`: `(getdate() - getdate(Administrator.creation)).days + 1`, None bila gagal.
pub(super) async fn site_age(ctx: &mut Ctx) -> FrappeResult<Json> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `creation` FROM `tabUser` WHERE `name` = 'Administrator'",
        &[],
    )
    .await?;
    let today = ctx.now()?.date();
    Ok(match rows.first().and_then(|r| r.get("creation")) {
        Some(Value::Datetime(dt)) => Json::from((today - dt.date()).whole_days() + 1),
        Some(Value::Date(d)) => Json::from((today - *d).whole_days() + 1),
        _ => Json::Null,
    })
}

/// `apps.py:is_desk_apps(apps)`: semua `route` cocok `^/desk` (`DESK_APP_PATTERN`) atau kosong.
pub(super) fn is_desk_apps(apps: &[Json]) -> bool {
    apps.iter()
        .all(|a| match a.get("route").and_then(Json::as_str) {
            Some(r) if !r.is_empty() => r.starts_with("/desk"),
            _ => true,
        })
}

/// `add_home_page`: Page `desktop:home_page`; bila tidak ada, `"desktop"` tanpa pesan (J10).
pub(super) async fn add_home_page(
    ctx: &mut Ctx,
    st: &BootState,
    b: &mut Map<String, Json>,
) -> FrappeResult<()> {
    if st.user == karat_core::GUEST {
        return Ok(());
    }
    let home_page = defaults::get_default(ctx, "desktop:home_page").await?;
    let Some(Json::String(home_page)) = home_page else {
        // STUB S-BOOT-22: frappe.get_doc("Page", None).
        return Err(ctx.not_implemented("boot home_page tanpa desktop:home_page"));
    };
    let found = pluck(
        ctx,
        "SELECT `name` FROM `tabPage` WHERE `name` = ?",
        &[Value::from(home_page.as_str())],
    )
    .await?;
    if !found.is_empty() {
        // STUB S-BOOT-22: desk_page.get (is_permitted, load_assets) untuk home page Page.
        return Err(ctx.not_implemented(format!("boot home_page Page {home_page}")));
    }
    // DoesNotExistError ditelan dengan frappe.clear_last_message().
    b.insert("home_page".into(), Json::String("desktop".into()));
    Ok(())
}

/// `get_letter_heads`: `{name: {header, footer}}`. Hanya Administrator yang dibaca tanpa permission (bypass M1).
pub(super) async fn letter_heads(ctx: &mut Ctx, user: &str) -> FrappeResult<Map<String, Json>> {
    let order = query::default_order(ctx, "Letter Head").await?;
    let rows = rows_json(
        ctx,
        &format!("SELECT `name`, `content`, `footer` FROM `tabLetter Head` ORDER BY {order}"),
        &[],
    )
    .await?;
    if !rows.is_empty() && user != "Administrator" {
        // STUB S-BOOT-22: frappe.has_permission/get_list Letter Head untuk user selain Administrator.
        return Err(ctx.not_implemented("boot letter_heads untuk user selain Administrator"));
    }
    let mut out = Map::new();
    for r in rows {
        let name = query::json_text(r.get("name").unwrap_or(&Json::Null));
        if out.contains_key(&name) {
            continue;
        }
        out.insert(
            name,
            json!({
                "header": r.get("content").cloned().unwrap_or(Json::Null),
                "footer": r.get("footer").cloned().unwrap_or(Json::Null),
            }),
        );
    }
    Ok(out)
}

/// `get_boot_module_app`: `frappe.local.module_app` (modules.txt app di bench, `setup_module_map`) ditambah Module
/// Def yang hanya ada di DB untuk app terpasang.
pub(super) async fn module_app(
    ctx: &mut Ctx,
    installed: &[String],
) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    if let Some(paths) = karat_http::ServerPaths::of(ctx) {
        // get_all_apps(with_internal_apps=True): frappe dulu, lalu app terpasang, lalu app lain di bench.
        let mut apps: Vec<String> = vec!["frappe".into()];
        for a in installed.iter().cloned().chain(paths.apps.apps()) {
            if !apps.contains(&a) {
                apps.push(a);
            }
        }
        for app in apps {
            let Ok(Some(text)) = paths.apps.read_to_string(&app, "modules.txt") else {
                continue;
            };
            for module in karat_meta::modules::file_items(&text) {
                out.insert(
                    karat_meta::modules::scrub(&module),
                    Json::String(app.clone()),
                );
            }
        }
    }
    let order = query::default_order(ctx, "Module Def").await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `name`, `app_name` FROM `tabModule Def` ORDER BY {order}"),
        &[],
    )
    .await?;
    for r in rows {
        let name = r.get("name").and_then(Value::as_str).unwrap_or_default();
        let app = r
            .get("app_name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let key = karat_meta::modules::scrub(name);
        if !out.contains_key(&key) && installed.iter().any(|a| a == app) {
            out.insert(key, Json::String(app.to_owned()));
        }
    }
    Ok(out)
}

/// `get_navbar_settings()` / `client_cache.get_doc("Navbar Settings")`.
pub(super) async fn navbar_settings(ctx: &mut Ctx) -> FrappeResult<Json> {
    Ok(
        doc::get_doc_as_dict(ctx, "Navbar Settings", "Navbar Settings")
            .await?
            .map_or(Json::Null, Json::Object),
    )
}

/// `get_notification_settings()`: doc `Notification Settings/<user>`. Bila belum ada, upstream membuatnya dan
/// menandai commit (J11); jalur insert belum ada di M1 (STUB S-BOOT-22).
pub(super) async fn notification_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    match doc::get_doc_as_dict(ctx, "Notification Settings", user).await? {
        Some(d) => Ok(Json::Object(d)),
        None => Err(ctx.not_implemented(format!(
            "boot notification_settings: membuat Notification Settings {user}"
        ))),
    }
}

/// `form_tour.py:get_onboarding_ui_tours`.
pub(super) async fn onboarding_tours(ctx: &mut Ctx) -> FrappeResult<Json> {
    if query::cint(&ss_value(ctx, "enable_onboarding")) == 0 {
        return Ok(json!([]));
    }
    let order = query::default_order(ctx, "Form Tour").await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT `page_route`, `name` FROM `tabForm Tour` WHERE `ui_tour` = 1 ORDER BY {order}"
        ),
        &[],
    )
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let name = r.get("name").map_or(Json::Null, Value::to_json);
        let route_text = r
            .get("page_route")
            .and_then(Value::as_str)
            .unwrap_or("null");
        let route: Json = serde_json::from_str(route_text).map_err(|e| {
            karat_core::FrappeError::new(
                karat_core::ExcType::ValueError,
                format!("Form Tour page_route bukan JSON: {e}"),
            )
        })?;
        out.push(json!([name, route]));
    }
    Ok(Json::Array(out))
}

/// `translate.py:get_lang_dict`: `{language_name: name}` urut `creation`.
pub(super) async fn lang_dict(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `language_name`, `name` FROM `tabLanguage` ORDER BY `creation` ASC",
        &[],
    )
    .await?;
    let mut out = Map::new();
    for r in rows {
        let key = query::json_text(&r.get("language_name").map_or(Json::Null, Value::to_json));
        out.insert(key, r.get("name").map_or(Json::Null, Value::to_json));
    }
    Ok(out)
}

/// `email/inbox.py:get_email_accounts(user)`.
pub(super) async fn email_accounts(ctx: &mut Ctx, user: &str) -> FrappeResult<(Vec<Json>, String)> {
    let accounts = rows_json(
        ctx,
        "SELECT DISTINCT `email_account`, `email_id`, `enable_outgoing` FROM `tabUser Email` \
         WHERE `parent` = ? ORDER BY `idx` ASC",
        &[Value::from(user)],
    )
    .await?;
    if accounts.is_empty() {
        return Ok((Vec::new(), String::new()));
    }
    let all = accounts
        .iter()
        .map(|a| query::json_text(a.get("email_account").unwrap_or(&Json::Null)))
        .collect::<Vec<_>>()
        .join(",");
    let mut out = Vec::new();
    if accounts.len() > 1 {
        out.push(json!({"email_account": all, "email_id": "All Accounts"}));
    }
    out.extend(accounts.into_iter().map(Json::Object));
    out.push(json!({"email_account": "Sent", "email_id": "Sent Mail"}));
    out.push(json!({"email_account": "Spam", "email_id": "Spam"}));
    out.push(json!({"email_account": "Trash", "email_id": "Trash"}));
    Ok((out, all))
}

/// `get_link_preview_doctypes`.
pub(super) async fn link_preview_doctypes(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let mut out = pluck(
        ctx,
        "SELECT `name` FROM `tabDocType` WHERE `show_preview_popup` = 1 ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    let custom = karat_db::sql(
        &mut ctx.db,
        "SELECT `doc_type`, `value` FROM `tabProperty Setter` WHERE `property` = 'show_preview_popup' \
         ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    for c in custom {
        let dt = c
            .get("doc_type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let value = c.get("value").map_or(Json::Null, Value::to_json);
        if query::cint(&value) == 0 && out.contains(&dt) {
            if let Some(pos) = out.iter().position(|x| *x == dt) {
                out.remove(pos);
            }
        } else {
            out.push(dt);
        }
    }
    Ok(out)
}

/// `get_desk_settings`: kolom `desk_properties` User.
pub(super) async fn desk_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    let rows = rows_json(
        ctx,
        "SELECT `search_bar`, `notifications`, `bulk_actions`, `view_switcher`, `form_sidebar`, \
         `form_navigation_buttons`, `timeline`, `dashboard`, `report_split_view`, `show_my_space`, `dock_mode` \
         FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user)],
    )
    .await?;
    Ok(rows.into_iter().next().map_or(Json::Null, Json::Object))
}

/// `navbar_settings.py:get_app_logo`.
pub(super) async fn app_logo_url(ctx: &mut Ctx, st: &BootState) -> FrappeResult<Json> {
    let ws = www::settings::website_settings(ctx).await?;
    let logo = www::settings::website_setting(&ws, "app_logo");
    if karat_core::pystr::truthy(&logo) {
        return Ok(logo);
    }
    let navbar = query::pluck_json(
        ctx,
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'Navbar Settings' AND `field` = 'app_logo'",
        &[],
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or(Json::Null);
    if karat_core::pystr::truthy(&navbar) {
        return Ok(navbar);
    }
    let logos = st.hooks.list("app_logo_url");
    Ok(match logos.len() {
        2 => logos[1].clone(),
        _ => logos.first().cloned().unwrap_or(Json::Null),
    })
}

/// `get_link_title_doctypes`.
pub(super) async fn link_title_doctypes(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let mut out = pluck(
        ctx,
        "SELECT `name` FROM `tabDocType` WHERE `show_title_field_in_link` = 1 ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    out.extend(
        pluck(
            ctx,
            "SELECT `doc_type` FROM `tabProperty Setter` WHERE `property` = 'show_title_field_in_link' \
             AND `value` = '1' ORDER BY `creation` DESC",
            &[],
        )
        .await?,
    );
    Ok(out)
}

/// `translate.py:get_translated_doctypes`: `unique(dts + custom_dts)`.
pub(super) async fn translated_doctypes(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let mut out = pluck(
        ctx,
        "SELECT `name` FROM `tabDocType` WHERE `translated_doctype` = 1 ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    for dt in pluck(
        ctx,
        "SELECT `doc_type` FROM `tabProperty Setter` WHERE `property` = 'translated_doctype' AND `value` = '1' \
         ORDER BY `creation` DESC",
        &[],
    )
    .await?
    {
        if !out.contains(&dt) {
            out.push(dt);
        }
    }
    Ok(out)
}

/// `web_form_request.py:get_request_forms_by_doctype`: Web Form terbit dengan `key_required` dan `allow_edit`,
/// per `doc_type`, urut nama.
pub(super) async fn web_form_request_forms(
    ctx: &mut Ctx,
    user: &str,
) -> FrappeResult<Map<String, Json>> {
    let order = query::default_order(ctx, "Web Form").await?;
    let rows = rows_json(
        ctx,
        &format!(
            "SELECT `name`, `title`, `doc_type`, `key_required`, `allow_edit` FROM `tabWeb Form` \
             WHERE `published` = 1 ORDER BY {order}"
        ),
        &[],
    )
    .await?;
    let mut forms: Vec<Map<String, Json>> = rows
        .into_iter()
        .filter(|r| {
            r.get("key_required").is_some_and(karat_core::pystr::truthy)
                && r.get("allow_edit").is_some_and(karat_core::pystr::truthy)
        })
        .collect();
    if forms.is_empty() {
        return Ok(Map::new());
    }
    if user != "Administrator" {
        // STUB S-BOOT-22: has_permission("Web Form Request", "create") untuk user selain Administrator.
        return Err(
            ctx.not_implemented("boot web_form_request_forms untuk user selain Administrator")
        );
    }
    forms.sort_by_key(|f| query::json_text(f.get("name").unwrap_or(&Json::Null)));
    let mut out = Map::new();
    for f in forms {
        let name = f.get("name").cloned().unwrap_or(Json::Null);
        let label = match f.get("title") {
            Some(t) if karat_core::pystr::truthy(t) => t.clone(),
            _ => name.clone(),
        };
        let dt = query::json_text(f.get("doc_type").unwrap_or(&Json::Null));
        let entry = out.entry(dt).or_insert_with(|| Json::Array(Vec::new()));
        if let Json::Array(list) = entry {
            list.push(json!({"value": name, "label": label}));
        }
    }
    Ok(out)
}

/// `frappecloud_billing.py:is_fc_site`: System Manager dan (`mock_billing_enabled()` atau
/// `fc_communication_secret`).
pub(super) fn is_fc_site(ctx: &Ctx, st: &BootState) -> bool {
    if !st.has_role("System Manager") {
        return false;
    }
    let truthy = |k: &str| conf(ctx, k).is_some_and(|v| karat_core::pystr::truthy(&v));
    (truthy("developer_mode") && truthy("mock_fc_billing")) || truthy("fc_communication_secret")
}

/// `cloud_settings.py:is_v2_site`.
pub(super) fn is_v2_site(ctx: &Ctx) -> bool {
    let truthy = |k: &str| conf(ctx, k).is_some_and(|v| karat_core::pystr::truthy(&v));
    truthy("pilot_endpoint") && truthy("pilot_auth_token")
}

/// `get_desktop_icon_urls`: file `.svg` di `public/icons/desktop_icons/{subtle,solid}` setiap app terpasang, urutan
/// `os.listdir`.
pub(super) fn desktop_icon_urls(
    ctx: &Ctx,
    installed: &[String],
) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Ok(out);
    };
    for app in installed {
        let base = "public/icons/desktop_icons";
        if !paths.apps.exists(app, base) {
            continue;
        }
        let mut variants = Map::new();
        for variant in ["subtle", "solid"] {
            let rel = format!("{base}/{variant}");
            let files = paths
                .apps
                .list_dir(app, &rel)
                .map_err(karat_core::FrappeError::internal)?
                .unwrap_or_default();
            let urls: Vec<Json> = files
                .into_iter()
                .filter(|f| f.ends_with(".svg"))
                .map(|f| Json::String(format!("assets/{app}/icons/desktop_icons/{variant}/{f}")))
                .collect();
            variants.insert(variant.into(), Json::Array(urls));
        }
        out.insert(app.clone(), Json::Object(variants));
    }
    Ok(out)
}

/// `desktop_settings.py:get_desktop_page`: `Apps` atau `Desktop Icons`, default `Apps`.
pub(super) async fn desktop_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let meta = karat_meta::get_meta(ctx, "Desktop Settings").await?;
    if !meta.has_field("desktop_page") {
        return Ok("Apps".into());
    }
    let page = query::single_value(ctx, "Desktop Settings", "desktop_page").await?;
    Ok(match page.as_str() {
        Some(p @ ("Apps" | "Desktop Icons")) => p.to_owned(),
        _ => "Apps".to_owned(),
    })
}

/// `frappe.defaults.get_global_default(key)` untuk flag prompt: `get_defaults()` user sesi (bukan `__global`).
pub(super) async fn global_default_flag(
    ctx: &mut Ctx,
    user: &str,
    key: &str,
) -> FrappeResult<bool> {
    let d = defaults::get_defaults(ctx, user).await?;
    let v = defaults::first_of(d.get(key)).unwrap_or(Json::Null);
    Ok(query::cint(&v) != 0)
}

/// `legacy_gravatar_cleanup.py:should_show_gravatar_deletion_prompt` (tanpa antrean RQ: `is_job_enqueued` palsu).
pub(super) async fn show_gravatar_deletion_prompt(
    ctx: &mut Ctx,
    st: &BootState,
) -> FrappeResult<bool> {
    if !st.has_role("System Manager") {
        return Ok(false);
    }
    if global_default_flag(ctx, &st.user, "skip_gravatar_deletion_prompt").await? {
        return Ok(false);
    }
    let mut fields = vec![("User", "user_image"), ("Contact", "image")];
    if st.installed.iter().any(|a| a == "erpnext") {
        fields.push(("Lead", "image"));
    }
    for (doctype, field) in fields {
        let sql = format!(
            "SELECT `name` FROM {} WHERE {} LIKE '%gravatar.com%' LIMIT 1",
            karat_db::quote_ident(&karat_db::table_name(doctype)),
            karat_db::quote_ident(field)
        );
        if !pluck(ctx, &sql, &[]).await?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `new_navigation_nudge.py:should_show_new_navigation_prompt`.
pub(super) async fn show_new_navigation_prompt(
    ctx: &mut Ctx,
    st: &BootState,
) -> FrappeResult<bool> {
    if desktop_page(ctx).await? != "Desktop Icons" {
        return Ok(false);
    }
    if global_default_flag(ctx, &st.user, "skip_new_navigation_prompt").await? {
        return Ok(false);
    }
    Ok(st.has_role("System Manager") || st.has_role("Workspace Manager"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn islands_dari_assets_json() {
        let assets = json!({
            "frappe.chart.island.js": "/assets/frappe/dist/frappe.chart.island.X.js",
            "frappe.page.search.island.js": "/assets/frappe/dist/frappe.page.search.island.Y.js",
            "hrms.page.x.island.js": "/assets/frappe/dist/hrms.page.x.island.Z.js",
            "desk.bundle.js": "/assets/frappe/dist/js/desk.bundle.A.js",
            "other.island.js": "/assets/other/dist/other.island.B.js",
        });
        let m = assets.as_object().cloned().unwrap_or_default();
        let installed = vec!["frappe".to_owned(), "karat_fixtures".to_owned()];
        assert_eq!(
            ui_islands(&m, &installed),
            vec!["frappe.chart", "frappe.page.search"]
        );
    }

    #[test]
    fn desk_apps() {
        assert!(is_desk_apps(&[]));
        assert!(is_desk_apps(&[json!({"route": "/desk/hr"})]));
        assert!(!is_desk_apps(&[json!({"route": "/crm"})]));
    }
}
