//! The dock (rail per app), boot read path (FR-DESK-6; docs/m4/boot.md 2.5 items 4-5 and 2.6, plan M4 S6b N4).
//!
//! Upstream `desk/doctype/dock/dock.py`: `dock_records`, `get_dock_layers`, `mounted_apps`, `get_dock`,
//! `stored_row`, `points_somewhere`, `dock_rows`, `get_app_dock`/`build_app_dock`, `get_app_base`,
//! `get_app_entry_set`, `apps_screen_sort_key`, `get_site_dock`, `get_user_dock`, `resolve_dock`, `docked_apps`,
//! `resolve_app_dock`, `dock_key`, `apply_dock_row`, `rail_entry`, `overrides`, `shell_exists`, `is_reachable`,
//! `permitted_workspaces`; plus `sidebar.py:module_of_shell` and `boot.py:get_app_rail_host_map`.
//!
//! The layers are merged by the same code as the sidebar ([`super::keys::resolve_layers`], `keep_unnamed=False`).
//! The Redis cache `dock_layers` and the per-request memo (`request_cache_for_docks`) are replaced by [`DockCtx`],
//! which lives for one boot: its content equals the answer of a direct query, because the upstream cache only
//! stores document addresses and is dropped every time a Dock is written (`drop_dock_caches`). The write path
//! (`save_*`, `mark_as_standard`, the manager) is not ported (S-HTTP-02).

use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::NavCtx;
use super::keys::{Item, resolve_layers};
use super::workspaces::{is_module_visible, json_truthy};

/// `dock.py:SITE_LAYER`.
pub const SITE_LAYER: &str = "";

/// `dock.py:DESTINATION_FIELDS`.
pub const DESTINATION_FIELDS: [&str; 3] = ["link_type", "link_to", "url"];

/// `dock.py:REFERENCE_FIELDS`.
pub const REFERENCE_FIELDS: [&str; 2] = ["icon", "title"];

/// `boot.py:DEFAULT_APP_SEQUENCE_ID`.
pub const DEFAULT_APP_SEQUENCE_ID: i64 = 100;

/// One row of `dock_records()`.
#[derive(Debug, Clone, PartialEq)]
pub struct DockRecord {
    pub name: String,
    pub app: String,
    /// Empty ([`SITE_LAYER`]) for the site layer and the app's default dock.
    pub user: String,
    pub standard: i64,
    pub mount_on: Option<String>,
}

/// The dock memo of one boot (`request_cache_for_docks`, plus the `dock_layers` cache and the Dock documents).
pub struct DockCtx {
    records: Vec<DockRecord>,
    installed: Arc<Vec<String>>,
    app_dock: HashMap<String, Vec<Item>>,
    mounts: Option<IndexMap<String, String>>,
    rows: HashMap<String, Vec<Item>>,
    shells: HashMap<String, Option<Option<String>>>,
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.to_json()).map(|j| match j {
            Json::String(s) => s,
            other => other.to_string(),
        }),
    }
}

/// `row.get(field) or None` for a text column.
fn or_none(v: Option<&Json>) -> Json {
    if json_truthy(v) {
        v.cloned().unwrap_or(Json::Null)
    } else {
        Json::Null
    }
}

fn int_of(v: Option<&Json>) -> i64 {
    match v {
        Some(Json::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Json::Bool(b)) => i64::from(*b),
        Some(Json::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// `dock.py:stored_row(row)`.
pub fn stored_row(row: &Item) -> Item {
    let mut out = Map::new();
    for f in DESTINATION_FIELDS {
        out.insert(f.into(), or_none(row.get(f)));
    }
    out.insert("icon".into(), or_none(row.get("icon")));
    out.insert("title".into(), or_none(row.get("title")));
    out.insert("added".into(), json!(int_of(row.get("added"))));
    out.insert("hidden".into(), json!(int_of(row.get("hidden"))));
    out
}

/// `dock.py:points_somewhere(entry)`.
pub fn points_somewhere(entry: &Item) -> bool {
    if entry.get("link_type").and_then(Json::as_str) == Some("URL") {
        return json_truthy(entry.get("url"));
    }
    json_truthy(entry.get("link_type")) && json_truthy(entry.get("link_to"))
}

/// `dock.py:dock_key(entry)`.
pub fn dock_key(entry: &Item) -> String {
    DESTINATION_FIELDS
        .iter()
        .map(|f| match entry.get(*f) {
            Some(Json::String(s)) => s.clone(),
            v if json_truthy(v) => v.map(Json::to_string).unwrap_or_default(),
            _ => String::new(),
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// `dock.py:rail_entry(entry)`. `_()` for `en` is the identity (S-MISC-05).
pub fn rail_entry(entry: &Item) -> Item {
    let mut out = Map::new();
    for f in DESTINATION_FIELDS.iter().chain(REFERENCE_FIELDS.iter()) {
        out.insert((*f).into(), entry.get(*f).cloned().unwrap_or(Json::Null));
    }
    out
}

/// `dock.py:overrides(row)`: the reference columns that are not empty.
fn overrides(row: &Item) -> Item {
    REFERENCE_FIELDS
        .iter()
        .filter(|f| json_truthy(row.get(**f)))
        .map(|f| ((*f).to_owned(), row.get(*f).cloned().unwrap_or(Json::Null)))
        .collect()
}

/// `dock.py:apply_dock_row(row, entry)`.
pub fn apply_dock_row(row: &Item, entry: Option<&Item>) -> Option<Item> {
    if json_truthy(row.get("added")) {
        return Some(rail_entry(row));
    }
    let mut out = entry?.clone();
    for (k, v) in overrides(row) {
        out.insert(k, v);
    }
    Some(out)
}

/// `apps_screen_sort_key()` for one app: `sequence_id` of `add_to_apps_screen` (or
/// [`DEFAULT_APP_SEQUENCE_ID`]), index in `installed_apps`, name.
fn app_sequence(app: &str) -> FrappeResult<f64> {
    let hooks = karat_sdk::hooks::app_hooks(app).map_err(karat_core::FrappeError::internal)?;
    let declared = hooks.list("add_to_apps_screen").first();
    let seq = declared.and_then(|d| d.get("sequence_id"));
    Ok(match seq {
        Some(v) if json_truthy(Some(v)) => v.as_f64().unwrap_or(DEFAULT_APP_SEQUENCE_ID as f64),
        _ => DEFAULT_APP_SEQUENCE_ID as f64,
    })
}

impl DockCtx {
    /// `dock_records()` and `frappe.get_installed_apps()`.
    pub async fn load(ctx: &mut Ctx) -> FrappeResult<Self> {
        let args = ExecuteArgs::new()
            .set(
                "fields",
                json!(["name", "app", "user", "standard", "mount_on"]),
            )
            .set("limit_page_length", json!(0));
        let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Dock", args).await?;
        let records = rows
            .iter()
            .map(|r| DockRecord {
                name: text(r.get("name")).unwrap_or_default(),
                app: text(r.get("app")).unwrap_or_default(),
                user: text(r.get("user")).unwrap_or_default(),
                standard: r
                    .get("standard")
                    .map(|v| int_of(Some(&v.to_json())))
                    .unwrap_or(0),
                mount_on: text(r.get("mount_on")).filter(|m| !m.is_empty()),
            })
            .collect();
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        Ok(Self {
            records,
            installed,
            app_dock: HashMap::new(),
            mounts: None,
            rows: HashMap::new(),
            shells: HashMap::new(),
        })
    }

    /// `dock_records()`.
    pub fn records(&self) -> &[DockRecord] {
        &self.records
    }

    /// `get_dock(app, user, standard)`: the name of the layer document (`get_dock_layers`, the last entry wins).
    fn get_dock(&self, app: &str, user: &str, standard: i64) -> Option<String> {
        self.records
            .iter()
            .rev()
            .find(|r| r.app == app && r.user == user && r.standard == standard)
            .map(|r| r.name.clone())
    }

    /// `dock_rows(get_dock(...))`: the stored rows in `idx` order, without rows that point nowhere.
    async fn dock_rows(&mut self, ctx: &mut Ctx, name: Option<String>) -> FrappeResult<Vec<Item>> {
        let Some(name) = name else {
            return Ok(Vec::new());
        };
        if let Some(rows) = self.rows.get(&name) {
            return Ok(rows.clone());
        }
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `link_type`, `link_to`, `url`, `icon`, `title`, `added`, `hidden` FROM `tabDock Item` \
             WHERE `parent` = ? AND `parenttype` = 'Dock' AND `parentfield` = 'items' ORDER BY `idx` ASC",
            &[Value::from(name.as_str())],
        )
        .await?;
        let rows: Vec<Item> = rows
            .iter()
            .map(|r| {
                let raw: Item = r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect();
                stored_row(&raw)
            })
            .filter(points_somewhere)
            .collect();
        self.rows.insert(name, rows.clone());
        Ok(rows)
    }

    /// `get_app_dock(app)` (`build_app_dock`): the rows of the app's default dock, without duplicate keys.
    pub async fn get_app_dock(&mut self, ctx: &mut Ctx, app: &str) -> FrappeResult<Vec<Item>> {
        if let Some(rows) = self.app_dock.get(app) {
            return Ok(rows.clone());
        }
        let shipped = self.get_dock(app, SITE_LAYER, 1);
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for row in self.dock_rows(ctx, shipped).await? {
            if seen.insert(dock_key(&row)) {
                rows.push(row);
            }
        }
        self.app_dock.insert(app.to_owned(), rows.clone());
        Ok(rows)
    }

    /// `mounted_apps()` (= `boot.py:get_app_rail_host_map()`): companion app to the host whose rail it is mounted on.
    pub async fn mounted_apps(&mut self, ctx: &mut Ctx) -> FrappeResult<IndexMap<String, String>> {
        if let Some(m) = &self.mounts {
            return Ok(m.clone());
        }
        // `{row["app"]: row for row in dock_records() if row["standard"]}`: position of the first key, value of the
        // last.
        let mut shipped: IndexMap<String, DockRecord> = IndexMap::new();
        for r in self.records.iter().filter(|r| r.standard != 0) {
            shipped.insert(r.app.clone(), r.clone());
        }
        let installed = Arc::clone(&self.installed);
        let mut mounts = IndexMap::new();
        for (app, row) in &shipped {
            let Some(host) = row.mount_on.as_deref() else {
                continue;
            };
            if host == app || !installed.iter().any(|a| a == host) || !installed.contains(app) {
                continue;
            }
            if !shipped.contains_key(host) || self.get_app_dock(ctx, host).await?.is_empty() {
                continue;
            }
            if self.get_app_dock(ctx, app).await?.is_empty() {
                continue;
            }
            mounts.insert(app.clone(), host.to_owned());
        }
        self.mounts = Some(mounts.clone());
        Ok(mounts)
    }

    /// `get_app_base(app)`: the app's own dock plus the rows of each companion mounted on it.
    pub async fn get_app_base(&mut self, ctx: &mut Ctx, app: &str) -> FrappeResult<Vec<Item>> {
        let own = self.get_app_dock(ctx, app).await?;
        let mounts = self.mounted_apps(ctx).await?;
        if !mounts.values().any(|h| h == app) {
            return Ok(own);
        }
        let mut seen: HashSet<String> = own.iter().map(dock_key).collect();
        let mut rows = own;
        let installed = Arc::clone(&self.installed);
        let mut companions: Vec<&String> = mounts.keys().collect();
        // `sorted(mounts, key=installed.index)`: a companion is always installed (a condition of `mounted_apps`).
        companions.sort_by_key(|c| installed.iter().position(|a| a == *c).unwrap_or(usize::MAX));
        for companion in companions {
            if mounts.get(companion).map(String::as_str) != Some(app) {
                continue;
            }
            for row in self.get_app_dock(ctx, companion).await? {
                if seen.insert(dock_key(&row)) {
                    rows.push(row);
                }
            }
        }
        Ok(rows)
    }

    /// `get_app_entry_set(app)`: the app dock entries that the session user can reach (`app_data[].dock`).
    pub async fn get_app_entry_set(
        &mut self,
        ctx: &mut Ctx,
        nav: &mut NavCtx,
        app: &str,
    ) -> FrappeResult<Vec<Item>> {
        let mut out = Vec::new();
        for row in self.get_app_base(ctx, app).await? {
            if self.is_reachable(ctx, nav, &row).await? {
                out.push(rail_entry(&row));
            }
        }
        Ok(out)
    }

    /// `docked_apps()`: installed apps that have a Dock record, without companions, in apps screen order.
    pub async fn docked_apps(&mut self, ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
        let mounted = self.mounted_apps(ctx).await?;
        let mut apps: Vec<String> = Vec::new();
        for r in &self.records {
            if self.installed.contains(&r.app)
                && !mounted.contains_key(&r.app)
                && !apps.contains(&r.app)
            {
                apps.push(r.app.clone());
            }
        }
        let mut keyed = Vec::with_capacity(apps.len());
        for app in apps {
            let seq = app_sequence(&app)?;
            let idx = self
                .installed
                .iter()
                .position(|a| *a == app)
                .unwrap_or(usize::MAX);
            keyed.push((seq, idx, app));
        }
        keyed.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        Ok(keyed.into_iter().map(|(_, _, app)| app).collect())
    }

    /// `resolve_app_dock(app)` (upto `user`, gated): the app dock, then the site layer, then the session user's layer.
    pub async fn resolve_app_dock(
        &mut self,
        ctx: &mut Ctx,
        nav: &mut NavCtx,
        app: &str,
    ) -> FrappeResult<Vec<Item>> {
        let base = self.get_app_base(ctx, app).await?;
        let site = self.get_dock(app, SITE_LAYER, 0);
        let site = self.dock_rows(ctx, site).await?;
        let user = self.get_dock(app, &ctx.user, 0);
        let user = self.dock_rows(ctx, user).await?;
        let (resolved, hidden) =
            resolve_layers(&base, &[site, user], dock_key, apply_dock_row, false);
        let mut out = Vec::with_capacity(resolved.len());
        for entry in resolved {
            if !self.is_reachable(ctx, nav, &entry).await? {
                continue;
            }
            let mut e = rail_entry(&entry);
            let h = hidden.get(&dock_key(&entry)).copied().unwrap_or(false);
            e.insert("hidden".into(), json!(i64::from(h)));
            out.push(e);
        }
        Ok(out)
    }

    /// `resolve_dock()`: the rail of each app for the session user; an app with an empty rail is not included.
    pub async fn resolve_dock(
        &mut self,
        ctx: &mut Ctx,
        nav: &mut NavCtx,
    ) -> FrappeResult<Map<String, Json>> {
        let mut out = Map::new();
        for app in self.docked_apps(ctx).await? {
            let rail = self.resolve_app_dock(ctx, nav, &app).await?;
            if !rail.is_empty() {
                out.insert(
                    app,
                    Json::Array(rail.into_iter().map(Json::Object).collect()),
                );
            }
        }
        Ok(out)
    }

    /// The module of a shell: `sidebar.py:module_of_shell(shell)`, with `shell_exists` on the outside (`None` if the
    /// shell exists neither as a Module Def nor as a Sidebar).
    async fn shell_module(
        &mut self,
        ctx: &mut Ctx,
        shell: &str,
    ) -> FrappeResult<Option<Option<String>>> {
        if let Some(found) = self.shells.get(shell) {
            return Ok(found.clone());
        }
        let module_def = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabModule Def` WHERE `name` = ?",
            &[Value::from(shell)],
        )
        .await?;
        let found = if module_def.is_empty() {
            let sidebar = karat_db::sql(
                &mut ctx.db,
                "SELECT `module` FROM `tabSidebar` WHERE `name` = ?",
                &[Value::from(shell)],
            )
            .await?;
            sidebar
                .first()
                .map(|r| text(r.get("module")).filter(|m| !m.is_empty()))
        } else {
            Some(Some(shell.to_owned()))
        };
        self.shells.insert(shell.to_owned(), found.clone());
        Ok(found)
    }

    /// `dock.py:is_reachable(entry)` for the session user.
    pub async fn is_reachable(
        &mut self,
        ctx: &mut Ctx,
        nav: &mut NavCtx,
        entry: &Item,
    ) -> FrappeResult<bool> {
        let link_to = entry
            .get("link_to")
            .and_then(Json::as_str)
            .unwrap_or_default();
        match entry.get("link_type").and_then(Json::as_str) {
            Some("Sidebar") => {
                if link_to.is_empty() {
                    return Ok(false);
                }
                match self.shell_module(ctx, link_to).await? {
                    None => Ok(false),
                    Some(module) => is_module_visible(ctx, module.as_deref()).await,
                }
            }
            Some("Workspace") => nav.allowed_workspaces_contains(ctx, link_to).await,
            _ => Ok(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Json) -> Item {
        match v {
            Json::Object(m) => m,
            _ => unreachable!(),
        }
    }

    #[test]
    fn stored_row_and_key() {
        let row = obj(json!({
            "link_type": "Sidebar", "link_to": "Build", "url": "", "icon": "", "title": null,
            "added": 0, "hidden": "1"
        }));
        let s = stored_row(&row);
        assert_eq!(
            Json::Object(s.clone()),
            json!({"link_type": "Sidebar", "link_to": "Build", "url": null, "icon": null, "title": null,
                   "added": 0, "hidden": 1})
        );
        assert_eq!(dock_key(&s), "Sidebar|Build|");
        assert!(points_somewhere(&s));
        let url = obj(json!({"link_type": "URL", "link_to": "x", "url": null}));
        assert!(!points_somewhere(&url));
        let bare = obj(json!({"link_type": "Workspace", "link_to": null}));
        assert!(!points_somewhere(&bare));
    }

    #[test]
    fn reference_and_added_rows() {
        let entry = stored_row(&obj(json!({
            "link_type": "Sidebar", "link_to": "Geo", "icon": "geo-pin-soft", "title": "Geo"
        })));
        // Reference: only display columns that are not empty override.
        let row = stored_row(&obj(
            json!({"link_type": "Sidebar", "link_to": "Geo", "title": "Peta", "hidden": 1}),
        ));
        let got = apply_dock_row(&row, Some(&entry)).unwrap();
        assert_eq!(got["title"], json!("Peta"));
        assert_eq!(got["icon"], json!("geo-pin-soft"));
        // A reference to an entry that does not exist is skipped.
        assert!(apply_dock_row(&row, None).is_none());
        // An added row becomes a rail entry as it is.
        let added = stored_row(&obj(json!({
            "link_type": "URL", "url": "https://example.com", "icon": "link", "title": "Contoh", "added": 1
        })));
        let got = apply_dock_row(&added, None).unwrap();
        assert_eq!(
            Json::Object(got),
            json!({"link_type": "URL", "link_to": null, "url": "https://example.com", "icon": "link",
                   "title": "Contoh"})
        );
    }

    #[test]
    fn dock_layer_drops_what_is_not_mentioned() {
        let base: Vec<Item> = ["A", "B", "C"]
            .iter()
            .map(|m| {
                stored_row(&obj(
                    json!({"link_type": "Sidebar", "link_to": m, "title": m}),
                ))
            })
            .collect();
        let site: Vec<Item> = vec![
            stored_row(&obj(json!({"link_type": "Sidebar", "link_to": "C"}))),
            stored_row(&obj(
                json!({"link_type": "Sidebar", "link_to": "A", "hidden": 1}),
            )),
        ];
        let (resolved, hidden) =
            resolve_layers(&base, &[site, Vec::new()], dock_key, apply_dock_row, false);
        let order: Vec<&str> = resolved
            .iter()
            .map(|e| e["link_to"].as_str().unwrap())
            .collect();
        assert_eq!(order, ["C", "A"]);
        assert_eq!(hidden.get("Sidebar|A|"), Some(&true));
        assert_eq!(hidden.get("Sidebar|B|"), Some(&false));
    }
}
