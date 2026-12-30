//! `desk/query_report.py:get_report_doc`: the Report document with its permissions.

use crate::nav::workspaces::{CustomRoleField, custom_allowed_roles};
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_doc::load;
use karat_doc::pyval::{cstr, truthy};
use karat_doc::serialize::{AsDict, as_dict};
use karat_http::ServerPaths;
use karat_meta::modules::scrub;
use karat_perm::{ADMINISTRATOR, HasPerm};
use serde_json::{Map, Value as Json};

/// A Report document that has passed the permission checks.
pub struct Report {
    loaded: load::Loaded,
    pub name: String,
    pub ref_doctype: String,
}

/// Location of the module files of a standard report: the app and `<module>/report/<name>/<name>`.
pub struct ModuleFiles {
    pub app: String,
    pub module: String,
    /// Without an extension.
    pub stem: String,
}

impl Report {
    fn doc(&self) -> &Document {
        &self.loaded.doc
    }

    pub fn text(&self, field: &str) -> String {
        self.doc().get(field).map(cstr).unwrap_or_default()
    }

    pub fn check(&self, field: &str) -> bool {
        self.doc().get(field).is_some_and(truthy)
    }

    /// `[d.as_dict() for d in self.<field>]` (`no_nulls` like `__json__`).
    pub fn rows(&self, field: &str, no_nulls: bool) -> FrappeResult<Vec<Json>> {
        let mut d = as_dict(self.doc(), &self.loaded.metas, AsDict { no_nulls })?;
        Ok(match d.shift_remove(field) {
            Some(Json::Array(rows)) => rows,
            _ => Vec::new(),
        })
    }

    /// `self.module or frappe.db.get_value("DocType", self.ref_doctype, "module")`.
    pub async fn module(&self, ctx: &mut Ctx) -> FrappeResult<String> {
        let own = self.text("module");
        if !own.is_empty() {
            return Ok(own);
        }
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `module` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
            &[Value::from(self.ref_doctype.as_str())],
        )
        .await?;
        Ok(rows
            .first()
            .and_then(|r| r.get("module"))
            .map(cstr)
            .unwrap_or_default())
    }
}

/// The file of report `name` in module `module`; None if no app declares that module.
pub async fn module_files(
    ctx: &mut Ctx,
    module: &str,
    name: &str,
) -> FrappeResult<Option<ModuleFiles>> {
    let Some(app) = karat_doc::module_def::module_app(ctx, module).await? else {
        return Ok(None);
    };
    let name = scrub(name);
    Ok(Some(ModuleFiles {
        app,
        module: module.to_owned(),
        stem: format!("{}/report/{name}/{name}", scrub(module)),
    }))
}

/// The `ServerPaths` of this request.
pub fn server_paths(ctx: &Ctx) -> FrappeResult<std::sync::Arc<ServerPaths>> {
    ServerPaths::of(ctx).ok_or_else(|| FrappeError::internal("ServerPaths is missing from ctx.ext"))
}

/// `get_report_doc(report_name)`.
pub async fn get_report_doc(ctx: &mut Ctx, report_name: &str) -> FrappeResult<Report> {
    let Some(loaded) = load::get_doc(ctx, "Report", report_name, false).await? else {
        return Err(load::not_found(ctx, "Report", report_name));
    };
    let field = |f: &str| loaded.doc.get(f).map(cstr).unwrap_or_default();
    let report = Report {
        name: field("name"),
        ref_doctype: field("ref_doctype"),
        loaded,
    };
    if report.text("report_type") == "Custom Report" {
        // STUB S-DESK-14: Custom Report (`get_reference_report`, `custom_columns` and `custom_filters` from `json`).
        return Err(ctx.not_implemented("running a Custom Report"));
    }
    if !is_permitted(ctx, &report.name).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            format!("You don't have access to Report: {}", report.name),
        ));
    }
    let perm = HasPerm::new(&report.ref_doctype, "report").quiet();
    if !karat_perm::has_permission(ctx, perm).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            format!(
                "You don't have permission to get a report on: {}",
                report.ref_doctype
            ),
        ));
    }
    if report.check("disabled") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Report {report_name} is disabled"),
        ));
    }
    Ok(report)
}

/// `Report.is_permitted()`: the report's `Has Role` roles or its Custom Role roles; no roles = everyone may.
async fn is_permitted(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ?",
        &[Value::from(name)],
    )
    .await?;
    let mut allowed: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("role").map(cstr))
        .collect();
    let custom = custom_allowed_roles(ctx, CustomRoleField::Report, name).await?;
    if !custom.is_empty() {
        allowed = custom;
    }
    if allowed.is_empty() {
        return Ok(true);
    }
    let roles = karat_perm::roles::session_roles(ctx).await?;
    Ok(roles.iter().any(|r| allowed.contains(r)))
}

/// `validate_filters_permissions(report_name, filters, user, js_filters)`: the user must be allowed to `select` the
/// values of Link filters (the report's filters and the filters named by the client).
pub async fn validate_filters(
    ctx: &mut Ctx,
    report_name: &str,
    filters: &Json,
    js_filters: &Json,
) -> FrappeResult<()> {
    if !py::truthy(filters) {
        return Ok(());
    }
    let js_filters = super::loads(js_filters)?;
    let filters = super::loads(filters)?;
    let Some(loaded) = load::get_doc(ctx, "Report", report_name, false).await? else {
        return Err(load::not_found(ctx, "Report", report_name));
    };
    let mut fields: Vec<Map<String, Json>> = Vec::new();
    for row in loaded.doc.children.get("filters").into_iter().flatten() {
        let pick = |k: &str| (k.to_owned(), row.get(k).map_or(Json::Null, Value::to_json));
        fields.push(
            ["fieldname", "fieldtype", "options"]
                .map(pick)
                .into_iter()
                .collect(),
        );
    }
    match js_filters {
        Json::Null => {}
        Json::Array(rows) => {
            for row in rows {
                match row {
                    Json::Object(m) => fields.push(m),
                    other => return Err(no_attribute(&other, "get")),
                }
            }
        }
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "can only concatenate list (not \"{}\") to list",
                    py::type_name(&other)
                ),
            ));
        }
    }
    let Json::Object(filters) = filters else {
        // `fieldname in filters` on a list or text: only a filter name can match, and the indexing then fails.
        return Ok(());
    };
    // `has_permission` answers True for Administrator without looking at the value.
    if ctx.user == ADMINISTRATOR {
        return Ok(());
    }
    for field in &fields {
        let value = |k: &str| field.get(k).and_then(Json::as_str);
        let Some(filter) = value("fieldname").and_then(|f| filters.get(f)) else {
            continue;
        };
        if value("fieldtype") != Some("Link") {
            continue;
        }
        let doctype = value("options").unwrap_or("None");
        let name = linked_name(filter)?;
        let mut perm = HasPerm::new(doctype, "select");
        if let Some(name) = &name {
            perm = perm.name(name);
        }
        let allowed = karat_perm::has_permission(ctx, perm).await?;
        if !allowed {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "You do not have permission to access {doctype}: {}.",
                    py::str_of(filter)
                ),
            ));
        }
    }
    Ok(())
}

/// The document that `has_permission(doc=<filter value>)` checks: a falsy value means no document, `str | int`
/// (including `True`) is its name, otherwise `doc.doctype` does not exist.
fn linked_name(filter: &Json) -> FrappeResult<Option<String>> {
    match filter {
        v if !py::truthy(v) => Ok(None),
        Json::String(_) | Json::Bool(_) => Ok(Some(py::str_of(filter))),
        Json::Number(n) if !n.is_f64() => Ok(Some(n.to_string())),
        other => Err(no_attribute(other, "doctype")),
    }
}

fn no_attribute(v: &Json, attribute: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!(
            "'{}' object has no attribute '{attribute}'",
            py::type_name(v)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn link_filter_values() {
        for falsy in [
            json!(null),
            json!(""),
            json!(0),
            json!(0.0),
            json!(false),
            json!([]),
            json!({}),
        ] {
            assert_eq!(linked_name(&falsy).ok(), Some(None), "{falsy}");
        }
        for (value, name) in [
            (json!("0"), "0"),
            (json!(7), "7"),
            (json!(-7), "-7"),
            (json!(true), "True"),
        ] {
            assert_eq!(linked_name(&value).ok(), Some(Some(name.into())), "{value}");
        }
        for (value, kind) in [
            (json!(["a"]), "list"),
            (json!({"a": 1}), "dict"),
            (json!(1.0), "float"),
        ] {
            let e = linked_name(&value).err().map(|e| (e.exc, e.message));
            let message = format!("'{kind}' object has no attribute 'doctype'");
            assert_eq!(e, Some((ExcType::AttributeError, message)), "{value}");
        }
    }
}
