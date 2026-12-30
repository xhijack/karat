//! How far a site is behind the binary (FR-CLI-12, M6-D17; docs/m6/interfaces.md section 8). Computed by
//! `karat_cli::migrate::status::migration_status`; used by the site gate and `migrate --all-sites`.

use std::fmt;

/// Result of checking one site.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationState {
    /// Empty = up to date.
    pub lag: Vec<Lag>,
    /// Installed apps that neither the binary nor `KARAT_APPS` knows (DEV-72, S16/S18): the site is not served, and
    /// `karat migrate` cannot repair it. An app whose source is in `KARAT_APPS` is not listed here (R17).
    pub unknown_apps: Vec<String>,
}

impl MigrationState {
    /// There is nothing for `karat migrate` to run.
    pub fn up_to_date(&self) -> bool {
        self.lag.is_empty()
    }

    /// Part of the status could not be read, so the next check may give another answer without a migrate.
    pub fn unreadable(&self) -> bool {
        self.lag
            .iter()
            .any(|lag| matches!(lag, Lag::Unreadable { .. }))
    }
}

/// One reason why a site is behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lag {
    /// The last migrate started to change the DB but did not finish (K-M6-45 a). Its patches and DocTypes may all be
    /// recorded already, so the other reasons below do not recognise it.
    Unfinished,
    /// `karat restore` dropped the old DB and has not finished filling it from `dump`. `karat migrate` cannot repair
    /// it.
    RestoreUnfinished { dump: String },
    /// The app version in `tabInstalled Application` differs from the version in the binary.
    AppVersion {
        app: String,
        site: String,
        binary: String,
    },
    /// An installed app without a `tabInstalled Application` row.
    AppNotRecorded { app: String },
    /// A `patches.txt` line without a `Patch Log` with `skipped = 0`.
    PendingPatches {
        app: String,
        count: usize,
        first: String,
    },
    /// The DocType JSON in the binary differs from `tabDocType.migration_hash`, or the DocType is not on the site yet.
    DocTypeChanged {
        app: String,
        count: usize,
        first: String,
    },
    /// The check failed: the site counts as behind, never as up to date.
    Unreadable { error: String },
}

/// All reasons on one line, for logs and command messages.
impl fmt::Display for MigrationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, lag) in self.lag.iter().enumerate() {
            if i > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{lag}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Lag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lag::Unfinished => f.write_str("the last migrate has not finished"),
            Lag::RestoreUnfinished { dump } => {
                write!(f, "the last restore from {dump} has not finished")
            }
            Lag::AppVersion { app, site, binary } => {
                write!(f, "{app}: site version {site}, binary {binary}")
            }
            Lag::AppNotRecorded { app } => {
                write!(f, "{app}: not recorded yet in Installed Applications")
            }
            Lag::PendingPatches { app, count, first } => {
                write!(f, "{app}: {count} patches not run yet (first: {first})")
            }
            Lag::DocTypeChanged { app, count, first } => {
                write!(f, "{app}: {count} DocTypes not synced yet (first: {first})")
            }
            Lag::Unreadable { error } => write!(f, "the migration state cannot be read: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_status_is_not_up_to_date() {
        assert!(MigrationState::default().up_to_date());
        let state = MigrationState {
            lag: vec![Lag::Unreadable {
                error: "connection lost".into(),
            }],
            unknown_apps: Vec::new(),
        };
        assert!(!state.up_to_date());
        assert_eq!(
            state.lag[0].to_string(),
            "the migration state cannot be read: connection lost"
        );
    }

    #[test]
    fn reasons_are_joined() {
        let state = MigrationState {
            lag: vec![
                Lag::Unfinished,
                Lag::RestoreUnfinished {
                    dump: "/b.sql.gz".into(),
                },
                Lag::AppNotRecorded { app: "x".into() },
            ],
            unknown_apps: Vec::new(),
        };
        assert_eq!(
            state.to_string(),
            "the last migrate has not finished; the last restore from /b.sql.gz has not finished; x: not recorded yet in Installed \
             Applications"
        );
        assert_eq!(MigrationState::default().to_string(), "");
    }

    /// Unknown apps are reported separately: `karat migrate` cannot repair them, so they do not count as being behind.
    #[test]
    fn unknown_app_is_not_lag() {
        let state = MigrationState {
            unknown_apps: vec!["lms".into()],
            ..MigrationState::default()
        };
        assert!(state.up_to_date());
    }
}
