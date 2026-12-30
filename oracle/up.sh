#!/usr/bin/env bash
# make oracle-up: prepares the oracle from zero with one command.
#   build image -> compose up -> new-site oracle.localhost + karat_fixtures -> snapshot
# Idempotent: the site counts as ready only if the marker .karat-ready exists (written last of all).
# A half-finished site of a failed run is created again with --force.
set -euo pipefail
cd "$(dirname "$0")/.."
IMG="$(oracle/build.sh | tail -1)"
[ -n "$IMG" ] || { echo "building the oracle image failed" >&2; exit 1; }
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
  # setup_complete (karat_fixtures after_install) turns on the scheduler; turn it off afterwards.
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
    echo; echo "oracle ready: http://$SITE:${ORACLE_HTTP_PORT:-8020} (Administrator / $ADMIN_PASSWORD)"
    exit 0
  fi
  sleep 2
done
echo "the oracle does not answer ping" >&2; exit 1
