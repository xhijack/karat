//! The Print Format controller and `make_default` (`frappe/printing/doctype/print_format/print_format.py`,
//! v16.63.1).
//!
//! Only custom HTML formats and formats with the standard template. Saving a Print Format Builder layout is
//! answered with D-4 (STUB S-DESK-11), except from an app file: its content is saved without `validate_conditions`
//! and `validate_typst_renderer`, and the D-4 comes when it is printed. The preview (`generate_preview`) is not
//! built. Rename is M7.

use super::job;
use super::{load_document, on, shipped_html, text};
use karat_core::render::syntax::SyntaxError;
use karat_core::{
    BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value, json as pyjson,
};
use karat_doc::controller::{ControllerRegistry, DocController, Event};
use karat_doc::custom::property_setter::{MakePs, make_property_setter};
use karat_doc::file::attach::extract_images_from_html;
use karat_doc::validate::{bold, get_label};
use karat_doc::{DocState, lifecycle, pyval};
use karat_http::{Args, MethodResult};
use karat_meta::cache::clear_doctype_cache;
use regex::Regex;
use serde_json::{Value as Json, json};
use std::sync::{Arc, LazyLock};

pub(super) const DOCTYPE: &str = "Print Format";

/// The claimed events (Print Format manifest without `after_rename`: rename is M7).
const EVENTS: &[Event] = &[
    Event::Onload,
    Event::Validate,
    Event::BeforeSave,
    Event::OnUpdate,
    Event::OnTrash,
];

/// `STORED_RENDERERS`.
const STORED_RENDERERS: [&str; 3] = ["PlutoPrint", "Typst", "WeasyPrint"];

struct PrintFormatController;

pub fn register_controller(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PrintFormatController));
}

impl DocController for PrintFormatController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Onload => onload(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::BeforeSave => before_save(st),
                Event::OnUpdate => {
                    let old = st.doc_before_save.as_ref().map(|d| text(d, "doc_type"));
                    clear_cache(ctx, &old.unwrap_or_default()).await?;
                    clear_cache(ctx, &text(&st.doc, "doc_type")).await?;
                }
                Event::OnTrash => clear_cache(ctx, &text(&st.doc, "doc_type")).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "PrintFormatController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

async fn clear_cache(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    if !doctype.is_empty() {
        clear_doctype_cache(ctx, doctype).await?;
    }
    Ok(())
}

fn installing(ctx: &Ctx) -> bool {
    ctx.flags.in_migrate || ctx.flags.in_install.is_some()
}

async fn onload(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `template`, `field`, `name` FROM `tabPrint Format Field Template` \
         WHERE `document_type` = ? OR IFNULL(`document_type`, '') = '' ORDER BY `document_type` DESC",
        &[Value::Str(text(&st.doc, "doc_type"))],
    )
    .await?;
    let templates: Vec<Json> = rows
        .iter()
        .map(|r| {
            let get = |f: &str| r.get(f).map_or(Json::Null, Value::to_json);
            json!({ "template": get("template"), "field": get("field"), "name": get("name") })
        })
        .collect();
    let onload = json!({
        "print_templates": templates,
        "renders_from_file": renders_from_file(ctx, &st.doc).await?,
        "pdf_generator": pdf_generator(ctx, &st.doc).await?,
    });
    st.doc.set("__onload", Value::Json(onload));
    Ok(())
}

/// `classic_converter.py:renders_from_file`.
async fn renders_from_file(ctx: &mut Ctx, doc: &Document) -> FrappeResult<bool> {
    if text(doc, "standard") != "Yes" || on(doc, "custom_format") || on(doc, "raw_printing") {
        return Ok(false);
    }
    let module = match text(doc, "module") {
        m if m.is_empty() => module_of(ctx, "DocType", &text(doc, "doc_type")).await?,
        m => Value::Str(m),
    };
    if !pyval::truthy(&module) {
        return Ok(false);
    }
    let (_, source) = shipped_html(ctx, &pyval::cstr(&module), &text(doc, "name")).await?;
    Ok(source.is_some())
}

/// `utils/print_utils.py:resolve_pdf_generator(print_format)`.
async fn pdf_generator(ctx: &mut Ctx, doc: &Document) -> FrappeResult<String> {
    let own = text(doc, "pdf_generator");
    let generator = if super::uses_builder(doc) {
        match own.as_str() {
            "PlutoPrint" | "Typst" | "WeasyPrint" => own,
            _ => "chrome".to_owned(),
        }
    } else if own.is_empty() {
        let saved = super::Settings::load(ctx, None).await?.saved;
        match text(&saved, "pdf_generator") {
            g if g.is_empty() => "wkhtmltopdf".to_owned(),
            g => g,
        }
    } else {
        own
    };
    Ok(match generator.as_str() {
        "PlutoPrint" if !plutoprint_blockers(doc).is_empty() => "chrome".to_owned(),
        _ => generator,
    })
}

/// `utils/pdf_generator/pluto.py:plutoprint_blockers(print_format)`. PlutoPrint counts as installed, as on the
/// oracle; its PDF itself is M7 (S-DESK-11).
fn plutoprint_blockers(doc: &Document) -> Vec<&'static str> {
    type Pattern = LazyLock<Option<Regex>>;
    static SCRIPT: Pattern = LazyLock::new(|| Regex::new(r"(?i)<script|\son[a-z]+\s*=").ok());
    static GRID: Pattern = LazyLock::new(|| Regex::new(r"(?i)display\W+(inline-)?grid\b").ok());
    let source = ["html", "css", "format_data"]
        .map(|f| text(doc, f))
        .join("\n");
    let found = |re: &Pattern, s: &str| re.as_ref().is_some_and(|re| re.is_match(s));
    let mut blockers = Vec::new();
    if found(&SCRIPT, &without_jinja_tags(&source)) {
        blockers.push("JavaScript");
    }
    if found(&GRID, &source) {
        blockers.push("CSS grid");
    }
    blockers
}

/// `JINJA_TAG.sub("", source)`. Not a regex: an opener without a closer makes that regex read to the end again and
/// again.
fn without_jinja_tags(source: &str) -> String {
    const TAGS: [(&str, &str); 3] = [("{%", "%}"), ("{{", "}}"), ("{#", "#}")];
    let last = TAGS.map(|(_, close)| source.rfind(close));
    let (mut out, mut copied, mut at) = (String::new(), 0, 0);
    while let Some(open) = source[at..].find('{').map(|i| at + i) {
        at = open + 1;
        let tag = TAGS.iter().zip(last).find(|((tag, _), last)| {
            source[open..].starts_with(tag) && last.is_some_and(|l| l >= open + 2)
        });
        if let Some(((_, close), _)) = tag
            && let Some(len) = source[open + 2..].find(close)
        {
            out.push_str(&source[copied..open]);
            at = open + 2 + len + close.len();
            copied = at;
        }
    }
    out.push_str(&source[copied..]);
    out
}

/// `frappe.db.get_value(doctype, name, "module")`.
async fn module_of(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Value> {
    let sql = format!(
        "SELECT `module` FROM {} WHERE `name` = ? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("module").cloned())
        .unwrap_or(Value::Null))
}

fn before_save(st: &mut DocState) {
    if text(&st.doc, "print_format_for") == "Report" {
        st.doc.set("custom_format", Value::Int(1));
    }
    if on(&st.doc, "print_format_builder_beta")
        && !on(&st.doc, "custom_format")
        && !STORED_RENDERERS.contains(&text(&st.doc, "pdf_generator").as_str())
    {
        st.doc.set("pdf_generator", Value::from("chrome"));
    }
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let developer = ctx.site.config.truthy("developer_mode");
    if text(&st.doc, "standard") == "Yes" {
        if !developer && !installing(ctx) {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Standard Print Format cannot be updated",
            ));
        }
        if developer && !ctx.flags.in_import {
            // STUB S-DESK-13: `export_module_json` writes an app file.
            return Err(ctx.not_implemented("saving a standard Print Format (developer_mode)"));
        }
    }
    let layout = serde_json::from_str::<Json>(&text(&st.doc, "format_data")).unwrap_or(Json::Null);
    let builder = on(&st.doc, "print_format_builder_beta") || layout.is_object();
    if builder && !ctx.flags.in_import {
        // STUB S-DESK-11: `validate_conditions`, `validate_typst_renderer`, and other layout checks.
        return Err(ctx.not_implemented("saving a Print Format Builder format"));
    }
    if !builder && let Json::Array(fields) = layout {
        extract_images(ctx, st, fields).await?;
    }
    let for_doctype = text(&st.doc, "print_format_for") == "DocType";
    if !on(&st.doc, "module") {
        let (doctype, name) = match for_doctype {
            true => ("DocType", text(&st.doc, "doc_type")),
            false => ("Report", text(&st.doc, "report")),
        };
        let module = module_of(ctx, doctype, &name).await?;
        st.doc.set("module", module);
    }
    let html = text(&st.doc, "html");
    if text(&st.doc, "print_format_type") != "JS" && !html.is_empty() {
        let error = job::check_syntax(ctx, html.clone()).await?;
        validate_template(error, ctx.flags.in_import)?;
    }
    let (custom, raw) = (on(&st.doc, "custom_format"), on(&st.doc, "raw_printing"));
    let missing = if custom && raw && !on(&st.doc, "raw_commands") {
        Some(("Raw Commands", "are"))
    } else if custom && html.is_empty() && !raw {
        Some(("HTML", "is"))
    } else if text(&st.doc, "print_format_for") == "Report" && !on(&st.doc, "report") {
        Some(("Report", "is"))
    } else {
        None
    };
    if let Some((label, verb)) = missing {
        let message = format!("{} {verb} required", bold(label));
        return Err(ctx.throw(ExcType::MandatoryError, message));
    }
    validate_colors(ctx, st)?;
    if builder && text(&st.doc, "pdf_generator") != "PlutoPrint" {
        return Ok(());
    }
    validate_renderer(ctx, st)
}

/// `extract_images` for the classic layout (list of fields).
async fn extract_images(
    ctx: &mut Ctx,
    st: &mut DocState,
    mut fields: Vec<Json>,
) -> FrappeResult<()> {
    let (doctype, name) = (Value::from(DOCTYPE), Value::Str(text(&st.doc, "name")));
    for df in fields.iter_mut().filter_map(Json::as_object_mut) {
        let html = matches!(
            df.get("fieldtype").and_then(Json::as_str),
            Some("HTML" | "Custom HTML")
        );
        let Some(options) = df
            .get("options")
            .and_then(Json::as_str)
            .filter(|o| html && !o.is_empty())
        else {
            continue;
        };
        if let Some(new) = extract_images_from_html(ctx, options, (&doctype, &name), false).await? {
            df.insert("options".into(), Json::String(new));
        }
    }
    let data = pyjson::py_json_dumps(&Json::Array(fields));
    st.doc.set("format_data", Value::Str(data));
    Ok(())
}

/// `utils/jinja.py:validate_template(html)`. `restrict_globals` only selects the contents of `jenv.globals`, which
/// are not read when the template is parsed. `error`: its syntax error. `importing`: an app file; what Jinja2 might
/// accept is saved as it is and the D-4 comes when it is printed (K-M6-96), so that an app install does not stop
/// after part of its content has been saved (ADR 0003).
pub(crate) fn validate_template(error: Option<SyntaxError>, importing: bool) -> FrappeResult<()> {
    let Some(SyntaxError {
        line,
        message,
        is_certain,
    }) = error
    else {
        return Ok(());
    };
    if is_certain {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("Syntax error in template as line {line}: {message}"),
        ));
    }
    if importing {
        return Ok(());
    }
    // STUB S-DESK-10: syntax that Jinja2 might accept.
    Err(FrappeError::not_implemented(format!(
        "Jinja Print Format syntax, line {line}: {message}"
    )))
}

fn validate_colors(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    for field in ["label_color", "value_color"] {
        let value = text(&st.doc, field);
        let hex = value.strip_prefix('#').is_some_and(|digits| {
            digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())
        });
        if !value.is_empty() && !hex {
            let label = bold(&get_label(st.meta(), field));
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!("{label} must be a hex color code like #1a5fb4"),
            ));
        }
    }
    Ok(())
}

/// `validate_weasyprint_choice` to `validate_plutoprint_renderer`; the first two only for formats outside Print
/// Format Builder.
fn validate_renderer(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let blocker = match on(&st.doc, "custom_format") {
        true => "Custom HTML format",
        false => "Not made in the Print Format Editor",
    };
    let new = st.is_new();
    let (message, title) = match text(&st.doc, "pdf_generator").as_str() {
        "WeasyPrint" if installing(ctx) => return Ok(()),
        "WeasyPrint" if new => (
            "WeasyPrint is deprecated and cannot be selected for a new format. Use Chrome instead."
                .to_owned(),
            "Renderer unavailable",
        ),
        "WeasyPrint" => {
            let unchanged = st.doc_before_save.as_ref().is_some_and(|before| {
                text(before, "pdf_generator") == "WeasyPrint"
                    && text(before, "format_data") == text(&st.doc, "format_data")
            });
            if unchanged {
                return Ok(());
            }
            (
                format!(
                    "WeasyPrint cannot render this format: {blocker}. Switch the PDF Renderer to Chrome."
                ),
                "WeasyPrint renderer unavailable",
            )
        }
        "Typst" => (
            format!("This format cannot use the Typst renderer: {blocker}"),
            "Typst renderer unavailable",
        ),
        "PlutoPrint" => {
            let blockers = plutoprint_blockers(&st.doc);
            if blockers.is_empty() {
                return Ok(());
            }
            let blocker = blockers.join(", ");
            if new {
                st.doc.set("pdf_generator", Value::from("chrome"));
                let message = format!("PDF Generator set to Chromium: {blocker}");
                return ctx.msgprint(MsgPrint::new(message).alert());
            }
            (
                format!("This format cannot use the PlutoPrint renderer: {blocker}"),
                "PlutoPrint renderer unavailable",
            )
        }
        _ => return Ok(()),
    };
    Err(ctx.throw_with(
        MsgPrint::new(message)
            .title(title)
            .raise(ExcType::ValidationError)
            .indicator("red"),
    ))
}

/// `print_format.py:make_default`.
pub(super) fn make_default(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let name = args.str("name").unwrap_or_default().to_owned();
        let format = load_document(ctx, DOCTYPE, &name).await?;
        karat_perm::check_permission(ctx, &format.doc, "write").await?;
        let doctype = text(&format.doc, "doc_type");
        let mut target = load_document(ctx, "DocType", &doctype).await?;
        if on(&target.doc, "custom") {
            target
                .doc
                .set("default_print_format", Value::from(name.as_str()));
            lifecycle::save(ctx, &mut target).await?;
        } else {
            let mut args =
                MakePs::new(&doctype, "default_print_format", Value::from(name.as_str()));
            args.doctype_or_field = Some("DocType".to_owned());
            make_property_setter(ctx, args).await?;
        }
        ctx.msgprint(MsgPrint::new(format!(
            "{} is now default print format for {} doctype",
            bold(&name),
            bold(&doctype)
        )))?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::render::syntax::syntax_error;

    #[test]
    fn blockers_for_plutoprint() {
        let blockers = |html: &str| {
            let mut doc = Document::new(DOCTYPE);
            doc.set("html", Value::from(html));
            plutoprint_blockers(&doc)
        };
        let none: [&str; 0] = [];
        assert_eq!(blockers("<p>{{ a }}</p>"), none);
        assert_eq!(blockers("{% if a %} onload=x {% endif %}"), ["JavaScript"]);
        assert_eq!(
            blockers("{{ '<script' }}{# <script #}{% set x onx= %}"),
            none
        );
        assert_eq!(blockers("{{ <SCRIPT>"), ["JavaScript"]);
        assert_eq!(
            blockers("<p style='display: inline-grid' onclick = 'x'>"),
            ["JavaScript", "CSS grid"]
        );
        assert_eq!(without_jinja_tags("a{%}b%}c{{{d}}}e{#f"), "ac}e{#f");
    }

    /// App fixture: only an error that is also an error in Jinja2 stops the save.
    #[test]
    fn syntax_from_app_files() {
        let exc = |html, importing| {
            let checked = validate_template(syntax_error(html), importing);
            checked.map_err(|e| e.exc).err()
        };
        for importing in [false, true] {
            assert_eq!(exc("{{ a }}", importing), None);
            let rejected = exc("{% if a %}", importing);
            assert_eq!(rejected, Some(ExcType::ValidationError));
        }
        let unsupported = Some(ExcType::NotImplementedError);
        // Valid in Jinja2: a comment and `raw` that are not closed at the end of the template, and whitespace outside
        // ASCII.
        for source in [
            "a{#",
            "a{% raw %}",
            "{% if a == 'x'\u{a0}%}{% endif %}",
            "{{ 'a' '\\777' }}",
        ] {
            assert_eq!(exc(source, false), unsupported, "{source}");
            assert_eq!(exc(source, true), None, "{source}");
        }
        assert_eq!(exc("{{ a[1, 2] }}", false), unsupported);
        assert_eq!(exc("{{ a[1, 2] }}", true), None);
    }
}
