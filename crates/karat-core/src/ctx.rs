//! `Ctx`: the replacement of `frappe.local` per request (SPEC "Tipe inti", core types). Always passed explicitly; there
//! is no global state per request.

use crate::after_commit::AfterCommitFlush;
use crate::clock::Clock;
use crate::cookies::CookieManager;
use crate::error::{ExcType, FrappeError, FrappeResult};
use crate::jobs::{EnqueueRequest, JobId, JobInfo, JobQueue, JobStop};
use crate::messages::{Message, MsgPrint};
use crate::request::RequestHead;
use crate::settings::SingleDoc;
use crate::site::Site;
use crate::tx::Tx;
use serde_json::{Map, Value as Json};
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;
use time::PrimitiveDateTime;

/// Guest user (`frappe.session.user` before login).
pub const GUEST: &str = "Guest";

/// Saves, deletes and permission checks that may be nested within one request or job (K-M6-32, DEV-80). The chain
/// follows user data: a File attached to a File is deleted and permission-checked along the chain (which may also be
/// circular), and a default value of an Attach field in DocType File inserts Files without end. Python stops with a
/// `RecursionError`; without this limit the stack of Karat's thread runs out and the process dies for all users.
pub const MAX_NESTED: u32 = 24;

/// Stack of every `karat` runtime thread (K-M6-31, `karat-cli/src/app.rs`). Only pages that are touched use memory.
/// [`MAX_NESTED`] levels of the deepest kind must fit in 75 % of this size in a debug build
/// (`crates/karat-desk/tests/m6s09_nested_db.rs` runs them on a thread of that size).
pub const THREAD_STACK: usize = 24 * 1024 * 1024;

/// The [`MAX_NESTED`] count of one `Ctx`.
#[derive(Debug, Default)]
struct Nesting {
    depth: u32,
    /// The limit has been exceeded since the count was last zero. While this is set, every new level is rejected, so a
    /// caller that swallows the error (upstream's `except Exception`) cannot continue the recursion in another branch.
    exceeded: bool,
}

/// The `frappe.local.flags` that the HTTP layer reads.
#[derive(Debug, Clone, Default)]
pub struct RequestFlags {
    /// `frappe.local.flags.commit`: commit even if the method is safe (`app.py:sync_database`).
    pub commit: bool,
    /// `flags.disable_traceback`: no `exception`/`exc` in the error body (CSRF).
    pub disable_traceback: bool,
    /// `flags.mute_messages`: `msgprint` does not write `message_log`.
    pub mute_messages: bool,
    /// `flags.error_message` -> `_error_message` in the response.
    pub error_message: Option<String>,
    /// `flags.read_only` (maintenance mode).
    pub read_only: bool,
    /// `flags.in_install`: name of the app being installed (`installer.py:install_app`); upstream
    /// compares it with `"frappe"`. None outside an install.
    pub in_install: Option<String>,
    /// `flags.in_uninstall` (`installer.py:remove_app`).
    pub in_uninstall: bool,
    /// `flags.in_migrate` (`migrate.py:SiteMigration.setUp`).
    pub in_migrate: bool,
    /// `flags.in_patch` (`modules/patch_handler.py:_patch_mode`).
    pub in_patch: bool,
    /// `flags.in_import` (`modules/import_file.py:import_doc`, `core/doctype/data_import/importer.py:before_import`).
    pub in_import: bool,
    /// `flags.in_fixtures` (`utils/fixtures.py:sync_fixtures`).
    pub in_fixtures: bool,
    /// `flags.in_setup_wizard` (`desk/page/setup_wizard/setup_wizard.py:_process_setup_stages`).
    pub in_setup_wizard: bool,
}

/// Container of typed per-request state for feature crates (e.g. the session object of `karat-auth`), key = type.
#[derive(Default)]
pub struct RequestExt {
    map: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl std::fmt::Debug for RequestExt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestExt")
            .field("len", &self.map.len())
            .finish()
    }
}

impl RequestExt {
    pub fn insert<T: Any + Send + Sync>(&mut self, value: T) -> Option<T> {
        self.map
            .insert(TypeId::of::<T>(), Box::new(value))
            .and_then(|old| old.downcast::<T>().ok().map(|b| *b))
    }

    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.map
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    pub fn get_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.map
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
    }

    pub fn remove<T: Any + Send + Sync>(&mut self) -> Option<T> {
        self.map
            .remove(&TypeId::of::<T>())
            .and_then(|b| b.downcast::<T>().ok().map(|b| *b))
    }
}

#[derive(Debug)]
pub struct Ctx {
    pub site: Arc<Site>,
    /// `frappe.request`.
    pub request: RequestHead,
    /// `frappe.local.form_dict`: request arguments (`app.py:make_form_dict`), insertion order.
    pub form_dict: Map<String, Json>,
    /// `frappe.session.user`. `"Guest"` until the session layer sets it.
    pub user: String,
    /// `User.user_type` of `user` (`"System User"`, `"Website User"`), set by the session layer.
    pub user_type: Option<String>,
    /// `frappe.local.lang`: `conf.lang or "en"`, then `HTTPRequest.set_lang`.
    pub lang: String,
    /// `frappe.local.request_ip`.
    pub request_ip: Option<String>,
    /// Request transaction (lazy).
    pub db: Tx,
    pub clock: Arc<dyn Clock>,
    /// System Settings (cache per site).
    pub system_settings: Arc<SingleDoc>,
    /// `frappe.local.message_log`.
    pub message_log: Vec<Message>,
    /// `frappe.local.error_log` (`frappe.errprint`) -> `exc`.
    pub error_log: Vec<String>,
    /// `frappe.local.debug_log` -> `_debug_messages`.
    pub debug_log: Vec<String>,
    /// `frappe.local.response`. Starts as `{"docs": []}`; an empty `docs` is dropped when the response is built. Other
    /// keys (`docinfo`, `_link_titles`, `session_expired`, `home_page`, ...) appear at top level in insertion order.
    pub response: Map<String, Json>,
    /// `frappe.response.http_status_code`: status of a successful response other than 200.
    pub http_status_code: Option<u16>,
    /// `frappe.local.response_headers`: extra headers (e.g. `Cache-Control` of `@http_cache`).
    pub response_headers: http::HeaderMap,
    pub flags: RequestFlags,
    /// `frappe.local.cookie_manager`: flushed when the response is built, also for an error response.
    pub cookies: CookieManager,
    /// Per-request state owned by other crates.
    pub ext: RequestExt,
    nesting: Nesting,
}

impl Ctx {
    pub fn new(
        site: Arc<Site>,
        request: RequestHead,
        clock: Arc<dyn Clock>,
        system_settings: Arc<SingleDoc>,
    ) -> Self {
        let lang = site
            .config
            .str("lang")
            .filter(|s| !s.is_empty())
            .unwrap_or("en")
            .to_owned();
        let db = Tx::new(site.pool.clone());
        let mut response = Map::new();
        response.insert("docs".into(), Json::Array(Vec::new()));
        Self {
            site,
            request,
            form_dict: Map::new(),
            user: GUEST.to_owned(),
            user_type: None,
            lang,
            request_ip: None,
            db,
            clock,
            system_settings,
            message_log: Vec::new(),
            error_log: Vec::new(),
            debug_log: Vec::new(),
            response,
            http_status_code: None,
            response_headers: http::HeaderMap::new(),
            flags: RequestFlags::default(),
            cookies: CookieManager::default(),
            ext: RequestExt::default(),
            nesting: Nesting::default(),
        }
    }

    /// Enter one level of save, delete, or permission check. Every `Ok` must be paired with
    /// [`Ctx::leave_nested`], also when the work fails. `Err` does not raise the count.
    pub fn enter_nested(&mut self) -> FrappeResult<()> {
        let n = &mut self.nesting;
        if n.exceeded || n.depth >= MAX_NESTED {
            n.exceeded = true;
            return Err(FrappeError::new(
                ExcType::RecursionError,
                "maximum recursion depth exceeded",
            ));
        }
        n.depth += 1;
        Ok(())
    }

    /// Leave the level opened by [`Ctx::enter_nested`].
    pub fn leave_nested(&mut self) {
        let n = &mut self.nesting;
        n.depth = n.depth.saturating_sub(1);
        if n.depth == 0 {
            n.exceeded = false;
        }
    }

    /// Levels currently open (0 outside a save, delete, and permission check).
    pub fn nested_depth(&self) -> u32 {
        self.nesting.depth
    }

    pub fn is_guest(&self) -> bool {
        self.user == GUEST
    }

    /// Set the session user (called by the session layer after resume/login).
    pub fn set_user(&mut self, user: impl Into<String>, user_type: Option<String>) {
        self.user = user.into();
        self.user_type = user_type;
    }

    /// `frappe.permissions.is_system_user()`: `User.user_type == "System User"`.
    pub fn is_system_user(&self) -> bool {
        self.user_type.as_deref() == Some("System User")
    }

    /// `frappe.utils.now_datetime()`: naive time in the zone of System Settings (D-2).
    pub fn now(&self) -> FrappeResult<PrimitiveDateTime> {
        let tz = self.system_settings.time_zone();
        crate::clock::utc_to_zone(self.clock.now_utc(), tz).map_err(|e| match e {
            crate::clock::TzError::UnknownZone(_) => {
                FrappeError::new(ExcType::ZoneInfoNotFoundError, e.to_string())
            }
            other => FrappeError::internal(other),
        })
    }

    /// `frappe.msgprint(...)`. With `raise`, returns `Err` with the exception that is raised.
    pub fn msgprint(&mut self, m: MsgPrint) -> FrappeResult<()> {
        let raise = m.raise_exception();
        let text = m.message_text();
        if self.flags.mute_messages {
            return match raise {
                Some(exc) => Err(FrappeError::new(exc, text)),
                None => Ok(()),
            };
        }
        let msg = m.build();
        let exc_id = msg.exc_id.clone();
        self.message_log.push(msg);
        match raise {
            Some(exc) => Err(FrappeError {
                exc,
                message: text,
                exc_id,
                status_override: None,
                pending_message: None,
                doctype: None,
                uncaught: false,
            }),
            None => Ok(()),
        }
    }

    /// `frappe.throw(msg, exc)`: a red message to `message_log`, then the exception. Use
    /// `return Err(ctx.throw(...))`.
    pub fn throw(&mut self, exc: ExcType, msg: impl Into<String>) -> FrappeError {
        self.throw_with(MsgPrint::new(msg).raise(exc).indicator("red"))
    }

    /// `frappe.throw` with other options (title, as_list, ...). `exc` is taken from `MsgPrint::raise`
    /// (default `ValidationError`).
    pub fn throw_with(&mut self, m: MsgPrint) -> FrappeError {
        let m = if m.raise_exception().is_none() {
            m.raise(ExcType::ValidationError)
        } else {
            m
        };
        match self.msgprint(m) {
            Err(e) => e,
            Ok(()) => FrappeError::new(ExcType::ValidationError, ""),
        }
    }

    /// D-4: [`FrappeError::not_implemented`] with its dialog directly in `message_log`, like `throw`.
    pub fn not_implemented(&mut self, feature: impl std::fmt::Display) -> FrappeError {
        let mut err = FrappeError::not_implemented(feature);
        self.absorb_pending_message(&mut err);
        err
    }

    /// `frappe.throw_permission_error()`.
    pub fn permission_error(&mut self) -> FrappeError {
        self.throw(ExcType::PermissionError, "Not permitted")
    }

    /// `frappe.clear_messages()`.
    pub fn clear_messages(&mut self) {
        self.message_log.clear();
    }

    /// `frappe.clear_last_message()`.
    pub fn clear_last_message(&mut self) {
        self.message_log.pop();
    }

    /// `frappe.response[key] = value`.
    pub fn set_response(&mut self, key: impl Into<String>, value: Json) {
        self.response.insert(key.into(), value);
    }

    /// Run the after-commit items that are ready right after a commit in the middle of a handler (M4-D10;
    /// `database.py:Database.commit` 1224-1243 runs `after_commit` at every commit). Called after
    /// `self.db.commit_and_chain()` (S9 `delete_bulk`). The runner is the [`AfterCommitFlush`] in `self.ext`, installed
    /// by the `karat-http` pipeline; without it (tests, a `Ctx` outside the pipeline) this is a no-op, and the ready
    /// items run at the end of the request. The runner logs failures and does not raise them.
    pub async fn flush_after_commit(&mut self) {
        let flusher = self.ext.get::<Arc<dyn AfterCommitFlush>>().cloned();
        if let Some(f) = flusher {
            f.flush(self).await;
        }
    }

    /// `frappe.enqueue(...)` (`utils/background_jobs.py:enqueue` 42-176, M5-D1 a): passed on to the [`JobQueue`] in
    /// `self.ext` (installed by the composition in `karat-http`/`karat-cli`; the body of steps 1-13 belongs to the
    /// queue provider S5/S10). Without an installed queue: the composition error [`crate::jobs::queue_missing`] (never
    /// fail-open).
    pub async fn enqueue(&mut self, req: EnqueueRequest) -> FrappeResult<Option<JobId>> {
        let queue = self.ext.get::<Arc<dyn JobQueue>>().cloned();
        match queue {
            Some(q) => q.enqueue(self, req).await,
            None => Err(crate::jobs::queue_missing(&req.method)),
        }
    }

    /// `frappe.local.job`: job info if this `Ctx` was built by a job executor (`execute_job`), otherwise `None`.
    pub fn job(&self) -> Option<&JobInfo> {
        self.ext.get::<JobInfo>()
    }

    /// The worker of this job was asked to stop ([`JobStop`]); `false` outside a worker.
    pub fn job_stopping(&self) -> bool {
        self.ext.get::<JobStop>().is_some_and(JobStop::requested)
    }

    /// Take over the pending messages of an error created without a `Ctx` ([`FrappeError::throw`]).
    pub fn absorb_pending_message(&mut self, err: &mut FrappeError) {
        if let Some(msg) = err.pending_message.take()
            && !self.flags.mute_messages
        {
            self.message_log.push(*msg);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::config::SiteConfig;

    /// A `Ctx` on a lazy pool that never connects.
    fn ctx() -> Ctx {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_lazy_with(opts);
        Ctx::new(
            Arc::new(Site::with_memory_cache(
                "ctx.localhost",
                SiteConfig::default(),
                pool,
            )),
            RequestHead::for_test("GET", "/", &[]),
            Arc::new(crate::clock::SystemClock),
            Arc::new(SingleDoc::new("System Settings")),
        )
    }

    /// K-M6-32: level `MAX_NESTED` passes, one more is rejected without raising the count.
    #[test]
    fn depth_limit() {
        let mut ctx = ctx();
        for i in 0..MAX_NESTED {
            assert_eq!(ctx.nested_depth(), i);
            ctx.enter_nested().unwrap();
        }
        let e = ctx.enter_nested().unwrap_err();
        assert_eq!(e.exc, ExcType::RecursionError);
        assert_eq!(e.message, "maximum recursion depth exceeded");
        assert_eq!(e.http_status_code(), 500);
        assert_eq!(ctx.nested_depth(), MAX_NESTED);
    }

    /// A caller that swallows the error cannot continue into another branch until the outermost level finishes.
    #[test]
    fn swallowed_error_still_stops() {
        let mut ctx = ctx();
        for _ in 0..MAX_NESTED {
            ctx.enter_nested().unwrap();
        }
        assert!(ctx.enter_nested().is_err());
        for _ in 1..MAX_NESTED {
            ctx.leave_nested();
            assert!(ctx.enter_nested().is_err());
        }
        ctx.leave_nested();
        assert_eq!(ctx.nested_depth(), 0);
        ctx.enter_nested().unwrap();
        ctx.leave_nested();
        // Leaving too often does not make the count wrap around.
        ctx.leave_nested();
        assert_eq!(ctx.nested_depth(), 0);
    }
}
