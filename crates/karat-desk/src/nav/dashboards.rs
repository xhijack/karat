//! Methods of Number Card, Dashboard Chart, Dashboard, Dashboard Chart Source, Dashboard Settings, and Custom HTML
//! Block (`frappe/desk/doctype/`, v16.63.1; M6 S34, K-M6-115). The controllers are in [`karat_doc::dashboards`],
//! the computation of cards and charts in [`super::widgets`], and their dialog queries (`get_cards_for_user`,
//! `get_charts_for_user`) in [`crate::search::widget_queries`].
//!
//! `create_*` saves with `ignore_permissions` as upstream; the two filter settings fields need `create` permission
//! (DEV-106, [`new_from`]). Card and chart numbers are read with the permissions of the source DocType, including the
//! heatmap (DEV-107).

use super::desk_views::linked_permitted;
use super::widgets::dict_pairs;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, dbutil, py};
use karat_doc::contact::append_number_if_name_exists;
use karat_doc::{AsDict, DocState, Loaded, child, defaults, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry, ServerPaths};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

const NUMBER_CARD: &str = "Number Card";
const DASHBOARD_CHART: &str = "Dashboard Chart";
const DASHBOARD_SETTINGS: &str = "Dashboard Settings";
const CUSTOM_HTML_BLOCK: &str = "Custom HTML Block";

/// Fields that only a user with `create` permission on the DocType may set (DEV-106).
const CREATE_ONLY: [&str; 2] = ["filters_config", "dynamic_filters_json"];

/// The Dashboard link that `add_card_to_dashboard` and `add_chart_to_dashboard` add.
struct Link {
    /// Child DocType.
    doctype: &'static str,
    /// The table in the Dashboard.
    table: &'static str,
    /// The Link field in its row.
    field: &'static str,
    /// The linked DocType.
    target: &'static str,
}

const CARD: Link = Link {
    doctype: "Number Card Link",
    table: "cards",
    field: "card",
    target: NUMBER_CARD,
};
const CHART: Link = Link {
    doctype: "Dashboard Chart Link",
    table: "charts",
    field: "chart",
    target: DASHBOARD_CHART,
};

/// `frappe.get_doc(doctype, name)`. A name that is not text never matches, and the message shows that value
/// (`None`).
pub(super) async fn load(ctx: &mut Ctx, doctype: &str, name: &Json) -> FrappeResult<Loaded> {
    let name = py::str_of(name);
    match karat_doc::get_doc(ctx, doctype, &name, false).await? {
        Some(loaded) => Ok(loaded),
        None => Err(karat_doc::load::not_found(ctx, doctype, &name)),
    }
}

pub(super) async fn load_state(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Json,
) -> FrappeResult<DocState> {
    let loaded = load(ctx, doctype, name).await?;
    Ok(DocState::from_loaded(loaded.doc, loaded.metas))
}

/// `frappe.db.set_value(doctype, name, field, value)`.
pub(super) async fn set_value(
    ctx: &mut Ctx,
    (doctype, name): (&str, &str),
    field: &str,
    value: Value,
    update_modified: bool,
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let opts = dbutil::SetOpts {
        update_modified,
        ..dbutil::SetOpts::default()
    };
    let mut log = Vec::new();
    let done = dbutil::set_value(
        &mut CtxEnv::new(ctx),
        &site,
        doctype,
        Some(&Json::from(name)),
        &[(field.to_owned(), value)],
        &opts,
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    done.map_err(FrappeError::from)
}

/// `frappe.parse_json(args)`, then its first use as a dict.
fn dict_arg(args: &Args, attr: &str) -> FrappeResult<Map<String, Json>> {
    let raw = args.get("args").cloned().unwrap_or_default();
    match karat_core::json::parse_json(&raw)? {
        Json::Object(map) => Ok(map),
        other => {
            let kind = py::type_name(&other);
            Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{kind}' object has no attribute '{attr}'"),
            ))
        }
    }
}

fn get(args: &Map<String, Json>, key: &str) -> Json {
    args.get(key).cloned().unwrap_or_default()
}

fn document_json(st: &DocState) -> FrappeResult<Json> {
    karat_doc::as_dict(&st.doc, &st.metas, AsDict { no_nulls: true }).map(Json::Object)
}

fn name_json(st: &DocState) -> Json {
    st.doc.get("name").map_or(Json::Null, Value::to_json)
}

/// The value that the Desk dialog sends when its filter settings are not filled in.
fn is_blank(value: &Json) -> bool {
    match value {
        Json::String(text) => matches!(text.trim(), "" | "[]" | "{}" | "null"),
        other => !py::truthy(other),
    }
}

/// `frappe.new_doc(doctype)`, `doc.update(args)`. A [`CREATE_ONLY`] field with content uses the same permission as
/// the normal form.
async fn new_from(
    ctx: &mut Ctx,
    doctype: &str,
    args: &Map<String, Json>,
) -> FrappeResult<DocState> {
    let filled = |field: &&str| args.get(*field).is_some_and(|v| !is_blank(v));
    if CREATE_ONLY.iter().any(filled) {
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(doctype, "create")).await?;
    }
    let mut st = DocState::new_doc(ctx, doctype).await?;
    st.update(ctx, args).await?;
    st.mark_client_keys(true);
    st.flags.ignore_permissions = true;
    Ok(st)
}

async fn new_card(ctx: &mut Ctx, args: &Map<String, Json>) -> FrappeResult<DocState> {
    let mut st = new_from(ctx, NUMBER_CARD, args).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// `create_number_card(args)`.
fn create_number_card(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let st = new_card(ctx, &dict_arg(&args, "items")?).await?;
        document_json(&st).map(Some)
    })
}

/// `create_report_number_card(args)`.
fn create_report_number_card(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let args = dict_arg(&args, "items")?;
        let name = name_json(&new_card(ctx, &args).await?);
        if py::truthy(&get(&args, "dashboard")) {
            add_to_dashboard(ctx, &args, &CARD, name).await?;
        }
        Ok(None)
    })
}

/// `add_card_to_dashboard(args)`.
fn add_card_to_dashboard(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let args = dict_arg(&args, "dashboard")?;
        let name = get(&args, "name");
        add_to_dashboard(ctx, &args, &CARD, name).await?;
        Ok(None)
    })
}

/// `create_dashboard_chart(args)`: a chart with an existing name gets a numeric suffix.
async fn new_chart(ctx: &mut Ctx, args: &Map<String, Json>) -> FrappeResult<DocState> {
    let mut st = new_from(ctx, DASHBOARD_CHART, args).await?;
    let options = get(args, "custom_options");
    if py::truthy(&options) {
        let text = karat_core::json::py_json_dumps(&options);
        st.doc.set("custom_options", Value::Str(text));
    }
    let chart_name = get(args, "chart_name");
    if py::truthy(&chart_name) {
        let wanted = py::str_of(&chart_name);
        let free = append_number_if_name_exists(ctx, DASHBOARD_CHART, &wanted).await?;
        if free != wanted {
            st.doc.set("chart_name", Value::Str(free));
        }
    }
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

fn create_dashboard_chart(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let st = new_chart(ctx, &dict_arg(&args, "items")?).await?;
        document_json(&st).map(Some)
    })
}

/// `create_report_chart(args)`.
fn create_report_chart(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let args = dict_arg(&args, "items")?;
        let st = new_chart(ctx, &args).await?;
        if py::truthy(&get(&args, "dashboard")) {
            let name = st.doc.get("chart_name").map_or(Json::Null, Value::to_json);
            add_chart(ctx, &args, name).await?;
        }
        Ok(None)
    })
}

/// `add_chart_to_dashboard(args)`.
fn add_chart_to_dashboard(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let args = dict_arg(&args, "dashboard")?;
        let mut name = get(&args, "chart_name");
        if !py::truthy(&name) {
            name = get(&args, "name");
        }
        add_chart(ctx, &args, name).await?;
        Ok(None)
    })
}

/// Unlike cards, upstream commits by itself after the chart is linked.
async fn add_chart(ctx: &mut Ctx, args: &Map<String, Json>, name: Json) -> FrappeResult<()> {
    add_to_dashboard(ctx, args, &CHART, name).await?;
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// Links `name` to `args.dashboard`; `args.set_standard` makes it standard if the Dashboard is standard.
async fn add_to_dashboard(
    ctx: &mut Ctx,
    args: &Map<String, Json>,
    link: &Link,
    name: Json,
) -> FrappeResult<()> {
    let mut dashboard = load_state(ctx, "Dashboard", &get(args, "dashboard")).await?;
    let meta = karat_meta::get_meta(ctx, link.doctype).await?;
    let template = defaults::new_doc_template(ctx, &meta).await?;
    let mut row: Map<String, Json> = template
        .iter()
        .map(|(k, v)| (k.clone(), v.to_json()))
        .collect();
    row.insert(link.field.to_owned(), name.clone());

    let standard = dashboard.doc.get("is_standard").is_some_and(pyval::truthy);
    if standard && py::truthy(&get(args, "set_standard")) {
        let mut target = load_state(ctx, link.target, &name).await?;
        target.doc.set("is_standard", Value::Int(1));
        let module = dashboard.doc.get("module").cloned().unwrap_or(Value::Null);
        target.doc.set("module", module);
        lifecycle::save(ctx, &mut target).await?;
    }
    let row = Value::Json(Json::Object(row));
    child::append(&mut dashboard.doc, &dashboard.metas, link.table, row)?;
    lifecycle::save(ctx, &mut dashboard).await
}

/// `get_parent_doctypes(child_type)`: DocFields of type Table, then Custom Fields.
fn get_parent_doctypes(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let child_type = args.str("child_type").unwrap_or_default().to_owned();
        let mut parents = Vec::new();
        for (doctype, field) in [("DocField", "parent"), ("Custom Field", "dt")] {
            let query = ExecuteArgs::new().set("fields", json!([field])).set(
                "filters",
                json!({"fieldtype": "Table", "options": child_type}),
            );
            let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), doctype, query).await?;
            parents.extend(rows.iter().filter_map(|r| r.get(field)).map(Value::to_json));
        }
        Ok(Some(Json::Array(parents)))
    })
}

/// The `link` rows of the Dashboard `dashboard_name` whose document the session user may read.
async fn permitted_rows(
    ctx: &mut Ctx,
    args: &Args,
    link: &Link,
    no_nulls: bool,
) -> FrappeResult<(Loaded, Vec<Map<String, Json>>)> {
    let name = args.get("dashboard_name").cloned().unwrap_or_default();
    let dashboard = load(ctx, "Dashboard", &name).await?;
    let mut permitted = Vec::new();
    for row in dashboard.doc.children.get(link.table).into_iter().flatten() {
        let target = row.get(link.field).filter(|v| pyval::truthy(v));
        let allowed = match target.map(pyval::cstr) {
            Some(target) => linked_permitted(ctx, link.target, &target).await?,
            // `frappe.has_permission(doctype, doc=None)`.
            None => {
                let perm = HasPerm::new(link.target, "read").quiet();
                karat_perm::has_permission(ctx, perm).await?
            }
        };
        if allowed {
            permitted.push(karat_doc::as_dict(
                row,
                &dashboard.metas,
                AsDict { no_nulls },
            )?);
        }
    }
    Ok((dashboard, permitted))
}

/// `get_permitted_charts(dashboard_name)`.
fn get_permitted_charts(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let (dashboard, mut charts) = permitted_rows(ctx, &args, &CHART, false).await?;
        if let Some(options) = dashboard
            .doc
            .get("chart_options")
            .filter(|v| pyval::truthy(v))
        {
            for chart in &mut charts {
                chart.insert("custom_options".to_owned(), options.to_json());
            }
        }
        Ok(Some(json!(charts)))
    })
}

/// `get_permitted_cards(dashboard_name)`.
fn get_permitted_cards(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let (_, cards) = permitted_rows(ctx, &args, &CARD, true).await?;
        Ok(Some(json!(cards)))
    })
}

/// `dashboard_settings.py:save_chart_config(reset, config, chart_name)`: the chart filters of the session user.
fn save_chart_config(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let arg = |key: &str| args.get(key).cloned().unwrap_or_default();
        let reset = karat_core::json::parse_json(&arg("reset"))?;
        let user = ctx.user.clone();
        let settings = load(ctx, DASHBOARD_SETTINGS, &json!(user)).await?;
        let stored = settings.doc.get("chart_config");
        let stored = stored.map_or(Json::Null, Value::to_json);
        let stored = karat_core::json::parse_json(&stored)?;
        let chart = arg("chart_name").as_str().unwrap_or_default().to_owned();
        let config = if py::truthy(&reset) {
            None
        } else {
            Some(karat_core::json::parse_json(&arg("config"))?)
        };
        let merged = merge_chart_config(stored, chart, config)?;
        let text = karat_core::json::py_json_dumps(&Json::Object(merged));
        set_value(
            ctx,
            (DASHBOARD_SETTINGS, &user),
            "chart_config",
            Value::Str(text),
            true,
        )
        .await?;
        Ok(None)
    })
}

/// The new `chart_config`: `stored or {}`, then `chart_config[chart].update(config)`; `config` None = `reset`.
fn merge_chart_config(
    stored: Json,
    chart: String,
    config: Option<Json>,
) -> FrappeResult<Map<String, Json>> {
    let mut all = match stored {
        Json::Object(map) => map,
        other if !py::truthy(&other) => Map::new(),
        other => {
            let kind = py::type_name(&other);
            let message = format!("'{kind}' object does not support item assignment");
            return Err(FrappeError::new(ExcType::TypeError, message));
        }
    };
    let Some(config) = config else {
        all.insert(chart, json!({}));
        return Ok(all);
    };
    let entry = all.entry(chart).or_insert_with(|| json!({}));
    let Json::Object(entry) = entry else {
        let kind = py::type_name(entry);
        let message = format!("'{kind}' object has no attribute 'update'");
        return Err(FrappeError::new(ExcType::AttributeError, message));
    };
    for (key, value) in dict_pairs(config)? {
        // `json.dumps` writes number, bool, and None keys as text.
        let key = match key {
            Json::String(key) => key,
            other => karat_core::json::py_json_dumps(&other),
        };
        entry.insert(key, value);
    }
    Ok(all)
}

/// `dashboard_chart_source.py:get_config(name)`: the content of the chart source JS file, empty if there is none.
fn get_config(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").cloned().unwrap_or_default();
        let source = load(ctx, "Dashboard Chart Source", &name).await?;
        let text = |f: &str| source.doc.get(f).map(pyval::cstr).unwrap_or_default();
        let Some(paths) = ServerPaths::of(ctx) else {
            return Err(FrappeError::internal("ServerPaths is missing"));
        };
        let (module, folder) = (text("module"), karat_meta::modules::scrub(&text("name")));
        let visible = karat_meta::modules::visible_apps(ctx, &paths.apps).await?;
        let app = karat_meta::modules::module_app(&paths.apps, &visible, &module)?;
        let path = format!(
            "{}/dashboard_chart_source/{folder}/{folder}.js",
            karat_meta::modules::scrub(&module)
        );
        let js = paths
            .apps
            .read_to_string(&app, &path)
            .map_err(FrappeError::internal)?;
        Ok(Some(Json::String(js.unwrap_or_default())))
    })
}

/// `custom_html_block.py:get_custom_blocks_for_user(...)`: public blocks and the session user's private blocks. The
/// search text is ignored, as upstream.
fn get_custom_blocks_for_user(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(CUSTOM_HTML_BLOCK, "read")).await?;
        let user = Value::from(ctx.user.as_str());
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabCustom HTML Block` WHERE `private` = 0 OR (`owner` = ? AND `private` = 1)",
            &[user],
        )
        .await?;
        let names = rows.iter().filter_map(|r| r.get("name"));
        Ok(Some(names.map(|n| json!([n.to_json()])).collect()))
    })
}

pub fn register(reg: &mut Registry) {
    const ARGS: ParamType = ParamType::Union(&[Atom::Str, Atom::DictStrAny]);
    const FILTERS: ParamType =
        ParamType::Union(&[Atom::DictStrAny, Atom::Str, Atom::List, Atom::None]);
    const RESET: ParamType = ParamType::Union(&[Atom::Int, Atom::Str, Atom::Bool]);
    // POST only, which is how Desk calls it.
    const POST_ONLY: [&str; 2] = ["create_report_chart", "add_chart_to_dashboard"];

    let mut add = |doctype: &str, method: &str, handler, params: &[Param]| {
        let path = format!("frappe.desk.doctype.{doctype}.{doctype}.{method}");
        let mut spec = MethodSpec::new(&path, handler).params(params);
        if POST_ONLY.contains(&method) {
            spec = spec.methods(&["POST"]);
        }
        reg.method(spec);
    };
    let args = [Param::required("args", ARGS)];
    let dashboard = [Param::required("dashboard_name", ParamType::Str)];
    add(
        "number_card",
        "create_number_card",
        create_number_card,
        &args,
    );
    add(
        "number_card",
        "create_report_number_card",
        create_report_number_card,
        &args,
    );
    add(
        "number_card",
        "add_card_to_dashboard",
        add_card_to_dashboard,
        &args,
    );
    add(
        "dashboard_chart",
        "create_dashboard_chart",
        create_dashboard_chart,
        &args,
    );
    add(
        "dashboard_chart",
        "create_report_chart",
        create_report_chart,
        &args,
    );
    add(
        "dashboard_chart",
        "add_chart_to_dashboard",
        add_chart_to_dashboard,
        &args,
    );
    add(
        "dashboard_chart",
        "get_parent_doctypes",
        get_parent_doctypes,
        &[Param::required("child_type", ParamType::Str)],
    );
    add(
        "dashboard",
        "get_permitted_charts",
        get_permitted_charts,
        &dashboard,
    );
    add(
        "dashboard",
        "get_permitted_cards",
        get_permitted_cards,
        &dashboard,
    );
    add(
        "dashboard_settings",
        "save_chart_config",
        save_chart_config,
        &[
            Param::required("reset", RESET),
            Param::required("config", ARGS),
            Param::required("chart_name", ParamType::Str),
        ],
    );
    add(
        "dashboard_chart_source",
        "get_config",
        get_config,
        &[Param::required("name", ParamType::Str)],
    );
    add(
        "custom_html_block",
        "get_custom_blocks_for_user",
        get_custom_blocks_for_user,
        &[
            Param::required("doctype", ParamType::Str),
            Param::required("txt", ParamType::Str),
            Param::required("searchfield", ParamType::Str),
            Param::required("start", ParamType::Int),
            Param::required("page_len", ParamType::Int),
            Param::with_default("filters", FILTERS),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_dialog_values() {
        for v in [
            json!(null),
            json!(""),
            json!(" [] "),
            json!("{}"),
            json!("null"),
            json!([]),
            json!({}),
        ] {
            assert!(is_blank(&v), "{v}");
        }
        for v in [json!("[1]"), json!("x"), json!([1]), json!({"a": 1})] {
            assert!(!is_blank(&v), "{v}");
        }
    }

    fn merge(stored: Json, config: Option<Json>) -> Result<Json, String> {
        merge_chart_config(stored, "c".to_owned(), config)
            .map(Json::Object)
            .map_err(|e| format!("{:?}: {}", e.exc, e.message))
    }

    /// `chart_config[chart_name].update(config)` CPython.
    #[test]
    fn chart_config_like_dict_update() {
        let stored = json!({"c": {"a": 1, "b": 2}, "d": {}});
        assert_eq!(
            merge(stored.clone(), Some(json!({"b": 3}))).unwrap(),
            json!({"c": {"a": 1, "b": 3}, "d": {}})
        );
        assert_eq!(
            merge(stored.clone(), None).unwrap(),
            json!({"c": {}, "d": {}})
        );
        for blank in [json!({}), json!([]), json!("")] {
            assert_eq!(merge(stored.clone(), Some(blank)).unwrap(), stored);
        }
        for blank in [json!(null), json!([]), json!(0), json!("")] {
            assert_eq!(merge(blank, Some(json!({}))).unwrap(), json!({"c": {}}));
        }
        assert_eq!(
            merge(json!({}), Some(json!([["a", 1], [2, "x"], ["a", 3]]))).unwrap(),
            json!({"c": {"a": 3, "2": "x"}})
        );
        for (config, message) in [
            (json!(null), "TypeError: 'NoneType' object is not iterable"),
            (json!(0), "TypeError: 'int' object is not iterable"),
            (json!(false), "TypeError: 'bool' object is not iterable"),
            (
                json!([1]),
                "TypeError: cannot convert dictionary update sequence element #0 to a sequence",
            ),
        ] {
            assert_eq!(merge(stored.clone(), Some(config)).unwrap_err(), message);
        }
        assert_eq!(
            merge(json!({"c": null}), Some(json!(null))).unwrap_err(),
            "AttributeError: 'NoneType' object has no attribute 'update'"
        );
    }
}
