//! The HTML print of one document (FR-DESK-13, S14): `www/printview.py`, `printing/page/print/print.py`, and the
//! Print Settings methods.
//!
//! Served: the standard format (`templates/print_formats/standard.html`) and custom Print Formats (Jinja) from the
//! `html` field or from a file in an app module. Print Format Builder, raw printing, and PDF are answered with D-4
//! (STUB S-DESK-11).
//!
//! Print Settings are read from the DB (DEV-66). [`prepare`] runs all the guards.

mod css;
mod format_env;
mod jinja;
mod job;
mod layout;
mod ops;
pub(crate) mod page;
pub(crate) mod print_format;
mod py;
mod rewrite;
mod settings;
pub(crate) mod style;

pub(crate) use self::job::check_syntax;
pub use self::job::{RENDER_JOBS, render_failed, render_texts, render_translated};
pub(crate) use self::print_format::validate_template;

use self::job::{Body, LetterHeadJob, PrintJob, Printed, SiteData};
use self::settings::Settings;
use self::style::{FormatStyle, Style};
use crate::form::load as form_load;
use crate::rest::DocTarget;
use crate::www::env::WwwEnv;
use crate::{client_write, rest};
use karat_core::busy::Pace;
use karat_core::dateutil::ParseEnv;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value,
};
use karat_doc::controller::{self, Status};
use karat_doc::load::{self, LoadOpts};
use karat_doc::{DocState, Metas, guard, num, pyval};
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use karat_perm::fields::MaskedNames;
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

const BEFORE_PRINT: &str = "before_print";

/// `trigger_print_script`.
const TRIGGER_PRINT: &str = include_str!("trigger_print.html");

fn on(doc: &Document, field: &str) -> bool {
    doc.get(field).is_some_and(pyval::truthy)
}

fn text(doc: &Document, field: &str) -> String {
    doc.get(field)
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr)
        .unwrap_or_default()
}

/// The `get_rendered_template` and `get_print_style` arguments from the client.
struct Options {
    /// `None`: according to `with_letterhead` in Print Settings.
    no_letterhead: Option<Json>,
    letterhead: Option<String>,
    trigger_print: i64,
    /// Print Style name.
    style: Option<String>,
    /// `get_html_and_style`: with the preview page css, and a missing template only makes the HTML empty.
    preview: bool,
}

/// A document that passed all the guards and whose values are already masked.
struct Printable {
    st: DocState,
    masked: MaskedNames,
}

/// `frappe.get_lazy_doc(doctype, name)`.
async fn load_document(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<DocState> {
    let opts = LoadOpts {
        for_update: false,
        defer_virtual_stub: true,
    };
    let Some(loaded) = load::get_doc_by_opts(ctx, doctype, &Value::from(name), opts).await? else {
        return Err(load::not_found(ctx, doctype, name));
    };
    if let Some(stub) = loaded.virtual_stub {
        karat_perm::check_permission(ctx, &loaded.doc, "read").await?;
        return Err(stub);
    }
    Ok(DocState::from_loaded(loaded.doc, loaded.metas))
}

/// The `get_html_and_style` document, after `check_permission("read")`; `true` if its values come from the client's
/// dict.
async fn requested_document(ctx: &mut Ctx, args: &Args) -> FrappeResult<(DocState, bool)> {
    let (st, from_dict) = match (args.str("doc"), args.str("name")) {
        (Some(doctype), Some(name)) => (load_document(ctx, doctype, name).await?, false),
        _ => match karat_core::json::parse_json(args.get("doc").unwrap_or(&Json::Null))? {
            Json::Object(values) => (client_write::doc_from_dict(ctx, values).await?, true),
            Json::String(single) => {
                let loaded = rest::get_doc(ctx, &single, DocTarget::Single).await?;
                (DocState::from_loaded(loaded.doc, loaded.metas), true)
            }
            _ => return Err(client_write::first_arg_error()),
        },
    };
    karat_perm::check_permission(ctx, &st.doc, "read").await?;
    Ok((st, from_dict))
}

/// `resolve_print_format(name, meta, doc)`; `None` = the standard format. `shared`: a document opened with a share
/// key, for which a format without a matching role falls back to the standard format instead of an error.
async fn resolve_format(
    ctx: &mut Ctx,
    meta: &DocMeta,
    requested: Option<&str>,
    shared: Option<&Document>,
) -> FrappeResult<Option<Document>> {
    let filled = |s: Option<&str>| s.filter(|s| !s.is_empty()).map(str::to_owned);
    let requested =
        filled(requested).or_else(|| filled(ctx.form_dict.get("format").and_then(Json::as_str)));
    let default = filled(meta.get_str("default_print_format"));
    let Some(name) = requested
        .clone()
        .or(default.clone())
        .filter(|n| n != "Standard")
    else {
        return Ok(None);
    };
    let Some(format) = load::get_doc(ctx, print_format::DOCTYPE, &name, false).await? else {
        // Upstream catches the error, but its message still reaches the client.
        let _ = load::not_found(ctx, print_format::DOCTYPE, &name);
        return Ok(None);
    };
    let format = format.doc;
    if may_print_with(ctx, &format).await? {
        return Ok(Some(format));
    }
    if requested.is_none() || requested == default {
        return Ok(None);
    }
    if let Some(doc) = shared
        && share_key(ctx, doc).await? == Some(true)
    {
        return Ok(None);
    }
    let message = format!(
        "You are not allowed to print with {}",
        karat_doc::validate::bold(&text(&format, "name"))
    );
    Err(ctx.throw_with(
        MsgPrint::new(message)
            .title("Not Permitted")
            .raise(ExcType::PermissionError)
            .indicator("red"),
    ))
}

/// `can_print_with(print_format)`.
async fn may_print_with(ctx: &mut Ctx, format: &Document) -> FrappeResult<bool> {
    let wanted: Vec<String> = format
        .children
        .get("roles")
        .map(|rows| rows.iter().map(|r| text(r, "role")).collect())
        .unwrap_or_default();
    if wanted.is_empty() {
        return Ok(true);
    }
    let user = ctx.user.clone();
    let roles = karat_perm::get_roles(ctx, &user).await?;
    Ok(wanted.iter().any(|r| roles.contains(r)))
}

/// `validate_key(form_dict.key, doc)`: `None` if the key does not exist, `Some(false)` if it has expired.
async fn share_key(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Option<bool>> {
    let Some(key) = ctx
        .form_dict
        .get("key")
        .and_then(Json::as_str)
        .filter(|k| !k.is_empty())
    else {
        return Ok(None);
    };
    let params = [
        Value::from(doc.doctype.as_str()),
        doc.get("name").cloned().unwrap_or(Value::Null),
        Value::from(key),
    ];
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `expires_on` FROM `tabDocument Share Key` WHERE `reference_doctype` = ? AND `reference_docname` = ? AND `key` = ? LIMIT 1",
        &params,
    )
    .await?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let expires = row
        .get("expires_on")
        .filter(|v| !v.is_null())
        .map(pyval::cstr);
    let today = karat_doc::defaults::now_str(ctx)?;
    Ok(Some(expires.is_none_or(|e| {
        today.get(..10).is_some_and(|t| e.as_str() >= t)
    })))
}

/// `validate_print_permission(doc)`.
async fn check_permission(ctx: &mut Ctx, doc: &Document) -> FrappeResult<()> {
    for ptype in ["read", "print"] {
        if karat_perm::has_permission(ctx, HasPerm::new(&doc.doctype, ptype).doc(doc).quiet())
            .await?
        {
            return Ok(());
        }
    }
    if has_website_permission(ctx, doc).await? {
        return Ok(());
    }
    match share_key(ctx, doc).await? {
        Some(true) => Ok(()),
        Some(false) => Err(FrappeError::new(ExcType::LinkExpired, "")),
        None => Err(karat_perm::permission_failure(ctx, doc, "print").await),
    }
}

/// `frappe.has_website_permission(doc)`: in the core only User (controller) and Address (hook) have a rule.
async fn has_website_permission(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if doc.doctype == "User" {
        return Ok(text(doc, "name") == ctx.user);
    }
    let hooks = guard::hooks(ctx).await?;
    if hooks
        .dict("has_website_permission")
        .is_some_and(|d| d.contains_key(&doc.doctype))
    {
        // STUB S-DESK-11: has_website_permission hook (portal permission).
        return Err(ctx.not_implemented(format!("has_website_permission {}", doc.doctype)));
    }
    Ok(false)
}

/// A DocType controller of a Python app whose content is not known: it may have `before_print` or
/// `get_print_settings`.
fn unknown_controller(meta: &DocMeta) -> FrappeResult<bool> {
    Ok(
        matches!(controller::registry().status(meta), Status::Unported)
            && controller::core_manifest()?.get(&meta.name).is_none(),
    )
}

/// `classic_converter.py:uses_beta_renderer`.
fn uses_builder(format: &Document) -> bool {
    !on(format, "custom_format")
        && !on(format, "raw_printing")
        && !on(format, "print_designer")
        && on(format, "print_format_builder_beta")
        && (text(format, "standard") != "Yes" || on(format, "format_data"))
}

/// A Print Format that is rendered neither by `templates/print_formats/standard.html` nor by custom Jinja.
async fn check_supported(ctx: &mut Ctx, format: Option<&Document>) -> FrappeResult<()> {
    let hooks = guard::hooks(ctx).await?;
    let body = hooks
        .strs("pdf_body_html")
        .last()
        .map_or("", |s| *s)
        .to_owned();
    if body != "frappe.utils.pdf.pdf_body_html" || hooks.get("get_print_format_template").is_some()
    {
        // STUB S-DESK-10: an app that replaces the print renderer.
        return Err(ctx.not_implemented("Print Format renderer hook"));
    }
    let Some(f) = format else { return Ok(()) };
    let (custom, raw) = (on(f, "custom_format"), on(f, "raw_printing"));
    let standard = text(f, "standard") == "Yes";
    let classic = !custom
        && serde_json::from_str::<Json>(&text(f, "format_data")).is_ok_and(|v| v.is_array());
    // STUB S-DESK-11: Print Format Builder and raw printing.
    if uses_builder(f) || classic {
        return Err(ctx.not_implemented("printing a Print Format Builder format"));
    }
    if raw && (custom || standard) {
        return Err(ctx.not_implemented("raw printing"));
    }
    Ok(())
}

/// All the print guards, then `before_print`, masks, client value types, and Link titles.
async fn prepare(
    ctx: &mut Ctx,
    mut st: DocState,
    from_dict: bool,
    format: Option<&Document>,
    settings: &Settings,
) -> FrappeResult<Printable> {
    check_permission(ctx, &st.doc).await?;
    let submittable = st.meta().truthy("is_submittable");
    settings.check_docstatus(ctx, &st.doc, submittable)?;
    check_supported(ctx, format).await?;
    before_print(ctx, &mut st).await?;
    // Before any value is rendered or used to look up Link titles and the Letter Head.
    let masked = karat_perm::fields::mask_fields(ctx, &mut st.doc).await?;
    if from_dict {
        cast_client_values(ctx, &mut st, &masked).await?;
    }
    let mut titles = match st.doc.get("__link_titles").map(Value::to_json) {
        Some(Json::Object(titles)) => titles,
        _ => Map::new(),
    };
    titles.extend(form_load::link_titles(ctx, &st.doc, &st.metas).await?);
    st.doc
        .set("__link_titles", Value::Json(Json::Object(titles)));
    Ok(Printable { st, masked })
}

/// `doc.run_method("before_print", print_settings)`. In the core only `Note` has it.
async fn before_print(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let doctype = st.doc.doctype.clone();
    if doctype == "Note" {
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        st.doc.set("print_heading", name);
        st.doc.set("sub_heading", Value::from(""));
    }
    let hooks = guard::hooks(ctx).await?;
    let hooked = hooks.dict("doc_events").is_some_and(|events| {
        [doctype.as_str(), "*"].iter().any(|key| {
            events
                .get(*key)
                .is_some_and(|e| e.get(BEFORE_PRINT).is_some())
        })
    });
    if hooked || unknown_controller(st.meta())? {
        // STUB S-DESK-10: before_print of an app controller or a doc_events hook.
        return Err(ctx.not_implemented(format!("{BEFORE_PRINT} {doctype}")));
    }
    karat_doc::server_script::doc_event_gate(ctx, &doctype, BEFORE_PRINT).await?;
    let notified = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabNotification` WHERE `enabled` = 1 AND `event` = 'Method' AND `method` = ? AND `document_type` = ? LIMIT 1",
        &[Value::from(BEFORE_PRINT), Value::from(doctype.as_str())],
    )
    .await?;
    if !notified.is_empty() {
        // STUB S-DOC-08: Notification event Method.
        return Err(ctx.not_implemented(format!("Notification {BEFORE_PRINT} {doctype}")));
    }
    Ok(())
}

/// `cast_client_values(document)`; placeholders of masked fields are not changed.
async fn cast_client_values(
    ctx: &mut Ctx,
    st: &mut DocState,
    masked: &MaskedNames,
) -> FrappeResult<()> {
    let env = ParseEnv::at(ctx.clock.now_utc());
    let mut pace = Pace::default();
    let parent = st.metas.parent.clone();
    cast_row(&mut st.doc, &parent, &masked.parent, &env)?;
    let none = HashSet::new();
    for df in parent.table_fields(false) {
        let (Some(field), Some(child)) = (df.fieldname(), df.options()) else {
            continue;
        };
        let meta = st.metas.meta_of(child)?.clone();
        let masked = masked.children.get(field).unwrap_or(&none);
        for row in st.doc.children.get_mut(field).into_iter().flatten() {
            cast_row(row, &meta, masked, &env)?;
            pace.step().await;
        }
    }
    Ok(())
}

fn cast_row(
    row: &mut Document,
    meta: &DocMeta,
    masked: &HashSet<String>,
    env: &ParseEnv,
) -> FrappeResult<()> {
    for df in &meta.fields {
        let Some(field) = df.fieldname().filter(|f| !masked.contains(*f)) else {
            continue;
        };
        let Some(value) = row.get(field) else {
            continue;
        };
        if value.is_null() || pyval::as_str(value) == Some("") {
            continue;
        }
        let cast = match (df.fieldtype(), pyval::as_str(value)) {
            ("Currency" | "Float" | "Percent", _) => Ok(Value::Float(num::flt(value))),
            ("Int" | "Check", None) => Ok(Value::Int(num::cint(value))),
            (_, Some(s)) => karat_core::cast::cast(df.fieldtype(), &Value::from(s), env),
            _ => continue,
        };
        match cast {
            Ok(v) => row.set(field, v),
            Err(e) if e.exc.is_a(ExcType::ValidationError) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The Jinja source of a custom Print Format, or `None` for `templates/print_formats/standard.html`.
async fn format_source(
    ctx: &mut Ctx,
    meta: &DocMeta,
    format: Option<&Document>,
) -> FrappeResult<Option<String>> {
    let Some(f) = format.filter(|f| on(f, "custom_format") || text(f, "standard") == "Yes") else {
        return Ok(None);
    };
    let name = text(f, "name");
    if on(f, "disabled") {
        return Err(ctx.throw(
            ExcType::DoesNotExistError,
            format!("Print Format {name} is disabled"),
        ));
    }
    let module = match text(f, "module") {
        m if m.is_empty() => meta.module().unwrap_or_default().to_owned(),
        m => m,
    };
    let (path, shipped) = shipped_html(ctx, &module, &name).await?;
    if shipped.is_some() {
        return Ok(shipped);
    }
    match text(f, "html") {
        html if html.is_empty() => Err(ctx.throw(
            ExcType::TemplateNotFoundError,
            format!("No template found at path: {path}"),
        )),
        html => Ok(Some(html)),
    }
}

/// The path and content of `<module>/print_format/<name>/<name>.html`; `None` if the module was made on the site or
/// the file does not exist.
async fn shipped_html(
    ctx: &mut Ctx,
    module: &str,
    name: &str,
) -> FrappeResult<(String, Option<String>)> {
    let scrub = karat_meta::modules::scrub;
    let stem = scrub(name);
    let path = format!("{}/print_format/{stem}/{stem}.html", scrub(module));
    let custom = karat_db::sql(
        &mut ctx.db,
        "SELECT `custom` FROM `tabModule Def` WHERE `name` = ? LIMIT 1",
        &[Value::from(module)],
    )
    .await?;
    let custom = custom
        .first()
        .is_some_and(|r| r.get("custom").is_some_and(pyval::truthy));
    let source = if !custom
        && let Some(app) = karat_doc::module_def::module_app(ctx, module).await?
        && let Some(paths) = karat_http::ServerPaths::of(ctx)
    {
        // A path outside the app (the format name contains `..`) counts as missing.
        paths.apps.read_to_string(&app, &path).ok().flatten()
    } else {
        None
    };
    Ok((path, source))
}

/// `get_letter_head(doc, no_letterhead, letterhead)`.
async fn letter_head(
    ctx: &mut Ctx,
    doc: &Document,
    letterhead: Option<&str>,
) -> FrappeResult<Document> {
    let name = match letterhead.filter(|l| !l.is_empty()) {
        Some(l) => l.to_owned(),
        None => text(doc, "letter_head"),
    };
    let (filter, params) = match name.is_empty() {
        true => ("`is_default` = 1", Vec::new()),
        false => ("`name` = ?", vec![Value::from(name)]),
    };
    let sql = format!(
        "SELECT `name`, `content`, `footer`, `header_script`, `footer_script`, `custom_css` FROM `tabLetter Head` WHERE {filter} ORDER BY `creation` DESC LIMIT 1"
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
    let mut head = Document::new("Letter Head");
    head.fields = rows.into_iter().next().unwrap_or_default();
    Ok(head)
}

/// `get_rendered_template(...)`, `get_print_style(...)`, and `get_preview_page_css(...)` after [`prepare`].
async fn printed(
    ctx: &mut Ctx,
    printable: Printable,
    format: Option<&Document>,
    settings: Settings,
    options: Options,
) -> FrappeResult<Printed> {
    let Printable { st, masked } = printable;
    let DocState { doc, metas, .. } = st;
    let meta = metas.parent.clone();
    let source = match format_source(ctx, &meta, format).await {
        Err(e) if options.preview && e.exc == ExcType::TemplateNotFoundError => {
            ctx.clear_last_message();
            None
        }
        source => Some(source?),
    };
    let docs: Vec<&Document> = std::iter::once(&doc)
        .chain(doc.children.values().flatten())
        .collect();
    let site = SiteData::load(ctx, metas, &docs).await?;
    let format_css = format.map(|f| format_style(f, &settings));
    let style = Style::load(ctx, &settings, options.style.as_deref(), format_css).await?;
    let body = match source {
        None => None,
        Some(source) => {
            let no_letterhead = options
                .no_letterhead
                .unwrap_or_else(|| json!(!settings.on("with_letterhead")));
            let head = match karat_core::pystr::truthy(&no_letterhead) {
                true => Document::new("Letter Head"),
                false => letter_head(ctx, &doc, options.letterhead.as_deref()).await?,
            };
            let attr = |f: &Document, attr: &str, field: &str| {
                let value = f.get(field).cloned().unwrap_or(Value::Null);
                (attr.to_owned(), value)
            };
            let attrs = format.map_or_else(Vec::new, |f| {
                vec![
                    attr(f, "print_section_headings", "show_section_headings"),
                    attr(f, "print_line_breaks", "line_breaks"),
                    attr(f, "align_labels_right", "align_labels_right"),
                    attr(f, "absolute_value", "absolute_value"),
                ]
            });
            Some(Body {
                access: karat_perm::fields::doc_permlevel_access(ctx, &doc, &meta, "read").await?,
                doc,
                masked,
                head,
                source,
                attrs,
                no_letterhead,
                trigger_print: options.trigger_print,
            })
        }
    };
    let job = PrintJob {
        site,
        settings,
        style,
        body,
        preview: options.preview,
    };
    job::run(ctx, job).await
}

/// The Print Format fields that `get_print_style` and `get_preview_page_css` read.
fn format_style(format: &Document, settings: &Settings) -> FormatStyle {
    let generator = [
        text(format, "pdf_generator"),
        text(&settings.saved, "pdf_generator"),
    ]
    .into_iter()
    .find(|g| !g.is_empty())
    .unwrap_or_default();
    FormatStyle {
        css: text(format, "css"),
        font: text(format, "font"),
        paper_size: text(format, "paper_size"),
        html_pdf: matches!(generator.as_str(), "chrome" | "PlutoPrint"),
    }
}

/// `frappe.www.printview.get_html_and_style`.
fn get_html_and_style(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let (st, from_dict) = requested_document(ctx, &args).await?;
        let meta = st.metas.parent.clone();
        let format = resolve_format(ctx, &meta, args.str("print_format"), None).await?;
        let settings = Settings::load(ctx, args.get("settings")).await?;
        let printable = prepare(ctx, st, from_dict, format.as_ref(), &settings).await?;
        let options = Options {
            no_letterhead: args.get("no_letterhead").filter(|v| !v.is_null()).cloned(),
            letterhead: args.str("letterhead").map(str::to_owned),
            trigger_print: args.get("trigger_print").map_or(0, karat_core::pystr::cint),
            style: args.str("style").map(str::to_owned),
            preview: true,
        };
        let Printed {
            html,
            style,
            page_style,
        } = printed(ctx, printable, format.as_ref(), settings, options).await?;
        Ok(Some(
            json!({"html": html, "style": style, "page_style": page_style}),
        ))
    })
}

/// `utils/print_format.py:render_letterhead_for_print`: the letter header and footer for report prints and the
/// Letter Head preview.
fn render_letterhead_for_print(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        if !karat_perm::has_permission(ctx, HasPerm::new("Letter Head", "read").quiet()).await? {
            return Ok(Some(json!({})));
        }
        let doc = match args.get("doc") {
            Some(Json::String(s)) => karat_core::json::loads_if_json(s)?.unwrap_or_default(),
            Some(doc) => doc.clone(),
            None => Json::Null,
        };
        let doc = match doc {
            Json::Object(values) => values,
            other if !karat_core::pystr::truthy(&other) => Map::new(),
            // STUB S-DESK-10: `frappe._dict(doc)` on a list of pairs; other values are Python errors.
            _ => {
                return Err(ctx.not_implemented("render_letterhead_for_print: doc is not a dict"));
            }
        };
        let none = Document::new("Letter Head");
        let head = letter_head(ctx, &none, args.str("letterhead")).await?;
        let metas = Metas::load(ctx, "Letter Head").await?;
        let site = SiteData::load(ctx, metas, &[]).await?;
        job::run(ctx, LetterHeadJob { site, head, doc })
            .await
            .map(Some)
    })
}

/// `boot.py:load_print_css`.
pub(crate) async fn boot_css(ctx: &mut Ctx) -> FrappeResult<String> {
    let settings = Settings::load(ctx, None).await?;
    let name = match text(&settings.saved, "print_style") {
        s if s.is_empty() => "Redesign".to_owned(),
        s => s,
    };
    let style = Style::load(ctx, &settings, Some(&name), None).await?;
    let www = WwwEnv::for_ctx(ctx).await?;
    style::print_style(&settings, &style, true, |context| {
        www.render("templates/styles/standard.css", context)
            .map(|(css, _)| css)
    })
    .map_err(|e| e.into_frappe(ctx))
}

/// `frappe.www.printview.get_rendered_raw_commands`.
fn get_rendered_raw_commands(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    // STUB S-DESK-11: raw printing.
    let e = ctx.not_implemented("raw printing");
    Box::pin(async move { Err(e) })
}

/// `printing/page/print/print.py:get_print_styles`.
fn get_print_styles(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabPrint Style` WHERE `disabled` = 0 ORDER BY `creation` ASC",
            &[],
        )
        .await?;
        Ok(Some(
            rows.iter()
                .filter_map(|r| r.get("name").map(Value::to_json))
                .collect(),
        ))
    })
}

/// `printing/page/print/print.py:get_print_settings_to_show`: no core DocType has `get_print_settings`.
fn get_print_settings_to_show(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let (doctype, name) = (args.str("doctype"), args.str("docname"));
        let st = load_document(ctx, doctype.unwrap_or_default(), name.unwrap_or_default()).await?;
        karat_perm::check_permission(ctx, &st.doc, "read").await?;
        if unknown_controller(st.meta())? {
            // STUB S-DESK-10: get_print_settings controller app.
            return Err(ctx.not_implemented(format!("get_print_settings {}", st.doc.doctype)));
        }
        Ok(Some(json!([])))
    })
}

/// `print_settings.py:is_print_server_enabled`.
fn is_print_server_enabled(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let saved = Settings::load(ctx, None).await?.saved;
        Ok(Some(
            saved
                .get("enable_print_server")
                .map_or(Json::Null, Value::to_json),
        ))
    })
}

/// `print_settings.py:follow_print_settings_pdf_generator`: wkhtmltopdf formats follow Print Settings.
fn follow_print_settings_pdf_generator(ctx: &mut Ctx, _args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `doc_type` FROM `tabPrint Format` WHERE `pdf_generator` = 'wkhtmltopdf'",
            &[],
        )
        .await?;
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabPrint Format` SET `pdf_generator` = '' WHERE `pdf_generator` = 'wkhtmltopdf'",
            &[],
        )
        .await?;
        let doctypes: HashSet<String> = rows
            .iter()
            .filter_map(|r| {
                r.get("doc_type")
                    .filter(|v| pyval::truthy(v))
                    .map(pyval::cstr)
            })
            .collect();
        for doctype in doctypes {
            karat_meta::cache::clear_doctype_cache(ctx, &doctype).await?;
        }
        Ok(Some(json!(rows.len())))
    })
}

pub fn register(reg: &mut Registry) {
    const DOC: ParamType = ParamType::Union(&[Atom::Str, Atom::DictStrAny]);
    let text = |name: &'static str| Param::optional(name, ParamType::Str);
    reg.method(
        MethodSpec::new(
            "frappe.www.printview.get_html_and_style",
            get_html_and_style,
        )
        .params(&[
            Param::required("doc", DOC),
            text("name"),
            text("print_format"),
            Param::optional("no_letterhead", ParamType::Bool),
            text("letterhead"),
            Param::with_default("trigger_print", ParamType::Bool),
            text("style"),
            Param::optional("settings", DOC),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.www.printview.get_rendered_raw_commands",
            get_rendered_raw_commands,
        )
        .params(&[
            Param::required("doc", DOC),
            text("name"),
            text("print_format"),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.utils.print_format.render_letterhead_for_print",
            render_letterhead_for_print,
        )
        .params(&[text("letterhead"), Param::optional("doc", DOC)]),
    );
    reg.method(MethodSpec::new(
        "frappe.printing.page.print.print.get_print_styles",
        get_print_styles,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.printing.page.print.print.get_print_settings_to_show",
            get_print_settings_to_show,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", ParamType::Str),
        ]),
    );
    reg.method(MethodSpec::new(
        "frappe.printing.doctype.print_settings.print_settings.is_print_server_enabled",
        is_print_server_enabled,
    ));
    reg.method(
        MethodSpec::new(
            "frappe.printing.doctype.print_settings.print_settings.follow_print_settings_pdf_generator",
            follow_print_settings_pdf_generator,
        )
        .methods(&["POST"]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.printing.doctype.print_format.print_format.make_default",
            print_format::make_default,
        )
        .params(&[Param::required("name", ParamType::Str)]),
    );
}
