//! `desk/desk_views.py:DeskViews` (FR-DESK-2): halaman, report, workspace, dan dashboard yang boleh dilihat user
//! untuk payload boot (`page_info`, `allowed_reports`, `workspaces`, `dashboards`), ditambah pembantu yang dibaca
//! `is_item_allowed` ([`super::NavCtx`]).
//!
//! `_build_user_pages_or_reports` dan `get_cached_allowed_report_names` dipakai juga oleh hook Number Card/Dashboard
//! Chart, jadi tinggal di `karat_perm::hooks::desk` ([`karat_perm::hooks::desk::user_pages_or_reports`]).

use super::{NavCtx, PageInfo};
use karat_core::{Ctx, ExcType, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// Satu baris `get_allowed_dashboards`: `{"name": d.name, "module": d.module}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedDashboard {
    pub name: String,
    pub module: Option<String>,
}

impl AllowedDashboard {
    pub fn to_json(&self) -> Json {
        json!({"name": self.name, "module": self.module})
    }
}

/// Hasil `DeskViews().build_entities()` untuk `add_to_boot`.
#[derive(Debug, Clone)]
pub struct DeskViews {
    pub pages: Arc<PageInfo>,
    pub reports: Arc<PageInfo>,
    pub workspaces: Arc<super::Workspaces>,
    pub dashboards: Arc<Vec<AllowedDashboard>>,
}

impl DeskViews {
    /// `DeskViews.build_entities()`: urutan upstream (pages, reports, workspaces, dashboards).
    pub async fn build_entities(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Self> {
        let pages = nav.allowed_pages(ctx).await?;
        let reports = nav.allowed_reports(ctx).await?;
        let workspaces = nav.workspaces(ctx).await?;
        let dashboards = nav.dashboards(ctx).await?;
        Ok(Self {
            pages,
            reports,
            workspaces,
            dashboards,
        })
    }

    /// `DeskViews.add_to_boot(bootinfo)`: kunci `page_info`, `allowed_reports`, `workspaces`, `dashboards`.
    pub fn add_to_boot(&self, boot: &mut Map<String, Json>) {
        boot.insert("page_info".into(), page_info_json(&self.pages));
        boot.insert("allowed_reports".into(), page_info_json(&self.reports));
        boot.insert("workspaces".into(), self.workspaces.to_json());
        boot.insert(
            "dashboards".into(),
            Json::Array(
                self.dashboards
                    .iter()
                    .map(AllowedDashboard::to_json)
                    .collect(),
            ),
        );
    }
}

/// `page_info`/`allowed_reports` sebagai dict JSON.
pub fn page_info_json(info: &PageInfo) -> Json {
    Json::Object(
        info.iter()
            .map(|(k, v)| (k.clone(), Json::Object(v.clone())))
            .collect(),
    )
}

/// `cache_manager.py:build_domain_restricted_doctype_cache`/`build_domain_restricted_page_cache`:
/// `frappe.get_all(doctype, filters={"restrict_to_domain": ("IN", frappe.get_active_domains())})`.
pub async fn domain_restricted(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Vec<String>> {
    let domains = karat_perm::boot::active_domains(ctx).await?;
    let args = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set("filters", json!({"restrict_to_domain": ["IN", domains]}))
        .set("limit_page_length", json!(0));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect())
}

/// `frappe.db.get_value("Report", name, "disabled", cache=True)` dibaca truthy (report tidak ada = None = falsy).
pub async fn report_disabled(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `disabled` FROM `tabReport` WHERE `name` = ? LIMIT 1",
        &[Value::from(name)],
    )
    .await?;
    Ok(rows
        .first()
        .is_some_and(|r| karat_core::meta::value_truthy(r.get("disabled"))))
}

/// Tautan dashboard yang diperiksa `get_permitted_charts`/`get_permitted_cards`.
#[derive(Debug, Clone, Copy)]
enum DashboardLink {
    /// `dashboard.charts` (`Dashboard Chart Link.chart`).
    Chart,
    /// `dashboard.cards` (`Number Card Link.card`).
    Card,
}

/// Nama tautan child milik dashboard, urut `idx` (`dashboard.charts`/`dashboard.cards` dari
/// `frappe.get_doc("Dashboard", name)`).
async fn dashboard_links(
    ctx: &mut Ctx,
    kind: DashboardLink,
    dashboard: &str,
) -> FrappeResult<Vec<String>> {
    let sql = match kind {
        DashboardLink::Chart => {
            "SELECT `chart` FROM `tabDashboard Chart Link` WHERE `parent` = ? AND `parenttype` = 'Dashboard' \
             AND `parentfield` = 'charts' ORDER BY `idx` ASC"
        }
        DashboardLink::Card => {
            "SELECT `card` FROM `tabNumber Card Link` WHERE `parent` = ? AND `parenttype` = 'Dashboard' \
             AND `parentfield` = 'cards' ORDER BY `idx` ASC"
        }
    };
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(dashboard)]).await?;
    Ok(rows
        .iter()
        .map(|r| r.values().next().map(py_str).unwrap_or_default())
        .collect())
}

fn py_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Str(s) => s.clone(),
        other => match other.to_json() {
            Json::String(s) => s,
            j => j.to_string(),
        },
    }
}

/// `frappe.has_permission(doctype, doc=name)` untuk tautan chart/card dashboard. DoesNotExistError (chart/card
/// hilang atau DocType sumbernya hilang) ditangkap `dashboard.py:get_permitted_charts`/`get_permitted_cards`
/// (M5 S9): chart memanggil `frappe.clear_last_message()` dulu, card tidak; keduanya lalu `frappe.log_error(f"{dt}
/// '{name}' not found or its source DocType is missing")` dan tautan itu tidak diizinkan.
async fn linked_permitted(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    match karat_perm::has_permission(ctx, HasPerm::new(doctype, "read").name(name).quiet()).await {
        Ok(v) => Ok(v),
        Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
            // STUB S-DESK-05: tanda sinkron registri saja. Lokasi ini menunggu agen gerbang G2 mencabutnya dari baris
            // multi-tahap S-DESK-05 (M5-D22 a, handoff-s09 bagian "Registri"); cabangnya sudah nyata.
            ctx.absorb_pending_message(&mut e);
            if doctype == "Dashboard Chart" {
                ctx.clear_last_message();
            }
            let title = format!("{doctype} '{name}' not found or its source DocType is missing");
            karat_doc::error_log::log_error_with(
                ctx,
                karat_doc::error_log::LogErrorArgs {
                    title: Some(&title),
                    exc: Some(&e),
                    ..Default::default()
                },
            )
            .await?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// `get_permitted_charts(name) or get_permitted_cards(name)`: setiap fungsi memeriksa semua tautannya (tanpa
/// berhenti di yang pertama, efek samping `has_permission` ikut), card hanya bila tidak ada chart yang diizinkan.
async fn dashboard_has_permitted_links(ctx: &mut Ctx, dashboard: &str) -> FrappeResult<bool> {
    let mut any = false;
    for chart in dashboard_links(ctx, DashboardLink::Chart, dashboard).await? {
        any |= linked_permitted(ctx, "Dashboard Chart", &chart).await?;
    }
    if any {
        return Ok(true);
    }
    for card in dashboard_links(ctx, DashboardLink::Card, dashboard).await? {
        any |= linked_permitted(ctx, "Number Card", &card).await?;
    }
    Ok(any)
}

/// `DeskViews.get_allowed_dashboards()` (builder, session user).
pub async fn allowed_dashboards(ctx: &mut Ctx) -> FrappeResult<Vec<AllowedDashboard>> {
    let args = ExecuteArgs::new().set("fields", json!(["name", "module"]));
    let rows = match (DatabaseQuery {
        doctype: "Dashboard",
    })
    .execute_dicts(&mut karat_perm::PermEnv::new(ctx, None), &args)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            let mut e = karat_core::FrappeError::from(e);
            if karat_perm::hooks::desk::is_permission_error(&e) {
                // `except frappe.PermissionError: frappe.clear_last_message(); return []`.
                ctx.absorb_pending_message(&mut e);
                ctx.clear_last_message();
                return Ok(Vec::new());
            }
            return Err(e);
        }
    };
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let dashboards: Vec<AllowedDashboard> = rows
        .iter()
        .map(|r| AllowedDashboard {
            name: r.get("name").map(py_str).unwrap_or_default(),
            module: match r.get("module") {
                None | Some(Value::Null) => None,
                Some(v) => Some(py_str(v)),
            },
        })
        .collect();
    let names: Vec<&str> = dashboards.iter().map(|d| d.name.as_str()).collect();
    let mut filled: Vec<String> = Vec::new();
    for child in ["Dashboard Chart Link", "Number Card Link"] {
        let args = ExecuteArgs::new()
            .set(
                "filters",
                json!({"parenttype": "Dashboard", "parent": ["in", names]}),
            )
            .set("fields", json!(["parent"]))
            .set("limit_page_length", json!(0));
        let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), child, args).await?;
        filled.extend(rows.iter().filter_map(|r| r.get("parent").map(py_str)));
    }
    let mut out = Vec::new();
    for d in dashboards {
        if !filled.contains(&d.name) || dashboard_has_permitted_links(ctx, &d.name).await? {
            out.push(d);
        }
    }
    Ok(out)
}
