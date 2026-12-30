//! Site gate ([`MigrationGate`]; docs/m6/interfaces.md section 8). The [`GateState::Refused`] branch (DEV-72): a site
//! with an app outside this binary is not served, because that app's permission hooks cannot run. An unusable app list
//! ([`GateState::InvalidApps`]) closes the site too, and a DB error fails the request: the gate never answers `Open`
//! because it could not compute the answer. The [`GateState::Held`] branch (FR-CLI-12): a site that lags behind this
//! binary, or whose migrate is not finished, is served read-only until `karat migrate` succeeds. An unreadable status
//! holds it too, and so does a site that `migrate --all-sites` is keeping closed: a job that runs while the backup is
//! made is not in the restore point.
//!
//! Bench has no equivalent: an app outside `sites/apps.txt` is silently skipped (`frappe.get_installed_apps`),
//! including its permission hooks, and a site that has not been migrated is served as usual.

use crate::migrate::marker;
use crate::migrate::preflight::parse_installed;
use crate::migrate::status::migration_status;
use karat_core::cache::{CacheEpochs, CacheKind, EpochMap};
use karat_core::patch_state::{Lag, MigrationState};
use karat_core::{AppFiles, BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_http::{GateState, MigrationGate, ServerPaths};
use karat_sdk::app::apps as rust_apps;
use karat_sdk::hooks::raw_app_hooks;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The single key of [`RefusedCache`].
const REFUSED: &str = "refused";
/// The single key of [`HeldCache`].
const HELD: &str = "held";
/// A held site is checked again this often: the announcement of `karat migrate` can get lost if Redis is down. An open
/// site is only checked again after an announcement, because a new lag only comes from a new binary.
const HELD_TTL: Duration = Duration::from_secs(60);
/// Lifetime of a result with [`Lag::Unreadable`]: a momentary DB error does not hold a healthy site for [`HELD_TTL`],
/// and a dead DB is not asked again by every request.
const UNREADABLE_TTL: Duration = Duration::from_secs(5);

/// The apps that close the site, per process. Kind [`CacheKind::InstalledApps`]: an install or uninstall in another
/// process announces it through the bus, so the site opens or closes without a restart.
struct RefusedCache(EpochMap<Option<String>>);

impl Default for RefusedCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::InstalledApps))
    }
}

/// Until when the site is held (`None` = open), per process. The kind is the same as for [`RefusedCache`]: the app list
/// has a say in it, and `karat migrate` announces `All`.
struct HeldCache {
    known: EpochMap<Option<Instant>>,
    /// One computation at a time: requests that arrive together after the server starts wait for the same result.
    turn: tokio::sync::Mutex<()>,
}

impl Default for HeldCache {
    fn default() -> Self {
        Self {
            known: EpochMap::new(CacheKind::InstalledApps),
            turn: tokio::sync::Mutex::default(),
        }
    }
}

impl HeldCache {
    fn get(&self, epochs: &CacheEpochs) -> Option<bool> {
        match self.known.get(epochs, HELD)? {
            None => Some(false),
            Some(until) => (Instant::now() < until).then_some(true),
        }
    }
}

/// The gate that [`crate::registry`] installs.
#[derive(Debug, Default)]
pub struct ServeVersions {
    /// Sites that are held and how to open them, so that the log only records changes.
    held: Mutex<HashMap<String, &'static str>>,
}

impl ServeVersions {
    async fn is_held(&self, ctx: &mut Ctx) -> bool {
        let site = ctx.site.clone();
        let cache = site.ext.get_or_default::<HeldCache>();
        if let Some(held) = cache.get(&site.epochs) {
            return held;
        }
        let _turn = cache.turn.lock().await;
        if let Some(held) = cache.get(&site.epochs) {
            return held;
        }
        let stamp = site.epochs.stamp(CacheKind::InstalledApps);
        let mut state = migration_status(ctx).await;
        let closed = closed_by_migrate(ctx).unwrap_or_else(|e| {
            let error = e.to_string();
            state.lag.push(Lag::Unreadable { error });
            true
        });
        let held = closed || !state.up_to_date();
        let until = held.then(|| Instant::now() + ttl(&state));
        cache
            .known
            .insert(&site.epochs, stamp, HELD.to_owned(), until);
        self.log_change(&site.name, &state, held);
        held
    }

    fn log_change(&self, site: &str, state: &MigrationState, now: bool) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if !now {
            if held.remove(site).is_some() {
                tracing::info!(site, "site is up to date, fully served again");
            }
            return;
        }
        let action = way_out(state);
        if held.insert(site.to_owned(), action) != Some(action) {
            tracing::warn!(
                site,
                reason = %state,
                "site held: read-only, and its jobs do not run, {action}"
            );
        }
    }
}

/// Lifetime of a "held" answer.
fn ttl(state: &MigrationState) -> Duration {
    if state.unreadable() {
        UNREADABLE_TTL
    } else {
        HELD_TTL
    }
}

/// What opens a held site again.
fn way_out(state: &MigrationState) -> &'static str {
    let restoring = |lag: &Lag| matches!(lag, Lag::RestoreUnfinished { .. });
    if state.lag.iter().any(restoring) {
        "until `karat restore` is repeated and succeeds"
    } else if state.unreadable() {
        "because its migration status is unreadable; trying again in a few seconds"
    } else if state.up_to_date() {
        "until the `karat migrate --all-sites` that closed it finishes"
    } else {
        "until `karat migrate` (`--all-sites` or `--site`) succeeds"
    }
}

/// The site was closed by `migrate --all-sites`. Checked in the gate, not in [`migration_status`]: that command reads
/// the status while the site is still closed.
fn closed_by_migrate(ctx: &Ctx) -> FrappeResult<bool> {
    let paths = ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
    marker::is_in_maintenance(&paths.sites.join(&ctx.site.name)).map_err(FrappeError::internal)
}

impl MigrationGate for ServeVersions {
    fn check<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<GateState>> {
        Box::pin(async move {
            let state = refused(ctx).await?;
            if state == GateState::Open && self.is_held(ctx).await {
                return Ok(GateState::Held);
            }
            Ok(state)
        })
    }

    fn state<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, Arc<MigrationState>> {
        Box::pin(async move { Arc::new(migration_status(ctx).await) })
    }
}

/// [`GateState::Refused`], [`GateState::InvalidApps`], or [`GateState::Open`].
async fn refused(ctx: &mut Ctx) -> FrappeResult<GateState> {
    let state = |missing: Option<String>| match missing {
        Some(app) => GateState::Refused { app },
        None => GateState::Open,
    };
    let site = ctx.site.clone();
    let cache = site.ext.get_or_default::<RefusedCache>();
    if let Some(found) = cache.0.get(&site.epochs, REFUSED) {
        return Ok(state(found));
    }
    let stamp = site.epochs.stamp(CacheKind::InstalledApps);
    let paths = ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
    // A detached connection: the snapshot of the request transaction starts with its own first query.
    let rows = karat_db::detached::sql(
        &site,
        &mut ctx.db,
        "select `defvalue` from `tabDefaultValue` where `parent` = '__global' and `defkey` = 'installed_apps' limit 1",
        &[],
    )
    .await?;
    let raw = rows
        .first()
        .and_then(|r| r.get("defvalue"))
        .and_then(Value::as_str);
    let installed = match parse_installed(raw) {
        Ok(apps) => apps,
        // Not stored: during a restore the row does not exist yet, and a value fixed directly in the DB is not
        // announced.
        Err(e) => return Ok(GateState::InvalidApps { reason: e.message }),
    };
    let found = missing_apps(&paths.apps, &installed).into_iter().next();
    cache
        .0
        .insert(&site.epochs, stamp, REFUSED.to_owned(), found.clone());
    Ok(state(found))
}

/// Apps in `installed` that this binary cannot serve, in `installed_apps` order: without a hook manifest (K-M6-48), or
/// without a source in `files` (`MigrationState::unknown_apps`).
pub(crate) fn missing_apps(files: &AppFiles, installed: &[String]) -> Vec<String> {
    installed
        .iter()
        .filter(|app| {
            raw_app_hooks(app).is_none()
                || (rust_apps().get(app).is_none() && files.source(app).is_none())
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn apps(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// R17: an app known through `KARAT_APPS` does not close the site. Any other Python app without a manifest closes
    /// it even if its source exists (K-M6-48).
    #[test]
    fn app_that_cannot_be_served() {
        let root = std::env::temp_dir().join(format!("karat-gerbang-{}", std::process::id()));
        for app in ["karat_fixtures", "erpnext"] {
            std::fs::create_dir_all(root.join(app).join(app)).unwrap();
        }
        let packs = vec![("frappe".to_owned(), karat_upstream::frappe_app())];
        let files = AppFiles::layered(&root, packs.clone());
        assert!(missing_apps(&files, &apps(&["frappe", "karat_fixtures"])).is_empty());
        assert_eq!(
            missing_apps(
                &files,
                &apps(&["frappe", "erpnext", "karat_fixtures", "hrms"])
            ),
            ["erpnext", "hrms"]
        );
        let empty = AppFiles::layered(root.join("tidak_ada"), packs);
        assert_eq!(
            missing_apps(&empty, &apps(&["frappe", "karat_fixtures"])),
            ["karat_fixtures"]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Held is computed again after its time limit; open only after an announcement.
    #[test]
    fn stored_status_age() {
        let epochs = CacheEpochs::default();
        let cache = HeldCache::default();
        assert_eq!(cache.get(&epochs), None);
        let now = Instant::now();
        for (until, want) in [
            (Some(now + HELD_TTL), Some(true)),
            (Some(now), None),
            (None, Some(false)),
        ] {
            let stamp = epochs.stamp(CacheKind::InstalledApps);
            cache.known.insert(&epochs, stamp, HELD.to_owned(), until);
            assert_eq!(cache.get(&epochs), want, "{until:?}");
        }
        epochs.bump(CacheKind::All);
        assert_eq!(cache.get(&epochs), None);
    }

    /// An unreadable status is asked again sooner, and the log sentence says what opens the site.
    #[test]
    fn age_and_remedy_by_cause() {
        let unreadable = || Lag::Unreadable {
            error: "DB down".to_owned(),
        };
        let restoring = Lag::RestoreUnfinished {
            dump: "/b.sql.gz".to_owned(),
        };
        for (lag, age, want) in [
            (vec![], HELD_TTL, "that closed it finishes"),
            (vec![Lag::Unfinished], HELD_TTL, "`karat migrate`"),
            (vec![unreadable()], UNREADABLE_TTL, "unreadable"),
            (
                vec![restoring, unreadable()],
                UNREADABLE_TTL,
                "`karat restore`",
            ),
        ] {
            let state = MigrationState {
                lag,
                ..MigrationState::default()
            };
            assert_eq!(ttl(&state), age, "{state}");
            assert!(way_out(&state).contains(want), "{state}");
        }
    }

    #[test]
    fn registry_installs_site_gate() {
        assert!(crate::registry().get_migration_gate().is_some());
    }
}
