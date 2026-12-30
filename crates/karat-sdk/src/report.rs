//! Registry of Rust Script Reports (M6-D14, FR-SDK-1; docs/m6/interfaces.md part 5). Upstream imports the report module
//! and calls `execute(filters)` (`core/doctype/report/report.py:execute_module` 226-232); Karat maps the same dotted
//! path to a Rust function. Permissions, masks, and the total row are the work of the caller (`desk/query_report.py`),
//! not of the report function.

use crate::app::{AppError, apps};
/// Used in the signatures of [`ReportFn`], [`ReportColumn`], and [`ReportRow`].
pub use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::OnceLock;

/// One column: a string `"Label:Fieldtype/Options:Width"` or a DocField dict.
#[derive(Debug, Clone, PartialEq)]
pub enum ReportColumn {
    Spec(String),
    Dict(IndexMap<String, Json>),
}

/// One result row. Cells are [`Value`], not JSON: `add_total_row` (`desk/query_report.py`) adds up by the
/// Python type of the cell (`int`, `float`, `timedelta`).
#[derive(Debug, Clone, PartialEq)]
pub enum ReportRow {
    List(Vec<Value>),
    Dict(IndexMap<String, Value>),
}

/// Return tuple of `execute`: `columns, result, message, chart, report_summary, skip_total_row`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReportOutput {
    pub columns: Vec<ReportColumn>,
    pub result: Vec<ReportRow>,
    pub message: Option<Json>,
    pub chart: Option<Json>,
    pub report_summary: Option<Json>,
    pub skip_total_row: bool,
}

/// `execute(filters)`; the filter keys keep the order sent by the client.
pub type ReportFn =
    for<'a> fn(&'a mut Ctx, IndexMap<String, Json>) -> BoxFuture<'a, FrappeResult<ReportOutput>>;

/// Dotted path `<app>.<module>.report.<name>.<name>.execute` -> Rust function.
#[derive(Clone, Default)]
pub struct ReportRegistry {
    reports: HashMap<String, ReportFn>,
}

impl std::fmt::Debug for ReportRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.paths()).finish()
    }
}

impl ReportRegistry {
    /// Register `f` under `path`; a duplicate path is rejected.
    pub fn insert(&mut self, path: &str, f: ReportFn) -> Result<(), AppError> {
        if self.reports.contains_key(path) {
            return Err(AppError::DuplicatePath(path.to_owned()));
        }
        self.reports.insert(path.to_owned(), f);
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<ReportFn> {
        self.reports.get(path).copied()
    }

    /// Registered paths, sorted.
    pub fn paths(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.reports.keys().map(String::as_str).collect();
        out.sort_unstable();
        out
    }
}

/// `frappe.scrub(txt)` (`frappe/__init__.py:scrub`): spaces and `-` become `_`, lower case.
pub fn scrub(txt: &str) -> String {
    txt.replace([' ', '-'], "_").to_lowercase()
}

/// `report.py:execute_module` 226-232: `get_report_module_dotted_path(module, name) + ".execute"`. The caller looks up
/// the report module (`Report.module`, or the module of `ref_doctype` when empty) and the app that owns that module.
pub fn report_path(app: &str, module: &str, report: &str) -> String {
    let (module, report) = (scrub(module), scrub(report));
    format!("{app}.{module}.report.{report}.{report}.execute")
}

static FRAPPE_REPORTS: OnceLock<ReportRegistry> = OnceLock::new();

/// Install the ported built-in frappe reports (`karat-desk`, S13), once per process.
pub fn install_frappe_reports(reg: ReportRegistry) -> Result<(), Box<ReportRegistry>> {
    FRAPPE_REPORTS.set(reg).map_err(Box::new)
}

/// Rust implementation for `path`: frappe reports, then Rust apps. Only apps in `installed` (`installed_apps` of the
/// site); `None` = there is no Rust port (D-4 S-DESK-12 in the caller).
pub fn find_report(path: &str, installed: &[String]) -> Option<ReportFn> {
    let app = path.split('.').next()?;
    if !installed.iter().any(|a| a == app) {
        return None;
    }
    if app == "frappe" {
        return FRAPPE_REPORTS.get()?.get(path);
    }
    apps().get(app)?.reports.get(path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn empty<'a>(
        _ctx: &'a mut Ctx,
        _filters: IndexMap<String, Json>,
    ) -> BoxFuture<'a, FrappeResult<ReportOutput>> {
        Box::pin(async { Ok(ReportOutput::default()) })
    }

    #[test]
    fn path_matches_get_report_module_dotted_path() {
        assert_eq!(
            report_path("frappe", "Core", "Permitted Documents For User"),
            "frappe.core.report.permitted_documents_for_user.permitted_documents_for_user.execute"
        );
        assert_eq!(
            report_path("karat_demo", "Karat Demo", "Demo-Task Summary"),
            "karat_demo.karat_demo.report.demo_task_summary.demo_task_summary.execute"
        );
    }

    #[test]
    fn only_installed_apps_and_duplicate_path_rejected() {
        let path = report_path("frappe", "Core", "Uji S6");
        let mut reg = ReportRegistry::default();
        reg.insert(&path, empty).unwrap();
        assert_eq!(
            reg.insert(&path, empty),
            Err(AppError::DuplicatePath(path.clone()))
        );
        assert_eq!(reg.paths(), [path.as_str()]);
        assert!(find_report(&path, &["frappe".into()]).is_none());
        install_frappe_reports(reg.clone()).unwrap();
        assert!(install_frappe_reports(reg).is_err());
        assert!(find_report(&path, &["frappe".into()]).is_some());
        assert!(find_report(&path, &[]).is_none());
        assert!(find_report("frappe.lain.execute", &["frappe".into()]).is_none());
    }
}
