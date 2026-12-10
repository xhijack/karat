//! Tulis Single DocType ke `tabSingles` (FR-DOC-1, docs/m3/lifecycle.md 2.14): `Document.update_single`
//! (`model/document.py` 1020–1035), dipanggil `insert`/`_save` dengan `self.get_valid_dict()`.
//!
//! Upstream menghapus semua baris DocType itu lalu INSERT satu baris per key valid dict (urutan
//! `meta.get_valid_fields()`: `name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, lalu field),
//! nilai dikirim sebagai literal MySQLdb ke kolom teks `value`. Cache Single Karat dibuang di proses ini saat menulis
//! (`singles::invalidate`) dan di semua proses setelah commit atau rollback (antrean after-commit/after-rollback,
//! M2-D4/M3-D14).

use crate::DocState;
use crate::serialize::{ValidDict, get_valid_dict};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// Nilai bind untuk kolom teks `tabSingles.value` setara literal MySQLdb: angka dan bool sebagai angka (MariaDB
/// mengubahnya ke teks), tanggal/waktu sebagai `str()` Python. List/dict diselesaikan `db::mysqldb_args` lebih dulu
/// (list satu elemen diratakan); yang masih sampai ke sini kesalahan internal.
pub fn single_value(v: &Value) -> FrappeResult<Value> {
    Ok(match v {
        Value::Null | Value::Json(Json::Null) => Value::Null,
        Value::Int(_) | Value::Float(_) | Value::Str(_) => v.clone(),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => Value::Str(crate::pyval::cstr(v)),
        Value::Json(Json::Bool(b)) => Value::Int(i64::from(*b)),
        Value::Json(Json::String(s)) => Value::Str(s.clone()),
        // u64 tetap angka JSON: `karat_db::bind_value` mengikatnya BIGINT UNSIGNED (digit utuh di tabSingles, seperti
        // literal MySQLdb; temuan review L1e-01).
        Value::Json(Json::Number(n)) => match (n.as_i64(), n.is_u64()) {
            (Some(i), _) => Value::Int(i),
            (None, true) => v.clone(),
            (None, false) => Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        Value::Json(_) => {
            return Err(FrappeError::internal(
                "nilai list/dict field Single sampai ke bind tanpa mysqldb_args",
            ));
        }
    })
}

/// `Document.update_single(self.get_valid_dict())`.
pub async fn update_single(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    if meta.truthy("is_virtual") {
        return Ok(());
    }
    let values = get_valid_dict(&st.doc, &meta, ValidDict::default())?;
    let doctype = Value::from(meta.name.as_str());
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabSingles` WHERE `doctype` = ?",
        std::slice::from_ref(&doctype),
    )
    .await?;
    for (field, value) in &values {
        if field == "doctype" {
            continue;
        }
        // Per field seperti upstream: list/dict field ke-N gagal setelah field sebelumnya ditulis (transaksi
        // di-rollback oleh pemanggil).
        let args = [doctype.clone(), Value::Str(field.clone()), value.clone()];
        let mut checked =
            crate::db::mysqldb_args(&crate::db::Upstream::Single, &args, &mut ctx.debug_log)?;
        let value = single_value(&checked.pop().unwrap_or(Value::Null))?;
        karat_db::execute(
            &mut ctx.db,
            "insert into `tabSingles` (doctype, field, value) values (?, ?, ?)",
            &[doctype.clone(), Value::Str(field.clone()), value],
        )
        .await?;
    }
    // `frappe.db.value_cache.pop(doctype)`; Karat: cache Single proses ini sekarang, semua proses setelah commit.
    karat_db::singles::invalidate(&ctx.site, &meta.name);
    invalidate_after_tx(ctx, &meta.name);
    Ok(())
}

/// Buang L1 Single `doctype` setelah transaksi selesai, commit **maupun rollback** (L5-02). Upstream mengosongkan
/// `frappe.db.value_cache` di `database/database.py:Database.commit` dan `Database.rollback`, dan
/// `model/document.py:clear_document_cache` mendaftarkan `clear_in_redis` ke `after_commit` dan `after_rollback`.
/// L1 Karat dipakai bersama semua request proses ini: `singles::get` lewat transaksi yang sudah menulis `tabSingles`
/// mengisi L1 dengan nilai yang belum di-commit, yang tanpa invalidasi after-rollback tetap dilayani setelah
/// transaksi itu di-rollback.
pub(crate) fn invalidate_after_tx(ctx: &mut Ctx, doctype: &str) {
    let inv = Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, doctype));
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nilai_literal_mysqldb() {
        assert_eq!(single_value(&Value::Int(0)).ok(), Some(Value::Int(0)));
        assert_eq!(
            single_value(&Value::Json(json!(true))).ok(),
            Some(Value::Int(1))
        );
        assert_eq!(single_value(&Value::Null).ok(), Some(Value::Null));
        assert_eq!(
            single_value(&Value::Json(json!(2.5))).ok(),
            Some(Value::Float(2.5))
        );
        // L1e-01: u64 tetap angka JSON (bind_value: BIGINT UNSIGNED), bukan float.
        assert_eq!(
            single_value(&Value::Json(json!(9_223_372_036_854_775_808_u64))).ok(),
            Some(Value::Json(json!(9_223_372_036_854_775_808_u64)))
        );
        // List/dict sudah diratakan atau ditolak `db::mysqldb_args`; sisa di sini kesalahan internal.
        assert!(single_value(&Value::Json(json!([1]))).is_err());
        let d = time::macros::date!(2026 - 12 - 08);
        assert_eq!(
            single_value(&Value::Date(d)).ok(),
            Some(Value::Str("2026-12-08".into()))
        );
    }
}
