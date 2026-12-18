#!/usr/bin/env bash
# Siapkan lingkungan dev Karat di var/ (di-gitignore), terpisah dari oracle:
#   var/assets/   salinan /assets hasil bench build dari container oracle (tanpa node_modules); disajikan apa adanya
#                 di /assets (nginx.rs), jadi penandanya disimpan di luar: var/.assets-tag dan
#                 var/.assets-node_modules-tag (review G3 B-2: dulu var/assets/.tag dan var/assets/.node_modules
#                 tersaji 200 ke Guest, oracle 404)
#   var/apps/     source app frappe dan karat_fixtures dari container oracle (template www/, templates/,
#                 JS/CSS DocType, page.js, hooks.py). Dibaca Karat di runtime (docs/m1/decisions.md D-3).
#                 reference/ tidak pernah dipakai di runtime.
#   var/sites/    common_site_config.json (+ `redis_cache` Redis Karat) + <site>/site_config.json
#                 (+ `encryption_key` oracle bila ada, untuk mendekripsi `__Auth` snapshot; M2-D19)
#   DB karat_dev  di MariaDB oracle (127.0.0.1:3320), dipulihkan dari fixtures/snapshot.sql.gz; setiap kali
#                 dipulihkan, kunci `<DB>|*` di Redis Karat dikosongkan (M2-D2)
#   <site>/{public,private}/files
#                 berkas site, dikosongkan lalu diisi dari fixtures/files.tar setiap kali DB dipulihkan (H3,
#                 docs/m4/plan.md tahap S2; tanpa tar hanya dikosongkan): `tabFile` snapshot merujuk berkas itu
#
# Karat tidak boleh berbagi database atau Redis dengan oracle (SPEC "Larangan berbagi state"), jadi
# hanya server MariaDB-nya yang dipakai bersama; database-nya terpisah. Redis-nya container `karat-redis`
# (127.0.0.1:6320, scripts/redis/compose.yaml, M2-D1), dinyalakan bila belum jalan.
#
#   scripts/karat-env.sh          buat yang belum ada
#   FORCE=1 scripts/karat-env.sh  pulihkan ulang DB (dan berkas site); aset dan source app hanya disalin ulang bila
#                                 penandanya beda dengan tag oracle atau direktorinya tidak ada (handoff-wave2 bagian
#                                 9 butir 4, K-M5-30 G2-fix-c: dulu FORCE=1 selalu `rm -rf var/assets` + `mv`, sehingga
#                                 bind mount `var/assets` OE agen lain, scripts/oracle-sandbox.sh, menunjuk direktori
#                                 yang sudah dihapus; insiden S3b 15 Des 13.25)
#   FORCE_ASSETS=1 scripts/karat-env.sh
#                                 paksa salin ulang aset dan source app walau penanda sama (perbaikan salinan rusak).
#                                 Mengganti direktori var/assets: OE yang sedang hidup harus di-`down` dulu
#   scripts/karat-env.sh --self-test
#                                 uji keputusan salin (copy_needed) tanpa oracle, docker, atau DB
#   KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
#                                 site kedua dengan DB sendiri (mis. untuk difftest atau uji paralel)
#   KARAT_REDIS_CACHE             `redis_cache` yang ditulis (default dan satu-satunya yang diterima:
#                                 redis://127.0.0.1:6320; Redis lain di server ini ditolak)
set -euo pipefail
cd "$(dirname "$0")/.."

# copy_needed MARKER TAG DIR: 0 bila salinan DIR (var/assets atau var/apps) perlu dibuat ulang: FORCE_ASSETS=1, DIR
# tidak ada, atau isi MARKER beda dengan TAG. FORCE=1 tidak ikut menentukan (G2-fix-c, lihat kepala berkas).
copy_needed() {
  local marker="$1" want="$2" dir="$3"
  [ "${FORCE_ASSETS:-0}" = 1 ] && return 0
  [ -d "$dir" ] || return 0
  [ "$(cat "$marker" 2>/dev/null)" != "$want" ]
}

# self_test: keputusan copy_needed di direktori sementara (dipanggil tahap rust scripts/ci.sh).
self_test() {
  local d pass=0 fail=0
  d="$(mktemp -d "${TMPDIR:-/tmp}/karat-env-selftest.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  st() {
    local what="$1" want="$2" got=1
    shift 2
    if "$@"; then got=0; fi
    if [ "$got" = "$want" ]; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  GAGAL: $what" >&2; fi
  }
  mkdir -p "$d/assets"
  echo v16.63.1 >"$d/tag"
  st "FORCE=1 dan tag sama: tidak disalin ulang" 1 env FORCE=1 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  st "tanpa FORCE dan tag sama: tidak disalin" 1 copy_needed "$d/tag" v16.63.1 "$d/assets"
  st "tag beda: disalin" 0 copy_needed "$d/tag" v16.64.0 "$d/assets"
  st "penanda tidak ada: disalin" 0 copy_needed "$d/tidak-ada" v16.63.1 "$d/assets"
  st "direktori tidak ada: disalin" 0 copy_needed "$d/tag" v16.63.1 "$d/tidak-ada"
  st "FORCE_ASSETS=1: disalin" 0 env FORCE_ASSETS=1 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  st "FORCE_ASSETS=0: tidak disalin" 1 env FORCE_ASSETS=0 bash -c "$(declare -f copy_needed); copy_needed '$d/tag' v16.63.1 '$d/assets'"
  echo "karat-env --self-test: $pass lulus, $fail gagal"
  [ "$fail" = 0 ]
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

# shellcheck source=scripts/harness.sh
source scripts/harness.sh

SITE="${KARAT_SITE:-karat.localhost}"
DB="${KARAT_DB:-karat_dev}"
DB_PASS="$DB"
SITES_DIR="${KARAT_SITES_DIR:-var/sites}"
FORCE="${FORCE:-0}"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
tag="$(oracle/image.sh tag)"

REDIS_CACHE="${KARAT_REDIS_CACHE:-$KARAT_REDIS_URL}"

case "$DB" in *[!a-z0-9_]*) echo "KARAT_DB hanya boleh [a-z0-9_]" >&2; exit 2 ;; esac
_check_karat_redis_url "$REDIS_CACHE" || exit 2

"${compose[@]}" ps --status running --services | grep -qx backend ||
  { echo "oracle belum jalan: make oracle-up" >&2; exit 1; }
ensure_karat_redis

# Penanda var/apps: tag upstream + hash lapis fixture oracle (label image `karat.fixture-hash`, oracle/build.sh),
# supaya perubahan app karat_fixtures (fixture v2 dan seterusnya) ikut tersalin tanpa FORCE=1.
fixture_hash="$(docker inspect -f '{{index .Config.Labels "karat.fixture-hash"}}' \
  "$("${compose[@]}" ps -q backend)" 2>/dev/null || true)"
apps_tag="$tag${fixture_hash:++$fixture_hash}"

# Penanda salinan aset di luar direktori yang disajikan (review G3 B-2): `/assets/<path>` Karat menyajikan apa pun di
# bawah var/assets (nginx.rs:assets, setara `location /assets { try_files $uri =404; }` oracle), sedangkan
# sites/assets oracle hasil bench build tidak memuat berkas penanda, jadi /assets/.tag dan /assets/.node_modules oracle
# 404. Penanda lama di dalam var/assets dipindahkan sekali tanpa menyalin ulang aset (var/assets dipakai bersama Karat
# yang sedang jalan; FORCE=1 tidak diperlukan), lalu dihapus.
assets_marker=var/.assets-tag
node_modules_marker=var/.assets-node_modules-tag
migrate_marker() {
  local old="$1" new="$2"
  [ -f "$old" ] || return 0
  [ -f "$new" ] || cp "$old" "$new"
  rm -f "$old"
}
migrate_marker var/assets/.tag "$assets_marker"
migrate_marker var/assets/.node_modules "$node_modules_marker"

# 1. Aset Desk. Symlink assets/frappe -> apps/frappe/frappe/public diikuti (tar -h). Tidak disalin ulang hanya karena
#    FORCE=1 (copy_needed): direktori diganti `rm -rf` + `mv`, yang memutus bind mount OE yang sedang hidup.
if copy_needed "$assets_marker" "$tag" var/assets; then
  echo "salin aset $tag -> var/assets"
  rm -rf var/assets.tmp && mkdir -p var/assets.tmp
  "${compose[@]}" exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets \
    --exclude='./frappe/node_modules' --exclude='*/.cache' . | tar -xf - -C var/assets.tmp
  # Salinan baru tanpa node_modules: penanda 1b dibuang dulu supaya 1b menyalinnya lagi (dulu penanda itu ikut
  # hilang bersama var/assets lama).
  rm -f "$assets_marker" "$node_modules_marker"
  rm -rf var/assets && mv var/assets.tmp var/assets
  echo "$tag" >"$assets_marker"
fi

# 1b. Aset node_modules yang diminta Desk saat runtime (K-G2-3, M4-D9): hanya path yang dirujuk
# `frappe/public/**` pada tag terpatok (ace-builds editor kode `form/controls/code.js`, frappe-gantt, html5-qrcode,
# js-sha256, photoswipe, qz-tray). Oracle menyajikan seluruh `node_modules` (`frappe/bundler.py` 448-461
# men-symlink-nya); path lain 404 di Karat (DEV-39, skenario `read/file/node_modules`). Uji drift
# `karat_http::files::tests::daftar_izin_node_modules_sama_dengan_rujukan_public` (S11) membaca array di bawah dan
# rujukan `assets/frappe/node_modules/<path>` di `reference/frappe/frappe/public/**`. Diulang bila daftar atau tag
# berubah, tanpa FORCE=1.
node_modules_paths=(
  ace-builds/src-min-noconflict ace-builds/src-noconflict
  frappe-gantt/dist html5-qrcode/html5-qrcode.min.js js-sha256/build/sha256.min.js
  photoswipe/src/photoswipe.css qz-tray/qz-tray.js
)
node_modules_tag="$tag ${node_modules_paths[*]}"
if [ "$(cat "$node_modules_marker" 2>/dev/null)" != "$node_modules_tag" ]; then
  echo "salin ${#node_modules_paths[@]} path node_modules -> var/assets/frappe/node_modules"
  rm -rf var/assets/frappe/node_modules.tmp && mkdir -p var/assets/frappe/node_modules.tmp
  "${compose[@]}" exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets/frappe/node_modules \
    "${node_modules_paths[@]}" | tar -xf - -C var/assets/frappe/node_modules.tmp
  rm -rf var/assets/frappe/node_modules && mv var/assets/frappe/node_modules.tmp var/assets/frappe/node_modules
  echo "$node_modules_tag" >"$node_modules_marker"
fi

# 2. Source app (tanpa node_modules, .git, cache Python, dan dist yang sudah ada di var/assets); FORCE=1 tidak
#    menyalin ulang bila penanda sama (copy_needed).
if copy_needed var/apps/.tag "$apps_tag" var/apps; then
  echo "salin source app $apps_tag -> var/apps"
  rm -rf var/apps.tmp && mkdir -p var/apps.tmp
  "${compose[@]}" exec -T backend tar -cf - -C /home/frappe/frappe-bench/apps \
    --exclude='node_modules' --exclude='.git' --exclude='__pycache__' \
    --exclude='./frappe/frappe/public/dist' frappe karat_fixtures | tar -xf - -C var/apps.tmp
  echo "$apps_tag" >var/apps.tmp/.tag
  rm -rf var/apps && mv var/apps.tmp var/apps
fi

# 3. Database terpisah dari snapshot.
db_root=("${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle)
exists="$("${db_root[@]}" -N -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME='$DB'")"
restored=0
if [ "$FORCE" = 1 ] || [ "$exists" = 0 ]; then
  restored=1
  echo "pulihkan fixtures/snapshot.sql.gz -> DB $DB"
  "${db_root[@]}" -e "DROP DATABASE IF EXISTS \`$DB\`;
    CREATE DATABASE \`$DB\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
    CREATE USER IF NOT EXISTS '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    GRANT ALL PRIVILEGES ON \`$DB\`.* TO '$DB'@'%'; FLUSH PRIVILEGES;"
  gunzip -c fixtures/snapshot.sql.gz | "${db_root[@]}" "$DB"
  # Sesi, bootinfo, user_settings, dan state lain DB ini di Redis Karat berasal dari isi DB sebelumnya.
  flush_karat_redis "$DB"
fi

# `encryption_key` site oracle (fixture v2: `bench set-config encryption_key`): `__Auth` di snapshot dienkripsi
# dengan kunci itu (utils/password.py:get_encryption_key). Karat hanya membacanya, tidak pernah membuatnya (M2-D19).
encryption_key="$("${compose[@]}" exec -T backend cat /home/frappe/frappe-bench/sites/oracle.localhost/site_config.json |
  python3 -I -c 'import json, sys; print(json.load(sys.stdin).get("encryption_key") or "")')"
case "$encryption_key" in
  *[!A-Za-z0-9_=+/-]*) echo "encryption_key oracle tidak berbentuk base64" >&2; exit 1 ;;
esac
encryption_line=
[ -z "$encryption_key" ] || encryption_line=",
 \"encryption_key\": \"$encryption_key\""

# 4. Config site, bentuknya mengikuti sites/ di oracle. `socketio_port` (common) dan `developer_mode` (site)
#    disalin dari oracle: boot Desk mengirim key itu hanya bila ada di frappe.conf (boot.py:load_conf_settings).
mkdir -p "$SITES_DIR/$SITE"
#    `redis_cache` wajib eksplisit (M2-D1): default upstream redis://127.0.0.1:13311 tidak dipakai diam-diam.
#    `redis_queue` (M4-D10, FR-RT-3) menunjuk Redis Karat yang sama: kanal event realtime `<db_name>|events`
#    (`emit_via_redis` dan bridge pelanggan `karat-realtime`); default upstream redis://127.0.0.1:11311 bukan milik Karat.
#    Ditulis lewat file sementara + mv: Karat yang sedang jalan membaca ulang config tiap 60 detik
#    (config.py:_cached_get_site_config) dan tidak boleh melihat file yang baru setengah ditulis.
cat >"$SITES_DIR/common_site_config.json.tmp" <<EOF
{
 "db_host": "127.0.0.1",
 "db_port": 3320,
 "default_site": "$SITE",
 "redis_cache": "$REDIS_CACHE",
 "redis_queue": "$REDIS_CACHE",
 "socketio_port": 9000
}
EOF
cat >"$SITES_DIR/$SITE/site_config.json.tmp" <<EOF
{
 "db_name": "$DB",
 "db_password": "$DB_PASS",
 "db_type": "mariadb",
 "db_user": "$DB",
 "developer_mode": 0$encryption_line
}
EOF
mv "$SITES_DIR/common_site_config.json.tmp" "$SITES_DIR/common_site_config.json"
mv "$SITES_DIR/$SITE/site_config.json.tmp" "$SITES_DIR/$SITE/site_config.json"
echo "$SITE" >"$SITES_DIR/currentsite.txt"

# 5. Berkas site berpasangan dengan DB (H3): dipulihkan bersama DB, atau bila direktorinya belum ada.
if [ "$restored" = 1 ] || [ ! -d "$SITES_DIR/$SITE/public/files" ] || [ ! -d "$SITES_DIR/$SITE/private/files" ]; then
  reset_karat_files "$SITES_DIR" "$SITE"
fi
echo "siap: KARAT_SITES=$SITES_DIR KARAT_ASSETS=var/assets KARAT_APPS=var/apps, site $SITE (DB $DB, Redis $REDIS_CACHE)"
