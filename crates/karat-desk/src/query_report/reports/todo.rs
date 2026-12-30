//! `desk/report/todo/todo.py`: open ToDos owned by or assigned to the session user.

use crate::search::translate::Translator;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_db::query::QueryOutput;
use karat_doc::pyval::{cstr, truthy};
use karat_sdk::report::{ReportColumn, ReportOutput, ReportRow};
use serde_json::{Map, Value as Json, json};
use std::cmp::Reverse;

pub fn execute(
    ctx: &mut Ctx,
    _filters: IndexMap<String, Json>,
) -> BoxFuture<'_, FrappeResult<ReportOutput>> {
    Box::pin(async move {
        let mut kwargs = Map::new();
        kwargs.insert(
            "fields".into(),
            json!([
                "name",
                "date",
                "description",
                "priority",
                "reference_type",
                "reference_name",
                "assigned_by",
                "owner"
            ]),
        );
        kwargs.insert("filters".into(), json!({ "status": "Open" }));
        let mut todos = match crate::client::frappe_get_list(ctx, "ToDo", kwargs).await? {
            QueryOutput::Dicts(rows) => rows,
            QueryOutput::Lists(_) | QueryOutput::Pluck(_) => Vec::new(),
        };
        // Python `sort(reverse=True)` keeps the order of equal items.
        todos.sort_by_key(|t| {
            // Year and day of the year; without a date: 1900-01-01.
            let day = match t.get("date") {
                Some(Value::Date(d)) => d.to_ordinal_date(),
                _ => (1900, 1),
            };
            Reverse((priority(t.get("priority")), day))
        });
        let tr = Translator::load(ctx, "report ToDo").await?;
        let mut result = Vec::new();
        for t in todos {
            let get = |f: &str| t.get(f).cloned().unwrap_or(Value::Null);
            let own = |f: &str| t.get(f).and_then(Value::as_str) == Some(ctx.user.as_str());
            if !own("owner") && !own("assigned_by") {
                continue;
            }
            let reference = if t.get("reference_type").is_some_and(truthy) {
                let (dt, dn) = (
                    cstr(&get("reference_type")),
                    // `str.format` on None.
                    match get("reference_name") {
                        Value::Null => "None".to_owned(),
                        v => cstr(&v),
                    },
                );
                Value::Str(format!(r#"<a href="/desk/Form/{dt}/{dn}">{dt}: {dn}</a>"#))
            } else {
                Value::Null
            };
            result.push(ReportRow::List(vec![
                get("name"),
                get("priority"),
                get("date"),
                get("description"),
                get("owner"),
                get("assigned_by"),
                reference,
            ]));
        }
        Ok(ReportOutput {
            columns: columns(&tr),
            result,
            ..ReportOutput::default()
        })
    })
}

fn priority(v: Option<&Value>) -> u8 {
    match v.and_then(Value::as_str) {
        Some("High") => 3,
        Some("Medium") => 2,
        Some("Low") => 1,
        _ => 0,
    }
}

fn columns(tr: &Translator) -> Vec<ReportColumn> {
    let spec = |label: &str, rest: &str| ReportColumn::Spec(format!("{}{rest}", tr.tr(label)));
    let user = |label: &str, fieldname: &str| {
        ReportColumn::Dict(IndexMap::from([
            ("label".into(), json!(tr.tr(label))),
            ("fieldname".into(), json!(fieldname)),
            ("fieldtype".into(), json!("Link")),
            ("options".into(), json!("User")),
            ("ignore_user_permissions".into(), json!(1)),
            ("width".into(), json!(120)),
        ]))
    };
    vec![
        spec("ID", ":Link/ToDo:90"),
        spec("Priority", "::60"),
        spec("Date", ":Date"),
        spec("Description", "::150"),
        user("Assigned To/Owner", "owner"),
        user("Assigned By", "assigned_by"),
        spec("Reference", "::200"),
    ]
}
