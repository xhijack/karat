//! Process configuration from the global options, used by all commands (K-M6-7, R0A-8; docs/m6/interfaces.md section
//! 2): one place that decides the source of app files (`--apps`/`KARAT_APPS` or embedded) and of Desk assets
//! (`--assets`/`KARAT_ASSETS` or the embedded bundle).

use crate::GlobalOpts;
use karat_core::AppFiles;
use karat_http::{AppConfig, AssetSource};
use karat_upstream::Pack;

/// Rust app packages compiled into this binary ([`karat_sdk::app::apps`]), without `frappe`.
fn embedded_apps() -> Vec<(String, &'static Pack)> {
    karat_sdk::app::apps()
        .iter()
        .map(|def| (def.name.to_owned(), def.files))
        .collect()
}

/// [`AppConfig`] for `serve`, `dev`, `worker`, `schedule`, and [`crate::SiteRunner`].
pub fn app_config(opts: &GlobalOpts, db_max_connections: u32) -> AppConfig {
    AppConfig {
        sites: opts.sites.clone(),
        assets: AssetSource::select(opts.assets.clone()),
        apps: opts.apps.clone(),
        embedded_apps: embedded_apps(),
        db_max_connections,
        ..AppConfig::default()
    }
}

/// App files for commands without an `AppState` (`version`, `restore`, backup header); the source is the same as in
/// [`app_config`].
pub fn app_files(opts: &GlobalOpts) -> AppFiles {
    karat_http::layered_apps(opts.apps.clone(), embedded_apps())
}

/// Checks the sources at start (`serve`, `dev`): logs `source_name=` per app and for the assets, then compiles the www
/// templates so that a template minijinja rejects fails the start, not the first request (www 5.4).
pub(crate) fn check_sources(config: &AppConfig) -> anyhow::Result<()> {
    let files = karat_http::layered_apps(config.apps.clone(), config.embedded_apps.clone());
    for app in files.apps() {
        if let Some(source) = files.source(&app) {
            tracing::info!(%app, source_name = %source, "app files");
        }
    }
    tracing::info!(source_name = %config.assets, "Desk assets");
    if matches!(config.assets.stat("assets.json"), Ok(None) | Err(_)) {
        tracing::warn!(
            source_name = %config.assets,
            "assets.json does not exist: Desk pages cannot be loaded (make karat-env, or a binary with the bundle)"
        );
    }
    let apps: Vec<String> = karat_sdk::hooks::KNOWN_APPS
        .into_iter()
        .chain(karat_sdk::app::apps().iter().map(|def| def.name))
        .map(str::to_owned)
        .collect();
    karat_desk::www::env::build(files, &config.assets, &apps)
        .map_err(|e| anyhow::anyhow!("invalid www template: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::AppSource;
    use std::path::PathBuf;

    fn opts(dir: &std::path::Path) -> GlobalOpts {
        GlobalOpts {
            site: None,
            sites: dir.join("sites"),
            apps: dir.join("apps"),
            assets: dir.join("assets"),
            verbose: false,
            force: false,
        }
    }

    /// Acceptance 1 of M6 uses empty `--apps`/`--assets` directories: all app files come from the binary and the www
    /// templates still compile.
    #[test]
    fn empty_directory_uses_embedded_pack() {
        let dir = std::env::temp_dir().join(format!("karat-appcfg-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("apps")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        for o in [opts(&dir), opts(&PathBuf::from("/tidak/ada"))] {
            let files = app_files(&o);
            assert!(matches!(files.source("frappe"), Some(AppSource::Pack(_))));
            assert_eq!(files.apps(), ["frappe"]);
            check_sources(&app_config(&o, 3)).unwrap();
        }
        let config = app_config(&opts(&dir), 3);
        assert_eq!(config.db_max_connections, 3);
        assert_eq!(config.sites, dir.join("sites"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `<root>/<app>/<app>/` on disk wins over the embedded package.
    #[test]
    fn app_directory_wins() {
        let dir = std::env::temp_dir().join(format!("karat-appcfg-dir-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("apps/frappe/frappe")).unwrap();
        let files = app_files(&opts(&dir));
        assert!(
            matches!(files.source("frappe"), Some(AppSource::Dir(p)) if p == dir.join("apps/frappe/frappe"))
        );
        assert_eq!(files.read("frappe", "hooks.py").unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
