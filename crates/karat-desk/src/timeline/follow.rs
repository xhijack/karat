//! The whitelisted methods of `frappe/desk/form/document_follow.py` (M5 S14, FR-DESK-7): `update_follow` (the
//! "Follow" menu of the form, `form/toolbar.js` 1048-1066), `follow_document`, `unfollow_document`. The logic is in
//! [`karat_doc::collab::follow`].

use karat_core::{BoxFuture, Ctx, Document, FrappeResult};
use karat_doc::collab::follow;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

const UPDATE_FOLLOW: &str = "frappe.desk.form.document_follow.update_follow";
const FOLLOW_DOCUMENT: &str = "frappe.desk.form.document_follow.follow_document";
const UNFOLLOW_DOCUMENT: &str = "frappe.desk.form.document_follow.unfollow_document";

/// `following: bool | str`.
const BOOL_OR_STR: &[Atom] = &[Atom::Bool, Atom::Str];

/// The text of an argument annotated `str` (`update_follow`, `follow_document`: `ParamType::Str` type validation
/// has already rejected values that are not str, so only a str or an absent argument gets here).
fn arg_text(args: &Args, name: &str) -> String {
    match args.get(name) {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// The Document Follow document from `_follow_document` as the response (`Document.__json__` =
/// `as_dict(no_nulls=True)`).
async fn doc_json(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Json> {
    let metas = karat_doc::Metas::load(ctx, &doc.doctype).await?;
    let d = karat_doc::as_dict(doc, &metas, karat_doc::AsDict { no_nulls: true })?;
    Ok(Json::Object(d))
}

/// The Python truthiness of a `bool | str` value after `sbool`.
fn py_truthy(v: &Json) -> bool {
    match v {
        Json::Bool(b) => *b,
        Json::String(s) => !s.is_empty(),
        Json::Null => false,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::Array(a) => !a.is_empty(),
        Json::Object(o) => !o.is_empty(),
    }
}

/// `update_follow(doctype, doc_name, following)` (12-20): `sbool(following)`; true -> `bool(follow_document(...))`;
/// false -> `unfollow_document(...)`, response `False`.
fn update_follow<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_text(&args, "doctype");
        let doc_name = arg_text(&args, "doc_name");
        let following = crate::rest::sbool(args.get("following").unwrap_or(&Json::Null));
        let user = ctx.user.clone();
        if py_truthy(&following) {
            let doc = follow::follow_document(ctx, &doctype, &doc_name, &user).await?;
            Ok(Some(Json::Bool(doc.is_some())))
        } else {
            follow::unfollow_document(ctx, &doctype, &doc_name, &user).await?;
            Ok(Some(Json::Bool(false)))
        }
    })
}

/// `follow_document(doctype, doc_name)` (23-25): `_follow_document(..., frappe.session.user)`, the response is the
/// document or `False`.
fn follow_document<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_text(&args, "doctype");
        let doc_name = arg_text(&args, "doc_name");
        let user = ctx.user.clone();
        match follow::follow_document(ctx, &doctype, &doc_name, &user).await? {
            Some(doc) => Ok(Some(doc_json(ctx, &doc).await?)),
            None => Ok(Some(Json::Bool(false))),
        }
    })
}

/// A document name that is not str for the text filter `ref_docname` (DEV-46, G2C-1): only autoincrement DocTypes
/// ([`karat_doc::naming::name_comparable`]) and only whole numbers (int, `bool` as 0/1, float without a fraction)
/// whose decimal text equals the stored name; otherwise `None` (the document counts as not followed, without a
/// query).
fn numeric_doc_name(meta: &karat_core::DocMeta, doc_name: &Json) -> Option<String> {
    let value = karat_doc::pyval::from_json(doc_name);
    if !karat_doc::naming::name_comparable(meta, &value) {
        return None;
    }
    match doc_name {
        Json::Bool(b) => Some(i64::from(*b).to_string()),
        Json::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => Some(i.to_string()),
            (None, Some(f)) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 => {
                Some(format!("{}", f as i64))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The `unfollow_document` arguments (no annotations) that may reach the `get_all` filters (DEV-46, G2C-1, K-M5-34
/// option a). Upstream passes the JSON values as they are to `frappe.get_all("Document Follow",
/// filters={"ref_doctype": doctype, "ref_docname": doc_name, ...})`: MariaDB compares a number/`bool` numerically
/// with the text column (`0`/`False` matches almost every name), a list becomes a filter operator
/// (`["like", "%"]`). Karat only accepts a str `doctype` and a str `doc_name`, or a whole number for an
/// autoincrement DocType; otherwise `None` (response `False`, without a query and without a delete).
async fn unfollow_target(ctx: &mut Ctx, args: &Args) -> FrappeResult<Option<(String, String)>> {
    let Some(Json::String(doctype)) = args.get("doctype") else {
        tracing::warn!(
            doctype = ?args.get("doctype"),
            "DEV-46: a doctype that is not a str in unfollow_document is treated as a document that is not followed"
        );
        return Ok(None);
    };
    let doc_name = match args.get("doc_name") {
        Some(Json::String(s)) => Some(s.clone()),
        Some(v @ (Json::Number(_) | Json::Bool(_))) => {
            match karat_meta::get_meta(ctx, doctype).await {
                Ok(meta) => numeric_doc_name(&meta, v),
                Err(karat_meta::MetaError::NotFound { .. }) => None,
                Err(e) => return Err(e.into()),
            }
        }
        _ => None,
    };
    if doc_name.is_none() {
        tracing::warn!(
            doctype,
            doc_name = ?args.get("doc_name"),
            "DEV-46: a doc_name that is not a str in unfollow_document is treated as a document that is not followed"
        );
    }
    Ok(doc_name.map(|n| (doctype.clone(), n)))
}

/// `unfollow_document(doctype, doc_name)` (82-84, no annotations): `True` if a Document Follow was deleted.
/// Arguments that are not str: [`unfollow_target`] (DEV-46).
fn unfollow_document<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let Some((doctype, doc_name)) = unfollow_target(ctx, &args).await? else {
            return Ok(Some(Json::Bool(false)));
        };
        let user = ctx.user.clone();
        let done = follow::unfollow_document(ctx, &doctype, &doc_name, &user).await?;
        Ok(Some(Json::Bool(done)))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(UPDATE_FOLLOW, update_follow).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("doc_name", ParamType::Str),
        Param::required("following", ParamType::Union(BOOL_OR_STR)),
    ]));
    reg.method(MethodSpec::new(FOLLOW_DOCUMENT, follow_document).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("doc_name", ParamType::Str),
    ]));
    reg.method(
        MethodSpec::new(UNFOLLOW_DOCUMENT, unfollow_document).params(&[
            Param::required("doctype", ParamType::Any),
            Param::required("doc_name", ParamType::Any),
        ]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// G2C-1 (DEV-46): whole numbers only for autoincrement DocTypes; `bool` and floats without a fraction as decimal
    /// text; floats with a fraction, lists, and DocTypes with a text `name` are rejected.
    #[test]
    fn numeric_doc_name_dev46() {
        let mut auto = karat_core::DocMeta::new("KT AutoInc");
        auto.set_attr("autoname", karat_core::Value::from("autoincrement"));
        let text = karat_core::DocMeta::new("KT Timeline");
        assert_eq!(numeric_doc_name(&auto, &json!(5)).as_deref(), Some("5"));
        assert_eq!(numeric_doc_name(&auto, &json!(true)).as_deref(), Some("1"));
        assert_eq!(numeric_doc_name(&auto, &json!(false)).as_deref(), Some("0"));
        assert_eq!(numeric_doc_name(&auto, &json!(7.0)).as_deref(), Some("7"));
        assert_eq!(numeric_doc_name(&auto, &json!(7.5)), None);
        assert_eq!(numeric_doc_name(&auto, &json!(["like", "%"])), None);
        for v in [json!(0), json!(false), json!(1.0), json!(["like", "%"])] {
            assert_eq!(numeric_doc_name(&text, &v), None, "{v}");
        }
    }

    #[test]
    fn truthy_after_sbool() {
        assert!(py_truthy(&crate::rest::sbool(&json!("true"))));
        assert!(!py_truthy(&crate::rest::sbool(&json!("0"))));
        assert!(py_truthy(&crate::rest::sbool(&json!("x"))));
        assert!(!py_truthy(&crate::rest::sbool(&json!(""))));
        assert!(!py_truthy(&json!(false)));
    }
}
