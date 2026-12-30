//! `karat install-app`, `uninstall-app`, `list-apps`, and `remove-from-installed-apps` (`frappe/commands/site.py`
//! 537-616 and 974-1021; FR-SDK-2, docs/m6/sdk.md 5.4). The installation itself is in [`crate::install`].
//!
//! Running `karat serve`, `worker`, and `schedule` processes see the result without a restart: the app list, hooks,
//! site gate, and meta are cached per process with an epoch, and every command announces
//! `CacheKind::InstalledApps` (`karat_db::globals::clear_installed_apps`) and then `CacheKind::All`
//! (`karat_meta::cache::clear_site_cache`) through the Redis invalidation channel.

mod install;
mod list;
pub(crate) mod removal;
mod remove;
pub mod uninstall;

pub use install::{Failure, InstallAppArgs, install_app, install_apps};
pub use list::{ListAppsArgs, SiteApps, list_apps, site_apps};
pub use remove::{RemoveFromInstalledAppsArgs, remove_from_installed_apps, remove_from_site};
pub use uninstall::{UninstallAppArgs, uninstall_app};

use crate::CliError;
use crate::site_lock::{INSTALL_APP, SiteLocks};
use crate::sites::SiteRunner;
use karat_core::FrappeError;
use karat_core::config::ConfigError;
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use std::time::Duration;

/// `ensure_app_not_frappe(app)` (1607-1616).
fn ensure_app_not_frappe(app: &str) {
    if app == "frappe" {
        println!("You cannot remove or uninstall the app `frappe`");
        crate::backup::exit_now(1);
    }
}

/// The locks of `site`, none of them taken yet.
fn site_locks(runner: &SiteRunner, site: &str) -> Result<SiteLocks, CliError> {
    let sites = &runner.state().sites;
    // `FileLock` creates its directory, also for a site that does not exist.
    if !sites.exists(site) {
        return Err(CliError::IncorrectSitePath(site.to_owned()));
    }
    Ok(SiteLocks::new(&sites.sites_path().join(site)))
}

/// `filelock(name, timeout)`; a timeout is also logged in the Error Log.
async fn lock(
    runner: &SiteRunner,
    site: &str,
    mut locks: SiteLocks,
    name: &'static str,
    timeout: Duration,
) -> Result<SiteLocks, CliError> {
    let taken = tokio::task::spawn_blocking(move || locks.take(name, timeout).map(|()| locks));
    let refused = match taken.await {
        Ok(Ok(locks)) => return Ok(locks),
        Ok(Err(refused)) => refused,
        Err(e) => return Err(CliError::Frappe(FrappeError::internal(e))),
    };
    if let ConfigError::LockTimeout { path, .. } = &refused.error
        && !refused.replaces_db()
    {
        let title = format!("Filelock: Failed to aquire {}", path.display());
        let exc = FrappeError::internal(&refused.error);
        let logged = runner.run(site, move |ctx| {
            Box::pin(async move {
                let args = LogErrorArgs {
                    title: Some(&title),
                    exc: Some(&exc),
                    ..LogErrorArgs::default()
                };
                log_error_with(ctx, args).await?;
                Ok(())
            })
        });
        if let Err(e) = logged.await {
            tracing::warn!(site, error = %e, "the lock that was not obtained is not recorded in the Error Log");
        }
    }
    Err(refused.into())
}

/// The locks for changing the apps of `site`: waits at most `timeout` for `install_app`, then takes the migrate lock
/// without waiting.
async fn lock_changes(
    runner: &SiteRunner,
    site: &str,
    locks: SiteLocks,
    timeout: Duration,
) -> Result<SiteLocks, CliError> {
    let mut locks = lock(runner, site, locks, INSTALL_APP, timeout).await?;
    locks.take_rest(Duration::ZERO)?;
    Ok(locks)
}
