//! Desk navigation (FR-DESK-2, FR-DESK-6; docs/m4/boot.md section 7, plan M4 S5a): the per-request permission
//! context [`NavCtx`], `DeskViews` ([`desk_views`]), `get_workspaces` ([`workspaces`]), the methods
//! `frappe.desk.desktop.get_desktop_page`/`get_installed_apps` ([`desktop_page`]), and the Desktop Icons page
//! ([`desktop_icons`]). The sidebar, shells, and navigation boot follow in stages S6a/S6b with the same [`NavCtx`].
//!
//! Upstream: `desk/desk_views.py:DeskViews` (lazy properties `allowed_pages`, `allowed_reports`,
//! `allowed_dashboards`, `restricted_doctypes`, `restricted_pages`, `can_read`, `allowed_workspaces`),
//! `desk/desktop.py:get_workspaces` (`@request_cache`), `desk/utils.py:is_item_allowed`.
//!
//! Cache: upstream stores `has_role:Page|Report`, `allowed_dashboards`, `user_perm_can_read` in Redis for 6 hours
//! per user, and `get_workspaces` per request. Karat computes them fresh once per [`NavCtx`] (one request), without
//! an extra Redis cache (plan M4-D6, boot.md 7.1); a difference shows only if the source tables change without
//! `clear_cache` (accepted risk, boot.md section 6 item 13).

pub mod apps;
pub mod dashboards;
pub mod desk_views;
pub mod desktop_icons;
pub mod desktop_page;
pub mod dock;
pub mod form_tour;
pub mod keys;
pub mod layers;
pub mod onboarding;
pub mod shells;
pub mod sidebar;
pub mod widgets;
pub mod workspace_editor;
pub mod workspaces;

use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeResult};
use karat_perm::HasPerm;
use karat_perm::boot::PermLists;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

use crate::www::theme;

pub use desk_views::{AllowedDashboard, DeskViews};
pub use workspaces::Workspaces;

/// A standard module that does not exist in Karat: its editor at `/studio` is not ported (`SPEC.md:73`).
const NOT_IN_KARAT: &str = "Studio";

/// `utils/modules.py:get_blocked_modules(user)` for Desk navigation. While the Karat look is on, Studio is also
/// hidden like a module that the user has blocked (DEV-121); its documents still open through their address.
pub async fn blocked_modules(ctx: &mut Ctx, user: &str) -> FrappeResult<Vec<String>> {
    let mut blocked = karat_perm::hooks::desk::blocked_modules(ctx, user).await?;
    if theme::enabled(&ctx.site.config) {
        blocked.push(NOT_IN_KARAT.to_owned());
    }
    Ok(blocked)
}

/// A `page_info`/`allowed_reports` entry (`desk_views.py:_build_user_pages_or_reports`): name -> dict.
pub type PageInfo = IndexMap<String, Map<String, Json>>;

/// The Desk navigation permission context for one user in one request (the equivalent of a `DeskViews` instance
/// with its lazy properties, plus the `@request_cache` memo of `get_workspaces`). All values are computed when
/// first asked for.
#[derive(Debug, Clone)]
pub struct NavCtx {
    /// `frappe.session.user` when the context is created.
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
    /// Context for the session user of `ctx`.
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

    /// Uses the `UserPermissions.build_permissions` lists that the caller has already computed (boot).
    pub fn with_perm_lists(mut self, lists: Arc<PermLists>) -> Self {
        self.perm_lists = Some(lists);
        self
    }

    /// True for Administrator (`frappe.session.user == "Administrator"`).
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

    /// True if the session user has `role`.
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

    /// `DeskViews.allowed_workspaces`: the page names of `get_workspaces()["pages"]`.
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
        // Asked for Administrator too: a row can name a workspace that no longer exists.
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
                // `not frappe.db.get_value("Report", name, "disabled", cache=True)`: missing report = None.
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
    dashboards::register(reg);
    desktop_page::register(reg);
    form_tour::register(reg);
    onboarding::register(reg);
    widgets::register(reg);
    workspace_editor::register(reg);
}
