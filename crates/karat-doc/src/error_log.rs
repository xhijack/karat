//! Error Log yang disisipkan Karat sendiri (K-2, M4-D18, DEV-37): `frappe/utils/error.py:log_error` dan controller
//! sempit `core/doctype/error_log/error_log.py:ErrorLog.validate`.
//!
//! Dipakai aksi massal Desk (`desk/doctype/bulk_update/bulk_update.py:_bulk_action`: `frappe.log_error("Bulk action
//! failed")` untuk dokumen yang gagal). `tabError Log` di skema frappe ber-engine MyISAM (snapshot fixture), jadi
//! barisnya tetap ada walau transaksi item itu di-rollback sesudahnya, sama dengan oracle.
//!
//! DEV-37: kolom `error` berisi teks error gaya Karat (bukan traceback Python), `fingerprint` kosong (upstream: sha1
//! frame traceback Python), `metadata` hanya bentuk `http_request` (`form_dict`, `method`, `path`, `referrer`,
//! `type`, `user`; `form_dict` lewat `sanitized_dict` seperti upstream; upstream untuk job: metadata job RQ di worker),
//! `trace_id` kosong.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::lifecycle;
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Error Log";

/// Pemakaian internal Error Log: hanya insert dari [`log_error`].
const INTERNAL_INSERT: &[Use] = &[Use::InternalInsert];

/// Event yang diklaim controller sempit (manifest: `onload`, `validate`; `onload` tetap D-4 S-DOC-12).
pub const EVENTS: &[Event] = &[Event::Validate];

/// Controller sempit Error Log (ADR 0004 varian D+).
pub struct ErrorLogController;

/// Daftarkan Error Log `Internal(InternalInsert)` dengan controller sempit di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.internal_with(DOCTYPE, INTERNAL_INSERT, Arc::new(ErrorLogController));
}

/// `str(x)` Python untuk nilai kolom (`None` -> `"None"`).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => crate::pyval::cstr(v),
    }
}

/// `ErrorLog.validate`: `method` dan `error` di-`str()`; `method` lebih dari 140 karakter dipindah ke awal `error`
/// lalu dipotong 140 karakter.
fn validate(st: &mut DocState) {
    let method = py_str(st.doc.get("method"));
    let error = py_str(st.doc.get("error"));
    let (method, error) = split_method(method, error);
    st.doc.set("method", Value::Str(method));
    st.doc.set("error", Value::Str(error));
}

/// Inti [`validate`] (panjang dalam code point, seperti `len(str)` Python).
fn split_method(method: String, error: String) -> (String, String) {
    if method.chars().count() > 140 {
        let error = format!("{method}\n{error}");
        let method = method.chars().take(140).collect();
        (method, error)
    } else {
        (method, error)
    }
}

impl DocController for ErrorLogController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Validate => validate(st),
                other => {
                    return Err(FrappeError::internal(format!(
                        "ErrorLogController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `utils/logger.py:sanitized_dict(form_dict)`: nilai setiap key top-level yang memuat (peka huruf) salah satu kata
/// blocklist diganti `"********"`; key bersarang tidak disentuh (review G3 A-2).
fn sanitized_dict(form_dict: &Map<String, Json>) -> Map<String, Json> {
    const BLOCKLIST: [&str; 6] = ["password", "passwd", "secret", "token", "key", "pwd"];
    form_dict
        .iter()
        .map(|(k, v)| {
            let v = if BLOCKLIST.iter().any(|kw| k.contains(kw)) {
                Json::String("********".into())
            } else {
                v.clone()
            };
            (k.clone(), v)
        })
        .collect()
}

/// `get_error_metadata()` jalur `http_request` (`frappe.as_json`: indent 1, key terurut); `form_dict` lewat
/// [`sanitized_dict`].
fn metadata(ctx: &Ctx) -> String {
    let mut m = Map::new();
    m.insert(
        "form_dict".into(),
        Json::Object(sanitized_dict(&ctx.form_dict)),
    );
    m.insert("method".into(), Json::String(ctx.request.method.clone()));
    m.insert("path".into(), Json::String(ctx.request.path.clone()));
    let referrer = ctx
        .request
        .headers
        .get("referer")
        .and_then(|v| v.to_str().ok())
        .map_or(Json::Null, |r| Json::String(r.to_owned()));
    m.insert("referrer".into(), referrer);
    m.insert("type".into(), Json::String("http_request".into()));
    m.insert("user".into(), Json::String(ctx.user.clone()));
    karat_core::json::as_json(&Json::Object(m))
}

/// `frappe.log_error(title)` dari dalam `except` (`utils/error.py:log_error`): `traceback` = galat yang ditangkap
/// (teks gaya Karat, DEV-37), `method` = judul, lalu `error_log.insert(ignore_permissions=True)`.
pub async fn log_error(ctx: &mut Ctx, title: &str, err: &FrappeError) -> FrappeResult<()> {
    let mut values = IndexMap::new();
    values.insert("error".to_owned(), Value::Str(err.to_string()));
    values.insert("method".to_owned(), Value::from(title));
    values.insert("reference_doctype".to_owned(), Value::Null);
    values.insert("reference_name".to_owned(), Value::Null);
    values.insert("trace_id".to_owned(), Value::Null);
    values.insert("metadata".to_owned(), Value::Str(metadata(ctx)));
    values.insert("fingerprint".to_owned(), Value::Null);
    let mut st = DocState::from_values(ctx, DOCTYPE, values).await?;
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert(ctx, &mut st).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_panjang_dipindah_ke_error() {
        let (m, e) = split_method("Bulk action failed".into(), "x".into());
        assert_eq!((m.as_str(), e.as_str()), ("Bulk action failed", "x"));
        let long = "é".repeat(141);
        let (m, e) = split_method(long.clone(), "err".into());
        assert_eq!(m.chars().count(), 140);
        assert_eq!(e, format!("{long}\nerr"));
        assert_eq!(py_str(None), "None");
        assert_eq!(py_str(Some(&Value::Int(5))), "5");
    }

    #[test]
    fn form_dict_disanitasi_seperti_logger_sanitized_dict() {
        let Json::Object(fd) = serde_json::json!({
            "action": "update",
            "new_password": "SuperSecret123",
            "api_secret": "apisecretXYZ",
            "csrf_token": "t",
            "api_key": "k",
            "user_pwd": "p",
            "passwd": "p",
            "API_SECRET": "huruf besar tidak dimasker",
            "data": {"password": "bersarang tidak dimasker"},
            "cmd": "frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs",
        }) else {
            unreachable!()
        };
        let out = sanitized_dict(&fd);
        let masked = Json::String("********".into());
        for k in [
            "new_password",
            "api_secret",
            "csrf_token",
            "api_key",
            "user_pwd",
            "passwd",
        ] {
            assert_eq!(out.get(k), Some(&masked), "{k}");
        }
        for k in ["action", "API_SECRET", "data", "cmd"] {
            assert_eq!(out.get(k), fd.get(k), "{k}");
        }
        let keys: Vec<&String> = out.keys().collect();
        assert_eq!(keys, fd.keys().collect::<Vec<_>>());
    }

    /// `log_error` lewat `doc_events["*"]["on_update"]` `clear_doctype_notifications` (Error Log di
    /// `notification_config.for_doctype` frappe): `delete_notification_count_for("Error Log")` menghapus kunci
    /// `notification_count:Error Log` site, tidak lagi D-4 (permintaan 1 S9, G3). Baris Error Log (MyISAM, tidak ikut
    /// rollback) dihapus lagi di akhir.
    #[tokio::test]
    async fn log_error_membersihkan_notification_count_db() {
        let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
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
            karat_core::RequestHead::for_test("POST", "/api/method/ping", &[]),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let key = "notification_count:Error Log";
        ctx.site.cache.set(key, &Json::from(3), None).await.unwrap();
        assert!(ctx.site.cache.exists(key).await.unwrap());
        let title = "g3-log-error-notification-count";
        let err = FrappeError::not_implemented("uji");
        let hasil = log_error(&mut ctx, title, &err).await;
        let n = karat_db::sql(
            &mut ctx.db,
            "DELETE FROM `tabError Log` WHERE `method` = ?",
            &[Value::from(title)],
        )
        .await;
        ctx.db.rollback_and_chain().await.unwrap();
        hasil.unwrap();
        n.unwrap();
        assert!(
            !ctx.site.cache.exists(key).await.unwrap(),
            "kunci notification_count:Error Log tidak dihapus"
        );
    }
}
