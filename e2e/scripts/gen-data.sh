#!/usr/bin/env bash
# `npm run gen-data` (docs/m4/plan.md S4): regenerates the E2E expected data from the oracle.
#   1. project `gen-data` (scripts/gen-data.spec.ts): tests/data/limited-can-read.json, limited-sidebar.json;
#   2. all @M4 specs of the projects `desk` and `www` with E2E_RECORD_METHODS (the `www-*` specs record methods since
#      S16 `f29cc58`): method records -> tests/data/oracle-methods.json (G12 audit; the list of methods that are not in
#      Karat's registry yet goes to the orchestrator).
# Both go through scripts/e2e-oracle-local.sh (shared oracle lock, Playwright lock, counter guard).
# Extra arguments are passed on to the second run (e.g. --output DIR).
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(cd .. && pwd)"
rec="$(mktemp "${TMPDIR:-/tmp}/karat-e2e-methods.XXXXXX")"
trap 'rm -f "$rec"' EXIT
E2E_GEN_DATA=1 "$root/scripts/e2e-oracle-local.sh" --project=gen-data "$@"
E2E_RECORD_METHODS="$rec" "$root/scripts/e2e-oracle-local.sh" --project=desk --project=www --grep @M4 "$@"
node scripts/aggregate-methods.mjs "$rec" tests/data/oracle-methods.json
