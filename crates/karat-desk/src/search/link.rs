//! Method whitelisted pencarian Link (FR-DESK-5, S8 W1/W3):
//!
//! - `frappe/desk/search.py:search_link` (`@http_cache(max_age=60, stale_while_revalidate=300)`), `add_images`,
//!   `get_image_field`;
//! - `frappe/desk/search.py:search_widget` (whitelisted; isi di [`super::widget`]);
//! - `frappe/desk/search.py:get_link_title`;
//! - `frappe/client.py:validate_link_and_fetch` (`methods=["GET", "QUERY"]`, E-16: pengganti `validate_link`
//!   SPEC FR-DESK-5).

use super::pyfn::{Cell, PAGE_LENGTH_FOR_LINK_VALIDATION};
use super::translate::Translator;
use super::widget::{self, Outcome, Rows, SearchArgs};
use axum::http::{HeaderValue, header};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_db::query::py;
use karat_doc::validate::bold;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `str | None`.
const STR_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::None]);
/// `int` (pydantic lax).
const INT: ParamType = ParamType::Union(&[Atom::Int]);
/// `bool` (`typing_validations.SLACK_DICT`: `int | bool | float`).
const BOOL: ParamType = ParamType::Bool;
/// `str | int`.
const STR_INT: ParamType = ParamType::Union(&[Atom::Str, Atom::Int]);

/// `Cache-Control` `@http_cache(max_age=60, stale_while_revalidate=5 * 60)`.
const SEARCH_CACHE_CONTROL: &str = "private,max-age=60,stale-while-revalidate=300";
/// `Cache-Control` `validate_link_and_fetch` tanpa `fields_to_fetch` (GET).
const LINK_CACHE_CONTROL: &str = "private,max-age=1800,stale-while-revalidate=7200";

const SEARCH_LINK: &str = "frappe.desk.search.search_link";
const SEARCH_WIDGET: &str = "frappe.desk.search.search_widget";
const VALIDATE_LINK: &str = "frappe.client.validate_link_and_fetch";

/// Anotasi `filters` tanpa parameter tipe (`dict`, `list`) belum ada di [`Atom`]: parameter didaftarkan
/// `ParamType::Any` lalu divalidasi di sini dengan teks tipe persis upstream. Urutan error berbeda dari pydantic
/// hanya bila `filters` dan parameter sesudahnya sama-sama salah tipe (masukan JSON eksotis).
fn check_filters(method: &str, display: &str, args: &Args) -> FrappeResult<()> {
    match args.get("filters") {
        None | Some(Json::Null | Json::String(_) | Json::Object(_) | Json::Array(_)) => Ok(()),
        Some(other) => {
            let (module, name) = method.rsplit_once('.').unwrap_or(("", method));
            Err(FrappeError::new(
                ExcType::FrappeTypeError,
                format!(
                    "Argument 'filters' in '{module}.{name}' should be of type '{display}' but got '{}' \
                     instead.",
                    py::type_name(other)
                ),
            ))
        }
    }
}

fn opt_str(args: &Args, name: &str) -> Option<String> {
    args.get(name).and_then(Json::as_str).map(str::to_owned)
}

/// `http_cache`: header hanya untuk request GET yang path-nya memuat nama method dan fungsi selesai tanpa error.
fn set_http_cache(ctx: &mut Ctx, qualified_name: &str, value: &'static str) {
    if ctx.request.method == "GET" && ctx.request.path.contains(qualified_name) {
        ctx.response_headers
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    }
}

/// `@frappe.whitelist() @http_cache(...) def search_link(...)`.
fn search_link<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        check_filters(SEARCH_LINK, "str | dict | list | None", &args)?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let txt = karat_core::pystr::py_strip(args.str("txt").unwrap_or_default()).to_owned();
        let start = args.get("start").cloned().unwrap_or(json!(0));
        let outcome = widget::search_widget(
            ctx,
            SearchArgs {
                doctype: doctype.clone(),
                txt,
                query: opt_str(&args, "query"),
                searchfield: opt_str(&args, "searchfield"),
                start: json!(karat_core::pystr::cint(&start)),
                page_length: args.get("page_length").cloned().unwrap_or(json!(10)),
                filters: args.get("filters").cloned().unwrap_or(Json::Null),
                reference_doctype: opt_str(&args, "reference_doctype"),
                ignore_user_permissions: args.truthy("ignore_user_permissions"),
                link_fieldname: opt_str(&args, "link_fieldname"),
                keep_order: args.truthy("keep_order"),
                ..SearchArgs::default()
            },
        )
        .await?;
        let rows = match outcome {
            Outcome::Rows(Rows::Lists(rows)) => rows,
            // `as_dict=False`: baris list; halaman 404 sudah dipasang (`return []`).
            Outcome::Rows(Rows::Dicts(_)) | Outcome::NotFoundPage => Vec::new(),
        };
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        // `_()` label/description untuk DocType `translated_doctype` (dimuat hanya bila ada baris).
        let tr = if meta.truthy("translated_doctype") && !rows.is_empty() {
            Some(Translator::load(ctx, "search_link").await?)
        } else {
            None
        };
        let mut results = super::pyfn::build_for_autosuggest(
            rows,
            meta.truthy("show_title_field_in_link"),
            tr.as_ref(),
        );
        if args.truthy("include_image") {
            add_images(ctx, &mut results, &doctype).await?;
        }
        set_http_cache(ctx, SEARCH_LINK, SEARCH_CACHE_CONTROL);
        Ok(Some(Json::Array(results)))
    })
}

/// `get_image_field(doctype)`: `image_field` DocType bila kolom nyata yang boleh dibaca user. `frappe.has_permission`
/// meneruskan `print_logs=throw` (False, `frappe/__init__.py:has_permission`), jadi penolakan tidak menulis msgprint
/// "does not have doctype access" (catatan S6b; dulu bocor ke `_server_messages` `search_link` `include_image` atas
/// DocType tanpa izin baca, mis. `DocType` untuk user_limited). Dipakai juga boot `link_settings`.
pub(crate) async fn get_image_field(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    if karat_perm::role::only_has_select_perm(ctx, doctype, &user).await?
        || !karat_perm::has_permission(ctx, HasPerm::new(doctype, "read").quiet()).await?
    {
        return Ok(None);
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let Some(image_field) = meta.get_str("image_field").filter(|f| !f.is_empty()) else {
        return Ok(None);
    };
    let Some(df) = meta.get_field(image_field) else {
        return Ok(None);
    };
    if df.truthy("is_virtual") {
        return Ok(None);
    }
    let permlevel = df.get_int("permlevel");
    if permlevel != 0 {
        let access = karat_perm::fields::permlevel_access(ctx, &meta, "read", None, &user).await?;
        if !access.contains(&Some(permlevel)) {
            return Ok(None);
        }
    }
    Ok(Some(image_field.to_owned()))
}

/// `add_images(rows, doctype)`: `image` per baris lewat `frappe.get_list` terpisah (nilai truthy saja).
async fn add_images(ctx: &mut Ctx, rows: &mut [Json], doctype: &str) -> FrappeResult<()> {
    let Some(image_field) = get_image_field(ctx, doctype).await? else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    let names: Vec<Json> = rows
        .iter()
        .map(|r| r.get("value").cloned().unwrap_or(Json::Null))
        .collect();
    let mut kwargs = Map::new();
    kwargs.insert("filters".into(), json!({ "name": ["in", names] }));
    kwargs.insert("fields".into(), json!(["name", image_field]));
    kwargs.insert("as_list".into(), Json::Bool(true));
    let out = crate::client::frappe_get_list(ctx, doctype, kwargs).await?;
    let mut images: Vec<(Json, Json)> = Vec::new();
    if let karat_db::query::QueryOutput::Lists(list) = out {
        for r in list {
            let mut it = r.into_iter();
            if let (Some(name), Some(image)) = (it.next(), it.next()) {
                // `dict(...)`: kunci terakhir menang.
                let (name, image) = (name.to_json(), image.to_json());
                images.retain(|(n, _)| *n != name);
                images.push((name, image));
            }
        }
    }
    for row in rows.iter_mut() {
        let value = row.get("value").cloned().unwrap_or(Json::Null);
        let image = images.iter().find(|(n, _)| *n == value).map(|(_, i)| i);
        if let (Some(image), Json::Object(map)) = (image, row)
            && py::truthy(image)
        {
            map.insert("image".into(), image.clone());
        }
    }
    Ok(())
}

/// Argumen `search_widget` dari parameter yang sudah diikat.
fn widget_args(args: &Args) -> SearchArgs {
    SearchArgs {
        doctype: args.str("doctype").unwrap_or_default().to_owned(),
        txt: args.str("txt").unwrap_or_default().to_owned(),
        query: opt_str(args, "query"),
        searchfield: opt_str(args, "searchfield"),
        start: args.get("start").cloned().unwrap_or(json!(0)),
        page_length: args.get("page_length").cloned().unwrap_or(json!(10)),
        filters: args.get("filters").cloned().unwrap_or(Json::Null),
        filter_fields: opt_str(args, "filter_fields"),
        as_dict: args.truthy("as_dict"),
        reference_doctype: opt_str(args, "reference_doctype"),
        ignore_user_permissions: args.truthy("ignore_user_permissions"),
        link_fieldname: opt_str(args, "link_fieldname"),
        for_link_validation: args.truthy("for_link_validation"),
        // `sbool(query_filters_as_dict)`.
        query_filters_as_dict: args.truthy("query_filters_as_dict"),
        keep_order: args.truthy("keep_order"),
    }
}

/// `@frappe.whitelist() def search_widget(...)`.
fn search_widget<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        check_filters(SEARCH_WIDGET, "str | None | dict | list", &args)?;
        Ok(Some(
            match widget::search_widget(ctx, widget_args(&args)).await? {
                Outcome::Rows(rows) => rows.to_json(),
                Outcome::NotFoundPage => Json::Array(Vec::new()),
            },
        ))
    })
}

/// Nama dokumen sebagai teks (`str | int`).
fn name_text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `@frappe.whitelist() def get_link_title(doctype, docname)`.
fn get_link_title<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.truthy("show_title_field_in_link") {
            let name = name_text(&docname);
            match karat_perm::check::load_doc(ctx, &doctype, &name).await {
                Ok(doc) => {
                    let user = ctx.user.clone();
                    let permitted = karat_perm::fields::permitted_fields(
                        ctx, &doctype, None, &user, None, false,
                    )
                    .await?;
                    let title_field = meta.get_str("title_field").unwrap_or_default().to_owned();
                    if permitted.contains(&title_field)
                        && karat_perm::has_permission(
                            ctx,
                            HasPerm::new(&doctype, "select").doc(&doc).quiet(),
                        )
                        .await?
                    {
                        return Ok(Some(
                            doc.get(&title_field)
                                .map(|v| v.to_json())
                                .unwrap_or(Json::Null),
                        ));
                    }
                }
                Err(e) if e.exc.is_a(ExcType::DoesNotExistError) => ctx.clear_last_message(),
                Err(e) => return Err(e),
            }
        }
        Ok(Some(docname))
    })
}

/// Nama `**search_args` yang bukan parameter bernama `validate_link_and_fetch`.
const VALIDATE_NAMED: [&str; 5] = ["doctype", "docname", "fields_to_fetch", "query", "filters"];

/// `@frappe.whitelist(methods=["GET", "QUERY"]) def validate_link_and_fetch(...)`.
fn validate_link_and_fetch<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        check_filters(VALIDATE_LINK, "dict | list | str | None", &args)?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        if !py::truthy(&docname) {
            return Err(ctx.throw(ExcType::ValidationError, "Document Name must not be empty"));
        }
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let fields_to_fetch =
            karat_core::json::parse_json(args.get("fields_to_fetch").unwrap_or(&Json::Null))?;
        let can_cache = !py::truthy(&fields_to_fetch) && ctx.request.method == "GET";

        let query = args.get("query").cloned().unwrap_or(Json::Null);
        let mut kwargs: Map<String, Json> = args
            .0
            .iter()
            .filter(|(k, _)| !VALIDATE_NAMED.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        kwargs.insert("as_dict".into(), Json::Bool(false));
        kwargs.insert("page_length".into(), json!(PAGE_LENGTH_FOR_LINK_VALIDATION));
        // `txt=_(docname) if (query and meta.translated_doctype) else docname`.
        let txt = if py::truthy(&query) && meta.truthy("translated_doctype") {
            let tr = Translator::load(ctx, "validate_link_and_fetch").await?;
            tr.tr_cell(&Cell::plain(Value::Json(docname.clone())))
                .value
                .to_json()
        } else {
            docname.clone()
        };
        kwargs.insert("txt".into(), txt);
        kwargs.insert("for_link_validation".into(), Json::Bool(true));
        kwargs.insert("doctype".into(), Json::String(doctype.clone()));
        kwargs.insert("query".into(), query);
        kwargs.insert(
            "filters".into(),
            args.get("filters").cloned().unwrap_or(Json::Null),
        );
        let search_result = karat_http::call_method(ctx, SEARCH_WIDGET, Vec::new(), kwargs)
            .await?
            .unwrap_or(Json::Null);
        let results: Vec<Json> = match search_result {
            Json::Array(a) => a,
            _ => Vec::new(),
        };
        if results.is_empty() {
            return Ok(Some(json!({})));
        }

        if meta.is_virtual() {
            // STUB S-QUERY-03: `validate_link_and_fetch` DocType virtual (`frappe.get_doc` + `check_permission`).
            return Err(
                ctx.not_implemented(format!("validate_link_and_fetch DocType virtual {doctype}"))
            );
        }
        let mut columns = vec![json!("name")];
        if karat_meta::is_table(ctx, &doctype).await? {
            columns.push(json!("parenttype"));
        }
        let mut log = Vec::new();
        let res = {
            let mut env = karat_meta::query_env::CtxEnv::new(ctx);
            dbutil::get_value(
                &mut env,
                &doctype,
                Some(&docname),
                &Json::Array(columns),
                &ValuesOpts {
                    as_dict: true,
                    ..ValuesOpts::default()
                },
                &mut log,
            )
            .await
        };
        ctx.debug_log.extend(log);
        let mut values = match res? {
            Some(OneValue::Dict(row)) => row
                .into_iter()
                .map(|(k, v)| (k, v.to_json()))
                .collect::<Map<String, Json>>(),
            _ => return Ok(Some(json!({}))),
        };
        if values.is_empty() {
            return Ok(Some(json!({})));
        }
        let name_to_compare = values.get("name").cloned().unwrap_or(Json::Null);
        let parent_doctype = values
            .shift_remove("parenttype")
            .and_then(|v| v.as_str().map(str::to_owned));
        if (results.len() as i64) < PAGE_LENGTH_FOR_LINK_VALIDATION
            && !results
                .iter()
                .any(|item| item.get(0) == Some(&name_to_compare))
        {
            return Ok(Some(json!({})));
        }

        if !py::truthy(&fields_to_fetch) {
            if can_cache {
                ctx.response_headers.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(LINK_CACHE_CONTROL),
                );
            }
            return Ok(Some(Json::Object(values)));
        }

        // `frappe.client.get_value(doctype, fields_to_fetch, docname, parent=parenttype)` (whitelisted, divalidasi).
        let mut gv = Map::new();
        gv.insert("doctype".into(), Json::String(doctype.clone()));
        gv.insert("fieldname".into(), fields_to_fetch);
        gv.insert("filters".into(), docname.clone());
        gv.insert(
            "parent".into(),
            parent_doctype.map_or(Json::Null, Json::String),
        );
        match karat_http::call_method(ctx, "frappe.client.get_value", Vec::new(), gv).await {
            Ok(Some(Json::Object(fetched))) => {
                for (k, v) in fetched {
                    values.insert(k, v);
                }
            }
            Ok(Some(Json::Null) | None) => {}
            Ok(Some(other)) => {
                // `dict.update(<bukan mapping>)`.
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("'{}' object is not iterable", py::type_name(&other)),
                ));
            }
            Err(e) if e.exc.is_a(ExcType::PermissionError) => {
                ctx.clear_last_message();
                ctx.msgprint(
                    MsgPrint::new(format!(
                        "You need {} permission to fetch values from {} {}",
                        bold("Read"),
                        bold(&doctype),
                        bold(&name_text(&docname))
                    ))
                    .title("Cannot Fetch Values")
                    .indicator("orange"),
                )?;
            }
            Err(e) => return Err(e),
        }
        Ok(Some(Json::Object(values)))
    })
}

/// Parameter `search_widget` (urutan signature; setelah `*` keyword-only).
const SEARCH_WIDGET_PARAMS: [Param; 15] = [
    Param::required("doctype", ParamType::Str),
    Param::required("txt", ParamType::Str),
    Param::with_default("query", STR_NONE),
    Param::with_default("searchfield", STR_NONE),
    Param::with_default("start", INT),
    Param::with_default("page_length", INT),
    Param::with_default("filters", ParamType::Any),
    Param::with_default("filter_fields", STR_NONE),
    Param::with_default("as_dict", BOOL),
    Param::with_default("reference_doctype", STR_NONE),
    Param::with_default("ignore_user_permissions", BOOL),
    Param::with_default("link_fieldname", STR_NONE).keyword_only(),
    Param::with_default("for_link_validation", BOOL).keyword_only(),
    Param::with_default("query_filters_as_dict", BOOL).keyword_only(),
    Param::with_default("keep_order", BOOL).keyword_only(),
];

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(SEARCH_LINK, search_link).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("txt", ParamType::Str),
        Param::with_default("query", STR_NONE),
        Param::with_default("filters", ParamType::Any),
        Param::with_default("page_length", INT),
        Param::with_default("searchfield", STR_NONE),
        Param::with_default("reference_doctype", STR_NONE),
        Param::with_default("ignore_user_permissions", BOOL),
        Param::with_default("link_fieldname", STR_NONE).keyword_only(),
        Param::with_default("start", INT).keyword_only(),
        Param::with_default("include_image", BOOL).keyword_only(),
        Param::with_default("keep_order", BOOL).keyword_only(),
    ]));
    reg.method(MethodSpec::new(SEARCH_WIDGET, search_widget).params(&SEARCH_WIDGET_PARAMS));
    reg.method(
        MethodSpec::new("frappe.desk.search.get_link_title", get_link_title).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("docname", STR_INT),
        ]),
    );
    reg.method(
        MethodSpec::new(VALIDATE_LINK, validate_link_and_fetch)
            .methods(&["GET", "QUERY"])
            .kwargs()
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("docname", STR_INT),
                Param::with_default(
                    "fields_to_fetch",
                    ParamType::Union(&[Atom::ListOf(&[Atom::Str]), Atom::Str, Atom::None]),
                ),
                Param::with_default("query", STR_NONE),
                Param::with_default("filters", ParamType::Any),
            ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_tipe_salah() {
        let args = Args(serde_json::from_value(json!({"filters": 5})).unwrap_or_default());
        let e = check_filters(SEARCH_LINK, "str | dict | list | None", &args).unwrap_err();
        assert_eq!(
            e.message,
            "Argument 'filters' in 'frappe.desk.search.search_link' should be of type 'str | dict | list | \
             None' but got 'int' instead."
        );
        let ok = Args(serde_json::from_value(json!({"filters": [1]})).unwrap_or_default());
        assert!(check_filters(SEARCH_LINK, "x", &ok).is_ok());
    }

    #[test]
    fn nama_dokumen_teks() {
        assert_eq!(name_text(&json!("a")), "a");
        assert_eq!(name_text(&json!(5)), "5");
    }
}
