//! `frappe/core/doctype/user_permission/user_permission.py:get_current_user_permissions` (FR-PERM-3,
//! docs/m2/perm.md 2.6): User Permission session user sebagai dict per DocType. Dipakai Desk
//! (`frappe.defaults.load_user_permission_from_boot` fallback, list view "Restrictions") dan menjadi jalur difftest
//! untuk struktur boot `user.user_permissions` (boot non-Administrator sendiri berjalan sejak S6b, M4-D6).
//!
//! M5 S15 (FR-DESK-9, docs/m5/users.md 2.6): endpoint baca dialog User Permission `get_user_permission_list` dan
//! `check_applicable_doc_perm` (keduanya `only_for("System Manager")`).
//!
//! M5 S18 (FR-DESK-9, docs/m5/users.md 2.1 D dan 2.6): endpoint tulis dialog User Permission `add_user_permissions`
//! dan `clear_user_permissions` (`only_for("System Manager")`); sisip lewat controller
//! [`karat_doc::user_permission`], hapus lewat `frappe.db.delete` langsung. `get_applicable_for_doctype_list` juga
//! terdaftar sebagai method langsung (`@frappe.whitelist()`); badannya query kustom S15 di
//! [`crate::search::queries::QUERIES`] yang dipakai `search_widget`.

use crate::boot::query::row_json;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_db::query::{ExecuteArgs, dbutil, run_list};
use karat_doc::DocState;
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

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
        let user = args.get("user").cloned().unwrap_or(Json::Null);
        let doctype = args.get("doctype").cloned().unwrap_or(Json::Null);
        let docname = args.get("docname").cloned().unwrap_or(Json::Null);
        let applicable = applicable_doc_perm(ctx, &user, &doctype, &docname).await?;
        Ok(Some(Json::Array(applicable)))
    })
}

/// Badan `check_applicable_doc_perm` (juga dipanggil langsung `add_user_permissions`, termasuk `only_for`).
async fn applicable_doc_perm(
    ctx: &mut Ctx,
    user: &Json,
    doctype: &Json,
    docname: &Json,
) -> FrappeResult<Vec<Json>> {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    let a = ExecuteArgs::new()
        .set("fields", json!(["name"]))
        .set(
            "filters",
            json!({ "user": user, "allow": doctype, "for_value": docname, "apply_to_all_doctypes": 1 }),
        )
        .set("limit", json!(1));
    let exists = !run_list(&mut CtxEnv::new(ctx), DOCTYPE, a)
        .await?
        .is_empty();
    if exists {
        let doctype = doctype.as_str().unwrap_or_default();
        let map = crate::form::linked_with::get_linked_doctypes_map(ctx, doctype, false).await?;
        return Ok(map.keys().cloned().map(Json::String).collect());
    }
    let a = ExecuteArgs::new()
        .set("fields", json!(["applicable_for"]))
        .set(
            "filters",
            json!({ "user": user, "allow": doctype, "for_value": docname }),
        );
    let rows = run_list(&mut CtxEnv::new(ctx), DOCTYPE, a).await?;
    Ok(rows
        .iter()
        .map(|r| r.get("applicable_for").map_or(Json::Null, Value::to_json))
        .collect())
}

/// Nama DocType.
const DOCTYPE: &str = "User Permission";

/// `frappe.db.count(doctype, filters)` sebagai nilai Python.
async fn db_count(ctx: &mut Ctx, filters: &Json) -> FrappeResult<Value> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        dbutil::count(&mut env, DOCTYPE, Some(filters), true, false, &mut log).await
    };
    ctx.debug_log.extend(log);
    res.map_err(FrappeError::from)
}

/// `frappe.db.delete(doctype, filters)`.
async fn db_delete(ctx: &mut Ctx, filters: &Json) -> FrappeResult<()> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        dbutil::delete(&mut env, DOCTYPE, Some(filters), &mut log).await
    };
    ctx.debug_log.extend(log);
    res.map(|_| ()).map_err(FrappeError::from)
}

/// `frappe.db.exists(doctype, filters)` (truthy).
async fn db_exists(ctx: &mut Ctx, filters: &Json) -> FrappeResult<bool> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        dbutil::exists(
            &mut env,
            &Json::String(DOCTYPE.to_owned()),
            Some(filters),
            false,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(res
        .map_err(FrappeError::from)?
        .is_some_and(|v| karat_db::query::py::truthy(&v.to_json())))
}

/// Pengulangan pembuangan cache User Permission user target sesudah commit/rollback (M5-D11 a,
/// `karat_auth::session::clear_user_cache`; preseden `karat_doc::user_permission`), hanya bila `user` str.
async fn repeat_user_cache(ctx: &mut Ctx, user: &Json) -> FrappeResult<()> {
    if let Json::String(u) = user {
        karat_auth::session::clear_user_cache(ctx, u).await?;
    }
    karat_perm::cache::bypass(ctx);
    Ok(())
}

/// `clear_user_permissions(user: str, for_doctype: str)` (`user_permission.py` 234-248): `only_for`, `total =
/// frappe.db.count("User Permission", {"user": user, "allow": for_doctype})`; bila truthy `frappe.db.delete(...)`
/// langsung (tanpa controller, tanpa Permission Log, tanpa realtime) lalu `frappe.clear_cache()` penuh
/// ([`karat_meta::cache::clear_site_cache`]); mengembalikan `total`.
fn clear_user_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let user = args.get("user").cloned().unwrap_or(Json::Null);
        let for_doctype = args.get("for_doctype").cloned().unwrap_or(Json::Null);
        let total = db_count(ctx, &json!({ "user": user, "allow": for_doctype })).await?;
        if karat_db::query::py::truthy(&total.to_json()) {
            db_delete(ctx, &json!({ "allow": for_doctype, "user": user })).await?;
            karat_meta::cache::clear_site_cache(ctx).await?;
            repeat_user_cache(ctx, &user).await?;
        }
        Ok(Some(total.to_json()))
    })
}

/// `x == 1` Python untuk nilai JSON (`True == 1`, `1.0 == 1`; teks `"1"` tidak sama).
fn py_eq_one(v: &Json) -> bool {
    match v {
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64() == Some(1.0),
        _ => false,
    }
}

/// `x in seq` Python atas nilai JSON (str, angka, bool, None; `True == 1` seperti Python).
fn py_in(x: &Json, seq: &[Json]) -> bool {
    let x = karat_doc::pyval::from_json(x);
    seq.iter()
        .any(|y| karat_doc::pyval::py_eq(&x, &karat_doc::pyval::from_json(y)))
}

/// `data.applicable_doctypes` sebagai urutan Python: list apa adanya, str per karakter (iterasi str Python); None ->
/// `TypeError` `len()` (`object of type 'NoneType' has no len()`), tipe lain `TypeError` serupa.
fn applicable_seq(v: Option<&Json>) -> FrappeResult<Vec<Json>> {
    match v {
        Some(Json::Array(items)) => Ok(items.clone()),
        Some(Json::String(s)) => Ok(s.chars().map(|c| Json::String(c.to_string())).collect()),
        Some(Json::Object(m)) => Ok(m.keys().cloned().map(Json::String).collect()),
        other => {
            let ty = match other {
                None | Some(Json::Null) => "NoneType",
                Some(Json::Bool(_)) => "bool",
                Some(Json::Number(n)) if n.is_f64() => "float",
                _ => "int",
            };
            Err(FrappeError::new(
                karat_core::ExcType::TypeError,
                format!("object of type '{ty}' has no len()"),
            ))
        }
    }
}

/// `insert_user_perm(user, doctype, docname, is_default=0, hide_descendants=0, apply_to_all=None, applicable=None)`
/// (`user_permission.py` 336-350): `frappe.new_doc("User Permission")`, isi field, lalu `insert()` (dengan cek izin).
async fn insert_user_perm(
    ctx: &mut Ctx,
    data: &Map<String, Json>,
    applicable: Option<&Json>,
) -> FrappeResult<()> {
    let get = |k: &str| data.get(k).map_or(Value::Null, karat_doc::pyval::from_json);
    let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
    st.doc.set("user", get("user"));
    st.doc.set("allow", get("doctype"));
    st.doc.set("for_value", get("docname"));
    st.doc.set("is_default", get("is_default"));
    st.doc.set("hide_descendants", get("hide_descendants"));
    match applicable.filter(|a| karat_db::query::py::truthy(a)) {
        Some(a) => {
            st.doc.set("applicable_for", karat_doc::pyval::from_json(a));
            st.doc.set("apply_to_all_doctypes", Value::Int(0));
        }
        None => st.doc.set("apply_to_all_doctypes", Value::Int(1)),
    }
    karat_doc::lifecycle::insert(ctx, &mut st).await
}

/// `add_user_permissions(data: str | dict[str, Any])` (`user_permission.py` 290-333): `only_for`, `data` str ->
/// `json.loads`; `check_applicable_doc_perm` untuk dokumen yang sudah berlaku; `apply_to_all_doctypes == 1` tanpa
/// baris apply-to-all -> hapus baris per DocType lalu sisipkan satu baris apply-to-all (`1`); daftar
/// `applicable_doctypes` tidak kosong dan `apply_to_all_doctypes != 1` -> hapus baris apply-to-all, hapus baris
/// DocType yang tidak dipilih lagi, sisipkan DocType baru (juga yang sudah ada bila tadinya ada baris apply-to-all)
/// (`1`); selain itu `0`. Hapus memakai `frappe.db.delete` langsung; sisip lewat controller.
fn add_user_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let data = match args.get("data") {
            Some(Json::String(s)) => karat_meta::user_settings::json_loads_stdlib(s)?,
            Some(other) => other.clone(),
            None => Json::Null,
        };
        // `frappe._dict(data)`: dict apa adanya; selain itu `dict(...)` gagal (`TypeError`/`ValueError`).
        let Json::Object(data) = data else {
            return Err(FrappeError::new(
                karat_core::ExcType::TypeError,
                "'NoneType' object is not iterable",
            ));
        };
        let field = |k: &str| data.get(k).cloned().unwrap_or(Json::Null);
        let (user, doctype, docname) = (field("user"), field("doctype"), field("docname"));
        let perm_applied_docs = applicable_doc_perm(ctx, &user, &doctype, &docname).await?;
        let exists = db_exists(
            ctx,
            &json!({ "user": user, "allow": doctype, "for_value": docname, "apply_to_all_doctypes": 1 }),
        )
        .await?;
        let apply_to_all = py_eq_one(&field("apply_to_all_doctypes"));
        if apply_to_all && !exists {
            // `remove_applicable(perm_applied_docs, user, doctype, docname)`.
            for applicable_for in &perm_applied_docs {
                db_delete(
                    ctx,
                    &json!({ "applicable_for": applicable_for, "for_value": docname, "allow": doctype,
                             "user": user }),
                )
                .await?;
            }
            insert_user_perm(ctx, &data, None).await?;
            repeat_user_cache(ctx, &user).await?;
            return Ok(Some(json!(1)));
        }
        if apply_to_all {
            // `len(...) > 0 and data.apply_to_all_doctypes != 1` (operan kedua tidak dievaluasi bila yang pertama
            // salah, tetapi `len()` tetap dievaluasi).
            applicable_seq(data.get("applicable_doctypes"))?;
            return Ok(Some(json!(0)));
        }
        let to_apply = applicable_seq(data.get("applicable_doctypes"))?;
        if to_apply.is_empty() {
            return Ok(Some(json!(0)));
        }
        // `remove_apply_to_all(user, doctype, docname)`.
        db_delete(
            ctx,
            &json!({ "apply_to_all_doctypes": 1, "for_value": docname, "allow": doctype, "user": user }),
        )
        .await?;
        // `update_applicable(perm_applied_docs, applicable_doctypes, user, doctype, docname)`.
        for applied in &perm_applied_docs {
            if !py_in(applied, &to_apply) {
                db_delete(
                    ctx,
                    &json!({ "applicable_for": applied, "for_value": docname, "allow": doctype,
                             "user": user }),
                )
                .await?;
            }
        }
        for applicable in &to_apply {
            if !py_in(applicable, &perm_applied_docs) || exists {
                insert_user_perm(ctx, &data, Some(applicable)).await?;
            }
        }
        repeat_user_cache(ctx, &user).await?;
        Ok(Some(json!(1)))
    })
}

/// `@frappe.whitelist() @frappe.validate_and_sanitize_search_inputs get_applicable_for_doctype_list(doctype: str,
/// txt: str, searchfield: str, start: int, page_len: int, filters: dict[str, Any])` (`user_permission.py` 168-187)
/// dipanggil langsung lewat `/api/method`: argumen kata kunci divalidasi tipenya (`filters` JSON teks ->
/// `FrappeTypeError` 417), lalu badan yang sama dengan jalur `search_widget` (query kustom S15 di
/// [`crate::search::queries::QUERIES`]: `sanitize_searchfield`, DocType tidak ada -> `[]`, `get_linked_doctypes`,
/// irisan `[start:page_len]`). Hasil `[[doctype], ...]`.
fn get_applicable_for_doctype_list<'a>(
    ctx: &'a mut Ctx,
    args: Args,
) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let path = format!("{UP_PY}.get_applicable_for_doctype_list");
        let query = crate::search::queries::QUERIES
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, f)| *f)
            .ok_or_else(|| {
                FrappeError::internal("query get_applicable_for_doctype_list tidak terdaftar")
            })?;
        let s = |k: &str| args.str(k).unwrap_or_default().to_owned();
        let call = crate::search::queries::QueryCall {
            doctype: s("doctype"),
            txt: s("txt"),
            searchfield: s("searchfield"),
            start: args.int("start").unwrap_or(0),
            page_length: args.int("page_len").unwrap_or(0),
            filters: args.get("filters").cloned().unwrap_or(Json::Null),
            as_dict: false,
            reference_doctype: None,
            ignore_user_permissions: false,
            link_fieldname: None,
            ignore_user_permissions_for_doctype: None,
        };
        let rows = query(ctx, call).await?;
        Ok(Some(rows.to_json()))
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
    // M5 S18: `@frappe.whitelist()` tanpa batasan method HTTP.
    reg.method(
        MethodSpec::new(
            &format!("{UP_PY}.clear_user_permissions"),
            clear_user_permissions,
        )
        .params(&[
            Param::required("user", ParamType::Str),
            Param::required("for_doctype", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{UP_PY}.get_applicable_for_doctype_list"),
            get_applicable_for_doctype_list,
        )
        .params(&[
            Param::required("doctype", ParamType::Str),
            Param::required("txt", ParamType::Str),
            Param::required("searchfield", ParamType::Str),
            Param::required("start", ParamType::Int),
            Param::required("page_len", ParamType::Int),
            Param::required("filters", ParamType::Union(&[Atom::DictStrAny])),
        ]),
    );
    reg.method(
        MethodSpec::new(
            &format!("{UP_PY}.add_user_permissions"),
            add_user_permissions,
        )
        .params(&[Param::required(
            "data",
            ParamType::Union(&[Atom::Str, Atom::DictStrAny]),
        )]),
    );
}
