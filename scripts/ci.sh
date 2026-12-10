#!/usr/bin/env bash
# CI lokal Karat (ADR 0001): menggantikan GitHub Actions, dijalankan di server dev.
#
#   scripts/ci.sh            tahap cepat: rust + audit (dipanggil hook pre-push)
#   scripts/ci.sh full       oracle-up (+ Redis Karat) lebih dulu, lalu tahap cepat + e2e oracle + difftest + e2e Karat
#   scripts/ci.sh <tahap>... tahap tertentu: rust audit oracle e2e-oracle difftest difftest-self e2e-karat
#
# Tahap rust menjalankan uji integrasi DB (`KARAT_TEST_SITES`) terhadap DB `karat_citest` yang dipulihkan dari
# snapshot setiap run, bila MariaDB oracle dan Redis Karat jalan (KARAT_CI_DB_TESTS=0 mematikan).
#
# Tahap difftest dan e2e-karat menyalakan Karat sendiri (scripts/difftest.sh, scripts/e2e-karat.sh)
# setelah memulihkan database dari snapshot. Karat yang belum lengkap memang gagal di sana. Keduanya
# mensyaratkan Redis Karat (127.0.0.1:6320, M2-D1) menjawab PING: Karat fail-open, jadi Redis mati tidak
# terlihat sebagai error.
#
# Hasil dinilai untuk commit HEAD, jadi working tree wajib bersih (CI_ALLOW_DIRTY=1 untuk
# mencoba saat mengembangkan). Log per tahap di target/ci/<waktu>/, ringkasan di
# target/ci/history.tsv.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

stages=("$@")
[ ${#stages[@]} -eq 0 ] && stages=(rust audit)
# oracle lebih dulu supaya uji integrasi DB di tahap rust selalu punya MariaDB (oracle-up idempoten).
[ "${stages[*]}" = full ] && stages=(oracle rust audit e2e-oracle difftest e2e-karat)
# Milestone gerbang: skenario difftest di atasnya dilaporkan, tetapi tidak menentukan hasil tahap. Bawaan M3 sejak
# penutupan M3 (Gerbang 4, K23 docs/m3/handoff-keputusan.md; sebelumnya M2 sejak plan M2-D14); naikkan saat
# acceptance milestone berikutnya menjadi gerbang.
MILESTONE="${KARAT_MILESTONE:-M3}"
# Property test filter (M2-D15, `karat-difftest --property N`): jumlah kasus sah untuk self-check (oracle vs oracle)
# dan oracle vs Karat; 0 mematikan. Jalan di proses karat-difftest yang sama tepat setelah pemulihan DB, sebelum
# skenario. Gerbangnya mengikuti MILESTONE (property = acceptance M2): selama gerbang M1 kegagalan Karat hanya
# dilaporkan, kegagalan self-check selalu menggagalkan tahap.
PROPERTY_SELF_CASES="${KARAT_PROPERTY_SELF_CASES:-200}"
PROPERTY_CASES="${KARAT_PROPERTY_CASES:-1000}"

if [ -n "$(git status --porcelain)" ] && [ "${CI_ALLOW_DIRTY:-0}" != 1 ]; then
  echo "ci: working tree tidak bersih; commit dulu atau CI_ALLOW_DIRTY=1" >&2
  git status --short >&2
  exit 2
fi

rev="$(git rev-parse --short HEAD)"
[ -n "$(git status --porcelain)" ] && rev="$rev-dirty"

# Penjaga disk: pangkas hash build basi bila sisa disk root menipis (scripts/prune-target.sh).
scripts/prune-target.sh || true
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
logdir="target/ci/$stamp"
mkdir -p "$logdir"

stage_rust() {
  # Test integrasi DB memakai site dev bila ada (make karat-env); tanpa itu test tersebut dilewati.
  [ -d var/sites ] && export KARAT_SITES="$PWD/var/sites"
  # Uji integrasi Redis (prefix acak `karat_test_<pid>_<n>|`, dihapus sesudahnya) memakai Redis Karat. Tanpa
  # Redis (mis. Docker tidak ada) uji itu dilewati dengan pesan, bukan gagal.
  if ensure_karat_redis; then
    export KARAT_TEST_REDIS="$KARAT_REDIS_URL"
  else
    echo "PERINGATAN: Redis Karat tidak jalan; uji integrasi Redis dilewati"
  fi
  # Uji integrasi DB (`crates/*/tests/*_db.rs`, golden oracle yang membaca DB snapshot) memakai DB sendiri yang
  # dipulihkan dari snapshot setiap run, terpisah dari karat_dev dan karat_difftest. Sebelum penutupan M2
  # KARAT_TEST_SITES tidak diset di sini, jadi uji itu dilewati diam-diam. Uji ini menulis sesi dan Activity Log
  # (auth_db), jadi DB-nya tidak boleh dipakai difftest pada saat yang sama.
  if [ "${KARAT_CI_DB_TESTS:-1}" = 1 ] && [ -n "${KARAT_TEST_REDIS:-}" ] && oracle_running; then
    restore_karat_db karat_citest var/sites-citest
    export KARAT_TEST_SITES="$PWD/var/sites-citest"
  else
    echo "PERINGATAN: uji integrasi DB dilewati (oracle atau Redis Karat tidak jalan, atau KARAT_CI_DB_TESTS=0)"
  fi
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  # Gerbang registri stub (K8, errata E-15): crates/karat-cli/tests/stub_registry.rs gagal bila ada baris
  # docs/stubs.md yang kolom "Dihapus di"-nya memuat milestone <= gerbang. Bawaannya sama dengan MILESTONE.
  export KARAT_STUB_GATE="${KARAT_STUB_GATE:-$MILESTONE}"
  echo "gerbang registri stub: KARAT_STUB_GATE=$KARAT_STUB_GATE"
  cargo test --workspace
  # Validasi skema skenario saja; perbandingan dengan server ada di tahap difftest.
  cargo run -q -p karat-difftest -- --check scenarios
  # Skenario matriks scenarios/read/filter/ wajib sama dengan hasil generator (docs/m2/plan.md S10).
  cargo run -q -p karat-difftest -- gen --check
  cargo build -q -p karat-cli
  # Smoke: karat serve menjawab ping lalu berhenti rapi saat SIGTERM. Site dipilih dari Host
  # (FR-SITE-2), jadi ping memakai site karat.localhost dari var/sites; tanpa var/sites (belum
  # make karat-env) hanya dicek bahwa server menjawab HTTP.
  local port=18021 host=karat.localhost
  KARAT_BIND="127.0.0.1:$port" target/debug/karat serve &
  local pid=$!
  local body expect
  local curl_retry=(--retry 30 --retry-delay 1 --retry-connrefused --retry-all-errors)
  if [ -f "var/sites/$host/site_config.json" ]; then
    expect='{"message":"pong"}'
    body="$(curl -fsS "${curl_retry[@]}" -H "Host: $host" "http://127.0.0.1:$port/api/method/ping")" ||
      { kill "$pid"; return 1; }
  else
    expect='HTTP 404'
    body="$(curl -sS "${curl_retry[@]}" -o /dev/null -w 'HTTP %{http_code}' -H "Host: $host" \
      "http://127.0.0.1:$port/api/method/ping")" || { kill "$pid"; return 1; }
  fi
  kill -TERM "$pid"
  wait "$pid"
  echo "ping: $body"
  test "$body" = "$expect"
}

stage_audit() {
  command -v cargo-deny >/dev/null || { echo "cargo-deny belum terpasang: cargo install --locked cargo-deny"; return 1; }
  command -v cargo-audit >/dev/null || { echo "cargo-audit belum terpasang: cargo install --locked cargo-audit"; return 1; }
  cargo deny check
  cargo audit
}

stage_oracle() {
  make oracle-up
  make redis-up
}
stage_e2e-oracle() { make e2e TARGET=oracle; }
# Skenario wajib lulus terhadap oracle (self-check) dan dipakai menilai Karat (oracle vs Karat).
# Self-check memulihkan oracle dan menyiapkan DB pristine lebih dulu (DIFFTEST_RESTORE=all): skenario
# `isolation: reset` (H8) berjalan berurutan dengan reset; tanpa pemulihan hasilnya TIDAK-DIJALANKAN (gagal).
stage_difftest-self() {
  DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --property "$PROPERTY_SELF_CASES"
}
# Nomor milestone gerbang (M3 -> 3).
milestone_num() { local m="${MILESTONE#M}"; [[ "$m" =~ ^[0-9]+$ ]] && echo "$m" || echo 0; }
# history_line NAMA HASIL: baris tambahan target/ci/history.tsv untuk bagian tahap (uji paralel, bolak-balik).
history_line() { printf '%s\t%s\t%s\t%s\t-\n' "$stamp" "$rev" "$1" "$2" >>target/ci/history.tsv; }
# Tahap difftest (docs/m3/plan.md S4). Sejak gerbang M3:
#  1. restore_oracle + ensure_pristine_db, 2. self-check, 3. pulihkan lagi oracle dan DB Karat, 4. oracle vs Karat
#  + dbdiff penuh, 5. uji paralel P1-P4 oracle dan Karat (P1 bergerbang), 6. Karat dihentikan (difftest.sh),
#  7. uji bolak-balik DB karat_difftest. Sebelum M3: langkah 1-4 tanpa dbdiff penuh.
stage_difftest() {
  local rc=0
  ensure_karat_redis
  DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --property "$PROPERTY_SELF_CASES" || rc=1
  if [ "$(milestone_num)" -ge 3 ]; then
    local par="$logdir/parallel.tsv" r
    : >"$par"
    DIFFTEST_RESTORE=all DIFFTEST_FULL_DBDIFF=1 DIFFTEST_PARALLEL="p1 p2 p3 p4" DIFFTEST_PARALLEL_OUT="$par" \
      scripts/difftest.sh --milestone "$MILESTONE" --property "$PROPERTY_CASES" || rc=1
    while IFS=$'\t' read -r v t r; do
      history_line "difftest:parallel-$v-$t" "$([ "$r" = LULUS ] && echo ok || echo GAGAL)"
    done <"$par"
    if ROUNDTRIP_LOG_DIR="$logdir/roundtrip" scripts/roundtrip.sh "${DIFFTEST_DB:-karat_difftest}"; then
      history_line difftest:roundtrip ok
    else
      history_line difftest:roundtrip GAGAL
      rc=1
    fi
  else
    scripts/difftest.sh --milestone "$MILESTONE" --property "$PROPERTY_CASES" || rc=1
  fi
  return "$rc"
}
stage_e2e-karat() {
  ensure_karat_redis
  scripts/e2e-karat.sh
}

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
