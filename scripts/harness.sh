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
  "${compose[@]}" exec -T redis-cache redis-cli FLUSHALL >/dev/null
}

# restore_karat_db DB SITES_DIR: hapus DB lalu biarkan scripts/karat-env.sh memulihkannya dari
# snapshot (tanpa FORCE: aset dan source app di var/ tidak disalin ulang). karat_dev ditolak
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
# Karat selalu di-restart setelah DB dipulihkan karena sesi dan cache-nya in-process (D-1, G7).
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
