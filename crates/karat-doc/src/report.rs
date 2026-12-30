//! Report controller (`frappe/core/doctype/report/report.py:Report`): `validate`, `before_insert`, `on_update`,
//! `on_trash`, `clear_cache`, `get_permission_log_options`, and the whitelisted methods `set_doctype_roles`,
//! `set_print_defaults`, `toggle_disable`. Running a report is in `karat-desk` (`query_report`).
//!
//! Not done yet: the files of a standard report in `developer_mode` (`export_to_files`, `create_report_py`,
//! `delete_report_folder`), STUB S-DESK-13.
//!
//! `clear_cache` runs from `on_update` and `on_trash`: Karat's Redis hash `bootinfo` is deleted at once, without
//! waiting for commit. `sidebar.py:clear_computed_base_for` and `Document.clear_cache` have no effect because Karat
//! does not cache `sidebar_computed_base` or documents. Upstream calls it after the `doc_events` handlers (save) and
//! after the document is deleted (delete); when a later step fails, Karat has already deleted `bootinfo`, which is
//! recomputed with the same content.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::lifecycle::{DbSetOpts, db_set};
use crate::{child, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_http::{MethodSpec, Param, ParamType};
use karat_meta::modules::scrub;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Report";

/// Events claimed (Report manifest: `before_insert`, `on_trash`, `on_update`, `validate`).
pub const EVENTS: &[Event] = &[
    Event::BeforeInsert,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `Report.get_permission_log_options`: `{"fields": ["roles"]}`.
pub const PERMISSION_LOG_FIELDS: &[&str] = &["roles"];

const CUSTOM_ROLE: &str = "Custom Role";

const REPORT_BUILDER: &str = "Report Builder";

pub struct ReportController;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ReportController));
}

impl DocController for ReportController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[
            ("set_doctype_roles", set_doctype_roles_method),
            ("set_print_defaults", set_print_defaults),
            ("toggle_disable", toggle_disable),
        ]
    }

    fn method_params(&self, method: &str) -> Option<&'static [&'static str]> {
        match method {
            "set_doctype_roles" => Some(&[]),
            "set_print_defaults" => Some(&["print_format"]),
            "toggle_disable" => Some(&["disable"]),
            _ => None,
        }
    }

    /// `Report.get_permission_log_options(event)`: `{"fields": ["roles"]}`.
    fn perm_log_options(
        &self,
        _st: &DocState,
        _ev: Event,
    ) -> Option<crate::perm_log::PermLogOptions> {
        Some(crate::perm_log::PermLogOptions {
            fields: Some(PERMISSION_LOG_FIELDS),
            ..Default::default()
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeInsert => set_doctype_roles(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ReportController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `self.<field> == "<text>"`.
fn field_is(st: &DocState, field: &str, text: &str) -> bool {
    matches!(st.doc.get(field), Some(Value::Str(s)) if s == text)
}

/// `getattr(frappe.local.conf, "developer_mode", 0) == 1` (`True == 1` and `1.0 == 1` are also true in Python).
fn developer_mode_is_one(ctx: &Ctx) -> bool {
    match ctx.site.config.get("developer_mode") {
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64() == Some(1.0),
        _ => false,
    }
}

/// `@frappe.whitelist() Report.set_doctype_roles` (called by `before_insert`): without `roles` and with
/// `is_standard == "No"`, roles = the roles of the DocPerm with permlevel 0 of the reference DocType
/// (`meta.permissions`: Custom DocPerm when there is one, in meta order), except for a table DocType.
async fn set_doctype_roles(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let has_roles = st.doc.children.get("roles").is_some_and(|r| !r.is_empty());
    if has_roles || !field_is(st, "is_standard", "No") {
        return Ok(());
    }
    // `get_meta(None)`: 404 `DocType None not found`.
    let ref_dt = match st.doc.get("ref_doctype") {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => pyval::cstr(v),
    };
    let meta = karat_meta::get_meta(ctx, &ref_dt).await?;
    if meta.istable() {
        return Ok(());
    }
    let roles: Vec<Json> = meta
        .permissions
        .iter()
        .filter(|p| {
            p.get("permlevel")
                .is_some_and(|l| pyval::py_eq(l, &Value::Int(0)))
        })
        .map(|p| {
            let role = p.get("role").map_or(Json::Null, Value::to_json);
            let mut row = Map::new();
            row.insert("role".to_owned(), role);
            Json::Object(row)
        })
        .collect();
    child::set_table(
        &mut st.doc,
        &st.metas,
        "roles",
        Value::Json(Json::Array(roles)),
    )
}

/// `Report.validate`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `if not self.module: self.module = frappe.db.get_value("DocType", self.ref_doctype, "module")`.
    if !st.doc.get("module").is_some_and(pyval::truthy) {
        let ref_dt = st.doc.get("ref_doctype").cloned().unwrap_or(Value::Null);
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `module` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
            &[ref_dt],
        )
        .await?;
        let module = rows
            .first()
            .and_then(|r| r.get("module"))
            .cloned()
            .unwrap_or(Value::Null);
        st.doc.set("module", module);
    }
    if !st.doc.get("is_standard").is_some_and(pyval::truthy) {
        let standard = ctx.user == "Administrator" && developer_mode_is_one(ctx);
        st.doc.set(
            "is_standard",
            Value::from(if standard { "Yes" } else { "No" }),
        );
    }
    if field_is(st, "is_standard", "No") {
        // `allow only script manager to edit scripts`.
        let builder_like = field_is(st, "report_type", REPORT_BUILDER)
            || field_is(st, "report_type", "Custom Report");
        if !builder_like {
            karat_perm::roles::only_for(ctx, &["Script Manager"], true).await?;
        }
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `is_standard` FROM `tabReport` WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
            std::slice::from_ref(&name),
        )
        .await?;
        let stored_standard = rows
            .first()
            .and_then(|r| r.get("is_standard"))
            .is_some_and(|v| matches!(v, Value::Str(s) if s == "Yes"));
        if stored_standard {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cannot edit a standard report. Please duplicate and create a new report",
            ));
        }
    }
    if field_is(st, "is_standard", "Yes") {
        validate_standard_report(ctx)?;
        // Letter Head is only visible in a non-standard report.
        st.doc.set("letter_head", Value::Null);
    }
    if field_is(st, "report_type", REPORT_BUILDER) && !st.doc.get("json").is_some_and(pyval::truthy)
    {
        st.doc.set("json", Value::from("{}"));
    }
    if st.has_value_changed("default_print_format") {
        validate_default_print_format(ctx, st).await?;
    }
    Ok(())
}

/// `Report.validate_standard_report`: only Administrator, and only in developer_mode, migrate, patch, install, or
/// import.
fn validate_standard_report(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.user != "Administrator" {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Only Administrator can save a standard report. Please rename and save.",
        ));
    }
    let flags = &ctx.flags;
    let system =
        flags.in_migrate || flags.in_patch || flags.in_install.is_some() || flags.in_import;
    if !system && !developer_mode_nonzero(ctx) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Standard reports can only be created in developer mode.",
        ));
    }
    Ok(())
}

/// `cint(frappe.conf.developer_mode)` is not 0.
fn developer_mode_nonzero(ctx: &Ctx) -> bool {
    let v = ctx
        .site
        .config
        .get("developer_mode")
        .map_or(Value::Null, pyval::from_json);
    karat_core::meta::value_cint(Some(&v)) != 0
}

/// `Report.validate_default_print_format`: the Print Format must be for this report, `print_format_for = Report`,
/// enabled.
async fn validate_default_print_format(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(pf) = st
        .doc
        .get("default_print_format")
        .filter(|v| pyval::truthy(v))
        .cloned()
    else {
        return Ok(());
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `report`, `print_format_for`, `disabled` FROM `tabPrint Format` WHERE `name` = ? \
         ORDER BY `creation` DESC LIMIT 1",
        std::slice::from_ref(&pf),
    )
    .await?;
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let valid = rows.first().is_some_and(|r| {
        r.get("report").is_some_and(|v| pyval::py_eq(v, &name))
            && matches!(r.get("print_format_for"), Some(Value::Str(s)) if s == "Report")
            && !r.get("disabled").is_some_and(pyval::truthy)
    });
    if !valid {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Selected Print Format is invalid for this Report.",
        ));
    }
    Ok(())
}

/// Files of a standard report that have to be written or deleted in the app source.
fn writes_files(ctx: &Ctx, st: &DocState) -> bool {
    field_is(st, "is_standard", "Yes") && ctx.site.config.truthy("developer_mode")
}

/// `Report.on_update` (`export_doc`), then the effect of `clear_cache`.
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !ctx.flags.in_import && writes_files(ctx, st) {
        // STUB S-DESK-13: `export_to_files` and `create_report_py` of a standard report.
        return Err(FrappeError::not_implemented(
            "saving a standard Report (developer_mode)",
        ));
    }
    clear_cache(ctx).await
}

/// `Report.on_trash`: a standard report is rejected outside developer_mode, migrate, and patch, then
/// `page.py:delete_custom_role("report", name)`, then the effect of `clear_cache` (see the module documentation).
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if field_is(st, "is_standard", "Yes") {
        if !developer_mode_nonzero(ctx) && !ctx.flags.in_migrate && !ctx.flags.in_patch {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "You are not allowed to delete Standard Report",
            ));
        }
        check_folder(ctx, st).await?;
    }
    if let Some(role) = custom_role(ctx, st).await? {
        // The Custom Role controller is not ported yet: D-4 S-DOC-12 through `guard::check_status`.
        crate::delete::delete_doc(
            ctx,
            CUSTOM_ROLE,
            &role,
            &crate::delete::DeleteOpts::default(),
        )
        .await?;
    }
    clear_cache(ctx).await
}

/// The D-4 that [`on_trash`] will answer for the standard report `name`, without deleting anything (`karat migrate`
/// before its first write).
pub async fn precheck_trash(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, name, false).await? else {
        return Ok(());
    };
    let st = DocState::from_loaded(loaded.doc, loaded.metas);
    check_folder(ctx, &st).await?;
    if custom_role(ctx, &st).await?.is_some() {
        crate::guard::precheck_delete(ctx, CUSTOM_ROLE).await?;
    }
    Ok(())
}

/// The Custom Role of this report (`page.py:delete_custom_role`).
async fn custom_role(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Option<Value>> {
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabCustom Role` WHERE `report` = ? ORDER BY `creation` DESC LIMIT 1",
        &[name],
    )
    .await?;
    let role = rows.first().and_then(|r| r.get("name"));
    Ok(role.filter(|v| pyval::truthy(v)).cloned())
}

/// `delete_report_folder` in `developer_mode`: D-4 when there is a folder that has to be deleted.
async fn check_folder(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if ctx.site.config.truthy("developer_mode") && has_folder(ctx, st).await? {
        // STUB S-DESK-13: `delete_report_folder` after commit (writes the app source).
        return Err(FrappeError::not_implemented(
            "deleting a standard Report (developer_mode)",
        ));
    }
    Ok(())
}

/// The folder that `delete_report_folder` deletes exists. `export_file.py:delete_folder` fails to find the folder of a
/// module that no app declares and of a module created on the site without a package; that after-commit error is only
/// logged, so nothing is deleted. The location of a package in the site is not known, so its folder is assumed to
/// exist.
async fn has_folder(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let text = |key: &str| st.doc.get(key).map(pyval::cstr).unwrap_or_default();
    let (module, name) = (text("module"), text("name"));
    let custom = karat_db::sql(
        &mut ctx.db,
        "SELECT `package` FROM `tabModule Def` WHERE `name` = ? AND `custom` = 1 LIMIT 1",
        &[Value::from(module.as_str())],
    )
    .await?;
    if let Some(row) = custom.first() {
        return Ok(row.get("package").is_some_and(pyval::truthy));
    }
    let app = crate::module_def::module_app(ctx, &module).await?;
    let (Some(app), Some(paths)) = (app, karat_http::ServerPaths::of(ctx)) else {
        return Ok(false);
    };
    let folder = format!("{}/report/{}", scrub(&module), scrub(&name));
    let entries = paths
        .apps
        .list_dir(&app, &folder)
        .map_err(FrappeError::internal)?;
    Ok(entries.is_some())
}

fn set_doctype_roles_method<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        set_doctype_roles(ctx, st).await?;
        Ok(None)
    })
}

/// `Report.set_print_defaults(print_format: str | None = None)`.
fn set_print_defaults<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let print_format = method_arg(
            "set_print_defaults",
            Param::optional("print_format", ParamType::Str),
            &args,
        )?;
        let may_write = HasPerm::new(DOCTYPE, "write").doc(&st.doc);
        if !karat_perm::has_permission(ctx, may_write).await? {
            return Err(not_editable(ctx));
        }
        let print_format = pyval::from_json(&print_format.unwrap_or_default());
        st.doc.set("default_print_format", print_format.clone());
        validate_default_print_format(ctx, st).await?;
        let opts = DbSetOpts {
            update_modified: false,
            ..DbSetOpts::default()
        };
        db_set(ctx, st, &[("default_print_format", print_format)], opts).await?;
        Ok(None)
    })
}

/// `Report.toggle_disable(disable: bool)`.
fn toggle_disable<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let disable = method_arg(
            "toggle_disable",
            Param::required("disable", ParamType::Bool),
            &args,
        )?;
        let Some(disable) = disable else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "Report.toggle_disable() missing 1 required positional argument: 'disable'",
            ));
        };
        let may_write = HasPerm::new(DOCTYPE, "write").doc(&st.doc).quiet();
        if !karat_perm::has_permission(ctx, may_write).await? {
            return Err(not_editable(ctx));
        }
        let disabled = Value::Int(karat_core::pystr::cint(&disable));
        db_set(ctx, st, &[("disabled", disabled)], DbSetOpts::default()).await?;
        Ok(None)
    })
}

fn not_editable(ctx: &mut Ctx) -> FrappeError {
    ctx.throw(
        ExcType::ValidationError,
        "You are not allowed to edit the report.",
    )
}

/// The only argument of the method `Report.<method>`, after type validation; None when it was not sent.
fn method_arg(method: &str, param: Param, args: &Map<String, Json>) -> FrappeResult<Option<Json>> {
    let name = param.name;
    let mut out = None;
    if args.contains_key(name) {
        let path = format!("frappe.core.doctype.report.report.Report.{method}");
        let spec = MethodSpec::new(&path, |_, _| Box::pin(async { Ok(None) })).params(&[param]);
        out = spec.bind(args)?.get(name).cloned();
    }
    match args.keys().find(|k| *k != name) {
        Some(key) => Err(FrappeError::new(
            ExcType::TypeError,
            format!("Report.{method}() got an unexpected keyword argument '{key}'"),
        )),
        None => Ok(out),
    }
}

/// `Report.clear_cache`: `update_report_cache` (`frappe.cache.delete_key("bootinfo")`).
async fn clear_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    crate::cache_keys::delete(ctx, &["bootinfo"]).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An Administrator Ctx on a private DB (`KARAT_TEST_SITES`, snapshot v4); None = skipped.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.reportview.save_report",
                &[],
            ),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    #[test]
    fn method_arguments() {
        let args = |j: Json| match j {
            Json::Object(m) => m,
            _ => Map::new(),
        };
        let disable = |j: Json| {
            let param = Param::required("disable", ParamType::Bool);
            method_arg("toggle_disable", param, &args(j)).map_err(|e| e.message)
        };
        assert_eq!(disable(json!({ "disable": "yes" })), Ok(Some(json!(true))));
        assert_eq!(disable(json!({})), Ok(None));
        assert_eq!(
            disable(json!({ "disable": null })),
            Err(
                "Argument 'disable' in 'frappe.core.doctype.report.report.Report.toggle_disable' should be of type \
                 'int | bool | float' but got 'NoneType' instead."
                    .into()
            )
        );
        assert_eq!(
            disable(json!({ "disable": 1, "lain": 2 })),
            Err("Report.toggle_disable() got an unexpected keyword argument 'lain'".into())
        );
    }

    /// The `doc_events["*"]` handler `make_perm_log` of the general path (`crate::perm_log`, M5 S7).
    async fn make_perm_log(ctx: &mut Ctx, st: &DocState) {
        assert!(
            crate::perm_log::make_perm_log(ctx, st, Event::OnUpdate)
                .await
                .unwrap()
        );
    }

    async fn perm_logs(ctx: &mut Ctx, name: &str) -> Vec<(String, String)> {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `status`, `changes` FROM `tabPermission Log` WHERE `for_document` = ? ORDER BY `creation`",
            &[Value::from(name)],
        )
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let s = |k: &str| r.get(k).map(pyval::cstr).unwrap_or_default();
            (s("status"), s("changes"))
        })
        .collect()
    }

    /// `set_doctype_roles` (DocPerm permlevel 0 of KT Simple: System Manager, KT User) and the Permission Log of
    /// Report: `Added` on insert, no log when the roles are the same, `Updated` for changed roles, `Removed` on delete,
    /// skipped with `_no_perm_log`. `changes` equals the oracle (bench console with rollback, 12 Dec 2026). The
    /// transaction is rolled back.
    #[tokio::test]
    async fn perm_log_report_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let name = "e2e-s09-perm-log";
        let mut st = DocState::new_doc(&mut ctx, DOCTYPE).await.unwrap();
        st.doc.set("name", Value::from(name));
        st.doc.set("report_name", Value::from(name));
        st.doc.set("ref_doctype", Value::from("KT Simple"));
        set_doctype_roles(&mut ctx, &mut st).await.unwrap();
        // The child rows are already inserted with `db_insert` at `on_update` (`__islocal` False).
        for row in st.doc.children.get_mut("roles").into_iter().flatten() {
            row.set("__islocal", Value::Int(0));
        }
        st.flags.in_insert = true;
        make_perm_log(&mut ctx, &st).await;
        let added = "{\n\"from\": {\n\"roles\": \"\"\n},\n\"to\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n},\n{\n\"role\": \"KT User\"\n}\n]\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await,
            vec![("Added".into(), added.into())]
        );
        st.flags.in_insert = false;
        st.doc_before_save = Some(st.doc.clone());
        make_perm_log(&mut ctx, &st).await;
        assert_eq!(perm_logs(&mut ctx, name).await.len(), 1);
        if let Some(rows) = st.doc.children.get_mut("roles") {
            rows.truncate(1);
        }
        make_perm_log(&mut ctx, &st).await;
        let updated = "{\n\"from\": {\n\"roles\": [\n{\n\"role\": \"KT User\"\n}\n]\n},\n\"to\": {\n\"roles\": []\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await[1],
            ("Updated".into(), updated.into())
        );
        st.doc_before_save = None;
        make_perm_log(&mut ctx, &st).await;
        let removed = "{\n\"from\": {\n\"roles\": [\n{\n\"role\": \"System Manager\"\n}\n]\n},\n\"to\": {\n\"roles\": \"\"\n}\n}";
        assert_eq!(
            perm_logs(&mut ctx, name).await[2],
            ("Removed".into(), removed.into())
        );
        st.doc.set("_no_perm_log", Value::Int(1));
        make_perm_log(&mut ctx, &st).await;
        assert_eq!(perm_logs(&mut ctx, name).await.len(), 3);
        // Table DocType: no roles.
        let mut child_report = DocState::new_doc(&mut ctx, DOCTYPE).await.unwrap();
        child_report.doc.set("ref_doctype", Value::from("KT Child"));
        set_doctype_roles(&mut ctx, &mut child_report)
            .await
            .unwrap();
        assert!(
            child_report
                .doc
                .children
                .get("roles")
                .is_none_or(Vec::is_empty)
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
