//! Uji manifest controller inti (ADR 0004 butir 3, M3-D2): `data/core_controllers.v16.63.1.json` valid, sesuai tag
//! upstream yang dipatok, dan registri bawaan hanya mengklaim event yang ada di manifest.
//!
//! Varian D+ (ADR 0004 bagian "Varian D+", docs/m3/handoff-keputusan.md K5): kunci `init`, `class_attrs`,
//! `properties`, `fingerprints` ada untuk semua DocType; sidik jari logika yang di-port di-pin; `no_feed_on_delete`;
//! tripwire `override_doctype_class`/`extend_doctype_class`.

use karat_doc::controller::{
    CORE_MANIFEST_JSON, ControllerRegistry, Event, core_hook, core_manifest, no_feed_on_delete,
    parse_core_manifest,
};
use serde_json::Value as Json;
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
                // `has_hook`: hook tidak kosong, atau `init` (`__init__`/`__setup__`) yang menjadikan semua event
                // ber-hook (varian D+); controller yang mem-port `init` (File, M4-D18) boleh mengklaim semua event.
                assert!(
                    c.has_hook(*ev),
                    "{dt}.{} diklaim tetapi tidak ada di manifest",
                    ev.as_str()
                );
            }
        }
    }
    // File (M4-D18, S10): mengklaim semua event kecuali rename (D-4 M7).
    let file = reg
        .ported_events()
        .into_iter()
        .find(|(dt, _)| *dt == "File")
        .map(|(_, evs)| evs)
        .expect("File Ported");
    assert!(!file.contains(&Event::AfterRename) && !file.contains(&Event::BeforeRename));
    assert_eq!(file.len(), Event::ALL.len() - 2);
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

/// Kunci varian D+ ada untuk setiap DocType (tidak hanya default parser), dan setiap fungsi yang tercatat di
/// `hooks`/`overrides`/`whitelisted`/`module_functions`/`init` punya sidik jari berjenis sesuai.
#[test]
fn manifest_memuat_kunci_d_plus_untuk_semua_doctype() {
    let raw: Json = serde_json::from_str(CORE_MANIFEST_JSON).expect("json");
    let generator = raw["generator"].as_str().expect("generator");
    assert!(
        generator.starts_with("oracle/scripts/gen_core_controllers.py (Python 3."),
        "kunci generator wajib mencatat versi Python pembangkit (format ast.dump): {generator}"
    );
    let doctypes = raw["doctypes"].as_object().expect("doctypes");
    let m = core_manifest().expect("manifest");
    for (dt, e) in doctypes {
        for key in ["init", "properties"] {
            assert!(e[key].is_array(), "{dt}.{key} bukan list");
        }
        for key in ["class_attrs", "fingerprints"] {
            assert!(e[key].is_object(), "{dt}.{key} bukan objek");
        }
        let c = m.get(dt).expect("doctype ter-parse");
        for (key, fp) in &c.fingerprints {
            assert!(
                fp.len() == 16 && fp.bytes().all(|b| b.is_ascii_hexdigit()),
                "{dt} {key}: {fp}"
            );
            let kind = key.split_once(':').map(|(k, _)| k);
            assert!(
                matches!(
                    kind,
                    Some("hook" | "override" | "whitelisted" | "init" | "method" | "module")
                ),
                "{dt}: jenis sidik jari tidak dikenal {key}"
            );
        }
        let lists = [
            ("hook", &c.hooks),
            ("override", &c.overrides),
            ("whitelisted", &c.whitelisted),
            ("module", &c.module_functions),
            ("init", &c.init),
        ];
        for (kind, names) in lists {
            for name in names {
                assert!(
                    c.fingerprints.contains_key(&format!("{kind}:{name}")),
                    "{dt}: {kind}:{name} tanpa sidik jari"
                );
            }
        }
        for name in &c.init {
            assert!(
                name == "__init__" || name == "__setup__",
                "{dt}: init {name}"
            );
        }
    }
}

/// Promosi `Plain` S9 (M4-D18, W6): `ListViewSettings(Document)` berbadan `pass`, tanpa hook, `init`, override,
/// atribut kelas, dan method whitelisted di manifest (fungsi modul `save_listview_settings` dkk. tidak dipanggil
/// lifecycle).
#[test]
fn list_view_settings_plain_tanpa_hook() {
    let m = core_manifest().expect("manifest");
    let c = m.get("List View Settings").expect("List View Settings");
    assert!(c.hooks.is_empty(), "{:?}", c.hooks);
    assert!(c.init.is_empty(), "{:?}", c.init);
    assert!(c.overrides.is_empty(), "{:?}", c.overrides);
    assert!(c.whitelisted.is_empty(), "{:?}", c.whitelisted);
    assert!(c.class_attrs.is_empty());
    assert_eq!(c.bases, vec!["Document"]);
    assert!(!c.perm_log);
}

/// Promosi `Ported` S9 (K-1, M4-D18, W8): Report mengklaim keempat hook manifest, tanpa `init`/kelas dasar lain;
/// `perm_log` benar (`get_permission_log_options`), jadi `make_perm_log` berlaku untuk Report.
#[test]
fn report_ported_sempit_mengklaim_hook_manifest() {
    let m = core_manifest().expect("manifest");
    let c = m.get("Report").expect("Report");
    assert_eq!(
        c.hooks,
        vec!["before_insert", "on_trash", "on_update", "validate"]
    );
    assert!(c.init.is_empty() && c.overrides.is_empty());
    assert_eq!(c.bases, vec!["Document"]);
    assert!(c.perm_log);
    let reg = ControllerRegistry::builtin();
    let mut events: Vec<&str> = reg
        .ported_events()
        .into_iter()
        .find(|(dt, _)| *dt == "Report")
        .map(|(_, evs)| evs.iter().map(|e| e.as_str()).collect())
        .expect("Report Ported");
    events.sort_unstable();
    assert_eq!(
        events,
        c.hooks.iter().map(String::as_str).collect::<Vec<_>>()
    );
}

/// DocType `Internal` M3 tidak punya `__init__`/`__setup__`, jadi perluasan `has_hook` varian D+ tidak mengubah
/// perilaku M3. DocType dengan `init` tidak kosong dianggap punya hook di semua event.
#[test]
fn init_internal_kosong_dan_init_berarti_semua_event() {
    let m = core_manifest().expect("manifest");
    for dt in ["Version", "Comment", "Activity Log", "Deleted Document"] {
        let c = m.get(dt).expect(dt);
        assert!(c.init.is_empty(), "{dt}: {:?}", c.init);
    }
    let with_init: Vec<&str> = {
        let mut v: Vec<&str> = m
            .doctypes
            .iter()
            .filter(|(_, c)| !c.init.is_empty())
            .map(|(n, _)| n.as_str())
            .collect();
        v.sort_unstable();
        v
    };
    assert_eq!(
        with_init,
        vec![
            "Address",
            "File",
            "Personal Data Deletion Request",
            "Sidebar Item",
            "User",
        ]
    );
    let user = m.get("User").expect("User");
    assert_eq!(user.init, vec!["__setup__"]);
    // Address: hook hanya `autoname`/`validate`, tetapi `__setup__` (`flags.linked`) membuat semua event ber-hook.
    let address = m.get("Address").expect("Address");
    assert_eq!(address.hooks, vec!["autoname", "validate"]);
    assert_eq!(address.bases, vec!["Document"]);
    for ev in Event::ALL {
        assert!(core_hook("Address", ev).expect("core_hook"), "{ev:?}");
    }
    // Version tetap: hanya `onload`.
    assert!(!core_hook("Version", Event::OnUpdate).expect("core_hook"));
    assert!(!core_hook("Deleted Document", Event::Validate).expect("core_hook"));
}

/// `class_attrs` dan `properties` sesuai source (`comment.py:57`, `file/file.py:78`, `user/user.py`).
#[test]
fn class_attrs_dan_properties_sesuai_source() {
    let m = core_manifest().expect("manifest");
    let comment = m.get("Comment").expect("Comment");
    assert_eq!(
        comment.class_attrs.get("no_feed_on_delete"),
        Some(&Json::from("True"))
    );
    // Anotasi di blok `if TYPE_CHECKING:` bukan atribut kelas.
    assert!(!comment.class_attrs.contains_key("comment_type"));
    assert_eq!(comment.class_attrs.len(), 1);
    let file = m.get("File").expect("File");
    assert_eq!(file.properties, vec!["is_remote_file", "unique_url"]);
    let user = m.get("User").expect("User");
    assert_eq!(user.properties, vec!["active_sessions"]);
    assert!(m.get("Version").expect("Version").class_attrs.is_empty());
}

/// `insert_feed` (`model/delete_doc.py:595-614`) dilewati bila `getattr(doc, "no_feed_on_delete", False)`.
#[test]
fn no_feed_on_delete_sesuai_atribut_kelas() {
    // deleted_document.py:29, data_import_log.py:26, comment.py:57.
    for dt in ["Deleted Document", "Data Import Log", "Comment"] {
        assert!(no_feed_on_delete(dt).expect("manifest"), "{dt}");
    }
    // file.py:78, docshare.py:32, communication.py:101.
    for dt in ["File", "DocShare", "Communication"] {
        assert!(no_feed_on_delete(dt).expect("manifest"), "{dt}");
    }
    for dt in ["Version", "Activity Log", "ToDo", "User", "Note"] {
        assert!(!no_feed_on_delete(dt).expect("manifest"), "{dt}");
    }
    // DocType tanpa entri manifest (karat_fixtures, kustom): kelas tanpa atribut itu.
    for dt in ["KT Simple", "KT Submittable", "DocType Tidak Ada"] {
        assert!(!no_feed_on_delete(dt).expect("manifest"), "{dt}");
    }
    let m = core_manifest().expect("manifest");
    let mut all: Vec<&str> = m
        .doctypes
        .iter()
        .filter(|(_, c)| c.no_feed_on_delete())
        .map(|(n, _)| n.as_str())
        .collect();
    all.sort_unstable();
    assert_eq!(
        all,
        vec![
            "Comment",
            "Communication",
            "Data Import Log",
            "Deleted Document",
            "DocShare",
            "File",
        ]
    );
}

/// Sidik jari (`sha256(ast.dump(fn))[:16]`, Python pembangkit manifest) fungsi upstream yang logikanya di-port Karat.
/// Gagal berarti badan fungsi upstream berubah (naik tag): periksa ulang port Rust yang disebut, lalu perbarui pin.
const PINNED: &[(&str, &str, &str, &str)] = &[
    // crates/karat-doc/src/activity_log.rs (before_insert, validate -> set_status/set_ip_address).
    (
        "Activity Log",
        "hook:before_insert",
        "972cb58abd599bd7",
        "activity_log.rs",
    ),
    (
        "Activity Log",
        "hook:validate",
        "ecb31efbf83be1f2",
        "activity_log.rs",
    ),
    (
        "Activity Log",
        "method:set_status",
        "30ab0134f8e46c8a",
        "activity_log.rs",
    ),
    (
        "Activity Log",
        "method:set_ip_address",
        "90e599771825d438",
        "activity_log.rs",
    ),
    (
        "Activity Log",
        "module:add_authentication_log",
        "792f0cfa10ac89ff",
        "activity_log.rs",
    ),
    // Controller Error Log sempit (K-2, M4-D18, S9): validate di-port penuh (`crates/karat-doc/src/error_log.rs`);
    // badan `log_error` (`utils/error.py`) bukan bagian manifest controller.
    (
        "Error Log",
        "hook:validate",
        "8dd770efef883599",
        "error_log.rs",
    ),
    // Controller Report sempit `Ported` (K-1, M4-D18, S9 W8; `crates/karat-doc/src/report.rs`): hook, `clear_cache`
    // (`update_report_cache`), `set_doctype_roles`, `update_report_json`, `validate_standard_report`,
    // `validate_default_print_format`, `export_doc` (no-op non-standar), `get_permission_log_options`, dan
    // `page.py:delete_custom_role`; Permission Log (`permission_log.py`) untuk `make_perm_log` report.
    (
        "Report",
        "hook:before_insert",
        "a0213eafaad0a9c6",
        "report.rs",
    ),
    ("Report", "hook:on_trash", "ef2c7f0edba4b3f2", "report.rs"),
    ("Report", "hook:on_update", "3036f615b169102e", "report.rs"),
    ("Report", "hook:validate", "2fc6950bb694833a", "report.rs"),
    (
        "Report",
        "method:clear_cache",
        "eb497ad992c5675c",
        "report.rs",
    ),
    (
        "Report",
        "method:update_report_cache",
        "1e83820f6bf219da",
        "report.rs",
    ),
    (
        "Report",
        "method:update_report_json",
        "1fceeb31c625f5b2",
        "report.rs",
    ),
    (
        "Report",
        "method:validate_standard_report",
        "1eb8d3ce516dff21",
        "report.rs",
    ),
    (
        "Report",
        "method:validate_default_print_format",
        "1fd3d3a9101a32f3",
        "report.rs",
    ),
    (
        "Report",
        "method:export_doc",
        "5351df3111309a0d",
        "report.rs",
    ),
    (
        "Report",
        "method:get_permission_log_options",
        "cb2ac3969351a6d6",
        "report.rs",
    ),
    (
        "Report",
        "whitelisted:set_doctype_roles",
        "ffdda1405f6632fa",
        "report.rs",
    ),
    (
        "Page",
        "module:delete_custom_role",
        "e1e9fe1ba9451626",
        "report.rs (on_trash)",
    ),
    (
        "Permission Log",
        "module:make_perm_log",
        "425057db57ce72fc",
        "report.rs",
    ),
    (
        "Permission Log",
        "module:insert_perm_log",
        "b35855141834d1d0",
        "report.rs",
    ),
    (
        "Permission Log",
        "module:get_changes",
        "34b3880605fd7703",
        "report.rs",
    ),
    (
        "Permission Log",
        "module:get_changes_diff",
        "b69b1a4085856d5a",
        "report.rs",
    ),
    (
        "Permission Log",
        "module:get_filtered_changes",
        "222dda3606c7af8e",
        "report.rs",
    ),
    // Controller Comment sempit (K6): validate di-port penuh; after_insert/on_update no-op dicek saat runtime
    // (`comment_type` bukan `Comment` dan tidak di `key_map` `notify_change`; `update_comment_in_doc` keluar dini).
    (
        "Comment",
        "hook:validate",
        "19a701b26470971c",
        "controller Comment sempit (K6)",
    ),
    (
        "Comment",
        "hook:after_insert",
        "9ea0fb944fea26d7",
        "controller Comment sempit (K6)",
    ),
    (
        "Comment",
        "hook:on_update",
        "400206aaf587a218",
        "controller Comment sempit (K6)",
    ),
    (
        "Comment",
        "method:notify_change",
        "7d71729b88160ed6",
        "controller Comment sempit (K6)",
    ),
    (
        "Comment",
        "module:update_comment_in_doc",
        "a6ba7dcb37ac49ee",
        "controller Comment sempit (K6)",
    ),
    // crates/karat-doc/src/file/ (controller File `Ported`, M4-D18, S10).
    ("File", "hook:after_insert", "5cf3c4ac26481b05", "file/"),
    ("File", "hook:autoname", "6e0bfb6cbc982de4", "file/"),
    ("File", "hook:before_insert", "296f618a26b4bb2e", "file/"),
    ("File", "hook:before_validate", "3cc5b37cd2cbee85", "file/"),
    ("File", "hook:on_trash", "9722081e2a5a66f9", "file/"),
    ("File", "hook:validate", "2cc0b4bd3351e32f", "file/"),
    ("File", "init:__init__", "8304ff977565aa51", "file/"),
    (
        "File",
        "method:_delete_file_on_disk",
        "07c6e549d83048af",
        "file/",
    ),
    (
        "File",
        "method:add_comment_in_reference_doc",
        "c57335a8d2de4b5d",
        "file/",
    ),
    (
        "File",
        "method:create_attachment_record",
        "bc5a7605e53abb58",
        "file/",
    ),
    ("File", "method:get_content", "82eab319a5429d79", "file/"),
    ("File", "method:get_full_path", "e9749262ad86251c", "file/"),
    (
        "File",
        "method:handle_is_private_changed",
        "4380232c410bcb9a",
        "file/",
    ),
    ("File", "method:on_rollback", "33549f7e9a310109", "file/"),
    ("File", "method:save_file", "d5218b79f9e23591", "file/"),
    (
        "File",
        "method:save_file_on_filesystem",
        "63f4d0bbfd0ccabd",
        "file/",
    ),
    // crates/karat-doc/src/version.rs (`save_version` -> update_version_info/for_insert/set_diff/get_diff).
    (
        "Version",
        "method:update_version_info",
        "8fcff8353c9273e1",
        "version.rs",
    ),
    (
        "Version",
        "method:for_insert",
        "73c4e20c3f260a4f",
        "version.rs",
    ),
    (
        "Version",
        "method:set_diff",
        "604a4a5bbced0d29",
        "version.rs",
    ),
    (
        "Version",
        "method:set_impersonator",
        "1e732f080ae12a5e",
        "version.rs",
    ),
    (
        "Version",
        "module:get_diff",
        "74136f4e19cb74c6",
        "version.rs",
    ),
];

#[test]
fn sidik_jari_logika_yang_di_port_dipin() {
    let m = core_manifest().expect("manifest");
    let mut diffs = Vec::new();
    for (dt, key, want, port) in PINNED {
        let got = m
            .get(dt)
            .and_then(|c| c.fingerprints.get(*key))
            .map(String::as_str);
        if got != Some(*want) {
            diffs.push(format!(
                "{dt} {key}: manifest {got:?}, pin {want}; badan fungsi upstream berubah, periksa ulang {port}"
            ));
        }
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
}

/// Tripwire varian D+ butir 3: Karat belum mem-port `override_doctype_class` (`model/document.py:127-153`
/// `import_controller`, `:139`) maupun `extend_doctype_class` (`:219` `_get_extended_class`). App yang memakainya
/// mengganti kelas controller sehingga status registri dan manifest tidak lagi berlaku.
#[test]
fn tripwire_override_dan_extend_doctype_class() {
    for app in karat_sdk::hooks::KNOWN_APPS {
        let hooks = karat_sdk::hooks::raw_app_hooks(app).expect("app dikenal");
        for (name, _) in &hooks {
            assert!(
                *name != "override_doctype_class" && *name != "extend_doctype_class",
                "app {app} memakai hook {name}: port dulu model/document.py:127-153 (import_controller, \
                 override_doctype_class :139) dan :219 (extend_doctype_class) sebelum app ini ditambahkan \
                 (ADR 0004 varian D+ butir 3)"
            );
        }
    }
}
