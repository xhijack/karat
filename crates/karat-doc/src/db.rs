//! Tulis dokumen ke tabel: port `model/document.py:Document.db_insert`, `db_update`, `_handle_hash_conflict`.
//! SQL dibangun `sea-query` (D-6); nama tabel dan kolom berasal dari `meta.get_valid_fields()` (FR-DB-4).

use crate::pyval;
use crate::serialize::{ValidDict, get_valid_dict};
use indexmap::IndexMap;
use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::Value as Json;

/// Nilai dokumen sebagai nilai bind sea-query. `bool` Python dikirim sebagai 0/1 (MySQLdb), list/dict tidak
/// didukung (upstream: escape repr Python yang biasanya gagal di MariaDB).
fn to_sea(v: &Value) -> FrappeResult<sea_query::Value> {
    use sea_query::Value as Q;
    Ok(match v {
        Value::Null => Q::String(None),
        Value::Int(i) => Q::BigInt(Some(*i)),
        Value::Float(f) => Q::Double(Some(*f)),
        Value::Str(s) => Q::String(Some(s.clone())),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => Q::String(Some(pyval::cstr(v))),
        Value::Json(Json::Bool(b)) => Q::Bool(Some(*b)),
        Value::Json(Json::String(s)) => Q::String(Some(s.clone())),
        Value::Json(Json::Null) => Q::String(None),
        Value::Json(Json::Number(n)) => match n.as_i64() {
            Some(i) => Q::BigInt(Some(i)),
            None => Q::Double(n.as_f64()),
        },
        Value::Json(_) => {
            // STUB S-DOC-07: list/dict sebagai nilai kolom.
            return Err(FrappeError::not_implemented(
                "nilai list/dict untuk kolom dokumen",
            ));
        }
    })
}

/// `get_valid_dict(convert_dates_to_str=True, ignore_nulls=doctype in DOCTYPES_FOR_DOCTYPE, ignore_virtual=True)`.
fn db_values(doc: &Document, meta: &DocMeta) -> FrappeResult<IndexMap<String, Value>> {
    get_valid_dict(
        doc,
        meta,
        ValidDict {
            convert_dates_to_str: true,
            ignore_nulls: karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&meta.name.as_str()),
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )
}

/// `frappe.db.is_primary_key_violation(e)`: MariaDB 1062 pada key `PRIMARY`.
fn is_primary_key_violation(e: &karat_db::DbError) -> bool {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => {
            d.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
                .is_some_and(|m| m.number() == 1062)
                && d.message().contains("PRIMARY")
        }
        _ => false,
    }
}

/// INSERT satu baris. `Ok(false)` bila nama sudah dipakai (PK) supaya pemanggil bisa menamai ulang.
async fn insert_row(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<bool> {
    let values = db_values(doc, meta)?;
    let mut stmt = Query::insert();
    stmt.into_table(Alias::new(karat_db::table_name(&meta.name)))
        .columns(values.keys().map(|k| Alias::new(k.as_str())));
    let exprs = values
        .values()
        .map(|v| to_sea(v).map(Expr::val))
        .collect::<FrappeResult<Vec<_>>>()?;
    stmt.values(exprs).map_err(FrappeError::internal)?;
    let (sql, params) = karat_db::qb::build(&stmt)?;
    match karat_db::execute(&mut ctx.db, &sql, &params).await {
        Ok(_) => Ok(true),
        Err(e) if is_primary_key_violation(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// `db_insert()` untuk autoname `hash` dengan `_handle_hash_conflict`: tabrakan PK -> `name = None`, nama baru,
/// coba lagi; percobaan ke-5 melempar error DB asli. Autoname lain: tabrakan PK -> `DuplicateEntryError`
/// (belum di-port, D-4).
pub async fn db_insert(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    let is_hash = meta.get_str("autoname") == Some("hash");
    let mut retry = 0;
    loop {
        if insert_row(ctx, doc, meta).await? {
            break;
        }
        if !is_hash {
            // STUB S-DOC-07: `DuplicateEntryError` "{doctype} {name} already exists".
            return Err(FrappeError::not_implemented(format!(
                "nama ganda {} {}",
                meta.name,
                doc.name().unwrap_or_default()
            )));
        }
        retry += 1;
        if retry >= 5 {
            return Err(FrappeError::internal(format!(
                "Duplicate entry for key 'PRIMARY' ({} {})",
                meta.name,
                doc.name().unwrap_or_default()
            )));
        }
        // `set_new_name(self)` di dalam `db_insert` (name = None).
        doc.set("name", Value::Null);
        crate::naming::set_new_name(ctx, doc, meta).await?;
    }
    doc.set("__islocal", Value::Json(Json::Bool(false)));
    Ok(())
}

/// `db_update()`: semua valid column kecuali `name`, `WHERE name = %s`.
pub async fn db_update(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    let mut values = db_values(doc, meta)?;
    let name = values
        .shift_remove("name")
        .map(|v| pyval::cstr(&v))
        .unwrap_or_default();
    let mut stmt = Query::update();
    stmt.table(Alias::new(karat_db::table_name(&meta.name)));
    for (k, v) in &values {
        stmt.value(Alias::new(k.as_str()), Expr::val(to_sea(v)?));
    }
    stmt.and_where(Expr::col(Alias::new("name")).eq(name));
    let (sql, params) = karat_db::qb::build(&stmt)?;
    karat_db::execute(&mut ctx.db, &sql, &params).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_kolom_urut_valid_fields() {
        let meta = crate::tests::kt_simple_meta();
        let mut doc = Document::new("KT Simple");
        doc.set("name", Value::from("abc"));
        doc.set("qty", Value::from("3"));
        doc.set("__islocal", Value::Int(1));
        let values = db_values(&doc, &meta).unwrap();
        let mut stmt = Query::insert();
        stmt.into_table(Alias::new("tabKT Simple"))
            .columns(values.keys().map(|k| Alias::new(k.as_str())));
        stmt.values(values.values().map(|v| Expr::val(to_sea(v).unwrap())))
            .unwrap();
        let (sql, params) = karat_db::qb::build(&stmt).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `tabKT Simple` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `title`, `qty`, `rate`, `amount`, `status`, `posting_date`, `user`, `notes`, `secret_note`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
        );
        assert_eq!(params[0], Value::from("abc"));
        assert_eq!(params[8], Value::Int(3));
        assert_eq!(params[9], Value::Float(0.0));
        assert_eq!(params[1], Value::Null);
    }

    #[test]
    fn bool_jadi_int() {
        let v = to_sea(&Value::Json(Json::Bool(true))).unwrap();
        assert_eq!(v, sea_query::Value::Bool(Some(true)));
        assert!(to_sea(&Value::Json(serde_json::json!([1]))).is_err());
    }
}
