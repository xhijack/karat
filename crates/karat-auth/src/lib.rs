//! Login, sessions, CSRF, password hashes (FR-AUTH-1, FR-AUTH-2, FR-AUTH-5; D-7, D-14).
//!
//! Composition point (docs/m1/decisions.md, the contract between stages): `karat-cli` calls [`register`], which
//! installs [`AuthLayer`] as the `karat_http::SessionLayer` and registers `logout` and
//! `frappe.auth.get_logged_user`.
//!
//! Interface for the other stages (www, boot):
//!
//! - [`session()`]: the request's session (`frappe.local.session_obj`/`frappe.session`), e.g. `data.user_type`.
//! - [`csrf_token`]: the token without creating a new one (website pages write `"None"` when it is empty).
//! - [`get_or_create_csrf_token`]: `sessions.get_csrf_token()` for `/desk`; writes `tabSessions` and
//!   commits the request transaction (`commit_and_chain`), as upstream.
//! - [`update_session`]: `Session.update(force)` inside a request.

pub mod apps;
pub mod authz;
pub mod b64;
pub mod crypto;
pub mod csrf;
pub mod feed;
pub mod home;
pub mod hooks;
pub mod lang;
pub mod layer;
pub mod login;
pub mod password;
pub mod password_policy;
pub mod session;
pub mod tracker;
pub mod user;
mod util;
pub mod verified_command;

pub use csrf::{csrf_token, get_or_create_csrf_token};
pub use layer::AuthLayer;
pub use login::LoginManager;
pub use session::Session;

use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::Value as Json;
use std::sync::Arc;

/// The session of this request (`frappe.local.session_obj`), None before the session layer runs (e.g. OPTIONS).
pub fn session(ctx: &Ctx) -> Option<&Session> {
    ctx.ext.get::<Session>()
}

/// `frappe.local.session_obj.update(force)`: extends the session and writes `tabSessions` if needed. `True`
/// if the DB was written (and the request transaction committed).
pub async fn update_session(ctx: &mut Ctx, force: bool) -> FrappeResult<bool> {
    session::update(ctx, force).await
}

/// `frappe/handler.py:logout`: `@whitelist(allow_guest=True, methods=["POST"])`.
fn logout<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        login::logout(ctx).await?;
        ctx.db.commit_and_chain().await?;
        Ok(None)
    })
}

/// `frappe/auth.py:get_logged_user`: `@whitelist()`, returns `frappe.session.user`.
fn get_logged_user<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(Json::String(ctx.user.clone()))) })
}

/// Registers the session layer and the methods of this crate.
pub fn register(reg: &mut Registry) {
    reg.session_layer(Arc::new(AuthLayer));
    reg.method(
        MethodSpec::new("frappe.handler.logout", logout)
            .methods(&["POST"])
            .allow_guest(),
    );
    // `handler.py:logout` is in the handler's globals(), so `/api/method/logout` reaches it too.
    reg.alias("logout", "frappe.handler.logout");
    reg.method(MethodSpec::new(
        "frappe.auth.get_logged_user",
        get_logged_user,
    ));
    // `web_logout`, `frappe.sessions.clear` (FR-API-8, M4-D7).
    login::register_web_methods(reg);
    // `frappe.core.doctype.user.user.test_password_strength` (FR-AUTH-6, M5 S6).
    password_policy::register(reg);
    // Scheduled jobs `clear_expired_sessions` and `clear_notifications` (M5 S20).
    session::register_jobs(reg);
}
