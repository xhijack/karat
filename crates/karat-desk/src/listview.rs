//! `frappe/desk/listview.py` (FR-DESK-3/4): `get_list_settings`, `set_list_settings` (W6, List View Settings
//! `Plain`), `get_group_by_count` (W5, group-by counts of the list sidebar, including `assigned_to`). Also the tag
//! statistics of the list sidebar, `frappe/desk/reportview.py:get_sidebar_stats`/`get_stats`/`scrub_user_tags`
//! (W5).

use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::dbutil::{OneValue, ValuesOpts};
use karat_db::query::{Access, GetQuery, QueryOutput, py};
use karat_doc::DocState;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json, json};

/// `get_list_settings(doctype: str)`: `frappe.get_cached_doc("List View Settings", doctype)`; not there ->
/// `frappe.clear_messages()` and `None` (response `{}` without `message`).
fn get_list_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        // The fast path of `Document.load_from_db`: `SELECT * FROM <table> WHERE name = %s`.
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT * FROM `tabList View Settings` WHERE `name` = ?",
            &[Value::from(doctype.as_str())],
        )
        .await?;
        let Some(row) = rows.into_iter().next() else {
            // `frappe.throw(DoesNotExistError)`, then `except: frappe.clear_messages()`.
            ctx.clear_messages();
            return Ok(None);
        };
        // `__json__` = `Document.as_dict(no_nulls=True)` (the general serializer of karat-doc).
        let metas = karat_doc::Metas::load(ctx, "List View Settings").await?;
        let mut doc = Document::new(metas.parent.name.clone());
        doc.fields = row;
        let d = karat_doc::as_dict(&doc, &metas, karat_doc::AsDict { no_nulls: true })?;
        Ok(Some(Json::Object(d)))
    })
}

/// `@frappe.whitelist() def set_list_settings(doctype: str, values: str | dict[str, Any])`:
/// `frappe.get_doc("List View Settings", doctype)`, or a new document named `doctype` (`frappe.clear_messages()`),
/// then `doc.update(frappe.parse_json(values))` and `doc.save()` (the normal `create`/`write` permission of List
/// View Settings).
fn set_list_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let mut st =
            match karat_doc::load::get_doc(ctx, LIST_VIEW_SETTINGS, &doctype, false).await? {
                Some(loaded) => DocState::from_loaded(loaded.doc, loaded.metas),
                None => {
                    let mut st = DocState::new_doc(ctx, LIST_VIEW_SETTINGS).await?;
                    st.doc.set("name", Value::from(doctype.as_str()));
                    ctx.clear_messages();
                    st
                }
            };
        let values = karat_core::json::parse_json(args.get("values").unwrap_or(&Json::Null))?;
        let Json::Object(m) = values else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!(
                    "'{}' object has no attribute 'items'",
                    py::type_name(&values)
                ),
            ));
        };
        let values = m
            .iter()
            .map(|(k, v)| (k.clone(), karat_doc::pyval::from_json(v)))
            .collect();
        karat_doc::child::update_values(&mut st.doc, &st.metas, values)?;
        karat_doc::lifecycle::save(ctx, &mut st).await?;
        Ok(None)
    })
}

/// The list settings DocType.
const LIST_VIEW_SETTINGS: &str = "List View Settings";

/// `frappe.parse_json(current_filters)`.
fn parse_filters(v: Option<&Json>) -> FrappeResult<Json> {
    karat_core::json::parse_json(v.unwrap_or(&Json::Null))
}

/// The `field == "assigned_to"` branch: ToDos (not Cancelled) whose `allocated_to` is a System User and whose
/// `reference_name` is in the subquery `frappe.qb.get_query(doctype, filters, fields=["name"],
/// ignore_permissions=False)`, group by `allocated_to`, `count desc`, 50 rows. ToDo itself gets no permission
/// check.
async fn assigned_to_counts(ctx: &mut Ctx, doctype: &str, filters: &Json) -> FrappeResult<Json> {
    let fields = json!(["name"]);
    let mut q = GetQuery::new(doctype, &fields);
    q.filters = Some(filters).filter(|f| !f.is_null());
    q.access = Access::Perm;
    let sub = {
        let mut env = PermEnv::new(ctx, None);
        karat_db::query::get_query(&q, &mut env).await?
    };
    sub.check_columns()?;
    let (sub_sql, mut params) = sub.sql()?;
    // D-6: only SQL made by the query engine (client values are bound as parameters), not client text.
    let sql = format!(
        "SELECT `tabToDo`.`allocated_to` `name`,COUNT(*) `count` FROM `tabToDo`,`tabUser` \
         WHERE `tabToDo`.`status`<>? AND `tabToDo`.`allocated_to`=`tabUser`.`name` AND `tabUser`.`user_type`=? \
         AND `tabToDo`.`reference_name` IN ({sub_sql}) GROUP BY `tabToDo`.`allocated_to` ORDER BY `count` DESC LIMIT 50"
    );
    let mut all = vec![Value::from("Cancelled"), Value::from("System User")];
    all.append(&mut params);
    let rows = karat_db::sql(&mut ctx.db, &sql, &all).await?;
    Ok(Json::Array(
        rows.into_iter()
            .map(|r| {
                Json::Object(
                    r.into_iter()
                        .map(|(k, v)| (k, v.to_json()))
                        .collect::<Map<String, Json>>(),
                )
            })
            .collect(),
    ))
}

/// `@frappe.whitelist() def get_group_by_count(doctype: str, current_filters: str, field: str) -> list[dict]`.
fn get_group_by_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let field = args.str("field").unwrap_or_default().to_owned();
        let filters = parse_filters(args.get("current_filters"))?;
        if field == "assigned_to" {
            return Ok(Some(assigned_to_counts(ctx, &doctype, &filters).await?));
        }
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.get_field(&field).is_none()
            && !karat_core::model::DEFAULT_FIELDS.contains(&field.as_str())
        {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "Field does not belong to doctype",
            ));
        }
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), filters);
        kwargs.insert("group_by".into(), Json::String(field.clone()));
        kwargs.insert(
            "fields".into(),
            json!([{"COUNT": "*", "as": "count"}, format!("{field} as name")]),
        );
        kwargs.insert("order_by".into(), json!("count desc"));
        kwargs.insert("limit".into(), json!(1000));
        let out = crate::client::frappe_get_list(ctx, &doctype, kwargs).await?;
        let QueryOutput::Dicts(rows) = out else {
            return Ok(Some(out.to_json()));
        };
        let mut data: Vec<karat_db::Row> = rows;
        if field == "owner" {
            // `if owner_idx:` (index 0 is not moved).
            let user = ctx.user.clone();
            let owner_idx = data
                .iter()
                .position(|r| matches!(r.get("name"), Some(Value::Str(s)) if *s == user));
            match owner_idx {
                Some(i) if i > 0 => {
                    let own = data.remove(i);
                    data.truncate(49);
                    data.insert(0, own);
                }
                _ => data.truncate(50),
            }
        } else {
            data.truncate(50);
        }
        // Titles of Links to a DocType with `show_title_field_in_link` (`frappe.get_value`).
        let link = meta
            .get_field(&field)
            .filter(|df| df.fieldtype() == "Link")
            .and_then(|df| df.options().map(str::to_owned));
        if let Some(options) = link {
            let link_meta = karat_meta::get_meta(ctx, &options).await?;
            if link_meta.truthy("show_title_field_in_link") {
                let title_field = Json::String(link_meta.title_field());
                for row in &mut data {
                    let name = row.get("name").map_or(Json::Null, Value::to_json);
                    let filters = (!name.is_null()).then_some(&name);
                    let mut log = Vec::new();
                    let got = karat_db::query::dbutil::get_value(
                        &mut CtxEnv::new(ctx),
                        &options,
                        filters,
                        &title_field,
                        &ValuesOpts::default(),
                        &mut log,
                    )
                    .await;
                    ctx.debug_log.extend(log);
                    let title = match got? {
                        Some(OneValue::Scalar(v)) => v,
                        _ => Value::Null,
                    };
                    row.insert("title".into(), title);
                }
            }
        }
        Ok(Some(QueryOutput::Dicts(data).to_json()))
    })
}

/// The stdlib `json.loads(s)` on an argument value: anything but str -> `TypeError: the JSON object must be str,
/// bytes or bytearray, not <type>`.
fn py_json_loads(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::String(s) => karat_meta::user_settings::json_loads_stdlib(s),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "the JSON object must be str, bytes or bytearray, not {}",
                py::type_name(other)
            ),
        )),
    }
}

/// What Python iterates over for a JSON value (`for x in v` / `[*v]`): list -> elements, dict -> keys, str ->
/// characters; anything else `None`.
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(m) => Some(m.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// `[*filters, extra]`: `TypeError: Value after * must be an iterable, not <type>` for a value that is not
/// iterable.
fn star_filters(filters: &Json, extra: Json) -> FrappeResult<Json> {
    let Some(mut items) = py_iter(filters) else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "Value after * must be an iterable, not {}",
                py::type_name(filters)
            ),
        ));
    };
    items.push(extra);
    Ok(Json::Array(items))
}

/// `except frappe.db.SQLError` (`pymysql.ProgrammingError`) and `except frappe.db.InternalError` in `get_stats`.
fn is_sql_error(e: &FrappeError) -> bool {
    matches!(e.exc, ExcType::ProgrammingError | ExcType::InternalError)
}

/// `scrub_user_tags(tagcount)`: `dict(tagcount)` (duplicate keys: last value, first position), then each tag from
/// `t.split(",")` (empty tags are skipped) is summed in order of first appearance.
fn scrub_user_tags(tagcount: &[Vec<Value>]) -> Vec<(String, i64)> {
    let mut tagdict: Vec<(String, i64)> = Vec::new();
    for row in tagcount {
        let (Some(t), Some(n)) = (row.first(), row.get(1)) else {
            continue;
        };
        let n = match n {
            Value::Int(i) => *i,
            _ => 0,
        };
        let t = match t {
            Value::Str(s) => s.to_string(),
            // `if not t: continue` (None); the `_user_tags` column is always text.
            _ => continue,
        };
        match tagdict.iter_mut().find(|(k, _)| *k == t) {
            Some(slot) => slot.1 = n,
            None => tagdict.push((t, n)),
        }
    }
    let mut rdict: Vec<(String, i64)> = Vec::new();
    for (t, n) in &tagdict {
        for tag in t.split(',').filter(|s| !s.is_empty()) {
            match rdict.iter_mut().find(|(k, _)| k == tag) {
                Some(slot) => slot.1 += n,
                None => rdict.push((tag.to_owned(), *n)),
            }
        }
    }
    rdict
}

/// One column of `get_stats` inside the `try`: the group-by count (`as_list`, `distinct=1`), then for `_user_tags`
/// `scrub_user_tags` and the row `[_("No Tags"), n]`. A `None` result = `except SQLError/InternalError: pass`
/// before `results[column]` is set.
async fn stats_column(
    ctx: &mut Ctx,
    doctype: &str,
    column: &str,
    filters: &Json,
    results: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let mut kwargs = Map::new();
    kwargs.insert("fields".into(), json!([column, {"COUNT": "*"}]));
    kwargs.insert(
        "filters".into(),
        star_filters(filters, json!([column, "!=", ""]))?,
    );
    kwargs.insert("group_by".into(), Json::String(column.to_owned()));
    kwargs.insert("as_list".into(), Json::Bool(true));
    kwargs.insert("distinct".into(), json!(1));
    let tag_count = match crate::client::frappe_get_list(ctx, doctype, kwargs).await {
        Ok(out) => out,
        Err(e) if is_sql_error(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    if column != "_user_tags" {
        results.insert(column.to_owned(), tag_count.to_json());
        return Ok(());
    }
    let rows = match &tag_count {
        QueryOutput::Lists(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let mut scrubbed: Vec<Json> = scrub_user_tags(&rows)
        .into_iter()
        .map(|(t, n)| json!([t, n]))
        .collect();
    results.insert(column.to_owned(), Json::Array(scrubbed.clone()));
    let mut kwargs = Map::new();
    kwargs.insert(
        "fields".into(),
        json!([column, {"COUNT": "1", "as": "count"}]),
    );
    kwargs.insert(
        "filters".into(),
        star_filters(filters, json!([column, "in", ["", ","]]))?,
    );
    kwargs.insert("group_by".into(), Json::String(column.to_owned()));
    kwargs.insert("order_by".into(), Json::String(column.to_owned()));
    let no_tag = match crate::client::frappe_get_list(ctx, doctype, kwargs).await {
        Ok(out) => out,
        Err(e) if is_sql_error(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    // `no_tag_count[0].get("count", 0) if no_tag_count else 0`.
    let n = match &no_tag {
        QueryOutput::Dicts(rows) => rows.first().map_or(json!(0), |r| {
            r.get("count").map_or(json!(0), Value::to_json)
        }),
        _ => json!(0),
    };
    let label = crate::search::translate::Translator::load(ctx, "reportview.get_stats")
        .await?
        .tr("No Tags");
    scrubbed.push(json!([label, n]));
    results.insert(column.to_owned(), Json::Array(scrubbed));
    Ok(())
}

/// The body of `get_stats(stats, doctype, filters)` (`frappe/desk/reportview.py` 880-935).
async fn stats_of(
    ctx: &mut Ctx,
    stats: &Json,
    doctype: &str,
    filters: &Json,
) -> FrappeResult<Map<String, Json>> {
    let filters = if filters.is_null() {
        Json::Array(Vec::new())
    } else {
        filters.clone()
    };
    let columns = py_json_loads(stats)?;
    let filters = if py::truthy(&filters) {
        py_json_loads(&filters)?
    } else {
        filters
    };
    // `frappe.db.get_table_columns(doctype)`; `TableMissingError`/`InternalError` -> `[]`.
    let db_columns = karat_meta::schema::table_columns(ctx, doctype).await?;
    let Some(columns) = py_iter(&columns) else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py::type_name(&columns)),
        ));
    };
    let mut results = Map::new();
    for column in columns {
        let Json::String(column) = column else {
            continue;
        };
        if !db_columns.contains(&column) {
            continue;
        }
        stats_column(ctx, doctype, &column, &filters, &mut results).await?;
    }
    Ok(results)
}

/// `@frappe.whitelist() @frappe.read_only() def get_stats(stats: str, doctype: str, filters: str | None = None)`.
fn get_stats<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let stats = args.get("stats").unwrap_or(&null).clone();
        let filters = args.get("filters").unwrap_or(&null).clone();
        let out = stats_of(ctx, &stats, &doctype, &filters).await?;
        Ok(Some(Json::Object(out)))
    })
}

/// `@frappe.whitelist() @frappe.read_only() def get_sidebar_stats(stats: str | list[str], doctype: str, filters:
/// str | list | dict[str, Any] | None = None)`: `is_virtual_doctype` (`frappe.get_meta`, missing DocType -> 404),
/// then `{"stats": get_stats(stats, doctype, filters)}`.
fn get_sidebar_stats<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let null = Json::Null;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let stats = args.get("stats").unwrap_or(&null).clone();
        let filters = match args.get("filters") {
            None | Some(Json::Null) => Json::Array(Vec::new()),
            Some(f) => f.clone(),
        };
        // `controller.get_stats()` of a virtual DocType: `{}`.
        let data = match crate::reportview::virtual_list(ctx, &doctype).await? {
            Some(_) => Map::new(),
            None => stats_of(ctx, &stats, &doctype, &filters).await?,
        };
        Ok(Some(json!({ "stats": data })))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.listview.get_list_settings", get_list_settings)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.listview.set_list_settings", set_list_settings).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("values", ParamType::Union(&[Atom::Str, Atom::DictStrAny])),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.listview.get_group_by_count",
            get_group_by_count,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("current_filters", ParamType::Str),
            Param::required("field", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.reportview.get_sidebar_stats",
            get_sidebar_stats,
        )
        .params(&[
            Param::required(
                "stats",
                ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]),
            ),
            Param::required("doctype", ParamType::Str),
            Param::with_default(
                "filters",
                ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny, Atom::None]),
            ),
        ]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.reportview.get_stats", get_stats).params(&[
            Param::required("stats", ParamType::Str),
            Param::required("doctype", ParamType::Str),
            Param::with_default("filters", ParamType::Union(&[Atom::Str, Atom::None])),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(t: Option<&str>, n: i64) -> Vec<Value> {
        vec![t.map_or(Value::Null, Value::from), Value::Int(n)]
    }

    #[test]
    fn scrub_user_tags_sums_per_tag_in_first_seen_order() {
        let rows = vec![
            row(Some("a,b"), 1),
            row(Some("a"), 2),
            row(None, 7),
            row(Some(""), 3),
            row(Some(",c,,b"), 4),
        ];
        assert_eq!(
            scrub_user_tags(&rows),
            vec![("a".into(), 3), ("b".into(), 5), ("c".into(), 4)]
        );
        // `dict(tagcount)`: a duplicate key takes the last value.
        let rows = vec![row(Some("x"), 1), row(Some("x"), 9)];
        assert_eq!(scrub_user_tags(&rows), vec![("x".into(), 9)]);
    }

    #[test]
    fn python_iteration_and_star() {
        assert_eq!(
            py_iter(&json!({"a": 1, "b": 2})),
            Some(vec![json!("a"), json!("b")])
        );
        assert_eq!(py_iter(&json!("ab")), Some(vec![json!("a"), json!("b")]));
        assert_eq!(py_iter(&json!(5)), None);
        assert_eq!(
            star_filters(&json!([1]), json!(2)).ok(),
            Some(json!([1, 2]))
        );
        let e = star_filters(&Json::Null, json!(2)).err().map(|e| e.message);
        assert_eq!(
            e.as_deref(),
            Some("Value after * must be an iterable, not NoneType")
        );
        let e = py_json_loads(&json!(["x"])).err().map(|e| e.message);
        assert_eq!(
            e.as_deref(),
            Some("the JSON object must be str, bytes or bytearray, not list")
        );
        assert_eq!(py_json_loads(&json!("[1]")).ok(), Some(json!([1])));
        assert!(is_sql_error(&FrappeError::new(
            ExcType::ProgrammingError,
            "x"
        )));
        assert!(!is_sql_error(&FrappeError::new(
            ExcType::OperationalError,
            "x"
        )));
    }
}
