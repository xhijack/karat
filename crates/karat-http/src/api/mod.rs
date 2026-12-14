//! `frappe/api/__init__.py:handle` (routing `/api`, `/api/v1`, `/api/v2`) dan pemanggilan method untuk crate
//! fitur: [`MethodCaller`] (`frappe.call`) dan [`rpc_v2`] (`api/v2.py:handle_rpc_call` untuk path method yang sudah
//! diselesaikan, dipakai `/api/v2/method/<doctype>/<method>` di `karat-desk`).
//!
//! Peta URL dan pencocok werkzeug ada di [`route`]. Endpoint REST didaftarkan crate fitur lewat
//! [`crate::Registry::api_endpoint`]; endpoint tanpa handler dijawab stub sempit di [`crate::pipeline`].

pub mod route;

use crate::bridge::MethodCaller;
use crate::registry::MethodResult;
use crate::state::AppState;
use karat_core::{BoxFuture, Ctx, FrappeError};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Akses registry untuk handler yang hanya menerima `Ctx`. Pipeline memasang `Arc<Dispatcher>` dan
/// `Arc<dyn MethodCaller>` (objek yang sama) di `ctx.ext` setiap request.
pub struct Dispatcher {
    state: AppState,
}

impl Dispatcher {
    pub(crate) fn new(state: AppState) -> Self {
        Self { state }
    }

    /// Pasang di `ctx.ext`.
    pub(crate) fn install(state: &AppState, ctx: &mut Ctx) {
        let d = Arc::new(Dispatcher::new(state.clone()));
        ctx.ext.insert(d.clone() as Arc<dyn MethodCaller>);
        ctx.ext.insert(d);
    }
}

impl MethodCaller for Dispatcher {
    /// `frappe.call(fn, *args, **kwargs)` dengan `fn` path method terdaftar: binding [`crate::MethodSpec::call_bind`]
    /// tanpa cek whitelist, Guest, dan metode HTTP, dengan `@rate_limit` di antara kedua fasenya
    /// ([`crate::rate_limit::call_checked`], M5 S8). Path yang tidak terdaftar di registry: D-4.
    fn call<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        args: Vec<Json>,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, MethodResult> {
        Box::pin(async move {
            let Some(spec) = self.state.registry.get(method).cloned() else {
                // STUB S-HTTP-02: `frappe.call` ke fungsi yang tidak terdaftar di registry Karat.
                return Err(FrappeError::not_implemented(format!(
                    "frappe.call {method}"
                )));
            };
            let bound = crate::rate_limit::call_checked(ctx, &spec, args, &kwargs).await?;
            (spec.handler)(ctx, bound).await
        })
    }
}

/// `api/v2.py:handle_rpc_call(method)` untuk path method yang sudah lengkap (setelah `load_doctype_module` bila
/// lewat `/method/<doctype>/<method>`): override, `frappe.get_attr` tanpa shorthand `globals()`, `is_whitelisted`,
/// `is_valid_http_method`, lalu `frappe.call(method, **form_dict)`. Hasil menjadi `data` respons v2.
pub async fn rpc_v2(ctx: &mut Ctx, method: &str) -> MethodResult {
    let Some(d) = ctx.ext.get::<Arc<Dispatcher>>().cloned() else {
        return Err(FrappeError::not_implemented(format!(
            "handle_rpc_call v2 {method} di luar pipeline"
        )));
    };
    crate::pipeline::rpc_v2(&d.state, ctx, method).await
}
