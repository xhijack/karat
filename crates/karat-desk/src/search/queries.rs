//! Query kustom `search_widget` (S8 W2): registri fungsi Rust pengganti `frappe.call(query, ...)`, termasuk
//! `frappe/core/doctype/user/user.py:user_query` (hook `standard_queries` frappe) dan dekorator
//! `frappe/__init__.py:validate_and_sanitize_search_inputs`.
//!
//! Resolusi nama query meniru `search_widget` (`frappe/desk/search.py` 189-229): `override_whitelisted_method`,
//! `frappe.get_attr` (`App ... is not installed`, import modul, atribut), lalu `is_whitelisted`. `PermissionError`,
//! `AppNotInstalledError`, dan `ImportError` di luar developer mode menjadi halaman HTML 404 `respond_as_web_page`.
//! Fungsi whitelisted yang tidak ada di [`QUERIES`] dipanggil lewat registri method Karat (`frappe.call` dengan
//! argumen posisional, [`call_registered`]); yang tidak terdaftar di Karat dijawab D-4 (S-DESK-02).

use super::pyfn::Cell;
use super::widget::Rows;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{QueryOutput, py};
use karat_http::pymodule::Lookup;
use serde_json::{Map, Value as Json};

/// Argumen `frappe.call(query, doctype, txt, searchfield, start, page_length, filters, as_dict=...,
/// reference_doctype=..., ignore_user_permissions=..., link_fieldname=...)`.
#[derive(Debug, Clone)]
pub struct QueryCall {
    pub doctype: String,
    pub txt: String,
    pub searchfield: String,
    pub start: i64,
    pub page_length: i64,
    pub filters: Json,
    pub as_dict: bool,
    pub reference_doctype: Option<String>,
    pub ignore_user_permissions: bool,
    pub link_fieldname: Option<String>,
    /// `frappe.flags.ignore_user_permissions_for_doctype` (search.py 199-200): query engine untuk DocType ini
    /// mengabaikan User Permission (`database/query.py:Engine.get_query` 308).
    pub ignore_user_permissions_for_doctype: Option<String>,
}

/// Fungsi query kustom Rust.
pub type QueryFn = for<'a> fn(&'a mut Ctx, QueryCall) -> BoxFuture<'a, FrappeResult<Rows>>;

/// Query kustom yang di-port, per path whitelisted.
pub const QUERIES: &[(&str, QueryFn)] = &[("frappe.core.doctype.user.user.user_query", user_query)];

/// Hasil resolusi nama query.
pub enum Resolved {
    Port(QueryFn),
    /// Method whitelisted lain: `frappe.call(query, ...)` lewat registri Karat.
    Call(String),
    /// `PermissionError`/`AppNotInstalledError`/`ImportError` (ditangkap `search_widget`).
    NotFound(FrappeError),
}

/// `frappe.override_whitelisted_method(query)`: override terakhir hook `override_whitelisted_methods` situs.
pub async fn override_whitelisted_method(ctx: &mut Ctx, query: &str) -> FrappeResult<String> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    Ok(hooks
        .dict("override_whitelisted_methods")
        .and_then(|m| m.get(query))
        .and_then(Json::as_array)
        .and_then(|a| a.last())
        .and_then(Json::as_str)
        .unwrap_or(query)
        .to_owned())
}

/// `is_whitelisted(frappe.get_attr(query))`.
pub async fn resolve(ctx: &mut Ctx, query: &str) -> FrappeResult<Resolved> {
    let app = query.split('.').next().unwrap_or("");
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    if !installed.iter().any(|a| a == app) {
        // `frappe.throw(_("App {0} is not installed"), AppNotInstalledError)`.
        let e = ctx.throw(
            ExcType::AppNotInstalledError,
            format!("App {app} is not installed"),
        );
        return Ok(Resolved::NotFound(e));
    }
    let (module, attr) = query.rsplit_once('.').unwrap_or(("", query));
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::internal(
            "search_widget query di luar pipeline (ServerPaths)",
        ));
    };
    match karat_http::pymodule::lookup(&paths.apps, module, attr) {
        Lookup::EmptyModuleName => Err(FrappeError::new(ExcType::ValueError, "Empty module name")),
        Lookup::NoAttribute { module, attr } => Err(FrappeError::new(
            ExcType::AttributeError,
            format!("module '{module}' has no attribute '{attr}'"),
        )),
        found @ Lookup::NoModule { .. } => Ok(Resolved::NotFound(FrappeError::new(
            ExcType::ImportError,
            found.error_text().unwrap_or_default(),
        ))),
        Lookup::Function { whitelist: None } => {
            // `is_whitelisted`: `throw(..., PermissionError, title="Method Not Allowed")`.
            Ok(Resolved::NotFound(FrappeError::new(
                ExcType::PermissionError,
                format!("Function {module}.{attr} is not whitelisted."),
            )))
        }
        Lookup::Function { whitelist: Some(_) } | Lookup::Other => {
            match QUERIES.iter().find(|(path, _)| *path == query) {
                Some((_, f)) => Ok(Resolved::Port(*f)),
                None => Ok(Resolved::Call(query.to_owned())),
            }
        }
    }
}

/// Nilai JSON hasil method sebagai sel baris.
fn json_cell(v: &Json) -> Cell {
    Cell::plain(match v {
        Json::Null => Value::Null,
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or(f64::NAN)),
        },
        other => Value::Json(other.clone()),
    })
}

/// `frappe.call(query, doctype, txt, searchfield, start, page_length, filters, as_dict=..., reference_doctype=...,
/// ignore_user_permissions=..., link_fieldname=...)` untuk method whitelisted yang terdaftar di registri Karat
/// (binding dan validasi tipe `MethodSpec::call_bind`). Method yang tidak terdaftar, atau hasil yang bukan list
/// baris, dijawab D-4.
pub async fn call_registered(ctx: &mut Ctx, query: &str, call: QueryCall) -> FrappeResult<Rows> {
    let args = vec![
        Json::String(call.doctype),
        Json::String(call.txt),
        Json::String(call.searchfield),
        Json::from(call.start),
        Json::from(call.page_length),
        call.filters,
    ];
    let mut kwargs = Map::new();
    kwargs.insert("as_dict".into(), Json::Bool(call.as_dict));
    kwargs.insert(
        "reference_doctype".into(),
        call.reference_doctype.map_or(Json::Null, Json::String),
    );
    kwargs.insert(
        "ignore_user_permissions".into(),
        Json::Bool(call.ignore_user_permissions),
    );
    kwargs.insert(
        "link_fieldname".into(),
        call.link_fieldname.map_or(Json::Null, Json::String),
    );
    let out = match karat_http::call_method(ctx, query, args, kwargs).await {
        Ok(out) => out.unwrap_or(Json::Null),
        Err(e)
            if e.exc == ExcType::NotImplementedError
                && e.message == format!("Karat M1: frappe.call {query}") =>
        {
            // STUB S-DESK-02: query whitelisted yang tidak ada di registri Rust (QUERIES maupun registri method).
            return Err(ctx.not_implemented(format!("search_widget query {query}")));
        }
        Err(e) => return Err(e),
    };
    let Json::Array(items) = out else {
        // STUB S-DESK-02: hasil query kustom bukan list baris.
        return Err(ctx.not_implemented(format!("search_widget query {query} hasil bukan list")));
    };
    if items.iter().all(Json::is_array) {
        return Ok(Rows::Lists(
            items
                .iter()
                .map(|r| {
                    r.as_array()
                        .map(|a| a.iter().map(json_cell).collect())
                        .unwrap_or_default()
                })
                .collect(),
        ));
    }
    if items.iter().all(Json::is_object) {
        return Ok(Rows::Dicts(
            items
                .iter()
                .map(|r| {
                    r.as_object()
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), json_cell(v))).collect())
                        .unwrap_or_default()
                })
                .collect(),
        ));
    }
    // STUB S-DESK-02: baris hasil query kustom campuran (bukan list/dict).
    Err(ctx.not_implemented(format!("search_widget query {query} baris campuran")))
}

/// `make_dict_from_filter_list(filters)` (`query_filters_as_dict`): `{f[1]: f[3] if f[2] == "=" else [f[2], f[3]]}`.
pub fn make_dict_from_filter_list(filters: &[Json]) -> FrappeResult<Json> {
    let mut out = Map::new();
    for f in filters {
        let items = match f {
            Json::Array(a) => a.clone(),
            Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not subscriptable", py::type_name(other)),
                ));
            }
        };
        let (Some(field), Some(op), Some(value)) = (items.get(1), items.get(2), items.get(3))
        else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                match f {
                    Json::String(_) => "string index out of range",
                    _ => "list index out of range",
                },
            ));
        };
        let key = match field {
            Json::String(s) => s.clone(),
            Json::Array(_) | Json::Object(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("unhashable type: '{}'", py::type_name(field)),
                ));
            }
            // STUB S-DESK-02: key dict Python bukan str (int/float/bool/None) tidak bisa diwakili objek JSON.
            other => {
                return Err(FrappeError::not_implemented(format!(
                    "make_dict_from_filter_list key {}",
                    py::type_name(other)
                )));
            }
        };
        let v = if op == "=" {
            value.clone()
        } else {
            Json::Array(vec![op.clone(), value.clone()])
        };
        out.insert(key, v);
    }
    Ok(Json::Object(out))
}

/// Dekorator `validate_and_sanitize_search_inputs`: `sanitize_searchfield`, `cint(start)`, `cint(page_len)`, lalu
/// `[]` bila `doctype` truthy tetapi tidak ada di `tabDocType`.
async fn sanitize_inputs(ctx: &mut Ctx, call: &QueryCall) -> FrappeResult<bool> {
    super::widget::sanitize_searchfield(ctx, &call.searchfield)?;
    if call.doctype.is_empty() {
        return Ok(true);
    }
    super::ignore_perm::doctype_exists(ctx, &call.doctype).await
}

/// `user_query(doctype, txt, searchfield, start, page_len, filters)`.
fn user_query<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        // `validate_argument_types` membungkus wrapper `validate_and_sanitize_search_inputs` (`co_argcount` 0):
        // argumen posisional dari `search_widget` tidak divalidasi tipenya, jadi `filters` apa pun diterima.
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let like = Json::String(format!("%{}%", call.txt));
        let mut list_filters = Map::new();
        list_filters.insert("enabled".into(), Json::from(1));
        list_filters.insert("docstatus".into(), serde_json::json!(["<", 2]));
        let mut or_filters = vec![serde_json::json!([call.searchfield, "like", like])];
        if call.searchfield.contains("name") {
            for f in ["first_name", "middle_name", "last_name"] {
                or_filters.push(serde_json::json!([f, "like", like]));
            }
        }
        if py::truthy(&call.filters) {
            // `filters.get(...)`: hanya dict yang punya `get`.
            let Json::Object(filters) = call.filters.clone() else {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!(
                        "'{}' object has no attribute 'get'",
                        py::type_name(&call.filters)
                    ),
                ));
            };
            let ignore_user_type = filters.get("ignore_user_type").is_some_and(py::truthy);
            // `frappe.session.data.user_type`: hanya sesi login (`Session.start`) yang mengisinya; request token
            // API memakai `session.data` tanpa `user_type` (dicek ke oracle: `ignore_user_type` tidak berlaku).
            let session_user_type = ctx
                .ext
                .get::<karat_auth::Session>()
                .and_then(|s| s.data.get("user_type"))
                .and_then(Json::as_str);
            if !(ignore_user_type && session_user_type == Some("System User")) {
                list_filters.insert(
                    "user_type".into(),
                    serde_json::json!(["!=", "Website User"]),
                );
            }
            let mut filters = filters;
            filters.shift_remove("ignore_user_type");
            for (k, v) in filters {
                list_filters.insert(k, v);
            }
        }
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), Json::Object(list_filters));
        kwargs.insert("fields".into(), serde_json::json!(["name", "full_name"]));
        kwargs.insert("limit_start".into(), Json::from(call.start));
        kwargs.insert("limit_page_length".into(), Json::from(call.page_length));
        kwargs.insert("order_by".into(), Json::String("name asc".into()));
        kwargs.insert("or_filters".into(), Json::Array(or_filters));
        kwargs.insert("as_list".into(), Json::Bool(true));
        if call.ignore_user_permissions_for_doctype.as_deref() == Some("User") {
            kwargs.insert("ignore_user_permissions".into(), Json::Bool(true));
        }
        let out = crate::client::frappe_get_list(ctx, "User", kwargs).await?;
        Ok(match out {
            QueryOutput::Lists(rows) => Rows::Lists(
                rows.into_iter()
                    .map(|r| r.into_iter().map(Cell::plain).collect())
                    .collect(),
            ),
            QueryOutput::Dicts(rows) => Rows::Lists(
                rows.into_iter()
                    .map(|r| r.into_values().map(Cell::plain).collect())
                    .collect(),
            ),
            QueryOutput::Pluck(vals) => Rows::Lists(
                vals.into_iter()
                    .map(|v: Value| vec![Cell::plain(v)])
                    .collect(),
            ),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filter_list_ke_dict() {
        let f = vec![
            json!(["User", "user_type", "=", "System User"]),
            json!(["User", "name", "like", "%a%"]),
        ];
        assert_eq!(
            make_dict_from_filter_list(&f).unwrap(),
            json!({"user_type": "System User", "name": ["like", "%a%"]})
        );
        assert!(make_dict_from_filter_list(&[json!(["User", "x"])]).is_err());
        assert!(make_dict_from_filter_list(&[json!(5)]).is_err());
    }
}
