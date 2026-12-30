//! Hooks manifest of the app `frappe` (D-12): a manual port of `frappe/hooks.py` at tag v16.63.1.
//!
//! One entry per name returned by `inspect.getmembers(frappe.hooks)` (except modules, functions, classes, and
//! names that start with `_`), with the raw values of `hooks.py` (scalars stay scalars, lists stay lists).
//! `app_version` = `frappe.__version__`. The branch `os.getenv("FRAPPE_SENTRY_DSN")` (which adds
//! `frappe.utils.sentry.set_sentry_context` to `before_request`/`before_job`) does not apply: Karat does not
//! run Sentry, the same as the oracle without that env. Tested against the oracle dump in
//! `tests/hooks_oracle.rs`. Copyright Frappe Technologies Pvt. Ltd., MIT license (THIRD_PARTY_NOTICES.md).

use serde_json::{Value as Json, json};

pub(super) fn hooks() -> Vec<(&'static str, Json)> {
    vec![
        (
            "add_to_apps_screen",
            json!([
                {
                    "name": "frappe",
                    "logo": "/assets/frappe/images/frappe-framework-logo.svg",
                    "title": "Framework",
                    "route": "/desk/build",
                    "has_permission": "frappe.permissions.check_app_permission",
                    "sequence_id": 1000,
                },
            ]),
        ),
        (
            "after_app_build",
            json!([
                "frappe.bundler.build_page_islands",
                "frappe.studio.build.after_app_build",
            ]),
        ),
        (
            "after_app_install",
            json!([
                "frappe.utils.install.create_desktop_icons_for_app",
                "frappe.studio.sync.after_app_install",
                "frappe.flow.assistant.sync_assistant_skills",
                "frappe.flow.lib.agent.sync_agents",
                "frappe.flow.lib.agent.sync_tools",
                "frappe.flow.lib.trigger.sync_triggers",
            ]),
        ),
        (
            "after_app_uninstall",
            json!([
                "frappe.utils.install.delete_desktop_icons_for_app",
                "frappe.flow.assistant.sync_assistant_skills",
                "frappe.flow.lib.trigger.sync_triggers",
            ]),
        ),
        (
            "after_install",
            json!([
                "frappe.utils.install.after_install",
                "frappe.flow.permissions.ensure_flow_role",
                "frappe.flow.assistant.sync_builtin_assistant",
                "frappe.flow.daemon.lifecycle.after_install",
            ]),
        ),
        (
            "after_job",
            json!([
                "frappe.recorder.dump",
                "frappe.monitor.stop",
                "frappe.utils.file_lock.release_document_locks",
            ]),
        ),
        (
            "after_migrate",
            json!([
                "frappe.website.doctype.website_theme.website_theme.after_migrate",
                "frappe.search.sqlite_search.build_index_in_background",
                "frappe.desk.doctype.notification_type.notification_type.install_notification_types",
                "frappe.automation.doctype.automation_trigger_queue.automation_trigger_queue.ensure_dedup_indexes",
                "frappe.studio.sync.after_migrate",
                "frappe.flow.permissions.ensure_flow_role",
                "frappe.flow.assistant.sync_builtin_assistant",
                "frappe.flow.lib.agent.sync_agents",
                "frappe.flow.lib.agent.sync_tools",
                "frappe.flow.lib.trigger.sync_triggers",
                "frappe.flow.daemon.lifecycle.after_migrate",
            ]),
        ),
        (
            "after_request",
            json!(["frappe.monitor.stop", "frappe.flow.launcher.add_to_page",]),
        ),
        (
            "app_description",
            json!("Full stack web framework with Python, Javascript, MariaDB, Redis, Node"),
        ),
        ("app_email", json!("developers@frappe.io")),
        ("app_home", json!("/desk/build")),
        (
            "app_include_css",
            json!(["desk.bundle.css", "report.bundle.css",]),
        ),
        (
            "app_include_icons",
            json!([
                "/assets/frappe/icons/lucide/icons.svg",
                "/assets/frappe/icons/timeless/icons.svg",
                "/assets/frappe/icons/espresso/icons.svg",
                "/assets/frappe/icons/desktop_icons/alphabets.svg",
                "/assets/frappe/icons/module-icons.svg",
            ]),
        ),
        (
            "app_include_js",
            json!([
                "libs.bundle.js",
                "billing.bundle.js",
                "desk.bundle.js",
                "list.bundle.js",
                "form.bundle.js",
                "controls.bundle.js",
                "report.bundle.js",
                "telemetry.bundle.js",
            ]),
        ),
        ("app_license", json!("MIT")),
        (
            "app_logo_url",
            json!("/assets/frappe/images/frappe-framework-logo.svg"),
        ),
        ("app_name", json!("frappe")),
        ("app_publisher", json!("Frappe Technologies")),
        ("app_title", json!("Frappe Framework")),
        ("app_version", json!("16.63.1")),
        ("base_template", json!("templates/base.html")),
        (
            "before_app_uninstall",
            json!("frappe.studio.sync.before_app_uninstall"),
        ),
        (
            "before_install",
            json!("frappe.utils.install.before_install"),
        ),
        (
            "before_job",
            json!(["frappe.recorder.record", "frappe.monitor.start",]),
        ),
        (
            "before_migrate",
            json!(["frappe.core.doctype.patch_log.patch_log.before_migrate",]),
        ),
        (
            "before_request",
            json!([
                "frappe.recorder.record",
                "frappe.monitor.start",
                "frappe.rate_limiter.apply",
                "frappe.integrations.oauth2.set_cors_for_privileged_requests",
            ]),
        ),
        ("before_tests", json!("frappe.utils.install.before_tests")),
        ("calendars", json!(["Event",])),
        (
            "code_only_modules",
            json!({
                "Core": [
                    "System",
                    "Build",
                    "Data",
                    "Users",
                    "Email",
                ],
                "Custom": [
                    "Build",
                ],
                "Desk": [
                    "Build",
                ],
            }),
        ),
        (
            "default_log_clearing_doctypes",
            json!({
                "Error Log": 14,
                "Email Queue": 30,
                "Scheduled Job Log": 7,
                "Submission Queue": 7,
                "Automation Run": 30,
                "Prepared Report": 14,
                "Webhook Request Log": 30,
                "Unhandled Email": 30,
                "Reminder": 30,
                "Integration Request": 90,
                "Activity Log": 90,
                "Route History": 90,
                "OAuth Bearer Token": 30,
                "API Request Log": 90,
                "Email Queue Recipient": 30,
                "DuckDB Sync": 45,
                "Flow Session": 90,
                "Attachment Queue": 30,
            }),
        ),
        ("develop_version", json!("15.x.x-develop")),
        (
            "doc_events",
            json!({
                "*": {
                    "after_insert": "frappe.flow.triggers.dispatch",
                    "on_update": [
                        "frappe.desk.notifications.clear_doctype_notifications",
                        "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
                        "frappe.core.doctype.file.utils.attach_files_to_document",
                        "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
                        "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
                        "frappe.core.doctype.user_type.user_type.apply_permissions_for_non_standard_user_type",
                        "frappe.core.doctype.permission_log.permission_log.make_perm_log",
                        "frappe.search.sqlite_search.update_doc_index",
                        "frappe.flow.triggers.dispatch",
                    ],
                    "on_submit": "frappe.flow.triggers.dispatch",
                    "after_rename": "frappe.desk.notifications.clear_doctype_notifications",
                    "on_cancel": [
                        "frappe.desk.notifications.clear_doctype_notifications",
                        "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
                        "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
                        "frappe.flow.triggers.dispatch",
                    ],
                    "on_trash": [
                        "frappe.desk.notifications.clear_doctype_notifications",
                        "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
                        "frappe.search.sqlite_search.delete_doc_index",
                        "frappe.core.doctype.attachment_queue.attachment_queue.unlink_deleted_document",
                        "frappe.flow.triggers.dispatch",
                    ],
                    "on_update_after_submit": [
                        "frappe.workflow.doctype.workflow_action.workflow_action.process_workflow_actions",
                        "frappe.automation.doctype.assignment_rule.assignment_rule.apply",
                        "frappe.automation.doctype.assignment_rule.assignment_rule.update_due_date",
                        "frappe.core.doctype.file.utils.attach_files_to_document",
                    ],
                    "on_change": [
                        "frappe.automation.doctype.milestone_tracker.milestone_tracker.evaluate_milestone",
                    ],
                    "after_delete": [
                        "frappe.core.doctype.permission_log.permission_log.make_perm_log",
                    ],
                },
                "Event": {
                    "after_insert": "frappe.integrations.doctype.google_calendar.google_calendar.insert_event_in_google_calendar",
                    "on_update": "frappe.integrations.doctype.google_calendar.google_calendar.update_event_in_google_calendar",
                    "on_trash": "frappe.integrations.doctype.google_calendar.google_calendar.delete_event_from_google_calendar",
                },
                "Contact": {
                    "after_insert": "frappe.integrations.doctype.google_contacts.google_contacts.insert_contacts_to_google_contacts",
                    "on_update": "frappe.integrations.doctype.google_contacts.google_contacts.update_contacts_to_google_contacts",
                },
                "DocType": {
                    "on_update": "frappe.cache_manager.build_domain_restricted_doctype_cache",
                },
                "Page": {
                    "on_update": "frappe.cache_manager.build_domain_restricted_page_cache",
                },
                "DocShare": {
                    "on_trash": "frappe.flow.doctype.flow_session.flow_session.on_share_removed",
                },
            }),
        ),
        (
            "doctype_js",
            json!({
                "Web Page": "public/js/frappe/utils/web_template.js",
                "Website Settings": "public/js/frappe/utils/web_template.js",
            }),
        ),
        (
            "email_append_to",
            json!(["Event", "ToDo", "Communication",]),
        ),
        ("email_css", json!(["email.bundle.css",])),
        ("export_python_type_annotations", json!(true)),
        ("expose_discovery_source", json!(true)),
        (
            "extend_bootinfo",
            json!([
                "frappe.utils.telemetry.add_bootinfo",
                "frappe.core.doctype.user_permission.user_permission.send_user_permissions",
                "frappe.flow.boot.boot_session",
            ]),
        ),
        (
            "global_search_doctypes",
            json!({
                "Default": [
                    {
                        "doctype": "Contact",
                    },
                    {
                        "doctype": "Address",
                    },
                    {
                        "doctype": "ToDo",
                    },
                    {
                        "doctype": "Note",
                    },
                    {
                        "doctype": "Event",
                    },
                    {
                        "doctype": "Dashboard",
                    },
                    {
                        "doctype": "Country",
                    },
                    {
                        "doctype": "Currency",
                    },
                    {
                        "doctype": "Letter Head",
                    },
                    {
                        "doctype": "Workflow",
                    },
                    {
                        "doctype": "Web Page",
                    },
                    {
                        "doctype": "Web Form",
                    },
                ],
            }),
        ),
        (
            "has_permission",
            json!({
                "Event": "frappe.desk.doctype.event.event.has_permission",
                "ToDo": "frappe.desk.doctype.todo.todo.has_permission",
                "Note": "frappe.desk.doctype.note.note.has_permission",
                "User": "frappe.core.doctype.user.user.has_permission",
                "Dashboard Chart": "frappe.desk.doctype.dashboard_chart.dashboard_chart.has_permission",
                "Number Card": "frappe.desk.doctype.number_card.number_card.has_permission",
                "Kanban Board": "frappe.desk.doctype.kanban_board.kanban_board.has_permission",
                "Contact": "frappe.contacts.address_and_contact.has_permission",
                "Address": "frappe.contacts.address_and_contact.has_permission",
                "Comment": "frappe.core.doctype.comment.comment.has_permission",
                "Communication": "frappe.core.doctype.communication.communication.has_permission",
                "Workflow Action": "frappe.workflow.doctype.workflow_action.workflow_action.has_permission",
                "File": "frappe.core.doctype.file.file.has_permission",
                "Prepared Report": "frappe.core.doctype.prepared_report.prepared_report.has_permission",
                "Notification Settings": "frappe.desk.doctype.notification_settings.notification_settings.has_permission",
                "Dashboard Settings": "frappe.desk.doctype.dashboard_settings.dashboard_settings.has_permission",
                "Notification Log": "frappe.desk.doctype.notification_log.notification_log.has_permission",
                "User Invitation": "frappe.core.doctype.user_invitation.user_invitation.has_permission",
                "Attachment Queue": "frappe.core.doctype.attachment_queue.attachment_queue.has_permission",
                "Document Follow": "frappe.email.doctype.document_follow.document_follow.has_permission",
                "Custom Sidebar": "frappe.desk.doctype.custom_sidebar.custom_sidebar.has_permission",
                "Dock": "frappe.desk.doctype.dock.dock.has_permission",
                "Workspace": "frappe.desk.doctype.workspace.workspace.has_permission",
                "Flow Session": "frappe.flow.permissions.has_session_permission",
                "Flow Run": "frappe.flow.permissions.has_session_permission",
                "Flow Agent Memory": "frappe.flow.permissions.has_memory_permission",
                "Flow Agent": "frappe.flow.permissions.has_role_permission",
                "Flow Model": "frappe.flow.permissions.has_role_permission",
                "Flow Skill": "frappe.flow.permissions.has_skill_permission",
            }),
        ),
        (
            "has_website_permission",
            json!({
                "Address": "frappe.contacts.doctype.address.address.has_website_permission",
            }),
        ),
        (
            "ignore_links_on_delete",
            json!([
                "Attachment Queue",
                "Communication",
                "ToDo",
                "DocShare",
                "Email Unsubscribe",
                "Activity Log",
                "File",
                "Version",
                "Document Follow",
                "Comment",
                "View Log",
                "Tag Link",
                "Notification Log",
                "Email Queue",
                "Document Share Key",
                "Integration Request",
                "Unhandled Email",
                "Webhook Request Log",
                "Workspace",
                "Route History",
                "Access Log",
                "Permission Log",
                "Desktop Icon",
                "Sidebar",
                "Custom Sidebar",
                "Dock",
                "Flow Knowledge Chunk",
                "Flow Run",
                "Flow Session",
            ]),
        ),
        (
            "jinja",
            json!({
                "methods": "frappe.utils.jinja_globals",
                "filters": [
                    "frappe.utils.data.global_date_format",
                    "frappe.utils.markdown",
                    "frappe.website.utils.abs_url",
                ],
            }),
        ),
        (
            "notification_config",
            json!("frappe.core.notifications.get_notification_config"),
        ),
        ("notification_self_notify_types", json!(["Alert",])),
        ("notification_skip_email_types", json!(["Alert",])),
        (
            "on_login",
            json!("frappe.desk.doctype.note.note._get_unseen_notes"),
        ),
        (
            "on_logout",
            json!(
                "frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults"
            ),
        ),
        (
            "on_session_creation",
            json!([
                "frappe.core.doctype.activity_log.feed.login_feed",
                "frappe.core.doctype.user.user.notify_admin_access_to_system_manager",
                "frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup",
            ]),
        ),
        ("otp_methods", json!(["OTP App", "Email", "SMS",])),
        (
            "override_whitelisted_methods",
            json!({
                "frappe.utils.file_manager.download_file": "download_file",
                "frappe.core.doctype.file.file.download_file": "download_file",
                "frappe.core.doctype.file.file.unzip_file": "frappe.core.api.file.unzip_file",
                "frappe.core.doctype.file.file.get_attached_images": "frappe.core.api.file.get_attached_images",
                "frappe.core.doctype.file.file.get_files_in_folder": "frappe.core.api.file.get_files_in_folder",
                "frappe.core.doctype.file.file.get_files_by_search_text": "frappe.core.api.file.get_files_by_search_text",
                "frappe.core.doctype.file.file.get_max_file_size": "frappe.core.api.file.get_max_file_size",
                "frappe.core.doctype.file.file.create_new_folder": "frappe.core.api.file.create_new_folder",
                "frappe.core.doctype.file.file.move_file": "frappe.core.api.file.move_file",
                "frappe.core.doctype.file.file.zip_files": "frappe.core.api.file.zip_files",
                "frappe.www.login.login_via_google": "frappe.integrations.oauth2_logins.login_via_google",
                "frappe.www.login.login_via_github": "frappe.integrations.oauth2_logins.login_via_github",
                "frappe.www.login.login_via_facebook": "frappe.integrations.oauth2_logins.login_via_facebook",
                "frappe.www.login.login_via_frappe": "frappe.integrations.oauth2_logins.login_via_frappe",
                "frappe.www.login.login_via_office365": "frappe.integrations.oauth2_logins.login_via_office365",
                "frappe.www.login.login_via_salesforce": "frappe.integrations.oauth2_logins.login_via_salesforce",
                "frappe.www.login.login_via_fairlogin": "frappe.integrations.oauth2_logins.login_via_fairlogin",
            }),
        ),
        (
            "page_js",
            json!({
                "setup-wizard": "public/js/frappe/setup_wizard.js",
            }),
        ),
        (
            "page_renderer",
            json!(["frappe.studio.doctype.studio_app.studio_app.StudioAppRenderer",]),
        ),
        ("pdf_body_html", json!("frappe.utils.pdf.pdf_body_html")),
        ("pdf_footer_html", json!("frappe.utils.pdf.pdf_footer_html")),
        (
            "pdf_generator",
            json!([
                "frappe.utils.pdf.get_chrome_pdf",
                "frappe.utils.pdf.get_plutoprint_pdf",
                "frappe.utils.print_format_generator.get_typst_pdf",
                "frappe.utils.weasyprint.get_weasyprint_pdf",
            ]),
        ),
        ("pdf_header_html", json!("frappe.utils.pdf.pdf_header_html")),
        (
            "permission_query_conditions",
            json!({
                "Event": "frappe.desk.doctype.event.event.get_permission_query_conditions",
                "ToDo": "frappe.desk.doctype.todo.todo.get_permission_query_conditions",
                "User": "frappe.core.doctype.user.user.get_permission_query_conditions",
                "Dashboard Settings": "frappe.desk.doctype.dashboard_settings.dashboard_settings.get_permission_query_conditions",
                "Notification Log": "frappe.desk.doctype.notification_log.notification_log.get_permission_query_conditions",
                "Dashboard": "frappe.desk.doctype.dashboard.dashboard.get_permission_query_conditions",
                "Dashboard Chart": "frappe.desk.doctype.dashboard_chart.dashboard_chart.get_permission_query_conditions",
                "Number Card": "frappe.desk.doctype.number_card.number_card.get_permission_query_conditions",
                "Notification Settings": "frappe.desk.doctype.notification_settings.notification_settings.get_permission_query_conditions",
                "Note": "frappe.desk.doctype.note.note.get_permission_query_conditions",
                "Kanban Board": "frappe.desk.doctype.kanban_board.kanban_board.get_permission_query_conditions",
                "Contact": "frappe.contacts.address_and_contact.get_permission_query_conditions_for_contact",
                "Address": "frappe.contacts.address_and_contact.get_permission_query_conditions_for_address",
                "Comment": "frappe.core.doctype.comment.comment.get_permission_query_conditions",
                "Communication": "frappe.core.doctype.communication.communication.get_permission_query_conditions_for_communication",
                "Workflow Action": "frappe.workflow.doctype.workflow_action.workflow_action.get_permission_query_conditions",
                "Prepared Report": "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition",
                "File": "frappe.core.doctype.file.file.get_permission_query_conditions",
                "User Invitation": "frappe.core.doctype.user_invitation.user_invitation.get_permission_query_conditions",
                "Tag Link": "frappe.desk.doctype.tag_link.tag_link.get_permission_query_conditions",
                "Attachment Queue": "frappe.core.doctype.attachment_queue.attachment_queue.get_permission_query_conditions",
                "Document Follow": "frappe.email.doctype.document_follow.document_follow.get_permission_query_conditions",
                "Custom Sidebar": "frappe.desk.doctype.custom_sidebar.custom_sidebar.get_permission_query_conditions",
                "Dock": "frappe.desk.doctype.dock.dock.get_permission_query_conditions",
                "Workspace": "frappe.desk.doctype.workspace.workspace.get_permission_query_conditions",
                "Flow Session": "frappe.flow.permissions.session_query_conditions",
                "Flow Run": "frappe.flow.permissions.session_query_conditions",
                "Flow Agent Memory": "frappe.flow.permissions.memory_query_conditions",
                "Flow Agent": "frappe.flow.permissions.role_query_conditions",
                "Flow Model": "frappe.flow.permissions.role_query_conditions",
                "Flow Skill": "frappe.flow.permissions.skill_query_conditions",
            }),
        ),
        (
            "persistent_cache_keys",
            json!([
                "changelog-*",
                "insert_queue_for_*",
                "recorder-*",
                "global_search_queue",
                "monitor-transactions",
                "rate-limit-counter-*",
                "rl:*",
                "concurrency:*",
                "pulse-client:*",
            ]),
        ),
        ("require_type_annotated_api_methods", json!(true)),
        (
            "scheduler_events",
            json!({
                "cron": {
                    "0/5 * * * *": [
                        "frappe.email.doctype.notification.notification.trigger_offset_alerts",
                        "frappe.automation_engine.scheduler.process_cron",
                        "frappe.automation_engine.drainer.drain_due",
                        "frappe.flow.triggers.dispatch_scheduled",
                    ],
                    "0/15 * * * *": [
                        "frappe.email.doctype.email_account.email_account.notify_unreplied",
                        "frappe.utils.global_search.sync_global_search",
                        "frappe.deferred_insert.save_to_db",
                        "frappe.automation.doctype.reminder.reminder.send_reminders",
                        "frappe.model.utils.link_count.update_link_count",
                        "frappe.utils.telemetry.pulse.client.send_queued_events",
                    ],
                    "0/10 * * * *": [
                        "frappe.email.doctype.email_account.email_account.pull",
                    ],
                    "30 * * * *": [],
                    "45 0 * * *": [],
                    "0 */3 * * *": [
                        "frappe.search.sqlite_search.build_index_if_not_exists",
                    ],
                    "0 6 * * *": [
                        "frappe.core.doctype.security_settings.security_settings_alert.check_security_txt_expiry",
                    ],
                },
                "all": [
                    "frappe.email.queue.flush",
                    "frappe.email.queue.retry_sending_emails",
                    "frappe.monitor.flush",
                    "frappe.integrations.doctype.google_calendar.google_calendar.sync",
                ],
                "hourly": [
                    "frappe.automation_engine.scheduler.process_date_based",
                ],
                "hourly_maintenance": [
                    "frappe.model.utils.user_settings.sync_user_settings",
                    "frappe.desk.page.backups.backups.delete_downloadable_backups",
                    "frappe.desk.form.document_follow.send_hourly_updates",
                    "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.process_data_deletion_request",
                    "frappe.core.doctype.prepared_report.prepared_report.expire_stalled_report",
                    "frappe.twofactor.delete_all_barcodes_for_users",
                    "frappe.oauth.delete_oauth2_data",
                    "frappe.website.doctype.web_page.web_page.check_publish_status",
                    "frappe.desk.utils.delete_old_exported_report_files",
                ],
                "daily": [
                    "frappe.desk.doctype.event.event.send_event_digest",
                    "frappe.email.doctype.notification.notification.trigger_daily_alerts",
                    "frappe.desk.form.document_follow.send_daily_updates",
                    "frappe.flow.knowledge.ingest.sync_due_sources",
                ],
                "daily_long": [],
                "daily_maintenance": [
                    "frappe.email.doctype.auto_email_report.auto_email_report.send_daily",
                    "frappe.desk.notifications.clear_notifications",
                    "frappe.sessions.clear_expired_sessions",
                    "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.remove_unverified_record",
                    "frappe.automation.doctype.auto_repeat.auto_repeat.make_auto_repeat_entry",
                    "frappe.core.doctype.log_settings.log_settings.run_log_clean_up",
                    "frappe.automation_engine.drainer.purge_queue",
                    "frappe.core.doctype.user_invitation.user_invitation.mark_expired_invitations",
                ],
                "weekly_long": [
                    "frappe.desk.form.document_follow.send_weekly_updates",
                    "frappe.utils.change_log.check_for_update",
                ],
                "monthly": [
                    "frappe.email.doctype.auto_email_report.auto_email_report.send_monthly",
                ],
            }),
        ),
        (
            "setup_wizard_exception",
            json!([
                "frappe.desk.page.setup_wizard.setup_wizard.email_setup_wizard_exception",
                "frappe.desk.page.setup_wizard.setup_wizard.log_setup_wizard_exception",
            ]),
        ),
        (
            "sounds",
            json!([
                {
                    "name": "email",
                    "src": "/assets/frappe/sounds/email.mp3",
                    "volume": 0.1,
                },
                {
                    "name": "submit",
                    "src": "/assets/frappe/sounds/submit.mp3",
                    "volume": 0.1,
                },
                {
                    "name": "cancel",
                    "src": "/assets/frappe/sounds/cancel.mp3",
                    "volume": 0.1,
                },
                {
                    "name": "delete",
                    "src": "/assets/frappe/sounds/delete.mp3",
                    "volume": 0.05,
                },
                {
                    "name": "click",
                    "src": "/assets/frappe/sounds/click.mp3",
                    "volume": 0.05,
                },
                {
                    "name": "error",
                    "src": "/assets/frappe/sounds/error.mp3",
                    "volume": 0.1,
                },
                {
                    "name": "alert",
                    "src": "/assets/frappe/sounds/alert.mp3",
                    "volume": 0.2,
                },
            ]),
        ),
        (
            "standard_help_items",
            json!([
                {
                    "item_label": "About",
                    "item_type": "Action",
                    "action": "frappe.ui.toolbar.show_about()",
                    "is_standard": 1,
                },
                {
                    "item_label": "System Health",
                    "item_type": "Route",
                    "route": "/desk/system-health-report",
                    "is_standard": 1,
                },
                {
                    "item_label": "Frappe Support",
                    "item_type": "Route",
                    "route": "https://frappe.io/support",
                    "is_standard": 1,
                },
            ]),
        ),
        (
            "standard_queries",
            json!({
                "User": "frappe.core.doctype.user.user.user_query",
            }),
        ),
        (
            "user_data_fields",
            json!([
                {
                    "doctype": "Access Log",
                    "strict": true,
                },
                {
                    "doctype": "Activity Log",
                    "strict": true,
                },
                {
                    "doctype": "Comment",
                    "strict": true,
                },
                {
                    "doctype": "Contact",
                    "filter_by": "email_id",
                    "redact_fields": [
                        "first_name",
                        "last_name",
                        "phone",
                        "mobile_no",
                    ],
                    "rename": true,
                },
                {
                    "doctype": "Contact Email",
                    "filter_by": "email_id",
                },
                {
                    "doctype": "Address",
                    "filter_by": "email_id",
                    "redact_fields": [
                        "address_title",
                        "address_line1",
                        "address_line2",
                        "city",
                        "county",
                        "state",
                        "pincode",
                        "phone",
                        "fax",
                    ],
                },
                {
                    "doctype": "Communication",
                    "filter_by": "sender",
                    "redact_fields": [
                        "sender_full_name",
                        "phone_no",
                        "content",
                    ],
                },
                {
                    "doctype": "Communication",
                    "filter_by": "recipients",
                },
                {
                    "doctype": "Email Group Member",
                    "filter_by": "email",
                },
                {
                    "doctype": "Email Unsubscribe",
                    "filter_by": "email",
                    "partial": true,
                },
                {
                    "doctype": "Email Queue",
                    "filter_by": "sender",
                },
                {
                    "doctype": "Email Queue Recipient",
                    "filter_by": "recipient",
                },
                {
                    "doctype": "File",
                    "filter_by": "attached_to_name",
                    "redact_fields": [
                        "file_name",
                        "file_url",
                    ],
                },
                {
                    "doctype": "User",
                    "filter_by": "name",
                    "redact_fields": [
                        "email",
                        "username",
                        "first_name",
                        "middle_name",
                        "last_name",
                        "full_name",
                        "birth_date",
                        "user_image",
                        "phone",
                        "mobile_no",
                        "location",
                        "banner_image",
                        "interest",
                        "bio",
                        "email_signature",
                    ],
                },
                {
                    "doctype": "Version",
                    "strict": true,
                },
            ]),
        ),
        (
            "user_invitation",
            json!({
                "allowed_roles": {
                    "System Manager": [],
                },
            }),
        ),
        ("web_include_css", json!([])),
        (
            "web_include_icons",
            json!([
                "/assets/frappe/icons/lucide/icons.svg",
                "/assets/frappe/icons/timeless/icons.svg",
                "/assets/frappe/icons/espresso/icons.svg",
            ]),
        ),
        ("web_include_js", json!(["website_script.js",])),
        (
            "website_redirects",
            json!([
                {
                    "source": "/app/(.*)",
                    "target": "/desk/\\1",
                    "forward_query_parameters": true,
                },
                {
                    "source": "/apps",
                    "target": "/desk",
                },
                {
                    "source": "/app",
                    "target": "/desk",
                },
            ]),
        ),
        (
            "website_route_rules",
            json!([
                {
                    "from_route": "/kb/<category>",
                    "to_route": "Help Article",
                },
                {
                    "from_route": "/profile",
                    "to_route": "me",
                },
                {
                    "from_route": "/desk/<path:app_path>",
                    "to_route": "desk",
                },
                {
                    "from_route": "/studio/<path:app_path>",
                    "to_route": "studio",
                },
                {
                    "from_route": "/flow/<path:app_path>",
                    "to_route": "flow",
                },
            ]),
        ),
        ("write_file_keys", json!(["file_url", "file_name",])),
    ]
}
