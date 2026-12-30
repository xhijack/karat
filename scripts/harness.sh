# shellcheck shell=bash
# Shared functions of the difftest and e2e-karat harness. Used through `source scripts/harness.sh` from the
# repo root by scripts/difftest.sh and scripts/e2e-karat.sh (and through both by the Makefile
# and scripts/ci.sh). See docs/difftest.md.

compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
ORACLE_DB_ROOT_PASSWORD="${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}"
ORACLE_DB_PORT="${ORACLE_DB_PORT:-3320}"
KARAT_PID=
# Required free disk space in GB (M6-D24). SCAFFOLD_TARGET_GB: estimate of the release target of the project in
# scripts/m6-acceptance5.sh, which must fit on top of DISK_MIN_GB. CI_RUN_HOME_GB: estimate of what a run writes to
# /home before the `scaffold` lane (logs, bundled release build), added by the early guard of ci.sh; correct it from the
# fourth column of mem.tsv.
DISK_MIN_GB=15
SCAFFOLD_TARGET_GB=4
CI_RUN_HOME_GB=2

oracle_running() {
  "${compose[@]}" ps --status running --services 2>/dev/null | grep -qx backend
}

# Database name of the site oracle.localhost (made up at random by `bench new-site`).
oracle_db_name() {
  "${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
    python3 -I -c 'import json, sys; print(json.load(sys.stdin)["db_name"])'
}

_mariadb_root() {
  "${compose[@]}" exec -T db mariadb -uroot -p"$ORACLE_DB_ROOT_PASSWORD" "$@"
}

# import_dump DB FILE.sql.gz (the dump file): import a dump into a DB that was already created. A marker statement at
# the end proves that the whole content arrived and was executed: a pipe through `docker compose exec` once lost its
# tail without an error code (roundtrip.sh, 23 Dec 2026), and a missing last table does not show in the exit code.
import_dump() {
  local out
  out="$({ gunzip -c "$2" && echo "SELECT 'karat-import-complete';"; } | _mariadb_root -N -B "$1")" || {
    echo "import $2 -> DB $1 failed" >&2
    return 1
  }
  [ "${out##*$'\n'}" = karat-import-complete ] || { echo "import $2 -> DB $1 cut off; restore it again" >&2; return 1; }
}

_check_db_name() {
  case "$1" in
    '' | *[!A-Za-z0-9_]*) echo "invalid database name: '$1'" >&2; return 1 ;;
  esac
}

# _refuse_user_db DB: fails if DB is an instance that belongs to the user (G1B-3). There is no variable to unlock it.
# The list is the same as karat_difftest::dbdiff::USER_DBS (test: crates/karat-difftest/tests/m6s03_user_db.rs).
USER_DBS="karat_uji karat_coba"
_refuse_user_db() {
  case " $USER_DBS " in
    *" ${1,,} "*)
      echo "NOT-RUN: DB $1 belongs to the user; the harness never restores, writes to, or deletes it" >&2
      return 1
      ;;
  esac
}

# --- Oracle lock (docs/m4/plan.md M4-D21 a) -------------------------------------------------------------------
# One lock file for all users of the live oracle on this server: /tmp/karat-oracle.lock (KARAT_ORACLE_LOCK only for
# tests, e.g. crates/karat-difftest/tests/fsrestore_lock.rs).
#
# - Ordinary users (difftest that touches the oracle, Playwright TARGET=oracle, record-*.sh, `karat-difftest parallel`)
#   call `oracle_lock_shared`: the SHARED lock (`flock -s`) is held by an fd of that shell until the shell exits or
#   `oracle_lock_release`. Many shared holders may run concurrently.
# - A restore window (gate G<n>: rebuild, migrate, restore_oracle, ci.sh full) holds the EXCLUSIVE lock through
#   `oracle_window_begin` ... `oracle_window_end`. That lock is held by a separate holder process (setsid), not by the
#   calling shell, because agents run every command in a new shell and the window must last 45-60 minutes.
#   The window state is in `<lock>.window` (holder pid, token, label, start time).
# - Commands inside the window carry the window token in the env `KARAT_ORACLE_WINDOW` (exported by oracle_window_begin;
#   in a later shell: `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`). `oracle_lock_shared` with a matching token
#   does not take the lock (it does not wait for its own window). Rust users (`File::lock_shared`) follow the
#   same rule through `karat_difftest::fsrestore::inside_oracle_window`.
# - Dirty marker (docs/m5/plan.md M5-D5 k): `oracle_window_begin` writes `<lock>.dirty` (label, token, time) before the
#   first write to the oracle; only `oracle_dirty_clear` removes the marker, in the final step of the window (M5-D5 a:
#   the restore, verify-v<n>.sql, counters, file sha256, and `karat-difftest reset-db --verify-only` passed), not
#   `oracle_window_end`. While the marker exists, `oracle_lock_shared` (and `karat_difftest::guard::acquire_shared`)
#   fails even if the window holder is dead: the oracle may be half restored. An agent that continues starts from the
#   restore step in a new window.
# - Live oracle fence (M5-D18 h item 1, M5-D5 l): `restore_oracle`, `reset_oracle_files`, and `flush_oracle_cache`
#   fail (`return 1`, message `NOT-RUN`) outside their own window (`require_oracle_window`).
#
# Env: ORACLE_LOCK_WAIT (seconds to wait for the shared lock, default 600; 0 = fail fast), ORACLE_WINDOW_WAIT (seconds
# to wait for the exclusive lock, default 600 = M4-D21 "wait at most 10 minutes, then fail"), ORACLE_WINDOW_MAX (maximum
# age of the window holder, default 14400 seconds; a guard for a gate agent that dies without oracle_window_end).
ORACLE_LOCK="${KARAT_ORACLE_LOCK:-/tmp/karat-oracle.lock}"
_ORACLE_SHARED_FD=

# _oracle_state KEY: the value of KEY in the window state file (empty if it does not exist).
_oracle_state() {
  sed -n "s/^$1=//p" "$ORACLE_LOCK.window" 2>/dev/null | head -n 1
}

# _oracle_window_alive: true if a window holder is recorded and its process is still alive.
_oracle_window_alive() {
  local pid
  pid="$(_oracle_state pid)"
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}

# _oracle_window_desc: summary of the active window for messages (label, pid, start).
_oracle_window_desc() {
  if _oracle_window_alive; then
    echo "window '$(_oracle_state label)' pid $(_oracle_state pid) since $(_oracle_state since)"
  else
    echo "lock $ORACLE_LOCK is held by another process"
  fi
}

# oracle_window_token: token of the active window (empty if there is none), for `export KARAT_ORACLE_WINDOW=...`.
oracle_window_token() {
  _oracle_window_alive && _oracle_state token
}

# inside_oracle_window: true if this shell carries the token of the window that is active now.
inside_oracle_window() {
  local token
  [ -n "${KARAT_ORACLE_WINDOW:-}" ] || return 1
  token="$(oracle_window_token)"
  [ -n "$token" ] && [ "$token" = "$KARAT_ORACLE_WINDOW" ]
}

# oracle_is_dirty: true if the dirty marker `<lock>.dirty` exists (M5-D5 k).
oracle_is_dirty() {
  [ -e "$ORACLE_LOCK.dirty" ]
}

# oracle_dirty_desc: summary of the dirty marker (label, token, time) for messages.
oracle_dirty_desc() {
  local label since
  label="$(sed -n 's/^label=//p' "$ORACLE_LOCK.dirty" 2>/dev/null | head -n 1)"
  since="$(sed -n 's/^since=//p' "$ORACLE_LOCK.dirty" 2>/dev/null | head -n 1)"
  echo "dirty marker $ORACLE_LOCK.dirty from window '${label:-?}' since ${since:-?}"
}

# oracle_dirty_clear: remove the dirty marker. Only inside its own window and only after the final step M5-D5 (a) passed
# (restore, verify-v<n>.sql = 0, counters = snapshot, file sha256, `reset-db --verify-only`).
oracle_dirty_clear() {
  if ! inside_oracle_window; then
    echo "NOT-RUN: oracle_dirty_clear outside the oracle window (M5-D5 k)" >&2
    return 1
  fi
  if oracle_is_dirty; then
    echo "$(oracle_dirty_desc) removed (the final step of the window passed)" >&2
    rm -f "$ORACLE_LOCK.dirty"
  fi
}

# require_oracle_window WHAT: the live oracle fence (M5-D18 h item 1, M5-D5 l). Fails outside its own window.
require_oracle_window() {
  inside_oracle_window && return 0
  echo "NOT-RUN: $1 outside the oracle window (M5-D18 h; oracle_window_begin first, gate agents only)" >&2
  return 1
}

# oracle_lock_shared: take the oracle shared lock for the rest of this shell's life. If a window is active: wait at most
# ORACLE_LOCK_WAIT seconds, or fail fast with the message "oracle window active" if ORACLE_LOCK_WAIT=0. Inside its own
# window (matching KARAT_ORACLE_WINDOW token) it takes no lock. Idempotent per shell.
oracle_lock_shared() {
  local wait="${ORACLE_LOCK_WAIT:-600}"
  case "$wait" in '' | *[!0-9]*) echo "ORACLE_LOCK_WAIT is not a number: '$wait'" >&2; return 2 ;; esac
  if inside_oracle_window; then
    echo "inside $(_oracle_window_desc): the oracle shared lock is not taken" >&2
    return 0
  fi
  [ -z "$_ORACLE_SHARED_FD" ] || return 0
  exec {_ORACLE_SHARED_FD}>>"$ORACLE_LOCK" || { _ORACLE_SHARED_FD=; return 1; }
  flock -s -n "$_ORACLE_SHARED_FD" && { _oracle_shared_clean; return; }
  if [ "$wait" = 0 ]; then
    echo "oracle window active ($(_oracle_window_desc)); failing fast (ORACLE_LOCK_WAIT=0)" >&2
    oracle_lock_release
    return 1
  fi
  echo "oracle window active ($(_oracle_window_desc)); waiting for the shared lock for at most $wait seconds" >&2
  flock -s -w "$wait" "$_ORACLE_SHARED_FD" && { _oracle_shared_clean; return; }
  echo "oracle window active: shared lock $ORACLE_LOCK not acquired within $wait seconds" >&2
  oracle_lock_release
  return 1
}

# _oracle_shared_clean: called after the shared lock is acquired. The dirty marker is written and removed by the holder
# of the exclusive lock, so its state is fixed once the shared lock is held: marker present = the last window did not
# complete its final step (the holder died or the restore failed), the oracle may be half restored (M5-D5 k).
_oracle_shared_clean() {
  oracle_is_dirty || return 0
  echo "oracle is dirty: $(oracle_dirty_desc); the shared lock is refused until the restore step of a window ends" \
    "(M5-D5 k; ORCH/gate agent: oracle_window_begin, restore, oracle_dirty_clear)" >&2
  oracle_lock_release
  return 1
}

# oracle_lock_release: release the shared lock of this shell (does not touch the window).
oracle_lock_release() {
  [ -n "$_ORACLE_SHARED_FD" ] || return 0
  flock -u "$_ORACLE_SHARED_FD" 2>/dev/null || true
  exec {_ORACLE_SHARED_FD}>&-
  _ORACLE_SHARED_FD=
}

# oracle_window_begin [LABEL]: open the exclusive oracle window (M4-D4 a, M4-D21 a). The holder process waits at most
# ORACLE_WINDOW_WAIT seconds for all shared locks to be released, then fails. On success: the token is exported to
# KARAT_ORACLE_WINDOW in this shell and printed to stdout (the line `export KARAT_ORACLE_WINDOW=...`) for later shells.
# If this shell is already inside the active window: does nothing.
oracle_window_begin() {
  local label="${1:-window}" wait="${ORACLE_WINDOW_WAIT:-600}" max="${ORACLE_WINDOW_MAX:-14400}" token i
  case "$wait$max" in *[!0-9]*) echo "ORACLE_WINDOW_WAIT/ORACLE_WINDOW_MAX is not a number" >&2; return 2 ;; esac
  case "$label" in *[!A-Za-z0-9_.:-]*) echo "window label: only [A-Za-z0-9_.:-]: '$label'" >&2; return 2 ;; esac
  if inside_oracle_window; then
    echo "already inside $(_oracle_window_desc)" >&2
    return 0
  fi
  if _oracle_window_alive; then
    echo "another oracle window is still active ($(_oracle_window_desc)); waiting for at most $wait seconds" >&2
  fi
  oracle_lock_release
  token="w$(date -u +%Y%m%dT%H%M%S)-$$-$RANDOM$RANDOM"
  rm -f "$ORACLE_LOCK.req.$token"
  # The holder: flock -x on its own fd, write the state, then wait until oracle_window_end deletes the `.hold` file (or
  # the maximum age is reached). stdin/stdout/stderr are detached so that the holder survives after the agent's shell
  # exits.
  setsid bash -c '
    lock=$1 token=$2 wait=$3 max=$4 label=$5
    exec 9>>"$lock"
    if ! flock -x -w "$wait" 9; then
      : >"$lock.req.$token.fail"
      exit 3
    fi
    printf "pid=%s\ntoken=%s\nlabel=%s\nsince=%s\n" "$$" "$token" "$label" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
      >"$lock.window.tmp"
    : >"$lock.window.hold"
    mv "$lock.window.tmp" "$lock.window"
    i=0
    while [ -e "$lock.window.hold" ] && [ "$i" -lt "$max" ]; do sleep 1; i=$((i + 1)); done
    rm -f "$lock.window" "$lock.window.hold"
  ' karat-oracle-window "$ORACLE_LOCK" "$token" "$wait" "$max" "$label" </dev/null >/dev/null 2>&1 &
  for i in $(seq 1 $(((wait + 10) * 5))); do
    if [ "$(_oracle_state token)" = "$token" ] && _oracle_window_alive; then
      export KARAT_ORACLE_WINDOW="$token"
      echo "oracle window '$label' opened: pid $(_oracle_state pid), exclusive lock $ORACLE_LOCK" >&2
      # M5-D5 k: the dirty marker before the first write. The marker of a previous window that did not finish is
      # recorded again (`prev=`): the first step of this window must be the restore.
      local prev=
      if oracle_is_dirty; then
        prev="$(sed -n 's/^label=//p' "$ORACLE_LOCK.dirty" | head -n 1)"
        echo "WARNING: $(oracle_dirty_desc) still exists; start from the restore step (M5-D5 k)" >&2
      fi
      printf "label=%s\ntoken=%s\nsince=%s\nprev=%s\n" "$label" "$token" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$prev" \
        >"$ORACLE_LOCK.dirty.tmp" && mv "$ORACLE_LOCK.dirty.tmp" "$ORACLE_LOCK.dirty"
      echo "export KARAT_ORACLE_WINDOW=$token"
      return 0
    fi
    if [ -e "$ORACLE_LOCK.req.$token.fail" ]; then
      rm -f "$ORACLE_LOCK.req.$token.fail"
      echo "failed to open the oracle window: lock $ORACLE_LOCK still held after $wait seconds" >&2
      return 1
    fi
    sleep 0.2
  done
  echo "failed to open the oracle window: the holder did not report within $((wait + 10)) seconds" >&2
  return 1
}

# oracle_window_end: close the window whose token this shell carries (KARAT_ORACLE_WINDOW). The final step M4-D4 (a)
# (restore_oracle, file restore, verify, counters, file sha256) must have passed before this is called, ended by
# oracle_dirty_clear (M5-D5 k); a dirty marker that is still there is not removed here.
oracle_window_end() {
  local token pid i
  token="$(oracle_window_token)"
  if [ -z "$token" ]; then
    echo "no active oracle window" >&2
    unset KARAT_ORACLE_WINDOW
    return 0
  fi
  if [ "${KARAT_ORACLE_WINDOW:-}" != "$token" ]; then
    echo "refusing to close $(_oracle_window_desc): the token KARAT_ORACLE_WINDOW does not match" >&2
    return 1
  fi
  pid="$(_oracle_state pid)"
  rm -f "$ORACLE_LOCK.window.hold"
  for i in $(seq 1 50); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.2
  done
  if kill -0 "$pid" 2>/dev/null; then
    kill "$pid" 2>/dev/null || true
    rm -f "$ORACLE_LOCK.window"
  fi
  unset KARAT_ORACLE_WINDOW
  echo "oracle window closed (pid $pid)" >&2
  if oracle_is_dirty; then
    echo "WARNING: window closed with $(oracle_dirty_desc): the oracle shared lock is refused until the next window" \
      "completes the restore and oracle_dirty_clear (M5-D5 k)" >&2
  fi
}

# --- Karat's own Redis (docs/m2/decisions.md M2-D1, M2-D2) --------------------------------------------------- One
# container `karat-redis` (scripts/redis/compose.yaml, 127.0.0.1:6320) is shared by all Karat instances on this server;
# isolation is by the prefix `<db_name>|` (utils/redis_wrapper.py:RedisWrapper.make_key). This Redis is therefore never
# flushed with FLUSHALL/FLUSHDB: only the keys `<db>|*` of the DB being restored are cleared. The harness never touches
# the other Redis servers here (6379, 6380, 11000, 13000, the oracle's Redis).
KARAT_REDIS_URL=redis://127.0.0.1:6320
karat_redis_compose=(docker compose -f scripts/redis/compose.yaml)

# redis-cli inside the karat-redis container: it cannot address another Redis by mistake.
_karat_redis_cli() {
  "${karat_redis_compose[@]}" exec -T cache redis-cli "$@"
}

# True if Karat's Redis answers PING.
karat_redis_ping() {
  [ "$(_karat_redis_cli PING 2>/dev/null)" = PONG ]
}

# ensure_karat_redis: start the karat-redis container if it does not answer yet (idempotent, the same as
# `make redis-up`), then PING must work. Karat's fail-open (Redis down = cache miss) hides a dead Redis, so the harness
# requires it (docs/m2/infra.md pitfall 8).
ensure_karat_redis() {
  if ! karat_redis_ping; then
    echo "starting Karat's Redis ($KARAT_REDIS_URL)"
    "${karat_redis_compose[@]}" up -d --wait >/dev/null
  fi
  karat_redis_ping || { echo "Karat's Redis $KARAT_REDIS_URL does not answer PING" >&2; return 1; }
}

# _check_karat_redis_url URL: Karat may only use its own Redis (M2-D1). The upstream config default
# (`redis://127.0.0.1:13311`) and the Redis of other services are rejected.
_check_karat_redis_url() {
  case "$1" in
    "$KARAT_REDIS_URL" | "$KARAT_REDIS_URL/" | "$KARAT_REDIS_URL/0") ;;
    *) echo "refusing a Redis other than $KARAT_REDIS_URL: '$1'" >&2; return 1 ;;
  esac
}

# sites_redis_cache SITES_DIR: the `redis_cache` value in SITES_DIR/common_site_config.json (empty if there is none).
sites_redis_cache() {
  python3 -I -c 'import json, sys
try:
    print(json.load(open(sys.argv[1])).get("redis_cache") or "")
except FileNotFoundError:
    print("")' "$1/common_site_config.json"
}

# check_sites_redis SITES_DIR: `redis_cache` in the Karat config must be Karat's Redis. An old config without
# `redis_cache` (before M2) only gives a warning: Karat then uses the upstream default 13311, which does not exist
# (fail-open).
check_sites_redis() {
  local url
  url="$(sites_redis_cache "$1")"
  if [ -z "$url" ]; then
    echo "WARNING: $1/common_site_config.json has no redis_cache; run scripts/karat-env.sh again" >&2
    return 0
  fi
  _check_karat_redis_url "$url"
}

# Lua: SCAN MATCH + UNLINK on the server side, number of keys deleted. SCAN is allowed in scripts since Redis 5 (effects
# replication), and does not block the server like KEYS.
_KARAT_REDIS_FLUSH_LUA='local n = 0
local cursor = "0"
repeat
  local r = redis.call("SCAN", cursor, "MATCH", ARGV[1], "COUNT", 1000)
  cursor = r[1]
  for _, k in ipairs(r[2]) do
    redis.call("UNLINK", k)
    n = n + 1
  end
until cursor == "0"
return n'

# flush_karat_redis DB [SITES_DIR]: each side's Redis is cleared (SPEC "Cara kerja difftest", M2-D2), here Karat's
# Redis: deletes only `<DB>|*`. Required every time the Karat DB is restored from the
# snapshot, because the session cache wins over the DB (sessions.py:get_session_data): without this an old cookie stays
# valid in Karat but not in the oracle. A DB name has only [A-Za-z0-9_], so the pattern contains no glob characters. If
# SITES_DIR is given, its `redis_cache` must be Karat's Redis.
flush_karat_redis() {
  local db="$1" sites="${2:-}" n
  # `|| return`: still stops when called in a context without `set -e` (e.g. `if`/`||`).
  _check_db_name "$db" || return 1
  [ -z "$sites" ] || check_sites_redis "$sites" || return 1
  ensure_karat_redis || return 1
  n="$(_karat_redis_cli EVAL "$_KARAT_REDIS_FLUSH_LUA" 0 "$db|*")"
  case "$n" in
    '' | *[!0-9]*) echo "failed to clear $db|* in Karat's Redis: $n" >&2; return 1 ;;
  esac
  echo "Karat's Redis: $n keys $db|* deleted"
}

# flush_oracle_cache: FLUSHALL of the oracle's redis-cache (sessions, user_settings, Frappe's document/meta cache, and
# the ClientCache of the workers through CLIENT TRACKING). It ends all oracle sessions: only in a restore window
# (restore_oracle, or the difftest runner for `isolation: reset` if DIFFTEST_RESET=all).
flush_oracle_cache() {
  require_oracle_window "FLUSHALL of the oracle's redis-cache (flush_oracle_cache)" || return 1
  "${compose[@]}" exec -T redis-cache redis-cli FLUSHALL >/dev/null
}

# kill_idle_trx DB: cut connections to DB that sleep (`Sleep`) with an open InnoDB transaction. Leaked connections of
# that kind (an oracle request that failed without a rollback, docs/m4/handoff-s01.md note 1) hold the table MDL, so
# `DROP DATABASE` waits until lock_wait_timeout. Called by restore_oracle (only in a restore window, when there are no
# other requests to the oracle).
kill_idle_trx() {
  local db="$1" ids id
  _check_db_name "$db" || return 1
  ids="$(_mariadb_root -N -B -e "SELECT p.ID FROM information_schema.PROCESSLIST p
    JOIN information_schema.INNODB_TRX t ON t.trx_mysql_thread_id = p.ID
    WHERE p.DB = '$db' AND p.COMMAND = 'Sleep'")" || return 1
  for id in $ids; do
    case "$id" in '' | *[!0-9]*) continue ;; esac
    echo "cutting connection $id: asleep with an open transaction in DB $db" >&2
    _mariadb_root -e "KILL $id" || true
  done
}

# SPEC "Cara kerja difftest" step 2: the snapshot to the oracle DB, then the oracle's redis-cache is cleared (sessions,
# user_settings, and Frappe's meta cache live there). Since M4 (H3) the oracle's site files are restored too, from
# fixtures/files.tar (reset_oracle_files). Only in a restore window (M4-D4 a); since M5 (M5-D18 h item 1) `return 1`
# outside a window without touching the oracle (it used to be only a warning). O1 (docs/m5/ci.md 7.2, M5 S2): the DB is
# restored fast from the pristine DB (`karat-difftest reset-db`: DML for different content, rebuild for a different
# schema, verification of checksums + schema fingerprint); if that fails (tables outside the pristine DB, non-table
# objects, binary not available, verification failed) it falls back to the old full import with a line
# `restore:fallback <reason>`.
restore_oracle() {
  local db
  require_oracle_window restore_oracle || return 1
  db="$(oracle_db_name)"
  _check_db_name "$db" || return 1
  kill_idle_trx "$db"
  if ! restore_db_fast "$db"; then
    echo "restoring fixtures/snapshot.sql.gz -> oracle DB $db (full import)"
    # The lock_wait_timeout of the oracle server is 86400 seconds: a DROP blocked by an MDL fails within
    # ORACLE_DROP_WAIT seconds instead of hanging for a day.
    _mariadb_root -e "SET SESSION lock_wait_timeout = ${ORACLE_DROP_WAIT:-300};
      DROP DATABASE IF EXISTS \`$db\`;
      CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
    import_dump "$db" fixtures/snapshot.sql.gz || return 1
  fi
  reset_oracle_files
  flush_oracle_cache
}

# --- Fast restore O1 (docs/m5/ci.md 7.2, M5 S2) ---------------------------------------------------------------
# _difftest_bin: the karat-difftest binary for reset-db. KARAT_DIFFTEST_BIN (e.g. a copy in the stage's scratch) or
# target/debug/karat-difftest, built here through the compile slot of heavy.sh (K-M6-97; a caller that already holds the
# slot runs it directly). The light path does not hold that slot, so the build is refused there. No binary = no fast
# path (the caller falls back to the full import).
_difftest_bin() {
  if [ -n "${KARAT_DIFFTEST_BIN:-}" ]; then
    [ -x "$KARAT_DIFFTEST_BIN" ] || { echo "KARAT_DIFFTEST_BIN is not executable: $KARAT_DIFFTEST_BIN" >&2; return 1; }
    echo "$KARAT_DIFFTEST_BIN"
    return 0
  fi
  if [ "${HEAVY_LIGHT:-}" = 1 ]; then
    echo "KARAT_DIFFTEST_BIN is not set, and the light path (HEAVY_LIGHT=1) must not compile" >&2
    return 1
  fi
  bash scripts/heavy.sh cargo build -q -p karat-difftest >&2 || { echo "building karat-difftest failed" >&2; return 1; }
  echo target/debug/karat-difftest
}

# restore_fallback_note DB REASON: the line `restore:fallback` (stderr, and KARAT_RESTORE_LOG if set: a TSV file
# `restore:fallback<TAB>DB<TAB>reason` that scripts/ci.sh copies to target/ci/history.tsv).
restore_fallback_note() {
  echo "restore:fallback $1: $2" >&2
  [ -z "${KARAT_RESTORE_LOG:-}" ] || printf 'restore:fallback\t%s\t%s\n' "$1" "$2" >>"$KARAT_RESTORE_LOG"
}

# restore_db_fast DB: `karat-difftest reset-db --target DB` from the pristine DB ($PRISTINE_DB, prepared and checked
# against its manifest by ensure_pristine_db). Failed = the reason is recorded (restore_fallback_note) and the caller
# uses the full import. KARAT_RESTORE_FULL=1 forces the full import (tests, or when the fast path is under suspicion).
restore_db_fast() {
  local db="$1" bin out
  _check_db_name "$db" || return 1
  if [ "${KARAT_RESTORE_FULL:-0}" = 1 ]; then
    restore_fallback_note "$db" "KARAT_RESTORE_FULL=1"
    return 1
  fi
  if ! out="$(ensure_pristine_db "$PRISTINE_DB" 2>&1)"; then
    printf '%s\n' "$out" >&2
    restore_fallback_note "$db" "the pristine DB $PRISTINE_DB is not ready"
    return 1
  fi
  printf '%s\n' "$out"
  bin="$(_difftest_bin)" || { restore_fallback_note "$db" "the karat-difftest binary is not available"; return 1; }
  if out="$("$bin" reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --target "$db" --pristine "$PRISTINE_DB" 2>&1)"; then
    printf '%s\n' "$out"
    return 0
  fi
  printf '%s\n' "$out" >&2
  restore_fallback_note "$db" "$(printf '%s' "$out" | grep -m1 -E 'FAILED|NOT-RUN|karat-difftest:' | cut -c1-300)"
  return 1
}

# --- Site files (H3, docs/m4/plan.md stage S2, M4-D4 a/d) -----------------------------------------------------
# fixtures/files.tar (made by `FORCE=1 scripts/snapshot.sh`, a deterministic tar with public/files and private/files of
# the oracle site, without .temp-*) goes together with fixtures/snapshot.sql.gz: `tabFile` of the snapshot refers to its
# files. Every DB restore also empties both directories and then extracts that tar (without a tar: only empties them),
# so that leftover files do not cause a hash suffix in `file/utils.py:generate_file_name`. The sha256 list of the
# snapshot files: FILES_SHA (sha256sum format, paths relative to the site directory, `.temp-*` ignored). Rust
# equivalent: karat_difftest::fsrestore::{reset_files, manifest}.
FILES_TAR="${KARAT_FILES_TAR:-fixtures/files.tar}"
FILES_SHA="${KARAT_FILES_SHA:-fixtures/files-v4.sha256}"
ORACLE_SITE_DIR=/home/frappe/frappe-bench/sites/oracle.localhost

# Script for one site (`sh -c SCRIPT sh <site dir> <0|1 tar exists>`), the same as fsrestore::RESET_SCRIPT.
_FILES_RESET_SH='set -eu
cd "$1"
[ -f site_config.json ] || { echo "not a site directory (no site_config.json): $1" >&2; exit 3; }
for d in public/files private/files; do
  mkdir -p "$d"
  find "$d" -mindepth 1 -delete
done
if [ "$2" = 1 ]; then
  tar -xf - --no-same-owner
fi
find public/files private/files -type f | wc -l'

# Manifest script (`sh -c SCRIPT sh <site dir>`), the same as fsrestore::MANIFEST_SCRIPT.
_FILES_MANIFEST_SH='set -eu
cd "$1"
[ -f site_config.json ] || { echo "not a site directory (no site_config.json): $1" >&2; exit 3; }
find public/files private/files -type f ! -name ".temp-*" -print0 2>/dev/null | LC_ALL=C sort -z \
  | xargs -0 -r sha256sum'

# check_files_tar TAR: every member is a regular file/directory under public/files or private/files, without `..`
# (fsrestore::check_tar).
check_files_tar() {
  LC_ALL=C tar -tvf "$1" | python3 -I -c '
import sys
bad = 0
for line in sys.stdin:
    line = line.rstrip("\n")
    if not line.strip():
        continue
    parts = line.split(None, 5)
    name = parts[5] if len(parts) == 6 else ""
    n = name[2:] if name.startswith("./") else name
    n = n.rstrip("/")
    comps = n.split("/")
    ok = line[0] in "-d" and not n.startswith("/") and ".." not in comps and "" not in comps and (
        n in ("", ".", "public", "private")
        or any(n == d or n.startswith(d + "/") for d in ("public/files", "private/files")))
    if not ok:
        print("invalid tar member: " + line, file=sys.stderr)
        bad += 1
sys.exit(1 if bad else 0)'
}

# _files_tar_arg: "1" if FILES_TAR exists (and is valid), "0" if it does not exist.
_files_tar_arg() {
  if [ -f "$FILES_TAR" ]; then
    check_files_tar "$FILES_TAR" || return 1
    echo 1
  else
    echo 0
  fi
}

# reset_oracle_files: empty and restore the oracle's site files in the backend container (user frappe). Only in a
# restore window; called by restore_oracle.
reset_oracle_files() {
  local has n
  require_oracle_window "reset of the oracle files (reset_oracle_files)" || return 1
  has="$(_files_tar_arg)" || return 1
  if [ "$has" = 1 ]; then
    n="$("${compose[@]}" exec -T -u frappe backend sh -c "$_FILES_RESET_SH" sh "$ORACLE_SITE_DIR" 1 <"$FILES_TAR")"
  else
    n="$("${compose[@]}" exec -T -u frappe backend sh -c "$_FILES_RESET_SH" sh "$ORACLE_SITE_DIR" 0 </dev/null)"
  fi || return 1
  echo "oracle files restored: $n files ($([ "$has" = 1 ] && echo "$FILES_TAR" || echo "without $FILES_TAR"))"
}

# reset_karat_files SITES_DIR [SITE]: the same for the directory of a local Karat site (default site karat.localhost).
reset_karat_files() {
  local dir="$1/${2:-karat.localhost}" has n
  has="$(_files_tar_arg)" || return 1
  if [ "$has" = 1 ]; then
    n="$(sh -c "$_FILES_RESET_SH" sh "$dir" 1 <"$FILES_TAR")"
  else
    n="$(sh -c "$_FILES_RESET_SH" sh "$dir" 0 </dev/null)"
  fi || return 1
  echo "files of $dir restored: $n files ($([ "$has" = 1 ] && echo "$FILES_TAR" || echo "without $FILES_TAR"))"
}

# files_manifest oracle|SITE_DIR: sha256sum list of the site files (stdout).
files_manifest() {
  if [ "$1" = oracle ]; then
    "${compose[@]}" exec -T backend sh -c "$_FILES_MANIFEST_SH" sh "$ORACLE_SITE_DIR"
  else
    sh -c "$_FILES_MANIFEST_SH" sh "$1"
  fi
}

# verify_files oracle|SITE_DIR: the site files equal FILES_SHA (final step of the window M4-D4 a). Without FILES_SHA:
# the site must have no files.
verify_files() {
  local want=/dev/null
  [ -f "$FILES_SHA" ] && want="$FILES_SHA"
  if diff -u "$want" <(files_manifest "$1"); then
    echo "files of $1 match $want"
  else
    echo "FAILED: files of $1 differ from $want" >&2
    return 1
  fi
}

# --- Pristine DB for `isolation: reset` (docs/m3/plan.md S4 H8, docs/m3/suite.md 2.3 option C) ----------------- A pure
# snapshot on the oracle's MariaDB server (127.0.0.1:3320), the source of the cross-database `DELETE` +
# `INSERT … SELECT` for the oracle DB and the Karat DB before an `isolation: reset` scenario. The DB comment
# `snapshot:<sha256 snapshot.sql.gz>` marks its content; the DB is rebuilt (±45 seconds) only if the sha changed. Its
# name must contain `pristine`, because a DB with that name is dropped and created again.
PRISTINE_DB="${DIFFTEST_PRISTINE_DB:-karat_pristine}"

# snapshot_sha: sha256 of fixtures/snapshot.sql.gz (the content marker of the pristine DB).
snapshot_sha() {
  sha256sum fixtures/snapshot.sql.gz | cut -d' ' -f1
}

# pristine_manifest_file: the manifest with checksums + schema fingerprint of the pristine DB for the current snapshot
# (the latest `fixtures/pristine-v<n>.sums`, docs/m5/ci.md 6.1 item 2; KARAT_PRISTINE_SUMS overrides it). Empty if there
# is none or if its header is for another snapshot (stale manifest: regenerated in a fixture window, e.g. G1 v5).
pristine_manifest_file() {
  local f="${KARAT_PRISTINE_SUMS:-}"
  if [ -z "$f" ]; then
    f="$(ls fixtures/pristine-v*.sums 2>/dev/null | sort -V | tail -n 1)"
  fi
  [ -n "$f" ] && [ -f "$f" ] || return 0
  if [ "$(head -n 1 "$f")" = "# pristine snapshot:$(snapshot_sha)" ]; then
    echo "$f"
  else
    echo "WARNING: $f is for another snapshot; manifest not checked (regenerate: reset-db --write-manifest)" >&2
  fi
}

# _pristine_matches_manifest DB MANIFEST: the pristine DB matches the manifest (karat-difftest reset-db --manifest).
_pristine_matches_manifest() {
  local bin
  bin="$(_difftest_bin)" || return 2
  "$bin" reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --pristine "$1" --manifest "$2"
}

# _build_pristine_db DB WANT: import the snapshot to the pristine DB; the comment WANT is written only after the import
# ended (an interrupted import never counts as pristine).
_build_pristine_db() {
  echo "building the pristine DB $1 from fixtures/snapshot.sql.gz ($2)"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$1\`;
    CREATE DATABASE \`$1\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci COMMENT 'import';" || return 1
  import_dump "$1" fixtures/snapshot.sql.gz || return 1
  _mariadb_root -e "ALTER DATABASE \`$1\` COMMENT '$2';"
}

# ensure_pristine_db [DB]: make sure that the pristine DB (default $PRISTINE_DB) holds the current snapshot. Since M5
# (O1) the pristine DB is also checked against the manifest (pristine_manifest_file): no match = polluted, rebuilt once;
# still no match = failed (wrong manifest or a different server). Since O1 there are more callers (restore_oracle,
# restore_karat_db, difftest.sh) that may run concurrently in parallel ci.sh stages (e.g. `rust` ‖ `e2e-oracle` after
# the snapshot changed), so the check and the rebuild are serialised with the flock pristine-<DB>.lock in target/locks
# of the main clone, the same for all worktrees (PRISTINE_LOCK_DIR overrides it; waits PRISTINE_LOCK_WAIT seconds,
# default 900).
ensure_pristine_db() {
  local db="${1:-$PRISTINE_DB}" fd lock bin rc=0 wait="${PRISTINE_LOCK_WAIT:-900}"
  _check_db_name "$db" || return 1
  case "$db" in
    *pristine*) ;;
    *) echo "refusing the pristine DB '$db': its name must contain 'pristine'" >&2; return 1 ;;
  esac
  case "$wait" in '' | *[!0-9]*) echo "PRISTINE_LOCK_WAIT is not a number: '$wait'" >&2; return 2 ;; esac
  lock="${PRISTINE_LOCK_DIR:-$(bash scripts/heavy.sh --lock-dir)}/pristine-$db.lock" || return 1
  mkdir -p "$(dirname "$lock")" || return 1
  # The binary is looked up before the lock is taken: a build waits for the compile slot, and the holder of that slot
  # may be waiting for this lock.
  bin="$(_difftest_bin)" || bin="${KARAT_DIFFTEST_BIN:-target/debug/karat-difftest (not built)}"
  local KARAT_DIFFTEST_BIN="$bin"
  exec {fd}>>"$lock" || return 1
  if ! flock -w "$wait" "$fd"; then
    echo "lock of the pristine DB $db ($lock) not acquired within $wait seconds" >&2
    exec {fd}>&-
    return 1
  fi
  _ensure_pristine_db_locked "$db" || rc=$?
  exec {fd}>&-
  return "$rc"
}

_ensure_pristine_db_locked() {
  local db="$1" want have manifest rc
  want="snapshot:$(snapshot_sha)"
  have="$(_mariadb_root -N -B -e "SELECT SCHEMA_COMMENT FROM information_schema.SCHEMATA
    WHERE SCHEMA_NAME = '$db'")" || return 1
  if [ "$have" = "$want" ]; then
    echo "pristine DB $db matches the snapshot ($want)"
  else
    _build_pristine_db "$db" "$want" || return 1
  fi
  manifest="$(pristine_manifest_file)"
  [ -n "$manifest" ] || return 0
  rc=0
  _pristine_matches_manifest "$db" "$manifest" >/dev/null || rc=$?
  case "$rc" in
    0) echo "pristine DB $db matches $manifest" ;;
    1)
      echo "pristine DB $db does not match $manifest (polluted?): rebuilding it" >&2
      _build_pristine_db "$db" "$want" || return 1
      _pristine_matches_manifest "$db" "$manifest" || {
        echo "FAILED: pristine DB $db still does not match $manifest after the rebuild" >&2
        return 1
      }
      ;;
    *) echo "WARNING: the pristine manifest cannot be checked (karat-difftest is not available)" >&2 ;;
  esac
}

# set_karat_theme SITES_DIR 0|1: `karat_theme` in an existing common config (K-M6-129). karat-env.sh does not rewrite a
# site folder that is reused, and without that key the theme is on, so its HTML differs from the oracle.
set_karat_theme() {
  python3 -I - "$1/common_site_config.json" "$2" <<'PY'
import json
import os
import sys

path, want = sys.argv[1], int(sys.argv[2])
conf = json.load(open(path))
if conf.get("karat_theme") != want:
    conf["karat_theme"] = want
    with open(path + ".tmp", "w") as f:
        json.dump(conf, f, indent=1)
        f.write("\n")
    os.replace(path + ".tmp", path)
PY
}

# restore_karat_db DB SITES_DIR: restore the Karat DB to the snapshot. Since M5 (O1) a DB that exists together with its
# site config is restored fast (restore_db_fast from the pristine DB, then `<DB>|*` in Karat's Redis and the site
# files); otherwise (DB or config does not exist, fast path failed) the DB is dropped and scripts/karat-env.sh restores
# it from the snapshot (without FORCE: assets and app source in var/ are not copied again; karat-env.sh also clears
# `<DB>|*`). karat_dev is refused unless ALLOW_KARAT_DEV=1, because it is shared during development. A DB that belongs
# to the user (_refuse_user_db) is always refused, before any connection: the refusal in reset-db alone is not enough
# because the fallback path below uses DROP DATABASE. Both paths write `karat_theme` from KARAT_THEME (default 0).
restore_karat_db() {
  local db="$1" sites="$2" exists
  _check_db_name "$db" || return 1
  _refuse_user_db "$db" || return 1
  if [ "$db" = karat_dev ] && [ "${ALLOW_KARAT_DEV:-0}" != 1 ]; then
    echo "refusing to restore karat_dev (ALLOW_KARAT_DEV=1 to force it)" >&2
    return 1
  fi
  exists="$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$db'")" ||
    return 1
  if [ "$exists" = 1 ] && [ -f "$sites/${KARAT_SITE:-karat.localhost}/site_config.json" ]; then
    if restore_db_fast "$db"; then
      flush_karat_redis "$db" "$sites" || return 1
      reset_karat_files "$sites" "${KARAT_SITE:-karat.localhost}" || return 1
      # A sites directory made before karat-env.sh created `locks` (installer.py:make_site_dirs) is still reused.
      mkdir -p "$sites/${KARAT_SITE:-karat.localhost}/locks" || return 1
      set_karat_theme "$sites" "${KARAT_THEME:-0}" || return 1
      return 0
    fi
  fi
  echo "restoring the Karat DB $db with a full import (scripts/karat-env.sh)"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`;" || return 1
  KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
}

# KARAT_NO_BUILD=1 uses the target/debug/karat that already exists (e.g. while another crate is being edited).
build_karat() {
  if [ "${KARAT_NO_BUILD:-0}" = 1 ]; then
    [ -x target/debug/karat ] || { echo "target/debug/karat does not exist" >&2; return 1; }
    return 0
  fi
  cargo build -q -p karat-cli
}

# True if some process accepts connections on 127.0.0.1:PORT.
port_in_use() {
  (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

# start_karat BIND SITES LOG: `karat serve` in the background (D-10: BIND may be a comma-separated list).
# Karat is always restarted after a DB restore: the L1 cache (meta, Single, templates) is per process (M2-D2, G7);
# the state in Karat's Redis was already cleared per DB prefix by flush_karat_redis.
start_karat() {
  local bind="$1" sites="$2" log="$3"
  (
    # The oracle shared lock of this shell (oracle_lock_shared) is not inherited by the serve process: a leftover serve
    # must not hold up the oracle window (M4-D21 a).
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_BIND="$bind" KARAT_SITES="$sites" \
      KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" KARAT_APPS="${KARAT_APPS:-var/apps}" \
      target/debug/karat serve
  ) >"$log" 2>&1 &
  KARAT_PID=$!
  echo "karat serve pid $KARAT_PID bind $bind sites $sites (log $log)"
}

# wait_ping URL HOST: wait until `/api/method/ping` answers pong (at most ~30 seconds).
wait_ping() {
  local url="$1" host="$2" i
  for i in $(seq 1 60); do
    if [ -n "$KARAT_PID" ] && ! kill -0 "$KARAT_PID" 2>/dev/null; then
      echo "karat serve stopped during startup" >&2
      return 1
    fi
    if curl -fsS -m 2 -H "Host: $host" "$url/api/method/ping" 2>/dev/null | grep -q pong; then
      return 0
    fi
    sleep 0.5
  done
  echo "karat serve does not answer ping on $url (Host: $host)" >&2
  return 1
}

stop_karat() {
  [ -n "$KARAT_PID" ] || return 0
  kill -TERM "$KARAT_PID" 2>/dev/null || true
  wait "$KARAT_PID" 2>/dev/null || true
  KARAT_PID=
}
