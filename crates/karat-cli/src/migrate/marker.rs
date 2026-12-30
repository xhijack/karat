//! State of migrate and restore in the site directory, so that it survives if the process dies (K-M6-45 a, FR-CLI-11).
//!
//! - [`UNFINISHED`]: the DB may already have been changed by a migrate that is not finished. Holds the backup that
//!   `--all-sites` made before the first migrate started, if any: the only restore point, so an existing file is never
//!   overwritten. Written after the `bench_migrate` lock is taken, deleted after `tearDown` succeeds or after the DB
//!   content has been replaced as a whole. `bench migrate` does not know it: after that run `karat --site <s> migrate`
//!   once, which changes nothing.
//! - [`RESTORING`]: `karat restore` is about to drop or has dropped the old DB, and has not finished filling it. Holds
//!   what is needed to repeat it ([`Restoring`]). Migrate cannot repair this, so only `karat restore` or
//!   `karat new-site --force` deletes it.
//! - [`PREVIOUS`]: the values of `maintenance_mode` and `pause_scheduler` before `migrate --all-sites` set both to 1. A
//!   retry after a failure uses its content, not the config that has already changed.
//!
//! While [`UNFINISHED`] or [`RESTORING`] exists, `karat serve` holds the site ([`karat_core::patch_state::Lag`]) and
//! backup retention deletes nothing. The site is only opened again if [`UNFINISHED`] does not exist ([`reopen_site`]).

use karat_core::config::{ConfigError, update_site_config};
use karat_core::json::as_json;
use serde_json::{Map, Value as Json};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const UNFINISHED: &str = "migrate_unfinished";
const RESTORING: &str = "restore_unfinished.json";
const PREVIOUS: &str = "migrate_previous.json";
const MAINTENANCE: &str = "maintenance_mode";
/// The `site_config.json` keys that `--all-sites` writes.
const KEYS: [&str; 2] = [MAINTENANCE, "pause_scheduler"];
/// Key of [`UNFINISHED`]: the backup path, relative to the site directory if it is inside it.
const BACKUP: &str = "backup";
/// Key of [`RESTORING`].
const DUMP: &str = "dump";
const PUBLIC_FILES: &str = "with_public_files";
const PRIVATE_FILES: &str = "with_private_files";
const INSTALL_APP: &str = "install_app";
const ENABLE_SCHEDULER: &str = "enable_scheduler";

type Object = Map<String, Json>;

fn io_error(path: &Path) -> impl Fn(std::io::Error) -> ConfigError + '_ {
    move |source| ConfigError::Write {
        path: path.to_owned(),
        source,
    }
}

/// Writes `path` all the way to disk: the file content is never half written, and is not lost if the machine dies after
/// it.
fn write_synced(path: &Path, text: &str) -> Result<(), ConfigError> {
    let tmp = path.with_extension("tmp");
    let mut file = File::create(&tmp).map_err(io_error(&tmp))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(io_error(&tmp))?;
    std::fs::rename(&tmp, path).map_err(io_error(path))?;
    sync_parent(path)
}

fn sync(path: &Path) -> Result<(), ConfigError> {
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(io_error(path))
}

fn sync_parent(path: &Path) -> Result<(), ConfigError> {
    path.parent().map_or(Ok(()), sync)
}

fn exists(path: PathBuf) -> Result<bool, ConfigError> {
    path.try_exists()
        .map_err(|source| ConfigError::Io { path, source })
}

/// Deletes `path` all the way to disk: a marker that comes back after the machine dies would hold a site that is
/// already complete. A failed `fsync` is only logged, because the work it marked is done.
fn remove(path: &Path) -> Result<(), ConfigError> {
    match std::fs::remove_file(path) {
        Ok(()) => {
            if let Err(e) = sync_parent(path) {
                tracing::warn!(path = %path.display(), error = %e, "the removal may not have reached the disk");
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error(path)(e)),
    }
}

/// The JSON object at `path`; `None` if the file does not exist.
fn read_object(path: &Path) -> Result<Option<Object>, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    match serde_json::from_str(&text) {
        Ok(Json::Object(object)) => Ok(Some(object)),
        Ok(_) => Err(ConfigError::NotObject {
            path: path.to_owned(),
        }),
        Err(source) => Err(ConfigError::Invalid {
            path: path.to_owned(),
            source,
        }),
    }
}

fn site_config(site_dir: &Path) -> Result<Object, ConfigError> {
    Ok(read_object(&site_dir.join("site_config.json"))?.unwrap_or_default())
}

/// `key` still has the value that [`close_site`] wrote.
fn is_closed(config: &Object, key: &str) -> bool {
    config.get(key).is_some_and(|v| *v == 1)
}

/// Migrate is about to change the DB. `backup` was made before that, and is already on disk before the marker is
/// written. An existing marker is left alone: the DB has been changing since the migrate that wrote it.
pub fn begin(site_dir: &Path, backup: Option<&Path>) -> Result<(), ConfigError> {
    if is_unfinished(site_dir)? {
        return Ok(());
    }
    let mut marker = Object::new();
    if let Some(dump) = backup {
        let absolute = |p: &Path| std::fs::canonicalize(p).map_err(io_error(p));
        let dump = absolute(dump)?;
        sync(&dump)?;
        sync_parent(&dump)?;
        let relative = dump.strip_prefix(absolute(site_dir)?).unwrap_or(&dump);
        let relative = relative.to_string_lossy().into_owned();
        marker.insert(BACKUP.to_owned(), relative.into());
    }
    write_synced(&site_dir.join(UNFINISHED), &as_json(&Json::Object(marker)))
}

/// The DB is complete.
pub fn finish(site_dir: &Path) -> Result<(), ConfigError> {
    remove(&site_dir.join(UNFINISHED))
}

/// A migrate has started and is not finished. An unreadable marker is an error, not `false`.
pub fn is_unfinished(site_dir: &Path) -> Result<bool, ConfigError> {
    exists(site_dir.join(UNFINISHED))
}

/// The backup made before that unfinished migrate started. `None` if no migrate was left behind or
/// its backup was not recorded. The file itself may be gone.
pub fn restore_point(site_dir: &Path) -> Result<Option<PathBuf>, ConfigError> {
    let marker = read_object(&site_dir.join(UNFINISHED))?;
    Ok(marker
        .as_ref()
        .and_then(|m| m.get(BACKUP))
        .and_then(Json::as_str)
        .map(|backup| site_dir.join(backup)))
}

/// A `karat restore` that is not finished. Its encryption key is never stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restoring {
    pub dump: PathBuf,
    /// `--with-public-files`, `--with-private-files`, and `--install-app`.
    pub public_files: Option<PathBuf>,
    pub private_files: Option<PathBuf>,
    pub install_app: Vec<String>,
    /// Value from before the old DB was dropped; a retry can no longer read it from the DB.
    pub enable_scheduler: bool,
}

/// The old DB is about to be dropped.
pub fn begin_restore(site_dir: &Path, restoring: &Restoring) -> Result<(), ConfigError> {
    let text = |file: &Option<PathBuf>| file.as_ref().map(|f| f.to_string_lossy().into_owned());
    let marker = serde_json::json!({
        DUMP: restoring.dump.to_string_lossy(),
        PUBLIC_FILES: text(&restoring.public_files),
        PRIVATE_FILES: text(&restoring.private_files),
        INSTALL_APP: restoring.install_app,
        ENABLE_SCHEDULER: restoring.enable_scheduler,
    });
    write_synced(&restore_marker(site_dir), &as_json(&marker))
}

/// The DB content is whole, or the old DB turned out not to be dropped.
pub fn finish_restore(site_dir: &Path) -> Result<(), ConfigError> {
    remove(&restore_marker(site_dir))
}

pub fn restoring(site_dir: &Path) -> Result<Option<Restoring>, ConfigError> {
    let Some(marker) = read_object(&restore_marker(site_dir))? else {
        return Ok(None);
    };
    let file = |key: &str| marker.get(key).and_then(Json::as_str).map(PathBuf::from);
    let apps = marker.get(INSTALL_APP).and_then(Json::as_array);
    Ok(Some(Restoring {
        dump: file(DUMP).unwrap_or_default(),
        public_files: file(PUBLIC_FILES),
        private_files: file(PRIVATE_FILES),
        install_app: apps
            .into_iter()
            .flatten()
            .filter_map(|app| app.as_str().map(str::to_owned))
            .collect(),
        enable_scheduler: marker.get(ENABLE_SCHEDULER) == Some(&Json::Bool(true)),
    }))
}

/// The file that [`begin_restore`] writes.
pub fn restore_marker(site_dir: &Path) -> PathBuf {
    site_dir.join(RESTORING)
}

/// Any backup file may be the only intact copy of the data.
pub fn keeps_backups(site_dir: &Path) -> Result<bool, ConfigError> {
    Ok(is_unfinished(site_dir)? || exists(restore_marker(site_dir))?)
}

/// Turns on maintenance and pauses the scheduler, after the old values are stored. A value of 1 left by an earlier run
/// is not read as the operator's wish; this is decided per key, because the two keys are written separately.
pub fn close_site(site_dir: &Path) -> Result<(), ConfigError> {
    let path = site_dir.join(PREVIOUS);
    let config = site_config(site_dir)?;
    let saved = read_object(&path)?;
    let mut previous = Object::new();
    for key in KEYS {
        let source = match &saved {
            Some(saved) if is_closed(&config, key) => saved,
            _ => &config,
        };
        if let Some(value) = source.get(key) {
            previous.insert(key.to_owned(), value.clone());
        }
    }
    write_synced(&path, &as_json(&Json::Object(previous)))?;
    for key in KEYS {
        update_site_config(site_dir, key, Json::from(1))?;
    }
    Ok(())
}

/// Restores the config that [`close_site`] changed, unless the site's migrate is not finished (`false`). A key that the
/// operator has changed since then is left alone.
pub fn reopen_site(site_dir: &Path) -> Result<bool, ConfigError> {
    if is_unfinished(site_dir)? {
        return Ok(false);
    }
    let path = site_dir.join(PREVIOUS);
    let Some(previous) = read_object(&path)? else {
        return Ok(true);
    };
    let config = site_config(site_dir)?;
    for key in KEYS {
        if is_closed(&config, key) {
            // `installer.py:_update_config_file`: `"None"` deletes the key.
            let value = previous.get(key).cloned();
            update_site_config(site_dir, key, value.unwrap_or_else(|| "None".into()))?;
        }
    }
    remove(&path)?;
    Ok(true)
}

/// The `site_config.json` content as it would be after [`reopen_site`]; `None` if `--all-sites` did not close the site.
pub fn reopened_config(site_dir: &Path) -> Result<Option<String>, ConfigError> {
    let Some(previous) = read_object(&site_dir.join(PREVIOUS))? else {
        return Ok(None);
    };
    let mut config = site_config(site_dir)?;
    for key in KEYS {
        if is_closed(&config, key) {
            match previous.get(key) {
                Some(value) => config.insert(key.to_owned(), value.clone()),
                None => config.shift_remove(key),
            };
        }
    }
    Ok(Some(as_json(&Json::Object(config))))
}

/// There is config that [`reopen_site`] has not restored yet.
pub fn is_closed_by_migrate(site_dir: &Path) -> bool {
    site_dir.join(PREVIOUS).exists()
}

/// `--all-sites` closed the site, and the operator has not opened it by hand.
pub fn is_in_maintenance(site_dir: &Path) -> Result<bool, ConfigError> {
    Ok(is_closed_by_migrate(site_dir) && is_closed(&site_config(site_dir)?, MAINTENANCE))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    /// A temporary site directory with the given `site_config.json` content.
    struct Site(PathBuf);

    impl Site {
        fn new(config: Json) -> Self {
            let hash = karat_core::random::generate_hash(10).unwrap();
            let dir = std::env::temp_dir().join(format!("s18-marker-{hash}"));
            std::fs::create_dir_all(dir.join("private/backups")).unwrap();
            let site = Site(dir);
            site.set(config);
            site
        }
        fn set(&self, config: Json) {
            std::fs::write(self.0.join("site_config.json"), config.to_string()).unwrap();
        }
        fn config(&self) -> Json {
            Json::Object(site_config(&self.0).unwrap())
        }
        fn dump(&self, name: &str) -> PathBuf {
            let path = self.0.join("private/backups").join(name);
            std::fs::write(&path, name).unwrap();
            path
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("migrate_") || n.starts_with("restore_"))
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Site {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The operator's values come back exactly: a missing key, `0`, `true`, and `1`.
    #[test]
    fn operator_values_are_restored() {
        for prior in [
            json!({"db_name": "x"}),
            json!({"db_name": "x", "maintenance_mode": 0, "pause_scheduler": 0}),
            json!({"db_name": "x", "pause_scheduler": true}),
            json!({"db_name": "x", "maintenance_mode": 1}),
        ] {
            let site = Site::new(prior.clone());
            close_site(&site.0).unwrap();
            assert_eq!(site.config()["maintenance_mode"], 1, "{prior}");
            assert_eq!(site.config()["pause_scheduler"], 1, "{prior}");
            assert!(is_closed_by_migrate(&site.0));
            assert!(reopen_site(&site.0).unwrap());
            assert_eq!(site.config(), prior);
            assert!(site.names().is_empty(), "{:?}", site.names());
        }
    }

    /// A site with an unfinished migrate is not opened, and the retry remembers the values from before the first run.
    #[test]
    fn unfinished_migrate_holds_site() {
        let prior = json!({"db_name": "x", "pause_scheduler": 0});
        let site = Site::new(prior.clone());
        close_site(&site.0).unwrap();
        begin(&site.0, None).unwrap();
        assert!(!reopen_site(&site.0).unwrap());
        assert_eq!(site.config()["maintenance_mode"], 1);

        close_site(&site.0).unwrap();
        finish(&site.0).unwrap();
        assert!(reopen_site(&site.0).unwrap());
        assert_eq!(site.config(), prior);
        // With nothing left behind, neither of them does anything.
        finish(&site.0).unwrap();
        assert!(reopen_site(&site.0).unwrap());
        assert_eq!(site.config(), prior);
    }

    /// The process dies in every gap between the writes: a retry still finds the operator's values.
    #[test]
    fn process_dies_between_two_keys() {
        let prior = json!({"db_name": "x"});
        for (maintenance, pause) in [(false, false), (true, false), (false, true), (true, true)] {
            let site = Site::new(prior.clone());
            close_site(&site.0).unwrap();
            let mut interrupted = prior.clone();
            for (key, written) in [
                ("maintenance_mode", maintenance),
                ("pause_scheduler", pause),
            ] {
                if written {
                    interrupted[key] = json!(1);
                }
            }
            site.set(interrupted.clone());
            close_site(&site.0).unwrap();
            assert!(reopen_site(&site.0).unwrap());
            assert_eq!(site.config(), prior, "{interrupted}");
        }
    }

    /// If the operator opens the site by hand after a failure, the old values do not overwrite that.
    #[test]
    fn operator_changes_are_left_alone() {
        let site = Site::new(json!({"db_name": "x", "maintenance_mode": 1}));
        close_site(&site.0).unwrap();
        site.set(json!({"db_name": "x", "maintenance_mode": 0, "pause_scheduler": 1}));
        assert!(reopen_site(&site.0).unwrap());
        assert_eq!(
            site.config(),
            json!({"db_name": "x", "maintenance_mode": 0})
        );
    }

    /// The restore point is the backup from before the first migrate, and only while that migrate is not finished.
    #[test]
    fn restore_point_cases() {
        let site = Site::new(json!({"db_name": "x"}));
        let (first, second) = (site.dump("1.sql.gz"), site.dump("2.sql.gz"));
        assert_eq!(restore_point(&site.0).unwrap(), None);
        assert!(!keeps_backups(&site.0).unwrap());
        begin(&site.0, Some(&first)).unwrap();
        begin(&site.0, Some(&second)).unwrap();
        begin(&site.0, None).unwrap();
        let recorded = restore_point(&site.0).unwrap().unwrap();
        assert_eq!(std::fs::read(&recorded).unwrap(), b"1.sql.gz");
        assert_eq!(recorded, first);
        assert!(keeps_backups(&site.0).unwrap());

        // Migrate finished: that backup is not the restore point of the next run.
        finish(&site.0).unwrap();
        assert!(!keeps_backups(&site.0).unwrap());
        begin(&site.0, None).unwrap();
        assert_eq!(restore_point(&site.0).unwrap(), None);
        assert!(is_unfinished(&site.0).unwrap());
        assert!(!is_closed_by_migrate(&site.0));
    }

    /// A backup that cannot be confirmed on disk never becomes a restore point: `fsync` on `/dev/null` answers
    /// EINVAL, and a directory without read permission cannot be opened for `fsync`.
    #[test]
    fn backup_reaches_disk_before_marker() {
        use std::os::unix::fs::PermissionsExt;
        let site = Site::new(json!({"db_name": "x"}));
        assert!(begin(&site.0, Some(Path::new("/dev/null"))).is_err());
        assert!(site.names().is_empty(), "{:?}", site.names());

        let dump = site.dump("1.sql.gz");
        let dir = dump.parent().unwrap();
        let mode = |mode| {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o300);
        if File::open(dir).is_err() {
            let rejected = begin(&site.0, Some(&dump));
            mode(0o700);
            assert!(rejected.is_err());
            assert!(site.names().is_empty(), "{:?}", site.names());
        } else {
            eprintln!("directory permissions have no effect (root?); this part is skipped");
        }
        mode(0o700);
        begin(&site.0, Some(&dump)).unwrap();
    }

    /// The deletion of a marker is confirmed on disk. If it cannot be confirmed that is only logged: the work is done.
    #[test]
    fn marker_removal_reaches_disk() {
        use std::os::unix::fs::PermissionsExt;
        let site = Site::new(json!({"db_name": "x"}));
        let mode = |mode| {
            std::fs::set_permissions(&site.0, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let log = site.0.join("log");
        let subscriber = tracing_subscriber::fmt()
            .with_writer(File::create(&log).unwrap())
            .finish();
        begin(&site.0, None).unwrap();
        mode(0o300);
        let observed = File::open(&site.0).is_ok();
        let outcome = tracing::subscriber::with_default(subscriber, || finish(&site.0));
        mode(0o700);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(site.names().is_empty(), "{:?}", site.names());
        if observed {
            eprintln!("directory permissions have no effect (root?); this part is skipped");
            return;
        }
        let log = std::fs::read_to_string(&log).unwrap();
        assert!(log.contains("may not have reached the disk"), "{log}");
    }

    /// An interrupted restore: its marker survives a migrate, and the retry finds the original options and scheduler
    /// value.
    #[test]
    fn unfinished_restore() {
        let site = Site::new(json!({"db_name": "x"}));
        assert_eq!(restoring(&site.0).unwrap(), None);
        for enable_scheduler in [true, false] {
            let dump = site.dump("1.sql.gz");
            let prior = Restoring {
                dump,
                public_files: Some("/b/files.tar".into()),
                private_files: (!enable_scheduler).then(|| "/b/private-files.tar".into()),
                install_app: vec!["foo".to_owned(), "bar".to_owned()],
                enable_scheduler,
            };
            begin_restore(&site.0, &prior).unwrap();
            assert_eq!(restoring(&site.0).unwrap(), Some(prior));
        }
        assert!(keeps_backups(&site.0).unwrap());
        begin(&site.0, None).unwrap();
        finish(&site.0).unwrap();
        assert!(keeps_backups(&site.0).unwrap());
        finish_restore(&site.0).unwrap();
        assert!(!keeps_backups(&site.0).unwrap());
    }

    /// A site closed by `--all-sites` is held until the operator writes `maintenance_mode` by hand.
    #[test]
    fn maintenance_owned_by_migrate() {
        let site = Site::new(json!({"db_name": "x", "maintenance_mode": 1}));
        assert!(!is_in_maintenance(&site.0).unwrap());
        close_site(&site.0).unwrap();
        assert!(is_in_maintenance(&site.0).unwrap());
        update_site_config(&site.0, MAINTENANCE, json!(0)).unwrap();
        assert!(!is_in_maintenance(&site.0).unwrap());
    }

    /// The config copy in a backup holds the operator's values, not the values that `--all-sites` wrote.
    #[test]
    fn config_for_backup() {
        for prior in [
            json!({"db_name": "x"}),
            json!({"db_name": "x", "maintenance_mode": 0, "pause_scheduler": 1}),
        ] {
            let site = Site::new(prior.clone());
            assert_eq!(reopened_config(&site.0).unwrap(), None);
            close_site(&site.0).unwrap();
            let text = reopened_config(&site.0).unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Json>(&text).unwrap(), prior);
            assert_eq!(site.config()["maintenance_mode"], 1);
        }
    }

    /// A corrupt record stops the command, it is not treated as empty.
    #[test]
    fn corrupt_record_is_an_error() {
        let site = Site::new(json!({"db_name": "x"}));
        std::fs::write(site.0.join(PREVIOUS), "[]").unwrap();
        assert!(close_site(&site.0).is_err());
        assert!(reopen_site(&site.0).is_err());
        assert_eq!(site.config(), json!({"db_name": "x"}));
        std::fs::write(site.0.join(UNFINISHED), "[]").unwrap();
        std::fs::write(site.0.join(RESTORING), "[]").unwrap();
        assert!(restore_point(&site.0).is_err());
        assert!(restoring(&site.0).is_err());
        assert!(keeps_backups(&site.0).unwrap());
    }
}
