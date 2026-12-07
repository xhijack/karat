//! `frappe/desk/desk_page.py:getpage` (`get`) dan `core/doctype/page/page.py` (`is_permitted`, `load_assets`,
//! `as_dict`, `get_island_name`), docs/m1/misc-realtime.md §2.2, §4.2. Dipanggil `views/pageview.js:with_page`
//! sekali per profil browser (hasilnya di-cache `localStorage["_page:<nama>"]`); di slice hanya `desktop`.
//!
//! Dokumen Page, `roles`, cek role, script/style dari file page, template HTML tanpa Jinja, island page
//! `Frappe UI`, dan hook `page_js` nyata. Template Jinja page `desktop` diambil dari rekaman oracle ber-guard
//! (STUB S-MISC-02, `scripts/record-page-desktop.sh`); template Jinja page lain dijawab D-4.

use crate::boot::doc::cast_valid;
use crate::boot::query;
use karat_core::meta::value_truthy;
use karat_core::{BoxFuture, Ctx, DocMeta, ExcType, FrappeError, FrappeResult, Value};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry, ServerPaths};
use karat_meta::include::{html_to_js_template, render_include};
use karat_meta::modules::{module_app, scrub};
use serde_json::{Map, Value as Json, json};
use sha2::Digest;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Path method.
pub const METHOD: &str = "frappe.desk.desk_page.getpage";

/// Penanda template yang dirender Jinja di `Page.load_assets`.
const JINJA_MARKER: &str = "<!-- jinja -->";

/// Rekaman oracle untuk template Jinja page `desktop` (STUB S-MISC-02).
const DESKTOP_SNAPSHOT: &str = include_str!("../../data/page-desktop.json");

struct DesktopSnapshot {
    context: DesktopContext,
    templates: HashMap<String, SnapshotTemplate>,
}

/// Konteks `desk/page/desktop/desktop.py:get_context` (dan bahasa render) saat rekam.
#[derive(Debug, PartialEq, Eq)]
struct DesktopContext {
    app_logo: Option<String>,
    show_search_bar: i64,
    desktop_page: Option<String>,
    lang: String,
}

struct SnapshotTemplate {
    source_sha256: String,
    /// Keluaran `html_to_js_template(fname, render_template(template, context))`.
    js: String,
}

impl DesktopSnapshot {
    /// Format `scripts/record-page-desktop.sh`; None bila rusak (stub lalu menjawab D-4).
    fn parse(text: &str) -> Option<Self> {
        let v: Json = serde_json::from_str(text).ok()?;
        let c = v.get("context")?;
        let opt_str = |j: Option<&Json>| j.and_then(Json::as_str).map(str::to_owned);
        let context = DesktopContext {
            app_logo: opt_str(c.get("app_logo")),
            show_search_bar: c.get("show_search_bar")?.as_i64()?,
            desktop_page: opt_str(c.get("desktop_page")),
            lang: opt_str(c.get("lang"))?,
        };
        let mut templates = HashMap::new();
        for (fname, t) in v.get("templates")?.as_object()? {
            templates.insert(
                fname.clone(),
                SnapshotTemplate {
                    source_sha256: opt_str(t.get("source_sha256"))?,
                    js: opt_str(t.get("js"))?,
                },
            );
        }
        Some(Self { context, templates })
    }
}

static SNAPSHOT: LazyLock<Option<DesktopSnapshot>> =
    LazyLock::new(|| DesktopSnapshot::parse(DESKTOP_SNAPSHOT));

/// `getpage(name: str)`: `frappe.response.docs.append(get(name))`, tanpa `message`.
fn getpage<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default().to_owned();
        let doc = get(ctx, &name).await?;
        ctx.set_response("docs", Json::Array(vec![Json::Object(doc)]));
        Ok(None)
    })
}

/// `desk_page.py:get(name)`.
async fn get(ctx: &mut Ctx, name: &str) -> FrappeResult<Map<String, Json>> {
    // `frappe.get_doc("Page", name)` -> `load_from_db`: `get_value("Page", name, "*")` (collation DB: tidak peka
    // huruf besar; `self.name` menjadi nilai DB).
    let Some(row) = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabPage` WHERE `name` = ?",
        &[Value::from(name)],
    )
    .await?
    .into_iter()
    .next() else {
        if ctx.user != "Administrator" {
            // STUB S-MISC-03: `app.py:handle_exception` dibungkus `permissions.py:handle_does_not_exist_error`:
            // `DoesNotExistError(doctype="Page")` menjadi PermissionError bila user tidak punya read DocType Page
            // (`check_doctype_permission`). Butuh mesin permission (FR-PERM, M2); Administrator selalu punya.
            return Err(ctx.not_implemented(
                "getpage: Page tidak ada untuk user selain Administrator (handle_does_not_exist_error)",
            ));
        }
        return Err(ctx.throw(ExcType::DoesNotExistError, format!("Page {name} not found")));
    };
    let page = Page::from_row(row);
    if !is_permitted(ctx, &page.name).await? {
        ctx.set_response("403", json!(1));
        let title = page.str("title").filter(|t| !t.is_empty()).unwrap_or(name);
        return Err(FrappeError::new(
            ExcType::PermissionError,
            format!("No read permission for Page {title}"),
        ));
    }
    let assets = load_assets(ctx, &page).await?;
    let mut docs = as_dict(ctx, &page, &assets).await?;
    if assets.dynamic_page {
        docs.insert("_dynamic_page".into(), json!(1));
    }
    Ok(docs)
}

/// Baris `tabPage` yang sudah dimuat.
struct Page {
    name: String,
    row: karat_db::Row,
}

impl Page {
    fn from_row(row: karat_db::Row) -> Self {
        let name = match row.get("name") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        Self { name, row }
    }

    fn str(&self, field: &str) -> Option<&str> {
        match self.row.get(field) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// Hasil `Page.load_assets`: atribut yang ditambahkan ke dokumen.
#[derive(Debug, Default)]
struct Assets {
    script: String,
    style: Option<String>,
    island: Option<String>,
    dynamic_page: bool,
}

/// `Page.is_permitted`: role dari `Has Role` dengan `parent = name` (tanpa `parenttype`, upstream apa adanya)
/// ditambah `Custom Role` page; kosong = boleh, selain itu irisan dengan `frappe.get_roles()`.
async fn is_permitted(ctx: &mut Ctx, page_name: &str) -> FrappeResult<bool> {
    let mut allowed = query::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ?",
        &[Value::from(page_name)],
    )
    .await?;
    allowed.extend(custom_allowed_roles(ctx, page_name).await?);
    if allowed.is_empty() {
        return Ok(true);
    }
    let user = ctx.user.clone();
    let roles = crate::boot::user::get_roles(ctx, &user).await?;
    Ok(roles.iter().any(|r| allowed.contains(r)))
}

/// `custom_role.py:get_custom_allowed_roles("page", name)`: `get_value("Custom Role", {"page": name}, "name")`
/// (urutan default) lalu `roles` dokumen itu.
async fn custom_allowed_roles(ctx: &mut Ctx, page_name: &str) -> FrappeResult<Vec<String>> {
    let order = query::default_order(ctx, "Custom Role").await?;
    let custom = query::pluck(
        ctx,
        &format!("SELECT `name` FROM `tabCustom Role` WHERE `page` = ? ORDER BY {order} LIMIT 1"),
        &[Value::from(page_name)],
    )
    .await?;
    let Some(custom) = custom.into_iter().next() else {
        return Ok(Vec::new());
    };
    query::pluck(
        ctx,
        "SELECT `role` FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'Custom Role' \
         AND `parentfield` = 'roles' ORDER BY `idx` ASC",
        &[Value::from(custom)],
    )
    .await
}

/// `Page.load_assets`.
async fn load_assets(ctx: &mut Ctx, page: &Page) -> FrappeResult<Assets> {
    let mut assets = Assets::default();
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let Some(paths) = ServerPaths::of(ctx) else {
        return Err(FrappeError::internal("ServerPaths tidak ada di ctx"));
    };
    let apps = &paths.apps;
    let module = page.str("module").unwrap_or_default().to_owned();

    if page.str("type") == Some("Frappe UI") {
        // `get_island_name`: `island` atau `<app>.page.<name>` (`utils/island.py:page_island_name`); app tidak
        // terpasang -> None.
        assets.island = match page.str("island").filter(|s| !s.is_empty()) {
            Some(island) => Some(island.to_owned()),
            None => module_app(apps, &installed, &module)
                .ok()
                .filter(|app| installed.contains(app))
                .map(|app| format!("{app}.page.{}", page.name)),
        };
        return Ok(assets);
    }

    let page_name = scrub(&page.name);
    // `get_module_path(module)`: `local.module_app[scrub(module)]` (KeyError bila tidak ada).
    let Ok(app) = module_app(apps, &installed, &module) else {
        // STUB S-MISC-03
        return Err(
            ctx.not_implemented(format!("getpage {}: module {module} tanpa app", page.name))
        );
    };
    let dir = format!("{}/page/{page_name}", scrub(&module));

    if let Some(js) = apps
        .read_to_string(&app, &format!("{dir}/{page_name}.js"))
        .map_err(FrappeError::internal)?
    {
        assets.script = render_include(apps, &js)?;
        assets
            .script
            .push_str(&format!("\n\n//# sourceURL={page_name}.js"));
    }
    if let Some(css) = apps
        .read_to_string(&app, &format!("{dir}/{page_name}.css"))
        .map_err(FrappeError::internal)?
    {
        assets.style = Some(css);
    }

    // `for fname in os.listdir(path)`: urutan direktori apa adanya (`AppFiles::list_dir`).
    let files = apps
        .list_dir(&app, &dir)
        .map_err(FrappeError::internal)?
        .unwrap_or_default();
    for fname in files.iter().filter(|f| f.ends_with(".html")) {
        let Some(bytes) = apps
            .read(&app, &format!("{dir}/{fname}"))
            .map_err(FrappeError::internal)?
        else {
            continue;
        };
        let template = String::from_utf8_lossy(&bytes).into_owned();
        let js = if template.contains(JINJA_MARKER) {
            jinja_template(ctx, &page.name, fname, &bytes).await?
        } else {
            html_to_js_template(fname, &template)?
        };
        assets.script = js + &assets.script;
        assets.dynamic_page = true;
    }

    // `get_code_files_via_hooks("page_js", self.name)` per app terpasang, lalu `get_js(path)`.
    for app_name in installed.iter() {
        let hooks = karat_sdk::hooks::app_hooks(app_name).map_err(FrappeError::internal)?;
        let Some(map) = hooks.dict("page_js") else {
            continue;
        };
        let files: Vec<&Json> = match map.get(&page.name) {
            Some(Json::Array(items)) => items.iter().collect(),
            Some(other) => vec![other],
            None => Vec::new(),
        };
        for f in files.into_iter().filter_map(Json::as_str) {
            // `frappe.read_file(path)`: file tidak ada -> None, dilewati.
            if let Some(js) = apps
                .read_to_string(app_name, f.trim_matches('/'))
                .map_err(FrappeError::internal)?
                && !js.is_empty()
            {
                assets.script.push_str("\n\n");
                assets.script.push_str(&render_include(apps, &js)?);
            }
        }
    }
    Ok(assets)
}

/// Template ber-`<!-- jinja -->`: `get_context` page lalu `frappe.render_template`. Hanya page `desktop` yang
/// didukung, lewat rekaman oracle (STUB S-MISC-02) yang berlaku bila source template dan konteksnya sama dengan
/// saat rekam; selain itu D-4.
async fn jinja_template(
    ctx: &mut Ctx,
    page_name: &str,
    fname: &str,
    source: &[u8],
) -> FrappeResult<String> {
    // STUB S-MISC-02
    let entry = SNAPSHOT
        .as_ref()
        .filter(|_| page_name == "desktop")
        .and_then(|s| s.templates.get(fname).map(|t| (s, t)));
    let Some((snapshot, template)) = entry else {
        // STUB S-MISC-03: render Jinja page lain (`get_context` page + `frappe.render_template`).
        return Err(ctx.not_implemented(format!(
            "getpage {page_name}: template Jinja {fname} (render Jinja page belum di-port)"
        )));
    };
    if sha256_hex(source) != template.source_sha256 {
        return Err(ctx.not_implemented(format!(
            "getpage desktop: source {fname} berbeda dari rekaman (scripts/record-page-desktop.sh)"
        )));
    }
    let context = desktop_context(ctx).await?;
    if context != snapshot.context {
        return Err(ctx.not_implemented(format!(
            "getpage desktop: konteks render {context:?} berbeda dari rekaman {:?}",
            snapshot.context
        )));
    }
    // `_()` di template (`utils/translations.py:_`) memakai `translate.py:get_all_translations(lang)`, yang ikut
    // menerapkan baris `tabTranslation` untuk bahasa itu dan bahasa induknya (`get_user_translations`), juga
    // untuk `en`. Rekaman dibuat tanpa baris seperti itu (temuan review DOC-1).
    let translations = user_translation_count(ctx, &context.lang).await?;
    if translations > 0 {
        return Err(ctx.not_implemented(format!(
            "getpage desktop: {translations} baris Translation untuk bahasa {} (render Jinja dengan terjemahan \
             user belum di-port)",
            context.lang
        )));
    }
    Ok(template.js.clone())
}

/// Jumlah baris `tabTranslation` yang dibaca `get_user_translations` untuk `lang` dan bahasa induknya
/// (`translate.py:get_parent_language`: bagian sebelum `_` pertama, atau sebelum `-` pertama).
async fn user_translation_count(ctx: &mut Ctx, lang: &str) -> FrappeResult<i64> {
    let parent = ['_', '-']
        .iter()
        .find_map(|sep| lang.split_once(*sep).map(|(p, _)| p))
        .unwrap_or(lang)
        .to_owned();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(*) AS `n` FROM `tabTranslation` WHERE `language` IN (?, ?)",
        &[Value::from(lang), Value::from(parent.as_str())],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("n"))
        .and_then(Value::as_i64)
        .unwrap_or(0))
}

/// Nilai yang menentukan hasil render `desktop.html`/`desktop_icons.html` (`desktop.py:get_context`):
/// `Navbar Settings.app_logo` (kosong -> hook `app_logo_url[0]` frappe), `User.search_bar` user sesi,
/// `desktop_settings.py:get_desktop_page` (`Desktop Icons` mendefinisikan `desktop_layout`), dan bahasa (`_`).
async fn desktop_context(ctx: &mut Ctx) -> FrappeResult<DesktopContext> {
    let app_logo = query::single_value(ctx, "Navbar Settings", "app_logo").await?;
    let user = ctx.user.clone();
    let search_bar = karat_db::sql(
        &mut ctx.db,
        "SELECT `search_bar` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(user.as_str())],
    )
    .await?
    .into_iter()
    .next()
    .and_then(|r| r.get("search_bar").cloned())
    .unwrap_or(Value::Null);
    Ok(DesktopContext {
        app_logo: app_logo
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        show_search_bar: karat_core::meta::value_cint(Some(&search_bar)),
        desktop_page: Some(desktop_page(ctx).await?),
        lang: ctx.lang.clone(),
    })
}

/// `desktop_settings.py:get_desktop_page`: `Apps` atau `Desktop Icons`, default `Apps`.
async fn desktop_page(ctx: &mut Ctx) -> FrappeResult<String> {
    let meta = karat_meta::get_meta(ctx, "Desktop Settings").await?;
    if !meta.has_field("desktop_page") {
        return Ok("Apps".into());
    }
    let page = query::single_value(ctx, "Desktop Settings", "desktop_page").await?;
    Ok(match page.as_str() {
        Some(p @ ("Apps" | "Desktop Icons")) => p.to_owned(),
        _ => "Apps".to_owned(),
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `Page.as_dict()` = `Document.as_dict()` (null dipertahankan): `get_valid_dict`, `doctype`, child `roles`,
/// properti privat, lalu `script`, `style`, `content` dan `island` dari `_island`.
async fn as_dict(ctx: &mut Ctx, page: &Page, assets: &Assets) -> FrappeResult<Map<String, Json>> {
    let meta = karat_meta::get_meta(ctx, "Page").await?;
    let mut d = valid_dict(ctx, &meta, &page.row)?;
    d.insert("doctype".into(), json!("Page"));
    for (fieldname, child_doctype) in meta.table_doctypes(true) {
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC",
            karat_db::quote_ident(&karat_db::table_name(&child_doctype))
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[
                Value::from(page.name.as_str()),
                Value::from("Page"),
                Value::from(fieldname.as_str()),
            ],
        )
        .await?;
        let mut children = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut c = valid_dict(ctx, &child_meta, row)?;
            c.insert("doctype".into(), Json::String(child_doctype.clone()));
            private_properties(&mut c, row);
            children.push(Json::Object(c));
        }
        d.insert(fieldname, Json::Array(children));
    }
    private_properties(&mut d, &page.row);
    d.insert("script".into(), Json::String(assets.script.clone()));
    d.insert(
        "style".into(),
        assets.style.clone().map_or(Json::Null, Json::String),
    );
    // Kolom `content` tidak ada di `tabPage` v16: `self.get("content")` selalu None.
    d.insert("content".into(), Json::Null);
    if let Some(island) = &assets.island {
        d.insert("island".into(), Json::String(island.clone()));
    }
    Ok(d)
}

/// `get_valid_dict()` tanpa `ignore_nulls`: semua field valid dalam urutan `as_dict`, cast per fieldtype.
fn valid_dict(
    ctx: &mut Ctx,
    meta: &DocMeta,
    row: &karat_db::Row,
) -> FrappeResult<Map<String, Json>> {
    let mut d = Map::new();
    for fieldname in meta.valid_fields() {
        let mut value = row.get(&fieldname).cloned().unwrap_or(Value::Null);
        if let Some(df) = meta.get_field(&fieldname) {
            if df.truthy("is_virtual") {
                // STUB S-MISC-03: field virtual (properti kelas) belum di-port; Page dan Has Role tidak punya.
                return Err(ctx.not_implemented(format!(
                    "as_dict {} dengan field virtual {fieldname}",
                    meta.name
                )));
            }
            value = cast_valid(df.fieldtype(), df.truthy("unique"), value);
        }
        d.insert(fieldname, value.to_json());
    }
    Ok(d)
}

/// Properti privat `as_dict` yang terisi (`_user_tags`, `_liked_by`; `__islocal` dkk. tidak ada pada dokumen DB).
fn private_properties(d: &mut Map<String, Json>, row: &karat_db::Row) {
    for key in ["_user_tags", "_liked_by"] {
        if let Some(v) = row.get(key)
            && value_truthy(Some(v))
        {
            d.insert(key.to_owned(), v.to_json());
        }
    }
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist(allow_guest=True)`, `name: str`.
    reg.method(
        MethodSpec::new(METHOD, getpage)
            .params(&[Param::required("name", ParamType::Str)])
            .allow_guest(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekaman_desktop_terbaca() {
        let snap = SNAPSHOT.as_ref().expect("data/page-desktop.json valid");
        assert_eq!(snap.context.lang, "en");
        for (fname, t) in &snap.templates {
            let key = fname.trim_end_matches(".html");
            assert!(
                t.js.starts_with(&format!("frappe.templates[\"{key}\"] = '")),
                "{fname}"
            );
            assert!(t.js.ends_with("';\n"), "{fname}");
            assert_eq!(t.source_sha256.len(), 64);
        }
    }

    #[test]
    fn rekaman_cocok_dengan_source_var_apps() {
        // Uji drift: source template di var/apps (salinan source app oracle) harus sama dengan saat rekam.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/desk/page/desktop");
        if !dir.is_dir() {
            return;
        }
        let snap = SNAPSHOT.as_ref().expect("data/page-desktop.json valid");
        for (fname, t) in &snap.templates {
            let bytes = std::fs::read(dir.join(fname)).expect("template ada");
            assert_eq!(sha256_hex(&bytes), t.source_sha256, "{fname}");
        }
    }
}
