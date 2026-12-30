//! Site file locks (`locks/<name>.lock`, `frappe/utils/synchronization.py:filelock`) of the commands that change one
//! site.
//!
//! [`ORDER`] is the only order for taking them. Every command takes its own lock and then all locks after it.
//! So two commands never run together on one site and never wait for each other, and a lock that
//! cannot be taken shows which command holds it ([`Refused`]). Upstream only takes the command's own lock
//! (DEV-88 i); the lock names are the same, so a bench on the same sites directory both blocks and is blocked.
//!
//! - `uninstall-app` waits for the confirmation with only its first lock, so that an unanswered question does not hold
//!   up a release. `--dry-run` does not take the others.
//! - `migrate --all-sites` takes its first lock itself, and `SiteMigration` inside it takes `bench_migrate`.
//! - A lock cannot be taken twice, not even by the same process. The functions in [`crate::install`] therefore take no
//!   locks: `new-site` and `restore` call them while holding all of them.
//! - `site_config` (`karat_core::config::update_site_config`) is taken briefly inside all of this, and its holder takes
//!   no other lock. `partial-restore` takes no lock at all, the same as bench.

use crate::CliError;
use karat_core::config::{ConfigError, FileLock};
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) const RESTORE: &str = "site_restore";
pub(crate) const NEW_SITE: &str = "bench_new_site";
pub(crate) const UNINSTALL_APP: &str = "uninstall_app";
pub(crate) const INSTALL_APP: &str = "install_app";
pub(crate) const MIGRATE_ALL_SITES: &str = "migrate_all_sites";
pub(crate) const MIGRATE: &str = "bench_migrate";

/// The order of taking them, and the commands whose first lock it is.
pub(crate) const ORDER: [(&str, &str); 6] = [
    (RESTORE, "`karat restore`"),
    (NEW_SITE, "`karat new-site`"),
    (UNINSTALL_APP, "`karat uninstall-app`"),
    (
        INSTALL_APP,
        "`karat install-app` or `karat remove-from-installed-apps`",
    ),
    (MIGRATE_ALL_SITES, "`karat migrate --all-sites`"),
    (MIGRATE, "`karat migrate`"),
];

/// A lock that could not be taken.
#[derive(Debug)]
pub(crate) struct Refused {
    pub(crate) error: ConfigError,
    site: String,
    /// The part of [`ORDER`] of the commands that may be running; empty if the failure is not because another process
    /// holds it.
    by: Vec<(&'static str, &'static str)>,
}

impl Refused {
    /// The holder is replacing the whole site DB, so an Error Log cannot be written.
    pub(crate) fn replaces_db(&self) -> bool {
        self.by
            .iter()
            .any(|(name, _)| matches!(*name, RESTORE | NEW_SITE))
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.error {
            ConfigError::LockTimeout { lock_name, .. } => {
                let commands: Vec<&str> = self.by.iter().map(|(_, command)| *command).collect();
                write!(
                    f,
                    "site {} is busy with {} (lock {lock_name}). Wait until it finishes, then repeat this command",
                    self.site,
                    commands.join(" or ")
                )
            }
            error => write!(f, "{error}"),
        }
    }
}

impl From<Refused> for CliError {
    fn from(e: Refused) -> Self {
        if e.by.is_empty() {
            CliError::Config(e.error)
        } else {
            CliError::Db(e.to_string())
        }
    }
}

/// The locks that one command holds on one site. All its functions are blocking.
#[derive(Debug, Default)]
pub(crate) struct SiteLocks {
    site_dir: PathBuf,
    /// Index in [`ORDER`] with its lock.
    held: Vec<(usize, FileLock)>,
}

impl SiteLocks {
    pub(crate) fn new(site_dir: &Path) -> Self {
        Self {
            site_dir: site_dir.to_owned(),
            held: Vec::new(),
        }
    }

    /// `first` and all locks after it, each waited for at most `wait`.
    pub(crate) fn from(site_dir: &Path, first: &str, wait: Duration) -> Result<Self, Refused> {
        let mut locks = Self::new(site_dir);
        locks.take(first, wait)?;
        locks.take_rest(wait)?;
        Ok(locks)
    }

    /// Takes `name`: the first lock of this command, or the one right after its last lock.
    pub(crate) fn take(&mut self, name: &str, wait: Duration) -> Result<(), Refused> {
        let index = ORDER.iter().position(|(lock, _)| *lock == name);
        self.take_at(index.unwrap_or_default(), wait)
    }

    /// Takes all locks after the last one held.
    pub(crate) fn take_rest(&mut self, wait: Duration) -> Result<(), Refused> {
        let next = self.held.last().map_or(0, |(last, _)| last + 1);
        (next..ORDER.len()).try_for_each(|index| self.take_at(index, wait))
    }

    fn take_at(&mut self, index: usize, wait: Duration) -> Result<(), Refused> {
        debug_assert!(self.held.last().is_none_or(|(last, _)| last + 1 == index));
        let (name, _) = ORDER[index];
        match FileLock::acquire(&self.site_dir, name, wait) {
            Ok(lock) => {
                self.held.push((index, lock));
                Ok(())
            }
            Err(error) => Err(Refused {
                by: match error {
                    ConfigError::LockTimeout { .. } => self.running(index),
                    _ => Vec::new(),
                },
                site: self
                    .site_dir
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                error,
            }),
        }
    }

    /// The commands that may hold [`ORDER`] number `index`. If this command already holds the lock before it, the
    /// holder must have started at that lock. If not, the holder may have started earlier. An `uninstall-app` that
    /// waits for the confirmation only holds its first lock, so behind it another command may be running, and all of
    /// them are named.
    fn running(&self, index: usize) -> Vec<(&'static str, &'static str)> {
        let earlier = if self.held.is_empty() { index } else { 0 };
        let busy = |name: &str| {
            let probe = FileLock::acquire(&self.site_dir, name, Duration::ZERO);
            matches!(probe, Err(ConfigError::LockTimeout { .. }))
        };
        let first = (0..earlier)
            .find(|earlier| busy(ORDER[*earlier].0))
            .unwrap_or(index);
        let last = if ORDER[first].0 == UNINSTALL_APP {
            index
        } else {
            first
        };
        ORDER[first..=last].to_vec()
    }
}

/// Released from the back: a command waiting for the first lock must not get it while the rest is still held.
impl Drop for SiteLocks {
    fn drop(&mut self) {
        while self.held.pop().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Every pair of commands refuses each other, and the message names the one that is running.
    #[test]
    fn commands_reject_each_other() {
        let hash = karat_core::random::generate_hash(8).unwrap();
        let dir = std::env::temp_dir().join(format!("s16-kunci-{hash}/a.localhost"));
        let start = |first| SiteLocks::from(&dir, first, Duration::ZERO);
        for (holder, command) in ORDER {
            let held = start(holder).unwrap();
            for (second, _) in ORDER {
                let rejected = start(second).unwrap_err();
                let message = rejected.to_string();
                // `uninstall-app` may only be waiting for the confirmation, with another command holding the next lock.
                let ragu = holder == UNINSTALL_APP
                    && [INSTALL_APP, MIGRATE_ALL_SITES, MIGRATE].contains(&second);
                let ending = if ragu { " or " } else { " (lock " };
                let initial = format!("site a.localhost is busy with {command}{ending}");
                assert!(
                    message.starts_with(&initial),
                    "{holder}, {second}: {message}"
                );
                assert_eq!(
                    rejected.replaces_db(),
                    [RESTORE, NEW_SITE].contains(&holder)
                );
                assert_eq!(CliError::from(rejected).exit_code(), 1);
            }
            drop(held);
        }
        // An `uninstall-app` that waits for the confirmation does not block a migrate, and afterwards does not name
        // itself.
        let mut delete = SiteLocks::new(&dir);
        delete.take(UNINSTALL_APP, Duration::ZERO).unwrap();
        // While it waits, a running `install-app` is still named to another `install-app`.
        let install = start(INSTALL_APP).unwrap();
        let message = start(INSTALL_APP).unwrap_err().to_string();
        let all = "busy with `karat uninstall-app` or `karat install-app` or \
                     `karat remove-from-installed-apps` (lock install_app)";
        assert!(message.contains(all), "{message}");
        drop(install);
        let migrate = start(MIGRATE_ALL_SITES).unwrap();
        delete.take(INSTALL_APP, Duration::ZERO).unwrap();
        let message = delete.take_rest(Duration::ZERO).unwrap_err().to_string();
        assert!(
            message.contains("busy with `karat migrate --all-sites` (lock migrate_all_sites)"),
            "{message}"
        );
        drop(migrate);
        delete.take_rest(Duration::ZERO).unwrap();
        drop(delete);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    /// Anything not caused by a held lock is still the original error.
    #[test]
    fn file_error_is_propagated() {
        let hash = karat_core::random::generate_hash(8).unwrap();
        let dir = std::env::temp_dir().join(format!("s16-kunci-berkas-{hash}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("locks"), "not a directory").unwrap();
        let rejected = SiteLocks::from(&dir, INSTALL_APP, Duration::ZERO).unwrap_err();
        assert!(!rejected.replaces_db());
        let error = CliError::from(rejected);
        assert!(
            matches!(error, CliError::Config(ConfigError::Write { .. })),
            "{error}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
