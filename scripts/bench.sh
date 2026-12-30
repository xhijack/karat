#!/usr/bin/env bash
# NFR-2 bench (SPEC.md:461, SPEC.md:549, SPEC.md:592; M4-D15, K-G1-1; M5: plan M5 section 3.2 S25, M5-D24; protocol
# docs/bench.md, research docs/m4/bench.md 5.4 and 7.1).
#
#   scripts/res-lock.sh run release --label bench -- scripts/heavy.sh scripts/bench.sh [options]
#   make bench ARGS="..."              (the Makefile line uses the same wrapper)
#
# Parallel M5 work (M5-D24, K-M5-59): the measurement holds the slot `release` (exclusive, also used by release builds)
# and then the turn lock of `scripts/heavy.sh`, always in the order release -> heavy like a release build, so that no
# build or heavy test of another agent runs meanwhile and the two locks do not wait for each other. The script does not
# take the slot itself (the fd of `run` is not inherited; taking it again from inside would wait for itself). `--mem M3`
# takes the slot `playwright`.
#
# Compares the oracle (http://127.0.0.1:8020, Host oracle.localhost) with a release build of `karat serve`:
#   - prerequisites: oha 1.17.0 pinned by sha256 (target/tools/oha), the release binary from CARGO_TARGET_DIR on /mnt
#     (not target/release on the root disk, M4-D15), the oracle runs, a private Karat DB from the snapshot
#     (scripts/karat-env.sh without FORCE), the Redis prefix of that DB is emptied;
#   - politeness guard: before every round the 1-minute load must be <= BENCH_LOAD_MAX (default 2.5); if it does not
#     fall within BENCH_LOAD_WAIT_MAX seconds, the measurement is cancelled (exit 3). The guard must not be turned off
#     for official numbers;
#   - serial login of all users needed (Gate 1 surprise 13), cookies in target/bench/<stamp>/ (mode 600),
#     logout and delete at the end;
#   - equality: every point is fetched once with GET on both sides; status and body md5 must be the same
#     (body-check.tsv), points that differ are skipped (the scenarios scenarios/read/bench/* check the same thing in
#     difftest);
#   - order per point O/K/O/K/O/K (BENCH_ROUNDS rounds, in each round all points O and then K), warm-up c=8 2 s
#     right before every run, oha `--no-tui --disable-compression --worker-threads 2`, keep-alive;
#   - CPU accounting per request from /proc (gunicorn, nginx, mariadbd, redis, docker-proxy, karat) through
#     scripts/bench_summary.py, memory M1 (just started), M2 (after all points), idle (60 s without load), M3 (optional:
#     after the E2E desk-user-limited TARGET=karat), M4 (optional: getdoctype of all non-child DocTypes);
#   - M5 process memory (optional, `--mem`; judged as "< 150 MB per process" SPEC.md:461): M5a `karat worker` idle and
#     M5b `karat schedule` idle (started together like the topology of `bench start`; VmRSS and CPU in the idle window
#     BENCH_IDLE_S after BENCH_SETTLE_S), M5d (after M5a/M5b, worker and scheduler still alive): VmRSS of `karat serve`
#     before, after the first cycle, and after BENCH_M5D_CYCLES cycles of adding/deleting the Custom Field `bench_m5d`
#     on KT Customized (token of user_sysmgr; a cycle = POST Custom Field, getdoc, DELETE Custom Field, getdoc), then
#     M5c `karat dev` idle alone on BENCH_PORT_B after worker and scheduler are stopped (so that dev's scheduler does
#     not compete for the lease); order: M2, idle, M5a/M5b, M5d, M5c, then M3 and M4 (worst case, after the M5 points so
#     that M5d does not include the load of E2E/getdoctype of all DocTypes);
#   - M6 (docs/bench.md section 12), only the Karat side: T13 = T1 and T14 = getdoc of a DocType made in Desk, on a
#     second server `karat-demo serve` (DB ${BENCH_DB}_app: snapshot, `install-app karat_demo`, then the T14 DocType)
#     that only runs if M6 points are requested. Memory: M6a `serve` with a bundle after every embedded asset was
#     requested once, M6b that app server, M6c one `serve` with two warm sites; measured in one idle window after M5c,
#     before M3/M4;
#   - raw data (oha JSON, /proc samples, Karat logs, env) in target/bench/<stamp>/, TSV summary in
#     docs/bench/<stamp>.tsv, Markdown summary in target/bench/<stamp>/summary.md.
#
# Options:
#   --dry-run          check the prerequisites (oha, binary, scripts) and the summary selftest, without servers and
#                      without the oracle
#   --points LIST      core (default: T1 c=1,8,32; T3 c=8; T7 c=1 n=2000 and c=8), m5 (T11, T12), m6 (T1, T7, T13, T14),
#                      all (T1..T14), none (no throughput points: only memory, side karat), or a comma-separated
#                      list (e.g. T1,T11)
#   --rounds N         number of rounds (default 3)
#   --duration D       duration of an oha run (default 10s)
#   --sides LIST       oracle,karat (default), or one of them
#   --polite           mode for parallel waves: points with c > 8 and T6 (the token writes to the oracle DB) are
#                      skipped, the duration is limited to 20 s; the numbers are indicative
#   --topology a|b     a (default, official): Karat's DB directly to the IP of the MariaDB container (like gunicorn ->
#                      db); b: through docker-proxy 127.0.0.1:3320 (the setting of CI and karat-env.sh)
#   --mem LIST         optional memory points, comma-separated: M3, M4, M5a, M5b, M5c, M5d, M6a, M6b, M6c, m5
#                      (= M5a..M5d), or m6 (= M6a..M6c)
#   --mem-m3           same as --mem M3: memory after one E2E run of desk-user-limited.spec.ts TARGET=karat
#                      (needs e2e/node_modules; slot playwright of res-lock)
#   --mem-m4           same as --mem M4: memory after getdoctype of all non-child DocTypes (worst case)
#   --no-idle          skip the 60 s without load for idle memory (the M5a-M5c window stays BENCH_IDLE_S)
#   --karat-only       same as --sides karat (no load on the oracle; the ratio is not computed)
#
# Env:
#   BENCH_BIN          release binary (default /mnt/01DBBA1D2B3C1F60/karat-release/release/karat)
#   BENCH_BIN_REV      git rev of the binary's source if it is not HEAD of the working tree (recorded in env.txt and
#                      the summary)
#   BENCH_BUILD=1      build first: CARGO_TARGET_DIR=$BENCH_TARGET_DIR cargo build --release --locked -p karat-cli
#                      (the caller holds the slot release, see above)
#   BENCH_TARGET_DIR   (default /mnt/01DBBA1D2B3C1F60/karat-release)
#   BENCH_DB           Karat DB (default karat_m5s25)   BENCH_SITES_DIR (default var/sites-$BENCH_DB)
#   BENCH_PORT         Karat port (default 19325)       BENCH_POOL (default 8 = gunicorn 2 x 4, K18)
#   BENCH_PORT_B       port of `karat dev` M5c (default BENCH_PORT + 100)
#   BENCH_LOAD_MAX     (2.5)  BENCH_LOAD_WAIT_MAX (900)  BENCH_OUT (target/bench)  BENCH_STAMP (UTC now)
#   BENCH_OHA          (target/tools/oha)  BENCH_TSV_DIR (docs/bench)  BENCH_IDLE_S (60)  BENCH_SETTLE_S (5)
#   BENCH_M5D_CYCLES   (50; at least 1, < 50 makes the M5d decision invalid, K-M5-88)
#   KARAT_JOBS_BACKEND (default redis, M5-D9 g; worker/schedule/dev need it)
#   BENCH_APP_BIN      release binary `karat-demo` for T13, T14, M6b and M6c (default
#                      $BENCH_TARGET_DIR/release/karat-demo; BENCH_BUILD=1 builds it too)
#   BENCH_BUNDLE_BIN   release binary with a bundle for M6a (default target/desk-bundle/karat, from
#                      scripts/probe/bundle.sh)
#   BENCH_PORT_M6      first of the three consecutive ports of the M6 servers (default BENCH_PORT + 200)
#   BENCH_KEEP_DB=1    do not DROP the Karat DB/sites/Redis at the end (default: they are left; cleanup is a separate
#                      stage)
#
# Exit: 0 done, 2 wrong prerequisite/configuration, 3 cancelled by the load guard, 4 body equality failed for all
# points.
set -euo pipefail
cd "$(dirname "$0")/.."

OHA_VERSION=1.17.0
OHA_SHA256=85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2
OHA_URL="https://github.com/hatoo/oha/releases/download/v${OHA_VERSION}/oha-linux-amd64"

dry_run=0 points=core rounds="${BENCH_ROUNDS:-3}" duration="${BENCH_DURATION:-10s}" sides=oracle,karat
polite=0 topology=a idle=1 mem_list=""
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1 ;;
    --points) points="$2"; shift ;;
    --rounds) rounds="$2"; shift ;;
    --duration) duration="$2"; shift ;;
    --sides) sides="$2"; shift ;;
    --polite) polite=1 ;;
    --topology) topology="$2"; shift ;;
    --mem) mem_list="$mem_list,$2"; shift ;;
    --mem-m3) mem_list="$mem_list,M3" ;;
    --mem-m4) mem_list="$mem_list,M4" ;;
    --no-idle) idle=0 ;;
    --karat-only) sides=karat ;;
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done
case "$rounds" in '' | *[!0-9]* | 0) echo "--rounds must be a positive number" >&2; exit 2 ;; esac
case "$duration" in [1-9]*s) ;; *) echo "--duration must have the form <n>s" >&2; exit 2 ;; esac
case "$topology" in a | b) ;; *) echo "--topology must be a or b" >&2; exit 2 ;; esac
case ",$sides," in *,oracle,* | *,karat,*) ;; *) echo "--sides must contain oracle and/or karat" >&2; exit 2 ;; esac
if [ "$polite" = 1 ] && [ "${duration%s}" -gt 20 ]; then duration=20s; fi

# Optional memory points (`--mem`): M3, M4, M5a..M5d, M6a..M6c; `m5` and `m6` = all points of that milestone.
declare -A MEM=()
IFS=',' read -r -a _mem_items <<<"$mem_list"
for m in "${_mem_items[@]}"; do
  case "${m^^}" in
    '') ;;
    M3 | M4 | M5A | M5B | M5C | M5D | M6A | M6B | M6C) MEM[${m^^}]=1 ;;
    M5) MEM[M5A]=1 MEM[M5B]=1 MEM[M5C]=1 MEM[M5D]=1 ;;
    M6) MEM[M6A]=1 MEM[M6B]=1 MEM[M6C]=1 ;;
    *) echo "--mem: unknown point '$m' (M3, M4, M5a, M5b, M5c, M5d, M6a, M6b, M6c, m5, m6)" >&2; exit 2 ;;
  esac
done
want_mem() { [ -n "${MEM[$1]:-}" ]; }

bin="${BENCH_BIN:-/mnt/01DBBA1D2B3C1F60/karat-release/release/karat}"
target_dir="${BENCH_TARGET_DIR:-/mnt/01DBBA1D2B3C1F60/karat-release}"
db="${BENCH_DB:-karat_m5s25}"
sites="${BENCH_SITES_DIR:-var/sites-$db}"
port="${BENCH_PORT:-19325}"
port_b="${BENCH_PORT_B:-$((port + 100))}"
port_m6="${BENCH_PORT_M6:-$((port + 200))}"
app_bin="${BENCH_APP_BIN:-$target_dir/release/karat-demo}"
bundle_bin="${BENCH_BUNDLE_BIN:-target/desk-bundle/karat}"
app_db="${db}_app"
app_sites="var/sites-$app_db"
pool="${BENCH_POOL:-8}"
load_max="${BENCH_LOAD_MAX:-2.5}"
load_wait_max="${BENCH_LOAD_WAIT_MAX:-900}"
oha="${BENCH_OHA:-target/tools/oha}"
stamp="${BENCH_STAMP:-$(date -u +%Y%m%dT%H%M%SZ)}"
out="${BENCH_OUT:-target/bench}/$stamp"
tsv_dir="${BENCH_TSV_DIR:-docs/bench}"
idle_s="${BENCH_IDLE_S:-60}"
settle_s="${BENCH_SETTLE_S:-5}"
m5d_cycles="${BENCH_M5D_CYCLES:-50}"
export KARAT_JOBS_BACKEND="${KARAT_JOBS_BACKEND:-redis}"
for v in idle_s settle_s m5d_cycles port_b port_m6; do
  case "${!v}" in '' | *[!0-9]*) echo "$v is not an integer: '${!v}'" >&2; exit 2 ;; esac
done
# K-M5-88 (review G4 VW-6): BENCH_M5D_CYCLES 0 was accepted before but still ran one cycle (the first cycle is outside
# the loop), so env.txt recorded a number that did not happen. A value < 50 is allowed for a quick test, but the M5d
# decision of scripts/bench_summary.py becomes NO (M5d definition in docs/bench.md section 11.1: 50 cycles).
if [ "$((10#$m5d_cycles))" -lt 1 ]; then
  echo "BENCH_M5D_CYCLES must be at least 1 (M5d definition 50 cycles; < 50 makes the M5d decision invalid): '$m5d_cycles'" >&2
  exit 2
fi
m5d_cycles=$((10#$m5d_cycles))
if want_mem M5D && [ "$m5d_cycles" -lt 50 ]; then
  echo "WARNING: BENCH_M5D_CYCLES=$m5d_cycles < 50: the M5d memory decision will be NO (invalid cycles, K-M5-88)" >&2
fi
if { want_mem M5A || want_mem M5B || want_mem M5C; } && [ "$KARAT_JOBS_BACKEND" != redis ]; then
  echo "--mem M5a/M5b/M5c needs KARAT_JOBS_BACKEND=redis (karat worker/schedule/dev)" >&2
  exit 2
fi
summary_py=(python3 -I scripts/bench_summary.py)

# --- Measuring points (docs/bench.md section 2; scenarios scenarios/read/bench/*). Format: id|c|auth|path[|app]
# --------- c: comma-separated list; `1n2000` = c=1 with -n 2000 (p99 NFR-2) instead of a duration. auth: admin
# (Administrator session), limited/perm (test user session), token (API key of user_limited), guest. `app` at the end:
# measured on the sample app server, only the Karat side.
T2_PATH='/api/resource/KT%20Simple?fields=%5B%22*%22%5D&filters=%5B%5B%22name%22%2C%22like%22%2C%22kt-%25%22%5D%5D&limit=20'
# fields ["name","title","status","custom_note","custom_score","custom_grade"], filters [["name","like","kt5-%"]].
T12_PATH='/api/resource/KT%20Customized?fields=%5B%22name%22%2C%22title%22%2C%22status%22%2C%22custom_note%22%2C%22custom_score%22%2C%22custom_grade%22%5D&filters=%5B%5B%22name%22%2C%22like%22%2C%22kt5-%25%22%5D%5D&limit=20'
GETDOC='/api/method/frappe.desk.form.load.getdoc'
POINTS_ALL=(
  "T1|1,8,32|admin|/api/resource/KT%20Simple"
  "T2|8|admin|$T2_PATH"
  "T3|8|admin|/api/resource/DocField?fields=%5B%22*%22%5D&limit=500"
  "T4|8|limited|/api/resource/KT%20Simple"
  "T5|8|perm|/api/resource/KT%20Simple"
  "T6|8|token|/api/resource/KT%20Simple"
  "T7|1n2000,8|admin|$GETDOC?doctype=KT%20Simple&name=kt-simple-seed-1"
  "T8|1,8|admin|$GETDOC?doctype=KT%20Parent&name=KTP-00005"
  "T9|1,8|limited|$GETDOC?doctype=KT%20Simple&name=kt-simple-seed-1"
  "T10|8|guest|/api/method/ping"
  # M5 (plan M5 section 3.2 S25; scenarios/read/bench/{getdoc_customized,list_custom_fields}.yaml): the merged meta of
  # Custom Field + Property Setter (fixture v5 F2) in getdoc and in the column validation of a list.
  "T11|1,8|admin|$GETDOC?doctype=KT%20Customized&name=kt5-customized-1"
  "T12|8|admin|$T12_PATH"
  # M6: T13 = T1 on a site with the sample app; T14 = T7 for a DocType made in Desk (scenarios/read/bench/t14_*.yaml).
  "T13|1,8|admin|/api/resource/KT%20Simple|app"
  "T14|1n2000,8|admin|$GETDOC?doctype=KT6%20Bench&name=kt6-bench-1|app"
)
case "$points" in
  core) want=",T1,T3,T7," ;;
  m5) want=",T11,T12," ;;
  m6) want=",T1,T7,T13,T14," ;;
  all) want=",T1,T2,T3,T4,T5,T6,T7,T8,T9,T10,T11,T12,T13,T14," ;;
  none) want="" ;;
  *) want=",$points," ;;
esac
POINTS=()
for p in "${POINTS_ALL[@]}"; do
  case "$want" in *",${p%%|*},"*) POINTS+=("$p") ;; esac
done
if [ "$points" = none ]; then
  [ "${#MEM[@]}" -gt 0 ] || { echo "--points none needs --mem (nothing to measure)" >&2; exit 2; }
  sides=karat # without throughput points the oracle gets no load; the shared oracle lock is not taken
else
  [ "${#POINTS[@]}" -gt 0 ] || { echo "--points selects no point: $points" >&2; exit 2; }
fi
# The M6 servers needed. T13/T14 have no oracle side, so without the karat side both are dropped.
need_app_srv=0 need_t14=0
for i in "${!POINTS[@]}"; do
  case "${POINTS[$i]}" in *'|app') ;; *) continue ;; esac
  case ",$sides," in
    *,karat,*) need_app_srv=1; case "${POINTS[$i]}" in T14*) need_t14=1 ;; esac ;;
    *) echo "WARNING: ${POINTS[$i]%%|*} has only the karat side; skipped (--sides $sides)" >&2; unset "POINTS[$i]" ;;
  esac
done
POINTS=("${POINTS[@]}")
[ "$points" = none ] || [ "${#POINTS[@]}" -gt 0 ] || { echo "no points for --sides $sides: $points" >&2; exit 2; }
want_mem M6B && need_app_srv=1
need_app_db="$need_app_srv"
want_mem M6C && need_app_db=1

# --- Prerequisites -----------------------------------------------------------------------------------------------
check_oha() {
  if [ ! -x "$oha" ]; then
    echo "oha is missing at $oha. Download the official release, then check the sha256:" >&2
    echo "  curl -fsSL -o $oha $OHA_URL && chmod +x $oha && sha256sum $oha  # must be $OHA_SHA256" >&2
    return 2
  fi
  local sum
  sum="$(sha256sum "$oha" | cut -d' ' -f1)"
  [ "$sum" = "$OHA_SHA256" ] || { echo "sha256 $oha = $sum, not $OHA_SHA256 (oha $OHA_VERSION)" >&2; return 2; }
}

check_bin() { # path hint
  case "$1" in
    "$PWD"/target/release/* | target/release/*)
      echo "a release binary on the root disk is not allowed (M4-D15): use a CARGO_TARGET_DIR on /mnt" >&2; return 2 ;;
  esac
  [ -x "$1" ] || { echo "release binary missing: $1 ($2)" >&2; return 2; }
}

# t14_json 1|2: the POST body of the T14 DocType and document, from the `json:` lines of its scenario (one source with
# difftest).
T14_YAML=scenarios/read/bench/t14_getdoc_desk_doctype.yaml
t14_json() { sed -n 's/^      json: //p' "$T14_YAML" | sed -n "$1p"; }
check_t14() {
  python3 -I -c 'import json, sys
d = [json.loads(x) for x in sys.stdin]
assert [x["doctype"] for x in d] == ["DocType", d[0]["name"]] and d[1]["name"] == "kt6-bench-1", d' \
    < <(sed -n 's/^      json: //p' "$T14_YAML") 2>/dev/null ||
    { echo "$T14_YAML: the body of the T14 DocType and document cannot be read" >&2; return 2; }
}

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
_check_db_name "$db"
# G1B-3: the bench empties the Redis of this DB and writes to it (point M5d).
_refuse_user_db "$db" || exit 2
if [ "${BENCH_BUILD:-0}" = 1 ]; then
  build_pkgs=(-p karat-cli)
  [ "$need_app_db" = 0 ] || [ -n "${BENCH_APP_BIN:-}" ] || build_pkgs+=(-p karat_demo)
  echo "build release: CARGO_TARGET_DIR=$target_dir cargo build --release --locked ${build_pkgs[*]}"
  CARGO_TARGET_DIR="$target_dir" cargo build --release --locked "${build_pkgs[@]}"
  bin="$target_dir/release/karat"
fi
check_oha
check_bin "$bin" "BENCH_BUILD=1 builds it"
[ "$need_app_db" = 0 ] || check_bin "$app_bin" "karat-demo; BENCH_BUILD=1 builds it, or set BENCH_APP_BIN"
[ "$need_t14" = 0 ] || check_t14
if want_mem M6A; then
  check_bin "$bundle_bin" "scripts/probe/bundle.sh, or set BENCH_BUNDLE_BIN"
  # List of embedded assets, from the MANIFEST that scripts/probe/bundle.sh uses when it builds the bundle.
  [ -s var/.assets-tag ] || { echo "var/.assets-tag is missing: make karat-env" >&2; exit 2; }
  bundle_manifest="$(dirname "$bundle_bin")/$(tr -c 'A-Za-z0-9.+-' _ <var/.assets-tag | sed 's/_*$//')/MANIFEST.sha256"
  [ -s "$bundle_manifest" ] || { echo "MANIFEST of the bundle is missing: $bundle_manifest" >&2; exit 2; }
fi
bash -n "$0"
"${summary_py[@]}" selftest
if [ "$dry_run" = 1 ]; then
  echo "dry-run: oha $OHA_VERSION ok, binary $bin ok, ${#POINTS[@]} points (${points}), rounds $rounds, duration $duration," \
    "sides $sides, topology $topology, polite mode $polite, optional memory [${!MEM[*]}], DB $db, port $port/$port_b"
  [ "$need_app_db" = 0 ] || echo "  app server: $app_bin, DB $app_db, port $port_m6"
  ! want_mem M6A || echo "  bundle: $bundle_bin, $(wc -l <"$bundle_manifest") assets, port $((port_m6 + 1))"
  for p in "${POINTS[@]}"; do echo "  $p"; done
  exit 0
fi

oracle_running || { echo "the oracle is not running (make oracle-up)" >&2; exit 2; }
port_in_use "$port" && { echo "port $port is already used by another process" >&2; exit 2; }
if want_mem M5C && port_in_use "$port_b"; then echo "port $port_b (karat dev M5c) is already used by another process" >&2; exit 2; fi
if [ "$need_app_db" = 1 ] || want_mem M6A; then
  for i in 0 1 2; do
    port_in_use "$((port_m6 + i))" && { echo "port $((port_m6 + i)) (M6 server) is already used by another process" >&2; exit 2; }
  done
fi
# M4-D21 a: the shared oracle lock during the measurement (the exclusive window of a gate waits until we are done).
case ",$sides," in *,oracle,*) oracle_lock_shared || exit 2 ;; esac

mkdir -p "$out" "$tsv_dir"
chmod 700 "$out"
log="$out/karat.log"
echo "bench $stamp -> $out"

# Private DB from the snapshot (without FORCE: the shared assets are not copied again).
KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh >"$out/karat-env.log" 2>&1 ||
  { cat "$out/karat-env.log" >&2; exit 2; }
flush_karat_redis "$db" "$sites" >>"$out/karat-env.log"
# The sample app site in its own DB, so that T1-T12 stay on the same DB as before M6.
if [ "$need_app_db" = 1 ]; then
  restore_karat_db "$app_db" "$app_sites" >"$out/karat-env-app.log" 2>&1 || { cat "$out/karat-env-app.log" >&2; exit 2; }
fi

# --- Processes and PID groups --------------------------------------------------------------------------------------
container_pids() { docker top "$1" -eo pid 2>/dev/null | tail -n +2 | tr -s ' \n' ' '; }
proxy_pids() {
  local p
  for p in $(pgrep -x docker-proxy || true); do
    tr '\0' ' ' <"/proc/$p/cmdline" 2>/dev/null | grep -q -- "-host-port $1 " && printf '%s ' "$p"
  done
}
json_list() { local first=1 x; printf '['; for x in $1; do [ $first = 1 ] || printf ','; printf '%s' "$x"; first=0; done; printf ']'; }

db_env=()
if [ "$topology" = a ]; then
  db_ip="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}} {{end}}' karat-oracle-db-1 | awk '{print $1}')"
  [ -n "$db_ip" ] || { echo "cannot read the IP of the container karat-oracle-db-1 (topology a)" >&2; exit 2; }
  db_env=(FRAPPE_DB_HOST="$db_ip" FRAPPE_DB_PORT=3306)
fi

KARAT_PID=
sessions=()
declare -A BG=() # name -> pid of an extra Karat process (worker, schedule, dev; M5a-M5c)
stop_bg() { # name: SIGTERM, wait <= 45 s (the worker grace is 30 s), then SIGKILL
  local pid="${BG[$1]:-}" i
  [ -n "$pid" ] || return 0
  kill -TERM "$pid" 2>/dev/null || true
  for i in $(seq 1 90); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
  if kill -0 "$pid" 2>/dev/null; then
    echo "WARNING: $1 (pid $pid) did not stop within 45 s; SIGKILL" >&2
    kill -KILL "$pid" 2>/dev/null || true
  fi
  wait "$pid" 2>/dev/null || true
  unset "BG[$1]"
}
cleanup() {
  local s side user sid n
  for s in "${sessions[@]}"; do
    IFS='|' read -r side user sid <<<"$s"
    if [ "$side" = oracle ]; then
      curl -s -o /dev/null -m 10 -X POST -H 'Host: oracle.localhost' -H "Cookie: sid=$sid" \
        http://127.0.0.1:8020/api/method/logout || true
    elif [ "$side" = app ]; then
      curl -s -o /dev/null -m 10 -X POST -H 'Host: karat.localhost' -H "Cookie: sid=$sid" \
        "http://127.0.0.1:$port_m6/api/method/logout" || true
    elif [ -n "$KARAT_PID" ]; then
      curl -s -o /dev/null -m 10 -X POST -H 'Host: karat.localhost' -H "Cookie: sid=$sid" \
        "http://127.0.0.1:$port/api/method/logout" || true
    fi
  done
  for n in "${!BG[@]}"; do stop_bg "$n"; done
  rm -f "$out"/sid-* "$out"/jar-*
  rm -rf "$out/apps-bundle" "$out/sites-two"
  if [ -n "$KARAT_PID" ]; then
    kill -TERM "$KARAT_PID" 2>/dev/null || true
    wait "$KARAT_PID" 2>/dev/null || true
    KARAT_PID=
  fi
}
trap cleanup EXIT

bind="127.0.0.1:$port"
want_mem M3 && bind="$bind,[::1]:$port"
# Karat processes (serve, worker, schedule, dev) do not inherit the fd of the shared oracle lock (pattern of
# start_karat).
karat_env=(env -u KARAT_DB_MAX_CONNECTIONS "${db_env[@]}" KARAT_SITES="$sites" KARAT_ASSETS="${KARAT_ASSETS:-var/assets}"
  KARAT_APPS="${KARAT_APPS:-var/apps}" KARAT_JOBS_BACKEND="$KARAT_JOBS_BACKEND")
(
  [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
  exec "${karat_env[@]}" KARAT_BIND="$bind" KARAT_DB_MAX_CONNECTIONS="$pool" "$bin" serve
) >"$log" 2>&1 &
KARAT_PID=$!
wait_ping "http://127.0.0.1:$port" karat.localhost

start_bg() { # name command... : an extra Karat process, log $out/<name>.log
  local name="$1"
  shift
  (
    [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
    exec "${karat_env[@]}" "$@"
  ) >"$out/$name.log" 2>&1 &
  BG[$name]=$!
  echo "$(date -u +%FT%TZ) start $name pid ${BG[$name]}: $*" >>"$out/events.txt"
}
start_m6() { # name port_index command... : an M6 server on port_m6 + index, same pool as the main server
  local name="$1" p="$((port_m6 + $2))"
  shift 2
  start_bg "$name" env KARAT_BIND="127.0.0.1:$p" KARAT_DB_MAX_CONNECTIONS="$pool" "$@"
  KARAT_PID="${BG[$name]}" wait_ping "http://127.0.0.1:$p" karat.localhost || { tail -n 20 "$out/$name.log" >&2; exit 2; }
}
# --- Sample app server (T13, T14, M6b) --------------------------------------------------------------------------
TOKEN_SYSMGR='token ktsysmgrkey0001:ktsysmgrsec0001'
if [ "$need_app_db" = 1 ]; then
  (
    [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
    exec "${karat_env[@]}" KARAT_SITES="$app_sites" "$app_bin" --site karat.localhost install-app karat_demo
  ) >"$out/install-app.log" 2>&1 || { tail -n 20 "$out/install-app.log" >&2; exit 2; }
fi
[ "$need_app_srv" = 0 ] || start_m6 app 0 KARAT_SITES="$app_sites" "$app_bin" serve
if [ "$need_t14" = 1 ]; then
  t14_i=0
  for path in DocType KT6%20Bench; do
    t14_i=$((t14_i + 1))
    st="$(t14_json "$t14_i" | curl -s -o "$out/t14-$t14_i.json" -m 60 -w '%{http_code}' -H 'Host: karat.localhost' \
      -H "Authorization: $TOKEN_SYSMGR" -H 'Content-Type: application/json' --data-binary @- \
      "http://127.0.0.1:$port_m6/api/resource/$path" || true)"
    [ "$st" = 200 ] || { echo "T14: POST $path was answered with $st ($out/t14-$t14_i.json)" >&2; exit 2; }
  done
fi

mem_tsv="$out/mem.tsv"
printf 'point\tproc\tpid\tvmrss_kb\tvmhwm_kb\trssanon_kb\tvmswap_kb\tcpu_ms\twindow_s\tnote\n' >"$mem_tsv"
mem_of() { # point proc pid note [cpu_ms window_s]
  local st
  st="$(cat "/proc/$3/status" 2>/dev/null)" || {
    printf '%s\t%s\t%s\t\t\t\t\t\t\t%s\n' "$1" "$2" "$3" "PROCESS MISSING; $4" >>"$mem_tsv"
    return 0
  }
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" \
    "$(awk '/^VmRSS/{print $2}' <<<"$st")" "$(awk '/^VmHWM/{print $2}' <<<"$st")" \
    "$(awk '/^RssAnon/{print $2}' <<<"$st")" "$(awk '/^VmSwap/{print $2}' <<<"$st")" "${5:-}" "${6:-}" \
    "$4" >>"$mem_tsv"
}
clk_tck="$(getconf CLK_TCK)"
proc_ticks() { # pid -> utime+stime (ticks) from /proc/<pid>/stat; empty if there is no such process
  local s
  s="$(cat "/proc/$1/stat" 2>/dev/null)" || return 0
  s="${s##*) }"
  # shellcheck disable=SC2086
  set -- $s
  echo $((${12} + ${13}))
}
oracle_mem() { local p; for p in $(container_pids karat-oracle-backend-1); do mem_of "$1" gunicorn "$p" "$2"; done; }
mem_of M1 karat "$KARAT_PID" "just started + ping"
case ",$sides," in *,oracle,*) oracle_mem M1 "before the points" ;; esac

# --- Environment ------------------------------------------------------------------------------------------------
{
  echo "stamp: $stamp"
  echo "git_rev: $(git rev-parse HEAD)$(git diff --quiet HEAD -- crates Cargo.lock || echo ' (+uncommitted changes)')"
  echo "binary: $bin"
  echo "binary_sha256: $(sha256sum "$bin" | cut -d' ' -f1)"
  # A prebuilt binary (BENCH_BIN) may come from a rev other than the working tree: BENCH_BIN_REV records it.
  [ -z "${BENCH_BIN_REV:-}" ] || echo "binary_rev: $BENCH_BIN_REV"
  echo "rustc: $(rustc --version 2>/dev/null || echo '?')"
  echo "oha: oha $OHA_VERSION sha256 $OHA_SHA256 ($OHA_URL)"
  echo "host: $(lscpu 2>/dev/null | awk -F: '/Model name/{gsub(/^ +/,"",$2); print $2}'), $(nproc) thread, RAM $(free -g | awk '/Mem:/{print $2}') GiB, kernel $(uname -r)"
  echo "topology: $topology$([ "$topology" = a ] && echo " (DB ${db_env[*]}, Redis 127.0.0.1:6320 docker-proxy)" || echo " (DB 127.0.0.1:3320 docker-proxy, Redis 127.0.0.1:6320 docker-proxy)")"
  echo "pool: $pool"
  echo "rounds: $rounds"
  echo "duration: $duration"
  echo "polite: $polite"
  echo "sides: $sides"
  echo "points: $points"
  echo "mem: ${!MEM[*]}"
  echo "jobs_backend: $KARAT_JOBS_BACKEND"
  # One key per line (K-M5-88 VW-6): scripts/bench_summary.py reads env.txt by lines of `key: value`, so
  # m5d_cycles in the old combined line was never read (the parser now splits the old combined line too).
  echo "idle_s: $idle_s"
  echo "settle_s: $settle_s"
  echo "m5d_cycles: $m5d_cycles"
  echo "port_b: $port_b"
  if [ "$need_app_db" = 1 ] || want_mem M6A; then echo "port_m6: $port_m6"; fi
  if [ "$need_app_db" = 1 ]; then
    echo "app_binary: $app_bin"
    echo "app_binary_sha256: $(sha256sum "$app_bin" | cut -d' ' -f1)"
    echo "app_db: $app_db ($app_sites)"
  fi
  if want_mem M6A; then
    echo "bundle_binary: $bundle_bin"
    echo "bundle_binary_sha256: $(sha256sum "$bundle_bin" | cut -d' ' -f1)"
  fi
  echo "load_max: $load_max"
  echo "karat_log: $log"
  echo "db: $db ($sites)"
  echo "oracle: $(docker inspect -f '{{.Config.Image}}' karat-oracle-backend-1 2>/dev/null), gunicorn $(docker top karat-oracle-backend-1 -eo args 2>/dev/null | grep -m1 -o 'gunicorn .*' | grep -o -- '--workers[= ][0-9]*\|--threads[= ][0-9]*\|-w [0-9]*' | tr '\n' ' ')"
} >"$out/env.txt"

# --- Sessions (serial login) -------------------------------------------------------------------------------------
TOKEN_LIMITED='token ktlimitedkey001:ktlimitedsec001'
declare -A SID=()
# Server of a point: `oracle`, `karat`, or `app` (a point with `|app`, Karat side).
srv_of() { [ -n "$2" ] && echo "$2" || echo "$1"; } # side target
side_url() {
  case "$1" in
    oracle) echo http://127.0.0.1:8020 ;;
    app) echo "http://127.0.0.1:$port_m6" ;;
    *) echo "http://127.0.0.1:$port" ;;
  esac
}
side_host() { [ "$1" = oracle ] && echo oracle.localhost || echo karat.localhost; }
login() { # side auth
  local side="$1" auth="$2" usr pwd jar sid
  case "$auth" in
    admin) usr=Administrator pwd=admin ;;
    limited) usr=user_limited@example.com pwd='Karat#Test1' ;;
    perm) usr=user_perm@example.com pwd='Karat#Test1' ;;
    *) return 0 ;;
  esac
  jar="$out/jar-$side-$auth"
  curl -s -o /dev/null -m 30 -c "$jar" -H "Host: $(side_host "$side")" --data-urlencode "usr=$usr" \
    --data-urlencode "pwd=$pwd" "$(side_url "$side")/api/method/login"
  sid="$(awk '$6 == "sid" {print $7}' "$jar")"
  rm -f "$jar"
  [ -n "$sid" ] && [ "$sid" != Guest ] || { echo "login of $usr on $side failed" >&2; exit 2; }
  SID["$side|$auth"]="$sid"
  sessions+=("$side|$usr|$sid")
}
auth_headers() { # side auth -> header arguments of oha/curl (one per line)
  printf -- '-H\nHost: %s\n' "$(side_host "$1")"
  case "$2" in
    admin | limited | perm) printf -- '-H\nCookie: sid=%s\n' "${SID[$1|$2]}" ;;
    token) printf -- '-H\nAuthorization: %s\n' "$TOKEN_LIMITED" ;;
  esac
}
IFS=',' read -r -a SIDES <<<"$sides"
for s in "${SIDES[@]}"; do
  for p in "${POINTS[@]}"; do
    IFS='|' read -r _ _ auth _ target <<<"$p"
    [ "$s$target" != oracleapp ] || continue
    srv="$(srv_of "$s" "$target")"
    [ -n "${SID[$srv|$auth]:-}" ] || login "$srv" "$auth"
  done
done

# --- Body equality ------------------------------------------------------------------------------------------------
body_tsv="$out/body-check.tsv"
printf 'point\tstatus_o\tstatus_k\tbytes_o\tbytes_k\tmd5_o\tmd5_k\tsame\n' >"$body_tsv"
declare -A SKIP=()
t1_md5=
for p in "${POINTS[@]}"; do
  IFS='|' read -r id _ auth path target <<<"$p"
  declare -A st=() sz=() md=()
  for s in oracle karat; do
    case ",$sides,$target" in
      *,app) [ "$s" = karat ] ;;
      *",$s,"*) true ;;
      *) false ;;
    esac || { st[$s]=- sz[$s]=- md[$s]=-; continue; }
    srv="$(srv_of "$s" "$target")"
    mapfile -t hdr < <(auth_headers "$srv" "$auth")
    st[$s]="$(curl -s -m 60 -o "$out/body-$id-$s" -w '%{http_code}' "${hdr[@]}" "$(side_url "$srv")$path")"
    sz[$s]="$(stat -c %s "$out/body-$id-$s")"
    md[$s]="$(md5sum "$out/body-$id-$s" | cut -d' ' -f1)"
    rm -f "$out/body-$id-$s"
  done
  same=yes
  if [ "${md[oracle]}" != - ] && [ "${md[karat]}" != - ] &&
    { [ "${st[oracle]}" != "${st[karat]}" ] || [ "${md[oracle]}" != "${md[karat]}" ]; }; then
    same=NO
    SKIP[$id]=1
    echo "WARNING: $id differs (status ${st[oracle]}/${st[karat]}, bytes ${sz[oracle]}/${sz[karat]}); point skipped" >&2
  fi
  # T13 must equal T1 (the sample app does not change its list); the equality of T14 is guarded by its scenario, here
  # 200 is enough.
  if [ "$id" = T1 ]; then t1_md5="${md[karat]}"; fi
  if [ -n "$target" ]; then
    same=-
    if [ "${st[karat]}" != 200 ]; then same=NO; elif [ "$id" = T13 ] && [ -n "${t1_md5#-}" ]; then
      [ "${md[karat]}" = "$t1_md5" ] && same='yes (T1)' || same='NO (T1)'
    fi
    case "$same" in
      NO*) SKIP[$id]=1; echo "WARNING: $id status ${st[karat]}, same $same; point skipped" >&2 ;;
    esac
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$id" "${st[oracle]}" "${st[karat]}" "${sz[oracle]}" "${sz[karat]}" \
    "${md[oracle]}" "${md[karat]}" "$same" >>"$body_tsv"
  unset st sz md
done
[ "${#POINTS[@]}" -eq 0 ] || [ "${#SKIP[@]}" -lt "${#POINTS[@]}" ] || { echo "all points differ; cancelled" >&2; exit 4; }
mysql_count() {
  mysql -h127.0.0.1 -P"$ORACLE_DB_PORT" -uroot -p"$ORACLE_DB_ROOT_PASSWORD" -N -e "SELECT COUNT(*) FROM \`$2\`" "$1" 2>/dev/null || echo '?'
}
odb="$(oracle_db_name 2>/dev/null || echo '')"
for t in 'tabKT Simple' tabDocField; do
  echo "rows $t: oracle $( [ -n "$odb" ] && mysql_count "$odb" "$t" ) karat $(mysql_count "$db" "$t")" >>"$out/env.txt"
done

# --- Measurement --------------------------------------------------------------------------------------------------
loadavg() { cut -d' ' -f1 /proc/loadavg; }
wait_load() {
  local t0 la
  t0="$(date +%s)"
  la="$(loadavg)"
  while awk -v a="$la" -v m="$load_max" 'BEGIN { exit !(a > m) }'; do
    if [ $(($(date +%s) - t0)) -gt "$load_wait_max" ]; then
      echo "$1: load $la still > $load_max after $load_wait_max s; the measurement is cancelled (politeness guard)" >&2
      echo "$(date -u +%FT%TZ) $1 load_timeout $la" >>"$out/events.txt"
      return 1
    fi
    echo "$1: load $la > $load_max, wait 15 s" >&2
    sleep 15
    la="$(loadavg)"
  done
  echo "$(date -u +%FT%TZ) $1 load_ok $la waited $(($(date +%s) - t0)) s" >>"$out/events.txt"
}
groups_json() { # server (oracle, karat, app) -> file with the PID groups
  local f="$out/groups-$1.json"
  if [ "$1" = oracle ]; then
    printf '{"gunicorn":%s,"nginx":%s,"mariadbd":%s,"redis_oracle":%s,"dproxy_8020":%s}\n' \
      "$(json_list "$(container_pids karat-oracle-backend-1)")" "$(json_list "$(container_pids karat-oracle-frontend-1)")" \
      "$(json_list "$(container_pids karat-oracle-db-1)")" "$(json_list "$(container_pids karat-oracle-redis-cache-1)")" \
      "$(json_list "$(proxy_pids 8020)")" >"$f"
  else
    printf '{"karat":[%s],"mariadbd":%s,"redis_karat":%s,"dproxy_6320":%s,"dproxy_3320":%s}\n' \
      "$([ "$1" = app ] && echo "${BG[app]}" || echo "$KARAT_PID")" \
      "$(json_list "$(container_pids karat-oracle-db-1)")" "$(json_list "$(container_pids karat-redis-cache-1)")" \
      "$(json_list "$(proxy_pids 6320)")" "$(json_list "$(proxy_pids 3320)")" >"$f"
  fi
  echo "$f"
}
runs="$out/runs.jsonl"
aborted=0
for ((r = 1; r <= rounds && ${#POINTS[@]} > 0; r++)); do
  if ! wait_load "round $r"; then aborted=1; break; fi
  for p in "${POINTS[@]}"; do
    IFS='|' read -r id clist auth path target <<<"$p"
    [ -z "${SKIP[$id]:-}" ] || continue
    IFS=',' read -r -a cs <<<"$clist"
    for cspec in "${cs[@]}"; do
      c="${cspec%%n*}" n=
      [ "$cspec" = "$c" ] || n="${cspec#*n}"
      if [ "$polite" = 1 ] && [ "$c" -gt 8 ]; then continue; fi
      for s in "${SIDES[@]}"; do
        if [ "$polite" = 1 ] && [ "$s" = oracle ] && [ "$auth" = token ]; then continue; fi
        [ "$s$target" != oracleapp ] || continue
        srv="$(srv_of "$s" "$target")"
        tag="r$r-$id-c$c-${s:0:1}"
        tag="${tag^^}"
        mapfile -t hdr < <(auth_headers "$srv" "$auth")
        url="$(side_url "$srv")$path"
        "$oha" --no-tui --disable-compression --worker-threads 2 -c 8 -w -z 2s "${hdr[@]}" "$url" >/dev/null 2>&1 || true
        g="$(groups_json "$srv")"
        la="$(loadavg)"
        "${summary_py[@]}" snap "$g" >"$out/$tag.before.json"
        mode=(-w -z "$duration")
        [ -z "$n" ] || mode=(-n "$n")
        rc=0
        "$oha" --no-tui --disable-compression --worker-threads 2 -c "$c" "${mode[@]}" --output-format json \
          -o "$out/$tag.json" "${hdr[@]}" "$url" 2>"$out/$tag.stderr" || rc=$?
        "${summary_py[@]}" snap "$g" >"$out/$tag.after.json"
        "${summary_py[@]}" record --tag "$tag" --point "$id" --c "$c" --side "$s" --oha "$out/$tag.json" \
          --before "$out/$tag.before.json" --after "$out/$tag.after.json" --meta "round=$r" --meta "load1=$la" \
          --meta "oha_rc=$rc" --meta "n=$n" --meta "duration=$duration" >>"$runs"
        tail -n 1 "$runs" | python3 -I -c 'import json,sys; r=json.loads(sys.stdin.read()); print(r["tag"], "rps", round(r.get("rps") or 0, 1), "p99", round(r.get("p99_ms") or 0, 2), "status", r.get("status"), "load", r.get("load1"))'
      done
    done
  done
done

# --- Memory -------------------------------------------------------------------------------------------------------
mem_of M2 karat "$KARAT_PID" "after all points"
case ",$sides," in *,oracle,*) oracle_mem M2 "after all points" ;; esac
if [ "$idle" = 1 ]; then
  sleep "$idle_s"
  mem_of idle karat "$KARAT_PID" "after the points and ${idle_s} s without load (idle definition M4-D15 without E2E)"
fi
# --- M5 process memory (plan M5 section 3.2 S25; judged as "< 150 MB per process" SPEC.md:461) ---------------------
bg_note() { # name -> a note if the process is already dead
  local pid="${BG[$1]:-}"
  if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
    echo "$1 is DEAD before the measurement (see $1.log): $(tail -n 3 "$out/$1.log" 2>/dev/null | tr '\n\t' '  ')" >&2
    printf 'DEAD (see %s.log); ' "$1"
  fi
}
measure_idle() { # point=name... : BENCH_SETTLE_S without load, then one shared idle window BENCH_IDLE_S; VmRSS + CPU
  local pair pt n pid t1 cpu
  local -A t0=()
  sleep "$settle_s"
  for pair in "$@"; do
    n="${pair#*=}" pid="${BG[${pair#*=}]:-}"
    t0[$n]="$([ -z "$pid" ] || proc_ticks "$pid")"
  done
  sleep "$idle_s"
  for pair in "$@"; do
    pt="${pair%%=*}" n="${pair#*=}" pid="${BG[${pair#*=}]:-}" cpu=
    t1="$([ -z "$pid" ] || proc_ticks "$pid")"
    [ -z "${t0[$n]}" ] || [ -z "$t1" ] || cpu=$(((t1 - t0[$n]) * 1000 / clk_tck))
    mem_of "$pt" "$n" "${pid:--}" "$(bg_note "$n")${NOTE[$pt]:-}; idle ${settle_s} + ${idle_s} s" "$cpu" "$idle_s"
  done
}
declare -A NOTE=()
sched_flag="$(mysql -h127.0.0.1 -P"$ORACLE_DB_PORT" -uroot -p"$ORACLE_DB_ROOT_PASSWORD" -N -e \
  "SELECT value FROM tabSingles WHERE doctype = 'System Settings' AND field = 'enable_scheduler'" "$db" 2>/dev/null ||
  echo '?')"
NOTE[M5a]="karat worker idle (queues short,default,long empty, concurrency 1)"
NOTE[M5b]="karat schedule idle (enable_scheduler ${sched_flag:-?} from the snapshot; default tick 60 s)"
NOTE[M5c]="karat dev idle alone (web + worker + scheduler in one process, port $port_b, after a ping)"
idle_pairs=()
if want_mem M5A; then start_bg worker "$bin" worker; idle_pairs+=(M5a=worker); fi
if want_mem M5B; then start_bg schedule "$bin" schedule; idle_pairs+=(M5b=schedule); fi
[ "${#idle_pairs[@]}" -eq 0 ] || measure_idle "${idle_pairs[@]}"

if want_mem M5D; then
  # Upstream frappe/custom/doctype/custom_field/custom_field.py: on_update (clear_cache(doctype=dt) + updatedb; the
  # column already exists after cycle 1, so there is no DDL) and on_trash (Property Setters of the field, DocType
  # Layout, clear_cache; the column is not dropped). Token of user_sysmgr (System Manager, DocPerm of Custom Field) so
  # that no session CSRF is needed.
  [ -n "${BG[worker]:-}" ] || start_bg worker "$bin" worker # the delete jobs (Redis queue) run as in the topology
  m5d_codes="$out/m5d-codes.txt"
  : >"$m5d_codes"
  cf_body='{"dt":"KT Customized","fieldname":"bench_m5d","label":"Bench M5d","fieldtype":"Data","insert_after":"custom_note"}'
  getdoc_cz="$GETDOC?doctype=KT%20Customized&name=kt5-customized-1"
  kreq() { # method path [JSON body]
    local a=(-s -o /dev/null -m 60 -w '%{http_code}' -X "$1" -H 'Host: karat.localhost' -H "Authorization: $TOKEN_SYSMGR")
    [ -z "${3:-}" ] || a+=(-H 'Content-Type: application/json' --data "$3")
    printf '%s\t%s %s\n' "$(curl "${a[@]}" "http://127.0.0.1:$port$2" || true)" "$1" "$2" >>"$m5d_codes"
  }
  m5d_cycle() {
    kreq POST '/api/resource/Custom%20Field' "$cf_body"
    kreq GET "$getdoc_cz"
    kreq DELETE '/api/resource/Custom%20Field/KT%20Customized-bench_m5d'
    kreq GET "$getdoc_cz"
  }
  kreq GET "$getdoc_cz"
  mem_of M5d-pre karat "$KARAT_PID" "serve before the Custom Field cycles (after one getdoc of KT Customized)"
  m5d_cycle
  mem_of M5d-1 karat "$KARAT_PID" "serve after cycle 1 (warm-up of the Custom Field path)"
  # VmRSS/RssAnon trace every 10 cycles (m5d-trace.tsv): tells growth that levels off (caches, allocator arenas)
  # from growth that is linear per cycle.
  printf 'cycle\tvmrss_kb\trssanon_kb\n' >"$out/m5d-trace.tsv"
  for ((i = 2; i <= m5d_cycles; i++)); do
    m5d_cycle
    if ((i % 10 == 0)); then
      printf '%s\t%s\t%s\n' "$i" "$(awk '/^VmRSS/{print $2}' "/proc/$KARAT_PID/status" 2>/dev/null)" \
        "$(awk '/^RssAnon/{print $2}' "/proc/$KARAT_PID/status" 2>/dev/null)" >>"$out/m5d-trace.tsv"
    fi
  done
  ok="$(grep -c '^2' "$m5d_codes" || true)"
  mem_of M5d karat "$KARAT_PID" \
    "serve after $m5d_cycles add/delete cycles of the Custom Field KT Customized-bench_m5d ($ok/$(wc -l <"$m5d_codes") responses 2xx)"
fi
for n in worker schedule; do stop_bg "$n"; done

if want_mem M5C; then
  start_bg dev "$bin" dev --port "$port_b" --db-max-connections 4
  for i in $(seq 1 60); do
    kill -0 "${BG[dev]}" 2>/dev/null || break
    curl -fsS -m 2 -H 'Host: karat.localhost' "http://127.0.0.1:$port_b/api/method/ping" 2>/dev/null | grep -q pong && break
    sleep 0.5
  done
  measure_idle M5c=dev
  stop_bg dev
fi

# --- M6 memory (docs/bench.md section 12): the three servers run together, are warmed up, then one idle window ------
m6_failed=
warm_up() { # point name port_index host [path...] : login, Desk, list, getdoc, then the extra paths; every request is recorded
  local pt="$1" name="$2" base="http://127.0.0.1:$((port_m6 + $3))" host="$4" codes="$out/m6-$1-codes.txt" jar="$out/jar-m6-$1" p
  shift 4
  curl -s -o /dev/null -m 30 -c "$jar" -w '%{http_code}\tlogin\n' -H "Host: $host" --data-urlencode usr=Administrator \
    --data-urlencode pwd=admin "$base/api/method/login" >>"$codes" || true
  for p in /desk '/api/resource/KT%20Simple' "$GETDOC?doctype=KT%20Simple&name=kt-simple-seed-1" "$@"; do
    curl -s -o /dev/null -m 60 -b "$jar" -w '%{http_code}\t%{url_effective}\n' -H "Host: $host" "$base$p" >>"$codes" || true
  done
  # No logout: the session is in the private DB of this run.
  rm -f "$jar"
  echo "$(date -u +%FT%TZ) warm $pt $name $host: $(wc -l <"$codes") requests" >>"$out/events.txt"
}
m6_pairs=()
if want_mem M6A; then
  # App files: frappe is embedded, karat_fixtures is copied (AppFiles rejects a symlink that leaves KARAT_APPS).
  mkdir -p "$out/apps-bundle"
  cp -rL var/apps/karat_fixtures "$out/apps-bundle/"
  start_m6 bundle 1 KARAT_ASSETS="$out/no-assets" KARAT_APPS="$out/apps-bundle" "$bundle_bin" serve
  warm_up M6a bundle 1 karat.localhost
  # Every embedded asset once, like a browser (gzip); the asset `source` must be the bundle, not var/assets.
  python3 -I -c 'import sys, urllib.parse
for line in sys.stdin:
    print("url = \"%s/assets/%s\"\noutput = /dev/null" % (sys.argv[1], urllib.parse.quote(line.rstrip("\n")[66:])))' \
    "http://127.0.0.1:$((port_m6 + 1))" <"$bundle_manifest" >"$out/m6a-assets.curl"
  curl -s -m 600 -H 'Host: karat.localhost' -H 'Accept-Encoding: gzip' -w '%{http_code}\t%{url_effective}\n' \
    -K "$out/m6a-assets.curl" >>"$out/m6-M6a-codes.txt" || true
  grep 'Desk assets' "$out/bundle.log" | grep -q embedded || printf '000\tthe Desk assets are not from the bundle\n' >>"$out/m6-M6a-codes.txt"
  # Requests that were not sent count as failed too: 4 warm-up requests and one per asset.
  m6a_n=$((4 + $(wc -l <"$bundle_manifest")))
  [ "$(wc -l <"$out/m6-M6a-codes.txt")" -ge "$m6a_n" ] || printf '000\tfewer than %s requests\n' "$m6a_n" >>"$out/m6-M6a-codes.txt"
  NOTE[M6a]="serve with a bundle after each of $(wc -l <"$bundle_manifest") embedded assets was requested once"
  m6_pairs+=(M6a=bundle)
fi
HELLO='/api/method/karat_demo.api.hello?name=bench'
if want_mem M6B; then
  warm_up M6b app 0 karat.localhost "$HELLO"
  NOTE[M6b]="karat-demo serve with karat_demo installed$([ "${#POINTS[@]}" -eq 0 ] || echo ', after all points')"
  m6_pairs+=(M6b=app)
fi
if want_mem M6C; then
  # Two sites: the app site (karat.localhost) and the main site of this run (two.localhost), each with its own DB.
  mkdir -p "$out/sites-two"
  cp "$app_sites"/common_site_config.json "$out/sites-two/"
  cp -r "$app_sites/karat.localhost" "$out/sites-two/karat.localhost"
  cp -r "$sites/karat.localhost" "$out/sites-two/two.localhost"
  start_m6 two 2 KARAT_SITES="$out/sites-two" "$app_bin" serve
  warm_up M6c two 2 karat.localhost "$HELLO"
  warm_up M6c two 2 two.localhost
  NOTE[M6c]="one karat-demo serve with two warm sites"
  m6_pairs+=(M6c=two)
fi
if [ "${#m6_pairs[@]}" -gt 0 ]; then
  for p in "${m6_pairs[@]}"; do
    m6_failed="$m6_failed ${p%%=*}=$(grep -vc '^200' "$out/m6-${p%%=*}-codes.txt" || true)"
  done
  measure_idle "${m6_pairs[@]}"
fi
for n in bundle two; do stop_bg "$n"; done

# --- Optional memory M3/M4 (after M5: worst case as information, not the idle definition) ------------------------
if want_mem M3; then
  # Slot playwright (M5-D24); lock order release -> heavy -> playwright (handoff-s25 section 2).
  if (cd e2e && ../scripts/res-lock.sh run playwright --label "bench-M3-$stamp" -- env TARGET=karat \
    KARAT_URL="http://karat.localhost:$port" npx playwright test --project=desk tests/desk-user-limited.spec.ts) \
    >"$out/e2e-m3.log" 2>&1; then note="E2E desk-user-limited passed"; else
    note="E2E desk-user-limited FAILED (see e2e-m3.log)"; fi
  sleep "$idle_s"
  mem_of M3 karat "$KARAT_PID" "$note, then ${idle_s} s without load"
fi
if want_mem M4; then
  [ -n "${SID[karat|admin]:-}" ] || login karat admin
  codes="$out/m4-getdoctype-codes.txt"
  : >"$codes"
  mysql -h127.0.0.1 -P"$ORACLE_DB_PORT" -uroot -p"$ORACLE_DB_ROOT_PASSWORD" -N \
    -e 'SELECT name FROM tabDocType WHERE istable = 0 ORDER BY name' "$db" 2>/dev/null |
    while IFS= read -r dt; do
      code="$(curl -s -o /dev/null -m 60 -w '%{http_code}' -G -H 'Host: karat.localhost' \
        -H "Cookie: sid=${SID[karat|admin]}" --data-urlencode "doctype=$dt" \
        "http://127.0.0.1:$port/api/method/frappe.desk.form.load.getdoctype")"
      printf '%s\t%s\n' "$code" "$dt" >>"$codes"
    done
  mem_of M4 karat "$KARAT_PID" "after getdoctype of $(wc -l <"$codes") non-child DocTypes ($(grep -c '^200' "$codes" || true) x 200)"
fi

{
  echo "karat_5xx: $(grep -c '"status":5[0-9][0-9]' "$log" || true)"
  echo "karat_m1_log: $(grep -c 'Karat M1:' "$log" || true)"
  for n in worker schedule dev app bundle two; do
    [ ! -f "$out/$n.log" ] || echo "karat_m1_log_$n: $(grep -c 'Karat M1:' "$out/$n.log" || true)"
  done
  [ ! -f "$out/m5d-codes.txt" ] || echo "m5d_non2xx: $(grep -vc '^2' "$out/m5d-codes.txt" || true)"
  [ -z "$m6_failed" ] || echo "m6_failed:$m6_failed"
  for n in app bundle two; do
    [ ! -f "$out/$n.log" ] || echo "karat_5xx_$n: $(grep -c '"status":5[0-9][0-9]' "$out/$n.log" || true)"
  done
  echo "aborted: $aborted"
} >>"$out/env.txt"

cleanup
trap - EXIT
for f in "$log" "$out"/worker.log "$out"/schedule.log "$out"/{dev,app,bundle,two}.log; do [ ! -f "$f" ] || gzip -f "$f"; done
"${summary_py[@]}" summary --runs "$runs" --env "$out/env.txt" --mem "$mem_tsv" --body "$body_tsv" \
  --tsv "$tsv_dir/$stamp.tsv" --md "$out/summary.md"
cat "$out/summary.md"
[ "$aborted" = 0 ] || exit 3
