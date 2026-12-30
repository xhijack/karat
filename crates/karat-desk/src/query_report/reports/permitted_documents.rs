//! `core/report/permitted_documents_for_user/permitted_documents_for_user.py`: the documents of one DocType that a
//! given user can see. The caller filters the result again for the session user.

use indexmap::IndexMap;
use karat_core::meta::DocMeta;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryOutput, py};
use karat_doc::load;
use karat_doc::pyval::{cstr, truthy};
use karat_perm::query::PermEnv;
use karat_perm::user_perm::unscrub;
use karat_perm::{check, rights, roles};
use karat_sdk::report::{ReportColumn, ReportOutput, ReportRow};
use serde_json::{Map, Value as Json, json};

pub fn execute(
    ctx: &mut Ctx,
    filters: IndexMap<String, Json>,
) -> BoxFuture<'_, FrappeResult<ReportOutput>> {
    Box::pin(async move {
        roles::only_for(ctx, &["System Manager"], false).await?;
        let user = filters
            .get("user")
            .filter(|u| py::truthy(u))
            .map(py::str_of);
        let doctype = py::str_of(filters.get("doctype").unwrap_or(&Json::Null));
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let (mut columns, fields) = columns_and_fields(&doctype, &meta);

        let mut kwargs = Map::new();
        kwargs.insert("fields".into(), json!(fields));
        kwargs.insert("as_list".into(), json!(true));
        let args = ExecuteArgs::from_kwargs(kwargs)?;
        let mut log = Vec::new();
        let out = DatabaseQuery { doctype: &doctype }
            .execute(&mut PermEnv::new(ctx, user.as_deref()), &args, &mut log)
            .await;
        ctx.debug_log.extend(log);
        let mut rows = match out? {
            QueryOutput::Lists(rows) => rows,
            QueryOutput::Dicts(_) | QueryOutput::Pluck(_) => Vec::new(),
        };

        if filters.get("show_permissions").is_some_and(py::truthy) {
            let rights = rights::get_rights(ctx, &doctype).await?;
            columns.extend(rights.iter().map(|r| format!("{}:Check:80", unscrub(r))));
            for row in &mut rows {
                let name = row.first().cloned().unwrap_or(Value::Null);
                let Some(loaded) = load::get_doc_by(ctx, &doctype, &name, false).await? else {
                    return Err(load::not_found(ctx, &doctype, &cstr(&name)));
                };
                let granted =
                    check::get_doc_permissions(ctx, &loaded.doc, user.as_deref(), None).await?;
                row.extend(rights.iter().map(|r| {
                    match granted.0.get(r) {
                        None | Some(Json::Null) => Value::Null,
                        Some(v) => v
                            .as_i64()
                            .map_or_else(|| Value::Json(v.clone()), Value::Int),
                    }
                }));
            }
        }
        Ok(ReportOutput {
            columns: columns.into_iter().map(ReportColumn::Spec).collect(),
            result: rows.into_iter().map(ReportRow::List).collect(),
            ..ReportOutput::default()
        })
    })
}

/// `get_columns_and_fields(doctype)`.
fn columns_and_fields(doctype: &str, meta: &DocMeta) -> (Vec<String>, Vec<String>) {
    let mut columns = vec![format!("Name:Link/{doctype}:200")];
    let mut fields = vec!["name".to_owned()];
    for df in &meta.fields {
        if !df.truthy("in_list_view")
            || !karat_core::model::DATA_FIELDTYPES.contains(&df.fieldtype())
        {
            continue;
        }
        // f-string on None.
        let text = |key: &str| match df.get(key) {
            None | Some(Value::Null) => "None".to_owned(),
            Some(v) => cstr(v),
        };
        let fieldtype = match df.fieldtype() {
            "Link" => format!("Link/{}", text("options")),
            other => other.to_owned(),
        };
        let width = df
            .get("width")
            .filter(|w| truthy(w))
            .map_or("100".to_owned(), cstr);
        fields.push(format!("`{}`", text("fieldname")));
        columns.push(format!("{}:{fieldtype}:{width}", text("label")));
    }
    (columns, fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::meta::MetaRow;

    #[test]
    fn columns_from_list_fields() {
        let df = |fieldname: &str, fieldtype: &str, list: i64| {
            let mut row = MetaRow::new("DocField", IndexMap::new());
            row.set("fieldname", Value::from(fieldname));
            row.set("label", Value::from(fieldname.to_uppercase().as_str()));
            row.set("fieldtype", Value::from(fieldtype));
            row.set("in_list_view", Value::Int(list));
            row
        };
        let mut meta = DocMeta::new("X");
        let mut link = df("b", "Link", 1);
        link.set("options", Value::from("User"));
        link.set("width", Value::from("120px"));
        meta.fields = vec![
            df("a", "Data", 1),
            link,
            df("c", "Data", 0),
            df("d", "Table", 1),
        ];
        let (columns, fields) = columns_and_fields("X", &meta);
        assert_eq!(
            columns,
            ["Name:Link/X:200", "A:Data:100", "B:Link/User:120px"]
        );
        assert_eq!(fields, ["name", "`a`", "`b`"]);
    }
}
