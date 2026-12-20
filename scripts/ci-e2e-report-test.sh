#!/usr/bin/env bash
# Uji ringkasan e2e-karat yang dibaca scripts/ci.sh (review G1 B-7). Tanpa Karat, oracle, atau Playwright:
#  1. `stage_e2e-karat` (diambil apa adanya dari scripts/ci.sh) dijalankan di direktori sementara dengan
#     scripts/e2e-karat.sh tiruan. Laporan lama di direktori log tidak boleh terbaca bila skrip keluar dini, dan
#     E2E_KARAT_LOG_DIR dihormati. Sejak S18 (H8, gerbang bawaan M4) cabang mode laporan `e2e-karat:m4` tidak ada lagi:
#     di gerbang >= M4 ringkasan yang tidak bergerbang, H9 yang tidak tegas, atau run lulus tanpa ringkasan
#     menggagalkan tahap.
#  2. scripts/e2e-karat.sh asli dipanggil dengan port A = port B (titik keluar paling awal): laporan lama di
#     E2E_KARAT_LOG_DIR harus sudah terhapus.
#  3. e2e/scripts/run-tagged.sh dengan `npx` tiruan: tanpa cabang `@M4` (temuan G3, S18) dan tanpa cabang `@M5` (S26b,
#     M5-D3: bawaan gerbang M5; dulu TARGET=karat dengan KARAT_MILESTONE < M5 menjalankan `--grep-invert @M5` bergerbang
#     lalu `--grep @M5` dalam mode laporan). Semua kombinasi TARGET/KARAT_MILESTONE = satu run bergerbang; stage_e2e-karat
#     tidak lagi mencatat `e2e-karat:m5` walau ringkasan versi lama memuat `m5_mode laporan`.
#  4. H9 e2e-karat.sh (review G3 E-4): h9_two_process_selected dan h9_scan diambil apa adanya dengan `npx` tiruan dan
#     log tiruan. Tanpa argumen dan dengan argumen yang memilih desk-realtime-two.spec.ts (atau `--list` gagal) butir
#     log B tetap wajib; `--grep www-login` melewatinya, tetapi baris 'Karat M1:' tetap isu.
#  5. Putusan H9 e2e-karat.sh (review G4 C-5): isu + gerbang >= M4 -> rc 1 dan 'H9 GAGAL'; isu + M3 -> rc 0 dan baris
#     laporan; tanpa isu -> rc 0. Diambil dari fungsi `h9_verdict MNUM MILESTONE ISSUE...` bila ada (usulan C-5), selain
#     itu dari blok `if [ ${#h9[@]} -gt 0 ]; then ... fi` badan skrip, apa adanya. Melemahkan ambang (mis. `-ge 4`
#     menjadi `-ge 99`) membuat kasus ini gagal.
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
fn="$(sed -n '/^summary_get() {/p; /^milestone_num() {/p; /^stage_e2e-karat() {/,/^}/p;
  /^acceptance_history() {/,/^}/p' scripts/ci.sh)"
for f in summary_get milestone_num stage_e2e-karat acceptance_history; do
  grep -q "^$f() {" <<<"$fn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
sandbox="$tmp/repo"
mkdir -p "$sandbox/scripts" "$sandbox/target/e2e-karat" "$sandbox/target/ci"
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
# Tiruan: FAKE_RC = kode keluar; FAKE_WRITE=1 menulis ringkasan baru ke direktori log (FAKE_MODE, FAKE_H9_MODE).
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
if [ "${FAKE_WRITE:-0}" = 1 ]; then
  mkdir -p "$dir"
  printf 'target\tkarat\nmode\t%s\ngating_rc\t0\nh9_mode\t%s\nh9_issues\t0\n' "${FAKE_MODE:-bergerbang}" \
    "${FAKE_H9_MODE:-tegas}" >"$dir/m4-report.txt"
fi
exit "${FAKE_RC:-0}"
EOF
chmod +x "$sandbox/scripts/e2e-karat.sh"
stale='mode\tlaporan\nm4_passed\t1\nm4_failed\t5\nh9_mode\tlaporan\nh9_issues\t7\n'
# run_stage: stage_e2e-karat di gerbang FAKE_MILESTONE (bawaan M4: kasus 1a-1e menguji cabang gerbang M4 tanpa syarat
# laporan JSON G4A-5; bawaan ci.sh sejak S26b M5, diuji kasus 1f-1g); cetak kode keluarnya.
run_stage() {
  (
    cd "$sandbox"
    eval "$fn"
    MILESTONE="${FAKE_MILESTONE:-M4}"
    ensure_karat_redis() { :; }
    history_line() { printf '%s\t%s\n' "$1" "$2" >>target/ci/history.tsv; }
    logdir="$sandbox/target/ci"
    rc=0
    stage_e2e-karat 2>/dev/null || rc=$?
    echo "$rc"
  )
}
check "1 bawaan MILESTONE ci.sh" "$(sed -n 's/^MILESTONE="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/ci.sh)" M5
# S26b (M5-D3): bawaan e2e-karat.sh dan run-tagged.sh sama dengan ci.sh.
check "1 bawaan MILESTONE e2e-karat.sh" \
  "$(sed -n 's/^milestone="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/e2e-karat.sh)" M5
check "1 bawaan MILESTONE run-tagged.sh" \
  "$(sed -n 's/^milestone="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' e2e/scripts/run-tagged.sh)" M5
check "1 ci.sh mengekspor KARAT_MILESTONE" "$(grep -c '^export KARAT_MILESTONE="\$MILESTONE"$' scripts/ci.sh)" 1
# Hanya baris kode (komentar boleh menyebut riwayatnya).
check "1 tanpa cabang e2e-karat:m4 dan difftest:m4" \
  "$(grep -v '^[[:space:]]*#' scripts/ci.sh | grep -c 'e2e-karat:m4\|difftest:m4' || true)" 0
# S26b (M5-D3): tanpa cabang `e2e-karat:m5`, `m5_mode`, laporan `.m5.json`, atau batas H9 `@M5`.
check "1 tanpa cabang e2e-karat:m5" \
  "$(grep -v '^[[:space:]]*#' scripts/ci.sh | grep -c 'e2e-karat:m5\|m5_mode\|m5_rc\|\.m5\.json' || true)" 0
check "1 tanpa batas H9 @M5 e2e-karat.sh" \
  "$(grep -v '^[[:space:]]*#' scripts/e2e-karat.sh | grep -c 'h9_mark\|h9_m5\|E2E_H9_' || true)" 0

# 1a. Keluar dini (rc 2) dengan laporan lama di direktori bawaan: tanpa ringkasan, laporan lama terhapus.
printf "$stale" >"$sandbox/target/e2e-karat/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_RC=2 run_stage)"
check "1a rc" "$rc" 2
check "1a history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:ringkasan\ttidak ada')"
check "1a laporan lama dihapus" "$([ -e "$sandbox/target/e2e-karat/m4-report.txt" ] && echo ada || echo hilang)" hilang

# 1b. Laporan baru ditulis skrip: dibaca.
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_WRITE=1 run_stage)"
check "1b rc" "$rc" 0
check "1b history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\ttegas 0 isu')"

# 1c. E2E_KARAT_LOG_DIR: laporan lama di direktori itu tidak terbaca, laporan baru dibaca dari sana.
custom="$tmp/log-pribadi"
mkdir -p "$custom"
printf "$stale" >"$custom/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_RC=2 run_stage)"
check "1c rc" "$rc" 2
check "1c history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:ringkasan\ttidak ada')"
: >"$sandbox/target/ci/history.tsv"
rm -f "$sandbox/target/e2e-karat/m4-report.txt"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_WRITE=1 run_stage)"
check "1c laporan baru" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\ttegas 0 isu')"
check "1c salinan log" "$(awk -F'\t' '$1 == "mode" {print $2}' "$sandbox/target/ci/e2e-karat-m4-report.txt")" bergerbang

# 1d. Gerbang M4: ringkasan yang tidak bergerbang atau H9 yang tidak tegas (e2e-karat.sh/run-tagged.sh dengan milestone
# lain) menggagalkan tahap walau Playwright lulus; lulus tanpa ringkasan juga gagal.
: >"$sandbox/target/ci/history.tsv"
check "1d M4 mode laporan" "$(FAKE_WRITE=1 FAKE_MODE=laporan run_stage)" 1
check "1d M4 H9 laporan" "$(FAKE_WRITE=1 FAKE_H9_MODE=laporan run_stage)" 1
check "1d M4 lulus tanpa ringkasan" "$(FAKE_RC=0 run_stage)" 1
check "1d M4 gagal tanpa ringkasan tetap kode asal" "$(FAKE_RC=3 run_stage)" 3
# 1e. Gerbang M3 (mengulang run lama): H9 laporan dicatat, tidak menggagalkan.
: >"$sandbox/target/ci/history.tsv"
check "1e M3 H9 laporan" "$(FAKE_MILESTONE=M3 FAKE_WRITE=1 FAKE_H9_MODE=laporan run_stage)" 0
check "1e M3 history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\tlaporan 0 isu')"
# 1f. S26b (M5-D3): gerbang M5 (bawaan ci.sh) tanpa cabang mode laporan `@M5`. Ringkasan versi lama yang masih
# memuat `m5_mode laporan` tidak lagi menghasilkan baris `e2e-karat:m5`; laporan JSON Playwright Karat wajib (G4A-5).
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$dir"
printf 'target\tkarat\nmode\tbergerbang\ngating_rc\t0\nm5_mode\tlaporan\nm5_rc\t1\nh9_mode\ttegas\nh9_issues\t0\n' \
  >"$dir/m4-report.txt"
[ "${FAKE_JSON:-1}" = 0 ] || printf '{"suites":[]}' >"$E2E_JSON_REPORT"
exit 0
EOF
: >"$sandbox/target/ci/history.tsv"
check "1f M5 rc" "$(FAKE_MILESTONE=M5 run_stage)" 0
check "1f M5 tanpa baris e2e-karat:m5" "$(cut -f1 "$sandbox/target/ci/history.tsv" | tr '\n' '|')" "e2e-karat:h9|"
: >"$sandbox/target/ci/history.tsv"
check "1f M5 tanpa laporan JSON gagal" "$(FAKE_MILESTONE=M5 FAKE_JSON=0 run_stage)" 1
# 1g. Baris acceptance (data laporan M5): laporan JSON Playwright (E2E_JSON_REPORT dari tahap) dipetakan lewat
# scripts/ci-acceptance-map.tsv; spec yang belum ada = `belum ada`. Sejak S26b tidak ada laporan `.m5.json` terpisah:
# berkas itu tidak dibaca walau ada.
mkdir -p "$sandbox/scripts/report"
cp "$root/scripts/report/ci-stats.py" "$sandbox/scripts/report/"
printf '2\tspec\tdesk-user-role.spec.ts\tS18\n4\tspec\tdesk-timeline.spec.ts\tS19\n' >"$sandbox/scripts/ci-acceptance-map.tsv"
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$dir"
printf 'target\tkarat\nmode\tbergerbang\ngating_rc\t0\nh9_mode\ttegas\nh9_issues\t0\n' >"$dir/m4-report.txt"
printf '{"suites":[{"file":"desk-user-role.spec.ts","specs":[{"tests":[{"status":"expected","results":[{"annotations":[{"type":"eventually","description":"grant\\t150"}]}]}]}]}]}' \
  >"$E2E_JSON_REPORT"
printf '{"suites":[{"file":"desk-timeline.spec.ts","specs":[{"tests":[{"status":"expected","results":[]}]}]}]}' \
  >"${E2E_JSON_REPORT%.json}.m5.json"
exit 0
EOF
: >"$sandbox/target/ci/history.tsv"
check "1g rc" "$(FAKE_MILESTONE=M5 run_stage)" 0
check "1g acceptance" "$(grep '^acceptance' "$sandbox/target/ci/history.tsv" | tr '\t\n' ':|')" \
  "acceptance:2:ok karat 1 test, 0 dilewati, latensi p50 150 ms maks 150 ms|acceptance:4:belum ada karat: spec desk-timeline.spec.ts tidak ada di laporan|"
rm -f "$sandbox/scripts/ci-acceptance-map.tsv"

# --- 2. e2e-karat.sh asli: laporan lama terhapus sebelum titik keluar paling awal ----------------------------------
early="$tmp/log-dini"
mkdir -p "$early"
printf "$stale" >"$early/m4-report.txt"
rc=0
E2E_KARAT_PORT=1 E2E_KARAT_PORT_B=1 E2E_KARAT_LOG_DIR="$early" "$root/scripts/e2e-karat.sh" >/dev/null 2>&1 || rc=$?
check "2 rc" "$rc" 2
check "2 laporan lama dihapus" "$([ -e "$early/m4-report.txt" ] && echo ada || echo hilang)" hilang

# --- 3. e2e/scripts/run-tagged.sh asli dengan `npx` tiruan (temuan G3, S18) ------------------------------------------
# Satu run bergerbang untuk semua kombinasi TARGET/KARAT_MILESTONE (termasuk TARGET=karat KARAT_MILESTONE=M3, yang dulu
# menjalankan `--grep @M4` dalam mode laporan dengan exit diabaikan): exit = exit Playwright, argumen diteruskan apa
# adanya, ringkasan `mode bergerbang`.
rt="$tmp/rt"
mkdir -p "$rt/e2e/scripts" "$rt/bin"
cp "$root/e2e/scripts/run-tagged.sh" "$rt/e2e/scripts/"
# npx tiruan: FAKE_NPX_RC = kode keluar setiap panggilan.
cat >"$rt/bin/npx" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$RT_CALLS"
exit "${FAKE_NPX_RC:-0}"
EOF
chmod +x "$rt/bin/npx"
export RT_CALLS="$rt/calls"
# Termasuk TARGET=karat dengan KARAT_MILESTONE < M5 dan kosong (bawaan), yang sebelum S26b menjalankan dua run.
for combo in karat:M4 karat:M3 oracle:M3 karat: karat:M5 oracle:M5 oracle:; do
  ms="${combo#*:}"
  for want in 0 1; do
    : >"$RT_CALLS"
    rc=0
    PATH="$rt/bin:$PATH" FAKE_NPX_RC="$want" TARGET="${combo%%:*}" KARAT_MILESTONE="$ms" \
      E2E_M4_REPORT="$rt/m4-report.txt" bash "$rt/e2e/scripts/run-tagged.sh" --project=desk >/dev/null 2>&1 || rc=$?
    check "3 $combo npx=$want rc" "$rc" "$want"
    check "3 $combo npx=$want panggilan" "$(tr '\n' '|' <"$RT_CALLS")" "playwright test --project=desk|"
    check "3 $combo npx=$want mode" "$(awk -F'\t' '$1 == "mode" {print $2}' "$rt/m4-report.txt")" bergerbang
    check "3 $combo npx=$want gating_rc" "$(awk -F'\t' '$1 == "gating_rc" {print $2}' "$rt/m4-report.txt")" "$want"
    check "3 $combo npx=$want milestone" "$(awk -F'\t' '$1 == "milestone" {print $2}' "$rt/m4-report.txt")" "${ms:-M5}"
    check "3 $combo npx=$want tanpa m5_mode" "$(grep -c '^m5_' "$rt/m4-report.txt" || true)" 0
  done
done
check "3 tanpa cabang @M4" "$(grep -v '^[[:space:]]*#' "$root/e2e/scripts/run-tagged.sh" | grep -c -- '@M4' || true)" 0
check "3 tanpa cabang @M5" \
  "$(grep -v '^[[:space:]]*#' "$root/e2e/scripts/run-tagged.sh" | grep -c -- '@M5\|E2E_H9_' || true)" 0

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

# --- 5. Putusan H9 e2e-karat.sh (review G4 C-5) ----------------------------------------------------------------------
verdict_fn="$(sed -n '/^h9_verdict() {/,/^}/p' scripts/e2e-karat.sh)"
verdict_block="$(sed -n '/^if \[ \${#h9\[@\]} -gt 0 \]; then$/,/^fi$/p' scripts/e2e-karat.sh)"
[ -n "$verdict_fn" ] || [ -n "$verdict_block" ] ||
  { echo "putusan H9 (h9_verdict atau blok if \${#h9[@]}) tidak ditemukan di scripts/e2e-karat.sh" >&2; exit 1; }
# verdict MNUM ISSUE...: cetak `<rc> <jumlah baris 'H9 GAGAL'> <jumlah baris 'H9 (laporan'>`.
verdict() {
  (
    mnum="$1" milestone="M$1" check_b=1 rc=0 err="$tmp/h9-verdict.err"
    shift
    h9=("$@")
    if [ -n "$verdict_fn" ]; then
      eval "$verdict_fn"
      h9_verdict "$mnum" "$milestone" "${h9[@]}" >/dev/null 2>"$err" || rc=1
    else
      eval "$verdict_block" >/dev/null 2>"$err"
    fi
    echo "$rc $(grep -c '^H9 GAGAL' "$err" || true) $(grep -c '^H9 (laporan' "$err" || true)"
  )
}
check "5 isu + M4: gagal" "$(verdict 4 'a.log: 1 baris Karat M1:')" "1 1 0"
check "5 dua isu + M5: gagal" "$(verdict 5 'a.log: 1 baris Karat M1:' 'b.log: tanpa getdoc')" "1 2 0"
check "5 isu + M3: laporan" "$(verdict 3 'a.log: 1 baris Karat M1:')" "0 0 1"
check "5 tanpa isu + M4: lulus" "$(verdict 4)" "0 0 0"

echo "ci-e2e-report-test: $pass lulus, $fail gagal"
[ "$fail" = 0 ]
