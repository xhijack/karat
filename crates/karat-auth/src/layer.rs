//! [`karat_http::SessionLayer`] milik `karat-auth`: titik sambung `HTTPRequest`, `validate_auth`,
//! `handle_exception`, dan `sync_database` (lihat `docs/m1/interfaces.md`).

use crate::{login, session};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};

/// Lapisan sesi Frappe: login/resume, bahasa, CSRF, cookie, dan `Session.update` setelah respons.
#[derive(Debug, Default)]
pub struct AuthLayer;

impl karat_http::SessionLayer for AuthLayer {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(login::http_request(ctx))
    }

    fn validate_auth<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move { validate_auth(ctx) })
    }

    fn on_error(&self, ctx: &mut Ctx, err: &FrappeError) {
        login::on_error(ctx, err);
    }

    fn finish(&self, ctx: &mut Ctx) -> Option<BoxFuture<'static, ()>> {
        session::after_response_update(ctx)
    }
}

/// `auth.py:validate_auth`. Header `Authorization` dua bagian (`token`, `Basic`, `Bearer`) memicu
/// autentikasi API key/OAuth yang belum di-port (FR-AUTH-3, M2); header satu bagian diabaikan seperti upstream.
fn validate_auth(ctx: &mut Ctx) -> FrappeResult<()> {
    let header = ctx.request.header("authorization").unwrap_or("");
    if header.split(' ').count() == 2 {
        // STUB S-AUTH-07: API key/secret, Basic, dan Bearer OAuth belum di-port; fail-closed.
        return Err(ctx.not_implemented("header Authorization"));
    }
    // STUB S-AUTH-02: hook `auth_hooks` (frappe dan karat_fixtures tidak punya).
    Ok(())
}
