//! The `Authorization` header (FR-AUTH-3; docs/m2/auth.md 2.10, 2.11, 7.4): port of `auth.py:validate_auth`,
//! `validate_oauth`, `validate_auth_via_api_keys`, `validate_api_key_secret`, `validate_auth_via_hooks`, and
//! `__init__.py:set_user`.
//!
//! The pipeline calls it for every method (including `OPTIONS`) after `HTTPRequest` (login/resume, CSRF). The header
//! is read as bytes (werkzeug: latin-1) and then split with `str.split(" ")`: only exactly two parts are processed.
//! `AttributeError`/`TypeError`/`ValueError` in the API key block are swallowed ([`ApiKeyError::Swallowed`]); a base64
//! failure (`binascii.Error`) becomes 400 `InvalidAuthorizationToken`; two parts without a user become 401
//! `AuthenticationError` without a message.

use crate::b64::{PyB64Error, py_b64decode};
use crate::crypto::{Decrypted, get_decrypted_password};
use crate::login::LoginManager;
use crate::session::Session;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, GUEST, Value};
use karat_db::query::QueryError;
use sea_query::{Alias, Expr, ExprTrait, Order, Query};
use serde_json::Map;

/// Result of the `try` block of `validate_auth_via_api_keys` when it does not succeed.
#[derive(Debug)]
pub enum ApiKeyError {
    /// `except (AttributeError, TypeError, ValueError): pass`.
    Swallowed,
    /// `AuthenticationError`, `InvalidAuthorizationToken`, and other errors that escape.
    Raise(FrappeError),
}

impl From<FrappeError> for ApiKeyError {
    fn from(e: FrappeError) -> Self {
        ApiKeyError::Raise(e)
    }
}

/// Header text as in werkzeug: every byte becomes one character (latin-1).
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

/// `auth.py:validate_oauth`: `Bearer` only. When `frappe.db.get_value("OAuth Bearer Token", token, "scopes")` is
/// None (the token does not exist), `.split` fails with an `AttributeError` that is swallowed. `str.lower()` on latin-1
/// text only yields `"bearer"` from ASCII letters, so a case-insensitive ASCII comparison is equivalent.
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
        // STUB S-AUTH-12: oauthlib verify_request for an existing OAuth Bearer Token (M7).
        return Err(ctx.not_implemented("Authorization Bearer with an OAuth Bearer Token"));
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
        // frappe.safe_decode: UnicodeDecodeError (ValueError) is swallowed.
        let text = String::from_utf8(decoded).map_err(|_| ApiKeyError::Swallowed)?;
        split_pair(&text)?
    } else if kind == b"token" {
        split_pair(&latin1(token))?
    } else {
        return Ok(());
    };
    validate_api_key_secret(ctx, &pair.0, &pair.1, source.as_deref()).await
}

/// `api_key, api_secret = s.split(":")`: anything but exactly two parts is a `ValueError`.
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
    // frappe.db.get_value(doctype, {"api_key": api_key, "enabled": True}, ["name"]): any exception (missing DocType or
    // column) becomes AuthenticationError. The column collation decides how api_key is compared (case-insensitive).
    // `frappe.qb.get_query` -> query_builder/builder.py:Base.validate_doctype (ASCII TABLE_NAME_PATTERN) runs first,
    // before the meta is read: one message "Invalid DocType: X" (review finding RULE2-5).
    if let Err(e) = karat_db::query::validate_doctype(&doctype) {
        if let QueryError::Throw { exc, message, .. } = e {
            let _ = ctx.throw(exc, message);
        }
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    if doctype != "User" && !doctype_exists(ctx, &doctype).await? {
        // database/query.py:Engine._validate_and_prepare_filter_field: `frappe.get_meta(self.doctype)` per filter field
        // (`api_key`, `enabled`) inside `try ... except DoesNotExistError`; the `frappe.throw` in get_meta has already
        // put its message in message_log, so the 401 carries two "DocType X not found" messages (oracle).
        for _ in ["api_key", "enabled"] {
            let _ = ctx.throw(
                ExcType::DoesNotExistError,
                format!("DocType {doctype} not found"),
            );
        }
        return Err(ApiKeyError::Raise(authentication_error()));
    }
    // The table identifier is the header text as is (not the canonical tabDocType name): MariaDB table names are
    // case-sensitive, so `kt simple` fails with 1146 as upstream does. Built with sea-query (D-6).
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
        // frappe.db.get_value("User", {"api_key": api_key}, ["name"]) without an enabled filter.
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
    // frappe.local.login_manager.user in ("", "Guest"): without login_manager (OPTIONS) the AttributeError is
    // swallowed.
    let Some(lm_user) = ctx.ext.get::<LoginManager>().map(|lm| lm.user.clone()) else {
        return Err(ApiKeyError::Swallowed);
    };
    if lm_user.as_deref().is_some_and(is_guest_or_empty) {
        set_user(ctx, user.as_deref().unwrap_or_default()).await?;
    }
    ctx.form_dict = form_dict;
    Ok(())
}

/// `frappe.get_meta(doctype)` succeeds: the `tabDocType` row exists (table collation, case-insensitive).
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

/// The first column of the first row, if it is text.
fn first_text(rows: Vec<karat_db::Row>) -> Option<String> {
    rows.into_iter()
        .next()
        .and_then(|r| match r.into_iter().next() {
            Some((_, Value::Str(s))) => Some(s),
            _ => None,
        })
}

/// `frappe.set_user(username)`: `session.user = session.sid = username`, `session.data = {}`, the per-request caches
/// are dropped, `form_dict` is emptied (the caller restores it). Cookies do not change. `ctx.user_type` follows
/// the new User (`is_system_user()` for tracebacks and permissions).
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
    fn splits_header_like_str_split() {
        assert_eq!(split_header(b"token a:b").len(), 2);
        assert_eq!(split_header(b"token  a:b").len(), 3);
        assert_eq!(split_header(b"token\ta:b").len(), 1);
        assert_eq!(split_header(b"").len(), 1);
        assert_eq!(split_header(b"Bearer ").len(), 2);
        assert_eq!(split_header(b"token a:b c").len(), 3);
    }

    #[test]
    fn key_secret_pair() {
        assert!(matches!(split_pair("a:b"), Ok((k, v)) if k == "a" && v == "b"));
        assert!(matches!(split_pair(":b"), Ok((k, _)) if k.is_empty()));
        assert!(matches!(split_pair("abc"), Err(ApiKeyError::Swallowed)));
        assert!(matches!(split_pair("a:b:c"), Err(ApiKeyError::Swallowed)));
    }

    #[test]
    fn latin1_per_byte() {
        assert_eq!(latin1(b"a\xe9"), "a\u{e9}");
        // Non-ASCII byte in Basic: non-ASCII str -> ValueError (swallowed, 401).
        assert_eq!(
            py_b64decode(latin1(b"YTp\xe9").as_bytes()),
            Err(PyB64Error::NonAscii)
        );
    }
}
