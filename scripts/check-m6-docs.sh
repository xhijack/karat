#!/usr/bin/env bash
# Checker of the closing documents of M6 (docs/m6/plan.md section 11; K-M6-3 U2). Called by the stage `rust` of
# scripts/ci.sh in every run; check-m4-docs.sh and check-m5-docs.sh still run. Skeleton by S4, completed by S21; S22b
# uses mode final.
#
#   scripts/check-m6-docs.sh [--mode auto|skeleton|draft|pre-stamp|final] [--final] [--root DIR] [--history FILE]
#                            (--history only for --self-test, which sets CHECK_M6_DOCS_SELF_TEST=1)
#   scripts/check-m6-docs.sh --self-test    fake documents must be rejected, valid documents accepted
#
# Mode (default `auto`; an explicit mode can only make it stricter):
#   skeleton     the closing report does not exist yet (before S22a): only items 1 and 6. `--final` rejects it, and the
#                row `rust:check-m6-docs skeleton ...` is rejected as evidence of a closing run. The report =
#                docs/m6/laporan.md (K-M6-12); docs/m6/report.md is the research note on Report and Print.
#   draft        `Status dokumen: draf`: blanks `{{diisi S22b:<category>: ...}}` may remain; a difference in numbers = a
#                warning.
#   pre-stamp    `Status dokumen: pra-stempel`: only blanks of the category `stempel` may remain; everything is strict.
#   final        no blanks, plus item 5.
#
# Stamp pin (K-M7-1, pattern of K-M6-4): after M6 was closed, the files in `STAMPED` are read at the M6 stamp commit
# `5c78f98b` through `git show`, and item 5 checks `git diff --name-only <rev_ci> 5c78f98b`, not HEAD: later commits
# change those files legitimately. A stamp that is unreadable or not an ancestor of HEAD = an error, and so is a report
# that is missing from the working tree. Other files (bench, errata, evidence sources, scenario paths) are still read
# from the working tree.
#
# Branch published as combined commits: `docs/m6/README.md` carries the marker line PUBLISHED below and the stamp commit
# is not an ancestor of HEAD (or not in the clone at all). The closing records are then not part of the branch, so nothing
# is checked; the script prints one line that says so and ends with 0. Without the marker everything above holds: a stamp
# that is missing or not an ancestor of HEAD = an error.
#
# What is checked:
#  1. scripts/ci-acceptance-map-m6.tsv: acceptance 1-6 exist, and each of their steps is in the `full` list of
#     scripts/ci.sh. A script or Rust test that is a `log` source and whose file exists writes the line
#     `acceptance-m6:<n><TAB><source><TAB>`; without it its evidence stays `missing` forever although the test passes.
#  2. The report: `Status dokumen`, 13 required sections, "Rekomendasi", the table "Status acceptance M6" rows 1-6 with
#     the status `lulus` or `gagal`; section 8 states the budget in force, "kesetaraan O9", and "MemAvailable".
#  3. The lines `Angka registri: ...` and `Gerbang registri M6: X baris bertoken <= M6, Y baris aturan 7b` = the machine
#     count (same rules as check-m5-docs.sh); in pre-stamp/final X and Y must be 0.
#  4. The Status section of CLAUDE.md: the item `- **M6**`, the number of registry rows, and `DEV-1..<highest>`; the M6
#     section of CHANGELOG.md.
#  5. Section 13 against target/ci/history.tsv: exactly three consecutive full M6 runs for the same `rev_ci`, `total ok`
#     <= the budget, no override, no `FAILED time-limit`, no empty lane, no skipped DB tests; every row `acceptance:*`
#     ok and `acceptance-m6:1..6` ok; `schedule-oe` ok (R0B-3); self-check `ok` (on the OE if O9 is used);
#     `git diff --name-only <rev_ci> HEAD` only docs/, CHANGELOG.md, CLAUDE.md and equal to the list in the report. The
#     three runs start between 06:00 and 19:30 WIB (M6-D23), no M6 acceptance test is skipped, and both
#     `doctor_acceptance4` tests are recorded (docs/m6/acceptance-map.md section 4.2).
#  6. docs/m6/acceptance-map.md section 2 = the map of item 1 (number, kind, source, step), and the paths in backticks
#     in sections 2 and 3 that start with `scenarios/`, `scripts/` or `crates/` exist, except in rows that contain
#     "menunggu S" (that phrase must not remain in pre-stamp/final).
#  7. From draft on (strict in pre-stamp/final): docs/spec-errata.md has E-24..E-29 except E-28 without a proposal
#     status; docs/bench.md has the lines `- **Putusan M6 throughput**`, `p99 getdoc`, `memori` and `NFR-8` that name
#     the stamp `target/bench/<stamp>/` with a summary in docs/bench/; the M6 section of CHANGELOG.md names every FR of
#     M6 that E-29 does not move; the scenario paths in backticks in the report exist; the line
#     `Angka E-24: X baris "Saat dibutuhkan", Y kode DR-*` = the count of docs/stubs.md; the default gate of
#     scripts/ci.sh is M6 (M6-D3).
# Budget: 3,300 seconds (O9). The fallback U2 (b') of 5,400 seconds without O9 only if docs/m6/decisions.md has a
# decision row `| K-M6-<n> |` that contains "cadangan U2 dipakai".
#
# The functions that read the registry, history and git come from check-m5-docs.sh (a single source of the rules).
# Last output line: `check-m6-docs: mode <mode>, ...`; `mode none` in a branch published as combined commits.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ "${1:-}" != --self-test ]; then
  for a in "$@"; do
    if [ "$a" = --history ] && [ "${CHECK_M6_DOCS_SELF_TEST:-}" != 1 ]; then
      echo "check-m6-docs: --history is only for --self-test" >&2
      exit 2
    fi
  done
fi
exec python3 -I - "$here" "$@" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
# ===== PYTHON =====
import argparse
import contextlib
import glob
import io
import os
import re
import subprocess
import sys
import tempfile
import types

HERE = sys.argv[1]
m5 = types.ModuleType("m5")
with open(os.path.join(HERE, "check-m5-docs.sh"), encoding="utf-8") as fh:
    exec(fh.read().split("\n# ===== PYTHON =====\n")[1].rsplit("\nsys.exit(main(", 1)[0], m5.__dict__)

GATE = 6
REPORT = "docs/m6/laporan.md"
MAP = "scripts/ci-acceptance-map-m6.tsv"
WORDS = os.path.join(HERE, "report/history-words.tsv")
MODES = ("skeleton", "draft", "pre-stamp", "final")
CATEGORIES = ("bench", "gelombang5", "stempel")
ALLOWED = {"skeleton": CATEGORIES, "draft": CATEGORIES, "pre-stamp": ("stempel",), "final": ()}
PLACEHOLDER = re.compile(r"\{\{diisi S22b:([a-z0-9]+):[^}]*\}\}")
SECTIONS = ["## 1. Ringkasan dan rekomendasi", "## 2. Acceptance M6 dan DoD", "## 3. Kecepatan aktual", "## 4. Biaya",
            "## 5. Performa", "## 6. Deviasi, errata, dan stub", "## 7. Mutu", "## 8. Waktu CI", "## 9. Beda dari SPEC",
            "## 10. Risiko dan batas yang diketahui", "## 11. Keputusan user yang menunggu", "## 12. Tindakan manual user",
            "## 13. Stempel penutupan", "### Rekomendasi", "### Status acceptance M6"]
SCANNED = (REPORT, "docs/bench.md", "CHANGELOG.md", "CLAUDE.md", "docs/spec-errata.md")
ACCEPTANCE = range(1, 7)
ACC_MAP = "docs/m6/acceptance-map.md"
ACC_MAP_WORDS = {"skenario": "scenario", "skenario-oe": "scenarios-oe"}  # Indonesian word of ACC_MAP -> word in MAP
ERRATA = ("E-24", "E-25", "E-26", "E-27", "E-29")  # E-28 is not used
FR_M6 = ("FR-SDK-1", "FR-SDK-2", "FR-SDK-3", "FR-SDK-5", "FR-CLI-2", "FR-CLI-3", "FR-CLI-4", "FR-CLI-6", "FR-CLI-7",
         "FR-CLI-8", "FR-CLI-11", "FR-CLI-12", "FR-CLI-13", "FR-CLI-15", "FR-DESK-10", "FR-DESK-11", "FR-DESK-12",
         "FR-DESK-13", "FR-JOB-4")  # without FR-SDK-4 and FR-CLI-14 (E-29 items 15 and 1)
BENCH = tuple(f"Putusan M6 {x}" for x in ("throughput", "p99 getdoc", "memori", "NFR-8"))
SCEN = re.compile(r"`(?:scenarios/)?((?:app|auth|desk|newsite|read|write|www)/[A-Za-z0-9_./-]+?)(?:\.yaml)?(?:#\d+)?`")
PATHS = re.compile(r"`((?:scenarios|scripts|crates)/[^`\s]+)")
START_WIB = (6 * 60, 19 * 60 + 30)  # M6-D23
STAMP_REV = "5c78f98b"  # the M6 stamp commit (docs/m6/laporan.md section 13; K-M7-1)
PUBLISHED = "<!-- check-m6-docs: published as combined commits -->"  # marker line of docs/m6/README.md
NO_STAMP = ("check-m6-docs: mode none, this branch is published as combined commits: the stamp commit {} and the closing "
            "records of M6 are not part of it")
STAMPED = (REPORT, "docs/m6/decisions.md", "docs/stubs.md", "docs/deviations.md", "docs/adr/0003-stub-m1-melewati-m4.md",
           m5.STUB_REGISTRY, "CLAUDE.md", "CHANGELOG.md", "scripts/ci.sh", MAP, ACC_MAP)


def published(root, rev):
    """True if docs/m6/README.md of `root` carries the marker and `rev` is not in the history of HEAD."""
    try:
        with open(os.path.join(root, "docs/m6/README.md"), encoding="utf-8") as f:
            if PUBLISHED not in f.read().splitlines():
                return False
    except OSError:
        return False
    return subprocess.run(["git", "-C", root, "merge-base", "--is-ancestor", rev, "HEAD"], capture_output=True).returncode != 0


def read_map(text):
    """[(n, kind, source, step)], or None if a row is invalid."""
    out = []
    for line in (text or "").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        c = line.split("\t")
        if len(c) != 5 or not c[0].isdigit() or c[1] not in ("spec", "log", "scenario"):
            return None
        out.append((int(c[0]), *c[1:4]))
    return out or None


def budget(decisions):
    """(seconds, is the fallback U2 used?)"""
    back = any(re.match(r"\| K-M6-\d+ \|", x) and "cadangan U2 dipakai" in x for x in (decisions or "").splitlines())
    return (5400, True) if back else (3300, False)


def check_acc_map(root, rd, amap, errors):
    """Item 6: the table of section 2 of docs/m6/acceptance-map.md against the TSV map, then the quoted paths."""
    text = rd(ACC_MAP)
    if text is None:
        errors.append(f"{ACC_MAP} does not exist")
        return
    rows = [m5.cells(x) for x in m5.section(text, "## 2. Bukti per acceptance", "## ").splitlines() if re.match(r"\| \d", x)]
    doc = sorted((int(c[0]), ACC_MAP_WORDS.get(c[1], c[1]), c[2].strip("`"),
                  ACC_MAP_WORDS.get(c[3].strip("`"), c[3].strip("`"))) for c in rows if len(c) == 5)
    for label, x in [("is not in the document", x) for x in sorted(amap) if x not in doc] + [
            (f"is not in {MAP}", x) for x in doc if x not in amap]:
        errors.append(f"{ACC_MAP} section 2: {' '.join(map(str, x))} {label}")
    if len(doc) != len(set(doc)):
        errors.append(f"{ACC_MAP} section 2: duplicate rows")
    for head in ("## 2. Bukti per acceptance", "## 3. Bukti per FR"):
        for line in m5.section(text, head, "## ").splitlines():
            if "menunggu S" not in line:
                errors += [f"{ACC_MAP}: {x} does not exist" for x in PATHS.findall(line)
                           if not glob.glob(os.path.join(root, x.rstrip(".,;)")))]


def spec_scenarios(root, text):
    """Scenario paths in backticks that do not exist; a trailing `*` and directories are valid."""
    return [x for x in sorted(set(SCEN.findall(text))) if not (
        glob.glob(os.path.join(root, "scenarios", x)) or glob.glob(os.path.join(root, "scenarios", x + ".yaml")))]


def check_closing(root, rd, report, rows, errors, soft):
    """Item 7."""
    errata = {c[0]: c[-1] for c in map(m5.cells, (rd("docs/spec-errata.md") or "").splitlines()) if len(c) > 2}
    for e in ERRATA:
        if e not in errata:
            soft.append(f"docs/spec-errata.md: the row {e} is missing")
        elif "Status:" not in errata[e] or re.search(r"\busulan\b|belum dilihat user|menunggu (keputusan )?user",
                                                     errata[e].rsplit("Status:", 1)[-1], re.I):
            soft.append(f"docs/spec-errata.md: {e} is not final yet (its status is a proposal or waits for the user)")
    bench, bdir = rd("docs/bench.md") or "", os.path.join(root, "docs/bench")
    tsvs = [f for f in os.listdir(bdir) if f.endswith(".tsv")] if os.path.isdir(bdir) else []
    for label in BENCH:
        line = next((x for x in bench.splitlines() if x.startswith(f"- **{label}**")), None)
        if line is None:
            soft.append(f"docs/bench.md: the line '- **{label}**' is missing")
        elif not any((c := m5.STAMP.search(raw)) and any(c.group(0) in f for f in tsvs)
                     for raw in re.findall(r"target/bench/([^/` ]+)/", line)):
            soft.append(f"docs/bench.md: '{label}' names no stamp target/bench/<stamp>/ whose summary is in docs/bench/")
    changelog = rd("CHANGELOG.md") or ""
    cm = re.search(r"^(#{2,3}) M6\b.*$", changelog, re.M)
    if not cm:
        soft.append("CHANGELOG.md: the M6 section is missing")
    else:
        body = re.split(rf"^#{{1,{len(cm.group(1))}}} ", changelog[cm.end():], maxsplit=1, flags=re.M)[0]
        miss = [x for x in FR_M6 if not re.search(rf"(?<![\w-]){x}(?!\d)", body)]
        if miss:
            soft.append(f"CHANGELOG.md section M6: FR IDs not named: {', '.join(miss)}")
    errors += [f"laporan.md: the scenario {x} does not exist" for x in spec_scenarios(root, report)]
    if "menunggu S" in (rd(ACC_MAP) or ""):
        soft.append(f"{ACC_MAP}: some evidence still waits for a stage")
    when = [r["_last"] for r in rows.values() if "SPEC.md:406" in r["_last"]]
    want = (len(when), len({c for x in when for c in re.findall(r"\bDR-[A-Z]\w*(?:-\w+)*", x)}))
    em = re.search(r'^Angka E-24: (\d+) baris "Saat dibutuhkan", (\d+) kode DR-\*', report, re.M)
    if not em:
        errors.append("laporan.md: the line 'Angka E-24: ...' is missing")
    elif tuple(map(int, em.groups())) != want:
        soft.append(f"laporan.md 'Angka E-24': {em.groups()}, machine count {want}")
    if not re.search(r'^MILESTONE="\$\{KARAT_MILESTONE:-M6\}"', rd("scripts/ci.sh") or "", re.M):
        soft.append("scripts/ci.sh: the default gate KARAT_MILESTONE is not M6 yet (M6-D3)")


def check_run(s, run, stages, limit, live, errors):
    rows = run["rows"]

    def err(msg):
        errors.append(f"history.tsv {s}: {msg}")

    wib = (int(s[9:11]) * 60 + int(s[11:13]) + 7 * 60) % 1440
    if not START_WIB[0] <= wib <= START_WIB[1]:
        err(f"started at {wib // 60:02d}:{wib % 60:02d} WIB, outside 06:00-19:30 (M6-D23)")

    gate = next((v.split() for k, v, _ in rows if k == "gate"), [])
    if gate[:1] != ["M6"] or not set(stages) <= set(gate[1:]):
        err(f"not a full run with KARAT_MILESTONE=M6 (the gate row must be `M6 {' '.join(stages)}`)")
    tot = [(v, x) for k, v, x in rows if k == "total"]
    if not tot or tot[-1][0] != "ok":
        err(f"total {tot[-1][0] if tot else '-'} is not ok")
    elif not re.fullmatch(r"\d+s", tot[-1][1]) or int(tot[-1][1][:-1]) > limit:
        err(f"total {tot[-1][1]} exceeds {limit} seconds")
    for k, v, _ in rows:
        if v.startswith("FAILED"):
            err(f"{k} {v}")
        elif v.startswith("override") or k == "cleaner:oracle-cache" or v.startswith("must be rerun"):
            err(f"{k} {v}: the run is not valid for the gate (K-M5-74, K-M5-82 c)")
        elif k == "lane:empty" or v.split()[:1] == ["empty"] and k != "schedule-oe":
            err(f"empty lane: {k} {v}")
        elif k == "rust:db-tests" and v.startswith("skipped"):
            err(f"DB tests skipped ({v})")
        elif re.match(r"acceptance(-m6)?:", k) and not v.startswith("ok"):
            err(f"{k} is not ok ({v})")
        elif k.startswith("acceptance-m6:") and re.search(r"\b[1-9]\d* skipped", v):
            err(f"{k} has skipped tests ({v})")
        elif k == "acceptance-m6:4":
            errors += [f"history.tsv {s}: {k} without the test {x}" for x in ("server_script_is_reported", "fresh_site")
                       if x not in v]
    keys = {k for k, _, _ in rows}
    for k in [f"acceptance-m6:{n}" for n in ACCEPTANCE] + [f"acceptance:{n}" for n in range(1, 6)] + [
            "guard:midnight", "difftest:self-check", "schedule-oe", "rust:check-m6-docs"]:
        if k not in keys:
            err(f"no row {k}")
    for k, v, _ in rows:
        if k == "schedule-oe" and not v.startswith("ok"):
            err(f"the `oracle: oe` scenarios are not scheduled exactly once ({v}; R0B-3)")
        if k == "difftest:self-check" and not live and v != "ok oe":
            err(f"self-check not on the OE ({v}); O9 is used as long as the fallback U2 is not decided")
        if k == "rust:check-m6-docs" and (v.startswith("skeleton") or not v.endswith("PASSED")):
            err(f"the row rust:check-m6-docs must not be skeleton and must be PASSED ({v})")


def check_final(root, report, hist_path, stages, limit, live, stamp, errors):
    sec = m5.section(report, "## 13. Stempel penutupan")
    rm = re.search(r"`rev_ci`\)?:\s*`([0-9a-f]{7,40})`", sec)
    if not rm:
        errors.append("laporan.md section 13: the line 'HEAD kode akhir (`rev_ci`): `<hash>`' is missing")
    else:
        m5.check_stamp_diff(root, sec, rm.group(1), stamp, errors)
    bullet, inside = [], False
    for line in sec.splitlines():
        if line.startswith("- "):
            inside = line.startswith("- Tiga run")
        if inside:
            bullet.append(line)
    stamps = list(dict.fromkeys(m5.STAMP.findall("\n".join(bullet))))
    if len(stamps) != 3:
        errors.append(f"laporan.md section 13: the item '- Tiga run ...' must name exactly three CI stamps, it has {len(stamps)}")
        return
    words = m5.load_words(WORDS)
    if words is None:
        errors.append(f"{WORDS} cannot be read (the words of old history.tsv rows)")
        return
    runs, order = m5.parse_history(m5.read(os.path.dirname(hist_path), os.path.basename(hist_path)), words)
    # Another full M6 run between those three runs breaks the sequence, except what is not a run (midnight guard,
    # override).
    full = [s for s in order if any(k == "gate" and v.split()[:1] == ["M6"] and set(stages) <= set(v.split()[1:])
                                    for k, v, _ in runs[s]["rows"]) and m5.run_total(runs[s]) not in m5.NOT_RUN]
    for s in stamps:
        if s not in runs:
            errors.append(f"history.tsv: the stamp {s} does not exist")
        else:
            check_run(s, runs[s], stages, limit, live, errors)
    revs = {runs[s]["rev"] for s in stamps if s in runs}
    if len(revs) > 1 or rm and any(not r.startswith(rm.group(1)[:7]) or r.endswith("-dirty") for r in revs):
        errors.append(f"history.tsv: the rev of the three runs ({', '.join(sorted(revs))}) is not the same clean `rev_ci` as "
                      f"in the report")
    idx = sorted(full.index(s) for s in stamps if s in full)
    if len(idx) == 3 and idx[2] - idx[0] != 2:
        errors.append("history.tsv: the three runs are not consecutive (another full M6 run is between them)")


def gate_counts(rows, exc, tables):
    """The count of the M6 gate. Two forms of E-24 are judged by rule 10 of stub_registry.rs, not by the milestone of their
    item (rule 7b)."""
    forms = (("Saat dibutuhkan (`SPEC.md:406`)", "Saat dibutuhkan"), ("Permanen (SPEC.md:45)", "Permanen (SPEC.md:71)"))
    plain = {}
    for i, r in rows.items():
        cell = r["_last"]
        for a, b in forms:
            cell = cell.replace(a, b)
        plain[i] = dict(r, _last=cell)
    return m5.gate_counts(plain, exc, tables, GATE)


def check(root, mode_arg, hist_path, stamp=None):
    errors, warnings = [], []
    rd = m5.reader(root, stamp, errors, STAMPED)
    # A report that is missing from the working tree is still an error although its content is read at the stamp.
    report = rd(REPORT) if m5.read(root, REPORT) is not None else None
    if report is None:
        mode = "skeleton"
        if stamp or mode_arg not in ("auto", "skeleton"):
            errors.append(f"the report {REPORT} does not exist: --mode {mode_arg} rejected")
    else:
        m = re.search(r"^Status dokumen: (\S+)\s*$", report, re.M)
        declared = m.group(1) if m else None
        mode = m5.DOC_MODES.get(declared, "final")
        if declared not in m5.DOC_MODES:
            errors.append(f"laporan.md: the line 'Status dokumen: <{'|'.join(m5.DOC_MODES)}>' is missing or invalid")
        if mode_arg == "skeleton":
            errors.append(f"--mode skeleton rejected: {REPORT} exists")
        elif mode_arg != "auto" and MODES.index(mode_arg) > MODES.index(mode):
            mode = mode_arg
    soft = warnings if mode in ("skeleton", "draft") else errors
    limit, live = budget(rd("docs/m6/decisions.md"))

    # 1. acceptance map and the list of `full` stages
    amap = read_map(rd(MAP))
    stages = m5.full_stages(rd("scripts/ci.sh"))
    if amap is None:
        errors.append(f"{MAP} is missing or invalid")
    if not stages:
        errors.append("scripts/ci.sh: the list of `full` stages cannot be read")
    if amap and stages:
        for n in ACCEPTANCE:
            if not any(r[0] == n for r in amap):
                errors.append(f"{MAP}: acceptance {n} has no evidence source")
        for n, _, src, step in amap:
            if step not in stages:
                errors.append(f"{MAP}: the step {step} (acceptance {n}, {src}) is not in ci.sh full")
    for n, kind, src, _ in amap or []:
        found = [os.path.join(root, f"scripts/{src}.sh"), *glob.glob(os.path.join(root, f"crates/**/tests/{src}.rs"), recursive=True)]
        found = [x for x in found if kind == "log" and os.path.isfile(x)]
        line = f"acceptance-m6:{n}\\t{src}\\t"
        if found and not any(line in open(x, encoding="utf-8").read() for x in found):
            errors.append(f"{MAP}: the evidence line `{line}` is not written by {', '.join(os.path.relpath(x, root) for x in found)}")
    if amap:
        check_acc_map(root, rd, amap, errors)
    if live and stages:
        stages = [s for s in stages if s != "self-check"]

    # Machine count of the registry
    rows = m5.registry(rd("docs/stubs.md") or "")
    adr = m5.adr_table(rd("docs/adr/0003-stub-m1-melewati-m4.md") or "", "Pengecualian biaya bernama")
    exc = {i: x for i, x in adr.items() if not m5.removed_row(x)}
    devs = [int(x) for x in re.findall(r"^\| DEV-(\d+) \|", rd("docs/deviations.md") or "", re.M)]
    tables = m5.parse_rule_tables(rd(m5.STUB_REGISTRY) or "")
    if not rows or not devs or tables is None:
        errors.append("registry: docs/stubs.md, docs/deviations.md, or the rule 7b tables of stub_registry.rs cannot be read")
    tok, r7b = gate_counts(rows, exc, tables) if tables else ([], [])
    classes = [r.get("Kelas") for r in rows.values()]
    have = (len(rows), classes.count("D-4"), classes.count("diam"), classes.count("D-4+diam"), len(exc), len(devs),
            max(devs or [0]))

    counts = {}
    if report is not None:
        heads = [x for x in report.splitlines() if x.startswith("#")]
        errors += [f"laporan.md: required section missing: {s!r}" for s in SECTIONS if not any(h.startswith(s) for h in heads)]
        status = {c[0]: c[1] for c in map(m5.cells, m5.section(report, "### Status acceptance M6", "### ").splitlines())
                  if len(c) > 1}
        for n in ACCEPTANCE:
            if not status.get(str(n), "").lower().startswith(("lulus", "gagal")):
                errors.append(f"laporan.md: the status of acceptance {n} must start with 'lulus' or 'gagal' ({status.get(str(n))!r})")
        sec8 = m5.section(report, "## 8. Waktu CI")
        soft += [f"laporan.md section 8: {w!r} is not stated" for w in (f"{limit // 60} menit", "kesetaraan O9", "MemAvailable")
                 if w.lower() not in sec8.lower()]
        am = re.search(r"^Angka registri: (\d+) baris stub \(D-4 (\d+), diam (\d+), D-4\+diam (\d+)\); (\d+) pengecualian "
                       r"biaya bernama\b.*?; (\d+) baris DEV \(DEV-1\.\.DEV-(\d+)\b", report, re.M)
        gm = re.search(r"^Gerbang registri M6: (\d+) baris bertoken <= M6, (\d+) baris aturan 7b\b", report, re.M)
        for m, want, label in ((am, have, "Angka registri"), (gm, (len(tok), len(r7b)), "Gerbang registri M6")):
            if not m:
                errors.append(f"laporan.md: the line '{label}: ...' is missing")
            elif tuple(map(int, m.groups())) != want:
                soft.append(f"laporan.md '{label}': {m.groups()}, machine count {want}")
        if tok or r7b:
            soft.append(f"M6 registry gate: with a token <= M6: {', '.join(tok) or '-'}; rule 7b: {', '.join(r7b) or '-'}")
        st = m5.section(rd("CLAUDE.md") or "", "## Status")
        if not re.search(r"^- \*\*M6\*\*", st, re.M):
            errors.append("CLAUDE.md Status: no item '- **M6**'")
        soft += [f"CLAUDE.md Status: does not state {w!r}" for w in (f"{have[0]} baris", f"DEV-1..{have[6]}") if w not in st]
        check_closing(root, rd, report, rows, errors, soft)
        for rel in SCANNED:
            text = rd(rel) or ""
            for m in PLACEHOLDER.finditer(text):
                counts[m.group(1)] = counts.get(m.group(1), 0) + 1
                if m.group(1) not in ALLOWED[mode]:
                    errors.append(f"{rel}: unfilled blank or wrong category in mode {mode}: {m.group(0)}")
            if len(re.findall(r"\{\{diisi S22b", text)) != len(PLACEHOLDER.findall(text)):
                errors.append(f"{rel}: blank without the format '{{{{diisi S22b:<category>: ...}}}}'")
        if mode == "final" and stages:
            check_final(root, report, hist_path or os.path.join(root, "target/ci/history.tsv"), stages, limit, live, stamp,
                        errors)
    return errors, warnings, (f"mode {mode}, {len(amap or [])} acceptance evidence sources, registry {have[0]} rows, M6 gate "
                              f"{len(tok)} with a token <= M6 and {len(r7b)} of rule 7b, budget {limit} s, "
                              f"{sum(counts.values())} blanks S22b")


def self_test():
    """The fake documents are Indonesian like the real ones."""
    st = ("20270101T010000Z", "20270101T020000Z", "20270101T030000Z")
    stages = "oracle rust difftest self-check app newsite"
    tree = {k: m5.FAKE[k] for k in ("docs/stubs.md", "docs/adr/0003-stub-m1-melewati-m4.md", "docs/deviations.md", m5.STUB_REGISTRY)}
    # At the M6 gate the rows with M6 in the fake M5 table are already closed.
    tree["docs/stubs.md"] = tree["docs/stubs.md"].replace("M6 (`SPEC.md:412`)", "M7")
    tree.update({
        "scripts/ci.sh": f'MILESTONE="${{KARAT_MILESTONE:-M6}}"\n[ "${{stages[*]}}" = full ] && stages=({stages})\n',
        MAP: "# map\n" + "".join(f"{n}\tlog\tscript{n}\t{'app' if n == 2 else 'newsite'}\tS{n}\n" for n in ACCEPTANCE),
        ACC_MAP: "# Peta\n\n## 2. Bukti per acceptance\n\n| # | Jenis | Sumber | Langkah | Isi |\n| --- | --- | --- | --- | --- |\n"
                 + "".join(f"| {n} | log | `script{n}` | `{'app' if n == 2 else 'newsite'}` | x |\n"
                           for n in ACCEPTANCE)
                 + "\n## 3. Bukti per FR\n\n| FR-CLI-2 | `scenarios/app/one.yaml`, `scenarios/app` |\n",
        "scenarios/app/one.yaml": "name: app/one\n",
        "docs/spec-errata.md": "".join(f"| {e} | x | x | Status: **disetujui user** |\n" for e in ERRATA),
        "docs/bench.md": "".join(f"- **{b}**: lulus (`target/bench/s22-20270101T000000Z/`)\n" for b in BENCH),
        "docs/bench/s22-20270101T000000Z.tsv": "titik\n",
        "docs/m6/decisions.md": "| K-M6-3 | U2: cadangan 90 menit bila O9 tidak setara |\n",
        "CLAUDE.md": "# C\n\n## Status\n\n- **M6** selesai; registri 3 baris; DEV-1..3.\n",
        "CHANGELOG.md": "# Changelog\n\n### M6 (selesai)\n\n" + "\n".join(FR_M6) + "\n\n### M5\n"})
    report = "\n\n".join(
        ["# M6", "Status dokumen: final"] + [s for s in SECTIONS if s.startswith("## ")]).replace(
        "## 2. A", "### Rekomendasi\n\nLanjut.\n\n## 2. A").replace(
        "## 3. K", "### Status acceptance M6\n\n| # | Status |\n| --- | --- |\n" + "".join(
            f"| {n} | lulus (3 run) |\n" for n in ACCEPTANCE) + "\n## 3. K").replace(
        "## 7. M", "Angka registri: 3 baris stub (D-4 2, diam 1, D-4+diam 0); 1 pengecualian biaya bernama; 2 baris DEV "
        "(DEV-1..DEV-3).\nGerbang registri M6: 0 baris bertoken <= M6, 0 baris aturan 7b.\n"
        "Angka E-24: 0 baris \"Saat dibutuhkan\", 0 kode DR-*.\n\n## 7. M").replace(
        "## 9. B", "Anggaran 55 menit; kesetaraan O9 selisih 0; MemAvailable minimum 2 GB.\n\n## 9. B")
    sec13 = ("\n\n- HEAD kode akhir (`rev_ci`): `REVCI`\n- Tiga run `ci.sh full` berturut-turut:\n  `%s` LULUS, `%s` LULUS,\n"
             "  `%s` LULUS\n- `git diff --name-only <rev_ci>..HEAD`: `docs/m6/laporan.md`\n" % st)

    def hist(s, rev, edit=None):
        rows = {"gate": f"M6 {stages}\t-", "guard:midnight": "ok full\t-", "difftest:self-check": "ok oe\t1600s",
                "schedule-oe": "ok 20 scenarios oracle: oe, 0 violations\t-", "build:desk-bundle": "ok\t-",
                "rust:check-m6-docs": "pre-stamp, 6 acceptance evidence sources, PASSED\t-",
                **{f"acceptance:{n}": "ok karat 3 tests\t-" for n in range(1, 6)},
                **{f"acceptance-m6:{n}": "ok x: 3 tests, 0 skipped\t-" for n in ACCEPTANCE},
                "acceptance-m6:4": "ok doctor_acceptance4: fresh_site, server_script_is_reported\t-", "total": "ok\t3300s"}
        rows.update(edit or {})
        return "".join(f"{s}\t{rev}\t{k}\t{v}\n" for k, v in rows.items() if v is not None)

    fails = total = 0
    tables = ([(45, 45, 6), (71, 74, "P"), (359, 361, 6), (404, 409, "H"), (412, 412, 6)], [(1, 999)])
    for cell, want in (("Saat dibutuhkan (`SPEC.md:406`), cek `DR-X` (E-24)", 0), ("Permanen (SPEC.md:45) (Q1)", 0),
                       ("Saat dibutuhkan (`SPEC.md:406`), cek `DR-X`; FR (`SPEC.md:412`)", 1), ("Q1 `SPEC.md:45`", 1),
                       ("Per bagian (`SPEC.md:406`)", 1), ("FR (`SPEC.md:359-361`)", 1)):
        total += 1
        got = len(gate_counts({"S-X-01": {"_last": cell}}, {}, tables)[1])
        if got != want:
            fails += 1
            print(f"FAILED - rule 7b {cell!r}: want {want}, got {got}", file=sys.stderr)
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for k in ("AUTHOR", "COMMITTER"):
        env.update({f"GIT_{k}_NAME": "karat", f"GIT_{k}_EMAIL": "karat@example.invalid"})
    with tempfile.TemporaryDirectory(prefix="check-m6-docs.") as d:
        def git(*args):
            return subprocess.run(["git", "-C", d, "-c", "commit.gpgsign=false", "-c", "core.hooksPath=" + os.devnull, *args],
                                  env=env, check=True, capture_output=True, text=True).stdout.strip()

        def put(files):
            for rel, text in files.items():
                p = os.path.join(d, rel)
                os.makedirs(os.path.dirname(p), exist_ok=True)
                if text is None:
                    if os.path.exists(p):
                        os.remove(p)
                else:
                    with open(p, "w", encoding="utf-8") as f:
                        f.write(text)

        git("init", "-q")
        put(tree)
        git("add", "-A")
        git("commit", "-q", "-m", "final code")
        rev = git("rev-parse", "--short", "HEAD")
        good = report + sec13.replace("REVCI", rev)
        put({REPORT: good})
        git("add", "-A")
        git("commit", "-q", "-m", "stamp")
        pin = git("rev-parse", "--short", "HEAD")
        hp = os.path.join(d, "history.tsv")

        def case(name, want, text=good, cli="auto", files=None, edit=None, middle="", rows=None, stamp=None):
            """`want`: None = passes, otherwise a part of an error message that must appear. `edit` changes the second
            run."""
            nonlocal fails, total
            total += 1
            put(dict(files or {}, **{REPORT: text}))
            with open(hp, "w", encoding="utf-8") as f:
                f.write(rows if rows is not None else hist(st[0], rev) + middle + hist(st[1], rev, edit) + hist(st[2], rev))
            errors, _, _ = check(d, cli, hp, stamp)
            put({k: tree.get(k) for k in files or {}})
            if (want is None and errors) or (want is not None and not any(want in e for e in errors)):
                fails += 1
                print(f"FAILED - {name}: want {want!r}, got {errors}", file=sys.stderr)

        draft = good.replace("Status dokumen: final", "Status dokumen: draf")
        case("valid skeleton", None, text=None)
        case("skeleton with --final", "does not exist: --mode final rejected", text=None, cli="final")
        case("the research note report.md is not the report", None, text=None, files={"docs/m6/report.md": "# Riset M6: Report\n"})
        case("a report without Status dokumen is not skeleton", "Status dokumen", text="# M6\n")
        case("map without acceptance 6", "acceptance 6 has no evidence source", text=None,
             files={MAP: tree[MAP].replace("6\tlog", "5\tlog")})
        case("map with a step that does not run", "the step app", text=None,
             files={"scripts/ci.sh": tree["scripts/ci.sh"].replace(" app", "")})
        case("broken map", f"{MAP} is missing or invalid", text=None, files={MAP: "1\tlog\n"})
        evidence = 'printf "acceptance-m6:3\\tscript3\\tok\\tx\\n"\n'
        case("log source writes its line", None, text=None, files={"scripts/script3.sh": evidence})
        case("log source without an evidence line", "is not written by scripts/script3.sh", text=None,
             files={"scripts/script3.sh": "true\n"})
        case("log source with another number", "is not written by scripts/script3.sh", text=None,
             files={"scripts/script3.sh": evidence.replace("m6:3", "m6:4")})
        case("Rust test without an evidence line", "is not written by crates/sdk/tests/a/tests/script4.rs", text=None,
             files={"crates/sdk/tests/a/tests/script4.rs": "// acceptance 4\n"})
        acc = tree[ACC_MAP]
        case("no acceptance map", f"{ACC_MAP} does not exist", text=None, files={ACC_MAP: None})
        case("acceptance map lacks one source", "6 log script6 newsite is not in the document", text=None,
             files={ACC_MAP: acc.replace("| 6 | log | `script6` | `newsite` | x |\n", "")})
        case("acceptance map with another step", f"3 log script3 app is not in {MAP}", text=None,
             files={ACC_MAP: acc.replace("`script3` | `newsite`", "`script3` | `app`")})
        case("acceptance map with duplicate rows", "duplicate rows", text=None,
             files={ACC_MAP: acc.replace("| 1 | log | `script1` | `newsite` | x |\n", "| 1 | log | `script1` | `newsite` | x |\n" * 2)})
        case("acceptance map with the Indonesian kind and step of a scenario source", None, text=None, files={
            "scripts/ci.sh": tree["scripts/ci.sh"].replace(" app", " app scenarios-oe"),
            MAP: tree[MAP] + "4\tscenario\tapp\tscenarios-oe\tS4\n",
            ACC_MAP: acc.replace("| 5 | log |", "| 4 | skenario | `app` | `skenario-oe` | x |\n| 5 | log |")})
        gone = acc.replace("one.yaml`,", "two.yaml`,")
        case("acceptance map quotes a file that does not exist", "scenarios/app/two.yaml does not exist", text=None, files={ACC_MAP: gone})
        waiting = gone.replace("`scenarios/app` |", "`scenarios/app` | menunggu S19 |")
        case("a file of a stage that is not merged yet", None, text=None, files={ACC_MAP: waiting})
        case("draft with evidence that waits for a stage", None, text=draft, files={ACC_MAP: waiting})
        case("final with evidence that waits for a stage", "waits for a stage", files={ACC_MAP: waiting})
        case("valid draft with blanks and old numbers", None, text=draft.replace("3 baris stub", "9 baris stub") + "{{diisi S22b:bench: x}}")
        case("draft with --mode skeleton", "--mode skeleton rejected", text=draft, cli="skeleton")
        case("pre-stamp with a bench blank", "unfilled blank", text=draft.replace(": draf", ": pra-stempel") + "{{diisi S22b:bench: x}}")
        case("pre-stamp with a stamp blank", None, text=draft.replace(": draf", ": pra-stempel") + "{{diisi S22b:stempel: x}}")
        case("blank without a category", "without the format", text=draft + "{{diisi S22b nanti}}")
        case("invalid document status", "Status dokumen", text=good.replace(": final", ": selesai"))
        case("section missing", "required section", text=good.replace("## 4. Biaya", "Biaya"))
        case("acceptance without a status", "status of acceptance 3", text=good.replace("| 3 | lulus (3 run) |", "| 3 | belum |"))
        case("wrong registry numbers", "Angka registri", text=good.replace("3 baris stub", "4 baris stub"))
        case("a row with an M6 token left", "M6 registry gate", files={"docs/stubs.md": tree["docs/stubs.md"].replace("| M7 |", "| M6 |")})
        case("CLAUDE.md without M6", "CLAUDE.md Status", files={"CLAUDE.md": "# C\n\n## Status\n\n- **M5** x\n"})
        errata = tree["docs/spec-errata.md"]
        proposal = {"docs/spec-errata.md": errata.replace("| E-29 | x | x | Status: **disetujui user** |", "| E-29 | x | x | Status: **usulan** |")}
        case("errata E-29 still a proposal", "E-29 is not final", files=proposal)
        case("draft with a proposed erratum", None, text=draft, files=proposal)
        case("erratum missing", "the row E-24 is missing", files={"docs/spec-errata.md": errata.replace("| E-24 |", "| E-23 |")})
        case("bench without the NFR-8 decision", "Putusan M6 NFR-8**' is missing",
             files={"docs/bench.md": tree["docs/bench.md"].replace("M6 NFR-8", "M6 lain")})
        case("bench without a stamp summary", "'Putusan M6 memori' names no stamp", files={"docs/bench/s22-20270101T000000Z.tsv": None})
        case("CHANGELOG without one FR", "not named: FR-DESK-1", files={
            "CHANGELOG.md": tree["CHANGELOG.md"].replace("FR-DESK-13\n", "").replace("### M5", "### M5\nFR-DESK-13")})
        case("a scenario of the report does not exist", "the scenario write/gone", text=good.replace("## 7. M", "`write/gone`\n\n## 7. M"))
        case("a scenario of the report exists", None, text=draft.replace("## 7. M", "`app/one`, `scenarios/app/one.yaml`\n\n## 7. M"))
        case("wrong E-24 numbers", "Angka E-24", text=good.replace("E-24: 0 baris", "E-24: 1 baris"))
        case("no E-24 numbers", "'Angka E-24: ...' is missing", text=good.replace("Angka E-24", "Angka lain"))
        m5_default = {"scripts/ci.sh": tree["scripts/ci.sh"].replace(":-M6", ":-M5")}
        case("default gate still M5", "is not M6 yet", files=m5_default)
        case("draft with the default gate M5", None, text=draft, files=m5_default)
        case("section 8 without MemAvailable", "MemAvailable", text=good.replace("MemAvailable", "memori"))
        case("valid final", None)
        case("FAILED run", "total FAILED is not ok", edit={"total": "FAILED\t2000s"})
        case("more than 55 minutes", "exceeds 3300", edit={"total": "ok\t3301s"})
        u2 = {"docs/m6/decisions.md": "| K-M6-20 | G2: cadangan U2 dipakai |\n"}
        t90 = good.replace("55 menit", "90 menit")
        live = [hist(s, rev, {"gate": f"M6 {stages.replace(' self-check', '')}\t-", "difftest:self-check": "ok\t1600s",
                              "total": "ok\t5400s"}) for s in st]
        case("fallback U2 decided: 90 minutes without O9", None, text=t90, files=u2, rows="".join(live))
        case("fallback U2 not decided: live self-check rejected", "self-check not on the OE", rows="".join(live))
        case("time limit", "FAILED time-limit", edit={"background:app": "FAILED time-limit 1800s (x)\t1800s"})
        case("empty lane", "empty lane", edit={"app": "empty\t1s"})
        case("list of empty lanes", "empty lane", edit={"lane:empty": "app\t-"})
        case("override", "not valid for the gate", edit={"guard:midnight": "override x\t-"})
        case("DB tests skipped", "DB tests skipped", edit={"rust:db-tests": "skipped (x)\t-"})
        case("acceptance-m6 missing", "acceptance-m6:4 is not ok", edit={"acceptance-m6:4": "missing x\t-"})
        case("no acceptance-m6 row", "no row acceptance-m6:5", edit={"acceptance-m6:5": None})
        case("an M6 acceptance test is skipped", "has skipped tests", edit={"acceptance-m6:1": "ok x: 3 tests, 1 skipped\t-"})
        case("acceptance 4 with one test", "without the test server_script_is_reported",
             edit={"acceptance-m6:4": "ok doctor_acceptance4: fresh_site\t-"})
        case("an M5 acceptance item is not ok", "acceptance:2", edit={"acceptance:2": "skipped x\t-"})
        case("empty OE scenario schedule", "not scheduled exactly once", edit={"schedule-oe": "empty x\t-"})
        case("no OE scenario schedule", "no row schedule-oe", edit={"schedule-oe": None})
        case("the checker is still skeleton", "must not be skeleton",
             edit={"rust:check-m6-docs": "skeleton, PASSED\t-"})
        case("M5 run", "not a full run", edit={"gate": f"M5 {stages}\t-"})
        case("another run in between", "not consecutive", middle=hist("20270101T013000Z", rev, {"total": "FAILED\t9s"}))
        case("a must be rerun run in between", None, middle=hist("20270101T013000Z", rev, {"total": "must be rerun\t0s"}))
        case("stamp missing", "does not exist", rows=hist(st[0], rev))
        late = "20270101T123100Z"
        case("started outside the hours of M6-D23", "19:31 WIB", text=good.replace(st[2], late),
             rows="".join(hist(s, rev) for s in (*st[:2], late)))
        case("another rev", "is not the same clean `rev_ci`", rows="".join(hist(s, "fff0000") for s in st))
        case("dirty rev", "is not the same clean `rev_ci`", rows="".join(hist(s, rev + "-dirty") for s in st))
        case("two stamps", "exactly three CI stamps", text=good.replace(f"`{st[1]}` LULUS,", ""))
        case("the git diff list differs", "differs from git",
             text=good.replace("`docs/m6/laporan.md`\n", "`docs/other.md`\n"))
        put(dict(tree, **{REPORT: good, "scripts/other.sh": "x\n"}))
        git("add", "-A")
        git("commit", "-q", "-m", "code after rev_ci")
        case("code after rev_ci", "outside docs/")
        # K-M7-1: after the stamp, later commits change code, registries and documents legitimately.
        later = {k: "# M7\n" for k in STAMPED if k != REPORT}
        case("code and documents after the stamp", None, text="# M7\n", files=later, stamp=pin)
        case("the same without the stamp", "Status dokumen", text="# M7\n", files=later)
        case("the report is gone after the stamp", "does not exist", text=None, stamp=pin)
        case("the errata are still read from the working tree", "E-29 is not final", files=proposal, stamp=pin)
        case("unreadable stamp", "cannot be read (git show)", stamp="0000000")
        git("checkout", "-q", "-b", "side", rev)
        case("the stamp is not an ancestor of HEAD", "is not an ancestor of HEAD", stamp=pin)

        # The whole command: a branch published as combined commits (marker), and the same without the marker.
        marker = {"docs/m6/README.md": f"# M6\n\n{PUBLISHED}\n"}
        for name, branch, files, stamp, code, want in (
                ("published, the stamp is on another branch", "side", marker, pin, 0, NO_STAMP.format(pin) + "\n"),
                ("published, the stamp is not in the clone", "side", marker, "0000000", 0, NO_STAMP.format("0000000") + "\n"),
                ("no marker, the stamp is on another branch", "side", {}, pin, 1, "check-m6-docs: mode "),
                ("no marker, the stamp is not in the clone", "side", {}, "0000000", 1, "check-m6-docs: mode "),
                ("marker, but the stamp is in the history", pin, marker, pin, 1, "check-m6-docs: mode ")):
            total += 1
            git("checkout", "-q", "-f", branch)
            put({**tree, REPORT: good, "docs/m6/README.md": None, **files})
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                got = main(["--root", d, "--history", os.devnull], stamp)
            whole = code == 0
            if got != code or (out.getvalue() != want if whole else not out.getvalue().startswith(want)):
                fails += 1
                print(f"FAILED - {name}: want {code} {want!r}, got {got} {out.getvalue()!r}", file=sys.stderr)
    print(f"check-m6-docs --self-test: {total - fails} passed, {fails} failed")
    return 1 if fails else 0


def main(argv, stamp=STAMP_REV):
    if argv[:1] == ["--self-test"]:
        return self_test()
    p = argparse.ArgumentParser(prog="check-m6-docs.sh")
    p.add_argument("--root", default=os.path.dirname(HERE))
    p.add_argument("--mode", default="auto", choices=("auto",) + MODES)
    p.add_argument("--final", action="store_const", const="final", dest="mode")
    p.add_argument("--history")
    a = p.parse_args(argv)
    if published(a.root, stamp):
        print(NO_STAMP.format(stamp))
        return 0
    errors, warnings, line = check(a.root, a.mode, a.history, stamp)
    for kind, msgs in (("WARNING", warnings), ("FAILED", errors)):
        for m in msgs:
            print(f"{kind}: {m}", file=sys.stderr)
    verdict = f"FAILED ({len(errors)} errors)" if errors else "PASSED"
    print(f"check-m6-docs: {line}, {len(warnings)} warnings, {verdict}")
    return 1 if errors else 0


sys.exit(main(sys.argv[2:]))
