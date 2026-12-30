//! App installation: `frappe/installer.py:install_app` and its helper functions (v16.63.1; M6-D11, FR-CLI-2, FR-CLI-8).
//! The binding order of steps is in docs/m6/interfaces.md section 7.
//!
//! The initial data of `frappe` other than DocType, Module Def, Role, and Scheduled Job Type comes from the seed (U5
//! option B, [`seed`]), which is installed at the `after_install` point ([`frappe_hooks`]). Steps that only write those
//! rows (`init_singles`, `Installed Applications.update_versions`, `sync_dashboards`) are skipped for `frappe` and
//! really run for other apps.

pub mod frappe_hooks;
pub mod import_file;
pub(crate) mod precheck;
mod seed;
pub mod sync;

pub use import_file::{ImportOpts, import_file_by_path};
pub use sync::{SyncOpts, SyncReport, sync_for};

use crate::migrate::{CatchUnwind, close_nested};
use crate::post_schema_updates::{PostSchemaOpts, post_schema_updates};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::patch::parse_patches_txt;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::globals::with_installed_apps;
use karat_db::query::dbutil;
use karat_doc::controller::Use;
use karat_doc::{DocState, child, lifecycle, load, module_def};
use karat_http::ServerPaths;
use karat_sdk::app::{Callable, HookFlow};
use karat_sdk::hooks::keys::required_app_name;
use karat_sdk::hooks::{Hooks, app_hooks, get_hooks, site_hooks};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const INSTALLED_APPLICATIONS: &str = "Installed Applications";

/// Arguments of `install_app(name, verbose, set_as_patched, force)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallOpts {
    pub set_as_patched: bool,
    pub force: bool,
    pub verbose: bool,
}

impl Default for InstallOpts {
    fn default() -> Self {
        Self {
            set_as_patched: true,
            force: false,
            verbose: false,
        }
    }
}

/// Installation error.
#[derive(Debug)]
pub enum InstallError {
    /// The app is neither in the binary nor in the app directory (`name not in frappe.get_all_apps()`).
    UnknownApp(String),
    Frappe(FrappeError),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::UnknownApp(app) => write!(f, "App {app} not in apps.txt"),
            InstallError::Frappe(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for InstallError {}

impl From<FrappeError> for InstallError {
    fn from(e: FrappeError) -> Self {
        InstallError::Frappe(e)
    }
}

impl From<InstallError> for FrappeError {
    /// The same message; upstream's `raise Exception(...)` for an unknown app.
    fn from(e: InstallError) -> Self {
        match e {
            InstallError::Frappe(e) => e,
            e @ InstallError::UnknownApp(_) => FrappeError::internal(e),
        }
    }
}

pub(crate) fn server_paths(ctx: &Ctx) -> FrappeResult<Arc<ServerPaths>> {
    ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths missing from ctx.ext (app files)"))
}

/// `frappe.db.commit()`.
pub(crate) async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `frappe.clear_cache()`.
pub(crate) async fn clear_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_meta::cache::clear_site_cache(ctx).await?;
    Ok(())
}

pub(crate) async fn installed_apps(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    Ok(apps.as_ref().clone())
}

/// This binary does not know the installed app `other` (DEV-72): its hooks cannot be read, so no other app can be
/// installed or removed.
pub(crate) fn unknown_installed(ctx: &Ctx, other: &str) -> FrappeError {
    FrappeError::internal(format!(
        "App {other} is installed but is not in this binary. Remove it first with \
         `karat --site {} remove-from-installed-apps {other}`",
        ctx.site.name
    ))
}

/// `desktop_settings.py:is_desktop_icons_page()`.
pub(crate) async fn uses_desktop_icons(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'Desktop Settings' AND `field` = 'desktop_page'",
        &[],
    )
    .await?;
    let page = rows.first().and_then(|r| r.get("value"));
    Ok(page.and_then(karat_doc::pyval::as_str) == Some("Desktop Icons"))
}

/// `install_app(name, verbose, set_as_patched, force)`. On every way out (done, stopped halfway, error)
/// `flags.in_install` is turned off and then the site cache is dropped (397-399): meta loaded while that flag is on
/// does not contain `Custom DocPerm` (`model/meta.py` 640) and must not be read afterwards in this process. Upstream
/// only drops it on success, because after an error its process stops. L1 is dropped first, so that happens even if
/// Redis fails.
pub async fn install_app(ctx: &mut Ctx, app: &str, opts: &InstallOpts) -> Result<(), InstallError> {
    ctx.flags.in_install = Some(app.to_owned());
    let result = install(ctx, app, opts).await;
    ctx.flags.in_install = None;
    ctx.site.epochs.bump(CacheKind::All);
    match clear_cache(ctx).await {
        Err(e) if result.is_ok() => Err(e.into()),
        Err(e) => {
            // The first error is still the one reported.
            tracing::error!(app, error = %e, "site cache not cleared after a failed install_app");
            result
        }
        Ok(()) => result,
    }
}

async fn install(ctx: &mut Ctx, app: &str, opts: &InstallOpts) -> Result<(), InstallError> {
    clear_cache(ctx).await?;
    let known = server_paths(ctx)?.apps.source(app).is_some();
    let Some(hooks) = app_hooks(app).ok().filter(|_| known) else {
        return Err(InstallError::UnknownApp(app.to_owned()));
    };
    let installed = installed_apps(ctx).await?;
    precheck::check(ctx, app, &installed, opts.force).await?;
    // Of the caller's options only `verbose` is passed on to the prerequisites, and it has no effect (`installer.py`
    // 313).
    for requirement in hooks.strs("required_apps") {
        let required = required_app_name(requirement);
        Box::pin(install_app(ctx, required, &InstallOpts::default())).await?;
    }
    ctx.flags.in_install = Some(app.to_owned());
    clear_cache(ctx).await?;
    if installed.iter().any(|a| a == app) {
        if !opts.force {
            println!("App {app} already installed");
            return Ok(());
        }
        if app == "frappe" {
            // STUB S-CLI-07: reinstalling frappe overwrites the initial data, which in Karat comes from the seed.
            return Err(FrappeError::not_implemented("install_app frappe --force").into());
        }
    }
    println!("\nInstalling {app}...");
    warn_class_overrides(ctx, app, &hooks).await?;
    if app != "frappe" {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    }
    for path in hooks.strs("before_install") {
        if run_hook(ctx, path, app).await? == HookFlow::Abort {
            return Ok(());
        }
    }
    let site = site_hooks(&ctx.site, &mut ctx.db)
        .await
        .map_err(FrappeError::from)?;
    for path in site.strs("before_app_install") {
        run_hook(ctx, path, app).await?;
    }
    if app != "frappe" {
        add_module_defs(ctx, app, opts.force).await?;
    }
    let sync = SyncOpts {
        force: opts.force,
        reset_permissions: true,
    };
    let report = sync_for(ctx, app, &sync).await?;
    tracing::debug!(
        app,
        imported = report.imported.len(),
        skipped = report.skipped,
        unsupported = report.unsupported.len(),
        "sync_for"
    );
    if app == "frappe" {
        // The Module Def rows of frappe can only be written once their table exists; modules without DocTypes only come
        // from here.
        add_module_defs(ctx, app, true).await?;
    }
    add_to_installed_apps(ctx, app).await?;
    let depth = ctx.nested_depth();
    let synced = CatchUnwind(Box::pin(after_sync(ctx, app, &hooks, opts))).await;
    close_nested(ctx, depth);
    if let Err(e) = synced {
        ctx.db
            .rollback_and_chain()
            .await
            .map_err(FrappeError::from)?;
        if !installed.iter().any(|a| a == app)
            && let Err(undo) = remove_from_installed_apps(ctx, app).await
        {
            // The first error is still the one reported.
            tracing::error!(app, error = %undo, "remove_from_installed_apps failed");
        }
        return Err(e);
    }
    // `client_cache.erase_persistent_caches()` and `frappe.clear_cache()` (397-398): [`install_app`].
    Ok(())
}

/// The `try` block of `install_app` (370-388).
async fn after_sync(
    ctx: &mut Ctx,
    app: &str,
    hooks: &Hooks,
    opts: &InstallOpts,
) -> Result<(), InstallError> {
    sync_portal_menu(ctx).await?;
    for path in hooks.strs("after_install") {
        run_hook(ctx, path, app).await?;
    }
    if opts.set_as_patched {
        set_all_patches_as_completed(ctx, app).await?;
    }
    let site = site_hooks(&ctx.site, &mut ctx.db)
        .await
        .map_err(FrappeError::from)?;
    for path in site.strs("after_app_install") {
        run_hook(ctx, path, app).await?;
    }
    let post = PostSchemaOpts {
        skip_search_index: false,
        skip_fixtures: false,
    };
    post_schema_updates(ctx, Some(app), &post).await?;
    for path in hooks.strs("after_sync") {
        run_hook(ctx, path, app).await?;
    }
    Ok(())
}

/// The `override_doctype_class` warning (327-333).
async fn warn_class_overrides(ctx: &mut Ctx, app: &str, hooks: &Hooks) -> FrappeResult<()> {
    let site = site_hooks(&ctx.site, &mut ctx.db).await?;
    if let (Some(others), Some(mine)) = (
        site.dict("override_doctype_class"),
        hooks.dict("override_doctype_class"),
    ) && others.keys().any(|dt| mine.contains_key(dt))
    {
        println!("App {app} overrides a doctype that is already overridden by another app.");
    }
    Ok(())
}

/// `frappe.get_attr(path)()` for install and uninstall hooks. Rust apps were already checked at start (`crate::app`).
/// A panic becomes an error, like any Python exception: the command stops at the same point and the next app
/// is still processed.
pub(crate) async fn run_hook(ctx: &mut Ctx, path: &str, app: &str) -> FrappeResult<HookFlow> {
    if path.starts_with("frappe.") {
        return frappe_hooks::run(ctx, path, app).await;
    }
    match karat_sdk::app::apps().callable(path) {
        Some(Callable::Install(hook)) => {
            let depth = ctx.nested_depth();
            let ran = CatchUnwind(Box::pin(async { hook(ctx).await })).await;
            close_nested(ctx, depth);
            ran
        }
        // STUB S-CLI-01: a hook of a Python app has no Rust implementation.
        _ => Err(FrappeError::not_implemented(format!("hook {path}"))),
    }
}

/// [`run_hook`] can run the uninstall hook `path`; checked before the first write.
pub(crate) fn check_hook(path: &str) -> FrappeResult<()> {
    if path.starts_with("frappe.") {
        return frappe_hooks::check_uninstall(path);
    }
    match karat_sdk::app::apps().callable(path) {
        Some(Callable::Install(_)) => Ok(()),
        // STUB S-CLI-01: a hook of a Python app has no Rust implementation.
        _ => Err(FrappeError::not_implemented(format!("hook {path}"))),
    }
}

/// `add_module_defs(app, ignore_if_duplicate)` (`installer.py` 807-817).
async fn add_module_defs(ctx: &mut Ctx, app: &str, ignore_if_duplicate: bool) -> FrappeResult<()> {
    let paths = server_paths(ctx)?;
    for module in sync::module_list(&paths.apps, app)? {
        let exists = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabModule Def` WHERE `name` = ? AND `app_name` = ? AND `custom` = 0 LIMIT 1",
            &[Value::from(module.as_str()), Value::from(app)],
        )
        .await?;
        if !exists.is_empty() {
            continue;
        }
        insert_module_def(ctx, app, &module, ignore_if_duplicate).await?;
    }
    Ok(())
}

/// The Module Def row `module` of `app`; a custom module of the same name is renamed first.
pub(crate) async fn insert_module_def(
    ctx: &mut Ctx,
    app: &str,
    module: &str,
    ignore_if_duplicate: bool,
) -> FrappeResult<()> {
    module_def::rename_conflicting_custom_module(ctx, module).await?;
    let mut st = DocState::new_doc(ctx, module_def::DOCTYPE).await?;
    st.doc.set("app_name", Value::from(app));
    st.doc.set("module_name", Value::from(module));
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert_with(ctx, &mut st, ignore_if_duplicate).await
}

/// `add_to_installed_apps(app_name)` (402-413).
async fn add_to_installed_apps(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    let mut installed = installed_apps(ctx).await?;
    if !installed.iter().any(|a| a == app) {
        installed.push(app.to_owned());
        let value = Value::Str(dumps(&installed));
        karat_doc::defaults::set_default(ctx, "installed_apps", &value, "__global", None).await?;
        commit(ctx).await?;
        karat_db::globals::clear_installed_apps(&ctx.site).await?;
        post_install(ctx, app).await?;
    }
    if app != "frappe" {
        let installed = installed_apps(ctx).await?;
        write_versions(ctx, &installed, Synced::Only(Some(app))).await?;
        commit(ctx).await?;
    }
    sync_installed_apps_to_site_config(ctx).await;
    Ok(())
}

/// `remove_from_installed_apps(app_name)` (416-430). The result is `false` if the app was not recorded at all.
pub(crate) async fn remove_from_installed_apps(ctx: &mut Ctx, app: &str) -> FrappeResult<bool> {
    let listed = delist(ctx, app).await?;
    after_delist(ctx, app).await?;
    Ok(listed)
}

/// [`remove_from_installed_apps`] up to the commit: `installed_apps` and the `Installed Application` table. For an app
/// that is no longer recorded only the table is tidied up, for a site whose list was changed without `update_versions`.
pub(crate) async fn delist(ctx: &mut Ctx, app: &str) -> FrappeResult<bool> {
    let before = installed_apps(ctx).await?;
    let installed: Vec<String> = before.iter().filter(|a| *a != app).cloned().collect();
    let listed = installed.len() < before.len();
    if listed {
        // `frappe.db.set_value("DefaultValue", ...)`: `modified` and `modified_by` change too.
        let now = Value::Str(karat_doc::defaults::now_str(ctx)?);
        let user = Value::from(ctx.user.as_str());
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabDefaultValue` SET `defvalue` = ?, `modified` = ?, `modified_by` = ? \
             WHERE `defkey` = 'installed_apps'",
            &[Value::Str(dumps(&installed)), now, user],
        )
        .await?;
    }
    if app != "frappe" && (listed || is_recorded(ctx, app).await?) {
        match get_hooks(&installed) {
            // Upstream empties `doc_events_hooks` first (424-425): the hooks of the removed app do not run.
            Ok(_) => {
                let written = write_versions(ctx, &installed, Synced::Only(None));
                with_installed_apps(installed.clone(), written).await?
            }
            // DEV-72: there is still another app that this binary does not know. The last such app to be removed
            // updates everything.
            Err(e) => tracing::warn!(app, error = %e, "Installed Applications not updated yet"),
        }
    }
    commit(ctx).await?;
    Ok(listed)
}

/// The rest of [`remove_from_installed_apps`] after its commit. `site_config.json` is also brought in line if the app
/// is not recorded, for an earlier command that failed to write it.
pub(crate) async fn after_delist(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    let cleared = karat_db::globals::clear_installed_apps(&ctx.site).await;
    sync_installed_apps_to_site_config(ctx).await;
    cleared?;
    if ctx.flags.in_install.is_some() {
        post_install(ctx, app).await?;
    }
    Ok(())
}

/// `app` still has a row in `Installed Applications`.
async fn is_recorded(ctx: &mut Ctx, app: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabInstalled Application` WHERE `app_name` = ? LIMIT 1",
        &[Value::from(app)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `json.dumps(installed_apps)`.
fn dumps(apps: &[String]) -> String {
    karat_core::json::py_json_dumps(&json!(apps))
}

/// `post_install()` (609-617). `clear_website_cache()` is already part of `clear_site_cache`.
async fn post_install(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    if app != "frappe" {
        init_singles(ctx).await?;
    }
    commit(ctx).await?;
    clear_cache(ctx).await
}

/// Singles that have no rows yet, in `frappe.get_all` order.
async fn empty_singles(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocType` WHERE `issingle` = 1 AND `name` NOT IN \
         (SELECT `doctype` FROM `tabSingles` WHERE `doctype` IS NOT NULL) ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name").map(karat_doc::pyval::cstr))
        .collect())
}

/// `flags.internal_use` of the Single documents that the app installer saves: only Installed Applications is
/// `Internal`.
fn single_use(doctype: &str) -> Option<Use> {
    (doctype == INSTALLED_APPLICATIONS).then_some(Use::InternalInsert)
}

/// `init_singles()` (631-645): Singles without rows are saved with their default values.
async fn init_singles(ctx: &mut Ctx) -> FrappeResult<()> {
    for name in empty_singles(ctx).await? {
        let mut st = match DocState::new_doc(ctx, &name).await {
            Ok(st) => st,
            // Its controller or DocType no longer exists.
            Err(e)
                if e.exc.is_a(ExcType::ImportError) || e.exc.is_a(ExcType::DoesNotExistError) =>
            {
                continue;
            }
            Err(e) => return Err(e),
        };
        if st.meta().is_virtual() {
            continue;
        }
        st.flags.ignore_mandatory = true;
        st.flags.ignore_validate = true;
        st.flags.internal_use = single_use(&name);
        lifecycle::save(ctx, &mut st).await?;
    }
    Ok(())
}

/// `Installed Applications.update_versions()` for `karat migrate`.
pub(crate) async fn update_versions(ctx: &mut Ctx) -> FrappeResult<()> {
    let installed = installed_apps(ctx).await?;
    write_versions(ctx, &installed, Synced::All).await
}

/// Apps whose content has just been synced with this binary.
#[derive(Debug, Clone, Copy)]
enum Synced<'a> {
    All,
    /// The app being installed, or none (removal).
    Only(Option<&'a str>),
}

/// `Installed Applications.update_versions()` (`installed_applications.py` 29-70) for the apps `installed`. The version
/// of this binary is only written for the apps `synced` and for apps without a row. Other apps keep their recorded
/// version, because that is how the gate knows that the app has not been migrated (`migrate::status`, DEV-88 k);
/// upstream rewrites them all.
async fn write_versions(
    ctx: &mut Ctx,
    installed: &[String],
    synced: Synced<'_>,
) -> FrappeResult<()> {
    let paths = server_paths(ctx)?;
    let done = karat_db::sql(
        &mut ctx.db,
        "SELECT `app_name` FROM `tabInstalled Application` WHERE `has_setup_wizard` = 1 AND `is_setup_complete` = 1",
        &[],
    )
    .await?;
    let frappe_done = done
        .iter()
        .any(|r| r.get("app_name").and_then(karat_doc::pyval::as_str) == Some("frappe"))
        || has_non_admin_user(ctx).await?;
    let Some(loaded) =
        load::get_doc(ctx, INSTALLED_APPLICATIONS, INSTALLED_APPLICATIONS, false).await?
    else {
        return Err(load::not_found(
            ctx,
            INSTALLED_APPLICATIONS,
            INSTALLED_APPLICATIONS,
        ));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let old = st
        .doc
        .children
        .insert("installed_applications".to_owned(), Vec::new());
    let recorded: HashMap<String, String> = old
        .iter()
        .flatten()
        .filter_map(|row| {
            let text = |field| row.get(field).map(karat_doc::pyval::cstr);
            Some((text("app_name")?, text("app_version")?))
        })
        .filter(|(_, version)| !version.is_empty())
        .collect();
    for app in installed {
        let is_frappe = app == "frappe";
        let kept = match synced {
            Synced::All => None,
            Synced::Only(new) if new == Some(app.as_str()) => None,
            Synced::Only(_) => recorded.get(app).cloned(),
        };
        let version = kept
            .or_else(|| karat_sdk::app::app_version(&paths.apps, app))
            .unwrap_or_else(|| "0.0.1".into());
        // `has_company()` for `erpnext` has no equivalent: a Python app cannot be installed in Karat.
        let row = json!({
            "app_name": app,
            "app_version": version,
            "git_branch": "UNVERSIONED",
            "has_setup_wizard": i64::from(is_frappe),
            "is_setup_complete": i64::from(is_frappe && frappe_done),
        });
        let metas = st.metas.clone();
        child::append(
            &mut st.doc,
            &metas,
            "installed_applications",
            Value::Json(row),
        )?;
    }
    st.flags.ignore_permissions = true;
    st.flags.internal_use = single_use(INSTALLED_APPLICATIONS);
    lifecycle::save(ctx, &mut st).await?;
    karat_meta::cache::clear_doctype_cache(ctx, "System Settings").await?;
    let complete = karat_auth::hooks::is_setup_complete(ctx).await?;
    set_single(
        ctx,
        "System Settings",
        "setup_complete",
        Value::Int(i64::from(complete)),
    )
    .await
}

/// `frappe.db.set_single_value(doctype, field, value)`, with the Single cache of other processes dropped after commit
/// like [`crate::scheduler_cmd::toggle_scheduler`].
async fn set_single(ctx: &mut Ctx, doctype: &str, field: &str, value: Value) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let mut env = karat_meta::query_env::CtxEnv::new(ctx);
    dbutil::set_single_value(
        &mut env,
        &site,
        doctype,
        &[(field.to_owned(), value)],
        &dbutil::SetOpts::default(),
        &mut Vec::new(),
    )
    .await?;
    let inv = Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, doctype));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
    Ok(())
}

/// `installed_applications.py:has_non_admin_user()`.
async fn has_non_admin_user(ctx: &mut Ctx) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `user_type` = 'System User' AND `name` NOT IN ('Administrator', 'Guest') \
         LIMIT 1",
        &[],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `_sync_installed_apps_to_site_config()` (713-718): upstream swallows the error; here it is logged. That copy is only
/// read by people and other tools, while the list that counts is in the DB.
async fn sync_installed_apps_to_site_config(ctx: &mut Ctx) {
    if let Err(e) = write_installed_apps(ctx).await {
        tracing::warn!(site = %ctx.site.name, error = %e, "installed_apps not written to site_config.json");
    }
}

async fn write_installed_apps(ctx: &mut Ctx) -> FrappeResult<()> {
    let dir = server_paths(ctx)?.sites.join(&ctx.site.name);
    let apps = installed_apps(ctx).await?;
    tokio::task::spawn_blocking(move || {
        karat_core::config::update_site_config(&dir, "installed_apps", json!(apps))
    })
    .await
    .map_err(FrappeError::internal)?
    .map_err(FrappeError::internal)
}

/// `Portal Settings.sync_menu()`: without a `standard_portal_menu_items` hook nothing is added and the document is not
/// saved. That hook is rejected at start for Rust apps (`karat_sdk::hooks::keys`) and frappe does not use it.
pub(crate) async fn sync_portal_menu(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = site_hooks(&ctx.site, &mut ctx.db).await?;
    if hooks.list("standard_portal_menu_items").is_empty() {
        return Ok(());
    }
    // STUB S-DOC-12: the Portal Settings controller is not ported yet.
    Err(FrappeError::not_implemented("Portal Settings.sync_menu"))
}

/// `set_all_patches_as_completed(app)` (620-628): `patches.txt` lines that are not in `Patch Log` yet are recorded as
/// done without being run. Inserted all at once, with the same rows as one `insert` at a time: the `PatchLog` class has
/// no hooks. A patch that only has a `skipped` = 1 row is left out: app data from before this installation may still
/// exist, so migrate still has to run it ([`forget_skipped_patches`]).
async fn set_all_patches_as_completed(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    let patches = patch_lines(ctx, app)?;
    let logged = logged_patches(ctx, "SELECT `patch` FROM `tabPatch Log`").await?;
    let missing: Vec<&str> = patches
        .iter()
        .map(String::as_str)
        .filter(|patch| !logged.contains(*patch))
        .collect();
    seed::insert_all(ctx, "Patch Log", "patch", &missing).await?;
    commit(ctx).await
}

/// The `patches.txt` lines of the app.
pub(crate) fn patch_lines(ctx: &Ctx, app: &str) -> FrappeResult<Vec<String>> {
    let text = server_paths(ctx)?
        .apps
        .read_to_string(app, "patches.txt")
        .map_err(FrappeError::internal)?
        .unwrap_or_default();
    let patches = parse_patches_txt(&text)
        .map_err(|e| FrappeError::internal(format!("{app}/patches.txt: {e}")))?;
    Ok(patches.into_iter().map(|patch| patch.line).collect())
}

async fn logged_patches(ctx: &mut Ctx, sql: &str) -> FrappeResult<HashSet<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("patch").map(karat_doc::pyval::cstr))
        .collect())
}

/// Drops the records of `patches` that `migrate --skip-failing` skipped. Only for `uninstall-app`, in the transaction
/// that removes the app: the data those patches had not handled is deleted, so the next installation may record them as
/// done. Upstream leaves those rows, and an app that has just been installed would hold the site at once (DEV-88 l).
pub(crate) async fn forget_skipped_patches(ctx: &mut Ctx, patches: &[String]) -> FrappeResult<()> {
    let sql = "SELECT `patch` FROM `tabPatch Log` WHERE `skipped` = 1";
    let skipped = logged_patches(ctx, sql).await?;
    for patch in patches.iter().filter(|patch| skipped.contains(*patch)) {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabPatch Log` WHERE `skipped` = 1 AND `patch` = ?",
            &[Value::from(patch.as_str())],
        )
        .await?;
    }
    Ok(())
}
