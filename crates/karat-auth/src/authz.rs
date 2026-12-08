//! Header `Authorization` (FR-AUTH-3; docs/m2/auth.md 2.10, 2.11, 7.4): port `auth.py:validate_auth`,
//! `validate_oauth`, `validate_auth_via_api_keys`, `validate_api_key_secret`, `validate_auth_via_hooks`, dan
//! `__init__.py:set_user`.
//!
//! Dipanggil pipeline untuk semua method (termasuk `OPTIONS`) setelah `HTTPRequest` (login/resume, CSRF). Header
//! dibaca sebagai byte (werkzeug: latin-1) lalu dipecah `str.split(" ")`: hanya tepat dua bagian yang diproses.
//! `AttributeError`/`TypeError`/`ValueError` di blok API key ditelan ([`ApiKeyError::Swallowed`]); kegagalan base64
//! (`binascii.Error`) menjadi 400 `InvalidAuthorizationToken`; dua bagian tanpa user menjadi 401
//! `AuthenticationError` tanpa pesan.

use crate::b64::{PyB64Error, py_b64decode};
use crate::crypto::{Decrypted, get_decrypted_password};
use crate::login::LoginManager;
use crate::session::Session;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, GUEST, Value};
use karat_db::query::QueryError;
use sea_query::{Alias, Expr, ExprTrait, Order, Query};
use serde_json::Map;

/// Hasil blok `try` `validate_auth_via_api_keys` yang tidak sukses.
#[derive(Debug)]
pub enum ApiKeyError {
    /// `except (AttributeError, TypeError, ValueError): pass`.
    Swallowed,
    /// `AuthenticationError`, `InvalidAuthorizationToken`, dan error lain yang lolos.
    Raise(FrappeError),
}

impl From<FrappeError> for ApiKeyError {
    fn from(e: FrappeError) -> Self {
        ApiKeyError::Raise(e)
    }
}

/// Teks header seperti werkzeug: setiap byte menjadi satu karakter (latin-1).
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// `get_request_header("Authorization", "").split(" ")`.
pub fn split_header(raw: &[u8]) -> Vec<&[u8]> {
    raw.split(|b| *b == b' ').collect()
}

fn is_guest_or_empty(user: &str) -> bool {
    user.is_empty() || user == GUEST
}

fn authentication_error() -> FrappeError {
    FrappeError::new(ExcType::AuthenticationError, "")
}

/// `auth.py:validate_auth()`.
pub async fn validate_auth(ctx: &mut Ctx) -> FrappeResult<()> {
    let raw: Vec<u8> = ctx
        .request
        .headers
        .get("authorization")
        .map(|v| v.as_bytes().to_vec())
        .unwrap_or_default();
    let parts = split_header(&raw);
    let user_before = ctx.user.clone();
    if let [auth_type, token] = parts.as_slice() {
        validate_oauth(ctx, auth_type, token).await?;
        match validate_auth_via_api_keys(ctx, auth_type, token).await {
            Ok(()) | Err(ApiKeyError::Swallowed) => {}
            Err(ApiKeyError::Raise(e)) => return Err(e),
        }
    }
    crate::hooks::validate_auth_via_hooks(ctx).await?;
    if parts.len() == 2 && is_guest_or_empty(&ctx.user) {
        return Err(authentication_error());
    }
    if ctx.user != user_before && !is_guest_or_empty(&ctx.user) {
        let user = ctx.user.clone();
        let info = crate::user::get_user_info(ctx, &user).await?;
        crate::login::validate_ip_address(ctx, info.as_ref())?;
    }
    Ok(())
}

/// `auth.py:validate_oauth`: hanya `Bearer`. `frappe.db.get_value("OAuth Bearer Token", token, "scopes")` yang
/// None (token tidak ada) membuat `.split` gagal `AttributeError` yang ditelan. `str.lower()` pada teks latin-1
/// hanya menghasilkan `"bearer"` dari huruf ASCII, jadi perbandingan ASCII tanpa huruf besar-kecil setara.
async fn validate_oauth(ctx: &mut Ctx, auth_type: &[u8], token: &[u8]) -> FrappeResult<()> {
    if !auth_type.eq_ignore_ascii_case(b"bearer") {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `scopes` from `tabOAuth Bearer Token` where `name` = ? order by `creation` desc limit 1",
        &[Value::Str(latin1(token))],
    )
    .await?;
    let scopes = rows.into_iter().next().and_then(|r| match r.get("scopes") {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    });
    if scopes.is_some() {
        // STUB S-AUTH-12: oauthlib verify_request untuk OAuth Bearer Token yang ada (M7).
        return Err(ctx.not_implemented("Authorization Bearer dengan OAuth Bearer Token"));
    }
    Ok(())
}

/// `auth.py:validate_auth_via_api_keys`.
async fn validate_auth_via_api_keys(
    ctx: &mut Ctx,
    auth_type: &[u8],
    token: &[u8],
) -> Result<(), ApiKeyError> {
    let source = ctx
        .request
        .headers
        .get("frappe-authorization-source")
        .map(|v| latin1(v.as_bytes()));
    let kind = auth_type.to_ascii_lowercase();
    let pair = if kind == b"basic" {
        let decoded = match py_b64decode(token) {
            Ok(d) => d,
            Err(PyB64Error::NonAscii) => return Err(ApiKeyError::Swallowed),
            Err(PyB64Error::Binascii) => {
                return Err(ApiKeyError::Raise(ctx.throw(
                    ExcType::InvalidAuthorizationToken,
                    "Failed to decode token, please provide a valid base64-encoded token.",
                )));
            }
        };
        // frappe.safe_decode: UnicodeDecodeError (ValueError) ditelan.
        let text = String::from_utf8(decoded).map_err(|_| ApiKeyError::Swallowed)?;
        split_pair(&text)?
    } else if kind == b"token" {
        split_pair(&latin1(token))?
    } else {
        return Ok(());
    };
    validate_api_key_secret(ctx, &pair.0, &pair.1, source.as_deref()).await
}

/// `api_key, api_secret = s.split(":")`: selain tepat dua bagian `ValueError`.
fn split_pair(s: &str) -> Result<(String, String), ApiKeyError> {
    let mut it = s.split(':');
    match (it.next(), it.next(), it.next()) {
        (Some(k), Some(v), None) => Ok((k.to_owned(), v.to_owned())),
        _ => Err(ApiKeyError::Swallowed),
    }
}

/// `auth.py:validate_api_key_secret(api_key, api_secret, frappe_authorization_source)`.
async fn validate_api_key_secret(
    ctx: &mut Ctx,
    api_key: &str,
    api_secret: &str,
    source: Option<&str>,
) -> Result<(), ApiKeyError> {
    if api_key.is_empty() || api_secret.is_empty() {
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    let doctype = source
        .filter(|s| !s.is_empty())
        .unwrap_or("User")
        .to_owned();
    // frappe.db.get_value(doctype, {"api_key": api_key, "enabled": True}, ["name"]): exception apa pun (DocType atau
    // kolom tidak ada) menjadi AuthenticationError. Collation kolom menentukan perbandingan api_key (tidak peka huruf).
    // `frappe.qb.get_query` -> query_builder/builder.py:Base.validate_doctype (TABLE_NAME_PATTERN ASCII) lebih dulu,
    // sebelum meta dibaca: satu pesan "Invalid DocType: X" (temuan review RULE2-5).
    if let Err(e) = karat_db::query::validate_doctype(&doctype) {
        if let QueryError::Throw { exc, message, .. } = e {
            let _ = ctx.throw(exc, message);
        }
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    if doctype != "User" && !doctype_exists(ctx, &doctype).await? {
        // database/query.py:Engine._validate_and_prepare_filter_field: `frappe.get_meta(self.doctype)` per field
        // filter (`api_key`, `enabled`) di dalam `try ... except DoesNotExistError`; `frappe.throw` di get_meta sudah
        // menaruh pesannya di message_log, jadi 401 membawa dua pesan "DocType X not found" (oracle).
        for _ in ["api_key", "enabled"] {
            let _ = ctx.throw(
                ExcType::DoesNotExistError,
                format!("DocType {doctype} not found"),
            );
        }
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    // Identifier tabel = teks header apa adanya (bukan nama kanonis tabDocType): nama tabel MariaDB peka huruf,
    // jadi `kt simple` gagal 1146 seperti upstream. Dibangun sea-query (D-6).
    let stmt = Query::select()
        .column("name")
        .from(Alias::new(karat_db::table_name(&doctype)))
        .and_where(Expr::col("api_key").eq(api_key))
        .and_where(Expr::col("enabled").eq(1))
        .order_by("creation", Order::Desc)
        .limit(1)
        .to_owned();
    let docname = match karat_db::qb::select(&mut ctx.db, &stmt).await {
        Ok(rows) => rows.into_iter().next().and_then(|r| match r.get("name") {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        }),
        Err(_) => return Err(ApiKeyError::Raise(authentication_error())),
    };
    let Some(docname) = docname.filter(|n| !n.is_empty()) else {
        return Err(ApiKeyError::Raise(authentication_error()));
    };
    let form_dict = ctx.form_dict.clone();
    let secret = match get_decrypted_password(ctx, &doctype, &docname, "api_secret").await? {
        Ok(s) => s,
        Err(Decrypted::ValueError) => return Err(ApiKeyError::Swallowed),
        Err(Decrypted::None) => return Err(ApiKeyError::Raise(authentication_error())),
    };
    if secret.is_empty() || api_secret != secret {
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    let user = if doctype == "User" {
        // frappe.db.get_value("User", {"api_key": api_key}, ["name"]) tanpa filter enabled.
        first_str(
            ctx,
            "select `name` from `tabUser` where `api_key` = ? order by `creation` desc limit 1",
            api_key,
        )
        .await?
    } else {
        let stmt = Query::select()
            .column("user")
            .from(Alias::new(karat_db::table_name(&doctype)))
            .and_where(Expr::col("name").eq(docname.as_str()))
            .order_by("creation", Order::Desc)
            .limit(1)
            .to_owned();
        let rows = karat_db::qb::select(&mut ctx.db, &stmt)
            .await
            .map_err(FrappeError::from)?;
        first_text(rows)
    };
    // frappe.local.login_manager.user in ("", "Guest"): tanpa login_manager (OPTIONS) AttributeError ditelan.
    let Some(lm_user) = ctx.ext.get::<LoginManager>().map(|lm| lm.user.clone()) else {
        return Err(ApiKeyError::Swallowed);
    };
    if lm_user.as_deref().is_some_and(is_guest_or_empty) {
        set_user(ctx, user.as_deref().unwrap_or_default()).await?;
    }
    ctx.form_dict = form_dict;
    Ok(())
}

/// `frappe.get_meta(doctype)` berhasil: baris `tabDocType` ada (collation tabel, tidak peka huruf).
async fn doctype_exists(ctx: &mut Ctx, doctype: &str) -> FrappeResult<bool> {
    Ok(first_str(
        ctx,
        "select `name` from `tabDocType` where `name` = ? limit 1",
        doctype,
    )
    .await?
    .is_some())
}

async fn first_str(ctx: &mut Ctx, sql: &str, param: &str) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(param)]).await?;
    Ok(first_text(rows))
}

/// Kolom pertama baris pertama bila teks.
fn first_text(rows: Vec<karat_db::Row>) -> Option<String> {
    rows.into_iter()
        .next()
        .and_then(|r| match r.into_iter().next() {
            Some((_, Value::Str(s))) => Some(s),
            _ => None,
        })
}

/// `frappe.set_user(username)`: `session.user = session.sid = username`, `session.data = {}`, cache per request
/// dibuang, `form_dict` dikosongkan (pemanggil memulihkannya). Cookie tidak berubah. `ctx.user_type` mengikuti
/// User baru (`is_system_user()` untuk traceback dan permission).
pub async fn set_user(ctx: &mut Ctx, user: &str) -> FrappeResult<()> {
    if let Some(s) = ctx.ext.get_mut::<Session>() {
        s.user = user.to_owned();
        s.local_sid = user.to_owned();
        s.data = Map::new();
    }
    let user_type = crate::user::get_user_info(ctx, user)
        .await?
        .and_then(|i| i.user_type);
    ctx.set_user(user, user_type);
    ctx.form_dict = Map::new();
    karat_perm::cache::clear(ctx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pecah_header_seperti_str_split() {
        assert_eq!(split_header(b"token a:b").len(), 2);
        assert_eq!(split_header(b"token  a:b").len(), 3);
        assert_eq!(split_header(b"token\ta:b").len(), 1);
        assert_eq!(split_header(b"").len(), 1);
        assert_eq!(split_header(b"Bearer ").len(), 2);
        assert_eq!(split_header(b"token a:b c").len(), 3);
    }

    #[test]
    fn pasangan_key_secret() {
        assert!(matches!(split_pair("a:b"), Ok((k, v)) if k == "a" && v == "b"));
        assert!(matches!(split_pair(":b"), Ok((k, _)) if k.is_empty()));
        assert!(matches!(split_pair("abc"), Err(ApiKeyError::Swallowed)));
        assert!(matches!(split_pair("a:b:c"), Err(ApiKeyError::Swallowed)));
    }

    #[test]
    fn latin1_per_byte() {
        assert_eq!(latin1(b"a\xe9"), "a\u{e9}");
        // Byte non-ASCII di Basic: str non-ASCII -> ValueError (ditelan, 401).
        assert_eq!(
            py_b64decode(latin1(b"YTp\xe9").as_bytes()),
            Err(PyB64Error::NonAscii)
        );
    }
}
