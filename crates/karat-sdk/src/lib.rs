//! Trait controller, registry hook, manifest app
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`].
//! Manifest hooks (D-12, [`hooks`]) mendaftarkan `override_whitelisted_methods` lewat `Registry`. Hook permission
//! Rust (`has_permission`, `permission_query_conditions`; FR-PERM-6) didaftarkan di [`perm_hooks`]. `karat-http`
//! tidak boleh bergantung pada crate ini (siklus).

pub mod hooks;
pub mod perm_hooks;

/// Daftarkan hook yang dibaca lapisan HTTP: `override_whitelisted_methods` (`frappe/__init__.py:
/// override_whitelisted_method`: `get_hooks("override_whitelisted_methods", {}).get(cmd, [cmd])[-1]`).
///
/// Registry berlaku untuk seluruh proses, jadi override diambil dari gabungan semua app yang punya manifest
/// ([`hooks::KNOWN_APPS`], urutan installed_apps oracle). Kedua app itu terpasang di semua site M1.
pub fn register(reg: &mut karat_http::Registry) {
    let hooks = match hooks::get_hooks(&hooks::KNOWN_APPS) {
        Ok(h) => h,
        Err(e) => {
            // Data statis; gagal di sini berarti manifest rusak dan uji hooks_oracle juga gagal.
            tracing::error!(error = %e, "manifest hooks tidak bisa digabung");
            return;
        }
    };
    if let Some(overrides) = hooks.dict("override_whitelisted_methods") {
        for (from, targets) in overrides {
            if let Some(to) = targets
                .as_array()
                .and_then(|t| t.last())
                .and_then(|t| t.as_str())
            {
                reg.override_whitelisted_method(from, to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn override_terdaftar() {
        let mut reg = karat_http::Registry::new();
        super::register(&mut reg);
        assert_eq!(
            reg.resolve_override("frappe.core.doctype.file.file.unzip_file"),
            "frappe.core.api.file.unzip_file"
        );
        assert_eq!(reg.resolve_override("frappe.ping"), "frappe.ping");
    }
}
