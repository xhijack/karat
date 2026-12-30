#!/usr/bin/env bash
# Parity of the app life cycle: `bench` (ephemeral oracle, the Python twin app) and `karat` (the Rust app) on the same
# snapshot DB (docs/m6/sdk.md 5.4 item 3, NFR-7, FR-CLI-8, stage S16).
#
#   scripts/appcycle.sh               one full cycle of `karat_demo`
#   scripts/appcycle.sh --ci          the same cycle for the `app` step of scripts/ci.sh
#   scripts/appcycle.sh --self-test   tests this script without an oracle, DB or OE slot
#
# --ci  OE-2 (SANDBOX_STAGE=ci2, port 20095/20096), DB karat_citest_m6cyc (Karat) and karat_citest_m6cyco (Frappe);
#       APPCYCLE_* is not read. Results in M6_LOG_DIR.
#
# Steps, in order on the same DB:
#
#   list         list-apps (text and JSON) before and after the install
#   install      install-app: output, changed tables, schema, DB content, `installed_apps` in site_config.json
#   again        a second install-app and an unknown app: the DB does not change
#   use          app method, controller, doc_events, and the daily job through a worker
#   dry          uninstall-app --dry-run: the DB does not change
#   uninstall    uninstall-app on a site that also has its own module and a document that links to a DocType of the app
#   job          a leftover Scheduled Job Type fails after its app is removed (review-g1.md G1B-2)
#   forget       install-app and then remove-from-installed-apps, from the pristine DB
#
# Expected differences (checked to be there): the uninstall hooks during `--dry-run` run only in bench (DEV-73); the
# traceback of an install error (DEV-88). The step `uninstall` runs bench with a hash seed that makes its `DROP TABLE`
# order the same as Karat's, because by default it changes in every process (DEV-88 d). WARN and ERROR in Karat's stderr
# count as differences too, except `slow query`; the raw stderr is in <step>/NAME.err. The twin app is assembled from
# oracle/oe-apps/karat_demo (Python) and examples/karat_demo/karat_demo (modules.txt, patches.txt, JSON), so the
# `migration_hash` is the same on both sides. The binaries are used as they are; first build them with `cargo build -p
# karat_demo -p karat-difftest`.
#
# Env:
#   APPCYCLE_STAGE        stage (default s16): OE ports 207NN/208NN and the DBs `karat_m6sNN`, `karat_m6sNN_oe`
#   APPCYCLE_DB           Karat DB (default karat_m6sNN; ^karat_m6[sgrv][0-9]{2}$ or ^karat_citest_m6[a-z0-9]+$)
#   APPCYCLE_OE_DB, SANDBOX_HTTP_PORT, SANDBOX_REDIS_PORT   required for stages other than sNN
#   APPCYCLE_SITES        Karat sites (default var/sites-<APPCYCLE_DB>; scripts/karat-env.sh creates it if missing).
#                         May only hold the site karat.localhost with the DB APPCYCLE_DB
#   APPCYCLE_OUT          results, an empty or new directory (default target/appcycle/<time>)
#   KARAT_BIN, KARAT_DIFFTEST_BIN   binaries (default ${CARGO_TARGET_DIR:-target}/debug/{karat-demo,karat-difftest})
# The last output is `acceptance-m6:2<TAB>appcycle<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv),
# unless it stops at a prerequisite. Exit 0 all steps passed, 1 something differs, 2 wrong usage or prerequisite, 3 no
# OE slot.
set -euo pipefail
cd "$(dirname "$0")/.."

APP=karat_demo
JOB=karat_demo.tasks.daily
TWIN=oracle/oe-apps/$APP
CRATE=examples/$APP
OSITE=oracle.localhost
KSITE=karat.localhost

die() {
  echo "appcycle: $*" >&2
  exit 2
}

check_db() {
  [[ "$1" =~ ^karat_m6[sgrv][0-9]{2}$ ]] || [[ "$1" =~ ^karat_citest_m6[a-z0-9]+$ ]]
}

# check_sites DIR DB: the app commands write to the DB in site_config.json (or `FRAPPE_DB_NAME`), not to APPCYCLE_DB, so
# DIR must be new or hold only this test site. `var/sites` (karat_dev) and `var/sites-uji` (the user's instance) are
# refused even if they do not exist yet.
check_sites() {
  if [ -n "${FRAPPE_DB_NAME:-}" ]; then
    echo "FRAPPE_DB_NAME overrides db_name of the site: unset it first" >&2
    return 1
  fi
  case "$(realpath -m -- "$1")" in
    */var/sites | */var/sites-uji)
      echo "APPCYCLE_SITES is not a test directory: $1" >&2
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
    sys.exit(f"APPCYCLE_SITES {root} does not belong to this test: it contains {found}, expected {{{site!r}: {db!r}}}")
PY
}

# twin_tree DIR: the complete twin app in DIR/<app>.
twin_tree() {
  mkdir -p "$1/$APP"
  tar -C "$TWIN" --exclude=__pycache__ -cf - . | tar -C "$1/$APP" -xf -
  cp -r "$CRATE/$APP" "$1/$APP/"
  chmod -R a+rX "$1/$APP"
}

oe() { scripts/oracle-sandbox.sh "$@"; }
# oe_name: the name of this stage's OE according to its state; empty if there never was one (`pipefail` passes on the
# `sed` error).
oe_name() {
  local state="${SANDBOX_WORK:-target/oe/${stage,,}}/state"
  [ ! -f "$state" ] || sed -n 's/^name=//p' "$state" | head -n 1
}
# `down --drop` only for an OE that this script started: a `serve` that is refused because another OE is still alive
# writes no state.
stop_own_oe() {
  local now
  now="$(oe_name)"
  if [ -n "$now" ] && [ "$now" != "$oe_before" ]; then oe down --drop || true; fi
}
# finish: trap EXIT after the prerequisites. The exit code does not change.
finish() {
  local rc=$?
  set +e
  stop_own_oe
  printf 'acceptance-m6:2\tappcycle\t%s\t%s\n' "$result" "$metric"
  exit "$rc"
}

CYCLE_PY=$(cat <<'PY'
import difflib
import json
import re
import sys

PROGRESS = re.compile(r"^.*: \[=* *\] \d+%$")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
HOOK = re.compile(r"^KARAT_DEMO (before|after)_uninstall$")
# Karat WARNs that depend on the load of the machine, not on the command (NFR-4, karat-core/src/tx.rs).
ALLOWED = {("WARN", "karat_core::tx", "slow query")}


def expected_log(line):
    """A JSON log line of Karat (stderr, K-M6-21) below WARN, or one that [ALLOWED] permits."""
    try:
        rec = json.loads(line)
    except ValueError:
        return False
    if not isinstance(rec, dict) or not {"timestamp", "level", "target"} <= rec.keys():
        return False
    if rec["level"] in ("TRACE", "DEBUG", "INFO"):
        return True
    fields = rec.get("fields")
    message = fields.get("message") if isinstance(fields, dict) else None
    return (rec["level"], rec["target"], message) in ALLOWED


def output(text, site):
    """Output lines without progress bars, with the site name made equal. Logs are never written to stdout."""
    out = []
    for line in ANSI.sub("", text).replace("\r\n", "\n").split("\n"):
        if "\r" in line:
            # The progress bar rewrites its own line; the `print()` after it only ends that line.
            line = "".join(part for part in line.split("\r") if not PROGRESS.match(part))
            if not line:
                continue
        out.append(line.replace(site, "<SITE>"))
    return out


def compare(what, a, b):
    if a == b:
        print(f"  ok    {what} ({len(a)} lines)")
        return 0
    print(f"  DIFF  {what}:")
    for line in list(difflib.unified_diff(a, b, "frappe", "karat", lineterm="", n=2))[:60]:
        print(f"        {line}")
    return 1


def main(cmd, *args):
    # `newline=""`: the `\r` of the progress bar must not turn into a line end.
    read = lambda p: open(p, errors="replace", newline="").read()
    if cmd in ("output", "dry"):
        frappe = output(read(args[0]), "oracle.localhost")
        # Karat's stderr may only hold ordinary logs: WARN, ERROR and other lines are compared too, after its stdout.
        rest = [line for line in read(args[2]).splitlines() if not expected_log(line)]
        karat = output(read(args[1]), "karat.localhost") + [f"stderr: {line}" for line in rest]
        bad = 0
        if cmd == "dry":
            # DEV-73: bench runs both hooks even with `--dry-run`.
            hooks = [line for line in frappe if HOOK.match(line)]
            frappe = [line for line in frappe if not HOOK.match(line)]
            if len(hooks) != 2:
                print(f"  DIFF  uninstall hooks of bench during --dry-run: {hooks}")
                bad = 1
        return compare("output", frappe, karat) | bad
    if cmd == "lines":
        return compare(args[0], read(args[1]).splitlines(), read(args[2]).splitlines())
    if cmd == "installed":
        a, b = (json.loads(read(p)).get("installed_apps") for p in args)
        return compare("installed_apps in site_config.json", a or [], b or [])
    sys.exit(f"unknown command: {cmd}")


sys.exit(main(*sys.argv[1:]))
PY
)
py() { python3 -I -c "$CYCLE_PY" "$@"; }

# Arguments: the number of seeds to try, then the DocType names. Prints the smallest PYTHONHASHSEED that makes the
# `set()` of those names ordered by name; an error if there is none.
SEED_PY=$(cat <<'PY'
import os
import subprocess
import sys

CHECK = """
import itertools, sys
names = sys.argv[1:]
sys.exit(any(list(set(p)) != sorted(names) for p in itertools.permutations(names)))
"""
tries, names = int(sys.argv[1]), sys.argv[2:]
if not names:
    sys.exit("no DocType names")
for seed in range(tries):
    env = dict(os.environ, PYTHONHASHSEED=str(seed))
    if subprocess.run([sys.executable, "-c", CHECK, *names], env=env).returncode == 0:
        print(seed)
        sys.exit()
sys.exit(f"no hash seed sorts {names}")
PY
)

query() { _mariadb_root -N -B "$1" -e "$2"; }

# sums DB: `<table>\t<checksum>` of all tables, sorted.
sums() {
  local tables
  tables="$(query "$1" "SELECT CONCAT('\`', TABLE_NAME, '\`') FROM information_schema.TABLES
    WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME")" || return 1
  [ -n "$tables" ] || return 1
  tables="$(query "$1" "CHECKSUM TABLE $(paste -sd, <<<"$tables")")" || return 1
  sed "s/^$1\\.//" <<<"$tables" | LC_ALL=C sort
}

# changed OLD NEW: tables that were added, are gone, or have different content.
changed() { LC_ALL=C comm -3 "$1" "$2" | sed 's/^\t//' | cut -f1 | LC_ALL=C sort -u; }

# --- self-test ----------------------------------------------------------------------------------------------------
self_test() {
  local d pass=0 fail=0 c dt
  d="$(mktemp -d "${TMPDIR:-/tmp}/appcycle.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  check() {
    local what="$1"
    shift
    if "$@"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $what" >&2; fi
  }
  not() { ! "$@"; }
  quiet() { "$@" >/dev/null 2>&1; }

  for c in karat_m6s16 karat_m6g03 karat_citest_m6app; do check "DB accepted $c" check_db "$c"; done
  for c in '' karat_dev karat_uji karat_citest karat_pristine karat_m6s16_oe 'karat_m6s16;x'; do
    check "DB rejected '$c'" not check_db "$c"
  done
  # Refused before any docker, DB or slot: a fake `docker` makes the first call to it fail.
  mkdir -p "$d/bin"
  printf '#!/bin/sh\necho docker-called\nexit 9\n' >"$d/bin/docker"
  chmod +x "$d/bin/docker"
  refused() {
    local want="$1" out rc=0
    shift
    out="$(env PATH="$d/bin:$PATH" ORACLE_IMAGE=fake "$@" 2>&1)" || rc=$?
    [ "$rc" = 2 ] && [[ "$out" == *"$want"* ]] && [[ "$out" != *docker-called* ]]
  }
  check "unknown argument rejected" refused "unknown argument" scripts/appcycle.sh install
  check "old result directory rejected" refused "APPCYCLE_OUT is not empty" APPCYCLE_OUT="$d" scripts/appcycle.sh
  check "user DB rejected" refused "invalid APPCYCLE_DB: 'karat_uji'" APPCYCLE_DB=karat_uji scripts/appcycle.sh
  check "gate stage without ports rejected" refused "APPCYCLE_OE_DB" APPCYCLE_STAGE=g3 APPCYCLE_DB=karat_m6g03 \
    scripts/appcycle.sh
  # `--ci` gets as far as the check of the result directory, with its own DB and sites even if APPCYCLE_* is set.
  check "--ci: results in M6_LOG_DIR" refused "APPCYCLE_OUT is not empty: $d" M6_LOG_DIR="$d" APPCYCLE_OUT="$d/other" \
    APPCYCLE_DB=karat_uji APPCYCLE_SITES=var/sites APPCYCLE_STAGE=g3 scripts/appcycle.sh --ci
  check "--ci with another argument rejected" refused "--ci does not accept other arguments" \
    scripts/appcycle.sh --ci install
  check "missing binary rejected" refused "cannot run binary" KARAT_BIN="$d/missing" scripts/appcycle.sh
  site_of() { mkdir -p "$1/$2" && printf '{"db_name": "%s"}' "$3" >"$1/$2/site_config.json"; }
  site_of "$d/s-uji" uji.localhost karat_uji
  site_of "$d/s-two" karat.localhost karat_m6s16
  site_of "$d/s-two" uji.localhost karat_uji
  for c in var/sites var/sites-uji; do
    check "sites $c rejected" refused "is not a test directory" APPCYCLE_SITES="$c" scripts/appcycle.sh
  done
  for c in s-uji s-two; do
    check "sites $c rejected" refused "does not belong to this test" APPCYCLE_SITES="$d/$c" scripts/appcycle.sh
  done
  check "FRAPPE_DB_NAME rejected" refused "FRAPPE_DB_NAME" FRAPPE_DB_NAME=karat_dev scripts/appcycle.sh
  site_of "$d/s-ok" karat.localhost karat_m6s16
  check "own sites accepted" quiet check_sites "$d/s-ok" karat_m6s16

  # Twin: shared files only from the crate, and every DocType has a Python controller.
  check "shared files are not written twice" \
    [ -z "$(find "$TWIN" -name '*.json' -o -name modules.txt -o -name patches.txt)" ]
  twin_tree "$d/apps"
  check "shared files are byte-identical" \
    [ -z "$(diff -r "$CRATE/$APP" "$d/apps/$APP/$APP" | grep -v '^Only in .*/apps/karat_demo' || true)" ]
  check "no __pycache__" [ -z "$(find "$d/apps" -name __pycache__)" ]
  for c in "$CRATE/$APP/$APP/doctype"/*/; do
    dt="$(basename "$c")"
    check "Python controller $dt" [ -f "$d/apps/$APP/$APP/$APP/doctype/$dt/$dt.py" ]
  done
  while read -r c; do
    check "Python patch $c" [ -f "$d/apps/$APP/$(tr . / <<<"$c").py" ]
  done < <(grep -v '^\[' "$CRATE/$APP/patches.txt" | grep .)
  check "same version" [ "$(sed -n 's/^    version: "\(.*\)",$/\1/p' "$CRATE/src/lib.rs")" = \
    "$(sed -n 's/^__version__ = "\(.*\)"$/\1/p' "$TWIN/$APP/__init__.py")" ]

  # Output normalization.
  local rec='{"timestamp":"2026-12-23T00:00:00Z","level":"INFO","fields":{"message":"x"},"target":"karat"}'
  {
    printf '\nInstalling karat_demo...\n\rUpdating DocTypes for karat_demo    : [====    ] 50%%'
    printf '\rUpdating DocTypes for karat_demo    : [========] 100%%\n\033[32mdone oracle.localhost\033[0m\n'
  } >"$d/o.txt"
  printf '\nInstalling karat_demo...\ndone karat.localhost\n' >"$d/k.txt"
  printf '%s\n' "$rec" >"$d/k.err"
  check "same output after normalization" quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err"
  printf '%s\nError: x\n' "$rec" >"$d/k2.err"
  check "stderr other than logs is seen" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k2.err"
  for c in WARN ERROR; do
    printf '%s\n' "$rec" "${rec/INFO/$c}" >"$d/k2.err"
    check "log $c on stderr is seen" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k2.err"
  done
  local slow='{"timestamp":"2026-12-23T00:00:00Z","level":"WARN","fields":{"message":"slow query"},"target":"karat_core::tx"}'
  printf '%s\n' "$slow" >"$d/k2.err"
  check "slow query is not compared" quiet py output "$d/o.txt" "$d/k.txt" "$d/k2.err"
  { cat "$d/k.txt" && echo "$rec"; } >"$d/k2.txt"
  check "a log on stdout is seen" not quiet py output "$d/o.txt" "$d/k2.txt" "$d/k.err"
  sed 1d "$d/k.txt" >"$d/k2.txt"
  check "empty lines are compared" not quiet py output "$d/o.txt" "$d/k2.txt" "$d/k.err"
  drops() { printf "Deleting Module 'M'\n"; printf "* dropping Table for '%s'...\n" "$@"; echo "done"; }
  drops B A C >"$d/o.txt"
  drops A B C >"$d/k.txt"
  check "the DROP TABLE order is compared" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err"
  sorted_by() {
    local seed
    seed="$(python3 -c "$SEED_PY" 1000 'M C' 'M A' 'M B')" &&
      [ "$(PYTHONHASHSEED="$seed" python3 -c "print(*set(['M B', 'M C', 'M A']), sep=',')")" = 'M A,M B,M C' ]
  }
  check "the hash seed sorts set()" sorted_by
  check "a hash seed without names is rejected" not quiet python3 -c "$SEED_PY" 1000
  check "a hash seed that does not exist is rejected" not quiet python3 -c "$SEED_PY" 3 A A
  drops A B >"$d/k.txt"
  check "a missing DROP TABLE is seen" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err"
  printf "* removing DocType 'B'...\n* removing DocType 'A'...\n" >"$d/o.txt"
  printf "* removing DocType 'A'...\n* removing DocType 'B'...\n" >"$d/k.txt"
  check "another order is compared" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err"
  printf 'start\nKARAT_DEMO before_uninstall\nx\nKARAT_DEMO after_uninstall\n' >"$d/o.txt"
  printf 'start\nx\n' >"$d/k.txt"
  check "dry-run hooks only in bench" quiet py dry "$d/o.txt" "$d/k.txt" "$d/k.err"
  check "hooks are still compared outside dry-run" not quiet py output "$d/o.txt" "$d/k.txt" "$d/k.err"
  check "a dry-run hook in Karat is seen" not quiet py dry "$d/o.txt" "$d/o.txt" "$d/k.err"
  check "bench without dry-run hooks is seen" not quiet py dry "$d/k.txt" "$d/k.txt" "$d/k.err"
  echo '{"db_name": "a", "installed_apps": ["frappe", "x"]}' >"$d/c1.json"
  echo '{"db_name": "b", "installed_apps": ["frappe", "x"]}' >"$d/c2.json"
  echo '{"db_name": "b"}' >"$d/c3.json"
  check "same installed_apps" quiet py installed "$d/c1.json" "$d/c2.json"
  check "different installed_apps" not quiet py installed "$d/c1.json" "$d/c3.json"

  # First run in a worktree: there is no OE state yet.
  oe_named() {
    local stage=s16 SANDBOX_WORK="$d/oe" now
    now="$(oe_name)" && [ "$now" = "$1" ]
  }
  check "no OE state: empty name" oe_named ''
  mkdir "$d/oe"
  printf 'stage=s16\nname=karat-oe-x\n' >"$d/oe/state"
  check "OE name from the state" oe_named karat-oe-x

  # Evidence lines: their source and step are in the acceptance map, the exit code is passed on.
  evidence() {
    (
      stop_own_oe() { echo oe-stopped; }
      result="$1" metric="$2"
      trap finish EXIT
      exit "$3"
    )
  }
  check "evidence line passed" [ "$(evidence ok '9 steps' 0)" = \
    "oe-stopped"$'\n''acceptance-m6:2'$'\t''appcycle'$'\t''ok'$'\t''9 steps' ]
  check "evidence line failed" \
    [ "$(evidence FAILED different 3 | tail -n 1)" = $'acceptance-m6:2\tappcycle\tFAILED\tdifferent' ]
  c=0
  evidence FAILED different 3 >/dev/null || c=$?
  check "the exit code is passed on" [ "$c" = 3 ]
  check "the evidence line is in the map" grep -q $'^2\tlog\tappcycle\tapp\t' scripts/ci-acceptance-map-m6.tsv

  # Changed tables.
  printf 'tabA\t1\ntabB\t2\ntabC\t3\n' >"$d/old"
  printf 'tabA\t1\ntabB\t9\ntabD\t4\n' >"$d/new"
  check "changed tables" [ "$(changed "$d/old" "$d/new" | paste -sd,)" = tabB,tabC,tabD ]
  check "same tables" [ -z "$(changed "$d/old" "$d/old")" ]
  echo "appcycle --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

# --- prerequisites ------------------------------------------------------------------------------------------------
if [ "${1:-}" = --ci ]; then
  [ $# = 1 ] || die "--ci does not accept other arguments"
  shift
  APPCYCLE_STAGE=ci2 APPCYCLE_DB=karat_citest_m6cyc APPCYCLE_OE_DB=karat_citest_m6cyco APPCYCLE_SITES=''
  APPCYCLE_OUT="${M6_LOG_DIR:-}" SANDBOX_HTTP_PORT=20095 SANDBOX_REDIS_PORT=20096
fi
[ $# = 0 ] || die "unknown argument: '$1'"
stage="${APPCYCLE_STAGE:-s16}"
if [[ "$stage" =~ ^s([0-9]{2})$ ]]; then
  nn="${BASH_REMATCH[1]}"
  : "${APPCYCLE_DB:=karat_m6s$nn}" "${APPCYCLE_OE_DB:=karat_m6s${nn}_oe}"
  : "${SANDBOX_HTTP_PORT:=207$nn}" "${SANDBOX_REDIS_PORT:=208$nn}"
fi
kdb="${APPCYCLE_DB:-}"
odb="${APPCYCLE_OE_DB:-}"
check_db "$kdb" || die "invalid APPCYCLE_DB: '$kdb'"
[ -n "$odb" ] && [ -n "${SANDBOX_HTTP_PORT:-}" ] && [ -n "${SANDBOX_REDIS_PORT:-}" ] ||
  die "stage $stage needs APPCYCLE_OE_DB, SANDBOX_HTTP_PORT, and SANDBOX_REDIS_PORT"
sites="${APPCYCLE_SITES:-var/sites-$kdb}"
check_sites "$sites" "$kdb" || exit 2
out_dir="${APPCYCLE_OUT:-target/appcycle/$(date -u +%Y%m%dT%H%M%SZ)}"
[ -z "$(ls -A "$out_dir" 2>/dev/null)" ] || die "APPCYCLE_OUT is not empty: $out_dir"
bin_dir="${CARGO_TARGET_DIR:-target}/debug"
karat="${KARAT_BIN:-$bin_dir/karat-demo}"
export KARAT_DIFFTEST_BIN="${KARAT_DIFFTEST_BIN:-$bin_dir/karat-difftest}"
for b in "$karat" "$KARAT_DIFFTEST_BIN"; do [ -x "$b" ] || die "cannot run binary: $b"; done
# Karat needs the source of karat_fixtures, which is installed in the snapshot.
[ -d var/apps/karat_fixtures ] || die "var/apps does not exist: run scripts/karat-env.sh first"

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
twin_tree "$out_dir/apps"
oe_before="$(oe_name)"
result=FAILED
metric="stopped before the end"
trap finish EXIT
oe serve --app-mount "$out_dir/apps/$APP" >"$out_dir/oe.env" || exit $?
# shellcheck source=/dev/null
source "$out_dir/oe.env"

# --- steps --------------------------------------------------------------------------------------------------------
bad=0
step=
steps=0
# `ok WHAT COMMAND...`, or records a difference. Every check runs even if an earlier one differs.
ok() {
  local what="$1"
  shift
  if "$@"; then echo "  ok    $what"; else echo "  DIFF  $what"; bad=1; fi
}
expect() {
  if [ "$2" = "$3" ]; then echo "  ok    $1"; else echo "  DIFF  $1: want '$2', got '$3'"; bad=1; fi
}
begin() {
  step="$out_dir/$1"
  steps=$((steps + 1))
  metric="stopped at step $1"
  echo "== $1"
  mkdir -p "$step"
  oe heartbeat
}

hash_seed=random
bench() { oe exec env "PYTHONHASHSEED=$hash_seed" bench --site "$OSITE" "$@"; }
karat() {
  KARAT_SITES="$sites" KARAT_APPS=var/apps KARAT_DB_MAX_CONNECTIONS=4 KARAT_JOBS_BACKEND=redis RUST_LOG=info \
    "$karat" --site "$KSITE" "$@"
}

# both NAME CODE ARG...: the same command on both sides, with the exit code CODE. Output in <step>/NAME.*.
both() {
  local name="$1" want="$2" orc=0 krc=0
  shift 2
  bench "$@" >"$step/$name.frappe" 2>&1 || orc=$?
  karat "$@" >"$step/$name.karat" 2>"$step/$name.err" || krc=$?
  expect "$name: Frappe exit code" "$want" "$orc"
  expect "$name: Karat exit code" "$want" "$krc"
}
# same HOW NAME: compares the output NAME (`output`, or `dry` for --dry-run).
same() { py "$1" "$step/$2.frappe" "$step/$2.karat" "$step/$2.err" || bad=1; }

snap() { sums "$odb" >"$step/$1-$odb" && sums "$kdb" >"$step/$1-$kdb"; }
# unchanged: no table changed since `snap old`.
unchanged() {
  local db
  snap new || { echo "  DIFF  table checksums cannot be read"; bad=1; return; }
  for db in "$odb" "$kdb"; do
    expect "DB $db unchanged" "" "$(changed "$step/old-$db" "$step/new-$db" | paste -sd,)"
  done
}
# db_same: the tables changed since `snap old`, the schema, and the content of both DBs.
db_same() {
  local db
  snap new || { echo "  DIFF  table checksums cannot be read"; bad=1; return; }
  for db in "$odb" "$kdb"; do changed "$step/old-$db" "$step/new-$db" >"$step/changed-$db"; done
  ok "some tables changed" [ -s "$step/changed-$odb" ]
  py lines "changed tables" "$step/changed-$odb" "$step/changed-$kdb" || bad=1
  ok "schema" "$KARAT_DIFFTEST_BIN" schema --against "$odb" --db "$kdb" --out "$step/schema.log"
  if "$KARAT_DIFFTEST_BIN" dbdiff --oracle-db "$root_url/$odb" --karat-db "$root_url/$kdb" --karat-sites "$sites" \
    >"$step/dbdiff.log" 2>&1; then
    echo "  ok    DB content (dbdiff)"
  else
    echo "  DIFF  DB content (dbdiff):"
    tail -n 60 "$step/dbdiff.log"
    bad=1
  fi
  oe exec cat "sites/$OSITE/site_config.json" >"$step/frappe-config.json"
  py installed "$step/frappe-config.json" "$sites/$KSITE/site_config.json" || bad=1
}
# rows NAME SQL: the query result of both DBs is the same, and not empty.
rows() {
  query "$odb" "$2" >"$step/$1-$odb.txt"
  query "$kdb" "$2" >"$step/$1-$kdb.txt"
  ok "$1 not empty" [ -s "$step/$1-$odb.txt" ]
  py lines "$1" "$step/$1-$odb.txt" "$step/$1-$kdb.txt" || bad=1
}

# run_job STATUS TEXT: runs the daily job of the app in the worker of both sides, then checks its last Scheduled Job
# Log.
run_job() {
  local db name log
  for db in "$odb" "$kdb"; do
    name="$(query "$db" "SELECT name FROM \`tabScheduled Job Type\` WHERE method = '$JOB'")"
    if [ "$db" = "$odb" ]; then
      bench execute frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event \
        --kwargs "{'doc': '{\"name\": \"$name\"}'}" >"$step/job.frappe" 2>&1 || true
      oe exec bench worker --burst --quiet >>"$step/job.frappe" 2>&1 || true
    else
      karat execute frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event \
        --kwargs "{'doc': '{\"name\": \"$name\"}'}" >"$step/job.karat" 2>&1 || true
      karat worker --burst >>"$step/job.karat" 2>&1 || true
    fi
    log="$(query "$db" "SELECT status, IFNULL(details, '') LIKE '%$2%' FROM \`tabScheduled Job Log\`
      WHERE scheduled_job_type = '$name' ORDER BY creation DESC LIMIT 1")"
    expect "daily job $db" "$1 1" "$(tr '\t' ' ' <<<"$log")"
  done
}

reset_both() {
  local db
  for db in "$odb" "$kdb"; do
    "$KARAT_DIFFTEST_BIN" reset-db --target "$db" --pristine "$PRISTINE_DB" >"$step/reset-$db.log" 2>&1 ||
      { tail -n 5 "$step/reset-$db.log"; exit 1; }
  done
  oe redis-restart 0
  flush_karat_redis "$kdb" "$sites"
}

lists() {
  both text 0 list-apps
  same output text
  both json 0 list-apps --format json
  same output json
}

begin 1-list
reset_both
lists

begin 2-install
snap old
both install 0 install-app "$APP"
same output install
db_same
rows patch "SELECT patch, skipped FROM \`tabPatch Log\` WHERE patch LIKE '$APP.%' ORDER BY patch"
rows hash "SELECT name, migration_hash FROM tabDocType WHERE module = 'Karat Demo' ORDER BY name"

begin 3-list-installed
lists

begin 4-again
snap old
both again 0 install-app "$APP"
same output again
both unknown 1 install-app karat_nope
for f in frappe karat; do
  ok "unknown app ($f)" grep -q "^An error occurred while installing karat_nope: " "$step/unknown.$f"
done
unchanged

begin 5-use
snap old
both method 0 execute "$APP.api.hello" --kwargs "{'name': 'x'}"
same output method
both save 0 execute frappe.client.insert --kwargs "{'doc': {'doctype': 'Demo Task', 'title': 'Satu', \
'project': 'Seed Project', 'total_hours': 99, 'items': [{'description': 'a', 'hours': 1.5}, \
{'description': 'b', 'hours': 2}]}}"
run_job Complete ''
rows hours "SELECT title, project, total_hours FROM \`tabDemo Task\`"
rows comment "SELECT content FROM tabComment WHERE reference_doctype = 'Demo Task'"
rows project "SELECT name, status, task_count FROM \`tabDemo Project\`"
db_same

begin 6-dry
# Owned by the site: its own module that uses the app name, and a document that links to a DocType of the app.
at="'2026-12-20 12:00:00.000000'"
for db in "$odb" "$kdb"; do
  query "$db" "INSERT INTO \`tabModule Def\` (name, creation, modified, modified_by, owner, module_name, app_name, custom)
      VALUES ('Modul Situs', $at, $at, 'Administrator', 'Administrator', 'Modul Situs', '$APP', 1);
    INSERT INTO tabToDo (name, creation, modified, modified_by, owner, description, status, reference_type, reference_name)
      VALUES ('s16appcycle', $at, $at, 'Administrator', 'Administrator', 'x', 'Open', 'Demo Project', 'Seed Project')"
done
snap old
both dry 0 uninstall-app "$APP" --dry-run
same dry dry
unchanged

begin 7-uninstall
snap old
# `frappe/installer.py:_delete_doctypes` drops tables in `set()` order, Karat by name (DEV-88 d).
mapfile -t tables < <(query "$odb" "SELECT name FROM tabDocType WHERE module = 'Karat Demo' AND issingle = 0")
hash_seed="$(oe exec env/bin/python -c "$SEED_PY" 1000 "${tables[@]}")" ||
  die "no hash seed found for the step uninstall"
both uninstall 0 uninstall-app "$APP" --yes --no-backup
hash_seed=random
same output uninstall
db_same
rows module "SELECT name, app_name FROM \`tabModule Def\` WHERE name IN ('Modul Situs', 'Karat Demo')"
rows todo "SELECT name, reference_type, reference_name FROM tabToDo WHERE name = 's16appcycle'"
both uninstall-again 0 uninstall-app "$APP" --yes --no-backup
same output uninstall-again

begin 8-job
run_job Failed "App $APP is not installed"

begin 9-forget
reset_both
both install 0 install-app "$APP"
snap old
both forget 0 remove-from-installed-apps "$APP"
same output forget
db_same
rows doctype "SELECT name FROM tabDocType WHERE module = 'Karat Demo' ORDER BY name"
lists

metric="$steps steps, $SECONDS s"
if [ "$bad" = 0 ]; then
  result=ok
  echo "appcycle: PASSED ($out_dir)"
else
  metric+=", differences found"
  echo "appcycle: FAILED ($out_dir)"
  exit 1
fi
