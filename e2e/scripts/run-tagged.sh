#!/usr/bin/env bash
# Playwright untuk semua spec, termasuk yang bertag `@M4` (docs/m4/plan.md M4-D3, S4 H9). Dipakai target `e2e` di
# Makefile dan scripts/e2e-karat.sh; dijalankan dari direktori e2e/.
#
# Sejak penutupan M4 (S18, H8, M4-D23; docs/m4/decisions.md K-G4-7) gerbang CI bawaan adalah M4, jadi spec `@M4`
# bergerbang di kedua target dalam satu run. Cabang mode laporan (`--grep-invert @M4` bergerbang lalu `--grep @M4`
# dengan exit diabaikan bila TARGET=karat dan KARAT_MILESTONE < M4) dihapus: tidak ada lagi jalur yang menjalankan
# spec tanpa menilai hasilnya, apa pun nilai KARAT_MILESTONE. Riwayatnya ada di git (`git show 39ba4b0:e2e/scripts/run-tagged.sh`).
#
# Ringkasan ditulis ke E2E_M4_REPORT (bila diisi; scripts/e2e-karat.sh: target/e2e-karat/m4-report.txt) sebagai
# baris `kunci<TAB>nilai` untuk scripts/ci.sh: target, milestone, mode (selalu `bergerbang`), gating_rc. scripts/ci.sh
# menggagalkan tahap e2e-karat di gerbang >= M4 bila `mode` bukan `bergerbang` (ringkasan dari versi lama skrip ini).
# Argumen diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."

target="${TARGET:-oracle}"
milestone="${KARAT_MILESTONE:-M4}"
report="${E2E_M4_REPORT:-}"

rc=0
npx playwright test "$@" || rc=$?
if [ -n "$report" ]; then
  mkdir -p "$(dirname "$report")"
  printf 'target\t%s\nmilestone\t%s\nmode\tbergerbang\ngating_rc\t%s\n' "$target" "$milestone" "$rc" >"$report"
fi
exit "$rc"
