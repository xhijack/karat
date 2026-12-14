//! `frappe.desk.notifications.get_open_count` (`frappe/desk/notifications.py` 241-438; M5-D1 c, plan S7, gaps G2,
//! U5 K11): jumlah dokumen tertaut untuk dashboard form (form User, Scheduled Job Type, Error Log, ToDo).
//!
//! - Izin hanya `frappe.get_lazy_doc(doctype, name, check_permission=True)` atas dokumen induk; hitungan tautan
//!   eksternal memakai `frappe.get_all` **tanpa** cek izin (`get_doc_count`: `limit` 100, `distinct`,
//!   `ignore_ifnull`, tanpa `order_by`), sehingga user melihat jumlah dokumen yang tidak boleh dibacanya (U5 K11:
//!   ditiru, metadata jumlah; kandidat GHSA). `get_list` berizin hanya di `get_external_links_in_child_tables`.
//! - Nama bukan str pada DocType ber-`name` teks (DEV-46, review pembuka R0A-3): dokumen dianggap tidak ada tanpa
//!   query ([`karat_doc::naming::name_comparable`]), bukan dokumen pertama yang cocok secara numerik.
//! - `@frappe.read_only()` tanpa replika: no-op. `frappe.db.execution_timeout(1)`: `max_statement_time` sesi 1 detik
//!   selama hitungan lalu dipulihkan; timeout satu hitungan -> `"?"`, timeout pernyataan di luar hitungan (muat
//!   dokumen, izin, meta) -> `{"count": []}` ([`is_statement_timeout`]).

use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, QueryError, QueryOutput};
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

/// `get_doc_count`/`get_external_links_in_child_tables`: `limit=100`.
const COUNT_LIMIT: i64 = 100;

/// `get_filters_for(doctype)` ([`karat_doc::doc_events::notification_filters_for`]).
async fn get_filters_for(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<Map<String, Json>>> {
    karat_doc::doc_events::notification_filters_for(ctx, doctype).await
}

/// `name: str | int` (pydantic) sebagai nilai query.
fn name_value(name: &Json) -> Value {
    match name {
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) => n.as_i64().map_or(Value::Json(name.clone()), Value::Int),
        other => Value::Json(other.clone()),
    }
}

/// `@frappe.whitelist() @frappe.read_only() def get_open_count(doctype: str, name: str | int, items: str |
/// list[str] | None = None)`.
fn get_open_count<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let items = args.get("items").cloned().filter(|v| !v.is_null());
        // `with frappe.db.execution_timeout(1)`.
        let previous = session_timeout(ctx).await?;
        karat_db::execute(&mut ctx.db, "SET SESSION max_statement_time = 1", &[]).await?;
        let res = linked_document_counts(ctx, &doctype, &name, items).await;
        karat_db::execute(
            &mut ctx.db,
            "SET SESSION max_statement_time = ?",
            &[previous],
        )
        .await?;
        timeout_as_empty_count(res).map(Some)
    })
}

/// `except Exception as e: if frappe.db.is_statement_timeout(e): return {"count": []}; raise`
/// (`desk/notifications.py:get_open_count`): timeout pernyataan di mana pun di dalam `_get_linked_document_counts`
/// (muat dokumen, izin, meta, hitungan internal) menjadi `{"count": []}`; galat lain diteruskan.
fn timeout_as_empty_count(res: FrappeResult<Json>) -> FrappeResult<Json> {
    match res {
        Err(e) if is_statement_timeout(&e) => {
            tracing::warn!(error = %e.message, "get_open_count: timeout pernyataan, count kosong");
            Ok(json!({"count": []}))
        }
        other => other,
    }
}

/// `frappe.db.is_statement_timeout(e)` (`database/mariadb/database.py:is_statement_timeout`, `e.args[0] == 1969`)
/// atas galat yang sudah menjadi [`FrappeError`]: error server MariaDB 1969 (`ER_STATEMENT_TIMEOUT`) dipetakan
/// [`FrappeError::from_db_error`]/[`FrappeError::mysqldb`] ke `OperationalError` berpesan `(1969, '...')` (seperti
/// `str(MySQLdb.OperationalError)`), sedangkan exception Frappe dengan teks yang sama (`args[0]` str) bukan timeout.
fn is_statement_timeout(e: &FrappeError) -> bool {
    e.exc == ExcType::OperationalError && e.message.starts_with("(1969, ")
}

/// `frappe.db.get_execution_timeout()`: `select @@session.max_statement_time`.
async fn session_timeout(ctx: &mut Ctx) -> FrappeResult<Value> {
    let rows = karat_db::sql(&mut ctx.db, "SELECT @@session.max_statement_time AS t", &[]).await?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.get("t").cloned())
        .unwrap_or(Value::Int(0)))
}

/// `_get_linked_document_counts(doctype, name, items)`.
async fn linked_document_counts(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
    items: Option<Json>,
) -> FrappeResult<Json> {
    // `frappe.get_lazy_doc(doctype, name, check_permission=True)`; DEV-46 sebelum query.
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !karat_doc::naming::name_comparable(&meta, &name_value(name)) {
        tracing::warn!(
            doctype,
            ?name,
            "get_open_count: nama bukan str pada DocType ber-name teks (DEV-46)"
        );
        return Err(crate::rest::not_found(doctype, name));
    }
    let doc = crate::rest::get_lazy_doc(ctx, doctype, name).await?;
    karat_perm::check_permission(ctx, &doc, "read").await?;
    // `meta.get_dashboard_data()` (aset `__dashboard` form meta: modul `<dt>_dashboard.py`, `links`, hook
    // `override_doctype_dashboards`).
    let form = karat_meta::get_form_meta(ctx, doctype).await?;
    let links = match form.asset("__dashboard") {
        Some(karat_meta::Asset::Json(Json::Object(m))) => m.clone(),
        _ => Map::new(),
    };
    let items: Vec<Json> = match items {
        None => links
            .get("transactions")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .flat_map(|g| {
                g.get("items")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default()
            })
            .collect(),
        Some(Json::Array(a)) => a,
        // `if not isinstance(items, list): items = json.loads(items)`.
        Some(Json::String(s)) => match karat_core::json::orjson_loads(&s) {
            Ok(v) => py_iter(v)?,
            Err(m) => return Err(FrappeError::new(ExcType::JSONDecodeError, m)),
        },
        Some(other) => py_iter(other)?,
    };
    let empty = Map::new();
    let internal = links
        .get("internal_links")
        .and_then(Json::as_object)
        .unwrap_or(&empty);
    let internal_external = links
        .get("internal_and_external_links")
        .and_then(Json::as_object)
        .unwrap_or(&empty);
    let mut external_found = Vec::new();
    let mut internal_found = Vec::new();
    for d in unique(&items)? {
        // Item bukan str dipakai sebagai nama DocType lewat `str()` (`frappe.get_meta(d)` gagal untuk nama yang tidak
        // ada, seperti upstream).
        let d = d.as_str().map_or_else(|| py_str(&d), str::to_owned);
        let d = d.as_str();
        let internal_link = internal
            .get(d)
            .filter(|v| karat_core::pystr::truthy(v))
            .or_else(|| {
                internal_external
                    .get(d)
                    .filter(|v| karat_core::pystr::truthy(v))
            });
        if let Some(link) = internal_link {
            let data = get_internal_links(ctx, &doc, link, d).await?;
            if data.get("count").and_then(Json::as_i64).unwrap_or(0) > 0 {
                internal_found.push(Json::Object(data));
            } else if has_external_link_field(ctx, d, &links).await? {
                for fieldname in external_link_fieldnames(d, &links) {
                    external_found.push(get_external_links(ctx, d, name, &links, fieldname).await?);
                }
            } else {
                external_found.push(json!({"doctype": d, "open_count": 0, "count": 0}));
            }
        } else {
            for fieldname in external_link_fieldnames(d, &links) {
                external_found.push(get_external_links(ctx, d, name, &links, fieldname).await?);
            }
        }
    }
    let mut out = Map::new();
    let mut count = Map::new();
    count.insert("external_links_found".into(), Json::Array(external_found));
    count.insert("internal_links_found".into(), Json::Array(internal_found));
    out.insert("count".into(), Json::Object(count));
    if !meta.custom() {
        // `module = frappe.get_meta_module(doctype); hasattr(module, "get_timeline_data")`.
        karat_doc::controller::check_module_function(doctype, "get_timeline_data")?;
    }
    Ok(Json::Object(out))
}

/// `for d in items` untuk nilai hasil `json.loads`: list apa adanya, dict -> key, str -> karakter, selain itu
/// `TypeError` tidak iterable.
fn py_iter(v: Json) -> FrappeResult<Vec<Json>> {
    Ok(match v {
        Json::Array(a) => a,
        Json::Object(m) => m.into_iter().map(|(k, _)| Json::String(k)).collect(),
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{}' object is not iterable",
                    karat_doc::pyval::py_type_name(&Value::Json(other))
                ),
            ));
        }
    })
}

/// `str(x)` Python untuk item skalar.
fn py_str(v: &Json) -> String {
    match v {
        Json::Null => "None".to_owned(),
        Json::Bool(true) => "True".to_owned(),
        Json::Bool(false) => "False".to_owned(),
        Json::Number(n) => n
            .as_f64()
            .filter(|_| n.is_f64())
            .map_or_else(|| n.to_string(), karat_core::json::py_float_repr),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `frappe.utils.unique(seq)` (`dict.fromkeys(seq)`): urutan pertama, tanpa duplikat; list/dict tidak hashable.
fn unique(items: &[Json]) -> FrappeResult<Vec<Json>> {
    let mut out: Vec<Json> = Vec::with_capacity(items.len());
    for i in items {
        if let Json::Array(_) | Json::Object(_) = i {
            let t = if i.is_array() { "list" } else { "dict" };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("unhashable type: '{t}'"),
            ));
        }
        if !out.contains(i) {
            out.push(i.clone());
        }
    }
    Ok(out)
}

/// `get_internal_links(doc, link, link_doctype)`: nilai field induk (`link` str) atau field baris child
/// (`[table_fieldname, link_fieldname]`; dokumen lazy memuat child saat diakses = muat penuh).
async fn get_internal_links(
    ctx: &mut Ctx,
    doc: &karat_core::Document,
    link: &Json,
    link_doctype: &str,
) -> FrappeResult<Map<String, Json>> {
    let mut names: Vec<Json> = Vec::new();
    let mut push = |v: Json| {
        if karat_core::pystr::truthy(&v) && !names.contains(&v) {
            names.push(v);
        }
    };
    match link {
        Json::String(field) => push(doc.get(field).map_or(Json::Null, Value::to_json)),
        Json::Array(pair) if pair.len() == 2 => {
            let (Some(table), Some(field)) = (pair[0].as_str(), pair[1].as_str()) else {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "attribute name must be string",
                ));
            };
            let name = doc
                .get("name")
                .map(karat_doc::pyval::cstr)
                .unwrap_or_default();
            let full = karat_doc::get_doc(ctx, &doc.doctype, &name, false)
                .await?
                .ok_or_else(|| crate::rest::not_found(&doc.doctype, &Json::String(name.clone())))?;
            for row in full.doc.children.get(table).map_or(&[][..], Vec::as_slice) {
                push(row.get(field).map_or(Json::Null, Value::to_json));
            }
        }
        Json::Array(pair) => {
            return Err(FrappeError::new(
                ExcType::ValueError,
                unpack_message(pair.len()),
            ));
        }
        _ => {}
    }
    let mut data = Map::new();
    data.insert("doctype".into(), json!(link_doctype));
    data.insert("open_count".into(), json!(0));
    data.insert("count".into(), json!(names.len()));
    data.insert("names".into(), Json::Array(names));
    Ok(data)
}

/// Pesan `ValueError` CPython untuk `a, b = seq` dengan panjang `n` != 2.
fn unpack_message(n: usize) -> String {
    if n > 2 {
        "too many values to unpack (expected 2)".to_owned()
    } else {
        format!("not enough values to unpack (expected 2, got {n})")
    }
}

/// `get_external_link_fieldname(doctype, links)`: `non_standard_fieldnames.get(doctype, links.fieldname)`.
fn external_link_fieldname(doctype: &str, links: &Map<String, Json>) -> Json {
    links
        .get("non_standard_fieldnames")
        .and_then(Json::as_object)
        .and_then(|m| m.get(doctype))
        .cloned()
        .unwrap_or_else(|| links.get("fieldname").cloned().unwrap_or(Json::Null))
}

/// `get_external_link_fieldnames(doctype, links)`: per grup `transactions` yang memuat `doctype`:
/// `group.fieldnames[doctype] or group.fieldname or default`; unik, atau `[default]`.
fn external_link_fieldnames(doctype: &str, links: &Map<String, Json>) -> Vec<Json> {
    let default = external_link_fieldname(doctype, links);
    let truthy = |v: &Json| karat_core::pystr::truthy(v);
    let mut out: Vec<Json> = Vec::new();
    for group in links
        .get("transactions")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let has = group
            .get("items")
            .and_then(Json::as_array)
            .is_some_and(|items| items.iter().any(|i| i.as_str() == Some(doctype)));
        if !has {
            continue;
        }
        let f = group
            .get("fieldnames")
            .and_then(|m| m.get(doctype))
            .filter(|v| truthy(v))
            .or_else(|| group.get("fieldname").filter(|v| truthy(v)))
            .cloned()
            .unwrap_or_else(|| default.clone());
        if !out.contains(&f) {
            out.push(f);
        }
    }
    if out.is_empty() {
        out.push(default);
    }
    out
}

/// `has_external_link_field(doctype, links)`.
async fn has_external_link_field(
    ctx: &mut Ctx,
    doctype: &str,
    links: &Map<String, Json>,
) -> FrappeResult<bool> {
    let Some(fieldname) = external_link_fieldname(doctype, links)
        .as_str()
        .filter(|f| !f.is_empty())
        .map(str::to_owned)
    else {
        return Ok(false);
    };
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    Ok(meta.has_field(&fieldname)
        || !child_doctypes_with_field(ctx, doctype, &fieldname)
            .await?
            .is_empty())
}

/// `get_child_doctypes_with_field(doctype, fieldname)`: child table `doctype` yang punya `fieldname` (kosong bila
/// induknya sendiri punya).
async fn child_doctypes_with_field(
    ctx: &mut Ctx,
    doctype: &str,
    fieldname: &str,
) -> FrappeResult<Vec<String>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.has_field(fieldname) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for df in meta.table_fields(false) {
        let Some(child) = df.options().filter(|o| !o.is_empty()) else {
            continue;
        };
        if karat_meta::get_meta(ctx, child).await?.has_field(fieldname) {
            out.push(child.to_owned());
        }
    }
    Ok(out)
}

/// `get_dynamic_link_filters(doctype, links, fieldname)`.
async fn dynamic_link_filters(
    ctx: &mut Ctx,
    doctype: &str,
    links: &Map<String, Json>,
    fieldname: &str,
) -> FrappeResult<Map<String, Json>> {
    let Some(link) = links
        .get("dynamic_links")
        .and_then(Json::as_object)
        .and_then(|m| m.get(fieldname))
        .filter(|v| karat_core::pystr::truthy(v))
    else {
        return Ok(Map::new());
    };
    // `doctype_value, doctype_fieldname = dynamic_link`.
    let pair = match link {
        Json::Array(a) if a.len() == 2 => a,
        Json::Array(a) => {
            return Err(FrappeError::new(
                ExcType::ValueError,
                unpack_message(a.len()),
            ));
        }
        other => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "cannot unpack non-iterable {} object",
                    karat_doc::pyval::py_type_name(&Value::Json(other.clone()))
                ),
            ));
        }
    };
    let value = pair[0].clone();
    let field = pair[1]
        .as_str()
        .map_or_else(|| py_str(&pair[1]), str::to_owned);
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.has_field(&field) {
        return Ok(Map::new());
    }
    let mut out = Map::new();
    out.insert(field, value);
    Ok(out)
}

/// `get_external_links(doctype, name, links, fieldname)`.
async fn get_external_links(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
    links: &Map<String, Json>,
    fieldname: Json,
) -> FrappeResult<Json> {
    let fieldname = match fieldname {
        Json::String(s) if !s.is_empty() => s,
        _ => match external_link_fieldname(doctype, links) {
            Json::String(s) if !s.is_empty() => s,
            _ => {
                // Dashboard tanpa `fieldname` (hanya DocType tanpa `links` maupun modul dashboard, yang tidak punya
                // item): upstream memfilter `{None: name}`.
                return Err(FrappeError::internal(format!(
                    "get_open_count: {doctype} tanpa fieldname tautan"
                )));
            }
        },
    };
    let mut filters = dynamic_link_filters(ctx, doctype, links, &fieldname).await?;
    let children = child_doctypes_with_field(ctx, doctype, &fieldname).await?;
    if children.len() > 1 {
        return external_links_in_child_tables(ctx, doctype, name, &fieldname, &children, filters)
            .await;
    }
    filters.insert(fieldname.clone(), name.clone());
    let total = get_doc_count(ctx, doctype, &filters).await?;
    let mut open = json!(0);
    if let Some(open_filters) = get_filters_for(ctx, doctype).await? {
        filters.extend(open_filters);
        open = get_doc_count(ctx, doctype, &filters).await?;
    }
    Ok(json!({"doctype": doctype, "fieldname": fieldname, "count": total, "open_count": open}))
}

/// `get_external_links_in_child_tables(...)`: `frappe.get_list` berizin per child table (`or_filters` child),
/// paling banyak 100 nama unik; timeout -> `"?"`.
async fn external_links_in_child_tables(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
    fieldname: &str,
    children: &[String],
    filters: Map<String, Json>,
) -> FrappeResult<Json> {
    let mut names: Vec<Json> = Vec::new();
    for child in children {
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), Json::Object(filters.clone()));
        kwargs.insert("or_filters".into(), json!([[child, fieldname, "=", name]]));
        kwargs.insert("limit".into(), json!(COUNT_LIMIT));
        kwargs.insert("distinct".into(), json!(true));
        kwargs.insert("ignore_ifnull".into(), json!(true));
        kwargs.insert("order_by".into(), Json::Null);
        kwargs.insert("pluck".into(), json!("name"));
        let out = match crate::client::frappe_get_list(ctx, doctype, kwargs).await {
            Ok(out) => out,
            Err(e) if is_statement_timeout(&e) => {
                return Ok(
                    json!({"doctype": doctype, "fieldname": fieldname, "count": "?", "open_count": 0}),
                );
            }
            Err(e) => return Err(e),
        };
        let child_names = match out {
            QueryOutput::Pluck(v) => v.into_iter().map(|v| v.to_json()).collect::<Vec<_>>(),
            _ => {
                return Err(FrappeError::internal(
                    "get_open_count: get_list pluck bukan list",
                ));
            }
        };
        let mut merged = names.clone();
        merged.extend(child_names);
        names = unique(&merged)?;
        names.truncate(100);
        if names.len() == 100 {
            break;
        }
    }
    let mut open = json!(0);
    if !names.is_empty()
        && let Some(open_filters) = get_filters_for(ctx, doctype).await?
    {
        let mut f = Map::new();
        f.insert("name".into(), json!(["in", names.clone()]));
        f.extend(open_filters);
        open = get_doc_count(ctx, doctype, &f).await?;
    }
    Ok(json!({
        "doctype": doctype,
        "fieldname": fieldname,
        "count": names.len(),
        "open_count": open,
        "names": names,
    }))
}

/// `get_doc_count(doctype, filters)`: `len(frappe.get_all(doctype, filters, limit=100, distinct=True,
/// ignore_ifnull=True, order_by=None))` tanpa cek izin (U5 K11); timeout pernyataan -> `"?"`.
async fn get_doc_count(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Map<String, Json>,
) -> FrappeResult<Json> {
    let args = ExecuteArgs::new()
        .set("filters", Json::Object(filters.clone()))
        .set("limit", json!(COUNT_LIMIT))
        .set("distinct", json!(true))
        .set("ignore_ifnull", json!(true))
        .set("order_by", Json::Null);
    match karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, args).await {
        Ok(rows) => Ok(json!(rows.len())),
        Err(QueryError::Db(e)) if e.is_statement_timeout() => Ok(json!("?")),
        Err(e) => Err(e.into()),
    }
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.notifications.get_open_count", get_open_count).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("name", ParamType::StrOrInt),
            Param::optional(
                "items",
                ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]),
            ),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(v: Json) -> Map<String, Json> {
        v.as_object().cloned().unwrap_or_default()
    }

    /// `get_external_link_fieldnames`: per grup yang memuat DocType, `fieldnames[d] or fieldname or default`, unik;
    /// tanpa grup -> `[default]` (`non_standard_fieldnames` lalu `fieldname`).
    #[test]
    fn nama_field_tautan_eksternal() {
        let l = links(json!({
            "fieldname": "user",
            "non_standard_fieldnames": {"ToDo": "allocated_to"},
            "transactions": [
                {"label": "A", "items": ["Contact", "ToDo"], "fieldnames": {"Contact": "user"}},
                {"label": "B", "items": ["ToDo"], "fieldname": "owner"},
            ],
        }));
        assert_eq!(external_link_fieldnames("Contact", &l), vec![json!("user")]);
        assert_eq!(
            external_link_fieldnames("ToDo", &l),
            vec![json!("allocated_to"), json!("owner")]
        );
        assert_eq!(external_link_fieldnames("Note", &l), vec![json!("user")]);
        assert_eq!(external_link_fieldname("ToDo", &l), json!("allocated_to"));
    }

    /// `frappe.db.is_statement_timeout(e)` (`e.args[0] == 1969`): hanya error server 1969; error MariaDB lain dan
    /// exception Frappe berteks sama bukan timeout. Timeout menjadi `{"count": []}`, galat lain diteruskan.
    #[test]
    fn timeout_pernyataan_menjadi_count_kosong() {
        let timeout = FrappeError::mysqldb(
            1969,
            "Query execution was interrupted (max_statement_time exceeded)",
        );
        assert!(is_statement_timeout(&timeout));
        assert_eq!(
            timeout_as_empty_count(Err(timeout)).ok(),
            Some(json!({"count": []}))
        );
        let lock_wait = FrappeError::mysqldb(
            1205,
            "Lock wait timeout exceeded; try restarting transaction",
        );
        assert!(!is_statement_timeout(&lock_wait));
        assert!(!is_statement_timeout(&FrappeError::new(
            ExcType::ValidationError,
            "(1969, 'x')"
        )));
        let not_found = FrappeError::new(ExcType::DoesNotExistError, "ToDo x not found");
        assert_eq!(
            timeout_as_empty_count(Err(not_found)).err().map(|e| e.exc),
            Some(ExcType::DoesNotExistError)
        );
        assert_eq!(
            timeout_as_empty_count(Ok(json!({"count": {}}))).ok(),
            Some(json!({"count": {}}))
        );
    }

    /// Timeout pernyataan nyata di luar hitungan: muat dokumen menunggu metadata lock (`LOCK TABLES ... WRITE` di
    /// koneksi lain) lalu diputus `max_statement_time` 1 detik dengan 1969 menjadi `{"count": []}` seperti upstream
    /// (`desk/notifications.py:get_open_count`), dan `max_statement_time` sesi dipulihkan. Sesudah kunci lepas,
    /// request yang sama `DoesNotExistError`. `tabKT V4 Misc` (fixture v4, tidak dipakai uji lain karat-desk)
    /// dikunci ±1 detik oleh koneksi yang dilepas dari pool, sehingga kunci ikut lepas saat koneksi ditutup (juga
    /// saat panik). Kunci diambil sebelum transaksi uji membaca tabel itu (MDL bersama transaksi terbuka membuat
    /// `LOCK TABLES` menunggu); `lock_wait_timeout` 10 detik supaya uji gagal, bukan macet, bila tabel dipegang.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib misc::notifications
    /// ```
    #[tokio::test]
    async fn timeout_muat_dokumen_menjadi_count_kosong_db() {
        #![allow(clippy::unwrap_used)]
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut lock = karat_db::detached::pool(&site)
            .acquire()
            .await
            .unwrap()
            .detach();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "GET",
                "/api/method/frappe.desk.notifications.get_open_count",
                &[],
            ),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let args = || {
            let mut m = Map::new();
            m.insert("doctype".into(), json!("KT V4 Misc"));
            m.insert("name".into(), json!("s7-tidak-ada"));
            Args(m)
        };
        let before = session_timeout(&mut ctx).await.unwrap();
        karat_db::execute_conn(&mut lock, "SET SESSION lock_wait_timeout = 10", &[])
            .await
            .unwrap();
        karat_db::execute_conn(&mut lock, "LOCK TABLES `tabKT V4 Misc` WRITE", &[])
            .await
            .unwrap();
        let locked = get_open_count(&mut ctx, args()).await;
        karat_db::execute_conn(&mut lock, "UNLOCK TABLES", &[])
            .await
            .unwrap();
        drop(lock);
        assert_eq!(locked.unwrap(), Some(json!({"count": []})));
        assert_eq!(session_timeout(&mut ctx).await.unwrap(), before);
        let free = get_open_count(&mut ctx, args()).await.err().map(|e| e.exc);
        assert_eq!(free, Some(ExcType::DoesNotExistError));
    }

    /// `unique` (`dict.fromkeys`) dan iterasi hasil `json.loads(items)` seperti Python.
    #[test]
    fn items_seperti_python() {
        assert_eq!(
            unique(&[json!("a"), json!("b"), json!("a")]).unwrap_or_default(),
            vec![json!("a"), json!("b")]
        );
        let e = unique(&[json!(["x"])]).err().map(|e| e.message);
        assert_eq!(e.as_deref(), Some("unhashable type: 'list'"));
        assert_eq!(
            py_iter(json!({"ToDo": 1})).unwrap_or_default(),
            vec![json!("ToDo")]
        );
        assert_eq!(
            py_iter(json!("ab")).unwrap_or_default(),
            vec![json!("a"), json!("b")]
        );
        let e = py_iter(json!(5)).err().map(|e| e.message);
        assert_eq!(e.as_deref(), Some("'int' object is not iterable"));
        assert_eq!(py_str(&json!(true)), "True");
        assert_eq!(py_str(&json!(null)), "None");
        assert_eq!(py_str(&json!(1.5)), "1.5");
        assert_eq!(unpack_message(3), "too many values to unpack (expected 2)");
        assert_eq!(
            unpack_message(1),
            "not enough values to unpack (expected 2, got 1)"
        );
    }
}
