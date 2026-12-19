//! Utilitas `frappe.db` (FR-DB-6, FR-DB-7): `database/database.py:Database` `sql` (log error sintaks),
//! `get_value`, `get_values`, `get_values_from_single`, `get_singles_dict`, `get_single_value`, `exists`, `count`,
//! `a_row_exists`, `set_value`, `set_single_value`, `delete`, `_get_update_dict`, serta `value_cache` per transaksi
//! ([`karat_core::tx::ValueCache`]; savepoint ada di [`Tx`]).
//!
//! Query dibangun mesin [`super::get_query`] seperti `frappe.qb.get_query` (tanpa permission, mode qb) lalu
//! dijalankan [`super::exec::run`]. `Engine.get_query` upstream tidak mewajibkan meta DocType: `tabSingles` tidak
//! punya DocType, dan DocType yang tidak ada baru gagal di MariaDB (1146). Karena itu lingkungan dibungkus
//! [`Lenient`] yang memberi meta kosong untuk DocType tanpa meta (padanan `try: frappe.get_meta(...) except
//! DoesNotExistError: meta = None` di `_validate_and_prepare_filter_field`). Fungsi yang upstream-nya memanggil
//! `frappe.get_meta` tanpa `try` (`is_single_doctype`, `get_values_from_single`, `get_single_value`) tetap memakai
//! lingkungan asli sehingga DocType yang tidak ada menjadi `DoesNotExistError`.
//!
//! Pesan `debug` dan `Syntax error in query` masuk `log` milik pemanggil (padanan `frappe.local.debug_log`, lihat
//! [`super::exec`]).
//!
//! Di luar cakupan M2 (jalur tulis M3): `for_update`/`skip_locked`/`wait`, `run=False`, `bulk_update`, mode
//! `into` Engine selain `set_single_value`.

use super::ast::{Render, Select, TableRef};
use super::dates::format_datetime;
use super::dynamic::LinkAliases;
use super::engine::{DEFAULT_ORDER_BY, GetQuery, require_meta};
use super::env::{QueryEnv, QueryPermission};
use super::exec::{self, QueryOutput, RunOpts};
use super::filters::{self, FilterCtx};
use super::list::{DatabaseQuery, ExecuteArgs};
use super::mysqldb::{self, Clause};
use super::py;
use super::{Access, QueryError, QueryMode, QueryResult};
use crate::{Row, Tx};
use karat_core::cast::cast;
use karat_core::dateutil::ParseEnv;
use karat_core::model::{DOCTYPES_FOR_DOCTYPE, get_default_df};
use karat_core::{BoxFuture, DocMeta, ExcType, FrappeError, Message, Site, Value};
use sea_query::{Alias, Expr, Query};
use serde_json::Value as Json;
use std::sync::Arc;
use time::{PrimitiveDateTime, Weekday};

/// Nama tabel `tabSingles` tanpa awalan (`frappe.qb.get_query("Singles", ...)`).
const SINGLES: &str = "Singles";

/// [`QueryEnv`] yang memberi meta kosong untuk DocType tanpa meta (lihat dokumentasi modul). Selain itu
/// meneruskan ke lingkungan asli, tanpa permission (`frappe.qb.get_query`: `ignore_permissions=True`).
struct Lenient<'e> {
    inner: &'e mut dyn QueryEnv,
}

impl QueryEnv for Lenient<'_> {
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(async move {
            Ok(Some(match self.inner.meta(doctype).await? {
                Some(m) => m,
                None => Arc::new(DocMeta::new(doctype)),
            }))
        })
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        self.inner.table_columns(doctype)
    }

    fn tx(&mut self) -> &mut Tx {
        self.inner.tx()
    }

    fn session_user(&self) -> &str {
        self.inner.session_user()
    }

    fn now(&self) -> QueryResult<PrimitiveDateTime> {
        self.inner.now()
    }

    fn today(&self) -> QueryResult<time::Date> {
        self.inner.today()
    }

    fn first_day_of_week(&self) -> Weekday {
        self.inner.first_day_of_week()
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        None
    }

    fn log_message(&mut self, msg: Message) {
        self.inner.log_message(msg);
    }
}

/// Argumen `order_by` `get_value`/`get_values`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrderBy<'a> {
    /// `DefaultOrderBy` (sentinel, default): filter list -> urutan meta (`_apply_default_order_by`); filter lain
    /// -> `"creation"` (mode qb: `ORDER BY creation DESC`).
    #[default]
    Default,
    /// `order_by=None` atau teks kosong: tanpa `ORDER BY`.
    None,
    /// Teks `order_by` apa adanya (`"modified desc"`).
    By(&'a str),
}

/// Opsi `get_value`/`get_values` (selain `doctype`, `filters`, `fieldname`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ValuesOpts<'a> {
    /// `ignore`: kolom/tabel tidak ada (1054/1146) atau `Invalid DocType` -> `None` (bukan untuk filter list).
    pub ignore: bool,
    pub as_dict: bool,
    pub debug: bool,
    pub order_by: OrderBy<'a>,
    /// `update` (`r.update(update)` per baris dict; tidak dipakai cabang filter list, seperti upstream).
    pub update: Option<&'a Json>,
    /// `cache`: `value_cache[doctype][filters][fieldname]`, hanya bila `filters` str.
    pub cache: bool,
    pub pluck: bool,
    pub distinct: bool,
    /// `limit` (`get_value`: 1).
    pub limit: Option<i64>,
}

/// Hasil `get_values`.
#[derive(Debug, Clone, PartialEq)]
pub enum Values {
    /// `None` (DocType bukan Single tanpa filter, `ignore`, cabang `"*"` Single tanpa `as_dict`).
    None,
    /// `{}`: filter list yang kosong setelah `None` dibuang.
    EmptyDict,
    /// Baris query (`as_dict`, tuple, atau `pluck`) atau baris Single (`[]`, `[values]`, `[[...]]`).
    Rows(QueryOutput),
}

impl Values {
    /// `not result`.
    fn is_empty(&self) -> bool {
        match self {
            Values::None | Values::EmptyDict => true,
            Values::Rows(r) => r.is_empty(),
        }
    }
}

/// Hasil `get_value`: baris pertama `get_values`.
#[derive(Debug, Clone, PartialEq)]
pub enum OneValue {
    /// `as_dict` atau dict lebih dari satu kolom.
    Dict(Row),
    /// Tuple lebih dari satu kolom.
    Tuple(Vec<Value>),
    /// Satu kolom (atau nilai `pluck`).
    Scalar(Value),
}

impl OneValue {
    /// Nilai JSON respons.
    pub fn to_json(&self) -> Json {
        match self {
            OneValue::Dict(r) => {
                Json::Object(r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
            }
            OneValue::Tuple(v) => Json::Array(v.iter().map(Value::to_json).collect()),
            OneValue::Scalar(v) => v.to_json(),
        }
    }
}

/// Kunci `value_cache` (ruang nama terpisah per fungsi; upstream memakai satu `recursive_defaultdict`).
fn cache_key(kind: &str, parts: &[&str]) -> String {
    let mut k = String::from(kind);
    for p in parts {
        k.push('\u{1f}');
        k.push_str(p);
    }
    k
}

/// `frappe.db.sql(query, values)`: [`crate::sql`] plus `frappe.log("Syntax error in query:\n{query} {values}")`
/// untuk error sintaks MariaDB (1064, `Database.sql`). Deadlock, lock wait timeout, dan mode baca-saja
/// dipetakan saat error menjadi exception ([`FrappeError::from_db_error`]).
pub async fn sql(
    tx: &mut Tx,
    query: &str,
    params: &[Value],
    log: &mut Vec<String>,
) -> crate::Result<Vec<Row>> {
    let res = crate::sql(tx, query, params).await;
    if let Err(e) = &res {
        exec::log_syntax_error(e, query, params, log);
    }
    res
}

/// `is_single_doctype(doctype)` (`model/utils/__init__.py`): DocType inti -> False, selain itu
/// `frappe.get_meta(doctype).issingle` (DocType tidak ada -> `DoesNotExistError`).
pub async fn is_single_doctype(env: &mut dyn QueryEnv, doctype: &str) -> QueryResult<bool> {
    if DOCTYPES_FOR_DOCTYPE.contains(&doctype) {
        return Ok(false);
    }
    Ok(require_meta(env, doctype).await?.issingle())
}

/// `frappe.qb.get_query(table=doctype, fields=..., filters=..., order_by=..., distinct=..., limit=...)` lalu
/// `.run(...)`.
#[allow(clippy::too_many_arguments)]
async fn qb_run(
    env: &mut dyn QueryEnv,
    doctype: &str,
    fields: &Json,
    filters: Option<&Json>,
    order_by: Option<&Json>,
    distinct: bool,
    limit: Option<i64>,
    opts: &RunOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<QueryOutput> {
    filters::validate_doctype(doctype)?;
    let mut lenient = Lenient { inner: env };
    let mut q = GetQuery::new(doctype, fields);
    q.access = Access::Ignore;
    q.mode = QueryMode::Qb;
    q.filters = filters;
    q.order_by = Some(order_by.unwrap_or(&Json::Null));
    q.distinct = distinct;
    q.limit = limit.unwrap_or(0);
    let built = super::get_query(&q, &mut lenient).await?;
    exec::run(&built, &mut lenient, opts, log).await
}

/// `ignore` `get_values`: `is_missing_column(e) or is_table_missing(e) or str(e).startswith("Invalid DocType")`.
fn ignorable(e: &QueryError) -> bool {
    match e {
        QueryError::Db(db) => db.is_missing_table_or_column(),
        // Tiruan 1054 allowlist (FR-DB-4).
        QueryError::Frappe(f) => {
            f.exc == ExcType::OperationalError && f.message.starts_with("(1054, ")
        }
        QueryError::Throw { message, .. } => message.starts_with("Invalid DocType"),
        _ => false,
    }
}

/// `frappe.db.get_values(doctype, filters, fieldname, ignore, as_dict, debug, order_by, update, cache, ...)`.
///
/// `fieldname`: str (`"name"`, `"*"`, `"title"`) atau list (upstream mengubahnya menjadi tuple). `filters`:
/// `None`, str/int (nama), dict, atau list.
pub async fn get_values(
    env: &mut dyn QueryEnv,
    doctype: &str,
    filters: Option<&Json>,
    fieldname: &Json,
    opts: &ValuesOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<Values> {
    let key = match (opts.cache, filters) {
        (true, Some(Json::String(f))) => Some(cache_key(
            "values",
            &[doctype, f, &karat_core::json::as_json(fieldname)],
        )),
        _ => None,
    };
    if let Some(k) = &key
        && let Some(v) = env.tx().value_cache().get::<Values>(k)
    {
        return Ok((*v).clone());
    }
    let order_by = if opts.distinct {
        OrderBy::None
    } else {
        opts.order_by
    };
    let out = match filters {
        Some(Json::Array(list)) => {
            let kept: Vec<Json> = list.iter().filter(|f| !f.is_null()).cloned().collect();
            if kept.is_empty() {
                Values::EmptyDict
            } else {
                let order = match order_by {
                    OrderBy::Default => Some(Json::String(DEFAULT_ORDER_BY.into())),
                    OrderBy::None => None,
                    OrderBy::By(s) => Some(Json::String(s.into())),
                };
                let run = RunOpts {
                    as_dict: opts.as_dict,
                    pluck: opts.pluck,
                    update: None,
                    debug: opts.debug,
                };
                let filters = Json::Array(kept);
                Values::Rows(
                    qb_run(
                        env,
                        doctype,
                        fieldname,
                        Some(&filters),
                        order.as_ref(),
                        opts.distinct,
                        opts.limit,
                        &run,
                        log,
                    )
                    .await?,
                )
            }
        }
        Some(f) if f.as_str() != Some(doctype) || doctype == "DocType" => {
            // `order_by = "creation" if order_by == DefaultOrderBy else order_by` (hanya bila truthy).
            let order = match order_by {
                OrderBy::Default => Some(Json::String("creation".into())),
                OrderBy::None => None,
                OrderBy::By(s) => Some(Json::String(s.into())),
            };
            let run = RunOpts {
                as_dict: opts.as_dict || fieldname.as_str() == Some("*"),
                pluck: opts.pluck,
                update: opts.update,
                debug: opts.debug,
            };
            match qb_run(
                env,
                doctype,
                fieldname,
                Some(f),
                order.as_ref(),
                opts.distinct,
                opts.limit,
                &run,
                log,
            )
            .await
            {
                Ok(rows) => Values::Rows(rows),
                Err(e) if opts.ignore && ignorable(&e) => Values::None,
                Err(e) => return Err(e),
            }
        }
        _ => {
            if !is_single_doctype(env, doctype).await? {
                return Ok(Values::None);
            }
            let fields = match fieldname {
                Json::String(s) if s != "*" => SingleFields::List(std::slice::from_ref(fieldname)),
                Json::String(_) => SingleFields::Star,
                Json::Array(items) => SingleFields::Tuple(items),
                other => SingleFields::List(std::slice::from_ref(other)),
            };
            let so = SingleOpts {
                as_dict: opts.as_dict,
                debug: opts.debug,
                update: opts.update,
                pluck: opts.pluck,
                distinct: opts.distinct,
            };
            get_values_from_single(env, fields, filters, doctype, &so, log).await?
        }
    };
    if let Some(k) = key {
        env.tx().value_cache_mut().insert(k, out.clone());
    }
    Ok(out)
}

/// `type(x).__name__` untuk nilai baris.
fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        Value::Date(_) => "date",
        Value::Datetime(_) => "datetime",
        Value::Time(_) => "timedelta",
        Value::Json(j) => py::type_name(j),
    }
}

/// `frappe.db.get_value(...)` = `get_values(..., limit=1)` lalu baris pertama: dict bila `as_dict` atau lebih dari
/// satu kolom, selain itu kolom pertama (`row[0]`).
pub async fn get_value(
    env: &mut dyn QueryEnv,
    doctype: &str,
    filters: Option<&Json>,
    fieldname: &Json,
    opts: &ValuesOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<Option<OneValue>> {
    let opts = ValuesOpts {
        limit: Some(1),
        ..*opts
    };
    let result = get_values(env, doctype, filters, fieldname, &opts, log).await?;
    if result.is_empty() {
        return Ok(None);
    }
    let Values::Rows(rows) = result else {
        return Ok(None);
    };
    Ok(Some(match rows {
        QueryOutput::Dicts(mut r) => {
            let row = r.swap_remove(0);
            if opts.as_dict || row.len() > 1 {
                OneValue::Dict(row)
            } else {
                // `_dict[0]`.
                return Err(QueryError::raise(ExcType::KeyError, "0"));
            }
        }
        QueryOutput::Lists(mut r) => {
            let mut row = r.swap_remove(0);
            if opts.as_dict || row.len() > 1 {
                OneValue::Tuple(row)
            } else {
                OneValue::Scalar(row.pop().unwrap_or(Value::Null))
            }
        }
        // `pluck`: baris = nilai kolom pertama; `len(row)` hanya sah untuk str.
        QueryOutput::Pluck(mut r) => {
            let v = r.swap_remove(0);
            if opts.as_dict {
                return Ok(Some(OneValue::Scalar(v)));
            }
            match &v {
                Value::Str(s) if s.is_empty() => {
                    return Err(QueryError::raise(
                        ExcType::IndexError,
                        "string index out of range",
                    ));
                }
                Value::Str(_) => OneValue::Scalar(v),
                other => {
                    return Err(QueryError::raise(
                        ExcType::TypeError,
                        format!("object of type '{}' has no len()", value_type_name(other)),
                    ));
                }
            }
        }
    }))
}

/// Argumen `fields` `get_values_from_single`: `"*"`, list, atau tuple (list `fieldname` di `get_values`).
#[derive(Debug, Clone, Copy)]
pub enum SingleFields<'a> {
    Star,
    /// List Python (`frappe.client.get_value`, atau `[fieldname]` dari `get_values`).
    List(&'a [Json]),
    /// Tuple (`get_values` dengan `fieldname` list): cabang filter dict tanpa `as_dict` mengembalikan `None`.
    Tuple(&'a [Json]),
}

/// Opsi `get_values_from_single`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SingleOpts<'a> {
    pub as_dict: bool,
    pub debug: bool,
    pub update: Option<&'a Json>,
    pub pluck: bool,
    pub distinct: bool,
}

/// `values.get(key) != value` Python antara nilai Single (sudah `cast`) dan nilai filter JSON.
fn py_ne(v: Option<&Value>, j: &Json) -> bool {
    let eq = match (v, j) {
        (None | Some(Value::Null), Json::Null) => true,
        (Some(Value::Str(s)), Json::String(t)) => s == t,
        (Some(Value::Int(i)), Json::Number(n)) => n.as_f64() == Some(*i as f64),
        (Some(Value::Float(f)), Json::Number(n)) => n.as_f64() == Some(*f),
        (Some(Value::Int(i)), Json::Bool(b)) => *i == i64::from(*b),
        (Some(Value::Float(f)), Json::Bool(b)) => *f == f64::from(u8::from(*b)),
        (Some(Value::Json(a)), b) => a == b,
        _ => false,
    };
    !eq
}

/// `_cast(field, val)`: `meta.get_field(field) or get_default_df(field)`, lalu `cast(fieldtype, val)`.
fn cast_single(meta: &DocMeta, field: &str, val: Value) -> QueryResult<Value> {
    let fieldtype = match meta.get_field(field) {
        Some(df) => df.fieldtype().to_owned(),
        None => match get_default_df(field) {
            Some(d) => d.fieldtype.to_owned(),
            None => return Ok(val),
        },
    };
    cast_value(&fieldtype, &val)
}

/// `cast(fieldtype, value)` (`utils/data.py`); Date/Datetime/Time lewat `dateutil` dengan jam proses
/// ([`ParseEnv::process`]: `default` `parser.parse` = hari ini waktu lokal proses oracle, UTC; [`QueryEnv`] tidak
/// membawa jam UTC).
fn cast_value(fieldtype: &str, val: &Value) -> QueryResult<Value> {
    Ok(cast(fieldtype, val, &ParseEnv::process())?)
}

/// `frappe.db.get_values_from_single(fields, filters, doctype, as_dict, debug, update, pluck, distinct)`.
///
/// - `fields == "*"` atau `filters` dict: `get_singles_dict(cast=True)`; filter dict dicocokkan dengan `!=` Python
///   (tipe ketat: `{"enabled": "1"}` tidak cocok `1`) -> `[]`; `as_dict` -> seluruh Single (`[values]`, bukan
///   field yang diminta); list -> `[[values.get(f) ...]]`; selain itu (`"*"` atau tuple tanpa `as_dict`) `None`.
/// - Selain itu `SELECT field, value FROM tabSingles WHERE field IN (...) AND doctype=?` (urutan baris MariaDB),
///   nilai di-`cast`; `as_dict` -> `[r]` (field yang ada saja), selain itu `[[r.get(f) ...]]`.
pub async fn get_values_from_single(
    env: &mut dyn QueryEnv,
    fields: SingleFields<'_>,
    filters: Option<&Json>,
    doctype: &str,
    opts: &SingleOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<Values> {
    let meta = require_meta(env, doctype).await?;
    let filter_dict = filters.and_then(Json::as_object);
    if matches!(fields, SingleFields::Star) || filter_dict.is_some() {
        let values = get_singles_dict(env, doctype, true, opts.debug, log).await?;
        if let Some(fd) = filter_dict {
            for (k, v) in fd {
                if py_ne(values.get(k), v) {
                    return Ok(Values::Rows(QueryOutput::Lists(Vec::new())));
                }
            }
        }
        if opts.as_dict {
            let rows = if values.is_empty() {
                Vec::new()
            } else {
                vec![values]
            };
            return Ok(Values::Rows(QueryOutput::Dicts(rows)));
        }
        if let SingleFields::List(fs) = fields {
            let row = fs
                .iter()
                .map(|f| match f {
                    Json::String(s) => values.get(s).cloned().unwrap_or(Value::Null),
                    _ => Value::Null,
                })
                .collect();
            return Ok(Values::Rows(QueryOutput::Lists(vec![row])));
        }
        return Ok(Values::None);
    }
    let list: &[Json] = match fields {
        SingleFields::List(fs) | SingleFields::Tuple(fs) => fs,
        SingleFields::Star => &[],
    };
    let filters = serde_json::json!({"field": ["in", list], "doctype": doctype});
    let run = RunOpts {
        as_dict: false,
        pluck: opts.pluck,
        update: None,
        debug: opts.debug,
    };
    let fields_json = serde_json::json!(["field", "value"]);
    let r = qb_run(
        env,
        SINGLES,
        &fields_json,
        Some(&filters),
        None,
        opts.distinct,
        None,
        &run,
        log,
    )
    .await?;
    if r.is_empty() {
        return Ok(Values::Rows(QueryOutput::Lists(Vec::new())));
    }
    let pairs: Vec<Vec<Value>> = match r {
        QueryOutput::Lists(rows) => rows,
        QueryOutput::Dicts(rows) => rows
            .into_iter()
            .map(|r| r.into_values().collect())
            .collect(),
        // `pluck=True`: `_dict(<list nama field>)` memecah setiap str menjadi pasangan karakter (`"ab"` -> `a: b`);
        // panjang lain gagal seperti `dict()`.
        QueryOutput::Pluck(names) => {
            let mut out = Vec::new();
            for (i, n) in names.iter().enumerate() {
                let chars: Vec<char> = match n {
                    Value::Str(s) => s.chars().collect(),
                    other => {
                        return Err(QueryError::raise(
                            ExcType::TypeError,
                            format!(
                                "cannot convert dictionary update sequence element #{i} to a sequence ({})",
                                value_type_name(other)
                            ),
                        ));
                    }
                };
                if chars.len() != 2 {
                    return Err(QueryError::raise(
                        ExcType::ValueError,
                        format!(
                            "dictionary update sequence element #{i} has length {}; 2 is required",
                            chars.len()
                        ),
                    ));
                }
                out.push(chars.iter().map(|c| Value::Str(c.to_string())).collect());
            }
            out
        }
    };
    // `_dict(r)`: key pertama menentukan posisi, nilai terakhir menang.
    let mut r = Row::new();
    for row in pairs {
        let mut it = row.into_iter();
        let (Some(k), v) = (it.next(), it.next()) else {
            continue;
        };
        let key = match k {
            Value::Str(s) => s,
            other => py::str_of(&other.to_json()),
        };
        r.insert(key, v.unwrap_or(Value::Null));
    }
    for (k, v) in r.iter_mut() {
        *v = cast_single(&meta, k, std::mem::replace(v, Value::Null))?;
    }
    if let Some(u) = opts.update {
        exec::dict_update(&mut r, u)?;
    }
    if !opts.as_dict {
        let row = list
            .iter()
            .map(|f| match f {
                Json::String(s) => r.get(s).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            })
            .collect();
        return Ok(Values::Rows(QueryOutput::Lists(vec![row])));
    }
    Ok(Values::Rows(QueryOutput::Dicts(vec![r])))
}

/// `frappe.db.get_singles_dict(doctype, cast=...)`: `SELECT field, value FROM tabSingles WHERE doctype=?` dalam
/// urutan baris MariaDB (indeks `(doctype, field)`: alfabet field). Tanpa `cast` nilai mentah (teks/NULL);
/// dengan `cast` hanya field meta (`meta.get_field`, tanpa `get_default_df`: `docstatus`/`idx` tetap teks) yang
/// di-`cast`, dan DocType tanpa meta dikembalikan mentah.
pub async fn get_singles_dict(
    env: &mut dyn QueryEnv,
    doctype: &str,
    cast_values: bool,
    debug: bool,
    log: &mut Vec<String>,
) -> QueryResult<Row> {
    let filters = serde_json::json!({ "doctype": doctype });
    let fields = serde_json::json!(["field", "value"]);
    let run = RunOpts {
        as_dict: false,
        pluck: false,
        update: None,
        debug,
    };
    let QueryOutput::Lists(rows) = qb_run(
        env,
        SINGLES,
        &fields,
        Some(&filters),
        None,
        false,
        None,
        &run,
        log,
    )
    .await?
    else {
        return Ok(Row::new());
    };
    let meta = if cast_values {
        env.meta(doctype).await?
    } else {
        None
    };
    let mut out = Row::new();
    for row in rows {
        let mut it = row.into_iter();
        let (Some(k), v) = (it.next(), it.next()) else {
            continue;
        };
        let key = match k {
            Value::Str(s) => s,
            other => py::str_of(&other.to_json()),
        };
        let v = v.unwrap_or(Value::Null);
        let v = match meta.as_deref().and_then(|m| m.get_field(&key)) {
            Some(df) => cast_value(df.fieldtype(), &v)?,
            None => v,
        };
        out.insert(key, v);
    }
    Ok(out)
}

/// `frappe.db.get_single_value(doctype, fieldname, cache=True)`: `SELECT value FROM tabSingles WHERE doctype=?
/// AND field=?`, lalu `cast` menurut `meta.get_field(f) or get_default_df(f)`; field tidak dikenal -> 417
/// `Field <strong>f</strong> does not exist on <strong>dt</strong>`. Hasil disimpan `value_cache` transaksi.
pub async fn get_single_value(
    env: &mut dyn QueryEnv,
    doctype: &str,
    fieldname: &str,
    cache: bool,
    log: &mut Vec<String>,
) -> QueryResult<Value> {
    let key = cache_key("single", &[doctype, fieldname]);
    if cache && let Some(v) = env.tx().value_cache().get::<Value>(&key) {
        return Ok((*v).clone());
    }
    let filters = serde_json::json!({ "doctype": doctype, "field": fieldname });
    let fields = Json::String("value".into());
    let run = RunOpts {
        as_dict: false,
        pluck: false,
        update: None,
        debug: false,
    };
    let val = match qb_run(
        env,
        SINGLES,
        &fields,
        Some(&filters),
        None,
        false,
        None,
        &run,
        log,
    )
    .await?
    {
        QueryOutput::Lists(rows) => rows
            .into_iter()
            .next()
            .and_then(|r| r.into_iter().next())
            .unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let meta = require_meta(env, doctype).await?;
    let fieldtype = match meta.get_field(fieldname) {
        Some(df) => df.fieldtype().to_owned(),
        None => match get_default_df(fieldname) {
            Some(d) => d.fieldtype.to_owned(),
            None => {
                return Err(QueryError::throw(
                    ExcType::ValidationError,
                    format!(
                        "Field {} does not exist on {}",
                        super::bold(fieldname),
                        super::bold(doctype)
                    ),
                ));
            }
        },
    };
    let val = cast_value(&fieldtype, &val)?;
    if cache {
        env.tx().value_cache_mut().insert(key, val.clone());
    }
    Ok(val)
}

/// `frappe.db.exists(dt, dn, cache)`: `dt != "DocType" and dt == dn` -> `dn` (Single selalu ada); `dt` dict ->
/// `dt.pop("doctype")` dan sisanya filter; lalu `get_value(dt, dn, "name", ignore=True, order_by=None)`.
pub async fn exists(
    env: &mut dyn QueryEnv,
    dt: &Json,
    dn: Option<&Json>,
    cache: bool,
    log: &mut Vec<String>,
) -> QueryResult<Option<OneValue>> {
    if dt.as_str() != Some("DocType")
        && let Some(dn) = dn
        && dt == dn
    {
        return Ok(Some(OneValue::Scalar(exec::json_value(dn))));
    }
    let (doctype, filters) = match dt {
        Json::Object(m) => {
            let mut rest = m.clone();
            let Some(d) = rest.shift_remove("doctype") else {
                return Err(QueryError::raise(ExcType::KeyError, "'doctype'"));
            };
            (d, Some(Json::Object(rest)))
        }
        other => (other.clone(), dn.cloned()),
    };
    let Some(doctype) = doctype.as_str() else {
        return Err(QueryError::raise(
            ExcType::TypeError,
            format!(
                "expected string or bytes-like object, got '{}'",
                py::type_name(&doctype)
            ),
        ));
    };
    let opts = ValuesOpts {
        ignore: true,
        cache,
        order_by: OrderBy::None,
        ..ValuesOpts::default()
    };
    get_value(
        env,
        doctype,
        filters.as_ref(),
        &Json::String("name".into()),
        &opts,
        log,
    )
    .await
}

/// `frappe.db.count(dt, filters, distinct=True, cache)`: `SELECT DISTINCT COUNT(*) FROM tab<dt> WHERE ...`
/// (`DISTINCT` tidak berpengaruh); tanpa filter dan `cache` disimpan `value_cache[dt]["COUNT(*)"]`.
pub async fn count(
    env: &mut dyn QueryEnv,
    doctype: &str,
    filters: Option<&Json>,
    distinct: bool,
    cache: bool,
    log: &mut Vec<String>,
) -> QueryResult<Value> {
    let no_filters = !filters.is_some_and(py::truthy);
    let key = cache_key("count", &[doctype]);
    if cache
        && no_filters
        && let Some(v) = env.tx().value_cache().get::<Value>(&key)
    {
        return Ok((*v).clone());
    }
    // `fields=Count("*")` (satu fungsi pypika) = list satu field dict `COUNT`.
    let fields = serde_json::json!([{ "COUNT": "*" }]);
    let run = RunOpts {
        as_dict: false,
        pluck: false,
        update: None,
        debug: false,
    };
    let QueryOutput::Lists(rows) = qb_run(
        env, doctype, &fields, filters, None, distinct, None, &run, log,
    )
    .await?
    else {
        return Ok(Value::Null);
    };
    // `.run()[0][0]`.
    let v = rows
        .into_iter()
        .next()
        .and_then(|r| r.into_iter().next())
        .ok_or_else(|| QueryError::raise(ExcType::IndexError, "list index out of range"))?;
    if no_filters && cache {
        env.tx().value_cache_mut().insert(key, v.clone());
    }
    Ok(v)
}

/// `frappe.db.a_row_exists(doctype)` = `frappe.get_all(doctype, limit=1, order_by=None, as_list=True)` (truthy
/// bila ada baris).
pub async fn a_row_exists(env: &mut dyn QueryEnv, doctype: &str) -> QueryResult<bool> {
    // `frappe.get_all` = `get_list(..., ignore_permissions=True)`, `limit_page_length` 0 bila tidak diberikan
    // (seperti [`super::run_list`], tetapi hasil tuple `as_list`).
    let args = ExecuteArgs::new()
        .set("limit", Json::from(1))
        .set("order_by", Json::Null)
        .set("as_list", Json::Bool(true))
        .set("ignore_permissions", Json::Bool(true))
        .set("limit_page_length", Json::from(0));
    let mut log = Vec::new();
    let out = DatabaseQuery { doctype }
        .execute(env, &args, &mut log)
        .await?;
    Ok(!out.is_empty())
}

/// Opsi `set_value`/`set_single_value` (`_get_update_dict`).
#[derive(Debug, Clone, Copy)]
pub struct SetOpts<'a> {
    /// `modified` (default `frappe.utils.now()`).
    pub modified: Option<&'a str>,
    /// `modified_by` (default `frappe.session.user`).
    pub modified_by: Option<&'a str>,
    /// `update_modified` (default True).
    pub update_modified: bool,
}

impl Default for SetOpts<'_> {
    fn default() -> Self {
        Self {
            modified: None,
            modified_by: None,
            update_modified: true,
        }
    }
}

/// `Database._get_update_dict(fieldname, value, modified, modified_by, update_modified)`: `modified` dan
/// `modified_by` ditimpa di tempat atau ditambah di akhir.
fn update_dict(
    env: &mut dyn QueryEnv,
    values: &[(String, Value)],
    opts: &SetOpts<'_>,
) -> QueryResult<Vec<(String, Value)>> {
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut put = |k: &str, v: Value| match out.iter_mut().find(|(x, _)| x == k) {
        Some(slot) => slot.1 = v,
        None => out.push((k.to_owned(), v)),
    };
    for (k, v) in values {
        put(k, v.clone());
    }
    if opts.update_modified {
        let modified = match opts.modified {
            Some(m) if !m.is_empty() => m.to_owned(),
            _ => format_datetime(env.now()?),
        };
        let by = match opts.modified_by {
            Some(b) if !b.is_empty() => b.to_owned(),
            _ => env.session_user().to_owned(),
        };
        put("modified", Value::Str(modified));
        put("modified_by", Value::Str(by));
    }
    Ok(out)
}

/// Kolom `SET` dicocokkan ke kolom tabel sebelum SQL dikirim (FR-DB-4): tiruan 1054 `in 'SET'` (MariaDB 11.8
/// melaporkan `SET` sebelum `WHERE`).
fn check_set_columns(columns: Option<&[String]>, set: &[(String, Value)]) -> QueryResult<()> {
    let Some(cols) = columns else {
        return Ok(());
    };
    for (k, _) in set {
        if !cols.iter().any(|c| c.eq_ignore_ascii_case(k)) {
            return Err(mysqldb::unknown_column(k, Clause::Set));
        }
    }
    Ok(())
}

/// `frappe.qb.get_query(table, filters=..., update=True/delete=True)`: kriteria `WHERE` tabel utama (mode qb,
/// tanpa permission). Filter yang butuh join (link/child) tidak bisa dipakai `UPDATE`/`DELETE` satu tabel.
async fn where_for_write(
    env: &mut dyn QueryEnv,
    doctype: &str,
    filters: Option<&Json>,
) -> QueryResult<(Select, Option<Arc<Vec<String>>>)> {
    filters::validate_doctype(doctype)?;
    let mut lenient = Lenient { inner: env };
    let meta = require_meta(&mut lenient, doctype).await?;
    let table = TableRef::doctype(doctype);
    let mut sel = Select::new(doctype);
    let mut links = LinkAliases::default();
    let cx = FilterCtx {
        doctype,
        table: &table,
        meta: &meta,
        mode: QueryMode::Qb,
        apply_permissions: false,
        parent_doctype: None,
        reference_doctype: None,
        ignore_user_permissions: false,
    };
    filters::apply_where(&cx, &mut sel, &mut links, &mut lenient, filters, None).await?;
    if !sel.joins.is_empty() {
        // STUB S-QUERY-08: UPDATE/DELETE pypika dengan join filter link/child.
        return Err(QueryError::unsupported(
            "set_value/delete dengan filter link atau child (join)",
        ));
    }
    let columns = lenient.table_columns(doctype).await?;
    Ok((sel, columns))
}

/// Nilai `query.set(column, value)` / `insert(...)` sebagai bind (mysqlclient: str apa adanya, angka, `None` NULL,
/// tanggal `isoformat`).
fn set_value_expr(v: &Value) -> Expr {
    use sea_query::Value as Q;
    Expr::val(match v {
        Value::Null => Q::String(None),
        Value::Int(i) => Q::BigInt(Some(*i)),
        Value::Float(f) => Q::Double(Some(*f)),
        Value::Str(s) => Q::String(Some(s.clone())),
        other => Q::String(Some(py::str_of(&other.to_json()))),
    })
}

/// `frappe.db.set_value(dt, dn, field/dict, val, modified, modified_by, update_modified)`. `dn` `None` atau sama
/// dengan `dt` -> `set_single_value` bila Single, selain itu tanpa efek. Selain itu `UPDATE tab<dt> SET ... WHERE
/// <filters dn>` (`modified`/`modified_by` ikut bila `update_modified`). Upstream juga `clear_document_cache`:
/// Karat M2 tidak punya cache dokumen lintas request (M2-D4).
pub async fn set_value(
    env: &mut dyn QueryEnv,
    site: &Site,
    dt: &str,
    dn: Option<&Json>,
    values: &[(String, Value)],
    opts: &SetOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<()> {
    if dn.is_none_or(|d| d.is_null() || d.as_str() == Some(dt)) {
        if !is_single_doctype(env, dt).await? {
            return Ok(());
        }
        return set_single_value(env, site, dt, values, opts, log).await;
    }
    let to_update = update_dict(env, values, opts)?;
    let (sel, columns) = where_for_write(env, dt, dn).await?;
    check_set_columns(columns.as_deref().map(Vec::as_slice), &to_update)?;
    if let Some(cols) = &columns {
        let mut known = mysqldb::TableColumns::new();
        known.insert(sel.from.sql_name(), cols.clone());
        mysqldb::check_columns(&sel, &known)?;
    }
    let render = Render { ns: false };
    let mut stmt = Query::update();
    stmt.table(Alias::new(crate::table_name(dt)));
    for (k, v) in &to_update {
        stmt.value(Alias::new(k), set_value_expr(v));
    }
    for w in &sel.wheres {
        stmt.cond_where(render.cond(w));
    }
    let (q, params) = crate::qb::build(&stmt)?;
    execute(env.tx(), &q, &params, log).await?;
    Ok(())
}

/// `frappe.db.sql` untuk statement tulis (tanpa hasil): log error sintaks seperti [`sql`].
async fn execute(
    tx: &mut Tx,
    query: &str,
    params: &[Value],
    log: &mut Vec<String>,
) -> crate::Result<u64> {
    let res = crate::execute(tx, query, params).await;
    if let Err(e) = &res {
        exec::log_syntax_error(e, query, params, log);
    }
    res
}

/// `sbool(value)` untuk teks lalu tulisan mysqlclient: `"true"`/`"1"` -> `1`, `"false"`/`"0"` -> `0`.
fn sbool_value(v: &Value) -> Value {
    match v {
        Value::Str(s) => match s.to_lowercase().as_str() {
            "true" | "1" => Value::Int(1),
            "false" | "0" => Value::Int(0),
            _ => v.clone(),
        },
        other => other.clone(),
    }
}

/// `frappe.db.set_single_value(doctype, field/dict, value, modified, modified_by, update_modified)`: `DELETE FROM
/// tabSingles WHERE field IN (...) AND doctype=?` lalu `INSERT INTO tabSingles (doctype, field, value)` per field
/// (`sbool(value)`), lalu `clear_document_cache(doctype, doctype)`: L1 Single proses ini dibuang
/// ([`crate::singles::invalidate`]); proses lain dibersihkan pemanggil setelah commit
/// ([`crate::singles::clear_cache`], D-13).
pub async fn set_single_value(
    env: &mut dyn QueryEnv,
    site: &Site,
    doctype: &str,
    values: &[(String, Value)],
    opts: &SetOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<()> {
    let to_update = update_dict(env, values, opts)?;
    let fields: Vec<Json> = to_update
        .iter()
        .map(|(k, _)| Json::String(k.clone()))
        .collect();
    let filters = serde_json::json!({"field": ["in", fields], "doctype": doctype});
    delete(env, SINGLES, Some(&filters), log).await?;
    if !to_update.is_empty() {
        let mut stmt = Query::insert();
        stmt.into_table(Alias::new(crate::table_name(SINGLES)))
            .columns([
                Alias::new("doctype"),
                Alias::new("field"),
                Alias::new("value"),
            ]);
        for (k, v) in &to_update {
            stmt.values([
                Expr::val(doctype),
                Expr::val(k.as_str()),
                set_value_expr(&sbool_value(v)),
            ])
            .map_err(|e| QueryError::Frappe(FrappeError::internal(e)))?;
        }
        let (q, params) = crate::qb::build(&stmt)?;
        execute(env.tx(), &q, &params, log).await?;
    }
    crate::singles::invalidate(site, doctype);
    Ok(())
}

/// `frappe.db.delete(doctype, filters)`: `DELETE FROM tab<doctype> WHERE <filters>`; filter kosong menghapus semua
/// baris. Jumlah baris terhapus (upstream mengembalikan `()`).
pub async fn delete(
    env: &mut dyn QueryEnv,
    doctype: &str,
    filters: Option<&Json>,
    log: &mut Vec<String>,
) -> QueryResult<u64> {
    let (sel, columns) = where_for_write(env, doctype, filters).await?;
    if let Some(cols) = &columns {
        let mut known = mysqldb::TableColumns::new();
        known.insert(sel.from.sql_name(), cols.clone());
        mysqldb::check_columns(&sel, &known)?;
    }
    let render = Render { ns: false };
    let mut stmt = Query::delete();
    stmt.from_table(Alias::new(crate::table_name(doctype)));
    for w in &sel.wheres {
        stmt.cond_where(render.cond(w));
    }
    let (q, params) = crate::qb::build(&stmt)?;
    Ok(execute(env.tx(), &q, &params, log).await?)
}

#[cfg(test)]
mod tests;
