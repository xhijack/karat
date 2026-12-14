//! Resolusi site perintah CLI (`frappe/utils/bench_helper.py:get_sites`, `frappe/commands/__init__.py:get_site`) dan
//! `Ctx` latar per site ([`SiteRunner`], M5-D15; padanan `frappe.init(site)` + `frappe.connect()` +
//! `frappe.db.commit()` + `frappe.destroy()` di setiap perintah `frappe/commands/*`).

use crate::{CliError, GlobalOpts};
use karat_core::{BoxFuture, Ctx, FrappeResult, RequestHead};
use karat_http::{AppConfig, AppState};
use std::path::Path;

/// Ukuran pool MariaDB per site untuk proses CLI: satu `Ctx` kerja ditambah `Ctx` job after-commit berurutan.
pub const CLI_DB_MAX_CONNECTIONS: u32 = 2;

/// `frappe.utils.get_sites(sites_path)` (`utils/__init__.py:772-788`): direktori di `sites_path` yang bukan symlink
/// dan memuat `site_config.json`, terurut.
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

/// `bench_helper.py:get_sites(site_arg)`: `--site all` = semua site ([`all_sites`]); nama site eksplisit apa adanya
/// (tanpa cek keberadaan); env `FRAPPE_SITE`; `default_site` dari `common_site_config.json`; `currentsite.txt` tidak
/// didukung lagi dan hanya memberi peringatan. Tanpa semuanya: daftar kosong (perintah yang butuh site lalu gagal
/// [`CliError::SiteNotSpecified`] lewat [`get_site`]).
pub fn get_sites(opts: &GlobalOpts) -> Result<Vec<String>, CliError> {
    get_sites_with_env(opts, &|k| std::env::var(k).ok())
}

fn get_sites_with_env(
    opts: &GlobalOpts,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<String>, CliError> {
    match opts.site.as_deref() {
        Some("all") => return all_sites(&opts.sites),
        Some(site) if !site.is_empty() => return Ok(vec![site.to_owned()]),
        _ => {}
    }
    if let Some(site) = env("FRAPPE_SITE").filter(|s| !s.is_empty()) {
        return Ok(vec![site]);
    }
    let common = karat_core::config::common_site_config(&opts.sites)?;
    if let Some(site) = common.str("default_site").filter(|s| !s.is_empty()) {
        return Ok(vec![site.to_owned()]);
    }
    // `frappe.read_file("currentsite.txt")` (relatif ke direktori sites, cwd bench) hanya untuk peringatan.
    if let Ok(site) = std::fs::read_to_string(opts.sites.join("currentsite.txt"))
        && !site.trim().is_empty()
    {
        println!("{}", currentsite_warning(&site));
    }
    Ok(Vec::new())
}

/// Teks peringatan `currentsite.txt` (`click.secho(dedent(...), fg="red")`; warna tidak dipakai).
fn currentsite_warning(site: &str) -> String {
    format!(
        "\nWARNING: currentsite.txt is not supported anymore for setting default site. Use following command to set \
         it as default site.\n$ bench use {site}"
    )
}

/// `frappe/commands/__init__.py:get_site(context)`: site pertama, atau [`CliError::SiteNotSpecified`].
pub fn get_site(sites: &[String]) -> Result<&str, CliError> {
    sites
        .first()
        .map(String::as_str)
        .ok_or(CliError::SiteNotSpecified)
}

/// `Ctx` latar per site untuk perintah CLI, worker, dan scheduler (M5-D15): komposisi registri yang sama dengan `karat
/// serve` ([`crate::composed_registry`], termasuk antrean job), pool kecil, jam sistem.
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
    /// Bangun komposisi dan `AppState` untuk direktori `opts.sites`/`opts.apps`.
    pub async fn new(opts: &GlobalOpts) -> Result<SiteRunner, CliError> {
        let registry = crate::composed_registry(opts)?;
        let config = AppConfig {
            sites: opts.sites.clone(),
            apps: opts.apps.clone(),
            db_max_connections: CLI_DB_MAX_CONNECTIONS,
            ..AppConfig::default()
        };
        let state = AppState::new(config, registry).map_err(CliError::from_registry)?;
        Ok(SiteRunner { state })
    }

    /// `AppState` komposisi (worker S10 membangun `Ctx` job dari sini).
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Jalankan `f` di `Ctx` latar site `site`: `frappe.init(site)` (site wajib ada: [`CliError::IncorrectSitePath`]),
    /// `frappe.connect()` (user `Administrator`, `RequestHead::none()`: `frappe.request` tidak ada), jembatan dan
    /// Dispatcher terpasang seperti pipeline (`after_commit_jobs::install_background`). `Ok` -> `frappe.db.commit()`,
    /// `Err` -> rollback; lalu antrean after-commit dijalankan (realtime, invalidasi, job antrean Inline) dengan `Ctx`
    /// job berjembatan, seperti runner request. Galat commit menjadi [`CliError::Db`], exception `f` menjadi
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

    /// Direktori sites sementara per uji, dihapus saat drop.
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
            verbose: false,
            force: false,
        }
    }

    /// `get_sites()`: direktori ber-`site_config.json`, bukan symlink, terurut; berkas dan direktori tanpa config
    /// dilewati.
    #[test]
    fn all_sites_seperti_frappe() {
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

    /// Urutan `bench_helper.py:get_sites`: `--site` (tanpa cek keberadaan), `FRAPPE_SITE`, `default_site`, lalu
    /// kosong.
    #[test]
    fn urutan_resolusi_site() {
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
    fn get_site_dan_peringatan() {
        assert_eq!(get_site(&["a".to_owned(), "b".to_owned()]).unwrap(), "a");
        assert!(matches!(get_site(&[]), Err(CliError::SiteNotSpecified)));
        assert_eq!(
            currentsite_warning("x.localhost\n"),
            "\nWARNING: currentsite.txt is not supported anymore for setting default site. Use following command \
             to set it as default site.\n$ bench use x.localhost\n"
        );
    }

    /// Sisipkan baris uji, enqueue job yang tidak terdaftar (antrean Inline menjalankannya sesudah commit dan hanya
    /// mencatat galatnya), lalu gagal bila `fail`.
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
                return Err(ctx.throw(karat_core::ExcType::ValidationError, "gagal"));
            }
            Ok(())
        })
    }

    /// `SiteRunner` terhadap DB pribadi (`KARAT_TEST_SITES`, site `karat.localhost` dari `scripts/karat-env.sh`):
    /// `Ctx` latar Administrator tanpa request dengan jembatan dan antrean job, commit bila `Ok`, rollback bila `Err`,
    /// site yang tidak ada = `IncorrectSitePath`. Tabel uji dibuat dan dihapus sendiri.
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
