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
use time::{Date, PrimitiveDateTime};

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
        || !child_doctypes_with_field(ctx, doctype, Some(&fieldname))
            .await?
            .is_empty())
}

/// `get_child_doctypes_with_field(doctype, fieldname)`: child table `doctype` yang punya `fieldname` (kosong bila
/// induknya sendiri punya). `fieldname` None (`get_external_links` tanpa fieldname dashboard, G1A-1):
/// `meta.has_field(None)` selalu False (`None in self._fields`), tetapi `frappe.get_meta` induk dan setiap child table
/// tetap dipanggil (DocType yang tidak ada = `DoesNotExistError` 404, seperti upstream).
async fn child_doctypes_with_field(
    ctx: &mut Ctx,
    doctype: &str,
    fieldname: Option<&str>,
) -> FrappeResult<Vec<String>> {
    let has = |meta: &karat_core::DocMeta| fieldname.is_some_and(|f| meta.has_field(f));
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if has(meta.as_ref()) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for df in meta.table_fields(false) {
        let Some(child) = df.options().filter(|o| !o.is_empty()) else {
            continue;
        };
        if has(karat_meta::get_meta(ctx, child).await?.as_ref()) {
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
    // `fieldname = fieldname or get_external_link_fieldname(doctype, links)`.
    let fieldname = match fieldname {
        Json::String(s) if !s.is_empty() => s,
        _ => match external_link_fieldname(doctype, links) {
            Json::String(s) if !s.is_empty() => s,
            Json::Null => return none_fieldname_external_links(ctx, doctype).await,
            other => {
                // `fieldname` dashboard berupa teks kosong atau bukan teks: `DocType Link.link_fieldname` wajib
                // diisi dan modul `*_dashboard.py` frappe selalu memakai nama field, jadi tidak terjangkau dari app
                // yang terpasang.
                return Err(FrappeError::internal(format!(
                    "get_open_count: fieldname tautan {doctype} bukan nama field: {other}"
                )));
            }
        },
    };
    let mut filters = dynamic_link_filters(ctx, doctype, links, &fieldname).await?;
    let children = child_doctypes_with_field(ctx, doctype, Some(&fieldname)).await?;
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

/// `get_external_links(doctype, name, links, None)` untuk item tanpa fieldname dashboard (`non_standard_fieldnames`
/// dan `fieldname` tidak ada: semua DocType tanpa dashboard atau `links`, dan `items` dari klien; review G1 G1A-1):
///
/// 1. `get_dynamic_link_filters(doctype, links, None)`: `dynamic_links.get(None)` tidak pernah ada (key dict dashboard
///    teks) -> `{}`;
/// 2. `get_child_doctypes_with_field(doctype, None)`: `frappe.get_meta` induk dan child table (DocType tidak ada =
///    404), hasil selalu `[]`;
/// 3. `filters[None] = name`, lalu `get_doc_count` -> `frappe.get_all` -> `qb_query.DatabaseQuery.execute`: DocType
///    virtual ke `_handle_virtual_doctype` (Karat: D-4 STUB S-QUERY-04 lewat `run_list`), `get_table_columns`
///    (`TableMissingError` untuk DocType Single), lalu `frappe.qb.get_query` ->
///    `database/query.py:_validate_and_prepare_filter_field` (`` "`" in None ``) -> `TypeError`. Bukan timeout
///    pernyataan, jadi diteruskan `get_doc_count` dan `get_open_count`.
///
/// Dicek ke oracle hidup (15 Des 2026, KT Simple `kt-simple-seed-1`): items `["ToDo"]`/`["KT Parent"]` 500
/// `TypeError`, `["KT Nonexistent"]` 404, `["System Settings"]` 500 `ProgrammingError ('DocType', 'System
/// Settings')`.
async fn none_fieldname_external_links(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Json> {
    child_doctypes_with_field(ctx, doctype, None).await?;
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if meta.is_virtual() {
        // Jalur virtual (`controller.get_list` dengan `filters={None: name}`) belum di-port: `run_list` menjawab D-4
        // S-QUERY-04 sebelum filter dibaca.
        get_doc_count(ctx, doctype, &Map::new()).await?;
    } else if karat_db::query::QueryEnv::table_columns(&mut CtxEnv::new(ctx), doctype)
        .await?
        .is_none()
    {
        return Err(karat_db::query::mysqldb::table_missing(doctype).into());
    }
    Err(FrappeError::new(
        ExcType::TypeError,
        "argument of type 'NoneType' is not a container or iterable",
    ))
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

// ---------------------------------------------------------------------------------------------------------------
// `frappe.desk.notifications.get_notification_info` (M5 S14, K-M5-8, review pembuka R0B-2): klik hitungan open di
// dashboard form dan indikator "open count" Desk.
//
// - `get_notification_config()` (205-231): hasil hook `notification_config` frappe (`frappe/core/notifications.py`
//   7-16), `for_doctype` disaring `subscribed_documents` Notification Settings user bila ada; di-cache di hash Redis
//   `notification_config` per user (dibuang `NotificationSettings.on_update` untuk user sesi,
//   `karat_doc::notification_settings`). Hook `notification_config` app lain D-4 lewat pagar
//   `karat_doc::doc_events::notification_filters_for` (baris S-DOC-12).
// - `get_notifications()` (20-48): hitungan per DocType `for_doctype` yang ada di `can_read` user, dari hash
//   `notification_count:<dt>` (field user) bila ada, selain itu `frappe.get_list(... COUNT ..., ignore_ifnull=True)`
//   untuk kondisi dict atau fungsi (`get_things_todo`, `get_todays_events`) lalu `hset`; PermissionError ->
//   `clear_messages` dan dilewati; galat DDL serentak 1412/1684 dilewati. Hash dibuang `clear_doctype_notifications`
//   (ToDo, Error Log: `karat_doc::doc_events`) dan `clear_doctype_cache`; `clear_user_cache(user)` upstream juga
//   memanggil `clear_notifications(user)` (belum di `karat_auth::session`, permintaan S14 di handoff).
// - `conditions` dan `module_doctypes` (179-202) dari `set(can_read + for_doctype)`: urutan set Python acak per proses,
//   jadi skenario membandingkan key dan isi list tanpa urutan.

/// `frappe.core.notifications.get_things_todo`.
const GET_THINGS_TODO: &str = "frappe.core.notifications.get_things_todo";
/// `frappe.core.notifications.get_todays_events`.
const GET_TODAYS_EVENTS: &str = "frappe.core.notifications.get_todays_events";

/// `get_notification_config()["for_doctype"]` frappe (`frappe/core/notifications.py` 9-15), urutan dict.
fn frappe_for_doctype() -> Vec<(String, Json)> {
    vec![
        ("Error Log".to_owned(), json!({"seen": 0})),
        (
            "Communication".to_owned(),
            json!({"status": "Open", "communication_type": "Communication"}),
        ),
        ("ToDo".to_owned(), json!(GET_THINGS_TODO)),
        ("Event".to_owned(), json!(GET_TODAYS_EVENTS)),
        ("Workflow Action".to_owned(), json!({"status": "Open"})),
    ]
}

/// Saringan `subscribed_documents` (`get_notification_config._get` 217-226): daftar kosong -> semua; selain itu hanya
/// dokumen berlangganan yang punya konfigurasi truthy, urutan kemunculan pertama di daftar langganan.
fn filter_subscribed(base: Vec<(String, Json)>, subscribed: &[String]) -> Vec<(String, Json)> {
    if subscribed.is_empty() {
        return base;
    }
    let mut out: Vec<(String, Json)> = Vec::new();
    for doc in subscribed {
        if out.iter().any(|(d, _)| d == doc) {
            continue;
        }
        if let Some((_, v)) = base.iter().find(|(d, _)| d == doc)
            && karat_core::pystr::truthy(v)
        {
            out.push((doc.clone(), v.clone()));
        }
    }
    out
}

/// `notification_settings.py:get_subscribed_documents()` (145-158): dokumen child `subscribed_documents` Notification
/// Settings user sesi (urutan `idx`), kosong bila tidak ada.
async fn get_subscribed_documents(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `document` FROM `tabNotification Subscribed Document` WHERE `parent` = ? \
         AND `parenttype` = 'Notification Settings' AND `parentfield` = 'subscribed_documents' ORDER BY `idx`",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("document"))
        .filter(|v| !matches!(v, Value::Null))
        .map(karat_doc::pyval::cstr)
        .collect())
}

/// `get_notification_config()["for_doctype"]` user sesi (cache hash `notification_config`). Hook
/// `notification_config` app lain dijawab D-4 oleh pagar baris S-DOC-12 yang sudah ada
/// (`karat_doc::doc_events::notification_filters_for`, satu pemeriksaan hook untuk `get_filters_for`,
/// `clear_doctype_notifications`, dan fungsi ini).
async fn notification_config(ctx: &mut Ctx) -> FrappeResult<Vec<(String, Json)>> {
    karat_doc::doc_events::notification_filters_for(ctx, "ToDo").await?;
    let user = if ctx.user.is_empty() {
        "Guest".to_owned()
    } else {
        ctx.user.clone()
    };
    if let Some(cached) = ctx
        .site
        .cache
        .hget::<Vec<(String, Json)>>("notification_config", &user)
        .await?
    {
        return Ok(cached);
    }
    let subscribed = get_subscribed_documents(ctx).await?;
    let config = filter_subscribed(frappe_for_doctype(), &subscribed);
    ctx.site
        .cache
        .hset("notification_config", &user, &config)
        .await?;
    Ok(config)
}

/// Galat DDL serentak yang ditelan `get_notifications_for_doctypes` (`e.args[0] in (1412, 1684)`).
fn is_concurrent_ddl(e: &FrappeError) -> bool {
    e.message.starts_with("(1412, ") || e.message.starts_with("(1684, ")
}

/// `frappe.get_list(d, fields=[{"COUNT": "*", "as": "count"}], filters=condition, ignore_ifnull=True)[0].count`.
async fn count_with_filters(ctx: &mut Ctx, doctype: &str, filters: &Json) -> FrappeResult<Json> {
    let mut kwargs = Map::new();
    kwargs.insert("fields".into(), json!([{"COUNT": "*", "as": "count"}]));
    kwargs.insert("filters".into(), filters.clone());
    kwargs.insert("ignore_ifnull".into(), json!(true));
    match crate::client::frappe_get_list(ctx, doctype, kwargs).await? {
        QueryOutput::Dicts(rows) => Ok(rows
            .first()
            .and_then(|r| r.get("count"))
            .map_or(Json::Null, Value::to_json)),
        _ => Err(FrappeError::internal(
            "get_notification_info: get_list COUNT bukan dict",
        )),
    }
}

/// `frappe/core/notifications.py:get_things_todo()` (19-34): `frappe.get_list("ToDo", fields=[{"COUNT": "*"}],
/// filters=[["ToDo", "status", "=", "Open"]], or_filters=[allocated_to = user, assigned_by = user],
/// as_list=True)[0][0]` (berizin, PQC ToDo).
async fn get_things_todo(ctx: &mut Ctx) -> FrappeResult<Json> {
    let user = ctx.user.clone();
    let mut kwargs = Map::new();
    kwargs.insert("fields".into(), json!([{"COUNT": "*"}]));
    kwargs.insert("filters".into(), json!([["ToDo", "status", "=", "Open"]]));
    kwargs.insert(
        "or_filters".into(),
        json!([
            ["ToDo", "allocated_to", "=", user],
            ["ToDo", "assigned_by", "=", user]
        ]),
    );
    kwargs.insert("as_list".into(), json!(true));
    match crate::client::frappe_get_list(ctx, "ToDo", kwargs).await? {
        QueryOutput::Lists(rows) => Ok(rows
            .first()
            .and_then(|r| r.first())
            .map_or(Json::Null, Value::to_json)),
        _ => Err(FrappeError::internal(
            "get_notification_info: get_things_todo bukan list",
        )),
    }
}

/// Kandidat Event `event.py:get_events` (370-432) yang dibaca resolusi.
#[derive(Debug, Clone)]
struct EventRow {
    starts_on: Option<PrimitiveDateTime>,
    ends_on: Option<PrimitiveDateTime>,
    repeat_this_event: bool,
    repeat_on: String,
    repeat_till: Option<Date>,
    /// `monday`..`sunday` (`event.py:weekdays`).
    weekdays: [bool; 7],
}

/// `relativedelta(months=n)` (`frappe.utils.add_months`/`add_years`): hari dipotong ke akhir bulan.
fn add_months(d: Date, months: i32) -> Option<Date> {
    let total = d.year() * 12 + (i32::from(u8::from(d.month())) - 1) + months;
    let year = total.div_euclid(12);
    let month = time::Month::try_from(u8::try_from(total.rem_euclid(12) + 1).ok()?).ok()?;
    Date::from_calendar_date(year, month, d.day().min(month.length(year))).ok()
}

/// `frappe.utils.month_diff(ed, st)`: `(ed.year - st.year) * 12 + ed.month - st.month + 1`.
fn month_diff(ed: Date, st: Date) -> i32 {
    (ed.year() - st.year()) * 12 + i32::from(u8::from(ed.month())) - i32::from(u8::from(st.month()))
        + 1
}

/// `timedelta.days` (floor) dari selisih dua datetime.
fn floor_days(a: PrimitiveDateTime, b: PrimitiveDateTime) -> i64 {
    let us = (a - b).whole_microseconds();
    i64::try_from(us.div_euclid(86_400_000_000)).unwrap_or(i64::MAX)
}

/// `resolve_event(e, target_date, repeat_till)` (434-460): apakah kemunculan pada `target` dicatat.
fn resolves(
    e: &EventRow,
    target: Date,
    start: Date,
    end: Date,
    repeat_till: Date,
) -> FrappeResult<bool> {
    let wd = usize::from(target.weekday().number_days_from_monday());
    if e.repeat_on == "Weekly" && !e.weekdays.get(wd).copied().unwrap_or(false) {
        return Ok(false);
    }
    let Some(starts_on) = e.starts_on else {
        // `e.starts_on.date()` pada None: AttributeError upstream.
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'date'",
        ));
    };
    if !(starts_on.date() <= target && target >= start && target <= end && target <= repeat_till) {
        return Ok(false);
    }
    let ends_on_date = match e.ends_on {
        Some(ends_on) => Some(
            target
                .checked_add(time::Duration::days(floor_days(ends_on, starts_on)))
                .ok_or_else(|| {
                    FrappeError::new(ExcType::OverflowError, "date value out of range")
                })?,
        ),
        None => None,
    };
    if let (Some(eod), Some(till)) = (ends_on_date, e.repeat_till)
        && (eod > till || eod < start)
    {
        return Ok(false);
    }
    Ok(true)
}

/// Jumlah kemunculan `event.py:get_events(start, end)` (462-518) dari kandidat SQL: Event tidak berulang satu baris,
/// Event berulang per tanggal sasaran `repeat_on` (Daily/Weekly tiap hari, Monthly/Quarterly/Half Yearly/Yearly
/// melompat dari kemunculan pertama dengan `month_diff`, `add_months` memotong hari).
fn count_events(rows: &[EventRow], start: Date, end: Date) -> FrappeResult<usize> {
    let mut n = 0usize;
    for e in rows {
        if !e.repeat_this_event {
            n += 1;
            continue;
        }
        if e.repeat_till.is_some_and(|t| t < start) {
            continue;
        }
        let repeat_till = e.repeat_till.unwrap_or(
            Date::from_calendar_date(3000, time::Month::January, 1)
                .map_err(FrappeError::internal)?,
        );
        let step: Option<(i32, i32)> = match e.repeat_on.as_str() {
            "Daily" | "Weekly" => None,
            "Monthly" => Some((1, 1)),
            "Quarterly" => Some((3, 3)),
            "Half Yearly" => Some((6, 6)),
            "Yearly" => Some((12, 12)),
            _ => continue,
        };
        let mut target = match step {
            None => start,
            Some((div, _)) => {
                let Some(starts_on) = e.starts_on else {
                    return Err(FrappeError::new(
                        ExcType::AttributeError,
                        "'NoneType' object has no attribute 'date'",
                    ));
                };
                let first = starts_on.date();
                let diff = month_diff(start, first);
                // Monthly: `month_diff - 1`; lainnya `month_diff // k` lalu `k * jump` (Yearly lewat add_years).
                let jump = if div == 1 {
                    diff - 1
                } else {
                    diff.div_euclid(div) * div
                };
                add_months(first, jump).ok_or_else(|| {
                    FrappeError::new(ExcType::OverflowError, "date value out of range")
                })?
            }
        };
        while target <= end {
            if resolves(e, target, start, end, repeat_till)? {
                n += 1;
            }
            target = match step {
                None => target.next_day().ok_or_else(|| {
                    FrappeError::new(ExcType::OverflowError, "date value out of range")
                })?,
                Some((_, k)) => add_months(target, k).ok_or_else(|| {
                    FrappeError::new(ExcType::OverflowError, "date value out of range")
                })?,
            };
        }
    }
    Ok(n)
}

fn row_dt(r: &karat_db::Row, f: &str) -> Option<PrimitiveDateTime> {
    match r.get(f) {
        Some(Value::Datetime(dt)) => Some(*dt),
        Some(Value::Date(d)) => Some(PrimitiveDateTime::new(*d, time::Time::MIDNIGHT)),
        _ => None,
    }
}

/// `frappe/core/notifications.py:get_todays_events()` (37-44) = `len(event.get_events(today, today))`: kandidat SQL
/// `desk/doctype/event/event.py:get_events` (370-432, tanpa filter, user sesi) dengan `start = end = getdate()`,
/// lalu resolusi kemunculan ([`count_events`]). Event tidak bisa dibuat lewat Karat (controller Event `Unported`),
/// jadi barisnya hanya datang dari luar Karat; `get_events` sebagai method (R0B-1) milik S19.
async fn get_todays_events(ctx: &mut Ctx) -> FrappeResult<Json> {
    let today_d = ctx.now()?.date();
    let today = Value::Date(today_d);
    let user = Value::from(ctx.user.as_str());
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `tabEvent`.`name`, `tabEvent`.`starts_on`, `tabEvent`.`ends_on`, `tabEvent`.`repeat_this_event`, \
         `tabEvent`.`repeat_on`, `tabEvent`.`repeat_till`, `tabEvent`.`monday`, `tabEvent`.`tuesday`, \
         `tabEvent`.`wednesday`, `tabEvent`.`thursday`, `tabEvent`.`friday`, `tabEvent`.`saturday`, \
         `tabEvent`.`sunday` FROM `tabEvent` WHERE ( ( \
         (date(`tabEvent`.starts_on) BETWEEN date(?) AND date(?)) \
         OR (date(`tabEvent`.ends_on) BETWEEN date(?) AND date(?)) \
         OR (date(`tabEvent`.starts_on) <= date(?) AND date(`tabEvent`.ends_on) >= date(?)) ) \
         OR (date(`tabEvent`.starts_on) <= date(?) AND `tabEvent`.repeat_this_event=1 \
         AND coalesce(`tabEvent`.repeat_till, '3000-01-01') > date(?)) ) \
         AND (`tabEvent`.event_type='Public' OR `tabEvent`.owner=? OR EXISTS(SELECT `tabDocShare`.name \
         FROM `tabDocShare` WHERE `tabDocShare`.share_doctype='Event' AND `tabDocShare`.share_name=`tabEvent`.name \
         AND `tabDocShare`.user=?)) AND `tabEvent`.status='Open' ORDER BY `tabEvent`.starts_on",
        &[
            today.clone(),
            today.clone(),
            today.clone(),
            today.clone(),
            today.clone(),
            today.clone(),
            today.clone(),
            today,
            user.clone(),
            user,
        ],
    )
    .await?;
    let truthy = |r: &karat_db::Row, f: &str| r.get(f).is_some_and(karat_doc::pyval::truthy);
    let events: Vec<EventRow> = rows
        .iter()
        .map(|r| EventRow {
            starts_on: row_dt(r, "starts_on"),
            ends_on: row_dt(r, "ends_on"),
            repeat_this_event: truthy(r, "repeat_this_event"),
            repeat_on: r
                .get("repeat_on")
                .filter(|v| !matches!(v, Value::Null))
                .map(karat_doc::pyval::cstr)
                .unwrap_or_default(),
            repeat_till: match r.get("repeat_till") {
                Some(Value::Date(d)) => Some(*d),
                Some(Value::Datetime(dt)) => Some(dt.date()),
                _ => None,
            },
            weekdays: [
                truthy(r, "monday"),
                truthy(r, "tuesday"),
                truthy(r, "wednesday"),
                truthy(r, "thursday"),
                truthy(r, "friday"),
                truthy(r, "saturday"),
                truthy(r, "sunday"),
            ],
        })
        .collect();
    Ok(json!(count_events(&events, today_d, today_d)?))
}

/// `get_notifications_for_doctypes(config, notification_count)` (51-86).
async fn notifications_for_doctypes(
    ctx: &mut Ctx,
    config: &[(String, Json)],
    can_read: &[String],
) -> FrappeResult<Map<String, Json>> {
    let user = ctx.user.clone();
    let mut out = Map::new();
    for (d, condition) in config {
        if !can_read.iter().any(|c| c == d) {
            continue;
        }
        let key = format!("notification_count:{d}");
        if let Some(count) = ctx.site.cache.hget::<Json>(&key, &user).await? {
            out.insert(d.clone(), count);
            continue;
        }
        let result = match condition {
            Json::Object(_) => count_with_filters(ctx, d, condition).await,
            Json::String(path) if path == GET_THINGS_TODO => get_things_todo(ctx).await,
            Json::String(path) if path == GET_TODAYS_EVENTS => get_todays_events(ctx).await,
            other => Err(FrappeError::internal(format!(
                "get_notification_info: kondisi tidak dikenal {other}"
            ))),
        };
        match result {
            Ok(count) => {
                ctx.site.cache.hset(&key, &user, &count).await?;
                out.insert(d.clone(), count);
            }
            Err(e) if e.exc == ExcType::PermissionError => ctx.clear_messages(),
            Err(e) if is_concurrent_ddl(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// `@frappe.whitelist() def get_notification_info()` (179-202) dengan `get_notifications()` (20-48).
fn get_notification_info<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let config = notification_config(ctx).await?;
        let user = ctx.user.clone();
        let roles = karat_perm::roles::get_roles(ctx, &user).await?;
        let can_read = karat_perm::boot::build_permissions(ctx, &user, &roles)
            .await?
            .can_read;
        let mut out = Map::new();
        // `get_notifications()`: `frappe.flags.in_install or not frappe.is_setup_complete()` -> dict kosong.
        if karat_auth::hooks::is_setup_complete(ctx).await? && !config.is_empty() {
            let counts = notifications_for_doctypes(ctx, &config, &can_read).await?;
            out.insert("open_count_doctype".into(), Json::Object(counts));
        } else {
            out.insert("open_count_doctype".into(), json!({}));
        }
        // `get_notifications_for_targets`: `config.targets` frappe kosong.
        out.insert("targets".into(), json!({}));
        let rows = karat_db::sql(&mut ctx.db, "select name, module from tabDocType", &[]).await?;
        let doctype_info: std::collections::HashMap<String, String> = rows
            .iter()
            .filter_map(|r| {
                let n = r.get("name")?;
                let m = r.get("module").cloned().unwrap_or(Value::Null);
                Some((karat_doc::pyval::cstr(n), karat_doc::pyval::cstr(&m)))
            })
            .collect();
        let mut conditions = Map::new();
        let mut module_doctypes: Map<String, Json> = Map::new();
        let mut seen: Vec<&str> = Vec::new();
        let all = can_read
            .iter()
            .map(String::as_str)
            .chain(config.iter().map(|(d, _)| d.as_str()));
        for d in all {
            if seen.contains(&d) {
                continue;
            }
            seen.push(d);
            if let Some((_, c)) = config.iter().find(|(k, _)| k == d) {
                conditions.insert(d.to_owned(), c.clone());
            }
            if let Some(module) = doctype_info.get(d) {
                let entry = module_doctypes
                    .entry(module.clone())
                    .or_insert_with(|| json!([]));
                if let Json::Array(list) = entry {
                    list.push(json!(d));
                }
            }
        }
        out.insert("conditions".into(), Json::Object(conditions));
        out.insert("module_doctypes".into(), Json::Object(module_doctypes));
        Ok(Some(Json::Object(out)))
    })
}

#[cfg(test)]
mod notification_info_tests {
    use super::*;

    /// `get_notification_config._get` (217-226): tanpa langganan semua `for_doctype` frappe; dengan langganan hanya
    /// dokumen yang punya konfigurasi, urutan kemunculan pertama di daftar langganan (dict `update`).
    #[test]
    fn saringan_langganan() {
        let all = filter_subscribed(frappe_for_doctype(), &[]);
        let names: Vec<&str> = all.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(
            names,
            [
                "Error Log",
                "Communication",
                "ToDo",
                "Event",
                "Workflow Action"
            ]
        );
        // Grup yang dibuang `clear_user_cache` (`karat_auth::session`, `clear_notifications`) = kunci yang ditulis.
        assert_eq!(names, karat_core::cache::NOTIFICATION_COUNT_GROUPS);
        let sub = ["Event", "Note", "ToDo", "Event"].map(str::to_owned);
        let some = filter_subscribed(frappe_for_doctype(), &sub);
        assert_eq!(
            some,
            vec![
                ("Event".to_owned(), json!(GET_TODAYS_EVENTS)),
                ("ToDo".to_owned(), json!(GET_THINGS_TODO)),
            ]
        );
    }

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::from_calendar_date(y, time::Month::try_from(m).unwrap(), day).unwrap()
    }

    fn ev(starts: Date, repeat_on: &str) -> EventRow {
        EventRow {
            starts_on: Some(PrimitiveDateTime::new(
                starts,
                time::Time::from_hms(10, 0, 0).unwrap(),
            )),
            ends_on: None,
            repeat_this_event: !repeat_on.is_empty(),
            repeat_on: repeat_on.to_owned(),
            repeat_till: None,
            weekdays: [false; 7],
        }
    }

    /// `event.py:get_events(today, today)` (462-518) untuk satu hari: tidak berulang satu baris; Daily; Weekly
    /// menurut kolom hari; Monthly/Yearly lewat `month_diff` dan `add_months` yang memotong hari; `repeat_till`
    /// lewat; `ends_on` sesudah `repeat_till`.
    #[test]
    fn hitung_event_hari_ini() {
        let today = d(2026, 12, 15); // Selasa
        let count = |rows: &[EventRow], day: Date| count_events(rows, day, day).unwrap();
        assert_eq!(count(&[ev(today, "")], today), 1);
        assert_eq!(count(&[ev(d(2026, 1, 1), "Daily")], today), 1);
        let mut weekly = ev(d(2026, 1, 6), "Weekly");
        assert_eq!(count(&[weekly.clone()], today), 0);
        weekly.weekdays[1] = true;
        assert_eq!(count(&[weekly], today), 1);
        assert_eq!(count(&[ev(d(2026, 1, 15), "Monthly")], today), 1);
        assert_eq!(count(&[ev(d(2026, 1, 15), "Monthly")], d(2026, 12, 16)), 0);
        assert_eq!(count(&[ev(d(2027, 1, 31), "Monthly")], d(2027, 2, 28)), 1);
        assert_eq!(count(&[ev(d(2026, 3, 15), "Quarterly")], today), 1);
        assert_eq!(count(&[ev(d(2026, 4, 15), "Quarterly")], today), 0);
        assert_eq!(count(&[ev(d(2026, 6, 15), "Half Yearly")], today), 1);
        assert_eq!(count(&[ev(d(2024, 12, 15), "Yearly")], today), 1);
        assert_eq!(count(&[ev(d(2024, 2, 29), "Yearly")], d(2026, 2, 28)), 1);
        let mut till = ev(d(2026, 1, 1), "Daily");
        till.repeat_till = Some(d(2026, 12, 14));
        assert_eq!(count(&[till.clone()], today), 0);
        till.repeat_till = Some(d(2026, 12, 15));
        till.ends_on = Some(PrimitiveDateTime::new(
            d(2026, 1, 2),
            time::Time::from_hms(9, 0, 0).unwrap(),
        ));
        // ends_on - starts_on = 23 jam -> 0 hari: kemunculan 15 Des berakhir 15 Des <= repeat_till.
        assert_eq!(count(&[till.clone()], today), 1);
        till.ends_on = Some(PrimitiveDateTime::new(
            d(2026, 1, 3),
            time::Time::from_hms(9, 0, 0).unwrap(),
        ));
        assert_eq!(count(&[till], today), 0);
        assert_eq!(count(&[ev(d(2026, 1, 1), "")], today), 1);
        assert_eq!(count(&[ev(d(2026, 1, 1), "Fortnightly")], today), 0);
    }

    /// `e.args[0] in (1412, 1684)`: hanya galat server MariaDB itu yang ditelan.
    #[test]
    fn ddl_serentak() {
        let e = FrappeError::new(
            ExcType::OperationalError,
            "(1412, 'Table definition has changed, please retry transaction')",
        );
        assert!(is_concurrent_ddl(&e));
        let e = FrappeError::new(ExcType::InternalError, "(1684, 'x')");
        assert!(is_concurrent_ddl(&e));
        let e = FrappeError::new(ExcType::OperationalError, "(1969, 'timeout')");
        assert!(!is_concurrent_ddl(&e));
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
    reg.method(MethodSpec::new(
        "frappe.desk.notifications.get_notification_info",
        get_notification_info,
    ));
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

    /// Review G1 G1A-1: item tanpa fieldname dashboard (`get_external_links(d, name, links, None)`) mengikuti urutan
    /// upstream `desk/notifications.py`: `get_child_doctypes_with_field(d, None)` memanggil `frappe.get_meta(d)` dan meta
    /// child table dulu (DocType tidak ada -> `DoesNotExistError`), lalu `get_doc_count` -> `frappe.get_all` dengan
    /// `filters={None: name}`: DocType Single -> `ProgrammingError` (`get_table_columns`), selain itu `TypeError`
    /// (`database/query.py` `"`" in None`). Bukan timeout, jadi tidak menjadi `{"count": []}`. KT Simple tanpa `links`
    /// maupun modul dashboard; hanya baca (meta snapshot), dicek ke oracle hidup oleh `read/misc/get_open_count`.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib misc::notifications
    /// ```
    #[tokio::test]
    async fn item_tanpa_fieldname_dashboard_db() {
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
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.notifications.get_open_count",
                &[],
            ),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        // `meta.get_dashboard_data()` (FormMeta) membaca source app dan `PermBridge` dari pipeline (dipasang komposisi
        // karat-cli di produksi, seperti `tests/boot_db.rs:ctx_as`).
        let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        if !repo.join("var/apps/frappe/frappe/modules.txt").exists() {
            eprintln!("var/apps tidak ada, dilewati");
            return;
        }
        ctx.ext
            .insert(std::sync::Arc::new(karat_perm::Bridge)
                as std::sync::Arc<dyn karat_http::PermBridge>);
        ctx.ext.insert(std::sync::Arc::new(karat_http::ServerPaths {
            apps: karat_core::AppFiles::new(repo.join("var/apps")),
            assets: repo.join("var/assets"),
            sites: std::path::PathBuf::new(),
        }));
        for (item, want, msg) in [
            (
                "ToDo",
                ExcType::TypeError,
                "argument of type 'NoneType' is not a container or iterable",
            ),
            (
                "KT Parent",
                ExcType::TypeError,
                "argument of type 'NoneType' is not a container or iterable",
            ),
            ("KT Nonexistent", ExcType::DoesNotExistError, ""),
            (
                "System Settings",
                ExcType::ProgrammingError,
                "('DocType', 'System Settings')",
            ),
        ] {
            let mut m = Map::new();
            m.insert("doctype".into(), json!("KT Simple"));
            m.insert("name".into(), json!("kt-simple-seed-1"));
            m.insert("items".into(), json!([item]));
            let err = get_open_count(&mut ctx, Args(m)).await.err().unwrap();
            assert_eq!(err.exc, want, "{item}: {}", err.message);
            if !msg.is_empty() {
                assert_eq!(err.message, msg, "{item}");
            }
        }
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
