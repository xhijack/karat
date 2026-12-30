#!/usr/bin/env bash
# Round trip test (H10, docs/m3/plan.md M3-D13 item 4, docs/m3/suite.md 2.6): a DB written by Karat passes the oracle's
# `bench migrate` without schema changes, and every document of a DocType whose table changed can be read with
# `get_doc`.
#
#   scripts/roundtrip.sh <db> [--copy]
#
# <db>    a Karat DB in the oracle's MariaDB (127.0.0.1:3320), e.g. karat_difftest after the write/ suite and parallel
#         tests.
# --copy  migrate a copy `<db>_rt<pid>` (dropped afterwards), not the original DB. Without --copy the original DB
#         itself is migrated (the next CI run restores it), so there must be no other connection to that DB: `bench
#         migrate` calls `kill_idle_connections` (connections to the same DB that sleep > 30 seconds). Stop Karat
#         first.
#
# Steps:
#  1. the schema (`information_schema` TABLES, COLUMNS, STATISTICS, and `SHOW CREATE SEQUENCE`) of the source DB is
#     compared with the schema of the oracle DB after the same suite (M5 S2, customize.md H-C5: DDL of scenarios is
#     compared with the DDL of Frappe, not forbidden). DB to compare with: ROUNDTRIP_SCHEMA_BASE (a DB name, or
#     `pristine` = DIFFTEST_PRISTINE_DB), default the DB of the oracle site (`oracle_db_name`; in the CI the difftest
#     stage has just run the same suite on the oracle). The pristine schema is still recorded (`schema-pristine.diff`,
#     informative);
#  2. the tables that changed from pristine (CHECKSUM TABLE) decide which DocTypes are checked;
#  3. a temporary Redis `<tag>-redis` (image redis:7.2, 127.0.0.1:<free port 16380-16389>, M5-D6, --rm). A heartbeat
#     guard as in scripts/oracle-sandbox.sh (M5-D18): the container stops by itself if the content of the guard file is
#     not `run` (the trap deletes it) or its mtime is older than 900 seconds (this script touches it every 60 seconds
#     while it runs), and is then removed by --rm;
#  4. one container `<tag>-migrate` (--rm) from the oracle image (oracle/image.sh) with a temporary sites directory
#     (apps.txt, common_site_config.json, site rt.localhost with its logs/locks/files): first `schema-noop`
#     (customize.md H-C4: `MariaDBTable(dt).validate(); alter()` for all non-Single DocTypes with `frappe.db.sql_ddl`
#     recorded without being executed, transaction rolled back; passes if there is no DDL, that is, the schema of the
#     source DB already equals what Frappe builds from the meta), then `bench --site rt.localhost migrate`, then a
#     Python script with `get_doc` + `as_dict()` (for Version and Deleted Document also `json.loads(data)`; children are
#     read through their parent; transaction rolled back), then `bench execute frappe.client.get` on ROUNDTRIP_EXECUTE
#     if requested, then `chmod -R a+rwX sites` so that the host can delete it. The site's `logs/database.log*` is
#     copied to <log>/database.log;
#  5. the schema after migrate is compared with the one before. The data after migrate is not compared (migrate writes
#     Workspace, Has Role, Tag, etc. again with new hash names).
#
# Network: `--network host` (DB through the published port 127.0.0.1:3320), not the oracle's compose network; the live
# oracle, its sites volume, workers, and Redis are not touched. ROUNDTRIP_NETWORK=compose uses the network
# karat-oracle_default as in the pilot (db:3306).
#
# Env:
#   ROUNDTRIP_STAGE     inserted in the container name (e.g. S04 -> karat-rt-S04-<pid>); default karat-rt-<pid>
#   ROUNDTRIP_LOG_DIR   log directory (default target/roundtrip/<time>); main log roundtrip.log
#   ROUNDTRIP_SITES     Karat sites directory for the DB credentials and encryption_key (default: searched in
#                       var/sites-*)
#   ROUNDTRIP_IMAGE     oracle image (default oracle/image.sh)
#   ROUNDTRIP_TIMEOUT   limit in seconds for migrate (default 900)
#   ROUNDTRIP_SCHEMA_BASE  DB to compare the schema with in step 1 (default the oracle site DB; `pristine` = the
#                       pristine DB)
#   ROUNDTRIP_EXECUTE   file with one argument of `bench execute frappe.client.get --args` per line, e.g. ["User",
#                       "Administrator"]; run after migrate, its output is in <log>/execute.log. Not `frappe.get_doc`:
#                       in v16.63.1 `bench execute` builds the JSON of a Document after `frappe.destroy()` and always
#                       fails (`object is not bound`), also on a `bench new-site` site (commands/utils.py:execute)
# Exit 0 = passed, 1 = schema differs / migrate failed / get_doc failed, 2 = wrong usage or missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

usage() { sed -n '5,6p' "$0" >&2; exit 2; }
[ $# -ge 1 ] || usage
src="$1"
copy=0
case "${2:-}" in
  '') ;;
  --copy) copy=1 ;;
  *) usage ;;
esac
_check_db_name "$src" || exit 2
# G1B-3: without --copy, `bench migrate` writes to the source DB. With --copy the source is only read.
[ "$copy" = 1 ] || _refuse_user_db "$src" || exit 2
oracle_running || { echo "roundtrip: the oracle is not running (its MariaDB is needed): make oracle-up" >&2; exit 2; }

pristine="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
image="${ROUNDTRIP_IMAGE:-$ORACLE_IMAGE}"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
logdir="${ROUNDTRIP_LOG_DIR:-target/roundtrip/$stamp}"
mkdir -p "$logdir"
log="$logdir/roundtrip.log"
tag="karat-rt-${ROUNDTRIP_STAGE:+$ROUNDTRIP_STAGE-}$$"
site=rt.localhost
work="$(mktemp -d "${TMPDIR:-/tmp}/karat-rt.XXXXXX")"
target="$src"
[ "$copy" = 1 ] && target="${src}_rt$$"
exec > >(tee -a "$log") 2>&1

toucher=
cleanup() {
  local rc=$?
  # The temporary Redis stops by itself when the guard file is gone; --rm removes its container.
  [ -z "$toucher" ] || kill "$toucher" 2>/dev/null || true
  rm -f "$work/ctl/alive"
  if [ "$copy" = 1 ] && [ "$target" != "$src" ]; then
    _mariadb_root -e "DROP DATABASE IF EXISTS \`$target\`;" || true
  fi
  rm -rf "$work" 2>/dev/null || echo "roundtrip: $work cannot be deleted (files owned by the container?)" >&2
  exit "$rc"
}
trap cleanup EXIT

db_exists() {
  [ "$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$1'")" = 1 ]
}

# schema_dump DB: the sorted schema without the DB name (TABLES, COLUMNS, STATISTICS; suite.md 2.6 step 2) and the
# sequence definitions.
schema_dump() {
  local seqs s
  _mariadb_root -N -B -e "
    SELECT 'T', TABLE_NAME, TABLE_TYPE, IFNULL(ENGINE, ''), IFNULL(ROW_FORMAT, ''), IFNULL(TABLE_COLLATION, ''),
           IFNULL(CREATE_OPTIONS, ''), TABLE_COMMENT
      FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME;
    SELECT 'C', TABLE_NAME, ORDINAL_POSITION, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '<NULL>'),
           IFNULL(CHARACTER_SET_NAME, ''), IFNULL(COLLATION_NAME, ''), COLUMN_KEY, EXTRA, COLUMN_COMMENT
      FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME, ORDINAL_POSITION;
    SELECT 'I', TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX, COLUMN_NAME, NON_UNIQUE, IFNULL(SUB_PART, ''), INDEX_TYPE
      FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX;"
  seqs="$(_mariadb_root -N -B -e "SELECT TABLE_NAME FROM information_schema.TABLES
    WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE = 'SEQUENCE' ORDER BY TABLE_NAME")"
  s="$(sed 's/.*/SHOW CREATE SEQUENCE `&`;/' <<<"$seqs")"
  [ -z "$seqs" ] || _mariadb_root -N -B -e "$s" "$1"
}

# checksums DB: `<table>\t<checksum>` of every BASE TABLE and SEQUENCE, sorted.
checksums() {
  local list
  list="$(_mariadb_root -N -B -e "SELECT CONCAT('\`', TABLE_SCHEMA, '\`.\`', TABLE_NAME, '\`')
    FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE IN ('BASE TABLE', 'SEQUENCE')
    ORDER BY TABLE_NAME" | paste -sd, -)"
  [ -n "$list" ] || return 0
  _mariadb_root -N -B -e "CHECKSUM TABLE $list" | sed "s/^$1\\.//" | sort
}

# site_json KEY: a string value from the Karat site_config.json whose db_name = $src (empty if there is none).
sites_dir="${ROUNDTRIP_SITES:-}"
if [ -z "$sites_dir" ]; then
  for d in var/sites-* var/sites; do
    f="$d/karat.localhost/site_config.json"
    [ -f "$f" ] && python3 -I -c 'import json,sys; sys.exit(json.load(open(sys.argv[1])).get("db_name") != sys.argv[2])' \
      "$f" "$src" && { sites_dir="$d"; break; }
  done
fi
site_json() {
  [ -n "$sites_dir" ] || return 0
  python3 -I -c 'import json,sys
c={}
for p in sys.argv[1:3]:
    try: c.update(json.load(open(p)))
    except OSError: pass
v=c.get(sys.argv[3]); print(v if isinstance(v,str) else "")' \
    "$sites_dir/common_site_config.json" "$sites_dir/karat.localhost/site_config.json" "$1"
}

execute="${ROUNDTRIP_EXECUTE:-}"
if [ -n "$execute" ] && ! grep -q '[^[:space:]]' "$execute"; then
  echo "roundtrip: ROUNDTRIP_EXECUTE $execute does not exist or is empty" >&2
  exit 2
fi
echo "roundtrip $src$([ "$copy" = 1 ] && echo " (copy $target)") image $image, log $log"
db_exists "$src" || { echo "roundtrip: DB $src does not exist" >&2; exit 2; }
ensure_pristine_db "$pristine" || exit 2

if [ "$copy" = 0 ]; then
  others="$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.PROCESSLIST
    WHERE DB = '$src' AND ID <> CONNECTION_ID()")"
  if [ "$others" != 0 ]; then
    echo "roundtrip: $others other connections to $src (is Karat still running?); stop it first or use --copy" >&2
    exit 2
  fi
fi

mkdir -p "$work/ctl" "$work/sites/$site"/{logs,locks,private/files,public/files}
# H-C5: the schema is compared with the oracle DB after the same suite (default), or with the DB that was asked for.
base="${ROUNDTRIP_SCHEMA_BASE:-}"
[ -n "$base" ] || base="$(oracle_db_name)"
[ "$base" = pristine ] && base="$pristine"
_check_db_name "$base" || exit 2
db_exists "$base" || { echo "roundtrip: DB $base to compare the schema with does not exist" >&2; exit 2; }
schema_dump "$src" >"$logdir/schema-before.tsv"
schema_dump "$base" >"$logdir/schema-base.tsv"
schema_dump "$pristine" >"$logdir/schema-pristine.tsv"
fail=0
if ! diff -u "$logdir/schema-base.tsv" "$logdir/schema-before.tsv" >"$logdir/schema-base.diff"; then
  echo "FAILED: the schema of $src differs from $base (the DDL of Karat is not that of Frappe for the same suite):"
  head -n 40 "$logdir/schema-base.diff"
  fail=1
else
  echo "the schema of $src equals the schema of $base ($(wc -l <"$logdir/schema-before.tsv") lines)"
fi
if ! diff -u "$logdir/schema-pristine.tsv" "$logdir/schema-before.tsv" >"$logdir/schema-pristine.diff"; then
  echo "note: the schema of $src differs from pristine $pristine" \
    "($(grep -c '^[-+][^-+]' "$logdir/schema-pristine.diff") lines; informative)"
fi
checksums "$pristine" >"$logdir/checksum-pristine.tsv"
checksums "$src" >"$logdir/checksum-src.tsv"
# Changed tables: the checksum differs or the table exists on one side only; DocType = the table name without the prefix
# `tab`.
python3 -I - "$logdir/checksum-pristine.tsv" "$logdir/checksum-src.tsv" >"$work/sites/rt_doctypes.txt" <<'PY'
import sys
def load(p):
    out = {}
    for line in open(p, encoding="utf-8"):
        parts = line.rstrip("\n").split("\t")
        if len(parts) >= 2:
            out[parts[0]] = parts[1]
    return out
a, b = load(sys.argv[1]), load(sys.argv[2])
for t in sorted(set(a) | set(b)):
    if a.get(t) != b.get(t):
        print(t[3:] if t.startswith("tab") else t)
PY
echo "tables changed from pristine: $(wc -l <"$work/sites/rt_doctypes.txt")"
cp "$work/sites/rt_doctypes.txt" "$logdir/changed.txt"

if [ "$copy" = 1 ]; then
  echo "copy $src -> $target"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$target\`;
    CREATE DATABASE \`$target\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
  # A pipe inside the container: through two `docker compose exec` on the host, the tail of the dump was lost without an
  # error code (3 of 5 copies while the host was busy, 23 Dec 2026; the cause is not proven yet). The copy is compared
  # with its source.
  "${compose[@]}" exec -T -e MYSQL_PWD="$ORACLE_DB_ROOT_PASSWORD" db bash -c \
    'set -o pipefail; mariadb-dump -uroot --single-transaction --skip-lock-tables "$1" | mariadb -uroot "$2"' - \
    "$src" "$target"
  checksums "$target" | diff "$logdir/checksum-src.tsv" - >"$logdir/copy.diff" || {
    echo "FAILED: copy $target differs from $src ($(wc -l <"$logdir/copy.diff") lines, $logdir/copy.diff)"
    exit 1
  }
fi

# DB credentials: the Karat site user for the original DB; root for the copy (it has no user of its own).
db_user="$(site_json db_user)"
db_password="$(site_json db_password)"
if [ "$copy" = 1 ] || [ -z "$db_user" ]; then
  db_user=root
  db_password="$ORACLE_DB_ROOT_PASSWORD"
fi
enc_key="$(site_json encryption_key)"
if [ -z "$enc_key" ]; then
  enc_key="$("${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
    python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("encryption_key", ""))')"
fi

network=(--network host)
db_host=127.0.0.1
db_port="$ORACLE_DB_PORT"
rhost=127.0.0.1
rbind=127.0.0.1
if [ "${ROUNDTRIP_NETWORK:-host}" = compose ]; then
  network=(--network karat-oracle_default)
  db_host=db
  db_port=3306
  rhost="$tag-redis"
  rbind=0.0.0.0
fi
rport=
for p in $(seq 16380 16389); do
  port_in_use "$p" || { rport="$p"; break; }
done
[ -n "$rport" ] || { echo "roundtrip: no free port 16380-16389 for the temporary Redis" >&2; exit 2; }
[ "${ROUNDTRIP_NETWORK:-host}" = compose ] && rport=6379

printf 'frappe\nkarat_fixtures\n' >"$work/sites/apps.txt"
python3 -I - "$work/sites" "$site" "$db_host" "$db_port" "redis://$rhost:$rport" "$target" "$db_user" \
  "$db_password" "$enc_key" <<'PY'
import json, sys
sites, site, host, port, redis, db, user, pw, key = sys.argv[1:]
common = {"db_host": host, "db_port": int(port), "redis_cache": redis, "redis_queue": redis,
          "redis_socketio": redis, "default_site": site}
conf = {"db_name": db, "db_user": user, "db_password": pw, "db_type": "mariadb", "encryption_key": key}
json.dump(common, open(f"{sites}/common_site_config.json", "w"), indent=1)
json.dump(conf, open(f"{sites}/{site}/site_config.json", "w"), indent=1)
PY
cat >"$work/sites/rt_noop.py" <<'PY'
# schema-noop (customize.md H-C4): the DDL that Frappe would run to make the DB schema equal to the meta
# (frappe/database/mariadb/schema.py: MariaDBTable.alter through frappe/database/mariadb/database.py: updatedb),
# recorded without being executed; transaction rolled back.
import json

import frappe
from frappe.database.mariadb.schema import MariaDBTable

SITES = "/home/frappe/frappe-bench/sites"
frappe.init(site="rt.localhost", sites_path=SITES)
frappe.connect()
ddl, errors, checked = [], [], 0
orig = frappe.db.sql_ddl
try:
    frappe.db.sql_ddl = lambda query, *a, **k: ddl.append([current, " ".join(str(query).split())])
    for current in frappe.get_all("DocType", filters={"issingle": 0, "is_virtual": 0}, pluck="name", order_by="name"):
        try:
            table = MariaDBTable(current)
            if table.is_new():
                ddl.append([current, "CREATE TABLE (table does not exist)"])
                continue
            table.validate()
            table.alter()
            checked += 1
        except Exception as e:  # noqa: BLE001 - every failure is reported
            errors.append([current, repr(e)[:300]])
finally:
    frappe.db.sql_ddl = orig
    frappe.db.rollback()
    frappe.destroy()
print(json.dumps({"noop_checked": checked, "ddl": ddl, "errors": errors}, default=str))
PY
cat >"$work/sites/rt_check.py" <<'PY'
# get_doc of every document of a DocType whose table changed (suite.md 2.6 step 7; child rows whose parent is not a
# DocType are skipped and recorded as `skipped`); transaction rolled back.
import json
import sys

import frappe

SITES = "/home/frappe/frappe-bench/sites"
CAP = 5000
frappe.init(site="rt.localhost", sites_path=SITES)
frappe.connect()
bad, skipped, checked = [], [], 0
try:
    wanted = [l.strip() for l in open(f"{SITES}/rt_doctypes.txt", encoding="utf-8") if l.strip()]
    targets = {}
    for dt in wanted:
        if dt == "Singles":
            for s in frappe.db.sql_list("select distinct doctype from `tabSingles`"):
                if frappe.db.exists("DocType", s):
                    targets.setdefault(s, set()).add(s)
            continue
        if not frappe.db.exists("DocType", dt):
            skipped.append(dt)
            continue
        meta = frappe.get_meta(dt)
        if meta.issingle:
            targets.setdefault(dt, set()).add(dt)
        elif meta.istable:
            for parenttype, parent in frappe.db.sql(f"select distinct parenttype, parent from `tab{dt}`"):
                if not (parenttype and parent):
                    continue
                # Child rows whose parent is not a DocType, e.g. DefaultValue `parenttype = '__default'`
                # (frappe/defaults.py: set_default; written by Frappe itself for user/global defaults): there is no
                # parent document for get_doc (the same as a5_check.py in scripts/acceptance5.sh, handoff-s22, K-M5-61
                # e).
                if not frappe.db.exists("DocType", parenttype):
                    if f"{dt}:{parenttype}" not in skipped:
                        skipped.append(f"{dt}:{parenttype}")
                    continue
                targets.setdefault(parenttype, set()).add(parent)
        else:
            for name in frappe.db.sql_list(f"select name from `tab{dt}` limit {CAP}"):
                targets.setdefault(dt, set()).add(name)
    for dt in sorted(targets):
        for name in sorted(targets[dt], key=str):
            try:
                d = frappe.get_doc(dt, name)
                d.as_dict()
                if dt in ("Version", "Deleted Document") and d.data:
                    json.loads(d.data)
                checked += 1
            except Exception as e:  # noqa: BLE001 - every failure is reported
                bad.append([dt, str(name), repr(e)[:300]])
finally:
    frappe.db.rollback()
    frappe.destroy()
print(json.dumps({"checked": checked, "bad": bad, "skipped": skipped}, default=str))
sys.exit(1 if bad else 0)
PY
# Every line ends with a newline: `read` drops a last line without one.
[ -z "$execute" ] || sed '/^[[:space:]]*$/d; $a\' "$execute" >"$work/sites/rt_execute.txt"
chmod -R a+rwX "$work"
printf run >"$work/ctl/alive"
# Heartbeat guard (M5-D18, the same as scripts/oracle-sandbox.sh): touch the guard file while the script lives.
(
  while [ -e "$work/ctl/alive" ]; do
    touch "$work/ctl/alive" 2>/dev/null || exit 0
    sleep 60
  done
) </dev/null >/dev/null 2>&1 &
toucher=$!

echo "temporary Redis $tag-redis ($rhost:$rport)"
docker run -d --rm --name "$tag-redis" "${network[@]}" -v "$work/ctl:/rt:ro" redis:7.2 sh -c \
  "redis-server --bind $rbind --protected-mode no --port $rport --save '' --appendonly no --daemonize yes && \
   while [ \"\$(cat /rt/alive 2>/dev/null)\" = run ] && \
     [ \$((\$(date +%s) - \$(stat -c %Y /rt/alive))) -le 900 ]; do sleep 5; done" >/dev/null
for _ in $(seq 1 50); do
  docker exec "$tag-redis" redis-cli -p "$rport" ping 2>/dev/null | grep -q PONG && break
  sleep 0.2
done

echo "bench migrate $site ($target) in $tag-migrate"
start=$SECONDS
mrc=0
docker run --rm --name "$tag-migrate" "${network[@]}" -v "$work/sites:/home/frappe/frappe-bench/sites" \
  --entrypoint bash "$image" -c "
    cd /home/frappe/frappe-bench
    rc=0
    echo '--- schema-noop'
    (cd sites && timeout 600 /home/frappe/frappe-bench/env/bin/python rt_noop.py) || echo 'schema-noop rc failed'
    timeout ${ROUNDTRIP_TIMEOUT:-900} bench --site $site migrate || rc=1
    if [ \$rc = 0 ]; then
      echo '--- get_doc'
      (cd sites && timeout 600 /home/frappe/frappe-bench/env/bin/python rt_check.py) || rc=3
    fi
    if [ \$rc = 0 ] && [ -f sites/rt_execute.txt ]; then
      echo '--- execute'
      while IFS= read -r args <&3; do
        bench --site $site execute frappe.client.get --args \"\$args\" >>sites/rt_execute.log ||
          { echo \"execute failed: \$args\"; rc=4; }
      done 3<sites/rt_execute.txt
    fi
    # Files made by the container (container uid) are opened up for the host; files of the host already have a+rwX.
    find sites -user \"\$(id -u)\" -exec chmod a+rwX {} +
    exit \$rc" >"$logdir/migrate.log" 2>&1 || mrc=$?
echo "container finished rc=$mrc ($((SECONDS - start)) s, log $logdir/migrate.log)"
logs=("$work/sites/$site/logs"/database.log*)
[ ! -e "${logs[0]}" ] || cat "${logs[@]}" >"$logdir/database.log"
[ ! -e "$work/sites/rt_execute.log" ] || cp "$work/sites/rt_execute.log" "$logdir/execute.log"
grep -E '^\{"checked"' "$logdir/migrate.log" | tail -n 1 >"$logdir/get_doc.json" || true
grep -E '^\{"noop_checked"' "$logdir/migrate.log" | tail -n 1 >"$logdir/schema-noop.json" || true
# H-C4: passes if schema-noop ran for all DocTypes without DDL and without errors.
if python3 -I -c 'import json,sys
d = json.load(open(sys.argv[1]))
sys.exit(0 if d["noop_checked"] > 0 and not d["ddl"] and not d["errors"] else 1)' "$logdir/schema-noop.json" 2>/dev/null; then
  echo "schema-noop: $(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["noop_checked"])' \
    "$logdir/schema-noop.json") DocTypes without DDL"
else
  echo "FAILED: schema-noop: $(head -c 2000 "$logdir/schema-noop.json" 2>/dev/null || echo 'no output')"
  fail=1
fi
case "$mrc" in
  0) echo "get_doc: $(cat "$logdir/get_doc.json")" ;;
  3) echo "FAILED: get_doc: $(cat "$logdir/get_doc.json")"; fail=1 ;;
  4) echo "FAILED: bench execute frappe.client.get:"; grep '^execute failed' "$logdir/migrate.log"; fail=1 ;;
  *) echo "FAILED: bench migrate (rc=$mrc):"; tail -n 30 "$logdir/migrate.log"; fail=1 ;;
esac

if [ -n "$execute" ]; then
  # One output line per document; `bench execute` does not print an empty document.
  asked="$(wc -l <"$work/sites/rt_execute.txt")"
  printed="$(cat "$logdir/execute.log" 2>/dev/null | wc -l)"
  echo "bench execute frappe.client.get: $printed of $asked documents"
  [ "$printed" = "$asked" ] || { echo "FAILED: output of bench execute is missing"; fail=1; }
fi

schema_dump "$target" >"$logdir/schema-after.tsv"
if ! diff -u "$logdir/schema-before.tsv" "$logdir/schema-after.tsv" >"$logdir/schema-migrate.diff"; then
  echo "FAILED: the schema was changed by bench migrate:"
  head -n 40 "$logdir/schema-migrate.diff"
  fail=1
else
  echo "schema before = after migrate ($(wc -l <"$logdir/schema-after.tsv") lines)"
fi

if [ "$fail" = 0 ]; then echo "roundtrip $src: PASSED"; else echo "roundtrip $src: FAILED"; fi
exit "$fail"
