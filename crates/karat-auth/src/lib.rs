//! Login, sesi, CSRF, hash password (FR-AUTH-1, FR-AUTH-2, FR-AUTH-5; D-7, D-14).
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`], yang
//! memasang [`AuthLayer`] sebagai `karat_http::SessionLayer` dan mendaftarkan `logout` serta
//! `frappe.auth.get_logged_user`.
//!
//! Antarmuka untuk tahap lain (www, boot):
//!
//! - [`session()`]: sesi request (`frappe.local.session_obj`/`frappe.session`), mis. `data.user_type`.
//! - [`csrf_token`]: token tanpa membuat baru (halaman website menulis `"None"` bila kosong).
//! - [`get_or_create_csrf_token`]: `sessions.get_csrf_token()` untuk `/desk`; menulis `tabSessions` dan
//!   commit transaksi request (`commit_and_chain`), seperti upstream.
//! - [`update_session`]: `Session.update(force)` di dalam request.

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

pub use csrf::{csrf_token, get_or_create_csrf_token};
pub use layer::AuthLayer;
pub use login::LoginManager;
pub use session::Session;

use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::Value as Json;
use std::sync::Arc;

/// Sesi request ini (`frappe.local.session_obj`), None sebelum lapisan sesi berjalan (mis. OPTIONS).
pub fn session(ctx: &Ctx) -> Option<&Session> {
    ctx.ext.get::<Session>()
}

/// `frappe.local.session_obj.update(force)`: perpanjang sesi dan tulis `tabSessions` bila perlu. `True`
/// bila DB ditulis (dan transaksi request di-commit).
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

/// `frappe/auth.py:get_logged_user`: `@whitelist()`, mengembalikan `frappe.session.user`.
fn get_logged_user<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(Json::String(ctx.user.clone()))) })
}

/// Daftarkan lapisan sesi dan method crate ini.
pub fn register(reg: &mut Registry) {
    reg.session_layer(Arc::new(AuthLayer));
    reg.method(
        MethodSpec::new("frappe.handler.logout", logout)
            .methods(&["POST"])
            .allow_guest(),
    );
    // `handler.py:logout` ada di globals() handler, jadi `/api/method/logout` juga sampai.
    reg.alias("logout", "frappe.handler.logout");
    reg.method(MethodSpec::new(
        "frappe.auth.get_logged_user",
        get_logged_user,
    ));
    // `web_logout`, `send_login_link`, `frappe.sessions.clear` (FR-API-8, M4-D7).
    login::register_web_methods(reg);
    // `frappe.core.doctype.user.user.test_password_strength` (FR-AUTH-6, M5 S6).
    password_policy::register(reg);
    // Job terjadwal `clear_expired_sessions` dan `clear_notifications` (M5 S20).
    session::register_jobs(reg);
}
