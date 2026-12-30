#!/usr/bin/env bash
# Acceptance 5 M5 (SPEC.md:562; docs/m5/plan.md M5-D2 item 5 and section 3.2 S22; docs/m5/cli.md 7.4): backup and
# restore in both directions between the real Frappe (the pinned oracle image in an ephemeral oracle,
# scripts/oracle-sandbox.sh) and Karat, automatic.
#
#   scripts/acceptance5.sh [--ci]
#
# --ci   fixed CI ports and DBs (M6-D6): Karat 20094, OE HTTP 20095, OE Redis 20096, DB karat_citest_a5{k,o,b},
#        SANDBOX_STAGE=ci2 (OE-2; OE-1 = ci1 belongs to self-check O9, plan M6 2.2). Without --ci these are required: A5_STAGE
#        (s22, g4, r41, v41, ...), A5_DB (DB prefix of the stage, e.g. karat_m6s22), A5_KARAT_PORT (203NN/204NN/205NN/206NN/201NN),
#        A5_OE_HTTP_PORT (207NN), A5_OE_REDIS_PORT (208NN); oracle-sandbox.sh checks the OE ports against the stage.
#        OE slot: taken by the script itself, or the slot that the caller already holds through SANDBOX_SLOT_TOKEN (ci.sh full).
#
# DBs (oracle MariaDB server 127.0.0.1:3320; the live oracle, its DB, its sites volume and its Redis are not touched):
#   <prefix>_a5o  DB of the OE site `oracle.localhost` (SANDBOX_DB): pristine v5 from the snapshot (oracle-sandbox.sh serve), then
#                 `bench restore` of the OE's own backup (direction 1), then `bench restore` of the Karat backup (direction 2);
#   <prefix>_a5k  DB of the Karat site `karat.localhost` (its own sites directory): `karat restore` of the OE backup, then written by Karat;
#   <prefix>_a5b  DB of the OE site `a5b.localhost`: `bench restore` of the backup that `bench backup` makes of <prefix>_a5k (direction 2).
# No other DB is touched: karat_citest and the DBs of other stages are neither read nor written.
#
# Steps (cli.md 7.4, plan M5-D2 item 5):
#  1. OE `serve` (DB _a5o from the snapshot, site files from fixtures/files.tar), `bench backup --with-files`.
#  2. Oracle -> Karat: `karat restore` of that backup into _a5k (with files) and, concurrently, `bench restore` of the
#     same backup into _a5o on the OE (without --force, stdin /dev/null: no prompt). Compared: CHECKSUM TABLE of all
#     tables except tabSingles is the same, tabSingles is the same except System Settings
#     `enable_scheduler`/`modified`/`modified_by` (rewritten by `toggle_scheduler` in every restore, cli.md 3.3 item
#     5.7), `karat-difftest schema --against` and `karat-difftest dbdiff` (full dbdiff, H6) _a5o vs _a5k, file manifest
#     Karat = OE = fixtures/files-v4.sha256. `karat serve` on _a5k: login of Administrator with the old password,
#     `getdoc` of a document with Custom Fields (kt5-customized-1), `get_password` of an encrypted field (KT Types
#     ktt-001) equals the answer of the OE, the token of `user_limited`, download of /private/files/kt4-private.txt
#     (sha256 = fixtures/files-v4.sha256).
#  3. Karat writes through HTTP: `save_customization` +1 Custom Field (KT Customize), a hash-named document with a value
#     for that field, a User with a password (login of that User), upload of an attached private file. The `karat serve`
#     log has no `Karat M1:` line (H5).
#  4. Karat -> oracle: `karat backup --with-files` of _a5k and `bench backup` of the OE on the same DB (OE site
#     `a5k.localhost`); the metadata headers of the three dumps are the same
#     (`version = <frappe version of the image>`). Concurrently: `bench restore` of the Karat backup (with files) into
#     _a5o and `bench restore` of the bench backup into _a5b, both without a prompt. Compared: _a5o vs _a5b and _a5k vs
#     _a5o (CHECKSUM + the tabSingles rule), schema and dbdiff _a5o vs _a5b, file manifest Karat = OE (includes the
#     uploaded file). Then `bench migrate` on _a5o without schema changes, and `get_doc` + `as_dict()` of all documents
#     of the DocTypes whose table Karat changed (logic of rt_check.py in scripts/roundtrip.sh) plus the documents Karat
#     wrote, `check_password` of the new User, the content of the uploaded file (sha256), and the custom field in the
#     meta.
#  5. Negative tests (cli.md 3.7), `karat restore` into _a5k and `bench restore` into _a5b: a partial backup, the header
#     `version = 16.99.0`, a file without `__Auth`; each exits 1 with the upstream message and the target DB does not
#     change (same CHECKSUM).
#  6. Cleanup (also on failure, trap EXIT; the pattern of `backup_restore::round_trip_db`): `karat serve` is stopped,
#     `oracle-sandbox.sh down --drop` (DB _a5o, its user, the OE work directory), the DBs _a5k/_a5b and all MariaDB
#     users of the same name on any host, the Karat Redis keys `<_a5k>|*`, the Karat work directory. Leftovers of an
#     interrupted run are cleaned at the start in the same way. A5_KEEP=1 leaves everything for inspection (clean up by
#     hand).
#
# scripts/report/ci-stats.py reads the last line `acceptance:5<TAB><ok|FAILED><TAB><metric>` through
# scripts/ci-acceptance-map.tsv (CI stage `backup-rt`, O8). This stage does not hold the oracle window:
# `karat-difftest dbdiff` only compares the two test DBs above, so the shared lock of the live oracle (M4-D21 a) is
# pointed to a file in the work directory (KARAT_ORACLE_LOCK), so that it does not wait for the exclusive window of a
# difftest stage that runs concurrently.
#
# Other env: A5_LOG_DIR (default target/a5/<stage>-<time>, main log acceptance5.log), A5_KARAT_SITES (Karat sites
# directory that is the source of the fixture encryption_key; default var/sites-<A5_DB> or, for --ci,
# KARAT_CI_SITES_DIR/var/sites-citest; if missing it is read from the live oracle without copying files, like
# scripts/karat-env.sh), KARAT_NO_BUILD=1 (use the existing target/debug/karat and karat-difftest). Exit 0 = passed, 1 =
# failed, 2 = wrong usage or a prerequisite is missing, 3 = no OE slot (scripts/res-lock.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="$PWD"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "acceptance5: $*" >&2
  exit 2
}
usage() { sed -n '6,6p' "$0" >&2; exit 2; }

ci=0
case "${1:-}" in
  '') ;;
  --ci) ci=1 ;;
  *) usage ;;
esac
if [ "$ci" = 1 ]; then
  STAGE=ci2
  BASE=karat_citest
  KPORT=20094
  OE_HTTP=20095
  OE_REDIS=20096
  src_sites="${A5_KARAT_SITES:-${KARAT_CI_SITES_DIR:-var/sites-citest}}"
else
  STAGE="${A5_STAGE:-}"
  BASE="${A5_DB:-}"
  KPORT="${A5_KARAT_PORT:-}"
  OE_HTTP="${A5_OE_HTTP_PORT:-}"
  OE_REDIS="${A5_OE_REDIS_PORT:-}"
  [[ "$STAGE" =~ ^(s[0-9]{2}|g[1-5]|g[1-5]-fix(-[a-z])?|r[0-9]{2}|v[0-9]{2})$ ]] ||
    die "invalid A5_STAGE: '$STAGE' (sNN, g<n>, g<n>-fix[-x], rNN, vNN; CI: --ci)"
  [[ "$BASE" =~ ^karat_m6(s|g|r|v)[0-9]{2}$ ]] || die "invalid A5_DB: '$BASE' (karat_m6<s|g|r|v>NN, M6-D6)"
  [[ "$KPORT" =~ ^20[13-6][0-9]{2}$ ]] ||
    die "A5_KARAT_PORT is outside the Karat ports of M6-D6 (203NN-206NN, verifier 201NN): '$KPORT'"
  [[ "$OE_HTTP" =~ ^207[0-9]{2}$ ]] || die "A5_OE_HTTP_PORT is outside 207NN: '$OE_HTTP'"
  [[ "$OE_REDIS" =~ ^208[0-9]{2}$ ]] || die "A5_OE_REDIS_PORT is outside 208NN: '$OE_REDIS'"
  src_sites="${A5_KARAT_SITES:-var/sites-$BASE}"
fi
DB_K="${BASE}_a5k"
DB_O="${BASE}_a5o"
DB_B="${BASE}_a5b"
for d in "$DB_K" "$DB_O" "$DB_B"; do _check_db_name "$d" || exit 2; done
SITE_K=karat.localhost
SITE_O=oracle.localhost
BENCH=/home/frappe/frappe-bench
ROOT_PW="$ORACLE_DB_ROOT_PASSWORD"
ADMIN_URL="mysql://root:${ROOT_PW}@127.0.0.1:${ORACLE_DB_PORT}"
A5W="$REPO/target/a5/$STAGE-work"
KS="$A5W/sites"
OEW="$REPO/target/oe/$STAGE"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
LOG="${A5_LOG_DIR:-target/a5/$STAGE-$stamp}"
mkdir -p "$LOG"
LOG="$(cd "$LOG" && pwd)"
exec > >(tee -a "$LOG/acceptance5.log") 2>&1

export SANDBOX_STAGE="$STAGE" SANDBOX_DB="$DB_O" SANDBOX_HTTP_PORT="$OE_HTTP" SANDBOX_REDIS_PORT="$OE_REDIS" \
  SANDBOX_KARAT_SITES="$KS" SANDBOX_GUNICORN_WORKERS=1 SANDBOX_GUNICORN_THREADS=2
unset SANDBOX_SOCKETIO_PORT SANDBOX_WORK
sb() { scripts/oracle-sandbox.sh "$@"; }

t_start=$SECONDS
fail=0
failed() {
  echo "FAILED: $*"
  fail=1
}
step() { echo "=== [$((SECONDS - t_start)) s] $*"; }

# --- Prerequisites --------------------------------------------------------------------------------------------------
oracle_running || die "the oracle is not running (MariaDB 127.0.0.1:3320 is needed): make oracle-up"
[ -d var/assets ] && [ -d var/apps ] || die "var/assets or var/apps does not exist: run scripts/karat-env.sh first"
for b in tar gzip zcat sha256sum curl python3; do command -v "$b" >/dev/null || die "$b not found"; done
command -v mariadb-dump >/dev/null || command -v mysqldump >/dev/null || die "mariadb-dump/mysqldump not found (D-CLI-1)"
port_in_use "$KPORT" && die "Karat port 127.0.0.1:$KPORT is already in use"
if [ "${KARAT_NO_BUILD:-0}" != 1 ]; then
  cargo build -q -p karat-cli -p karat-difftest
fi
KARAT="$REPO/target/debug/karat"
DIFFTEST="$REPO/target/debug/karat-difftest"
[ -x "$KARAT" ] && [ -x "$DIFFTEST" ] || die "target/debug/karat or karat-difftest does not exist"
ensure_karat_redis || die "the Karat Redis 127.0.0.1:6320 is not available"

# The fixture encryption_key (`__Auth` in the snapshot is encrypted with this key): the config of the source Karat, or
# read from the live oracle like scripts/karat-env.sh (read only, its files are not copied).
enc_key=
if [ -f "$src_sites/karat.localhost/site_config.json" ]; then
  enc_key="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get("encryption_key") or "")' \
    "$src_sites/karat.localhost/site_config.json")"
fi
if [ -z "$enc_key" ]; then
  enc_key="$("${compose[@]}" exec -T backend cat "$ORACLE_SITE_DIR/site_config.json" |
    python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("encryption_key") or "")')"
fi
case "$enc_key" in
  '' | *[!A-Za-z0-9_=+/-]*) die "fixture encryption_key not found or not in base64 form" ;;
esac

# --- Cleanup --------------------------------------------------------------------------------------------------------
# drop_a5_dbs: the DBs _a5k and _a5b with all MariaDB users of the same name on any host (`karat restore` and
# `bench restore` create `<db>`@'%' and `<db>`@<host of the root connection>, cli.md 3.3 item 5.3). _a5o belongs to
# `down --drop`.
drop_a5_dbs() {
  local users
  users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
    FROM mysql.user WHERE User IN ('$DB_K', '$DB_B')")" || return 1
  _mariadb_root -e "SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`$DB_K\`;
    DROP DATABASE IF EXISTS \`$DB_B\`; $users"
}
toucher=
cleanup() {
  local rc=$?
  set +e
  stop_karat
  [ -z "$toucher" ] || kill "$toucher" 2>/dev/null
  if [ "${A5_KEEP:-0}" = 1 ]; then
    echo "A5_KEEP=1: OE of stage $STAGE, DBs $DB_K/$DB_O/$DB_B, and $A5W are kept (clean up by hand:" \
      "SANDBOX_STAGE=$STAGE scripts/oracle-sandbox.sh down --drop, then run this script once more)"
  else
    sb down --drop
    drop_a5_dbs
    flush_karat_redis "$DB_K" >/dev/null
    rm -rf "$A5W"
    echo "cleaned: OE of stage $STAGE, DBs $DB_K/$DB_O/$DB_B and their users, Redis $DB_K|*, $A5W"
  fi
  exit "$rc"
}
trap cleanup EXIT

step "acceptance 5 stage $STAGE: Karat :$KPORT, OE :$OE_HTTP (Redis :$OE_REDIS), DB $DB_K/$DB_O/$DB_B, log $LOG"
# Leftovers of an interrupted run: the OE of this stage (state exists, containers killed by the heartbeat guard or still
# alive) and the test DBs.
if [ -f "$OEW/state" ] || [ -d "$OEW/ctl" ]; then
  sb down --drop || die "leftover OE of stage $STAGE cannot be cleaned up"
fi
drop_a5_dbs
flush_karat_redis "$DB_K" >/dev/null
rm -rf "$A5W"
mkdir -p "$KS/$SITE_K"

# Karat's own sites directory: DB _a5k with a non-root user with a random password (created by `karat restore`).
k_pass="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
python3 -I - "$KS" "$SITE_K" "$DB_K" "$k_pass" "$enc_key" <<'PY'
import json, sys
sites, site, db, pw, key = sys.argv[1:]
common = {"db_host": "127.0.0.1", "db_port": 3320, "default_site": site, "redis_cache": "redis://127.0.0.1:6320",
          "redis_queue": "redis://127.0.0.1:6320"}
conf = {"db_name": db, "db_password": pw, "db_type": "mariadb", "db_user": db, "developer_mode": 0,
        "encryption_key": key}
json.dump(common, open(f"{sites}/common_site_config.json", "w"), indent=1)
json.dump(conf, open(f"{sites}/{site}/site_config.json", "w"), indent=1)
PY

# --- Comparison functions -------------------------------------------------------------------------------------------
# checksums DB: `<table>\t<checksum>` of every BASE TABLE and SEQUENCE, sorted (scripts/roundtrip.sh).
checksums() {
  local list
  list="$(_mariadb_root -N -B -e "SELECT CONCAT('\`', TABLE_SCHEMA, '\`.\`', TABLE_NAME, '\`')
    FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE IN ('BASE TABLE', 'SEQUENCE')
    ORDER BY TABLE_NAME" | paste -sd, -)"
  [ -n "$list" ] || return 0
  _mariadb_root -N -B -e "CHECKSUM TABLE $list" | sed "s/^$1\\.//" | LC_ALL=C sort
}
# singles DB: tabSingles without the rows that `toggle_scheduler` rewrites in every restore.
singles() {
  _mariadb_root -N -B "$1" -e "SELECT doctype, field, IFNULL(value, '<NULL>') FROM tabSingles
    WHERE NOT (doctype = 'System Settings' AND field IN ('enable_scheduler', 'modified', 'modified_by'))
    ORDER BY doctype, field"
}
# same_content LABEL DB_A DB_B: the CHECKSUM of all tables except tabSingles is the same, and tabSingles is the same by
# the rule above.
same_content() {
  local label="$1" a="$2" b="$3" n
  checksums "$a" >"$LOG/checksum-$a.tsv"
  checksums "$b" >"$LOG/checksum-$b.tsv"
  n="$(wc -l <"$LOG/checksum-$a.tsv")"
  if diff -u <(grep -v '^tabSingles	' "$LOG/checksum-$a.tsv") <(grep -v '^tabSingles	' "$LOG/checksum-$b.tsv") \
    >"$LOG/checksum-$label.diff"; then
    echo "$label: CHECKSUM of $n tables equal except tabSingles ($a vs $b)"
  else
    failed "$label: CHECKSUM $a vs $b differs ($LOG/checksum-$label.diff):"
    head -n 20 "$LOG/checksum-$label.diff"
  fi
  if diff -u <(singles "$a") <(singles "$b") >"$LOG/singles-$label.diff"; then
    echo "$label: tabSingles equal except System Settings enable_scheduler/modified/modified_by"
  else
    failed "$label: tabSingles $a vs $b differs ($LOG/singles-$label.diff):"
    head -n 20 "$LOG/singles-$label.diff"
  fi
}
# schema_dbdiff LABEL DB_ORACLE DB_KARAT: `karat-difftest schema --against` and the full dbdiff (H6). Both DBs hold data
# of the site oracle.localhost, so the normalization host is the same on both sides.
schema_dbdiff() {
  local label="$1" a="$2" b="$3"
  if "$DIFFTEST" schema --admin-db "$ADMIN_URL/$a" --db "$b" --against "$a" --out "$LOG/schema-$label.diff"; then
    echo "$label: schema $b = $a"
  else
    failed "$label: schema $b differs from $a ($LOG/schema-$label.diff):"
    head -n 20 "$LOG/schema-$label.diff"
  fi
  if KARAT_ORACLE_LOCK="$A5W/oracle.lock" DIFFTEST_ENCRYPTION_KEY="$enc_key" "$DIFFTEST" dbdiff \
    --oracle-db "$ADMIN_URL/$a" --karat-db "$ADMIN_URL/$b" --oracle-host "$SITE_O" --karat-host "$SITE_O" \
    >"$LOG/dbdiff-$label.txt" 2>&1; then
    echo "$label: full dbdiff $a vs $b equal ($(tail -n 1 "$LOG/dbdiff-$label.txt"))"
  else
    failed "$label: full dbdiff $a vs $b ($LOG/dbdiff-$label.txt):"
    tail -n 30 "$LOG/dbdiff-$label.txt"
  fi
}
# oe_manifest SITE: sha256 of the OE site files, computed in the container (the host may not be able to read files from
# the container's tar).
oe_manifest() {
  sb exec sh -c "$_FILES_MANIFEST_SH" sh "sites/$1" </dev/null
}
# prepare_oe_dirs SITE: public/private of the OE site are created again from inside the container (owned by the
# container uid), so that the `tar xvf --strip 2` of `bench restore --with-*-files` can set directory times (pitfall in
# handoff S21 section 2: a directory owned by the host -> `Cannot utime: Operation not permitted`, exit 2 after the DB
# is replaced).
prepare_oe_dirs() {
  sb exec bash -c "cd sites/$1 && for d in public private; do mkdir -p \$d && mv \$d \$d.h && mkdir -p \$d &&
    cp -r \$d.h/. \$d/ && rm -rf \$d.h; done" </dev/null
}
# make_oe_site SITE DB PASS: an extra OE site directory (its own site_config.json, never a copy of the oracle config).
make_oe_site() {
  mkdir -p "$OEW/sites/$1"/{logs,locks,private/backups,private/files,public/files}
  python3 -I - "$OEW/sites/$1/site_config.json" "$2" "$3" "$enc_key" <<'PY'
import json, sys
path, db, pw, key = sys.argv[1:]
json.dump({"db_name": db, "db_password": pw, "db_type": "mariadb", "db_user": db, "developer_mode": 0,
           "encryption_key": key, "installed_apps": ["frappe", "karat_fixtures"]}, open(path, "w"), indent=1)
PY
  chmod -R a+rwX "$OEW/sites/$1"
}
# newest DIR PATTERN [EXCEPT]: the newest file in DIR that matches the glob PATTERN and does not match the glob EXCEPT.
newest() {
  local f
  f="$(cd "$1" && find . -maxdepth 1 -type f -name "$2" ! -name "${3:-/}" -printf '%T@ %f\n' | sort -n | tail -n 1 |
    cut -d' ' -f2-)"
  [ -n "$f" ] || return 1
  printf '%s/%s\n' "$1" "$f"
}
# meta_header GZ: the metadata block of the dump header (`begin frappe metadata` .. `end frappe metadata`).
meta_header() {
  { zcat "$1" 2>/dev/null || true; } | head -n 12 | sed -n '/begin frappe metadata/,/end frappe metadata/p'
}

# --- 1. OE and the backup of the real Frappe ------------------------------------------------------------------------
step "1. OE serve ($DB_O from the snapshot) and bench backup --with-files"
sb serve >"$LOG/oe-serve.env"
(
  while sleep 60; do sb heartbeat >/dev/null 2>&1 || exit 0; done
) </dev/null >/dev/null 2>&1 &
toucher=$!
sb backup --with-files >"$LOG/oe-backup.log" 2>&1 || { tail -n 20 "$LOG/oe-backup.log"; exit 1; }
# The directory itself belongs to the host (scripts/oracle-sandbox.sh: prepare_sites, K-M6-143), so only the files that
# the container made can be opened from inside it.
sb exec sh -c "find sites/$SITE_O/private/backups -mindepth 1 -user \"\$(id -u)\" -exec chmod a+rX {} +" </dev/null
obk="$OEW/sites/$SITE_O/private/backups"
o_db="$(newest "$obk" '*-database.sql.gz')" || { echo "FAILED: no OE dump in $obk"; exit 1; }
o_pub="$(newest "$obk" '*-files.tar' '*-private-files.tar')"
o_priv="$(newest "$obk" '*-private-files.tar')"
echo "backup OE: $(basename "$o_db"), $(basename "$o_pub"), $(basename "$o_priv")"
meta_header "$o_db" >"$LOG/header-oe.txt"
grep -q '^-- version = ' "$LOG/header-oe.txt" ||
  failed "OE dump header without the version metadata block: $(cat "$LOG/header-oe.txt")"
frappe_ver="$(sed -n 's/^-- version = //p' "$LOG/header-oe.txt")"

# --- 2. Oracle -> Karat ---------------------------------------------------------------------------------------------
step "2. oracle -> Karat: karat restore into $DB_K || bench restore into $DB_O"
prepare_oe_dirs "$SITE_O"
rel() { printf '%s/sites/%s\n' "$BENCH" "${1#"$OEW/sites/"}"; }
"$KARAT" --sites "$KS" --site "$SITE_K" --verbose restore "$o_db" --with-public-files "$o_pub" \
  --with-private-files "$o_priv" --db-root-password "$ROOT_PW" </dev/null >"$LOG/karat-restore.log" 2>&1 &
pk=$!
sb exec bench --site "$SITE_O" --verbose restore "$(rel "$o_db")" --with-public-files "$(rel "$o_pub")" \
  --with-private-files "$(rel "$o_priv")" --db-root-username root --db-root-password "$ROOT_PW" \
  </dev/null >"$LOG/oe-restore-1.log" 2>&1 &
po=$!
rk=0
ro=0
wait "$pk" || rk=$?
wait "$po" || ro=$?
[ "$rk" = 0 ] || { echo "FAILED: karat restore rc=$rk"; tail -n 20 "$LOG/karat-restore.log"; exit 1; }
[ "$ro" = 0 ] || { echo "FAILED: bench restore OE rc=$ro"; tail -n 20 "$LOG/oe-restore-1.log"; exit 1; }
grep -q "^Site $SITE_K has been restored with files$" "$LOG/karat-restore.log" ||
  failed "karat restore output without 'Site $SITE_K has been restored with files'"
grep -q "Site $SITE_O has been restored with files" "$LOG/oe-restore-1.log" ||
  failed "bench restore output without 'Site $SITE_O has been restored with files'"
if grep -q '\[y/N\]' "$LOG/oe-restore-1.log" "$LOG/karat-restore.log"; then failed "restore shows a prompt"; fi
same_content oracle-karat "$DB_O" "$DB_K"
schema_dbdiff oracle-karat "$DB_O" "$DB_K"
files_manifest "$KS/$SITE_K" >"$LOG/files-karat-1.txt"
oe_manifest "$SITE_O" >"$LOG/files-oe-1.txt"
if diff -u fixtures/files-v4.sha256 "$LOG/files-karat-1.txt" && diff -u "$LOG/files-karat-1.txt" "$LOG/files-oe-1.txt"; then
  echo "files: manifest Karat = OE = fixtures/files-v4.sha256 ($(wc -l <"$LOG/files-karat-1.txt") files)"
else
  failed "files: manifests of Karat/OE/fixture differ"
fi
checksums "$DB_K" >"$LOG/checksum-k-restored.tsv"

step "2b. karat serve on $DB_K: login, getdoc Custom Field, get_password, token, private file"
cat >"$A5W/a5_http.py" <<'PY'
# HTTP client of acceptance 5 (stdlib only). `read`: checks of the services that Karat reads (get_password is compared
# with the OE); `write`: the Karat writes of the direction Karat -> oracle, their summary (JSON) to stdout.
import hashlib
import json
import sys
import urllib.error
import urllib.parse
import urllib.request
import uuid


class Site:
    def __init__(self, base, host):
        self.base, self.host, self.sid = base, host, None

    def req(self, method, path, form=None, body=None, ctype=None, headers=None):
        h = {"Host": self.host, "Accept": "application/json"}
        if self.sid:
            h["Cookie"] = f"sid={self.sid}"
        h.update(headers or {})
        if form is not None:
            body = urllib.parse.urlencode(form).encode()
            ctype = "application/x-www-form-urlencoded"
        if ctype:
            h["Content-Type"] = ctype
        r = urllib.request.Request(self.base + path.replace(" ", "%20"), data=body, method=method, headers=h)
        try:
            with urllib.request.urlopen(r, timeout=120) as resp:
                status, data, hdrs = resp.status, resp.read(), resp.headers
        except urllib.error.HTTPError as e:
            status, data, hdrs = e.code, e.read(), e.headers
        for c in hdrs.get_all("Set-Cookie") or []:
            if c.startswith("sid="):
                self.sid = c.split(";", 1)[0][4:]
        return status, data

    def json(self, method, path, want=200, **kw):
        status, data = self.req(method, path, **kw)
        if status != want:
            raise SystemExit(f"FAILED: {method} {path}: status {status} (want {want}): {data[:600]!r}")
        return json.loads(data) if data else {}

    def login(self, usr, pwd):
        self.sid = None
        out = self.json("POST", "/api/method/login", form={"usr": usr, "pwd": pwd})
        if not self.sid or self.sid == "Guest":
            raise SystemExit(f"FAILED: login {usr}: no sid cookie ({out})")
        return out


def q(params):
    return "?" + urllib.parse.urlencode(params)


def cmd_read(kurl, ourl, fixture_sha):
    k, o = Site(kurl, "karat.localhost"), Site(ourl, "oracle.localhost")
    print("login Administrator (old password):", k.login("Administrator", "admin").get("message"))
    o.login("Administrator", "admin")
    doc = k.json("GET", "/api/method/frappe.desk.form.load.getdoc" + q({"doctype": "KT Customized",
                                                                       "name": "kt5-customized-1"}))["docs"][0]
    miss = [f for f in ("custom_note", "custom_score", "custom_grade") if f not in doc]
    if doc.get("name") != "kt5-customized-1" or miss:
        raise SystemExit(f"FAILED: getdoc KT Customized kt5-customized-1 without custom fields {miss}: {doc}")
    print("getdoc kt5-customized-1: custom_note =", json.dumps(doc["custom_note"]), "custom_score =",
          doc["custom_score"], "custom_grade =", json.dumps(doc["custom_grade"]))
    path = "/api/method/frappe.client.get_password" + q({"doctype": "KT Types", "name": "ktt-001",
                                                         "fieldname": "password"})
    kp, op = k.json("GET", path)["message"], o.json("GET", path)["message"]
    if not kp or kp != op:
        raise SystemExit(f"FAILED: get_password KT Types ktt-001: Karat {kp!r}, OE {op!r}")
    print("get_password KT Types ktt-001: equal to the OE (", len(kp), "characters )")
    t = Site(kurl, "karat.localhost")
    who = t.json("GET", "/api/method/frappe.auth.get_logged_user",
                 headers={"Authorization": "token ktlimitedkey001:ktlimitedsec001"})["message"]
    if who != "user_limited@example.com":
        raise SystemExit(f"FAILED: token user_limited: {who!r}")
    print("token user_limited: get_logged_user =", who)
    status, data = k.req("GET", "/private/files/kt4-private.txt")
    sha = hashlib.sha256(data).hexdigest()
    if status != 200 or sha != fixture_sha:
        raise SystemExit(f"FAILED: /private/files/kt4-private.txt status {status} sha256 {sha} (want {fixture_sha})")
    print("download /private/files/kt4-private.txt: sha256 matches fixtures/files-v4.sha256")


def cmd_write(kurl, uniq):
    k = Site(kurl, "karat.localhost")
    k.login("Administrator", "admin")
    origin = {"Origin": "http://karat.localhost"}
    fetched = k.json("POST", "/api/method/run_doc_method", headers=origin, form={
        "method": "fetch_to_customize",
        "docs": json.dumps({"name": "Customize Form", "doctype": "Customize Form", "__unsaved": 1,
                            "doc_type": "KT Customize"})})
    cf = fetched["docs"][0]
    label = f"A5 Catatan {uniq}"
    fieldname = "custom_" + label.lower().replace(" ", "_")
    cf["fields"].append({"doctype": "Customize Form Field", "__islocal": 1, "__unsaved": 1, "fieldtype": "Data",
                         "label": label, "is_custom_field": 1, "parent": "Customize Form", "parentfield": "fields",
                         "parenttype": "Customize Form", "idx": len(cf["fields"]) + 1})
    cf["__unsaved"] = 1
    k.json("POST", "/api/method/run_doc_method", headers=origin,
           form={"method": "save_customization", "docs": json.dumps(cf)})
    cfield = k.json("GET", "/api/resource/Custom Field/" + urllib.parse.quote(f"KT Customize-{fieldname}"))["data"]
    print("save_customization: Custom Field", cfield["name"], cfield["fieldtype"])
    value = f"nilai a5 {uniq}"
    d = k.json("POST", "/api/resource/KT Customize", headers=origin,
               body=json.dumps({"title": f"a5-{uniq}", fieldname: value}).encode(), ctype="application/json")["data"]
    got = k.json("GET", "/api/method/frappe.desk.form.load.getdoc" + q({"doctype": "KT Customize",
                                                                       "name": d["name"]}))["docs"][0]
    if got.get(fieldname) != value:
        raise SystemExit(f"FAILED: getdoc KT Customize {d['name']}: {fieldname} = {got.get(fieldname)!r}")
    print("hash-named document KT Customize", d["name"], fieldname, "=", json.dumps(value))
    email, pwd = f"a5-{uniq}@example.com", "Karat#Test1"
    u = k.json("POST", "/api/resource/User", headers=origin, ctype="application/json", body=json.dumps({
        "email": email, "first_name": f"A5 {uniq}", "new_password": pwd, "send_welcome_email": 0}).encode())["data"]
    nu = Site(kurl, "karat.localhost")
    nu.login(email, pwd)
    who = nu.json("GET", "/api/method/frappe.auth.get_logged_user")["message"]
    if who != email:
        raise SystemExit(f"FAILED: login User baru: {who!r}")
    print("User", u["name"], "with a password: login passed")
    content = f"acceptance 5 file {uniq}\n".encode()
    fname = f"a5-{uniq}.txt"
    boundary = uuid.uuid4().hex
    parts = []
    for key, val in (("is_private", "1"), ("folder", "Home"), ("doctype", "KT Customize"), ("docname", d["name"])):
        parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="{key}"\r\n\r\n{val}\r\n'.encode())
    parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{fname}"\r\n'
                 f"Content-Type: text/plain\r\n\r\n".encode() + content + b"\r\n")
    parts.append(f"--{boundary}--\r\n".encode())
    f = k.json("POST", "/api/method/upload_file", headers=origin, body=b"".join(parts),
               ctype=f"multipart/form-data; boundary={boundary}")["message"]
    status, data = k.req("GET", f["file_url"])
    if status != 200 or data != content:
        raise SystemExit(f"FAILED: download {f['file_url']}: status {status}")
    print("upload", f["name"], f["file_url"], "(private, attached)")
    json.dump({"docs": [["KT Customize", d["name"]], ["Custom Field", cfield["name"]], ["User", u["name"]],
                        ["File", f["name"]]],
               "doctype": "KT Customize", "field": fieldname, "value": value, "name": d["name"],
               "user": u["name"], "password": pwd,
               "file": {"name": f["name"], "url": f["file_url"], "sha256": hashlib.sha256(content).hexdigest()}},
              open(sys.argv[4], "w"), indent=1)


if __name__ == "__main__":
    if sys.argv[1] == "read":
        cmd_read(sys.argv[2], sys.argv[3], sys.argv[4])
    else:
        cmd_write(sys.argv[2], sys.argv[3])
PY
flush_karat_redis "$DB_K" >/dev/null
export KARAT_DB_MAX_CONNECTIONS=4
start_karat "127.0.0.1:$KPORT" "$KS" "$LOG/karat-serve.log" >/dev/null
wait_ping "http://127.0.0.1:$KPORT" "$SITE_K" || { tail -n 20 "$LOG/karat-serve.log"; exit 1; }
priv_sha="$(awk '$2 == "private/files/kt4-private.txt" { print $1 }' fixtures/files-v4.sha256)"
python3 -I "$A5W/a5_http.py" read "http://127.0.0.1:$KPORT" "http://127.0.0.1:$OE_HTTP" "$priv_sha" ||
  failed "checks of the Karat read services on $DB_K"

# --- 3. Karat writes ------------------------------------------------------------------------------------------------
uniq="$(date +%s)$$"
uniq="${uniq: -8}"
step "3. Karat writes (save_customization, hash-named document, User with a password, file upload), a5-$uniq"
python3 -I "$A5W/a5_http.py" write "http://127.0.0.1:$KPORT" "$uniq" "$OEW/sites/a5_written.json" ||
  { echo "FAILED: Karat writes"; tail -n 20 "$LOG/karat-serve.log"; exit 1; }
stop_karat
m1="$(grep -c 'Karat M1:' "$LOG/karat-serve.log" || true)"
[ "$m1" = 0 ] || failed "H5: $m1 'Karat M1:' lines in the karat serve log ($LOG/karat-serve.log)"
checksums "$DB_K" >"$LOG/checksum-k-written.tsv"
python3 -I - "$LOG/checksum-k-restored.tsv" "$LOG/checksum-k-written.tsv" >"$OEW/sites/a5_doctypes.txt" <<'PY'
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
echo "tables changed by Karat: $(paste -sd' ' "$OEW/sites/a5_doctypes.txt")"

# --- 4. Karat -> oracle ---------------------------------------------------------------------------------------------
step "4. Karat -> oracle: karat backup --with-files, bench backup of $DB_K, bench restore into $DB_O || $DB_B"
kbk="$OEW/sites/kbk"
mkdir -p "$kbk"
"$KARAT" --sites "$KS" --site "$SITE_K" backup --with-files --backup-path "$kbk" </dev/null >"$LOG/karat-backup.log" 2>&1 ||
  { echo "FAILED: karat backup"; tail -n 20 "$LOG/karat-backup.log"; exit 1; }
chmod -R a+rwX "$kbk"
k_db="$(newest "$kbk" '*-database.sql.gz')" || { echo "FAILED: no Karat dump in $kbk"; exit 1; }
k_pub="$(newest "$kbk" '*-files.tar' '*-private-files.tar')"
k_priv="$(newest "$kbk" '*-private-files.tar')"
echo "backup Karat: $(basename "$k_db"), $(basename "$k_pub"), $(basename "$k_priv")"
make_oe_site a5k.localhost "$DB_K" "$k_pass"
mkdir -p "$OEW/sites/obk2"
chmod a+rwX "$OEW/sites/obk2"
sb exec bench --site a5k.localhost backup --backup-path "$BENCH/sites/obk2" </dev/null >"$LOG/oe-backup-a5k.log" 2>&1 ||
  { echo "FAILED: bench backup of $DB_K"; tail -n 20 "$LOG/oe-backup-a5k.log"; exit 1; }
sb exec sh -c 'find sites/obk2 -mindepth 1 -user "$(id -u)" -exec chmod a+rX {} +' </dev/null
b_db="$(newest "$OEW/sites/obk2" '*-database.sql.gz')" || { echo "FAILED: no bench dump of $DB_K"; exit 1; }
meta_header "$k_db" >"$LOG/header-karat.txt"
meta_header "$b_db" >"$LOG/header-bench-a5k.txt"
if diff -u "$LOG/header-oe.txt" "$LOG/header-karat.txt" && diff -u "$LOG/header-oe.txt" "$LOG/header-bench-a5k.txt"; then
  echo "dump metadata header Karat = bench = OE (version = $frappe_ver)"
else
  failed "dump metadata headers differ"
fi
make_oe_site a5b.localhost "$DB_B" "$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
prepare_oe_dirs "$SITE_O"
sb exec bench --site "$SITE_O" --verbose restore "$(rel "$k_db")" --with-public-files "$(rel "$k_pub")" \
  --with-private-files "$(rel "$k_priv")" --db-root-username root --db-root-password "$ROOT_PW" \
  </dev/null >"$LOG/oe-restore-karat.log" 2>&1 &
pa=$!
sb exec bench --site a5b.localhost --verbose restore "$(rel "$b_db")" --db-root-username root \
  --db-root-password "$ROOT_PW" </dev/null >"$LOG/oe-restore-bench.log" 2>&1 &
pb=$!
ra=0
rb=0
wait "$pa" || ra=$?
wait "$pb" || rb=$?
[ "$ra" = 0 ] ||
  { echo "FAILED: bench restore of the Karat backup rc=$ra"; tail -n 20 "$LOG/oe-restore-karat.log"; exit 1; }
[ "$rb" = 0 ] ||
  { echo "FAILED: bench restore of the bench backup rc=$rb"; tail -n 20 "$LOG/oe-restore-bench.log"; exit 1; }
grep -q "Site $SITE_O has been restored with files" "$LOG/oe-restore-karat.log" ||
  failed "bench restore of the Karat backup without 'Site $SITE_O has been restored with files'"
if grep -q '\[y/N\]' "$LOG/oe-restore-karat.log" "$LOG/oe-restore-bench.log"; then failed "bench restore shows a prompt"; fi
same_content karat-bench "$DB_O" "$DB_B"
same_content karat-source "$DB_K" "$DB_O"
schema_dbdiff karat-bench "$DB_B" "$DB_O"
files_manifest "$KS/$SITE_K" >"$LOG/files-karat-2.txt"
oe_manifest "$SITE_O" >"$LOG/files-oe-2.txt"
if diff -u "$LOG/files-karat-2.txt" "$LOG/files-oe-2.txt" &&
  grep -q "  private/files/a5-$uniq.txt\$" "$LOG/files-oe-2.txt"; then
  echo "files: manifest Karat = OE after the restore ($(wc -l <"$LOG/files-oe-2.txt") files, including a5-$uniq.txt)"
else
  failed "files: manifests of Karat/OE differ after the restore or do not contain the uploaded file"
fi

step "4b. bench migrate on $DB_O (restored Karat backup): no schema changes; get_doc"
"$DIFFTEST" schema --admin-db "$ADMIN_URL/$DB_O" --db "$DB_O" --out "$LOG/schema-o-before.tsv"
sb exec bench --site "$SITE_O" migrate </dev/null >"$LOG/oe-migrate.log" 2>&1 ||
  { echo "FAILED: bench migrate"; tail -n 30 "$LOG/oe-migrate.log"; exit 1; }
"$DIFFTEST" schema --admin-db "$ADMIN_URL/$DB_O" --db "$DB_O" --out "$LOG/schema-o-after.tsv"
if diff -u "$LOG/schema-o-before.tsv" "$LOG/schema-o-after.tsv" >"$LOG/schema-migrate.diff"; then
  echo "schema of $DB_O before = after bench migrate ($(wc -l <"$LOG/schema-o-after.tsv") lines)"
else
  failed "schema changed by bench migrate ($LOG/schema-migrate.diff):"
  head -n 30 "$LOG/schema-migrate.diff"
fi
cat >"$OEW/sites/a5_check.py" <<'PY'
# get_doc + as_dict() of every document of the DocTypes whose table Karat changed (logic of rt_check.py in
# scripts/roundtrip.sh, suite.md 2.6 step 7; child rows whose parent is not a DocType are skipped and recorded as
# `skipped`), plus the documents Karat wrote, check_password of the new User, the content of the uploaded file, and the
# custom field in the meta. The transaction is rolled back.
import hashlib
import json
import sys

import frappe
from frappe.utils.password import check_password

SITES = "/home/frappe/frappe-bench/sites"
CAP = 5000
frappe.init(site=sys.argv[1], sites_path=SITES)
frappe.connect()
bad, skipped, checked = [], [], 0
try:
    wanted = [l.strip() for l in open(f"{SITES}/a5_doctypes.txt", encoding="utf-8") if l.strip()]
    w = json.load(open(f"{SITES}/a5_written.json", encoding="utf-8"))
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
                # parent document for get_doc.
                if not frappe.db.exists("DocType", parenttype):
                    if f"{dt}:{parenttype}" not in skipped:
                        skipped.append(f"{dt}:{parenttype}")
                    continue
                targets.setdefault(parenttype, set()).add(parent)
        else:
            for name in frappe.db.sql_list(f"select name from `tab{dt}` limit {CAP}"):
                targets.setdefault(dt, set()).add(name)
    for dt, name in w["docs"]:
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
    extra = []
    try:
        check_password(w["user"], w["password"])
        extra.append("check_password " + w["user"])
    except Exception as e:  # noqa: BLE001
        bad.append(["User", w["user"], "check_password: " + repr(e)[:300]])
    if not frappe.get_meta(w["doctype"]).has_field(w["field"]):
        bad.append([w["doctype"], w["field"], "custom field is not in the meta"])
    elif frappe.db.get_value(w["doctype"], w["name"], w["field"]) != w["value"]:
        bad.append([w["doctype"], w["name"], "custom field value differs"])
    else:
        extra.append(f"meta + value {w['field']}")
    f = frappe.get_doc("File", w["file"]["name"])
    with open(f.get_full_path(), "rb") as fh:
        sha = hashlib.sha256(fh.read()).hexdigest()
    if sha != w["file"]["sha256"] or f.file_url != w["file"]["url"] or not f.is_private:
        bad.append(["File", f.name, f"content/url/is_private differ: {sha} {f.file_url} {f.is_private}"])
    else:
        extra.append("file " + f.file_url)
finally:
    frappe.db.rollback()
    frappe.destroy()
print(json.dumps({"checked": checked, "bad": bad, "skipped": skipped, "extra": extra}, default=str))
sys.exit(1 if bad else 0)
PY
chmod a+rw "$OEW/sites/a5_check.py" "$OEW/sites/a5_doctypes.txt" "$OEW/sites/a5_written.json"
if sb exec bash -c "cd sites && $BENCH/env/bin/python a5_check.py $SITE_O" </dev/null >"$LOG/oe-get_doc.log" 2>&1; then
  echo "get_doc: $(tail -n 1 "$LOG/oe-get_doc.log")"
else
  failed "get_doc: $(tail -n 5 "$LOG/oe-get_doc.log")"
fi

# --- 5. Negative tests ----------------------------------------------------------------------------------------------
step "5. negative tests: partial, higher version header, without __Auth (karat restore -> $DB_K, bench restore -> $DB_B)"
neg="$OEW/sites/neg"
mkdir -p "$neg"
"$KARAT" --sites "$KS" --site "$SITE_K" backup --include ToDo --backup-path "$neg" </dev/null >"$LOG/karat-backup-partial.log" 2>&1 ||
  { echo "FAILED: karat backup partial"; tail -n 20 "$LOG/karat-backup-partial.log"; exit 1; }
n_partial="$(newest "$neg" '*-partial-database.sql.gz')" || { echo "FAILED: no partial dump"; exit 1; }
zcat "$k_db" | sed '1,12s/^-- version = .*/-- version = 16.99.0/' | gzip >"$neg/a5-version.sql.gz"
printf -- '-- dump without an auth table\nSELECT 1;\n' | gzip >"$neg/a5-noauth.sql.gz"
chmod -R a+rwX "$neg"
checksums "$DB_K" >"$LOG/checksum-k-neg-before.tsv"
checksums "$DB_B" >"$LOG/checksum-b-neg-before.tsv"
negative() {
  local label="$1" file="$2" want="$3" rc
  rc=0
  "$KARAT" --sites "$KS" --site "$SITE_K" restore "$file" --db-root-password "$ROOT_PW" </dev/null \
    >"$LOG/neg-$label-karat.log" 2>&1 || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$LOG/neg-$label-karat.log"; then
    echo "negative $label: karat restore exit 1, '$want'"
  else
    failed "negative $label: karat restore rc=$rc: $(tail -n 3 "$LOG/neg-$label-karat.log" | tr '\n' ' ')"
  fi
  rc=0
  # stdin is closed INSIDE the container: `negative version` stops at `click.confirm` "Do you want to continue anyway?
  # [y/N]" (`frappe/commands/site.py: restore`, newer backup) and relies on EOF. `docker exec -i` (`cmd_exec`) sometimes
  # does not pass on the EOF of the host's `</dev/null` (Docker 29.10.2, repeated rehearsal G4 R3 `20261220T015018Z`:
  # stuck for 45 minutes until the docker client was stopped, then `noauth` failed on the `site_restore` lock of the
  # restore that was still waiting).
  sb exec sh -c 'exec "$@" </dev/null' sh \
    bench --site a5b.localhost restore "$(rel "$file")" --db-root-username root --db-root-password "$ROOT_PW" \
    </dev/null >"$LOG/neg-$label-bench.log" 2>&1 || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$LOG/neg-$label-bench.log"; then
    echo "negative $label: bench restore exit 1, '$want'"
  else
    failed "negative $label: bench restore rc=$rc: $(tail -n 3 "$LOG/neg-$label-bench.log" | tr '\n' ' ')"
  fi
}
negative partial "$n_partial" "Partial Backup file detected. You cannot use a partial file to restore a Frappe site."
negative version "$neg/a5-version.sql.gz" "Your site is currently on Frappe $frappe_ver and your backup is 16.99.0."
negative noauth "$neg/a5-noauth.sql.gz" "Table \`__Auth\` not found in file."
if diff -q "$LOG/checksum-k-neg-before.tsv" <(checksums "$DB_K") >/dev/null &&
  diff -q "$LOG/checksum-b-neg-before.tsv" <(checksums "$DB_B") >/dev/null; then
  echo "negative: $DB_K and $DB_B unchanged (CHECKSUM)"
else
  failed "negative: the target DB was changed by a rejected restore"
fi

dur=$((SECONDS - t_start))
if [ "$fail" = 0 ]; then
  step "acceptance 5: PASSED ($dur s)"
  printf 'acceptance:5\tok\t%s s, both directions, %s tables, negative 3x2\n' "$dur" \
    "$(wc -l <"$LOG/checksum-k-restored.tsv")"
else
  step "acceptance 5: FAILED ($dur s, log $LOG)"
  printf 'acceptance:5\tFAILED\t%s s, log %s\n' "$dur" "$LOG"
fi
exit "$fail"
