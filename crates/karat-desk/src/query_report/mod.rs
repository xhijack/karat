//! `frappe/desk/query_report.py` (FR-DESK-12, S13 M6): `run`, `get_script`, and `export_query` for Query Reports
//! and Rust reports ([`karat_sdk::report::ReportRegistry`]).
//!
//! The flow of `run`: permission on filter values ([`doc::validate_filters`]) → report document and permission
//! ([`doc::get_report_doc`]) → result ([`source`]) → row filter and masks ([`filtered`]) → total row ([`totals`]).
//!
//! What is rejected with D-4 is checked before the report SQL runs: Prepared Report, Custom Report, non-empty
//! `custom_columns`, and background export (S-DESK-14); Script Reports without a Rust port and snapshot reports
//! (S-DESK-12). A Script Report made on the site is answered with 403, like upstream with `server_script_enabled`
//! off.

pub(crate) mod access_log;
mod columns;
mod doc;
mod export;
mod filtered;
mod pyformat;
mod reports;
mod script;
mod source;
mod totals;

use crate::search::link_title::{get_report_link_titles, send_link_titles};
use crate::search::translate::Translator;
use columns::{Column, link_columns};
use doc::Report;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_doc::error_log;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_sdk::report::ReportRow;
use serde_json::{Map, Value as Json, json};
use source::Source;
use std::collections::HashMap;
use std::time::Duration;
use totals::Tree;

const STR_OR_LIST: ParamType = ParamType::Union(&[Atom::Str, Atom::List]);

const RUN: &str = "frappe.desk.query_report.run";

/// The SQL limit of a Query Report in an HTTP request if the site does not set `http_timeout`: after this the
/// client has already received a 504 (`proxy_read_timeout`), DEV-67.
const REQUEST_LIMIT: Duration = Duration::from_secs(120);

/// The `_run` arguments that Karat uses. `are_default_filters` only selects the filters of a Custom Report.
#[derive(Debug, Clone, Default)]
struct RunArgs {
    report_name: String,
    /// `str | dict | None` as it is.
    filters: Json,
    ignore_prepared_report: bool,
    custom_columns: Json,
    is_tree: bool,
    parent_field: Option<String>,
    js_filters: Json,
    /// `max_statement_time` of the report SQL; None for a background job, which is limited by the job timeout.
    limit: Option<Duration>,
}

/// The result of `_run`.
struct RunResult {
    report: Report,
    columns: Vec<Column>,
    /// None: a report without an executor (Report Builder).
    rows: Option<Vec<ReportRow>>,
    message: Json,
    chart: Json,
    report_summary: Json,
    skip_total_row: bool,
    execution_time: Json,
}

impl RunResult {
    /// `report.add_total_row and not result.get("skip_total_row", False)`.
    fn add_total_row(&self) -> Json {
        if self.report.check("add_total_row") {
            Json::Bool(!self.skip_total_row)
        } else {
            json!(0)
        }
    }
}

/// `json.loads(x) if isinstance(x, str) else x`.
fn loads(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::String(s) => Ok(karat_meta::user_settings::json_loads(s)?),
        other => Ok(other.clone()),
    }
}

/// `filters: str | dict | None` of `run`.
fn check_filters_type(filters: &Json) -> FrappeResult<()> {
    if matches!(filters, Json::Null | Json::String(_) | Json::Object(_)) {
        return Ok(());
    }
    Err(FrappeError::new(
        ExcType::FrappeTypeError,
        format!(
            "Argument 'filters' in '{RUN}' should be of type 'str | dict | None' but got '{}' instead.",
            py::type_name(filters)
        ),
    ))
}

/// The site's `http_timeout`, otherwise [`REQUEST_LIMIT`].
fn request_limit(ctx: &Ctx) -> Duration {
    let set = ctx
        .site
        .config
        .get("http_timeout")
        .map(karat_core::pystr::cint);
    match set.map(u64::try_from) {
        Some(Ok(n)) if n > 0 => Duration::from_secs(n),
        _ => REQUEST_LIMIT,
    }
}

/// Non-empty `custom_columns`: the extra columns fetch data of another DocType (`get_data_for_custom_field`).
fn refuse_custom_columns(ctx: &mut Ctx, custom_columns: &Json) -> FrappeResult<()> {
    if py::truthy(custom_columns) {
        // STUB S-DESK-14: non-empty `custom_columns` in `run` and `export_query`.
        return Err(ctx.not_implemented("report with custom_columns"));
    }
    Ok(())
}

/// `_run(...)`.
async fn run_report(ctx: &mut Ctx, args: RunArgs) -> FrappeResult<RunResult> {
    doc::validate_filters(ctx, &args.report_name, &args.filters, &args.js_filters).await?;
    let report = doc::get_report_doc(ctx, &args.report_name).await?;
    // Upstream never parses `custom_columns` text: `"[]"` is truthy and each of its characters is taken as a column.
    // Desk only sends a list, so text is treated as its JSON.
    let custom_columns = match &args.custom_columns {
        Json::String(s) if s.is_empty() => Json::Null,
        other => loads(other)?,
    };
    refuse_custom_columns(ctx, &custom_columns)?;
    if report.check("prepared_report") && !args.ignore_prepared_report {
        // STUB S-DESK-14: Prepared Report (`get_prepared_report_result`, the job, and its result file).
        return Err(ctx.not_implemented("Prepared Report"));
    }
    if report.check("snapshot_report") {
        // STUB S-DESK-12: snapshot report (`execute_snapshot_report`, DuckDB sync).
        return Err(ctx.not_implemented("report snapshot"));
    }
    let source = source::resolve(ctx, &report).await?;
    match generate(ctx, report, source, &args).await {
        Ok(r) => Ok(r),
        Err(e) if e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => {
            let title = format!("Report execution failed for: {}", args.report_name);
            error_log::log_error(ctx, &title, &e).await?;
            Err(e)
        }
    }
}

/// `generate_report_result(...)`.
async fn generate(
    ctx: &mut Ctx,
    report: Report,
    source: Source,
    args: &RunArgs,
) -> FrappeResult<RunResult> {
    let filters = if py::truthy(&args.filters) {
        loads(&args.filters)?
    } else {
        json!([])
    };
    let translate = filters.get("translate_data").is_some_and(py::truthy);
    let dictionary = if translate {
        Some(Translator::load(ctx, "query_report.run").await?)
    } else {
        None
    };
    let out = source.execute(ctx, &report, &filters, args.limit).await?;
    let mut columns = out
        .columns
        .into_iter()
        .map(columns::column_as_dict)
        .collect::<FrappeResult<Vec<_>>>()?;
    // `ignore_user_permissions` is read from the report's own columns and is always written as 1.
    let ignoring: HashMap<String, Json> = columns
        .iter()
        .filter(|c| c.get("ignore_user_permissions").is_some_and(py::truthy))
        .map(|c| (columns::fieldname(c).to_owned(), options(c)))
        .collect();
    for col in &mut columns {
        let last = ignoring.get(columns::fieldname(col));
        if last.is_some_and(|o| *o == options(col)) {
            col.insert("ignore_user_permissions".into(), json!(1));
        } else {
            col.shift_remove("ignore_user_permissions");
        }
    }
    let many = out.rows.as_ref().is_some_and(|r| r.len() >= MANY_ROWS);
    let mut rows = match out.rows {
        Some(rows) => Some(in_place(many, || columns::normalize(rows, &columns))?),
        None => None,
    };
    if let Some(data) = rows.take_if(|r| !r.is_empty()) {
        rows = Some(filtered::filtered(ctx, &report.ref_doctype, &columns, data).await?);
    }
    let mut rows: Option<Vec<ReportRow>> =
        rows.map(|r| in_place(many, || r.into_iter().map(ReportRow::Dict).collect()));
    let total = report.check("add_total_row")
        && !out.skip_total_row
        && rows.as_ref().is_some_and(|r| !r.is_empty());
    let tr = match dictionary {
        Some(tr) => tr,
        None if total && totals::has_label(&columns) => {
            Translator::load(ctx, "query_report.run").await?
        }
        None => Translator::identity(),
    };
    if let Some(rows) = &mut rows
        && total
    {
        let tree = Tree {
            is_tree: args.is_tree,
            parent_field: args.parent_field.as_deref(),
        };
        in_place(many, || totals::add_total_row(rows, &columns, tree, &tr))?;
    }
    // `translate_report_data`: after the total row, which is a list and is not translated.
    if translate {
        let Some(rows) = &mut rows else {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "'NoneType' object is not iterable",
            ));
        };
        in_place(many, || {
            for row in rows {
                let ReportRow::Dict(cells) = row else {
                    continue;
                };
                for v in cells.values_mut() {
                    if let Value::Str(s) = v {
                        *s = tr.tr(s);
                    }
                }
            }
        });
    }
    Ok(RunResult {
        execution_time: execution_time(ctx, &report.name).await?,
        report,
        columns,
        rows,
        message: out.message.unwrap_or_default(),
        chart: out.chart.unwrap_or_default(),
        report_summary: out.report_summary.unwrap_or_default(),
        skip_total_row: out.skip_total_row,
    })
}

fn options(col: &Column) -> Json {
    col.get("options").cloned().unwrap_or_default()
}

/// `frappe.cache.hget("report_execution_time", name) or 0`.
async fn execution_time(ctx: &mut Ctx, name: &str) -> FrappeResult<Json> {
    let v: Option<Json> = ctx.site.cache.hget("report_execution_time", name).await?;
    Ok(v.filter(py::truthy).unwrap_or(json!(0)))
}

/// `send_link_titles(get_report_link_titles(columns, result))` at the end of `_run`.
async fn send_titles(ctx: &mut Ctx, columns: &[Column], rows: &[Json]) -> FrappeResult<()> {
    let titles = get_report_link_titles(ctx, &link_columns(columns), rows).await?;
    send_link_titles(ctx, titles);
    Ok(())
}

/// The rows for the response; text and JSON are moved, not copied.
fn row_json(row: ReportRow) -> Json {
    let cell = |v| match v {
        Value::Str(s) => Json::String(s),
        Value::Json(j) => j,
        other => other.to_json(),
    };
    match row {
        ReportRow::List(cells) => cells.into_iter().map(cell).collect(),
        ReportRow::Dict(d) => Json::Object(d.into_iter().map(|(k, v)| (k, cell(v))).collect()),
    }
}

fn rows_json(rows: Vec<ReportRow>) -> Vec<Json> {
    in_place(rows.len() >= MANY_ROWS, || {
        rows.into_iter().map(row_json).collect()
    })
}

/// `@frappe.whitelist() run(report_name, filters, user, ignore_prepared_report, ...)`. Upstream ignores `user`.
fn run(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let get = |k: &str| args.get(k).cloned().unwrap_or_default();
        let filters = get("filters");
        check_filters_type(&filters)?;
        let args = RunArgs {
            report_name: args.str("report_name").unwrap_or_default().to_owned(),
            filters,
            ignore_prepared_report: args.truthy("ignore_prepared_report"),
            custom_columns: get("custom_columns"),
            is_tree: args.truthy("is_tree"),
            parent_field: args.str("parent_field").map(str::to_owned),
            js_filters: get("js_filters"),
            limit: Some(request_limit(ctx)),
        };
        let mut out = run_report(ctx, args).await?;
        let rows = out.rows.take().map(rows_json);
        send_titles(ctx, &out.columns, rows.as_deref().unwrap_or_default()).await?;
        let add_total_row = out.add_total_row();
        let mut res = Map::new();
        res.insert("result".into(), rows.map_or(Json::Null, Json::Array));
        let columns = out.columns.into_iter().map(columns::object);
        res.insert("columns".into(), columns.collect());
        res.insert("message".into(), out.message);
        res.insert("chart".into(), out.chart);
        res.insert("report_summary".into(), out.report_summary);
        res.insert(
            "skip_total_row".into(),
            if out.skip_total_row {
                json!(true)
            } else {
                json!(0)
            },
        );
        res.insert("status".into(), Json::Null);
        res.insert("execution_time".into(), out.execution_time);
        res.insert("add_total_row".into(), add_total_row);
        Ok(Some(Json::Object(res)))
    })
}

pub fn register(reg: &mut Registry) {
    // Already installed only if the registry is created more than once in one process (tests).
    let _ = karat_sdk::report::install_frappe_reports(reports::registry());
    reg.method(MethodSpec::new(RUN, run).params(&[
        Param::required("report_name", ParamType::Str),
        Param::optional("filters", ParamType::Any),
        Param::optional("user", ParamType::Str),
        Param::with_default("ignore_prepared_report", ParamType::Bool),
        Param::optional("custom_columns", STR_OR_LIST),
        Param::with_default("is_tree", ParamType::Bool),
        Param::optional("parent_field", ParamType::Str),
        Param::with_default("are_default_filters", ParamType::Bool),
        Param::optional("js_filters", STR_OR_LIST),
    ]));
    script::register(reg);
    export::register(reg);
    access_log::register(reg);
    crate::search::queries::register(reg);
}
