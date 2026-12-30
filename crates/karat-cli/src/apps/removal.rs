//! The deletion part of `remove_app` (`frappe/installer.py` 480-606, 973-1023) and the checks before it.
//!
//! Every step reads the DB when it runs, as upstream, so a retry after a failure only finds what is left.

use crate::install::{self, frappe_hooks};
use crate::migrate::output::Output;
use karat_core::cache::CacheKind;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::globals::with_installed_apps;
use karat_db::query::QueryOutput;
use karat_db::query::dbutil::{self, SetOpts, Values, ValuesOpts};
use karat_db::schema::ddl::sql_ddl;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{guard, pyval};
use karat_meta::query_env::CtxEnv;
use karat_sdk::hooks::{app_hooks, site_hooks};
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// `_get_module_linked_doctype_field_map`: DocTypes that are always deleted first, all through the `module` field.
const FIRST_LINKED: [&str; 4] = ["Workspace", "Report", "Page", "Web Form"];

/// How far the deletion has got; decides what is left after an error.
#[derive(Debug, Default)]
pub struct Progress {
    dropping: AtomicBool,
    removed: AtomicBool,
}

impl Progress {
    /// Past the first `DROP TABLE`, so it can no longer be rolled back.
    pub fn dropping(&self) -> bool {
        self.dropping.load(Ordering::SeqCst)
    }

    /// The app is no longer in `installed_apps`.
    pub fn removed(&self) -> bool {
        self.removed.load(Ordering::SeqCst)
    }
}

/// One `remove_app` run after the confirmation and the backup.
pub struct Removal {
    app: String,
    dry_run: bool,
    out: Output,
    progress: Arc<Progress>,
}

impl Removal {
    pub fn new(app: &str, dry_run: bool, out: Output) -> Self {
        Self {
            app: app.to_owned(),
            dry_run,
            out,
            progress: Arc::default(),
        }
    }

    pub fn progress(&self) -> Arc<Progress> {
        self.progress.clone()
    }

    /// `flags.in_uninstall` is turned off on every way out, and then all site caches are dropped: also after a failure
    /// in the middle, because some DocTypes may already be gone.
    pub async fn run(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        ctx.flags.in_uninstall = true;
        let result = self.steps(ctx).await;
        ctx.flags.in_uninstall = false;
        if self.dry_run {
            return result;
        }
        if result.is_err() {
            ctx.db.rollback_and_chain().await?;
        }
        ctx.site.epochs.bump(CacheKind::All);
        match install::clear_cache(ctx).await {
            Err(e) if result.is_ok() => Err(e),
            Err(e) => {
                // The first error is still the one reported.
                tracing::error!(app = %self.app, error = %e, "site cache not cleared after a failed uninstall");
                result
            }
            Ok(()) => result,
        }
    }

    async fn steps(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        let app = self.app.as_str();
        let hooks = app_hooks(app).map_err(FrappeError::internal)?;
        let patches = install::patch_lines(ctx, app)?;
        if !self.dry_run {
            // Repeated in the transaction that deletes: the site content can change during the confirmation and the
            // backup.
            precheck(ctx, app).await?;
            for path in hooks.strs("before_uninstall") {
                install::run_hook(ctx, path, app).await?;
            }
            let site = site_hooks(&ctx.site, &mut ctx.db).await?;
            for path in site.strs("before_app_uninstall") {
                install::run_hook(ctx, path, app).await?;
            }
        }
        let modules = owned_modules(ctx, app).await?;
        self.delete_sidebars(ctx, &modules).await?;
        let doctypes = self.delete_modules(ctx, &modules).await?;
        // From here on the app's tables disappear one by one, so its own document hooks (`doc_events`, also for `*`) no
        // longer run (DEV-88).
        let mut rest = install::installed_apps(ctx).await?;
        rest.retain(|other| other != app);
        with_installed_apps(rest, self.drop_and_release(ctx, &modules, &doctypes)).await?;
        if self.dry_run {
            return Ok(());
        }
        install::forget_skipped_patches(ctx, &patches).await?;
        install::delist(ctx, app).await?;
        self.progress.removed.store(true, Ordering::SeqCst);
        install::after_delist(ctx, app).await?;
        install::clear_cache(ctx).await?;
        for path in hooks.strs("after_uninstall") {
            install::run_hook(ctx, path, app).await?;
        }
        let site = site_hooks(&ctx.site, &mut ctx.db).await?;
        for path in site.strs("after_app_uninstall") {
            install::run_hook(ctx, path, app).await?;
        }
        Ok(())
    }

    /// `_delete_doctypes`, the app's Module Defs, then the release of documents that belong to the site.
    async fn drop_and_release(
        &self,
        ctx: &mut Ctx,
        modules: &[String],
        doctypes: &[String],
    ) -> FrappeResult<()> {
        let app = self.app.as_str();
        self.drop_doctypes(ctx, doctypes).await?;
        for module in modules {
            self.out
                .line(format!("* removing Module Def '{module}'..."));
            self.delete(ctx, "Module Def", &Value::from(module.as_str()))
                .await?;
        }
        self.release(
            ctx,
            "Module Def",
            "app_name",
            "custom Module Def",
            custom_modules(app),
        )
        .await?;
        self.release(ctx, "Sidebar", "app", "site Sidebar", own_sidebars(app))
            .await
    }

    /// `_delete_app_sidebars`. The only delete here that runs `on_trash`.
    async fn delete_sidebars(&self, ctx: &mut Ctx, modules: &[String]) -> FrappeResult<()> {
        for sidebar in app_sidebars(ctx, &self.app, modules).await? {
            self.out.line(format!(
                "* removing Sidebar '{}' and its layers...",
                pyval::cstr(&sidebar)
            ));
            if self.dry_run {
                continue;
            }
            let opts = DeleteOpts {
                force: true,
                ignore_permissions: true,
                ..DeleteOpts::default()
            };
            for layer in layers(ctx, &sidebar).await? {
                delete_doc(ctx, "Custom Sidebar", &layer, &opts).await?;
            }
            delete_doc(ctx, "Sidebar", &sidebar, &opts).await?;
        }
        Ok(())
    }

    /// `_delete_modules`: Singles and documents that link to the modules; the result is the DocTypes whose tables still
    /// have to be dropped.
    async fn delete_modules(&self, ctx: &mut Ctx, modules: &[String]) -> FrappeResult<Vec<String>> {
        let mut drop = Vec::new();
        let linked = linked_doctypes(ctx).await?;
        for module in modules {
            self.out.line(format!("Deleting Module '{module}'"));
            for (name, single) in module_doctypes(ctx, module).await? {
                self.out.line(format!("* removing DocType '{name}'..."));
                if self.dry_run {
                    continue;
                }
                if single {
                    let doc = Value::from(name.as_str());
                    self.delete(ctx, &name, &doc).await?;
                    self.delete(ctx, "DocType", &doc).await?;
                } else {
                    drop.push(name);
                }
            }
            for (doctype, field) in &linked {
                for record in get_all(ctx, doctype, json!([[doctype, field, "=", module]])).await? {
                    self.out.line(format!(
                        "* removing {doctype} '{}'...",
                        pyval::cstr(&record)
                    ));
                    self.delete(ctx, doctype, &record).await?;
                }
            }
        }
        drop.sort();
        drop.dedup();
        Ok(drop)
    }

    /// `_delete_doctypes`: ordered by name; upstream uses the order of a `set()`.
    async fn drop_doctypes(&self, ctx: &mut Ctx, doctypes: &[String]) -> FrappeResult<()> {
        for name in doctypes {
            self.out.line(format!("* dropping Table for '{name}'..."));
            let table = karat_db::quote_ident(&karat_db::table_name(name));
            self.progress.dropping.store(true, Ordering::SeqCst);
            sql_ddl(ctx, &format!("DROP TABLE IF EXISTS {table}")).await?;
            self.delete(ctx, "DocType", &Value::from(name.as_str()))
                .await?;
        }
        Ok(())
    }

    /// `release_custom_module_placements` and `release_site_sidebars`: documents that belong to the site stay without
    /// this app.
    async fn release(
        &self,
        ctx: &mut Ctx,
        doctype: &str,
        field: &str,
        label: &str,
        filters: Json,
    ) -> FrappeResult<()> {
        for name in get_all(ctx, doctype, filters).await? {
            self.out.line(format!(
                "* releasing {label} '{}' from '{}'...",
                pyval::cstr(&name),
                self.app
            ));
            if self.dry_run {
                continue;
            }
            let site = ctx.site.clone();
            let mut log = Vec::new();
            dbutil::set_value(
                &mut CtxEnv::new(ctx),
                &site,
                doctype,
                Some(&name.to_json()),
                &[(field.to_owned(), Value::Null)],
                &SetOpts::default(),
                &mut log,
            )
            .await?;
        }
        Ok(())
    }

    /// `frappe.delete_doc(doctype, name, ignore_on_trash=True, force=True)`.
    async fn delete(&self, ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
        if self.dry_run {
            return Ok(());
        }
        let opts = DeleteOpts {
            force: true,
            ignore_on_trash: true,
            ..DeleteOpts::default()
        };
        delete_doc(ctx, doctype, name, &opts).await?;
        Ok(())
    }
}

/// The documents to delete must be of types whose delete is already ported, and the uninstall hooks must be runnable
/// (K-M6-26). All obstacles are reported at once.
pub async fn precheck(ctx: &mut Ctx, app: &str) -> FrappeResult<()> {
    let hooks = app_hooks(app).map_err(FrappeError::internal)?;
    let site = site_hooks(&ctx.site, &mut ctx.db).await?;
    for (hooks, keys) in [
        (&hooks, ["before_uninstall", "after_uninstall"]),
        (&site, ["before_app_uninstall", "after_app_uninstall"]),
    ] {
        for path in keys.iter().flat_map(|key| hooks.strs(key)) {
            install::check_hook(path)?;
        }
    }

    let modules = owned_modules(ctx, app).await?;
    let sidebars = app_sidebars(ctx, app, &modules).await?;
    let mut doomed: Vec<(String, Vec<Value>)> = Vec::new();
    for sidebar in &sidebars {
        doomed.push(("Custom Sidebar".to_owned(), layers(ctx, sidebar).await?));
    }
    doomed.push(("Sidebar".to_owned(), sidebars));
    let linked = linked_doctypes(ctx).await?;
    let mut doctypes = Vec::new();
    for module in &modules {
        for (name, single) in module_doctypes(ctx, module).await? {
            let doc = Value::from(name.as_str());
            if single {
                doomed.push((name, vec![doc.clone()]));
            }
            doctypes.push(doc);
        }
        for (doctype, field) in &linked {
            let records = get_all(ctx, doctype, json!([[doctype, field, "=", module]])).await?;
            doomed.push((doctype.clone(), records));
        }
    }
    doomed.push(("DocType".to_owned(), doctypes));
    let names = modules.iter().map(|m| Value::from(m.as_str())).collect();
    doomed.push(("Module Def".to_owned(), names));
    for (doctype, names) in frappe_hooks::uninstall_documents(ctx, app).await? {
        doomed.push((doctype.to_owned(), names));
    }

    let mut kept = Vec::new();
    for (doctype, names) in by_type(doomed) {
        if let Some(reason) = undeletable(ctx, &doctype).await? {
            kept.push(format!("{doctype} {} ({reason})", shorten(&names)));
        }
    }
    if kept.is_empty() {
        return Ok(());
    }
    // STUB S-DOC-12: delete of a type whose controller is not ported yet.
    Err(FrappeError::not_implemented(format!(
        "uninstall-app {app} stopped before changing anything, because Karat cannot delete these documents yet: {}. Delete \
         them through Frappe, then try again",
        kept.join("; ")
    )))
}

/// Merges names per DocType by first occurrence; types without documents are dropped.
fn by_type(doomed: Vec<(String, Vec<Value>)>) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (doctype, names) in doomed {
        let names = names.iter().map(pyval::cstr);
        match out.iter_mut().find(|(known, _)| *known == doctype) {
            Some((_, all)) => all.extend(names),
            None => out.push((doctype, names.collect())),
        }
    }
    out.retain(|(_, names)| !names.is_empty());
    out
}

fn shorten(names: &[String]) -> String {
    const MAX: usize = 10;
    match names.len().checked_sub(MAX) {
        Some(rest) if rest > 0 => format!("{}, and {rest} more", names[..MAX].join(", ")),
        _ => names.join(", "),
    }
}

/// The reason why Karat cannot delete documents of `doctype`.
async fn undeletable(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<String>> {
    if karat_meta::get_meta(ctx, doctype).await?.is_virtual() {
        return Ok(Some("virtual DocType".to_owned()));
    }
    match guard::precheck_delete(ctx, doctype).await {
        Ok(()) => Ok(None),
        Err(e) if e.exc == ExcType::NotImplementedError => Ok(Some(e.message)),
        Err(e) => Err(e),
    }
}

/// `frappe.get_all(doctype, filters=filters, pluck="name")`.
pub(crate) async fn get_all(
    ctx: &mut Ctx,
    doctype: &str,
    filters: Json,
) -> FrappeResult<Vec<Value>> {
    let opts = ValuesOpts {
        pluck: true,
        ..ValuesOpts::default()
    };
    let mut log = Vec::new();
    let found = dbutil::get_values(
        &mut CtxEnv::new(ctx),
        doctype,
        Some(&filters),
        &json!("name"),
        &opts,
        &mut log,
    )
    .await?;
    Ok(match found {
        Values::Rows(QueryOutput::Pluck(names)) => names,
        _ => Vec::new(),
    })
}

/// `get_app_owned_modules(app)`: a module made on the site (`custom` 1) does not belong to the app even if it uses its
/// name.
async fn owned_modules(ctx: &mut Ctx, app: &str) -> FrappeResult<Vec<String>> {
    let filters = json!([
        ["Module Def", "app_name", "=", app],
        ["Module Def", "custom", "=", 0]
    ]);
    let names = get_all(ctx, "Module Def", filters).await?;
    Ok(names.iter().map(pyval::cstr).collect())
}

fn custom_modules(app: &str) -> Json {
    json!([
        ["Module Def", "app_name", "=", app],
        ["Module Def", "custom", "=", 1]
    ])
}

/// Sidebars made on the site that only point to the app.
fn own_sidebars(app: &str) -> Json {
    sidebars_without_module(app, 0)
}

fn sidebars_without_module(app: &str, standard: i64) -> Json {
    json!([
        ["Sidebar", "app", "=", app],
        ["Sidebar", "module", "is", "not set"],
        ["Sidebar", "standard", "=", standard],
    ])
}

/// The app's standard sidebars without a module, then the Sidebars in the app's modules.
async fn app_sidebars(ctx: &mut Ctx, app: &str, modules: &[String]) -> FrappeResult<Vec<Value>> {
    let mut found = get_all(ctx, "Sidebar", sidebars_without_module(app, 1)).await?;
    if !modules.is_empty() {
        let filters = json!([["Sidebar", "module", "in", modules]]);
        found.extend(get_all(ctx, "Sidebar", filters).await?);
    }
    Ok(found)
}

async fn layers(ctx: &mut Ctx, sidebar: &Value) -> FrappeResult<Vec<Value>> {
    let filters = json!([["Custom Sidebar", "sidebar", "=", sidebar.to_json()]]);
    get_all(ctx, "Custom Sidebar", filters).await
}

/// The DocTypes of a module (including custom ones) and their `issingle`.
async fn module_doctypes(ctx: &mut Ctx, module: &str) -> FrappeResult<Vec<(String, bool)>> {
    let names = get_all(ctx, "DocType", json!([["DocType", "module", "=", module]])).await?;
    let singles = get_all(
        ctx,
        "DocType",
        json!([
            ["DocType", "module", "=", module],
            ["DocType", "issingle", "=", 1]
        ]),
    )
    .await?;
    let singles: HashSet<String> = singles.iter().map(pyval::cstr).collect();
    Ok(names
        .iter()
        .map(pyval::cstr)
        .map(|name| {
            let single = singles.contains(&name);
            (name, single)
        })
        .collect())
}

/// `_get_module_linked_doctype_field_map()`: DocTypes that have a table and a Link field to Module Def, except
/// `DocType`.
async fn linked_doctypes(ctx: &mut Ctx) -> FrappeResult<Vec<(String, String)>> {
    let mut map: Vec<(String, String)> = FIRST_LINKED
        .map(|dt| (dt.to_owned(), "module".to_owned()))
        .into();
    let text =
        |row: &karat_db::Row, column: &str| row.get(column).map(pyval::cstr).unwrap_or_default();
    let tables: HashSet<String> = karat_db::sql(
        &mut ctx.db,
        "SELECT `table_name` AS `name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE()",
        &[],
    )
    .await?
    .iter()
    .map(|row| text(row, "name"))
    .collect();
    let fields = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent`, `fieldname` FROM `tabDocField` WHERE `fieldtype` = 'Link' AND `options` = 'Module Def' \
         AND `parent` IN (SELECT `name` FROM `tabDocType`) ORDER BY `creation`",
        &[],
    )
    .await?;
    for row in &fields {
        let (doctype, field) = (text(row, "parent"), text(row, "fieldname"));
        if doctype != "DocType"
            && tables.contains(&karat_db::table_name(&doctype))
            && !map.iter().any(|(known, _)| *known == doctype)
        {
            map.push((doctype, field));
        }
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_grouped_per_type() {
        let names = |n: &[&str]| n.iter().map(|n| Value::from(*n)).collect::<Vec<_>>();
        let doomed = vec![
            ("Page".to_owned(), names(&["a"])),
            ("Report".to_owned(), Vec::new()),
            ("Page".to_owned(), names(&["b"])),
        ];
        assert_eq!(
            by_type(doomed),
            [("Page".to_owned(), vec!["a".to_owned(), "b".to_owned()])]
        );
    }

    #[test]
    fn long_list_is_shortened() {
        let names: Vec<String> = (0..12).map(|i| i.to_string()).collect();
        assert_eq!(shorten(&names[..10]), "0, 1, 2, 3, 4, 5, 6, 7, 8, 9");
        assert_eq!(shorten(&names), "0, 1, 2, 3, 4, 5, 6, 7, 8, 9, and 2 more");
    }
}
