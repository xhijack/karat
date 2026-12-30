//! `uninstall-app`, `list-apps`, `remove-from-installed-apps`, and the site gate (M6 S16; DEV-72, DEV-73, DEV-88) on a
//! site with fixtures. Checked:
//!
//! - `--dry-run`, a rejection, and a failure before the first `DROP TABLE` do not change a single table;
//! - a failure after that is completed by the same command;
//! - the app's document hooks (`doc_events["*"]`) do not run once its tables have started to be dropped;
//! - data of other apps, modules made on the site, and documents that only link to the app's DocTypes are not touched;
//! - `deferred_insert` records that Karat cannot save yet are not lost from their queue;
//! - installing and removing an app does not erase the lag of another app, and does not run together with migrate;
//! - a server that is already running sees an install, an uninstall, a missing app, an unusable app list, and a
//!   `restore` in progress, without a restart.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s16 KARAT_TEST_DB_ROOT_PASSWORD=... KARAT_JOBS_BACKEND=inline \
//!   cargo test -p karat-cli --test m6s16_apps_db
//! ```
//!
//! Skipped without the first two env variables. The DBs and users `karat_m6s16_apps_*` are created from
//! `fixtures/snapshot.sql.gz` and dropped by this test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::apps::uninstall::{RemoveOpts, Removed, remove_app};
use karat_cli::apps::{Failure, install_apps as run_install, remove_from_site, site_apps};
use karat_cli::doctor::{Class, diagnose};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::migrate::output::Output;
use karat_cli::migrate::status::migration_status;
use karat_cli::sites::SiteRunner;
use karat_cli::{CliError, GlobalOpts};
use karat_core::cache::CacheKind;
use karat_core::config::{ConfigError, FileLock, update_site_config};
use karat_core::patch::{PatchDef, PatchPhase};
use karat_core::patch_state::Lag;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_desk::deferred_insert;
use karat_doc::DocState;
use karat_doc::controller::{self, ControllerRegistry, Event};
use karat_http::{GateState, ServerPaths, gate_state};
use karat_sdk::app::{AppCallables, AppDef, AppSet, Callable, HookFlow, install_apps};
use karat_sdk::report::ReportRegistry;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output as Exit, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SITE: &str = "karat.localhost";
const SYSMGR: &str = "ktsysmgrkey0001:ktsysmgrsec0001";
/// The app that is removed in this test.
const APP: &str = "s16hapus";
/// The only patch of the test apps, owned by `s16turun`.
const PATCH: &str = "s16turun.patches.one";
const INSTALLED: &str =
    "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = 'installed_apps'";
/// Calls to `before_uninstall` and `after_uninstall`.
static HOOKS: AtomicUsize = AtomicUsize::new(0);
/// `before_uninstall` fails after writing.
static FAIL: AtomicBool = AtomicBool::new(false);
/// `after_install` fails.
static FAIL_INSTALL: AtomicBool = AtomicBool::new(false);
/// DocTypes that reach the app's `doc_events["*"]`, in call order.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn before(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        assert!(ctx.flags.in_uninstall);
        HOOKS.fetch_add(1, Ordering::SeqCst);
        // Installs of other apps and migrates are held during this removal.
        let site_dir = ServerPaths::of(ctx).unwrap().sites.join(&ctx.site.name);
        for name in ["install_app", "migrate_all_sites", "bench_migrate"] {
            let other = FileLock::acquire(&site_dir, name, Duration::ZERO);
            assert!(
                matches!(other, Err(ConfigError::LockTimeout { .. })),
                "{name}"
            );
        }
        if FAIL.load(Ordering::SeqCst) {
            karat_db::execute(
                &mut ctx.db,
                "UPDATE `tabKT Simple` SET `title` = 'tertulis hook'",
                &[],
            )
            .await?;
            return Err(FrappeError::new(
                ExcType::ValidationError,
                "before_uninstall failed",
            ));
        }
        // Upstream does not read the result of this hook, so it does not cancel anything.
        Ok(HookFlow::Abort)
    })
}

fn after(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        assert!(!apps.iter().any(|a| a == APP));
        HOOKS.fetch_add(1, Ordering::SeqCst);
        Ok(HookFlow::Continue)
    })
}

fn installed(_: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async {
        if FAIL_INSTALL.load(Ordering::SeqCst) {
            return Err(FrappeError::new(
                ExcType::ValidationError,
                "after_install failed",
            ));
        }
        Ok(HookFlow::Continue)
    })
}

/// Installing an app does not run patches.
fn patch(_: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    Box::pin(async { Err(FrappeError::internal(format!("{PATCH} was run"))) })
}

/// A `doc_events["*"]` handler that needs a table of its own app; it does not change the content.
fn record<'a>(
    ctx: &'a mut Ctx,
    doc: &'a mut DocState,
    _: Event,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        SEEN.lock().unwrap().push(doc.meta().name.clone());
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabS16 A` SET `modified` = `modified`",
            &[],
        )
        .await?;
        Ok(None)
    })
}

/// Content of [`SEEN`] since the previous call.
fn seen() -> Vec<String> {
    std::mem::take(&mut *SEEN.lock().unwrap())
}

fn doctype(name: &str, module: &str, single: bool) -> Json {
    json!({
        "doctype": "DocType", "name": name, "module": module, "engine": "InnoDB", "custom": 0,
        "issingle": i64::from(single), "autoname": if single { "" } else { "field:judul" },
        "creation": "2026-01-01 10:00:00.000000", "modified": "2026-01-02 10:00:00.000000",
        "modified_by": "Administrator", "owner": "Administrator", "sort_field": "creation", "sort_order": "DESC",
        "field_order": ["judul"],
        "fields": [{"fieldname": "judul", "fieldtype": "Data", "label": "Judul", "default": "awal", "unique": 1}],
        "permissions": [{"role": "KT User", "read": 1, "write": 1, "create": 1}],
    })
}

/// `<root>/<app>/<app>/` of every test app, and `karat_fixtures` from the repo.
fn write_apps(root: &Path) {
    let write = |rel: String, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (app, title, doctypes) in [
        ("s16dasar", "Dasar", vec![("S16 Dasar", false)]),
        ("s16turun", "Turun", vec![("S16 Turun", false)]),
        (
            APP,
            "Hapus",
            vec![("S16 A", false), ("S16 B", false), ("S16 Setelan", true)],
        ),
    ] {
        let module = format!("Uji {title}");
        write(format!("{app}/{app}/__init__.py"), "");
        write(format!("{app}/{app}/modules.txt"), &format!("{module}\n"));
        for (name, single) in doctypes {
            let file = name.to_lowercase().replace(' ', "_");
            write(
                format!(
                    "{app}/{app}/uji_{}/doctype/{file}/{file}.json",
                    title.to_lowercase()
                ),
                &doctype(name, &module, single).to_string(),
            );
        }
    }
    write("s16turun/s16turun/patches.txt".to_owned(), PATCH);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle/apps/karat_fixtures/karat_fixtures");
    for file in ["__init__.py", "modules.txt", "patches.txt"] {
        let text = std::fs::read_to_string(fixtures.join(file)).unwrap();
        write(format!("karat_fixtures/karat_fixtures/{file}"), &text);
    }
}

fn register_apps() {
    let mut set = AppSet::default();
    let mut callables = AppCallables::default();
    for (path, hook) in [
        ("s16hapus.pasang.before", Callable::Install(before)),
        ("s16hapus.pasang.after", Callable::Install(after)),
        ("s16hapus.pasang.installed", Callable::Install(installed)),
    ] {
        callables.insert(path, hook).unwrap();
    }
    for (name, hooks, callables) in [
        ("s16dasar", json!({}), AppCallables::default()),
        (
            "s16turun",
            json!({"required_apps": ["uji/s16dasar"]}),
            AppCallables::default(),
        ),
        (
            APP,
            json!({
                "before_uninstall": ["s16hapus.pasang.before"], "after_uninstall": ["s16hapus.pasang.after"],
                "after_install": ["s16hapus.pasang.installed"],
                "doc_events": {"*": {"on_update": "s16hapus.dokumen.record", "after_delete": "s16hapus.dokumen.record"}},
                "scheduler_events": {"daily": ["s16hapus.tugas.daily"]},
            }),
            callables,
        ),
    ] {
        set.insert(AppDef {
            name,
            title: "Uji",
            version: "1.2.3",
            files: karat_upstream::frappe_app(),
            hooks,
            patches: if name == "s16turun" {
                vec![PatchDef {
                    name: PATCH,
                    phase: PatchPhase::PreModelSync,
                    doc: "",
                    run: patch,
                }]
            } else {
                Vec::new()
            },
            dashboards: Vec::new(),
            form_grid_templates: Vec::new(),
            callables,
            reports: ReportRegistry::default(),
        })
        .unwrap();
    }
    assert!(install_apps(set).is_ok());
    let mut controllers = ControllerRegistry::builtin();
    for name in ["S16 Dasar", "S16 Turun", "S16 A", "S16 B", "S16 Setelan"] {
        controllers.plain(name);
    }
    controllers.doc_event("s16hapus.dokumen.record", record);
    assert!(controller::install(controllers).is_ok());
}

struct TestDb {
    root: DbParams,
    db: String,
    dir: PathBuf,
}

impl TestDb {
    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn drop_db(&self) {
        let db = &self.db;
        let mut sql = format!("DROP DATABASE IF EXISTS `{db}`;\n");
        // `restore` creates the user for its connection host (`select user()`), next to '%' from `setup`.
        let hosts = format!("SELECT `host` FROM `mysql`.`user` WHERE `user` = '{db}';\n");
        for host in self.sql(None, &hosts).lines() {
            sql.push_str(&format!("DROP USER '{db}'@'{host}';\n"));
        }
        self.sql(None, &sql);
    }

    fn run(&self, sql: &str) {
        self.sql(Some(&self.db), &format!("{sql};\n"));
    }

    /// Result rows as tab-separated text.
    fn rows(&self, sql: &str) -> Vec<String> {
        self.sql(Some(&self.db), &format!("{sql};\n"))
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The content of every table, except Error Log.
    fn digest(&self) -> BTreeMap<String, String> {
        let tables = self.rows(
            "SELECT `table_name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() \
             AND `table_type` = 'BASE TABLE' AND `table_name` <> 'tabError Log'",
        );
        let list: Vec<String> = tables.iter().map(|t| format!("`{t}`")).collect();
        self.rows(&format!("CHECKSUM TABLE {}", list.join(", ")))
            .iter()
            .map(|line| {
                let (table, sum) = line.rsplit_once('\t').unwrap();
                let table = table.split_once('.').unwrap().1;
                (table.to_owned(), sum.to_owned())
            })
            .collect()
    }

    fn installed(&self) -> String {
        self.rows(INSTALLED).join("\n")
    }

    /// Changes `installed_apps` directly in the DB, without announcing it.
    fn set_installed(&self, json: &str) {
        self.run(&format!(
            "UPDATE `tabDefaultValue` SET `defvalue` = '{json}' WHERE `defkey` = 'installed_apps'"
        ));
    }

    fn doctypes(&self, like: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT `name` FROM `tabDocType` WHERE `name` LIKE '{like}' ORDER BY `name`"
        ))
    }

    fn tables(&self, like: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT `table_name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() \
             AND `table_name` LIKE '{like}' ORDER BY 1"
        ))
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        self.drop_db();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup() -> Option<TestDb> {
    let src = PathBuf::from(std::env::var_os("KARAT_TEST_SITES")?);
    let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
        .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
        .ok()?;
    let conf = karat_core::config::site_config(&src, Some(SITE)).unwrap();
    let t = TestDb {
        root: DbParams {
            user: "root".into(),
            password: Some(password),
            ..DbParams::server(&conf)
        },
        db: format!(
            "karat_m6s16_apps_{}",
            conf.db_name().unwrap().trim_start_matches("karat_")
        ),
        dir: Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("s16-apps-{}", std::process::id())),
    };
    let site_dir = t.dir.join("sites").join(SITE);
    std::fs::create_dir_all(&site_dir).unwrap();
    let common = "common_site_config.json";
    std::fs::copy(src.join(common), t.dir.join("sites").join(common)).unwrap();
    let secret = karat_core::random::generate_hash(16).unwrap();
    let mut config = json!({"db_name": t.db, "db_user": t.db, "db_password": secret});
    if let Some(key) = conf.str("encryption_key") {
        config["encryption_key"] = json!(key);
    }
    std::fs::write(site_dir.join("site_config.json"), config.to_string()).unwrap();
    t.drop_db();
    t.sql(
        None,
        &format!(
            "CREATE DATABASE `{0}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
             CREATE USER '{0}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{0}`.* TO '{0}'@'%';\n",
            t.db
        ),
    );
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot.sql.gz");
    let mut sql = String::new();
    flate2::read::MultiGzDecoder::new(std::fs::File::open(snapshot).unwrap())
        .read_to_string(&mut sql)
        .unwrap();
    t.sql(Some(&t.db), &sql);
    write_apps(&t.dir.join("apps"));
    Some(t)
}

/// The test site, `karat` as a command (its own [`SiteRunner`]), and a server that lives throughout the test.
struct Bench {
    t: TestDb,
    opts: GlobalOpts,
    cli: SiteRunner,
    port: u16,
}

impl Bench {
    async fn new(t: TestDb) -> Self {
        let opts = GlobalOpts {
            site: Some(SITE.to_owned()),
            sites: t.dir.join("sites"),
            apps: t.dir.join("apps"),
            assets: PathBuf::from("/tidak/ada"),
            verbose: false,
            force: false,
        };
        let cli = SiteRunner::new(&opts).await.unwrap();
        // Redis cache with the test DB prefix from a run that was aborted.
        let site = cli.state().sites.get(SITE).await.unwrap();
        site.cache.delete_pattern("*").await.unwrap();
        // A second `AppState`: its own cache, pool, and invalidation subscription, like another process.
        let server = SiteRunner::new(&opts).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let router = karat_http::app(server.state().clone(), Vec::new());
            axum::serve(listener, router).await.unwrap();
        });
        Self { t, opts, cli, port }
    }

    /// Status and body of `GET path`, after the writes that the server does after the response are done:
    /// `Session.update` fills `tabUser.last_active` after it has answered a request with a token, and
    /// [`TestDb::digest`] must not see that.
    async fn get(&self, path: &str, accept: &str) -> (u16, String) {
        let token = format!("authorization: token {SYSMGR}\r\n");
        self.request(path, accept, &token).await
    }

    /// [`Bench::get`] with its own `headers`; empty means Guest.
    async fn request(&self, path: &str, accept: &str, headers: &str) -> (u16, String) {
        let port = self.port;
        let [path, accept, headers] = [path, accept, headers].map(str::to_owned);
        let reply = tokio::task::spawn_blocking(move || {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            write!(
                s,
                "GET {path} HTTP/1.1\r\nhost: {SITE}\r\nconnection: close\r\naccept: {accept}\r\n{headers}\r\n"
            )
            .unwrap();
            let mut raw = Vec::new();
            s.read_to_end(&mut raw).unwrap();
            let text = String::from_utf8_lossy(&raw).into_owned();
            let (head, body) = text.split_once("\r\n\r\n").unwrap();
            (head[9..12].parse().unwrap(), body.to_owned())
        })
        .await
        .unwrap();
        assert!(karat_http::tasks::drain(Duration::from_secs(10)).await);
        reply
    }

    /// Waits for the cross-process invalidation until `GET path` has the status `want`.
    async fn wait(&self, path: &str, want: u16) {
        let started = Instant::now();
        loop {
            let (status, body) = self.get(path, "application/json").await;
            if status == want {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "{path}: {status}, not {want}: {body}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn site_dir(&self) -> PathBuf {
        self.opts.sites.join(SITE)
    }

    async fn site(&self) -> Arc<Site> {
        self.cli.state().sites.get(SITE).await.unwrap()
    }

    /// Announces a change of `installed_apps` to all processes.
    async fn announce(&self) {
        let site = self.site().await;
        karat_db::globals::clear_installed_apps(&site)
            .await
            .unwrap();
    }

    /// State of the site gate in the command process, not in the server.
    async fn gate(&self) -> GateState {
        self.cli
            .run(SITE, |ctx| Box::pin(gate_state(ctx)))
            .await
            .unwrap()
    }

    /// The lag that holds the site. The app list is read from the DB again, because the announcement of a command that
    /// has just finished may not have arrived yet; [`Bench::gate`] after it computes again too.
    async fn lag(&self) -> Vec<Lag> {
        let status = self.cli.run(SITE, |ctx| {
            Box::pin(async move {
                ctx.site.epochs.bump(CacheKind::InstalledApps);
                Ok(migration_status(ctx).await)
            })
        });
        status.await.unwrap().lag
    }

    async fn try_install(&self, app: &str) -> Vec<Failure> {
        run_install(&self.opts, &[app.to_owned()]).await.unwrap()
    }

    async fn install(&self, app: &str) {
        let failed = self.try_install(app).await;
        assert!(failed.is_empty(), "{failed:?}");
        assert!(self.t.installed().contains(app), "{app}");
    }

    async fn remove(&self, app: &str, opts: RemoveOpts) -> (Result<Removed, CliError>, String) {
        let out = Output::capture();
        let result = remove_app(&self.opts, &self.cli, SITE, app, opts, &out).await;
        (result, out.text())
    }

    /// [`Bench::remove`] must fail with the message `want` without changing a single table.
    async fn refused(&self, app: &str, opts: RemoveOpts, want: &str) {
        let before = self.t.digest();
        let (result, out) = self.remove(app, opts).await;
        let error = result.unwrap_err().to_string();
        assert!(error.contains(want), "{error}\n{out}");
        assert_eq!(changed(&before, &self.t.digest()), Vec::<String>::new());
    }

    /// The `karat` binary, which does not contain the apps of this test.
    fn karat(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_karat"));
        command
            .arg("--sites")
            .arg(&self.opts.sites)
            .arg("--apps")
            .arg(&self.opts.apps)
            .args(["--site", SITE])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn restore(&self, dump: &Path, args: &[&str]) -> Command {
        let password = self.t.root.password.as_deref().unwrap();
        let mut command = self.karat(&["restore", dump.to_str().unwrap()]);
        command
            .args(["--db-root-username", "root", "--db-root-password", password])
            .args(args);
        command
    }
}

/// Stdout and stderr of a process that exits with code `code`.
fn finished(exit: Exit, code: i32) -> (String, String) {
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    let (stdout, stderr) = (text(exit.stdout), text(exit.stderr));
    assert_eq!(exit.status.code(), Some(code), "{stdout}{stderr}");
    (stdout, stderr)
}

/// Tables whose content differs, that were added, or that are gone.
fn changed(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    let mut out: Vec<String> = before
        .iter()
        .filter(|(table, sum)| after.get(*table) != Some(*sum))
        .map(|(table, _)| table.clone())
        .collect();
    out.extend(after.keys().filter(|t| !before.contains_key(*t)).cloned());
    out
}

const YES: RemoveOpts = RemoveOpts {
    dry_run: false,
    yes: true,
    no_backup: true,
    force: false,
};
const DRY: RemoveOpts = RemoveOpts {
    dry_run: true,
    ..YES
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uninstall_app() {
    let Some(t) = setup() else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    register_apps();
    let b = Bench::new(t).await;
    deferred_queue(&b).await;
    module_map(&b).await;
    other_apps_and_dependencies(&b).await;
    lag_is_preserved(&b).await;
    during_migrate(&b).await;
    rejected_without_changes(&b).await;
    failure_midway(&b).await;
    other_data_intact(&b).await;
    install_fails(&b).await;
    let dump = backup_first(&b).await;
    corrupt_list(&b).await;
    missing_app(&b).await;
    restore_backup(&b, &dump);
    restore_while_serving(&b, &dump).await;
    partial_restore_fails(&b).await;
    // The server's work after a response finishes first, so that it does not write to a cache or DB that has been
    // dropped (K-M6-52).
    assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
    b.site().await.cache.delete_pattern("*").await.unwrap();
}

/// Queue records whose insert is not ported yet stay in the queue, in their original order, and other queues are still
/// saved (K-M6-45 d).
async fn deferred_queue(b: &Bench) {
    let row = |fields: Json| {
        let mut row = json!({
            "owner": "Administrator", "modified_by": "Administrator",
            "creation": "2026-01-01 10:00:00.000000", "modified": "2026-01-01 10:00:00.000000",
        });
        let map = row.as_object_mut().unwrap();
        map.extend(fields.as_object().unwrap().clone());
        row
    };
    let sidebar = |title: &str| row(json!({"title": title, "app": "frappe"}));
    let site = b.site().await;
    for (doctype, records) in [
        ("Sidebar", json!([sidebar("S16 1"), sidebar("S16 2")])),
        ("Sidebar", json!([sidebar("S16 3")])),
        ("KT Simple", json!([row(json!({"title": "s16-tunda"}))])),
    ] {
        deferred_insert::push(&site.cache, doctype, &records)
            .await
            .unwrap();
    }
    b.cli
        .run(SITE, |ctx| Box::pin(deferred_insert::save_to_db(ctx)))
        .await
        .unwrap();
    let count = "SELECT COUNT(*) FROM `tabKT Simple` WHERE `title` = 's16-tunda'";
    assert_eq!(b.t.rows(count), ["1"]);
    let queued = deferred_insert::queued(&site.cache, "KT Simple").await;
    assert_eq!(queued.unwrap(), Vec::<String>::new());
    let kept = deferred_insert::queued(&site.cache, "Sidebar")
        .await
        .unwrap();
    let titles: Vec<String> = kept
        .iter()
        .flat_map(|raw| serde_json::from_str::<Vec<Json>>(raw).unwrap())
        .map(|record| record["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(titles, ["S16 1", "S16 2", "S16 3"]);
    assert_eq!(
        b.t.rows("SELECT `name` FROM `tabSidebar` WHERE `name` LIKE 'S16 %'"),
        Vec::<String>::new()
    );
}

/// `setup_module_map(include_all_apps=...)`: the app commands see modules of apps that are not installed yet, migrate
/// (like requests and jobs) does not.
async fn module_map(b: &Bench) {
    let apps = b.cli.run(SITE, |ctx| {
        Box::pin(async move {
            let command = karat_doc::module_def::module_app(ctx, "Uji Hapus").await?;
            ctx.flags.in_migrate = true;
            let migrate = karat_doc::module_def::module_app(ctx, "Uji Hapus").await?;
            Ok([command, migrate])
        })
    });
    assert_eq!(apps.await.unwrap(), [Some(APP.to_owned()), None]);
}

async fn other_apps_and_dependencies(b: &Bench) {
    // `s16dasar` is installed along with it as a prerequisite.
    b.install("s16turun").await;
    let apps = b
        .cli
        .run(SITE, |ctx| Box::pin(site_apps(ctx)))
        .await
        .unwrap();
    let names: Vec<&str> = apps.rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(names, ["frappe", "karat_fixtures", "s16dasar", "s16turun"]);
    assert_eq!(apps.rows[3][1], "1.2.3");

    let needed = "App s16dasar is a dependency of s16turun. Uninstall s16turun first.\n";
    let (kept, out) = b.remove("s16dasar", YES).await;
    assert_eq!(kept.unwrap(), Removed::Kept);
    assert_eq!(out, needed);
    stale_list(b, needed).await;
    for app in ["s16turun", "s16dasar"] {
        assert_eq!(b.remove(app, YES).await.0.unwrap(), Removed::Done);
    }
    assert_eq!(b.t.doctypes("S16 %"), Vec::<String>::new());
    assert_eq!(b.t.tables("tabS16 %"), Vec::<String>::new());

    let (kept, out) = b.remove("s16dasar", YES).await;
    assert_eq!(kept.unwrap(), Removed::Kept);
    assert_eq!(out, format!("App s16dasar not installed on Site {SITE}\n"));
    b.refused("s16tidakada", YES, "remove-from-installed-apps s16tidakada")
        .await;
}

/// The uninstall decision is read from the DB, not from this process's cache, and is made again after other installs
/// are held.
async fn stale_list(b: &Bench, needed: &str) {
    let listed = b.t.installed();
    let old = ["frappe", "karat_fixtures", "s16dasar"].map(str::to_owned);
    // The announcement of the install above has already passed, so it does not drop this old list.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let site = b.site().await;
    karat_db::globals::prime_installed_apps(&site, old.to_vec());
    let cached = b.cli.run(SITE, |ctx| {
        Box::pin(async move {
            let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
            Ok(apps.len())
        })
    });
    assert_eq!(cached.await.unwrap(), old.len());
    let (kept, out) = b.remove("s16dasar", YES).await;
    assert_eq!(kept.unwrap(), Removed::Kept);
    assert_eq!(out, needed);

    // An app that requires it is recorded after the first check, while another `install-app` holds the lock.
    b.t.set_installed(&karat_core::json::py_json_dumps(&json!(old)));
    let install = FileLock::acquire(&b.site_dir(), "install_app", Duration::ZERO).unwrap();
    let out = Output::capture();
    let removing = remove_app(&b.opts, &b.cli, SITE, "s16dasar", YES, &out);
    let installing = async {
        while !out.text().contains("Uninstalling App s16dasar") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        b.t.set_installed(&listed);
        drop(install);
    };
    let both = async { tokio::join!(removing, installing) };
    let (kept, ()) = tokio::time::timeout(Duration::from_secs(60), both)
        .await
        .unwrap();
    assert_eq!(kept.unwrap(), Removed::Kept);
    assert!(out.text().ends_with(needed), "{}", out.text());
    assert_eq!(b.t.installed(), listed);
    b.announce().await;
}

/// The gate reads app versions and the Patch Log, so an app command may only change the records of the app it works on,
/// and a patch that `migrate --skip-failing` skipped only counts as done after the data of its app is deleted (DEV-88).
async fn lag_is_preserved(b: &Bench) {
    assert_eq!(b.lag().await, Vec::<Lag>::new());
    b.install("s16turun").await;
    let logged =
        format!("SELECT `skipped` FROM `tabPatch Log` WHERE `patch` = '{PATCH}' ORDER BY 1");
    assert_eq!(b.t.rows(&logged), ["0"]);
    b.t.run(&format!(
        "UPDATE `tabPatch Log` SET `skipped` = 1 WHERE `patch` = '{PATCH}'"
    ));
    let pending = [Lag::PendingPatches {
        app: "s16turun".to_owned(),
        count: 1,
        first: PATCH.to_owned(),
    }];
    assert_eq!(b.lag().await, pending);
    // Installed again with `--force`, and then after `remove-from-installed-apps`: its data is still the old data.
    for forced in [true, false] {
        if forced {
            let opts = GlobalOpts {
                force: true,
                ..b.opts.clone()
            };
            let failed = run_install(&opts, &["s16turun".to_owned()]).await.unwrap();
            assert!(failed.is_empty(), "{failed:?}");
        } else {
            assert!(remove_from_site(&b.cli, SITE, "s16turun").await.unwrap());
            b.install("s16turun").await;
        }
        assert_eq!(b.t.rows(&logged), ["1"], "--force: {forced}");
        assert_eq!(b.lag().await, pending, "--force: {forced}");
        assert_eq!(b.gate().await, GateState::Held, "--force: {forced}");
    }
    // `uninstall-app` deletes its data, so the next install starts from scratch.
    for app in ["s16turun", "s16dasar"] {
        assert_eq!(b.remove(app, YES).await.0.unwrap(), Removed::Done);
    }
    assert_eq!(b.t.rows(&logged), Vec::<String>::new());

    // `karat_fixtures` in the binary is newer than the recorded one; nothing else indicates that the site lags behind.
    let version = |app: &str| {
        b.t.rows(&format!(
            "SELECT `app_version` FROM `tabInstalled Application` WHERE `app_name` = '{app}'"
        ))
    };
    let set_version = |value: &str| {
        b.t.run(&format!(
            "UPDATE `tabInstalled Application` SET `app_version` = '{value}' WHERE `app_name` = 'karat_fixtures'"
        ));
    };
    let current = version("karat_fixtures");
    let [binary] = current.as_slice() else {
        panic!("{current:?}");
    };
    set_version("0.0.0");
    let behind = [Lag::AppVersion {
        app: "karat_fixtures".to_owned(),
        site: "0.0.0".to_owned(),
        binary: binary.clone(),
    }];
    assert_eq!(b.lag().await, behind);
    b.install("s16turun").await;
    assert_eq!(b.t.rows(&logged), ["0"]);
    assert_eq!(version("s16dasar"), ["1.2.3"]);
    assert_eq!(version("s16turun"), ["1.2.3"]);
    assert_eq!(b.lag().await, behind);
    assert_eq!(b.gate().await, GateState::Held);
    // An app without a row gets the version of the binary.
    b.t.run("DELETE FROM `tabInstalled Application` WHERE `app_name` = 's16dasar'");
    assert_eq!(b.remove("s16turun", YES).await.0.unwrap(), Removed::Done);
    assert_eq!(version("s16dasar"), ["1.2.3"]);
    assert_eq!(b.lag().await, behind);
    assert!(remove_from_site(&b.cli, SITE, "s16dasar").await.unwrap());
    assert_eq!(b.lag().await, behind);
    assert_eq!(b.gate().await, GateState::Held);
    set_version(binary);
    b.announce().await;
    assert_eq!(b.lag().await, Vec::<Lag>::new());
    // The data of `s16dasar` that `remove-from-installed-apps` left behind is used and then deleted by
    // [`during_migrate`].
}

/// An app command is rejected without waiting while `karat migrate` holds the site, and the other way round (hook
/// [`before`]). `--dry-run` only reads, so it still runs.
async fn during_migrate(b: &Bench) {
    b.install("s16dasar").await;
    let before = b.t.digest();
    for (name, command) in [
        ("migrate_all_sites", "`karat migrate --all-sites`"),
        ("bench_migrate", "`karat migrate`"),
    ] {
        let migrate = FileLock::acquire(&b.site_dir(), name, Duration::ZERO).unwrap();
        let install = run_install(&b.opts, &[APP.to_owned()]).await;
        let delist = remove_from_site(&b.cli, SITE, "s16dasar").await;
        for error in [
            install.unwrap_err().to_string(),
            b.remove("s16dasar", YES).await.0.unwrap_err().to_string(),
            delist.unwrap_err().to_string(),
        ] {
            let want = format!("site {SITE} is busy with {command} (lock {name})");
            assert!(error.contains(&want), "{error}");
        }
        assert_eq!(b.remove("s16dasar", DRY).await.0.unwrap(), Removed::Done);
        drop(migrate);
    }
    // A lock that is not obtained is recorded in the Error Log, except when `restore` or `new-site` is replacing the
    // DB.
    let logs = "SELECT COUNT(*) FROM `tabError Log`";
    for (held, command, recorded) in [
        (&["install_app"][..], "`karat install-app`", true),
        (
            &["site_restore", "install_app"][..],
            "`karat restore`",
            false,
        ),
    ] {
        let logged = b.t.rows(logs);
        let other: Vec<FileLock> = held
            .iter()
            .map(|name| FileLock::acquire(&b.site_dir(), name, Duration::ZERO).unwrap())
            .collect();
        let error = run_install(&b.opts, &[APP.to_owned()]).await.unwrap_err();
        drop(other);
        assert!(
            error.to_string().contains(&format!("busy with {command}")),
            "{error}"
        );
        assert_eq!(b.t.rows(logs) != logged, recorded, "{command}");
    }
    assert_eq!(changed(&before, &b.t.digest()), Vec::<String>::new());
    assert_eq!(b.remove("s16dasar", YES).await.0.unwrap(), Removed::Done);
}

async fn rejected_without_changes(b: &Bench) {
    let list = "/api/resource/S16%20A";
    assert_ne!(b.get(list, "application/json").await.0, 200);
    b.install(APP).await;
    b.wait(list, 200).await;

    // Dry run: hooks do not run and no table changes.
    let before = b.t.digest();
    let (done, out) = b.remove(APP, DRY).await;
    assert_eq!(done.unwrap(), Removed::Done);
    assert_eq!(changed(&before, &b.t.digest()), Vec::<String>::new());
    assert_eq!(HOOKS.load(Ordering::SeqCst), 0);
    for line in [
        "Deleting Module 'Uji Hapus'",
        "* removing DocType 'S16 A'...",
        "* removing DocType 'S16 Setelan'...",
        "* removing Module Def 'Uji Hapus'...",
    ] {
        assert!(out.lines().any(|l| l == line), "{line}\n{out}");
    }
    assert!(!out.contains("dropping"), "{out}");

    // Documents that Karat cannot delete yet: rejected before the hooks, and also reported by a dry run after its list.
    b.t.run(
        "INSERT INTO `tabSidebar` (`name`, `creation`, `modified`, `module`, `standard`) \
         VALUES ('S16 Navigasi', NOW(6), NOW(6), 'Uji Hapus', 1)",
    );
    b.refused(APP, YES, "S16 Navigasi").await;
    b.refused(APP, DRY, "S16 Navigasi").await;
    assert_eq!(HOOKS.load(Ordering::SeqCst), 0);
    b.t.run("DELETE FROM `tabSidebar` WHERE `name` = 'S16 Navigasi'");
}

async fn failure_midway(b: &Bench) {
    // Before the deletion: what the hook wrote is rolled back too.
    FAIL.store(true, Ordering::SeqCst);
    b.refused(APP, YES, "before_uninstall failed").await;
    FAIL.store(false, Ordering::SeqCst);

    // After the Singles are deleted, before the first `DROP TABLE`: a linked document is locked by another transaction.
    // Not a Custom Field: deleting a Single scans that whole table (`delete_doc.py` 139), so an earlier statement would
    // be the one that waits.
    b.t.run(
        "INSERT INTO `tabProperty Setter` (`name`, `creation`, `modified`, `doctype_or_field`, `doc_type`, `field_name`, \
         `property`, `property_type`, `value`, `module`) VALUES ('ToDo-date-bold', NOW(6), NOW(6), 'DocField', 'ToDo', \
         'date', 'bold', 'Check', '1', 'Uji Hapus')",
    );
    let site = b.site().await;
    let mut other = karat_db::detached::pool(&site).begin().await.unwrap();
    let lock = "SELECT `name` FROM `tabProperty Setter` WHERE `name` = 'ToDo-date-bold' FOR UPDATE";
    assert_eq!(
        karat_db::sql_conn(&mut other, lock, &[])
            .await
            .unwrap()
            .len(),
        1
    );
    b.refused(APP, YES, "can not be deleted right now").await;
    other.rollback().await.unwrap();

    // After the table of `S16 A` is dropped: `S16 B` is held by a foreign key.
    b.t.run("CREATE TABLE `s16_penahan` (`b` varchar(140), FOREIGN KEY (`b`) REFERENCES `tabS16 B` (`name`))");
    let (result, out) = b.remove(APP, YES).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("foreign key"), "{error}\n{out}");
    assert_eq!(b.t.tables("tabS16 %"), ["tabS16 B"]);
    assert_eq!(b.t.doctypes("S16 %"), ["S16 B"]);
    assert!(b.t.installed().contains(APP));
    assert_eq!(
        b.t.rows("SELECT `name` FROM `tabModule Def` WHERE `app_name` = 's16hapus'"),
        ["Uji Hapus"]
    );
    b.t.run("DROP TABLE `s16_penahan`");

    // The table that the app's `doc_events["*"]` handler uses no longer exists.
    HOOKS.store(0, Ordering::SeqCst);
    seen();
    let (done, out) = b.remove(APP, YES).await;
    assert_eq!(done.unwrap(), Removed::Done);
    assert_eq!(seen(), Vec::<String>::new());
    assert!(!out.contains("'S16 A'"), "{out}");
    assert!(
        out.ends_with(&format!("Uninstalled App {APP} from Site {SITE}\n")),
        "{out}"
    );
    assert_eq!(HOOKS.load(Ordering::SeqCst), 2);
    assert_eq!(b.t.tables("tabS16 %"), Vec::<String>::new());
    assert_eq!(b.t.doctypes("S16 %"), Vec::<String>::new());
    assert!(!b.t.installed().contains(APP));
    // `frappe.db.set_value` updates `modified`, while `install-app` writes the row from scratch.
    assert_eq!(
        b.t.rows(
            "SELECT `modified` > `creation`, `modified_by` FROM `tabDefaultValue` WHERE `defkey` = 'installed_apps'"
        ),
        ["1\tAdministrator"]
    );
    b.wait("/api/resource/S16%20A", 404).await;
}

/// Site content before and after one cycle of install and uninstall.
async fn other_data_intact(b: &Bench) {
    // Belongs to the site: a module made there that points to the app, and a document that links to a DocType of the
    // app.
    b.t.run(
        "INSERT INTO `tabModule Def` (`name`, `creation`, `modified`, `module_name`, `app_name`, `custom`) \
         VALUES ('Modul Situs', NOW(6), NOW(6), 'Modul Situs', 's16hapus', 1)",
    );
    b.t.run(
        "INSERT INTO `tabToDo` (`name`, `creation`, `modified`, `description`, `reference_type`, `reference_name`) \
         VALUES ('s16-todo', NOW(6), NOW(6), 'x', 'S16 A', 'satu')",
    );
    b.t.run(
        "INSERT INTO `tabDocType` (`name`, `creation`, `modified`, `module`, `custom`) \
         VALUES ('S16Z Situs', NOW(6), NOW(6), 'Modul Situs', 1)",
    );
    b.t.run("CREATE TABLE `tabS16Z Situs` (`name` varchar(140) PRIMARY KEY)");
    let before = b.t.digest();
    b.install(APP).await;
    b.t.run("INSERT INTO `tabS16 A` (`name`, `creation`, `modified`, `judul`) VALUES ('satu', NOW(6), NOW(6), 'satu')");
    assert!(seen().contains(&"Installed Applications".to_owned()));
    let (done, out) = b.remove(APP, YES).await;
    assert_eq!(done.unwrap(), Removed::Done);
    // What is deleted before the first `DROP TABLE` still runs the app's hooks; what comes after does not.
    assert_eq!(seen(), ["S16 Setelan"]);
    assert!(
        out.contains("* releasing custom Module Def 'Modul Situs' from 's16hapus'...\n"),
        "{out}"
    );
    let expected = [
        "tabDefaultValue",
        "tabDeleted Document",
        "tabInstalled Application",
        "tabModule Def",
        // Leftovers that upstream leaves behind too (sdk.md J6, J7).
        "tabScheduled Job Type",
        // `modified` of System Settings and Installed Applications.
        "tabSingles",
    ];
    let unexpected: Vec<String> = changed(&before, &b.t.digest())
        .into_iter()
        .filter(|table| !expected.contains(&table.as_str()))
        .collect();
    assert_eq!(unexpected, Vec::<String>::new());
    assert_eq!(
        b.t.rows("SELECT `name`, `app_name` FROM `tabModule Def` WHERE `custom` = 1 AND `name` = 'Modul Situs'"),
        ["Modul Situs\tNULL"]
    );
    assert_eq!(
        b.t.rows("SELECT `method` FROM `tabScheduled Job Type` WHERE `method` LIKE 's16hapus.%'"),
        ["s16hapus.tugas.daily"]
    );
}

/// An `after_install` that fails: the app is no longer recorded, and writing that record again does not run its
/// document hooks.
async fn install_fails(b: &Bench) {
    FAIL_INSTALL.store(true, Ordering::SeqCst);
    seen();
    let failed = b.try_install(APP).await;
    FAIL_INSTALL.store(false, Ordering::SeqCst);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (failed[0].site.as_str(), failed[0].app.as_str()),
        (SITE, APP)
    );
    let error = failed[0].error.to_string();
    assert!(error.contains("after_install failed"), "{error}");
    let saved = seen()
        .iter()
        .filter(|doctype| *doctype == "Installed Applications")
        .count();
    assert_eq!(saved, 1);
    assert_eq!(b.t.installed(), "[\"frappe\", \"karat_fixtures\"]");
    let recorded = "SELECT `app_name` FROM `tabInstalled Application` ORDER BY `idx`";
    assert_eq!(b.t.rows(recorded), ["frappe", "karat_fixtures"]);
}

/// The result is the backup file that the uninstall made.
async fn backup_first(b: &Bench) -> PathBuf {
    b.install(APP).await;
    b.t.run("INSERT INTO `tabS16 A` (`name`, `creation`, `modified`, `judul`) VALUES ('dua', NOW(6), NOW(6), 'dua')");
    let backup = RemoveOpts {
        no_backup: false,
        ..YES
    };
    let private = b.site_dir().join("private");
    // The site's backup exclusions do not apply to tables that are about to be dropped.
    update_site_config(&b.site_dir(), "backup", json!({"excludes": ["S16 A"]})).unwrap();
    // The backup directory cannot be created: the app stays installed.
    let _ = std::fs::remove_dir_all(&private);
    std::fs::write(&private, "not a directory").unwrap();
    b.refused(APP, backup, "so app s16hapus was not removed")
        .await;
    std::fs::remove_file(&private).unwrap();

    let (done, out) = b.remove(APP, backup).await;
    assert_eq!(done.unwrap(), Removed::Done);
    assert!(out.contains("Backing up...\n"), "{out}");
    let dumps: Vec<PathBuf> = std::fs::read_dir(private.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with("-database.sql.gz"))
        .collect();
    assert_eq!(dumps.len(), 1, "{dumps:?}");
    let path = format!("Database backup: {}\n", dumps[0].display());
    assert!(out.contains(&path), "{path}\n{out}");
    assert!(dump_text(&dumps[0]).contains("CREATE TABLE `tabS16 A`"));
    dumps[0].clone()
}

fn dump_text(dump: &Path) -> String {
    let mut raw = Vec::new();
    flate2::read::MultiGzDecoder::new(std::fs::File::open(dump).unwrap())
        .read_to_end(&mut raw)
        .unwrap();
    String::from_utf8_lossy(&raw).into_owned()
}

/// DEV-72: a site with unusable `installed_apps` is not served, and the app commands reject it without changing
/// anything. Once it is fixed directly in the DB, the site opens without an announcement.
async fn corrupt_list(b: &Bench) {
    let list = "/api/resource/KT%20Simple";
    b.wait(list, 200).await;
    let good = b.t.installed();
    let broken = "[\"frappe\"";
    for bad in [broken, "[]", "[\"karat_fixtures\"]"] {
        b.t.set_installed(bad);
        b.announce().await;
        b.wait(list, 503).await;
        let gate = b.gate().await;
        assert!(
            matches!(gate, GateState::InvalidApps { .. }),
            "{bad}: {gate:?}"
        );
        if bad == broken {
            b.refused("karat_fixtures", YES, "installed_apps").await;
            let before = b.t.digest();
            let error = remove_from_site(&b.cli, SITE, "karat_fixtures").await;
            assert!(error.unwrap_err().to_string().contains("installed_apps"));
            assert_eq!(changed(&before, &b.t.digest()), Vec::<String>::new());
            // Document hooks are read through their own path: a broken list makes the save fail instead of skipping the
            // app's hooks.
            let hooks = b.cli.run(SITE, |ctx| {
                Box::pin(async move {
                    ctx.site.epochs.bump(CacheKind::InstalledApps);
                    Ok(karat_doc::guard::hooks(ctx).await.map(|_| ()))
                })
            });
            let error = hooks.await.unwrap().unwrap_err();
            assert!(error.message.contains("installed_apps"), "{error:?}");
        }
        b.t.set_installed(&good);
        let (status, body) = b.get(list, "application/json").await;
        assert_eq!(status, 200, "{bad}: {body}");
    }
    // The row does not exist yet, as in the middle of a `restore`.
    let rename = |from: &str, to: &str| {
        b.t.run(&format!(
            "UPDATE `tabDefaultValue` SET `defkey` = '{to}' WHERE `defkey` = '{from}'"
        ));
    };
    rename("installed_apps", "s16_simpan");
    b.announce().await;
    b.wait(list, 503).await;
    rename("s16_simpan", "installed_apps");
    assert_eq!(b.get(list, "application/json").await.0, 200);
    // Not even the table exists yet: a gate that cannot be computed is an error, not an open or held answer.
    b.t.run("RENAME TABLE `tabDefaultValue` TO `s16_simpan`");
    let gate = b.cli.run(SITE, |ctx| {
        Box::pin(async move {
            ctx.site.epochs.bump(CacheKind::InstalledApps);
            Ok(gate_state(ctx).await)
        })
    });
    let gate = gate.await.unwrap();
    b.t.run("RENAME TABLE `s16_simpan` TO `tabDefaultValue`");
    assert!(gate.is_err(), "{gate:?}");
    b.announce().await;
}

/// DEV-72: an app that is not in the binary closes a site that is being served, and the only way out is
/// `remove-from-installed-apps`. Two missing apps at once: the site only opens after both are removed.
async fn missing_app(b: &Bench) {
    // R17: `karat_fixtures` is installed and the site is served.
    b.wait("/api/resource/KT%20Simple", 200).await;
    b.t.set_installed("[\"frappe\", \"karat_fixtures\", \"s16hilang1\", \"s16hilang2\"]");
    b.t.run(
        "INSERT INTO `tabInstalled Application` (`name`, `creation`, `modified`, `parent`, `parenttype`, `parentfield`, \
         `idx`, `app_name`, `app_version`) VALUES ('s16-hilang-1', NOW(6), NOW(6), 'Installed Applications', \
         'Installed Applications', 'installed_applications', 3, 's16hilang1', '1')",
    );
    b.announce().await;
    b.wait("/api/resource/KT%20Simple", 503).await;
    let (_, body) = b.get("/api/method/ping", "application/json").await;
    assert_eq!(
        serde_json::from_str::<Json>(&body).unwrap()["exc_type"],
        "SessionStopped"
    );
    let (status, body) = b.get("/desk", "text/html").await;
    assert_eq!(status, 503);
    assert!(body.contains("The system is being updated"), "{body}");
    // What uninstall cannot fix names the right command.
    b.refused(
        "karat_fixtures",
        YES,
        "remove-from-installed-apps s16hilang1",
    )
    .await;

    let refused = |app: &str| GateState::Refused {
        app: app.to_owned(),
    };
    assert_eq!(b.gate().await, refused("s16hilang1"));
    assert!(remove_from_site(&b.cli, SITE, "s16hilang1").await.unwrap());
    assert_eq!(
        b.t.installed(),
        "[\"frappe\", \"karat_fixtures\", \"s16hilang2\"]"
    );
    assert_eq!(b.gate().await, refused("s16hilang2"));
    // The row of `s16hilang1` is only dropped together with the last missing app, but it no longer closes the site.
    let report = diagnose(&b.opts, SITE).await.unwrap();
    let missing: Vec<(Class, &str)> = report
        .findings
        .iter()
        .filter(|finding| finding.id == "DR-APP-01")
        .flat_map(|finding| {
            finding
                .items
                .iter()
                .map(|item| (finding.class, item.as_str()))
        })
        .collect();
    assert_eq!(
        missing,
        [
            (Class::Unsupported, "s16hilang2"),
            (
                Class::Info,
                "s16hilang1 (1): already removed and does not close the site, only its row in Installed Applications is left"
            )
        ]
    );
    b.wait("/api/resource/KT%20Simple", 503).await;
    assert!(remove_from_site(&b.cli, SITE, "s16hilang2").await.unwrap());
    assert_eq!(b.gate().await, GateState::Open);
    b.wait("/api/resource/KT%20Simple", 200).await;
    assert_eq!(b.t.installed(), "[\"frappe\", \"karat_fixtures\"]");
    assert_eq!(
        b.t.rows("SELECT `app_name` FROM `tabInstalled Application` ORDER BY `idx`"),
        ["frappe", "karat_fixtures"]
    );
    let config = || {
        let raw = std::fs::read(b.site_dir().join("site_config.json")).unwrap();
        serde_json::from_slice::<Json>(&raw).unwrap()["installed_apps"].clone()
    };
    let expected = json!(["frappe", "karat_fixtures"]);
    assert_eq!(config(), expected);

    // A repeat does not change the DB content, but a copy in `site_config.json` that lags behind is brought in line
    // again.
    update_site_config(&b.site_dir(), "installed_apps", json!(["frappe"])).unwrap();
    let before = b.t.digest();
    assert!(!remove_from_site(&b.cli, SITE, "s16hilang2").await.unwrap());
    assert_eq!(changed(&before, &b.t.digest()), Vec::<String>::new());
    assert_eq!(config(), expected);
}

/// The backup before an uninstall brings the app back with its data, also through a binary that does not contain that
/// app: `restore` succeeds and names the way out for the closed site.
fn restore_backup(b: &Bench, dump: &Path) {
    let run = |args: &[&str]| finished(b.karat(args).output().unwrap(), 0);
    // A requested app that is already recorded in the backup does not get in the way of anything.
    let args = ["--install-app", "karat_fixtures"];
    let (stdout, stderr) = finished(b.restore(dump, &args).output().unwrap(), 0);
    assert!(
        stdout.contains("App karat_fixtures already installed"),
        "{stdout}"
    );
    let way_out = format!("remove-from-installed-apps {APP}");
    assert!(stderr.contains(&way_out), "{stderr}");
    assert!(b.t.installed().contains(APP));
    assert_eq!(b.t.rows("SELECT `name` FROM `tabS16 A`"), ["dua"]);
    let (stdout, _) = run(&["list-apps"]);
    assert!(stdout.contains(APP), "{stdout}");

    let (_, stderr) = run(&["remove-from-installed-apps", APP]);
    assert!(stderr.contains("Its data stays on the site"), "{stderr}");
    assert_eq!(b.t.installed(), "[\"frappe\", \"karat_fixtures\"]");
    assert_eq!(b.t.rows("SELECT `name` FROM `tabS16 A`"), ["dua"]);
    let (_, stderr) = run(&["remove-from-installed-apps", APP]);
    assert!(
        stderr.contains(&format!("App {APP} is not installed on site {SITE}")),
        "{stderr}"
    );
    assert!(!stderr.contains("Its data stays on the site"), "{stderr}");
}

/// `restore` on a site that is being served: the server follows the new DB content before the command is done. A
/// requested app that cannot be installed yet makes its exit code 1, and the rest is still done.
async fn restore_while_serving(b: &Bench, dump: &Path) {
    let flag = "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'System Settings' AND `field` = 'enable_scheduler'";
    // The dump contains the current value, because the restore above kept the value from before it.
    let opposite = if b.t.rows(flag) == ["1"] { "0" } else { "1" };
    b.t.run("DELETE FROM `tabSingles` WHERE `doctype` = 'System Settings' AND `field` = 'enable_scheduler'");
    b.t.run(&format!(
        "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES ('System Settings', 'enable_scheduler', '{opposite}')"
    ));
    let files = b.t.dir.join("berkas");
    let public = files.join(SITE).join("public/files");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("s16.txt"), "isi").unwrap();
    let tar = b.t.dir.join("berkas.tar");
    let packed = Command::new("tar")
        .arg("cf")
        .arg(&tar)
        .arg("-C")
        .arg(&files)
        .arg(format!("./{SITE}"))
        .status()
        .unwrap();
    assert!(packed.success());
    update_site_config(&b.site_dir(), "install_apps", json!(["s16lain"])).unwrap();
    // The end of the backup can already be read, but its import is not finished yet. The restore client uses
    // `--safe-updates`, like upstream, so the UPDATE names an indexed column (`parent`).
    let slow = b.t.dir.join("lambat.sql");
    let tail = "UPDATE `tabDefaultValue` SET `defvalue` = '[\"frappe\", \"karat_fixtures\", \"s16hapus\", \
                \"s16hilang\"]' WHERE `parent` = '__global' AND `defkey` = 'installed_apps';\nDO SLEEP(8);\n";
    std::fs::write(&slow, dump_text(dump) + tail).unwrap();

    let list = "/api/resource/KT%20Simple";
    b.wait(list, 200).await;
    let args = [
        "--install-app",
        "karat_lain",
        "--with-public-files",
        tar.to_str().unwrap(),
    ];
    // `DROP DATABASE` waits for a transaction that reads `__Auth`, the first table by name. Guest requests do not need
    // that table, so the server stores the gate answer from the old DB again after `restore` is announced for the first
    // time.
    let site = b.site().await;
    let mut reader = karat_db::detached::pool(&site).begin().await.unwrap();
    let read = "SELECT `name` FROM `__Auth` LIMIT 1";
    karat_db::execute_conn(&mut reader, read, &[])
        .await
        .unwrap();
    let mut restore = b.restore(&slow, &args).spawn().unwrap();
    let dropping = format!(
        "SELECT COUNT(*) FROM `information_schema`.`processlist` WHERE `state` = 'Waiting for table metadata lock' \
         AND `info` LIKE 'DROP DATABASE%{}%';\n",
        b.t.db
    );
    let started = Instant::now();
    while b.t.sql(None, &dropping).trim() != "1" {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the old DB is not dropped yet"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (status, body) = b.request("/api/method/ping", "application/json", "").await;
    assert_eq!(status, 200, "{body}");
    reader.commit().await.unwrap();
    let started = Instant::now();
    let query = format!("{INSTALLED};\n");
    // During the import the table may not exist yet.
    while !run_sql(&b.t.root, Some(&b.t.db), &query).is_ok_and(|apps| apps.contains("s16hilang")) {
        assert!(started.elapsed() < Duration::from_secs(300));
        if restore.try_wait().unwrap().is_some() {
            finished(restore.wait_with_output().unwrap(), 1);
            panic!("restore finished before its content could be read");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (status, body) = b.get(list, "application/json").await;
    assert_eq!(status, 503, "{body}");
    assert!(
        restore.try_wait().unwrap().is_none(),
        "the import is already finished"
    );

    let (_, stderr) = finished(restore.wait_with_output().unwrap(), 1);
    for line in [
        "remove-from-installed-apps s16hapus",
        "remove-from-installed-apps s16hilang",
        "install-app s16lain karat_lain",
    ] {
        assert!(stderr.contains(line), "{line}\n{stderr}");
    }
    let restored = std::fs::read_to_string(b.site_dir().join("public/files/s16.txt"));
    assert_eq!(restored.unwrap(), "isi");
    assert_eq!(b.t.rows(flag), [opposite]);
    for app in [APP, "s16hilang"] {
        assert!(remove_from_site(&b.cli, SITE, app).await.unwrap());
    }
    b.wait(list, 200).await;
}

/// A `partial-restore` that stops halfway has already changed the DB, so the server is still told.
async fn partial_restore_fails(b: &Bench) {
    let dump = b.t.dir.join("sebagian.sql");
    let sql = format!(
        "-- Partial Backup of Frappe Site {SITE}\n\
         UPDATE `tabDefaultValue` SET `defvalue` = '[\"frappe\", \"s16hilang\"]' WHERE `parent` = '__global' AND \
         `defkey` = 'installed_apps';\n\
         SELEK;\n"
    );
    std::fs::write(&dump, sql).unwrap();
    let args = ["partial-restore", dump.to_str().unwrap()];
    finished(b.karat(&args).output().unwrap(), 1);
    assert_eq!(b.t.installed(), "[\"frappe\", \"s16hilang\"]");
    b.wait("/api/resource/KT%20Simple", 503).await;
}
