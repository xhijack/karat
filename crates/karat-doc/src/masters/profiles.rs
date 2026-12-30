//! Role Profile (`core/doctype/role_profile/role_profile.py`) and Module Profile
//! (`core/doctype/module_profile/module_profile.py`). Both re-save the Users that use them, in a job.

use super::dbapi::{self, field, pluck};
use crate::controller::{ControllerRegistry, DocController, Event, PermLogOptions, Use};
use crate::submission_queue::{
    EXECUTE_ACTION, add_action_failed, check_if_locked, commit, lock, unlock,
};
use crate::{DocState, child, guard, lifecycle, pyval, user};
use karat_core::after_commit::{AfterRollback, FsUndo};
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_perm::HasPerm;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const ROLE_PROFILE: &str = "Role Profile";
pub const MODULE_PROFILE: &str = "Module Profile";
/// The `queue_action` action of both DocTypes.
pub const UPDATE_ALL_USERS: &str = "update_all_users";
const USER_ROLE_PROFILE: &str = "User Role Profile";
const BLOCK_MODULES: &str = "block_modules";

struct RoleProfile;
struct ModuleProfile;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(ROLE_PROFILE, Arc::new(RoleProfile));
    reg.port(MODULE_PROFILE, Arc::new(ModuleProfile));
}

impl DocController for RoleProfile {
    fn events(&self) -> &'static [Event] {
        &[Event::Autoname, Event::OnUpdate]
    }

    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        Some(PermLogOptions {
            fields: Some(&["roles"]),
            ..PermLogOptions::default()
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Autoname => {
                    let name = st.doc.get("role_profile").cloned().unwrap_or(Value::Null);
                    st.doc.set("name", name);
                }
                Event::OnUpdate => queue_update(ctx, st, QueueName::Long).await?,
                _ => return Err(dbapi::unclaimed(ROLE_PROFILE, ev)),
            }
            Ok(None)
        })
    }
}

impl DocController for ModuleProfile {
    fn events(&self) -> &'static [Event] {
        &[Event::OnUpdate, Event::Onload]
    }

    fn perm_log_options(&self, _st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        Some(PermLogOptions {
            fields: Some(&[BLOCK_MODULES]),
            ..PermLogOptions::default()
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Onload => {
                    let perm = HasPerm::new(MODULE_PROFILE, "write").doc(&st.doc).quiet();
                    if karat_perm::has_permission(ctx, perm).await? {
                        let names = user::get_blockable_module_names(ctx, &modules(st)).await?;
                        user::set_onload(st, "all_modules", json!(names));
                    }
                }
                Event::OnUpdate => queue_update(ctx, st, QueueName::Default).await?,
                _ => return Err(dbapi::unclaimed(MODULE_PROFILE, ev)),
            }
            Ok(None)
        })
    }
}

fn modules(st: &DocState) -> Vec<String> {
    let rows = st.doc.children.get(BLOCK_MODULES);
    rows.into_iter()
        .flatten()
        .filter_map(|r| r.get("module").map(pyval::cstr))
        .collect()
}

/// `self.queue_action("update_all_users", now=in_install, enqueue_after_commit=True, queue=...)`.
async fn queue_update(ctx: &mut Ctx, st: &DocState, queue: QueueName) -> FrappeResult<()> {
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    if ctx.flags.in_install.is_some() {
        return update_all_users(ctx, st).await;
    }
    precheck_users(ctx, &doctype, &pyval::cstr(&name)).await?;
    check_if_locked(ctx, st)?;
    let path = lock(ctx, &doctype, &name)?;
    ctx.db
        .after_rollback(AfterRollback::Fs(FsUndo::Remove(path)));
    let mut req = EnqueueRequest::new(EXECUTE_ACTION);
    req.queue = queue;
    req.enqueue_after_commit = true;
    for (key, value) in [
        ("__doctype", json!(doctype)),
        ("__name", name.to_json()),
        ("__action", json!(UPDATE_ALL_USERS)),
    ] {
        req.kwargs.insert(key.to_owned(), value);
    }
    ctx.enqueue(req).await?;
    Ok(())
}

/// A User branch that is not ported yet is rejected when the profile is saved, not later in the job.
async fn precheck_users(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()> {
    let (holder, filters) = match doctype {
        ROLE_PROFILE => (USER_ROLE_PROFILE, json!({ "role_profile": name })),
        _ => (user::DOCTYPE, json!({ "module_profile": name })),
    };
    if dbapi::exists(ctx, holder, &filters).await? {
        let meta = karat_meta::get_meta(ctx, user::DOCTYPE).await?;
        guard::precheck_save(ctx, &meta, Use::Save).await?;
    }
    Ok(())
}

/// `model/document.py:execute_action(doctype, name, "update_all_users")` in the worker. An error of the action becomes
/// a Comment; a D-4 is also passed on, so that the job is recorded as failed.
pub async fn execute_update(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()> {
    let st = dbapi::get_doc(ctx, doctype, &pyval::cstr(name)).await?;
    unlock(ctx, doctype, name);
    if let Err(err) = update_all_users(ctx, &st).await {
        add_action_failed(ctx, doctype, name, &err).await?;
        if err.exc == ExcType::NotImplementedError {
            commit(ctx).await?;
            return Err(err);
        }
    }
    lifecycle::notify_update(ctx, &st);
    Ok(())
}

async fn update_all_users(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    match st.doc.doctype.as_str() {
        ROLE_PROFILE => sync_roles(ctx, &field(st, "name")).await,
        MODULE_PROFILE => sync_modules(ctx, st).await,
        other => Err(FrappeError::internal(format!(
            "{other} has no update_all_users"
        ))),
    }
}

/// Saving a User again syncs its roles (`User.populate_role_profile_roles`).
async fn sync_roles(ctx: &mut Ctx, profile: &str) -> FrappeResult<()> {
    let filters = json!({ "role_profile": profile });
    for name in pluck(ctx, USER_ROLE_PROFILE, filters, "parent").await? {
        let mut doc = dbapi::get_doc(ctx, user::DOCTYPE, &name).await?;
        lifecycle::save(ctx, &mut doc).await?;
    }
    Ok(())
}

/// As upstream, a User that has no blocked modules yet is not synced (join on `Block Module`).
async fn sync_modules(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `tabUser`.`name`, `tabBlock Module`.`module` FROM `tabUser` JOIN `tabBlock Module` \
         ON `tabUser`.`name` = `tabBlock Module`.`parent` WHERE `tabUser`.`module_profile` = ?",
        &[Value::Str(field(st, "name"))],
    )
    .await?;
    let mut current: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in &rows {
        if let (Some(name), Some(module)) = (dbapi::text(row, "name"), dbapi::text(row, "module")) {
            current.entry(name).or_default().insert(module);
        }
    }
    let wanted: BTreeSet<String> = modules(st).into_iter().collect();
    for (name, blocked) in current {
        if blocked == wanted {
            continue;
        }
        let mut doc = dbapi::get_doc(ctx, user::DOCTYPE, &name).await?;
        let rows: Vec<Json> = wanted.iter().map(|m| json!({ "module": m })).collect();
        let rows = Value::Json(Json::Array(rows));
        child::set_table(&mut doc.doc, &doc.metas, BLOCK_MODULES, rows)?;
        lifecycle::save(ctx, &mut doc).await?;
    }
    Ok(())
}
