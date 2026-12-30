//! Desk boot payload (FR-DESK-2, docs/m1/boot.md): `frappe/sessions.py:get` and `frappe/boot.py:get_bootinfo`
//! with the functions they call.
//!
//! The key order follows upstream's dict insertion order (`boot.py:44-153`, then the overlay `sessions.py:193-225`),
//! because the boot encoder is `orjson_dumps` (gaps C1). Keys are really computed from the DB, hooks, app source, and
//! assets; navigation (`DeskViews.add_to_boot`, `load_desktop_data`) is computed per user by [`crate::nav`] (M4-D6).
//! `__messages` has no app catalogue ([`crate::search::translate`], S-DESK-07). Branches that are not ported yet are
//! answered with D-4, not with a silent value: Python app hooks (STUB S-BOOT-28), Frappe Cloud and Pulse (STUB
//! S-BOOT-29), Custom Icon with an internal DTD subset (S-BOOT-30, [`custom_icon`]).
//!
//! The `bootinfo` cache per user is in a hash of Karat's Redis (`<db_name>|bootinfo`, field user; docs/m2/infra.md
//! 2.4): what is stored is exactly the result of `get_bootinfo()`, before `change_log` and the other `sessions.py:get`
//! keys, so a boot from the cache = the `get_bootinfo` keys -> `from_cache` -> the keys that are always computed again,
//! and in `user`: the old keys -> `recent` -> `user_permissions` -> `impersonated_by`. The cache is cleared by
//! `clear_user_cache` at login (the auth stage) and when the keys of this DB in Karat's Redis are cleared. The only DB
//! write is the `update_last_known_versions` branch of a fresh boot (gaps C6), which is committed with the creation of
//! the CSRF token in `www/desk.py`.

pub mod custom_icon;
pub mod defaults;
pub mod doc;
mod keys;
pub mod momentjs;
pub mod query;
pub mod user;
pub mod versions;

pub use keys::link_settings;

use crate::nav::{self, DeskViews, NavCtx};
use crate::www;
use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use karat_sdk::app::{BootHook, Callable, site_callable};
pub(crate) use keys::get_user_lang;
use keys::*;
use query::{pluck, rows_json};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// `frappe/flow/knowledge/extract.py:FILE_EXTENSIONS` (`{"pdf","xlsx","docx","html","htm"} | TEXT_EXTENSIONS |
/// IMAGE_EXTENSIONS`), sorted like `sorted(FILE_EXTENSIONS)` in `flow/boot.py:boot_session`.
const FLOW_FILE_EXTENSIONS: [&str; 24] = [
    "bmp", "csv", "docx", "gif", "htm", "html", "jpeg", "jpg", "json", "log", "markdown", "md",
    "pdf", "png", "rst", "text", "tif", "tiff", "tsv", "txt", "webp", "xlsx", "yaml", "yml",
];

/// Ported `extend_bootinfo` hooks.
const HOOK_TELEMETRY: &str = "frappe.utils.telemetry.add_bootinfo";
const HOOK_USER_PERMISSIONS: &str =
    "frappe.core.doctype.user_permission.user_permission.send_user_permissions";
const HOOK_FLOW: &str = "frappe.flow.boot.boot_session";

/// Hash Redis cache boot (`frappe.cache.hget("bootinfo", user)`).
pub const BOOTINFO: &str = "bootinfo";

/// `desk/page/setup_wizard/setup_wizard.py:get_setup_wizard_url` (28-33) without the `setup_wizard_url` hook: in a Rust
/// app that hook is rejected at start (`karat_sdk::hooks::keys`).
const SETUP_WIZARD_URL: &str = "/app/setup-wizard";

/// Boot message if Redis is unreachable (`sessions.py:get`).
pub const REDIS_DOWN_MESSAGE: &str =
    "Redis cache server not running. Please contact Administrator / Tech support";

/// `extend_bootinfo`/`boot_session` hooks of Rust apps (FR-SDK-1).
async fn app_boot_hook(ctx: &mut Ctx, path: &str) -> FrappeResult<Option<BootHook>> {
    Ok(match site_callable(ctx, path).await? {
        Some(Callable::Boot(hook)) => Some(hook),
        _ => None,
    })
}

/// `sessions.py:get()`: the session boot for `frappe.session.user`.
pub async fn sessions_get(ctx: &mut Ctx) -> FrappeResult<Json> {
    let user = ctx.user.clone();
    let mut st = BootState::new(ctx, &user).await?;
    let mut b = match cached_bootinfo(ctx, &st).await? {
        Some(b) => b,
        None => {
            let mut b = Map::new();
            get_bootinfo(ctx, &mut st, &mut b).await?;
            // `frappe.cache.hset("bootinfo", user, bootinfo)` before the following keys are added (a Redis that is down
            // is swallowed).
            ctx.site.cache.hset(BOOTINFO, &user, &b).await?;
            if !ctx.site.cache.ping().await {
                match b.get_mut("messages") {
                    Some(Json::Array(m)) => m.push(Json::String(REDIS_DOWN_MESSAGE.into())),
                    _ => {
                        b.insert("messages".into(), json!([REDIS_DOWN_MESSAGE]));
                    }
                }
            }
            // "check only when clear cache is done, and don't cache this" (there is always a request).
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
    let mut assets = www_env.manifest.as_map().clone();
    let islands = ui_islands(&assets, &st.installed);
    if let Some(look) = www::theme::look(ctx).await? {
        www::theme::retarget_islands(look, &mut assets);
    }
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
            // `frappe.get_attr(hook)(bootinfo=bootinfo)`.
            other => match app_boot_hook(ctx, other).await? {
                Some(hook) => hook(ctx, &mut b).await?,
                None => {
                    // STUB S-BOOT-28: hook `extend_bootinfo` app Python.
                    return Err(ctx.not_implemented(format!("hook extend_bootinfo {other}")));
                }
            },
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
    // client_cache.get_doc("Navbar Settings"): the same shape as get_single (as_dict no_nulls).
    let navbar = navbar_settings(ctx).await?;
    b.insert("navbar_settings".into(), navbar);
    // `sessions.py:get` -> `utils/change_log.py:has_app_update_notifications` (SISMEMBER `changelog-update-user-set`).
    // Karat's `check_for_update` job is a NoOp (P6/C19) and never fills that set, so the value is the same as in an
    // oracle whose scheduler is off.
    let has_updates =
        crate::deferred_insert::sismember(&ctx.site, "changelog-update-user-set", &ctx.user)
            .await?;
    b.insert("has_app_updates".into(), Json::Bool(has_updates));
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

/// The cache branch of `sessions.py:get`: `frappe.cache.hget("bootinfo", user)` unless `conf.disable_session_cache`. If
/// present: `from_cache = 1` at the end of the object and `user.recent = json.dumps(hget("user_recent", user))` (always
/// `"null"`: v16 never fills `user_recent`).
///
/// The recording guard is not checked here (M4-D6): a cached boot already passed the guard in the fresh boot that
/// filled it, and upstream serves that cache until `clear_cache`.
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

/// Data that is used repeatedly during one boot.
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
        b.insert("setup_wizard_url".into(), json!(SETUP_WIZARD_URL));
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

    // `DeskViews().build_entities()`, `add_to_boot`, then `load_desktop_data(bootinfo, desk_views)` with the same
    // navigation permission context.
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
    // `utils/modules.py:get_code_only_module_heirs()` (the same as `build_canonical_shells` uses).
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
    add_home_page(ctx, st, b, &mut docs).await?;
    // load_translations: bootinfo.lang = frappe.lang; __messages.
    b.insert("lang".into(), Json::String(ctx.lang.clone()));
    if st.lang != "en" {
        tracing::warn!(lang = %st.lang, "the app translation catalogs are not read yet (S-DESK-07), Desk text is in English");
    }
    let messages = crate::search::translate::dictionary(ctx, &st.lang).await?;
    b.insert("__messages".into(), Json::Object(messages));
    // add_timezone_info: `momentjs.update(sysdefaults.time_zone, {"zones": {}, "rules": {}, "links": {}})`.
    b.insert(
        "timezone_info".into(),
        momentjs::timezone_info(sys_time_zone.as_ref())?,
    );
    load_conf_settings(ctx, b);
    // load_print: Print Settings (raw get_singles_dict) + print_css.
    let mut print_settings = doc::singles_dict(ctx, "Print Settings").await?;
    print_settings.insert("doctype".into(), Json::String(":Print Settings".into()));
    docs.push(Json::Object(print_settings));
    let print_css = crate::print::boot_css(ctx).await?;
    b.insert("print_css".into(), Json::String(print_css));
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
    // load_country_doc: a "does not exist" failure is swallowed like `except Exception: pass`.
    if let Some(Json::String(country)) = defaults::get_default(ctx, "country").await?
        && !country.is_empty()
        && let Some(d) = doc::get_doc_as_dict(ctx, "Country", &country).await?
    {
        docs.push(Json::Object(d));
    }
    // load_currency_docs (frappe.qb without ORDER BY).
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
    // `for method in hooks.boot_session or []: frappe.get_attr(method)(bootinfo)`.
    for method in st.hooks.strs("boot_session") {
        match app_boot_hook(ctx, method).await? {
            Some(hook) => hook(ctx, b).await?,
            None => {
                // STUB S-BOOT-28: hook `boot_session` app Python.
                return Err(ctx.not_implemented(format!("hook boot_session {method}")));
            }
        }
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
        // STUB S-BOOT-28: the filters_config hook calls a Python function.
        return Err(ctx.not_implemented("hook filters_config"));
    }
    b.insert("additional_filters_config".into(), json!({}));
    b.insert("desk_settings".into(), desk_settings(ctx, &user).await?);
    b.insert("app_logo_url".into(), app_logo_url(ctx, st).await?);
    b.insert(
        "link_title_doctypes".into(),
        json!(link_title_doctypes(ctx).await?),
    );
    let link_settings = if query::cint(&ss_value(ctx, "enable_combobox_link_field")) != 0 {
        link_settings(ctx).await?
    } else {
        Map::new()
    };
    b.insert("link_settings".into(), Json::Object(link_settings));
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
        // STUB S-BOOT-29: Cloud Settings is active (pilot_* in the site config).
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
    // `custom_icon.py:get_symbols()`.
    let custom_icons = custom_icon::get_symbols(ctx).await?;
    b.insert("custom_icons".into(), Json::Array(custom_icons));
    if fc_site {
        // STUB S-BOOT-29: site_info Frappe Cloud.
        return Err(ctx.not_implemented("boot site_info (Frappe Cloud)"));
    }
    Ok(())
}

/// `boot.py:load_desktop_data(bootinfo, desk_views)`: `app_rail_host`, `dock`, `module_sidebars`, `entity_module`,
/// `canonical_shell`/`home_shell`, `desktop_icons` (only if Desktop Settings = Desktop Icons; read after
/// `module_sidebars`, which `is_icon_permitted` uses), `app_data`, and `studio_apps`, with the same `nav` permission
/// context as the boot's `DeskViews`. `heirs` = the `get_code_only_module_heirs()` that `build_canonical_shells` reads
/// too.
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
    fn flow_extensions_are_sorted() {
        let mut sorted = FLOW_FILE_EXTENSIONS.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, FLOW_FILE_EXTENSIONS.to_vec());
    }
}
