#![allow(clippy::unwrap_used)]

use super::codes::CODES;
use super::login::{ACTIVITY_LOG, check_id, gates, switch_off};
use super::*;
use karat_doc::guard::Source;
use serde_json::{Value as Json, json};

fn check(id: &str) -> &'static Check {
    CHECKS.iter().find(|c| c.id == id).unwrap()
}

fn row(cols: &[(&str, Value)]) -> Row {
    cols.iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn conf(v: Json) -> SiteConfig {
    let Json::Object(m) = v else { unreachable!() };
    SiteConfig(m)
}

/// R0B-5: `CODES` and `CHECKS` hold the same codes, without duplicates. `diagnose` loops over the whole of `CHECKS`;
/// that all of them run and can find something is proven by `doctor_acceptance4.rs`.
#[test]
fn codes_and_checks_match() {
    let ids: Vec<&str> = CHECKS.iter().map(|c| c.id).collect();
    assert_eq!(ids, CODES);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
}

/// Every check is complete, only reads, and names a stub row that still exists in `docs/stubs.md`. If this test fails
/// because a stub row was deleted, the configuration is now supported: update the check or lower its class.
#[test]
fn checks_content() {
    let stubs =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/stubs.md"))
            .unwrap();
    for c in CHECKS {
        assert!(!c.title.is_empty() && !c.karat.is_empty() && !c.anchor.is_empty());
        assert_eq!(c.sql.is_empty(), c.requires.is_empty(), "{}", c.id);
        assert!(c.sql.is_empty() || c.sql.starts_with("SELECT "), "{}", c.id);
        assert!(!c.sql.contains(';'), "{}", c.id);
        if c.sql.is_empty() {
            assert!(matches!(c.rule, Rule::Facts(_)), "{}", c.id);
        }
        for (table, _) in c.requires {
            assert!(c.sql.contains(table), "{}: {table}", c.id);
        }
        for id in c.stubs {
            assert!(stubs.contains(&format!("\n| {id} |")), "{}: {id}", c.id);
        }
    }
}

/// Doctor reports every configuration that blocks document saves (`karat_doc::guard`).
#[test]
fn save_guards_are_reported() {
    for source in Source::ALL {
        let id = check_id(source);
        let c = check(id);
        assert!(c.class.blocks(), "{id}");
        assert!(
            c.sql.contains(&format!("`tab{}`", source.as_str())),
            "{id}: {}",
            source.as_str()
        );
    }
}

/// Login blockers (K-M6-14): Server Script, every `GUARD_SQL` source on Activity Log, and Notification on User.
/// The conditions are cut out of `GUARD_SQL`; if its form changes, this test fails instead of the report being empty.
#[test]
fn login_blockers_from_guard() {
    let gates = gates();
    let found: Vec<(&str, &str)> = gates.iter().map(|g| (g.kind, g.target)).collect();
    let mut expected = vec![("Server Script", ACTIVITY_LOG)];
    expected.extend(Source::ALL.map(|s| (s.as_str(), ACTIVITY_LOG)));
    expected.push(("Notification", "User"));
    assert_eq!(found, expected);
    for g in &gates {
        assert!(CODES.contains(&g.check), "{}", g.check);
        let table = format!("`tab{}` WHERE ", g.kind);
        assert!(g.condition.starts_with(&table), "{}", g.condition);
        let params = match g.kind {
            "Server Script" => 6,
            "User Type" => 0,
            _ => 1,
        };
        assert_eq!(g.condition.matches('?').count(), params, "{}", g.condition);
        if g.kind != "Server Script" {
            // A Workflow only blocks if it has a part that is not ported yet: the condition is the same as DR-EV-04.
            let (guard, extra) = match g.condition.split_once(" AND (EXISTS ") {
                Some((guard, extra)) => (guard, Some(extra)),
                None => (g.condition, None),
            };
            assert_eq!(extra.is_some(), g.kind == "Workflow");
            if let Some(extra) = extra {
                assert!(check("DR-EV-04").sql.contains(extra), "{extra}");
            }
            let part = format!(" FROM {guard} LIMIT 1)");
            assert!(karat_doc::guard::GUARD_SQL.contains(&part), "{part}");
        }
    }
    let off = |kind: &str| switch_off(kind, ["a"].into_iter()).unwrap();
    for (kind, switch) in [
        ("Server Script", "`disabled` = 1"),
        ("Notification", "`enabled` = 0"),
        ("Webhook", "`enabled` = 0"),
        ("Automation Flow", "`enabled` = 0"),
        ("Assignment Rule", "`disabled` = 1"),
        ("Milestone Tracker", "`disabled` = 1"),
        ("Workflow", "`is_active` = 0"),
        ("Flow Trigger", "`enabled` = 0"),
    ] {
        assert_eq!(
            off(kind),
            format!("UPDATE `tab{kind}` SET {switch} WHERE `name` IN ('a');")
        );
    }
    // No advice loosens permissions.
    assert_eq!(switch_off("User Type", ["a"].into_iter()), None);
    // Names outside printable ASCII become hexadecimal literals.
    assert_eq!(
        switch_off("Webhook", ["it's", "log\u{200f}", "b\n"].into_iter()).unwrap(),
        "UPDATE `tabWebhook` SET `enabled` = 0 WHERE `name` IN ('it\\'s', _utf8mb4 0x6C6F67E2808F, _utf8mb4 0x620A);"
    );
}

/// A site with `db_ssl_*` is not connected (K-M6-24): an M7 finding, not an error, so exit 3. Port 1 would answer with
/// a connection error if doctor tried anyway.
#[tokio::test]
async fn tls_is_not_connected() {
    use clap::Parser;
    let sites = std::env::temp_dir().join(format!("karat-doctor-tls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&sites);
    let write = |site: &str, conf: Json| {
        let dir = sites.join(site);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("site_config.json"), conf.to_string()).unwrap();
    };
    let base = json!({"db_name": "x", "db_password": "x", "db_host": "127.0.0.1", "db_port": 1});
    let args = ["karat", "--sites", sites.to_str().unwrap(), "doctor"];
    let opts = crate::Cli::try_parse_from(args).unwrap().global;
    for (key, value) in [
        ("db_ssl_ca", "/ca.pem"),
        ("db_ssl_cert", "/cert.pem"),
        ("db_ssl_key", "/key.pem"),
    ] {
        let mut conf = base.clone();
        conf[key] = json!(value);
        write("tls.localhost", conf);
        let r = diagnose(&opts, "tls.localhost").await.unwrap();
        let f = r.findings.iter().find(|f| f.id == "DR-CFG-05").unwrap();
        assert_eq!(
            (f.class, f.items.as_slice()),
            (Class::M7, &[format!("{key} is set")][..])
        );
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.skipped.len(), 1);
        assert!(!r.checked.contains(&"DR-SS-01"));
        assert_eq!(exit_code(&[("tls.localhost".to_owned(), Ok(r))]), 3);
    }
    // An empty key does not ask for TLS.
    let Rule::Facts(tls) = check("DR-CFG-05").rule else {
        unreachable!()
    };
    let facts = Facts {
        conf: conf(json!({"db_ssl_ca": "", "db_ssl_cert": null})),
        ..Facts::default()
    };
    assert!(tls(&facts, &[]).is_empty());
    std::fs::remove_dir_all(&sites).unwrap();
}

fn report(classes: &[Class], errors: usize) -> (String, Result<SiteReport, CliError>) {
    let r = SiteReport {
        site: "a.localhost".into(),
        findings: classes
            .iter()
            .map(|class| Finding {
                id: "DR-SS-01",
                class: *class,
                count: 1,
                items: vec!["x".into()],
            })
            .collect(),
        errors: vec!["DR-SS-02: column missing".into(); errors],
        ..SiteReport::default()
    };
    (r.site.clone(), Ok(r))
}

/// 1 > 3 > 0; `Warning` and `Info` do not raise the code.
#[test]
fn exit_codes() {
    let fail = || {
        (
            "b.localhost".to_owned(),
            Err(CliError::Db("putus".to_owned())),
        )
    };
    assert_eq!(exit_code(&[]), 0);
    assert_eq!(exit_code(&[report(&[], 0)]), 0);
    assert_eq!(exit_code(&[report(&[Class::Warning, Class::Info], 0)]), 0);
    for class in [Class::Unsupported, Class::Permanent, Class::M7] {
        assert_eq!(exit_code(&[report(&[class], 0), report(&[], 0)]), 3);
        assert_eq!(exit_code(&[report(&[class], 0), fail()]), 1);
        assert_eq!(exit_code(&[report(&[class], 1)]), 1);
    }
    assert_eq!(exit_code(&[report(&[], 0), fail()]), 1);
    assert_eq!(exit_code(&[report(&[], 1), report(&[Class::M7], 0)]), 1);
}

/// DR-SS-00: Frappe only reads `common_site_config.json`.
#[test]
fn flag_server_script() {
    let Rule::Facts(f) = check("DR-SS-00").rule else {
        unreachable!()
    };
    let classes = |facts: &Facts, rows: &[Row]| -> Vec<Class> {
        f(facts, rows).into_iter().map(|(c, _)| c).collect()
    };
    let common = |v: Json| Facts {
        common: conf(v),
        ..Facts::default()
    };
    assert!(classes(&Facts::default(), &[]).is_empty());
    for on in [json!(1), json!(true), json!("1")] {
        let facts = common(json!({"server_script_enabled": on}));
        assert_eq!(classes(&facts, &[]), [Class::Unsupported]);
    }
    for off in [json!(0), json!(false), json!(null)] {
        let facts = common(json!({"server_script_enabled": off}));
        assert!(classes(&facts, &[]).is_empty());
    }
    let site = Facts {
        site_flag: true,
        ..Facts::default()
    };
    assert_eq!(classes(&site, &[]), [Class::Info]);
    let off = f(&Facts::default(), &[row(&[("name", "a".into())])]);
    assert_eq!(off, [(Class::Info, "1 disabled Server Script".to_owned())]);
}

#[test]
fn app_and_job() {
    let facts = Facts {
        installed: vec!["frappe".into(), "erpnext".into()],
        binary_apps: vec!["frappe".into()],
        jobs: HashSet::from(["app.job".to_owned()]),
        ..Facts::default()
    };
    let Rule::Facts(apps) = check("DR-APP-01").rule else {
        unreachable!()
    };
    let rows = [
        row(&[("name", "frappe".into()), ("info", "16.63.1".into())]),
        row(&[("name", "erpnext".into()), ("info", "16.0.0".into())]),
        row(&[("name", "hrms".into()), ("info", Value::Null)]),
    ];
    assert_eq!(
        apps(&facts, &rows),
        [
            (Class::Unsupported, "erpnext (16.0.0)".to_owned()),
            (
                Class::Info,
                "hrms: already removed and does not close the site, only its row in Installed Applications is left".to_owned()
            )
        ]
    );

    let Rule::Row(job) = check("DR-JOB-01").rule else {
        unreachable!()
    };
    let sjt = |method: &str, script: &str, found: &str, event: &str| {
        job(
            &facts,
            &row(&[
                ("name", method.into()),
                ("server_script", script.into()),
                ("script_found", found.into()),
                ("scheduler_event", event.into()),
            ]),
        )
    };
    let pull = "frappe.email.doctype.email_account.email_account.pull";
    assert_eq!(sjt(pull, "", "", ""), Some(Class::Info));
    assert_eq!(sjt("frappe.deferred_insert.save_to_db", "", "", ""), None);
    assert_eq!(sjt("app.job", "", "", ""), None);
    assert_eq!(sjt("erpnext.job", "", "", ""), Some(Class::Warning));
    assert_eq!(sjt("x", "skrip", "skrip", ""), None);
    assert_eq!(sjt("x", "skrip", "", ""), Some(Class::Warning));
    assert_eq!(sjt("erpnext.job", "", "", "ev"), None);

    let Rule::Row(account) = check("DR-EM-01").rule else {
        unreachable!()
    };
    for (info, class) in [
        ("", Class::Info),
        ("copy to the Sent folder", Class::Warning),
        ("OAuth, copy to the Sent folder", Class::M7),
        ("Frappe Mail", Class::M7),
    ] {
        assert_eq!(account(&facts, &row(&[("info", info.into())])), Some(class));
    }
}

/// The Activity Log warning comes before all other parts, and names from the DB cannot fake a line.
#[test]
fn report_text() {
    let clean = report(&[], 0);
    let (site, result) = report(&[Class::Unsupported, Class::Info], 1);
    let mut r = result.unwrap();
    let blocker = |kind, target, name: &str, check| LoginBlocker {
        kind,
        target,
        name: name.to_owned(),
        check,
    };
    r.login_blockers = vec![
        blocker("Server Script", ACTIVITY_LOG, "log it's", "DR-SS-01"),
        blocker(
            "Server Script",
            ACTIVITY_LOG,
            "b\n[INFO] palsu\u{1b}[2J",
            "DR-SS-01",
        ),
        blocker("User Type", ACTIVITY_LOG, "Kasir", "DR-AU-05"),
        blocker("Notification", "User", "sapa", "DR-NOTIF"),
    ];
    r.scheduler.workers_online = Some(5);
    r.findings[0].count = 12;
    r.findings[0].items = (0..12).map(|i| format!("skrip-{i}")).collect();
    r.skipped = vec!["DR-AU-02: table tabMilestone Tracker does not exist".into()];
    let results = [
        clean,
        (site, Ok(r)),
        (
            "b.localhost".to_owned(),
            Err(CliError::Db("putus".to_owned())),
        ),
    ];
    let t = super::report::text(&results, false);
    assert!(
        t.starts_with(
            "WARNING a.localhost: every login will fail, and logout does not end the session.\n    Causes:\n    \
             - Server Script active on Activity Log (DR-SS-01): log it's, b\\u{a}[INFO] palsu\\u{1b}[2J\n    \
             - site-defined User Type (DR-AU-05): Kasir\n    \
             - Notification active on User (DR-NOTIF): sapa\n"
        ),
        "{t}"
    );
    for sql in [
        "UPDATE `tabServer Script` SET `disabled` = 1 WHERE `name` IN ('log it\\'s', _utf8mb4 \
         0x620A5B494E464F5D2070616C73751B5B324A);",
        "UPDATE `tabNotification` SET `enabled` = 0 WHERE `name` IN ('sapa');",
    ] {
        assert!(t.contains(&format!("\n        {sql}\n")), "{sql}\n{t}");
    }
    assert!(t.contains("karat --site a.localhost clear-cache"));
    assert!(!t.contains("tabUser Type"), "{t}");
    assert!(t.contains(
        "\n    Karat does not support a site-defined User Type yet, and login keeps failing"
    ));
    assert!(t.contains("\nWorkers online: 5\n"));
    assert!(t.contains("\nWorkers online: unknown (not read)\n"));
    assert!(!t.contains('\u{1b}'));
    assert!(!t.lines().any(|l| l.starts_with("[INFO] palsu")));
    assert!(t.contains("(12): skrip-0; "));
    assert!(t.contains("skrip-9; and 2 more (--verbose)\n"), "{t}");
    assert!(t.contains("\nSkipped DR-AU-02: table tabMilestone Tracker does not exist\n"));
    assert!(t.contains("\nERROR DR-SS-02: column missing\n"));
    assert!(
        t.contains("\nSummary: 12 UNSUPPORTED, 0 PERMANENT, 0 M7, 0 WARNING, 1 INFO, 1 ERROR\n")
    );
    assert!(t.contains("-----Karat: b.localhost-----\nERROR putus\n"));
    assert!(super::report::text(&results, true).contains("skrip-11"));

    // Only User Type: a warning without SQL.
    let (site, result) = report(&[], 0);
    let mut r = result.unwrap();
    r.login_blockers = vec![blocker("User Type", ACTIVITY_LOG, "Kasir", "DR-AU-05")];
    let only = [(site, Ok(r))];
    for out in [
        super::report::text(&only, false),
        super::report::json(&only, 0),
    ] {
        assert!(out.contains("(DR-AU-05): Kasir"), "{out}");
        assert!(out.contains("keep using Frappe for this site."), "{out}");
        assert!(
            !out.contains("UPDATE") && !out.contains("db-console"),
            "{out}"
        );
    }

    // Only Notification on User: logout still works.
    let (site, result) = report(&[], 0);
    let mut r = result.unwrap();
    r.login_blockers = vec![blocker("Notification", "User", "sapa", "DR-NOTIF")];
    assert!(
        super::report::text(&[(site, Ok(r))], false)
            .starts_with("WARNING a.localhost: every login will fail.\n")
    );

    let doc: Json = serde_json::from_str(&super::report::json(&results, 1)).unwrap();
    assert_eq!(doc["exit_code"], 1);
    assert_eq!(doc["sites"][0]["login_blockers"], json!([]));
    assert_eq!(doc["sites"][0]["alarms"], json!([]));
    assert_eq!(
        doc["sites"][1]["login_blockers"][2],
        json!({"doctype": "User Type", "on": "Activity Log", "name": "Kasir", "check": "DR-AU-05"})
    );
    assert_eq!(doc["sites"][1]["alarms"].as_array().unwrap().len(), 1);
    assert_eq!(doc["sites"][1]["scheduler"]["workers_online"], 5);
    let f = &doc["sites"][1]["findings"][0];
    assert_eq!(
        (&f["id"], &f["class"]),
        (&json!("DR-SS-01"), &json!("UNSUPPORTED"))
    );
    assert_eq!(f["items"].as_array().unwrap().len(), 12);
    assert_eq!(
        doc["sites"][2],
        json!({"site": "b.localhost", "error": "putus"})
    );
}
