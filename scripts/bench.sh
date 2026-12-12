#!/usr/bin/env bash
# Bench NFR-2 (SPEC.md:461, SPEC.md:549; M4-D15, K-G1-1; protokol docs/bench.md, riset docs/m4/bench.md 5.4 dan 7.1).
#
#   scripts/bench.sh [opsi]            (make bench ARGS="...")
#
# Membandingkan oracle (http://127.0.0.1:8020, Host oracle.localhost) dengan `karat serve` build release:
#   - prasyarat: oha 1.17.0 terpatok sha256 (target/tools/oha), binary release dari CARGO_TARGET_DIR di /mnt
#     (bukan target/release di disk root, M4-D15), oracle jalan, DB Karat pribadi dari snapshot
#     (scripts/karat-env.sh tanpa FORCE), prefix Redis DB itu dikosongkan;
#   - penjaga sopan: sebelum setiap putaran load 1 menit harus <= BENCH_LOAD_MAX (bawaan 2,5); bila tidak turun dalam
#     BENCH_LOAD_WAIT_MAX detik, pengukuran batal (exit 3). Penjaga tidak boleh dimatikan untuk angka resmi;
#   - login serial semua user yang dibutuhkan (Gate 1 kejutan 13), cookie di target/bench/<stamp>/ (mode 600),
#     logout dan hapus di akhir;
#   - kesetaraan: setiap titik di-GET sekali di kedua sisi; status dan md5 body harus sama (body-check.tsv), titik
#     yang beda dilewati (skenario scenarios/read/bench/* memeriksa hal yang sama di difftest);
#   - urutan per titik O/K/O/K/O/K (BENCH_ROUNDS putaran, tiap putaran semua titik O lalu K), pemanasan c=8 2 dtk
#     tepat sebelum setiap run, oha `--no-tui --disable-compression --worker-threads 2`, keep-alive;
#   - akuntansi CPU per request dari /proc (gunicorn, nginx, mariadbd, redis, docker-proxy, karat) lewat
#     scripts/bench_summary.py, memori M1 (baru start), M2 (sesudah semua titik), idle (diam 60 dtk), M3 (opsional:
#     sesudah E2E desk-user-limited TARGET=karat), M4 (opsional: getdoctype semua DocType non-child);
#   - data mentah (oha JSON, sampel /proc, log Karat, env) di target/bench/<stamp>/, ringkasan TSV di
#     docs/bench/<stamp>.tsv, ringkasan Markdown di target/bench/<stamp>/summary.md.
#
# Opsi:
#   --dry-run          cek prasyarat (oha, binary, skrip) dan selftest ringkasan, tanpa server dan tanpa oracle
#   --points LIST      core (bawaan: T1 c=1,8,32; T3 c=8; T7 c=1 n=2000 dan c=8), all (T1..T10), atau daftar
#                      dipisah koma (mis. T1,T3)
#   --rounds N         jumlah putaran (bawaan 3)
#   --duration D       durasi run oha (bawaan 10s)
#   --sides LIST       oracle,karat (bawaan), atau salah satunya
#   --polite           mode gelombang paralel: titik ber-c > 8 dan T6 (token menulis DB oracle) dilewati, durasi
#                      dibatasi 20 dtk; angka bersifat indikatif
#   --topology a|b     a (bawaan, resmi): DB Karat langsung ke IP container MariaDB (setara gunicorn -> db);
#                      b: lewat docker-proxy 127.0.0.1:3320 (setelan CI dan karat-env.sh)
#   --mem-m3           memori M3 sesudah satu run E2E desk-user-limited.spec.ts TARGET=karat (butuh e2e/node_modules)
#   --mem-m4           memori M4 sesudah getdoctype semua DocType non-child (kasus terburuk)
#   --no-idle          lewati diam 60 dtk untuk memori idle
#   --karat-only       sama dengan --sides karat (tanpa beban ke oracle; rasio tidak dihitung)
#
# Env:
#   BENCH_BIN          binary release (bawaan /mnt/01DBBA1D2B3C1F60/karat-release/release/karat)
#   BENCH_BUILD=1      bangun dulu: CARGO_TARGET_DIR=$BENCH_TARGET_DIR cargo build --release --locked -p karat-cli
#   BENCH_TARGET_DIR   (bawaan /mnt/01DBBA1D2B3C1F60/karat-release)
#   BENCH_DB           DB Karat (bawaan karat_m4s17)    BENCH_SITES_DIR (bawaan var/sites-$BENCH_DB)
#   BENCH_PORT         port Karat (bawaan 18317)        BENCH_POOL (bawaan 8 = gunicorn 2 x 4, K18)
#   BENCH_LOAD_MAX     (2.5)  BENCH_LOAD_WAIT_MAX (900)  BENCH_OUT (target/bench)  BENCH_STAMP (UTC sekarang)
#   BENCH_OHA          (target/tools/oha)  BENCH_TSV_DIR (docs/bench)  BENCH_IDLE_S (60)
#   BENCH_KEEP_DB=1    jangan DROP DB/sites/Redis Karat di akhir (bawaan: dibiarkan; pembersihan tahap terpisah)
#
# Exit: 0 selesai, 2 prasyarat/konfigurasi salah, 3 dibatalkan penjaga beban, 4 kesetaraan body gagal semua titik.
set -euo pipefail
cd "$(dirname "$0")/.."

OHA_VERSION=1.17.0
OHA_SHA256=85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2
OHA_URL="https://github.com/hatoo/oha/releases/download/v${OHA_VERSION}/oha-linux-amd64"

dry_run=0 points=core rounds="${BENCH_ROUNDS:-3}" duration="${BENCH_DURATION:-10s}" sides=oracle,karat
polite=0 topology=a mem_m3=0 mem_m4=0 idle=1
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1 ;;
    --points) points="$2"; shift ;;
    --rounds) rounds="$2"; shift ;;
    --duration) duration="$2"; shift ;;
    --sides) sides="$2"; shift ;;
    --polite) polite=1 ;;
    --topology) topology="$2"; shift ;;
    --mem-m3) mem_m3=1 ;;
    --mem-m4) mem_m4=1 ;;
    --no-idle) idle=0 ;;
    --karat-only) sides=karat ;;
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d'; exit 0 ;;
    *) echo "opsi tidak dikenal: $1" >&2; exit 2 ;;
  esac
  shift
done
case "$rounds" in '' | *[!0-9]* | 0) echo "--rounds harus bilangan positif" >&2; exit 2 ;; esac
case "$duration" in [1-9]*s) ;; *) echo "--duration harus berbentuk <n>s" >&2; exit 2 ;; esac
case "$topology" in a | b) ;; *) echo "--topology harus a atau b" >&2; exit 2 ;; esac
case ",$sides," in *,oracle,* | *,karat,*) ;; *) echo "--sides harus memuat oracle dan/atau karat" >&2; exit 2 ;; esac
if [ "$polite" = 1 ] && [ "${duration%s}" -gt 20 ]; then duration=20s; fi

bin="${BENCH_BIN:-/mnt/01DBBA1D2B3C1F60/karat-release/release/karat}"
target_dir="${BENCH_TARGET_DIR:-/mnt/01DBBA1D2B3C1F60/karat-release}"
db="${BENCH_DB:-karat_m4s17}"
sites="${BENCH_SITES_DIR:-var/sites-$db}"
port="${BENCH_PORT:-18317}"
pool="${BENCH_POOL:-8}"
load_max="${BENCH_LOAD_MAX:-2.5}"
load_wait_max="${BENCH_LOAD_WAIT_MAX:-900}"
oha="${BENCH_OHA:-target/tools/oha}"
stamp="${BENCH_STAMP:-$(date -u +%Y%m%dT%H%M%SZ)}"
out="${BENCH_OUT:-target/bench}/$stamp"
tsv_dir="${BENCH_TSV_DIR:-docs/bench}"
idle_s="${BENCH_IDLE_S:-60}"
summary_py=(python3 -I scripts/bench_summary.py)

# --- Titik ukur (docs/bench.md bagian 2; skenario scenarios/read/bench/*). Format: id|c|auth|path ---------------
# c: daftar dipisah koma; `1n2000` = c=1 dengan -n 2000 (p99 NFR-2) alih-alih durasi.
# auth: admin (sesi Administrator), limited/perm (sesi user uji), token (user_limited API key), guest.
T2_PATH='/api/resource/KT%20Simple?fields=%5B%22*%22%5D&filters=%5B%5B%22name%22%2C%22like%22%2C%22kt-%25%22%5D%5D&limit=20'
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
)
case "$points" in
  core) want=",T1,T3,T7," ;;
  all) want=",T1,T2,T3,T4,T5,T6,T7,T8,T9,T10," ;;
  *) want=",$points," ;;
esac
POINTS=()
for p in "${POINTS_ALL[@]}"; do
  case "$want" in *",${p%%|*},"*) POINTS+=("$p") ;; esac
done
[ "${#POINTS[@]}" -gt 0 ] || { echo "--points tidak memilih titik: $points" >&2; exit 2; }

# --- Prasyarat ---------------------------------------------------------------------------------------------------
check_oha() {
  if [ ! -x "$oha" ]; then
    echo "oha belum ada di $oha. Unduh rilis resmi lalu cek sha256:" >&2
    echo "  curl -fsSL -o $oha $OHA_URL && chmod +x $oha && sha256sum $oha  # harus $OHA_SHA256" >&2
    return 2
  fi
  local sum
  sum="$(sha256sum "$oha" | cut -d' ' -f1)"
  [ "$sum" = "$OHA_SHA256" ] || { echo "sha256 $oha = $sum, bukan $OHA_SHA256 (oha $OHA_VERSION)" >&2; return 2; }
}

check_bin() {
  case "$bin" in
    "$PWD"/target/release/* | target/release/*)
      echo "binary release di disk root dilarang (M4-D15): pakai CARGO_TARGET_DIR di /mnt" >&2; return 2 ;;
  esac
  [ -x "$bin" ] || { echo "binary release tidak ada: $bin (BENCH_BUILD=1 untuk membangun)" >&2; return 2; }
}

if [ "${BENCH_BUILD:-0}" = 1 ]; then
  echo "build release: CARGO_TARGET_DIR=$target_dir cargo build --release --locked -p karat-cli"
  CARGO_TARGET_DIR="$target_dir" cargo build --release --locked -p karat-cli
  bin="$target_dir/release/karat"
fi
check_oha
check_bin
bash -n "$0"
"${summary_py[@]}" selftest
if [ "$dry_run" = 1 ]; then
  echo "dry-run: oha $OHA_VERSION ok, binary $bin ok, ${#POINTS[@]} titik (${points}), putaran $rounds, durasi $duration," \
    "sisi $sides, topologi $topology, mode sopan $polite"
  for p in "${POINTS[@]}"; do echo "  $p"; done
  exit 0
fi

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
_check_db_name "$db"
oracle_running || { echo "oracle belum jalan (make oracle-up)" >&2; exit 2; }
port_in_use "$port" && { echo "port $port sudah dipakai proses lain" >&2; exit 2; }
# M4-D21 a: kunci bersama oracle selama pengukuran (jendela eksklusif gerbang menunggu kita selesai).
case ",$sides," in *,oracle,*) oracle_lock_shared || exit 2 ;; esac

mkdir -p "$out" "$tsv_dir"
chmod 700 "$out"
log="$out/karat.log"
echo "bench $stamp -> $out"

# DB pribadi dari snapshot (tanpa FORCE: tidak menyalin ulang aset bersama).
KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh >"$out/karat-env.log" 2>&1 ||
  { cat "$out/karat-env.log" >&2; exit 2; }
flush_karat_redis "$db" "$sites" >>"$out/karat-env.log"

# --- Proses dan kelompok PID ---------------------------------------------------------------------------------------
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
  [ -n "$db_ip" ] || { echo "IP container karat-oracle-db-1 tidak terbaca (topologi a)" >&2; exit 2; }
  db_env=(FRAPPE_DB_HOST="$db_ip" FRAPPE_DB_PORT=3306)
fi

KARAT_PID=
sessions=()
cleanup() {
  local s side user sid
  for s in "${sessions[@]}"; do
    IFS='|' read -r side user sid <<<"$s"
    if [ "$side" = oracle ]; then
      curl -s -o /dev/null -m 10 -X POST -H 'Host: oracle.localhost' -H "Cookie: sid=$sid" \
        http://127.0.0.1:8020/api/method/logout || true
    elif [ -n "$KARAT_PID" ]; then
      curl -s -o /dev/null -m 10 -X POST -H 'Host: karat.localhost' -H "Cookie: sid=$sid" \
        "http://127.0.0.1:$port/api/method/logout" || true
    fi
  done
  rm -f "$out"/sid-* "$out"/jar-*
  if [ -n "$KARAT_PID" ]; then
    kill -TERM "$KARAT_PID" 2>/dev/null || true
    wait "$KARAT_PID" 2>/dev/null || true
    KARAT_PID=
  fi
}
trap cleanup EXIT

bind="127.0.0.1:$port"
[ "$mem_m3" = 1 ] && bind="$bind,[::1]:$port"
(
  [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
  exec env "${db_env[@]}" KARAT_BIND="$bind" KARAT_SITES="$sites" KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" \
    KARAT_APPS="${KARAT_APPS:-var/apps}" KARAT_DB_MAX_CONNECTIONS="$pool" "$bin" serve
) >"$log" 2>&1 &
KARAT_PID=$!
wait_ping "http://127.0.0.1:$port" karat.localhost

mem_tsv="$out/mem.tsv"
printf 'point\tproc\tpid\tvmrss_kb\tvmhwm_kb\trssanon_kb\tvmswap_kb\tnote\n' >"$mem_tsv"
mem_of() { # point proc pid note
  local st
  st="$(cat "/proc/$3/status" 2>/dev/null)" || return 0
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" \
    "$(awk '/^VmRSS/{print $2}' <<<"$st")" "$(awk '/^VmHWM/{print $2}' <<<"$st")" \
    "$(awk '/^RssAnon/{print $2}' <<<"$st")" "$(awk '/^VmSwap/{print $2}' <<<"$st")" "$4" >>"$mem_tsv"
}
oracle_mem() { local p; for p in $(container_pids karat-oracle-backend-1); do mem_of "$1" gunicorn "$p" "$2"; done; }
mem_of M1 karat "$KARAT_PID" "baru start + ping"
case ",$sides," in *,oracle,*) oracle_mem M1 "sebelum titik" ;; esac

# --- Lingkungan -------------------------------------------------------------------------------------------------
{
  echo "stamp: $stamp"
  echo "git_rev: $(git rev-parse HEAD)$(git diff --quiet HEAD -- crates Cargo.lock || echo ' (+perubahan belum di-commit)')"
  echo "binary: $bin"
  echo "binary_sha256: $(sha256sum "$bin" | cut -d' ' -f1)"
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
  echo "load_max: $load_max"
  echo "karat_log: $log"
  echo "db: $db ($sites)"
  echo "oracle: $(docker inspect -f '{{.Config.Image}}' karat-oracle-backend-1 2>/dev/null), gunicorn $(docker top karat-oracle-backend-1 -eo args 2>/dev/null | grep -m1 -o 'gunicorn .*' | grep -o -- '--workers[= ][0-9]*\|--threads[= ][0-9]*\|-w [0-9]*' | tr '\n' ' ')"
} >"$out/env.txt"

# --- Sesi (login serial) -----------------------------------------------------------------------------------------
TOKEN_LIMITED='token ktlimitedkey001:ktlimitedsec001'
declare -A SID=()
side_url() { [ "$1" = oracle ] && echo http://127.0.0.1:8020 || echo "http://127.0.0.1:$port"; }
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
  [ -n "$sid" ] && [ "$sid" != Guest ] || { echo "login $usr di $side gagal" >&2; exit 2; }
  SID["$side|$auth"]="$sid"
  sessions+=("$side|$usr|$sid")
}
auth_headers() { # side auth -> argumen header oha/curl (satu per baris)
  printf -- '-H\nHost: %s\n' "$(side_host "$1")"
  case "$2" in
    admin | limited | perm) printf -- '-H\nCookie: sid=%s\n' "${SID[$1|$2]}" ;;
    token) printf -- '-H\nAuthorization: %s\n' "$TOKEN_LIMITED" ;;
  esac
}
IFS=',' read -r -a SIDES <<<"$sides"
for s in "${SIDES[@]}"; do
  for p in "${POINTS[@]}"; do
    IFS='|' read -r _ _ auth _ <<<"$p"
    [ -n "${SID[$s|$auth]:-}" ] || login "$s" "$auth"
  done
done

# --- Kesetaraan body ----------------------------------------------------------------------------------------------
body_tsv="$out/body-check.tsv"
printf 'point\tstatus_o\tstatus_k\tbytes_o\tbytes_k\tmd5_o\tmd5_k\tsame\n' >"$body_tsv"
declare -A SKIP=()
for p in "${POINTS[@]}"; do
  IFS='|' read -r id _ auth path <<<"$p"
  declare -A st=() sz=() md=()
  for s in oracle karat; do
    case ",$sides," in *",$s,"*) ;; *) st[$s]=- sz[$s]=- md[$s]=-; continue ;; esac
    mapfile -t hdr < <(auth_headers "$s" "$auth")
    st[$s]="$(curl -s -m 60 -o "$out/body-$id-$s" -w '%{http_code}' "${hdr[@]}" "$(side_url "$s")$path")"
    sz[$s]="$(stat -c %s "$out/body-$id-$s")"
    md[$s]="$(md5sum "$out/body-$id-$s" | cut -d' ' -f1)"
    rm -f "$out/body-$id-$s"
  done
  same=ya
  if [ "${md[oracle]}" != - ] && [ "${md[karat]}" != - ] &&
    { [ "${st[oracle]}" != "${st[karat]}" ] || [ "${md[oracle]}" != "${md[karat]}" ]; }; then
    same=TIDAK
    SKIP[$id]=1
    echo "PERINGATAN: $id beda (status ${st[oracle]}/${st[karat]}, byte ${sz[oracle]}/${sz[karat]}); titik dilewati" >&2
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$id" "${st[oracle]}" "${st[karat]}" "${sz[oracle]}" "${sz[karat]}" \
    "${md[oracle]}" "${md[karat]}" "$same" >>"$body_tsv"
  unset st sz md
done
[ "${#SKIP[@]}" -lt "${#POINTS[@]}" ] || { echo "semua titik beda; batal" >&2; exit 4; }
mysql_count() {
  mysql -h127.0.0.1 -P"$ORACLE_DB_PORT" -uroot -p"$ORACLE_DB_ROOT_PASSWORD" -N -e "SELECT COUNT(*) FROM \`$2\`" "$1" 2>/dev/null || echo '?'
}
odb="$(oracle_db_name 2>/dev/null || echo '')"
for t in 'tabKT Simple' tabDocField; do
  echo "rows $t: oracle $( [ -n "$odb" ] && mysql_count "$odb" "$t" ) karat $(mysql_count "$db" "$t")" >>"$out/env.txt"
done

# --- Pengukuran ---------------------------------------------------------------------------------------------------
loadavg() { cut -d' ' -f1 /proc/loadavg; }
wait_load() {
  local t0 la
  t0="$(date +%s)"
  la="$(loadavg)"
  while awk -v a="$la" -v m="$load_max" 'BEGIN { exit !(a > m) }'; do
    if [ $(($(date +%s) - t0)) -gt "$load_wait_max" ]; then
      echo "$1: load $la masih > $load_max sesudah $load_wait_max dtk; pengukuran dibatalkan (penjaga sopan)" >&2
      echo "$(date -u +%FT%TZ) $1 load_timeout $la" >>"$out/events.txt"
      return 1
    fi
    echo "$1: load $la > $load_max, tunda 15 dtk" >&2
    sleep 15
    la="$(loadavg)"
  done
  echo "$(date -u +%FT%TZ) $1 load_ok $la tunggu $(($(date +%s) - t0)) dtk" >>"$out/events.txt"
}
groups_json() { # side -> berkas kelompok PID
  local f="$out/groups-$1.json"
  if [ "$1" = oracle ]; then
    printf '{"gunicorn":%s,"nginx":%s,"mariadbd":%s,"redis_oracle":%s,"dproxy_8020":%s}\n' \
      "$(json_list "$(container_pids karat-oracle-backend-1)")" "$(json_list "$(container_pids karat-oracle-frontend-1)")" \
      "$(json_list "$(container_pids karat-oracle-db-1)")" "$(json_list "$(container_pids karat-oracle-redis-cache-1)")" \
      "$(json_list "$(proxy_pids 8020)")" >"$f"
  else
    printf '{"karat":[%s],"mariadbd":%s,"redis_karat":%s,"dproxy_6320":%s,"dproxy_3320":%s}\n' "$KARAT_PID" \
      "$(json_list "$(container_pids karat-oracle-db-1)")" "$(json_list "$(container_pids karat-redis-cache-1)")" \
      "$(json_list "$(proxy_pids 6320)")" "$(json_list "$(proxy_pids 3320)")" >"$f"
  fi
  echo "$f"
}
runs="$out/runs.jsonl"
aborted=0
for ((r = 1; r <= rounds; r++)); do
  if ! wait_load "putaran $r"; then aborted=1; break; fi
  for p in "${POINTS[@]}"; do
    IFS='|' read -r id clist auth path <<<"$p"
    [ -z "${SKIP[$id]:-}" ] || continue
    IFS=',' read -r -a cs <<<"$clist"
    for cspec in "${cs[@]}"; do
      c="${cspec%%n*}" n=
      [ "$cspec" = "$c" ] || n="${cspec#*n}"
      if [ "$polite" = 1 ] && [ "$c" -gt 8 ]; then continue; fi
      for s in "${SIDES[@]}"; do
        if [ "$polite" = 1 ] && [ "$s" = oracle ] && [ "$auth" = token ]; then continue; fi
        tag="r$r-$id-c$c-${s:0:1}"
        tag="${tag^^}"
        mapfile -t hdr < <(auth_headers "$s" "$auth")
        url="$(side_url "$s")$path"
        "$oha" --no-tui --disable-compression --worker-threads 2 -c 8 -w -z 2s "${hdr[@]}" "$url" >/dev/null 2>&1 || true
        g="$(groups_json "$s")"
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

# --- Memori -------------------------------------------------------------------------------------------------------
mem_of M2 karat "$KARAT_PID" "sesudah semua titik"
case ",$sides," in *,oracle,*) oracle_mem M2 "sesudah semua titik" ;; esac
if [ "$idle" = 1 ]; then
  sleep "$idle_s"
  mem_of idle karat "$KARAT_PID" "sesudah titik dan diam ${idle_s} dtk (definisi idle M4-D15 tanpa E2E)"
fi
if [ "$mem_m3" = 1 ]; then
  if (cd e2e && TARGET=karat KARAT_URL="http://karat.localhost:$port" npx playwright test --project=desk \
    tests/desk-user-limited.spec.ts) >"$out/e2e-m3.log" 2>&1; then note="E2E desk-user-limited lulus"; else
    note="E2E desk-user-limited GAGAL (lihat e2e-m3.log)"; fi
  sleep "$idle_s"
  mem_of M3 karat "$KARAT_PID" "$note, lalu diam ${idle_s} dtk"
fi
if [ "$mem_m4" = 1 ]; then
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
  mem_of M4 karat "$KARAT_PID" "sesudah getdoctype $(wc -l <"$codes") DocType non-child ($(grep -c '^200' "$codes" || true) x 200)"
fi
{
  echo "karat_5xx: $(grep -c '"status":5[0-9][0-9]' "$log" || true)"
  echo "karat_m1_log: $(grep -c 'Karat M1:' "$log" || true)"
  echo "aborted: $aborted"
} >>"$out/env.txt"

cleanup
trap - EXIT
gzip -f "$log"
"${summary_py[@]}" summary --runs "$runs" --env "$out/env.txt" --mem "$mem_tsv" --body "$body_tsv" \
  --tsv "$tsv_dir/$stamp.tsv" --md "$out/summary.md"
cat "$out/summary.md"
[ "$aborted" = 0 ] || exit 3
