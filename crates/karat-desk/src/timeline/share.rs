//! The whitelisted methods of `frappe/share.py` (M5 S14, FR-DESK-7, C1): `add` (21-47), `set_permission` (111-123),
//! `get_users` (163-167). The Share sidebar of the Desk form (`form/sidebar/share.js` 73, 176, 206). The logic is
//! in [`karat_doc::share`].
//!
//! DEV-46 (U5 K1, extended in S14): a `name` that is not str on a DocType with a text `name` (`name: str | int` in
//! pydantic gives an int) is treated as a document that does not exist (`<DocType> <name> not found`) before any
//! query.

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use karat_doc::share::{self, SharePerms};
use karat_http::registry::Atom;
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Map, Value as Json};

const ADD: &str = "frappe.share.add";
const SET_PERMISSION: &str = "frappe.share.set_permission";
const GET_USERS: &str = "frappe.share.get_users";

/// `str | bool | int`.
const STR_BOOL_INT: &[Atom] = &[Atom::Str, Atom::Bool, Atom::Int];
/// `str | None`.
const STR_OR_NONE: &[Atom] = &[Atom::Str, Atom::None];

/// The parameters that `add` declares (the rest goes into `**kwargs`).
const ADD_PARAMS: [&str; 9] = [
    "doctype", "name", "user", "read", "write", "submit", "share", "everyone", "notify",
];

fn arg_str(args: &Args, name: &str) -> String {
    match args.get(name) {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// `cint(args[name])`, the default `default` if it is not sent.
fn arg_cint(args: &Args, name: &str, default: i64) -> i64 {
    args.get(name).map_or(default, karat_core::pystr::cint)
}

/// `name: str | int` as a Python value.
fn arg_name(args: &Args) -> Value {
    match args.get("name") {
        Some(Json::Number(n)) => n.as_i64().map_or(Value::Null, Value::Int),
        Some(Json::String(s)) => Value::from(s.as_str()),
        _ => Value::Null,
    }
}

/// DEV-46: a name that is not str on a DocType with a text `name` = the document does not exist.
async fn check_name(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !karat_doc::naming::name_comparable(&meta, name) {
        tracing::warn!(
            doctype,
            name = ?name,
            "DEV-46: a name that is not a str on a DocType with a text name is treated as a missing document (frappe.share)"
        );
        return Err(karat_doc::load::not_found(
            ctx,
            doctype,
            &karat_doc::pyval::cstr(name),
        ));
    }
    Ok(())
}

/// `None` or a DocShare as the response (`Document.__json__` = `as_dict(no_nulls=True)`).
fn share_json(st: Option<&karat_doc::DocState>) -> FrappeResult<Option<Json>> {
    match st {
        None => Ok(None),
        Some(st) => Ok(Some(Json::Object(karat_doc::as_dict(
            &st.doc,
            &st.metas,
            karat_doc::AsDict { no_nulls: true },
        )?))),
    }
}

/// `add(doctype, name, user=None, read=1, write=0, submit=0, share=0, everyone=0, notify=0, **kwargs)`.
fn add<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let name = arg_name(&args);
        let user = args.get("user").and_then(Json::as_str).map(str::to_owned);
        share::validate_user_access(ctx, user.as_deref(), "User").await?;
        check_name(ctx, &doctype, &name).await?;
        let mut perms = SharePerms {
            write: arg_cint(&args, "write", 0),
            submit: arg_cint(&args, "submit", 0),
            share: arg_cint(&args, "share", 0),
            everyone: arg_cint(&args, "everyone", 0),
            notify: arg_cint(&args, "notify", 0),
            custom: Vec::new(),
        };
        let all: Map<String, Json> = args.clone().into_map();
        for (k, v) in &all {
            if !ADD_PARAMS.contains(&k.as_str()) {
                perms.custom.push((k.clone(), karat_core::pystr::cint(v)));
            }
        }
        let st =
            share::add_docshare_with(ctx, &doctype, &name, user.as_deref(), &perms, false).await?;
        share_json(Some(&st))
    })
}

/// `set_permission(doctype, name, user, permission_to, value=1, everyone=0)`.
fn set_permission<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let name = arg_name(&args);
        let user = args.get("user").and_then(Json::as_str).map(str::to_owned);
        let permission_to = arg_str(&args, "permission_to");
        let value = args.get("value").cloned().unwrap_or(Json::from(1));
        let everyone = arg_cint(&args, "everyone", 0);
        if karat_core::pystr::cint(&value) != 0 {
            share::validate_user_access(ctx, user.as_deref(), "User").await?;
        }
        check_name(ctx, &doctype, &name).await?;
        let st = share::set_docshare_permission(
            ctx,
            &doctype,
            &name,
            user.as_deref(),
            &permission_to,
            &value,
            everyone,
            false,
        )
        .await?;
        share_json(st.as_ref())
    })
}

/// `get_users(doctype, name)`: `frappe.get_lazy_doc(doctype, name)` without a permission check (missing = 404, K-5
/// replicated), then `_get_users(doc)`: without read `[]`, otherwise all DocShare rows (`fields=["*"]`).
fn get_users<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = arg_str(&args, "doctype");
        let name = arg_str(&args, "name");
        let doc = karat_perm::check::load_doc(ctx, &doctype, &name).await?;
        let rows = karat_perm::share::get_users(ctx, &doc).await?;
        Ok(Some(Json::Array(
            rows.into_iter()
                .map(|r| Json::Object(row_json(&r)))
                .collect(),
        )))
    })
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(ADD, add)
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", ParamType::StrOrInt),
                Param::with_default("user", ParamType::Union(STR_OR_NONE)),
                Param::with_default("read", ParamType::Union(STR_BOOL_INT)),
                Param::with_default("write", ParamType::Union(STR_BOOL_INT)),
                Param::with_default("submit", ParamType::Union(STR_BOOL_INT)),
                Param::with_default("share", ParamType::Union(STR_BOOL_INT)),
                Param::with_default("everyone", ParamType::Union(STR_BOOL_INT)),
                Param::with_default("notify", ParamType::Union(STR_BOOL_INT)),
            ])
            .kwargs(),
    );
    reg.method(MethodSpec::new(SET_PERMISSION, set_permission).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("name", ParamType::StrOrInt),
        Param::required("user", ParamType::Union(STR_OR_NONE)),
        Param::required("permission_to", ParamType::Str),
        Param::with_default("value", ParamType::Union(STR_BOOL_INT)),
        Param::with_default("everyone", ParamType::Union(STR_BOOL_INT)),
    ]));
    reg.method(MethodSpec::new(GET_USERS, get_users).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("name", ParamType::Str),
    ]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_names() {
        let mut m = Map::new();
        m.insert("name".into(), Json::from(0));
        assert_eq!(arg_name(&Args(m.clone())), Value::Int(0));
        m.insert("name".into(), Json::from("x"));
        assert_eq!(arg_name(&Args(m)), Value::from("x"));
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]

        use super::super::*;
        use karat_core::{ExcType, RequestHead, SystemClock};
        use std::path::PathBuf;
        use std::sync::Arc;

        async fn ctx() -> Option<Ctx> {
            let sites = std::env::var("KARAT_TEST_SITES").ok()?;
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/frappe.share.set_permission", &[]),
                Arc::new(SystemClock),
                ss,
            );
            ctx.set_user("Administrator", Some("System User".into()));
            Some(ctx)
        }

        fn args(pairs: &[(&str, Json)]) -> Args {
            Args(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
            )
        }

        async fn share_rows(ctx: &mut Ctx, share_name: &str) -> usize {
            karat_db::sql(
                &mut ctx.db,
                "SELECT `name` FROM `tabDocShare` WHERE `share_doctype` = 'KT Owned' AND `share_name` = ?",
                &[Value::from(share_name)],
            )
            .await
            .unwrap()
            .len()
        }

        /// DEV-46 (extended in S14): an int `name` on a DocType with a text `name` = the document does not exist, no
        /// effect on the seed DocShare. The test transaction is rolled back when `Ctx` is dropped.
        #[tokio::test]
        async fn dev46_int_name_has_no_effect() {
            let Some(mut ctx) = ctx().await else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let before = share_rows(&mut ctx, "kto-admin-4").await;
            assert!(before >= 1, "seed DocShare kto-admin-4");
            let a = args(&[
                ("doctype", Json::from("KT Owned")),
                ("name", Json::from(0)),
                ("user", Json::from("user_limited@example.com")),
                ("permission_to", Json::from("read")),
                ("value", Json::from(0)),
            ]);
            let err = set_permission(&mut ctx, a).await.unwrap_err();
            assert_eq!(err.exc, ExcType::DoesNotExistError, "{err:?}");
            assert_eq!(share_rows(&mut ctx, "kto-admin-4").await, before);
            let a = args(&[
                ("doctype", Json::from("KT Owned")),
                ("name", Json::from(0)),
                ("user", Json::from("user_perm@example.com")),
            ]);
            let err = add(&mut ctx, a).await.unwrap_err();
            assert_eq!(err.exc, ExcType::DoesNotExistError, "{err:?}");
            assert_eq!(share_rows(&mut ctx, "0").await, 0);
        }
    }
}
