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
        Box::pin(crate::authz::validate_auth(ctx))
    }

    fn on_error(&self, ctx: &mut Ctx, err: &FrappeError) {
        login::on_error(ctx, err);
    }

    fn finish(&self, ctx: &mut Ctx) -> Option<BoxFuture<'static, ()>> {
        session::after_response_update(ctx)
    }
}
