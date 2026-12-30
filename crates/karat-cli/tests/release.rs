//! `karat migrate --all-sites` (FR-CLI-11, FR-CLI-12, DEV-74, U10) over two sites filled with fixtures, with a server
//! running throughout the test. For every point of failure it checks the state of the site afterwards, the content of
//! its DB, and a rerun of the same command:
//!
//! - rejected before anything is touched, failure in backup, failure in a patch, failure in `tearDown`, a skipped
//!   patch, config that cannot be put back, restore that is interrupted or rejected by the DB server, SIGINT before and
//!   after migrate starts, and SIGKILL;
//! - the backup from before the first migrate survives backup retention and reruns, and restores the site to its state
//!   before migrate;
//! - jobs that are already running are waited for before the backup, up to the limit, and other jobs are left in the
//!   queue while the site is closed;
//! - a site that fails does not stop the next site, and the server follows all of it without a restart.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s18 KARAT_TEST_DB_ROOT_PASSWORD=... KARAT_JOBS_BACKEND=inline \
//!   cargo test -p karat-cli --test release
//! ```
//!
//! Skipped without the first two env variables. This test creates the DBs and users `karat_m6s18_rilis_*` from
//! `fixtures/snapshot.sql.gz` and drops them. A release upgrade with two binaries: `scripts/m6-acceptance6.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::app::{App, AppRegistrar};
use karat_cli::backup::{BackupArgs, backup_sites};
use karat_cli::mariadb::{DbParams, run_sql, shlex_quote};
use karat_cli::migrate::all_sites::{Failure, Step, run, wait_for_jobs};
use karat_cli::migrate::output::Output;
use karat_cli::migrate::status::migration_status;
use karat_cli::migrate::{MigrateArgs, SiteMigration, migrate};
use karat_cli::restore::{RestoreArgs, restore};
use karat_cli::{GlobalOpts, SiteRunner};
use karat_core::clock::SystemClock;
use karat_core::config::{FileLock, update_site_config};
use karat_core::jobs::{JobEnvelope, JobId, JobStatus, QueueName};
use karat_core::patch::{PatchDef, PatchPhase};
use karat_core::patch_state::{Lag, MigrationState};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult};
use karat_db::cache::pubsub::psubscribe;
use karat_http::jobs_bridge::TracingErrorLog;
use karat_http::{AppState, GateState, ServerPaths, site_gate};
use karat_jobs::queue::{Outcome, RedisClients, SiteQueue, now_ms, redis_queue_url};
use karat_jobs::worker::{self, WorkerOptions, WorkerStats};
use karat_upstream::{Entry, Pack};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const A: &str = "a.localhost";
/// The operator paused the scheduler and set `maintenance_mode` to 0.
const B: &str = "b.localhost";
const APP: &str = "uji_m6s18";
const PATCH: &str = "uji_m6s18.patches.content";
const PATCHES: &str = "[pre_model_sync]\nuji_m6s18.patches.content\n\n[post_model_sync]\n";
const SYSMGR: &str = "ktsysmgrkey0001:ktsysmgrsec0001";

/// What the patch does after writing its row.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Patch {
    Succeeds,
    Fails,
    /// `tearDown` cannot write `touched_tables.json`.
    TearDownFails,
    /// The record of the old config cannot be read when the site is reopened.
    RecordMissing,
    Hangs,
}

static MODE: Mutex<Patch> = Mutex::new(Patch::Succeeds);

fn mode(mode: Patch) {
    *MODE.lock().unwrap() = mode;
}

fn content(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    Box::pin(async move {
        karat_db::execute(
            &mut ctx.db,
            "replace into `tabDefaultValue` (`name`, `parent`, `defkey`, `defvalue`) values ('uji_m6s18', 'uji_m6s18', 'content', '1')",
            &[],
        )
        .await?;
        let dir = ServerPaths::of(ctx).unwrap().sites.join(&ctx.site.name);
        let mode = *MODE.lock().unwrap();
        match mode {
            Patch::Succeeds => {}
            Patch::Fails => return Err(ctx.throw(ExcType::ValidationError, "content failed")),
            Patch::TearDownFails => {
                std::fs::create_dir(dir.join("touched_tables.json")).unwrap();
            }
            Patch::RecordMissing => {
                std::fs::rename(dir.join(PREVIOUS_RECORD), dir.join("catatan")).unwrap();
                std::fs::create_dir(dir.join(PREVIOUS_RECORD)).unwrap();
            }
            Patch::Hangs => {
                println!("{READY}");
                std::future::pending::<()>().await;
            }
        }
        Ok(())
    })
}

struct TestApp;

impl App for TestApp {
    fn name(&self) -> &'static str {
        APP
    }
    fn title(&self) -> &'static str {
        "Uji M6 S18"
    }
    fn version(&self) -> &'static str {
        "0.2.0"
    }
    fn files(&self) -> &'static Pack {
        static FILES: OnceLock<Pack> = OnceLock::new();
        FILES.get_or_init(|| {
            let (mut data, mut spans, mut entries) = (Vec::new(), Vec::new(), Vec::new());
            for (path, text) in [("modules.txt", ""), ("patches.txt", PATCHES)] {
                spans.push((data.len(), text.len()));
                data.extend_from_slice(text.as_bytes());
                entries.push(Entry {
                    path,
                    size: text.len() as u64,
                    mtime: 0,
                    md5: [0; 16],
                    gz: false,
                });
            }
            Pack::from_parts(entries.leak(), spans.leak(), data.leak(), &[])
        })
    }
    fn hooks(&self) -> Json {
        json!({})
    }
    fn patches(&self) -> Vec<PatchDef> {
        vec![PatchDef {
            name: PATCH,
            phase: PatchPhase::PreModelSync,
            doc: "",
            run: content,
        }]
    }
    fn register(&self, _: &mut AppRegistrar<'_>) {}
}

fn install_test_app() {
    static TEST_APP: TestApp = TestApp;
    karat_cli::app::install(&[&TEST_APP]).unwrap();
}

/// The marker and record of [`karat_cli::migrate::marker`].
const MARKER_FILE: &str = "migrate_unfinished";
const RESTORE_MARKER_FILE: &str = "restore_unfinished.json";
const PREVIOUS_RECORD: &str = "migrate_previous.json";

/// `maintenance_mode`, `pause_scheduler`, marker present, record present.
type SiteState = (Json, Json, bool, bool);

/// A site whose migrate stopped halfway.
fn closed() -> SiteState {
    (json!(1), json!(1), true, true)
}

/// A site as the operator left it.
fn opened(site: &str) -> SiteState {
    match site {
        A => (Json::Null, Json::Null, false, false),
        _ => (json!(0), json!(1), false, false),
    }
}

struct Release {
    root: DbParams,
    origin: String,
    dir: PathBuf,
    port: u16,
    server: Option<AppState>,
}

fn global(sites: PathBuf, site: Option<&str>) -> GlobalOpts {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    GlobalOpts {
        site: site.map(str::to_owned),
        sites,
        apps: std::env::var_os("KARAT_APPS").map_or_else(|| root.join("var/apps"), PathBuf::from),
        assets: root.join("var/assets"),
        verbose: false,
        force: false,
    }
}

impl Release {
    fn prepare() -> Option<Release> {
        let src = PathBuf::from(std::env::var_os("KARAT_TEST_SITES")?);
        let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD").ok()?;
        let conf = karat_core::config::site_config(&src, Some("karat.localhost")).unwrap();
        let r = Release {
            root: DbParams {
                user: "root".into(),
                password: Some(password),
                ..DbParams::server(&conf)
            },
            origin: conf
                .db_name()
                .unwrap()
                .trim_start_matches("karat_")
                .to_owned(),
            dir: Path::new(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("s18-rilis-{}", std::process::id())),
            port: 0,
            server: None,
        };
        let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot.sql.gz");
        let mut dump = String::new();
        flate2::read::MultiGzDecoder::new(std::fs::File::open(snapshot).unwrap())
            .read_to_string(&mut dump)
            .unwrap();
        // In parallel: importing one snapshot takes minutes on a busy CI lane.
        let key = conf.get("encryption_key").unwrap();
        std::thread::scope(|s| {
            for site in [A, B] {
                let (r, dump) = (&r, &dump);
                s.spawn(move || r.create(site, key, dump));
            }
        });
        let common = "common_site_config.json";
        std::fs::copy(src.join(common), r.sites().join(common)).unwrap();
        Some(r)
    }

    /// Site `site` with a DB from `dump`.
    fn create(&self, site: &str, encryption_key: &Json, dump: &str) {
        let (db, secret) = (
            self.db(site),
            karat_core::random::generate_hash(16).unwrap(),
        );
        std::fs::create_dir_all(self.site(site)).unwrap();
        let mut config = json!({"db_name": db, "db_user": db, "db_password": secret});
        config["encryption_key"] = encryption_key.clone();
        if site == B {
            config["maintenance_mode"] = json!(0);
            config["pause_scheduler"] = json!(1);
        }
        std::fs::write(self.site(site).join("site_config.json"), config.to_string()).unwrap();
        self.discard(site);
        self.sql(
            None,
            &format!(
                "CREATE DATABASE `{db}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
                 CREATE USER '{db}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{db}`.* TO '{db}'@'%';\n"
            ),
        );
        self.sql(Some(&db), dump);
        self.run(
            site,
            "UPDATE `tabDefaultValue` SET `defvalue` = '[\"frappe\", \"karat_fixtures\", \"uji_m6s18\"]' \
             WHERE `defkey` = 'installed_apps'",
        );
    }

    /// A server with its own cache, pool, and invalidation subscription, like another process.
    async fn start_server(&mut self) {
        // From a run that was stopped.
        self.drop_cache().await;
        let server = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        self.port = listener.local_addr().unwrap().port();
        self.server = Some(server.state().clone());
        tokio::spawn(async move {
            let router = karat_http::app(server.state().clone(), Vec::new());
            axum::serve(listener, router).await.unwrap();
        });
    }

    /// Redis cache keys named after this test's DBs.
    async fn drop_cache(&self) {
        let runner = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        for site in [A, B] {
            let site = runner.state().sites.get(site).await.unwrap();
            site.cache.delete_pattern("*").await.unwrap();
        }
    }

    fn sites(&self) -> PathBuf {
        self.dir.join("sites")
    }

    fn site(&self, site: &str) -> PathBuf {
        self.sites().join(site)
    }

    fn db(&self, site: &str) -> String {
        format!("karat_m6s18_rilis_{}_{}", self.origin, &site[..1])
    }

    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn run(&self, site: &str, sql: &str) {
        self.sql(Some(&self.db(site)), &format!("{sql};\n"));
    }

    fn rows(&self, site: &str, sql: &str) -> Vec<String> {
        let out = self.sql(Some(&self.db(site)), &format!("{sql};\n"));
        out.lines().map(str::to_owned).collect()
    }

    /// Account that restores the DB of `site` with insufficient privileges ([`restore_rejected_by_server`]).
    fn account(&self, site: &str) -> String {
        format!("{}_op", self.db(site))
    }

    fn discard(&self, site: &str) {
        let mut sql = format!("DROP DATABASE IF EXISTS `{}`;\n", self.db(site));
        for user in [self.db(site), self.account(site)] {
            // `restore` creates the user for the host of its connection, next to the '%' from `prepare`.
            let hosts = format!("SELECT `host` FROM `mysql`.`user` WHERE `user` = '{user}';\n");
            for host in self.sql(None, &hosts).lines() {
                sql.push_str(&format!("DROP USER '{user}'@'{host}';\n"));
            }
        }
        self.sql(None, &sql);
    }

    /// `CHECKSUM TABLE` of every table whose name matches `like`, except Error Log.
    fn content(&self, site: &str, like: &str) -> BTreeMap<String, String> {
        let tables = self.rows(
            site,
            &format!(
                "SELECT `table_name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() \
                 AND `table_type` = 'BASE TABLE' AND `table_name` <> 'tabError Log' AND `table_name` LIKE '{like}'"
            ),
        );
        assert!(!tables.is_empty());
        let list: Vec<String> = tables.iter().map(|t| format!("`{t}`")).collect();
        self.rows(site, &format!("CHECKSUM TABLE {}", list.join(", ")))
            .iter()
            .map(|line| {
                let (table, sum) = line.rsplit_once('\t').unwrap();
                (table.to_owned(), sum.to_owned())
            })
            .collect()
    }

    fn state(&self, site: &str) -> SiteState {
        let dir = self.site(site);
        let config = std::fs::read(dir.join("site_config.json")).unwrap();
        let config: Json = serde_json::from_slice(&config).unwrap();
        (
            config["maintenance_mode"].clone(),
            config["pause_scheduler"].clone(),
            dir.join(MARKER_FILE).exists(),
            dir.join(PREVIOUS_RECORD).exists(),
        )
    }

    /// DB dumps of the site, sorted by name (= sorted by time).
    fn dumps(&self, site: &str) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(self.site(site).join("private/backups")) else {
            return Vec::new();
        };
        let mut dumps: Vec<PathBuf> = entries
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.to_string_lossy().ends_with("-database.sql.gz"))
            .collect();
        dumps.sort();
        dumps
    }

    /// Backup file names only go down to the second, and a second backup in the same second is rejected.
    async fn next_second(&self, site: &str) {
        let Some(dump) = self.dumps(site).pop() else {
            return;
        };
        let seconds = |at: SystemTime| at.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let last = seconds(std::fs::metadata(dump).unwrap().modified().unwrap());
        while seconds(SystemTime::now()) <= last {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The next migrate runs the test patch again, as after a new binary is installed.
    fn new_release(&self, site: &str) {
        let log = "DELETE FROM `tabPatch Log` WHERE `patch` LIKE 'uji_m6s18%'";
        self.run(site, log);
    }

    /// `karat migrate --all-sites` in a new process, for `sites`.
    async fn migrate(
        &self,
        sites: &[&str],
        skip_failing: bool,
    ) -> (Vec<Result<(), Failure>>, String) {
        for site in sites {
            self.next_second(site).await;
        }
        let global = global(self.sites(), None);
        let runner = SiteRunner::new(&global).await.unwrap();
        let migration = SiteMigration {
            skip_failing,
            skip_search_index: true,
            skip_fixtures: true,
            ..SiteMigration::default()
        };
        let sites: Vec<String> = sites.iter().map(|s| (*s).to_owned()).collect();
        let out = Output::capture();
        let results = run(&global, &runner, &sites, &migration, &out).await;
        (results, out.text())
    }

    /// [`Release::migrate`] of one site that must finish: the site is reopened the way the operator left it.
    async fn done(&self, site: &str) -> String {
        let (results, out) = self.migrate(&[site], false).await;
        assert!(results[0].is_ok(), "{results:?}\n{out}");
        assert_eq!(self.state(site), opened(site));
        self.wait_for(site, 200).await;
        out
    }

    /// [`Release::migrate`] of one site that must fail at `step` with an error that contains `want`.
    async fn failed(&self, site: &str, skip_failing: bool, step: Step, want: &str) -> String {
        let (results, out) = self.migrate(&[site], skip_failing).await;
        failed_at(&results[0], step, want);
        out
    }

    /// `karat --site <site> migrate`.
    async fn migrate_one(&self, site: &str, skip_failing: bool) {
        let args = MigrateArgs {
            all_sites: false,
            skip_failing,
            skip_search_index: true,
            skip_fixtures: true,
        };
        migrate(&global(self.sites(), Some(site)), args)
            .await
            .unwrap();
    }

    /// `karat --site a.localhost --force restore` in another process, because a failure ends its process. Must fail.
    fn restore_in_other_process(
        &self,
        dump: &Path,
        user: &str,
        password: &str,
        options: &[&str],
    ) -> String {
        let opts = global(self.sites(), Some(A));
        let out = Command::new(env!("CARGO_BIN_EXE_karat"))
            .arg("--sites")
            .arg(&opts.sites)
            .arg("--apps")
            .arg(&opts.apps)
            .args(["--site", A, "--force", "restore"])
            .arg(dump)
            .args(["--db-root-username", user, "--db-root-password", password])
            .args(options)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    /// `karat --site a.localhost --force restore` that must succeed.
    async fn restore(&self, dump: &Path) {
        let args = RestoreArgs {
            sql_file_path: dump.to_owned(),
            db_root_username: Some("root".to_owned()),
            db_root_password: self.root.password.clone(),
            ..RestoreArgs::default()
        };
        let forced = GlobalOpts {
            force: true,
            ..global(self.sites(), Some(A))
        };
        restore(&forced, args).await.unwrap();
    }

    async fn status(&self, site: &str) -> MigrationState {
        let runner = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        runner
            .run(site, |ctx| {
                Box::pin(async move { Ok(migration_status(ctx).await) })
            })
            .await
            .unwrap()
    }

    /// The command that is printed for restoring `dump`.
    fn recover(&self, site: &str, dump: &Path) -> String {
        let quoted = |p: &Path| shlex_quote(p.to_str().unwrap());
        let (sites, dump) = (quoted(&self.sites()), quoted(dump));
        format!("karat --sites {sites} --site {site} --force restore {dump}")
    }

    /// The gate of `site` as a new process sees it.
    async fn gate(&self, site: &str) -> FrappeResult<GateState> {
        let runner = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        let site = runner.state().sites.get(site).await.unwrap();
        site_gate(runner.state(), &site).await
    }

    /// The gate of `site` as the running server sees it. Unlike [`Release::wait_for`], it writes nothing while open.
    async fn server_gate(&self, site: &str) -> GateState {
        let server = self.server.as_ref().unwrap();
        let site = server.sites.get(site).await.unwrap();
        site_gate(server, &site).await.unwrap()
    }

    async fn queue(&self, site: &str) -> SiteQueue {
        let runner = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        let site = runner.state().sites.get(site).await.unwrap();
        let redis = RedisClients::default().get(redis_queue_url(&site));
        SiteQueue::new(redis, site.cache.db_name())
    }

    /// `karat worker --burst`.
    async fn worker(&self, site: &str) -> WorkerStats {
        let runner = SiteRunner::new(&global(self.sites(), None)).await.unwrap();
        let mut opts = WorkerOptions::new(Vec::new()).unwrap();
        opts.burst = true;
        let (state, sites) = (runner.state().clone(), vec![site.to_owned()]);
        let never = std::future::pending::<()>();
        worker::run(state, sites, opts, Arc::new(TracingErrorLog), never)
            .await
            .unwrap()
    }

    async fn http(&self, site: &str, request: &str, body: &str) -> (u16, String) {
        let (port, len) = (self.port, body.len());
        let request = format!(
            "{request} HTTP/1.1\r\nhost: {site}\r\nconnection: close\r\naccept: application/json\r\n\
             content-type: application/json\r\ncontent-length: {len}\r\nauthorization: token {SYSMGR}\r\n\r\n{body}"
        );
        tokio::task::spawn_blocking(move || {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            s.write_all(request.as_bytes()).unwrap();
            let mut raw = Vec::new();
            s.read_to_end(&mut raw).unwrap();
            let text = String::from_utf8_lossy(&raw).into_owned();
            let (head, body) = text.split_once("\r\n\r\n").unwrap();
            (head[9..12].parse().unwrap(), body.to_owned())
        })
        .await
        .unwrap()
    }

    /// Wait until the server answers a write with `want`: 200 = fully served, 503 = read only.
    async fn wait_for(&self, site: &str, want: u16) {
        let started = Instant::now();
        let todo = json!({"description": "uji_m6s18"}).to_string();
        loop {
            let (status, body) = self.http(site, "POST /api/resource/ToDo", &todo).await;
            if status == want {
                assert!(status != 503 || body.contains("InReadOnlyMode"), "{body}");
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "{site}: {status}, not {want}: {body}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (status, body) = self.http(site, "GET /api/resource/KT%20Simple", "").await;
        assert_eq!(status, 200, "{body}");
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        for site in [A, B] {
            self.discard(site);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn failed_at(result: &Result<(), Failure>, step: Step, want: &str) {
    let failure = result.as_ref().unwrap_err();
    assert_eq!(failure.step, step, "{failure}");
    assert!(failure.error.contains(want), "{failure}");
}

fn assert_contains(out: &str, wants: &[&str]) {
    for want in wants {
        assert!(out.contains(want), "{want}\n---\n{out}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_failure_point() {
    let Some(mut r) = Release::prepare() else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    let start = Instant::now();
    install_test_app();
    r.start_server().await;
    let fixture: Vec<_> = [A, B].map(|site| r.content(site, "tabKT %")).into();

    rejected(&r).await;
    backup_fails(&r).await;
    patch_fails(&r).await;
    restore_interrupted(&r).await;
    restore_rejected_by_server(&r).await;
    tear_down_fails(&r).await;
    patch_skipped(&r).await;
    migrate_one_site(&r).await;
    config_not_restored(&r).await;
    job_wait_limit(&r).await;
    process_interrupted(&r).await;

    // The site's data is not changed by any of the above.
    for (site, before) in [A, B].into_iter().zip(fixture) {
        assert_eq!(r.content(site, "tabKT %"), before, "{site}");
        let outcome = "SELECT `defvalue` FROM `tabDefaultValue` WHERE `parent` = 'uji_m6s18'";
        assert_eq!(r.rows(site, outcome), ["1"], "{site}");
        let log =
            "SELECT `patch` FROM `tabPatch Log` WHERE `patch` LIKE 'uji_m6s18%' AND `skipped` = 0";
        assert_eq!(r.rows(site, log), [PATCH], "{site}");
    }
    assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
    r.drop_cache().await;

    // Evidence `6 log release rust-cli` of scripts/ci-acceptance-map-m6.tsv. Straight to stdout because libtest holds
    // back the `println!` of a passing test; the leading empty line is there because the test's name may still be
    // waiting on the same line. A failing test does not write its line, so its evidence is `missing`.
    let evidence = format!(
        "\nacceptance-m6:6\trelease\tok\tevery failure point on two sites, {} s\n",
        start.elapsed().as_secs()
    );
    std::io::stdout().write_all(evidence.as_bytes()).unwrap();
}

/// A rejected site is not touched at all, and the next site is still processed (DEV-74).
async fn rejected(r: &Release) {
    for site in [A, B] {
        r.wait_for(site, 503).await;
    }
    let before = r.content(A, "%");
    let patch = "frappe.patches.v16_0.unsubscribe_placeholder_emails";
    let replace = |from: &str, to: &str| {
        let sql = format!("UPDATE `tabPatch Log` SET `patch` = '{to}' WHERE `patch` = '{from}'");
        r.run(A, &sql);
    };
    let another = format!("x-{patch}");
    replace(patch, &another);
    let (results, out) = r.migrate(&[A, B], false).await;
    replace(&another, patch);
    failed_at(&results[0], Step::Check, patch);
    assert_eq!(r.content(A, "%"), before);
    assert_eq!(r.state(A), opened(A));
    assert!(r.dumps(A).is_empty());
    r.wait_for(A, 503).await;

    assert!(results[1].is_ok(), "{results:?}\n{out}");
    let dumps = r.dumps(B);
    assert_eq!(dumps.len(), 1, "{dumps:?}");
    let backup = format!("Database backup: {}\n", dumps[0].display());
    let run = format!("Executing {PATCH} in {B}");
    assert_contains(&out, &["Backing up...\n", &backup, &run]);
    assert_eq!(r.state(B), opened(B));
    r.wait_for(B, 200).await;

    // The same command in another terminal.
    let lock = FileLock::acquire(&r.site(A), "migrate_all_sites", Duration::ZERO).unwrap();
    r.failed(A, false, Step::Check, "migrate_all_sites").await;
    drop(lock);
    assert_eq!(r.content(A, "%"), before);
}

async fn backup_fails(r: &Release) {
    let before = r.content(A, "%");
    let private = r.site(A).join("private");
    let _ = std::fs::remove_dir_all(&private);
    std::fs::write(&private, "not a directory").unwrap();
    let out = r.failed(A, false, Step::Backup, "").await;
    std::fs::remove_file(&private).unwrap();
    assert!(!out.contains("remains in maintenance mode"), "{out}");
    assert_eq!(r.content(A, "%"), before);
    assert_eq!(r.state(A), opened(A));
}

/// Content of `tabSingles`, without the time that `restore` writes when it puts `enable_scheduler` back.
const SETTINGS_SQL: &str = "SELECT `doctype`, `field`, `value` FROM `tabSingles` WHERE `field` NOT IN ('modified', 'modified_by') \
                       ORDER BY 1, 2, 3";

/// The backup from before the first migrate stays the recovery point as long as migrate has not finished.
async fn patch_fails(r: &Release) {
    // Values that would be lost if a repeated `restore` read them from the empty DB.
    let enable_sql = "UPDATE `tabSingles` SET `value` = '1' WHERE `doctype` = 'System Settings' AND `field` = 'enable_scheduler'";
    r.run(A, enable_sql);
    let (before, settings) = (r.content(A, "%"), r.rows(A, SETTINGS_SQL));
    mode(Patch::Fails);
    let out = r.failed(A, false, Step::Migrate, "content failed").await;
    assert_eq!(r.state(A), closed());
    r.wait_for(A, 503).await;
    let dumps = r.dumps(A);
    assert_eq!(dumps.len(), 1, "{dumps:?}");
    let still_held = "Site a.localhost remains in maintenance mode";
    let recover = r.recover(A, &dumps[0]);
    assert_contains(&out, &[still_held, "repeat the same command", &recover]);

    // Another running `--all-sites` cleans up that site itself, so there is no hint on how to restore it.
    let lock = FileLock::acquire(&r.site(A), "migrate_all_sites", Duration::ZERO).unwrap();
    let out = r.failed(A, false, Step::Check, "migrate_all_sites").await;
    assert!(!out.contains(still_held), "{out}");
    drop(lock);

    // Retention: every backup is past its age, including the one just made.
    update_site_config(&r.site(A), "keep_backups_for_hours", json!(-1)).unwrap();
    let one = global(r.sites(), Some(A));
    for total in [2, 3] {
        r.next_second(A).await;
        let args = BackupArgs::default();
        assert_eq!(backup_sites(&one, &args).await.unwrap(), 0);
        let current = r.dumps(A);
        assert_eq!(
            (current.len(), &current[0]),
            (total, &dumps[0]),
            "{current:?}"
        );
    }
    update_site_config(&r.site(A), "keep_backups_for_hours", "None".into()).unwrap();

    // A rerun also backs up the current DB, but does not make it the recovery point.
    let out = r.failed(A, false, Step::Migrate, "content failed").await;
    let current = r.dumps(A);
    assert_eq!((current.len(), &current[0]), (4, &dumps[0]), "{current:?}");
    let unchanged = format!("Its restore point stays {} (created ", dumps[0].display());
    let new = format!("Database backup: {}\n", current[3].display());
    assert_contains(&out, &[&unchanged, "Backing up...\n", &new, &recover]);
    assert_eq!(r.state(A), closed());

    restore_fails(r, &recover).await;

    r.restore(&dumps[0]).await;
    let after = r.content(A, "%");
    let diff: Vec<&String> = before
        .iter()
        .filter(|(table, sum)| after.get(*table) != Some(*sum))
        .map(|(table, _)| table)
        .filter(|table| !table.ends_with(".tabSingles"))
        .collect();
    assert!(diff.is_empty(), "{diff:?}");
    assert_eq!(after.len(), before.len());
    assert_eq!(r.rows(A, SETTINGS_SQL), settings);
    assert_eq!(r.state(A), opened(A));
    assert!(!r.site(A).join(RESTORE_MARKER_FILE).exists());
    // The DB content is the old version again.
    r.wait_for(A, 503).await;

    // A missing recovery point is not replaced with a new backup without notice.
    let out = r.failed(A, false, Step::Migrate, "content failed").await;
    assert_contains(&out, &["Backing up...\n"]);
    for dump in r.dumps(A) {
        std::fs::remove_file(dump).unwrap();
    }
    mode(Patch::Succeeds);
    let out = r.done(A).await;
    assert_contains(&out, &["cannot be restored", "already half migrated"]);
}

/// A `restore` whose import fails leaves an empty DB: the site must not open, and migrate cannot repair it.
/// The command to repeat it contains the original options.
async fn restore_fails(r: &Release, recover: &str) {
    let (broken, tar) = (r.dir.join("rusak.sql"), r.dir.join("berkas.tar"));
    std::fs::write(&broken, "not SQL;\n").unwrap();
    let options = [
        "--with-public-files",
        tar.to_str().unwrap(),
        "--install-app",
        "frappe",
    ];
    let password = r.root.password.as_deref().unwrap();
    r.restore_in_other_process(&broken, "root", password, &options);
    assert!(r.rows(A, "SHOW TABLES").is_empty());
    assert_eq!(r.state(A), closed());
    assert!(!matches!(r.gate(A).await, Ok(GateState::Open)));

    let dumps = r.dumps(A);
    let out = r.failed(A, false, Step::Check, RESTORE_UNFINISHED).await;
    let still_held =
        "Site a.localhost remains in maintenance mode: the last restore is not finished";
    let rerun = format!(
        "{} --with-public-files {} --install-app frappe",
        r.recover(A, &broken),
        shlex_quote(tar.to_str().unwrap())
    );
    assert_contains(&out, &[still_held, &rerun, recover]);
    assert_eq!(r.dumps(A), dumps);
    assert_eq!(r.state(A), closed());
}

const RESTORE_UNFINISHED: &str = "the last restore is not finished";

/// A restore interrupted after the import: the DB looks up to date, while its apps and settings may be incomplete. The
/// marker is only about the DB; files that are not extracted yet are not marked.
async fn restore_interrupted(r: &Release) {
    assert_eq!(r.gate(A).await.unwrap(), GateState::Open);
    let marker = r.site(A).join(RESTORE_MARKER_FILE);
    let content = json!({"dump": "/b.sql.gz", "enable_scheduler": true}).to_string();
    std::fs::write(&marker, content).unwrap();
    let dump = "/b.sql.gz".to_owned();
    assert_eq!(r.status(A).await.lag, [Lag::RestoreUnfinished { dump }]);
    assert_eq!(r.gate(A).await.unwrap(), GateState::Held);
    let dumps = r.dumps(A);
    r.failed(A, false, Step::Check, RESTORE_UNFINISHED).await;
    assert_eq!(r.dumps(A), dumps);
    assert_eq!(r.state(A), opened(A));
    std::fs::remove_file(&marker).unwrap();
}

/// Restore with a DB account that lacks privileges, while a worker is alive. A rejected DROP leaves the old DB intact,
/// so the site opens again. If only the GRANT is rejected, the DB is already empty: jobs wait in the queue until a
/// restore succeeds, also when the DB does not exist at all.
async fn restore_rejected_by_server(r: &Release) {
    r.next_second(A).await;
    let one = global(r.sites(), Some(A));
    let args = BackupArgs::default();
    assert_eq!(backup_sites(&one, &args).await.unwrap(), 0);
    let dump = r.dumps(A).pop().unwrap();
    let (db, account) = (r.db(A), r.account(A));
    let password = karat_core::random::generate_hash(16).unwrap();
    r.sql(
        None,
        &format!(
            "CREATE USER '{account}'@'%' IDENTIFIED BY '{password}';\nGRANT CREATE USER ON *.* TO '{account}'@'%';\n\
             GRANT SELECT, CREATE ON `{db}`.* TO '{account}'@'%';\n"
        ),
    );
    // The server's work after the last response to A.
    assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);

    let runner = SiteRunner::new(&global(r.sites(), None)).await.unwrap();
    let worker = tokio::spawn(worker::run(
        runner.state().clone(),
        vec![A.to_owned()],
        WorkerOptions::new(Vec::new()).unwrap(),
        Arc::new(TracingErrorLog),
        std::future::pending::<()>(),
    ));
    let queue = r.queue(A).await;
    let (initial, intact, empty) = (job(A, "awal"), job(A, "utuh"), job(A, "kosong"));
    let current = || now_ms(&SystemClock);
    queue.push(&initial, current(), 600, 600).await.unwrap();
    picked_up(&queue, &initial).await;

    let before = r.content(A, "%");
    let out = r.restore_in_other_process(&dump, &account, &password, &[]);
    assert!(out.contains("ERROR 1044"), "{out}");
    assert_eq!(r.content(A, "%"), before);
    assert!(!r.site(A).join(RESTORE_MARKER_FILE).exists());
    queue.push(&intact, current(), 600, 600).await.unwrap();
    picked_up(&queue, &intact).await;

    r.sql(
        None,
        &format!("GRANT DROP ON `{db}`.* TO '{account}'@'%';\n"),
    );
    let out = r.restore_in_other_process(&dump, &account, &password, &[]);
    assert!(out.contains("ERROR 1044"), "{out}");
    assert!(r.rows(A, "SHOW TABLES").is_empty());
    assert!(r.site(A).join(RESTORE_MARKER_FILE).exists());
    queue.push(&empty, current(), 600, 600).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let waiting = queue.ids(QueueName::Short).await.unwrap();
    assert_eq!(waiting, [empty.id.0.as_str()]);
    assert_eq!(queue.record(&empty.id).await.unwrap().attempts, 0);

    // Like a process that dies between DROP and CREATE.
    r.sql(None, &format!("DROP DATABASE `{db}`;\n"));
    r.restore(&dump).await;
    picked_up(&queue, &empty).await;
    worker.abort();
    for job in [&initial, &intact, &empty] {
        queue.delete(&job.id).await.unwrap();
    }
    assert_eq!(r.state(A), opened(A));
    r.wait_for(A, 200).await;
}

/// A live worker takes `job`, and it fails because its method does not exist. A gate that could not be computed for a
/// while is checked again at doubling intervals, so the limit is generous.
async fn picked_up(queue: &SiteQueue, job: &JobEnvelope) {
    let started = Instant::now();
    while queue.status(&job.id).await.unwrap() != Some(JobStatus::Failed) {
        assert!(started.elapsed() < Duration::from_secs(30), "{}", job.id);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// All patches are already recorded, so only the marker holds the site. `karat migrate` of one site finishes it too.
async fn tear_down_fails(r: &Release) {
    r.new_release(A);
    mode(Patch::TearDownFails);
    let stuck = r.site(A).join("touched_tables.json");
    r.failed(A, false, Step::Migrate, "touched_tables.json")
        .await;
    assert_eq!(r.state(A), closed());
    assert_eq!(r.status(A).await.lag, [Lag::Unfinished]);
    r.wait_for(A, 503).await;

    // The cause is still there: the rerun stops earlier, and the site stays held.
    mode(Patch::Succeeds);
    r.failed(A, false, Step::Migrate, "touched_tables.json")
        .await;
    assert_eq!(r.state(A), closed());

    std::fs::remove_dir(&stuck).unwrap();
    r.migrate_one(A, false).await;
    assert_eq!(r.state(A), opened(A));
    assert!(r.status(A).await.up_to_date());
    r.wait_for(A, 200).await;
}

/// `--skip-failing` does not open a site whose patch has not run, and the backup from before migrate stays its recovery
/// point, also after a `karat migrate --skip-failing` of one site, which succeeds.
async fn patch_skipped(r: &Release) {
    r.new_release(A);
    mode(Patch::Fails);
    let out = r.failed(A, true, Step::Status, PATCH).await;
    let dumps = r.dumps(A);
    let recover = r.recover(A, dumps.last().unwrap());
    let still_held = "Site a.localhost remains in maintenance mode";
    assert_contains(&out, &[still_held, &recover]);
    assert_eq!(r.state(A), closed());
    r.wait_for(A, 503).await;
    r.migrate_one(A, true).await;
    assert_eq!(r.state(A), closed());
    let out = r.failed(A, true, Step::Status, PATCH).await;
    assert_contains(&out, &[&recover]);
    assert_eq!(r.dumps(A).len(), dumps.len() + 1);
    assert_eq!(r.state(A), closed());
    mode(Patch::Succeeds);
    r.done(A).await;

    // The marker of a single-site migrate does not hold a recovery point, so that migrate removes it itself.
    r.new_release(A);
    std::fs::write(r.site(A).join(MARKER_FILE), "{}").unwrap();
    mode(Patch::Fails);
    r.failed(A, true, Step::Status, PATCH).await;
    assert_eq!(r.state(A), closed());
    mode(Patch::Succeeds);
    r.done(A).await;
}

/// `karat --site <site> migrate` also opens the site, without an announcement from an `--all-sites` after it. A server
/// that computes the status between the `tearDown` announcement and the removal of the marker still holds the site, so
/// `finish` must announce once more.
async fn migrate_one_site(r: &Release) {
    r.new_release(A);
    let runner = SiteRunner::new(&global(r.sites(), None)).await.unwrap();
    let site = runner.state().sites.get(A).await.unwrap();
    let pattern = format!("{}|*", r.db(A));
    let (subscription, mut message) = psubscribe(redis_queue_url(&site), &pattern, "uji-m6s18");
    while subscription.connects() == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    r.migrate_one(A, false).await;
    let announced = async {
        // The last message of `tearDown`.
        let mut tear_down = false;
        loop {
            let m = message.recv().await.unwrap();
            let content: Json = serde_json::from_slice(&m.payload).unwrap_or_default();
            if tear_down && content["kind"] == "all" {
                break;
            }
            tear_down |= content["event"] == "version-update";
        }
    };
    let limit = Duration::from_secs(5);
    tokio::time::timeout(limit, announced).await.unwrap();
    assert_eq!(r.state(A), opened(A));
    r.wait_for(A, 200).await;
}

/// The DB is complete, but the old config cannot be read: the site is not opened with guessed values.
async fn config_not_restored(r: &Release) {
    r.new_release(B);
    mode(Patch::RecordMissing);
    let out = r.failed(B, false, Step::Reopen, PREVIOUS_RECORD).await;
    assert_contains(&out, &["Site b.localhost remains in maintenance mode"]);
    assert_eq!(r.state(B), (json!(1), json!(1), false, true));
    assert!(r.status(B).await.up_to_date());
    r.wait_for(B, 503).await;
    let dir = r.site(B);
    std::fs::remove_dir(dir.join(PREVIOUS_RECORD)).unwrap();
    std::fs::rename(dir.join("catatan"), dir.join(PREVIOUS_RECORD)).unwrap();
    mode(Patch::Succeeds);
    let out = r.done(B).await;
    assert!(!out.contains("Executing uji_m6s18"), "{out}");
}

const READY: &str = "patch content is running";
const CHILD: &str = "KARAT_TEST_S18_SITES";

/// Child process of [`process_interrupted`]: `karat migrate --all-sites` over B with a patch that never finishes.
#[tokio::test(flavor = "multi_thread")]
async fn child() {
    let Some(sites) = std::env::var_os(CHILD).map(PathBuf::from) else {
        return;
    };
    install_test_app();
    mode(Patch::Hangs);
    karat_cli::signals::install().unwrap();
    let global = global(sites, None);
    let runner = SiteRunner::new(&global).await.unwrap();
    let migration = SiteMigration {
        skip_search_index: true,
        skip_fixtures: true,
        ..SiteMigration::default()
    };
    let results = run(
        &global,
        &runner,
        &[B.to_owned()],
        &migration,
        &Output::stdout(),
    )
    .await;
    panic!("migrate finished: {results:?}");
}

/// A [`child`] process that has printed `until`. `path` goes before `PATH`.
fn start(r: &Release, path: &Path, until: &str) -> Child {
    let old = std::env::var("PATH").unwrap();
    // A shell that runs this test in the background passes on an ignored SIGINT.
    let mut child = Command::new("env")
        .arg("--default-signal=INT")
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture"])
        .env(CHILD, r.sites())
        .env("PATH", format!("{}:{old}", path.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut entry = String::new();
    while !entry.contains(until) {
        entry.clear();
        assert_ne!(
            stdout.read_line(&mut entry).unwrap(),
            0,
            "the child stopped"
        );
    }
    // The pipe is still read, so that the child does not die of EPIPE.
    std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
    child
}

/// Send `signal`, then the exit code and stderr of the child.
fn stop_child(mut child: Child, signal: &str) -> (Option<i32>, String) {
    let kill = Command::new("kill")
        .args([signal, &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let mut stderr = String::new();
    let mut pipe = child.stderr.take().unwrap();
    pipe.read_to_string(&mut stderr).unwrap();
    (child.wait().unwrap().code(), stderr)
}

/// An unknown job, so whoever runs it does not write to the DB.
fn job(site: &str, item_name: &str) -> JobEnvelope {
    JobEnvelope {
        id: JobId(format!("{site}||{item_name}")),
        site: site.to_owned(),
        method: "uji_m6s18.tidak.ada".to_owned(),
        queue: QueueName::Short,
        timeout: 30,
        event: None,
        job_name: None,
        is_async: true,
        at_front: false,
        user: "Administrator".to_owned(),
        max_attempts: None,
        kwargs: serde_json::Map::new(),
    }
}

/// A job left behind by a dead worker is not waited for once its lease has passed, and a job that is still running is
/// not waited for longer than its limit.
async fn job_wait_limit(r: &Release) {
    let runner = SiteRunner::new(&global(r.sites(), None)).await.unwrap();
    let queue = r.queue(B).await;
    let current = || now_ms(&SystemClock);
    let stuck = ["Waiting for 1 running job", "1 job(s) still running"];
    for (item_name, lease, want) in [("ditinggal", 1, &[][..]), ("macet", 600_000, &stuck[..])] {
        let job = job(B, item_name);
        queue.push(&job, current(), 600, 600).await.unwrap();
        let short = [QueueName::Short];
        let taken = queue.dequeue(&short, current(), lease, "s18", "s18").await;
        assert_eq!(taken.unwrap().unwrap().env.id, job.id);
        tokio::time::sleep(Duration::from_millis(20)).await;
        let out = Output::capture();
        let limit = Duration::from_millis(500);
        let pending_wait = wait_for_jobs(&runner, B, limit, &out);
        let done = tokio::time::timeout(Duration::from_secs(10), pending_wait).await;
        done.expect(item_name).unwrap();
        queue.delete(&job.id).await.unwrap();
        let out = out.text();
        assert_eq!(out.is_empty(), want.is_empty(), "{item_name}: {out}");
        assert_contains(&out, want);
    }
}

/// A signal before migrate starts reopens the site; after that the site stays closed. SIGKILL leaves no chance to do
/// anything, and the rerun still puts back the operator's config values, not the values it left behind.
async fn process_interrupted(r: &Release) {
    // The DB is up to date, so during the backup only the closing of the site holds the jobs.
    assert!(r.status(B).await.up_to_date());
    r.wait_for(B, 200).await;
    // The server's work after the last response to B.
    assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
    let before = r.content(B, "%");
    let queue = r.queue(B).await;
    let (running, pending_wait) = (job(B, "berjalan"), job(B, "menunggu"));
    let current = || now_ms(&SystemClock);
    queue.push(&running, current(), 600, 600).await.unwrap();
    let short = [QueueName::Short];
    let taken = queue
        .dequeue(&short, current(), 600_000, "s18", "s18")
        .await;
    assert_eq!(taken.unwrap().unwrap().env.id, running.id);

    let bin = r.dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    // A backup that never finishes.
    let dump = bin.join("mariadb-dump");
    let dump_started = r.dir.join("dump-mulai");
    let script = format!(
        "#!/bin/sh\n: > '{}'\nexec sleep 120\n",
        dump_started.display()
    );
    std::fs::write(&dump, script).unwrap();
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.next_second(B).await;
    assert_eq!(r.server_gate(B).await, GateState::Open);
    let child = start(r, &bin, "Waiting for 1 running job(s)...");
    tokio::time::sleep(Duration::from_millis(500)).await;
    // The server that served writes a moment ago has stopped doing so, before the backup.
    let started = Instant::now();
    while r.server_gate(B).await != GateState::Held {
        assert!(started.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!dump_started.exists());
    let outcome = Outcome::Finished;
    let finished = queue
        .finish(&running.id, QueueName::Short, "s18", &outcome, current())
        .await;
    assert!(finished.unwrap());
    let started = Instant::now();
    while !dump_started.exists() {
        assert!(started.elapsed() < Duration::from_secs(60));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(r.state(B), (json!(1), json!(1), false, true));
    assert_eq!(r.gate(B).await.unwrap(), GateState::Held);
    queue
        .push(&pending_wait, current(), 600, 600)
        .await
        .unwrap();
    assert_eq!(r.worker(B).await, WorkerStats::default());
    let waiting = queue.ids(QueueName::Short).await.unwrap();
    assert_eq!(waiting, [pending_wait.id.0.as_str()]);

    let (code, stderr) = stop_child(child, "-INT");
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.ends_with("\nAborted!\n"), "{stderr}");
    assert_eq!(r.content(B, "%"), before);
    assert_eq!(r.state(B), opened(B));
    assert_eq!(r.worker(B).await.failed, 1);
    for job in [&running, &pending_wait] {
        queue.delete(&job.id).await.unwrap();
    }

    r.new_release(B);
    let empty = r.dir.join("kosong");
    for (signal, code_value) in [("-INT", Some(1)), ("-KILL", None)] {
        r.next_second(B).await;
        let (code, stderr) = stop_child(start(r, &empty, READY), signal);
        assert_eq!(code, code_value, "{stderr}");
        assert_eq!(r.state(B), closed(), "{signal}");
        assert_eq!(r.status(B).await.lag[0], Lag::Unfinished, "{signal}");
    }
    mode(Patch::Succeeds);
    r.done(B).await;
}
