//! The canonical shell ladder (FR-DESK-6; docs/m4/boot.md 2.6 and 7.7; plan M4 S6a): the questions that the
//! `build_canonical_shells` ladder asks of the `module_sidebars` payload.
//!
//! Upstream `desk/doctype/sidebar/sidebar.py`: `ShellIndex` (`__init__`, `workspace_owners`, `shell_of`,
//! `shell_of_app`, `listed_in`, `resolve`), `home_shell`, `build_canonical_shells`, `routable_entities`,
//! `app_of_module`, `ROUTABLE_ENTITY_KINDS`. All except [`routable_entities`] and [`canonical_shells`] are pure
//! functions over a payload that is already filtered for the user (they do not read the DB), tested with case
//! tables and the oracle boot corpus (`tests/data/boot-nav_*.json`). Added to boot (`canonical_shell`/`home_shell`)
//! by `boot::load_desktop_data` (S6b N5).

use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};

use super::NavCtx;
use super::sidebar::PRIVATE_MODULE;
use super::workspaces::json_truthy;

/// `sidebar.py:ROUTABLE_ENTITY_KINDS`: the kinds that a Desk route can name, in `canonical_shell` key order.
pub const ROUTABLE_ENTITY_KINDS: [&str; 4] = ["DocType", "Report", "Page", "Dashboard"];

/// A cell value as text (Python `str`) for use as a dict key.
fn text(v: &Json) -> Option<String> {
    match v {
        Json::Null => None,
        Json::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// A truthy value as text (`if x:`, then used as a key).
fn truthy_text(v: Option<&Json>) -> Option<String> {
    v.filter(|v| json_truthy(Some(v))).and_then(text)
}

/// `sidebar.py:ShellIndex`: a one-pass index over the `module_sidebars` payload (shell -> boot entry).
#[derive(Debug, Clone, Default)]
pub struct ShellIndex {
    /// The shells in payload order (`self.all`).
    all: Vec<String>,
    all_set: HashSet<String>,
    listing: HashMap<(String, String), Vec<String>>,
    of_module: HashMap<String, String>,
    of_workspace: IndexMap<String, String>,
    of_app: HashMap<String, String>,
    computed: HashSet<String>,
    heirs: IndexMap<String, Vec<String>>,
}

impl ShellIndex {
    /// `ShellIndex(module_sidebars)`. `code_only_module_heirs` = `utils/modules.py:get_code_only_module_heirs()`
    /// (the combined `code_only_modules` hook of the installed apps, without a filter).
    pub fn new(
        module_sidebars: &Map<String, Json>,
        code_only_module_heirs: &IndexMap<String, Vec<String>>,
    ) -> Self {
        let mut idx = Self {
            all: module_sidebars.keys().cloned().collect(),
            all_set: module_sidebars.keys().cloned().collect(),
            ..Self::default()
        };
        for (shell, sidebar) in module_sidebars {
            if json_truthy(sidebar.get("computed")) {
                idx.computed.insert(shell.clone());
            }
            for item in sidebar
                .get("items")
                .and_then(Json::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                let kind = truthy_text(item.get("link_type"));
                let entity = truthy_text(item.get("link_to"));
                if let (Some(kind), Some(entity)) = (kind, entity) {
                    idx.listing
                        .entry((kind, entity))
                        .or_default()
                        .push(shell.clone());
                }
            }
            if let Some(module) = truthy_text(sidebar.get("module")) {
                idx.of_module.entry(module).or_insert_with(|| shell.clone());
            }
            if let Some(app) = truthy_text(sidebar.get("app")) {
                idx.of_app.entry(app).or_insert_with(|| shell.clone());
            }
            // `sidebar.get("workspaces") or []`
            if let Some(Json::Array(workspaces)) = sidebar.get("workspaces") {
                for w in workspaces.iter().filter_map(text) {
                    idx.of_workspace.entry(w).or_insert_with(|| shell.clone());
                }
            }
        }
        idx.heirs = code_only_module_heirs
            .iter()
            .map(|(module, heirs)| {
                let shells = heirs.iter().filter_map(|h| idx.shell_of(Some(h))).collect();
                (module.clone(), shells)
            })
            .collect();
        idx
    }

    /// `self.all`: the shells in payload order.
    pub fn all(&self) -> &[String] {
        &self.all
    }

    /// `shell in self.all`.
    pub fn contains(&self, shell: &str) -> bool {
        self.all_set.contains(shell)
    }

    /// `workspace_owners()`: workspace -> the first shell that lists it.
    pub fn workspace_owners(&self) -> &IndexMap<String, String> {
        &self.of_workspace
    }

    /// `shell_of(module)`: the shell with the name of that module, or the first shell whose `module` is that module.
    pub fn shell_of(&self, module: Option<&str>) -> Option<String> {
        let module = module.filter(|m| !m.is_empty())?;
        if self.all_set.contains(module) {
            return Some(module.to_owned());
        }
        self.of_module.get(module).cloned()
    }

    /// `shell_of_app(app)`: the first shell of that app in payload order.
    pub fn shell_of_app(&self, app: Option<&str>) -> Option<String> {
        self.of_app.get(app.filter(|a| !a.is_empty())?).cloned()
    }

    /// `listed_in(kind, entity)`: the shells with an item that links to that entity, in payload order.
    pub fn listed_in(&self, kind: &str, entity: &str) -> &[String] {
        self.listing
            .get(&(kind.to_owned(), entity.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// `resolve(kind, entity, module)`: the ladder from `module+listed` down (`owned` is above it and belongs to the
    /// caller).
    ///
    /// 1. the module's own shell if it lists the entity;
    /// 2. the module's own shell if it is computed (`computed`; never in the fixture because of the `computed: 0` bug);
    /// 3. the first code-only heir that lists it;
    /// 4. the first shell that lists it (other than `Private`);
    /// 5. the first heir;
    /// 6. the module's own shell (can be None).
    pub fn resolve(&self, kind: &str, entity: &str, module: Option<&str>) -> Option<String> {
        let listed: Vec<&String> = self
            .listed_in(kind, entity)
            .iter()
            .filter(|s| s.as_str() != PRIVATE_MODULE)
            .collect();
        let own = self.shell_of(module);
        if let Some(own) = &own {
            if listed.contains(&own) {
                return Some(own.clone());
            }
            if self.computed.contains(own) {
                return Some(own.clone());
            }
        }
        let heirs: &[String] = module
            .and_then(|m| self.heirs.get(m))
            .map_or(&[], Vec::as_slice);
        if let Some(heir) = heirs.iter().find(|h| listed.iter().any(|s| s == h)) {
            return Some(heir.clone());
        }
        if let Some(first) = listed.first() {
            return Some((*first).clone());
        }
        heirs.first().cloned().or(own)
    }
}

/// `sidebar.py:home_shell(module_sidebars, canonical, workspace_shells, default_workspace)`: the shell of the
/// user's default workspace if it is visible; otherwise the shell with the most placements (not `Private`), a tie
/// goes to the one that comes first in the payload.
pub fn home_shell(
    module_sidebars: &Map<String, Json>,
    canonical: &IndexMap<String, IndexMap<String, String>>,
    workspace_shells: &IndexMap<String, String>,
    default_workspace: Option<&str>,
) -> Option<String> {
    if module_sidebars.is_empty() {
        return None;
    }
    if let Some(shell) = default_workspace
        .filter(|w| !w.is_empty())
        .and_then(|w| workspace_shells.get(w))
        .filter(|s| !s.is_empty())
    {
        return Some(shell.clone());
    }
    let mut placed: HashMap<&str, usize> = HashMap::new();
    for found in canonical.values() {
        for shell in found.values() {
            *placed.entry(shell.as_str()).or_default() += 1;
        }
    }
    let mut candidates: Vec<&String> = module_sidebars
        .keys()
        .filter(|s| s.as_str() != PRIVATE_MODULE)
        .collect();
    if candidates.is_empty() {
        candidates = module_sidebars.keys().collect();
    }
    // `max(candidates, key=...)`: the first maximum element.
    let mut best: Option<(&String, usize)> = None;
    for shell in candidates {
        let n = placed.get(shell.as_str()).copied().unwrap_or(0);
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((shell, n));
        }
    }
    best.map(|(s, _)| s.clone())
}

/// The entities that the user can reach per kind (`routable_entities`): name -> module (None if empty).
pub type Routable = IndexMap<&'static str, IndexMap<String, Option<String>>>;

/// `sidebar.py:build_canonical_shells(module_sidebars, entity_module, perm_ctx, default_workspace)` over the
/// already computed [`routable_entities`]: the map kind -> name -> shell, and `home_shell`.
///
/// `app_of_module(module)` = `sidebar.py:app_of_module` (`frappe.local.module_app[scrub(module)]`).
pub fn build_canonical_shells(
    module_sidebars: &Map<String, Json>,
    entity_module: &Map<String, Json>,
    routable: &Routable,
    code_only_module_heirs: &IndexMap<String, Vec<String>>,
    default_workspace: Option<&str>,
    app_of_module: impl Fn(Option<&str>) -> Option<String>,
) -> (IndexMap<String, IndexMap<String, String>>, Option<String>) {
    let shells = ShellIndex::new(module_sidebars, code_only_module_heirs);
    let mut canonical: IndexMap<String, IndexMap<String, String>> = ROUTABLE_ENTITY_KINDS
        .iter()
        .map(|k| ((*k).to_owned(), IndexMap::new()))
        .collect();
    let mut homeless: Vec<(&str, &str, Option<&str>)> = Vec::new();
    for (kind, entities) in routable {
        for (name, module) in entities {
            // `entity_module.get(name) if entity_module.get(name) in shells.all else None`
            let owned = entity_module
                .get(name)
                .and_then(Json::as_str)
                .filter(|s| shells.contains(s))
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let shell = owned.or_else(|| shells.resolve(kind, name, module.as_deref()));
            match shell {
                Some(shell) => {
                    canonical
                        .entry((*kind).to_owned())
                        .or_default()
                        .insert(name.clone(), shell);
                }
                None => homeless.push((kind, name, module.as_deref())),
            }
        }
    }
    let home = home_shell(
        module_sidebars,
        &canonical,
        shells.workspace_owners(),
        default_workspace,
    );
    for (kind, name, module) in homeless {
        let shell = shells
            .shell_of_app(app_of_module(module).as_deref())
            .or_else(|| home.clone());
        if let Some(shell) = shell {
            canonical
                .entry(kind.to_owned())
                .or_default()
                .insert(name.to_owned(), shell);
        }
    }
    (canonical, home)
}

/// `canonical_shell` as a JSON dict (key order `ROUTABLE_ENTITY_KINDS`).
pub fn canonical_json(canonical: &IndexMap<String, IndexMap<String, String>>) -> Json {
    Json::Object(
        canonical
            .iter()
            .map(|(k, m)| {
                (
                    k.clone(),
                    Json::Object(
                        m.iter()
                            .map(|(n, s)| (n.clone(), Json::String(s.clone())))
                            .collect(),
                    ),
                )
            })
            .collect(),
    )
}

/// The `build_canonical_shells(module_sidebars, entity_module, desk_views, default_workspace=...)` part of
/// `boot.py:load_desktop_data`: the entities that the user can reach ([`routable_entities`], through the same `nav`
/// cache as boot), then the ladder [`build_canonical_shells`]. `sidebar.py:app_of_module(module)` =
/// `frappe.local.module_app[scrub(module)]`: the apps' `modules.txt` (`karat_meta::modules::module_app`); without
/// `ServerPaths` (outside the request pipeline) None.
pub async fn canonical_shells(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    module_sidebars: &Map<String, Json>,
    entity_module: &Map<String, Json>,
    code_only_module_heirs: &IndexMap<String, Vec<String>>,
    default_workspace: Option<&str>,
) -> FrappeResult<(IndexMap<String, IndexMap<String, String>>, Option<String>)> {
    let routable = routable_entities(ctx, nav).await?;
    let apps = karat_http::ServerPaths::of(ctx).map(|p| p.apps.clone());
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let app_of_module = |module: Option<&str>| {
        let module = module.filter(|m| !m.is_empty())?;
        karat_meta::modules::module_app(apps.as_ref()?, &installed, module).ok()
    };
    Ok(build_canonical_shells(
        module_sidebars,
        entity_module,
        &routable,
        code_only_module_heirs,
        default_workspace,
        app_of_module,
    ))
}

/// `sidebar.py:routable_entities(perm_ctx)`: the entities of each kind that the user can reach, mapped to their
/// module.
///
/// DocTypes from `get_all("DocType", filters={"istable": 0}, fields=["name", "module"])` (default order) filtered
/// by `can_read`; Reports from `allowed_reports`; Pages from `allowed_pages` without `system_page`; Dashboards from
/// `get_allowed_dashboards(cache=True)`.
pub async fn routable_entities(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Routable> {
    let lists = nav.perm_lists(ctx).await?;
    let readable: HashSet<&str> = lists.can_read.iter().map(String::as_str).collect();
    let rows = karat_db::query::run_list(
        &mut CtxEnv::new(ctx),
        "DocType",
        ExecuteArgs::new()
            .set("filters", json!({"istable": 0}))
            .set("fields", json!(["name", "module"])),
    )
    .await?;
    let module_of = |v: Option<&Value>| match v {
        None | Some(Value::Null) => None,
        Some(v) => text(&v.to_json()),
    };
    let mut doctypes = IndexMap::new();
    for r in &rows {
        let Some(name) = module_of(r.get("name")) else {
            continue;
        };
        if readable.contains(name.as_str()) {
            doctypes.insert(name, module_of(r.get("module")));
        }
    }
    let field = |row: &Map<String, Json>, k: &str| row.get(k).and_then(text);
    let reports = nav.allowed_reports(ctx).await?;
    let pages = nav.allowed_pages(ctx).await?;
    let dashboards = nav.dashboards(ctx).await?;
    let mut out: Routable = IndexMap::new();
    out.insert("DocType", doctypes);
    out.insert(
        "Report",
        reports
            .iter()
            .map(|(n, row)| (n.clone(), field(row, "module")))
            .collect(),
    );
    out.insert(
        "Page",
        pages
            .iter()
            .filter(|(_, row)| !json_truthy(row.get("system_page")))
            .map(|(n, row)| (n.clone(), field(row, "module")))
            .collect(),
    );
    out.insert(
        "Dashboard",
        dashboards
            .iter()
            .map(|d| (d.name.clone(), d.module.clone()))
            .collect(),
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn obj(v: Json) -> Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => panic!("not an object"),
        }
    }

    fn link(kind: &str, entity: &str) -> Json {
        json!({"type": "Link", "link_type": kind, "link_to": entity})
    }

    fn heirs(v: &[(&str, &[&str])]) -> IndexMap<String, Vec<String>> {
        v.iter()
            .map(|(m, hs)| {
                (
                    (*m).to_owned(),
                    hs.iter().map(|h| (*h).to_owned()).collect(),
                )
            })
            .collect()
    }

    /// Test payload: Selling (document, lists Item), Stock (computed), HR (a module with a shell, does not
    /// list Appraisal), Performance (lists Appraisal), the shell `Gudang` from renaming module Stock Extra, the
    /// shells Build/System as heirs of Core, and Private, which lists Job Offer.
    fn payload() -> Map<String, Json> {
        obj(json!({
            "Selling": {"module": "Selling", "app": "erp", "computed": 0,
                         "workspaces": ["Selling"], "items": [link("DocType", "Item"), link("DocType", "Customer")]},
            "Stock": {"module": "Stock", "app": "erp", "computed": 1, "workspaces": ["Stock"],
                       "items": [link("DocType", "Warehouse")]},
            "HR": {"module": "HR", "app": "hrms", "computed": 0, "workspaces": [], "items": [link("DocType", "Employee")]},
            "Performance": {"module": "Performance", "app": "hrms", "computed": 0, "workspaces": ["Performance"],
                             "items": [link("DocType", "Appraisal"), link("DocType", "Item")]},
            "Gudang": {"module": "Stock Extra", "app": "erp", "computed": 0, "workspaces": ["Selling"],
                        "items": [link("DocType", "Bin")]},
            "Build": {"module": "Build", "app": "frappe", "computed": 0, "workspaces": [],
                       "items": [link("DocType", "DocType"), link("Report", "Todo Report")]},
            "System": {"module": "System", "app": "frappe", "computed": 0, "workspaces": [],
                        "items": [link("DocType", "Error Log"), link("DocType", "DocType")]},
            "Private": {"module": "Private", "app": null, "computed": 0, "workspaces": ["Mine"],
                         "items": [link("DocType", "Job Offer")]},
            "Recruitment": {"module": "Recruitment", "app": "hrms", "computed": 0, "workspaces": [],
                             "items": [{"type": "Section Break", "label": "x", "link_type": null, "link_to": null}]}
        }))
    }

    #[test]
    fn shell_index() {
        let idx = ShellIndex::new(
            &payload(),
            &heirs(&[("Core", &["System", "Build", "Ghost"])]),
        );
        assert_eq!(idx.shell_of(Some("Selling")).as_deref(), Some("Selling"));
        // A renamed shell is found through its module column.
        assert_eq!(idx.shell_of(Some("Stock Extra")).as_deref(), Some("Gudang"));
        assert_eq!(idx.shell_of(Some("Tidak Ada")), None);
        assert_eq!(idx.shell_of(None), None);
        assert_eq!(idx.shell_of(Some("")), None);
        // App: the first shell in payload order; a shell without an app represents no app.
        assert_eq!(idx.shell_of_app(Some("hrms")).as_deref(), Some("HR"));
        assert_eq!(idx.shell_of_app(Some("erp")).as_deref(), Some("Selling"));
        assert_eq!(idx.shell_of_app(None), None);
        // Workspace: the first shell that lists it.
        assert_eq!(
            idx.workspace_owners().get("Selling").map(String::as_str),
            Some("Selling")
        );
        assert_eq!(
            idx.workspace_owners().get("Mine").map(String::as_str),
            Some("Private")
        );
        assert_eq!(idx.listed_in("DocType", "Item"), ["Selling", "Performance"]);
        assert!(idx.listed_in("Report", "Item").is_empty());
        // An item without link_to is not registered.
        assert!(idx.listed_in("", "").is_empty());
        // An heir that has no shell is dropped.
        assert_eq!(idx.heirs["Core"], ["System", "Build"]);
    }

    #[test]
    fn resolve_ladder_seven_cases() {
        let idx = ShellIndex::new(
            &payload(),
            &heirs(&[("Core", &["System", "Build"]), ("Kosong", &["Ghost"])]),
        );
        // (kind, entity, module, expected, step)
        type Case<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, &'a str);
        let cases: [Case; 12] = [
            (
                "DocType",
                "Item",
                Some("Selling"),
                Some("Selling"),
                "module+listed",
            ),
            (
                "DocType",
                "Item",
                Some("Performance"),
                Some("Performance"),
                "module+listed (another shell too)",
            ),
            (
                "DocType",
                "Stock Entry",
                Some("Stock"),
                Some("Stock"),
                "module+computed: not listed",
            ),
            (
                "DocType",
                "Item",
                Some("Stock"),
                Some("Stock"),
                "module+computed wins over linked",
            ),
            (
                "DocType",
                "DocType",
                Some("Core"),
                Some("System"),
                "heir+listed: the first heir that lists it",
            ),
            (
                "Report",
                "Todo Report",
                Some("Core"),
                Some("Build"),
                "heir+listed: the second heir",
            ),
            (
                "DocType",
                "Appraisal",
                Some("HR"),
                Some("Performance"),
                "linked: the module with a shell does not list it",
            ),
            (
                "DocType",
                "Item",
                Some("Tanpa Shell"),
                Some("Selling"),
                "linked: the first shell",
            ),
            (
                "DocType",
                "User",
                Some("Core"),
                Some("System"),
                "heir+default: the first heir",
            ),
            (
                "DocType",
                "Leave",
                Some("HR"),
                Some("HR"),
                "module: own module without a list",
            ),
            (
                "DocType",
                "Job Offer",
                Some("Recruitment"),
                Some("Recruitment"),
                "Private is not a claim",
            ),
            (
                "DocType",
                "Apa",
                Some("Kosong"),
                None,
                "heir without a shell and module without a shell",
            ),
        ];
        for (kind, entity, module, want, step) in cases {
            assert_eq!(idx.resolve(kind, entity, module).as_deref(), want, "{step}");
        }
        // Private is never the `linked` answer.
        assert_eq!(idx.resolve("DocType", "Job Offer", None), None);
        // A module without a shell, not listed anywhere.
        assert_eq!(idx.resolve("DocType", "Apa", Some("Tidak Ada")), None);
    }

    #[test]
    fn home_shell_default_and_ties() {
        let p = payload();
        let mut canonical: IndexMap<String, IndexMap<String, String>> = IndexMap::new();
        let place =
            |c: &mut IndexMap<String, IndexMap<String, String>>, kind: &str, n: &str, s: &str| {
                c.entry(kind.into()).or_default().insert(n.into(), s.into());
            };
        place(&mut canonical, "DocType", "a", "HR");
        place(&mut canonical, "DocType", "b", "Stock");
        place(&mut canonical, "Report", "c", "Stock");
        place(&mut canonical, "Page", "d", "HR");
        let owners: IndexMap<String, String> = [
            ("Selling".into(), "Selling".into()),
            ("Mine".into(), "Private".into()),
        ]
        .into_iter()
        .collect();
        // Tie 2-2: Stock comes before HR in the payload.
        assert_eq!(
            home_shell(&p, &canonical, &owners, None).as_deref(),
            Some("Stock")
        );
        // A visible default workspace wins, including a private workspace in the Private shell.
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Selling")).as_deref(),
            Some("Selling")
        );
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Mine")).as_deref(),
            Some("Private")
        );
        // A default workspace that is not visible: the count decides.
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Hilang")).as_deref(),
            Some("Stock")
        );
        // No placements: the first shell other than Private.
        let empty = IndexMap::new();
        assert_eq!(
            home_shell(&p, &empty, &owners, None).as_deref(),
            Some("Selling")
        );
        // Only Private: Private after all; empty payload: None.
        let only = obj(json!({"Private": {"module": "Private", "items": []}}));
        assert_eq!(
            home_shell(&only, &empty, &owners, None).as_deref(),
            Some("Private")
        );
        assert_eq!(home_shell(&Map::new(), &empty, &owners, None), None);
    }

    #[test]
    fn canonical_owned_ladder_homeless() {
        let p = payload();
        let entity_module = obj(json!({"Customer": "Performance", "Item": "Tidak Ada Shell"}));
        let mut routable: Routable = IndexMap::new();
        routable.insert(
            "DocType",
            [
                ("Customer".to_owned(), Some("Selling".to_owned())),
                ("Item".to_owned(), Some("Selling".to_owned())),
                ("Lain".to_owned(), Some("Modul Erp".to_owned())),
                ("Yatim".to_owned(), None),
            ]
            .into_iter()
            .collect(),
        );
        routable.insert(
            "Dashboard",
            [("Selling".to_owned(), Some("Selling".to_owned()))]
                .into_iter()
                .collect(),
        );
        let (canonical, home) =
            build_canonical_shells(&p, &entity_module, &routable, &IndexMap::new(), None, |m| {
                (m == Some("Modul Erp")).then(|| "erp".to_owned())
            });
        let dt = &canonical["DocType"];
        // owned: an is_default_module claim wins if its shell exists; a claim to a shell that does not exist is
        // ignored.
        assert_eq!(dt["Customer"], "Performance");
        assert_eq!(dt["Item"], "Selling");
        // homeless: the shell of the module's app, then home.
        assert_eq!(dt["Lain"], "Selling");
        assert_eq!(dt["Yatim"], home.clone().unwrap());
        assert_eq!(canonical["Dashboard"]["Selling"], "Selling");
        // The key order follows ROUTABLE_ENTITY_KINDS even if a kind is empty.
        assert_eq!(
            canonical.keys().collect::<Vec<_>>(),
            ["DocType", "Report", "Page", "Dashboard"]
        );
        // home is computed before the homeless are placed: Selling (Item, Dashboard) 2, Performance 1.
        assert_eq!(home.as_deref(), Some("Selling"));
    }

    #[test]
    fn home_shell_from_oracle_corpus() {
        // Oracle v3 boot corpus (tests/data/boot-nav_*.json): `home_shell` is computed from the recorded
        // `module_sidebars` payload, `canonical_shell`, and default workspace. The full ladder per entity is tested
        // with a DB (tests/sidebar_db.rs, `routable_entities` needs a DB).
        for user in ["administrator", "user_limited", "user_perm"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("tests/data/boot-nav_{user}.json"));
            let corpus: Json =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let keys = &corpus["keys"];
            let ms = keys["module_sidebars"].as_object().unwrap();
            let heirs: IndexMap<String, Vec<String>> = keys["code_only_module_heirs"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(m, h)| {
                    let h = h
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_str().unwrap().to_owned());
                    (m.clone(), h.collect())
                })
                .collect();
            let canonical: IndexMap<String, IndexMap<String, String>> = keys["canonical_shell"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, m)| {
                    let m = m.as_object().unwrap().iter();
                    (
                        k.clone(),
                        m.map(|(e, s)| (e.clone(), s.as_str().unwrap().to_owned()))
                            .collect(),
                    )
                })
                .collect();
            let idx = ShellIndex::new(ms, &heirs);
            let home = home_shell(
                ms,
                &canonical,
                idx.workspace_owners(),
                corpus["default_workspace"].as_str(),
            );
            assert_eq!(json!(home), keys["home_shell"], "{user}");
        }
    }
}
