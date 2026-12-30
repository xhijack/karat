//! The check table of `karat doctor` (docs/m6/ops.md 2.4, docs/m6/interfaces.md section 10): one [`Check`] per code of
//! [`super::codes::CODES`].
//!
//! Content rules: `sql` is only `SELECT` and only selects names, types, and settings. Script bodies, Python conditions,
//! webhook URLs, and password hashes are never selected, because doctor output is often pasted into tickets or CI logs
//! (ops.md 6.1 item 8).

use super::Class;
use karat_core::{DocMeta, SiteConfig, Value};
use karat_db::Row;
use std::collections::HashSet;

/// Knowledge outside the SQL rows: site config, installed apps, and the content of this binary.
#[derive(Debug, Default)]
pub struct Facts {
    /// Only `common_site_config.json` (`frappe/utils/safe_exec.py:is_safe_exec_enabled` only reads this file).
    pub common: SiteConfig,
    /// The merged common and site config.
    pub conf: SiteConfig,
    /// `server_script_enabled` is on in `site_config.json` itself.
    pub site_flag: bool,
    /// `redis_cache` is set in the config or in `FRAPPE_REDIS_CACHE`; `conf` always holds its default value.
    pub redis_cache_written: bool,
    /// Apps whose hooks upstream runs (`frappe.get_installed_apps`).
    pub installed: Vec<String>,
    /// Apps in this binary: `frappe`, the fixture app, and Rust apps.
    pub binary_apps: Vec<String>,
    /// `Some(source)` if the Desk assets cannot be loaded from there.
    pub assets_missing: Option<String>,
    /// Job methods that have a handler in this binary.
    pub jobs: HashSet<String>,
}

impl Facts {
    fn has_app(&self, app: &str) -> bool {
        self.binary_apps.iter().any(|a| a == app)
    }
}

/// Class and text of every finding of one check.
pub type Items = Vec<(Class, String)>;

/// How [`Check::sql`] rows become findings.
#[derive(Clone, Copy)]
pub enum Rule {
    /// Every row is a finding of class [`Check::class`].
    Rows,
    /// Class per row; `None` = not a finding.
    Row(fn(&Facts, &Row) -> Option<Class>),
    /// The rows that pass are DocTypes; only those whose table has data are findings.
    WithData(fn(&Facts, &Row) -> bool),
    /// Findings from the config or the binary, with the SQL rows (if any) as input.
    Facts(fn(&Facts, &[Row]) -> Items),
}

/// One check (interfaces.md section 10; `rule` was added by S8).
#[derive(Clone, Copy)]
pub struct Check {
    pub id: &'static str,
    pub class: Class,
    pub title: &'static str,
    /// A read-only `SELECT`; empty if the finding does not come from the DB.
    pub sql: &'static str,
    /// The (table, column) pairs that `sql` uses. Missing table: the check is skipped. Missing column: an error of that
    /// check.
    pub requires: &'static [(&'static str, &'static str)],
    pub item: fn(&Row) -> String,
    /// What Karat does with this configuration.
    pub karat: &'static str,
    pub anchor: &'static str,
    pub stubs: &'static [&'static str],
    pub rule: Rule,
}

/// Column value as text; empty if NULL or not selected.
pub(super) fn text(row: &Row, key: &str) -> String {
    match row.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(v) => match v.to_json() {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        },
    }
}

/// `name (info)`, or `name` if `info` is empty.
fn named(row: &Row) -> String {
    let (name, info) = (text(row, "name"), text(row, "info"));
    if info.is_empty() {
        name
    } else {
        format!("{name} ({info})")
    }
}

const BASE: Check = Check {
    id: "",
    class: Class::Info,
    title: "",
    sql: "",
    requires: &[],
    item: named,
    karat: "",
    anchor: "",
    stubs: &[],
    rule: Rule::Rows,
};

const SCRIPT: &str = "tabServer Script";
const DENIED: &str = "the script does not run; its path returns 403 ServerScriptNotEnabled, the same as Frappe with \
     server_script_enabled off (DEV-4)";
const ADR_Q1: &str = "SPEC.md:45 (Q1, ADR 0010)";
const ON_DEMAND: &str = "SPEC.md:406 (E-24)";
const CORE_M6: &str = "SPEC.md:412";
const SITE_TEMPLATE: &str = "the template runs in minijinja, and Python frappe.* APIs or filters outside Karat's list \
     return 501; check the printed result";
const D_4_SAVE: &str = "saving documents of that DocType returns 501 NotImplementedError";

/// The `server_script_enabled` flag and disabled scripts.
fn server_script_flag(f: &Facts, rows: &[Row]) -> Items {
    let mut out = Vec::new();
    if f.common.truthy(super::SERVER_SCRIPT_FLAG) {
        out.push((
            Class::Unsupported,
            "server_script_enabled is on in common_site_config.json: Frappe runs the scripts, Karat still \
             refuses (DEV-62)"
                .to_owned(),
        ));
    }
    if f.site_flag {
        out.push((
            Class::Info,
            "server_script_enabled in site_config.json has no effect: Frappe only reads \
             common_site_config.json"
                .to_owned(),
        ));
    }
    if !rows.is_empty() {
        out.push((
            Class::Info,
            format!("{} disabled Server Script", rows.len()),
        ));
    }
    out
}

fn missing_apps(f: &Facts, rows: &[Row]) -> Items {
    let version = |app: &str| {
        rows.iter()
            .find(|r| text(r, "name") == app)
            .map(|r| text(r, "info"))
            .filter(|v| !v.is_empty())
    };
    // The site gate only reads `installed_apps`. A table row without its app there is a leftover:
    // `remove-from-installed-apps` only drops it once the last missing app is removed (DEV-72).
    let installed = f.installed.iter().cloned().map(|a| (Class::Unsupported, a));
    let recorded = rows.iter().map(|r| (Class::Info, text(r, "name")));
    let mut seen = HashSet::new();
    installed
        .chain(recorded)
        .filter(|(_, a)| !a.is_empty() && !f.has_app(a) && seen.insert(a.clone()))
        .map(|(class, a)| {
            let mut item = match version(&a) {
                Some(v) => format!("{a} ({v})"),
                None => a,
            };
            if class == Class::Info {
                item.push_str(": already removed and does not close the site, only its row in Installed Applications is left");
            }
            (class, item)
        })
        .collect()
}

fn unported_core(f: &Facts, row: &Row) -> bool {
    if !f.has_app(&text(row, "info")) {
        return false;
    }
    let mut meta = DocMeta::new(text(row, "name"));
    for key in ["module", "custom", "is_tree"] {
        if let Some(v) = row.get(key) {
            meta.set_attr(key, v.clone());
        }
    }
    matches!(
        karat_doc::controller::registry().status(&meta),
        karat_doc::controller::Status::Unported
    )
}

/// Rows with an `app` column: class `class` if the app is not in the binary.
fn app_missing(f: &Facts, row: &Row) -> bool {
    let app = text(row, "info");
    !app.is_empty() && !f.has_app(&app)
}

fn job_class(f: &Facts, row: &Row) -> Option<Class> {
    use karat_jobs::manifest::{Status, status_of};
    // Scripts that still exist and Scheduler Events have their own checks (DR-SS-04, DR-SCHED-EVENT).
    let script = text(row, "server_script");
    if !script.is_empty() {
        return text(row, "script_found")
            .is_empty()
            .then_some(Class::Warning);
    }
    if !text(row, "scheduler_event").is_empty() {
        return None;
    }
    let method = text(row, "name");
    match status_of(&method) {
        Some(Status::Unported { .. }) => Some(Class::Info),
        Some(_) => None,
        None => (!f.jobs.contains(&method)).then_some(Class::Warning),
    }
}

fn print_class(_: &Facts, row: &Row) -> Option<Class> {
    Some(match text(row, "custom_format").as_str() {
        "1" => Class::Warning,
        _ => Class::Unsupported,
    })
}

fn job_item(row: &Row) -> String {
    let (method, script) = (text(row, "name"), text(row, "server_script"));
    if script.is_empty() {
        named(row)
    } else {
        format!("{method} (refers to a Server Script that does not exist: {script})")
    }
}

fn email_account_class(_: &Facts, row: &Row) -> Option<Class> {
    let info = text(row, "info");
    Some(if info.contains("Frappe Mail") || info.contains("OAuth") {
        Class::M7
    } else if info.is_empty() {
        Class::Info
    } else {
        Class::Warning
    })
}

fn config_db_type(f: &Facts, _: &[Row]) -> Items {
    match f.conf.str("db_type") {
        None | Some("" | "mariadb") => Vec::new(),
        Some(other) => vec![(Class::Unsupported, format!("db_type {other}"))],
    }
}

fn config_developer_mode(f: &Facts, _: &[Row]) -> Items {
    if f.conf.truthy("developer_mode") {
        vec![(Class::Warning, "developer_mode is on".to_owned())]
    } else {
        Vec::new()
    }
}

/// Config keys that ask for TLS to MariaDB. Karat refuses to connect if one of them is set (K-M6-24).
pub(super) const DB_SSL: [&str; 3] = ["db_ssl_ca", "db_ssl_cert", "db_ssl_key"];

fn config_db_ssl(f: &Facts, _: &[Row]) -> Items {
    DB_SSL
        .into_iter()
        .filter(|key| f.conf.truthy(key))
        .map(|key| (Class::M7, format!("{key} is set")))
        .collect()
}

fn config_encryption_key(f: &Facts, rows: &[Row]) -> Items {
    let n = rows.first().map_or(0, |r| {
        r.get("name").and_then(Value::as_i64).unwrap_or_default()
    });
    if n > 0 && f.conf.str("encryption_key").is_none_or(str::is_empty) {
        vec![(Class::Warning, format!("{n} encrypted value(s)"))]
    } else {
        Vec::new()
    }
}

fn config_redis_cache(f: &Facts, _: &[Row]) -> Items {
    if f.redis_cache_written {
        Vec::new()
    } else {
        vec![(Class::Warning, "redis_cache is not set".to_owned())]
    }
}

fn bundle(f: &Facts, _: &[Row]) -> Items {
    f.assets_missing
        .iter()
        .map(|source| (Class::Warning, source.clone()))
        .collect()
}

/// All checks, in the order of [`super::codes::CODES`].
pub static CHECKS: &[Check] = &[
    Check {
        id: "DR-SS-00",
        title: "Server Script settings",
        sql: "SELECT name FROM `tabServer Script` WHERE disabled <> 0",
        requires: &[(SCRIPT, "disabled")],
        karat: "flag ignored: Server Scripts never run",
        anchor: ADR_Q1,
        rule: Rule::Facts(server_script_flag),
        ..BASE
    },
    Check {
        id: "DR-SS-01",
        class: Class::Unsupported,
        title: "Active Server Script DocType Event",
        sql: "SELECT name, CONCAT_WS(', ', reference_doctype, doctype_event) AS info FROM `tabServer Script` \
              WHERE disabled = 0 AND script_type = 'DocType Event' ORDER BY name",
        requires: &[
            (SCRIPT, "disabled"),
            (SCRIPT, "script_type"),
            (SCRIPT, "reference_doctype"),
            (SCRIPT, "doctype_event"),
        ],
        karat: DENIED,
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-SS-02",
        class: Class::Unsupported,
        title: "Active Server Script API",
        sql: "SELECT name, CONCAT_WS(', ', api_method, IF(allow_guest = 1, 'Guest', NULL)) AS info \
              FROM `tabServer Script` WHERE disabled = 0 AND script_type = 'API' ORDER BY name",
        requires: &[
            (SCRIPT, "disabled"),
            (SCRIPT, "script_type"),
            (SCRIPT, "api_method"),
            (SCRIPT, "allow_guest"),
        ],
        karat: DENIED,
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-SS-03",
        class: Class::Unsupported,
        title: "Active Server Script Permission Query",
        sql: "SELECT name, reference_doctype AS info FROM `tabServer Script` \
              WHERE disabled = 0 AND script_type = 'Permission Query' ORDER BY name",
        requires: &[
            (SCRIPT, "disabled"),
            (SCRIPT, "script_type"),
            (SCRIPT, "reference_doctype"),
        ],
        karat: "every list of that DocType returns 403 ServerScriptNotEnabled, also for Administrator (DEV-4)",
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-SS-04",
        class: Class::Unsupported,
        title: "Server Script Scheduler Event active or still scheduled",
        // The schedule does not check `disabled` (`server_script.py:execute_scheduled_method`).
        sql: "SELECT s.name, CONCAT_WS(', ', s.event_frequency, IF(s.event_frequency = 'Cron', s.cron_format, NULL), \
              IF(s.disabled = 0, NULL, 'script disabled, its schedule stays active'), \
              IF(j.server_script IS NULL, 'no active schedule', NULL)) AS info FROM `tabServer Script` s \
              LEFT JOIN (SELECT DISTINCT server_script FROM `tabScheduled Job Type` WHERE stopped = 0) j \
              ON j.server_script = s.name WHERE s.script_type = 'Scheduler Event' \
              AND (s.disabled = 0 OR j.server_script IS NOT NULL) ORDER BY s.name",
        requires: &[
            (SCRIPT, "disabled"),
            (SCRIPT, "script_type"),
            (SCRIPT, "event_frequency"),
            (SCRIPT, "cron_format"),
            ("tabScheduled Job Type", "server_script"),
            ("tabScheduled Job Type", "stopped"),
        ],
        karat: "its schedule comes due, then its Scheduled Job Log is Failed with ServerScriptNotEnabled (DEV-4)",
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-SS-05",
        class: Class::Unsupported,
        title: "Active Server Script Workflow Task",
        sql: "SELECT name, NULL AS info FROM `tabServer Script` \
              WHERE disabled = 0 AND script_type = 'Workflow Task' ORDER BY name",
        requires: &[(SCRIPT, "disabled"), (SCRIPT, "script_type")],
        karat: "the Workflow transition that calls it returns 403 ServerScriptNotEnabled (DEV-4), or 501 \
                NotImplementedError if the task is asynchronous",
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-APP-01",
        class: Class::Unsupported,
        title: "Installed app that is not in this binary",
        sql: "SELECT app_name AS name, app_version AS info FROM `tabInstalled Application` ORDER BY idx",
        requires: &[
            ("tabInstalled Application", "app_name"),
            ("tabInstalled Application", "app_version"),
        ],
        karat: "the whole site is not served: the permission hooks of that app are missing, so logins and requests fail. Karat \
                does not run Python apps (DEV-72)",
        anchor: "SPEC.md:71",
        stubs: &["S-AUTH-14", "S-BOOT-28", "S-PERM-01"],
        rule: Rule::Facts(missing_apps),
        ..BASE
    },
    Check {
        id: "DR-APP-02",
        class: Class::Unsupported,
        title: "Standard DocType of an app that is not in this binary",
        sql: "SELECT d.name, m.app_name AS info FROM `tabDocType` d JOIN `tabModule Def` m ON m.name = d.module \
              WHERE d.custom = 0 ORDER BY d.name",
        requires: &[
            ("tabDocType", "module"),
            ("tabDocType", "custom"),
            ("tabModule Def", "app_name"),
        ],
        karat: "saving and document actions of that DocType return 501 NotImplementedError",
        anchor: "SPEC.md:71",
        stubs: &["S-DOC-12"],
        rule: Rule::Row(|f, r| app_missing(f, r).then_some(Class::Unsupported)),
        ..BASE
    },
    Check {
        id: "DR-APP-03",
        class: Class::M7,
        title: "Site-defined virtual DocType",
        sql: "SELECT name, module AS info FROM `tabDocType` WHERE is_virtual = 1 AND custom = 1 ORDER BY name",
        requires: &[("tabDocType", "is_virtual"), ("tabDocType", "custom")],
        karat: "501 NotImplementedError",
        anchor: "SPEC.md:83",
        stubs: &["S-QUERY-04"],
        ..BASE
    },
    Check {
        id: "DR-APP-05",
        title: "Core DocType with data whose controller is not ported yet",
        sql: "SELECT d.name, m.app_name AS info, d.module, d.custom, d.is_tree FROM `tabDocType` d \
              JOIN `tabModule Def` m ON m.name = d.module \
              WHERE d.custom = 0 AND d.issingle = 0 AND d.istable = 0 AND d.is_virtual = 0 ORDER BY d.name",
        requires: &[
            ("tabDocType", "module"),
            ("tabDocType", "custom"),
            ("tabDocType", "is_tree"),
            ("tabDocType", "issingle"),
            ("tabDocType", "istable"),
            ("tabDocType", "is_virtual"),
            ("tabModule Def", "app_name"),
        ],
        item: |r| text(r, "name"),
        karat: "its data is readable; save, submit, and delete return 501 NotImplementedError",
        anchor: ON_DEMAND,
        stubs: &["S-DOC-12", "S-HTTP-21"],
        rule: Rule::WithData(unported_core),
        ..BASE
    },
    Check {
        id: "DR-PY-01",
        class: Class::Unsupported,
        title: "Site-defined Script Report (Python)",
        sql: "SELECT name, ref_doctype AS info FROM `tabReport` \
              WHERE disabled = 0 AND is_standard = 'No' AND report_type = 'Script Report' ORDER BY name",
        requires: &[
            ("tabReport", "disabled"),
            ("tabReport", "is_standard"),
            ("tabReport", "report_type"),
            ("tabReport", "ref_doctype"),
        ],
        karat: "the report returns 403 ServerScriptNotEnabled: report_script is Python",
        anchor: ADR_Q1,
        ..BASE
    },
    Check {
        id: "DR-PY-02",
        class: Class::Warning,
        title: "Site-defined Query Report (SQL)",
        sql: "SELECT name, ref_doctype AS info FROM `tabReport` \
              WHERE disabled = 0 AND is_standard = 'No' AND report_type = 'Query Report' ORDER BY name",
        requires: &[
            ("tabReport", "disabled"),
            ("tabReport", "is_standard"),
            ("tabReport", "report_type"),
            ("tabReport", "ref_doctype"),
        ],
        karat: "run it once in Karat and compare the result; %(filter)s that does not stand alone as a value, and \
                integers in ORDER BY or GROUP BY, return 417 with a hint on how to fix them (DEV-81)",
        anchor: "SPEC.md:360",
        ..BASE
    },
    Check {
        id: "DR-PY-03",
        title: "Python report of an app that is not in this binary",
        sql: "SELECT r.name, m.app_name AS info FROM `tabReport` r JOIN `tabModule Def` m ON m.name = r.module \
              WHERE r.disabled = 0 AND r.is_standard = 'Yes' AND r.report_type IN ('Script Report', 'Query Report') \
              ORDER BY r.name",
        requires: &[
            ("tabReport", "disabled"),
            ("tabReport", "is_standard"),
            ("tabReport", "report_type"),
            ("tabReport", "module"),
            ("tabModule Def", "app_name"),
        ],
        karat: "the report does not run until its app is ported to Rust",
        anchor: "SPEC.md:71",
        rule: Rule::Row(|f, r| app_missing(f, r).then_some(Class::Info)),
        ..BASE
    },
    Check {
        id: "DR-PY-04",
        class: Class::Permanent,
        title: "Published Web Page with context_script (Python)",
        sql: "SELECT name, route AS info FROM `tabWeb Page` \
              WHERE published = 1 AND IFNULL(context_script, '') <> '' ORDER BY name",
        requires: &[
            ("tabWeb Page", "published"),
            ("tabWeb Page", "route"),
            ("tabWeb Page", "context_script"),
        ],
        karat: "the web page is not served",
        anchor: "SPEC.md:74",
        ..BASE
    },
    Check {
        id: "DR-PY-05",
        class: Class::Unsupported,
        title: "Report prepared in the background (Prepared Report)",
        sql: "SELECT name, report_type AS info FROM `tabReport` \
              WHERE disabled = 0 AND prepared_report = 1 ORDER BY name",
        requires: &[
            ("tabReport", "disabled"),
            ("tabReport", "prepared_report"),
            ("tabReport", "report_type"),
        ],
        karat: "the report returns 501 NotImplementedError; without the Prepared Report checkbox it runs directly",
        anchor: "SPEC.md:577 (E-29)",
        stubs: &["S-DESK-14", "S-JOB-01"],
        ..BASE
    },
    Check {
        id: "DR-NOTIF",
        class: Class::Unsupported,
        title: "Active Notification",
        sql: "SELECT name, CONCAT_WS(', ', document_type, event, channel) AS info FROM `tabNotification` \
              WHERE enabled = 1 ORDER BY name",
        requires: &[
            ("tabNotification", "enabled"),
            ("tabNotification", "document_type"),
            ("tabNotification", "event"),
            ("tabNotification", "channel"),
        ],
        karat: "saving documents of that DocType returns 501 NotImplementedError; a Notification on User also blocks login",
        anchor: ON_DEMAND,
        stubs: &["S-DOC-08", "S-AUTH-09", "S-JOB-01"],
        ..BASE
    },
    Check {
        id: "DR-EV-02",
        class: Class::Unsupported,
        title: "Active Webhook",
        sql: "SELECT name, CONCAT_WS(', ', webhook_doctype, webhook_docevent) AS info FROM `tabWebhook` \
              WHERE enabled = 1 ORDER BY name",
        requires: &[
            ("tabWebhook", "enabled"),
            ("tabWebhook", "webhook_doctype"),
            ("tabWebhook", "webhook_docevent"),
        ],
        karat: D_4_SAVE,
        anchor: ON_DEMAND,
        stubs: &["S-DOC-08"],
        ..BASE
    },
    Check {
        id: "DR-EV-03",
        class: Class::Unsupported,
        title: "Active Assignment Rule",
        sql: "SELECT name, document_type AS info FROM `tabAssignment Rule` WHERE disabled = 0 ORDER BY name",
        requires: &[
            ("tabAssignment Rule", "disabled"),
            ("tabAssignment Rule", "document_type"),
        ],
        karat: D_4_SAVE,
        anchor: ON_DEMAND,
        stubs: &["S-DOC-08"],
        ..BASE
    },
    Check {
        id: "DR-EV-04",
        class: Class::Unsupported,
        title: "Active Workflow not fully supported yet",
        sql: "SELECT name, document_type AS info FROM `tabWorkflow` WHERE is_active = 1 AND (\
              EXISTS (SELECT 1 FROM `tabWorkflow Transition` t WHERE t.parent = `tabWorkflow`.name \
              AND t.parenttype = 'Workflow' AND IFNULL(t.`condition`, '') <> '') \
              OR EXISTS (SELECT 1 FROM `tabWorkflow Document State` s WHERE s.parent = `tabWorkflow`.name \
              AND s.parenttype = 'Workflow' AND ((s.evaluate_as_expression = 1 AND IFNULL(s.update_field, '') <> '' \
              AND IFNULL(s.update_value, '') <> '') OR (`tabWorkflow`.send_email_alert = 1 AND s.send_email = 1)))) \
              ORDER BY name",
        requires: &[
            ("tabWorkflow", "is_active"),
            ("tabWorkflow", "document_type"),
            ("tabWorkflow", "send_email_alert"),
            ("tabWorkflow Transition", "condition"),
            ("tabWorkflow Document State", "evaluate_as_expression"),
            ("tabWorkflow Document State", "update_field"),
            ("tabWorkflow Document State", "update_value"),
            ("tabWorkflow Document State", "send_email"),
        ],
        karat: "Workflow with a condition, an expression, or an email: saving documents of that DocType and saving the Workflow \
                itself return 501 NotImplementedError",
        anchor: "SPEC.md:577 (FR-DESK-11)",
        stubs: &["S-DOC-24"],
        ..BASE
    },
    Check {
        id: "DR-EV-05",
        class: Class::Unsupported,
        title: "Workflow transition condition (Python expression)",
        sql: "SELECT w.name, CONCAT(t.state, ' -> ', t.next_state) AS info FROM `tabWorkflow` w \
              JOIN `tabWorkflow Transition` t ON t.parent = w.name AND t.parenttype = 'Workflow' \
              WHERE w.is_active = 1 AND IFNULL(t.`condition`, '') <> '' ORDER BY w.name, t.idx",
        requires: &[
            ("tabWorkflow", "is_active"),
            ("tabWorkflow Transition", "state"),
            ("tabWorkflow Transition", "next_state"),
            ("tabWorkflow Transition", "condition"),
        ],
        karat: "the condition is not evaluated; documents of that DocType cannot be saved: 501 NotImplementedError",
        anchor: "SPEC.md:577 (FR-DESK-11)",
        stubs: &["S-DOC-24"],
        ..BASE
    },
    Check {
        id: "DR-EV-07",
        class: Class::M7,
        title: "Field virtual",
        sql: "SELECT CONCAT(f.parent, '.', f.fieldname) AS name, f.fieldtype AS info FROM `tabDocField` f \
              JOIN `tabDocType` d ON d.name = f.parent LEFT JOIN `tabModule Def` m ON m.name = d.module \
              WHERE f.is_virtual = 1 AND NOT (d.custom = 0 AND IFNULL(m.app_name, '') = 'frappe') \
              UNION ALL SELECT CONCAT(dt, '.', fieldname), fieldtype FROM `tabCustom Field` WHERE is_virtual = 1 \
              ORDER BY 1",
        requires: &[
            ("tabDocField", "is_virtual"),
            ("tabCustom Field", "is_virtual"),
            ("tabDocType", "custom"),
            ("tabModule Def", "app_name"),
        ],
        karat: "every document of that DocType returns 501 NotImplementedError in the form, REST, and save, not only \
                the value of the field",
        anchor: "SPEC.md:83",
        stubs: &["S-DOC-16"],
        ..BASE
    },
    Check {
        id: "DR-WF-TASK",
        class: Class::Unsupported,
        title: "Active Workflow transition task",
        sql: "SELECT DISTINCT CONCAT_WS(' / ', w.name, t.action) AS name, CONCAT_WS(': ', k.task, k.link) AS info \
              FROM `tabWorkflow` w JOIN `tabWorkflow Transition` t ON t.parent = w.name AND t.parenttype = 'Workflow' \
              JOIN `tabWorkflow Transition Task` k ON k.parent = t.transition_tasks \
              WHERE w.is_active = 1 AND k.enabled = 1 ORDER BY 1, 2",
        requires: &[
            ("tabWorkflow", "is_active"),
            ("tabWorkflow Transition", "action"),
            ("tabWorkflow Transition", "transition_tasks"),
            ("tabWorkflow Transition Task", "task"),
            ("tabWorkflow Transition Task", "link"),
            ("tabWorkflow Transition Task", "enabled"),
        ],
        karat: "the transition is refused before the first write: 501 NotImplementedError (Webhook, app method, \
                asynchronous task) or 403 ServerScriptNotEnabled (synchronous Server Script, DEV-4)",
        anchor: ON_DEMAND,
        stubs: &["S-DOC-27"],
        ..BASE
    },
    Check {
        id: "DR-SCHED-EVENT",
        class: Class::Unsupported,
        title: "Scheduler Event and the schedules that refer to it",
        sql: "SELECT name, CONCAT_WS(', ', scheduled_against, method) AS info FROM `tabScheduler Event` \
              UNION ALL SELECT scheduler_event, CONCAT('Scheduled Job Type ', name) FROM `tabScheduled Job Type` \
              WHERE stopped = 0 AND IFNULL(scheduler_event, '') <> '' ORDER BY 1, 2",
        requires: &[
            ("tabScheduler Event", "scheduled_against"),
            ("tabScheduler Event", "method"),
            ("tabScheduled Job Type", "scheduler_event"),
            ("tabScheduled Job Type", "stopped"),
        ],
        karat: "creating or changing it returns 501 NotImplementedError; its Python method does not exist",
        anchor: ON_DEMAND,
        stubs: &["S-HTTP-24"],
        ..BASE
    },
    Check {
        id: "DR-ATTQ",
        class: Class::Unsupported,
        title: "Upload first (Attachment Queue): DocTypes that use it and queue entries not processed yet",
        // As in meta: a DocType-level Property Setter overrides the DocType column.
        sql: "SELECT d.name, 'enable_upload_first_workflow' AS info FROM `tabDocType` d \
              LEFT JOIN `tabProperty Setter` p ON p.doc_type = d.name AND p.doctype_or_field = 'DocType' \
              AND p.property = 'enable_upload_first_workflow' \
              WHERE COALESCE(p.value, d.enable_upload_first_workflow) = 1 \
              UNION ALL SELECT name, CONCAT('queue ', document_type) FROM `tabAttachment Queue` \
              WHERE IFNULL(created_document, '') = '' ORDER BY 1",
        requires: &[
            ("tabAttachment Queue", "document_type"),
            ("tabAttachment Queue", "created_document"),
            ("tabDocType", "enable_upload_first_workflow"),
            ("tabProperty Setter", "doctype_or_field"),
            ("tabProperty Setter", "property"),
            ("tabProperty Setter", "value"),
        ],
        karat: "deleting documents of that DocType returns 501 NotImplementedError; documents cannot be created from an upload",
        anchor: ON_DEMAND,
        stubs: &["S-DOC-17"],
        ..BASE
    },
    Check {
        id: "DR-AU-01",
        class: Class::Unsupported,
        title: "Active Auto Repeat",
        sql: "SELECT name, CONCAT_WS(' ', reference_doctype, reference_document) AS info FROM `tabAuto Repeat` \
              WHERE disabled = 0 AND IFNULL(status, '') <> 'Completed' ORDER BY name",
        requires: &[
            ("tabAuto Repeat", "disabled"),
            ("tabAuto Repeat", "status"),
            ("tabAuto Repeat", "reference_doctype"),
            ("tabAuto Repeat", "reference_document"),
        ],
        karat: "recurring documents are not created",
        anchor: ON_DEMAND,
        stubs: &["S-JOB-01"],
        ..BASE
    },
    Check {
        id: "DR-AU-02",
        class: Class::Unsupported,
        title: "Active Milestone Tracker",
        sql: "SELECT name, document_type AS info FROM `tabMilestone Tracker` WHERE disabled = 0 ORDER BY name",
        requires: &[
            ("tabMilestone Tracker", "disabled"),
            ("tabMilestone Tracker", "document_type"),
        ],
        karat: D_4_SAVE,
        anchor: ON_DEMAND,
        stubs: &["S-DOC-08"],
        ..BASE
    },
    Check {
        id: "DR-AU-03",
        class: Class::Unsupported,
        title: "Active Auto Email Report",
        sql: "SELECT name, CONCAT_WS(', ', report, frequency) AS info FROM `tabAuto Email Report` \
              WHERE enabled = 1 ORDER BY name",
        requires: &[
            ("tabAuto Email Report", "enabled"),
            ("tabAuto Email Report", "report"),
            ("tabAuto Email Report", "frequency"),
        ],
        karat: "scheduled report emails are not sent",
        anchor: ON_DEMAND,
        stubs: &["S-JOB-01"],
        ..BASE
    },
    Check {
        id: "DR-AU-04",
        class: Class::Permanent,
        title: "Active Automation Flow or Flow Trigger",
        sql: "SELECT name, CONCAT_WS(', ', 'Automation Flow', document_type) AS info FROM `tabAutomation Flow` \
              WHERE enabled = 1 UNION ALL SELECT name, CONCAT_WS(', ', 'Flow Trigger', target_doctype) \
              FROM `tabFlow Trigger` WHERE enabled = 1 ORDER BY 1",
        requires: &[
            ("tabAutomation Flow", "enabled"),
            ("tabAutomation Flow", "document_type"),
            ("tabFlow Trigger", "enabled"),
            ("tabFlow Trigger", "target_doctype"),
        ],
        karat: "never runs; saving documents of that DocType returns 501 NotImplementedError",
        anchor: "SPEC.md:73",
        stubs: &["S-DOC-08"],
        ..BASE
    },
    Check {
        id: "DR-AU-05",
        class: Class::Unsupported,
        title: "Site-defined User Type",
        sql: "SELECT name, role AS info FROM `tabUser Type` WHERE is_standard = 0 ORDER BY name",
        requires: &[("tabUser Type", "is_standard"), ("tabUser Type", "role")],
        karat: "saving any document returns 501 NotImplementedError; every login fails",
        anchor: ON_DEMAND,
        stubs: &["S-DOC-08"],
        ..BASE
    },
    Check {
        id: "DR-JOB-01",
        class: Class::Warning,
        title: "Scheduled Job Type that Karat does not run",
        sql: "SELECT j.method AS name, j.frequency AS info, j.server_script, j.scheduler_event, \
              s.name AS script_found FROM `tabScheduled Job Type` j \
              LEFT JOIN `tabServer Script` s ON s.name = j.server_script WHERE j.stopped = 0 ORDER BY j.method",
        requires: &[
            ("tabScheduled Job Type", "stopped"),
            ("tabScheduled Job Type", "method"),
            ("tabScheduled Job Type", "frequency"),
            ("tabScheduled Job Type", "server_script"),
            ("tabScheduled Job Type", "scheduler_event"),
            (SCRIPT, "name"),
        ],
        item: job_item,
        karat: "INFO: built-in Frappe job that the scheduler skips; WARNING: no handler in this binary, the job \
                fails",
        anchor: ON_DEMAND,
        stubs: &["S-JOB-01"],
        rule: Rule::Row(job_class),
    },
    Check {
        id: "DR-PR-01",
        class: Class::Warning,
        title: "Jinja Print Format or Print Format Builder",
        sql: "SELECT name, CONCAT_WS(', ', doc_type, IF(custom_format = 1, NULL, 'Print Format Builder')) AS info, \
              custom_format FROM `tabPrint Format` WHERE disabled = 0 \
              AND ((custom_format = 1 AND print_format_type = 'Jinja') \
              OR (custom_format = 0 AND raw_printing = 0 AND (TRIM(format_data) LIKE '[%' \
              OR (print_format_builder_beta = 1 AND (IFNULL(standard, '') != 'Yes' OR IFNULL(format_data, '') != ''))))) ORDER BY name",
        requires: &[
            ("tabPrint Format", "disabled"),
            ("tabPrint Format", "custom_format"),
            ("tabPrint Format", "print_format_type"),
            ("tabPrint Format", "doc_type"),
            ("tabPrint Format", "raw_printing"),
            ("tabPrint Format", "format_data"),
            ("tabPrint Format", "print_format_builder_beta"),
            ("tabPrint Format", "standard"),
        ],
        karat: "WARNING: the template runs in minijinja, and Python frappe.* APIs or filters outside Karat's list return \
                501; check the printed result. UNSUPPORTED: Print Format Builder formats are not printed (501)",
        anchor: "SPEC.md:72",
        stubs: &["S-DESK-10", "S-DESK-11"],
        rule: Rule::Row(print_class),
        ..BASE
    },
    Check {
        id: "DR-PR-02",
        class: Class::Unsupported,
        title: "Print Format raw printing",
        sql: "SELECT name, doc_type AS info FROM `tabPrint Format` \
              WHERE disabled = 0 AND raw_printing = 1 ORDER BY name",
        requires: &[
            ("tabPrint Format", "disabled"),
            ("tabPrint Format", "raw_printing"),
            ("tabPrint Format", "doc_type"),
        ],
        karat: "raw print commands are not produced",
        anchor: CORE_M6,
        ..BASE
    },
    Check {
        id: "DR-PR-03",
        class: Class::Warning,
        title: "Letter Head that uses Jinja",
        sql: "SELECT name, NULL AS info FROM `tabLetter Head` WHERE disabled = 0 \
              AND (CONCAT(IFNULL(content, ''), IFNULL(footer, '')) LIKE '%{{%' \
              OR CONCAT(IFNULL(content, ''), IFNULL(footer, '')) LIKE '%{\\%%') ORDER BY name",
        requires: &[
            ("tabLetter Head", "disabled"),
            ("tabLetter Head", "content"),
            ("tabLetter Head", "footer"),
        ],
        karat: SITE_TEMPLATE,
        anchor: "SPEC.md:72",
        stubs: &["S-DESK-10"],
        ..BASE
    },
    Check {
        id: "DR-PR-04",
        class: Class::Warning,
        title: "HTML field that uses Jinja",
        // As in meta: a Property Setter (Customize Form) overrides `options` and `print_hide` of a standard field. A
        // `print_hide` field is never rendered.
        sql: "SELECT CONCAT(f.parent, '.', f.fieldname) AS name, NULL AS info FROM `tabDocField` f \
              JOIN `tabDocType` d ON d.name = f.parent LEFT JOIN `tabModule Def` m ON m.name = d.module \
              LEFT JOIN `tabProperty Setter` o ON o.doc_type = f.parent AND o.field_name = f.fieldname \
              AND o.doctype_or_field = 'DocField' AND o.property = 'options' \
              LEFT JOIN `tabProperty Setter` h ON h.doc_type = f.parent AND h.field_name = f.fieldname \
              AND h.doctype_or_field = 'DocField' AND h.property = 'print_hide' \
              WHERE f.fieldtype = 'HTML' AND COALESCE(h.value, f.print_hide, 0) = 0 \
              AND (COALESCE(o.value, f.options) LIKE '%{{%' OR COALESCE(o.value, f.options) LIKE '%{\\%%') \
              AND NOT (d.custom = 0 AND IFNULL(m.app_name, '') = 'frappe' AND o.name IS NULL) \
              UNION SELECT CONCAT(dt, '.', fieldname), NULL FROM `tabCustom Field` \
              WHERE fieldtype = 'HTML' AND IFNULL(print_hide, 0) = 0 \
              AND (options LIKE '%{{%' OR options LIKE '%{\\%%') ORDER BY 1",
        requires: &[
            ("tabDocField", "options"),
            ("tabDocField", "print_hide"),
            ("tabCustom Field", "options"),
            ("tabCustom Field", "print_hide"),
            ("tabDocType", "custom"),
            ("tabModule Def", "app_name"),
            ("tabProperty Setter", "doctype_or_field"),
            ("tabProperty Setter", "property"),
            ("tabProperty Setter", "value"),
        ],
        karat: SITE_TEMPLATE,
        anchor: "SPEC.md:72",
        stubs: &["S-DESK-10"],
        ..BASE
    },
    Check {
        id: "DR-WWW-01",
        class: Class::Permanent,
        title: "Published site-defined Web Form",
        sql: "SELECT name, doc_type AS info FROM `tabWeb Form` \
              WHERE published = 1 AND is_standard = 0 ORDER BY name",
        requires: &[
            ("tabWeb Form", "published"),
            ("tabWeb Form", "is_standard"),
            ("tabWeb Form", "doc_type"),
        ],
        karat: "the web form is not served",
        anchor: "SPEC.md:74",
        ..BASE
    },
    Check {
        id: "DR-WWW-02",
        class: Class::Permanent,
        title: "Published Web Page",
        sql: "SELECT name, route AS info FROM `tabWeb Page` WHERE published = 1 ORDER BY name",
        requires: &[("tabWeb Page", "published"), ("tabWeb Page", "route")],
        karat: "the web page is not served",
        anchor: "SPEC.md:74",
        ..BASE
    },
    Check {
        id: "DR-WWW-03",
        class: Class::Permanent,
        title: "Site-defined Website Theme",
        sql: "SELECT name, NULL AS info FROM `tabWebsite Theme` WHERE custom = 1 ORDER BY name",
        requires: &[("tabWebsite Theme", "custom")],
        karat: "the web theme is not used",
        anchor: "SPEC.md:74",
        ..BASE
    },
    Check {
        id: "DR-DSH-01",
        class: Class::Unsupported,
        title: "Dashboard Chart or Number Card that calls Python",
        sql: "SELECT name, 'Dashboard Chart' AS info FROM `tabDashboard Chart` WHERE chart_type = 'Custom' \
              UNION ALL SELECT name, 'Number Card' FROM `tabNumber Card` WHERE type = 'Custom' ORDER BY 1",
        requires: &[
            ("tabDashboard Chart", "chart_type"),
            ("tabNumber Card", "type"),
        ],
        karat: "its data is not computed: its Python method does not exist",
        anchor: "SPEC.md:72",
        ..BASE
    },
    Check {
        id: "DR-M7-01",
        class: Class::M7,
        title: "Social login or OAuth provider",
        sql: "SELECT name, 'Social Login Key' AS info FROM `tabSocial Login Key` WHERE enable_social_login = 1 \
              UNION ALL SELECT app_name, 'OAuth Client' FROM `tabOAuth Client` ORDER BY 1",
        requires: &[
            ("tabSocial Login Key", "enable_social_login"),
            ("tabOAuth Client", "app_name"),
        ],
        karat: "login through another provider and OAuth tokens are not served",
        anchor: "SPEC.md:81",
        ..BASE
    },
    Check {
        id: "DR-M7-02",
        class: Class::M7,
        title: "LDAP or Google enabled",
        sql: "SELECT doctype AS name, NULL AS info FROM tabSingles WHERE value = '1' AND \
              ((doctype = 'LDAP Settings' AND field = 'enabled') OR (doctype = 'Google Settings' AND field = 'enable')) \
              ORDER BY doctype",
        requires: &[
            ("tabSingles", "doctype"),
            ("tabSingles", "field"),
            ("tabSingles", "value"),
        ],
        karat: "LDAP login and Google sync do not run",
        anchor: "SPEC.md:81",
        ..BASE
    },
    Check {
        id: "DR-M7-03",
        class: Class::M7,
        title: "Two-factor authentication is on",
        sql: "SELECT doctype AS name, NULL AS info FROM tabSingles \
              WHERE doctype = 'System Settings' AND field = 'enable_two_factor_auth' AND value = '1'",
        requires: &[
            ("tabSingles", "doctype"),
            ("tabSingles", "field"),
            ("tabSingles", "value"),
        ],
        karat: "login of users who must use 2FA returns 501 NotImplementedError",
        anchor: "SPEC.md:81",
        stubs: &["S-HTTP-24"],
        ..BASE
    },
    Check {
        id: "DR-M7-04",
        class: Class::M7,
        title: "Incoming Email Account",
        sql: "SELECT name, NULL AS info FROM `tabEmail Account` WHERE enable_incoming = 1 ORDER BY name",
        requires: &[("tabEmail Account", "enable_incoming")],
        karat: "incoming email is not fetched",
        anchor: "SPEC.md:81",
        stubs: &["S-JOB-01"],
        ..BASE
    },
    Check {
        id: "DR-M7-05",
        class: Class::M7,
        title: "Language other than en",
        sql: "SELECT value AS name, 'System Settings' AS info FROM tabSingles WHERE doctype = 'System Settings' \
              AND field = 'language' AND IFNULL(value, '') NOT IN ('', 'en') \
              UNION ALL SELECT language, CONCAT(COUNT(*), ' User') FROM tabUser \
              WHERE enabled = 1 AND IFNULL(language, '') NOT IN ('', 'en') GROUP BY language ORDER BY 1, 2",
        requires: &[
            ("tabSingles", "doctype"),
            ("tabSingles", "field"),
            ("tabSingles", "value"),
            ("tabUser", "language"),
            ("tabUser", "enabled"),
        ],
        karat: "Desk, printouts, and email stay in English, except text that has a Translation",
        anchor: "SPEC.md:80",
        stubs: &["S-DESK-07", "S-MISC-05"],
        ..BASE
    },
    Check {
        id: "DR-EM-01",
        title: "Outgoing Email Account",
        sql: "SELECT name, CONCAT_WS(', ', IF(service = 'Frappe Mail', 'Frappe Mail', NULL), \
              IF(auth_method = 'OAuth', 'OAuth', NULL), IF(append_emails_to_sent_folder = 1 AND enable_incoming = 1 \
              AND use_imap = 1, 'copy to the Sent folder', NULL)) AS info \
              FROM `tabEmail Account` WHERE enable_outgoing = 1 ORDER BY name",
        requires: &[
            ("tabEmail Account", "enable_outgoing"),
            ("tabEmail Account", "service"),
            ("tabEmail Account", "auth_method"),
            ("tabEmail Account", "append_emails_to_sent_folder"),
            ("tabEmail Account", "enable_incoming"),
            ("tabEmail Account", "use_imap"),
        ],
        karat: "M7: Frappe Mail and OAuth accounts cannot send, their email stays in the Email Queue; WARNING: email \
                is sent without a copy in the Sent folder; INFO: send a test email after moving",
        anchor: "SPEC.md:370 (FR-JOB-4)",
        stubs: &["S-DOC-25"],
        rule: Rule::Row(email_account_class),
        ..BASE
    },
    Check {
        id: "DR-CS-01",
        title: "Active Client Script",
        sql: "SELECT name, dt AS info FROM `tabClient Script` WHERE enabled = 1 ORDER BY name",
        requires: &[("tabClient Script", "enabled"), ("tabClient Script", "dt")],
        karat: "runs as is in the browser",
        anchor: "SPEC.md:33 (D8)",
        ..BASE
    },
    Check {
        id: "DR-AUTH-01",
        class: Class::Warning,
        title: "User with an unknown password hash format",
        sql: "SELECT name, NULL AS info FROM __Auth WHERE doctype = 'User' AND fieldname = 'password' \
              AND encrypted = 0 AND password NOT LIKE '$pbkdf2-sha256$%' AND password NOT LIKE '$argon2%' ORDER BY name",
        requires: &[
            ("__Auth", "doctype"),
            ("__Auth", "fieldname"),
            ("__Auth", "encrypted"),
            ("__Auth", "password"),
        ],
        karat: "that user cannot log in with a password until the password is reset",
        anchor: "SPEC.md:38 (D13)",
        ..BASE
    },
    Check {
        id: "DR-CFG-01",
        class: Class::Unsupported,
        title: "Database other than MariaDB",
        karat: "Karat only supports MariaDB",
        anchor: "SPEC.md:28 (D3)",
        rule: Rule::Facts(config_db_type),
        ..BASE
    },
    Check {
        id: "DR-CFG-02",
        class: Class::Warning,
        title: "Developer mode",
        karat: "do not use it in production: saving standard DocTypes and documents writes app files",
        anchor: "FR-CLI-10",
        rule: Rule::Facts(config_developer_mode),
        ..BASE
    },
    Check {
        id: "DR-CFG-03",
        class: Class::Warning,
        title: "encryption_key is missing although there are encrypted values",
        sql: "SELECT COUNT(*) AS name FROM __Auth WHERE encrypted = 1",
        requires: &[("__Auth", "encrypted")],
        karat: "stored passwords cannot be read; copy encryption_key from the original site to site_config.json",
        anchor: "SPEC.md:38 (D13)",
        rule: Rule::Facts(config_encryption_key),
        ..BASE
    },
    Check {
        id: "DR-CFG-04",
        class: Class::Warning,
        title: "redis_cache is not set in the config",
        karat: "set redis_cache in common_site_config.json; without it redis://127.0.0.1:13311 is used, which may \
                belong to another bench",
        anchor: "FR-CLI-10",
        rule: Rule::Facts(config_redis_cache),
        ..BASE
    },
    Check {
        id: "DR-CFG-05",
        class: Class::M7,
        title: "TLS to MariaDB",
        karat: "Karat does not connect to that site's database: TLS is not supported yet",
        anchor: "K-M6-24",
        stubs: &["S-MISC-07"],
        rule: Rule::Facts(config_db_ssl),
        ..BASE
    },
    Check {
        id: "DR-BUNDLE",
        class: Class::Warning,
        title: "Desk assets not found",
        karat: "Desk cannot be loaded; use a binary with an embedded bundle or set KARAT_ASSETS",
        anchor: "FR-CLI-15",
        rule: Rule::Facts(bundle),
        ..BASE
    },
];
