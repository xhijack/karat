//! Fernet decryption for encrypted Password fields (`api_secret`): port of `utils/password.py:decrypt`,
//! `get_decrypted_password`, `get_encryption_key` (FR-AUTH-3; docs/m2/auth.md 2.11; M2-D5, M2-D19).
//!
//! Fernet format (`cryptography.fernet.Fernet.decrypt` without a TTL): key = urlsafe base64 of 32 bytes (a 16-byte
//! HMAC-SHA256 key and then a 16-byte AES-128 key); token = urlsafe base64 of `0x80 || ts(8) || iv(16) ||
//! AES-128-CBC-PKCS7(plaintext) || HMAC-SHA256(32)`, with the HMAC computed over all bytes before it.
//!
//! Encryption: [`fernet_encrypt`] (`Fernet.encrypt`, used by `_save_passwords` since M3 S10, M3-D17). The site key is
//! read only through [`get_encryption_key`], which creates it when it is first needed (FR-AUTH-6, FR-CLI-2).

use crate::b64::py_urlsafe_b64decode;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hmac::{KeyInit, Mac};
use karat_core::config::get_or_create_site_config_value;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_http::ServerPaths;

/// Decryption failure by upstream exception class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecryptError {
    /// `ValueError("Fernet key must be 32 url-safe base64-encoded bytes.")` from the `Fernet` constructor.
    #[error("Fernet key must be 32 url-safe base64-encoded bytes.")]
    BadKey,
    /// `cryptography.fernet.InvalidToken` (base64, version, HMAC, padding).
    #[error("InvalidToken")]
    InvalidToken,
    /// `cstr(bytes)`: the plaintext is not UTF-8 (`UnicodeDecodeError`, a descendant of `ValueError`).
    #[error("plaintext is not UTF-8")]
    NotUtf8,
}

/// `Fernet(key).decrypt(token)` and then `cstr()`.
pub fn fernet_decrypt(token: &str, key: &str) -> Result<String, DecryptError> {
    let key = py_urlsafe_b64decode(key.as_bytes()).map_err(|_| DecryptError::BadKey)?;
    if key.len() != 32 {
        return Err(DecryptError::BadKey);
    }
    let (signing_key, encryption_key) = key.split_at(16);
    let data = py_urlsafe_b64decode(token.as_bytes()).map_err(|_| DecryptError::InvalidToken)?;
    // `_get_unverified_token_data`: version 0x80 and at least 9 bytes (version + timestamp).
    if data.first() != Some(&0x80) || data.len() < 9 {
        return Err(DecryptError::InvalidToken);
    }
    // `_verify_signature`: HMAC over data[:-32] compared with data[-32:].
    if data.len() < 32 {
        return Err(DecryptError::InvalidToken);
    }
    let (signed, tag) = data.split_at(data.len() - 32);
    let mut mac = <hmac::Hmac<sha2::Sha256> as KeyInit>::new_from_slice(signing_key)
        .map_err(|_| DecryptError::BadKey)?;
    mac.update(signed);
    mac.verify_slice(tag)
        .map_err(|_| DecryptError::InvalidToken)?;
    // `_decrypt_data`: iv = data[9:25], ciphertext = data[25:-32].
    if signed.len() < 25 {
        return Err(DecryptError::InvalidToken);
    }
    let (iv, ciphertext) = signed[9..].split_at(16);
    let dec = cbc::Decryptor::<aes::Aes128>::new_from_slices(encryption_key, iv)
        .map_err(|_| DecryptError::InvalidToken)?;
    let mut buf = ciphertext.to_vec();
    let plain = dec
        .decrypt_padded::<Pkcs7>(&mut buf)
        .map_err(|_| DecryptError::InvalidToken)?;
    String::from_utf8(plain.to_vec()).map_err(|_| DecryptError::NotUtf8)
}

/// Failure of `Fernet(key).encrypt(data)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncryptError {
    /// The `Fernet(key)` constructor failed (not 32 bytes of urlsafe base64): `utils/password.py:encrypt` answers it
    /// with `frappe.throw(_("Encryption key is in invalid format!"))`.
    #[error("Encryption key is in invalid format!")]
    BadKey,
    /// `os.urandom(16)` failed.
    #[error("os.urandom failed")]
    Random,
}

/// `Fernet(key).encrypt(data)` and then `cstr()` (`utils/password.py:encrypt`): `ts` = `int(time.time())`, a random
/// 16-byte IV (`os.urandom`). The token is random per call (DEV-2).
pub fn fernet_encrypt(data: &[u8], key: &str, ts: u64) -> Result<String, EncryptError> {
    let mut iv = [0u8; 16];
    getrandom::fill(&mut iv).map_err(|_| EncryptError::Random)?;
    fernet_encrypt_from_parts(data, key, ts, &iv)
}

/// `Fernet._encrypt_from_parts(data, current_time, iv)`: `0x80 || ts(8, big endian) || iv || AES-128-CBC-PKCS7 ||
/// HMAC-SHA256`, padded urlsafe base64.
pub fn fernet_encrypt_from_parts(
    data: &[u8],
    key: &str,
    ts: u64,
    iv: &[u8; 16],
) -> Result<String, EncryptError> {
    use base64::Engine as _;
    let key = py_urlsafe_b64decode(key.as_bytes()).map_err(|_| EncryptError::BadKey)?;
    if key.len() != 32 {
        return Err(EncryptError::BadKey);
    }
    let (signing_key, encryption_key) = key.split_at(16);
    let enc = cbc::Encryptor::<aes::Aes128>::new_from_slices(encryption_key, iv)
        .map_err(|_| EncryptError::BadKey)?;
    let mut buf = vec![0u8; (data.len() / 16 + 1) * 16];
    buf[..data.len()].copy_from_slice(data);
    let ciphertext = enc
        .encrypt_padded::<Pkcs7>(&mut buf, data.len())
        .map_err(|_| EncryptError::BadKey)?;
    let mut token = Vec::with_capacity(1 + 8 + 16 + ciphertext.len() + 32);
    token.push(0x80);
    token.extend_from_slice(&ts.to_be_bytes());
    token.extend_from_slice(iv);
    token.extend_from_slice(ciphertext);
    let mut mac = <hmac::Hmac<sha2::Sha256> as KeyInit>::new_from_slice(signing_key)
        .map_err(|_| EncryptError::BadKey)?;
    mac.update(&token);
    token.extend_from_slice(&mac.finalize().into_bytes());
    Ok(base64::engine::general_purpose::URL_SAFE.encode(token))
}

/// `Fernet.generate_key().decode()`: 32 random bytes, padded urlsafe base64.
fn generate_key() -> Result<String, EncryptError> {
    use base64::Engine as _;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|_| EncryptError::Random)?;
    Ok(base64::engine::general_purpose::URL_SAFE.encode(key))
}

/// `utils/password.py:get_encryption_key()`: the site's Fernet key. If the in-memory site config does not have it, the
/// key is looked up in the site and common config files (another process may have just written it), and if it is not
/// there either, it is created and written. The lookup and the write hold the same `site_config` file lock, so
/// concurrent callers get one key (upstream writes without checking again under the lock). The in-memory `Site` is
/// reloaded after its TTL; until then every caller reads the file.
pub async fn get_encryption_key(ctx: &mut Ctx) -> FrappeResult<String> {
    // A value that is not a string fails in the `Fernet` constructor (`BadKey`).
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    // `"encryption_key" not in frappe.local.conf`: `null` means the key is present, so it is never replaced by a new
    // key.
    if let Some(key) = ctx.site.config.0.get("encryption_key") {
        return Ok(text(key));
    }
    let paths = ServerPaths::of(ctx).ok_or_else(|| {
        FrappeError::internal("ServerPaths is missing from ctx.ext (site_config)")
    })?;
    let dir = paths.sites.join(&ctx.site.name);
    let fresh = generate_key().map_err(FrappeError::internal)?;
    let key = tokio::task::spawn_blocking(move || {
        get_or_create_site_config_value(&dir, "encryption_key", || fresh.into())
    })
    .await
    .map_err(FrappeError::internal)?
    .map_err(FrappeError::internal)?;
    Ok(text(&key))
}

/// The `frappe.throw` message in `decrypt()` on `InvalidToken` (`key` = `"<doctype>.<name>.<fieldname>"`).
pub fn invalid_token_message(key: &str) -> String {
    format!(
        "Failed to decrypt key {key}<br><br>Encryption key is invalid! Please check site_config.json<br><br>\
         If you have recently restored the site, you may need to copy the site_config.json containing the \
         original encryption key.<br><br>Please visit \
         https://frappecloud.com/docs/sites/migrate-an-existing-site#encryption-key for more information."
    )
}

/// A result of `get_decrypted_password(..., raise_exception=False)` that is not a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decrypted {
    /// There is no encrypted `__Auth` row, or decryption failed with `InvalidToken` (the message is already in
    /// `message_log`).
    None,
    /// `ValueError` from `Fernet(key)` or `cstr()`, not caught by `get_decrypted_password` (its caller in
    /// `validate_auth_via_api_keys` swallows it).
    ValueError,
}

/// `utils/password.py:get_decrypted_password(doctype, name, fieldname, raise_exception=False)`.
pub async fn get_decrypted_password(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    fieldname: &str,
) -> FrappeResult<Result<String, Decrypted>> {
    let Some(token) = auth_token(ctx, doctype, &Value::from(name), fieldname).await? else {
        return Ok(Err(Decrypted::None));
    };
    match decrypt_token(ctx, &token).await? {
        Ok(plain) => Ok(Ok(plain)),
        Err(DecryptError::InvalidToken) => {
            // frappe.throw(...) enters message_log before get_decrypted_password catches the ValidationError.
            let msg = invalid_token_message(&format!("{doctype}.{name}.{fieldname}"));
            let _ = ctx.msgprint(
                MsgPrint::new(msg)
                    .raise(ExcType::ValidationError)
                    .indicator("red"),
            );
            Ok(Err(Decrypted::None))
        }
        Err(DecryptError::BadKey | DecryptError::NotUtf8) => Ok(Err(Decrypted::ValueError)),
    }
}

/// `utils/password.py:get_decrypted_password(doctype, name, fieldname, raise_exception=True)` (FR-AUTH-6, M5 S8;
/// used by `Document.get_password`, `frappe.client.get_password`). `name` is bound as is, like `Auth.name ==
/// name` upstream (the document's `self.name`: text, or an int for an autoincrement DocType).
///
/// - No row with `encrypted = 1`, or an empty token: `frappe.throw("Password not found for {doctype} {name}
///   {fieldname}")` (`ValidationError` 417).
/// - `InvalidToken` (including an old token with a newly created key): `frappe.throw` with the long message
///   [`invalid_token_message`] (`ValidationError` 417, raised again because of `raise_exception`).
/// - The key is not in Fernet format or the plaintext is not UTF-8: `ValueError` 500 (not caught upstream).
pub async fn get_decrypted_password_strict(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    fieldname: &str,
) -> FrappeResult<String> {
    let name_text = py_str(name);
    let Some(token) = auth_token(ctx, doctype, name, fieldname).await? else {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Password not found for {doctype} {name_text} {fieldname}"),
        ));
    };
    match decrypt_token(ctx, &token).await? {
        Ok(plain) => Ok(plain),
        Err(DecryptError::InvalidToken) => Err(ctx.throw(
            ExcType::ValidationError,
            invalid_token_message(&format!("{doctype}.{name_text}.{fieldname}")),
        )),
        Err(e @ DecryptError::BadKey) => Err(FrappeError::new(ExcType::ValueError, e.to_string())),
        // `cstr(bytes)` -> `UnicodeDecodeError` (a descendant of `ValueError`; Karat has no such class in `ExcType`, so
        // `exc_type` becomes `ValueError`). Only possible for a token that was made outside `set_encrypted_password`.
        Err(e @ DecryptError::NotUtf8) => Err(FrappeError::new(ExcType::ValueError, e.to_string())),
    }
}

/// `str(name)` for the message and the key of `decrypt(..., key=f"{doctype}.{name}.{fieldname}")`.
fn py_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Null => "None".to_owned(),
        other => other.to_json().to_string(),
    }
}

/// `SELECT password FROM __Auth WHERE doctype, name, fieldname, encrypted = 1 LIMIT 1`; `None` if absent or
/// empty (`if result and result[0][0]`).
async fn auth_token(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    fieldname: &str,
) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `password` from `__Auth` where `doctype` = ? and `name` = ? and `fieldname` = ? \
         and `encrypted` = 1 limit 1",
        &[Value::from(doctype), name.clone(), Value::from(fieldname)],
    )
    .await?;
    Ok(
        match rows
            .into_iter()
            .next()
            .and_then(|r| r.get("password").cloned())
        {
            Some(Value::Str(s)) if !s.is_empty() => Some(s),
            _ => None,
        },
    )
}

/// `decrypt(token)` with the site key. A newly created key does not match an old token: `InvalidToken`, as
/// upstream.
async fn decrypt_token(ctx: &mut Ctx, token: &str) -> FrappeResult<Result<String, DecryptError>> {
    let key = get_encryption_key(ctx).await?;
    Ok(fernet_decrypt(token, &key))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    /// Vectors from `cryptography` 50.0.2 in the oracle container (docs/m2/auth.md 2.11).
    #[test]
    fn fernet_vectors() {
        assert_eq!(
            fernet_decrypt(
                "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==",
                KEY
            ),
            Ok("research-secret".to_owned())
        );
        assert_eq!(
            fernet_decrypt(
                "gAAAAABlU_EBAAECAwQFBgcICQoLDA0OD86WrWy1lXk7JpXMgwDHJs749b0vu3iNv6zYV-jZttrsGEIU48EjtWdkGkjTSeXlWA==",
                KEY
            ),
            Ok("rahasia-ü".to_owned())
        );
    }

    /// api_secret of user_limited in fixture v2 (`__Auth`, with the fixed encryption_key
    /// `karat_fixtures.seed.ENCRYPTION_KEY`).
    #[test]
    fn api_secret_fixture() {
        assert_eq!(
            fernet_decrypt(
                "gAAAAABrFvIT60CUTUhLlIJCjJ-mae0u5J8DGESwHEBvJYyM7ksgmNZzIFKFn9W-MVXhzGLTYNB6ULHoKpxjzomUp0Plw2e4Ew==",
                "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="
            ),
            Ok("ktlimitedsec001".to_owned())
        );
    }

    /// `Fernet(KEY)._encrypt_from_parts(data, 1765200000, bytes(range(16)))` from `cryptography` 50.0.2 in the oracle
    /// container (M3 S10).
    #[test]
    fn fernet_encrypt_vectors() {
        let iv: [u8; 16] = std::array::from_fn(|i| i as u8);
        for (data, token) in [
            (
                "research-secret",
                "gAAAAABpNtCAAAECAwQFBgcICQoLDA0ODxboV9H-jmKf9RLzMB8MMb7FMMu2hfCbbyDzcM48Z24pzdsJX_5Z7Cvc-jKhQq1Bhg==",
            ),
            (
                "rahasia-ü",
                "gAAAAABpNtCAAAECAwQFBgcICQoLDA0OD86WrWy1lXk7JpXMgwDHJs6Ef4_jsKo14TVTjZf9i6vS6A76sBTI4MKhbanWOBz5HA==",
            ),
            (
                "",
                "gAAAAABpNtCAAAECAwQFBgcICQoLDA0OD7eteCFsVWnW2hqrh_bbxWE4XURXGfIBDFw4IPva6FUss0tALACu5wr-fL2JiqzQ1A==",
            ),
            (
                "0123456789abcdef",
                "gAAAAABpNtCAAAECAwQFBgcICQoLDA0OD8zTj7aYw76sT2BMihR6GOexJN0dCt8_pFiKdeB6QS9WPpKBbpZdCI4DRGKUql4vp1ZhhDPkfFdBIRMZ1jUaZno=",
            ),
        ] {
            assert_eq!(
                fernet_encrypt_from_parts(data.as_bytes(), KEY, 1_765_200_000, &iv).as_deref(),
                Ok(token)
            );
        }
        let t = fernet_encrypt(b"x", KEY, 1).unwrap();
        assert_eq!(fernet_decrypt(&t, KEY), Ok("x".to_owned()));
        assert_eq!(t.len(), 100);
        assert_eq!(
            fernet_encrypt(b"x", "c2hvcnQ=", 1),
            Err(EncryptError::BadKey)
        );
    }

    #[test]
    fn broken_token() {
        let good = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        // One character in the middle is changed: the HMAC fails.
        let mut bad = good.to_owned();
        bad.replace_range(40..41, if &good[40..41] == "A" { "B" } else { "A" });
        assert_eq!(fernet_decrypt(&bad, KEY), Err(DecryptError::InvalidToken));
        // Another key (32 valid bytes): the HMAC fails.
        assert_eq!(
            fernet_decrypt(good, "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="),
            Err(DecryptError::InvalidToken)
        );
        assert_eq!(fernet_decrypt("", KEY), Err(DecryptError::InvalidToken));
        assert_eq!(fernet_decrypt("gA==", KEY), Err(DecryptError::InvalidToken));
        assert_eq!(fernet_decrypt("abc", KEY), Err(DecryptError::InvalidToken));
        // The key is not 32 bytes: ValueError from the constructor.
        assert_eq!(fernet_decrypt(good, "c2hvcnQ="), Err(DecryptError::BadKey));
        assert_eq!(fernet_decrypt(good, "!"), Err(DecryptError::BadKey));
    }

    /// A site without `encryption_key` in a temporary directory; its DB connection is never opened.
    struct KeylessSite(std::path::PathBuf);

    impl KeylessSite {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("karat-key-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("a.localhost")).unwrap();
            let common = r#"{"redis_cache": "redis://127.0.0.1:1"}"#;
            std::fs::write(dir.join("common_site_config.json"), common).unwrap();
            let site = Self(dir);
            let config = [("db_name", "x".into()), ("db_password", "p".into())]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect();
            assert!(
                karat_core::config::make_site_config(&site.0.join("a.localhost"), config).unwrap()
            );
            site
        }

        async fn ctx(&self) -> Ctx {
            let site = karat_db::Sites::new(self.0.clone())
                .get("a.localhost")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                karat_core::RequestHead::none(),
                std::sync::Arc::new(karat_core::SystemClock),
                std::sync::Arc::new(karat_core::SingleDoc::new("System Settings")),
            );
            ctx.ext.insert(std::sync::Arc::new(ServerPaths {
                apps: karat_http::layered_apps("/tidak/ada".into(), Vec::new()),
                assets: std::path::PathBuf::new().into(),
                sites: self.0.clone(),
            }));
            ctx
        }

        fn config(&self) -> std::path::PathBuf {
            self.0.join("a.localhost/site_config.json")
        }
    }

    impl Drop for KeylessSite {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The key is created when it is first needed and saved in the config with mode 0600; a value encrypted with it
    /// decrypts right away, also in a process that still has the old config.
    #[tokio::test]
    async fn key_created_when_needed() {
        use std::os::unix::fs::PermissionsExt;
        let site = KeylessSite::new("baru");
        let (mut a, mut b) = (site.ctx().await, site.ctx().await);
        let key = get_encryption_key(&mut a).await.unwrap();
        let token = fernet_encrypt(b"rahasia", &key, 1).unwrap();
        assert_eq!(
            decrypt_token(&mut b, &token).await.unwrap(),
            Ok("rahasia".to_owned())
        );
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(site.config()).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"db_name": "x", "db_password": "p", "encryption_key": key})
        );
        let mode = std::fs::metadata(site.config())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        // A token from another key is still `InvalidToken`.
        let old = fernet_encrypt(b"x", KEY, 1).unwrap();
        assert_eq!(
            decrypt_token(&mut a, &old).await.unwrap(),
            Err(DecryptError::InvalidToken)
        );
    }

    /// `"encryption_key": null` is rejected like a malformed key; the config is not written.
    #[tokio::test]
    async fn null_key_not_replaced() {
        let site = KeylessSite::new("null");
        let config = r#"{"db_name": "x", "encryption_key": null}"#;
        std::fs::write(site.config(), config).unwrap();
        let mut ctx = site.ctx().await;
        let key = get_encryption_key(&mut ctx).await.unwrap();
        assert_eq!(fernet_encrypt(b"x", &key, 1), Err(EncryptError::BadKey));
        assert_eq!(std::fs::read_to_string(site.config()).unwrap(), config);
    }

    /// A key that enters `common_site_config.json` after the process has read its config is used as is; the site config
    /// does not get its own key, which would shadow it.
    #[tokio::test]
    async fn new_key_in_common_config() {
        let site = KeylessSite::new("common");
        let mut ctx = site.ctx().await;
        let before = std::fs::read(site.config()).unwrap();
        let common =
            serde_json::json!({"redis_cache": "redis://127.0.0.1:1", "encryption_key": KEY});
        std::fs::write(site.0.join("common_site_config.json"), common.to_string()).unwrap();
        assert_eq!(get_encryption_key(&mut ctx).await.unwrap(), KEY);
        assert_eq!(std::fs::read(site.config()).unwrap(), before);
    }

    /// Concurrent callers that all see no key get the same key.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_creation_yields_one_key() {
        let site = KeylessSite::new("serentak");
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let mut ctx = site.ctx().await;
            tasks.push(tokio::spawn(async move {
                get_encryption_key(&mut ctx).await.unwrap()
            }));
        }
        let mut keys = std::collections::HashSet::new();
        for task in tasks {
            keys.insert(task.await.unwrap());
        }
        assert_eq!(keys.len(), 1, "{keys:?}");
    }
}
