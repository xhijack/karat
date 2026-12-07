#!/usr/bin/env bash
# Patok upstream: clone frappe/frappe pada satu tag v16 ke reference/frappe, dan
# frappe/frappe_docker (resep image oracle) ke reference/frappe_docker.
# Menulis tag dan SHA ke UPSTREAM.md. reference/ tidak di-commit dan tidak boleh diedit.
#
#   scripts/fetch-upstream.sh            # tag v16.x.y terbaru
#   scripts/fetch-upstream.sh v16.63.1   # tag tertentu (naik tag = tugas tersendiri)
#   FRAPPE_DOCKER_REF=<sha> scripts/fetch-upstream.sh
set -euo pipefail
cd "$(dirname "$0")/.."

FRAPPE_REPO=https://github.com/frappe/frappe
DOCKER_REPO=https://github.com/frappe/frappe_docker

TAG="${1:-$(git ls-remote --tags --refs "$FRAPPE_REPO" 'v16.*' | awk -F/ '{print $3}' | sort -V | tail -1)}"
[[ "$TAG" =~ ^v16\.[0-9]+\.[0-9]+$ ]] || { echo "tag tidak valid: $TAG" >&2; exit 1; }

mkdir -p reference
if [ -d reference/frappe/.git ] && [ "$(git -C reference/frappe describe --tags --exact-match 2>/dev/null)" = "$TAG" ]; then
  echo "reference/frappe sudah di $TAG"
else
  rm -rf reference/frappe
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$TAG" "$FRAPPE_REPO" reference/frappe
fi
FRAPPE_SHA="$(git -C reference/frappe rev-parse HEAD)"

# Tanpa FRAPPE_DOCKER_REF, pakai SHA yang sudah tercatat (kalau ada) supaya build oracle stabil.
DOCKER_REF="${FRAPPE_DOCKER_REF:-$( { grep -m1 '^| frappe_docker |' UPSTREAM.md 2>/dev/null || true; } | grep -oE '[0-9a-f]{40}' || true)}"
if [ ! -d reference/frappe_docker/.git ]; then
  git clone --quiet "$DOCKER_REPO" reference/frappe_docker
fi
if [ -n "$DOCKER_REF" ]; then
  git -C reference/frappe_docker fetch --quiet origin
  git -C reference/frappe_docker -c advice.detachedHead=false checkout --quiet "$DOCKER_REF"
fi
DOCKER_SHA="$(git -C reference/frappe_docker rev-parse HEAD)"

cat > UPSTREAM.md <<MD
# Upstream yang dipatok

Ditulis oleh \`scripts/fetch-upstream.sh\`. Semua perilaku Karat diukur terhadap tag ini.

| Repo | Ref | Commit |
| --- | --- | --- |
| frappe | \`$TAG\` | \`$FRAPPE_SHA\` |
| frappe_docker | resep image oracle | \`$DOCKER_SHA\` |

Diperbarui: $(date -u +%Y-%m-%d)
MD
echo "frappe $TAG ($FRAPPE_SHA), frappe_docker $DOCKER_SHA"
