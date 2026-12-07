//! Method bawaan lapisan HTTP.

use crate::registry::{Args, MethodResult, MethodSpec, Registry};
use karat_core::{BoxFuture, Ctx};
use serde_json::Value as Json;

/// `frappe/__init__.py:ping`: `@whitelist(allow_guest=True)`, mengembalikan `"pong"` (FR-SITE-4).
fn ping<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(Some(Json::String("pong".into()))) })
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new("frappe.ping", ping).allow_guest());
    // `handler.py` mengimpor `ping` ke globals-nya, jadi `/api/method/ping` (tanpa titik) juga sampai.
    reg.alias("ping", "frappe.ping");
}
