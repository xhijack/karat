//! Tulis dokumen ke tabel: port `model/document.py:Document.db_insert`, `db_update`, `_handle_hash_conflict`,
//! `show_unique_validation_message`, `get_field_name_by_key_name`, `get_label_from_fieldname` (FR-DOC-3, M3-D9).
//! SQL dibangun `sea-query` (D-6); nama tabel dan kolom berasal dari `meta.get_valid_fields()` (FR-DB-4).

use crate::pyval;
use crate::serialize::{ValidDict, get_valid_dict};
use indexmap::IndexMap;
use karat_core::messages::MsgPrint;
use karat_core::pyrepr::{PyArg, py_repr_args};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use regex::Regex;
use sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::Value as Json;
use std::sync::LazyLock;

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

/// Error server MariaDB `(errno, pesan)` (`e.args`), None untuk error lain.
fn server_error(e: &karat_db::DbError) -> Option<(u16, String)> {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| (m.number(), m.message().to_owned())),
        _ => None,
    }
}

/// Klasifikasi error tulis `frappe.db.is_*` (`database/mariadb/mysqlclient.py` 79–104).
#[derive(Debug, Clone, PartialEq, Eq)]
enum WriteError {
    /// `is_primary_key_violation`: 1062 (`IntegrityError`) dan `PRIMARY` di pesan.
    PrimaryKey(String),
    /// `is_unique_key_violation`: 1062 dan `Duplicate` di pesan.
    UniqueKey(String),
    /// `is_data_too_long`: 1406.
    DataTooLong(String),
    Other,
}

fn classify(errno: u16, message: &str) -> WriteError {
    match errno {
        1062 if message.contains("PRIMARY") => WriteError::PrimaryKey(message.to_owned()),
        1062 if message.contains("Duplicate") => WriteError::UniqueKey(message.to_owned()),
        1406 => WriteError::DataTooLong(message.to_owned()),
        _ => WriteError::Other,
    }
}

/// `INSERT INTO `tab<dt>` (<kolom>) VALUES (...)` dari `get_valid_dict`.
fn insert_sql(
    meta: &DocMeta,
    values: &IndexMap<String, Value>,
) -> FrappeResult<(String, Vec<Value>)> {
    let mut stmt = Query::insert();
    stmt.into_table(Alias::new(karat_db::table_name(&meta.name)))
        .columns(values.keys().map(|k| Alias::new(k.as_str())));
    let exprs = values
        .values()
        .map(|v| to_sea(v).map(Expr::val))
        .collect::<FrappeResult<Vec<_>>>()?;
    stmt.values(exprs).map_err(FrappeError::internal)?;
    Ok(karat_db::qb::build(&stmt)?)
}

/// `self.name` sebagai objek Python untuk argumen exception.
fn name_arg(name: Option<&Value>) -> PyArg {
    match name {
        None | Some(Value::Null | Value::Json(Json::Null)) => PyArg::None,
        Some(Value::Int(i)) => PyArg::Int(i128::from(*i)),
        Some(Value::Json(j)) => PyArg::from_json(j),
        Some(other) => PyArg::from(pyval::cstr(other)),
    }
}

/// `str(Exc(self.doctype, self.name, e))` untuk `DuplicateEntryError`/`UniqueValidationError`: repr tuple dengan
/// `IntegrityError(errno, pesan)` (M3-D9).
fn exc_args(doc: &Document, errno: u16, message: &str) -> String {
    py_repr_args(&[
        PyArg::from(doc.doctype.as_str()),
        name_arg(doc.get("name")),
        PyArg::exc("IntegrityError", [PyArg::from(errno), PyArg::from(message)]),
    ])
}

/// `frappe.bold(x)` = `<strong>{x}</strong>` dengan `str(x)` Python.
fn bold_value(v: Option<&Value>) -> String {
    let text = match v {
        None | Some(Value::Null | Value::Json(Json::Null)) => "None".to_owned(),
        Some(other) => pyval::cstr(other),
    };
    format!("<strong>{text}</strong>")
}

/// `get_label_from_fieldname(fieldname)`: `df.label` bila field ada dan label truthy, selain itu None.
fn label_from_fieldname(meta: &DocMeta, fieldname: &str) -> Option<String> {
    meta.get_field(fieldname)
        .and_then(|df| df.get_str("label"))
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
}

/// `show_unique_validation_message(e)` (document.py 2973–2990): key name dari `str(e).split("'")[-2]`, kolom dari
/// `SHOW INDEX` (`get_field_name_by_key_name`; tanpa baris -> `IndexError` ditelan), msgprint polos
/// `"{label or fieldname} must be unique"`, lalu `UniqueValidationError(doctype, name, e)`.
async fn show_unique_validation_message(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    errno: u16,
    message: &str,
) -> FrappeError {
    let text = format!("({errno}, {})", karat_core::pystr::repr_str(message));
    let parts: Vec<&str> = text.split('\'').collect();
    let Some(key_name) = parts.len().checked_sub(2).and_then(|i| parts.get(i)) else {
        return FrappeError::new(ExcType::IndexError, "list index out of range");
    };
    let mut fieldname = (*key_name).to_owned();
    let query = format!(
        "SHOW INDEX FROM {} WHERE key_name=? AND Non_unique=0",
        karat_db::quote_ident(&karat_db::table_name(&meta.name))
    );
    match karat_db::sql(&mut ctx.db, &query, &[Value::from(fieldname.as_str())]).await {
        Ok(rows) => {
            if let Some(row) = rows.first() {
                // `[0].get("Column_name")`.
                fieldname = row
                    .get("Column_name")
                    .map(pyval::cstr)
                    .unwrap_or_else(|| "None".to_owned());
            }
        }
        Err(e) => return e.into(),
    }
    let label = label_from_fieldname(meta, &fieldname);
    if let Err(e) = ctx.msgprint(MsgPrint::new(format!(
        "{} must be unique",
        label.as_deref().unwrap_or(&fieldname)
    ))) {
        return e;
    }
    FrappeError::new(
        ExcType::UniqueValidationError,
        exc_args(doc, errno, message),
    )
}

/// `db_insert()` (document.py 2830–2918) tanpa `ignore_if_duplicate`.
pub async fn db_insert(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    db_insert_opts(ctx, doc, meta, false).await
}

/// `db_insert(ignore_if_duplicate)`: nama kosong -> `naming.set_new_name`; `creation` kosong -> `creation`,
/// `modified`, `owner`, `modified_by` diisi; INSERT `get_valid_dict`. Tabrakan PK: autoname `hash` (persis) ->
/// `_handle_hash_conflict` (nama baru, percobaan ke-5 melempar `IntegrityError` asli); lainnya -> msgprint
/// "Duplicate Name" merah tanpa `raise_exception` lalu `DuplicateEntryError` 409 (kecuali `ignore_if_duplicate`).
/// Unique lain -> `UniqueValidationError` 417. Error lain (termasuk 1406 `DataError`) dilempar apa adanya.
pub async fn db_insert_opts(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
    ignore_if_duplicate: bool,
) -> FrappeResult<()> {
    let is_hash = meta.get_str("autoname") == Some("hash");
    let mut retry_count = 0;
    loop {
        if !doc.get("name").is_some_and(pyval::truthy) {
            crate::naming::set_new_name(ctx, doc, meta).await?;
        }
        if !doc.get("creation").is_some_and(pyval::truthy) {
            let now = crate::defaults::now_str(ctx)?;
            doc.set("creation", Value::Str(now.clone()));
            doc.set("modified", Value::Str(now));
            doc.set("owner", Value::from(ctx.user.as_str()));
            doc.set("modified_by", Value::from(ctx.user.as_str()));
        }
        let values = db_values(doc, meta)?;
        let (sql, params) = insert_sql(meta, &values)?;
        let err = match karat_db::execute(&mut ctx.db, &sql, &params).await {
            Ok(_) => break,
            Err(e) => e,
        };
        let Some((errno, message)) = server_error(&err) else {
            return Err(err.into());
        };
        match classify(errno, &message) {
            WriteError::PrimaryKey(_) if is_hash => {
                retry_count += 1;
                if retry_count >= 5 {
                    return Err(err.into());
                }
                doc.set("name", Value::Null);
            }
            WriteError::PrimaryKey(_) if ignore_if_duplicate => break,
            WriteError::PrimaryKey(_) => {
                ctx.msgprint(
                    MsgPrint::new(format!(
                        "{} {} already exists",
                        doc.doctype,
                        bold_value(doc.get("name"))
                    ))
                    .title("Duplicate Name")
                    .indicator("red"),
                )?;
                return Err(FrappeError::new(
                    ExcType::DuplicateEntryError,
                    exc_args(doc, errno, &message),
                ));
            }
            WriteError::UniqueKey(_) => {
                return Err(show_unique_validation_message(ctx, doc, meta, errno, &message).await);
            }
            WriteError::DataTooLong(_) | WriteError::Other => return Err(err.into()),
        }
    }
    doc.set("__islocal", Value::Json(Json::Bool(false)));
    Ok(())
}

/// `re.search(r"column\s+'([^']+)'", e.args[1])` pada pesan 1406.
static TOO_LONG_COLUMN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"column\s+'([^']+)'").ok());

fn too_long_column(message: &str) -> Option<&str> {
    TOO_LONG_COLUMN
        .as_ref()?
        .captures(message)?
        .get(1)
        .map(|m| m.as_str())
}

/// `UPDATE tab<dt> SET <semua kolom valid kecuali name> WHERE name=%s [AND <kolom>=%s ...]`. Kolom dari
/// `get_valid_dict` (lihat [`db_values`]); `name` diikat `cstr(name)`, lalu filter tambahan berurutan.
pub(crate) fn update_sql(
    doc: &Document,
    meta: &DocMeta,
    extra: &[(&str, Value)],
) -> FrappeResult<(String, Vec<Value>)> {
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
    for (col, v) in extra {
        stmt.and_where(Expr::col(Alias::new(*col)).eq(Expr::val(to_sea(v)?)));
    }
    Ok(karat_db::qb::build(&stmt)?)
}

/// `db_update()` (document.py 2920–2963): semua kolom valid kecuali `name`, `WHERE name=%s`. Pemanggil menangani
/// cabang `__islocal`/tanpa nama (`db_insert`). 1406 dengan kolom dikenali -> `frappe.throw` "Value Too Long"
/// 417; unique -> `UniqueValidationError` 417; lainnya dilempar apa adanya.
pub async fn db_update(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    db_update_filtered(ctx, doc, meta, &[]).await
}

/// [`db_update`] dengan filter tambahan di `WHERE` (`AND <kolom> = ?`, urut `extra`). Dipakai UPDATE baris child
/// DEV-25 (`parent`, `parenttype`, `parentfield`): baris yang tidak cocok tidak berubah dan tidak dianggap error
/// (upstream juga tidak memeriksa `rowcount`); error tulis baris yang cocok dibentuk sama dengan `db_update`.
pub async fn db_update_filtered(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    extra: &[(&str, Value)],
) -> FrappeResult<()> {
    let (sql, params) = update_sql(doc, meta, extra)?;
    let err = match karat_db::execute(&mut ctx.db, &sql, &params).await {
        Ok(_) => return Ok(()),
        Err(e) => e,
    };
    let Some((errno, message)) = server_error(&err) else {
        return Err(err.into());
    };
    match classify(errno, &message) {
        WriteError::DataTooLong(_) => {
            if let Some(column) = too_long_column(&message) {
                let label = label_from_fieldname(meta, column);
                let label = bold_value(label.map(Value::Str).as_ref());
                let doctype = format!("<strong>{}</strong>", doc.doctype);
                return Err(ctx.throw_with(
                    MsgPrint::new(format!(
                        "The value of the field {label} is too long in the {doctype} document. To resolve this issue, please reduce the value length or change the {label} field Type to Long Text using customize form, and then try again."
                    ))
                    .raise(ExcType::ValidationError)
                    .indicator("red")
                    .title("Value Too Long"),
                ));
            }
            Err(err.into())
        }
        WriteError::UniqueKey(_) => {
            Err(show_unique_validation_message(ctx, doc, meta, errno, &message).await)
        }
        WriteError::PrimaryKey(_) | WriteError::Other => Err(err.into()),
    }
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

    /// `is_primary_key_violation`/`is_unique_key_violation`/`is_data_too_long` (mysqlclient.py 79-104).
    #[test]
    fn klasifikasi_error_tulis() {
        let pk = "Duplicate entry 'tree-a' for key 'PRIMARY'";
        assert_eq!(classify(1062, pk), WriteError::PrimaryKey(pk.into()));
        let uq = "Duplicate entry 'KT Parent 01' for key 'title'";
        assert_eq!(classify(1062, uq), WriteError::UniqueKey(uq.into()));
        assert_eq!(classify(1062, "lain"), WriteError::Other);
        let long = "Data too long for column 'summary' at row 1";
        assert_eq!(classify(1406, long), WriteError::DataTooLong(long.into()));
        assert_eq!(
            classify(1048, "Column 'x' cannot be null"),
            WriteError::Other
        );
        assert_eq!(too_long_column(long), Some("summary"));
        assert_eq!(
            too_long_column("Data too long for column  'a b' at row 1"),
            Some("a b")
        );
        assert_eq!(too_long_column("columnx 'a' column 'b'"), Some("b"));
        assert_eq!(too_long_column("Data too long"), None);
    }

    /// M3-D9 / gaps V5: `str(DuplicateEntryError(doctype, name, e))`.
    #[test]
    fn repr_argumen_exception() {
        let mut doc = Document::new("KT Submittable");
        doc.set("name", Value::from("KTS-00008-1"));
        assert_eq!(
            exc_args(
                &doc,
                1062,
                "Duplicate entry 'KTS-00008-1' for key 'PRIMARY'"
            ),
            "('KT Submittable', 'KTS-00008-1', IntegrityError(1062, \"Duplicate entry 'KTS-00008-1' for key 'PRIMARY'\"))"
        );
        doc.set("name", Value::Int(7));
        assert_eq!(
            exc_args(&doc, 1062, "Duplicate entry '7' for key 'PRIMARY'"),
            "('KT Submittable', 7, IntegrityError(1062, \"Duplicate entry '7' for key 'PRIMARY'\"))"
        );
        doc.set("name", Value::Null);
        assert!(exc_args(&doc, 1062, "x").starts_with("('KT Submittable', None, "));
        assert_eq!(bold_value(Some(&Value::from("a"))), "<strong>a</strong>");
        assert_eq!(bold_value(None), "<strong>None</strong>");
    }

    /// `db_update` = `WHERE name`; `db_update_filtered` menambah filter berurutan (bentuk sama dengan UPDATE DEV-25
    /// di `child.rs:update_sql`).
    #[test]
    fn update_dengan_filter() {
        let meta = crate::tests::kt_simple_meta();
        let mut doc = Document::new("KT Simple");
        doc.set("name", Value::from("abc"));
        doc.set("title", Value::from("t"));
        let (sql, params) = update_sql(&doc, &meta, &[]).unwrap();
        assert!(sql.starts_with("UPDATE `tabKT Simple` SET `owner` = ?, "));
        assert!(sql.ends_with("`secret_note` = ? WHERE `name` = ?"));
        assert_eq!(params.last(), Some(&Value::from("abc")));
        let n = params.len();
        let (sql, params) = update_sql(
            &doc,
            &meta,
            &[
                ("parent", Value::from("p")),
                ("parenttype", Value::from("KT Parent")),
                ("parentfield", Value::from("items")),
            ],
        )
        .unwrap();
        assert!(sql.ends_with(
            "WHERE `name` = ? AND `parent` = ? AND `parenttype` = ? AND `parentfield` = ?"
        ));
        assert_eq!(params.len(), n + 3);
        assert_eq!(
            &params[n - 1..],
            &[
                Value::from("abc"),
                Value::from("p"),
                Value::from("KT Parent"),
                Value::from("items")
            ]
        );
    }

    #[test]
    fn bool_jadi_int() {
        let v = to_sea(&Value::Json(Json::Bool(true))).unwrap();
        assert_eq!(v, sea_query::Value::Bool(Some(true)));
        assert!(to_sea(&Value::Json(serde_json::json!([1]))).is_err());
    }
}
