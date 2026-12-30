#!/usr/bin/env bash
# Builds the oracle image in two layers:
#   1. karat-oracle-base:<tag>  a bench with only frappe at the tag in UPSTREAM.md
#   2. karat-oracle:<tag>       + the app karat_fixtures (oracle/Containerfile)
#
# Modes of layer 1 (ORACLE_BASE):
#   workdir  default if ORACLE_BUILD_DIR is set. Clone, yarn install and bench build
#            run through `docker run` in ORACLE_BUILD_DIR (may be another disk), then
#            oracle/Containerfile.base-workdir only COPYs the result. Root disk ~2 GB.
#   reuse    default if ORACLE_BUILD_DIR is empty. Everything inside one RUN
#            (oracle/Containerfile.base-reuse). Needs ~9 GB of temporary build cache.
#   clean    the recipe reference/frappe_docker/images/custom. Needs ~9 GB too.
# The first two modes reuse the image frappe/erpnext v16 (ORACLE_REUSE_IMAGE) so that
# Python 3.14, Node 24 and the system dependencies are not downloaded again.
#
# Settings per machine are read from oracle/local.env (in .gitignore) if it exists.
# The build is cancelled if the free space of the root disk is < ORACLE_MIN_FREE_GB (default 3).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f oracle/local.env ] && . oracle/local.env
TAG="$(oracle/image.sh tag)"
BASE="karat-oracle-base:$TAG"
IMAGE="$(oracle/image.sh)"
BUILD_DIR="${ORACLE_BUILD_DIR:-}"
MODE="${ORACLE_BASE:-$([ -n "$BUILD_DIR" ] && echo workdir || echo reuse)}"
REUSE_IMAGE="${ORACLE_REUSE_IMAGE:-frappe/erpnext:v16.51.1}"
MIN_FREE_KB=$(( ${ORACLE_MIN_FREE_GB:-3} * 1024 * 1024 ))

free_kb() { df --output=avail -k / | tail -1; }

# Runs a command (docker build/run) with a disk guard: if the free space of root falls below the
# limit, the command is stopped and the build cache is cleaned.
guarded() {
  "$@" >&2 &
  local pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$(free_kb)" -lt "$MIN_FREE_KB" ]; then
      echo "root disk has $(( $(free_kb) / 1024 )) MB left, stopped" >&2
      kill "$pid" 2>/dev/null || true
      docker rm -f karat-oracle-workdir >/dev/null 2>&1 || true
      wait "$pid" 2>/dev/null || true
      docker builder prune -af >/dev/null 2>&1 || true
      return 1
    fi
    sleep 3
  done
  if ! wait "$pid"; then
    docker builder prune -af >/dev/null 2>&1 || true
    return 1
  fi
}

ensure_reuse_image() {
  docker image inspect "$REUSE_IMAGE" >/dev/null 2>&1 || docker pull "$REUSE_IMAGE" >&2
}

build_base_workdir() {
  local w="$BUILD_DIR/$TAG"
  mkdir -p "$w/assets" "$w/yarn-cache"
  if [ ! -f "$w/frappe/frappe/__init__.py" ]; then
    rm -rf "$w/frappe" "$w/frappe.tmp"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$TAG" \
      https://github.com/frappe/frappe "$w/frappe.tmp"
    rm -rf "$w/frappe.tmp/.git"
    mv "$w/frappe.tmp" "$w/frappe"
  fi
  if [ ! -f "$w/.built" ]; then
    docker rm -f karat-oracle-workdir >/dev/null 2>&1 || true
    guarded docker run --rm --name karat-oracle-workdir --network host --user frappe \
      --entrypoint bash \
      -v "$w/frappe:/home/frappe/frappe-bench/apps/frappe" \
      -v "$w/assets:/home/frappe/frappe-bench/assets" \
      -v "$w/yarn-cache:/home/frappe/.cache/yarn" \
      -v "$PWD/oracle/workdir-build.sh:/workdir-build.sh:ro" \
      "$REUSE_IMAGE" /workdir-build.sh
    touch "$w/.built"
  fi
  # What is not needed at runtime does not go into the image.
  cat > "$w/.dockerignore" <<'IGN'
yarn-cache
.built
frappe.tmp
frappe/studio/frontend/node_modules
frappe/flow/node_modules
frappe/ui/node_modules
**/node_modules/.cache
**/__pycache__
IGN
  guarded docker build --network host --build-arg REUSE_IMAGE="$REUSE_IMAGE" \
    --build-arg FRAPPE_TAG="$TAG" -t "$BASE" -f oracle/Containerfile.base-workdir "$w"
}

[ "$(free_kb)" -ge "$MIN_FREE_KB" ] || { echo "root disk has less than ${ORACLE_MIN_FREE_GB:-3} GB free" >&2; exit 1; }

# --network host: the Docker bridge on some servers has no DNS.
if ! docker image inspect "$BASE" >/dev/null 2>&1; then
  case "$MODE" in
    workdir)
      [ -n "$BUILD_DIR" ] || { echo "ORACLE_BUILD_DIR is required for mode workdir" >&2; exit 1; }
      ensure_reuse_image
      build_base_workdir ;;
    reuse)
      ensure_reuse_image
      guarded docker build --network host --build-arg REUSE_IMAGE="$REUSE_IMAGE" \
        --build-arg FRAPPE_TAG="$TAG" -t "$BASE" -f oracle/Containerfile.base-reuse oracle ;;
    clean)
      guarded docker build --network host \
        --build-arg FRAPPE_BRANCH="$TAG" \
        --build-arg INSTALL_CHROMIUM=false \
        --build-arg INSTALL_WKHTMLTOPDF=false \
        -t "$BASE" -f reference/frappe_docker/images/custom/Containerfile reference/frappe_docker ;;
    *) echo "unknown ORACLE_BASE: $MODE" >&2; exit 1 ;;
  esac
fi
# The fixture layer is only built again if the base or the content of oracle/ (app, Containerfile) changes,
# so that the next `make oracle-up` does not recreate the containers for no reason.
FIXTURE_HASH="$( { docker image inspect -f '{{.Id}}' "$BASE"; \
  find oracle/Containerfile oracle/apps -type f ! -path '*/__pycache__/*' -print0 | sort -z | xargs -0 sha256sum; } \
  | sha256sum | cut -c1-16)"
if [ "$(docker image inspect -f '{{index .Config.Labels "karat.fixture-hash"}}' "$IMAGE" 2>/dev/null)" != "$FIXTURE_HASH" ]; then
  guarded docker build --network host --build-arg BASE_IMAGE="$BASE" \
    --label karat.fixture-hash="$FIXTURE_HASH" -t "$IMAGE" -f oracle/Containerfile oracle
fi
docker builder prune -af >/dev/null 2>&1 || true  # the cache of the workdir COPY can be ~7 GB
echo "$IMAGE"
