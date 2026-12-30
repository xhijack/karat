#!/usr/bin/env python3
"""Statistics of Karat's local CI from target/ci/history.tsv (docs/m5/plan.md stage S3, M5-D4 W7, docs/m5/ci.md 7.8).

Usage (run it with `python3 -I`):

  scripts/report/ci-stats.py [--history target/ci/history.tsv] [--ci-dir target/ci] [--milestone M5] [--full-only]
                             [--since STAMP] [--until STAMP] [--last N] [--budget S] [--add S] [--json FILE]
  scripts/report/ci-stats.py acceptance --map scripts/ci-acceptance-map.tsv [--report FILE.json --target karat|oracle
                             [--mode gated|report]] [--log FILE]... [--only N]...
  scripts/report/ci-stats.py server-latency --a KARAT_A.log --b KARAT_B.log [--write REGEX] [--probe REGEX]
                             [--limit-ms 2000] [--json FILE]
  scripts/report/ci-stats.py midnight --part full|self-check|oracle-vs-karat --now EPOCH [--history FILE]
                             [--margin S] [--milestone Mx]
  scripts/report/ci-stats.py time-limit --stage STAGE|run [--front] [--history FILE] [--milestone Mx]
  scripts/report/ci-stats.py acceptance-m6 --map scripts/ci-acceptance-map-m6.tsv --logdir DIR --steps "STAGE ..."
  scripts/report/ci-stats.py slow-tests --log rust.log --list "crate:test ..." [--limit S]
  scripts/report/ci-stats.py classes [--logdir target/ci/STAMP]... [--scenarios scenarios] [--json FILE]
  scripts/report/ci-stats.py projection [--new CLASS=N,...] [--logdir target/ci/STAMP]... [--history FILE]
                             [--milestone Mx] [--e2e-oracle S] [--json FILE]
  scripts/report/ci-stats.py equivalence --a LOG --b LOG
  scripts/report/ci-stats.py schedule-oe --list FILE --lane NAME=SUMMARY.tsv... [--self SUMMARY.tsv]...
                             [--live SUMMARY.tsv]...
  scripts/report/ci-stats.py --self-test

Rows that history.tsv got before the scripts became English are mapped to the English words when the file is loaded
(scripts/report/history-words.tsv, see Words); the verdict lines of old difftest logs go through the same table.

Main report (Markdown to stdout): number of runs per gate milestone (the `gate` rows of history.tsv), passed/failed
per stage, median/max duration per stage and per stage part (`difftest:self-check`, `prepare:e2e-karat`, ...),
duration of the scenario bodies per directory (`dir` in `<stamp>/difftest-summary.tsv` for oracle vs Karat and in
`<stamp>/difftest-self-summary.tsv` for the self-check), and the total wall time of `full` runs against the gate
budget (M5-D4: judged against the longest run, not the average): 45 minutes (K-GATE2-12) by default, 55 minutes for
the M5 gate (K-M5-60, user decision 19 Dec 2026, option C of ADR 0009). The gate of the budget = `--milestone` if
given, otherwise the milestone of the last selected `full` run; `--budget` overrides it. The total wall time comes from
the `total` row (ci.sh since M5 S3); for older runs it is estimated from the stage durations with the pairs of
`pair_of` in ci.sh (a background stage counts from the start of its pair, so the total = the sum of the maximum of each
group). `--add` adds planned seconds (new scenarios) to the projection.

Subcommand `acceptance` (data for section 11 of the M5 report): lines `acceptance:<n><TAB><result><TAB><metric>` from
the map `scripts/ci-acceptance-map.tsv` (`<n><TAB>spec|log<TAB><source><TAB><note>`). Kind `spec`: the result of the
spec's tests in the Playwright JSON report (`E2E_JSON_REPORT`), p50/max latency from the `eventually` annotations
(`<label>\\t<ms>`). Kind `log`: the line `acceptance:<n>\\t<ok|FAILED>\\t<metric>` that a test prints (S20 acceptance
3, S22 acceptance 5) in the stage log. The result is `missing` if the source does not appear in the report/log (the
spec or test is not written yet); for an acceptance item with several specs, one missing spec of the map is enough
(G1B-1). `skipped` if there is a spec of the map with all its tests skipped (e.g. `requireRestoredRun` on the live
oracle); `FAILED` wins over both. `--only N` limits the output to certain acceptance items (the rust stage only
acceptance 3, the backup-rt stage only acceptance 5).

Subcommand `server-latency` (kind log, M5-D11 e, handoff-s18 section 2): the latency of acceptance 2 from server-side
timestamps, read from the JSON logs of the `karat serve` processes A and B (the NFR-4 `request` span lines of
`crates/karat-http/src/lib.rs: trace_request`: `timestamp` is taken after the response, so after the commit; start of
the request = `timestamp - duration_ms`). For every write request on A with status 200 (`--write`, default
`permission_manager.add/update/remove/reset` and `savedocs`) and every user of B that requests the probe (`--probe`,
default `/api/resource/KT Restricted`) before and after that write: the last status of the B probe before the end of the
A request, then the B probes that start after it, up to the next write on A. Latency = start of the first B probe with
a changed status minus the end of the A request; B probes in between that still have the old status count as `stale`.
Writes that do not change the probe status (other writes) or have no probe after them are only printed. Last line
`server-latency<TAB><ok|FAILED><TAB><metric>`; FAILED if any latency > `--limit-ms` (default 2,000,
`eventually(2000 ms)` M5-D2 item 2). The numbers are authoritative only in the gate window or in a CI run without stage
agents (M5-D11 e).

Subcommand `time-limit` (K-M5-82 c): the hard time limit of the background stages of `scripts/ci.sh` (`bg_limit`), with
`--front` of the foreground stages, with `--stage run` of the whole run (M6-D4), printed as
`time-limit<TAB><seconds><TAB><details>`; the rules are in the comments of BG_LIMIT_* below.

M6 subcommands (S4, docs/m6/ci.md 7.2-7.3):
- `acceptance-m6`: M6 acceptance results from the logs and reports of the steps of one run (map format in
  acceptance_m6).
- `slow-tests`: integration test targets that exceed --limit (5 s) but are not in the list of heavy tests O11.
- `classes`: cost per scenario class (YAML attributes) from the verdict lines `=> PASSED (<n> s)` of the difftest logs.
- `projection`: duration of `ci full` with the M6 topology from the history and the cost per class, plus planned
  scenarios.
- `equivalence`: O9 equivalence, the verdict per step of two self-check logs (OE vs live oracle). Status 1 if they differ.
- `schedule-oe` (R0B-3): every `oracle: oe` scenario runs in exactly one OE lane. Status 1 if not.

No dependency outside the standard library; no embedded local values (paths come from arguments, K-M5-2).
"""

import argparse
import datetime
import functools
import json
import math
import os
import re
import statistics
import sys
import tempfile

BUDGET = 2700  # 45 minutes (K-GATE2-12, M5-D4): gates without their own budget in BUDGETS
# Budget per gate milestone. K-M5-60 (user decision 19 Dec 2026, option C docs/adr/0009-oracle-kedua-self-check-o6.md):
# every M5 gate run (the G4 rehearsal and the three closing runs of S26b) has 55 minutes, judged against the longest
# run; the other M5-D4 rules (including the informative WARN threshold) stay. M6: still 55 minutes with O9 (U2, K-M6-3);
# the reserve of 90 minutes only if G1/G2 decides so.
BUDGETS = {"M5": 3300, "M6": 3300}
WARN = 2520  # 42 minutes: O2b/ADR O6 threshold (M5-D4)
# Pairs of foreground stage -> background steps, in the order of scripts/ci.sh: pair_of (all lanes joined).
PAIRS = {
    "difftest": ("self-check e2e-karat desk-newsite desk-demo-app newsite backup-rt scenarios-oe app newsite-oe "
                 "rust-db rust-cli build release scaffold").split(),
    "rust": ["e2e-oracle"],
}
FULL_CORE = {"oracle", "rust", "e2e-oracle", "audit", "difftest", "e2e-karat"}
SECS = re.compile(r"^(\d+(?:\.\d+)?)s$")


def secs(v):
    m = SECS.match(v or "")
    return float(m.group(1)) if m else None


class Words:
    """Words of old history rows and their English form (history-words.tsv; the format is in its header)."""

    def __init__(self, path):
        pairs = {"key": {}, "value": {}}
        try:
            with open(path, encoding="utf-8") as f:
                for line in f:
                    if line.strip() and not line.startswith("#"):
                        kind, old, new = line.rstrip("\n").split("\t")
                        pairs[kind][old] = new
        except FileNotFoundError:
            pass  # a copy of this script without the table reads English rows only; --self-test requires the table
        self.key = self._mapper(pairs["key"], r"(?:^|(?<=:)|(?=:))(?:%s)(?:$|(?=:)|(?<=:))")
        self.value = self._mapper(pairs["value"], r"\b(?:%s)\b")

    @staticmethod
    def _mapper(table, form):
        if not table:
            return lambda text: text
        rx = re.compile(form % "|".join(re.escape(old) for old in sorted(table, key=len, reverse=True)))
        return lambda text: rx.sub(lambda m: table[m.group(0)], text)


@functools.lru_cache(maxsize=None)
def words():
    return Words(os.path.join(os.path.dirname(os.path.abspath(__file__)), "history-words.tsv"))


def english_result(line):
    """A log line without its newline; result lines (`acceptance...`, `  => ...`) go through Words, for old logs."""
    line = line.rstrip("\n")
    return words().value(line) if line.startswith(("acceptance", "  => ")) else line


def read_history(path):
    w = words()
    runs = {}
    order = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            cols = line.rstrip("\n").split("\t")
            if len(cols) < 5:
                continue
            stamp, rev, name, result, dur = cols[:5]
            name, result = w.key(name), w.value(result)
            if stamp not in runs:
                runs[stamp] = {"stamp": stamp, "rev": rev, "milestone": None, "stages": None, "lines": []}
                order.append(stamp)
            r = runs[stamp]
            if name == "gate":
                parts = result.split()
                r["milestone"] = parts[0] if parts else None
                r["stages"] = parts[1:]
            else:
                r["lines"].append((name, result, dur))
    return [runs[s] for s in order]


def stage_results(run):
    """Rows of top-level stages (names without `:`) -> (result, seconds)."""
    out = {}
    for name, result, dur in run["lines"]:
        if ":" in name or name == "total":
            continue
        out[name] = (result, secs(dur))
    return out


def run_total(run):
    for name, result, dur in run["lines"]:
        if name == "total":
            return secs(dur), "total"
    st = stage_results(run)
    stages = run["stages"] or list(st)
    total = 0.0
    i = 0
    while i < len(stages):
        s = stages[i]
        # Regardless of order: the lanes were arranged differently in old runs (`newsite` used to come after `rust-db`).
        j = i + 1
        while j < len(stages) and stages[j] in PAIRS.get(s, []):
            j += 1
        group = stages[i:j]
        vals = [st.get(g, (None, None))[1] for g in group]
        if any(v is None for v in vals):
            return None, "incomplete"
        total += max(vals)
        i = j
    return total, "estimate"


def is_full(run):
    return run["stages"] is not None and FULL_CORE.issubset(set(run["stages"]))


def run_ok(run):
    """All stages `ok`, with or without details (`schedule-oe` writes `ok 15 scenarios ...`); an `empty` step (an M6
    lane without content yet) does not fail the run, but it is no evidence of a pass."""
    res = [r.split(" ", 1)[0] for r, _ in stage_results(run).values()]
    return "ok" in res and all(r in ("ok", "empty") for r in res)


def dir_durations(ci_dir, stamp, name):
    path = os.path.join(ci_dir, stamp, name)
    out = {}
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                cols = line.rstrip("\n").split("\t")
                if len(cols) >= 3 and cols[0] == "dir":
                    try:
                        out[cols[1]] = float(cols[2])
                    except ValueError:
                        pass
    except OSError:
        pass
    return out


def med_max(vals):
    vals = [v for v in vals if v is not None]
    if not vals:
        return None, None, 0
    return statistics.median(vals), max(vals), len(vals)


def fmt(v):
    return "-" if v is None else f"{v:.1f}"


def select(runs, a):
    out = []
    for r in runs:
        if a.milestone and r["milestone"] != a.milestone:
            continue
        if a.since and r["stamp"] < a.since:
            continue
        if a.until and r["stamp"] > a.until:
            continue
        if a.full_only and not is_full(r):
            continue
        out.append(r)
    if a.last:
        out = out[-a.last :]
    return out


def budget_for(milestone):
    """Wall time budget (s) of a `full` run for the gate milestone `M<n>` (BUDGETS, default BUDGET)."""
    return BUDGETS.get(milestone or "", BUDGET)


def resolve_budget(a, runs):
    """(budget, reference milestone): `--budget` if given; otherwise according to `--milestone`, or to the milestone of
    the last selected `full` run (K-M5-60: runs of the M5 gate are judged against 55 minutes)."""
    ref = a.milestone or next((r["milestone"] for r in reversed(runs) if is_full(r)), None)
    if a.budget is not None:
        return a.budget, ref
    return float(budget_for(ref)), ref


def report(a):
    runs = select(read_history(a.history), a)
    a.budget, budget_ms = resolve_budget(a, runs)
    data = {"runs": len(runs), "per_milestone": {}, "stages": {}, "parts": {}, "dirs": {}, "totals": []}
    lines = [f"# CI statistics ({len(runs)} runs selected from {a.history})", ""]
    lines += ["## Runs per gate milestone", "", "| Milestone | Runs | Full | Passed | Failed |", "| --- | --- | --- | --- | --- |"]
    per = {}
    for r in runs:
        m = r["milestone"] or "?"
        p = per.setdefault(m, [0, 0, 0, 0])
        p[0] += 1
        p[1] += is_full(r)
        p[2] += run_ok(r)
        p[3] += not run_ok(r)
    for m, (n, full, ok, bad) in sorted(per.items()):
        lines.append(f"| {m} | {n} | {full} | {ok} | {bad} |")
        data["per_milestone"][m] = {"runs": n, "full": full, "ok": ok, "failed": bad}
    lines += ["", "## Stages", "", "| Stage | Passed | Failed | Median (s) | Max (s) |", "| --- | --- | --- | --- | --- |"]
    stage_vals = {}
    part_vals = {}
    for r in runs:
        for name, result, dur in r["lines"]:
            if name == "total":
                continue
            target = part_vals if ":" in name else stage_vals
            e = target.setdefault(name, {"ok": 0, "bad": 0, "secs": []})
            if result.split()[0] in ("ok",) or ":" in name:
                e["ok"] += result.split()[0] == "ok"
            if result.startswith("FAILED"):
                e["bad"] += 1
            e["secs"].append(secs(dur))
    for name, e in sorted(stage_vals.items()):
        md, mx, _ = med_max(e["secs"])
        lines.append(f"| {name} | {e['ok']} | {e['bad']} | {fmt(md)} | {fmt(mx)} |")
        data["stages"][name] = {"ok": e["ok"], "failed": e["bad"], "median": md, "max": mx}
    timed = {k: v for k, v in part_vals.items() if any(s is not None for s in v["secs"])}
    if timed:
        lines += ["", "## Stage parts (with a duration)", "", "| Part | n | Median (s) | Max (s) |", "| --- | --- | --- | --- |"]
        for name, e in sorted(timed.items()):
            md, mx, n = med_max(e["secs"])
            lines.append(f"| {name} | {n} | {fmt(md)} | {fmt(mx)} |")
            data["parts"][name] = {"n": n, "median": md, "max": mx}
    dirs = {}
    for r in runs:
        for label, fname in (("self", "difftest-self-summary.tsv"), ("ovk", "difftest-summary.tsv")):
            for d, v in dir_durations(a.ci_dir, r["stamp"], fname).items():
                dirs.setdefault(d, {"self": [], "ovk": []})[label].append(v)
    if dirs:
        lines += ["", "## Duration of scenario bodies per directory (s)", "",
                  "| Directory | self median | self max | ovk median | ovk max |", "| --- | --- | --- | --- | --- |"]
        for d, v in sorted(dirs.items(), key=lambda kv: -(max(kv[1]["ovk"] or [0]) + max(kv[1]["self"] or [0]))):
            sm, sx, _ = med_max(v["self"])
            om, ox, _ = med_max(v["ovk"])
            lines.append(f"| {d} | {fmt(sm)} | {fmt(sx)} | {fmt(om)} | {fmt(ox)} |")
            data["dirs"][d] = {"self_median": sm, "self_max": sx, "ovk_median": om, "ovk_max": ox}
    lines += ["", f"## Total wall time of `full` runs against the budget of {a.budget:.0f} s ({a.budget / 60:.0f} minutes, gate "
              f"{budget_ms or '?'})", ""]
    totals = []
    for r in runs:
        if not is_full(r):
            continue
        t, how = run_total(r)
        if t is None:
            continue
        totals.append(t)
        data["totals"].append({"stamp": r["stamp"], "rev": r["rev"], "seconds": t, "source": how, "ok": run_ok(r)})
        lines.append(f"- {r['stamp']} {r['rev']}: {t:.0f} s ({t / 60:.1f} minutes, {how}, {'passed' if run_ok(r) else 'FAILED'})")
    if totals:
        md, mx, n = med_max(totals)
        proj = mx + a.add
        data["projection"] = {"median": md, "max": mx, "add": a.add, "projected": proj, "budget": a.budget,
                              "budget_milestone": budget_ms, "within": proj <= a.budget}
        lines += ["", f"Median {md:.0f} s, max {mx:.0f} s of {n} runs; projection = max + {a.add:.0f} = {proj:.0f} s "
                  f"({proj / 60:.1f} minutes): {'within' if proj <= a.budget else 'OVER'} the budget, "
                  f"{a.budget - proj:.0f} s left" + (" (above the 42-minute mark of M5-D4)" if proj > WARN else "")]
    else:
        lines.append("No complete `full` run is selected.")
    print("\n".join(lines))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    return 0


def read_map(path):
    rows = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            cols = line.rstrip("\n").split("\t")
            if len(cols) < 3 or cols[1] not in ("spec", "log") or not cols[0].isdigit():
                raise SystemExit(f"ci-stats: invalid map line: {line.rstrip()}")
            rows.append((int(cols[0]), cols[1], cols[2]))
    return rows


def walk_specs(report):
    """(spec file, result status, annotations) per test of a Playwright JSON report."""
    out = []

    def suite(s, file_hint):
        f = s.get("file") or file_hint
        for spec in s.get("specs", []):
            sf = spec.get("file") or f
            for t in spec.get("tests", []):
                results = t.get("results", [])
                status = t.get("status") or (results[-1].get("status") if results else None)
                ann = list(t.get("annotations", []))
                for r in results:
                    ann += r.get("annotations", [])
                out.append((os.path.basename(sf or ""), status, ann))
        for c in s.get("suites", []):
            suite(c, f)

    for s in report.get("suites", []):
        suite(s, None)
    return out


def acceptance(a):
    rows = read_map(a.map)
    tests = []
    if a.report:
        try:
            with open(a.report, encoding="utf-8") as f:
                tests = walk_specs(json.load(f))
        except (OSError, ValueError) as e:
            print(f"ci-stats: cannot read the report {a.report}: {e}", file=sys.stderr)
    logged = {}
    for path in a.log or []:
        try:
            with open(path, encoding="utf-8", errors="replace") as f:
                for line in f:
                    m = re.match(r"^acceptance:(\d+)\t(ok|FAILED)\t?(.*)$", english_result(line))
                    if m:
                        logged.setdefault(int(m.group(1)), []).append((m.group(2), m.group(3)))
        except OSError:
            pass
    out = []
    only = set(a.only or [])
    for n in sorted({r[0] for r in rows}):
        if only and n not in only:
            continue
        specs = [src for k, kind, src in rows if k == n and kind == "spec"]
        logs = [src for k, kind, src in rows if k == n and kind == "log"]
        if specs and a.report:
            mine = [t for t in tests if t[0] in specs]
            if not mine:
                out.append((n, "missing", f"{a.target}: spec {','.join(specs)} is not in the report"))
            else:
                bad = [t for t in mine if t[1] not in ("expected", "skipped", "passed")]
                skipped = sum(1 for t in mine if t[1] == "skipped")
                # G1B-1 (review G1): every spec of the map must appear in the report with at least one test that really
                # ran. A missing spec gives `missing`, a spec with all tests skipped gives `skipped` (neither is `ok`);
                # a failed test is still `FAILED`.
                missing = [s for s in specs if not any(t[0] == s for t in mine)]
                all_skipped = [
                    s for s in specs if s not in missing and all(t[1] == "skipped" for t in mine if t[0] == s)
                ]
                lat = []
                for _, _, ann in mine:
                    for x in ann:
                        if x.get("type") == "eventually":
                            parts = str(x.get("description", "")).split("\t")
                            if len(parts) == 2 and parts[1].isdigit():
                                lat.append(int(parts[1]))
                metric = f"{a.target} {len(mine)} tests, {skipped} skipped"
                if lat:
                    metric += f", latency p50 {statistics.median(lat):.0f} ms max {max(lat)} ms"
                if missing:
                    metric += f"; spec {','.join(missing)} is not in the report"
                if all_skipped:
                    metric += f"; spec {','.join(all_skipped)}: all tests skipped"
                if a.mode == "report":
                    metric += " (report)"
                res = "FAILED" if bad else "missing" if missing else "skipped" if all_skipped else "ok"
                out.append((n, res, metric))
        if logs and a.log:
            got = logged.get(n, [])
            if not got:
                out.append((n, "missing", f"log: no line acceptance:{n}"))
            else:
                res = "FAILED" if any(r == "FAILED" for r, _ in got) else "ok"
                out.append((n, res, "; ".join(m for _, m in got if m)))
    for n, res, metric in out:
        print(f"acceptance:{n}\t{res}\t{metric}")
    return 0


WRITE_RE = (r"^/api/method/frappe\.core\.page\.permission_manager\.permission_manager\.(add|update|remove|reset)$"
            r"|^/api/method/frappe\.desk\.form\.save\.savedocs$")
PROBE_RE = r"^/api/resource/KT(%20| )Restricted$"


def read_requests(path):
    """The `request` span lines of a `karat serve` JSON log: list of (start, end, path, status, user), epoch seconds,
    ordered by end."""
    out = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                d = json.loads(line)
            except ValueError:
                continue
            sp = d.get("span") or {}
            if sp.get("name") != "request" or (d.get("fields") or {}).get("message") != "request":
                continue
            try:
                # Python 3.10 `fromisoformat` only accepts second fractions of 3 or 6 digits and no `Z`.
                ts = re.sub(r"(\.\d{6})\d+", r"\1", str(d["timestamp"])).replace("Z", "+00:00")
                end = datetime.datetime.fromisoformat(ts).timestamp()
                dur = float(sp.get("duration_ms") or 0.0) / 1000.0
            except (KeyError, ValueError):
                continue
            out.append((end - dur, end, str(sp.get("path") or ""), sp.get("status"), str(sp.get("user") or "")))
    out.sort(key=lambda r: r[1])
    return out


def server_latency(a_reqs, b_reqs, write_re=WRITE_RE, probe_re=PROBE_RE, limit_ms=2000.0):
    """(report lines, data): server-side latency of acceptance 2 (see the module docstring, `server-latency`)."""
    writes = [r for r in a_reqs if re.search(write_re, r[2]) and r[3] == 200]
    probes = {}
    for r in b_reqs:
        if re.search(probe_re, r[2]):
            probes.setdefault(r[4], []).append(r)
    rows, lines = [], []
    for i, w in enumerate(writes):
        t_end = w[1]
        t_next = writes[i + 1][1] if i + 1 < len(writes) else float("inf")
        for user, ps in sorted(probes.items()):
            before = [p for p in ps if p[0] < t_end]
            after = [p for p in ps if t_end <= p[0] < t_next]
            if not before or not after:
                continue
            s0 = before[-1][3]
            changed = next((k for k, p in enumerate(after) if p[3] != s0), None)
            row = {"write": w[2], "write_end": t_end, "user": user, "from": s0, "first_ms": (after[0][0] - t_end) * 1000}
            if changed is None:
                row.update({"to": s0, "latency_ms": None, "stale": None})
                lines.append(f"- {w[2].rsplit('.', 1)[-1]} ({w[4]}) -> {user}: probe status still {s0} "
                             f"({len(after)} requests before the next write)")
            else:
                p = after[changed]
                row.update({"to": p[3], "latency_ms": (p[0] - t_end) * 1000, "stale": changed})
                lines.append(f"- {w[2].rsplit('.', 1)[-1]} ({w[4]}) -> {user}: {s0} -> {p[3]} at B request {changed + 1} "
                             f"after the commit, +{row['latency_ms']:.0f} ms"
                             + (f", {changed} stale" if changed else ""))
            rows.append(row)
    lat = [r["latency_ms"] for r in rows if r["latency_ms"] is not None]
    stale = sum(r["stale"] or 0 for r in rows)
    bad = [x for x in lat if x > limit_ms]
    if lat:
        metric = (f"server side: {len(lat)} writes with a change, latency p50 {statistics.median(lat):.0f} ms "
                  f"max {max(lat):.0f} ms (limit {limit_ms:.0f}), {stale} stale B requests")
    else:
        metric = "server side: no write on A changed the status of the B probe"
    res = "FAILED" if bad else "ok" if lat else "missing"
    lines.append(f"server-latency\t{res}\t{metric}")
    return lines, {"rows": rows, "result": res, "max_ms": max(lat) if lat else None, "stale": stale}


def latency_cmd(a):
    lines, data = server_latency(read_requests(a.a), read_requests(a.b), a.write, a.probe, a.limit_ms)
    print("\n".join(lines))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    return 1 if data["result"] == "FAILED" else 0


# --- Midnight guard (K-M5-74, G4-B; review G4 G4E-3, G4E-5) ---------------------------------------------------------
# `boot.telemetry_site_age` is computed per oracle worker (`@site_cache` 12 hours) and per Karat process from the date
# in Asia/Jakarta, so a self-check (oracle vs oracle) or oracle vs Karat that runs past 00:00 WIB may compare values of
# two dates. The form is REFUSE TO START (no waiting, so no wait time in the M5-D4 budget): `ci.sh full` refuses to
# start if the projected interval of the self-check or of oracle vs Karat contains 00:00 WIB, and each of those parts
# checks again when it starts. The projection comes from history.tsv: the offset from the start of the run
# (`difftest:offset`, written by ci.sh since G4-fix-h), or derived from the stage durations of old runs (the stages
# before difftest per pair_of group + `prepare:e2e-karat`, then `difftest:self-check`, the ciopt wait
# `difftest:profile`, `difftest:oracle-vs-karat`). Start = minimum, end = p95 (nearest rank) of the last 10 `full` runs
# of the same gate (all gates if there are none), plus a margin. The self-check starts right after the `oracle` stage
# (ci.sh early_start), so in `full` its interval starts now, whatever is recorded in old runs; the start margin also
# never pulls an interval to before the start of this run.
WIB = datetime.timezone(datetime.timedelta(hours=7))
MIDNIGHT_MARGIN = 300
MIDNIGHT_RUNS = 10
# Defaults without history data (rehearsal W7b 20261219T163102Z: difftest starts at ±328 s, self-check 1,401 s, oracle
# vs Karat 940 s), rounded up.
MIDNIGHT_DEFAULT = {"self-check": (300.0, 1800.0, 1500.0), "oracle-vs-karat": (1700.0, 2800.0, 1000.0)}
OFFSET = re.compile(r"^(self-check|oracle-vs-karat) start (\d+(?:\.\d+)?) end (\d+(?:\.\d+)?)$")
WAIT = re.compile(r"wait (\d+)s")


def p95(vals):
    v = sorted(vals)
    return v[max(0, -(-len(v) * 95 // 100) - 1)]


def run_offsets(run):
    """{part: (start, end, duration)} as offsets in seconds from the start of the run, from the `difftest:offset` rows
    or derived."""
    out = {}
    for name, result, _dur in run["lines"]:
        m = OFFSET.match(result) if name == "difftest:offset" else None
        if m:
            a, b = float(m.group(2)), float(m.group(3))
            out[m.group(1)] = (a, b, b - a)
    if len(out) == 2:
        return out
    st = stage_results(run)
    stages = run["stages"] or []
    if "difftest" not in stages:
        return {}
    d0 = 0.0
    i = 0
    while i < len(stages) and stages[i] != "difftest":
        group = [stages[i]]
        j = i + 1
        for c in PAIRS.get(stages[i], []):
            if j < len(stages) and stages[j] == c:
                group.append(c)
                j += 1
        vals = [st.get(g, (None, None))[1] for g in group]
        if any(v is None for v in vals):
            return {}
        d0 += max(vals)
        i = j
    lines = {name: (result, dur) for name, result, dur in run["lines"]}
    d0 += secs(lines.get("prepare:e2e-karat", ("", ""))[1]) or 0.0
    sc = secs(lines.get("difftest:self-check", ("", ""))[1])
    ovk = secs(lines.get("difftest:oracle-vs-karat", ("", ""))[1])
    if sc is None or ovk is None:
        return {}
    m = WAIT.search(lines.get("difftest:profile", ("", ""))[0])
    wait = float(m.group(1)) if m else 0.0
    return {
        "self-check": (d0, d0 + sc, sc),
        "oracle-vs-karat": (d0 + sc + wait, d0 + sc + wait + ovk, ovk),
    }


def midnight_projection(runs, milestone=None):
    """{part: (minimum start, p95 end, p95 duration)} and the number of runs it comes from (0 = defaults)."""
    full = [r for r in runs if is_full(r) and run_offsets(r)]
    same = [r for r in full if milestone and r["milestone"] == milestone]
    pick = (same or full)[-MIDNIGHT_RUNS:]
    if not pick:
        return dict(MIDNIGHT_DEFAULT), 0
    proj = {}
    for part in ("self-check", "oracle-vs-karat"):
        offs = [run_offsets(r)[part] for r in pick]
        proj[part] = (min(o[0] for o in offs), p95([o[1] for o in offs]), p95([o[2] for o in offs]))
    return proj, len(pick)


def wib(t):
    return datetime.datetime.fromtimestamp(t, WIB)


def midnight_decision(runs, part, now, margin=MIDNIGHT_MARGIN, milestone=None):
    """(passes, details). Part `full`: the intervals of both parts relative to the start of the run (self-check from
    now, oracle vs Karat from the minimum start - margin but not before now; until the p95 end + margin); part
    `self-check`/`oracle-vs-karat`: [now, now + p95 duration + margin] when that part starts."""
    proj, n = midnight_projection(runs, milestone)
    src = f"p95 of {n} full runs" if n else "defaults without history"
    spans = []
    if part == "full":
        for name in ("self-check", "oracle-vs-karat"):
            a, b, _d = proj[name]
            spans.append((name, now if name == "self-check" else max(now, now + a - margin), now + b + margin))
    elif part in proj:
        spans.append((part, now, now + proj[part][2] + margin))
    else:
        raise ValueError(f"unknown part: {part}")
    bad = [s for s in spans if wib(s[1]).date() != wib(s[2]).date()]
    desc = ", ".join(f"{name} {wib(a):%d %H:%M:%S}-{wib(b):%d %H:%M:%S} WIB" for name, a, b in spans)
    detail = f"{part}: projection {desc} ({src}, margin {margin} s)"
    if bad:
        return False, detail + f"; crosses 00:00 WIB: {', '.join(s[0] for s in bad)}"
    return True, detail


def midnight_cmd(a):
    runs = read_history(a.history) if os.path.exists(a.history) else []
    try:
        ok, detail = midnight_decision(runs, a.part, a.now, a.margin, a.milestone)
    except ValueError as e:
        print(f"midnight: {e}", file=sys.stderr)
        return 2
    print(f"midnight\t{'ok' if ok else 'must be rerun'}\t{detail}")
    return 0 if ok else 3


# --- Time limit of background stages (K-M5-82 c; handoff-wave4 13.14 item 6) -----------------------------------------
# `scripts/ci.sh` used to wait for background stages (e2e-oracle, e2e-karat, backup-rt, rust-db) without a limit, so a
# hang such as backup-rt R3 in the repeated G4 rehearsal (3,081 s) held up the run. The hard limit per stage = p95
# (nearest rank) of the stage's own duration (rows `background:<stage>` with `ok`, written by ci.sh since S3b; failed
# stages do not count, so that an old hang does not raise the limit) of the last BG_LIMIT_SAMPLES samples of the same
# gate x2, rounded up, and not less than BG_LIMIT_MIN (the floor for a short history that happens to be fast). If that
# gate has fewer than BG_LIMIT_MIN_SAMPLES samples: the fixed value BG_LIMIT_DEFAULT (±3x the longest ok duration of M5:
# e2e-karat 399 s).
BG_LIMIT_SAMPLES = 10
BG_LIMIT_MIN_SAMPLES = 3
BG_LIMIT_MIN = 600
BG_LIMIT_DEFAULT = 1200


# Background steps of M6 (S4) that take longer than the general floor: the floor and also the fixed value while there
# are too few samples. rust-db: the p95 of old runs is too low, because wave 2 of M6 adds install and migrate tests. Run
# 20261223T060246Z was stopped at 1200 s without a failed test; its 25 test binaries take 905 s alone and +-1,330 s next
# to difftest and the self-check, x1.5 and rounded (K-M6-55). Since CI-1 S17 its content is split with rust-cli, both
# 1.5 x the longest sum of test times ever seen (+-1,820 and +-1,770 s): the time is determined by the MariaDB DDL that
# all lanes use.
BG_LIMIT_FLOORS = {"self-check": 4500, "build": 2700, "release": 2700, "scaffold": 1800, "newsite": 1800,
                   "newsite-oe": 1800, "app": 1800, "scenarios-oe": 1800, "rust-db": 2700, "rust-cli": 2700,
                   "desk-newsite": 2700}  # waits for the binary with the bundle from `build`
# Foreground stages (M6-D4, C-M5-2 row 15): p95 x 1.5 of the rows of that stage in `full` runs, at least the floor. The
# floor is generous because foreground stages compile: what it prevents is a hang, not slowness. `rust` 1,800 s
# (K-M6-61): a change in karat-core rebuilds all crates in two profiles at once (`ciopt` in the background),
# >= 900 s; run 20261223T094412Z was stopped there without a single failed test.
FRONT_FACTOR = 1.5
# `flake` only runs in `nightly`, so it never has samples from full runs and this is always its limit: 1.5 x the longest
# ok run (2,265 s for 75 scenarios, 20261223T080359Z), rounded; 28 scenarios were stopped at 900 s (K-M6-143).
FRONT_FLOORS = {"rust": 1800, "e2e-oracle": 1200, "difftest": 4800, "flake": 3600}
FRONT_FLOOR = 900
RUN_FACTOR = 1.5  # guard of the whole run: gate budget x 1.5


def limit_samples(runs, name, milestone, full_only=False):
    """Durations of the `ok` history rows `name` of the same gate, the last BG_LIMIT_SAMPLES."""
    vals = []
    for r in runs:
        if (milestone and r["milestone"] != milestone) or (full_only and not is_full(r)):
            continue
        vals += [secs(dur) for n, result, dur in r["lines"] if n == name and result == "ok" and secs(dur) is not None]
    return vals[-BG_LIMIT_SAMPLES:]


def bg_limit(runs, stage, milestone=None):
    """(seconds, details): hard time limit of background stage `stage` for the gate `milestone` (None = all gates)."""
    vals = limit_samples(runs, f"background:{stage}", milestone)
    gate = f"gate {milestone}" if milestone else "all gates"
    if len(vals) < BG_LIMIT_MIN_SAMPLES:
        d = BG_LIMIT_FLOORS.get(stage, BG_LIMIT_DEFAULT)
        return d, f"fixed {d} s: {len(vals)} samples background:{stage} ok {gate} < {BG_LIMIT_MIN_SAMPLES}"
    p = p95(vals)
    low = BG_LIMIT_FLOORS.get(stage, BG_LIMIT_MIN)
    limit = max(math.ceil(2 * p), low)
    floor = f", floor {low} s" if 2 * p < low else ""
    return limit, f"p95 {p:.0f} s x2 of {len(vals)} samples background:{stage} ok {gate}{floor}"


def front_limit(runs, stage, milestone=None):
    """(seconds, details): hard time limit of foreground stage `stage`; `run` = the whole run."""
    if stage == "run":
        b = budget_for(milestone)
        return math.ceil(b * RUN_FACTOR), f"budget {b} s gate {milestone or '?'} x{RUN_FACTOR:g}"
    vals = limit_samples(runs, stage, milestone, full_only=True)
    low = FRONT_FLOORS.get(stage, FRONT_FLOOR)
    gate = f"gate {milestone}" if milestone else "all gates"
    if len(vals) < BG_LIMIT_MIN_SAMPLES:
        return low, f"fixed {low} s: {len(vals)} samples {stage} ok full runs {gate} < {BG_LIMIT_MIN_SAMPLES}"
    p = p95(vals)
    limit = max(math.ceil(p * FRONT_FACTOR), low)
    floor = f", floor {low} s" if p * FRONT_FACTOR < low else ""
    return limit, f"p95 {p:.0f} s x{FRONT_FACTOR:g} of {len(vals)} samples {stage} ok full runs {gate}{floor}"


def bg_limit_cmd(a):
    runs = read_history(a.history) if os.path.exists(a.history) else []
    front = getattr(a, "front", False) or a.stage == "run"
    limit, detail = (front_limit if front else bg_limit)(runs, a.stage, a.milestone)
    print(f"time-limit\t{limit}\t{detail}")
    return 0


# --- M6 (S4): acceptance, slow tests, scenario classes, projection, O9 equivalence, OE scenario schedule --------------
SCEN_HEAD = re.compile(r"^== (\S+) \(")
SCEN_STEP = re.compile(r"^  (PASS|FAIL|DEV )  (\d+)\. .*?(?: \[(\d+/\d+)\])?(?: \(DEV-\d+\))?$")
SCEN_VERDICT = re.compile(r"^  => (PASSED|FAILED)(?: \([^()]*[^()0-9 s,][^()]*\))?(?: \((\d+(?:[.,]\d+)?) s\))?$")
SEGMENT = re.compile(r"^difftest (self-check|oracle vs Karat): ")


def read_scenarios(path):
    """Scenario verdicts of a karat-difftest log: list of (segment `self`/`ovk`, name, verdict, seconds, steps), steps =
    ((number, PASS|FAIL|DEV, HTTP status "a/b"), ...)."""
    out = []
    seg, name, steps = None, None, []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            m = SEGMENT.match(line)
            if m:
                seg = "self" if m.group(1) == "self-check" else "ovk"
                continue
            m = SCEN_HEAD.match(line)
            if m:
                name, steps = m.group(1), []
                continue
            if name is None:
                continue
            m = SCEN_STEP.match(line)
            if m:
                steps.append((int(m.group(2)), m.group(1).strip(), m.group(3) or "-"))
                continue
            m = SCEN_VERDICT.match(english_result(line))
            if m:
                d = float(m.group(2).replace(",", ".")) if m.group(2) else None
                out.append((seg, name, m.group(1), d, tuple(steps)))
                name = None
    return out


def read_map_m6(path):
    """M6 acceptance map: `<n><TAB>spec|log|scenario<TAB><source><TAB><CI step><TAB><note>`."""
    rows = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            c = line.rstrip("\n").split("\t")
            if len(c) != 5 or c[1] not in ("spec", "log", "scenario") or not c[0].isdigit() or not c[2] or not c[3]:
                raise SystemExit(f"ci-stats: invalid line in the M6 map: {line.rstrip()}")
            rows.append((int(c[0]), c[1], c[2], c[3]))
    return rows


def evidence_m6(logdir, n, kind, source, step):
    """(result, metric) of one evidence source: ok, FAILED, skipped, or missing."""
    base = os.path.join(logdir, step)
    if os.path.exists(base + ".time-limit"):
        return "FAILED", f"step {step} time-limit"
    if os.path.exists(base + ".empty"):
        return "missing", f"step {step} empty"
    try:
        if kind == "spec":
            with open(base + ".json", encoding="utf-8") as f:
                mine = [t for t in walk_specs(json.load(f)) if t[0] == source]
            skipped = sum(1 for t in mine if t[1] == "skipped")
            if any(t[1] not in ("expected", "passed", "skipped") for t in mine):
                return "FAILED", f"{source} in {step}"
            if mine and skipped == len(mine):
                return "skipped", f"{source} in {step}: all tests skipped"
            if mine:
                return "ok", f"{source} in {step}: {len(mine)} tests, {skipped} skipped"
        elif kind == "log":
            got = []
            with open(base + ".log", encoding="utf-8", errors="replace") as f:
                for line in f:
                    m = re.match(r"^acceptance-m6:(\d+)\t([^\t]+)\t(ok|FAILED)(?:\t(.*))?$", english_result(line))
                    if m and int(m.group(1)) == n and m.group(2) == source:
                        got.append((m.group(3), m.group(4) or "-"))
            if got:
                res = "FAILED" if any(r == "FAILED" for r, _ in got) else "ok"
                return res, f"{source}: " + ", ".join(m for _, m in got)
        else:
            got = [s for s in read_scenarios(base + ".log") if s[0] == "ovk" and s[1].startswith(source.rstrip("/") + "/")]
            bad = sorted({s[1] for s in got if s[2] != "PASSED"})
            if bad:
                return "FAILED", f"{source}: {', '.join(bad)}"
            if got:
                return "ok", f"{source}: {len(got)} scenarios oracle vs Karat"
    except (OSError, ValueError):
        pass
    return "missing", f"{source} is not in step {step}"


def acceptance_m6(a):
    """Lines `acceptance-m6:<n><TAB><result><TAB><metric>` for the acceptance items with a source in the steps of this
    run. Every source of the map must exist: FAILED wins, then `missing`, then `skipped`; `ok` only if all sources are
    ok."""
    steps = set(a.steps.split())
    rows = read_map_m6(a.map)
    for n in sorted({r[0] for r in rows}):
        mine = [r for r in rows if r[0] == n]
        if not any(r[3] in steps for r in mine):
            continue
        got = [evidence_m6(a.logdir, *r) if r[3] in steps else ("missing", f"step {r[3]} is not in this run")
               for r in mine]
        res = next((x for x in ("FAILED", "missing", "skipped") if any(g[0] == x for g in got)), "ok")
        show = dict.fromkeys(m for r, m in got if r == res)
        print(f"acceptance-m6:{n}\t{res}\t{'; '.join(show)}")
    return 0


RUNNING = re.compile(r"^\s+Running tests/(?:.*/)?([^/ ]+)\.rs \(")
FINISHED = re.compile(r"^test result: .* finished in (\d+(?:\.\d+)?)s$")


def test_durations(path):
    """{integration test target: seconds} from a `cargo test` log."""
    out, cur = {}, None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = RUNNING.match(line)
            if m:
                cur = m.group(1)
            elif re.match(r"^\s+(Running|Doc-tests) ", line):
                cur = None
            else:
                m = FINISHED.match(line.rstrip("\n"))
                if m and cur:
                    out[cur] = out.get(cur, 0.0) + float(m.group(1))
                    cur = None
    return out


def slow_tests(a):
    known = {e.split(":")[-1] for e in a.known.split()}
    slow = [(v, k) for k, v in test_durations(a.log).items() if v > a.limit and k not in known]
    if slow:
        print(f"tests > {a.limit:g} s outside the list of heavy tests: "
              + ", ".join(f"{k} {v:.1f}" for v, k in sorted(slow, reverse=True)))
    return 0


# Scenario classes (ci.md 2.3), in order of priority. The default cost (self-check, oracle vs Karat) in s per scenario
# is from ci.md 3.2 (four M5 runs), used for classes that are not in the log.
CLASS_COST = {"realtime": (10.01, 5.13), "reset+ddl": (7.60, 3.98), "reset": (5.92, 3.47), "write-default": (1.59, 1.36),
              "shared": (0.67, 0.42)}
DBDIFF_PER_RESET = 0.5  # full dbdiff segment before a reset, only oracle vs Karat (ci.md 2.3)


def scenario_class(name, text):
    if re.search(r"^(oracle:\s*oe|site:\s*fresh)\b", text, re.M):
        return "oe"
    if re.search(r"^\s+(- )?realtime:", text, re.M):
        return "realtime"
    iso = re.search(r"^isolation:\s*(\w+)", text, re.M)
    if iso and iso.group(1) == "reset":
        return "reset+ddl" if re.search(r"^ddl:\s*true\b", text, re.M) else "reset"
    return "write-default" if name.startswith("write/") and not iso else "shared"


def class_costs(logdirs, scenarios):
    """{class: {self|ovk: [seconds per scenario]}} from the difftest.log and self-check.log of every run."""
    out, cache = {}, {}
    for d in logdirs:
        for f in ("difftest.log", "self-check.log"):
            p = os.path.join(d, f)
            if not os.path.exists(p):
                continue
            for seg, name, _res, dur, _steps in read_scenarios(p):
                if seg is None or dur is None:
                    continue
                if name not in cache:
                    try:
                        with open(os.path.join(scenarios, name + ".yaml"), encoding="utf-8") as y:
                            cache[name] = scenario_class(name, y.read())
                    except OSError:
                        cache[name] = "?"
                out.setdefault(cache[name], {"self": [], "ovk": []})[seg].append(dur)
    return out


def full_ok_runs(a, milestone=None):
    runs = [r for r in (read_history(a.history) if os.path.exists(a.history) else []) if is_full(r) and run_ok(r)]
    same = [r for r in runs if milestone and r["milestone"] == milestone]
    return (same or runs)[-3:]


def logdirs_of(a):
    return a.logdir or [os.path.join(a.ci_dir, r["stamp"]) for r in full_ok_runs(a, a.milestone)]


def class_cmd(a):
    dirs = logdirs_of(a)
    costs = class_costs(dirs, a.scenarios)
    if not costs:
        print("ci-stats: no readable difftest log", file=sys.stderr)
        return 1
    print(f"# Cost per scenario class ({len(dirs)} runs: {', '.join(os.path.basename(d) for d in dirs)})\n")
    print("| Class | n per run | self-check per scenario | oracle vs Karat per scenario | combined | total per run (s) |")
    print("| --- | --- | --- | --- | --- | --- |")
    data = {}
    for k, v in sorted(costs.items(), key=lambda kv: -(sum(kv[1]["self"]) + sum(kv[1]["ovk"]))):
        s, o = (statistics.mean(v[x]) if v[x] else 0.0 for x in ("self", "ovk"))
        n = max(len(v["self"]), len(v["ovk"])) / len(dirs)
        tot = (sum(v["self"]) + sum(v["ovk"])) / len(dirs)
        data[k] = {"n": n, "self": s, "ovk": o, "total": tot}
        print(f"| {k} | {n:.0f} | {s:.2f} | {o:.2f} | {s + o:.2f} | {tot:.0f} |")
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=2, ensure_ascii=False)
    return 0


# Projection of the M6 topology (plan 2.2). Factors of ci.md 5.2: self-check on an OE x1.05-1.20 and starting the OE +85
# s; oracle vs Karat x1.03-1.06 because of the background lanes. Cold ciopt build 752 s (22 Dec 2026), fresh 1 s; used
# in the upper bound.
OE_FACTOR = (1.05, 1.20)
OE_UP = 85.0
OVK_FACTOR = (1.03, 1.06)
CIOPT_COLD = 752.0
G2_LIMIT = 3000  # M6-D4: G2 stops and asks if the projection is > 50 minutes


def project(runs, costs, add, moved=0.0, extra_e2e=0.0):
    """Projection (low, high) per part from the passed `full` runs `runs`. `moved` = seconds of DB tests that move to a
    background step (O11), `add` = {class: number of new scenarios}. The self-check starts after the `oracle` stage
    (ci.sh early_start): `self0` = its recorded start, or the duration of the `oracle` stage for a run that starts it
    after `rust`."""
    parts = []
    for r in runs:
        st = stage_results(r)
        lines = {n: (res, secs(d)) for n, res, d in r["lines"]}
        off = run_offsets(r)
        total = run_total(r)[0]
        if "self-check" not in off or "oracle-vs-karat" not in off or total is None:
            continue
        new = "self-check" in (r["stages"] or [])
        front = off["oracle-vs-karat" if new else "self-check"][0]
        self0 = st.get("oracle", (None, 0.0))[1] or 0.0
        rust, e2e = st.get("rust", (None, 0.0))[1] or 0.0, (lines.get("background:e2e-oracle") or (None, None))[1] or 0.0
        both = max(rust, st.get("e2e-oracle", (None, 0.0))[1] or 0.0)
        if new and off["self-check"][0] < self0 + both:
            self0 = off["self-check"][0]
        gain = 0.0 if new else both - max(rust - moved, e2e)
        parts.append({"new": new, "front": front - max(gain, 0.0) + max(0.0, e2e + extra_e2e - max(rust - moved, e2e)),
                      "self0": self0, "self": off["self-check"][2], "ovk": off["oracle-vs-karat"][2],
                      "tail": total - max(o[1] for o in off.values())})
    if not parts:
        return None
    # Once there are runs with the M6 topology, only the newest one is the basis: earlier runs contain fewer scenarios.
    parts = [p for p in parts if p["new"]][-1:] or parts
    avg = {k: statistics.mean(p[k] for p in parts) for k in ("front", "self0", "self", "ovk", "tail")}
    new = all(p["new"] for p in parts)
    cost = {k: (costs.get(k) or v) for k, v in CLASS_COST.items()}
    add_self = sum(n * cost[k][0] for k, n in add.items())
    add_ovk = sum(n * (cost[k][1] + (DBDIFF_PER_RESET if k.startswith("reset") else 0.0)) for k, n in add.items())
    out = {"runs": len(parts), "measured": new, "add_self": add_self, "add_ovk": add_ovk}
    for i, label in enumerate(("low", "high")):
        fo, fk = (1.0, 1.0) if new else (OE_FACTOR[i], OVK_FACTOR[i])
        up = 0.0 if new else OE_UP
        self_oe = (avg["self"] + add_self) * fo + up
        ovk = (avg["ovk"] + add_ovk) * fk
        wait = CIOPT_COLD if i else 0.0
        out[label] = {"front": avg["front"], "self0": avg["self0"], "self_oe": self_oe, "ovk": wait + ovk, "tail": avg["tail"],
                      "total": max(avg["self0"] + self_oe, avg["front"] + wait + ovk) + avg["tail"],
                      "live": avg["front"] + (avg["self"] + add_self) * fk + ovk + avg["tail"]}
    return out


def parse_add(spec):
    add = {}
    for item in filter(None, (spec or "").split(",")):
        k, _, n = item.partition("=")
        if k not in CLASS_COST or not n.isdigit():
            raise SystemExit(f"ci-stats: invalid --new: {item} (classes: {' '.join(CLASS_COST)})")
        add[k] = add.get(k, 0) + int(n)
    return add


def projection_cmd(a):
    runs = full_ok_runs(a, a.milestone)
    dirs = logdirs_of(a)
    costs = {k: tuple(statistics.mean(v[x]) for x in ("self", "ovk")) for k, v in class_costs(dirs, a.scenarios).items()
             if v["self"] and v["ovk"]}
    known = {e.split(":")[-1] for e in (a.heavy_tests or "").split()}
    moved = [sum(v for k, v in test_durations(p).items() if k in known)
             for p in (os.path.join(d, "rust.log") for d in dirs) if os.path.exists(p)]
    p = project(runs, costs, parse_add(a.new), statistics.mean(moved) if moved else 0.0, a.e2e_oracle)
    if p is None:
        print("ci-stats: no passed full run with difftest offsets", file=sys.stderr)
        return 1
    budget = budget_for(a.milestone or runs[-1]["milestone"])
    src = "measured M6 topology" if p["measured"] else "M5 topology runs with the factors of ci.md 5.2"
    print(f"# Projection of ci full with the M6 topology (last {p['runs']} runs, {src}; added: {a.new or 'nothing'})\n")
    print("| Part | low (s) | high (s) |\n| --- | --- | --- |")
    for k, label in (("front", "foreground stages (oracle, rust and e2e-oracle, audit, preparation)"),
                     ("self0", "start of the self-check (after oracle, next to rust)"),
                     ("self_oe", "self-check in OE-1, including its start and verify"),
                     ("ovk", "oracle vs Karat, including the wait for the ciopt build (0; cold)"),
                     ("tail", "round trip and restore"),
                     ("total", "total = max(start of self-check + self-check, foreground + oracle vs Karat) + tail"),
                     ("live", "for comparison: self-check on the live oracle, serial")):
        print(f"| {label} | {p['low'][k]:.0f} | {p['high'][k]:.0f} |")
    lo, hi = p["low"]["total"], p["high"]["total"]
    note = "within" if hi <= budget else "can be OVER" if lo <= budget else "OVER"
    print(f"\nTotal {lo:.0f}-{hi:.0f} s ({lo / 60:.0f}-{hi / 60:.0f} minutes): {note} the budget of {budget} s"
          + (f"; above {G2_LIMIT} s: G2 stops and asks (M6-D4)" if hi > G2_LIMIT else ""))
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f:
            json.dump(p, f, indent=2, ensure_ascii=False)
    return 0


def equivalence_cmd(a):
    """O9 equivalence: the scenarios, the verdicts, and the status of every step of two self-check logs must be equal.
    --a = the OE log; the `oracle: oe` scenarios in --oe-list (`$logdir/oe-list.tsv`) exist only there on
    purpose and are counted separately."""
    sides = []
    for path in (a.a, a.b):
        got = {name: (res, steps) for seg, name, res, _d, steps in read_scenarios(path) if seg == "self"}
        if not got:
            print(f"equivalence\tFAILED\tno self-check verdict in {path}")
            return 1
        sides.append(got)
    x, y = sides
    only_oe = set()
    if a.oe_list:
        with open(a.oe_list, encoding="utf-8") as f:
            only_oe = {line.split("\t")[0].strip() for line in f if line.strip()} & set(x) - set(y)
        x = {n: v for n, v in x.items() if n not in only_oe}
    diff = [f"{n}: only in {'a' if n in x else 'b'}" for n in sorted(set(x) ^ set(y))]
    for n in sorted(set(x) & set(y)):
        if x[n] != y[n]:
            step = next((f" step {p[0]} {p[1]} [{p[2]}] vs {q[1]} [{q[2]}]" for p, q in zip(x[n][1], y[n][1]) if p != q),
                        f" {len(x[n][1])} vs {len(y[n][1])} steps" if x[n][0] == y[n][0] else "")
            diff.append(f"{n}: {x[n][0]} vs {y[n][0]}{step}")
    for d in diff:
        print("  " + d)
    red = sum(r != "PASSED" for r, _ in x.values()), sum(r != "PASSED" for r, _ in y.values())
    print(f"equivalence\t{'DIFF' if diff else 'ok'}\t{len(x)} vs {len(y)} scenarios, {len(diff)} differences, "
          f"not passed {red[0]} vs {red[1]}"
          + (f", {len(only_oe)} scenarios oracle: oe left out of the comparison" if only_oe else ""))
    return 1 if diff else 0


def schedule_cmd(a):
    """R0B-3: every name in --list (output of `karat-difftest --list-oe`) ran (`ran<TAB><name>` in a summary) in
    exactly one OE lane and never against the live oracle; with --self also in at least one self-check summary."""
    def lines(path):
        try:
            with open(path, encoding="utf-8") as f:
                return [x.rstrip("\n") for x in f if x.strip()]
        except OSError:
            return None

    raw = lines(a.list)
    if raw is None:
        print(f"schedule-oe\tFAILED\tcannot read the list {a.list}")
        return 1
    tagged = [x.split("\t")[0] for x in raw]
    if not tagged:
        print("schedule-oe\tempty\tno scenarios oracle: oe")
        return 0
    bad = [f"{n} twice in the list" for n in sorted({n for n in tagged if tagged.count(n) > 1})]

    def ran(path):
        return {x.split("\t")[1] for x in lines(path) or [] if x.startswith("ran\t")}

    where = {}
    for item in a.lanes or []:
        name, _, path = item.partition("=")
        if not lines(path):
            bad.append(f"the summary of lane {name} is missing or empty ({path})")
        for n in ran(path):
            where.setdefault(n, []).append(name)
    live = set().union(*(ran(p) for p in a.live or []))
    selfs = set().union(*(ran(p) for p in a.self or []))
    for n in sorted(set(tagged)):
        got = where.get(n, [])
        if a.self and n not in selfs:
            bad.append(f"{n} without a self-check")
        if not got:
            bad.append(f"{n} did not run in any OE lane")
        elif len(got) > 1:
            bad.append(f"{n} ran in {len(got)} lanes: {' '.join(got)}")
        if n in live:
            bad.append(f"{n} ran against the live oracle")
    for b in bad:
        print("  " + b)
    print(f"schedule-oe\t{'FAILED' if bad else 'ok'}\t{len(set(tagged))} scenarios oracle: oe, {len(bad)} violations")
    return 1 if bad else 0


M6_COMMANDS = {"acceptance-m6": acceptance_m6, "slow-tests": slow_tests, "classes": class_cmd, "projection": projection_cmd,
               "equivalence": equivalence_cmd, "schedule-oe": schedule_cmd}


def m6_main(argv):
    cmd = argv[0]
    p = argparse.ArgumentParser(prog=f"ci-stats.py {cmd}")
    if cmd == "acceptance-m6":
        for o in ("--map", "--logdir"):
            p.add_argument(o, required=True)
        p.add_argument("--steps", dest="steps", required=True, help="the steps (stages) of the run")
    elif cmd == "slow-tests":
        p.add_argument("--log", required=True)
        p.add_argument("--list", dest="known", required=True, help="the heavy tests, `crate:test ...`")
        p.add_argument("--limit", dest="limit", type=float, default=5.0, help="seconds")
    elif cmd == "equivalence":
        p.add_argument("--a", required=True)
        p.add_argument("--b", required=True)
        p.add_argument("--oe-list", dest="oe_list", help="list of the `oracle: oe` scenarios")
    elif cmd == "schedule-oe":
        p.add_argument("--list", dest="list", required=True, help="list of the `oracle: oe` scenarios")
        p.add_argument("--lane", dest="lanes", action="append", help="NAME=SUMMARY.tsv of an OE lane")
        p.add_argument("--self", action="append", help="summary of a self-check")
        p.add_argument("--live", dest="live", action="append", help="summary of a run against the live oracle")
    else:
        p.add_argument("--logdir", action="append")
        p.add_argument("--scenarios", default="scenarios")
        p.add_argument("--history", default="target/ci/history.tsv")
        p.add_argument("--ci-dir", default="target/ci")
        p.add_argument("--milestone")
        p.add_argument("--json")
        if cmd == "projection":
            p.add_argument("--new", dest="new", help="planned scenarios, e.g. reset=20,reset+ddl=5")
            p.add_argument("--e2e-oracle", dest="e2e_oracle", type=float, default=0.0, help="added seconds of e2e-oracle specs")
            p.add_argument("--heavy-tests", dest="heavy_tests",
                           help="CI_HEAVY_DB_TESTS and CI_HEAVY_CLI_TESTS: tests that move out of rust (O11)")
    return M6_COMMANDS[cmd](p.parse_args(argv[1:]))


def self_test_m6(check):
    """M6 S4 cases: foreground and run limits, acceptance-m6, slow-tests, classes, projection, equivalence, schedule-oe."""
    import contextlib
    import io

    def run(*argv):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
            try:
                rc = main(list(argv))
            except SystemExit as e:
                rc = e.code
        return rc, buf.getvalue().splitlines()

    with tempfile.TemporaryDirectory() as d:
        def put(name, text):
            p = os.path.join(d, name)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text)
            return p

        def hist_row(*c):
            return "\t".join(c) + "\n"

        old = "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"
        new = "oracle rust e2e-oracle audit difftest self-check e2e-karat desk-newsite backup-rt rust-db newsite build"
        text = ""
        for i, stages in enumerate([old, old, old, new, new, new]):
            st, gate = f"R{i}", "M5" if stages == old else "M6"
            text += hist_row(st, "r", "gate", f"{gate} {stages}", "-") + hist_row(st, "r", "oracle", "ok", "10s")
            text += hist_row(st, "r", "rust", "ok", "500s") + hist_row(st, "r", "background:e2e-oracle", "ok", "300s")
            text += hist_row(st, "r", "e2e-oracle", "ok", "500s") + hist_row(st, "r", "audit", "ok", "5s")
            a, b = ("self-check start 520 end 2020", "oracle-vs-karat start 2020 end 3020") if stages == old else (
                "self-check start 520 end 2220", "oracle-vs-karat start 522 end 1620")
            text += hist_row(st, "r", "difftest:offset", a, "-") + hist_row(st, "r", "difftest:offset", b, "-")
            text += hist_row(st, "r", "difftest", "ok", "2530s") + hist_row(st, "r", "e2e-karat", "ok", "2530s")
            if stages == new:
                text += hist_row(st, "r", "desk-newsite", "empty", "350s") + hist_row(st, "r", "background:self-check", "ok", "1700s")
                text += hist_row(st, "r", "schedule-oe", "ok 15 scenarios oracle: oe, 0 violations", "-")
            text += hist_row(st, "r", "total", "ok", "3050s" if stages == old else "2250s")
        hist = put("history.tsv", text)
        runs = read_history(hist)
        check("a run with an empty lane passes", run_ok(runs[3]), True)
        check("schedule-oe FAILED is not a pass",
              run_ok({"lines": [("rust", "ok", "1s"), ("schedule-oe", "FAILED 15 scenarios", "-")]}), False)
        check("a run with only empty stages is not a pass", run_ok({"lines": [("newsite", "empty", "1s")]}), False)
        check("the M6 topology is still full", is_full(runs[3]), True)
        check("estimated total with the M6 lanes", run_total({"stages": new.split(), "lines": [x for x in runs[3]["lines"] if x[0] != "total"]
                                                     + [(s, "ok", "2600s") for s in ("self-check", "backup-rt", "rust-db", "newsite", "build")]})[0],
              10 + 500 + 5 + 2600)
        # Time limits: foreground, run, and the floor of background steps.
        lim = lambda *x: run("time-limit", "--history", hist, *x)[1][0].split("\t")[1:]  # noqa: E731
        check("foreground limit rust", lim("--stage", "rust", "--front", "--milestone", "M5"),
              ["1800", "p95 500 s x1.5 of 3 samples rust ok full runs gate M5, floor 1800 s"])
        check("foreground limit difftest", lim("--stage", "difftest", "--front", "--milestone", "M5")[0], "4800")
        check("foreground limit without samples", lim("--stage", "e2e-oracle", "--front", "--milestone", "M4"),
              ["1200", "fixed 1200 s: 0 samples e2e-oracle ok full runs gate M4 < 3"])
        check("foreground limit flake", lim("--stage", "flake", "--front", "--milestone", "M6"),
              ["3600", "fixed 3600 s: 0 samples flake ok full runs gate M6 < 3"])
        check("foreground limit, general floor", lim("--stage", "audit", "--front", "--milestone", "M4")[0], "900")
        check("run limit", lim("--stage", "run", "--milestone", "M6"), ["4950", "budget 3300 s gate M6 x1.5"])
        check("limit self-check", lim("--stage", "self-check", "--milestone", "M6"),
              ["4500", "p95 1700 s x2 of 3 samples background:self-check ok gate M6, floor 4500 s"])
        check("limit of an M6 step without samples", lim("--stage", "app", "--milestone", "M6")[0], "1800")
        check("limit desk-newsite equals build", lim("--stage", "desk-newsite", "--milestone", "M6")[0],
              lim("--stage", "build", "--milestone", "M6")[0])
        front = [{"stages": old.split(), "milestone": "M5", "stamp": str(i), "lines": [("rust", "ok", f"{v}s")]}
                 for i, v in enumerate([100, 700, 1400])]
        check("foreground limit above the floor", front_limit(front, "rust", "M5"),
              (2100, "p95 1400 s x1.5 of 3 samples rust ok full runs gate M5"))
        # difftest log: segments, verdicts, step status.
        def log(kind, *scen):
            head = {"self": "difftest self-check: a vs a, 2 scenarios, run 1",
                    "ovk": "difftest oracle vs Karat: a vs b, 2 scenarios, run 1"}[kind]
            return head + "\n" + "".join(
                f"== {n} (scenarios/{n}.yaml) as Guest, M2\n  {tag}  1. step [{http}]\n  => {res}\n"
                for n, tag, http, res in scen)

        good = [("read/a", "PASS", "200/200", "PASSED (0,5 s)"), ("write/b", "PASS", "417/417", "PASSED (1,5 s)")]
        sc = os.path.join(d, "scenarios")
        put("scenarios/read/a.yaml", "name: read/a\nsteps: []\n")
        put("scenarios/write/b.yaml", "name: write/b\nsteps: []\n")
        put("scenarios/write/c.yaml", "isolation: reset\nddl: true\n")
        one = put("run/difftest.log", log("self", *good) + log("ovk", ("read/a", "PASS", "200/200", "PASSED (0,3 s)"),
                  ("write/c", "FAIL", "200/500", "FAILED (outside the gate milestone, does not affect the exit code) (4,0 s)")))
        check("log verdicts", [x[:4] for x in read_scenarios(one)],
              [("self", "read/a", "PASSED", 0.5), ("self", "write/b", "PASSED", 1.5), ("ovk", "read/a", "PASSED", 0.3),
               ("ovk", "write/c", "FAILED", 4.0)])
        check("scenario classes", [scenario_class(*x) for x in (
            ("read/x", "oracle: oe\n"), ("app/x", "site: fresh\nisolation: reset\n"), ("write/x", "steps:\n    realtime:\n"),
            ("write/x", "isolation: reset\n"), ("write/x", "isolation: reset\nddl: true\n"), ("write/x", ""),
            ("write/x", "isolation: shared\n"), ("read/x", "# realtime\n"))],
            ["oe", "oe", "realtime", "reset", "reset+ddl", "write-default", "shared", "shared"])
        costs = class_costs([os.path.join(d, "run")], sc)
        check("cost per class", costs, {"shared": {"self": [0.5], "ovk": [0.3]}, "write-default": {"self": [1.5], "ovk": []},
                                         "reset+ddl": {"self": [], "ovk": [4.0]}})
        check("classes without a log", run("classes", "--logdir", os.path.join(d, "none"))[0], 1)
        # Projection from the M5 topology: front 520 - (500 - max(500-161, 300)) = 359; self starts after oracle (10),
        # 1500 x f
        # + 85; ovk 1000 x f.
        p = project(runs[:3], {}, {}, 161.0)
        check("projection, foreground (O11)", p["low"]["front"], 359.0)
        check("projection, low", p["low"]["total"], 10 + 1500 * 1.05 + 85 + 30)
        check("projection, high", round(p["high"]["total"], 3), round(max(10 + 1500 * 1.2 + 85, 359.0 + 752 + 1060), 3) + 30)
        check("e2e-oracle decides the foreground", project(runs[:3], {}, {}, 161.0, 100.0)["low"]["front"], 420.0)
        check("added reset scenarios", (project(runs[:3], {"reset": (6.0, 4.0)}, {"reset": 10})["add_self"],
                                 project(runs[:3], {"reset": (6.0, 4.0)}, {"reset": 10})["add_ovk"]), (60.0, 45.0))
        p = project(runs[3:], {}, {}, 161.0)
        check("projection from the measured M6 topology", (p["measured"], p["low"]["total"]), (True, 10 + 1700 + 30))
        p = project(runs, {}, {}, 161.0)
        check("projection of mixed runs uses the newest M6 run", (p["runs"], p["measured"], p["low"]["total"]),
              (1, True, 10 + 1700 + 30))
        # A run that already started the self-check early: its start is used as it is; oracle vs Karat can become the
        # deciding part.
        def early(self_, ovk):
            at = [("difftest:offset", f"{n} start {a} end {b}", "-")
                  for n, (a, b) in (("self-check", self_), ("oracle-vs-karat", ovk))]
            keep = [x for x in runs[3]["lines"] if x[0] not in ("difftest:offset", "total")]
            r = dict(runs[3], lines=keep + at + [("total", "ok", f"{max(self_[1], ovk[1]) + 30}s")])
            return project([r], {}, {})["low"]

        q = early((35, 1735), (560, 1600))
        check("projection with an early self-check", (q["self0"], q["front"], q["total"]), (35, 560, 1765))
        check("projection where oracle vs Karat decides", early((35, 1035), (560, 1660))["total"], 1690)
        rc, out = run("projection", "--history", hist, "--ci-dir", d, "--milestone", "M5", "--new", "reset=150,shared=20")
        check("projection above 50 minutes is reported", (rc, "G2 stops and asks" in out[-1]), (0, True))
        check("projection rejects an unknown class", run("projection", "--history", hist, "--new", "rset=1")[0] in (0, None), False)
        check("projection without runs", run("projection", "--history", os.path.join(d, "x.tsv"))[0], 1)
        # O9 equivalence.
        a, b = put("a.log", log("self", *good)), put("b.log", log("self", good[0], ("write/b", "PASS", "417/417", "PASSED (9,9 s)")))
        check("equivalence", run("equivalence", "--a", a, "--b", b),
              (0, ["equivalence\tok\t2 vs 2 scenarios, 0 differences, not passed 0 vs 0"]))
        for name, scen, want in (
                ("step status differs", [good[0], ("write/b", "PASS", "500/500", "PASSED (1,5 s)")],
                 "write/b: PASSED vs PASSED step 1 PASS [417/417] vs PASS [500/500]"),
                ("verdict differs", [good[0], ("write/b", "FAIL", "417/417", "FAILED (1,5 s)")],
                 "write/b: PASSED vs FAILED step 1 PASS [417/417] vs FAIL [417/417]"),
                ("scenario missing", [good[0]], "write/b: only in a")):
            rc, out = run("equivalence", "--a", a, "--b", put("b.log", log("self", *scen)))
            check(f"equivalence {name}", (rc, out[0].strip(), out[-1].split("\t")[1]), (1, want, "DIFF"))
        check("equivalence with an oe list", run("equivalence", "--a", a, "--b", put("b.log", log("self", good[0])), "--oe-list",
                                      put("oe.tsv", "write/b\t-\n")),
              (0, ["equivalence\tok\t1 vs 1 scenarios, 0 differences, not passed 0 vs 0, "
                   "1 scenarios oracle: oe left out of the comparison"]))
        check("an oe list does not hide other differences",
              run("equivalence", "--a", a, "--b", put("b.log", log("self", good[0])), "--oe-list",
                  put("oe.tsv", "write/c\t-\n"))[0], 1)
        check("equivalence without a verdict", run("equivalence", "--a", a, "--b", put("b.log", log("ovk", *good)))[0], 1)
        # Slow tests.
        rl = put("rust.log", "     Running unittests src/lib.rs (target/debug/deps/karat_x-1)\n"
                 "test result: ok. 3 passed; 0 failed; finished in 30.00s\n"
                 "     Running tests/perm_db.rs (target/debug/deps/perm_db-1)\ntest result: ok. 1 passed; finished in 13.20s\n"
                 "     Running tests/new_db.rs (target/debug/deps/new_db-1)\ntest result: ok. 1 passed; finished in 6.10s\n"
                 "     Running tests/fast.rs (target/debug/deps/fast-1)\ntest result: ok. 1 passed; finished in 4.99s\n")
        check("slow tests", run("slow-tests", "--log", rl, "--list", "karat-perm:perm_db"),
              (0, ["tests > 5 s outside the list of heavy tests: new_db 6.1"]))
        check("slow test in the list", run("slow-tests", "--log", rl, "--list", "karat-perm:perm_db a:new_db"), (0, []))
        # M6 acceptance: every source of the map must exist.
        m6 = put("m6.tsv", "# x\n1\tlog\tscript1\tnewsite\tS17\n1\tspec\ts.spec.ts\tdesk\tS17\n2\tscenario\tapp\tapp\tS19\n"
                 "3\tlog\tscript3\tnewsite\tS7b\n4\tlog\ttest\trust-db\tS8\n")
        put("L/newsite.log", "acceptance-m6:1\tscript1\tok\t12 s\nacceptance-m6:3\tscript3\tFAILED\tschema differs\n"
            "acceptance-m6:3\tscript3\tok\tagain\n")
        rep = lambda *st: json.dumps({"suites": [{"file": "s.spec.ts", "specs": [  # noqa: E731
            {"file": "s.spec.ts", "tests": [{"status": x, "results": []} for x in st]}]}]})
        put("L/desk.json", rep("expected", "skipped"))
        put("L/app.log", log("ovk", ("app/x", "PASS", "200/200", "PASSED (1,0 s)")))
        L = os.path.join(d, "L")
        acc = lambda steps: run("acceptance-m6", "--map", m6, "--logdir", L, "--steps", steps)[1]  # noqa: E731
        check("acceptance-m6", acc("newsite desk app"), [
            "acceptance-m6:1\tok\tscript1: 12 s; s.spec.ts in desk: 2 tests, 1 skipped",
            "acceptance-m6:2\tok\tapp: 1 scenarios oracle vs Karat", "acceptance-m6:3\tFAILED\tscript3: schema differs, again"])
        check("acceptance-m6 step not in the run", acc("desk"),
              ["acceptance-m6:1\tmissing\tstep newsite is not in this run"])
        check("acceptance-m6 without M6 steps", acc("rust audit"), [])
        put("L/desk.json", rep("skipped"))
        check("acceptance-m6 skipped", acc("newsite desk")[0].split("\t")[1], "skipped")
        put("L/desk.json", rep("unexpected"))
        check("acceptance-m6 failed spec", acc("newsite desk")[0], "acceptance-m6:1\tFAILED\ts.spec.ts in desk")
        os.remove(os.path.join(L, "desk.json"))
        check("acceptance-m6 missing report", acc("newsite desk")[0], "acceptance-m6:1\tmissing\ts.spec.ts is not in step desk")
        put("L/app.log", log("self", ("app/x", "PASS", "200/200", "PASSED (1,0 s)")))
        check("acceptance-m6 self-check is no evidence", acc("app")[0].split("\t")[1], "missing")
        put("L/app.log", log("ovk", ("app/x", "FAIL", "200/500", "FAILED (1,0 s)")))
        check("acceptance-m6 failed scenario", acc("app"), ["acceptance-m6:2\tFAILED\tapp: app/x"])
        put("L/app.empty", "S19\n")
        check("acceptance-m6 empty lane", acc("app"), ["acceptance-m6:2\tmissing\tstep app empty"])
        put("L/app.time-limit", "")
        check("acceptance-m6 time limit", acc("app"), ["acceptance-m6:2\tFAILED\tstep app time-limit"])
        check("a broken M6 map is rejected", run("acceptance-m6", "--map", put("x.tsv", "1\tlog\tx\n"), "--logdir", L, "--steps", "x")[0]
              in (0, None), False)
        # Schedule of the OE scenarios (R0B-3).
        dft = put("list", "app/x\t-\nnewsite/y\tfresh\n")
        r1, r2 = put("l1.tsv", "ok\t1\nran\tapp/x\n"), put("l2.tsv", "ran\tnewsite/y\n")
        live = put("live.tsv", "ok\t1\nran\tread/a\n")
        sched = lambda *x: run("schedule-oe", *x)  # noqa: E731
        base = ("--list", dft, "--lane", f"a={r1}", "--lane", f"b={r2}", "--live", live)
        check("schedule ok", sched(*base), (0, ["schedule-oe\tok\t2 scenarios oracle: oe, 0 violations"]))
        check("schedule with a self-check", sched(*base, "--self", r1, "--self", r2)[0], 0)
        check("schedule empty", sched("--list", put("d0", ""), "--lane", f"a={r1}"),
              (0, ["schedule-oe\tempty\tno scenarios oracle: oe"]))
        for name, args, want in (
                ("(a) not scheduled", ("--list", dft, "--lane", f"a={r1}"), "newsite/y did not run in any OE lane"),
                ("(b) twice", (*base, "--lane", f"c={r1}"), "app/x ran in 2 lanes: a c"),
                ("(c) live oracle", (*base, "--live", r1), "app/x ran against the live oracle"),
                ("no self-check", (*base, "--self", r1), "newsite/y without a self-check"),
                ("(d) summary missing", (*base, "--lane", f"c={d}/missing"),
                 f"the summary of lane c is missing or empty ({d}/missing)"),
                ("(d) summary empty", (*base, "--lane", f"c={put('empty', '')}"),
                 f"the summary of lane c is missing or empty ({d}/empty)"),
                ("name twice in the list", ("--list", put("dd", "app/x\t-\napp/x\t-\n"), "--lane", f"a={r1}"),
                 "app/x twice in the list")):
            rc, out = sched(*args)
            check(f"schedule {name}", (rc, out[0].strip(), out[-1].split("\t")[1]), (1, want, "FAILED"))
        check("schedule with an unreadable list", sched("--list", os.path.join(d, "x"), "--lane", f"a={r1}")[0], 1)


def self_test_words(check):
    """Old Indonesian history rows and difftest verdicts through history-words.tsv; English rows are unchanged."""
    w = words()
    for old, new in (("latar:skenario-oe", "background:scenarios-oe"), ("mem:skenario-oe", "mem:scenarios-oe"),
                     ("skenario-oe:self-check", "scenarios-oe:self-check"), ("app:belum-ada", "app:missing"),
                     ("difftest:di-atas-gerbang", "difftest:above-gate"), ("depan:rust", "front:rust"),
                     ("gerbang", "gate"), ("background:rust-db", "background:rust-db"), ("rust-db", "rust-db")):
        check(f"key {old}", w.key(old), new)
    for old, new in (("GAGAL batas-waktu 1200s (p95 561 dtk x2 dari 10 sampel latar:rust-db ok gerbang M5)",
                      "FAILED time-limit 1200s (p95 561 s x2 of 10 samples latar:rust-db ok gerbang M5)"),
                     ("M6 oracle rust skenario-oe app", "M6 oracle rust scenarios-oe app"),
                     ("min 97 MiB dari 6 sampel", "min 97 MiB of 6 samples"), ("harus diulang", "must be rerun"),
                     ("0/6 lulus (tidak bergerbang)", "0/6 lulus (not gated)"), ("ok 9 scenarios", "ok 9 scenarios")):
        check(f"value {old}", w.value(old), new)
    old = [("gerbang", "M5 oracle rust e2e-oracle audit difftest e2e-karat skenario-oe", "-"), ("oracle", "ok", "8s"),
           ("rust", "GAGAL", "300s"), ("e2e-oracle", "ok", "322s"), ("audit", "ok", "3s"),
           ("latar:skenario-oe", "ok", "70s"), ("prepare:e2e-karat", "ok", "10s"),
           ("difftest:self-check", "ok", "1400s"), ("difftest:profil", "ciopt ok tunggu 20s", "60s"),
           ("difftest:oracle-vs-karat", "ok", "940s"), ("skenario-oe", "kosong", "2400s"),
           ("difftest:offset", "self-check mulai 350 selesai 1800", "-")]
    new = [("gate", "M5 oracle rust e2e-oracle audit difftest e2e-karat scenarios-oe", "-"), ("oracle", "ok", "8s"),
           ("rust", "FAILED", "300s"), ("e2e-oracle", "ok", "322s"), ("audit", "ok", "3s"),
           ("background:scenarios-oe", "ok", "70s"), ("prepare:e2e-karat", "ok", "10s"),
           ("difftest:self-check", "ok", "1400s"), ("difftest:profile", "ciopt ok wait 20s", "60s"),
           ("difftest:oracle-vs-karat", "ok", "940s"), ("scenarios-oe", "empty", "2400s"),
           ("difftest:offset", "self-check start 350 end 1800", "-")]
    with tempfile.TemporaryDirectory() as d:
        got = []
        for rows in (old, new):
            path = os.path.join(d, "history.tsv")
            with open(path, "w", encoding="utf-8") as f:
                f.write("".join("\t".join(("A", "r", *r)) + "\n" for r in rows))
            got.append(read_history(path))
        check("old and new history rows are the same", got[0], got[1])
        check("offsets of an old run", run_offsets(got[0][0])["oracle-vs-karat"], (1763.0, 2703.0, 940.0))
        path = os.path.join(d, "difftest.log")
        with open(path, "w", encoding="utf-8") as f:
            f.write("difftest self-check: a vs a, 2 skenario, run 1\n== read/a (x) as Guest, M2\n  => LULUS (0,5 dtk)\n"
                    "== read/b (x) as Guest, M9\n"
                    "  => GAGAL (di luar milestone gerbang, tidak menentukan exit code) (4,0 dtk)\n")
        check("verdicts of an old log", [x[1:4] for x in read_scenarios(path)],
              [("read/a", "PASSED", 0.5), ("read/b", "FAILED", 4.0)])


def self_test():
    fails = []

    def check(name, got, want):
        if got != want:
            fails.append(f"{name}: got {got!r}, want {want!r}")

    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        full = "oracle rust e2e-oracle audit difftest e2e-karat"
        rows = [
            ("A", "r1", "gate", f"M4 {full}", "-"), ("A", "r1", "oracle", "ok", "8s"), ("A", "r1", "rust", "ok", "180s"),
            ("A", "r1", "e2e-oracle", "ok", "200s"), ("A", "r1", "audit", "ok", "3s"),
            ("A", "r1", "difftest:self-check", "ok", "900s"), ("A", "r1", "difftest", "ok", "2000s"),
            ("A", "r1", "e2e-karat", "ok", "190s"),
            ("B", "r2", "gate", f"M5 {full} backup-rt", "-"), ("B", "r2", "oracle", "ok", "8s"),
            ("B", "r2", "rust", "FAILED", "100s"), ("B", "r2", "e2e-oracle", "ok", "90s"), ("B", "r2", "audit", "ok", "3s"),
            ("B", "r2", "prepare:e2e-karat", "ok", "5s"), ("B", "r2", "difftest", "ok", "1500s"),
            ("B", "r2", "e2e-karat", "ok", "1600s"), ("B", "r2", "backup-rt", "ok", "300s"), ("B", "r2", "total", "FAILED", "1711s"),
            ("C", "r3", "gate", "M5 rust audit", "-"), ("C", "r3", "rust", "ok", "150s"), ("C", "r3", "audit", "ok", "4s"),
        ]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        os.makedirs(os.path.join(d, "A"))
        with open(os.path.join(d, "A", "difftest-summary.tsv"), "w") as f:
            f.write("ok\t1\ndir\tdesk/realtime\t143.800\t11\ndir\tread\t31.400\t38\n")
        runs = read_history(hist)
        check("number of runs", len(runs), 3)
        check("full", [is_full(r) for r in runs], [True, True, False])
        check("total A, estimate", run_total(runs[0]), (8 + 200 + 3 + 2000, "estimate"))
        check("total B from the total row", run_total(runs[1]), (1711.0, "total"))
        runs[1]["lines"] = [x for x in runs[1]["lines"] if x[0] != "total"]
        check("total B, estimate of three stages", run_total(runs[1])[0], 8 + 100 + 3 + 1600)
        check("passed", [run_ok(r) for r in runs], [True, False, True])
        check("dir", dir_durations(d, "A", "difftest-summary.tsv"), {"desk/realtime": 143.8, "read": 31.4})
        m = os.path.join(d, "map.tsv")
        with open(m, "w") as f:
            f.write("# n\tkind\tsource\n2\tspec\tdesk-user-role.spec.ts\tS18\n3\tlog\tscheduler_two_procs\tS20\n"
                    "4\tspec\tdesk-timeline.spec.ts\tS19\n")
        rep = {"suites": [{"file": "desk-user-role.spec.ts", "specs": [
            {"file": "desk-user-role.spec.ts", "tests": [
                {"status": "expected", "results": [{"status": "passed", "annotations": [
                    {"type": "eventually", "description": "grant\t120"}, {"type": "eventually", "description": "revoke\t340"}]}]},
                {"status": "skipped", "results": []}]}]}]}
        rp = os.path.join(d, "r.json")
        with open(rp, "w") as f:
            json.dump(rep, f)
        lg = os.path.join(d, "rust.log")
        with open(lg, "w") as f:
            f.write("x\nacceptance:3\tok\tI0 takeover 11.2 s\n")
        import contextlib
        import io

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=rp, target="karat", mode="report", log=[lg], only=None))
        check("acceptance", buf.getvalue().splitlines(), [
            "acceptance:2\tok\tkarat 2 tests, 1 skipped, latency p50 230 ms max 340 ms (report)",
            "acceptance:3\tok\tI0 takeover 11.2 s",
            "acceptance:4\tmissing\tkarat: spec desk-timeline.spec.ts is not in the report",
        ])
        rep["suites"][0]["specs"][0]["tests"][0]["status"] = "unexpected"
        with open(rp, "w") as f:
            json.dump(rep, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=rp, target="oracle", mode="gated", log=None, only=None))
        check("acceptance failed", buf.getvalue().splitlines()[0].split("\t")[1], "FAILED")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m, report=None, target="karat", mode="gated", log=[lg], only=[3]))
        check("acceptance --only", buf.getvalue().splitlines(), ["acceptance:3\tok\tI0 takeover 11.2 s"])
        # G1B-1 (review G1): a report put together by the reviewer. Acceptance 2 used to be `ok` even though the main
        # spec was missing, acceptance 1 and 4 `ok` even though all their tests were skipped.
        m2 = os.path.join(d, "map2.tsv")
        with open(m2, "w") as f:
            f.write("1\tspec\tdesk-customize.spec.ts\tS16\n2\tspec\tdesk-user-role.spec.ts\tS18\n"
                    "2\tspec\tdesk-my-settings.spec.ts\tS18\n4\tspec\tdesk-timeline.spec.ts\tS19\n"
                    "4\tspec\tdesk-timeline-two.spec.ts\tS19\n")

        def spec(file, *statuses):
            return {"file": file, "specs": [{"file": file, "tests": [{"status": st, "results": []} for st in statuses]}]}

        rep2 = {"suites": [spec("desk-my-settings.spec.ts", "expected"), spec("desk-timeline.spec.ts", "skipped", "skipped"),
                           spec("desk-customize.spec.ts", "skipped")]}
        with open(rp, "w") as f:
            json.dump(rep2, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m2, report=rp, target="karat", mode="gated", log=None, only=None))
        check("acceptance spec missing/skipped", buf.getvalue().splitlines(), [
            "acceptance:1\tskipped\tkarat 1 tests, 1 skipped; spec desk-customize.spec.ts: all tests skipped",
            "acceptance:2\tmissing\tkarat 1 tests, 0 skipped; spec desk-user-role.spec.ts is not in the report",
            "acceptance:4\tmissing\tkarat 2 tests, 2 skipped; spec desk-timeline-two.spec.ts is not in the report; "
            "spec desk-timeline.spec.ts: all tests skipped",
        ])
        # A failed test wins over a missing spec; a complete spec with some tests skipped is still `ok`.
        rep2["suites"] = [spec("desk-my-settings.spec.ts", "unexpected"), spec("desk-timeline.spec.ts", "expected", "skipped"),
                          spec("desk-timeline-two.spec.ts", "passed")]
        with open(rp, "w") as f:
            json.dump(rep2, f)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            acceptance(argparse.Namespace(map=m2, report=rp, target="karat", mode="report", log=None, only=[2, 4]))
        check("a failed acceptance wins, partly skipped is ok", buf.getvalue().splitlines(), [
            "acceptance:2\tFAILED\tkarat 1 tests, 0 skipped; spec desk-user-role.spec.ts is not in the report (report)",
            "acceptance:4\tok\tkarat 3 tests, 1 skipped (report)",
        ])
        # K-M5-60: the budget follows the gate (M5 55 minutes, M4 45 minutes); `--budget` overrides it.
        check("budget M4", budget_for("M4"), 2700)
        check("budget M5", budget_for("M5"), 3300)
        check("budget without a milestone", budget_for(None), 2700)

        def ns(**kw):
            base = dict(history=hist, ci_dir=d, milestone=None, full_only=False, since=None, until=None, last=None,
                        budget=None, add=0.0, json=None)
            base.update(kw)
            return argparse.Namespace(**base)

        runs = read_history(hist)
        check("budget reference: the last full run", resolve_budget(ns(), runs), (3300.0, "M5"))
        check("budget reference: --milestone", resolve_budget(ns(milestone="M4"), runs), (2700.0, "M4"))
        check("--budget overrides", resolve_budget(ns(budget=1800.0), runs), (1800.0, "M5"))
        check("budget reference without a full run", resolve_budget(ns(), [r for r in runs if not is_full(r)]), (2700.0, None))
        for kw, want in ((dict(milestone="M5"), "budget of 3300 s (55 minutes, gate M5)"),
                         (dict(milestone="M4"), "budget of 2700 s (45 minutes, gate M4)")):
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                report(ns(**kw))
            check(f"budget heading {kw}", want in buf.getvalue(), True)
        # server-latency (M5-D11 e): fake JSON logs of two processes. Probe of B by user `u` 200 -> revoke on A -> first
        # request on B 403 (+80 ms); grant -> one stale request on B (403), then 200 (+300 ms); a savedocs without a
        # probe after it is skipped; a write with status 417 is ignored.
        def req(ts, ms, path, status, user):
            return json.dumps({"timestamp": ts, "level": "INFO", "fields": {"message": "request"}, "target": "karat_http",
                               "span": {"duration_ms": ms, "method": "GET", "path": path, "queries": 1,
                                        "site": "karat.localhost", "status": status, "user": user, "name": "request"},
                               "spans": []})

        pm = "/api/method/frappe.core.page.permission_manager.permission_manager.update"
        kr = "/api/resource/KT%20Restricted"
        la, lb = os.path.join(d, "a.log"), os.path.join(d, "b.log")
        with open(la, "w") as f:
            f.write("not json\n" + "\n".join([
                req("2026-12-19T10:00:01.000000Z", 20.0, pm, 200, "Administrator"),
                req("2026-12-19T10:00:02.000000Z", 20.0, pm, 417, "Administrator"),
                req("2026-12-19T10:00:03.000000Z", 20.0, pm, 200, "Administrator"),
                req("2026-12-19T10:00:05.000000Z", 20.0, "/api/method/frappe.desk.form.save.savedocs", 200, "Administrator"),
                req("2026-12-19T10:00:05.500000123Z", 5.0, "/api/method/ping", 200, "Guest"),
            ]) + "\n")
        with open(lb, "w") as f:
            f.write("\n".join([
                req("2026-12-19T10:00:00.510000Z", 10.0, kr, 200, "u"),
                req("2026-12-19T10:00:01.090000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:01.500000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:03.110000Z", 10.0, kr, 403, "u"),
                req("2026-12-19T10:00:03.310000Z", 10.0, kr, 200, "u"),
                req("2026-12-19T10:00:04.000000Z", 10.0, "/api/resource/KT%20Simple", 403, "u"),
            ]) + "\n")
        ra, rb = read_requests(la), read_requests(lb)
        check("read_requests", (len(ra), len(rb), ra[0][2], round(ra[0][1] - ra[0][0], 3)), (5, 6, pm, 0.02))
        lines, data = server_latency(ra, rb)
        check("server-latency lines", lines, [
            "- update (Administrator) -> u: 200 -> 403 at B request 1 after the commit, +80 ms",
            "- update (Administrator) -> u: 403 -> 200 at B request 2 after the commit, +300 ms, 1 stale",
            "server-latency\tok\tserver side: 2 writes with a change, latency p50 190 ms max 300 ms (limit 2000), "
            "1 stale B requests",
        ])
        check("server-latency limit", server_latency(ra, rb, limit_ms=250.0)[1]["result"], "FAILED")
        check("server-latency other probe", server_latency(ra, rb, probe_re=r"KT%20Simple$")[1]["result"], "missing")
    # Midnight guard (K-M5-74) with a fake clock.
    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        full = "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"
        rows = [
            ("W", "r1", "gate", f"M5 {full}", "-"), ("W", "r1", "oracle", "ok", "8s"), ("W", "r1", "rust", "ok", "300s"),
            ("W", "r1", "e2e-oracle", "ok", "322s"), ("W", "r1", "audit", "ok", "3s"),
            ("W", "r1", "prepare:e2e-karat", "ok", "10s"), ("W", "r1", "difftest:self-check", "ok", "1400s"),
            ("W", "r1", "difftest:profile", "ciopt ok wait 20s", "60s"),
            ("W", "r1", "difftest:oracle-vs-karat", "FAILED", "940s"), ("W", "r1", "difftest", "FAILED", "2400s"),
            ("X", "r2", "gate", f"M5 {full}", "-"),
            ("X", "r2", "difftest:offset", "self-check start 350 end 1800", "-"),
            ("X", "r2", "difftest:offset", "oracle-vs-karat start 1800 end 2800", "-"),
        ]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        runs = read_history(hist)
        check("derived offsets W", run_offsets(runs[0]),
              {"self-check": (343.0, 1743.0, 1400.0), "oracle-vs-karat": (1763.0, 2703.0, 940.0)})
        check("offset row X", run_offsets(runs[1])["oracle-vs-karat"], (1800.0, 2800.0, 1000.0))
        proj, n = midnight_projection(runs, "M5")
        check("projection", (n, proj["self-check"][0], proj["oracle-vs-karat"][1]), (2, 343.0, 2800.0))

        def at(hms, day=19):
            h, m = map(int, hms.split(":"))
            return datetime.datetime(2026, 12, day, h, m, tzinfo=WIB).timestamp()

        # M5 projection: self-check starts at >= 343 s, ends at p95 1800; oracle vs Karat starts at >= 1763, ends at p95
        # 2800; margin 300 at both ends. 23:00: oracle vs Karat until 23:51:40 -> passes.
        check("full 22:00", midnight_decision(runs, "full", at("22:00"), milestone="M5")[0], True)
        check("full 23:00", midnight_decision(runs, "full", at("23:00"), milestone="M5")[0], True)
        ok, det = midnight_decision(runs, "full", at("23:20"), milestone="M5")
        check("full 23:20", (ok, det.endswith("crosses 00:00 WIB: oracle-vs-karat")), (False, True))
        # 23:40: self-check 23:40:43-00:15 crosses midnight; oracle vs Karat 00:04:23-00:31:40 is entirely after
        # midnight.
        ok, det = midnight_decision(runs, "full", at("23:40"), milestone="M5")
        check("full 23:40", (ok, det.endswith("crosses 00:00 WIB: self-check")), (False, True))
        check("full 00:10", midnight_decision(runs, "full", at("00:10", 20), milestone="M5")[0], True)
        # The self-check starts right away: 23:59:30 crosses 00:00 even though old runs started it 343 s after the start
        # of the run.
        ok, det = midnight_decision(runs, "full", at("23:59") + 30, milestone="M5")
        check("full 23:59:30", (ok, det.endswith("crosses 00:00 WIB: self-check")), (False, True))
        # The start margin does not pull an interval into the previous day, also not for an oracle vs Karat that starts
        # at < 300 s.
        quick = [{"stages": full.split(), "milestone": "M5", "stamp": "Y", "lines": [
            ("difftest:offset", "self-check start 12 end 1800", "-"),
            ("difftest:offset", "oracle-vs-karat start 200 end 1500", "-")]}]
        check("full 00:01 after a run with an early self-check",
              midnight_decision(quick, "full", at("00:01", 20), milestone="M5")[0], True)
        check("start of the full interval", midnight_decision(runs, "full", at("22:00"), milestone="M5")[1].split(" WIB")[0],
              "full: projection self-check 19 22:00:00-19 22:35:00")
        # Check when a part starts: [now, now + p95 duration + 300].
        check("ovk 23:40", midnight_decision(runs, "oracle-vs-karat", at("23:40"))[0], False)
        check("ovk 23:30", midnight_decision(runs, "oracle-vs-karat", at("23:30"))[0], True)
        check("self 23:35", midnight_decision(runs, "self-check", at("23:35"))[0], False)
        check("self 23:30", midnight_decision(runs, "self-check", at("23:30"))[0], True)
        check("defaults without history", midnight_projection([], "M5"), (MIDNIGHT_DEFAULT, 0))
        check("unknown part", midnight_cmd(argparse.Namespace(history=hist, part="x", now=0.0, margin=1.0,
                                                              milestone=None)), 2)
    # K-M5-82 c: time limit of background stages. Samples are only `background:<stage>` ok of the same gate, the last
    # 10; FAILED (a hang of 3,081 s) and other gates do not count; history < 3 samples = fixed value; floor 600 s.
    with tempfile.TemporaryDirectory() as d:
        hist = os.path.join(d, "history.tsv")
        rows = []
        for i, v in enumerate([307, 308, 356, 344]):
            rows += [(f"M{i}", "r", "gate", "M5 difftest e2e-karat backup-rt", "-"),
                     (f"M{i}", "r", "background:backup-rt", "ok", f"{v}s"),
                     (f"M{i}", "r", "background:e2e-karat", "ok", "350s")]
        rows += [("G", "r", "gate", "M5 difftest e2e-karat backup-rt", "-"),
                 ("G", "r", "background:backup-rt", "FAILED", "3081s"),
                 ("G", "r", "background:backup-rt", "FAILED time-limit 712s", "900s")]
        for i, v in enumerate([5, 131, 134, 145]):
            rows += [(f"Q{i}", "r", "gate", "M4 difftest e2e-karat rust-db", "-"),
                     (f"Q{i}", "r", "background:rust-db", "ok", f"{v}s")]
        rows += [(f"R{i}", "r", "background:rust-db", "ok", "200s") for i in range(2)]  # runs without a gate row
        rows += [(f"S{i}", "r", "gate", "M5 difftest rust-db", "-") for i in range(12)]
        rows += [(f"S{i}", "r", "background:rust-db", "ok", f"{200 * (i + 1)}s") for i in range(12)]
        with open(hist, "w") as f:
            for r in rows:
                f.write("\t".join(r) + "\n")
        runs = read_history(hist)
        check("limit backup-rt M5", bg_limit(runs, "backup-rt", "M5"),
              (712, "p95 356 s x2 of 4 samples background:backup-rt ok gate M5"))
        # M4 rust-db: p95 145 x2 = 290 < the floor of that stage 2700; e2e-oracle in M3: 290 < the general floor 600.
        check("limit, floor", bg_limit(runs, "rust-db", "M4"),
              (2700, "p95 145 s x2 of 4 samples background:rust-db ok gate M4, floor 2700 s"))
        m3 = [{"milestone": "M3", "lines": [("background:e2e-oracle", "ok", f"{v}s")]} for v in (131, 134, 145)]
        check("limit, general floor", bg_limit(m3, "e2e-oracle", "M3"),
              (600, "p95 145 s x2 of 3 samples background:e2e-oracle ok gate M3, floor 600 s"))
        # 12 M5 samples 200..2400: the last 10 are 600..2400, p95 2400 -> 4800.
        check("limit, last 10 samples", bg_limit(runs, "rust-db", "M5")[0], 4800)
        check("limit rust-cli without samples", bg_limit(runs, "rust-cli", "M6")[0], 2700)
        check("limit with too few samples", bg_limit(runs, "e2e-oracle", "M5"),
              (1200, "fixed 1200 s: 0 samples background:e2e-oracle ok gate M5 < 3"))
        check("limit: other gates do not count", bg_limit(runs, "e2e-karat", "M4")[0], 1200)
        check("limit, all gates", bg_limit(runs, "e2e-karat")[0], 700)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = bg_limit_cmd(argparse.Namespace(history=os.path.join(d, "missing.tsv"), stage="rust-db",
                                                 milestone="M5"))
        check("limit without history", (rc, buf.getvalue().split("\t")[:2]), (0, ["time-limit", "2700"]))
    self_test_words(check)
    self_test_m6(check)
    for f in fails:
        print("FAILED:", f, file=sys.stderr)
    print(f"ci-stats --self-test: {len(fails)} failed")
    return 1 if fails else 0


def main(argv):
    if argv[:1] == ["--self-test"]:
        return self_test()
    if argv[:1] == ["server-latency"]:
        p = argparse.ArgumentParser(prog="ci-stats.py server-latency")
        p.add_argument("--a", required=True, help="JSON log of karat serve process A (writer)")
        p.add_argument("--b", required=True, help="JSON log of karat serve process B (reader)")
        p.add_argument("--write", default=WRITE_RE)
        p.add_argument("--probe", default=PROBE_RE)
        p.add_argument("--limit-ms", dest="limit_ms", type=float, default=2000.0, help="latency limit in ms")
        p.add_argument("--json")
        return latency_cmd(p.parse_args(argv[1:]))
    if argv[:1] == ["midnight"]:
        p = argparse.ArgumentParser(prog="ci-stats.py midnight")
        p.add_argument("--history", default="target/ci/history.tsv")
        p.add_argument("--part", dest="part", required=True, choices=["full", "self-check", "oracle-vs-karat"])
        p.add_argument("--now", type=float, required=True, help="epoch seconds (a fake clock for tests)")
        p.add_argument("--margin", type=float, default=MIDNIGHT_MARGIN)
        p.add_argument("--milestone")
        return midnight_cmd(p.parse_args(argv[1:]))
    if argv[:1] == ["time-limit"]:
        p = argparse.ArgumentParser(prog="ci-stats.py time-limit")
        p.add_argument("--history", default="target/ci/history.tsv")
        p.add_argument("--stage", dest="stage", required=True, help="stage name, or `run`")
        p.add_argument("--milestone")
        p.add_argument("--front", dest="front", action="store_true", help="foreground stage (M6-D4)")
        return bg_limit_cmd(p.parse_args(argv[1:]))
    if argv[:1] and argv[0] in M6_COMMANDS:
        return m6_main(argv)
    if argv[:1] == ["acceptance"]:
        p = argparse.ArgumentParser(prog="ci-stats.py acceptance")
        p.add_argument("--map", required=True)
        p.add_argument("--report")
        p.add_argument("--target", default="karat")
        p.add_argument("--mode", default="gated", choices=["gated", "report"])
        p.add_argument("--log", action="append")
        p.add_argument("--only", action="append", type=int)
        return acceptance(p.parse_args(argv[1:]))
    p = argparse.ArgumentParser(prog="ci-stats.py")
    p.add_argument("--history", default="target/ci/history.tsv")
    p.add_argument("--ci-dir", default="target/ci")
    p.add_argument("--milestone")
    p.add_argument("--full-only", action="store_true")
    p.add_argument("--since")
    p.add_argument("--until")
    p.add_argument("--last", type=int)
    p.add_argument("--budget", type=float, default=None, help="seconds; the default depends on the gate (BUDGETS, K-M5-60)")
    p.add_argument("--add", type=float, default=0.0)
    p.add_argument("--json")
    return report(p.parse_args(argv))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
