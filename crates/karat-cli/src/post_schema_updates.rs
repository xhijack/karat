//! Data updates after the schema: `frappe/installer.py:install_app` 382-385 (v16.63.1; M6-D10). `karat migrate` uses
//! the same steps in the order of `frappe/migrate.py:SiteMigration.post_schema_updates` (`migrate/steps.rs`). Both
//! orders are in docs/m6/interfaces.md section 7.

use crate::install::import_file::import_fixture;
use crate::install::sync::{module_list, sorted_dir};
use crate::install::{ImportOpts, commit, import_file_by_path, installed_apps, server_paths};
use karat_core::{AppFiles, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::{DocState, child, db, delete, doctype_validate, lifecycle, load, pyval};
use karat_meta::modules::scrub;
use serde_json::{Map, Value as Json};

pub(crate) const SCHEDULED_JOB_TYPE: &str = "Scheduled Job Type";

/// Arguments of [`post_schema_updates`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostSchemaOpts {
    pub skip_search_index: bool,
    pub skip_fixtures: bool,
}

/// `sync_jobs` of all installed apps, then the fixtures, customizations, and dashboards of `app` (`None` = all apps).
pub async fn post_schema_updates(
    ctx: &mut Ctx,
    app: Option<&str>,
    opts: &PostSchemaOpts,
) -> FrappeResult<()> {
    sync_jobs(ctx).await?;
    if !opts.skip_fixtures {
        sync_fixtures(ctx, app).await?;
    }
    sync_customizations(ctx, app).await?;
    sync_dashboards(ctx, app).await
}

async fn target_apps(ctx: &mut Ctx, app: Option<&str>) -> FrappeResult<Vec<String>> {
    match app {
        Some(app) => Ok(vec![app.to_owned()]),
        None => installed_apps(ctx).await,
    }
}

// --- Scheduled Job Type ---

/// One `scheduler_events` entry: frequency, method, cron expression (`""` for a named frequency).
type JobEvent = (String, String, String);

/// `scheduled_job_type.py:sync_jobs()` (224-228): the Scheduled Job Type rows are synced with the `scheduler_events` of
/// all apps. The hook methods are not checked again (`frappe.get_attr`): the job registry checks them at start.
pub async fn sync_jobs(ctx: &mut Ctx) -> FrappeResult<()> {
    crate::install::import_file::reload_frappe_doc(ctx, "core", "doctype", "scheduled_job_type")
        .await?;
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    let events = job_events(hooks.dict("scheduler_events"));
    for event in &events {
        insert_single_event(ctx, event).await?;
    }
    clear_events(ctx, &events).await
}

/// `insert_events` (231-258): hook order; `cron` is a dict, other frequencies are lists.
fn job_events(hooks: Option<&Map<String, Json>>) -> Vec<JobEvent> {
    let methods = |v: &Json| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m.as_str().map(str::to_owned))
            .collect()
    };
    let mut out = Vec::new();
    for (kind, value) in hooks.into_iter().flatten() {
        if let Json::Object(crons) = value {
            for (expr, list) in crons {
                out.extend(
                    methods(list)
                        .into_iter()
                        .map(|m| ("Cron".to_owned(), m, expr.clone())),
                );
            }
        } else {
            let frequency = title(kind);
            out.extend(
                methods(value)
                    .into_iter()
                    .map(|m| (frequency.clone(), m, String::new())),
            );
        }
    }
    out
}

/// `event_type.replace("_", " ").title()`.
fn title(event_type: &str) -> String {
    event_type
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `insert_single_event(frequency, event, cron_format)` (261-296): looked up by `method` only, so a method that appears
/// twice in the hooks has only one row, with the last frequency.
async fn insert_single_event(ctx: &mut Ctx, event: &JobEvent) -> FrappeResult<()> {
    let (frequency, method, cron) = event;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `frequency`, `cron_format` FROM `tabScheduled Job Type` WHERE `method` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(method.as_str())],
    )
    .await?;
    let Some(row) = rows.first() else {
        let values = [
            ("method", method),
            ("cron_format", cron),
            ("frequency", frequency),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), Value::from(v.as_str())))
        .collect();
        let mut st = DocState::from_values(ctx, SCHEDULED_JOB_TYPE, values).await?;
        return lifecycle::insert(ctx, &mut st).await;
    };
    let same = |key: &str, want: &str| row.get(key).and_then(pyval::as_str) == Some(want);
    if same("frequency", frequency) && same("cron_format", cron) {
        return Ok(());
    }
    let name = row.get("name").map(pyval::cstr).unwrap_or_default();
    let mut st = get_doc(ctx, SCHEDULED_JOB_TYPE, &name).await?;
    st.doc.set("cron_format", Value::from(cron.as_str()));
    st.doc.set("frequency", Value::from(frequency.as_str()));
    lifecycle::save(ctx, &mut st).await
}

/// `clear_events(scheduler_events)` (299-315): rows that are no longer in the hooks are deleted, except those of a
/// Server Script or Scheduler Event.
async fn clear_events(ctx: &mut Ctx, events: &[JobEvent]) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `method`, `frequency`, `cron_format`, `server_script`, `scheduler_event` \
         FROM `tabScheduled Job Type` ORDER BY `creation` DESC",
        &[],
    )
    .await?;
    for row in rows {
        let text = |key: &str| row.get(key).map(pyval::cstr).unwrap_or_default();
        if !text("server_script").is_empty() || !text("scheduler_event").is_empty() {
            continue;
        }
        let (frequency, method, cron) = (text("frequency"), text("method"), text("cron_format"));
        let is_cron = frequency == "Cron";
        let known = events.iter().any(|(f, m, c)| {
            *m == method && scrub(f) == scrub(&frequency) && (!is_cron || *c == cron)
        });
        if !known {
            let name = Value::Str(text("name"));
            let opts = delete::DeleteOpts::default();
            delete::delete_doc(ctx, SCHEDULED_JOB_TYPE, &name, &opts).await?;
        }
    }
    Ok(())
}

async fn get_doc(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<DocState> {
    match load::get_doc(ctx, doctype, name, false).await? {
        Some(loaded) => Ok(DocState::from_loaded(loaded.doc, loaded.metas)),
        None => Err(load::not_found(ctx, doctype, name)),
    }
}

// --- Fixture ---

/// `utils/fixtures.py:sync_fixtures(app)` (16-29).
pub async fn sync_fixtures(ctx: &mut Ctx, app: Option<&str>) -> FrappeResult<()> {
    ctx.flags.in_fixtures = true;
    let result = import_fixtures(ctx, app).await;
    ctx.flags.in_fixtures = false;
    result
}

/// `fixtures/*.json` by name.
pub(crate) fn fixture_files(files: &AppFiles, app: &str) -> FrappeResult<Vec<String>> {
    let mut names = sorted_dir(files, app, "fixtures")?;
    names.retain(|f| f.ends_with(".json"));
    Ok(names)
}

/// `import_fixtures(app)` and `import_custom_scripts(app)` (32-64). Fixtures for a DocType that does not exist are
/// skipped.
async fn import_fixtures(ctx: &mut Ctx, app: Option<&str>) -> FrappeResult<()> {
    let paths = server_paths(ctx)?;
    for app in target_apps(ctx, app).await? {
        for file in fixture_files(&paths.apps, &app)? {
            match import_fixture(ctx, &app, &format!("fixtures/{file}")).await {
                Ok(_) => commit(ctx).await?,
                Err(e)
                    if e.exc.is_a(ExcType::DoesNotExistError)
                        || e.exc.is_a(ExcType::ImportError) =>
                {
                    println!("Skipping fixture syncing from the file {file}. Reason: {e}");
                }
                Err(e) => return Err(e),
            }
        }
        for file in sorted_dir(&paths.apps, &app, "fixtures/custom_scripts")? {
            if file.ends_with(".js") {
                println!(
                    "Importing Client Script `{file}` from `apps/{app}/{app}/fixtures/custom_scripts` is not \
                     supported. Convert the client script to fixture."
                );
            }
        }
    }
    Ok(())
}

// --- Customizations ---

/// `modules/utils.py:sync_customizations(app)`: the files `<module>/custom/*.json`. A file without `sync_on_migrate` is
/// only applied when that app is installed.
pub async fn sync_customizations(ctx: &mut Ctx, app: Option<&str>) -> FrappeResult<()> {
    let paths = server_paths(ctx)?;
    for name in target_apps(ctx, app).await? {
        for module in module_list(&paths.apps, &name)? {
            let folder = format!("{}/custom", scrub(&module));
            let files = sorted_dir(&paths.apps, &name, &folder)?;
            for file in files.iter().filter(|f| f.ends_with(".json")) {
                let rel = format!("{folder}/{file}");
                let text = paths
                    .apps
                    .read(&name, &rel)
                    .map_err(FrappeError::internal)?
                    .unwrap_or_default();
                let data: Map<String, Json> = serde_json::from_slice(&text).map_err(|e| {
                    FrappeError::new(ExcType::ValueError, format!("{name}/{rel}: {e}"))
                })?;
                let on_migrate = data.get("sync_on_migrate").is_some_and(json_truthy);
                if on_migrate || (ctx.flags.in_install.is_some() && app.is_some()) {
                    sync_doctype_customizations(ctx, &data, &files, file).await?;
                }
            }
        }
    }
    Ok(())
}

fn json_truthy(v: &Json) -> bool {
    karat_core::pystr::truthy(v)
}

/// The rows of `data[key]`.
fn rows<'a>(data: &'a Map<String, Json>, key: &str) -> Vec<&'a Map<String, Json>> {
    data.get(key)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_object)
        .collect()
}

/// `sync_customizations_for_doctype(data, folder, filename)`.
async fn sync_doctype_customizations(
    ctx: &mut Ctx,
    data: &Map<String, Json>,
    files: &[String],
    file: &str,
) -> FrappeResult<()> {
    let doctype = data
        .get("doctype")
        .and_then(Json::as_str)
        .ok_or_else(|| FrappeError::new(ExcType::KeyError, "'doctype'"))?;
    let exists = karat_db::sql(
        &mut ctx.db,
        "SELECT `issingle` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(row) = exists.first() else {
        println!("DocType {doctype} does not exist.");
        println!("Skipping fixture syncing for doctype {doctype} from file {file}");
        return Ok(());
    };
    let single = row.get("issingle").is_some_and(pyval::truthy);
    for (key, kind, owner) in [
        ("custom_fields", "Custom Field", "dt"),
        ("links", "DocType Link", "parent"),
        ("property_setters", "Property Setter", "doc_type"),
        ("custom_perms", "Custom DocPerm", "parent"),
    ] {
        if kind == "Custom DocPerm" {
            println!("Updating customizations for {doctype}");
        }
        // `data["custom_fields"]` and `data["property_setters"]`: required keys.
        if matches!(key, "custom_fields" | "property_setters") && !data.contains_key(key) {
            return Err(FrappeError::new(ExcType::KeyError, format!("'{key}'")));
        }
        let all = rows(data, key);
        let mut targets: Vec<&str> = Vec::new();
        for row in &all {
            if let Some(dt) = row.get(owner).and_then(Json::as_str)
                && !targets.contains(&dt)
                // A child DocType with its own file is handled by that file.
                && (dt == doctype || !files.contains(&format!("{}.json", scrub(dt))))
            {
                targets.push(dt);
            }
        }
        for target in targets {
            if kind == "Custom DocPerm" {
                karat_db::execute(
                    &mut ctx.db,
                    "DELETE FROM `tabCustom DocPerm` WHERE `parent` = ?",
                    &[Value::from(target)],
                )
                .await?;
            }
            for row in all
                .iter()
                .filter(|r| r.get(owner).and_then(Json::as_str) == Some(target))
            {
                sync_row(ctx, kind, target, row).await?;
            }
        }
    }
    doctype_validate::validate_fields_for_doctype(ctx, doctype).await?;
    if !rows(data, "custom_fields").is_empty() && !single {
        karat_meta::schema::updatedb(ctx, doctype).await?;
    }
    Ok(())
}

/// One customization row (`sync_single_doctype`): Custom Field and DocType Link are inserted or updated directly,
/// Property Setter goes through the lifecycle, Custom DocPerm is always inserted.
async fn sync_row(
    ctx: &mut Ctx,
    kind: &str,
    target: &str,
    row: &Map<String, Json>,
) -> FrappeResult<()> {
    let cell = |key: &str| row.get(key).map_or(Value::Null, pyval::from_json);
    let existing = match kind {
        "Custom Field" => {
            karat_db::sql(
                &mut ctx.db,
                "SELECT `name`, `is_system_generated` FROM `tabCustom Field` WHERE `dt` = ? AND `fieldname` = ? LIMIT 1",
                &[Value::from(target), cell("fieldname")],
            )
            .await?
        }
        "DocType Link" => {
            karat_db::sql(
                &mut ctx.db,
                "SELECT `name`, 0 AS `is_system_generated` FROM `tabDocType Link` WHERE `parent` = ? \
                 AND `link_doctype` <=> ? AND `link_fieldname` <=> ? LIMIT 1",
                &[Value::from(target), cell("link_doctype"), cell("link_fieldname")],
            )
            .await?
        }
        "Property Setter" => {
            karat_db::sql(
                &mut ctx.db,
                "SELECT `name`, `is_system_generated` FROM `tabProperty Setter` WHERE `doc_type` = ? \
                 AND `field_name` <=> ? AND `row_name` <=> ? AND `property` <=> ? LIMIT 1",
                &[
                    Value::from(target),
                    cell("field_name"),
                    cell("row_name"),
                    cell("property"),
                ],
            )
            .await?
        }
        _ => Vec::new(),
    };
    let current = existing.first();
    let generated = current
        .and_then(|r| r.get("is_system_generated"))
        .is_some_and(pyval::truthy);
    if generated {
        return Ok(());
    }
    let mut values: karat_db::Row = row
        .iter()
        .map(|(k, v)| (k.clone(), pyval::from_json(v)))
        .collect();
    if kind == "Property Setter" {
        // A Property Setter deletes its own duplicates (`property_setter.py:validate`).
        let mut st = DocState::from_values(ctx, kind, values).await?;
        return lifecycle::insert(ctx, &mut st).await;
    }
    if let Some(found) = current {
        let name = found.get("name").map(pyval::cstr).unwrap_or_default();
        let mut st = get_doc(ctx, kind, &name).await?;
        let metas = st.metas.clone();
        child::update_values(&mut st.doc, &metas, values)?;
        return db::db_update(ctx, &st.doc, &metas.parent).await;
    }
    if kind != "Custom DocPerm" {
        values.insert("owner".to_owned(), Value::from("Administrator"));
    }
    let mut st = DocState::from_values(ctx, kind, values).await?;
    let meta = st.metas.parent.clone();
    db::db_insert(ctx, &mut st.doc, &meta).await
}

// --- Dashboard ---

/// `utils/dashboard.py:sync_dashboards(app)`: `<module>/<module>_dashboard`, `dashboard_chart`, and `number_card`. When
/// frappe is installed the rows come from the seed (U5 option B), so only the message is printed.
pub async fn sync_dashboards(ctx: &mut Ctx, app: Option<&str>) -> FrappeResult<()> {
    let paths = server_paths(ctx)?;
    for app in target_apps(ctx, app).await? {
        println!("Updating Dashboard for {app}");
        if ctx.flags.in_install.as_deref() == Some("frappe") {
            continue;
        }
        for rel in dashboard_files(&paths.apps, &app)? {
            import_file_by_path(ctx, &app, &rel, &ImportOpts::default()).await?;
        }
    }
    Ok(())
}

/// Files that `make_records` imports for every module of `app`; the files themselves may not exist.
pub(crate) fn dashboard_files(files: &AppFiles, app: &str) -> FrappeResult<Vec<String>> {
    let mut out = Vec::new();
    for module in module_list(files, app)? {
        let module = scrub(&module);
        let own = format!("{module}_dashboard");
        for folder in [own.as_str(), "dashboard_chart", "number_card"] {
            let dir = format!("{module}/{folder}");
            for name in sorted_dir(files, app, &dir)? {
                let path = format!("{dir}/{name}");
                let entries = files.list_dir(app, &path).map_err(FrappeError::internal)?;
                if name != "__pycache__" && entries.is_some() {
                    out.push(format!("{path}/{name}.json"));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    /// Named frequencies and cron, hook order, `title()` over `_`.
    #[test]
    fn events_from_hooks() {
        let hooks = json!({
            "cron": {"0/15 * * * *": ["a.b", "c.d"]},
            "hourly_maintenance": ["e.f"],
            "all": ["a.b"],
        });
        let got = job_events(hooks.as_object());
        let want = [
            ("Cron", "a.b", "0/15 * * * *"),
            ("Cron", "c.d", "0/15 * * * *"),
            ("Hourly Maintenance", "e.f", ""),
            ("All", "a.b", ""),
        ];
        assert_eq!(
            got.iter()
                .map(|(f, m, c)| (f.as_str(), m.as_str(), c.as_str()))
                .collect::<Vec<_>>(),
            want
        );
        assert!(job_events(None).is_empty());
    }
}
