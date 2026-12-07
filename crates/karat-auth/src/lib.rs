//! Login, session, API key, CSRF, hash password
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`].
//! Pasang `SessionLayer` (login, sesi, CSRF, cookie) dan method `login`/`logout` di sini (tahap S2).

pub mod password;

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(_reg: &mut karat_http::Registry) {}
