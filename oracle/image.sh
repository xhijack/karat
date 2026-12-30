#!/usr/bin/env bash
# Name of the oracle image, derived from the frappe tag in UPSTREAM.md (a single source).
#   oracle/image.sh       -> karat-oracle:v16.x.y
#   oracle/image.sh tag   -> v16.x.y
set -euo pipefail
cd "$(dirname "$0")/.."
TAG="$(grep -m1 '^| frappe |' UPSTREAM.md | grep -oE 'v16\.[0-9]+\.[0-9]+')"
[ -n "$TAG" ] || { echo "frappe tag not found in UPSTREAM.md" >&2; exit 1; }
if [ "${1:-}" = tag ]; then echo "$TAG"; else echo "karat-oracle:$TAG"; fi
