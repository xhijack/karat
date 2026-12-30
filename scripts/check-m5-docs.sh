#!/usr/bin/env bash
# Checker of the closing documents of M5 (docs/m5/plan.md M5-D23 a, M5-D3, section 11; docs/m5/decisions.md K-M5-60).
# Called by the stage `rust` of scripts/ci.sh if KARAT_MILESTONE >= M5 (after `--self-test`); `check-m4-docs.sh` still
# runs.
#
#   scripts/check-m5-docs.sh [--mode auto|skeleton|draft|pre-stamp|final] [--final] [--root DIR]
#                            [--history FILE] [--stamp-rev REV|none]
#                                               (--history and --stamp-rev only for --self-test, which sets
#                                               CHECK_M5_DOCS_SELF_TEST=1; otherwise refused with code 2, pattern of
#                                               review G1 B11; defaults <root>/target/ci/history.tsv and the M5 stamp
#                                               commit)
#   scripts/check-m5-docs.sh --self-test        negative tests: fake documents must be rejected, valid documents
#                                               accepted (CHECK_M5_DOCS_VERBOSE=1 prints the output of every case)
#
# Mode (default `auto`):
#   skeleton     docs/m5/report.md does not exist. Before (rehearsal G4, M5-D3) this mode ran the checks that could
#                already run, with the rest as WARNINGs; since S26b (M5-D23 a: mode final is in place, the report has
#                passed the status pre-stamp/final) this mode ALWAYS FAILS, also through `--mode skeleton`: the report
#                must exist. The other checks still run so that the output is complete (soft = warnings as in draft).
#   draft        the line `Status dokumen: draf` in the report: blanks `{{diisi S26b:<category>: ...}}` may remain;
#                differences in registry/DEV numbers, CHANGELOG, deps, notices, CLAUDE.md and bench decisions are only
#                WARNINGs.
#   pre-stamp    the line `Status dokumen: pra-stempel`, for the three closing runs of S26b: only blanks of the category
#                `stempel` may remain; everything is strict.
#   final        no blanks; `--final` = `--mode final`. In addition: section 13 of the report is matched against
#                target/ci/history.tsv (three consecutive full M5 runs for the same rev, each with `total ok`
#                <= 3,300 seconds (55 minutes, K-M5-60), without `rust:db-tests skipped`, all `acceptance:*` rows `ok`;
#                for every acceptance in scripts/ci-acceptance-map.tsv: the kind `spec` needs a gated row `ok oracle`
#                AND `ok karat`, the kind `log` needs a log row (G4A-5, K-M5-78); the rows
#                `guard:midnight` exist and are all `ok` (an override is rejected, K-M5-74; requested by G4-fix-h); the
#                row `rust:check-m5-docs` is not skeleton and PASSED; S26b (K-M5-82 c, requested by G4-fix-h): the rows
#                `guard:midnight override`, `cleaner:oracle-cache override` (DIFFTEST_ORACLE_CACHE_CLEAR=0) and
#                `FAILED time-limit` are rejected with a message of their own; a run with `total must be rerun` (the
#                midnight guard refused to start) or `total invalid` (override) is not a closing run: it is rejected if
#                it is stamped and not counted when "consecutive" is checked (a FAILED run still breaks the sequence)),
#                and M5-D23 c is run for real (G4A-4, K-M5-78):
#                `git diff --name-only <rev_ci> HEAD` in <root> (rev_ci an ancestor of HEAD) only touches `docs/`,
#                `CHANGELOG.md`, `CLAUDE.md`, and equals exactly the list of paths in backticks in the item
#                `- \`git diff --name-only ...\`` of section 13.
# An explicit mode can only make the document status stricter, not looser; an invalid status = final. Blank categories:
# `bench` (official bench of S26b), `gelombang5` (merged handoffs of wave 5), `stempel` (stamp commit).
#
# Stamp pin (K-M6-4, pattern of K-M5-5): after M5 was closed, the files in `STAMPED` (the report, decisions.md of M5,
# the stub registry and its gate test, the deviations, ADR 0003, CLAUDE.md, CHANGELOG.md, scripts/ci.sh, the acceptance
# map) are read at the M5 stamp commit `c333aec` through `git show`, not the working tree, and M5-D23 c checks
# `git diff --name-only <rev_ci> c333aec`, not HEAD: M6 commits change those files legitimately. A stamp that is
# unreadable or not an ancestor of HEAD = an error, and so is a report that is missing from the working tree. Other
# files (bench, errata, upstream-map, deps, notices, scenario paths) are still read from the working tree.
# `--stamp-rev none` (self-test): the behaviour before the stamp.
#
# The rows of history.tsv that were written before the scripts became English (all closing runs of M5) are mapped to the
# English words above with scripts/report/history-words.tsv when the file is loaded.
#
# What is checked (an error in all modes unless stated otherwise):
#  1. docs/m5/report.md (not skeleton): the line `Status dokumen`, the required sections (pattern of docs/m4/report.md:
#     summary and recommendation, acceptance, speed, cost, performance, deviations, quality, CI time, differences from
#     SPEC, risks, pending user decisions, manual actions, stamp), the subsections "Rekomendasi" and "Status acceptance
#     M5".
#  2. The table "Status acceptance M5": rows 1-5, status `lulus ...` or `gagal ...`. As long as the status cell of U8 in
#     docs/m5/decisions.md is still "ditunggu"/"menunggu" (M5-D23 a), a passed status of acceptance 2, 3 and 5 must
#     start with "lulus menurut tafsir U8 b–d, menunggu user"; after U8 is decided, the phrase "menunggu user" is
#     rejected. A passed acceptance 4 names E-22 (tags in the sidebar, U8 a).
#  3. The line `Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k pengecualian biaya bernama; n baris DEV
#     (DEV-1..DEV-m ...` = the count of docs/stubs.md, ADR 0003 (k = the ACTIVE rows of the table "Pengecualian biaya
#     bernama", without rows marked "baris dihapus", same as `marked_as_removed` in stub_registry.rs; G4A-3, K-M5-78),
#     docs/deviations.md;
#     the line `Gerbang registri M5: X baris bertoken <= M5, Y baris aturan 7b` = the machine count (tokens
#     `\bM\d\b(?!-D)` <= 5 in the column "Dihapus di"; rule 7b with the tables `MILESTONE_ITEMS` and `VALID_SPEC` parsed
#     from crates/karat-cli/tests/stub_registry.rs, one source with the gate test). In pre-stamp/final X and Y must be 0
#     (DoD: no rows with "Dihapus di" <= M5). Section 8 of the report states the budget "55 menit" (K-M5-60).
#  4. Scenario paths in backticks in the report exist in scenarios/.
#  5. docs/spec-errata.md has E-22 (U8 a, written by S26).
#  6. docs/bench.md: the lines `- **Putusan M5 throughput**`, `- **Putusan M5 p99 getdoc**`, `- **Putusan M5 memori**`
#     (a different prefix from section 10 of M4, handoff-s25); in pre-stamp/final each names the stamp
#     `target/bench/<stamp>/` whose summary is in docs/bench/*<stamp>*.tsv.
#  7. The Status section of CLAUDE.md: the item `- **M5**` (an error in all modes); the number of registry rows and
#     `DEV-1..<highest>` (a warning in skeleton/draft).
#  8. ADR 0003: the section with the general rule K-M5-52; the row S-DOC-21 in the table "Pengecualian biaya bernama"
#     has the status "Disetujui user" (U4 a, K-M5-42); that table is without "menunggu Gate 2".
#  9. DoD documents of gaps G8: docs/upstream-map.md has the upstream paths of the G8 list (an error in all modes); the
#     M5 section of CHANGELOG.md has every FR ID of M5 (FR-DESK-7..9, FR-DB-8, FR-JOB-1..3, FR-AUTH-6/7, FR-CLI-1,
#     FR-CLI-5/9/10); docs/deps.md has rpassword, fancy-regex, zxcvbn, pytz, mariadb-dump, `mariadb`, `tar`, gpg;
#     THIRD_PARTY_NOTICES.md has the sections zxcvbn, croniter, markdown2, pytz, python-dateutil, sqlparse and is
#     without the sentence "masih menunggu S23" (notices of ADR 0006).
# 10. The blanks `{{diisi S26b:...}}` in the report and the closing documents according to the mode (wrong format = an
#     error).
# Last output line: a one-line summary `check-m5-docs: mode <mode>, ...` (scripts/ci.sh records what follows
# "mode " in target/ci/history.tsv as `rust:check-m5-docs <mode>, ...`).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"

if [ "${1:-}" = --self-test ]; then
  exec python3 -I - --self-test "$here/check-m5-docs.sh" <<<"$(sed -n '/^# ===== PYTHON =====$/,$p' "$0" | tail -n +2)"
fi
args=(--words "$here/report/history-words.tsv")
while [ $# -gt 0 ]; do
  case "$1" in
    --root) root="$2"; shift 2 ;;
    --mode) args+=(--mode "$2"); shift 2 ;;
    --final) args+=(--mode final); shift ;;
    --history)
      # Pattern of review G1 B11 (check-m4-docs.sh --stamp-rev): the source of the CI stamps may only be replaced by the
      # --self-test, so that the --final check in ci.sh cannot be pointed to another history.
      if [ "${CHECK_M5_DOCS_SELF_TEST:-}" != 1 ]; then
        echo "check-m5-docs: --history is only for --self-test" >&2
        exit 2
      fi
      args+=(--history "$2"); shift 2 ;;
    --stamp-rev)
      # K-M6-4: the stamp pin may only be replaced by the --self-test (temporary repo), for the same reason as
      # --history.
      if [ "${CHECK_M5_DOCS_SELF_TEST:-}" != 1 ]; then
        echo "check-m5-docs: --stamp-rev is only for --self-test" >&2
        exit 2
      fi
      args+=(--stamp-rev "$2"); shift 2 ;;
    *) echo "check-m5-docs: unknown argument: $1" >&2; exit 2 ;;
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

PLACEHOLDER = re.compile(r"\{\{diisi S26b:([a-z0-9]+):[^}]*\}\}")
CATEGORIES = ("bench", "gelombang5", "stempel")
MODES = ("skeleton", "draft", "pre-stamp", "final")
# The documents are Indonesian: value of the line `Status dokumen` -> mode.
DOC_MODES = {"draf": "draft", "pra-stempel": "pre-stamp", "final": "final"}
ALLOWED = {"skeleton": set(CATEGORIES), "draft": set(CATEGORIES), "pre-stamp": {"stempel"}, "final": set()}
REPORT = "docs/m5/report.md"
SECTIONS = [
    "## 1. Ringkasan dan rekomendasi",
    "## 2. Acceptance M5 dan DoD",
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
SUBSECTIONS = ["### Rekomendasi", "### Status acceptance M5"]
U8_STMT = "lulus menurut tafsir U8 b–d, menunggu user"
U8_ACC = ("2", "3", "5")
FR_M5 = ("FR-DESK-7", "FR-DESK-8", "FR-DESK-9", "FR-DB-8", "FR-JOB-1", "FR-JOB-2", "FR-JOB-3", "FR-AUTH-6",
         "FR-AUTH-7", "FR-CLI-1", "FR-CLI-5", "FR-CLI-9", "FR-CLI-10")
# gaps G8 (docs/m5/gaps.md): upstream paths that must have a row in docs/upstream-map.md.
G8_UPSTREAM = ("frappe/desk/form/assign_to.py", "frappe/desk/doctype/tag", "frappe/share.py", "frappe/custom/doctype/",
               "frappe/database/schema.py", "frappe/utils/background_jobs.py", "frappe/utils/scheduler.py",
               "frappe/commands/site.py", "frappe/utils/backups.py", "LoginAttemptTracker")
G8_DEPS = ("rpassword", "fancy-regex", "zxcvbn", "pytz", "mariadb-dump", "`mariadb`", "`tar`", "gpg")
NOTICES = ("zxcvbn", "croniter", "markdown2", "pytz", "python-dateutil", "sqlparse")
BENCH = ("Putusan M5 throughput", "Putusan M5 p99 getdoc", "Putusan M5 memori")
SCANNED = [
    REPORT,
    "docs/bench.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "docs/spec-errata.md",
    "docs/upstream-map.md",
    "docs/deps.md",
    "docs/adr/0003-stub-m1-melewati-m4.md",
    "THIRD_PARTY_NOTICES.md",
]
SCEN = re.compile(r"`((?:desk|read|write|auth|www)/[A-Za-z0-9_./-]+?)(#\d+)?`")
STAMP = re.compile(r"\b\d{8}T\d{6}Z\b")
TOKEN = re.compile(r"(?<![\w])M(\d)(?![\w])(?!-D)")
BUDGET_S = 3300  # K-M5-60: 55 minutes per run of the M5 gate
GATE = 5
STUB_REGISTRY = "crates/karat-cli/tests/stub_registry.rs"
D12 = "docs/m1/decisions.md:"
# The M5 stamp commit (docs/m5/report.md section 13; K-M6-4) and the files that are read at that commit.
M5_STAMP_REV = "c333aec"
STAMPED = (REPORT, "docs/m5/decisions.md", "docs/stubs.md", "docs/deviations.md",
           "docs/adr/0003-stub-m1-melewati-m4.md", "CLAUDE.md", "CHANGELOG.md", STUB_REGISTRY, "scripts/ci.sh",
           "scripts/ci-acceptance-map.tsv")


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
        p = subprocess.run(["git", "-C", root, "show", f"{rev}:{rel}"], capture_output=True)
    except OSError as e:
        return None, str(e)
    if p.returncode != 0:
        return None, (p.stderr.decode("utf-8", "replace").strip().splitlines() or ["git show failed"])[-1]
    return p.stdout.decode("utf-8"), None


def reader(root, stamp, errors, stamped=STAMPED):
    """File reader: `stamped` at the stamp commit (once per file), the rest from the working tree (K-M6-4)."""
    cache = {}

    def rd(rel):
        if stamp is None or rel not in stamped:
            return read(root, rel)
        if rel not in cache:
            cache[rel], err = read_at(root, stamp, rel)
            if err:
                errors.append(f"{rel} at the closing stamp {stamp} cannot be read (git show): {err}")
        return cache[rel]
    return rd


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


def removed_row(line):
    """An ADR table row marked "baris dihapus" (counterpart of `marked_as_removed` in stub_registry.rs; G4A-3,
    K-M5-78)."""
    return "baris dihapus" in line.lower()


# ---------------------------------------------------------------------------------------------------------------------
# Rules 6 and 7b (counterpart of crates/karat-cli/tests/stub_registry.rs: milestone_tokens, references,
# is_valid_reference, reference_item, violates_7b). The tables are parsed from that test file so that there is no second
# copy.
# Names in that file: the item table, its type, the permanent and heading items; the range table, its type and its two
# fields.
RULE_NAMES = (
    ("MILESTONE_ITEMS", "Item", "Permanent", "Heading", "VALID_SPEC", "LineRange", "from", "until"),
    # the file at the M5 stamp commit (K-M6-4)
    ("MILESTONE_BUTIR", "Butir", "Permanen", "Kepala", "SPEC_SAH", "Rentang", "dari", "sampai"),
)


def parse_rule_tables(src):
    """(MILESTONE_ITEMS [(a, b, m|'P'|'H')], VALID_SPEC [(a, b)]) from the source of stub_registry.rs ('P' = permanent,
    'H' = heading); None if unreadable."""
    for table, item, permanent, heading, spec, line_range, first, last in RULE_NAMES:
        mi = re.search(rf"const {table}: &\[\(u32, u32, {item}\)\] = &\[(.*?)\n\];", src, re.S)
        vs = re.search(rf"const {spec}: &\[{line_range}\] = &\[(.*?)\n\];", src, re.S)
        if not mi or not vs:
            continue
        items = []
        for a, b, kind, m in re.findall(rf"\((\d+), (\d+), {item}::(Milestone\((\d+)\)|{permanent}|{heading})\)",
                                        mi.group(1)):
            items.append((int(a), int(b), int(m) if m else ("P" if kind == permanent else "H")))
        valid = [(int(a), int(b)) for a, b in re.findall(rf"{first}: (\d+),\s*{last}: (\d+),", vs.group(1))]
        if items and valid:
            return items, valid
    return None


def refs(cell):
    """SPEC references (a, b) in the cell "Dihapus di": `SPEC.md:a`, `a-b`, `a/b`, and the continuation `` `:a` ``."""
    out = []

    def take(rest):
        while True:
            m = re.match(r"(\d+)(?:-(\d+))?", rest)
            if not m:
                return
            a = int(m.group(1))
            b = int(m.group(2)) if m.group(2) else a
            out.append((a, b))
            rest = rest[m.end():]
            if not rest.startswith("/"):
                return
            rest = rest[1:]

    for m in re.finditer(r"SPEC\.md:", cell):
        take(cell[m.end():])
    if out:
        for m in re.finditer(r"`:", cell):
            take(cell[m.end():])
    return out


def item_of(tables, n):
    for a, b, m in tables[0]:
        if a <= n <= b:
            return m
    return "H"


def ref_milestone(tables, r):
    out = "H"
    for n in range(r[0], r[1] + 1):
        m = item_of(tables, n)
        if isinstance(m, int):
            out = min(out, m) if isinstance(out, int) else m
        elif m == "P" and out == "H":
            out = "P"
    return out


def ref_valid(tables, r):
    def inside(n):
        return any(a <= n <= b for a, b in tables[1])
    return r[0] <= r[1] and inside(r[0]) and inside(r[1])


def violates_7b(tables, r, gate=GATE):
    m = ref_milestone(tables, r)
    if m == "P":
        return False
    return not (isinstance(m, int) and m > gate)


def gate_counts(rows, exc, tables, gate=GATE):
    """(rows with a token <= gate, rows with a reference that breaks rule 7b), a list of IDs each."""
    tok = sorted(i for i, r in rows.items() if any(int(t) <= gate for t in TOKEN.findall(r["_last"])))
    r7b = []
    for i, r in rows.items():
        if i in exc:
            continue
        if any(ref_valid(tables, x) and violates_7b(tables, x, gate) for x in refs(r["_last"])):
            r7b.append(i)
    return tok, sorted(r7b)


# ---------------------------------------------------------------------------------------------------------------------
def u8_pending(decisions):
    row = next((l for l in (decisions or "").splitlines() if l.startswith("| U8 |")), None)
    if row is None:
        return True, "docs/m5/decisions.md: the row U8 is missing"
    return bool(re.search(r"ditunggu|menunggu", cells(row)[-1], re.I)), None


def load_words(path):
    """history-words.tsv: a function (key, value) -> (key, value) that maps the words of old history.tsv rows to English
    (same rules as `Words` in scripts/report/ci-stats.py); None if the file cannot be read."""
    text = read("", path)
    if text is None:
        return None
    table = {"key": {}, "value": {}}
    for line in text.splitlines():
        if line.strip() and not line.startswith("#"):
            kind, old, new = line.split("\t")
            table[kind][old] = new

    def mapper(kind, before, after):
        old = "|".join(re.escape(w) for w in sorted(table[kind], key=len, reverse=True))
        rx = re.compile(f"{before}(?:{old}){after}") if old else None
        return lambda s: rx.sub(lambda m: table[kind][m.group(0)], s) if rx else s

    key = mapper("key", r"(?:^|(?<=:)|(?=:))", r"(?:$|(?=:)|(?<=:))")
    value = mapper("value", r"\b", r"\b")
    return lambda k, v: (key(k), value(v))


def parse_history(text, words):
    runs, order = {}, []
    for line in (text or "").splitlines():
        p = line.split("\t")
        if len(p) < 4:
            continue
        st, rev = p[0], p[1]
        key, val = words(p[2], p[3])
        extra = p[4] if len(p) > 4 else "-"
        if st not in runs:
            runs[st] = {"rev": rev, "rows": []}
            order.append(st)
        runs[st]["rows"].append((key, val, extra))
    return runs, order


def acceptance_map(text):
    """scripts/ci-acceptance-map.tsv: {n: set(kind)} (kind `spec` or `log`); None if it cannot be read."""
    out = {}
    for line in (text or "").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        p = line.split("\t")
        if len(p) >= 2 and p[0].isdigit() and p[1] in ("spec", "log"):
            out.setdefault(int(p[0]), set()).add(p[1])
    return out or None


def acceptance_rows_ok(run_rows, amap, s, errors):
    """G4A-5 (review G4, K-M5-78): all `acceptance:*` rows ok; spec = gated rows `ok oracle` AND `ok karat` (a row that
    ends with "(report)" is no evidence), log = a test row (`ok` without a target word)."""
    for k, v, _ in run_rows:
        if k.startswith("acceptance:") and not v.startswith("ok"):
            errors.append(f"history.tsv {s}: {k} is not ok ({v})")
    for n in sorted(amap):
        vals = [v for k, v, _ in run_rows if k == f"acceptance:{n}" and v.startswith("ok")
                and not v.rstrip().endswith("(report)")]
        if not any(k == f"acceptance:{n}" for k, _, _ in run_rows):
            errors.append(f"history.tsv {s}: no row acceptance:{n}")
            continue
        words = [v.split()[1] if len(v.split()) > 1 else "" for v in vals]
        if "spec" in amap[n]:
            for target in ("oracle", "karat"):
                if target not in words:
                    errors.append(f"history.tsv {s}: acceptance:{n} has no gated row `ok {target}` (G4A-5)")
        if "log" in amap[n] and not any(w not in ("oracle", "karat") for w in words):
            errors.append(f"history.tsv {s}: acceptance:{n} has no test log row (G4A-5)")


def git_lines(root, *args):
    p = subprocess.run(["git", "-C", root, *args], capture_output=True, text=True)
    return p.returncode, [l for l in p.stdout.splitlines() if l.strip()], p.stderr.strip()


DIFF_OK = re.compile(r"^(docs/.+|CHANGELOG\.md|CLAUDE\.md)$")


def check_stamp_diff(root, sec13, rev_ci, stamp, errors):
    """G4A-4 (review G4, K-M5-78; M5-D23 c): the commits after rev_ci only touch docs/, CHANGELOG.md, CLAUDE.md, checked
    with a real `git diff --name-only` and matched against the list in section 13. The end is the M5 stamp commit after
    the closing (K-M6-4), HEAD before that."""
    tip = stamp or "HEAD"
    rc, top, err = git_lines(root, "rev-parse", "--show-toplevel")
    if rc != 0 or not top or os.path.realpath(top[0]) != os.path.realpath(root):
        errors.append(f"git: {root} is not the root of a git repo ({err or (top[0] if top else '-')}); M5-D23 c cannot "
                      f"be checked")
        return
    rc, full, err = git_lines(root, "rev-parse", "--verify", "--quiet", rev_ci + "^{commit}")
    if rc != 0 or not full:
        errors.append(f"git: `rev_ci` {rev_ci} is not a commit in this repo")
        return
    for anc, desc, label in ((full[0], tip, f"`rev_ci` {rev_ci}"), (tip, "HEAD", f"the closing stamp {tip}")):
        if subprocess.run(["git", "-C", root, "merge-base", "--is-ancestor", anc, desc],
                          capture_output=True).returncode != 0:
            errors.append(f"git: {label} is not an ancestor of {desc}")
            return
    rc, changed, err = git_lines(root, "diff", "--name-only", full[0], tip)
    if rc != 0:
        errors.append(f"git diff --name-only {rev_ci} {tip} failed: {err}")
        return
    bad = [p for p in changed if not DIFF_OK.match(p)]
    if bad:
        errors.append(f"M5-D23 c: the commits after `rev_ci` {rev_ci} touch paths outside docs/, CHANGELOG.md, "
                      f"CLAUDE.md: {', '.join(bad)}")
    listed, inside = [], False
    for line in sec13.splitlines():
        if line.startswith("- "):
            inside = "git diff --name-only" in line
        if inside:
            listed += [t for t in re.findall(r"`([^`]+)`", line) if "git diff" not in t]
    if not listed:
        errors.append("report.md section 13: the item '- `git diff --name-only <rev_ci>..HEAD`: `<path>`, ...' has no "
                      "list of paths")
    elif set(listed) != set(changed):
        errors.append(f"report.md section 13: the list `git diff --name-only` ({', '.join(sorted(set(listed)))}) "
                      f"differs from git ({', '.join(changed) or '-'})")


# S26b (K-M5-82, requested by G4-fix-h): values of the `total` row that are not a closing run (scripts/ci.sh: the
# midnight guard refused to start or part of the stages ran without a failure = `must be rerun`; an override of the
# guard or of the cache cleaner = `invalid`).
NOT_RUN = {"must be rerun": "the midnight guard refused to start, K-M5-74",
           "invalid": "override KARAT_CI_MIDNIGHT_GUARD=off or DIFFTEST_ORACLE_CACHE_CLEAR=0, K-M5-74/K-M5-82 c"}


def run_total(run):
    tot = [v for k, v, _ in run["rows"] if k == "total"]
    return tot[-1] if tot else None


def full_stages(ci_sh):
    m = re.search(r'\[ "\$\{stages\[\*\]\}" = full \] && stages=\(([^)]*)\)', ci_sh or "")
    return m.group(1).split() if m else None


def check_history(root, report, hist_path, words_path, stamp, rd, errors):
    sec13 = section(report, "## 13. Stempel penutupan")
    if "git diff --name-only" not in sec13:
        errors.append("report.md section 13: no `git diff --name-only <rev_ci>..HEAD` (M5-D23 c)")
    rm = re.search(r"`rev_ci`\)?:\s*`([0-9a-f]{7,40})`", sec13)
    if not rm:
        errors.append("report.md section 13: the line 'HEAD kode akhir (`rev_ci`): `<hash>`' is missing")
    else:
        check_stamp_diff(root, sec13, rm.group(1), stamp, errors)
    bullet, inside = [], False
    for line in sec13.splitlines():
        if line.startswith("- "):
            inside = line.startswith("- Tiga run")
        if inside:
            bullet.append(line)
    stamps = []
    for s in STAMP.findall("\n".join(bullet)):
        if s not in stamps:
            stamps.append(s)
    if len(stamps) != 3:
        errors.append(f"report.md section 13: the item '- Tiga run ...' must name exactly three CI stamps, it has "
                      f"{len(stamps)}")
        return
    stages = full_stages(rd("scripts/ci.sh"))
    if not stages:
        errors.append("scripts/ci.sh: the list of `full` stages cannot be read")
        return
    amap = acceptance_map(rd("scripts/ci-acceptance-map.tsv"))
    if amap is None:
        errors.append("scripts/ci-acceptance-map.tsv cannot be read (acceptance evidence per target, G4A-5)")
        return
    words = load_words(words_path)
    if words is None:
        errors.append(f"{words_path} cannot be read (the words of old history.tsv rows)")
        return
    try:
        with open(hist_path, encoding="utf-8") as f:
            runs, order = parse_history(f.read(), words)
    except FileNotFoundError:
        errors.append(f"{hist_path} does not exist (the stamps of the three runs cannot be matched)")
        return
    full_m5 = []
    for st in order:
        g = next((v for k, v, _ in runs[st]["rows"] if k == "gate"), None)
        # S26b (K-M5-82): a run with `total must be rerun`/`invalid` is not a closing run and does not break the
        # sequence.
        if g and g.split()[0] == "M5" and set(stages) <= set(g.split()[1:]) and run_total(runs[st]) not in NOT_RUN:
            full_m5.append(st)
    revs = set()
    for s in stamps:
        if s not in runs:
            errors.append(f"history.tsv: the stamp {s} does not exist")
            continue
        run = runs[s]
        revs.add(run["rev"])
        if s not in full_m5:
            errors.append(f"history.tsv {s}: not a full run with KARAT_MILESTONE=M5 (the gate row must be `M5 "
                          f"{' '.join(stages)}`)")
        tot = [(v, x) for k, v, x in run["rows"] if k == "total"]
        if tot and tot[-1][0] in NOT_RUN:
            errors.append(f"history.tsv {s}: total {tot[-1][0]} is not a closing run ({NOT_RUN[tot[-1][0]]})")
        if not tot or tot[-1][0] != "ok":
            errors.append(f"history.tsv {s}: no row `total ok`")
        else:
            sec = re.fullmatch(r"(\d+)s", tot[-1][1])
            if not sec or int(sec.group(1)) > BUDGET_S:
                errors.append(f"history.tsv {s}: total {tot[-1][1]} exceeds {BUDGET_S} seconds (55 minutes, K-M5-60)")
        for k, v, _ in run["rows"]:
            if k == "rust:db-tests" and v.startswith("skipped"):
                errors.append(f"history.tsv {s}: DB tests skipped ({v})")
        acceptance_rows_ok(run["rows"], {**{n: set() for n in range(1, 6)}, **amap}, s, errors)
        guard = [v for k, v, _ in run["rows"] if k == "guard:midnight"]
        if not guard:
            errors.append(f"history.tsv {s}: no row guard:midnight (K-M5-74)")
        for v in guard:
            if v.startswith("override"):
                errors.append(f"history.tsv {s}: guard:midnight override ({v}): the run is not valid for the gate "
                              f"(KARAT_CI_MIDNIGHT_GUARD=off, K-M5-74)")
            elif not v.startswith("ok"):
                errors.append(f"history.tsv {s}: guard:midnight is not ok ({v}; `must be rerun` is not valid for the "
                              f"gate, K-M5-74)")
        for k, v, _ in run["rows"]:
            if k == "cleaner:oracle-cache":
                errors.append(f"history.tsv {s}: {k} {v}: the run is not valid for the gate "
                              f"(DIFFTEST_ORACLE_CACHE_CLEAR=0, oracle worker cache cleaner K-M5-74 skipped; "
                              f"K-M5-82 c)")
            elif "time-limit" in v and v.startswith("FAILED"):
                errors.append(f"history.tsv {s}: {k} {v} (background stage hung, K-M5-82 c)")
        docs = [v for k, v, _ in run["rows"] if k == "rust:check-m5-docs"]
        if not docs or any(v.startswith("skeleton") or not v.endswith("PASSED") for v in docs):
            errors.append(f"history.tsv {s}: the row rust:check-m5-docs must exist, not be skeleton, and be PASSED "
                          f"({'; '.join(docs) or '-'})")
    if len(revs) > 1:
        errors.append(f"history.tsv: the three runs are for different revs ({', '.join(sorted(revs))})")
    elif revs and rm and not next(iter(revs)).startswith(rm.group(1)[:7]):
        errors.append(f"history.tsv: rev {next(iter(revs))} of the three runs is not the `rev_ci` {rm.group(1)} of the "
                      f"report")
    idx = [full_m5.index(s) for s in stamps if s in full_m5]
    if len(idx) == 3 and sorted(idx) != list(range(min(idx), min(idx) + 3)):
        errors.append("history.tsv: the three runs are not consecutive (another full M5 run is between them)")


def check(root, mode_arg, hist_path, words_path, stamp):
    errors, warnings = [], []
    rd = reader(root, stamp, errors)
    # A report that is missing from the working tree is still an error although its content is read at the stamp.
    report = rd(REPORT) if read(root, REPORT) is not None else None
    declared = None
    if report is None:
        # S26b (M5-D23 a): mode skeleton was only for the G4 rehearsal before the report existed; now that the report
        # has passed the status pre-stamp/final (M5 closed), a missing report is an error in all modes.
        mode = "skeleton"
        errors.append(f"{REPORT} does not exist: mode skeleton is rejected since S26b (M5-D23 a; --mode {mode_arg})")
    else:
        m = re.search(r"^Status dokumen: (\S+)\s*$", report, re.M)
        declared = m.group(1) if m else None
        if declared not in DOC_MODES:
            errors.append(f"report.md: the line 'Status dokumen: <{'|'.join(DOC_MODES)}>' is missing or invalid "
                          f"({declared!r})")
        mode = DOC_MODES.get(declared, "final")
        if mode_arg == "skeleton":
            errors.append(f"--mode skeleton rejected: {REPORT} exists")
        elif mode_arg != "auto" and MODES.index(mode_arg) > MODES.index(mode):
            mode = mode_arg
    soft = warnings if mode in ("skeleton", "draft") else errors

    stubs = rd("docs/stubs.md") or ""
    adr = rd("docs/adr/0003-stub-m1-melewati-m4.md") or ""
    devs = rd("docs/deviations.md") or ""
    errata = read(root, "docs/spec-errata.md") or ""
    claude = rd("CLAUDE.md") or ""
    bench = read(root, "docs/bench.md") or ""
    rows = registry(stubs)
    if not rows:
        errors.append("docs/stubs.md: the registry is empty or has no header '| ID |'")
    exc = adr_table(adr, "Pengecualian biaya bernama")
    if not exc:
        errors.append("ADR 0003: the table 'Pengecualian biaya bernama' is empty")
    # G4A-3 (review G4, K-M5-78): only active rows are counted and exempt from rule 7b; rows marked "baris dihapus"
    # (e.g. the four rows that S23 ported) stay in the table as history.
    exc_active = {i: l for i, l in exc.items() if not removed_row(l)}
    classes = {}
    for r in rows.values():
        classes[r.get("Kelas", "?")] = classes.get(r.get("Kelas", "?"), 0) + 1
    dev_ids = sorted(int(x) for x in re.findall(r"^\| DEV-(\d+) \|", devs, re.M))
    tables = parse_rule_tables(rd(STUB_REGISTRY) or "")
    if tables is None:
        errors.append(f"{STUB_REGISTRY}: the tables {RULE_NAMES[0][0]}/{RULE_NAMES[0][4]} cannot be read (rule 7b)")
        tok, r7b = [], []
    else:
        tok, r7b = gate_counts(rows, exc_active, tables)
    computed = {
        "rows": len(rows), "d4": classes.get("D-4", 0), "silent": classes.get("diam", 0),
        "d4silent": classes.get("D-4+diam", 0), "exc": len(exc_active), "dev": len(dev_ids),
        "devmax": dev_ids[-1] if dev_ids else 0, "tok": len(tok), "r7b": len(r7b),
    }
    if tok or r7b:
        (warnings if mode in ("skeleton", "draft") else errors).append(
            f"M5 registry gate: {len(tok)} rows with a token <= M5 ({', '.join(tok) or '-'}), {len(r7b)} rows of rule "
            f"7b ({', '.join(r7b) or '-'}) (KARAT_STUB_GATE=M5, M5-D19 a)")

    # 1-4. report
    if report is not None:
        heads = [l for l in report.splitlines() if l.startswith("## ") or l.startswith("### ")]
        for s in SECTIONS + SUBSECTIONS:
            if not any(h.startswith(s) for h in heads):
                errors.append(f"report.md: required section missing: {s!r}")
        pending, u8err = u8_pending(rd("docs/m5/decisions.md"))
        if u8err:
            errors.append(u8err)
        acc = section(report, "### Status acceptance M5", "### ")
        status = {}
        for line in acc.splitlines():
            if line.startswith("| ") and not line.startswith("| ---"):
                c = cells(line)
                if c[0] in ("1", "2", "3", "4", "5"):
                    status[c[0]] = c[1] if len(c) > 1 else ""
        for n in ("1", "2", "3", "4", "5"):
            st = status.get(n)
            if st is None:
                errors.append(f"report.md: the table 'Status acceptance M5' has no row {n}")
                continue
            low = st.lower()
            if not (low.startswith("lulus") or low.startswith("gagal")):
                errors.append(f"report.md: the status of acceptance {n} must start with 'lulus' or 'gagal', not {st!r}")
                continue
            if n in U8_ACC and low.startswith("lulus"):
                if pending and not st.startswith(U8_STMT):
                    errors.append(f"report.md: the user has not decided U8 b–d yet, the status of acceptance {n} must "
                                  f"be '{U8_STMT}', not {st!r} (M5-D23 a)")
                if not pending and "menunggu user" in low:
                    errors.append(f"report.md: U8 is decided, the status of acceptance {n} still has 'menunggu user'")
            if n == "4" and low.startswith("lulus") and "E-22" not in st:
                errors.append("report.md: a passed status of acceptance 4 must name E-22 (tags in the sidebar, U8 a)")
        am = re.search(r"^Angka registri: (\d+) baris stub \(D-4 (\d+), diam (\d+), D-4\+diam (\d+)\); (\d+) "
                       r"pengecualian biaya bernama\b.*?; (\d+) baris DEV \(DEV-1\.\.DEV-(\d+)\b", report, re.M)
        if not am:
            errors.append("report.md: the line 'Angka registri: N baris stub (D-4 a, diam b, D-4+diam c); k "
                          "pengecualian biaya bernama; n baris DEV (DEV-1..DEV-m ...' is missing")
        else:
            for k, v in zip(["rows", "d4", "silent", "d4silent", "exc", "dev", "devmax"], am.groups()):
                if int(v) != computed[k]:
                    soft.append(f"report.md 'Angka registri': {k} = {v}, machine count {computed[k]}")
        gm = re.search(r"^Gerbang registri M5: (\d+) baris bertoken <= M5, (\d+) baris aturan 7b\b", report, re.M)
        if not gm:
            errors.append("report.md: the line 'Gerbang registri M5: X baris bertoken <= M5, Y baris aturan 7b' is "
                          "missing")
        else:
            for k, v in zip(["tok", "r7b"], gm.groups()):
                if int(v) != computed[k]:
                    soft.append(f"report.md 'Gerbang registri M5': {k} = {v}, machine count {computed[k]}")
        if "55 menit" not in section(report, "## 8. Waktu CI"):
            soft.append("report.md section 8: the budget '55 menit' of an M5 gate run (K-M5-60) is not stated")
        for mm in SCEN.finditer(report):
            p = mm.group(1).rstrip("/")
            if "." in p:
                continue
            if not (os.path.isfile(os.path.join(root, "scenarios", p + ".yaml"))
                    or os.path.isdir(os.path.join(root, "scenarios", p))):
                errors.append(f"report.md: the scenario `{p}` does not exist (scenarios/{p}.yaml)")
        if mode == "final":
            check_history(root, report, hist_path or os.path.join(root, "target/ci/history.tsv"), words_path, stamp,
                          rd, errors)

    # 5. errata E-22
    if not any(l.startswith("| E-22 |") for l in errata.splitlines()):
        soft.append("docs/spec-errata.md: the row E-22 (acceptance 4, U8 a; written by S26) is missing")

    # 6. bench decisions
    bdir = os.path.join(root, "docs/bench")
    tsvs = [f for f in os.listdir(bdir) if f.endswith(".tsv")] if os.path.isdir(bdir) else []
    for label in BENCH:
        line = next((l for l in bench.splitlines() if l.startswith(f"- **{label}**")), None)
        if line is None:
            soft.append(f"docs/bench.md: the line '- **{label}**' is missing")
            continue
        if mode in ("pre-stamp", "final"):
            ok = any((c := STAMP.search(raw)) and any(c.group(0) in f for f in tsvs)
                     for raw in re.findall(r"target/bench/([^/` ]+)/", line))
            if not ok:
                errors.append(f"docs/bench.md: '{label}' names no stamp target/bench/<stamp>/ whose summary is in "
                              f"docs/bench/")

    # 7. CLAUDE.md
    st = section(claude, "## Status")
    if not st:
        errors.append("CLAUDE.md: the section '## Status' is missing")
    else:
        if not re.search(r"^- \*\*M5\*\*", st, re.M):
            errors.append("CLAUDE.md Status: no item '- **M5**'")
        if not re.search(rf"\b{computed['rows']} baris\b", st):
            soft.append(f"CLAUDE.md Status: does not state the registry size '{computed['rows']} baris'")
        if f"DEV-1..{computed['devmax']}" not in st:
            soft.append(f"CLAUDE.md Status: does not name DEV-1..{computed['devmax']}")

    # 8. ADR 0003
    if not re.search(r"^## .*K-M5-52", adr, re.M):
        errors.append("ADR 0003: the section of the general rule D-4 before an intermediate commit (K-M5-52) is "
                      "missing")
    d21 = exc_active.get("S-DOC-21")
    if d21 is None:
        errors.append("ADR 0003 'Pengecualian biaya bernama': the row S-DOC-21 (U4 a, K-M5-42) is missing")
    elif "Disetujui user" not in cells(d21)[-1]:
        errors.append("ADR 0003 'Pengecualian biaya bernama': the status of S-DOC-21 must be 'Disetujui user ...' "
                      "(K-M5-42)")
    for i, line in exc.items():
        if "menunggu Gate 2" in line:
            errors.append(f"ADR 0003 'Pengecualian biaya bernama': {i} still has 'menunggu Gate 2'")

    # 9. DoD documents G8
    umap = read(root, "docs/upstream-map.md") or ""
    for p in G8_UPSTREAM:
        if p not in umap:
            errors.append(f"docs/upstream-map.md: the G8 upstream path {p!r} is missing")
    changelog = rd("CHANGELOG.md") or ""
    cm = re.search(r"^(#{2,3}) M5\b", changelog, re.M)
    if not cm:
        soft.append("CHANGELOG.md: the M5 section ('### M5 ...') is missing")
    else:
        body = changelog[cm.end():]
        nxt = re.search(rf"^#{{1,{len(cm.group(1))}}} ", body, re.M)
        body = body[:nxt.start()] if nxt else body
        miss = [fr for fr in FR_M5 if not re.search(rf"(?<![\w-]){re.escape(fr)}(?!\d)", body)]
        if miss:
            soft.append(f"CHANGELOG.md section M5: FR IDs not named: {', '.join(miss)}")
    deps = read(root, "docs/deps.md") or ""
    miss = [d for d in G8_DEPS if d not in deps]
    if miss:
        soft.append(f"docs/deps.md: G8 entries missing: {', '.join(miss)}")
    notices = read(root, "THIRD_PARTY_NOTICES.md") or ""
    nheads = [l for l in notices.splitlines() if l.startswith("## ")]
    miss = [n for n in NOTICES if not any(n in h for h in nheads)]
    if miss:
        soft.append(f"THIRD_PARTY_NOTICES.md: notice sections of ADR 0006 missing: {', '.join(miss)}")
    if "masih menunggu S23" in notices:
        soft.append("THIRD_PARTY_NOTICES.md: the sentence 'masih menunggu S23' (the python-dateutil/sqlparse notices "
                    "of handoff-s23 are not applied yet)")

    # 10. blanks
    counts = {}
    for rel in SCANNED:
        text = rd(rel)
        if text is None:
            if rel != REPORT:
                errors.append(f"{rel} does not exist")
            continue
        for pm in PLACEHOLDER.finditer(text):
            cat = pm.group(1)
            counts[cat] = counts.get(cat, 0) + 1
            if cat not in CATEGORIES:
                errors.append(f"{rel}: unknown blank category {cat!r}: {pm.group(0)}")
            elif cat not in ALLOWED[mode]:
                errors.append(f"{rel}: unfilled blank in mode {mode}: {pm.group(0)}")
        if re.search(r"\{\{diisi S26b(?!:[a-z0-9]+:)", text):
            errors.append(f"{rel}: S26b blank without the format '{{{{diisi S26b:<category>: ...}}}}'")
    return errors, warnings, mode, counts, computed


def run(root, mode_arg, hist_path, words_path, stamp):
    errors, warnings, mode, counts, c = check(root, mode_arg, hist_path, words_path, stamp)
    for w in warnings:
        print(f"WARNING: {w}", file=sys.stderr)
    for e in errors:
        print(f"FAILED: {e}", file=sys.stderr)
    n = sum(counts.values())
    detail = ", ".join(f"{k} {v}" for k, v in sorted(counts.items())) or "-"
    verdict = "PASSED" if not errors else f"FAILED ({len(errors)} errors)"
    print(f"check-m5-docs: mode {mode}, registry {c['rows']} rows (D-4 {c['d4']}, silent {c['silent']}, D-4+silent "
          f"{c['d4silent']}), {c['exc']} active exceptions, DEV-1..{c['devmax']} ({c['dev']} rows), M5 gate {c['tok']} "
          f"with a token <= M5 and {c['r7b']} of rule 7b, {n} blanks S26b ({detail}), {len(warnings)} warnings, "
          f"{verdict}")
    return 0 if not errors else 1


# ---------------------------------------------------------------------------------------------------------------------
# Negative tests (--self-test): minimal fake documents in a temporary directory, in Indonesian like the real ones.
RULE_SRC = """
const VALID_SPEC: &[LineRange] = &[
    LineRange {
        from: 355,
        until: 361,
        reason: "x",
        marker: &[],
    },
    LineRange {
        from: 411,
        until: 412,
        reason: "x",
        marker: &[],
    },
];
const MILESTONE_ITEMS: &[(u32, u32, Item)] = &[
    (355, 357, Item::Milestone(5)),
    (358, 361, Item::Milestone(6)),
    (411, 411, Item::Milestone(5)),
    (412, 412, Item::Milestone(6)),
];
"""
# The same tables with the names of the M5 stamp commit.
RULE_SRC_STAMP = RULE_SRC
for new, old in zip(*RULE_NAMES):
    RULE_SRC_STAMP = re.sub(rf"\b{new}\b", old, RULE_SRC_STAMP)
FAKE = {
    "docs/stubs.md": """# Stub

| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
| S-WWW-02 | a | b | c | D-4 | Permanen (SPEC.md:74) |
| S-DOC-21 | a | b | c | D-4 | pengecualian biaya bernama |
| S-META-02 | a | b | c | diam | M6 (`SPEC.md:412`) |
""",
    "docs/adr/0003-stub-m1-melewati-m4.md": """# ADR 0003

## Aturan umum M5: D-4 sebelum commit tengah (K-M5-52)

Isi.

## Registri yang bertahan melewati M4

| ID | Jangkar SPEC | Kelas guard | Bukti dan status |
| --- | --- | --- | --- |
| S-WWW-02 | - | D-4 | x |

## Pengecualian biaya bernama

| ID | Isi | Alasan biaya | Status |
| --- | --- | --- | --- |
| S-DOC-21 | Hapus User | x | Disetujui user 16 Des 2026 (U4 a, K-M5-42, M5 S17) |

## Akibat
""",
    "docs/deviations.md": "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n| DEV-1 | a | b | M1 |\n"
                          "| DEV-3 | a | b | M5 |\n",
    "docs/spec-errata.md": "| E-21 | x | y | z | w | diterima user |\n| E-22 | acceptance 4 | x | y | z | usulan |\n",
    "docs/m5/decisions.md": "| U8 | Errata | x | Putusan final user sebelum penutupan masih ditunggu |\n",
    "CLAUDE.md": "# C\n\n## Status\n\n- **M5** berjalan; registri 3 baris; DEV-1..3.\n\n## Perintah\n",
    "CHANGELOG.md": "# Changelog\n\n## Unreleased\n\n### M5 (selesai)\n\n" + "".join(
        f"- {fr}: x\n" for fr in FR_M5) + "\n### M4\n\n- FR-DESK-1\n",
    "docs/upstream-map.md": "# Peta\n\n" + "".join(f"| `{p}` | x |\n" for p in G8_UPSTREAM),
    "docs/deps.md": "# Dependency\n\n" + "".join(f"| {d} | x |\n" for d in G8_DEPS),
    "THIRD_PARTY_NOTICES.md": "# Notice\n\n" + "".join(f"## {n} 1.0\n\nteks\n\n" for n in NOTICES),
    "docs/bench.md": "# Bench\n\n## 11. M5\n\n"
                     "- **Putusan M5 throughput**: {{diisi S26b:bench: T1}} (`target/bench/s26-20261220T000000Z/`)\n"
                     "- **Putusan M5 p99 getdoc**: lulus (`target/bench/s26-20261220T000000Z/`)\n"
                     "- **Putusan M5 memori**: lulus (`target/bench/s26-20261220T000000Z/`)\n",
    "docs/bench/s26-20261220T000000Z.tsv": "titik\tc\n",
    "scenarios/desk/customize_form.yaml": "name: x\n",
    "scripts/ci.sh": '[ "${stages[*]}" = full ] && stages=(oracle rust e2e-oracle audit difftest e2e-karat backup-rt '
                     'rust-db)\n',
    STUB_REGISTRY: RULE_SRC,
    "scripts/ci-acceptance-map.tsv": "# map\n1\tspec\ta.spec.ts\tx\n2\tspec\tb.spec.ts\tx\n3\tlog\ttest\tx\n"
                                     "3\tspec\tc.spec.ts\tx\n4\tspec\td.spec.ts\tx\n5\tlog\tacceptance5\tx\n",
}
REPORT_T = """# M5

Status dokumen: {mode}

## 1. Ringkasan dan rekomendasi

### Rekomendasi

Lanjut.

## 2. Acceptance M5 dan DoD

Skenario `desk/customize_form`.

### Status acceptance M5

| # | Status | Bukti |
| --- | --- | --- |
| 1 | {a1} | x |
| 2 | {a2} | x |
| 3 | {a3} | x |
| 4 | {a4} | x |
| 5 | {a5} | x |

## 3. Kecepatan aktual

{{{{diisi S26b:stempel: jam aktif}}}}

## 4. Biaya
## 5. Performa (NFR-2)
## 6. Deviasi, errata, dan stub

Angka registri: {numbers}.
Gerbang registri M5: {gate_line}.

## 7. Mutu
## 8. Waktu CI

Anggaran {budget} per run (K-M5-60).

## 9. Beda dari SPEC
## 10. Risiko dan batas yang diketahui
## 11. Keputusan user yang menunggu
## 12. Tindakan manual user
## 13. Stempel penutupan

{sec13}
{extra}
"""
U8L = "lulus menurut tafsir U8 b–d, menunggu user (3 run)"
# `mode` is the value of the document line `Status dokumen` (Indonesian); the option --mode of a case is `cli`.
GOOD = dict(mode="draf", a1="lulus (3 run)", a2=U8L, a3=U8L, a4="lulus dengan E-22 (tag di sidebar)", a5=U8L,
            numbers="3 baris stub (D-4 2, diam 1, D-4+diam 0); 1 pengecualian biaya bernama (S-DOC-21); 2 baris DEV "
                    "(DEV-1..DEV-3; DEV-2 tidak dipakai)",
            gate_line="0 baris bertoken <= M5, 0 baris aturan 7b", budget="55 menit", extra="",
            sec13="- HEAD kode akhir (`rev_ci`): `abc1234`\n- Tiga run: {{diisi S26b:stempel: tiga stempel}}\n"
                  "- `git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`")
ST = ("20261220T010000Z", "20261220T020000Z", "20261220T030000Z")
SEC13_FINAL = ("- HEAD kode akhir (`rev_ci`): `abc1234`\n- Tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` "
               "berturut-turut:\n  `%s` LULUS, `%s` LULUS,\n  `%s` LULUS\n- Bench `s26-20261220T000000Z`\n"
               "- `git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`" % ST)
STAGES = "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"


ACC_ROWS = {1: ["ok oracle 3 tests", "ok karat 3 tests"], 2: ["ok oracle 3 tests", "ok karat 3 tests"],
            3: ["ok oracle 3 tests, 2 skipped", "ok I0 takeover 9.5 s", "ok karat 3 tests"],
            4: ["ok oracle 3 tests", "ok karat 3 tests"], 5: ["ok 274 s, both directions"]}
REV = "abc1234def"  # replaced by the hash of the code commit of the temporary git repo in the final cases (G4A-4)


def hist_run(st, rev=REV, gate="M5 " + STAGES, total="ok\t3100s", acc=None, extra_rows=(),
             guard=("ok full: end 23:10",)):
    rows = [("gate", gate + "\t-")]
    rows += [("guard:midnight", g + "\t-") for g in guard]
    rows += [("rust:check-m5-docs", "pre-stamp, registry 3 rows, PASSED\t-")]
    for n in range(1, 6):
        for v in (acc or {}).get(n, ACC_ROWS[n]):
            rows.append((f"acceptance:{n}", v + "\t-"))
    rows += list(extra_rows)
    rows.append(("total", total))
    return "".join(f"{st}\t{rev}\t{k}\t{v}\n" for k, v in rows)


GOOD_HIST = "".join(hist_run(s) for s in ST)
# The same run in the words of the rows before the scripts became English (history-words.tsv).
OLD_ACC = {3: ["ok oracle 3 test, 2 dilewati", "ok I0 pengalihan 9,5 dtk", "ok karat 3 test"],
           5: ["ok 274 dtk, dua arah"]}


def old_run(st, total="ok\t3100s", guard="ok full: selesai 23:10", docs="pra-stempel, registri 3 baris, LULUS"):
    return (hist_run(st, total=total, guard=(guard,), acc=OLD_ACC).replace("\tgate\t", "\tgerbang\t")
            .replace("\tguard:midnight\t", "\tpenjaga:tengah-malam\t")
            .replace("pre-stamp, registry 3 rows, PASSED", docs))


def self_test(script):
    cases = []

    def case(name, want_rc, cli="auto", files=None, hist=GOOD_HIST, report=True, **kw):
        cases.append((name, want_rc, cli, files or {}, hist, report, kw))

    final_bench = FAKE["docs/bench.md"].replace("{{diisi S26b:bench: T1}}", "lulus")
    final_files = {"docs/bench.md": final_bench}
    fin = dict(mode="final", sec13=SEC13_FINAL)
    tok_stubs = FAKE["docs/stubs.md"] + "| S-DOC-10 | a | b | c | D-4 | M5 (FR-DESK-7, `SPEC.md:355`) |\n"
    r7b_stubs = FAKE["docs/stubs.md"] + "| S-DOC-12 | a | b | c | D-4 | M6 (controller `SPEC.md:411-412`) |\n"
    # skeleton: since S26b (M5-D23 a) a missing report always FAILS, whatever the mode.
    case("skeleton (no report) rejected since S26b", 1, report=False)
    case("skeleton rejected with --mode skeleton", 1, cli="skeleton", report=False)
    case("skeleton rejected with --final", 1, cli="final", report=False)
    case("skeleton rejected with --mode draft", 1, cli="draft", report=False)
    # Checks that were tested in mode skeleton before are now tested in mode draft (the report exists).
    case("draft: M5 token and rule 7b are only warnings", 0,
         files={"docs/stubs.md": tok_stubs + "| S-DOC-12 | a | b | c | D-4 | M6 (`SPEC.md:411-412`) |\n"})
    case("draft: missing CHANGELOG/E-22/deps/notice are only warnings", 0, files={
        "CHANGELOG.md": "# Changelog\n", "docs/spec-errata.md": "| E-21 | x |\n", "docs/deps.md": "# D\n",
        "THIRD_PARTY_NOTICES.md": "# N\n\npython-dateutil dan sqlparse masih menunggu S23.\n"})
    case("draft: upstream-map without G8 paths", 1, files={
        "docs/upstream-map.md": "# Peta\n\n| `frappe/share.py` | x |\n"})
    case("draft: ADR without the section K-M5-52", 1, files={
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "commit tengah (K-M5-52)", "commit tengah")})
    case("draft: S-DOC-21 not approved yet", 1, files={
        "docs/adr/0003-stub-m1-melewati-m4.md": FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
            "Disetujui user 16 Des 2026", "Usulan U4 a, menunggu Gate 2")})
    case("draft: CLAUDE.md without the item M5", 1, files={"CLAUDE.md": FAKE["CLAUDE.md"].replace("- **M5**", "- M5")})
    case("draft: rule 7b tables unreadable", 1, files={STUB_REGISTRY: "// empty\n"})
    case("draft: rule 7b tables with the names of the M5 stamp commit", 0, files={STUB_REGISTRY: RULE_SRC_STAMP})
    case("draft: blank without a category", 1, files={"CHANGELOG.md": FAKE["CHANGELOG.md"] + "{{diisi S26b nanti}}\n"})
    # draft
    case("valid draft", 0)
    case("draft with --mode skeleton rejected", 1, cli="skeleton")
    case("draft with --mode final rejected (blanks)", 1, cli="final")
    case("invalid document status", 1, mode="selesai")
    case("required section missing", 1, drop="## 4. Biaya")
    case("acceptance 2 passed without the U8 interpretation while U8 is pending", 1, a2="lulus (3 run)")
    case("acceptance 5 may be failed", 0, a5="gagal: backup-rt GAGAL di run 2")
    case("acceptance 3 with another status", 1, a3="belum")
    case("acceptance 4 passed without E-22", 1, a4="lulus (3 run)")
    case("acceptance 5 status is neither passed nor failed", 1, a5="x")
    case("U8 decided: the phrase waiting for the user is rejected", 1,
         files={"docs/m5/decisions.md": "| U8 | Errata | x | Diputuskan user 22 Des 2026 |\n"})
    case("U8 decided: plain passed is valid", 0, a2="lulus (3 run)", a3="lulus (3 run)", a5="lulus (3 run)",
         files={"docs/m5/decisions.md": "| U8 | Errata | x | Diputuskan user 22 Des 2026 |\n"})
    case("wrong registry numbers in draft are only a warning", 0,
         numbers=GOOD["numbers"].replace("3 baris", "4 baris"))
    case("wrong registry gate in draft is only a warning", 0, gate_line="1 baris bertoken <= M5, 0 baris aturan 7b")
    case("no line Gerbang registri M5", 1, gate_line="x")
    case("fictitious scenario", 1, extra="Lihat `desk/does_not_exist`.")
    case("unknown blank category", 1, extra="{{diisi S26b:lain: x}}")
    # pre-stamp
    case("valid pre-stamp", 0, files=final_files, mode="pra-stempel")
    case("pre-stamp: bench blank left", 1, mode="pra-stempel")
    case("pre-stamp: M5 token left", 1, files=dict(final_files, **{"docs/stubs.md": tok_stubs}),
         mode="pra-stempel", numbers=GOOD["numbers"].replace("3 baris stub (D-4 2", "4 baris stub (D-4 3"),
         gate_line="1 baris bertoken <= M5, 0 baris aturan 7b")
    case("pre-stamp: 7b reference SPEC.md:411-412 (M5) left", 1,
         files=dict(final_files, **{"docs/stubs.md": r7b_stubs}), mode="pra-stempel",
         numbers=GOOD["numbers"].replace("3 baris stub (D-4 2", "4 baris stub (D-4 3"),
         gate_line="0 baris bertoken <= M5, 1 baris aturan 7b")
    case("pre-stamp: wrong registry numbers", 1, files=final_files, mode="pra-stempel",
         numbers=GOOD["numbers"].replace("3 baris", "4 baris"))
    case("pre-stamp: CHANGELOG without FR-CLI-1", 1, mode="pra-stempel", files=dict(final_files, **{
        "CHANGELOG.md": FAKE["CHANGELOG.md"].replace("- FR-CLI-1: x\n", "")}))
    case("pre-stamp: FR-CLI-1 only in the M4 section", 1, mode="pra-stempel", files=dict(final_files, **{
        "CHANGELOG.md": FAKE["CHANGELOG.md"].replace("- FR-CLI-1: x\n", "") + "- FR-CLI-1 lama\n"}))
    case("pre-stamp: E-22 missing", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/spec-errata.md": "| E-21 | x |\n"}))
    case("pre-stamp: deps without pytz", 1, mode="pra-stempel", files=dict(final_files, **{
        "docs/deps.md": FAKE["docs/deps.md"].replace("| pytz | x |\n", "")}))
    case("pre-stamp: notice still waits for S23", 1, mode="pra-stempel", files=dict(final_files, **{
        "THIRD_PARTY_NOTICES.md": FAKE["THIRD_PARTY_NOTICES.md"] + "dateutil masih menunggu S23.\n"}))
    case("pre-stamp: CLAUDE.md without DEV-1..3", 1, mode="pra-stempel", files=dict(final_files, **{
        "CLAUDE.md": FAKE["CLAUDE.md"].replace("DEV-1..3", "DEV-1..2")}))
    case("pre-stamp: section 8 still has 45 minutes", 1, files=final_files, mode="pra-stempel", budget="45 menit")
    case("pre-stamp: bench without a stamp summary", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/bench/s26-20261220T000000Z.tsv": None}))
    # final
    case("valid final", 0, files=final_files, **fin)
    case("valid final with --mode draft stays final", 0, cli="draft", files=final_files, **fin)
    case("final: stamp blank left", 1, files=final_files, **dict(fin, sec13=GOOD["sec13"]))
    case("final: only two stamps", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace(
        "`%s` LULUS,\n" % ST[1], "")))
    case("final: without git diff --name-only", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace(
        "git diff --name-only", "git diff")))
    case("final: stamp missing from the history", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(ST[1]), **fin)
    case("final: M4 run", 1, files=final_files, hist=hist_run(ST[0], gate="M4 " + STAGES) + hist_run(ST[1])
         + hist_run(ST[2]), **fin)
    case("final: a run without backup-rt is not full", 1, files=final_files,
         hist=hist_run(ST[0], gate="M5 oracle rust e2e-oracle audit difftest e2e-karat rust-db")
         + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: run over 3300 seconds", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="ok\t3301s") + hist_run(ST[2]), **fin)
    case("final: exactly 3300 seconds passes", 0, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="ok\t3300s") + hist_run(ST[2]), **fin)
    case("final: FAILED run", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], total="FAILED\t2000s") + hist_run(ST[2]), **fin)
    case("final: DB tests skipped", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], extra_rows=[("rust:db-tests", "skipped (Karat Redis is not running)\t-")]) + hist_run(ST[2]), **fin)
    case("final: acceptance 3 FAILED", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], acc={3: ACC_ROWS[3][:2] + ["FAILED I1"]}) + hist_run(ST[2]), **fin)
    case("final: acceptance 5 missing", 1, files=final_files, hist=hist_run(ST[0]) + "".join(
        l + "\n" for l in hist_run(ST[1]).splitlines() if "acceptance:5" not in l) + hist_run(ST[2]), **fin)
    case("final: check-m5-docs is skeleton in a run", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1]).replace("pre-stamp, registry", "skeleton, registry") + hist_run(ST[2]), **fin)
    case("final: different rev", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], rev="fff0000aaa") + hist_run(ST[2]), **fin)
    case("final: rev is not rev_ci", 1, files=final_files, **dict(fin, sec13=SEC13_FINAL.replace("abc1234", "1234abc")))
    case("final: another full M5 run in between", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        "20261220T013000Z", total="FAILED\t900s") + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: a rust-only run in between does not break the sequence", 0, files=final_files, hist=hist_run(ST[0])
         + hist_run("20261220T013000Z", gate="M5 rust audit") + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    # G4A-5 (K-M5-78): acceptance evidence per target and the test log row
    for n, rows, why in ((2, ["ok oracle x"], "has no karat row"), (4, ["ok karat x"], "has no oracle row"),
                         (1, ["ok oracle x", "ok karat x (report)"], "has only a karat row of the report mode"),
                         (3, ["ok oracle x", "ok karat x"], "has no test log row"),
                         (5, ["ok karat x"], "has only a spec row")):
        case(f"final: acceptance {n} {why} (G4A-5)", 1, files=final_files,
             hist=hist_run(ST[0]) + hist_run(ST[1], acc={n: rows}) + hist_run(ST[2]), **fin)
    case("final: acceptance:karat FAILED, no JSON report (G4A-5)", 1, files=final_files, hist=hist_run(ST[0])
         + hist_run(ST[1], extra_rows=[("acceptance:karat", "FAILED Playwright JSON report missing or empty\t-")])
         + hist_run(ST[2]), **fin)
    case("final: no acceptance map", 1, files=dict(final_files, **{"scripts/ci-acceptance-map.tsv": None}),
         **fin)
    # K-M5-74 (requested by G4-fix-h): midnight guard
    case("final: midnight guard override", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], guard=("ok full: x", "override oracle-vs-karat (KARAT_CI_MIDNIGHT_GUARD=off; invalid run)"))
         + hist_run(ST[2]), **fin)
    case("final: no midnight guard row", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], guard=()) + hist_run(ST[2]), **fin)
    # S26b (K-M5-82 c, requested by G4-fix-h): invalid run, must be rerun, and the time limit of a background stage
    over_guard = ("override full (KARAT_CI_MIDNIGHT_GUARD=off; run not valid for the gate)",)
    case("final: guard override although total ok", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], guard=over_guard) + hist_run(ST[2]), **fin)
    cache_row = [("cleaner:oracle-cache", "override DIFFTEST_ORACLE_CACHE_CLEAR=0 (oracle worker cache cleaner "
                  "K-M5-74 skipped; run not valid for the gate)\t-")]
    case("final: cleaner:oracle-cache override although total ok", 1, files=final_files,
         hist=hist_run(ST[0]) + hist_run(ST[1], extra_rows=cache_row) + hist_run(ST[2]), **fin)
    case("final: total invalid is stamped", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], extra_rows=cache_row, total="invalid\t2900s") + hist_run(ST[2]), **fin)
    case("final: total must be rerun is stamped", 1, files=final_files, hist=hist_run(ST[0]) + hist_run(
        ST[1], guard=("must be rerun full: x",), total="must be rerun\t0s") + hist_run(ST[2]), **fin)
    case("final: FAILED time-limit of a background stage although total ok", 1, files=final_files, hist=hist_run(ST[0])
         + hist_run(ST[1], extra_rows=[("background:backup-rt", "FAILED time-limit 712s (p95 x2)\t712s")])
         + hist_run(ST[2]), **fin)
    case("final: a must be rerun run in between does not break the sequence", 0, files=final_files,
         hist=hist_run(ST[0]) + hist_run("20261220T013000Z", guard=("must be rerun full: 23:30",),
                                         total="must be rerun\t0s", acc={n: [] for n in range(1, 6)})
         + hist_run(ST[1]) + hist_run(ST[2]), **fin)
    case("final: an invalid run in between does not break the sequence", 0, files=final_files, hist=hist_run(ST[0])
         + hist_run("20261220T013000Z", guard=over_guard, total="invalid\t2800s") + hist_run(ST[1])
         + hist_run(ST[2]), **fin)
    # Rows of the runs before the scripts became English (history-words.tsv)
    case("final: valid with the old words in the history", 0, files=final_files, hist="".join(map(old_run, ST)), **fin)
    case("final: old words: skeleton in a run", 1, files=final_files, hist=old_run(ST[0]) + old_run(
        ST[1], docs="kerangka, registri 3 baris, LULUS") + old_run(ST[2]), **fin)
    case("final: old words: a FAILED run in between", 1, files=final_files, hist=old_run(ST[0]) + old_run(
        "20261220T013000Z", total="GAGAL\t900s") + old_run(ST[1]) + old_run(ST[2]), **fin)
    case("final: old words: a must be rerun run in between does not break the sequence", 0, files=final_files,
         hist=old_run(ST[0]) + old_run("20261220T013000Z", guard="harus diulang full: 23.30",
                                       total="harus diulang\t0s") + old_run(ST[1]) + old_run(ST[2]), **fin)
    case("final: a run without a total row in between breaks the sequence", 1, files=final_files,
         hist=hist_run(ST[0]) + "".join(
             l + "\n" for l in hist_run("20261220T013000Z").splitlines() if "\ttotal\t" not in l) + hist_run(ST[1])
         + hist_run(ST[2]), **fin)
    # G4A-4 (K-M5-78, M5-D23 c): a real git diff --name-only between rev_ci and HEAD
    lst = "`git diff --name-only <rev_ci>..HEAD`: `docs/m5/report.md`"
    case("final: code commit after rev_ci (G4A-4)", 1, files=final_files,
         after={"scripts/ci.sh": FAKE["scripts/ci.sh"] + "# change\n"},
         **dict(fin, sec13=SEC13_FINAL.replace(lst, lst + ", `scripts/ci.sh`")))
    case("final: the list of section 13 differs from git (G4A-4)", 1, files=final_files,
         after={"CHANGELOG.md": FAKE["CHANGELOG.md"] + "\n"}, **fin)
    case("final: CLAUDE.md, CHANGELOG.md and docs/ after rev_ci are valid (G4A-4)", 0, files=final_files,
         after={"CLAUDE.md": FAKE["CLAUDE.md"] + "\n", "CHANGELOG.md": FAKE["CHANGELOG.md"] + "\n",
                "docs/m5/notes.md": "x\n"},
         **dict(fin, sec13=SEC13_FINAL.replace(lst, lst + ", `CLAUDE.md`, `CHANGELOG.md`, `docs/m5/notes.md`")))
    case("final: section 13 without a list of paths (G4A-4)", 1, files=final_files,
         **dict(fin, sec13=SEC13_FINAL.replace(lst, "`git diff --name-only <rev_ci>..HEAD`: lihat di bawah")))
    case("final: rev_ci is not an ancestor of HEAD (G4A-4)", 1, files=final_files, side=True, **fin)
    # G4A-3 (K-M5-78): ADR rows marked "baris dihapus" are not counted
    adr_removed = FAKE["docs/adr/0003-stub-m1-melewati-m4.md"].replace(
        "(U4 a, K-M5-42, M5 S17) |\n", "(U4 a, K-M5-42, M5 S17) |\n| S-WWW-09 | Regex | x | Disetujui Gate 2. *Status "
        "M5 gel. 4: baris dihapus S23* |\n")
    case("pre-stamp: an ADR row marked 'baris dihapus' is not counted (G4A-3)", 0, mode="pra-stempel",
         files=dict(final_files, **{"docs/adr/0003-stub-m1-melewati-m4.md": adr_removed}))
    case("pre-stamp: the report counts the removed ADR row (G4A-3)", 1, mode="pra-stempel",
         files=dict(final_files, **{"docs/adr/0003-stub-m1-melewati-m4.md": adr_removed}),
         numbers=GOOD["numbers"].replace("1 pengecualian", "2 pengecualian"))

    # K-M6-4: after the M5 stamp, M6 commits change code, registry and documents legitimately.
    m6 = {"scripts/ci.sh": "# M6 topology\n", "crates/x/src/lib.rs": "// M6\n", "docs/m6/plan.md": "# M6\n",
          "docs/stubs.md": FAKE["docs/stubs.md"].replace("| S-META-02 | a | b | c | diam | M6 (`SPEC.md:412`) |\n", ""),
          "docs/deviations.md": FAKE["docs/deviations.md"] + "| DEV-60 | a | b | M6 |\n",
          "docs/m5/decisions.md": "| U8 | Errata | x | Diputuskan user 22 Des 2026 |\n",
          "docs/adr/0003-stub-m1-melewati-m4.md": "# ADR 0003\n", STUB_REGISTRY: "// M6 tables\n",
          "CLAUDE.md": "# C\n\n## Status\n\n- **M6** berjalan.\n", "CHANGELOG.md": "# Changelog\n\n### M6\n",
          "scripts/ci-acceptance-map.tsv": "# M6 map\n"}
    case("stamp: M6 commits after the stamp still pass (K-M6-4)", 0, files=final_files, later=m6, **fin)
    case("stamp: an M6 run after the three M5 runs still passes (K-M6-4)", 0, files=final_files, later=m6,
         hist=GOOD_HIST + hist_run("20261223T010000Z", rev="fff0000aaa", gate="M6 " + STAGES, total="FAILED\t900s"),
         **fin)
    case("stamp: code between rev_ci and the stamp is still rejected (K-M6-4)", 1, files=final_files, later=m6,
         after={"crates/x/src/lib.rs": "// M5\n"}, **fin)
    case("stamp: the M5 report removed after the stamp is rejected (K-M6-4)", 1, files=final_files,
         later={REPORT: None}, **fin)
    case("stamp: G8 paths missing from the M6 upstream-map are still rejected (K-M6-4)", 1, files=final_files,
         later={"docs/upstream-map.md": "# Peta\n"}, **fin)
    case("stamp: an unreadable stamp commit is rejected (K-M6-4)", 1, files=final_files, stamp="0" * 40, **fin)
    case("stamp: a stamp that is not an ancestor of HEAD is rejected (K-M6-4)", 1, files=final_files, orphan=True,
         **fin)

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

    fails = 0
    genv = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_AUTHOR_NAME="karat",
                GIT_AUTHOR_EMAIL="karat@example.invalid", GIT_COMMITTER_NAME="karat",
                GIT_COMMITTER_EMAIL="karat@example.invalid")

    def git(tmp, *args):
        out = subprocess.run(["git", "-C", tmp, "-c", "commit.gpgsign=false", "-c", "core.hooksPath=" + os.devnull,
                              *args], capture_output=True, text=True, env=genv, check=True)
        return out.stdout.strip()

    def commit_all(tmp, msg):
        git(tmp, "add", "-A")
        git(tmp, "commit", "-q", "--allow-empty", "-m", msg)
        return git(tmp, "rev-parse", "HEAD")

    for name, want_rc, cli, files, hist, with_report, kw in cases:
        stamp = "none"
        with tempfile.TemporaryDirectory() as tmp:
            merged = dict(FAKE)
            merged.update(files)
            write_tree(tmp, merged)
            if with_report:
                params = dict(GOOD)
                params.update({k: v for k, v in kw.items() if k in GOOD})
                rep = REPORT_T.format(**params)
                if params["mode"] == "final":
                    rep = rep.replace("{{diisi S26b:stempel: jam aktif}}", "30 jam")
                    # G4A-4: temporary git repo; code commit = rev_ci, the report (and `after`) = the stamp commit.
                    git(tmp, "init", "-q")
                    rev = commit_all(tmp, "code")
                    if kw.get("side"):
                        git(tmp, "checkout", "-q", "-b", "side")
                        write_tree(tmp, {"docs/side.md": "x\n"})
                        rev = commit_all(tmp, "side")
                        git(tmp, "checkout", "-q", "-")
                    rep = rep.replace("`abc1234`", f"`{rev[:10]}`")
                    hist = hist.replace(REV, rev)
                if "drop" in kw:
                    rep = rep.replace(kw["drop"] + "\n", "")
                write_tree(tmp, {REPORT: rep})
                if params["mode"] == "final":
                    write_tree(tmp, kw.get("after", {}))
                    base = git(tmp, "rev-parse", "HEAD")
                    stamp = kw.get("stamp") or commit_all(tmp, "stamp")
                    if "later" in kw:
                        write_tree(tmp, kw["later"])
                        commit_all(tmp, "M6")
                    if kw.get("orphan"):
                        git(tmp, "reset", "-q", "--soft", base)
                        commit_all(tmp, "another branch")
            hp = os.path.join(tmp, "history.tsv")
            write_tree(tmp, {"history.tsv": hist})
            argv = ["bash", script, "--root", tmp, "--history", hp, "--stamp-rev", stamp]
            argv += ["--mode", cli] if cli != "auto" else []
            p = subprocess.run(argv, capture_output=True, text=True, env=dict(os.environ, CHECK_M5_DOCS_SELF_TEST="1"))
            if os.environ.get("CHECK_M5_DOCS_VERBOSE") == "1":
                print(f"--- {name}: rc {p.returncode}\n{p.stderr}{p.stdout}", file=sys.stderr)
            if p.returncode != want_rc:
                fails += 1
                print(f"FAILED: {name}: rc {p.returncode}, want {want_rc}\n{p.stderr}{p.stdout}", file=sys.stderr)
    env = {k: v for k, v in os.environ.items() if k != "CHECK_M5_DOCS_SELF_TEST"}
    total = len(cases) + 2
    for opt, val in (("--history", "h.tsv"), ("--stamp-rev", "none")):
        with tempfile.TemporaryDirectory() as tmp:
            p = subprocess.run(["bash", script, "--root", tmp, opt, val], capture_output=True, text=True, env=env)
        if p.returncode != 2 or "only for --self-test" not in p.stderr:
            fails += 1
            print(f"FAILED: {opt} outside --self-test: rc {p.returncode}, want 2\n{p.stderr}{p.stdout}",
                  file=sys.stderr)
    print(f"check-m5-docs --self-test: {total - fails} passed, {fails} failed")
    return 1 if fails else 0


def main(argv):
    if argv and argv[0] == "--self-test":
        return self_test(argv[1])
    root, mode, hist, words, stamp = None, "auto", None, None, M5_STAMP_REV
    i = 0
    while i < len(argv):
        if argv[i] == "--root":
            root = argv[i + 1]
            i += 2
        elif argv[i] == "--history":
            hist = argv[i + 1]
            i += 2
        elif argv[i] == "--words":
            words = argv[i + 1]
            i += 2
        elif argv[i] == "--stamp-rev":
            stamp = None if argv[i + 1] == "none" else argv[i + 1]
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
    return run(root, mode, hist, words, stamp)


sys.exit(main(sys.argv[1:]))
