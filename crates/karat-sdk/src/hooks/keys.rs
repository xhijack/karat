//! Known `hooks.py` keys (sdk.md 7.2 items 3-5, J26). Upstream ignores a misspelled key; Karat refuses to
//! start, so that a hook of a Rust app that would never run is found at composition instead of silently disappearing.
//!
//! The list comes from the readers of `frappe.get_hooks(<key>)` upstream and from the template
//! `utils/boilerplate.py:hooks_template`. A key ported by a later stage only has to move out of
//! [`HookKind::Unsupported`] here.

/// How Karat treats one hook key of a Rust app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookKind {
    /// Data that Karat reads as it is, or metadata without a runtime effect.
    Data,
    /// Path to a [`crate::app::Callable::Install`].
    Install,
    /// Path to a [`crate::app::Callable::Boot`].
    Boot,
    /// Path to a [`crate::app::Callable::Login`].
    Login,
    /// `{DocType: path}` to a [`crate::app::Callable::HasPermission`].
    HasPermission,
    /// `{DocType: path}` to a [`crate::app::Callable::QueryCondition`].
    QueryCondition,
    /// `{DocType: {event: path}}` to a `doc_events` handler.
    DocEvents,
    /// `{frequency: [path]}` and `cron: {expression: [path]}` to jobs.
    SchedulerEvents,
    /// `{method: method}`; the target must be a registered method.
    OverrideMethods,
    /// `[{..., has_permission: path}]` to a [`crate::app::Callable::AppPermission`].
    AppsScreen,
    /// `required_apps`: every entry ([`required_app_name`]) is `frappe` or another Rust app in the same binary (sdk.md
    /// J12).
    RequiredApps,
    /// Known to Frappe, but Karat does not (or will not) run it for Rust apps.
    Unsupported(&'static str),
}

const PYTHON_CLASS: &str =
    "the controller of a Rust app is registered through controller(), ADR 0004";
const NOT_PORTED: &str = "not ported yet";
const BUILD_TIME: &str = "only for Python bench tools";

/// `(key, kind)`, sorted by key.
const KEYS: &[(&str, HookKind)] = &[
    ("add_to_apps_screen", HookKind::AppsScreen),
    (
        "additional_timeline_content",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("after_app_build", HookKind::Unsupported(BUILD_TIME)),
    ("after_app_install", HookKind::Unsupported(NOT_PORTED)),
    ("after_app_uninstall", HookKind::Unsupported(NOT_PORTED)),
    ("after_build", HookKind::Unsupported(BUILD_TIME)),
    ("after_install", HookKind::Install),
    ("after_job", HookKind::Unsupported(NOT_PORTED)),
    ("after_migrate", HookKind::Install),
    ("after_request", HookKind::Unsupported(NOT_PORTED)),
    ("after_sync", HookKind::Install),
    ("after_uninstall", HookKind::Install),
    ("app_color", HookKind::Data),
    ("app_description", HookKind::Data),
    ("app_email", HookKind::Data),
    ("app_home", HookKind::Data),
    ("app_icon", HookKind::Data),
    ("app_include_css", HookKind::Data),
    ("app_include_icons", HookKind::Data),
    ("app_include_js", HookKind::Data),
    ("app_license", HookKind::Data),
    ("app_logo_url", HookKind::Data),
    ("app_name", HookKind::Data),
    ("app_publisher", HookKind::Data),
    ("app_title", HookKind::Data),
    ("app_version", HookKind::Data),
    ("auth_hooks", HookKind::Unsupported(NOT_PORTED)),
    ("auto_cancel_exempted_doctypes", HookKind::Data),
    ("automation_actions", HookKind::Unsupported(NOT_PORTED)),
    ("automation_events", HookKind::Unsupported(NOT_PORTED)),
    (
        "automation_relationship_ignore",
        HookKind::Unsupported(NOT_PORTED),
    ),
    (
        "automation_relationships",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("awesomebar_search", HookKind::Unsupported(NOT_PORTED)),
    ("base_template", HookKind::Unsupported(NOT_PORTED)),
    ("base_template_map", HookKind::Unsupported(NOT_PORTED)),
    ("before_app_install", HookKind::Unsupported(NOT_PORTED)),
    ("before_app_uninstall", HookKind::Unsupported(NOT_PORTED)),
    ("before_install", HookKind::Install),
    ("before_job", HookKind::Unsupported(NOT_PORTED)),
    ("before_login", HookKind::Login),
    ("before_migrate", HookKind::Install),
    ("before_request", HookKind::Unsupported(NOT_PORTED)),
    ("before_tests", HookKind::Unsupported(BUILD_TIME)),
    ("before_uninstall", HookKind::Install),
    ("before_write_file", HookKind::Unsupported(NOT_PORTED)),
    ("boot_session", HookKind::Boot),
    ("brand_html", HookKind::Data),
    ("calendars", HookKind::Data),
    ("clear_cache", HookKind::Unsupported(NOT_PORTED)),
    ("code_only_modules", HookKind::Data),
    ("comment_rate_limit", HookKind::Unsupported(NOT_PORTED)),
    ("data_import_providers", HookKind::Unsupported(NOT_PORTED)),
    (
        "default_log_clearing_doctypes",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("default_mail_footer", HookKind::Unsupported(NOT_PORTED)),
    (
        "delete_file_data_content",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("develop_version", HookKind::Data),
    ("doc_events", HookKind::DocEvents),
    ("doctype_calendar_js", HookKind::Data),
    ("doctype_js", HookKind::Data),
    ("doctype_kanban_js", HookKind::Data),
    ("doctype_list_js", HookKind::Data),
    ("doctype_tree_js", HookKind::Data),
    ("domains", HookKind::Unsupported(NOT_PORTED)),
    ("email_append_to", HookKind::Data),
    ("email_css", HookKind::Unsupported(NOT_PORTED)),
    ("export_python_type_annotations", HookKind::Data),
    ("expose_discovery_source", HookKind::Unsupported(NOT_PORTED)),
    ("extend_bootinfo", HookKind::Boot),
    ("extend_doctype_class", HookKind::Unsupported(PYTHON_CLASS)),
    ("filters_config", HookKind::Unsupported(NOT_PORTED)),
    ("fixture_auto_order", HookKind::Data),
    ("fixtures", HookKind::Data),
    ("flow_agents", HookKind::Unsupported(NOT_PORTED)),
    ("flow_tools", HookKind::Unsupported(NOT_PORTED)),
    ("flow_triggers", HookKind::Unsupported(NOT_PORTED)),
    (
        "get_print_format_template",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("get_sender_details", HookKind::Unsupported(NOT_PORTED)),
    ("get_site_info", HookKind::Unsupported(NOT_PORTED)),
    (
        "get_web_pages_with_dynamic_routes",
        HookKind::Unsupported(NOT_PORTED),
    ),
    (
        "get_website_user_home_page",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("global_search_doctypes", HookKind::Unsupported(NOT_PORTED)),
    ("has_comment_permission", HookKind::Unsupported(NOT_PORTED)),
    ("has_permission", HookKind::HasPermission),
    ("has_website_permission", HookKind::Unsupported(NOT_PORTED)),
    ("home_page", HookKind::Data),
    ("ignore_links_on_delete", HookKind::Data),
    ("ignore_translatable_strings_from", HookKind::Data),
    ("importable_doctypes", HookKind::Unsupported(NOT_PORTED)),
    ("jinja", HookKind::Unsupported(NOT_PORTED)),
    ("look_for_sidebar_json", HookKind::Unsupported(NOT_PORTED)),
    ("make_email_body_message", HookKind::Unsupported(NOT_PORTED)),
    ("naming_series_variables", HookKind::Unsupported(NOT_PORTED)),
    ("never_skip_patches", HookKind::Data),
    ("notification_config", HookKind::Unsupported(NOT_PORTED)),
    ("notification_self_notify_types", HookKind::Data),
    ("notification_skip_email_types", HookKind::Data),
    ("on_login", HookKind::Login),
    ("on_logout", HookKind::Login),
    ("on_print_pdf", HookKind::Unsupported(NOT_PORTED)),
    ("on_session_creation", HookKind::Login),
    ("on_social_login", HookKind::Unsupported(NOT_PORTED)),
    ("otp_methods", HookKind::Unsupported(NOT_PORTED)),
    (
        "override_doctype_class",
        HookKind::Unsupported(PYTHON_CLASS),
    ),
    (
        "override_doctype_dashboards",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("override_email_send", HookKind::Unsupported(NOT_PORTED)),
    ("override_whitelisted_methods", HookKind::OverrideMethods),
    ("page_js", HookKind::Data),
    ("page_renderer", HookKind::Unsupported(NOT_PORTED)),
    ("pdf_body_html", HookKind::Unsupported(NOT_PORTED)),
    ("pdf_footer_html", HookKind::Unsupported(NOT_PORTED)),
    ("pdf_generator", HookKind::Unsupported(NOT_PORTED)),
    ("pdf_header_html", HookKind::Unsupported(NOT_PORTED)),
    ("permission_query_conditions", HookKind::QueryCondition),
    ("persistent_cache_keys", HookKind::Unsupported(NOT_PORTED)),
    ("portal_menu_items", HookKind::Unsupported(NOT_PORTED)),
    ("require_type_annotated_api_methods", HookKind::Data),
    ("required_apps", HookKind::RequiredApps),
    ("role_home_page", HookKind::Data),
    ("scheduler_events", HookKind::SchedulerEvents),
    ("send_sms", HookKind::Unsupported(NOT_PORTED)),
    ("send_token_via_sms", HookKind::Unsupported(NOT_PORTED)),
    (
        "setup_wizard_auto_complete",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("setup_wizard_complete", HookKind::Unsupported(NOT_PORTED)),
    ("setup_wizard_exception", HookKind::Unsupported(NOT_PORTED)),
    ("setup_wizard_requires", HookKind::Unsupported(NOT_PORTED)),
    ("setup_wizard_stages", HookKind::Unsupported(NOT_PORTED)),
    ("setup_wizard_success", HookKind::Unsupported(NOT_PORTED)),
    ("setup_wizard_url", HookKind::Unsupported(NOT_PORTED)),
    ("signup_form_template", HookKind::Unsupported(NOT_PORTED)),
    ("sounds", HookKind::Data),
    ("sqlite_search", HookKind::Unsupported(NOT_PORTED)),
    ("standard_help_items", HookKind::Unsupported(NOT_PORTED)),
    ("standard_navbar_items", HookKind::Unsupported(NOT_PORTED)),
    (
        "standard_portal_menu_items",
        HookKind::Unsupported(NOT_PORTED),
    ),
    ("standard_queries", HookKind::Unsupported(NOT_PORTED)),
    ("studio_app_boot", HookKind::Unsupported(NOT_PORTED)),
    ("template_apps", HookKind::Unsupported(NOT_PORTED)),
    ("treeviews", HookKind::Data),
    ("update_website_context", HookKind::Unsupported(NOT_PORTED)),
    ("user_data_fields", HookKind::Unsupported(NOT_PORTED)),
    ("user_invitation", HookKind::Unsupported(NOT_PORTED)),
    ("web_include_css", HookKind::Data),
    ("web_include_icons", HookKind::Data),
    ("web_include_js", HookKind::Data),
    ("webform_include_css", HookKind::Unsupported(NOT_PORTED)),
    ("webform_include_js", HookKind::Unsupported(NOT_PORTED)),
    ("webform_list_context", HookKind::Unsupported(NOT_PORTED)),
    ("website_clear_cache", HookKind::Unsupported(NOT_PORTED)),
    ("website_context", HookKind::Unsupported(NOT_PORTED)),
    ("website_generators", HookKind::Unsupported(NOT_PORTED)),
    ("website_path_resolver", HookKind::Unsupported(NOT_PORTED)),
    ("website_redirects", HookKind::Data),
    ("website_route_rules", HookKind::Data),
    ("website_theme_scss", HookKind::Unsupported(NOT_PORTED)),
    ("website_user_home_page", HookKind::Data),
    ("welcome_email", HookKind::Unsupported(NOT_PORTED)),
    ("workflow_methods", HookKind::Unsupported(NOT_PORTED)),
    ("write_file", HookKind::Unsupported(NOT_PORTED)),
    ("write_file_keys", HookKind::Unsupported(NOT_PORTED)),
];

/// Kind of the hook key `key`; `None` = unknown to Frappe v16.63.1.
pub fn hook_kind(key: &str) -> Option<HookKind> {
    KEYS.binary_search_by(|(k, _)| (*k).cmp(key))
        .ok()
        .and_then(|i| KEYS.get(i))
        .map(|(_, kind)| *kind)
}

/// `frappe/installer.py:parse_required_app_name`: the app name from one `required_apps` entry (`erpnext`,
/// `frappe/erpnext`, a git URL, each may have an `@branch`). `install_app` uses `parse_app_name`, which asks GitHub for
/// names outside the bench; for the forms recognised locally both give the same result.
pub fn required_app_name(requirement: &str) -> &str {
    let name = requirement.trim_end_matches('/');
    let name = name.split('#').next().unwrap_or_default();
    let name = name.rsplit('/').next().unwrap_or_default();
    let name = name.rsplit(':').next().unwrap_or_default();
    let name = name.split('@').next().unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(name)
}

/// List-shaped `scheduler_events` frequencies: `event_type.replace("_", " ").title()` must be one of the options of
/// `Scheduled Job Type.frequency` (`scheduled_job_type.py:insert_event_jobs`).
pub const FREQUENCIES: [&str; 13] = [
    "all",
    "hourly",
    "hourly_long",
    "hourly_maintenance",
    "daily",
    "daily_long",
    "daily_maintenance",
    "weekly",
    "weekly_long",
    "monthly",
    "monthly_long",
    "yearly",
    "annual",
];

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn table_sorted_and_unique() {
        for w in KEYS.windows(2) {
            assert!(w[0].0 < w[1].0, "{} then {}", w[0].0, w[1].0);
        }
    }

    /// All keys of the existing manifests (frappe and karat_fixtures) are known.
    #[test]
    fn manifest_keys_are_known() {
        for app in super::super::KNOWN_APPS {
            for (key, _) in super::super::raw_app_hooks(app).unwrap() {
                assert!(hook_kind(key).is_some(), "{app}: {key}");
            }
        }
        assert_eq!(hook_kind("doc_event"), None);
        assert_eq!(hook_kind("extend_bootinfo"), Some(HookKind::Boot));
    }

    /// Results of `frappe.installer.parse_required_app_name` for the forms named in its docstring.
    #[test]
    fn app_names_in_required_apps() {
        for (entry, name) in [
            ("erpnext", "erpnext"),
            ("frappe/erpnext", "erpnext"),
            ("frappe/erpnext@version-16", "erpnext"),
            ("erpnext@develop", "erpnext"),
            ("https://github.com/frappe/erpnext", "erpnext"),
            ("https://github.com/frappe/erpnext.git/", "erpnext"),
            ("https://github.com/frappe/erpnext.git@v16", "erpnext"),
            ("https://github.com/frappe/erpnext#readme", "erpnext"),
            ("git@github.com:frappe/erpnext.git", "erpnext"),
            ("ssh://git@host:2222/tim/uji_app.git", "uji_app"),
            ("", ""),
        ] {
            assert_eq!(required_app_name(entry), name, "{entry}");
        }
    }

    /// Options of `Scheduled Job Type.frequency` in the pinned DocType JSON, without `Cron`.
    #[test]
    fn frequencies_match_doctype_options() {
        let raw = karat_upstream::frappe_app()
            .read("core/doctype/scheduled_job_type/scheduled_job_type.json")
            .unwrap();
        let dt: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let options = dt["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["fieldname"] == "frequency")
            .and_then(|f| f["options"].as_str())
            .unwrap()
            .to_owned();
        let mut expected: Vec<String> = options
            .lines()
            .filter(|o| *o != "Cron")
            .map(|o| o.to_lowercase().replace(' ', "_"))
            .collect();
        let mut got = FREQUENCIES.map(str::to_owned).to_vec();
        expected.sort();
        got.sort();
        assert_eq!(got, expected);
    }
}
