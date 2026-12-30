//! Checks before the first write of `install_app` (ADR 0003 rule, K-M5-70). The installation commits per file, so
//! whatever is certain to be answered with D-4 halfway, and any unreadable file, is answered before the prerequisites
//! are installed and before `before_install`. File content that normal validation rejects still fails in its place, as
//! upstream.
//!
//! `frappe` is not checked: the tables read here do not exist yet, and its rows other than DocType come from the seed
//! (U5 option B).
//!
//! `karat migrate` uses the same checks for all installed apps, including `frappe`, only for the files that will be
//! imported ([`check_updates`]).

use super::import_file::{doctype_of, import_use, is_current, read_docs};
use super::sync::{
    check_desktop_icons, check_importable, doc_files, extra_types, module_list, sorted_dir,
};
use super::{INSTALLED_APPLICATIONS, InstallError, empty_singles, single_use, uses_desktop_icons};
use crate::post_schema_updates::{SCHEDULED_JOB_TYPE, dashboard_files, fixture_files};
use karat_core::{AppFiles, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::controller::Use;
use karat_doc::custom::property_setter;
use karat_doc::{custom_sidebar, dispatch, module_def, pyval, workspace};
use karat_meta::modules::{DoctypeDir, scrub};
use karat_sdk::hooks::keys::required_app_name;
use karat_sdk::hooks::{app_hooks, raw_app_hooks, site_hooks};
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const ROLE: &str = "Role";

/// Checks `app` and its prerequisites that are not installed yet. `ctx.flags.in_install` is already on, so guards that
/// the installation silences are silent here too.
pub(super) async fn check(
    ctx: &mut Ctx,
    app: &str,
    installed: &[String],
    force: bool,
) -> Result<(), InstallError> {
    let paths = super::server_paths(ctx)?;
    let mut plan = Plan::new(installed, force.then_some(app));
    plan.add(&|name| requirements(&paths.apps, name), app)?;
    if plan.order.is_empty() || plan.order.iter().any(|a| a == "frappe") {
        return Ok(());
    }
    if let Some(other) = installed.iter().find(|a| raw_app_hooks(a).is_none()) {
        return Err(super::unknown_installed(ctx, other).into());
    }
    if uses_desktop_icons(ctx).await? {
        // STUB S-DOC-12: the Desktop Icon controller is not ported yet (`after_app_install`,
        // `import_desktop_icon_fixtures`).
        return Err(FrappeError::not_implemented(
            "installing an app with Desktop Settings Desktop Icons",
        )
        .into());
    }
    let mut check = Check::default();
    let site = site_hooks(&ctx.site, &mut ctx.db)
        .await
        .map_err(FrappeError::from)?;
    let mut extra = extra_types(&site);
    for name in &plan.order {
        for module in module_list(&paths.apps, name)? {
            module_def::rename_conflicting_custom_module(ctx, &module).await?;
        }
        for rel in doc_files(&paths.apps, name, &extra)? {
            for doc in read_docs(ctx, name, &rel)?.unwrap_or_default() {
                check_importable(ctx, name, &rel, doctype_of(&doc)?).await?;
                check.incoming(&doc);
            }
        }
        // The hooks of an app apply to the apps after it: `get_hooks` reads the apps that are already installed.
        let hooks = app_hooks(name).map_err(FrappeError::internal)?;
        extra.extend(extra_types(&hooks));
    }
    check.framework_rows(ctx).await?;
    check.singles(ctx).await?;
    for name in &plan.order {
        for file in fixture_files(&paths.apps, name)? {
            let rel = format!("fixtures/{file}");
            check.docs(ctx, name, &rel, true).await?;
        }
        for rel in dashboard_files(&paths.apps, name)? {
            check.docs(ctx, name, &rel, false).await?;
        }
    }
    Ok(())
}

/// What `karat migrate` writes for the apps `installed`. `ctx.flags.in_migrate` is already on.
pub(crate) struct Migration<'a> {
    pub installed: &'a [String],
    pub skip_fixtures: bool,
    /// There is a Rust app patch that will run.
    pub patches: bool,
}

/// D-4s that are certain in the middle of a migrate: standard documents, fixtures, and dashboards that will be
/// imported, and documents that the migrate steps write themselves.
pub(crate) async fn check_updates(ctx: &mut Ctx, migration: &Migration<'_>) -> FrappeResult<()> {
    let paths = super::server_paths(ctx)?;
    let extra = extra_types(site_hooks(&ctx.site, &mut ctx.db).await?.as_ref());
    let mut check = Check::default();
    for app in migration.installed {
        check.modules(ctx, &paths.apps, app).await?;
    }
    if migration.patches {
        check.in_patch = true;
        check.insert(ctx, "Patch Log", None, true).await?;
    }
    // `_patch_mode` is on during `sync_for`.
    check.in_patch = true;
    for app in migration.installed {
        check_desktop_icons(ctx, &paths.apps, app).await?;
        for rel in doc_files(&paths.apps, app, &extra)? {
            if !is_current(ctx, app, &rel).await? {
                check.standard(ctx, app, &rel).await?;
            }
        }
    }
    check.doctype_rows(ctx).await?;
    check.in_patch = false;
    check.migrate_rows(ctx).await?;
    for app in migration.installed {
        if !migration.skip_fixtures {
            for file in fixture_files(&paths.apps, app)? {
                check
                    .docs(ctx, app, &format!("fixtures/{file}"), true)
                    .await?;
            }
        }
        for rel in dashboard_files(&paths.apps, app)? {
            if !is_current(ctx, app, &rel).await? {
                check.docs(ctx, app, &rel, false).await?;
            }
        }
        check.customizations(ctx, &paths.apps, app).await?;
    }
    Ok(())
}

/// The `required_apps` of one app as app names; `None` = unknown app.
fn requirements(files: &AppFiles, app: &str) -> Option<Vec<String>> {
    let hooks = app_hooks(app)
        .ok()
        .filter(|_| files.source(app).is_some())?;
    let names = hooks.strs("required_apps").into_iter();
    Some(names.map(|r| required_app_name(r).to_owned()).collect())
}

/// The apps to install, in `install_app` order (prerequisites first).
struct Plan<'a> {
    installed: &'a [String],
    /// Apps that are reinstalled (`--force`).
    again: Option<&'a str>,
    /// The chain of prerequisites being traced.
    open: Vec<String>,
    seen: HashSet<String>,
    order: Vec<String>,
}

impl<'a> Plan<'a> {
    fn new(installed: &'a [String], again: Option<&'a str>) -> Self {
        Self {
            installed,
            again,
            open: Vec::new(),
            seen: HashSet::new(),
            order: Vec::new(),
        }
    }

    /// Installed apps are traced too: `install_app` calls their prerequisites before it sees that the app is already
    /// installed, so circular prerequisites always loop there.
    fn add(
        &mut self,
        required: &impl Fn(&str) -> Option<Vec<String>>,
        app: &str,
    ) -> Result<(), InstallError> {
        let looped = self.open.iter().any(|a| a == app);
        self.open.push(app.to_owned());
        if looped {
            let chain = self.open.join(" -> ");
            return Err(FrappeError::new(
                ExcType::RecursionError,
                format!("circular required_apps: {chain}"),
            )
            .into());
        }
        if self.seen.insert(app.to_owned()) {
            let names = required(app).ok_or_else(|| InstallError::UnknownApp(app.to_owned()))?;
            for name in &names {
                self.add(required, name)?;
            }
            if self.again == Some(app) || !self.installed.iter().any(|a| a == app) {
                self.order.push(app.to_owned());
            }
        }
        self.open.pop();
        Ok(())
    }
}

/// `frappe.db.exists(doctype, name)`.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<bool> {
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    let sql = format!("SELECT `name` FROM {table} WHERE `name` = ? LIMIT 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
    Ok(!rows.is_empty())
}

#[derive(Default)]
struct Check {
    /// Meta from the DocType files that will be imported, enough for the controller status ([`karat_doc::controller`]).
    metas: HashMap<String, Arc<DocMeta>>,
    /// Roles named by the permissions of those DocTypes.
    roles: HashSet<String>,
    /// `flags.in_patch` as it is when the document is really written. Only on while the guard is read: meta loaded with
    /// that flag does not contain Custom DocPerm.
    in_patch: bool,
    /// The `(DocType, internal path, with validation, in_patch)` tuples already checked.
    done: HashSet<(String, bool, bool, bool)>,
}

impl Check {
    /// Records the DocType that `doc` defines.
    fn incoming(&mut self, doc: &Map<String, Json>) {
        let name = doc.get("name").and_then(Json::as_str);
        let (Some(name), Some("DocType")) = (name, doc.get("doctype").and_then(Json::as_str))
        else {
            return;
        };
        let mut meta = DocMeta::new(name);
        meta.attrs = doc
            .iter()
            .filter(|(_, v)| !v.is_array())
            .map(|(k, v)| (k.clone(), pyval::from_json(v)))
            .collect();
        self.metas.insert(name.to_owned(), Arc::new(meta));
        let permissions = doc.get("permissions").and_then(Json::as_array);
        let roles = permissions.into_iter().flatten();
        self.roles
            .extend(roles.filter_map(|p| p.get("role")?.as_str().map(str::to_owned)));
    }

    /// Meta of `doctype`: the file that will be imported, then the DB. `None` = the DocType does not exist; the
    /// installer skips it.
    async fn meta(&self, ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<Arc<DocMeta>>> {
        if let Some(meta) = self.metas.get(doctype) {
            return Ok(Some(meta.clone()));
        }
        match karat_meta::get_meta(ctx, doctype)
            .await
            .map_err(FrappeError::from)
        {
            Ok(meta) => Ok(Some(meta)),
            Err(e) if e.exc.is_a(ExcType::DoesNotExistError) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn insert(
        &mut self,
        ctx: &mut Ctx,
        doctype: &str,
        use_: Option<Use>,
        validate: bool,
    ) -> FrappeResult<()> {
        let key = (doctype.to_owned(), use_.is_some(), validate, self.in_patch);
        if !self.done.insert(key) {
            return Ok(());
        }
        let Some(meta) = self.meta(ctx, doctype).await? else {
            return Ok(());
        };
        let use_ = use_.unwrap_or(Use::Save);
        ctx.flags.in_patch = self.in_patch;
        let checked = dispatch::precheck_insert(ctx, &meta, use_, validate).await;
        ctx.flags.in_patch = false;
        checked
    }

    /// Rows that the installer writes for every app.
    async fn framework_rows(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let internal = Some(Use::InternalInsert);
        for (doctype, use_, validate) in [
            (module_def::DOCTYPE, internal, true),
            (karat_doc::doctype::DOCTYPE, internal, false),
            (ROLE, None, true),
            (INSTALLED_APPLICATIONS, internal, true),
            (SCHEDULED_JOB_TYPE, None, true),
        ] {
            self.insert(ctx, doctype, use_, validate).await?;
        }
        self.domains(ctx).await
    }

    /// `make_module_and_roles`: a Domain named by a DocType is created if it does not exist.
    async fn domains(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let domains: Vec<Value> = self
            .metas
            .values()
            .filter_map(|m| m.get("restrict_to_domain"))
            .filter(|v| pyval::truthy(v))
            .cloned()
            .collect();
        for domain in domains {
            if !exists(ctx, "Domain", &domain).await? {
                self.insert(ctx, "Domain", None, true).await?;
            }
        }
        Ok(())
    }

    /// `sync_module_defs`: modules of `app` without a row yet, including those whose name is used by a module made on
    /// the site.
    async fn modules(&mut self, ctx: &mut Ctx, files: &AppFiles, app: &str) -> FrappeResult<()> {
        for module in module_list(files, app)? {
            let standard = karat_db::sql(
                &mut ctx.db,
                "SELECT `name` FROM `tabModule Def` WHERE `name` = ? AND `custom` = 0 LIMIT 1",
                &[Value::from(module.as_str())],
            )
            .await?;
            if standard.is_empty() {
                module_def::rename_conflicting_custom_module(ctx, &module).await?;
                self.insert(ctx, module_def::DOCTYPE, Some(Use::InternalInsert), true)
                    .await?;
            }
        }
        Ok(())
    }

    /// One standard document file that migrate will import.
    async fn standard(&mut self, ctx: &mut Ctx, app: &str, rel: &str) -> FrappeResult<()> {
        for doc in read_docs(ctx, app, rel)?.unwrap_or_default() {
            let doctype = doctype_of(&doc)?;
            check_importable(ctx, app, rel, doctype).await?;
            let public = doc.get("public").is_some_and(karat_core::pystr::truthy);
            if doctype == workspace::DOCTYPE && !public {
                // STUB S-DOC-12: `Workspace.after_insert` writes the Custom Sidebar of its owner, which is not checked
                // here yet.
                return Err(FrappeError::not_implemented(format!(
                    "importing a private Workspace from an app file ({})",
                    DoctypeDir::bench_path(app, rel)
                )));
            }
            self.insert(ctx, doctype, import_use(doctype, false), false)
                .await?;
            self.incoming(&doc);
        }
        Ok(())
    }

    /// What `DocType.on_update` writes for the DocTypes that will be imported: Domain, Role, and DocType Layout.
    async fn doctype_rows(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        self.domains(ctx).await?;
        for role in std::mem::take(&mut self.roles) {
            if !exists(ctx, ROLE, &Value::from(role)).await? {
                self.insert(ctx, ROLE, None, true).await?;
            }
        }
        const LAYOUT: &str = "DocType Layout";
        if self.metas.is_empty() || !karat_meta::schema::table_exists(ctx, LAYOUT).await? {
            return Ok(());
        }
        let layouts = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `document_type` FROM `tabDocType Layout` ORDER BY `name`",
            &[],
        )
        .await?;
        for row in layouts {
            let text = |key: &str| row.get(key).map(pyval::cstr).unwrap_or_default();
            let doctype = text("document_type");
            if self.metas.contains_key(&doctype) {
                // STUB S-DOC-12: `sync_doctype_layouts` saves a DocType Layout (`karat_doc::doctype`).
                return Err(FrappeError::not_implemented(format!(
                    "importing DocType {doctype} that has DocType Layout {}",
                    text("name")
                )));
            }
        }
        Ok(())
    }

    /// Documents that `post_schema_updates` writes without an app file: Navbar Settings and Installed Applications on
    /// every migrate, the rest only if there is something new.
    async fn migrate_rows(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let internal = Some(Use::InternalInsert);
        for (doctype, use_) in [
            (SCHEDULED_JOB_TYPE, None),
            ("Navbar Settings", None),
            ("Language", internal),
            (INSTALLED_APPLICATIONS, internal),
            ("Notification Type", internal),
        ] {
            self.insert(ctx, doctype, use_, true).await?;
        }
        Ok(())
    }

    /// `sync_customizations`: the Property Setters of `sync_on_migrate` files are inserted again on every migrate.
    async fn customizations(
        &mut self,
        ctx: &mut Ctx,
        files: &AppFiles,
        app: &str,
    ) -> FrappeResult<()> {
        for module in module_list(files, app)? {
            let folder = format!("{}/custom", scrub(&module));
            for file in sorted_dir(files, app, &folder)? {
                if !file.ends_with(".json") {
                    continue;
                }
                let docs = read_docs(ctx, app, &format!("{folder}/{file}"))?.unwrap_or_default();
                let filled = |data: &Map<String, Json>, key: &str| {
                    data.get(key).is_some_and(karat_core::pystr::truthy)
                };
                if docs
                    .iter()
                    .any(|d| filled(d, "sync_on_migrate") && filled(d, "property_setters"))
                {
                    self.insert(ctx, property_setter::DOCTYPE, None, true)
                        .await?;
                }
            }
        }
        Ok(())
    }

    /// Singles that `init_singles` saves after the app is recorded in `installed_apps`.
    async fn singles(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let mut names = empty_singles(ctx).await?;
        for meta in self.metas.values().filter(|m| m.issingle()) {
            let filled = karat_db::sql(
                &mut ctx.db,
                "SELECT `doctype` FROM `tabSingles` WHERE `doctype` = ? LIMIT 1",
                &[Value::from(meta.name.as_str())],
            )
            .await?;
            if filled.is_empty() {
                names.push(meta.name.clone());
            }
        }
        names.sort_unstable();
        for name in names {
            let meta = self.meta(ctx, &name).await?;
            if meta.is_some_and(|m| !m.is_virtual()) {
                self.insert(ctx, &name, single_use(&name), false).await?;
            }
        }
        Ok(())
    }

    /// What `Workspace.after_insert` writes for a private page: the Custom Sidebar layer of its owner and the `Private`
    /// module.
    async fn private_page(&mut self, ctx: &mut Ctx, doc: &Map<String, Json>) -> FrappeResult<()> {
        let filled = |f: &str| doc.get(f).is_some_and(karat_core::pystr::truthy);
        let own_page =
            !filled("type") || doc.get("type").and_then(Json::as_str) == Some("Workspace");
        if filled("public") || !filled("for_user") || !filled("module") || !own_page {
            return Ok(());
        }
        if !exists(ctx, module_def::DOCTYPE, &Value::from("Private")).await? {
            self.insert(ctx, module_def::DOCTYPE, None, true).await?;
        }
        self.insert(
            ctx,
            custom_sidebar::DOCTYPE,
            Some(Use::InternalInsert),
            true,
        )
        .await
    }

    /// The documents of one fixture file (`validate`) or dashboard. The installer skips a file that does not exist.
    async fn docs(
        &mut self,
        ctx: &mut Ctx,
        app: &str,
        rel: &str,
        validate: bool,
    ) -> FrappeResult<()> {
        for doc in read_docs(ctx, app, rel)?.unwrap_or_default() {
            let doctype = doctype_of(&doc)?;
            self.insert(ctx, doctype, import_use(doctype, validate), validate)
                .await
                .inspect_err(|e| {
                    let file = DoctypeDir::bench_path(app, rel);
                    tracing::error!(file, doctype, error = %e, "the app file cannot be imported yet");
                })?;
            if doctype == workspace::DOCTYPE {
                self.private_page(ctx, &doc).await?;
            }
            self.incoming(&doc);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn plan(installed: &[&str], app: &str, again: Option<&str>) -> Result<Vec<String>, String> {
        let required = |app: &str| -> Option<Vec<String>> {
            let names: &[&str] = match app {
                "frappe" => &[],
                "a" => &["frappe", "b", "c"],
                "b" => &["c"],
                "c" => &["frappe"],
                "x" => &["y"],
                "y" => &["frappe", "x"],
                "z" => &["c", "tidak_ada"],
                _ => return None,
            };
            Some(names.iter().map(|n| (*n).to_owned()).collect())
        };
        let installed: Vec<String> = installed.iter().map(|a| (*a).to_owned()).collect();
        let mut plan = Plan::new(&installed, again);
        plan.add(&required, app).map_err(|e| e.to_string())?;
        Ok(plan.order)
    }

    /// Prerequisites first and only once; an installed app is not checked again unless it is reinstalled. Unknown apps
    /// and circular prerequisites are rejected.
    #[test]
    fn apps_to_be_installed() {
        assert_eq!(plan(&[], "a", None).unwrap(), ["frappe", "c", "b", "a"]);
        assert_eq!(plan(&["frappe", "c"], "a", None).unwrap(), ["b", "a"]);
        assert!(plan(&["frappe"], "frappe", None).unwrap().is_empty());
        assert_eq!(plan(&["frappe", "c"], "c", Some("c")).unwrap(), ["c"]);
        let error = |installed: &[&str], app: &str| plan(installed, app, None).unwrap_err();
        assert_eq!(error(&["frappe"], "z"), "App tidak_ada not in apps.txt");
        for installed in [&["frappe"][..], &["frappe", "x", "y"][..]] {
            assert!(error(installed, "x").ends_with("circular required_apps: x -> y -> x"));
        }
    }

    /// Meta from files holds what the controller status reads.
    #[test]
    fn meta_from_file() {
        let mut check = Check::default();
        let doc = |v: Json| v.as_object().unwrap().clone();
        check.incoming(&doc(serde_json::json!({
            "doctype": "DocType", "name": "A", "module": "M", "issingle": 1, "fields": [{"fieldname": "x"}],
            "permissions": [{"role": "R"}, {"role": "R"}, {"read": 1}],
        })));
        check.incoming(&doc(serde_json::json!({"doctype": "Role", "name": "B"})));
        assert_eq!(check.metas.len(), 1);
        let meta = &check.metas["A"];
        assert_eq!((meta.module(), meta.issingle()), (Some("M"), true));
        assert!(!meta.custom() && !meta.is_virtual() && meta.fields.is_empty());
        assert_eq!(check.roles, HashSet::from(["R".to_owned()]));
    }
}
