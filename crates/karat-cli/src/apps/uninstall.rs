//! `bench uninstall-app <app>` (`frappe/installer.py:remove_app` 433-502). The deletion is in [`super::removal`].
//!
//! Different from upstream (DEV-73, DEV-88):
//! - every document to delete is checked before the first write; a type whose delete is not ported yet stops the
//!   command with the site intact, not halfway (K-M6-26);
//! - `--dry-run` does not run hooks, so it writes nothing;
//! - the backup is always a new one with all tables, and a failed backup stops the command;
//! - the app's document hooks (`doc_events`) no longer run from the first `DROP TABLE` on.
//!
//! Everything before the first `DROP TABLE` is in one transaction. After it every DocType is committed on its own;
//! the app's `Module Def` is deleted last, so the same command finds what is left.

use super::removal::{self, Removal};
use super::{ensure_app_not_frappe, lock, lock_changes, site_locks};
use crate::admin::scheduled;
use crate::backup::BackupArgs;
use crate::install;
use crate::migrate::output::Output;
use crate::site_lock::UNINSTALL_APP;
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use karat_core::cache::CacheKind;
use karat_core::{Ctx, FrappeError, FrappeResult};
use karat_sdk::hooks::keys::required_app_name;
use karat_sdk::hooks::{app_hooks, raw_app_hooks};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

/// `filelock("uninstall_app")` with the default timeout; also for the `install_app` lock.
const LOCK_TIMEOUT: Duration = Duration::from_secs(30);
const CONFIRM: &str = "All doctypes (including custom) and modules belonging to this app will be deleted. This site's own \
                       custom modules are kept. Are you sure you want to continue?";

/// Options of `bench uninstall-app`; `--force` is a global option.
#[derive(clap::Args, Debug, Clone)]
pub struct UninstallAppArgs {
    pub app: String,
    /// Skip the confirmation.
    #[arg(long, short = 'y')]
    pub yes: bool,
    /// Print what would be deleted without deleting it.
    #[arg(long)]
    pub dry_run: bool,
    /// Do not take a backup.
    #[arg(long)]
    pub no_backup: bool,
}

/// Arguments of `remove_app(app_name, dry_run, yes, no_backup, force)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoveOpts {
    pub dry_run: bool,
    pub yes: bool,
    pub no_backup: bool,
    pub force: bool,
}

/// How [`remove_app`] ended without an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    Done,
    /// The app is not installed, another app needs it, or the confirmation was answered with no.
    Kept,
    /// Stdin ended at the confirmation (`click.Abort`).
    Aborted,
}

pub async fn uninstall_app(opts: &GlobalOpts, args: UninstallAppArgs) -> anyhow::Result<()> {
    ensure_app_not_frappe(&args.app);
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    crate::signals::install()?;
    let runner = SiteRunner::new(opts).await?;
    let remove = RemoveOpts {
        dry_run: args.dry_run,
        yes: args.yes,
        no_backup: args.no_backup,
        force: opts.force,
    };
    for site in &sites {
        if remove_app(opts, &runner, site, &args.app, remove, &Output::stdout()).await?
            == Removed::Aborted
        {
            eprintln!("Aborted!");
            crate::backup::exit_now(1);
        }
    }
    Ok(())
}

/// Removes `app` from `site`.
pub async fn remove_app(
    global: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    app: &str,
    opts: RemoveOpts,
    out: &Output,
) -> Result<Removed, CliError> {
    let locks = site_locks(runner, site)?;
    let mut locks = lock(runner, site, locks, UNINSTALL_APP, LOCK_TIMEOUT).await?;
    if let Some(reason) = check_installed(runner, site, app, opts.force).await? {
        out.line(reason);
        return Ok(Removed::Kept);
    }
    out.line(format!("Uninstalling App {app} from Site {site}..."));
    if !opts.dry_run {
        let name = app.to_owned();
        runner
            .run(site, move |ctx| {
                Box::pin(async move { removal::precheck(ctx, &name).await })
            })
            .await?;
        if !opts.yes {
            match confirm() {
                Some(true) => {}
                Some(false) => return Ok(Removed::Kept),
                None => return Ok(Removed::Aborted),
            }
        }
        // `install-app` in another process can install an app that needs this app during the confirmation, so the list
        // is checked again once new installations and migrate are blocked.
        locks = lock_changes(runner, site, locks, LOCK_TIMEOUT).await?;
        if let Some(reason) = check_installed(runner, site, app, opts.force).await? {
            out.line(reason);
            return Ok(Removed::Kept);
        }
        if !opts.no_backup {
            out.line("Backing up...");
            let dump = backup(global, runner, site).await.map_err(|e| {
                CliError::Db(format!(
                    "backup of site {site} failed, so app {app} was not removed: {e}"
                ))
            })?;
            out.line(format!("Database backup: {}", dump.display()));
        }
    }
    let removal = Removal::new(app, opts.dry_run, out.clone());
    let progress = removal.progress();
    let run = runner.run(site, move |ctx| {
        Box::pin(async move { removal.run(ctx).await })
    });
    if let Err(e) = run.await {
        if progress.removed() {
            eprintln!(
                "App {app} is already removed from site {site}; what failed is a step after that."
            );
        } else if progress.dropping() {
            eprintln!(
                "Uninstall of {app} stopped after some DocTypes were deleted. Run the same command again to \
                 finish the rest. The app's `before_uninstall` hook will run again, so it must tolerate DocTypes \
                 that are already gone."
            );
        }
        return Err(e);
    }
    out.line(format!("Uninstalled App {app} from Site {site}"));
    if opts.dry_run {
        // The list is still printed, but the real uninstall will be refused.
        let name = app.to_owned();
        runner
            .run(site, move |ctx| {
                Box::pin(async move { removal::precheck(ctx, &name).await })
            })
            .await?;
    }
    drop(locks);
    Ok(Removed::Done)
}

/// [`reason_to_keep`] on `installed_apps` read from the DB again.
async fn check_installed(
    runner: &SiteRunner,
    site: &str,
    app: &str,
    force: bool,
) -> Result<Option<String>, CliError> {
    let (app, name) = (app.to_owned(), site.to_owned());
    let run = runner.run(site, move |ctx| {
        Box::pin(async move {
            ctx.site.epochs.bump(CacheKind::InstalledApps);
            reason_to_keep(ctx, &app, &name, force).await
        })
    });
    run.await
}

/// The checks of `remove_app` before the confirmation: text if the app is left alone.
async fn reason_to_keep(
    ctx: &mut Ctx,
    app: &str,
    site: &str,
    force: bool,
) -> FrappeResult<Option<String>> {
    if raw_app_hooks(app).is_none() {
        return Err(FrappeError::internal(format!(
            "App {app} is not in this binary, so its uninstall hooks cannot run. Use a binary that \
             contains it, or `karat --site {site} remove-from-installed-apps {app}`"
        )));
    }
    let installed = install::installed_apps(ctx).await?;
    if !force && !installed.iter().any(|a| a == app) {
        return Ok(Some(format!("App {app} not installed on Site {site}")));
    }
    for other in installed.iter().filter(|a| *a != app) {
        let Ok(hooks) = app_hooks(other) else {
            return Err(install::unknown_installed(ctx, other));
        };
        if hooks
            .strs("required_apps")
            .iter()
            .any(|required| required_app_name(required) == app)
        {
            return Ok(Some(format!(
                "App {app} is a dependency of {other}. Uninstall {other} first."
            )));
        }
    }
    Ok(None)
}

/// `click.confirm(CONFIRM)`: an empty answer means no. `None` if stdin ended.
fn confirm() -> Option<bool> {
    loop {
        print!("{CONFIRM} [y/N]: ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if !matches!(std::io::stdin().read_line(&mut line), Ok(n) if n > 0) {
            println!();
            return None;
        }
        match answer(&line) {
            Some(yes) => return Some(yes),
            None => println!("Error: invalid input"),
        }
    }
}

fn answer(line: &str) -> Option<bool> {
    match line.trim().to_lowercase().as_str() {
        "y" | "yes" => Some(true),
        "n" | "no" | "" => Some(false),
        _ => None,
    }
}

/// `scheduled_backup(ignore_files=True)`, but always new files and always all tables (DEV-88). Upstream reuses a backup
/// younger than six hours, which lacks the changes made after it, and follows the site's `backup.excludes`, which can
/// skip tables of the app that are about to be dropped. The result is the dump file.
pub(crate) async fn backup(
    global: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
) -> Result<PathBuf, String> {
    let info = runner
        .run(site, |ctx| Box::pin(scheduled::site_info(ctx)))
        .await
        .map_err(|e| e.to_string())?;
    let job = scheduled::Job {
        args: BackupArgs {
            ignore_backup_conf: true,
            ..BackupArgs::default()
        },
        verbose: false,
        site: site.to_owned(),
        sites_dir: global.sites.clone(),
        conf: scheduled::fresh_conf(&global.sites, site).map_err(|e| e.to_string())?,
        info,
        version: scheduled::version_of(global).map_err(|e| e.to_string())?,
        now_unix: runner.state().clock.now_utc().unix_timestamp(),
    };
    let done = scheduled::run_blocking(job)
        .await
        .map_err(|e| e.to_string())?;
    Ok(done.db)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn uninstall_app_arguments() {
        let cli = Cli::try_parse_from([
            "karat",
            "--site",
            "a",
            "uninstall-app",
            "x",
            "-y",
            "--dry-run",
            "--no-backup",
            "--force",
        ])
        .unwrap();
        assert!(cli.global.force);
        let Command::UninstallApp(args) = cli.command else {
            panic!("not uninstall-app");
        };
        assert!(args.yes && args.dry_run && args.no_backup);
        assert_eq!(args.app, "x");
    }

    #[test]
    fn confirmation_answers() {
        assert_eq!(answer("Y\n"), Some(true));
        assert_eq!(answer(" yes "), Some(true));
        assert_eq!(answer("\n"), Some(false));
        assert_eq!(answer("no"), Some(false));
        assert_eq!(answer("ya"), None);
    }
}
