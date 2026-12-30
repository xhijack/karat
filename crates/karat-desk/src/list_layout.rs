//! List view methods that save settings (M6 s33, K-M6-115): saved layouts (`frappe/desk/doctype/list_filter/
//! list_filter.py`, controller in `karat_doc::list_filter`) and the List Settings dialog (`frappe/desk/doctype/
//! list_view_settings/list_view_settings.py`).

use crate::client_write::{get_doc2, response_doc};
use karat_core::json::{parse_json, py_json_dumps};
use karat_core::pystr::{py_strip, truthy};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_db::query::py;
use karat_doc::custom::property_setter::{MakePs, make_property_setter};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::list_filter::{DOCTYPE, can_edit_global_filter, can_update_list_filter};
use karat_doc::{AsDict, DocState, child, lifecycle, pyval};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry, ServerPaths};
use karat_meta::modules::{DoctypeDir, scrub};
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

const LIST_FILTER: &str = "frappe.desk.doctype.list_filter.list_filter";
const LIST_VIEW_SETTINGS: &str = "frappe.desk.doctype.list_view_settings.list_view_settings";
const SETTINGS_DOCTYPE: &str = "List View Settings";

/// `str | None`.
const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
/// `str | list | None`.
const STR_LIST_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::List, Atom::None]);
/// `str | dict[str, typing.Any]`.
const STR_DICT: ParamType = ParamType::Union(&[Atom::Str, Atom::DictStrAny]);
/// `str | list[str]`.
const STR_LIST_STR: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);

/// Arguments of `update_list_filter` other than `name`, in signature order.
const UPDATE_FIELDS: [(&str, ParamType); 6] = [
    ("filter_name", STR_NONE),
    ("for_user", STR_NONE),
    ("filters", STR_LIST_NONE),
    ("columns", STR_LIST_NONE),
    ("sort_field", STR_NONE),
    ("sort_order", STR_NONE),
];

fn deny(ctx: &mut Ctx, msg: &str) -> FrappeError {
    ctx.throw(ExcType::PermissionError, msg)
}

/// `frappe.get_doc("List Filter", name)`, then `_can_update_list_filter`: `verb` is `update` or `delete`.
async fn owned_layout(ctx: &mut Ctx, name: &str, verb: &str) -> FrappeResult<DocState> {
    let st = get_doc2(ctx, &json!(DOCTYPE), &json!(name)).await?;
    if !can_update_list_filter(ctx, &st.doc).await? {
        let global = !st.doc.get("for_user").is_some_and(pyval::truthy);
        let what = if global {
            "global layouts"
        } else {
            "this layout"
        };
        return Err(deny(ctx, &format!("You are not allowed to {verb} {what}")));
    }
    Ok(st)
}

/// `json.dumps(frappe.parse_json(v) or [])`.
fn dumps_or_empty(v: &Json) -> FrappeResult<Value> {
    let parsed = parse_json(v)?;
    let parsed = if truthy(&parsed) { parsed } else { json!([]) };
    Ok(Value::Str(py_json_dumps(&parsed)))
}

/// `@frappe.whitelist() def update_list_filter(name: str, filter_name=None, for_user=None, filters=None, columns=None,
/// sort_field=None, sort_order=None)`.
fn update_list_filter<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut st = owned_layout(ctx, args.str("name").unwrap_or_default(), "update").await?;
        if let Some(name) = args.str("filter_name") {
            st.doc.set("filter_name", Value::from(py_strip(name)));
        }
        if let Some(user) = args.str("for_user") {
            if user != ctx.user && !can_edit_global_filter(ctx).await? {
                return Err(deny(
                    ctx,
                    if user.is_empty() {
                        "You are not allowed to update global layouts"
                    } else {
                        "You are not allowed to assign layouts to other users"
                    },
                ));
            }
            st.doc.set("for_user", Value::from(user));
        }
        for field in ["filters", "columns"] {
            if let Some(v) = args.get(field).filter(|v| !v.is_null()) {
                st.doc.set(field, dumps_or_empty(v)?);
            }
        }
        for field in ["sort_field", "sort_order"] {
            if let Some(v) = args.str(field) {
                st.doc.set(field, Value::from(v));
            }
        }
        st.flags.ignore_permissions = true;
        lifecycle::save(ctx, &mut st).await?;
        Ok(Some(response_doc(&st, AsDict::default())?))
    })
}

/// `@frappe.whitelist() def delete_list_filter(name: str)`.
fn delete_list_filter<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let st = owned_layout(ctx, args.str("name").unwrap_or_default(), "delete").await?;
        let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
        let opts = DeleteOpts {
            ignore_permissions: true,
            ..DeleteOpts::default()
        };
        delete_doc(ctx, DOCTYPE, &name, &opts).await?;
        Ok(Some(json!(true)))
    })
}

/// `@frappe.whitelist() def update_list_layout(name: str, **kwargs)`: old clients; `layout_name` = `filter_name`.
fn update_list_layout<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut kwargs = args.into_map();
        if !kwargs.contains_key("filter_name")
            && let Some(name) = kwargs.shift_remove("layout_name")
        {
            kwargs.insert("filter_name".into(), name);
        }
        // `update_list_filter(name, **kwargs)` is called directly, without `get_newargs`: Python rejects other keys,
        // including `cmd` from `/api/method`.
        let known = |k: &str| k == "name" || UPDATE_FIELDS.iter().any(|(f, _)| *f == k);
        if let Some(extra) = kwargs.keys().find(|k| !known(k)) {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("update_list_filter() got an unexpected keyword argument '{extra}'"),
            ));
        }
        let path = format!("{LIST_FILTER}.update_list_filter");
        karat_http::call_method(ctx, &path, Vec::new(), kwargs).await
    })
}

// ---------------------------------------------------------------------------------------------------------------
// List View Settings
// ---------------------------------------------------------------------------------------------------------------

/// `frappe.db.get_value(doctype, filters, "name")`.
async fn name_of(ctx: &mut Ctx, doctype: &str, filters: Json) -> FrappeResult<Option<Json>> {
    let mut log = Vec::new();
    let got = dbutil::get_value(
        &mut CtxEnv::new(ctx),
        doctype,
        Some(&filters),
        &json!("name"),
        &ValuesOpts::default(),
        &mut log,
    )
    .await;
    ctx.debug_log.extend(log);
    Ok(got
        .map_err(FrappeError::from)?
        .as_ref()
        .map(OneValue::to_json)
        .filter(truthy))
}

/// The elements of `for x in v`.
fn items(v: &Json) -> FrappeResult<Vec<Json>> {
    py::iterate(v).map_err(|e| FrappeError::new(ExcType::TypeError, e.message))
}

fn no_get(v: &Json) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{}' object has no attribute 'get'", py::type_name(v)),
    )
}

/// `@frappe.whitelist() def save_listview_settings(doctype: str, listview_settings: str | dict[str, Any],
/// removed_listview_fields: str | list[str])`.
fn save_listview_settings<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let settings = parse_json(args.get("listview_settings").unwrap_or(&Json::Null))?;
        let removed = parse_json(args.get("removed_listview_fields").unwrap_or(&Json::Null))?;
        let values = || -> FrappeResult<_> {
            let map = settings.as_object().ok_or_else(|| no_get(&settings))?;
            Ok(map
                .iter()
                .map(|(k, v)| (k.clone(), pyval::from_json(v)))
                .collect())
        };
        let exists = name_of(ctx, SETTINGS_DOCTYPE, json!({ "name": doctype })).await?;
        let st = if exists.is_some() {
            let mut st = get_doc2(ctx, &json!(SETTINGS_DOCTYPE), &json!(doctype)).await?;
            child::update_values(&mut st.doc, &st.metas, values()?)?;
            lifecycle::save(ctx, &mut st).await?;
            st
        } else {
            let mut st = DocState::new_doc(ctx, SETTINGS_DOCTYPE).await?;
            st.doc.set("name", Value::from(doctype.as_str()));
            child::update_values(&mut st.doc, &st.metas, values()?)?;
            lifecycle::insert(ctx, &mut st).await?;
            st
        };
        set_listview_fields(
            ctx,
            &doctype,
            settings.get("fields").unwrap_or(&Json::Null),
            &removed,
        )
        .await?;
        // `frappe.get_meta(doctype, False)`: read again, with the `in_list_view` that was just written.
        let meta = karat_meta::get_meta_uncached(ctx, &doctype).await?;
        Ok(Some(json!({
            "meta": meta.to_json(true),
            "listview_settings": response_doc(&st, AsDict { no_nulls: true })?,
        })))
    })
}

/// `set_listview_fields(doctype, listview_fields, removed_listview_fields)`: the column selection becomes Property
/// Setters for `in_list_view`.
async fn set_listview_fields(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &Json,
    removed: &Json,
) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let mut shown = Vec::new();
    for f in items(&parse_json(fields)?)? {
        let name = f.as_object().ok_or_else(|| no_get(&f))?.get("fieldname");
        shown.extend(name.filter(|n| truthy(n)).cloned());
    }
    for (list, value) in [(items(removed)?, "0"), (shown, "1")] {
        for field in list {
            let df = field.as_str().and_then(|f| meta.get_field(f));
            set_in_list_view_property(ctx, doctype, df, value).await?;
        }
    }
    Ok(())
}

/// `set_in_list_view_property(doctype, field, value)`.
async fn set_in_list_view_property(
    ctx: &mut Ctx,
    doctype: &str,
    field: Option<&MetaRow>,
    value: &str,
) -> FrappeResult<()> {
    let Some(fieldname) = field
        .and_then(MetaRow::fieldname)
        .filter(|f| *f != "status_field")
    else {
        return Ok(());
    };
    let filters = json!({"doc_type": doctype, "field_name": fieldname, "property": "in_list_view"});
    if let Some(name) = name_of(ctx, "Property Setter", filters).await? {
        let mut st = get_doc2(ctx, &json!("Property Setter"), &name).await?;
        st.doc.set("value", Value::from(value));
        lifecycle::save(ctx, &mut st).await?;
        return Ok(());
    }
    let mut ps = MakePs::new(doctype, "in_list_view", Value::from(value));
    ps.doctype_or_field = Some("DocField".to_owned());
    ps.fieldname = Some(fieldname.to_owned());
    ps.property_type = Some("Check".to_owned());
    ps.ignore_validate = true;
    make_property_setter(ctx, ps).await
}

/// `@frappe.whitelist() def get_default_listview_fields(doctype: str)`: the default columns from the DocType JSON
/// file in the app. A custom DocType does not have that file: `FileNotFoundError`, as upstream.
fn get_default_listview_fields<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let Some(paths) = ServerPaths::of(ctx) else {
            return Err(FrappeError::internal("ServerPaths is not installed"));
        };
        let visible = karat_meta::modules::visible_apps(ctx, &paths.apps).await?;
        let module = meta.module().unwrap_or_default();
        let dir = DoctypeDir::resolve(&paths.apps, &visible, module, &meta.name)?;
        let rel = dir.file(&format!("{}.json", scrub(&meta.name)));
        let text = paths
            .apps
            .read_to_string(&dir.app, &rel)
            .map_err(|e| FrappeError::internal(e.to_string()))?
            .ok_or_else(|| {
                FrappeError::new(
                    ExcType::FileNotFoundError,
                    format!(
                        "[Errno 2] No such file or directory: '{}'",
                        DoctypeDir::bench_path(&dir.app, &rel)
                    ),
                )
            })?;
        let file: Json = serde_json::from_str(&text)
            .map_err(|e| FrappeError::internal(format!("{rel}: {e}")))?;
        let title_field = meta.get_str("title_field").unwrap_or_default();
        Ok(Some(json!(default_fields(&file, title_field))))
    })
}

/// The fields with `in_list_view` in the DocType JSON file, then `title_field` if it is not there yet.
fn default_fields(file: &Json, title_field: &str) -> Vec<Json> {
    let mut fields: Vec<Json> = file["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| truthy(&f["in_list_view"]))
        .map(|f| f["fieldname"].clone())
        .collect();
    if !title_field.is_empty() {
        let title = json!(py_strip(title_field));
        if !fields.contains(&title) {
            fields.push(title);
        }
    }
    fields
}

/// Registers the layout and List View Settings methods.
pub fn register(reg: &mut Registry) {
    let name = Param::required("name", ParamType::Str);
    let mut update = vec![name];
    update.extend(UPDATE_FIELDS.map(|(f, ty)| Param::with_default(f, ty)));
    let m = |module: &str, f: &str, h| MethodSpec::new(&format!("{module}.{f}"), h);
    reg.method(m(LIST_FILTER, "update_list_filter", update_list_filter).params(&update));
    reg.method(m(LIST_FILTER, "delete_list_filter", delete_list_filter).params(&[name]));
    reg.method(
        m(LIST_FILTER, "update_list_layout", update_list_layout)
            .params(&[name])
            .kwargs(),
    );
    reg.method(m(LIST_FILTER, "delete_list_layout", delete_list_filter).params(&[name]));
    reg.method(
        m(
            LIST_VIEW_SETTINGS,
            "save_listview_settings",
            save_listview_settings,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("listview_settings", STR_DICT),
            Param::required("removed_listview_fields", STR_LIST_STR),
        ]),
    );
    reg.method(
        m(
            LIST_VIEW_SETTINGS,
            "get_default_listview_fields",
            get_default_listview_fields,
        )
        .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn default_columns_from_file() {
        let file = json!({"fields": [
            {"fieldname": "status", "in_list_view": 1},
            {"fieldname": "description"},
            {"fieldname": "priority", "in_list_view": 0},
        ]});
        assert_eq!(default_fields(&file, ""), [json!("status")]);
        assert_eq!(
            default_fields(&file, " description "),
            [json!("status"), json!("description")]
        );
        assert_eq!(default_fields(&file, "status"), [json!("status")]);
    }

    #[test]
    fn empty_filter_becomes_list() {
        let dumps = |v: Json| pyval::cstr(&dumps_or_empty(&v).unwrap());
        assert_eq!(dumps(json!("null")), "[]");
        assert_eq!(
            dumps(json!([["ToDo", "status", "=", "Open"]])),
            r#"[["ToDo", "status", "=", "Open"]]"#
        );
    }
}
