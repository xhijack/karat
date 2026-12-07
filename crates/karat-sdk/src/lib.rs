//! Trait controller, registry hook, manifest app
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`].
//! Manifest hooks (D-12) mendaftarkan `override_whitelisted_methods` lewat `Registry`. `karat-http` tidak boleh bergantung pada crate ini (siklus).

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(_reg: &mut karat_http::Registry) {}
