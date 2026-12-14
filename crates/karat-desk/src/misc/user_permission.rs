//! `frappe/core/doctype/user_permission/user_permission.py:get_current_user_permissions` (FR-PERM-3,
//! docs/m2/perm.md 2.6): User Permission session user sebagai dict per DocType. Dipakai Desk
//! (`frappe.defaults.load_user_permission_from_boot` fallback, list view "Restrictions") dan menjadi jalur difftest
//! untuk struktur boot `user.user_permissions` (boot non-Administrator sendiri berjalan sejak S6b, M4-D6).
//!
//! M5 S15 (FR-DESK-9, docs/m5/users.md 2.6): endpoint baca dialog User Permission `get_user_permission_list` dan
//! `check_applicable_doc_perm` (keduanya `only_for("System Manager")`).

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, Value};
use karat_db::query::{ExecuteArgs, run_list};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

/// Path method.
pub const METHOD: &str =
    "frappe.core.doctype.user_permission.user_permission.get_current_user_permissions";

/// `@frappe.whitelist() def get_current_user_permissions()`: `get_user_permissions(frappe.session.user)`
/// (Administrator dan Guest `{}`; turunan nested set ber-bool).
fn get_current_user_permissions<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = ctx.user.clone();
        let up = karat_perm::get_user_permissions(ctx, &user).await?;
        Ok(Some(up.to_json()))
    })
}

/// Prefix path modul `user_permission.py`.
const UP_PY: &str = "frappe.core.doctype.user_permission.user_permission";

/// `get_user_permission_list(allow: str, txt: str | None = None, start: int = 0, page_length: int = 50)` (M5 S15,
/// `user_permission.py` 251-287): `only_for("System Manager")`, User Permission `allow` LEFT JOIN User (`full_name`,
/// `user_image`), `txt` LIKE ke `user`/`full_name`/`for_value`/`applicable_for`, urut `modified desc, name desc`,
/// `limit(cint(page_length))` dan `offset(cint(start))` pypika (LIMIT 0 tetap ditulis; OFFSET hanya bila truthy).
fn get_user_permission_list<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let allow = args.str("allow").unwrap_or_default().to_owned();
        let txt = args.str("txt").unwrap_or_default().to_owned();
        let start = args.int("start").unwrap_or(0);
        let page_length = args.int("page_length").unwrap_or(50);
        let mut sql = String::from(
            "SELECT `tabUser Permission`.`name`, `tabUser Permission`.`user`, `tabUser Permission`.`for_value`, \
             `tabUser Permission`.`applicable_for`, `tabUser Permission`.`apply_to_all_doctypes`, \
             `tabUser`.`full_name`, `tabUser`.`user_image` FROM `tabUser Permission` \
             LEFT JOIN `tabUser` ON `tabUser Permission`.`user` = `tabUser`.`name` \
             WHERE `tabUser Permission`.`allow` = ?",
        );
        let mut params = vec![Value::from(allow.as_str())];
        if !txt.is_empty() {
            let like = format!("%{txt}%");
            sql.push_str(
                " AND (`tabUser Permission`.`user` LIKE ? OR `tabUser`.`full_name` LIKE ? \
                 OR `tabUser Permission`.`for_value` LIKE ? OR `tabUser Permission`.`applicable_for` LIKE ?)",
            );
            for _ in 0..4 {
                params.push(Value::from(like.as_str()));
            }
        }
        sql.push_str(
            " ORDER BY `tabUser Permission`.`modified` DESC, `tabUser Permission`.`name` DESC LIMIT ?",
        );
        params.push(Value::Int(page_length));
        if start != 0 {
            sql.push_str(" OFFSET ?");
            params.push(Value::Int(start));
        }
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        Ok(Some(Json::Array(
            rows.iter().map(|r| Json::Object(row_json(r))).collect(),
        )))
    })
}

/// `check_applicable_doc_perm(user: str, doctype: str, docname: str | int)` (M5 S15, `user_permission.py`
/// 201-231): `only_for`; ada User Permission `apply_to_all_doctypes` untuk nilai itu -> kunci
/// `linked_with.get_linked_doctypes(doctype)`, selain itu `applicable_for` setiap baris yang cocok.
fn check_applicable_doc_perm<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let user = args.get("user").cloned().unwrap_or(Json::Null);
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        let a = ExecuteArgs::new()
            .set("fields", json!(["name"]))
            .set(
                "filters",
                json!({ "user": user, "allow": doctype, "for_value": docname, "apply_to_all_doctypes": 1 }),
            )
            .set("limit", json!(1));
        let exists = !run_list(&mut CtxEnv::new(ctx), "User Permission", a)
            .await?
            .is_empty();
        if exists {
            let map =
                crate::form::linked_with::get_linked_doctypes_map(ctx, &doctype, false).await?;
            return Ok(Some(Json::Array(
                map.keys().cloned().map(Json::String).collect(),
            )));
        }
        let a = ExecuteArgs::new()
            .set("fields", json!(["applicable_for"]))
            .set(
                "filters",
                json!({ "user": user, "allow": doctype, "for_value": docname }),
            );
        let rows = run_list(&mut CtxEnv::new(ctx), "User Permission", a).await?;
        Ok(Some(Json::Array(
            rows.iter()
                .map(|r| r.get("applicable_for").map_or(Json::Null, Value::to_json))
                .collect(),
        )))
    })
}

pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist()` tanpa batasan method HTTP; tanpa parameter.
    reg.method(MethodSpec::new(METHOD, get_current_user_permissions));
    reg.method(
        MethodSpec::new(
            &format!("{UP_PY}.get_user_permission_list"),
            get_user_permission_list,
        )
        .params(&[
            Param::required("allow", ParamType::Str),
            Param::optional("txt", ParamType::Str),
            Param::with_default("start", ParamType::Int),
            Param::with_default("page_length", ParamType::Int),
        ]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{UP_PY}.check_applicable_doc_perm"),
            check_applicable_doc_perm,
        )
        .params(&[
            Param::required("user", ParamType::Str),
            Param::required("doctype", ParamType::Str),
            Param::required("docname", ParamType::StrOrInt),
        ]),
    );
}
