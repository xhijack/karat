//! `bench remove-from-installed-apps <app>`: the only way to open a site that has an app outside this binary
//! (DEV-72). The app's DocTypes, tables, and data are not touched.

use super::{ensure_app_not_frappe, lock_changes, site_locks};
use crate::install;
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use karat_sdk::hooks::raw_app_hooks;
use std::time::Duration;

/// Same as `install-app`; upstream takes no lock here.
const LOCK_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(clap::Args, Debug, Clone)]
pub struct RemoveFromInstalledAppsArgs {
    pub app: String,
}

pub async fn remove_from_installed_apps(
    opts: &GlobalOpts,
    args: RemoveFromInstalledAppsArgs,
) -> anyhow::Result<()> {
    ensure_app_not_frappe(&args.app);
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    let app = args.app.as_str();
    let runner = SiteRunner::new(opts).await?;
    let mut removed = false;
    for site in &sites {
        if remove_from_site(&runner, site, app).await? {
            removed = true;
        } else {
            eprintln!("App {app} is not installed on site {site}");
        }
    }
    if !removed {
        return Ok(());
    }
    if raw_app_hooks(app).is_none() {
        eprintln!(
            "App {app} is not in this binary. Its data stays on the site, but `karat migrate` will drop the DocType documents \
             of {app} (not its tables) because their files are not found."
        );
    } else {
        tracing::info!(
            app,
            "the app data stays on the site, but `karat migrate` will drop its DocType documents (not its tables)"
        );
    }
    Ok(())
}

/// One site: `installed_apps` is updated, then all site caches are dropped. The result is `false` if the app is not
/// installed there.
pub async fn remove_from_site(
    runner: &SiteRunner,
    site: &str,
    app: &str,
) -> Result<bool, CliError> {
    let locks = site_locks(runner, site)?;
    let _locks = lock_changes(runner, site, locks, LOCK_TIMEOUT).await?;
    let app = app.to_owned();
    let run = runner.run(site, move |ctx| {
        Box::pin(async move {
            let removed = install::remove_from_installed_apps(ctx, &app).await?;
            install::clear_cache(ctx).await?;
            Ok(removed)
        })
    });
    run.await
}
