//! Role Permission Manager: `frappe/core/page/permission_manager/permission_manager.py` (M5 S15, FR-DESK-9,
//! docs/m5/users.md 2.1 C dan 2.5). Semua method `only_for("System Manager")` (403 `PermissionError` tanpa
//! `_server_messages`).
//!
//! | Method | Upstream |
//! | --- | --- |
//! | `get_roles_and_doctypes` | `permission_manager.py:get_roles_and_doctypes` 29-77 |
//! | `get_permissions` | `get_permissions` 80-111 |
//! | `get_users_with_role` | `get_users_with_role` 186-189 (`utils/user.py:get_users_with_role`) |
//! | `get_standard_permissions` | `get_standard_permissions` 192-201 (`modules/import_file.py:get_file_path`, `read_doc_from_file`) |
//! | `add` | `add` 115-118 (`permissions.add_permission`, [`karat_doc::perm_admin::add_permission`]) |
//! | `update` | `update` 121-159 (`permissions.update_permission_property`) |
//! | `remove` | `remove` 162-176 ([`karat_doc::perm_admin::remove_permission`]) |
//! | `reset` | `reset` 179-183 (`permissions.reset_perms`, `doctype.clear_permissions_cache`) |

use crate::boot::query::row_json;
use crate::rest::{self, DocTarget};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, run_list};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_meta::query_env::CtxEnv;
use karat_perm::perm_list;
use karat_perm::roles::{AUTOMATIC_ROLES, only_for};
use serde_json::{Map, Value as Json, json};

/// Prefix path method halaman `permission_manager`.
pub const PM: &str = "frappe.core.page.permission_manager.permission_manager";

/// `not_allowed_in_permission_manager`.
pub const NOT_ALLOWED_IN_PERMISSION_MANAGER: [&str; 3] = ["DocType", "Patch Log", "Module Def"];

/// `frappe.only_for("System Manager")` tanpa pesan.
pub async fn only_system_manager(ctx: &mut Ctx) -> FrappeResult<()> {
    only_for(ctx, &["System Manager"], false).await
}

/// Kunci urut `str.casefold()` Python. ASCII persis (huruf kecil); di luar ASCII memakai `char::to_lowercase`, yang
/// berbeda dari `casefold` untuk 297 titik kode (mis. `ß` -> `ss`, Cherokee, Yunani ber-iota; dihitung dari CPython
/// 3.14 image oracle, docs/m5/handoff-s15.md bagian "Beda kecil"). Fixture tidak punya nama DocType/Role non-ASCII.
pub fn casefold_key(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        s.to_lowercase()
    }
}

/// Klausa domain `restrict_to_domain IS NULL OR = '' OR IN (active_domains)` (`frappe.get_active_domains()` selalu
/// memuat `""`).
fn domain_condition(domains: &[String], params: &mut Vec<Value>) -> String {
    let mut s = String::from("(`restrict_to_domain` IS NULL OR `restrict_to_domain` = ''");
    if !domains.is_empty() {
        s.push_str(" OR `restrict_to_domain` IN (");
        s.push_str(&vec!["?"; domains.len()].join(", "));
        s.push(')');
        params.extend(domains.iter().map(|d| Value::from(d.as_str())));
    }
    s.push(')');
    s
}

/// Kolom `name` hasil query sebagai string.
fn names(rows: Vec<Row>) -> Vec<String> {
    rows.into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

/// `[{"label": _(name), "value": name}]` diurutkan `label.casefold()` (sort stabil Python; `_()` bahasa `en`
/// identitas, S-MISC-05).
fn label_values(mut names: Vec<String>) -> Json {
    names.sort_by_cached_key(|n| casefold_key(n));
    Json::Array(
        names
            .into_iter()
            .map(|n| json!({ "label": n, "value": n }))
            .collect(),
    )
}

/// `get_roles_and_doctypes()`.
fn get_roles_and_doctypes<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let domains = karat_perm::boot::active_domains(ctx).await?;

        // DocType: `istable = 0`, bukan `not_allowed_in_permission_manager`, domain aktif; tanpa ORDER BY.
        let mut params: Vec<Value> = NOT_ALLOWED_IN_PERMISSION_MANAGER
            .iter()
            .map(|d| Value::from(*d))
            .collect();
        let cond = domain_condition(&domains, &mut params);
        let sql = format!(
            "SELECT `name` FROM `tabDocType` WHERE `istable` = 0 AND `name` NOT IN (?, ?, ?) AND {cond}"
        );
        let doctypes = names(karat_db::sql(&mut ctx.db, &sql, &params).await?);

        // Role: tanpa `Administrator`; non-Administrator juga tanpa role User Type kustom dan `AUTOMATIC_ROLES`.
        let mut restricted: Vec<Value> = vec![Value::from("Administrator")];
        if ctx.user != "Administrator" {
            let a = ExecuteArgs::new()
                .set("filters", json!({ "is_standard": 0 }))
                .set("fields", json!(["role"]));
            for row in run_list(&mut CtxEnv::new(ctx), "User Type", a).await? {
                // `row.role` bisa None: pypika `notin([..., None])` menulis `NULL` di daftar, sehingga `NOT IN`
                // tidak pernah benar (daftar role kosong), sama seperti upstream.
                restricted.push(row.get("role").cloned().unwrap_or(Value::Null));
            }
            restricted.extend(AUTOMATIC_ROLES.iter().map(|r| Value::from(*r)));
        }
        let mut params = restricted.clone();
        let placeholders = vec!["?"; restricted.len()].join(", ");
        let cond = domain_condition(&domains, &mut params);
        let sql = format!(
            "SELECT `name` FROM `tabRole` WHERE `name` NOT IN ({placeholders}) AND `disabled` = 0 AND {cond}"
        );
        let roles = names(karat_db::sql(&mut ctx.db, &sql, &params).await?);

        let ptype_map = crate::boot::user::doctype_ptype_map(ctx).await?;
        let ptype_map: Map<String, Json> = ptype_map
            .into_iter()
            .map(|(dt, list)| (dt, Json::Array(list.into_iter().map(Json::String).collect())))
            .collect();
        Ok(Some(json!({
            "doctypes": label_values(doctypes),
            "roles": label_values(roles),
            "doctype_ptype_map": ptype_map,
        })))
    })
}

/// Nilai string kolom baris.
fn row_str<'r>(row: &'r Row, key: &str) -> Option<&'r str> {
    match row.get(key) {
        Some(Value::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// `frappe.get_all(perm_doctype, fields="*", filters=filters, order_by="permlevel")`.
async fn perms_by_level(ctx: &mut Ctx, perm_doctype: &str, filters: Json) -> FrappeResult<Vec<Row>> {
    let a = ExecuteArgs::new()
        .set("fields", json!("*"))
        .set("filters", filters)
        .set("order_by", json!("permlevel"));
    Ok(run_list(&mut CtxEnv::new(ctx), perm_doctype, a).await?)
}

/// `get_permissions(doctype=None, role=None)`: baris aturan ditambah `linked_doctypes` (`permissions.
/// get_linked_doctypes`, di-cache per `parent` dalam satu panggilan; `DoesNotExistError` -> `clear_last_message` lalu
/// baris itu dilewati tanpa kunci tambahan), `is_submittable`, dan `in_create` dari meta.
pub async fn permissions_for(
    ctx: &mut Ctx,
    doctype: Option<&str>,
    role: Option<&str>,
) -> FrappeResult<Vec<Map<String, Json>>> {
    let rows: Vec<Row> = if let Some(role) = role.filter(|r| !r.is_empty()) {
        let all = perm_list::get_all_perms(ctx, role).await?;
        match doctype.filter(|d| !d.is_empty()) {
            Some(dt) => all
                .into_iter()
                .filter(|p| row_str(p, "parent") == Some(dt))
                .collect(),
            None => all,
        }
    } else {
        let mut filters = Map::new();
        filters.insert(
            "parent".into(),
            doctype.map_or(Json::Null, |d| Json::String(d.to_owned())),
        );
        if ctx.user != "Administrator" {
            let a = ExecuteArgs::new()
                .set("filters", json!({ "is_custom": 1 }))
                .set("fields", json!(["name"]));
            let custom: Vec<Json> = run_list(&mut CtxEnv::new(ctx), "Role", a)
                .await?
                .into_iter()
                .map(|r| r.get("name").map_or(Json::Null, Value::to_json))
                .collect();
            filters.insert("role".into(), json!(["not in", custom]));
        }
        let filters = Json::Object(filters);
        let custom = perms_by_level(ctx, "Custom DocPerm", filters.clone()).await?;
        if custom.is_empty() {
            perms_by_level(ctx, "DocPerm", filters).await?
        } else {
            custom
        }
    };

    let mut linked: Map<String, Json> = Map::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut d = row_json(&row);
        let parent = row_str(&row, "parent").map(str::to_owned);
        if let Some(parent) = parent {
            if !linked.contains_key(&parent) {
                let before = ctx.message_log.len();
                match perm_list::get_linked_doctypes(ctx, &parent).await {
                    Ok(l) => {
                        linked.insert(parent.clone(), perm_list::linked_doctypes_json(&l));
                    }
                    Err(e) if e.exc.is_a(ExcType::DoesNotExistError) => {
                        // `frappe.clear_last_message()` (pesan `throw` itu) lalu `continue`.
                        ctx.message_log.truncate(before);
                        out.push(d);
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
            d.insert(
                "linked_doctypes".into(),
                linked.get(&parent).cloned().unwrap_or(Json::Null),
            );
            let meta = karat_meta::get_meta(ctx, &parent).await?;
            d.insert(
                "is_submittable".into(),
                meta.get("is_submittable").map_or(Json::Null, Value::to_json),
            );
            d.insert(
                "in_create".into(),
                meta.get("in_create").map_or(Json::Null, Value::to_json),
            );
        } else {
            // `d.parent` None: `get_linked_doctypes(None)` -> `frappe.get_meta(None)` gagal di upstream; baris
            // seperti ini tidak terjangkau (filter `parent`/`role` selalu memilih baris ber-parent).
            return Err(FrappeError::not_implemented(
                "permission_manager.get_permissions baris tanpa parent",
            ));
        }
        out.push(d);
    }
    Ok(out)
}

fn get_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").map(str::to_owned);
        let role = args.str("role").map(str::to_owned);
        let out = permissions_for(ctx, doctype.as_deref(), role.as_deref()).await?;
        Ok(Some(Json::Array(out.into_iter().map(Json::Object).collect())))
    })
}

/// `get_users_with_role(role: str)`.
fn get_users_with_role<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let role = args.str("role").unwrap_or_default().to_owned();
        let users = perm_list::get_users_with_role(ctx, &role).await?;
        Ok(Some(Json::Array(
            users.into_iter().map(Json::String).collect(),
        )))
    })
}

/// `get_standard_permissions(doctype: str)`: DocType kustom -> `[p.as_dict() for p in frappe.get_doc("DocType",
/// doctype).permissions]` (muat dokumen DocType: jalur D-4 yang sudah ada, S-DOC-12); selain itu
/// `read_doc_from_file(get_file_path(meta.module, "DocType", doctype)).get("permissions")` dari source app
/// (`KARAT_APPS`, D-3), key apa adanya dari JSON.
fn get_standard_permissions<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        if meta.custom() {
            let loaded = rest::get_doc(ctx, "DocType", DocTarget::Name(json!(doctype))).await?;
            let mut out = Vec::new();
            for p in loaded
                .doc
                .children
                .get("permissions")
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                out.push(Json::Object(karat_doc::as_dict(
                    p,
                    &loaded.metas,
                    karat_doc::AsDict { no_nulls: false },
                )?));
            }
            return Ok(Some(Json::Array(out)));
        }
        let module = meta.module().unwrap_or_default().to_owned();
        let Some(paths) = karat_http::ServerPaths::of(ctx) else {
            return Err(FrappeError::internal(
                "get_standard_permissions di luar pipeline (ServerPaths)",
            ));
        };
        let apps = paths.apps.clone();
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        let dir = karat_meta::modules::DoctypeDir::resolve(&apps, &installed, &module, &doctype)?;
        let rel = format!(
            "{}/{}.json",
            dir.dir,
            karat_meta::modules::scrub(&doctype)
        );
        let text = match apps.read_to_string(&dir.app, &rel) {
            Ok(Some(t)) => t,
            // `raise OSError("{} missing".format(path))`.
            Ok(None) => {
                return Err(FrappeError::new(
                    ExcType::OSError,
                    format!("{} missing", karat_meta::modules::DoctypeDir::bench_path(&dir.app, &rel)),
                ));
            }
            Err(e) => return Err(FrappeError::internal(format!("baca {rel}: {e}"))),
        };
        let doc: Json = karat_core::json::orjson_loads(&text).map_err(|e| {
            // `orjson.loads` gagal: `print(f"bad json: {path}")` lalu `raise` (`JSONDecodeError` turunan ValueError).
            FrappeError::new(ExcType::ValueError, e)
        })?;
        Ok(Some(doc.get("permissions").cloned().unwrap_or(Json::Null)))
    })
}

/// `add(parent: str, role: str, permlevel: int)`: `add_permission(parent, role, permlevel)`; hasil None.
fn add<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let parent = args.str("parent").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        karat_doc::perm_admin::add_permission(ctx, &parent, &role, &permlevel, None).await?;
        Ok(None)
    })
}

/// `update(doctype, role, permlevel, ptype, value=None, if_owner=0)`: larangan Report + If Owner dibandingkan sebagai
/// string (`value == "1" and if_owner == "1"`; argumen JSON numerik lolos, docs/m5/users.md J10, ditiru), lalu
/// `update_permission_property`; `ptype == "if_owner" and value == "1"` -> ulangi dengan `report = "0"`. Hasil
/// `"refresh"` bila `setup_custom_perms` baru menyalin aturan standar.
///
/// `frappe.db.after_commit.add(clear_cache)` (`frappe.clear_cache(doctype=doctype)` sesudah commit) tidak diantre
/// lagi: `Custom DocPerm.on_update` dan `clear_permissions_cache` di jalur yang sama sudah memanggil
/// [`karat_meta::cache::clear_doctype_cache`], yang mengulang pembuangan sesudah commit dan rollback sendiri
/// (interfaces.md bagian 2, M5-D11 a); `reset_metadata_version` sesudah commit hanya mengganti hash acak.
fn update<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        let ptype = args.str("ptype").unwrap_or_default().to_owned();
        let value = args.get("value").cloned().unwrap_or(Json::Null);
        let if_owner = args.get("if_owner").cloned().unwrap_or(json!(0));
        let one = json!("1");
        if ptype == "report" && value == one && if_owner == one {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Cannot set 'Report' permission if 'Only If Creator' permission is set",
            ));
        }
        let out = karat_doc::perm_admin::update_permission_property(
            ctx, &doctype, &role, &permlevel, &ptype, &value, true,
        )
        .await?;
        if ptype == "if_owner" && value == one {
            karat_doc::perm_admin::update_permission_property(
                ctx,
                &doctype,
                &role,
                &permlevel,
                "report",
                &json!("0"),
                true,
            )
            .await?;
        }
        Ok(out.then(|| json!("refresh")))
    })
}

/// `remove(doctype, role, permlevel, if_owner=0)`.
fn remove<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let role = args.get("role").cloned().unwrap_or(Json::Null);
        let permlevel = args.get("permlevel").cloned().unwrap_or(Json::Null);
        let if_owner = args.get("if_owner").cloned().unwrap_or(json!(0));
        karat_doc::perm_admin::remove_permission(ctx, &doctype, &role, &permlevel, &if_owner).await?;
        Ok(None)
    })
}

/// `reset(doctype)`: `reset_perms(doctype)` lalu `clear_permissions_cache(doctype)`.
fn reset<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        only_system_manager(ctx).await?;
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        karat_doc::perm_admin::reset_perms(ctx, &doctype).await?;
        karat_doc::perm_admin::clear_permissions_cache(ctx, &doctype).await?;
        Ok(None)
    })
}

/// `str | int` (`if_owner`).
const STR_INT: ParamType = ParamType::StrOrInt;
/// `str | int | None` (`value`).
const STR_INT_NONE: ParamType = ParamType::Union(&[Atom::Str, Atom::Int, Atom::None]);

pub fn register(reg: &mut Registry) {
    let p = |name: &str| format!("{PM}.{name}");
    reg.method(MethodSpec::new(&p("add"), add).params(&[
        Param::required("parent", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
    ]));
    reg.method(MethodSpec::new(&p("update"), update).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
        Param::required("ptype", ParamType::Str),
        Param::with_default("value", STR_INT_NONE),
        Param::with_default("if_owner", STR_INT),
    ]));
    reg.method(MethodSpec::new(&p("remove"), remove).params(&[
        Param::required("doctype", ParamType::Str),
        Param::required("role", ParamType::Str),
        Param::required("permlevel", ParamType::Int),
        Param::with_default("if_owner", STR_INT),
    ]));
    reg.method(
        MethodSpec::new(&p("reset"), reset).params(&[Param::required("doctype", ParamType::Str)]),
    );
    reg.method(MethodSpec::new(
        &p("get_roles_and_doctypes"),
        get_roles_and_doctypes,
    ));
    reg.method(
        MethodSpec::new(&p("get_permissions"), get_permissions).params(&[
            Param::optional("doctype", ParamType::Str),
            Param::optional("role", ParamType::Str),
        ]),
    );
    reg.method(
        MethodSpec::new(&p("get_users_with_role"), get_users_with_role)
            .params(&[Param::required("role", ParamType::Str)]),
    );
    reg.method(
        MethodSpec::new(&p("get_standard_permissions"), get_standard_permissions)
            .params(&[Param::required("doctype", ParamType::Str)]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casefold_key_ascii_dan_urut_stabil() {
        assert_eq!(casefold_key("KT Simple"), "kt simple");
        let v = label_values(vec!["b".into(), "A".into(), "a".into(), "C".into()]);
        let order: Vec<&str> = v
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["value"].as_str()).collect())
            .unwrap_or_default();
        // Sort stabil: `A` dan `a` sama kuncinya, urutan masukan dipertahankan.
        assert_eq!(order, ["A", "a", "b", "C"]);
    }

    #[test]
    fn klausa_domain() {
        let mut p = Vec::new();
        let s = domain_condition(&["".to_owned()], &mut p);
        assert_eq!(
            s,
            "(`restrict_to_domain` IS NULL OR `restrict_to_domain` = '' OR `restrict_to_domain` IN (?))"
        );
        assert_eq!(p.len(), 1);
    }
}
