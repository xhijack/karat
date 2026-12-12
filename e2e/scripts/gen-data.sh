#!/usr/bin/env bash
# `npm run gen-data` (docs/m4/plan.md S4): bangkitkan ulang data ekspektasi E2E dari oracle.
#   1. project `gen-data` (scripts/gen-data.spec.ts): tests/data/limited-can-read.json, limited-sidebar.json;
#   2. semua spec @M4 project `desk` dan `www` dengan E2E_RECORD_METHODS (spec `www-*` merekam method sejak S16
#      `f29cc58`): rekaman method -> tests/data/oracle-methods.json
#      (audit G12; daftar method yang belum ada di registri Karat diserahkan ke orchestrator).
# Keduanya lewat scripts/e2e-oracle-local.sh (kunci oracle bersama, kunci Playwright, penjaga counter).
# Argumen tambahan diteruskan ke run kedua (mis. --output DIR).
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(cd .. && pwd)"
rec="$(mktemp "${TMPDIR:-/tmp}/karat-e2e-methods.XXXXXX")"
trap 'rm -f "$rec"' EXIT
E2E_GEN_DATA=1 "$root/scripts/e2e-oracle-local.sh" --project=gen-data "$@"
E2E_RECORD_METHODS="$rec" "$root/scripts/e2e-oracle-local.sh" --project=desk --project=www --grep @M4 "$@"
node scripts/aggregate-methods.mjs "$rec" tests/data/oracle-methods.json
