#!/usr/bin/env bash
# Siapkan lingkungan dev Karat di var/ (di-gitignore), terpisah dari oracle:
#   var/assets/   salinan /assets hasil bench build dari container oracle (tanpa node_modules)
#   var/apps/     source app frappe dan karat_fixtures dari container oracle (template www/, templates/,
#                 JS/CSS DocType, page.js, hooks.py). Dibaca Karat di runtime (docs/m1/decisions.md D-3).
#                 reference/ tidak pernah dipakai di runtime.
#   var/sites/    common_site_config.json + <site>/site_config.json
#   DB karat_dev  di MariaDB oracle (127.0.0.1:3320), dipulihkan dari fixtures/snapshot.sql.gz
#
# Karat tidak boleh berbagi database atau Redis dengan oracle (SPEC "Larangan berbagi state"), jadi
# hanya server MariaDB-nya yang dipakai bersama; database-nya terpisah.
#
#   scripts/karat-env.sh          buat yang belum ada
#   FORCE=1 scripts/karat-env.sh  pulihkan ulang DB dan salin ulang aset serta source app
#   KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
#                                 site kedua dengan DB sendiri (mis. untuk difftest atau uji paralel)
set -euo pipefail
cd "$(dirname "$0")/.."

SITE="${KARAT_SITE:-karat.localhost}"
DB="${KARAT_DB:-karat_dev}"
DB_PASS="$DB"
SITES_DIR="${KARAT_SITES_DIR:-var/sites}"
FORCE="${FORCE:-0}"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
tag="$(oracle/image.sh tag)"

case "$DB" in *[!a-z0-9_]*) echo "KARAT_DB hanya boleh [a-z0-9_]" >&2; exit 2 ;; esac

"${compose[@]}" ps --status running --services | grep -qx backend ||
  { echo "oracle belum jalan: make oracle-up" >&2; exit 1; }

# 1. Aset Desk. Symlink assets/frappe -> apps/frappe/frappe/public diikuti (tar -h).
if [ "$FORCE" = 1 ] || [ "$(cat var/assets/.tag 2>/dev/null)" != "$tag" ]; then
  echo "salin aset $tag -> var/assets"
  rm -rf var/assets.tmp && mkdir -p var/assets.tmp
  "${compose[@]}" exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets \
    --exclude='./frappe/node_modules' --exclude='*/.cache' . | tar -xf - -C var/assets.tmp
  echo "$tag" >var/assets.tmp/.tag
  rm -rf var/assets && mv var/assets.tmp var/assets
fi

# 2. Source app (tanpa node_modules, .git, cache Python, dan dist yang sudah ada di var/assets).
if [ "$FORCE" = 1 ] || [ "$(cat var/apps/.tag 2>/dev/null)" != "$tag" ]; then
  echo "salin source app $tag -> var/apps"
  rm -rf var/apps.tmp && mkdir -p var/apps.tmp
  "${compose[@]}" exec -T backend tar -cf - -C /home/frappe/frappe-bench/apps \
    --exclude='node_modules' --exclude='.git' --exclude='__pycache__' \
    --exclude='./frappe/frappe/public/dist' frappe karat_fixtures | tar -xf - -C var/apps.tmp
  echo "$tag" >var/apps.tmp/.tag
  rm -rf var/apps && mv var/apps.tmp var/apps
fi

# 3. Database terpisah dari snapshot.
db_root=("${compose[@]}" exec -T db mariadb -uroot -pkarat-oracle)
exists="$("${db_root[@]}" -N -e "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME='$DB'")"
if [ "$FORCE" = 1 ] || [ "$exists" = 0 ]; then
  echo "pulihkan fixtures/snapshot.sql.gz -> DB $DB"
  "${db_root[@]}" -e "DROP DATABASE IF EXISTS \`$DB\`;
    CREATE DATABASE \`$DB\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
    CREATE USER IF NOT EXISTS '$DB'@'%' IDENTIFIED BY '$DB_PASS';
    GRANT ALL PRIVILEGES ON \`$DB\`.* TO '$DB'@'%'; FLUSH PRIVILEGES;"
  gunzip -c fixtures/snapshot.sql.gz | "${db_root[@]}" "$DB"
fi

# 4. Config site, bentuknya mengikuti sites/ di oracle. `socketio_port` (common) dan `developer_mode` (site)
#    disalin dari oracle: boot Desk mengirim key itu hanya bila ada di frappe.conf (boot.py:load_conf_settings).
mkdir -p "$SITES_DIR/$SITE"
cat >"$SITES_DIR/common_site_config.json" <<EOF
{
 "db_host": "127.0.0.1",
 "db_port": 3320,
 "default_site": "$SITE",
 "socketio_port": 9000
}
EOF
cat >"$SITES_DIR/$SITE/site_config.json" <<EOF
{
 "db_name": "$DB",
 "db_password": "$DB_PASS",
 "db_type": "mariadb",
 "db_user": "$DB",
 "developer_mode": 0
}
EOF
echo "$SITE" >"$SITES_DIR/currentsite.txt"
echo "siap: KARAT_SITES=$SITES_DIR KARAT_ASSETS=var/assets KARAT_APPS=var/apps, site $SITE (DB $DB)"
