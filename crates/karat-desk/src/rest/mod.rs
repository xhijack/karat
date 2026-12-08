//! REST API baca (FR-API-1/2): handler endpoint `frappe/api/v1.py` dan `frappe/api/v2.py` yang didaftarkan ke
//! router `karat-http` lewat [`karat_http::Registry::api_endpoint`] (docs/m2/api.md 2.6-2.20).
//!
//! - [`v1`]: `document_list` (`/api/resource/<dt>`), `read_doc` (+ `expand_links`), `execute_doc_method`.
//! - [`v2`]: `document_list` (mode qb, `has_next_page`), `read_doc`, `copy_doc`, `get_meta`, `count`,
//!   `/method/<doctype>/<method>`, `logout`, `execute_doc_method`, discovery.
//! - [`expand`]: `utils/data.py:attach_expanded_links` (dipakai juga `frappe.client.get_list`).
//! - [`write`]: `create_doc`/`update_doc` v1 dan v2 (M3 S13).

pub mod document_methods;
pub mod expand;
pub mod v1;
pub mod v2;
pub mod write;

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::load::Loaded;
use serde_json::Value as Json;

/// Argumen `frappe.get_doc(doctype, ...)`.
#[derive(Debug, Clone, PartialEq)]
pub enum DocTarget {
    /// `frappe.get_doc(doctype)` (nama = None untuk DocType biasa; Single memuat dokumennya).
    Single,
    /// Nama `str | int` (`SELECT * ... WHERE name = %s`).
    Name(Json),
    /// Filter dict/list (`frappe.db.get_value(doctype, filters, "*")`, `ORDER BY creation DESC LIMIT 1`).
    Filters(Json),
}

impl DocTarget {
    /// Argumen kedua `frappe.get_doc` dari nilai JSON (hasil `frappe.parse_json`).
    pub fn from_json(v: Json) -> Self {
        match v {
            Json::Object(_) | Json::Array(_) => DocTarget::Filters(v),
            other => DocTarget::Name(other),
        }
    }
}

/// `str(name)` Python untuk pesan `{doctype} {name} not found`.
fn name_repr(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => karat_doc::pyval::py_repr_json(other).unwrap_or_else(|| other.to_string()),
    }
}

/// `frappe.throw(_("{0} {1} not found"), DoesNotExistError(doctype=doctype))` (`Document.load_from_db`).
pub fn not_found(doctype: &str, name: &Json) -> FrappeError {
    FrappeError::throw(
        ExcType::DoesNotExistError,
        format!("{doctype} {} not found", name_repr(name)),
    )
    .with_doctype(doctype)
}

/// `frappe.get_doc(doctype, target)`: `get_controller(doctype)` dulu (DocType tak dikenal -> `ImportError` modul
/// `frappe.core.doctype.<scrub>`, `model/document.py:import_controller` dengan module default `Core`), lalu
/// `load_from_db` (tidak ada -> `DoesNotExistError` ber-`doctype`). Single mengabaikan nama.
pub async fn get_doc(ctx: &mut Ctx, doctype: &str, target: DocTarget) -> FrappeResult<Loaded> {
    let meta = match karat_meta::get_meta(ctx, doctype).await {
        Ok(m) => m,
        Err(e) => {
            let e: FrappeError = e.into();
            if e.exc.is_a(ExcType::DoesNotExistError) {
                return Err(import_error(ctx, doctype).await?);
            }
            return Err(e);
        }
    };
    let loaded = match &target {
        _ if meta.issingle() => {
            karat_doc::load::get_doc_by(ctx, doctype, &Value::from(doctype), false).await?
        }
        DocTarget::Single => None,
        DocTarget::Name(n) => match n {
            Json::String(s) => {
                karat_doc::load::get_doc_by(ctx, doctype, &Value::from(s.as_str()), false).await?
            }
            Json::Number(num) if num.as_i64().is_some() => {
                let i = num.as_i64().unwrap_or_default();
                karat_doc::load::get_doc_by(ctx, doctype, &Value::Int(i), false).await?
            }
            Json::Null => None,
            other => {
                // STUB S-HTTP-02: `frappe.get_doc` dengan nama bertipe lain (float, bool) di jalur REST.
                return Err(FrappeError::not_implemented(format!(
                    "frappe.get_doc dengan nama bertipe {}",
                    karat_db::query::py::type_name(other)
                )));
            }
        },
        DocTarget::Filters(f) => karat_doc::copy::get_doc_by_filters(ctx, doctype, f).await?,
    };
    match loaded {
        Some(l) => Ok(l),
        None => {
            let name = match target {
                DocTarget::Single => Json::Null,
                DocTarget::Name(n) | DocTarget::Filters(n) => n,
            };
            Err(not_found(doctype, &name))
        }
    }
}

/// `frappe.get_lazy_doc(doctype, name)`: `get_lazy_controller` (`frappe.get_meta(doctype)` dulu, lalu
/// `get_controller`), lalu baris dokumen tanpa child (`LazyDocument` memuat child saat atributnya diakses), jadi
/// child table virtual (mis. `User.active_sessions`) tidak tersentuh. Single memakai [`get_doc`].
///
/// DocType tak dikenal: `DoesNotExistError` "DocType X not found" dari `get_meta` apa adanya (temuan review M2
/// PERM-3), bukan `ImportError` seperti [`get_doc`] yang memanggil `get_controller` lebih dulu.
pub async fn get_lazy_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
) -> FrappeResult<karat_core::Document> {
    let meta = karat_meta::get_meta(ctx, doctype)
        .await
        .map_err(FrappeError::from)?;
    if meta.issingle() || meta.is_virtual() || doctype == "DocType" {
        return Ok(get_doc(ctx, doctype, DocTarget::Name(name.clone()))
            .await?
            .doc);
    }
    karat_doc::controller::check_requested_name(ctx, doctype, &meta).await?;
    let value = match name {
        Json::String(s) => Value::from(s.as_str()),
        Json::Number(n) if n.as_i64().is_some() => Value::Int(n.as_i64().unwrap_or_default()),
        _ => return Err(not_found(doctype, name)),
    };
    let sql = format!(
        "SELECT * FROM {} WHERE `name` = ?",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&value)).await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(not_found(doctype, name));
    };
    let mut doc = karat_core::Document::new(meta.name.clone());
    doc.fields = row;
    Ok(doc)
}

/// `ImportError` dari `load_doctype_module(doctype, "Core")` untuk DocType yang tidak ada.
async fn import_error(ctx: &mut Ctx, doctype: &str) -> FrappeResult<FrappeError> {
    let Some(package) = karat_meta::modules::doctype_package(ctx, "Core", doctype).await? else {
        return Ok(FrappeError::not_implemented(format!(
            "modul DocType {doctype:?} di luar pipeline request"
        )));
    };
    Ok(FrappeError::new(
        ExcType::ImportError,
        format!(
            "Module import failed for {doctype}, the DocType you're trying to open might be deleted.\nError: No module named '{package}'"
        ),
    ))
}

/// `utils/data.py:sbool(x)`: string `true`/`1` -> True, `false`/`0` -> False (tanpa beda huruf), selain itu nilai
/// apa adanya.
pub fn sbool(v: &Json) -> Json {
    match v {
        Json::String(s) => match s.to_lowercase().as_str() {
            "true" | "1" => Json::Bool(true),
            "false" | "0" => Json::Bool(false),
            _ => v.clone(),
        },
        other => other.clone(),
    }
}

/// Error iterasi Python (`py::iterate`) sebagai exception Frappe.
pub fn py_err(e: karat_db::query::py::PyErr) -> FrappeError {
    karat_db::query::QueryError::from(e).into()
}

/// `frappe/__init__.py:is_whitelisted` untuk method `Document` yang tidak di-whitelist: 403 dengan pesan
/// `Function <strong>module.name</strong> is not whitelisted.` (judul `Method Not Allowed`).
pub fn not_whitelisted(ctx: &mut Ctx, module: &str, name: &str) -> FrappeError {
    let msg = format!(
        "<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>{module}.{name}</strong> is not whitelisted.</div>"
    );
    ctx.throw_with(
        MsgPrint::new(msg)
            .raise(ExcType::PermissionError)
            .indicator("red")
            .title("Method Not Allowed"),
    )
}

/// `Document.is_whitelisted(method)` lalu bagian `execute_doc_method` yang belum di-port. Atribut tidak ada (atau
/// falsy) -> `werkzeug.NotFound("Method x not found")` (HTML 404); method `Document` yang tidak di-whitelist -> 403
/// nyata; sisanya (method whitelisted `submit`/`cancel`/..., atribut instance truthy, deskriptor) D-4.
pub fn is_whitelisted_doc_method(ctx: &mut Ctx, loaded: &Loaded, method: &str) -> FrappeResult<()> {
    // Atribut instance (`__dict__`) menang atas method kelas.
    if let Some(v) = loaded.doc.get(method) {
        if !karat_doc::pyval::truthy(v) {
            return Err(FrappeError::http_not_found(format!(
                "Method {method} not found"
            )));
        }
        if let Value::Str(_) = v {
            // `is_whitelisted("teks")`: pesan memakai `method.__module__`, yang tidak ada pada `str`.
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'str' object has no attribute '__module__'. Did you mean: '__mod__'?",
            ));
        }
        // STUB S-HTTP-17: atribut instance truthy bukan teks (angka, tanggal) diteruskan ke `is_whitelisted`.
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method atribut instance {method}"
        )));
    }
    if let Some((_, qual)) = document_methods::NOT_WHITELISTED
        .iter()
        .find(|(n, _)| *n == method)
    {
        return Err(not_whitelisted(ctx, "frappe.model.document", qual));
    }
    let instance_attr = matches!(
        method,
        "doctype" | "name" | "flags" | "dont_update_if_missing" | "meta" | "docstatus"
    ) || method.starts_with("__")
        || loaded.meta().get_field(method).is_some();
    if document_methods::WHITELISTED.contains(&method) || instance_attr {
        // STUB S-HTTP-17: method `Document` yang di-whitelist (`submit`, `cancel`, `rename`, ...) dan atribut
        // lain dijalankan lewat `doc.run_method` (M3, controller M6).
        return Err(FrappeError::not_implemented(format!(
            "execute_doc_method {method}"
        )));
    }
    Err(FrappeError::http_not_found(format!(
        "Method {method} not found"
    )))
}

pub fn register(reg: &mut karat_http::Registry) {
    v1::register(reg);
    v2::register(reg);
    write::register(reg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sbool_seperti_python() {
        assert_eq!(sbool(&json!("true")), json!(true));
        assert_eq!(sbool(&json!("TRUE")), json!(true));
        assert_eq!(sbool(&json!("1")), json!(true));
        assert_eq!(sbool(&json!("False")), json!(false));
        assert_eq!(sbool(&json!("0")), json!(false));
        assert_eq!(sbool(&json!("ya")), json!("ya"));
        assert_eq!(sbool(&json!(0)), json!(0));
        assert_eq!(sbool(&json!(null)), json!(null));
    }

    #[test]
    fn target_dan_pesan_not_found() {
        assert_eq!(
            DocTarget::from_json(json!({"a": 1})),
            DocTarget::Filters(json!({"a": 1}))
        );
        assert_eq!(
            DocTarget::from_json(json!("x")),
            DocTarget::Name(json!("x"))
        );
        assert_eq!(DocTarget::from_json(json!(5)), DocTarget::Name(json!(5)));
        let e = not_found("KT Simple", &json!({"title": "zzz", "qty": 1}));
        assert_eq!(e.message, "KT Simple {'title': 'zzz', 'qty': 1} not found");
        assert_eq!(e.doctype.as_deref(), Some("KT Simple"));
        assert_eq!(
            not_found("KT Simple", &json!(null)).message,
            "KT Simple None not found"
        );
        assert_eq!(
            not_found("KT Simple", &json!(123)).message,
            "KT Simple 123 not found"
        );
        assert!(
            document_methods::NOT_WHITELISTED
                .iter()
                .any(|(n, _)| *n == "get_title")
        );
        assert!(document_methods::WHITELISTED.contains(&"submit"));
    }
}
