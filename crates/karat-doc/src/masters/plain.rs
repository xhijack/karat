//! DocTypes whose class is only `pass` (v16.63.1): no hooks, no `__init__`, no overrides, and no Permission Log.

use crate::controller::ControllerRegistry;

/// The `.py` file of each of these DocTypes has been read; there is no other behaviour in `hooks.py`, except the
/// Dashboard Settings permission, which is in `karat_perm::hooks::desk`.
pub const DOCTYPES: &[&str] = &[
    "Calendar View",
    "Color",
    "Dashboard Settings",
    "Email Rule",
    "Onboarding Step",
    "Print Heading",
    "Session Default Settings",
    "Slack Webhook URL",
    "Success Action",
];

pub fn register(reg: &mut ControllerRegistry) {
    for doctype in DOCTYPES {
        reg.plain(doctype);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use crate::controller::{CoreController, Status, core_manifest};
    use karat_core::DocMeta;

    /// DocTypes without server behaviour in the manifest that are not registered, with the reason.
    const NOT_REGISTERED: &[(&str, &str)] = &[
        ("Automation Run", "automation engine"),
        ("Automation Settings", "automation engine"),
        ("Automation Trigger Queue", "automation engine"),
        ("Bulk Update", "a core method writes free SQL"),
        ("Data Export", "no exporter yet"),
        ("Data Import Log", "Data Import"),
        (
            "Desktop Layout",
            "needs the Workspace and Desktop Icon editors",
        ),
        ("Discussion Topic", "website module"),
        ("Domain", "used by Domain Settings only"),
        (
            "Email Flag Queue",
            "registered by `karat_email::queue_controller`",
        ),
        ("Flow Knowledge Chunk", "Flow"),
        ("Geolocation Settings", "calls an external service"),
        ("Google Settings", "calls an external service"),
        ("Milestone", "created by the engine"),
        ("Network Printer Settings", "raw printing"),
        ("OAuth Authorization Code", "OAuth"),
        ("OAuth Provider Settings", "OAuth"),
        ("OAuth Settings", "OAuth"),
        ("Permission Log", "log, no create permission"),
        ("SMS Log", "SMS"),
        ("SMS Settings", "SMS"),
        ("Scheduler Event", "created by the engine"),
        ("Sidebar Item Group", "editor sidebar"),
        ("System Console", "runs Python"),
        ("Token Cache", "OAuth"),
        ("Unhandled Email", "incoming email"),
        ("Web Page View", "website module"),
        ("Webhook Request Log", "log, no create permission"),
        ("Website Sidebar", "website module"),
    ];

    fn is_bare(c: &CoreController) -> bool {
        c.class_found
            && c.hooks.is_empty()
            && c.init.is_empty()
            && c.overrides.is_empty()
            && !c.perm_log
            && c.bases.iter().all(|b| b == "Document")
    }

    fn is_refused(reg: &ControllerRegistry, name: &str) -> bool {
        matches!(reg.status(&DocMeta::new(name)), Status::Unported)
    }

    /// This list is compared with the manifest: every member is an empty class, and every empty DocType that is still
    /// rejected has its reason recorded.
    #[test]
    fn plain_list_matches_manifest() {
        let manifest = core_manifest().expect("manifest");
        for doctype in DOCTYPES {
            let c = manifest.get(doctype).expect(doctype);
            assert!(is_bare(c), "{doctype} has server behavior");
            assert!(c.properties.is_empty(), "{doctype} has properties");
        }
        let reg = ControllerRegistry::builtin();
        let refused: Vec<&str> = manifest
            .doctypes
            .iter()
            .filter(|(name, c)| is_bare(c) && !c.istable && is_refused(&reg, name))
            .map(|(name, _)| name.as_str())
            .filter(|name| !NOT_REGISTERED.iter().any(|(n, _)| n == name))
            .collect();
        assert!(refused.is_empty(), "not decided yet: {refused:?}");
        for (name, _) in NOT_REGISTERED {
            let c = manifest.get(name).expect(name);
            assert!(is_bare(c), "{name}: no longer an empty class");
            assert!(!DOCTYPES.contains(name), "{name} is already registered");
            assert!(
                is_refused(&reg, name),
                "{name} is already registered elsewhere"
            );
        }
    }
}
