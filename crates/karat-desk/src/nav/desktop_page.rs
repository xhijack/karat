//! `frappe.desk.desktop.get_desktop_page` dan `get_installed_apps` (FR-DESK-2, docs/m4/boot.md bagian 7): isi satu
//! workspace (kartu tautan, chart, shortcut, onboarding, quick list, number card, custom block) setelah izin dan
//! customization, dan daftar app terpasang.
//!
//! Upstream: `desk/desktop.py:Workspace` (`__init__`, `build_workspace`, `get_links`, `get_charts`, `get_shortcuts`,
//! `get_onboardings`, `get_quick_lists`, `get_number_cards`, `get_custom_blocks`, `_prepare_item`,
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

/// Tipe report yang membuat shortcut `is_query_report` (`get_shortcuts`).
const QUERY_REPORT_TYPES: [&str; 3] = ["Query Report", "Script Report", "Custom Report"];

/// `Workspace(page)` (`desktop.py`): dokumen workspace (dengan customization) dan konteks izin `DeskViews`.
struct WorkspaceView {
    doc: Document,
    metas: Metas,
    onboarding_list: Vec<String>,
    /// `get_table_with_counts()` (dimuat saat pertama dibutuhkan; upstream menghitungnya di `__init__`).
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
        // Iterasi dict (key teks) atau str (karakter), lalu `x["type"]` pada teks.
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
                // STUB S-DESK-05: blok onboarding tanpa `onboarding_name` (KeyError/TypeError upstream).
                return Err(FrappeError::not_implemented(
                    "get_desktop_page blok onboarding tanpa onboarding_name",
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

/// `_(text)` untuk bahasa `en` (identitas); bahasa lain dijaga di [`get_desktop_page`].
fn translate(text: &str) -> String {
    text.to_owned()
}

/// `handle_not_exist`: DoesNotExistError -> `frappe.clear_last_message()` dan `[]`.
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
    /// `Workspace.__init__(page, minimal=False)`; None = workspace tidak ada (DoesNotExistError upstream).
    async fn load(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Self>> {
        let names_customized = workspaces::customized_names(ctx).await?;
        let customization = workspaces::shown_customization(ctx, &names_customized, name).await?;
        let Some(loaded) = karat_doc::get_doc(ctx, "Workspace", name, false).await? else {
            return Ok(None);
        };
        let mut doc = loaded.doc;
        if let Some(c) = &customization {
            workspaces::apply_customization(&mut doc, c)?;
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

    /// `get_table_with_counts()`: `information_schema.tables.table_rows` per tabel DB site (perkiraan InnoDB).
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

    /// `_doctype_contains_a_record(name)`: hitungan tabel. Cabang `frappe.db.exists(name)` (tanpa `dn`) membaca
    /// `tabSingles` dengan field `name`, yang tidak pernah ada, jadi tidak pernah benar.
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

    /// `get_links()` (tanpa `handle_not_exist`).
    async fn links(&mut self, ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Vec<Json>> {
        let country = ctx.system_settings.get_str("country").map(str::to_owned);
        let mut cards = self.link_groups(country.as_deref())?;
        if !karat_core::meta::value_truthy(self.doc.get("hide_custom")) {
            let module = self.doc.get("module").map(py_str);
            cards.extend(custom_reports_and_doctypes(ctx, module.as_deref()).await?);
        }
        // `default_country = frappe.db.get_default("country")`: Workspace Link tidak punya field `country`, jadi
        // `item.country` selalu None dan nilai ini tidak dipakai.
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
                    // STUB S-DESK-05: tautan kartu ber-`country` (hanya dari kartu kustom pihak ketiga).
                    return Err(ctx.not_implemented("get_desktop_page tautan kartu ber-country"));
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

    /// Bagian bersama `get_charts`/`get_number_cards`: `frappe.has_permission(doctype, throw=False)`, lalu per
    /// baris `frappe.has_permission(doctype, doc=<link>)` dan label.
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

    /// `get_shortcuts()` (tanpa `handle_not_exist`).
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

    /// `get_onboardings()` (tanpa `handle_not_exist`).
    async fn onboardings(&self, ctx: &mut Ctx) -> FrappeResult<Vec<Json>> {
        for name in &self.onboarding_list {
            // `get_onboarding_doc(onboarding)`.
            if !ctx.system_settings.truthy("enable_onboarding") {
                continue;
            }
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `is_complete` FROM `tabModule Onboarding` WHERE `name` = ? LIMIT 1",
                &[Value::from(name.as_str())],
            )
            .await?;
            let complete = match rows.first().and_then(|r| r.get("is_complete")) {
                None => true,
                Some(v) => karat_core::meta::value_truthy(Some(v)),
            };
            if complete {
                continue;
            }
            // STUB S-DESK-05: Module Onboarding yang belum selesai (`check_completion` meng-enqueue
            // `mark_as_completed`, `get_step_details`).
            return Err(ctx.not_implemented(format!(
                "get_desktop_page onboarding {name} yang belum selesai"
            )));
        }
        Ok(Vec::new())
    }

    /// `get_quick_lists()` (tanpa `handle_not_exist`).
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

    /// `get_custom_blocks()` (tanpa `handle_not_exist`).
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

/// `get_custom_reports_and_doctypes(module)`: kartu "Custom Documents" dan "Custom Reports".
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

/// `get_desktop_page(page)` setelah `loads(page)`.
pub async fn desktop_page(ctx: &mut Ctx, page: &Json) -> FrappeResult<Json> {
    let Json::Object(page) = page else {
        // `page.get("name")` pada nilai JSON selain dict.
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
    if ctx.lang != "en" {
        // STUB S-DESK-05: label `_()` untuk bahasa selain en (terjemahan M7).
        return Err(ctx.not_implemented("get_desktop_page untuk bahasa selain en"));
    }
    let name = match page.get("name") {
        Some(Json::String(s)) => Some(s.clone()),
        _ => None,
    };
    let mut nav = NavCtx::new(ctx);
    let view = match &name {
        Some(n) => WorkspaceView::load(ctx, n).await?,
        None => None,
    };
    let Some(mut view) = view else {
        // STUB S-DESK-05: `except DoesNotExistError: frappe.log_error("Workspace Missing"); return {}` (Error Log M5).
        return Err(ctx.not_implemented(format!(
            "get_desktop_page workspace {} tidak ada (log_error Workspace Missing)",
            name.as_deref().unwrap_or("None")
        )));
    };
    let user = ctx.user.clone();
    let wm = nav.is_workspace_manager(ctx).await?;
    if !karat_perm::hooks::desk::workspace_allows(&view.doc, &user, wm) {
        return Err(FrappeError::throw(
            ExcType::PermissionError,
            "You do not have access to this workspace.",
        ));
    }
    // `build_workspace()`: urutan hitung upstream (cards, charts, shortcuts, onboardings, quick_lists,
    // number_cards, custom_blocks).
    let r = view.links(ctx, &mut nav).await;
    let cards = not_exist_to_empty(ctx, r)?;
    let r = view
        .linked_widgets(ctx, "charts", "Dashboard Chart", "chart_name")
        .await;
    let charts = not_exist_to_empty(ctx, r)?;
    let r = view.shortcuts(ctx, &mut nav).await;
    let shortcuts = not_exist_to_empty(ctx, r)?;
    let r = view.onboardings(ctx).await;
    let onboardings = not_exist_to_empty(ctx, r)?;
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
    fn nama_onboarding_dari_content() {
        let c = r#"[{"type":"header","data":{}},{"type":"onboarding","data":{"onboarding_name":"Mulai"}}]"#;
        assert_eq!(onboarding_names(c).ok(), Some(vec!["Mulai".to_owned()]));
        assert!(onboarding_names("[]").is_ok_and(|v| v.is_empty()));
        assert!(onboarding_names("[{}]").is_err());
        assert!(onboarding_names("{}").is_ok_and(|v| v.is_empty()));
        assert!(onboarding_names(r#"{"a":1}"#).is_err());
    }
}
