//! `frappe/api/__init__.py:handle` (routing of `/api`, `/api/v1`, `/api/v2`) and method calls for feature crates:
//! [`MethodCaller`] (`frappe.call`) and [`rpc_v2`] (`api/v2.py:handle_rpc_call` for a method path that is already
//! resolved, used by `/api/v2/method/<doctype>/<method>` in `karat-desk`).
//!
//! The URL map and the werkzeug matcher are in [`route`]. REST endpoints are registered by feature crates through
//! [`crate::Registry::api_endpoint`]; an endpoint without a handler is answered by a narrow stub in
//! [`crate::pipeline`].

pub mod route;

use crate::bridge::MethodCaller;
use crate::pipeline::Attr;
use crate::registry::MethodResult;
use crate::state::AppState;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

/// Registry access for handlers that only receive a `Ctx`. The pipeline installs `Arc<Dispatcher>` and
/// `Arc<dyn MethodCaller>` (the same object) in `ctx.ext` for every request.
pub struct Dispatcher {
    state: AppState,
}

impl Dispatcher {
    pub(crate) fn new(state: AppState) -> Self {
        Self { state }
    }

    /// Install into `ctx.ext`.
    pub(crate) fn install(state: &AppState, ctx: &mut Ctx) {
        let d = Arc::new(Dispatcher::new(state.clone()));
        ctx.ext.insert(d.clone() as Arc<dyn MethodCaller>);
        ctx.ext.insert(d);
    }
}

impl MethodCaller for Dispatcher {
    /// `frappe.call(fn, *args, **kwargs)` with `fn` a registered method path: the binding
    /// [`crate::MethodSpec::call_bind`] without the whitelist, Guest, and HTTP method checks, with `@rate_limit`
    /// between its two phases ([`crate::rate_limit::call_checked`], M5 S8). A path that is not registered in the
    /// registry: D-4.
    fn call<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        method: &'a str,
        args: Vec<Json>,
        kwargs: Map<String, Json>,
    ) -> BoxFuture<'a, MethodResult> {
        Box::pin(async move {
            let Some(spec) = self.state.registry.get(method).cloned() else {
                // STUB S-HTTP-02: `frappe.call` to a function that is not registered in Karat's registry.
                return Err(FrappeError::not_implemented(format!(
                    "frappe.call {method}"
                )));
            };
            let bound = crate::rate_limit::call_checked(ctx, &spec, args, &kwargs).await?;
            (spec.handler)(ctx, bound).await
        })
    }
}

/// [`crate::pipeline::find_attr`] for handlers that only hold a `Ctx`: `getattr(frappe.get_module(module), attr)`.
/// The caller checks [`crate::pipeline::check_app_installed`] first, like `frappe.get_attr`.
pub fn find_attr(ctx: &Ctx, module: &str, attr: &str) -> FrappeResult<Attr> {
    match ctx.ext.get::<Arc<Dispatcher>>() {
        Some(d) => Ok(crate::pipeline::find_attr(&d.state, module, attr)),
        None => Err(FrappeError::internal(format!(
            "get_attr {module}.{attr} outside the pipeline"
        ))),
    }
}

/// `api/v2.py:handle_rpc_call(method)` for a method path that is already complete (after `load_doctype_module` when it
/// came through `/method/<doctype>/<method>`): override, `frappe.get_attr` without the `globals()` shorthand,
/// `is_whitelisted`, `is_valid_http_method`, then `frappe.call(method, **form_dict)`. The result becomes the `data` of
/// the v2 response.
pub async fn rpc_v2(ctx: &mut Ctx, method: &str) -> MethodResult {
    let Some(d) = ctx.ext.get::<Arc<Dispatcher>>().cloned() else {
        return Err(FrappeError::not_implemented(format!(
            "handle_rpc_call v2 {method} outside the pipeline"
        )));
    };
    crate::pipeline::rpc_v2(&d.state, ctx, method).await
}
