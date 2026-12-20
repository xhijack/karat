#!/usr/bin/env bash
# Bench NFR-2 (SPEC.md:461, SPEC.md:549, SPEC.md:592; M4-D15, K-G1-1; M5: plan M5 bagian 3.2 S25, M5-D24; protokol
# docs/bench.md, riset docs/m4/bench.md 5.4 dan 7.1).
#
#   scripts/res-lock.sh run release --label bench -- scripts/heavy.sh scripts/bench.sh [opsi]
#   make bench ARGS="..."              (baris Makefile memakai pembungkus yang sama)
#
# Kerja paralel M5 (M5-D24, K-M5-59): pengukuran memegang slot `release` (eksklusif, juga dipakai build release) lalu
# kunci giliran `scripts/heavy.sh`, urutan selalu release -> heavy seperti build release, supaya tidak ada build atau uji
# berat agen lain selama run dan kedua kunci tidak saling menunggu. Skrip tidak mengambil slot itu sendiri (fd `run`
# tidak diwariskan; mengambil ulang dari dalam akan menunggu diri sendiri). `--mem M3` mengambil slot `playwright`.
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
#   - memori proses M5 (opsional, `--mem`; dinilai "< 150 MB per proses" SPEC.md:461): M5a `karat worker` idle dan M5b
#     `karat schedule` idle (dinyalakan bersama seperti topologi `bench start`; VmRSS dan CPU di jendela diam
#     BENCH_IDLE_S sesudah BENCH_SETTLE_S), M5d (sesudah M5a/M5b, worker dan scheduler masih hidup): VmRSS `karat serve`
#     sebelum, sesudah siklus pertama, dan sesudah BENCH_M5D_CYCLES siklus tambah/hapus Custom Field `bench_m5d` di KT
#     Customized (token user_sysmgr; siklus = POST Custom Field, getdoc, DELETE Custom Field, getdoc), lalu M5c `karat
#     dev` idle sendirian di BENCH_PORT_B sesudah worker dan scheduler dimatikan (scheduler dev tidak berebut lease);
#     urutan: M2, idle, M5a/M5b, M5d, M5c, lalu M3 dan M4 (kasus terburuk, sesudah titik M5 supaya M5d tidak memuat
#     beban E2E/getdoctype semua DocType);
#   - data mentah (oha JSON, sampel /proc, log Karat, env) di target/bench/<stamp>/, ringkasan TSV di
#     docs/bench/<stamp>.tsv, ringkasan Markdown di target/bench/<stamp>/summary.md.
#
# Opsi:
#   --dry-run          cek prasyarat (oha, binary, skrip) dan selftest ringkasan, tanpa server dan tanpa oracle
#   --points LIST      core (bawaan: T1 c=1,8,32; T3 c=8; T7 c=1 n=2000 dan c=8), m5 (T11, T12), all (T1..T12),
#                      none (tanpa titik throughput: hanya memori, sisi karat), atau daftar dipisah koma (mis. T1,T11)
#   --rounds N         jumlah putaran (bawaan 3)
#   --duration D       durasi run oha (bawaan 10s)
#   --sides LIST       oracle,karat (bawaan), atau salah satunya
#   --polite           mode gelombang paralel: titik ber-c > 8 dan T6 (token menulis DB oracle) dilewati, durasi
#                      dibatasi 20 dtk; angka bersifat indikatif
#   --topology a|b     a (bawaan, resmi): DB Karat langsung ke IP container MariaDB (setara gunicorn -> db);
#                      b: lewat docker-proxy 127.0.0.1:3320 (setelan CI dan karat-env.sh)
#   --mem LIST         titik memori opsional dipisah koma: M3, M4, M5a, M5b, M5c, M5d, atau m5 (= M5a..M5d)
#   --mem-m3           sama dengan --mem M3: memori sesudah satu run E2E desk-user-limited.spec.ts TARGET=karat
#                      (butuh e2e/node_modules; slot playwright res-lock)
#   --mem-m4           sama dengan --mem M4: memori sesudah getdoctype semua DocType non-child (kasus terburuk)
#   --no-idle          lewati diam 60 dtk untuk memori idle (jendela M5a-M5c tetap BENCH_IDLE_S)
#   --karat-only       sama dengan --sides karat (tanpa beban ke oracle; rasio tidak dihitung)
#
# Env:
#   BENCH_BIN          binary release (bawaan /mnt/01DBBA1D2B3C1F60/karat-release/release/karat)
#   BENCH_BIN_REV      rev git sumber binary bila bukan HEAD working tree (dicatat di env.txt dan ringkasan)
#   BENCH_BUILD=1      bangun dulu: CARGO_TARGET_DIR=$BENCH_TARGET_DIR cargo build --release --locked -p karat-cli
#                      (pemanggil memegang slot release, lihat di atas)
#   BENCH_TARGET_DIR   (bawaan /mnt/01DBBA1D2B3C1F60/karat-release)
#   BENCH_DB           DB Karat (bawaan karat_m5s25)    BENCH_SITES_DIR (bawaan var/sites-$BENCH_DB)
#   BENCH_PORT         port Karat (bawaan 19325)        BENCH_POOL (bawaan 8 = gunicorn 2 x 4, K18)
#   BENCH_PORT_B       port `karat dev` M5c (bawaan BENCH_PORT + 100)
#   BENCH_LOAD_MAX     (2.5)  BENCH_LOAD_WAIT_MAX (900)  BENCH_OUT (target/bench)  BENCH_STAMP (UTC sekarang)
#   BENCH_OHA          (target/tools/oha)  BENCH_TSV_DIR (docs/bench)  BENCH_IDLE_S (60)  BENCH_SETTLE_S (5)
#   BENCH_M5D_CYCLES   (50; minimal 1, < 50 membuat putusan M5d tidak sah, K-M5-88)  KARAT_JOBS_BACKEND (bawaan redis,
#                      M5-D9 g; worker/schedule/dev membutuhkannya)
#   BENCH_KEEP_DB=1    jangan DROP DB/sites/Redis Karat di akhir (bawaan: dibiarkan; pembersihan tahap terpisah)
#
# Exit: 0 selesai, 2 prasyarat/konfigurasi salah, 3 dibatalkan penjaga beban, 4 kesetaraan body gagal semua titik.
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
    *) echo "opsi tidak dikenal: $1" >&2; exit 2 ;;
  esac
  shift
done
case "$rounds" in '' | *[!0-9]* | 0) echo "--rounds harus bilangan positif" >&2; exit 2 ;; esac
case "$duration" in [1-9]*s) ;; *) echo "--duration harus berbentuk <n>s" >&2; exit 2 ;; esac
case "$topology" in a | b) ;; *) echo "--topology harus a atau b" >&2; exit 2 ;; esac
case ",$sides," in *,oracle,* | *,karat,*) ;; *) echo "--sides harus memuat oracle dan/atau karat" >&2; exit 2 ;; esac
if [ "$polite" = 1 ] && [ "${duration%s}" -gt 20 ]; then duration=20s; fi

# Titik memori opsional (`--mem`): M3, M4, M5a..M5d; `m5` = keempat titik M5 (plan M5 bagian 3.2 S25).
declare -A MEM=()
IFS=',' read -r -a _mem_items <<<"$mem_list"
for m in "${_mem_items[@]}"; do
  case "${m^^}" in
    '') ;;
    M3 | M4 | M5A | M5B | M5C | M5D) MEM[${m^^}]=1 ;;
    M5) MEM[M5A]=1 MEM[M5B]=1 MEM[M5C]=1 MEM[M5D]=1 ;;
    *) echo "--mem: titik tidak dikenal '$m' (M3, M4, M5a, M5b, M5c, M5d, m5)" >&2; exit 2 ;;
  esac
done
want_mem() { [ -n "${MEM[$1]:-}" ]; }

bin="${BENCH_BIN:-/mnt/01DBBA1D2B3C1F60/karat-release/release/karat}"
target_dir="${BENCH_TARGET_DIR:-/mnt/01DBBA1D2B3C1F60/karat-release}"
db="${BENCH_DB:-karat_m5s25}"
sites="${BENCH_SITES_DIR:-var/sites-$db}"
port="${BENCH_PORT:-19325}"
port_b="${BENCH_PORT_B:-$((port + 100))}"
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
for v in idle_s settle_s m5d_cycles port_b; do
  case "${!v}" in '' | *[!0-9]*) echo "$v bukan bilangan bulat: '${!v}'" >&2; exit 2 ;; esac
done
# K-M5-88 (review G4 VW-6): BENCH_M5D_CYCLES 0 dulu diterima tetapi tetap menjalankan satu siklus (siklus pertama di
# luar loop), sehingga env.txt mencatat jumlah yang tidak terjadi. Nilai < 50 boleh untuk uji cepat, tetapi putusan M5d
# scripts/bench_summary.py menjadi TIDAK (definisi M5d docs/bench.md bagian 11.1: 50 siklus).
if [ "$((10#$m5d_cycles))" -lt 1 ]; then
  echo "BENCH_M5D_CYCLES minimal 1 (definisi M5d 50 siklus; < 50 membuat putusan M5d tidak sah): '$m5d_cycles'" >&2
  exit 2
fi
m5d_cycles=$((10#$m5d_cycles))
if want_mem M5D && [ "$m5d_cycles" -lt 50 ]; then
  echo "PERINGATAN: BENCH_M5D_CYCLES=$m5d_cycles < 50: putusan memori M5d akan TIDAK (siklus tidak sah, K-M5-88)" >&2
fi
if { want_mem M5A || want_mem M5B || want_mem M5C; } && [ "$KARAT_JOBS_BACKEND" != redis ]; then
  echo "--mem M5a/M5b/M5c butuh KARAT_JOBS_BACKEND=redis (karat worker/schedule/dev)" >&2
  exit 2
fi
summary_py=(python3 -I scripts/bench_summary.py)

# --- Titik ukur (docs/bench.md bagian 2; skenario scenarios/read/bench/*). Format: id|c|auth|path ---------------
# c: daftar dipisah koma; `1n2000` = c=1 dengan -n 2000 (p99 NFR-2) alih-alih durasi.
# auth: admin (sesi Administrator), limited/perm (sesi user uji), token (user_limited API key), guest.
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
  # M5 (plan M5 bagian 3.2 S25; scenarios/read/bench/{getdoc_customized,list_custom_fields}.yaml): meta gabungan
  # Custom Field + Property Setter (fixture v5 F2) di getdoc dan di validasi kolom list.
  "T11|1,8|admin|$GETDOC?doctype=KT%20Customized&name=kt5-customized-1"
  "T12|8|admin|$T12_PATH"
)
case "$points" in
  core) want=",T1,T3,T7," ;;
  m5) want=",T11,T12," ;;
  all) want=",T1,T2,T3,T4,T5,T6,T7,T8,T9,T10,T11,T12," ;;
  none) want="" ;;
  *) want=",$points," ;;
esac
POINTS=()
for p in "${POINTS_ALL[@]}"; do
  case "$want" in *",${p%%|*},"*) POINTS+=("$p") ;; esac
done
if [ "$points" = none ]; then
  [ "${#MEM[@]}" -gt 0 ] || { echo "--points none butuh --mem (tidak ada yang diukur)" >&2; exit 2; }
  sides=karat # tanpa titik throughput oracle tidak dibebani; kunci bersama oracle tidak diambil
else
  [ "${#POINTS[@]}" -gt 0 ] || { echo "--points tidak memilih titik: $points" >&2; exit 2; }
fi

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
    "sisi $sides, topologi $topology, mode sopan $polite, memori opsional [${!MEM[*]}], DB $db, port $port/$port_b"
  for p in "${POINTS[@]}"; do echo "  $p"; done
  exit 0
fi

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
_check_db_name "$db"
oracle_running || { echo "oracle belum jalan (make oracle-up)" >&2; exit 2; }
port_in_use "$port" && { echo "port $port sudah dipakai proses lain" >&2; exit 2; }
if want_mem M5C && port_in_use "$port_b"; then echo "port $port_b (karat dev M5c) sudah dipakai proses lain" >&2; exit 2; fi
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
declare -A BG=() # nama -> pid proses Karat tambahan (worker, schedule, dev; M5a-M5c)
stop_bg() { # nama: SIGTERM, tunggu <= 45 dtk (grace worker 30 dtk), lalu SIGKILL
  local pid="${BG[$1]:-}" i
  [ -n "$pid" ] || return 0
  kill -TERM "$pid" 2>/dev/null || true
  for i in $(seq 1 90); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
  if kill -0 "$pid" 2>/dev/null; then
    echo "PERINGATAN: $1 (pid $pid) tidak berhenti dalam 45 dtk; SIGKILL" >&2
    kill -KILL "$pid" 2>/dev/null || true
  fi
  wait "$pid" 2>/dev/null || true
  unset "BG[$1]"
}
cleanup() {
  local s side user sid n
  for n in "${!BG[@]}"; do stop_bg "$n"; done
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
want_mem M3 && bind="$bind,[::1]:$port"
# Proses Karat (serve, worker, schedule, dev) tidak mewarisi fd kunci bersama oracle (pola start_karat).
karat_env=(env -u KARAT_DB_MAX_CONNECTIONS "${db_env[@]}" KARAT_SITES="$sites" KARAT_ASSETS="${KARAT_ASSETS:-var/assets}"
  KARAT_APPS="${KARAT_APPS:-var/apps}" KARAT_JOBS_BACKEND="$KARAT_JOBS_BACKEND")
(
  [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
  exec "${karat_env[@]}" KARAT_BIND="$bind" KARAT_DB_MAX_CONNECTIONS="$pool" "$bin" serve
) >"$log" 2>&1 &
KARAT_PID=$!
wait_ping "http://127.0.0.1:$port" karat.localhost

mem_tsv="$out/mem.tsv"
printf 'point\tproc\tpid\tvmrss_kb\tvmhwm_kb\trssanon_kb\tvmswap_kb\tcpu_ms\twindow_s\tnote\n' >"$mem_tsv"
mem_of() { # point proc pid note [cpu_ms window_s]
  local st
  st="$(cat "/proc/$3/status" 2>/dev/null)" || {
    printf '%s\t%s\t%s\t\t\t\t\t\t\t%s\n' "$1" "$2" "$3" "PROSES TIDAK ADA; $4" >>"$mem_tsv"
    return 0
  }
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" \
    "$(awk '/^VmRSS/{print $2}' <<<"$st")" "$(awk '/^VmHWM/{print $2}' <<<"$st")" \
    "$(awk '/^RssAnon/{print $2}' <<<"$st")" "$(awk '/^VmSwap/{print $2}' <<<"$st")" "${5:-}" "${6:-}" \
    "$4" >>"$mem_tsv"
}
clk_tck="$(getconf CLK_TCK)"
proc_ticks() { # pid -> utime+stime (tick) dari /proc/<pid>/stat; kosong bila proses tidak ada
  local s
  s="$(cat "/proc/$1/stat" 2>/dev/null)" || return 0
  s="${s##*) }"
  # shellcheck disable=SC2086
  set -- $s
  echo $((${12} + ${13}))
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
  # Binary prabangun (BENCH_BIN) bisa berasal dari rev lain daripada working tree: BENCH_BIN_REV mencatatnya.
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
  # Satu kunci per baris (K-M5-88 VW-6): scripts/bench_summary.py membaca env.txt per baris `kunci: nilai`, jadi
  # m5d_cycles di baris gabungan lama tidak pernah terbaca (parser kini juga memecah baris gabungan lama).
  echo "idle_s: $idle_s"
  echo "settle_s: $settle_s"
  echo "m5d_cycles: $m5d_cycles"
  echo "port_b: $port_b"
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
[ "${#POINTS[@]}" -eq 0 ] || [ "${#SKIP[@]}" -lt "${#POINTS[@]}" ] || { echo "semua titik beda; batal" >&2; exit 4; }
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
for ((r = 1; r <= rounds && ${#POINTS[@]} > 0; r++)); do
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
# --- Memori proses M5 (plan M5 bagian 3.2 S25; dinilai "< 150 MB per proses" SPEC.md:461) -------------------------
start_bg() { # nama perintah... : proses Karat tambahan (binary release yang sama), log $out/<nama>.log
  local name="$1"
  shift
  (
    [ -z "${_ORACLE_SHARED_FD:-}" ] || exec {_ORACLE_SHARED_FD}>&-
    exec "${karat_env[@]}" "$@"
  ) >"$out/$name.log" 2>&1 &
  BG[$name]=$!
  echo "$(date -u +%FT%TZ) start $name pid ${BG[$name]}: $*" >>"$out/events.txt"
}
bg_note() { # nama -> keterangan bila proses sudah mati
  local pid="${BG[$1]:-}"
  if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
    echo "$1 MATI sebelum diukur (lihat $1.log): $(tail -n 3 "$out/$1.log" 2>/dev/null | tr '\n\t' '  ')" >&2
    printf 'MATI (lihat %s.log); ' "$1"
  fi
}
measure_idle() { # titik=nama... : diam BENCH_SETTLE_S, lalu jendela diam BENCH_IDLE_S bersama; VmRSS + CPU jendela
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
    mem_of "$pt" "$n" "${pid:--}" "$(bg_note "$n")${NOTE[$pt]:-}; diam ${settle_s} + ${idle_s} dtk" "$cpu" "$idle_s"
  done
}
declare -A NOTE=()
sched_flag="$(mysql -h127.0.0.1 -P"$ORACLE_DB_PORT" -uroot -p"$ORACLE_DB_ROOT_PASSWORD" -N -e \
  "SELECT value FROM tabSingles WHERE doctype = 'System Settings' AND field = 'enable_scheduler'" "$db" 2>/dev/null ||
  echo '?')"
NOTE[M5a]="karat worker idle (antrean short,default,long kosong, concurrency 1)"
NOTE[M5b]="karat schedule idle (enable_scheduler ${sched_flag:-?} dari snapshot; tick bawaan 60 dtk)"
NOTE[M5c]="karat dev idle sendirian (web + worker + scheduler satu proses, port $port_b, sesudah ping)"
idle_pairs=()
if want_mem M5A; then start_bg worker "$bin" worker; idle_pairs+=(M5a=worker); fi
if want_mem M5B; then start_bg schedule "$bin" schedule; idle_pairs+=(M5b=schedule); fi
[ "${#idle_pairs[@]}" -eq 0 ] || measure_idle "${idle_pairs[@]}"

if want_mem M5D; then
  # Upstream frappe/custom/doctype/custom_field/custom_field.py: on_update (clear_cache(doctype=dt) + updatedb; kolom
  # sudah ada sesudah siklus 1 sehingga tanpa DDL) dan on_trash (Property Setter field, DocType Layout, clear_cache;
  # kolom tidak dibuang). Token user_sysmgr (System Manager, DocPerm Custom Field) supaya tanpa CSRF sesi.
  [ -n "${BG[worker]:-}" ] || start_bg worker "$bin" worker # job hapus (antrean Redis) dikerjakan seperti topologi
  m5d_codes="$out/m5d-codes.txt"
  : >"$m5d_codes"
  tok_sysmgr='token ktsysmgrkey0001:ktsysmgrsec0001'
  cf_body='{"dt":"KT Customized","fieldname":"bench_m5d","label":"Bench M5d","fieldtype":"Data","insert_after":"custom_note"}'
  getdoc_cz="$GETDOC?doctype=KT%20Customized&name=kt5-customized-1"
  kreq() { # metode path [body JSON]
    local a=(-s -o /dev/null -m 60 -w '%{http_code}' -X "$1" -H 'Host: karat.localhost' -H "Authorization: $tok_sysmgr")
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
  mem_of M5d-pre karat "$KARAT_PID" "serve sebelum siklus Custom Field (sesudah satu getdoc KT Customized)"
  m5d_cycle
  mem_of M5d-1 karat "$KARAT_PID" "serve sesudah siklus 1 (pemanasan jalur Custom Field)"
  # Jejak VmRSS/RssAnon tiap 10 siklus (m5d-trace.tsv): membedakan pertumbuhan yang mendatar (cache, arena alokator)
  # dari yang linear per siklus.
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
    "serve sesudah $m5d_cycles siklus tambah/hapus Custom Field KT Customized-bench_m5d ($ok/$(wc -l <"$m5d_codes") respons 2xx)"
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

# --- Memori opsional M3/M4 (sesudah M5: kasus terburuk informasi, bukan definisi idle) ---------------------------
if want_mem M3; then
  # Slot playwright (M5-D24); urutan kunci release -> heavy -> playwright (handoff-s25 bagian 2).
  if (cd e2e && ../scripts/res-lock.sh run playwright --label "bench-M3-$stamp" -- env TARGET=karat \
    KARAT_URL="http://karat.localhost:$port" npx playwright test --project=desk tests/desk-user-limited.spec.ts) \
    >"$out/e2e-m3.log" 2>&1; then note="E2E desk-user-limited lulus"; else
    note="E2E desk-user-limited GAGAL (lihat e2e-m3.log)"; fi
  sleep "$idle_s"
  mem_of M3 karat "$KARAT_PID" "$note, lalu diam ${idle_s} dtk"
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
  mem_of M4 karat "$KARAT_PID" "sesudah getdoctype $(wc -l <"$codes") DocType non-child ($(grep -c '^200' "$codes" || true) x 200)"
fi

{
  echo "karat_5xx: $(grep -c '"status":5[0-9][0-9]' "$log" || true)"
  echo "karat_m1_log: $(grep -c 'Karat M1:' "$log" || true)"
  for n in worker schedule dev; do
    [ ! -f "$out/$n.log" ] || echo "karat_m1_log_$n: $(grep -c 'Karat M1:' "$out/$n.log" || true)"
  done
  [ ! -f "$out/m5d-codes.txt" ] || echo "m5d_non2xx: $(grep -vc '^2' "$out/m5d-codes.txt" || true)"
  echo "aborted: $aborted"
} >>"$out/env.txt"

cleanup
trap - EXIT
for f in "$log" "$out"/worker.log "$out"/schedule.log "$out"/dev.log; do [ ! -f "$f" ] || gzip -f "$f"; done
"${summary_py[@]}" summary --runs "$runs" --env "$out/env.txt" --mem "$mem_tsv" --body "$body_tsv" \
  --tsv "$tsv_dir/$stamp.tsv" --md "$out/summary.md"
cat "$out/summary.md"
[ "$aborted" = 0 ] || exit 3
