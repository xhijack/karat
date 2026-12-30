//! `__workflow_docs` (`frappe/desk/form/meta.py:FormMeta.load_workflows` 220-230): the active Workflow document and the
//! Workflow State of each of its `states` rows, built with `Document.as_dict(no_nulls=True)`.

use crate::MetaError;
use karat_core::{Ctx, DocMeta, Value};
use karat_db::Row;
use serde_json::{Map, Value as Json};

/// Contents of `__workflow_docs` for `doctype`; an empty list without an active Workflow.
pub(crate) async fn workflow_docs(ctx: &mut Ctx, doctype: &str) -> Result<Vec<Json>, MetaError> {
    // `get_workflow_name`: `frappe.db.get_value("Workflow", {"document_type": dt, "is_active": 1}, "name")`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabWorkflow` WHERE `document_type` = ? AND `is_active` = 1 \
         ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(name) = rows.first().and_then(|r| r.get("name")).cloned() else {
        return Ok(Vec::new());
    };
    let workflow = doc_dict(ctx, "Workflow", &name).await?;
    let states: Vec<Value> = workflow
        .get("states")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| s.get("state").and_then(Json::as_str).map(Value::from))
        .collect();
    let mut out = vec![Json::Object(workflow)];
    for state in states {
        out.push(Json::Object(doc_dict(ctx, "Workflow State", &state).await?));
    }
    Ok(out)
}

/// `frappe.get_doc(doctype, name).as_dict(no_nulls=True)` for an ordinary DocType without virtual fields.
async fn doc_dict(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
) -> Result<Map<String, Json>, MetaError> {
    let meta = crate::get_meta(ctx, doctype).await?;
    let sql = format!(
        "SELECT * FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
    let Some(row) = rows.first() else {
        return Err(MetaError::NotFound {
            doctype: doctype.to_owned(),
            name: name.as_str().unwrap_or_default().to_owned(),
        });
    };
    let mut out = row_dict(&meta, row);
    for (fieldname, child) in meta.table_doctypes(false) {
        let child_meta = crate::get_meta(ctx, &child).await?;
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC",
            karat_db::quote_ident(&karat_db::table_name(&child))
        );
        let params = [
            name.clone(),
            Value::from(doctype),
            Value::from(fieldname.as_str()),
        ];
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        let rows = rows
            .iter()
            .map(|r| Json::Object(row_dict(&child_meta, r)))
            .collect();
        out.insert(fieldname, Json::Array(rows));
    }
    for key in ["_user_tags", "_liked_by"] {
        if let Some(v) = row
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
        {
            out.insert(key.into(), Json::from(v));
        }
    }
    Ok(out)
}

/// Valid columns that are not NULL, in `meta._valid_fields` order, then `doctype`.
fn row_dict(meta: &DocMeta, row: &Row) -> Map<String, Json> {
    let mut out: Map<String, Json> = meta
        .valid_fields()
        .into_iter()
        .filter_map(|f| {
            let v = row.get(&f).filter(|v| !v.is_null())?.to_json();
            Some((f, v))
        })
        .collect();
    out.insert("doctype".into(), Json::String(meta.name.clone()));
    out
}
