#!/usr/bin/env bash
# Prepare the Karat dev environment in var/ (in .gitignore), separate from the oracle:
#   var/assets/   copy of /assets, the bench build result, from the oracle container (without node_modules); served as
#                 it is at /assets (nginx.rs), so its markers are kept outside: var/.assets-tag and
#                 var/.assets-node_modules-tag (review G3 B-2: var/assets/.tag and var/assets/.node_modules used to be
#                 served with 200 to Guest, oracle 404)
#   var/apps/     source of the apps frappe and karat_fixtures from the oracle container (templates www/, templates/,
#                 DocType JS/CSS, page.js, hooks.py). Read by Karat at runtime (docs/m1/decisions.md D-3).
#                 reference/ is never used at runtime.
#   var/sites/    common_site_config.json (+ `redis_cache` of Karat's Redis) + <site>/site_config.json
#                 (+ the oracle's `encryption_key` if there is one, to decrypt `__Auth` of the snapshot; M2-D19)
#   DB karat_dev  in the oracle's MariaDB (127.0.0.1:3320), restored from fixtures/snapshot.sql.gz; every time it is
#                 restored, the keys `<DB>|*` in Karat's Redis are cleared (M2-D2)
#   <site>/{public,private}/files
#                 site files, emptied and then filled from fixtures/files.tar every time the DB is restored (H3,
#                 docs/m4/plan.md stage S2; without a tar only emptied): `tabFile` of the snapshot refers to these files
#
# Karat must not share a database or Redis with the oracle (SPEC "Larangan berbagi state"), so
# only the MariaDB server is shared; the databases are separate. Its Redis is the container `karat-redis`
# (127.0.0.1:6320, scripts/redis/compose.yaml, M2-D1), started if it is not running yet.
#
#   scripts/karat-env.sh          create what does not exist yet
#   FORCE=1 scripts/karat-env.sh  restore the DB (and the site files) again; assets and app source are copied again
#                                 only if their marker differs from the oracle tag or their directory is missing
#                                 (handoff-wave2 section 9 item 4, K-M5-30 G2-fix-c: FORCE=1 used to always do `rm -rf
#                                 var/assets` + `mv`, so the bind mount `var/assets` of another agent's OE,
#                                 scripts/oracle-sandbox.sh, pointed to a deleted directory; incident S3b 15 Dec 13:25)
#   FORCE_ASSETS=1 scripts/karat-env.sh
#                                 force a new copy of the assets and app source even if the marker is the same (repair of a
#                                 broken copy). Replaces the directory var/assets: an OE that is up must be taken `down`
#                                 first
#   scripts/karat-env.sh --self-test
#                                 test the copy decision (copy_needed) without an oracle, docker, or DB
#   KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
#                                 a second site with its own DB (e.g. for difftest or parallel tests)
#   KARAT_REDIS_CACHE             the `redis_cache` that is written (the default and the only accepted value:
#                                 redis://127.0.0.1:6320; other Redis servers on this machine are rejected)
set -euo pipefail
cd "$(dirname "$0")/.."

# copy_needed MARKER TAG DIR: 0 if the copy in DIR (var/assets or var/apps) must be made again: FORCE_ASSETS=1, DIR does
# not exist, or the content of MARKER differs from TAG. FORCE=1 plays no part in this (G2-fix-c, see the file header).
copy_needed() {
  local marker="$1" want="$2" dir="$3"
  [ "${FORCE_ASSETS:-0}" = 1 ] && return 0
  [ -d "$dir" ] || return 0
  [ "$(cat "$marker" 2>/dev/null)" != "$want" ]
}

# self_test: the copy_needed decisions in a temporary directory (called by the rust stage of scripts/ci.sh).
self_test() {
  local d pass=0 fail=0
  d="$(mktemp -d "${TMPDIR:-/tmp}/karat-env-selftest.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  st() {
    local what="$1" want="$2" got=1
    shift 2
    if "$@"; then got=0; fi
    if [ "$got" = "$want" ]; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $what" >&2; fi
  }
  mkdir -p "$d/assets"
  echo v16.63.1 >"$d/tag"
  st "FORCE=1 and the same tag: not copied again" 1 env FORCE=1 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  st "no FORCE and the same tag: not copied" 1 copy_needed "$d/tag" v16.63.1 "$d/assets"
  st "different tag: copied" 0 copy_needed "$d/tag" v16.64.0 "$d/assets"
  st "marker missing: copied" 0 copy_needed "$d/missing" v16.63.1 "$d/assets"
  st "directory missing: copied" 0 copy_needed "$d/tag" v16.63.1 "$d/missing"
  st "FORCE_ASSETS=1: copied" 0 env FORCE_ASSETS=1 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  st "FORCE_ASSETS=0: not copied" 1 env FORCE_ASSETS=0 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  # G1B-3: scripts that write to a DB chosen by the caller refuse a DB that belongs to the user. A fake `docker` that
  # always fails stops the script before any DB connection, also if the guard is gone (the message then differs and the
  # test fails).
  mkdir -p "$d/bin"
  printf '#!/bin/sh\nexit 1\n' >"$d/bin/docker"
  chmod 755 "$d/bin/docker"
  refused() {
    local out
    out="$(env PATH="$d/bin:$PATH" ORACLE_IMAGE=fake "$@" 2>&1 || true)"
    [[ "$out" == *'NOT-RUN: DB karat_uji belongs to the user'* ]]
  }
  st "karat-env.sh FORCE=1 refuses karat_uji" 0 refused env FORCE=1 KARAT_DB=karat_uji scripts/karat-env.sh
  st "karat-env.sh without FORCE does not refuse" 1 refused env FORCE=0 KARAT_DB=karat_uji scripts/karat-env.sh
  st "karat-env.sh FORCE=1 does not refuse another DB" 1 refused env FORCE=1 KARAT_DB=karat_ujicoba scripts/karat-env.sh
  st "e2e-karat.sh refuses karat_uji" 0 refused env E2E_KARAT_DB=karat_uji E2E_KARAT_LOG_DIR="$d/e2e" scripts/e2e-karat.sh
  st "difftest.sh refuses karat_uji" 0 refused env DIFFTEST_DB=karat_uji DIFFTEST_RESTORE=0 KARAT_NO_BUILD=1 scripts/difftest.sh
  st "roundtrip.sh refuses karat_uji" 0 refused scripts/roundtrip.sh karat_uji
  st "roundtrip.sh --copy does not refuse (it only reads)" 1 refused scripts/roundtrip.sh karat_uji --copy
  st "bench.sh refuses karat_uji" 0 refused env BENCH_DB=karat_uji scripts/bench.sh --dry-run
  echo "karat-env --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

# shellcheck source=scripts/harness.sh
source scripts/harness.sh

SITE="${KARAT_SITE:-karat.localhost}"
DB="${KARAT_DB:-karat_dev}"
DB_PASS="$DB"
SITES_DIR="${KARAT_SITES_DIR:-var/sites}"
FORCE="${FORCE:-0}"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
tag="$(oracle/image.sh tag)"

REDIS_CACHE="${KARAT_REDIS_CACHE:-$KARAT_REDIS_URL}"

case "$DB" in *[!a-z0-9_]*) echo "KARAT_DB may only contain [a-z0-9_]" >&2; exit 2 ;; esac
# G1B-3: FORCE=1 deletes the DB content. For an instance that belongs to the user, the user deletes the DB first;
# without FORCE this script only creates a DB that does not exist yet.
[ "$FORCE" != 1 ] || _refuse_user_db "$DB" || exit 2
_check_karat_redis_url "$REDIS_CACHE" || exit 2

"${compose[@]}" ps --status running --services | grep -qx backend ||
  { echo "the oracle is not running: make oracle-up" >&2; exit 1; }
ensure_karat_redis

# The var/apps marker: upstream tag + hash of the oracle's fixture layer (image label `karat.fixture-hash`,
# oracle/build.sh), so that changes of the app karat_fixtures (fixture v2 and later) are copied too without FORCE=1.
fixture_hash="$(docker inspect -f '{{index .Config.Labels "karat.fixture-hash"}}' \
  "$("${compose[@]}" ps -q backend)" 2>/dev/null || true)"
apps_tag="$tag${fixture_hash:++$fixture_hash}"

# The markers of the asset copy are outside the served directory (review G3 B-2): `/assets/<path>` in Karat serves
# anything under var/assets (nginx.rs:assets, equivalent to `location /assets { try_files $uri =404; }` of the oracle),
# while the oracle's sites/assets from bench build contains no marker files, so /assets/.tag and /assets/.node_modules
# are 404 on the oracle. Old markers inside var/assets are moved once without copying the assets again (var/assets is
# shared with a Karat that is running; FORCE=1 is not needed), then deleted.
assets_marker=var/.assets-tag
node_modules_marker=var/.assets-node_modules-tag
migrate_marker() {
  local old="$1" new="$2"
  [ -f "$old" ] || return 0
  [ -f "$new" ] || cp "$old" "$new"
  rm -f "$old"
}
migrate_marker var/assets/.tag "$assets_marker"
migrate_marker var/assets/.node_modules "$node_modules_marker"

# 1. Desk assets. The symlink assets/frappe -> apps/frappe/frappe/public is followed (tar -h). Not copied again just
#    because of FORCE=1 (copy_needed): the directory is replaced with `rm -rf` + `mv`, which breaks the bind mount of an
#    OE that is up.
if copy_needed "$assets_marker" "$tag" var/assets; then
  echo "copying assets $tag -> var/assets"
  rm -rf var/assets.tmp && mkdir -p var/assets.tmp
  "${compose[@]}" exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets \
    --exclude='./frappe/node_modules' --exclude='*/.cache' . | tar -xf - -C var/assets.tmp
  # The new copy has no node_modules: the marker of 1b is deleted first so that 1b copies them again (that marker used
  # to disappear together with the old var/assets).
  rm -f "$assets_marker" "$node_modules_marker"
  rm -rf var/assets && mv var/assets.tmp var/assets
  echo "$tag" >"$assets_marker"
fi

# 1b. The node_modules assets that Desk requests at runtime (K-G2-3, M4-D9): only the paths referenced by
# `frappe/public/**` at the pinned tag (ace-builds of the code editor `form/controls/code.js`, frappe-gantt,
# html5-qrcode, js-sha256, photoswipe, qz-tray). The oracle serves the whole `node_modules` (`frappe/bundler.py` 448-461
# symlinks it); other paths are 404 in Karat (DEV-39, scenario `read/file/node_modules`). The drift test
# `karat_http::files::tests::node_modules_allowlist_matches_public_references` (S11) reads the array below and the
# references `assets/frappe/node_modules/<path>` in `reference/frappe/frappe/public/**`. Repeated if the list or the tag
# changes, without FORCE=1. `scripts/vendor-upstream.sh --desk-bundle` reads the same array.
node_modules_paths=(
  ace-builds/src-min-noconflict ace-builds/src-noconflict
  frappe-gantt/dist html5-qrcode/html5-qrcode.min.js js-sha256/build/sha256.min.js
  photoswipe/src/photoswipe.css qz-tray/qz-tray.js
)
node_modules_tag="$tag ${node_modules_paths[*]}"
if [ "$(cat "$node_modules_marker" 2>/dev/null)" != "$node_modules_tag" ]; then
  echo "copying ${#node_modules_paths[@]} node_modules paths -> var/assets/frappe/node_modules"
  rm -rf var/assets/frappe/node_modules.tmp && mkdir -p var/assets/frappe/node_modules.tmp
  "${compose[@]}" exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets/frappe/node_modules \
    "${node_modules_paths[@]}" | tar -xf - -C var/assets/frappe/node_modules.tmp
  rm -rf var/assets/frappe/node_modules && mv var/assets/frappe/node_modules.tmp var/assets/frappe/node_modules
  echo "$node_modules_tag" >"$node_modules_marker"
fi

# 2. App source (without node_modules, .git, Python caches, and the dist that is already in var/assets); FORCE=1 does
#    not copy it again if the marker is the same (copy_needed).
if copy_needed var/apps/.tag "$apps_tag" var/apps; then
  echo "copying app source $apps_tag -> var/apps"
  rm -rf var/apps.tmp && mkdir -p var/apps.tmp
  "${compose[@]}" exec -T backend tar -cf - -C /home/frappe/frappe-bench/apps \
    --exclude='node_modules' --exclude='.git' --exclude='__pycache__' \
    --exclude='./frappe/frappe/public/dist' frappe karat_fixtures | tar -xf - -C var/apps.tmp
  echo "$apps_tag" >var/apps.tmp/.tag
  rm -rf var/apps && mv var/apps.tmp var/apps
fi

# 3. A separate database from the snapshot.
db_root=("${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle)
exists="$("${db_root[@]}" -N -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME='$DB'")"
restored=0
if [ "$FORCE" = 1 ] || [ "$exists" = 0 ]; then
  restored=1
  echo "restoring fixtures/snapshot.sql.gz -> DB $DB"
  "${db_root[@]}" -e "DROP DATABASE IF EXISTS \`$DB\`;
    CREATE DATABASE \`$DB\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
    CREATE USER IF NOT EXISTS '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    GRANT ALL PRIVILEGES ON \`$DB\`.* TO '$DB'@'%'; FLUSH PRIVILEGES;"
  import_dump "$DB" fixtures/snapshot.sql.gz
  # The sessions, bootinfo, user_settings, and other state of this DB in Karat's Redis come from the previous DB
  # content.
  flush_karat_redis "$DB"
fi

# The `encryption_key` of the oracle site (fixture v2: `bench set-config encryption_key`): `__Auth` in the snapshot is
# encrypted with that key (utils/password.py:get_encryption_key). Karat only reads it, never creates it (M2-D19).
encryption_key="$("${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
  python3 -I -c 'import json, sys; print(json.load(sys.stdin).get("encryption_key") or "")')"
case "$encryption_key" in
  *[!A-Za-z0-9_=+/-]*) echo "the oracle's encryption_key is not base64" >&2; exit 1 ;;
esac
encryption_line=
[ -z "$encryption_key" ] || encryption_line=",
 \"encryption_key\": \"$encryption_key\""

# 4. Site config, with the same shape as sites/ in the oracle. `socketio_port` (common) and `developer_mode` (site) are
#    copied from the oracle: Desk boot sends these keys only if they are in frappe.conf (boot.py:load_conf_settings).
# `locks` is created by `bench new-site` (`installer.py:make_site_dirs`); the document lock does not create it itself.
mkdir -p "$SITES_DIR/$SITE/locks" "$SITES_DIR/$SITE/private/backups"
#    `redis_cache` must be explicit (M2-D1): the upstream default redis://127.0.0.1:13311 is not used silently.
#    `redis_queue` (M4-D10, FR-RT-3) points to the same Karat Redis: the realtime event channel `<db_name>|events`
#    (`emit_via_redis` and the subscriber bridge `karat-realtime`); the upstream default redis://127.0.0.1:11311 is not
#    Karat's.
#    `karat_theme` 0 (K-M6-129): HTML and boot are compared with the oracle, which has no Karat theme. KARAT_THEME=1
#    turns it on (scripts/e2e-karat.sh).
#    Written through a temporary file + mv: a running Karat reads the config again every 60 seconds
#    (config.py:_cached_get_site_config) and must not see a file that is only half written.
cat >"$SITES_DIR/common_site_config.json.tmp" <<EOF
{
 "db_host": "127.0.0.1",
 "db_port": 3320,
 "default_site": "$SITE",
 "karat_theme": ${KARAT_THEME:-0},
 "redis_cache": "$REDIS_CACHE",
 "redis_queue": "$REDIS_CACHE",
 "socketio_port": 9000
}
EOF
cat >"$SITES_DIR/$SITE/site_config.json.tmp" <<EOF
{
 "db_name": "$DB",
 "db_password": "$DB_PASS",
 "db_type": "mariadb",
 "db_user": "$DB",
 "developer_mode": 0$encryption_line
}
EOF
mv "$SITES_DIR/common_site_config.json.tmp" "$SITES_DIR/common_site_config.json"
mv "$SITES_DIR/$SITE/site_config.json.tmp" "$SITES_DIR/$SITE/site_config.json"
echo "$SITE" >"$SITES_DIR/currentsite.txt"

# 5. The site files go together with the DB (H3): restored with the DB, or if their directory does not exist yet.
if [ "$restored" = 1 ] || [ ! -d "$SITES_DIR/$SITE/public/files" ] || [ ! -d "$SITES_DIR/$SITE/private/files" ]; then
  reset_karat_files "$SITES_DIR" "$SITE"
fi
echo "ready: KARAT_SITES=$SITES_DIR KARAT_ASSETS=var/assets KARAT_APPS=var/apps," \
  "site $SITE (DB $DB, Redis $REDIS_CACHE)"
