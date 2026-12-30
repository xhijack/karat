use karat::{Args, Ctx, ExcType, FrappeResult, Json, JsonMap, Value, json};

/// `/api/method/app_min.api.summarize`.
#[karat::whitelist]
pub async fn summarize(ctx: &mut Ctx, title: String, times: Option<i64>) -> FrappeResult<Json> {
    Ok(json!({ "title": title, "times": times.unwrap_or(1), "user": ctx.user }))
}

/// `query` of a Link field: six positional arguments (`frappe/desk/search.py:search_widget` 203-214). The result is
/// rows of `[name, description]`; two `txt` values fail.
#[karat::whitelist]
pub async fn search(
    ctx: &mut Ctx,
    doctype: String,
    txt: String,
    searchfield: String,
    start: i64,
    page_len: i64,
    filters: Json,
) -> FrappeResult<Json> {
    let _ = (searchfield, page_len, filters);
    let failure = match txt.as_str() {
        "forbidden" => Some(ExcType::PermissionError),
        "broken" => Some(ExcType::ValidationError),
        _ => None,
    };
    if let Some(exc) = failure {
        return Err(ctx.throw(exc, "app_min search failed"));
    }
    Ok(json!([[format!("{txt}-{}", start + 1), doctype]]))
}

/// `karat execute app_min.api.greeting --kwargs "{'person': 'Ani'}"`; not an HTTP method.
pub async fn greeting(ctx: &mut Ctx, args: Args) -> FrappeResult<Option<Json>> {
    match args.get("person") {
        Some(item_name) => Ok(Some(json!({ "person": item_name, "user": ctx.user }))),
        None => Err(ctx.throw(ExcType::ValidationError, "person is required")),
    }
}

/// `karat execute app_min.api.record --kwargs "{'title': 'x', 'failed': 0}"`: writes through a document and through
/// SQL, then fails when asked to. The result is the number of rows written by that SQL, the number of documents with
/// that title before the function ends, and the arguments received.
pub async fn record(ctx: &mut Ctx, args: Args) -> FrappeResult<Option<Json>> {
    let title = args.get("title").and_then(Json::as_str).unwrap_or_default();
    let doc = karat::insert_doc(ctx, titled("KT Simple", title)).await?;
    let name = doc.doc.get("name").cloned().unwrap_or(Value::Null);
    let written = karat::db::execute(
        ctx,
        "UPDATE `tabKT Simple` SET `status` = 'Closed' WHERE `name` = ?",
        &[name],
    )
    .await?;
    let rows = karat::db::sql(
        ctx,
        "SELECT `name` FROM `tabKT Simple` WHERE `title` = ?",
        &[Value::from(title)],
    )
    .await?;
    if args.get("failed").is_some_and(|v| *v == json!(1)) {
        return Err(ctx.throw(ExcType::ValidationError, "app_min record failed"));
    }
    Ok(Some(json!([written, rows.len(), args.0])))
}

const WRITE_SQL: &str =
    "UPDATE `tabKT Simple` SET `status` = 'Closed' WHERE `title` = 'app_min: record'";

/// `karat execute app_min.api.ddl --kwargs "{'through': 'sql_ddl'}"`: a write, DDL through the function named by
/// `through`, another write, and then it always fails. `write` and `duplicate` send an ordinary write through
/// `sql_ddl`, alone or after DDL.
pub async fn ddl(ctx: &mut Ctx, args: Args) -> FrappeResult<Option<Json>> {
    let query = "CREATE TABLE `app_min_ddl` (`a` int)";
    let before = titled("KT Simple", "app_min: before ddl");
    karat::insert_doc(ctx, before).await?;
    match args.get("through").and_then(Json::as_str) {
        Some("sql") => {
            karat::db::sql(ctx, query, &[]).await?;
        }
        Some("execute") => {
            karat::db::execute(ctx, query, &[]).await?;
        }
        Some("write") => karat::db::sql_ddl(ctx, WRITE_SQL).await?,
        Some("duplicate") => karat::db::sql_ddl(ctx, &format!("{query}; {WRITE_SQL}")).await?,
        _ => karat::db::sql_ddl(ctx, query).await?,
    }
    let after = titled("KT Simple", "app_min: after ddl");
    karat::insert_doc(ctx, after).await?;
    Err(ctx.throw(ExcType::ValidationError, "app_min ddl failed"))
}

/// Insert a KT Read Only, which KT User may only read; `forced` = without checking permissions. The result is the
/// document name.
#[karat::whitelist]
pub async fn create(ctx: &mut Ctx, title: String, forced: Option<i64>) -> FrappeResult<Json> {
    let values = titled("KT Read Only", &title);
    let doc = if forced.is_some_and(|v| v != 0) {
        karat::insert_doc_ignore_permissions(ctx, values).await?
    } else {
        karat::insert_doc(ctx, values).await?
    };
    Ok(json!(doc.doc.name()))
}

/// Fails when the user does not have the permission `ptype` on one KT Read Only.
#[karat::whitelist]
pub async fn check(ctx: &mut Ctx, name: String, ptype: String) -> FrappeResult<Json> {
    karat::check_permission(ctx, "KT Read Only", &name, &ptype).await?;
    Ok(json!("allowed"))
}

fn titled(doctype: &str, title: &str) -> JsonMap {
    let mut values = JsonMap::new();
    values.insert("doctype".into(), json!(doctype));
    values.insert("title".into(), json!(title));
    values
}
