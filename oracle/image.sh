#!/usr/bin/env bash
# Nama image oracle, diturunkan dari tag frappe di UPSTREAM.md (satu sumber).
#   oracle/image.sh       -> karat-oracle:v16.x.y
#   oracle/image.sh tag   -> v16.x.y
set -euo pipefail
cd "$(dirname "$0")/.."
TAG="$(grep -m1 '^| frappe |' UPSTREAM.md | grep -oE 'v16\.[0-9]+\.[0-9]+')"
[ -n "$TAG" ] || { echo "tag frappe tidak ditemukan di UPSTREAM.md" >&2; exit 1; }
if [ "${1:-}" = tag ]; then echo "$TAG"; else echo "karat-oracle:$TAG"; fi
