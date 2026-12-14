//! Dekripsi Fernet untuk field Password terenkripsi (`api_secret`): port `utils/password.py:decrypt`,
//! `get_decrypted_password`, `get_encryption_key` (FR-AUTH-3; docs/m2/auth.md 2.11; M2-D5, M2-D19).
//!
//! Format Fernet (`cryptography.fernet.Fernet.decrypt` tanpa TTL): key = urlsafe base64 32 byte (16 byte kunci
//! HMAC-SHA256 lalu 16 byte kunci AES-128); token = urlsafe base64 dari `0x80 || ts(8) || iv(16) ||
//! AES-128-CBC-PKCS7(plaintext) || HMAC-SHA256(32)`, HMAC dihitung atas semua byte sebelumnya.
//!
//! Enkripsi: [`fernet_encrypt`] (`Fernet.encrypt`, dipakai `_save_passwords` sejak M3 S10, M3-D17). `encryption_key`
//! yang dibuat otomatis tetap FR-AUTH-6 (M5). Karat tidak pernah menulis config site: tanpa `encryption_key`,
//! dekripsi diperlakukan seperti key yang salah (DEV-21).

use crate::b64::py_urlsafe_b64decode;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hmac::{KeyInit, Mac};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};

/// Kegagalan dekripsi menurut kelas exception upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecryptError {
    /// `ValueError("Fernet key must be 32 url-safe base64-encoded bytes.")` dari konstruktor `Fernet`.
    #[error("Fernet key must be 32 url-safe base64-encoded bytes.")]
    BadKey,
    /// `cryptography.fernet.InvalidToken` (base64, versi, HMAC, padding).
    #[error("InvalidToken")]
    InvalidToken,
    /// `cstr(bytes)`: plaintext bukan UTF-8 (`UnicodeDecodeError`, turunan `ValueError`).
    #[error("plaintext bukan UTF-8")]
    NotUtf8,
}

/// `Fernet(key).decrypt(token)` lalu `cstr()`.
pub fn fernet_decrypt(token: &str, key: &str) -> Result<String, DecryptError> {
    let key = py_urlsafe_b64decode(key.as_bytes()).map_err(|_| DecryptError::BadKey)?;
    if key.len() != 32 {
        return Err(DecryptError::BadKey);
    }
    let (signing_key, encryption_key) = key.split_at(16);
    let data = py_urlsafe_b64decode(token.as_bytes()).map_err(|_| DecryptError::InvalidToken)?;
    // `_get_unverified_token_data`: versi 0x80 dan minimal 9 byte (versi + timestamp).
    if data.first() != Some(&0x80) || data.len() < 9 {
        return Err(DecryptError::InvalidToken);
    }
    // `_verify_signature`: HMAC atas data[:-32] dibanding data[-32:].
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

/// Kegagalan `Fernet(key).encrypt(data)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncryptError {
    /// Konstruktor `Fernet(key)` gagal (bukan 32 byte urlsafe base64): `utils/password.py:encrypt` menjawabnya
    /// `frappe.throw(_("Encryption key is in invalid format!"))`.
    #[error("Encryption key is in invalid format!")]
    BadKey,
    /// `os.urandom(16)` gagal.
    #[error("os.urandom gagal")]
    Random,
}

/// `Fernet(key).encrypt(data)` lalu `cstr()` (`utils/password.py:encrypt`): `ts` = `int(time.time())`, IV 16 byte
/// acak (`os.urandom`). Tokennya acak per panggilan (DEV-2).
pub fn fernet_encrypt(data: &[u8], key: &str, ts: u64) -> Result<String, EncryptError> {
    let mut iv = [0u8; 16];
    getrandom::fill(&mut iv).map_err(|_| EncryptError::Random)?;
    fernet_encrypt_from_parts(data, key, ts, &iv)
}

/// `Fernet._encrypt_from_parts(data, current_time, iv)`: `0x80 || ts(8, big endian) || iv || AES-128-CBC-PKCS7 ||
/// HMAC-SHA256`, urlsafe base64 berpadding.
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

/// Pesan `frappe.throw` di `decrypt()` saat `InvalidToken` (`key` = `"<doctype>.<name>.<fieldname>"`).
pub fn invalid_token_message(key: &str) -> String {
    format!(
        "Failed to decrypt key {key}<br><br>Encryption key is invalid! Please check site_config.json<br><br>\
         If you have recently restored the site, you may need to copy the site_config.json containing the \
         original encryption key.<br><br>Please visit \
         https://frappecloud.com/docs/sites/migrate-an-existing-site#encryption-key for more information."
    )
}

/// Hasil `get_decrypted_password(..., raise_exception=False)` yang tidak berupa string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decrypted {
    /// Tidak ada baris `__Auth` terenkripsi, atau dekripsi gagal `InvalidToken` (pesan sudah masuk `message_log`).
    None,
    /// `ValueError` dari `Fernet(key)` atau `cstr()`, tidak ditangkap `get_decrypted_password` (pemanggil di
    /// `validate_auth_via_api_keys` menelannya).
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
    match decrypt_token(ctx, &token) {
        Ok(plain) => Ok(Ok(plain)),
        Err(DecryptError::InvalidToken) => {
            // frappe.throw(...) masuk message_log sebelum ValidationError ditangkap get_decrypted_password.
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
/// dipakai `Document.get_password`, `frappe.client.get_password`). `name` diikat apa adanya seperti `Auth.name ==
/// name` upstream (`self.name` dokumen: teks, atau int untuk DocType autoincrement).
///
/// - Tidak ada baris `encrypted = 1` atau token kosong: `frappe.throw("Password not found for {doctype} {name}
///   {fieldname}")` (`ValidationError` 417).
/// - `InvalidToken` (termasuk tanpa `encryption_key`, DEV-21): `frappe.throw` pesan panjang [`invalid_token_message`]
///   (`ValidationError` 417, dilempar ulang karena `raise_exception`).
/// - Key bukan format Fernet atau plaintext bukan UTF-8: `ValueError` 500 (tidak ditangkap upstream).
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
    match decrypt_token(ctx, &token) {
        Ok(plain) => Ok(plain),
        Err(DecryptError::InvalidToken) => Err(ctx.throw(
            ExcType::ValidationError,
            invalid_token_message(&format!("{doctype}.{name_text}.{fieldname}")),
        )),
        Err(e @ DecryptError::BadKey) => Err(FrappeError::new(ExcType::ValueError, e.to_string())),
        // `cstr(bytes)` -> `UnicodeDecodeError` (turunan `ValueError`; Karat tidak punya kelas itu di `ExcType`, jadi
        // `exc_type` menjadi `ValueError`). Hanya mungkin untuk token yang dibuat di luar `set_encrypted_password`.
        Err(e @ DecryptError::NotUtf8) => Err(FrappeError::new(ExcType::ValueError, e.to_string())),
    }
}

/// `str(name)` untuk pesan dan kunci `decrypt(..., key=f"{doctype}.{name}.{fieldname}")`.
fn py_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Null => "None".to_owned(),
        other => other.to_json().to_string(),
    }
}

/// `SELECT password FROM __Auth WHERE doctype, name, fieldname, encrypted = 1 LIMIT 1`; `None` bila tidak ada atau
/// kosong (`if result and result[0][0]`).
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

/// `decrypt(token)` dengan `encryption_key` site. get_encryption_key(): Karat tidak membuat dan menulis key baru
/// (DEV-21); tanpa key, dekripsi gagal seperti key yang berbeda (upstream: key baru yang tidak cocok dengan token lama
/// -> InvalidToken).
fn decrypt_token(ctx: &Ctx, token: &str) -> Result<String, DecryptError> {
    match ctx
        .site
        .config
        .get("encryption_key")
        .and_then(|v| v.as_str())
    {
        Some(key) => fernet_decrypt(token, key),
        None => Err(DecryptError::InvalidToken),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    /// Vektor dari `cryptography` 50.0.2 di container oracle (docs/m2/auth.md 2.11).
    #[test]
    fn vektor_fernet() {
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

    /// api_secret user_limited fixture v2 (`__Auth`, encryption_key tetap `karat_fixtures.seed.ENCRYPTION_KEY`).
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

    /// `Fernet(KEY)._encrypt_from_parts(data, 1765200000, bytes(range(16)))` dari `cryptography` 50.0.2 di container
    /// oracle (M3 S10).
    #[test]
    fn vektor_fernet_encrypt() {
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
    fn token_rusak() {
        let good = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        // Satu karakter di tengah diganti: HMAC gagal.
        let mut bad = good.to_owned();
        bad.replace_range(40..41, if &good[40..41] == "A" { "B" } else { "A" });
        assert_eq!(fernet_decrypt(&bad, KEY), Err(DecryptError::InvalidToken));
        // Key lain (32 byte sah): HMAC gagal.
        assert_eq!(
            fernet_decrypt(good, "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="),
            Err(DecryptError::InvalidToken)
        );
        assert_eq!(fernet_decrypt("", KEY), Err(DecryptError::InvalidToken));
        assert_eq!(fernet_decrypt("gA==", KEY), Err(DecryptError::InvalidToken));
        assert_eq!(fernet_decrypt("abc", KEY), Err(DecryptError::InvalidToken));
        // Key bukan 32 byte: ValueError konstruktor.
        assert_eq!(fernet_decrypt(good, "c2hvcnQ="), Err(DecryptError::BadKey));
        assert_eq!(fernet_decrypt(good, "!"), Err(DecryptError::BadKey));
    }
}
