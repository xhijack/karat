//! Workspace widget data (FR-DESK-2/6, M4-D6 K-a, stage S5b N7): the number cards, charts, and Dashboard Settings
//! that Desk loads when a workspace with widgets is opened (docs/m4/boot.md 5.1 K-a).
//!
//! Upstream v16.63.1:
//!
//! - `desk/doctype/number_card/number_card.py`: `get_result`, `get_percentage_difference`,
//!   `calculate_previous_result`.
//! - `desk/doctype/dashboard_chart/dashboard_chart.py`: `get` (wrapped in `utils/dashboard.py:cache_source` and
//!   `generate_and_cache_results`), `get_chart_config`, `get_heatmap_chart_config`, `get_group_by_chart_config`,
//!   `get_aggregate_function`, `get_result`.
//! - `desk/doctype/dashboard_settings/dashboard_settings.py:create_dashboard_settings` (the body is in
//!   [`karat_doc::desk_widgets`]).
//! - `utils/dateutils.py` (`get_dates_from_timegrain`, `get_from_date_from_timespan`, `get_period`,
//!   `get_period_beginning`, `get_period_ending`) and `utils/data.py` (`add_to_date`, `getdate`, `get_datetime`,
//!   `get_first_day_of_week`, `get_last_day_of_week`, `get_first_day`, `get_last_day`, `get_quarter_start`,
//!   `get_quarter_ending`, `get_year_start`, `get_year_ending`, `format_date`),
//!   `locale.py:get_first_day_of_the_week`.
//!
//! `cache_source` reads the Redis key `chart-data:<chart>`, which v16.63.1 never writes, then enqueues
//! `frappe.utils.dashboard.update_last_synced_on` (`synced_on` = enqueue time) through the job queue (M5-D9 a, M5
//! S10): a direct enqueue with a `job_id` and `deduplicate` (a job that is still queued/running holds back the next
//! enqueue, real queue dedup), run by the worker.
//!
//! Parameter type validation (`typing_validations.py:transform_parameter_types`) runs here per parameter in
//! signature order, because some annotations (`datetime`, `float`, `Document`) have no equivalent
//! [`ParamType`]; missing mandatory parameters are checked after that, like the CPython binding.

use crate::search::translate::Translator;
use indexmap::IndexMap;
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::limits::CHART_POINTS;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::ast::{Dir, Selected, Term};
use karat_db::query::{Access, GetQuery, QueryMode, QueryOutput, dbutil, get_query, mysqldb};
use karat_doc::pyval;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json, json};
use time::{Date, Duration, Month, PrimitiveDateTime};

const GET_RESULT: &str = "frappe.desk.doctype.number_card.number_card.get_result";
const GET_PERCENTAGE_DIFFERENCE: &str =
    "frappe.desk.doctype.number_card.number_card.get_percentage_difference";
const CHART_GET: &str = "frappe.desk.doctype.dashboard_chart.dashboard_chart.get";
const CREATE_DASHBOARD_SETTINGS: &str =
    "frappe.desk.doctype.dashboard_settings.dashboard_settings.create_dashboard_settings";
const UPDATE_LAST_SYNCED_ON: &str = "frappe.utils.dashboard.update_last_synced_on";

// ---------------------------------------------------------------------------------------------------------------
// Python values
// ---------------------------------------------------------------------------------------------------------------

/// `type(x).__name__` for a JSON value.
fn type_name(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

fn attribute_error(type_name: &str, attr: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{type_name}' object has no attribute '{attr}'"),
    )
}

fn type_error(msg: impl Into<String>) -> FrappeError {
    FrappeError::new(ExcType::TypeError, msg)
}

/// An object read through attributes: a `frappe._dict` (from `parse_json`) or a `Document` (missing attribute =
/// None), or another value (`str`, `list`, ...; attribute -> `AttributeError`).
#[derive(Debug, Clone)]
enum Obj {
    Dict(IndexMap<String, Value>),
    Other(Json),
}

impl Obj {
    /// `frappe.parse_json(v)`, then attribute access.
    fn parse(v: &Json) -> FrappeResult<Self> {
        Ok(Self::from_parsed(karat_core::json::parse_json(v)?))
    }

    fn from_parsed(v: Json) -> Self {
        match v {
            Json::Object(m) => Obj::Dict(
                m.iter()
                    .map(|(k, v)| (k.clone(), pyval::from_json(v)))
                    .collect(),
            ),
            other => Obj::Other(other),
        }
    }

    fn from_doc(doc: &karat_core::Document) -> Self {
        let mut fields = doc.fields.clone();
        fields
            .entry("doctype".to_owned())
            .or_insert_with(|| Value::from(doc.doctype.as_str()));
        Obj::Dict(fields)
    }

    fn attr(&self, name: &str) -> FrappeResult<Value> {
        match self {
            Obj::Dict(m) => Ok(m.get(name).cloned().unwrap_or(Value::Null)),
            Obj::Other(j) => Err(attribute_error(type_name(j), name)),
        }
    }
}

/// `str(x)` Python.
fn py_str(v: &Value) -> String {
    karat_doc::validators::py_str(v)
}

/// The text if the value is `str`.
fn as_str(v: &Value) -> Option<&str> {
    pyval::as_str(v)
}

/// `{...}[key]` with a key that is not a member: `KeyError: <repr>`; list/dict -> unhashable `TypeError`.
fn key_error(key: &Value) -> FrappeError {
    let j = key.to_json();
    match &j {
        Json::Array(_) | Json::Object(_) => {
            let t = type_name(&j);
            type_error(format!(
                "cannot use '{t}' as a dict key (unhashable type: '{t}')"
            ))
        }
        Json::String(s) => FrappeError::new(ExcType::KeyError, karat_core::pyrepr::py_repr_str(s)),
        other => FrappeError::new(
            ExcType::KeyError,
            pyval::py_repr_json(other).unwrap_or_else(|| py_str(key)),
        ),
    }
}

/// The `float(x)` value of a widget computation with Python `int`/`float` semantics (initial 0 is `int`,
/// `+= flt(..)` is float).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn as_f64(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }

    fn to_json(self) -> Json {
        match self {
            Num::Int(i) => Json::from(i),
            Num::Float(f) => float_json(f),
        }
    }
}

fn float_json(f: f64) -> Json {
    serde_json::Number::from_f64(f).map_or(Json::Null, Json::Number)
}

/// `_(value)` (`translate.py:_`): key `as_unicode(value).strip()` (None -> `""`), the translation if there is one,
/// otherwise the original value.
fn tr_value(tr: &Translator, v: &Value) -> Json {
    if let Some(s) = as_str(v) {
        return Json::String(tr.tr(s));
    }
    let key = if v.is_null() {
        String::new()
    } else {
        py_str(v)
    };
    let t = tr.tr(&key);
    if t == key {
        v.to_json()
    } else {
        Json::String(t)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Parameter validation (`transform_parameter_types`)
// ---------------------------------------------------------------------------------------------------------------

fn frappe_type_error(method: &str, arg: &str, ty: &str, got: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::FrappeTypeError,
        format!(
            "Argument '{arg}' in '{method}' should be of type '{ty}' but got '{}' instead.",
            type_name(got)
        ),
    )
}

/// Validates one parameter of a [`ParamType`] through the registry binding (same pydantic coercion as other
/// methods).
fn check_typed(path: &str, p: Param, value: &Json) -> FrappeResult<Json> {
    let spec = MethodSpec::new(path, create_dashboard_settings).params(&[p]);
    let mut m = Map::new();
    m.insert(p.name.to_owned(), value.clone());
    let args = spec.bind(&m)?;
    Ok(args.get(p.name).cloned().unwrap_or(Json::Null))
}

/// `TypeError: f() missing N required positional argument(s): ...` (CPython `missing_arguments`).
fn missing_error(fn_name: &str, names: &[&str]) -> FrappeError {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    let list = match quoted.as_slice() {
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        [] => String::new(),
    };
    let plural = if names.len() == 1 { "" } else { "s" };
    type_error(format!(
        "{fn_name}() missing {} required positional argument{plural}: {list}",
        names.len()
    ))
}

/// pydantic lax-mode `datetime` from a number: Unix seconds (milliseconds if `|v| > 2e10`), UTC zone. mysqlclient
/// writes a datetime with a zone without the offset (`times.py:format_TIMESTAMP`), so its wall clock time is used.
fn pydantic_datetime(v: f64) -> Option<PrimitiveDateTime> {
    if !v.is_finite() {
        return None;
    }
    let secs = if v.abs() > 2e10 { v / 1000.0 } else { v };
    let whole = secs.floor();
    let micros = ((secs - whole) * 1_000_000.0).round();
    let base = time::OffsetDateTime::from_unix_timestamp(whole as i64).ok()?;
    let dt = base.checked_add(Duration::microseconds(micros as i64))?;
    Some(PrimitiveDateTime::new(dt.date(), dt.time()))
}

/// `str | datetime | date | None` (the card's `to_date`) or `str | datetime | None` (the chart's
/// `from_date`/`to_date`): `str` as it is, number -> UTC datetime, `None`; bool/list/dict are rejected.
fn check_datetime_arg(method: &str, arg: &str, ty: &str, value: &Json) -> FrappeResult<DateArg> {
    match value {
        Json::Null => Ok(DateArg::None),
        Json::String(s) => Ok(DateArg::Str(s.clone())),
        Json::Number(n) => n
            .as_f64()
            .and_then(pydantic_datetime)
            .map(DateArg::Datetime)
            .ok_or_else(|| frappe_type_error(method, arg, ty, value)),
        _ => Err(frappe_type_error(method, arg, ty, value)),
    }
}

/// `str | dict[str, Any] | Document` (the card's `doc`).
fn check_doc_arg(method: &str, value: &Json) -> FrappeResult<()> {
    if value.is_string() || value.is_object() {
        return Ok(());
    }
    Err(frappe_type_error(
        method,
        "doc",
        "str | dict[str, typing.Any] | frappe.model.document.Document",
        value,
    ))
}

const FILTERS_TYPE: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny]);

/// `float | int | str` (pydantic smart union: float/int/str as they are, bool lax -> float).
fn check_result_arg(value: &Json) -> FrappeResult<Json> {
    match value {
        Json::Number(_) | Json::String(_) => Ok(value.clone()),
        Json::Bool(b) => Ok(float_json(if *b { 1.0 } else { 0.0 })),
        _ => Err(frappe_type_error(
            GET_PERCENTAGE_DIFFERENCE,
            "result",
            "float | int | str",
            value,
        )),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Number Card
// ---------------------------------------------------------------------------------------------------------------

/// `sql_function_map[doc.function]`.
fn sql_function(function: &Value) -> FrappeResult<&'static str> {
    match as_str(function) {
        Some("Count") => Ok("COUNT"),
        Some("Sum") => Ok("SUM"),
        Some("Average") => Ok("AVG"),
        Some("Minimum") => Ok("MIN"),
        Some("Maximum") => Ok("MAX"),
        _ => Err(key_error(function)),
    }
}

/// `filters` after `parse_json` in the function body: a list (supports `append`), `frappe._dict` (`append` = None),
/// a plain dict from the argument, or another value.
#[derive(Debug, Clone)]
enum Filters {
    List(Vec<Json>),
    FrappeDict(Map<String, Json>),
    PlainDict(Map<String, Json>),
    Other(Json),
}

impl Filters {
    /// A `parse_json` value (dict -> `frappe._dict`).
    fn parsed(v: Json) -> Self {
        match v {
            Json::Array(a) => Filters::List(a),
            Json::Object(m) => Filters::FrappeDict(m),
            other => Filters::Other(other),
        }
    }

    /// An argument without `parse_json` (a dict stays a plain dict).
    fn raw(v: &Json) -> Self {
        match v {
            Json::Array(a) => Filters::List(a.clone()),
            Json::Object(m) => Filters::PlainDict(m.clone()),
            other => Filters::Other(other.clone()),
        }
    }

    /// `filters.append(item)`: a list grows; `frappe._dict.append` = None (`TypeError` when called);
    /// otherwise `AttributeError`. The attribute is looked up before the argument is evaluated, so `item` is lazy.
    fn append(&mut self, item: impl FnOnce() -> FrappeResult<Json>) -> FrappeResult<()> {
        match self {
            Filters::List(v) => {
                v.push(item()?);
                Ok(())
            }
            Filters::FrappeDict(_) => {
                item()?;
                Err(type_error("'NoneType' object is not callable"))
            }
            Filters::PlainDict(_) => Err(attribute_error("dict", "append")),
            Filters::Other(j) => Err(attribute_error(type_name(j), "append")),
        }
    }

    fn into_json(self) -> Json {
        match self {
            Filters::List(v) => Json::Array(v),
            Filters::FrappeDict(m) | Filters::PlainDict(m) => Json::Object(m),
            Filters::Other(j) => j,
        }
    }
}

/// The DocType name for `frappe.get_list(doctype)`: `str(x)` for a value that is not text (None ->
/// `DocType None not found`).
fn doctype_name(v: &Value) -> String {
    as_str(v).map_or_else(|| py_str(v), str::to_owned)
}

/// `number_card.py:get_result(doc, filters, to_date)` after type validation. `to_date` is already a filter value
/// (text as it is, or a datetime in mysqlclient form); None/`""` = no limit.
async fn card_result(
    ctx: &mut Ctx,
    doc: &Obj,
    filters: &Json,
    to_date: Option<Json>,
) -> FrappeResult<f64> {
    let function = sql_function(&doc.attr("function")?)?;
    let arg = if function == "COUNT" {
        Json::String("*".to_owned())
    } else {
        doc.attr("aggregate_function_based_on")?.to_json()
    };
    let mut field = Map::new();
    field.insert(function.to_owned(), arg);
    field.insert("as".to_owned(), Json::String("result".to_owned()));
    let mut filters = if !karat_core::pystr::truthy(filters) {
        Filters::List(Vec::new())
    } else if filters.is_string() {
        Filters::parsed(karat_core::json::parse_json(filters)?)
    } else {
        Filters::raw(filters)
    };
    if let Some(to_date) = to_date.filter(karat_core::pystr::truthy) {
        filters.append(|| {
            Ok(json!([
                doc.attr("document_type")?.to_json(),
                "creation",
                "<",
                to_date
            ]))
        })?;
    }
    let doctype = doctype_name(&doc.attr("document_type")?);
    let mut kwargs = Map::new();
    kwargs.insert("fields".into(), json!([field]));
    kwargs.insert("filters".into(), filters.into_json());
    kwargs.insert(
        "parent_doctype".into(),
        doc.attr("parent_document_type")?.to_json(),
    );
    kwargs.insert("order_by".into(), Json::Null);
    let res = crate::client::frappe_get_list(ctx, &doctype, kwargs).await?;
    let number = match res {
        QueryOutput::Dicts(rows) => rows
            .first()
            .map(|r| r.get("result").cloned().unwrap_or(Value::Null)),
        QueryOutput::Lists(rows) => rows.first().and_then(|r| r.first().cloned()),
        QueryOutput::Pluck(vals) => vals.first().cloned(),
    };
    Ok(karat_doc::num::flt(&number.unwrap_or(Value::Int(0))))
}

/// Validated card arguments.
struct CardArgs {
    doc: Json,
    filters: Json,
}

/// Validates `doc`, `filters` (signature order) and the third parameter through `third`, then checks for mandatory
/// arguments.
fn bind_card_args<T>(
    args: &Args,
    method: &str,
    fn_name: &str,
    third: (&str, bool),
    check_third: impl FnOnce(&Json) -> FrappeResult<T>,
) -> FrappeResult<(CardArgs, Option<T>)> {
    let doc = args.get("doc").cloned();
    if let Some(d) = &doc {
        if method == GET_RESULT {
            check_doc_arg(method, d)?;
        } else {
            check_typed(
                method,
                Param::required("doc", ParamType::Union(&[Atom::Str, Atom::DictStrAny])),
                d,
            )?;
        }
    }
    let filters = match args.get("filters") {
        Some(f) => Some(check_typed(
            method,
            Param::required("filters", FILTERS_TYPE),
            f,
        )?),
        None => None,
    };
    let third_val = match args.get(third.0) {
        Some(v) => Some(check_third(v)?),
        None => None,
    };
    let mut missing = Vec::new();
    if doc.is_none() {
        missing.push("doc");
    }
    if filters.is_none() {
        missing.push("filters");
    }
    if third.1 && third_val.is_none() {
        missing.push(third.0);
    }
    if !missing.is_empty() {
        return Err(missing_error(fn_name, &missing));
    }
    Ok((
        CardArgs {
            doc: doc.unwrap_or(Json::Null),
            filters: filters.unwrap_or(Json::Null),
        },
        third_val,
    ))
}

/// `@frappe.whitelist() get_result(doc, filters, to_date=None)`.
fn get_result<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let ty = "str | datetime.datetime | datetime.date | None";
        let (card, to_date) =
            bind_card_args(&args, GET_RESULT, "get_result", ("to_date", false), |v| {
                check_datetime_arg(GET_RESULT, "to_date", ty, v)
            })?;
        let doc = Obj::parse(&card.doc)?;
        let to_date = to_date.and_then(|d| d.filter_value());
        let n = card_result(ctx, &doc, &card.filters, to_date).await?;
        Ok(Some(float_json(n)))
    })
}

/// `@frappe.whitelist() get_percentage_difference(doc, filters, result)`.
fn get_percentage_difference<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let (card, result) = bind_card_args(
            &args,
            GET_PERCENTAGE_DIFFERENCE,
            "get_percentage_difference",
            ("result", true),
            check_result_arg,
        )?;
        let doc = Obj::parse(&card.doc)?;
        let result = karat_core::json::parse_json(&result.unwrap_or(Json::Null))?;
        let name = doc.attr("name")?;
        let loaded = if name.is_null() {
            None
        } else {
            karat_doc::load::get_doc_by(ctx, "Number Card", &name, false).await?
        };
        let Some(loaded) = loaded else {
            return Err(karat_doc::load::not_found(
                ctx,
                "Number Card",
                &py_str(&name),
            ));
        };
        let card_doc = Obj::from_doc(&loaded.doc);
        if !pyval::truthy(&card_doc.attr("show_percentage_stats")?) {
            return Ok(None);
        }
        let previous_date = previous_date(ctx, &card_doc.attr("stats_time_interval")?)?;
        let previous = card_result(
            ctx,
            &card_doc,
            &card.filters,
            Some(Json::String(previous_date)),
        )
        .await?;
        percentage_difference(&result, previous)
    })
}

/// `calculate_previous_result`: `add_to_date(frappe.utils.now(), days/weeks/months/years=-1)` as text
/// `%Y-%m-%d %H:%M:%S.%f`.
fn previous_date(ctx: &Ctx, interval: &Value) -> FrappeResult<String> {
    let now = ctx.now()?;
    let prev = match as_str(interval) {
        Some("Daily") => now.checked_sub(Duration::days(1)),
        Some("Weekly") => now.checked_sub(Duration::weeks(1)),
        Some("Monthly") => {
            add_months(now.date(), -1).map(|d| PrimitiveDateTime::new(d, now.time()))
        }
        _ => add_months(now.date(), -12).map(|d| PrimitiveDateTime::new(d, now.time())),
    }
    .ok_or_else(|| FrappeError::new(ExcType::OverflowError, "date value out of range"))?;
    Ok(datetime_str(&prev))
}

/// The final body of `get_percentage_difference`: `None` if the previous result is 0, `0` if equal, otherwise
/// `((result / previous_result) - 1) * 100.0`.
fn percentage_difference(result: &Json, previous: f64) -> FrappeResult<Option<Json>> {
    if previous == 0.0 {
        return Ok(None);
    }
    let r = match result {
        Json::Number(n) => n.as_f64(),
        Json::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    };
    let Some(r) = r else {
        return Err(type_error(format!(
            "unsupported operand type(s) for /: '{}' and 'float'",
            type_name(result)
        )));
    };
    if r == previous {
        return Ok(Some(Json::from(0)));
    }
    Ok(Some(float_json(((r / previous) - 1.0) * 100.0)))
}

// ---------------------------------------------------------------------------------------------------------------
// Dates (`utils/data.py`, `utils/dateutils.py`)
// ---------------------------------------------------------------------------------------------------------------

/// The Python date values that flow through `get`/`get_chart_config`.
#[derive(Debug, Clone, PartialEq)]
enum DateArg {
    None,
    Str(String),
    /// `datetime` (naive, or the wall clock of a datetime with a zone).
    Datetime(PrimitiveDateTime),
    Date(Date),
    /// Another value (from the client's chart dict).
    Other(Value),
}

impl DateArg {
    fn from_value(v: &Value) -> Self {
        match v {
            Value::Null | Value::Json(Json::Null) => DateArg::None,
            Value::Str(s) | Value::Json(Json::String(s)) => DateArg::Str(s.clone()),
            Value::Date(d) => DateArg::Date(*d),
            Value::Datetime(dt) => DateArg::Datetime(*dt),
            other => DateArg::Other(other.clone()),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            DateArg::None => false,
            DateArg::Str(s) => !s.is_empty(),
            DateArg::Datetime(_) | DateArg::Date(_) => true,
            DateArg::Other(v) => pyval::truthy(v),
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            DateArg::None => "NoneType",
            DateArg::Str(_) => "str",
            DateArg::Datetime(_) => "datetime.datetime",
            DateArg::Date(_) => "datetime.date",
            DateArg::Other(v) => pyval::py_type_name(v),
        }
    }

    /// A filter value as mysqlclient sends it (`format_TIMESTAMP`/`format_DATE`); text as it is.
    fn filter_value(&self) -> Option<Json> {
        match self {
            DateArg::None => None,
            DateArg::Str(s) => Some(Json::String(s.clone())),
            DateArg::Datetime(dt) => Some(Json::String(mysql_datetime(dt))),
            DateArg::Date(d) => Some(Json::String(karat_core::value::py_str_date(d))),
            DateArg::Other(v) => Some(v.to_json()),
        }
    }

    /// `x.strftime("%Y-%m-%d")`.
    fn strftime_date(&self) -> FrappeResult<String> {
        match self {
            DateArg::Datetime(dt) => Ok(karat_core::value::py_str_date(&dt.date())),
            DateArg::Date(d) => Ok(karat_core::value::py_str_date(d)),
            other => Err(attribute_error(other.type_name(), "strftime")),
        }
    }
}

/// `datetime.strftime("%Y-%m-%d %H:%M:%S.%f")` (`DATETIME_FORMAT`).
fn datetime_str(dt: &PrimitiveDateTime) -> String {
    format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        karat_core::value::py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.microsecond()
    )
}

/// `MySQLdb/times.py:format_TIMESTAMP`: microseconds only if not zero.
fn mysql_datetime(dt: &PrimitiveDateTime) -> String {
    let base = format!(
        "{} {:02}:{:02}:{:02}",
        karat_core::value::py_str_date(&dt.date()),
        dt.hour(),
        dt.minute(),
        dt.second()
    );
    if dt.microsecond() == 0 {
        base
    } else {
        format!("{base}.{:06}", dt.microsecond())
    }
}

/// `relativedelta(months=n)` on a date: year/month are shifted, the day is clipped to the end of the month.
fn add_months(d: Date, months: i32) -> Option<Date> {
    let total = d.year() * 12 + (i32::from(u8::from(d.month())) - 1) + months;
    let year = total.div_euclid(12);
    let month = Month::try_from(u8::try_from(total.rem_euclid(12) + 1).ok()?).ok()?;
    let day = d.day().min(month.length(year));
    Date::from_calendar_date(year, month, day).ok()
}

/// `relativedelta(years=y, months=m, days=n)`: years and months first (the day is clipped), then days.
fn add_delta(d: Date, years: i32, months: i32, days: i64) -> Option<Date> {
    add_months(d, years.checked_mul(12)?.checked_add(months)?)?.checked_add(Duration::days(days))
}

fn add_delta_dt(
    dt: PrimitiveDateTime,
    years: i32,
    months: i32,
    days: i64,
) -> Option<PrimitiveDateTime> {
    Some(PrimitiveDateTime::new(
        add_delta(dt.date(), years, months, days)?,
        dt.time(),
    ))
}

fn overflow() -> FrappeError {
    FrappeError::new(ExcType::OverflowError, "date value out of range")
}

/// Today's time and date in the System Settings time zone (`now_datetime()`).
fn now(ctx: &Ctx) -> FrappeResult<PrimitiveDateTime> {
    ctx.now()
}

/// `getdate(x)`: falsy -> today; datetime/date; text `date.fromisoformat`, then `dateutil.parser.parse(...).date()`
/// ([`karat_core::dateutil::data::getdate`]; broken text gives `ValidationError` "... is not a valid date
/// string."); the texts `0001-01-01...`/`0000-00-00...` and values that are not text -> None.
fn getdate(ctx: &Ctx, v: &DateArg) -> FrappeResult<Option<Date>> {
    if !v.truthy() {
        return Ok(Some(now(ctx)?.date()));
    }
    match v {
        DateArg::Datetime(dt) => Ok(Some(dt.date())),
        DateArg::Date(d) => Ok(Some(*d)),
        DateArg::Str(s) => karat_core::dateutil::data::getdate(
            s,
            &karat_core::dateutil::ParseEnv::from_clock(ctx.clock.as_ref()),
            false,
        ),
        DateArg::None | DateArg::Other(_) => Ok(None),
    }
}

/// `getdate(x)` whose result is used as a date (None -> `TypeError` of the next operation).
fn getdate_some(ctx: &Ctx, v: &DateArg, op: &str) -> FrappeResult<Date> {
    getdate(ctx, v)?.ok_or_else(|| {
        type_error(format!(
            "'{op}' not supported between instances of 'datetime.date' and 'NoneType'"
        ))
    })
}

/// `get_datetime(x)`.
fn get_datetime(ctx: &Ctx, v: &DateArg) -> FrappeResult<DateArg> {
    match v {
        DateArg::None => Ok(DateArg::Datetime(now(ctx)?)),
        DateArg::Datetime(_) => Ok(v.clone()),
        DateArg::Date(d) => Ok(DateArg::Datetime(d.midnight())),
        DateArg::Str(s) => Ok(
            match karat_doc::validate::get_datetime(&Value::Str(s.clone()))? {
                Some(karat_doc::validate::PyDatetime::Naive(dt))
                | Some(karat_doc::validate::PyDatetime::Aware(dt, _)) => DateArg::Datetime(dt),
                None => DateArg::None,
            },
        ),
        DateArg::Other(o) => Ok(match karat_doc::validate::get_datetime(o)? {
            Some(karat_doc::validate::PyDatetime::Naive(dt))
            | Some(karat_doc::validate::PyDatetime::Aware(dt, _)) => DateArg::Datetime(dt),
            None => DateArg::None,
        }),
    }
}

/// `add_to_date(date, years, months, days, as_datetime=True)` (`get_from_date_from_timespan`).
fn add_to_date(
    ctx: &Ctx,
    v: &DateArg,
    years: i32,
    months: i32,
    days: i64,
) -> FrappeResult<DateArg> {
    let unsupported = |t: &str| {
        type_error(format!(
            "unsupported operand type(s) for +: '{t}' and 'relativedelta'"
        ))
    };
    match v {
        DateArg::None => {
            let dt = now(ctx)?;
            Ok(DateArg::Datetime(
                add_delta_dt(dt, years, months, days).ok_or_else(overflow)?,
            ))
        }
        DateArg::Datetime(dt) => Ok(DateArg::Datetime(
            add_delta_dt(*dt, years, months, days).ok_or_else(overflow)?,
        )),
        DateArg::Date(d) => Ok(DateArg::Date(
            add_delta(*d, years, months, days).ok_or_else(overflow)?,
        )),
        DateArg::Str(_) => match get_datetime(ctx, v)? {
            DateArg::Datetime(dt) => {
                let dt = add_delta_dt(dt, years, months, days).ok_or_else(overflow)?;
                Ok(DateArg::Str(datetime_str(&dt)))
            }
            other => Err(unsupported(other.type_name())),
        },
        DateArg::Other(o) => Err(unsupported(pyval::py_type_name(o))),
    }
}

/// Week start index (`get_start_of_week_index`, Sunday = 0), read once per request.
struct Week {
    start: Option<u8>,
}

impl Week {
    fn new() -> Self {
        Self { start: None }
    }

    /// `Weekday[get_first_day_of_the_week()].value`: the field `first_day_of_the_week` of the request language's
    /// Language, then `frappe.db.get_default`, then `Sunday`.
    async fn start(&mut self, ctx: &mut Ctx) -> FrappeResult<u8> {
        if let Some(s) = self.start {
            return Ok(s);
        }
        let lang = ctx.lang.clone();
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `first_day_of_the_week` from `tabLanguage` where `name` = ?",
            &[Value::from(lang.as_str())],
        )
        .await?;
        let Some(row) = rows.first() else {
            return Err(FrappeError::new(
                ExcType::DoesNotExistError,
                format!("Language {lang} not found"),
            ));
        };
        let mut day = row
            .get("first_day_of_the_week")
            .and_then(as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if day.is_none() {
            let rows = karat_db::sql(
                &mut ctx.db,
                "select `defvalue` from `tabDefaultValue` where `parent` = '__default' and `defkey` = ? \
                 order by `creation` limit 1",
                &[Value::from("first_day_of_the_week")],
            )
            .await?;
            day = rows
                .first()
                .and_then(|r| r.get("defvalue"))
                .and_then(as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        let day = day.unwrap_or_else(|| "Sunday".to_owned());
        let idx = weekday_index(&day).ok_or_else(|| {
            FrappeError::new(ExcType::KeyError, karat_core::pyrepr::py_repr_str(&day))
        })?;
        self.start = Some(idx);
        Ok(idx)
    }
}

fn weekday_index(name: &str) -> Option<u8> {
    Some(match name {
        "Sunday" => 0,
        "Monday" => 1,
        "Tuesday" => 2,
        "Wednesday" => 3,
        "Thursday" => 4,
        "Friday" => 5,
        "Saturday" => 6,
        _ => return None,
    })
}

/// `get_first_day_of_week(dt)` with week start index `start`.
fn first_day_of_week(d: Date, start: u8) -> Option<Date> {
    let current = d.weekday().number_days_from_sunday();
    let offset = if current >= start {
        current - start
    } else {
        7 - (start - current)
    };
    d.checked_sub(Duration::days(i64::from(offset)))
}

fn last_day_of_week(d: Date, start: u8) -> Option<Date> {
    first_day_of_week(d, start)?.checked_add(Duration::days(6))
}

fn first_day_of_month(d: Date) -> Date {
    d.replace_day(1).unwrap_or(d)
}

fn last_day_of_month(d: Date) -> Date {
    let last = d.month().length(d.year());
    d.replace_day(last).unwrap_or(d)
}

fn quarter_start(d: Date) -> Option<Date> {
    let q = (u8::from(d.month()) - 1) / 3;
    Date::from_calendar_date(d.year(), Month::try_from(q * 3 + 1).ok()?, 1).ok()
}

fn quarter_ending(d: Date) -> Option<Date> {
    for m in [3u8, 6, 9, 12] {
        let end = last_day_of_month(
            Date::from_calendar_date(d.year(), Month::try_from(m).ok()?, 1).ok()?,
        );
        if d <= end {
            return Some(end);
        }
    }
    Some(d)
}

fn year_start(d: Date) -> Option<Date> {
    Date::from_calendar_date(d.year(), Month::January, 1).ok()
}

fn year_ending(d: Date) -> Option<Date> {
    Date::from_calendar_date(d.year(), Month::December, 31).ok()
}

/// The `timegrain` values that `get_period_beginning`/`get_period_ending` know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grain {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

impl Grain {
    /// `{...}[timegrain]`: anything but the five names -> `KeyError`.
    fn parse(v: &Value) -> FrappeResult<Self> {
        Ok(match as_str(v) {
            Some("Daily") => Grain::Daily,
            Some("Weekly") => Grain::Weekly,
            Some("Monthly") => Grain::Monthly,
            Some("Quarterly") => Grain::Quarterly,
            Some("Yearly") => Grain::Yearly,
            _ => return Err(key_error(v)),
        })
    }

    fn beginning(self, d: Date, week: u8) -> Option<Date> {
        match self {
            Grain::Daily => Some(d),
            Grain::Weekly => first_day_of_week(d, week),
            Grain::Monthly => Some(first_day_of_month(d)),
            Grain::Quarterly => quarter_start(d),
            Grain::Yearly => year_start(d),
        }
    }

    fn ending(self, d: Date, week: u8) -> Option<Date> {
        match self {
            Grain::Daily => Some(d),
            Grain::Weekly => last_day_of_week(d, week),
            Grain::Monthly => Some(last_day_of_month(d)),
            Grain::Quarterly => quarter_ending(d),
            Grain::Yearly => year_ending(d),
        }
    }
}

/// `get_dates_from_timegrain(from_date, to_date, timegrain)`, at most [`CHART_POINTS`] points.
fn dates_from_timegrain(from: Date, to: Date, grain: Grain, week: u8) -> FrappeResult<Vec<Date>> {
    let (months, days) = match grain {
        Grain::Daily => (0, 1),
        Grain::Weekly => (0, 7),
        Grain::Monthly | Grain::Yearly => (1, 0),
        Grain::Quarterly => (3, 0),
    };
    let mut dates = vec![grain.ending(from, week).ok_or_else(overflow)?];
    while let Some(&last) = dates.last()
        && last < to
    {
        let next = add_delta(last, 0, months, days).ok_or_else(overflow)?;
        let date = if grain == Grain::Weekly {
            last_day_of_week(next, week)
        } else {
            grain.ending(next, week)
        }
        .ok_or_else(overflow)?;
        if dates.len() >= CHART_POINTS {
            return Err(FrappeError::throw(
                ExcType::ValidationError,
                format!(
                    "The date range is too long: a chart can show at most {CHART_POINTS} periods"
                ),
            ));
        }
        dates.push(date);
    }
    Ok(dates)
}

/// `dateutil` `convertyear` for a two-digit year relative to the current year.
fn convert_two_digit_year(yy: i32, current_year: i32) -> i32 {
    let century = current_year / 100 * 100;
    let mut year = yy + century;
    if year >= current_year + 50 {
        year -= 100;
    } else if year < current_year - 50 {
        year += 100;
    }
    year
}

/// The label date for Daily/Weekly: `getdate(date.strftime("%d-%m-%y"), parse_day_first=True)` (`dateutil` reads
/// day-month-two-digit-year).
fn day_first_label_date(d: Date, current_year: i32) -> Option<Date> {
    let year = convert_two_digit_year(d.year().rem_euclid(100), current_year);
    Date::from_calendar_date(year, d.month(), d.day()).ok()
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

// ---------------------------------------------------------------------------------------------------------------
// Dashboard Chart
// ---------------------------------------------------------------------------------------------------------------

/// The `get` arguments after validation.
#[derive(Debug, Clone, Default)]
struct ChartArgs {
    chart_name: Option<Json>,
    chart: Option<Json>,
    no_cache: Option<Json>,
    filters: Option<Json>,
    from_date: Option<DateArg>,
    to_date: Option<DateArg>,
    timespan: Option<Json>,
    time_interval: Option<Json>,
    heatmap_year: Option<Json>,
    refresh: Option<Json>,
}

impl ChartArgs {
    fn bind(args: &Args) -> FrappeResult<Self> {
        let opt = |name: &'static str, ty: ParamType| -> FrappeResult<Option<Json>> {
            match args.get(name) {
                Some(v) => Ok(Some(check_typed(CHART_GET, Param::optional(name, ty), v)?)),
                None => Ok(None),
            }
        };
        let date = |name: &'static str| -> FrappeResult<Option<DateArg>> {
            match args.get(name) {
                Some(v) => Ok(Some(check_datetime_arg(
                    CHART_GET,
                    name,
                    "str | datetime.datetime | None",
                    v,
                )?)),
                None => Ok(None),
            }
        };
        let bool_int = ParamType::Union(&[Atom::Bool, Atom::Int]);
        Ok(Self {
            chart_name: opt("chart_name", ParamType::Str)?,
            chart: opt("chart", ParamType::Union(&[Atom::Str, Atom::DictStrAny]))?,
            no_cache: opt("no_cache", bool_int)?,
            filters: opt("filters", FILTERS_TYPE)?,
            from_date: date("from_date")?,
            to_date: date("to_date")?,
            timespan: opt("timespan", ParamType::Str)?,
            time_interval: opt("time_interval", ParamType::Str)?,
            heatmap_year: opt("heatmap_year", ParamType::Union(&[Atom::Str, Atom::Int]))?,
            refresh: opt("refresh", bool_int)?,
        })
    }
}

/// The parameters of the `get` function (after `x or None` in `generate_and_cache_results`).
struct ChartCall {
    chart_name: Value,
    chart: Option<ChartSource>,
    filters: Json,
    from_date: DateArg,
    to_date: DateArg,
    timespan: Value,
    time_interval: Value,
    heatmap_year: Value,
}

/// The `chart` argument on the `no_cache` path: a Document (from `chart_name`) or a client value.
#[derive(Debug, Clone)]
enum ChartSource {
    Doc(Obj),
    Arg(Json),
}

fn or_none(v: Option<&Json>) -> Json {
    v.filter(|j| karat_core::pystr::truthy(j))
        .cloned()
        .unwrap_or(Json::Null)
}

fn date_or_none(v: &Option<DateArg>) -> DateArg {
    v.clone().filter(DateArg::truthy).unwrap_or(DateArg::None)
}

/// `frappe._dict(x)` for a `parse_json` value that is not a dict (`no_cache` path with a client `chart`): CPython
/// `dict(iterable)`.
fn frappe_dict(v: Json) -> FrappeResult<Obj> {
    if v.is_object() {
        return Ok(Obj::from_parsed(v));
    }
    let mut out = IndexMap::new();
    for (key, value) in dict_pairs(v)? {
        // A key that is not str is never read as an attribute.
        if let Json::String(key) = key {
            out.insert(key, pyval::from_json(&value));
        }
    }
    Ok(Obj::Dict(out))
}

/// The key and value pairs that CPython's `dict(x)` or `dict.update(x)` reads from a JSON value.
pub(super) fn dict_pairs(v: Json) -> FrappeResult<Vec<(Json, Json)>> {
    match v {
        Json::Object(map) => Ok(map
            .into_iter()
            .map(|(key, value)| (Json::String(key), value))
            .collect()),
        Json::String(s) => {
            if s.is_empty() {
                Ok(Vec::new())
            } else {
                Err(FrappeError::new(
                    ExcType::ValueError,
                    "dictionary update sequence element #0 has length 1; 2 is required",
                ))
            }
        }
        Json::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.into_iter().enumerate() {
                let pair: Vec<Json> = match item {
                    Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
                    Json::Array(a) => a,
                    Json::Object(m) => m.into_iter().map(|(k, _)| Json::String(k)).collect(),
                    _ => {
                        return Err(type_error(format!(
                            "cannot convert dictionary update sequence element #{i} to a sequence"
                        )));
                    }
                };
                let len = pair.len();
                let Ok([key, value]) = <[Json; 2]>::try_from(pair) else {
                    return Err(FrappeError::new(
                        ExcType::ValueError,
                        format!(
                            "dictionary update sequence element #{i} has length {len}; 2 is required"
                        ),
                    ));
                };
                if key.is_array() || key.is_object() {
                    let t = type_name(&key);
                    return Err(type_error(format!(
                        "cannot use '{t}' as a dict key (unhashable type: '{t}')"
                    )));
                }
                out.push((key, value));
            }
            Ok(out)
        }
        other => Err(type_error(format!(
            "'{}' object is not iterable",
            type_name(&other)
        ))),
    }
}

/// `dashboard_chart.py:get(...)` (the function inside `cache_source`). An `Err` with the message
/// `'NoneType' object is not iterable` is caught by `generate_and_cache_results`.
async fn chart_get_inner(ctx: &mut Ctx, call: ChartCall) -> FrappeResult<Option<Json>> {
    let chart = if pyval::truthy(&call.chart_name) {
        let loaded = load_chart(ctx, &call.chart_name).await?;
        Obj::from_doc(&loaded)
    } else {
        match call.chart {
            Some(ChartSource::Doc(_)) => {
                return Err(type_error("'DashboardChart' object is not iterable"));
            }
            Some(ChartSource::Arg(j)) => frappe_dict(karat_core::json::parse_json(&j)?)?,
            None => return Err(type_error("'NoneType' object is not iterable")),
        }
    };
    let heatmap_year = if pyval::truthy(&call.heatmap_year) {
        call.heatmap_year.clone()
    } else {
        chart.attr("heatmap_year")?
    };
    let timespan = if pyval::truthy(&call.timespan) {
        call.timespan.clone()
    } else {
        chart.attr("timespan")?
    };
    let mut from_date = call.from_date.clone();
    let mut to_date = call.to_date.clone();
    if as_str(&timespan) == Some("Select Date Range") {
        from_date = if from_date.truthy() {
            if !matches!(from_date, DateArg::Str(_)) {
                return Err(type_error(format!(
                    "object of type '{}' has no len()",
                    from_date.type_name()
                )));
            }
            get_datetime(ctx, &from_date)?
        } else {
            DateArg::from_value(&chart.attr("from_date")?)
        };
        to_date = if to_date.truthy() {
            if !matches!(to_date, DateArg::Str(_)) {
                return Err(type_error(format!(
                    "object of type '{}' has no len()",
                    to_date.type_name()
                )));
            }
            get_datetime(ctx, &to_date)?
        } else {
            get_datetime(ctx, &DateArg::from_value(&chart.attr("to_date")?))?
        };
    }
    let timegrain = if pyval::truthy(&call.time_interval) {
        call.time_interval.clone()
    } else {
        chart.attr("time_interval")?
    };
    let parsed = karat_core::json::parse_json(&call.filters)?;
    let parsed = if karat_core::pystr::truthy(&parsed) {
        parsed
    } else {
        let fj = chart.attr("filters_json")?.to_json();
        karat_core::json::parse_json(&fj)?
    };
    let mut filters = if karat_core::pystr::truthy(&parsed) {
        Filters::parsed(parsed)
    } else {
        Filters::List(Vec::new())
    };
    filters.append(|| {
        Ok(json!([
            chart.attr("document_type")?.to_json(),
            "docstatus",
            "<",
            2
        ]))
    })?;
    if as_str(&chart.attr("chart_type")?) == Some("Group By") {
        return group_by_chart_config(ctx, &chart, filters).await;
    }
    if as_str(&chart.attr("type")?) == Some("Heatmap") {
        return heatmap_chart_config(ctx, &chart, filters, &heatmap_year)
            .await
            .map(Some);
    }
    let w = ChartWindow {
        timespan,
        timegrain,
        from_date,
        to_date,
    };
    chart_config(ctx, &chart, filters, w).await.map(Some)
}

/// `frappe.get_doc("Dashboard Chart", chart_name)`.
async fn load_chart(ctx: &mut Ctx, name: &Value) -> FrappeResult<karat_core::Document> {
    match karat_doc::load::get_doc_by(ctx, "Dashboard Chart", name, false).await? {
        Some(l) => Ok(l.doc),
        None => Err(karat_doc::load::not_found(
            ctx,
            "Dashboard Chart",
            &py_str(name),
        )),
    }
}

struct ChartWindow {
    timespan: Value,
    timegrain: Value,
    from_date: DateArg,
    to_date: DateArg,
}

/// `get_chart_config(chart, filters, timespan, timegrain, from_date, to_date)`.
async fn chart_config(
    ctx: &mut Ctx,
    chart: &Obj,
    mut filters: Filters,
    w: ChartWindow,
) -> FrappeResult<Json> {
    let mut week = Week::new();
    let mut from_date = w.from_date;
    let mut to_date = w.to_date;
    if !from_date.truthy() {
        // get_from_date_from_timespan(to_date, timespan)
        let (years, months, days) = match as_str(&w.timespan) {
            Some("Last Week") => (0, 0, -7),
            Some("Last Month") => (0, -1, 0),
            Some("Last Quarter") => (0, -3, 0),
            Some("Last Year") => (-1, 0, 0),
            Some("All Time") => (-50, 0, 0),
            _ => (0, 0, 0),
        };
        let shifted = add_to_date(ctx, &to_date, years, months, days)?;
        // get_period_beginning(from_date, timegrain): all dict values are computed before `[timegrain]`.
        let start = week.start(ctx).await?;
        let d = getdate_some(ctx, &shifted, "-")?;
        let grain = Grain::parse(&w.timegrain)?;
        from_date = DateArg::Date(grain.beginning(d, start).ok_or_else(overflow)?);
    }
    if !to_date.truthy() {
        to_date = DateArg::Datetime(now(ctx)?);
    }
    let doctype = chart.attr("document_type")?;
    let datefield = chart.attr("based_on")?;
    let value_based_on = chart.attr("value_based_on")?;
    let value_field = if pyval::truthy(&value_based_on) {
        value_based_on.to_json()
    } else {
        Json::String("1".to_owned())
    };
    let from_str = from_date.strftime_date()?;
    let dt_json = doctype.to_json();
    let df_json = datefield.to_json();
    filters.append(|| {
        Ok(json!([
            dt_json.clone(),
            df_json.clone(),
            ">=",
            from_str.clone()
        ]))
    })?;
    let to_value = to_date.filter_value().unwrap_or(Json::Null);
    filters.append(|| {
        Ok(json!([
            dt_json.clone(),
            df_json.clone(),
            "<=",
            to_value.clone()
        ]))
    })?;
    let mut kwargs = Map::new();
    kwargs.insert(
        "fields".into(),
        json!([df_json.clone(), {"SUM": value_field}, {"COUNT": "*"}]),
    );
    kwargs.insert("filters".into(), filters.into_json());
    kwargs.insert("group_by".into(), df_json.clone());
    kwargs.insert("order_by".into(), df_json);
    kwargs.insert("as_list".into(), Json::Bool(true));
    kwargs.insert(
        "parent_doctype".into(),
        chart.attr("parent_document_type")?.to_json(),
    );
    let out = crate::client::frappe_get_list(ctx, &doctype_name(&doctype), kwargs).await?;
    let data: Vec<Vec<Value>> = match out {
        QueryOutput::Lists(rows) => rows,
        QueryOutput::Dicts(rows) => rows
            .into_iter()
            .map(|r| r.into_values().collect())
            .collect(),
        QueryOutput::Pluck(v) => v.into_iter().map(|x| vec![x]).collect(),
    };

    // get_result(data, timegrain, from_date, to_date, chart_type)
    let start = week.start(ctx).await?;
    let from = getdate_some(ctx, &DateArg::Str(from_str), "<")?;
    let to = getdate_some(ctx, &to_date, "<")?;
    let grain = Grain::parse(&w.timegrain)?;
    let dates = dates_from_timegrain(from, to, grain, start)?;
    let chart_type = chart.attr("chart_type")?;
    let mut result: Vec<(Date, Num)> = dates.into_iter().map(|d| (d, Num::Int(0))).collect();
    if !data.is_empty() {
        let mut i = 0;
        for (date, value) in &mut result {
            let mut count = Num::Int(0);
            while i < data.len() {
                let row = &data[i];
                let key = DateArg::from_value(row.first().unwrap_or(&Value::Null));
                let row_date = getdate_some(ctx, &key, "<=")?;
                if row_date > *date {
                    break;
                }
                let v = karat_doc::num::flt(row.get(1).unwrap_or(&Value::Null));
                let c = karat_doc::num::flt(row.get(2).unwrap_or(&Value::Null));
                *value = Num::Float(value.as_f64() + v);
                count = Num::Float(count.as_f64() + c);
                i += 1;
            }
            match as_str(&chart_type) {
                Some("Average") if count.as_f64() != 0.0 => {
                    *value = Num::Float(value.as_f64() / count.as_f64());
                }
                Some("Count") => *value = count,
                _ => {}
            }
        }
    }

    // `get_period` builds `_("Jan")`..`_("Dec")` and `_("Quarter {0} {1}")` on every call, then
    // `_(chart.name)`: `get_all_translations(lang)`.
    let tr = Translator::load(
        ctx,
        "frappe.desk.doctype.dashboard_chart.dashboard_chart.get",
    )
    .await?;
    // `dateutil` reads the current year from `time.localtime()` of the oracle process (UTC).
    let current_year = ctx.clock.now_utc().year();
    let mut settings = None;
    let mut labels = Vec::with_capacity(result.len());
    let mut date_keys = Vec::with_capacity(result.len());
    let mut values = Vec::with_capacity(result.len());
    for (d, v) in &result {
        let label = match grain {
            Grain::Daily | Grain::Weekly => {
                let s = match &settings {
                    Some(s) => s,
                    None => settings.insert(karat_doc::format::FormatSettings::load(ctx).await?),
                };
                let ld = day_first_label_date(*d, current_year).ok_or_else(overflow)?;
                Json::String(karat_doc::format::format_date(s, &Value::Date(ld))?)
            }
            Grain::Monthly => Json::String(format!(
                "{} {}",
                tr.tr(MONTHS[usize::from(u8::from(d.month())) - 1]),
                d.year()
            )),
            Grain::Quarterly => Json::String(
                tr.tr("Quarter {0} {1}")
                    .replace("{0}", &((u8::from(d.month()) - 1) / 3 + 1).to_string())
                    .replace("{1}", &d.year().to_string()),
            ),
            Grain::Yearly => Json::String(d.year().to_string()),
        };
        labels.push(label);
        let b = grain.beginning(*d, start).ok_or_else(overflow)?;
        date_keys.push(Json::String(karat_core::value::py_str_date(&b)));
        values.push(v.to_json());
    }
    // `json!` copies interpolated variables, so the three lists are moved as `Json::Array`.
    let mut dataset = Map::new();
    dataset.insert("name".into(), tr_value(&tr, &chart.attr("name")?));
    dataset.insert("values".into(), Json::Array(values));
    let mut out = Map::new();
    out.insert("labels".into(), Json::Array(labels));
    out.insert("dates".into(), Json::Array(date_keys));
    out.insert("datasets".into(), Json::Array(vec![Json::Object(dataset)]));
    Ok(Json::Object(out))
}

/// `get_aggregate_function(chart_type)`.
fn aggregate_function(v: &Value) -> FrappeResult<&'static str> {
    match as_str(v) {
        Some("Sum") => Ok("SUM"),
        Some("Count") => Ok("COUNT"),
        Some("Average") => Ok("AVG"),
        _ => Err(key_error(v)),
    }
}

/// `get_group_by_chart_config(chart, filters)`.
async fn group_by_chart_config(
    ctx: &mut Ctx,
    chart: &Obj,
    filters: Filters,
) -> FrappeResult<Option<Json>> {
    let agg = aggregate_function(&chart.attr("group_by_type")?)?;
    let based_on = chart.attr("aggregate_function_based_on")?;
    let value_field = if pyval::truthy(&based_on) {
        based_on.to_json()
    } else {
        Json::String("1".to_owned())
    };
    let group_by_field = chart.attr("group_by_based_on")?;
    let doctype = chart.attr("document_type")?;
    let doctype_s = doctype_name(&doctype);
    let gb_str = py_str(&group_by_field);
    let mut agg_field = Map::new();
    agg_field.insert(agg.to_owned(), value_field);
    agg_field.insert("as".to_owned(), Json::String("count".to_owned()));
    let fields = json!([format!("{gb_str} as name"), agg_field]);
    let parent_doctype = chart.attr("parent_document_type")?.to_json();
    let Some(gb_text) = as_str(&group_by_field) else {
        return Err(type_error(format!(
            "argument of type '{}' is not a container or iterable",
            pyval::py_type_name(&group_by_field)
        )));
    };
    let group_by = if gb_text.contains('.') {
        gb_text.to_owned()
    } else {
        format!("`tab{doctype_s}`.`{gb_text}`")
    };
    let mut kwargs = Map::new();
    kwargs.insert("fields".into(), fields);
    kwargs.insert("filters".into(), filters.into_json());
    kwargs.insert("parent_doctype".into(), parent_doctype);
    kwargs.insert("group_by".into(), Json::String(group_by));
    kwargs.insert("order_by".into(), Json::String("count desc".to_owned()));
    kwargs.insert("ignore_ifnull".into(), Json::Bool(true));
    let out = crate::client::frappe_get_list(ctx, &doctype_s, kwargs).await?;
    let rows = match out {
        QueryOutput::Dicts(rows) => rows,
        _ => Vec::new(),
    };
    if rows.is_empty() {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, &doctype_s).await?;
    let df = meta.get_field(gb_text);
    let Some(df) = df else {
        return Err(attribute_error("NoneType", "fieldtype"));
    };
    let mut labels = Vec::with_capacity(rows.len());
    let mut counts = Vec::with_capacity(rows.len());
    // Label: Link with `title_field` -> the title value; Link `translated_doctype` -> `_(name)`; Select -> `_(name)`
    // if truthy; otherwise as it is.
    let label_mode = match df.fieldtype() {
        "Link" => {
            let options = df.options().unwrap_or_default().to_owned();
            let link_meta = karat_meta::get_meta(ctx, &options).await?;
            match link_meta.get_str("title_field").filter(|t| !t.is_empty()) {
                Some(t) => LabelMode::Title(options.clone(), t.to_owned()),
                None if link_meta.truthy("translated_doctype") => LabelMode::Translate,
                None => LabelMode::Plain,
            }
        }
        "Select" => LabelMode::TranslateTruthy,
        _ => LabelMode::Plain,
    };
    let tr = Translator::load(
        ctx,
        "frappe.desk.doctype.dashboard_chart.dashboard_chart.get",
    )
    .await?;
    for row in &rows {
        let name = row.get("name").cloned().unwrap_or(Value::Null);
        let label = match &label_mode {
            LabelMode::Title(options, title_field) => {
                link_title_value(ctx, options, &name, title_field)
                    .await?
                    .to_json()
            }
            LabelMode::Translate => tr_value(&tr, &name),
            LabelMode::TranslateTruthy if pyval::truthy(&name) => tr_value(&tr, &name),
            LabelMode::TranslateTruthy | LabelMode::Plain => name.to_json(),
        };
        labels.push(label);
        counts.push(row.get("count").cloned().unwrap_or(Value::Null).to_json());
    }
    Ok(Some(json!({
        "labels": labels,
        "datasets": [{"name": tr_value(&tr, &chart.attr("name")?), "values": counts}],
    })))
}

/// How Group By labels are replaced (`get_group_by_chart_config`).
enum LabelMode {
    Title(String, String),
    Translate,
    TranslateTruthy,
    Plain,
}

/// `frappe.get_value(options, item.name, meta.title_field)`.
async fn link_title_value(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    title_field: &str,
) -> FrappeResult<Value> {
    let filters = name.to_json();
    let fieldname = Json::String(title_field.to_owned());
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::get_value(
            &mut env,
            doctype,
            Some(&filters),
            &fieldname,
            &dbutil::ValuesOpts::default(),
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(match res.map_err(FrappeError::from)? {
        Some(dbutil::OneValue::Scalar(v)) => v,
        Some(dbutil::OneValue::Tuple(v)) => v.into_iter().next().unwrap_or(Value::Null),
        Some(dbutil::OneValue::Dict(r)) => r.into_values().next().unwrap_or(Value::Null),
        None => Value::Null,
    })
}

/// `get_heatmap_chart_config(chart, filters, heatmap_year)`: `frappe.qb.get_query` in qb mode with the column
/// `UnixTimestamp(Date(<datefield>))`, and `GROUP BY` and `ORDER BY` on that column. The DocType, field, and row
/// permissions are the same as in the other chart branches (DEV-107); the date field is checked through the two
/// filters below.
async fn heatmap_chart_config(
    ctx: &mut Ctx,
    chart: &Obj,
    mut filters: Filters,
    heatmap_year: &Value,
) -> FrappeResult<Json> {
    let agg = aggregate_function(&chart.attr("chart_type")?)?;
    let based_on = chart.attr("value_based_on")?;
    let value_field = if pyval::truthy(&based_on) {
        based_on.to_json()
    } else {
        Json::String("1".to_owned())
    };
    let doctype = chart.attr("document_type")?;
    let datefield = chart.attr("based_on")?;
    let parent_doctype = chart.attr("parent_document_type")?.to_json();
    let year = if pyval::truthy(heatmap_year) {
        karat_doc::num::cint(heatmap_year)
    } else {
        i64::from(now(ctx)?.year())
    };
    let dt_json = doctype.to_json();
    let df_json = datefield.to_json();
    filters.append(|| {
        Ok(json!([
            dt_json.clone(),
            df_json.clone(),
            ">",
            format!("{year}-01-01")
        ]))
    })?;
    filters.append(|| {
        Ok(json!([
            dt_json.clone(),
            df_json.clone(),
            "<",
            format!("{}-01-01", year + 1)
        ]))
    })?;
    let doctype_s = doctype_name(&doctype);
    let mut agg_field = Map::new();
    agg_field.insert(agg.to_owned(), value_field);
    let fields = json!([agg_field]);
    let filters = filters.into_json();
    let null = Json::Null;
    let mut q = GetQuery::new(&doctype_s, &fields);
    q.filters = Some(&filters).filter(|f| !f.is_null());
    q.order_by = Some(&null);
    q.parent_doctype = Some(&parent_doctype).filter(|p| !p.is_null());
    q.access = Access::Perm;
    q.mode = QueryMode::Qb;
    let built = {
        let mut env = karat_perm::PermEnv::new(ctx, None);
        get_query(&q, &mut env).await
    };
    let built = built.map_err(FrappeError::from)?;
    let mut sel = built.ast().clone();
    let field_name = as_str(&datefield).map_or_else(|| py_str(&datefield), str::to_owned);
    let day = Term::Func {
        name: "UNIX_TIMESTAMP",
        args: vec![Term::Func {
            name: "DATE",
            args: vec![Term::col(&sel.from, &field_name)],
        }],
    };
    sel.select.insert(
        0,
        Selected {
            term: day.clone(),
            alias: None,
        },
    );
    sel.group_by = vec![day.clone()];
    sel.order_by = vec![(day, Dir::Asc)];
    let columns = karat_meta::schema::table_columns(ctx, &doctype_s).await?;
    let mut known = mysqldb::TableColumns::new();
    known.insert(sel.from.sql_name(), columns);
    mysqldb::check_columns(&sel, &known).map_err(FrappeError::from)?;
    let (sql, params) = karat_db::qb::build(&sel.statement())?;
    let mut log = Vec::new();
    let rows = dbutil::sql(&mut ctx.db, &sql, &params, &mut log).await;
    ctx.debug_log.extend(log);
    let rows = rows?;
    let mut points = Map::new();
    for row in rows {
        let mut vals = row.into_values();
        let key = vals.next().unwrap_or(Value::Null);
        let value = vals.next().unwrap_or(Value::Null);
        let key = match key.to_json() {
            Json::String(s) => s,
            Json::Null => "null".to_owned(),
            other => other.to_string(),
        };
        points.insert(key, value.to_json());
    }
    Ok(json!({"labels": [], "dataPoints": points}))
}

/// `frappe.enqueue("frappe.utils.dashboard.update_last_synced_on", queue="short", chart_name=...,
/// synced_on=frappe.utils.now(), job_id=f"chart-last-synced:{frappe.local.site}:{chart_name}", deduplicate=True)`
/// (`utils/dashboard.py:cache_source` 68-76): direct enqueue, dedup through the job status in the queue.
async fn enqueue_last_synced(ctx: &mut Ctx, chart_name: &Value) -> FrappeResult<()> {
    let name = py_str(chart_name);
    let mut job = EnqueueRequest::new(UPDATE_LAST_SYNCED_ON);
    job.queue = QueueName::Short;
    job.kwargs
        .insert("chart_name".into(), Json::String(name.clone()));
    job.kwargs.insert(
        "synced_on".into(),
        Json::String(karat_doc::defaults::now_str(ctx)?),
    );
    job.job_id = Some(format!("chart-last-synced:{}:{name}", ctx.site.name));
    job.deduplicate = true;
    ctx.enqueue(job).await?;
    Ok(())
}

/// Handler of the job `frappe.utils.dashboard.update_last_synced_on(chart_name, synced_on)` (run by the worker).
fn update_last_synced_on_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: serde_json::Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let text = |k: &str| {
            kwargs
                .get(k)
                .map(karat_db::query::py::str_of)
                .unwrap_or_else(|| "None".to_owned())
        };
        let (name, synced_on) = (text("chart_name"), text("synced_on"));
        karat_doc::desk_widgets::update_last_synced_on(ctx, &name, &synced_on).await?;
        Ok(None)
    })
}

/// `frappe.throw(..., title=_("Invalid Filter Value"))` (`ValidationError`, `_` is the identity, S-MISC-05).
fn invalid_filter_value(link: &str) -> FrappeError {
    let mut e = FrappeError::throw(
        ExcType::ValidationError,
        format!("Please check the filter values set for Dashboard Chart: {link}"),
    );
    if let Some(m) = e.pending_message.as_mut() {
        m.title = "Invalid Filter Value".to_owned();
    }
    e
}

/// `@frappe.whitelist() @cache_source get(...)`.
fn chart_get<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let a = ChartArgs::bind(&args)?;
        let chart_name = a
            .chart_name
            .clone()
            .map(|j| pyval::from_json(&j))
            .unwrap_or(Value::Null);
        // cache_source: chart = get_doc(chart_name) or kwargs["chart"].
        let source = if pyval::truthy(&chart_name) {
            ChartSource::Doc(Obj::from_doc(&load_chart(ctx, &chart_name).await?))
        } else {
            ChartSource::Arg(a.chart.clone().unwrap_or(Json::Null))
        };
        if a.no_cache.as_ref().is_some_and(karat_core::pystr::truthy) {
            let call = ChartCall {
                chart_name: Value::Null,
                chart: Some(source),
                filters: Json::Null,
                from_date: DateArg::None,
                to_date: DateArg::None,
                timespan: Value::Null,
                time_interval: Value::Null,
                heatmap_year: Value::Null,
            };
            return chart_get_inner(ctx, call).await;
        }
        // chart_name = frappe.parse_json(chart).name
        let key_name = match &source {
            ChartSource::Doc(o) => o.attr("name")?,
            ChartSource::Arg(j) => Obj::parse(j)?.attr("name")?,
        };
        let cache_key = format!("chart-data:{}", py_str(&key_name));
        if !a
            .refresh
            .as_ref()
            .is_some_and(|r| karat_core::pystr::cint(r) != 0)
        {
            let cached: Option<Json> = ctx.site.cache.get::<Json>(&cache_key).await.unwrap_or(None);
            if let Some(c) = cached.filter(karat_core::pystr::truthy) {
                return Ok(Some(karat_core::json::parse_json(&c)?));
            }
        }
        // generate_and_cache_results
        let call = ChartCall {
            chart_name: chart_name.clone(),
            chart: None,
            filters: or_none(a.filters.as_ref()),
            from_date: date_or_none(&a.from_date),
            to_date: date_or_none(&a.to_date),
            timespan: pyval::from_json(&or_none(a.timespan.as_ref())),
            time_interval: pyval::from_json(&or_none(a.time_interval.as_ref())),
            heatmap_year: pyval::from_json(&or_none(a.heatmap_year.as_ref())),
        };
        let results = match chart_get_inner(ctx, call).await {
            Err(e)
                if e.exc == ExcType::TypeError
                    && e.message == "'NoneType' object is not iterable" =>
            {
                // frappe.throw(_("Please check the filter values set for Dashboard Chart: {}").format(
                //     get_link_to_form(chart.doctype, chart.name)), title=_("Invalid Filter Value"))
                let name = match &source {
                    ChartSource::Doc(o) => o.attr("name")?,
                    // A client `chart` argument (str/dict): it has no `doctype` attribute.
                    ChartSource::Arg(j) => return Err(attribute_error(type_name(j), "doctype")),
                };
                let link =
                    karat_core::urls::get_link_to_form(ctx, "Dashboard Chart", as_str(&name), None);
                return Err(invalid_filter_value(&link));
            }
            other => other?,
        };
        if !ctx.flags.read_only {
            enqueue_last_synced(ctx, &chart_name).await?;
        }
        Ok(results)
    })
}

/// `@frappe.whitelist() create_dashboard_settings(user: str)`.
fn create_dashboard_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = args.str("user").unwrap_or_default().to_owned();
        karat_doc::desk_widgets::create_dashboard_settings(ctx, &user).await
    })
}

pub fn register(reg: &mut Registry) {
    let any = |name: &'static str| Param::with_default(name, ParamType::Any);
    reg.method(MethodSpec::new(GET_RESULT, get_result).params(&[
        any("doc"),
        any("filters"),
        any("to_date"),
    ]));
    reg.method(
        MethodSpec::new(GET_PERCENTAGE_DIFFERENCE, get_percentage_difference).params(&[
            any("doc"),
            any("filters"),
            any("result"),
        ]),
    );
    reg.method(MethodSpec::new(CHART_GET, chart_get).params(&[
        any("chart_name"),
        any("chart"),
        any("no_cache"),
        any("filters"),
        any("from_date"),
        any("to_date"),
        any("timespan"),
        any("time_interval"),
        any("heatmap_year"),
        any("refresh"),
    ]));
    reg.method(
        MethodSpec::new(CREATE_DASHBOARD_SETTINGS, create_dashboard_settings)
            .params(&[Param::required("user", ParamType::Str)]),
    );
    reg.job(karat_http::registry::JobSpec::new(
        UPDATE_LAST_SYNCED_ON,
        update_last_synced_on_job,
    ));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use karat_core::{AppFiles, RequestHead, SystemClock};
    use std::path::PathBuf;
    use std::sync::Arc;

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
    }

    fn args(v: Json) -> Args {
        Args(v.as_object().cloned().unwrap())
    }

    #[test]
    fn two_digit_year_like_dateutil() {
        // dateutil `parser._ymd.convertyear`: the current century, then shift by 100 if >= +50 or < -50 years.
        assert_eq!(convert_two_digit_year(76, 2026), 1976);
        assert_eq!(convert_two_digit_year(75, 2026), 2075);
        assert_eq!(convert_two_digit_year(26, 2026), 2026);
        assert_eq!(convert_two_digit_year(0, 2026), 2000);
        assert_eq!(convert_two_digit_year(99, 2026), 1999);
        // Daily/Weekly label through "%d-%m-%y": year 1975 reads as 2075 (upstream quirk).
        assert_eq!(
            day_first_label_date(d(1976, 12, 12), 2026),
            Some(d(1976, 12, 12))
        );
        assert_eq!(
            day_first_label_date(d(1975, 12, 12), 2026),
            Some(d(2075, 12, 12))
        );
    }

    #[test]
    fn timegrain_dates() {
        // Week starting on Sunday (index 0): 1-7 Nov 2026 ends on Saturday 7 Nov.
        let w = dates_from_timegrain(d(2026, 11, 1), d(2026, 12, 31), Grain::Weekly, 0).unwrap();
        assert_eq!(w.len(), 9);
        assert_eq!(w.first(), Some(&d(2026, 11, 7)));
        assert_eq!(w.last(), Some(&d(2027, 1, 2)));
        let m = dates_from_timegrain(d(2026, 1, 31), d(2026, 4, 15), Grain::Monthly, 0).unwrap();
        assert_eq!(
            m,
            vec![
                d(2026, 1, 31),
                d(2026, 2, 28),
                d(2026, 3, 31),
                d(2026, 4, 30)
            ]
        );
        let q = dates_from_timegrain(d(2026, 2, 10), d(2026, 12, 1), Grain::Quarterly, 0).unwrap();
        assert_eq!(
            q,
            vec![
                d(2026, 3, 31),
                d(2026, 6, 30),
                d(2026, 9, 30),
                d(2026, 12, 31)
            ]
        );
        // Yearly steps by one month (`dateutils.py`: `months = 1`), then to the end of the year.
        let y = dates_from_timegrain(d(2024, 5, 5), d(2026, 1, 1), Grain::Yearly, 0).unwrap();
        assert_eq!(y, vec![d(2024, 12, 31), d(2025, 12, 31), d(2026, 12, 31)]);
        let one = dates_from_timegrain(d(2026, 12, 12), d(2026, 12, 12), Grain::Daily, 0).unwrap();
        assert_eq!(one, vec![d(2026, 12, 12)]);
        // Week starting on Monday (index 1); 12 Dec 2026 is a Saturday, 6 Dec a Sunday.
        assert_eq!(
            Grain::Weekly.beginning(d(2026, 12, 12), 1),
            Some(d(2026, 12, 7))
        );
        assert_eq!(
            Grain::Weekly.ending(d(2026, 12, 12), 1),
            Some(d(2026, 12, 13))
        );
        assert_eq!(
            Grain::Weekly.beginning(d(2026, 12, 6), 1),
            Some(d(2026, 11, 30))
        );
        assert_eq!(
            Grain::Weekly.beginning(d(2026, 12, 6), 0),
            Some(d(2026, 12, 6))
        );
        assert_eq!(
            Grain::Quarterly.beginning(d(2026, 12, 12), 0),
            Some(d(2026, 10, 1))
        );
        assert_eq!(
            Grain::Quarterly.ending(d(2026, 4, 1), 0),
            Some(d(2026, 6, 30))
        );
        assert_eq!(
            Grain::Yearly.beginning(d(2026, 12, 12), 0),
            Some(d(2026, 1, 1))
        );
        let e = Grain::parse(&Value::from("Hourly")).unwrap_err();
        assert_eq!((e.exc, e.message.as_str()), (ExcType::KeyError, "'Hourly'"));
    }

    #[test]
    fn relativedelta_months_and_days() {
        assert_eq!(add_months(d(2026, 3, 31), -1), Some(d(2026, 2, 28)));
        assert_eq!(add_months(d(2024, 2, 29), -12), Some(d(2023, 2, 28)));
        assert_eq!(add_months(d(2026, 1, 15), -1), Some(d(2025, 12, 15)));
        assert_eq!(add_delta(d(2026, 12, 12), -50, 0, 0), Some(d(1976, 12, 12)));
        // Months first (the day is clipped to the end of the month), then days.
        assert_eq!(add_delta(d(2026, 3, 31), 0, -1, -7), Some(d(2026, 2, 21)));
    }

    #[test]
    fn pydantic_datetime_from_number() {
        let s = |v: f64| pydantic_datetime(v).map(|x| datetime_str(&x));
        assert_eq!(
            s(1796086820.0).as_deref(),
            Some("2026-12-01 01:00:20.000000")
        );
        assert_eq!(
            s(1796086820.5).as_deref(),
            Some("2026-12-01 01:00:20.500000")
        );
        // |v| > 2e10: milliseconds.
        assert_eq!(
            s(1796086820000.0).as_deref(),
            Some("2026-12-01 01:00:20.000000")
        );
        assert_eq!(s(-1.25).as_deref(), Some("1969-12-31 23:59:58.750000"));
        assert_eq!(s(f64::NAN), None);
        // mysqlclient `format_TIMESTAMP`: microseconds only if not zero.
        assert_eq!(
            mysql_datetime(&pydantic_datetime(1796086820.0).unwrap()),
            "2026-12-01 01:00:20"
        );
        assert_eq!(
            mysql_datetime(&pydantic_datetime(1796086820.5).unwrap()),
            "2026-12-01 01:00:20.500000"
        );
    }

    #[test]
    fn date_and_chart_argument_coercion() {
        let ty = "str | datetime.datetime | None";
        let check = |v: Json| check_datetime_arg(CHART_GET, "to_date", ty, &v);
        assert_eq!(check(Json::Null).unwrap(), DateArg::None);
        assert_eq!(check(json!("x")).unwrap(), DateArg::Str("x".into()));
        assert!(matches!(check(json!(0)).unwrap(), DateArg::Datetime(_)));
        let e = check(json!(true)).unwrap_err();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        assert_eq!(
            e.message,
            "Argument 'to_date' in 'frappe.desk.doctype.dashboard_chart.dashboard_chart.get' should be of type \
             'str | datetime.datetime | None' but got 'bool' instead."
        );
        // Signature order: chart_name is checked before refresh.
        let e = ChartArgs::bind(&args(json!({"refresh": "abc", "chart_name": 5}))).unwrap_err();
        assert!(
            e.message.starts_with("Argument 'chart_name'"),
            "{}",
            e.message
        );
        let e = ChartArgs::bind(&args(json!({"refresh": "abc"}))).unwrap_err();
        assert_eq!(
            e.message,
            "Argument 'refresh' in 'frappe.desk.doctype.dashboard_chart.dashboard_chart.get' should be of type \
             'bool | int | None' but got 'str' instead."
        );
        let a = ChartArgs::bind(&args(
            json!({"refresh": "1", "chart_name": "x", "from_date": ""}),
        ))
        .unwrap();
        assert!(
            a.refresh
                .as_ref()
                .is_some_and(|r| karat_core::pystr::cint(r) == 1)
        );
        assert_eq!(a.from_date, Some(DateArg::Str(String::new())));
        // `args.from_date or None`.
        assert_eq!(date_or_none(&a.from_date), DateArg::None);
        assert_eq!(or_none(Some(&json!(""))), Json::Null);
        assert_eq!(or_none(Some(&json!("[]"))), json!("[]"));
    }

    #[test]
    fn key_error_and_sql_functions() {
        assert_eq!(sql_function(&Value::from("Average")).unwrap(), "AVG");
        let e = sql_function(&Value::from("Nope")).unwrap_err();
        assert_eq!((e.exc, e.message.as_str()), (ExcType::KeyError, "'Nope'"));
        let e = key_error(&pyval::from_json(&json!([1])));
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "cannot use 'list' as a dict key (unhashable type: 'list')"
        );
        assert_eq!(key_error(&Value::Null).message, "None");
        assert_eq!(aggregate_function(&Value::from("Average")).unwrap(), "AVG");
        assert_eq!(
            aggregate_function(&Value::from("Minimum")).unwrap_err().exc,
            ExcType::KeyError
        );
    }

    #[test]
    fn difference_in_percent() {
        assert_eq!(
            percentage_difference(&json!(5), 46.0).unwrap(),
            Some(json!(-89.13043478260869))
        );
        assert_eq!(
            percentage_difference(&json!(50.5), 46.0).unwrap(),
            Some(json!(9.782608695652172))
        );
        // Same as the previous result: `int` 0; True == 1.0.
        assert_eq!(
            percentage_difference(&json!(46), 46.0).unwrap(),
            Some(json!(0))
        );
        assert_eq!(
            percentage_difference(&json!(true), 1.0).unwrap(),
            Some(json!(0))
        );
        // Previous result 0: None (body `{}`), without checking the type of the result.
        assert_eq!(percentage_difference(&json!("abc"), 0.0).unwrap(), None);
        let e = percentage_difference(&json!("abc"), 46.0).unwrap_err();
        assert_eq!(
            e.message,
            "unsupported operand type(s) for /: 'str' and 'float'"
        );
    }

    #[test]
    fn filters_append_like_python() {
        let item = || Ok(json!(["KT Simple", "creation", "<", "2026-12-08"]));
        let mut f = Filters::parsed(json!([]));
        f.append(item).unwrap();
        assert_eq!(
            f.into_json(),
            json!([["KT Simple", "creation", "<", "2026-12-08"]])
        );
        // `frappe._dict.append` = None: the argument is evaluated, then the call fails.
        let e = Filters::parsed(json!({"a": 1})).append(item).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::TypeError, "'NoneType' object is not callable")
        );
        let e = Filters::parsed(json!({}))
            .append(|| Err(attribute_error("str", "doctype")))
            .unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        // Plain dict and other values: the attribute fails before the argument is evaluated.
        let e = Filters::raw(&json!({"a": 1}))
            .append(|| Err(type_error("x")))
            .unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::AttributeError,
                "'dict' object has no attribute 'append'"
            )
        );
        let e = Filters::parsed(json!(5)).append(item).unwrap_err();
        assert_eq!(e.message, "'int' object has no attribute 'append'");
    }

    #[test]
    fn cpython_missing_argument_message() {
        assert_eq!(
            missing_error("get_result", &["doc"]).message,
            "get_result() missing 1 required positional argument: 'doc'"
        );
        assert_eq!(
            missing_error("get_result", &["doc", "filters"]).message,
            "get_result() missing 2 required positional arguments: 'doc' and 'filters'"
        );
        assert_eq!(
            missing_error("f", &["doc", "filters", "result"]).message,
            "f() missing 3 required positional arguments: 'doc', 'filters', and 'result'"
        );
    }

    #[test]
    fn dict_from_iterable_and_attributes() {
        let msg = |v: Json| frappe_dict(v).err().map(|e| e.message);
        assert_eq!(
            msg(Json::Null).as_deref(),
            Some("'NoneType' object is not iterable")
        );
        assert_eq!(
            msg(json!(5)).as_deref(),
            Some("'int' object is not iterable")
        );
        assert_eq!(
            msg(json!("ab")).as_deref(),
            Some("dictionary update sequence element #0 has length 1; 2 is required")
        );
        assert_eq!(
            msg(json!([["a", 1, 2]])).as_deref(),
            Some("dictionary update sequence element #0 has length 3; 2 is required")
        );
        assert_eq!(
            msg(json!([["a", 1], 5])).as_deref(),
            Some("cannot convert dictionary update sequence element #1 to a sequence")
        );
        // Pairs from a list, a two-character text, and a dict (iterates the keys).
        let o = frappe_dict(json!([["name", "x"], "ab", {"k": 1, "l": 2}])).unwrap();
        assert_eq!(py_str(&o.attr("name").unwrap()), "x");
        assert_eq!(py_str(&o.attr("a").unwrap()), "b");
        assert_eq!(py_str(&o.attr("k").unwrap()), "l");
        assert!(
            frappe_dict(json!(""))
                .unwrap()
                .attr("name")
                .unwrap()
                .is_null()
        );
        let e = Obj::parse(&json!("\"abc\""))
            .unwrap()
            .attr("name")
            .unwrap_err();
        assert_eq!(e.message, "'str' object has no attribute 'name'");
    }

    #[test]
    fn label_translation_and_invalid_filters() {
        let tr = Translator::from_pairs(&[("Jan", "Januari"), ("Open", "Buka"), ("5", "lima")]);
        assert_eq!(tr_value(&tr, &Value::from("Open")), json!("Buka"));
        // The key is `strip()`ped; without a translation the original value (non-text stays non-text, None stays None).
        assert_eq!(tr_value(&tr, &Value::from(" Open ")), json!("Buka"));
        assert_eq!(tr_value(&tr, &Value::from("Closed")), json!("Closed"));
        assert_eq!(tr_value(&tr, &Value::Null), Json::Null);
        assert_eq!(tr_value(&tr, &Value::Int(5)), json!("lima"));
        assert_eq!(tr_value(&tr, &Value::Int(6)), json!(6));
        let e = invalid_filter_value("<a href=\"x\">c</a>");
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(
            e.message,
            "Please check the filter values set for Dashboard Chart: <a href=\"x\">c</a>"
        );
        assert_eq!(
            e.pending_message.as_ref().map(|m| m.title.as_str()),
            Some("Invalid Filter Value")
        );
    }

    // --- DB tests: need a private DB from a snapshot (`KARAT_TEST_SITES`, see tests/nav_db.rs); no commit ---

    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sites = karat_db::Sites::new(PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        ctx.ext.insert(Arc::new(karat_http::ServerPaths {
            apps: AppFiles::new(root.join("var/apps")),
            assets: root.join("var/assets").into(),
            sites: PathBuf::new(),
        }));
        // M5 S10: `cache_source` enqueues `update_last_synced_on`; Inline test queue (dedup per `job_id`).
        let mut jobs = karat_http::Registry::default();
        jobs.job(karat_http::registry::JobSpec::new(
            UPDATE_LAST_SYNCED_ON,
            update_last_synced_on_job,
        ));
        karat_jobs::testing::install(&mut ctx, &jobs);
        Some(ctx)
    }

    /// Sorted (JSON label, value) pairs: the tie order of `count desc` is not stable.
    fn pairs(out: &Json) -> Vec<(String, String)> {
        let labels = out["labels"].as_array().unwrap();
        let values = out["datasets"][0]["values"].as_array().unwrap();
        assert_eq!(labels.len(), values.len());
        let mut p: Vec<(String, String)> = labels
            .iter()
            .zip(values)
            .map(|(l, v)| (l.to_string(), v.to_string()))
            .collect();
        p.sort();
        p
    }

    fn p(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[tokio::test]
    async fn cards_and_charts_from_db() {
        let Some(mut ctx) = db_ctx("Administrator").await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let card = Obj::parse(&json!({"function": "Count", "document_type": "KT Simple"})).unwrap();
        let seeds = json!("[[\"KT Simple\",\"creation\",\"<\",\"2026-12-08\"]]");
        assert_eq!(
            card_result(&mut ctx, &card, &seeds, None).await.unwrap(),
            46.0
        );
        // to_date becomes the filter `creation <` (the fixture was created after 2000).
        let before = card_result(&mut ctx, &card, &json!([]), Some(json!("2000-01-01"))).await;
        assert_eq!(before.unwrap(), 0.0);
        let sum = Obj::parse(&json!({"function": "Sum", "document_type": "KT Simple"})).unwrap();
        let e = card_result(&mut ctx, &sum, &seeds, None).await.unwrap_err();
        // `{"SUM": None}` (without `aggregate_function_based_on`): 417 like the scenario
        // `get_result Sum without field`.
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::ValidationError,
                "Function SUM requires arguments but none were provided"
            )
        );

        // Group By `status`: null and "" labels as they are.
        let out = chart_get(
            &mut ctx,
            args(json!({"chart_name": "kt4-chart-simple", "refresh": 1})),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            pairs(&out),
            p(&[
                ("\"\"", "10"),
                ("\"Closed\"", "10"),
                ("\"Open\"", "16"),
                ("null", "10")
            ])
        );
        // Count Weekly over a date range: 42 Scheduled Job Types created on 7 Dec 2026 (week 6-12 Dec); 0 is `int` for
        // a period without rows, `float` for a period with rows.
        let out = chart_get(
            &mut ctx,
            args(json!({
                "chart_name": "Background Job Activity", "refresh": 1, "timespan": "Select Date Range",
                "from_date": "2026-11-01", "to_date": "2026-12-31", "time_interval": "Weekly"
            })),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(out["labels"][0], json!("07-11-2026"));
        assert_eq!(out["dates"][0], json!("2026-11-01"));
        assert_eq!(
            out["datasets"][0]["values"],
            json!([0, 0, 0, 0, 0, 42.0, 0, 0, 0])
        );
        // The same chart again: the job `chart-last-synced:<site>:<chart>` is still queued, so `deduplicate` holds back
        // the second enqueue (Inline test queue: two after-commit items are pending and the request is marked for
        // commit).
        chart_get(
            &mut ctx,
            args(json!({"chart_name": "kt4-chart-simple", "refresh": "1"})),
        )
        .await
        .unwrap();
        assert_eq!(ctx.db.after_commit_queue().pending_len(), 2);
        assert!(ctx.flags.commit);

        // `_()` of labels in a language other than `en`: the original text (S-DESK-07).
        ctx.lang = "id".to_owned();
        chart_get(
            &mut ctx,
            args(json!({"chart_name": "kt4-chart-errorlog", "refresh": 1})),
        )
        .await
        .unwrap();
        ctx.lang = "en".to_owned();

        // `frappe.db.exists(dt, dt)`: a Single is treated as existing, no insert.
        let r = karat_doc::desk_widgets::create_dashboard_settings(&mut ctx, "Dashboard Settings")
            .await;
        assert_eq!(r.unwrap(), None);
    }

    #[tokio::test]
    async fn chart_uses_user_permissions() {
        let Some(mut perm) = db_ctx("user_perm@example.com").await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let out = chart_get(
            &mut perm,
            args(json!({"chart_name": "kt4-chart-simple", "refresh": 1})),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(pairs(&out), p(&[("\"Closed\"", "1"), ("\"Open\"", "1")]));

        let Some(mut limited) = db_ctx("user_limited@example.com").await else {
            return;
        };
        // `frappe.get_list` of the source DocType is rejected before the enqueue.
        let e = chart_get(
            &mut limited,
            args(json!({"chart_name": "Background Job Activity", "refresh": 1})),
        )
        .await
        .unwrap_err();
        assert_eq!(e.exc, ExcType::PermissionError);
        assert_eq!(limited.db.after_commit_queue().pending_len(), 0);
        // Group By on Notification Log filtered by `for_user` without rows: None.
        let out = chart_get(
            &mut limited,
            args(json!({"chart_name": "Notifications By Type", "refresh": 1})),
        )
        .await
        .unwrap();
        assert_eq!(out, None);
    }

    /// The number of points is checked while the dates are built; exactly at the limit is still served.
    #[test]
    fn chart_points_are_limited() {
        let from = Date::from_calendar_date(1900, Month::January, 1).unwrap();
        let to = |n: usize| from + Duration::days(i64::try_from(n).unwrap() - 1);
        let daily = |n| dates_from_timegrain(from, to(n), Grain::Daily, 0);
        assert_eq!(daily(CHART_POINTS).unwrap().len(), CHART_POINTS);
        let err = daily(CHART_POINTS + 1).unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        // The same range per year is only hundreds of points.
        let yearly = dates_from_timegrain(from, to(CHART_POINTS + 1), Grain::Yearly, 0).unwrap();
        assert_eq!(yearly.len(), 137);
    }
}
