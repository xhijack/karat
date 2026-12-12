#!/usr/bin/env bash
# Playwright TARGET=oracle di luar CI (docs/m4/plan.md S4, M4-D21 b dan c). Dipakai agen dan pengembang yang
# menjalankan spec ke oracle hidup:
#
#   1. kunci BERSAMA oracle (`oracle_lock_shared`, scripts/harness.sh): menunggu jendela pemulihan gerbang selesai
#      dan menahan jendela baru selama run;
#   2. kunci Playwright /tmp/karat-e2e-oracle.lock (eksklusif): satu run Playwright ke oracle sekaligus, karena
#      spec login sebagai user uji yang sama (workers: 1, lihat e2e/playwright.config.ts);
#   3. `npx playwright test` di e2e/ dengan TARGET=oracle dan penjaga counter globalSetup dipaksa aktif
#      (E2E_COUNTER_GUARD=1): run gagal "counter oracle bergeser" bila tabSeries, counter Document Naming Rule,
#      sequence autoincrement, jumlah Dashboard Settings atau User Permission, atau ringkasan dokumen seed snapshot
#      (review G3 A-5, crates/karat-difftest/data/seed-docs.txt) berubah.
#
# Pakai:  scripts/e2e-oracle-local.sh [argumen npx playwright test ...]
#   tanpa argumen: --project=desk --grep @M4 (draf spec M4; spec lama desk-slice meninggalkan dokumen e2e-).
# Env: E2E_ORACLE_LOCK (bawaan /tmp/karat-e2e-oracle.lock), E2E_ORACLE_LOCK_WAIT (detik, bawaan 1800),
#      ORACLE_LOCK_WAIT (kunci bersama, lihat harness.sh), ORACLE_URL (bawaan http://oracle.localhost:8020).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

oracle_running || { echo "oracle belum jalan (make oracle-up hanya oleh agen gerbang)" >&2; exit 2; }
make -s e2e/node_modules
oracle_lock_shared || exit 2

lock="${E2E_ORACLE_LOCK:-/tmp/karat-e2e-oracle.lock}"
wait="${E2E_ORACLE_LOCK_WAIT:-1800}"
case "$wait" in '' | *[!0-9]*) echo "E2E_ORACLE_LOCK_WAIT bukan angka: '$wait'" >&2; exit 2 ;; esac
exec {e2e_fd}>>"$lock"
if ! flock -n "$e2e_fd"; then
  echo "run Playwright oracle lain memegang $lock; menunggu paling lama $wait detik" >&2
  flock -w "$wait" "$e2e_fd" || { echo "kunci $lock tidak didapat dalam $wait detik" >&2; exit 2; }
fi

[ $# -gt 0 ] || set -- --project=desk --grep @M4
cd e2e
rc=0
TARGET=oracle E2E_COUNTER_GUARD=1 npx playwright test "$@" || rc=$?
exit "$rc"
