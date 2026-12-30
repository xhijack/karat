//! `karat migrate` (`frappe/migrate.py:SiteMigration`, `frappe/commands/site.py:migrate`; FR-CLI-3, FR-SDK-5).
//!
//! Order and messages follow upstream. What differs:
//! - [`preflight`] rejects apps, patches, and documents that this binary cannot migrate or delete before the lock is
//!   taken (S-CLI-02, S-CLI-03, S-CLI-05, S-DOC-12, K-M6-26);
//! - `tearDown` clears the whole site cache, not only the translation, website, and notification caches: the other
//!   cache content is stale after the DocType sync, and the announcement makes `karat serve` processes read the
//!   migration status again;
//! - the progress line for long queries (`DBQueryProgressMonitor`) does not exist (M7);
//! - while migrate is running, and after it if it did not finish, `karat serve` holds that site ([`marker`], K-M6-45
//!   a).

pub mod after_migrate;
pub mod all_sites;
pub mod marker;
pub mod navbar;
pub mod orphans;
pub mod output;
pub mod patches;
pub mod preflight;
pub mod search_index;
pub mod sequences;
pub mod status;
pub mod steps;

mod finally;
mod module_defs;

use crate::site_lock;
use crate::sites::{SiteRunner, get_sites};
use crate::{CliError, GlobalOpts};
pub(crate) use finally::{CatchUnwind, close_nested};
use finally::{Stop, finish_before_exit};
use karat_core::apps::AppFilesError;
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::config::{ConfigError, FileLock};
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::patch::{PatchError, PatchPhase};
use karat_core::patch_state::Lag;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Tx, Value};
use karat_db::TouchedTables;
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_http::ServerPaths;
use karat_sdk::app::{Callable, site_callable};
use karat_sdk::hooks::app_hooks;
use output::Output;
use patches::{AppPatches, RunAll, commit};
use search_index::BUILD_INDEX;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use steps::Steps;

/// `migrate.py:BENCH_START_MESSAGE`.
const BENCH_START_MESSAGE: &str = "
Cannot run bench migrate without the services running.
If you are running bench in development mode, make sure that bench is running:

$ bench start

Otherwise, check the server logs and ensure that all the required services are running.
";
/// `lower_lock_timeout`: table metadata locks.
const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// `filelock("bench_migrate", timeout=1)`.
const FILELOCK_TIMEOUT: Duration = Duration::from_secs(1);
/// `kill_idle_connections(idle_limit=30)`, seconds.
const IDLE_LIMIT: i64 = 30;

/// Options of `bench migrate`, plus `--all-sites`.
#[derive(clap::Args, Debug, Clone)]
#[command(
    after_help = "While migrate runs, `karat serve` serves that site read-only (writes get 503) and its jobs do not \
                  run. A migrate that fails midway leaves it that way until a retry succeeds or until \
                  `karat restore` succeeds."
)]
pub struct MigrateArgs {
    /// For installing a release: close, back up, migrate, and reopen every site. A site that fails stays in
    /// maintenance and does not stop the next sites.
    #[arg(long)]
    pub all_sites: bool,
    /// Record patches that fail as skipped, then continue.
    #[arg(long)]
    pub skip_failing: bool,
    /// Do not queue the rebuild of the website search index.
    #[arg(long)]
    pub skip_search_index: bool,
    /// Do not load app fixtures.
    #[arg(long)]
    pub skip_fixtures: bool,
}

/// `bench bypass-patch`.
#[derive(clap::Args, Debug, Clone)]
pub struct BypassPatchArgs {
    /// Line of `patches.txt`.
    pub patch_name: String,
    /// Skip the confirmation.
    #[arg(long, short = 'y')]
    pub yes: bool,
}

/// Failure of the migrate of one site.
#[derive(Debug)]
pub enum MigrateError {
    /// `required_services_running` failed; its message is already printed (`SystemExit(1)`).
    ServicesDown,
    /// `installed_apps` is empty or does not contain frappe.
    NoInstalledApps,
    /// An installed app that this binary does not carry (S-CLI-03).
    MissingApps(Vec<String>),
    /// The app source on disk lacks something that this binary carries (K-M6-26).
    IncompleteSource {
        app: String,
        missing: Vec<String>,
    },
    /// A Python patch that is not recorded yet (S-CLI-02).
    PythonPatches {
        app: String,
        count: usize,
        first: String,
    },
    PatchesTxt {
        app: String,
        source: PatchError,
    },
    /// The `patches.txt` of a Rust app in `--apps` is not the one that this binary carries (K-M6-45 b).
    PatchesMismatch {
        app: String,
        missing: Vec<String>,
        extra: Vec<String>,
    },
    /// `karat restore` stopped halfway; holds how to repeat it ([`all_sites::repeat_restore`]).
    RestoreUnfinished(String),
    Frappe(FrappeError),
    /// The site does not exist, the DB is unreachable, another process holds the `bench_migrate` lock, or a file error.
    Cli(CliError),
    /// Stopped by a signal ([`crate::signals`], which also ends the process).
    Interrupted,
}

impl std::fmt::Display for MigrateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrateError::ServicesDown => f.write_str("the required services are not running"),
            MigrateError::NoInstalledApps => {
                f.write_str("installed_apps of this site is empty or does not contain frappe")
            }
            MigrateError::MissingApps(apps) => write!(
                f,
                "app {} is installed on this site but is not in this binary (S-CLI-03). Migrate stopped before \
                 changing anything, because continuing would delete the jobs and DocTypes of that app.",
                apps.join(", ")
            ),
            MigrateError::IncompleteSource { app, missing } => write!(
                f,
                "the source of app {app} in --apps lacks {} (K-M6-26). Migrate stopped before changing anything, \
                 because continuing would delete the documents of that app from the site.",
                shorten(missing)
            ),
            MigrateError::PythonPatches { app, count, first } => write!(
                f,
                "{count} Python patches of app {app} have never run on this site, the first is {first} (S-CLI-02). \
                 Migrate stopped before changing anything. Run `bench migrate` with Frappe {} first, then \
                 try again.",
                karat_upstream::upstream_tag()
            ),
            MigrateError::PatchesTxt { app, source } => {
                write!(f, "patches.txt of app {app} is invalid: {source}")
            }
            MigrateError::PatchesMismatch {
                app,
                missing,
                extra,
            } => {
                write!(
                    f,
                    "patches.txt of app {app} in --apps differs from the one in this binary"
                )?;
                for (label, names) in [("not found", missing), ("unknown", extra)] {
                    if !names.is_empty() {
                        write!(f, "; {label}: {}", shorten(names))?;
                    }
                }
                f.write_str(
                    ". Migrate stopped before changing anything, because the source and the binary come from different releases.",
                )
            }
            MigrateError::RestoreUnfinished(repeat) => write!(
                f,
                "the last restore is not finished, so the DB content may not be intact and cannot be migrated. Restore \
                 another backup, or retry: {repeat}"
            ),
            MigrateError::Frappe(e) => write!(f, "{e}"),
            MigrateError::Cli(e) => write!(f, "{e}"),
            MigrateError::Interrupted => f.write_str("Aborted!"),
        }
    }
}

impl std::error::Error for MigrateError {}

impl From<FrappeError> for MigrateError {
    fn from(e: FrappeError) -> Self {
        MigrateError::Frappe(e)
    }
}

impl From<CliError> for MigrateError {
    fn from(e: CliError) -> Self {
        MigrateError::Cli(e)
    }
}

impl From<AppFilesError> for MigrateError {
    fn from(e: AppFilesError) -> Self {
        MigrateError::Cli(e.into())
    }
}

/// For the process exit code ([`CliError::exit_code`]): 2 if the site is wrong, otherwise 1.
impl From<MigrateError> for CliError {
    fn from(e: MigrateError) -> Self {
        match e {
            MigrateError::Cli(e) => e,
            MigrateError::Frappe(e) => CliError::Frappe(e),
            e => CliError::Db(e.to_string()),
        }
    }
}

/// Migrate steps that use the importers and `post_schema_updates` (docs/m6/interfaces.md section 7; [`Steps`]). A trait
/// so that the order, transactions, and patch runner can be tested without importers.
pub trait SchemaSteps: Send + Sync {
    /// `installer.py:sync_module_defs`: the names of newly registered modules.
    fn sync_module_defs<'a>(&'a self, ctx: &'a mut Ctx)
    -> BoxFuture<'a, FrappeResult<Vec<String>>>;
    /// The `before_migrate` hook of frappe at `path`.
    fn frappe_before_migrate<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        path: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>>;
    /// `model/sync.py:sync_for(app)`.
    fn sync_for<'a>(&'a self, ctx: &'a mut Ctx, app: &'a str) -> BoxFuture<'a, FrappeResult<()>>;
    /// `migrate.py:SiteMigration.post_schema_updates`.
    fn post_schema_updates<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        opts: &'a SiteMigration,
    ) -> BoxFuture<'a, FrappeResult<()>>;
}

/// `migrate.py:SiteMigration`.
#[derive(Debug, Clone, Default)]
pub struct SiteMigration {
    pub skip_failing: bool,
    pub skip_search_index: bool,
    pub skip_fixtures: bool,
    /// A backup that the caller made before migrate starts, recorded as the restore point ([`marker::begin`]).
    pub backup: Option<PathBuf>,
}

impl SiteMigration {
    /// The same rejections as [`SiteMigration::run`], without the lock and without writes.
    pub async fn check(
        &self,
        runner: &SiteRunner,
        site: &str,
        out: &Output,
    ) -> Result<(), MigrateError> {
        refuse_half_restored(&runner.state().sites.sites_path().join(site))?;
        let (skip_fixtures, out) = (self.skip_fixtures, out.clone());
        let run = runner.run(site, move |ctx| {
            Box::pin(async move { Ok(ready(ctx, skip_fixtures, &out).await) })
        });
        run.await?.map(drop)
    }

    /// `SiteMigration.run(site)`.
    pub async fn run(&self, runner: &SiteRunner, site: &str) -> Result<(), MigrateError> {
        let out = Output::stdout();
        let steps = Arc::new(Steps { out: out.clone() });
        self.run_with(runner, site, steps, out).await
    }

    /// [`SiteMigration::run`] with its own schema steps and output.
    pub async fn run_with(
        &self,
        runner: &SiteRunner,
        site: &str,
        steps: Arc<dyn SchemaSteps>,
        out: Output,
    ) -> Result<(), MigrateError> {
        let sites = &runner.state().sites;
        let site_dir = sites.sites_path().join(site);
        refuse_half_restored(&site_dir)?;
        sites.set_lock_wait_timeout(LOCK_WAIT_TIMEOUT).await;
        let stop = Stop::default();
        let job = Job {
            opts: self.clone(),
            site_dir,
            steps,
            out,
            touched: TouchedTables::new(),
            stop: stop.clone(),
        };
        let run = runner.run(site, move |ctx| {
            Box::pin(async move { Ok(job.run(ctx).await) })
        });
        finish_before_exit(&stop, run).await?
    }
}

impl From<&MigrateArgs> for SiteMigration {
    fn from(args: &MigrateArgs) -> Self {
        SiteMigration {
            skip_failing: args.skip_failing,
            skip_search_index: args.skip_search_index,
            skip_fixtures: args.skip_fixtures,
            backup: None,
        }
    }
}

/// One migrate of one site.
struct Job {
    opts: SiteMigration,
    site_dir: PathBuf,
    steps: Arc<dyn SchemaSteps>,
    out: Output,
    touched: TouchedTables,
    stop: Stop,
}

impl Job {
    /// What is stopped before `setUp` is done does not need `tearDown`.
    async fn run(&self, ctx: &mut Ctx) -> Result<(), MigrateError> {
        let Some(started) = self.stop.unless_requested(self.start(ctx)).await else {
            return Err(interrupted(ctx));
        };
        let (apps, _lock) = started?;
        let update = self.touched.clone().scope(self.update(ctx, &apps));
        let result = match self.stop.unless_requested(update).await {
            Some(result) => result.map_err(MigrateError::from),
            None => Err(interrupted(ctx)),
        };
        let torn_down = self.tear_down(ctx).await;
        match (result, torn_down) {
            (Err(e), Err(second)) => {
                tracing::error!(error = %second, "migrate tearDown failed");
                Err(e)
            }
            (Ok(()), Err(e)) => Err(e.into()),
            (Err(e), Ok(())) => Err(e),
            (Ok(()), Ok(())) => self.finish(ctx).await,
        }
    }

    /// Removes the marker, then announces: `karat serve` reads the `clear_cache` of `tearDown` while the marker is
    /// still there. A marker that records a restore point stays while the site still lags behind (skipped patches):
    /// users cannot write yet, so that restore point is still valid.
    async fn finish(&self, ctx: &mut Ctx) -> Result<(), MigrateError> {
        let restore_point = marker::restore_point(&self.site_dir).map_err(CliError::Config)?;
        if restore_point.is_none() || !is_behind(ctx).await {
            marker::finish(&self.site_dir).map_err(CliError::Config)?;
        }
        ctx.site.epochs.bump(CacheKind::All);
        ctx.site
            .cache
            .publish_invalidate(&Invalidation::new(CacheKind::All))
            .await
            .map_err(FrappeError::from)?;
        Ok(())
    }

    async fn start(&self, ctx: &mut Ctx) -> Result<(Vec<AppPatches>, FileLock), MigrateError> {
        let apps = ready(ctx, self.opts.skip_fixtures, &self.out).await?;
        // The snapshot of the checks is released: the next steps read the state after the lock is taken.
        ctx.db
            .rollback_and_chain()
            .await
            .map_err(FrappeError::from)?;
        let lock = self.lock(ctx).await?;
        let apps = self.recheck(ctx, apps).await?;
        marker::begin(&self.site_dir, self.opts.backup.as_deref()).map_err(CliError::Config)?;
        self.set_up(ctx).await?;
        Ok((apps, lock))
    }

    /// `apps` was checked before the lock was taken. If `install-app` or `uninstall-app` finished in the meantime, the
    /// checks are repeated for the current app list.
    async fn recheck(
        &self,
        ctx: &mut Ctx,
        apps: Vec<AppPatches>,
    ) -> Result<Vec<AppPatches>, MigrateError> {
        ctx.site.epochs.bump(CacheKind::InstalledApps);
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db)
            .await
            .map_err(FrappeError::from)?;
        if apps.iter().map(|app| &app.app).eq(installed.iter()) {
            return Ok(apps);
        }
        ready(ctx, self.opts.skip_fixtures, &self.out).await
    }

    /// `filelock("bench_migrate", timeout=1)`; a failure is also logged in the Error Log.
    async fn lock(&self, ctx: &mut Ctx) -> Result<FileLock, MigrateError> {
        let dir = self.site_dir.clone();
        let acquired = tokio::task::spawn_blocking(move || {
            FileLock::acquire(&dir, site_lock::MIGRATE, FILELOCK_TIMEOUT)
        })
        .await
        .map_err(FrappeError::internal)?;
        match acquired {
            Ok(lock) => Ok(lock),
            Err(e) => {
                if let ConfigError::LockTimeout { path, .. } = &e {
                    let title = format!("Filelock: Failed to aquire {}", path.display());
                    let exc = FrappeError::internal(&e);
                    let args = LogErrorArgs {
                        title: Some(&title),
                        exc: Some(&exc),
                        ..LogErrorArgs::default()
                    };
                    log_error_with(ctx, args).await?;
                }
                Err(CliError::Config(e).into())
            }
        }
    }

    fn touched_file(&self) -> PathBuf {
        self.site_dir.join("touched_tables.json")
    }

    /// `setUp`; `lower_lock_timeout` is set on the pool ([`SiteMigration::run_with`]).
    async fn set_up(&self, ctx: &mut Ctx) -> Result<(), MigrateError> {
        clear_cache(ctx).await?;
        let file = self.touched_file();
        match std::fs::remove_file(&file) {
            Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
                return Err(CliError::Io { path: file, source }.into());
            }
            _ => {}
        }
        // `contextlib.suppress(Exception)`.
        if let Err(e) = kill_idle_connections(ctx, IDLE_LIMIT, &self.out).await {
            tracing::warn!(error = %e, "idle connections cannot be checked");
        }
        ctx.flags.in_migrate = true;
        Ok(())
    }

    /// The three stages of `run()`, each `@atomic`.
    async fn update(&self, ctx: &mut Ctx, apps: &[AppPatches]) -> FrappeResult<()> {
        let result = CatchUnwind(Box::pin(self.pre_schema_updates(ctx, apps))).await;
        atomic(ctx, result).await?;
        let result = CatchUnwind(Box::pin(self.run_schema_updates(ctx, apps))).await;
        atomic(ctx, result).await?;
        let result = CatchUnwind(self.steps.post_schema_updates(ctx, &self.opts)).await;
        atomic(ctx, result).await
    }

    async fn pre_schema_updates(&self, ctx: &mut Ctx, apps: &[AppPatches]) -> FrappeResult<()> {
        let added = self.steps.sync_module_defs(ctx).await?;
        if !added.is_empty() {
            self.out
                .line(format!("Registered new modules: {}", comma_and(&added)));
        }
        let mut overrides: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for AppPatches { app, .. } in apps {
            let hooks = app_hooks(app).map_err(FrappeError::internal)?;
            for path in hooks.strs("before_migrate") {
                self.before_migrate(ctx, app, path).await?;
            }
            for doctype in hooks.dict("override_doctype_class").into_iter().flatten() {
                overrides
                    .entry(doctype.0.clone())
                    .or_default()
                    .push(app.clone());
            }
        }
        for (doctype, apps) in overrides.iter().filter(|(_, apps)| apps.len() > 1) {
            self.out.line(format!(
                "The controller for {doctype} is overridden by multiple apps: {}.",
                comma_and(apps)
            ));
        }
        Ok(())
    }

    async fn before_migrate(&self, ctx: &mut Ctx, app: &str, path: &str) -> FrappeResult<()> {
        if app == "frappe" {
            return self.steps.frappe_before_migrate(ctx, path).await;
        }
        run_app_hook(ctx, "before_migrate", path).await
    }

    /// `run_schema_updates`, including `model/sync.py:sync_all`.
    async fn run_schema_updates(&self, ctx: &mut Ctx, apps: &[AppPatches]) -> FrappeResult<()> {
        let mut never_skip = std::collections::HashSet::new();
        for AppPatches { app, .. } in apps {
            let hooks = app_hooks(app).map_err(FrappeError::internal)?;
            never_skip.extend(
                hooks
                    .strs("never_skip_patches")
                    .into_iter()
                    .map(str::to_owned),
            );
        }
        let run = |phase| RunAll {
            phase,
            skip_failing: self.opts.skip_failing,
            never_skip: &never_skip,
            out: &self.out,
        };
        patches::run_all(ctx, apps, run(PatchPhase::PreModelSync)).await?;
        patches::patch_mode(ctx, true).await?;
        for AppPatches { app, .. } in apps {
            self.steps.sync_for(ctx, app).await?;
        }
        patches::patch_mode(ctx, false).await?;
        clear_cache(ctx).await?;
        patches::run_all(ctx, apps, run(PatchPhase::PostModelSync)).await
    }

    /// `tearDown`, also after a failure.
    async fn tear_down(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        // A failed patch leaves `in_patch` on; upstream that flag disappears with `frappe.destroy()`.
        patches::leave_patch_mode(ctx);
        // `db_monitor.stop()` prints an empty line.
        self.out.line("");
        clear_cache(ctx).await?;
        let file = self.touched_file();
        std::fs::write(&file, touched_json(&self.touched.names()))
            .map_err(|e| FrappeError::internal(format!("{}: {e}", file.display())))?;
        if !self.opts.skip_search_index {
            self.out.line(format!(
                "Queued rebuilding of search index for {}",
                ctx.site.name
            ));
            let mut job = EnqueueRequest::new(BUILD_INDEX);
            job.queue = QueueName::Long;
            match ctx.enqueue(job).await {
                // S-CLI-04: without the Redis queue this job runs in place, and its error only concerns the job itself.
                Err(e) if e.exc == ExcType::NotImplementedError => self.out.line(e.to_string()),
                queued => drop(queued?),
            }
        }
        let msg = RealtimeMsg::new("version-update", json!({}));
        karat_http::bridge::publish_realtime(ctx, msg, PublishMode::Now).await;
        ctx.flags.in_migrate = false;
        Ok(())
    }
}

/// A site whose restore was interrupted is rejected before its DB is read: tables that `Ctx` needs may not exist yet.
fn refuse_half_restored(site_dir: &Path) -> Result<(), MigrateError> {
    match marker::restoring(site_dir).map_err(CliError::Config)? {
        Some(restoring) => Err(MigrateError::RestoreUnfinished(all_sites::repeat_restore(
            site_dir, &restoring,
        ))),
        None => Ok(()),
    }
}

/// `required_services_running`, then [`preflight`].
async fn ready(
    ctx: &mut Ctx,
    skip_fixtures: bool,
    out: &Output,
) -> Result<Vec<AppPatches>, MigrateError> {
    if !ctx.site.cache.ping().await {
        out.line("Service redis_cache is not running.");
        out.line(BENCH_START_MESSAGE);
        return Err(MigrateError::ServicesDown);
    }
    let paths = ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
    preflight::check(ctx, &paths.apps, skip_fixtures).await
}

/// An interrupted transaction is dropped together with its connection, so `tearDown` does not wait for a query that is
/// still running.
fn interrupted(ctx: &mut Ctx) -> MigrateError {
    ctx.db = Tx::new(ctx.site.pool.clone());
    MigrateError::Interrupted
}

/// The gate still holds this site without the migrate marker.
async fn is_behind(ctx: &mut Ctx) -> bool {
    let state = status::migration_status(ctx).await;
    state.lag.iter().any(|lag| *lag != Lag::Unfinished)
}

async fn clear_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_meta::cache::clear_site_cache(ctx).await?;
    Ok(())
}

/// `frappe.get_attr(path)()` for the `kind` hooks of apps other than frappe.
async fn run_app_hook(ctx: &mut Ctx, kind: &str, path: &str) -> FrappeResult<()> {
    match site_callable(ctx, path).await? {
        Some(Callable::Install(hook)) => hook(ctx).await.map(drop),
        _ => Err(ctx.not_implemented(format!("hook {kind} {path}"))),
    }
}

/// `migrate.py:atomic`: commit on success, otherwise rollback. A rollback error is ignored so that the original error
/// reaches the caller.
async fn atomic(ctx: &mut Ctx, result: FrappeResult<()>) -> FrappeResult<()> {
    let result = match result {
        Ok(()) => commit(ctx).await,
        Err(e) => Err(e),
    };
    if result.is_err()
        && let Err(e) = ctx.db.rollback_and_chain().await
    {
        tracing::warn!(error = %e, "migrate rollback failed");
    }
    result
}

/// `kill_idle_connections`: other connections to this site's DB that have slept longer than `idle_limit` seconds can
/// hold metadata locks, so they are killed. The pool of `karat serve` reconnects by itself.
async fn kill_idle_connections(ctx: &mut Ctx, idle_limit: i64, out: &Output) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `ID` as `id` from information_schema.PROCESSLIST \
         where `ID` != connection_id() and `DB` = database() and `COMMAND` = 'Sleep' and `TIME` > ? \
         and lower(`USER`) != 'system user' order by `ID`",
        &[Value::Int(idle_limit)],
    )
    .await?;
    for id in rows.iter().filter_map(|r| r.get("id")).filter_map(as_int) {
        match karat_db::execute(&mut ctx.db, &format!("kill {id}"), &[]).await {
            Ok(_) => out.line(format!("Killed inactive database connection with PID {id}")),
            Err(e) => out.line(format!(
                "Failed to kill inactive database connection with PID {id}: {e}"
            )),
        }
    }
    Ok(())
}

fn as_int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        _ => None,
    }
}

/// `json.dump(list(touched_tables), f, sort_keys=True, indent=4)`; sorted, while the order of a Python `set` is random.
fn touched_json(names: &[String]) -> String {
    if names.is_empty() {
        return "[]".to_owned();
    }
    let items: Vec<String> = names
        .iter()
        .map(|n| format!("    {}", karat_core::json::py_json_dumps(&json!(n))))
        .collect();
    format!("[\n{}\n]", items.join(",\n"))
}

/// `utils/data.py:comma_and(items, add_quotes=False)` for the language `en`, the language of the CLI process.
fn comma_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// List of names for an error message, at most ten.
fn shorten(names: &[String]) -> String {
    const MAX: usize = 10;
    match names.get(MAX..) {
        Some(rest) if !rest.is_empty() => {
            format!("{}, and {} more", names[..MAX].join(", "), rest.len())
        }
        _ => names.join(", "),
    }
}

/// `bench migrate`: the first site that fails stops the rest. `--all-sites`: [`all_sites`].
pub async fn migrate(opts: &GlobalOpts, args: MigrateArgs) -> anyhow::Result<()> {
    if args.all_sites {
        return all_sites::migrate_all_sites(opts, args).await;
    }
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    crate::signals::install()?;
    let runner = SiteRunner::new(opts).await?;
    let migration = SiteMigration::from(&args);
    for site in &sites {
        println!("Migrating {site}");
        let result = migration.run(&runner, site).await;
        println!();
        if marker::is_unfinished(&opts.sites.join(site)).unwrap_or(true) {
            eprintln!(
                "Site {site} stays read-only in `karat serve` until `karat migrate` succeeds without skipping a patch."
            );
        }
        match result {
            Err(MigrateError::ServicesDown) => crate::backup::exit_now(1),
            result => result.map_err(CliError::from)?,
        }
        all_sites::reopen_leftover(&runner, site).await?;
    }
    Ok(())
}

/// `bench bypass-patch <patch>`: records a patch as run without running it.
pub async fn bypass_patch(opts: &GlobalOpts, args: BypassPatchArgs) -> anyhow::Result<()> {
    let sites = get_sites(opts)?;
    if sites.is_empty() {
        return Err(CliError::SiteNotSpecified.into());
    }
    if !args.yes && !confirm_bypass(&args.patch_name) {
        println!("Aborted!");
        crate::backup::exit_now(1);
    }
    let runner = SiteRunner::new(opts).await?;
    for site in &sites {
        let patch = args.patch_name.clone();
        runner
            .run(site, move |ctx| {
                Box::pin(async move { patches::log_executed(ctx, &patch).await })
            })
            .await?;
    }
    Ok(())
}

/// `click.confirm(..., abort=True)`.
fn confirm_bypass(patch: &str) -> bool {
    use std::io::Write;
    print!(
        "This will bypass the patch {} forever and register it as successful.\n\
         Are you sure you want to continue? [y/N]: ",
        karat_core::pyrepr::py_repr_str(patch)
    );
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line).unwrap_or(0);
    if read == 0 {
        println!();
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// `babel` `list_patterns["standard"]` for the language `en`.
    #[test]
    fn comma_and_in_english() {
        assert_eq!(comma_and(&list(&[])), "");
        assert_eq!(comma_and(&list(&["a"])), "a");
        assert_eq!(comma_and(&list(&["a", "b"])), "a and b");
        assert_eq!(comma_and(&list(&["a", "b", "c"])), "a, b, and c");
    }

    #[test]
    fn names_in_error_message_are_truncated() {
        assert_eq!(shorten(&list(&["a", "b"])), "a, b");
        let names: Vec<String> = (0..12).map(|n| n.to_string()).collect();
        assert_eq!(shorten(&names[..10]), "0, 1, 2, 3, 4, 5, 6, 7, 8, 9");
        assert_eq!(shorten(&names), "0, 1, 2, 3, 4, 5, 6, 7, 8, 9, and 2 more");
    }

    #[test]
    fn touched_tables_matches_json_dump() {
        assert_eq!(touched_json(&[]), "[]");
        assert_eq!(
            touched_json(&list(&["tabA", "tabK\u{e9} \"B"])),
            "[\n    \"tabA\",\n    \"tabK\\u00e9 \\\"B\"\n]"
        );
    }

    /// Only usage errors (wrong site) exit with code 2.
    #[test]
    fn exit_codes() {
        let code = |e: MigrateError| CliError::from(e).exit_code();
        assert_eq!(code(CliError::IncorrectSitePath("x".into()).into()), 2);
        assert_eq!(code(FrappeError::internal("x").into()), 1);
        assert_eq!(code(MigrateError::MissingApps(list(&["lms"]))), 1);
        let python = MigrateError::PythonPatches {
            app: "frappe".into(),
            count: 2,
            first: "frappe.patches.v17_0.x".into(),
        };
        let text = python.to_string();
        assert!(text.contains("frappe.patches.v17_0.x"), "{text}");
        assert!(text.contains(karat_upstream::upstream_tag()), "{text}");
        assert_eq!(code(python), 1);
    }

    /// Other sleeping connections on the same DB are killed; the own connection and connections below the limit are
    /// not. Both sessions move to `information_schema` so that the connections of other tests to the site DB are not
    /// killed too.
    #[tokio::test]
    async fn idle_connection_closed_by_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            return;
        };
        let opts = GlobalOpts {
            site: None,
            sites: sites.into(),
            apps: "var/apps".into(),
            assets: "var/assets".into(),
            verbose: false,
            force: false,
        };
        const USE: &str = "use information_schema";
        let runner = SiteRunner::new(&opts).await.unwrap();
        let pool = runner
            .state()
            .sites
            .get("karat.localhost")
            .await
            .unwrap()
            .pool
            .clone();
        let mut idle = pool.acquire().await.unwrap();
        karat_db::execute_conn(&mut idle, USE, &[]).await.unwrap();
        let lines = runner
            .run("karat.localhost", |ctx| {
                Box::pin(async move {
                    karat_db::execute(&mut ctx.db, USE, &[]).await?;
                    let out = Output::capture();
                    kill_idle_connections(ctx, IDLE_LIMIT, &out).await?;
                    assert_eq!(out.text(), "", "not past the limit yet");
                    kill_idle_connections(ctx, -1, &out).await?;
                    Ok(out.text())
                })
            })
            .await
            .unwrap();
        assert!(
            lines.starts_with("Killed inactive database connection with PID "),
            "{lines}"
        );
        assert_eq!(lines.lines().count(), 1, "{lines}");
        assert!(
            karat_db::execute_conn(&mut idle, "select 1", &[])
                .await
                .is_err()
        );
    }
}
