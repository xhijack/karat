//! Base context of web pages and the web boot:
//! `website/doctype/website_settings/website_settings.py:get_website_settings` and
//! `website/utils.py:get_boot_data` (www §2.6, §2.11; boot.md "boot web").
//!
//! Single values are read from the per-site Single cache (`karat_db::singles`, S-HTTP-14) and typed like the
//! upstream doc (`get_singles_dict(cast=True)`: Check/Int become int, the rest are string or None).

use super::assets::AssetManifest;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, SingleDoc, Value};
use karat_sdk::hooks::Hooks;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// Check/Int fields of Website Settings (v16.63.1 `website_settings.json`): int in the upstream doc.
const WS_INT_FIELDS: [&str; 10] = [
    "hide_footer_signup",
    "disable_signup",
    "enable_google_indexing",
    "enable_view_tracking",
    "hide_login",
    "google_analytics_anonymize_ip",
    "show_language_picker",
    "show_account_deletion_link",
    "auto_account_deletion",
    "show_footer_on_login",
];

/// Check fields of System Settings that web pages read.
const SS_INT_FIELDS: [&str; 5] = [
    "disable_user_pass_login",
    "allow_login_using_mobile_number",
    "allow_login_using_user_name",
    "login_with_email_link",
    "enable_telemetry",
];

/// Value of a Single field as in upstream `doc.get(field)`: int for Check/Int, string, or None (Json::Null).
pub fn typed(doc: &SingleDoc, field: &str, int_fields: &[&str]) -> Json {
    match doc.get_str(field) {
        None => {
            if int_fields.contains(&field) {
                Json::from(0)
            } else {
                Json::Null
            }
        }
        Some(s) if int_fields.contains(&field) => Json::from(karat_core::pystr::cint_str(s)),
        Some(s) => Json::String(s.to_owned()),
    }
}

/// `frappe.get_website_settings(key)`.
pub fn website_setting(ws: &SingleDoc, key: &str) -> Json {
    typed(ws, key, &WS_INT_FIELDS)
}

/// `frappe.get_system_settings(key)`.
pub fn system_setting(ss: &SingleDoc, key: &str) -> Json {
    typed(ss, key, &SS_INT_FIELDS)
}

pub fn truthy(v: &Json) -> bool {
    karat_core::pystr::truthy(v)
}

/// `frappe.utils.cint(v, default)`: `int(v)`, then `int(float(v))`, or `default` when both fail (K-M5-82 d).
/// Valid integer text (up to 4,300 digits, `_` between digits, Unicode digits) goes through `int()` first; a result
/// outside i64 saturates with the same sign, like [`karat_core::pystr::cint_str`] (its users only look at
/// "not zero" and small precisions). Text of more than 4,300 digits, `inf`, and `nan` fail both ways -> `default`.
pub fn cint_or(v: &Json, default: Option<i64>) -> Option<i64> {
    use karat_core::pystr::{PyInt, cint_str_big, py_float_str, py_int_str};
    match v {
        Json::Bool(b) => Some(i64::from(*b)),
        Json::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        }),
        Json::String(s) => match cint_str_big(s) {
            // `cint_str_big` also gives 0 when `int()` and `float()` fail.
            PyInt::Small(0)
                if py_int_str(s).is_none() && !py_float_str(s).is_some_and(f64::is_finite) =>
            {
                default
            }
            n => Some(n.saturating_i64()),
        },
        _ => default,
    }
}

async fn single(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<SingleDoc>> {
    Ok(karat_db::singles::get(&ctx.site, &mut ctx.db, doctype).await?)
}

/// Website Settings (cache Single per site).
pub async fn website_settings(ctx: &mut Ctx) -> FrappeResult<Arc<SingleDoc>> {
    single(ctx, "Website Settings").await
}

/// One column of one row, as a string.
async fn first_str(
    ctx: &mut Ctx,
    sql: &str,
    params: &[Value],
) -> FrappeResult<Option<Option<String>>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    Ok(rows.into_iter().next().map(|r| match r.into_iter().next() {
        Some((_, Value::Str(s))) => Some(s),
        Some((_, Value::Null)) | None => None,
        Some((_, other)) => Some(other.to_json().to_string()),
    }))
}

/// The active Website Theme (`website_theme.py:get_active_theme`): a short doc of `name`, `theme_url`, `js`,
/// `modified`, or `{}` when there is none.
pub async fn active_theme(
    ctx: &mut Ctx,
    ws: &SingleDoc,
) -> FrappeResult<Option<Map<String, Json>>> {
    let Some(name) = ws.get_str("website_theme").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `theme_url`, `js`, `modified` from `tabWebsite Theme` where `name` = ?",
        &[Value::from(name)],
    )
    .await?;
    Ok(rows.into_iter().next().map(|r| {
        r.into_iter()
            .map(|(k, v)| (k, v.to_json()))
            .collect::<Map<String, Json>>()
    }))
}

/// `modify_header_footer_items(settings.top_bar_items|footer_items)`: the `tabTop Bar Item` rows of Website
/// Settings ordered by `idx` (`Document._load_child_table_from_db`), then `child_items` per parent label
/// ([`super::env::modify_header_footer_items`], U4a S14; the call site is wired in G3).
async fn header_footer_items(ctx: &mut Ctx, parentfield: &str) -> FrappeResult<Vec<Json>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select * from `tabTop Bar Item` where `parent` = 'Website Settings' and `parenttype` = 'Website Settings' and `parentfield` = ? order by `idx` asc",
        &[Value::from(parentfield)],
    )
    .await?;
    let rows: Vec<Map<String, Json>> = rows
        .into_iter()
        .map(|r| r.into_iter().map(|(k, v)| (k, v.to_json())).collect())
        .collect();
    Ok(super::env::modify_header_footer_items(&rows))
}

/// `{k}_values` for `navbar_template`/`footer_template`: the Website Settings JSON entries whose key is a field of
/// the Web Template.
async fn template_values(
    ctx: &mut Ctx,
    ws: &SingleDoc,
    k: &str,
    template: &str,
) -> FrappeResult<Json> {
    let raw = ws
        .get_str(&format!("{k}_values"))
        .filter(|s| !s.is_empty())
        .unwrap_or("{}");
    let values: Json = serde_json::from_str(raw).map_err(|e| {
        FrappeError::new(ExcType::ValueError, format!("{k}_values is not JSON: {e}"))
    })?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `fieldname` from `tabWeb Template Field` where `parent` = ? and `parenttype` = 'Web Template'",
        &[Value::from(template)],
    )
    .await?;
    let fields: Vec<String> = rows
        .into_iter()
        .filter_map(|r| match r.get("fieldname") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    let mut out = Map::new();
    if let Json::Object(m) = values {
        for (key, v) in m {
            if fields.contains(&key) {
                out.insert(key, v);
            }
        }
    }
    Ok(Json::Object(out))
}

/// `get_website_settings(context=None)`. `boot` is filled when `with_boot` (website_script.js does not use it).
pub async fn website_context(
    ctx: &mut Ctx,
    hooks: &Hooks,
    manifest: &AssetManifest,
    with_boot: bool,
) -> FrappeResult<Map<String, Json>> {
    let ws = website_settings(ctx).await?;
    let mut c = Map::new();
    c.insert(
        "top_bar_items".into(),
        Json::Array(header_footer_items(ctx, "top_bar_items").await?),
    );
    c.insert(
        "footer_items".into(),
        Json::Array(header_footer_items(ctx, "footer_items").await?),
    );
    c.insert(
        "post_login".into(),
        json!([{"label": "My Account", "url": "/me"}, {"label": "Log out", "url": "/logout"}]),
    );
    for k in [
        "banner_html",
        "banner_image",
        "brand_html",
        "copyright",
        "twitter_share_via",
        "facebook_share",
        "google_plus_one",
        "twitter_share",
        "linked_in_share",
        "disable_signup",
        "hide_footer_signup",
        "head_html",
        "title_prefix",
        "navbar_template",
        "footer_template",
        "enable_view_tracking",
        "footer_logo",
        "call_to_action",
        "call_to_action_url",
        "show_language_picker",
        "footer_powered",
    ] {
        let v = website_setting(&ws, k);
        if truthy(&v) {
            c.insert(k.into(), v);
        }
    }
    for k in [
        "facebook_share",
        "google_plus_one",
        "twitter_share",
        "linked_in_share",
        "disable_signup",
    ] {
        let v = c.get(k).cloned().unwrap_or(Json::Null);
        c.insert(k.into(), Json::from(cint_or(&v, Some(0)).unwrap_or(0)));
    }
    let address = website_setting(&ws, "address");
    if truthy(&address) {
        c.insert("footer_address".into(), address);
    }
    for k in ["navbar_template", "footer_template"] {
        if let Some(template) = ws.get_str(k).filter(|s| !s.is_empty()) {
            let values = template_values(ctx, &ws, k, template).await?;
            c.insert(format!("{k}_values"), values);
        }
    }
    // `url` (get_request_site_address) and `encoded_title` are not used by the M1 templates, so they are not computed.
    c.insert(
        "web_include_js".into(),
        Json::Array(hooks.list("web_include_js").to_vec()),
    );
    c.insert(
        "web_include_icons".into(),
        Json::Array(hooks.list("web_include_icons").to_vec()),
    );
    if hooks.get("website_context").is_some() {
        // STUB S-WWW-05: website_context hook (neither frappe nor karat_fixtures has one).
        return Err(ctx.not_implemented("hook website_context"));
    }
    let theme = active_theme(ctx, &ws).await?.unwrap_or_default();
    let mut web_include_css = hooks.list("web_include_css").to_vec();
    // A user-made Website Theme replaces the whole website CSS, so the Karat theme only goes with the built-in theme.
    if theme.get("name").is_none_or(|n| n == "Standard")
        && let Some(look) = super::theme::look(ctx).await?
    {
        web_include_css.push(Json::String(karat_http::brand::theme_css(look)));
    }
    c.insert("web_include_css".into(), Json::Array(web_include_css));
    c.insert("theme".into(), Json::Object(theme));
    c.insert(
        "favicon".into(),
        Json::String("/assets/frappe/images/frappe-favicon.svg".into()),
    );
    if let Some(f) = ws
        .get_str("favicon")
        .filter(|s| !s.is_empty() && *s != "attach_files:")
    {
        c.insert("favicon".into(), Json::String(f.to_owned()));
    }
    c.insert("hide_login".into(), website_setting(&ws, "hide_login"));
    let splash = website_setting(&ws, "splash_image");
    if truthy(&splash) {
        c.insert("splash_image".into(), splash);
    }
    c.insert("read_only_mode".into(), Json::Bool(ctx.flags.read_only));
    if with_boot {
        let boot = get_boot_data(ctx, hooks, manifest).await?;
        c.insert("boot".into(), boot);
    }
    Ok(c)
}

/// `frappe/locale.py:get_locale_value(key)`: field of the Language doc for `ctx.lang`, then
/// `frappe.db.get_default`.
async fn locale_value(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<String>> {
    let lang = ctx.lang.clone();
    // Column names come from the fixed list in get_boot_data, not from user input.
    let sql = format!(
        "select {} from `tabLanguage` where `name` = ?",
        karat_db::quote_ident(key)
    );
    let found = first_str(ctx, &sql, &[Value::from(lang.as_str())]).await?;
    let Some(value) = found else {
        // client_cache.get_doc("Language", lang) -> DoesNotExistError.
        return Err(FrappeError::new(
            ExcType::DoesNotExistError,
            format!("Language {lang} not found"),
        ));
    };
    if let Some(v) = value.filter(|s| !s.is_empty()) {
        return Ok(Some(v));
    }
    get_default(ctx, key).await
}

/// `frappe.db.get_default(key)` (`parent = '__default'`, first value).
async fn get_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<String>> {
    let v = first_str(
        ctx,
        "select `defvalue` from `tabDefaultValue` where `parent` = '__default' and `defkey` = ? order by `creation` limit 1",
        &[Value::from(key)],
    )
    .await?;
    Ok(v.flatten().filter(|s| !s.is_empty()))
}

/// `frappe/utils/number_format.py:NUMBER_FORMAT_MAP` (the keys that are valid for `NumberFormat.from_string`).
const NUMBER_FORMATS: [&str; 11] = [
    "#,###.##",
    "#.###,##",
    "# ###.##",
    "# ###,##",
    "#'###.##",
    "#, ###.##",
    "#,##,###.##",
    "#,###.###",
    "#.###",
    "#,###",
    "#.########",
];

/// `frappe.apps.get_apps()` (ported in `karat_auth::apps`, shared with the login `home_page` and boot).
pub async fn get_apps(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    karat_auth::apps::get_apps(ctx).await
}

/// `frappe.apps.get_default_path()`.
pub async fn get_default_path(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    karat_auth::apps::get_default_path(ctx).await
}

/// `website/utils.py:get_boot_data` (web page boot, www §2.11 and §2.12): `apps` from `get_apps()` per user,
/// `is_desk_apps`, `default_path`, and `is_fc_site` (System Manager role and `mock_billing_enabled` or
/// `fc_communication_secret`).
pub async fn get_boot_data(
    ctx: &mut Ctx,
    _hooks: &Hooks,
    manifest: &AssetManifest,
) -> FrappeResult<Json> {
    let apps = get_apps(ctx).await?;
    let is_desk_apps = i64::from(karat_auth::apps::is_desk_apps(&apps));
    let default_path = get_default_path(ctx).await?.unwrap_or_default();
    let ss = ctx.system_settings.clone();
    let float_precision = cint_or(&system_setting(&ss, "float_precision"), Some(0))
        .filter(|n| *n != 0)
        .unwrap_or(3);
    let currency_precision = cint_or(&system_setting(&ss, "currency_precision"), None);
    let date_format = locale_value(ctx, "date_format")
        .await?
        .unwrap_or_else(|| "yyyy-mm-dd".into());
    let time_format = locale_value(ctx, "time_format")
        .await?
        .unwrap_or_else(|| "HH:mm:ss".into());
    let first_day = locale_value(ctx, "first_day_of_the_week")
        .await?
        .unwrap_or_else(|| "Sunday".into());
    let number_format = locale_value(ctx, "number_format")
        .await?
        .unwrap_or_else(|| "#,###.##".into());
    if !NUMBER_FORMATS.contains(&number_format.as_str()) {
        // NumberFormat.from_string: NUMBER_FORMAT_MAP[number_format] -> KeyError.
        return Err(FrappeError::new(
            ExcType::KeyError,
            format!("'{number_format}'"),
        ));
    }
    let system_tz = ss.time_zone().to_owned();
    let user_tz = first_str(
        ctx,
        "select `time_zone` from `tabUser` where `name` = ?",
        &[Value::from(ctx.user.as_str())],
    )
    .await?
    .flatten()
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| system_tz.clone());
    let lang = if ctx.lang.is_empty() {
        "en".to_owned()
    } else {
        ctx.lang.clone()
    };
    let is_fc_site = i64::from(is_fc_site(ctx).await?);
    Ok(json!({
        "lang": lang,
        "apps_data": {
            "apps": apps,
            "is_desk_apps": is_desk_apps,
            "default_path": default_path,
        },
        "sysdefaults": {
            "float_precision": float_precision,
            "currency_precision": currency_precision,
            "date_format": date_format,
            "time_format": time_format,
            "first_day_of_the_week": first_day,
            "number_format": number_format,
            "rounding_method": system_setting(&ss, "rounding_method"),
            "currency": system_setting(&ss, "currency"),
        },
        "time_zone": {
            "system": system_tz,
            "user": user_tz,
        },
        "assets_json": Json::Object(manifest.as_map().clone()),
        "sitename": ctx.site.name.clone(),
        "is_fc_site": is_fc_site,
    }))
}

/// `integrations/frappe_providers/frappecloud_billing.py:is_fc_site`: the session user has the System Manager role
/// and (`mock_billing_enabled()` = `developer_mode` and `mock_fc_billing`, or `fc_communication_secret`).
pub async fn is_fc_site(ctx: &mut Ctx) -> FrappeResult<bool> {
    let user = ctx.user.clone();
    let roles = karat_perm::roles::get_roles(ctx, &user).await?;
    if !roles.iter().any(|r| r == "System Manager") {
        return Ok(false);
    }
    Ok(fc_site_conf(&ctx.site.config))
}

/// Configuration part of `is_fc_site`: `mock_billing_enabled() or frappe.conf.get("fc_communication_secret")`.
pub fn fc_site_conf(conf: &karat_core::SiteConfig) -> bool {
    (conf.truthy("developer_mode") && conf.truthy("mock_fc_billing"))
        || conf.truthy("fc_communication_secret")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cint_or_like_frappe() {
        assert_eq!(cint_or(&json!(""), None), None);
        assert_eq!(cint_or(&json!("3"), Some(0)), Some(3));
        assert_eq!(cint_or(&json!("2.9"), None), Some(2));
        assert_eq!(cint_or(&Json::Null, Some(0)), Some(0));
        assert_eq!(cint_or(&json!(1), None), Some(1));
    }

    /// K-M5-82 d: `cint(v, default)` on Python 3.14.8 tries `int(v)` first (big ints, `_`, Unicode digits), then
    /// `int(float(v))`, and gives `default` only when both fail. Before, the text was read as `f64` only: `'1'*400`
    /// (inf) and `"1_000"` fell back to `default`.
    #[test]
    fn cint_or_large_int_before_float() {
        let ones = |n: usize| json!("1".repeat(n));
        assert_eq!(cint_or(&ones(400), None), Some(i64::MAX));
        assert_eq!(
            cint_or(&json!(format!("-{}", "1".repeat(400))), None),
            Some(i64::MIN)
        );
        assert_eq!(cint_or(&ones(4300), Some(7)), Some(i64::MAX));
        // More than 4,300 digits: `int()` ValueError, `float()` inf -> OverflowError -> default.
        assert_eq!(cint_or(&ones(4301), Some(7)), Some(7));
        assert_eq!(cint_or(&json!("1_000"), None), Some(1000));
        assert_eq!(cint_or(&json!("\u{663}"), None), Some(3));
        assert_eq!(
            cint_or(&json!("12345678901234567890"), None),
            Some(i64::MAX)
        );
        assert_eq!(cint_or(&json!("1e30"), None), Some(i64::MAX));
        assert_eq!(cint_or(&json!(" 2.9 "), None), Some(2));
        assert_eq!(cint_or(&json!("-0.5"), Some(7)), Some(0));
        assert_eq!(cint_or(&json!("0"), Some(7)), Some(0));
        for bad in ["inf", "nan", "0x10", "abc", " "] {
            assert_eq!(cint_or(&json!(bad), Some(7)), Some(7), "{bad}");
        }
    }

    #[test]
    fn typed_single_values() {
        let mut ws = SingleDoc::new("Website Settings");
        ws.values.insert("disable_signup".into(), Some("1".into()));
        ws.values.insert("copyright".into(), Some("".into()));
        ws.values.insert("app_name".into(), Some("Frappe".into()));
        assert_eq!(website_setting(&ws, "disable_signup"), json!(1));
        assert_eq!(website_setting(&ws, "show_language_picker"), json!(0));
        assert_eq!(website_setting(&ws, "copyright"), json!(""));
        assert_eq!(website_setting(&ws, "favicon"), Json::Null);
        assert_eq!(website_setting(&ws, "app_name"), json!("Frappe"));
    }
}
