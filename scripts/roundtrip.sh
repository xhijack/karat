#!/usr/bin/env bash
# Uji bolak-balik (H10, docs/m3/plan.md M3-D13 butir 4, docs/m3/suite.md 2.6): DB hasil tulisan Karat lolos
# `bench migrate` oracle tanpa perubahan skema, dan setiap dokumen DocType yang tabelnya berubah terbaca `get_doc`.
#
#   scripts/roundtrip.sh <db> [--copy]
#
# <db>    DB Karat di MariaDB oracle (127.0.0.1:3320), mis. karat_difftest setelah suite write/ dan uji paralel.
# --copy  migrate salinan `<db>_rt<pid>` (dibuang sesudahnya), bukan DB aslinya. Tanpa --copy DB asli ikut dimigrate
#         (run CI berikutnya memulihkannya lagi), jadi tidak boleh ada koneksi lain ke DB itu: `bench migrate`
#         memanggil `kill_idle_connections` (koneksi tidur > 30 detik ke DB yang sama). Hentikan Karat dulu.
#
# Langkah:
#  1. skema `information_schema` (TABLES, COLUMNS, STATISTICS) DB sumber dibandingkan dengan DB pristine
#     (DIFFTEST_PRISTINE_DB, bawaan karat_pristine, disiapkan ensure_pristine_db): Karat M3 tidak menjalankan DDL;
#  2. tabel yang berubah dari pristine (CHECKSUM TABLE) menentukan DocType yang dicek;
#  3. Redis sementara `<tag>-redis` (image redis:7.2, 127.0.0.1:<port bebas 16380-16399>, --rm). Container ini
#     berhenti sendiri saat file penjaga dihapus trap (atau setelah 30 menit), lalu terhapus oleh --rm;
#  4. satu container `<tag>-migrate` (--rm) dari image oracle (oracle/image.sh) dengan direktori sites sementara
#     (apps.txt, common_site_config.json, site rt.localhost beserta logs/locks/files): `bench --site rt.localhost
#     migrate`, lalu skrip Python `get_doc` + `as_dict()` (Version dan Deleted Document juga `json.loads(data)`;
#     child dibaca lewat induk; transaksi di-rollback), lalu `chmod -R a+rwX sites` supaya host bisa menghapusnya;
#  5. skema sesudah migrate dibandingkan dengan sebelum. Isi data sesudah migrate tidak dibandingkan (migrate menulis
#     ulang Workspace, Has Role, Tag, dsb. dengan nama hash baru).
#
# Jaringan: `--network host` (DB lewat port terbitan 127.0.0.1:3320), bukan jaringan compose oracle; oracle hidup,
# volume sites-nya, worker, dan Redis-nya tidak disentuh. ROUNDTRIP_NETWORK=compose memakai jaringan
# karat-oracle_default seperti pilot (db:3306).
#
# Env:
#   ROUNDTRIP_STAGE     sisipan nama container (mis. S04 -> karat-rt-S04-<pid>); bawaan karat-rt-<pid>
#   ROUNDTRIP_LOG_DIR   direktori log (bawaan target/roundtrip/<waktu>); log utama roundtrip.log
#   ROUNDTRIP_SITES     direktori sites Karat untuk kredensial DB dan encryption_key (bawaan: dicari di var/sites-*)
#   ROUNDTRIP_IMAGE     image oracle (bawaan oracle/image.sh)
#   ROUNDTRIP_TIMEOUT   batas detik migrate (bawaan 900)
# Exit 0 = lulus, 1 = skema berbeda / migrate gagal / get_doc gagal, 2 = salah pakai atau prasyarat tidak ada.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

usage() { sed -n '4,5p' "$0" >&2; exit 2; }
[ $# -ge 1 ] || usage
src="$1"
copy=0
case "${2:-}" in
  '') ;;
  --copy) copy=1 ;;
  *) usage ;;
esac
_check_db_name "$src" || exit 2
oracle_running || { echo "roundtrip: oracle belum jalan (MariaDB oracle dibutuhkan): make oracle-up" >&2; exit 2; }

pristine="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
image="${ROUNDTRIP_IMAGE:-$ORACLE_IMAGE}"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
logdir="${ROUNDTRIP_LOG_DIR:-target/roundtrip/$stamp}"
mkdir -p "$logdir"
log="$logdir/roundtrip.log"
tag="karat-rt-${ROUNDTRIP_STAGE:+$ROUNDTRIP_STAGE-}$$"
site=rt.localhost
work="$(mktemp -d "${TMPDIR:-/tmp}/karat-rt.XXXXXX")"
target="$src"
[ "$copy" = 1 ] && target="${src}_rt$$"
exec > >(tee -a "$log") 2>&1

cleanup() {
  local rc=$?
  # Redis sementara berhenti sendiri saat penjaga hilang; --rm menghapus container-nya.
  rm -f "$work/ctl/alive"
  if [ "$copy" = 1 ] && [ "$target" != "$src" ]; then
    _mariadb_root -e "DROP DATABASE IF EXISTS \`$target\`;" || true
  fi
  rm -rf "$work" 2>/dev/null || echo "roundtrip: $work tidak bisa dihapus (file milik container?)" >&2
  exit "$rc"
}
trap cleanup EXIT

db_exists() {
  [ "$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '$1'")" = 1 ]
}

# schema_dump DB: skema terurut tanpa nama DB (TABLES, COLUMNS, STATISTICS; suite.md 2.6 langkah 2).
schema_dump() {
  _mariadb_root -N -B -e "
    SELECT 'T', TABLE_NAME, TABLE_TYPE, IFNULL(ENGINE, ''), IFNULL(ROW_FORMAT, ''), IFNULL(TABLE_COLLATION, ''),
           IFNULL(CREATE_OPTIONS, ''), TABLE_COMMENT
      FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME;
    SELECT 'C', TABLE_NAME, ORDINAL_POSITION, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, IFNULL(COLUMN_DEFAULT, '<NULL>'),
           IFNULL(CHARACTER_SET_NAME, ''), IFNULL(COLLATION_NAME, ''), COLUMN_KEY, EXTRA, COLUMN_COMMENT
      FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME, ORDINAL_POSITION;
    SELECT 'I', TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX, COLUMN_NAME, NON_UNIQUE, IFNULL(SUB_PART, ''), INDEX_TYPE
      FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = '$1' ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX;"
}

# checksums DB: `<tabel>\t<checksum>` semua BASE TABLE dan SEQUENCE, terurut.
checksums() {
  local list
  list="$(_mariadb_root -N -B -e "SELECT CONCAT('\`', TABLE_SCHEMA, '\`.\`', TABLE_NAME, '\`')
    FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE IN ('BASE TABLE', 'SEQUENCE')
    ORDER BY TABLE_NAME" | paste -sd, -)"
  [ -n "$list" ] || return 0
  _mariadb_root -N -B -e "CHECKSUM TABLE $list" | sed "s/^$1\\.//" | sort
}

# site_json KEY: nilai string dari site_config.json Karat yang db_name-nya = $src (kosong bila tidak ada).
sites_dir="${ROUNDTRIP_SITES:-}"
if [ -z "$sites_dir" ]; then
  for d in var/sites-* var/sites; do
    f="$d/karat.localhost/site_config.json"
    [ -f "$f" ] && python3 -I -c 'import json,sys; sys.exit(json.load(open(sys.argv[1])).get("db_name") != sys.argv[2])' \
      "$f" "$src" && { sites_dir="$d"; break; }
  done
fi
site_json() {
  [ -n "$sites_dir" ] || return 0
  python3 -I -c 'import json,sys
c={}
for p in sys.argv[1:3]:
    try: c.update(json.load(open(p)))
    except OSError: pass
v=c.get(sys.argv[3]); print(v if isinstance(v,str) else "")' \
    "$sites_dir/common_site_config.json" "$sites_dir/karat.localhost/site_config.json" "$1"
}

echo "roundtrip $src$([ "$copy" = 1 ] && echo " (salinan $target)") image $image, log $log"
db_exists "$src" || { echo "roundtrip: DB $src tidak ada" >&2; exit 2; }
ensure_pristine_db "$pristine" || exit 2

if [ "$copy" = 0 ]; then
  others="$(_mariadb_root -N -B -e "SELECT COUNT(*) FROM information_schema.PROCESSLIST
    WHERE DB = '$src' AND ID <> CONNECTION_ID()")"
  if [ "$others" != 0 ]; then
    echo "roundtrip: $others koneksi lain ke $src (Karat masih jalan?); hentikan dulu atau pakai --copy" >&2
    exit 2
  fi
fi

mkdir -p "$work/ctl" "$work/sites/$site"/{logs,locks,private/files,public/files}
schema_dump "$src" >"$logdir/schema-before.tsv"
schema_dump "$pristine" >"$logdir/schema-pristine.tsv"
fail=0
if ! diff -u "$logdir/schema-pristine.tsv" "$logdir/schema-before.tsv" >"$logdir/schema-pristine.diff"; then
  echo "GAGAL: skema $src berbeda dari pristine $pristine (Karat menjalankan DDL?):"
  head -n 40 "$logdir/schema-pristine.diff"
  fail=1
fi
checksums "$pristine" >"$logdir/checksum-pristine.tsv"
checksums "$src" >"$logdir/checksum-src.tsv"
# Tabel berubah: checksum beda atau hanya ada di salah satu; DocType = nama tabel tanpa awalan `tab`.
python3 -I - "$logdir/checksum-pristine.tsv" "$logdir/checksum-src.tsv" >"$work/sites/rt_doctypes.txt" <<'PY'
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
echo "tabel berubah dari pristine: $(wc -l <"$work/sites/rt_doctypes.txt")"
cp "$work/sites/rt_doctypes.txt" "$logdir/changed.txt"

if [ "$copy" = 1 ]; then
  echo "salin $src -> $target"
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$target\`;
    CREATE DATABASE \`$target\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
  "${compose[@]}" exec -T db mariadb-dump -uroot -p"$ORACLE_DB_ROOT_PASSWORD" --single-transaction \
    --skip-lock-tables "$src" | _mariadb_root "$target"
fi

# Kredensial DB: user site Karat untuk DB asli; root untuk salinan (tidak punya user sendiri).
db_user="$(site_json db_user)"
db_password="$(site_json db_password)"
if [ "$copy" = 1 ] || [ -z "$db_user" ]; then
  db_user=root
  db_password="$ORACLE_DB_ROOT_PASSWORD"
fi
enc_key="$(site_json encryption_key)"
if [ -z "$enc_key" ]; then
  enc_key="$("${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
    python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("encryption_key", ""))')"
fi

network=(--network host)
db_host=127.0.0.1
db_port="$ORACLE_DB_PORT"
rhost=127.0.0.1
rbind=127.0.0.1
if [ "${ROUNDTRIP_NETWORK:-host}" = compose ]; then
  network=(--network karat-oracle_default)
  db_host=db
  db_port=3306
  rhost="$tag-redis"
  rbind=0.0.0.0
fi
rport=
for p in $(seq 16380 16399); do
  port_in_use "$p" || { rport="$p"; break; }
done
[ -n "$rport" ] || { echo "roundtrip: tidak ada port bebas 16380-16399 untuk Redis sementara" >&2; exit 2; }
[ "${ROUNDTRIP_NETWORK:-host}" = compose ] && rport=6379

printf 'frappe\nkarat_fixtures\n' >"$work/sites/apps.txt"
python3 -I - "$work/sites" "$site" "$db_host" "$db_port" "redis://$rhost:$rport" "$target" "$db_user" \
  "$db_password" "$enc_key" <<'PY'
import json, sys
sites, site, host, port, redis, db, user, pw, key = sys.argv[1:]
common = {"db_host": host, "db_port": int(port), "redis_cache": redis, "redis_queue": redis,
          "redis_socketio": redis, "default_site": site}
conf = {"db_name": db, "db_user": user, "db_password": pw, "db_type": "mariadb", "encryption_key": key}
json.dump(common, open(f"{sites}/common_site_config.json", "w"), indent=1)
json.dump(conf, open(f"{sites}/{site}/site_config.json", "w"), indent=1)
PY
cat >"$work/sites/rt_check.py" <<'PY'
# get_doc setiap dokumen DocType yang tabelnya berubah (suite.md 2.6 langkah 7); transaksi di-rollback.
import json
import sys

import frappe

SITES = "/home/frappe/frappe-bench/sites"
CAP = 5000
frappe.init(site="rt.localhost", sites_path=SITES)
frappe.connect()
bad, skipped, checked = [], [], 0
try:
    wanted = [l.strip() for l in open(f"{SITES}/rt_doctypes.txt", encoding="utf-8") if l.strip()]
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
                if parenttype and parent:
                    targets.setdefault(parenttype, set()).add(parent)
        else:
            for name in frappe.db.sql_list(f"select name from `tab{dt}` limit {CAP}"):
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
finally:
    frappe.db.rollback()
    frappe.destroy()
print(json.dumps({"checked": checked, "bad": bad, "skipped": skipped}, default=str))
sys.exit(1 if bad else 0)
PY
chmod -R a+rwX "$work"
: >"$work/ctl/alive"

echo "Redis sementara $tag-redis ($rhost:$rport)"
docker run -d --rm --name "$tag-redis" "${network[@]}" -v "$work/ctl:/rt:ro" redis:7.2 sh -c \
  "redis-server --bind $rbind --protected-mode no --port $rport --save '' --appendonly no --daemonize yes && \
   i=0; while [ -e /rt/alive ] && [ \$i -lt 1800 ]; do sleep 1; i=\$((i + 1)); done" >/dev/null
for _ in $(seq 1 50); do
  docker exec "$tag-redis" redis-cli -p "$rport" ping 2>/dev/null | grep -q PONG && break
  sleep 0.2
done

echo "bench migrate $site ($target) di $tag-migrate"
start=$SECONDS
mrc=0
docker run --rm --name "$tag-migrate" "${network[@]}" -v "$work/sites:/home/frappe/frappe-bench/sites" \
  --entrypoint bash "$image" -c "
    cd /home/frappe/frappe-bench
    rc=0
    timeout ${ROUNDTRIP_TIMEOUT:-900} bench --site $site migrate || rc=1
    if [ \$rc = 0 ]; then
      echo '--- get_doc'
      (cd sites && timeout 600 /home/frappe/frappe-bench/env/bin/python rt_check.py) || rc=3
    fi
    # File buatan container (uid container) dibuka untuk host; file milik host sudah a+rwX.
    find sites -user \"\$(id -u)\" -exec chmod a+rwX {} +
    exit \$rc" >"$logdir/migrate.log" 2>&1 || mrc=$?
echo "container selesai rc=$mrc ($((SECONDS - start)) dtk, log $logdir/migrate.log)"
grep -E '^\{"checked"' "$logdir/migrate.log" | tail -n 1 >"$logdir/get_doc.json" || true
case "$mrc" in
  0) echo "get_doc: $(cat "$logdir/get_doc.json")" ;;
  3) echo "GAGAL: get_doc: $(cat "$logdir/get_doc.json")"; fail=1 ;;
  *) echo "GAGAL: bench migrate (rc=$mrc):"; tail -n 30 "$logdir/migrate.log"; fail=1 ;;
esac

schema_dump "$target" >"$logdir/schema-after.tsv"
if ! diff -u "$logdir/schema-before.tsv" "$logdir/schema-after.tsv" >"$logdir/schema-migrate.diff"; then
  echo "GAGAL: skema berubah oleh bench migrate:"
  head -n 40 "$logdir/schema-migrate.diff"
  fail=1
else
  echo "skema sebelum = sesudah migrate ($(wc -l <"$logdir/schema-after.tsv") baris)"
fi

if [ "$fail" = 0 ]; then echo "roundtrip $src: LULUS"; else echo "roundtrip $src: GAGAL"; fi
exit "$fail"
