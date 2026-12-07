#!/usr/bin/env bash
# Build image oracle dalam dua lapis:
#   1. karat-oracle-base:<tag>  bench berisi frappe saja pada tag di UPSTREAM.md
#   2. karat-oracle:<tag>       + app karat_fixtures (oracle/Containerfile)
#
# Mode lapis 1 (ORACLE_BASE):
#   workdir  default bila ORACLE_BUILD_DIR di-set. Clone, yarn install, dan bench build
#            dikerjakan lewat `docker run` di ORACLE_BUILD_DIR (boleh disk lain), lalu
#            oracle/Containerfile.base-workdir hanya meng-COPY hasilnya. Disk root ~2 GB.
#   reuse    default bila ORACLE_BUILD_DIR kosong. Semua di dalam satu RUN
#            (oracle/Containerfile.base-reuse). Butuh ~9 GB build cache sementara.
#   clean    resep reference/frappe_docker/images/custom. Butuh ~9 GB juga.
# Dua mode pertama memakai ulang image frappe/erpnext v16 (ORACLE_REUSE_IMAGE) supaya
# Python 3.14, Node 24, dan dependency sistem tidak diunduh ulang.
#
# Setelan per mesin dibaca dari oracle/local.env (di-gitignore) bila ada.
# Build dibatalkan bila sisa disk root < ORACLE_MIN_FREE_GB (default 3).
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

# Jalankan perintah (docker build/run) dengan penjaga disk: bila sisa ruang root di bawah
# batas, perintah dihentikan dan build cache dibersihkan.
guarded() {
  "$@" >&2 &
  local pid=$!
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$(free_kb)" -lt "$MIN_FREE_KB" ]; then
      echo "disk root tinggal $(( $(free_kb) / 1024 )) MB, dihentikan" >&2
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
  # Yang tidak dibutuhkan saat runtime tidak ikut ke image.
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

[ "$(free_kb)" -ge "$MIN_FREE_KB" ] || { echo "disk root kurang dari ${ORACLE_MIN_FREE_GB:-3} GB" >&2; exit 1; }

# --network host: bridge Docker di sebagian server tidak punya DNS.
if ! docker image inspect "$BASE" >/dev/null 2>&1; then
  case "$MODE" in
    workdir)
      [ -n "$BUILD_DIR" ] || { echo "ORACLE_BUILD_DIR wajib untuk mode workdir" >&2; exit 1; }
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
    *) echo "ORACLE_BASE tidak dikenal: $MODE" >&2; exit 1 ;;
  esac
fi
# Lapis fixture hanya di-build ulang bila base atau isi oracle/ (app, Containerfile) berubah,
# supaya `make oracle-up` berikutnya tidak me-recreate container tanpa alasan.
FIXTURE_HASH="$( { docker image inspect -f '{{.Id}}' "$BASE"; \
  find oracle/Containerfile oracle/apps -type f ! -path '*/__pycache__/*' -print0 | sort -z | xargs -0 sha256sum; } \
  | sha256sum | cut -c1-16)"
if [ "$(docker image inspect -f '{{index .Config.Labels "karat.fixture-hash"}}' "$IMAGE" 2>/dev/null)" != "$FIXTURE_HASH" ]; then
  guarded docker build --network host --build-arg BASE_IMAGE="$BASE" \
    --label karat.fixture-hash="$FIXTURE_HASH" -t "$IMAGE" -f oracle/Containerfile oracle
fi
docker builder prune -af >/dev/null 2>&1 || true  # cache COPY dari workdir bisa ~7 GB
echo "$IMAGE"
