#!/usr/bin/env bash
# Playwright dengan tag `@M4` (docs/m4/plan.md M4-D3, S4 H9). Dipakai target `e2e` di Makefile dan
# scripts/e2e-karat.sh; dijalankan dari direktori e2e/.
#
# - TARGET=oracle, atau KARAT_MILESTONE >= M4: satu run semua spec, bergerbang (spec wajib lulus di oracle; sejak M4
#   spec @M4 bergerbang di Karat juga).
# - TARGET=karat dan KARAT_MILESTONE < M4 (bawaan M3, sama dengan scripts/ci.sh): `--grep-invert @M4` bergerbang,
#   lalu `--grep @M4` dalam mode laporan (exit diabaikan).
#
# Ringkasan ditulis ke E2E_M4_REPORT (bila diisi; scripts/e2e-karat.sh: target/e2e-karat/m4-report.txt) sebagai
# baris `kunci<TAB>nilai` untuk scripts/ci.sh: target, milestone, mode, gating_rc, m4_rc, m4_passed, m4_failed,
# m4_flaky, m4_skipped, dan satu baris `m4_fail<TAB><judul>` per test @M4 yang gagal.
# Argumen diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."

target="${TARGET:-oracle}"
milestone="${KARAT_MILESTONE:-M3}"
m="${milestone#M}"
[[ "$m" =~ ^[0-9]+$ ]] || m=0
report="${E2E_M4_REPORT:-}"

json="$(mktemp "${TMPDIR:-/tmp}/karat-e2e-m4.XXXXXX.json")"
trap 'rm -f "$json"' EXIT

summary() { # summary FILE_JSON: cetak passed failed flaky skipped dan judul yang gagal
  node -e '
    const fs = require("node:fs");
    let r = {};
    try { r = JSON.parse(fs.readFileSync(process.argv[1], "utf8")); } catch {}
    const s = r.stats ?? {};
    console.log(`m4_passed\t${s.expected ?? 0}`);
    console.log(`m4_failed\t${s.unexpected ?? 0}`);
    console.log(`m4_flaky\t${s.flaky ?? 0}`);
    console.log(`m4_skipped\t${s.skipped ?? 0}`);
    const walk = (suite, path) => {
      for (const sp of suite.specs ?? []) {
        for (const t of sp.tests ?? []) {
          if (t.status === "unexpected") console.log(`m4_fail\t${[...path, sp.title].join(" > ")}`);
        }
      }
      for (const c of suite.suites ?? []) walk(c, [...path, c.title]);
    };
    for (const s of r.suites ?? []) walk(s, [s.title]);
  ' "$1"
}

write_report() {
  [ -n "$report" ] || return 0
  mkdir -p "$(dirname "$report")"
  {
    printf 'target\t%s\nmilestone\t%s\nmode\t%s\ngating_rc\t%s\nm4_rc\t%s\n' "$target" "$milestone" "$1" "$2" "$3"
    # `if`, bukan `[ ... ] && summary`: pada mode bergerbang ekspresi itu bernilai 1, sehingga write_report gagal dan
    # `set -e` menghentikan skrip dengan exit 1 walau semua tes lulus (temuan G3, TARGET=karat KARAT_MILESTONE=M4).
    if [ "$1" = laporan ]; then summary "$json"; fi
  } >"$report"
}

if [ "$target" != karat ] || [ "$m" -ge 4 ]; then
  rc=0
  npx playwright test "$@" || rc=$?
  write_report bergerbang "$rc" -
  exit "$rc"
fi

rc=0
npx playwright test --grep-invert @M4 "$@" || rc=$?
m4=0
PLAYWRIGHT_JSON_OUTPUT_FILE="$json" npx playwright test --grep @M4 --pass-with-no-tests --reporter=list,json "$@" ||
  m4=$?
write_report laporan "$rc" "$m4"
echo "e2e @M4 (mode laporan, KARAT_MILESTONE=$milestone): exit $m4 diabaikan"
[ -z "$report" ] || cat "$report"
exit "$rc"
