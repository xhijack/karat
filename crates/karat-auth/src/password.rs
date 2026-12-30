//! Verification of password hashes from the `__Auth` table (FR-AUTH-5, D13).
//!
//! The oracle uses `passlib.context.CryptContext(schemes=["pbkdf2_sha256", "argon2"])` (`frappe/utils/password.py`).
//! passlib's `pbkdf2_sha256` format is NOT standard PHC: `$pbkdf2-sha256$<rounds>$<salt>$<checksum>` with passlib's
//! "ab64" base64 variant (the standard base64 alphabet, `+` replaced by `.`, no padding). Checksum = 32-byte
//! PBKDF2-HMAC-SHA256. passlib's `argon2` hashes are in standard PHC format and are verified with the `argon2` crate
//! (DEV-7: the oracle has no argon2 backend and answers 500).
//!
//! New hashes use the default scheme of `passlibctx` (`pbkdf2_sha256`, 29000 rounds, 16-byte salt) through
//! [`hash_default`]; `passlibctx.needs_update` is ported in [`needs_update`] (FR-AUTH-5).

use argon2::password_hash::PasswordVerifier;
use argon2::password_hash::phc::PasswordHash;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum HashError {
    #[error("unknown hash format")]
    UnknownScheme,
    #[error("corrupt pbkdf2_sha256 hash")]
    Malformed,
}

/// Decodes passlib's "ab64" (`passlib.utils.binary.ab64_decode`).
fn ab64_decode(s: &str) -> Result<Vec<u8>, HashError> {
    STANDARD_NO_PAD
        .decode(s.replace('.', "+"))
        .map_err(|_| HashError::Malformed)
}

/// `True` if `password` matches `hash`. The checksum comparison is constant-time.
pub fn verify(password: &str, hash: &str) -> Result<bool, HashError> {
    if let Some(rest) = hash.strip_prefix("$pbkdf2-sha256$") {
        let mut parts = rest.split('$');
        let (Some(rounds), Some(salt), Some(checksum), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(HashError::Malformed);
        };
        let rounds: u32 = rounds.parse().map_err(|_| HashError::Malformed)?;
        let salt = ab64_decode(salt)?;
        let expected = ab64_decode(checksum)?;
        if expected.len() != 32 || rounds == 0 {
            return Err(HashError::Malformed);
        }
        let mut out = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), &salt, rounds, &mut out);
        Ok(constant_time_eq(&out, &expected))
    } else if hash.starts_with("$argon2") {
        let parsed = PasswordHash::new(hash).map_err(|_| HashError::Malformed)?;
        Ok(argon2::Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    } else {
        Err(HashError::UnknownScheme)
    }
}

/// `pbkdf2_sha256.default_rounds` of passlib 1.7.4.
pub const PBKDF2_DEFAULT_ROUNDS: u32 = 29000;

/// Encodes passlib's "ab64" (`ab64_encode`): standard base64 without padding, `+` becomes `.`.
fn ab64_encode(b: &[u8]) -> String {
    STANDARD_NO_PAD.encode(b).replace('+', ".")
}

/// `passlibctx.hash(pwd)` with a given salt: `$pbkdf2-sha256$29000$<salt ab64>$<checksum ab64>`.
pub fn hash_default(password: &str, salt: &[u8; 16]) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, PBKDF2_DEFAULT_ROUNDS, &mut out);
    format!(
        "$pbkdf2-sha256${PBKDF2_DEFAULT_ROUNDS}${}${}",
        ab64_encode(salt),
        ab64_encode(&out)
    )
}

/// A random 16-byte salt from the OS CSPRNG (`pbkdf2_sha256.default_salt_size`).
pub fn new_salt() -> karat_core::FrappeResult<[u8; 16]> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(karat_core::FrappeError::internal)?;
    Ok(salt)
}

/// `passlibctx.needs_update(hash)` (`CryptContext(schemes=["pbkdf2_sha256", "argon2"])` without a rounds policy):
/// `pbkdf2_sha256` never; `argon2` (`passlib/handlers/argon2.py:_calc_needs_update`) if the type is not `id`,
/// version < 19, `memory_cost` != 512, or checksum length != 16 (`time_cost` and `parallelism` are not checked).
pub fn needs_update(hash: &str) -> bool {
    if !hash.starts_with("$argon2") {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    if parsed.algorithm.as_str() != "argon2id" {
        return true;
    }
    // Without `v=`: version 0x10 (passlib).
    let version = parsed.version.unwrap_or(0x10);
    if version < 19 {
        return true;
    }
    if parsed.params.get_decimal("m") != Some(512) {
        return true;
    }
    parsed.hash.as_ref().map(|h| h.len()) != Some(16)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// `utils/password.py:update_password(user, pwd, doctype="User", fieldname="password", logout_all_sessions=False)`
/// (137-177; M5-D1 e, S8): `passlibctx.hash(pwd)` (pbkdf2_sha256 with 29000 rounds, on a blocking thread), upsert
/// `__Auth` (`doctype`, `name`, `fieldname`) with `encrypted = 0` through [`crate::user::update_password`], then with
/// `logout_all_sessions`: `clear_sessions(user=user, keep_current=True, force=True)` (Activity Log reason "Force Logged
/// out by the user"; deletes the sessions and commits per session like `delete_session`). Used by: the User controller
/// (`set_new_password`, the `update_password` endpoint; wave 3).
pub async fn update_password(
    ctx: &mut karat_core::Ctx,
    user: &str,
    pwd: &str,
    logout_all_sessions: bool,
) -> karat_core::FrappeResult<()> {
    let salt = new_salt()?;
    let pwd = pwd.to_owned();
    let hash = tokio::task::spawn_blocking(move || hash_default(&pwd, &salt))
        .await
        .map_err(karat_core::FrappeError::internal)?;
    crate::user::update_password(ctx, user, &hash).await?;
    if logout_all_sessions {
        crate::session::clear_sessions(ctx, user, true, true).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made with passlib in the oracle container: CryptContext(schemes=["pbkdf2_sha256","argon2"]).hash("admin").
    // passlib's argon2 backend is not installed in the oracle, so the argon2 hash below comes from the argon2 crate
    // (PHC).
    const PBKDF2_ADMIN: &str = include_str!("../tests/data/pbkdf2_admin.txt");

    #[test]
    fn pbkdf2_passlib() {
        assert_eq!(verify("admin", PBKDF2_ADMIN.trim()), Ok(true));
        assert_eq!(verify("admin2", PBKDF2_ADMIN.trim()), Ok(false));
    }

    /// Synthetic vectors from passlib 1.7.4 in the oracle container with a fixed salt (docs/m1/auth.md §2.3): `.` in
    /// the salt (ab64), UTF-8, and non-default rounds.
    #[test]
    fn pbkdf2_passlib_vectors() {
        let v = [
            (
                "admin",
                "$pbkdf2-sha256$29000$AAECAwQFBgcICQoLDA0ODw$5EJZlrUPCwAmv8JIxB7YNaW2ZjsgVO/AslumxSB26h4",
            ),
            (
                "Karat#Test1",
                "$pbkdf2-sha256$29000$.//..//..//..//..//..w$N1mA7OnMLuNjl4an5vGoDcFNYGqm2h8XH604nrzKySI",
            ),
            (
                "pässwörd",
                "$pbkdf2-sha256$1000$AAAAAAAAAAAAAAAAAAAAAA$6Uha06VCeUunY2NxfQyx91yAL72bYawHblFyIfgv6PY",
            ),
        ];
        for (pwd, hash) in v {
            assert_eq!(verify(pwd, hash), Ok(true), "{pwd}");
            assert_eq!(verify("wrong", hash), Ok(false), "{pwd}");
            assert_eq!(verify(&pwd.to_uppercase(), hash), Ok(false), "{pwd}");
        }
    }

    #[test]
    fn argon2_phc() {
        use argon2::password_hash::PasswordHasher;
        let hash = argon2::Argon2::default()
            .hash_password(b"admin")
            .unwrap()
            .to_string();
        assert_eq!(verify("admin", &hash), Ok(true));
        assert_eq!(verify("salah", &hash), Ok(false));
    }

    /// Vector of docs/m1/auth.md 2.3: passlib `pbkdf2_sha256.hash("admin", salt=bytes(range(16)))`.
    #[test]
    fn hash_default_like_passlib() {
        let salt: [u8; 16] = core::array::from_fn(|i| i as u8);
        assert_eq!(
            hash_default("admin", &salt),
            "$pbkdf2-sha256$29000$AAECAwQFBgcICQoLDA0ODw$5EJZlrUPCwAmv8JIxB7YNaW2ZjsgVO/AslumxSB26h4"
        );
        // ab64: `+` of standard base64 becomes `.` (bytes fb ef be = "++++").
        let salt2: [u8; 16] = core::array::from_fn(|i| [0xfb, 0xef, 0xbe][i % 3]);
        let h = hash_default("Karat#Test1", &salt2);
        assert!(h.starts_with("$pbkdf2-sha256$29000$.....................w$"));
        assert_eq!(verify("Karat#Test1", &h), Ok(true));
        assert!(!needs_update(&h));
    }

    #[test]
    fn needs_update_like_passlib() {
        use argon2::password_hash::PasswordHasher;
        // pbkdf2: never, whatever the number of rounds.
        assert!(!needs_update(
            "$pbkdf2-sha256$1000$AAAAAAAAAAAAAAAAAAAAAA$6Uha06VCeUunY2NxfQyx91yAL72bYawHblFyIfgv6PY"
        ));
        // argon2 defaults of the Rust crate (m=19456): needed.
        let rust_default = argon2::Argon2::default()
            .hash_password(b"admin")
            .unwrap()
            .to_string();
        assert!(needs_update(&rust_default));
        let params = |m, t, p, len| argon2::Params::new(m, t, p, Some(len)).unwrap();
        let mk = |alg, m, t, p, len| {
            argon2::Argon2::new(alg, argon2::Version::V0x13, params(m, t, p, len))
                .hash_password(b"admin")
                .unwrap()
                .to_string()
        };
        // passlib default parameters (id, m=512, t=2, p=2, 16 bytes): not needed.
        assert!(!needs_update(&mk(
            argon2::Algorithm::Argon2id,
            512,
            2,
            2,
            16
        )));
        // time_cost and parallelism are not checked.
        assert!(!needs_update(&mk(
            argon2::Algorithm::Argon2id,
            512,
            3,
            1,
            16
        )));
        assert!(needs_update(&mk(argon2::Algorithm::Argon2i, 512, 2, 2, 16)));
        assert!(needs_update(&mk(
            argon2::Algorithm::Argon2id,
            512,
            2,
            2,
            32
        )));
    }

    #[test]
    fn unknown_scheme() {
        assert_eq!(verify("x", "$1$abc"), Err(HashError::UnknownScheme));
        assert_eq!(
            verify("x", "$pbkdf2-sha256$29000$!!$??"),
            Err(HashError::Malformed)
        );
    }

    mod db {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use karat_core::{Ctx, RequestHead, SystemClock, Value};
        use std::path::PathBuf;
        use std::sync::Arc;

        /// `update_password(user, pwd)`: a new pbkdf2 hash in `__Auth` (`encrypted = 0`) that `check_password`
        /// verifies, and the old password no longer matches; the transaction is rolled back.
        #[tokio::test]
        async fn update_password_hash_and_upsert() {
            let Some(sites) = std::env::var("KARAT_TEST_SITES").ok() else {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            };
            let sites = karat_db::Sites::new(PathBuf::from(sites));
            let site = sites.get("karat.localhost").await.unwrap();
            let ss = karat_db::singles::get_detached(&site, "System Settings")
                .await
                .unwrap();
            let mut ctx = Ctx::new(
                site,
                RequestHead::for_test("POST", "/api/method/x", &[]),
                Arc::new(SystemClock),
                ss,
            );
            let user = "user_perm2@example.com";
            let pw = |p: &'static str| crate::user::Password::Text(p);
            assert!(
                crate::user::check_password(&mut ctx, user, pw("Karat#Test1"))
                    .await
                    .unwrap()
            );
            update_password(&mut ctx, user, "Kuda Liar Biru 77", false)
                .await
                .unwrap();
            let rows = karat_db::sql(
                &mut ctx.db,
                "select `password`, `encrypted` from `__Auth` where `doctype` = 'User' and `name` = ? \
                 and `fieldname` = 'password'",
                &[Value::from(user)],
            )
            .await
            .unwrap();
            assert_eq!(rows.len(), 1);
            let hash = rows[0]
                .get("password")
                .and_then(Value::as_str)
                .unwrap()
                .to_owned();
            assert!(hash.starts_with("$pbkdf2-sha256$29000$"), "{hash}");
            assert_eq!(rows[0].get("encrypted").and_then(Value::as_i64), Some(0));
            assert!(
                crate::user::check_password(&mut ctx, user, pw("Kuda Liar Biru 77"))
                    .await
                    .unwrap()
            );
            assert!(
                !crate::user::check_password(&mut ctx, user, pw("Karat#Test1"))
                    .await
                    .unwrap()
            );
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }
}
