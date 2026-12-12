//! Fungsi per key boot (`boot.py`, `sessions.py`, dan modul upstream yang dipanggilnya). Urutan pemanggilan ada di
//! [`super::get_bootinfo`] dan [`super::sessions_get`].

use super::{BootState, defaults, doc, query};
use crate::www;
use karat_core::{Ctx, FrappeResult, Value};
use query::{pluck, rows_json};
use serde_json::{Map, Value as Json, json};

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

/// Kunci Redis catatan yang belum dilihat (`note.py:UNSEEN_NOTES_KEY`).
pub const UNSEEN_NOTES_KEY: &str = "unseen_notes::";

/// `note.py:get_unseen_notes()`: `frappe.cache.get_value(f"unseen_notes::{frappe.session.user}") or []`. Kunci itu
/// diisi hook `on_login`/`on_logout` `note._get_unseen_notes` (`karat_auth::hooks::unseen_notes`) dengan user sesi
/// saat hook berjalan (bug upstream yang ditiru: login menulis kunci `Guest`, logout menulis kunci user yang keluar;
/// docs/m2/infra.md 2.5), jadi kunci yang tidak ada = `[]` walau ada Note yang berlaku, seperti upstream.
pub(super) async fn unseen_notes(ctx: &Ctx, user: &str) -> FrappeResult<Json> {
    let v: Option<Json> = ctx
        .site
        .cache
        .get(&format!("{UNSEEN_NOTES_KEY}{user}"))
        .await?;
    Ok(v.filter(karat_core::pystr::truthy)
        .unwrap_or_else(|| json!([])))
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
        // STUB S-BOOT-29: telemetri Pulse.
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

/// `add_home_page(bootinfo, docs)`: `frappe.desk.desk_page.get(home_page)` untuk default `desktop:home_page`;
/// berhasil -> dokumen Page masuk `docs` dan `home_page` = namanya, `DoesNotExistError`/`PermissionError` ->
/// `frappe.clear_last_message()` dan `"desktop"` (J10). `frappe.response["403"]` yang dipasang `get` untuk Page tanpa
/// izin tetap terpasang seperti upstream.
pub(super) async fn add_home_page(
    ctx: &mut Ctx,
    st: &BootState,
    b: &mut Map<String, Json>,
    docs: &mut Vec<Json>,
) -> FrappeResult<()> {
    if st.user == karat_core::GUEST {
        return Ok(());
    }
    let home_page = defaults::get_default(ctx, "desktop:home_page").await?;
    let Some(Json::String(home_page)) = home_page else {
        // STUB S-BOOT-27: `frappe.get_doc("Page", None)` (default diisi install dan setup wizard).
        return Err(ctx.not_implemented("boot home_page tanpa desktop:home_page"));
    };
    match crate::misc::desk_page::get(ctx, &home_page).await {
        Ok(page) => {
            let name = page.get("name").cloned().unwrap_or(Json::Null);
            docs.push(Json::Object(page));
            b.insert("home_page".into(), name);
        }
        Err(e)
            if matches!(
                e.exc,
                karat_core::ExcType::DoesNotExistError | karat_core::ExcType::PermissionError
            ) =>
        {
            ctx.clear_last_message();
            b.insert("home_page".into(), Json::String("desktop".into()));
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

/// `get_letter_heads`: `{name: {header, footer}}` bila `frappe.has_permission("Letter Head")` (read, tanpa log),
/// dari `frappe.get_list("Letter Head", fields=["name", "content", "footer"])` ber-permission sebagai session user
/// (urutan bawaan DocType, tanpa batas); nama kembar memakai baris pertama (`setdefault`).
pub(super) async fn letter_heads(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    if !karat_perm::has_permission(ctx, karat_perm::HasPerm::new("Letter Head", "read").quiet())
        .await?
    {
        return Ok(out);
    }
    let args =
        karat_db::query::ExecuteArgs::new().set("fields", json!(["name", "content", "footer"]));
    let rows = karat_db::query::DatabaseQuery {
        doctype: "Letter Head",
    }
    .execute_dicts(&mut karat_perm::PermEnv::new(ctx, None), &args)
    .await?;
    for r in rows {
        let field = |k: &str| r.get(k).map_or(Json::Null, Value::to_json);
        let name = query::json_text(&field("name"));
        if out.contains_key(&name) {
            continue;
        }
        out.insert(
            name,
            json!({"header": field("content"), "footer": field("footer")}),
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

/// `get_notification_settings()`: `frappe.get_cached_doc("Notification Settings", user)`. Bila belum ada:
/// `DoesNotExistError` di mode read-only; selain itu `clear_last_message`, `create_notification_settings(user)`
/// (insert `ignore_permissions`), `frappe.local.flags.commit = True`, lalu dibaca lagi (J11).
pub(super) async fn notification_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<Json> {
    const DOCTYPE: &str = karat_doc::notification_settings::DOCTYPE;
    if let Some(d) = doc::get_doc_as_dict(ctx, DOCTYPE, user).await? {
        return Ok(Json::Object(d));
    }
    if ctx.flags.read_only {
        return Err(karat_doc::load::not_found(ctx, DOCTYPE, user));
    }
    karat_doc::notification_settings::create_notification_settings(ctx, user).await?;
    ctx.flags.commit = true;
    match doc::get_doc_as_dict(ctx, DOCTYPE, user).await? {
        Some(d) => Ok(Json::Object(d)),
        None => Err(karat_doc::load::not_found(ctx, DOCTYPE, user)),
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

/// `boot.py:get_link_settings()`: setelan Link non-bawaan per DocType (`link_display_mode = Select`,
/// `show_image_in_link`), Property Setter `doctype_or_field = DocType` menimpa, DocType yang sudah dihapus dilewati;
/// `display_mode` dan `image_field` (`desk/search.py:get_image_field`) per DocType dalam urutan kemunculan.
pub async fn link_settings(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    use karat_db::query::ExecuteArgs;
    use karat_meta::query_env::CtxEnv;
    // (select, image) per DocType, urutan sisip dict.
    let mut flags: Vec<(String, bool, bool)> = Vec::new();
    let args = ExecuteArgs::new()
        .set(
            "or_filters",
            json!({"link_display_mode": "Select", "show_image_in_link": 1}),
        )
        .set(
            "fields",
            json!(["name", "link_display_mode", "show_image_in_link"]),
        );
    for d in karat_db::query::run_list(&mut CtxEnv::new(ctx), "DocType", args).await? {
        let text = |k: &str| d.get(k).map(karat_doc::pyval::cstr).unwrap_or_default();
        let name = text("name");
        let select = text("link_display_mode") == "Select";
        let image = karat_core::pystr::cint_str(&text("show_image_in_link")) != 0;
        match flags.iter_mut().find(|(n, _, _)| *n == name) {
            Some(f) => (f.1, f.2) = (select, image),
            None => flags.push((name, select, image)),
        }
    }
    let args = ExecuteArgs::new()
        .set(
            "filters",
            json!({
                "doctype_or_field": "DocType",
                "property": ["in", ["link_display_mode", "show_image_in_link"]],
            }),
        )
        .set("fields", json!(["doc_type", "property", "value"]));
    for ps in karat_db::query::run_list(&mut CtxEnv::new(ctx), "Property Setter", args).await? {
        // `doc_type` NULL tidak pernah cocok dengan DocType yang ada (dilewati di bawah).
        let Some(Value::Str(doc_type)) = ps.get("doc_type") else {
            continue;
        };
        let text = |k: &str| ps.get(k).map(karat_doc::pyval::cstr).unwrap_or_default();
        let idx = match flags.iter().position(|(n, _, _)| n == doc_type) {
            Some(i) => i,
            None => {
                flags.push((doc_type.clone(), false, false));
                flags.len() - 1
            }
        };
        if text("property") == "link_display_mode" {
            flags[idx].1 = text("value") == "Select";
        } else {
            flags[idx].2 = karat_core::pystr::cint_str(&text("value")) != 0;
        }
    }
    let names: Vec<&(String, bool, bool)> = flags.iter().filter(|(_, s, i)| *s || *i).collect();
    let mut settings = Map::new();
    if names.is_empty() {
        return Ok(settings);
    }
    let args = ExecuteArgs::new()
        .set(
            "filters",
            json!({"name": ["in", names.iter().map(|(n, _, _)| n).collect::<Vec<_>>()]}),
        )
        .set("fields", json!(["name"]));
    let existing: Vec<String> = karat_db::query::run_list(&mut CtxEnv::new(ctx), "DocType", args)
        .await?
        .iter()
        .filter_map(|r| r.get("name").map(karat_doc::pyval::cstr))
        .collect();
    for (dt, select, image) in names {
        if !existing.contains(dt) {
            continue;
        }
        let mut entry = Map::new();
        if *select {
            entry.insert("display_mode".into(), json!("Select"));
        }
        if *image && let Some(field) = image_field(ctx, dt).await? {
            entry.insert("image_field".into(), Json::String(field));
        }
        if !entry.is_empty() {
            settings.insert(dt.clone(), Json::Object(entry));
        }
    }
    Ok(settings)
}

/// `desk/search.py:get_image_field(doctype)`: `image_field` DocType bila user boleh `read` (bukan hanya `select`;
/// `frappe.has_permission` tanpa log), field-nya ada dan bukan virtual, serta permlevel-nya terbaca.
async fn image_field(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    if karat_perm::role::only_has_select_perm(ctx, doctype, &user).await?
        || !karat_perm::has_permission(ctx, karat_perm::HasPerm::new(doctype, "read").quiet())
            .await?
    {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let Some(field) = meta.get_str("image_field").filter(|f| !f.is_empty()) else {
        return Ok(None);
    };
    let Some(df) = meta.get_field(field) else {
        return Ok(None);
    };
    if df.truthy("is_virtual") {
        return Ok(None);
    }
    let permlevel = df.get_int("permlevel");
    if permlevel != 0 {
        let access = karat_perm::fields::permlevel_access(ctx, &meta, "read", None, &user).await?;
        if !access.contains(&Some(permlevel)) {
            return Ok(None);
        }
    }
    Ok(Some(field.to_owned()))
}

/// `web_form_request.py:get_request_forms_by_doctype`: kosong bila session user tidak boleh `create` Web Form
/// Request (`frappe.has_permission`, tanpa log); selain itu Web Form terbit dengan `key_required` dan `allow_edit`,
/// per `doc_type`, urut nama.
pub(super) async fn web_form_request_forms(ctx: &mut Ctx) -> FrappeResult<Map<String, Json>> {
    if !karat_perm::has_permission(
        ctx,
        karat_perm::HasPerm::new("Web Form Request", "create").quiet(),
    )
    .await?
    {
        return Ok(Map::new());
    }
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
