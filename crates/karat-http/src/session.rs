//! Titik pasang sesi dan cookie (dipasang `karat-auth`). Memetakan bagian `frappe/auth.py` dan
//! `frappe/app.py` yang dijalankan lapisan HTTP pada titik tertentu:
//!
//! | Hook | Upstream | Kapan dipanggil `karat-http` |
//! | --- | --- | --- |
//! | [`SessionLayer::resume`] | `auth.py:HTTPRequest.__init__` (request_ip, `LoginManager` login/resume, `set_lang`, `validate_csrf_token`, `init_cookies`) | setelah `form_dict` jadi, kecuali OPTIONS |
//! | [`SessionLayer::validate_auth`] | `auth.py:validate_auth` (header `Authorization`) | setelah `resume`, semua method |
//! | [`SessionLayer::on_error`] | `app.py:handle_exception` (`AuthenticationError` -> `login_manager.clear_cookies()`) | setiap exception, sebelum body error dibangun |
//! | [`SessionLayer::finish`] | `app.py:sync_database` (`request.after_response.add(session.update)`) | jalur sukses setelah commit/rollback; future dijalankan setelah respons dibangun |
//!
//! Cookie ditulis ke `ctx.cookies`; `karat-http` mem-flush-nya di `process_response`, juga pada respons error.
//! Untuk login (`/api/method/login` atau `cmd=login`), `resume` mengisi `ctx.response` (`message`,
//! `home_page`, `full_name`); dispatch tidak mengeksekusi apa pun untuk `cmd == "login"`.

use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};

pub trait SessionLayer: Send + Sync + 'static {
    /// `HTTPRequest.__init__`. Error di sini (mis. CSRF 400, login gagal 401) menjadi respons error biasa.
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

    /// `frappe.auth.validate_auth()`.
    fn validate_auth<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }

    /// Dipanggil untuk setiap exception yang ditangani `handle_exception`.
    fn on_error(&self, _ctx: &mut Ctx, _err: &FrappeError) {}

    /// Jalur sukses: kembalikan pekerjaan setelah respons (mis. `Session.update` dengan koneksi pool sendiri).
    fn finish(&self, _ctx: &mut Ctx) -> Option<BoxFuture<'static, ()>> {
        None
    }
}

/// Lapisan bawaan selama `karat-auth` belum memasang lapisannya: semua request Guest, tanpa cookie, login
/// dijawab D-4.
// STUB S-HTTP-01: diganti SessionLayer karat-auth (M1).
#[derive(Debug, Default)]
pub struct GuestSession;

impl SessionLayer for GuestSession {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            let is_login = ctx.request.path == "/api/method/login"
                || ctx.form_dict.get("cmd").and_then(|v| v.as_str()) == Some("login");
            if is_login {
                return Err(ctx.not_implemented("login (karat-auth belum memasang SessionLayer)"));
            }
            Ok(())
        })
    }
}
