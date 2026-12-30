//! Controller traits, hook registry, app manifests
//!
//! Third-party Rust apps (M6-D16): data per process in [`app`], reports in [`report`]. The trait `App`, `AppRegistrar`,
//! and `run_apps` are in `karat-cli`; app authors use the `karat` facade (`crates/karat-sdk/karat`).
//!
//! Composition point (docs/m1/decisions.md, the contract between stages): `karat-cli` calls [`register`]. The hook
//! manifests (D-12, [`hooks`]) register `override_whitelisted_methods` per app through `Registry`. Rust permission
//! hooks (`has_permission`, `permission_query_conditions`; FR-PERM-6) are registered in [`perm_hooks`]. `karat-http`
//! must not depend on this crate (cycle).

pub mod app;
pub mod error_log;
pub mod hooks;
pub mod perm_hooks;
pub mod report;

/// Register the hooks that the HTTP layer reads: `override_whitelisted_methods` of every app with a manifest
/// ([`hooks::KNOWN_APPS`] and the Rust apps [`app::apps`]). The override is chosen per site by the installed apps
/// (`karat_http::Registry::site_override`), like `frappe/__init__.py:override_whitelisted_method`.
pub fn register(reg: &mut karat_http::Registry) {
    let apps = hooks::KNOWN_APPS
        .into_iter()
        .chain(app::apps().iter().map(|a| a.name));
    for app in apps {
        // Manifest of one app; a Rust app was already validated at start (`karat_cli::app::compose`).
        let hooks = match hooks::get_hooks(&[app]) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!(error = %e, app, "hooks manifest cannot be read");
                continue;
            }
        };
        let Some(overrides) = hooks.dict("override_whitelisted_methods") else {
            continue;
        };
        for (from, targets) in overrides {
            let last = targets.as_array().and_then(|t| t.last());
            if let Some(to) = last.and_then(|t| t.as_str()) {
                reg.app_override(app, from, to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn registered_overrides() {
        let mut reg = karat_http::Registry::new();
        super::register(&mut reg);
        let cmd = "frappe.core.doctype.file.file.unzip_file";
        let installed = ["frappe".to_owned()];
        assert_eq!(
            reg.site_override(cmd, &installed),
            "frappe.core.api.file.unzip_file"
        );
        assert_eq!(reg.site_override(cmd, &[]), cmd);
        assert_eq!(reg.resolve_override(cmd), "frappe.core.api.file.unzip_file");
        assert_eq!(reg.resolve_override("frappe.ping"), "frappe.ping");
    }
}
