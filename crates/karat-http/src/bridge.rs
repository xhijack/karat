//! Bridges between crates installed through [`crate::Registry`] (M2-D7, the pattern of [`crate::SessionLayer`]).
//!
//! The M2 crate graph: `core <- db <- http <- sdk <- meta <- perm <- doc <- desk`; `auth -> perm` is allowed,
//! `doc -> auth` stays. A lower crate that needs a service of a higher crate calls it through the traits here:
//!
//! | Trait | Implementation (stage) | Users |
//! | --- | --- | --- |
//! | [`PermBridge`] | `karat-perm` (S8), registered by `karat-cli` (S9) | `karat-http` `handle_exception` (`handle_does_not_exist_error`, S11), `karat-meta` kanban and `masked_fields` of the form meta (S9) |
//! | [`AuthEvents`] | `karat-doc/src/activity_log.rs` (S12), registered by `karat-cli` | `karat-auth` (Activity Log login/logout/failed) |
//! | [`MethodCaller`] | `karat-http` (S11, on top of the registry; the pipeline puts `Arc<dyn MethodCaller>` in `ctx.ext`) | `karat-desk` REST (`frappe.call` to `frappe.client.get_list`) |
//! | [`RealtimeSink`] | the `karat-realtime` Redis publisher (S12), registered by `karat_realtime::register` through [`Registry::realtime_sink`]; without a registration (tests) [`crate::after_commit::DiscardSink`] drops | `karat-doc` `notify_update`, `delete_bulk`, attachment Comments; the after-commit runner |
//! | [`MigrationGate`] | `karat-cli/src/serve_versions.rs` (M6 S16), registered by `karat_cli::registry` | `pipeline::setup_maintenance`, the `karat-realtime` identity lookup, scheduled jobs and the scheduler status; the scheduler and worker through [`site_gate`] |
//! | `AfterCommitFlush` (`karat-core`) | [`crate::after_commit::CommitFlush`] (body S12, M4-D10) | `Ctx::flush_after_commit` (S9 `delete_bulk`) |
//!
//! The pipeline calls [`install`] in every request (after `ServerPaths`), so that handlers that only receive a `Ctx`
//! read the bridges from `ctx.ext` through [`perm_bridge`], [`auth_events`], [`method_caller`], [`realtime_sink`].
//! Tests outside the pipeline insert them themselves: `ctx.ext.insert(Arc::new(X) as Arc<dyn PermBridge>)`.
//!
//! REST endpoints (`/api/resource`, `/api/v2/...`) are registered by feature crates through
//! [`crate::Registry::api_endpoint`] with the key [`Endpoint`] (the werkzeug rule table is in the S11 router).

use crate::registry::{MethodResult, Registry};
use karat_core::after_commit::{AfterCommitFlush, Realtime};
use karat_core::patch_state::MigrationState;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{
    BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, RequestHead, SingleDoc, Site,
};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Permission services for crates below `karat-perm`.
pub trait PermBridge: Send + Sync + 'static {
    /// `permissions.py:check_doctype_permission(doctype, ptype)`: save `message_log`, empty it,
    /// `frappe.has_permission(doctype, ptype, throw=True, ignore_share_permissions=True)`. Passes: `Ok(())` and
    /// `message_log` is restored. Fails: `ctx.flags.disable_traceback = true`, `message_log` holds the new permission
    /// log, `ctx.flags.error_message` is set, then `Err(PermissionError)` without a message (docs/m2/perm.md 2.11).
    fn check_doctype_permission<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        ptype: &'a str,
    ) -> BoxFuture<'a, FrappeResult<()>>;

    /// `frappe.get_list(doctype, fields=fields, filters=filters)` with permissions as `ctx.user`, in the default order
    /// of the meta. `Ok(None)`: a `frappe.PermissionError` was caught (`desk/form/meta.py:load_kanban_column_fields`
    /// then does not fill its asset); the `message_log` effect of `frappe.throw` is left as upstream.
    fn list_values<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        doctype: &'a str,
        fields: &'a [&'a str],
        filters: &'a Json,
    ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>>;

    /// `Meta.get_masked_fields(parenttype)` for the **session user** (`ctx.user`) as a list of fieldnames, in meta
    /// order: fields with `mask` whose permlevel is outside `get_permlevel_access("mask", parenttype)`; empty for
    /// Administrator (`desk/form/meta.py:FormMeta.as_dict`, used by `get_meta_bundle` in `karat-meta`, stage S9).
    fn masked_fields<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        meta: &'a karat_core::DocMeta,
        parenttype: Option<&'a str>,
    ) -> BoxFuture<'a, FrappeResult<Vec<String>>>;
}

/// One entry of `core/doctype/activity_log/activity_log.py:add_authentication_log(subject, user, operation,
/// status)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthLog<'a> {
    pub subject: &'a str,
    pub user: &'a str,
    /// `"Login"` or `"Logout"`.
    pub operation: &'a str,
    /// `"Success"` or `"Failed"`.
    pub status: &'a str,
}

/// Authentication events that write documents (needs `karat-doc`, which depends on `karat-auth`).
pub trait AuthEvents: Send + Sync + 'static {
    /// Insert an Activity Log document in the request transaction (`owner` = `ctx.user` at that moment). The commit
    /// rules belong to the caller (docs/m2/auth.md 2.4).
    fn add_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        log: AuthLog<'a>,
    ) -> BoxFuture<'a, FrappeResult<()>>;

    /// The D-4 pre-check of [`AuthEvents::add_authentication_log`] without side effects (K-M5-75, rule K-M5-70; review
    /// G4 G4B-2 b): the same Activity Log save guard, for callers that insert an Activity Log after a mid-way
    /// commit (`login_feed` in `on_session_creation` after the commit of `Session.start`). The default checks nothing
    /// (test bridges without `karat-doc`).
    fn precheck_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let _ = ctx;
        Box::pin(async { Ok(()) })
    }
}

/// `frappe.call(fn, *args, **kwargs)` on a registered method: `get_newargs`, pydantic type validation,
/// `got multiple values for argument`, required arguments; **without** the whitelist, Guest, and HTTP method checks
/// (docs/m2/api.md 7.2).
pub trait MethodCaller: Send + Sync + 'static {
    fn call<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        args: Vec<Json>,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, MethodResult>;
}

/// Realtime publisher (M4-D1, M4-D10; FR-RT-3, FR-RT-4): counterpart of `frappe.publish_realtime`
/// (`realtime/__init__.py:publish_realtime` 30-90) and `emit_via_redis` (106-122). Crates below `karat-realtime`
/// (`karat-doc`, `karat-desk`) publish through [`publish_realtime`] without depending on the socket server.
///
/// The real implementation belongs to S12 (`karat-realtime`, registered by `karat-cli` through
/// [`Registry::realtime_sink`]): the room is resolved at the call with the session user `ctx.user`, `PublishMode::Now`
/// publishes directly to the channel `<db>|events` (`redis_queue`), `PublishMode::AfterCommit` is queued in `ctx.db` as
/// `AfterCommit::Realtime` (`_realtime_log` dedup per transaction) and then published with [`RealtimeSink::emit`] by
/// the after-commit runner and the flush per commit. Without a registration (tests, a router without `karat-cli`),
/// [`crate::after_commit::DiscardSink`] drops everything. Redis connection errors are swallowed as in `emit_via_redis`
/// (the event is lost, the request still succeeds).
pub trait RealtimeSink: Send + Sync + 'static {
    /// `frappe.publish_realtime(**msg, after_commit=mode == PublishMode::AfterCommit)`.
    fn publish<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        msg: RealtimeMsg,
        mode: PublishMode,
    ) -> BoxFuture<'a, ()>;

    /// Publish an `AfterCommit::Realtime` item that is ready (`flush_realtime_log` -> `emit_via_redis`) for the site
    /// `site` (namespace = site name, channel = `<db_name>|events`).
    fn emit<'a>(&'a self, site: &'a Site, item: Realtime) -> BoxFuture<'a, ()>;
}

/// Whether this binary may serve a site (docs/m6/interfaces.md section 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateState {
    Open,
    /// The site is not migrated yet: read-only like `maintenance_mode` (FR-CLI-12, S18).
    Held,
    /// `app` is installed but not in this binary: its permission hooks cannot run, so the site is not served
    /// (DEV-72).
    Refused {
        app: String,
    },
    /// `installed_apps` is broken, empty, or does not contain `frappe`: the permission hooks that apply are unknown, so
    /// the site is not served either (DEV-72).
    InvalidApps {
        reason: String,
    },
}

/// The site gate per request (R0A-15). CLI commands bypass it on purpose: that is where the state is repaired.
pub trait MigrationGate: Send + Sync + 'static {
    /// Called before the first query of the request transaction, so it must not open it. Its error becomes the request
    /// error: a site whose state cannot be read is never treated as [`GateState::Open`].
    fn check<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<GateState>>;

    /// Details for the log and `karat doctor`.
    fn state<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, Arc<MigrationState>>;
}

/// Endpoints of the werkzeug rules `api/v1.py:url_rules` and `api/v2.py:url_rules` (the prefixes `/api` and `/api/v1`
/// are the same). The router (S11) maps path + method to these variants; REST handlers are registered with
/// [`crate::Registry::api_endpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// `/method/<path:method>` (`handle_rpc_call`, the M1 path).
    V1Rpc,
    /// `GET|QUERY /resource/<doctype>` (`document_list`).
    V1List,
    /// `POST /resource/<doctype>` (`create_doc`).
    V1Create,
    /// `GET /resource/<doctype>/<path:name>/` (`read_doc`).
    V1Read,
    /// `PUT /resource/<doctype>/<path:name>/` (`update_doc`).
    V1Update,
    /// `DELETE /resource/<doctype>/<path:name>/` (`delete_doc`).
    V1Delete,
    /// `POST|QUERY /resource/<doctype>/<path:name>/` (`execute_doc_method`, `run_method`).
    V1DocMethod,
    /// `/mcp` (`handle_mcp`).
    V2Mcp,
    /// `GET /discovery` (`discovery.root`).
    V2DiscoveryRoot,
    /// `GET /discovery/search`.
    V2DiscoverySearch,
    /// `GET /discovery/method`.
    V2DiscoveryMethods,
    /// `GET /discovery/method/<method>`.
    V2DiscoveryMethod,
    /// `GET /discovery/doctype/<doctype>`.
    V2DiscoveryDoctypeMethods,
    /// `GET /discovery/doctype/<doctype>/method/<method>`.
    V2DiscoveryDoctypeMethod,
    /// `/method/login`.
    V2Login,
    /// `POST /method/logout`.
    V2Logout,
    /// `/method/ping` (`frappe.ping`).
    V2Ping,
    /// `POST /method/upload_file`.
    V2UploadFile,
    /// `/method/<method>` (`handle_rpc_call`).
    V2Rpc,
    /// `GET|POST|QUERY /method/run_doc_method`.
    V2RunDocMethod,
    /// `/method/<doctype>/<method>` (`handle_rpc_call` with a doctype).
    V2DoctypeRpc,
    /// `GET|QUERY /document/<doctype>` (`document_list`).
    V2List,
    /// `POST /document/<doctype>` (`create_doc`).
    V2Create,
    /// `GET /document/<doctype>/<path:name>/` (`read_doc`).
    V2Read,
    /// `GET /document/<doctype>/<path:name>/copy` (`copy_doc`).
    V2Copy,
    /// `PATCH|PUT /document/<doctype>/<path:name>/` (`update_doc`).
    V2Update,
    /// `DELETE /document/<doctype>/<path:name>/` (`delete_doc`).
    V2Delete,
    /// `GET|POST|QUERY /document/<doctype>/<path:name>/method/<method>/` (`execute_doc_method`).
    V2DocMethod,
    /// `GET /doctype/<doctype>/meta` (`get_meta`).
    V2Meta,
    /// `GET|QUERY /doctype/<doctype>/count` (`count`).
    V2Count,
}

/// Path arguments of a werkzeug rule (`doctype`, `name`, `method`), passed to the endpoint as kwargs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiArgs(pub Vec<(&'static str, String)>);

impl ApiArgs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// REST endpoint handler. `Ok(Some(v))` becomes `frappe.response["data"] = v` (`api/__init__.py:handle`),
/// `Ok(None)` has no `data`. Other response keys (e.g. v2 `has_next_page` before `data`) go through `ctx.set_response`.
pub type ApiHandler = for<'a> fn(&'a mut Ctx, ApiArgs) -> BoxFuture<'a, MethodResult>;

/// Put the registered bridges in `ctx.ext` (called by the pipeline in every request and for the `Ctx` of after-commit
/// jobs), including the runner of the flush per commit, `Ctx::flush_after_commit` (M4-D10).
pub fn install(reg: &Registry, ctx: &mut Ctx) {
    if let Some(b) = reg.get_perm_bridge() {
        ctx.ext.insert(b.clone());
    }
    if let Some(a) = reg.get_auth_events() {
        ctx.ext.insert(a.clone());
    }
    if let Some(r) = reg.get_realtime_sink() {
        ctx.ext.insert(r.clone());
    }
    // M5-D9 g (S5): the `frappe.enqueue` queue (`Ctx::enqueue`); jobs with a derived `Ctx` inherit it through
    // `after_commit_jobs::inherit_bridges`.
    if let Some(q) = reg.get_job_queue() {
        ctx.ext.insert(q.clone());
    }
    if let Some(g) = reg.get_migration_gate() {
        ctx.ext.insert(g.clone());
    }
    ctx.ext
        .insert::<Arc<dyn AfterCommitFlush>>(crate::after_commit::commit_flush());
}

/// The [`PermBridge`] of this request. None if not registered (tests, or before S9 installs `karat-perm`).
pub fn perm_bridge(ctx: &Ctx) -> Option<Arc<dyn PermBridge>> {
    ctx.ext.get::<Arc<dyn PermBridge>>().cloned()
}

/// The [`AuthEvents`] of this request.
pub fn auth_events(ctx: &Ctx) -> Option<Arc<dyn AuthEvents>> {
    ctx.ext.get::<Arc<dyn AuthEvents>>().cloned()
}

/// The [`MethodCaller`] of this request (installed by the pipeline, S11).
pub fn method_caller(ctx: &Ctx) -> Option<Arc<dyn MethodCaller>> {
    ctx.ext.get::<Arc<dyn MethodCaller>>().cloned()
}

/// The gate state of the site of `ctx`; without a registered [`MigrationGate`] (tests) always [`GateState::Open`].
pub async fn gate_state(ctx: &mut Ctx) -> FrappeResult<GateState> {
    match ctx.ext.get::<Arc<dyn MigrationGate>>().cloned() {
        Some(gate) => gate.check(ctx).await,
        None => Ok(GateState::Open),
    }
}

/// [`gate_state`] for background processes that have no `Ctx` yet (scheduler, worker). Its System Settings are empty:
/// the gate does not read them.
pub async fn site_gate(state: &crate::AppState, site: &Arc<Site>) -> FrappeResult<GateState> {
    let Some(gate) = state.registry.get_migration_gate() else {
        return Ok(GateState::Open);
    };
    let mut ctx = Ctx::new(
        site.clone(),
        RequestHead::none(),
        state.clock.clone(),
        Arc::new(SingleDoc::new("System Settings")),
    );
    ctx.ext.insert(state.paths.clone());
    gate.check(&mut ctx).await
}

/// The [`RealtimeSink`] of this request: the one registered by `karat-cli`, or [`crate::after_commit::DiscardSink`]
/// (drops) if there is none, so that publishers do not have to check the composition.
pub fn realtime_sink(ctx: &Ctx) -> Arc<dyn RealtimeSink> {
    ctx.ext
        .get::<Arc<dyn RealtimeSink>>()
        .cloned()
        .unwrap_or_else(crate::after_commit::discard_sink)
}

/// `frappe.publish_realtime(...)` through [`realtime_sink`] (M4-D1): used by `karat-doc`/`karat-desk` (S9, S10, S12).
pub async fn publish_realtime(ctx: &mut Ctx, msg: RealtimeMsg, mode: PublishMode) {
    let sink = realtime_sink(ctx);
    sink.publish(ctx, msg, mode).await;
}

/// A required bridge that the composition did not install (`karat-cli` always registers [`PermBridge`] and
/// [`AuthEvents`], the pipeline always installs [`MethodCaller`]): an internal 500 error without `_server_messages`,
/// not D-4. No upstream feature is unported on this path, so there is no stub entry; only reachable by tests or a
/// router assembled without bridges (closing of M2, S15).
pub fn missing(what: impl std::fmt::Display) -> FrappeError {
    FrappeError::internal(format!(
        "Karat: {what} is not installed (karat-cli composition)"
    ))
}

/// `frappe.call(method, *args, **kwargs)` through the [`MethodCaller`] in `ctx.ext`. Without an installed caller:
/// [`missing`].
pub async fn call_method(
    ctx: &mut Ctx,
    method: &str,
    args: Vec<Json>,
    kwargs: Map<String, Json>,
) -> MethodResult {
    let Some(caller) = method_caller(ctx) else {
        return Err(missing(format_args!(
            "MethodCaller for frappe.call {method}"
        )));
    };
    caller.call(ctx, method, args, kwargs).await
}

/// `frappe.get_list` with permissions through [`PermBridge::list_values`]; without an installed bridge: [`missing`]
/// with the DocType name.
pub async fn list_values(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &[&str],
    filters: &Json,
) -> FrappeResult<Option<Vec<karat_db::Row>>> {
    let Some(bridge) = perm_bridge(ctx) else {
        return Err(missing(format_args!(
            "PermBridge for frappe.get_list {doctype}"
        )));
    };
    bridge.list_values(ctx, doctype, fields, filters).await
}

/// `Meta.get_masked_fields(parenttype)` of the session user through [`PermBridge::masked_fields`]. Without a bridge:
/// `[]` if the user is Administrator or the meta has no field with `mask` (the upstream result for any user), otherwise
/// [`missing`].
pub async fn masked_fields(
    ctx: &mut Ctx,
    meta: &karat_core::DocMeta,
    parenttype: Option<&str>,
) -> FrappeResult<Vec<String>> {
    if let Some(bridge) = perm_bridge(ctx) {
        return bridge.masked_fields(ctx, meta, parenttype).await;
    }
    if ctx.user == "Administrator" || !meta.fields.iter().any(|f| f.truthy("mask")) {
        return Ok(Vec::new());
    }
    Err(missing(format_args!(
        "PermBridge for masked_fields {}",
        meta.name
    )))
}

/// `permissions.py:handle_does_not_exist_error`: if `err` is a `DoesNotExistError` with a `doctype` and [`PermBridge`]
/// is installed, `check_doctype_permission(doctype)`; a `PermissionError` from it replaces the original error. Other
/// errors from that check replace it too (upstream: the exception escapes from `handle_exception`, 500). Called by
/// `handle_exception` (S11) before the error body is built.
pub async fn handle_does_not_exist_error(ctx: &mut Ctx, err: FrappeError) -> FrappeError {
    if !err.exc.is_a(ExcType::DoesNotExistError) {
        return err;
    }
    let Some(doctype) = err.doctype.clone() else {
        return err;
    };
    let Some(bridge) = perm_bridge(ctx) else {
        return err;
    };
    match bridge.check_doctype_permission(ctx, &doctype, "read").await {
        Ok(()) => err,
        Err(e) => e,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::RequestHead;

    fn ctx() -> Ctx {
        // The lazy pool never connects in this test.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    }

    /// Rejects all DocTypes except `KT Simple`, like `check_doctype_permission` for a restricted user.
    struct OnlyKtSimple;

    impl PermBridge for OnlyKtSimple {
        fn check_doctype_permission<'a>(
            &'a self,
            ctx: &'a mut Ctx,
            doctype: &'a str,
            _ptype: &'a str,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async move {
                if doctype == "KT Simple" {
                    return Ok(());
                }
                ctx.flags.disable_traceback = true;
                Err(FrappeError::new(ExcType::PermissionError, ""))
            })
        }

        fn list_values<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _doctype: &'a str,
            _fields: &'a [&'a str],
            _filters: &'a Json,
        ) -> BoxFuture<'a, FrappeResult<Option<Vec<karat_db::Row>>>> {
            Box::pin(async { Ok(None) })
        }

        fn masked_fields<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _meta: &'a karat_core::DocMeta,
            _parenttype: Option<&'a str>,
        ) -> BoxFuture<'a, FrappeResult<Vec<String>>> {
            Box::pin(async { Ok(vec!["masked_note".to_owned()]) })
        }
    }

    struct NoopEvents;

    impl AuthEvents for NoopEvents {
        fn add_authentication_log<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            _log: AuthLog<'a>,
        ) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn noop<'a>(_ctx: &'a mut Ctx, _args: ApiArgs) -> BoxFuture<'a, MethodResult> {
        Box::pin(async { Ok(None) })
    }

    #[test]
    fn registry_slots_and_duplicates() {
        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple))
            .perm_bridge(Arc::new(OnlyKtSimple))
            .auth_events(Arc::new(NoopEvents))
            .auth_events(Arc::new(NoopEvents))
            .api_endpoint(Endpoint::V2Meta, noop)
            .api_endpoint(Endpoint::V2Meta, noop)
            .realtime_sink(Arc::new(CountSink::default()))
            .realtime_sink(Arc::new(CountSink::default()));
        assert!(reg.get_perm_bridge().is_some());
        assert!(reg.get_auth_events().is_some());
        assert!(reg.get_realtime_sink().is_some());
        assert!(reg.api_handler(Endpoint::V2Meta).is_some());
        assert!(reg.api_handler(Endpoint::V1List).is_none());
        assert_eq!(
            reg.take_errors(),
            [
                crate::RegistryError::DuplicatePermBridge,
                crate::RegistryError::DuplicateAuthEvents,
                crate::RegistryError::DuplicateApiEndpoint(Endpoint::V2Meta),
                crate::RegistryError::DuplicateRealtimeSink,
            ]
        );
    }

    /// Counts the calls and records the last event.
    #[derive(Default)]
    pub(crate) struct CountSink {
        pub(crate) seen: std::sync::Mutex<Vec<(String, PublishMode)>>,
    }

    impl RealtimeSink for CountSink {
        fn publish<'a>(
            &'a self,
            _ctx: &'a mut Ctx,
            msg: RealtimeMsg,
            mode: PublishMode,
        ) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((msg.event.unwrap_or_default(), mode));
            })
        }

        fn emit<'a>(&'a self, _site: &'a Site, item: Realtime) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((item.event, PublishMode::AfterCommit));
            })
        }
    }

    /// Without a registered sink `publish_realtime` is dropped (`DiscardSink`); with a registered sink, `install`
    /// installs it and `flush_after_commit` (`CommitFlush`) publishes the AfterCommit items that are ready.
    #[tokio::test]
    async fn default_and_registered_realtime_sink() {
        let mut c = ctx();
        publish_realtime(
            &mut c,
            RealtimeMsg::new("list_update", Json::Object(Map::new())),
            PublishMode::Now,
        )
        .await;
        c.flush_after_commit().await;

        let sink = Arc::new(CountSink::default());
        let mut reg = Registry::new();
        reg.realtime_sink(sink.clone());
        install(&reg, &mut c);
        assert!(c.ext.get::<Arc<dyn AfterCommitFlush>>().is_some());
        publish_realtime(
            &mut c,
            RealtimeMsg::new("doc_update", Json::Object(Map::new())).doc("KT Simple", "x"),
            PublishMode::AfterCommit,
        )
        .await;
        c.flush_after_commit().await;
        assert_eq!(
            *sink.seen.lock().unwrap(),
            [("doc_update".to_owned(), PublishMode::AfterCommit)]
        );
    }

    /// `masked_fields` through the bridge; without a bridge only answers that are the same for any user (Administrator,
    /// meta without a field with `mask`) are given, otherwise an internal composition error.
    #[tokio::test]
    async fn masked_fields_through_bridge() {
        let mut meta = karat_core::DocMeta::new("KT Types");
        let mut c = ctx();
        c.set_user("user_limited@example.com", Some("System User".into()));
        assert!(masked_fields(&mut c, &meta, None).await.unwrap().is_empty());
        meta.fields.push(karat_core::MetaRow::new(
            "DocField",
            [
                (
                    "fieldname".to_owned(),
                    karat_core::Value::from("masked_note"),
                ),
                ("mask".to_owned(), karat_core::Value::Int(1)),
            ]
            .into_iter()
            .collect(),
        ));
        let err = masked_fields(&mut c, &meta, None).await.unwrap_err();
        assert_eq!(err.exc, ExcType::Exception);
        assert_eq!(
            err.message,
            "Karat: PermBridge for masked_fields KT Types is not installed (karat-cli composition)"
        );
        let mut admin = ctx();
        admin.set_user("Administrator", Some("System User".into()));
        assert!(
            masked_fields(&mut admin, &meta, None)
                .await
                .unwrap()
                .is_empty()
        );
        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple));
        install(&reg, &mut c);
        assert_eq!(
            masked_fields(&mut c, &meta, Some("KT Parent"))
                .await
                .unwrap(),
            ["masked_note"]
        );
    }

    #[test]
    fn api_args_get() {
        let a = ApiArgs(vec![
            ("doctype", "KT Simple".into()),
            ("name", "a/b".into()),
        ]);
        assert_eq!(a.get("name"), Some("a/b"));
        assert_eq!(a.get("method"), None);
    }

    #[tokio::test]
    async fn install_and_does_not_exist() {
        let mut c = ctx();
        // Without a bridge: the original error; callers that require it get an internal composition error (not D-4).
        let err = FrappeError::throw(ExcType::DoesNotExistError, "DocType X not found")
            .with_doctype("DocType");
        let out = handle_does_not_exist_error(&mut c, err.clone()).await;
        assert_eq!(out.exc, ExcType::DoesNotExistError);
        let no_caller = call_method(&mut c, "frappe.client.get_list", vec![], Map::new())
            .await
            .unwrap_err();
        assert_eq!(no_caller.exc, ExcType::Exception);
        assert_eq!(no_caller.http_status_code(), 500);
        assert_eq!(
            no_caller.message,
            "Karat: MethodCaller for frappe.call frappe.client.get_list is not installed (karat-cli composition)"
        );
        assert_eq!(
            list_values(&mut c, "Kanban Board", &["field_name"], &Json::Null)
                .await
                .unwrap_err()
                .exc,
            ExcType::Exception
        );

        let mut reg = Registry::new();
        reg.perm_bridge(Arc::new(OnlyKtSimple))
            .auth_events(Arc::new(NoopEvents));
        install(&reg, &mut c);
        assert!(perm_bridge(&c).is_some());
        assert!(auth_events(&c).is_some());
        assert!(method_caller(&c).is_none());

        // A DocType without rights: PermissionError replaces the 404.
        let out = handle_does_not_exist_error(&mut c, err.clone()).await;
        assert_eq!(out.exc, ExcType::PermissionError);
        assert!(c.flags.disable_traceback);
        // Rights exist: the 404 stays.
        let ok = FrappeError::new(ExcType::DoesNotExistError, "").with_doctype("KT Simple");
        assert_eq!(
            handle_does_not_exist_error(&mut c, ok).await.exc,
            ExcType::DoesNotExistError
        );
        // Without a doctype attribute or not a DoesNotExistError: untouched.
        let plain = FrappeError::new(ExcType::DoesNotExistError, "");
        assert_eq!(
            handle_does_not_exist_error(&mut c, plain).await.exc,
            ExcType::DoesNotExistError
        );
        let other = FrappeError::new(ExcType::ValidationError, "").with_doctype("DocType");
        assert_eq!(
            handle_does_not_exist_error(&mut c, other).await.exc,
            ExcType::ValidationError
        );
        assert_eq!(
            list_values(&mut c, "Kanban Board", &["field_name"], &Json::Null)
                .await
                .unwrap(),
            None
        );
    }
}
