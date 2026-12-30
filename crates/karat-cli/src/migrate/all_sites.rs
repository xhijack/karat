//! `karat migrate --all-sites` for installing a release (FR-CLI-11, DEV-74): every site is closed, backed up, migrated,
//! and then opened again. Bench has no equivalent: `frappe/commands/site.py:migrate` neither closes nor backs up a
//! site, and stops at the first site that fails.
//!
//! State of a site after a failure; the way to retry is always the same command:
//!
//! | Failed at | DB | Site |
//! | --- | --- | --- |
//! | the checks | not touched | not touched; one left closed by an earlier run stays closed |
//! | maintenance, backup, or a signal before migrate starts | intact | config restored, open |
//! | migrate, or a signal during migrate | half migrated, not undone (U10) | stays in maintenance |
//! | status | done, but some patches were skipped | stays in maintenance |
//! | reopening | complete | stays in maintenance |
//!
//! Every run makes a backup, a retry too. The recorded restore point stays the backup from before the first migrate,
//! because the backup of a retry holds a DB that has already changed.
//!
//! A process that dies suddenly (SIGKILL, power loss) leaves the same state as the nearest row, except that the config
//! has not been restored yet; its retry uses the record in [`marker`].

use super::marker::{self, Restoring};
use super::output::Output;
use super::status::migration_status;
use super::steps::Steps;
use super::{MigrateArgs, SiteMigration};
use crate::apps::uninstall::backup;
use crate::mariadb::shlex_quote;
use crate::restore::{announce, invalidate};
use crate::signals::{Guard, guarded};
use crate::site_lock;
use crate::sites::{SiteRunner, all_sites};
use crate::{CliError, GlobalOpts};
use karat_core::config::{ConfigError, FileLock};
use karat_jobs::queue::{RedisClients, SiteQueue, now_ms, redis_queue_url};
use std::fmt::{self, Display};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// File lock held while one site is being worked on. `bench_migrate` cannot be used: `SiteMigration` takes it
/// itself.
const LOCK: &str = site_lock::MIGRATE_ALL_SITES;
const LOCK_TIMEOUT: Duration = Duration::from_secs(1);
/// Jobs already running when the site is closed are waited for at most this long: what they write after the backup
/// starts is not in the restore point.
const JOB_WAIT: Duration = Duration::from_secs(30);
const JOB_POLL: Duration = Duration::from_millis(200);

/// The step that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Check,
    Maintenance,
    Backup,
    Migrate,
    Status,
    Reopen,
}

impl Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Step::Check => "check",
            Step::Maintenance => "maintenance",
            Step::Backup => "backup",
            Step::Migrate => "migrate",
            Step::Status => "status",
            Step::Reopen => "reopen",
        })
    }
}

/// Failure of one site.
#[derive(Debug)]
pub struct Failure {
    pub step: Step,
    pub error: String,
}

impl Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "failed at {}: {}", self.step, self.error)
    }
}

fn at<E: Display>(step: Step) -> impl FnOnce(E) -> Failure {
    move |e| Failure {
        step,
        error: e.to_string(),
    }
}

/// `f` waits for a file lock or the disk, so it does not run on a runtime thread.
async fn blocking<T, E>(f: impl FnOnce() -> Result<T, E> + Send + 'static) -> Result<T, String>
where
    T: Send + 'static,
    E: Display + Send + 'static,
{
    match tokio::task::spawn_blocking(f).await {
        Ok(done) => done.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

fn site_dir(runner: &SiteRunner, site: &str) -> PathBuf {
    runner.state().sites.sites_path().join(site)
}

pub async fn migrate_all_sites(global: &GlobalOpts, args: MigrateArgs) -> anyhow::Result<()> {
    if global.site.as_deref().is_some_and(|s| !s.is_empty()) {
        let text = "--all-sites cannot be used together with --site";
        return Err(CliError::CommandFailed(text.to_owned()).into());
    }
    let sites = all_sites(&global.sites)?;
    if sites.is_empty() {
        let text = format!("no site in {}", global.sites.display());
        return Err(CliError::CommandFailed(text).into());
    }
    crate::signals::install()?;
    let runner = SiteRunner::new(global).await?;
    let out = Output::stdout();
    let results = run(global, &runner, &sites, &SiteMigration::from(&args), &out).await;
    let mut failed = 0;
    out.line("Summary:");
    for (site, result) in sites.iter().zip(&results) {
        match result {
            Ok(()) => out.line(format!("  {site}: done")),
            Err(failure) => {
                failed += 1;
                out.line(format!("  {site}: {failure}"));
            }
        }
    }
    if failed > 0 {
        let text = format!("{failed} of {} sites failed to migrate", sites.len());
        return Err(CliError::Db(text).into());
    }
    Ok(())
}

/// Works through `sites` in order; the results are in the same order.
pub async fn run(
    global: &GlobalOpts,
    runner: &SiteRunner,
    sites: &[String],
    migration: &SiteMigration,
    out: &Output,
) -> Vec<Result<(), Failure>> {
    let mut results = Vec::new();
    for site in sites {
        out.line(format!("Migrating {site}"));
        results.push(migrate_site(global, runner, site, migration, out).await);
        out.line("");
    }
    results
}

async fn migrate_site(
    global: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    migration: &SiteMigration,
    out: &Output,
) -> Result<(), Failure> {
    let dir = site_dir(runner, site);
    let locked = dir.clone();
    let _lock = blocking(move || FileLock::acquire(&locked, LOCK, LOCK_TIMEOUT))
        .await
        .map_err(at(Step::Check))?;
    if let Err(e) = migration.check(runner, site, out).await {
        // Left closed by an earlier run.
        let closed =
            marker::is_unfinished(&dir).and_then(|u| Ok(u || marker::is_in_maintenance(&dir)?));
        if closed.unwrap_or(true)
            && let Ok(text) = explain(&dir)
        {
            out.line(text);
        }
        return Err(at(Step::Check)(e));
    }
    let closed = Closed::new(&dir, out)
        .await
        .map_err(at(Step::Maintenance))?;
    let result = migrate_closed(global, runner, site, migration, out).await;
    if let Err(failure) = &result {
        out.line(format!("{site}: {failure}"));
    }
    match closed.reopen().await {
        Ok(true) => {
            // What could not be sent is read by `karat serve` at most 60 seconds later (`karat_db::CONFIG_TTL`).
            announce(runner, site).await;
            result
        }
        Ok(false) => result,
        Err(e) => {
            out.line(format!(
                "Site {site} remains in maintenance mode: its config could not be restored ({e}). Repeat the same command."
            ));
            result.and(Err(at(Step::Reopen)(e)))
        }
    }
}

/// Backup and migrate while the site is closed.
async fn migrate_closed(
    global: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    migration: &SiteMigration,
    out: &Output,
) -> Result<(), Failure> {
    invalidate(runner, site)
        .await
        .map_err(at(Step::Maintenance))?;
    if let Err(e) = wait_for_jobs(runner, site, JOB_WAIT, out).await {
        out.line(format!(
            "The running jobs cannot be checked ({e}); what they write from now on may not be in the backup."
        ));
    }
    let restore_point = back_up(global, runner, site, out)
        .await
        .map_err(at(Step::Backup))?;
    let migration = SiteMigration {
        backup: restore_point.clone(),
        ..migration.clone()
    };
    let steps = Arc::new(Steps { out: out.clone() });
    migration
        .run_with(runner, site, steps, out.clone())
        .await
        .map_err(at(Step::Migrate))?;
    let state = runner.run(site, |ctx| {
        Box::pin(async move { Ok(migration_status(ctx).await) })
    });
    let error = match state.await {
        Ok(state) if state.up_to_date() => return Ok(()),
        Ok(state) => format!("site still held by `karat serve`: {state}"),
        Err(e) => e.to_string(),
    };
    // `SiteMigration` treats skipped patches as done and only keeps a marker that records a restore point. Here it is
    // not done yet, also if there is no restore point.
    let dir = site_dir(runner, site);
    blocking(move || marker::begin(&dir, restore_point.as_deref()))
        .await
        .map_err(at(Step::Status))?;
    Err(at(Step::Status)(error))
}

/// Waits for jobs that a worker took before the site was closed, at most `limit`. The site gate already holds later
/// jobs.
pub async fn wait_for_jobs(
    runner: &SiteRunner,
    site: &str,
    limit: Duration,
    out: &Output,
) -> Result<(), String> {
    let site = runner.state().sites.get(site).await;
    let site = site.map_err(|e| e.to_string())?;
    let redis = RedisClients::default().get(redis_queue_url(&site));
    let queue = SiteQueue::new(redis, site.cache.db_name());
    let started = Instant::now();
    let mut told = false;
    loop {
        let running = queue.running(now_ms(runner.state().clock.as_ref())).await;
        let running = running.map_err(|e| e.to_string())?;
        if running == 0 {
            return Ok(());
        }
        if started.elapsed() >= limit {
            out.line(format!(
                "{running} job(s) still running; what they write from now on is not in the backup."
            ));
            return Ok(());
        }
        if !told {
            out.line(format!("Waiting for {running} running job(s)..."));
            told = true;
        }
        tokio::time::sleep(JOB_POLL).await;
    }
}

/// A backup of all tables, also on a retry. The result is the restore point: this backup, or the backup from before the
/// migrate that is not finished. `None` if that backup does not exist.
async fn back_up(
    global: &GlobalOpts,
    runner: &SiteRunner,
    site: &str,
    out: &Output,
) -> Result<Option<PathBuf>, String> {
    let dir = site_dir(runner, site);
    let unfinished = marker::is_unfinished(&dir).map_err(|e| e.to_string())?;
    let first = restore_point(&dir).map_err(|e| e.to_string())?;
    if let Some(first) = &first {
        out.line(format!(
            "The previous migrate is not finished yet. Its restore point stays {first}. The backup below is an extra one of the \
             current DB."
        ));
    } else if unfinished {
        out.line(
            "The previous migrate is not finished yet, and the backup from before that migrate does not exist: the state before \
             the migrate cannot be restored. The backup below holds a DB that is already half migrated.",
        );
    }
    out.line("Backing up...");
    let dump = backup(global, runner, site).await?;
    out.line(format!("Database backup: {}", dump.display()));
    Ok(if unfinished {
        first.map(|first| first.dump)
    } else {
        Some(dump)
    })
}

/// A restore point whose file still exists.
struct RestorePoint {
    /// Absolute path.
    dump: PathBuf,
    /// UTC time at which the file was written.
    at: String,
}

impl Display for RestorePoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (created {})", self.dump.display(), self.at)
    }
}

/// [`marker::restore_point`]. An empty file counts as missing.
fn restore_point(dir: &Path) -> Result<Option<RestorePoint>, ConfigError> {
    let Some(dump) = marker::restore_point(dir)? else {
        return Ok(None);
    };
    let modified = match std::fs::metadata(&dump) {
        Ok(m) if m.is_file() && m.len() > 0 => m.modified(),
        _ => return Ok(None),
    };
    let at = modified.ok().and_then(|at| {
        let t = karat_core::clock::utc_to_zone(at.into(), "UTC").ok()?;
        let (month, day) = (u8::from(t.month()), t.day());
        let (hour, minute) = (t.hour(), t.minute());
        Some(format!(
            "{:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC",
            t.year()
        ))
    });
    Ok(Some(RestorePoint {
        dump: absolute(&dump),
        at: at.unwrap_or_else(|| "at an unknown time".to_owned()),
    }))
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

fn quoted(path: &Path) -> String {
    shlex_quote(&path.to_string_lossy())
}

/// The command to restore `dump` into the site at `site_dir`, ready to paste in a shell from any directory.
fn restore_command(site_dir: &Path, dump: &Path) -> String {
    let site_dir = absolute(site_dir);
    format!(
        "karat --sites {} --site {} --force restore {}",
        quoted(site_dir.parent().unwrap_or(&site_dir)),
        quoted(Path::new(site_dir.file_name().unwrap_or_default())),
        quoted(&absolute(dump))
    )
}

/// How to repeat `restoring`: [`restore_command`] with the original options, except the encryption key, which is not
/// recorded.
pub(super) fn repeat_restore(site_dir: &Path, restoring: &Restoring) -> String {
    let mut command = restore_command(site_dir, &restoring.dump);
    for (option, file) in [
        ("--with-public-files", &restoring.public_files),
        ("--with-private-files", &restoring.private_files),
    ] {
        if let Some(file) = file {
            command.push_str(&format!(" {option} {}", quoted(file)));
        }
    }
    for app in &restoring.install_app {
        command.push_str(&format!(" --install-app {}", shlex_quote(app)));
    }
    format!(
        "`{command}`. If the backup is encrypted, add `--encryption-key`. Only if that restore was cancelled before the old \
         DB was dropped and its content is proven to be still complete: delete {} instead.",
        marker::restore_marker(&absolute(site_dir)).display()
    )
}

/// A site in maintenance. [`Closed::reopen`] or a process signal opens it again, unless its DB has started to change.
struct Closed {
    guard: Guard,
    reopened: mpsc::Receiver<Result<bool, ConfigError>>,
}

impl Closed {
    async fn new(dir: &Path, out: &Output) -> Result<Closed, String> {
        let (dir, out) = (dir.to_owned(), out.clone());
        let (done, reopened) = mpsc::channel();
        let guard = blocking(move || {
            let close = || {
                marker::close_site(&dir).inspect_err(|_| {
                    // The first error is the one reported; repeating the command takes care of the rest.
                    let _ = marker::reopen_site(&dir);
                })
            };
            let cleanup = {
                let dir = dir.clone();
                move || {
                    let _ = done.send(reopen_or_explain(&dir, &out));
                }
            };
            guarded(close, cleanup).map(|((), guard)| guard)
        })
        .await?;
        Ok(Closed { guard, reopened })
    }

    /// `false` if the site stays closed because its migrate is not finished.
    async fn reopen(self) -> Result<bool, String> {
        blocking(move || {
            drop(self.guard);
            match self.reopened.recv() {
                Ok(reopened) => reopened.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            }
        })
        .await
    }
}

fn reopen_or_explain(dir: &Path, out: &Output) -> Result<bool, ConfigError> {
    let reopened = marker::reopen_site(dir)?;
    if !reopened {
        out.line(explain(dir)?);
    }
    Ok(reopened)
}

/// State of a site that stays closed, and the way out.
fn explain(dir: &Path) -> Result<String, ConfigError> {
    let site = dir.file_name().unwrap_or_default().to_string_lossy();
    let unfinished = marker::is_unfinished(dir)?;
    let repeat = "fix the cause, then repeat the same command.";
    let (reason, repeat) = match marker::restoring(dir)? {
        Some(restoring) => (
            "the last restore is not finished, so the DB content may not be intact.",
            repeat_restore(dir, &restoring),
        ),
        None if unfinished => (
            "the migrate is not finished, and the DB has already been changed.",
            repeat.to_owned(),
        ),
        None => (
            "closed by an earlier run that stopped before it opened the site again. The DB is not half migrated.",
            repeat.to_owned(),
        ),
    };
    let mut text =
        format!("Site {site} remains in maintenance mode: {reason}\nTo continue: {repeat}");
    match restore_point(dir)? {
        Some(point) => text.push_str(&format!(
            "\nTo return to the state before the migrate, with the backup created {}: `{}`. Everything written after \
             that time is lost. The DB is then back at the old version, so run the old binary, or fix the problem and \
             migrate again; with this binary the site stays held.",
            point.at,
            restore_command(dir, &point.dump)
        )),
        None if unfinished => text.push_str(
            "\nThere is no backup from before the migrate, so the state before the migrate cannot be restored.",
        ),
        None => {}
    }
    Ok(text)
}

/// Opens a site again that `--all-sites` left closed, after its DB is complete through `karat migrate`. A site that
/// another command holds is left alone. Only `--all-sites` opens it by itself at the end, so the operator is told.
pub(super) async fn reopen_leftover(runner: &SiteRunner, site: &str) -> Result<(), CliError> {
    let dir = site_dir(runner, site);
    if !marker::is_closed_by_migrate(&dir) {
        return Ok(());
    }
    match blocking(move || try_reopen(&dir))
        .await
        .map_err(CliError::Db)?
    {
        Some(true) => {
            print_reopened(site);
            invalidate(runner, site).await.map_err(CliError::Db)?;
        }
        Some(false) => {}
        None => eprintln!(
            "Site {site} is still closed by `karat migrate --all-sites`, and another command is holding it. If the site is not \
             open after that command finishes, run `karat --site {site} migrate` again."
        ),
    }
    Ok(())
}

/// [`marker::reopen_site`] under [`LOCK`]. `None`: the site is still closed and another command holds its lock.
fn try_reopen(dir: &Path) -> Result<Option<bool>, ConfigError> {
    let _lock = match FileLock::acquire(dir, LOCK, Duration::ZERO) {
        Err(ConfigError::LockTimeout { .. }) if marker::is_closed_by_migrate(dir) => {
            return Ok(None);
        }
        Err(ConfigError::LockTimeout { .. }) => return Ok(Some(false)),
        lock => lock?,
    };
    marker::reopen_site(dir).map(Some)
}

fn print_reopened(site: &str) {
    println!(
        "Site {site} reopened: the maintenance mode set by `karat migrate --all-sites` is lifted"
    );
}

/// The site's DB content has been replaced as a whole (`karat restore`, `karat new-site --force`), so what an earlier
/// migrate and restore left behind no longer applies. The caller holds the migrate lock
/// ([`site_lock::ORDER`]).
pub(crate) async fn after_replace(runner: &SiteRunner, site: &str) -> Result<(), CliError> {
    let dir = site_dir(runner, site);
    let closed = marker::is_closed_by_migrate(&dir);
    marker::finish_restore(&dir)?;
    marker::finish(&dir)?;
    marker::reopen_site(&dir)?;
    if closed {
        print_reopened(site);
    }
    announce(runner, site).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    fn global(sites: &Path, args: &[&str]) -> (GlobalOpts, MigrateArgs) {
        let sites = sites.to_str().unwrap();
        let cli = Cli::try_parse_from([&["karat", "--sites", sites], args].concat()).unwrap();
        let Command::Migrate(args) = cli.command else {
            panic!("not migrate");
        };
        (cli.global, args)
    }

    /// Usage errors are rejected before any site is opened.
    #[tokio::test]
    async fn usage() {
        let dir = std::env::temp_dir().join(format!("s18-semua-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (args, message) in [
            (
                &["--site", "a.localhost", "migrate", "--all-sites"][..],
                "--all-sites cannot be used together with --site",
            ),
            (&["migrate", "--all-sites"][..], "no site in"),
        ] {
            let (global, args) = global(&dir, args);
            assert!(args.all_sites);
            let e = migrate_all_sites(&global, args).await.unwrap_err();
            assert!(e.to_string().contains(message), "{e}");
            assert_eq!(e.downcast_ref::<CliError>().unwrap().exit_code(), 2);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let (_, args) = global(&dir, &["--site", "a.localhost", "migrate"]);
        assert!(!args.all_sites);
    }

    /// The printed command can be pasted in a shell from any directory, also if its path has spaces or quotes.
    #[test]
    fn restoring_command() {
        let current = std::env::current_dir().unwrap();
        let relative = Path::new("si tes/a.localhost");
        let got = restore_command(relative, Path::new("/b/it's.sql.gz"));
        let sites = shlex_quote(current.join("si tes").to_str().unwrap());
        let want = format!(
            r#"karat --sites {sites} --site a.localhost --force restore '/b/it'"'"'s.sql.gz'"#
        );
        assert_eq!(got, want);
    }

    /// A site left closed is not opened while another command holds its lock, and that is not kept silent.
    #[test]
    fn closed_site_held_by_another_command() {
        let hash = karat_core::random::generate_hash(10).unwrap();
        let dir = std::env::temp_dir().join(format!("s18-dipegang-{hash}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("site_config.json"), "{}").unwrap();
        marker::close_site(&dir).unwrap();

        let held = FileLock::acquire(&dir, LOCK, Duration::ZERO).unwrap();
        assert_eq!(try_reopen(&dir).unwrap(), None);
        assert!(marker::is_closed_by_migrate(&dir));
        // `--all-sites` opens it by itself before it releases the lock.
        marker::reopen_site(&dir).unwrap();
        assert_eq!(try_reopen(&dir).unwrap(), Some(false));
        marker::close_site(&dir).unwrap();
        drop(held);

        assert_eq!(try_reopen(&dir).unwrap(), Some(true));
        assert!(!marker::is_closed_by_migrate(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An empty backup is not a restore point, and the explanation states the real situation.
    #[test]
    fn closed_site_explanation() {
        let hash = karat_core::random::generate_hash(10).unwrap();
        let root = std::env::temp_dir().join(format!("s18-penjelasan-{hash}"));
        let dir = root.join("a.localhost");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("site_config.json"), "{}").unwrap();
        let dump = dir.join("b.sql.gz");
        std::fs::write(&dump, "isi").unwrap();
        let recover = restore_command(&dir, &dump);

        marker::close_site(&dir).unwrap();
        let text = explain(&dir).unwrap();
        assert!(text.contains("The DB is not half"), "{text}");
        assert!(!text.contains("restore"), "{text}");

        marker::begin(&dir, Some(&dump)).unwrap();
        let text = explain(&dir).unwrap();
        assert!(text.contains("the DB has already been changed"), "{text}");
        assert!(text.contains(&recover), "{text}");
        let point = restore_point(&dir).unwrap().unwrap();
        assert_eq!(point.dump, dump);
        assert!(point.at.ends_with(" UTC"), "{}", point.at);

        std::fs::write(&dump, "").unwrap();
        assert!(restore_point(&dir).unwrap().is_none());
        let text = explain(&dir).unwrap();
        assert!(text.contains("cannot be restored"), "{text}");
        assert!(!text.contains(&recover), "{text}");

        // The repeated restore has all its options, and the condition for deleting its marker is named.
        let restoring = Restoring {
            dump: root.join("lain.sql"),
            public_files: Some("/b/it's.tar".into()),
            private_files: Some("/b/p.tar".into()),
            install_app: vec!["foo".to_owned(), "bar".to_owned()],
            enable_scheduler: false,
        };
        marker::begin_restore(&dir, &restoring).unwrap();
        let text = explain(&dir).unwrap();
        let rerun = format!(
            r#"`{} --with-public-files '/b/it'"'"'s.tar' --with-private-files /b/p.tar --install-app foo --install-app bar`"#,
            restore_command(&dir, &restoring.dump)
        );
        let marker = marker::restore_marker(&dir).display().to_string();
        for want in [
            "the last restore is not finished",
            rerun.as_str(),
            "--encryption-key",
            "proven to be still complete",
            marker.as_str(),
        ] {
            assert!(text.contains(want), "{want}\n{text}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
