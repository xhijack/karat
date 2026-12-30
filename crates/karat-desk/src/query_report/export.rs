//! `desk/query_report.py:export_query` in CSV and Excel format. The report is run again through the same path as
//! `run`, so its row filter and masks are the same; only the row order (`visible_idx`) is taken from the client.

use super::columns::{Column, fieldname, text};
use super::totals::{Tree, add_total_row};
use super::{RUN, RunArgs, RunResult, loads, request_limit, rows_json, run_report, send_titles};
use crate::export::{Cell, CsvWriter, Quoting, can_export, csv_field, handle_html, pop_csv_params};
use crate::reportview::{clean_params, parse_json};
use crate::search::translate::Translator;
use crate::xlsx;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::meta::value_cint;
use karat_core::pystr::cint;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::py;
use karat_doc::format::{FormatSettings, format_date, format_datetime, format_duration};
use karat_doc::num::py_round;
use karat_doc::pyval::{cstr, py_type_name, truthy};
use karat_doc::serialize::py_str_timedelta;
use karat_http::response::{
    Binary, ResponseType, WebPageOpts, respond_as_web_page, set_response_type,
};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_sdk::report::ReportRow;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;

fn type_error(message: impl Into<String>) -> FrappeError {
    FrappeError::new(ExcType::TypeError, message)
}

fn export_query(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let mut form = ctx.form_dict.clone();
        let (delimiter, quoting, decimal_sep) = pop_csv_params(&mut form)?;
        clean_params(&mut form);
        parse_json(&mut form)?;
        let get = |k: &str| form.get(k).cloned().unwrap_or_default();
        let requested = get("report_name");
        check_permission(ctx, &requested).await?;
        let background = get("export_in_background");
        if py::truthy(&background) && crate::export::py_int(&background)? != 0 {
            // STUB S-DESK-14: background export (`run_export_query_job` job, email with a download link).
            return Err(ctx.not_implemented("export_query export_in_background"));
        }
        let format = get("file_format_type");
        let custom_columns = match get("custom_columns") {
            c if py::truthy(&c) => loads(&c)?,
            _ => Json::Null,
        };
        let visible = match get("visible_idx") {
            v if py::truthy(&v) => loads(&v)?,
            _ => Json::Null,
        };
        let Json::String(report_name) = requested else {
            return Err(FrappeError::new(
                ExcType::FrappeTypeError,
                format!(
                    "Argument 'report_name' in '{RUN}' should be of type 'str' but got '{}' instead.",
                    py::type_name(&requested)
                ),
            ));
        };
        let filters = get("filters");
        super::check_filters_type(&filters)?;
        let args = RunArgs {
            report_name: report_name.clone(),
            filters: filters.clone(),
            custom_columns,
            limit: Some(request_limit(ctx)),
            ..RunArgs::default()
        };
        let mut out = run_report(ctx, args).await?;
        if out.columns.is_empty() {
            respond_as_web_page(
                ctx,
                "No data to export",
                "You can try changing the filters of your report.",
                WebPageOpts::default(),
            );
            return Ok(None);
        }
        let is_excel = format == "Excel";
        if format != "CSV" && !is_excel {
            // `run` has already sent `_link_titles`, so the error response contains them.
            let rows = out.rows.map(rows_json).unwrap_or_default();
            send_titles(ctx, &out.columns, &rows).await?;
            return Err(ctx.throw_with(
                MsgPrint::new("Only CSV and Excel formats are supported for export")
                    .title(format!("Unsupported file format: {}", py::str_of(&format)))
                    .raise(ExcType::ValidationError)
                    .indicator("red"),
            ));
        }
        let tr = Translator::load(ctx, "query_report.export_query").await?;
        if py::truthy(&visible) && !sbool(&get("ignore_visible_idx")) {
            let many = out.rows.as_ref().is_some_and(|r| r.len() >= MANY_ROWS);
            in_place(many, || select_rows(ctx, &mut out, &visible, &tr))?;
        }
        let settings = FormatSettings::load(ctx).await?;
        let layout = Layout {
            indentation: cint(&get("include_indentation")) != 0,
            hidden: cint(&get("include_hidden_columns")) != 0,
        };
        let mut head = Vec::new();
        let include_filters = get("include_filters");
        if cint(&include_filters) != 0 {
            head = filter_rows(&get("applied_filters"))?;
        }
        let filters_shown = head.len().saturating_sub(1);
        head.push(layout.header(&out.columns, &tr));
        let (extension, content) = if is_excel {
            let has_total = py::truthy(&out.add_total_row());
            let sheet = ExcelSheet {
                name: report_name.clone(),
                head,
                filters: filters_shown,
                columns: out.columns,
                rows: out.rows.unwrap_or_default(),
                has_total,
                layout,
                settings,
            };
            ("xlsx", sheet.write(ctx).await?)
        } else {
            if matches!(delimiter, '"' | '\r' | '\n') {
                // STUB S-DESK-03 (2, M7): validation of the `csv.writer` dialect.
                return Err(ctx.not_implemented("export_query invalid csv_delimiter"));
            }
            let sheet = Sheet {
                head,
                columns: out.columns,
                rows: out.rows.unwrap_or_default(),
                layout,
                settings,
                writer: CsvWriter::new(delimiter, Quoting::from_int(quoting)?),
                decimal_sep,
            };
            let write = karat_core::html::same_request(move || sheet.csv());
            let text = karat_http::tasks::blocking(write).await??;
            ("csv", text.into_bytes())
        };
        let name = if py::truthy(&include_filters) {
            file_name(report_name, &filters)?
        } else {
            report_name
        };
        // `provide_binary_file(_(report_name), ...)`, which calls `_()` once more.
        let name = tr.tr(&tr.tr(&name));
        set_response_type(
            ctx,
            ResponseType::Binary(Binary {
                filename: format!("{name}.{extension}"),
                content: content.into(),
            }),
        );
        Ok(None)
    })
}

/// `can_export(get_cached_value("Report", name, "ref_doctype"), raise_exception=True)`; its error comes without a
/// msgprint.
async fn check_permission(ctx: &mut Ctx, report_name: &Json) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `ref_doctype` FROM `tabReport` WHERE `name` = ? LIMIT 1",
        &[Value::Str(py::str_of(report_name))],
    )
    .await?;
    let doctype = rows.first().and_then(|r| r.get("ref_doctype")).map(cstr);
    let Some(doctype) = doctype.filter(|d| !d.is_empty()) else {
        // Missing report: a System Manager is passed on to `run` (404), others fail in `get_role_permissions(None)`.
        let mine = karat_perm::roles::session_roles(ctx).await?;
        if mine.iter().any(|r| r == "System Manager") {
            return Ok(());
        }
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'name'",
        ));
    };
    if can_export(ctx, &doctype, false).await? {
        return Ok(());
    }
    Err(FrappeError::new(
        ExcType::PermissionError,
        format!("You are not allowed to export {doctype} doctype"),
    ))
}

/// `bool(sbool(x))`.
fn sbool(v: &Json) -> bool {
    match v {
        Json::String(s) => match s.to_lowercase().as_str() {
            "true" | "1" => true,
            "false" | "0" => false,
            _ => !s.is_empty(),
        },
        other => py::truthy(other),
    }
}

/// The content of the CSV file, written row by row on a blocking thread: a report result can be large.
struct Sheet {
    /// The filter rows and the column titles.
    head: Vec<Vec<Cell>>,
    columns: Vec<Column>,
    rows: Vec<ReportRow>,
    layout: Layout,
    settings: FormatSettings,
    writer: CsvWriter,
    decimal_sep: String,
}

impl Sheet {
    fn csv(mut self) -> FrappeResult<String> {
        format_fields(&self.settings, &self.columns, &mut self.rows, true)?;
        for row in std::mem::take(&mut self.head) {
            self.write(row)?;
        }
        for row in std::mem::take(&mut self.rows) {
            let cells = self.layout.row(&self.columns, &row)?;
            self.write(cells)?;
        }
        Ok(self.writer.into_string())
    }

    fn write(&mut self, row: Vec<Cell>) -> FrappeResult<()> {
        let fields = row
            .into_iter()
            .map(|c| {
                let c = match c {
                    Cell::Str(s) => Cell::Str(handle_html(s)?),
                    other => other,
                };
                Ok(csv_field(c, &self.decimal_sep))
            })
            .collect::<FrappeResult<Vec<_>>>()?;
        self.writer.writerow(&fields)
    }
}

/// `build_xlsx_data(..., build_styles=True)` and `make_xlsx`. Unlike CSV, dates keep their type and indentation
/// becomes a cell style.
struct ExcelSheet {
    name: String,
    head: Vec<Vec<Cell>>,
    /// The number of filter rows in `head`.
    filters: usize,
    columns: Vec<Column>,
    rows: Vec<ReportRow>,
    has_total: bool,
    layout: Layout,
    settings: FormatSettings,
}

impl ExcelSheet {
    async fn write(mut self, ctx: &mut Ctx) -> FrappeResult<Vec<u8>> {
        let has_indentation = std::mem::take(&mut self.layout.indentation);
        let columns: Vec<xlsx::Column> = self
            .columns
            .iter()
            .filter(|c| self.layout.shows(c))
            .map(|c| xlsx::Column {
                fieldname: fieldname(c).to_owned(),
                fieldtype: text(c, "fieldtype").unwrap_or_default().to_owned(),
                options: text(c, "options").unwrap_or_default().to_owned(),
                width: c.get("width").map_or(0, cint) as f64 / 10.0,
            })
            .collect();
        let count = self.rows.len();
        let rows = xlsx::Rows {
            filters: self.filters,
            first: self.head.len(),
            count,
            has_total: self.has_total,
        };
        let currencies = in_place(count >= MANY_ROWS, || {
            format_fields(&self.settings, &self.columns, &mut self.rows, false)?;
            let body = self.rows.iter();
            Ok::<_, FrappeError>(xlsx::Currencies::find(
                &columns,
                body.take(count.saturating_sub(usize::from(self.has_total))),
                |row, field| {
                    let value = match row {
                        ReportRow::Dict(d) => d.get(field),
                        // The indexes are visible columns, like upstream's `field_index_map`.
                        ReportRow::List(l) => columns
                            .iter()
                            .rposition(|c| c.fieldname == field)
                            .and_then(|i| l.get(i)),
                    };
                    value.filter(|v| truthy(v)).map(cstr)
                },
            ))
        })?;
        let book = xlsx::Book::load(ctx, self.name, columns, rows, currencies).await?;
        let (columns, layout) = (self.columns, self.layout);
        let is_tree = has_indentation && matches!(self.rows.first(), Some(ReportRow::Dict(_)));
        let (head, rows) = (self.head, self.rows);
        let write = karat_core::html::same_request(move || {
            let body = rows.into_iter().map(|row| {
                let indent = match &row {
                    ReportRow::Dict(d) if is_tree => d.get("indent").filter(|v| truthy(v)),
                    _ => None,
                };
                let indent = indent.map(|v| value_cint(Some(v)));
                Ok((indent, layout.row(&columns, &row)?))
            });
            book.write(head, body)
        });
        karat_http::tasks::blocking(write).await?
    }
}

/// Selects result rows. Rows are moved, and only those requested more than once are copied, up to the number of
/// rows in the report at most: the client decides the length of `visible_idx` (K-M6-36).
struct Picker {
    rows: Vec<Option<ReportRow>>,
    /// The position in `picked` of a row that has already been moved there.
    at: HashMap<usize, usize>,
    picked: Vec<ReportRow>,
}

impl Picker {
    fn new(rows: Vec<ReportRow>) -> Self {
        Self {
            rows: rows.into_iter().map(Some).collect(),
            at: HashMap::new(),
            picked: Vec::new(),
        }
    }

    /// False: the selection would exceed the contents of the report.
    fn pick(&mut self, idx: usize) -> bool {
        let count = self.rows.len();
        let Some(slot) = self.rows.get_mut(idx) else {
            return true;
        };
        if self.picked.len() == count {
            return false;
        }
        let row = match slot.take() {
            Some(row) => {
                self.at.insert(idx, self.picked.len());
                Some(row)
            }
            None => self.at.get(&idx).and_then(|i| self.picked.get(*i)).cloned(),
        };
        self.picked.extend(row);
        true
    }
}

/// The rows that the client chose, in its order (indexes out of range are skipped), then the total row is computed
/// again.
fn select_rows(
    ctx: &mut Ctx,
    out: &mut RunResult,
    visible: &Json,
    tr: &Translator,
) -> FrappeResult<()> {
    let Json::Array(visible) = visible else {
        return Err(type_error(format!(
            "'{}' object is not iterable",
            py::type_name(visible)
        )));
    };
    let mut rows = Picker::new(out.rows.take().unwrap_or_default());
    for idx in visible {
        let Some(idx) = idx.as_i64() else {
            return Err(type_error(format!(
                "'<=' not supported between instances of 'int' and '{}'",
                py::type_name(idx)
            )));
        };
        if usize::try_from(idx).is_ok_and(|i| !rows.pick(i)) {
            // STUB S-DESK-03 (2, M7): a `visible_idx` that repeats rows until there are more than the report contains.
            return Err(ctx.not_implemented("export_query repeated visible_idx"));
        }
    }
    let mut selected = rows.picked;
    if py::truthy(&out.add_total_row()) {
        add_total_row(&mut selected, &out.columns, Tree::default(), tr)?;
    }
    out.rows = Some(selected);
    Ok(())
}

fn cell_mut<'a>(row: &'a mut ReportRow, idx: usize, col: &Column) -> Option<&'a mut Value> {
    match row {
        ReportRow::Dict(d) => d.get_mut(fieldname(col)),
        ReportRow::List(l) => l.get_mut(idx),
    }
}

/// `format_fields(data, file_format_type)`; `dates_as_text` is false for Excel.
fn format_fields(
    settings: &FormatSettings,
    columns: &[Column],
    rows: &mut [ReportRow],
    dates_as_text: bool,
) -> FrappeResult<()> {
    for (idx, col) in columns.iter().enumerate() {
        let precision = col.get("precision").filter(|p| py::truthy(p));
        let fieldtype = text(col, "fieldtype").unwrap_or_default();
        for row in rows.iter_mut() {
            let Some(val) = cell_mut(row, idx, col).filter(|v| truthy(v)) else {
                continue;
            };
            let formatted = match (fieldtype, precision) {
                ("Duration", _) => Value::Str(format_duration(value_cint(Some(val)), false)),
                ("Currency", Some(precision)) => round(val, precision)?,
                ("Date", _) if dates_as_text => Value::Str(format_date(settings, val)?),
                ("Datetime", _) if dates_as_text => {
                    format_datetime(settings, val)?.map_or(Value::Null, Value::Str)
                }
                ("Link" | "Dynamic Link", _) => match val.as_str() {
                    Some(s) if s.starts_with('\'') && s.ends_with('\'') => {
                        Value::from(s.get(1..s.len() - 1).unwrap_or_default())
                    }
                    _ => continue,
                },
                _ => break,
            };
            *val = formatted;
        }
    }
    Ok(())
}

/// `round(val, precision)`.
fn round(val: &Value, precision: &Json) -> FrappeResult<Value> {
    let Some(digits) = precision.as_i64() else {
        return Err(type_error(format!(
            "'{}' object cannot be interpreted as an integer",
            py::type_name(precision)
        )));
    };
    match val {
        Value::Float(f) => Ok(Value::Float(py_round(*f, digits))),
        // STUB S-DOC-20: a result outside i64 (unbounded Python int).
        Value::Int(i) => round_int(*i, digits).map(Value::Int).ok_or_else(|| {
            FrappeError::not_implemented("round outside i64 (unbounded Python int)")
        }),
        other => Err(type_error(format!(
            "type {} doesn't define __round__ method",
            py_type_name(other)
        ))),
    }
}

/// `int.__round__(ndigits)` (`longobject.c:int___round___impl`): exact, ties to even. `None` if the result is
/// outside i64.
fn round_int(val: i64, digits: i64) -> Option<i64> {
    if digits >= 0 {
        return Some(val);
    }
    let dropped = digits.unsigned_abs();
    // Half of 10^20 is already above |i64|.
    if dropped >= 20 {
        return Some(0);
    }
    let unit = 10_i128.pow(dropped as u32);
    let val = i128::from(val);
    let low = val.div_euclid(unit);
    let twice = 2 * val.rem_euclid(unit);
    let is_up = twice > unit || (twice == unit && low % 2 != 0);
    i64::try_from((low + i128::from(is_up)) * unit).ok()
}

/// The `applied_filters` rows above the header, closed by an empty row; without `applied_filters` there are no rows
/// at all.
fn filter_rows(applied: &Json) -> FrappeResult<Vec<Vec<Cell>>> {
    if !py::truthy(applied) {
        return Ok(Vec::new());
    }
    let Json::Object(applied) = applied else {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'items'",
                py::type_name(applied)
            ),
        ));
    };
    let text = |v: &Json| {
        if v.is_null() {
            String::new()
        } else {
            py::str_of(v)
        }
    };
    let mut out: Vec<Vec<Cell>> = applied
        .iter()
        .filter(|(_, v)| py::truthy(v))
        .map(|(name, value)| {
            let value = match value {
                Json::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
                other => text(other),
            };
            vec![Cell::Str(name.clone()), Cell::Str(value)]
        })
        .collect();
    out.push(Vec::new());
    Ok(out)
}

/// `build_xlsx_data(...)`: the visible columns and the cells of each row.
struct Layout {
    indentation: bool,
    hidden: bool,
}

impl Layout {
    fn shows(&self, col: &Column) -> bool {
        self.hidden || !col.get("hidden").is_some_and(py::truthy)
    }

    fn header(&self, columns: &[Column], tr: &Translator) -> Vec<Cell> {
        columns
            .iter()
            .filter(|c| self.shows(c))
            .map(|c| match c.get("label") {
                None | Some(Json::Null) => Cell::None,
                Some(l) => Cell::Str(tr.tr(&py::str_of(l))),
            })
            .collect()
    }

    fn row(&self, columns: &[Column], row: &ReportRow) -> FrappeResult<Vec<Cell>> {
        let empty = Value::from("");
        let indent = match row {
            ReportRow::Dict(d) if self.indentation => value_cint(d.get("indent")),
            _ => 0,
        };
        let mut out = Vec::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            if !self.shows(col) {
                continue;
            }
            let value = match row {
                ReportRow::Dict(d) => d
                    .get(fieldname(col))
                    .or_else(|| text(col, "label").and_then(|l| d.get(l)))
                    .unwrap_or(&empty),
                ReportRow::List(l) => l.get(idx).ok_or_else(super::columns::index_error)?,
            };
            out.push(if idx == 0 && indent != 0 {
                let pad = "    ".repeat(usize::try_from(indent).unwrap_or(0));
                let text = match value {
                    Value::Time(t) => py_str_timedelta(*t),
                    other => cstr(other),
                };
                Cell::Str(format!("{pad}{text}"))
            } else {
                Cell::from_value(value)?
            });
        }
        Ok(out)
    }
}

/// The file name with filter value suffixes, as long as its length is under 200 characters.
fn file_name(mut name: String, filters: &Json) -> FrappeResult<String> {
    let empty = Map::new();
    let filters = match filters {
        Json::Object(f) => f,
        _ => &empty,
    };
    for value in filters.values() {
        let suffix = match value {
            Json::Array(items) => {
                let items: Vec<&str> = items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        v.as_str().ok_or_else(|| {
                            type_error(format!(
                                "sequence item {i}: expected str instance, {} found",
                                py::type_name(v)
                            ))
                        })
                    })
                    .collect::<FrappeResult<_>>()?;
                format!("_{}", items.join(","))
            }
            Json::String(s) if s != "Yes" && s != "No" => format!("_{s}"),
            _ => String::new(),
        };
        if name.chars().count() + suffix.chars().count() < 200 {
            name.push_str(&suffix);
        }
    }
    Ok(name)
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(
        "frappe.desk.query_report.export_query",
        export_query,
    ));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use indexmap::IndexMap;
    use serde_json::json;

    fn column(j: Json) -> Column {
        j.as_object().unwrap().clone().into_iter().collect()
    }

    #[test]
    fn backup_file_names() {
        let f = |filters: Json| file_name("R".into(), &filters).unwrap();
        assert_eq!(
            f(json!({ "a": "x", "b": ["p", "q"], "c": 3, "d": "Yes", "e": "" })),
            "R_x_p,q_"
        );
        assert_eq!(f(Json::Null), "R");
        assert_eq!(f(json!({ "a": "x".repeat(198), "b": "y" })), "R_y");
        assert_eq!(
            file_name("R".into(), &json!({ "a": ["x", 1] }))
                .unwrap_err()
                .message,
            "sequence item 1: expected str instance, int found"
        );
    }

    #[test]
    fn picked_rows() {
        let row = |n: i64| ReportRow::List(vec![Value::Int(n)]);
        let pick = |idx: &[usize]| {
            let mut p = Picker::new((0..3).map(row).collect());
            idx.iter().all(|i| p.pick(*i)).then_some(p.picked)
        };
        assert_eq!(pick(&[2, 9, 0]), Some(vec![row(2), row(0)]));
        assert_eq!(pick(&[1, 1, 0]), Some(vec![row(1), row(1), row(0)]));
        assert_eq!(pick(&[0, 1, 2, 9]).map(|p| p.len()), Some(3));
        assert_eq!(pick(&[1, 1, 1, 1]), None);
    }

    #[test]
    fn hidden_columns_and_indentation() {
        let columns = [
            column(json!({ "fieldname": "a", "label": "A" })),
            column(json!({ "fieldname": "b", "label": "B", "hidden": 1 })),
            column(json!({ "fieldname": "c" })),
        ];
        let row = ReportRow::Dict(IndexMap::from([
            ("a".into(), Value::from("x")),
            ("B".into(), Value::Int(2)),
            ("indent".into(), Value::Int(2)),
        ]));
        let tr = Translator::identity();
        let plain = Layout {
            indentation: false,
            hidden: false,
        };
        assert_eq!(
            plain.header(&columns, &tr),
            [Cell::Str("A".into()), Cell::None]
        );
        assert_eq!(
            plain.row(&columns, &row).unwrap(),
            [Cell::Str("x".into()), Cell::Str(String::new())]
        );
        let all = Layout {
            indentation: true,
            hidden: true,
        };
        assert_eq!(
            all.row(&columns, &row).unwrap(),
            [
                Cell::Str("        x".into()),
                Cell::Int(2),
                Cell::Str(String::new())
            ]
        );
    }

    #[test]
    fn exported_filter_rows() {
        assert!(filter_rows(&json!({})).unwrap().is_empty());
        assert_eq!(
            filter_rows(&json!({ "Jenis": "A", "Daftar": ["a", null, 2], "Kosong": "" })).unwrap(),
            [
                vec![Cell::Str("Jenis".into()), Cell::Str("A".into())],
                vec![Cell::Str("Daftar".into()), Cell::Str("a, , 2".into())],
                vec![],
            ]
        );
    }

    #[test]
    fn currency_rounding() {
        assert_eq!(
            round(&Value::Float(2.675), &json!(2)).unwrap(),
            Value::Float(2.67)
        );
        assert_eq!(
            round(&Value::Int(1234), &json!(2)).unwrap(),
            Value::Int(1234)
        );
        assert_eq!(
            round(&Value::Float(1.0), &json!("2")).unwrap_err().message,
            "'str' object cannot be interpreted as an integer"
        );
        // Python `round(int, n)` does not go through float, also for negative n.
        for (val, digits, want) in [
            (9_007_199_254_740_993, 2, 9_007_199_254_740_993),
            (9_007_199_254_740_993, -1, 9_007_199_254_740_990),
            (9_007_199_254_740_995, -1, 9_007_199_254_741_000),
            (1250, -2, 1200),
            (1350, -2, 1400),
            (-1250, -2, -1200),
            (-1350, -2, -1400),
            (50, -2, 0),
            (51, -2, 100),
            (5_000_000_000_000_000_000, -19, 0),
            (7, -40, 0),
        ] {
            assert_eq!(
                round(&Value::Int(val), &json!(digits)).unwrap(),
                Value::Int(want),
                "round({val}, {digits})"
            );
        }
        // Python: 9223372036854775810.
        assert_eq!(
            round(&Value::Int(i64::MAX), &json!(-1)).unwrap_err().exc,
            ExcType::NotImplementedError
        );
    }
}
