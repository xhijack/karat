//! `bench install-app [--force] <app>...`.

use super::{lock_changes, site_locks};
use crate::install::{self, InstallError, InstallOpts};
use crate::restore::announce;
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
use std::time::Duration;

/// `filelock("install_app", timeout=1)`.
const LOCK_TIMEOUT: Duration = Duration::from_secs(1);

/// Options of `bench install-app`; `--force` is a global option.
#[derive(clap::Args, Debug, Clone)]
pub struct InstallAppArgs {
    /// App name, one or more.
    // Its default id is `apps`, the same as the global option `--apps` (app source directories) that clap spreads to
    // subcommands.
    #[arg(id = "app_names", value_name = "APPS")]
    pub apps: Vec<String>,
}

/// Apps that [`install_apps`] failed to install.
#[derive(Debug)]
pub struct Failure {
    pub site: String,
    pub app: String,
    pub error: InstallError,
}

/// [`install_apps`]; exit code 1 if any app failed.
pub async fn install_app(opts: &GlobalOpts, args: InstallAppArgs) -> anyhow::Result<()> {
    if !install_apps(opts, &args.apps).await?.is_empty() {
        crate::backup::exit_now(1);
    }
    Ok(())
}

/// Installs `apps` on every site. An app that fails is printed and the next app is still tried. Every app has its own
/// transaction (DEV-88), so an app that succeeded is not lost because another app failed.
pub async fn install_apps(opts: &GlobalOpts, apps: &[String]) -> anyhow::Result<Vec<Failure>> {
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    crate::signals::install()?;
    let runner = SiteRunner::new(opts).await?;
    let install = InstallOpts {
        force: opts.force,
        verbose: opts.verbose,
        ..InstallOpts::default()
    };
    let mut failures = Vec::new();
    for site in &sites {
        let locks = site_locks(&runner, site)?;
        let _locks = lock_changes(&runner, site, locks, LOCK_TIMEOUT).await?;
        for app in apps {
            if let Err(error) = install_on_site(&runner, site, app, install).await? {
                println!("An error occurred while installing {app}: {error}");
                failures.push(Failure {
                    site: site.clone(),
                    app: app.clone(),
                    error,
                });
            }
        }
    }
    Ok(failures)
}

/// Outer error: the site cannot be opened. Inner error: the installation failed and the rest was rolled back.
async fn install_on_site(
    runner: &SiteRunner,
    site: &str,
    app: &str,
    opts: InstallOpts,
) -> Result<Result<(), InstallError>, CliError> {
    let app = app.to_owned();
    let run = runner.run(site, move |ctx| {
        Box::pin(async move {
            let result = install::install_app(ctx, &app, &opts).await;
            if result.is_err() {
                ctx.db.rollback_and_chain().await?;
            }
            Ok(result)
        })
    });
    let result = run.await?;
    // `install_app` announces before its last commit: without this a site can be held (FR-CLI-12) because the app's
    // patches are not visible as logged yet.
    announce(runner, site).await;
    Ok(result)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn several_apps_and_force() {
        let parse = |args: &[&str]| {
            let cli = Cli::try_parse_from([&["karat", "--site", "a"], args].concat()).unwrap();
            let Command::InstallApp(install) = cli.command else {
                panic!("not install-app");
            };
            (cli.global, install.apps)
        };
        let (global, apps) = parse(&["install-app", "satu", "dua", "--force"]);
        assert!(global.force);
        assert_eq!(apps, ["satu", "dua"]);
        // The global option `--apps` (source directories) is not the list of apps to install, wherever it is written.
        for args in [
            ["--apps", "/sumber", "install-app", "satu"],
            ["install-app", "satu", "--apps", "/sumber"],
        ] {
            let (global, apps) = parse(&args);
            assert_eq!(global.apps, std::path::Path::new("/sumber"));
            assert_eq!(apps, ["satu"]);
        }
        // `nargs=-1`: without an app nothing is installed.
        assert!(parse(&["install-app"]).1.is_empty());
    }
}
