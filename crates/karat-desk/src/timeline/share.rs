//! `frappe/share.py` method whitelisted (M5 S14, FR-DESK-7, C1): `add` (21-47), `set_permission` (111-123),
//! `get_users` (163-167). Sidebar Share form Desk (`form/sidebar/share.js` 73, 176, 206). Logika di
//! [`karat_doc::share`].
//!
//! DEV-46 (U5 K1, perluasan S14): `name` bukan str pada DocType ber-`name` teks (`name: str | int` pydantic memberi
//! int) diperlakukan sebagai dokumen yang tidak ada (`<DocType> <name> not found`) sebelum query apa pun. Upstream
//! mengikat angka sehingga MariaDB membandingkan `share_name`/`name` secara numerik: `has_permission(doc=0)` memeriksa
//! dokumen pertama yang cocok, lalu `set_permission` dengan `value` 0 bisa memuat dan menghapus DocShare dokumen lain.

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

/// Parameter yang dideklarasikan `add` (selebihnya masuk `**kwargs`).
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

/// `cint(args[name])`, bawaan `default` bila tidak dikirim.
fn arg_cint(args: &Args, name: &str, default: i64) -> i64 {
    args.get(name).map_or(default, karat_core::pystr::cint)
}

/// `name: str | int` sebagai nilai Python.
fn arg_name(args: &Args) -> Value {
    match args.get("name") {
        Some(Json::Number(n)) => n.as_i64().map_or(Value::Null, Value::Int),
        Some(Json::String(s)) => Value::from(s.as_str()),
        _ => Value::Null,
    }
}

/// DEV-46: nama bukan str pada DocType ber-`name` teks = dokumen tidak ada.
async fn check_name(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if !karat_doc::naming::name_comparable(&meta, name) {
        tracing::warn!(
            doctype,
            name = ?name,
            "DEV-46: nama bukan str pada DocType ber-name teks diperlakukan sebagai dokumen tidak ada (frappe.share)"
        );
        return Err(karat_doc::load::not_found(
            ctx,
            doctype,
            &karat_doc::pyval::cstr(name),
        ));
    }
    Ok(())
}

/// `None` atau DocShare sebagai respons (`Document.__json__` = `as_dict(no_nulls=True)`).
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

/// `get_users(doctype, name)`: `frappe.get_lazy_doc(doctype, name)` tanpa cek izin (tidak ada = 404, K-5 ditiru),
/// lalu `_get_users(doc)`: tanpa read `[]`, selain itu semua baris DocShare (`fields=["*"]`).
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
    fn nama_python() {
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

        /// DEV-46 (perluasan S14): `name` int pada DocType ber-`name` teks = dokumen tidak ada, tanpa efek. Upstream
        /// `set_permission` KT Owned `0` user_limited `read` 0 mencocokkan `share_name = 0` secara numerik lalu
        /// menghapus DocShare seed `kto-admin-4` (`24iajkta13`). Transaksi uji di-rollback saat `Ctx` di-drop.
        #[tokio::test]
        async fn dev46_nama_int_tanpa_efek() {
            let Some(mut ctx) = ctx().await else {
                eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
