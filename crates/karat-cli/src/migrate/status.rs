//! How far a site lags behind the binary (FR-CLI-12, M6-D17). A Karat feature: `bench` does not hold a site that has
//! not been migrated.
//!
//! What is compared is exactly what `karat migrate` writes, so the result is always up to date after a successful
//! migrate: app versions (`Installed Applications.update_versions`), Patch Log with `skipped` = 0, and
//! `tabDocType.migration_hash` (`import_file.py:import_file_by_path`). Outside migrate, an app version is only written
//! for the app being installed, so installing or removing another app does not erase the lag
//! (`install::write_versions`). Patches skipped by `--skip-failing` still count as behind. A migrate that failed after
//! everything was recorded, and an interrupted restore, are recognised by their marker ([`super::marker`]).

use super::marker;
use super::patches::{self, AppPatches};
use super::preflight::parse_installed;
use karat_core::patch_state::{Lag, MigrationState};
use karat_core::{AppFiles, Ctx, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_http::ServerPaths;
use karat_meta::modules::{file_items, scrub};
use karat_sdk::app::{app_version, apps as rust_apps};
use std::collections::{HashMap, HashSet};

/// Status of the site of `ctx`. Never fails: any error becomes [`Lag::Unreadable`]. All reads go through a detached
/// connection, so the request transaction is not opened.
pub async fn migration_status(ctx: &mut Ctx) -> MigrationState {
    let mut state = MigrationState::default();
    if let Err(e) = fill(ctx, &mut state).await {
        state.lag.push(Lag::Unreadable {
            error: e.to_string(),
        });
    }
    state
}

async fn read(ctx: &mut Ctx, sql: &str) -> FrappeResult<Vec<Row>> {
    let site = ctx.site.clone();
    Ok(karat_db::detached::sql(&site, &mut ctx.db, sql, &[]).await?)
}

fn text<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Value::as_str)
}

async fn fill(ctx: &mut Ctx, state: &mut MigrationState) -> FrappeResult<()> {
    let paths = ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))?;
    let files = &paths.apps;
    let dir = paths.sites.join(&ctx.site.name);
    if let Some(restoring) = marker::restoring(&dir).map_err(FrappeError::internal)? {
        let dump = restoring.dump.display().to_string();
        state.lag.push(Lag::RestoreUnfinished { dump });
    }
    if marker::is_unfinished(&dir).map_err(FrappeError::internal)? {
        state.lag.push(Lag::Unfinished);
    }
    let rows = read(
        ctx,
        "select `defvalue` from `tabDefaultValue` where `parent` = '__global' and `defkey` = 'installed_apps'",
    )
    .await?;
    let installed = parse_installed(rows.first().and_then(|r| text(r, "defvalue")))?;
    let (known, unknown): (Vec<String>, Vec<String>) = installed
        .into_iter()
        .partition(|app| rust_apps().get(app).is_some() || files.source(app).is_some());
    state.unknown_apps = unknown;

    let rows = read(
        ctx,
        "select `app_name`, `app_version` from `tabInstalled Application` \
         where `parent` = 'Installed Applications' and `parenttype` = 'Installed Applications'",
    )
    .await?;
    let versions: HashMap<&str, &str> = rows
        .iter()
        .filter_map(|r| Some((text(r, "app_name")?, text(r, "app_version")?)))
        .collect();
    for app in &known {
        // `utils/change_log.py:get_versions`.
        let binary = app_version(files, app).unwrap_or_else(|| "0.0.1".to_owned());
        match versions.get(app.as_str()) {
            None => state.lag.push(Lag::AppNotRecorded { app: app.clone() }),
            Some(site) if *site != binary => state.lag.push(Lag::AppVersion {
                app: app.clone(),
                site: (*site).to_owned(),
                binary,
            }),
            Some(_) => {}
        }
    }

    let rows = read(
        ctx,
        "select `patch` from `tabPatch Log` where `skipped` = 0",
    )
    .await?;
    let recorded = patches::recorded_names(&rows);
    let all = patches::collect(files, rust_apps(), &known).map_err(FrappeError::internal)?;
    for app in &all {
        if let Some(lag) = pending_patches(ctx, app, &recorded).await? {
            state.lag.push(lag);
        }
    }

    let rows = read(
        ctx,
        "select `name`, `module`, `migration_hash` from `tabDocType` where `custom` = 0",
    )
    .await?;
    let hashes: HashMap<String, &str> = rows
        .iter()
        .filter_map(|r| {
            let dir = format!(
                "{}/doctype/{}",
                scrub(text(r, "module")?),
                scrub(text(r, "name")?)
            );
            Some((dir, text(r, "migration_hash").unwrap_or_default()))
        })
        .collect();
    for app in &known {
        if let Some(lag) = changed_doctypes(files, app, &hashes)? {
            state.lag.push(lag);
        }
    }
    Ok(())
}

/// App patches that are not recorded yet. A name without an exact match is checked again in the DB because the patch
/// runner compares names by collation; without that a site could be held although migrate considers its patches done.
async fn pending_patches(
    ctx: &mut Ctx,
    app: &AppPatches,
    recorded: &HashSet<String>,
) -> FrappeResult<Option<Lag>> {
    let site = ctx.site.clone();
    let mut first = None;
    let mut count = 0;
    for patch in &app.patches {
        let name = patches::log_name(&patch.line);
        if recorded.contains(&name) {
            continue;
        }
        let rows = karat_db::detached::sql(
            &site,
            &mut ctx.db,
            "select `name` from `tabPatch Log` where `patch` = ? and `skipped` = 0 limit 1",
            &[Value::Str(name)],
        )
        .await?;
        if rows.is_empty() {
            count += 1;
            first.get_or_insert_with(|| patch.line.clone());
        }
    }
    Ok(first.map(|first| Lag::PendingPatches {
        app: app.app.clone(),
        count,
        first,
    }))
}

/// App DocTypes (`<module>/doctype/<name>/<name>.json`, `model/sync.py:get_doc_files`) whose file MD5 differs from
/// `migration_hash` or that are not on the site yet. `hashes`: DocType directory -> hash. A DocType on the site that is
/// not in the binary is not a lag (upstream's `remove_orphan_doctypes` also leaves some behind).
fn changed_doctypes(
    files: &AppFiles,
    app: &str,
    hashes: &HashMap<String, &str>,
) -> FrappeResult<Option<Lag>> {
    let err = FrappeError::internal;
    let modules = files.read_to_string(app, "modules.txt").map_err(err)?;
    let mut first = None;
    let mut count = 0;
    for module in file_items(&modules.unwrap_or_default()) {
        let dir = format!("{}/doctype", scrub(&module));
        let mut names = files.list_dir(app, &dir).map_err(err)?.unwrap_or_default();
        names.sort();
        for name in names {
            let doctype = format!("{dir}/{name}");
            if !files.is_dir(app, &doctype) {
                continue;
            }
            let Some(md5) = files
                .md5_hex(app, &format!("{doctype}/{name}.json"))
                .map_err(err)?
            else {
                continue;
            };
            if hashes.get(&doctype).is_none_or(|stored| *stored != md5) {
                count += 1;
                first.get_or_insert(doctype);
            }
        }
    }
    Ok(first.map(|first| Lag::DocTypeChanged {
        app: app.to_owned(),
        count,
        first,
    }))
}
