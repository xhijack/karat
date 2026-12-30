//! G12 audit (docs/m4/plan.md section 3.2 S16 "Audit G12" and section 4.3 condition 4b; gaps G12; ADR 0003 row
//! S-HTTP-02): every method `/api/method/<m>` that Desk calls on the oracle during the `@M4` Playwright specs
//! (`e2e/tests/data/oracle-methods.json`, recorded by `e2e/tests/helpers.ts:recordMethods` and summarised by
//! `e2e/scripts/aggregate-methods.mjs`) must be registered in the Karat method registry, built the way `karat serve`
//! does (`crates/karat-cli/src/lib.rs:registry`). A method that is not registered falls through to the D-4 path
//! S-HTTP-02 (`karat_http::pipeline::get_attr` -> `unported`), so an ordinary Desk user gets a 501.
//!
//! Resolution matches `frappe/handler.py:handle` and `execute_cmd`: `login` is handled by the session layer
//! (`LoginManager` in `frappe/auth.py:HTTPRequest`, `karat-auth` in Karat), other methods go through
//! `frappe.override_whitelisted_method` (the `override_whitelisted_methods` hook, `Registry::resolve_override`) and
//! then the registry (`Registry::get`, including aliases from the `globals()` of `frappe/handler.py` such as
//! `upload_file`, `logout`).
//!
//! Exceptions only through `e2e/tests/data/oracle-methods-anchored.tsv` (columns: method, kind, anchor, FR,
//! note), of three kinds:
//! - `spec`: a method owned by an FR above M4. Anchor `SPEC.md:<n>`; that SPEC line must contain the text of the FR
//!   column and an M5/M6/M7 milestone marker (`(M5)` or a table cell `| M5 |`). Passed on to the "Dihapus di" column of
//!   S-HTTP-02 through the handoff.
//! - `u4b`: a proposed named cost exception. Anchor = a stub ID that must be in the table "Pengecualian biaya bernama"
//!   of `docs/adr/0003-stub-m1-melewati-m4.md`.
//! - `g12-port`: an FR-DESK-1..6 method that still falls through to S-HTTP-02 and waits for the G12-port agent (after
//!   wave 4). Not an exception: with `KARAT_STUB_GATE` >= M4 (the G4 rehearsal, the S18 default) the test fails as long
//!   as any `g12-port` method is not registered yet; below M4 the list is only printed as "waiting for G12-port". A
//!   `g12-port` row whose method is already registered does not fail the test (it is printed as a leftover that G4 may
//!   delete), so the G12-port agent can turn the test green without editing the S16 file.
//!
//! A method that is neither registered nor in the TSV always fails, whatever the gate. A TSV row for a method that is
//! not in the recording fails too (stale TSV).
//!
//! M5 (docs/m5/plan.md section 3.2 S24 and 4.3): the second recording `e2e/tests/data/oracle-methods-m5.json` holds the
//! M5 admin Desk methods (Customize Form, User/Role/Role Permission, Scheduled Job Type, Error Log, timeline, bell
//! panel, the A7 sweep `desk-sweep-m5.spec.ts`) from the `@M5` spec run against OE (or the oracle with restore in the
//! G4 window). Both recordings are merged per method before the audit; [`ADMIN_M5`] must be in the M5 recording. From
//! `KARAT_STUB_GATE` >= M5 on, a `spec` anchor must be an FR of a milestone above the gate (M6/M7): an unregistered
//! method of an M5 FR can no longer be excepted.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_http::Registry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `karat serve` registry without extra Rust apps. Called directly, not replicated, so that this test always sees
/// the same registration as the binary.
fn registry() -> Registry {
    karat_cli::registry()
}

/// Milestone number from `KARAT_STUB_GATE` (`M4` -> 4); empty = no gate (0).
fn gate() -> u32 {
    let v = std::env::var("KARAT_STUB_GATE").unwrap_or_default();
    if v.is_empty() {
        return 0;
    }
    v.strip_prefix('M')
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("KARAT_STUB_GATE must have the form M<n>, not `{v}`"))
}

/// One method of the oracle recording.
#[derive(Debug)]
struct Recorded {
    method: String,
    users: Vec<String>,
    specs: Vec<String>,
}

/// The audited oracle recordings: `@M4` (ordinary Desk user, S16 M4) and `@M5` (admin Desk, S24 M5).
const RECORDINGS: [&str; 2] = [
    "e2e/tests/data/oracle-methods.json",
    "e2e/tests/data/oracle-methods-m5.json",
];

/// M5 admin Desk methods that must be in the `@M5` recording (proof that the recording covers the M5 admin screens, not
/// only the ordinary Desk user): Customize Form, Role Permission Manager, User, Scheduled Job Type, Error Log, bell
/// panel, mention, F12 Submission Queue, and the timeline actions of acceptance 4 (comment, assign, like, tag, mark all
/// as read; recorded on OE since the socket.io proxy `e2e/tests/helpers.ts:routeOeSocketIo`, as those steps wait for
/// realtime).
const ADMIN_M5: [&str; 17] = [
    "run_doc_method",
    "frappe.core.page.permission_manager.permission_manager.get_permissions",
    "frappe.core.page.permission_manager.permission_manager.update",
    "frappe.core.doctype.user.user.reset_password",
    "frappe.core.doctype.user.user.get_all_roles",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event",
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.skip_next_execution",
    "frappe.core.doctype.error_log.error_log.get_fingerprint_stats",
    "frappe.custom.doctype.customize_form.customize_form.get_orphaned_columns",
    "frappe.desk.doctype.notification_settings.notification_settings.set_seen_value",
    "frappe.desk.search.get_names_for_mentions",
    "frappe.core.doctype.submission_queue.submission_queue.get_latest_submissions",
    "frappe.desk.form.utils.add_comment",
    "frappe.desk.form.assign_to.add",
    "frappe.desk.like.toggle_like",
    "frappe.desk.doctype.tag.tag.add_tag",
    "frappe.desk.doctype.notification_log.notification_log.mark_all_as_read",
];

/// One recording file (`source`, `methods`); `count` is matched against the content.
fn recorded_file(rel: &str) -> (String, Vec<Recorded>) {
    let path = root().join(rel);
    let text = std::fs::read_to_string(&path).unwrap();
    let doc = karat_core::json::orjson_loads(&text).unwrap();
    let source = doc
        .get("source")
        .and_then(|s| s.as_str())
        .expect("source key")
        .to_owned();
    let methods = doc
        .get("methods")
        .and_then(|m| m.as_array())
        .expect("methods key");
    let count = doc
        .get("count")
        .and_then(|c| c.as_u64())
        .expect("count key");
    assert_eq!(
        count as usize,
        methods.len(),
        "count {} does not equal the content of methods",
        path.display()
    );
    let rec = methods
        .iter()
        .map(|m| {
            // The JSON value type is not named: karat-cli does not depend on serde_json directly.
            let strings = |key: &str| -> Vec<String> {
                m.get(key)
                    .and_then(|a| a.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            Recorded {
                method: m
                    .get("method")
                    .and_then(|s| s.as_str())
                    .expect("method")
                    .to_owned(),
                users: strings("users"),
                specs: strings("specs"),
            }
        })
        .collect();
    (source, rec)
}

/// All [`RECORDINGS`] merged per method (users and specs joined, sorted).
fn recorded() -> Vec<Recorded> {
    merge(RECORDINGS.iter().flat_map(|f| recorded_file(f).1))
}

fn merge(rec: impl IntoIterator<Item = Recorded>) -> Vec<Recorded> {
    let mut by: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> = BTreeMap::new();
    for r in rec {
        let e = by.entry(r.method).or_default();
        e.0.extend(r.users);
        e.1.extend(r.specs);
    }
    by.into_iter()
        .map(|(method, (users, specs))| Recorded {
            method,
            users: users.into_iter().collect(),
            specs: specs.into_iter().collect(),
        })
        .collect()
}

/// Kind of a row in `oracle-methods-anchored.tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Spec,
    U4b,
    G12Port,
}

#[derive(Debug)]
struct Anchored {
    method: String,
    kind: Kind,
    anchor: String,
    fr: String,
}

/// Parse the exception TSV: empty lines and lines starting with `#` are ignored; the header line `method\tkind\t...`
/// is skipped.
fn parse_anchored(text: &str) -> Result<Vec<Anchored>, String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.first() == Some(&"method") {
            continue;
        }
        if cells.len() != 5 || cells.iter().take(4).any(|c| c.trim().is_empty()) {
            return Err(format!(
                "line {}: must have 5 TAB columns (method, kind, anchor, FR, note): {line:?}",
                i + 1
            ));
        }
        let kind = match cells[1] {
            "spec" => Kind::Spec,
            "u4b" => Kind::U4b,
            "g12-port" => Kind::G12Port,
            other => {
                return Err(format!(
                    "line {}: kind {other:?} is not spec|u4b|g12-port",
                    i + 1
                ));
            }
        };
        if !seen.insert(cells[0].to_owned()) {
            return Err(format!("line {}: duplicate method {}", i + 1, cells[0]));
        }
        out.push(Anchored {
            method: cells[0].to_owned(),
            kind,
            anchor: cells[2].to_owned(),
            fr: cells[3].to_owned(),
        });
    }
    Ok(out)
}

/// Anchor `spec`: a `SPEC.md:<n>` whose line contains the FR text and a milestone marker above M4 and above the gate
/// (`gate` >= 5: only M6/M7, etc.).
fn check_spec_anchor(a: &Anchored, spec_lines: &[&str], gate: u32) -> Result<(), String> {
    let n: usize = a
        .anchor
        .strip_prefix("SPEC.md:")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("{}: anchor {:?} is not SPEC.md:<n>", a.method, a.anchor))?;
    let line = spec_lines
        .get(n.wrapping_sub(1))
        .ok_or_else(|| format!("{}: SPEC.md:{n} not found", a.method))?;
    if !line.contains(&a.fr) {
        return Err(format!(
            "{}: SPEC.md:{n} does not contain {:?}: {line:?}",
            a.method, a.fr
        ));
    }
    let min = gate.max(4) + 1;
    let above =
        (min..=7).any(|m| line.contains(&format!("(M{m}")) || line.contains(&format!("| M{m} |")));
    if !above {
        return Err(format!(
            "{}: SPEC.md:{n} is not an FR of M{min}-M7: {line:?}",
            a.method
        ));
    }
    Ok(())
}

/// Anchor `u4b`: a stub ID in the table "Pengecualian biaya bernama" of ADR 0003.
fn check_u4b_anchor(a: &Anchored, adr: &str) -> Result<(), String> {
    let section = adr
        .split("## Pengecualian biaya bernama")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .ok_or("ADR 0003 without section \"Pengecualian biaya bernama\"")?;
    let row = format!("| {} |", a.anchor);
    if section.lines().any(|l| l.starts_with(&row)) {
        Ok(())
    } else {
        Err(format!(
            "{}: {} is not in the table of named cost exceptions of ADR 0003",
            a.method, a.anchor
        ))
    }
}

/// Whether a method is registered along the path `frappe/handler.py:handle` -> `execute_cmd` (see the module
/// documentation).
fn registered(reg: &Registry, method: &str) -> bool {
    if method == "login" {
        // `handler.py:handle`: `if cmd == "login": return` (login is handled by LoginManager in the session layer).
        return reg.session().is_some();
    }
    reg.get(reg.resolve_override(method)).is_some()
}

/// Audit result: violations (always fail), the waiting list of G12-port methods not registered yet, and notes.
#[derive(Debug, Default)]
struct Audit {
    violations: Vec<String>,
    waiting: Vec<String>,
    notes: Vec<String>,
}

fn audit(
    reg: &Registry,
    rec: &[Recorded],
    anchored: &[Anchored],
    spec: &str,
    adr: &str,
    gate: u32,
) -> Audit {
    let spec_lines: Vec<&str> = spec.lines().collect();
    let by_method: BTreeMap<&str, &Anchored> =
        anchored.iter().map(|a| (a.method.as_str(), a)).collect();
    let recorded: BTreeSet<&str> = rec.iter().map(|r| r.method.as_str()).collect();
    let mut out = Audit::default();
    for a in anchored {
        if !recorded.contains(a.method.as_str()) {
            out.violations.push(format!(
                "{}: TSV row without a recording in oracle-methods.json/oracle-methods-m5.json (stale)",
                a.method
            ));
        }
        let checked = match a.kind {
            Kind::Spec => check_spec_anchor(a, &spec_lines, gate),
            Kind::U4b => check_u4b_anchor(a, adr),
            Kind::G12Port => {
                // Only the M4 acceptance FRs (FR-DESK-1..6, `SPEC.md:349-354`); FR-DESK-7..13 belong to M5/M6.
                let n =
                    a.fr.strip_prefix("FR-DESK-")
                        .and_then(|n| n.parse::<u32>().ok());
                if n.is_some_and(|n| (1..=6).contains(&n)) {
                    Ok(())
                } else {
                    Err(format!(
                        "{}: g12-port is only for FR-DESK-1..6, not {:?}",
                        a.method, a.fr
                    ))
                }
            }
        };
        if let Err(e) = checked {
            out.violations.push(e);
        }
    }
    for r in rec {
        let ok = registered(reg, &r.method);
        let who = format!("users {:?}, spec {:?}", r.users, r.specs);
        match (ok, by_method.get(r.method.as_str())) {
            (true, None) => {}
            (true, Some(a)) if a.kind == Kind::G12Port => out.notes.push(format!(
                "{}: already registered; G4 may delete the g12-port row",
                r.method
            )),
            (true, Some(a)) => out.violations.push(format!(
                "{}: registered in the Karat registry but still excluded ({:?} {}); delete its row",
                r.method, a.kind, a.anchor
            )),
            (false, None) => out.violations.push(format!(
                "{}: not registered in the Karat registry (falls through to S-HTTP-02) and not excluded; {who}",
                r.method
            )),
            (false, Some(a)) if a.kind == Kind::G12Port => {
                out.waiting.push(format!("{} ({}; {who})", r.method, a.fr))
            }
            (false, Some(a)) => out.notes.push(format!("{}: excluded {:?} {}", r.method, a.kind, a.anchor)),
        }
    }
    out
}

/// Reality: methods in the oracle recording are registered or validly excepted; the G12-port waiting list is strict
/// from the M4 gate on.
#[test]
fn oracle_methods_registered_in_karat_registry() {
    let reg = registry();
    let rec = recorded();
    assert!(!rec.is_empty(), "the recording of oracle methods is empty");
    let tsv =
        std::fs::read_to_string(root().join("e2e/tests/data/oracle-methods-anchored.tsv")).unwrap();
    let anchored = parse_anchored(&tsv).unwrap();
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let adr = std::fs::read_to_string(root().join("docs/adr/0003-stub-m1-melewati-m4.md")).unwrap();
    let g = gate();
    let a = audit(&reg, &rec, &anchored, &spec, &adr, g);
    for n in &a.notes {
        eprintln!("oracle_methods: {n}");
    }
    if !a.waiting.is_empty() {
        eprintln!(
            "oracle_methods: waiting for G12-port ({} methods): {}",
            a.waiting.len(),
            a.waiting.join("; ")
        );
    }
    assert!(
        a.violations.is_empty(),
        "G12 audit failed:\n{}",
        a.violations.join("\n")
    );
    assert!(
        g < 4 || a.waiting.is_empty(),
        "KARAT_STUB_GATE=M{g}: {} FR-DESK-1..6 methods still fall through to S-HTTP-02 (waiting for G12-port): {}",
        a.waiting.len(),
        a.waiting.join("; ")
    );
}

/// The `@M5` recording (S24): its source is the `@M5` spec run, it contains the M5 admin Desk methods [`ADMIN_M5`], and
/// every one of those admin methods is registered in the Karat registry (not an exception).
#[test]
fn m5_recording_contains_desk_admin_methods() {
    let (source, recording) = recorded_file(RECORDINGS[1]);
    assert!(
        source.contains("@M5"),
        "source of the M5 recording: {source:?}"
    );
    let methods: BTreeSet<&str> = recording.iter().map(|r| r.method.as_str()).collect();
    let missing: Vec<&str> = ADMIN_M5
        .iter()
        .copied()
        .filter(|m| !methods.contains(m))
        .collect();
    assert!(
        missing.is_empty(),
        "recording {} without M5 admin methods: {missing:?}",
        RECORDINGS[1]
    );
    let reg = registry();
    let unregistered: Vec<&str> = ADMIN_M5
        .iter()
        .copied()
        .filter(|m| !registered(&reg, m))
        .collect();
    assert!(
        unregistered.is_empty(),
        "M5 admin methods not registered: {unregistered:?}"
    );
    // Merging: a method in both recordings appears once with the joined users/specs.
    let merged = merge(rec(&["frappe.ping"]).into_iter().chain([Recorded {
        method: "frappe.ping".into(),
        users: vec!["Administrator".into()],
        specs: vec!["desk-sweep-m5.spec.ts".into()],
    }]));
    assert_eq!(merged.len(), 1);
    assert_eq!(
        merged[0].users,
        ["Administrator", "user_limited@example.com"]
    );
    assert_eq!(merged[0].specs, ["desk-sweep-m5.spec.ts"]);
}

fn reg_with(methods: &[&str]) -> Registry {
    let reg = registry();
    for m in methods {
        assert!(reg.get(m).is_none(), "{m} already exists");
    }
    reg
}

fn rec(methods: &[&str]) -> Vec<Recorded> {
    methods
        .iter()
        .map(|m| Recorded {
            method: (*m).to_owned(),
            users: vec!["user_limited@example.com".into()],
            specs: vec![],
        })
        .collect()
}

const TEST_SPEC: &str =
    "a\n- **FR-X-1** sesuatu (M6)\n- **FR-DESK-4** list (M4)\n| M5 | User | **FR-Y-2** |\n";
const TEST_ADR: &str = "# x\n## Pengecualian biaya bernama\n\n| ID | Isi |\n| --- | --- |\n| S-DESK-03 | Excel |\n\n## Akibat\n| S-ZZZ-01 | bukan tabel ini |\n";

/// Fake registry and exceptions: every audit path passes/fails according to the module's rules.
#[test]
fn fake_registry_audit() {
    let reg = reg_with(&[
        "karat.uji.tidak_ada",
        "karat.uji.spec",
        "karat.uji.u4b",
        "karat.uji.wait_for",
    ]);
    // Registered methods (frappe.ping built into karat-http, alias `upload_file`, login through the session layer) pass
    // without the TSV.
    let a = audit(
        &reg,
        &rec(&["frappe.ping", "upload_file", "login"]),
        &[],
        TEST_SPEC,
        TEST_ADR,
        4,
    );
    assert!(a.violations.is_empty() && a.waiting.is_empty(), "{a:?}");

    // Not registered and not in the TSV: fails.
    let a = audit(
        &reg,
        &rec(&["karat.uji.tidak_ada"]),
        &[],
        TEST_SPEC,
        TEST_ADR,
        4,
    );
    assert_eq!(a.violations.len(), 1, "{a:?}");
    assert!(a.violations[0].contains("S-HTTP-02"));

    let tsv = "method\tkind\tanchor\tFR\tnote\n\
        karat.uji.spec\tspec\tSPEC.md:2\t**FR-X-1**\tc\n\
        karat.uji.u4b\tu4b\tS-DESK-03\t-\tc\n\
        karat.uji.wait_for\tg12-port\tFR-DESK-4\tFR-DESK-4\tc\n";
    let anchored = parse_anchored(tsv).unwrap();
    let r = rec(&["karat.uji.spec", "karat.uji.u4b", "karat.uji.wait_for"]);
    let a = audit(&reg, &r, &anchored, TEST_SPEC, TEST_ADR, 4);
    assert!(a.violations.is_empty(), "{a:?}");
    assert_eq!(a.waiting.len(), 1, "{a:?}");
    assert!(a.waiting[0].starts_with("karat.uji.wait_for"));

    // SPEC anchor on an M4 line, an FR that is not on the line, a U4b ID outside the table, g12-port that is not
    // FR-DESK: fail.
    for (bad, frag) in [
        (
            "karat.uji.spec\tspec\tSPEC.md:3\t**FR-DESK-4**\tc\n",
            "is not an FR of M5-M7",
        ),
        (
            "karat.uji.spec\tspec\tSPEC.md:2\t**FR-Z-9**\tc\n",
            "does not contain",
        ),
        (
            "karat.uji.spec\tspec\tSPEC.md:99\t**FR-X-1**\tc\n",
            "not found",
        ),
        (
            "karat.uji.spec\tu4b\tS-ZZZ-01\t-\tc\n",
            "is not in the table",
        ),
        (
            "karat.uji.spec\tg12-port\tx\tFR-API-6\tc\n",
            "only for FR-DESK",
        ),
        (
            "karat.uji.spec\tg12-port\tx\tFR-DESK-7\tc\n",
            "only for FR-DESK",
        ),
    ] {
        let anchored = parse_anchored(bad).unwrap();
        let a = audit(
            &reg,
            &rec(&["karat.uji.spec"]),
            &anchored,
            TEST_SPEC,
            TEST_ADR,
            4,
        );
        assert!(
            a.violations.iter().any(|v| v.contains(frag)),
            "{bad:?} -> {a:?}"
        );
    }
    // A cell of the controller table (`| M5 |`) is valid as a milestone marker.
    let anchored = parse_anchored("karat.uji.spec\tspec\tSPEC.md:4\t**FR-Y-2**\tc\n").unwrap();
    assert!(
        audit(
            &reg,
            &rec(&["karat.uji.spec"]),
            &anchored,
            TEST_SPEC,
            TEST_ADR,
            4
        )
        .violations
        .is_empty()
    );

    // Gate >= M5 (S24): an M5 FR anchor no longer excepts; M6 is valid up to the M5 gate and fails at the M6 gate.
    let r = rec(&["karat.uji.spec"]);
    let m5 = parse_anchored("karat.uji.spec\tspec\tSPEC.md:4\t**FR-Y-2**\tc\n").unwrap();
    let m6 = parse_anchored("karat.uji.spec\tspec\tSPEC.md:2\t**FR-X-1**\tc\n").unwrap();
    for (anchored, gate, ok) in [
        (&m5, 0, true),
        (&m5, 4, true),
        (&m5, 5, false),
        (&m6, 5, true),
        (&m6, 6, false),
    ] {
        let a = audit(&reg, &r, anchored, TEST_SPEC, TEST_ADR, gate);
        assert_eq!(a.violations.is_empty(), ok, "gate M{gate}: {a:?}");
        if !ok {
            assert!(
                a.violations.iter().any(|v| v.contains("is not an FR of M")),
                "{a:?}"
            );
        }
    }

    // A stale TSV row (no recording) and a registered method that is still excepted: fail. A g12-port row that is
    // already registered is only a note (the G12-port agent does not have to edit the TSV).
    let a = audit(
        &reg,
        &rec(&["frappe.ping"]),
        &parse_anchored("frappe.ping\tu4b\tS-DESK-03\t-\tc\n").unwrap(),
        TEST_SPEC,
        TEST_ADR,
        4,
    );
    assert!(
        a.violations.iter().any(|v| v.contains("still excluded")),
        "{a:?}"
    );
    let a = audit(
        &reg,
        &rec(&["frappe.ping"]),
        &parse_anchored("frappe.ping\tg12-port\tx\tFR-DESK-1\tc\n").unwrap(),
        TEST_SPEC,
        TEST_ADR,
        4,
    );
    assert!(
        a.violations.is_empty() && a.waiting.is_empty() && a.notes.len() == 1,
        "{a:?}"
    );
    let a = audit(
        &reg,
        &[],
        &parse_anchored("karat.uji.spec\tspec\tSPEC.md:2\t**FR-X-1**\tc\n").unwrap(),
        TEST_SPEC,
        TEST_ADR,
        4,
    );
    assert!(a.violations.iter().any(|v| v.contains("stale")), "{a:?}");

    // TSV format: missing column, unknown kind, duplicate method.
    assert!(parse_anchored("a\tspec\tx\n").is_err());
    assert!(parse_anchored("a\tlain\tx\ty\tz\n").is_err());
    assert!(parse_anchored("a\tu4b\tx\ty\tz\na\tu4b\tx\ty\tz\n").is_err());
}

/// The `override_whitelisted_methods` override is also resolved before the registry (`handler.py:execute_cmd`).
#[test]
fn override_resolved_before_registry() {
    let mut reg = registry();
    reg.override_whitelisted_method("karat.uji.lama", "frappe.ping");
    assert!(registered(&reg, "karat.uji.lama"));
    assert!(!registered(&reg, "karat.uji.lain"));
}
