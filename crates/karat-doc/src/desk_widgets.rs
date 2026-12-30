//! Desk widget documents (FR-DESK-2/6, M4-D6, M4-D18, stage S5b N7): Number Card, Dashboard Chart, and Dashboard
//! Settings.
//!
//! - The registry status of all three is in [`crate::dashboards`].
//! - `desk/doctype/dashboard_settings/dashboard_settings.py:create_dashboard_settings` (insert, then commit).
//! - `utils/dashboard.py:update_last_synced_on` (body of the job that `cache_source` enqueues, DEV-29).

use crate::{AsDict, DocState};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::dbutil;
use serde_json::Value as Json;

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
/// `user` comes from the client as is (without a permission check, like upstream). The result of
/// `Document.__json__` = `as_dict(no_nulls=
/// True)`; `None` when it already exists.
pub async fn create_dashboard_settings(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<Json>> {
    if exists(ctx, "Dashboard Settings", user).await? {
        return Ok(None);
    }
    let mut st = DocState::new_doc(ctx, "Dashboard Settings").await?;
    st.doc.set("name", Value::from(user));
    st.flags.ignore_permissions = true;
    crate::lifecycle::insert(ctx, &mut st).await?;
    let doc = crate::as_dict(&st.doc, &st.metas, AsDict { no_nulls: true })?;
    commit(ctx).await?;
    Ok(Some(Json::Object(doc)))
}

/// `frappe.db.commit()` in the middle of the handler: after-commit items that are ready run at that moment
/// (M4-D10).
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
