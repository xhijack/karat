#!/usr/bin/env bash
# Uji ringkasan e2e-karat yang dibaca scripts/ci.sh (review G1 B-7). Tanpa Karat, oracle, atau Playwright:
#  1. `stage_e2e-karat` (diambil apa adanya dari scripts/ci.sh) dijalankan di direktori sementara dengan
#     scripts/e2e-karat.sh tiruan. Laporan lama di direktori log tidak boleh terbaca bila skrip keluar dini, dan
#     E2E_KARAT_LOG_DIR dihormati.
#  2. scripts/e2e-karat.sh asli dipanggil dengan port A = port B (titik keluar paling awal): laporan lama di
#     E2E_KARAT_LOG_DIR harus sudah terhapus.
#  3. e2e/scripts/run-tagged.sh dengan `npx` tiruan: mode bergerbang keluar dengan kode Playwright (temuan G3).
#  4. H9 e2e-karat.sh (review G3 E-4): h9_two_process_selected dan h9_scan diambil apa adanya dengan `npx` tiruan dan
#     log tiruan. Tanpa argumen dan dengan argumen yang memilih desk-realtime-two.spec.ts (atau `--list` gagal) butir
#     log B tetap wajib; `--grep www-login` melewatinya, tetapi baris 'Karat M1:' tetap isu.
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

# --- 4. H9 e2e-karat.sh: butir log B hanya bila spec dua proses terpilih (review G3 E-4) -----------------------------
h9fn="$(sed -n '/^h9_two_process_selected() {/,/^}/p; /^h9_scan() {/,/^}/p' scripts/e2e-karat.sh)"
for f in h9_two_process_selected h9_scan; do
  grep -q "^$f() {" <<<"$h9fn" || { echo "$f tidak ditemukan di scripts/e2e-karat.sh" >&2; exit 1; }
done
h9="$tmp/h9"
mkdir -p "$h9/repo/e2e" "$h9/bin" "$h9/logs"
# `npx playwright test --list ...` tiruan: daftar menurut argumen --grep; FAKE_LIST_RC menggagalkan; setiap panggilan
# dicatat.
cat >"$h9/bin/npx" <<'EOF2'
#!/usr/bin/env bash
echo "$*" >>"$H9_CALLS"
[ "${FAKE_LIST_RC:-0}" = 0 ] || exit "$FAKE_LIST_RC"
echo "Listing tests:"
case "$*" in
  *"dua proses"* | *realtime*) echo "  [desk] › desk-realtime-two.spec.ts:65:1 › dua proses: list_update" ;;
  *www-login*) echo "  [www] › www-login.spec.ts:7:1 › /login dan asetnya tanpa error" ;;
esac
EOF2
chmod +x "$h9/bin/npx"
export H9_CALLS="$h9/calls"
selected() {
  (
    cd "$h9/repo"
    eval "$h9fn"
    PATH="$h9/bin:$PATH"
    if h9_two_process_selected "$@"; then echo ya; else echo tidak; fi
  )
}
: >"$H9_CALLS"
check "4 tanpa argumen: log B wajib" "$(selected)" ya
check "4 tanpa argumen: tanpa --list" "$(wc -l <"$H9_CALLS" | tr -d ' ')" 0
check "4 --grep www-login: log B dilewati" "$(selected --grep www-login)" tidak
check "4 --list memakai argumen run dan project" "$(tail -n 1 "$H9_CALLS")" \
  "playwright test --list --project=reach --project=www --project=desk --grep www-login"
check "4 --grep 'dua proses': log B wajib" "$(selected --grep 'dua proses')" ya
check "4 --grep realtime: log B wajib" "$(selected --grep realtime)" ya
check "4 --list gagal: log B wajib" "$(FAKE_LIST_RC=1 selected --grep www-login)" ya
scan() {
  (
    eval "$h9fn"
    h9_scan "$h9/logs" "$h9/logs/a.log" "$h9/logs/b.log" "$1" 2>/dev/null | wc -l | tr -d ' '
  )
}
: >"$h9/logs/a.log"
: >"$h9/logs/b.log"
check "4 log B kosong, wajib: dua isu" "$(scan 1)" 2
check "4 log B kosong, dilewati: nol isu" "$(scan 0)" 0
printf '%s\n' '{"path":"/socket.io/"}' '{"path":"/api/method/frappe.desk.form.load.getdoc"}' >"$h9/logs/b.log"
check "4 log B lengkap: nol isu" "$(scan 1)" 0
echo 'Karat M1: x belum didukung' >"$h9/logs/a.log"
check "4 'Karat M1:' tetap isu walau log B dilewati" "$(scan 0)" 1

echo "ci-e2e-report-test: $pass lulus, $fail gagal"
[ "$fail" = 0 ]
