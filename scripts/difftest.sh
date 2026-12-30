#!/usr/bin/env bash
# The difftest harness (SPEC "Cara kerja difftest"; details in docs/difftest.md).
#
#   scripts/difftest.sh [ARG...]               oracle vs Karat: restore the snapshot to the oracle DB (then
#                                              FLUSHALL the oracle's redis-cache) and to the DB karat_difftest
#                                              (then delete `karat_difftest|*` in Karat's Redis, M2-D2),
#                                              start Karat on 127.0.0.1:8022 (site karat.localhost
#                                              in var/sites-difftest), run the scenarios, stop it
#   scripts/difftest.sh --self-check [ARG...]  oracle vs oracle: proof that the scenarios and normalisation pass
#                                              against the oracle and are deterministic (without a restore)
#   scripts/difftest.sh --check                validate the scenario schema only
#   scripts/difftest.sh --ciopt-build          O2b: build the Karat binary with the ciopt profile, then write the stamp
#                                              (rev HEAD, sha256 of the binary, build seconds); scripts/ci.sh calls it
#                                              in the background
#   scripts/difftest.sh --self-check --self-check-target karat [ARG...]
#                                              Karat vs Karat (test of the harness without an oracle, e.g. isolation: reset
#                                              with DIFFTEST_RESTORE=karat)
#
# ARG is passed on to karat-difftest, e.g. `--only desk/login`, `--milestone M1`, `--dump DIR`.
# Env:
#   DIFFTEST_RESTORE       all: restore the oracle DB and the Karat DB (default for oracle vs Karat), karat: only the
#                          Karat DB, 0: none (default for self-check). Without an oracle restore, db_check and lists
#                          without filters differ because the live oracle holds other data.
#   KARAT_NO_BUILD=1       use the existing target/debug/karat (see scripts/harness.sh); with KARAT_CI_PROFILE=ciopt
#                          the existing ciopt binary is used only if it is fresh according to its stamp (ciopt_stale_reason)
#   KARAT_CI_PROFILE       O2b (M5-D4, docs/m5/ci.md 7.3; G2-fix-c): Cargo profile of the `karat` binary on the Karat
#                          side. `dev` (default): target/debug/karat. `ciopt`: ${CARGO_TARGET_DIR:-target}/ciopt/karat
#                          ([profile.ciopt] in Cargo.toml: opt-level 2, debug-assertions and overflow-checks stay on),
#                          built by `scripts/difftest.sh --ciopt-build` (scripts/ci.sh full runs it in the background
#                          during the self-check). A stale binary is rejected with exit 2: the stamp karat.stamp is
#                          missing, the stamp rev is not HEAD, the binary content differs from the stamp, the dep-info
#                          file karat.d / a Cargo manifest is newer than the stamp, or the content/existence of
#                          rust-toolchain(.toml) and .cargo/config(.toml) differs from build time (E11)
#   KARAT_CIOPT_JOBS       number of cargo jobs for `--ciopt-build` (default CARGO_BUILD_JOBS, then 2; run with nice -n
#                          19)
#   DIFFTEST_PORT          Karat port (default 8022)
#   DIFFTEST_DB            Karat DB (default karat_difftest)
#   DIFFTEST_SITES_DIR     Karat sites directory (default var/sites-difftest)
#   DIFFTEST_RESET         isolation: reset (H8): follows the restore by default, all if DIFFTEST_RESTORE=all, karat if
#                          karat (oracle side NOT-RUN), 0 without a restore
#   DIFFTEST_PRISTINE_DB   pristine DB for the reset (default karat_pristine; created/refreshed by ensure_pristine_db)
#   DIFFTEST_SITE          `fresh`: `site: fresh` scenarios (M6-D11). DIFFTEST_PRISTINE_DB must be
#                          karat_*fresh_pristine, prepared by fixtures/newsite-v16.63.1/pristine.sh; use
#                          DIFFTEST_RESTORE=0, because a restore installs the snapshot with the fixture
#   DIFFTEST_DBDIFF        scenario dbdiff: auto (default, write/**), all, off
#   DIFFTEST_FULL_DBDIFF=1 oracle vs Karat: full dbdiff of the oracle DB vs the Karat DB (H6), taken by karat-difftest
#                          `--full-dbdiff` after the gated scenarios (K17; without --milestone after all scenarios)
#   DIFFTEST_PARALLEL      oracle vs Karat: variants of the parallel test after the full dbdiff, e.g. "p1 p2 p3 p4"
#                          (H9); P1 decides the exit code, P2-P4 are recorded. Against the oracle only if
#                          DIFFTEST_RESTORE=all
#   DIFFTEST_PARALLEL_N    number of concurrent requests (default 50)
#   DIFFTEST_PARALLEL_OUT  summary file `<variant>\t<target>\t<PASSED|FAILED>` (read by scripts/ci.sh)
#   KARAT_DB_MAX_CONNECTIONS  Karat DB pool (K18); if empty = the number of concurrent oracle requests (gunicorn
#                          workers x threads, read from the container's process; fallback ORACLE_CONCURRENCY_DEFAULT = 8)
#   DIFFTEST_KARAT_LOG     Karat log for D-4 attribution (H5, `--karat-log`); default the `karat serve` log of this
#                          run, `0` turns it off. Strict (`FAILED D4-LOG`) if `--milestone` >= M4, otherwise a report
#                          (M4-D3)
#   DIFFTEST_LOG_BARRIER   O5 (K-M5-58, docs/difftest.md "Penghalang log H5 (O5)"): default 1 = the end of an H5
#                          scenario goes through a marker request to this run's `karat serve` (started with
#                          KARAT_LOG_BARRIER=1) and one read of Karat's job queue, instead of the fixed END_PAUSE of
#                          200 ms; a marker that is not proven fails a gated scenario. 0 = the way back to END_PAUSE
#                          (`karat-difftest --log-barrier`)
#   DIFFTEST_SUMMARY_OUT   TSV summary of the run (ok, gate, d4_lines, 5xx, duration per directory; read by
#                          scripts/ci.sh)
#   ORACLE_LOCK_WAIT       seconds to wait for the oracle shared lock if a gate window is active (default 600; 0 = fail
#                          fast "oracle window active"; scripts/harness.sh oracle_lock_shared)
#   DIFFTEST_TIMING_OUT    W7 (docs/m5/plan.md S3): rows `<step><TAB><seconds><TAB><method>` for restore-oracle and
#                          restore-karat (method from RESTORE_METHOD, set by restore_oracle/restore_karat_db S2,
#                          default `full`); read by timing_history in scripts/ci.sh
#   DIFFTEST_ORACLE_KIND   `oe`: the oracle side = an ephemeral oracle (scripts/oracle-sandbox.sh, M5-D18 h item 2) with
#                          DIFFTEST_ORACLE_DB/_URL/_HOST/_REDIS/_FILES from the caller (validated by karat-difftest). No
#                          lock, restore, or counter guard of the live oracle; DIFFTEST_RESTORE=all restores only the Karat
#                          DB, the scenario reset of the OE side is done by the runner (DIFFTEST_RESET=all); default Karat
#                          pool 4 (M5-D6)
#   KARAT_JOBS_BACKEND     M5-D9 g (S10): Karat job queue, default `redis` since the S10 switch commit (`inline` = jobs
#                          after the commit in the request process, DEV-29); `redis` = Redis queue + `karat worker` for the
#                          same DB and sites directory (ALLOW_KARAT_DEV=1), the worker log is appended to the serve log
#                          (O_APPEND, H5 attribution `--karat-log`), karat-difftest waits until `<db>|karat:jobs:*` is idle
#                          (W5)
#   DIFFTEST_ORACLE_CACHE_CLEAR  K-M5-74 (G4-B, review G4 G4E-3): `0` skips the oracle worker cache cleaner before the
#                          oracle self-check and oracle vs Karat (runs by default if the oracle is live and this shell holds
#                          the window; outside the window it is skipped with a note, for an OE it does not run). Cleaner:
#                          oracle/scripts/oracle_cache_clear.sh (`clear_global_cache` broadcasts clear_persistent_cache
#                          to all gunicorn workers, a measured pause, the pubsub subscribers per worker are checked; no DB
#                          writes); its time is the W7 row `oracle-cache` (DIFFTEST_TIMING_OUT)
#   DIFFTEST_SERIAL_SIDES  O4 (docs/m5/plan.md stage S3b, docs/m5/ci.md 7.5): oracle vs Karat runs the requests, logins,
#                          resets, dbdiff snapshots, realtime steps, and logout of both sides concurrently (default);
#                          1 = in order as before O4 (the way back; read by karat-difftest `--serial-sides`, the mode is
#                          recorded as `sides_mode` in DIFFTEST_SUMMARY_OUT). The self-check always runs in order
#   DIFFTEST_SINK_PORT     SMTP sink of this run for email scenarios (M6 S11b, docs/difftest.md "Email
#                          (`expect_mail`)"): a port on the gateway of the default docker network, reachable from the
#                          oracle, the OE, and Karat. Default M6-D6: 20083 self-check, 20084 oracle vs Karat; `0` = no
#                          sink. Not started if the caller already set DIFFTEST_SMTP_PORT. A port in use is only noted:
#                          scenarios that need the sink fail as NOT-RUN. The mail record is in
#                          target/difftest/smtp-sink-<port>.jsonl
#
# Live oracle (M4-D21): a run that touches the oracle holds the shared lock /tmp/karat-oracle.lock (the gate window
# holds the exclusive lock). Outside the window only read/ and www/ scenarios are allowed (scope fence K-M5-8, M5-D21:
# `karat-difftest --fence-check`; example `scripts/difftest.sh --self-check --only read/`). If this run does NOT restore
# the oracle (DIFFTEST_RESTORE=0 or karat), the oracle counters (`tabSeries`, `counter` of Document Naming Rule,
# autoincrement sequences) and the summary of the snapshot's seed documents (`crates/karat-difftest/data/seed-docs.txt`,
# review G3 A-5) are recorded before the scenarios and compared after them (`karat-difftest counters`); a shift = exit 1
# "oracle counter/seed shifted" (M4-D4 b, M4-D21 c).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh
# G1B-3: scenarios write to this DB even with DIFFTEST_RESTORE=0.
_refuse_user_db "${DIFFTEST_DB:-karat_difftest}" || exit 2

# K18 (docs/m3/handoff-keputusan.md): the oracle serves at most gunicorn `workers x threads` concurrent requests
# (oracle/compose.yaml: `--workers=2 --threads=4`), so the DB pool of the difftest Karat is made equal to let the
# parallel tests P1-P4 and the dbdiff compare the same level of concurrency. Read from the gunicorn command line in the
# container (`docker compose top`, read-only); if it cannot be read, the documented constant.
ORACLE_CONCURRENCY_DEFAULT=8
oracle_concurrency() {
  local top cmd w t
  top="$(timeout 20 "${compose[@]}" top backend 2>/dev/null)" || top=
  cmd="$(grep -m1 -o 'gunicorn .*' <<<"$top")" || cmd=
  w="$(sed -n 's/.*--workers[= ]\([0-9][0-9]*\).*/\1/p' <<<"$cmd")"
  t="$(sed -n 's/.*--threads[= ]\([0-9][0-9]*\).*/\1/p' <<<"$cmd")"
  if [[ "$w" =~ ^[1-9][0-9]*$ && "$t" =~ ^[1-9][0-9]*$ ]]; then
    echo "$((w * t))"
  else
    echo "warning: cannot read the oracle's gunicorn workers/threads; Karat pool $ORACLE_CONCURRENCY_DEFAULT" >&2
    echo "$ORACLE_CONCURRENCY_DEFAULT"
  fi
}

# M5-D9 g (S10): `karat serve` and `karat worker` write to the same log with O_APPEND (`>>`), so the log lines of worker
# jobs are part of the H5 attribution (`--karat-log`, one file) without overwriting each other. The start_karat pattern
# (scripts/harness.sh): the oracle shared lock of this shell is not inherited by background processes (M4-D21 a).
start_karat_appending() {
  local bind="$1" sites="$2" log="$3"
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    # O5 (K-M5-58): KARAT_LOG_BARRIER=1 enables the marker requests of the log barrier (`karat_http::log_barrier`).
    exec env KARAT_BIND="$bind" KARAT_SITES="$sites" KARAT_LOG_BARRIER=1 \
      KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" KARAT_APPS="${KARAT_APPS:-var/apps}" \
      "$KARAT_BIN" serve
  ) >>"$log" 2>&1 &
  KARAT_PID=$!
  echo "karat serve pid $KARAT_PID bind $bind sites $sites (log $log)"
}
WORKER_PID=
# start_worker SITES LOG: `karat worker` for all sites in SITES (the CI harness DB is allowed: ALLOW_KARAT_DEV=1, M5-D9
# f).
start_worker() {
  local sites="$1" log="$2"
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_SITES="$sites" KARAT_APPS="${KARAT_APPS:-var/apps}" ALLOW_KARAT_DEV=1 \
      "$KARAT_BIN" worker
  ) >>"$log" 2>&1 &
  WORKER_PID=$!
  echo "karat worker pid $WORKER_PID sites $sites (log $log)"
}
stop_worker() {
  [ -n "$WORKER_PID" ] || return 0
  kill -TERM "$WORKER_PID" 2>/dev/null || true
  wait "$WORKER_PID" 2>/dev/null || true
  WORKER_PID=
}

SINK_PID=
# sink_host: the gateway of the default docker network (`bridge`), the address of this host that is reachable from the
# live oracle, from the OE, and from Karat. Not the gateway of the oracle's network: that address is the client IP as
# the live oracle sees it, so the mask `<CLIENT_IP>` would also hit the stored `smtp_server`, on the oracle side only
# (K-M6-110).
sink_host() {
  local gw
  gw="$(timeout 10 docker network inspect -f '{{range .IPAM.Config}}{{.Gateway}} {{end}}' bridge 2>/dev/null)" ||
    gw=
  gw="${gw%% *}"
  echo "${gw:-127.0.0.1}"
}
# start_sink PORT: the `karat-difftest smtp-sink` of this run, with DIFFTEST_SMTP_HOST/_PORT/_LOG for karat-difftest. A
# sink that fails to open does not stop the run: only the scenarios that need it fail (NOT-RUN).
start_sink() {
  local port="$1" host out log i
  [ "$port" != 0 ] && [ -z "${DIFFTEST_SMTP_PORT:-}" ] || return 0
  host="$(sink_host)"
  mkdir -p target/difftest
  out="target/difftest/smtp-sink-$port.jsonl"
  log="$(mktemp "${TMPDIR:-/tmp}/karat-smtp-sink.XXXXXX")"
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec "$bin" smtp-sink --listen "$host:$port" --out "$out"
  ) >"$log" 2>&1 &
  SINK_PID=$!
  for ((i = 0; i < 100; i++)); do
    if grep -q '^smtp-sink: ready ' "$log"; then
      export DIFFTEST_SMTP_HOST="$host" DIFFTEST_SMTP_PORT="$port" DIFFTEST_SMTP_LOG="$out"
      echo "difftest: SMTP sink pid $SINK_PID on $host:$port (record $out)"
      rm -f "$log"
      return 0
    fi
    kill -0 "$SINK_PID" 2>/dev/null || break
    sleep 0.05
  done
  echo "difftest: SMTP sink not open on $host:$port; scenarios that need it fail: $(tail -n 1 "$log")" >&2
  rm -f "$log"
  stop_sink
}
stop_sink() {
  [ -n "$SINK_PID" ] || return 0
  kill -TERM "$SINK_PID" 2>/dev/null || true
  wait "$SINK_PID" 2>/dev/null || true
  SINK_PID=
}

# --- O2b: Karat binary with the ciopt profile (M5-D4, K-M5-38/K-M5-40, docs/m5/ci.md 7.3; G2-fix-c) ----------------
# The stamp ${CARGO_TARGET_DIR:-target}/ciopt/karat.stamp is written after a successful ciopt build:
# `rev=<HEAD when the build started>`, `sha256=<content of the binary>`, `secs=<build seconds>`,
# `cfg=<fingerprint of the build configuration when the build started>` (ciopt_cfg_sig, E11). A user of the binary
# (KARAT_NO_BUILD=1) rejects a binary that is not proven to be built from the current tree.
ciopt_dir() { printf '%s/ciopt\n' "${CARGO_TARGET_DIR:-target}"; }
# ciopt_cfg_sig [ROOT]: fingerprint of the configuration files in ROOT that change the build result without showing up
# in the dep-info or a manifest (review G3 E11): the rustup toolchain choice (`rust-toolchain.toml`, old form
# `rust-toolchain`) and the project's Cargo configuration (`.cargo/config.toml`, old form `.cargo/config`: rustflags,
# target, profiles). One line with `<file>=<sha256 of the content | ->` per file (`-` = does not exist), separated by
# spaces. Content, not mtime, because Cargo and rustup read the content; existence is recorded too (a new or deleted
# file).
ciopt_cfg_sig() {
  local root="${1:-.}" f out=() files=(rust-toolchain.toml rust-toolchain .cargo/config.toml .cargo/config)
  for f in "${files[@]}"; do
    if [ -f "$root/$f" ]; then
      out+=("$f=$(sha256sum <"$root/$f" | cut -d' ' -f1)")
    else
      out+=("$f=-")
    fi
  done
  printf '%s\n' "${out[*]}"
}
# ciopt_stale_reason DIR REV [ROOT]: empty (status 0) if DIR/karat is fresh for rev REV, otherwise one line with the
# reason (status 1). Fresh = the binary and stamp exist, stamp rev = REV, sha256 of the binary = the stamp, the build
# configuration fingerprint of the stamp (`cfg=`, ciopt_cfg_sig ROOT) equals the current one, and no Cargo dep-info file
# (first line of DIR/karat.d, the sources of the crates really compiled) or manifest ROOT/Cargo.toml, Cargo.lock,
# crates/*/Cargo.toml is newer than the stamp or missing. A stamp without `cfg=` (built before E11) is stale. Tested by
# scripts/ci-parallel-test.sh case 10.
ciopt_stale_reason() {
  local dir="$1" rev="$2" root="${3:-.}" stamp srev ssha scfg cfg f deps=()
  stamp="$dir/karat.stamp"
  if [ ! -x "$dir/karat" ]; then echo "binary $dir/karat does not exist"; return 1; fi
  if [ ! -f "$stamp" ]; then echo "stamp $stamp does not exist (scripts/difftest.sh --ciopt-build)"; return 1; fi
  srev="$(sed -n 's/^rev=//p' "$stamp")"
  if [ -z "$rev" ] || [ "$srev" != "$rev" ]; then echo "stamp for rev ${srev:-?}, current tree ${rev:-?}"; return 1; fi
  ssha="$(sed -n 's/^sha256=//p' "$stamp")"
  if [ "$(sha256sum <"$dir/karat" | cut -d' ' -f1)" != "$ssha" ]; then
    echo "content of binary $dir/karat changed after the stamp"
    return 1
  fi
  if ! grep -q '^cfg=' "$stamp"; then
    echo "stamp $stamp has no build configuration fingerprint cfg= (built before E11)"
    return 1
  fi
  scfg="$(sed -n 's/^cfg=//p' "$stamp")"
  cfg="$(ciopt_cfg_sig "$root")"
  if [ "$scfg" != "$cfg" ]; then
    echo "build configuration (rust-toolchain, .cargo/config) changed after the stamp: stamp '$scfg', now '$cfg'"
    return 1
  fi
  if [ ! -f "$dir/karat.d" ]; then echo "dep-info $dir/karat.d does not exist"; return 1; fi
  read -r -a deps < <(head -n 1 "$dir/karat.d" | sed 's/^[^:]*: *//')
  deps+=("$root/Cargo.toml" "$root/Cargo.lock")
  for f in "$root"/crates/*/Cargo.toml; do [ -e "$f" ] && deps+=("$f"); done
  for f in "${deps[@]}"; do
    if [ ! -e "$f" ]; then echo "source file $f is missing after the build"; return 1; fi
    if [ "$f" -nt "$stamp" ]; then echo "source file $f is newer than the stamp"; return 1; fi
  done
  return 0
}
# ciopt_build: `cargo build --profile ciopt -p karat-cli` (nice -n 19, KARAT_CIOPT_JOBS), then the stamp. The rev and
# the configuration fingerprint are recorded before the build, so that a HEAD or configuration that changes during the
# build makes the stamp stale, not the other way round.
ciopt_build() {
  local dir rev cfg t0 secs
  dir="$(ciopt_dir)"
  rev="$(git rev-parse HEAD)"
  cfg="$(ciopt_cfg_sig .)"
  t0=$SECONDS
  rm -f "$dir/karat.stamp"
  nice -n 19 cargo build -q --profile ciopt -j "${KARAT_CIOPT_JOBS:-${CARGO_BUILD_JOBS:-2}}" -p karat-cli || return 1
  secs=$((SECONDS - t0))
  printf 'rev=%s\nsha256=%s\nsecs=%s\ncfg=%s\n' "$rev" "$(sha256sum <"$dir/karat" | cut -d' ' -f1)" "$secs" "$cfg" \
    >"$dir/karat.stamp.tmp"
  mv "$dir/karat.stamp.tmp" "$dir/karat.stamp"
  echo "ciopt: $dir/karat built for $rev in ${secs}s"
}
# resolve_karat_bin: KARAT_BIN for the serve and worker of this run according to KARAT_CI_PROFILE. dev:
# target/debug/karat (built by build_karat as before). ciopt: built here unless KARAT_NO_BUILD=1, and then it must be
# fresh.
KARAT_BIN=target/debug/karat
resolve_karat_bin() {
  local prof="${KARAT_CI_PROFILE:-dev}" dir why
  case "$prof" in
    dev) KARAT_BIN=target/debug/karat ;;
    ciopt)
      dir="$(ciopt_dir)"
      if [ "${KARAT_NO_BUILD:-0}" != 1 ]; then
        ciopt_build || { echo "difftest: building the ciopt profile failed" >&2; return 2; }
      fi
      if ! why="$(ciopt_stale_reason "$dir" "$(git rev-parse HEAD)")"; then
        echo "difftest: stale ciopt binary rejected (O2b): $why" >&2
        return 2
      fi
      KARAT_BIN="$dir/karat"
      ;;
    *)
      echo "unknown KARAT_CI_PROFILE: '$prof' (dev, ciopt)" >&2
      return 2
      ;;
  esac
  echo "difftest: Karat binary $KARAT_BIN (profile $prof)"
}
if [ "${1:-}" = --ciopt-build ]; then
  ciopt_build
  exit
fi

mode=karat
self_target=oracle
prev=
for a in "$@"; do
  case "$a" in
    --self-check) mode=self ;;
    --check) mode=check ;;
    --self-check-target=karat) self_target=karat ;;
  esac
  [ "$prev" = --self-check-target ] && self_target="$a"
  prev="$a"
done
# Karat is needed: oracle vs Karat, or the self-check Karat vs Karat.
need_karat=0
[ "$mode" = karat ] && need_karat=1
[ "$mode" = self ] && [ "$self_target" = karat ] && need_karat=1

if [ "${KARAT_NO_BUILD:-0}" != 1 ] || [ ! -x target/debug/karat-difftest ]; then
  cargo build -q -p karat-difftest
fi
bin="${DIFFTEST_BIN:-target/debug/karat-difftest}"
[ "$mode" = check ] && exec "$bin" "$@"
# K-M5-8, K-M5-14 (M5-D21): the scope fence of the live oracle, before the lock, restore, counter guard, and Karat.
# Scenarios under write/, desk/, auth/ (also a run without --only) are rejected against the live oracle without the
# token of the exclusive window (KARAT_ORACLE_WINDOW); read/ and www/ are allowed. karat-difftest judges the same
# selection as the real run (`--fence-check`: no lock, no requests); an OE (DIFFTEST_ORACLE_KIND=oe) and Karat vs Karat
# are not affected.
"$bin" --fence-check "$@" || exit 2
# O2b: the Karat binary is chosen (and a stale ciopt binary rejected) before the lock, restore, and Karat.
if [ "$need_karat" = 1 ]; then
  resolve_karat_bin || exit 2
fi

oe=0
[ "${DIFFTEST_ORACLE_KIND:-live}" = oe ] && oe=1
if [ "$oe" = 1 ]; then
  # M5-D18 h item 2: the OE belongs to the stage; the OE variables must come from the caller, karat-difftest rejects the
  # DB/Redis/port of the live oracle.
  for v in DIFFTEST_ORACLE_DB DIFFTEST_ORACLE_URL DIFFTEST_ORACLE_REDIS DIFFTEST_ORACLE_FILES; do
    [ -n "${!v:-}" ] || { echo "DIFFTEST_ORACLE_KIND=oe needs $v" >&2; exit 2; }
  done
else
  oracle_running || { echo "the oracle is not running: make oracle-up" >&2; exit 2; }
  # M4-D21 a: the oracle shared lock for the rest of the script's life (not taken inside its own window). The
  # `karat serve` process does not inherit it (start_karat); karat-difftest takes its own lock.
  oracle_lock_shared || exit 2
  db="$(oracle_db_name)"
  _check_db_name "$db"
  export DIFFTEST_ORACLE_DB="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db"
fi
# W7: time of the restore steps to DIFFTEST_TIMING_OUT (`<step><TAB><seconds><TAB><method>`).
now_s() { date +%s.%N; }
timing() {
  [ -n "${DIFFTEST_TIMING_OUT:-}" ] || return 0
  printf '%s\t%s\t%s\n' "$1" "$(awk -v a="$2" -v b="$(now_s)" 'BEGIN { printf "%.1f", b - a }')" "${3:-full}" \
    >>"$DIFFTEST_TIMING_OUT"
}

karat_db="${DIFFTEST_DB:-karat_difftest}"
sites="${DIFFTEST_SITES_DIR:-var/sites-difftest}"
port="${DIFFTEST_PORT:-8022}"
restore_default=all
[ "$mode" = self ] && restore_default=0
restore="${DIFFTEST_RESTORE:-$restore_default}"
[ "$restore" = 1 ] && restore=all
export DIFFTEST_RESTORE="$restore"
# restore_karat_timed: restore_karat_db with the W7 row restore-karat.
restore_karat_timed() {
  local t0
  t0="$(now_s)"
  RESTORE_METHOD=
  restore_karat_db "$karat_db" "$sites"
  timing restore-karat "$t0" "${RESTORE_METHOD:-full}"
}
case "$restore" in
  all)
    if [ "$oe" = 0 ]; then
      t0="$(now_s)"
      RESTORE_METHOD=
      restore_oracle
      timing restore-oracle "$t0" "${RESTORE_METHOD:-full}"
    fi
    [ "$need_karat" = 1 ] && restore_karat_timed
    ;;
  karat) [ "$need_karat" = 1 ] && restore_karat_timed ;;
  0) ;;
  *) echo "unknown DIFFTEST_RESTORE: ${DIFFTEST_RESTORE}" >&2; exit 2 ;;
esac
# isolation: reset (H8): reset only if this run restored that side; the pristine DB is prepared once per snapshot.
if [ -z "${DIFFTEST_RESET:-}" ]; then
  case "$restore" in
    all) DIFFTEST_RESET=all ;;
    karat) DIFFTEST_RESET=karat ;;
    *) DIFFTEST_RESET=0 ;;
  esac
fi
export DIFFTEST_RESET
export DIFFTEST_PRISTINE_DB="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
# prepare_pristine DB: a `fresh` run uses a DB made by `bench new-site` (pristine.sh rejects names other than
# karat_*fresh_pristine). ensure_pristine_db would replace it with the snapshot with the fixture, so its failure stops
# the run.
prepare_pristine() {
  if [ "${DIFFTEST_SITE:-fixture}" = fresh ]; then
    fixtures/newsite-v16.63.1/pristine.sh "$1" || exit 2
  else
    ensure_pristine_db "$1"
  fi
}
[ "$DIFFTEST_RESET" != 0 ] && prepare_pristine "$DIFFTEST_PRISTINE_DB"

# M4-D21 c: counter guard of the live oracle. This run touches the oracle unless it is the self-check Karat vs Karat; it
# is restored only if DIFFTEST_RESTORE=all.
counter_snap=
cleanup() {
  stop_worker
  stop_karat
  stop_sink
  [ -z "$counter_snap" ] || rm -f "$counter_snap"
}
trap cleanup EXIT
sink_port=20084
[ "$mode" = self ] && sink_port=20083
start_sink "${DIFFTEST_SINK_PORT:-$sink_port}"
if [ "$oe" = 0 ] && [ "$restore" != all ] && { [ "$mode" = karat ] || [ "$self_target" = oracle ]; }; then
  counter_snap="$(mktemp "${TMPDIR:-/tmp}/karat-difftest-counters.XXXXXX")"
  "$bin" counters --out "$counter_snap" || { echo "cannot read the oracle counters (M4-D21 c)" >&2; exit 2; }
fi
# check_counters: compare the oracle counters with the initial recording; a shift = rc 1.
check_counters() {
  [ -n "$counter_snap" ] || return 0
  "$bin" counters --compare "$counter_snap" && return 0
  echo "FAILED: oracle counter/seed shifted during difftest without an oracle restore (M4-D4 b, M4-D21 c, G3 A-5)" >&2
  return 1
}
# oracle_cache_step (K-M5-74, G4-B; review G4 G4E-3): `boot.telemetry_site_age` and other `@site_cache` caches live per
# oracle gunicorn worker for up to 12 hours, so a worker that is warm from the previous day gives stale values after
# midnight. Before the oracle self-check and oracle vs Karat, the cleaner broadcasts `clear_global_cache` to all workers
# (only in the oracle window of this shell; `frappe.clear_cache()` and `bench clear-cache` do not broadcast). The
# midnight guard of scripts/ci.sh makes sure that the self-check and oracle vs Karat do not run past 00:00 WIB after the
# cleanup.
oracle_cache_step() {
  local t0
  [ "$oe" = 0 ] || return 0
  [ "$mode" = karat ] || [ "$self_target" = oracle ] || return 0
  if [ "${DIFFTEST_ORACLE_CACHE_CLEAR:-1}" = 0 ]; then
    echo "difftest: DIFFTEST_ORACLE_CACHE_CLEAR=0: the oracle worker caches are NOT cleared (K-M5-74)"
    return 0
  fi
  if ! inside_oracle_window; then
    echo "difftest: oracle worker cache cleaner skipped: outside the oracle window (K-M5-74 only in a window)"
    return 0
  fi
  t0="$(now_s)"
  oracle/scripts/oracle_cache_clear.sh --target live || {
    echo "FAILED: oracle worker cache cleaner (K-M5-74, oracle/scripts/oracle_cache_clear.sh)" >&2
    return 1
  }
  timing oracle-cache "$t0" clear_global_cache
}
if [ "$need_karat" = 0 ]; then
  rc=0
  oracle_cache_step || exit 2
  "$bin" "$@" || rc=$?
  check_counters || rc=1
  exit "$rc"
fi

# match_socketio_port SITES [COMMON_OE]: `socketio_port` in Karat's common config = that of the oracle side: the content
# of COMMON_OE (an OE uses its own port, or does not have the key), otherwise 9000 (live oracle, scripts/karat-env.sh).
# The value is visible in every page (`window.socketio_port`, templates/base.html) and in boot. SITES may be left over
# from a run against another oracle.
match_socketio_port() {
  python3 -I - "$1/common_site_config.json" "${2:-}" <<'PY'
import json
import os
import sys

path, oe = sys.argv[1:]
conf = json.load(open(path))
want = json.load(open(oe)).get("socketio_port") if oe else 9000
if conf.get("socketio_port") != want:
    conf.pop("socketio_port", None)
    if want is not None:
        conf["socketio_port"] = want
    with open(path + ".tmp", "w") as f:
        json.dump(conf, f, indent=1)
        f.write("\n")
    os.replace(path + ".tmp", path)
PY
}

# Oracle vs Karat (or Karat vs Karat).
[ -f "$sites/karat.localhost/site_config.json" ] ||
  KARAT_DB="$karat_db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
oe_common=
[ "$oe" = 0 ] || oe_common="$(dirname "$DIFFTEST_ORACLE_FILES")/common_site_config.json"
match_socketio_port "$sites" "$oe_common" || exit 2
# The theme is off even if the DB is not restored (DIFFTEST_RESTORE=0): the HTML is compared with the oracle.
set_karat_theme "$sites" "${KARAT_THEME:-0}" || exit 2
# Karat's Redis must run and the Karat config must point to it (M2-D1): Karat is fail-open, so a Redis that is down or
# has a wrong address does not show up as an error.
check_sites_redis "$sites"
ensure_karat_redis
if port_in_use "$port"; then
  echo "port $port is already used by another process; stop it first (difftest must not use another server)" >&2
  exit 2
fi
[ "${KARAT_CI_PROFILE:-dev}" = ciopt ] || build_karat
# K18: Karat DB pool = the number of concurrent oracle requests, unless set by the caller (OE: private instance 4,
# M5-D6).
if [ "$oe" = 1 ]; then
  KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-4}"
else
  KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-$(oracle_concurrency)}"
fi
export KARAT_DB_MAX_CONNECTIONS
echo "Karat DB pool: $KARAT_DB_MAX_CONNECTIONS connections per site (K18)"
logdir=target/difftest
mkdir -p "$logdir"
# A port other than the default (parallel agents with private ports) gets its own log so that they do not overwrite each
# other.
serve_log="$logdir/karat-serve.log"
[ "$port" != 8022 ] && serve_log="$logdir/karat-serve-$port.log"
# M5-D9 g (S10): the Karat queue backend of this run (exported to karat serve, karat worker, and karat-difftest W5).
export KARAT_JOBS_BACKEND="${KARAT_JOBS_BACKEND:-redis}"
: >"$serve_log"
start_karat_appending "127.0.0.1:$port" "$sites" "$serve_log"
[ "$KARAT_JOBS_BACKEND" != redis ] || start_worker "$sites" "$serve_log"
# H5 (M4-D3): attribution of the `Karat M1:` lines in this run's serve log to the scenario steps.
case "${DIFFTEST_KARAT_LOG:-}" in
  0) unset DIFFTEST_KARAT_LOG ;;
  *) export DIFFTEST_KARAT_LOG="$serve_log" ;;
esac
# O5 (K-M5-58): the end of an H5 scenario goes through the log barrier, not the END_PAUSE pause (the `karat serve` above
# has KARAT_LOG_BARRIER=1).
export DIFFTEST_LOG_BARRIER="${DIFFTEST_LOG_BARRIER:-1}"
[ "$DIFFTEST_LOG_BARRIER" = 1 ] ||
  echo "difftest: DIFFTEST_LOG_BARRIER=$DIFFTEST_LOG_BARRIER (O5: H5 scenarios end with the END_PAUSE of 200 ms)"
rc=0
if ! wait_ping "http://127.0.0.1:$port" karat.localhost; then
  echo "--- tail of $serve_log" >&2
  tail -n 20 "$serve_log" >&2 || true
  # Run the scenarios anyway: their report shows what does not exist yet.
  rc=1
fi
karat_args=(--karat-url "http://127.0.0.1:$port" --karat-host karat.localhost --karat-sites "$sites")
# The full dbdiff (H6) inside the scenario run (K17): with --milestone right after the group of gated scenarios, before
# the scenarios above the gate; without --milestone after all scenarios.
full_args=()
[ "$mode" = karat ] && [ "${DIFFTEST_FULL_DBDIFF:-0}" = 1 ] && full_args=(--full-dbdiff)
# O4 (S3b): the serial way back is visible in the stage log (karat-difftest prints the mode of its sides itself).
if [ "$mode" = karat ] && [ -n "${DIFFTEST_SERIAL_SIDES:-}" ]; then
  export DIFFTEST_SERIAL_SIDES
  echo "difftest: DIFFTEST_SERIAL_SIDES=$DIFFTEST_SERIAL_SIDES (O4: 1 = oracle and Karat sides in order)"
fi
oracle_cache_step || exit 2
"$bin" "${karat_args[@]}" "${full_args[@]}" "$@" || rc=$?
if [ "$mode" = karat ] && [ -n "${DIFFTEST_PARALLEL:-}" ]; then
  # After the full dbdiff: the documents of the parallel test are not compared, but they are part of the round trip
  # test.
  out="${DIFFTEST_PARALLEL_OUT:-/dev/null}"
  for v in $DIFFTEST_PARALLEL; do
    for t in oracle karat; do
      echo "--- parallel $v $t (H9)"
      if "$bin" parallel --target "$t" --variant "$v" --n "${DIFFTEST_PARALLEL_N:-50}" "${karat_args[@]}"; then
        printf '%s\t%s\tPASSED\n' "$v" "$t" >>"$out"
      else
        printf '%s\t%s\tFAILED\n' "$v" "$t" >>"$out"
        # M3-D13 item 3: only P1 is gated; P2-P4 are recorded.
        [ "$v" = p1 ] && rc=1
      fi
    done
  done
fi
stop_worker
stop_karat
check_counters || rc=1
exit "$rc"
