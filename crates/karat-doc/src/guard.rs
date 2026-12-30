//! Fail-closed guard of the lifecycle (ADR 0004, M3-D3, M3-D5).
//!
//! - Controller status ([`crate::controller::Status`]): the save, submit, cancel, and delete paths of a DocType
//!   that may not be used for that use are answered with D-4 (STUB S-DOC-12).
//! - Automation configuration (STUB S-DOC-08): upstream runs it from `Document.run_method` (`run_notifications`,
//!   `run_webhooks`, `run_automations`) and from frappe's `doc_events["*"]` handlers ([`crate::doc_events`]). All
//!   of them are no-ops when there is no configuration row for that DocType; Karat refuses (D-4) when there is one,
//!   before it writes anything. Workflow is ported since M6 S15 ([`crate::workflow`]) and is only refused when it
//!   uses an M7 part (S-DOC-24). `update_global_search` is ported since M5 S9 ([`crate::global_search`], called by
//!   `lifecycle::run_post_save_methods`), so it is no longer guarded here.
//! - Server Script is not part of this guard since M6 S2: its gate is per event
//!   ([`crate::server_script::doc_event_gate`], 403 like Frappe with Server Script off, DEV-62), called by
//!   [`crate::dispatch`] at the point where that event runs. Only [`precheck_save`] checks it earlier, for events
//!   that the path is certain to run.
//!
//! Reading the configuration must not become the first consistent read of the request transaction before
//! `getseries` (M3-D5): the result of [`GUARD_SQL`] per DocType is kept in the L1 cache with an epoch
//! ([`EpochMap`], kind `CacheKind::Meta`: dropped together with the meta, the harness `PUBLISH All`, and a restore;
//! M3-D14), its misses are read through a detached connection ([`karat_db::detached`]). `installed_apps` for the
//! hooks manifest is filled in the same way ([`hooks`]).

use crate::controller::{self, Event, Use};
use crate::{Metas, dispatch};
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, DocMeta, FrappeError, FrappeResult, Value};
use karat_sdk::hooks::Hooks;
use std::sync::Arc;

/// Active configuration that makes upstream do something when this DocType is saved, one row per source
/// (parameter: the DocType name 7 times). Column `src` = name of the source ([`Source`]).
pub const GUARD_SQL: &str = "\
(SELECT 'Notification' AS `src` FROM `tabNotification` WHERE `enabled` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Webhook' FROM `tabWebhook` WHERE `enabled` = 1 AND `webhook_doctype` = ? LIMIT 1) \
UNION ALL (SELECT 'Automation Flow' FROM `tabAutomation Flow` WHERE `enabled` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Assignment Rule' FROM `tabAssignment Rule` WHERE `disabled` = 0 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Milestone Tracker' FROM `tabMilestone Tracker` WHERE `disabled` = 0 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Workflow' FROM `tabWorkflow` WHERE `is_active` = 1 AND `document_type` = ? LIMIT 1) \
UNION ALL (SELECT 'Flow Trigger' FROM `tabFlow Trigger` WHERE `enabled` = 1 AND `event` = 'DocType Event' AND `target_doctype` = ? LIMIT 1) \
UNION ALL (SELECT 'User Type' FROM `tabUser Type` WHERE `is_standard` = 0 LIMIT 1)";

/// Configuration sources in [`GUARD_SQL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `run_notifications` (`document.py:1589`).
    Notification,
    /// `run_webhooks` (`integrations/doctype/webhook/__init__.py`).
    Webhook,
    /// `run_automations` (`automation/doctype/automation_flow`).
    AutomationFlow,
    /// `assignment_rule.apply`/`update_due_date`.
    AssignmentRule,
    /// `milestone_tracker.evaluate_milestone`.
    MilestoneTracker,
    /// `workflow_action.process_workflow_actions`.
    Workflow,
    /// `flow.triggers.dispatch`.
    FlowTrigger,
    /// `user_type.apply_permissions_for_non_standard_user_type`.
    UserType,
}

impl Source {
    pub const ALL: [Source; 8] = [
        Source::Notification,
        Source::Webhook,
        Source::AutomationFlow,
        Source::AssignmentRule,
        Source::MilestoneTracker,
        Source::Workflow,
        Source::FlowTrigger,
        Source::UserType,
    ];

    /// Value of the column `src`.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Notification => "Notification",
            Source::Webhook => "Webhook",
            Source::AutomationFlow => "Automation Flow",
            Source::AssignmentRule => "Assignment Rule",
            Source::MilestoneTracker => "Milestone Tracker",
            Source::Workflow => "Workflow",
            Source::FlowTrigger => "Flow Trigger",
            Source::UserType => "User Type",
        }
    }

    pub fn from_name(s: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|x| x.as_str() == s)
    }
}

/// Active configuration sources for one DocType (order of [`GUARD_SQL`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveConfig(pub Vec<Source>);

impl ActiveConfig {
    pub fn has(&self, src: Source) -> bool {
        self.0.contains(&src)
    }

    pub fn first(&self) -> Option<Source> {
        self.0.first().copied()
    }
}

struct GuardCache(EpochMap<Arc<ActiveConfig>>);

impl Default for GuardCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// Configuration rows per DocType: through a detached connection (M3-D5: not the first consistent read of the
/// request transaction), or through the request transaction when it has already written configuration or meta, so
/// that its own writes are visible like upstream. The second kind must not enter L1 (K-M6-77 e).
pub(crate) async fn config_sql(
    ctx: &mut Ctx,
    query: &str,
    params: &[Value],
) -> FrappeResult<Vec<karat_db::Row>> {
    if ctx.db.has_meta_writes() {
        return Ok(karat_db::sql(&mut ctx.db, query, params).await?);
    }
    let site = ctx.site.clone();
    Ok(karat_db::detached::sql(&site, &mut ctx.db, query, params).await?)
}

/// Active configuration for `doctype` (L1 cache, misses through [`config_sql`]).
pub async fn active_config(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<ActiveConfig>> {
    let cache = ctx.site.ext.get_or_default::<GuardCache>();
    if let Some(found) = cache.0.get(&ctx.site.epochs, doctype) {
        return Ok(found);
    }
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let dt = Value::from(doctype);
    let params: Vec<Value> = std::iter::repeat_n(dt, 7).collect();
    let own_writes = ctx.db.has_meta_writes();
    let rows = config_sql(ctx, GUARD_SQL, &params).await?;
    let mut found = Vec::new();
    for row in &rows {
        let src = row.get("src").map(crate::pyval::cstr).unwrap_or_default();
        let Some(s) = Source::from_name(&src) else {
            return Err(FrappeError::internal(format!("GUARD_SQL: source {src:?}")));
        };
        found.push(s);
    }
    let config = Arc::new(ActiveConfig(found));
    if !own_writes {
        cache
            .0
            .insert(&ctx.site.epochs, stamp, doctype.to_owned(), config.clone());
    }
    Ok(config)
}

struct AppsCache(EpochMap<Arc<Vec<String>>>);

impl Default for AppsCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::InstalledApps))
    }
}

/// `frappe.get_hooks()` for this site. `installed_apps` is cached separately (kind `InstalledApps`, also dropped by
/// `clear_installed_apps`); misses are read through a detached connection (M3-D5), not through the request
/// transaction like [`karat_sdk::hooks::site_hooks`]. A replacement list
/// ([`karat_db::globals::with_installed_apps`]) takes precedence.
pub async fn hooks(ctx: &mut Ctx) -> FrappeResult<Arc<Hooks>> {
    const KEY: &str = "installed_apps";
    if let Some(apps) = karat_db::globals::replaced_installed_apps() {
        return karat_sdk::hooks::get_hooks(&apps).map_err(FrappeError::internal);
    }
    let cache = ctx.site.ext.get_or_default::<AppsCache>();
    let apps = match cache.0.get(&ctx.site.epochs, KEY) {
        Some(apps) => apps,
        None => {
            let stamp = ctx.site.epochs.stamp(CacheKind::InstalledApps);
            let site = ctx.site.clone();
            let rows = karat_db::detached::sql(
                &site,
                &mut ctx.db,
                "select `defvalue` from `tabDefaultValue` where `parent` = '__global' and `defkey` = ? limit 1",
                &[Value::from(KEY)],
            )
            .await?;
            let raw = rows.first().and_then(|r| match r.get("defvalue") {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            });
            let apps = Arc::new(karat_db::globals::parse_installed_apps(raw.as_deref())?);
            cache
                .0
                .insert(&ctx.site.epochs, stamp, KEY.to_owned(), apps.clone());
            apps
        }
    };
    karat_sdk::hooks::get_hooks(apps.as_slice()).map_err(FrappeError::internal)
}

/// D-4 for active automation configuration (STUB S-DOC-08).
pub fn config_not_implemented(meta_name: &str, src: Source) -> FrappeError {
    // STUB S-DOC-08: Notification, Webhook, automation, non-standard User Type.
    FrappeError::not_implemented(format!(
        "saving {meta_name} with an active {}",
        src.as_str()
    ))
}

/// The controller status allows the use `use_` (D-4 S-DOC-12 when not).
pub fn check_status(meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    if controller::is_plain(meta, use_) {
        return Ok(());
    }
    let what = match use_ {
        Use::Load => "loading",
        Use::Save | Use::InternalInsert => "saving",
        Use::Submit => "submit",
        Use::Cancel => "cancel",
        Use::Delete => "deleting",
    };
    // STUB S-DOC-12: the Python controller of this DocType is not ported yet (ADR 0004).
    Err(FrappeError::not_implemented(format!(
        "{what} {} (Python controller)",
        meta.name
    )))
}

/// Check before insert/update/submit/cancel/discard: controller status and automation configuration in the DB.
/// DocType-specific `doc_events` and `*` handlers are checked per event by [`crate::dispatch`]; Attach attachments
/// by the handler `attach_files_to_document` ([`crate::doc_events`], S-DOC-17). Global search is no longer guarded
/// (M5 S9, M5-D16 b): `update_global_search` is real for the parent and every child row (review finding L1a-21).
pub async fn check_save(ctx: &mut Ctx, metas: &Metas, use_: Use) -> FrappeResult<()> {
    check_status(&metas.parent, use_)?;
    check_config(ctx, &metas.parent, use_).await
}

/// Check before `delete_doc` (used by S12): controller status for `Use::Delete` and automation configuration.
pub async fn check_delete(ctx: &mut Ctx, meta: &DocMeta) -> FrappeResult<()> {
    check_status(meta, Use::Delete)?;
    check_config(ctx, meta, Use::Delete).await
}

/// Pre-check of [`check_save`] without a document (K-M5-69, K-M5-70; review G4 G4B-1, G4B-2): controller status for
/// `use_` and active automation configuration (all sources of [`GUARD_SQL`], including the global non-standard User
/// Type) for the DocType `meta`. Used by paths that save or insert a document of that DocType after a commit in the
/// middle or only for some inputs (e.g. Error Log in `reset_password`, saving User in `update_password`, Activity
/// Log in `login_feed`), so that the D-4 of S-DOC-08 comes before the first commit and is the same for every input.
///
/// An active Server Script of type DocType Event on that DocType is answered with 403 here only for events that the
/// path `use_` is certain to run ([`sure_events`]); scripts of other events (e.g. "After Insert" when the save may
/// be an update) are answered at the point of their event by [`crate::dispatch`], like upstream. Deliberate
/// difference (DEV-62): for conditional side writes, the 403 can come before the commit in the middle, or appear
/// although that write does not happen in the end.
pub async fn precheck_save(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    check_status(meta, use_)?;
    check_config(ctx, meta, use_).await?;
    for ev in sure_events(use_) {
        crate::server_script::doc_event_gate(ctx, &meta.name, ev.as_str()).await?;
    }
    Ok(())
}

/// Pre-check of `frappe.delete_doc(doctype, ..., force=True)` without a document, for the orphan documents of
/// `karat migrate` (M6 S10): the guards read by [`crate::delete`], including the Deleted Document and Comment that
/// it writes. Deleting a DocType does not run document events, so its automation configuration is not included.
pub async fn precheck_delete(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    if doctype == crate::doctype::DOCTYPE {
        check_status(&meta, Use::Delete)?;
    } else {
        dispatch::check_guard(ctx, &meta, Use::Delete).await?;
    }
    precheck_after_ddl(ctx, &["Comment"], &["Deleted Document"]).await
}

/// DocType `insert_perm_log` ([`crate::perm_log`]).
pub(crate) const PERMISSION_LOG: &str = "Permission Log";

/// Pre-check of the side documents written after the first DDL commit (`frappe.db.updatedb`) of a DocType, Custom
/// Field, and Customize Form save (ADR 0003 "Perluasan K-M5-70", M6-D12). `inserts` are written through
/// `Document.insert`, `db_inserts` through `db_insert` (Permission Log, Deleted Document). The guard is the same
/// one that the insert itself reads ([`dispatch::check_guard`]), so a source that is silent according to the
/// process flags does not refuse a migration. Patches and app installation are skipped: almost all sources are
/// silent there, and an error at any point stops the process.
pub(crate) async fn precheck_after_ddl(
    ctx: &mut Ctx,
    inserts: &[&str],
    db_inserts: &[&str],
) -> FrappeResult<()> {
    if ctx.flags.in_patch || ctx.flags.in_install.is_some() {
        return Ok(());
    }
    for doctype in inserts {
        let meta = karat_meta::get_meta(ctx, doctype).await?;
        dispatch::check_guard(ctx, &meta, Use::InternalInsert).await?;
        for ev in sure_events(Use::InternalInsert) {
            crate::server_script::doc_event_gate(ctx, doctype, ev.as_str()).await?;
        }
    }
    for doctype in db_inserts {
        if *doctype == PERMISSION_LOG && ctx.flags.in_migrate {
            // `insert_perm_log` writes nothing during a migration.
            continue;
        }
        // Without the lifecycle: only `before_naming` and `autoname`, with the event guard of [`dispatch::run_method`].
        let active = dispatch::active_sources(ctx, doctype).await?;
        let blocking = [
            Source::Notification,
            Source::Webhook,
            Source::AutomationFlow,
        ]
        .into_iter()
        .find(|src| active.contains(src));
        if let Some(src) = blocking {
            return Err(config_not_implemented(doctype, src));
        }
    }
    Ok(())
}

/// Inserting a new document in this request creates a Document Follow for the session user
/// (`model/document.py:insert` 763-765, `document_follow.py:_follow_document`); Administrator cannot follow.
pub(crate) async fn follows_created_documents(ctx: &mut Ctx) -> FrappeResult<bool> {
    if ctx.user == "Administrator" {
        return Ok(false);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `name` = ? AND `follow_created_documents` = 1 \
         AND `document_follow_notify` = 1",
        &[Value::from(ctx.user.as_str())],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// Document events that `use_` is certain to run without looking at the document, in order (`document.py:insert`
/// 677, `run_before_save_methods` 1712, `run_post_save_methods` 1766). `Save` can be an insert or an update and can
/// come with submit/cancel, so only events that are in both.
fn sure_events(use_: Use) -> &'static [Event] {
    match use_ {
        Use::InternalInsert => &[
            Event::BeforeInsert,
            Event::BeforeValidate,
            Event::Validate,
            Event::AfterInsert,
            Event::OnUpdate,
        ],
        Use::Save => &[Event::BeforeValidate, Event::Validate, Event::OnUpdate],
        Use::Load | Use::Submit | Use::Cancel | Use::Delete => &[],
    }
}

async fn check_config(ctx: &mut Ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()> {
    let config = active_config(ctx, &meta.name).await?;
    check_sources(ctx, meta, use_, &config.0).await
}

/// D-4 for the first source in `sources` that is not ported yet. Workflow is ported except for its M7 part
/// ([`crate::workflow::check_ported`]); deleting a document does not run that part.
pub(crate) async fn check_sources(
    ctx: &mut Ctx,
    meta: &DocMeta,
    use_: Use,
    sources: &[Source],
) -> FrappeResult<()> {
    for src in sources {
        match src {
            Source::Workflow if use_ == Use::Delete => {}
            Source::Workflow => crate::workflow::check_ported(ctx, &meta.name).await?,
            _ => return Err(config_not_implemented(&meta.name, *src)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_round_trip_and_sql() {
        for s in Source::ALL {
            assert_eq!(Source::from_name(s.as_str()), Some(s));
            assert!(GUARD_SQL.contains(&format!("'{}'", s.as_str())), "{s:?}");
        }
        assert_eq!(GUARD_SQL.matches('?').count(), 7);
        for table in GUARD_SQL.split('`').filter(|t| t.starts_with("tab")) {
            assert!(karat_core::tx::CONFIG_TABLES.contains(&table), "{table}");
        }
        let c = ActiveConfig(vec![Source::Workflow, Source::UserType]);
        assert!(c.has(Source::UserType) && !c.has(Source::Notification));
        assert_eq!(c.first(), Some(Source::Workflow));
    }
}
