//! Boot payload Desk (FR-DESK-2, docs/m1/boot.md): `frappe/sessions.py:get` dan `frappe/boot.py:get_bootinfo`
//! beserta fungsi turunannya.
//!
//! Urutan key mengikuti urutan sisip dict upstream (`boot.py:44-153`, lalu overlay `sessions.py:193-225`), karena
//! encoder boot adalah `orjson_dumps` (gaps C1). Key dihitung nyata dari DB, hooks, source app, dan aset; navigasi
//! (`DeskViews.add_to_boot`, `load_desktop_data`) dihitung per user oleh [`crate::nav`] (M4-D6). Yang masih memakai
//! rekaman oracle hanya `__messages`, `print_css`, dan `custom_icons`, masing-masing dengan guard sendiri yang tidak
//! bergantung user ([`snapshot`], STUB S-BOOT-14, S-BOOT-16, S-BOOT-22). Cabang yang belum di-port dijawab D-4
//! (STUB S-BOOT-22), bukan nilai diam-diam.
//!
//! Cache `bootinfo` per user di hash Redis Karat (`<db_name>|bootinfo`, field user; docs/m2/infra.md 2.4): yang
//! disimpan tepat hasil `get_bootinfo()`, sebelum `change_log` dan key `sessions.py:get` lainnya, sehingga boot dari
//! cache = key `get_bootinfo` -> `from_cache` -> key yang selalu dihitung ulang, dan di `user`: key lama ->
//! `recent` -> `user_permissions` -> `impersonated_by`. Cache dibersihkan `clear_user_cache` saat login (tahap
//! auth) dan saat kunci DB ini di Redis Karat dikosongkan. Satu-satunya tulisan DB adalah cabang
//! `update_last_known_versions` boot segar (gaps C6), yang ikut ter-commit oleh pembuatan token CSRF di
//! `www/desk.py`.

pub mod defaults;
pub mod doc;
mod keys;
pub mod momentjs;
pub mod query;
pub mod snapshot;
pub mod user;
pub mod versions;

use crate::nav::{self, DeskViews, NavCtx};
use crate::www;
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use keys::*;
use query::{pluck, rows_json};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// `frappe/flow/knowledge/extract.py:FILE_EXTENSIONS` (`{"pdf","xlsx","docx","html","htm"} | TEXT_EXTENSIONS |
/// IMAGE_EXTENSIONS`), terurut seperti `sorted(FILE_EXTENSIONS)` di `flow/boot.py:boot_session`.
const FLOW_FILE_EXTENSIONS: [&str; 24] = [
    "bmp", "csv", "docx", "gif", "htm", "html", "jpeg", "jpg", "json", "log", "markdown", "md",
    "pdf", "png", "rst", "text", "tif", "tiff", "tsv", "txt", "webp", "xlsx", "yaml", "yml",
];

/// Hook `extend_bootinfo` yang di-port.
const HOOK_TELEMETRY: &str = "frappe.utils.telemetry.add_bootinfo";
const HOOK_USER_PERMISSIONS: &str =
    "frappe.core.doctype.user_permission.user_permission.send_user_permissions";
const HOOK_FLOW: &str = "frappe.flow.boot.boot_session";

/// Hash Redis cache boot (`frappe.cache.hget("bootinfo", user)`).
pub const BOOTINFO: &str = "bootinfo";

/// Pesan boot bila Redis tidak terjangkau (`sessions.py:get`).
pub const REDIS_DOWN_MESSAGE: &str =
    "Redis cache server not running. Please contact Administrator / Tech support";

/// `sessions.py:get()`: boot sesi untuk `frappe.session.user`.
pub async fn sessions_get(ctx: &mut Ctx) -> FrappeResult<Json> {
    let user = ctx.user.clone();
    let mut st = BootState::new(ctx, &user).await?;
    let mut b = match cached_bootinfo(ctx, &st).await? {
        Some(b) => b,
        None => {
            let mut b = Map::new();
            get_bootinfo(ctx, &mut st, &mut b).await?;
            // `frappe.cache.hset("bootinfo", user, bootinfo)` sebelum key berikut ditambahkan (Redis mati
            // ditelan).
            ctx.site.cache.hset(BOOTINFO, &user, &b).await?;
            if !ctx.site.cache.ping().await {
                match b.get_mut("messages") {
                    Some(Json::Array(m)) => m.push(Json::String(REDIS_DOWN_MESSAGE.into())),
                    _ => {
                        b.insert("messages".into(), json!([REDIS_DOWN_MESSAGE]));
                    }
                }
            }
            // "check only when clear cache is done, and don't cache this" (selalu ada request).
            let change_log =
                versions::get_change_log(ctx, &user, st.setup_complete, &st.versions).await?;
            b.insert("change_log".into(), change_log);
            b
        }
    };
    b.insert(
        "metadata_version".into(),
        Json::String(karat_meta::metadata_version(&ctx.site).await?),
    );
    b.insert("notes".into(), unseen_notes(ctx, &user).await?);
    b.insert("flow_enabled".into(), Json::Bool(flow_enabled(ctx).await?));
    let unread = pluck(
        ctx,
        "SELECT COUNT(*) FROM `tabNotification Log` WHERE `read` = 0 AND `for_user` = ?",
        &[Value::from(user.as_str())],
    )
    .await?;
    b.insert(
        "notification_unread_count".into(),
        Json::from(unread.first().map_or(0, |n| karat_core::pystr::cint_str(n))),
    );
    let www_env = www::WwwEnv::for_ctx(ctx).await?;
    let assets = www_env.manifest.as_map().clone();
    let islands = ui_islands(&assets, &st.installed);
    b.insert("assets_json".into(), Json::Object(assets));
    b.insert("ui_islands".into(), json!(islands));
    b.insert("read_only".into(), Json::Bool(ctx.flags.read_only));

    for hook in st.hooks.strs("extend_bootinfo") {
        match hook {
            HOOK_TELEMETRY => telemetry_add_bootinfo(ctx, &mut b).await?,
            HOOK_USER_PERMISSIONS => {
                let perms = user::user_permissions(ctx, &user).await?;
                if let Some(Json::Object(u)) = b.get_mut("user") {
                    u.insert("user_permissions".into(), perms);
                }
            }
            HOOK_FLOW => {
                b.insert(
                    "flow_supported_file_types".into(),
                    json!(FLOW_FILE_EXTENSIONS),
                );
            }
            other => {
                // STUB S-BOOT-22
                return Err(ctx.not_implemented(format!("hook extend_bootinfo {other}")));
            }
        }
    }

    b.insert("lang".into(), Json::String(st.lang.clone()));
    b.insert(
        "disable_async".into(),
        conf(ctx, "disable_async").unwrap_or(Json::Null),
    );
    b.insert("setup_complete".into(), Json::Bool(st.setup_complete));
    let apps = www::settings::get_apps(ctx).await?;
    let is_desk_apps = is_desk_apps(&apps);
    let default_path = www::settings::get_default_path(ctx)
        .await?
        .unwrap_or_default();
    b.insert(
        "apps_data".into(),
        json!({
            "apps": apps,
            "is_desk_apps": i64::from(is_desk_apps),
            "default_path": default_path,
        }),
    );
    let desk_theme = pluck(
        ctx,
        "SELECT `desk_theme` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user.as_str())],
    )
    .await?
    .into_iter()
    .next()
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "Light".into());
    b.insert("desk_theme".into(), Json::String(desk_theme));
    let impersonated_by = karat_auth::session(ctx)
        .and_then(|s| s.data.get("impersonated_by"))
        .cloned()
        .unwrap_or(Json::Null);
    if let Some(Json::Object(u)) = b.get_mut("user") {
        u.insert("impersonated_by".into(), impersonated_by);
    }
    // client_cache.get_doc("Navbar Settings"): bentuk sama dengan get_single (as_dict no_nulls).
    let navbar = navbar_settings(ctx).await?;
    b.insert("navbar_settings".into(), navbar);
    // STUB S-BOOT-18: set Redis `changelog-update-user-set` diisi job update-check yang tidak ada di Karat.
    b.insert("has_app_updates".into(), Json::Bool(false));
    b.insert(
        "show_external_link_warning".into(),
        ss_value(ctx, "show_external_link_warning"),
    );
    b.insert(
        "show_gravatar_deletion_prompt".into(),
        Json::Bool(show_gravatar_deletion_prompt(ctx, &st).await?),
    );
    b.insert(
        "show_new_navigation_prompt".into(),
        Json::Bool(show_new_navigation_prompt(ctx, &st).await?),
    );
    Ok(Json::Object(b))
}

/// Cabang cache `sessions.py:get`: `frappe.cache.hget("bootinfo", user)` kecuali `conf.disable_session_cache`.
/// Bila ada: `from_cache = 1` di akhir objek dan `user.recent = json.dumps(hget("user_recent", user))` (selalu
/// `"null"`: v16 tidak pernah mengisi `user_recent`).
///
/// Guard rekaman tidak diperiksa di sini (M4-D6): boot yang di-cache sudah lolos guard saat boot segar yang
/// mengisinya, dan upstream melayani cache itu sampai `clear_cache`.
async fn cached_bootinfo(ctx: &mut Ctx, st: &BootState) -> FrappeResult<Option<Map<String, Json>>> {
    if ctx.site.config.truthy("disable_session_cache") {
        return Ok(None);
    }
    let Some(mut b) = ctx
        .site
        .cache
        .hget::<Map<String, Json>>(BOOTINFO, &st.user)
        .await?
        .filter(|b| !b.is_empty())
    else {
        return Ok(None);
    };
    b.insert("from_cache".into(), Json::from(1));
    let recent: Option<Json> = ctx.site.cache.hget("user_recent", &st.user).await?;
    if let Some(Json::Object(u)) = b.get_mut("user") {
        u.insert(
            "recent".into(),
            Json::String(karat_core::json::py_json_dumps(
                &recent.unwrap_or(Json::Null),
            )),
        );
    }
    Ok(Some(b))
}

/// Data yang dipakai berulang selama satu boot.
struct BootState {
    user: String,
    roles: Vec<String>,
    lang: String,
    installed: Arc<Vec<String>>,
    hooks: Arc<karat_sdk::hooks::Hooks>,
    versions: Map<String, Json>,
    setup_complete: bool,
}

impl BootState {
    async fn new(ctx: &mut Ctx, user: &str) -> FrappeResult<Self> {
        let lang = get_user_lang(ctx, user).await?;
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
        let versions = versions::get_versions(ctx).await?;
        let roles = user::get_roles(ctx, user).await?;
        let setup_complete = is_setup_complete(ctx).await?;
        Ok(Self {
            user: user.to_owned(),
            roles,
            lang,
            installed,
            hooks,
            versions,
            setup_complete,
        })
    }

    fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }
}

/// `boot.py:get_bootinfo()`.
async fn get_bootinfo(
    ctx: &mut Ctx,
    st: &mut BootState,
    b: &mut Map<String, Json>,
) -> FrappeResult<()> {
    // frappe.set_user_lang(user): frappe.local.lang = get_user_lang(user).
    ctx.lang = st.lang.clone();
    let user = st.user.clone();

    b.insert(
        "user".into(),
        Json::Object(user::load_user(ctx, &user).await?),
    );
    b.insert("sitename".into(), Json::String(ctx.site.name.clone()));
    let mut sysdefaults = defaults::get_defaults(ctx, &user).await?;
    sysdefaults.insert("setup_complete".into(), Json::Bool(st.setup_complete));
    let sys_time_zone = sysdefaults.get("time_zone").cloned();
    b.insert("sysdefaults".into(), Json::Object(sysdefaults));
    if !st.setup_complete {
        // STUB S-BOOT-22: setup_wizard_url (setup wizard bukan bagian slice).
        return Err(ctx.not_implemented("boot Desk sebelum setup wizard selesai"));
    }
    b.insert(
        "server_date".into(),
        Json::String(karat_core::value::py_str_date(&ctx.now()?.date())),
    );
    let user_info = if user != karat_core::GUEST {
        let info = user::user_info(ctx, &user).await?;
        b.insert("user_info".into(), Json::Object(info.clone()));
        info
    } else {
        Map::new()
    };

    // `DeskViews().build_entities()`, `add_to_boot`, lalu `load_desktop_data(bootinfo, desk_views)` dengan konteks
    // permission navigasi yang sama.
    let mut nav = NavCtx::new(ctx);
    let views = DeskViews::build_entities(ctx, &mut nav).await?;
    views.add_to_boot(b);
    let heirs = nav::sidebar::code_only_module_heirs(ctx).await?;
    load_desktop_data(ctx, &mut nav, b, &heirs).await?;

    b.insert(
        "letter_heads".into(),
        Json::Object(letter_heads(ctx).await?),
    );
    b.insert(
        "active_domains".into(),
        json!(user::active_domains(ctx).await?),
    );
    let order = query::default_order(ctx, "Domain").await?;
    let all_domains = pluck(
        ctx,
        &format!("SELECT `name` FROM `tabDomain` ORDER BY {order}"),
        &[],
    )
    .await?;
    b.insert("all_domains".into(), json!(all_domains));
    let order = query::default_order(ctx, "DocType Layout").await?;
    let layouts = rows_json(
        ctx,
        &format!(
            "SELECT `name`, `route`, `document_type` FROM `tabDocType Layout` ORDER BY {order}"
        ),
        &[],
    )
    .await?;
    b.insert("doctype_layouts".into(), json!(layouts));
    b.insert(
        "module_app".into(),
        Json::Object(module_app(ctx, &st.installed).await?),
    );
    // `utils/modules.py:get_code_only_module_heirs()` (sama dengan yang dipakai `build_canonical_shells`).
    b.insert(
        "code_only_module_heirs".into(),
        Json::Object(heirs.iter().map(|(m, h)| (m.clone(), json!(h))).collect()),
    );
    let singles = pluck(
        ctx,
        "SELECT `name` FROM `tabDocType` WHERE `issingle` = 1 ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    b.insert("single_types".into(), json!(singles));
    let nested = pluck(
        ctx,
        "SELECT `parent` FROM `tabDocField` WHERE `fieldname` = 'lft' ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    b.insert("nested_set_doctypes".into(), json!(nested));
    let tree = pluck(
        ctx,
        "SELECT `name` FROM `tabDocType` WHERE `default_view` = 'Tree' ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    b.insert("tree_view_doctypes".into(), json!(tree));

    let mut docs: Vec<Json> = Vec::new();
    add_home_page(ctx, st, b).await?;
    // load_translations: bootinfo.lang = frappe.lang; __messages (rekaman ber-guard).
    // STUB S-BOOT-14
    let version_map = Json::Object(versions::version_map(&st.versions));
    b.insert("lang".into(), Json::String(ctx.lang.clone()));
    let messages = snapshot::recorded(ctx, "__messages", &version_map, &st.lang).await?;
    b.insert("__messages".into(), messages);
    // add_timezone_info: `momentjs.update(sysdefaults.time_zone, {"zones": {}, "rules": {}, "links": {}})`.
    b.insert(
        "timezone_info".into(),
        momentjs::timezone_info(sys_time_zone.as_ref())?,
    );
    load_conf_settings(ctx, b);
    // load_print: Print Settings (get_singles_dict mentah) + print_css.
    // STUB S-BOOT-16 (print_css, rekaman ber-guard)
    let mut print_settings = doc::singles_dict(ctx, "Print Settings").await?;
    print_settings.insert("doctype".into(), Json::String(":Print Settings".into()));
    docs.push(Json::Object(print_settings));
    let print_css = snapshot::recorded(ctx, "print_css", &version_map, &st.lang).await?;
    b.insert("print_css".into(), print_css);
    docs.extend(karat_meta::get_meta_bundle(ctx, "Page").await?);
    let home_folder = query::pluck_json(
        ctx,
        "SELECT `name` FROM `tabFile` WHERE `is_home_folder` = 1 ORDER BY `creation` LIMIT 1",
        &[],
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or(Json::Null);
    b.insert("home_folder".into(), home_folder);
    let navbar = navbar_settings(ctx).await?;
    b.insert("navbar_settings".into(), navbar);
    b.insert(
        "notification_settings".into(),
        notification_settings(ctx, &user).await?,
    );
    b.insert("onboarding_tours".into(), onboarding_tours(ctx).await?);
    let system_tz = system_timezone(ctx);
    let user_tz = user_info
        .get(&user)
        .and_then(|i| i.get("time_zone"))
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
        .unwrap_or_else(|| Json::String(system_tz.clone()));
    b.insert(
        "time_zone".into(),
        json!({"system": system_tz, "user": user_tz}),
    );
    if let Some(ipinfo) = karat_auth::session(ctx)
        .and_then(|s| s.data.get("ipinfo"))
        .filter(|v| karat_core::pystr::truthy(v))
        .cloned()
    {
        b.insert("ipinfo".into(), ipinfo);
    }
    // load_country_doc: kegagalan "tidak ada" ditelan seperti `except Exception: pass`.
    if let Some(Json::String(country)) = defaults::get_default(ctx, "country").await?
        && !country.is_empty()
        && let Some(d) = doc::get_doc_as_dict(ctx, "Country", &country).await?
    {
        docs.push(Json::Object(d));
    }
    // load_currency_docs (frappe.qb tanpa ORDER BY).
    let currencies = rows_json(
        ctx,
        "SELECT `name`, `fraction`, `fraction_units`, `number_format`, `smallest_currency_fraction_value`, \
         `symbol`, `symbol_on_right` FROM `tabCurrency` WHERE `enabled` = 1",
        &[],
    )
    .await?;
    for mut c in currencies {
        c.insert("doctype".into(), Json::String(":Currency".into()));
        docs.push(Json::Object(c));
    }
    b.insert("docs".into(), Json::Array(docs));
    if !st.hooks.list("boot_session").is_empty() {
        // STUB S-BOOT-22
        return Err(ctx.not_implemented("hook boot_session"));
    }

    b.insert(
        "versions".into(),
        Json::Object(versions::version_map(&st.versions)),
    );
    b.insert(
        "error_report_email".into(),
        conf(ctx, "error_report_email").unwrap_or(Json::Null),
    );
    let mut calendars: Vec<String> = st
        .hooks
        .strs("calendars")
        .into_iter()
        .map(str::to_owned)
        .collect();
    calendars.sort();
    b.insert("calendars".into(), json!(calendars));
    b.insert("treeviews".into(), json!(st.hooks.list("treeviews")));
    b.insert(
        "has_awesomebar_search".into(),
        Json::Bool(!st.hooks.list("awesomebar_search").is_empty()),
    );
    b.insert("lang_dict".into(), Json::Object(lang_dict(ctx).await?));
    let order = query::default_order(ctx, "Success Action").await?;
    let success = rows_json(
        ctx,
        &format!("SELECT * FROM `tabSuccess Action` ORDER BY {order}"),
        &[],
    )
    .await?;
    b.insert("success_action".into(), json!(success));
    let (accounts, all_accounts) = email_accounts(ctx, &user).await?;
    b.insert("email_accounts".into(), Json::Array(accounts));
    b.insert("all_accounts".into(), Json::String(all_accounts));
    let sms = query::single_value(ctx, "SMS Settings", "sms_gateway_url").await?;
    b.insert(
        "sms_gateway_enabled".into(),
        Json::Bool(karat_core::pystr::truthy(&sms)),
    );
    let links = rows_json(
        ctx,
        "SELECT `route`, COUNT(`name`) AS `count` FROM `tabRoute History` WHERE `user` = ? \
         GROUP BY `route` ORDER BY `count` DESC LIMIT 5",
        &[Value::from(user.as_str())],
    )
    .await?;
    b.insert("frequently_visited_links".into(), json!(links));
    b.insert(
        "link_preview_doctypes".into(),
        json!(link_preview_doctypes(ctx).await?),
    );
    if !st.hooks.list("filters_config").is_empty() {
        // STUB S-BOOT-22: hook filters_config memanggil fungsi Python.
        return Err(ctx.not_implemented("hook filters_config"));
    }
    b.insert("additional_filters_config".into(), json!({}));
    b.insert("desk_settings".into(), desk_settings(ctx, &user).await?);
    b.insert("app_logo_url".into(), app_logo_url(ctx, st).await?);
    b.insert(
        "link_title_doctypes".into(),
        json!(link_title_doctypes(ctx).await?),
    );
    if query::cint(&ss_value(ctx, "enable_combobox_link_field")) != 0 {
        // STUB S-BOOT-22: get_link_settings (combobox Link field).
        return Err(ctx.not_implemented("boot link_settings (enable_combobox_link_field)"));
    }
    b.insert("link_settings".into(), json!({}));
    b.insert(
        "web_form_request_forms".into(),
        Json::Object(web_form_request_forms(ctx).await?),
    );
    b.insert(
        "translated_doctypes".into(),
        json!(translated_doctypes(ctx).await?),
    );
    b.insert(
        "doctype_ptype_map".into(),
        Json::Object(
            user::doctype_ptype_map(ctx)
                .await?
                .into_iter()
                .map(|(k, v)| (k, json!(v)))
                .collect(),
        ),
    );
    b.insert(
        "subscription_conf".into(),
        conf(ctx, "subscription").unwrap_or(Json::Null),
    );
    let fc_site = is_fc_site(ctx, st);
    b.insert("is_fc_site".into(), Json::Bool(fc_site));
    let v2_site = is_v2_site(ctx);
    if v2_site && st.user != karat_core::GUEST && st.has_role("System Manager") {
        // STUB S-BOOT-22: Cloud Settings aktif (pilot_* di config site).
        return Err(ctx.not_implemented("boot cloud_settings (Frappe Cloud V2)"));
    }
    b.insert("cloud_settings".into(), json!({"enabled": false}));
    b.insert("is_v2_site".into(), Json::Bool(v2_site));
    b.insert(
        "enable_address_autocompletion".into(),
        query::single_value(ctx, "Geolocation Settings", "enable_address_autocompletion").await?,
    );
    if query::cint(&ss_value(ctx, "enable_telemetry")) != 0
        && let Ok(dsn) = std::env::var("FRAPPE_SENTRY_DSN")
        && !dsn.is_empty()
    {
        b.insert("sentry_dsn".into(), Json::String(dsn));
    }
    let completed = pluck(
        ctx,
        "SELECT `app_name` FROM `tabInstalled Application` WHERE `parent` = 'Installed Applications' \
         AND `parenttype` = 'Installed Applications' AND `parentfield` = 'installed_applications' \
         AND `has_setup_wizard` = 1 AND `is_setup_complete` = 1 ORDER BY `idx` ASC",
        &[],
    )
    .await?;
    b.insert("setup_wizard_completed_apps".into(), json!(completed));
    b.insert(
        "desktop_icon_urls".into(),
        Json::Object(desktop_icon_urls(ctx, &st.installed)?),
    );
    let style = query::single_value(ctx, "Desktop Settings", "icon_style").await?;
    let style = match style.as_str() {
        Some(s @ ("Subtle" | "Solid")) => s.to_owned(),
        _ => "Solid".to_owned(),
    };
    b.insert("desktop_icon_style".into(), Json::String(style));
    b.insert(
        "desktop_page".into(),
        Json::String(desktop_page(ctx).await?),
    );
    // `custom_icon.py:get_symbols()`: `{"name": icon_name, "symbol": to_symbol(icon_name, svg)}` per Custom Icon,
    // urut `icon_name`.
    let icons = pluck(ctx, "SELECT COUNT(*) FROM `tabCustom Icon`", &[]).await?;
    let custom_icons = if icons.first().map(String::as_str) == Some("0") {
        json!([])
    } else {
        // STUB S-BOOT-22: Custom Icon (`to_symbol` mengubah SVG menjadi <symbol> lewat ElementTree) belum di-port
        // (S6b N6). Sampai itu, nilai rekaman boot Administrator dipakai di bawah guard bagian `custom_icons`
        // `boot-guard.sql` (baris Custom Icon, MD5 `svg`); Custom Icon lain menjawab D-4 di guard.
        snapshot::recorded(ctx, "custom_icons", &version_map, &st.lang).await?
    };
    b.insert("custom_icons".into(), custom_icons);
    if fc_site {
        // STUB S-BOOT-22: site_info Frappe Cloud.
        return Err(ctx.not_implemented("boot site_info (Frappe Cloud)"));
    }
    Ok(())
}

/// `boot.py:load_desktop_data(bootinfo, desk_views)`: `app_rail_host`, `dock`, `module_sidebars`, `entity_module`,
/// `canonical_shell`/`home_shell`, `desktop_icons` (hanya bila Desktop Settings = Desktop Icons; dibaca setelah
/// `module_sidebars`, yang dipakai `is_icon_permitted`), `app_data`, dan `studio_apps`, dengan konteks permission
/// `nav` yang sama dengan `DeskViews` boot. `heirs` = `get_code_only_module_heirs()` yang juga dibaca
/// `build_canonical_shells`.
async fn load_desktop_data(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    b: &mut Map<String, Json>,
    heirs: &IndexMap<String, Vec<String>>,
) -> FrappeResult<()> {
    let mut dock = nav::dock::DockCtx::load(ctx).await?;
    let rail_host = dock.mounted_apps(ctx).await?;
    b.insert(
        "app_rail_host".into(),
        Json::Object(
            rail_host
                .into_iter()
                .map(|(app, host)| (app, Json::String(host)))
                .collect(),
        ),
    );
    let rails = dock.resolve_dock(ctx, nav).await?;
    b.insert("dock".into(), Json::Object(rails));
    let module_sidebars = nav::sidebar::get_module_sidebars(ctx, nav).await?;
    let entity_module = nav::sidebar::build_entity_module_map(ctx, &module_sidebars).await?;
    // `((bootinfo.get("user") or {}).get("default_workspace") or {}).get("name")`.
    let default_workspace = b
        .get("user")
        .and_then(|u| u.get("default_workspace"))
        .and_then(|w| w.get("name"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    let (canonical, home) = nav::shells::canonical_shells(
        ctx,
        nav,
        &module_sidebars,
        &entity_module,
        heirs,
        default_workspace.as_deref(),
    )
    .await?;
    b.insert("module_sidebars".into(), Json::Object(module_sidebars));
    b.insert("entity_module".into(), Json::Object(entity_module));
    b.insert(
        "canonical_shell".into(),
        nav::shells::canonical_json(&canonical),
    );
    b.insert("home_shell".into(), home.map_or(Json::Null, Json::String));
    if nav::desktop_icons::is_desktop_icons_page(ctx).await? {
        let icons = nav::desktop_icons::get_desktop_icons(ctx, nav, Some(b)).await?;
        b.insert(
            "desktop_icons".into(),
            Json::Array(icons.into_iter().map(Json::Object).collect()),
        );
    }
    let app_data = nav::apps::get_app_data(ctx, nav, &mut dock).await?;
    b.insert("app_data".into(), Json::Array(app_data));
    b.insert(
        "studio_apps".into(),
        Json::Array(nav::apps::studio_apps(ctx).await?),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ekstensi_flow_terurut() {
        let mut sorted = FLOW_FILE_EXTENSIONS.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, FLOW_FILE_EXTENSIONS.to_vec());
    }
}
