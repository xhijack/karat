#!/usr/bin/env bash
# Pin upstream: clone frappe/frappe at one v16 tag to reference/frappe, and
# frappe/frappe_docker (the recipe of the oracle image) to reference/frappe_docker.
# Writes the tag and SHA to UPSTREAM.md. reference/ is not committed and must not be edited.
#
#   scripts/fetch-upstream.sh            # latest v16.x.y tag
#   scripts/fetch-upstream.sh v16.63.1   # a given tag (moving to a newer tag = a task of its own)
#   FRAPPE_DOCKER_REF=<sha> scripts/fetch-upstream.sh
set -euo pipefail
cd "$(dirname "$0")/.."

FRAPPE_REPO=https://github.com/frappe/frappe
DOCKER_REPO=https://github.com/frappe/frappe_docker

TAG="${1:-$(git ls-remote --tags --refs "$FRAPPE_REPO" 'v16.*' | awk -F/ '{print $3}' | sort -V | tail -1)}"
[[ "$TAG" =~ ^v16\.[0-9]+\.[0-9]+$ ]] || { echo "invalid tag: $TAG" >&2; exit 1; }

mkdir -p reference
if [ -d reference/frappe/.git ] && [ "$(git -C reference/frappe describe --tags --exact-match 2>/dev/null)" = "$TAG" ]; then
  echo "reference/frappe is already at $TAG"
else
  rm -rf reference/frappe
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$TAG" "$FRAPPE_REPO" reference/frappe
fi
FRAPPE_SHA="$(git -C reference/frappe rev-parse HEAD)"

# Without FRAPPE_DOCKER_REF, use the SHA already recorded (if any) so that the oracle build is stable.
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
# Pinned upstream

Written by \`scripts/fetch-upstream.sh\`. All behaviour of Karat is measured against this tag.

| Repo | Ref | Commit |
| --- | --- | --- |
| frappe | \`$TAG\` | \`$FRAPPE_SHA\` |
| frappe_docker | oracle image recipe | \`$DOCKER_SHA\` |

Updated: $(date -u +%Y-%m-%d)
MD
echo "frappe $TAG ($FRAPPE_SHA), frappe_docker $DOCKER_SHA"
