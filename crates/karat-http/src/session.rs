//! Mounting point for sessions and cookies (installed by `karat-auth`). Maps the parts of `frappe/auth.py` and
//! `frappe/app.py` that the HTTP layer runs at certain points:
//!
//! | Hook | Upstream | When `karat-http` calls it |
//! | --- | --- | --- |
//! | [`SessionLayer::resume`] | `auth.py:HTTPRequest.__init__` (request_ip, `LoginManager` login/resume, `set_lang`, `validate_csrf_token`, `init_cookies`) | after `form_dict` is ready, except OPTIONS |
//! | [`SessionLayer::validate_auth`] | `auth.py:validate_auth` (the `Authorization` header) | after `resume`, all methods |
//! | [`SessionLayer::on_error`] | `app.py:handle_exception` (`AuthenticationError` -> `login_manager.clear_cookies()`) | every exception, before the error body is built |
//! | [`SessionLayer::finish`] | `app.py:sync_database` (`request.after_response.add(session.update)`) | the success path after commit/rollback; the future runs after the response is built |
//!
//! This layer is required: [`crate::AppState::new`] rejects a registry without a `SessionLayer`
//! ([`crate::RegistryError::MissingSessionLayer`]). `karat serve` installs `karat_auth::AuthLayer`; tests install
//! their own test layer.
//!
//! Cookies are written to `ctx.cookies`; `karat-http` flushes them in `process_response`, also on error responses.
//! For login (`/api/method/login` or `cmd=login`), `resume` fills `ctx.response` (`message`,
//! `home_page`, `full_name`); the dispatch executes nothing for `cmd == "login"`.

use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};

pub trait SessionLayer: Send + Sync + 'static {
    /// `HTTPRequest.__init__`. An error here (e.g. CSRF 400, failed login 401) becomes a normal error response.
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

    /// `frappe.auth.validate_auth()`.
    fn validate_auth<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }

    /// Called for every exception that `handle_exception` handles.
    fn on_error(&self, _ctx: &mut Ctx, _err: &FrappeError) {}

    /// Success path: return the work for after the response (e.g. `Session.update` with its own pool connection).
    fn finish(&self, _ctx: &mut Ctx) -> Option<BoxFuture<'static, ()>> {
        None
    }
}
