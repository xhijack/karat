//! `utils/backups.py:scheduled_backup`/`new_backup` untuk satu site di luar perintah `karat backup`: dipakai `karat
//! drop-site` (`ignore_files=False, ignore_conf=True, force=True, verbose=True`, lalu `print_summary`) dan job
//! `backup_files_and_notify_user` (`backup(with_files=True)` = `scheduled_backup(ignore_files=False, force=True)`).
//!
//! Langkah sama dengan `karat backup` (S21, [`crate::backup`]): `delete_temp_backups()` lalu `BackupGenerator`
//! (`get_backup(force=True)`), rollback berkas yang sudah dibuat bila gagal.

use crate::backup::{
    BackupArgs, BackupDone, BackupError, BackupGenerator, SiteInfo, Stamp, backup_dir,
    delete_temp_backups, frappe_version,
};
use crate::{CliError, GlobalOpts};
use karat_core::{Ctx, FrappeError, FrappeResult};
use std::path::{Path, PathBuf};

/// `Stamp` dari waktu naive hasil `karat_core::clock::utc_to_zone`.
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

/// Masukan `BackupGenerator` dari DB site (`frappe.connect()`): tabel, `encrypt_backup`, waktu sekarang zona System
/// Settings.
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

/// `frappe.utils.now()` zona `tz` dari jam `clock` (judul ringkasan `print_summary`).
pub fn now_str(clock: &dyn karat_core::clock::Clock, tz: &str) -> String {
    karat_core::clock::utc_to_zone(clock.now_utc(), tz)
        .map(|t| stamp!(t).now_str())
        .unwrap_or_default()
}

/// Satu backup site (blocking; panggil lewat `spawn_blocking`).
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
    /// `delete_temp_backups()` + `BackupGenerator.get_backup(force=True)`; rollback bila gagal.
    pub fn run(&self) -> Result<BackupDone, BackupError> {
        delete_temp_backups(
            &backup_dir(&self.sites_dir.join(&self.site), &self.conf),
            &self.conf,
            self.now_unix,
        )?;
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

/// Jalankan [`Job`] di thread blocking.
pub async fn run_blocking(job: Job) -> Result<BackupDone, BackupError> {
    tokio::task::spawn_blocking(move || job.run())
        .await
        .map_err(|e| BackupError::Cli(CliError::CommandFailed(e.to_string())))?
}

/// Config site segar dari disk (bukan cache 60 detik `karat_db::Sites`).
pub fn fresh_conf(sites: &Path, site: &str) -> Result<karat_core::config::SiteConfig, CliError> {
    karat_core::config::site_config(sites, Some(site)).map_err(CliError::Config)
}

/// Versi frappe dari `opts.apps` (header backup).
pub fn version_of(opts: &GlobalOpts) -> Result<String, CliError> {
    frappe_version(&opts.apps)
}
