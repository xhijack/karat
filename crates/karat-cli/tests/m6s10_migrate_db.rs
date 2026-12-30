//! `karat migrate` (FR-CLI-3, FR-SDK-5, FR-CLI-12): the patch runner, order and transactions of `SiteMigration`,
//! rejection before any change, the lock, the `post_schema_updates` steps, and `migration_status`. Needs a private DB
//! (`KARAT_TEST_SITES`, site `karat.localhost` from `scripts/karat-env.sh`); skipped without that env.
//!
//! The Rust app `uji_m6s10` is compiled into this test process and written to `installed_apps`. Every test starts from
//! [`Fixture::start`], which undoes the changes of other tests, also of those that stopped halfway, and restores the
//! site at the end. [`real_steps`] writes more than can be restored, so it uses its own DB from
//! `fixtures/snapshot.sql.gz` (needs `KARAT_TEST_DB_ROOT_PASSWORD`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::app::{App, AppRegistrar};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::migrate::after_migrate::{self, sync_languages};
use karat_cli::migrate::navbar::sync_standard_items;
use karat_cli::migrate::orphans::{
    Apps, delete_duplicate_icons, remove_orphan_doctypes, remove_orphan_entities,
};
use karat_cli::migrate::output::Output;
use karat_cli::migrate::patches::{AppPatches, Patch, RunAll, run_all};
use karat_cli::migrate::preflight;
use karat_cli::migrate::sequences::create_missing_sequences;
use karat_cli::migrate::status::migration_status;
use karat_cli::migrate::steps::Steps;
use karat_cli::migrate::{BypassPatchArgs, MigrateError, SchemaSteps, SiteMigration, bypass_patch};
use karat_cli::{CliError, GlobalOpts, SiteRunner};
use karat_core::config::ConfigError;
use karat_core::meta::DocMeta;
use karat_core::patch::{PatchDef, PatchPhase};
use karat_core::patch_state::{Lag, MigrationState};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_sdk::app::{Callable, HookFlow};
use karat_upstream::{Entry, Pack};
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex, MutexGuard};

const SITE: &str = "karat.localhost";
/// Marker of an unfinished migrate (`migrate::marker`).
const UNFINISHED: &str = "migrate_unfinished";
const APP: &str = "uji_m6s10";
const PATCHES: &str = "[pre_model_sync]
uji_m6s10.patches.one
uji_m6s10.patches.flaky

[post_model_sync]
uji_m6s10.patches.two
uji_m6s10.patches.mandatory #2
";

/// Behaviour of `flaky` and `mandatory`: 0 = succeeds, 1 = error, 2 = panic, 3 = never finishes.
static FLAKY: AtomicU8 = AtomicU8::new(0);
static MANDATORY: AtomicU8 = AtomicU8::new(0);
static MANDATORY_RUNS: AtomicUsize = AtomicUsize::new(0);
/// The meta that `flaky` and `mandatory` load, i.e. while `in_patch` is on.
static META_PATCH: std::sync::Mutex<Vec<Arc<DocMeta>>> = std::sync::Mutex::new(Vec::new());
const DOCTYPE_META: &str = "KT Series";
/// The modes of `flaky` that stop inside a nested save, and a part of their error.
const NESTED: [(u8, &str); 2] = [
    (2, "panic: flaky panicked"),
    (4, "Cannot delete Home and Attachments folders"),
];
/// `developer_mode` as hooks, patches, and steps read it.
static DEVELOPER_MODE: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());

fn record_developer_mode(ctx: &Ctx, step: &str) {
    let enabled = ctx.site.config.truthy("developer_mode");
    let mut records = DEVELOPER_MODE.lock().unwrap();
    records.push((step.to_owned(), enabled));
}

async fn write_step(ctx: &mut Ctx, key: &str) -> FrappeResult<()> {
    record_developer_mode(ctx, key);
    karat_db::execute(
        &mut ctx.db,
        "insert into `tabDefaultValue` (`name`, `parent`, `defkey`, `defvalue`) values (?, 'uji_m6s10', ?, ?)",
        &[key.into(), key.into(), i64::from(ctx.flags.in_patch).into()],
    )
    .await?;
    Ok(())
}

/// A meta that a patch loaded is never used after `in_patch` is off.
async fn patch_meta_dropped(ctx: &mut Ctx) -> FrappeResult<()> {
    assert!(!ctx.flags.in_patch);
    let current = karat_meta::get_meta(ctx, DOCTYPE_META).await?;
    let old = META_PATCH.lock().unwrap();
    assert!(!old.iter().any(|m| Arc::ptr_eq(m, &current)));
    Ok(())
}

/// Deleting a File deletes the Files attached to it (`file_manager.py:remove_all`). What is attached here is the Home
/// folder, so the error comes from a second-level delete.
async fn nested_delete_fails(ctx: &mut Ctx) -> FrappeResult<()> {
    for (name, parent, home) in [
        ("uji-m6s10-a", Value::Null, 0),
        ("uji-m6s10-b", "uji-m6s10-a".into(), 1),
    ] {
        karat_db::execute(
            &mut ctx.db,
            "insert into `tabFile` (`name`, `creation`, `modified`, `file_name`, `is_private`, `is_home_folder`, \
             `attached_to_doctype`, `attached_to_name`) values (?, now(6), now(6), ?, 1, ?, 'File', ?)",
            &[name.into(), name.into(), Value::Int(home), parent],
        )
        .await?;
    }
    let opts = DeleteOpts::default();
    delete_doc(ctx, "File", &"uji-m6s10-a".into(), &opts)
        .await
        .map(drop)
}

async fn behaviour(ctx: &mut Ctx, key: &str, mode: &AtomicU8) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, DOCTYPE_META).await?;
    META_PATCH.lock().unwrap().push(meta);
    write_step(ctx, key).await?;
    match mode.load(Ordering::SeqCst) {
        0 => Ok(()),
        1 => Err(ctx.throw(ExcType::ValidationError, format!("{key} failed"))),
        2 => {
            // Like a panic in the innermost save: there is no `leave_nested` (K-M6-32).
            while ctx.enter_nested().is_ok() {}
            panic!("{key} panicked")
        }
        4 => nested_delete_fails(ctx).await,
        _ => {
            println!("{READY}");
            std::future::pending().await
        }
    }
}

fn one(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    Box::pin(write_step(ctx, "one"))
}
fn flaky(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    Box::pin(behaviour(ctx, "flaky", &FLAKY))
}
fn two(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    Box::pin(write_step(ctx, "two"))
}
fn mandatory(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<()>> {
    MANDATORY_RUNS.fetch_add(1, Ordering::SeqCst);
    Box::pin(behaviour(ctx, "mandatory", &MANDATORY))
}
fn before_migrate(ctx: &mut Ctx) -> BoxFuture<'_, FrappeResult<HookFlow>> {
    Box::pin(async move {
        write_step(ctx, "before_migrate").await?;
        Ok(HookFlow::Continue)
    })
}

struct TestApp;

impl App for TestApp {
    fn name(&self) -> &'static str {
        APP
    }
    fn title(&self) -> &'static str {
        "Uji M6 S10"
    }
    fn version(&self) -> &'static str {
        "0.1.0"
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
        json!({
            "before_migrate": "uji_m6s10.install.before_migrate",
            "never_skip_patches": ["uji_m6s10.patches.mandatory"],
        })
    }
    fn patches(&self) -> Vec<PatchDef> {
        let def = |name, phase, doc, run| PatchDef {
            name,
            phase,
            doc,
            run,
        };
        vec![
            def(
                "uji_m6s10.patches.one",
                PatchPhase::PreModelSync,
                "Fill row one.",
                one,
            ),
            def(
                "uji_m6s10.patches.flaky",
                PatchPhase::PreModelSync,
                "",
                flaky,
            ),
            def("uji_m6s10.patches.two", PatchPhase::PostModelSync, "", two),
            def(
                "uji_m6s10.patches.mandatory #2",
                PatchPhase::PostModelSync,
                "",
                mandatory,
            ),
        ]
    }
    fn register(&self, r: &mut AppRegistrar<'_>) {
        r.callable(
            "uji_m6s10.install.before_migrate",
            Callable::Install(before_migrate),
        );
    }
}

/// A fake importer: records the call order in the migrate output.
struct FakeSteps {
    out: Output,
    /// A step that fails.
    failed: Option<&'static str>,
    /// A step that panics.
    panicked: Option<&'static str>,
}

impl FakeSteps {
    fn record(&self, ctx: &Ctx, step: &str) -> FrappeResult<()> {
        assert!(ctx.flags.in_migrate, "{step}");
        let sites = &karat_http::ServerPaths::of(ctx).unwrap().sites;
        let lock = std::fs::File::open(sites.join(SITE).join("locks/bench_migrate.lock")).unwrap();
        assert!(lock.try_lock().is_err(), "{step}: lock is not held");
        record_developer_mode(ctx, step);
        self.out
            .line(format!("[{step} in_patch={}]", ctx.flags.in_patch));
        assert!(self.panicked != Some(step), "{step} panicked");
        if self.failed == Some(step) {
            return Err(FrappeError::throw(
                ExcType::ValidationError,
                format!("{step} failed"),
            ));
        }
        Ok(())
    }
}

impl SchemaSteps for FakeSteps {
    fn sync_module_defs<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
        Box::pin(async move {
            self.record(ctx, "sync_module_defs")?;
            Ok(vec!["Uji A".into(), "Uji B".into()])
        })
    }
    fn frappe_before_migrate<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        path: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move { self.record(ctx, path) })
    }
    fn sync_for<'a>(&'a self, ctx: &'a mut Ctx, app: &'a str) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            karat_db::execute(
                &mut ctx.db,
                "update `tabRole` set `modified` = `modified` where `name` = ?",
                &["lihat tabNote".into()],
            )
            .await?;
            self.record(ctx, &format!("sync_for {app}"))
        })
    }
    fn post_schema_updates<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        _: &'a SiteMigration,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            if self.panicked.is_some() {
                write_step(ctx, "post").await?;
            }
            self.record(ctx, "post_schema_updates")?;
            patch_meta_dropped(ctx).await
        })
    }
}

/// Puts back every row and table that the tests in this file change, from any state.
const RESTORE_SQL: [&str; 30] = [
    "delete from `tabFile` where `name` like 'uji-m6s10-%'",
    "rename table if exists `tabCustom Sidebar x` to `tabCustom Sidebar`",
    "rename table if exists `tabDock x` to `tabDock`",
    "rename table if exists `tabPatch Log x` to `tabPatch Log`",
    "drop table if exists `tabUji M6S10 Seq`",
    "drop sequence if exists `uji_m6s10_seq_id_seq`",
    "create sequence if not exists `kt_autoinc_id_seq` start with 1 minvalue 1 maxvalue 9223372036854775806 \
     increment by 1 nocache nocycle",
    "alter sequence `kt_autoinc_id_seq` start with 1",
    "delete from `tabPatch Log` where `patch` like 'uji_m6s10%'",
    "update `tabPatch Log` set `patch` = substr(`patch`, 3) where `patch` like 'x-%'",
    "delete from `tabDefaultValue` where `parent` = 'uji_m6s10'",
    "delete from `tabInstalled Application` where `app_name` = 'uji_m6s10'",
    "delete from `tabReport` where `name` like 'uji-m6s10%'",
    "delete from `tabCustom Role` where `name` like 'uji-m6s10%'",
    "delete from `tabKanban Board` where `name` like 'uji-m6s10%'",
    "delete from `tabPage` where `name` like 'uji-m6s10%'",
    "delete from `tabDesktop Icon` where `label` like 'uji-m6s10%'",
    "delete from `tabWorkspace` where `name` like 'uji-m6s10%'",
    "delete from `tabCustom Sidebar` where `name` like 'uji-m6s10%'",
    "delete from `tabSidebar Item` where `name` like 'uji-m6s10%'",
    "delete from `tabDocType Layout` where `name` like 'uji-m6s10%'",
    "delete from `tabNotification` where `name` like 'uji-m6s10%'",
    "delete from `tabDeleted Document` where `deleted_name` like 'uji-m6s10%'",
    "delete from `tabDocType` where `name` like 'Uji M6S10%'",
    "delete from `tabModule Def` where `name` like 'Uji M6S10%'",
    "update `tabModule Def` set `custom` = 0 where `name` = 'Karat Fixtures V5'",
    "update `tabDocType` set `migration_hash` = substr(`migration_hash`, 2) \
     where `name` = 'KT Simple' and length(`migration_hash`) = 33",
    "update `tabSidebar` set `modified` = '2026-12-11 13:00:00' where `name` = 'KT Sidebar'",
    "update `tabSingles` set `value` = 'Standard' \
     where `doctype` = 'Website Settings' and `field` = 'website_theme' and `value` = 'Uji'",
    "update `tabSingles` set `value` = 'Apps' where `doctype` = 'Desktop Settings' and `field` = 'desktop_page'",
];

/// A snapshot DB owned by one test with its sites directory, dropped at the end of the test.
struct OwnDb {
    root: DbParams,
    db: String,
    dir: PathBuf,
}

impl OwnDb {
    /// `None` if the DB root password is not given.
    fn create(sites: &Path) -> Option<OwnDb> {
        let Ok(password) = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD") else {
            eprintln!("KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
            return None;
        };
        let conf = karat_core::config::site_config(sites, Some(SITE)).unwrap();
        let origin = conf.db_name().unwrap().trim_start_matches("karat_");
        let own = OwnDb {
            db: format!("karat_m6s10_uji_{origin}"),
            dir: std::env::temp_dir().join(format!("karat-m6s10-db-{}", std::process::id())),
            root: DbParams {
                user: "root".into(),
                password: Some(password),
                ..DbParams::server(&conf)
            },
        };
        let secret = karat_core::random::generate_hash(16).unwrap();
        let site = own.dir.join("sites").join(SITE);
        std::fs::create_dir_all(&site).unwrap();
        let common = "common_site_config.json";
        std::fs::copy(sites.join(common), own.dir.join("sites").join(common)).unwrap();
        let config = json!({"db_name": own.db, "db_user": own.db, "db_password": secret});
        std::fs::write(site.join("site_config.json"), config.to_string()).unwrap();
        own.discard();
        let db = &own.db;
        own.sql(
            None,
            &format!(
                "CREATE DATABASE `{db}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
                 CREATE USER '{db}'@'%' IDENTIFIED BY '{secret}';\nGRANT ALL ON `{db}`.* TO '{db}'@'%';\n"
            ),
        );
        let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshot.sql.gz");
        let mut dump = String::new();
        flate2::read::MultiGzDecoder::new(std::fs::File::open(snapshot).unwrap())
            .read_to_string(&mut dump)
            .unwrap();
        own.sql(Some(db), &dump);
        Some(own)
    }

    fn sql(&self, db: Option<&str>, sql: &str) {
        run_sql(&self.root, db, sql).unwrap();
    }

    fn discard(&self) {
        let db = &self.db;
        let sql = format!("DROP DATABASE IF EXISTS `{db}`;\nDROP USER IF EXISTS '{db}'@'%';\n");
        self.sql(None, &sql);
    }
}

impl Drop for OwnDb {
    fn drop(&mut self) {
        self.discard();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// One test holds the site alone. Dropped in field order: connection, its own DB, then the turn.
struct Fixture {
    runner: SiteRunner,
    opts: GlobalOpts,
    out: Output,
    db: Option<OwnDb>,
    _turn: MutexGuard<'static, ()>,
}

fn opts(sites: &Path) -> GlobalOpts {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    GlobalOpts {
        site: Some(SITE.to_owned()),
        sites: sites.to_owned(),
        apps: std::env::var_os("KARAT_APPS").map_or_else(|| root.join("var/apps"), PathBuf::from),
        assets: root.join("var/assets"),
        verbose: false,
        force: false,
    }
}

impl Fixture {
    /// The shared test site.
    async fn start() -> Option<Fixture> {
        Self::start_in(|_| Some(None)).await
    }

    /// A site with the full snapshot that is dropped at the end.
    async fn in_own_db() -> Option<Fixture> {
        Self::start_in(|sites| OwnDb::create(sites).map(Some)).await
    }

    async fn start_in(db: impl FnOnce(&Path) -> Option<Option<OwnDb>>) -> Option<Fixture> {
        static TURN: Mutex<()> = Mutex::const_new(());
        static TEST_APP: TestApp = TestApp;
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from) else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return None;
        };
        let turn = TURN.lock().await;
        if karat_sdk::app::apps().is_empty() {
            karat_cli::app::install(&[&TEST_APP]).unwrap();
        }
        let db = db(&sites)?;
        let opts = opts(&db.as_ref().map_or(sites, |db| db.dir.join("sites")));
        let fixture = Fixture {
            runner: SiteRunner::new(&opts).await.unwrap(),
            opts,
            out: Output::capture(),
            db,
            _turn: turn,
        };
        if fixture.db.is_some() {
            fixture.drop_cache().await;
        }
        fixture.clean_up().await;
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        Some(fixture)
    }

    /// Redis cache under this test's DB name, also from a test that was aborted.
    async fn drop_cache(&self) {
        let site = self.runner.state().sites.get(SITE).await.unwrap();
        site.cache.delete_pattern("*").await.unwrap();
    }

    async fn clean_up(&self) {
        FLAKY.store(0, Ordering::SeqCst);
        MANDATORY.store(0, Ordering::SeqCst);
        MANDATORY_RUNS.store(0, Ordering::SeqCst);
        META_PATCH.lock().unwrap().clear();
        DEVELOPER_MODE.lock().unwrap().clear();
        let _ = std::fs::remove_file(self.file(UNFINISHED));
        self.recover().await;
        self.install(&["frappe", "karat_fixtures"]).await;
    }

    async fn recover(&self) {
        for sql in RESTORE_SQL {
            self.sql(sql).await;
        }
        // Has no effect as long as the next value is already larger.
        let sql = "select coalesce(max(`name`), 0) + 1 as `n` from `tabKT AutoInc`";
        let upcoming = karat_doc::pyval::cstr(&self.sql(sql).await[0]["n"]);
        self.sql(&format!(
            "select setval(`kt_autoinc_id_seq`, {upcoming}, 0) as `n`"
        ))
        .await;
    }

    /// A new process: without a cache of the automation configuration from before a change made through SQL.
    async fn new_process(&mut self) {
        self.runner = SiteRunner::new(&self.opts).await.unwrap();
    }

    async fn sql(&self, sql: &str) -> Vec<karat_db::Row> {
        let sql = sql.to_owned();
        self.runner
            .run(SITE, move |ctx| {
                Box::pin(async move { Ok(karat_db::sql(&mut ctx.db, &sql, &[]).await?) })
            })
            .await
            .unwrap()
    }

    async fn install(&self, apps: &[&str]) {
        let json = serde_json::to_string(apps).unwrap();
        self.sql(&format!(
            "update `tabDefaultValue` set `defvalue` = '{json}' \
             where `parent` = '__global' and `defkey` = 'installed_apps'"
        ))
        .await;
        let site = self.runner.state().sites.get(SITE).await.unwrap();
        karat_db::globals::clear_installed_apps(&site)
            .await
            .unwrap();
    }

    async fn migrate(&self, skip_failing: bool) -> Result<(), MigrateError> {
        self.migrate_with(skip_failing, None).await
    }

    async fn migrate_with(
        &self,
        skip_failing: bool,
        failed: Option<&'static str>,
    ) -> Result<(), MigrateError> {
        let migration = SiteMigration {
            skip_failing,
            skip_search_index: true,
            ..SiteMigration::default()
        };
        let steps = Arc::new(FakeSteps {
            out: self.out.clone(),
            failed,
            panicked: None,
        });
        migration
            .run_with(&self.runner, SITE, steps, self.out.clone())
            .await
    }

    /// The output since the last call, with patch durations normalised.
    fn output(&mut self) -> String {
        let text = std::mem::replace(&mut self.out, Output::capture()).text();
        text.lines()
            .map(|l| {
                if l.starts_with("Success: Done in ") {
                    "Success: Done in <t>s\n".to_owned()
                } else {
                    format!("{l}\n")
                }
            })
            .collect()
    }

    /// `(patch, skipped)` of the test app, in write order.
    async fn patch_log(&self) -> Vec<(String, i64)> {
        self.sql(
            "select `patch`, `skipped` from `tabPatch Log` where `patch` like 'uji_m6s10%' order by `creation`, `skipped` desc",
        )
        .await
        .iter()
        .map(|r| {
            let Some(Value::Int(skipped)) = r.get("skipped") else {
                panic!("skipped: {r:?}")
            };
            (r["patch"].as_str().unwrap().to_owned(), *skipped)
        })
        .collect()
    }

    /// Keys that the test functions wrote and that stay committed.
    async fn written(&self) -> Vec<String> {
        self.sql(
            "select `defkey` from `tabDefaultValue` where `parent` = 'uji_m6s10' order by `defkey`",
        )
        .await
        .iter()
        .map(|r| r["defkey"].as_str().unwrap().to_owned())
        .collect()
    }

    /// A temporary sites directory with the same site, with `key` replaced in the common config and the site config
    /// (which wins if both contain it).
    fn other_sites(&self, key: &str, value: Json) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("karat-m6s10-{key}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(SITE)).unwrap();
        for file in [
            "common_site_config.json",
            "karat.localhost/site_config.json",
        ] {
            let content = std::fs::read(self.opts.sites.join(file)).unwrap();
            let mut config: Json = serde_json::from_slice(&content).unwrap();
            config[key] = value.clone();
            std::fs::write(dir.join(file), config.to_string()).unwrap();
        }
        dir
    }

    fn file(&self, name: &str) -> PathBuf {
        self.opts.sites.join(SITE).join(name)
    }

    async fn status(&self) -> MigrationState {
        self.runner
            .run(SITE, |ctx| {
                Box::pin(async move { Ok(migration_status(ctx).await) })
            })
            .await
            .unwrap()
    }

    /// [`patch_meta_dropped`] in a new `Ctx` of the same process, after the migrate.
    async fn fresh_meta(&self) {
        assert!(!META_PATCH.lock().unwrap().is_empty());
        self.runner
            .run(SITE, |ctx| Box::pin(patch_meta_dropped(ctx)))
            .await
            .unwrap();
    }

    async fn done(self) {
        self.clean_up().await;
        if self.db.is_some() {
            self.drop_cache().await;
        }
        let _ = std::fs::remove_file(self.file("touched_tables.json"));
    }
}

fn db_name(fixture: &Fixture) -> String {
    karat_core::config::site_config(&fixture.opts.sites, Some(SITE))
        .unwrap()
        .db_name()
        .unwrap()
        .to_owned()
}

/// Order of the steps, messages, Patch Log, and `touched_tables.json`; the second migrate runs no patch at all, not
/// even those listed in `never_skip_patches`.
#[tokio::test(flavor = "multi_thread")]
async fn full_order_then_idempotent() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let db = db_name(&fixture);
    fixture.migrate(false).await.unwrap();
    let run = |patch: &str, doc: &str| {
        format!("Executing {patch} in {SITE} ({db}){doc}\nSuccess: Done in <t>s\n")
    };
    let head = "[sync_module_defs in_patch=false]\n\
         Registered new modules: Uji A and Uji B\n\
         [frappe.core.doctype.patch_log.patch_log.before_migrate in_patch=false]\n";
    let sync = "[sync_for frappe in_patch=true]\n\
         [sync_for karat_fixtures in_patch=true]\n\
         [sync_for uji_m6s10 in_patch=true]\n";
    let tail = "[post_schema_updates in_patch=false]\n\n";
    let want = [
        head.to_owned(),
        run("uji_m6s10.patches.one", "\n\tFill row one."),
        run("uji_m6s10.patches.flaky", ""),
        sync.to_owned(),
        run("uji_m6s10.patches.two", ""),
        run("uji_m6s10.patches.mandatory #2", ""),
        tail.to_owned(),
    ]
    .concat();
    assert_eq!(fixture.output(), want);
    let log = [
        ("uji_m6s10.patches.one".to_owned(), 0),
        ("uji_m6s10.patches.flaky".to_owned(), 0),
        ("uji_m6s10.patches.two".to_owned(), 0),
        ("uji_m6s10.patches.mandatory #2".to_owned(), 0),
    ];
    assert_eq!(fixture.patch_log().await, log);
    assert_eq!(
        fixture.written().await,
        ["before_migrate", "flaky", "mandatory", "one", "two"]
    );
    // A row of the runner has the same shape as a row of bench in the snapshot.
    let shape: HashSet<String> = fixture
        .sql("select * from `tabPatch Log`")
        .await
        .into_iter()
        .map(|mut row| {
            row.retain(|k, _| !["name", "creation", "modified", "patch"].contains(&k.as_str()));
            format!("{row:?}")
        })
        .collect();
    assert_eq!(shape.len(), 1, "{shape:?}");
    // `in_patch` is on during a patch, not during a hook.
    let flags = fixture
        .sql("select `defkey` from `tabDefaultValue` where `parent` = 'uji_m6s10' and `defvalue` = '0'")
        .await;
    assert_eq!(flags.len(), 1, "{flags:?}");

    assert!(!fixture.file(UNFINISHED).exists());
    let touched = std::fs::read_to_string(fixture.file("touched_tables.json")).unwrap();
    let names: Vec<String> = serde_json::from_str(&touched).unwrap();
    for name in [
        "tabDefaultValue",
        "tabNote",
        "tabPatch",
        "tabPatch Log",
        "tabRole",
    ] {
        assert!(names.iter().any(|n| n == name), "{name}: {touched}");
    }
    assert!(!names.iter().any(|n| n == "tabInstalled Application"));

    fixture.migrate(false).await.unwrap_err(); // `before_migrate` writes the same key: 1062.
    fixture.output();
    fixture
        .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
        .await;
    fixture.migrate(false).await.unwrap();
    assert_eq!(fixture.output(), [head, sync, tail].concat());
    assert_eq!(fixture.patch_log().await, log);
    assert_eq!(MANDATORY_RUNS.load(Ordering::SeqCst), 1);
    fixture.done().await;
}

/// Without `--skip-failing`: the writes of the patch are rolled back, there is no Patch Log, the next steps do not run,
/// `tearDown` still runs, and the original error reaches the caller.
#[tokio::test(flavor = "multi_thread")]
async fn failed_patch_stops_migrate() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    for (mode, message) in [(1, "flaky failed"), (2, "panic: flaky panicked")] {
        fixture.clean_up().await;
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        FLAKY.store(mode, Ordering::SeqCst);
        let _ = std::fs::remove_file(fixture.file("touched_tables.json"));
        let err = fixture.migrate(false).await.unwrap_err();
        assert!(
            matches!(&err, MigrateError::Frappe(e) if e.to_string().contains(message)),
            "{err}"
        );
        let out = fixture.output();
        assert!(!out.contains("sync_for"), "{out}");
        assert!(!out.contains("Failed to execute patch"), "{out}");
        assert!(out.ends_with("\n\n"), "tearDown: {out}");
        fixture.fresh_meta().await;
        assert_eq!(
            fixture.patch_log().await,
            [("uji_m6s10.patches.one".to_owned(), 0)]
        );
        assert_eq!(fixture.written().await, ["before_migrate", "one"]);
        assert!(fixture.file("touched_tables.json").exists());
        assert!(fixture.file(UNFINISHED).exists());
    }
    fixture.done().await;
}

/// `--skip-failing`: a failing patch is recorded with `skipped` = 1 and its error, the rest runs, and the next migrate
/// tries it again.
#[tokio::test(flavor = "multi_thread")]
async fn failed_patch_skipped_then_retried() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    FLAKY.store(1, Ordering::SeqCst);
    fixture.migrate(true).await.unwrap();
    fixture.fresh_meta().await;
    let out = fixture.output();
    assert!(
        out.contains(
            "\nFailed to execute patch\nfrappe.exceptions.ValidationError: flaky failed\n\n[sync_for frappe"
        ),
        "{out}"
    );
    assert_eq!(
        fixture.patch_log().await,
        [
            ("uji_m6s10.patches.one".to_owned(), 0),
            ("uji_m6s10.patches.flaky".to_owned(), 1),
            ("uji_m6s10.patches.two".to_owned(), 0),
            ("uji_m6s10.patches.mandatory #2".to_owned(), 0),
        ]
    );
    let rows = fixture
        .sql("select `traceback`, `owner` from `tabPatch Log` where `patch` = 'uji_m6s10.patches.flaky'")
        .await;
    assert_eq!(
        rows[0]["traceback"].as_str(),
        Some("frappe.exceptions.ValidationError: flaky failed")
    );
    assert_eq!(rows[0]["owner"].as_str(), Some("Administrator"));
    assert!(!fixture.written().await.contains(&"flaky".to_owned()));
    let state = fixture.status().await;
    assert!(
        state.lag.contains(&Lag::PendingPatches {
            app: APP.into(),
            count: 1,
            first: "uji_m6s10.patches.flaky".into()
        }),
        "a skipped patch stays behind: {state:?}"
    );

    FLAKY.store(0, Ordering::SeqCst);
    fixture
        .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
        .await;
    fixture.migrate(false).await.unwrap();
    let out = fixture.output();
    assert_eq!(out.matches("Executing ").count(), 1, "{out}");
    let log = fixture.patch_log().await;
    assert_eq!(
        log.iter().filter(|(p, _)| p.ends_with("flaky")).count(),
        2,
        "{log:?}"
    );
    fixture.done().await;
}

/// A patch that stops inside a nested save, because of a panic or an ordinary error, is skipped too: its Patch Log and
/// the next patches get all save levels.
#[tokio::test(flavor = "multi_thread")]
async fn panicking_patch_skipped() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    for (mode, message) in NESTED {
        fixture.clean_up().await;
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        FLAKY.store(mode, Ordering::SeqCst);
        fixture.migrate(true).await.unwrap();
        let out = fixture.output();
        let failed = out.split("\nFailed to execute patch\n").nth(1);
        let text = failed.and_then(|s| s.lines().next()).unwrap_or_default();
        assert!(text.contains(message), "{out}");
        let log = fixture.patch_log().await;
        let item_name: Vec<_> = log
            .iter()
            .map(|(p, s)| (p.trim_start_matches("uji_m6s10.patches."), *s))
            .collect();
        assert_eq!(
            item_name,
            [("one", 0), ("flaky", 1), ("two", 0), ("mandatory #2", 0)],
            "{message}"
        );
        let remaining = fixture
            .sql("select `name` from `tabFile` where `name` like 'uji-m6s10-%'")
            .await;
        assert!(remaining.is_empty(), "{message}");
    }
    fixture.done().await;
}

/// The count of save levels returns to its value from before the patch, not to zero.
#[tokio::test(flavor = "multi_thread")]
async fn save_depth_returns_to_value_before_patch() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    for (mode, message) in [(0, "")].into_iter().chain(NESTED) {
        for initial in [0, 2] {
            fixture.clean_up().await;
            FLAKY.store(mode, Ordering::SeqCst);
            let out = fixture.out.clone();
            let (error, ending) = fixture
                .runner
                .run(SITE, move |ctx| {
                    Box::pin(async move {
                        for _ in 0..initial {
                            ctx.enter_nested().unwrap();
                        }
                        let apps = [AppPatches {
                            app: APP.into(),
                            patches: vec![Patch {
                                line: "uji_m6s10.patches.flaky".into(),
                                phase: PatchPhase::PreModelSync,
                                doc: "",
                                run: Some(flaky),
                            }],
                        }];
                        let opts = RunAll {
                            phase: PatchPhase::PreModelSync,
                            skip_failing: false,
                            never_skip: &HashSet::new(),
                            out: &out,
                        };
                        let error = run_all(ctx, &apps, opts).await.err();
                        let error = error.map(|e| e.to_string()).unwrap_or_default();
                        Ok((error, ctx.nested_depth()))
                    })
                })
                .await
                .unwrap();
            assert!(error.contains(message), "{error}");
            assert_eq!(error.is_empty(), mode == 0, "{error}");
            assert_eq!(ending, initial, "mode {mode}");
        }
    }
    fixture.done().await;
}

/// A patch in `never_skip_patches` stops the migrate even with `--skip-failing`, without a Patch Log; the patches
/// before it stay recorded.
#[tokio::test(flavor = "multi_thread")]
async fn never_skip_patches_stops_migrate() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    MANDATORY.store(1, Ordering::SeqCst);
    let err = fixture.migrate(true).await.unwrap_err();
    assert!(err.to_string().contains("mandatory failed"), "{err}");
    let out = fixture.output();
    assert!(
        out.contains(
            "\nuji_m6s10.patches.mandatory #2: failed: patch cannot be skipped: STOPPED\n\n"
        ),
        "{out}"
    );
    assert!(!out.contains("post_schema_updates"), "{out}");
    let log = fixture.patch_log().await;
    assert!(!log.iter().any(|(p, _)| p.contains("mandatory")), "{log:?}");
    assert_eq!(log.len(), 3, "{log:?}");
    fixture.done().await;
}

/// An error after the patches does not undo the finished patches (each patch is committed on its own).
#[tokio::test(flavor = "multi_thread")]
async fn error_after_patch_does_not_undo_patch() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let err = fixture
        .migrate_with(false, Some("post_schema_updates"))
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("post_schema_updates failed"),
        "{err}"
    );
    assert_eq!(fixture.patch_log().await.len(), 4);
    assert!(fixture.output().ends_with("\n\n"));
    assert!(fixture.status().await.lag.contains(&Lag::Unfinished));
    fixture.done().await;
}

/// What cannot be migrated is rejected before the lock, cache, hooks, or any write: a Python patch (S-CLI-02), an
/// unknown app (S-CLI-03), a stale standard document whose type has no importer yet, an orphaned document that cannot
/// be deleted, a side document of migrate that cannot be saved (S-DOC-12, S-DOC-08), and a Website Theme made on the
/// site (S-CLI-05).
#[tokio::test(flavor = "multi_thread")]
async fn rejected_before_touching_site() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let lock = fixture.file("locks/bench_migrate.lock");
    let _ = std::fs::remove_file(&lock);
    std::fs::write(fixture.file("touched_tables.json"), "lama").unwrap();

    let first = "frappe.patches.v16_0.unsubscribe_placeholder_emails";
    fixture
        .sql(&format!(
            "update `tabPatch Log` set `patch` = 'x-{first}' where `patch` = '{first}'"
        ))
        .await;
    let outcome = fixture.migrate(true).await;
    fixture.recover().await;
    let err = outcome.unwrap_err();
    assert!(
        matches!(&err, MigrateError::PythonPatches { app, count: 1, first: f } if app == "frappe" && f == first),
        "{err}"
    );

    fixture
        .install(&["frappe", "karat_fixtures", APP, "lms"])
        .await;
    let err = fixture.migrate(true).await.unwrap_err();
    assert!(
        matches!(&err, MigrateError::MissingApps(apps) if apps == &["lms"]),
        "{err}"
    );
    fixture.install(&[]).await;
    let err = fixture.migrate(true).await.unwrap_err();
    assert!(matches!(err, MigrateError::NoInstalledApps), "{err}");

    fixture.install(&["frappe", "karat_fixtures", APP]).await;
    for (broken, message) in REJECTED {
        for sql in *broken {
            fixture.sql(sql).await;
        }
        fixture.new_process().await;
        let outcome = fixture.migrate(true).await;
        fixture.recover().await;
        let err = outcome.expect_err(message);
        assert!(
            matches!(&err, MigrateError::Frappe(e) if e.exc == ExcType::NotImplementedError && e.message.contains(message)),
            "{message}: {err}"
        );
    }
    fixture.new_process().await;
    let err = SiteMigration::default()
        .run(&fixture.runner, "tidak-ada.localhost")
        .await
        .unwrap_err();
    assert_eq!(CliError::from(err).exit_code(), 2);

    assert_eq!(fixture.output(), "");
    assert!(fixture.written().await.is_empty());
    assert!(!lock.exists());
    assert!(!fixture.file(UNFINISHED).exists());
    let touched = std::fs::read_to_string(fixture.file("touched_tables.json")).unwrap();
    assert_eq!(touched, "lama");
    fixture.done().await;
}

/// KT Simple is imported again.
const KT_SIMPLE_STALE: &str = "update `tabDocType` set `migration_hash` = concat('x', `migration_hash`) where `name` = 'KT Simple'";
const ORPHAN_REPORT: &str = "insert into `tabReport` (`name`, `report_name`, `ref_doctype`, `is_standard`, `module`, `report_type`) \
     values ('uji-m6s10-report', 'uji-m6s10-report', 'KT Simple', 'Yes', 'Karat Fixtures', 'Script Report')";

/// Deleted together with its report (`report.py:on_trash`).
const REPORT_ROLE: &str =
    "insert into `tabCustom Role` (`name`, `report`) values ('uji-m6s10', 'uji-m6s10-report')";

const ORPHAN_BOARD: &str = "insert into `tabKanban Board` (`name`, `kanban_board_name`, `reference_doctype`, `is_standard`) \
     values ('uji-m6s10', 'uji-m6s10', 'KT Simple', 'Yes')";

const ORPHAN_WORKSPACE: &str = "insert into `tabWorkspace` (`name`, `label`, `title`, `module`, `type`, `public`, `standard`) \
     values ('uji-m6s10-halaman', 'uji-m6s10-halaman', 'uji-m6s10-halaman', 'Karat Fixtures', 'Workspace', 1, 1)";
/// The Desk home page `Desktop Icons`: deleting a Workspace also deletes the Desktop Icon with the same name.
const ICON_MODE: &str = "update `tabSingles` set `value` = 'Desktop Icons' \
     where `doctype` = 'Desktop Settings' and `field` = 'desktop_page'";
/// A frappe Desktop Icon newer than its file, so that migrate does not have to import it in that mode.
const FRAPPE_ICON: &str = "insert into `tabDesktop Icon` (`name`, `label`, `modified`, `standard`, `icon_type`, `app`) \
     select `n`, concat('uji-m6s10-', `n`), '2099-01-01', 0, 'App', 'frappe' from (select 'Automation' as `n` \
     union all select 'Build' union all select 'Data' union all select 'Email' union all select 'Framework' \
     union all select 'Integrations' union all select 'Printing' union all select 'System' union all select 'Users' \
     union all select 'Website') as `x`";
/// A sidebar arranged by a user.
const USER_LAYOUT: &str =
    "insert into `tabCustom Sidebar` (`name`, `user`) values ('uji-m6s10', 'Administrator')";

/// `(change to the snapshot site, part of the D-4 message)`. Every state is undone by [`Fixture::recover`].
const REJECTED: &[(&[&str], &str)] = &[
    (
        &["update `tabSidebar` set `modified` = '2020-01-01' where `name` = 'KT Sidebar'"],
        "importing Sidebar",
    ),
    (&["rename table `tabDock` to `tabDock x`"], "importing Dock"),
    (
        &[
            "update `tabSingles` set `value` = 'Uji' where `doctype` = 'Website Settings' and `field` = 'website_theme'",
        ],
        "(S-CLI-05)",
    ),
    // An orphan whose delete is not ported yet.
    (
        &[
            "insert into `tabPage` (`name`, `page_name`, `module`, `standard`) \
           values ('uji-m6s10', 'uji-m6s10', 'Karat Fixtures', 'Yes')",
        ],
        "Page whose app file no longer exists: uji-m6s10 (Karat M1: deleting Page (Python controller)). \
         Delete the document in Frappe before moving to Karat, or put its file back in the app",
    ),
    (
        &[
            "insert into `tabDesktop Icon` (`name`, `label`, `standard`, `icon_type`, `app`) \
           values ('uji-m6s10-ikon', 'uji-m6s10-ikon', 1, 'Link', 'frappe')",
        ],
        "Desktop Icon whose app file no longer exists: uji-m6s10-ikon (",
    ),
    (
        &[
            "insert into `tabDesktop Icon` (`name`, `label`, `standard`, `icon_type`, `app`) values \
           ('System', 'uji-m6s10-ada', 0, 'App', 'frappe'), ('uji-m6s10-lama', 'uji-m6s10-lama', 0, 'App', 'frappe')",
        ],
        "Desktop Icon whose app file no longer exists: uji-m6s10-lama (",
    ),
    // Only pages that are still referenced are named.
    (
        &[
            ORPHAN_WORKSPACE,
            "insert into `tabWorkspace` (`name`, `label`, `title`, `module`, `type`, `public`, `standard`) \
           values ('uji-m6s10-bebas', 'uji-m6s10-bebas', 'uji-m6s10-bebas', 'Karat Fixtures', 'Workspace', 1, 1)",
            ICON_MODE,
            FRAPPE_ICON,
            "insert into `tabDesktop Icon` (`name`, `label`, `standard`, `icon_type`, `app`) \
           values ('uji-m6s10-halaman', 'uji-m6s10-halaman', 0, 'Link', 'frappe')",
        ],
        "Workspace whose app file no longer exists: uji-m6s10-halaman \
         (Karat M1: still referenced by Desktop Icon uji-m6s10-halaman). Delete",
    ),
    // Documents that are written along with it.
    (
        &["update `tabModule Def` set `custom` = 1 where `name` = 'Karat Fixtures V5'"],
        "rename_conflicting_custom_module Karat Fixtures V5",
    ),
    (
        &[
            KT_SIMPLE_STALE,
            "insert into `tabDocType Layout` (`name`, `document_type`) values ('uji-m6s10', 'KT Simple')",
        ],
        "importing DocType KT Simple that has DocType Layout uji-m6s10",
    ),
    (
        &[
            "insert into `tabNotification` (`name`, `enabled`, `event`, `document_type`) \
           values ('uji-m6s10', 1, 'Save', 'Navbar Settings')",
        ],
        "saving Navbar Settings with an active Notification",
    ),
    (
        &[
            "insert into `tabNotification` (`name`, `enabled`, `event`, `document_type`) \
           values ('uji-m6s10', 1, 'Save', 'Installed Applications')",
        ],
        "saving Installed Applications with an active Notification",
    ),
];

/// [`preflight::check`] in a new process; `None` = the site is accepted.
async fn preflight_result(opts: &GlobalOpts) -> Option<String> {
    SiteRunner::new(opts)
        .await
        .unwrap()
        .run(SITE, |ctx| {
            Box::pin(async move {
                let paths = karat_http::ServerPaths::of(ctx).unwrap();
                let outcome = preflight::check(ctx, &paths.apps, false).await;
                assert!(!ctx.flags.in_migrate && !ctx.flags.in_patch);
                Ok(outcome.err().map(|e| e.to_string()))
            })
        })
        .await
        .unwrap()
}

/// The full snapshot passes, even though Workspace Flow files (without `modified`) are always imported again. What does
/// not stop upstream and is already ported passes too: an orphaned DocType, Report, Kanban Board, and public Workspace
/// (one that is referenced only by an app sidebar or by an icon in `Apps` mode, or that has the same name as a Page in
/// a sidebar arranged by a user), a stale DocType, a single App icon without a file, and a Notification that is silent
/// during patches. A referencing table that the schema sync has just created does not stop it either.
#[tokio::test(flavor = "multi_thread")]
async fn preflight_accepts_migratable_site() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    fixture.install(&["frappe", "karat_fixtures"]).await;
    let intact = preflight_result(&fixture.opts).await;
    fixture.install(&["frappe", "karat_fixtures", APP]).await;
    let with_patch = preflight_result(&fixture.opts).await;
    for sql in [
        KT_SIMPLE_STALE,
        ORPHAN_REPORT,
        REPORT_ROLE,
        ORPHAN_BOARD,
        ORPHAN_WORKSPACE,
        USER_LAYOUT,
        "insert into `tabSidebar Item` (`name`, `parent`, `parenttype`, `parentfield`, `item_type`, `link_to`) values \
         ('uji-m6s10-a', 'KT Sidebar', 'Sidebar', 'items', 'Workspace', 'uji-m6s10-halaman'), \
         ('uji-m6s10-b', 'uji-m6s10', 'Custom Sidebar', 'sidebar_items', 'Page', 'uji-m6s10-halaman')",
        "insert into `tabDocType` (`name`, `module`, `custom`) values ('Uji M6S10 Yatim', 'Karat Fixtures', 0)",
        "insert into `tabDesktop Icon` (`name`, `label`, `standard`, `icon_type`, `app`) values \
         ('uji-m6s10-ikon', 'uji-m6s10-ikon', 0, 'App', 'frappe'), \
         ('uji-m6s10-halaman', 'uji-m6s10-halaman', 0, 'Link', 'frappe')",
        "insert into `tabNotification` (`name`, `enabled`, `event`, `document_type`) \
         values ('uji-m6s10', 1, 'New', 'Patch Log')",
    ] {
        fixture.sql(sql).await;
    }
    let changed = preflight_result(&fixture.opts).await;
    fixture
        .sql("rename table `tabCustom Sidebar` to `tabCustom Sidebar x`")
        .await;
    let without_table = preflight_result(&fixture.opts).await;
    fixture.done().await;
    assert_eq!(
        [intact, with_patch, changed, without_table],
        [None, None, None, None]
    );
}

fn do_copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for dir_entry in std::fs::read_dir(from).unwrap() {
        let dir_entry = dir_entry.unwrap();
        let to = to.join(dir_entry.file_name());
        if dir_entry.path().is_dir() {
            do_copy(&dir_entry.path(), &to);
        } else {
            std::fs::copy(dir_entry.path(), to).unwrap();
        }
    }
}

/// A temporary `--apps` root with a copy of `karat_fixtures`; `frappe` is embedded.
struct OtherApps(PathBuf);

impl OtherApps {
    fn new(opts: &GlobalOpts) -> OtherApps {
        let root = std::env::temp_dir().join(format!("karat-m6s10-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        do_copy(
            &opts.apps.join("karat_fixtures"),
            &root.join("karat_fixtures"),
        );
        OtherApps(root)
    }

    /// Writes a file in the module `Karat Fixtures`.
    fn write_step(&self, rel: &str, content: &Json) {
        let path = self.module().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content.to_string()).unwrap();
    }

    fn module(&self) -> PathBuf {
        self.0.join("karat_fixtures/karat_fixtures/karat_fixtures")
    }
}

impl Drop for OtherApps {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The content of an app file determines which documents are written along with it: a Domain and Property Setter that
/// cannot be saved yet, a private Workspace, and the Custom Sidebar layer of the owner of a private Workspace fixture.
#[tokio::test(flavor = "multi_thread")]
async fn app_files_checked_before_migrate() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    let page = |public: i64| {
        json!({
            "doctype": "Workspace", "name": "Uji M6S10", "label": "Uji M6S10", "title": "Uji M6S10",
            "module": "Karat Fixtures", "public": public, "content": "[]",
        })
    };
    let private = |kind: &str| {
        let mut page = page(0);
        page["for_user"] = json!("Administrator");
        page["type"] = json!(kind);
        json!([page])
    };
    let custom = |sync: i64| {
        json!({
            "doctype": "KT Simple", "sync_on_migrate": sync, "custom_fields": [],
            "property_setters": [{"doctype": "Property Setter", "name": "uji-m6s10", "doc_type": "KT Simple"}],
        })
    };
    let simple = "karat_fixtures/karat_fixtures/karat_fixtures/doctype/kt_simple/kt_simple.json";
    let simple = std::fs::read(fixture.opts.apps.join(simple)).unwrap();
    let mut simple: Json = serde_json::from_slice(&simple).unwrap();
    simple["restrict_to_domain"] = json!("Uji M6S10 Domain");
    fixture.sql(
        "insert into `tabNotification` (`name`, `enabled`, `event`, `document_type`) \
         values ('uji-m6s10', 1, 'New', 'Property Setter'), ('uji-m6s10-b', 1, 'New', 'Custom Sidebar')",
    )
    .await;
    let mut outcome = Vec::new();
    for (rel, content) in [
        ("workspace/uji/uji.json", page(1)),
        ("workspace/uji/uji.json", page(0)),
        ("custom/kt_simple.json", custom(0)),
        ("custom/kt_simple.json", custom(1)),
        ("doctype/kt_simple/kt_simple.json", simple),
        ("../fixtures/workspace.json", private("Workspace")),
        ("../fixtures/workspace.json", private("Link")),
    ] {
        let apps = OtherApps::new(&fixture.opts);
        apps.write_step(rel, &content);
        let opts = GlobalOpts {
            apps: apps.0.clone(),
            ..opts(&fixture.opts.sites)
        };
        outcome.push(preflight_result(&opts).await);
    }
    fixture.done().await;
    for (outcome, message) in outcome.iter().zip([
        None,
        Some("importing a private Workspace from an app file"),
        None,
        Some("saving Property Setter with an active Notification"),
        Some("saving Domain (Python controller)"),
        Some("saving Custom Sidebar with an active Notification"),
        None,
    ]) {
        match (outcome, message) {
            (None, None) => {}
            (Some(e), Some(message)) => assert!(e.contains(message), "{e}"),
            diff => panic!("{diff:?}"),
        }
    }
}

/// `run_single` turns `developer_mode` off from the first patch until the migrate is done, only in that migrate
/// process; without patches its value stays. The preflight uses the same value.
#[tokio::test(flavor = "multi_thread")]
async fn developer_mode_off_from_first_patch() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let dir = fixture.other_sites("developer_mode", json!(1));
    let runner = SiteRunner::new(&opts(&dir)).await.unwrap();
    let mut observed = Vec::new();
    for _ in 0..2 {
        DEVELOPER_MODE.lock().unwrap().clear();
        let steps = Arc::new(FakeSteps {
            out: fixture.out.clone(),
            failed: None,
            panicked: None,
        });
        let outcome = SiteMigration::default()
            .run_with(&runner, SITE, steps, fixture.out.clone())
            .await;
        fixture.output();
        fixture
            .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
            .await;
        outcome.unwrap();
        observed.push(DEVELOPER_MODE.lock().unwrap().clone());
    }
    let outside_patch = runner
        .run(SITE, |ctx| {
            Box::pin(async move { Ok(ctx.site.config.truthy("developer_mode")) })
        })
        .await
        .unwrap();

    // An orphaned report whose folder still exists can only be deleted if a patch has turned `developer_mode` off.
    let apps = OtherApps::new(&fixture.opts);
    apps.write_step("report/uji_m6s10_report/uji_m6s10_report.js", &Json::Null);
    let opts = GlobalOpts {
        apps: apps.0.clone(),
        ..opts(&dir)
    };
    fixture.sql(ORPHAN_REPORT).await;
    let without_patch = preflight_result(&opts).await;
    fixture
        .sql("delete from `tabPatch Log` where `patch` like 'uji_m6s10%'")
        .await;
    let with_patch = preflight_result(&opts).await;
    std::fs::remove_dir_all(&dir).unwrap();
    fixture.done().await;

    let second = observed.pop().unwrap();
    assert!(second.iter().all(|(_, enabled)| *enabled), "{second:?}");
    let first = observed.pop().unwrap();
    let enabled: Vec<&str> = first
        .iter()
        .filter(|(_, enabled)| *enabled)
        .map(|(step, _)| step.as_str())
        .collect();
    assert_eq!(
        enabled,
        [
            "sync_module_defs",
            "frappe.core.doctype.patch_log.patch_log.before_migrate",
            "before_migrate"
        ],
        "{first:?}"
    );
    assert!(first.iter().any(|(step, _)| step == "one"));
    assert_eq!(first.last().unwrap().0, "post_schema_updates");
    assert!(outside_patch);
    let message = without_patch.unwrap();
    assert!(
        message.contains("deleting a standard Report (developer_mode)"),
        "{message}"
    );
    assert_eq!(with_patch, None);
}

/// `filelock("bench_migrate", timeout=1)`: rejected while another process holds it, recorded in the Error Log, and
/// released after the migrate.
#[tokio::test(flavor = "multi_thread")]
async fn lock_bench_migrate() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    fixture.migrate(false).await.unwrap();
    fixture.output();
    let path = fixture.file("locks/bench_migrate.lock");
    let held = std::fs::File::open(&path).unwrap();
    held.try_lock().expect("lock is free after migrate");
    let title = format!(
        "Filelock: Failed to aquire {}",
        std::path::absolute(&path).unwrap().display()
    );
    let count = format!("select count(*) as `n` from `tabError Log` where `method` = '{title}'");
    let before = fixture.sql(&count).await[0]["n"].clone();
    let err = fixture.migrate(false).await.unwrap_err();
    drop(held);
    assert!(lock_timed_out(&err), "{err}");
    assert_eq!(CliError::from(err).exit_code(), 1);
    assert_eq!(fixture.output(), "");
    assert!(!fixture.file(UNFINISHED).exists());
    let after = fixture.sql(&count).await[0]["n"].clone();
    assert!(
        matches!((&before, &after), (Value::Int(a), Value::Int(b)) if *b == a + 1),
        "{before:?} {after:?}"
    );
    fixture
        .sql(&format!(
            "delete from `tabError Log` where `method` = '{title}'"
        ))
        .await;
    fixture.done().await;
}

/// `bench_migrate` is not obtained within its time limit.
fn lock_timed_out(e: &MigrateError) -> bool {
    matches!(
        e,
        MigrateError::Cli(CliError::Config(ConfigError::LockTimeout { lock_name, .. })) if lock_name == "bench_migrate"
    )
}

/// What was checked before the lock was obtained may be stale: an app that another command removed in the meantime is
/// not migrated. The lock's time limit of 1 second also covers the commit of that other command, so a round that runs
/// out of time on a busy server is repeated.
#[tokio::test(flavor = "multi_thread")]
async fn app_uninstalled_while_waiting_for_lock() {
    const ROUNDS: usize = 5;
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    fixture.migrate(false).await.unwrap();
    fixture.clean_up().await;
    let path = std::fs::canonicalize(fixture.file("locks/bench_migrate.lock")).unwrap();
    let mut round = 1;
    loop {
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        fixture.output();
        match uninstall_app_while_waiting(&fixture, &path).await {
            Ok(()) => break,
            Err(e) if lock_timed_out(&e) => {
                assert!(
                    round < ROUNDS,
                    "the commit of another command exceeded the 1 second lock timeout in {ROUNDS} rounds: the server is too busy"
                );
                round += 1;
            }
            Err(e) => panic!("{e}"),
        }
    }
    let output = fixture.output();
    assert!(output.contains("[sync_for karat_fixtures "), "{output}");
    assert!(!output.contains(APP), "{output}");
    assert!(fixture.written().await.is_empty());
    if round > 1 {
        let sql = "delete from `tabError Log` where `method` like 'Filelock: Failed to aquire %bench_migrate.lock'";
        fixture.sql(sql).await;
    }
    fixture.done().await;
}

/// One migrate that waits for the lock `path` while another command removes [`APP`] and then releases the lock.
async fn uninstall_app_while_waiting(fixture: &Fixture, path: &Path) -> Result<(), MigrateError> {
    let held = std::fs::File::open(path).unwrap();
    held.try_lock().unwrap();
    // Lock files that this process has open: `held`, then the migrate that starts waiting.
    let opened = || {
        let fds = std::fs::read_dir("/proc/self/fd").unwrap().flatten();
        fds.filter(|fd| std::fs::read_link(fd.path()).is_ok_and(|p| p == path))
            .count()
    };
    assert_eq!(opened(), 1);
    let site = fixture.runner.state().sites.get(SITE).await.unwrap();
    let mut another = karat_db::detached::pool(&site).begin().await.unwrap();
    let detached_step = async {
        while opened() < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        // Without an announcement, like a bus message that has not arrived yet.
        let sql = "update `tabDefaultValue` set `defvalue` = '[\"frappe\", \"karat_fixtures\"]' \
                   where `parent` = '__global' and `defkey` = 'installed_apps'";
        karat_db::execute_conn(&mut another, sql, &[])
            .await
            .unwrap();
        another.commit().await.unwrap();
        drop(held);
    };
    let both = async { tokio::join!(fixture.migrate(false), detached_step) };
    let (outcome, ()) = tokio::time::timeout(std::time::Duration::from_secs(60), both)
        .await
        .unwrap();
    outcome
}

/// `required_services_running`: a dead cache Redis stops the migrate with the upstream message.
#[tokio::test(flavor = "multi_thread")]
async fn redis_down_stops_migrate() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let dir = fixture.other_sites("redis_cache", json!("redis://127.0.0.1:1"));
    let runner = SiteRunner::new(&opts(&dir)).await.unwrap();
    let steps = Arc::new(FakeSteps {
        out: fixture.out.clone(),
        failed: None,
        panicked: None,
    });
    let err = SiteMigration::default()
        .run_with(&runner, SITE, steps, fixture.out.clone())
        .await
        .unwrap_err();
    assert!(matches!(err, MigrateError::ServicesDown), "{err}");
    let out = fixture.output();
    assert!(
        out.starts_with(
            "Service redis_cache is not running.\n\nCannot run bench migrate without the services running.\n"
        ),
        "{out}"
    );
    assert!(!dir.join(SITE).join("locks").exists());
    std::fs::remove_dir_all(&dir).unwrap();
    fixture.done().await;
}

/// The queue Redis may be down during migrate (`background_jobs.py:enqueue`): the index job runs in place, and an index
/// made by Frappe that cannot be rebuilt (S-CLI-04) does not make the migrate fail.
#[tokio::test(flavor = "multi_thread")]
async fn queue_redis_down_does_not_fail_migrate() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let dir = fixture.other_sites("redis_queue", json!("redis://127.0.0.1:1"));
    for index in [false, true] {
        fixture.clean_up().await;
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        if index {
            std::fs::create_dir_all(dir.join(SITE).join("indexes/web_routes")).unwrap();
        }
        let runner = SiteRunner::new(&opts(&dir)).await.unwrap();
        let steps = Arc::new(FakeSteps {
            out: fixture.out.clone(),
            failed: None,
            panicked: None,
        });
        SiteMigration::default()
            .run_with(&runner, SITE, steps, fixture.out.clone())
            .await
            .unwrap();
        let out = fixture.output();
        let (_, tail) = out
            .split_once("\nQueued rebuilding of search index for karat.localhost\n")
            .unwrap();
        assert_eq!(tail.contains("(S-CLI-04)"), index, "{out}");
        assert_eq!(tail.is_empty(), !index, "{out}");
        assert!(dir.join(SITE).join("touched_tables.json").exists());
    }
    std::fs::remove_dir_all(&dir).unwrap();
    fixture.done().await;
}

/// A panic in any stage (importer, app hook) becomes an ordinary error: the stage is rolled back and `tearDown` runs.
#[tokio::test(flavor = "multi_thread")]
async fn panic_outside_patch_runs_tear_down() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    for (step, written) in [
        (
            "frappe.core.doctype.patch_log.patch_log.before_migrate",
            &[][..],
        ),
        ("sync_for frappe", &["before_migrate", "flaky", "one"][..]),
        (
            "post_schema_updates",
            &["before_migrate", "flaky", "mandatory", "one", "two"][..],
        ),
    ] {
        fixture.clean_up().await;
        fixture.install(&["frappe", "karat_fixtures", APP]).await;
        let _ = std::fs::remove_file(fixture.file("touched_tables.json"));
        let steps = Arc::new(FakeSteps {
            out: fixture.out.clone(),
            failed: None,
            panicked: Some(step),
        });
        let err = SiteMigration {
            skip_search_index: true,
            ..SiteMigration::default()
        }
        .run_with(&fixture.runner, SITE, steps, fixture.out.clone())
        .await
        .unwrap_err();
        let message = format!("panic: {step} panicked");
        assert!(err.to_string().contains(&message), "{err}");
        let out = fixture.output();
        assert!(out.ends_with("\n\n"), "tearDown: {out}");
        assert_eq!(fixture.written().await, written, "{step}");
        assert!(fixture.file("touched_tables.json").exists());
        let lock = std::fs::File::open(fixture.file("locks/bench_migrate.lock")).unwrap();
        lock.try_lock().expect("lock is free");
    }
    fixture.done().await;
}

const READY: &str = "patch flaky is running";
const CHILD: &str = "KARAT_TEST_CTRL_C";

/// Child process of [`ctrl_c_runs_tear_down`]: a migrate whose second patch never finishes.
#[tokio::test(flavor = "multi_thread")]
async fn ctrl_c_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let fixture = Fixture::start().await.unwrap();
    FLAKY.store(3, Ordering::SeqCst);
    karat_cli::signals::install().unwrap();
    let outcome = fixture.migrate(true).await;
    // With a signal, the process exits before this line.
    panic!("migrate finished: {outcome:?}");
}

/// SIGINT in the middle of a patch: that patch is rolled back and not recorded even with `--skip-failing`, the patches
/// before it stay, `tearDown` runs, then `Aborted!` with code 1 like click.
#[tokio::test(flavor = "multi_thread")]
async fn ctrl_c_runs_tear_down() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    let _ = std::fs::remove_file(fixture.file("touched_tables.json"));
    // A SIGINT that the test launcher ignores (`nohup`, `&` in a script) is inherited by its children.
    let mut child = Command::new("env")
        .arg("--default-signal=INT")
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "ctrl_c_child", "--nocapture"])
        .env(CHILD, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut entry = String::new();
    while !entry.contains(READY) {
        entry.clear();
        assert_ne!(
            stdout.read_line(&mut entry).unwrap(),
            0,
            "the child stopped"
        );
    }
    let pid = child.id().to_string();
    let kill = Command::new("kill").args(["-INT", &pid]).status().unwrap();
    assert!(kill.success());
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > limit {
            child.kill().unwrap();
            panic!("the child has not stopped 30 seconds after SIGINT");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut stderr = String::new();
    let mut pipe = child.stderr.take().unwrap();
    pipe.read_to_string(&mut stderr).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(1), "{stderr}");
    assert!(stderr.ends_with("\nAborted!\n"), "{stderr}");
    assert_eq!(
        fixture.patch_log().await,
        [("uji_m6s10.patches.one".to_owned(), 0)]
    );
    assert_eq!(fixture.written().await, ["before_migrate", "one"]);
    assert!(fixture.file("touched_tables.json").exists());
    assert!(fixture.file(UNFINISHED).exists());
    fixture.done().await;
}

/// `bench bypass-patch`: the patch is recorded without being run.
#[tokio::test(flavor = "multi_thread")]
async fn bypass_patch_records_without_running() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let args = BypassPatchArgs {
        patch_name: "uji_m6s10.patches.mandatory #2".into(),
        yes: true,
    };
    bypass_patch(&fixture.opts, args).await.unwrap();
    assert_eq!(
        fixture.patch_log().await,
        [("uji_m6s10.patches.mandatory #2".to_owned(), 0)]
    );
    fixture.migrate(false).await.unwrap();
    let out = fixture.output();
    assert!(!out.contains("mandatory"), "{out}");
    assert_eq!(MANDATORY_RUNS.load(Ordering::SeqCst), 0);
    fixture.done().await;
}

/// R17: an untouched snapshot site reads as up to date, and an app whose source is in `KARAT_APPS` is known.
/// Every difference gives its own `Lag`; an error of any kind never reads as up to date.
#[tokio::test(flavor = "multi_thread")]
async fn migration_status_report() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    fixture.install(&["frappe", "karat_fixtures"]).await;
    let state = fixture.status().await;
    assert_eq!(state, MigrationState::default(), "snapshot v5");
    let reads = fixture
        .runner
        .run(SITE, |ctx| {
            Box::pin(async move {
                migration_status(ctx).await;
                Ok(ctx.db.in_transaction())
            })
        })
        .await
        .unwrap();
    assert!(!reads, "the request transaction is not opened");

    fixture
        .install(&["frappe", "karat_fixtures", APP, "lms"])
        .await;
    let state = fixture.status().await;
    assert_eq!(state.unknown_apps, ["lms"]);
    assert_eq!(
        state.lag,
        [
            Lag::AppNotRecorded { app: APP.into() },
            Lag::PendingPatches {
                app: APP.into(),
                count: 4,
                first: "uji_m6s10.patches.one".into()
            }
        ]
    );
    fixture.install(&["frappe", "karat_fixtures"]).await;

    let change = [
        (
            "update `tabInstalled Application` set `app_version` = '16.0.0' where `app_name` = 'frappe'",
            "update `tabInstalled Application` set `app_version` = '16.63.1' where `app_name` = 'frappe'",
            Lag::AppVersion {
                app: "frappe".into(),
                site: "16.0.0".into(),
                binary: "16.63.1".into(),
            },
        ),
        (
            "update `tabPatch Log` set `skipped` = 1 where `patch` = 'karat_fixtures.patches.seed_v3'",
            "update `tabPatch Log` set `skipped` = 0 where `patch` = 'karat_fixtures.patches.seed_v3'",
            Lag::PendingPatches {
                app: "karat_fixtures".into(),
                count: 1,
                first: "karat_fixtures.patches.seed_v3".into(),
            },
        ),
        (
            "update `tabDocType` set `migration_hash` = concat('x', `migration_hash`) where `name` = 'ToDo'",
            "update `tabDocType` set `migration_hash` = substr(`migration_hash`, 2) where `name` = 'ToDo'",
            Lag::DocTypeChanged {
                app: "frappe".into(),
                count: 1,
                first: "desk/doctype/todo".into(),
            },
        ),
        (
            "update `tabDocType` set `name` = 'KT Simple x' where `name` = 'KT Simple'",
            "update `tabDocType` set `name` = 'KT Simple' where `name` = 'KT Simple x'",
            Lag::DocTypeChanged {
                app: "karat_fixtures".into(),
                count: 1,
                first: "karat_fixtures/doctype/kt_simple".into(),
            },
        ),
    ];
    for (broken, recovery, want) in change {
        fixture.sql(broken).await;
        let state = fixture.status().await;
        fixture.sql(recovery).await;
        assert_eq!(state.lag, [want], "{broken}");
    }

    // A difference in letter case: the patch runner regards it as already run (collation), so it is not a lag.
    fixture.sql("update `tabPatch Log` set `patch` = upper(`patch`) where `patch` = 'karat_fixtures.patches.seed_v3'")
        .await;
    let state = fixture.status().await;
    fixture.sql("update `tabPatch Log` set `patch` = lower(`patch`) where `patch` = 'karat_fixtures.patches.seed_v3'")
        .await;
    assert_eq!(state, MigrationState::default());

    fixture.install(&[]).await;
    let state = fixture.status().await;
    assert!(
        matches!(state.lag.as_slice(), [Lag::Unreadable { .. }]),
        "{state:?}"
    );
    fixture
        .sql("rename table `tabPatch Log` to `tabPatch Log x`")
        .await;
    fixture.install(&["frappe", "karat_fixtures"]).await;
    let state = fixture.status().await;
    fixture
        .sql("rename table `tabPatch Log x` to `tabPatch Log`")
        .await;
    assert!(
        matches!(state.lag.as_slice(), [Lag::Unreadable { .. }]),
        "{state:?}"
    );
    assert_eq!(fixture.status().await, MigrationState::default());
    fixture.done().await;
}

impl Fixture {
    /// `karat migrate` with all real steps.
    async fn whole_migrate(&self) -> Result<(), MigrateError> {
        let steps = Arc::new(Steps {
            out: self.out.clone(),
        });
        let migration = SiteMigration {
            skip_search_index: true,
            ..SiteMigration::default()
        };
        migration
            .run_with(&self.runner, SITE, steps, self.out.clone())
            .await
    }

    /// `f` with the sources of the installed apps (`frappe`, `karat_fixtures`), without a commit at the end.
    async fn step<T: Send + 'static>(
        &self,
        f: impl for<'a> FnOnce(&'a mut Ctx, Apps<'a>, Output) -> BoxFuture<'a, FrappeResult<T>>
        + Send
        + 'static,
    ) -> T {
        self.step_in(&self.runner, f).await
    }

    async fn step_in<T: Send + 'static>(
        &self,
        runner: &SiteRunner,
        f: impl for<'a> FnOnce(&'a mut Ctx, Apps<'a>, Output) -> BoxFuture<'a, FrappeResult<T>>
        + Send
        + 'static,
    ) -> T {
        let out = self.out.clone();
        runner
            .run(SITE, move |ctx| {
                Box::pin(async move {
                    let paths = karat_http::ServerPaths::of(ctx).unwrap();
                    let installed = ["frappe".to_owned(), "karat_fixtures".to_owned()];
                    let apps = Apps {
                        files: &paths.apps,
                        installed: &installed,
                    };
                    let outcome = f(ctx, apps, out).await?;
                    ctx.db.rollback_and_chain().await?;
                    Ok(outcome)
                })
            })
            .await
            .unwrap()
    }
}

/// S-CLI-04: without an index made by Frappe the job finishes, with one it fails with D-4.
#[tokio::test(flavor = "multi_thread")]
async fn website_index_job() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    const METHOD: &str = "frappe.search.website_search.build_index_for_all_routes";
    let run = || {
        fixture.runner.run(SITE, |ctx| {
            Box::pin(async move {
                let job = karat_cli::registry().get_job(METHOD).unwrap().handler;
                Ok(job(ctx, serde_json::Map::new()).await)
            })
        })
    };
    let index = fixture.file("indexes/web_routes");
    assert!(!index.exists());
    let empty = run().await.unwrap();
    std::fs::create_dir_all(&index).unwrap();
    let present = run().await.unwrap();
    std::fs::remove_dir(&index).unwrap();
    std::fs::remove_dir(fixture.file("indexes")).unwrap();
    assert_eq!(empty.unwrap(), None);
    assert_eq!(present.unwrap_err().exc, ExcType::NotImplementedError);
    fixture.done().await;
}

/// The `Removing orphan ...` lines are exactly the output of `bench migrate`; no standard document of a healthy site
/// looks orphaned. The app of a Desktop Icon is looked up as a module name (`scrub`): the icon `Frappe` is kept, an
/// icon of an app that does not exist is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn healthy_site_without_orphans() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    fixture.sql(
        "insert into `tabDesktop Icon` (`name`, `creation`, `label`, `standard`, `icon_type`, `app`) values \
         ('uji-m6s10-a', '2020-01-02', 'uji-m6s10-a', 1, 'Link', 'uji_hilang'), \
         ('uji-m6s10-b', '2020-01-01', 'uji-m6s10-b', 1, 'Link', 'Toko-Lama'), \
         ('System', '2019-01-01', 'uji-m6s10-c', 1, 'Link', 'Frappe')",
    )
    .await;
    fixture
        .step(|ctx, apps, out| {
            Box::pin(async move {
                remove_orphan_doctypes(ctx, apps, &out).await?;
                remove_orphan_entities(ctx, apps, &out).await?;
                delete_duplicate_icons(ctx, apps, &out).await
            })
        })
        .await;
    let title: String = [
        "Workspace",
        "Dashboard",
        "Page",
        "Report",
        "Notification",
        "Sidebar",
        "Dock",
        "List Filter",
        "Kanban Board",
        "Desktop Icon",
    ]
    .map(|entity| format!("Removing orphan {entity}s\n"))
    .concat();
    assert_eq!(
        fixture.output(),
        format!(
            "{title}No module named 'uji_hilang'\nDeleting entity Desktop Icon uji-m6s10-a\n\
             No module named 'toko_lama'\nDeleting entity Desktop Icon uji-m6s10-b\n"
        )
    );
    let remaining = fixture
        .sql("select `name` from `tabDesktop Icon` where `label` like 'uji-m6s10%'")
        .await;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["name"].as_str(), Some("System"));
    fixture.done().await;
}

/// An orphan that appears during the migrate (from a patch) and whose delete is not ported yet stops the migrate; it is
/// not printed and then skipped like an ordinary delete error.
#[tokio::test(flavor = "multi_thread")]
async fn unported_orphan_delete_is_propagated() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    for sql in [
        "insert into `tabPage` (`name`, `page_name`, `module`, `standard`) \
         values ('uji-m6s10', 'uji-m6s10', 'Karat Fixtures', 'Yes')",
        "insert into `tabDesktop Icon` (`name`, `label`, `standard`, `icon_type`, `app`) values \
         ('uji-m6s10-a', 'uji-m6s10-a', 0, 'App', 'frappe'), ('uji-m6s10-b', 'uji-m6s10-b', 0, 'App', 'frappe')",
    ] {
        fixture.sql(sql).await;
    }
    let (page, icon) = fixture
        .step(|ctx, apps, out| {
            Box::pin(async move {
                let page = remove_orphan_entities(ctx, apps, &out).await;
                Ok((page, delete_duplicate_icons(ctx, apps, &out).await))
            })
        })
        .await;
    let remaining = fixture
        .sql(
            "select `name` from `tabPage` where `name` like 'uji-m6s10%' \
             union all select `name` from `tabDesktop Icon` where `name` like 'uji-m6s10%'",
        )
        .await;
    fixture.done().await;
    for error in [page.unwrap_err(), icon.unwrap_err()] {
        assert_eq!(error.exc, ExcType::NotImplementedError, "{error}");
    }
    assert_eq!(remaining.len(), 3);
}

/// A standard Kanban board whose file is gone is deleted without `developer_mode`; boards made by users stay.
#[tokio::test(flavor = "multi_thread")]
async fn orphan_standard_kanban_board_deleted() {
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    for sql in [
        ORPHAN_BOARD,
        "insert into `tabKanban Board` (`name`, `kanban_board_name`, `reference_doctype`, `is_standard`) \
         values ('uji-m6s10-user', 'uji-m6s10-user', 'KT Simple', 'No')",
    ] {
        fixture.sql(sql).await;
    }
    fixture
        .step(|ctx, apps, out| {
            Box::pin(async move {
                ctx.flags.in_migrate = true;
                remove_orphan_entities(ctx, apps, &out).await
            })
        })
        .await;
    let remaining = fixture
        .sql("select `name` from `tabKanban Board` where `name` like 'uji-m6s10%'")
        .await;
    let out = fixture.output();
    fixture.done().await;
    assert!(
        out.contains("Deleting entity Kanban Board uji-m6s10\n"),
        "{out}"
    );
    assert_eq!(remaining.len(), 1, "{out}");
    assert_eq!(remaining[0]["name"].as_str(), Some("uji-m6s10-user"));
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_sequence_recreated() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    let largest = fixture
        .sql("select max(`name`) as `n` from `tabKT AutoInc`")
        .await[0]["n"]
        .clone();
    fixture.sql("drop sequence `kt_autoinc_id_seq`").await;
    let (created, upcoming) = fixture
        .step(|ctx, _, _| {
            Box::pin(async move {
                let created = [
                    create_missing_sequences(ctx).await,
                    create_missing_sequences(ctx).await,
                ];
                let sql = "select `next_not_cached_value` as `n` from `kt_autoinc_id_seq`";
                Ok((created, karat_db::sql(&mut ctx.db, sql, &[]).await))
            })
        })
        .await;
    fixture.done().await;
    let [first, second] = created.map(Result::unwrap);
    assert_eq!(first, ["KT AutoInc"]);
    assert!(second.is_empty(), "{second:?}");
    let Value::Int(largest) = largest else {
        panic!("{largest:?}")
    };
    assert_eq!(upcoming.unwrap()[0]["n"], Value::Int(largest + 1));
}

/// A `name` column that is still text (a DocType with content that its file changes to `autoincrement`):
/// `int(max(name))`.
#[tokio::test(flavor = "multi_thread")]
async fn sequence_from_text_names() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    for sql in [
        "create table `tabUji M6S10 Seq` (`name` varchar(140) primary key)",
        "insert into `tabUji M6S10 Seq` values ('1'), ('2'), ('3')",
        "insert into `tabDocType` (`name`, `autoname`, `issingle`, `is_virtual`, `custom`) \
         values ('Uji M6S10 Seq', 'autoincrement', 0, 0, 1)",
    ] {
        fixture.sql(sql).await;
    }
    let created = fixture
        .step(|ctx, _, _| Box::pin(create_missing_sequences(ctx)))
        .await;
    let upcoming = fixture
        .sql("select `next_not_cached_value` as `n` from `uji_m6s10_seq_id_seq`")
        .await[0]["n"]
        .clone();
    fixture.sql("drop sequence `uji_m6s10_seq_id_seq`").await;
    fixture
        .sql("insert into `tabUji M6S10 Seq` values ('abc')")
        .await;
    let error = fixture
        .step(|ctx, _, _| Box::pin(async move { Ok(create_missing_sequences(ctx).await.err()) }))
        .await
        .unwrap();
    fixture.done().await;
    assert_eq!(created, ["Uji M6S10 Seq"]);
    assert_eq!(upcoming, Value::Int(4));
    assert_eq!(
        (error.exc, error.message.as_str()),
        (
            ExcType::ValueError,
            "invalid literal for int() with base 10: 'abc'"
        )
    );
}

/// A standard report whose file no longer exists is deleted during migrate. In `developer_mode` too, as long as
/// `delete_report_folder` finds no folder: a module without a folder for that report, a module that no app declares,
/// and a module made on the site without a package. Outside migrate `Report.on_trash` still refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn orphan_report_deleted_during_migrate() {
    #[derive(Debug, PartialEq)]
    enum Outcome {
        Deleted,
        Rejected,
        NotPorted,
    }
    let Some(mut fixture) = Fixture::start().await else {
        return;
    };
    let dir = fixture.other_sites("developer_mode", json!(1));
    let mut outcome = Vec::new();
    for (module, developer_mode, in_migrate) in [
        ("Karat Fixtures", false, false),
        ("Karat Fixtures", false, true),
        ("Karat Fixtures", true, true),
        ("Uji M6S10 Lama", true, true),
        ("Uji M6S10 Site", true, true),
        ("Uji M6S10 Paket", true, true),
    ] {
        for sql in [
            ORPHAN_REPORT,
            REPORT_ROLE,
            "insert into `tabModule Def` (`name`, `module_name`, `custom`, `package`) values \
             ('Uji M6S10 Site', 'Uji M6S10 Site', 1, null), ('Uji M6S10 Paket', 'Uji M6S10 Paket', 1, 'uji')",
            &format!(
                "update `tabReport` set `module` = '{module}' where `name` = 'uji-m6s10-report'"
            ),
        ] {
            fixture.sql(sql).await;
        }
        let sites = if developer_mode {
            &dir
        } else {
            &fixture.opts.sites
        };
        let runner = SiteRunner::new(&opts(sites)).await.unwrap();
        let error = fixture
            .step_in(&runner, move |ctx, apps, out| {
                Box::pin(async move {
                    ctx.flags.in_migrate = in_migrate;
                    Ok(remove_orphan_entities(ctx, apps, &out).await.err())
                })
            })
            .await;
        let remaining = fixture
            .sql(
                "select `name` from `tabReport` where `name` = 'uji-m6s10-report' \
                 union all select `name` from `tabCustom Role` where `report` = 'uji-m6s10-report'",
            )
            .await;
        fixture.recover().await;
        let out = fixture.output();
        let rejected = out.contains("You are not allowed to delete Standard Report");
        outcome.push(match (remaining.is_empty(), error) {
            (true, None) if !rejected => Outcome::Deleted,
            (false, None) if rejected => Outcome::Rejected,
            (false, Some(e)) if e.exc == ExcType::NotImplementedError => Outcome::NotPorted,
            (_, error) => panic!("{module}: {error:?} {out}"),
        });
    }
    std::fs::remove_dir_all(&dir).unwrap();
    fixture.done().await;
    assert_eq!(
        outcome,
        [
            Outcome::Rejected,
            Outcome::Deleted,
            Outcome::Deleted,
            Outcome::Deleted,
            Outcome::Deleted,
            Outcome::NotPorted
        ]
    );
}

/// `frappe.db.exists` uses the collation of the column: a row that differs only in letter case already exists and is
/// not touched, a missing row is created again.
#[tokio::test(flavor = "multi_thread")]
async fn languages_and_notification_types_by_collation() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    const HOOK: &str =
        "frappe.desk.doctype.notification_type.notification_type.install_notification_types";
    let item_name = |doctype: &str| format!("select `name` from `tab{doctype}` order by `name`");
    let (mut language, mut kind) = (Vec::new(), Vec::new());
    for (doctype, list) in [
        ("Language", &mut language),
        ("Notification Type", &mut kind),
    ] {
        for row in fixture.sql(&item_name(doctype)).await {
            list.push(row["name"].as_str().unwrap().to_owned());
        }
    }
    let (current_languages, current_kinds) = fixture
        .step(move |ctx, apps, _| {
            Box::pin(async move {
                for sql in [
                    "update `tabLanguage` set `name` = 'pt-br', `language_code` = 'pt-br' where `name` = 'pt-BR'",
                    "delete from `tabLanguage` where `name` = 'af'",
                    "update `tabNotification Type` set `name` = 'alert' where `name` = 'Alert'",
                    "delete from `tabNotification Type` where `name` = 'Share'",
                ] {
                    karat_db::execute(&mut ctx.db, sql, &[]).await?;
                }
                sync_languages(ctx, apps.files).await?;
                after_migrate::run(ctx, HOOK).await?;
                let mut current = Vec::new();
                for doctype in ["Language", "Notification Type"] {
                    let sql = format!("select `name` from `tab{doctype}` order by `name`");
                    let rows = karat_db::sql(&mut ctx.db, &sql, &[]).await?;
                    let names = rows.iter().map(|r| r["name"].as_str().unwrap().to_owned());
                    current.push(names.collect::<Vec<_>>());
                }
                let kind = current.pop().unwrap();
                Ok((current.pop().unwrap(), kind))
            })
        })
        .await;
    let replace = |list: Vec<String>, old: &str, new: &str| -> Vec<String> {
        assert!(list.iter().any(|n| n == old), "{old}: {list:?}");
        let replace = |n: String| if n == old { new.to_owned() } else { n };
        list.into_iter().map(replace).collect()
    };
    assert_eq!(current_languages, replace(language, "pt-BR", "pt-br"));
    assert_eq!(current_kinds, replace(kind, "Alert", "alert"));
    fixture.done().await;
}

/// `karat migrate` with the real steps on the full snapshot: a missing module is registered again, a changed DocType is
/// imported, an orphaned DocType is deleted without its table, and the site reads as up to date afterwards. The next
/// migrate only imports Workspace Flow again, the only frappe document without `modified` (`import_file.py` 124-127).
#[tokio::test(flavor = "multi_thread")]
async fn real_steps() {
    let Some(mut fixture) = Fixture::in_own_db().await else {
        return;
    };
    for sql in [
        "delete from `tabModule Def` where `name` = 'Karat Fixtures V5'",
        "update `tabDocType` set `migration_hash` = 'x' where `name` = 'KT Simple'",
        "insert into `tabDocType` (`name`, `module`, `custom`) values ('Uji M6S10 Yatim', 'Karat Fixtures', 0)",
        "create table `tabUji M6S10 Yatim` (`name` varchar(140) primary key)",
        // A page that was changed on the site since the install.
        "update `tabWorkspace` set `is_hidden` = 1, `title` = 'Judul site' where `name` = 'Flow'",
        "insert into `tabVersion` (`name`, `creation`, `ref_doctype`, `docname`, `data`) \
         values ('uji-m6s10', '2026-12-15', 'Workspace', 'Flow', '{}')",
    ] {
        fixture.sql(sql).await;
    }
    let link = "select `name` from `tabWorkspace Link` where `parent` = 'Flow' and `parenttype` = 'Workspace' \
                order by `idx`";
    let mut old_links = fixture.sql(link).await;
    assert_eq!(old_links.len(), 15);
    let orphan = "Orphaned DocType(s) found: Uji M6S10 Yatim\n";
    for first in [true, false] {
        if !first {
            fixture
                .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
                .await;
        }
        fixture.whole_migrate().await.unwrap();
        let out = fixture.output();
        assert_eq!(
            out.starts_with("Registered new modules: Karat Fixtures V5\n"),
            first,
            "{out}"
        );
        assert_eq!(out.contains(orphan), first, "{out}");
        assert_eq!(
            out.matches("Executing uji_m6s10.").count(),
            if first { 4 } else { 0 }
        );
        let order: Vec<&str> = out.lines().filter(|l| l.ends_with("...")).collect();
        assert_eq!(
            order,
            [
                "Syncing jobs...",
                "Syncing fixtures...",
                "Syncing dashboards...",
                "Syncing customizations...",
                "Syncing languages...",
                "Flushing deferred inserts...",
                "Removing orphan doctypes...",
                "Syncing portal menu...",
                "Updating installed applications...",
                "Executing `after_migrate` hooks...",
            ]
        );
        let state = fixture.status().await;
        assert_eq!(state, MigrationState::default(), "{state:?}");

        // `ignore_values` keeps `is_hidden`; the site's version is copied once to Deleted Document.
        let flow = fixture
            .sql("select concat_ws('|', `title`, `is_hidden`, `public`, `standard`) as `n` from `tabWorkspace` where `name` = 'Flow'")
            .await;
        assert_eq!(flow[0]["n"].as_str(), Some("Flow|1|1|1"));
        let copy = fixture
            .sql(
                "select `data` from `tabDeleted Document` \
                 where `deleted_doctype` = 'Workspace' and `deleted_name` = 'Flow'",
            )
            .await;
        assert_eq!(copy.len(), 1);
        assert!(copy[0]["data"].as_str().unwrap().contains("Judul site"));
        let new_links = fixture.sql(link).await;
        assert_eq!(new_links.len(), old_links.len());
        assert!(!new_links.iter().any(|r| old_links.contains(r)));
        old_links = new_links;
    }
    let remaining = fixture
        .sql("select `name` from `tabDocType` where `name` = 'Uji M6S10 Yatim'")
        .await;
    assert!(remaining.is_empty());
    fixture.sql("select * from `tabUji M6S10 Yatim`").await;
    fixture.done().await;
}

/// An app that drops its public Workspace in the next version (K-M6-26): the first migrate imports the page and the
/// next migrate deletes it with its children and its rows in the sidebars arranged by users, with a Deleted Document
/// and Comment like an ordinary `delete_doc`.
#[tokio::test(flavor = "multi_thread")]
async fn workspace_dropped_by_app_is_deleted() {
    let Some(mut fixture) = Fixture::in_own_db().await else {
        return;
    };
    let apps = OtherApps::new(&fixture.opts);
    apps.write_step(
        "workspace/uji/uji.json",
        &json!({
            "doctype": "Workspace", "name": "Uji M6S10", "label": "Uji M6S10", "title": "Uji M6S10",
            "module": "Karat Fixtures", "type": "Workspace", "public": 1, "standard": 1, "content": "[]",
            "shortcuts": [{
                "doctype": "Workspace Shortcut", "label": "Uji Pintasan", "type": "DocType",
                "link_to": "KT Simple",
            }],
        }),
    );
    fixture.opts.apps = apps.0.clone();
    fixture.new_process().await;
    // The page, its children, Deleted Document, and Comment.
    let content = "select concat_ws(' ', \
         (select count(*) from `tabWorkspace` where `name` = 'Uji M6S10'), \
         (select count(*) from `tabWorkspace Shortcut` where `parent` = 'Uji M6S10'), \
         (select count(*) from `tabDeleted Document` where `deleted_doctype` = 'Workspace' \
          and `deleted_name` = 'Uji M6S10' and `data` like '%Uji Pintasan%'), \
         (select count(*) from `tabComment` where `comment_type` = 'Deleted' and `subject` = 'Workspace Uji M6S10')) as `n`";
    let mut state = Vec::new();
    fixture.whole_migrate().await.unwrap();
    state.push(fixture.sql(content).await);

    std::fs::remove_dir_all(apps.module().join("workspace")).unwrap();
    fixture.sql(USER_LAYOUT).await;
    fixture.sql(
        "insert into `tabSidebar Item` (`name`, `parent`, `parenttype`, `parentfield`, `item_type`, `link_to`) \
         values ('uji-m6s10', 'uji-m6s10', 'Custom Sidebar', 'sidebar_items', 'Workspace', 'Uji M6S10')",
    )
    .await;
    // A key that the hook `before_migrate` writes again.
    fixture
        .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
        .await;
    fixture.output();
    fixture.whole_migrate().await.unwrap();
    state.push(fixture.sql(content).await);
    let out = fixture.output();
    let entry = fixture
        .sql("select `name` from `tabSidebar Item` where `name` = 'uji-m6s10'")
        .await;
    drop(apps);
    fixture.done().await;
    assert!(entry.is_empty());
    let state: Vec<_> = state.iter().map(|r| r[0]["n"].as_str()).collect();
    assert_eq!(state, [Some("1 1 0 0"), Some("0 0 1 1")]);
    assert!(
        out.contains("Removing orphan Workspaces\nDeleting entity Workspace Uji M6S10\n"),
        "{out}"
    );
}

/// A missing Print Style is imported exactly like the row made by Frappe, and the next migrate does not write its
/// table.
#[tokio::test(flavor = "multi_thread")]
async fn missing_print_style_is_imported() {
    let Some(fixture) = Fixture::in_own_db().await else {
        return;
    };
    let style = async |name: &str| {
        let sql = format!("select * from `tabPrint Style` where `name` = '{name}'");
        let mut rows = fixture.sql(&sql).await;
        assert_eq!(rows.len(), 1, "{name}");
        rows.remove(0)
    };
    let frappe = style("Modern").await;
    // `print_style_name` has a unique index.
    fixture.sql(
        "update `tabPrint Style` set `name` = 'x-Modern', `print_style_name` = 'x-Modern' where `name` = 'Modern'",
    )
    .await;
    let old = style("x-Modern").await;
    let touched = || {
        let text = std::fs::read_to_string(fixture.file("touched_tables.json")).unwrap();
        text.contains("\"tabPrint Style\"")
    };
    for first in [true, false] {
        fixture
            .sql("delete from `tabDefaultValue` where `parent` = 'uji_m6s10'")
            .await;
        fixture.whole_migrate().await.unwrap();
        assert_eq!(style("Modern").await, frappe);
        assert_eq!(style("x-Modern").await, old);
        assert_eq!(touched(), first);
    }
    fixture.done().await;
}

/// Missing standard items return to their position, obsolete standard items are dropped, items made on the site and
/// `hidden` stay.
#[tokio::test(flavor = "multi_thread")]
async fn navbar_follows_hook() {
    let Some(fixture) = Fixture::start().await else {
        return;
    };
    let (initial, ending) = fixture
        .step(|ctx, _, _| {
            Box::pin(async move {
                let initial = navbar(ctx).await?;
                let label = |i: usize| Value::from(initial[i].0.as_str());
                let sql = "delete from `tabNavbar Item` where `parentfield` = 'help_dropdown' and `item_label` = ?";
                karat_db::execute(&mut ctx.db, sql, &[label(1)]).await?;
                let sql = "update `tabNavbar Item` set `hidden` = 1 \
                           where `parentfield` = 'help_dropdown' and `item_label` = ?";
                karat_db::execute(&mut ctx.db, sql, &[label(2)]).await?;
                for (name, standard, idx) in [("Usang", 1, 98), ("Milik site", 0, 99)] {
                    karat_db::execute(
                        &mut ctx.db,
                        "insert into `tabNavbar Item` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, \
                         `item_label`, `item_type`, `is_standard`) \
                         values (?, 'Navbar Settings', 'Navbar Settings', 'help_dropdown', ?, ?, 'Separator', ?)",
                        &[format!("uji-{name}").into(), Value::Int(idx), name.into(), Value::Int(standard)],
                    )
                    .await?;
                }
                sync_standard_items(ctx).await?;
                Ok((initial, navbar(ctx).await?))
            })
        })
        .await;
    let mut want = initial;
    want[2].1 = 1;
    want.push(("Milik site".to_owned(), 0));
    assert_eq!(ending, want);
    fixture.done().await;
}

/// `(item_label, hidden)` of the help menu, in display order.
async fn navbar(ctx: &mut Ctx) -> FrappeResult<Vec<(String, i64)>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `item_label`, `hidden` from `tabNavbar Item` where `parentfield` = 'help_dropdown' order by `idx`",
        &[],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let Value::Int(hidden) = r["hidden"] else {
                panic!("{r:?}")
            };
            (r["item_label"].as_str().unwrap().to_owned(), hidden)
        })
        .collect())
}
