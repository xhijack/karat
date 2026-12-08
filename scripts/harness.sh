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
  "${compose[@]}" exec -T redis-cache redis-cli FLUSHALL >/dev/null
}

# SPEC "Cara kerja difftest" langkah 2: snapshot ke DB oracle, lalu redis-cache oracle dikosongkan
# (sesi, user_settings, dan cache meta Frappe hidup di sana).
restore_oracle() {
  local db
  db="$(oracle_db_name)"
  _check_db_name "$db"
  echo "pulihkan fixtures/snapshot.sql.gz -> DB oracle $db"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`;
    CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
  gunzip -c fixtures/snapshot.sql.gz | _mariadb_root "$db"
  flush_oracle_cache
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

# ensure_pristine_db [DB]: pastikan DB pristine (bawaan $PRISTINE_DB) berisi snapshot saat ini.
ensure_pristine_db() {
  local db="${1:-$PRISTINE_DB}" want have
  _check_db_name "$db" || return 1
  case "$db" in
    *pristine*) ;;
    *) echo "menolak DB pristine '$db': nama wajib memuat 'pristine'" >&2; return 1 ;;
  esac
  want="snapshot:$(snapshot_sha)"
  have="$(_mariadb_root -N -B -e "SELECT SCHEMA_COMMENT FROM information_schema.SCHEMATA
    WHERE SCHEMA_NAME = '$db'")" || return 1
  if [ "$have" = "$want" ]; then
    echo "DB pristine $db sesuai snapshot ($want)"
    return 0
  fi
  echo "bangun DB pristine $db dari fixtures/snapshot.sql.gz ($want)"
  # Komentar baru ditulis setelah impor selesai: impor yang terputus tidak pernah dianggap pristine.
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`;
    CREATE DATABASE \`$db\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci COMMENT 'impor';" || return 1
  gunzip -c fixtures/snapshot.sql.gz | _mariadb_root "$db" || return 1
  _mariadb_root -e "ALTER DATABASE \`$db\` COMMENT '$want';"
}

# restore_karat_db DB SITES_DIR: hapus DB lalu biarkan scripts/karat-env.sh memulihkannya dari
# snapshot (tanpa FORCE: aset dan source app di var/ tidak disalin ulang). karat-env.sh juga mengosongkan
# `<DB>|*` di Redis Karat setelah DB dipulihkan (flush_karat_redis). karat_dev ditolak
# kecuali ALLOW_KARAT_DEV=1, karena dipakai bersama saat mengembangkan.
restore_karat_db() {
  local db="$1" sites="$2"
  _check_db_name "$db"
  if [ "$db" = karat_dev ] && [ "${ALLOW_KARAT_DEV:-0}" != 1 ]; then
    echo "menolak memulihkan karat_dev (ALLOW_KARAT_DEV=1 untuk memaksa)" >&2
    return 1
  fi
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`;"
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
  KARAT_BIND="$bind" KARAT_SITES="$sites" \
    KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" KARAT_APPS="${KARAT_APPS:-var/apps}" \
    target/debug/karat serve >"$log" 2>&1 &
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
