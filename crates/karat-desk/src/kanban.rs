//! Whitelisted methods of `frappe/desk/doctype/kanban_board/kanban_board.py` (M6 s33, K-M6-115): Desk Kanban boards v1
//! (the card order is stored in the board) and v2 (cards are loaded per page through reportview). The DocType
//! controller is in `karat_doc::kanban_board`, the row permissions (`permission_query_conditions`, `has_permission`) in
//! `karat_perm::hooks`.
//!
//! Permissions follow upstream: arranging cards only needs `read` on the board and `write` on the reference DocType,
//! because writing the board belongs only to its creator. Card counts always follow the same row permissions as the
//! cards (DEV-113).

use crate::client::frappe_get_list;
use crate::client_write::{get_doc2, response_doc, set_doc_value};
use crate::reportview::{self, Data};
use crate::search::link_title;
use indexmap::IndexMap;
use karat_core::json::{as_json, parse_json, py_json_dumps};
use karat_core::pystr::{cint, truthy};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_db::query::{QueryOutput, py};
use karat_doc::kanban_board::DOCTYPE;
use karat_doc::{AsDict, DocState, child, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

const MODULE: &str = "frappe.desk.doctype.kanban_board.kanban_board";

/// `str | dict`.
const STR_DICT: ParamType = ParamType::Union(&[Atom::Str, Atom::Dict]);
/// `str | list`.
const STR_LIST: ParamType = ParamType::Union(&[Atom::Str, Atom::List]);
/// `str | list | None`.
const STR_LIST_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::None]);
/// `str | int | None`.
const STR_INT_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::Int, Atom::None]);
/// `str | None`.
const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);

/// Default `kanban_page_length`.
const PAGE_LENGTH: i64 = 50;
/// Maximum number of lanes in `get_kanban_group_values`.
const LANE_LIMIT: usize = 20;
/// `_assign` rows that are scanned for the assignee lanes.
const ASSIGN_SCAN_LIMIT: i64 = 5000;

/// `frappe.throw(msg, title=_("Kanban Board"))`.
fn throw_titled(ctx: &mut Ctx, msg: &str) -> FrappeError {
    ctx.throw_with(MsgPrint::new(msg).title("Kanban Board").indicator("red"))
}

fn str_arg(args: &Args, name: &str) -> String {
    args.str(name).unwrap_or_default().to_owned()
}

/// Document field value as text (`None` becomes empty).
fn text(doc: &Document, field: &str) -> String {
    doc.get(field).map(pyval::cstr).unwrap_or_default()
}

/// `frappe.get_doc("Kanban Board", board_name)`.
async fn load_board(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    get_doc2(ctx, &json!(DOCTYPE), &json!(name)).await
}

/// `Document.__json__()` = `as_dict(no_nulls=True)`.
fn doc_json(st: &DocState) -> FrappeResult<Json> {
    response_doc(st, AsDict { no_nulls: true })
}

fn columns(st: &DocState) -> &[Document] {
    st.doc.children.get("columns").map_or(&[], Vec::as_slice)
}

fn columns_mut(st: &mut DocState) -> &mut Vec<Document> {
    st.doc.children.entry("columns".to_owned()).or_default()
}

/// `doc.columns` in the response.
fn columns_json(st: &DocState) -> FrappeResult<Json> {
    columns(st)
        .iter()
        .map(|c| karat_doc::as_dict(c, &st.metas, AsDict { no_nulls: true }).map(Json::Object))
        .collect::<FrappeResult<Vec<_>>>()
        .map(Json::Array)
}

fn is_column(col: &Document, name: &str) -> bool {
    col.get("column_name").and_then(pyval::as_str) == Some(name)
}

/// `board.save(ignore_permissions=True)`, then `publish_kanban_board_update(saved)`.
async fn save_order(ctx: &mut Ctx, board: &mut DocState) -> FrappeResult<()> {
    board.flags.ignore_permissions = true;
    lifecycle::save(ctx, board).await?;
    let reference = text(&board.doc, "reference_doctype");
    let msg = RealtimeMsg::new(
        "kanban_board_update",
        json!({
            "board_name": board.doc.get("name").map_or(Json::Null, Value::to_json),
            "reference_doctype": reference,
        }),
    )
    .doctype(reference);
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

/// `@frappe.whitelist() def get_kanban_boards(doctype: str)`.
fn get_kanban_boards<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut kwargs = Map::new();
        kwargs.insert(
            "fields".into(),
            json!([
                "name",
                "filters",
                "reference_doctype",
                "private",
                "is_standard",
                "use_kanban_v2"
            ]),
        );
        kwargs.insert(
            "filters".into(),
            json!({"reference_doctype": str_arg(&args, "doctype")}),
        );
        Ok(Some(frappe_get_list(ctx, DOCTYPE, kwargs).await?.to_json()))
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Cards per column, loaded per page (v2)
// ---------------------------------------------------------------------------------------------------------------

/// Result of `get_kanban_reportview_args()`.
struct PageArgs {
    board_name: String,
    column_name: String,
    start: i64,
    page_length: i64,
    data: Data,
}

/// `get_kanban_reportview_args()`: the list view arguments from the request plus Kanban paging.
async fn reportview_args(ctx: &mut Ctx) -> FrappeResult<PageArgs> {
    let mut data = ctx.form_dict.clone();
    let board = data.shift_remove("board_name");
    let column = data.shift_remove("column_name");
    // The default `data.pop("start", 0)` is evaluated first, so `start` is always dropped.
    let start = data.shift_remove("start");
    let start = data
        .shift_remove("kanban_start")
        .or(start)
        .map_or(0, |v| cint(&v));
    let page_length = match data
        .shift_remove("kanban_page_length")
        .map_or(PAGE_LENGTH, |v| cint(&v))
    {
        0 => PAGE_LENGTH,
        n => n,
    };
    let Some(board) = board.filter(truthy) else {
        return Err(throw_titled(ctx, "Board name is required"));
    };
    reportview::clean_params(&mut data);
    reportview::validate_args(ctx, &mut data).await?;
    let name = |v: &Json| pyval::cstr(&pyval::from_json(v));
    Ok(PageArgs {
        board_name: name(&board),
        column_name: column.as_ref().map(name).unwrap_or_default(),
        start,
        page_length,
        data,
    })
}

/// `get_kanban_board_context(board_name)`: a board that may be read and its columns that are not archived.
async fn board_context(ctx: &mut Ctx, name: &str) -> FrappeResult<(DocState, Vec<String>)> {
    let board = load_board(ctx, name).await?;
    karat_perm::has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "read").doc(&board.doc)).await?;
    let reference = text(&board.doc, "reference_doctype");
    karat_perm::has_permission_or_throw(ctx, HasPerm::new(&reference, "read")).await?;
    let names = columns(&board)
        .iter()
        .filter(|c| c.get("status").and_then(pyval::as_str) != Some("Archived"))
        .map(|c| text(c, "column_name"))
        .collect();
    Ok((board, names))
}

/// `_kanban_filter_key(filt)`: the first four elements; list elements are compared by their content.
fn filter_key(filt: &Json) -> FrappeResult<Vec<Json>> {
    let unhashable = |v: &Json| {
        FrappeError::new(
            ExcType::TypeError,
            format!(
                "cannot use 'tuple' as a set element (unhashable type: '{}')",
                py::type_name(v)
            ),
        )
    };
    let parts = match filt {
        Json::Array(items) => items.iter().take(4).cloned().collect(),
        other => vec![other.clone()],
    };
    for part in &parts {
        match part {
            Json::Object(_) => return Err(unhashable(part)),
            Json::Array(inner) => {
                if let Some(bad) = inner.iter().find(|v| v.is_array() || v.is_object()) {
                    return Err(unhashable(bad));
                }
            }
            _ => {}
        }
    }
    Ok(parts)
}

/// `iter(filters or [])`.
fn filter_rows(filters: &Json) -> FrappeResult<Vec<Json>> {
    if !truthy(filters) {
        return Ok(Vec::new());
    }
    py::iterate(filters).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))
}

/// `merge_kanban_filters(board, filters)`: board filters that are not in the request yet are added at the end.
fn merge_filters(board: &Document, filters: &Json) -> FrappeResult<Vec<Json>> {
    let mut merged = filter_rows(filters)?;
    let Some(saved) = board.get("filters").filter(|v| pyval::truthy(v)) else {
        return Ok(merged);
    };
    let saved = filter_rows(&parse_json(&saved.to_json())?)?;
    if saved.is_empty() {
        return Ok(merged);
    }
    let existing = merged
        .iter()
        .map(filter_key)
        .collect::<FrappeResult<Vec<_>>>()?;
    for filt in saved {
        if !existing.contains(&filter_key(&filt)?) {
            merged.push(filt);
        }
    }
    Ok(merged)
}

/// `column_filter(doctype, field_name, column_name, filters)`.
fn column_filter(doctype: &str, field: &str, column: &str, filters: &[Json]) -> Json {
    let mut out = filters.to_vec();
    out.push(json!([doctype, field, "=", column]));
    Json::Array(out)
}

/// `fetch_kanban_column_cards(...)`: one page of cards as a `reportview.compress` result, with Link titles.
async fn column_cards(
    ctx: &mut Ctx,
    data: &Data,
    filters: Json,
    start: i64,
    page_length: i64,
) -> FrappeResult<Json> {
    let mut query = data.clone();
    query.insert("start".into(), json!(start));
    query.insert("page_length".into(), json!(page_length));
    query.insert("filters".into(), filters);
    let Some(rows) = reportview::execute(ctx, &query).await? else {
        return Err(reportview::compress_not_run());
    };
    let cards = reportview::compress(ctx, rows).await?;
    reportview::send_compressed_link_titles(ctx, &query, &cards).await?;
    Ok(cards)
}

/// Number of cards in one column that the session user may read (DEV-113).
async fn readable_count(ctx: &mut Ctx, doctype: &str, filters: &Json) -> FrappeResult<Json> {
    let mut kwargs = Map::new();
    kwargs.insert("filters".into(), filters.clone());
    kwargs.insert("fields".into(), json!([{"COUNT": "*", "as": "_count"}]));
    kwargs.insert("order_by".into(), Json::Null);
    let total = match frappe_get_list(ctx, doctype, kwargs).await? {
        QueryOutput::Dicts(rows) => rows
            .first()
            .map_or(0, |r| karat_core::meta::value_cint(r.get("_count"))),
        _ => 0,
    };
    Ok(json!(total))
}

/// Errors that `except Exception` must not swallow: the server has already closed the transaction (K-M6-64), or a D-4
/// answer.
fn must_raise(e: &FrappeError) -> bool {
    matches!(
        e.exc,
        ExcType::QueryDeadlockError | ExcType::NotImplementedError
    )
}

/// `get_kanban_column_counts(...)`: one `group by` query; if it fails, counted per column.
async fn column_counts(
    ctx: &mut Ctx,
    doctype: &str,
    field: &str,
    filters: &[Json],
    names: &[String],
) -> FrappeResult<IndexMap<String, Json>> {
    let mut counts: IndexMap<String, Json> = names.iter().map(|n| (n.clone(), json!(0))).collect();
    if names.is_empty() {
        return Ok(counts);
    }
    let mut kwargs = Map::new();
    kwargs.insert("filters".into(), Json::Array(filters.to_vec()));
    kwargs.insert("group_by".into(), json!(field));
    kwargs.insert(
        "fields".into(),
        json!([format!("{field} as name"), {"COUNT": "*", "as": "_count"}]),
    );
    kwargs.insert("order_by".into(), Json::Null);
    kwargs.insert("limit".into(), json!(0));
    match frappe_get_list(ctx, doctype, kwargs).await {
        Ok(QueryOutput::Dicts(rows)) => {
            for row in rows {
                let name = row.get("name").and_then(pyval::as_str);
                if let Some(slot) = name.and_then(|n| counts.get_mut(n)) {
                    *slot = json!(karat_core::meta::value_cint(row.get("_count")));
                }
            }
        }
        Ok(_) => {}
        Err(e) if must_raise(&e) => return Err(e),
        Err(e) => {
            karat_doc::error_log::log_error(ctx, "Kanban column count group-by failed", &e).await?;
            for name in names {
                let filters = column_filter(doctype, field, name, filters);
                let n = readable_count(ctx, doctype, &filters).await?;
                counts.insert(name.clone(), n);
            }
        }
    }
    Ok(counts)
}

/// `@frappe.whitelist() @frappe.read_only() def get_kanban_board_data()`: the count and the first page of every column.
fn get_kanban_board_data<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let page = reportview_args(ctx).await?;
        let (board, names) = board_context(ctx, &page.board_name).await?;
        let doctype = text(&board.doc, "reference_doctype");
        let field = text(&board.doc, "field_name");
        let filters = merge_filters(&board.doc, page.data.get("filters").unwrap_or(&Json::Null))?;
        let counts = column_counts(ctx, &doctype, &field, &filters, &names).await?;
        let mut out = Map::new();
        for name in &names {
            let filters = column_filter(&doctype, &field, name, &filters);
            let cards = column_cards(ctx, &page.data, filters, 0, page.page_length).await?;
            let total = counts.get(name).cloned().unwrap_or(json!(0));
            out.insert(name.clone(), json!({"total": total, "cards": cards}));
        }
        Ok(Some(json!({"columns": out})))
    })
}

/// `@frappe.whitelist() @frappe.read_only() def get_kanban_column_page()`: the next page of one column.
fn get_kanban_column_page<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let page = reportview_args(ctx).await?;
        if page.column_name.is_empty() {
            return Err(throw_titled(ctx, "Column name is required"));
        }
        let (board, names) = board_context(ctx, &page.board_name).await?;
        if !names.contains(&page.column_name) {
            return Err(throw_titled(ctx, "Invalid column"));
        }
        let doctype = text(&board.doc, "reference_doctype");
        let field = text(&board.doc, "field_name");
        let filters = merge_filters(&board.doc, page.data.get("filters").unwrap_or(&Json::Null))?;
        let filters = column_filter(&doctype, &field, &page.column_name, &filters);
        let cards = column_cards(
            ctx,
            &page.data,
            filters.clone(),
            page.start,
            page.page_length,
        )
        .await?;
        let total = readable_count(ctx, &doctype, &filters).await?;
        Ok(Some(json!({"total": total, "cards": cards})))
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Lanes (Group)
// ---------------------------------------------------------------------------------------------------------------

/// `validate_kanban_group_by(board, group_by)`: only fields that the board offers in the Group menu.
async fn validate_group_by(ctx: &mut Ctx, board: &Document, group_by: &str) -> FrappeResult<()> {
    let allowed = if group_by == "_assign" {
        // Empty means on, as on the page.
        board
            .get("show_assigned_to")
            .is_none_or(|v| v.is_null() || karat_core::meta::value_cint(Some(v)) != 0)
    } else {
        let offered = board
            .children
            .get("group_by_fields")
            .is_some_and(|rows| rows.iter().any(|r| text(r, "fieldname") == group_by))
            && !group_by.is_empty();
        offered
            && karat_meta::get_meta(ctx, &text(board, "reference_doctype"))
                .await?
                .get_field(group_by)
                .is_some()
    };
    if allowed {
        Ok(())
    } else {
        Err(throw_titled(ctx, "Invalid group field"))
    }
}

/// Number of cards per assignee (`Counter`, order of appearance) and cards without an assignee.
fn count_assignees(raws: &[Value]) -> FrappeResult<(IndexMap<Json, i64>, i64)> {
    let mut counter: IndexMap<Json, i64> = IndexMap::new();
    let mut unset = 0;
    for raw in raws {
        let users = if pyval::truthy(raw) {
            filter_rows(&parse_json(&raw.to_json())?)?
        } else {
            Vec::new()
        };
        if users.is_empty() {
            unset += 1;
        }
        for user in users {
            *counter.entry(user).or_insert(0) += 1;
        }
    }
    Ok((counter, unset))
}

fn lane(value: Json, count: i64) -> Json {
    json!({"value": value, "label": value, "count": count})
}

/// `@frappe.whitelist() @frappe.read_only() def get_kanban_group_values(board_name: str, group_by: str, filters: str |
/// list | None = None)`: lane values, most frequent first.
fn get_kanban_group_values<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let group_by = str_arg(&args, "group_by");
        let (board, _) = board_context(ctx, &str_arg(&args, "board_name")).await?;
        let doctype = text(&board.doc, "reference_doctype");
        validate_group_by(ctx, &board.doc, &group_by).await?;
        let filters = match args.get("filters").filter(|v| truthy(v)) {
            Some(v) => parse_json(v)?,
            None => Json::Null,
        };
        let merged = Json::Array(merge_filters(&board.doc, &filters)?);
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), merged);
        let mut lanes = Vec::new();
        let mut unset = 0;
        if group_by == "_assign" {
            kwargs.insert("pluck".into(), json!("_assign"));
            kwargs.insert("limit".into(), json!(ASSIGN_SCAN_LIMIT));
            let raws = match frappe_get_list(ctx, &doctype, kwargs).await? {
                QueryOutput::Pluck(vals) => vals,
                _ => Vec::new(),
            };
            let (counter, none) = count_assignees(&raws)?;
            unset = none;
            let mut top: Vec<(Json, i64)> = counter.into_iter().collect();
            // `Counter.most_common(limit)`: equal counts stay in order of first appearance.
            top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            lanes.extend(top.into_iter().take(LANE_LIMIT).map(|(u, n)| lane(u, n)));
        } else {
            kwargs.insert(
                "fields".into(),
                json!([format!("{group_by} as value"), {"COUNT": "*", "as": "_count"}]),
            );
            kwargs.insert("group_by".into(), json!(group_by));
            kwargs.insert("order_by".into(), json!("_count desc"));
            kwargs.insert("limit".into(), json!(LANE_LIMIT + 1));
            let rows = match frappe_get_list(ctx, &doctype, kwargs).await? {
                QueryOutput::Dicts(rows) => rows,
                _ => Vec::new(),
            };
            for row in rows {
                let value = row.get("value").map_or(Json::Null, Value::to_json);
                let count = karat_core::meta::value_cint(row.get("_count"));
                if value.is_null() || value == json!("") {
                    unset += count;
                } else {
                    lanes.push(lane(value, count));
                }
            }
            lanes.truncate(LANE_LIMIT);
            set_link_lane_labels(ctx, &doctype, &group_by, &mut lanes).await?;
        }
        Ok(Some(json!({"lanes": lanes, "unset": unset})))
    })
}

/// `set_link_lane_labels(doctype, group_by, lanes)`: Link lanes get the title of their document, as in the list view.
async fn set_link_lane_labels(
    ctx: &mut Ctx,
    doctype: &str,
    group_by: &str,
    lanes: &mut [Json],
) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let options = meta
        .get_field(group_by)
        .filter(|df| df.fieldtype() == "Link")
        .and_then(|df| df.options().map(str::to_owned));
    let Some(options) = options.filter(|_| !lanes.is_empty()) else {
        return Ok(());
    };
    let Some(title_field) = link_title::get_link_title_field(ctx, &options).await? else {
        return Ok(());
    };
    let names: Vec<Json> = lanes.iter().map(|l| l["value"].clone()).collect();
    let titles: IndexMap<String, Json> =
        link_title::get_link_titles(ctx, &options, &title_field, &names, false)
            .await?
            .into_iter()
            .collect();
    for lane in lanes {
        let title = lane["value"]
            .as_str()
            .and_then(|v| titles.get(v))
            .filter(|t| truthy(t));
        if let Some(title) = title.cloned() {
            lane["label"] = title;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Columns and board settings (need `write` on the board)
// ---------------------------------------------------------------------------------------------------------------

/// `frappe.get_doc("Kanban Board", board_name)`, then `check_permission("write")`.
async fn load_for_write(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    let st = load_board(ctx, name).await?;
    lifecycle::check_permission(ctx, &st, "write").await?;
    Ok(st)
}

/// `@frappe.whitelist() def add_column(board_name: str, column_title: str)`.
fn add_column<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let title = str_arg(&args, "column_title");
        let mut st = load_for_write(ctx, &str_arg(&args, "board_name")).await?;
        if columns(&st).iter().any(|c| is_column(c, &title)) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!("Column <b>{title}</b> already exist."),
            ));
        }
        child::append(
            &mut st.doc,
            &st.metas,
            "columns",
            Value::Json(json!({"column_name": title})),
        )?;
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(columns_json(&st)?))
    })
}

/// Set one field on every column named `name`.
fn set_on_column(st: &mut DocState, name: &str, field: &str, value: &str) {
    for col in columns_mut(st).iter_mut().filter(|c| is_column(c, name)) {
        col.set(field, Value::from(value));
    }
}

/// `@frappe.whitelist() def archive_restore_column(board_name: str, column_title: str, status: str)`.
fn archive_restore_column<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = load_for_write(ctx, &str_arg(&args, "board_name")).await?;
        let (title, status) = (str_arg(&args, "column_title"), str_arg(&args, "status"));
        set_on_column(&mut st, &title, "status", &status);
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(columns_json(&st)?))
    })
}

/// `@frappe.whitelist() def set_indicator(board_name: str, column_name: str, indicator: str)`.
fn set_indicator<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = load_for_write(ctx, &str_arg(&args, "board_name")).await?;
        let (name, indicator) = (str_arg(&args, "column_name"), str_arg(&args, "indicator"));
        set_on_column(&mut st, &name, "indicator", &indicator);
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(doc_json(&st)?))
    })
}

/// New column order: the columns named in `order`, then the rest.
fn reorder(mut old: Vec<Document>, order: &[Json]) -> Vec<Document> {
    let mut new = Vec::with_capacity(old.len());
    for name in order {
        let mut rest = Vec::with_capacity(old.len());
        for col in old {
            let same = name.as_str().is_some_and(|n| is_column(&col, n));
            if same { &mut new } else { &mut rest }.push(col);
        }
        old = rest;
    }
    new.extend(old);
    new
}

/// `@frappe.whitelist() def update_column_order(board_name: str, order: str | list)`: the column rows are written
/// again.
fn update_column_order<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = load_for_write(ctx, &str_arg(&args, "board_name")).await?;
        let order = parse_json(args.get("order").unwrap_or(&Json::Null))?;
        let order =
            py::iterate(&order).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))?;
        let old = std::mem::take(columns_mut(&mut st));
        for col in reorder(old, &order) {
            let mut row = Map::new();
            for f in ["column_name", "status", "order", "indicator"] {
                row.insert(f.into(), col.get(f).map_or(Json::Null, Value::to_json));
            }
            child::append(
                &mut st.doc,
                &st.metas,
                "columns",
                Value::Json(Json::Object(row)),
            )?;
        }
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(doc_json(&st)?))
    })
}

/// `@frappe.whitelist() def save_settings(board_name: str, settings: str | dict) -> Document`.
fn save_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let settings = parse_json(args.get("settings").unwrap_or(&Json::Null))?;
        let mut st = load_for_write(ctx, &str_arg(&args, "board_name")).await?;
        let Some(fields) = settings.get("fields") else {
            return Err(FrappeError::new(ExcType::KeyError, "'fields'"));
        };
        let fields = match fields {
            Json::String(s) => s.clone(),
            other => py_json_dumps(other),
        };
        st.doc.set("fields", Value::Str(fields));
        if let Some(show) = settings.get("show_labels") {
            st.doc.set("show_labels", pyval::from_json(show));
        }
        lifecycle::save(ctx, &mut st).await?;
        let mut resp = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default())?;
        let fields = parse_json(resp.get("fields").unwrap_or(&Json::Null))?;
        resp.insert("fields".into(), fields);
        Ok(Some(Json::Object(resp)))
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Card order (v1)
// ---------------------------------------------------------------------------------------------------------------

/// `get_kanban_column_order_and_index(board, colname)`: the stored order (can be `None`) and the column index.
fn column_order(ctx: &mut Ctx, board: &DocState, name: &str) -> FrappeResult<(Json, usize)> {
    let Some(i) = columns(board).iter().position(|c| is_column(c, name)) else {
        return Err(throw_titled(ctx, "Invalid column"));
    };
    let order = columns(board)[i]
        .get("order")
        .map_or(Json::Null, Value::to_json);
    Ok((parse_json(&order)?, i))
}

/// `list.<attr>` on a value that is not a list.
fn as_list<'a>(v: &'a mut Json, attr: &str) -> FrappeResult<&'a mut Vec<Json>> {
    let t = py::type_name(v);
    v.as_array_mut().ok_or_else(|| {
        FrappeError::new(
            ExcType::AttributeError,
            format!("'{t}' object has no attribute '{attr}'"),
        )
    })
}

/// Index of Python's `list.pop`/`list.insert`.
fn py_index(v: &Json) -> FrappeResult<i64> {
    match v {
        Json::Bool(b) => Ok(i64::from(*b)),
        other => other.as_i64().ok_or_else(|| {
            FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    py::type_name(other)
                ),
            )
        }),
    }
}

/// `list.pop(i)`.
fn py_pop(items: &mut Vec<Json>, i: i64) -> FrappeResult<Json> {
    let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
    let at = if i < 0 { i.saturating_add(len) } else { i };
    if at < 0 || at >= len {
        return Err(FrappeError::new(
            ExcType::IndexError,
            "pop index out of range",
        ));
    }
    Ok(items.remove(usize::try_from(at).unwrap_or_default()))
}

/// `list.insert(i, item)`: an index out of range is clamped.
fn py_insert(items: &mut Vec<Json>, i: i64, item: Json) {
    let len = i64::try_from(items.len()).unwrap_or(i64::MAX);
    let at = if i < 0 { i.saturating_add(len) } else { i }.clamp(0, len);
    items.insert(usize::try_from(at).unwrap_or_default(), item);
}

/// `board.columns[i].order = frappe.as_json(order)`.
fn set_order(board: &mut DocState, i: usize, order: &Json) {
    if let Some(col) = columns_mut(board).get_mut(i) {
        col.set("order", Value::Str(as_json(order)));
    }
}

/// `@frappe.whitelist() def update_order(board_name: str, order: str | dict)`: `[board, []]`. Without `write` on the
/// reference DocType the board is returned as it is.
fn update_order<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut board = load_board(ctx, &str_arg(&args, "board_name")).await?;
        lifecycle::check_permission(ctx, &board, "read").await?;
        let doctype = text(&board.doc, "reference_doctype");
        if !karat_perm::has_permission(ctx, HasPerm::new(&doctype, "write").quiet()).await? {
            return Ok(Some(json!([doc_json(&board)?, []])));
        }
        let field = json!(text(&board.doc, "field_name"));
        let order = parse_json(args.get("order").unwrap_or(&Json::Null))?;
        let Json::Object(order) = order else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                format!(
                    "'{}' object has no attribute 'items'",
                    py::type_name(&order)
                ),
            ));
        };
        for (name, cards) in &order {
            let cards =
                py::iterate(cards).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))?;
            let mut valid = Vec::new();
            for card in cards {
                // The order of a v1 board can still name documents that were deleted or moved to another column.
                if card_column(ctx, &doctype, &card, &field).await? == Json::String(name.clone()) {
                    valid.push(card);
                }
            }
            let valid = py_json_dumps(&Json::Array(valid));
            set_on_column(&mut board, name, "order", &valid);
        }
        save_order(ctx, &mut board).await?;
        Ok(Some(json!([doc_json(&board)?, []])))
    })
}

/// `frappe.db.get_value(doctype, card, fieldname)`.
async fn card_column(
    ctx: &mut Ctx,
    doctype: &str,
    card: &Json,
    field: &Json,
) -> FrappeResult<Json> {
    let mut log = Vec::new();
    let got = dbutil::get_value(
        &mut CtxEnv::new(ctx),
        doctype,
        Some(card).filter(|c| !c.is_null()),
        field,
        &ValuesOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    Ok(got
        .map_err(FrappeError::from)?
        .as_ref()
        .map_or(Json::Null, OneValue::to_json))
}

/// Order of two columns after one card is moved from `old` in the source column to `new` in the target column. `to`
/// `None`: the column is the same, one list. A source column that is empty or has no order yet changes nothing.
fn move_card(from: &mut Json, to: Option<&mut Json>, old: &Json, new: &Json) -> FrappeResult<()> {
    if !truthy(from) {
        return Ok(());
    }
    let new = py_index(new);
    let pop = |from: &mut Json| -> FrappeResult<Json> {
        let old = py_index(old)?;
        py_pop(as_list(from, "pop")?, old)
    };
    match to {
        None => {
            let card = pop(from)?;
            py_insert(as_list(from, "insert")?, new?, card);
        }
        Some(to) => {
            let to = as_list(to, "insert")?;
            let card = pop(from)?;
            py_insert(to, new?, card);
        }
    }
    Ok(())
}

/// `@frappe.whitelist() def update_order_for_single_card(board_name: str, docname: str, from_colname: str, to_colname:
/// str, old_index: str | int | None = None, new_index: str | int | None = None, from_order: str | list | None = None,
/// to_order: str | list | None = None)`.
fn update_order_for_single_card<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut board = load_board(ctx, &str_arg(&args, "board_name")).await?;
        lifecycle::check_permission(ctx, &board, "read").await?;
        let doctype = text(&board.doc, "reference_doctype");
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "write")).await?;
        let field = text(&board.doc, "field_name");
        let (from_name, to_name) = (str_arg(&args, "from_colname"), str_arg(&args, "to_colname"));
        let (mut from, from_idx) = column_order(ctx, &board, &from_name)?;
        let (mut to, to_idx) = column_order(ctx, &board, &to_name)?;
        let given = |k: &str| args.get(k).filter(|v| !v.is_null());
        if let (Some(f), Some(t)) = (given("from_order"), given("to_order")) {
            from = parse_json(f)?;
            to = parse_json(t)?;
        } else {
            let old = parse_json(args.get("old_index").unwrap_or(&Json::Null))?;
            let new = parse_json(args.get("new_index").unwrap_or(&Json::Null))?;
            if from_name == to_name {
                move_card(&mut from, None, &old, &new)?;
                to = from.clone();
            } else {
                move_card(&mut from, Some(&mut to), &old, &new)?;
            }
        }
        set_order(&mut board, from_idx, &from);
        set_order(&mut board, to_idx, &to);
        save_order(ctx, &mut board).await?;
        set_doc_value(
            ctx,
            &doctype,
            json!(str_arg(&args, "docname")),
            json!(field),
            json!(to_name),
        )
        .await?;
        Ok(Some(doc_json(&board)?))
    })
}

/// `@frappe.whitelist() def add_card(board_name: str, docname: str, colname: str)`: a new card at the top of the
/// column.
fn add_card<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut board = load_board(ctx, &str_arg(&args, "board_name")).await?;
        lifecycle::check_permission(ctx, &board, "read").await?;
        let doctype = text(&board.doc, "reference_doctype");
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(&doctype, "write")).await?;
        let (mut order, i) = column_order(ctx, &board, &str_arg(&args, "colname"))?;
        as_list(&mut order, "insert")?.insert(0, json!(str_arg(&args, "docname")));
        set_order(&mut board, i, &order);
        save_order(ctx, &mut board).await?;
        Ok(Some(doc_json(&board)?))
    })
}

/// `@frappe.whitelist() def quick_kanban_board(doctype: str, board_name: str, field_name: str, project: str | None =
/// None)`: a new board with one column per option of the field.
fn quick_kanban_board<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = str_arg(&args, "doctype");
        let field_name = str_arg(&args, "field_name");
        let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        st.doc.set(
            "kanban_board_name",
            Value::Str(str_arg(&args, "board_name")),
        );
        st.doc
            .set("reference_doctype", Value::from(doctype.as_str()));
        st.doc.set("field_name", Value::from(field_name.as_str()));
        if let Some(project) = args.str("project").filter(|p| !p.is_empty()) {
            st.doc.set(
                "filters",
                Value::Str(format!(r#"[["Task","project","=","{project}"]]"#)),
            );
        }
        let options = meta
            .fields
            .iter()
            .rfind(|df| df.fieldname() == Some(field_name.as_str()))
            .and_then(|df| df.options())
            .unwrap_or_default();
        for column in options.split('\n').filter(|c| !c.is_empty()) {
            child::append(
                &mut st.doc,
                &st.metas,
                "columns",
                Value::Json(json!({"column_name": column})),
            )?;
        }
        if ["Note", "ToDo"].contains(&doctype.as_str()) {
            st.doc.set("private", Value::Int(1));
        }
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(doc_json(&st)?))
    })
}

/// Register the Kanban Board methods.
pub fn register(reg: &mut Registry) {
    let str_ = |name| Param::required(name, ParamType::Str);
    let opt = |name, ty| Param::with_default(name, ty);
    let m = |name: &str, f| MethodSpec::new(&format!("{MODULE}.{name}"), f);
    reg.method(m("get_kanban_boards", get_kanban_boards).params(&[str_("doctype")]));
    reg.method(m("get_kanban_board_data", get_kanban_board_data));
    reg.method(m("get_kanban_column_page", get_kanban_column_page));
    reg.method(
        m("get_kanban_group_values", get_kanban_group_values).params(&[
            str_("board_name"),
            str_("group_by"),
            opt("filters", STR_LIST_NONE),
        ]),
    );
    reg.method(m("add_column", add_column).params(&[str_("board_name"), str_("column_title")]));
    reg.method(
        m("archive_restore_column", archive_restore_column).params(&[
            str_("board_name"),
            str_("column_title"),
            str_("status"),
        ]),
    );
    reg.method(
        m("update_order", update_order)
            .params(&[str_("board_name"), Param::required("order", STR_DICT)]),
    );
    reg.method(
        m("update_order_for_single_card", update_order_for_single_card).params(&[
            str_("board_name"),
            str_("docname"),
            str_("from_colname"),
            str_("to_colname"),
            opt("old_index", STR_INT_NONE),
            opt("new_index", STR_INT_NONE),
            opt("from_order", STR_LIST_NONE),
            opt("to_order", STR_LIST_NONE),
        ]),
    );
    reg.method(m("add_card", add_card).params(&[
        str_("board_name"),
        str_("docname"),
        str_("colname"),
    ]));
    reg.method(m("quick_kanban_board", quick_kanban_board).params(&[
        str_("doctype"),
        str_("board_name"),
        str_("field_name"),
        opt("project", STR_NONE),
    ]));
    reg.method(
        m("update_column_order", update_column_order)
            .params(&[str_("board_name"), Param::required("order", STR_LIST)]),
    );
    reg.method(m("set_indicator", set_indicator).params(&[
        str_("board_name"),
        str_("column_name"),
        str_("indicator"),
    ]));
    reg.method(
        m("save_settings", save_settings)
            .params(&[str_("board_name"), Param::required("settings", STR_DICT)]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn board(filters: &str) -> Document {
        let mut d = Document::new(DOCTYPE);
        d.set("filters", Value::from(filters));
        d
    }

    #[test]
    fn board_filters_not_duplicated() {
        let b = board(
            r#"[["ToDo","status","in",["Open","Closed"],false],["ToDo","priority","=","High"]]"#,
        );
        let req = json!([["ToDo", "status", "in", ["Open", "Closed"]]]);
        assert_eq!(
            merge_filters(&b, &req).unwrap(),
            vec![
                json!(["ToDo", "status", "in", ["Open", "Closed"]]),
                json!(["ToDo", "priority", "=", "High"]),
            ]
        );
        assert_eq!(
            merge_filters(&board(""), &Json::Null).unwrap(),
            Vec::<Json>::new()
        );
        assert_eq!(merge_filters(&board("[]"), &req).unwrap().len(), 1);
        let bad = merge_filters(&b, &json!([["ToDo", "status", "=", {"a": 1}]])).unwrap_err();
        assert_eq!(bad.exc, ExcType::TypeError);
    }

    #[test]
    fn move_card_like_python_list() {
        let idx = |i: i64| json!(i);
        let (mut a, mut b) = (json!(["1", "2", "3"]), json!(["x"]));
        move_card(&mut a, Some(&mut b), &idx(1), &idx(0)).unwrap();
        assert_eq!(
            (a.clone(), b.clone()),
            (json!(["1", "3"]), json!(["2", "x"]))
        );
        // Same column: one list.
        move_card(&mut a, None, &idx(0), &idx(9)).unwrap();
        assert_eq!(a, json!(["3", "1"]));
        // Source column without an order: nothing changes, also if the target is empty.
        let mut none = Json::Null;
        move_card(&mut none, Some(&mut Json::Null), &Json::Null, &Json::Null).unwrap();
        let err = |r: FrappeResult<()>| r.unwrap_err().exc;
        assert_eq!(
            err(move_card(&mut a, Some(&mut b), &idx(5), &idx(0))),
            ExcType::IndexError
        );
        assert_eq!(
            err(move_card(&mut a, Some(&mut b), &Json::Null, &idx(0))),
            ExcType::TypeError
        );
        assert_eq!(
            err(move_card(&mut a, Some(&mut Json::Null), &idx(0), &idx(0))),
            ExcType::AttributeError
        );
    }

    #[test]
    fn column_order_rest_goes_last() {
        let col = |n: &str| {
            let mut d = Document::new("Kanban Board Column");
            d.set("column_name", Value::from(n));
            d
        };
        let new = reorder(
            vec![col("Open"), col("Closed"), col("Cancelled")],
            &[json!("Cancelled"), json!("not found"), json!("Open")],
        );
        let names: Vec<String> = new.iter().map(|c| text(c, "column_name")).collect();
        assert_eq!(names, ["Cancelled", "Open", "Closed"]);
    }

    #[test]
    fn assignees_counted_per_user() {
        let raws = [
            Value::from(r#"["a@x","b@x"]"#),
            Value::from("[]"),
            Value::Null,
            Value::from(r#"["b@x"]"#),
        ];
        let (counter, unset) = count_assignees(&raws).unwrap();
        assert_eq!(unset, 2);
        assert_eq!(counter[&json!("b@x")], 2);
        assert_eq!(counter.get_index(0), Some((&json!("a@x"), &1)));
    }
}
