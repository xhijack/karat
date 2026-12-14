#!/usr/bin/env bash
# Playwright untuk semua spec (docs/m4/plan.md M4-D3, docs/m5/plan.md M5-D3). Dipakai target `e2e` di Makefile dan
# scripts/e2e-karat.sh; dijalankan dari direktori e2e/.
#
# Gerbang CI bawaan M4 (S18, H8, M4-D23; K-G4-7): spec `@M4` bergerbang di kedua target. Spec M5 bertag `@M5`
# (`{ tag: '@M5' }`) mengikuti M5-D3 selama KARAT_MILESTONE < M5:
#  - TARGET=oracle: semua spec (termasuk `@M5`) bergerbang dalam satu run (spec wajib lulus di oracle);
#  - TARGET=karat: `--grep-invert @M5` bergerbang (exit skrip = exit run ini), lalu `--grep @M5 --pass-with-no-tests`
#    dalam mode laporan: exit-nya dicatat di ringkasan (`m5_mode laporan`, `m5_rc`) dan tidak menentukan exit skrip;
#  - KARAT_MILESTONE >= M5: satu run, semua spec bergerbang (`m5_mode bergerbang`). S26b menghapus cabang laporan.
# Cabang mode laporan `@M4` lama sudah dihapus S18 (`git show 39ba4b0:e2e/scripts/run-tagged.sh`).
#
# Ringkasan ditulis ke E2E_M4_REPORT (bila diisi; scripts/e2e-karat.sh: target/e2e-karat/m4-report.txt) sebagai
# baris `kunci<TAB>nilai` untuk scripts/ci.sh: target, milestone, mode (`bergerbang` untuk run yang menentukan exit),
# gating_rc, m5_mode (`laporan`/`bergerbang`), m5_rc (exit run laporan `@M5`, `-` bila tidak ada). scripts/ci.sh
# menggagalkan tahap e2e-karat di gerbang >= M4 bila `mode` bukan `bergerbang`, dan mencatat `e2e-karat:m5 laporan`
# di target/ci/history.tsv. Argumen diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."

target="${TARGET:-oracle}"
milestone="${KARAT_MILESTONE:-M4}"
report="${E2E_M4_REPORT:-}"
mnum="${milestone#M}"
[[ "$mnum" =~ ^[0-9]+$ ]] || mnum=0

rc=0
m5_mode=bergerbang
m5_rc=-
if [ "$target" = karat ] && [ "$mnum" -lt 5 ]; then
  m5_mode=laporan
  npx playwright test --grep-invert @M5 "$@" || rc=$?
  m5_rc=0
  # G1 M5: batas run bergerbang di log Karat untuk H9 (scripts/e2e-karat.sh). E2E_H9_LOGS = path log Karat (dipisah
  # spasi), E2E_H9_MARK = berkas `<log><TAB><ukuran byte>`: baris log sesudah ukuran ini milik run laporan `@M5` dan
  # tidak menentukan putusan H9 gerbang < M5 (M5-D3), tetapi tetap dilaporkan.
  if [ -n "${E2E_H9_MARK:-}" ] && [ -n "${E2E_H9_LOGS:-}" ]; then
    : >"$E2E_H9_MARK"
    for h9_log in $E2E_H9_LOGS; do
      printf '%s\t%s\n' "$h9_log" "$(wc -c <"$h9_log" 2>/dev/null || echo 0)" >>"$E2E_H9_MARK"
    done
  fi
  # Laporan JSON run laporan terpisah (`<E2E_JSON_REPORT tanpa .json>.m5.json`) supaya tidak menimpa run bergerbang.
  E2E_JSON_REPORT="${E2E_JSON_REPORT:+${E2E_JSON_REPORT%.json}.m5.json}" \
    npx playwright test --grep @M5 --pass-with-no-tests "$@" || m5_rc=$?
  echo "run-tagged: spec @M5 TARGET=karat mode laporan (KARAT_MILESTONE=$milestone < M5, M5-D3): exit $m5_rc tidak menentukan hasil"
else
  npx playwright test "$@" || rc=$?
fi
if [ -n "$report" ]; then
  mkdir -p "$(dirname "$report")"
  printf 'target\t%s\nmilestone\t%s\nmode\tbergerbang\ngating_rc\t%s\nm5_mode\t%s\nm5_rc\t%s\n' \
    "$target" "$milestone" "$rc" "$m5_mode" "$m5_rc" >"$report"
fi
exit "$rc"
