//! Configuration that blocks every login, including Administrator (K-M6-14).
//!
//! Login and logout write an Activity Log, so anything that makes Karat reject an Activity Log insert also rejects
//! both (`karat_doc::activity_log::precheck_authentication_log`). A Notification on User blocks login by itself
//! (`karat_auth::login`, S-AUTH-09).
//!
//! The conditions for being active come from [`GUARD_SQL`], the query the guard itself uses, so that doctor cannot
//! drift away from it.

use super::checks::text;
use super::{Columns, SiteReport};
use karat_core::{Tx, Value};
use karat_doc::guard::{GUARD_SQL, Source};
use karat_doc::server_script::{self, EVENT_MAP};

/// The DocType that every login and logout writes.
pub(super) const ACTIVITY_LOG: &str = "Activity Log";

/// Events run by the Activity Log insert (`karat_doc::activity_log::add_authentication_log`). Scripts of other events,
/// e.g. `Before Delete`, do not touch login.
const INSERT_EVENTS: [&str; 5] = [
    "before_insert",
    "before_validate",
    "validate",
    "after_insert",
    "on_update",
];

/// Server Script is not in [`GUARD_SQL`]: its gate is per event (`karat_doc::server_script::doc_event_gate`).
const SERVER_SCRIPT: &str = "`tabServer Script` WHERE `disabled` = 0 AND `script_type` = 'DocType Event' \
     AND `reference_doctype` = ? AND `doctype_event` IN (?, ?, ?, ?, ?)";

/// A Workflow only blocks saves if it has a part that is not ported yet (`karat_doc::workflow::WorkflowDef::unported`,
/// S-DOC-24): the [`GUARD_SQL`] condition plus the DR-EV-04 condition.
const WORKFLOW: &str = "`tabWorkflow` WHERE `is_active` = 1 AND `document_type` = ? AND (\
     EXISTS (SELECT 1 FROM `tabWorkflow Transition` t WHERE t.parent = `tabWorkflow`.name \
     AND t.parenttype = 'Workflow' AND IFNULL(t.`condition`, '') <> '') \
     OR EXISTS (SELECT 1 FROM `tabWorkflow Document State` s WHERE s.parent = `tabWorkflow`.name \
     AND s.parenttype = 'Workflow' AND ((s.evaluate_as_expression = 1 AND IFNULL(s.update_field, '') <> '' \
     AND IFNULL(s.update_value, '') <> '') OR (`tabWorkflow`.send_email_alert = 1 AND s.send_email = 1))))";

/// One configuration document that blocks login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginBlocker {
    /// Its configuration DocType, e.g. `Server Script`.
    pub kind: &'static str,
    /// The DocType whose save is rejected at login: `Activity Log` or `User`.
    pub target: &'static str,
    pub name: String,
    /// Code of the check that reports the same configuration.
    pub check: &'static str,
}

/// Check code for one source of the save guard.
pub(super) fn check_id(source: Source) -> &'static str {
    match source {
        Source::Notification => "DR-NOTIF",
        Source::Webhook => "DR-EV-02",
        Source::AutomationFlow | Source::FlowTrigger => "DR-AU-04",
        Source::AssignmentRule => "DR-EV-03",
        Source::MilestoneTracker => "DR-AU-02",
        Source::Workflow => "DR-EV-04",
        Source::UserType => "DR-AU-05",
    }
}

/// Table and active condition of one kind of configuration, and the DocType it blocks.
pub(super) struct Gate {
    pub kind: &'static str,
    pub target: &'static str,
    pub check: &'static str,
    /// `` `tabX` WHERE `<switch>` = <active> ... ``.
    pub condition: &'static str,
}

/// The [`GUARD_SQL`] part for `source`, without `SELECT` and `LIMIT 1`.
fn guard_condition(source: Source) -> Option<&'static str> {
    GUARD_SQL
        .split(" UNION ALL ")
        .find(|part| part.split('\'').nth(1) == Some(source.as_str()))
        .and_then(|part| part.split_once(" FROM "))
        .and_then(|(_, rest)| rest.strip_suffix(" LIMIT 1)"))
}

pub(super) fn gates() -> Vec<Gate> {
    let guard = |source: Source, target| {
        guard_condition(source).map(|condition| Gate {
            kind: source.as_str(),
            target,
            check: check_id(source),
            condition: if source == Source::Workflow {
                WORKFLOW
            } else {
                condition
            },
        })
    };
    std::iter::once(Gate {
        kind: server_script::DOCTYPE,
        target: ACTIVITY_LOG,
        check: "DR-SS-01",
        condition: SERVER_SCRIPT,
    })
    .chain(
        Source::ALL
            .into_iter()
            .filter_map(|source| guard(source, ACTIVITY_LOG)),
    )
    .chain(guard(Source::Notification, "User"))
    .collect()
}

/// Content of [`SiteReport::login_blockers`]. A missing table means the feature is not there.
pub(super) async fn read(db: &mut Tx, columns: &Columns, out: &mut SiteReport) {
    let events = INSERT_EVENTS.iter().filter_map(|event| {
        let found = EVENT_MAP.iter().find(|(method, _)| method == event);
        found.map(|(_, label)| Value::from(*label))
    });
    let events: Vec<Value> = events.collect();
    for gate in gates() {
        if !columns.has_table(&format!("tab{}", gate.kind)) {
            continue;
        }
        // Parameters: the blocked DocType, then (only Server Script) the event. A User Type applies to all DocTypes.
        let mut params = vec![Value::from(gate.target)];
        params.extend(events.iter().cloned());
        params.truncate(gate.condition.matches('?').count());
        let query = format!("SELECT `name` FROM {} ORDER BY `name`", gate.condition);
        match karat_db::sql(db, &query, &params).await {
            Ok(rows) => out
                .login_blockers
                .extend(rows.iter().map(|row| LoginBlocker {
                    kind: gate.kind,
                    target: gate.target,
                    name: text(row, "name"),
                    check: gate.check,
                })),
            Err(e) => out.errors.push(format!("login blocker {}: {e}", gate.kind)),
        }
    }
}

/// SQL that turns off the configuration of kind `kind` named `names`: the switch in its active condition is flipped.
/// `None` for User Type: marking it as standard does open login, but it also lifts the role and module restrictions of
/// its users.
pub(super) fn switch_off<'a>(kind: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    if kind == Source::UserType.as_str() {
        return None;
    }
    let gate = gates().into_iter().find(|g| g.kind == kind)?;
    let (table, rest) = gate.condition.split_once(" WHERE ")?;
    let (switch, active) = rest.split_once(" = ")?;
    let off = u8::from(active.starts_with('0'));
    let names: Vec<String> = names.map(sql_name).collect();
    Some(format!(
        "UPDATE {table} SET {switch} = {off} WHERE `name` IN ({});",
        names.join(", ")
    ))
}

/// Names as SQL literals of printable ASCII only. Other names are written in hexadecimal: MariaDB would read a terminal
/// escape as plain text, and non-ASCII bytes depend on the client charset; both make the `UPDATE` match zero
/// rows without an error. A literal `_utf8mb4 0x...` is compared with the collation of its column.
fn sql_name(name: &str) -> String {
    if name.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return crate::mariadb::sql_str(name);
    }
    let hex: Vec<String> = name.bytes().map(|b| format!("{b:02X}")).collect();
    format!("_utf8mb4 0x{}", hex.concat())
}
