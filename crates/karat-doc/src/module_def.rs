//! `Ported` Module Def controller (`frappe/core/doctype/module_def/module_def.py`, v16.63.1): app installation (M6 S7a,
//! FR-CLI-2) and save or delete through Desk (M6 S9, FR-DESK-10); also the functions of `frappe/installer.py` that
//! decide who owns a module name. Rename is M7.
//!
//! - `validate_placement` (33-62): the `app_name` of an app's built-in module is filled from `modules.txt`; a module
//!   created on the site loses an `app_name` whose app is not installed.
//! - `after_insert` (64-99): the Workspace of a module created on the site
//!   ([`crate::workspace::make_module_workspace`]); does not apply during install, migration, patch, import, fixtures.
//! - `on_update` (101-107): `frappe.clear_cache()`; `developer_mode` creates the module folder and writes
//!   `modules.txt`.
//! - `on_trash` (133-156): the module's Custom Sidebar layer; D-4 when the module has a Sidebar; `developer_mode`
//!   removes the module from the app source.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::delete::{DeleteOpts, delete_doc};
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Module Def";

/// Events claimed (Module Def manifest without `before_rename`: rename is M7).
pub const EVENTS: &[Event] = &[
    Event::Validate,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Controller Module Def.
pub struct ModuleDefController;

/// Register Module Def as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ModuleDefController));
}

impl DocController for ModuleDefController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate_placement(ctx, st).await?,
                Event::AfterInsert => after_insert(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "ModuleDefController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn text(st: &DocState, field: &str) -> Option<String> {
    st.doc
        .get(field)
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
}

fn custom(st: &DocState) -> bool {
    st.doc.get("custom").is_some_and(pyval::truthy)
}

/// `frappe.local.module_app.get(frappe.scrub(module))`: the app that declares the module in its `modules.txt`, among
/// the apps visible from `ctx` ([`karat_meta::modules::visible_apps`]).
pub async fn module_app(ctx: &mut Ctx, module: &str) -> FrappeResult<Option<String>> {
    let paths = karat_http::ServerPaths::of(ctx).ok_or_else(|| {
        FrappeError::internal("ServerPaths is missing from ctx.ext (app module map)")
    })?;
    let visible = karat_meta::modules::visible_apps(ctx, &paths.apps).await?;
    match karat_meta::modules::module_app(&paths.apps, &visible, module) {
        Ok(app) => Ok(Some(app)),
        Err(karat_meta::MetaError::ModuleNotFound(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Per-request memo of `frappe.db.get_value("Module Def", module, "app_name", cache=True)`: `Database.value_cache`
/// (`database/database.py` 126, 659, 726) lives as long as the request's `frappe.db` object, so boot reads `Module Def`
/// once per module (upstream comment in `get_module_placement`: "boot asks it once per module"; review G2 A-5).
#[derive(Default)]
struct ModuleAppMemo(std::collections::HashMap<String, Option<String>>);

/// `utils/modules.py:get_module_placement(module)`: the app from `modules.txt` (`frappe.local.module_app`), then
/// `Module Def.app_name` (per-request memo, [`ModuleAppMemo`]), then None.
pub async fn module_placement(ctx: &mut Ctx, module: &str) -> FrappeResult<Option<String>> {
    if let Some(paths) = karat_http::ServerPaths::of(ctx) {
        let apps = paths.apps.clone();
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        if let Ok(app) = karat_meta::modules::module_app(&apps, &installed, module) {
            return Ok(Some(app));
        }
    }
    if let Some(hit) = ctx.ext.get::<ModuleAppMemo>().and_then(|m| m.0.get(module)) {
        return Ok(hit.clone());
    }
    let app = karat_db::sql(
        &mut ctx.db,
        "SELECT `app_name` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?
    .first()
    .and_then(|r| r.get("app_name"))
    .filter(|v| pyval::truthy(v))
    .map(pyval::cstr);
    match ctx.ext.get_mut::<ModuleAppMemo>() {
        Some(m) => {
            m.0.insert(module.to_owned(), app.clone());
        }
        None => {
            let mut m = ModuleAppMemo::default();
            m.0.insert(module.to_owned(), app.clone());
            ctx.ext.insert(m);
        }
    }
    Ok(app)
}

/// `validate_placement` (33-62).
async fn validate_placement(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let app_name = text(st, "app_name");
    if custom(st) {
        if let Some(app) = app_name
            && ctx.flags.in_install.is_none()
        {
            let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
            if !installed.contains(&app) {
                st.doc.set("app_name", Value::Null);
            }
        }
        return Ok(());
    }
    if app_name.is_none() {
        let name = text(st, "name").unwrap_or_default();
        // `modules/utils.py:get_module_app`: a module without an app raises `Module <x> not found`.
        let app = match module_app(ctx, &name).await? {
            Some(app) => app,
            None => return Err(karat_meta::MetaError::ModuleNotFound(name).into()),
        };
        st.doc.set("app_name", Value::Str(app));
    }
    Ok(())
}

/// `after_insert` (64-99).
async fn after_insert(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = text(st, "name").unwrap_or_default();
    let flags = &ctx.flags;
    if !custom(st)
        || name == crate::workspace::PRIVATE_MODULE
        || flags.in_install.is_some()
        || flags.in_migrate
        || flags.in_patch
        || flags.in_import
        || flags.in_fixtures
    {
        return Ok(());
    }
    crate::workspace::make_module_workspace(ctx, &name).await?;
    Ok(())
}

/// `on_update` (101-107). Karat's app files (embedded bundle or `--apps`) are not written: for a module that already
/// has a folder and a `modules.txt` line upstream writes nothing either, otherwise D-4.
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    crate::custom::clear_cache_for(ctx, None).await?;
    if custom(st) || !ctx.site.config.truthy("developer_mode") {
        return Ok(());
    }
    let name = text(st, "name").unwrap_or_default();
    let app = text(st, "app_name").unwrap_or_default();
    let has_folder = karat_http::ServerPaths::of(ctx)
        .is_some_and(|p| p.apps.is_dir(&app, &karat_meta::modules::scrub(&name)));
    if has_folder && module_app(ctx, &name).await?.is_some() {
        return Ok(());
    }
    // STUB S-DOC-23: `create_modules_folder` and `add_to_modules_txt` (write the app source).
    Err(FrappeError::not_implemented(format!(
        "Module Def.on_update developer_mode {name}"
    )))
}

/// `on_trash` (133-156). The module's Custom Sidebar layer is deleted with it. The Sidebar document is not ported yet,
/// so a module that has one gives D-4 before the first write.
async fn on_trash(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = text(st, "name").unwrap_or_default();
    let of_module = [Value::from(name.as_str())];
    let shells = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabSidebar` WHERE `module` = ? LIMIT 1",
        &of_module,
    )
    .await?;
    if !shells.is_empty() {
        // STUB S-DOC-12: `delete_doc` of the module's Sidebar.
        return Err(FrappeError::not_implemented(format!(
            "deleting Module Def {name} that has a Sidebar"
        )));
    }
    let layers = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Sidebar` WHERE `module` = ? ORDER BY `creation` DESC",
        &of_module,
    )
    .await?;
    let opts = DeleteOpts {
        force: true,
        ignore_permissions: true,
        ..DeleteOpts::default()
    };
    for layer in layers.iter().filter_map(|r| r.get("name")) {
        Box::pin(delete_doc(
            ctx,
            crate::custom_sidebar::DOCTYPE,
            layer,
            &opts,
        ))
        .await?;
    }
    if !ctx.site.config.truthy("developer_mode") || ctx.flags.in_uninstall || custom(st) {
        return Ok(());
    }
    if module_app(ctx, &name).await?.is_some() {
        // STUB S-DOC-23: `delete_module_from_file` (removes the module folder and the `modules.txt` line).
        return Err(FrappeError::not_implemented(format!(
            "deleting Module Def {name} (developer_mode)"
        )));
    }
    Ok(())
}

/// `installer.py:reclaim_module_name_for_its_app(module)` (951-960).
pub async fn reclaim_module_name_for_its_app(ctx: &mut Ctx, module: &str) -> FrappeResult<()> {
    if module_app(ctx, module).await?.is_some() {
        rename_conflicting_custom_module(ctx, module).await?;
    }
    Ok(())
}

/// `installer.py:rename_conflicting_custom_module(module, app)` (889-948): a module created on the site that uses the
/// name of an app module is renamed. Without such a module nothing happens.
pub async fn rename_conflicting_custom_module(ctx: &mut Ctx, module: &str) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `custom` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    if !rows
        .first()
        .and_then(|r| r.get("custom"))
        .is_some_and(pyval::truthy)
    {
        return Ok(());
    }
    // STUB S-DOC-12: `rename_doc` of Module Def and Sidebar to `<module> (Custom)` (rename M7, `SPEC.md:82`).
    Err(FrappeError::not_implemented(format!(
        "rename_conflicting_custom_module {module}"
    )))
}
