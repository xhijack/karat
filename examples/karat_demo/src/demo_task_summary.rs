//! Script Report `Demo Task Summary`: one row per project with its number of tasks and their hours. Desk adds the total
//! row (`add_total_row`).

use karat::{
    Ctx, ExcType, FrappeError, FrappeResult, IndexMap, Json, ReportColumn, ReportOutput, ReportRow,
    Value, cint, db, flt, json,
};

pub async fn execute(ctx: &mut Ctx, filters: IndexMap<String, Json>) -> FrappeResult<ReportOutput> {
    let project = project_filter(filters.get("project"))?;
    let query = "SELECT p.`name` AS `project`, p.`status`, COUNT(t.`name`) AS `tasks`, \
                 SUM(t.`docstatus` = 1) AS `approved`, SUM(t.`total_hours`) AS `hours` \
                 FROM `tabDemo Project` p LEFT JOIN `tabDemo Task` t ON t.`project` = p.`name` AND t.`docstatus` < 2 \
                 WHERE ? = '' OR p.`name` = ? GROUP BY p.`name` ORDER BY p.`name`";
    let mut result = Vec::new();
    for mut row in db::sql(ctx, query, &[project.clone(), project]).await? {
        // MariaDB returns `SUM` as a decimal, and NULL for a project without tasks.
        for key in ["tasks", "approved"] {
            let n = row.get(key).map_or(0, cint);
            row.insert(key.to_owned(), Value::Int(n));
        }
        let hours = row.get("hours").map_or(0.0, flt);
        row.insert("hours".to_owned(), Value::Float(hours));
        result.push(ReportRow::Dict(row));
    }
    Ok(ReportOutput {
        columns: columns(),
        result,
        ..ReportOutput::default()
    })
}

/// The filter `project` as an SQL parameter. Filters come from the client as JSON, so the type can be anything. As with
/// `filters.get("project") or ""` in Python, an empty value means all projects, and a number is still sent as a number.
/// `true`, and non-empty lists and dicts, are rejected here; Frappe passes them on to SQL.
fn project_filter(value: Option<&Json>) -> FrappeResult<Value> {
    let kind = match value.unwrap_or(&Json::Null) {
        Json::String(name) => return Ok(name.as_str().into()),
        // 0 and 0.0 also mean all projects: MariaDB treats them as equal to ''.
        Json::Number(n) => {
            let float = || Value::Float(n.as_f64().unwrap_or_default());
            return Ok(n.as_i64().map_or_else(float, Value::Int));
        }
        Json::Null | Json::Bool(false) => return Ok("".into()),
        Json::Array(list) if list.is_empty() => return Ok("".into()),
        Json::Object(dict) if dict.is_empty() => return Ok("".into()),
        Json::Bool(_) => "bool",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    };
    Err(FrappeError::throw(
        ExcType::ValidationError,
        format!("Filter Project must be a text or a number, not {kind}"),
    ))
}

fn columns() -> Vec<ReportColumn> {
    let column = |fieldname: &str, label: &str, fieldtype: &str, width: i64| {
        IndexMap::from([
            ("fieldname".to_owned(), json!(fieldname)),
            ("label".to_owned(), json!(label)),
            ("fieldtype".to_owned(), json!(fieldtype)),
            ("width".to_owned(), json!(width)),
        ])
    };
    let mut project = column("project", "Project", "Link", 200);
    project.insert("options".to_owned(), json!("Demo Project"));
    [
        project,
        column("status", "Status", "Data", 100),
        column("tasks", "Tasks", "Int", 100),
        column("approved", "Approved", "Int", 100),
        column("hours", "Hours", "Float", 120),
    ]
    .map(ReportColumn::Dict)
    .into()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn filter_project() {
        let filter = |v: Json| project_filter(Some(&v));
        assert_eq!(project_filter(None).unwrap(), Value::from(""));
        for empty in [json!(null), json!(""), json!(false), json!([]), json!({})] {
            assert_eq!(filter(empty).unwrap(), Value::from(""));
        }
        assert_eq!(filter(json!("Seed")).unwrap(), Value::from("Seed"));
        assert_eq!(filter(json!(2026)).unwrap(), Value::Int(2026));
        assert_eq!(filter(json!(2026.5)).unwrap(), Value::Float(2026.5));
        for (value, kind) in [
            (json!(true), "bool"),
            (json!(["Seed"]), "list"),
            (json!({"a": 1}), "dict"),
        ] {
            let err = filter(value).unwrap_err();
            assert_eq!(err.exc, ExcType::ValidationError);
            assert!(err.message.ends_with(kind), "{}", err.message);
        }
    }
}
