//! Dokumen widget Desk (FR-DESK-2/6, M4-D6, M4-D18, tahap S5b N7): Number Card, Dashboard Chart, dan Dashboard
//! Settings.
//!
//! - Status registri (ADR 0004): Number Card dan Dashboard Chart `Internal(Load)` untuk `getdoc` workspace (manifest
//!   `core_controllers.v16.63.1.json`: hook keduanya `autoname`/`on_update`/`validate`, tanpa `onload`), Dashboard
//!   Settings `Internal(InternalInsert)` untuk insert `create_dashboard_settings` (manifest tanpa hook). Simpan dari
//!   klien tetap D-4 S-DOC-12.
//! - `desk/doctype/dashboard_settings/dashboard_settings.py:create_dashboard_settings` (insert lalu commit).
//! - `utils/dashboard.py:update_last_synced_on` (badan job yang di-enqueue `cache_source`, DEV-29).

use crate::controller::{ControllerRegistry, Use};
use crate::{AsDict, DocState};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::dbutil;
use serde_json::Value as Json;

/// DocType yang statusnya diatur modul ini (uji registri `controller.rs`).
pub const DOCTYPES: [&str; 3] = ["Dashboard Chart", "Dashboard Settings", "Number Card"];

const LOAD: &[Use] = &[Use::Load];
const INTERNAL_INSERT: &[Use] = &[Use::InternalInsert];

/// Daftarkan status widget di registri bawaan ([`ControllerRegistry::builtin`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.internal("Number Card", LOAD)
        .internal("Dashboard Chart", LOAD)
        .internal("Dashboard Settings", INTERNAL_INSERT);
}

/// `create_dashboard_settings(user)`:
///
/// ```python
/// if not frappe.db.exists("Dashboard Settings", user):
///     doc = frappe.new_doc("Dashboard Settings")
///     doc.name = user
///     doc.insert(ignore_permissions=True)
///     frappe.db.commit()
///     return doc
/// ```
///
/// `user` dari klien apa adanya (tanpa cek izin, seperti upstream). Hasil `Document.__json__` = `as_dict(no_nulls=
/// True)`; `None` bila sudah ada.
pub async fn create_dashboard_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<Json>> {
    if exists(ctx, "Dashboard Settings", user).await? {
        return Ok(None);
    }
    let mut st = DocState::new_doc(ctx, "Dashboard Settings").await?;
    st.doc.set("name", Value::from(user));
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    crate::lifecycle::insert(ctx, &mut st).await?;
    let doc = crate::as_dict(&st.doc, &st.metas, AsDict { no_nulls: true })?;
    commit(ctx).await?;
    Ok(Some(Json::Object(doc)))
}

/// `frappe.db.commit()` di tengah handler: item after-commit yang siap dijalankan saat itu (M4-D10).
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `frappe.db.exists(doctype, name)` (truthy).
async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let dn = Json::String(name.to_owned());
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::exists(
            &mut env,
            &Json::String(doctype.to_owned()),
            Some(&dn),
            false,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(res
        .map_err(FrappeError::from)?
        .is_some_and(|v| karat_core::pystr::truthy(&v.to_json())))
}

/// `update_last_synced_on(chart_name, synced_on)`:
///
/// ```python
/// with suppress(frappe.QueryDeadlockError):
///     frappe.db.set_value("Dashboard Chart", chart_name, "last_synced_on", synced_on, update_modified=False)
/// ```
pub async fn update_last_synced_on(
    ctx: &mut Ctx,
    chart_name: &str,
    synced_on: &str,
) -> FrappeResult<()> {
    let site = ctx.site.clone();
    let dn = Json::String(chart_name.to_owned());
    let values = [("last_synced_on".to_owned(), Value::from(synced_on))];
    let opts = dbutil::SetOpts {
        update_modified: false,
        ..dbutil::SetOpts::default()
    };
    let mut log = Vec::new();
    let res = {
        let mut env = karat_meta::query_env::CtxEnv::new(ctx);
        dbutil::set_value(
            &mut env,
            &site,
            "Dashboard Chart",
            Some(&dn),
            &values,
            &opts,
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    match res.map_err(FrappeError::from) {
        Err(e) if e.exc == ExcType::QueryDeadlockError => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_widget() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.internal_doctypes(), DOCTYPES.to_vec());
    }
}
