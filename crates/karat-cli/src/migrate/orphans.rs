//! Standard documents whose file no longer exists in any app (`frappe/model/sync.py:remove_orphan_doctypes`,
//! `remove_orphan_entities`, `delete_duplicate_icons`). The table of an orphan DocType is never dropped.
//!
//! [`super::preflight`] guarantees that the source of every installed app is readable and has the documents that this
//! binary carries; without that they would look like orphans. Orphans whose delete is not ported yet are rejected there
//! too ([`check_deletable`]); only those that became orphans because of a patch are left for here.

use super::output::Output;
use super::patches::commit;
use karat_core::{AppFiles, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{guard, report, workspace};
use karat_meta::modules::scrub;
use serde_json::Value as Json;
use std::collections::HashSet;

/// Filter `remove_orphan_doctypes`.
const DOCTYPE: (&str, &str) = ("DocType", "`custom` = 0");
/// `ORPHANABLE_ENTITIES` together with `entity_filter_map`: only standard documents that have a file.
const ENTITIES: [(&str, &str); 9] = [
    ("Workspace", "`public` = 1 and `standard` = 1"),
    ("Dashboard", "`is_standard` = 1"),
    ("Page", "`standard` = 'Yes'"),
    ("Report", "`is_standard` = 'Yes'"),
    ("Notification", "`is_standard` = 1"),
    ("Sidebar", "`standard` = 1"),
    ("Dock", "`standard` = 1"),
    ("List Filter", "`is_standard` = 1"),
    ("Kanban Board", "`is_standard` = 'Yes'"),
];
/// `APP_LEVEL_ENTITIES`.
const DESKTOP_ICON: &str = "Desktop Icon";

/// Source of the installed apps.
#[derive(Clone, Copy)]
pub struct Apps<'a> {
    pub files: &'a AppFiles,
    pub installed: &'a [String],
}

/// The standard document rows of one DocType.
#[derive(Default)]
struct Rows {
    total: usize,
    /// Those that no longer have a file, with their position among all rows.
    orphans: Vec<(usize, String)>,
}

/// A standard Desktop Icon that will be deleted.
enum Icon {
    /// Its file no longer exists.
    NoFile,
    /// Its app does not exist; holds the module name that was looked for.
    NoModule(String),
}

pub async fn remove_orphan_doctypes(
    ctx: &mut Ctx,
    apps: Apps<'_>,
    out: &Output,
) -> FrappeResult<()> {
    let known = entity_names(apps, &[DOCTYPE.0])?;
    let rows = standard_rows(ctx, DOCTYPE, &known[0]).await?;
    let orphans: Vec<String> = rows.orphans.into_iter().map(|(_, name)| name).collect();
    if orphans.is_empty() {
        return Ok(());
    }
    out.line(format!("Orphaned DocType(s) found: {}", orphans.join(", ")));
    for (i, name) in orphans.iter().enumerate() {
        delete(ctx, "DocType", name, true).await?;
        out.write(&progress_bar(
            "Deleting orphaned DocTypes",
            i,
            orphans.len(),
        ));
    }
    commit(ctx).await?;
    out.line("");
    Ok(())
}

pub async fn remove_orphan_entities(
    ctx: &mut Ctx,
    apps: Apps<'_>,
    out: &Output,
) -> FrappeResult<()> {
    let known = entity_names(apps, &ENTITIES.map(|(entity, _)| entity))?;
    for (entity, known) in ENTITIES.into_iter().zip(&known) {
        out.line(format!("Removing orphan {}s", entity.0));
        let rows = standard_rows(ctx, entity, known).await?;
        for (i, name) in &rows.orphans {
            delete_entity(ctx, entity.0, name, (*i, rows.total), out).await?;
        }
        commit(ctx).await?;
    }

    out.line(format!("Removing orphan {DESKTOP_ICON}s"));
    let (total, icons) = orphan_icons(ctx, apps.files).await?;
    for (i, name, reason) in icons {
        match reason {
            Icon::NoFile => delete_entity(ctx, DESKTOP_ICON, &name, (i, total), out).await?,
            Icon::NoModule(module) => {
                out.line(format!("No module named '{module}'"));
                out.line(format!("Deleting entity {DESKTOP_ICON} {name}"));
                karat_db::execute(
                    &mut ctx.db,
                    "delete from `tabDesktop Icon` where `name` = ?",
                    &[Value::from(name)],
                )
                .await?;
            }
        }
    }
    commit(ctx).await
}

/// The icon of a renamed app: its old file is gone, its row still exists.
pub async fn delete_duplicate_icons(
    ctx: &mut Ctx,
    apps: Apps<'_>,
    out: &Output,
) -> FrappeResult<()> {
    for app in apps.installed {
        for name in duplicate_icons(ctx, apps.files, app).await? {
            out.line(format!("Deleting icon {name}"));
            delete(ctx, DESKTOP_ICON, &name, false).await?;
        }
    }
    commit(ctx).await
}

/// Check before migrate changes anything (K-M6-26): the documents that the three steps above will delete must be of
/// types whose delete is already ported, otherwise migrate stops halfway on every attempt.
pub async fn check_deletable(ctx: &mut Ctx, apps: Apps<'_>) -> FrappeResult<()> {
    let mut entities = vec![DOCTYPE];
    entities.extend(ENTITIES);
    let folders: Vec<&str> = entities.iter().map(|(entity, _)| *entity).collect();
    let known = entity_names(apps, &folders)?;
    for (entity, known) in entities.into_iter().zip(&known) {
        let rows = before_sync(standard_rows(ctx, entity, known).await)?;
        let names: Vec<String> = rows.orphans.into_iter().map(|(_, name)| name).collect();
        check_delete(ctx, entity.0, &names).await?;
    }
    let (_, icons) = before_sync(orphan_icons(ctx, apps.files).await)?;
    let mut names: Vec<String> = icons
        .into_iter()
        .filter(|(_, _, reason)| matches!(reason, Icon::NoFile))
        .map(|(_, name, _)| name)
        .collect();
    for app in apps.installed {
        for name in before_sync(duplicate_icons(ctx, apps.files, app).await)? {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    check_delete(ctx, DESKTOP_ICON, &names).await
}

/// The table or the column with the standard mark may not exist before the schema sync; there are no standard rows
/// then.
fn before_sync<T: Default>(rows: FrappeResult<T>) -> FrappeResult<T> {
    match rows {
        Err(e)
            if ["(1146, ", "(1054, "]
                .iter()
                .any(|c| e.message.starts_with(c)) =>
        {
            Ok(T::default())
        }
        rows => rows,
    }
}

async fn check_delete(ctx: &mut Ctx, doctype: &str, names: &[String]) -> FrappeResult<()> {
    if names.is_empty() {
        return Ok(());
    }
    if let Some(reason) = not_ported(guard::precheck_delete(ctx, doctype).await)? {
        let names = super::shorten(names);
        return Err(undeletable(doctype, &format!("{names} ({reason})")));
    }
    let mut kept = Vec::new();
    for name in names {
        let checked = match doctype {
            report::DOCTYPE => report::precheck_trash(ctx, name).await,
            workspace::DOCTYPE => workspace::precheck_trash(ctx, name).await,
            _ => return Ok(()),
        };
        if let Some(reason) = not_ported(checked)? {
            kept.push(format!("{name} ({reason})"));
        }
    }
    if kept.is_empty() {
        return Ok(());
    }
    Err(undeletable(doctype, &super::shorten(&kept)))
}

/// The D-4 message from `checked`; other errors are passed on.
fn not_ported(checked: FrappeResult<()>) -> FrappeResult<Option<String>> {
    match checked {
        Ok(()) => Ok(None),
        Err(e) if e.exc == ExcType::NotImplementedError => Ok(Some(e.message)),
        Err(e) => Err(e),
    }
}

fn undeletable(doctype: &str, names: &str) -> FrappeError {
    // STUB S-DOC-12: delete of a type whose controller is not ported yet.
    FrappeError::not_implemented(format!(
        "{doctype} whose app file no longer exists: {names}. Delete the document in Frappe before moving to Karat, or \
         put its file back in the app"
    ))
}

async fn delete(ctx: &mut Ctx, doctype: &str, name: &str, force: bool) -> FrappeResult<()> {
    let opts = DeleteOpts {
        force,
        ..DeleteOpts::default()
    };
    delete_doc(ctx, doctype, &Value::from(name), &opts).await?;
    Ok(())
}

/// A delete error is printed and the next entity is still processed. A feature that is not ported is not swallowed with
/// it.
async fn delete_entity(
    ctx: &mut Ctx,
    entity: &str,
    name: &str,
    (i, len): (usize, usize),
    out: &Output,
) -> FrappeResult<()> {
    out.line(format!("Deleting entity {entity} {name}"));
    match delete(ctx, entity, name, true).await {
        Ok(()) => out.write(&format!(
            "{}\n",
            progress_bar(&format!("Deleting orphaned {entity}"), i, len)
        )),
        Err(e) if e.exc == ExcType::NotImplementedError => return Err(e),
        Err(e) => {
            out.line(format!(
                "Error occurred while deleting entity: {entity} {name}"
            ));
            out.line(e.to_string());
        }
    }
    Ok(())
}

async fn standard_rows(
    ctx: &mut Ctx,
    (doctype, filter): (&str, &str),
    known: &HashSet<String>,
) -> FrappeResult<Rows> {
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    let sql = format!("select `name` from {table} where {filter} order by `creation` desc");
    let names = names(&karat_db::sql(&mut ctx.db, &sql, &[]).await?);
    Ok(Rows {
        total: names.len(),
        orphans: names
            .into_iter()
            .enumerate()
            .filter(|(_, name)| !known.contains(name))
            .collect(),
    })
}

/// The number of standard Desktop Icons, then those that will be deleted with their positions. `get_app_path(app)`
/// looks for the module `scrub(app)`, so `Frappe` and `karat-fixtures` still point to an installed app.
async fn orphan_icons(
    ctx: &mut Ctx,
    files: &AppFiles,
) -> FrappeResult<(usize, Vec<(usize, String, Icon)>)> {
    let icons = karat_db::sql(
        &mut ctx.db,
        "select `name`, `app` from `tabDesktop Icon` where `standard` = 1 order by `creation` desc",
        &[],
    )
    .await?;
    let mut orphans = Vec::new();
    for (i, icon) in icons.iter().enumerate() {
        let text = |key: &str| icon.get(key).and_then(Value::as_str).unwrap_or_default();
        let (name, app) = (text("name"), scrub(text("app")));
        if app.is_empty() {
            continue;
        }
        let reason = if files.source(&app).is_none() {
            Icon::NoModule(app)
        } else if has_icon_file(files, &app, name)? {
            continue;
        } else {
            Icon::NoFile
        };
        orphans.push((i, name.to_owned(), reason));
    }
    Ok((icons.len(), orphans))
}

/// Icons of type App of `app` whose file is gone, if that app has more than one.
async fn duplicate_icons(ctx: &mut Ctx, files: &AppFiles, app: &str) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabDesktop Icon` where `icon_type` = 'App' and `app` = ? \
         order by `creation` desc",
        &[Value::from(app)],
    )
    .await?;
    let mut lost = Vec::new();
    if rows.len() > 1 {
        for name in names(&rows) {
            if !has_icon_file(files, app, &name)? {
                lost.push(name);
            }
        }
    }
    Ok(lost)
}

fn names(rows: &[karat_db::Row]) -> Vec<String> {
    rows.iter()
        .filter_map(|r| r.get("name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

/// `check_if_record_exists("app", ...)`: `<app>/desktop_icon/<name>.json`. A file that must not be read (a symlink out
/// of the app root) is an error, not a missing file.
fn has_icon_file(files: &AppFiles, app: &str, name: &str) -> FrappeResult<bool> {
    let bytes = files
        .read(app, &format!("desktop_icon/{}.json", scrub(name)))
        .map_err(FrappeError::internal)?;
    Ok(bytes.is_some())
}

/// Standard documents of `app` in `embedded` that are not in `files`, as `<DocType> <name>`.
pub(super) fn missing_documents(
    files: &AppFiles,
    embedded: &AppFiles,
    app: &str,
) -> FrappeResult<Vec<String>> {
    let mut entities = vec![DOCTYPE.0];
    entities.extend(ENTITIES.map(|(entity, _)| entity));
    let installed = [app.to_owned()];
    let names = |files| {
        let apps = Apps {
            files,
            installed: &installed,
        };
        entity_names(apps, &entities)
    };
    let (have, want) = (names(files)?, names(embedded)?);
    let mut missing = Vec::new();
    for ((entity, have), want) in entities.iter().zip(&have).zip(&want) {
        missing.extend(want.difference(have).map(|name| format!("{entity} {name}")));
    }
    missing.sort_unstable();
    Ok(missing)
}

/// `create_entity_file_map(entities)`: the `name` of every `*.json` below an entity folder
/// (`<app>/**/<entity>/**/*.json`), parallel to `entities`.
fn entity_names(apps: Apps<'_>, entities: &[&str]) -> FrappeResult<Vec<HashSet<String>>> {
    let folders: Vec<String> = entities.iter().map(|e| scrub(e)).collect();
    let mut walk = Walk {
        files: apps.files,
        app: "",
        folders: &folders,
        names: vec![HashSet::new(); entities.len()],
    };
    for app in apps.installed {
        walk.app = app;
        let entries = walk.list("", true)?.unwrap_or_default();
        walk.dir("", &entries, &vec![false; entities.len()])?;
    }
    Ok(walk.names)
}

struct Walk<'a> {
    files: &'a AppFiles,
    app: &'a str,
    folders: &'a [String],
    names: Vec<HashSet<String>>,
}

impl Walk<'_> {
    /// The content of directory `path`; `None`: not a directory. `entity`: `path` is an entity folder or is below one.
    /// What cannot be read (a symlink out of the app root, a circular symlink) stops the migrate if it can hold
    /// standard documents, because a missed document is deleted as an orphan; otherwise it counts as empty.
    fn list(&self, path: &str, entity: bool) -> FrappeResult<Option<Vec<String>>> {
        match self.files.list_dir(self.app, path) {
            Ok(entries) => Ok(entries),
            Err(e) if self.may_hold_entities(path, entity) => Err(FrappeError::internal(e)),
            Err(e) => {
                tracing::warn!(app = self.app, path, error = %e, "skipped, not a place for standard documents");
                Ok(Some(Vec::new()))
            }
        }
    }

    /// Assets in `public/` are not documents. Outside entity folders only directories that can still hold an entity
    /// folder.
    fn may_hold_entities(&self, path: &str, entity: bool) -> bool {
        let dir = || self.files.app_path(self.app, path);
        path.split('/').next() != Some("public") && (entity || dir().is_ok_and(|p| p.is_dir()))
    }

    /// `inside[i]`: `dir` is below the `i`-th entity folder. Names that start with a dot do not match the `glob`
    /// pattern.
    fn dir(&mut self, dir: &str, entries: &[String], inside: &[bool]) -> FrappeResult<()> {
        for entry in entries.iter().filter(|e| !e.starts_with('.')) {
            let path = if dir.is_empty() {
                entry.clone()
            } else {
                format!("{dir}/{entry}")
            };
            let below: Vec<bool> = inside
                .iter()
                .zip(self.folders)
                .map(|(inside, folder)| *inside || is_entity_folder(entry, folder))
                .collect();
            if let Some(children) = self.list(&path, below.contains(&true))? {
                self.dir(&path, &children, &below)?;
            } else if entry.ends_with(".json") && inside.contains(&true) {
                self.json(&path, inside)?;
            }
        }
        Ok(())
    }

    fn json(&mut self, path: &str, inside: &[bool]) -> FrappeResult<()> {
        let bytes = self
            .files
            .read(self.app, path)
            .map_err(FrappeError::internal)?
            .unwrap_or_default();
        let json: Json = serde_json::from_slice(&bytes).map_err(|e| {
            FrappeError::new(
                ExcType::JSONDecodeError,
                format!("bad json: {}/{path}: {e}", self.app),
            )
        })?;
        let doc = match &json {
            Json::Array(items) => items.first(),
            doc => Some(doc),
        };
        if let Some(name) = doc.and_then(|d| d.get("name")).and_then(Json::as_str) {
            for (names, _) in self.names.iter_mut().zip(inside).filter(|(_, i)| **i) {
                names.insert(name.to_owned());
            }
        }
        Ok(())
    }
}

/// The Dashboard folder is named `<module>_dashboard`.
fn is_entity_folder(entry: &str, folder: &str) -> bool {
    if folder == "dashboard" {
        entry.ends_with("_dashboard")
    } else {
        entry == folder
    }
}

/// `update_progress_bar(txt, i, l)` outside a terminal.
fn progress_bar(text: &str, i: usize, len: usize) -> String {
    const WIDTH: usize = 40;
    let done = (i + 1) * WIDTH / len;
    let percent = (i + 1) * 100 / len;
    format!("\r{text:<36}: [{:<WIDTH$}] {percent}%", "=".repeat(done))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::install::sync::IMPORTERS;
    use karat_core::DocMeta;
    use karat_doc::controller::{self, Event, Use};

    /// K-M6-26: a type that can be imported from app files must also be deletable as an orphan. Without that an app
    /// that drops such a document in its next version can no longer be migrated. Porting the insert of a type means
    /// porting its delete too.
    #[test]
    fn importable_is_deletable() {
        let mut importable = Vec::new();
        for doctype in [DOCTYPE]
            .into_iter()
            .chain(ENTITIES)
            .map(|(doctype, _)| doctype)
            .chain([DESKTOP_ICON])
        {
            let meta = DocMeta::new(doctype);
            let status = controller::registry().status(&meta);
            let import = [Use::InternalInsert, Use::Save];
            if !IMPORTERS.contains(&doctype) && !import.into_iter().any(|u| status.allows(u)) {
                continue;
            }
            importable.push(doctype);
            assert!(status.allows(Use::Delete), "{doctype}: delete refused");
            // Deleting a DocType does not run document events.
            if doctype == DOCTYPE.0 {
                continue;
            }
            for ev in [Event::OnTrash, Event::OnChange, Event::AfterDelete] {
                let claimed =
                    controller::controller_of(&meta).is_some_and(|c| c.events().contains(&ev));
                assert!(
                    claimed || !controller::core_hook(doctype, ev).unwrap(),
                    "{doctype}: {} is not ported yet",
                    ev.as_str()
                );
            }
        }
        for doctype in [DOCTYPE.0, workspace::DOCTYPE, report::DOCTYPE] {
            assert!(importable.contains(&doctype), "{doctype}: {importable:?}");
        }
    }

    fn installed(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// Nested folders, a JSON list, Dashboard folders, and names that start with a dot.
    #[test]
    fn entity_file_map() {
        let root = std::env::temp_dir().join(format!("karat-orphans-{}", std::process::id()));
        let app = root.join("uji/uji");
        for (path, text) in [
            ("core/doctype/a_b/a_b.json", r#"{"name": "A B"}"#),
            (
                "core/doctype/a_b/test_records.json",
                r#"[{"name": "Pertama"}, {"name": "Kedua"}]"#,
            ),
            ("core/doctype/a_b/kosong.json", "[]"),
            ("core/doctype/a_b/tanpa_nama.json", r#"{"x": 1}"#),
            ("core/doctype/a_b/report/r.json", r#"{"name": "R"}"#),
            ("core/core_dashboard/d/d.json", r#"{"name": "D"}"#),
            ("core/dashboard/e/e.json", r#"{"name": "E"}"#),
            ("core/.doctype/x/x.json", r#"{"name": "Tersembunyi"}"#),
            ("core/doctype/.x.json", "bukan json"),
            ("core/lain/y.json", "bukan json"),
        ] {
            let path = app.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let files = AppFiles::new(&root);
        let installed = installed(&["uji"]);
        let apps = Apps {
            files: &files,
            installed: &installed,
        };
        let sorted = |set: &HashSet<String>| {
            let mut names: Vec<_> = set.iter().cloned().collect();
            names.sort();
            names
        };
        let names = entity_names(apps, &["DocType", "Report", "Dashboard"]).unwrap();
        assert_eq!(sorted(&names[0]), ["A B", "Pertama", "R"]);
        assert_eq!(sorted(&names[1]), ["R"]);
        assert_eq!(sorted(&names[2]), ["D"]);

        std::fs::write(app.join("core/doctype/a_b/rusak.json"), "{").unwrap();
        let err = entity_names(apps, &["DocType"]).unwrap_err();
        assert!(err.to_string().contains("bad json: uji/core"), "{err}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A symlink out of the app root is not a missing file, but it only stops the migrate where standard documents can
    /// be.
    #[test]
    fn symlink_leaving_root_stops() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("karat-orphans-ln-{}", std::process::id()));
        let (apps_dir, outside) = (root.join("apps"), root.join("luar"));
        let app = apps_dir.join("uji/uji");
        for dir in ["core/report/r", "desktop_icon", "public"] {
            std::fs::create_dir_all(app.join(dir)).unwrap();
        }
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("x.json"), r#"{"name": "X"}"#).unwrap();
        std::fs::write(app.join("core/report/r/r.json"), r#"{"name": "R"}"#).unwrap();
        let files = AppFiles::new(&apps_dir);
        let installed = installed(&["uji"]);
        let apps = Apps {
            files: &files,
            installed: &installed,
        };
        let file = outside.join("x.json");
        for (link, target, message) in [
            ("public/node_modules", outside.as_path(), None),
            ("public/report", &outside, None),
            ("core/README.json", &file, None),
            ("core/putar", &app.join("core/putar"), None),
            ("core/lain", &outside, Some("outside the app root")),
            ("core/report/x", &outside, Some("outside the app root")),
            ("core/report/r/x.json", &file, Some("outside the app root")),
            (
                "core/report/putar",
                &app.join("core/report/putar"),
                Some("failed to read"),
            ),
        ] {
            let link = app.join(link);
            symlink(target, &link).unwrap();
            let names = entity_names(apps, &["Report"]);
            std::fs::remove_file(&link).unwrap();
            match (names, message) {
                (Ok(names), None) => assert!(names[0].iter().eq(["R"]), "{names:?}"),
                (Err(e), Some(message)) => assert!(e.to_string().contains(message), "{e}"),
                (outcome, _) => panic!("{}: {outcome:?}", link.display()),
            }
        }

        assert!(!has_icon_file(&files, "uji", "X").unwrap());
        assert!(!has_icon_file(&files, "tidak_ada", "X").unwrap());
        symlink(&file, app.join("desktop_icon/x.json")).unwrap();
        let err = has_icon_file(&files, "uji", "X").unwrap_err();
        assert!(err.to_string().contains("outside the app root"), "{err}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Documents that are in the package but not in the source in use, per DocType; extra ones in the source are not
    /// counted.
    #[test]
    fn pack_documents_missing_from_source() {
        let root = std::env::temp_dir().join(format!("karat-hilang-{}", std::process::id()));
        for (side, folder, name) in [
            ("paket", "page", "Sama"),
            ("paket", "page", "Hilang"),
            ("paket", "report", "Sama"),
            ("sumber", "page", "Sama"),
            ("sumber", "page", "Baru"),
        ] {
            let dir = root.join(side).join("uji/uji/core").join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let doc = serde_json::json!({ "name": name });
            std::fs::write(dir.join(format!("{name}.json")), doc.to_string()).unwrap();
        }
        let [source, pack] = ["sumber", "paket"].map(|side| AppFiles::new(root.join(side)));
        let missing = missing_documents(&source, &pack, "uji").unwrap();
        assert_eq!(missing, ["Page Hilang", "Report Sama"]);
        assert!(missing_documents(&pack, &pack, "uji").unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Counts per entity of frappe v16.63.1, taken from `reference/frappe` with the same `glob`.
    #[test]
    fn frappe_pack_map_is_complete() {
        let files = AppFiles::layered(
            "/tidak/ada",
            vec![("frappe".to_owned(), karat_upstream::frappe_app())],
        );
        let installed = installed(&["frappe"]);
        let apps = Apps {
            files: &files,
            installed: &installed,
        };
        let mut entities = vec!["DocType"];
        entities.extend(ENTITIES.map(|(entity, _)| entity));
        let names = entity_names(apps, &entities).unwrap();
        let counts: Vec<usize> = names.iter().map(HashSet::len).collect();
        assert_eq!(counts, [340, 10, 0, 16, 13, 3, 15, 2, 1, 1]);
        assert!(names[0].contains("DocType") && names[1].contains("Flow"));
    }

    #[test]
    fn progress_bar_text() {
        assert_eq!(
            progress_bar("Deleting orphaned DocTypes", 0, 1),
            format!(
                "\r{:<36}: [{}] 100%",
                "Deleting orphaned DocTypes",
                "=".repeat(40)
            )
        );
        assert_eq!(
            progress_bar("x", 0, 3),
            format!("\r{:<36}: [{:<40}] 33%", "x", "=".repeat(13))
        );
    }
}
