#!/usr/bin/env bash
# Acceptance 5 (SPEC.md:562; docs/m5/plan.md M5-D2 butir 5 dan bagian 3.2 S22; docs/m5/cli.md 7.4): backup dan restore
# dua arah antara Frappe asli (image oracle terpatok di oracle efemeral, scripts/oracle-sandbox.sh) dan Karat, otomatis.
#
#   scripts/acceptance5.sh [--ci]
#
# --ci   port dan DB CI tetap (M5-D6, A15): Karat 8024, OE HTTP 8025, Redis OE 16398, DB karat_citest_a5{k,o,b},
#        SANDBOX_STAGE=ci. Tanpa --ci wajib A5_STAGE (s22, g4, r41, v41, ...), A5_DB (awalan DB tahap, mis.
#        karat_m5s22), A5_KARAT_PORT (193NN/194NN/195NN/196NN), A5_OE_HTTP_PORT (197NN), A5_OE_REDIS_PORT (198NN).
#
# DB (server MariaDB oracle 127.0.0.1:3320; oracle hidup, DB-nya, volume sites-nya, dan Redis-nya tidak disentuh):
#   <awalan>_a5o  DB site OE `oracle.localhost` (SANDBOX_DB): pristine v5 dari snapshot (oracle-sandbox.sh serve), lalu
#                 `bench restore` backup OE sendiri (arah 1), lalu `bench restore` backup Karat (arah 2);
#   <awalan>_a5k  DB site Karat `karat.localhost` (direktori sites sendiri): `karat restore` backup OE, lalu ditulis Karat;
#   <awalan>_a5b  DB site OE `a5b.localhost`: `bench restore` backup buatan `bench backup` atas <awalan>_a5k (arah 2).
# Tidak ada DB lain yang disentuh: karat_citest dan DB tahap lain tidak dibaca maupun ditulis.
#
# Langkah (cli.md 7.4, plan M5-D2 butir 5):
#  1. OE `serve` (DB _a5o dari snapshot, berkas site dari fixtures/files.tar), `bench backup --with-files`.
#  2. Oracle -> Karat: `karat restore` backup itu ke _a5k (dengan berkas) dan, serentak, `bench restore` backup yang sama
#     ke _a5o di OE (tanpa --force, stdin /dev/null: tanpa prompt). Dibandingkan: CHECKSUM TABLE semua tabel kecuali
#     tabSingles sama, tabSingles sama kecuali System Settings `enable_scheduler`/`modified`/`modified_by` (ditulis ulang
#     `toggle_scheduler` setiap restore, cli.md 3.3 butir 5.7), `karat-difftest schema --against` dan
#     `karat-difftest dbdiff` (dbdiff penuh H6) _a5o vs _a5k, manifest berkas Karat = OE = fixtures/files-v4.sha256.
#     `karat serve` atas _a5k: login Administrator password lama, `getdoc` dokumen ber-Custom Field
#     (kt5-customized-1), `get_password` field terenkripsi (KT Types ktt-001) sama dengan jawaban OE, token
#     `user_limited`, unduh /private/files/kt4-private.txt (sha256 = fixtures/files-v4.sha256).
#  3. Karat menulis lewat HTTP: `save_customization` +1 Custom Field (KT Customize), dokumen ber-nama hash dengan nilai
#     field itu, User ber-password (login User itu), unggah berkas privat terlampir. Log `karat serve` tanpa baris
#     `Karat M1:` (H5).
#  4. Karat -> oracle: `karat backup --with-files` atas _a5k dan `bench backup` OE atas DB yang sama (site OE
#     `a5k.localhost`); header metadata ketiga dump sama (`version = <versi frappe image>`). Serentak: `bench restore`
#     backup Karat (dengan berkas) ke _a5o dan `bench restore` backup bench ke _a5b, keduanya tanpa prompt.
#     Dibandingkan: _a5o vs _a5b dan _a5k vs _a5o (CHECKSUM + aturan tabSingles), schema dan dbdiff _a5o vs _a5b,
#     manifest berkas Karat = OE (memuat berkas unggahan). Lalu `bench migrate` atas _a5o tanpa perubahan skema, dan
#     `get_doc` + `as_dict()` semua dokumen DocType yang tabelnya diubah Karat (logika rt_check.py scripts/roundtrip.sh)
#     ditambah dokumen tulisan Karat, `check_password` User baru, isi berkas unggahan (sha256), dan field kustom di meta.
#  5. Uji negatif (cli.md 3.7), `karat restore` ke _a5k dan `bench restore` ke _a5b: backup partial, header
#     `version = 16.99.0`, berkas tanpa `__Auth`; masing-masing exit 1 dengan pesan upstream dan DB tujuan tidak berubah
#     (CHECKSUM sama).
#  6. Bersih (juga saat gagal, trap EXIT; pola `backup_restore::bolak_balik_db`): `karat serve` dihentikan,
#     `oracle-sandbox.sh down --drop` (DB _a5o, user-nya, direktori kerja OE), DB _a5k/_a5b dan semua user MariaDB
#     bernama sama di host mana pun, kunci Redis Karat `<_a5k>|*`, direktori kerja Karat. Sisa run yang terputus
#     dibersihkan di awal dengan cara yang sama. A5_KEEP=1 membiarkan semuanya untuk diperiksa (bersihkan manual).
#
# Baris terakhir `acceptance:5<TAB><ok|GAGAL><TAB><metrik>` dibaca scripts/report/ci-stats.py lewat
# scripts/ci-acceptance-map.tsv (tahap CI `backup-rt`, O8). Tahap ini tidak memegang jendela oracle: `karat-difftest
# dbdiff` hanya membandingkan dua DB uji di atas, jadi kunci bersama oracle hidup (M4-D21 a) diarahkan ke berkas di
# direktori kerja (KARAT_ORACLE_LOCK), supaya tidak menunggu jendela eksklusif tahap difftest yang berjalan serentak.
#
# Env lain: A5_LOG_DIR (bawaan target/a5/<tahap>-<waktu>, log utama acceptance5.log), A5_KARAT_SITES (direktori sites
# Karat sumber encryption_key fixture; bawaan var/sites-<A5_DB> atau, untuk --ci, KARAT_CI_SITES_DIR/var/sites-citest;
# bila tidak ada dibaca dari oracle hidup tanpa menyalin berkas, seperti scripts/karat-env.sh), KARAT_NO_BUILD=1 (pakai
# target/debug/karat dan karat-difftest yang ada).
# Exit 0 = lulus, 1 = gagal, 2 = salah pakai atau prasyarat tidak ada, 3 = slot OE tidak didapat (scripts/res-lock.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="$PWD"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "acceptance5: $*" >&2
  exit 2
}
usage() { sed -n '5,5p' "$0" >&2; exit 2; }

ci=0
case "${1:-}" in
  '') ;;
  --ci) ci=1 ;;
  *) usage ;;
esac
if [ "$ci" = 1 ]; then
  STAGE=ci
  BASE=karat_citest
  KPORT=8024
  OE_HTTP=8025
  OE_REDIS=16398
  src_sites="${A5_KARAT_SITES:-${KARAT_CI_SITES_DIR:-var/sites-citest}}"
else
  STAGE="${A5_STAGE:-}"
  BASE="${A5_DB:-}"
  KPORT="${A5_KARAT_PORT:-}"
  OE_HTTP="${A5_OE_HTTP_PORT:-}"
  OE_REDIS="${A5_OE_REDIS_PORT:-}"
  [[ "$STAGE" =~ ^(s[0-9]{2}|g[1-5]|g[1-5]-fix(-[a-z])?|r[0-9]{2}|v[0-9]{2})$ ]] ||
    die "A5_STAGE tidak sah: '$STAGE' (sNN, g<n>, g<n>-fix[-x], rNN, vNN; CI: --ci)"
  [[ "$BASE" =~ ^karat_m5(s|g|r|v)[0-9]{2}$ ]] || die "A5_DB tidak sah: '$BASE' (karat_m5<s|g|r|v>NN, M5-D6)"
  [[ "$KPORT" =~ ^19[3-6][0-9]{2}$ ]] || die "A5_KARAT_PORT di luar port Karat M5-D6 (193NN-196NN): '$KPORT'"
  [[ "$OE_HTTP" =~ ^197[0-9]{2}$ ]] || die "A5_OE_HTTP_PORT di luar 197NN: '$OE_HTTP'"
  [[ "$OE_REDIS" =~ ^198[0-9]{2}$ ]] || die "A5_OE_REDIS_PORT di luar 198NN: '$OE_REDIS'"
  src_sites="${A5_KARAT_SITES:-var/sites-$BASE}"
fi
DB_K="${BASE}_a5k"
DB_O="${BASE}_a5o"
DB_B="${BASE}_a5b"
for d in "$DB_K" "$DB_O" "$DB_B"; do _check_db_name "$d" || exit 2; done
SITE_K=karat.localhost
SITE_O=oracle.localhost
BENCH=/home/frappe/frappe-bench
ROOT_PW="$ORACLE_DB_ROOT_PASSWORD"
ADMIN_URL="mysql://root:${ROOT_PW}@127.0.0.1:${ORACLE_DB_PORT}"
A5W="$REPO/target/a5/$STAGE-work"
KS="$A5W/sites"
OEW="$REPO/target/oe/$STAGE"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
LOG="${A5_LOG_DIR:-target/a5/$STAGE-$stamp}"
mkdir -p "$LOG"
LOG="$(cd "$LOG" && pwd)"
exec > >(tee -a "$LOG/acceptance5.log") 2>&1

export SANDBOX_STAGE="$STAGE" SANDBOX_DB="$DB_O" SANDBOX_HTTP_PORT="$OE_HTTP" SANDBOX_REDIS_PORT="$OE_REDIS" \
  SANDBOX_KARAT_SITES="$KS" SANDBOX_GUNICORN_WORKERS=1 SANDBOX_GUNICORN_THREADS=2
unset SANDBOX_SOCKETIO_PORT SANDBOX_WORK
sb() { scripts/oracle-sandbox.sh "$@"; }

t_start=$SECONDS
fail=0
gagal() {
  echo "GAGAL: $*"
  fail=1
}
langkah() { echo "=== [$((SECONDS - t_start)) dtk] $*"; }

# --- Prasyarat ------------------------------------------------------------------------------------------------------
oracle_running || die "oracle belum jalan (MariaDB 127.0.0.1:3320 dibutuhkan): make oracle-up"
[ -d var/assets ] && [ -d var/apps ] || die "var/assets atau var/apps belum ada: scripts/karat-env.sh dulu"
for b in tar gzip zcat sha256sum curl python3; do command -v "$b" >/dev/null || die "$b tidak ada"; done
command -v mariadb-dump >/dev/null || command -v mysqldump >/dev/null || die "mariadb-dump/mysqldump tidak ada (D-CLI-1)"
port_in_use "$KPORT" && die "port Karat 127.0.0.1:$KPORT sudah dipakai"
if [ "${KARAT_NO_BUILD:-0}" != 1 ]; then
  cargo build -q -p karat-cli -p karat-difftest
fi
KARAT="$REPO/target/debug/karat"
DIFFTEST="$REPO/target/debug/karat-difftest"
[ -x "$KARAT" ] && [ -x "$DIFFTEST" ] || die "target/debug/karat atau karat-difftest belum ada"
ensure_karat_redis || die "Redis Karat 127.0.0.1:6320 tidak tersedia"

# encryption_key fixture (`__Auth` snapshot terenkripsi dengan kunci ini): config Karat sumber, atau dibaca dari oracle
# hidup seperti scripts/karat-env.sh (baca saja, tidak menyalin berkasnya).
enc_key=
if [ -f "$src_sites/karat.localhost/site_config.json" ]; then
  enc_key="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1])).get("encryption_key") or "")' \
    "$src_sites/karat.localhost/site_config.json")"
fi
if [ -z "$enc_key" ]; then
  enc_key="$("${compose[@]}" exec -T backend cat "$ORACLE_SITE_DIR/site_config.json" |
    python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("encryption_key") or "")')"
fi
case "$enc_key" in
  '' | *[!A-Za-z0-9_=+/-]*) die "encryption_key fixture tidak ditemukan atau tidak berbentuk base64" ;;
esac

# --- Pembersihan ----------------------------------------------------------------------------------------------------
# drop_a5_dbs: DB _a5k dan _a5b beserta semua user MariaDB bernama sama di host mana pun (`karat restore` dan
# `bench restore` membuat `<db>`@'%' dan `<db>`@<host koneksi root>, cli.md 3.3 butir 5.3). _a5o milik `down --drop`.
drop_a5_dbs() {
  local users
  users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
    FROM mysql.user WHERE User IN ('$DB_K', '$DB_B')")" || return 1
  _mariadb_root -e "SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`$DB_K\`;
    DROP DATABASE IF EXISTS \`$DB_B\`; $users"
}
toucher=
cleanup() {
  local rc=$?
  set +e
  stop_karat
  [ -z "$toucher" ] || kill "$toucher" 2>/dev/null
  if [ "${A5_KEEP:-0}" = 1 ]; then
    echo "A5_KEEP=1: OE tahap $STAGE, DB $DB_K/$DB_O/$DB_B, dan $A5W dibiarkan (bersihkan manual:" \
      "SANDBOX_STAGE=$STAGE scripts/oracle-sandbox.sh down --drop, lalu jalankan skrip ini sekali lagi)"
  else
    sb down --drop
    drop_a5_dbs
    flush_karat_redis "$DB_K" >/dev/null
    rm -rf "$A5W"
    echo "bersih: OE tahap $STAGE, DB $DB_K/$DB_O/$DB_B dan user-nya, Redis $DB_K|*, $A5W"
  fi
  exit "$rc"
}
trap cleanup EXIT

langkah "acceptance 5 tahap $STAGE: Karat :$KPORT, OE :$OE_HTTP (Redis :$OE_REDIS), DB $DB_K/$DB_O/$DB_B, log $LOG"
# Sisa run terputus: OE tahap ini (state ada, container sudah mati karena penjaga detak atau masih hidup) dan DB uji.
if [ -f "$OEW/state" ] || [ -d "$OEW/ctl" ]; then
  sb down --drop || die "sisa OE tahap $STAGE tidak bisa dibersihkan"
fi
drop_a5_dbs
flush_karat_redis "$DB_K" >/dev/null
rm -rf "$A5W"
mkdir -p "$KS/$SITE_K"

# Direktori sites Karat sendiri: DB _a5k dengan user non-root berpassword acak (dibuat `karat restore`).
k_pass="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
python3 -I - "$KS" "$SITE_K" "$DB_K" "$k_pass" "$enc_key" <<'PY'
import json, sys
sites, site, db, pw, key = sys.argv[1:]
common = {"db_host": "127.0.0.1", "db_port": 3320, "default_site": site, "redis_cache": "redis://127.0.0.1:6320",
          "redis_queue": "redis://127.0.0.1:6320"}
conf = {"db_name": db, "db_password": pw, "db_type": "mariadb", "db_user": db, "developer_mode": 0,
        "encryption_key": key}
json.dump(common, open(f"{sites}/common_site_config.json", "w"), indent=1)
json.dump(conf, open(f"{sites}/{site}/site_config.json", "w"), indent=1)
PY

# --- Fungsi pembanding ----------------------------------------------------------------------------------------------
# checksums DB: `<tabel>\t<checksum>` semua BASE TABLE dan SEQUENCE, terurut (scripts/roundtrip.sh).
checksums() {
  local list
  list="$(_mariadb_root -N -B -e "SELECT CONCAT('\`', TABLE_SCHEMA, '\`.\`', TABLE_NAME, '\`')
    FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE IN ('BASE TABLE', 'SEQUENCE')
    ORDER BY TABLE_NAME" | paste -sd, -)"
  [ -n "$list" ] || return 0
  _mariadb_root -N -B -e "CHECKSUM TABLE $list" | sed "s/^$1\\.//" | LC_ALL=C sort
}
# singles DB: tabSingles tanpa baris yang ditulis ulang `toggle_scheduler` setiap restore.
singles() {
  _mariadb_root -N -B "$1" -e "SELECT doctype, field, IFNULL(value, '<NULL>') FROM tabSingles
    WHERE NOT (doctype = 'System Settings' AND field IN ('enable_scheduler', 'modified', 'modified_by'))
    ORDER BY doctype, field"
}
# sama_isi LABEL DB_A DB_B: CHECKSUM semua tabel kecuali tabSingles sama, dan tabSingles sama menurut aturan di atas.
sama_isi() {
  local label="$1" a="$2" b="$3" n
  checksums "$a" >"$LOG/checksum-$a.tsv"
  checksums "$b" >"$LOG/checksum-$b.tsv"
  n="$(wc -l <"$LOG/checksum-$a.tsv")"
  if diff -u <(grep -v '^tabSingles	' "$LOG/checksum-$a.tsv") <(grep -v '^tabSingles	' "$LOG/checksum-$b.tsv") \
    >"$LOG/checksum-$label.diff"; then
    echo "$label: CHECKSUM $n tabel sama kecuali tabSingles ($a vs $b)"
  else
    gagal "$label: CHECKSUM $a vs $b berbeda ($LOG/checksum-$label.diff):"
    head -n 20 "$LOG/checksum-$label.diff"
  fi
  if diff -u <(singles "$a") <(singles "$b") >"$LOG/singles-$label.diff"; then
    echo "$label: tabSingles sama kecuali System Settings enable_scheduler/modified/modified_by"
  else
    gagal "$label: tabSingles $a vs $b berbeda ($LOG/singles-$label.diff):"
    head -n 20 "$LOG/singles-$label.diff"
  fi
}
# skema_dbdiff LABEL DB_ORACLE DB_KARAT: `karat-difftest schema --against` dan dbdiff penuh (H6). Kedua DB berisi data
# site oracle.localhost, jadi host normalisasi kedua sisi sama.
skema_dbdiff() {
  local label="$1" a="$2" b="$3"
  if "$DIFFTEST" schema --admin-db "$ADMIN_URL/$a" --db "$b" --against "$a" --out "$LOG/schema-$label.diff"; then
    echo "$label: skema $b = $a"
  else
    gagal "$label: skema $b berbeda dari $a ($LOG/schema-$label.diff):"
    head -n 20 "$LOG/schema-$label.diff"
  fi
  if KARAT_ORACLE_LOCK="$A5W/oracle.lock" DIFFTEST_ENCRYPTION_KEY="$enc_key" "$DIFFTEST" dbdiff \
    --oracle-db "$ADMIN_URL/$a" --karat-db "$ADMIN_URL/$b" --oracle-host "$SITE_O" --karat-host "$SITE_O" \
    >"$LOG/dbdiff-$label.txt" 2>&1; then
    echo "$label: dbdiff penuh $a vs $b sama ($(tail -n 1 "$LOG/dbdiff-$label.txt"))"
  else
    gagal "$label: dbdiff penuh $a vs $b ($LOG/dbdiff-$label.txt):"
    tail -n 30 "$LOG/dbdiff-$label.txt"
  fi
}
# manifest_oe SITE: sha256 berkas site OE, dihitung di container (berkas hasil tar container bisa tidak terbaca host).
manifest_oe() {
  sb exec sh -c "$_FILES_MANIFEST_SH" sh "sites/$1" </dev/null
}
# siapkan_dir_oe SITE: public/private site OE dibuat ulang dari dalam container (milik uid container), supaya
# `tar xvf --strip 2` `bench restore --with-*-files` bisa menyetel waktu direktori (jebakan handoff S21 bagian 2:
# direktori milik host -> `Cannot utime: Operation not permitted`, exit 2 sesudah DB terganti).
siapkan_dir_oe() {
  sb exec bash -c "cd sites/$1 && for d in public private; do mkdir -p \$d && mv \$d \$d.h && mkdir -p \$d &&
    cp -r \$d.h/. \$d/ && rm -rf \$d.h; done" </dev/null
}
# site_oe SITE DB PASS: direktori site OE tambahan (site_config.json sendiri, tidak pernah salinan config oracle).
site_oe() {
  mkdir -p "$OEW/sites/$1"/{logs,locks,private/backups,private/files,public/files}
  python3 -I - "$OEW/sites/$1/site_config.json" "$2" "$3" "$enc_key" <<'PY'
import json, sys
path, db, pw, key = sys.argv[1:]
json.dump({"db_name": db, "db_password": pw, "db_type": "mariadb", "db_user": db, "developer_mode": 0,
           "encryption_key": key, "installed_apps": ["frappe", "karat_fixtures"]}, open(path, "w"), indent=1)
PY
  chmod -R a+rwX "$OEW/sites/$1"
}
# newest DIR POLA [KECUALI]: berkas terbaru DIR yang cocok glob POLA dan tidak cocok glob KECUALI.
newest() {
  local f
  f="$(cd "$1" && find . -maxdepth 1 -type f -name "$2" ! -name "${3:-/}" -printf '%T@ %f\n' | sort -n | tail -n 1 |
    cut -d' ' -f2-)"
  [ -n "$f" ] || return 1
  printf '%s/%s\n' "$1" "$f"
}
# meta_header GZ: blok metadata header dump (`begin frappe metadata` .. `end frappe metadata`).
meta_header() {
  { zcat "$1" 2>/dev/null || true; } | head -n 12 | sed -n '/begin frappe metadata/,/end frappe metadata/p'
}

# --- 1. OE dan backup Frappe asli -----------------------------------------------------------------------------------
langkah "1. OE serve ($DB_O dari snapshot) dan bench backup --with-files"
sb serve >"$LOG/oe-serve.env"
(
  while sleep 60; do sb heartbeat >/dev/null 2>&1 || exit 0; done
) </dev/null >/dev/null 2>&1 &
toucher=$!
sb backup --with-files >"$LOG/oe-backup.log" 2>&1 || { tail -n 20 "$LOG/oe-backup.log"; exit 1; }
sb exec chmod -R a+rX "sites/$SITE_O/private/backups" </dev/null
obk="$OEW/sites/$SITE_O/private/backups"
o_db="$(newest "$obk" '*-database.sql.gz')" || { echo "GAGAL: dump OE tidak ada di $obk"; exit 1; }
o_pub="$(newest "$obk" '*-files.tar' '*-private-files.tar')"
o_priv="$(newest "$obk" '*-private-files.tar')"
echo "backup OE: $(basename "$o_db"), $(basename "$o_pub"), $(basename "$o_priv")"
meta_header "$o_db" >"$LOG/header-oe.txt"
grep -q '^-- version = ' "$LOG/header-oe.txt" || gagal "header dump OE tanpa blok metadata versi: $(cat "$LOG/header-oe.txt")"
frappe_ver="$(sed -n 's/^-- version = //p' "$LOG/header-oe.txt")"

# --- 2. Oracle -> Karat ---------------------------------------------------------------------------------------------
langkah "2. oracle -> Karat: karat restore ke $DB_K || bench restore ke $DB_O"
siapkan_dir_oe "$SITE_O"
rel() { printf '%s/sites/%s\n' "$BENCH" "${1#"$OEW/sites/"}"; }
"$KARAT" --sites "$KS" --site "$SITE_K" --verbose restore "$o_db" --with-public-files "$o_pub" \
  --with-private-files "$o_priv" --db-root-password "$ROOT_PW" </dev/null >"$LOG/karat-restore.log" 2>&1 &
pk=$!
sb exec bench --site "$SITE_O" --verbose restore "$(rel "$o_db")" --with-public-files "$(rel "$o_pub")" \
  --with-private-files "$(rel "$o_priv")" --db-root-username root --db-root-password "$ROOT_PW" \
  </dev/null >"$LOG/oe-restore-1.log" 2>&1 &
po=$!
rk=0
ro=0
wait "$pk" || rk=$?
wait "$po" || ro=$?
[ "$rk" = 0 ] || { echo "GAGAL: karat restore rc=$rk"; tail -n 20 "$LOG/karat-restore.log"; exit 1; }
[ "$ro" = 0 ] || { echo "GAGAL: bench restore OE rc=$ro"; tail -n 20 "$LOG/oe-restore-1.log"; exit 1; }
grep -q "^Site $SITE_K has been restored with files$" "$LOG/karat-restore.log" ||
  gagal "keluaran karat restore tanpa 'Site $SITE_K has been restored with files'"
grep -q "Site $SITE_O has been restored with files" "$LOG/oe-restore-1.log" ||
  gagal "keluaran bench restore tanpa 'Site $SITE_O has been restored with files'"
if grep -q '\[y/N\]' "$LOG/oe-restore-1.log" "$LOG/karat-restore.log"; then gagal "restore menampilkan prompt"; fi
sama_isi oracle-karat "$DB_O" "$DB_K"
skema_dbdiff oracle-karat "$DB_O" "$DB_K"
files_manifest "$KS/$SITE_K" >"$LOG/files-karat-1.txt"
manifest_oe "$SITE_O" >"$LOG/files-oe-1.txt"
if diff -u fixtures/files-v4.sha256 "$LOG/files-karat-1.txt" && diff -u "$LOG/files-karat-1.txt" "$LOG/files-oe-1.txt"; then
  echo "berkas: manifest Karat = OE = fixtures/files-v4.sha256 ($(wc -l <"$LOG/files-karat-1.txt") berkas)"
else
  gagal "berkas: manifest Karat/OE/fixture berbeda"
fi
checksums "$DB_K" >"$LOG/checksum-k-restored.tsv"

langkah "2b. karat serve atas $DB_K: login, getdoc Custom Field, get_password, token, berkas privat"
cat >"$A5W/a5_http.py" <<'PY'
# Klien HTTP acceptance 5 (stdlib saja). `read`: pemeriksaan layanan baca Karat (dan get_password dibandingkan dengan
# OE); `write`: tulisan Karat arah Karat -> oracle, ringkasannya (JSON) ke stdout.
import hashlib
import json
import sys
import urllib.error
import urllib.parse
import urllib.request
import uuid


class Site:
    def __init__(self, base, host):
        self.base, self.host, self.sid = base, host, None

    def req(self, method, path, form=None, body=None, ctype=None, headers=None):
        h = {"Host": self.host, "Accept": "application/json"}
        if self.sid:
            h["Cookie"] = f"sid={self.sid}"
        h.update(headers or {})
        if form is not None:
            body = urllib.parse.urlencode(form).encode()
            ctype = "application/x-www-form-urlencoded"
        if ctype:
            h["Content-Type"] = ctype
        r = urllib.request.Request(self.base + path.replace(" ", "%20"), data=body, method=method, headers=h)
        try:
            with urllib.request.urlopen(r, timeout=120) as resp:
                status, data, hdrs = resp.status, resp.read(), resp.headers
        except urllib.error.HTTPError as e:
            status, data, hdrs = e.code, e.read(), e.headers
        for c in hdrs.get_all("Set-Cookie") or []:
            if c.startswith("sid="):
                self.sid = c.split(";", 1)[0][4:]
        return status, data

    def json(self, method, path, want=200, **kw):
        status, data = self.req(method, path, **kw)
        if status != want:
            raise SystemExit(f"GAGAL: {method} {path}: status {status} (harap {want}): {data[:600]!r}")
        return json.loads(data) if data else {}

    def login(self, usr, pwd):
        self.sid = None
        out = self.json("POST", "/api/method/login", form={"usr": usr, "pwd": pwd})
        if not self.sid or self.sid == "Guest":
            raise SystemExit(f"GAGAL: login {usr}: tanpa cookie sid ({out})")
        return out


def q(params):
    return "?" + urllib.parse.urlencode(params)


def cmd_read(kurl, ourl, fixture_sha):
    k, o = Site(kurl, "karat.localhost"), Site(ourl, "oracle.localhost")
    print("login Administrator (password lama):", k.login("Administrator", "admin").get("message"))
    o.login("Administrator", "admin")
    doc = k.json("GET", "/api/method/frappe.desk.form.load.getdoc" + q({"doctype": "KT Customized",
                                                                       "name": "kt5-customized-1"}))["docs"][0]
    miss = [f for f in ("custom_note", "custom_score", "custom_grade") if f not in doc]
    if doc.get("name") != "kt5-customized-1" or miss:
        raise SystemExit(f"GAGAL: getdoc KT Customized kt5-customized-1 tanpa field kustom {miss}: {doc}")
    print("getdoc kt5-customized-1: custom_note =", json.dumps(doc["custom_note"]), "custom_score =",
          doc["custom_score"], "custom_grade =", json.dumps(doc["custom_grade"]))
    path = "/api/method/frappe.client.get_password" + q({"doctype": "KT Types", "name": "ktt-001",
                                                         "fieldname": "password"})
    kp, op = k.json("GET", path)["message"], o.json("GET", path)["message"]
    if not kp or kp != op:
        raise SystemExit(f"GAGAL: get_password KT Types ktt-001: Karat {kp!r}, OE {op!r}")
    print("get_password KT Types ktt-001: sama dengan OE (", len(kp), "karakter )")
    t = Site(kurl, "karat.localhost")
    who = t.json("GET", "/api/method/frappe.auth.get_logged_user",
                 headers={"Authorization": "token ktlimitedkey001:ktlimitedsec001"})["message"]
    if who != "user_limited@example.com":
        raise SystemExit(f"GAGAL: token user_limited: {who!r}")
    print("token user_limited: get_logged_user =", who)
    status, data = k.req("GET", "/private/files/kt4-private.txt")
    sha = hashlib.sha256(data).hexdigest()
    if status != 200 or sha != fixture_sha:
        raise SystemExit(f"GAGAL: /private/files/kt4-private.txt status {status} sha256 {sha} (harap {fixture_sha})")
    print("unduh /private/files/kt4-private.txt: sha256 cocok fixtures/files-v4.sha256")


def cmd_write(kurl, uniq):
    k = Site(kurl, "karat.localhost")
    k.login("Administrator", "admin")
    origin = {"Origin": "http://karat.localhost"}
    fetched = k.json("POST", "/api/method/run_doc_method", headers=origin, form={
        "method": "fetch_to_customize",
        "docs": json.dumps({"name": "Customize Form", "doctype": "Customize Form", "__unsaved": 1,
                            "doc_type": "KT Customize"})})
    cf = fetched["docs"][0]
    label = f"A5 Catatan {uniq}"
    fieldname = "custom_" + label.lower().replace(" ", "_")
    cf["fields"].append({"doctype": "Customize Form Field", "__islocal": 1, "__unsaved": 1, "fieldtype": "Data",
                         "label": label, "is_custom_field": 1, "parent": "Customize Form", "parentfield": "fields",
                         "parenttype": "Customize Form", "idx": len(cf["fields"]) + 1})
    cf["__unsaved"] = 1
    k.json("POST", "/api/method/run_doc_method", headers=origin,
           form={"method": "save_customization", "docs": json.dumps(cf)})
    cfield = k.json("GET", "/api/resource/Custom Field/" + urllib.parse.quote(f"KT Customize-{fieldname}"))["data"]
    print("save_customization: Custom Field", cfield["name"], cfield["fieldtype"])
    value = f"nilai a5 {uniq}"
    d = k.json("POST", "/api/resource/KT Customize", headers=origin,
               body=json.dumps({"title": f"a5-{uniq}", fieldname: value}).encode(), ctype="application/json")["data"]
    got = k.json("GET", "/api/method/frappe.desk.form.load.getdoc" + q({"doctype": "KT Customize",
                                                                       "name": d["name"]}))["docs"][0]
    if got.get(fieldname) != value:
        raise SystemExit(f"GAGAL: getdoc KT Customize {d['name']}: {fieldname} = {got.get(fieldname)!r}")
    print("dokumen hash KT Customize", d["name"], fieldname, "=", json.dumps(value))
    email, pwd = f"a5-{uniq}@example.com", "Karat#Test1"
    u = k.json("POST", "/api/resource/User", headers=origin, ctype="application/json", body=json.dumps({
        "email": email, "first_name": f"A5 {uniq}", "new_password": pwd, "send_welcome_email": 0}).encode())["data"]
    nu = Site(kurl, "karat.localhost")
    nu.login(email, pwd)
    who = nu.json("GET", "/api/method/frappe.auth.get_logged_user")["message"]
    if who != email:
        raise SystemExit(f"GAGAL: login User baru: {who!r}")
    print("User", u["name"], "ber-password: login lulus")
    content = f"berkas acceptance 5 {uniq}\n".encode()
    fname = f"a5-{uniq}.txt"
    boundary = uuid.uuid4().hex
    parts = []
    for key, val in (("is_private", "1"), ("folder", "Home"), ("doctype", "KT Customize"), ("docname", d["name"])):
        parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="{key}"\r\n\r\n{val}\r\n'.encode())
    parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{fname}"\r\n'
                 f"Content-Type: text/plain\r\n\r\n".encode() + content + b"\r\n")
    parts.append(f"--{boundary}--\r\n".encode())
    f = k.json("POST", "/api/method/upload_file", headers=origin, body=b"".join(parts),
               ctype=f"multipart/form-data; boundary={boundary}")["message"]
    status, data = k.req("GET", f["file_url"])
    if status != 200 or data != content:
        raise SystemExit(f"GAGAL: unduh {f['file_url']}: status {status}")
    print("unggah", f["name"], f["file_url"], "(privat, terlampir)")
    json.dump({"docs": [["KT Customize", d["name"]], ["Custom Field", cfield["name"]], ["User", u["name"]],
                        ["File", f["name"]]],
               "doctype": "KT Customize", "field": fieldname, "value": value, "name": d["name"],
               "user": u["name"], "password": pwd,
               "file": {"name": f["name"], "url": f["file_url"], "sha256": hashlib.sha256(content).hexdigest()}},
              open(sys.argv[4], "w"), indent=1)


if __name__ == "__main__":
    if sys.argv[1] == "read":
        cmd_read(sys.argv[2], sys.argv[3], sys.argv[4])
    else:
        cmd_write(sys.argv[2], sys.argv[3])
PY
flush_karat_redis "$DB_K" >/dev/null
export KARAT_DB_MAX_CONNECTIONS=4
start_karat "127.0.0.1:$KPORT" "$KS" "$LOG/karat-serve.log" >/dev/null
wait_ping "http://127.0.0.1:$KPORT" "$SITE_K" || { tail -n 20 "$LOG/karat-serve.log"; exit 1; }
priv_sha="$(awk '$2 == "private/files/kt4-private.txt" { print $1 }' fixtures/files-v4.sha256)"
python3 -I "$A5W/a5_http.py" read "http://127.0.0.1:$KPORT" "http://127.0.0.1:$OE_HTTP" "$priv_sha" ||
  gagal "pemeriksaan layanan baca Karat atas $DB_K"

# --- 3. Karat menulis -----------------------------------------------------------------------------------------------
uniq="$(date +%s)$$"
uniq="${uniq: -8}"
langkah "3. Karat menulis (save_customization, dokumen hash, User ber-password, unggah berkas), a5-$uniq"
python3 -I "$A5W/a5_http.py" write "http://127.0.0.1:$KPORT" "$uniq" "$OEW/sites/a5_written.json" ||
  { echo "GAGAL: tulisan Karat"; tail -n 20 "$LOG/karat-serve.log"; exit 1; }
stop_karat
m1="$(grep -c 'Karat M1:' "$LOG/karat-serve.log" || true)"
[ "$m1" = 0 ] || gagal "H5: $m1 baris 'Karat M1:' di log karat serve ($LOG/karat-serve.log)"
checksums "$DB_K" >"$LOG/checksum-k-written.tsv"
python3 -I - "$LOG/checksum-k-restored.tsv" "$LOG/checksum-k-written.tsv" >"$OEW/sites/a5_doctypes.txt" <<'PY'
import sys
def load(p):
    out = {}
    for line in open(p, encoding="utf-8"):
        parts = line.rstrip("\n").split("\t")
        if len(parts) >= 2:
            out[parts[0]] = parts[1]
    return out
a, b = load(sys.argv[1]), load(sys.argv[2])
for t in sorted(set(a) | set(b)):
    if a.get(t) != b.get(t):
        print(t[3:] if t.startswith("tab") else t)
PY
echo "tabel diubah Karat: $(paste -sd' ' "$OEW/sites/a5_doctypes.txt")"

# --- 4. Karat -> oracle ---------------------------------------------------------------------------------------------
langkah "4. Karat -> oracle: karat backup --with-files, bench backup atas $DB_K, bench restore ke $DB_O || $DB_B"
kbk="$OEW/sites/kbk"
mkdir -p "$kbk"
"$KARAT" --sites "$KS" --site "$SITE_K" backup --with-files --backup-path "$kbk" </dev/null >"$LOG/karat-backup.log" 2>&1 ||
  { echo "GAGAL: karat backup"; tail -n 20 "$LOG/karat-backup.log"; exit 1; }
chmod -R a+rwX "$kbk"
k_db="$(newest "$kbk" '*-database.sql.gz')" || { echo "GAGAL: dump Karat tidak ada di $kbk"; exit 1; }
k_pub="$(newest "$kbk" '*-files.tar' '*-private-files.tar')"
k_priv="$(newest "$kbk" '*-private-files.tar')"
echo "backup Karat: $(basename "$k_db"), $(basename "$k_pub"), $(basename "$k_priv")"
site_oe a5k.localhost "$DB_K" "$k_pass"
mkdir -p "$OEW/sites/obk2"
chmod a+rwX "$OEW/sites/obk2"
sb exec bench --site a5k.localhost backup --backup-path "$BENCH/sites/obk2" </dev/null >"$LOG/oe-backup-a5k.log" 2>&1 ||
  { echo "GAGAL: bench backup atas $DB_K"; tail -n 20 "$LOG/oe-backup-a5k.log"; exit 1; }
sb exec sh -c 'find sites/obk2 -mindepth 1 -user "$(id -u)" -exec chmod a+rX {} +' </dev/null
b_db="$(newest "$OEW/sites/obk2" '*-database.sql.gz')" || { echo "GAGAL: dump bench atas $DB_K tidak ada"; exit 1; }
meta_header "$k_db" >"$LOG/header-karat.txt"
meta_header "$b_db" >"$LOG/header-bench-a5k.txt"
if diff -u "$LOG/header-oe.txt" "$LOG/header-karat.txt" && diff -u "$LOG/header-oe.txt" "$LOG/header-bench-a5k.txt"; then
  echo "header metadata dump Karat = bench = OE (version = $frappe_ver)"
else
  gagal "header metadata dump berbeda"
fi
site_oe a5b.localhost "$DB_B" "$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
siapkan_dir_oe "$SITE_O"
sb exec bench --site "$SITE_O" --verbose restore "$(rel "$k_db")" --with-public-files "$(rel "$k_pub")" \
  --with-private-files "$(rel "$k_priv")" --db-root-username root --db-root-password "$ROOT_PW" \
  </dev/null >"$LOG/oe-restore-karat.log" 2>&1 &
pa=$!
sb exec bench --site a5b.localhost --verbose restore "$(rel "$b_db")" --db-root-username root \
  --db-root-password "$ROOT_PW" </dev/null >"$LOG/oe-restore-bench.log" 2>&1 &
pb=$!
ra=0
rb=0
wait "$pa" || ra=$?
wait "$pb" || rb=$?
[ "$ra" = 0 ] || { echo "GAGAL: bench restore backup Karat rc=$ra"; tail -n 20 "$LOG/oe-restore-karat.log"; exit 1; }
[ "$rb" = 0 ] || { echo "GAGAL: bench restore backup bench rc=$rb"; tail -n 20 "$LOG/oe-restore-bench.log"; exit 1; }
grep -q "Site $SITE_O has been restored with files" "$LOG/oe-restore-karat.log" ||
  gagal "bench restore backup Karat tanpa 'Site $SITE_O has been restored with files'"
if grep -q '\[y/N\]' "$LOG/oe-restore-karat.log" "$LOG/oe-restore-bench.log"; then gagal "bench restore menampilkan prompt"; fi
sama_isi karat-bench "$DB_O" "$DB_B"
sama_isi karat-sumber "$DB_K" "$DB_O"
skema_dbdiff karat-bench "$DB_B" "$DB_O"
files_manifest "$KS/$SITE_K" >"$LOG/files-karat-2.txt"
manifest_oe "$SITE_O" >"$LOG/files-oe-2.txt"
if diff -u "$LOG/files-karat-2.txt" "$LOG/files-oe-2.txt" &&
  grep -q "  private/files/a5-$uniq.txt\$" "$LOG/files-oe-2.txt"; then
  echo "berkas: manifest Karat = OE sesudah restore ($(wc -l <"$LOG/files-oe-2.txt") berkas, termasuk a5-$uniq.txt)"
else
  gagal "berkas: manifest Karat/OE sesudah restore berbeda atau tanpa berkas unggahan"
fi

langkah "4b. bench migrate atas $DB_O (restore backup Karat): tanpa perubahan skema; get_doc"
"$DIFFTEST" schema --admin-db "$ADMIN_URL/$DB_O" --db "$DB_O" --out "$LOG/schema-o-before.tsv"
sb exec bench --site "$SITE_O" migrate </dev/null >"$LOG/oe-migrate.log" 2>&1 ||
  { echo "GAGAL: bench migrate"; tail -n 30 "$LOG/oe-migrate.log"; exit 1; }
"$DIFFTEST" schema --admin-db "$ADMIN_URL/$DB_O" --db "$DB_O" --out "$LOG/schema-o-after.tsv"
if diff -u "$LOG/schema-o-before.tsv" "$LOG/schema-o-after.tsv" >"$LOG/schema-migrate.diff"; then
  echo "skema $DB_O sebelum = sesudah bench migrate ($(wc -l <"$LOG/schema-o-after.tsv") baris)"
else
  gagal "skema berubah oleh bench migrate ($LOG/schema-migrate.diff):"
  head -n 30 "$LOG/schema-migrate.diff"
fi
cat >"$OEW/sites/a5_check.py" <<'PY'
# get_doc + as_dict() setiap dokumen DocType yang tabelnya diubah Karat (logika rt_check.py scripts/roundtrip.sh,
# suite.md 2.6 langkah 7; baris anak berinduk bukan DocType dilewati dan dicatat `skipped`), ditambah dokumen tulisan Karat, check_password User baru, isi berkas unggahan, dan field
# kustom di meta. Transaksi di-rollback.
import hashlib
import json
import sys

import frappe
from frappe.utils.password import check_password

SITES = "/home/frappe/frappe-bench/sites"
CAP = 5000
frappe.init(site=sys.argv[1], sites_path=SITES)
frappe.connect()
bad, skipped, checked = [], [], 0
try:
    wanted = [l.strip() for l in open(f"{SITES}/a5_doctypes.txt", encoding="utf-8") if l.strip()]
    w = json.load(open(f"{SITES}/a5_written.json", encoding="utf-8"))
    targets = {}
    for dt in wanted:
        if dt == "Singles":
            for s in frappe.db.sql_list("select distinct doctype from `tabSingles`"):
                if frappe.db.exists("DocType", s):
                    targets.setdefault(s, set()).add(s)
            continue
        if not frappe.db.exists("DocType", dt):
            skipped.append(dt)
            continue
        meta = frappe.get_meta(dt)
        if meta.issingle:
            targets.setdefault(dt, set()).add(dt)
        elif meta.istable:
            for parenttype, parent in frappe.db.sql(f"select distinct parenttype, parent from `tab{dt}`"):
                if not (parenttype and parent):
                    continue
                # Baris anak yang induknya bukan DocType, mis. DefaultValue `parenttype = '__default'`
                # (frappe/defaults.py: set_default; ditulis Frappe sendiri untuk default user/global): tidak ada
                # dokumen induk untuk get_doc.
                if not frappe.db.exists("DocType", parenttype):
                    if f"{dt}:{parenttype}" not in skipped:
                        skipped.append(f"{dt}:{parenttype}")
                    continue
                targets.setdefault(parenttype, set()).add(parent)
        else:
            for name in frappe.db.sql_list(f"select name from `tab{dt}` limit {CAP}"):
                targets.setdefault(dt, set()).add(name)
    for dt, name in w["docs"]:
        targets.setdefault(dt, set()).add(name)
    for dt in sorted(targets):
        for name in sorted(targets[dt], key=str):
            try:
                d = frappe.get_doc(dt, name)
                d.as_dict()
                if dt in ("Version", "Deleted Document") and d.data:
                    json.loads(d.data)
                checked += 1
            except Exception as e:  # noqa: BLE001 - semua kegagalan dilaporkan
                bad.append([dt, str(name), repr(e)[:300]])
    extra = []
    try:
        check_password(w["user"], w["password"])
        extra.append("check_password " + w["user"])
    except Exception as e:  # noqa: BLE001
        bad.append(["User", w["user"], "check_password: " + repr(e)[:300]])
    if not frappe.get_meta(w["doctype"]).has_field(w["field"]):
        bad.append([w["doctype"], w["field"], "field kustom tidak ada di meta"])
    elif frappe.db.get_value(w["doctype"], w["name"], w["field"]) != w["value"]:
        bad.append([w["doctype"], w["name"], "nilai field kustom berbeda"])
    else:
        extra.append(f"meta + nilai {w['field']}")
    f = frappe.get_doc("File", w["file"]["name"])
    with open(f.get_full_path(), "rb") as fh:
        sha = hashlib.sha256(fh.read()).hexdigest()
    if sha != w["file"]["sha256"] or f.file_url != w["file"]["url"] or not f.is_private:
        bad.append(["File", f.name, f"isi/url/is_private berbeda: {sha} {f.file_url} {f.is_private}"])
    else:
        extra.append("berkas " + f.file_url)
finally:
    frappe.db.rollback()
    frappe.destroy()
print(json.dumps({"checked": checked, "bad": bad, "skipped": skipped, "extra": extra}, default=str))
sys.exit(1 if bad else 0)
PY
chmod a+rw "$OEW/sites/a5_check.py" "$OEW/sites/a5_doctypes.txt" "$OEW/sites/a5_written.json"
if sb exec bash -c "cd sites && $BENCH/env/bin/python a5_check.py $SITE_O" </dev/null >"$LOG/oe-get_doc.log" 2>&1; then
  echo "get_doc: $(tail -n 1 "$LOG/oe-get_doc.log")"
else
  gagal "get_doc: $(tail -n 5 "$LOG/oe-get_doc.log")"
fi

# --- 5. Uji negatif -------------------------------------------------------------------------------------------------
langkah "5. uji negatif: partial, header versi lebih tinggi, tanpa __Auth (karat restore -> $DB_K, bench restore -> $DB_B)"
neg="$OEW/sites/neg"
mkdir -p "$neg"
"$KARAT" --sites "$KS" --site "$SITE_K" backup --include ToDo --backup-path "$neg" </dev/null >"$LOG/karat-backup-partial.log" 2>&1 ||
  { echo "GAGAL: karat backup partial"; tail -n 20 "$LOG/karat-backup-partial.log"; exit 1; }
n_partial="$(newest "$neg" '*-partial-database.sql.gz')" || { echo "GAGAL: dump partial tidak ada"; exit 1; }
zcat "$k_db" | sed '1,12s/^-- version = .*/-- version = 16.99.0/' | gzip >"$neg/a5-versi.sql.gz"
printf -- '-- dump tanpa tabel auth\nSELECT 1;\n' | gzip >"$neg/a5-noauth.sql.gz"
chmod -R a+rwX "$neg"
checksums "$DB_K" >"$LOG/checksum-k-neg-before.tsv"
checksums "$DB_B" >"$LOG/checksum-b-neg-before.tsv"
negatif() {
  local label="$1" file="$2" want="$3" rc
  rc=0
  "$KARAT" --sites "$KS" --site "$SITE_K" restore "$file" --db-root-password "$ROOT_PW" </dev/null \
    >"$LOG/neg-$label-karat.log" 2>&1 || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$LOG/neg-$label-karat.log"; then
    echo "negatif $label: karat restore exit 1, '$want'"
  else
    gagal "negatif $label: karat restore rc=$rc: $(tail -n 3 "$LOG/neg-$label-karat.log" | tr '\n' ' ')"
  fi
  rc=0
  # stdin ditutup DI DALAM container: `negatif versi` berhenti di `click.confirm` "Do you want to continue anyway?
  # [y/N]" (`frappe/commands/site.py: restore`, backup lebih baru) dan mengandalkan EOF. `docker exec -i` (`cmd_exec`)
  # kadang tidak meneruskan EOF `</dev/null` host (Docker 29.10.2, gladi ulang G4 R3 `20261220T015018Z`: macet 45
  # menit sampai klien docker dihentikan, lalu `noauth` gagal oleh kunci `site_restore` restore yang masih menunggu).
  sb exec sh -c 'exec "$@" </dev/null' sh \
    bench --site a5b.localhost restore "$(rel "$file")" --db-root-username root --db-root-password "$ROOT_PW" \
    </dev/null >"$LOG/neg-$label-bench.log" 2>&1 || rc=$?
  if [ "$rc" = 1 ] && grep -qF "$want" "$LOG/neg-$label-bench.log"; then
    echo "negatif $label: bench restore exit 1, '$want'"
  else
    gagal "negatif $label: bench restore rc=$rc: $(tail -n 3 "$LOG/neg-$label-bench.log" | tr '\n' ' ')"
  fi
}
negatif partial "$n_partial" "Partial Backup file detected. You cannot use a partial file to restore a Frappe site."
negatif versi "$neg/a5-versi.sql.gz" "Your site is currently on Frappe $frappe_ver and your backup is 16.99.0."
negatif noauth "$neg/a5-noauth.sql.gz" "Table \`__Auth\` not found in file."
if diff -q "$LOG/checksum-k-neg-before.tsv" <(checksums "$DB_K") >/dev/null &&
  diff -q "$LOG/checksum-b-neg-before.tsv" <(checksums "$DB_B") >/dev/null; then
  echo "negatif: $DB_K dan $DB_B tidak berubah (CHECKSUM)"
else
  gagal "negatif: DB tujuan berubah oleh restore yang ditolak"
fi

dur=$((SECONDS - t_start))
if [ "$fail" = 0 ]; then
  langkah "acceptance 5: LULUS ($dur dtk)"
  printf 'acceptance:5\tok\t%s dtk, dua arah, %s tabel, negatif 3x2\n' "$dur" "$(wc -l <"$LOG/checksum-k-restored.tsv")"
else
  langkah "acceptance 5: GAGAL ($dur dtk, log $LOG)"
  printf 'acceptance:5\tGAGAL\t%s dtk, log %s\n' "$dur" "$LOG"
fi
exit "$fail"
