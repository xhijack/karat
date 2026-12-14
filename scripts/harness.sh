# shellcheck shell=bash
# Fungsi bersama harness difftest dan e2e-karat. Dipakai lewat `source scripts/harness.sh` dari
# root repo oleh scripts/difftest.sh dan scripts/e2e-karat.sh (dan lewat keduanya oleh Makefile
# serta scripts/ci.sh). Lihat docs/difftest.md.

compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
ORACLE_DB_ROOT_PASSWORD="${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}"
ORACLE_DB_PORT="${ORACLE_DB_PORT:-3320}"
KARAT_PID=

oracle_running() {
  "${compose[@]}" ps --status running --services 2>/dev/null | grep -qx backend
}

# Nama database site oracle.localhost (dibuat acak oleh `bench new-site`).
oracle_db_name() {
  "${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
    python3 -I -c 'import json, sys; print(json.load(sys.stdin)["db_name"])'
}

_mariadb_root() {
  "${compose[@]}" exec -T db mariadb -uroot -p"$ORACLE_DB_ROOT_PASSWORD" "$@"
}

_check_db_name() {
  case "$1" in
    '' | *[!A-Za-z0-9_]*) echo "nama database tidak valid: '$1'" >&2; return 1 ;;
  esac
}

# --- Kunci oracle (docs/m4/plan.md M4-D21 a) -------------------------------------------------------------------
# Satu file kunci untuk semua pemakai oracle hidup di server ini: /tmp/karat-oracle.lock (KARAT_ORACLE_LOCK hanya
# untuk uji, mis. crates/karat-difftest/tests/fsrestore_lock.rs).
#
# - Pemakai biasa (difftest yang menyentuh oracle, Playwright TARGET=oracle, record-*.sh, `karat-difftest parallel`)
#   memanggil `oracle_lock_shared`: kunci BERSAMA (`flock -s`) dipegang fd shell itu sampai shell keluar atau
#   `oracle_lock_release`. Banyak pemegang bersama boleh jalan serentak.
# - Jendela pemulihan (gerbang G<n>: rebuild, migrate, restore_oracle, ci.sh full) memegang kunci EKSKLUSIF lewat
#   `oracle_window_begin` ... `oracle_window_end`. Kunci itu dipegang proses penahan terpisah (setsid), bukan shell
#   pemanggil, karena agen menjalankan setiap perintah di shell baru dan jendela harus bertahan 45-60 menit.
#   Keadaan jendela ada di `<kunci>.window` (pid penahan, token, label, waktu mulai).
# - Perintah di dalam jendela membawa token jendela di env `KARAT_ORACLE_WINDOW` (diekspor oracle_window_begin;
#   di shell berikutnya: `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`). `oracle_lock_shared` dengan token
#   yang cocok tidak mengambil kunci (tidak menunggu jendelanya sendiri). Pemakai Rust (`File::lock_shared`) memakai
#   aturan yang sama lewat `karat_difftest::fsrestore::inside_oracle_window`.
# - Penanda kotor (docs/m5/plan.md M5-D5 k): `oracle_window_begin` menulis `<kunci>.dirty` (label, token, waktu) sebelum
#   tulisan pertama ke oracle; penanda hanya dihapus `oracle_dirty_clear` di langkah akhir jendela (M5-D5 a: pemulihan,
#   verify-v<n>.sql, counter, sha256 berkas, `karat-difftest reset-db --verify-only` lulus), bukan oleh
#   `oracle_window_end`. Selama penanda ada, `oracle_lock_shared` (dan `karat_difftest::guard::acquire_shared`) gagal
#   walau penahan jendela sudah mati: oracle mungkin setengah dipulihkan. Agen yang melanjutkan memulai dari langkah
#   pemulihan di jendela baru.
# - Pagar oracle hidup (M5-D18 h butir 1, M5-D5 l): `restore_oracle`, `reset_oracle_files`, dan `flush_oracle_cache`
#   gagal (`return 1`, pesan `TIDAK-DIJALANKAN`) di luar jendela sendiri (`require_oracle_window`).
#
# Env: ORACLE_LOCK_WAIT (detik tunggu kunci bersama, bawaan 600; 0 = gagal cepat), ORACLE_WINDOW_WAIT (detik tunggu
# kunci eksklusif, bawaan 600 = M4-D21 "tunggu paling lama 10 menit lalu gagal"), ORACLE_WINDOW_MAX (umur maksimum
# penahan jendela, bawaan 14400 detik; penjaga bila agen gerbang mati tanpa oracle_window_end).
ORACLE_LOCK="${KARAT_ORACLE_LOCK:-/tmp/karat-oracle.lock}"
_ORACLE_SHARED_FD=

# _oracle_state KEY: nilai KEY di file keadaan jendela (kosong bila tidak ada).
_oracle_state() {
  sed -n "s/^$1=//p" "$ORACLE_LOCK.window" 2>/dev/null | head -n 1
}

# _oracle_window_alive: benar bila penahan jendela tercatat dan prosesnya masih hidup.
_oracle_window_alive() {
  local pid
  pid="$(_oracle_state pid)"
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}

# _oracle_window_desc: ringkasan jendela aktif untuk pesan (label, pid, mulai).
_oracle_window_desc() {
  if _oracle_window_alive; then
    echo "jendela '$(_oracle_state label)' pid $(_oracle_state pid) sejak $(_oracle_state since)"
  else
    echo "kunci $ORACLE_LOCK dipegang proses lain"
  fi
}

# oracle_window_token: token jendela aktif (kosong bila tidak ada), untuk `export KARAT_ORACLE_WINDOW=...`.
oracle_window_token() {
  _oracle_window_alive && _oracle_state token
}

# inside_oracle_window: benar bila shell ini membawa token jendela yang sedang aktif.
inside_oracle_window() {
  local token
  [ -n "${KARAT_ORACLE_WINDOW:-}" ] || return 1
  token="$(oracle_window_token)"
  [ -n "$token" ] && [ "$token" = "$KARAT_ORACLE_WINDOW" ]
}

# oracle_is_dirty: benar bila penanda kotor `<kunci>.dirty` ada (M5-D5 k).
oracle_is_dirty() {
  [ -e "$ORACLE_LOCK.dirty" ]
}

# oracle_dirty_desc: ringkasan penanda kotor (label, token, waktu) untuk pesan.
oracle_dirty_desc() {
  local label since
  label="$(sed -n 's/^label=//p' "$ORACLE_LOCK.dirty" 2>/dev/null | head -n 1)"
  since="$(sed -n 's/^since=//p' "$ORACLE_LOCK.dirty" 2>/dev/null | head -n 1)"
  echo "penanda kotor $ORACLE_LOCK.dirty dari jendela '${label:-?}' sejak ${since:-?}"
}

# oracle_dirty_clear: hapus penanda kotor. Hanya di dalam jendela sendiri dan hanya sesudah langkah akhir M5-D5 (a)
# lulus (pemulihan, verify-v<n>.sql = 0, counter = snapshot, sha256 berkas, `reset-db --verify-only`).
oracle_dirty_clear() {
  if ! inside_oracle_window; then
    echo "TIDAK-DIJALANKAN: oracle_dirty_clear di luar jendela oracle (M5-D5 k)" >&2
    return 1
  fi
  if oracle_is_dirty; then
    echo "$(oracle_dirty_desc) dihapus (langkah akhir jendela lulus)" >&2
    rm -f "$ORACLE_LOCK.dirty"
  fi
}

# require_oracle_window WHAT: pagar oracle hidup (M5-D18 h butir 1, M5-D5 l). Gagal di luar jendela sendiri.
require_oracle_window() {
  inside_oracle_window && return 0
  echo "TIDAK-DIJALANKAN: $1 di luar jendela oracle (M5-D18 h; oracle_window_begin dulu, hanya agen gerbang)" >&2
  return 1
}

# oracle_lock_shared: ambil kunci bersama oracle untuk sisa umur shell ini. Bila jendela aktif: tunggu paling lama
# ORACLE_LOCK_WAIT detik, atau gagal cepat dengan pesan "jendela oracle aktif" bila ORACLE_LOCK_WAIT=0. Di dalam
# jendela sendiri (token KARAT_ORACLE_WINDOW cocok) tidak mengambil kunci. Idempoten per shell.
oracle_lock_shared() {
  local wait="${ORACLE_LOCK_WAIT:-600}"
  case "$wait" in '' | *[!0-9]*) echo "ORACLE_LOCK_WAIT bukan angka: '$wait'" >&2; return 2 ;; esac
  if inside_oracle_window; then
    echo "di dalam $(_oracle_window_desc): kunci bersama oracle tidak diambil" >&2
    return 0
  fi
  [ -z "$_ORACLE_SHARED_FD" ] || return 0
  exec {_ORACLE_SHARED_FD}>>"$ORACLE_LOCK" || { _ORACLE_SHARED_FD=; return 1; }
  flock -s -n "$_ORACLE_SHARED_FD" && { _oracle_shared_clean; return; }
  if [ "$wait" = 0 ]; then
    echo "jendela oracle aktif ($(_oracle_window_desc)); gagal cepat (ORACLE_LOCK_WAIT=0)" >&2
    oracle_lock_release
    return 1
  fi
  echo "jendela oracle aktif ($(_oracle_window_desc)); menunggu kunci bersama paling lama $wait detik" >&2
  flock -s -w "$wait" "$_ORACLE_SHARED_FD" && { _oracle_shared_clean; return; }
  echo "jendela oracle aktif: kunci bersama $ORACLE_LOCK tidak didapat dalam $wait detik" >&2
  oracle_lock_release
  return 1
}

# _oracle_shared_clean: dipanggil sesudah kunci bersama didapat. Penanda kotor ditulis dan dihapus pemegang kunci
# eksklusif, jadi sesudah kunci bersama didapat keadaannya tetap: penanda ada = jendela terakhir tidak menyelesaikan
# langkah akhirnya (penahan mati atau pemulihan gagal), oracle mungkin setengah dipulihkan (M5-D5 k).
_oracle_shared_clean() {
  oracle_is_dirty || return 0
  echo "oracle kotor: $(oracle_dirty_desc); kunci bersama ditolak sampai langkah pemulihan jendela selesai" \
    "(M5-D5 k; ORCH/agen gerbang: oracle_window_begin, pemulihan, oracle_dirty_clear)" >&2
  oracle_lock_release
  return 1
}

# oracle_lock_release: lepas kunci bersama shell ini (tidak menyentuh jendela).
oracle_lock_release() {
  [ -n "$_ORACLE_SHARED_FD" ] || return 0
  flock -u "$_ORACLE_SHARED_FD" 2>/dev/null || true
  exec {_ORACLE_SHARED_FD}>&-
  _ORACLE_SHARED_FD=
}

# oracle_window_begin [LABEL]: buka jendela eksklusif oracle (M4-D4 a, M4-D21 a). Proses penahan menunggu semua
# kunci bersama lepas paling lama ORACLE_WINDOW_WAIT detik lalu gagal. Berhasil: token diekspor ke
# KARAT_ORACLE_WINDOW di shell ini dan dicetak ke stdout (baris `export KARAT_ORACLE_WINDOW=...`) untuk shell
# berikutnya. Bila shell ini sudah di dalam jendela aktif: tidak melakukan apa-apa.
oracle_window_begin() {
  local label="${1:-jendela}" wait="${ORACLE_WINDOW_WAIT:-600}" max="${ORACLE_WINDOW_MAX:-14400}" token i
  case "$wait$max" in *[!0-9]*) echo "ORACLE_WINDOW_WAIT/ORACLE_WINDOW_MAX bukan angka" >&2; return 2 ;; esac
  case "$label" in *[!A-Za-z0-9_.:-]*) echo "label jendela hanya [A-Za-z0-9_.:-]: '$label'" >&2; return 2 ;; esac
  if inside_oracle_window; then
    echo "sudah di dalam $(_oracle_window_desc)" >&2
    return 0
  fi
  if _oracle_window_alive; then
    echo "jendela oracle lain masih aktif ($(_oracle_window_desc)); menunggu paling lama $wait detik" >&2
  fi
  oracle_lock_release
  token="w$(date -u +%Y%m%dT%H%M%S)-$$-$RANDOM$RANDOM"
  rm -f "$ORACLE_LOCK.req.$token"
  # Penahan: flock -x pada fd sendiri, tulis keadaan, lalu tunggu file `.hold` dihapus oracle_window_end (atau umur
  # maksimum habis). stdin/stdout/stderr dilepas supaya penahan bertahan setelah shell agen keluar.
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
      echo "jendela oracle '$label' dibuka: pid $(_oracle_state pid), kunci eksklusif $ORACLE_LOCK" >&2
      # M5-D5 k: penanda kotor sebelum tulisan pertama. Penanda jendela sebelumnya yang tidak selesai dicatat ulang
      # (`prev=`): langkah pertama jendela ini wajib pemulihan.
      local prev=
      if oracle_is_dirty; then
        prev="$(sed -n 's/^label=//p' "$ORACLE_LOCK.dirty" | head -n 1)"
        echo "PERINGATAN: $(oracle_dirty_desc) masih ada; mulai dari langkah pemulihan (M5-D5 k)" >&2
      fi
      printf "label=%s\ntoken=%s\nsince=%s\nprev=%s\n" "$label" "$token" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$prev" \
        >"$ORACLE_LOCK.dirty.tmp" && mv "$ORACLE_LOCK.dirty.tmp" "$ORACLE_LOCK.dirty"
      echo "export KARAT_ORACLE_WINDOW=$token"
      return 0
    fi
    if [ -e "$ORACLE_LOCK.req.$token.fail" ]; then
      rm -f "$ORACLE_LOCK.req.$token.fail"
      echo "gagal membuka jendela oracle: kunci $ORACLE_LOCK masih dipegang setelah $wait detik" >&2
      return 1
    fi
    sleep 0.2
  done
  echo "gagal membuka jendela oracle: penahan tidak melapor dalam $((wait + 10)) detik" >&2
  return 1
}

# oracle_window_end: tutup jendela yang tokennya dibawa shell ini (KARAT_ORACLE_WINDOW). Langkah akhir M4-D4 (a)
# (restore_oracle, pemulihan berkas, verify, counter, sha256 berkas) wajib sudah lulus sebelum ini dipanggil, diakhiri
# oracle_dirty_clear (M5-D5 k); penanda kotor yang tersisa tidak dihapus di sini.
oracle_window_end() {
  local token pid i
  token="$(oracle_window_token)"
  if [ -z "$token" ]; then
    echo "tidak ada jendela oracle aktif" >&2
    unset KARAT_ORACLE_WINDOW
    return 0
  fi
  if [ "${KARAT_ORACLE_WINDOW:-}" != "$token" ]; then
    echo "menolak menutup $(_oracle_window_desc): token KARAT_ORACLE_WINDOW tidak cocok" >&2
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
  echo "jendela oracle ditutup (pid $pid)" >&2
  if oracle_is_dirty; then
    echo "PERINGATAN: jendela ditutup dengan $(oracle_dirty_desc): kunci bersama oracle ditolak sampai jendela" \
      "berikutnya menyelesaikan pemulihan dan oracle_dirty_clear (M5-D5 k)" >&2
  fi
}

# --- Redis milik Karat (docs/m2/decisions.md M2-D1, M2-D2) ---------------------------------------------------
# Satu container `karat-redis` (scripts/redis/compose.yaml, 127.0.0.1:6320) dipakai bersama semua instans Karat di
# server ini; isolasi lewat prefix `<db_name>|` (utils/redis_wrapper.py:RedisWrapper.make_key). Karena itu Redis
# ini tidak pernah di-FLUSHALL/FLUSHDB: yang dikosongkan hanya kunci `<db>|*` milik DB yang dipulihkan. Redis lain
# di server ini (6379, 6380, 11000, 13000, Redis oracle) tidak pernah disentuh harness.
KARAT_REDIS_URL=redis://127.0.0.1:6320
karat_redis_compose=(docker compose -f scripts/redis/compose.yaml)

# redis-cli di dalam container karat-redis: tidak mungkin salah alamat ke Redis lain.
_karat_redis_cli() {
  "${karat_redis_compose[@]}" exec -T cache redis-cli "$@"
}

# Benar bila Redis Karat menjawab PING.
karat_redis_ping() {
  [ "$(_karat_redis_cli PING 2>/dev/null)" = PONG ]
}

# ensure_karat_redis: nyalakan container karat-redis bila belum menjawab (idempoten, sama dengan
# `make redis-up`), lalu wajib PING. Fail-open Karat (Redis mati = cache miss) menyembunyikan Redis yang mati,
# jadi harness mensyaratkannya (docs/m2/infra.md jebakan 8).
ensure_karat_redis() {
  if ! karat_redis_ping; then
    echo "nyalakan Redis Karat ($KARAT_REDIS_URL)"
    "${karat_redis_compose[@]}" up -d --wait >/dev/null
  fi
  karat_redis_ping || { echo "Redis Karat $KARAT_REDIS_URL tidak menjawab PING" >&2; return 1; }
}

# _check_karat_redis_url URL: Karat hanya boleh memakai Redis miliknya (M2-D1). Default config upstream
# (`redis://127.0.0.1:13311`) dan Redis layanan lain ditolak.
_check_karat_redis_url() {
  case "$1" in
    "$KARAT_REDIS_URL" | "$KARAT_REDIS_URL/" | "$KARAT_REDIS_URL/0") ;;
    *) echo "menolak Redis selain $KARAT_REDIS_URL: '$1'" >&2; return 1 ;;
  esac
}

# sites_redis_cache SITES_DIR: nilai `redis_cache` di SITES_DIR/common_site_config.json (kosong bila tidak ada).
sites_redis_cache() {
  python3 -I -c 'import json, sys
try:
    print(json.load(open(sys.argv[1])).get("redis_cache") or "")
except FileNotFoundError:
    print("")' "$1/common_site_config.json"
}

# check_sites_redis SITES_DIR: `redis_cache` config Karat wajib Redis Karat. Config lama tanpa `redis_cache`
# (sebelum M2) hanya diperingatkan: Karat lalu memakai default upstream 13311 yang tidak ada (fail-open).
check_sites_redis() {
  local url
  url="$(sites_redis_cache "$1")"
  if [ -z "$url" ]; then
    echo "PERINGATAN: $1/common_site_config.json tanpa redis_cache; jalankan ulang scripts/karat-env.sh" >&2
    return 0
  fi
  _check_karat_redis_url "$url"
}

# Lua: SCAN MATCH + UNLINK di sisi server, jumlah kunci yang dihapus. SCAN boleh di skrip sejak Redis 5
# (replikasi efek), dan tidak memblokir server seperti KEYS.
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

# flush_karat_redis DB [SITES_DIR]: "Redis masing-masing dikosongkan" (SPEC Cara kerja difftest; M2-D2) untuk
# Redis Karat: hapus `<DB>|*` saja. Wajib setiap kali DB Karat dipulihkan dari snapshot, karena cache sesi
# mengalahkan DB (sessions.py:get_session_data): tanpa ini cookie lama tetap sah di Karat tetapi tidak di oracle.
# Nama DB hanya [A-Za-z0-9_], jadi pola tidak memuat karakter glob. Bila SITES_DIR diberikan, `redis_cache`-nya
# wajib Redis Karat.
flush_karat_redis() {
  local db="$1" sites="${2:-}" n
  # `|| return`: tetap berhenti walau dipanggil di konteks tanpa `set -e` (mis. `if`/`||`).
  _check_db_name "$db" || return 1
  [ -z "$sites" ] || check_sites_redis "$sites" || return 1
  ensure_karat_redis || return 1
  n="$(_karat_redis_cli EVAL "$_KARAT_REDIS_FLUSH_LUA" 0 "$db|*")"
  case "$n" in
    '' | *[!0-9]*) echo "gagal mengosongkan $db|* di Redis Karat: $n" >&2; return 1 ;;
  esac
  echo "Redis Karat: $n kunci $db|* dihapus"
}

# flush_oracle_cache: FLUSHALL redis-cache oracle (sesi, user_settings, cache dokumen/meta Frappe, dan ClientCache
# worker lewat CLIENT TRACKING). Memutus semua sesi oracle: hanya di jendela pemulihan (restore_oracle, atau runner
# difftest untuk `isolation: reset` bila DIFFTEST_RESET=all).
flush_oracle_cache() {
  require_oracle_window "FLUSHALL redis-cache oracle (flush_oracle_cache)" || return 1
  "${compose[@]}" exec -T redis-cache redis-cli FLUSHALL >/dev/null
}

# kill_idle_trx DB: putus koneksi ke DB yang tidur (`Sleep`) dengan transaksi InnoDB terbuka. Koneksi bocor seperti
# itu (request oracle yang gagal tanpa rollback, docs/m4/handoff-s01.md catatan 1) menahan MDL tabel, sehingga
# `DROP DATABASE` menunggu sampai lock_wait_timeout. Dipanggil restore_oracle (hanya di jendela pemulihan, saat tidak
# ada request lain ke oracle).
kill_idle_trx() {
  local db="$1" ids id
  _check_db_name "$db" || return 1
  ids="$(_mariadb_root -N -B -e "SELECT p.ID FROM information_schema.PROCESSLIST p
    JOIN information_schema.INNODB_TRX t ON t.trx_mysql_thread_id = p.ID
    WHERE p.DB = '$db' AND p.COMMAND = 'Sleep'")" || return 1
  for id in $ids; do
    case "$id" in '' | *[!0-9]*) continue ;; esac
    echo "putus koneksi $id: tidur dengan transaksi terbuka di DB $db" >&2
    _mariadb_root -e "KILL $id" || true
  done
}

# SPEC "Cara kerja difftest" langkah 2: snapshot ke DB oracle, lalu redis-cache oracle dikosongkan
# (sesi, user_settings, dan cache meta Frappe hidup di sana). Sejak M4 (H3) berkas site oracle ikut dipulihkan dari
# fixtures/files.tar (reset_oracle_files). Hanya di jendela pemulihan (M4-D4 a); sejak M5 (M5-D18 h butir 1) di luar
# jendela `return 1` tanpa menyentuh oracle (sebelumnya hanya peringatan).
# O1 (docs/m5/ci.md 7.2, M5 S2): DB dipulihkan cepat dari DB pristine (`karat-difftest reset-db`: DML untuk isi beda,
# rebuild untuk skema beda, verifikasi checksum + sidik skema); bila gagal (tabel di luar pristine, objek non-tabel,
# biner tidak tersedia, verifikasi gagal) jatuh ke impor penuh lama dengan baris `restore:cadangan <alasan>`.
restore_oracle() {
  local db
  require_oracle_window restore_oracle || return 1
  db="$(oracle_db_name)"
  _check_db_name "$db" || return 1
  kill_idle_trx "$db"
  if ! restore_db_fast "$db"; then
    echo "pulihkan fixtures/snapshot.sql.gz -> DB oracle $db (impor penuh)"
    # lock_wait_timeout server oracle 86400 detik: DROP yang tertahan MDL gagal dalam ORACLE_DROP_WAIT detik, bukan
    # menggantung sehari.
    _mariadb_root -e "SET SESSION lock_wait_timeout = ${ORACLE_DROP_WAIT:-300};
      DROP DATABASE IF EXISTS \`$db\`;
      CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
    gunzip -c fixtures/snapshot.sql.gz | _mariadb_root "$db"
  fi
  reset_oracle_files
  flush_oracle_cache
}

# --- Pemulihan cepat O1 (docs/m5/ci.md 7.2, M5 S2) ---------------------------------------------------------------
# _difftest_bin: biner karat-difftest untuk reset-db. KARAT_DIFFTEST_BIN (mis. salinan di scratch tahap) atau
# target/debug/karat-difftest yang dibangun di sini; gagal build = tanpa jalur cepat (pemanggil jatuh ke impor penuh).
_difftest_bin() {
  if [ -n "${KARAT_DIFFTEST_BIN:-}" ]; then
    [ -x "$KARAT_DIFFTEST_BIN" ] || { echo "KARAT_DIFFTEST_BIN tidak bisa dijalankan: $KARAT_DIFFTEST_BIN" >&2; return 1; }
    echo "$KARAT_DIFFTEST_BIN"
    return 0
  fi
  cargo build -q -p karat-difftest >&2 || { echo "build karat-difftest gagal" >&2; return 1; }
  echo target/debug/karat-difftest
}

# restore_fallback_note DB ALASAN: baris `restore:cadangan` (stderr, dan KARAT_RESTORE_LOG bila diset: berkas TSV
# `restore:cadangan<TAB>DB<TAB>alasan` yang disalin scripts/ci.sh ke target/ci/history.tsv).
restore_fallback_note() {
  echo "restore:cadangan $1: $2" >&2
  [ -z "${KARAT_RESTORE_LOG:-}" ] || printf 'restore:cadangan\t%s\t%s\n' "$1" "$2" >>"$KARAT_RESTORE_LOG"
}

# restore_db_fast DB: `karat-difftest reset-db --target DB` dari DB pristine ($PRISTINE_DB, disiapkan dan dicek
# manifest-nya oleh ensure_pristine_db). Gagal = alasan dicatat (restore_fallback_note), pemanggil memakai impor penuh.
# KARAT_RESTORE_FULL=1 memaksa impor penuh (uji, atau bila jalur cepat dicurigai).
restore_db_fast() {
  local db="$1" bin out
  _check_db_name "$db" || return 1
  if [ "${KARAT_RESTORE_FULL:-0}" = 1 ]; then
    restore_fallback_note "$db" "KARAT_RESTORE_FULL=1"
    return 1
  fi
  if ! out="$(ensure_pristine_db "$PRISTINE_DB" 2>&1)"; then
    printf '%s\n' "$out" >&2
    restore_fallback_note "$db" "DB pristine $PRISTINE_DB tidak siap"
    return 1
  fi
  printf '%s\n' "$out"
  bin="$(_difftest_bin)" || { restore_fallback_note "$db" "biner karat-difftest tidak tersedia"; return 1; }
  if out="$("$bin" reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --target "$db" --pristine "$PRISTINE_DB" 2>&1)"; then
    printf '%s\n' "$out"
    return 0
  fi
  printf '%s\n' "$out" >&2
  restore_fallback_note "$db" "$(printf '%s' "$out" | grep -m1 -E 'GAGAL|TIDAK-DIJALANKAN|karat-difftest:' | cut -c1-300)"
  return 1
}

# --- Berkas site (H3, docs/m4/plan.md tahap S2, M4-D4 a/d) -----------------------------------------------------
# fixtures/files.tar (dibuat `FORCE=1 scripts/snapshot.sh`, tar deterministik berisi public/files dan private/files
# site oracle, tanpa .temp-*) berpasangan dengan fixtures/snapshot.sql.gz: `tabFile` snapshot merujuk berkasnya.
# Setiap pemulihan DB ikut mengosongkan kedua direktori lalu mengekstrak tar itu (tanpa tar: hanya mengosongkan),
# supaya berkas sisa tidak memberi akhiran hash di `file/utils.py:generate_file_name`. Daftar sha256 berkas snapshot:
# FILES_SHA (format sha256sum, path relatif direktori site, `.temp-*` diabaikan). Padanan Rust:
# karat_difftest::fsrestore::{reset_files, manifest}.
FILES_TAR="${KARAT_FILES_TAR:-fixtures/files.tar}"
FILES_SHA="${KARAT_FILES_SHA:-fixtures/files-v4.sha256}"
ORACLE_SITE_DIR=/home/frappe/frappe-bench/sites/oracle.localhost

# Skrip satu site (`sh -c SKRIP sh <dir site> <0|1 ada tar>`), sama dengan fsrestore::RESET_SCRIPT.
_FILES_RESET_SH='set -eu
cd "$1"
[ -f site_config.json ] || { echo "bukan direktori site (tanpa site_config.json): $1" >&2; exit 3; }
for d in public/files private/files; do
  mkdir -p "$d"
  find "$d" -mindepth 1 -delete
done
if [ "$2" = 1 ]; then
  tar -xf - --no-same-owner
fi
find public/files private/files -type f | wc -l'

# Skrip manifest (`sh -c SKRIP sh <dir site>`), sama dengan fsrestore::MANIFEST_SCRIPT.
_FILES_MANIFEST_SH='set -eu
cd "$1"
[ -f site_config.json ] || { echo "bukan direktori site (tanpa site_config.json): $1" >&2; exit 3; }
find public/files private/files -type f ! -name ".temp-*" -print0 2>/dev/null | LC_ALL=C sort -z \
  | xargs -0 -r sha256sum'

# check_files_tar TAR: setiap anggota berkas biasa/direktori di bawah public/files atau private/files, tanpa `..`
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
        print("anggota tar tidak sah: " + line, file=sys.stderr)
        bad += 1
sys.exit(1 if bad else 0)'
}

# _files_tar_arg: "1" bila FILES_TAR ada (dan sah), "0" bila tidak ada.
_files_tar_arg() {
  if [ -f "$FILES_TAR" ]; then
    check_files_tar "$FILES_TAR" || return 1
    echo 1
  else
    echo 0
  fi
}

# reset_oracle_files: kosongkan dan pulihkan berkas site oracle di container backend (user frappe). Hanya di
# jendela pemulihan; dipanggil restore_oracle.
reset_oracle_files() {
  local has n
  require_oracle_window "reset berkas oracle (reset_oracle_files)" || return 1
  has="$(_files_tar_arg)" || return 1
  if [ "$has" = 1 ]; then
    n="$("${compose[@]}" exec -T -u frappe backend sh -c "$_FILES_RESET_SH" sh "$ORACLE_SITE_DIR" 1 <"$FILES_TAR")"
  else
    n="$("${compose[@]}" exec -T -u frappe backend sh -c "$_FILES_RESET_SH" sh "$ORACLE_SITE_DIR" 0 </dev/null)"
  fi || return 1
  echo "berkas oracle dipulihkan: $n berkas ($([ "$has" = 1 ] && echo "$FILES_TAR" || echo "tanpa $FILES_TAR"))"
}

# reset_karat_files SITES_DIR [SITE]: sama untuk direktori site Karat lokal (bawaan site karat.localhost).
reset_karat_files() {
  local dir="$1/${2:-karat.localhost}" has n
  has="$(_files_tar_arg)" || return 1
  if [ "$has" = 1 ]; then
    n="$(sh -c "$_FILES_RESET_SH" sh "$dir" 1 <"$FILES_TAR")"
  else
    n="$(sh -c "$_FILES_RESET_SH" sh "$dir" 0 </dev/null)"
  fi || return 1
  echo "berkas $dir dipulihkan: $n berkas ($([ "$has" = 1 ] && echo "$FILES_TAR" || echo "tanpa $FILES_TAR"))"
}

# files_manifest oracle|DIR_SITE: daftar sha256sum berkas site (stdout).
files_manifest() {
  if [ "$1" = oracle ]; then
    "${compose[@]}" exec -T backend sh -c "$_FILES_MANIFEST_SH" sh "$ORACLE_SITE_DIR"
  else
    sh -c "$_FILES_MANIFEST_SH" sh "$1"
  fi
}

# verify_files oracle|DIR_SITE: berkas site sama dengan FILES_SHA (langkah akhir jendela M4-D4 a). Tanpa FILES_SHA:
# site wajib tanpa berkas.
verify_files() {
  local want=/dev/null
  [ -f "$FILES_SHA" ] && want="$FILES_SHA"
  if diff -u "$want" <(files_manifest "$1"); then
    echo "berkas $1 cocok dengan $want"
  else
    echo "GAGAL: berkas $1 berbeda dari $want" >&2
    return 1
  fi
}

# --- DB pristine untuk `isolation: reset` (docs/m3/plan.md S4 H8, docs/m3/suite.md 2.3 opsi C) -----------------
# Snapshot murni di server MariaDB oracle (127.0.0.1:3320), sumber `DELETE` + `INSERT … SELECT` lintas database
# untuk DB oracle dan DB Karat sebelum skenario `isolation: reset`. Komentar DB `snapshot:<sha256 snapshot.sql.gz>`
# menandai isinya; DB dibangun ulang (±45 detik) hanya bila sha berubah. Nama wajib memuat `pristine`, karena DB
# dengan nama itu dihapus lalu dibuat ulang.
PRISTINE_DB="${DIFFTEST_PRISTINE_DB:-karat_pristine}"

# snapshot_sha: sha256 fixtures/snapshot.sql.gz (penanda isi DB pristine).
snapshot_sha() {
  sha256sum fixtures/snapshot.sql.gz | cut -d' ' -f1
}

# pristine_manifest_file: manifest checksum + sidik skema DB pristine untuk snapshot saat ini
# (`fixtures/pristine-v<n>.sums` terbaru, docs/m5/ci.md 6.1 butir 2; KARAT_PRISTINE_SUMS menimpanya). Kosong bila
# tidak ada atau header-nya untuk snapshot lain (manifest basi: dibangkitkan ulang di jendela fixture, mis. G1 v5).
pristine_manifest_file() {
  local f="${KARAT_PRISTINE_SUMS:-}"
  if [ -z "$f" ]; then
    f="$(ls fixtures/pristine-v*.sums 2>/dev/null | sort -V | tail -n 1)"
  fi
  [ -n "$f" ] && [ -f "$f" ] || return 0
  if [ "$(head -n 1 "$f")" = "# pristine snapshot:$(snapshot_sha)" ]; then
    echo "$f"
  else
    echo "PERINGATAN: $f untuk snapshot lain; manifest pristine tidak dicek (bangkitkan ulang: reset-db --write-manifest)" >&2
  fi
}

# _pristine_matches_manifest DB MANIFEST: DB pristine cocok dengan manifest (karat-difftest reset-db --manifest).
_pristine_matches_manifest() {
  local bin
  bin="$(_difftest_bin)" || return 2
  "$bin" reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --pristine "$1" --manifest "$2"
}

# _build_pristine_db DB WANT: impor snapshot ke DB pristine; komentar WANT baru ditulis setelah impor selesai (impor
# yang terputus tidak pernah dianggap pristine).
_build_pristine_db() {
  echo "bangun DB pristine $1 dari fixtures/snapshot.sql.gz ($2)"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$1\`;
    CREATE DATABASE \`$1\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci COMMENT 'impor';" || return 1
  gunzip -c fixtures/snapshot.sql.gz | _mariadb_root "$1" || return 1
  _mariadb_root -e "ALTER DATABASE \`$1\` COMMENT '$2';"
}

# ensure_pristine_db [DB]: pastikan DB pristine (bawaan $PRISTINE_DB) berisi snapshot saat ini. Sejak M5 (O1) DB
# pristine juga dicek terhadap manifest (pristine_manifest_file): tidak cocok = tercemar, dibangun ulang sekali; masih
# tidak cocok = gagal (manifest salah atau server berbeda). Sejak O1 lebih banyak pemanggil (restore_oracle,
# restore_karat_db, difftest.sh) yang bisa berjalan serentak di tahap paralel ci.sh (mis. `rust` ‖ `e2e-oracle` sesudah
# snapshot berganti), jadi pemeriksaan dan pembangunan ulang diserialkan dengan flock target/locks/pristine-<DB>.lock
# (tunggu PRISTINE_LOCK_WAIT detik, bawaan 900).
ensure_pristine_db() {
  local db="${1:-$PRISTINE_DB}" fd rc=0 wait="${PRISTINE_LOCK_WAIT:-900}"
  _check_db_name "$db" || return 1
  case "$db" in
    *pristine*) ;;
    *) echo "menolak DB pristine '$db': nama wajib memuat 'pristine'" >&2; return 1 ;;
  esac
  case "$wait" in '' | *[!0-9]*) echo "PRISTINE_LOCK_WAIT bukan angka: '$wait'" >&2; return 2 ;; esac
  mkdir -p target/locks || return 1
  exec {fd}>>"target/locks/pristine-$db.lock" || return 1
  if ! flock -w "$wait" "$fd"; then
    echo "kunci DB pristine $db (target/locks/pristine-$db.lock) tidak didapat dalam $wait detik" >&2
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
    echo "DB pristine $db sesuai snapshot ($want)"
  else
    _build_pristine_db "$db" "$want" || return 1
  fi
  manifest="$(pristine_manifest_file)"
  [ -n "$manifest" ] || return 0
  rc=0
  _pristine_matches_manifest "$db" "$manifest" >/dev/null || rc=$?
  case "$rc" in
    0) echo "DB pristine $db cocok dengan $manifest" ;;
    1)
      echo "DB pristine $db tidak cocok dengan $manifest (tercemar?): bangun ulang" >&2
      _build_pristine_db "$db" "$want" || return 1
      _pristine_matches_manifest "$db" "$manifest" || {
        echo "GAGAL: DB pristine $db tetap tidak cocok dengan $manifest sesudah dibangun ulang" >&2
        return 1
      }
      ;;
    *) echo "PERINGATAN: manifest pristine tidak bisa dicek (karat-difftest tidak tersedia)" >&2 ;;
  esac
}

# restore_karat_db DB SITES_DIR: pulihkan DB Karat ke snapshot. Sejak M5 (O1) DB yang sudah ada beserta config site-nya
# dipulihkan cepat (restore_db_fast dari DB pristine, lalu `<DB>|*` Redis Karat dan berkas site); selain itu (DB atau
# config belum ada, jalur cepat gagal) DB dihapus lalu scripts/karat-env.sh memulihkannya dari snapshot (tanpa FORCE:
# aset dan source app di var/ tidak disalin ulang; karat-env.sh juga mengosongkan `<DB>|*`). karat_dev ditolak kecuali
# ALLOW_KARAT_DEV=1, karena dipakai bersama saat mengembangkan.
restore_karat_db() {
  local db="$1" sites="$2" exists
  _check_db_name "$db" || return 1
  if [ "$db" = karat_dev ] && [ "${ALLOW_KARAT_DEV:-0}" != 1 ]; then
    echo "menolak memulihkan karat_dev (ALLOW_KARAT_DEV=1 untuk memaksa)" >&2
    return 1
  fi
  exists="$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$db'")" ||
    return 1
  if [ "$exists" = 1 ] && [ -f "$sites/${KARAT_SITE:-karat.localhost}/site_config.json" ]; then
    if restore_db_fast "$db"; then
      flush_karat_redis "$db" "$sites" || return 1
      reset_karat_files "$sites" "${KARAT_SITE:-karat.localhost}" || return 1
      return 0
    fi
  fi
  echo "pulihkan DB Karat $db lewat impor penuh (scripts/karat-env.sh)"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`;" || return 1
  KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
}

# KARAT_NO_BUILD=1 memakai target/debug/karat yang sudah ada (mis. saat crate lain sedang diedit).
build_karat() {
  if [ "${KARAT_NO_BUILD:-0}" = 1 ]; then
    [ -x target/debug/karat ] || { echo "target/debug/karat belum ada" >&2; return 1; }
    return 0
  fi
  cargo build -q -p karat-cli
}

# Benar bila ada proses yang menerima koneksi di 127.0.0.1:PORT.
port_in_use() {
  (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

# start_karat BIND SITES LOG: `karat serve` di background (D-10: BIND boleh daftar dipisah koma).
# Karat selalu di-restart setelah DB dipulihkan: cache L1 (meta, Single, template) per proses (M2-D2, G7);
# state di Redis Karat sudah dikosongkan per prefix DB oleh flush_karat_redis.
start_karat() {
  local bind="$1" sites="$2" log="$3"
  (
    # Kunci bersama oracle shell ini (oracle_lock_shared) tidak diwarisi proses serve: serve yang tertinggal tidak
    # boleh menahan jendela oracle (M4-D21 a).
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_BIND="$bind" KARAT_SITES="$sites" \
      KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" KARAT_APPS="${KARAT_APPS:-var/apps}" \
      target/debug/karat serve
  ) >"$log" 2>&1 &
  KARAT_PID=$!
  echo "karat serve pid $KARAT_PID bind $bind sites $sites (log $log)"
}

# wait_ping URL HOST: tunggu `/api/method/ping` menjawab pong (maks ~30 detik).
wait_ping() {
  local url="$1" host="$2" i
  for i in $(seq 1 60); do
    if [ -n "$KARAT_PID" ] && ! kill -0 "$KARAT_PID" 2>/dev/null; then
      echo "karat serve berhenti saat start" >&2
      return 1
    fi
    if curl -fsS -m 2 -H "Host: $host" "$url/api/method/ping" 2>/dev/null | grep -q pong; then
      return 0
    fi
    sleep 0.5
  done
  echo "karat serve tidak menjawab ping di $url (Host: $host)" >&2
  return 1
}

stop_karat() {
  [ -n "$KARAT_PID" ] || return 0
  kill -TERM "$KARAT_PID" 2>/dev/null || true
  wait "$KARAT_PID" 2>/dev/null || true
  KARAT_PID=
}
