//! Realtime HTTP methods (FR-RT-2): `frappe.realtime.has_permission` and `frappe.realtime.get_user_info`
//! (`frappe/realtime/__init__.py` 125-167). Both are `@whitelist(allow_guest=True)`. `has_permission` is used by the
//! loopback of the socket handlers ([`crate::handlers`]); `get_user_info` is only useful for an external realtime
//! server (Karat checks the CONNECT identity in-process, `server.rs:lookup_identity`).

use karat_core::cache::CacheBackend;
use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_http::registry::{Args, MethodResult, MethodSpec, Param, ParamType};
use karat_perm::HasPerm;
use serde_json::{Value as Json, json};

/// `SOCKETIO_SECRET_KEY` (raw key in `redis_queue`, shared with an external realtime server).
pub const SOCKETIO_SECRET_KEY: &str = "socketio_auth_secret";

/// Register both methods.
pub fn register(reg: &mut karat_http::Registry) {
    reg.method(
        MethodSpec::new("frappe.realtime.has_permission", has_permission)
            .allow_guest()
            .params(&[
                Param::required("doctype", ParamType::Str),
                Param::required("name", ParamType::Str),
                Param::with_default("ptype", ParamType::Str),
            ]),
    );
    reg.method(MethodSpec::new("frappe.realtime.get_user_info", get_user_info).allow_guest());
}

/// `has_permission(doctype, name, ptype="read")`: `frappe.has_permission(doctype, doc=name, ptype=ptype,
/// throw=True)` and then `True`. Empty `name` = DocType-level check (`doc` is falsy); a name that does not exist raises
/// `DoesNotExistError` from `frappe.get_doc` (404).
fn has_permission<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let doctype = args.str("doctype").unwrap_or_default().to_owned();
        let name = args.str("name").unwrap_or_default().to_owned();
        let ptype = args.str("ptype").unwrap_or("read").to_owned();
        let mut req = HasPerm::new(&doctype, &ptype);
        if !name.is_empty() {
            req = req.name(&name);
        }
        karat_perm::has_permission_or_throw(ctx, req).await?;
        Ok(Some(Json::Bool(true)))
    })
}

/// `hmac.compare_digest` for text.
fn compare_digest(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `get_socketio_secret()`: read `socketio_auth_secret` in `redis_queue`, create `generate_hash(32)` when it does not
/// exist yet with `SET NX` and then `GET` again as upstream (the first writer wins: two processes, or another realtime
/// server on the same `redis_queue`, do not overwrite a secret that is already in use; review G2 D-2). None: Redis is
/// unreachable.
async fn get_socketio_secret(ctx: &Ctx) -> Option<String> {
    let url = ctx
        .site
        .config
        .str("redis_queue")
        .unwrap_or("redis://127.0.0.1:11311");
    let backend = karat_db::cache::RedisBackend::new(url);
    match backend.get(SOCKETIO_SECRET_KEY).await {
        Ok(Some(v)) => return Some(String::from_utf8_lossy(&v).into_owned()),
        Ok(None) => {}
        Err(e) => {
            tracing::warn!(error = %e, "socketio_auth_secret cannot be read");
            return None;
        }
    }
    let fresh = karat_core::random::generate_hash(32).ok()?;
    if let Err(e) = backend
        .set_nx(SOCKETIO_SECRET_KEY, fresh.into_bytes())
        .await
    {
        tracing::warn!(error = %e, "socketio_auth_secret cannot be written");
        return None;
    }
    match backend.get(SOCKETIO_SECRET_KEY).await {
        Ok(Some(v)) => Some(String::from_utf8_lossy(&v).into_owned()),
        _ => None,
    }
}

/// `get_user_info()`: `{}` when the header `X-Frappe-Socket-Secret` is empty or does not match; otherwise `{user,
/// user_type, installed_apps}`.
///
/// The order differs from upstream (which reads the secret first): without the header Redis is not touched, so the key
/// `socketio_auth_secret` is not created by a request that is certain to get `{}` (same HTTP result; a dead Redis
/// makes upstream answer 500 to a request without the header, Karat `{}`).
fn get_user_info<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let provided = ctx
            .request
            .header("x-frappe-socket-secret")
            .filter(|p| !p.is_empty())
            .map(str::to_owned);
        let Some(provided) = provided else {
            return Ok(Some(json!({})));
        };
        let Some(trusted) = get_socketio_secret(ctx).await else {
            return Err(FrappeError::internal(
                "redis.exceptions.ConnectionError: redis_queue is unreachable",
            ));
        };
        if !compare_digest(trusted.as_bytes(), provided.as_bytes()) {
            return Ok(Some(json!({})));
        }
        let apps = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        Ok(Some(json!({
            "user": ctx.user,
            "user_type": ctx.user_type,
            "installed_apps": *apps,
        })))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_digest_length_and_content() {
        assert!(compare_digest(b"abc", b"abc"));
        assert!(!compare_digest(b"abc", b"abd"));
        assert!(!compare_digest(b"abc", b"abcd"));
        assert!(compare_digest(b"", b""));
    }

    #[test]
    fn registered_methods_allow_guest() {
        let mut reg = karat_http::Registry::new();
        register(&mut reg);
        for path in [
            "frappe.realtime.has_permission",
            "frappe.realtime.get_user_info",
        ] {
            let spec = reg.get(path);
            assert!(spec.is_some_and(|s| s.allow_guest), "{path}");
        }
    }
}
