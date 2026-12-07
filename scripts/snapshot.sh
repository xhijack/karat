#!/usr/bin/env bash
# Dump database site oracle ke fixtures/snapshot.sql.gz (sekali, setelah fixture terpasang).
# FORCE=1 untuk menimpa. Ditulis ke file sementara lalu dipindah, jadi dump gagal tidak
# meninggalkan snapshot rusak.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=fixtures/snapshot.sql.gz
[ -f "$OUT" ] && [ "${FORCE:-0}" != 1 ] && { echo "$OUT sudah ada (FORCE=1 untuk menimpa)"; exit 0; }
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
DC=(docker compose -f oracle/compose.yaml)
DB="$("${DC[@]}" exec -T backend bench --site oracle.localhost show-config -f json \
  | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["oracle.localhost"]["db_name"])')"
[ -n "$DB" ] || { echo "db_name oracle.localhost tidak ditemukan" >&2; exit 1; }
TMP="$OUT.tmp"
"${DC[@]}" exec -T db mariadb-dump -uroot -p"${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}" \
  --single-transaction --routines --skip-dump-date "$DB" | gzip -n > "$TMP"
mv "$TMP" "$OUT"
echo "$OUT ($DB, $(du -h "$OUT" | cut -f1))"
