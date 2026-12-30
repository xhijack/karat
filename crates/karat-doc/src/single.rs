//! Writes a Single DocType to `tabSingles` (FR-DOC-1, docs/m3/lifecycle.md 2.14): `Document.update_single`
//! (`model/document.py` 1020–1035), called by `insert`/`_save` with `self.get_valid_dict()`.
//!
//! Upstream deletes all rows of the DocType and then INSERTs one row per key of the valid dict (order of
//! `meta.get_valid_fields()`: `name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, then the
//! fields), the values are sent as MySQLdb literals to the text column `value`. Karat's Single cache is dropped in this
//! process at the time of the write (`singles::invalidate`) and in all processes after commit or rollback
//! (after-commit/after-rollback queue, M2-D4/M3-D14).

use crate::DocState;
use crate::serialize::{ValidDict, get_valid_dict};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::cache::{CacheKind, Invalidation};
use karat_core::{Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// Bind value for the text column `tabSingles.value` equivalent to a MySQLdb literal: numbers and bools as numbers
/// (MariaDB turns them into text), dates/times as Python `str()`. Lists/dicts are resolved by `db::mysqldb_args` first
/// (a list of one element is flattened); any that still arrive here are an internal error.
pub fn single_value(v: &Value) -> FrappeResult<Value> {
    Ok(match v {
        Value::Null | Value::Json(Json::Null) => Value::Null,
        Value::Int(_) | Value::Float(_) | Value::Str(_) => v.clone(),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => Value::Str(crate::pyval::cstr(v)),
        Value::Json(Json::Bool(b)) => Value::Int(i64::from(*b)),
        Value::Json(Json::String(s)) => Value::Str(s.clone()),
        // u64 stays a JSON number: `karat_db::bind_value` binds it as BIGINT UNSIGNED (all digits intact in tabSingles,
        // like the MySQLdb literal; review finding L1e-01).
        Value::Json(Json::Number(n)) => match (n.as_i64(), n.is_u64()) {
            (Some(i), _) => Value::Int(i),
            (None, true) => v.clone(),
            (None, false) => Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        Value::Json(_) => {
            return Err(FrappeError::internal(
                "a list/dict value of a Single field reached bind without mysqldb_args",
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
        // Per field as upstream: a list/dict in the Nth field fails after the previous fields were written (the caller
        // rolls the transaction back).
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
    // `frappe.db.value_cache.pop(doctype)`; Karat: the Single cache of this process now, all processes after commit.
    karat_db::singles::invalidate(&ctx.site, &meta.name);
    invalidate_after_tx(ctx, &meta.name);
    Ok(())
}

/// Drop the L1 of the Single `doctype` after the transaction ends, on commit **and on rollback** (L5-02). Upstream
/// clears `frappe.db.value_cache` in `database/database.py:Database.commit` and `Database.rollback`, and
/// `model/document.py:clear_document_cache` registers `clear_in_redis` for `after_commit` and `after_rollback`. Karat's
/// L1 is shared by all requests of this process: a `singles::get` through a transaction that has written `tabSingles`
/// fills L1 with values that are not committed yet, which without the after-rollback invalidation would still be served
/// after that transaction is rolled back.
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
    fn mysqldb_literal_values() {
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
        // L1e-01: u64 stays a JSON number (bind_value: BIGINT UNSIGNED), not a float.
        assert_eq!(
            single_value(&Value::Json(json!(9_223_372_036_854_775_808_u64))).ok(),
            Some(Value::Json(json!(9_223_372_036_854_775_808_u64)))
        );
        // Lists/dicts were already flattened or rejected by `db::mysqldb_args`; what is left here is an internal error.
        assert!(single_value(&Value::Json(json!([1]))).is_err());
        let d = time::macros::date!(2026 - 12 - 08);
        assert_eq!(
            single_value(&Value::Date(d)).ok(),
            Some(Value::Str("2026-12-08".into()))
        );
    }
}
