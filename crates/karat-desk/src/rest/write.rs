//! REST tulis (FR-API-1/2 jalur tulis, M3 S13, docs/m3/writeapi.md 2.3-2.4): `create_doc`, `update_doc`,
//! `delete_doc` `frappe/api/v1.py` dan `frappe/api/v2.py`, serta `get_request_form_data` v1.
//!
//! v1 membaca body lewat [`get_request_form_data`] (body mentah bila `form_dict.data` None, `frappe.parse_json`,
//! `ValueError` -> `form_dict`), jadi hasilnya bisa objek Python apa pun; operasi dict (`pop`, `in`, `del`,
//! `Document.update`) pada tipe lain gagal dengan pesan Python 3.14 yang sama ([`DictOps`]). v2 memakai
//! `frappe.form_dict` apa adanya. Respons dibangun dari dokumen di memori (M3-D10): v1 `as_dict(no_nulls=True)`,
//! v2 `as_dict()` dengan null.

use crate::client_write::{copy_read_dict, masked_as_dict};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_doc::ops::{self, NewDoc};
use karat_doc::{AsDict, DocState, lifecycle, pyval};
use karat_http::{ApiArgs, MethodResult};
use serde_json::{Map, Value as Json};

fn path_arg(args: &ApiArgs, name: &str) -> String {
    args.get(name).unwrap_or_default().to_owned()
}

/// Objek Python hasil `get_request_form_data()`.
#[derive(Debug, Clone, PartialEq)]
pub enum FormData {
    /// Hasil `orjson.loads`/`frappe.form_dict` (dict, list, str, angka, bool, None).
    Json(Json),
    /// Body yang bukan UTF-8 sah: `frappe.safe_decode` mengembalikan `bytes` apa adanya.
    Bytes,
}

impl FormData {
    /// `type(x).__name__`.
    pub fn type_name(&self) -> &'static str {
        match self {
            FormData::Json(j) => py::type_name(j),
            FormData::Bytes => "bytes",
        }
    }
}

/// `api/v1.py:get_request_form_data()`: `frappe.form_dict.data` bila bukan None, selain itu
/// `frappe.safe_decode(frappe.request.get_data())`; lalu `frappe.parse_json` (teks -> `orjson.loads`; `ValueError`
/// -> `frappe.form_dict`).
pub fn get_request_form_data(ctx: &Ctx) -> FormData {
    let data = match ctx.form_dict.get("data") {
        None | Some(Json::Null) => match std::str::from_utf8(karat_http::request_body(ctx)) {
            Ok(s) => Json::String(s.to_owned()),
            Err(_) => return FormData::Bytes,
        },
        Some(v) => v.clone(),
    };
    match data {
        Json::String(s) => match karat_core::json::orjson_loads(&s) {
            Ok(v) => FormData::Json(v),
            // `orjson.JSONDecodeError` (subkelas `ValueError`), termasuk teks kosong.
            Err(_) => FormData::Json(Json::Object(ctx.form_dict.clone())),
        },
        other => FormData::Json(other),
    }
}

/// Operasi dict `create_doc`/`update_doc` v1 atas hasil [`get_request_form_data`].
pub trait DictOps {
    /// `data.pop("doctype", None)` lalu dict-nya.
    fn pop_doctype(self) -> FrappeResult<Map<String, Json>>;
    /// `if "flags" in data: del data["flags"]`, lalu dict yang diteruskan ke `doc.update(data)` (`d.items()`).
    fn without_flags(self) -> FrappeResult<Map<String, Json>>;
}

impl DictOps for FormData {
    fn pop_doctype(self) -> FrappeResult<Map<String, Json>> {
        match self {
            FormData::Json(Json::Object(mut m)) => {
                m.shift_remove("doctype");
                Ok(m)
            }
            FormData::Json(Json::Array(_)) => Err(FrappeError::new(
                ExcType::TypeError,
                "pop expected at most 1 argument, got 2",
            )),
            other => Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{}' object has no attribute 'pop'", other.type_name()),
            )),
        }
    }

    fn without_flags(self) -> FrappeResult<Map<String, Json>> {
        let t = self.type_name();
        let has_flags = match &self {
            FormData::Json(Json::Object(m)) => m.contains_key("flags"),
            FormData::Json(Json::Array(items)) => items.iter().any(|v| v.as_str() == Some("flags")),
            FormData::Json(Json::String(s)) => s.contains("flags"),
            FormData::Json(_) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("argument of type '{t}' is not a container or iterable"),
                ));
            }
            FormData::Bytes => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "a bytes-like object is required, not 'str'",
                ));
            }
        };
        match self {
            FormData::Json(Json::Object(mut m)) => {
                m.shift_remove("flags");
                Ok(m)
            }
            FormData::Json(Json::Array(_)) if has_flags => Err(FrappeError::new(
                ExcType::TypeError,
                "list indices must be integers or slices, not str",
            )),
            FormData::Json(Json::String(_)) if has_flags => Err(FrappeError::new(
                ExcType::TypeError,
                "'str' object does not support item deletion",
            )),
            _ => Err(FrappeError::new(
                ExcType::AttributeError,
                format!("'{t}' object has no attribute 'items'"),
            )),
        }
    }
}

/// `doc.flags.name_set = True` pada `frappe._dict` (`api/v2.py:create_doc` dengan `as_dict` truthy): `doc.flags` =
/// `dict.get("flags")` (None bila body tidak membawa `flags`), dan nilai bawaan Python mana pun (None, dict, str, int,
/// list) tidak punya `__dict__` (temuan review L3-06, K22).
fn name_set_on_dict_error(flags: Option<&Json>) -> FrappeError {
    let t = flags.map_or("NoneType", karat_db::query::py::type_name);
    FrappeError::new(
        ExcType::AttributeError,
        format!(
            "'{t}' object has no attribute 'name_set' and no __dict__ for setting new attributes"
        ),
    )
}

/// `frappe.new_doc(doctype, **data).insert()`: `as_dict` truthy membuat `.insert` dibaca dari `frappe._dict`. v2
/// (`name_set`) menyetel `doc.flags.name_set` lebih dulu, di antara `new_doc` dan `insert`.
async fn new_and_insert(
    ctx: &mut Ctx,
    doctype: &str,
    data: Map<String, Json>,
    name_set: bool,
) -> FrappeResult<DocState> {
    let insert_attr = data.get("insert").cloned();
    let flags_attr = data.get("flags").cloned();
    match ops::new_doc_with(ctx, doctype, data).await? {
        NewDoc::AsDict if name_set => Err(name_set_on_dict_error(flags_attr.as_ref())),
        NewDoc::AsDict => Err(ops::not_callable(insert_attr.as_ref())),
        NewDoc::Doc(mut st) => {
            if name_set {
                st.flags.name_set = true;
            }
            st.mark_client_keys(true);
            st.shadow_tail = karat_doc::shadow::Tail::CopyAsDict;
            st.email_frames = karat_doc::validators::EmailFrames::RestCreate;
            lifecycle::insert(ctx, &mut st).await?;
            Ok(st)
        }
    }
}

/// `frappe.get_doc(doc.parenttype, doc.parent).save()` setelah update dokumen child (`update_doc` v1/v2).
async fn save_parent_of_child(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(parenttype) = st
        .doc
        .get("parenttype")
        .filter(|v| pyval::truthy(v))
        .cloned()
    else {
        return Ok(());
    };
    let parent = st.doc.get("parent").cloned().unwrap_or(Value::Null);
    let doctype = match &parenttype {
        Value::Str(s) => s.clone(),
        Value::Json(Json::Object(_)) => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "get_doc_from_dict() takes 1 positional argument but 2 were given",
            ));
        }
        _ => {
            return Err(FrappeError::new(
                ExcType::ValueError,
                "First non keyword argument must be a string or dict",
            ));
        }
    };
    let name = match &parent {
        Value::Str(s) => Json::String(s.clone()),
        Value::Int(i) => Json::from(*i),
        Value::Null => Json::Null,
        other => {
            // STUB S-HTTP-21: `frappe.get_doc(parenttype, parent)` dengan `parent` bukan str/int/None (tepi FR-API-1).
            return Err(FrappeError::not_implemented(format!(
                "get_doc induk dengan parent bertipe {}",
                pyval::py_type_name(other)
            )));
        }
    };
    let loaded = super::get_doc(ctx, &doctype, super::DocTarget::Name(name)).await?;
    let mut parent_st = DocState::from_loaded(loaded.doc, loaded.metas);
    lifecycle::save(ctx, &mut parent_st).await
}

/// `api/v1.py:create_doc(doctype)`.
pub fn create_v1<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let data = get_request_form_data(ctx).pop_doctype()?;
        let st = new_and_insert(ctx, &doctype, data, false).await?;
        let d = copy_read_dict(ctx, &st, AsDict { no_nulls: true }).await?;
        Ok(Some(Json::Object(d)))
    })
}

/// `api/v1.py:update_doc(doctype, name)`.
pub fn update_v1<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let data = get_request_form_data(ctx);
        let mut st = ops::get_doc_for_update(ctx, &doctype, &Json::String(name)).await?;
        lifecycle::check_permission(ctx, &st, "write").await?;
        let data = data.without_flags()?;
        st.update(ctx, &data).await?;
        st.mark_client_keys(false);
        st.shadow_tail = karat_doc::shadow::Tail::CopyAsDict;
        st.email_frames = karat_doc::validators::EmailFrames::RestUpdate;
        lifecycle::save(ctx, &mut st).await?;
        save_parent_of_child(ctx, &st).await?;
        let d = copy_read_dict(ctx, &st, AsDict { no_nulls: true }).await?;
        Ok(Some(Json::Object(d)))
    })
}

/// `(name := data.get("name")) and isinstance(name, str | int)` (`bool` adalah `int`).
fn v2_name_set(data: &Map<String, Json>) -> bool {
    match data.get("name") {
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => !n.is_f64() && py::truthy(&Json::Number(n.clone())),
        _ => false,
    }
}

/// `api/v2.py:create_doc(doctype)`.
pub fn create_v2<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        ctx.form_dict.shift_remove("doctype");
        let data = ctx.form_dict.clone();
        let name_set = v2_name_set(&data);
        let st = new_and_insert(ctx, &doctype, data, name_set).await?;
        let d = copy_read_dict(ctx, &st, AsDict::default()).await?;
        Ok(Some(Json::Object(d)))
    })
}

/// `api/v2.py:update_doc(doctype, name)`.
pub fn update_v2<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let mut st = ops::get_doc_for_update(ctx, &doctype, &Json::String(name)).await?;
        lifecycle::check_permission(ctx, &st, "write").await?;
        ctx.form_dict.shift_remove("flags");
        let data = ctx.form_dict.clone();
        st.update(ctx, &data).await?;
        st.mark_client_keys(false);
        st.shadow_tail = karat_doc::shadow::Tail::ApplyAsDict;
        st.email_frames = karat_doc::validators::EmailFrames::RestUpdate;
        lifecycle::save(ctx, &mut st).await?;
        // `doc.apply_fieldlevel_read_permissions()` lalu `doc.as_dict()` (temuan review L1a-41).
        karat_doc::shadow::reach(&st, "as_dict")?;
        let masked =
            karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut st.doc).await?;
        save_parent_of_child(ctx, &st).await?;
        let d = masked_as_dict(&st.doc, &st.metas, &masked, AsDict::default())?;
        Ok(Some(Json::Object(d)))
    })
}

/// `api/v1.py:delete_doc(doctype, name)`: `frappe.delete_doc(doctype, name, ignore_missing=False)` ("TODO: child doc
/// handling": baris child dihapus langsung tanpa menyimpan induk), lalu 202 `"ok"`.
pub fn delete_v1<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        let opts = karat_doc::delete::DeleteOpts {
            ignore_missing: false,
            ..Default::default()
        };
        karat_doc::delete::delete_doc(ctx, &doctype, &Value::from(name), &opts).await?;
        ctx.http_status_code = Some(202);
        Ok(Some(Json::String("ok".into())))
    })
}

/// `api/v2.py:delete_doc(doctype, name)`: `frappe.client.delete_doc(doctype, name)` (baris child lewat induknya), lalu
/// 202 `"ok"`.
pub fn delete_v2<'a>(ctx: &'a mut Ctx, args: ApiArgs) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = path_arg(&args, "doctype");
        let name = path_arg(&args, "name");
        crate::client_write::delete_doc(ctx, &doctype, &Json::String(name)).await?;
        ctx.http_status_code = Some(202);
        Ok(Some(Json::String("ok".into())))
    })
}

pub fn register(reg: &mut karat_http::Registry) {
    use karat_http::Endpoint;
    reg.api_endpoint(Endpoint::V1Create, create_v1);
    reg.api_endpoint(Endpoint::V1Update, update_v1);
    reg.api_endpoint(Endpoint::V1Delete, delete_v1);
    reg.api_endpoint(Endpoint::V2Create, create_v2);
    reg.api_endpoint(Endpoint::V2Update, update_v2);
    reg.api_endpoint(Endpoint::V2Delete, delete_v2);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fd(v: Json) -> FormData {
        FormData::Json(v)
    }

    /// Pesan Python 3.14.8 container oracle (`v.name_set = True`), lihat `write/api/review_v2_as_dict_name`.
    #[test]
    fn name_set_pada_dict_v2() {
        let line = |v: Option<Json>| name_set_on_dict_error(v.as_ref()).exception_line();
        let want = |t: &str| {
            format!(
                "AttributeError: '{t}' object has no attribute 'name_set' and no __dict__ for setting new attributes"
            )
        };
        assert_eq!(line(None), want("NoneType"));
        assert_eq!(line(Some(Json::Null)), want("NoneType"));
        assert_eq!(line(Some(json!({}))), want("dict"));
        assert_eq!(line(Some(json!("x"))), want("str"));
        assert_eq!(line(Some(json!(5))), want("int"));
        assert_eq!(line(Some(json!(1.5))), want("float"));
        assert_eq!(line(Some(json!(true))), want("bool"));
        assert_eq!(line(Some(json!([1]))), want("list"));
    }

    #[test]
    fn pop_doctype_seperti_python() {
        let m = fd(json!({"doctype": "x", "title": "a"}))
            .pop_doctype()
            .unwrap();
        assert_eq!(Json::Object(m), json!({"title": "a"}));
        let e = fd(json!([{"title": "a"}])).pop_doctype().unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::TypeError, "pop expected at most 1 argument, got 2")
        );
        for (v, t) in [
            (json!("x"), "str"),
            (json!(12), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!(null), "NoneType"),
        ] {
            let e = fd(v).pop_doctype().unwrap_err();
            assert_eq!(e.exc, ExcType::AttributeError);
            assert_eq!(e.message, format!("'{t}' object has no attribute 'pop'"));
        }
        let e = FormData::Bytes.pop_doctype().unwrap_err();
        assert_eq!(e.message, "'bytes' object has no attribute 'pop'");
    }

    #[test]
    fn without_flags_seperti_python() {
        let m = fd(json!({"flags": {"a": 1}, "qty": 2}))
            .without_flags()
            .unwrap();
        assert_eq!(Json::Object(m), json!({"qty": 2}));
        let cases = [
            (
                fd(json!([{"qty": 1}])),
                ExcType::AttributeError,
                "'list' object has no attribute 'items'",
            ),
            (
                fd(json!(["flags"])),
                ExcType::TypeError,
                "list indices must be integers or slices, not str",
            ),
            (
                fd(json!("flags")),
                ExcType::TypeError,
                "'str' object does not support item deletion",
            ),
            (
                fd(json!("abc")),
                ExcType::AttributeError,
                "'str' object has no attribute 'items'",
            ),
            (
                fd(json!(12)),
                ExcType::TypeError,
                "argument of type 'int' is not a container or iterable",
            ),
            (
                fd(json!(null)),
                ExcType::TypeError,
                "argument of type 'NoneType' is not a container or iterable",
            ),
            (
                fd(json!(false)),
                ExcType::TypeError,
                "argument of type 'bool' is not a container or iterable",
            ),
            (
                FormData::Bytes,
                ExcType::TypeError,
                "a bytes-like object is required, not 'str'",
            ),
        ];
        for (data, exc, msg) in cases {
            let e = data.without_flags().unwrap_err();
            assert_eq!((e.exc, e.message.as_str()), (exc, msg));
        }
    }

    #[test]
    fn name_set_v2() {
        let m = |v: Json| {
            let mut m = Map::new();
            m.insert("name".into(), v);
            m
        };
        assert!(v2_name_set(&m(json!("x"))));
        assert!(v2_name_set(&m(json!(5))));
        assert!(v2_name_set(&m(json!(true))));
        assert!(!v2_name_set(&m(json!(false))));
        assert!(!v2_name_set(&m(json!(0))));
        assert!(!v2_name_set(&m(json!(""))));
        assert!(!v2_name_set(&m(json!(1.5))));
        assert!(!v2_name_set(&m(json!(null))));
        assert!(!v2_name_set(&m(json!(["x"]))));
        assert!(!v2_name_set(&Map::new()));
    }
}
