//! `desk/query_report.py:get_script`: the report's client script, print template, and filters.

use super::doc::{ModuleFiles, get_report_doc, module_files, server_paths};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::include::{get_html_format, render_include};
use karat_meta::modules::scrub;
use serde_json::{Value as Json, json};

fn get_script(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let requested = args.str("report_name").unwrap_or_default().to_owned();
        let report = get_report_doc(ctx, &requested).await?;
        let module = report.module(ctx).await?;
        let files = files(ctx, &module, &report.name).await?;
        let paths = server_paths(ctx)?;
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let mut script = String::new();
        let mut html = None;
        if let Some(f) = &files {
            let js = paths
                .apps
                .read_to_string(&f.app, &format!("{}.js", f.stem))
                .map_err(karat_core::FrappeError::internal)?;
            if let Some(js) = js {
                script = format!("{js}\n\n//# sourceURL={}.js", scrub(&report.name));
            }
            html = get_html_format(&paths.apps, &f.app, &format!("{}.html", f.stem), &installed)?;
        }
        if script.is_empty() {
            let own = report.text("javascript");
            script = if own.is_empty() {
                let name = karat_core::json::py_json_dumps(&json!(requested));
                format!("frappe.query_reports[{name}]={{}}")
            } else {
                format!("{own}\n\n//# sourceURL={}__custom", scrub(&report.name))
            };
        }
        Ok(Some(json!({
            "script": render_include(&paths.apps, &script)?,
            "html_format": html,
            "execution_time": super::execution_time(ctx, &requested).await?,
            "filters": report.rows("filters", true)?,
            "custom_report_name": Json::Null,
        })))
    })
}

/// The report file in the app; None for a module made on the site (`Module Def.custom`), which has no folder.
async fn files(ctx: &mut Ctx, module: &str, name: &str) -> FrappeResult<Option<ModuleFiles>> {
    let custom = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabModule Def` WHERE `name` = ? AND `custom` = 1 LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    if !custom.is_empty() {
        return Ok(None);
    }
    match module_files(ctx, module, name).await? {
        Some(f) => Ok(Some(f)),
        // `get_module_path`: a module without an app.
        None => Err(karat_meta::MetaError::ModuleNotFound(module.to_owned()).into()),
    }
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.query_report.get_script", get_script)
            .params(&[Param::required("report_name", ParamType::Str)]),
    );
}
