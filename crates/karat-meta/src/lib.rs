//! Memuat dan meng-cache meta efektif, invalidasi lintas proses
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`].
//! Daftarkan `getdoctype`, `get_list_settings`, `user_settings.save` di sini.

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(_reg: &mut karat_http::Registry) {}
