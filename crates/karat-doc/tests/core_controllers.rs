//! Uji manifest controller inti (ADR 0004 butir 3, M3-D2): `data/core_controllers.v16.63.1.json` valid, sesuai tag
//! upstream yang dipatok, dan registri bawaan hanya mengklaim event yang ada di manifest.

use karat_doc::controller::{
    CORE_MANIFEST_JSON, ControllerRegistry, Event, core_hook, core_manifest, parse_core_manifest,
};
use std::path::Path;

#[test]
fn manifest_valid_dan_sesuai_tag() {
    let m = core_manifest().expect("manifest");
    assert_eq!(m.upstream, "v16.63.1");
    let upstream_md = include_str!("../../../UPSTREAM.md");
    assert!(
        upstream_md.contains("v16.63.1"),
        "UPSTREAM.md tidak memuat tag manifest"
    );
    assert!(m.doctypes.len() > 300, "{}", m.doctypes.len());
    let with_hooks = m.doctypes.values().filter(|c| !c.hooks.is_empty()).count();
    assert!(with_hooks > 100, "{with_hooks}");
    // Parse ulang deterministik.
    assert_eq!(parse_core_manifest(CORE_MANIFEST_JSON).as_ref(), Ok(m));
}

#[test]
fn hook_doctype_internal_sesuai_riset() {
    let m = core_manifest().expect("manifest");
    let hooks = |dt: &str| m.get(dt).map(|c| c.hooks.clone()).unwrap_or_default();
    assert_eq!(hooks("Version"), vec!["onload"]);
    assert_eq!(hooks("Deleted Document"), Vec::<String>::new());
    assert_eq!(
        hooks("Comment"),
        vec!["after_insert", "on_trash", "on_update", "validate"]
    );
    assert_eq!(hooks("Activity Log"), vec!["before_insert", "validate"]);
    // Event tanpa hook di manifest tidak D-4; event ber-hook D-4 (fail-closed).
    assert!(!core_hook("Version", Event::OnUpdate).expect("core_hook"));
    assert!(core_hook("Version", Event::Onload).expect("core_hook"));
    assert!(core_hook("Comment", Event::Validate).expect("core_hook"));
    // DocType di luar manifest dianggap punya hook.
    assert!(core_hook("Sales Invoice", Event::Validate).expect("core_hook"));
    // Kelas dasar selain Document: semua event dianggap ber-hook.
    let web = m
        .doctypes
        .iter()
        .find(|(_, c)| c.bases.iter().any(|b| b != "Document"))
        .map(|(n, _)| n.clone())
        .expect("ada DocType berbasis selain Document");
    assert!(core_hook(&web, Event::BeforeDiscard).expect("core_hook"));
}

#[test]
fn registri_bawaan_hanya_mengklaim_event_manifest() {
    let reg = ControllerRegistry::builtin();
    let m = core_manifest().expect("manifest");
    for dt in reg.internal_doctypes() {
        assert!(m.get(dt).is_some(), "{dt} tidak ada di manifest");
    }
    for (dt, events) in reg.ported_events() {
        if let Some(c) = m.get(dt) {
            for ev in events {
                assert!(
                    c.hooks.iter().any(|h| h == ev.as_str()),
                    "{dt}.{} diklaim tetapi tidak ada di manifest",
                    ev.as_str()
                );
            }
        }
    }
}

/// Path controller di manifest ada di checkout upstream (bila `reference/frappe` tersedia).
#[test]
fn path_manifest_ada_di_reference() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/frappe");
    if !root.exists() {
        return;
    }
    let m = core_manifest().expect("manifest");
    for (dt, c) in &m.doctypes {
        let json = root.join(c.path.replace(".py", ".json"));
        assert!(json.exists(), "{dt}: {}", json.display());
        if c.class_found {
            assert!(root.join(&c.path).exists(), "{dt}: {}", c.path);
        }
    }
}
