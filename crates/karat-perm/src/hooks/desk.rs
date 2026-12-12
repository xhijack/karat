//! Hook permission tujuh DocType navigasi Desk (FR-DESK-6 "permission penuh", `SPEC.md:542`; bagian M4 S-PERM-01,
//! docs/m4/boot.md 2.3 dan 5.1 W8, plan M4 S5a N1) beserta data permission Desk yang dipakai hook dan
//! `karat_desk::nav` (`desk_views.py:_build_user_pages_or_reports`, `permissions.py:get_doctypes_with_read`,
//! `utils/modules.py:get_modules_from_all_apps_for_user`).
//!
//! | DocType | `has_permission` | `permission_query_conditions` |
//! | --- | --- | --- |
//! | Workspace | `desk/doctype/workspace/workspace.py:has_permission` | `workspace.py:get_permission_query_conditions` |
//! | Dock | `desk/doctype/dock/dock.py:has_permission` | `dock.py:get_permission_query_conditions` |
//! | Custom Sidebar | `desk/doctype/custom_sidebar/custom_sidebar.py:has_permission` | `custom_sidebar.py:get_permission_query_conditions` |
//! | Dashboard | - | `desk/doctype/dashboard/dashboard.py:get_permission_query_conditions` |
//! | Dashboard Chart | `desk/doctype/dashboard_chart/dashboard_chart.py:has_permission` | `dashboard_chart.py:get_permission_query_conditions` |
//! | Number Card | `desk/doctype/number_card/number_card.py:has_permission` | `number_card.py:get_permission_query_conditions` |
//! | Dashboard Settings | `desk/doctype/dashboard_settings/dashboard_settings.py:has_permission` | `dashboard_settings.py:get_permission_query_conditions` |
//!
//! Kondisi string SQL upstream menjadi `sea_query::Condition` dengan nilai bind (D-6), dengan kualifikasi kolom
//! seperti teks upstream: string tangan Workspace/Dock/Custom Sidebar/Dashboard/Dashboard Chart/Dashboard Settings
//! menulis `` `tab<DocType>`.`kolom` ``, sedangkan Number Card dirender pypika `get_sql(quote_char="`")` tanpa
//! namespace (`` `type` ``, `` `report_name` ``).
//!
//! Bug upstream yang ditiru (docs/m4/boot.md bagian 6 butir 10): `isin([])` pypika menulis `IN ()`, yang ditolak
//! parser MariaDB dengan 1064 `ProgrammingError`. PQC Number Card untuk user tanpa report yang diizinkan
//! menghasilkan `` `report_name` IN () ``, jadi `GET /api/resource/Number Card` oracle 500. Di fixture v4 cabang ini
//! tidak tercapai lewat HTTP: semua user uji memegang KT User, dan `kt4-report-norole` tanpa Has Role tetap diizinkan
//! (`desk_views.py: DeskViews._build_user_pages_or_reports`, cabang `rows_with_no_roles`), sehingga skenario
//! `read/perm/desk_doctypes_*` menjawab 200 (review G1 A-3/D-1). Cabang `IN ()` diuji `tests/perm_db.rs:
//! number_card_tanpa_report_diizinkan_1064` (semua report dinonaktifkan di transaksi yang di-rollback; golden bench
//! console oracle). Karat mengirim teks `IN ()` yang sama ke MariaDB (teks statis tanpa nilai klien, D-6 aman),
//! sehingga kelas, kode, dan pesan sampai awal teks `near '...'` sama; sisa teks `near` mengikuti DEV-23. Daftar
//! kosong di PQC Dashboard Chart upstream menjadi literal `False` (bukan `IN ()`), dan itu juga ditiru.

use super::{col, text};
use crate::query::PermEnv;
use crate::{ADMINISTRATOR, HasPerm, roles, sql};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_db::query::{DatabaseQuery, ExecuteArgs};
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Alias, Condition, Expr, ExprTrait, Func, Query, SelectStatement};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::sync::Arc;

const WORKSPACE_HAS_PERMISSION: &str = "frappe.desk.doctype.workspace.workspace.has_permission";
const WORKSPACE_QUERY: &str =
    "frappe.desk.doctype.workspace.workspace.get_permission_query_conditions";
const DOCK_HAS_PERMISSION: &str = "frappe.desk.doctype.dock.dock.has_permission";
const DOCK_QUERY: &str = "frappe.desk.doctype.dock.dock.get_permission_query_conditions";
const CUSTOM_SIDEBAR_HAS_PERMISSION: &str =
    "frappe.desk.doctype.custom_sidebar.custom_sidebar.has_permission";
const CUSTOM_SIDEBAR_QUERY: &str =
    "frappe.desk.doctype.custom_sidebar.custom_sidebar.get_permission_query_conditions";
const DASHBOARD_QUERY: &str =
    "frappe.desk.doctype.dashboard.dashboard.get_permission_query_conditions";
const DASHBOARD_CHART_HAS_PERMISSION: &str =
    "frappe.desk.doctype.dashboard_chart.dashboard_chart.has_permission";
const DASHBOARD_CHART_QUERY: &str =
    "frappe.desk.doctype.dashboard_chart.dashboard_chart.get_permission_query_conditions";
const NUMBER_CARD_HAS_PERMISSION: &str =
    "frappe.desk.doctype.number_card.number_card.has_permission";
const NUMBER_CARD_QUERY: &str =
    "frappe.desk.doctype.number_card.number_card.get_permission_query_conditions";
const DASHBOARD_SETTINGS_HAS_PERMISSION: &str =
    "frappe.desk.doctype.dashboard_settings.dashboard_settings.has_permission";
const DASHBOARD_SETTINGS_QUERY: &str =
    "frappe.desk.doctype.dashboard_settings.dashboard_settings.get_permission_query_conditions";

/// Path manifest `has_permission` yang di-port modul ini.
pub const PORTED_HAS_PERMISSION: [&str; 6] = [
    WORKSPACE_HAS_PERMISSION,
    DOCK_HAS_PERMISSION,
    CUSTOM_SIDEBAR_HAS_PERMISSION,
    DASHBOARD_CHART_HAS_PERMISSION,
    NUMBER_CARD_HAS_PERMISSION,
    DASHBOARD_SETTINGS_HAS_PERMISSION,
];

/// Path manifest `permission_query_conditions` yang di-port modul ini.
pub const PORTED_QUERY: [&str; 7] = [
    WORKSPACE_QUERY,
    DOCK_QUERY,
    CUSTOM_SIDEBAR_QUERY,
    DASHBOARD_QUERY,
    DASHBOARD_CHART_QUERY,
    NUMBER_CARD_QUERY,
    DASHBOARD_SETTINGS_QUERY,
];

/// Implementasi `has_permission` modul ini untuk `path` manifest (None = bukan milik modul ini).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    Some(match path {
        WORKSPACE_HAS_PERMISSION => workspace_has_permission,
        DOCK_HAS_PERMISSION => dock_has_permission,
        CUSTOM_SIDEBAR_HAS_PERMISSION => custom_sidebar_has_permission,
        DASHBOARD_CHART_HAS_PERMISSION => dashboard_chart_has_permission,
        NUMBER_CARD_HAS_PERMISSION => number_card_has_permission,
        DASHBOARD_SETTINGS_HAS_PERMISSION => dashboard_settings_has_permission,
        _ => return None,
    })
}

/// Implementasi `permission_query_conditions` modul ini untuk `path` manifest (None = bukan milik modul ini).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    Some(match path {
        WORKSPACE_QUERY => workspace_query,
        DOCK_QUERY => dock_query,
        CUSTOM_SIDEBAR_QUERY => custom_sidebar_query,
        DASHBOARD_QUERY => dashboard_query,
        DASHBOARD_CHART_QUERY => dashboard_chart_query,
        NUMBER_CARD_QUERY => number_card_query,
        DASHBOARD_SETTINGS_QUERY => dashboard_settings_query,
        _ => return None,
    })
}

/// Role pengurus navigasi (`workspace.py:is_workspace_manager`).
pub const WORKSPACE_MANAGER: &str = "Workspace Manager";
const SYSTEM_MANAGER: &str = "System Manager";
/// `custom_sidebar/address.py:DEFAULT_EDITOR_ROLES`.
const DEFAULT_EDITOR_ROLES: [&str; 1] = [WORKSPACE_MANAGER];

/// `user or frappe.session.user` (Karat memberi `""` untuk `None`).
fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

async fn has_role(ctx: &mut Ctx, user: &str, role: &str) -> FrappeResult<bool> {
    Ok(roles::get_roles(ctx, user).await?.iter().any(|r| r == role))
}

/// `workspace.py:is_workspace_manager(user)`: `"Workspace Manager" in frappe.get_roles(user)`.
pub async fn is_workspace_manager(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    let user = user_or_session(ctx, user);
    has_role(ctx, &user, WORKSPACE_MANAGER).await
}

/// `Administrator` atau punya role System Manager (cabang awal hook Dashboard/Number Card).
async fn is_admin_or_system_manager(ctx: &mut Ctx, user: &str) -> FrappeResult<bool> {
    Ok(user == ADMINISTRATOR || has_role(ctx, user, SYSTEM_MANAGER).await?)
}

/// Field teks yang truthy (bukan None dan bukan `""`).
fn truthy_text(doc: &Document, field: &str) -> Option<String> {
    text(doc, field).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------------------------------------------
// Workspace, Dock, Custom Sidebar
// ---------------------------------------------------------------------------------------------------------------

/// `workspace.py:has_permission`: `bool(doc.public or not doc.for_user or doc.for_user == user or
/// is_workspace_manager(user))`.
pub fn workspace_allows(doc: &Document, user: &str, workspace_manager: bool) -> bool {
    let for_user = truthy_text(doc, "for_user");
    karat_core::meta::value_truthy(doc.get("public"))
        || for_user.is_none()
        || for_user.as_deref() == Some(user)
        || workspace_manager
}

fn workspace_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let for_user = truthy_text(doc, "for_user");
        // Evaluasi pendek `or` Python: `is_workspace_manager` hanya dipanggil bila tiga syarat awal gagal.
        if karat_core::meta::value_truthy(doc.get("public"))
            || for_user.is_none()
            || for_user.as_deref() == Some(user.as_str())
        {
            return Ok(true);
        }
        let wm = is_workspace_manager(ctx, &user).await?;
        Ok(workspace_allows(doc, &user, wm))
    })
}

/// `workspace.py:get_permission_query_conditions`: Workspace Manager `""`; lain `` (`tabWorkspace`.`public` = 1 or
/// ifnull(`tabWorkspace`.`for_user`, '') = '' or `tabWorkspace`.`for_user` = <user>) ``.
pub fn workspace_condition(user: &str) -> PermCond {
    PermCond::Expr(
        Condition::any()
            .add(col("Workspace", "public").eq(1))
            .add(Expr::expr(Func::if_null(col("Workspace", "for_user"), "")).eq(""))
            .add(col("Workspace", "for_user").eq(user)),
    )
}

fn workspace_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if is_workspace_manager(ctx, &user).await? {
            return Ok(None);
        }
        Ok(Some(workspace_condition(&user)))
    })
}

/// `dock.py:has_permission`: Administrator atau Workspace Manager; lain `bool(doc.user) and doc.user == user`.
fn dock_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR || is_workspace_manager(ctx, &user).await? {
            return Ok(true);
        }
        Ok(truthy_text(doc, "user").as_deref() == Some(user.as_str()))
    })
}

/// Kondisi layer milik `user` sendiri (`` `tabDock`.`user` = <user> ``, `` `tabCustom Sidebar`.`user` = <user> ``).
pub fn own_layer_condition(doctype: &str, user: &str) -> PermCond {
    PermCond::Expr(Condition::all().add(col(doctype, "user").eq(user)))
}

/// PQC `dock.py`/`custom_sidebar.py`: Administrator atau Workspace Manager `""`; lain [`own_layer_condition`].
async fn layer_query(ctx: &mut Ctx, user: &str, doctype: &str) -> FrappeResult<Option<PermCond>> {
    let user = user_or_session(ctx, user);
    if user == ADMINISTRATOR || is_workspace_manager(ctx, &user).await? {
        return Ok(None);
    }
    Ok(Some(own_layer_condition(doctype, &user)))
}

fn dock_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(layer_query(ctx, user, "Dock"))
}

fn custom_sidebar_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(layer_query(ctx, user, "Custom Sidebar"))
}

/// `custom_sidebar/address.py:SidebarAddress.editor_roles` untuk `site_address(layer)`: role `Has Role`
/// (`parenttype` Sidebar, `parentfield` `editor_roles`) dokumen `layer.sidebar`, atau
/// [`DEFAULT_EDITOR_ROLES`] bila sidebar kosong atau tanpa baris.
async fn sidebar_editor_roles(ctx: &mut Ctx, sidebar: Option<&str>) -> FrappeResult<Vec<String>> {
    let mut found = Vec::new();
    if let Some(sidebar) = sidebar {
        // `frappe.get_all("Has Role", filters=..., pluck="role")`: urutan default tidak memengaruhi irisan.
        found = sql::pluck(
            ctx,
            "SELECT `role` FROM `tabHas Role` WHERE `parenttype` = 'Sidebar' AND `parent` = ? \
             AND `parentfield` = 'editor_roles'",
            &[Value::from(sidebar)],
        )
        .await?;
    }
    if found.is_empty() {
        found = DEFAULT_EDITOR_ROLES
            .iter()
            .map(|r| (*r).to_owned())
            .collect();
    }
    Ok(found)
}

/// `custom_sidebar.py:has_permission`: layer situs (`not doc.user`) -> `site_address(doc).is_site_editor(user)`
/// (Administrator, atau role editor sidebar beririsan dengan role user); layer user -> Administrator, Workspace
/// Manager, atau `doc.user == user`.
fn custom_sidebar_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let Some(owner) = truthy_text(doc, "user") else {
            if user == ADMINISTRATOR {
                return Ok(true);
            }
            let sidebar = truthy_text(doc, "sidebar");
            let editors = sidebar_editor_roles(ctx, sidebar.as_deref()).await?;
            let mine = roles::get_roles(ctx, &user).await?;
            return Ok(editors.iter().any(|r| mine.contains(r)));
        };
        Ok(user == ADMINISTRATOR || is_workspace_manager(ctx, &user).await? || owner == user)
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Dashboard, Dashboard Chart, Number Card, Dashboard Settings
// ---------------------------------------------------------------------------------------------------------------

/// Baris `utils/modules.py:get_modules_from_app(app)`: `module_name` dan `app`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppModule {
    pub module_name: String,
    pub app: String,
}

/// `core/doctype/user/user.py:User.get_blocked_modules` atas `frappe.get_cached_doc("User", user)` (baris
/// `Block Module` urut `idx`). User tidak ada: daftar kosong (upstream `DoesNotExistError` tidak tercapai dari
/// sesi yang sah).
pub async fn blocked_modules(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    sql::pluck(
        ctx,
        "SELECT `module` FROM `tabBlock Module` WHERE `parent` = ? AND `parenttype` = 'User' \
         AND `parentfield` = 'block_modules' ORDER BY `idx` ASC",
        &[Value::from(user)],
    )
    .await
}

/// `utils/modules.py:get_modules_from_all_apps()`: `get_all("Module Def", filters={"app_name": app},
/// fields=["module_name", "app_name as app"])` per app terpasang (urutan `get_installed_apps`).
pub async fn modules_from_all_apps(ctx: &mut Ctx) -> FrappeResult<Vec<AppModule>> {
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let order = sql::default_order(ctx, "Module Def").await?;
    let mut out = Vec::new();
    for app in installed.iter() {
        let mut stmt = Query::select()
            .column("module_name")
            .expr_as(Expr::col("app_name"), Alias::new("app"))
            .from(sql::table("Module Def"))
            .and_where(Expr::col("app_name").eq(app.as_str()))
            .to_owned();
        sql::order_by(&mut stmt, order.clone());
        for r in karat_db::qb::select(&mut ctx.db, &stmt).await? {
            out.push(AppModule {
                module_name: r.get("module_name").map(sql::py_str).unwrap_or_default(),
                app: r.get("app").map(sql::py_str).unwrap_or_default(),
            });
        }
    }
    Ok(out)
}

/// `utils/modules.py:get_modules_from_all_apps_for_user(user)`: modul semua app kecuali yang di-block user
/// (`get_visible_modules`).
pub async fn modules_from_all_apps_for_user(
    ctx: &mut Ctx,
    user: &str,
) -> FrappeResult<Vec<AppModule>> {
    let user = user_or_session(ctx, user);
    let all = modules_from_all_apps(ctx).await?;
    let blocked = blocked_modules(ctx, &user).await?;
    Ok(all
        .into_iter()
        .filter(|m| !blocked.contains(&m.module_name))
        .collect())
}

/// `permissions.py:get_doctypes_with_read(user)`: `parent` baris `get_valid_perms(user=user)` ber-`read`
/// (`list(set(...))`; urutan set Python tidak stabil antar proses, Karat memakai urutan kemunculan pertama).
pub async fn doctypes_with_read(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    let user = user_or_session(ctx, user);
    let roles = roles::get_roles(ctx, &user).await?;
    let mut out: Vec<String> = Vec::new();
    for p in valid_perms(ctx, &roles).await? {
        let parent = p.get("parent").map(sql::py_str).unwrap_or_default();
        if !parent.is_empty()
            && parent != "None"
            && karat_core::meta::value_truthy(p.get("read"))
            && !out.contains(&parent)
        {
            out.push(parent);
        }
    }
    Ok(out)
}

/// `permissions.py:get_perms_for(roles, perm_doctype)`: kolom `parent` dan `read` baris permlevel 0, docstatus 0,
/// role dalam `roles` (hanya dua kolom itu yang dibaca `get_doctypes_with_read`).
async fn perms_for(
    ctx: &mut Ctx,
    perm_doctype: &str,
    roles: &[String],
) -> FrappeResult<Vec<karat_db::Row>> {
    if roles.is_empty() {
        return Ok(Vec::new());
    }
    let order = sql::default_order(ctx, perm_doctype).await?;
    let mut stmt = Query::select()
        .columns(["parent", "read"])
        .from(sql::table(perm_doctype))
        .and_where(Expr::col("permlevel").eq(0))
        .and_where(Expr::col("docstatus").eq(0))
        .and_where(Expr::col("role").is_in(roles.iter().map(String::as_str)))
        .to_owned();
    sql::order_by(&mut stmt, order);
    Ok(karat_db::qb::select(&mut ctx.db, &stmt).await?)
}

/// `permissions.py:get_valid_perms(user=user)` tanpa doctype: Custom DocPerm, lalu DocPerm untuk DocType tanpa
/// Custom DocPerm (`get_doctypes_with_custom_docperms`).
async fn valid_perms(ctx: &mut Ctx, roles: &[String]) -> FrappeResult<Vec<karat_db::Row>> {
    let perms = perms_for(ctx, "DocPerm", roles).await?;
    let mut custom = perms_for(ctx, "Custom DocPerm", roles).await?;
    let stmt = Query::select()
        .distinct()
        .column("parent")
        .from(sql::table("Custom DocPerm"))
        .to_owned();
    let with_custom: Vec<String> = karat_db::qb::select(&mut ctx.db, &stmt)
        .await?
        .iter()
        .filter_map(|r| r.get("parent").map(sql::py_str))
        .collect();
    for p in perms {
        let parent = p.get("parent").map(sql::py_str).unwrap_or_default();
        if !with_custom.contains(&parent) {
            custom.push(p);
        }
    }
    Ok(custom)
}

/// Cache `@frappe.request_cache` per request untuk data permission Desk (kunci user).
#[derive(Debug, Default)]
struct DeskPermCache {
    doctypes_with_read: HashMap<String, Arc<Vec<String>>>,
    report_names: HashMap<String, Arc<Vec<String>>>,
}

/// `permissions.py:get_cached_doctypes_with_read(user)` (`@frappe.request_cache`).
pub async fn cached_doctypes_with_read(
    ctx: &mut Ctx,
    user: &str,
) -> FrappeResult<Arc<Vec<String>>> {
    let user = user_or_session(ctx, user);
    if let Some(v) = ctx
        .ext
        .get::<DeskPermCache>()
        .and_then(|c| c.doctypes_with_read.get(&user).cloned())
    {
        return Ok(v);
    }
    let v = Arc::new(doctypes_with_read(ctx, &user).await?);
    let value = Arc::clone(&v);
    cache_write(ctx, |c| {
        c.doctypes_with_read.insert(user, value);
    });
    Ok(v)
}

/// Tulis cache request (dibuat bila belum ada).
fn cache_write(ctx: &mut Ctx, f: impl FnOnce(&mut DeskPermCache)) {
    match ctx.ext.get_mut::<DeskPermCache>() {
        Some(c) => f(c),
        None => {
            let mut c = DeskPermCache::default();
            f(&mut c);
            ctx.ext.insert(c);
        }
    }
}

/// Parent `_build_user_pages_or_reports`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrReport {
    Page,
    Report,
}

impl PageOrReport {
    fn doctype(self) -> &'static str {
        match self {
            PageOrReport::Page => "Page",
            PageOrReport::Report => "Report",
        }
    }

    /// `customRole[parent.lower()]`.
    fn custom_role_field(self) -> &'static str {
        match self {
            PageOrReport::Page => "page",
            PageOrReport::Report => "report",
        }
    }
}

/// Kolom `columns` upstream (`(report.name.as_("title"), report.ref_doctype, report.report_type, report.module)`
/// atau `(page.title.as_("title"), page.module, page.system_page, page.shared_page)`).
fn add_columns(stmt: &mut SelectStatement, parent: PageOrReport, table: &str) {
    let c = |f: &str| Expr::col((Alias::new(table), Alias::new(f)));
    match parent {
        PageOrReport::Report => {
            stmt.expr_as(c("name"), Alias::new("title"))
                .expr(c("ref_doctype"))
                .expr(c("report_type"))
                .expr(c("module"));
        }
        PageOrReport::Page => {
            stmt.expr_as(c("title"), Alias::new("title"))
                .expr(c("module"))
                .expr(c("system_page"))
                .expr(c("shared_page"));
        }
    }
}

/// `shell_flags(row)`: hanya flag `system_page`/`shared_page` yang truthy, bernilai 1.
fn shell_flags(row: &karat_db::Row, entry: &mut Map<String, Json>) {
    for flag in ["system_page", "shared_page"] {
        if karat_core::meta::value_truthy(row.get(flag)) {
            entry.insert(flag.to_owned(), json!(1));
        }
    }
}

fn json_of(row: &karat_db::Row, key: &str) -> Json {
    row.get(key).map_or(Json::Null, Value::to_json)
}

/// `desk_views.py:DeskViews._build_user_pages_or_reports(parent, user)`: tiga query (Custom Role, role standar,
/// tanpa role) dengan aturan "yang pertama menang"; untuk Report disaring `has_permission("Report")` dan
/// `frappe.get_list("Report", ...)` atas nama user (kolom `report_type` disisipkan, report yang tidak lolos dibuang).
/// Urutan entri = urutan hasil query (urutan key JSON boot, D-11), jadi bentuk SQL mengikuti pypika upstream.
pub async fn user_pages_or_reports(
    ctx: &mut Ctx,
    parent: PageOrReport,
    user: &str,
) -> FrappeResult<IndexMap<String, Map<String, Json>>> {
    let user = user_or_session(ctx, user);
    let roles = roles::get_roles(ctx, &user).await?;
    let is_report = parent == PageOrReport::Report;
    let parent_table = karat_db::table_name(parent.doctype());
    let field = parent.custom_role_field();
    let role_values: Vec<&str> = roles.iter().map(String::as_str).collect();
    let cr = |f: &str| Expr::col((Alias::new("tabCustom Role"), Alias::new(f)));
    let hr = |f: &str| Expr::col((Alias::new("tabHas Role"), Alias::new(f)));
    let pt = |f: &str| Expr::col((Alias::new(parent_table.as_str()), Alias::new(f)));
    let exclude_disabled = |stmt: &mut SelectStatement, qualified: bool| {
        if is_report {
            let disabled = if qualified {
                pt("disabled")
            } else {
                Expr::col("disabled")
            };
            stmt.and_where(disabled.eq(0));
        }
    };

    let mut has_role: IndexMap<String, Map<String, Json>> = IndexMap::new();

    // Halaman/report dengan Custom Role.
    let mut stmt = Query::select()
        .expr_as(cr(field), Alias::new("name"))
        .expr(cr("modified"))
        .expr(cr("ref_doctype"))
        .to_owned();
    add_columns(&mut stmt, parent, &parent_table);
    stmt.from(Alias::new("tabCustom Role"))
        .from(Alias::new("tabHas Role"))
        .from(Alias::new(parent_table.as_str()))
        .and_where(hr("parent").equals((Alias::new("tabCustom Role"), Alias::new("name"))))
        .and_where(pt("name").equals((Alias::new("tabCustom Role"), Alias::new(field))))
        .and_where(cr(field).is_not_null())
        .and_where(hr("role").is_in(role_values.iter().copied()));
    exclude_disabled(&mut stmt, true);
    for p in karat_db::qb::select(&mut ctx.db, &stmt).await? {
        let name = p.get("name").map(sql::py_str).unwrap_or_default();
        let mut entry = Map::new();
        entry.insert("modified".into(), json_of(&p, "modified"));
        entry.insert("title".into(), json_of(&p, "title"));
        entry.insert("ref_doctype".into(), json_of(&p, "ref_doctype"));
        entry.insert("module".into(), json_of(&p, "module"));
        shell_flags(&p, &mut entry);
        has_role.insert(name, entry);
    }

    // Role standar (DISTINCT tanpa ORDER BY; urutan mengikuti rencana MariaDB atas SQL yang sama).
    let subq = Query::select()
        .column(Alias::new(field))
        .from(Alias::new("tabCustom Role"))
        .and_where(Expr::col(Alias::new(field)).is_not_null())
        .to_owned();
    let mut stmt = Query::select()
        .distinct()
        .expr_as(pt("name"), Alias::new("name"))
        .expr(pt("modified"))
        .to_owned();
    add_columns(&mut stmt, parent, &parent_table);
    stmt.from(Alias::new("tabHas Role"))
        .from(Alias::new(parent_table.as_str()))
        .and_where(hr("role").is_in(role_values.iter().copied()))
        .and_where(hr("parent").equals((Alias::new(parent_table.as_str()), Alias::new("name"))))
        .and_where(pt("name").not_in_subquery(subq));
    exclude_disabled(&mut stmt, true);
    for p in karat_db::qb::select(&mut ctx.db, &stmt).await? {
        let name = p.get("name").map(sql::py_str).unwrap_or_default();
        if has_role.contains_key(&name) {
            continue;
        }
        let mut entry = Map::new();
        entry.insert("modified".into(), json_of(&p, "modified"));
        entry.insert("title".into(), json_of(&p, "title"));
        entry.insert("module".into(), json_of(&p, "module"));
        shell_flags(&p, &mut entry);
        if is_report {
            entry.insert("ref_doctype".into(), json_of(&p, "ref_doctype"));
        }
        has_role.insert(name, entry);
    }

    // Tanpa role: `(SELECT COUNT(*) FROM tabHas Role WHERE parent = tab<Parent>.name) = 0`.
    let no_of_roles = Query::select()
        .expr(Func::count(Expr::cust("*")))
        .from(Alias::new("tabHas Role"))
        .and_where(hr("parent").equals((Alias::new(parent_table.as_str()), Alias::new("name"))))
        .to_owned();
    let mut stmt = Query::select().column("name").column("modified").to_owned();
    add_columns(&mut stmt, parent, &parent_table);
    stmt.from(Alias::new(parent_table.as_str()))
        .and_where(Expr::from(no_of_roles).eq(0));
    exclude_disabled(&mut stmt, false);
    for r in karat_db::qb::select(&mut ctx.db, &stmt).await? {
        let name = r.get("name").map(sql::py_str).unwrap_or_default();
        if has_role.contains_key(&name) {
            continue;
        }
        let mut entry = Map::new();
        entry.insert("modified".into(), json_of(&r, "modified"));
        entry.insert("title".into(), json_of(&r, "title"));
        entry.insert("module".into(), json_of(&r, "module"));
        shell_flags(&r, &mut entry);
        if is_report {
            entry.insert("ref_doctype".into(), json_of(&r, "ref_doctype"));
        }
        has_role.insert(name, entry);
    }

    if is_report {
        let allowed =
            crate::has_permission(ctx, HasPerm::new("Report", "read").user(&user).quiet()).await?;
        if !allowed {
            return Ok(IndexMap::new());
        }
        let keys: Vec<Json> = has_role.keys().map(|k| Json::String(k.clone())).collect();
        let args = ExecuteArgs::new()
            .set("fields", json!(["name", "report_type"]))
            .set("filters", json!({"name": ["in", keys]}))
            .set("ignore_ifnull", json!(true));
        let rows = {
            let mut env = PermEnv::new(ctx, Some(&user));
            DatabaseQuery { doctype: "Report" }
                .execute_dicts(&mut env, &args)
                .await
                .map_err(FrappeError::from)?
        };
        let mut permitted = Vec::with_capacity(rows.len());
        for report in rows {
            let name = report.get("name").map(sql::py_str).unwrap_or_default();
            if let Some(entry) = has_role.get_mut(&name) {
                entry.insert("report_type".into(), json_of(&report, "report_type"));
            }
            permitted.push(name);
        }
        has_role.retain(|name, _| permitted.contains(name));
    }
    Ok(has_role)
}

/// `DeskViews.get_allowed_report_names(user=user)`: nama report yang diizinkan (`cstr`, tanpa nama kosong).
pub async fn allowed_report_names(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    Ok(user_pages_or_reports(ctx, PageOrReport::Report, user)
        .await?
        .into_keys()
        .filter(|k| !k.is_empty())
        .collect())
}

/// `DeskViews.get_cached_allowed_report_names(user)` (`@frappe.request_cache`).
pub async fn cached_allowed_report_names(
    ctx: &mut Ctx,
    user: &str,
) -> FrappeResult<Arc<Vec<String>>> {
    let user = user_or_session(ctx, user);
    if let Some(v) = ctx
        .ext
        .get::<DeskPermCache>()
        .and_then(|c| c.report_names.get(&user).cloned())
    {
        return Ok(v);
    }
    let v = Arc::new(allowed_report_names(ctx, &user).await?);
    let value = Arc::clone(&v);
    cache_write(ctx, |c| {
        c.report_names.insert(user, value);
    });
    Ok(v)
}

/// `pypika` `Term.isin(values)` tanpa namespace: daftar kosong ditulis `IN ()` apa adanya (MariaDB 1064).
fn isin_bare(column: &'static str, values: &[String]) -> Expr {
    if values.is_empty() {
        return Expr::cust(match column {
            "report_name" => "`report_name` IN ()",
            "document_type" => "`document_type` IN ()",
            _ => "`module` IN ()",
        });
    }
    Expr::col(column).is_in(values.iter().map(String::as_str))
}

/// `number_card.py:get_permission_query_conditions` (pypika, tanpa namespace):
/// `((type='Report' AND report_name IN reports) OR (type='Custom' AND document_type IN doctypes) OR
/// (type='Document Type' AND document_type IN doctypes)) AND (module IN modules OR module IS NULL OR module='')`.
pub fn number_card_condition(
    reports: &[String],
    doctypes: &[String],
    modules: &[String],
) -> PermCond {
    let kinds = Condition::any()
        .add(
            Condition::all()
                .add(Expr::col("type").eq("Report"))
                .add(isin_bare("report_name", reports)),
        )
        .add(
            Condition::all()
                .add(Expr::col("type").eq("Custom"))
                .add(isin_bare("document_type", doctypes)),
        )
        .add(
            Condition::all()
                .add(Expr::col("type").eq("Document Type"))
                .add(isin_bare("document_type", doctypes)),
        );
    let module = Condition::any()
        .add(isin_bare("module", modules))
        .add(Expr::col("module").is_null())
        .add(Expr::col("module").eq(""));
    PermCond::Expr(Condition::all().add(kinds).add(module))
}

fn number_card_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if is_admin_or_system_manager(ctx, &user).await? {
            return Ok(None);
        }
        let reports = allowed_report_names(ctx, &user).await?;
        let doctypes = doctypes_with_read(ctx, &user).await?;
        let modules: Vec<String> = modules_from_all_apps_for_user(ctx, &user)
            .await?
            .into_iter()
            .map(|m| m.module_name)
            .collect();
        Ok(Some(number_card_condition(&reports, &doctypes, &modules)))
    })
}

/// `number_card.py:has_permission(doc, ptype, user)`.
fn number_card_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if is_admin_or_system_manager(ctx, &user).await? {
            return Ok(true);
        }
        let kind = text(doc, "type");
        match kind.as_deref() {
            Some("Report") => {
                let report = text(doc, "report_name");
                let names = cached_allowed_report_names(ctx, &user).await?;
                if report.is_some_and(|r| names.contains(&r)) {
                    return Ok(true);
                }
            }
            Some("Custom" | "Document Type") => {
                let dt = text(doc, "document_type");
                let names = cached_doctypes_with_read(ctx, &user).await?;
                if dt.is_some_and(|d| names.contains(&d)) {
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    })
}

/// Literal `False` yang ditulis upstream untuk kondisi kosong PQC Dashboard Chart.
fn sql_false() -> Expr {
    Expr::cust("False")
}

/// `dashboard_chart.py:get_permission_query_conditions` (string tangan, kolom berkualifikasi):
/// `((chart_type in ('Count','Sum','Average','Group By') and <doctype>) or (chart_type = 'Report' and <report>))
/// and (<module>)`, dengan kondisi daftar kosong menjadi `False`.
pub fn dashboard_chart_condition(
    doctypes: &[String],
    reports: &[String],
    modules: &[String],
) -> PermCond {
    const DT: &str = "Dashboard Chart";
    let doctype_condition = if doctypes.is_empty() {
        sql_false()
    } else {
        col(DT, "document_type").is_in(doctypes.iter().map(String::as_str))
    };
    let report_condition = if reports.is_empty() {
        sql_false()
    } else {
        col(DT, "report_name").is_in(reports.iter().map(String::as_str))
    };
    let module_condition: Condition = if modules.is_empty() {
        Condition::all().add(sql_false())
    } else {
        Condition::any()
            .add(col(DT, "module").is_in(modules.iter().map(String::as_str)))
            .add(col(DT, "module").is_null())
    };
    let kinds = Condition::any()
        .add(
            Condition::all()
                .add(col(DT, "chart_type").is_in(["Count", "Sum", "Average", "Group By"]))
                .add(doctype_condition),
        )
        .add(
            Condition::all()
                .add(col(DT, "chart_type").eq("Report"))
                .add(report_condition),
        );
    PermCond::Expr(Condition::all().add(kinds).add(module_condition))
}

fn dashboard_chart_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR || has_role(ctx, &user, SYSTEM_MANAGER).await? {
            return Ok(None);
        }
        // `frappe.permissions.get_doctypes_with_read()` tanpa `user`: session user, bukan argumen hook.
        let session = ctx.user.clone();
        let doctypes = doctypes_with_read(ctx, &session).await?;
        let reports = allowed_report_names(ctx, &user).await?;
        let modules: Vec<String> = modules_from_all_apps_for_user(ctx, &user)
            .await?
            .into_iter()
            .map(|m| m.module_name)
            .collect();
        Ok(Some(dashboard_chart_condition(
            &doctypes, &reports, &modules,
        )))
    })
}

/// Baris child `roles` Dashboard Chart: dari dokumen bila sudah dimuat penuh, selain itu dibaca seperti
/// `LazyDocument` (`Has Role`, `parentfield` `roles`, urut `idx`).
async fn chart_roles(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Vec<String>> {
    if let Some(rows) = doc.children.get("roles") {
        return Ok(rows.iter().filter_map(|r| text(r, "role")).collect());
    }
    let name = text(doc, "name").unwrap_or_default();
    sql::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'Dashboard Chart' \
         AND `parentfield` = 'roles' ORDER BY `idx` ASC",
        &[Value::from(name.as_str())],
    )
    .await
}

/// `dashboard_chart.py:has_permission(doc, ptype, user)`: System Manager; bila `doc.roles` ada, irisan role
/// (tanpa jatuh ke cabang lain); chart Report -> `report_name` di report yang diizinkan; lain -> `document_type`
/// di DocType ber-read.
fn dashboard_chart_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let mine = roles::get_roles(ctx, &user).await?;
        if mine.iter().any(|r| r == SYSTEM_MANAGER) {
            return Ok(true);
        }
        let allowed = chart_roles(ctx, doc).await?;
        if !allowed.is_empty() {
            return Ok(allowed.iter().any(|r| mine.contains(r)));
        }
        if text(doc, "chart_type").as_deref() == Some("Report") {
            let report = text(doc, "report_name");
            let names = cached_allowed_report_names(ctx, &user).await?;
            return Ok(report.is_some_and(|r| names.contains(&r)));
        }
        let dt = text(doc, "document_type");
        let names = cached_doctypes_with_read(ctx, &user).await?;
        Ok(dt.is_some_and(|d| names.contains(&d)))
    })
}

/// `dashboard.py:get_permission_query_conditions`: Administrator/System Manager None; lain
/// `` (`tabDashboard`.`module` in (<modul>) or ifnull(`tabDashboard`.`module`, '') = '') ``, atau hanya bagian
/// `ifnull` bila user tidak punya modul.
pub fn dashboard_condition(modules: &[String]) -> PermCond {
    let module_not_set = Expr::expr(Func::if_null(col("Dashboard", "module"), "")).eq("");
    if modules.is_empty() {
        return PermCond::Expr(Condition::all().add(module_not_set));
    }
    PermCond::Expr(
        Condition::any()
            .add(col("Dashboard", "module").is_in(modules.iter().map(String::as_str)))
            .add(module_not_set),
    )
}

fn dashboard_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if is_admin_or_system_manager(ctx, &user).await? {
            return Ok(None);
        }
        // `get_modules_from_all_apps_for_user()` tanpa argumen: session user.
        let session = ctx.user.clone();
        let modules: Vec<String> = modules_from_all_apps_for_user(ctx, &session)
            .await?
            .into_iter()
            .map(|m| m.module_name)
            .collect();
        Ok(Some(dashboard_condition(&modules)))
    })
}

/// `dashboard_settings.py:has_permission`: `user == "Administrator" or doc.name == user`.
fn dashboard_settings_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        Ok(user == ADMINISTRATOR || doc.name() == Some(user.as_str()))
    })
}

/// `dashboard_settings.py:get_permission_query_conditions`: `` (`tabDashboard Settings`.name = <user>) ``, juga
/// untuk Administrator.
pub fn dashboard_settings_condition(user: &str) -> PermCond {
    PermCond::Expr(Condition::all().add(col("Dashboard Settings", "name").eq(user)))
}

fn dashboard_settings_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        Ok(Some(dashboard_settings_condition(&user)))
    })
}

/// `ExcType` dipakai pemanggil yang menelan `PermissionError` (`get_allowed_dashboards`).
pub fn is_permission_error(err: &FrappeError) -> bool {
    err.exc.is_a(ExcType::PermissionError)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::MysqlQueryBuilder;

    fn render(cond: &PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("bukan Expr");
        };
        Query::select()
            .column("name")
            .from(Alias::new("t"))
            .cond_where(c.clone())
            .to_owned()
            .to_string(MysqlQueryBuilder)
    }

    fn doc(fields: &[(&str, Value)]) -> Document {
        let mut d = Document::new("X");
        for (k, v) in fields {
            d.set(*k, v.clone());
        }
        d
    }

    #[test]
    fn semua_path_terdaftar() {
        for p in PORTED_HAS_PERMISSION {
            assert!(has_permission_hook(p).is_some(), "{p}");
        }
        for p in PORTED_QUERY {
            assert!(query_conditions_hook(p).is_some(), "{p}");
        }
        assert!(has_permission_hook(DASHBOARD_QUERY).is_none());
        assert!(query_conditions_hook("frappe.core.doctype.user.user.has_permission").is_none());
    }

    /// Path hook dari entri dict manifest (string, atau list satu item setelah penggabungan `get_hooks`).
    fn first_path(v: Option<&Json>) -> Option<&str> {
        match v? {
            Json::Array(items) if items.len() == 1 => items[0].as_str(),
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    #[test]
    fn path_cocok_dengan_manifest_frappe() {
        let hooks = karat_sdk::hooks::app_hooks("frappe").expect("manifest frappe");
        let hp = hooks.dict("has_permission").expect("has_permission");
        let pqc = hooks.dict("permission_query_conditions").expect("pqc");
        for (dt, path) in [
            ("Workspace", WORKSPACE_HAS_PERMISSION),
            ("Dock", DOCK_HAS_PERMISSION),
            ("Custom Sidebar", CUSTOM_SIDEBAR_HAS_PERMISSION),
            ("Dashboard Chart", DASHBOARD_CHART_HAS_PERMISSION),
            ("Number Card", NUMBER_CARD_HAS_PERMISSION),
            ("Dashboard Settings", DASHBOARD_SETTINGS_HAS_PERMISSION),
        ] {
            assert_eq!(first_path(hp.get(dt)), Some(path), "{dt}");
        }
        for (dt, path) in [
            ("Workspace", WORKSPACE_QUERY),
            ("Dock", DOCK_QUERY),
            ("Custom Sidebar", CUSTOM_SIDEBAR_QUERY),
            ("Dashboard", DASHBOARD_QUERY),
            ("Dashboard Chart", DASHBOARD_CHART_QUERY),
            ("Number Card", NUMBER_CARD_QUERY),
            ("Dashboard Settings", DASHBOARD_SETTINGS_QUERY),
        ] {
            assert_eq!(first_path(pqc.get(dt)), Some(path), "{dt}");
        }
        assert!(hp.get("Dashboard").is_none());
    }

    #[test]
    fn kondisi_workspace_dan_layer() {
        assert_eq!(
            render(&workspace_condition("u@x")),
            "SELECT `name` FROM `t` WHERE `tabWorkspace`.`public` = 1 OR IFNULL(`tabWorkspace`.`for_user`, '') = '' \
             OR `tabWorkspace`.`for_user` = 'u@x'"
        );
        assert_eq!(
            render(&own_layer_condition("Dock", "u@x")),
            "SELECT `name` FROM `t` WHERE `tabDock`.`user` = 'u@x'"
        );
        assert_eq!(
            render(&dashboard_settings_condition("Administrator")),
            "SELECT `name` FROM `t` WHERE `tabDashboard Settings`.`name` = 'Administrator'"
        );
    }

    #[test]
    fn kondisi_number_card_daftar_kosong_ditulis_in_kosong() {
        let sql = render(&number_card_condition(
            &[],
            &["KT Simple".into()],
            &["Core".into()],
        ));
        assert_eq!(
            sql,
            "SELECT `name` FROM `t` WHERE ((`type` = 'Report' AND (`report_name` IN ())) OR (`type` = 'Custom' AND \
             `document_type` IN ('KT Simple')) OR (`type` = 'Document Type' AND `document_type` IN ('KT Simple'))) \
             AND (`module` IN ('Core') OR `module` IS NULL OR `module` = '')"
        );
        let sql = render(&number_card_condition(&["R".into()], &[], &[]));
        assert!(sql.contains("`document_type` IN ()"), "{sql}");
        assert!(sql.contains("`module` IN ()"), "{sql}");
    }

    #[test]
    fn kondisi_dashboard_chart_daftar_kosong_jadi_false() {
        let sql = render(&dashboard_chart_condition(
            &["Notification Log".into()],
            &[],
            &["Core".into()],
        ));
        assert_eq!(
            sql,
            "SELECT `name` FROM `t` WHERE ((`tabDashboard Chart`.`chart_type` IN ('Count', 'Sum', 'Average', \
             'Group By') AND `tabDashboard Chart`.`document_type` IN ('Notification Log')) OR \
             (`tabDashboard Chart`.`chart_type` = 'Report' AND (False))) AND (`tabDashboard Chart`.`module` IN \
             ('Core') OR `tabDashboard Chart`.`module` IS NULL)"
        );
        let sql = render(&dashboard_chart_condition(&[], &[], &[]));
        assert!(sql.ends_with("AND (False)"), "{sql}");
    }

    #[test]
    fn kondisi_dashboard() {
        assert_eq!(
            render(&dashboard_condition(&["Core".into(), "Desk".into()])),
            "SELECT `name` FROM `t` WHERE `tabDashboard`.`module` IN ('Core', 'Desk') OR \
             IFNULL(`tabDashboard`.`module`, '') = ''"
        );
        assert_eq!(
            render(&dashboard_condition(&[])),
            "SELECT `name` FROM `t` WHERE IFNULL(`tabDashboard`.`module`, '') = ''"
        );
    }

    #[test]
    fn keputusan_workspace() {
        let public = doc(&[("public", Value::Int(1)), ("for_user", Value::from("b"))]);
        let private_b = doc(&[("public", Value::Int(0)), ("for_user", Value::from("b"))]);
        let no_owner = doc(&[("public", Value::Int(0)), ("for_user", Value::from(""))]);
        assert!(workspace_allows(&public, "a", false));
        assert!(workspace_allows(&no_owner, "a", false));
        assert!(!workspace_allows(&private_b, "a", false));
        assert!(workspace_allows(&private_b, "b", false));
        assert!(workspace_allows(&private_b, "a", true));
    }
}
