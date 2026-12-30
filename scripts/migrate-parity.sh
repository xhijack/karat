#!/usr/bin/env bash
# Parity of `bench migrate` (ephemeral oracle) and `karat migrate` on the same snapshot DB (docs/m6/migrate.md 7.6,
# NFR-7, FR-CLI-3, stage S10).
#
#   scripts/migrate-parity.sh [case...]       default: all cases, in the order below
#   scripts/migrate-parity.sh --ci            all cases for the `migrate-oe` step of scripts/ci.sh (`nightly`)
#   scripts/migrate-parity.sh --self-test     test of this script without an oracle, DB, or OE slot
#
# --ci  OE-1 (SANDBOX_STAGE=ci1, ports 20080/20081), DBs karat_citest_m6mig (Karat) and karat_citest_m6migo (Frappe);
#       PARITY_* is not read. Results in M6_LOG_DIR.
#
# Every case: both DBs are restored from the pristine DB (`karat-difftest reset-db`), the app `karat_fixtures` gets the
# same change on both sides (the copy in the OE container and the `KARAT_APPS` copy), then both commands are run.
#
#   noop                  no changes: 0 DDL on both sides
#   field                 KT Simple + field `m6_note` (Data, default, search_index): ADD COLUMN and ADD INDEX
#   field_remove          KT Simple without `secret_note`: 0 DDL, the column stays, the DocField row is gone
#   orphan                the DocType directory of KT UUID is deleted: the DocType row is gone, its table stays
#   workspace             a standard public page without its app file (the app drops it in the next version, K-M6-26):
#                         the page and its children are gone, with Deleted Document and Comment
#   index_type            `amended_from` of KT Submittable: Link becomes Data `length` 200 without search_index: MODIFY
#                         and DROP INDEX
#   patch_python_pending  one new line in patches.txt: Frappe runs it, Karat refuses before it writes anything
#                         (S-CLI-02)
#
# Compared: exit code, normalised output, DDL text (`logs/database.log` against the log of `karat_db::ddl`), schema
# (`karat-difftest schema`), normalised DB content (`karat-difftest dbdiff`), the list of tables that changed from
# pristine, the content of `touched_tables.json`, and the `site_config.json` keys changed by migrate. The Karat log must
# not contain ERROR, or WARN outside ALLOWED_LOG (K-M6-45 c). Every case also has its own conditions (e.g. the number of
# DDL statements), and the list of tables changed in Frappe must not be empty, so that two sides that are wrong in the
# same way do not pass. A failing query or command fails its case. No case adds a Patch Log row on both sides: for
# `noop` to `index_type` this script only checks that the row does not exist, while its order and content are tested by
# `m6s10_migrate_db.rs`.
#
# Needs one `oe` slot (scripts/res-lock.sh; lock directory shared by all worktrees) and `var/` (scripts/karat-env.sh).
# The binaries are used as they are; first build `cargo build -p karat-cli -p karat-difftest`.
#
# Env:
#   PARITY_STAGE          stage (default s10): OE ports 207NN/208NN and DBs `karat_m6sNN`, `karat_m6sNN_oe`
#   PARITY_DB             Karat DB (default karat_m6sNN; ^karat_m6[sgrv][0-9]{2}$ or ^karat_citest_m6[a-z0-9]+$)
#   PARITY_OE_DB, SANDBOX_HTTP_PORT, SANDBOX_REDIS_PORT   required for stages other than sNN
#   PARITY_SITES          Karat sites (default var/sites-<PARITY_DB>; created by scripts/karat-env.sh if missing).
#                         May only contain the site karat.localhost with DB PARITY_DB
#   PARITY_OUT            results, an empty or new directory (default target/migrate-parity/<time>)
#   KARAT_BIN, KARAT_DIFFTEST_BIN   binaries (default ${CARGO_TARGET_DIR:-target}/debug/)
# Exit 0 all cases passed, 1 something differs, 2 wrong usage or prerequisite, 3 OE slot not acquired.
set -euo pipefail
cd "$(dirname "$0")/.."

CASES=(noop field field_remove orphan workspace index_type patch_python_pending)
OSITE=oracle.localhost
KSITE=karat.localhost

die() {
  echo "migrate-parity: $*" >&2
  exit 2
}

check_db() {
  [[ "$1" =~ ^karat_m6[sgrv][0-9]{2}$ ]] || [[ "$1" =~ ^karat_citest_m6[a-z0-9]+$ ]]
}

known_case() {
  local c
  for c in "${CASES[@]}"; do [ "$c" != "$1" ] || return 0; done
  return 1
}

# check_sites DIR DB: `karat migrate` writes to the DB in site_config.json (or `FRAPPE_DB_NAME`), not to PARITY_DB, and
# scripts/karat-env.sh rewrites the common config of DIR. So DIR must be new, or contain only the site of this test.
# `var/sites` (karat_dev) and `var/sites-uji` (the user's instance) are refused even if they do not exist yet.
check_sites() {
  if [ -n "${FRAPPE_DB_NAME:-}" ]; then
    echo "FRAPPE_DB_NAME overrides db_name of the site: unset it first" >&2
    return 1
  fi
  case "$(realpath -m -- "$1")" in
    */var/sites | */var/sites-uji)
      echo "PARITY_SITES is not a test directory: $1" >&2
      return 1
      ;;
  esac
  [ -n "$(ls -A -- "$1" 2>/dev/null)" ] || return 0
  python3 -I - "$1" "$KSITE" "$2" <<'PY'
import json
import sys
from pathlib import Path

root, site, db = sys.argv[1:]
found = {p.parent.name: json.loads(p.read_text()).get("db_name") for p in Path(root).glob("*/site_config.json")}
if found != {site: db}:
    sys.exit(f"PARITY_SITES {root} does not belong to this test: it contains {found}, expected {{{site!r}: {db!r}}}")
PY
}

oe() { scripts/oracle-sandbox.sh "$@"; }
# The OE name in the state of this stage, from this working tree (scripts/oracle-sandbox.sh:setup_env).
oe_name() { sed -n 's/^name=//p' "${SANDBOX_WORK:-target/oe/${stage,,}}/state" 2>/dev/null | head -n 1; }
# `down --drop` stops the OE of this stage whoever owns it and deletes its DB, so it is only for an OE whose state was
# written by start_oe: a `serve` that is refused because another OE is still up writes no state.
stop_own_oe() {
  local now
  now="$(oe_name)"
  if [ -n "$now" ] && [ "$now" != "$oe_before" ]; then oe down --drop || true; fi
}
# start_oe FILE: `serve`, with its env to FILE.
start_oe() {
  oe_before="$(oe_name)"
  trap stop_own_oe EXIT
  oe serve >"$1"
}

# The part that touches no server at all: app changes, normalisation, and file comparison.
PARITY_PY=$(cat <<'PY'
import json
import re
import sys
from pathlib import Path

FLOW = re.compile(r"^(flow server not running: .*|Run `bench flow-server setup` to finish setting it up\.)$")
PROGRESS = re.compile(r"^.*: \[=* *\] \d+%$")
# `migrate.py:DBQueryProgressMonitor`: every 10 s, if the migrate connection has been in the same state for >= 5 s,
# without a line end. It appears depending on the speed of the machine; Karat does not have it (docs/m6/migrate.md, M7).
# Only the form for an idle connection; a slow query still shows up as a difference.
MONITOR = re.compile(r"\rCommand: Sleep \| Time: \d+s \| State: N/A")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
LOG_HEAD = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d,\d{3} [A-Z]+ ")
# Flow is not a goal of Karat (SPEC.md:73): `flow_server_secret` is written by `frappe/flow` in every first migrate.
IGNORED_CONFIG = {"flow_server_secret"}
# Karat WARN lines that depend on the machine load, not on migrate (NFR-4, karat-core/src/tx.rs).
ALLOWED_LOG = {("WARN", "karat_core::tx", "slow query")}


def squeeze(text):
    return " ".join(text.split())


def log_record(line):
    """A JSON log line of Karat (stderr, K-M6-21), or None."""
    if not line.startswith("{"):
        return None
    try:
        rec = json.loads(line)
    except ValueError:
        return None
    return rec if isinstance(rec, dict) and {"timestamp", "level", "target"} <= rec.keys() else None


def output(text, site, db):
    """Output lines of migrate without progress bars, logs, Flow lines, and values that differ per side."""
    out = []
    for line in MONITOR.sub("", ANSI.sub("", text).replace("\r\n", "\n")).rstrip("\n").split("\n"):
        if "\r" in line:
            # A progress bar rewrites its own line; the `print()` after it only ends that line.
            line = "".join(part for part in line.split("\r") if not PROGRESS.match(part))
            if not line:
                continue
        if FLOW.match(line) or log_record(line):
            continue
        line = line.replace(site, "<SITE>").replace(db, "<DB>")
        out.append(re.sub(r"^(Success: Done in )[\d.e+-]+s$", r"\1<S>s", line))
    return out


def log_problems(text):
    """ERROR records, and WARN outside ALLOWED_LOG, in the Karat log."""
    for r in filter(None, map(log_record, text.splitlines())):
        key = (r["level"], r["target"], r.get("fields", {}).get("message"))
        if r["level"] in ("ERROR", "WARN") and key not in ALLOWED_LOG:
            yield squeeze(json.dumps(r, ensure_ascii=False))[:300]


def ddl_oracle(text):
    found, lines = [], None
    for line in text.splitlines() + ["9999-99-99 00:00:00,000 END "]:
        if LOG_HEAD.match(line) or line.startswith("9999"):
            if lines:
                found.append(squeeze("\n".join(lines)))
            lines = [] if line.endswith("DDL Query made to DB:") else None
        elif lines is not None:
            lines.append(line)
    return found


def ddl_karat(text):
    records = filter(None, map(log_record, text.splitlines()))
    return [squeeze(r["fields"]["sql"]) for r in records if r["target"] == "karat_db::ddl"]


def mutate(case, app):
    pkg = Path(app) / "karat_fixtures"
    doctypes = pkg / "karat_fixtures" / "doctype"

    def edit(name, change):
        path = doctypes / name / f"{name}.json"
        doc = json.loads(path.read_text())
        change(doc)
        doc["modified"] = "2026-12-20 12:00:00.000000"
        path.write_text(json.dumps(doc, indent=1, sort_keys=False) + "\n")

    def field(doc, name):
        return next(f for f in doc["fields"] if f["fieldname"] == name)

    def add_note(doc):
        doc["field_order"].append("m6_note")
        doc["fields"].append(
            {"default": "m6", "fieldname": "m6_note", "fieldtype": "Data", "label": "M6 Note", "search_index": 1}
        )

    def drop_secret(doc):
        doc["field_order"].remove("secret_note")
        doc["fields"].remove(field(doc, "secret_note"))

    def retype(doc):
        f = field(doc, "amended_from")
        del f["search_index"], f["options"]
        f.update(fieldtype="Data", length=200)

    if case in ("noop", "workspace"):
        return
    if case == "field":
        edit("kt_simple", add_note)
    elif case == "field_remove":
        edit("kt_simple", drop_secret)
    elif case == "index_type":
        edit("kt_submittable", retype)
    elif case == "orphan":
        folder = doctypes / "kt_uuid"
        for f in sorted(folder.iterdir()):
            f.unlink()
        folder.rmdir()
    elif case == "patch_python_pending":
        (pkg / "patches" / "m6_parity.py").write_text(
            '"""Test patch of scripts/migrate-parity.sh."""\n\nimport frappe\n\n\ndef execute():\n'
            '\t"""Write one default."""\n\tfrappe.db.set_default("m6_parity", "1")\n'
        )
        with (pkg / "patches.txt").open("a") as f:
            f.write("\nkarat_fixtures.patches.m6_parity\n")
    else:
        sys.exit(f"unknown case: {case}")


def compare(what, a, b):
    """Print the diff of two lists of lines; code 1 if they differ."""
    if a == b:
        print(f"  ok    {what} ({len(a)} lines)")
        return 0
    import difflib

    print(f"  DIFF  {what}:")
    for line in list(difflib.unified_diff(a, b, "frappe", "karat", lineterm="", n=2))[:60]:
        print(f"        {line}")
    return 1


def names(path):
    return sorted(json.loads(Path(path).read_text()))


def config_changes(before, after):
    """`site_config.json` keys that migrate added (+), removed (-), or changed (~), without their values."""
    a, b = (json.loads(Path(p).read_text()) for p in (before, after))
    mark = lambda k: "+" if k not in a else "-" if k not in b else "~" if a[k] != b[k] else None
    return [mark(k) + k for k in sorted((a.keys() | b.keys()) - IGNORED_CONFIG) if mark(k)]


def main(cmd, *args):
    # `newline=""`: the `\r` of a progress bar must not turn into a line end.
    read = lambda p: open(p, errors="replace", newline="").read()
    if cmd == "mutate":
        return mutate(*args)
    if cmd == "output":
        a, b, err, odb, kdb = args
        # Karat's stderr may only contain logs: other lines are compared too, after its stdout.
        rest = [line for line in read(err).splitlines() if not log_record(line)]
        karat = output(read(b), "karat.localhost", kdb) + [f"stderr: {line}" for line in rest]
        return compare("output", output(read(a), "oracle.localhost", odb), karat)
    if cmd == "logs":
        return compare("Karat ERROR and WARN records", [], [r for p in args for r in log_problems(read(p))])
    if cmd == "ddl":
        want, log, karat = args
        a, b = ddl_oracle(read(log)), ddl_karat(read(karat))
        bad = compare("DDL text", a, b)
        if want != "-" and len(a) != int(want):
            print(f"  DIFF  Frappe DDL count {len(a)}, expected {want}: {a}")
            bad = 1
        return bad
    if cmd == "touched":
        return compare("touched_tables.json", names(args[0]), names(args[1]))
    if cmd == "config":
        return compare("changed site_config.json keys", config_changes(*args[:2]), config_changes(*args[2:]))
    if cmd == "lines":
        return compare(args[0], read(args[1]).splitlines(), read(args[2]).splitlines())
    if cmd == "changed":
        a, b = (read(p).splitlines() for p in args)
        bad = compare("tables changed from pristine", a, b)
        if not a:
            # Even a migrate without changes writes Workspace Flow, Navbar Item, and Installed Application.
            print("  DIFF  the Frappe migrate changed no table")
            bad = 1
        return bad
    sys.exit(f"unknown command: {cmd}")


sys.exit(main(*sys.argv[1:]))
PY
)
py() { python3 -I -c "$PARITY_PY" "$@"; }

# app_tree CASE DIR: the changed `karat_fixtures`, used by both sides. frappe is not included: the OE has its own source
# and Karat uses the package embedded in the binary.
app_tree() {
  mkdir -p "$2"
  cp -r "$PARITY_APPS/karat_fixtures" "$2/karat_fixtures"
  py mutate "$1" "$2/karat_fixtures"
  chmod -R a+rX "$2/karat_fixtures"
}

# seed_case CASE DB: `workspace`: a standard document from the previous version of the app, whose file is not in
# `app_tree`. `orphan`: content for columns that are not DocFields, so that their values (not only their keys) are
# compared in `data` of Deleted Document.
seed_case() {
  if [ "$1" = orphan ]; then
    query "$2" "UPDATE tabDocType SET _comments = 'm6-parity-komentar', _assign = 'm6-parity-tugas' WHERE name = 'KT UUID';
      UPDATE tabDocField SET \`trigger\` = 'm6-parity-anak' WHERE parent = 'KT UUID'"
    return
  fi
  [ "$1" = workspace ] || return 0
  local at="'2026-12-20 12:00:00.000000'"
  query "$2" "INSERT INTO tabWorkspace (name, creation, modified, modified_by, owner, label, title, module, type, public,
      standard, content) VALUES ('KT Parity', $at, $at, 'Administrator', 'Administrator', 'KT Parity', 'KT Parity',
      'Karat Fixtures', 'Workspace', 1, 1, '[]');
    INSERT INTO \`tabWorkspace Shortcut\` (name, creation, modified, modified_by, owner, parent, parenttype, parentfield, idx,
      type, link_to, label) VALUES ('m6parity01', $at, $at, 'Administrator', 'Administrator', 'KT Parity', 'Workspace',
      'shortcuts', 1, 'DocType', 'KT Simple', 'KT Simple')"
}

# strict COMMAND...: its exit code in `strict_rc`, with `set -e` still in effect inside it. Call it on its own: inside
# `if`, `&&`, or `||` bash turns `set -e` off down to the functions that are called.
strict() {
  set +e
  (
    set -e
    "$@"
  )
  strict_rc=$?
  set -e
}

query() { _mariadb_root -N -B "$1" -e "$2"; }

# changed_tables DB DIR: the tables whose content differs from pristine; the raw checksums are in DIR.
changed_tables() {
  local db tables
  for db in "$PRISTINE_DB" "$1"; do
    tables="$(query "$db" "SELECT CONCAT('\`', TABLE_NAME, '\`') FROM information_schema.TABLES
      WHERE TABLE_SCHEMA = '$db' AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME")" || return 1
    [ -n "$tables" ] || return 1
    query "$db" "CHECKSUM TABLE $(paste -sd, <<<"$tables")" >"$2/checksum-$db.txt" || return 1
  done
  sums() { sed "s/^$2\\.//" "$1/checksum-$2.txt" | LC_ALL=C sort; }
  LC_ALL=C comm -3 <(sums "$2" "$PRISTINE_DB") <(sums "$2" "$1") | tr -s '\t' '\t' | sed 's/^\t//' | cut -f1 | LC_ALL=C sort -u
}

# new_patches DB: the Patch Log rows that are not in pristine, by write time.
new_patches() {
  query "$1" "SELECT patch, skipped, traceback IS NOT NULL FROM \`tabPatch Log\`
    WHERE name NOT IN (SELECT name FROM \`$PRISTINE_DB\`.\`tabPatch Log\`) ORDER BY creation, patch"
}

# --- self-test ----------------------------------------------------------------------------------------------------
self_test() {
  local d pass=0 fail=0 c out
  d="$(mktemp -d "${TMPDIR:-/tmp}/migrate-parity.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  check() {
    local what="$1"
    shift
    if "$@"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $what" >&2; fi
  }
  not() { ! "$@"; }
  quiet() { "$@" >/dev/null 2>&1; }

  for c in karat_m6s10 karat_m6g02 karat_m6r01 karat_m6v31 karat_citest_m6mig; do
    check "DB accepted $c" check_db "$c"
  done
  for c in '' karat_dev karat_uji karat_difftest karat_citest karat_pristine karat_m6s10_oe karat_m6s1 'karat_m6s10;x' \
    karat_m6s10_pristine _3e181f3821d6dfc2; do
    check "DB rejected '$c'" not check_db "$c"
  done
  for c in "${CASES[@]}"; do check "case $c known" known_case "$c"; done
  check "another case rejected" not known_case noops
  # Rejected before any docker, DB, or slot: a fake `docker` fails its first call.
  mkdir -p "$d/bin"
  printf '#!/bin/sh\necho docker-called\nexit 9\n' >"$d/bin/docker"
  chmod +x "$d/bin/docker"
  refused() {
    local want="$1" out rc=0
    shift
    out="$(env PATH="$d/bin:$PATH" ORACLE_IMAGE=fake "$@" 2>&1)" || rc=$?
    [ "$rc" = 2 ] && [[ "$out" == *"$want"* ]] && [[ "$out" != *docker-called* ]]
  }
  check "old result directory rejected" refused "PARITY_OUT is not empty" PARITY_OUT="$d" \
    scripts/migrate-parity.sh noop
  check "user DB rejected" refused "invalid PARITY_DB: 'karat_uji'" PARITY_DB=karat_uji scripts/migrate-parity.sh noop
  check "karat_dev rejected" refused "invalid PARITY_DB" PARITY_DB=karat_dev scripts/migrate-parity.sh noop
  check "unknown case rejected" refused "unknown case: 'x'" scripts/migrate-parity.sh x
  # `--ci` gets through to the check of the result directory, with its own DB and sites even if PARITY_* is set.
  check "--ci: results in M6_LOG_DIR" refused "PARITY_OUT is not empty: $d" M6_LOG_DIR="$d" PARITY_OUT="$d/other" \
    PARITY_DB=karat_uji PARITY_SITES=var/sites PARITY_STAGE=g2 scripts/migrate-parity.sh --ci
  check "--ci with a case rejected" refused "--ci does not accept cases" scripts/migrate-parity.sh --ci noop
  check "gate stage without ports rejected" refused "PARITY_OE_DB" PARITY_STAGE=g2 PARITY_DB=karat_m6g02 \
    scripts/migrate-parity.sh noop
  site_of() { mkdir -p "$1/$2" && printf '{"db_name": "%s"}' "$3" >"$1/$2/site_config.json"; }
  site_of "$d/s-dev" karat.localhost karat_dev
  site_of "$d/s-uji" uji.localhost karat_uji
  site_of "$d/s-two" karat.localhost karat_m6s10
  site_of "$d/s-two" uji.localhost karat_uji
  mkdir -p "$d/s-other" && echo '{}' >"$d/s-other/common_site_config.json"
  for c in var/sites var/sites-uji "$PWD/var/../var/sites-uji/"; do
    check "sites $c rejected" refused "is not a test directory" PARITY_SITES="$c" scripts/migrate-parity.sh noop
  done
  ln -s "$PWD/var/sites" "$d/s-link"
  check "link to var/sites rejected" refused "is not a test directory" PARITY_SITES="$d/s-link" \
    scripts/migrate-parity.sh noop
  for c in s-dev s-uji s-two s-other; do
    check "sites $c rejected" refused "does not belong to this test" PARITY_SITES="$d/$c" scripts/migrate-parity.sh noop
  done
  check "FRAPPE_DB_NAME rejected" refused "FRAPPE_DB_NAME" FRAPPE_DB_NAME=karat_dev scripts/migrate-parity.sh noop
  site_of "$d/s-ok" karat.localhost karat_m6s10
  mkdir -p "$d/s-empty"
  for c in s-ok s-empty s-new; do check "sites $c accepted" quiet check_sites "$d/$c" karat_m6s10; done
  check "another DB in sites rejected" not quiet check_sites "$d/s-ok" karat_m6s07

  # The fake `oe` records its calls; `serve` writes the state if it is given a name, then exits with the requested code.
  oe_calls() (
    local serve_rc="$1" name="$2"
    stage=s10 SANDBOX_WORK="$d/oe"
    rm -f "$d/oe-calls"
    mkdir -p "$d/oe"
    echo name=karat-m6-s10-oe-1 >"$d/oe/state"
    oe() {
      echo "$*" >>"$d/oe-calls"
      [ "$1" = serve ] || return 0
      [ -z "$name" ] || echo "name=$name" >"$d/oe/state"
      return "$serve_rc"
    }
    start_oe "$d/oe.env" || exit $?
  )
  # oe_case CODE NAME CALLS
  oe_case() {
    local rc=0
    oe_calls "$1" "$2" || rc=$?
    [ "$rc" = "$1" ] && [ "$(paste -sd, "$d/oe-calls")" = "$3" ]
  }
  check "the OE of another process is not stopped" oe_case 2 "" "serve"
  check "an OE that failed halfway is stopped" oe_case 1 karat-m6-s10-oe-2 "serve,down --drop"
  check "own OE is stopped at the end" oe_case 0 karat-m6-s10-oe-2 "serve,down --drop"
  check "missing binary rejected" refused "cannot run binary" KARAT_BIN="$d/missing" scripts/migrate-parity.sh noop

  # The app change of every case, from the test app in the repo.
  mkdir -p "$d/apps/frappe"
  cp -r oracle/apps/karat_fixtures "$d/apps/karat_fixtures"
  PARITY_APPS="$d/apps"
  changed() { (cd "$d" && diff -rq apps/karat_fixtures "$1/karat_fixtures" || true) | LC_ALL=C sort; }
  local dt=karat_fixtures/karat_fixtures/karat_fixtures/doctype
  for c in "${CASES[@]}"; do app_tree "$c" "$d/$c"; done
  for c in noop workspace; do check "$c does not change the app" [ -z "$(changed "$c")" ]; done
  for c in field:kt_simple field_remove:kt_simple index_type:kt_submittable; do
    out="${c#*:}/${c#*:}.json"
    check "${c%%:*} changes only ${c#*:}" \
      [ "$(changed "${c%%:*}")" = "Files apps/$dt/$out and ${c%%:*}/$dt/$out differ" ]
    check "${c%%:*} raises modified" grep -q '"modified": "2026-12-20 12:00:00.000000"' "$d/${c%%:*}/$dt/$out"
  done
  check "orphan deletes kt_uuid" [ "$(changed orphan)" = "Only in apps/$dt: kt_uuid" ]
  check "patch_python_pending adds one line" \
    [ "$(diff "$d/apps/karat_fixtures/karat_fixtures/patches.txt" \
      "$d/patch_python_pending/karat_fixtures/karat_fixtures/patches.txt" | grep -c '^[<>] .')" = 1 ]
  jq_field() { python3 -I -c 'import json,sys
f={x["fieldname"]: x for x in json.load(open(sys.argv[1]))["fields"]}.get(sys.argv[2], {})
print(f.get("fieldtype"), f.get("length"), f.get("search_index"), f.get("options"))' "$1" "$2"; }
  check "field adds m6_note" [ "$(jq_field "$d/field/$dt/kt_simple/kt_simple.json" m6_note)" = "Data None 1 None" ]
  check "field_remove drops secret_note" \
    [ "$(jq_field "$d/field_remove/$dt/kt_simple/kt_simple.json" secret_note)" = "None None None None" ]
  check "index_type changes amended_from" \
    [ "$(jq_field "$d/index_type/$dt/kt_submittable/kt_submittable.json" amended_from)" = "Data 200 None None" ]

  # Output normalisation.
  local rec='{"timestamp":"2026-12-22T00:00:00Z","level":"DEBUG","fields":{"message":"DDL","sql":"ALTER TABLE `tabX`\n  ADD COLUMN `a` int"},"target":"karat_db::ddl"}'
  {
    printf 'Migrating oracle.localhost\n\rUpdating DocTypes for frappe           : [====    ] 50%%'
    printf '\rUpdating DocTypes for frappe           : [========] 100%%\nExecuting a.b in oracle.localhost (karat_oe)\n'
    printf 'Success: Done in 0.151s\n\033[33mflow server not running: [Errno 2] ps\033[0m\n'
    printf 'Run `bench flow-server setup` to finish setting it up.\n\n'
  } >"$d/o.txt"
  printf 'Migrating karat.localhost\n%s\nExecuting a.b in karat.localhost (karat_k)\nSuccess: Done in 1e-05s\n' "$rec" >"$d/k.txt"
  printf '%s\n' "$rec" >"$d/k.err"
  check "same output after normalisation" quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err" karat_oe karat_k
  printf '%s\nError: x\n' "$rec" >"$d/k2.err"
  # DBQueryProgressMonitor lines: on a line of their own, in front of the next text, and after a progress bar.
  local mon='\rCommand: Sleep | Time: 5s | State: N/A'
  sed "2s#\$#$mon#; s#^Executing#$mon&#" "$d/o.txt" >"$d/o2.txt"
  check "query monitor lines are in the test file" [ "$(grep -o 'Command: Sleep' "$d/o2.txt" | wc -l)" = 2 ]
  check "query monitor lines are ignored" quiet py output "$d/o2.txt" "$d/k.txt" "$d/k.err" karat_oe karat_k
  printf 'hooks...\n%b\nQueued\n' "$mon" >"$d/o2.txt"
  printf 'hooks...\n\nQueued\n' >"$d/k2.txt"
  check "the empty line after a monitor line stays" quiet py output "$d/o2.txt" "$d/k2.txt" "$d/k.err" karat_oe karat_k
  printf 'hooks...\n%b\nQueued\n' "${mon/Sleep/Query}" >"$d/o2.txt"
  check "the monitor line of a long-running query is seen" \
    not quiet py output "$d/o2.txt" "$d/k2.txt" "$d/k.err" karat_oe karat_k
  check "stderr other than logs is seen" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k2.err" karat_oe karat_k
  sed 's/^Executing/\n&/' "$d/k.txt" >"$d/k2.txt"
  check "empty lines are compared" not quiet py output "$d/o.txt" "$d/k2.txt" "$d/k.err" karat_oe karat_k
  printf 'Queued rebuilding of search index for karat.localhost\n' >>"$d/k.txt"
  check "an extra line is seen" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err" karat_oe karat_k
  printf 'Migrating karat.localhost\nSuccess: Done in 1e-05s\nExecuting a.b in karat.localhost (karat_k)\n' >"$d/k.txt"
  check "the line order is compared" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err" karat_oe karat_k

  # Log records.
  log_line() { printf '{"timestamp":"t","level":"%s","fields":{"message":"%s"},"target":"%s"}\n' "$@"; }
  {
    log_line INFO start karat_cli::migrate
    log_line WARN 'slow query' karat_core::tx
    echo 'Error: not a log record'
  } >"$d/log.txt"
  check "INFO and slow query are allowed" quiet py logs "$d/log.txt" "$d/k.err"
  log_line WARN 'slow query' karat_db::x >"$d/log2.txt"
  check "another WARN is seen" not quiet py logs "$d/log.txt" "$d/log2.txt"
  log_line ERROR 'slow query' karat_core::tx >"$d/log2.txt"
  check "ERROR is seen" not quiet py logs "$d/log2.txt" "$d/log.txt"
  check "the record content is shown" grep -q '+{.*"ERROR".*karat_core::tx' <(py logs "$d/log2.txt")

  # DDL.
  {
    printf '2026-12-22 10:00:00,123 WARNING database DDL Query made to DB:\nALTER TABLE `tabX` \n\tADD COLUMN `a` int\n'
    printf '2026-12-22 10:00:01,123 WARNING database Couldn'"'"'t set execution timeout x\n'
  } >"$d/database.log"
  printf '%s\n{not a log}\n' "$rec" >"$d/karat.err"
  check "same DDL" quiet py ddl 1 "$d/database.log" "$d/karat.err"
  check "the DDL count is checked" not quiet py ddl 0 "$d/database.log" "$d/karat.err"
  : >"$d/empty.log"
  check "DDL that only Frappe has is seen" not quiet py ddl - "$d/database.log" "$d/empty.log"
  check "no DDL" quiet py ddl 0 "$d/empty.log" "$d/empty.log"

  # Site files.
  echo '["tabB", "tabA"]' >"$d/t1.json"
  echo '["tabA", "tabB"]' >"$d/t2.json"
  echo '["tabA"]' >"$d/t3.json"
  check "touched_tables ignores order" quiet py touched "$d/t1.json" "$d/t2.json"
  check "touched_tables differ" not quiet py touched "$d/t1.json" "$d/t3.json"
  echo '{"db_name": "a", "installed_apps": []}' >"$d/c1.json"
  echo '{"db_name": "a", "installed_apps": [], "flow_server_secret": "x"}' >"$d/c2.json"
  echo '{"db_name": "b"}' >"$d/c3.json"
  echo '{"db_name": "b", "maintenance_mode": null}' >"$d/c4.json"
  echo '{"db_name": "c"}' >"$d/c5.json"
  config_same() { quiet py config "$d/$1.json" "$d/$2.json" "$d/$3.json" "$d/$4.json"; }
  check "config that migrate does not change" config_same c1 c1 c3 c3
  check "the Flow key is ignored" config_same c1 c2 c3 c3
  check "a key added by Karat is seen" not config_same c1 c2 c3 c4
  check "a key removed by Karat is seen" not config_same c1 c2 c4 c3
  check "a value changed by Karat is seen" not config_same c1 c2 c3 c5
  check "a value changed by Frappe is seen" not config_same c3 c5 c3 c3

  # Changed tables: one failing query fails the case, and the Frappe list must not be empty.
  half() { false; true; }
  strict half
  check "a failing command stops the case" [ "$strict_rc" = 1 ]
  strict true
  check "a case without errors" [ "$strict_rc" = 0 ]
  mkdir -p "$d/tables"
  # with_query FAILING CHECKSUM COMMAND...: a fake `query`. FAILING = the `<db>:<start of query>` that the server
  # rejects, CHECKSUM = the value of `tabB` in DBs other than pristine.
  with_query() (
    local broken="$1" sum="$2" PRISTINE_DB=pristine
    shift 2
    query() {
      [ "$1:${2%% *}" != "$broken" ] || return 1
      case "$2" in
        SELECT*) printf '`tabA`\n`tabB`\n' ;;
        *) printf '%s.tabA\t1\n%s.tabB\t%s\n' "$1" "$1" "$([ "$1" = pristine ] && echo 2 || echo "$sum")" ;;
      esac
    }
    "$@"
  )
  check "a changed table is found" [ "$(with_query - 3 changed_tables oe "$d/tables")" = tabB ]
  check "an equal table is not found as changed" [ -z "$(with_query - 2 changed_tables oe "$d/tables")" ]
  for c in pristine:SELECT pristine:CHECKSUM oe:SELECT oe:CHECKSUM; do
    check "query $c fails" not quiet with_query "$c" 3 changed_tables oe "$d/tables"
  done
  seeded() (
    query() { echo "$1 ${2%% (*}"; }
    seed_case "$1" oe
  )
  check "other cases do not change the DB" \
    [ -z "$(for c in "${CASES[@]}"; do [[ "$c" = workspace || "$c" = orphan ]] || seeded "$c"; done)" ]
  check "orphan fills columns that are not DocFields" [ "$(seeded orphan | grep -c m6-parity-)" = 2 ]
  check "a failed column update is seen" not quiet with_query oe:UPDATE 3 seed_case orphan oe
  check "workspace adds a page" [ "$(seeded workspace)" = "oe INSERT INTO tabWorkspace" ]
  check "a failed document insert is seen" not quiet with_query oe:INSERT 3 seed_case workspace oe
  check "the Patch Log query fails" not quiet with_query oe:SELECT 3 new_patches oe
  : >"$d/empty.txt"
  echo tabB >"$d/changed.txt"
  check "same table list" quiet py changed "$d/changed.txt" "$d/changed.txt"
  check "a table changed only in Frappe is seen" not quiet py changed "$d/changed.txt" "$d/empty.txt"
  check "an empty Frappe list is rejected" not quiet py changed "$d/empty.txt" "$d/empty.txt"
  echo "migrate-parity --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

# --- prerequisites ------------------------------------------------------------------------------------------------
if [ "${1:-}" = --ci ]; then
  [ "$#" = 1 ] || die "--ci does not accept cases"
  shift
  PARITY_STAGE=ci1 PARITY_DB=karat_citest_m6mig PARITY_OE_DB=karat_citest_m6migo PARITY_SITES='' PARITY_OUT="${M6_LOG_DIR:-}"
  SANDBOX_HTTP_PORT=20080 SANDBOX_REDIS_PORT=20081
fi
run_cases=("$@")
[ "${#run_cases[@]}" -gt 0 ] || run_cases=("${CASES[@]}")
for c in "${run_cases[@]}"; do known_case "$c" || die "unknown case: '$c' (${CASES[*]})"; done
stage="${PARITY_STAGE:-s10}"
if [[ "$stage" =~ ^s([0-9]{2})$ ]]; then
  nn="${BASH_REMATCH[1]}"
  : "${PARITY_DB:=karat_m6s$nn}" "${PARITY_OE_DB:=karat_m6s${nn}_oe}"
  : "${SANDBOX_HTTP_PORT:=207$nn}" "${SANDBOX_REDIS_PORT:=208$nn}"
fi
kdb="${PARITY_DB:-}"
odb="${PARITY_OE_DB:-}"
check_db "$kdb" || die "invalid PARITY_DB: '$kdb'"
[ -n "$odb" ] && [ -n "${SANDBOX_HTTP_PORT:-}" ] && [ -n "${SANDBOX_REDIS_PORT:-}" ] ||
  die "stage $stage needs PARITY_OE_DB, SANDBOX_HTTP_PORT, and SANDBOX_REDIS_PORT"
sites="${PARITY_SITES:-var/sites-$kdb}"
check_sites "$sites" "$kdb" || exit 2
out_dir="${PARITY_OUT:-target/migrate-parity/$(date -u +%Y%m%dT%H%M%SZ)}"
[ -z "$(ls -A "$out_dir" 2>/dev/null)" ] || die "PARITY_OUT is not empty: $out_dir"
bin_dir="${CARGO_TARGET_DIR:-target}/debug"
karat="${KARAT_BIN:-$bin_dir/karat}"
export KARAT_DIFFTEST_BIN="${KARAT_DIFFTEST_BIN:-$bin_dir/karat-difftest}"
for b in "$karat" "$KARAT_DIFFTEST_BIN"; do [ -x "$b" ] || die "cannot run binary: $b"; done
PARITY_APPS=var/apps
[ -d "$PARITY_APPS/karat_fixtures" ] || die "var/apps does not exist: run scripts/karat-env.sh first"

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
_refuse_user_db "$kdb" || exit 2
oracle_running || die "the oracle (MariaDB 3320) is not running: make oracle-up"

mkdir -p "$out_dir"
out_dir="$(realpath "$out_dir")"
export SANDBOX_STAGE="$stage" SANDBOX_DB="$odb" SANDBOX_HTTP_PORT SANDBOX_REDIS_PORT SANDBOX_KARAT_SITES="$sites"
root_url="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}"
export DIFFTEST_ADMIN_DB="$root_url"

[ -f "$sites/$KSITE/site_config.json" ] || KARAT_DB="$kdb" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
check_sites "$sites" "$kdb" || exit 2
ensure_pristine_db "$PRISTINE_DB"

start_oe "$out_dir/oe.env" || exit $?
# shellcheck source=/dev/null
source "$out_dir/oe.env"
osite="$DIFFTEST_ORACLE_FILES"

# --- one case -----------------------------------------------------------------------------------------------------
count() { query "$1" "SELECT COUNT(*) FROM $2"; }

# expect WHAT WANT GOT
expect() {
  if [ "$2" = "$3" ]; then
    echo "  ok    $1"
  else
    echo "  DIFF  $1: want '$2', got '$3'"
    return 1
  fi
}

run_case() {
  local c="$1" dir="$out_dir/$1" orc=0 krc=0 bad=0 db want=-
  echo "== $c"
  mkdir -p "$dir"
  oe heartbeat
  for db in "$odb" "$kdb"; do
    "$KARAT_DIFFTEST_BIN" reset-db --target "$db" --pristine "$PRISTINE_DB" >"$dir/reset-$db.log" 2>&1 ||
      { tail -n 5 "$dir/reset-$db.log"; return 1; }
    seed_case "$c" "$db"
  done
  oe redis-restart 0
  flush_karat_redis "$kdb" "$sites"

  app_tree "$c" "$dir/apps"
  cp -rT "$dir/apps/karat_fixtures" "$osite/parity-$c"
  oe exec bash -c "rm -rf apps/karat_fixtures/karat_fixtures && \
    cp -r sites/$OSITE/parity-$c/karat_fixtures apps/karat_fixtures/karat_fixtures && : >sites/$OSITE/logs/database.log"

  oe exec cat "sites/$OSITE/site_config.json" >"$dir/frappe-config-old.json"
  cp "$sites/$KSITE/site_config.json" "$dir/karat-config-old.json"
  oe exec bench --site "$OSITE" migrate >"$dir/frappe.log" 2>&1 || orc=$?
  # Files made by the container have another uid; their owner opens them up for the host.
  oe exec bash -c "find sites/$OSITE -user \$(id -u) -exec chmod a+rwX {} +" || true
  cp "$osite/logs/database.log" "$dir/database.log"
  cp "$osite/touched_tables.json" "$dir/frappe-touched.json"
  KARAT_SITES="$sites" KARAT_APPS="$dir/apps" KARAT_DB_MAX_CONNECTIONS=4 RUST_LOG=info,karat_db::ddl=debug \
    "$karat" --site "$KSITE" migrate >"$dir/karat.log" 2>"$dir/karat.err" || krc=$?
  py logs "$dir/karat.log" "$dir/karat.err" || bad=1

  if [ "$c" = patch_python_pending ]; then
    expect "Frappe exit code" 0 "$orc" || bad=1
    expect "Frappe Patch Log" "karat_fixtures.patches.m6_parity 0 0" "$(new_patches "$odb" | tr '\t' ' ')" || bad=1
    expect "Karat exit code" 1 "$krc" || bad=1
    grep -q "karat_fixtures.patches.m6_parity (S-CLI-02)" "$dir/karat.err" ||
      { echo "  DIFF  no S-CLI-02 message"; bad=1; }
    "$KARAT_DIFFTEST_BIN" reset-db --verify-only --target "$kdb" --pristine "$PRISTINE_DB" >"$dir/verify.log" 2>&1 &&
      echo "  ok    Karat DB unchanged" || { echo "  DIFF  Karat DB changed:"; tail -n 5 "$dir/verify.log"; bad=1; }
    return "$bad"
  fi

  case "$c" in noop | field_remove | orphan | workspace) want=0 ;; field | index_type) want=2 ;; esac
  expect "Frappe exit code" 0 "$orc" || bad=1
  expect "Karat exit code" 0 "$krc" || { bad=1; tail -n 5 "$dir/karat.log" "$dir/karat.err"; }
  cp "$sites/$KSITE/touched_tables.json" "$dir/karat-touched.json" 2>/dev/null || echo '[]' >"$dir/karat-touched.json"
  py output "$dir/frappe.log" "$dir/karat.log" "$dir/karat.err" "$odb" "$kdb" || bad=1
  py ddl "$want" "$dir/database.log" "$dir/karat.err" || bad=1
  py touched "$dir/frappe-touched.json" "$dir/karat-touched.json" || bad=1
  py config "$dir/frappe-config-old.json" "$osite/site_config.json" "$dir/karat-config-old.json" \
    "$sites/$KSITE/site_config.json" || bad=1
  for db in "$odb" "$kdb"; do
    changed_tables "$db" "$dir" >"$dir/changed-$db.txt" ||
      { echo "  DIFF  table checksums of $db cannot be read"; bad=1; }
    new_patches "$db" >"$dir/patches-$db.txt" || { echo "  DIFF  Patch Log of $db cannot be read"; bad=1; }
  done
  py changed "$dir/changed-$odb.txt" "$dir/changed-$kdb.txt" || bad=1
  py lines "new Patch Log rows" "$dir/patches-$odb.txt" "$dir/patches-$kdb.txt" || bad=1
  if "$KARAT_DIFFTEST_BIN" schema --against "$odb" --db "$kdb" >"$dir/schema.log" 2>&1; then
    echo "  ok    schema"
  else
    echo "  DIFF  schema:"; head -n 40 "$dir/schema.log"; bad=1
  fi
  if "$KARAT_DIFFTEST_BIN" dbdiff --oracle-db "$root_url/$odb" --karat-db "$root_url/$kdb" --karat-sites "$sites" \
    >"$dir/dbdiff.log" 2>&1; then
    echo "  ok    DB content (dbdiff)"
  else
    echo "  DIFF  DB content (dbdiff):"; tail -n 60 "$dir/dbdiff.log"; bad=1
  fi

  local col="information_schema.COLUMNS WHERE TABLE_SCHEMA = '$odb' AND"
  case "$c" in
    field) expect "column m6_note" 1 "$(count "$odb" "$col TABLE_NAME = 'tabKT Simple' AND COLUMN_NAME = 'm6_note'")" || bad=1 ;;
    field_remove)
      expect "column secret_note stays" 1 \
        "$(count "$odb" "$col TABLE_NAME = 'tabKT Simple' AND COLUMN_NAME = 'secret_note'")" || bad=1
      expect "DocField secret_note gone" 0 \
        "$(count "$odb" "tabDocField WHERE parent = 'KT Simple' AND fieldname = 'secret_note'")" || bad=1
      ;;
    orphan)
      expect "DocType KT UUID gone" 0 "$(count "$odb" "tabDocType WHERE name = 'KT UUID'")" || bad=1
      expect "table tabKT UUID stays" 1 "$(count "$odb" "information_schema.TABLES WHERE TABLE_SCHEMA = '$odb' AND
        TABLE_NAME = 'tabKT UUID'")" || bad=1
      for db in "$odb" "$kdb"; do
        expect "old column values in Deleted Document ($db)" 1 "$(count "$db" "\`tabDeleted Document\` WHERE
          deleted_name = 'KT UUID' AND data LIKE '%m6-parity-komentar%' AND data LIKE '%m6-parity-tugas%' AND
          data LIKE '%m6-parity-anak%'")" || bad=1
      done
      ;;
    workspace)
      expect "page KT Parity gone" 0 "$(count "$odb" "tabWorkspace WHERE name = 'KT Parity'")" || bad=1
      expect "its children gone" 0 "$(count "$odb" "\`tabWorkspace Shortcut\` WHERE parent = 'KT Parity'")" || bad=1
      expect "Deleted Document" 1 "$(count "$odb" "\`tabDeleted Document\` WHERE deleted_name = 'KT Parity'")" || bad=1
      ;;
  esac
  return "$bad"
}

failed=()
for c in "${run_cases[@]}"; do
  strict run_case "$c"
  if [ "$strict_rc" = 0 ]; then echo "== $c PASSED"; else echo "== $c FAILED"; failed+=("$c"); fi
done
if [ "${#failed[@]}" -eq 0 ]; then
  echo "migrate-parity: ${#run_cases[@]} cases PASSED ($out_dir)"
else
  echo "migrate-parity: FAILED ${failed[*]} ($out_dir)"
  exit 1
fi
