//! Tangga shell kanonik (FR-DESK-6; docs/m4/boot.md 2.6 dan 7.7; rencana M4 S6a): pertanyaan yang diajukan tangga
//! `build_canonical_shells` kepada payload `module_sidebars`.
//!
//! Upstream `desk/doctype/sidebar/sidebar.py`: `ShellIndex` (`__init__`, `workspace_owners`, `shell_of`,
//! `shell_of_app`, `listed_in`, `resolve`), `home_shell`, `build_canonical_shells`, `routable_entities`,
//! `app_of_module`, `ROUTABLE_ENTITY_KINDS`. Semua kecuali [`routable_entities`] dan [`canonical_shells`] adalah fungsi
//! murni atas payload yang sudah tersaring untuk user (tanpa membaca DB), diuji dengan tabel kasus dan korpus boot
//! oracle (`tests/data/boot-nav_*.json`). Dipasang ke boot (`canonical_shell`/`home_shell`) oleh
//! `boot::load_desktop_data` (S6b N5).

use indexmap::IndexMap;
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};

use super::NavCtx;
use super::sidebar::PRIVATE_MODULE;
use super::workspaces::json_truthy;

/// `sidebar.py:ROUTABLE_ENTITY_KINDS`: jenis yang bisa dinamai route Desk, urutan key `canonical_shell`.
pub const ROUTABLE_ENTITY_KINDS: [&str; 4] = ["DocType", "Report", "Page", "Dashboard"];

/// Nilai sel sebagai teks (`str` Python) untuk dipakai sebagai key dict.
fn text(v: &Json) -> Option<String> {
    match v {
        Json::Null => None,
        Json::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// Nilai truthy sebagai teks (`if x:` lalu dipakai sebagai key).
fn truthy_text(v: Option<&Json>) -> Option<String> {
    v.filter(|v| json_truthy(Some(v))).and_then(text)
}

/// `sidebar.py:ShellIndex`: indeks satu lintasan atas payload `module_sidebars` (shell -> entri boot).
#[derive(Debug, Clone, Default)]
pub struct ShellIndex {
    /// Shell dalam urutan payload (`self.all`).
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
    /// (hook `code_only_modules` gabungan app terpasang, tanpa filter).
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

    /// `self.all`: shell dalam urutan payload.
    pub fn all(&self) -> &[String] {
        &self.all
    }

    /// `shell in self.all`.
    pub fn contains(&self, shell: &str) -> bool {
        self.all_set.contains(shell)
    }

    /// `workspace_owners()`: workspace -> shell pertama yang mencantumkannya.
    pub fn workspace_owners(&self) -> &IndexMap<String, String> {
        &self.of_workspace
    }

    /// `shell_of(module)`: shell bernama modul itu, atau shell pertama yang `module`-nya modul itu.
    pub fn shell_of(&self, module: Option<&str>) -> Option<String> {
        let module = module.filter(|m| !m.is_empty())?;
        if self.all_set.contains(module) {
            return Some(module.to_owned());
        }
        self.of_module.get(module).cloned()
    }

    /// `shell_of_app(app)`: shell pertama milik app itu dalam urutan payload.
    pub fn shell_of_app(&self, app: Option<&str>) -> Option<String> {
        self.of_app.get(app.filter(|a| !a.is_empty())?).cloned()
    }

    /// `listed_in(kind, entity)`: shell yang item-nya menaut ke entitas itu, urutan payload.
    pub fn listed_in(&self, kind: &str, entity: &str) -> &[String] {
        self.listing
            .get(&(kind.to_owned(), entity.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// `resolve(kind, entity, module)`: tangga dari `module+listed` ke bawah (`owned` di atasnya, milik pemanggil).
    ///
    /// 1. shell modul sendiri bila mencantumkan entitas;
    /// 2. shell modul sendiri bila terhitung (`computed`; tidak pernah di fixture karena bug `computed: 0`);
    /// 3. pewaris code-only pertama yang mencantumkan;
    /// 4. shell pertama yang mencantumkan (selain `Private`);
    /// 5. pewaris pertama;
    /// 6. shell modul sendiri (bisa None).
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

/// `sidebar.py:home_shell(module_sidebars, canonical, workspace_shells, default_workspace)`: shell workspace
/// default user bila terlihat; selain itu shell dengan penempatan terbanyak (bukan `Private`), seri dimenangkan yang
/// lebih awal di payload.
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
    // `max(candidates, key=...)`: elemen maksimum pertama.
    let mut best: Option<(&String, usize)> = None;
    for shell in candidates {
        let n = placed.get(shell.as_str()).copied().unwrap_or(0);
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((shell, n));
        }
    }
    best.map(|(s, _)| s.clone())
}

/// Entitas yang bisa dicapai user per jenis (`routable_entities`): nama -> modul (None bila kosong).
pub type Routable = IndexMap<&'static str, IndexMap<String, Option<String>>>;

/// `sidebar.py:build_canonical_shells(module_sidebars, entity_module, perm_ctx, default_workspace)` atas entitas
/// [`routable_entities`] yang sudah dihitung: peta jenis -> nama -> shell, dan `home_shell`.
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

/// `canonical_shell` sebagai dict JSON (urutan key `ROUTABLE_ENTITY_KINDS`).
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

/// `boot.py:load_desktop_data` bagian `build_canonical_shells(module_sidebars, entity_module, desk_views,
/// default_workspace=...)`: entitas yang bisa dicapai user ([`routable_entities`], lewat cache `nav` yang sama
/// dengan boot) lalu tangga [`build_canonical_shells`]. `sidebar.py:app_of_module(module)` =
/// `frappe.local.module_app[scrub(module)]`: `modules.txt` app (`karat_meta::modules::module_app`); tanpa
/// `ServerPaths` (di luar pipeline request) None.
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

/// `sidebar.py:routable_entities(perm_ctx)`: entitas setiap jenis yang bisa dicapai user, dipetakan ke modulnya.
///
/// DocType dari `get_all("DocType", filters={"istable": 0}, fields=["name", "module"])` (urutan bawaan) disaring
/// `can_read`; Report dari `allowed_reports`; Page dari `allowed_pages` tanpa `system_page`; Dashboard dari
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
            _ => panic!("bukan objek"),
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

    /// Payload uji: Selling (dokumen, mencantumkan Item), Stock (terhitung), HR (modul ber-shell, tidak
    /// mencantumkan Appraisal), Performance (mencantumkan Appraisal), shell `Gudang` hasil rename modul Stock Extra,
    /// shell Build/System pewaris Core, dan Private yang mencantumkan Job Offer.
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
    fn indeks_shell() {
        let idx = ShellIndex::new(
            &payload(),
            &heirs(&[("Core", &["System", "Build", "Ghost"])]),
        );
        assert_eq!(idx.shell_of(Some("Selling")).as_deref(), Some("Selling"));
        // Shell rename ditemukan lewat kolom modulnya.
        assert_eq!(idx.shell_of(Some("Stock Extra")).as_deref(), Some("Gudang"));
        assert_eq!(idx.shell_of(Some("Tidak Ada")), None);
        assert_eq!(idx.shell_of(None), None);
        assert_eq!(idx.shell_of(Some("")), None);
        // App: shell pertama dalam urutan payload; shell tanpa app tidak mewakili app mana pun.
        assert_eq!(idx.shell_of_app(Some("hrms")).as_deref(), Some("HR"));
        assert_eq!(idx.shell_of_app(Some("erp")).as_deref(), Some("Selling"));
        assert_eq!(idx.shell_of_app(None), None);
        // Workspace: shell pertama yang mencantumkan.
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
        // Item tanpa link_to tidak didaftar.
        assert!(idx.listed_in("", "").is_empty());
        // Pewaris yang tidak punya shell dibuang.
        assert_eq!(idx.heirs["Core"], ["System", "Build"]);
    }

    #[test]
    fn tangga_resolve_tujuh_kasus() {
        let idx = ShellIndex::new(
            &payload(),
            &heirs(&[("Core", &["System", "Build"]), ("Kosong", &["Ghost"])]),
        );
        // (jenis, entitas, modul, harapan, langkah)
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
                "module+listed (shell lain juga)",
            ),
            (
                "DocType",
                "Stock Entry",
                Some("Stock"),
                Some("Stock"),
                "module+computed: tidak tercantum",
            ),
            (
                "DocType",
                "Item",
                Some("Stock"),
                Some("Stock"),
                "module+computed menang atas linked",
            ),
            (
                "DocType",
                "DocType",
                Some("Core"),
                Some("System"),
                "heir+listed: pewaris pertama yang mencantumkan",
            ),
            (
                "Report",
                "Todo Report",
                Some("Core"),
                Some("Build"),
                "heir+listed: pewaris kedua",
            ),
            (
                "DocType",
                "Appraisal",
                Some("HR"),
                Some("Performance"),
                "linked: modul ber-shell tidak mencantumkan",
            ),
            (
                "DocType",
                "Item",
                Some("Tanpa Shell"),
                Some("Selling"),
                "linked: shell pertama",
            ),
            (
                "DocType",
                "User",
                Some("Core"),
                Some("System"),
                "heir+default: pewaris pertama",
            ),
            (
                "DocType",
                "Leave",
                Some("HR"),
                Some("HR"),
                "module: modul sendiri tanpa daftar",
            ),
            (
                "DocType",
                "Job Offer",
                Some("Recruitment"),
                Some("Recruitment"),
                "Private bukan klaim",
            ),
            (
                "DocType",
                "Apa",
                Some("Kosong"),
                None,
                "pewaris tanpa shell dan modul tanpa shell",
            ),
        ];
        for (kind, entity, module, want, step) in cases {
            assert_eq!(idx.resolve(kind, entity, module).as_deref(), want, "{step}");
        }
        // Private tidak pernah menjadi jawaban `linked`.
        assert_eq!(idx.resolve("DocType", "Job Offer", None), None);
        // Modul tanpa shell, tidak tercantum di mana pun.
        assert_eq!(idx.resolve("DocType", "Apa", Some("Tidak Ada")), None);
    }

    #[test]
    fn home_shell_default_dan_seri() {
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
        // Seri 2-2: Stock lebih awal di payload daripada HR.
        assert_eq!(
            home_shell(&p, &canonical, &owners, None).as_deref(),
            Some("Stock")
        );
        // Workspace default yang terlihat menang, termasuk workspace pribadi di shell Private.
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Selling")).as_deref(),
            Some("Selling")
        );
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Mine")).as_deref(),
            Some("Private")
        );
        // Workspace default yang tidak terlihat: hitungan.
        assert_eq!(
            home_shell(&p, &canonical, &owners, Some("Hilang")).as_deref(),
            Some("Stock")
        );
        // Tanpa penempatan: shell pertama selain Private.
        let kosong = IndexMap::new();
        assert_eq!(
            home_shell(&p, &kosong, &owners, None).as_deref(),
            Some("Selling")
        );
        // Hanya Private: tetap Private; payload kosong: None.
        let only = obj(json!({"Private": {"module": "Private", "items": []}}));
        assert_eq!(
            home_shell(&only, &kosong, &owners, None).as_deref(),
            Some("Private")
        );
        assert_eq!(home_shell(&Map::new(), &kosong, &owners, None), None);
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
        // owned: klaim is_default_module menang bila shell-nya ada; klaim ke shell yang tidak ada diabaikan.
        assert_eq!(dt["Customer"], "Performance");
        assert_eq!(dt["Item"], "Selling");
        // homeless: shell app modul, lalu home.
        assert_eq!(dt["Lain"], "Selling");
        assert_eq!(dt["Yatim"], home.clone().unwrap());
        assert_eq!(canonical["Dashboard"]["Selling"], "Selling");
        // Urutan key mengikuti ROUTABLE_ENTITY_KINDS walau jenis kosong.
        assert_eq!(
            canonical.keys().collect::<Vec<_>>(),
            ["DocType", "Report", "Page", "Dashboard"]
        );
        // home dihitung sebelum homeless ditempatkan: Selling (Item, Dashboard) 2, Performance 1.
        assert_eq!(home.as_deref(), Some("Selling"));
    }

    #[test]
    fn home_shell_dari_korpus_oracle() {
        // Korpus boot oracle v3 (tests/data/boot-nav_*.json): `home_shell` dihitung dari payload `module_sidebars`,
        // `canonical_shell`, dan workspace default rekaman. Tangga lengkap per entitas diuji DB
        // (tests/sidebar_db.rs, `routable_entities` butuh DB).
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
