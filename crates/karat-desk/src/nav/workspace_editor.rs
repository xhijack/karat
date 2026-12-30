//! The Workspace editor and the Manage Workspaces dialog (M6 s35, FR-DESK-10): the methods of
//! `desk/doctype/workspace/workspace.py` and `custom_workspace.py:reset_workspace_customization` (v16.63.1). The
//! controllers and their writes are in `karat-doc` (`workspace`, `workspace_widgets`, `custom_workspace`,
//! `custom_sidebar`, `rename`).
//!
//! Every write answers with `workspace_payload`: the new navigation state that the client puts into `frappe.boot`.

use super::workspaces::{self, json_truthy, py_str, row_json};
use super::{NavCtx, apps, dock, sidebar};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_doc::custom_workspace as custom;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::validate::bold;
use karat_doc::workspace::{DOCTYPE, add_to_sidebar, can_edit_workspace, is_workspace_manager};
use karat_doc::{DocState, child, lifecycle, load, pyval, rename, workspace_widgets};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

const DICT_OR_STR: ParamType = ParamType::Union(&[Atom::Dict, Atom::Str]);

/// `workspace_payload(**extra)`.
async fn workspace_payload(ctx: &mut Ctx, name: Option<&str>) -> MethodResult {
    let mut nav = NavCtx::new(ctx);
    let mut out = Map::new();
    let pages = workspaces::get_workspaces(ctx, &mut nav).await?.to_json();
    out.insert("workspace_pages".into(), pages);
    let sidebars = sidebar::get_module_sidebars(ctx, &mut nav).await?;
    let mut rails = dock::DockCtx::load(ctx).await?;
    let app_data = apps::get_app_data(ctx, &mut nav, &mut rails).await?;
    out.insert("app_data".into(), Json::Array(app_data));
    let entity_module = sidebar::build_entity_module_map(ctx, &sidebars).await?;
    out.insert("module_sidebars".into(), Json::Object(sidebars));
    out.insert("entity_module".into(), Json::Object(entity_module));
    if let Some(name) = name {
        out.insert("name".into(), json!(name));
    }
    Ok(Some(Json::Object(out)))
}

async fn get_page(ctx: &mut Ctx, name: &str) -> FrappeResult<DocState> {
    match load::get_doc(ctx, DOCTYPE, name, false).await? {
        Some(found) => Ok(DocState::from_loaded(found.doc, found.metas)),
        None => Err(load::not_found(ctx, DOCTYPE, name)),
    }
}

fn truthy(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

fn text(doc: &Document, field: &str) -> String {
    doc.get(field).map(py_str).unwrap_or_default()
}

fn json_of(doc: &Document, field: &str) -> Json {
    doc.get(field).map_or(Json::Null, Value::to_json)
}

/// `doc.standard and not frappe.conf.developer_mode`: a page that belongs to an app and is edited through Custom
/// Workspace.
fn app_owned(ctx: &Ctx, doc: &Document) -> bool {
    truthy(doc, "standard") && !ctx.site.config.truthy("developer_mode")
}

fn refused(ctx: &mut Ctx, message: &str) -> FrappeError {
    ctx.throw(ExcType::PermissionError, message)
}

async fn save_page_doc(ctx: &mut Ctx, page: &mut DocState) -> FrappeResult<()> {
    page.flags.ignore_permissions = true;
    lifecycle::save(ctx, page).await
}

/// `new_page(new_page)`.
fn new_page<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let page = karat_core::json::parse_json(args.get("new_page").unwrap_or(&Json::Null))?;
        if !json_truthy(Some(&page)) {
            return Ok(None);
        }
        let Json::Object(page) = page else {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'list' object has no attribute 'get'",
            ));
        };
        let get = |k: &str| page.get(k).cloned().unwrap_or(Json::Null);
        let public = json_truthy(page.get("public"));
        let manager = is_workspace_manager(ctx).await?;
        if public && !manager {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to create a workspace others can see.",
            ));
        }
        if !public && !manager && get("for_user").as_str() != Some(ctx.user.as_str()) {
            return Err(refused(
                ctx,
                "Cannot create private workspace of other users",
            ));
        }
        if !karat_perm::has_permission(ctx, HasPerm::new(DOCTYPE, "create").quiet()).await? {
            ctx.flags.error_message = Some(format!(
                "User {} does not have the permission to create a Workspace.",
                bold(&ctx.user)
            ));
            return Err(FrappeError::new(ExcType::PermissionError, ""));
        }
        let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
        for field in [
            "title",
            "content",
            "parent_page",
            "label",
            "for_user",
            "public",
            "type",
            "link_to",
            "link_type",
            "external_link",
        ] {
            st.doc.set(field, pyval::from_json(&get(field)));
        }
        let icon = Some(get("icon")).filter(|i| json_truthy(Some(i)));
        let icon = icon.unwrap_or_else(|| json!("grid"));
        st.doc.set("icon", pyval::from_json(&icon));
        for role in page_roles(&get("roles"))? {
            let row = Value::Json(json!({"role": role}));
            child::append(&mut st.doc, &st.metas, "roles", row)?;
        }
        let module = match get("module") {
            m if json_truthy(Some(&m)) => m,
            _ => first_module_of_app(ctx, get("app").as_str())?,
        };
        st.doc.set("module", pyval::from_json(&module));
        let last = last_sequence_id(ctx, &get("public"), &get("for_user")).await?;
        st.doc.set("sequence_id", Value::Float(last + 1.0));
        save_page_doc(ctx, &mut st).await?;
        // A private page writes its own row in `after_insert`.
        if truthy(&st.doc, "public") {
            add_to_sidebar(ctx, &st.doc).await?;
        }
        workspace_payload(ctx, None).await
    })
}

/// `first_module_of_app(app)`: the first line of `modules.txt`.
fn first_module_of_app(ctx: &Ctx, app: Option<&str>) -> FrappeResult<Json> {
    let Some(app) = app.filter(|a| !a.is_empty()) else {
        return Ok(Json::Null);
    };
    let paths = karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is missing from ctx.ext"))?;
    let modules = paths
        .apps
        .read_to_string(app, "modules.txt")
        .map_err(FrappeError::internal)?
        .ok_or_else(|| {
            FrappeError::new(
                ExcType::ModuleNotFoundError,
                format!("No module named '{app}'"),
            )
        })?;
    let first = karat_meta::modules::file_items(&modules).into_iter().next();
    Ok(first.map_or(Json::Null, Json::String))
}

/// `last_sequence_id(doc)`.
async fn last_sequence_id(ctx: &mut Ctx, public: &Json, for_user: &Json) -> FrappeResult<f64> {
    let args = ExecuteArgs::new()
        .set("fields", json!(["sequence_id"]))
        .set("filters", json!({"public": public, "for_user": for_user}))
        .set("order_by", json!("sequence_id desc"))
        .set("limit_page_length", json!(1));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), DOCTYPE, args).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("sequence_id"))
        .and_then(|v| v.to_json().as_f64())
        .unwrap_or(0.0))
}

/// `save_page(name, public, new_widgets, blocks)`.
fn save_page<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let public = karat_core::json::parse_json(args.get("public").unwrap_or(&Json::Null))?;
        let name = args.str("name").unwrap_or_default();
        let blocks = args.str("blocks").unwrap_or_default();
        let new_widgets = args.get("new_widgets").unwrap_or(&Json::Null);
        let mut st = get_page(ctx, name).await?;
        if !can_edit_workspace(ctx, &st.doc).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to edit this workspace.",
            ));
        }
        if app_owned(ctx, &st.doc) {
            let content = karat_core::json::parse_json(&json!(blocks))?;
            let widgets = if json_truthy(Some(new_widgets)) {
                karat_core::json::parse_json(new_widgets)?
            } else {
                json!({})
            };
            custom::upsert_content_customization(ctx, name, &content, &widgets).await?;
        } else {
            if !truthy(&st.doc, "type") {
                st.doc.set("type", Value::from(DOCTYPE));
            }
            st.doc.set("content", Value::from(blocks));
            workspace_widgets::save_new_widget(ctx, &mut st, blocks, new_widgets).await?;
        }
        Ok(Some(json!({
            "name": name,
            "public": public,
            "label": json_of(&st.doc, "label"),
        })))
    })
}

/// Child pages by the title and access of their parent before the save (`child_docs`).
async fn child_pages(ctx: &mut Ctx, parent: &Document) -> FrappeResult<Vec<String>> {
    let filters = json!({
        "parent_page": json_of(parent, "title"),
        "public": json_of(parent, "public"),
    });
    let args = ExecuteArgs::new()
        .set("filters", filters)
        .set("limit_page_length", json!(0));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), DOCTYPE, args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name").map(py_str))
        .collect())
}

/// `doc.for_user = "" if public else doc.for_user or session.user`, then `doc.label`. Returns the new label.
fn set_owner_and_label(ctx: &Ctx, doc: &mut Document, public: bool) -> String {
    if public {
        doc.set("for_user", Value::from(""));
    } else if !truthy(doc, "for_user") {
        doc.set("for_user", Value::from(ctx.user.as_str()));
    }
    let title = text(doc, "title");
    let label = if truthy(doc, "for_user") {
        format!("{title}-{}", text(doc, "for_user"))
    } else {
        title
    };
    doc.set("label", Value::from(label.as_str()));
    label
}

/// The shared part of `update_page` and `update_workspace_settings` after the page fields are set: new access, new
/// name, child pages, and sidebar rows.
async fn move_page(
    ctx: &mut Ctx,
    st: &mut DocState,
    name: &str,
    public: &Json,
    children: &[String],
) -> FrappeResult<String> {
    let make_public = json_truthy(Some(public));
    let access = pyval::from_json(public);
    let changes =
        |doc: &Document| !pyval::py_eq(doc.get("public").unwrap_or(&Value::Null), &access);
    if changes(&st.doc) {
        let count = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) `n` FROM `tabWorkspace` WHERE `public` = ?",
            &[Value::Int(i64::from(make_public))],
        )
        .await?;
        let count = count.first().and_then(|r| r.get("n")).cloned();
        st.doc.set("sequence_id", count.unwrap_or(Value::Int(0)));
        st.doc.set("public", access.clone());
    }
    let new_name = set_owner_and_label(ctx, &mut st.doc, make_public);
    save_page_doc(ctx, st).await?;
    if name != new_name {
        rename::rename_doc(ctx, DOCTYPE, name, &new_name).await?;
    }
    for child in children {
        let mut page = get_page(ctx, child).await?;
        page.doc
            .set("parent_page", Value::Str(text(&st.doc, "title")));
        if changes(&page.doc) {
            page.doc.set("public", access.clone());
        }
        let label = set_owner_and_label(ctx, &mut page.doc, make_public);
        save_page_doc(ctx, &mut page).await?;
        if *child != label {
            rename::rename_doc(ctx, DOCTYPE, child, &label).await?;
        }
    }
    let saved = get_page(ctx, &new_name).await?;
    add_to_sidebar(ctx, &saved.doc).await?;
    Ok(new_name)
}

/// `update_page(name, title, icon, indicator_color, parent, public)`.
fn update_page<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let public = karat_core::json::parse_json(args.get("public").unwrap_or(&Json::Null))?;
        let name = args.str("name").unwrap_or_default();
        let title = args.str("title").unwrap_or_default();
        let mut st = get_page(ctx, name).await?;
        if !can_edit_workspace(ctx, &st.doc).await? {
            let message = if truthy(&st.doc, "public") {
                "Need Workspace Manager role to edit public workspaces."
            } else {
                "Need Workspace Manager role to edit private workspace of other users."
            };
            return Err(refused(ctx, message));
        }
        if app_owned(ctx, &st.doc) {
            let (icon, color) = (args.str("icon"), args.str("indicator_color"));
            custom::upsert_settings_customization(ctx, name, icon, color, None).await?;
            return Ok(Some(json!({
                "name": json_of(&st.doc, "title"),
                "public": json_of(&st.doc, "public"),
                "label": json_of(&st.doc, "label"),
            })));
        }
        let children = child_pages(ctx, &st.doc).await?;
        st.doc.set("title", Value::from(title));
        for (field, arg) in [
            ("icon", "icon"),
            ("indicator_color", "indicator_color"),
            ("parent_page", "parent"),
        ] {
            let value = args.str(arg).unwrap_or_default();
            st.doc.set(field, Value::from(value));
        }
        let new_name = move_page(ctx, &mut st, name, &public, &children).await?;
        Ok(Some(
            json!({"name": title, "public": public, "label": new_name}),
        ))
    })
}

/// `get_manageable_workspaces()`.
fn get_manageable_workspaces<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let filters = if is_workspace_manager(ctx).await? {
            json!({})
        } else {
            json!({"public": 0, "for_user": ctx.user.as_str()})
        };
        let fields = [
            "name", "title", "icon", "public", "for_user", "standard", "module",
        ];
        let args = ExecuteArgs::new()
            .set("fields", json!(fields))
            .set("filters", filters)
            .set("order_by", json!("public desc, sequence_id asc"))
            .set("limit_page_length", json!(0));
        let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), DOCTYPE, args).await?;
        Ok(Some(rows.iter().map(row_json).collect()))
    })
}

/// `get_workspace_settings(name)`.
fn get_workspace_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default();
        let st = get_page(ctx, name).await?;
        if !can_edit_workspace(ctx, &st.doc).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to manage this workspace.",
            ));
        }
        let standard = app_owned(ctx, &st.doc);
        let mut roles = workspaces::doc_roles(&st.doc);
        let mut icon = json_of(&st.doc, "icon");
        let mut color = json_of(&st.doc, "indicator_color");
        if standard {
            let names = workspaces::customized_names(ctx).await?;
            if let Some(c) = workspaces::shown_customization(ctx, &names, name).await? {
                roles = workspaces::effective_roles(&roles, &c);
                icon = c.icon.map_or(icon, Json::String);
                color = c.indicator_color.map_or(color, Json::String);
            }
        }
        roles.sort_unstable();
        let access = match (truthy(&st.doc, "public"), roles.is_empty()) {
            (false, _) => "private",
            (true, false) => "group",
            (true, true) => "public",
        };
        // `get_workspace_app(doc)`.
        let module = json_of(&st.doc, "module");
        let app = karat_db::sql(
            &mut ctx.db,
            "SELECT `app_name` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
            &[pyval::from_json(&module)],
        )
        .await?;
        let app = app.first().and_then(|r| r.get("app_name"));
        Ok(Some(json!({
            "name": json_of(&st.doc, "name"),
            "title": json_of(&st.doc, "title"),
            "icon": icon,
            "indicator_color": color,
            "public": json_of(&st.doc, "public"),
            "for_user": json_of(&st.doc, "for_user"),
            "standard": standard,
            "access": access,
            "roles": roles,
            "module": module,
            "app": app.map_or(Json::Null, Value::to_json),
        })))
    })
}

/// The roles of `new_page`: `role.get("role") for role in page.get("roles") or []`, without empty ones. A row that
/// is not a dict is an error, because a page without its rows is open to everyone.
fn page_roles(roles: &Json) -> FrappeResult<Vec<Json>> {
    if !json_truthy(Some(roles)) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for row in pyval::json_iter(roles)?.iter() {
        let Some(row) = row.as_object() else {
            let kind = karat_db::query::py::type_name(row);
            let message = format!("'{kind}' object has no attribute 'get'");
            return Err(FrappeError::new(ExcType::AttributeError, message));
        };
        out.extend(row.get("role").filter(|r| json_truthy(Some(r))).cloned());
    }
    Ok(out)
}

/// `role_names`: sorted unique role names from `parse_json(roles)`, a list of `{role}` dicts or a list of names.
/// Other shapes are iterated as in Python: an empty set means the page is open to everyone, so a wrong shape must
/// not become empty.
fn role_names(roles: &Json) -> FrappeResult<BTreeSet<String>> {
    pyval::json_iter(roles)?
        .iter()
        .filter(|r| json_truthy(Some(r)))
        .map(|r| {
            let role = if r.is_object() {
                r.get("role")
            } else {
                Some(r)
            };
            role.and_then(Json::as_str)
                .map(str::to_owned)
                .ok_or_else(|| FrappeError::new(ExcType::TypeError, "role must be a string"))
        })
        .collect()
}

/// `update_workspace_settings(name, title, icon, indicator_color, access, roles, module)`.
fn update_workspace_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default();
        let mut st = get_page(ctx, name).await?;
        if !can_edit_workspace(ctx, &st.doc).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to edit this workspace.",
            ));
        }
        let roles = match args.get("roles") {
            Some(text @ Json::String(_)) => karat_core::json::parse_json(text)?,
            Some(roles) if json_truthy(Some(roles)) => roles.clone(),
            _ => json!([]),
        };
        let roles = if args.str("access") == Some("group") {
            role_names(&roles)?
        } else {
            BTreeSet::new()
        };
        let (icon, color) = (args.str("icon"), args.str("indicator_color"));
        if app_owned(ctx, &st.doc) {
            custom::upsert_settings_customization(ctx, name, icon, color, Some(&roles)).await?;
            return workspace_payload(ctx, Some(name)).await;
        }
        let public = i64::from(args.str("access") != Some("private"));
        if public == 1 && !is_workspace_manager(ctx).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to make a workspace public.",
            ));
        }
        let children = child_pages(ctx, &st.doc).await?;
        if let Some(title) = args.str("title").filter(|t| !t.is_empty()) {
            let title = karat_core::html::strip_html(title);
            st.doc.set("title", Value::Str(title));
        }
        if let Some(icon) = icon.filter(|i| !i.is_empty()) {
            st.doc.set("icon", Value::from(icon));
        }
        if let Some(color) = color {
            st.doc.set("indicator_color", Value::from(color));
        }
        if let Some(module) = args.str("module").filter(|m| !m.is_empty()) {
            validate_assignable_module(ctx, module).await?;
            st.doc.set("module", Value::from(module));
        }
        let rows = roles.iter().map(|r| json!({"role": r})).collect();
        child::set_table(&mut st.doc, &st.metas, "roles", Value::Json(rows))?;
        let new_name = move_page(ctx, &mut st, name, &json!(public), &children).await?;
        workspace_payload(ctx, Some(&new_name)).await
    })
}

/// `delete_page(name)`.
fn delete_page<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default();
        let st = get_page(ctx, name).await?;
        if app_owned(ctx, &st.doc) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Standard workspaces cannot be deleted. Reset to standard instead.",
            ));
        }
        if !can_edit_workspace(ctx, &st.doc).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to delete this workspace.",
            ));
        }
        let opts = DeleteOpts {
            ignore_permissions: true,
            ..DeleteOpts::default()
        };
        delete_doc(ctx, DOCTYPE, &Value::from(name), &opts).await?;
        workspace_payload(ctx, None).await
    })
}

/// `get_assignable_modules()`: the modules visible to the session user. Modules with a broken `app_title` are
/// skipped and logged.
async fn assignable_modules(ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
    let user = ctx.user.clone();
    let blocked = super::blocked_modules(ctx, &user).await?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `app_name` FROM `tabModule Def` ORDER BY `app_name` ASC, `name` ASC",
        &[],
    )
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let name = row.get("name").map(py_str).unwrap_or_default();
        if blocked.contains(&name) {
            continue;
        }
        let app = row.get("app_name").map(py_str).filter(|a| !a.is_empty());
        let title = match &app {
            None => Json::Null,
            Some(app) => match apps::first_hook(app, "app_title") {
                Ok(Json::Null) => json!(app),
                Ok(title) => title,
                Err(e) => {
                    let title = format!("Module {name} left out of the assignable list");
                    karat_doc::error_log::log_error(ctx, &title, &e).await?;
                    continue;
                }
            },
        };
        out.push(json!({
            "module": name,
            "label": name,
            "app_name": row.get("app_name").map_or(Json::Null, Value::to_json),
            "app_title": title,
        }));
    }
    Ok(out)
}

fn get_assignable_modules<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(Json::Array(assignable_modules(ctx).await?))) })
}

/// `validate_assignable_module(module)`.
async fn validate_assignable_module(ctx: &mut Ctx, module: &str) -> FrappeResult<()> {
    let known = assignable_modules(ctx).await?;
    if known
        .iter()
        .any(|m| m.get("module").and_then(Json::as_str) == Some(module))
    {
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::ValidationError,
        format!(
            "{} is not a module you can assign a workspace to.",
            bold(module)
        ),
    ))
}

/// `set_workspace_module(name, module)`.
fn set_workspace_module<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default();
        let module = args.str("module").unwrap_or_default();
        let mut st = get_page(ctx, name).await?;
        if app_owned(ctx, &st.doc) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "A standard workspace belongs to the module that ships it.",
            ));
        }
        if !can_edit_workspace(ctx, &st.doc).await? {
            return Err(refused(
                ctx,
                "You need the Workspace Manager role to move this workspace.",
            ));
        }
        validate_assignable_module(ctx, module).await?;
        st.doc.set("module", Value::from(module));
        save_page_doc(ctx, &mut st).await?;
        workspace_payload(ctx, Some(&text(&st.doc, "name"))).await
    })
}

/// `reset_workspace_customization(workspace)`.
fn reset_workspace_customization<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let workspace = args.str("workspace").unwrap_or_default();
        custom::reset_workspace_customization(ctx, workspace).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    let path = |name: &str| format!("frappe.desk.doctype.workspace.workspace.{name}");
    let str = |name: &'static str| Param::required(name, ParamType::Str);
    let opt = |name: &'static str| Param::optional(name, ParamType::Str);
    let public = Param::required("public", ParamType::StrOrInt);
    reg.method(
        MethodSpec::new(&path("new_page"), new_page)
            .params(&[Param::required("new_page", DICT_OR_STR)]),
    );
    reg.method(MethodSpec::new(&path("save_page"), save_page).params(&[
        str("name"),
        public,
        Param::required("new_widgets", DICT_OR_STR),
        str("blocks"),
    ]));
    reg.method(MethodSpec::new(&path("update_page"), update_page).params(&[
        str("name"),
        str("title"),
        str("icon"),
        str("indicator_color"),
        str("parent"),
        public,
    ]));
    reg.method(MethodSpec::new(
        &path("get_manageable_workspaces"),
        get_manageable_workspaces,
    ));
    reg.method(
        MethodSpec::new(&path("get_workspace_settings"), get_workspace_settings)
            .params(&[str("name")]),
    );
    reg.method(
        MethodSpec::new(
            &path("update_workspace_settings"),
            update_workspace_settings,
        )
        .params(&[
            str("name"),
            opt("title"),
            opt("icon"),
            opt("indicator_color"),
            opt("access"),
            Param::with_default(
                "roles",
                ParamType::Union(&[Atom::List, Atom::Str, Atom::None]),
            ),
            opt("module"),
        ]),
    );
    reg.method(MethodSpec::new(&path("delete_page"), delete_page).params(&[str("name")]));
    reg.method(MethodSpec::new(
        &path("get_assignable_modules"),
        get_assignable_modules,
    ));
    reg.method(
        MethodSpec::new(&path("set_workspace_module"), set_workspace_module)
            .params(&[str("name"), str("module")]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.custom_workspace.custom_workspace.reset_workspace_customization",
            reset_workspace_customization,
        )
        .params(&[str("workspace")]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// An empty set opens the page to everyone, so only an empty list, dict, or text produces it.
    #[test]
    fn malformed_roles_do_not_become_empty() {
        for empty in [json!([]), json!({}), json!(""), json!([null, "", {}])] {
            assert!(role_names(&empty).unwrap().is_empty(), "{empty}");
        }
        for (roles, item_name) in [
            (json!([{"role": "B"}, "A", {"role": "B"}]), vec!["A", "B"]),
            (json!({"role": "KT User"}), vec!["role"]),
            (json!("KT"), vec!["K", "T"]),
        ] {
            let outcome = role_names(&roles).unwrap();
            assert_eq!(
                outcome.iter().map(String::as_str).collect::<Vec<_>>(),
                item_name
            );
        }
        for wrong in [json!(5), json!(true), Json::Null, json!([{"role": null}])] {
            let e = role_names(&wrong).unwrap_err();
            assert_eq!(e.exc, ExcType::TypeError, "{wrong}");
        }
    }

    #[test]
    fn new_page_roles() {
        for empty in [Json::Null, json!([]), json!(""), json!([{}, {"role": ""}])] {
            assert!(page_roles(&empty).unwrap().is_empty(), "{empty}");
        }
        assert_eq!(
            page_roles(&json!([{"role": "A"}, {"idx": 2}, {"role": "B"}])).unwrap(),
            [json!("A"), json!("B")]
        );
        for (wrong, exc) in [
            (json!(["System Manager"]), ExcType::AttributeError),
            (json!([{"role": "A"}, null]), ExcType::AttributeError),
            (json!({"role": "A"}), ExcType::AttributeError),
            (json!("System Manager"), ExcType::AttributeError),
            (json!(5), ExcType::TypeError),
            (json!(true), ExcType::TypeError),
        ] {
            let e = page_roles(&wrong).unwrap_err();
            assert_eq!(e.exc, exc, "{wrong}");
        }
    }
}
