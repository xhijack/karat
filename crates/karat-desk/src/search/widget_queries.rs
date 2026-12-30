//! Link queries of the widget dialogs (M6 S34, K-M6-115): `number_card.py:get_cards_for_user` and
//! `dashboard_chart.py:get_charts_for_user` (`frappe/desk/doctype/`, v16.63.1), both with the decorator
//! `validate_and_sanitize_search_inputs`.

use super::pyfn::Cell;
use super::queries::{QueryCall, direct_call, sanitize_inputs};
use super::widget::Rows;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::ast::{Criterion, Selected, Term};
use karat_db::query::{Access, GetQuery, QueryMode, QueryOutput, dbutil, get_query, mysqldb};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

pub const CARDS: &str = "frappe.desk.doctype.number_card.number_card.get_cards_for_user";
pub const CHARTS: &str = "frappe.desk.doctype.dashboard_chart.dashboard_chart.get_charts_for_user";

const NUMBER_CARD: &str = "Number Card";

/// Public cards and the session user's own cards, in modules that are not blocked for the user: name, label, and
/// DocType name. Needs read permission on Number Card, like the chart and HTML block dialogs.
pub fn cards_for_user<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(NUMBER_CARD, "read")).await?;
        let user = ctx.user.clone();
        let modules = karat_perm::hooks::desk::modules_from_all_apps_for_user(ctx, &user).await?;
        let meta = karat_meta::get_meta(ctx, NUMBER_CARD).await?;

        let (fields, no_order) = (Json::Null, Json::Null);
        let mut query = GetQuery::new(NUMBER_CARD, &fields);
        query.filters = Some(&call.filters).filter(|f| !f.is_null());
        query.order_by = Some(&no_order);
        query.access = Access::Ignore;
        query.mode = QueryMode::Qb;
        let built = get_query(&query, &mut CtxEnv::new(ctx)).await;
        let mut select = built.map_err(FrappeError::from)?.ast().clone();

        let table = select.from.clone();
        let col = |field: &str| Term::col(&table, field);
        // `name` is already selected by `get_query`; upstream's `.select(...)` adds it once more.
        for field in ["name", "label", "document_type"] {
            select.select.push(Selected {
                term: col(field),
                alias: None,
            });
        }
        select.wheres.push(Criterion::Any(vec![
            col("owner").eq(Term::val(user)),
            col("is_public").eq(Term::val(1)),
        ]));
        let allowed = modules.into_iter().map(|m| Term::val(m.module_name));
        select.wheres.push(Criterion::Any(vec![
            Criterion::In {
                l: col("module"),
                values: allowed.collect(),
                negated: false,
            },
            col("module").is_null(),
            col("module").eq(Term::val("")),
        ]));
        if !call.txt.is_empty() {
            let pattern = format!("%{}%", call.txt);
            let matches = meta
                .search_fields()
                .into_iter()
                .map(|field| Criterion::Like {
                    l: col(&field),
                    pattern: Term::val(pattern.clone()),
                    negated: false,
                    escape: None,
                });
            select.wheres.push(Criterion::Any(matches.collect()));
        }

        let columns = karat_meta::schema::table_columns(ctx, NUMBER_CARD).await?;
        let mut known = mysqldb::TableColumns::new();
        known.insert(select.from.sql_name(), columns);
        mysqldb::check_columns(&select, &known).map_err(FrappeError::from)?;
        let (sql, params) = karat_db::qb::build(&select.statement())?;
        let mut log = Vec::new();
        let rows = dbutil::sql(&mut ctx.db, &sql, &params, &mut log).await;
        ctx.debug_log.extend(log);
        // Rows are keyed by column name, so the second `name` is rebuilt from the first.
        let order = ["name", "name", "label", "document_type"];
        Ok(Rows::Lists(
            rows?
                .iter()
                .map(|r| {
                    let cell = |f: &&str| r.get(*f).cloned().unwrap_or(Value::Null);
                    order.iter().map(cell).map(Cell::plain).collect()
                })
                .collect(),
        ))
    })
}

/// Public charts and the session user's own charts that the user may read (`frappe.get_list`).
pub fn charts_for_user<'a>(ctx: &'a mut Ctx, call: QueryCall) -> BoxFuture<'a, FrappeResult<Rows>> {
    Box::pin(async move {
        if !sanitize_inputs(ctx, &call).await? {
            return Ok(Rows::Lists(Vec::new()));
        }
        let mut kwargs = Map::new();
        kwargs.insert("fields".into(), json!(["name"]));
        kwargs.insert("filters".into(), call.filters);
        kwargs.insert(
            "or_filters".into(),
            json!({"owner": ctx.user, "is_public": 1}),
        );
        kwargs.insert("as_list".into(), json!(1));
        let rows = match crate::client::frappe_get_list(ctx, "Dashboard Chart", kwargs).await? {
            QueryOutput::Lists(rows) => rows,
            QueryOutput::Dicts(rows) => rows
                .into_iter()
                .map(|r| r.into_values().collect())
                .collect(),
            QueryOutput::Pluck(values) => values.into_iter().map(|v| vec![v]).collect(),
        };
        Ok(Rows::Lists(
            rows.into_iter()
                .map(|r| r.into_iter().map(Cell::plain).collect())
                .collect(),
        ))
    })
}

fn cards_method(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let call = direct_call(&args);
        Ok(Some(cards_for_user(ctx, call).await?.to_json()))
    })
}

fn charts_method(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let call = direct_call(&args);
        Ok(Some(charts_for_user(ctx, call).await?.to_json()))
    })
}

pub fn register(reg: &mut Registry) {
    let filters = ParamType::Union(&[Atom::Str, Atom::List, Atom::DictStrAny]);
    let params = [
        Param::required("doctype", ParamType::Str),
        Param::required("txt", ParamType::Str),
        Param::required("searchfield", ParamType::Str),
        Param::required("start", ParamType::Int),
        Param::required("page_len", ParamType::Int),
        Param::required("filters", filters),
    ];
    reg.method(MethodSpec::new(CARDS, cards_method).params(&params));
    reg.method(MethodSpec::new(CHARTS, charts_method).params(&params));
}
