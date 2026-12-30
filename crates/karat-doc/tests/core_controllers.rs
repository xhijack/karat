//! Tests of the core controller manifest (ADR 0004 item 3, M3-D2): `data/core_controllers.v16.63.1.json` is valid,
//! matches the pinned upstream tag, and the built-in registry only claims events that are in the manifest.
//!
//! Variant D+ (ADR 0004 section "Varian D+", docs/m3/handoff-keputusan.md K5): the keys `init`, `class_attrs`,
//! `properties`, `fingerprints` exist for all DocTypes; the fingerprints of the ported logic are pinned;
//! `no_feed_on_delete`; tripwire for `override_doctype_class`/`extend_doctype_class`.

use karat_doc::controller::{
    CORE_MANIFEST_JSON, ControllerRegistry, Event, core_hook, core_manifest, no_feed_on_delete,
    parse_core_manifest,
};
use serde_json::Value as Json;
use std::path::Path;

#[test]
fn manifest_valid_and_matches_tag() {
    let m = core_manifest().expect("manifest");
    assert_eq!(m.upstream, "v16.63.1");
    let upstream_md = include_str!("../../../UPSTREAM.md");
    assert!(
        upstream_md.contains("v16.63.1"),
        "UPSTREAM.md does not contain the manifest tag"
    );
    assert!(m.doctypes.len() > 300, "{}", m.doctypes.len());
    let with_hooks = m.doctypes.values().filter(|c| !c.hooks.is_empty()).count();
    assert!(with_hooks > 100, "{with_hooks}");
    // Parsing again is deterministic.
    assert_eq!(parse_core_manifest(CORE_MANIFEST_JSON).as_ref(), Ok(m));
}

#[test]
fn internal_doctype_hooks_match_research() {
    let m = core_manifest().expect("manifest");
    let hooks = |dt: &str| m.get(dt).map(|c| c.hooks.clone()).unwrap_or_default();
    assert_eq!(hooks("Version"), vec!["onload"]);
    assert_eq!(hooks("Deleted Document"), Vec::<String>::new());
    assert_eq!(
        hooks("Comment"),
        vec!["after_insert", "on_trash", "on_update", "validate"]
    );
    assert_eq!(hooks("Activity Log"), vec!["before_insert", "validate"]);
    // An event without a hook in the manifest is not D-4; an event with a hook is D-4 (fail-closed).
    assert!(!core_hook("Version", Event::OnUpdate).expect("core_hook"));
    assert!(core_hook("Version", Event::Onload).expect("core_hook"));
    assert!(core_hook("Comment", Event::Validate).expect("core_hook"));
    // A DocType outside the manifest is assumed to have hooks.
    assert!(core_hook("Sales Invoice", Event::Validate).expect("core_hook"));
    // A base class other than Document: all events are treated as hooked.
    let web = m
        .doctypes
        .iter()
        .find(|(_, c)| c.bases.iter().any(|b| b != "Document"))
        .map(|(n, _)| n.clone())
        .expect("a DocType with a base other than Document exists");
    assert!(core_hook(&web, Event::BeforeDiscard).expect("core_hook"));
}

#[test]
fn builtin_registry_claims_only_manifest_events() {
    let reg = ControllerRegistry::builtin();
    let m = core_manifest().expect("manifest");
    for dt in reg.internal_doctypes() {
        assert!(m.get(dt).is_some(), "{dt} is not in the manifest");
    }
    for (dt, events) in reg.ported_events() {
        if let Some(c) = m.get(dt) {
            for ev in events {
                // `has_hook`: non-empty hooks, or an `init` (`__init__`/`__setup__`), which makes all events
                // hooked (variant D+); a controller that ports `init` (File, M4-D18) may claim all events.
                assert!(
                    c.has_hook(*ev),
                    "{dt}.{} is claimed but is not in the manifest",
                    ev.as_str()
                );
            }
        }
    }
    // File (M4-D18, S10): claims all events except rename (D-4 M7).
    let file = reg
        .ported_events()
        .into_iter()
        .find(|(dt, _)| *dt == "File")
        .map(|(_, evs)| evs)
        .expect("File Ported");
    assert!(!file.contains(&Event::AfterRename) && !file.contains(&Event::BeforeRename));
    assert_eq!(file.len(), Event::ALL.len() - 2);
}

/// The controller paths in the manifest exist in the upstream checkout (when `reference/frappe` is available).
#[test]
fn manifest_paths_exist_in_reference() {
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

/// The variant D+ keys exist for every DocType (not just parser defaults), and every function recorded in
/// `hooks`/`overrides`/`whitelisted`/`module_functions`/`init` has a fingerprint of the matching kind.
#[test]
fn manifest_has_d_plus_keys_for_all_doctypes() {
    let raw: Json = serde_json::from_str(CORE_MANIFEST_JSON).expect("json");
    let generator = raw["generator"].as_str().expect("generator");
    assert!(
        generator.starts_with("oracle/scripts/gen_core_controllers.py (Python 3."),
        "the generator key must record the Python version of the generator (ast.dump format): {generator}"
    );
    let doctypes = raw["doctypes"].as_object().expect("doctypes");
    let m = core_manifest().expect("manifest");
    for (dt, e) in doctypes {
        for key in ["init", "properties"] {
            assert!(e[key].is_array(), "{dt}.{key} is not a list");
        }
        for key in ["class_attrs", "fingerprints"] {
            assert!(e[key].is_object(), "{dt}.{key} is not an object");
        }
        let c = m.get(dt).expect("parsed doctype");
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
                "{dt}: unknown fingerprint kind {key}"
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
                    "{dt}: {kind}:{name} without a fingerprint"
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

/// `Plain` promotion of S9 (M4-D18, W6): `ListViewSettings(Document)` has the body `pass`, without hooks, `init`,
/// overrides, class attributes, and whitelisted methods in the manifest (the lifecycle does not call the module
/// functions `save_listview_settings` etc.).
#[test]
fn list_view_settings_plain_without_hooks() {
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

/// `Ported` promotion of S9 (K-1, M4-D18, W8): Report claims all four hooks of the manifest, without `init`/another
/// base class; `perm_log` is true (`get_permission_log_options`), so `make_perm_log` applies to Report.
#[test]
fn report_narrow_ported_claims_manifest_hooks() {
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

/// The `Internal` DocTypes of M3 have no `__init__`/`__setup__`, so the `has_hook` extension of variant D+ does not
/// change the behaviour of M3. A DocType with a non-empty `init` is treated as having hooks on all events.
#[test]
fn internal_init_empty_and_init_means_all_events() {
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
    // Address: the hooks are only `autoname`/`validate`, but `__setup__` (`flags.linked`) makes all events hooked.
    let address = m.get("Address").expect("Address");
    assert_eq!(address.hooks, vec!["autoname", "validate"]);
    assert_eq!(address.bases, vec!["Document"]);
    for ev in Event::ALL {
        assert!(core_hook("Address", ev).expect("core_hook"), "{ev:?}");
    }
    // Version stays: only `onload`.
    assert!(!core_hook("Version", Event::OnUpdate).expect("core_hook"));
    assert!(!core_hook("Deleted Document", Event::Validate).expect("core_hook"));
}

/// `class_attrs` and `properties` match the source (`comment.py:57`, `file/file.py:78`, `user/user.py`).
#[test]
fn class_attrs_and_properties_match_source() {
    let m = core_manifest().expect("manifest");
    let comment = m.get("Comment").expect("Comment");
    assert_eq!(
        comment.class_attrs.get("no_feed_on_delete"),
        Some(&Json::from("True"))
    );
    // Annotations in an `if TYPE_CHECKING:` block are not class attributes.
    assert!(!comment.class_attrs.contains_key("comment_type"));
    assert_eq!(comment.class_attrs.len(), 1);
    let file = m.get("File").expect("File");
    assert_eq!(file.properties, vec!["is_remote_file", "unique_url"]);
    let user = m.get("User").expect("User");
    assert_eq!(user.properties, vec!["active_sessions"]);
    assert!(m.get("Version").expect("Version").class_attrs.is_empty());
}

/// `insert_feed` (`model/delete_doc.py:595-614`) is skipped when `getattr(doc, "no_feed_on_delete", False)`.
#[test]
fn no_feed_on_delete_matches_class_attribute() {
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
    // A DocType without a manifest entry (karat_fixtures, custom): a class without that attribute.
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

/// Fingerprints (`sha256(ast.dump(fn))[:16]`, the Python that generates the manifest) of upstream functions whose logic
/// Karat ports. A failure means that the body of the upstream function changed (tag bump): check the named Rust port
/// again, then update the pin.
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
    // Narrow Error Log controller (K-2, M4-D18, S9): validate is fully ported (`crates/karat-doc/src/error_log.rs`);
    // the body of `log_error` (`utils/error.py`) is not part of the controller manifest.
    (
        "Error Log",
        "hook:validate",
        "8dd770efef883599",
        "error_log.rs",
    ),
    // Narrow `Ported` Report controller (K-1, M4-D18, S9 W8; `crates/karat-doc/src/report.rs`): hooks, `clear_cache`
    // (`update_report_cache`), `set_doctype_roles`, `update_report_json`, `validate_standard_report`,
    // `validate_default_print_format`, `export_doc` (no-op for non-standard), `get_permission_log_options`, and
    // `page.py:delete_custom_role`; Permission Log (`permission_log.py`) for the `make_perm_log` of a report.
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
    // Narrow Comment controller (K6): validate is fully ported; the no-op after_insert/on_update is checked at runtime
    // (`comment_type` is not `Comment` and is not in the `key_map` of `notify_change`; `update_comment_in_doc` returns
    // early).
    (
        "Comment",
        "hook:validate",
        "19a701b26470971c",
        "narrow Comment controller (K6)",
    ),
    (
        "Comment",
        "hook:after_insert",
        "9ea0fb944fea26d7",
        "narrow Comment controller (K6)",
    ),
    (
        "Comment",
        "hook:on_update",
        "400206aaf587a218",
        "narrow Comment controller (K6)",
    ),
    (
        "Comment",
        "method:notify_change",
        "7d71729b88160ed6",
        "narrow Comment controller (K6)",
    ),
    (
        "Comment",
        "module:update_comment_in_doc",
        "a6ba7dcb37ac49ee",
        "narrow Comment controller (K6)",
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
    // M6 S17 (setup wizard).
    (
        "Global Search Settings",
        "hook:validate",
        "d255e9b95e034976",
        "global_search_settings.rs",
    ),
    // M6 S9 (FR-DESK-10).
    (
        "DocType",
        "hook:before_insert",
        "a5f064865fa1e8f8",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "hook:on_update",
        "92aa8cde4d3c7fb8",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "hook:validate",
        "8341feceb82c6323",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:add_child_table_fields",
        "3c05fdfbdcd73f26",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:add_nestedset_fields",
        "321b637213d8e4f8",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:before_reload",
        "1ea47b793cee4099",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "method:change_modified_of_parent",
        "8ceaef0d2fa4f3f7",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:check_developer_mode",
        "1b402a950efe491c",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:check_indexing_for_dashboard_links",
        "e080f415524bac0d",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:clear_cache",
        "d0e6653a6160437c",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:ensure_minimum_max_attachment_limit",
        "9e753e8af70d46d9",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:get_permission_log_options",
        "71031c88441aae37",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "method:make_amendable",
        "3efdc4bae3c8aeb5",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:make_repeatable",
        "11a0ddf691531484",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:patch_old_naming_expressions",
        "4bc761b238879f13",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:prepare_for_import",
        "0ebe9135b10e2a48",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "method:scrub_field_names",
        "6baa790aee80d2b4",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:set_default_in_list_view",
        "2088bf68f75b5ba2",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:set_default_translatable",
        "e915b575f0c55610",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:set_defaults_for_single_and_table",
        "bc515cfd7be16d94",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:setup_autoincrement_and_sequence",
        "4faca152b8e112aa",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:setup_fields_to_fetch",
        "d564be60dc4da735",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:sync_doctype_layouts",
        "633721f4eac07cda",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "method:sync_global_search",
        "7e703584e86b29bf",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:update_fields_to_fetch",
        "3b150b53bfde1954",
        "doctype/save.rs",
    ),
    (
        "DocType",
        "method:validate_child_table",
        "7c98f18382e3060b",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_decimal_lengths",
        "b87dc3d0f797d579",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_document_type",
        "3bb3e9d6969ff7e6",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_field_name_conflicts",
        "de7dcb3edcd4c97f",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_name",
        "f936067864566d47",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_nestedset",
        "b32b9a969e17fd36",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_virtual_doctype_methods",
        "7d18c2ab425db32b",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "method:validate_website",
        "d7ab575e24c4b884",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:check_email_append_to",
        "20c3a38844d6687c",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:check_fieldname_conflicts",
        "34176bae302e00b9",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:clear_linked_doctype_cache",
        "440e56967ce4cbd3",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "module:get_field",
        "705d6fdb6e9cbc6f",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:get_fields_not_allowed_in_list_view",
        "a62fb708ca9bfb4d",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:make_module_and_roles",
        "09b128fcea255b9f",
        "doctype/mod.rs",
    ),
    (
        "DocType",
        "module:validate_autoincrement_autoname",
        "364cf5a9e5320332",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_decimal_length",
        "d85993498f82eec8",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_empty_name",
        "58bd25facbbda8fe",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_fields",
        "685e7b2bbca4740c",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_fields_for_doctype",
        "1aa11e370826c318",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_links_table_fieldnames",
        "afedd2ea935cdfb9",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_permissions",
        "9b8002c511724f87",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "module:validate_series",
        "92c6a0edbf0b87a8",
        "doctype_validate.rs",
    ),
    (
        "DocType",
        "whitelisted:check_pending_migration",
        "cb83f60f3ac502c2",
        "doctype/save.rs",
    ),
    (
        "Module Def",
        "hook:validate",
        "25b741b0c0ce133e",
        "module_def.rs",
    ),
    (
        "Module Def",
        "hook:after_insert",
        "b97de9edb2107a22",
        "module_def.rs",
    ),
    (
        "Module Def",
        "hook:on_update",
        "c212dc8baf921f4f",
        "module_def.rs",
    ),
    (
        "Module Def",
        "hook:on_trash",
        "c1ce718478c5750e",
        "module_def.rs",
    ),
    (
        "Module Def",
        "method:validate_placement",
        "ba2710ea248be749",
        "module_def.rs",
    ),
    (
        "Workspace",
        "hook:before_validate",
        "fade85c3c8e7ae7e",
        "workspace.rs",
    ),
    (
        "Workspace",
        "hook:validate",
        "e994748bf0828aab",
        "workspace.rs",
    ),
    (
        "Workspace",
        "hook:after_insert",
        "d07a0551263f5bc2",
        "workspace.rs",
    ),
    (
        "Workspace",
        "hook:on_update",
        "7f4111edd5716d52",
        "workspace.rs",
    ),
    (
        "Workspace",
        "hook:on_trash",
        "36811c2b1b32a156",
        "workspace.rs",
    ),
    (
        "Workspace",
        "hook:after_delete",
        "db8e541d7291994b",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:can_export",
        "785275529f69729d",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:clear_cache",
        "d0017ff9c63cd438",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:keep_copy_for_restore",
        "a06f4d56c0289727",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:delete_desktop_icon",
        "ccdad1a6bd7ba2b0",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:drop_sidebar_rows",
        "596648aa5e1afad3",
        "workspace.rs",
    ),
    (
        "Custom Sidebar",
        "module:layers_holding",
        "ffc0851fe0e27e91",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:remove_workspace_rows",
        "88ffe564225ca996",
        "custom_sidebar.rs",
    ),
    (
        "Workspace",
        "module:disable_saving_as_public",
        "7a0f0cf8049a2f5d",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:make_module_workspace",
        "d2880a0e6f41bf2b",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:module_page",
        "523ca88296ec6ccc",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:sanitize_content",
        "c3633047abfe35bf",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:sanitize_strings",
        "52a68962a61f1525",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:welcome_blocks",
        "d8662d059b109d90",
        "workspace.rs",
    ),
    // M6 s35: editor Workspace.
    (
        "Workspace",
        "hook:before_rename",
        "31df36739323cd4c",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:get_widget_label_counts",
        "ccbc180924d3ad60",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:relabel_sidebar_rows",
        "a0562dabbfb3096b",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:resettle_sidebar_rows",
        "fa7fe1300e37f5a1",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:validate_duplicate_widget_labels",
        "5104d69453f45040",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:validate_private_page_is_yours",
        "fd7e850cd6f7f895",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:validate_shared_page_has_a_module",
        "3fc60c44d359e198",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:add_private_to_sidebar",
        "6c7d6640137c5481",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:add_to_sidebar",
        "df31468dc22fdfad",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:can_edit_workspace",
        "7ecc5909ca7d7751",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:ensure_module",
        "ea2f627022579c1c",
        "workspace.rs",
    ),
    (
        "Workspace",
        "module:is_workspace_manager",
        "54c2a741cbd4f11b",
        "workspace.rs",
    ),
    (
        "Workspace",
        "method:build_links_table_from_card",
        "8d896bcff0ba1279",
        "workspace_widgets.rs",
    ),
    (
        "Workspace",
        "module:delete_page",
        "dd6f322e856de444",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:first_module_of_app",
        "c400488426f381ea",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:get_assignable_modules",
        "f5e693df8c27f962",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:get_manageable_workspaces",
        "87bc71095aac20f2",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:get_workspace_app",
        "1d918ea6e3409e8c",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:get_workspace_settings",
        "00158b8187439437",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:last_sequence_id",
        "540bfa2dddc28c78",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:new_page",
        "d4ac9f8340e098c8",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:save_page",
        "cade7fd554fce08c",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:set_workspace_module",
        "1222490a7e8b76ec",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:update_page",
        "20d8159414914408",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:update_workspace_settings",
        "3a4e40a96e5cbbac",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:validate_assignable_module",
        "668a6b488d4e1166",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Workspace",
        "module:workspace_payload",
        "5ef1eaeac56c20bb",
        "../../karat-desk/src/nav/workspace_editor.rs",
    ),
    (
        "Custom Sidebar",
        "hook:before_validate",
        "0cc17a4f82f6e3a4",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "hook:on_trash",
        "3c33517d979875b5",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "hook:on_update",
        "6eb4a1da8c38e1c7",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "hook:validate",
        "5368a436b24867c5",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "method:drop_private_workspaces",
        "381e6c236b8a30c0",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:_save_customization",
        "91f0987218e73baa",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:add_site_sidebar_item",
        "0bc035053ee41efc",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:add_user_sidebar_item",
        "c133a2513ec7ef66",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:append_once",
        "b27ea46cbee66001",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:check_module",
        "ab76cd0728ddbe5e",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:drop_layers_saying_nothing",
        "ff9478a127982c94",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:forget_layers",
        "987811aa3f8165cd",
        "custom_sidebar.rs",
    ),
    (
        "Custom Sidebar",
        "module:relabel_workspace_rows",
        "bd1bb5d39e74e40d",
        "custom_sidebar.rs",
    ),
    (
        "Custom Workspace",
        "hook:before_validate",
        "2efa012a33decfb8",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "hook:on_trash",
        "16a74f8fe5effb4a",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "hook:on_update",
        "0ecabffec0a37e1f",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "hook:validate",
        "0065ebd57815c90b",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "method:clear_cache",
        "42739bb5cfae98f7",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:_get_or_new",
        "a3e08862cff5cc8d",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:_prune_widgets",
        "660bf796866489d7",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:reset_workspace_customization",
        "cae0dc487a54f56b",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:upsert_content_customization",
        "297daec4af0199e0",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:upsert_property_customization",
        "cca01cd881f5a3f7",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:upsert_settings_customization",
        "78ad0f9591c0bdf4",
        "custom_workspace.rs",
    ),
    (
        "Custom Workspace",
        "module:_append_widgets",
        "7c4c2ae6884ad629",
        "workspace_widgets.rs",
    ),
    (
        "Custom Workspace",
        "module:apply_customization",
        "48af102e3d1f8b22",
        "../../karat-desk/src/nav/workspaces.rs",
    ),
    (
        "Custom Workspace",
        "module:effective_roles",
        "8549c7007ed37a42",
        "../../karat-desk/src/nav/workspaces.rs",
    ),
    (
        "Sidebar Item",
        "init:__setup__",
        "1f4d017679860fd1",
        "custom_sidebar.rs",
    ),
    (
        "Sidebar Item",
        "module:set_item_columns",
        "932e742f41b54994",
        "custom_sidebar.rs",
    ),
    (
        "Sidebar Item",
        "module:set_item_type",
        "67b8db76af0a57fe",
        "custom_sidebar.rs",
    ),
    (
        "Sidebar Item",
        "module:set_legacy_columns",
        "9364e9f6e35a64ba",
        "custom_sidebar.rs",
    ),
    (
        "Sidebar Item",
        "module:as_item_type_columns",
        "e90f20a16dbc92ea",
        "sidebar_keys.rs",
    ),
    (
        "Sidebar Item",
        "module:as_payload_row",
        "9a018471de702d73",
        "sidebar_keys.rs",
    ),
    (
        "Sidebar Item",
        "module:item_type_columns",
        "06f4c17d84bab314",
        "sidebar_keys.rs",
    ),
    (
        "Sidebar Item",
        "module:payload_columns",
        "c824621f90a7c7c0",
        "sidebar_keys.rs",
    ),
    // M6 S14: print controllers.
    (
        "Letter Head",
        "hook:before_insert",
        "a7e9812b3340be35",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "hook:on_trash",
        "03420237492e526c",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "hook:on_update",
        "5798a12cfbbd1b1c",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "hook:validate",
        "64a6b0e9260f653e",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "method:set_as_default",
        "f7caefdc87a6d440",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "method:set_image",
        "747e37f9341ef151",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "method:set_image_as_html",
        "7d7a7a3398817b4f",
        "letter_head.rs",
    ),
    (
        "Letter Head",
        "method:validate_disabled_and_default",
        "7e0035d3ee4bc1ce",
        "letter_head.rs",
    ),
    (
        "Print Settings",
        "hook:on_update",
        "e45b76db65f13710",
        "print_settings.rs",
    ),
    (
        "Print Settings",
        "hook:onload",
        "bf998e4b531d5c94",
        "print_settings.rs",
    ),
    (
        "Print Settings",
        "hook:validate",
        "52ab941fc1b2cf20",
        "print_settings.rs",
    ),
    (
        "Print Style",
        "hook:on_update",
        "3036f615b169102e",
        "print_style.rs",
    ),
    (
        "Print Style",
        "hook:validate",
        "729dc98e9edc830e",
        "print_style.rs",
    ),
    (
        "Print Style",
        "method:export_doc",
        "69252e39c1ba2a34",
        "print_style.rs",
    ),
    (
        "Print Format",
        "hook:before_save",
        "2ae5e5119250f25f",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "hook:on_trash",
        "5020b16d81780c64",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "hook:on_update",
        "ac0a086d4366e6fc",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "hook:onload",
        "c5080d6ccfabb805",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "hook:validate",
        "ebbf74b42d1bdf2d",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:export_doc",
        "59047d12569ea8eb",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:extract_images",
        "1b20ceefc43e7ae5",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_colors",
        "4353de7fd6a63653",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_no_classic_layout",
        "207c05e80531ac31",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_plutoprint_renderer",
        "7cdad3f125922b1a",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_weasyprint_choice",
        "a79e5c35deb3c568",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_weasyprint_layout",
        "d7080bcb7710e19b",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "method:validate_typst_renderer",
        "df21190f2d0135a4",
        "karat-desk/src/print/print_format.rs",
    ),
    (
        "Print Format",
        "module:make_default",
        "35a951fc354f61dd",
        "karat-desk/src/print/print_format.rs",
    ),
    // K-M6-115 (S32).
    ("Event", "hook:before_save", "3627318da5aa3f5b", "event.rs"),
    ("Event", "hook:on_trash", "582503b9f5cec190", "event.rs"),
    ("Event", "hook:on_update", "42a6d0f809646ac9", "event.rs"),
    ("Event", "hook:validate", "0681e2b8ef1661d1", "event.rs"),
    (
        "Event",
        "method:create_communication",
        "025a0e4f07253505",
        "event.rs",
    ),
    (
        "Event",
        "method:remove_event_from_user_settings",
        "de739b2aa4d6fc86",
        "event.rs",
    ),
    (
        "Event",
        "method:set_participants_email",
        "fa9032b55445abdb",
        "event.rs",
    ),
    (
        "Event",
        "method:sync_communication",
        "ce38561872773f96",
        "event.rs",
    ),
    (
        "Event",
        "method:update_communication",
        "e7712408ce0a3772",
        "event.rs",
    ),
    (
        "Event",
        "module:delete_communication",
        "4f5f82b1be7ceec4",
        "event.rs",
    ),
    ("Event", "module:get_events", "36080c9efc287573", "event.rs"),
    (
        "Event",
        "module:update_attending_status",
        "7814dfe9250deae1",
        "event.rs",
    ),
    (
        "Communication",
        "hook:after_insert",
        "27664b4625abebe7",
        "communication.rs",
    ),
    (
        "Communication",
        "hook:before_save",
        "7278e31af0f16a52",
        "communication.rs",
    ),
    (
        "Communication",
        "hook:on_trash",
        "3e16772136f62ff9",
        "communication.rs",
    ),
    (
        "Communication",
        "hook:on_update",
        "e5e97c563bbe40d5",
        "communication.rs",
    ),
    (
        "Communication",
        "hook:validate",
        "1a98a5448a017866",
        "communication.rs",
    ),
    (
        "Communication",
        "method:add_link",
        "57f50fa2a7f0d583",
        "communication.rs",
    ),
    (
        "Communication",
        "method:deduplicate_timeline_links",
        "e535a7f36393ad87",
        "communication.rs",
    ),
    (
        "Communication",
        "method:notify_change",
        "a78e036908a5f293",
        "communication.rs",
    ),
    (
        "Communication",
        "method:set_signature_in_email_content",
        "640377614a3f0cc8",
        "communication.rs",
    ),
    (
        "Communication",
        "method:set_standard_user_sender",
        "5af87ed2d9f8e472",
        "communication.rs",
    ),
    (
        "Communication",
        "method:set_status",
        "5622833513eb06ef",
        "communication.rs",
    ),
    (
        "Communication",
        "method:set_timeline_links",
        "6430c3b888a053fe",
        "communication.rs",
    ),
    (
        "Communication",
        "method:_get_emails_list",
        "70ac3c089988e312",
        "karat-email/src/composer.rs",
    ),
    (
        "Communication",
        "method:mark_email_as_spam",
        "f321b3628f58298c",
        "communication.rs",
    ),
    (
        "Communication",
        "method:parse_email_for_timeline_links",
        "c61b35528516b6a7",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "method:set_sender_full_name",
        "07fd1a2dfda90827",
        "communication.rs",
    ),
    (
        "Communication",
        "method:validate_reference",
        "c475de548181ff9d",
        "communication/parent.rs",
    ),
    (
        "Communication",
        "module:add_contact_links_to_communication",
        "fd80ce9db4023e9e",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "module:get_contacts",
        "d5899edfcf506d47",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "module:get_email_without_link",
        "511298e566e3b8b0",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "module:get_emails",
        "47806adc1f41798e",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "module:parse_email",
        "765bb6aae78ab0b9",
        "communication/timeline.rs",
    ),
    (
        "Communication",
        "module:set_avg_response_time",
        "d9062845057db67b",
        "communication/parent.rs",
    ),
    (
        "Communication",
        "module:update_first_response_time",
        "8536a786061fbdf0",
        "communication/parent.rs",
    ),
    (
        "Communication",
        "module:update_parent_document_on_communication",
        "ae7a5b8998ade2d5",
        "communication/parent.rs",
    ),
    (
        "Email Template",
        "method:get_formatted_email",
        "f12bbc572d08a1ec",
        "karat-email/src/queue_controller.rs",
    ),
    (
        "Email Template",
        "method:inject_email_account",
        "8e697d1516e0aa20",
        "karat-email/src/queue_controller.rs",
    ),
    (
        "Email Template",
        "module:get_email_template",
        "c202a0f19e4d57c4",
        "karat-email/src/contacts.rs",
    ),
    (
        "Email Template",
        "module:get_email_templates",
        "bf69ef85225335f7",
        "karat-email/src/contacts.rs",
    ),
    ("Note", "hook:validate", "821982466f6f7eb0", "note.rs"),
    ("Note", "method:clear_cache", "c47f3391a6d05ca1", "note.rs"),
    ("Note", "method:mark_seen_by", "1d8f567abea6ab41", "note.rs"),
    ("Note", "module:mark_as_seen", "b3490ad40c69cb11", "note.rs"),
    ("Note", "module:reset_notes", "925a3ff9d24adba5", "note.rs"),
    (
        "Reminder",
        "hook:validate",
        "8aa9967722353134",
        "reminder.rs",
    ),
    (
        "Reminder",
        "method:send_reminder",
        "9b04fb372e66927b",
        "reminder.rs",
    ),
    (
        "Reminder",
        "module:create_new_reminder",
        "2bd231751c015d6d",
        "reminder.rs",
    ),
    (
        "Reminder",
        "module:send_reminders",
        "21ce65c92c914904",
        "reminder.rs",
    ),
];

#[test]
fn ported_logic_fingerprints_are_pinned() {
    let m = core_manifest().expect("manifest");
    let mut diffs = Vec::new();
    for (dt, key, want, port) in PINNED {
        let got = m
            .get(dt)
            .and_then(|c| c.fingerprints.get(*key))
            .map(String::as_str);
        if got != Some(*want) {
            diffs.push(format!(
                "{dt} {key}: manifest {got:?}, pin {want}; the upstream function body changed, check {port} again"
            ));
        }
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
}

/// Tripwire of variant D+ item 3: Karat has not ported `override_doctype_class` (`model/document.py:127-153`
/// `import_controller`, `:139`) or `extend_doctype_class` (`:219` `_get_extended_class`). An app that uses them
/// replaces the controller class, so the registry status and the manifest no longer apply.
#[test]
fn tripwire_override_and_extend_doctype_class() {
    for app in karat_sdk::hooks::KNOWN_APPS {
        let hooks = karat_sdk::hooks::raw_app_hooks(app).expect("known app");
        for (name, _) in &hooks {
            assert!(
                *name != "override_doctype_class" && *name != "extend_doctype_class",
                "app {app} uses hook {name}: first port model/document.py:127-153 (import_controller, \
                 override_doctype_class :139) and :219 (extend_doctype_class) before this app is added \
                 (ADR 0004 variant D+ point 3)"
            );
        }
    }
}
