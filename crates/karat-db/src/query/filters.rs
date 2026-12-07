//! Filter `WHERE` (`database/query.py`: `apply_filters`, `apply_or_filters`, `apply_list_filters`,
//! `apply_dict_filters`, `_build_criterion_for_simple_filter`, `_validate_and_prepare_filter_field`,
//! `_get_is_set_empty_value`, `_is_field_nullable`, `_get_ifnull_fallback`, `_should_apply_ifnull`;
//! `database/operator_map.py`: `func_in`, `func_not_in`, `func_between`, `func_is`).

use super::fields::{self, Dynamic};
use super::perm::{self, Permitted};
use super::py;
use super::{DEFAULT_FIELDS, OPTIONAL_FIELDS, QueryError, QueryMode, QueryResult};
use karat_core::meta::CHILD_TABLE_FIELDS;
use karat_core::{DocMeta, ExcType};
use sea_query::{BinOper, Condition, Expr, ExprTrait, Func, LikeExpr};
use serde_json::Value as Json;

/// Konteks filter satu query.
pub(crate) struct FilterCtx<'a> {
    pub doctype: &'a str,
    pub meta: &'a DocMeta,
    pub mode: QueryMode,
    /// `Some` bila permission diterapkan (Administrator), `None` untuk `ignore_permissions`.
    pub permitted: Option<&'a Permitted>,
}

/// Kunci `OPERATOR_MAP` (`database/operator_map.py`).
const OPERATOR_MAP: [&str; 21] = [
    "+", "=", "-", "!=", "<", ">", "<=", "=<", ">=", "=>", "/", "*", "in", "not in", "like",
    "ilike", "not like", "regex", "between", "is", "timespan",
];

/// `NESTED_SET_OPERATORS` (`database/utils.py:NestedSetHierarchy`).
const NESTED_SET_OPERATORS: [&str; 5] = [
    "ancestors of",
    "descendants of",
    "not ancestors of",
    "not descendants of",
    "descendants of (inclusive)",
];

/// Nilai kosong `is set`/`is not set` (`IS_SET_EMPTY_VALUES`).
#[derive(Debug, Clone, PartialEq)]
enum Empty {
    /// `None`: hanya NULL yang kosong (Date/Datetime).
    Null,
    Str(&'static str),
    Zero,
}

/// `frappe.model.meta.get_default_df(fieldname)`: fieldtype field standar.
fn default_df_fieldtype(fieldname: &str) -> Option<&'static str> {
    if !(DEFAULT_FIELDS.contains(&fieldname) || CHILD_TABLE_FIELDS.contains(&fieldname)) {
        return None;
    }
    Some(match fieldname {
        "creation" | "modified" => "Datetime",
        "idx" | "docstatus" => "Int",
        "owner" | "modified_by" => "Link",
        _ => "Data",
    })
}

impl FilterCtx<'_> {
    /// Fieldtype `meta.get_field(fieldname)` (DocType utama).
    fn df_fieldtype(&self, fieldname: &str) -> Option<&str> {
        self.meta.get_field(fieldname).map(|df| df.fieldtype())
    }

    /// `_get_is_set_empty_value(doctype, fieldname)`: `get_default_df(f) or meta.get_field(f)`.
    fn is_set_empty_value(&self, fieldname: &str) -> Empty {
        let ft = default_df_fieldtype(fieldname).or_else(|| self.df_fieldtype(fieldname));
        match ft {
            Some(
                "Currency" | "Int" | "Long Int" | "Float" | "Percent" | "Check" | "Rating"
                | "Duration",
            ) => Empty::Zero,
            Some("Time") => Empty::Str("00:00:00"),
            Some("Date" | "Datetime") => Empty::Null,
            _ => Empty::Str(""),
        }
    }

    /// `_is_field_nullable(doctype, fieldname)`. Upstream menganggap nullable bila meta belum ada di
    /// `client_cache`; Karat selalu membaca meta (hasil baris sama, gaps reportview §6.13).
    fn is_field_nullable(&self, fieldname: &str) -> bool {
        if matches!(fieldname, "name" | "modified" | "creation") {
            return false;
        }
        let Some(df) = self.meta.get_field(fieldname) else {
            return true;
        };
        if matches!(
            df.fieldtype(),
            "Check" | "Float" | "Int" | "Currency" | "Percent"
        ) {
            return false;
        }
        !df.truthy("not_nullable")
    }

    /// `_get_ifnull_fallback(doctype, fieldname)` sebagai nilai Python (`''` -> `""`, `0` -> int).
    fn ifnull_fallback(&self, fieldname: &str) -> Json {
        let ft = self
            .df_fieldtype(fieldname)
            .or_else(|| default_df_fieldtype(fieldname));
        match ft {
            Some("Date" | "Datetime") => Json::String("0001-01-01".into()),
            Some("Time") => Json::String("00:00:00".into()),
            Some("Float" | "Int" | "Currency" | "Percent" | "Check") => Json::from(0),
            _ => Json::String(String::new()),
        }
    }

    /// `_should_apply_ifnull(doctype, fieldname, operator, value)`.
    fn should_apply_ifnull(&self, fieldname: &str, op: &str, value: &Json) -> bool {
        if self.mode != QueryMode::Compat || !self.is_field_nullable(fieldname) || value.is_null() {
            return false;
        }
        if op == "like" || op == "is" {
            return false;
        }
        if op == "=" && py::truthy(value) {
            return false;
        }
        let is_datetime = matches!(self.df_fieldtype(fieldname), Some("Date" | "Datetime"));
        let is_cm = matches!(fieldname, "creation" | "modified");
        if (op == ">" || op == ">=") && (is_datetime || is_cm) {
            return false;
        }
        if op == "between" && (is_datetime || is_cm) {
            return false;
        }
        if op == "in" {
            return match value {
                Json::Array(items) => items.iter().any(|v| v.is_null() || v.as_str() == Some("")),
                _ => false,
            };
        }
        true
    }

    /// Cek kolom filter: `check_filter_field_permission` (Administrator) atau allowlist meta
    /// (`ignore_permissions`, FR-DB-4).
    fn check_filter_column(&self, fieldname: &str) -> QueryResult<()> {
        match self.permitted {
            Some(p) => perm::check_filter_field(self.meta, self.doctype, p, fieldname),
            None if perm::is_known_column(self.meta, fieldname) => Ok(()),
            None => Err(QueryError::UnknownColumn(
                fieldname.to_owned(),
                "where clause",
            )),
        }
    }

    /// `_validate_and_prepare_filter_field(field, doctype)`: nama kolom tabel utama.
    fn prepare_filter_field(&self, field: &Json, doctype: Option<&Json>) -> QueryResult<String> {
        let f = match field {
            Json::String(s) => s.as_str(),
            Json::Array(_) | Json::Object(_) => {
                return Err(QueryError::raise(
                    ExcType::TypeError,
                    format!(
                        "expected string or bytes-like object, got '{}'",
                        py::type_name(field)
                    ),
                ));
            }
            other => {
                return Err(QueryError::raise(
                    ExcType::TypeError,
                    format!(
                        "argument of type '{}' is not iterable",
                        py::type_name(other)
                    ),
                ));
            }
        };
        if f.contains('`') {
            if let Some((table_doctype, name)) = fields::parse_backtick_field(f)? {
                if table_doctype != self.doctype {
                    // STUB S-QUERY-02: kolom tabel lain (pypika menulisnya tanpa namespace).
                    return Err(QueryError::unsupported(format!(
                        "filter pada kolom tabel lain ({f})"
                    )));
                }
                self.check_filter_column(&name)?;
                return Ok(name);
            }
            return Err(QueryError::throw_titled(
                ExcType::ValidationError,
                format!("Filter fields have invalid backtick notation: {f}"),
                "Invalid Filter",
            ));
        }
        if f.contains('.') {
            return match fields::dynamic_parse(f, self.doctype, self.meta, false)? {
                Dynamic::None => Err(QueryError::throw_titled(
                    ExcType::ValidationError,
                    format!(
                        "Invalid filter field format: {f}. Use 'fieldname' or 'link_fieldname.target_fieldname'."
                    ),
                    "Invalid Filter",
                )),
                Dynamic::Child | Dynamic::Link => Err(QueryError::unsupported(format!(
                    "filter field link/child table ({f})"
                ))),
            };
        }
        if !fields::is_simple_field(f)? {
            return Err(QueryError::throw_titled(
                ExcType::ValidationError,
                format!(
                    "Invalid characters in fieldname: {f}. Only letters, numbers, and underscores are allowed."
                ),
                "Invalid Filter",
            ));
        }
        let doctype_given = doctype.filter(|d| py::truthy(d));
        if let Some(d) = doctype_given
            && d.as_str() != Some(self.doctype)
        {
            // STUB S-QUERY-02: filter `[child_doctype, field, op, value]` (join child) atau DocType lain.
            return Err(QueryError::unsupported(format!(
                "filter pada DocType lain ({})",
                py::str_of(d)
            )));
        }
        let standard = DEFAULT_FIELDS.contains(&f)
            || OPTIONAL_FIELDS.contains(&f)
            || CHILD_TABLE_FIELDS.contains(&f);
        if !super::is_query_core_doctype(self.doctype)
            && doctype_given.is_none()
            && !standard
            && !self.meta.has_field(f)
            && !self.meta.table_fields(true).is_empty()
        {
            // STUB S-QUERY-02: upstream mencari field di child table lalu menambah LEFT JOIN.
            return Err(QueryError::unsupported(format!(
                "filter field child table tanpa DocType ({f})"
            )));
        }
        self.check_filter_column(f)?;
        Ok(f.to_owned())
    }
}

/// `convert_to_value(o)`: bool -> int, dict -> `frappe.as_json(o)`.
fn convert_to_value(v: &Json) -> Json {
    match v {
        Json::Bool(b) => Json::from(i64::from(*b)),
        Json::Object(_) => Json::String(karat_core::json::as_json(v)),
        other => other.clone(),
    }
}

/// Satu nilai skalar menjadi nilai bind sea-query.
fn bind(v: &Json) -> QueryResult<sea_query::Value> {
    Ok(match v {
        Json::Null => sea_query::Value::String(None),
        Json::Bool(b) => sea_query::Value::BigInt(Some(i64::from(*b))),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                sea_query::Value::BigInt(Some(i))
            } else if let Some(u) = n.as_u64() {
                sea_query::Value::BigUnsigned(Some(u))
            } else {
                sea_query::Value::Double(n.as_f64())
            }
        }
        Json::String(s) => sea_query::Value::String(Some(s.clone())),
        Json::Array(_) | Json::Object(_) => {
            // STUB S-QUERY-02: list/dict bersarang sebagai nilai skalar (pypika menulis tuple/str).
            return Err(QueryError::unsupported(format!(
                "nilai filter {} untuk operator skalar",
                py::type_name(v)
            )));
        }
    })
}

/// Kriteria satu sisi kiri (`col` atau `IFNULL(col, fallback)`).
fn lhs(column: &str, ifnull: Option<&Json>) -> QueryResult<Expr> {
    let col = Expr::col(sea_query::Alias::new(column));
    Ok(match ifnull {
        Some(fb) => Expr::from(Func::if_null(col, Expr::val(bind(fb)?))),
        None => col,
    })
}

fn single(e: Expr) -> Condition {
    Condition::all().add(e)
}

/// Elemen list untuk `in`/`not in`: `str` dipecah koma, list apa adanya, selain itu tidak bisa diiterasi.
fn in_values(v: &Json) -> QueryResult<Vec<Json>> {
    match v {
        Json::String(s) => Ok(s.split(',').map(|p| Json::String(p.to_owned())).collect()),
        Json::Array(items) => Ok(items.clone()),
        other => Err(QueryError::raise(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py::type_name(other)),
        )),
    }
}

/// `func_in`: `None` menjadi `""`; bila ada `""`, tambah `OR col IS NULL`.
fn func_in(left: Expr, value: &Json) -> QueryResult<Condition> {
    let values: Vec<Json> = in_values(value)?
        .into_iter()
        .map(|v| {
            if v.is_null() {
                Json::String(String::new())
            } else {
                v
            }
        })
        .collect();
    let has_empty = values.iter().any(|v| v.as_str() == Some(""));
    let binds = values.iter().map(bind).collect::<QueryResult<Vec<_>>>()?;
    let isin = left.clone().is_in(binds.into_iter().map(Expr::val));
    Ok(if has_empty {
        Condition::any().add(isin).add(left.is_null())
    } else {
        single(isin)
    })
}

/// `func_not_in`.
fn func_not_in(left: Expr, value: &Json) -> QueryResult<Condition> {
    let values = match value {
        Json::String(_) | Json::Array(_) => in_values(value)?,
        other => {
            // STUB S-QUERY-02: pypika menulis `NOT IN <skalar>` (SQL tidak valid di MariaDB).
            return Err(QueryError::unsupported(format!(
                "operator not in dengan nilai {}",
                py::type_name(other)
            )));
        }
    };
    let binds = values.iter().map(bind).collect::<QueryResult<Vec<_>>>()?;
    Ok(single(left.is_not_in(binds.into_iter().map(Expr::val))))
}

/// `func_is(key, value, empty_value)`.
fn func_is(left: Expr, value: &Json, empty: &Empty) -> QueryResult<Condition> {
    let v = match value {
        Json::Null => String::new(),
        other => py::str_of(other),
    };
    let empty_expr = |e: &Empty| match e {
        Empty::Zero => Expr::val(0i64),
        Empty::Str(s) => Expr::val(*s),
        Empty::Null => Expr::val(sea_query::Value::String(None)),
    };
    match v.to_lowercase().as_str() {
        "set" => Ok(single(match empty {
            Empty::Null => left.is_not_null(),
            e => left.ne(empty_expr(e)),
        })),
        "not set" => Ok(match empty {
            Empty::Null => single(left.is_null()),
            e => Condition::any()
                .add(left.clone().is_null())
                .add(left.eq(empty_expr(e))),
        }),
        _ => Err(QueryError::raise(
            ExcType::ValueError,
            "`is` operator only supports `set` and `not set` as value",
        )),
    }
}

/// Bagian tanggal/waktu `convert_type_for_between_filters` untuk teks: `YYYY-MM-DD` (getdate) atau
/// `YYYY-MM-DD HH:MM[:SS[.ffffff]]` (get_datetime). Hasil berupa teks `str(datetime)` yang dibandingkan
/// MariaDB sebagai DATETIME.
fn between_bound(v: &Json, end_of_day: bool) -> QueryResult<Json> {
    let Json::String(s) = v else {
        // Nilai bukan teks dikembalikan apa adanya (bukan date/datetime).
        return Ok(v.clone());
    };
    let t = s.trim();
    let is_date = |d: &str| {
        let b = d.as_bytes();
        b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    };
    if t.contains(' ') {
        let (date, time) = t.split_once(' ').unwrap_or((t, ""));
        let time_ok = {
            let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
            let parts: Vec<&str> = hms.split(':').collect();
            (2..=3).contains(&parts.len())
                && parts
                    .iter()
                    .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_digit()))
                && frac.chars().all(|c| c.is_ascii_digit())
                && frac.len() <= 6
        };
        if is_date(date) && time_ok {
            return Ok(Json::String(t.to_owned()));
        }
    } else if is_date(t) {
        let time = if end_of_day {
            "23:59:59.999999"
        } else {
            "00:00:00"
        };
        return Ok(Json::String(format!("{t} {time}")));
    }
    // STUB S-QUERY-02: format tanggal lain (`dateutil.parser`) belum di-port.
    Err(QueryError::unsupported(format!(
        "nilai between {} (format tanggal di luar YYYY-MM-DD[ HH:MM[:SS[.f]]])",
        py::repr(v)
    )))
}

/// Pembungkus `apply_filters`: kriteria dikumpulkan (where = AND, or_filters = OR oleh pemanggil).
pub(crate) fn apply_filters(
    cx: &FilterCtx,
    filters: &Json,
    out: &mut Vec<Condition>,
) -> QueryResult<()> {
    match filters {
        Json::Null => Ok(()),
        v if py::is_filter_value(v) => apply_dict_filters(
            cx,
            [("name".to_owned(), convert_to_value(v))].into_iter(),
            out,
        ),
        Json::Object(map) => {
            apply_dict_filters(cx, map.iter().map(|(k, v)| (k.clone(), v.clone())), out)
        }
        Json::Array(list) => {
            if list.is_empty() {
                return Ok(());
            }
            // 1. Satu filter sederhana `[field, op, value]` atau `[doctype, field, op, value]`.
            if (list.len() == 3 || list.len() == 4)
                && let Some(op) = list[1].as_str()
                && OPERATOR_MAP.contains(&op.to_lowercase().as_str())
            {
                return apply_list_filter(cx, filters, list, out);
            }
            // 2. List nama -> `name IN (...)`.
            if list.iter().all(py::is_filter_value) {
                let names = Json::Array(list.iter().map(convert_to_value).collect());
                if let Some(c) =
                    build_criterion(cx, &Json::String("name".into()), &names, "in", None)?
                {
                    out.push(c);
                }
                return Ok(());
            }
            // 3. Struktur bersarang `[cond, "or", cond]` atau `[[cond, "and", cond]]`.
            let single_group = list.len() == 1
                && matches!(&list[0], Json::Array(inner)
                    if inner.len() >= 3
                        && inner[1].as_str().is_some_and(|s| matches!(s.to_lowercase().as_str(), "and" | "or")));
            let nested = single_group
                || (list.len() >= 2
                    && list[0].is_array()
                    && list.iter().skip(1).step_by(2).any(Json::is_string))
                || list[0].is_string();
            if nested {
                // STUB S-QUERY-02: `_parse_nested_filters`.
                return Err(QueryError::unsupported("filter bersarang (and/or)"));
            }
            for item in list {
                match item {
                    Json::Array(inner) => apply_list_filter(cx, item, inner, out)?,
                    Json::Object(_) => apply_filters(cx, item, out)?,
                    other => {
                        return Err(QueryError::raise(
                            ExcType::ValueError,
                            format!(
                                "Invalid item type in filter list: {}. Expected list, tuple, dict, or Criterion.",
                                py::type_name(other)
                            ),
                        ));
                    }
                }
            }
            Ok(())
        }
        other => Err(QueryError::raise(
            ExcType::ValueError,
            format!("Unsupported filters type: {}", py::type_name(other)),
        )),
    }
}

/// `apply_dict_filters`: value list/tuple dibongkar menjadi `(operator, value)`.
fn apply_dict_filters(
    cx: &FilterCtx,
    items: impl Iterator<Item = (String, Json)>,
    out: &mut Vec<Condition>,
) -> QueryResult<()> {
    for (field, value) in items {
        let (op, value) = match value {
            Json::Array(pair) if pair.len() == 2 => (pair[0].clone(), pair[1].clone()),
            Json::Array(pair) if pair.len() < 2 => {
                return Err(QueryError::raise(
                    ExcType::ValueError,
                    format!(
                        "not enough values to unpack (expected 2, got {})",
                        pair.len()
                    ),
                ));
            }
            Json::Array(pair) => {
                return Err(QueryError::raise(
                    ExcType::ValueError,
                    format!("too many values to unpack (expected 2, got {})", pair.len()),
                ));
            }
            other => (Json::String("=".into()), other),
        };
        if let Some(c) = build_criterion_json_op(cx, &Json::String(field), &value, &op, None)? {
            out.push(c);
        }
    }
    Ok(())
}

/// `apply_list_filters(filter)`.
fn apply_list_filter(
    cx: &FilterCtx,
    raw: &Json,
    list: &[Json],
    out: &mut Vec<Condition>,
) -> QueryResult<()> {
    let eq = Json::String("=".into());
    let c = match list {
        [field, value] => build_criterion_json_op(cx, field, value, &eq, None)?,
        [field, op, value] => build_criterion_json_op(cx, field, value, op, None)?,
        [doctype, field, op, value] | [doctype, field, op, value, _] => {
            build_criterion_json_op(cx, field, value, op, Some(doctype))?
        }
        _ => {
            return Err(QueryError::raise(
                ExcType::ValueError,
                format!("Unknown filter format: {}", py::repr(raw)),
            ));
        }
    };
    if let Some(c) = c {
        out.push(c);
    }
    Ok(())
}

/// Operator harus str: `operator.lower()` pada nilai lain melempar `AttributeError`.
fn build_criterion_json_op(
    cx: &FilterCtx,
    field: &Json,
    value: &Json,
    op: &Json,
    doctype: Option<&Json>,
) -> QueryResult<Option<Condition>> {
    let Json::String(op) = op else {
        return Err(QueryError::raise(
            ExcType::AttributeError,
            format!("'{}' object has no attribute 'lower'", py::type_name(op)),
        ));
    };
    build_criterion(cx, field, value, op, doctype)
}

/// `_build_criterion_for_simple_filter(field, value, operator, doctype)`.
fn build_criterion(
    cx: &FilterCtx,
    field: &Json,
    value: &Json,
    operator: &str,
    doctype: Option<&Json>,
) -> QueryResult<Option<Condition>> {
    let column = cx.prepare_filter_field(field, doctype)?;
    let mut value = convert_to_value(value);
    let mut op = operator.to_owned();
    let lower = |s: &str| s.to_lowercase();
    let field_str = field.as_str().unwrap_or("");
    let assign_like = matches!(field_str, "_assign" | "_liked_by");

    // `_assign`/`_liked_by` dengan `in`/`not in`: OR/AND dari kondisi per anggota.
    if assign_like && matches!(lower(&op).as_str(), "in" | "not in") && py::truthy(&value) {
        let values = in_values(&value)?;
        let members: Vec<&Json> = values.iter().filter(|v| py::truthy(v)).collect();
        if !members.is_empty() {
            let is_in = lower(&op) == "in";
            let member_op = if is_in { "=" } else { "!=" };
            let mut cond = if is_in {
                Condition::any()
            } else {
                Condition::all()
            };
            for m in &members {
                if let Some(c) = build_criterion(cx, field, m, member_op, doctype)? {
                    cond = cond.add(c);
                }
            }
            let empties: Vec<Json> = values.iter().filter(|v| !py::truthy(v)).cloned().collect();
            if !empties.is_empty()
                && let Some(c) = build_criterion(cx, field, &Json::Array(empties), &op, doctype)?
            {
                cond = cond.add(c);
            }
            return Ok(Some(cond));
        }
    }

    // `_assign`/`_liked_by` menyimpan list JSON: `=`/`!=` menjadi `like`/`not like` dengan pola ber-escape.
    let mut escape_like = false;
    if assign_like && (op == "=" || op == "!=") {
        op = if op == "=" { "like" } else { "not like" }.to_owned();
        if let Json::String(s) = &value
            && !s.is_empty()
        {
            let member = karat_core::json::py_json_dumps(&Json::String(s.clone()))
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_");
            value = Json::String(format!("%{member}%"));
            escape_like = true;
        }
    }

    let op_lower = lower(&op);
    if matches!(op_lower.as_str(), "timespan" | "previous" | "next") {
        // STUB S-QUERY-02: `get_date_range` butuh tanggal sistem dan pengaturan minggu/fiscal.
        return Err(QueryError::unsupported(format!(
            "operator filter {op_lower}"
        )));
    }

    if op_lower == "between" {
        match &value {
            Json::Array(pair) if pair.len() == 2 => {
                // `_apply_datetime_field_filter_conversion`: nama field diambil setelah titik terakhir.
                let field_name = field_str.rsplit('.').next().unwrap_or(field_str);
                let df_datetime = !super::is_query_core_doctype(cx.doctype)
                    && cx.df_fieldtype(field_name) == Some("Datetime");
                if matches!(field_name, "creation" | "modified") || df_datetime {
                    value = Json::Array(vec![
                        between_bound(&pair[0], false)?,
                        between_bound(&pair[1], true)?,
                    ]);
                }
            }
            Json::String(_) => {
                // STUB S-QUERY-02: `get_between_date_filter` (nilai teks memakai tanggal hari ini).
                return Err(QueryError::unsupported(
                    "operator between dengan nilai teks",
                ));
            }
            _ => {}
        }
    }

    if !py::truthy(&value) && value.is_array() {
        value = Json::Array(vec![Json::String(String::new())]);
    }
    if cx.mode == QueryMode::Compat
        && value.is_null()
        && matches!(op_lower.as_str(), "in" | "not in")
    {
        value = Json::Array(vec![Json::String(String::new())]);
    }

    if NESTED_SET_OPERATORS.contains(&op_lower.as_str()) {
        // STUB S-QUERY-02: `get_nested_set_hierarchy_result`.
        return Err(QueryError::unsupported(format!(
            "operator filter {op_lower}"
        )));
    }

    if op_lower == "is" {
        let empty = cx.is_set_empty_value(&column);
        return func_is(lhs(&column, None)?, &value, &empty).map(Some);
    }

    if !OPERATOR_MAP.contains(&op_lower.as_str()) {
        return Err(QueryError::raise(
            ExcType::KeyError,
            py::repr_str(&op_lower),
        ));
    }
    if matches!(op_lower.as_str(), "+" | "-" | "/" | "*" | "ilike" | "regex") {
        // STUB S-QUERY-02: operator aritmetika, `ilike` (Postgres), `regex`.
        return Err(QueryError::unsupported(format!(
            "operator filter {op_lower}"
        )));
    }

    let filter_field_name = field_str.rsplit('.').next().unwrap_or(field_str);

    if value.is_null() {
        let left = lhs(&column, None)?;
        return Ok(Some(if op_lower == "!=" {
            let fb = cx.ifnull_fallback(filter_field_name);
            single(left.ne(Expr::val(bind(&fb)?)))
        } else {
            single(left.is_null())
        }));
    }

    let mut ifnull = None;
    if cx.should_apply_ifnull(filter_field_name, &op_lower, &value) {
        let fb = cx.ifnull_fallback(filter_field_name);
        if fallback_eq(&fb, &value) {
            if op == "=" {
                let left = lhs(&column, None)?;
                return Ok(Some(
                    Condition::any()
                        .add(left.clone().is_null())
                        .add(left.eq(Expr::val(bind(&value)?))),
                ));
            } else if op == "!=" {
                return Ok(Some(single(
                    lhs(&column, None)?.ne(Expr::val(bind(&value)?)),
                )));
            }
        }
        if op_lower == "not in"
            && let Json::Array(items) = &value
            && items.iter().any(Json::is_null)
        {
            value = Json::Array(
                items
                    .iter()
                    .map(|v| if v.is_null() { fb.clone() } else { v.clone() })
                    .collect(),
            );
        }
        ifnull = Some(fb);
    }
    let left = lhs(&column, ifnull.as_ref())?;

    let cond = match op_lower.as_str() {
        "=" => single(left.eq(Expr::val(bind(&value)?))),
        "!=" => single(left.ne(Expr::val(bind(&value)?))),
        "<" => single(left.lt(Expr::val(bind(&value)?))),
        ">" => single(left.gt(Expr::val(bind(&value)?))),
        "<=" | "=<" => single(left.lte(Expr::val(bind(&value)?))),
        ">=" | "=>" => single(left.gte(Expr::val(bind(&value)?))),
        "in" => func_in(left, &value)?,
        "not in" => func_not_in(left, &value)?,
        "like" | "not like" => {
            let not = op_lower == "not like";
            let e = match (&value, escape_like) {
                (Json::String(p), true) => {
                    let like = LikeExpr::new(p.clone()).escape('!');
                    if not {
                        left.not_like(like)
                    } else {
                        left.like(like)
                    }
                }
                _ => left.binary(
                    if not { BinOper::NotLike } else { BinOper::Like },
                    Expr::val(bind(&value)?),
                ),
            };
            single(e)
        }
        "between" => match &value {
            Json::Array(pair) if pair.len() == 2 => {
                single(left.between(Expr::val(bind(&pair[0])?), Expr::val(bind(&pair[1])?)))
            }
            other => {
                // STUB S-QUERY-02: `key[slice(*value)]` untuk nilai selain pasangan.
                return Err(QueryError::unsupported(format!(
                    "operator between dengan nilai {}",
                    py::repr(other)
                )));
            }
        },
        other => {
            return Err(QueryError::unsupported(format!("operator filter {other}")));
        }
    };
    Ok(Some(cond))
}

/// `fallback_value == _value` (Python: `0 == 0.0`).
fn fallback_eq(fallback: &Json, value: &Json) -> bool {
    match (fallback, value) {
        (Json::String(a), Json::String(b)) => a == b,
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::perm::tests::kt_simple;
    use super::*;
    use crate::qb;
    use sea_query::{Alias, Query};
    use serde_json::json;

    /// SQL `WHERE` hasil filter terhadap meta KT Simple (Administrator, compat).
    fn sql(filters: Json, or_filters: Json) -> (String, Vec<karat_core::Value>) {
        let m = kt_simple();
        let p = perm::administrator(&m, "KT Simple");
        let cx = FilterCtx {
            doctype: "KT Simple",
            meta: &m,
            mode: QueryMode::Compat,
            permitted: Some(&p),
        };
        let mut and = Vec::new();
        apply_filters(&cx, &filters, &mut and).unwrap();
        let mut ors = Vec::new();
        apply_filters(&cx, &or_filters, &mut ors).unwrap();
        let mut q = Query::select();
        q.column(Alias::new("name"))
            .from(Alias::new("tabKT Simple"));
        for c in and {
            q.cond_where(c);
        }
        if !ors.is_empty() {
            let mut any = Condition::any();
            for c in ors {
                any = any.add(c);
            }
            q.cond_where(any);
        }
        let (s, v) = qb::build(&q).unwrap();
        (s.replace("SELECT `name` FROM `tabKT Simple` WHERE ", ""), v)
    }

    fn err(filters: Json) -> QueryError {
        let m = kt_simple();
        let p = perm::administrator(&m, "KT Simple");
        let cx = FilterCtx {
            doctype: "KT Simple",
            meta: &m,
            mode: QueryMode::Compat,
            permitted: Some(&p),
        };
        let mut out = Vec::new();
        match apply_filters(&cx, &filters, &mut out) {
            Err(e) => e,
            Ok(()) => panic!("tidak error: {filters}"),
        }
    }

    use karat_core::Value as V;

    #[test]
    fn bentuk_filter_setara() {
        let expect = ("`status` = ?".to_owned(), vec![V::from("Open")]);
        assert_eq!(
            sql(json!([["KT Simple", "status", "=", "Open"]]), json!(null)),
            expect
        );
        assert_eq!(sql(json!([["status", "=", "Open"]]), json!(null)), expect);
        assert_eq!(sql(json!({"status": "Open"}), json!(null)), expect);
        assert_eq!(sql(json!(["status", "=", "Open"]), json!(null)), expect);
        assert_eq!(sql(json!([["status", "Open"]]), json!(null)), expect);
        assert_eq!(
            sql(
                json!([["`tabKT Simple`.`status`", "=", "Open"]]),
                json!(null)
            )
            .0,
            "`status` = ?"
        );
    }

    #[test]
    fn ifnull_compat() {
        assert_eq!(
            sql(json!([["title", "=", ""]]), json!(null)),
            ("`title` IS NULL OR `title` = ?".into(), vec![V::from("")])
        );
        assert_eq!(
            sql(json!([["title", "!=", "x"]]), json!(null)),
            (
                "IFNULL(`title`, ?) <> ?".into(),
                vec![V::from(""), V::from("x")]
            )
        );
        assert_eq!(
            sql(json!([["title", "!=", ""]]), json!(null)).0,
            "`title` <> ?"
        );
        assert_eq!(sql(json!([["qty", "=", 0]]), json!(null)).0, "`qty` = ?");
        assert_eq!(
            sql(json!([["status", "not in", []]]), json!(null)),
            (
                "IFNULL(`status`, ?) NOT IN (?)".into(),
                vec![V::from(""), V::from("")]
            )
        );
        assert_eq!(
            sql(json!([["posting_date", "<", "2026-01-01"]]), json!(null)),
            (
                "IFNULL(`posting_date`, ?) < ?".into(),
                vec![V::from("0001-01-01"), V::from("2026-01-01")]
            )
        );
        assert_eq!(
            sql(json!([["posting_date", ">", "2026-01-01"]]), json!(null)).0,
            "`posting_date` > ?"
        );
        assert_eq!(
            sql(json!([["creation", ">", "2026-12-07"]]), json!(null)).0,
            "`creation` > ?"
        );
        assert_eq!(
            sql(json!([["title", "like", "%Alp%"]]), json!(null)).0,
            "`title` LIKE ?"
        );
        assert_eq!(
            sql(json!([["title", "not like", "A%"]]), json!(null)).0,
            "IFNULL(`title`, ?) NOT LIKE ?"
        );
    }

    #[test]
    fn in_dan_null() {
        assert_eq!(
            sql(json!([["name", "in", ["a", "b"]]]), json!(null)).0,
            "`name` IN (?, ?)"
        );
        assert_eq!(
            sql(json!([["name", "in", "a,b"]]), json!(null)).1,
            vec![V::from("a"), V::from("b")]
        );
        assert_eq!(
            sql(json!([["title", "in", ["a", null]]]), json!(null)).0,
            "IFNULL(`title`, ?) IN (?, ?) OR IFNULL(`title`, ?) IS NULL"
        );
        assert_eq!(
            sql(json!([["posting_date", "=", null]]), json!(null)).0,
            "`posting_date` IS NULL"
        );
        assert_eq!(
            sql(json!([["title", "!=", null]]), json!(null)),
            ("`title` <> ?".into(), vec![V::from("")])
        );
        assert_eq!(
            sql(json!(["kt-simple-seed-1", "kt-simple-seed-2"]), json!(null)).0,
            "`name` IN (?, ?)"
        );
        assert_eq!(sql(json!("x"), json!(null)).0, "`name` = ?");
        assert_eq!(sql(json!(0), json!(null)).1, vec![V::Int(0)]);
    }

    #[test]
    fn is_dan_between() {
        assert_eq!(
            sql(json!([["user", "is", "set"]]), json!(null)),
            ("`user` <> ?".into(), vec![V::from("")])
        );
        assert_eq!(
            sql(json!([["posting_date", "is", "not set"]]), json!(null)).0,
            "`posting_date` IS NULL"
        );
        assert_eq!(
            sql(json!([["qty", "is", "Not Set"]]), json!(null)),
            ("`qty` IS NULL OR `qty` = ?".into(), vec![V::Int(0)])
        );
        assert_eq!(
            sql(json!([["qty", "between", [1, 2]]]), json!(null)),
            ("`qty` BETWEEN ? AND ?".into(), vec![V::Int(1), V::Int(2)])
        );
        assert_eq!(
            sql(
                json!([["creation", "between", ["2026-12-07", "2026-12-07"]]]),
                json!(null)
            )
            .1,
            vec![
                V::from("2026-12-07 00:00:00"),
                V::from("2026-12-07 23:59:59.999999")
            ]
        );
        assert_eq!(
            sql(
                json!([["posting_date", "between", ["2026-01-01", "2026-12-31"]]]),
                json!(null)
            )
            .1,
            vec![V::from("2026-01-01"), V::from("2026-12-31")]
        );
    }

    #[test]
    fn or_filters_list_filter_desk() {
        assert_eq!(
            sql(
                json!({"status": "Open"}),
                json!([["user", "=", "Administrator"], ["user", "=", ""]])
            ),
            (
                "`status` = ? AND (`user` = ? OR (`user` IS NULL OR `user` = ?))".into(),
                vec![V::from("Open"), V::from("Administrator"), V::from("")]
            )
        );
    }

    #[test]
    fn assign_like_escape() {
        assert_eq!(
            sql(json!([["_assign", "=", "a_b@x.com"]]), json!(null)),
            (
                "`_assign` LIKE ? ESCAPE '!'".into(),
                vec![V::from("%\"a!_b@x.com\"%")]
            )
        );
        assert_eq!(
            sql(json!([["_assign", "in", ["a", ""]]]), json!(null)).0,
            "`_assign` LIKE ? ESCAPE '!' OR (IFNULL(`_assign`, ?) IN (?) OR IFNULL(`_assign`, ?) IS NULL)"
        );
    }

    #[test]
    fn error_seperti_upstream() {
        assert!(matches!(
            err(json!([["title", "is", "foo"]])),
            QueryError::Raise { exc: ExcType::ValueError, message }
                if message == "`is` operator only supports `set` and `not set` as value"
        ));
        assert!(matches!(
            err(json!([["title", "foo", "x"]])),
            QueryError::Raise { exc: ExcType::KeyError, message } if message == "'foo'"
        ));
        assert!(matches!(
            err(json!([["nope", "=", "x"]])),
            QueryError::Throw {
                exc: ExcType::PermissionError,
                ..
            }
        ));
        assert!(matches!(
            err(json!({"ti-tle": "x"})),
            QueryError::Throw {
                exc: ExcType::ValidationError,
                title: Some("Invalid Filter"),
                ..
            }
        ));
        assert!(matches!(
            err(json!([["a"]])),
            QueryError::Raise { exc: ExcType::ValueError, message } if message == "Unknown filter format: ['a']"
        ));
        assert!(matches!(
            err(json!({"title": ["=", "x", "y"]})),
            QueryError::Raise { exc: ExcType::ValueError, message }
                if message == "too many values to unpack (expected 2, got 3)"
        ));
        assert!(matches!(
            err(json!(1.5)),
            QueryError::Raise {
                exc: ExcType::ValueError,
                ..
            }
        ));
        assert!(matches!(
            err(json!([["title", "=", "a"], "or", ["title", "=", "b"]])),
            QueryError::Unsupported(_)
        ));
        assert!(matches!(
            err(json!([["creation", "timespan", "last week"]])),
            QueryError::Unsupported(_)
        ));
    }
}
