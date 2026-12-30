//! `utils/backups.py:scheduled_backup`/`new_backup` for one site outside the `karat backup` command: used by `karat
//! drop-site` (`ignore_files=False, ignore_conf=True, force=True, verbose=True`, then `print_summary`) and the job
//! `backup_files_and_notify_user` (`backup(with_files=True)` = `scheduled_backup(ignore_files=False, force=True)`).
//!
//! The steps are the same as in `karat backup` (S21, [`crate::backup`]): `delete_temp_backups()` and then
//! `BackupGenerator` (`get_backup(force=True)`), with a rollback of the files already created on failure.

use crate::backup::{
    BackupArgs, BackupDone, BackupError, BackupGenerator, SiteInfo, Stamp, delete_temp_backups,
    frappe_version,
};
use crate::{CliError, GlobalOpts};
use karat_core::{Ctx, FrappeError, FrappeResult};
use std::path::{Path, PathBuf};

/// `Stamp` from the naive time that `karat_core::clock::utc_to_zone` gives.
macro_rules! stamp {
    ($t:expr) => {{
        let t = $t;
        Stamp {
            year: t.year(),
            month: u8::from(t.month()),
            day: t.day(),
            hour: t.hour(),
            minute: t.minute(),
            second: t.second(),
            micro: t.microsecond(),
        }
    }};
}

/// Input of `BackupGenerator` from the site DB (`frappe.connect()`): tables, `encrypt_backup`, the current time in the
/// System Settings time zone.
pub async fn site_info(ctx: &mut Ctx) -> FrappeResult<SiteInfo> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select table_name as name from information_schema.tables where table_schema = database()",
        &[],
    )
    .await
    .map_err(FrappeError::internal)?;
    let tables = rows
        .iter()
        .filter_map(|r| r.get("name").and_then(karat_core::Value::as_str))
        .map(str::to_owned)
        .collect();
    let now = ctx.now()?;
    Ok(SiteInfo {
        tables,
        encrypt_backup: ctx.system_settings.truthy("encrypt_backup"),
        timestamp: stamp!(now).ts(),
        time_zone: ctx.system_settings.time_zone().to_owned(),
    })
}

/// `frappe.utils.now()` in time zone `tz` from the clock `clock` (title of the `print_summary` summary).
pub fn now_str(clock: &dyn karat_core::clock::Clock, tz: &str) -> String {
    karat_core::clock::utc_to_zone(clock.now_utc(), tz)
        .map(|t| stamp!(t).now_str())
        .unwrap_or_default()
}

/// One backup of a site (blocking; call it through `spawn_blocking`).
pub struct Job {
    pub args: BackupArgs,
    pub verbose: bool,
    pub site: String,
    pub sites_dir: PathBuf,
    pub conf: karat_core::config::SiteConfig,
    pub info: SiteInfo,
    pub version: String,
    pub now_unix: i64,
}

impl Job {
    /// `delete_temp_backups()` + `BackupGenerator.get_backup(force=True)`; rollback on failure.
    pub fn run(&self) -> Result<BackupDone, BackupError> {
        delete_temp_backups(&self.sites_dir.join(&self.site), &self.conf, self.now_unix)?;
        let mut g = BackupGenerator::new(
            &self.args,
            self.verbose,
            &self.site,
            &self.sites_dir,
            &self.conf,
            &self.info,
            &self.version,
        );
        let out = g.run();
        if out.is_err() && !matches!(out, Err(BackupError::Exit(_))) {
            g.rollback();
        }
        out
    }
}

/// Runs a [`Job`] on a blocking thread.
pub async fn run_blocking(job: Job) -> Result<BackupDone, BackupError> {
    tokio::task::spawn_blocking(move || job.run())
        .await
        .map_err(|e| BackupError::Cli(CliError::CommandFailed(e.to_string())))?
}

/// A fresh site config from disk (not the 60-second cache of `karat_db::Sites`).
pub fn fresh_conf(sites: &Path, site: &str) -> Result<karat_core::config::SiteConfig, CliError> {
    karat_core::config::site_config(sites, Some(site)).map_err(CliError::Config)
}

/// The frappe version (backup header).
pub fn version_of(opts: &GlobalOpts) -> Result<String, CliError> {
    frappe_version(&crate::app_config::app_files(opts))
}
