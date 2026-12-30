//! The pages `/printview` (`www/printview.py:get_context`) and `/<DocType>/<name>`
//! (`website/page_renderers/print_page.py`).

use super::settings::Settings;
use super::{Options, load_document, prepare, printed, resolve_format, text};
use crate::query_report::access_log::make_access_log;
use crate::www::env::is_rtl_lang;
use karat_core::html::strip_html;
use karat_core::json::{as_json_compact, py_json_dumps};
use karat_core::pystr;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_doc::file::store::get_safe_file_name;
use karat_doc::pyval;
use karat_doc::validators::escape_html;
use karat_http::Args;
use serde_json::{Map, Value as Json, json};

/// `get_context(context)`: the values added to the page context.
pub(crate) async fn get_context(ctx: &mut Ctx, c: &mut Map<String, Json>) -> FrappeResult<()> {
    let form = |ctx: &Ctx, key: &str| {
        ctx.form_dict
            .get(key)
            .filter(|v| pystr::truthy(v))
            .map(py::str_of)
    };
    let mut set = |values: Json| {
        if let Json::Object(values) = values {
            c.extend(values);
        }
    };
    if form(ctx, "doc").is_some() {
        return Err(FrappeError::new(
            ExcType::AttributeError,
            "'str' object has no attribute 'get'",
        ));
    }
    let (Some(doctype), Some(name)) = (form(ctx, "doctype"), form(ctx, "name")) else {
        // `form_dict` is not a `dict` for `json.dumps`, so what gets printed is `str(form_dict)`.
        let args = py::str_of(&Json::Object(ctx.form_dict.clone()));
        let args = escape_html(&py_json_dumps(&Json::String(args)));
        set(json!({
            "print_style": "", "comment": "", "title": "Error", "lang": "en", "layout_direction": "ltr",
            "doctype": "", "name": "", "key": "",
            // The name `style` belongs to `get_safe_globals`.
            "style": {"border_color": "#d1d8dd"},
            "body": format!("\n<h1>Error</h1>\n<p>Parameters doctype and name required</p>\n<pre>{args}</pre>\n"),
        }));
        return Ok(());
    };
    let found = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
        &[Value::from(doctype.as_str())],
    )
    .await?;
    if found
        .first()
        .and_then(|r| r.get("name"))
        .map(pyval::cstr)
        .as_deref()
        != Some(&doctype)
    {
        return Err(FrappeError::new(ExcType::DoesNotExistError, "").with_doctype("DocType"));
    }
    let st = load_document(ctx, &doctype, &name).await?;
    let client = ctx.form_dict.get("settings").cloned();
    let settings = Settings::load(ctx, client.as_ref()).await?;
    let meta = st.metas.parent.clone();
    let format = resolve_format(ctx, &meta, None, Some(&st.doc)).await?;
    let printable = prepare(ctx, st, false, format.as_ref(), &settings).await?;

    // From the document that is already masked.
    let doc = &printable.st.doc;
    let title = match text(doc, &meta.title_field()) {
        t if t.is_empty() => text(doc, "name"),
        t => t,
    };
    let filename = get_safe_file_name(&text(doc, "name"));
    let format_name = format
        .as_ref()
        .map_or_else(|| "Standard".to_owned(), |f| text(f, "name"));
    let generator = match (ctx.form_dict.get("pdf_generator"), &format) {
        (Some(v), _) => v.clone(),
        (None, Some(f)) => f.get("pdf_generator").map_or(Json::Null, Value::to_json),
        (None, None) => json!("wkhtmltopdf"),
    };
    let raw = |key: &str| ctx.form_dict.get(key).cloned().unwrap_or(Json::Null);
    let letterhead = form(ctx, "letterhead");
    let client = client
        .map(|v| karat_core::json::parse_json(&v))
        .transpose()?;
    set(json!({
        "standalone": false,
        "comment": ctx.user,
        "title": strip_html(&title),
        "print_filename": filename,
        "lang": ctx.lang,
        "layout_direction": if is_rtl_lang(&ctx.lang) { "rtl" } else { "ltr" },
        "doctype": doctype,
        "name": name,
        "key": raw("key"),
        "print_format": format_name,
        "letterhead": letterhead,
        "no_letterhead": raw("no_letterhead"),
        "pdf_generator": generator,
        "style": raw("style"),
        "settings": client.filter(pystr::truthy).map(|s| as_json_line(&s)),
    }));
    let options = Options {
        // `cint(no_letterhead)` for text.
        no_letterhead: ctx
            .form_dict
            .get("no_letterhead")
            .filter(|v| !v.is_null())
            .map(|v| json!(pystr::cint(v))),
        letterhead,
        trigger_print: ctx.form_dict.get("trigger_print").map_or(0, pystr::cint),
        style: form(ctx, "style"),
        preview: false,
    };
    let page = printed(ctx, printable, format.as_ref(), settings, options).await?;
    let log = json!({
        "doctype": doctype,
        "document": name,
        "file_type": "PDF",
        "method": "Print",
        "page": format!("Print Format: {format_name}"),
    });
    if let Json::Object(log) = log {
        make_access_log(ctx, Args(log)).await?;
    }
    set(json!({"body": page.html, "print_style": page.style}));
    Ok(())
}

/// `frappe.as_json(v, indent=None)`: sorted keys, separators `,` and `: `.
fn as_json_line(v: &Json) -> String {
    match v {
        Json::Object(map) => {
            let mut items: Vec<_> = map.iter().collect();
            items.sort_by(|a, b| a.0.cmp(b.0));
            let items: Vec<String> = items
                .into_iter()
                .map(|(k, v)| format!("{}: {}", py_json_dumps(&json!(k)), as_json_line(v)))
                .collect();
            format!("{{{}}}", items.join(","))
        }
        Json::Array(items) => {
            format!(
                "[{}]",
                items.iter().map(as_json_line).collect::<Vec<_>>().join(",")
            )
        }
        other => as_json_compact(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_in_pdf_link() {
        let v = json!({"b": [1, {"z": null, "a": "é\""}], "a": 1.5});
        assert_eq!(
            as_json_line(&v),
            r#"{"a": 1.5,"b": [1,{"a": "\u00e9\"","z": null}]}"#
        );
    }
}
