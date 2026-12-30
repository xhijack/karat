//! frappe's own install and uninstall hooks (`frappe/hooks.py` 16-36, v16.63.1): the equivalent of
//! `frappe.get_attr(path)` for `before_install`, `after_install`, `after_app_install`, `before_app_uninstall`, and
//! `after_app_uninstall`.

use super::import_file::reload_frappe_doc;
use crate::apps::removal::get_all;
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::pyval;
use karat_sdk::app::HookFlow;
use karat_sdk::hooks::app_hooks;
use serde_json::json;

/// The frappe function behind one hook path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hook {
    BeforeInstall,
    AfterInstall,
    CreateDesktopIcons,
    ProvisionFlowSite,
    DeleteStudioApps,
    DeleteDesktopIcons,
    /// Flow and Studio (`SPEC.md:73`, not ported). Their table data on a new site comes with the seed. For other apps
    /// nothing is written: `flow_*` hooks are rejected at start (`karat_sdk::hooks::keys`), and
    /// `studio/sync.py:after_app_install` reads the `studio/` folder in the root of the app repo, which is not part of
    /// a Rust app package.
    NotPorted,
}

/// All paths that [`run`] can run.
fn known(path: &str) -> Option<Hook> {
    Some(match path {
        "frappe.utils.install.before_install" => Hook::BeforeInstall,
        "frappe.utils.install.after_install" => Hook::AfterInstall,
        "frappe.utils.install.create_desktop_icons_for_app" => Hook::CreateDesktopIcons,
        "frappe.flow.daemon.lifecycle.after_install" => Hook::ProvisionFlowSite,
        "frappe.studio.sync.before_app_uninstall" => Hook::DeleteStudioApps,
        "frappe.utils.install.delete_desktop_icons_for_app" => Hook::DeleteDesktopIcons,
        "frappe.studio.sync.after_app_install"
        | "frappe.flow.permissions.ensure_flow_role"
        | "frappe.flow.assistant.sync_builtin_assistant"
        | "frappe.flow.assistant.sync_assistant_skills"
        | "frappe.flow.lib.agent.sync_agents"
        | "frappe.flow.lib.agent.sync_tools"
        | "frappe.flow.lib.trigger.sync_triggers" => Hook::NotPorted,
        _ => return None,
    })
}

fn unknown(path: &str) -> FrappeError {
    FrappeError::internal(format!(
        "frappe hook {path} is unknown to the app installer"
    ))
}

/// [`run`] can run the frappe uninstall hook `path`.
pub(crate) fn check_uninstall(path: &str) -> FrappeResult<()> {
    match known(path) {
        Some(Hook::DeleteStudioApps | Hook::DeleteDesktopIcons | Hook::NotPorted) => Ok(()),
        _ => Err(unknown(path)),
    }
}

/// Documents that frappe's uninstall hooks delete for `app`, per DocType.
pub(crate) async fn uninstall_documents(
    ctx: &mut Ctx,
    app: &str,
) -> FrappeResult<Vec<(&'static str, Vec<Value>)>> {
    Ok(vec![
        ("Studio App", studio_apps(ctx, app).await?),
        ("Desktop Icon", desktop_icons(ctx, app).await?),
    ])
}

/// Runs the frappe hook `path` for the installation or removal of `app`.
pub async fn run(ctx: &mut Ctx, path: &str, app: &str) -> FrappeResult<HookFlow> {
    match known(path).ok_or_else(|| unknown(path))? {
        Hook::BeforeInstall => before_install(ctx).await?,
        Hook::AfterInstall => after_install(ctx).await?,
        Hook::CreateDesktopIcons => create_desktop_icons_for_app(ctx).await?,
        Hook::ProvisionFlowSite => provision_flow_site(ctx).await?,
        Hook::DeleteStudioApps => before_app_uninstall(ctx, app).await?,
        Hook::DeleteDesktopIcons => delete_desktop_icons_for_app(ctx, app).await?,
        Hook::NotPorted => tracing::debug!(app, path, "frappe hook with nothing to do in Karat"),
    }
    Ok(HookFlow::Continue)
}

/// `utils/install.py:before_install` (13-22): the core DocTypes are reloaded so that columns missing from the bootstrap
/// SQL exist before `sync_for`.
async fn before_install(ctx: &mut Ctx) -> FrappeResult<()> {
    for (module, name) in [
        ("core", "doctype_state"),
        ("core", "docfield"),
        ("core", "docperm"),
        ("core", "doctype_action"),
        ("core", "doctype_link"),
        ("desk", "form_tour_step"),
        ("desk", "form_tour"),
        ("core", "doctype"),
    ] {
        reload_frappe_doc(ctx, module, "doctype", name).await?;
    }
    super::clear_cache(ctx).await
}

/// `utils/install.py:after_install` (25-65) from the seed; `karat new-site` writes the Administrator password.
async fn after_install(ctx: &mut Ctx) -> FrappeResult<()> {
    super::seed::apply(ctx).await?;
    super::commit(ctx).await
}

/// `flow/daemon/lifecycle.py:provision_site` (92-95). The Flow daemon itself is not ported (`SPEC.md:73`).
async fn provision_flow_site(ctx: &mut Ctx) -> FrappeResult<()> {
    let dir = super::server_paths(ctx)?.sites.join(&ctx.site.name);
    let secret = karat_core::random::generate_hash(48).map_err(FrappeError::internal)?;
    tokio::task::spawn_blocking(move || {
        karat_core::config::get_or_create_site_config_value(&dir, "flow_server_secret", || {
            secret.into()
        })
    })
    .await
    .map_err(FrappeError::internal)?
    .map_err(FrappeError::internal)?;
    Ok(())
}

/// `utils/install.py:create_desktop_icons_for_app` (192-210): only if `Desktop Settings` selects `Desktop Icons`.
async fn create_desktop_icons_for_app(ctx: &mut Ctx) -> FrappeResult<()> {
    if !super::uses_desktop_icons(ctx).await? {
        return Ok(());
    }
    // STUB S-DOC-12: the Desktop Icon controller is not ported yet.
    Err(FrappeError::not_implemented("create_desktop_icons_for_app"))
}

async fn studio_apps(ctx: &mut Ctx, app: &str) -> FrappeResult<Vec<Value>> {
    let filters = json!([["Studio App", "frappe_app", "=", app]]);
    get_all(ctx, "Studio App", filters).await
}

/// `studio/sync.py:before_app_uninstall` (33-38).
async fn before_app_uninstall(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    for name in studio_apps(ctx, app).await? {
        println!("Deleting Studio App {} for {app}", pyval::cstr(&name));
        delete_doc(ctx, "Studio App", &name, &DeleteOpts::default()).await?;
    }
    Ok(())
}

/// The app's Desktop Icon: named after the app title, or below that icon.
async fn desktop_icons(ctx: &mut Ctx, app: &str) -> FrappeResult<Vec<Value>> {
    let hooks = app_hooks(app).map_err(FrappeError::internal)?;
    let Some(title) = hooks.strs("app_title").first().map(|t| (*t).to_owned()) else {
        return Ok(Vec::new());
    };
    let mut icons = Vec::new();
    for field in ["name", "parent_icon"] {
        let filters = json!([["Desktop Icon", field, "=", title]]);
        for name in get_all(ctx, "Desktop Icon", filters).await? {
            if !icons.contains(&name) {
                icons.push(name);
            }
        }
    }
    Ok(icons)
}

/// `utils/install.py:delete_desktop_icons_for_app` (213-240).
async fn delete_desktop_icons_for_app(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    for name in desktop_icons(ctx, app).await? {
        delete_doc(ctx, "Desktop Icon", &name, &DeleteOpts::default()).await?;
    }
    super::commit(ctx).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A path in the frappe hook manifest that [`run`] does not know would only fail in the middle of an installation
    /// or removal, so it must show up here.
    #[test]
    fn frappe_manifest_hooks_are_known() {
        let hooks = app_hooks("frappe").unwrap();
        let mut seen = Vec::new();
        for key in [
            "before_install",
            "after_install",
            "after_sync",
            "before_uninstall",
            "after_uninstall",
            "before_app_install",
            "after_app_install",
            "before_app_uninstall",
            "after_app_uninstall",
        ] {
            for path in hooks.strs(key) {
                assert!(known(path).is_some(), "{key}: {path}");
                if key.ends_with("uninstall") {
                    check_uninstall(path).unwrap();
                }
                seen.extend(known(path));
            }
        }
        for hook in [
            Hook::BeforeInstall,
            Hook::AfterInstall,
            Hook::CreateDesktopIcons,
            Hook::ProvisionFlowSite,
            Hook::DeleteStudioApps,
            Hook::DeleteDesktopIcons,
            Hook::NotPorted,
        ] {
            assert!(seen.contains(&hook), "{hook:?}");
        }
        // Install hooks have no meaning when an app is removed; the error is not `NotImplementedError`.
        let error = check_uninstall("frappe.utils.install.before_install").unwrap_err();
        assert_eq!(error.exc, karat_core::ExcType::Exception);
    }
}
