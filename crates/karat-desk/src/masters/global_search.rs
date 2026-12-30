//! Field selection for Global Search (`desk/doctype/global_search_settings/global_search_settings.py`), used by the
//! Global Search Settings form and the Global Search tab of the DocType Settings dialog. The controller is in
//! `karat_doc::global_search_settings`.

use crate::search::translate::Translator;
use crate::setup_wizard;
use karat_core::meta::DocMeta;
use karat_core::model::NO_VALUE_FIELDS;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MetaRow};
use karat_doc::custom::customize_form;
use karat_doc::global_search_settings::DOCTYPE;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use karat_perm::roles::only_for;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

pub fn register(reg: &mut Registry) {
    const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.global_search_settings.global_search_settings.get_global_search_field_options",
            get_field_options,
        )
        .params(&[Param::optional("doctype", STR_NONE)]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.global_search_settings.global_search_settings.update_global_search_fields",
            update_fields,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("fields", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.doctype.global_search_settings.global_search_settings.reset_global_search_settings_doctypes",
            reset_doctypes,
        )
        .methods(&["POST"]),
    );
}

/// `_eligible_global_search_docfields(meta)`.
fn eligible(meta: &DocMeta) -> Vec<&MetaRow> {
    let on = |df: &MetaRow, key: &str| df.get(key).is_some_and(karat_doc::pyval::truthy);
    let mut fields: Vec<&MetaRow> = meta
        .fields
        .iter()
        .filter(|df| !NO_VALUE_FIELDS.contains(&df.fieldtype()))
        .filter(|df| !on(df, "hidden") && !on(df, "is_virtual"))
        .collect();
    fields.sort_by_key(|df| {
        df.get("idx")
            .map_or(0, |v| karat_core::pystr::cint(&v.to_json()))
    });
    fields
}

fn in_global_search(df: &MetaRow) -> bool {
    df.get("in_global_search")
        .is_some_and(karat_doc::pyval::truthy)
}

fn name_shown(meta: &DocMeta) -> bool {
    meta.get("show_name_in_global_search")
        .is_some_and(karat_doc::pyval::truthy)
}

fn required(ctx: &mut Ctx) -> FrappeError {
    ctx.throw(ExcType::ValidationError, "Document Type is required")
}

/// `get_global_search_field_options(doctype=None)`.
fn get_field_options(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        if doctype.is_empty() {
            return Err(required(ctx));
        }
        only_for(ctx, &["System Manager"], false).await?;
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let words = Translator::load(ctx, "global_search_settings").await?;
        let mut options = vec![json!({
            "label": words.tr("Document Name (ID)"),
            "value": "name",
            "checked": name_shown(&meta),
        })];
        for df in eligible(&meta) {
            let label = df.get("label").and_then(|l| l.as_str());
            options.push(json!({
                "label": label.map(|l| words.tr_context(l, &doctype)),
                "value": df.fieldname(),
                "checked": in_global_search(df),
            }));
        }
        Ok(Some(Json::Array(options)))
    })
}

/// `set(frappe.parse_json(fields))`.
fn wanted_fields(text: &str) -> FrappeResult<BTreeSet<String>> {
    let not_iterable =
        |t: &str| FrappeError::new(ExcType::TypeError, format!("'{t}' object is not iterable"));
    match karat_core::json::parse_json(&json!(text))? {
        Json::Array(items) => Ok(items
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_owned)
            .collect()),
        Json::Object(map) => Ok(map.into_iter().map(|(k, _)| k).collect()),
        Json::String(s) => Ok(s.chars().map(String::from).collect()),
        Json::Null => Err(not_iterable("NoneType")),
        Json::Bool(_) => Err(not_iterable("bool")),
        Json::Number(n) => Err(not_iterable(if n.is_f64() { "float" } else { "int" })),
    }
}

/// `update_global_search_fields(doctype, fields)`: the difference in the selection is written as Property Setters
/// through the Customize Form path, then the index of that DocType is rebuilt after commit.
fn update_fields(ctx: &mut Ctx, args: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        only_for(ctx, &["System Manager"], false).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        if doctype.is_empty() {
            return Err(required(ctx));
        }
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.module() == Some("Core") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cannot configure Core DocTypes for Global Search.",
            ));
        }
        let desired = wanted_fields(args.str("fields").unwrap_or_default())?;
        let mut current: BTreeSet<String> = eligible(&meta)
            .into_iter()
            .filter(|df| in_global_search(df))
            .filter_map(|df| df.fieldname().map(str::to_owned))
            .collect();
        if name_shown(&meta) {
            current.insert("name".to_owned());
        }
        let on = desired.difference(&current).map(|f| (f.as_str(), true));
        let off = current.difference(&desired).map(|f| (f.as_str(), false));
        let changes: Vec<(&str, bool)> = on.chain(off).collect();
        customize_form::set_global_search_fields(ctx, &doctype, &changes).await?;
        Ok(Some(json!({ "success": true })))
    })
}

/// `reset_global_search_settings_doctypes()`.
fn reset_doctypes(ctx: &mut Ctx, _: Args) -> BoxFuture<'_, MethodResult> {
    Box::pin(async move {
        karat_perm::has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "write")).await?;
        setup_wizard::reset_global_search_doctypes(ctx).await?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn fields_content() {
        let set = |t: &str| wanted_fields(t).unwrap().into_iter().collect::<Vec<_>>();
        assert_eq!(set(r#"["title", "name", "title"]"#), ["name", "title"]);
        assert_eq!(set(r#"{"a": 1}"#), ["a"]);
        assert!(set("[]").is_empty());
        for text in ["1", "null", "true"] {
            assert!(wanted_fields(text).is_err(), "{text}");
        }
    }
}
