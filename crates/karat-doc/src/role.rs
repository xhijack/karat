//! Controller Role `Ported` (M5 S17, FR-DESK-9, M5-D12; ADR 0004 varian D+): `frappe/core/doctype/role/role.py`
//! (kelas `Role`, v16.63.1; docs/m5/users.md baris `role.py`, W5).
//!
//! - `after_insert` (36-37): `frappe.cache.hdel("roles", "Administrator")`.
//! - `validate` (39-44): `disable_role` (46-50; role standar ditolak, selain itu `remove_roles` 64-66 = `DELETE` Has
//!   Role + `frappe.clear_cache()` penuh), atau `set_desk_properties` (59-61, Guest tanpa `desk_access`); lalu
//!   `validate_homepage` (52-57).
//! - `on_update` (68-73): `has_value_changed("desk_access")` -> `update_user_type_on_change` (75-89).
//! - Method dokumen `replicate_role` (91-116, whitelisted): [`METHODS`], dijalankan `run_doc_method` v1/v2 dengan
//!   argumennya sejak G3-fix-u (K-M5-45 a; `ops::method_params`, baris `CONTROLLER_ATTRS` Role).
//! - `before_rename` (32-34) tidak diklaim: D-4 lewat dispatcher (rename M7, `SPEC.md:82`).
//!
//! Cache: `remove_roles` dan `after_insert` mengubah sumber cache role (Has Role, daftar role Administrator) di
//! transaksi request, jadi sisa request membaca role di transaksinya sendiri ([`karat_perm::cache::bypass`]) dan
//! pembuangan cache user diulang sesudah commit dan rollback (M5-D11 a, K-M5-35): pembaca proses lain yang mengisi
//! Redis dari data ter-commit lama di antara pembuangan pertama dan commit tidak meninggalkan nilai basi.

use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::{DocState, lifecycle, pyval};
use indexmap::IndexMap;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Role";

/// `role.py:STANDARD_ROLES`.
pub const STANDARD_ROLES: [&str; 5] = [
    "Administrator",
    "System Manager",
    "Script Manager",
    "All",
    "Guest",
];

/// Event yang diklaim (manifest Role: `after_insert`, `before_rename`, `on_update`, `validate`; rename tidak).
pub const EVENTS: &[Event] = &[Event::AfterInsert, Event::Validate, Event::OnUpdate];

/// Method kelas `@frappe.whitelist()` yang di-port.
pub const METHODS: &[(&str, DocMethod)] = &[("replicate_role", replicate_role_method)];

/// Controller Role.
pub struct RoleController;

/// Daftarkan Role `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(RoleController));
}

impl DocController for RoleController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::AfterInsert => after_insert(ctx).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "RoleController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn doc_name(st: &DocState) -> String {
    st.doc.get("name").map(pyval::cstr).unwrap_or_default()
}

/// `after_insert`: `frappe.cache.hdel("roles", "Administrator")` (Administrator memegang semua role). Diulang sesudah
/// commit lewat `clear_user_cache("Administrator")` (superset: kunci cache user Administrator lain ikut dibuang).
async fn after_insert(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.site
        .cache
        .hdel("roles", &["Administrator"])
        .await
        .map_err(FrappeError::from)?;
    karat_perm::cache::bypass(ctx);
    karat_auth::session::clear_user_cache(ctx, "Administrator").await
}

/// `validate` (39-44).
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.doc.get("disabled").is_some_and(pyval::truthy) {
        disable_role(ctx, st).await?;
    } else {
        set_desk_properties(st);
    }
    validate_homepage(ctx, st).await
}

/// `disable_role` (46-50): role standar -> "Standard roles cannot be disabled"; selain itu `remove_roles`.
async fn disable_role(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let name = doc_name(st);
    if STANDARD_ROLES.contains(&name.as_str()) {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Standard roles cannot be disabled",
        ));
    }
    remove_roles(ctx, &name).await
}

/// `remove_roles` (64-66): `frappe.db.delete("Has Role", {"role": self.name})` (semua `parenttype`: User, Role
/// Profile, Custom Role, Page, Report, ...) lalu `frappe.clear_cache()` penuh (`clear_site_cache`, termasuk
/// `local.role_permissions = {}`).
pub async fn remove_roles(ctx: &mut Ctx, role: &str) -> FrappeResult<()> {
    karat_db::sql(
        &mut ctx.db,
        "DELETE FROM `tabHas Role` WHERE `role` = ?",
        &[Value::from(role)],
    )
    .await?;
    karat_meta::cache::clear_site_cache(ctx)
        .await
        .map_err(FrappeError::from)?;
    karat_perm::cache::bypass(ctx);
    // Pengulangan sesudah commit/rollback (hash `roles` semua user, M5-D11 a); `clear_user_cache_all` juga
    // membuang ulang sekarang, yang tidak mengubah apa pun sesudah `clear_site_cache`.
    karat_auth::session::clear_user_cache_all(ctx).await
}

/// `set_desk_properties` (59-61): `self.name == "Guest"` -> `desk_access = 0`.
fn set_desk_properties(st: &mut DocState) {
    if doc_name(st) == "Guest" {
        st.doc.set("desk_access", Value::Int(0));
    }
}

/// `validate_homepage` (52-57): `frappe.request and self.home_page` -> `validate_path(home_page)`
/// (`website/path_resolver.py:validate_path`, `PathResolver(path).is_valid_path()`); `has_value_changed("home_page")`
/// -> `clear_routing_cache()` (`website/router.py`: cache fungsi `redis_cache` routing yang tidak dipunyai Karat, lalu
/// `frappe.cache.delete_value("home_page")`).
async fn validate_homepage(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let home_page = st.doc.get("home_page").filter(|v| pyval::truthy(v));
    if let Some(path) = home_page
        && !ctx.request.is_none()
    {
        // STUB S-HTTP-24: `validate_path(home_page)` butuh resolver website `karat-desk` (seperti `home_page`
        // Website Settings, bagian c).
        return Err(FrappeError::not_implemented(format!(
            "Role.validate_homepage: validate_path({})",
            pyval::cstr(path)
        )));
    }
    if st.has_value_changed("home_page") {
        ctx.site
            .cache
            .delete(&[karat_auth::home::HOME_PAGE_HASH])
            .await
            .map_err(FrappeError::from)?;
    }
    Ok(())
}

/// `on_update` (68-73; `frappe.flags.in_install` tidak pernah benar di Karat).
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.has_value_changed("desk_access") {
        update_user_type_on_change(ctx, st).await?;
    }
    Ok(())
}

/// Kolom teks dari baris SQL.
fn row_text(row: &karat_db::Row, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// `get_users(role)` (148-154): `frappe.get_all("Has Role", filters={"role": role, "parenttype": "User"},
/// fields=["parent"])`.
pub async fn get_users(ctx: &mut Ctx, role: &str) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabHas Role` WHERE `role` = ? AND `parenttype` = 'User'",
        &[Value::from(role)],
    )
    .await?;
    Ok(rows.iter().filter_map(|r| row_text(r, "parent")).collect())
}

/// `update_user_type_on_change` (75-89): user yang memegang role ini dikurangi user yang `user_type`-nya sudah sama
/// dengan akses desk role (`frappe.get_all("User", {"user_type": ...}, pluck="name")`), lalu per user `set_system_user()`
/// dan `save()` (cek izin session user) bila `user_type` berubah. Upstream mengiterasi `set` Python (urutan bergantung
/// seed hash per proses); Karat urut nama (deterministik).
async fn update_user_type_on_change(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let role = doc_name(st);
    let mut users = get_users(ctx, &role).await?;
    let desk = st.doc.get("desk_access").is_some_and(pyval::truthy);
    let role_user_type = if desk { "System User" } else { "Website User" };
    let same = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `user_type` = ?",
        &[Value::from(role_user_type)],
    )
    .await?;
    let same: std::collections::HashSet<String> =
        same.iter().filter_map(|r| row_text(r, "name")).collect();
    users.retain(|u| !same.contains(u));
    users.sort();
    users.dedup();
    for user in users {
        let Some(loaded) = crate::load::get_doc(ctx, crate::user::DOCTYPE, &user, false).await?
        else {
            return Err(crate::load::not_found(ctx, crate::user::DOCTYPE, &user));
        };
        let mut u = DocState::from_loaded(loaded.doc, loaded.metas);
        let before = u.doc.get("user_type").cloned().unwrap_or(Value::Null);
        crate::user::validate::set_system_user(ctx, &mut u).await?;
        let after = u.doc.get("user_type").cloned().unwrap_or(Value::Null);
        if !pyval::py_eq(&before, &after) {
            Box::pin(lifecycle::save(ctx, &mut u)).await?;
        }
    }
    Ok(())
}

/// Argumen teks wajib `replicate_role(self, cur_role, new_role)`.
fn str_arg(args: &Map<String, Json>, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

/// `TypeError` Python untuk argumen posisional wajib yang tidak diberikan.
fn missing_args(missing: &[&str]) -> FrappeError {
    let names: Vec<String> = missing.iter().map(|m| format!("'{m}'")).collect();
    let msg = match names.as_slice() {
        [one] => format!("Role.replicate_role() missing 1 required positional argument: {one}"),
        [a, b] => {
            format!("Role.replicate_role() missing 2 required positional arguments: {a} and {b}")
        }
        _ => "Role.replicate_role() missing required positional arguments".to_owned(),
    };
    FrappeError::new(ExcType::TypeError, msg)
}

/// Parameter `replicate_role(self, cur_role: str, new_role: str)` (urutan anotasi).
const REPLICATE_PARAMS: [&str; 2] = ["cur_role", "new_role"];

/// Method dokumen `replicate_role(cur_role, new_role)` lewat `run_method` (G3-fix-u, K-M5-45 a): kwargs dari
/// `run_doc_method` (v1 `**args` atau satu argumen posisional yang dipetakan pemanggil ke `cur_role`, v2
/// `get_newargs`). Urutan upstream: `validate_argument_types` whitelist (`typing_validations.py:
/// transform_parameter_types`, anotasi `str`, pydantic tanpa koersi angka) untuk argumen yang ada, lalu binding
/// CPython (key tak dikenal, lalu argumen wajib yang hilang).
fn replicate_role_method<'a>(
    ctx: &'a mut Ctx,
    _st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        for k in REPLICATE_PARAMS {
            if let Some(v) = args.get(k)
                && !v.is_string()
            {
                return Err(FrappeError::new(
                    ExcType::FrappeTypeError,
                    format!(
                        "Argument '{k}' in 'frappe.core.doctype.role.role.Role.replicate_role' should be of type \
                         'str' but got '{}' instead.",
                        karat_db::query::py::type_name(v)
                    ),
                ));
            }
        }
        if let Some(key) = args
            .keys()
            .find(|k| !REPLICATE_PARAMS.contains(&k.as_str()))
        {
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("Role.replicate_role() got an unexpected keyword argument '{key}'"),
            ));
        }
        let missing: Vec<&str> = REPLICATE_PARAMS
            .into_iter()
            .filter(|k| !args.contains_key(*k))
            .collect();
        if !missing.is_empty() {
            return Err(missing_args(&missing));
        }
        let cur_role = str_arg(&args, "cur_role").unwrap_or_default();
        let new_role = str_arg(&args, "new_role").unwrap_or_default();
        Ok(replicate_role(ctx, &cur_role, &new_role)
            .await?
            .map(Json::String))
    })
}

/// `replicate_role(cur_role, new_role)` (91-116): `only_for("System Manager")`; role baru sudah ada ->
/// `frappe.errprint("Role {new_role} already exist.")` (masuk `exc` respons, hasil None); selain itu insert Role
/// `{role_name: new_role}`, lalu setiap aturan `get_permissions(role=cur_role)` (= `permissions.py:get_all_perms`):
/// `setup_custom_perms(perm.parent)` dan insert Custom DocPerm salinan dengan `role = new_role` (`name`, `creation`,
/// `modified`, `modified_by`, `owner` dikosongkan; insert memeriksa izin `create` session user). `linked_doctypes`
/// yang dihitung `get_permissions` dibuang sebelum insert, jadi tidak dihitung.
pub async fn replicate_role(
    ctx: &mut Ctx,
    cur_role: &str,
    new_role: &str,
) -> FrappeResult<Option<String>> {
    karat_perm::roles::only_for(ctx, &["System Manager"], true).await?;
    let exists = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabRole` WHERE `name` = ? LIMIT 1",
        &[Value::from(new_role)],
    )
    .await?;
    if exists
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(pyval::truthy)
    {
        ctx.error_log
            .push(format!("Role {new_role} already exist."));
        return Ok(None);
    }
    let mut values = IndexMap::new();
    values.insert("role_name".to_owned(), Value::from(new_role));
    let mut role = DocState::from_values(ctx, DOCTYPE, values).await?;
    Box::pin(lifecycle::insert(ctx, &mut role)).await?;
    let new_name = doc_name(&role);

    let perms = karat_perm::perm_list::get_all_perms(ctx, cur_role).await?;
    for perm in perms {
        if let Some(parent) = row_text(&perm, "parent") {
            crate::perm_admin::setup_custom_perms(ctx, &parent).await?;
        }
        let mut values: IndexMap<String, Value> = perm.into_iter().collect();
        for k in ["name", "creation", "modified", "modified_by", "owner"] {
            values.insert(k.to_owned(), Value::Null);
        }
        values.insert("role".to_owned(), Value::from(new_name.as_str()));
        let mut st = DocState::from_values(ctx, crate::custom_docperm::DOCTYPE, values).await?;
        Box::pin(lifecycle::insert(ctx, &mut st)).await?;
    }
    Ok(Some(new_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registri_mengklaim_hook_tanpa_rename() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(RoleController.events(), EVENTS);
        assert!(!EVENTS.contains(&Event::BeforeRename));
        assert_eq!(RoleController.methods().len(), 1);
    }

    #[test]
    fn pesan_argumen_hilang_seperti_python() {
        assert_eq!(
            missing_args(&["new_role"]).message,
            "Role.replicate_role() missing 1 required positional argument: 'new_role'"
        );
        assert_eq!(
            missing_args(&["cur_role", "new_role"]).message,
            "Role.replicate_role() missing 2 required positional arguments: 'cur_role' and 'new_role'"
        );
    }
}
