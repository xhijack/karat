//! Site resolution of the CLI commands (`frappe/utils/bench_helper.py:get_sites`,
//! `frappe/commands/__init__.py:get_site`) and a background `Ctx` per site ([`SiteRunner`], M5-D15; the equivalent of
//! `frappe.init(site)` + `frappe.connect()` + `frappe.db.commit()` + `frappe.destroy()` in every command of
//! `frappe/commands/*`).

use crate::{CliError, GlobalOpts};
use karat_core::{BoxFuture, Ctx, FrappeResult, RequestHead};
use karat_http::AppState;
use std::path::Path;

/// MariaDB pool size per site for a CLI process: one working `Ctx` plus the `Ctx`s of after-commit jobs, one at a time.
pub const CLI_DB_MAX_CONNECTIONS: u32 = 2;

/// `frappe.utils.get_sites(sites_path)` (`utils/__init__.py:772-788`): directories in `sites_path` that are not
/// symlinks and contain a `site_config.json`, sorted.
pub fn all_sites(sites_path: &Path) -> Result<Vec<String>, CliError> {
    let io_err = |source| CliError::Io {
        path: sites_path.to_owned(),
        source,
    };
    let mut sites = Vec::new();
    for entry in std::fs::read_dir(sites_path).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let path = entry.path();
        let is_link = std::fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true);
        if !is_link && path.is_dir() && path.join("site_config.json").exists() {
            sites.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    sites.sort();
    Ok(sites)
}

/// `frappe.init(site)`: `SITE_NAME_PATTERN` (`frappe/__init__.py` 80, 163). Checked before any other step, because a
/// name with `/` can point to an existing site. The name `.` and names containing `..` pass that pattern, but
/// `karat_db::site_exists` does not serve them, so they are rejected here too (DEV-60).
pub(crate) fn check_site_name(site: &str) -> Result<(), CliError> {
    if karat_http::site::is_valid_site_name(site) && site != "." && !site.contains("..") {
        Ok(())
    } else {
        Err(CliError::InvalidSiteName(site.to_owned()))
    }
}

/// `bench_helper.py:get_sites(site_arg)`, in this order: `--site all` = all sites ([`all_sites`]); an explicit site
/// name; the env `FRAPPE_SITE`; `default_site` from `common_site_config.json`. `currentsite.txt` is no longer supported
/// and only gives a warning. Without any of them: an empty list (a command that needs a site then fails with
/// [`CliError::SiteNotSpecified`] through [`get_site`]).
///
/// Whether the site exists is not checked here, but its name must be valid ([`check_site_name`]): every upstream
/// command calls `frappe.init(site)`.
pub fn get_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError> {
    get_sites_with_env(opts, &|k| std::env::var(k).ok())
}

fn get_sites_with_env(
    opts: &GlobalOpts,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<String>, CliError> {
    let one = |site: &str| check_site_name(site).map(|()| vec![site.to_owned()]);
    match opts.site.as_deref() {
        Some("all") => return all_sites(&opts.sites),
        Some(site) if !site.is_empty() => return one(site),
        _ => {}
    }
    if let Some(site) = env("FRAPPE_SITE").filter(|s| !s.is_empty()) {
        return one(&site);
    }
    let common = karat_core::config::common_site_config(&opts.sites)?;
    if let Some(site) = common.str("default_site").filter(|s| !s.is_empty()) {
        return one(site);
    }
    // `frappe.read_file("currentsite.txt")` (relative to the sites directory, the bench cwd), only for the warning.
    if let Ok(site) = std::fs::read_to_string(opts.sites.join("currentsite.txt"))
        && !site.trim().is_empty()
    {
        println!("{}", currentsite_warning(&site));
    }
    Ok(Vec::new())
}

/// The `currentsite.txt` warning text (`click.secho(dedent(...), fg="red")`; the colour is not used).
fn currentsite_warning(site: &str) -> String {
    format!(
        "\nWARNING: currentsite.txt is not supported anymore for setting default site. Use following command to set \
         it as default site.\n$ bench use {site}"
    )
}

/// `frappe/commands/__init__.py:get_site(context)`: the first site, or [`CliError::SiteNotSpecified`].
pub fn get_site(sites: &[String]) -> Result<&str, CliError> {
    sites
        .first()
        .map(String::as_str)
        .ok_or(CliError::SiteNotSpecified)
}

/// A background `Ctx` per site for CLI commands, the worker, and the scheduler (M5-D15): the same registry composition
/// as `karat serve` ([`crate::composed_registry`], including the job queue), a small pool, the system clock.
pub struct SiteRunner {
    state: AppState,
}

impl std::fmt::Debug for SiteRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiteRunner")
            .field("state", &self.state)
            .finish()
    }
}

impl SiteRunner {
    /// Builds the composition and `AppState` from [`crate::app_config`].
    pub async fn new(opts: &GlobalOpts) -> Result<SiteRunner, CliError> {
        let registry = crate::composed_registry(opts)?;
        let config = crate::app_config::app_config(opts, CLI_DB_MAX_CONNECTIONS);
        let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
        Ok(SiteRunner { state })
    }

    /// The `AppState` of the composition (the S10 worker builds job `Ctx`s from it).
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Runs `f` in a background `Ctx` of the site `site`: `frappe.init(site)` (the site must exist:
    /// [`CliError::IncorrectSitePath`]), `frappe.connect()` (user `Administrator`, `RequestHead::none()`: there is no
    /// `frappe.request`), with the bridges and Dispatcher installed as in the pipeline
    /// (`after_commit_jobs::install_background`). `Ok` -> `frappe.db.commit()`, `Err` -> rollback; then the
    /// after-commit queue runs (realtime, invalidation, jobs of the Inline queue) with a job `Ctx` that has the
    /// bridges, like the request runner. A commit error becomes [`CliError::Db`], an exception of `f` becomes
    /// [`CliError::Frappe`].
    pub async fn run<T, F>(&self, site: &str, f: F) -> Result<T, CliError>
    where
        F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<T>> + Send,
        T: Send,
    {
        if !self.state.sites.exists(site) {
            return Err(CliError::IncorrectSitePath(site.to_owned()));
        }
        let site_arc = self
            .state
            .sites
            .get(site)
            .await
            .map_err(|e| CliError::Db(e.to_string()))?;
        let system_settings = karat_db::singles::get_detached(&site_arc, "System Settings")
            .await
            .map_err(|e| CliError::Db(e.to_string()))?;
        let mut ctx = Ctx::new(
            site_arc,
            RequestHead::none(),
            self.state.clock.clone(),
            system_settings,
        );
        ctx.set_user("Administrator", Some("System User".to_owned()));
        karat_http::after_commit_jobs::install_background(&self.state, &mut ctx);
        let result = f(&mut ctx).await;
        let finished = match &result {
            Ok(_) => ctx.db.commit_and_chain().await,
            Err(_) => ctx.db.rollback_and_chain().await,
        };
        let state = &self.state;
        let make = |parent: &Ctx, user: &str| {
            let mut job = karat_http::after_commit::job_ctx(parent, user);
            karat_http::after_commit_jobs::install_background(state, &mut job);
            job
        };
        karat_http::after_commit::run_ready(&mut ctx, &make).await;
        let value = result.map_err(CliError::Frappe)?;
        finished.map_err(|e| CliError::Db(e.to_string()))?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::path::PathBuf;

    /// A temporary sites directory per test, deleted on drop.
    struct TempSites(PathBuf);

    impl TempSites {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("karat-cli-sites-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn site(&self, name: &str) {
            std::fs::create_dir_all(self.0.join(name)).unwrap();
            std::fs::write(self.0.join(name).join("site_config.json"), "{}").unwrap();
        }
    }

    impl Drop for TempSites {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn opts(sites: &Path, site: Option<&str>) -> GlobalOpts {
        GlobalOpts {
            site: site.map(str::to_owned),
            sites: sites.to_owned(),
            apps: PathBuf::from("var/apps"),
            assets: PathBuf::from("var/assets"),
            verbose: false,
            force: false,
        }
    }

    /// `get_sites()`: directories with a `site_config.json`, not symlinks, sorted; files and directories without a
    /// config are skipped.
    #[test]
    fn all_sites_matches_frappe() {
        let t = TempSites::new("all");
        t.site("b.localhost");
        t.site("a.localhost");
        std::fs::create_dir_all(t.0.join("assets")).unwrap();
        std::fs::write(t.0.join("common_site_config.json"), "{}").unwrap();
        std::os::unix::fs::symlink(t.0.join("a.localhost"), t.0.join("link.localhost")).unwrap();
        assert_eq!(all_sites(&t.0).unwrap(), ["a.localhost", "b.localhost"]);
        let o = opts(&t.0, Some("all"));
        assert_eq!(get_sites(&o).unwrap(), ["a.localhost", "b.localhost"]);
        assert!(matches!(
            all_sites(&t.0.join("tidak-ada")),
            Err(CliError::Io { .. })
        ));
    }

    /// The order of `bench_helper.py:get_sites`: `--site` (without an existence check), `FRAPPE_SITE`, `default_site`,
    /// then empty.
    #[test]
    fn site_resolution_order() {
        let t = TempSites::new("urut");
        t.site("a.localhost");
        std::fs::write(
            t.0.join("common_site_config.json"),
            r#"{"default_site": "def.localhost"}"#,
        )
        .unwrap();
        let none = |_: &str| None;
        let env = |k: &str| (k == "FRAPPE_SITE").then(|| "env.localhost".to_owned());
        let o = opts(&t.0, Some("x.localhost"));
        assert_eq!(get_sites_with_env(&o, &env).unwrap(), ["x.localhost"]);
        let o = opts(&t.0, None);
        assert_eq!(get_sites_with_env(&o, &env).unwrap(), ["env.localhost"]);
        assert_eq!(get_sites_with_env(&o, &none).unwrap(), ["def.localhost"]);
        let o = opts(&t.0, Some(""));
        assert_eq!(get_sites_with_env(&o, &none).unwrap(), ["def.localhost"]);
        std::fs::write(t.0.join("common_site_config.json"), "{}").unwrap();
        std::fs::write(t.0.join("currentsite.txt"), "a.localhost\n").unwrap();
        assert!(get_sites_with_env(&o, &none).unwrap().is_empty());
        std::fs::write(t.0.join("common_site_config.json"), "[]").unwrap();
        assert!(matches!(
            get_sites_with_env(&o, &none),
            Err(CliError::Config(_))
        ));
    }

    #[test]
    fn site_names() {
        for good in ["ada.localhost", "a_b-c.9", "frappe", "all"] {
            assert!(check_site_name(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            ".",
            "..",
            "...",
            "toko..localhost",
            "a/b",
            "ada.localhost/",
            "/a",
            "situs saya",
            "a:8000",
            "é",
        ] {
            let e = check_site_name(bad).unwrap_err();
            assert_eq!(e.to_string(), format!("Invalid site name `{bad}`"));
            assert_eq!(e.exit_code(), 1);
        }
    }

    /// An invalid name is rejected from all three sources.
    #[test]
    fn get_sites_rejects_names() {
        let t = TempSites::new("nama");
        t.site("a.localhost");
        let bad = r#"{"default_site": "a.localhost/"}"#;
        std::fs::write(t.0.join("common_site_config.json"), bad).unwrap();
        let none = |_: &str| None;
        let env = |k: &str| (k == "FRAPPE_SITE").then(|| "../a.localhost".to_owned());
        let named = opts(&t.0, Some("a.localhost/"));
        let unnamed = opts(&t.0, None);
        for result in [
            get_sites_with_env(&named, &none),
            get_sites_with_env(&unnamed, &env),
            get_sites_with_env(&unnamed, &none),
        ] {
            assert!(
                matches!(result, Err(CliError::InvalidSiteName(_))),
                "{result:?}"
            );
        }
    }

    #[test]
    fn get_site_and_warnings() {
        assert_eq!(get_site(&["a".to_owned(), "b".to_owned()]).unwrap(), "a");
        assert!(matches!(get_site(&[]), Err(CliError::SiteNotSpecified)));
        assert_eq!(
            currentsite_warning("x.localhost\n"),
            "\nWARNING: currentsite.txt is not supported anymore for setting default site. Use following command \
             to set it as default site.\n$ bench use x.localhost\n"
        );
    }

    /// Inserts a test row, enqueues an unregistered job (the Inline queue runs it after commit and only
    /// logs its error), then fails if `fail`.
    fn insert_probe<'a>(
        ctx: &'a mut Ctx,
        id: &'static str,
        fail: bool,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            karat_db::execute(
                &mut ctx.db,
                "insert into karat_s5_runner_probe (id) values (?)",
                &[karat_core::Value::from(id)],
            )
            .await
            .map_err(karat_core::FrappeError::internal)?;
            ctx.enqueue(karat_core::jobs::EnqueueRequest::new(
                "karat.test.tidak_ada",
            ))
            .await?;
            if fail {
                return Err(ctx.throw(karat_core::ExcType::ValidationError, "failed"));
            }
            Ok(())
        })
    }

    /// `SiteRunner` against a private DB (`KARAT_TEST_SITES`, site `karat.localhost` from `scripts/karat-env.sh`): a
    /// background Administrator `Ctx` without a request, with the bridges and the job queue, commit on `Ok`, rollback
    /// on `Err`, a missing site = `IncorrectSitePath`. The test table is created and dropped by the test itself.
    #[tokio::test]
    async fn site_runner_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            return;
        };
        let o = opts(Path::new(&sites), None);
        let runner = SiteRunner::new(&o).await.unwrap();
        let missing = runner
            .run("tidak-ada.localhost", |_| Box::pin(async { Ok(()) }))
            .await;
        assert!(matches!(missing, Err(CliError::IncorrectSitePath(_))));

        let site = "karat.localhost";
        let info = runner
            .run(site, |ctx| {
                Box::pin(async move {
                    Ok((
                        ctx.user.clone(),
                        ctx.is_system_user(),
                        ctx.request.is_none(),
                        ctx.ext
                            .get::<std::sync::Arc<dyn karat_core::jobs::JobQueue>>()
                            .is_some(),
                        karat_http::bridge::perm_bridge(ctx).is_some(),
                        karat_http::bridge::method_caller(ctx).is_some(),
                    ))
                })
            })
            .await
            .unwrap();
        assert_eq!(
            info,
            ("Administrator".to_owned(), true, true, true, true, true)
        );

        let pool = runner.state().sites.get(site).await.unwrap().pool.clone();
        let mut conn = pool.acquire().await.unwrap();
        karat_db::execute_conn(
            &mut conn,
            "create table if not exists karat_s5_runner_probe (id varchar(140) primary key)",
            &[],
        )
        .await
        .unwrap();
        karat_db::execute_conn(&mut conn, "delete from karat_s5_runner_probe", &[])
            .await
            .unwrap();
        drop(conn);
        runner
            .run(site, |ctx| insert_probe(ctx, "commit", false))
            .await
            .unwrap();
        let err = runner
            .run(site, |ctx| insert_probe(ctx, "rollback", true))
            .await
            .unwrap_err();
        assert!(
            matches!(err, CliError::Frappe(ref e) if e.exc == karat_core::ExcType::ValidationError)
        );
        let mut conn = pool.acquire().await.unwrap();
        let rows = karat_db::sql_conn(
            &mut conn,
            "select id from karat_s5_runner_probe order by id",
            &[],
        )
        .await
        .unwrap();
        karat_db::execute_conn(&mut conn, "drop table karat_s5_runner_probe", &[])
            .await
            .unwrap();
        let ids: Vec<String> = rows
            .iter()
            .map(|r| {
                r.get("id")
                    .and_then(karat_core::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        assert_eq!(ids, ["commit"]);
    }
}
