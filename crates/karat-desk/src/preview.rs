//! Document previews in Desk (M6 s33, K-M6-115): the card shown when pointing at a link
//! (`frappe/desk/link_preview.py`), the read-only side panel (`frappe/desk/doc_preview.py`), and the attachment
//! gallery (`frappe/desk/form/load.py:get_filtered_attachments`).

use crate::client::frappe_get_list;
use crate::client_write::get_doc2;
use crate::form::load::{link_titles, link_titles_of, restore_masked};
use crate::search::link::set_http_cache;
use crate::search::translate::Translator;
use karat_core::model::{NO_VALUE_FIELDS, TABLE_FIELDS};
use karat_core::{BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeResult, MetaRow, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, QueryOutput, run_list};
use karat_doc::format::{CtxEnv as FormatCtx, format_value};
use karat_doc::{AsDict, lifecycle, pyval};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

const GET_PREVIEW_DATA: &str = "frappe.desk.link_preview.get_preview_data";

/// The fields in the card: `in_preview`, or the mandatory fields if none is marked.
fn preview_fields(meta: &DocMeta) -> Vec<String> {
    let table = |df: &MetaRow| TABLE_FIELDS.contains(&df.fieldtype());
    let pick = |keep: &dyn Fn(&MetaRow) -> bool| -> Vec<String> {
        meta.fields
            .iter()
            .filter(|df| !table(df) && keep(df))
            .filter_map(|df| df.fieldname().map(str::to_owned))
            .collect()
    };
    let marked = pick(&|df| df.truthy("in_preview") && !NO_VALUE_FIELDS.contains(&df.fieldtype()));
    if marked.is_empty() {
        pick(&|df| df.truthy("reqd"))
    } else {
        marked
    }
}

/// `@frappe.whitelist() @http_cache(max_age=60 * 10) def get_preview_data(doctype: str, docname: str | int)`.
fn get_preview_data<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        let out = preview_data(ctx, &doctype, &docname).await?;
        set_http_cache(ctx, GET_PREVIEW_DATA, "private,max-age=600");
        Ok(out)
    })
}

async fn preview_data(ctx: &mut Ctx, doctype: &str, docname: &Json) -> MethodResult {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !meta.truthy("show_preview_popup") {
        return Ok(None);
    }
    let title_field = meta.title_field();
    let image_field = meta.get_str("image_field").filter(|f| !f.is_empty());
    let mut fields = preview_fields(&meta);
    fields.push(title_field.clone());
    fields.extend(image_field.map(str::to_owned));
    fields.push("name".to_owned());
    let mut kwargs = Map::new();
    kwargs.insert("filters".into(), json!({ "name": docname }));
    kwargs.insert("fields".into(), json!(fields));
    kwargs.insert("limit".into(), json!(1));
    // `get_list` checks row and field permissions: a document that cannot be read has no card.
    let row = match frappe_get_list(ctx, doctype, kwargs).await? {
        QueryOutput::Dicts(rows) => rows.into_iter().next(),
        _ => None,
    };
    let Some(row) = row else {
        return Ok(None);
    };
    let cell = |f: Option<&str>| {
        f.and_then(|f| row.get(f))
            .map_or(Json::Null, Value::to_json)
    };
    let mut out = Map::new();
    out.insert("preview_image".into(), cell(image_field));
    out.insert("preview_title".into(), cell(Some(&title_field)));
    out.insert("name".into(), cell(Some("name")));
    let doc = titled_doc(ctx, &meta, docname).await?;
    let skip = [image_field, Some(&title_field), Some("name")];
    let shown = row.iter().filter(|(key, val)| {
        pyval::truthy(val) && !skip.contains(&Some(key.as_str())) && meta.has_field(key)
    });
    // Loaded once: the dictionary and the format settings read the DB.
    let translator = Translator::load(ctx, "document preview (field value)").await?;
    let mut env = FormatCtx::new(ctx).await?;
    for (key, val) in shown {
        let Some(df) = meta.get_field(key) else {
            continue;
        };
        let label = df.get_str("label").unwrap_or("null").to_owned();
        let text = formatted(&mut env, &translator, df, val, doc.as_ref()).await?;
        out.insert(label, text.to_json());
    }
    Ok(Some(Json::Object(out)))
}

/// `frappe.get_doc(doctype, docname)` with `__link_titles` (`set_title_values_for_link_and_dynamic_link_fields`),
/// if this DocType itself shows titles in links.
async fn titled_doc(
    ctx: &mut Ctx,
    meta: &DocMeta,
    docname: &Json,
) -> FrappeResult<Option<Document>> {
    let titled = meta.truthy("show_title_field_in_link") && meta.truthy("title_field");
    if !titled {
        return Ok(None);
    }
    let mut doc = get_doc2(ctx, &json!(meta.name), docname).await?.doc;
    let mut titles = Map::new();
    link_titles_of(ctx, &doc, meta, false, &mut titles).await?;
    doc.set("__link_titles", Value::Json(Json::Object(titles)));
    Ok(Some(doc))
}

/// `frappe.format(value=val, doc=doc, df=df, translated=True)`.
async fn formatted(
    env: &mut FormatCtx<'_>,
    translator: &Translator,
    df: &MetaRow,
    val: &Value,
    doc: Option<&Document>,
) -> FrappeResult<Value> {
    let val = match val {
        Value::Str(s) => Value::Str(translator.tr(s)),
        other => other.clone(),
    };
    if df.fieldtype() == "Markdown Editor" {
        let text = pyval::cstr(&val);
        return Ok(Value::Str(karat_core::markdown::markdown(Some(&text))?));
    }
    format_value(env, &val, df, doc, None).await
}

/// `@frappe.whitelist(methods=["GET"]) def get_preview(doctype: str, name: str)`: the document with field
/// permissions, Link titles in `_link_titles`, no View Log.
fn get_preview<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.get("name").cloned().unwrap_or(Json::Null);
        let mut st = get_doc2(ctx, &json!(doctype), &name).await?;
        lifecycle::check_permission(ctx, &st, "read").await?;
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
        let titles = link_titles(ctx, &st.doc, &st.metas).await?;
        ctx.set_response("_link_titles", Json::Object(titles));
        let mut doc = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default())?;
        restore_masked(&mut doc, &st.doc, &masked);
        let meta = st.meta().clone();
        let levels = karat_perm::fields::doc_permlevel_access(ctx, &st.doc, &meta, "read").await?;
        Ok(Some(json!({"doc": doc, "permlevels": levels})))
    })
}

/// A gallery filter row: `[str, str, str, value]`.
fn filter_rows(filters: &Json) -> Option<&Vec<Json>> {
    let four = |row: &Json| {
        row.as_array()
            .is_some_and(|r| r.len() == 4 && r.iter().take(3).all(Json::is_string))
    };
    filters.as_array().filter(|rows| rows.iter().all(four))
}

/// `@frappe.whitelist() def get_filtered_attachments(dt: str, dn: str | int, filters: str)`: `read` on the document
/// is enough to see its attachments, and the filters may only narrow the result (they are added after the document
/// filters, all with `and`).
fn get_filtered_attachments<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let dt = args.str("dt").unwrap_or_default().to_owned();
        let dn = args.get("dn").cloned().unwrap_or(Json::Null);
        let st = get_doc2(ctx, &json!(dt), &dn).await?;
        lifecycle::check_permission(ctx, &st, "read").await?;
        let filters = karat_core::json::parse_json(args.get("filters").unwrap_or(&Json::Null))?;
        let Some(extra) = filter_rows(&filters) else {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Filters must be four-value rows with string doctypes, fields, and operators.",
            ));
        };
        if extra.iter().any(|row| row[0] != "File") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Attachment Gallery filters must target File.",
            ));
        }
        let name = pyval::cstr(&pyval::from_json(&dn));
        let mut filters = vec![
            json!(["File", "attached_to_name", "=", name]),
            json!(["File", "attached_to_doctype", "=", dt]),
        ];
        filters.extend(extra.iter().cloned());
        let query = ExecuteArgs::new()
            .set(
                "fields",
                json!([
                    "name",
                    "file_name",
                    "file_url",
                    "file_type",
                    "file_size",
                    "is_private",
                    "attached_to_field",
                    "folder"
                ]),
            )
            .set("filters", Json::Array(filters))
            .set("limit", json!(0));
        let rows = run_list(&mut CtxEnv::new(ctx), "File", query).await?;
        let row_json = |row: &Row| {
            let cells = row.iter().map(|(k, v)| (k.clone(), v.to_json()));
            Json::Object(cells.collect())
        };
        Ok(Some(Json::Array(rows.iter().map(row_json).collect())))
    })
}

/// Registers the preview methods.
pub fn register(reg: &mut Registry) {
    let str_ = |name| Param::required(name, ParamType::Str);
    let str_or_int = |name| Param::required(name, ParamType::StrOrInt);
    reg.method(
        MethodSpec::new(GET_PREVIEW_DATA, get_preview_data)
            .params(&[str_("doctype"), str_or_int("docname")]),
    );
    reg.method(
        MethodSpec::new("frappe.desk.doc_preview.get_preview", get_preview)
            .methods(&["GET"])
            .params(&[str_("doctype"), str_("name")]),
    );
    reg.method(
        MethodSpec::new(
            "frappe.desk.form.load.get_filtered_attachments",
            get_filtered_attachments,
        )
        .params(&[str_("dt"), str_or_int("dn"), str_("filters")]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use indexmap::IndexMap;

    fn meta(rows: &[(&str, &str, &[&str])]) -> DocMeta {
        let mut m = DocMeta::new("Uji");
        for (name, ft, flags) in rows {
            let mut v: IndexMap<String, Value> = IndexMap::new();
            v.insert("fieldname".into(), Value::from(*name));
            v.insert("fieldtype".into(), Value::from(*ft));
            for f in *flags {
                v.insert((*f).to_owned(), Value::Int(1));
            }
            m.fields.push(MetaRow::new("DocField", v));
        }
        m
    }

    #[test]
    fn card_fields_marked_then_required() {
        let marked = meta(&[
            ("a", "Data", &["in_preview"]),
            ("b", "Data", &["reqd"]),
            ("c", "Table", &["in_preview"]),
            ("d", "Section Break", &["in_preview"]),
        ]);
        assert_eq!(preview_fields(&marked), ["a"]);
        let fallback = meta(&[("b", "Data", &["reqd"]), ("c", "Table", &["reqd"])]);
        assert_eq!(preview_fields(&fallback), ["b"]);
    }

    #[test]
    fn gallery_filter_rows() {
        assert!(filter_rows(&json!([["File", "file_type", "=", "PNG"]])).is_some());
        assert!(filter_rows(&json!([])).is_some());
        for bad in [
            json!({}),
            json!([["file_type", "=", "PNG"]]),
            json!([["File", 1, "=", "PNG"]]),
            json!(["File"]),
        ] {
            assert!(filter_rows(&bad).is_none(), "{bad}");
        }
    }
}
