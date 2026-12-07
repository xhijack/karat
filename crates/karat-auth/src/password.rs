//! Verifikasi hash password dari tabel `__Auth` (FR-AUTH-5, D13).
//!
//! Oracle memakai `passlib.context.CryptContext(schemes=["pbkdf2_sha256", "argon2"])`
//! (`frappe/utils/password.py`). Format `pbkdf2_sha256` passlib BUKAN PHC standar:
//! `$pbkdf2-sha256$<rounds>$<salt>$<checksum>` dengan base64 varian "ab64" passlib
//! (alfabet base64 standar, `+` diganti `.`, tanpa padding). Checksum = PBKDF2-HMAC-SHA256 32 byte.
//! Hash `argon2` passlib berformat PHC standar, diverifikasi dengan crate `argon2` (DEV-7: oracle tidak punya
//! backend argon2 dan menjawab 500).

use argon2::password_hash::PasswordVerifier;
use argon2::password_hash::phc::PasswordHash;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum HashError {
    #[error("format hash tidak dikenal")]
    UnknownScheme,
    #[error("hash pbkdf2_sha256 rusak")]
    Malformed,
}

/// Decode "ab64" passlib (`passlib.utils.binary.ab64_decode`).
fn ab64_decode(s: &str) -> Result<Vec<u8>, HashError> {
    STANDARD_NO_PAD
        .decode(s.replace('.', "+"))
        .map_err(|_| HashError::Malformed)
}

/// `True` bila `password` cocok dengan `hash`. Perbandingan checksum berwaktu konstan.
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

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Dibuat dengan passlib di container oracle: CryptContext(schemes=["pbkdf2_sha256","argon2"]).hash("admin").
    // Backend argon2 passlib tidak terpasang di oracle, jadi hash argon2 di bawah dibuat crate argon2 (PHC).
    const PBKDF2_ADMIN: &str = include_str!("../tests/data/pbkdf2_admin.txt");

    #[test]
    fn pbkdf2_passlib() {
        assert_eq!(verify("admin", PBKDF2_ADMIN.trim()), Ok(true));
        assert_eq!(verify("admin2", PBKDF2_ADMIN.trim()), Ok(false));
    }

    /// Vektor sintetis dari passlib 1.7.4 di container oracle dengan salt tetap (docs/m1/auth.md §2.3): `.` di
    /// salt (ab64), UTF-8, dan rounds bukan default.
    #[test]
    fn pbkdf2_vektor_passlib() {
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

    #[test]
    fn skema_asing() {
        assert_eq!(verify("x", "$1$abc"), Err(HashError::UnknownScheme));
        assert_eq!(
            verify("x", "$pbkdf2-sha256$29000$!!$??"),
            Err(HashError::Malformed)
        );
    }
}
