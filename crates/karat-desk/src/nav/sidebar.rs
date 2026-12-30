//! The v16 Desk module sidebars for one user (FR-DESK-6, `boot.module_sidebars`; docs/m4/boot.md 2.5 and section 6;
//! plan M4 S6a N3).
//!
//! Upstream `desk/doctype/sidebar/sidebar.py` (document bases and computed bases, filter, resolve, the `Private`
//! shell), `desk/doctype/sidebar_item_type/{visibility,sidebar_item_type}.py` (visibility rules per item type),
//! `desk/doctype/module_onboarding/module_onboarding.py:get_permitted_onboardings`, and `boot.py`
//! (`get_module_sidebars`, `build_entity_module_map`).
//!
//! The flow is the same as upstream:
//!
//! 1. [`get_navigable_modules`]: every `Module Def` in name order, minus the modules that the user has blocked and
//!    code-only modules (`Private` is kept).
//! 2. [`SidebarContext::for_modules`]: the base per shell ([`get_sidebar_bases`]: the `Sidebar` document +
//!    `Sidebar Item`, or a base computed from the module contents), the workspaces per module, the user's private
//!    workspaces, the permitted onboardings, and the addresses of the Custom Sidebar layers.
//! 3. [`resolve_sidebar`]: permission filter per item type, `hidden` items dropped, private workspaces added
//!    (`derived`), shells without navigable items dropped.
//!
//! Upstream bugs that are replicated (boot.md section 6): a computed base without a document carries `computed: 0`
//! (item 2), a computed item carries `null` for columns that `generate_items` does not create (item 3). Queries go
//! through `run_list` with exactly the upstream arguments, so that MariaDB orders ties the same way (item 1). No
//! Redis cache (`sidebar_computed_base`, `sidebar_item_types`): computed fresh per [`NavCtx`] (M4-D6). `_()` of
//! labels = identity (`en`; boot in other languages is held back by guard S-BOOT-14).
//!
//! Custom Sidebar layers (`custom_sidebar.py:merged_for_viewer`/`merged_arrangement`, `desk/layers.py` including
//! anchor mode) are applied through [`super::layers`] (S6b N4). Not ported yet, answered with D-4 (fail-closed):
//! item types with the `Custom` rule (a Python `can_see` of an app; M6 `SPEC.md:383`, D-12; the [`D4_CUSTOM_RULE`]
//! branch marked `STUB S-BOOT-28`).

use indexmap::IndexMap;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;
use std::sync::Arc;

use super::NavCtx;
use super::keys::{Item, as_payload_row, item_key, item_type_columns, payload_columns};
use super::layers::{
    SidebarLayer, allowed_added_item, get_layers_for, merged_arrangement, merged_for_viewer,
};
use super::workspaces::{json_truthy, module_placement, row_json};

/// `workspace.py:PRIVATE_MODULE`.
pub const PRIVATE_MODULE: &str = "Private";

/// `sidebar.py:MODULE_CONTENT_ENTITIES`: the kinds of module contents, in computed sidebar order.
pub const MODULE_CONTENT_ENTITIES: [&str; 5] =
    ["Workspace", "Dashboard", "DocType", "Report", "Page"];

/// `sidebar.py:COMPUTED_DOCTYPE_LIMIT`: the display limit for DocTypes in a computed sidebar.
pub const COMPUTED_DOCTYPE_LIMIT: usize = 15;

/// `sidebar.py:DEFAULT_HEADER_ICON`.
pub const DEFAULT_HEADER_ICON: &str = "hammer";

/// `sidebar.py:PRIVATE_HEADER_ICON`.
pub const PRIVATE_HEADER_ICON: &str = "user";

/// Start of the D-4 message for the branch of a Sidebar Item Type with the `Custom` rule (the app's `can_see`).
pub const D4_CUSTOM_RULE: &str =
    "module_sidebars: Sidebar Item Type with a Custom rule (app can_see)";

/// `module_onboarding.py:IMPLICIT_ROLE`.
const ONBOARDING_IMPLICIT_ROLE: &str = "System Manager";

/// `visibility.py`: the `Sidebar Item Type.permission_rule` rules.
const READABLE_DOCTYPE: &str = "Readable DocType";
const PERMITTED_PAGE: &str = "Permitted Page";
const DERIVED_FROM_CHILDREN: &str = "Derived From Children";
const ALWAYS_VISIBLE: &str = "Always Visible";
const CUSTOM: &str = "Custom";

/// The columns of `get_sidebar_items` (`frappe.get_all("Sidebar Item", fields=...)`), upstream order.
const SIDEBAR_ITEM_FIELDS: [&str; 23] = [
    "parent",
    "idx",
    "key",
    "item_type",
    "label",
    "link_doctype",
    "type",
    "link_type",
    "link_to",
    "icon",
    "child",
    "indent",
    "collapsible",
    "keep_closed",
    "url",
    "show_arrow",
    "filters",
    "route",
    "route_options",
    "navigate_to_tab",
    "open_in_new_tab",
    "is_default_module",
    "hidden",
];

fn get(row: &Item, field: &str) -> Json {
    row.get(field).cloned().unwrap_or(Json::Null)
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Str(s)) => Some(s.clone()),
        Some(other) => match other.to_json() {
            Json::String(s) => Some(s),
            j => Some(j.to_string()),
        },
    }
}

fn json_text(v: Option<&Json>) -> Option<String> {
    match v {
        None | Some(Json::Null) => None,
        Some(Json::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

/// `frappe.get_all(doctype, ...)` (`run_list`, no permissions, no limit).
async fn get_all(ctx: &mut Ctx, doctype: &str, args: ExecuteArgs) -> FrappeResult<Vec<Row>> {
    Ok(karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `_(text)`: identity (S-DESK-07).
fn translate(v: Json) -> Json {
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Module contents and the computed sidebar
// ---------------------------------------------------------------------------------------------------------------

/// One row of module contents (`get_module_contents`): `name`, plus `title` (Page) and `icon` (Workspace).
#[derive(Debug, Clone, PartialEq)]
pub struct ContentRow {
    pub name: String,
    pub title: Json,
    pub icon: Json,
}

impl ContentRow {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            title: Json::Null,
            icon: Json::Null,
        }
    }
}

/// The contents of one module after `arrange_contents`: the entities in sidebar order and the number of dropped
/// DocTypes (`OVERFLOW_KEY`, 0 = none).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contents {
    pub held: Vec<(String, Vec<ContentRow>)>,
    pub dropped: usize,
}

impl Contents {
    fn rows(&self, entity: &str) -> &[ContentRow] {
        self.held
            .iter()
            .find(|(e, _)| e == entity)
            .map_or(&[], |(_, r)| r.as_slice())
    }
}

/// `sidebar.py:arrange_contents(held)`: DocTypes are cut to [`COMPUTED_DOCTYPE_LIMIT`]; without a Workspace,
/// DocTypes move to the front (`{"DocType": ..., **held}`). `held` is in [`MODULE_CONTENT_ENTITIES`] order.
pub fn arrange_contents(held: Vec<(String, Vec<ContentRow>)>) -> Contents {
    let mut held = held;
    let mut dropped = 0;
    for (entity, rows) in &mut held {
        if entity == "DocType" {
            dropped = rows.len().saturating_sub(COMPUTED_DOCTYPE_LIMIT);
            rows.truncate(COMPUTED_DOCTYPE_LIMIT);
        }
    }
    let has_workspace = held
        .iter()
        .any(|(e, rows)| e == "Workspace" && !rows.is_empty());
    if !has_workspace && let Some(pos) = held.iter().position(|(e, _)| e == "DocType") {
        let doctypes = held.remove(pos);
        held.insert(0, doctypes);
    }
    Contents { held, dropped }
}

/// `sidebar.py:generate_items(held, module)`: the computed sidebar items from the module contents.
///
/// Reports are always under the Section Break "Reports" (`child: 1`); Dashboards and Pages get a section if there
/// is more than one. The workspace with the module's name gets the label `_("Home")`, a DocType named "settings"
/// the icon `settings`. After a DocType block that was cut: an item `"{n} more not shown"` to the `DocType` list
/// with `filters` from `json.dumps`.
pub fn generate_items(contents: &Contents, module: Option<&str>) -> Vec<Item> {
    let section_of = |e: &str| match e {
        "Report" => Some("Reports"),
        "Dashboard" => Some("Dashboards"),
        "Page" => Some("Pages"),
        _ => None,
    };
    let icon_of = |e: &str| match e {
        "Report" => json!("table"),
        "Page" => json!("panel-top"),
        "Workspace" => json!("wallpaper"),
        _ => Json::Null,
    };
    let mut items = Vec::new();
    for (entity, rows) in &contents.held {
        if rows.is_empty() {
            continue;
        }
        let sectioned = section_of(entity).is_some() && (entity == "Report" || rows.len() > 1);
        if let Some(label) = section_of(entity).filter(|_| sectioned) {
            let mut s = Item::new();
            s.insert("type".into(), json!("Section Break"));
            s.insert("label".into(), json!(label));
            s.insert("indent".into(), json!(1));
            s.insert("collapsible".into(), json!(1));
            items.push(s);
        }
        for row in rows {
            let mut item = Item::new();
            item.insert("type".into(), json!("Link"));
            item.insert("link_type".into(), json!(entity));
            item.insert("link_to".into(), json!(row.name));
            let label = if entity == "Page" {
                row.title.clone()
            } else {
                json!(row.name)
            };
            item.insert("label".into(), label);
            item.insert("icon".into(), icon_of(entity));
            if entity == "Workspace" && module.is_some_and(|m| !m.is_empty() && m == row.name) {
                item.insert("label".into(), translate(json!("Home")));
            }
            if entity == "DocType" && row.name.to_lowercase().contains("settings") {
                item.insert("icon".into(), json!("settings"));
            }
            if entity == "Report" || sectioned {
                item.insert("child".into(), json!(1));
            }
            items.push(item);
        }
        if entity == "DocType" && contents.dropped > 0 {
            let mut more = Item::new();
            more.insert("type".into(), json!("Link"));
            more.insert("link_type".into(), json!("DocType"));
            more.insert("link_to".into(), json!("DocType"));
            more.insert(
                "label".into(),
                translate(json!(format!("{} more not shown", contents.dropped))),
            );
            more.insert("icon".into(), json!("more-horizontal"));
            let filters = match module.filter(|m| !m.is_empty()) {
                Some(m) => json!(karat_core::json::py_json_dumps(&json!([[
                    "DocType", "module", "=", m
                ]]))),
                None => Json::Null,
            };
            more.insert("filters".into(), filters);
            items.push(more);
        }
    }
    items
}

/// `sidebar.py:own_page_icon(module, held)`: the icon of the workspace with the module's name.
pub fn own_page_icon(module: &str, contents: &Contents) -> Json {
    contents
        .rows("Workspace")
        .iter()
        .find(|r| r.name == module)
        .map_or(Json::Null, |r| r.icon.clone())
}

/// The base of one shell (`get_sidebar_bases`): a `Sidebar` document or a computed base (`build_computed_base`).
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarBase {
    /// The name of the `Sidebar` document; None for a computed base.
    pub name: Option<String>,
    pub module: String,
    pub title: Json,
    pub app: Json,
    pub header_icon: Json,
    /// Item rows in payload form (`as_payload_row`) or computed items (`generate_items`).
    pub rows: Vec<Item>,
    /// `base.computed`. A computed base without a document never gets this attribute (upstream bug, replicated: only
    /// a base whose rows are empty gets 1).
    pub computed: bool,
}

/// `sidebar.py:build_computed_base(module, held)`; `app` = `get_module_placement(module)`.
pub fn build_computed_base(module: &str, contents: &Contents, app: Option<String>) -> SidebarBase {
    let icon = own_page_icon(module, contents);
    let header_icon = if json_truthy(Some(&icon)) {
        icon
    } else {
        json!(DEFAULT_HEADER_ICON)
    };
    SidebarBase {
        name: None,
        module: module.to_owned(),
        title: json!(module),
        app: app.map_or(Json::Null, Json::String),
        header_icon,
        rows: generate_items(contents, Some(module)),
        computed: false,
    }
}

/// `sidebar.py:get_module_contents(modules)`: five queries (one per entity, `creation asc`), then
/// [`arrange_contents`] per module.
pub async fn get_module_contents(
    ctx: &mut Ctx,
    modules: &[String],
) -> FrappeResult<IndexMap<String, Contents>> {
    let mut contents: IndexMap<String, IndexMap<&'static str, Vec<ContentRow>>> = modules
        .iter()
        .map(|m| {
            (
                m.clone(),
                MODULE_CONTENT_ENTITIES
                    .iter()
                    .map(|e| (*e, Vec::new()))
                    .collect(),
            )
        })
        .collect();
    for entity in MODULE_CONTENT_ENTITIES {
        let mut filters = Map::new();
        filters.insert("module".into(), json!(["in", modules]));
        let mut fields = vec!["name", "module"];
        if entity == "DocType" {
            filters.insert("istable".into(), json!(0));
        }
        if entity == "Workspace" {
            filters.insert("public".into(), json!(1));
            fields.push("icon");
        }
        if entity == "Page" {
            fields.push("title");
        }
        let rows = get_all(
            ctx,
            entity,
            ExecuteArgs::new()
                .set("filters", Json::Object(filters))
                .set("fields", json!(fields))
                .set("order_by", json!("creation asc")),
        )
        .await?;
        for r in &rows {
            let Some(module) = text(r.get("module")) else {
                continue;
            };
            if let Some(bucket) = contents.get_mut(&module)
                && let Some(list) = bucket.get_mut(entity)
            {
                list.push(ContentRow {
                    name: text(r.get("name")).unwrap_or_default(),
                    title: r.get("title").map_or(Json::Null, Value::to_json),
                    icon: r.get("icon").map_or(Json::Null, Value::to_json),
                });
            }
        }
    }
    Ok(contents
        .into_iter()
        .map(|(m, held)| {
            let held = held
                .into_iter()
                .map(|(e, rows)| (e.to_owned(), rows))
                .collect();
            (m, arrange_contents(held))
        })
        .collect())
}

/// `sidebar.py:get_computed_bases(modules)` without the `sidebar_computed_base` cache (M4-D6).
pub async fn get_computed_bases(
    ctx: &mut Ctx,
    modules: &[String],
) -> FrappeResult<IndexMap<String, SidebarBase>> {
    let contents = get_module_contents(ctx, modules).await?;
    let mut out = IndexMap::new();
    for module in modules {
        let held = contents.get(module).cloned().unwrap_or_default();
        let app = module_placement(ctx, module).await?;
        out.insert(module.clone(), build_computed_base(module, &held, app));
    }
    Ok(out)
}

/// `sidebar.py:get_sidebar_items(sidebar_names)`: the `Sidebar Item` rows per sidebar (`idx asc`), in payload form.
/// A row without `item_type` (the patch has not reached it) gets `key = None`.
pub async fn get_sidebar_items(
    ctx: &mut Ctx,
    names: &[String],
) -> FrappeResult<IndexMap<String, Vec<Item>>> {
    let mut items: IndexMap<String, Vec<Item>> = IndexMap::new();
    if names.is_empty() {
        return Ok(items);
    }
    let rows = get_all(
        ctx,
        "Sidebar Item",
        ExecuteArgs::new()
            .set(
                "filters",
                json!({"parenttype": "Sidebar", "parent": ["in", names]}),
            )
            .set("fields", json!(SIDEBAR_ITEM_FIELDS))
            .set("order_by", json!("idx asc")),
    )
    .await?;
    for r in &rows {
        let mut item = row_json(r);
        if !json_truthy(item.get("item_type")) {
            item.insert("key".into(), Json::Null);
        }
        let parent = json_text(item.get("parent")).unwrap_or_default();
        items.entry(parent).or_default().push(as_payload_row(item));
    }
    Ok(items)
}

/// `sidebar.py:get_sidebar_bases(modules)`: the base of each shell under `modules`, keyed by shell identity (the
/// name of the document, or the module name for a computed base), ordered by module, then shell name.
pub async fn get_sidebar_bases(
    ctx: &mut Ctx,
    modules: &[String],
) -> FrappeResult<IndexMap<String, SidebarBase>> {
    let documents = get_all(
        ctx,
        "Sidebar",
        ExecuteArgs::new()
            .set(
                "filters",
                json!({"module": ["in", modules], "not_a_desk_shell": 0}),
            )
            .set(
                "fields",
                json!(["name", "module", "title", "app", "header_icon"]),
            )
            .set("order_by", json!("name asc")),
    )
    .await?;
    let names: Vec<String> = documents
        .iter()
        .filter_map(|d| text(d.get("name")))
        .collect();
    let mut items_by_sidebar = get_sidebar_items(ctx, &names).await?;
    let mut shells: IndexMap<String, Vec<SidebarBase>> = IndexMap::new();
    for d in &documents {
        let name = text(d.get("name")).unwrap_or_default();
        let module = text(d.get("module")).unwrap_or_default();
        let rows = items_by_sidebar.shift_remove(&name).unwrap_or_default();
        shells.entry(module.clone()).or_default().push(SidebarBase {
            name: Some(name),
            module,
            title: d.get("title").map_or(Json::Null, Value::to_json),
            app: d.get("app").map_or(Json::Null, Value::to_json),
            header_icon: d.get("header_icon").map_or(Json::Null, Value::to_json),
            rows,
            computed: false,
        });
    }

    let mut needs: Vec<String> = modules
        .iter()
        .filter(|m| !shells.contains_key(*m))
        .cloned()
        .collect();
    needs.extend(
        shells
            .values()
            .flatten()
            .filter(|b| b.rows.is_empty())
            .map(|b| b.module.clone()),
    );
    let computed = if needs.is_empty() {
        IndexMap::new()
    } else {
        // `sorted(set(needs_computing))`
        let set: std::collections::BTreeSet<String> = needs.into_iter().collect();
        let sorted: Vec<String> = set.into_iter().collect();
        get_computed_bases(ctx, &sorted).await?
    };

    let mut resolved: IndexMap<String, SidebarBase> = IndexMap::new();
    for module in modules {
        let bases = match shells.get(module) {
            Some(b) if !b.is_empty() => b.clone(),
            _ => computed.get(module).cloned().into_iter().collect(),
        };
        for mut base in bases {
            if base.rows.is_empty() {
                base.rows = computed
                    .get(module)
                    .map(|c| c.rows.clone())
                    .unwrap_or_default();
                base.computed = true;
            }
            let shell = base.name.clone().unwrap_or_else(|| module.clone());
            resolved.insert(shell, base);
        }
    }
    Ok(resolved)
}

// ---------------------------------------------------------------------------------------------------------------
// Context: modules, workspaces, onboarding, layers
// ---------------------------------------------------------------------------------------------------------------

/// The `code_only_modules` modules (`utils/modules.py:get_code_only_modules`, the combined hook keys of the
/// installed apps) and their heirs (`get_code_only_module_heirs`, the hook values without a filter, app order).
pub async fn code_only_module_heirs(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, Vec<String>>> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    Ok(hooks
        .dict("code_only_modules")
        .map(|m| {
            m.iter()
                .map(|(module, heirs)| {
                    let heirs = match heirs {
                        Json::Array(a) => a.iter().filter_map(|h| json_text(Some(h))).collect(),
                        Json::Null => Vec::new(),
                        other => json_text(Some(other)).into_iter().collect(),
                    };
                    (module.clone(), heirs)
                })
                .collect()
        })
        .unwrap_or_default())
}

/// `sidebar.py:get_navigable_modules()`: `Module Def` in name order, without the modules that the user has blocked
/// (`get_visible_modules`) and without code-only modules; `Private` is kept in its place.
pub async fn get_navigable_modules(ctx: &mut Ctx, nav: &NavCtx) -> FrappeResult<Vec<String>> {
    let code_only: HashSet<String> = code_only_module_heirs(ctx).await?.into_keys().collect();
    // `pluck="name"` = `fields=["name"]` (same SQL); `run_list` for internal callers returns dict rows.
    let modules: Vec<String> = get_all(
        ctx,
        "Module Def",
        ExecuteArgs::new()
            .set("fields", json!(["name"]))
            .set("order_by", json!("name asc")),
    )
    .await?
    .iter()
    .filter_map(|r| text(r.get("name")))
    .collect();
    let blocked: HashSet<String> = super::blocked_modules(ctx, &nav.user)
        .await?
        .into_iter()
        .collect();
    let mut navigable: Vec<String> = modules
        .iter()
        .filter(|m| !blocked.contains(*m) && !code_only.contains(*m))
        .cloned()
        .collect();
    if modules.iter().any(|m| m == PRIVATE_MODULE) && !navigable.iter().any(|m| m == PRIVATE_MODULE)
    {
        navigable.push(PRIVATE_MODULE.to_owned());
        navigable.sort();
    }
    Ok(navigable)
}

/// `sidebar.py:get_module_workspaces()`: workspaces with a `module` that are in `get_workspaces()["pages"]`, per
/// module, order `sequence_id asc, creation asc`.
pub async fn get_module_workspaces(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
) -> FrappeResult<IndexMap<String, Vec<String>>> {
    let allowed: HashSet<String> = nav
        .workspaces(ctx)
        .await?
        .names()
        .map(str::to_owned)
        .collect();
    let rows = get_all(
        ctx,
        "Workspace",
        ExecuteArgs::new()
            .set("filters", json!({"module": ["is", "set"]}))
            .set("fields", json!(["name", "module"]))
            .set("order_by", json!("sequence_id asc, creation asc")),
    )
    .await?;
    let mut out: IndexMap<String, Vec<String>> = IndexMap::new();
    for r in &rows {
        let (Some(name), Some(module)) = (text(r.get("name")), text(r.get("module"))) else {
            continue;
        };
        if allowed.contains(&name) {
            out.entry(module).or_default().push(name);
        }
    }
    Ok(out)
}

/// `sidebar.py:get_private_workspaces(user)`: the private workspaces of `user` from `get_workspaces()["pages"]`,
/// per module, in item row form (`Link`/`Workspace`). Only type `Workspace` (or an empty type).
pub async fn get_private_workspaces(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    user: &str,
) -> FrappeResult<IndexMap<String, Vec<Item>>> {
    let workspaces = nav.workspaces(ctx).await?;
    let mut rows: IndexMap<String, Vec<Item>> = IndexMap::new();
    for page in &workspaces.pages {
        if json_truthy(page.get("public")) || !json_truthy(page.get("module")) {
            continue;
        }
        if page.get("for_user").and_then(Json::as_str) != Some(user) {
            continue;
        }
        let ty = page.get("type");
        if json_truthy(ty) && ty.and_then(Json::as_str) != Some("Workspace") {
            continue;
        }
        let module = json_text(page.get("module")).unwrap_or_default();
        let mut item = Item::new();
        item.insert("type".into(), json!("Link"));
        item.insert("link_type".into(), json!("Workspace"));
        item.insert("link_to".into(), get(page, "name"));
        item.insert("label".into(), get(page, "title"));
        item.insert("icon".into(), get(page, "icon"));
        rows.entry(module).or_default().push(item);
    }
    Ok(rows)
}

/// `module_onboarding.py:get_permitted_onboardings()`: the onboarding per module that the user may see (the one
/// that was created first), through `Onboarding Permission` or the implicit System Manager role.
pub async fn get_permitted_onboardings(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
) -> FrappeResult<IndexMap<String, String>> {
    let onboardings = get_all(
        ctx,
        "Module Onboarding",
        ExecuteArgs::new()
            .set("fields", json!(["name", "module"]))
            .set("order_by", json!("creation asc")),
    )
    .await?;
    if onboardings.is_empty() {
        return Ok(IndexMap::new());
    }
    let roles: HashSet<String> = nav.roles(ctx).await?.iter().cloned().collect();
    let names: Vec<String> = onboardings
        .iter()
        .filter_map(|o| text(o.get("name")))
        .collect();
    let perms = get_all(
        ctx,
        "Onboarding Permission",
        ExecuteArgs::new()
            .set(
                "filters",
                json!({"parenttype": "Module Onboarding", "parent": ["in", names]}),
            )
            .set("fields", json!(["parent", "role"])),
    )
    .await?;
    let mut allowed: IndexMap<String, HashSet<String>> = IndexMap::new();
    for p in &perms {
        if let (Some(parent), Some(role)) = (text(p.get("parent")), text(p.get("role"))) {
            allowed.entry(parent).or_default().insert(role);
        }
    }
    let mut permitted: IndexMap<String, String> = IndexMap::new();
    for o in &onboardings {
        let Some(module) = text(o.get("module")).filter(|m| !m.is_empty()) else {
            continue;
        };
        if permitted.contains_key(&module) {
            continue;
        }
        let name = text(o.get("name")).unwrap_or_default();
        let ok = roles.contains(ONBOARDING_IMPLICIT_ROLE)
            || allowed
                .get(&name)
                .is_some_and(|set| set.iter().any(|r| roles.contains(r)));
        if ok {
            permitted.insert(module, name);
        }
    }
    Ok(permitted)
}

/// The addresses of the Custom Sidebar layers per shell (`custom_sidebar/address.py:get_layers_for(user, modules,
/// shells)` without `get_cached_doc`): the names of the site layer document, then the user's, per shell. A layer
/// that belongs to the shell itself wins over an old layer keyed by module.
pub async fn layer_names_for(
    ctx: &mut Ctx,
    user: &str,
    modules: &[String],
    shells: &IndexMap<String, String>,
) -> FrappeResult<IndexMap<String, Vec<String>>> {
    const SITE_LAYER: &str = "";
    if shells.is_empty() {
        return Ok(IndexMap::new());
    }
    let shell_names: Vec<&String> = shells.keys().collect();
    let rows = get_all(
        ctx,
        "Custom Sidebar",
        ExecuteArgs::new()
            .set("filters", json!({"user": ["in", [SITE_LAYER, user]]}))
            .set(
                "or_filters",
                json!({"module": ["in", modules], "sidebar": ["in", shell_names]}),
            )
            .set("fields", json!(["name", "module", "user", "sidebar"])),
    )
    .await?;
    let mut own: IndexMap<(String, String), String> = IndexMap::new();
    let mut by_module: IndexMap<(String, String), String> = IndexMap::new();
    for r in &rows {
        let name = text(r.get("name")).unwrap_or_default();
        let level = text(r.get("user")).unwrap_or_default();
        match text(r.get("sidebar")).filter(|s| !s.is_empty()) {
            Some(sidebar) => {
                own.insert((sidebar, level), name);
            }
            None => {
                let module = text(r.get("module")).unwrap_or_default();
                by_module.insert((module, level), name);
            }
        }
    }
    let levels: Vec<&str> = if user == SITE_LAYER {
        vec![SITE_LAYER]
    } else {
        vec![SITE_LAYER, user]
    };
    let mut layers: IndexMap<String, Vec<String>> = IndexMap::new();
    for (shell, module) in shells {
        for level in &levels {
            let found = own
                .get(&(shell.clone(), (*level).to_owned()))
                .or_else(|| by_module.get(&(module.clone(), (*level).to_owned())));
            if let Some(name) = found {
                layers.entry(shell.clone()).or_default().push(name.clone());
            }
        }
    }
    Ok(layers)
}

/// One `Sidebar Item Type` (`sidebar_item_type.py:load_item_types`).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemType {
    pub name: String,
    pub module: Option<String>,
    pub target_doctype: Option<String>,
    pub permission_rule: Option<String>,
    pub addable: bool,
}

/// `sidebar_item_type.py:load_item_types()` (without the `sidebar_item_types` cache, M4-D6).
pub async fn load_item_types(ctx: &mut Ctx) -> FrappeResult<IndexMap<String, ItemType>> {
    let rows = get_all(
        ctx,
        "Sidebar Item Type",
        ExecuteArgs::new()
            .set(
                "fields",
                json!([
                    "name",
                    "module",
                    "target_doctype",
                    "permission_rule",
                    "addable"
                ]),
            )
            .set("order_by", json!("name asc")),
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let name = text(r.get("name"))?;
            Some((
                name.clone(),
                ItemType {
                    name,
                    module: text(r.get("module")),
                    target_doctype: text(r.get("target_doctype")).filter(|s| !s.is_empty()),
                    permission_rule: text(r.get("permission_rule")),
                    addable: karat_core::meta::value_truthy(r.get("addable")),
                },
            ))
        })
        .collect())
}

/// `sidebar.py:SidebarContext`: everything the resolution reads, fetched once for one set of modules and one user.
#[derive(Debug, Clone)]
pub struct SidebarContext {
    pub user: String,
    /// The base per shell, ordered by module, then shell name.
    pub bases: IndexMap<String, SidebarBase>,
    /// Workspaces per module (`get_module_workspaces`).
    pub workspaces: IndexMap<String, Vec<String>>,
    /// The user's private workspaces per module (`get_private_workspaces`).
    pub private_rows: IndexMap<String, Vec<Item>>,
    /// Onboarding per module (`get_permitted_onboardings`).
    pub onboardings: IndexMap<String, String>,
    /// The site's `Sidebar Item Type` records (`ItemVisibility.types`).
    pub item_types: Arc<IndexMap<String, ItemType>>,
    /// Custom Sidebar layers per shell, site then user (`address.py:get_layers_for`).
    pub layers: IndexMap<String, Vec<Arc<SidebarLayer>>>,
}

impl SidebarContext {
    /// `SidebarContext.for_modules(modules, user)` for the session user `nav.user`.
    pub async fn for_modules(
        ctx: &mut Ctx,
        nav: &mut NavCtx,
        modules: &[String],
    ) -> FrappeResult<Self> {
        let user = nav.user.clone();
        let bases = get_sidebar_bases(ctx, modules).await?;
        let workspaces = get_module_workspaces(ctx, nav).await?;
        let private_rows = get_private_workspaces(ctx, nav, &user).await?;
        let onboardings = get_permitted_onboardings(ctx, nav).await?;
        let shells: IndexMap<String, String> = bases
            .iter()
            .map(|(s, b)| (s.clone(), b.module.clone()))
            .collect();
        let layers = get_layers_for(ctx, &user, modules, &shells).await?;
        let item_types = Arc::new(load_item_types(ctx).await?);
        Ok(Self {
            user,
            bases,
            workspaces,
            private_rows,
            onboardings,
            item_types,
            layers,
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Item visibility and filter
// ---------------------------------------------------------------------------------------------------------------

/// `desk/utils.py:is_item_allowed(name, item_type, ctx)` for a name that can be None (`row.get("link_to")`).
async fn item_allowed(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    name: &Json,
    kind: &str,
) -> FrappeResult<bool> {
    match name {
        Json::String(s) => nav.is_item_allowed(ctx, s, kind).await,
        // `None in ...` is always False; Administrator passes for kinds other than workspace; help/url always pass.
        _ => {
            let kind = kind.to_lowercase();
            if kind == "workspace" {
                return Ok(false);
            }
            Ok(nav.is_administrator() || kind == "help" || kind == "url")
        }
    }
}

/// `visibility.py:sections_holding_something(rows, verdicts)`: Section Breaks with the rule Derived From Children
/// that have at least one visible member (`child`). The Desk sidebar is flat: a `child` row belongs to the nearest
/// section above it.
pub fn sections_holding_something(rows: &[Item], verdicts: &[Option<bool>]) -> HashSet<usize> {
    let mut holding = HashSet::new();
    let mut section: Option<usize> = None;
    for (index, row) in rows.iter().enumerate() {
        if payload_columns(row).0.as_str() == Some("Section Break") {
            section = Some(index);
        } else if json_truthy(row.get("child"))
            && let Some(s) = section
            && verdicts.get(index).copied().flatten() == Some(true)
        {
            holding.insert(s);
        }
    }
    holding
        .into_iter()
        .filter(|i| verdicts.get(*i).copied().flatten().is_none())
        .collect()
}

/// `visibility.py:ItemVisibility(perm_ctx).visible(rows)`: the indexes of the rows that the user may see, according
/// to the rule of each item type.
pub async fn visible(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    rows: &[Item],
) -> FrappeResult<Vec<bool>> {
    let mut verdicts: Vec<Option<bool>> = Vec::with_capacity(rows.len());
    for row in rows {
        let (item_type, link_doctype) = item_type_columns(row);
        let known = item_type.as_str().and_then(|t| types.get(t));
        let rule = known.and_then(|t| t.permission_rule.as_deref());
        let verdict = match rule {
            Some(CUSTOM) => {
                // STUB S-BOOT-28: the `Custom` rule calls the app's Python `can_see`
                // (`visibility.py:ItemVisibility.ask_the_type`); app code through the SDK (M6 `SPEC.md:383`, D-12).
                return Err(ctx.not_implemented(format!(
                    "{D4_CUSTOM_RULE}: {}",
                    item_type.as_str().unwrap_or_default()
                )));
            }
            Some(DERIVED_FROM_CHILDREN) => None,
            _ => Some(decide(ctx, nav, rule, known, &link_doctype, row).await?),
        };
        verdicts.push(verdict);
    }
    let holding = sections_holding_something(rows, &verdicts);
    Ok(verdicts
        .iter()
        .enumerate()
        .map(|(i, v)| *v == Some(true) || holding.contains(&i))
        .collect())
}

/// `ItemVisibility.decide(rule, item_type, link_doctype, row)`.
async fn decide(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    rule: Option<&str>,
    known: Option<&ItemType>,
    link_doctype: &Json,
    row: &Item,
) -> FrappeResult<bool> {
    if rule == Some(ALWAYS_VISIBLE) {
        return Ok(true);
    }
    // `self.types[item_type].target_doctype if rule else None`
    let target = if rule.is_some_and(|r| !r.is_empty()) {
        known.and_then(|t| t.target_doctype.clone())
    } else {
        None
    };
    if rule == Some(READABLE_DOCTYPE) {
        let doctype = if target.as_deref() == Some("DocType") {
            get(row, "link_to")
        } else {
            link_doctype.clone()
        };
        return item_allowed(ctx, nav, &doctype, "DocType").await;
    }
    if rule == Some(PERMITTED_PAGE) {
        // `kind = link_doctype or target`
        let kind = if json_truthy(Some(link_doctype)) {
            json_text(Some(link_doctype))
        } else {
            target
        };
        let Some(kind) = kind.filter(|k| !k.is_empty()) else {
            return Ok(false);
        };
        return item_allowed(ctx, nav, &get(row, "link_to"), &kind).await;
    }
    // An empty or unknown rule: only Administrator.
    Ok(nav.is_administrator())
}

/// `sidebar.py:attach_report(entry, link_type, link_to)`: the `report` block for a Report row that exists and is
/// not disabled.
pub async fn attach_report(
    ctx: &mut Ctx,
    entry: &mut Item,
    link_type: &Json,
    link_to: &Json,
) -> FrappeResult<()> {
    if link_type.as_str() != Some("Report") || !json_truthy(Some(link_to)) {
        return Ok(());
    }
    let Some(name) = json_text(Some(link_to)) else {
        return Ok(());
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `report_type`, `ref_doctype`, `disabled` FROM `tabReport` WHERE `name` = ? LIMIT 1",
        &[Value::from(name.as_str())],
    )
    .await?;
    if let Some(r) = rows.first()
        && !karat_core::meta::value_truthy(r.get("disabled"))
    {
        let mut report = Map::new();
        report.insert(
            "report_type".into(),
            r.get("report_type").map_or(Json::Null, Value::to_json),
        );
        report.insert(
            "ref_doctype".into(),
            r.get("ref_doctype").map_or(Json::Null, Value::to_json),
        );
        entry.insert("report".into(), Json::Object(report));
    }
    Ok(())
}

/// `sidebar.py:filter_sidebar_items(items, perm_ctx, check_permission, keep_unseen)`: item rows become boot payload
/// entries, without duplicates (identity [`item_key`], the first wins) and without those that the user may not see.
pub async fn filter_sidebar_items(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    items: &[Item],
    check_permission: bool,
    keep_unseen: bool,
) -> FrappeResult<Vec<Item>> {
    let mut unique: IndexMap<String, &Item> = IndexMap::new();
    for item in items {
        unique.entry(item_key(item)).or_insert(item);
    }
    let rows: Vec<Item> = unique.values().map(|i| (*i).clone()).collect();
    let shown = if check_permission {
        Some(visible(ctx, nav, types, &rows).await?)
    } else {
        None
    };
    let mut filtered = Vec::new();
    for (index, (key, item)) in unique.iter().enumerate() {
        let unseen = shown
            .as_ref()
            .is_some_and(|s| !s.get(index).copied().unwrap_or(false));
        if unseen && !keep_unseen {
            continue;
        }
        let (type_, link_type) = payload_columns(item);
        let link_to = get(item, "link_to");
        let mut entry = Item::new();
        entry.insert("key".into(), json!(key));
        entry.insert("label".into(), translate(get(item, "label")));
        entry.insert("link_to".into(), link_to.clone());
        entry.insert("link_type".into(), link_type.clone());
        entry.insert("type".into(), type_);
        for field in [
            "icon",
            "child",
            "collapsible",
            "indent",
            "keep_closed",
            "url",
            "show_arrow",
            "filters",
            "route",
            "route_options",
        ] {
            entry.insert(field.into(), get(item, field));
        }
        entry.insert("tab".into(), get(item, "navigate_to_tab"));
        entry.insert("open_in_new_tab".into(), get(item, "open_in_new_tab"));
        entry.insert("is_default_module".into(), get(item, "is_default_module"));
        if json_truthy(item.get("hidden")) {
            entry.insert("hidden".into(), json!(1));
        }
        if unseen {
            entry.insert("unseen".into(), json!(1));
        } else {
            attach_report(ctx, &mut entry, &link_type, &link_to).await?;
        }
        filtered.push(entry);
    }
    Ok(filtered)
}

/// `sidebar.py:append_derived_items(items, rows, perm_ctx, hidden)`: adds the `rows` (private workspaces) that are
/// not there yet and not hidden, marked `derived: 1`.
pub async fn append_derived_items(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    types: &IndexMap<String, ItemType>,
    mut items: Vec<Item>,
    rows: &[Item],
    hidden: &HashSet<String>,
) -> FrappeResult<Vec<Item>> {
    if rows.is_empty() {
        return Ok(items);
    }
    let mut seen: HashSet<String> = items
        .iter()
        .filter_map(|i| json_text(i.get("key")))
        .collect();
    seen.extend(hidden.iter().cloned());
    for mut entry in filter_sidebar_items(ctx, nav, types, rows, true, false).await? {
        let key = json_text(entry.get("key")).unwrap_or_default();
        if !seen.insert(key) {
            continue;
        }
        entry.insert("derived".into(), json!(1));
        items.push(entry);
    }
    Ok(items)
}

// ---------------------------------------------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------------------------------------------

/// `sidebar.py:ResolvedSidebar`: the sidebar of one module for one user.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSidebar {
    pub name: String,
    pub module: String,
    pub label: Json,
    pub app: Json,
    pub header_icon: Json,
    pub module_onboarding: Option<String>,
    pub customized: bool,
    pub computed: bool,
    pub workspaces: Vec<String>,
    pub items: Vec<Item>,
}

impl ResolvedSidebar {
    /// `ResolvedSidebar.as_boot_entry()`: the form of `bootinfo.module_sidebars[shell]`.
    pub fn as_boot_entry(&self) -> Json {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("module".into(), json!(self.module));
        m.insert("label".into(), self.label.clone());
        m.insert("app".into(), self.app.clone());
        m.insert("header_icon".into(), self.header_icon.clone());
        m.insert(
            "module_onboarding".into(),
            self.module_onboarding
                .clone()
                .map_or(Json::Null, Json::String),
        );
        m.insert("customized".into(), json!(i32::from(self.customized)));
        m.insert("computed".into(), json!(i32::from(self.computed)));
        m.insert("workspaces".into(), json!(self.workspaces));
        m.insert(
            "items".into(),
            Json::Array(self.items.iter().cloned().map(Json::Object).collect()),
        );
        Json::Object(m)
    }
}

/// `base.app or get_module_placement(base.module)`.
async fn base_app(ctx: &mut Ctx, base: &SidebarBase) -> FrappeResult<Json> {
    if json_truthy(Some(&base.app)) {
        return Ok(base.app.clone());
    }
    Ok(module_placement(ctx, &base.module)
        .await?
        .map_or(Json::Null, Json::String))
}

/// `base.title or shell`.
fn base_label(base: &SidebarBase, shell: &str) -> Json {
    if json_truthy(Some(&base.title)) {
        base.title.clone()
    } else {
        json!(shell)
    }
}

/// `sidebar.py:resolve_sidebar(shell, user, context)`: permission filter, layers (`merged_for_viewer`, then
/// `allowed_added_item`), private workspaces (`append_derived_items`, except those that the layers hide), then the
/// label and icon of the last layer that sets them.
///
/// None if the shell has no items other than Section Break/Spacer after the filter.
pub async fn resolve_sidebar(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    context: &SidebarContext,
    shell: &str,
) -> FrappeResult<Option<ResolvedSidebar>> {
    if context.user != nav.user {
        return Err(FrappeError::internal(format!(
            "sidebar context is {}'s, and cannot answer for {}",
            context.user, nav.user
        )));
    }
    let Some(base) = context.bases.get(shell) else {
        return Err(FrappeError::internal(format!("KeyError: {shell:?}")));
    };
    if base.module == PRIVATE_MODULE {
        return resolve_private_sidebar(ctx, nav, context, shell, base)
            .await
            .map(Some);
    }
    let types = Arc::clone(&context.item_types);
    let layers = context
        .layers
        .get(shell)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let (filtered, hidden) = if layers.is_empty() {
        let filtered: Vec<Item> = filter_sidebar_items(ctx, nav, &types, &base.rows, true, false)
            .await?
            .into_iter()
            .filter(|i| !json_truthy(i.get("hidden")))
            .collect();
        (filtered, HashSet::new())
    } else {
        let (merged, hidden) = merged_for_viewer(ctx, nav, &types, &base.rows, layers).await?;
        let mut allowed = Vec::with_capacity(merged.len());
        for item in merged {
            if allowed_added_item(ctx, nav, &types, &item).await? {
                allowed.push(item);
            }
        }
        (allowed, hidden)
    };
    let private = context
        .private_rows
        .get(&base.module)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let filtered = append_derived_items(ctx, nav, &types, filtered, private, &hidden).await?;
    let navigable = filtered.iter().any(|row| {
        !matches!(
            row.get("type").and_then(Json::as_str),
            Some("Section Break" | "Spacer")
        )
    });
    if !navigable {
        return Ok(None);
    }
    let (label, header_icon) =
        layer_label_icon(base_label(base, shell), base.header_icon.clone(), layers);
    Ok(Some(ResolvedSidebar {
        name: shell.to_owned(),
        module: base.module.clone(),
        label: translate(label),
        app: base_app(ctx, base).await?,
        header_icon,
        module_onboarding: context.onboardings.get(&base.module).cloned(),
        customized: !layers.is_empty(),
        computed: base.computed,
        workspaces: context
            .workspaces
            .get(&base.module)
            .cloned()
            .unwrap_or_default(),
        items: filtered,
    }))
}

/// `sidebar.py:resolve_private_sidebar(shell, user, context, base)`: all private workspaces of the user (whatever
/// their module), only the user's own layers (`merged_arrangement([], layers)`), never dropped, icon `user`.
/// The base rows are dropped.
pub async fn resolve_private_sidebar(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    context: &SidebarContext,
    shell: &str,
    base: &SidebarBase,
) -> FrappeResult<ResolvedSidebar> {
    let types = Arc::clone(&context.item_types);
    let layers: Vec<Arc<SidebarLayer>> = context
        .layers
        .get(shell)
        .map(|ls| {
            ls.iter()
                .filter(|l| l.user == context.user)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut items = Vec::new();
    if !layers.is_empty() {
        let (merged, _hidden) = merged_arrangement(ctx, &[], &layers).await?;
        for item in merged {
            if allowed_added_item(ctx, nav, &types, &item).await? {
                items.push(item);
            }
        }
    }
    let all: Vec<Item> = context.private_rows.values().flatten().cloned().collect();
    let items = append_derived_items(ctx, nav, &types, items, &all, &HashSet::new()).await?;
    let (label, header_icon) =
        layer_label_icon(base_label(base, shell), json!(PRIVATE_HEADER_ICON), &layers);
    Ok(ResolvedSidebar {
        name: shell.to_owned(),
        module: base.module.clone(),
        label: translate(label),
        app: base_app(ctx, base).await?,
        header_icon,
        module_onboarding: context.onboardings.get(&base.module).cloned(),
        customized: !layers.is_empty(),
        computed: base.computed,
        workspaces: context
            .private_rows
            .get(PRIVATE_MODULE)
            .map(|rows| {
                rows.iter()
                    .filter_map(|r| json_text(r.get("link_to")))
                    .collect()
            })
            .unwrap_or_default(),
        items,
    })
}

/// The header label and icon after the layers: a later layer that sets them wins.
fn layer_label_icon(label: Json, header_icon: Json, layers: &[Arc<SidebarLayer>]) -> (Json, Json) {
    let (mut label, mut header_icon) = (label, header_icon);
    for layer in layers {
        if json_truthy(Some(&layer.label)) {
            label = layer.label.clone();
        }
        if json_truthy(Some(&layer.header_icon)) {
            header_icon = layer.header_icon.clone();
        }
    }
    (label, header_icon)
}

/// `boot.py:get_module_sidebars()`: `bootinfo.module_sidebars` for the session user, keyed by shell identity.
pub async fn get_module_sidebars(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
) -> FrappeResult<Map<String, Json>> {
    let modules = get_navigable_modules(ctx, nav).await?;
    let mut payload = Map::new();
    if modules.is_empty() {
        return Ok(payload);
    }
    let context = SidebarContext::for_modules(ctx, nav, &modules).await?;
    let shells: Vec<String> = context.bases.keys().cloned().collect();
    for shell in shells {
        if let Some(resolved) = resolve_sidebar(ctx, nav, &context, &shell).await? {
            payload.insert(shell, resolved.as_boot_entry());
        }
    }
    Ok(payload)
}

/// `boot.py:build_entity_module_map(module_sidebars)` over the app install index (`frappe.get_installed_apps()`):
/// entity of an item with `is_default_module` -> the winning shell (the last installed app, then the smallest shell
/// name).
pub fn entity_module(
    module_sidebars: &Map<String, Json>,
    installed_apps: &[String],
) -> Map<String, Json> {
    let install_index: IndexMap<&str, i64> = installed_apps
        .iter()
        .enumerate()
        .map(|(i, a)| (a.as_str(), i64::try_from(i).unwrap_or(i64::MAX)))
        .collect();
    let mut claims: IndexMap<String, Vec<(i64, String)>> = IndexMap::new();
    for (shell, sidebar) in module_sidebars {
        let idx = sidebar
            .get("app")
            .and_then(Json::as_str)
            .and_then(|a| install_index.get(a).copied())
            .unwrap_or(-1);
        for item in sidebar
            .get("items")
            .and_then(Json::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            if json_truthy(item.get("link_to"))
                && json_truthy(item.get("is_default_module"))
                && let Some(entity) = json_text(item.get("link_to"))
            {
                claims.entry(entity).or_default().push((idx, shell.clone()));
            }
        }
    }
    claims
        .into_iter()
        .filter_map(|(entity, cs)| {
            // `min(claims, key=lambda claim: (-claim[0], claim[1]))`: the first among equals.
            let mut best: Option<&(i64, String)> = None;
            for c in &cs {
                if best.is_none_or(|b| (-c.0, &c.1) < (-b.0, &b.1)) {
                    best = Some(c);
                }
            }
            best.map(|b| (entity, Json::String(b.1.clone())))
        })
        .collect()
}

/// `boot.py:build_entity_module_map(module_sidebars)` for the apps installed on the site.
pub async fn build_entity_module_map(
    ctx: &mut Ctx,
    module_sidebars: &Map<String, Json>,
) -> FrappeResult<Map<String, Json>> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    Ok(entity_module(module_sidebars, &installed))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn rows(names: &[&str]) -> Vec<ContentRow> {
        names.iter().map(|n| ContentRow::new(*n)).collect()
    }

    fn held(
        ws: &[&str],
        dash: &[&str],
        dt: &[&str],
        rep: &[&str],
        pages: &[(&str, &str)],
    ) -> Vec<(String, Vec<ContentRow>)> {
        vec![
            (
                "Workspace".into(),
                ws.iter()
                    .map(|n| ContentRow {
                        name: (*n).into(),
                        title: Json::Null,
                        icon: json!(format!("ikon-{n}")),
                    })
                    .collect(),
            ),
            ("Dashboard".into(), rows(dash)),
            ("DocType".into(), rows(dt)),
            ("Report".into(), rows(rep)),
            (
                "Page".into(),
                pages
                    .iter()
                    .map(|(n, t)| ContentRow {
                        name: (*n).into(),
                        title: json!(t),
                        icon: Json::Null,
                    })
                    .collect(),
            ),
        ]
    }

    fn order(c: &Contents) -> Vec<&str> {
        c.held.iter().map(|(e, _)| e.as_str()).collect()
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| i["label"].as_str().unwrap_or("<None>").to_owned())
            .collect()
    }

    #[test]
    fn arrange_order_and_cut() {
        // With a workspace: MODULE_CONTENT_ENTITIES order.
        let c = arrange_contents(held(&["M"], &[], &["A"], &[], &[]));
        assert_eq!(
            order(&c),
            ["Workspace", "Dashboard", "DocType", "Report", "Page"]
        );
        assert_eq!(c.dropped, 0);
        // Without a workspace: DocType first.
        let c = arrange_contents(held(&[], &[], &["A"], &[], &[]));
        assert_eq!(
            order(&c),
            ["DocType", "Workspace", "Dashboard", "Report", "Page"]
        );
        // 16 DocTypes: 15 are shown, one is dropped; exactly 15: none is dropped.
        let names16: Vec<String> = (0..16).map(|i| format!("D{i:02}")).collect();
        let n16: Vec<&str> = names16.iter().map(String::as_str).collect();
        let c = arrange_contents(held(&[], &[], &n16, &[], &[]));
        assert_eq!((c.rows("DocType").len(), c.dropped), (15, 1));
        let c = arrange_contents(held(&[], &[], &n16[..15], &[], &[]));
        assert_eq!((c.rows("DocType").len(), c.dropped), (15, 0));
    }

    #[test]
    fn generate_items_cases() {
        // 0/1/2 Pages, Reports always with a section, a single Dashboard without a section, the Home label, the
        // settings icon, overflow.
        let names17: Vec<String> = (0..17).map(|i| format!("KT {i:02}")).collect();
        let mut dts: Vec<&str> = vec!["KT Settings"];
        dts.extend(names17.iter().map(String::as_str));
        let c = arrange_contents(held(
            &["Karat", "Lain"],
            &["Dash"],
            &dts,
            &["R1"],
            &[("p1", "Halaman 1"), ("p2", "Halaman 2")],
        ));
        let items = generate_items(&c, Some("Karat"));
        let l = labels(&items);
        assert_eq!(&l[..4], ["Home", "Lain", "Dash", "KT Settings"]);
        // The icon of a workspace item is always "wallpaper" (the workspace icon is only for the header).
        assert_eq!(items[0]["icon"], json!("wallpaper"));
        assert_eq!(items[3]["icon"], json!("settings"));
        assert!(
            items[2].get("child").is_none(),
            "a single dashboard without a section"
        );
        // 15 DocTypes, then "3 more not shown" with json.dumps filters (separator ", ").
        let more = &items[3 + 15];
        assert_eq!(more["label"], json!("3 more not shown"));
        assert_eq!(more["link_to"], json!("DocType"));
        assert_eq!(more["icon"], json!("more-horizontal"));
        assert_eq!(
            more["filters"],
            json!("[[\"DocType\", \"module\", \"=\", \"Karat\"]]")
        );
        let rest = &l[3 + 15..];
        assert_eq!(
            rest,
            [
                "3 more not shown",
                "Reports",
                "R1",
                "Pages",
                "Halaman 1",
                "Halaman 2"
            ]
        );
        let reports = &items[3 + 15 + 1];
        assert_eq!(
            Json::Object(reports.clone()),
            json!({"type": "Section Break", "label": "Reports", "indent": 1, "collapsible": 1})
        );
        let r1 = &items[3 + 15 + 2];
        assert_eq!(
            Json::Object(r1.clone()),
            json!({"type": "Link", "link_type": "Report", "link_to": "R1", "label": "R1", "icon": "table", "child": 1})
        );
        let p1 = &items[3 + 15 + 4];
        assert_eq!(
            (p1["icon"].clone(), p1["child"].clone(), p1["label"].clone()),
            (json!("panel-top"), json!(1), json!("Halaman 1"))
        );
        // One Page without a section and without child; without a module: no Home label, filters None.
        let c = arrange_contents(held(
            &[],
            &[],
            &names17.iter().map(String::as_str).collect::<Vec<_>>(),
            &[],
            &[("p", "P")],
        ));
        let items = generate_items(&c, None);
        assert_eq!(items[0]["link_type"], json!("DocType"));
        assert_eq!(items[15]["filters"], Json::Null);
        assert_eq!(items[15]["label"], json!("2 more not shown"));
        let last = items.last().unwrap();
        assert_eq!(last["link_type"], json!("Page"));
        assert!(last.get("child").is_none());
        // A module without contents: no items.
        assert!(
            generate_items(&arrange_contents(held(&[], &[], &[], &[], &[])), Some("X")).is_empty()
        );
    }

    #[test]
    fn computed_base_header_icon() {
        let c = arrange_contents(held(&["Karat", "Lain"], &[], &[], &[], &[]));
        let b = build_computed_base("Karat", &c, Some("karat_fixtures".into()));
        assert_eq!(b.header_icon, json!("ikon-Karat"));
        assert_eq!(
            (b.name.clone(), b.title.clone(), b.app.clone(), b.computed),
            (None, json!("Karat"), json!("karat_fixtures"), false)
        );
        // No workspace with the module's name: "hammer".
        let b = build_computed_base("Tanpa", &c, None);
        assert_eq!((b.header_icon, b.app), (json!("hammer"), Json::Null));
        // Empty workspace icon: still "hammer".
        let mut c = c;
        c.held[0].1[0].icon = json!("");
        assert_eq!(
            build_computed_base("Karat", &c, None).header_icon,
            json!("hammer")
        );
    }

    fn item(v: Json) -> Item {
        match v {
            Json::Object(m) => m,
            _ => panic!(),
        }
    }

    #[test]
    fn section_has_something() {
        let rows = vec![
            item(json!({"type": "Section Break", "label": "A"})),
            item(json!({"type": "Link", "link_to": "x", "child": 1})),
            item(json!({"type": "Section Break", "label": "B"})),
            item(json!({"type": "Link", "link_to": "y", "child": 1})),
            item(json!({"type": "Link", "link_to": "z", "child": 0})),
            item(json!({"type": "Section Break", "label": "C"})),
            item(json!({"type": "Link", "link_to": "w", "child": 1})),
        ];
        // A and C are Derived From Children (None), B is Always Visible; x is visible, y is not, z is visible but not a
        // child, w is visible.
        let verdicts = [
            None,
            Some(true),
            Some(true),
            Some(false),
            Some(true),
            None,
            Some(true),
        ];
        let h = sections_holding_something(&rows, &verdicts);
        let mut h: Vec<usize> = h.into_iter().collect();
        h.sort_unstable();
        assert_eq!(h, [0, 5]);
        // A section without a visible child does not count.
        let verdicts = [
            None,
            Some(false),
            None,
            Some(false),
            Some(true),
            None,
            Some(false),
        ];
        assert!(sections_holding_something(&rows, &verdicts).is_empty());
    }

    #[test]
    fn entity_module_claims() {
        let ms = item(json!({
            "A": {"app": "frappe", "items": [{"link_to": "X", "is_default_module": 1}, {"link_to": "Y", "is_default_module": 0}]},
            "C": {"app": "hrms", "items": [{"link_to": "X", "is_default_module": 1}, {"link_to": "Z", "is_default_module": 1}]},
            "B": {"app": "hrms", "items": [{"link_to": "Z", "is_default_module": 1}]},
            "D": {"app": "tidak_terpasang", "items": [{"link_to": "W", "is_default_module": 1}]},
            "E": {"app": null, "items": [{"link_to": "W", "is_default_module": 1}, {"link_to": null, "is_default_module": 1}]}
        }));
        let em = entity_module(&ms, &["frappe".into(), "erpnext".into(), "hrms".into()]);
        // X: hrms (installed later) wins; Z: same app, smallest shell name; W: -1 and -1, smallest name.
        assert_eq!(Json::Object(em), json!({"X": "C", "Z": "B", "W": "D"}));
        assert!(entity_module(&Map::new(), &[]).is_empty());
    }

    #[test]
    fn boot_entry_key_order() {
        let r = ResolvedSidebar {
            name: "S".into(),
            module: "M".into(),
            label: json!("L"),
            app: Json::Null,
            header_icon: json!("hammer"),
            module_onboarding: None,
            customized: false,
            computed: true,
            workspaces: vec!["W".into()],
            items: vec![],
        };
        let e = r.as_boot_entry();
        let keys: Vec<&String> = e.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "name",
                "module",
                "label",
                "app",
                "header_icon",
                "module_onboarding",
                "customized",
                "computed",
                "workspaces",
                "items"
            ]
        );
        assert_eq!(
            (e["customized"].clone(), e["computed"].clone()),
            (json!(0), json!(1))
        );
    }
}
