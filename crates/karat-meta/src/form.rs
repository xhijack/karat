//! `FormMeta` (`frappe/desk/form/meta.py`): meta untuk Desk plus aset form (`__js`, `__custom_js`,
//! `__dashboard`, ...), keluaran `getdoctype` dan `boot.docs`.
//!
//! `FormMeta.__init__` menyalin `__dict__` meta lalu `load_assets()` menambah atribut aset dalam urutan set.
//! Urutan itu ikut menentukan urutan key JSON (`_serialize` lalu `ASSET_KEYS`), jadi [`FormMeta`] menyimpan aset
//! dalam urutan sisip.

use crate::dashboard;
use crate::error::MetaError;
use crate::include::{get_html_format, render_include, scrub_html_template};
use crate::modules::{DoctypeDir, scrub};
use indexmap::IndexMap;
use karat_core::{AppFiles, Ctx, DocMeta, Value};
use sea_query::{Alias, Expr, ExprTrait, Order, Query};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// `desk/form/meta.py:ASSET_KEYS`.
pub const ASSET_KEYS: [&str; 15] = [
    "__js",
    "__css",
    "__list_js",
    "__kanban_js",
    "__calendar_js",
    "__print_formats",
    "__workflow_docs",
    "__form_grid_templates",
    "__listview_template",
    "__tree_js",
    "__dashboard",
    "__kanban_column_fields",
    "__templates",
    "__custom_js",
    "__custom_list_js",
];

/// Nilai atribut aset `FormMeta`.
#[derive(Debug, Clone, PartialEq)]
pub enum Asset {
    Str(String),
    /// Atribut di-set `None` (mis. `__templates` tanpa file HTML).
    Null,
    Bool(bool),
    /// dict atau list bukan `Document` (`__dashboard`, `__print_formats`, ...): dilewati `_serialize`, dikirim
    /// lewat loop `ASSET_KEYS`.
    Json(Json),
}

impl Asset {
    fn to_json(&self) -> Json {
        match self {
            Asset::Str(s) => Json::String(s.clone()),
            Asset::Null => Json::Null,
            Asset::Bool(b) => Json::Bool(*b),
            Asset::Json(j) => j.clone(),
        }
    }
}

/// Aset form dalam urutan set (dibagi antara entri L1 dan [`FormMeta`] yang dikembalikan, B5).
pub(crate) type Assets = Arc<IndexMap<&'static str, Asset>>;

/// Meta form satu DocType.
#[derive(Debug, Clone, PartialEq)]
pub struct FormMeta {
    pub meta: Arc<DocMeta>,
    /// Atribut aset dalam urutan set, diakhiri `__assets_loaded`. Di-`Arc` supaya entri L1 dan setiap
    /// [`FormMeta`] yang dikembalikan cache memakai satu salinan (B5, `crate::cache`).
    assets: Assets,
}

impl FormMeta {
    /// Form meta dari meta dan aset yang sudah jadi (uji).
    pub fn from_parts(meta: Arc<DocMeta>, assets: IndexMap<&'static str, Asset>) -> Self {
        Self {
            meta,
            assets: Arc::new(assets),
        }
    }

    /// Form meta dari meta dan aset bersama (entri L1, B5).
    pub(crate) fn from_shared(meta: Arc<DocMeta>, assets: Assets) -> Self {
        Self { meta, assets }
    }

    /// Aset bersama (entri L1, B5).
    pub(crate) fn shared_assets(&self) -> &Assets {
        &self.assets
    }

    pub fn asset(&self, key: &str) -> Option<&Asset> {
        self.assets.get(key)
    }

    /// `FormMeta.as_dict(no_nulls, parenttype)` dengan `masked_fields` yang sudah dihitung
    /// ([`masked_fields`]).
    pub fn to_json(&self, no_nulls: bool, masked_fields: &[String]) -> Map<String, Json> {
        let mut out = self.meta.serialize_attrs(no_nulls);
        for (k, a) in self.assets.iter() {
            match a {
                Asset::Str(s) => {
                    out.insert((*k).to_owned(), Json::String(s.clone()));
                }
                Asset::Bool(b) => {
                    out.insert((*k).to_owned(), Json::Bool(*b));
                }
                Asset::Null if !no_nulls => {
                    out.insert((*k).to_owned(), Json::Null);
                }
                Asset::Null | Asset::Json(_) => {}
            }
        }
        DocMeta::finish_serialize(&mut out);
        for k in ASSET_KEYS {
            out.insert(
                k.to_owned(),
                self.assets.get(k).map_or(Json::Null, Asset::to_json),
            );
        }
        out.insert(
            "masked_fields".into(),
            Json::Array(masked_fields.iter().cloned().map(Json::String).collect()),
        );
        out
    }
}

/// Konteks baca file source app untuk satu `FormMeta`.
struct Sources {
    apps: AppFiles,
    installed: Arc<Vec<String>>,
}

/// `FormMeta(doctype)`: `load_assets()` di atas meta yang sudah dimuat.
pub async fn build(ctx: &mut Ctx, mut meta: DocMeta) -> Result<FormMeta, MetaError> {
    let mut assets: IndexMap<&'static str, Asset> = IndexMap::new();
    if !meta.istable() {
        let src = Sources {
            apps: app_files(ctx)?,
            installed: karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?,
        };
        // Direktori modul DocType; DocType custom tidak punya.
        let dir = if meta.custom() {
            None
        } else {
            Some(DoctypeDir::resolve(
                &src.apps,
                &src.installed,
                meta.module().unwrap_or("None"),
                &meta.name,
            )?)
        };
        if let Some(dir) = &dir {
            add_code(ctx, &src, &meta, dir, &mut assets)?;
        }
        add_custom_script(ctx, &meta, &mut assets).await?;
        load_print_formats(ctx, &meta, &mut assets).await?;
        load_workflows(ctx, &meta, &mut assets).await?;
        if let Some(dir) = &dir {
            load_templates(&src, &meta, dir, &mut assets)?;
        }
        load_dashboard(ctx, &src, &mut meta, dir.as_ref(), &mut assets).await?;
        load_kanban_column_fields(ctx, &meta, &mut assets).await?;
    }
    assets.insert("__assets_loaded", Asset::Bool(true));
    Ok(FormMeta::from_parts(Arc::new(meta), assets))
}

/// AppFiles proses (`KARAT_APPS`) dari pipeline.
fn app_files(ctx: &Ctx) -> Result<AppFiles, MetaError> {
    karat_http::ServerPaths::of(ctx)
        .map(|p| p.apps.clone())
        .ok_or_else(|| MetaError::Unsupported("FormMeta di luar pipeline request".into()))
}

/// `FormMeta.add_code()`.
fn add_code(
    ctx: &Ctx,
    src: &Sources,
    meta: &DocMeta,
    dir: &DoctypeDir,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let name = meta.name.as_str();
    let country = ctx
        .system_settings
        .get_str("country")
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    let file = |suffix: &str| dir.file(&format!("{name}{suffix}"));

    add_file_code(src, meta, &dir.app, &file(".js"), "__js", assets)?;
    if let Some(c) = &country {
        add_file_code(
            src,
            meta,
            &dir.app,
            &dir.file(&format!("regional/{c}.js")),
            "__js",
            assets,
        )?;
    }
    add_file_code(src, meta, &dir.app, &file(".css"), "__css", assets)?;
    add_file_code(src, meta, &dir.app, &file("_list.js"), "__list_js", assets)?;
    if let Some(c) = &country {
        add_file_code(
            src,
            meta,
            &dir.app,
            &dir.file(&format!("regional/{c}_list.js")),
            "__list_js",
            assets,
        )?;
    }
    add_file_code(
        src,
        meta,
        &dir.app,
        &file("_kanban.js"),
        "__kanban_js",
        assets,
    )?;
    add_file_code(
        src,
        meta,
        &dir.app,
        &file("_calendar.js"),
        "__calendar_js",
        assets,
    )?;
    add_file_code(src, meta, &dir.app, &file("_tree.js"), "__tree_js", assets)?;

    let listview = file("_list.html");
    if src.apps.exists(&dir.app, &listview)
        && let Some(html) = get_html_format(&src.apps, &dir.app, &listview, &src.installed)?
    {
        assets.insert("__listview_template", Asset::Str(html));
    }

    for (hook, key) in [
        ("doctype_js", "__js"),
        ("doctype_list_js", "__list_js"),
        ("doctype_kanban_js", "__kanban_js"),
        ("doctype_tree_js", "__tree_js"),
        ("doctype_calendar_js", "__calendar_js"),
    ] {
        for (app, rel) in code_files_via_hooks(&src.installed, hook, name)? {
            add_file_code(src, meta, &app, &rel, key, assets)?;
        }
    }

    add_html_templates(src, dir, assets)
}

/// `get_code_files_via_hooks(hook, name)`: (app, path relatif paket app) per app terpasang.
fn code_files_via_hooks(
    installed: &[String],
    hook: &str,
    doctype: &str,
) -> Result<Vec<(String, String)>, MetaError> {
    let mut out = Vec::new();
    for app in installed {
        let hooks = karat_sdk::hooks::app_hooks(app)
            .map_err(|e| MetaError::Hooks(karat_sdk::hooks::SiteHooksError::Hooks(e)))?;
        let Some(map) = hooks.dict(hook) else {
            continue;
        };
        let files: Vec<&Json> = match map.get(doctype) {
            Some(Json::Array(items)) => items.iter().collect(),
            Some(other) => vec![other],
            None => Vec::new(),
        };
        for f in files {
            if let Some(f) = f.as_str() {
                out.push((app.clone(), f.trim_matches('/').to_owned()));
            }
        }
    }
    Ok(out)
}

/// `FormMeta._add_code(path, fieldname)`.
fn add_file_code(
    src: &Sources,
    meta: &DocMeta,
    app: &str,
    rel: &str,
    key: &'static str,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    // `get_js(path)`: `read_file` (None bila tidak ada), lalu `render_include` bila tidak kosong.
    let Some(js) = src.apps.read_to_string(app, rel)? else {
        return Ok(());
    };
    if js.is_empty() {
        return Ok(());
    }
    let js = render_include(&src.apps, &js)?;
    if js.is_empty() {
        return Ok(());
    }
    let comment = format!("\n\n/* Adding {} */\n\n", DoctypeDir::bench_path(app, rel));
    let source_url = format!("\n\n//# sourceURL={}{}", scrub(&meta.name), key);
    let prev = match assets.get(key) {
        Some(Asset::Str(s)) => s.clone(),
        _ => String::new(),
    };
    assets.insert(key, Asset::Str(format!("{prev}{comment}{js}{source_url}")));
    Ok(())
}

/// `FormMeta.add_html_templates(path)`: semua `*.html` di direktori DocType (urutan `os.listdir`).
fn add_html_templates(
    src: &Sources,
    dir: &DoctypeDir,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let Some(entries) = src.apps.list_dir(&dir.app, &dir.dir)? else {
        return Err(MetaError::Py {
            exc: karat_core::ExcType::FileNotFoundError,
            message: format!(
                "[Errno 2] No such file or directory: '{}'",
                DoctypeDir::bench_path(&dir.app, &dir.dir)
            ),
        });
    };
    let mut templates = Map::new();
    for fname in entries.iter().filter(|f| f.ends_with(".html")) {
        let text = src
            .apps
            .read_to_string(&dir.app, &format!("{}/{fname}", dir.dir))?
            .unwrap_or_default();
        let key = fname.split_once('.').map_or(fname.as_str(), |(k, _)| k);
        templates.insert(key.to_owned(), Json::String(scrub_html_template(&text)?));
    }
    // `self.set("__templates", templates or None)`
    let value = if templates.is_empty() {
        Asset::Null
    } else {
        Asset::Json(Json::Object(templates))
    };
    assets.insert("__templates", value);
    Ok(())
}

/// `FormMeta.add_custom_script()`: Client Script aktif, `__custom_js`/`__custom_list_js` selalu string.
async fn add_custom_script(
    ctx: &mut Ctx,
    meta: &DocMeta,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name`, `script`, `view` FROM `tabClient Script` WHERE `dt` = ? AND `enabled` = 1 \
         ORDER BY `creation` ASC",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    let mut list_script = String::new();
    let mut form_script = String::new();
    for r in rows {
        let text = |k: &str| match r.get(k) {
            Some(Value::Str(s)) => s.as_str(),
            _ => "",
        };
        let script = text("script");
        if script.is_empty() {
            continue;
        }
        let block = format!("\n// {}\n{script}\n\n", text("name"));
        match text("view") {
            "List" => list_script.push_str(&block),
            "Form" => form_script.push_str(&block),
            _ => {}
        }
    }
    let file = scrub(&meta.name);
    form_script.push_str(&format!("\n\n//# sourceURL={file}__custom_js"));
    list_script.push_str(&format!("\n\n//# sourceURL={file}__custom_list_js"));
    assets.insert("__custom_js", Asset::Str(form_script));
    assets.insert("__custom_list_js", Asset::Str(list_script));
    Ok(())
}

/// `FormMeta.load_print_formats()`: dict mentah (null tetap ada), `doctype: ":Print Format"`, `__roles`.
async fn load_print_formats(
    ctx: &mut Ctx,
    meta: &DocMeta,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select * FROM `tabPrint Format` WHERE doc_type=? AND docstatus<2 and disabled=0",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    let names: Vec<String> = rows
        .iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    let roles = if names.is_empty() {
        Vec::new()
    } else {
        let stmt = Query::select()
            .columns(["parent", "role"])
            .from(Alias::new("tabHas Role"))
            .and_where(Expr::col("parenttype").eq("Print Format"))
            .and_where(Expr::col("parent").is_in(names.iter().map(String::as_str)))
            .order_by("creation", Order::Desc)
            .to_owned();
        karat_db::qb::select(&mut ctx.db, &stmt).await?
    };
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let pf_name = r.get("name").cloned();
        let mut obj = Map::new();
        for (k, v) in &r {
            obj.insert(k.clone(), v.to_json());
        }
        obj.insert("doctype".into(), Json::String(":Print Format".into()));
        let pf_roles: Vec<Json> = roles
            .iter()
            .filter(|role| role.get("parent") == pf_name.as_ref())
            .map(|role| role.get("role").map_or(Json::Null, Value::to_json))
            .collect();
        obj.insert("__roles".into(), Json::Array(pf_roles));
        out.push(Json::Object(obj));
    }
    assets.insert("__print_formats", Asset::Json(Json::Array(out)));
    Ok(())
}

/// `FormMeta.load_workflows()`. Workflow aktif belum didukung (STUB S-META-05).
async fn load_workflows(
    ctx: &mut Ctx,
    meta: &DocMeta,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    // `get_workflow_name`: `frappe.db.get_value("Workflow", {"document_type": dt, "is_active": 1}, "name")`.
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabWorkflow` WHERE `document_type` = ? AND `is_active` = 1 \
         ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(meta.name.as_str())],
    )
    .await?;
    if rows
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(|v| karat_core::meta::value_truthy(Some(v)))
    {
        // STUB S-META-05
        return Err(MetaError::Unsupported(format!(
            "Workflow aktif untuk {} (__workflow_docs)",
            meta.name
        )));
    }
    assets.insert("__workflow_docs", Asset::Json(Json::Array(Vec::new())));
    Ok(())
}

/// `form_grid_templates` modul Python DocType yang sudah di-port (STUB S-META-07).
fn form_grid_templates(
    app: &str,
    doctype: &str,
) -> Option<&'static [(&'static str, &'static str)]> {
    match (app, doctype) {
        // frappe/core/doctype/doctype/doctype.py: form_grid_templates
        ("frappe", "DocType") => Some(&[("fields", "templates/form_grid/fields.html")]),
        _ => None,
    }
}

/// `FormMeta.load_templates()` (hanya DocType non-custom).
fn load_templates(
    src: &Sources,
    meta: &DocMeta,
    dir: &DoctypeDir,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    // `load_doctype_module(self.name)`: modul Python DocType wajib ada (ImportError bila tidak).
    let py = dir.file(&format!("{}.py", meta.name));
    let Some(source) = src.apps.read_to_string(&dir.app, &py)? else {
        return Err(MetaError::ModuleImport {
            doctype: meta.name.clone(),
            module: format!(
                "{}.{}",
                dir.app,
                py.trim_end_matches(".py").replace('/', ".")
            ),
        });
    };
    match form_grid_templates(&dir.app, &meta.name) {
        Some(templates) => {
            let mut out = Map::new();
            for (key, path) in templates {
                let html = get_html_format(&src.apps, &dir.app, path, &src.installed)?;
                out.insert((*key).to_owned(), html.map_or(Json::Null, Json::String));
            }
            assets.insert("__form_grid_templates", Asset::Json(Json::Object(out)));
        }
        None if source.contains("form_grid_templates") => {
            // STUB S-META-07
            return Err(MetaError::Unsupported(format!(
                "form_grid_templates {} belum di-port",
                meta.name
            )));
        }
        None => {}
    }
    Ok(())
}

/// `FormMeta.load_dashboard()`.
async fn load_dashboard(
    ctx: &mut Ctx,
    src: &Sources,
    meta: &mut DocMeta,
    dir: Option<&DoctypeDir>,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let module_file_exists = dir.is_some_and(|d| {
        src.apps
            .exists(&d.app, &d.file(&format!("{}_dashboard.py", meta.name)))
    });
    let data =
        dashboard::get_dashboard_data(meta, dir.map(|d| d.app.as_str()), module_file_exists)?;
    if !meta.custom() {
        let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
        let has_override = hooks
            .dict("override_doctype_dashboards")
            .and_then(|m| m.get(&meta.name))
            .is_some_and(karat_core::pystr::truthy);
        if has_override {
            // STUB S-META-06
            return Err(MetaError::Unsupported(format!(
                "hook override_doctype_dashboards untuk {}",
                meta.name
            )));
        }
    }
    assets.insert("__dashboard", Asset::Json(Json::Object(data)));
    Ok(())
}

/// `FormMeta.load_kanban_column_fields()`: `frappe.get_list("Kanban Board", fields=["field_name"],
/// filters={"reference_doctype": name})` dengan permission session user (hook `permission_query_conditions` Kanban
/// Board) lewat `PermBridge`; `frappe.PermissionError` (`Ok(None)`) membuat key tidak di-set. Form meta di-cache per
/// proses (DEV-22), jadi nilainya mengikuti user pertama yang membangun cache, seperti `client_cache` upstream.
async fn load_kanban_column_fields(
    ctx: &mut Ctx,
    meta: &DocMeta,
    assets: &mut IndexMap<&'static str, Asset>,
) -> Result<(), MetaError> {
    let filters = Json::Object(
        [(
            "reference_doctype".to_owned(),
            Json::String(meta.name.clone()),
        )]
        .into_iter()
        .collect(),
    );
    let Some(rows) =
        karat_http::bridge::list_values(ctx, "Kanban Board", &["field_name"], &filters).await?
    else {
        return Ok(());
    };
    // `list(set(fields))`: urutan set Python tidak deterministik; Karat memakai urutan kemunculan pertama.
    let mut fields: Vec<Json> = Vec::new();
    for r in rows {
        let v = r.get("field_name").map_or(Json::Null, Value::to_json);
        if !fields.contains(&v) {
            fields.push(v);
        }
    }
    assets.insert("__kanban_column_fields", Asset::Json(Json::Array(fields)));
    Ok(())
}
