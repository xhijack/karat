//! Method HTTP realtime (FR-RT-2): `frappe.realtime.has_permission` dan `frappe.realtime.get_user_info`
//! (`frappe/realtime/__init__.py` 125-167). Keduanya `@whitelist(allow_guest=True)`. `has_permission` dipakai loopback
//! handler socket ([`crate::handlers`]); `get_user_info` hanya berguna untuk server realtime eksternal (Karat
//! memeriksa identitas CONNECT in-process, `server.rs:lookup_identity`).

use karat_core::cache::CacheBackend;
use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_http::registry::{Args, MethodResult, MethodSpec, Param, ParamType};
use karat_perm::HasPerm;
use serde_json::{Value as Json, json};

/// `SOCKETIO_SECRET_KEY` (kunci mentah di `redis_queue`, dibagi dengan server realtime eksternal).
pub const SOCKETIO_SECRET_KEY: &str = "socketio_auth_secret";

/// Daftarkan kedua method.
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
/// throw=True)` lalu `True`. `name` kosong = cek level DocType (`doc` falsy); nama yang tidak ada melempar
/// `DoesNotExistError` dari `frappe.get_doc` (404).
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

/// `hmac.compare_digest` untuk teks.
fn compare_digest(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `get_socketio_secret()`: baca `socketio_auth_secret` di `redis_queue`, buat `generate_hash(32)` bila belum ada.
/// Tanpa `SET NX` di fasad cache Karat: `SET` lalu `GET` ulang, sehingga dua proses yang balapan berakhir dengan
/// nilai tulisan terakhir (setiap pemanggilan membaca ulang kunci, tidak ada salinan lokal). None: Redis tidak
/// terjangkau.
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
            tracing::warn!(error = %e, "socketio_auth_secret tidak terbaca");
            return None;
        }
    }
    let fresh = karat_core::random::generate_hash(32).ok()?;
    if let Err(e) = backend
        .set(SOCKETIO_SECRET_KEY, fresh.into_bytes(), None)
        .await
    {
        tracing::warn!(error = %e, "socketio_auth_secret tidak tertulis");
        return None;
    }
    match backend.get(SOCKETIO_SECRET_KEY).await {
        Ok(Some(v)) => Some(String::from_utf8_lossy(&v).into_owned()),
        _ => None,
    }
}

/// `get_user_info()`: `{}` bila header `X-Frappe-Socket-Secret` kosong atau tidak cocok; selain itu `{user,
/// user_type, installed_apps}`.
///
/// Urutan berbeda dari upstream (yang membaca rahasia dulu): tanpa header, Redis tidak disentuh, jadi kunci
/// `socketio_auth_secret` tidak dibuat oleh request yang pasti dijawab `{}` (hasil HTTP sama; Redis yang mati
/// membuat upstream 500 untuk request tanpa header, Karat `{}`).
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
                "redis.exceptions.ConnectionError: redis_queue tidak terjangkau",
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
    fn compare_digest_panjang_dan_isi() {
        assert!(compare_digest(b"abc", b"abc"));
        assert!(!compare_digest(b"abc", b"abd"));
        assert!(!compare_digest(b"abc", b"abcd"));
        assert!(compare_digest(b"", b""));
    }

    #[test]
    fn method_terdaftar_allow_guest() {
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
