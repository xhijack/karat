//! Desk calendar and gantt: `frappe/desk/calendar.py` and `frappe/desk/gantt.py`. The `get_events` of Event is in
//! [`crate::misc::notification_log`].

use crate::client_write::get_doc2;
use crate::misc::notification_log::getdate_arg;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::ast::{CmpOp, Criterion, Term};
use karat_db::query::{DatabaseQuery, ExecuteArgs, RunOpts, check_filter_field, exec, py};
use karat_doc::{DocState, lifecycle, shadow};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::user_settings::json_loads_stdlib;
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json, json};

const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
const STR_LIST_NONE: ParamType =
    ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str]), Atom::None]);

/// `frappe._dict(json.loads(text))`.
fn dict_arg(args: &Args, name: &str) -> FrappeResult<Map<String, Json>> {
    let v = json_loads_stdlib(args.str(name).unwrap_or_default())?;
    crate::client_write::py_dict(&v)
}

/// Field `key` (`start` or `end`) of `field_map`: a column of the DocType.
fn date_column<'a>(
    ctx: &mut Ctx,
    field_map: &'a Map<String, Json>,
    valid: &[String],
    key: &str,
    doctype: &str,
) -> FrappeResult<&'a str> {
    let field = field_map.get(key).unwrap_or(&Json::Null);
    match field {
        Json::String(f) if valid.contains(f) => Ok(f),
        other => {
            let shown = py::str_of(other);
            let msg = format!("{shown} is not a valid field of {doctype}");
            Err(ctx.throw(ExcType::ValidationError, msg))
        }
    }
}

/// `get_events(doctype, start, end, field_map, filters=None, fields=None, order_by=None)`: documents whose range
/// overlaps `start..end`, limited by the user's permissions like `frappe.get_list`.
fn get_events<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let start = getdate_arg(ctx, args.get("start"))?.map(|d| d.to_string());
        let env = karat_core::dateutil::ParseEnv::from_clock(ctx.clock.as_ref());
        let end = args.str("end").unwrap_or_default();
        let end = match karat_core::dateutil::data::get_datetime(end, &env)? {
            Some(end) => Some(end.py_str()?),
            None => None,
        };
        let mut field_map = dict_arg(&args, "field_map")?;
        let fields = karat_core::json::parse_json(args.get("fields").unwrap_or(&Json::Null))?;
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        for df in meta.fields.iter().filter(|f| f.fieldtype() == "Color") {
            field_map.insert("color".to_owned(), json!(df.fieldname()));
        }
        let filters = match args.str("filters").filter(|f| !f.is_empty()) {
            Some(f) => json_loads_stdlib(f)?,
            None => json!([]),
        };
        let value = |k: &str| field_map.get(k).cloned().unwrap_or(Json::Null);
        let mut fields = if py::truthy(&fields) {
            py::iterate(&fields).map_err(crate::rest::py_err)?
        } else {
            vec![value("start"), value("end"), value("title"), json!("name")]
        };
        fields.push(value("color"));
        let valid = meta.valid_columns();
        let from = date_column(ctx, &field_map, &valid, "start", &doctype)?;
        let to = date_column(ctx, &field_map, &valid, "end", &doctype)?;
        if !filters.is_array() {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!(
                    "unsupported operand type(s) for +=: '{}' and 'list'",
                    py::type_name(&filters)
                ),
            ));
        }
        let mut wanted: Vec<Json> = Vec::new();
        for field in fields.into_iter().filter(py::truthy) {
            if !wanted.contains(&field) {
                wanted.push(field);
            }
        }
        let order_by = args.get("order_by").cloned().unwrap_or(Json::Null);
        let list = ExecuteArgs::new()
            .set("fields", Json::Array(wanted))
            .set("filters", filters)
            .set("order_by", order_by);
        let mut env = PermEnv::new(ctx, None);
        let query = DatabaseQuery { doctype: &doctype }
            .get_query(&mut env, &list)
            .await?;
        let Some(mut query) = query else {
            return Ok(Some(json!([])));
        };
        for field in [from, to] {
            check_filter_field(&doctype, field, &mut env).await?;
        }
        let table = query.ast().from.clone();
        let either = |a: &str, b: &str| Term::col(&table, a).if_null(Term::col(&table, b));
        for (term, op, bound) in [
            (either(from, to), CmpOp::Le, end),
            (either(to, from), CmpOp::Ge, start),
        ] {
            query.and_where(Criterion::cmp(term, op, Term::val(bound)));
        }
        let mut log = Vec::new();
        let rows = exec::run(&query, &mut env, &RunOpts::default(), &mut log).await?;
        Ok(Some(rows.into_json()))
    })
}

/// `frappe.get_doc(args.doctype, args.name)`.
async fn load(ctx: &mut Ctx, args: &Map<String, Json>) -> FrappeResult<DocState> {
    let part = |k: &str| args.get(k).cloned().unwrap_or(Json::Null);
    get_doc2(ctx, &part("doctype"), &part("name")).await
}

/// Two `set` calls, then `save()`: calendar and gantt move one document.
async fn move_doc(ctx: &mut Ctx, mut st: DocState, dates: Map<String, Json>) -> MethodResult {
    st.update(ctx, &dates).await?;
    st.from_client = true;
    st.shadow_path = Some(shadow::Path::LoadedUpdate);
    lifecycle::save(ctx, &mut st).await?;
    Ok(None)
}

/// Target field name `field_map[key]`; `None` = no field for that side.
fn target(field_map: &Map<String, Json>, key: &str) -> Option<String> {
    field_map.get(key).and_then(Json::as_str).map(str::to_owned)
}

/// `calendar.update_event(args, field_map)`: move one calendar event or change its length. The start side is required
/// (`args[field_map.start]`), the end side may be empty.
fn update_event<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let field_map = dict_arg(&args, "field_map")?;
        let args = dict_arg(&args, "args")?;
        let st = load(ctx, &args).await?;
        let mut dates = Map::new();
        let start = target(&field_map, "start");
        let Some((start, v)) = start.and_then(|k| args.get(&k).cloned().map(|v| (k, v))) else {
            let key = py::repr(field_map.get("start").unwrap_or(&Json::Null));
            return Err(FrappeError::new(ExcType::KeyError, key));
        };
        dates.insert(start, v);
        if let Some(end) = target(&field_map, "end") {
            let v = args.get(&end).cloned().unwrap_or(Json::Null);
            dates.insert(end, v);
        }
        move_doc(ctx, st, dates).await
    })
}

/// `gantt.update_task(args, field_map)`: move one gantt bar or change its length.
fn update_task<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let field_map = dict_arg(&args, "field_map")?;
        let args = dict_arg(&args, "args")?;
        let mut dates = Map::new();
        for key in ["start", "end"] {
            if let Some(field) = target(&field_map, key) {
                dates.insert(field, args.get(key).cloned().unwrap_or(Json::Null));
            }
        }
        let st = load(ctx, &args).await?;
        move_doc(ctx, st, dates).await
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new("frappe.desk.calendar.get_events", get_events).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("start", ParamType::Str),
            Param::required("end", ParamType::Str),
            Param::required("field_map", ParamType::Str),
            Param::optional("filters", STR_NONE),
            Param::optional("fields", STR_LIST_NONE),
            Param::optional("order_by", STR_NONE),
        ]),
    );
    let moved = [
        Param::required("args", ParamType::Str),
        Param::required("field_map", ParamType::Str),
    ];
    reg.method(MethodSpec::new("frappe.desk.calendar.update_event", update_event).params(&moved));
    reg.method(MethodSpec::new("frappe.desk.gantt.update_task", update_task).params(&moved));
}
