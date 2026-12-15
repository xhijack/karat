//! Navigasi Desk (FR-DESK-2, FR-DESK-6; docs/m4/boot.md bagian 7, plan M4 S5a): konteks permission per request
//! [`NavCtx`], `DeskViews` ([`desk_views`]), `get_workspaces` ([`workspaces`]), method
//! `frappe.desk.desktop.get_desktop_page`/`get_installed_apps` ([`desktop_page`]), dan halaman Desktop Icons
//! ([`desktop_icons`]). Sidebar, shell, dan boot navigasi menyusul di tahap S6a/S6b memakai [`NavCtx`] yang sama.
//!
//! Upstream: `desk/desk_views.py:DeskViews` (properti malas `allowed_pages`, `allowed_reports`,
//! `allowed_dashboards`, `restricted_doctypes`, `restricted_pages`, `can_read`, `allowed_workspaces`),
//! `desk/desktop.py:get_workspaces` (`@request_cache`), `desk/utils.py:is_item_allowed`.
//!
//! Cache: upstream menyimpan `has_role:Page|Report`, `allowed_dashboards`, `user_perm_can_read` di Redis 6 jam per
//! user dan `get_workspaces` per request. Karat menghitung segar sekali per [`NavCtx`] (satu request), tanpa cache
//! Redis tambahan (plan M4-D6, boot.md 7.1); beda hanya terlihat bila tabel sumber berubah tanpa `clear_cache`
//! (risiko diterima, boot.md bagian 6 butir 13).

pub mod apps;
pub mod desk_views;
pub mod desktop_icons;
pub mod desktop_page;
pub mod dock;
pub mod keys;
pub mod layers;
pub mod onboarding;
pub mod shells;
pub mod sidebar;
pub mod widgets;
pub mod workspaces;

use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeResult};
use karat_perm::HasPerm;
use karat_perm::boot::PermLists;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub use desk_views::{AllowedDashboard, DeskViews};
pub use workspaces::Workspaces;

/// Entri `page_info`/`allowed_reports` (`desk_views.py:_build_user_pages_or_reports`): nama -> dict.
pub type PageInfo = IndexMap<String, Map<String, Json>>;

/// Konteks permission navigasi Desk untuk satu user dalam satu request (padanan instans `DeskViews` beserta
/// properti malasnya, ditambah memo `@request_cache` `get_workspaces`). Semua nilai dihitung saat pertama diminta.
#[derive(Debug, Clone)]
pub struct NavCtx {
    /// `frappe.session.user` saat konteks dibuat.
    pub user: String,
    roles: Option<Arc<Vec<String>>>,
    perm_lists: Option<Arc<PermLists>>,
    pages: Option<Arc<PageInfo>>,
    reports: Option<Arc<PageInfo>>,
    dashboards: Option<Arc<Vec<AllowedDashboard>>>,
    restricted_doctypes: Option<Arc<Vec<String>>>,
    restricted_pages: Option<Arc<Vec<String>>>,
    workspaces: Option<Arc<Workspaces>>,
}

impl NavCtx {
    /// Konteks untuk session user `ctx`.
    pub fn new(ctx: &Ctx) -> Self {
        Self {
            user: ctx.user.clone(),
            roles: None,
            perm_lists: None,
            pages: None,
            reports: None,
            dashboards: None,
            restricted_doctypes: None,
            restricted_pages: None,
            workspaces: None,
        }
    }

    /// Pakai daftar `UserPermissions.build_permissions` yang sudah dihitung pemanggil (boot).
    pub fn with_perm_lists(mut self, lists: Arc<PermLists>) -> Self {
        self.perm_lists = Some(lists);
        self
    }

    /// True untuk Administrator (`frappe.session.user == "Administrator"`).
    pub fn is_administrator(&self) -> bool {
        self.user == karat_perm::ADMINISTRATOR
    }

    /// `frappe.get_roles()` session user.
    pub async fn roles(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>> {
        if let Some(r) = &self.roles {
            return Ok(Arc::clone(r));
        }
        let r = karat_perm::get_roles(ctx, &self.user).await?;
        self.roles = Some(Arc::clone(&r));
        Ok(r)
    }

    /// True bila session user punya `role`.
    pub async fn has_role(&mut self, ctx: &mut Ctx, role: &str) -> FrappeResult<bool> {
        Ok(self.roles(ctx).await?.iter().any(|r| r == role))
    }

    /// `"Workspace Manager" in frappe.get_roles()`.
    pub async fn is_workspace_manager(&mut self, ctx: &mut Ctx) -> FrappeResult<bool> {
        self.has_role(ctx, karat_perm::hooks::desk::WORKSPACE_MANAGER)
            .await
    }

    /// 17 list `frappe.get_user()` (`UserPermissions.build_permissions`).
    pub async fn perm_lists(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PermLists>> {
        if let Some(l) = &self.perm_lists {
            return Ok(Arc::clone(l));
        }
        let roles = self.roles(ctx).await?;
        let user = self.user.clone();
        let l = Arc::new(karat_perm::boot::build_permissions(ctx, &user, &roles).await?);
        self.perm_lists = Some(Arc::clone(&l));
        Ok(l)
    }

    /// `DeskViews.can_read` (`frappe.get_user().can_read`).
    pub async fn can_read_contains(&mut self, ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool> {
        Ok(self
            .perm_lists(ctx)
            .await?
            .can_read
            .iter()
            .any(|d| d == doctype))
    }

    /// `DeskViews.allowed_pages` (`get_allowed_pages(cache=True)`).
    pub async fn allowed_pages(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PageInfo>> {
        if let Some(p) = &self.pages {
            return Ok(Arc::clone(p));
        }
        let user = self.user.clone();
        let p = Arc::new(
            karat_perm::hooks::desk::user_pages_or_reports(
                ctx,
                karat_perm::hooks::desk::PageOrReport::Page,
                &user,
            )
            .await?,
        );
        self.pages = Some(Arc::clone(&p));
        Ok(p)
    }

    /// `DeskViews.allowed_reports` (`get_allowed_reports(cache=True)`).
    pub async fn allowed_reports(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<PageInfo>> {
        if let Some(p) = &self.reports {
            return Ok(Arc::clone(p));
        }
        let user = self.user.clone();
        let p = Arc::new(
            karat_perm::hooks::desk::user_pages_or_reports(
                ctx,
                karat_perm::hooks::desk::PageOrReport::Report,
                &user,
            )
            .await?,
        );
        self.reports = Some(Arc::clone(&p));
        Ok(p)
    }

    /// `DeskViews.get_allowed_dashboards(cache=True)`.
    pub async fn dashboards(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<AllowedDashboard>>> {
        if let Some(d) = &self.dashboards {
            return Ok(Arc::clone(d));
        }
        let d = Arc::new(desk_views::allowed_dashboards(ctx).await?);
        self.dashboards = Some(Arc::clone(&d));
        Ok(d)
    }

    /// `DeskViews.restricted_doctypes` (`build_domain_restricted_doctype_cache`).
    pub async fn restricted_doctypes(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>> {
        if let Some(d) = &self.restricted_doctypes {
            return Ok(Arc::clone(d));
        }
        let d = Arc::new(desk_views::domain_restricted(ctx, "DocType").await?);
        self.restricted_doctypes = Some(Arc::clone(&d));
        Ok(d)
    }

    /// `DeskViews.restricted_pages` (`build_domain_restricted_page_cache`).
    pub async fn restricted_pages(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Vec<String>>> {
        if let Some(d) = &self.restricted_pages {
            return Ok(Arc::clone(d));
        }
        let d = Arc::new(desk_views::domain_restricted(ctx, "Page").await?);
        self.restricted_pages = Some(Arc::clone(&d));
        Ok(d)
    }

    /// `desktop.py:get_workspaces()` (`@request_cache`).
    pub async fn workspaces(&mut self, ctx: &mut Ctx) -> FrappeResult<Arc<Workspaces>> {
        if let Some(w) = &self.workspaces {
            return Ok(Arc::clone(w));
        }
        let w = Arc::new(workspaces::get_workspaces(ctx, self).await?);
        self.workspaces = Some(Arc::clone(&w));
        Ok(w)
    }

    /// `DeskViews.allowed_workspaces`: nama halaman `get_workspaces()["pages"]`.
    pub async fn allowed_workspaces_contains(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
    ) -> FrappeResult<bool> {
        Ok(self.workspaces(ctx).await?.names().any(|n| n == name))
    }

    /// `desk/utils.py:is_item_allowed(name, item_type, ctx)`.
    pub async fn is_item_allowed(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        item_type: &str,
    ) -> FrappeResult<bool> {
        let item_type = item_type.to_lowercase();
        // Ditanyakan juga untuk Administrator: baris bisa menamai workspace yang sudah tidak ada.
        if item_type == "workspace" {
            return self.allowed_workspaces_contains(ctx, name).await;
        }
        if ctx.user == karat_perm::ADMINISTRATOR {
            return Ok(true);
        }
        match item_type.as_str() {
            "doctype" => {
                if !self.can_read_contains(ctx, name).await?
                    || !self
                        .restricted_doctypes(ctx)
                        .await?
                        .iter()
                        .any(|d| d == name)
                {
                    return Ok(false);
                }
                match karat_perm::has_permission(ctx, HasPerm::new(name, "read").quiet()).await {
                    Ok(v) => Ok(v),
                    Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
                        ctx.absorb_pending_message(&mut e);
                        ctx.clear_last_message();
                        Ok(false)
                    }
                    Err(e) => Err(e),
                }
            }
            "page" => Ok(self.allowed_pages(ctx).await?.contains_key(name)
                && self.restricted_pages(ctx).await?.iter().any(|p| p == name)),
            "report" => {
                // `not frappe.db.get_value("Report", name, "disabled", cache=True)`: report tidak ada = None.
                let disabled = desk_views::report_disabled(ctx, name).await?;
                Ok(!disabled && self.allowed_reports(ctx).await?.contains_key(name))
            }
            "dashboard" => Ok(self.dashboards(ctx).await?.iter().any(|d| d.name == name)),
            "help" | "url" => Ok(true),
            _ => Ok(false),
        }
    }
}

pub fn register(reg: &mut karat_http::Registry) {
    desktop_page::register(reg);
    onboarding::register(reg);
    widgets::register(reg);
}
