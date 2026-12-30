#!/usr/bin/env bash
# Ephemeral oracle (OE): a throwaway copy of the oracle for risky write paths (docs/m5/plan.md M5-D5 d, M5-D18, stage
# S2; factored out of scripts/roundtrip.sh; the M6 DB classes, ports, and names, app-mount, and the slot holder tied to
# the heartbeat docs/m6/plan.md M6-D6/M6-D7, stage S3). The pinned oracle image (read-only), a private DB on the
# oracle's MariaDB server (127.0.0.1:3320) with a DB user that is not root, a temporary Redis, its own sites directory.
# The live oracle, its sites volume, its Redis, and its site_config.json are never touched (the fixture's encryption_key
# is read from the stage's Karat config or, as in scripts/karat-env.sh, read from the oracle without copying the file).
#
#   scripts/oracle-sandbox.sh serve [--app-mount <dir>]... | worker | socketio | smoke | exec <command...> |
#                             backup [bench options] | restore <.sql[.gz] file> [bench options] | heartbeat |
#                             redis-restart [seconds] | down [--drop] | status | --self-test
#
# Modes:
#   serve      Redis `<name>-redis` (127.0.0.1:SANDBOX_REDIS_PORT), backend `<name>` (gunicorn `frappe.app:application`
#              on the unix socket `<work>/run/backend.sock`), and `<name>-nginx` on 127.0.0.1:SANDBOX_HTTP_PORT with
#              the same nginx template from the image as the frontend of the live oracle (K-M6-22): /assets, /files,
#              X-Accel-Redirect, Range, gzip, and rewrites are answered by nginx, not Werkzeug. Log: `<work>/run/nginx.log`.
#              Site `oracle.localhost` (the same Host as the live oracle). The DB SANDBOX_DB is reused if its comment is
#              `snapshot:<sha256 fixtures/snapshot.sql.gz>` (replacement agent, M5-D7 c), otherwise it is imported from the
#              snapshot; site files from fixtures/files.tar. Holds one `oe` slot of scripts/res-lock.sh until `down`; the slot
#              holder is tied to the heartbeat `<work>/ctl/alive` (M6-D7), so the slot of an orphaned OE is released by itself,
#              like its containers.
#              Prints `export …` lines for the runner (DIFFTEST_ORACLE_KIND=oe, M5-D18 h item 2) and Playwright
#              (`E2E_TARGET_KIND=oe`, `ORACLE_URL=http://oracle.localhost:<207NN>`; review G1 G1B-2, K-M5-20).
#              --app-mount <dir> (M6-D7; may be repeated): the twin Python app in <dir> (root of the app source: `<dir>/<app>/`
#              contains `__init__.py`, `hooks.py`, `modules.txt`; <app> = the directory name) is mounted READ-ONLY to
#              `apps/<app>` of all OE containers, added to PYTHONPATH (equivalent of `<app>.pth` in the bench env) and to
#              `sites/apps.txt`, without an image rebuild and without touching the live oracle. The app is not installed on the
#              site yet: `exec bench --site oracle.localhost install-app <app>`. The DB of an OE with app-mount is imported
#              again by the next `serve` (its content may include an app that is no longer mounted). App assets (`public/`) are
#              not served.
#   worker     `bench worker --queue short,default,long` in the container `<name>-worker` against the same OE Redis
#              (after `serve`).
#   socketio   `node apps/frappe/socketio.js` in the container `<name>-socketio` on 127.0.0.1:SANDBOX_SOCKETIO_PORT
#              (the port must already be given to `serve`, which writes it to `socketio_port`; nginx forwards `/socket.io`
#              there). Upstream binds all interfaces (`realtime/index.js: server.listen(port)`), so node is loaded with
#              a `-r` wrapper that adds the host 127.0.0.1 to `net.Server.listen` (a file in the OE's work directory,
#              not an upstream change).
#   backup     `bench --site oracle.localhost backup` in the backend container (results in
#              `<work>/sites/oracle.localhost/private/backups`); not in the live oracle (M5-D5 f).
#   restore    `bench --site oracle.localhost --force restore <file>` (a file under `<work>/sites`), using the MariaDB
#              root; `bench restore` creates the users `<db>`@'%' and @'10.0.2.1', which `down --drop` deletes.
#   smoke      smoke test after `serve` + `worker` + `socketio`: one `frappe.ping` job in the short queue finishes
#              (the registry `rq:finished:<bench_id>:short` grows) and one engine.io polling handshake of socket.io
#              (`0{"sid"…`).
#   redis-restart [seconds]  stop the OE's `redis-server`, wait [seconds] (default 0, at most 120), then start it again
#              in the same container: cache and queue content is lost as when the oracle's cache Redis restarts (test of
#              the cache cleaner, oracle/scripts/oracle_cache_clear_test.sh).
#   heartbeat  `touch` the control file; required every <= 5 minutes while the OE is in use. Fails (code 1) if the
#              heartbeat is past the limit or the OE slot is already released: that OE is dead or has no slot, so
#              `down --drop` and then `serve` again.
#   down       write `stop` to the control file (not `docker stop`/`rm`, M5-D8), wait for the containers to exit,
#              release the slot. `--drop`: also DROP DATABASE, DROP USER '<db>'@'%' and '<db>'@'10.0.2.1', delete the
#              work directory.
#   exec       run a command in the backend container (cwd frappe-bench), e.g. `exec bench --site oracle.localhost
#              console`.
#   status     state, containers, slot.
#   --self-test  test of this script (regex of DB, port, duplicate container name and app-mount with a fake docker, bind
#              to 127.0.0.1 through `ss`, the expired heartbeat guard and `down` with a temporary Redis, the
#              heartbeat-bound slot in a temporary lock directory, nginx from the oracle image with a fake backend;
#              without gunicorn, a DB, or a real OE slot). Test ports 20799/20899 (stage s99, not used by any stage;
#              ST_HTTP/ST_REDIS replace them).
#
# Heartbeat guard (M5-D18): every container exits by itself if the content of `<work>/ctl/alive` is not `run` or its
# mtime is older than SANDBOX_HEARTBEAT_MAX seconds (default 900), and is then removed by `--rm`. The OE of a
# disconnected agent dies in <= 15 minutes, and its `oe` slot is released by the same rule (M6-D7; it used to be held
# for up to 14,400 seconds). Before it exits, the backend opens the permissions of the files it made (`chmod a+rwX`) so
# that the host can delete the work directory.
#
# Env (required unless a default is given):
#   SANDBOX_STAGE        stage, e.g. s02, g2, g2-fix, g2-fix-c, r01, v31 (container name
#                        karat-m6-<stage>-oe-<pid>[-redis|-nginx|-worker|-socketio]); CI: ci, ci1, ci2 (two concurrent OEs)
#   SANDBOX_DB           ^karat_m6(s|g|r|v)[0-9]{2}_(oe|fx|nsref|a[0-9][a-z]*)$ (CI:
#                        ^karat_citest_(a5[a-z]+|m6[a-z0-9]+)$);
#                        class v = verifier (K-M5-37), stages G<n>-fix[-<x>] use class g with two digits (e.g.
#                        karat_m6g23_oe)
#   SANDBOX_HTTP_PORT    stage sNN 207NN (NN equals the stage number), gates and G<n>-fix 2075N, reviewers and
#                        verifiers 2076L; CI (only stages ci*) 20080 (OE-1) or 20095 (OE-2)
#   SANDBOX_REDIS_PORT   208NN, 2085N, 2086L; CI 20081 or 20096
#   SANDBOX_SOCKETIO_PORT 209NN, 2095N, 2096L; CI 20082 or 20097 (mode socketio)
#   SANDBOX_SLOT_TOKEN   token of an `oe` slot that the caller already holds (`res-lock.sh hold oe`; plan M6 2.2:
#                        `ci.sh full` reserves the OE slots at the start of the run). `serve` uses it without taking a
#                        new slot and `down` does not release it; a token that does not hold a slot now is rejected
#   SANDBOX_WORK         work directory (default target/oe/<stage>; always under /home, not on the root disk)
#   SANDBOX_IMAGE        oracle image (default oracle/image.sh)
#   SANDBOX_HEARTBEAT_MAX seconds of the heartbeat guard (default 900; integer 1-900, review G1 G1B-3)
#   SANDBOX_HEARTBEAT_POLL seconds between heartbeat checks in the container (default 5; integer 1-60)
#   SANDBOX_KARAT_SITES  Karat sites directory of the stage for encryption_key (default: var/sites-<SANDBOX_DB without
#                        suffix>)
#   SANDBOX_GUNICORN_WORKERS / SANDBOX_GUNICORN_THREADS (default 2/4, the same as start.sh of the live oracle)
# Exit 0 success, 1 failed, 2 wrong usage or prerequisite (port conflict, containers of the stage still alive), 3 OE
# slot not acquired (scripts/res-lock.sh; report to ORCH).
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="$PWD"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

SITE=oracle.localhost
BENCH=/home/frappe/frappe-bench
HB_MAX="${SANDBOX_HEARTBEAT_MAX:-900}"
HB_POLL="${SANDBOX_HEARTBEAT_POLL:-5}"

die() {
  echo "oracle-sandbox: $*" >&2
  exit 2
}
fail() {
  echo "oracle-sandbox: FAILED: $*" >&2
  exit 1
}

# heartbeat_env_ok MAX POLL: the heartbeat guard cannot be weakened through the env (review G1 G1B-3, K-M5-20; the
# pattern of K-M5-4: a threshold cannot be relaxed through the env). MAX is an integer 1-900 (M5-D18: an orphaned OE
# dies in <= 15 minutes) and POLL 1-60; smaller values are still allowed for tests. The values are put into the
# container's sh string only after they pass this number pattern.
heartbeat_env_ok() {
  [[ "$1" =~ ^[1-9][0-9]{0,2}$ ]] && [ "$1" -le 900 ] && [[ "$2" =~ ^[1-9][0-9]?$ ]] && [ "$2" -le 60 ]
}
heartbeat_env_ok "$HB_MAX" "$HB_POLL" ||
  die "SANDBOX_HEARTBEAT_MAX ('$HB_MAX') must be an integer 1-900 and SANDBOX_HEARTBEAT_POLL ('$HB_POLL') 1-60 (M5-D18, review G1 G1B-3)"

# sandbox_check_db DB: regex of the OE DB name (M6-D7; M5-D18). Class v = gate verifier (K-M5-37, review G2 section
# 4.4). M5 names (`karat_m5*`) are rejected since M6.
sandbox_check_db() {
  [[ "$1" =~ ^karat_m6(s|g|r|v)[0-9]{2}_(oe|fx|nsref|a[0-9][a-z]*)$ ]] ||
    [[ "$1" =~ ^karat_citest_(a5[a-z]+|m6[a-z0-9]+)$ ]]
}

# sandbox_check_stage STAGE: s01..s99 (S7a and S7b share s07), g1..g5, g<n>-fix and g<n>-fix-<letter> (stages
# G<n>-fix[-<x>]), r01..r99, v01..v99 (gate verifiers, K-M5-37), ci/ci1/ci2 (OE-1 and OE-2 concurrently, plan M6 2.2).
# The container name karat-m6-<stage>-oe-<pid> stays unique per stage because the sandbox_alive_names pattern is
# anchored at `-oe-`.
sandbox_check_stage() {
  [[ "$1" =~ ^(s[0-9]{2}|g[1-5]|g[1-5]-fix(-[a-z])?|r[0-9]{2}|v[0-9]{2}|ci[12]?)$ ]]
}

# sandbox_check_port KIND PORT STAGE: a port from the M6-D6 table for the class of STAGE (http 207xx, redis 208xx,
# socketio 209xx; CI 20080-20082 and 20095-20097). Ports of other stages, CI ports outside the CI, and forbidden ports
# (8020-8025, 16398,
# 20241) are rejected.
sandbox_check_port() {
  local kind="$1" port="$2" stage="$3" base
  case "$kind" in http) base=207 ;; redis) base=208 ;; socketio) base=209 ;; *) return 1 ;; esac
  case "$stage" in
    ci | ci[12])
      case "$kind:$port" in
        http:20080 | http:20095 | redis:20081 | redis:20096 | socketio:20082 | socketio:20097) return 0 ;;
      esac
      return 1
      ;;
    s[0-9][0-9]) [ "$port" = "$base${stage#s}" ] ;;
    g[1-5] | g[1-5]-fix*) [[ "$port" =~ ^${base}5[0-9]$ ]] ;;
    r[0-9][0-9] | v[0-9][0-9]) [[ "$port" =~ ^${base}6[0-9]$ ]] ;;
    *) return 1 ;;
  esac
}

# check_app_mount DIR: print the real path of the app source root for --app-mount, or fail with the reason on stderr.
# App name = directory name (`apps/<app>` in the bench). `:` and spaces are rejected because `docker run -v` splits at
# `:`; apps of the image (frappe, karat_fixtures) are rejected because their mount would hide the pinned upstream. The
# files must be readable by another uid: the container runs as the user `frappe`, not as the owner of the files (a
# `mktemp -d` directory has mode 0700).
check_app_mount() {
  local dir name bad
  dir="$(realpath -e -- "$1" 2>/dev/null)" && [ -d "$dir" ] || { echo "--app-mount: not a directory: '$1'" >&2; return 1; }
  name="${dir##*/}"
  [[ "$dir" =~ ^[A-Za-z0-9_./-]+$ ]] || { echo "--app-mount: path has characters outside [A-Za-z0-9_./-]: '$dir'" >&2; return 1; }
  [[ "$name" =~ ^[a-z][a-z0-9_]*$ ]] || { echo "--app-mount: invalid app name: '$name'" >&2; return 1; }
  case "$name" in
    frappe | karat_fixtures) echo "--app-mount: an app of the image must not be hidden: '$name'" >&2; return 1 ;;
  esac
  for bad in __init__.py hooks.py modules.txt; do
    [ -f "$dir/$name/$bad" ] || { echo "--app-mount: $dir/$name/$bad does not exist (app source root = <dir>/<app>/)" >&2; return 1; }
  done
  bad="$(find "$dir" \( -type d ! -perm -0005 -o -type f ! -perm -0004 \) -print -quit)"
  [ -z "$bad" ] || { echo "--app-mount: '$bad' is not readable by the container user (chmod -R a+rX)" >&2; return 1; }
  printf '%s\n' "$dir"
}

# app_docker_args: fill APP_ARGS (the `docker run` options of all OE containers) from APP_MOUNTS: a read-only mount per
# app and PYTHONPATH (inherited by gunicorn, `bench worker`, and `docker exec`, so it applies to the exec mode too).
APP_MOUNTS=()
app_docker_args() {
  local dir name path=
  APP_ARGS=()
  for dir in "${APP_MOUNTS[@]}"; do
    name="${dir##*/}"
    APP_ARGS+=(-v "$dir:$BENCH/apps/$name:ro")
    path+="${path:+:}$BENCH/apps/$name"
  done
  [ -z "$path" ] || APP_ARGS+=(-e "PYTHONPATH=$path")
}

# sandbox_bind_ok PORT: all LISTEN sockets on PORT are bound to 127.0.0.1 (not 0.0.0.0, [::], or *). Empty = failed.
sandbox_bind_ok() {
  local lines
  lines="$(ss -ltnH "sport = :$1" 2>/dev/null | awk '{print $4}')"
  [ -n "$lines" ] || return 1
  ! printf '%s\n' "$lines" | grep -qv "^127\.0\.0\.1:$1\$"
}

# sandbox_alive_names PREFIX: names of the live containers of a stage (pattern karat-m6-<stage>-oe-<pid>[-suffix]).
sandbox_alive_names() {
  docker ps --format '{{.Names}}' | grep -E "^$1-[0-9]+(-redis|-nginx|-worker|-socketio)?\$" || true
}

# sandbox_heartbeat_loop [CONDITION]: the sh body of the heartbeat guard inside the container (control file at
# /oe-ctl/alive); an extra CONDITION (e.g. the main process is still alive) also keeps the loop going.
sandbox_heartbeat_loop() {
  local extra="${1:-}"
  printf '%s' "while [ \"\$(cat /oe-ctl/alive 2>/dev/null)\" = run ] && \
[ \$((\$(date +%s) - \$(stat -c %Y /oe-ctl/alive))) -le $HB_MAX ]${extra:+ && $extra}; do sleep $HB_POLL; done"
}

setup_env() {
  STAGE="$(printf '%s' "${SANDBOX_STAGE:-}" | tr '[:upper:]' '[:lower:]')"
  sandbox_check_stage "$STAGE" || die "invalid SANDBOX_STAGE: '${SANDBOX_STAGE:-}' (s02, g1, g2-fix-c, r01, v31, ci)"
  PREFIX="karat-m6-$STAGE-oe"
  WORK="${SANDBOX_WORK:-$REPO/target/oe/$STAGE}"
  case "$WORK" in /home/*) ;; *) die "SANDBOX_WORK must be under /home (the root disk is used by production services): $WORK" ;; esac
  CTL="$WORK/ctl"
  STATE="$WORK/state"
}

state_get() {
  [ -f "$STATE" ] || return 0
  sed -n "s/^$1=//p" "$STATE" | head -n 1
}

need_port() {
  local kind="$1" var="$2" val
  val="${!var:-}"
  sandbox_check_port "$kind" "$val" "$STAGE" ||
    die "$var is invalid or outside the port table M6-D6 for stage $STAGE: '$val'"
  if port_in_use "$val"; then
    die "port conflict: 127.0.0.1:$val ($var) is already in use"
  fi
}

# The fixture's encryption_key: from the stage's Karat config, or read from the live oracle as in scripts/karat-env.sh
# (read-only).
read_encryption_key() {
  local sites="${SANDBOX_KARAT_SITES:-var/sites-${DB%_*}}" key=
  if [ -f "$sites/karat.localhost/site_config.json" ]; then
    key="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get("encryption_key") or "")' \
      "$sites/karat.localhost/site_config.json")"
  fi
  if [ -z "$key" ]; then
    key="$("${compose[@]}" exec -T backend cat "$ORACLE_SITE_DIR/site_config.json" |
      python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("encryption_key") or "")')"
  fi
  case "$key" in
    '' | *[!A-Za-z0-9_=+/-]*) fail "fixture encryption_key not found or not in base64 form" ;;
  esac
  printf '%s' "$key"
}

# prepare_db: import the snapshot if the DB comment is not the sha of the current snapshot; a DB user that is not root,
# with a new password.
prepare_db() {
  local want have
  want="snapshot:$(snapshot_sha)"
  have="$(_mariadb_root -N -B -e "SELECT SCHEMA_COMMENT FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$DB'")"
  if [ "$have" = "$want" ]; then
    echo "DB $DB reused ($want)"
  else
    echo "import fixtures/snapshot.sql.gz -> DB $DB"
    _mariadb_root -e "SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`$DB\`;
      CREATE DATABASE \`$DB\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci COMMENT 'import';"
    import_dump "$DB" fixtures/snapshot.sql.gz
    _mariadb_root -e "ALTER DATABASE \`$DB\` COMMENT '$want';"
  fi
  DB_PASS="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  _mariadb_root -e "CREATE USER IF NOT EXISTS '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    ALTER USER '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    GRANT ALL PRIVILEGES ON \`$DB\`.* TO '$DB'@'%'; FLUSH PRIVILEGES;"
  # A mounted app can be installed in this DB, and the next `serve` may come without that mount (frappe then fails to
  # import the installed app): the comment is no longer the snapshot sha, so the next serve imports again.
  [ "${#APP_MOUNTS[@]}" -eq 0 ] || _mariadb_root -e "ALTER DATABASE \`$DB\` COMMENT 'app-mount';"
}

# link_assets: sites/assets = the bench build assets in the image, as in `entrypoint.sh` of the live oracle (`ln -s`).
# Not var/assets: that Karat copy contains only the node_modules packages on the allow list (`read/file/node_modules`
# steps 11-12). This link dangles on the host; only the containers read it.
link_assets() {
  [ -L "$WORK/sites/assets" ] || [ ! -d "$WORK/sites/assets" ] || rmdir "$WORK/sites/assets"
  ln -sfn "$BENCH/assets" "$WORK/sites/assets"
}

# prepare_sites: the OE's own sites directory (never a copy of the oracle's site_config.json; the pattern of
# roundtrip.sh).
prepare_sites() {
  local key
  key="$(read_encryption_key)"
  # The same directories as `installer.py:make_site_dirs`: without private/backups, System Health Report on the OE
  # reports a failed Storage step that no real site has (K-M6-143).
  mkdir -p "$CTL" "$WORK/run" "$WORK/sites/$SITE"/{logs,locks,public/files,private/files,private/backups}
  link_assets
  # apps.txt as made by the configurator of the live oracle (oracle/compose.yaml: `ls -1 apps > sites/apps.txt`). The
  # image's own `sites/apps.txt` contains only `frappe`, so the modules of karat_fixtures are not in the module map
  # (frappe/__init__.py: setup_module_map -> get_all_apps) and inserting a fixture DocType fails with 404 "Module Karat
  # Fixtures V4 not found" (frappe/modules/utils.py: get_module_app).
  docker run --rm --entrypoint bash "$IMAGE" -c "cd $BENCH && ls -1 apps" >"$WORK/sites/apps.txt"
  grep -qx karat_fixtures "$WORK/sites/apps.txt" ||
    fail "OE apps.txt does not contain karat_fixtures (image $IMAGE): $(tr '\n' ' ' <"$WORK/sites/apps.txt")"
  local dir
  for dir in "${APP_MOUNTS[@]}"; do
    grep -qx "${dir##*/}" "$WORK/sites/apps.txt" || printf '%s\n' "${dir##*/}" >>"$WORK/sites/apps.txt"
  done
  docker run --rm --entrypoint cat "$IMAGE" "$BENCH/sites/apps.json" >"$WORK/sites/apps.json" 2>/dev/null ||
    rm -f "$WORK/sites/apps.json"
  python3 -I - "$WORK/sites" "$SITE" "$DB" "$DB_PASS" "$key" "$RPORT" "$HPORT" "${SANDBOX_SOCKETIO_PORT:-}" <<'PY'
import json, sys
sites, site, db, pw, key, rport, hport, sport = sys.argv[1:]
redis = f"redis://127.0.0.1:{rport}"
common = {"db_host": "127.0.0.1", "db_port": 3320, "default_site": site, "redis_cache": redis,
          "redis_queue": redis, "redis_socketio": redis, "webserver_host": "127.0.0.1",
          "webserver_port": int(hport)}
if sport:
    common["socketio_port"] = int(sport)
conf = {"db_name": db, "db_password": pw, "db_type": "mariadb", "db_user": db, "developer_mode": 0,
        "encryption_key": key, "installed_apps": ["frappe", "karat_fixtures"]}
json.dump(common, open(f"{sites}/common_site_config.json", "w"), indent=1)
json.dump(conf, open(f"{sites}/{site}/site_config.json", "w"), indent=1)
PY
  reset_karat_files "$WORK/sites" "$SITE"
  # Only files owned by the host: files made by containers (gunicorn/worker/socket.io logs of a previous run in the same
  # work directory, M5-D7 c) belong to the container's uid and were already opened up by that container when it exited;
  # a host `chmod` on them fails with "Operation not permitted" and would fail the second serve.
  find "$WORK" -user "$(id -u)" ! -type l -exec chmod a+rwX {} +
}

redis_server_cmd() {
  echo "redis-server --bind 127.0.0.1 --port $RPORT --protected-mode yes --save '' --appendonly no --daemonize yes"
}

start_redis() {
  local name="$1"
  docker run -d --rm --name "$name" --network host -v "$CTL:/oe-ctl:ro" redis:7.2 sh -c \
    "$(redis_server_cmd) \
     && $(sandbox_heartbeat_loop); redis-cli -p $RPORT shutdown nosave >/dev/null 2>&1; exit 0" >/dev/null
  wait_redis "$name"
}

# wait_redis CONTAINER: wait for PING on the OE's Redis port.
wait_redis() {
  local name="$1" i
  for i in $(seq 1 50); do
    docker exec "$name" redis-cli -p "$RPORT" ping 2>/dev/null | grep -q PONG && return 0
    sleep 0.2
  done
  fail "Redis $name does not answer PING at 127.0.0.1:$RPORT"
}

start_backend() {
  local name="$1" workers="${SANDBOX_GUNICORN_WORKERS:-2}" threads="${SANDBOX_GUNICORN_THREADS:-4}"
  [[ "$workers$threads" =~ ^[0-9]+$ ]] || die "SANDBOX_GUNICORN_WORKERS/THREADS is not a number"
  # gunicorn trusts X-Forwarded-Proto from any unix socket peer (`gunicorn/http/message.py:parse_headers`), while the
  # backend of the live oracle does not trust its frontend (a TCP peer outside `forwarded_allow_ips`), so
  # `request.scheme` there is always http (cookie `Secure`, `frappe/auth.py`). That trust is turned off in the OE.
  echo 'secure_scheme_headers = {}' >"$CTL/oe_gunicorn.py"
  chmod a+r "$CTL/oe_gunicorn.py"
  app_docker_args
  docker run -d --rm --name "$name" --network host -v "$WORK/sites:$BENCH/sites" -v "$WORK/run:/oe-run" \
    -v "$CTL:/oe-ctl:ro" "${APP_ARGS[@]}" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      env/bin/gunicorn --config=/oe-ctl/oe_gunicorn.py --chdir=$BENCH/sites --bind=unix:/oe-run/backend.sock \
        --threads=$threads --workers=$workers --worker-class=gthread --worker-tmp-dir=/dev/shm --timeout=120 --preload \
        frappe.app:application >>$BENCH/sites/$SITE/logs/oe-gunicorn.log 2>&1 &
      g=\$!
      $(sandbox_heartbeat_loop 'kill -0 $g 2>/dev/null')
      kill -TERM \$g 2>/dev/null; wait \$g 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
}

# start_nginx CONTAINER: the oracle's nginx (the same template and `nginx-entrypoint.sh` of the image as the frontend of
# the live oracle, env values from oracle/compose.yaml) on 127.0.0.1:HPORT, backend through the unix socket. The image's
# `/usr/local/bin/entrypoint.sh` is skipped: that script does `rm -rf sites/assets`. Two values differ from the live
# oracle to keep the behaviour the same: UPSTREAM_REAL_IP_ADDRESS (there the client comes from the docker gateway, so
# the client's X-Forwarded-For is ignored; here the client 127.0.0.1 would be trusted, hence a TEST-NET address) and
# SOCKETIO (without a socket.io port: a socket that does not exist, 502).
start_nginx() {
  local name="$1" sio=unix:/oe-run/no-socketio.sock
  [ -z "${SANDBOX_SOCKETIO_PORT:-}" ] || sio="127.0.0.1:$SANDBOX_SOCKETIO_PORT"
  docker run -d --rm --name "$name" --network host -v "$WORK/sites:$BENCH/sites:ro" \
    -v "$CTL:/oe-ctl:ro" -v "$WORK/run:/oe-run" \
    -e "NGINX_LISTEN_PORT=127.0.0.1:$HPORT" -e BACKEND=unix:/oe-run/backend.sock -e "SOCKETIO=$sio" \
    -e "FRAPPE_SITE_NAME_HEADER=$SITE" -e UPSTREAM_REAL_IP_ADDRESS=192.0.2.1 --entrypoint bash "$IMAGE" -c "
      : >/oe-run/nginx.log
      nginx-entrypoint.sh >>/oe-run/nginx.log 2>&1 &
      n=\$!
      $(sandbox_heartbeat_loop 'kill -0 $n 2>/dev/null')
      exit 0" >/dev/null
  # Without `nginx -s stop` and `wait`: an nginx that has not written nginx.pid yet does not receive it, and the
  # container would wait forever. The exit of the container's main process stops nginx. Ready = nginx itself answers
  # (`Server: nginx`, without the backend): a port taken first by another process is not ready.
  local i
  for i in $(seq 1 50); do
    curl -s -m 2 -o /dev/null -D - "http://127.0.0.1:$HPORT/assets/-" 2>/dev/null | grep -qi '^server: nginx' && return 0
    [ -n "$(docker ps -q --filter "name=^$name\$")" ] || break
    sleep 0.2
  done
  fail "nginx $name did not come up at 127.0.0.1:$HPORT: $(grep -m 1 '\[emerg\]' "$WORK/run/nginx.log" 2>/dev/null ||
    tail -n 1 "$WORK/run/nginx.log" 2>/dev/null) (log $WORK/run/nginx.log)"
}

wait_ping() {
  local i
  for i in $(seq 1 240); do
    if curl -fsS -m 2 -H "Host: $SITE" "http://127.0.0.1:$HPORT/api/method/ping" 2>/dev/null | grep -q pong; then
      return 0
    fi
    [ -n "$(docker ps -q --filter "name=^$NAME\$")" ] && [ -n "$(docker ps -q --filter "name=^$NAME-nginx\$")" ] ||
      return 1
    sleep 0.5
  done
  return 1
}

# take_slot LABEL: fill TOKEN with an `oe` slot and SLOT with its origin. SLOT=own: a new holder tied to the
# heartbeat $CTL/alive (M6-D7; the file is created here with the content `run`). SLOT=borrowed: the caller's
# token SANDBOX_SLOT_TOKEN (ci.sh full), never released by this script.
take_slot() {
  mkdir -p "$CTL"
  if [ -n "${SANDBOX_SLOT_TOKEN:-}" ]; then
    case "$SANDBOX_SLOT_TOKEN" in oe-*) ;; *) die "SANDBOX_SLOT_TOKEN is not an oe slot token" ;; esac
    scripts/res-lock.sh held "$SANDBOX_SLOT_TOKEN" ||
      die "SANDBOX_SLOT_TOKEN does not hold an oe slot now (scripts/res-lock.sh status)"
    TOKEN="$SANDBOX_SLOT_TOKEN"
    SLOT=borrowed
    printf run >"$CTL/alive"
    return 0
  fi
  printf run >"$CTL/alive"
  TOKEN="$(scripts/res-lock.sh hold oe --label "$1" --heartbeat-file "$CTL/alive" --heartbeat-max "$HB_MAX")" || {
    local rc=$?
    echo stop >"$CTL/alive"
    return "$rc"
  }
  SLOT=own
}

# drop_slot TOKEN SLOT: release a slot owned by this script; a borrowed slot is left alone.
drop_slot() {
  [ -z "$1" ] || [ "$2" = borrowed ] || scripts/res-lock.sh release "$1" >/dev/null
}

cmd_serve() {
  local dir d
  while [ $# -gt 0 ]; do
    case "$1" in
      --app-mount)
        dir="$(check_app_mount "${2:-}")" || die "--app-mount '${2:-}' rejected"
        for d in "${APP_MOUNTS[@]}"; do
          [ "${d##*/}" != "${dir##*/}" ] || die "--app-mount: app '${dir##*/}' given twice"
        done
        APP_MOUNTS+=("$dir")
        shift 2
        ;;
      *) die "unknown serve argument: '$1'" ;;
    esac
  done
  DB="${SANDBOX_DB:-}"
  sandbox_check_db "$DB" || die "invalid SANDBOX_DB: '$DB' (^karat_m6(s|g|r|v)NN_(oe|fx|nsref|aN*)\$)"
  need_port http SANDBOX_HTTP_PORT
  need_port redis SANDBOX_REDIS_PORT
  HPORT="$SANDBOX_HTTP_PORT"
  RPORT="$SANDBOX_REDIS_PORT"
  [ -z "${SANDBOX_SOCKETIO_PORT:-}" ] || sandbox_check_port socketio "$SANDBOX_SOCKETIO_PORT" "$STAGE" ||
    die "SANDBOX_SOCKETIO_PORT is outside the port table M6-D6 for stage $STAGE: '$SANDBOX_SOCKETIO_PORT'"
  local alive
  alive="$(sandbox_alive_names "$PREFIX")"
  [ -z "$alive" ] || die "containers of stage $STAGE are still alive: $(echo "$alive" | tr '\n' ' ')(run down first)"
  oracle_running || die "the oracle (MariaDB 3320) is not running"
  IMAGE="${SANDBOX_IMAGE:-$ORACLE_IMAGE}"
  NAME="$PREFIX-$$"
  take_slot "OE-$STAGE" || {
    local rc=$?
    echo "oracle-sandbox: OE slot not acquired (res-lock.sh code $rc); report to ORCH" >&2
    exit 3
  }
  {
    printf 'name=%s\ntoken=%s\nslot=%s\ndb=%s\nhttp=%s\nredis=%s\nsocketio=%s\nimage=%s\n' "$NAME" "$TOKEN" \
      "$SLOT" "$DB" "$HPORT" "$RPORT" "${SANDBOX_SOCKETIO_PORT:-}" "$IMAGE"
    for d in "${APP_MOUNTS[@]}"; do printf 'appmount=%s\n' "$d"; done
  } >"$STATE"
  # Failed halfway: stop what is already running through the control file and release the slot.
  trap 'rc=$?; [ $rc = 0 ] || { echo stop >"$CTL/alive" 2>/dev/null; drop_slot "$TOKEN" "$SLOT" 2>/dev/null; }' EXIT
  # The stdout of serve has only `export …` lines for `eval "$(oracle-sandbox.sh serve)"`; progress messages (snapshot
  # import, reset_karat_files) go to stderr.
  prepare_db >&2
  touch "$CTL/alive"
  prepare_sites >&2
  touch "$CTL/alive"
  start_redis "$NAME-redis"
  start_backend "$NAME"
  start_nginx "$NAME-nginx"
  wait_ping || fail "backend $NAME does not answer ping through nginx (log $WORK/sites/$SITE/logs/oe-gunicorn.log," \
    "$WORK/run/nginx.log)"
  sandbox_bind_ok "$HPORT" || fail "HTTP $HPORT is not bound only to 127.0.0.1: $(ss -ltnH "sport = :$HPORT")"
  sandbox_bind_ok "$RPORT" || fail "Redis $RPORT is not bound only to 127.0.0.1: $(ss -ltnH "sport = :$RPORT")"
  scripts/res-lock.sh held "$TOKEN" ||
    fail "OE slot $TOKEN was released during serve (heartbeat older than $HB_MAX seconds)"
  trap - EXIT
  echo "OE $NAME ready: http://127.0.0.1:$HPORT (Host $SITE), Redis 127.0.0.1:$RPORT, DB $DB, work $WORK" >&2
  [ "${#APP_MOUNTS[@]}" -eq 0 ] || echo "app-mount read-only: ${APP_MOUNTS[*]}" >&2
  echo "heartbeat every <= 5 minutes: SANDBOX_STAGE=$STAGE scripts/oracle-sandbox.sh heartbeat" >&2
  echo "export DIFFTEST_ORACLE_KIND=oe"
  echo "export DIFFTEST_ORACLE_URL=http://127.0.0.1:$HPORT"
  echo "export DIFFTEST_ORACLE_DB=mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$DB"
  echo "export DIFFTEST_ORACLE_REDIS=127.0.0.1:$RPORT"
  echo "export DIFFTEST_ORACLE_FILES=$WORK/sites/$SITE"
  # Playwright against an OE (docs/difftest.md "OE sebagai target Playwright"; review G1 G1B-2): without ORACLE_URL,
  # `E2E_TARGET_KIND=oe` is now rejected by e2e/tests/target-kind.ts, so both are printed together.
  echo "export E2E_TARGET_KIND=oe"
  echo "export ORACLE_URL=http://$SITE:$HPORT"
}

# require_oe: the OE of this stage is running (state + live backend); fills NAME, DB, HPORT, RPORT, IMAGE, APP_MOUNTS.
require_oe() {
  NAME="$(state_get name)"
  DB="$(state_get db)"
  HPORT="$(state_get http)"
  RPORT="$(state_get redis)"
  IMAGE="$(state_get image)"
  mapfile -t APP_MOUNTS < <(sed -n 's/^appmount=//p' "$STATE" 2>/dev/null)
  app_docker_args
  [ -n "$NAME" ] && [ -n "$(docker ps -q --filter "name=^$NAME\$")" ] ||
    die "the OE of stage $STAGE is not running (run serve first)"
  [ "$(cat "$CTL/alive" 2>/dev/null)" = run ] || die "the OE control file of stage $STAGE is not 'run'"
}

cmd_worker() {
  require_oe
  [ -z "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || die "worker $NAME-worker is already running"
  docker run -d --rm --name "$NAME-worker" --network host -v "$WORK/sites:$BENCH/sites" \
    -v "$CTL:/oe-ctl:ro" "${APP_ARGS[@]}" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      bench worker --queue short,default,long >>$BENCH/sites/$SITE/logs/oe-worker.log 2>&1 &
      w=\$!
      $(sandbox_heartbeat_loop 'kill -0 $w 2>/dev/null')
      kill -TERM \$w 2>/dev/null; wait \$w 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
  local i
  for i in $(seq 1 60); do
    [ -n "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || fail "worker $NAME-worker stopped at start"
    # RQ registers the worker in Redis (`rq:workers`) as soon as it is ready to accept jobs.
    if [ "$(docker exec "$NAME-redis" redis-cli -p "$RPORT" SCARD rq:workers 2>/dev/null)" -ge 1 ] 2>/dev/null; then
      echo "worker $NAME-worker ready (queues short,default,long, Redis 127.0.0.1:$RPORT)" >&2
      return 0
    fi
    sleep 1
  done
  fail "worker $NAME-worker not registered in rq:workers within 60 seconds (log $WORK/sites/$SITE/logs/oe-worker.log)"
}

# write_bind127 FILE: the `node -r` wrapper for the OE's socket.io. Upstream `realtime/index.js` calls
# `server.listen(uds || port, cb)` without a host (binds all interfaces); in the OE every listen with a port is bound to
# 127.0.0.1 (a host given by the caller is replaced, the object form `{port}` gets a host). Tested by `--self-test`.
write_bind127() {
  cat >"$1" <<'JS'
// OE wrapper (docs/m5/plan.md M5-D18): realtime/index.js calls server.listen(port) without a host, so it binds
// all interfaces. In the OE every listen with a port is bound to 127.0.0.1.
const net = require("net");
const listen = net.Server.prototype.listen;
const isPort = (p) => typeof p === "number" || (typeof p === "string" && /^[0-9]+$/.test(p));
net.Server.prototype.listen = function (...args) {
  const p = args[0];
  if (isPort(p)) {
    if (typeof args[1] === "string") args[1] = "127.0.0.1";
    else args.splice(1, 0, "127.0.0.1");
  } else if (p && typeof p === "object" && p.path === undefined && p.port !== undefined) {
    args[0] = { ...p, host: "127.0.0.1" };
  }
  return listen.apply(this, args);
};
JS
  chmod a+r "$1"
}

cmd_socketio() {
  require_oe
  local sport
  sport="$(state_get socketio)"
  [ -n "$sport" ] || die "SANDBOX_SOCKETIO_PORT was not given to serve (socketio_port is not configured)"
  [ -z "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] || die "socketio $NAME-socketio is already running"
  port_in_use "$sport" && die "port conflict: 127.0.0.1:$sport (SANDBOX_SOCKETIO_PORT) is already in use"
  write_bind127 "$CTL/bind127.js"
  docker run -d --rm --name "$NAME-socketio" --network host -v "$WORK/sites:$BENCH/sites" \
    -v "$CTL:/oe-ctl:ro" "${APP_ARGS[@]}" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      node -r /oe-ctl/bind127.js apps/frappe/socketio.js >>$BENCH/sites/$SITE/logs/oe-socketio.log 2>&1 &
      n=\$!
      $(sandbox_heartbeat_loop 'kill -0 $n 2>/dev/null')
      kill -TERM \$n 2>/dev/null; wait \$n 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
  local i
  for i in $(seq 1 60); do
    [ -n "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] || fail "socketio $NAME-socketio stopped at start"
    if port_in_use "$sport"; then
      sandbox_bind_ok "$sport" || fail "socket.io $sport is not bound only to 127.0.0.1: $(ss -ltnH "sport = :$sport")"
      echo "socket.io $NAME-socketio ready at 127.0.0.1:$sport" >&2
      echo "export DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:$sport"
      return 0
    fi
    sleep 0.5
  done
  fail "socket.io $NAME-socketio does not listen on 127.0.0.1:$sport (log $WORK/sites/$SITE/logs/oe-socketio.log)"
}

cmd_backup() {
  require_oe
  docker exec -w "$BENCH" "$NAME" bench --site "$SITE" backup "$@"
  echo "backup in $WORK/sites/$SITE/private/backups" >&2
}

cmd_restore() {
  require_oe
  local file="$1" rel
  shift
  case "$file" in
    "$WORK/sites/"*) rel="${file#"$WORK/sites/"}" ;;
    /*) die "the restore file must be under $WORK/sites: $file" ;;
    *) rel="$SITE/$file" ;;
  esac
  case "$rel" in *..*) die "invalid restore path: $rel" ;; esac
  [ -f "$WORK/sites/$rel" ] || die "restore file does not exist: $WORK/sites/$rel"
  docker exec -w "$BENCH" "$NAME" bench --site "$SITE" --force restore "$BENCH/sites/$rel" \
    --db-root-username root --db-root-password "$ORACLE_DB_ROOT_PASSWORD" "$@"
  # The DB content is no longer the snapshot: the marker comment is removed so that the next serve imports again.
  _mariadb_root -e "ALTER DATABASE \`$DB\` COMMENT 'restore';" || true
}

# rq_finished_short CONTAINER: number of finished jobs of the short queue in the OE's Redis. Upstream RQ queue names
# have the bench as namespace: `<bench_id>:short` (frappe/utils/background_jobs.py: get_queue -> generate_qname;
# bench_id from frappe/__init__.py: get_bench_id = conf `bench_id` or the bench path), so the RQ finished registry is
# `rq:finished:<bench_id>:short`, not `rq:finished:short`. The OE's Redis is private, so KEYS in Lua is safe.
rq_finished_short() {
  docker exec "$1" redis-cli -p "$RPORT" EVAL \
    "local n = 0 for _, k in ipairs(redis.call('KEYS', ARGV[1])) do n = n + redis.call('ZCARD', k) end return n" \
    0 'rq:finished:*:short'
}

cmd_smoke() {
  require_oe
  local sport before after i hs out
  sport="$(state_get socketio)"
  [ -n "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || die "the worker is not running (oracle-sandbox.sh worker)"
  [ -n "$sport" ] && [ -n "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] ||
    die "socketio is not running (oracle-sandbox.sh socketio)"
  before="$(rq_finished_short "$NAME-redis")"
  # frappe.enqueue returns an rq Job, while `bench execute` prints the return value through json.dumps and fails with
  # TypeError for a Job (frappe/commands/utils.py: execute; traceback to stdout). With enqueue_after_commit=True enqueue
  # returns None and the job is registered when `bench execute` calls frappe.db.commit()
  # (frappe/utils/background_jobs.py: enqueue -> frappe.db.after_commit). `--kwargs` is evaluated as Python (True).
  out="$(docker exec -w "$BENCH" "$NAME" bench --site "$SITE" execute frappe.enqueue \
    --kwargs '{"method": "frappe.ping", "queue": "short", "enqueue_after_commit": True}' 2>&1)" ||
    fail "bench execute frappe.enqueue failed: $(printf '%s' "$out" | tail -n 3 | tr '\n' ' ')"
  after="$before"
  for i in $(seq 1 60); do
    after="$(rq_finished_short "$NAME-redis")"
    [ "$after" -gt "$before" ] 2>/dev/null && break
    sleep 1
  done
  [ "$after" -gt "$before" ] 2>/dev/null ||
    fail "job frappe.ping did not finish within 60 seconds (rq:finished:*:short $before -> $after)"
  echo "job: frappe.ping finished (rq:finished:*:short $before -> $after)" >&2
  hs="$(curl -fsS -m 5 -H "Host: $SITE" -H "Origin: http://$SITE" \
    "http://127.0.0.1:$sport/socket.io/?EIO=4&transport=polling" 2>&1)" || fail "socket.io handshake failed: $hs"
  case "$hs" in
    '0{"sid":'*) echo "socket.io: polling handshake ${hs:0:40}…" >&2 ;;
    *) fail "unknown socket.io handshake: ${hs:0:200}" ;;
  esac
}

# heartbeat_age: age of the last heartbeat in seconds (empty if the control file does not exist).
heartbeat_age() {
  local mt
  mt="$(stat -c %Y "$CTL/alive" 2>/dev/null)" || return 0
  echo $(($(date +%s) - mt))
}

cmd_heartbeat() {
  local age token
  [ "$(cat "$CTL/alive" 2>/dev/null)" = run ] || fail "OE of stage $STAGE not running (control file is not 'run')"
  # A heartbeat past the limit is not refreshed: the containers are exiting and the slot is being released, so a `touch`
  # here could keep containers alive without a slot.
  age="$(heartbeat_age)"
  [ "$age" -le "$HB_MAX" ] ||
    fail "the heartbeat of the OE of stage $STAGE stopped $age seconds ago (> $HB_MAX): the OE and its slot are" \
      "released; down --drop, then serve"
  touch "$CTL/alive"
  [ -n "$(sandbox_alive_names "$PREFIX")" ] ||
    fail "the control file is 'run' but no container $PREFIX-* is alive"
  token="$(state_get token)"
  [ -z "$token" ] || scripts/res-lock.sh held "$token" ||
    fail "the OE slot of stage $STAGE ($token) is already released while its containers are alive; down --drop, then serve"
}

cmd_down() {
  local drop=0 i db
  [ "${1:-}" = --drop ] && drop=1
  [ ! -d "$CTL" ] || echo stop >"$CTL/alive"
  for i in $(seq 1 $((HB_POLL * 4 + 60))); do
    [ -n "$(sandbox_alive_names "$PREFIX")" ] || break
    sleep 1
  done
  [ -z "$(sandbox_alive_names "$PREFIX")" ] ||
    fail "containers still alive after stop: $(sandbox_alive_names "$PREFIX" | tr '\n' ' ')"
  drop_slot "$(state_get token)" "$(state_get slot)" || true
  if [ "$drop" = 1 ]; then
    db="$(state_get db)"
    db="${db:-${SANDBOX_DB:-}}"
    if [ -n "$db" ]; then
      sandbox_check_db "$db" || die "invalid DB in the state: '$db'"
      _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`; DROP USER IF EXISTS '$db'@'%';
        DROP USER IF EXISTS '$db'@'10.0.2.1';"
      echo "DB $db and its user dropped" >&2
    fi
    rm -rf "$WORK" 2>/dev/null ||
      echo "oracle-sandbox: $WORK cannot be deleted (report it in the Lingkungan section of the handoff)" >&2
  else
    sed -i '/^token=/d' "$STATE" 2>/dev/null || true
  fi
  echo "OE of stage $STAGE stopped" >&2
}

cmd_redis_restart() {
  local secs="${1:-0}"
  [[ "$secs" =~ ^[0-9]{1,3}$ ]] && [ "$secs" -le 120 ] || die "redis-restart: 0-120 seconds, not '$secs'"
  require_oe
  restart_redis "$NAME-redis" "$secs"
  echo "Redis $NAME-redis restarted (down for $secs seconds), cache and queues empty" >&2
}

# restart_redis CONTAINER SECONDS
restart_redis() {
  docker exec "$1" redis-cli -p "$RPORT" shutdown nosave >/dev/null 2>&1 || true
  sleep "$2"
  docker exec "$1" sh -c "$(redis_server_cmd)" >/dev/null || fail "Redis $1 cannot be started again"
  wait_redis "$1"
}

cmd_exec() {
  local name
  name="$(state_get name)"
  [ -n "$name" ] && [ -n "$(docker ps -q --filter "name=^$name\$")" ] || fail "the OE of stage $STAGE is not running"
  docker exec -i -w "$BENCH" "$name" "$@"
}

cmd_status() {
  echo "stage $STAGE, work $WORK"
  [ -f "$STATE" ] && sed 's/^token=.*/token=<present>/' "$STATE"
  local token
  token="$(state_get token)"
  echo "control: $(cat "$CTL/alive" 2>/dev/null || echo '-'), last heartbeat $(heartbeat_age) seconds ago"
  echo "slot: $([ -n "$token" ] && scripts/res-lock.sh held "$token" && echo held || echo released)"
  echo "container: $(sandbox_alive_names "$PREFIX" | tr '\n' ' ')"
}

# --- self-test ----------------------------------------------------------------------------------------------------
st_pass=0
st_fail=0
check() {
  local what="$1"
  shift
  if "$@"; then st_pass=$((st_pass + 1)); else st_fail=$((st_fail + 1)); echo "  FAILED: $what" >&2; fi
}
not() { ! "$@"; }
quiet() { "$@" 2>/dev/null; }

# self_test_nginx: behaviour of the oracle's nginx that Werkzeug does not have (K-M6-22), with a fake backend on a unix
# socket that answers with X-Accel-Redirect to a private file and echoes the X-Forwarded-For it receives.
self_test_nginx() {
  local bp out
  python3 -I -c 'import http.server, os, socketserver, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("X-Accel-Redirect", "/protected/private/files/test.txt")
        self.send_header("Set-Cookie", "xff=" + self.headers.get("X-Forwarded-For", "-"))
        self.end_headers()
    def address_string(self): return "-"
    def log_message(self, *a): pass
s = socketserver.UnixStreamServer(sys.argv[1], H)
os.chmod(sys.argv[1], 0o777)
s.serve_forever()' "$WORK/run/backend.sock" &
  bp=$!
  for _ in $(seq 1 50); do [ -S "$WORK/run/backend.sock" ] && break; sleep 0.1; done
  out="$(curl -s -m 5 -D - -H "Host: $SITE" -H 'Range: bytes=0-1,3-4' -H 'X-Forwarded-For: 198.51.100.7' \
    "http://127.0.0.1:$HPORT/private/files/test.txt" | tr -d '\r')" || true
  check "nginx: multiple Range of a private file gives 206" grep -q '^HTTP/1.1 206 ' <<<"$out"
  check "nginx: multipart/byteranges" grep -qi '^content-type: multipart/byteranges; boundary=' <<<"$out"
  check "nginx: all image assets, also node_modules outside Karat's allow list" \
    curl -fsS -m 5 -o /dev/null -H "Host: $SITE" "http://127.0.0.1:$HPORT/assets/frappe/node_modules/lodash/package.json"
  check "nginx: the client's X-Forwarded-For is ignored as in the live oracle" grep -qi '^set-cookie: xff=127.0.0.1$' <<<"$out"
  kill "$bp" 2>/dev/null || true
  wait "$bp" 2>/dev/null || true
  rm -f "$WORK/run/backend.sock"
}

self_test() {
  local d db st kp
  local http="${ST_HTTP:-20799}" redis="${ST_REDIS:-20899}"
  # The stage's OE env in the caller's shell is left out (a socket.io port of another stage is rejected before the
  # message under test).
  unset SANDBOX_SOCKETIO_PORT SANDBOX_SLOT_TOKEN
  mkdir -p "$REPO/target"
  d="$(mktemp -d "$REPO/target/oe-selftest.XXXXXX")"
  # DB regex (M6-D7) and stage.
  for db in karat_m6s02_oe karat_m6g10_oe karat_m6r01_fx karat_m6s07_nsref karat_m6s16_a6a karat_m6s22_a5x karat_m6s19_a2 \
    karat_m6v31_oe karat_m6g23_oe karat_citest_a5b karat_citest_m6oe karat_citest_m6a6a; do
    check "DB accepted $db" sandbox_check_db "$db"
  done
  for db in _3e181f3821d6dfc2 karat_dev karat_difftest karat_pristine karat_uji karat_citest karat_m6s02 karat_m6s02_oe2 \
    "karat_m6s02_oe;x" karat_m6g1_oe karat_m6v1_oe karat_m6x31_oe karat_m6v31_oe_x karat_m6g2-fix-c_oe karat_m6s02_A5x \
    karat_m6s07_ns karat_m6s16_a karat_m6s16_a66 karat_citest_m6 karat_citest_A5b karat_citest_m6_x karat_citest_oe \
    karat_m5s02_oe karat_m5g23_oe; do
    check "DB rejected $db" not sandbox_check_db "$db"
  done
  # K-M5-37 and the stages G<n>-fix[-<x>] (G2-fix-c, review G2 section 4.4).
  for st in s02 g2 g2-fix g2-fix-c g5-fix-a v31 v01 r24 ci ci1 ci2; do
    check "stage $st accepted" sandbox_check_stage "$st"
  done
  for st in S02 x g6-fix g2-fix-cc g2-fix- g2-fixc g2fix v1 v100 G2-fix-c "g2-fix-c;x" g2-fix-c/x ci3 ci-1; do
    check "stage $st rejected" not sandbox_check_stage "$st"
  done
  # Port table M6-D6: `<kind>:<port>:<stage>`.
  for kp in http:20702:s02 redis:20802:s02 socketio:20902:s02 http:20707:s07 http:20751:g1 redis:20859:g2-fix \
    socketio:20950:g2-fix-c http:20760:r06 redis:20869:v31 http:20080:ci1 redis:20081:ci1 socketio:20082:ci1 \
    http:20095:ci redis:20096:ci socketio:20097:ci2; do
    IFS=: read -r a b c <<<"$kp"
    check "port accepted $kp" sandbox_check_port "$a" "$b" "$c"
  done
  # Forbidden for all stages: the live oracle and Karat (8020-8025, 8024 belongs to the user), the M5 Redis 16398,
  # 20241, the Redis of other services, M5 ports.
  for b in 8020 8021 8022 8023 8024 8025 16398 20241 6320 6379 6380 11000 13000 19702 19802 19902; do
    for st in s02 g1 r01 v01 ci ci1; do
      for a in http redis socketio; do
        check "forbidden port $a:$b:$st" not sandbox_check_port "$a" "$b" "$st"
      done
    done
  done
  # Valid ports of another class or stage, swapped kinds, and forms that are not numbers.
  for kp in http:20703:s02 http:20802:s02 redis:20702:s02 http:20080:s02 http:20095:g1 http:20702:ci http:20751:s02 \
    http:20702:g1 http:20751:r01 http:20761:g1 redis:20080:ci socketio:20096:ci http:20303:s03 "http:20702;x:s02" \
    http::s02 gopher:20702:s02 http:20702:zz; do
    IFS=: read -r a b c <<<"$kp"
    check "port rejected $kp" not sandbox_check_port "$a" "$b" "$c"
  done
  # serve fails fast (code 2) before docker/slot: invalid DB, forbidden port, port conflict, live containers of the
  # stage.
  local out rc
  # serve_s99 [VAR=value...] [-- serve arguments]: `serve` of the test stage s99 with a temporary work directory.
  serve_s99() {
    local env=()
    while [ $# -gt 0 ] && [ "$1" != -- ]; do env+=("$1"); shift; done
    [ $# -eq 0 ] || shift
    env SANDBOX_STAGE=s99 SANDBOX_DB=karat_m6s99_oe SANDBOX_HTTP_PORT="$http" SANDBOX_REDIS_PORT="$redis" \
      SANDBOX_WORK="$d/w" "${env[@]}" "$REPO/scripts/oracle-sandbox.sh" serve "$@" 2>&1
  }
  set +e
  out="$(serve_s99 SANDBOX_DB=karat_dev)"
  rc=$?
  check "serve wrong DB code 2" [ "$rc" = 2 ]
  check "serve wrong DB message" grep -q "invalid SANDBOX_DB" <<<"$out"
  for kp in SANDBOX_HTTP_PORT=8020 SANDBOX_HTTP_PORT=8025 SANDBOX_REDIS_PORT=16398; do
    out="$(serve_s99 ST_X=1 "$kp")"
    rc=$?
    check "serve $kp code 2" [ "$rc" = 2 ]
    check "serve $kp message" grep -q "${kp%%=*} is invalid or outside the port table M6-D6 for stage s99" <<<"$out"
  done
  python3 -I -c 'import socket,sys,time
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", int(sys.argv[1])))
s.listen(1); open(sys.argv[2], "w").close(); time.sleep(20)' "$http" "$d/listening" &
  local lp=$!
  for _ in $(seq 1 50); do [ -e "$d/listening" ] && break; sleep 0.1; done
  out="$(serve_s99)"
  rc=$?
  kill "$lp" 2>/dev/null
  wait "$lp" 2>/dev/null
  check "port conflict code 2" [ "$rc" = 2 ]
  check "port conflict message" grep -q "port conflict" <<<"$out"
  # Fake docker: `ps` prints fixed names, `run` records its arguments (one per line) to $FAKE_DOCKER_LOG.
  mkdir -p "$d/bin"
  cat >"$d/bin/docker" <<'SH'
#!/bin/sh
case "$1" in
  ps) printf '%s\n' karat-m6-s99-oe-4242-redis karat-m6-s992-oe-1 karat-m6-g2-fix-c-oe-7 karat-m6-ci1-oe-8 karat-m5-s98-oe-9 ;;
  run) printf '%s\n' "$@" >"${FAKE_DOCKER_LOG:-/dev/null}" ;;
  *) exit 9 ;;
esac
SH
  chmod +x "$d/bin/docker"
  out="$(PATH="$d/bin:$PATH" serve_s99)"
  rc=$?
  check "duplicate container code 2" [ "$rc" = 2 ]
  check "duplicate container message" grep -q "still alive: karat-m6-s99-oe-4242-redis (run down" <<<"$out"
  for kp in s992:karat-m6-s992-oe-1 g2: g2-fix-c:karat-m6-g2-fix-c-oe-7 ci: ci1:karat-m6-ci1-oe-8 s98:; do
    out="$(PATH="$d/bin:$PATH"; sandbox_alive_names "karat-m6-${kp%%:*}-oe")"
    check "container names of stage ${kp%%:*} are not mixed up" [ "$out" = "${kp#*:}" ]
  done
  # app-mount (M6-D7): valid forms, rejections, read-only mount and PYTHONPATH in all bench containers.
  mkdir -p "$d/oe/demo_app/demo_app" "$d/oe/other_app/other_app" "$d/oe/frappe/frappe" "$d/oe/Demo/Demo" "$d/oe/empty"
  for a in demo_app other_app frappe Demo; do
    touch "$d/oe/$a/$a/__init__.py" "$d/oe/$a/$a/hooks.py" "$d/oe/$a/$a/modules.txt"
  done
  chmod -R a+rX "$d/oe"
  check "app-mount valid" [ "$(check_app_mount "$d/oe/demo_app/")" = "$(realpath "$d/oe/demo_app")" ]
  for a in frappe Demo empty missing; do
    check "app-mount $a rejected" not quiet check_app_mount "$d/oe/$a"
  done
  cp -r "$d/oe/other_app" "$d/oe/a:b"
  check "app-mount path with ':' rejected" not quiet check_app_mount "$d/oe/a:b"
  rm "$d/oe/other_app/other_app/hooks.py"
  check "app-mount without hooks.py rejected" not quiet check_app_mount "$d/oe/other_app"
  touch "$d/oe/other_app/other_app/hooks.py"
  chmod 0600 "$d/oe/other_app/other_app/hooks.py"
  check "app-mount file not readable by the container rejected" not quiet check_app_mount "$d/oe/other_app"
  chmod 0644 "$d/oe/other_app/other_app/hooks.py"
  out="$(serve_s99 -- --app-mount "$d/oe/frappe")"
  rc=$?
  check "serve --app-mount frappe code 2" [ "$rc" = 2 ]
  check "serve --app-mount frappe message" grep -q "an app of the image must not be hidden" <<<"$out"
  out="$(serve_s99 -- --app-mount "$d/oe/demo_app" --app-mount "$d/oe/demo_app/")"
  check "serve duplicate --app-mount rejected" grep -q "given twice" <<<"$out"
  out="$(serve_s99 -- --app-mont x)"
  check "serve unknown argument rejected" grep -q "unknown serve argument" <<<"$out"
  out="$(
    PATH="$d/bin:$PATH"
    mkdir -p "$d/ctl"
    export FAKE_DOCKER_LOG="$d/run.log"
    WORK="$d/w" CTL="$d/ctl" IMAGE=x HPORT="$http" APP_MOUNTS=("$d/oe/demo_app" "$d/oe/other_app")
    start_backend test
    tr '\n' ' ' <"$d/run.log"
  )"
  check "app-mount backend: read-only mount" grep -qF -- \
    "-v $d/oe/demo_app:$BENCH/apps/demo_app:ro -v $d/oe/other_app:$BENCH/apps/other_app:ro " <<<"$out"
  check "app-mount backend: PYTHONPATH" grep -qF -- "-e PYTHONPATH=$BENCH/apps/demo_app:$BENCH/apps/other_app " <<<"$out"
  check "backend: gunicorn frappe.app:application on a unix socket, not a port" \
    grep -qE -- "--config=/oe-ctl/oe_gunicorn.py .*--bind=unix:/oe-run/backend.sock .* frappe.app:application " <<<"$out"
  check "backend: X-Forwarded-Proto is not trusted" [ "$(cat "$d/ctl/oe_gunicorn.py")" = 'secure_scheme_headers = {}' ]
  out="$(APP_MOUNTS=(); app_docker_args; echo "${#APP_ARGS[@]}")"
  check "without app-mount no extra docker options" [ "$out" = 0 ]
  # worker and socketio use APP_ARGS filled by require_oe from the state (the same source as the backend).
  check "worker and socketio use APP_ARGS" \
    [ "$(grep -c '"\${APP_ARGS\[@\]}" --entrypoint' scripts/oracle-sandbox.sh)" = 3 ]
  # The heartbeat guard cannot be weakened through the env (review G1 G1B-3): upper limits and number form; the script
  # rejects a wrong env with code 2.
  check "heartbeat 900/5 valid" heartbeat_env_ok 900 5
  check "heartbeat 1/1 valid (test)" heartbeat_env_ok 1 1
  check "heartbeat 900/60 valid" heartbeat_env_ok 900 60
  check "heartbeat 901 rejected" not heartbeat_env_ok 901 5
  check "heartbeat 999999 rejected" not heartbeat_env_ok 999999 5
  check "heartbeat 0 rejected" not heartbeat_env_ok 0 5
  check "heartbeat 0900 rejected" not heartbeat_env_ok 0900 5
  check "heartbeat -1 rejected" not heartbeat_env_ok -1 5
  check "heartbeat not a number rejected" not heartbeat_env_ok '900 ]; sleep 1; [ 1' 5
  check "poll 61 rejected" not heartbeat_env_ok 900 61
  check "poll 3600 rejected" not heartbeat_env_ok 900 3600
  check "poll 0 rejected" not heartbeat_env_ok 900 0
  out="$(SANDBOX_HEARTBEAT_MAX=999999 SANDBOX_STAGE=s99 SANDBOX_DB=karat_m6s99_oe "$REPO/scripts/oracle-sandbox.sh" status 2>&1)"
  rc=$?
  check "SANDBOX_HEARTBEAT_MAX=999999 code 2" [ "$rc" = 2 ]
  check "SANDBOX_HEARTBEAT_MAX=999999 message" grep -q "SANDBOX_HEARTBEAT_MAX ('999999') must be an integer 1-900" <<<"$out"
  out="$(SANDBOX_HEARTBEAT_POLL=3600 SANDBOX_STAGE=s99 SANDBOX_DB=karat_m6s99_oe "$REPO/scripts/oracle-sandbox.sh" status 2>&1)"
  rc=$?
  check "SANDBOX_HEARTBEAT_POLL=3600 code 2" [ "$rc" = 2 ]
  # Heartbeat-bound slot (M6-D7): temporary lock directory and memory numbers, without a real OE slot and without
  # docker.
  local tok
  STAGE=s99
  WORK="$d/slot"
  CTL="$WORK/ctl"
  STATE="$WORK/state"
  mkdir -p "$CTL"
  printf 'MemAvailable: 8000000 kB\n' >"$d/meminfo"
  printf 'pswpin 0\n' >"$d/vmstat"
  export RES_LOCK_DIR="$d/locks" RES_LOCK_MEMINFO="$d/meminfo" RES_LOCK_VMSTAT="$d/vmstat" RES_LOCK_VMSTAT2="$d/vmstat"
  export RES_LOCK_WAIT=0
  # sandbox_s99 MODE...: other modes of this script for the test stage with a temporary work directory and a fake
  # docker.
  sandbox_s99() {
    PATH="$d/bin:$PATH" SANDBOX_STAGE=s99 SANDBOX_WORK="$WORK" "$REPO/scripts/oracle-sandbox.sh" "$@" 2>&1
  }
  HB_MAX=4
  take_slot test 2>/dev/null
  tok="$TOKEN"
  printf 'token=%s\nslot=%s\n' "$TOKEN" "$SLOT" >"$STATE"
  check "take_slot creates the control file 'run'" [ "$(cat "$CTL/alive")" = run ]
  check "take_slot: own slot" [ "$SLOT" = own ]
  rc=0
  for _ in 1 2 3; do
    sleep 2
    sandbox_s99 heartbeat >/dev/null || rc=1
  done
  check "slot and heartbeat survive while the heartbeat is fresh (6 s > HB_MAX 4)" [ "$rc" = 0 ]
  # The heartbeat stops: the slot is released by itself within HB_MAX + the check interval, without `down`.
  local t0=$SECONDS
  for _ in $(seq 1 150); do scripts/res-lock.sh held "$tok" || break; sleep 0.1; done
  check "heartbeat stopped: the OE slot is released by itself" not scripts/res-lock.sh held "$tok"
  check "heartbeat stopped: the slot is not released immediately" [ $((SECONDS - t0)) -ge 3 ]
  check "a released slot can be taken by another stage" scripts/res-lock.sh run oe -- true
  out="$(SANDBOX_HEARTBEAT_MAX=4 sandbox_s99 heartbeat)"
  rc=$?
  check "late heartbeat code 1" [ "$rc" = 1 ]
  check "late heartbeat does not refresh the control file" grep -q "stopped [0-9]* seconds ago (> 4)" <<<"$out"
  out="$(sandbox_s99 heartbeat)"
  rc=$?
  check "heartbeat with a released slot code 1" [ "$rc" = 1 ]
  check "heartbeat with a released slot message" grep -q "already released while its containers are alive" <<<"$out"
  # Borrowed slot (SANDBOX_SLOT_TOKEN, ci.sh full): used without a new slot and not released by `down`.
  tok="$(scripts/res-lock.sh hold oe --label ci 2>/dev/null)"
  out="$(SANDBOX_SLOT_TOKEN="$tok"; take_slot test 2>/dev/null; echo "$TOKEN $SLOT"; drop_slot "$TOKEN" "$SLOT")"
  check "borrowed slot is used" [ "$out" = "$tok borrowed" ]
  check "borrowed slot is not released" scripts/res-lock.sh held "$tok"
  check "borrowed slot: only one slot is in use" scripts/res-lock.sh run oe -- true
  scripts/res-lock.sh release "$tok" 2>/dev/null
  out="$(SANDBOX_SLOT_TOKEN="$tok"; take_slot test 2>&1)"
  rc=$?
  check "borrowed slot that is already released is rejected with code 2" [ "$rc" = 2 ]
  # Slots full: serve fails with code 3 through take_slot, control file `stop`.
  out="$(scripts/res-lock.sh hold oe 2>/dev/null) $(scripts/res-lock.sh hold oe 2>/dev/null)"
  (take_slot test 2>/dev/null)
  rc=$?
  check "slots full: take_slot code 3" [ "$rc" = 3 ]
  check "slots full: control file stop" [ "$(cat "$CTL/alive")" = stop ]
  for tok in $out; do scripts/res-lock.sh release "$tok" 2>/dev/null; done
  unset RES_LOCK_DIR RES_LOCK_MEMINFO RES_LOCK_VMSTAT RES_LOCK_VMSTAT2 RES_LOCK_WAIT
  set -e
  # Heartbeat guard and bind with a temporary Redis (without the oracle image, without an OE slot).
  PREFIX="karat-m6-st$$-oe"
  CTL="$d/ctl"
  RPORT="$redis"
  mkdir -p "$CTL"
  HPORT="$http"
  WORK="$d/ngx"
  IMAGE="${SANDBOX_IMAGE:-$ORACLE_IMAGE}"
  mkdir -p "$WORK/run" "$WORK/sites/assets" "$WORK/sites/$SITE"/{public/files,private/files}
  echo file-content >"$WORK/sites/$SITE/private/files/test.txt"
  chmod -R a+rwX "$d"
  link_assets
  link_assets
  check "link_assets: the old directory is replaced by a link, safe to repeat" \
    [ "$(readlink "$WORK/sites/assets") $(ls "$WORK/sites" | tr '\n' ' ')" = "$BENCH/assets assets $SITE " ]
  if port_in_use "$RPORT" || port_in_use "$HPORT" || ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
    echo "  SKIP heartbeat test: 127.0.0.1:$RPORT or :$HPORT in use, or no image $IMAGE" >&2
    st_fail=$((st_fail + 1))
  else
    HB_MAX=6
    HB_POLL=1
    printf run >"$CTL/alive"
    start_redis "$PREFIX-1-redis"
    check "bind Redis 127.0.0.1 (ss)" sandbox_bind_ok "$RPORT"
    touch "$CTL/alive"
    (start_nginx "$PREFIX-1-nginx") || true
    check "bind nginx only 127.0.0.1 (ss)" sandbox_bind_ok "$HPORT"
    check "containers listed, including nginx" \
      [ "$(sandbox_alive_names "$PREFIX" | sort | tr '\n' ' ')" = "$PREFIX-1-nginx $PREFIX-1-redis " ]
    # Expired heartbeat: without touch, the container exits by itself (--rm removes it).
    local gone=0
    touch "$CTL/alive"
    t0=$SECONDS
    for _ in $(seq 1 30); do
      [ -n "$(sandbox_alive_names "$PREFIX")" ] || { gone=1; break; }
      sleep 1
    done
    check "expired heartbeat stops the container" [ "$gone" = 1 ]
    check "expired heartbeat is not immediate" [ $((SECONDS - t0)) -ge 3 ]
    check "Redis port is free" not port_in_use "$RPORT"
    check "expired heartbeat: nginx port is free" not port_in_use "$HPORT"
    # down = write stop: the container exits even though the heartbeat is still fresh.
    printf run >"$CTL/alive"
    HB_MAX=900
    start_redis "$PREFIX-2-redis"
    (start_nginx "$PREFIX-2-nginx") || true
    self_test_nginx
    # smoke count: only the registry of the short queue with the bench namespace (generate_qname) is counted.
    docker exec "$PREFIX-2-redis" sh -c "redis-cli -p $RPORT ZADD rq:finished:home-frappe-frappe-bench:short 1 a 2 b \
      && redis-cli -p $RPORT ZADD rq:finished:short 1 c 2 d 3 e && redis-cli -p $RPORT ZADD rq:finished:b:default 1 f" \
      >/dev/null
    check "rq_finished_short only <bench_id>:short" [ "$(rq_finished_short "$PREFIX-2-redis")" = 2 ]
    # redis-restart: a new, empty server (another run_id), still on 127.0.0.1, in the same container.
    out="$(docker exec "$PREFIX-2-redis" redis-cli -p "$RPORT" INFO server | grep '^run_id')"
    restart_redis "$PREFIX-2-redis" 1
    check "redis-restart: new server" \
      [ "$(docker exec "$PREFIX-2-redis" redis-cli -p "$RPORT" INFO server | grep '^run_id')" != "$out" ]
    check "redis-restart: empty" [ "$(docker exec "$PREFIX-2-redis" redis-cli -p "$RPORT" DBSIZE)" = 0 ]
    check "redis-restart: bind 127.0.0.1" sandbox_bind_ok "$RPORT"
    for i in -1 121 x "1;id"; do
      check "redis-restart '$i' rejected" not eval '(cmd_redis_restart "$i") 2>/dev/null'
    done
    echo stop >"$CTL/alive"
    gone=0
    for _ in $(seq 1 15); do
      [ -n "$(sandbox_alive_names "$PREFIX")" ] || { gone=1; break; }
      sleep 1
    done
    check "stop stops the container" [ "$gone" = 1 ]
    check "stop: nginx port is free" not port_in_use "$HPORT"
    # nginx does not come up (port taken first by another process): start_nginx fails with code 1 and the cause from the
    # nginx log.
    printf run >"$CTL/alive"
    python3 -I -c 'import socket,sys,time
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", int(sys.argv[1])))
s.listen(9); open(sys.argv[2], "w").close(); time.sleep(40)' "$HPORT" "$d/l3" &
    lp=$!
    for _ in $(seq 1 50); do [ -e "$d/l3" ] && break; sleep 0.1; done
    rc=0
    out="$( (start_nginx "$PREFIX-3-nginx") 2>&1)" || rc=$?
    check "nginx does not come up: code 1" [ "$rc" = 1 ]
    check "nginx does not come up: the message gives the cause ($out)" \
      grep -q "FAILED: nginx $PREFIX-3-nginx did not come up at 127.0.0.1:$HPORT: .*Address already in use" <<<"$out"
    # stop while nginx is still trying to bind the port (no nginx.pid yet), then the port becomes free: the container
    # still exits.
    (start_nginx "$PREFIX-4-nginx") >/dev/null 2>&1 &
    for _ in $(seq 1 50); do [ -n "$(sandbox_alive_names "$PREFIX")" ] && break; sleep 0.1; done
    echo stop >"$CTL/alive"
    sleep 1.5
    kill "$lp" 2>/dev/null || true
    wait 2>/dev/null || true
    gone=0
    for _ in $(seq 1 15); do
      [ -n "$(sandbox_alive_names "$PREFIX")" ] || { gone=1; break; }
      sleep 1
    done
    check "stop while nginx is starting: the container exits" [ "$gone" = 1 ]
    # A bind to 0.0.0.0 is detected.
    python3 -I -c 'import socket,sys,time
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("0.0.0.0", int(sys.argv[1])))
s.listen(1); open(sys.argv[2], "w").close(); time.sleep(5)' "$RPORT" "$d/l2" &
    lp=$!
    for _ in $(seq 1 50); do [ -e "$d/l2" ] && break; sleep 0.1; done
    check "bind 0.0.0.0 rejected (ss)" not sandbox_bind_ok "$RPORT"
    kill "$lp" 2>/dev/null || true
    wait "$lp" 2>/dev/null || true
  fi
  # socket.io wrapper: the upstream listen form (`listen(port, cb)`, port from JSON = a number) and its variants are
  # bound to 127.0.0.1 (the host's node; the self-test does not use the oracle image).
  local node_bin
  node_bin="$(command -v node || ls -1d "$HOME"/.nvm/versions/node/*/bin/node 2>/dev/null | tail -n 1 || true)"
  if [ -z "$node_bin" ]; then
    echo "  SKIP bind127.js test: no node" >&2
    st_fail=$((st_fail + 1))
  else
    write_bind127 "$d/bind127.js"
    out="$(timeout 20 "$node_bin" -r "$d/bind127.js" -e '
const http = require("http");
const forms = [(s, cb) => s.listen(0, cb), (s, cb) => s.listen("0", cb), (s, cb) => s.listen(0, "0.0.0.0", cb),
  (s, cb) => s.listen({ port: 0 }, cb)];
const out = [];
const next = (i) => {
  if (i === forms.length) return console.log(out.join(" "));
  const s = http.createServer();
  forms[i](s, () => { out.push(s.address().address); s.close(() => next(i + 1)); });
};
next(0);' 2>&1)" || true
    check "bind127.js binds 127.0.0.1 ($out)" [ "$out" = "127.0.0.1 127.0.0.1 127.0.0.1 127.0.0.1" ]
  fi
  rm -rf "$d"
  echo "oracle-sandbox --self-test: $st_pass passed, $st_fail failed"
  [ "$st_fail" = 0 ]
}

mode="${1:-}"
[ $# -gt 0 ] && shift
case "$mode" in
  --self-test) self_test ;;
  serve) setup_env; cmd_serve "$@" ;;
  redis-restart) setup_env; cmd_redis_restart "$@" ;;
  heartbeat) setup_env; cmd_heartbeat ;;
  down) setup_env; cmd_down "$@" ;;
  exec) setup_env; [ $# -gt 0 ] || die "exec needs a command"; cmd_exec "$@" ;;
  status) setup_env; cmd_status ;;
  worker) setup_env; cmd_worker ;;
  socketio) setup_env; cmd_socketio ;;
  backup) setup_env; cmd_backup "$@" ;;
  smoke) setup_env; cmd_smoke ;;
  restore) setup_env; [ $# -gt 0 ] || die "restore needs a file"; cmd_restore "$@" ;;
  *) sed -n '/^#   scripts\/oracle-sandbox.sh serve/,/--self-test$/p' "$0" >&2; exit 2 ;;
esac
