//! The Desktop Icons page (FR-DESK-6, S5a N6; boot.md 2.8, W6): `desk/doctype/desktop_icon/desktop_icon.py:
//! get_desktop_icons` for the boot key `desktop_icons` (`boot.py:get_bootinfo`, only if `is_desktop_icons_page()`;
//! added to boot by S6b together with the M4 part of S-BOOT-22) and `desktop_settings.py:get_desktop_page`/
//! `is_desktop_icons_page` (also read by `getpage desktop` for the `desktop_layout` context).
//!
//! Cache: upstream stores the result in the Redis hash `desktop_icons` per user (cleared by `clear_cache` and
//! `Desktop Icon.on_update`/`on_trash`; an empty result is always computed again because of `if not user_icons`).
//! Karat computes it for each fresh boot, and boot itself is cached in the hash `bootinfo`, like the other
//! navigation modules (boot.md 7.1). Seeding the grid when Desktop Settings change (`seed_desktop_icons`, enqueue)
//! is an M5/M6 write path (boot.md 9).

use super::NavCtx;
use super::workspaces::{json_truthy, py_str};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};

/// `desktop_settings.py:APPS`.
pub const APPS: &str = "Apps";
/// `desktop_settings.py:DESKTOP_ICONS`.
pub const DESKTOP_ICONS: &str = "Desktop Icons";

/// The fields of `frappe.get_all("Desktop Icon", fields=[*fields, "owner"])` in `get_desktop_icons`, upstream
/// order.
const FIELDS: [&str; 16] = [
    "label",
    "bg_color",
    "link",
    "link_type",
    "app",
    "icon_type",
    "parent_icon",
    "icon",
    "link_to",
    "idx",
    "standard",
    "logo_url",
    "hidden",
    "name",
    "restrict_removal",
    "icon_image",
];

/// `desktop_settings.py:get_desktop_page()`: `Apps` or `Desktop Icons`; missing DocType/field or another value
/// -> `Apps`.
pub async fn get_desktop_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let meta = match karat_meta::get_meta(ctx, "Desktop Settings").await {
        Ok(m) => m,
        // `except frappe.DoesNotExistError: frappe.clear_last_message()` (MetaError has not written a message yet).
        Err(karat_meta::MetaError::NotFound { .. }) => return Ok(APPS.into()),
        Err(e) => return Err(e.into()),
    };
    if !meta.has_field("desktop_page") {
        return Ok(APPS.into());
    }
    let page = crate::boot::query::single_value(ctx, "Desktop Settings", "desktop_page").await?;
    Ok(match page.as_str() {
        Some(p @ (APPS | DESKTOP_ICONS)) => p.to_owned(),
        _ => APPS.to_owned(),
    })
}

/// `desktop_settings.py:is_desktop_icons_page()`.
pub async fn is_desktop_icons_page(ctx: &mut Ctx) -> FrappeResult<bool> {
    Ok(get_desktop_page(ctx).await? == DESKTOP_ICONS)
}

/// One `Desktop Icon` row from `get_all`: 16 fields (payload key order) and `owner` (removed from the payload).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IconRow {
    pub fields: Map<String, Json>,
    pub owner: Option<String>,
}

impl IconRow {
    fn text(&self, key: &str) -> Option<&str> {
        self.fields.get(key).and_then(Json::as_str)
    }

    fn name(&self) -> String {
        self.fields.get("name").map(json_text).unwrap_or_default()
    }

    fn is_link(&self) -> bool {
        self.text("icon_type") == Some("Link")
    }

    /// `icon.link_to` if truthy.
    fn link_to(&self) -> Option<String> {
        self.fields
            .get("link_to")
            .filter(|v| json_truthy(Some(v)))
            .map(json_text)
    }
}

fn json_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

/// Installed app for `_has_app_permission`: the `app_title` hook and `add_to_apps_screen[0].has_permission`.
#[derive(Debug, Clone, PartialEq)]
pub struct AppEntry {
    pub name: String,
    /// `(frappe.get_hooks("app_title", app_name=a) or [None])[0]`.
    pub title: Option<Json>,
    pub permission: AppPermission,
}

/// The result of `_has_app_permission` if this app matches the icon.
#[derive(Debug, Clone, PartialEq)]
pub enum AppPermission {
    /// Without `add_to_apps_screen` or without `has_permission`, or the result of its method.
    Allowed(bool),
    /// The `has_permission` method (path) that has not been called yet.
    Method(String),
}

/// The data that `is_icon_permitted` reads for the whole grid.
#[derive(Debug, Clone, Default)]
pub struct PermData {
    /// `frappe.get_roles()`.
    pub roles: Vec<String>,
    /// `utils/modules.py:get_blocked_modules(user)` (`is_module_visible`).
    pub blocked_modules: Vec<String>,
    /// `bootinfo.module_sidebars or {}`.
    pub module_sidebars: Map<String, Json>,
    /// Installed apps, in `frappe.get_installed_apps()` order.
    pub apps: Vec<AppEntry>,
    /// `get_roles_by_icon(user_icons)`.
    pub roles_by_icon: HashMap<String, Vec<String>>,
    /// `get_linked_workspace_modules(user_icons)`: icon name -> workspace module (None if the workspace does not
    /// exist).
    pub modules_by_icon: HashMap<String, Option<String>>,
}

/// The first filter of `get_desktop_icons`: `row.standard or row.owner in ("Administrator", user) or
/// is_shared_icon(row, private_workspaces)`, then sorted by `idx` (stable).
pub fn visible_rows(
    rows: Vec<IconRow>,
    user: &str,
    private_workspaces: &HashSet<String>,
) -> Vec<IconRow> {
    let mut out: Vec<IconRow> = rows
        .into_iter()
        .filter(|r| {
            json_truthy(r.fields.get("standard"))
                || r.owner.as_deref() == Some(karat_perm::ADMINISTRATOR)
                || r.owner.as_deref() == Some(user)
                || is_shared_icon(r, private_workspaces)
        })
        .collect();
    out.sort_by_key(|r| r.fields.get("idx").and_then(Json::as_i64).unwrap_or(0));
    out
}

/// `is_shared_icon(icon, private_workspaces)`: a Link icon whose `link_to` is not a private workspace (`link_to`
/// None is never in the set, so it is shared too).
fn is_shared_icon(icon: &IconRow, private_workspaces: &HashSet<String>) -> bool {
    icon.is_link()
        && !icon
            .fields
            .get("link_to")
            .and_then(Json::as_str)
            .is_some_and(|l| private_workspaces.contains(l))
}

/// `sidebar.py:sidebar_for_module(payload, module)`: the entry `payload[module]`, or the first entry with the same
/// `module` (`entry.get("module") == module`; None matches an entry without `module`).
pub fn sidebar_for_module<'a>(
    payload: &'a Map<String, Json>,
    module: Option<&str>,
) -> Option<&'a Json> {
    if let Some(m) = module
        && let Some(v) = payload.get(m)
    {
        return Some(v);
    }
    payload
        .values()
        .find(|entry| match (entry.get("module"), module) {
            (None | Some(Json::Null), None) => true,
            (Some(Json::String(own)), Some(m)) => own == m,
            _ => false,
        })
}

/// `_has_app_permission(icon)`: the first installed app whose `app_title` equals `icon.label` or whose name
/// equals `icon.app`; no matching app -> False. `Err(path)` = the method of that app must be called first.
fn has_app_permission(icon: &IconRow, apps: &[AppEntry]) -> Result<bool, String> {
    let label = icon.fields.get("label").filter(|v| !v.is_null());
    for a in apps {
        let title_match = match (&a.title, label) {
            (None, None) => true,
            (Some(t), Some(l)) => t == l,
            _ => false,
        };
        if title_match || icon.text("app") == Some(a.name.as_str()) {
            return match &a.permission {
                AppPermission::Allowed(v) => Ok(*v),
                AppPermission::Method(path) => Err(path.clone()),
            };
        }
    }
    Ok(false)
}

/// `is_icon_permitted(icon, bootinfo, roles, icon_module)`.
fn is_icon_permitted(
    icon: &IconRow,
    perm: &PermData,
    icon_roles: &[String],
    icon_module: Option<&str>,
) -> Result<bool, String> {
    if let Some(m) = icon_module.filter(|m| !m.is_empty())
        && perm.blocked_modules.iter().any(|b| b == m)
    {
        return Ok(false);
    }
    if !icon_roles.is_empty() && !icon_roles.iter().any(|r| perm.roles.contains(r)) {
        return Ok(false);
    }
    match icon.text("icon_type") {
        Some("Folder") => Ok(true),
        Some("App") => has_app_permission(icon, &perm.apps),
        _ => {
            let module = icon_module
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    icon.fields
                        .get("label")
                        .filter(|v| !v.is_null())
                        .map(json_text)
                });
            Ok(json_truthy(sidebar_for_module(
                &perm.module_sidebars,
                module.as_deref(),
            )))
        }
    }
}

/// The `if bootinfo:` part of `get_desktop_icons`: the icons that pass `is_icon_permitted` (with the `module` key),
/// then child icons whose parent (the label of an icon without `parent_icon`) did not pass are dropped. `Err(path)`
/// = an `add_to_apps_screen` `has_permission` method whose result is needed but that has not been called yet.
pub fn permitted_icons(
    user_icons: Vec<IconRow>,
    perm: &PermData,
) -> Result<Vec<Map<String, Json>>, String> {
    let mut permitted: Vec<Map<String, Json>> = Vec::new();
    let mut parent_labels: Vec<Option<Json>> = Vec::new();
    for icon in user_icons {
        let name = icon.name();
        let icon_module = perm.modules_by_icon.get(&name).cloned().flatten();
        let roles = perm
            .roles_by_icon
            .get(&name)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if is_icon_permitted(&icon, perm, roles, icon_module.as_deref())? {
            let mut s = icon.fields;
            s.insert(
                "module".into(),
                icon_module.map_or(Json::Null, Json::String),
            );
            if !json_truthy(s.get("parent_icon")) {
                parent_labels.push(s.get("label").cloned().filter(|v| !v.is_null()));
            }
            permitted.push(s);
        }
    }
    Ok(permitted
        .into_iter()
        .filter(
            |s| match s.get("parent_icon").filter(|v| json_truthy(Some(v))) {
                None => true,
                Some(p) => parent_labels.iter().any(|l| l.as_ref() == Some(p)),
            },
        )
        .collect())
}

/// `get_desktop_icons(bootinfo=bootinfo)` for the session user. `bootinfo` None or empty -> `[]` (upstream only
/// fills `permitted_icons` if `bootinfo` is truthy); `is_icon_permitted` reads `bootinfo["module_sidebars"]`.
pub async fn get_desktop_icons(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    bootinfo: Option<&Map<String, Json>>,
) -> FrappeResult<Vec<Map<String, Json>>> {
    let Some(bootinfo) = bootinfo.filter(|b| !b.is_empty()) else {
        return Ok(Vec::new());
    };
    let user = nav.user.clone();
    let mut fields: Vec<&str> = FIELDS.to_vec();
    fields.push("owner");
    let rows = get_all(
        ctx,
        "Desktop Icon",
        ExecuteArgs::new().set("fields", json!(fields)),
    )
    .await?;
    let rows: Vec<IconRow> = rows
        .iter()
        .map(|r| {
            let mut fields = Map::new();
            for f in FIELDS {
                fields.insert(f.into(), r.get(f).map_or(Json::Null, Value::to_json));
            }
            let owner = match r.get("owner") {
                None | Some(Value::Null) => None,
                Some(v) => Some(py_str(v)),
            };
            IconRow { fields, owner }
        })
        .collect();
    let private = private_workspaces(ctx, &rows).await?;
    let user_icons = visible_rows(rows, &user, &private);

    let roles_by_icon = roles_by_icon(ctx, &user_icons).await?;
    let modules_by_icon = linked_workspace_modules(ctx, &user_icons).await?;
    let mut perm = PermData {
        roles: nav.roles(ctx).await?.to_vec(),
        blocked_modules: super::blocked_modules(ctx, &user).await?,
        module_sidebars: bootinfo
            .get("module_sidebars")
            .and_then(Json::as_object)
            .cloned()
            .unwrap_or_default(),
        apps: app_entries(ctx).await?,
        roles_by_icon,
        modules_by_icon,
    };
    // `has_permission` is called only for apps whose icon reaches that check. Each round fills in the result of one
    // method; upstream does not catch its errors.
    loop {
        let path = match permitted_icons(user_icons.clone(), &perm) {
            Ok(icons) => return Ok(icons),
            Err(path) => path,
        };
        let Some(allowed) = karat_auth::apps::call_app_permission(ctx, &path).await? else {
            // STUB S-DESK-05: `has_permission` of `add_to_apps_screen` without an implementation in this binary.
            return Err(ctx.not_implemented(format!(
                "get_desktop_icons: has_permission add_to_apps_screen {path}"
            )));
        };
        for app in &mut perm.apps {
            if app.permission == AppPermission::Method(path.clone()) {
                app.permission = AppPermission::Allowed(allowed);
            }
        }
    }
}

/// `frappe.get_all(doctype, ...)`.
async fn get_all(ctx: &mut Ctx, doctype: &str, args: ExecuteArgs) -> FrappeResult<Vec<Row>> {
    Ok(karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `get_private_workspaces(icons)`: target workspaces of Link icons with `public = 0`.
async fn private_workspaces(ctx: &mut Ctx, icons: &[IconRow]) -> FrappeResult<HashSet<String>> {
    let mut linked: Vec<String> = Vec::new();
    for l in icons
        .iter()
        .filter(|i| i.is_link())
        .filter_map(IconRow::link_to)
    {
        if !linked.contains(&l) {
            linked.push(l);
        }
    }
    if linked.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = get_all(
        ctx,
        "Workspace",
        ExecuteArgs::new()
            .set("filters", json!({"name": ["in", linked], "public": 0}))
            .set("pluck", json!("name")),
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name").map(py_str))
        .collect())
}

/// `get_roles_by_icon(icons)`: `Has Role` rows (`parenttype = "Desktop Icon"`) per icon name.
async fn roles_by_icon(
    ctx: &mut Ctx,
    icons: &[IconRow],
) -> FrappeResult<HashMap<String, Vec<String>>> {
    if icons.is_empty() {
        return Ok(HashMap::new());
    }
    let names: Vec<String> = icons.iter().map(IconRow::name).collect();
    let rows = get_all(
        ctx,
        "Has Role",
        ExecuteArgs::new()
            .set(
                "filters",
                json!({"parenttype": "Desktop Icon", "parent": ["in", names]}),
            )
            .set("fields", json!(["parent", "role"])),
    )
    .await?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for r in &rows {
        let parent = r.get("parent").map(py_str).unwrap_or_default();
        let role = r.get("role").map(py_str).unwrap_or_default();
        out.entry(parent).or_default().push(role);
    }
    Ok(out)
}

/// `get_linked_workspace_modules(icons)`: name of a Link icon with `link_to` -> the `module` of that workspace
/// (None if the workspace does not exist).
async fn linked_workspace_modules(
    ctx: &mut Ctx,
    icons: &[IconRow],
) -> FrappeResult<HashMap<String, Option<String>>> {
    let linked: Vec<(String, String)> = icons
        .iter()
        .filter(|i| i.is_link())
        .filter_map(|i| i.link_to().map(|l| (i.name(), l)))
        .collect();
    if linked.is_empty() {
        return Ok(HashMap::new());
    }
    let mut targets: Vec<String> = Vec::new();
    for (_, w) in &linked {
        if !targets.contains(w) {
            targets.push(w.clone());
        }
    }
    let rows = get_all(
        ctx,
        "Workspace",
        ExecuteArgs::new()
            .set("filters", json!({"name": ["in", targets]}))
            .set("fields", json!(["name", "module"])),
    )
    .await?;
    let modules: HashMap<String, Option<String>> = rows
        .iter()
        .map(|r| {
            let module = match r.get("module") {
                None | Some(Value::Null) => None,
                Some(v) => Some(py_str(v)),
            };
            (r.get("name").map(py_str).unwrap_or_default(), module)
        })
        .collect();
    Ok(linked
        .into_iter()
        .map(|(name, w)| (name, modules.get(&w).cloned().flatten()))
        .collect())
}

/// Installed apps with their `app_title` hook and the `has_permission` path of `add_to_apps_screen[0]`.
async fn app_entries(ctx: &mut Ctx) -> FrappeResult<Vec<AppEntry>> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut out = Vec::new();
    for app in installed.iter() {
        let hooks = karat_sdk::hooks::app_hooks(app).map_err(FrappeError::internal)?;
        let title = hooks.list("app_title").first().cloned();
        let method = hooks
            .list("add_to_apps_screen")
            .first()
            .and_then(|d| d.get("has_permission"))
            .filter(|m| json_truthy(Some(m)))
            .cloned();
        let permission = match method {
            None => AppPermission::Allowed(true),
            Some(method) => AppPermission::Method(json_text(&method)),
        };
        out.push(AppEntry {
            name: app.clone(),
            title,
            permission,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(name: &str, extra: Json, owner: &str) -> IconRow {
        let mut fields = Map::new();
        for f in FIELDS {
            fields.insert(f.into(), Json::Null);
        }
        fields.insert("name".into(), json!(name));
        fields.insert("label".into(), json!(name));
        fields.insert("idx".into(), json!(0));
        fields.insert("standard".into(), json!(0));
        fields.insert("icon_type".into(), json!("Link"));
        if let Json::Object(m) = extra {
            for (k, v) in m {
                fields.insert(k, v);
            }
        }
        IconRow {
            fields,
            owner: Some(owner.into()),
        }
    }

    fn names(v: &[Map<String, Json>]) -> Vec<String> {
        v.iter().map(|m| json_text(&m["name"])).collect()
    }

    fn sidebars(modules: &[&str]) -> Map<String, Json> {
        modules
            .iter()
            .map(|m| ((*m).to_owned(), json!({"module": m, "items": []})))
            .collect()
    }

    #[test]
    fn other_users_icons_only_shared_links() {
        // test_another_users_folder_stays_on_their_grid, test_an_icon_for_a_private_workspace_stays_with_its_owner,
        // test_a_custom_icon_reaches_users_other_than_its_creator.
        let rows = vec![
            icon("std", json!({"standard": 1, "idx": 3}), "x@example.com"),
            icon(
                "folder-lain",
                json!({"icon_type": "Folder", "idx": 1}),
                "x@example.com",
            ),
            icon(
                "link-lain",
                json!({"link_to": "Publik", "idx": 2}),
                "x@example.com",
            ),
            icon(
                "link-privat",
                json!({"link_to": "Privat", "idx": 0}),
                "x@example.com",
            ),
            icon("link-kosong", json!({"idx": 0}), "x@example.com"),
            icon(
                "admin",
                json!({"icon_type": "App", "idx": 2}),
                "Administrator",
            ),
            icon(
                "milik",
                json!({"icon_type": "Folder", "idx": 1}),
                "u@example.com",
            ),
        ];
        let private: HashSet<String> = ["Privat".to_owned()].into();
        let out = visible_rows(rows, "u@example.com", &private);
        let n: Vec<String> = out.iter().map(IconRow::name).collect();
        // Stable idx order: link-kosong (0), milik (1), link-lain (2), admin (2), std (3).
        assert_eq!(n, ["link-kosong", "milik", "link-lain", "admin", "std"]);
    }

    #[test]
    fn icon_permission_per_kind() {
        let mut perm = PermData {
            roles: vec!["All".into(), "KT User".into()],
            blocked_modules: vec!["Blok".into()],
            module_sidebars: sidebars(&["Core", "Website"]),
            apps: vec![
                AppEntry {
                    name: "frappe".into(),
                    title: Some(json!("Frappe Framework")),
                    permission: AppPermission::Allowed(false),
                },
                AppEntry {
                    name: "karat_fixtures".into(),
                    title: Some(json!("Karat Fixtures")),
                    permission: AppPermission::Allowed(true),
                },
            ],
            ..PermData::default()
        };
        perm.roles_by_icon
            .insert("ber-role".into(), vec!["System Manager".into()]);
        perm.roles_by_icon
            .insert("folder-ber-role".into(), vec!["System Manager".into()]);
        perm.modules_by_icon
            .insert("ke-core".into(), Some("Core".into()));
        perm.modules_by_icon
            .insert("ke-blok".into(), Some("Blok".into()));
        perm.modules_by_icon.insert("ws-hilang".into(), None);
        let rows = vec![
            icon("ke-core", json!({"link_to": "Core WS"}), "u"),
            icon("ke-blok", json!({"link_to": "Blok WS"}), "u"),
            icon("Website", json!({}), "u"),
            icon("Tanpa Sidebar", json!({}), "u"),
            icon("ws-hilang", json!({"link_to": "Hilang"}), "u"),
            icon("ber-role", json!({"icon_type": "Folder"}), "u"),
            icon(
                "folder-ber-role",
                json!({"icon_type": "Folder", "link_to": "x"}),
                "u",
            ),
            icon(
                "Framework",
                json!({"icon_type": "App", "app": "frappe"}),
                "u",
            ),
            icon("Karat Fixtures", json!({"icon_type": "App"}), "u"),
            icon(
                "app-asing",
                json!({"icon_type": "App", "app": "erpnext"}),
                "u",
            ),
            icon("folder", json!({"icon_type": "Folder"}), "u"),
        ];
        let out = permitted_icons(rows, &perm).unwrap();
        assert_eq!(
            names(&out),
            ["ke-core", "Website", "Karat Fixtures", "folder"]
        );
        assert_eq!(out[0]["module"], json!("Core"));
        assert_eq!(out[1]["module"], Json::Null);
        assert_eq!(
            out[0].keys().next_back().map(String::as_str),
            Some("module")
        );
        assert_eq!(out[0].len(), FIELDS.len() + 1);
    }

    #[test]
    fn child_dropped_when_parent_does_not_pass() {
        // test_a_folder_and_the_icons_inside_it_reach_the_desktop,
        // test_a_folder_with_no_module_is_still_hidden_by_its_roles.
        let mut perm = PermData {
            roles: vec!["All".into()],
            module_sidebars: sidebars(&["Anak A", "Anak B"]),
            ..PermData::default()
        };
        perm.roles_by_icon
            .insert("Tertutup".into(), vec!["System Manager".into()]);
        let rows = vec![
            icon("Terbuka", json!({"icon_type": "Folder"}), "u"),
            icon("Tertutup", json!({"icon_type": "Folder"}), "u"),
            icon("Anak A", json!({"parent_icon": "Terbuka"}), "u"),
            icon("Anak B", json!({"parent_icon": "Tertutup"}), "u"),
        ];
        let out = permitted_icons(rows, &perm).unwrap();
        assert_eq!(names(&out), ["Terbuka", "Anak A"]);
    }

    #[test]
    fn app_has_permission_only_when_reached() {
        let perm = PermData {
            apps: vec![AppEntry {
                name: "lain".into(),
                title: Some(json!("Lain")),
                permission: AppPermission::Method("lain.perm.check".into()),
            }],
            ..PermData::default()
        };
        let folder = vec![icon("f", json!({"icon_type": "Folder"}), "u")];
        assert!(permitted_icons(folder, &perm).is_ok());
        let app = vec![icon("Lain", json!({"icon_type": "App"}), "u")];
        assert_eq!(
            permitted_icons(app, &perm),
            Err("lain.perm.check".to_owned())
        );
    }

    #[test]
    fn app_title_none_matches_label_none() {
        // `app_title == icon.label`: None == None (app without `app_title`, icon without a label).
        let apps = vec![AppEntry {
            name: "tanpa_judul".into(),
            title: None,
            permission: AppPermission::Allowed(true),
        }];
        let mut i = icon("x", json!({"icon_type": "App"}), "u");
        i.fields.insert("label".into(), Json::Null);
        assert_eq!(has_app_permission(&i, &apps), Ok(true));
        let j = icon("x", json!({"icon_type": "App"}), "u");
        assert_eq!(has_app_permission(&j, &apps), Ok(false));
    }

    #[test]
    fn finds_sidebar_for_module() {
        let mut p = sidebars(&["Core"]);
        p.insert("Ganti Nama".into(), json!({"module": "Asal"}));
        p.insert("Tanpa Modul".into(), json!({"items": []}));
        assert!(sidebar_for_module(&p, Some("Core")).is_some());
        assert_eq!(
            sidebar_for_module(&p, Some("Asal")),
            Some(&json!({"module": "Asal"}))
        );
        assert!(sidebar_for_module(&p, Some("Lain")).is_none());
        // `entry.get("module") == None` matches an entry without `module`.
        assert_eq!(sidebar_for_module(&p, None), Some(&json!({"items": []})));
    }
}
