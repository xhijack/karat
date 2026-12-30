//! `karat doctor [--site S] [--json]` (FR-CLI-4, M6-D18, docs/m6/interfaces.md section 10): the scheduler state
//! (`frappe/utils/doctor.py:doctor`) and the site configuration that Karat does not support.
//!
//! - Without `--site` (or with `--site all`) all sites in the sites directory are checked; `FRAPPE_SITE` and
//!   `default_site` are not used, so that a release gate `karat doctor && ...` does not silently skip sites.
//! - Exit code: 1 if there is an error (a site or a check cannot be read), otherwise 3 if there is a finding of
//!   `UNSUPPORTED`/`PERMANENT`/`M7`, otherwise 0 ([`exit_code`]). Upstream always gives 0.
//! - Read-only: one DB connection inside one `START TRANSACTION READ ONLY`, without [`crate::SiteRunner`] and without
//!   the cache readers (`karat_db::globals`, `karat_db::singles`), because both fill Redis. The job queue is read with
//!   `LLEN`/`LRANGE`/`HGETALL`/`ZCOUNT`.
//! - Safe for a site that has not run `migrate`: a missing table means the feature is not there (the check is skipped
//!   and reported), a missing column is an error of that check only.

pub mod checks;
pub mod codes;
mod login;
mod report;
mod scheduler;

pub use checks::Check;
pub use login::LoginBlocker;
pub use scheduler::Scheduler;

use crate::{CliError, GlobalOpts, sites};
use checks::{CHECKS, DB_SSL, Facts, Items, Rule, text};
use karat_core::{SiteConfig, Tx, Value};
use karat_db::{Row, Sites, sql};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

/// The config key `frappe/utils/safe_exec.py:SAFE_EXEC_CONFIG_KEY`.
const SERVER_SCRIPT_FLAG: &str = "server_script_enabled";

/// Time limit for the DB connection (the pool retries a refused connection for up to 30 seconds).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Arguments of `karat doctor`.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct DoctorArgs {
    /// Print one JSON document.
    #[arg(long)]
    pub json: bool,
}

/// Finding classes. The first three give exit code 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// Active on this site, but Karat rejects it or does not run it.
    Unsupported,
    /// Will never be supported (`SPEC.md:71-75`).
    Permanent,
    /// Postponed to M7 (`SPEC.md:77-83`).
    M7,
    /// Needs a check.
    Warning,
    /// A note.
    Info,
}

impl Class {
    pub const ALL: [Class; 5] = [
        Class::Unsupported,
        Class::Permanent,
        Class::M7,
        Class::Warning,
        Class::Info,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Class::Unsupported => "UNSUPPORTED",
            Class::Permanent => "PERMANENT",
            Class::M7 => "M7",
            Class::Warning => "WARNING",
            Class::Info => "INFO",
        }
    }

    /// Findings of this class raise the exit code to 3.
    pub fn blocks(self) -> bool {
        matches!(self, Class::Unsupported | Class::Permanent | Class::M7)
    }
}

/// A finding of one check; one check can give several findings of different classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub id: &'static str,
    pub class: Class,
    pub count: usize,
    pub items: Vec<String>,
}

/// Result for one site.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteReport {
    pub site: String,
    pub findings: Vec<Finding>,
    /// Checks that could not be read (`DR-xx: reason`).
    pub errors: Vec<String>,
    /// Codes of all checks that ran, including those that found nothing.
    pub checked: Vec<&'static str>,
    /// Checks that were skipped because their table does not exist (`DR-xx: reason`), or because the database was not
    /// connected.
    pub skipped: Vec<String>,
    /// Configuration that blocks every login (K-M6-14).
    pub login_blockers: Vec<LoginBlocker>,
    pub scheduler: Scheduler,
}

/// Exit code for the results of all sites: 1 > 3 > 0.
pub fn exit_code(results: &[(String, Result<SiteReport, CliError>)]) -> i32 {
    let mut code = 0;
    for (_, result) in results {
        match result {
            Err(_) => return 1,
            Ok(r) if !r.errors.is_empty() => return 1,
            Ok(r) if r.findings.iter().any(|f| f.class.blocks()) => code = 3,
            Ok(_) => {}
        }
    }
    code
}

/// `karat doctor`.
pub async fn doctor(opts: &GlobalOpts, args: DoctorArgs) -> anyhow::Result<()> {
    let names = match opts.site.as_deref() {
        None | Some("" | "all") => sites::all_sites(&opts.sites)?,
        Some(site) => vec![site.to_owned()],
    };
    if names.is_empty() {
        anyhow::bail!("no site in {}", opts.sites.display());
    }
    let mut results = Vec::with_capacity(names.len());
    for site in names {
        let result = diagnose(opts, &site).await;
        results.push((site, result));
    }
    let code = exit_code(&results);
    let out = if args.json {
        report::json(&results, code)
    } else {
        report::text(&results, opts.verbose)
    };
    // A pipe closed by its reader (`| head`) is not a doctor error.
    let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), out.as_bytes());
    if code != 0 {
        crate::signals::exit(code);
    }
    Ok(())
}

/// Checks one site. `Err` if the site cannot be read at all; an error of one check goes into [`SiteReport::errors`].
pub async fn diagnose(opts: &GlobalOpts, site: &str) -> Result<SiteReport, CliError> {
    if !karat_db::site_exists(&opts.sites, site) {
        return Err(CliError::IncorrectSitePath(site.to_owned()));
    }
    let mut facts = facts(opts, site)?;
    if !matches!(facts.conf.str("db_type"), None | Some("" | "mariadb")) {
        let mut out = without_db(site, &facts);
        out.errors
            .push("database not read: only MariaDB is supported".to_owned());
        return Ok(out);
    }
    if DB_SSL.iter().any(|key| facts.conf.truthy(key)) {
        // Karat refuses to connect to this site (K-M6-24): finding DR-CFG-05, not an error.
        let mut out = without_db(site, &facts);
        out.skipped
            .push("every database check: Karat does not connect with TLS (DR-CFG-05)".to_owned());
        return Ok(out);
    }
    let site_arc = {
        // Dropped at once, together with the Redis invalidation bus subscription, which is not needed.
        let sites = Sites::with_max_connections(&opts.sites, 1);
        sites.get(site).await.map_err(db_error)?
    };
    // `START TRANSACTION READ ONLY`: all checks read one snapshot, and the server rejects any write.
    let mut tx = Tx::new(site_arc.pool.clone());
    tx.set_read_only(true);
    let db = &mut tx;
    tokio::time::timeout(CONNECT_TIMEOUT, db.conn())
        .await
        .map_err(|_| CliError::Db("the database did not answer within 10 seconds".to_owned()))?
        .map_err(db_error)?;
    let columns = columns(db).await?;
    if !columns.has_table("tabDocType") || !columns.has_table("tabDefaultValue") {
        return Err(CliError::Db(
            "the database has no Frappe tables (tabDocType, tabDefaultValue)".to_owned(),
        ));
    }
    facts.installed = installed_apps(db).await?;

    let mut out = SiteReport {
        site: site.to_owned(),
        ..SiteReport::default()
    };
    for check in CHECKS {
        out.checked.push(check.id);
        if let Some(table) = check.requires.iter().find(|(t, _)| !columns.has_table(t)) {
            out.skipped
                .push(format!("{}: table {} does not exist", check.id, table.0));
            continue;
        }
        if let Some((t, c)) = check.requires.iter().find(|(t, c)| !columns.has(t, c)) {
            out.errors
                .push(format!("{}: column {t}.{c} does not exist", check.id));
            continue;
        }
        match run_check(db, &facts, &columns, check).await {
            Ok(items) => out.findings.extend(group(check.id, items)),
            Err(e) => out.errors.push(format!("{}: {e}", check.id)),
        }
    }
    login::read(db, &columns, &mut out).await;
    let enabled = scheduler::enabled(db).await.map_err(db_error)?;
    out.scheduler = scheduler::read(&site_arc, enabled).await;
    Ok(out)
}

fn db_error(e: impl std::fmt::Display) -> CliError {
    CliError::Db(e.to_string())
}

/// A site whose database is not connected: only the config checks run.
fn without_db(site: &str, facts: &Facts) -> SiteReport {
    let mut out = SiteReport {
        site: site.to_owned(),
        ..SiteReport::default()
    };
    for check in CHECKS.iter().filter(|c| c.sql.is_empty()) {
        if let Rule::Facts(f) = check.rule {
            out.checked.push(check.id);
            out.findings.extend(group(check.id, f(facts, &[])));
        }
    }
    out
}

/// Findings of one check by class, the item order is kept.
fn group(id: &'static str, items: Items) -> Vec<Finding> {
    Class::ALL
        .into_iter()
        .filter_map(|class| {
            let items: Vec<String> = items
                .iter()
                .filter(|(c, _)| *c == class)
                .map(|(_, item)| item.clone())
                .collect();
            (!items.is_empty()).then_some(Finding {
                id,
                class,
                count: items.len(),
                items,
            })
        })
        .collect()
}

async fn run_check(
    db: &mut Tx,
    facts: &Facts,
    columns: &Columns,
    check: &Check,
) -> karat_db::Result<Items> {
    let rows = if check.sql.is_empty() {
        Vec::new()
    } else {
        sql(db, check.sql, &[]).await?
    };
    Ok(match check.rule {
        Rule::Rows => rows
            .iter()
            .map(|r| (check.class, (check.item)(r)))
            .collect(),
        Rule::Row(class) => rows
            .iter()
            .filter_map(|r| Some((class(facts, r)?, (check.item)(r))))
            .collect(),
        Rule::Facts(f) => f(facts, &rows),
        Rule::WithData(keep) => {
            let candidates: Vec<&Row> = rows.iter().filter(|r| keep(facts, r)).collect();
            let filled = with_data(db, columns, &candidates).await?;
            candidates
                .into_iter()
                .filter(|r| filled.contains(&text(r, "name")))
                .map(|r| (check.class, (check.item)(r)))
                .collect()
        }
    })
}

/// DocTypes in `rows` whose table exists and has at least one row.
async fn with_data(
    db: &mut Tx,
    columns: &Columns,
    rows: &[&Row],
) -> karat_db::Result<HashSet<String>> {
    let names: Vec<String> = rows
        .iter()
        .map(|r| text(r, "name"))
        .filter(|n| columns.has_table(&format!("tab{n}")))
        .collect();
    if names.is_empty() {
        return Ok(HashSet::new());
    }
    let parts: Vec<String> = names
        .iter()
        .map(|n| {
            format!(
                "SELECT ? AS name, EXISTS(SELECT 1 FROM {}) AS n",
                karat_db::quote_ident(&format!("tab{n}"))
            )
        })
        .collect();
    let params: Vec<Value> = names.iter().map(|n| Value::from(n.as_str())).collect();
    let rows = sql(db, &parts.join(" UNION ALL "), &params).await?;
    Ok(rows
        .iter()
        .filter(|r| r.get("n").and_then(Value::as_i64) == Some(1))
        .map(|r| text(r, "name"))
        .collect())
}

/// Tables and columns of the site DB.
struct Columns(HashSet<(String, String)>, HashSet<String>);

impl Columns {
    fn has_table(&self, table: &str) -> bool {
        self.1.contains(table)
    }

    fn has(&self, table: &str, column: &str) -> bool {
        self.0.contains(&(table.to_owned(), column.to_owned()))
    }
}

async fn columns(db: &mut Tx) -> Result<Columns, CliError> {
    let rows = sql(
        db,
        "SELECT table_name AS t, column_name AS c FROM information_schema.columns WHERE table_schema = DATABASE()",
        &[],
    )
    .await
    .map_err(db_error)?;
    let pairs: HashSet<(String, String)> =
        rows.iter().map(|r| (text(r, "t"), text(r, "c"))).collect();
    let tables = pairs.iter().map(|(t, _)| t.clone()).collect();
    Ok(Columns(pairs, tables))
}

/// `frappe.get_installed_apps()`: `installed_apps` in `tabDefaultValue` `__global`. The key of the same name in
/// `site_config.json` is only a copy that `installer.py` writes; Frappe does not read it.
async fn installed_apps(db: &mut Tx) -> Result<Vec<String>, CliError> {
    let rows = sql(
        db,
        "SELECT defvalue AS name FROM tabDefaultValue WHERE parent = '__global' AND defkey = 'installed_apps'",
        &[],
    )
    .await
    .map_err(db_error)?;
    let raw = rows.first().map(|r| text(r, "name")).unwrap_or_default();
    let apps: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    if apps.is_empty() {
        return Err(CliError::Db(
            "installed_apps in tabDefaultValue is empty or corrupt".to_owned(),
        ));
    }
    Ok(apps)
}

/// Config and binary content; `installed` is filled from the DB.
fn facts(opts: &GlobalOpts, site: &str) -> Result<Facts, CliError> {
    let config = crate::app_config::app_config(opts, 1);
    let assets_missing = match config.assets.stat("assets.json") {
        Ok(Some(_)) => None,
        Ok(None) => Some(format!("assets.json not found in {}", config.assets)),
        Err(e) => Some(format!("{}: {e}", config.assets)),
    };
    let registry = crate::registry();
    let common_file = raw_config(&opts.sites.join("common_site_config.json"));
    let site_file = raw_config(&opts.sites.join(site).join("site_config.json"));
    let written = |c: &SiteConfig| c.str("redis_cache").is_some_and(|v| !v.is_empty());
    Ok(Facts {
        common: karat_core::config::common_site_config(&opts.sites)?,
        conf: karat_core::config::site_config(&opts.sites, Some(site))?,
        site_flag: site_file.truthy(SERVER_SCRIPT_FLAG),
        redis_cache_written: written(&common_file)
            || written(&site_file)
            || std::env::var("FRAPPE_REDIS_CACHE").is_ok_and(|v| !v.is_empty()),
        installed: Vec::new(),
        binary_apps: karat_sdk::hooks::KNOWN_APPS
            .into_iter()
            .chain(karat_sdk::app::apps().iter().map(|def| def.name))
            .map(str::to_owned)
            .collect(),
        assets_missing,
        jobs: registry.jobs().map(|s| s.method.clone()).collect(),
    })
}

/// The config file content as is, without default values. `site_config` has already rejected a corrupt file.
fn raw_config(path: &Path) -> SiteConfig {
    let raw = std::fs::read_to_string(path).ok();
    SiteConfig(
        raw.and_then(|r| serde_json::from_str(&r).ok())
            .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests;
