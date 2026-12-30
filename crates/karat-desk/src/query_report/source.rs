//! The source of a report result (`desk/query_report.py:get_report_result`): Query Report SQL or a Rust function.

use super::doc::{self, Report};
use super::pyformat::{self, FormatError};
use indexmap::IndexMap;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint};
use karat_db::report_sql;
use karat_sdk::report::{
    ReportColumn, ReportFn, ReportOutput, ReportRow, find_report, report_path,
};
use regex::Regex;
use serde_json::Value as Json;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub enum Source {
    Sql,
    Rust(ReportFn),
    /// A Script Report made on the site: `safe_exec`.
    Python,
    /// Report Builder: `get_report_result` has no executor for it.
    None,
}

/// The result of `ljust_list(res, 6)`; `rows` is None if the source gives no result.
#[derive(Default)]
pub struct Output {
    pub columns: Vec<ReportColumn>,
    pub rows: Option<Vec<ReportRow>>,
    pub message: Option<Json>,
    pub chart: Option<Json>,
    pub report_summary: Option<Json>,
    pub skip_total_row: bool,
}

/// Chooses the report executor. A standard Script Report without a Rust port is answered with D-4 here, before
/// anything runs.
pub async fn resolve(ctx: &mut Ctx, report: &Report) -> FrappeResult<Source> {
    match report.text("report_type").as_str() {
        "Query Report" => return Ok(Source::Sql),
        "Script Report" => {}
        _ => return Ok(Source::None),
    }
    if report.text("is_standard") != "Yes" {
        return Ok(Source::Python);
    }
    let module = report.module(ctx).await?;
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let found = doc::module_files(ctx, &module, &report.name)
        .await?
        .and_then(|f| find_report(&report_path(&f.app, &f.module, &report.name), &installed));
    match found {
        Some(f) => Ok(Source::Rust(f)),
        // STUB S-DESK-12: a standard Script Report that is not ported to Rust.
        None => Err(ctx.not_implemented(format!("Script Report {}", report.name))),
    }
}

impl Source {
    pub async fn execute(
        self,
        ctx: &mut Ctx,
        report: &Report,
        filters: &Json,
        limit: Option<Duration>,
    ) -> FrappeResult<Output> {
        match self {
            Source::Sql => query_report(ctx, report, filters, limit).await,
            Source::Rust(f) => rust_report(ctx, report, f, filters).await,
            Source::Python => Err(karat_core::server_script::not_enabled(ctx)),
            Source::None => Ok(Output::default()),
        }
    }
}

/// `Report.execute_script_report(filters)`. The 15 second time guard (`enable_prepared_report`) is not installed:
/// it turns a slow report into a Prepared Report, which is D-4 in Karat (S-DESK-14).
async fn rust_report(
    ctx: &mut Ctx,
    report: &Report,
    f: ReportFn,
    filters: &Json,
) -> FrappeResult<Output> {
    let started = Instant::now();
    // `frappe._dict(filters)`.
    let filters: IndexMap<String, Json> = match filters {
        Json::Object(m) => m.clone().into_iter().collect(),
        Json::Array(a) if a.is_empty() => IndexMap::new(),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{}' object is not iterable",
                    karat_db::query::py::type_name(other)
                ),
            ));
        }
    };
    let ReportOutput {
        columns,
        result,
        message,
        chart,
        report_summary,
        skip_total_row,
    } = f(ctx, filters).await?;
    ctx.site
        .cache
        .hset(
            "report_execution_time",
            &report.name,
            &started.elapsed().as_secs_f64(),
        )
        .await?;
    Ok(Output {
        columns,
        rows: Some(result),
        message,
        chart,
        report_summary,
        skip_total_row,
    })
}

static WRITES_FILE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\binto\s+(outfile|dumpfile)\b").ok());

/// `utils/safe_exec.py:check_safe_sql_query`; Err: its rejection message.
fn check_safe(query: &str) -> Result<(), &'static str> {
    let query = karat_core::pystr::py_strip(query).to_lowercase();
    let writes_file = WRITES_FILE.as_ref().is_none_or(|re| re.is_match(&query));
    if writes_file
        || !["select", "explain", "with"]
            .iter()
            .any(|s| query.starts_with(s))
    {
        return Err("Read-Only queries are allowed");
    }
    if query.contains("__auth") {
        return Err("Reading passwords is not allowed");
    }
    Ok(())
}

/// The title of Report document errors (`report.py:execute_query_report`).
const DOCUMENT_ERROR: &str = "Report Document Error";

/// `Report.execute_query_report(filters)`.
async fn query_report(
    ctx: &mut Ctx,
    report: &Report,
    filters: &Json,
    limit: Option<Duration>,
) -> FrappeResult<Output> {
    let query = report.text("query");
    if query.is_empty() {
        return Err(ctx.throw_with(
            MsgPrint::new("Must specify a Query to run")
                .title(DOCUMENT_ERROR)
                .raise(ExcType::ValidationError)
                .indicator("red"),
        ));
    }
    if let Err(message) = check_safe(&query) {
        return Err(ctx.throw_with(
            MsgPrint::new(message)
                .title("Unsafe SQL query")
                .raise(ExcType::PermissionError)
                .indicator("red"),
        ));
    }
    let query = report_sql::normalized(&query);
    let table = match pyformat::bind(&query, filters) {
        Ok(b) => report_sql::run(&mut ctx.db, &b.sql, &b.params, limit)
            .await
            .map_err(FrappeError::from),
        Err(FormatError::Python(exc, message)) => Err(FrappeError::new(exc, message)),
        Err(FormatError::Syntax { near, line }) => Err(FrappeError::mysqldb(
            1064,
            &format!(
                "You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version \
                 for the right syntax to use near '{near}' at line {line}"
            ),
        )),
        Err(FormatError::Rejected(message)) => Err(ctx.throw_with(
            MsgPrint::new(message)
                .title(DOCUMENT_ERROR)
                .raise(ExcType::ValidationError)
                .indicator("red"),
        )),
    };
    let table = table.inspect_err(|e| {
        if e.message.starts_with("(1064, ") {
            ctx.debug_log.push(format!(
                "Syntax error in query:\n{query} {}",
                pyformat::values_text(filters)
            ));
        }
    })?;
    let mut columns = Vec::new();
    for row in report.rows("columns", false)? {
        if let Json::Object(m) = row {
            let own = m.into_iter().filter(|(k, _)| !is_row_field(k));
            columns.push(ReportColumn::Dict(own.collect()));
        }
    }
    if columns.is_empty() {
        // `[cstr(c[0]) for c in frappe.db.get_description()]`.
        let names = table.columns.ok_or_else(|| {
            FrappeError::new(ExcType::TypeError, "'NoneType' object is not iterable")
        })?;
        columns = names.into_iter().map(ReportColumn::Spec).collect();
    }
    Ok(Output {
        columns,
        rows: Some(in_place(table.rows.len() >= MANY_ROWS, || {
            table.rows.into_iter().map(ReportRow::List).collect()
        })),
        ..Output::default()
    })
}

/// `as_dict(no_default_fields=True, no_child_table_fields=True)`.
fn is_row_field(key: &str) -> bool {
    karat_core::model::DEFAULT_FIELDS.contains(&key)
        || karat_core::model::CHILD_TABLE_FIELDS.contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_read_statements() {
        for q in [
            "select 1",
            "  SELECT 1",
            "explain select 1",
            "with x as (select 1) select 1",
        ] {
            assert_eq!(check_safe(q), Ok(()), "{q}");
        }
        for q in [
            "update x set a = 1",
            "/* x */ select 1",
            "show tables",
            "(select 1)",
            "select 1 INTO  OUTFILE '/tmp/x'",
            "select 1 into\ndumpfile '/tmp/x'",
            "",
        ] {
            assert_eq!(check_safe(q), Err("Read-Only queries are allowed"), "{q}");
        }
        assert_eq!(
            check_safe("select * from `__Auth`"),
            Err("Reading passwords is not allowed")
        );
    }
}
