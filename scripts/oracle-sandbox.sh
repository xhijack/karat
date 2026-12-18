#!/usr/bin/env bash
# Oracle efemeral (OE): salinan oracle sekali pakai untuk jalur tulis berisiko (docs/m5/plan.md M5-D5 d, M5-D18,
# tahap S2; faktor dari scripts/roundtrip.sh). Image oracle terpatok (baca saja), DB pribadi di server MariaDB oracle
# (127.0.0.1:3320) dengan user DB bukan root, Redis sementara, direktori sites sendiri. Oracle hidup, volume sites-nya,
# Redis-nya, dan site_config.json-nya tidak pernah disentuh (encryption_key fixture dibaca dari config Karat tahap
# atau, seperti scripts/karat-env.sh, dibaca dari oracle tanpa menyalin berkasnya).
#
#   scripts/oracle-sandbox.sh serve | worker | socketio | exec <perintah...> | backup [opsi bench] |
#                             restore <berkas .sql[.gz]> [opsi bench] | heartbeat | down [--drop] | status | --self-test
#
# Mode:
#   serve      Redis `<nama>-redis` (127.0.0.1:SANDBOX_REDIS_PORT) dan backend `<nama>` (gunicorn
#              127.0.0.1:SANDBOX_HTTP_PORT atas pembungkus WSGI `frappe.app.application_with_statics()`, jadi /assets
#              dan /files dilayani seperti `bench serve`; `bench serve` sendiri mengikat 0.0.0.0, `frappe/app.py:serve`).
#              Site `oracle.localhost` (Host sama dengan oracle hidup). DB SANDBOX_DB dipakai ulang bila komentarnya
#              `snapshot:<sha256 fixtures/snapshot.sql.gz>` (agen pengganti, M5-D7 c), selain itu diimpor dari snapshot;
#              berkas site dari fixtures/files.tar. Memegang satu slot `oe` scripts/res-lock.sh sampai `down`.
#              Mencetak baris `export …` untuk runner (DIFFTEST_ORACLE_KIND=oe, M5-D18 h butir 2) dan Playwright
#              (`E2E_TARGET_KIND=oe`, `ORACLE_URL=http://oracle.localhost:<197NN>`; review G1 G1B-2, K-M5-20).
#   worker     `bench worker --queue short,default,long` di container `<nama>-worker` terhadap Redis OE yang sama
#              (sesudah `serve`).
#   socketio   `node apps/frappe/socketio.js` di container `<nama>-socketio` pada 127.0.0.1:SANDBOX_SOCKETIO_PORT
#              (port wajib sudah diberikan saat `serve`, ditulis ke `socketio_port`). Upstream mengikat semua antarmuka
#              (`realtime/index.js: server.listen(port)`), jadi node dimuat dengan pembungkus `-r` yang menambahkan host
#              127.0.0.1 ke `net.Server.listen` (berkas di direktori kerja OE, bukan perubahan upstream).
#   backup     `bench --site oracle.localhost backup` di container backend (hasil di
#              `<kerja>/sites/oracle.localhost/private/backups`); bukan di oracle hidup (M5-D5 f).
#   restore    `bench --site oracle.localhost --force restore <berkas>` (berkas di bawah `<kerja>/sites`), memakai
#              root MariaDB; `bench restore` membuat user `<db>`@'%' dan @'10.0.2.1' yang dihapus `down --drop`.
#   smoke      uji asap sesudah `serve` + `worker` + `socketio`: satu job `frappe.ping` di antrean short selesai
#              (registri `rq:finished:<bench_id>:short` bertambah) dan satu handshake engine.io polling socket.io
#              (`0{"sid"…`).
#   heartbeat  `touch` berkas kendali; wajib setiap <= 5 menit selama OE dipakai.
#   down       tulis `stop` ke berkas kendali (bukan `docker stop`/`rm`, M5-D8), tunggu container keluar, lepas slot.
#              `--drop`: juga DROP DATABASE, DROP USER '<db>'@'%' dan '<db>'@'10.0.2.1', hapus direktori kerja.
#   exec       jalankan perintah di container backend (cwd frappe-bench), mis. `exec bench --site oracle.localhost
#              console`.
#   status     keadaan, container, slot.
#   --self-test  uji skrip ini (regex DB, port, nama container ganda dengan docker tiruan, bind 127.0.0.1 lewat `ss`,
#              penjaga detak kedaluwarsa dan `down` dengan Redis sementara, tanpa image oracle dan tanpa slot OE).
#
# Penjaga detak (M5-D18): setiap container keluar sendiri bila isi `<kerja>/ctl/alive` bukan `run` atau mtime-nya lebih
# tua dari SANDBOX_HEARTBEAT_MAX detik (bawaan 900), lalu terhapus `--rm`. OE milik agen yang terputus mati <= 15 menit.
# Sebelum keluar backend membuka izin berkas buatannya (`chmod a+rwX`) supaya host bisa menghapus direktori kerja.
#
# Env (wajib kecuali disebut bawaan):
#   SANDBOX_STAGE        tahap, mis. s02, g2, g2-fix, g2-fix-c, r01, v31 (nama container
#                        karat-m5-<tahap>-oe-<pid>[-redis|-worker|-socketio])
#   SANDBOX_DB           ^karat_m5(s|g|r|v)[0-9]{2}_(oe|fx|a5[a-z]+)$ (CI: ^karat_citest_a5[a-z]+$); kelas v = verifikator
#                        gerbang (K-M5-37), tahap G<n>-fix[-<x>] memakai kelas g dua digit (mis. karat_m5g23_oe)
#   SANDBOX_HTTP_PORT    197NN (gerbang 1979N, reviewer 1977L; CI 8025)
#   SANDBOX_REDIS_PORT   198NN (CI 16398)
#   SANDBOX_SOCKETIO_PORT 199NN (mode socketio)
#   SANDBOX_WORK         direktori kerja (bawaan target/oe/<tahap>; selalu di bawah /home, bukan disk root)
#   SANDBOX_IMAGE        image oracle (bawaan oracle/image.sh)
#   SANDBOX_HEARTBEAT_MAX detik penjaga detak (bawaan 900; bilangan bulat 1-900, review G1 G1B-3)
#   SANDBOX_HEARTBEAT_POLL detik jeda cek detak di container (bawaan 5; bilangan bulat 1-60)
#   SANDBOX_KARAT_SITES  direktori sites Karat tahap untuk encryption_key (bawaan: var/sites-<SANDBOX_DB tanpa akhiran>)
#   SANDBOX_GUNICORN_WORKERS / SANDBOX_GUNICORN_THREADS (bawaan 2/4, sama dengan oracle hidup start.sh)
# Exit 0 berhasil, 1 gagal, 2 salah pakai atau prasyarat (port bentrok, container tahap masih hidup), 3 slot OE tidak
# didapat (scripts/res-lock.sh; lapor ORCH).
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
  echo "oracle-sandbox: GAGAL: $*" >&2
  exit 1
}

# heartbeat_env_ok MAX POLL: penjaga detak kebal env (review G1 G1B-3, K-M5-20; pola K-M5-4 ambang tidak bisa
# dilonggarkan lewat env). MAX bilangan bulat 1-900 (M5-D18: OE yatim mati <= 15 menit) dan POLL 1-60; nilai lebih
# kecil tetap boleh untuk uji. Nilai disisipkan ke string sh container hanya sesudah lolos pola angka ini.
heartbeat_env_ok() {
  [[ "$1" =~ ^[1-9][0-9]{0,2}$ ]] && [ "$1" -le 900 ] && [[ "$2" =~ ^[1-9][0-9]?$ ]] && [ "$2" -le 60 ]
}
heartbeat_env_ok "$HB_MAX" "$HB_POLL" ||
  die "SANDBOX_HEARTBEAT_MAX ('$HB_MAX') harus bilangan bulat 1-900 dan SANDBOX_HEARTBEAT_POLL ('$HB_POLL') 1-60 (M5-D18, review G1 G1B-3)"

# sandbox_check_db DB: regex nama DB OE (M5-D18). Kelas v = verifikator gerbang (K-M5-37, review G2 bagian 4.4: dulu
# hanya s|g|r sehingga verifikator meminjam nomor reviewer r24/r25 yang bisa bentrok).
sandbox_check_db() {
  [[ "$1" =~ ^karat_m5(s|g|r|v)[0-9]{2}_(oe|fx|a5[a-z]+)$ ]] || [[ "$1" =~ ^karat_citest_a5[a-z]+$ ]]
}

# sandbox_check_stage STAGE: s01..s99, s27 (S3b), g1..g5, g<n>-fix dan g<n>-fix-<huruf> (tahap G<n>-fix[-<x>], M5-D6;
# dulu G2-fix dan G2-fix-b meminjam g1/g2), r01..r99, v01..v99 (verifikator gerbang, K-M5-37), ci. Nama container
# karat-m5-<tahap>-oe-<pid> tetap unik per tahap karena pola sandbox_alive_names berjangkar di `-oe-`.
sandbox_check_stage() {
  [[ "$1" =~ ^(s[0-9]{2}|g[1-5]|g[1-5]-fix(-[a-z])?|r[0-9]{2}|v[0-9]{2}|ci)$ ]]
}

# sandbox_check_port KIND PORT: port dari tabel M5-D6 (http 197xx, redis 198xx, socketio 199xx; CI 8025/16398).
sandbox_check_port() {
  local kind="$1" port="$2"
  [[ "$port" =~ ^[0-9]+$ ]] || return 1
  case "$kind:$port" in
    http:197[0-9][0-9] | http:8025) return 0 ;;
    redis:198[0-9][0-9] | redis:16398) return 0 ;;
    socketio:199[0-9][0-9]) return 0 ;;
  esac
  return 1
}

# sandbox_bind_ok PORT: semua soket LISTEN di PORT terikat 127.0.0.1 (bukan 0.0.0.0, [::], atau *). Kosong = gagal.
sandbox_bind_ok() {
  local lines
  lines="$(ss -ltnH "sport = :$1" 2>/dev/null | awk '{print $4}')"
  [ -n "$lines" ] || return 1
  ! printf '%s\n' "$lines" | grep -qv "^127\.0\.0\.1:$1\$"
}

# sandbox_alive_names PREFIX: nama container hidup milik tahap (pola karat-m5-<tahap>-oe-<pid>[-akhiran]).
sandbox_alive_names() {
  docker ps --format '{{.Names}}' | grep -E "^$1-[0-9]+(-redis|-worker|-socketio)?\$" || true
}

# sandbox_heartbeat_loop [SYARAT]: badan sh penjaga detak di dalam container (berkas kendali di /oe-ctl/alive);
# SYARAT tambahan (mis. proses utama masih hidup) ikut menahan loop.
sandbox_heartbeat_loop() {
  local extra="${1:-}"
  printf '%s' "while [ \"\$(cat /oe-ctl/alive 2>/dev/null)\" = run ] && \
[ \$((\$(date +%s) - \$(stat -c %Y /oe-ctl/alive))) -le $HB_MAX ]${extra:+ && $extra}; do sleep $HB_POLL; done"
}

setup_env() {
  STAGE="$(printf '%s' "${SANDBOX_STAGE:-}" | tr '[:upper:]' '[:lower:]')"
  sandbox_check_stage "$STAGE" || die "SANDBOX_STAGE tidak sah: '${SANDBOX_STAGE:-}' (s02, g1, g2-fix-c, r01, v31, ci)"
  PREFIX="karat-m5-$STAGE-oe"
  WORK="${SANDBOX_WORK:-$REPO/target/oe/$STAGE}"
  case "$WORK" in /home/*) ;; *) die "SANDBOX_WORK wajib di bawah /home (disk root dipakai layanan produksi): $WORK" ;; esac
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
  sandbox_check_port "$kind" "$val" || die "$var tidak sah atau di luar tabel port M5-D6: '$val'"
  if port_in_use "$val"; then
    die "port bentrok: 127.0.0.1:$val ($var) sudah dipakai"
  fi
}

# encryption_key fixture: config Karat tahap, atau dibaca dari oracle hidup seperti scripts/karat-env.sh (baca saja).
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
    '' | *[!A-Za-z0-9_=+/-]*) fail "encryption_key fixture tidak ditemukan atau tidak berbentuk base64" ;;
  esac
  printf '%s' "$key"
}

# prepare_db: impor snapshot bila komentar DB bukan sha snapshot saat ini; user DB bukan root dengan sandi baru.
prepare_db() {
  local want have
  want="snapshot:$(snapshot_sha)"
  have="$(_mariadb_root -N -B -e "SELECT SCHEMA_COMMENT FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$DB'")"
  if [ "$have" = "$want" ]; then
    echo "DB $DB dipakai ulang ($want)"
  else
    echo "impor fixtures/snapshot.sql.gz -> DB $DB"
    _mariadb_root -e "SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`$DB\`;
      CREATE DATABASE \`$DB\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci COMMENT 'impor';"
    gunzip -c fixtures/snapshot.sql.gz | _mariadb_root "$DB"
    _mariadb_root -e "ALTER DATABASE \`$DB\` COMMENT '$want';"
  fi
  DB_PASS="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  _mariadb_root -e "CREATE USER IF NOT EXISTS '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    ALTER USER '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    GRANT ALL PRIVILEGES ON \`$DB\`.* TO '$DB'@'%'; FLUSH PRIVILEGES;"
}

# prepare_sites: direktori sites OE sendiri (tidak pernah salinan site_config.json oracle; pola roundtrip.sh).
prepare_sites() {
  local key
  key="$(read_encryption_key)"
  mkdir -p "$CTL" "$WORK/sites/assets" "$WORK/sites/$SITE"/{logs,locks,public/files,private/files}
  # apps.txt seperti configurator oracle hidup (oracle/compose.yaml: `ls -1 apps > sites/apps.txt`). `sites/apps.txt`
  # bawaan image hanya memuat `frappe`, sehingga modul karat_fixtures tidak masuk peta modul
  # (frappe/__init__.py: setup_module_map -> get_all_apps) dan insert DocType fixture gagal 404 "Module Karat Fixtures
  # V4 not found" (frappe/modules/utils.py: get_module_app).
  docker run --rm --entrypoint bash "$IMAGE" -c "cd $BENCH && ls -1 apps" >"$WORK/sites/apps.txt"
  grep -qx karat_fixtures "$WORK/sites/apps.txt" ||
    fail "apps.txt OE tidak memuat karat_fixtures (image $IMAGE): $(tr '\n' ' ' <"$WORK/sites/apps.txt")"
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
  cat >"$CTL/oe_wsgi.py" <<'PY'
# Pembungkus WSGI OE (docs/m5/plan.md M5-D18): /assets dan /files dilayani seperti `bench serve`
# (frappe/app.py:application_with_statics), tetapi lewat gunicorn yang terikat 127.0.0.1.
import frappe.app

application = frappe.app.application_with_statics()
PY
  # Hanya berkas milik host: berkas buatan container (log gunicorn/worker/socket.io dari run sebelumnya di direktori
  # kerja yang sama, M5-D7 c) milik uid container dan sudah dibuka container itu saat keluar; `chmod` host atasnya
  # gagal "Operation not permitted" dan menggagalkan serve kedua.
  find "$WORK" -user "$(id -u)" -exec chmod a+rwX {} +
}

start_redis() {
  local name="$1"
  docker run -d --rm --name "$name" --network host -v "$CTL:/oe-ctl:ro" redis:7.2 sh -c \
    "redis-server --bind 127.0.0.1 --port $RPORT --protected-mode yes --save '' --appendonly no --daemonize yes \
     && $(sandbox_heartbeat_loop); redis-cli -p $RPORT shutdown nosave >/dev/null 2>&1; exit 0" >/dev/null
  local i
  for i in $(seq 1 50); do
    docker exec "$name" redis-cli -p "$RPORT" ping 2>/dev/null | grep -q PONG && return 0
    sleep 0.2
  done
  fail "Redis $name tidak menjawab PING di 127.0.0.1:$RPORT"
}

start_backend() {
  local name="$1" workers="${SANDBOX_GUNICORN_WORKERS:-2}" threads="${SANDBOX_GUNICORN_THREADS:-4}"
  [[ "$workers$threads" =~ ^[0-9]+$ ]] || die "SANDBOX_GUNICORN_WORKERS/THREADS bukan angka"
  docker run -d --rm --name "$name" --network host -v "$WORK/sites:$BENCH/sites" \
    -v "$REPO/var/assets:$BENCH/sites/assets:ro" -v "$CTL:/oe-ctl:ro" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      env/bin/gunicorn --chdir=$BENCH/sites --bind=127.0.0.1:$HPORT --threads=$threads --workers=$workers \
        --worker-class=gthread --worker-tmp-dir=/dev/shm --timeout=120 --preload --pythonpath=/oe-ctl \
        oe_wsgi:application >>$BENCH/sites/$SITE/logs/oe-gunicorn.log 2>&1 &
      g=\$!
      $(sandbox_heartbeat_loop 'kill -0 $g 2>/dev/null')
      kill -TERM \$g 2>/dev/null; wait \$g 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
}

wait_ping() {
  local i
  for i in $(seq 1 240); do
    if curl -fsS -m 2 -H "Host: $SITE" "http://127.0.0.1:$HPORT/api/method/ping" 2>/dev/null | grep -q pong; then
      return 0
    fi
    [ -n "$(docker ps -q --filter "name=^$NAME\$")" ] || return 1
    sleep 0.5
  done
  return 1
}

cmd_serve() {
  DB="${SANDBOX_DB:-}"
  sandbox_check_db "$DB" || die "SANDBOX_DB tidak sah: '$DB' (^karat_m5(s|g|r|v)NN_(oe|fx|a5*)\$)"
  need_port http SANDBOX_HTTP_PORT
  need_port redis SANDBOX_REDIS_PORT
  HPORT="$SANDBOX_HTTP_PORT"
  RPORT="$SANDBOX_REDIS_PORT"
  [ -z "${SANDBOX_SOCKETIO_PORT:-}" ] || sandbox_check_port socketio "$SANDBOX_SOCKETIO_PORT" ||
    die "SANDBOX_SOCKETIO_PORT di luar tabel port M5-D6: '$SANDBOX_SOCKETIO_PORT'"
  local alive
  alive="$(sandbox_alive_names "$PREFIX")"
  [ -z "$alive" ] || die "container tahap $STAGE masih hidup: $(echo "$alive" | tr '\n' ' ')(down dulu)"
  [ -d "$REPO/var/assets" ] || die "var/assets belum ada: scripts/karat-env.sh dulu"
  oracle_running || die "oracle (MariaDB 3320) belum jalan"
  IMAGE="${SANDBOX_IMAGE:-$ORACLE_IMAGE}"
  NAME="$PREFIX-$$"
  TOKEN="$(scripts/res-lock.sh hold oe --label "OE-$STAGE")" || {
    local rc=$?
    echo "oracle-sandbox: slot OE tidak didapat (res-lock.sh kode $rc); lapor ORCH" >&2
    exit 3
  }
  mkdir -p "$WORK"
  printf 'name=%s\ntoken=%s\ndb=%s\nhttp=%s\nredis=%s\nsocketio=%s\nimage=%s\n' "$NAME" "$TOKEN" "$DB" "$HPORT" \
    "$RPORT" "${SANDBOX_SOCKETIO_PORT:-}" "$IMAGE" >"$STATE"
  # Gagal di tengah: hentikan yang sudah jalan lewat berkas kendali dan lepas slot.
  trap 'rc=$?; [ $rc = 0 ] || { echo stop >"$CTL/alive" 2>/dev/null; scripts/res-lock.sh release "$TOKEN" >/dev/null 2>&1; }' EXIT
  # stdout serve hanya baris `export …` untuk `eval "$(oracle-sandbox.sh serve)"`; pesan kemajuan (impor snapshot,
  # reset_karat_files) ke stderr.
  prepare_db >&2
  prepare_sites >&2
  printf run >"$CTL/alive"
  start_redis "$NAME-redis"
  start_backend "$NAME"
  wait_ping || fail "backend $NAME tidak menjawab ping (log $WORK/sites/$SITE/logs/oe-gunicorn.log)"
  sandbox_bind_ok "$HPORT" || fail "bind HTTP $HPORT bukan hanya 127.0.0.1: $(ss -ltnH "sport = :$HPORT")"
  sandbox_bind_ok "$RPORT" || fail "bind Redis $RPORT bukan hanya 127.0.0.1: $(ss -ltnH "sport = :$RPORT")"
  trap - EXIT
  echo "OE $NAME siap: http://127.0.0.1:$HPORT (Host $SITE), Redis 127.0.0.1:$RPORT, DB $DB, kerja $WORK" >&2
  echo "heartbeat setiap <= 5 menit: SANDBOX_STAGE=$STAGE scripts/oracle-sandbox.sh heartbeat" >&2
  echo "export DIFFTEST_ORACLE_KIND=oe"
  echo "export DIFFTEST_ORACLE_URL=http://127.0.0.1:$HPORT"
  echo "export DIFFTEST_ORACLE_DB=mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$DB"
  echo "export DIFFTEST_ORACLE_REDIS=127.0.0.1:$RPORT"
  echo "export DIFFTEST_ORACLE_FILES=$WORK/sites/$SITE"
  # Playwright terhadap OE (docs/difftest.md "OE sebagai target Playwright"; review G1 G1B-2): tanpa ORACLE_URL,
  # `E2E_TARGET_KIND=oe` kini ditolak e2e/tests/target-kind.ts, jadi keduanya dicetak bersama.
  echo "export E2E_TARGET_KIND=oe"
  echo "export ORACLE_URL=http://$SITE:$HPORT"
}

# require_oe: OE tahap ini sedang berjalan (state + backend hidup); mengisi NAME, DB, HPORT, RPORT, IMAGE.
require_oe() {
  NAME="$(state_get name)"
  DB="$(state_get db)"
  HPORT="$(state_get http)"
  RPORT="$(state_get redis)"
  IMAGE="$(state_get image)"
  [ -n "$NAME" ] && [ -n "$(docker ps -q --filter "name=^$NAME\$")" ] ||
    die "OE tahap $STAGE tidak berjalan (serve dulu)"
  [ "$(cat "$CTL/alive" 2>/dev/null)" = run ] || die "berkas kendali OE tahap $STAGE bukan 'run'"
}

cmd_worker() {
  require_oe
  [ -z "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || die "worker $NAME-worker sudah berjalan"
  docker run -d --rm --name "$NAME-worker" --network host -v "$WORK/sites:$BENCH/sites" \
    -v "$REPO/var/assets:$BENCH/sites/assets:ro" -v "$CTL:/oe-ctl:ro" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      bench worker --queue short,default,long >>$BENCH/sites/$SITE/logs/oe-worker.log 2>&1 &
      w=\$!
      $(sandbox_heartbeat_loop 'kill -0 $w 2>/dev/null')
      kill -TERM \$w 2>/dev/null; wait \$w 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
  local i
  for i in $(seq 1 60); do
    [ -n "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || fail "worker $NAME-worker berhenti saat start"
    # RQ mendaftarkan worker di Redis (`rq:workers`) begitu siap menerima job.
    if [ "$(docker exec "$NAME-redis" redis-cli -p "$RPORT" SCARD rq:workers 2>/dev/null)" -ge 1 ] 2>/dev/null; then
      echo "worker $NAME-worker siap (antrean short,default,long, Redis 127.0.0.1:$RPORT)" >&2
      return 0
    fi
    sleep 1
  done
  fail "worker $NAME-worker tidak terdaftar di rq:workers dalam 60 detik (log $WORK/sites/$SITE/logs/oe-worker.log)"
}

# write_bind127 BERKAS: pembungkus `node -r` untuk socket.io OE. Upstream `realtime/index.js` memanggil
# `server.listen(uds || port, cb)` tanpa host (mengikat semua antarmuka); di OE setiap listen ber-port diikat ke
# 127.0.0.1 (host yang diberikan pemanggil diganti, bentuk objek `{port}` diberi host). Diuji `--self-test`.
write_bind127() {
  cat >"$1" <<'JS'
// Pembungkus OE (docs/m5/plan.md M5-D18): realtime/index.js memanggil server.listen(port) tanpa host, sehingga
// mengikat semua antarmuka. Di OE setiap listen ber-port diikat ke 127.0.0.1.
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
  [ -n "$sport" ] || die "SANDBOX_SOCKETIO_PORT tidak diberikan saat serve (socketio_port tidak dikonfigurasi)"
  [ -z "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] || die "socketio $NAME-socketio sudah berjalan"
  port_in_use "$sport" && die "port bentrok: 127.0.0.1:$sport (SANDBOX_SOCKETIO_PORT) sudah dipakai"
  write_bind127 "$CTL/bind127.js"
  docker run -d --rm --name "$NAME-socketio" --network host -v "$WORK/sites:$BENCH/sites" \
    -v "$CTL:/oe-ctl:ro" --entrypoint bash "$IMAGE" -c "
      cd $BENCH
      node -r /oe-ctl/bind127.js apps/frappe/socketio.js >>$BENCH/sites/$SITE/logs/oe-socketio.log 2>&1 &
      n=\$!
      $(sandbox_heartbeat_loop 'kill -0 $n 2>/dev/null')
      kill -TERM \$n 2>/dev/null; wait \$n 2>/dev/null
      find sites -path sites/assets -prune -o -user \"\$(id -u)\" -exec chmod a+rwX {} + 2>/dev/null
      exit 0" >/dev/null
  local i
  for i in $(seq 1 60); do
    [ -n "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] || fail "socketio $NAME-socketio berhenti saat start"
    if port_in_use "$sport"; then
      sandbox_bind_ok "$sport" || fail "bind socket.io $sport bukan hanya 127.0.0.1: $(ss -ltnH "sport = :$sport")"
      echo "socket.io $NAME-socketio siap di 127.0.0.1:$sport" >&2
      echo "export DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:$sport"
      return 0
    fi
    sleep 0.5
  done
  fail "socket.io $NAME-socketio tidak mendengar di 127.0.0.1:$sport (log $WORK/sites/$SITE/logs/oe-socketio.log)"
}

cmd_backup() {
  require_oe
  docker exec -w "$BENCH" "$NAME" bench --site "$SITE" backup "$@"
  echo "cadangan di $WORK/sites/$SITE/private/backups" >&2
}

cmd_restore() {
  require_oe
  local file="$1" rel
  shift
  case "$file" in
    "$WORK/sites/"*) rel="${file#"$WORK/sites/"}" ;;
    /*) die "berkas restore wajib di bawah $WORK/sites: $file" ;;
    *) rel="$SITE/$file" ;;
  esac
  case "$rel" in *..*) die "path restore tidak sah: $rel" ;; esac
  [ -f "$WORK/sites/$rel" ] || die "berkas restore tidak ada: $WORK/sites/$rel"
  docker exec -w "$BENCH" "$NAME" bench --site "$SITE" --force restore "$BENCH/sites/$rel" \
    --db-root-username root --db-root-password "$ORACLE_DB_ROOT_PASSWORD" "$@"
  # Isi DB kini bukan snapshot: komentar penanda dihapus supaya serve berikutnya mengimpor ulang.
  _mariadb_root -e "ALTER DATABASE \`$DB\` COMMENT 'restore';" || true
}

# rq_finished_short CONTAINER: jumlah job selesai antrean short di Redis OE. Nama antrean RQ upstream ber-namespace
# bench: `<bench_id>:short` (frappe/utils/background_jobs.py: get_queue -> generate_qname; bench_id dari
# frappe/__init__.py: get_bench_id = conf `bench_id` atau path bench), jadi registri selesai RQ
# `rq:finished:<bench_id>:short`, bukan `rq:finished:short`. Redis OE pribadi, jadi KEYS di Lua aman.
rq_finished_short() {
  docker exec "$1" redis-cli -p "$RPORT" EVAL \
    "local n = 0 for _, k in ipairs(redis.call('KEYS', ARGV[1])) do n = n + redis.call('ZCARD', k) end return n" \
    0 'rq:finished:*:short'
}

cmd_smoke() {
  require_oe
  local sport before after i hs out
  sport="$(state_get socketio)"
  [ -n "$(docker ps -q --filter "name=^$NAME-worker\$")" ] || die "worker belum berjalan (oracle-sandbox.sh worker)"
  [ -n "$sport" ] && [ -n "$(docker ps -q --filter "name=^$NAME-socketio\$")" ] ||
    die "socketio belum berjalan (oracle-sandbox.sh socketio)"
  before="$(rq_finished_short "$NAME-redis")"
  # frappe.enqueue mengembalikan rq Job, sedangkan `bench execute` mencetak nilai kembali lewat json.dumps dan gagal
  # TypeError untuk Job (frappe/commands/utils.py: execute; traceback ke stdout). Dengan enqueue_after_commit=True
  # enqueue mengembalikan None dan job didaftarkan saat `bench execute` memanggil frappe.db.commit()
  # (frappe/utils/background_jobs.py: enqueue -> frappe.db.after_commit). `--kwargs` di-eval sebagai Python (True).
  out="$(docker exec -w "$BENCH" "$NAME" bench --site "$SITE" execute frappe.enqueue \
    --kwargs '{"method": "frappe.ping", "queue": "short", "enqueue_after_commit": True}' 2>&1)" ||
    fail "bench execute frappe.enqueue gagal: $(printf '%s' "$out" | tail -n 3 | tr '\n' ' ')"
  after="$before"
  for i in $(seq 1 60); do
    after="$(rq_finished_short "$NAME-redis")"
    [ "$after" -gt "$before" ] 2>/dev/null && break
    sleep 1
  done
  [ "$after" -gt "$before" ] 2>/dev/null ||
    fail "job frappe.ping tidak selesai dalam 60 detik (rq:finished:*:short $before -> $after)"
  echo "job: frappe.ping selesai (rq:finished:*:short $before -> $after)" >&2
  hs="$(curl -fsS -m 5 -H "Host: $SITE" -H "Origin: http://$SITE" \
    "http://127.0.0.1:$sport/socket.io/?EIO=4&transport=polling" 2>&1)" || fail "handshake socket.io gagal: $hs"
  case "$hs" in
    '0{"sid":'*) echo "socket.io: handshake polling ${hs:0:40}…" >&2 ;;
    *) fail "handshake socket.io tidak dikenal: ${hs:0:200}" ;;
  esac
}

cmd_heartbeat() {
  [ "$(cat "$CTL/alive" 2>/dev/null)" = run ] || fail "OE tahap $STAGE tidak berjalan (berkas kendali bukan 'run')"
  touch "$CTL/alive"
  [ -n "$(sandbox_alive_names "$PREFIX")" ] || fail "berkas kendali 'run' tetapi tidak ada container $PREFIX-* hidup"
}

cmd_down() {
  local drop=0 i token db
  [ "${1:-}" = --drop ] && drop=1
  [ ! -d "$CTL" ] || echo stop >"$CTL/alive"
  for i in $(seq 1 $((HB_POLL * 4 + 60))); do
    [ -n "$(sandbox_alive_names "$PREFIX")" ] || break
    sleep 1
  done
  [ -z "$(sandbox_alive_names "$PREFIX")" ] ||
    fail "container masih hidup sesudah stop: $(sandbox_alive_names "$PREFIX" | tr '\n' ' ')"
  token="$(state_get token)"
  [ -z "$token" ] || scripts/res-lock.sh release "$token" >/dev/null || true
  if [ "$drop" = 1 ]; then
    db="$(state_get db)"
    db="${db:-${SANDBOX_DB:-}}"
    if [ -n "$db" ]; then
      sandbox_check_db "$db" || die "DB di state tidak sah: '$db'"
      _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`; DROP USER IF EXISTS '$db'@'%';
        DROP USER IF EXISTS '$db'@'10.0.2.1';"
      echo "DB $db dan user-nya dihapus" >&2
    fi
    rm -rf "$WORK" 2>/dev/null || echo "oracle-sandbox: $WORK tidak bisa dihapus (lapor di handoff Lingkungan)" >&2
  else
    sed -i '/^token=/d' "$STATE" 2>/dev/null || true
  fi
  echo "OE tahap $STAGE berhenti" >&2
}

cmd_exec() {
  local name
  name="$(state_get name)"
  [ -n "$name" ] && [ -n "$(docker ps -q --filter "name=^$name\$")" ] || fail "OE tahap $STAGE tidak berjalan"
  docker exec -i -w "$BENCH" "$name" "$@"
}

cmd_status() {
  echo "tahap $STAGE, kerja $WORK"
  [ -f "$STATE" ] && sed 's/^token=.*/token=<ada>/' "$STATE"
  echo "kendali: $(cat "$CTL/alive" 2>/dev/null || echo '-')"
  echo "container: $(sandbox_alive_names "$PREFIX" | tr '\n' ' ')"
}

# --- self-test ----------------------------------------------------------------------------------------------------
st_pass=0
st_fail=0
check() {
  local what="$1"
  shift
  if "$@"; then st_pass=$((st_pass + 1)); else st_fail=$((st_fail + 1)); echo "  GAGAL: $what" >&2; fi
}
not() { ! "$@"; }

self_test() {
  local d
  mkdir -p "$REPO/target"
  d="$(mktemp -d "$REPO/target/oe-selftest.XXXXXX")"
  # Regex DB dan tahap.
  for db in karat_m5s02_oe karat_m5g1_oe karat_m5g10_oe karat_m5r01_fx karat_m5s22_a5x karat_citest_a5b karat_m5v31_oe \
    karat_m5g23_oe; do
    case "$db" in karat_m5g1_oe) check "DB ditolak $db" not sandbox_check_db "$db" ;;
      *) check "DB diterima $db" sandbox_check_db "$db" ;; esac
  done
  for db in _3e181f3821d6dfc2 karat_dev karat_difftest karat_pristine karat_m5s02 karat_m5s02_oe2 "karat_m5s02_oe;x" \
    karat_citest karat_m5s02_A5x karat_m5v1_oe karat_m5x31_oe karat_m5v31_oe_x karat_m5g2-fix-c_oe; do
    check "DB ditolak $db" not sandbox_check_db "$db"
  done
  check "tahap s02" sandbox_check_stage s02
  check "tahap S02 ditolak (huruf kecil)" not sandbox_check_stage S02
  check "tahap x ditolak" not sandbox_check_stage x
  # K-M5-37 dan tahap G<n>-fix[-<x>] (G2-fix-c, review G2 bagian 4.4).
  for st in g2 g2-fix g2-fix-c g5-fix-a v31 v01 r24; do
    check "tahap $st diterima" sandbox_check_stage "$st"
  done
  for st in g6-fix g2-fix-cc g2-fix- g2-fixc g2fix v1 v100 G2-fix-c "g2-fix-c;x" g2-fix-c/x; do
    check "tahap $st ditolak" not sandbox_check_stage "$st"
  done
  check "port http 19702" sandbox_check_port http 19702
  check "port http 8020 ditolak" not sandbox_check_port http 8020
  check "port redis 6379 ditolak" not sandbox_check_port redis 6379
  check "port redis 19802" sandbox_check_port redis 19802
  check "port socketio 19902" sandbox_check_port socketio 19902
  # Serve gagal cepat (kode 2) sebelum docker/slot: DB tidak sah, port bentrok, container tahap masih hidup.
  local out rc
  set +e
  out="$(SANDBOX_STAGE=s02 SANDBOX_DB=karat_dev SANDBOX_HTTP_PORT=19702 SANDBOX_REDIS_PORT=19802 \
    "$REPO/scripts/oracle-sandbox.sh" serve 2>&1)"
  rc=$?
  check "serve DB salah kode 2" [ "$rc" = 2 ]
  check "serve DB salah pesan" grep -q "SANDBOX_DB tidak sah" <<<"$out"
  python3 -I -c 'import socket,sys,time
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", int(sys.argv[1])))
s.listen(1); open(sys.argv[2], "w").close(); time.sleep(20)' "${ST_HTTP:-19702}" "$d/listening" &
  local lp=$!
  for _ in $(seq 1 50); do [ -e "$d/listening" ] && break; sleep 0.1; done
  out="$(SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe SANDBOX_HTTP_PORT="${ST_HTTP:-19702}" \
    SANDBOX_REDIS_PORT="${ST_REDIS:-19802}" SANDBOX_WORK="$d/w" "$REPO/scripts/oracle-sandbox.sh" serve 2>&1)"
  rc=$?
  kill "$lp" 2>/dev/null
  wait "$lp" 2>/dev/null
  check "port bentrok kode 2" [ "$rc" = 2 ]
  check "port bentrok pesan" grep -q "port bentrok" <<<"$out"
  mkdir -p "$d/bin"
  printf '#!/bin/sh\n[ "$1" = ps ] && echo karat-m5-s02-oe-4242-redis && echo karat-m5-s022-oe-1 && echo karat-m5-g2-fix-c-oe-7 && exit 0\nexit 9\n' \
    >"$d/bin/docker"
  chmod +x "$d/bin/docker"
  out="$(PATH="$d/bin:$PATH" SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe SANDBOX_HTTP_PORT="${ST_HTTP:-19702}" \
    SANDBOX_REDIS_PORT="${ST_REDIS:-19802}" SANDBOX_WORK="$d/w" "$REPO/scripts/oracle-sandbox.sh" serve 2>&1)"
  rc=$?
  check "container ganda kode 2" [ "$rc" = 2 ]
  check "container ganda pesan" grep -q "masih hidup: karat-m5-s02-oe-4242-redis (down" <<<"$out"
  out="$(PATH="$d/bin:$PATH"; sandbox_alive_names karat-m5-s022-oe)"
  check "prefix tahap tidak tertukar" [ "$out" = karat-m5-s022-oe-1 ]
  out="$(PATH="$d/bin:$PATH"; sandbox_alive_names karat-m5-g2-oe)"
  check "tahap g2 tidak memungut container g2-fix-c" [ -z "$out" ]
  out="$(PATH="$d/bin:$PATH"; sandbox_alive_names karat-m5-g2-fix-c-oe)"
  check "tahap g2-fix-c" [ "$out" = karat-m5-g2-fix-c-oe-7 ]
  # Penjaga detak kebal env (review G1 G1B-3): batas atas dan bentuk angka; skrip menolak env salah dengan kode 2.
  check "detak 900/5 sah" heartbeat_env_ok 900 5
  check "detak 1/1 sah (uji)" heartbeat_env_ok 1 1
  check "detak 900/60 sah" heartbeat_env_ok 900 60
  check "detak 901 ditolak" not heartbeat_env_ok 901 5
  check "detak 999999 ditolak" not heartbeat_env_ok 999999 5
  check "detak 0 ditolak" not heartbeat_env_ok 0 5
  check "detak 0900 ditolak" not heartbeat_env_ok 0900 5
  check "detak -1 ditolak" not heartbeat_env_ok -1 5
  check "detak bukan angka ditolak" not heartbeat_env_ok '900 ]; sleep 1; [ 1' 5
  check "poll 61 ditolak" not heartbeat_env_ok 900 61
  check "poll 3600 ditolak" not heartbeat_env_ok 900 3600
  check "poll 0 ditolak" not heartbeat_env_ok 900 0
  out="$(SANDBOX_HEARTBEAT_MAX=999999 SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe "$REPO/scripts/oracle-sandbox.sh" status 2>&1)"
  rc=$?
  check "SANDBOX_HEARTBEAT_MAX=999999 kode 2" [ "$rc" = 2 ]
  check "SANDBOX_HEARTBEAT_MAX=999999 pesan" grep -q "SANDBOX_HEARTBEAT_MAX ('999999') harus bilangan bulat 1-900" <<<"$out"
  out="$(SANDBOX_HEARTBEAT_POLL=3600 SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe "$REPO/scripts/oracle-sandbox.sh" status 2>&1)"
  rc=$?
  check "SANDBOX_HEARTBEAT_POLL=3600 kode 2" [ "$rc" = 2 ]
  set -e
  # Penjaga detak dan bind dengan Redis sementara (tanpa image oracle, tanpa slot OE).
  STAGE=s02
  PREFIX="karat-m5-st$$-oe"
  CTL="$d/ctl"
  RPORT="${ST_REDIS:-19802}"
  mkdir -p "$CTL"
  if port_in_use "$RPORT"; then
    echo "  LEWATI uji detak: 127.0.0.1:$RPORT dipakai" >&2
    st_fail=$((st_fail + 1))
  else
    HB_MAX=4
    HB_POLL=1
    printf run >"$CTL/alive"
    start_redis "$PREFIX-1-redis"
    check "bind Redis 127.0.0.1 (ss)" sandbox_bind_ok "$RPORT"
    check "container tercatat" [ "$(sandbox_alive_names "$PREFIX")" = "$PREFIX-1-redis" ]
    # Detak kedaluwarsa: tanpa touch, container keluar sendiri (--rm menghapusnya).
    local t0=$SECONDS gone=0
    for _ in $(seq 1 30); do
      [ -n "$(sandbox_alive_names "$PREFIX")" ] || { gone=1; break; }
      sleep 1
    done
    check "detak kedaluwarsa menghentikan container" [ "$gone" = 1 ]
    check "detak kedaluwarsa tidak seketika" [ $((SECONDS - t0)) -ge 3 ]
    check "port Redis lepas" not port_in_use "$RPORT"
    # down = tulis stop: container keluar walau detak masih segar.
    printf run >"$CTL/alive"
    HB_MAX=900
    start_redis "$PREFIX-2-redis"
    # Hitungan smoke: hanya registri antrean short ber-namespace bench (generate_qname) yang dihitung.
    docker exec "$PREFIX-2-redis" sh -c "redis-cli -p $RPORT ZADD rq:finished:home-frappe-frappe-bench:short 1 a 2 b \
      && redis-cli -p $RPORT ZADD rq:finished:short 1 c 2 d 3 e && redis-cli -p $RPORT ZADD rq:finished:b:default 1 f" \
      >/dev/null
    check "rq_finished_short hanya <bench_id>:short" [ "$(rq_finished_short "$PREFIX-2-redis")" = 2 ]
    echo stop >"$CTL/alive"
    gone=0
    for _ in $(seq 1 15); do
      [ -n "$(sandbox_alive_names "$PREFIX")" ] || { gone=1; break; }
      sleep 1
    done
    check "stop menghentikan container" [ "$gone" = 1 ]
    # bind 0.0.0.0 terdeteksi.
    python3 -I -c 'import socket,sys,time
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("0.0.0.0", int(sys.argv[1])))
s.listen(1); open(sys.argv[2], "w").close(); time.sleep(5)' "$RPORT" "$d/l2" &
    lp=$!
    for _ in $(seq 1 50); do [ -e "$d/l2" ] && break; sleep 0.1; done
    check "bind 0.0.0.0 ditolak (ss)" not sandbox_bind_ok "$RPORT"
    kill "$lp" 2>/dev/null || true
    wait "$lp" 2>/dev/null || true
  fi
  # Pembungkus socket.io: bentuk listen upstream (`listen(port, cb)`, port dari JSON = angka) dan variannya diikat ke
  # 127.0.0.1 (node host; image oracle tidak dipakai self-test).
  local node_bin
  node_bin="$(command -v node || ls -1d "$HOME"/.nvm/versions/node/*/bin/node 2>/dev/null | tail -n 1 || true)"
  if [ -z "$node_bin" ]; then
    echo "  LEWATI uji bind127.js: node tidak ada" >&2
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
    check "bind127.js mengikat 127.0.0.1 ($out)" [ "$out" = "127.0.0.1 127.0.0.1 127.0.0.1 127.0.0.1" ]
  fi
  rm -rf "$d"
  echo "oracle-sandbox --self-test: $st_pass lulus, $st_fail gagal"
  [ "$st_fail" = 0 ]
}

mode="${1:-}"
[ $# -gt 0 ] && shift
case "$mode" in
  --self-test) self_test ;;
  serve) setup_env; cmd_serve ;;
  heartbeat) setup_env; cmd_heartbeat ;;
  down) setup_env; cmd_down "$@" ;;
  exec) setup_env; [ $# -gt 0 ] || die "exec butuh perintah"; cmd_exec "$@" ;;
  status) setup_env; cmd_status ;;
  worker) setup_env; cmd_worker ;;
  socketio) setup_env; cmd_socketio ;;
  backup) setup_env; cmd_backup "$@" ;;
  smoke) setup_env; cmd_smoke ;;
  restore) setup_env; [ $# -gt 0 ] || die "restore butuh berkas"; cmd_restore "$@" ;;
  *) sed -n '7,9p' "$0" >&2; exit 2 ;;
esac
