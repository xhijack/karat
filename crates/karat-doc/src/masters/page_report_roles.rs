//! Role Permission for Page and Report
//! (`core/doctype/role_permission_for_page_and_report/role_permission_for_page_and_report.py`): a page without save
//! that writes Custom Role.

use super::dbapi::{self, field};
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::{DocState, child, lifecycle};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Role Permission for Page and Report";
const CUSTOM_ROLE: &str = super::custom_role::DOCTYPE;
/// `permissions.py:ALL_USER_ROLE`.
const ALL_USER_ROLE: &str = "All";

struct PageReportRoles;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PageReportRoles));
}

impl DocController for PageReportRoles {
    fn events(&self) -> &'static [Event] {
        &[]
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move { Err(dbapi::unclaimed(DOCTYPE, ev)) })
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[
            ("set_report_page_data", set_report_page_data),
            ("reset_roles", reset_roles),
            ("update_report_page_data", update_report_page_data),
        ]
    }

    fn method_params(&self, _method: &str) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

type Reply<'a> = BoxFuture<'a, FrappeResult<Option<Json>>>;

/// The Page or Report selected on this page.
struct Target {
    /// Custom Role field: `page` or `report`.
    column: String,
    doctype: String,
    name: String,
    /// `self.report`, which can be set even when `set_role_for` = Page.
    report: String,
}

impl Target {
    fn of(st: &DocState) -> Self {
        let doctype = field(st, "set_role_for");
        let report = field(st, "report");
        let name = if doctype == "Page" {
            field(st, "page")
        } else {
            report.clone()
        };
        Self {
            column: doctype.replace(' ', "_").to_lowercase(),
            doctype,
            name,
            report,
        }
    }

    async fn custom_role(&self, ctx: &mut Ctx) -> FrappeResult<Option<String>> {
        let filters = json!({ self.column.as_str(): self.name });
        dbapi::get_text(ctx, CUSTOM_ROLE, &filters, "name").await
    }

    /// `get_standard_roles`: the roles of the document itself.
    async fn standard_roles(&self, ctx: &mut Ctx) -> FrappeResult<Vec<Document>> {
        let doc = dbapi::get_doc(ctx, &self.doctype, &self.name).await?;
        Ok(role_rows(doc))
    }
}

fn role_rows(mut st: DocState) -> Vec<Document> {
    st.doc.children.shift_remove("roles").unwrap_or_default()
}

/// `self.set("roles", rows)`: rows of another document are used as they are, only their parent changes.
fn set_roles(st: &mut DocState, rows: Vec<Document>) -> FrappeResult<()> {
    let parent = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let mut table = Vec::with_capacity(rows.len());
    for mut row in rows {
        child::adopt(&mut row, parent.clone(), DOCTYPE, "roles")?;
        child::push_row(&mut table, row);
    }
    st.doc.children.insert("roles".to_owned(), table);
    Ok(())
}

fn set_report_page_data<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> Reply<'a> {
    Box::pin(async move {
        let target = Target::of(st);
        let roles = match target.custom_role(ctx).await? {
            Some(name) => role_rows(dbapi::get_doc(ctx, CUSTOM_ROLE, &name).await?),
            None => target.standard_roles(ctx).await?,
        };
        set_roles(st, roles)?;
        if !target.report.is_empty() {
            let filters = json!(target.report);
            let value = dbapi::get_value(ctx, "Report", &filters, "prepared_report").await?;
            let enabled = value.as_ref().map_or(0, crate::num::cint);
            st.doc.set("enable_prepared_report", Value::Int(enabled));
        }
        Ok(None)
    })
}

fn reset_roles<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _args: Map<String, Json>) -> Reply<'a> {
    Box::pin(async move {
        let roles = Target::of(st).standard_roles(ctx).await?;
        set_roles(st, roles)?;
        update(ctx, st).await?;
        Ok(None)
    })
}

fn update_report_page_data<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> Reply<'a> {
    Box::pin(async move {
        update(ctx, st).await?;
        Ok(None)
    })
}

/// `update_custom_roles`, then `update_disable_prepared_report`.
async fn update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let target = Target::of(st);
    let roles = st.doc.children.get("roles").into_iter().flatten();
    let roles: Vec<Json> = roles
        .map(|r| r.get("role").map_or(Json::Null, Value::to_json))
        .filter(|role| role != ALL_USER_ROLE)
        .map(|role| json!({ "role": role }))
        .collect();
    let roles = Value::Json(Json::Array(roles));
    if let Some(name) = target.custom_role(ctx).await? {
        let mut doc = dbapi::get_doc(ctx, CUSTOM_ROLE, &name).await?;
        child::set_table(&mut doc.doc, &doc.metas, "roles", roles)?;
        lifecycle::save(ctx, &mut doc).await?;
    } else {
        let mut values: IndexMap<String, Value> = IndexMap::new();
        values.insert(target.column.clone(), Value::from(target.name.as_str()));
        values.insert("roles".to_owned(), roles);
        // `args["ref_doctype"]` follows the `report` field, also when a Page is being set.
        if !target.report.is_empty() {
            let filters = json!(target.report);
            let ref_doctype = dbapi::get_value(ctx, "Report", &filters, "ref_doctype").await?;
            values.insert("ref_doctype".to_owned(), ref_doctype.unwrap_or(Value::Null));
        }
        let mut doc = DocState::from_values(ctx, CUSTOM_ROLE, values).await?;
        lifecycle::insert(ctx, &mut doc).await?;
    }
    if !target.report.is_empty() {
        let enabled = st.doc.get("enable_prepared_report").cloned();
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabReport` SET `prepared_report` = ? WHERE `name` = ?",
            &[
                enabled.unwrap_or(Value::Null),
                Value::from(target.report.as_str()),
            ],
        )
        .await?;
    }
    Ok(())
}
