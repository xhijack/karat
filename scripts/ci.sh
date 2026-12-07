#!/usr/bin/env bash
# CI lokal Karat (ADR 0001): menggantikan GitHub Actions, dijalankan di server dev.
#
#   scripts/ci.sh            tahap cepat: rust + audit (dipanggil hook pre-push)
#   scripts/ci.sh full       tahap cepat + oracle-up + e2e terhadap oracle dan Karat
#   scripts/ci.sh <tahap>... tahap tertentu: rust audit oracle e2e-oracle e2e-karat
#
# Hasil dinilai untuk commit HEAD, jadi working tree wajib bersih (CI_ALLOW_DIRTY=1 untuk
# mencoba saat mengembangkan). Log per tahap di target/ci/<waktu>/, ringkasan di
# target/ci/history.tsv.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

stages=("$@")
[ ${#stages[@]} -eq 0 ] && stages=(rust audit)
[ "${stages[*]}" = full ] && stages=(rust audit oracle e2e-oracle e2e-karat)

if [ -n "$(git status --porcelain)" ] && [ "${CI_ALLOW_DIRTY:-0}" != 1 ]; then
  echo "ci: working tree tidak bersih; commit dulu atau CI_ALLOW_DIRTY=1" >&2
  git status --short >&2
  exit 2
fi

rev="$(git rev-parse --short HEAD)"
[ -n "$(git status --porcelain)" ] && rev="$rev-dirty"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
logdir="target/ci/$stamp"
mkdir -p "$logdir"

stage_rust() {
  # Test integrasi DB memakai site dev bila ada (make karat-env); tanpa itu test tersebut dilewati.
  [ -d var/sites ] && export KARAT_SITES="$PWD/var/sites"
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  cargo run -q -p karat-difftest -- scenarios
  cargo build -q -p karat-cli
  # Smoke: karat serve menjawab ping lalu berhenti rapi saat SIGTERM.
  local port=18021
  KARAT_BIND="127.0.0.1:$port" target/debug/karat serve &
  local pid=$!
  local body
  body="$(curl -fsS --retry 30 --retry-delay 1 --retry-connrefused --retry-all-errors \
    "http://127.0.0.1:$port/api/method/ping")" || { kill "$pid"; return 1; }
  kill -TERM "$pid"
  wait "$pid"
  echo "ping: $body"
  test "$body" = '{"message":"pong"}'
}

stage_audit() {
  command -v cargo-deny >/dev/null || { echo "cargo-deny belum terpasang: cargo install --locked cargo-deny"; return 1; }
  command -v cargo-audit >/dev/null || { echo "cargo-audit belum terpasang: cargo install --locked cargo-audit"; return 1; }
  cargo deny check
  cargo audit
}

stage_oracle() { make oracle-up; }
stage_e2e-oracle() { make e2e TARGET=oracle; }
stage_e2e-karat() { make e2e TARGET=karat; }

failed=0
for s in "${stages[@]}"; do
  if ! declare -F "stage_$s" >/dev/null; then echo "ci: tahap tidak dikenal: $s" >&2; exit 2; fi
  start=$SECONDS
  printf 'ci: %-11s ... ' "$s"
  if ( set -euo pipefail; "stage_$s" ) >"$logdir/$s.log" 2>&1; then
    result=ok
  else
    result=GAGAL
    failed=1
  fi
  dur=$((SECONDS - start))
  echo "$result (${dur}s, log $logdir/$s.log)"
  printf '%s\t%s\t%s\t%s\t%ss\n' "$stamp" "$rev" "$s" "$result" "$dur" >>target/ci/history.tsv
  [ "$result" = GAGAL ] && tail -n 30 "$logdir/$s.log" | sed 's/^/    /'
done

if [ "$failed" = 0 ]; then echo "ci: LULUS untuk $rev"; else echo "ci: GAGAL untuk $rev"; fi
exit "$failed"
