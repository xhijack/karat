#!/usr/bin/env bash
# Checker of the closing documents of M4 (docs/m4/plan.md M4-D23 b, section 11 item 7; docs/m4/decisions.md K-G4-5,
# K-G4-7). Called by the stage `rust` of scripts/ci.sh if KARAT_MILESTONE >= M4 (after `--self-test`).
#
#   scripts/check-m4-docs.sh [--mode auto|draft|pre-stamp|final] [--final] [--root DIR] [--stamp-rev REV]
#                                               (--stamp-rev only for the --self-test cases, which set
#                                               CHECK_M4_DOCS_SELF_TEST=1; otherwise it is refused with code 2,
#                                               review G1 B11; default the M4 stamp commit)
#   scripts/check-m4-docs.sh --self-test        negative tests: fake documents must be rejected, valid documents
#                                               accepted (CHECK_M4_DOCS_VERBOSE=1 prints the output of every case)
#
# Mode (default `auto` = the value of the line `Status dokumen: <draf|pra-stempel|final>` in docs/m4/report.md):
#   draft        blanks `{{diisi S18b:<category>: ...}}` may remain (counted per category). A difference in registry/DEV
#                numbers between the report and the registry is only a WARNING (parallel agents are still writing the
#                registry).
#   pre-stamp    used by S18b for the three closing CI runs: only blanks of the category `stempel` (stamps of the three
#                runs, stamp commit, cost up to the cut-off point) may remain; the official bench numbers must be
#                filled in.
#   final        no blanks at all; used after the stamp commit (`scripts/ci.sh rust` for the final HEAD,
#                M4-D23 c). `--final` = `--mode final`.
# Blank categories: `bench` (official bench numbers of S18b), `gelombang5` (merged handoffs of wave 5 before the three
# runs), `stempel` (filled in in the stamp commit).
#
# What is checked (an error in all modes unless stated otherwise):
#  1. docs/m4/report.md: the document status line, the required sections (bench.md 7.6 and plan section 11: summary and
#     recommendation, acceptance, speed, cost, performance, deviations, quality, CI time, differences from SPEC, risks,
#     pending user decisions, manual actions, stamp), the subsections "Rekomendasi" and "Status acceptance 3".
#  2. The status statement of acceptance 3 (plan section 11 item 7): the decision table E-15, E-21, U4a, U4b. "lulus"
#     only if all four have the status "diputuskan user ...", otherwise "lulus bersyarat ..." that names every pending
#     decision, and the cell "Baris yang bergantung" of a pending decision must equal the machine count: E-15 = the
#     number of registry rows, E-21 = rows with `Permanen (SPEC.md:<n>)` in the column "Dihapus di", U4a = rows of the
#     ADR 0003 table "Registri yang bertahan melewati M4" that name U4a, U4b = rows of the ADR 0003 table "Pengecualian
#     biaya bernama" that name U4b. The status in the report must agree with docs/spec-errata.md (E-15, E-21) and ADR
#     0003 (U4b).
#  3. The report line `Angka registri: ...` = the count of docs/stubs.md (rows, column Kelas), ADR 0003 (named cost
#     exceptions, origin M3/U4b), and docs/deviations.md (number of DEV rows, highest number). The Status section of
#     CLAUDE.md states the same number of registry rows and the same `DEV-1..<highest>`. A warning in mode draft. Once
#     the report has the section "## 14. Keputusan Gate 2" (K-M5-5, docs/m5/decisions.md), the three registries and the
#     CLAUDE.md Status checks of this item and item 7 are read at the M4 stamp commit `9f123c9` (`git show`), not the
#     working tree, because the DEV/stub rows of M5 add to the registry after the stamp. An unreadable stamp = an error.
#     The Gate 2 checks of item 9 stay on the working tree.
#  4. Every scenario path in backticks in the report (`desk/...`, `read/...`, `write/...`, `auth/...`, `www/...`) exists
#     as scenarios/<path>.yaml or a directory (review G4 D-4). The text "7 dari 17" is not in the report or the errata
#     (review G4 D-5).
#  5. docs/spec-errata.md has E-16..E-21; E-20 has the status of a proposal waiting for Gate 2 (K-G4-3) as long as the
#     report has no section "## 14. Keputusan Gate 2", and the status "diterima user" after that.
#  6. docs/bench.md has the decision lines for throughput, p99 getdoc and idle memory (M4-D23 b). In the modes pre-stamp
#     and final every line names the raw data stamp `target/bench/<stamp>/` whose summary is in
#     docs/bench/*<stamp>*.tsv.
#  7. The Status section of CLAUDE.md (review G4 D-9): M4 status, port 8023, no `M3-D18`.
#  8. The blanks `{{diisi S18b:...}}` in the report, bench.md, CHANGELOG.md, CLAUDE.md, spec-errata.md, upstream-map.md,
#     ADR 0003 and handoff-keputusan.md according to the mode.
#  9. Gate 2 decisions (after the user decided, 13 Dec 2026): an acceptance 3 decision with the status "diputuskan user
#     ..." is only valid if the report has the section "## 14. Keputusan Gate 2" with the line "Diputuskan user
#     <tanggal>." and a table that names E-15, E-20, E-21, U4a and U4b. If that section exists: the four acceptance 3
#     decisions are decided by the user; every status cell of the table in section 11 starts with "diputuskan user"; the
#     rows E-14..E-21 of docs/spec-errata.md have the status "diterima user" without "menunggu Gate 2/keputusan/user";
#     the table "Pengecualian biaya bernama" of ADR 0003 is without "menunggu Gate 2"; the Status section of CLAUDE.md
#     is without "menunggu keputusan Gate 2".
# Last output line: a one-line summary (recorded by scripts/ci.sh in target/ci/history.tsv).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

if [ "${1:-}" = --self-test ]; then
  exec python3 -I - --self-test "$here/check-m4-docs.sh" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
fi
args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --root) root="$2"; shift 2 ;;
    --mode) args+=(--mode "$2"); shift 2 ;;
    --final) args+=(--mode final); shift ;;
    --stamp-rev)
      # Review G1 B11: the M4 stamp commit may only be replaced by the negative tests of --self-test (temporary repo),
      # so that the K-M5-5 check in ci.sh cannot be pointed to another commit.
      if [ "${CHECK_M4_DOCS_SELF_TEST:-}" != 1 ]; then
        echo "check-m4-docs: --stamp-rev is only for --self-test" >&2
        exit 2
      fi
      args+=(--stamp-rev "$2"); shift 2 ;;
    *) echo "check-m4-docs: unknown argument: $1" >&2; exit 2 ;;
  esac
done
exec python3 -I - --root "$root" "${args[@]}" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
exit 2
# ===== PYTHON =====
import os
import re
import subprocess
import sys
import tempfile

PLACEHOLDER = re.compile(r"\{\{diisi S18b:([a-z0-9]+):[^}]*\}\}")
CATEGORIES = ("bench", "gelombang5", "stempel")
MODES = ("draft", "pre-stamp", "final")
# The documents are Indonesian: value of the line `Status dokumen` -> mode.
DOC_MODES = {"draf": "draft", "pra-stempel": "pre-stamp", "final": "final"}
ALLOWED = {"draft": set(CATEGORIES), "pre-stamp": {"stempel"}, "final": set()}
SECTIONS = [
    "## 1. Ringkasan dan rekomendasi",
    "## 2. Acceptance M4 dan DoD",
    "## 3. Kecepatan aktual",
    "## 4. Biaya",
    "## 5. Performa (NFR-2)",
    "## 6. Deviasi, errata, dan stub",
    "## 7. Mutu",
    "## 8. Waktu CI",
    "## 9. Beda dari SPEC",
    "## 10. Risiko dan batas yang diketahui",
    "## 11. Keputusan user yang menunggu",
    "## 12. Tindakan manual user",
    "## 13. Stempel penutupan",
]
SUBSECTIONS = ["### Rekomendasi", "### Status acceptance 3"]
DECISIONS = ("E-15", "E-21", "U4a", "U4b")
GATE2 = "## 14. Keputusan Gate 2"
GATE2_IDS = ("E-15", "E-20", "E-21", "U4a", "U4b")
GATE2_ERRATA = ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-20", "E-21")
PENDING = re.compile(r"menunggu (Gate 2|keputusan|user)", re.I)
SCANNED = [
    "docs/m4/report.md",
    "docs/bench.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "docs/spec-errata.md",
    "docs/upstream-map.md",
    "docs/adr/0003-stub-m1-melewati-m4.md",
    "docs/m4/handoff-keputusan.md",
]
STUB_ID = re.compile(r"\bS-[A-Z]+-\d+\b")
SCEN = re.compile(r"`((?:desk|read|write|auth|www)/[A-Za-z0-9_./-]+?)(#\d+)?`")
STAMP = re.compile(r"\b\d{8}T\d{6}Z\b")
# The M4 stamp commit (docs/m4/report.md section 13; K-M5-5): source of the registry numbers and the CLAUDE.md status
# after Gate 2.
M4_STAMP_REV = "9f123c9"
STAMPED = ("docs/stubs.md", "docs/adr/0003-stub-m1-melewati-m4.md", "docs/deviations.md", "CLAUDE.md")


def cells(line):
    return [c.strip() for c in line.strip().strip("|").split(" | ")]


def read(root, rel):
    try:
        with open(os.path.join(root, rel), encoding="utf-8") as f:
            return f.read()
    except FileNotFoundError:
        return None


def read_at(root, rev, rel):
    """Content of rel at commit rev through `git show`; (None, message) if it cannot be read."""
    try:
        p = subprocess.run(["git", "-C", root, "show", f"{rev}:{rel}"], capture_output=True, text=True)
    except OSError as e:
        return None, str(e)
    if p.returncode != 0:
        return None, (p.stderr.strip().splitlines() or ["git show failed"])[-1]
    return p.stdout, None


def section(text, heading_prefix, level="## "):
    """Content of the section whose heading starts with heading_prefix, up to the next heading of the same level."""
    out, inside = [], False
    for line in text.splitlines():
        if line.startswith(level) or (level == "### " and line.startswith("## ")):
            if inside:
                break
            inside = line.startswith(heading_prefix)
            continue
        if inside:
            out.append(line)
    return "\n".join(out)


def registry(stubs):
    rows, header = {}, None
    for line in stubs.splitlines():
        if line.startswith("| ID |"):
            header = cells(line)
        elif line.startswith("| S-") and header:
            c = cells(line)
            rows[c[0]] = dict(zip(header, c))
            rows[c[0]]["_last"] = c[-1]
    return rows


def adr_table(adr, title):
    out = {}
    for line in section(adr, "## " + title).splitlines():
        if line.startswith("| S-"):
            out[cells(line)[0]] = line
    return out


def check(root, mode_arg, stamp_rev=M4_STAMP_REV):
    errors, warnings = [], []
    report = read(root, "docs/m4/report.md")
    if report is None:
        return ["docs/m4/report.md does not exist"], [], "?", {}
    m = re.search(r"^Status dokumen: (\S+)\s*$", report, re.M)
    declared = m.group(1) if m else None
    if declared not in DOC_MODES:
        errors.append(f"report.md: the line 'Status dokumen: <{'|'.join(DOC_MODES)}>' is missing or invalid "
                      f"({declared!r})")
    # An explicit mode can only make the document status stricter, not looser; an invalid status = final.
    mode = DOC_MODES.get(declared, "final")
    if mode_arg != "auto" and MODES.index(mode_arg) > MODES.index(mode):
        mode = mode_arg
    soft = warnings if mode == "draft" else errors

    # 1. required sections
    heads = [l for l in report.splitlines() if l.startswith("## ") or l.startswith("### ")]
    for s in SECTIONS + SUBSECTIONS:
        if not any(h.startswith(s) for h in heads):
            errors.append(f"report.md: required section missing: {s!r}")

    stubs = read(root, "docs/stubs.md") or ""
    adr = read(root, "docs/adr/0003-stub-m1-melewati-m4.md") or ""
    devs = read(root, "docs/deviations.md") or ""
    errata = read(root, "docs/spec-errata.md") or ""
    claude = read(root, "CLAUDE.md") or ""
    bench = read(root, "docs/bench.md") or ""
    rows = registry(stubs)
    if not rows:
        errors.append("docs/stubs.md: the registry is empty or has no header '| ID |'")
    exc = adr_table(adr, "Pengecualian biaya bernama")
    surviving = adr_table(adr, "Registri yang bertahan melewati M4")
    if not exc:
        errors.append("ADR 0003: the table 'Pengecualian biaya bernama' is empty")
    expected = {
        "E-15": None,
        "E-21": {i for i, r in rows.items() if "Permanen (SPEC.md:" in r["_last"]},
        "U4a": {i for i, l in surviving.items() if "U4a" in l},
        "U4b": {i for i, l in exc.items() if "U4b" in l},
    }

    # 2. status acceptance 3
    acc = section(report, "### Status acceptance 3", "### ")
    status = {}
    dep = {}
    for line in acc.splitlines():
        if line.startswith("| ") and cells(line)[0] in DECISIONS:
            c = cells(line)
            if len(c) < 3:
                errors.append(f"report.md: the decision row {c[0]} has fewer than three columns")
                continue
            status[c[0]] = c[1]
            dep[c[0]] = c[2]
    for d in DECISIONS:
        if d not in status:
            errors.append(f"report.md: the table 'Status acceptance 3' has no row {d}")
    decided = {d for d, s in status.items() if s.lower().startswith("diputuskan user")}
    pending = [d for d in DECISIONS if d in status and d not in decided]
    gate2 = any(h.startswith(GATE2) for h in heads)
    if decided and not gate2:
        errors.append(f"report.md: {', '.join(sorted(decided))} has the status 'diputuskan user' without the section "
                      f"{GATE2!r}")
    sm = re.search(r"^Status acceptance 3: \*\*(.+?)\*\*", acc, re.M)
    if not sm:
        errors.append("report.md: the statement 'Status acceptance 3: **...**' is missing")
    else:
        stmt = sm.group(1).strip()
        if not pending and len(status) == len(DECISIONS):
            if stmt != "lulus":
                errors.append(f"report.md: the user has decided all acceptance 3 decisions, the statement must be "
                              f"'lulus', not {stmt!r}")
        elif not stmt.startswith("lulus bersyarat"):
            errors.append(f"report.md: decisions are waiting for the user ({', '.join(pending)}), the statement must "
                          f"be 'lulus bersyarat ...', not {stmt!r}")
        else:
            named = set(re.findall(r"E-15|E-21|U4a|U4b", stmt))
            if "U4a/U4b" in stmt:
                named |= {"U4a", "U4b"}
            for d in pending:
                if d not in named:
                    errors.append(f"report.md: the statement 'lulus bersyarat' does not name {d}, which is pending")
            for d in named & decided:
                errors.append(f"report.md: the statement 'lulus bersyarat' names {d}, which the user has decided")
    for d in pending:
        cell = dep.get(d, "")
        if d == "E-15":
            if not re.search(rf"\b{len(rows)} baris\b", cell):
                soft.append(f"report.md: the rows that depend on E-15 must state '{len(rows)} baris' of the registry")
        else:
            got = set(STUB_ID.findall(cell))
            if got != expected[d]:
                errors.append(f"report.md: rows that depend on {d}: report {sorted(got)}, machine count "
                              f"{sorted(expected[d])}")
    # agrees with the errata and the ADR
    for d in ("E-15", "E-21"):
        row = next((l for l in errata.splitlines() if l.startswith(f"| {d} |")), None)
        if row is None:
            errors.append(f"docs/spec-errata.md: the row {d} is missing")
        elif d in decided and re.search(r"menunggu", row, re.I):
            errors.append(f"report.md says that the user decided {d}, but docs/spec-errata.md still has 'menunggu'")
    if "U4b" in decided and any("menunggu Gate 2" in l for i, l in exc.items() if "U4b" in l):
        errors.append("report.md says that the user decided U4b, but ADR 0003 still has 'menunggu Gate 2'")

    # 3. registry numbers. After Gate 2 (K-M5-5): the registries and the CLAUDE.md status at the M4 stamp commit.
    r_rows, r_exc, r_devs, r_claude, src = rows, exc, devs, claude, ""
    if gate2:
        src = f" (M4 stamp {stamp_rev})"
        at = {}
        for rel in STAMPED:
            text, err = read_at(root, stamp_rev, rel)
            if text is None:
                errors.append(f"{rel} at the M4 stamp {stamp_rev} cannot be read (git show): {err}")
            at[rel] = text or ""
        r_rows = registry(at["docs/stubs.md"])
        r_exc = adr_table(at["docs/adr/0003-stub-m1-melewati-m4.md"], "Pengecualian biaya bernama")
        r_devs = at["docs/deviations.md"]
        r_claude = at["CLAUDE.md"]
    classes = {}
    for r in r_rows.values():
        classes[r.get("Kelas", "?")] = classes.get(r.get("Kelas", "?"), 0) + 1
    dev_ids = sorted(int(x) for x in re.findall(r"^\| DEV-(\d+) \|", r_devs, re.M))
    computed = {
        "rows": len(r_rows), "d4": classes.get("D-4", 0), "silent": classes.get("diam", 0),
        "d4silent": classes.get("D-4+diam", 0), "exc": len(r_exc),
        "exc_m3": sum(1 for l in r_exc.values() if re.search(r"Usulan M3", l)),
        "exc_u4b": sum(1 for l in r_exc.values() if "U4b" in l), "dev": len(dev_ids),
        "devmax": dev_ids[-1] if dev_ids else 0,
    }
    am = re.search(r"^Angka registri: (\d+) baris stub \(D-4 (\d+), diam (\d+), D-4\+diam (\d+)\); (\d+) pengecualian "
                   r"biaya bernama \((\d+) asal M3, (\d+) U4b\); (\d+) baris DEV \(DEV-1\.\.DEV-(\d+)\b", report, re.M)
    if not am:
        errors.append("report.md: the line 'Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k pengecualian "
                      "biaya bernama (x asal M3, y U4b); n baris DEV (DEV-1..DEV-m; ...' is missing")
    else:
        keys = ["rows", "d4", "silent", "d4silent", "exc", "exc_m3", "exc_u4b", "dev", "devmax"]
        for k, v in zip(keys, am.groups()):
            if int(v) != computed[k]:
                soft.append(f"report.md 'Angka registri': {k} = {v}, machine count{src} {computed[k]}")
    r_st = section(r_claude, "## Status")
    if not r_st:
        errors.append(f"CLAUDE.md{src}: the section '## Status' is missing")
    else:
        if not re.search(r"^- \*\*M4\*\*", r_st, re.M):
            errors.append(f"CLAUDE.md{src} Status: no item '- **M4**'")
        if "8023" not in r_claude:
            errors.append(f"CLAUDE.md{src}: port 8023 (process B of e2e-karat, KARAT_URL_B) is not named")
        if "M3-D18" in r_st:
            errors.append(f"CLAUDE.md{src} Status: still names M3-D18 (parallel work of M4: M4-D5, docs/m4/owners.tsv)")
        if f"DEV-1..{computed['devmax']}" not in r_st:
            soft.append(f"CLAUDE.md{src} Status: does not name DEV-1..{computed['devmax']}")
        if not re.search(rf"\b{computed['rows']} baris\b", r_st):
            soft.append(f"CLAUDE.md{src} Status: does not state the registry size '{computed['rows']} baris'")
    # Gate 2 check of item 9 on the CLAUDE.md of the working tree.
    st = section(claude, "## Status")

    # 4. scenario paths and stale numbers
    for mm in SCEN.finditer(report):
        p = mm.group(1).rstrip("/")
        # Scenario names have no dot; an upstream path (`desk/search.py`) is written with the prefix `frappe/` or has an
        # extension.
        if "." in p:
            continue
        if not (os.path.isfile(os.path.join(root, "scenarios", p + ".yaml"))
                or os.path.isdir(os.path.join(root, "scenarios", p))):
            errors.append(f"report.md: the scenario `{p}` does not exist (scenarios/{p}.yaml)")
    for rel, text in (("docs/m4/report.md", report), ("docs/spec-errata.md", errata)):
        if "7 dari 17" in text:
            errors.append(f"{rel}: stale number '7 dari 17' (review G4 D-5; use the final number of handoff-wave4 "
                          f"section 6)")

    # 5. errata
    for e in ("E-16", "E-17", "E-18", "E-19", "E-20", "E-21"):
        row = next((l for l in errata.splitlines() if l.startswith(f"| {e} |")), None)
        if row is None:
            errors.append(f"docs/spec-errata.md: the row {e} is missing")
        elif e == "E-20" and not gate2 and not re.search(r"usulan, menunggu Gate 2", row):
            errors.append("docs/spec-errata.md: E-20 must have the status 'usulan, menunggu Gate 2' (K-G4-3) as long "
                          f"as the report has no section {GATE2!r}")

    # 6. bench decisions
    for label in ("Putusan throughput", "Putusan p99 getdoc", "Putusan memori idle"):
        line = next((l for l in bench.splitlines() if l.startswith(f"- **{label}**")), None)
        if line is None:
            errors.append(f"docs/bench.md: the line '- **{label}**' is missing")
            continue
        if mode == "draft":
            continue
        bdir = os.path.join(root, "docs/bench")
        tsvs = [f for f in os.listdir(bdir) if f.endswith(".tsv")] if os.path.isdir(bdir) else []
        ok = False
        for raw in re.findall(r"target/bench/([^/` ]+)/", line):
            core = STAMP.search(raw)
            if core and any(core.group(0) in f for f in tsvs):
                ok = True
        if not ok:
            errors.append(f"docs/bench.md: '{label}' names no raw data stamp target/bench/<stamp>/ whose summary is "
                          f"in docs/bench/")

    # 9. Gate 2 decisions
    if gate2:
        g2 = section(report, GATE2)
        if not re.search(r"^Diputuskan user \d{1,2} \S+ \d{4}\b", g2, re.M):
            errors.append(f"report.md {GATE2!r}: the line 'Diputuskan user <tanggal>.' is missing")
        g2rows = [l for l in g2.splitlines() if l.startswith("| ") and not l.startswith("| ---")]
        if len(g2rows) < 2:
            errors.append(f"report.md {GATE2!r}: the decision table is empty")
        g2text = "\n".join(g2rows)
        for d in GATE2_IDS:
            if not re.search(rf"(?<![\w-]){re.escape(d)}\b", g2text):
                errors.append(f"report.md {GATE2!r}: the table does not name {d}")
        for d in pending:
            errors.append(f"report.md: the section {GATE2!r} exists, but the acceptance 3 decision {d} is not "
                          f"'diputuskan user' yet")
        for line in section(report, "## 11. Keputusan user yang menunggu").splitlines():
            if line.startswith("| ") and not line.startswith("| ---") and not line.startswith("| Butir"):
                c = cells(line)
                if not c[-1].lower().startswith("diputuskan user"):
                    errors.append(f"report.md section 11: the status cell of {c[0]!r} does not start with 'diputuskan "
                                  f"user' although the section {GATE2!r} exists")
        for e in GATE2_ERRATA:
            row = next((l for l in errata.splitlines() if l.startswith(f"| {e} |")), None)
            if row is None:
                errors.append(f"docs/spec-errata.md: the row {e} is missing")
            elif "diterima user" not in row or PENDING.search(row):
                errors.append(f"docs/spec-errata.md: {e} must have the status 'diterima user' (without 'menunggu "
                              f"...') after Gate 2")
        for i, line in exc.items():
            if "menunggu Gate 2" in line:
                errors.append(f"ADR 0003 'Pengecualian biaya bernama': {i} still has 'menunggu Gate 2' after Gate 2")
        if re.search(r"menunggu keputusan Gate 2", st or "", re.I):
            errors.append("CLAUDE.md Status: still has 'menunggu keputusan Gate 2' although the report has the Gate 2 "
                          "decisions")

    # 8. blanks
    counts = {}
    for rel in SCANNED:
        text = read(root, rel)
        if text is None:
            if rel != "docs/m4/handoff-keputusan.md":
                errors.append(f"{rel} does not exist")
            continue
        for pm in PLACEHOLDER.finditer(text):
            cat = pm.group(1)
            counts[cat] = counts.get(cat, 0) + 1
            if cat not in CATEGORIES:
                errors.append(f"{rel}: unknown blank category {cat!r}: {pm.group(0)}")
            elif cat not in ALLOWED[mode]:
                errors.append(f"{rel}: unfilled blank in mode {mode}: {pm.group(0)}")
        if re.search(r"\{\{diisi S18b(?!:[a-z0-9]+:)", text):
            errors.append(f"{rel}: S18b blank without the format '{{{{diisi S18b:<category>: ...}}}}'")
    return errors, warnings, mode, counts


def run(root, mode_arg, stamp_rev=M4_STAMP_REV):
    errors, warnings, mode, counts = check(root, mode_arg, stamp_rev)
    for w in warnings:
        print(f"WARNING: {w}", file=sys.stderr)
    for e in errors:
        print(f"FAILED: {e}", file=sys.stderr)
    n = sum(counts.values())
    detail = ", ".join(f"{k} {v}" for k, v in sorted(counts.items())) or "-"
    verdict = "PASSED" if not errors else f"FAILED ({len(errors)} errors)"
    print(f"check-m4-docs: mode {mode}, {n} blanks S18b ({detail}), {len(warnings)} warnings, {verdict}")
    return 0 if not errors else 1


# ---------------------------------------------------------------------------------------------------------------------
# Negative tests (--self-test): minimal fake documents in a temporary directory, in Indonesian like the real ones.
FAKE = {
    "docs/stubs.md": """# Stub

| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
| S-WWW-02 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-WWW-12 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-QUERY-05 | a | b | c | D-4 | pengecualian biaya bernama |
| S-DOC-13 | a | b | c | D-4 | pengecualian biaya bernama |
| S-META-02 | a | b | c | diam | M5 (`SPEC.md:369`) |
""",
    "docs/adr/0003-stub-m1-melewati-m4.md": """# ADR 0003

## Registri yang bertahan melewati M4

| ID | Jangkar SPEC | Kelas guard | Bukti dan status |
| --- | --- | --- | --- |
| S-WWW-02 | - | D-4 | Status gel. 3: footer di-port (U4a) |
| S-WWW-04 | - | D-4 | Status gel. 3: baris dihapus G3 (U4a) |
| S-META-02 | x | diam | y |

## Pengecualian biaya bernama

| ID | Isi | Alasan biaya | Status |
| --- | --- | --- | --- |
| S-DOC-13 | Phone | x | Usulan M3, menunggu Gate 2 |
| S-QUERY-05 | dateutil | x | Usulan M4 (U4b), menunggu Gate 2 |

## Akibat
""",
    "docs/deviations.md": "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n| DEV-1 | a | b | M1 |\n"
                          "| DEV-3 | a | b | M4 |\n",
    "docs/spec-errata.md": "".join(f"| {e} | x | y | z | w | menunggu keputusan user |\n" for e in
                                   ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-21"))
                           + "| E-20 | NFR-2 | x | y | z | usulan, menunggu Gate 2 |\n",
    "CLAUDE.md": "# C\n\n## Status\n\n- **M4** menunggu keputusan Gate 2; registri 5 baris; DEV-1..3; port 8023.\n\n"
                 "## Perintah\n",
    "CHANGELOG.md": "# Changelog\n\n### M4\n- {{diisi S18b:stempel: tiga run}}\n",
    "docs/upstream-map.md": "# Peta\n",
    "docs/bench.md": "# Bench\n\n## 9. Putusan NFR-2 (Gate 2)\n\n"
                     "- **Putusan throughput**: {{diisi S18b:bench: T1}} (`target/bench/s18-20261213T000000Z/`)\n"
                     "- **Putusan p99 getdoc**: lulus (`target/bench/s18-20261213T000000Z/`)\n"
                     "- **Putusan memori idle**: lulus (`target/bench/s18-20261213T000000Z/`)\n",
    "docs/bench/s18-20261213T000000Z.tsv": "titik\tc\n",
    "scenarios/desk/viewers_info.yaml": "name: x\n",
    "scenarios/desk/limited/realtime_doc.yaml": "name: x\n",
}
REPORT = """# M4

Status dokumen: {mode}

## 1. Ringkasan dan rekomendasi

### Rekomendasi

Lanjut.

## 2. Acceptance M4 dan DoD

2c: `desk/viewers_info`, `desk/limited/realtime_doc#30`, `desk/limited/*`.

### Status acceptance 3

Status acceptance 3: **{stmt}**

| Keputusan | Status | Baris yang bergantung |
| --- | --- | --- |
| E-15 | {s15} | semua 5 baris registri |
| E-21 | {s21} | {e21} |
| U4a | {s4a} | S-WWW-02, S-WWW-04 |
| U4b | {s4b} | {u4b} |

## 3. Kecepatan aktual

{{{{diisi S18b:stempel: jam aktif sampai titik potong}}}}

## 4. Biaya
## 5. Performa (NFR-2)

{bench}

## 6. Deviasi, errata, dan stub

Angka registri: {numbers}.

## 7. Mutu
## 8. Waktu CI
## 9. Beda dari SPEC
## 10. Risiko dan batas yang diketahui
## 11. Keputusan user yang menunggu
{s11}
## 12. Tindakan manual user
## 13. Stempel penutupan
{extra}
"""
# `mode` is the value of the document line `Status dokumen` (Indonesian); the option --mode of a case is `cli`.
GOOD = dict(mode="draf", stmt="lulus bersyarat E-15, E-21, dan U4a/U4b", s15="menunggu user",
            s21="menunggu user", s4a="menunggu user (diterapkan ORCH atas delegasi)", s4b="menunggu user",
            e21="S-WWW-02, S-WWW-12", u4b="S-QUERY-05", bench="Angka bench resmi diisi S18b.",
            numbers="5 baris stub (D-4 4, diam 1, D-4+diam 0); 2 pengecualian biaya bernama (1 asal M3, 1 U4b); "
                    "2 baris DEV (DEV-1..DEV-3; DEV-2 tidak dipakai)", extra="", s11="")
# The valid state after Gate 2 (13 Dec 2026): section 14, the four acceptance 3 decisions decided by the user, the cells
# of section 11 decided by the user, the errata E-14..E-21 accepted by the user, ADR 0003 without "menunggu Gate 2",
# CLAUDE.md without "menunggu keputusan Gate 2".
SEC14 = """
## 14. Keputusan Gate 2

Diputuskan user 13 Desember 2026.

| # | Keputusan | Oleh | Isi |
| --- | --- | --- | --- |
| 1 | Lanjut ke M5 | User | Ya |
| 2 | E-14, E-15 | User | Diterima |
| 3 | E-16..E-19, E-21 | User | Diterima |
| 4 | E-20 (NFR-2) | User | Diterima |
| 5 | U4a | User | Dikonfirmasi |
| 6 | Pengecualian (U4b) | User | Disetujui |
"""
S11_DONE = """
| Butir | Isi | Usulan / status |
| --- | --- | --- |
| E-20 | NFR-2 | diputuskan user 13 Des 2026 (Gate 2): diterima. Semula: usulan, menunggu Gate 2 |
| Push | Push | diputuskan user 13 Des 2026 (Gate 2): dilakukan. Semula: menunggu user |
"""
D = "diputuskan user 13 Des 2026 (Gate 2)"
G2_ERRATA = "".join(f"| {e} | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |\n" for e in
                    ("E-14", "E-15", "E-16", "E-17", "E-18", "E-19", "E-20", "E-21"))
G2_FILES = {
    "docs/spec-errata.md": G2_ERRATA,
    "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
        "menunggu Gate 2", "disetujui Gate 2 (13 Des 2026)"),
    "CLAUDE.md": FAKE["CLAUDE.md"].replace("menunggu keputusan Gate 2", "Gate 2 diputuskan 13 Des 2026"),
}
G2_KW = dict(stmt="lulus", s15=D, s21=D, s4a=D, s4b=D, s11=S11_DONE, extra=SEC14)


def self_test(script):
    cases = []

    def case(name, want_rc, cli="auto", files=None, **kw):
        cases.append((name, want_rc, cli, files or {}, kw))

    final_bench = FAKE["docs/bench.md"].replace("{{diisi S18b:bench: T1}}", "5,9x")
    final_files = {"docs/bench.md": final_bench, "CHANGELOG.md": "# Changelog\n\n### M4\n- tiga run\n"}
    final_kw = dict(mode="final")
    case("valid draft", 0)
    case("valid draft with --mode final rejected (blanks)", 1, cli="final")
    case("valid final with --mode draft stays final", 0, cli="draft", files=final_files, mode="final")
    case("valid final", 0, files=final_files, **final_kw)
    case("final: stamp blank left", 1, files={"docs/bench.md": final_bench}, **final_kw)
    case("pre-stamp: only stamp blanks", 0, files={"docs/bench.md": final_bench}, mode="pra-stempel")
    case("pre-stamp: bench blank left", 1, mode="pra-stempel")
    case("invalid document status", 1, mode="selesai")
    case("passed although decisions are pending", 1, stmt="lulus")
    case("passed with conditions without E-21", 1, stmt="lulus bersyarat E-15 dan U4a/U4b")
    case("valid Gate 2: all decided by the user, section 14, and passed", 0, files=G2_FILES, **G2_KW)
    case("valid Gate 2 in mode final", 0, files=dict(G2_FILES, **final_files), **dict(G2_KW, mode="final"))
    case("decided by the user without section 14", 1, files=G2_FILES, **dict(G2_KW, extra=""))
    case("Gate 2 but the statement is passed with conditions", 1, files=G2_FILES,
         **dict(G2_KW, stmt="lulus bersyarat E-15"))
    case("section 14 without a date line", 1, files=G2_FILES,
         **dict(G2_KW, extra=SEC14.replace("Diputuskan user 13 Desember 2026.", "Diputuskan nanti.")))
    case("section 14 without E-20 in the table", 1, files=G2_FILES,
         **dict(G2_KW, extra=SEC14.replace("| 4 | E-20 (NFR-2) | User | Diterima |\n", "")))
    case("section 14 but U4b still pending", 1, files=G2_FILES,
         **dict(G2_KW, stmt="lulus bersyarat U4b", s4b="menunggu user"))
    case("section 14 but E-20 still a proposal", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-20 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |",
        "| E-20 | x | y | z | w | usulan, menunggu Gate 2 |")}), **G2_KW)
    case("section 14 but E-16 still pending", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-16 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |",
        "| E-16 | x | y | z | w | diterima user; usulan, menunggu Gate 2 |")}), **G2_KW)
    case("section 14 but errata without E-14", 1, files=dict(G2_FILES, **{"docs/spec-errata.md": G2_ERRATA.replace(
        "| E-14 | x | y | z | w | Status: diterima user 13 Des 2026 (Gate 2) |\n", "")}), **G2_KW)
    case("section 14 but a cell of section 11 still pending", 1, files=G2_FILES,
         **dict(G2_KW, s11=S11_DONE.replace("diputuskan user 13 Des 2026 (Gate 2): dilakukan. Semula: menunggu user",
                                            "Menunggu user")))
    case("section 14 but the M3 exception of the ADR still waits for Gate 2", 1, files=dict(G2_FILES, **{
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "Usulan M4 (U4b), menunggu Gate 2", "Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026)")}), **G2_KW)
    case("section 14 but CLAUDE.md still waits for the Gate 2 decision", 1,
         files=dict(G2_FILES, **{"CLAUDE.md": FAKE["CLAUDE.md"]}), **G2_KW)
    case("E-20 accepted without section 14", 1, files={"docs/spec-errata.md": FAKE["docs/spec-errata.md"].replace(
        "usulan, menunggu Gate 2", "Status: diterima user 13 Des 2026 (Gate 2)")})
    case("all decided by the user but passed with conditions", 1, s15="diputuskan user", s21="diputuskan user",
         s4a="diputuskan user", s4b="diputuskan user")
    case("E-15 decided by the user but errata still pending", 1, stmt="lulus bersyarat E-21 dan U4a/U4b",
         s15="diputuskan user (14 Des 2026)")
    case("too few E-21 rows", 1, e21="S-WWW-12")
    case("wrong U4b rows", 1, u4b="S-DOC-13")
    case("wrong registry numbers in final", 1, files=final_files,
         numbers=GOOD["numbers"].replace("5 baris", "6 baris"), **final_kw)
    case("wrong registry numbers in draft are only a warning", 0,
         numbers=GOOD["numbers"].replace("5 baris", "6 baris"))
    case("fictitious scenario", 1, extra="Lihat `desk/realtime/doc_viewers`.")
    case("stale number 7 of 17", 1, extra="5xx tiruan (7 dari 17 file desk/).")
    case("required section missing", 1, extra="", drop="## 4. Biaya")
    case("final bench without a stamp summary", 1, **final_kw,
         files=dict(final_files, **{"docs/bench/s18-20261213T000000Z.tsv": None}))
    case("CLAUDE.md still has M3-D18", 1,
         files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8023; M3-D18")})
    case("CLAUDE.md without 8023", 1, files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8021")})
    case("E-20 not a proposal", 1, files={"docs/spec-errata.md": FAKE["docs/spec-errata.md"].replace(
        "usulan, menunggu Gate 2", "diterima")})
    case("blank without a category", 1, extra="{{diisi S18b nanti}}")
    case("unknown blank category", 1, extra="{{diisi S18b:lain: x}}")
    # K-M5-5: after Gate 2 the registry numbers and the CLAUDE.md status are read at the M4 stamp commit (git show), not
    # the working tree. The default stamp of each case = the content of its working tree; `stamp` overrides files only
    # in the stamp commit.
    m5_stubs = FAKE["docs/stubs.md"] + "| S-M5-01 | a | b | c | D-4 | M5 (`SPEC.md:369`) |\n"
    m5_devs = FAKE["docs/deviations.md"] + "| DEV-4 | a | b | M5 |\n"
    m5_claude = G2_FILES["CLAUDE.md"].replace("registri 5 baris; DEV-1..3", "registri 6 baris; DEV-1..4")
    m5_head = dict(G2_FILES, **final_files, **{"docs/stubs.md": m5_stubs, "docs/deviations.md": m5_devs,
                                               "CLAUDE.md": m5_claude})
    at_stamp = {rel: FAKE[rel] for rel in ("docs/stubs.md", "docs/deviations.md", "CLAUDE.md",
                                           "docs/adr/0003-stub-m1-melewati-m4.md")}
    g2_final = dict(G2_KW, mode="final")
    case("Gate 2: the HEAD registry gained an M5 row, the numbers of the stamp match", 0, files=m5_head,
         stamp=at_stamp, **g2_final)
    case("Gate 2: the HEAD registry gained an M5 row and stamp = HEAD", 1, files=m5_head, **g2_final)
    case("Gate 2: stub rows of the stamp do not match the report", 1, files=m5_head,
         stamp=dict(at_stamp, **{"docs/stubs.md": m5_stubs}), **g2_final)
    case("Gate 2: highest DEV number of the stamp does not match", 1, files=m5_head,
         stamp=dict(at_stamp, **{"docs/deviations.md": m5_devs}), **g2_final)
    case("Gate 2: CLAUDE.md of the stamp without DEV-1..3", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("DEV-1..3", "DEV-1..2")}), **g2_final)
    case("Gate 2: CLAUDE.md of the stamp without the item M4", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("- **M4** ", "- M4 ")}), **g2_final)
    case("Gate 2: CLAUDE.md of the stamp without port 8023", 1, files=m5_head,
         stamp=dict(at_stamp, **{"CLAUDE.md": FAKE["CLAUDE.md"].replace("port 8023", "port 8021")}), **g2_final)
    case("Gate 2: stamp commit unreadable", 1, files=m5_head, stamp=at_stamp, stamp_rev="0123abc", **g2_final)
    case("Gate 2: CLAUDE.md of HEAD still waits for the Gate 2 decision although the stamp is valid", 1,
         files=dict(m5_head, **{"CLAUDE.md": m5_claude.replace("Gate 2 diputuskan 13 Des 2026",
                                                               "menunggu keputusan Gate 2")}), stamp=at_stamp,
         **g2_final)
    case("without section 14: the working tree registry still counts although the stamp matches", 1,
         files=dict(final_files, **{"docs/stubs.md": m5_stubs}), stamp={"docs/stubs.md": FAKE["docs/stubs.md"]},
         **final_kw)

    def write_tree(tmp, tree):
        for rel, text in tree.items():
            path = os.path.join(tmp, rel)
            if text is None:
                if os.path.exists(path):
                    os.remove(path)
                continue
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)

    git = ["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false",
           "-c", "core.hooksPath=/dev/null"]
    fails = 0
    for name, want_rc, cli, files, kw in cases:
        with tempfile.TemporaryDirectory() as tmp:
            merged = dict(FAKE)
            merged.update(files)
            # Stamp commit: the content of the case's working tree, overridden by `stamp`; then the working tree is
            # written again.
            write_tree(tmp, dict(merged, **kw.get("stamp", {})))
            for argv in (["init", "-q"], ["add", "-A"], ["commit", "-q", "-m", "stamp"]):
                subprocess.run(git + ["-C", tmp] + argv, check=True, capture_output=True)
            rev = subprocess.run(git + ["-C", tmp, "rev-parse", "HEAD"], check=True, capture_output=True,
                                 text=True).stdout.strip()
            write_tree(tmp, merged)
            params = dict(GOOD)
            params.update({k: v for k, v in kw.items() if k in GOOD})
            rep = REPORT.format(**params)
            if params["mode"] == "final":
                rep = rep.replace("{{diisi S18b:stempel: jam aktif sampai titik potong}}", "24,5 jam")
            if "drop" in kw:
                rep = rep.replace(kw["drop"] + "\n", "")
            os.makedirs(os.path.join(tmp, "docs/m4"), exist_ok=True)
            with open(os.path.join(tmp, "docs/m4/report.md"), "w", encoding="utf-8") as f:
                f.write(rep)
            argv = ["bash", script, "--root", tmp, "--stamp-rev", kw.get("stamp_rev", rev)]
            argv += ["--mode", cli] if cli != "auto" else []
            p = subprocess.run(argv, capture_output=True, text=True, env=dict(os.environ, CHECK_M4_DOCS_SELF_TEST="1"))
            if os.environ.get("CHECK_M4_DOCS_VERBOSE") == "1":
                print(f"--- {name}: rc {p.returncode}\n{p.stderr}{p.stdout}", file=sys.stderr)
            if p.returncode != want_rc:
                fails += 1
                print(f"FAILED: {name}: rc {p.returncode}, want {want_rc}\n{p.stderr}{p.stdout}", file=sys.stderr)
    # Review G1 B11: --stamp-rev outside --self-test (without CHECK_M4_DOCS_SELF_TEST=1) is refused with code 2.
    env = {k: v for k, v in os.environ.items() if k != "CHECK_M4_DOCS_SELF_TEST"}
    with tempfile.TemporaryDirectory() as tmp:
        p = subprocess.run(["bash", script, "--root", tmp, "--stamp-rev", "0123abc"], capture_output=True,
                           text=True, env=env)
    total = len(cases) + 1
    if p.returncode != 2 or "only for --self-test" not in p.stderr:
        fails += 1
        print(f"FAILED: --stamp-rev outside --self-test: rc {p.returncode}, want 2\n{p.stderr}{p.stdout}",
              file=sys.stderr)
    print(f"check-m4-docs --self-test: {total - fails} passed, {fails} failed")
    return 1 if fails else 0


def main(argv):
    if argv and argv[0] == "--self-test":
        return self_test(argv[1])
    root, mode, stamp_rev = None, "auto", M4_STAMP_REV
    i = 0
    while i < len(argv):
        if argv[i] == "--root":
            root = argv[i + 1]
            i += 2
        elif argv[i] == "--stamp-rev":
            stamp_rev = argv[i + 1]
            i += 2
        elif argv[i] == "--mode":
            mode = argv[i + 1]
            i += 2
        else:
            print(f"unknown argument: {argv[i]}", file=sys.stderr)
            return 2
    if mode not in MODES + ("auto",):
        print(f"unknown mode: {mode}", file=sys.stderr)
        return 2
    return run(root, mode, stamp_rev)


sys.exit(main(sys.argv[1:]))
