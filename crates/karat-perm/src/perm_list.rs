//! Daftar aturan izin untuk Role Permission Manager dan RoleEditor (M5 S15, FR-DESK-9, docs/m5/users.md 2.5):
//! `frappe/permissions.py:get_all_perms`, `get_linked_doctypes`, `get_doctypes_with_custom_docperms`, dan
//! `frappe/utils/user.py:get_users_with_role`. Semuanya baca saja, tanpa cek izin (pemanggil memeriksa
//! `only_for("System Manager")`, kecuali `user.py:get_perm_info` yang memang tanpa cek, U5 K5).

use karat_core::{Ctx, FrappeResult, Value};
use karat_db::Row;
use karat_db::query::{ExecuteArgs, run_list};
use karat_meta::query_env::CtxEnv;
use serde_json::{Value as Json, json};

/// `frappe.get_all(doctype, fields="*", filters=filters)`: tanpa izin, tanpa batas, urutan bawaan meta.
async fn get_all_star(ctx: &mut Ctx, doctype: &str, filters: Json) -> FrappeResult<Vec<Row>> {
    let args = ExecuteArgs::new()
        .set("fields", json!("*"))
        .set("filters", filters);
    Ok(run_list(&mut CtxEnv::new(ctx), doctype, args).await?)
}

/// `permissions.py:get_doctypes_with_custom_docperms` /
/// `frappe.get_all("Custom DocPerm", pluck="parent", distinct=True)`: DocType yang punya Custom DocPerm.
pub async fn get_doctypes_with_custom_docperms(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    // `pluck="parent"` = `fields=["parent"]` lalu kolom pertama (`run_list` mengembalikan dict).
    let args = ExecuteArgs::new()
        .set("fields", json!(["parent"]))
        .set("distinct", json!(true));
    let rows = run_list(&mut CtxEnv::new(ctx), "Custom DocPerm", args).await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| match r.get("parent") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect())
}

/// `permissions.py:get_all_perms(role)`: semua Custom DocPerm role itu (urutan bawaan `get_all`), lalu baris
/// DocPerm role itu yang DocType-nya tidak punya Custom DocPerm sama sekali (bukan hanya untuk role ini).
pub async fn get_all_perms(ctx: &mut Ctx, role: &str) -> FrappeResult<Vec<Row>> {
    let perms = get_all_star(ctx, "DocPerm", json!({ "role": role })).await?;
    let mut custom = get_all_star(ctx, "Custom DocPerm", json!({ "role": role })).await?;
    let with_custom = get_doctypes_with_custom_docperms(ctx).await?;
    for p in perms {
        let parent = match p.get("parent") {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        // `p.parent not in doctypes_with_custom_perms` (None tidak pernah ada di daftar `pluck`).
        if !parent.is_some_and(|dt| with_custom.iter().any(|c| c == dt)) {
            custom.push(p);
        }
    }
    Ok(custom)
}

/// `permissions.py:get_linked_doctypes(dt)`: `[dt]` ditambah `options` field Link dengan
/// `ignore_user_permissions != 1` dan `options != "[Select]"` (`Meta.get("fields", {...})`, `_filter` dengan
/// `operator.ne`, jadi `options` None ikut), lalu `list(set(...))`.
///
/// Urutan `set` Python bergantung seed hash per proses oracle (docs/m5/users.md J22), jadi skenario membandingkannya
/// `unordered`; Karat memakai urutan kemunculan pertama (deterministik). `None` = `options` kosong.
pub async fn get_linked_doctypes(ctx: &mut Ctx, dt: &str) -> FrappeResult<Vec<Option<String>>> {
    let meta = karat_meta::get_meta(ctx, dt).await?;
    let mut out: Vec<Option<String>> = vec![Some(dt.to_owned())];
    for f in meta.fields.iter().filter(|f| f.fieldtype() == "Link") {
        if karat_core::meta::value_cint(f.get("ignore_user_permissions")) == 1 {
            continue;
        }
        let options = f.options().map(str::to_owned);
        if options.as_deref() == Some("[Select]") {
            continue;
        }
        if !out.contains(&options) {
            out.push(options);
        }
    }
    Ok(out)
}

/// `utils/user.py:get_users_with_role(role)`: `SELECT DISTINCT User.name FROM Has Role, User WHERE role = ? AND
/// User.name != 'Administrator' AND enabled = 1 AND Has Role.parent = User.name`, tanpa `ORDER BY` dan tanpa
/// saringan `parenttype` (docs/m5/users.md J14, ditiru).
pub async fn get_users_with_role(ctx: &mut Ctx, role: &str) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT DISTINCT `tabUser`.`name` FROM `tabHas Role`, `tabUser` \
         WHERE `tabHas Role`.`role` = ? AND `tabUser`.`name` <> 'Administrator' AND `tabUser`.`enabled` = 1 \
         AND `tabHas Role`.`parent` = `tabUser`.`name`",
        &[Value::from(role)],
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .collect())
}

/// JSON `get_linked_doctypes` (`None` -> `null`).
pub fn linked_doctypes_json(list: &[Option<String>]) -> Json {
    Json::Array(
        list.iter()
            .map(|o| o.clone().map_or(Json::Null, Json::String))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_doctypes_json_none_menjadi_null() {
        let l = vec![Some("KT Simple".to_owned()), None];
        assert_eq!(linked_doctypes_json(&l), json!(["KT Simple", null]));
    }
}
