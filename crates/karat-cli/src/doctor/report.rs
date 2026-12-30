//! Output of `karat doctor`: text and JSON.

use super::checks::CHECKS;
use super::login::{self, ACTIVITY_LOG};
use super::{Check, Class, LoginBlocker, SiteReport};
use crate::CliError;
use crate::mariadb::shlex_quote;
use serde_json::{Value as Json, json};
use std::fmt::Write;

/// Items per finding in the text output without `--verbose`.
const MAX_ITEMS: usize = 10;

type Results = [(String, Result<SiteReport, CliError>)];

fn check(id: &str) -> Option<&'static Check> {
    CHECKS.iter().find(|c| c.id == id)
}

/// Names from the DB on one line: control characters are escaped so that they cannot fake a report line or send
/// commands to the terminal.
fn line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        // Also text direction overrides (bidi), which are not control characters in Unicode.
        if c.is_control()
            || matches!(c, '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// The K-M6-14 warning: everything that blocks login, and how to recover per kind.
fn login_alarm(site: &str, blockers: &[LoginBlocker]) -> String {
    let user_type = karat_doc::guard::Source::UserType.as_str();
    let logout = if blockers.iter().any(|b| b.target == ACTIVITY_LOG) {
        ", and logout does not end the session"
    } else {
        ""
    };
    let mut out = format!(
        "WARNING {}: every login will fail{logout}.\n    Causes:\n",
        line(site)
    );
    let groups = || blockers.chunk_by(|a, b| (a.kind, a.target) == (b.kind, b.target));
    for group in groups() {
        let [first, ..] = group else { continue };
        let what = if first.kind == user_type {
            format!("site-defined {user_type}")
        } else {
            format!("{} active on {}", first.kind, first.target)
        };
        let names: Vec<String> = group.iter().map(|b| line(&b.name)).collect();
        let _ = writeln!(out, "    - {what} ({}): {}", first.check, names.join(", "));
    }
    let sql: Vec<String> = groups()
        .filter_map(|group| {
            let names = group.iter().map(|b| b.name.as_str());
            login::switch_off(group.first()?.kind, names)
        })
        .collect();
    if !sql.is_empty() {
        let site_arg = shlex_quote(site);
        let _ = writeln!(
            out,
            "    Recover in one of these ways:\n    \
             - before moving to Karat: disable it in Frappe;\n    \
             - in Karat: run this SQL through `karat --site {site_arg} db-console`,\n        {}\n      \
             then `karat --site {site_arg} clear-cache`. Without clear-cache a running server keeps refusing \
             logins.",
            sql.join("\n        ")
        );
    }
    if blockers.iter().any(|b| b.kind == user_type) {
        let _ = writeln!(
            out,
            "    Karat does not support a site-defined {user_type} yet, and login keeps failing while one exists. In Frappe, \
             move its users to the standard type you actually want and then delete that {user_type}, or keep using \
             Frappe for this site."
        );
    }
    out
}

pub(super) fn text(results: &Results, verbose: bool) -> String {
    let mut out = String::new();
    for (site, r) in results {
        if let Ok(r) = r
            && !r.login_blockers.is_empty()
        {
            let _ = writeln!(out, "{}", login_alarm(site, &r.login_blockers));
        }
    }
    for (site, result) in results {
        match result {
            Ok(r) => site_text(&mut out, r, verbose),
            Err(e) => {
                let _ = writeln!(
                    out,
                    "-----Karat: {}-----\nERROR {}\n",
                    line(site),
                    line(&e.to_string())
                );
            }
        }
    }
    out
}

fn site_text(out: &mut String, r: &SiteReport, verbose: bool) {
    let site = line(&r.site);
    // Order and text of `frappe/utils/doctor.py:doctor`.
    let s = &r.scheduler;
    let _ = writeln!(out, "-----Checking scheduler status-----");
    for (on, what) in [
        (s.disabled, "Scheduler disabled for"),
        (s.maintenance_mode, "Maintenance mode on for"),
        (s.paused, "Scheduler paused for"),
        (s.inactive(), "Scheduler inactive for"),
    ] {
        if on {
            let _ = writeln!(out, "{what} {site}");
        }
    }
    let _ = match s.workers_online {
        Some(n) => writeln!(out, "Workers online: {n}"),
        None => writeln!(
            out,
            "Workers online: unknown ({})",
            line(s.error.as_deref().unwrap_or("not read"))
        ),
    };
    let _ = writeln!(out, "-----{site} Jobs-----");
    for q in &s.queues {
        let _ = writeln!(
            out,
            "Queue: {}\nNumber of Jobs:  {}\nMethods:",
            q.name, q.count
        );
        for (method, n) in &q.methods {
            let _ = writeln!(out, "{} : {n}", line(method));
        }
        out.push_str("------------\n");
    }

    let _ = writeln!(out, "-----Karat: {site}-----");
    let mut totals = [0usize; Class::ALL.len()];
    for f in &r.findings {
        if let Some(i) = Class::ALL.iter().position(|c| *c == f.class) {
            totals[i] += f.count;
        }
        let shown = if verbose { f.items.len() } else { MAX_ITEMS };
        let mut items: Vec<String> = f.items.iter().take(shown).map(|i| line(i)).collect();
        if f.items.len() > shown {
            items.push(format!(
                "and {} more (--verbose)",
                f.items.len() - items.len()
            ));
        }
        let c = check(f.id);
        let _ = writeln!(
            out,
            "[{}] {} {} ({}): {}",
            f.class.as_str(),
            f.id,
            c.map_or("", |c| c.title),
            f.count,
            items.join("; ")
        );
        if let Some(c) = c.filter(|c| !c.karat.is_empty()) {
            let _ = writeln!(out, "    Karat: {} [{}]", c.karat, c.anchor);
        }
    }
    for s in &r.skipped {
        let _ = writeln!(out, "Skipped {}", line(s));
    }
    for e in &r.errors {
        let _ = writeln!(out, "ERROR {}", line(e));
    }
    let parts: Vec<String> = Class::ALL
        .iter()
        .zip(totals)
        .map(|(c, n)| format!("{n} {}", c.as_str()))
        .collect();
    let _ = writeln!(
        out,
        "Summary: {}, {} ERROR\n",
        parts.join(", "),
        r.errors.len()
    );
}

pub(super) fn json(results: &Results, code: i32) -> String {
    let sites: Vec<Json> = results
        .iter()
        .map(|(site, result)| match result {
            Ok(r) => site_json(r),
            Err(e) => json!({"site": site, "error": e.to_string()}),
        })
        .collect();
    let doc = json!({
        "karat": env!("CARGO_PKG_VERSION"),
        "exit_code": code,
        "sites": sites,
    });
    format!("{doc:#}\n")
}

fn site_json(r: &SiteReport) -> Json {
    let findings: Vec<Json> = r
        .findings
        .iter()
        .map(|f| {
            let c = check(f.id);
            json!({
                "id": f.id,
                "class": f.class.as_str(),
                "title": c.map(|c| c.title),
                "count": f.count,
                "items": f.items,
                "karat": c.map(|c| c.karat),
                "anchor": c.map(|c| c.anchor),
                "stubs": c.map(|c| c.stubs),
            })
        })
        .collect();
    let s = &r.scheduler;
    let queues: Vec<Json> = s
        .queues
        .iter()
        .map(|q| json!({"queue": q.name, "count": q.count, "methods": q.methods}))
        .collect();
    let blockers: Vec<Json> = r
        .login_blockers
        .iter()
        .map(|b| json!({"doctype": b.kind, "on": b.target, "name": b.name, "check": b.check}))
        .collect();
    json!({
        "site": r.site,
        "login_blockers": blockers,
        "alarms": if r.login_blockers.is_empty() {
            Vec::new()
        } else {
            vec![login_alarm(&r.site, &r.login_blockers)]
        },
        "scheduler": {
            "disabled": s.disabled,
            "maintenance_mode": s.maintenance_mode,
            "paused": s.paused,
            "inactive": s.inactive(),
            "workers_online": s.workers_online,
            "queues": queues,
            "error": s.error,
        },
        "findings": findings,
        "skipped": r.skipped,
        "errors": r.errors,
    })
}
