#!/usr/bin/env bash
# Uji ringkasan e2e-karat yang dibaca scripts/ci.sh (review G1 B-7). Tanpa Karat, oracle, atau Playwright:
#  1. `stage_e2e-karat` (diambil apa adanya dari scripts/ci.sh) dijalankan di direktori sementara dengan
#     scripts/e2e-karat.sh tiruan. Laporan lama di direktori log tidak boleh terbaca bila skrip keluar dini, dan
#     E2E_KARAT_LOG_DIR dihormati.
#  2. scripts/e2e-karat.sh asli dipanggil dengan port A = port B (titik keluar paling awal): laporan lama di
#     E2E_KARAT_LOG_DIR harus sudah terhapus.
# Pemakaian: scripts/ci-e2e-report-test.sh (exit 0 = lulus).
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/ci-e2e-report-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
pass=0
fail=0
check() {
  if [ "$2" = "$3" ]; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "GAGAL: $1: dapat [$2], harap [$3]" >&2
  fi
}

# --- 1. stage_e2e-karat dari ci.sh -------------------------------------------------------------------------------
fn="$(sed -n '/^summary_get() {/p; /^stage_e2e-karat() {/,/^}/p' scripts/ci.sh)"
[ -n "$fn" ] || { echo "stage_e2e-karat tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
sandbox="$tmp/repo"
mkdir -p "$sandbox/scripts" "$sandbox/target/e2e-karat" "$sandbox/target/ci"
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
# Tiruan: FAKE_RC = kode keluar; FAKE_WRITE=1 menulis ringkasan baru ke direktori log.
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
if [ "${FAKE_WRITE:-0}" = 1 ]; then
  mkdir -p "$dir"
  printf 'mode\tlaporan\nm4_passed\t3\nm4_failed\t0\n' >"$dir/m4-report.txt"
fi
exit "${FAKE_RC:-0}"
EOF
chmod +x "$sandbox/scripts/e2e-karat.sh"
stale='mode\tlaporan\nm4_passed\t1\nm4_failed\t5\n'
run_stage() {
  (
    cd "$sandbox"
    eval "$fn"
    ensure_karat_redis() { :; }
    history_line() { printf '%s\t%s\n' "$1" "$2" >>target/ci/history.tsv; }
    logdir="$sandbox/target/ci"
    rc=0
    stage_e2e-karat || rc=$?
    echo "$rc"
  )
}

# 1a. Keluar dini (rc 2) dengan laporan lama di direktori bawaan: tanpa ringkasan, laporan lama terhapus.
printf "$stale" >"$sandbox/target/e2e-karat/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_RC=2 run_stage)"
check "1a rc" "$rc" 2
check "1a history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:m4\ttanpa ringkasan')"
check "1a laporan lama dihapus" "$([ -e "$sandbox/target/e2e-karat/m4-report.txt" ] && echo ada || echo hilang)" hilang

# 1b. Laporan baru ditulis skrip: dibaca.
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_WRITE=1 run_stage)"
check "1b rc" "$rc" 0
check "1b history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:m4\tlaporan 3 lulus 0 gagal')"

# 1c. E2E_KARAT_LOG_DIR: laporan lama di direktori itu tidak terbaca, laporan baru dibaca dari sana.
custom="$tmp/log-pribadi"
mkdir -p "$custom"
printf "$stale" >"$custom/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_RC=2 run_stage)"
check "1c rc" "$rc" 2
check "1c history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:m4\ttanpa ringkasan')"
: >"$sandbox/target/ci/history.tsv"
rm -f "$sandbox/target/e2e-karat/m4-report.txt"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_WRITE=1 run_stage)"
check "1c laporan baru" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:m4\tlaporan 3 lulus 0 gagal')"
check "1c salinan log" "$(cut -f2 "$sandbox/target/ci/e2e-karat-m4-report.txt" | head -1)" laporan

# --- 2. e2e-karat.sh asli: laporan lama terhapus sebelum titik keluar paling awal ----------------------------------
early="$tmp/log-dini"
mkdir -p "$early"
printf "$stale" >"$early/m4-report.txt"
rc=0
E2E_KARAT_PORT=1 E2E_KARAT_PORT_B=1 E2E_KARAT_LOG_DIR="$early" "$root/scripts/e2e-karat.sh" >/dev/null 2>&1 || rc=$?
check "2 rc" "$rc" 2
check "2 laporan lama dihapus" "$([ -e "$early/m4-report.txt" ] && echo ada || echo hilang)" hilang

# --- 3. e2e/scripts/run-tagged.sh asli dengan `npx` tiruan (temuan G3) ----------------------------------------------
# Mode bergerbang (TARGET=karat, KARAT_MILESTONE >= M4) dengan E2E_M4_REPORT: exit sama dengan exit Playwright. Dulu
# write_report gagal (`[ mode = laporan ] && summary` bernilai 1 di bawah `set -e`), sehingga run yang lulus keluar 1.
rt="$tmp/rt"
mkdir -p "$rt/e2e/scripts" "$rt/bin"
cp "$root/e2e/scripts/run-tagged.sh" "$rt/e2e/scripts/"
printf '#!/usr/bin/env bash\nexit "${FAKE_NPX_RC:-0}"\n' >"$rt/bin/npx"
chmod +x "$rt/bin/npx"
for want in 0 1; do
  rc=0
  PATH="$rt/bin:$PATH" FAKE_NPX_RC="$want" TARGET=karat KARAT_MILESTONE=M4 E2E_M4_REPORT="$rt/m4-report.txt" \
    bash "$rt/e2e/scripts/run-tagged.sh" >/dev/null 2>&1 || rc=$?
  check "3 bergerbang npx=$want rc" "$rc" "$want"
  check "3 bergerbang npx=$want gating_rc" "$(awk -F'\t' '$1 == "gating_rc" {print $2}' "$rt/m4-report.txt")" "$want"
done

echo "ci-e2e-report-test: $pass lulus, $fail gagal"
[ "$fail" = 0 ]
