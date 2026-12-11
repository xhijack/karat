//! Halaman Desktop Icons (FR-DESK-6, S5a N6; boot.md 2.8, W6): `desk/doctype/desktop_icon/desktop_icon.py:
//! get_desktop_icons` untuk key boot `desktop_icons` (`boot.py:get_bootinfo`, hanya bila `is_desktop_icons_page()`;
//! dipasang di boot oleh S6b bersama bagian M4 S-BOOT-22) dan `desktop_settings.py:get_desktop_page`/
//! `is_desktop_icons_page` (juga dibaca `getpage desktop` untuk konteks `desktop_layout`).
//!
//! Cache: upstream menyimpan hasil di hash Redis `desktop_icons` per user (dibersihkan `clear_cache` dan
//! `Desktop Icon.on_update`/`on_trash`; hasil kosong selalu dihitung ulang karena `if not user_icons`). Karat
//! menghitung per boot segar, dan boot sendiri di-cache di hash `bootinfo`, seperti modul navigasi lain (boot.md 7.1).
//! Seeding grid saat Desktop Settings diubah (`seed_desktop_icons`, enqueue) adalah jalur tulis M5/M6 (boot.md 9).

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

/// Field `frappe.get_all("Desktop Icon", fields=[*fields, "owner"])` di `get_desktop_icons`, urutan upstream.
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

/// `desktop_settings.py:get_desktop_page()`: `Apps` atau `Desktop Icons`; DocType/field tidak ada atau nilai lain
/// -> `Apps`.
pub async fn get_desktop_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let meta = match karat_meta::get_meta(ctx, "Desktop Settings").await {
        Ok(m) => m,
        // `except frappe.DoesNotExistError: frappe.clear_last_message()` (MetaError belum menulis pesan).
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

/// Satu baris `Desktop Icon` hasil `get_all`: 16 field (urutan key payload) dan `owner` (dihapus dari payload).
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

    /// `icon.link_to` bila truthy.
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

/// App terpasang untuk `_has_app_permission`: hook `app_title` dan `add_to_apps_screen[0].has_permission`.
#[derive(Debug, Clone, PartialEq)]
pub struct AppEntry {
    pub name: String,
    /// `(frappe.get_hooks("app_title", app_name=a) or [None])[0]`.
    pub title: Option<Json>,
    pub permission: AppPermission,
}

/// Hasil `_has_app_permission` bila app ini cocok dengan ikon.
#[derive(Debug, Clone, PartialEq)]
pub enum AppPermission {
    /// Tanpa `add_to_apps_screen`, tanpa `has_permission`, atau method yang sudah di-port (hasilnya).
    Allowed(bool),
    /// Method `has_permission` yang belum punya port Rust (path).
    Unported(String),
}

/// Data yang dibaca `is_icon_permitted` untuk seluruh grid.
#[derive(Debug, Clone, Default)]
pub struct PermData {
    /// `frappe.get_roles()`.
    pub roles: Vec<String>,
    /// `utils/modules.py:get_blocked_modules(user)` (`is_module_visible`).
    pub blocked_modules: Vec<String>,
    /// `bootinfo.module_sidebars or {}`.
    pub module_sidebars: Map<String, Json>,
    /// App terpasang, urutan `frappe.get_installed_apps()`.
    pub apps: Vec<AppEntry>,
    /// `get_roles_by_icon(user_icons)`.
    pub roles_by_icon: HashMap<String, Vec<String>>,
    /// `get_linked_workspace_modules(user_icons)`: nama ikon -> modul workspace (None bila workspace tidak ada).
    pub modules_by_icon: HashMap<String, Option<String>>,
}

/// Saringan pertama `get_desktop_icons`: `row.standard or row.owner in ("Administrator", user) or
/// is_shared_icon(row, private_workspaces)`, lalu urut `idx` (stabil).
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

/// `is_shared_icon(icon, private_workspaces)`: ikon Link yang `link_to`-nya bukan workspace privat (`link_to` None
/// tidak pernah ada di himpunan, jadi ikut dibagi).
fn is_shared_icon(icon: &IconRow, private_workspaces: &HashSet<String>) -> bool {
    icon.is_link()
        && !icon
            .fields
            .get("link_to")
            .and_then(Json::as_str)
            .is_some_and(|l| private_workspaces.contains(l))
}

/// `sidebar.py:sidebar_for_module(payload, module)`: entri `payload[module]`, atau entri pertama yang `module`-nya
/// sama (`entry.get("module") == module`; None cocok dengan entri tanpa `module`).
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

/// `_has_app_permission(icon)`: app terpasang pertama yang `app_title`-nya sama dengan `icon.label` atau namanya
/// sama dengan `icon.app`; tanpa app cocok -> False.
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
                AppPermission::Unported(path) => Err(path.clone()),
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

/// Bagian `if bootinfo:` `get_desktop_icons`: ikon yang lolos `is_icon_permitted` (dengan key `module`), lalu ikon
/// anak yang induknya (label ikon tanpa `parent_icon`) tidak lolos dibuang. `Err(path)` = method `has_permission`
/// `add_to_apps_screen` yang belum di-port.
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

/// `get_desktop_icons(bootinfo=bootinfo)` untuk session user. `bootinfo` None atau kosong -> `[]` (upstream hanya
/// mengisi `permitted_icons` bila `bootinfo` truthy); `bootinfo["module_sidebars"]` dibaca `is_icon_permitted`.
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
    let perm = PermData {
        roles: nav.roles(ctx).await?.to_vec(),
        blocked_modules: karat_perm::hooks::desk::blocked_modules(ctx, &user).await?,
        module_sidebars: bootinfo
            .get("module_sidebars")
            .and_then(Json::as_object)
            .cloned()
            .unwrap_or_default(),
        apps: app_entries(ctx).await?,
        roles_by_icon,
        modules_by_icon,
    };
    permitted_icons(user_icons, &perm).map_err(|path| {
        // STUB S-DESK-05: `has_permission` `add_to_apps_screen` app lain untuk ikon App (D-12 "Saat app").
        ctx.not_implemented(format!(
            "get_desktop_icons: has_permission add_to_apps_screen {path}"
        ))
    })
}

/// `frappe.get_all(doctype, ...)`.
async fn get_all(ctx: &mut Ctx, doctype: &str, args: ExecuteArgs) -> FrappeResult<Vec<Row>> {
    Ok(karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `get_private_workspaces(icons)`: workspace tujuan ikon Link yang `public = 0`.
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

/// `get_roles_by_icon(icons)`: baris `Has Role` (`parenttype = "Desktop Icon"`) per nama ikon.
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

/// `get_linked_workspace_modules(icons)`: nama ikon Link ber-`link_to` -> `module` workspace itu (None bila
/// workspace tidak ada).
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

/// App terpasang dengan hook `app_title` dan hasil `has_permission` `add_to_apps_screen[0]` (method frappe
/// `frappe.permissions.check_app_permission` di-port; method lain ditandai `Unported`, dijawab D-4 hanya bila ikon
/// mencapainya).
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
            Some(Json::String(m)) if m == "frappe.permissions.check_app_permission" => {
                AppPermission::Allowed(karat_perm::roles::check_app_permission(ctx).await?)
            }
            Some(other) => AppPermission::Unported(json_text(&other)),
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
    fn ikon_milik_user_lain_hanya_link_yang_dibagi() {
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
        // Urut idx stabil: link-kosong (0), milik (1), link-lain (2), admin (2), std (3).
        assert_eq!(n, ["link-kosong", "milik", "link-lain", "admin", "std"]);
    }

    #[test]
    fn izin_ikon_per_jenis() {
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
    fn anak_dibuang_bila_induk_tidak_lolos() {
        // test_a_folder_and_the_icons_inside_it_reach_the_desktop, test_a_folder_with_no_module_is_still_hidden_by_its_roles.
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
    fn app_tanpa_port_has_permission_d4_hanya_bila_tercapai() {
        let perm = PermData {
            apps: vec![AppEntry {
                name: "lain".into(),
                title: Some(json!("Lain")),
                permission: AppPermission::Unported("lain.perm.check".into()),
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
    fn app_title_none_cocok_dengan_label_none() {
        // `app_title == icon.label`: None == None (app tanpa `app_title`, ikon tanpa label).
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
    fn sidebar_untuk_modul() {
        let mut p = sidebars(&["Core"]);
        p.insert("Ganti Nama".into(), json!({"module": "Asal"}));
        p.insert("Tanpa Modul".into(), json!({"items": []}));
        assert!(sidebar_for_module(&p, Some("Core")).is_some());
        assert_eq!(
            sidebar_for_module(&p, Some("Asal")),
            Some(&json!({"module": "Asal"}))
        );
        assert!(sidebar_for_module(&p, Some("Lain")).is_none());
        // `entry.get("module") == None` cocok dengan entri tanpa `module`.
        assert_eq!(sidebar_for_module(&p, None), Some(&json!({"items": []})));
    }
}
