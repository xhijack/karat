//! `frappe/desk/like.py:toggle_like` method whitelisted (M5 S19, FR-DESK-7, `docs/m5/timeline.md` 2.6, T-4). Logika
//! di [`karat_doc::like`].

use karat_core::{BoxFuture, Ctx};
use karat_doc::like::LikeAdd;
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::Value as Json;

const TOGGLE_LIKE: &str = "frappe.desk.like.toggle_like";

/// `add: str | bool = False`.
const STR_OR_BOOL: &[Atom] = &[Atom::Str, Atom::Bool];

/// Nilai `add` sesudah validasi pydantic (absen = `False`).
fn like_add(v: Option<&Json>) -> LikeAdd {
    match v {
        Some(Json::String(s)) => LikeAdd::Str(s.clone()),
        Some(Json::Bool(b)) => LikeAdd::Bool(*b),
        _ => LikeAdd::Bool(false),
    }
}

/// `toggle_like(doctype, name, add=False)`: respons `{}`.
fn toggle_like<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.str("name").unwrap_or_default().to_owned();
        let add = like_add(args.get("add"));
        karat_doc::like::toggle_like(ctx, &doctype, &name, &add).await?;
        Ok(None)
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(TOGGLE_LIKE, toggle_like).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("name", ParamType::Str),
        Param::with_default("add", ParamType::Union(STR_OR_BOOL)),
    ]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nilai_add() {
        assert!(like_add(Some(&json!("Yes"))).is_yes());
        assert!(!like_add(Some(&json!(true))).is_yes());
        assert!(!like_add(Some(&json!("yes"))).is_yes());
        assert!(!like_add(None).is_yes());
    }
}
