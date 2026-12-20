#!/usr/bin/env bash
# Playwright untuk semua spec (docs/m4/plan.md M4-D3, docs/m5/plan.md M5-D3). Dipakai target `e2e` di Makefile dan
# scripts/e2e-karat.sh; dijalankan dari direktori e2e/.
#
# Sejak penutupan M5 (S26b, M5-D3; docs/m5/plan.md bagian 3.2 S26) gerbang CI bawaan adalah M5, jadi spec `@M4` dan
# `@M5` bergerbang di kedua target dalam satu run. Cabang mode laporan `@M5` (TARGET=karat dan KARAT_MILESTONE < M5:
# `--grep-invert @M5` bergerbang lalu `--grep @M5 --pass-with-no-tests` dengan exit dicatat `m5_rc` tanpa menentukan
# exit skrip, plus batas log H9 E2E_H9_MARK) dihapus: tidak ada lagi jalur yang menjalankan spec tanpa menilai hasilnya,
# apa pun nilai KARAT_MILESTONE. Riwayatnya ada di git (`git show 00c0ffe:e2e/scripts/run-tagged.sh`; cabang `@M4`
# lama: `git show 39ba4b0:e2e/scripts/run-tagged.sh`, dihapus S18).
#
# Ringkasan ditulis ke E2E_M4_REPORT (bila diisi; scripts/e2e-karat.sh: target/e2e-karat/m4-report.txt) sebagai
# baris `kunci<TAB>nilai` untuk scripts/ci.sh: target, milestone, mode (selalu `bergerbang`), gating_rc. scripts/ci.sh
# menggagalkan tahap e2e-karat di gerbang >= M4 bila `mode` bukan `bergerbang` (ringkasan dari versi lama skrip ini).
# Argumen diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."

target="${TARGET:-oracle}"
milestone="${KARAT_MILESTONE:-M5}"
report="${E2E_M4_REPORT:-}"

rc=0
npx playwright test "$@" || rc=$?
if [ -n "$report" ]; then
  mkdir -p "$(dirname "$report")"
  printf 'target\t%s\nmilestone\t%s\nmode\tbergerbang\ngating_rc\t%s\n' "$target" "$milestone" "$rc" >"$report"
fi
exit "$rc"
