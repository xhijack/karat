#!/usr/bin/env bash
# make oracle-up: siapkan oracle dari nol dengan satu perintah.
#   build image -> compose up -> new-site oracle.localhost + karat_fixtures -> snapshot
# Idempoten: site dianggap siap hanya bila penanda .karat-ready ada (ditulis paling akhir).
# Site setengah jadi dari run yang gagal dibuat ulang dengan --force.
set -euo pipefail
cd "$(dirname "$0")/.."
IMG="$(oracle/build.sh | tail -1)"
[ -n "$IMG" ] || { echo "build image oracle gagal" >&2; exit 1; }
export ORACLE_IMAGE="$IMG"
export ORACLE_DB_ROOT_PASSWORD="${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}"
SITE=oracle.localhost
READY="sites/$SITE/.karat-ready"
ADMIN_PASSWORD="${ORACLE_ADMIN_PASSWORD:-admin}"
DC=(docker compose -f oracle/compose.yaml)
BENCH=("${DC[@]}" exec -T backend bench)

"${DC[@]}" up -d --wait db redis-cache redis-queue
"${DC[@]}" up -d
if ! "${DC[@]}" exec -T backend test -f "$READY"; then
  FORCE_ARG=()
  "${DC[@]}" exec -T backend test -d "sites/$SITE" && FORCE_ARG=(--force)
  "${BENCH[@]}" new-site "$SITE" "${FORCE_ARG[@]}" \
    --mariadb-user-host-login-scope=% \
    --db-root-password "$ORACLE_DB_ROOT_PASSWORD" \
    --admin-password "$ADMIN_PASSWORD" \
    --install-app karat_fixtures
  "${BENCH[@]}" --site "$SITE" set-config developer_mode 0
  # setup_complete (karat_fixtures after_install) menyalakan scheduler; matikan sesudahnya.
  "${BENCH[@]}" --site "$SITE" scheduler disable
  "${BENCH[@]}" use "$SITE"
  "${DC[@]}" restart backend websocket queue scheduler frontend
  FORCE=1 scripts/snapshot.sh
  "${DC[@]}" exec -T backend touch "$READY"
else
  scripts/snapshot.sh
fi
for _ in $(seq 60); do
  if curl -fs "http://127.0.0.1:${ORACLE_HTTP_PORT:-8020}/api/method/ping"; then
    echo; echo "oracle siap: http://$SITE:${ORACLE_HTTP_PORT:-8020} (Administrator / $ADMIN_PASSWORD)"
    exit 0
  fi
  sleep 2
done
echo "oracle tidak menjawab ping" >&2; exit 1
