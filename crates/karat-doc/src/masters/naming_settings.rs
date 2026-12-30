//! Document Naming Settings (`core/doctype/document_naming_settings/document_naming_settings.py`): a page without save,
//! everything goes through document methods.

use super::dbapi::{self, field, pluck};
use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::custom::property_setter;
use crate::naming::series::NamingSeries;
use crate::{DocState, Metas, doctype_validate, lifecycle, pyval};
use indexmap::IndexMap;
use karat_core::pystr::py_strip;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::ExecuteArgs;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const DOCTYPE: &str = "Document Naming Settings";
const OVERRIDE: &str = "Amended Document Naming Settings";
const OVERRIDES: &str = "amend_naming_override";

struct NamingSettings;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NamingSettings));
    // Its rows are saved separately by `update_amendment_rule`.
    reg.plain(OVERRIDE);
}

impl DocController for NamingSettings {
    fn events(&self) -> &'static [Event] {
        &[]
    }

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move { Err(dbapi::unclaimed(DOCTYPE, ev)) })
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        &[
            ("get_transactions_and_prefixes", |ctx, _, _| {
                Box::pin(transactions_and_prefixes(ctx))
            }),
            ("update_series", |ctx, st, _| {
                Box::pin(update_series(ctx, st))
            }),
            ("get_options", |ctx, st, args| {
                Box::pin(get_options(ctx, st, args))
            }),
            ("get_current", |ctx, st, _| Box::pin(get_current(ctx, st))),
            ("update_amendment_rule", |ctx, st, _| {
                Box::pin(update_amendment_rule(ctx, st))
            }),
            ("update_series_start", |ctx, st, _| {
                Box::pin(update_series_start(ctx, st))
            }),
            ("preview_series", |ctx, st, _| {
                Box::pin(preview_series(ctx, st))
            }),
        ]
    }

    fn method_params(&self, method: &str) -> Option<&'static [&'static str]> {
        Some(match method {
            "get_options" => &["doctype"],
            _ => &[],
        })
    }
}

type Reply = FrappeResult<Option<Json>>;

/// DocTypes that have a `naming_series` field, standard or custom.
async fn doctypes_with_series(ctx: &mut Ctx) -> FrappeResult<BTreeSet<String>> {
    let filters = json!({ "fieldname": "naming_series" });
    let mut out: BTreeSet<String> = pluck(ctx, "DocField", filters.clone(), "parent")
        .await?
        .into_iter()
        .collect();
    out.extend(pluck(ctx, "Custom Field", filters, "dt").await?);
    Ok(out)
}

async fn transactions_and_prefixes(ctx: &mut Ctx) -> Reply {
    let readable = karat_perm::hooks::desk::doctypes_with_read(ctx, "").await?;
    let mut transactions = doctypes_with_series(ctx).await?;
    transactions.retain(|d| readable.contains(d));

    let mut templates = BTreeSet::new();
    for doctype in &transactions {
        match karat_meta::get_meta(ctx, doctype).await {
            Ok(meta) => templates.extend(meta.naming_series_options()),
            Err(e) => {
                let e = FrappeError::from(e);
                if e.exc != ExcType::DoesNotExistError {
                    return Err(e);
                }
                ctx.msgprint(MsgPrint::new(format!("Unable to find DocType {doctype}")))?;
            }
        }
    }
    let args = ExecuteArgs::new().set("fields", json!(["autoname"])).set(
        "filters",
        json!({
            "name": ["not in", transactions],
            "autoname": ["like", "%.#%"],
            "module": ["not in", ["Core"]],
        }),
    );
    for row in dbapi::get_all(ctx, "DocType", args).await? {
        let autoname = dbapi::text(&row, "autoname").unwrap_or_default();
        templates.extend(autoname.rsplit_once('.').map(|(head, _)| head.to_owned()));
    }
    let prefixes = evaluate(ctx, templates).await?;
    Ok(Some(
        json!({ "transactions": transactions, "prefixes": prefixes }),
    ))
}

/// `_evaluate_and_clean_templates`: the keys already in `tabSeries` plus today's prefix of every template.
async fn evaluate(ctx: &mut Ctx, templates: BTreeSet<String>) -> FrappeResult<BTreeSet<String>> {
    let rows = karat_db::sql(&mut ctx.db, "SELECT `name` FROM `tabSeries`", &[]).await?;
    let mut out: BTreeSet<String> = rows
        .iter()
        .filter_map(|r| r.get("name").map(pyval::cstr))
        .collect();
    for template in templates {
        match NamingSeries::new(&template).get_prefix(ctx).await {
            // The field value is not known here; keys already in use are already in `tabSeries`.
            Ok(prefix) if prefix.contains('{') => {}
            Ok(prefix) => {
                out.insert(prefix);
            }
            Err(e) if e.exc == ExcType::NotImplementedError => return Err(e),
            Err(e) => {
                let title = format!("Invalid naming series {template}");
                crate::error_log::log_error(ctx, &title, &e).await?;
            }
        }
    }
    Ok(out)
}

/// `get_options_list(options)`.
fn options_list(options: &str) -> Vec<String> {
    options
        .split('\n')
        .map(|o| py_strip(o).to_owned())
        .filter(|o| !o.is_empty())
        .collect()
}

fn stripped(series: &str) -> &str {
    py_strip(series).trim_end_matches('#')
}

/// Uses the same permission as [`update_series_start`].
async fn update_series(ctx: &mut Ctx, st: &mut DocState) -> Reply {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    let doctype = field(st, "transaction_type");
    let options = field(st, "naming_series_options");
    if !doctype.is_empty() && options.is_empty() {
        return Err(dbapi::throw(ctx, "Please set the series to be used."));
    }
    let options = options_list(&options);
    check_duplicate(ctx, &doctype, &options).await?;
    let options = set_options_in_meta(ctx, st, &doctype, options).await?;
    st.doc.set("naming_series_options", Value::Str(options));
    crate::custom::clear_cache_for(ctx, Some(&doctype)).await?;
    let message = format!("Series Updated for {doctype}");
    ctx.msgprint(MsgPrint::new(message).alert().indicator("green"))?;
    Ok(None)
}

async fn check_duplicate(ctx: &mut Ctx, doctype: &str, options: &[String]) -> FrappeResult<()> {
    let mut others = doctypes_with_series(ctx).await?;
    if !others.remove(doctype) {
        return Err(FrappeError::new(
            ExcType::KeyError,
            karat_core::pystr::repr_str(doctype),
        ));
    }
    let mut existing: BTreeMap<String, String> = BTreeMap::new();
    for other in others {
        for series in karat_meta::get_meta(ctx, &other)
            .await?
            .naming_series_options()
        {
            existing.insert(stripped(&series).to_owned(), other.clone());
        }
    }
    let mut dt = dbapi::get_doc(ctx, "DocType", doctype).await?;
    for series in options {
        if let Some(other) = existing.get(stripped(series)) {
            // Also for a series ending in `#`, whose key is stored without that ending (DEV-112).
            let message = format!("Series {series} already used in {other}");
            return Err(dbapi::throw(ctx, message));
        }
        doctype_validate::validate_series(ctx, &mut dt.doc, Some(series), None).await?;
    }
    Ok(())
}

/// `set_series_options_in_meta`: three Property Setters on the `naming_series` field. The result is the options text
/// stored.
async fn set_options_in_meta(
    ctx: &mut Ctx,
    st: &DocState,
    doctype: &str,
    mut options: Vec<String>,
) -> FrappeResult<String> {
    for series in &options {
        NamingSeries::new(series).validate()?;
    }
    let choose = st.doc.get("user_must_always_select");
    if !options.is_empty() && choose.is_some_and(pyval::truthy) {
        options.insert(0, String::new());
    }
    let default = options.first().cloned().unwrap_or_default();
    let text = options.join("\n");
    // The old default is deleted first, because it may no longer be in the new options.
    set_property(ctx, doctype, "default", "").await?;
    set_property(ctx, doctype, "options", &text).await?;
    set_property(ctx, doctype, "default", &default).await?;
    Ok(text)
}

/// `property_setter.py:make_property_setter(doctype, "naming_series", property, value, "Text")`.
async fn set_property(
    ctx: &mut Ctx,
    doctype: &str,
    property: &str,
    value: &str,
) -> FrappeResult<()> {
    let values: IndexMap<String, Value> = [
        ("doctype_or_field", Value::from("DocField")),
        ("doc_type", Value::from(doctype)),
        ("field_name", Value::from("naming_series")),
        ("property", Value::from(property)),
        ("value", Value::from(value)),
        ("property_type", Value::from("Text")),
        ("is_system_generated", Value::Int(1)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let mut ps = DocState::from_values(ctx, property_setter::DOCTYPE, values).await?;
    ps.flags.ignore_permissions = true;
    property_setter::insert_validated(ctx, &mut ps, true).await
}

async fn get_options(ctx: &mut Ctx, st: &mut DocState, args: Map<String, Json>) -> Reply {
    let doctype = match args.get("doctype") {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(other) => {
            return Err(FrappeError::new(
                ExcType::FrappeTypeError,
                format!(
                    "Argument 'doctype' in 'frappe.core.doctype.document_naming_settings.document_naming_settings.\
                     DocumentNamingSettings.get_options' should be of type 'str | None' but got '{}' instead.",
                    karat_db::query::py::type_name(other)
                ),
            ));
        }
    };
    let doctype = Some(doctype).filter(|d| !d.is_empty());
    let doctype = doctype.unwrap_or_else(|| field(st, "transaction_type"));
    if doctype.is_empty() {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    let options = meta.get_field("naming_series").and_then(|df| df.options());
    Ok(options.map(Json::from))
}

/// `self.prefix is not None`.
fn prefix(st: &DocState) -> Option<String> {
    st.doc
        .get("prefix")
        .filter(|v| !v.is_null())
        .map(pyval::cstr)
}

async fn get_current(ctx: &mut Ctx, st: &mut DocState) -> Reply {
    if let Some(prefix) = prefix(st) {
        let current = NamingSeries::new(&prefix).get_current_value(ctx).await?;
        st.doc.set("current_value", Value::Int(current));
    }
    Ok(st.doc.get("current_value").map(Value::to_json))
}

async fn update_series_start(ctx: &mut Ctx, st: &mut DocState) -> Reply {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    let Some(prefix) = prefix(st) else {
        return Err(dbapi::throw(ctx, "Please select prefix first"));
    };
    let series = NamingSeries::new(&prefix);
    let old = series.get_current_value(ctx).await?;
    let new = st.doc.get("current_value").cloned().unwrap_or(Value::Null);
    series.update_counter(ctx, crate::num::cint(&new)).await?;
    let key = series.get_prefix(ctx).await?;
    log_change(ctx, &key, old, &new).await?;
    let shown = if new.is_null() {
        "None".to_owned()
    } else {
        pyval::cstr(&new)
    };
    let message = format!("Series counter for {prefix} updated to {shown} successfully");
    ctx.msgprint(MsgPrint::new(message).alert().indicator("green"))?;
    Ok(None)
}

/// `create_version_log_for_change`: a Version on the pseudo DocType "Series".
async fn log_change(ctx: &mut Ctx, series: &str, old: i64, new: &Value) -> FrappeResult<()> {
    let data = json!({ "changed": [["current", old, new.to_json()]] });
    let docname = if series.is_empty() { ".#" } else { series };
    let mut version = DocState::new_doc(ctx, "Version").await?;
    version.doc.set("ref_doctype", "Series");
    version.doc.set("docname", docname);
    let data = karat_core::json::as_json(&data);
    version.doc.set("data", Value::Str(data));
    version.flags.ignore_links = true;
    version.flags.ignore_permissions = true;
    version.flags.internal_use = Some(crate::controller::Use::InternalInsert);
    lifecycle::insert(ctx, &mut version).await
}

async fn update_amendment_rule(ctx: &mut Ctx, st: &mut DocState) -> Reply {
    let default = st.doc.get("default_amend_naming").cloned();
    let values = [("default_amend_naming", default.unwrap_or(Value::Null))];
    lifecycle::db_set(ctx, st, &values, lifecycle::DbSetOpts::default()).await?;

    let rows = st.doc.children.get(OVERRIDES).cloned().unwrap_or_default();
    let kept: Vec<Json> = rows
        .iter()
        .map(|r| r.get("name").map_or(Json::Null, Value::to_json))
        .collect();
    let filters = json!({ "name": ["not in", kept] });
    for old in pluck(ctx, OVERRIDE, filters, "name").await? {
        let opts = crate::delete::DeleteOpts::default();
        crate::delete::delete_doc(ctx, OVERRIDE, &Value::Str(old), &opts).await?;
    }
    let metas = Metas::load(ctx, OVERRIDE).await?;
    let mut saved = Vec::with_capacity(rows.len());
    for row in rows {
        let mut row = DocState::from_loaded(row, metas.clone());
        lifecycle::save(ctx, &mut row).await?;
        saved.push(row.doc);
    }
    st.doc.children.insert(OVERRIDES.to_owned(), saved);
    let message = MsgPrint::new("Amendment naming rules updated.");
    ctx.msgprint(message.indicator("green").alert())?;
    Ok(None)
}

async fn preview_series(ctx: &mut Ctx, st: &mut DocState) -> Reply {
    let series = field(st, "try_naming_series");
    if series.is_empty() {
        return Ok(Some(json!("")));
    }
    let last = last_doc(ctx, &field(st, "transaction_type")).await?;
    let doc = last.as_ref().map(|d| &d.doc);
    match NamingSeries::new(&series).get_preview(ctx, doc).await {
        Ok(names) => Ok(Some(json!(names.join("\n")))),
        Err(e) if e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => Ok(Some(json!(format!(
            "Failed to generate names from the series\n{}",
            e.message
        )))),
    }
}

/// `_fetch_last_doc_if_available`: the newest document, for a series that contains a field name.
async fn last_doc(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<DocState>> {
    if doctype.is_empty() {
        return Ok(None);
    }
    let args = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set("order_by", json!("creation desc"))
        .set("limit_page_length", json!(1));
    let found = async {
        let rows = dbapi::get_all(ctx, doctype, args).await?;
        match rows.first().and_then(|r| dbapi::text(r, "name")) {
            Some(name) => dbapi::get_doc(ctx, doctype, &name).await.map(Some),
            None => Ok(None),
        }
    };
    match found.await {
        Err(e) if e.exc != ExcType::NotImplementedError => Ok(None),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_options() {
        assert_eq!(options_list(" A-.##\n\n B-.YY.- \n"), ["A-.##", "B-.YY.-"]);
        assert_eq!(stripped(" INV-.#### "), "INV-.");
    }
}
