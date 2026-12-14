//! `frappe/desk/form/document_follow.py` method whitelisted (M5 S14, FR-DESK-7): `update_follow` (menu "Follow"
//! form, `form/toolbar.js` 1048-1066), `follow_document`, `unfollow_document`. Logika di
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

/// Teks argumen apa adanya (`str(x)` untuk nilai bukan string dari parameter tanpa anotasi).
fn arg_text(args: &Args, name: &str) -> String {
    match args.get(name) {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Dokumen Document Follow hasil `_follow_document` sebagai respons (`Document.__json__` = `as_dict(no_nulls=True)`).
async fn doc_json(ctx: &mut Ctx, doc: &Document) -> FrappeResult<Json> {
    let metas = karat_doc::Metas::load(ctx, &doc.doctype).await?;
    let d = karat_doc::as_dict(doc, &metas, karat_doc::AsDict { no_nulls: true })?;
    Ok(Json::Object(d))
}

/// Truthiness Python nilai `bool | str` sesudah `sbool`.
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

/// `update_follow(doctype, doc_name, following)` (12-20): `sbool(following)`; benar -> `bool(follow_document(...))`;
/// salah -> `unfollow_document(...)`, respons `False`.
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

/// `follow_document(doctype, doc_name)` (23-25): `_follow_document(..., frappe.session.user)`, respons dokumen atau
/// `False`.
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

/// `unfollow_document(doctype, doc_name)` (82-84, tanpa anotasi): `True` bila Document Follow dihapus.
fn unfollow_document<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_text(&args, "doctype");
        let doc_name = arg_text(&args, "doc_name");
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
    reg.method(
        MethodSpec::new(FOLLOW_DOCUMENT, follow_document).params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("doc_name", ParamType::Str),
        ]),
    );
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

    #[test]
    fn truthy_sesudah_sbool() {
        assert!(py_truthy(&crate::rest::sbool(&json!("true"))));
        assert!(!py_truthy(&crate::rest::sbool(&json!("0"))));
        assert!(py_truthy(&crate::rest::sbool(&json!("x"))));
        assert!(!py_truthy(&crate::rest::sbool(&json!(""))));
        assert!(!py_truthy(&json!(false)));
    }
}
