//! Master and settings DocTypes (M6 S36, FR-DESK-9): contacts, naming, roles, and small settings. Those that need
//! Jinja, an XML parser, or Desk search are in `karat_desk::masters`.

pub mod address;
pub mod custom_role;
pub mod dbapi;
pub mod email_group;
pub mod linked_contacts;
pub mod log_settings;
pub mod naming_settings;
pub mod notification_type;
pub mod page_report_roles;
pub mod plain;
pub mod profiles;
pub mod settings;

use crate::controller::ControllerRegistry;

/// Register the controllers of this module in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    plain::register(reg);
    address::register(reg);
    naming_settings::register(reg);
    profiles::register(reg);
    custom_role::register(reg);
    page_report_roles::register(reg);
    settings::register(reg);
    log_settings::register(reg);
    notification_type::register(reg);
    email_group::register(reg);
}

/// Register the whitelisted methods and jobs of this module.
pub fn register_http(reg: &mut karat_http::Registry) {
    log_settings::register_http(reg);
    notification_type::register_http(reg);
    email_group::register_http(reg);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use crate::controller::core_manifest;
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    /// Combined fingerprint of all functions in the `.py` file of every DocType ported by this module,
    /// `karat_desk::masters`, and `karat_perm::hooks::queues`. A change = upstream changed at a tag bump: read the file
    /// again, then replace the value.
    const PINNED: &[(&str, &str)] = &[
        ("Activity Log", "9c9970ca25c88f84"),
        ("Address", "7f39e2bb599c081b"),
        ("Address Template", "0cf8e5c6e23de82a"),
        ("Attachment Queue", "0775ecc4cfb9cef6"),
        ("Client Script", "7aa42fbd062096f8"),
        ("Contact", "bf35e5006fed3555"),
        ("Country", "c194d5f5da41cad2"),
        ("Currency", "bf873ffbd2d2e39f"),
        ("Custom Icon", "7e6ff7ab1d9696a4"),
        ("Custom Role", "7065e76eb9078ea0"),
        ("Document Naming Settings", "e284c6cc4e094814"),
        ("Domain Settings", "9138cc63f096eb61"),
        ("Email Group", "3ce882719a10014b"),
        ("Email Group Member", "c8e17895edc651ed"),
        ("Language", "8d9f036a93493ca7"),
        ("Log Settings", "1fec3786fc3f1a52"),
        ("Module Profile", "a922c8a76b517c03"),
        ("Notification Type", "b3ea1f7183d5d701"),
        ("Prepared Report", "568bea3053e67ea2"),
        ("Role Permission for Page and Report", "b9e9205c12a0ea73"),
        ("Role Profile", "f7fe51a3ec888d7b"),
        ("Translation", "1cdf25dbc0a28f00"),
        ("UTM Campaign", "78e8e7a613727646"),
        ("UTM Medium", "78e8e7a613727646"),
        ("UTM Source", "78e8e7a613727646"),
    ];

    #[test]
    fn upstream_has_not_changed() {
        let manifest = core_manifest().expect("manifest");
        let mut changed = Vec::new();
        for (doctype, pin) in PINNED {
            let mut text = String::new();
            for (key, value) in &manifest.get(doctype).expect(doctype).fingerprints {
                let _ = writeln!(text, "{key}={value}");
            }
            let digest = Sha256::digest(text.as_bytes());
            let mut hex = String::new();
            for byte in digest.iter().take(8) {
                let _ = write!(hex, "{byte:02x}");
            }
            if hex != *pin {
                changed.push(format!("{doctype}: {hex}"));
            }
        }
        assert!(changed.is_empty(), "check the port again: {changed:?}");
    }
}
