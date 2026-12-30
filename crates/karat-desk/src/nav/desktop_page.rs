//! `frappe.desk.desktop.get_desktop_page` and `get_installed_apps` (FR-DESK-2, docs/m4/boot.md section 7): the
//! content of one workspace (link cards, charts, shortcuts, onboarding, quick lists, number cards, custom blocks)
//! after permissions and customization, and the list of installed apps.
//!
//! Upstream: `desk/desktop.py:Workspace` (`__init__`, `build_workspace`, `get_links`, `get_charts`,
//! `get_shortcuts`, `get_onboardings`, `get_quick_lists`, `get_number_cards`, `get_custom_blocks`, `_prepare_item`,
//! `_doctype_contains_a_record`, `is_custom_block_permitted`), `handle_not_exist`, `get_desktop_page`,
//! `get_table_with_counts`, `get_custom_reports_and_doctypes`, `workspace.py:Workspace.get_link_groups`.

use super::NavCtx;
use super::workspaces::{self, json_truthy, py_str, row_json};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_doc::{AsDict, Metas};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// Path method `get_desktop_page`.
pub const GET_DESKTOP_PAGE: &str = "frappe.desk.desktop.get_desktop_page";
/// Path method `get_installed_apps`.
pub const GET_INSTALLED_APPS: &str = "frappe.desk.desktop.get_installed_apps";

/// Report types that make a shortcut `is_query_report` (`get_shortcuts`).
const QUERY_REPORT_TYPES: [&str; 3] = ["Query Report", "Script Report", "Custom Report"];

/// `Workspace(page)` (`desktop.py`): the workspace document (with customization) and the `DeskViews` permission
/// context.
struct WorkspaceView {
    doc: Document,
    metas: Metas,
    onboarding_list: Vec<String>,
    /// `get_table_with_counts()` (loaded when first needed; upstream computes it in `__init__`).
    table_counts: Option<HashMap<String, Json>>,
}

/// `[x["data"]["onboarding_name"] for x in loads(content) if x["type"] == "onboarding"]`.
fn onboarding_names(content: &str) -> FrappeResult<Vec<String>> {
    let not_subscriptable = |ty: &str| {
        FrappeError::new(
            ExcType::TypeError,
            format!("'{ty}' object is not subscriptable"),
        )
    };
    let str_index = || {
        FrappeError::new(
            ExcType::TypeError,
            "string indices must be integers, not 'str'",
        )
    };
    let items = match karat_meta::user_settings::json_loads_stdlib(content)? {
        Json::Array(items) => items,
        // Iteration over a dict (text keys) or str (characters), then `x["type"]` on a text.
        Json::Object(m) if m.is_empty() => return Ok(Vec::new()),
        Json::String(s) if s.is_empty() => return Ok(Vec::new()),
        Json::Object(_) | Json::String(_) => return Err(str_index()),
        other => {
            let ty = match other {
                Json::Bool(_) => "bool",
                Json::Number(n) if n.is_f64() => "float",
                Json::Number(_) => "int",
                _ => "NoneType",
            };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("'{ty}' object is not iterable"),
            ));
        }
    };
    let mut out = Vec::new();
    for x in items {
        let x = match x {
            Json::Object(x) => x,
            Json::String(_) => return Err(str_index()),
            Json::Array(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "list indices must be integers or slices, not str",
                ));
            }
            Json::Bool(_) => return Err(not_subscriptable("bool")),
            Json::Number(n) if n.is_f64() => return Err(not_subscriptable("float")),
            Json::Number(_) => return Err(not_subscriptable("int")),
            Json::Null => return Err(not_subscriptable("NoneType")),
        };
        let Some(ty) = x.get("type") else {
            return Err(FrappeError::new(ExcType::KeyError, "'type'"));
        };
        if ty.as_str() == Some("onboarding") {
            let Some(data) = x.get("data") else {
                return Err(FrappeError::new(ExcType::KeyError, "'data'"));
            };
            let Some(name) = data.get("onboarding_name") else {
                // STUB S-DESK-05: an onboarding block without `onboarding_name` (KeyError/TypeError upstream).
                return Err(FrappeError::not_implemented(
                    "get_desktop_page onboarding block without onboarding_name",
                ));
            };
            out.push(match name {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            });
        }
    }
    Ok(out)
}

/// `_(text)` for language `en` (identity); other languages are guarded in [`get_desktop_page`].
fn translate(text: &str) -> String {
    text.to_owned()
}

/// `handle_not_exist`: DoesNotExistError -> `frappe.clear_last_message()` and `[]`.
fn not_exist_to_empty(ctx: &mut Ctx, r: FrappeResult<Vec<Json>>) -> FrappeResult<Vec<Json>> {
    match r {
        Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
            ctx.absorb_pending_message(&mut e);
            ctx.clear_last_message();
            Ok(Vec::new())
        }
        other => other,
    }
}

fn get_text(map: &Map<String, Json>, key: &str) -> Option<String> {
    match map.get(key) {
        None | Some(Json::Null) => None,
        Some(Json::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

impl WorkspaceView {
    /// `Workspace.__init__(page, minimal=False)`; None = the workspace does not exist (DoesNotExistError upstream).
    async fn load(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Self>> {
        let names_customized = workspaces::customized_names(ctx).await?;
        let customization = workspaces::shown_customization(ctx, &names_customized, name).await?;
        let Some(loaded) = karat_doc::get_doc(ctx, "Workspace", name, false).await? else {
            return Ok(None);
        };
        let mut doc = loaded.doc;
        if let Some(c) = &customization {
            workspaces::apply_customization(ctx, &mut doc, &loaded.metas, c).await?;
        }
        let content = doc
            .get("content")
            .filter(|v| karat_core::meta::value_truthy(Some(v)))
            .map(py_str);
        let onboarding_list = match content {
            Some(c) => onboarding_names(&c)?,
            None => Vec::new(),
        };
        Ok(Some(Self {
            doc,
            metas: loaded.metas,
            onboarding_list,
            table_counts: None,
        }))
    }

    fn rows(&self, field: &str) -> &[Document] {
        self.doc.children.get(field).map_or(&[][..], Vec::as_slice)
    }

    fn as_dict(&self, child: &Document, no_nulls: bool) -> FrappeResult<Map<String, Json>> {
        karat_doc::as_dict(child, &self.metas, AsDict { no_nulls })
    }

    /// `get_table_with_counts()`: `information_schema.tables.table_rows` per table of the site DB (InnoDB estimate).
    async fn table_counts(&mut self, ctx: &mut Ctx) -> FrappeResult<&HashMap<String, Json>> {
        if self.table_counts.is_none() {
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `table_name` AS `name`, `table_rows` AS `count` FROM `information_schema`.`tables` \
                 WHERE `table_schema` = DATABASE()",
                &[],
            )
            .await?;
            let mut counts = HashMap::new();
            for r in rows {
                let name = r.get("name").map(py_str).unwrap_or_default();
                let name = name.strip_prefix("tab").unwrap_or(&name).to_owned();
                counts.insert(name, r.get("count").map_or(Json::Null, Value::to_json));
            }
            self.table_counts = Some(counts);
        }
        Ok(self.table_counts.get_or_insert_with(HashMap::new))
    }

    /// `_doctype_contains_a_record(name)`: the table count. The branch `frappe.db.exists(name)` (without `dn`) reads
    /// `tabSingles` with field `name`, which never exists, so it is never true.
    async fn contains_a_record(&mut self, ctx: &mut Ctx, name: &str) -> FrappeResult<Json> {
        Ok(self
            .table_counts(ctx)
            .await?
            .get(name)
            .cloned()
            .unwrap_or(Json::Bool(false)))
    }

    /// `_prepare_item(item)`.
    async fn prepare_item(
        &mut self,
        ctx: &mut Ctx,
        mut item: Map<String, Json>,
    ) -> FrappeResult<Map<String, Json>> {
        if json_truthy(item.get("dependencies")) {
            let deps: Vec<String> = get_text(&item, "dependencies")
                .unwrap_or_default()
                .split(',')
                .map(|d| d.trim().to_owned())
                .collect();
            let mut incomplete = Vec::new();
            for d in deps {
                if !json_truthy(Some(&self.contains_a_record(ctx, &d).await?)) {
                    incomplete.push(Json::String(d));
                }
            }
            let value = if incomplete.is_empty() {
                Json::String(String::new())
            } else {
                Json::Array(incomplete)
            };
            item.insert("incomplete_dependencies".into(), value);
        }
        if json_truthy(item.get("onboard"))
            && item.get("type").and_then(Json::as_str) == Some("doctype")
        {
            let name = get_text(&item, "name").unwrap_or_default();
            let count = self.contains_a_record(ctx, &name).await?;
            item.insert("count".into(), count);
        }
        if item.get("link_type").and_then(Json::as_str) == Some("DocType") {
            let link_to = get_text(&item, "link_to").unwrap_or_default();
            let meta = karat_meta::get_meta(ctx, &link_to)
                .await
                .map_err(FrappeError::from)?;
            let description = meta.get("description").map_or(Json::Null, Value::to_json);
            item.insert("description".into(), description);
        }
        let label = match get_text(&item, "label").filter(|s| !s.is_empty()) {
            Some(l) => translate(&l),
            None => translate(&get_text(&item, "name").unwrap_or_default()),
        };
        item.insert("label".into(), Json::String(label));
        Ok(item)
    }

    /// `workspace.py:Workspace.get_link_groups()`.
    fn link_groups(&self, country: Option<&str>) -> FrappeResult<Vec<Map<String, Json>>> {
        let only_for_ok =
            |m: &Map<String, Json>| match get_text(m, "only_for").filter(|s| !s.is_empty()) {
                None => true,
                Some(o) => Some(o.as_str()) == country,
            };
        let mut cards = Vec::new();
        let mut current: Map<String, Json> = Map::new();
        current.insert("label".into(), json!("Link"));
        current.insert("type".into(), json!("Card Break"));
        current.insert("icon".into(), Json::Null);
        current.insert("hidden".into(), Json::Bool(false));
        let mut card_links: Vec<Json> = Vec::new();
        for link in self.rows("links") {
            let link = self.as_dict(link, false)?;
            if link.get("type").and_then(Json::as_str) == Some("Card Break") {
                if !card_links.is_empty() && only_for_ok(&current) {
                    current.insert("links".into(), Json::Array(std::mem::take(&mut card_links)));
                    cards.push(std::mem::take(&mut current));
                }
                current = link;
                card_links = Vec::new();
            } else if only_for_ok(&link) {
                card_links.push(Json::Object(link));
            }
        }
        current.insert("links".into(), Json::Array(card_links));
        cards.push(current);
        Ok(cards)
    }

    /// `get_links()` (without `handle_not_exist`).
    async fn links(&mut self, ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Vec<Json>> {
        let country = ctx.system_settings.get_str("country").map(str::to_owned);
        let mut cards = self.link_groups(country.as_deref())?;
        if !karat_core::meta::value_truthy(self.doc.get("hide_custom")) {
            let module = self.doc.get("module").map(py_str);
            cards.extend(custom_reports_and_doctypes(ctx, module.as_deref()).await?);
        }
        // `default_country = frappe.db.get_default("country")`: Workspace Link has no `country` field, so
        // `item.country` is always None and this value is not used.
        let mut new_data = Vec::new();
        for card in cards {
            let links: Vec<Json> = match card.get("links") {
                Some(Json::Array(a)) => a.clone(),
                _ => Vec::new(),
            };
            let mut new_items = Vec::new();
            for item in links {
                let Json::Object(item) = item else { continue };
                if json_truthy(item.get("country")) {
                    // STUB S-DESK-05: a card link with `country` (only from third-party custom cards).
                    return Err(ctx.not_implemented("get_desktop_page card link with a country"));
                }
                let link_to = get_text(&item, "link_to").unwrap_or_default();
                let link_type = get_text(&item, "link_type").unwrap_or_default();
                if nav.is_item_allowed(ctx, &link_to, &link_type).await? {
                    new_items.push(Json::Object(self.prepare_item(ctx, item).await?));
                }
            }
            if !new_items.is_empty() {
                let mut new_card = card.clone();
                new_card.insert("links".into(), Json::Array(new_items));
                let label = translate(&get_text(&new_card, "label").unwrap_or_default());
                new_card.insert("label".into(), Json::String(label));
                new_data.push(Json::Object(new_card));
            }
        }
        Ok(new_data)
    }

    /// The shared part of `get_charts`/`get_number_cards`: `frappe.has_permission(doctype, throw=False)`, then per
    /// row `frappe.has_permission(doctype, doc=<link>)` and the label.
    async fn linked_widgets(
        &self,
        ctx: &mut Ctx,
        parentfield: &str,
        doctype: &str,
        link_field: &str,
    ) -> FrappeResult<Vec<Json>> {
        let mut out = Vec::new();
        if !karat_perm::has_permission(ctx, HasPerm::new(doctype, "read").quiet()).await? {
            return Ok(out);
        }
        for row in self.rows(parentfield) {
            let link = row.get(link_field).map(py_str).unwrap_or_default();
            if karat_perm::has_permission(ctx, HasPerm::new(doctype, "read").name(&link).quiet())
                .await?
            {
                let mut row = row.clone();
                let label = match row.get("label").map(py_str).filter(|s| !s.is_empty()) {
                    Some(l) => translate(&l),
                    None => translate(&link),
                };
                row.set("label", Value::Str(label));
                out.push(Json::Object(self.as_dict(&row, true)?));
            }
        }
        Ok(out)
    }

    /// `get_shortcuts()` (without `handle_not_exist`).
    async fn shortcuts(&self, ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Vec<Json>> {
        let mut items = Vec::new();
        let mut domains: Option<Vec<String>> = None;
        for item in self.rows("shortcuts") {
            let mut new_item = self.as_dict(item, false)?;
            let link_to = item.get("link_to").map(py_str).unwrap_or_default();
            let ty = item.get("type").map(py_str).unwrap_or_default();
            if !nav.is_item_allowed(ctx, &link_to, &ty).await? {
                continue;
            }
            // `_in_active_domains(item)`.
            if let Some(domain) = item
                .get("restrict_to_domain")
                .map(py_str)
                .filter(|d| !d.is_empty())
            {
                if domains.is_none() {
                    domains = Some(karat_perm::boot::active_domains(ctx).await?);
                }
                if !domains.as_ref().is_some_and(|d| d.contains(&domain)) {
                    continue;
                }
            }
            if ty == "Report" {
                let reports = nav.allowed_reports(ctx).await?;
                let report = reports.get(&link_to);
                let report_type = report
                    .and_then(|r| r.get("report_type"))
                    .and_then(Json::as_str);
                if report_type.is_some_and(|t| QUERY_REPORT_TYPES.contains(&t)) {
                    new_item.insert("is_query_report".into(), json!(1));
                } else {
                    let ref_doctype = report
                        .and_then(|r| r.get("ref_doctype"))
                        .cloned()
                        .unwrap_or(Json::Null);
                    new_item.insert("ref_doctype".into(), ref_doctype);
                }
            }
            let label = match item.get("label").map(py_str).filter(|s| !s.is_empty()) {
                Some(l) => translate(&l),
                None => translate(&link_to),
            };
            new_item.insert("label".into(), Json::String(label));
            items.push(Json::Object(new_item));
        }
        Ok(items)
    }

    /// `get_onboardings()` (without `handle_not_exist`; M5 S10, S-DESK-05 c): [`super::onboarding::onboardings`].
    async fn onboardings(&self, ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
        super::onboarding::onboardings(ctx, &self.onboarding_list).await
    }

    /// `get_quick_lists()` (without `handle_not_exist`).
    async fn quick_lists(&self, ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Vec<Json>> {
        let mut items = Vec::new();
        for item in self.rows("quick_lists") {
            let document_type = item.get("document_type").map(py_str).unwrap_or_default();
            if nav.is_item_allowed(ctx, &document_type, "doctype").await? {
                let mut new_item = self.as_dict(item, false)?;
                let label = match item.get("label").map(py_str).filter(|s| !s.is_empty()) {
                    Some(l) => translate(&l),
                    None => translate(&document_type),
                };
                new_item.insert("label".into(), Json::String(label));
                items.push(Json::Object(new_item));
            }
        }
        Ok(items)
    }

    /// `get_custom_blocks()` (without `handle_not_exist`).
    async fn custom_blocks(&self, ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Vec<Json>> {
        let mut out = Vec::new();
        if !karat_perm::has_permission(ctx, HasPerm::new("Custom HTML Block", "read").quiet())
            .await?
        {
            return Ok(out);
        }
        for row in self.rows("custom_blocks") {
            let block = row.get("custom_block_name").map(py_str).unwrap_or_default();
            if !karat_perm::has_permission(
                ctx,
                HasPerm::new("Custom HTML Block", "read")
                    .name(&block)
                    .quiet(),
            )
            .await?
            {
                continue;
            }
            if !custom_block_permitted(ctx, nav, &block).await? {
                continue;
            }
            let mut row = row.clone();
            let label = match row.get("label").map(py_str).filter(|s| !s.is_empty()) {
                Some(l) => translate(&l),
                None => translate(&block),
            };
            row.set("label", Value::Str(label));
            out.push(Json::Object(self.as_dict(&row, true)?));
        }
        Ok(out)
    }
}

/// `is_custom_block_permitted(name)`: `get_all("Has Role", fields=["role"], filters={"parent": name})`.
async fn custom_block_permitted(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    block: &str,
) -> FrappeResult<bool> {
    let args = ExecuteArgs::new()
        .set("fields", json!(["role"]))
        .set("filters", json!({"parent": block}))
        .set("limit_page_length", json!(0));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Has Role", args).await?;
    let allowed: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("role").map(py_str))
        .collect();
    if allowed.is_empty() {
        return Ok(true);
    }
    let mine = nav.roles(ctx).await?;
    Ok(allowed.iter().any(|r| mine.contains(r)))
}

/// `get_custom_reports_and_doctypes(module)`: the "Custom Documents" and "Custom Reports" cards.
async fn custom_reports_and_doctypes(
    ctx: &mut Ctx,
    module: Option<&str>,
) -> FrappeResult<Vec<Map<String, Json>>> {
    let module = module.map_or(Json::Null, |m| Json::String(m.to_owned()));
    // `get_custom_doctype_list(module)`.
    let args = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set(
            "filters",
            json!({"custom": 1, "istable": 0, "module": module}),
        )
        .set("order_by", json!("name"))
        .set("limit_page_length", json!(0));
    let doctypes = karat_db::query::run_list(&mut CtxEnv::new(ctx), "DocType", args).await?;
    let doctype_links: Vec<Json> = doctypes
        .iter()
        .map(|d| {
            let name = d.get("name").map(py_str).unwrap_or_default();
            json!({"type": "Link", "link_type": "doctype", "link_to": name, "label": translate(&name)})
        })
        .collect();
    // `get_custom_report_list(module)`.
    let args = ExecuteArgs::new()
        .set("fields", json!(["name", "ref_doctype", "report_type"]))
        .set(
            "filters",
            json!({"is_standard": "No", "disabled": 0, "module": module}),
        )
        .set("order_by", json!("name"))
        .set("limit_page_length", json!(0));
    let reports = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Report", args).await?;
    let report_links: Vec<Json> = reports
        .iter()
        .map(|r| {
            let row = row_json(r);
            let name = get_text(&row, "name").unwrap_or_default();
            let ref_doctype = row.get("ref_doctype").cloned().unwrap_or(Json::Null);
            let is_query = row
                .get("report_type")
                .and_then(Json::as_str)
                .is_some_and(|t| QUERY_REPORT_TYPES.contains(&t));
            json!({
                "type": "Link",
                "link_type": "report",
                "doctype": ref_doctype,
                "dependencies": ref_doctype,
                "is_query_report": i64::from(is_query),
                "label": translate(&name),
                "link_to": name,
                "report_ref_doctype": ref_doctype,
            })
        })
        .collect();
    let card = |label: &str, links: Vec<Json>| {
        let mut m = Map::new();
        m.insert("label".into(), Json::String(translate(label)));
        m.insert("links".into(), Json::Array(links));
        m
    };
    Ok(vec![
        card("Custom Documents", doctype_links),
        card("Custom Reports", report_links),
    ])
}

/// `get_desktop_page(page)` after `loads(page)`.
pub async fn desktop_page(ctx: &mut Ctx, page: &Json) -> FrappeResult<Json> {
    let Json::Object(page) = page else {
        // `page.get("name")` on a JSON value other than a dict.
        let ty = match page {
            Json::Array(_) => "list",
            Json::String(_) => "str",
            Json::Number(n) if n.is_f64() => "float",
            Json::Number(_) => "int",
            Json::Bool(_) => "bool",
            Json::Null => "NoneType",
            Json::Object(_) => "dict",
        };
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!("'{ty}' object has no attribute 'get'"),
        ));
    };
    let Some(Json::String(name)) = page.get("name") else {
        // STUB S-DESK-05: `name` is not str: `get_cached_doc("Workspace", None)` loads the name "Workspace" (the Single
        // path of `get_doc_str`), an int/dict name goes through the `get_doc` filters; their `not found` message is not
        // mapped yet.
        return Err(ctx.not_implemented(
            "get_desktop_page with a page.name that is not a str (log_error Workspace Missing)",
        ));
    };
    let name = name.clone();
    let mut nav = NavCtx::new(ctx);
    let Some(mut view) = WorkspaceView::load(ctx, &name).await? else {
        // M5 S9: `except DoesNotExistError: frappe.log_error("Workspace Missing"); return {}`. The `frappe.throw`
        // message from `Document.load_from_db` ("Workspace <name> not found") stays in message_log (it is not cleared).
        let mut e = karat_doc::load::not_found(ctx, "Workspace", &name);
        ctx.absorb_pending_message(&mut e);
        karat_doc::error_log::log_error_with(
            ctx,
            karat_doc::error_log::LogErrorArgs {
                title: Some("Workspace Missing"),
                exc: Some(&e),
                ..Default::default()
            },
        )
        .await?;
        return Ok(json!({}));
    };
    let user = ctx.user.clone();
    let wm = nav.is_workspace_manager(ctx).await?;
    if !karat_perm::hooks::desk::workspace_allows(&view.doc, &user, wm) {
        return Err(FrappeError::throw(
            ExcType::PermissionError,
            "You do not have access to this workspace.",
        ));
    }
    // `build_workspace()`: upstream computation order (cards, charts, shortcuts, onboardings, quick_lists,
    // number_cards, custom_blocks).
    let r = view.links(ctx, &mut nav).await;
    let cards = not_exist_to_empty(ctx, r)?;
    let r = view
        .linked_widgets(ctx, "charts", "Dashboard Chart", "chart_name")
        .await;
    let charts = not_exist_to_empty(ctx, r)?;
    let r = view.shortcuts(ctx, &mut nav).await;
    let shortcuts = not_exist_to_empty(ctx, r)?;
    // `get_onboardings` is not wrapped in `handle_not_exist`: DoesNotExistError (e.g. a referenced Onboarding Step
    // does not exist) reaches `except DoesNotExistError: frappe.log_error("Workspace Missing"); return {}` (M5 S10).
    let onboardings = match view.onboardings(ctx).await {
        Ok(items) => items,
        Err(mut e) if e.exc.is_a(ExcType::DoesNotExistError) => {
            ctx.absorb_pending_message(&mut e);
            karat_doc::error_log::log_error_with(
                ctx,
                karat_doc::error_log::LogErrorArgs {
                    title: Some("Workspace Missing"),
                    exc: Some(&e),
                    ..Default::default()
                },
            )
            .await?;
            return Ok(json!({}));
        }
        Err(e) => return Err(e),
    };
    let r = view.quick_lists(ctx, &mut nav).await;
    let quick_lists = not_exist_to_empty(ctx, r)?;
    let r = view
        .linked_widgets(ctx, "number_cards", "Number Card", "number_card_name")
        .await;
    let number_cards = not_exist_to_empty(ctx, r)?;
    let r = view.custom_blocks(ctx, &mut nav).await;
    let custom_blocks = not_exist_to_empty(ctx, r)?;
    Ok(json!({
        "charts": {"items": charts},
        "shortcuts": {"items": shortcuts},
        "cards": {"items": cards},
        "onboardings": {"items": onboardings},
        "quick_lists": {"items": quick_lists},
        "number_cards": {"items": number_cards},
        "custom_blocks": {"items": custom_blocks},
    }))
}

/// `@frappe.whitelist() @frappe.read_only() get_desktop_page(page: str)`.
fn get_desktop_page<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let page = args.str("page").unwrap_or_default().to_owned();
        let page = karat_meta::user_settings::json_loads_stdlib(&page)?;
        Ok(Some(desktop_page(ctx, &page).await?))
    })
}

/// `@frappe.whitelist() get_installed_apps()`: `frappe.get_installed_apps()`.
fn get_installed_apps<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        Ok(Some(Json::Array(
            apps.iter().cloned().map(Json::String).collect(),
        )))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(GET_DESKTOP_PAGE, get_desktop_page)
            .params(&[Param::required("page", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(GET_INSTALLED_APPS, get_installed_apps));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_names_from_content() {
        let c = r#"[{"type":"header","data":{}},{"type":"onboarding","data":{"onboarding_name":"Mulai"}}]"#;
        assert_eq!(onboarding_names(c).ok(), Some(vec!["Mulai".to_owned()]));
        assert!(onboarding_names("[]").is_ok_and(|v| v.is_empty()));
        assert!(onboarding_names("[{}]").is_err());
        assert!(onboarding_names("{}").is_ok_and(|v| v.is_empty()));
        assert!(onboarding_names(r#"{"a":1}"#).is_err());
    }

    // --- DB tests (M5 S9, S-DESK-05 a): a private DB from a snapshot (`KARAT_TEST_SITES`); the transaction is rolled
    // back when `Ctx` is dropped, but `tabError Log` is MyISAM and persists, so its rows are deleted at the end of the
    // test. A random cache prefix per test (rule A9, K-M5-9: a roles/permission cache from an uncommitted transaction
    // is not shared), deleted at the end.

    async fn db_ctx_as(user: &str) -> Option<(Ctx, karat_core::cache::SiteCache)> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let prefix = format!(
            "karat_test_s09dp_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos()
        );
        let cache = karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix);
        if !cache.ping().await {
            return None;
        }
        // A9 on the failure path (G3-fix-b): the keys with the prefix are dropped when `Ctx` is dropped, also if the
        // test panics.
        let a9 = crate::misc::scheduler::tests::A9Keys::for_site(&site.config, &prefix);
        let site = std::sync::Arc::new(karat_core::Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            cache.clone(),
            site.epochs.clone(),
        ));
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test(
                "POST",
                "/api/method/frappe.desk.desktop.get_desktop_page",
                &[],
            ),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user(user, Some("System User".into()));
        ctx.ext.insert(a9);
        Some((ctx, cache))
    }

    /// Takes, then deletes the test's Error Log rows (`method`, `error` contains `needle`).
    async fn take_error_logs(ctx: &mut Ctx, method: &str, needle: &str) -> Vec<String> {
        let where_ = "FROM `tabError Log` WHERE `method` = ? AND `error` LIKE ?";
        let params = [Value::from(method), Value::from(format!("%{needle}%"))];
        let rows = karat_db::sql(&mut ctx.db, &format!("SELECT `error` {where_}"), &params)
            .await
            .unwrap();
        karat_db::execute(&mut ctx.db, &format!("DELETE {where_}"), &params)
            .await
            .unwrap();
        rows.iter()
            .map(|r| r.get("error").map(py_str).unwrap_or_default())
            .collect()
    }

    /// `get_desktop_page` of a workspace that does not exist: `{}`, the `not found` message stays in message_log, one
    /// Error Log "Workspace Missing" (`desktop.py:get_desktop_page` `except DoesNotExistError`).
    #[tokio::test]
    async fn workspace_missing_writes_error_log_db() {
        let Some((mut ctx, cache)) = db_ctx_as("Administrator").await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
            return;
        };
        let name = format!("s9-ws-hilang-{}", std::process::id());
        let out = desktop_page(&mut ctx, &json!({ "name": name }))
            .await
            .unwrap();
        let logs = take_error_logs(&mut ctx, "Workspace Missing", &name).await;
        assert_eq!(out, json!({}));
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(
            logs[0].contains(&format!("Workspace {name} not found")),
            "{logs:?}"
        );
        let msgs: Vec<Json> = ctx.message_log.iter().map(|m| m.message.clone()).collect();
        assert_eq!(msgs, vec![json!(format!("Workspace {name} not found"))]);
        // A `page.name` that is not str is still D-4.
        let err = desktop_page(&mut ctx, &json!({ "name": 5 }))
            .await
            .unwrap_err();
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        assert_eq!(err.exc, ExcType::NotImplementedError);
    }

    /// `DeskViews.get_allowed_dashboards`: a missing Dashboard Chart link -> `clear_last_message` + Error Log;
    /// a dashboard without any other permitted link is not in the list (`dashboard.py:get_permitted_charts`). Not as
    /// Administrator: `permissions.py:has_permission` allows Administrator without loading the document.
    #[tokio::test]
    async fn missing_dashboard_chart_writes_error_log_db() {
        let Some((mut ctx, cache)) = db_ctx_as("user_sysmgr@example.com").await else {
            eprintln!("KARAT_TEST_SITES or Karat Redis is not available, skipped");
            return;
        };
        let uniq = std::process::id();
        let dash = format!("s9-dash-{uniq}");
        let chart = format!("s9-chart-hilang-{uniq}");
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabDashboard` (`name`, `dashboard_name`, `creation`, `modified`, `owner`, `modified_by`) \
             VALUES (?, ?, NOW(6), NOW(6), 'Administrator', 'Administrator')",
            &[Value::from(dash.as_str()), Value::from(dash.as_str())],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabDashboard Chart Link` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `chart`, \
             `creation`, `modified`, `owner`, `modified_by`) VALUES (?, ?, 'Dashboard', 'charts', 1, ?, NOW(6), \
             NOW(6), 'Administrator', 'Administrator')",
            &[
                Value::from(format!("s9-link-{uniq}")),
                Value::from(dash.as_str()),
                Value::from(chart.as_str()),
            ],
        )
        .await
        .unwrap();
        let out = crate::nav::desk_views::allowed_dashboards(&mut ctx).await;
        let title = format!("Dashboard Chart '{chart}' not found or its source DocType is missing");
        let logs = take_error_logs(&mut ctx, &title, &chart).await;
        ctx.db.rollback_and_chain().await.unwrap();
        cache.delete_pattern("*").await.unwrap();
        let out = out.unwrap();
        assert!(out.iter().all(|d| d.name != dash));
        assert_eq!(logs.len(), 1, "{logs:?}");
        assert!(ctx.message_log.is_empty(), "{:?}", ctx.message_log);
    }
}
