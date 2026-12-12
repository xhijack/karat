//! `desk/desktop.py:get_workspaces` (FR-DESK-2): workspace yang boleh dilihat session user untuk boot dan
//! `DeskViews.allowed_workspaces`, beserta overlay Custom Workspace (`_overlay_customization_properties`,
//! `custom_workspace.py:get_customization`) dan `Workspace.is_permitted`.

use super::NavCtx;
use karat_core::{Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// Field `frappe.get_all("Workspace", fields=...)` di `get_workspaces`.
const WORKSPACE_FIELDS: [&str; 16] = [
    "name",
    "title",
    "for_user",
    "parent_page",
    "content",
    "public",
    "module",
    "icon",
    "indicator_color",
    "is_hidden",
    "sequence_id",
    "standard",
    "type",
    "link_type",
    "link_to",
    "external_link",
];

/// Hasil `get_workspaces()`: `{"pages": [...], "has_access": bool, "has_create_access": bool}`.
#[derive(Debug, Clone, Default)]
pub struct Workspaces {
    pub pages: Vec<Map<String, Json>>,
    pub has_access: bool,
    pub has_create_access: bool,
}

impl Workspaces {
    pub fn to_json(&self) -> Json {
        json!({
            "pages": self.pages.iter().cloned().map(Json::Object).collect::<Vec<_>>(),
            "has_access": self.has_access,
            "has_create_access": self.has_create_access,
        })
    }

    /// Nama halaman (`[page.name for page in get_workspaces()["pages"]]`).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.pages
            .iter()
            .filter_map(|p| p.get("name").and_then(Json::as_str))
    }
}

/// Baris DB sebagai dict JSON.
pub(crate) fn row_json(r: &Row) -> Map<String, Json> {
    r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()
}

pub(crate) fn py_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Str(s) => s.clone(),
        other => match other.to_json() {
            Json::String(s) => s,
            j => j.to_string(),
        },
    }
}

pub(crate) fn json_truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Array(a)) => !a.is_empty(),
        Some(Json::Object(o)) => !o.is_empty(),
    }
}

fn json_text(v: Option<&Json>) -> Option<&str> {
    v.and_then(Json::as_str).filter(|s| !s.is_empty())
}

/// Satu Custom Workspace (`custom_workspace.py:CustomWorkspace`), bagian yang dibaca navigasi.
#[derive(Debug, Clone)]
pub struct Customization {
    pub content: Option<String>,
    pub widgets: Option<String>,
    pub visibility: Option<String>,
    pub icon: Option<String>,
    pub indicator_color: Option<String>,
    pub override_sequence: bool,
    pub sequence_id: Value,
    pub added_roles: Vec<String>,
    pub removed_roles: Vec<String>,
}

/// `custom_workspace.py:get_customized_workspace_names()` (`get_all("Custom Workspace", pluck="workspace")`).
pub(crate) async fn customized_names(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let args = ExecuteArgs::new()
        .set("fields", json!(["workspace"]))
        .set("limit_page_length", json!(0));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Custom Workspace", args).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("workspace").map(py_str))
        .collect())
}

/// Role child `Has Role` (`parenttype`/`parentfield`) dokumen `parent`, urut `idx`.
async fn child_roles(
    ctx: &mut Ctx,
    parenttype: &str,
    parent: &str,
    parentfield: &str,
) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? \
         ORDER BY `idx` ASC",
        &[
            Value::from(parent),
            Value::from(parenttype),
            Value::from(parentfield),
        ],
    )
    .await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("role").map(py_str))
        .collect())
}

/// `get_shown_customization(workspace)`: customization hanya untuk workspace standar.
pub async fn shown_customization(
    ctx: &mut Ctx,
    names: &[String],
    workspace: &str,
) -> FrappeResult<Option<Customization>> {
    if !names.iter().any(|n| n == workspace) {
        return Ok(None);
    }
    // `frappe.get_cached_doc("Custom Workspace", workspace)`; DoesNotExistError -> None.
    let Some(row) = karat_db::sql(
        &mut ctx.db,
        "SELECT `content`, `widgets`, `visibility`, `icon`, `indicator_color`, `override_sequence`, \
         `sequence_id` FROM `tabCustom Workspace` WHERE `name` = ? LIMIT 1",
        &[Value::from(workspace)],
    )
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    let is_standard = karat_db::sql(
        &mut ctx.db,
        "SELECT `standard` FROM `tabWorkspace` WHERE `name` = ? LIMIT 1",
        &[Value::from(workspace)],
    )
    .await?
    .first()
    .is_some_and(|r| karat_core::meta::value_truthy(r.get("standard")));
    if !is_standard {
        return Ok(None);
    }
    let text = |k: &str| match row.get(k) {
        None | Some(Value::Null) => None,
        Some(v) => Some(py_str(v)).filter(|s| !s.is_empty()),
    };
    Ok(Some(Customization {
        content: text("content"),
        widgets: text("widgets"),
        visibility: text("visibility"),
        icon: text("icon"),
        indicator_color: text("indicator_color"),
        override_sequence: karat_core::meta::value_truthy(row.get("override_sequence")),
        sequence_id: row.get("sequence_id").cloned().unwrap_or(Value::Null),
        added_roles: child_roles(ctx, "Custom Workspace", workspace, "added_roles").await?,
        removed_roles: child_roles(ctx, "Custom Workspace", workspace, "removed_roles").await?,
    }))
}

/// `custom_workspace.py:effective_roles`: `(base - removed) | added` (urutan set Python tidak stabil; Karat
/// memakai urutan base lalu tambahan).
pub fn effective_roles(base: &[String], c: &Customization) -> Vec<String> {
    let mut out: Vec<String> = base
        .iter()
        .filter(|r| !c.removed_roles.contains(r))
        .cloned()
        .collect();
    for r in &c.added_roles {
        if !out.contains(r) {
            out.push(r.clone());
        }
    }
    out
}

/// `_overlay_customization_properties(pages)`: True bila ada `sequence_id` yang ditimpa.
fn overlay_properties(page: &mut Map<String, Json>, c: &Customization) -> bool {
    page.insert("is_customized".into(), Json::Bool(true));
    if let Some(content) = &c.content {
        page.insert("content".into(), Json::String(content.clone()));
        page.insert("is_layout_customized".into(), json!(1));
    }
    match c.visibility.as_deref() {
        Some("Hidden") => {
            page.insert("is_hidden".into(), json!(1));
        }
        Some("Visible") => {
            page.insert("is_hidden".into(), json!(0));
        }
        _ => {}
    }
    if let Some(icon) = &c.icon {
        page.insert("icon".into(), Json::String(icon.clone()));
    }
    if let Some(color) = &c.indicator_color {
        page.insert("indicator_color".into(), Json::String(color.clone()));
    }
    if c.override_sequence {
        page.insert("sequence_id".into(), c.sequence_id.to_json());
        return true;
    }
    false
}

/// Kolom `Custom Role` yang menautkan entri (`get_custom_allowed_roles(field, name)`).
#[derive(Debug, Clone, Copy)]
pub enum CustomRoleField {
    Page,
    Report,
}

/// `core/doctype/custom_role/custom_role.py:get_custom_allowed_roles(field, name)`.
pub async fn custom_allowed_roles(
    ctx: &mut Ctx,
    field: CustomRoleField,
    name: &str,
) -> FrappeResult<Vec<String>> {
    let sql = match field {
        CustomRoleField::Page => "SELECT `name` FROM `tabCustom Role` WHERE `page` = ? LIMIT 1",
        CustomRoleField::Report => "SELECT `name` FROM `tabCustom Role` WHERE `report` = ? LIMIT 1",
    };
    let Some(custom_role) = karat_db::sql(&mut ctx.db, sql, &[Value::from(name)])
        .await?
        .first()
        .and_then(|r| r.get("name").map(py_str))
        .filter(|s| !s.is_empty())
    else {
        return Ok(Vec::new());
    };
    child_roles(ctx, "Custom Role", &custom_role, "roles").await
}

/// `utils/modules.py:is_module_visible(module)` untuk session user.
pub async fn is_module_visible(ctx: &mut Ctx, module: Option<&str>) -> FrappeResult<bool> {
    let Some(module) = module.filter(|m| !m.is_empty()) else {
        return Ok(true);
    };
    let user = ctx.user.clone();
    Ok(!karat_perm::hooks::desk::blocked_modules(ctx, &user)
        .await?
        .iter()
        .any(|m| m == module))
}

/// Data per request yang dipakai `Workspace.is_permitted()` untuk setiap halaman `get_workspaces` (review G1 D-2).
/// Upstream membaca dokumen lewat `get_cached_doc` dan `get_blocked_modules(user)` sekali per halaman; Karat tanpa
/// cache dokumen, jadi keduanya dihitung sekali per panggilan: `get_blocked_modules` hanya membaca
/// `User.block_modules` session user, dan `Custom Role` ber-`page` diperiksa sekali agar `get_custom_allowed_roles`
/// per halaman hanya dijalankan bila memang ada Custom Role halaman.
#[derive(Debug, Default)]
struct PermitMemo {
    /// `get_blocked_modules(session.user)`; None = belum dibaca.
    blocked: Option<Vec<String>>,
    /// Ada baris `Custom Role` dengan `page` tidak kosong; None = belum diperiksa.
    page_custom_roles: Option<bool>,
}

impl PermitMemo {
    async fn module_visible(&mut self, ctx: &mut Ctx, module: Option<&str>) -> FrappeResult<bool> {
        let Some(module) = module.filter(|m| !m.is_empty()) else {
            return Ok(true);
        };
        if self.blocked.is_none() {
            let user = ctx.user.clone();
            self.blocked = Some(karat_perm::hooks::desk::blocked_modules(ctx, &user).await?);
        }
        Ok(!self
            .blocked
            .as_ref()
            .is_some_and(|b| b.iter().any(|m| m == module)))
    }

    /// `get_custom_allowed_roles("page", name)`. Bila tidak ada satu pun `Custom Role` ber-`page`, setiap
    /// `frappe.db.get_value("Custom Role", {"page": name})` bernilai None, jadi hasilnya kosong tanpa query per
    /// halaman; selain itu query per halaman yang sama dengan upstream dijalankan (kolasi MariaDB tetap berlaku).
    async fn page_roles(&mut self, ctx: &mut Ctx, name: &str) -> FrappeResult<Vec<String>> {
        if self.page_custom_roles.is_none() {
            let any = !karat_db::sql(
                &mut ctx.db,
                "SELECT 1 FROM `tabCustom Role` WHERE IFNULL(`page`, '') != '' LIMIT 1",
                &[],
            )
            .await?
            .is_empty();
            self.page_custom_roles = Some(any);
        }
        if self.page_custom_roles == Some(false) {
            return Ok(Vec::new());
        }
        custom_allowed_roles(ctx, CustomRoleField::Page, name).await
    }
}

/// `Workspace.is_permitted()` (`desktop.py`) atas dokumen workspace (role efektif sudah termasuk customization).
pub async fn is_permitted(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    name: &str,
    for_user: Option<&str>,
    module: Option<&str>,
    roles: &[String],
) -> FrappeResult<bool> {
    let mut memo = PermitMemo::default();
    permitted_memo(ctx, nav, &mut memo, name, for_user, module, roles).await
}

/// [`is_permitted`] dengan memo per panggilan `get_workspaces`.
async fn permitted_memo(
    ctx: &mut Ctx,
    nav: &mut NavCtx,
    memo: &mut PermitMemo,
    name: &str,
    for_user: Option<&str>,
    module: Option<&str>,
    roles: &[String],
) -> FrappeResult<bool> {
    if let Some(fu) = for_user.filter(|f| !f.is_empty())
        && fu == ctx.user
    {
        return Ok(true);
    }
    if !memo.module_visible(ctx, module).await? {
        return Ok(false);
    }
    let mut allowed: Vec<String> = roles.to_vec();
    allowed.extend(memo.page_roles(ctx, name).await?);
    if allowed.is_empty() {
        return Ok(true);
    }
    let mine = nav.roles(ctx).await?;
    Ok(allowed.iter().any(|r| mine.contains(r)))
}

/// Role child `roles` semua Workspace dalam satu query (pengganti `get_doc("Workspace")` per halaman yang hanya
/// dibaca `roles`-nya, review G1 D-2): nama workspace -> role urut `idx`.
async fn workspace_roles(ctx: &mut Ctx) -> FrappeResult<HashMap<String, Vec<String>>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent`, `role` FROM `tabHas Role` WHERE `parenttype` = 'Workspace' \
         AND `parentfield` = 'roles' ORDER BY `parent` ASC, `idx` ASC",
        &[],
    )
    .await?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for r in &rows {
        let (Some(parent), Some(role)) = (r.get("parent"), r.get("role")) else {
            continue;
        };
        out.entry(py_str(parent)).or_default().push(py_str(role));
    }
    Ok(out)
}

/// Memo per request `frappe.db.get_value("Module Def", module, "app_name", cache=True)`: `Database.value_cache`
/// (`database/database.py` 126, 659, 726) hidup selama objek `frappe.db` request, jadi boot membaca `Module Def`
/// sekali per modul (komentar upstream `get_module_placement`: "boot asks it once per module"; review G2 A-5).
#[derive(Default)]
struct ModuleAppMemo(std::collections::HashMap<String, Option<String>>);

/// `utils/modules.py:get_module_placement(module)`: app dari `modules.txt` (`frappe.local.module_app`), lalu
/// `Module Def.app_name` (memo per request, [`ModuleAppMemo`]), lalu None.
pub async fn module_placement(ctx: &mut Ctx, module: &str) -> FrappeResult<Option<String>> {
    if let Some(paths) = karat_http::ServerPaths::of(ctx) {
        let apps = paths.apps.clone();
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        if let Ok(app) = karat_meta::modules::module_app(&apps, &installed, module) {
            return Ok(Some(app));
        }
    }
    if let Some(hit) = ctx.ext.get::<ModuleAppMemo>().and_then(|m| m.0.get(module)) {
        return Ok(hit.clone());
    }
    let app = karat_db::sql(
        &mut ctx.db,
        "SELECT `app_name` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?
    .first()
    .and_then(|r| r.get("app_name").map(py_str))
    .filter(|s| !s.is_empty());
    match ctx.ext.get_mut::<ModuleAppMemo>() {
        Some(m) => {
            m.0.insert(module.to_owned(), app.clone());
        }
        None => {
            let mut m = ModuleAppMemo::default();
            m.0.insert(module.to_owned(), app.clone());
            ctx.ext.insert(m);
        }
    }
    Ok(app)
}

/// Dokumen Workspace untuk `Workspace(page)` (`get_cached_doc`, atau `get_doc` + `apply_customization`): None
/// bila tidak ada.
pub async fn load_workspace(
    ctx: &mut Ctx,
    name: &str,
) -> FrappeResult<Option<(Document, Option<Customization>)>> {
    let names = customized_names(ctx).await?;
    let customization = shown_customization(ctx, &names, name).await?;
    let Some(loaded) = karat_doc::get_doc(ctx, "Workspace", name, false).await? else {
        return Ok(None);
    };
    let mut doc = loaded.doc;
    if let Some(c) = &customization {
        apply_customization(&mut doc, c)?;
    }
    Ok(Some((doc, customization)))
}

/// Role child `roles` dokumen workspace.
pub fn doc_roles(doc: &Document) -> Vec<String> {
    doc.children
        .get("roles")
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r.get("role").map(py_str))
                .collect()
        })
        .unwrap_or_default()
}

/// `custom_workspace.py:apply_customization(doc, customization)`: role, properti, dan konten. Widget tambahan
/// (`_append_widgets`) belum di-port.
pub fn apply_customization(doc: &mut Document, c: &Customization) -> FrappeResult<()> {
    let roles = effective_roles(&doc_roles(doc), c);
    let rows = roles
        .into_iter()
        .map(|r| {
            let mut d = Document::new("Has Role");
            d.set("role", Value::Str(r));
            d
        })
        .collect();
    doc.children.insert("roles".into(), rows);
    match c.visibility.as_deref() {
        Some("Hidden") => doc.set("is_hidden", Value::Int(1)),
        Some("Visible") => doc.set("is_hidden", Value::Int(0)),
        _ => {}
    }
    if let Some(icon) = &c.icon {
        doc.set("icon", Value::Str(icon.clone()));
    }
    if let Some(color) = &c.indicator_color {
        doc.set("indicator_color", Value::Str(color.clone()));
    }
    if c.override_sequence {
        doc.set("sequence_id", c.sequence_id.clone());
    }
    if let Some(content) = &c.content {
        doc.set("content", Value::Str(content.clone()));
    }
    let widgets = c.widgets.as_deref().unwrap_or("{}");
    let parsed: Json = serde_json::from_str(widgets)
        .map_err(|e| FrappeError::new(ExcType::JSONDecodeError, e.to_string()))?;
    if json_truthy(Some(&parsed)) {
        // STUB S-DESK-05: widget tambahan Custom Workspace (`_append_widgets`/`new_widget`) belum di-port.
        return Err(FrappeError::not_implemented(
            "Custom Workspace widgets (_append_widgets)",
        ));
    }
    Ok(())
}

/// `desktop.py:get_workspaces()` untuk session user.
pub async fn get_workspaces(ctx: &mut Ctx, nav: &mut NavCtx) -> FrappeResult<Workspaces> {
    let has_access = nav.is_workspace_manager(ctx).await?;
    let mut args = ExecuteArgs::new()
        .set("fields", json!(WORKSPACE_FIELDS))
        .set("order_by", json!("sequence_id asc"))
        .set("limit_page_length", json!(0));
    if !has_access {
        let mut domains = vec![Json::Null];
        domains.extend(
            karat_perm::boot::active_domains(ctx)
                .await?
                .into_iter()
                .map(Json::String),
        );
        args = args.set("filters", json!({"restrict_to_domain": ["in", domains]}));
    }
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Workspace", args).await?;
    let mut all_pages: Vec<Map<String, Json>> = rows.iter().map(row_json).collect();

    let names = customized_names(ctx).await?;
    let mut resequenced = false;
    let mut customizations: Vec<Option<Customization>> = Vec::with_capacity(all_pages.len());
    for page in &mut all_pages {
        let name = json_text(page.get("name")).unwrap_or_default().to_owned();
        let c = shown_customization(ctx, &names, &name).await?;
        if let Some(c) = &c {
            resequenced |= overlay_properties(page, c);
        }
        customizations.push(c);
    }
    let mut indexed: Vec<(Map<String, Json>, Option<Customization>)> =
        all_pages.into_iter().zip(customizations).collect();
    if resequenced {
        // `sort(key=lambda page: page.get("sequence_id") or 0)` (stabil).
        indexed.sort_by(|(a, _), (b, _)| {
            let ka = a.get("sequence_id").and_then(Json::as_f64).unwrap_or(0.0);
            let kb = b.get("sequence_id").and_then(Json::as_f64).unwrap_or(0.0);
            ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let session_user = ctx.user.clone();
    let mut pages = Vec::new();
    let mut private_pages = Vec::new();
    // `Workspace(page, True)` membaca dokumen (dengan customization) hanya untuk `roles` di `is_permitted`, dan
    // hanya bila user bukan Workspace Manager. Halaman berasal dari `get_all("Workspace")` di transaksi yang sama,
    // jadi setiap halaman punya dokumen; halaman tanpa baris `Has Role` = tanpa role.
    let mut base_roles = if has_access {
        HashMap::new()
    } else {
        workspace_roles(ctx).await?
    };
    let mut memo = PermitMemo::default();
    for (mut page, customization) in indexed {
        let name = json_text(page.get("name")).unwrap_or_default().to_owned();
        let public = json_truthy(page.get("public"));
        let for_user = json_text(page.get("for_user")).map(str::to_owned);
        let module = json_text(page.get("module")).map(str::to_owned);
        let permitted = has_access || {
            let base = base_roles.remove(&name).unwrap_or_default();
            let doc_roles_eff = match &customization {
                Some(c) => effective_roles(&base, c),
                None => base,
            };
            permitted_memo(
                ctx,
                nav,
                &mut memo,
                &name,
                for_user.as_deref(),
                module.as_deref(),
                &doc_roles_eff,
            )
            .await?
        };
        let mut target: Option<bool> = None; // Some(true) = pages, Some(false) = private_pages
        if permitted {
            if public && (has_access || !json_truthy(page.get("is_hidden"))) {
                target = Some(true);
            } else if for_user.as_deref() == Some(session_user.as_str()) {
                target = Some(false);
            } else if !public && for_user.is_none() {
                target = Some(true);
            }
            page.insert("label".into(), Json::String(name.clone()));
        }
        let app = match &module {
            Some(m) => module_placement(ctx, m).await?,
            None => None,
        };
        page.insert("app".into(), app.map_or(Json::Null, Json::String));
        if page.get("link_type").and_then(Json::as_str) == Some("Report") {
            let link_to = page
                .get("link_to")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned();
            let Some(r) = karat_db::sql(
                &mut ctx.db,
                "SELECT `report_type`, `ref_doctype` FROM `tabReport` WHERE `name` = ? LIMIT 1",
                &[Value::from(link_to.as_str())],
            )
            .await?
            .into_iter()
            .next() else {
                // `report_type, ref_doctype = frappe.db.get_value(...)` atas None.
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "cannot unpack non-iterable NoneType object",
                ));
            };
            page.insert(
                "report".into(),
                json!({
                    "report_type": r.get("report_type").map_or(Json::Null, Value::to_json),
                    "ref_doctype": r.get("ref_doctype").map_or(Json::Null, Value::to_json),
                }),
            );
        }
        match target {
            Some(true) => pages.push(page),
            Some(false) => private_pages.push(page),
            None => {}
        }
    }
    pages.extend(private_pages);
    let has_create_access =
        karat_perm::has_permission(ctx, HasPerm::new("Workspace", "create").quiet()).await?;
    Ok(Workspaces {
        pages,
        has_access,
        has_create_access,
    })
}
