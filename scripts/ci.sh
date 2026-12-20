#!/usr/bin/env bash
# CI lokal Karat (ADR 0001): menggantikan GitHub Actions, dijalankan di server dev.
#
#   scripts/ci.sh            tahap cepat: rust + audit (dipanggil hook pre-push)
#   scripts/ci.sh full       oracle-up (+ Redis Karat) lebih dulu, lalu tahap cepat + e2e oracle + difftest + e2e Karat
#   scripts/ci.sh <tahap>... tahap tertentu: rust audit oracle e2e-oracle difftest difftest-self e2e-karat rust-db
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
#
# M4 (docs/m4/plan.md tahap S3 dan S18, M4-D3, M4-D4, M4-D21, M4-D23, M4-D24; H8):
# - Gerbang bawaan M4 sejak penutupan M4 (S18, K-G4-7). Ketegasan mengikuti KARAT_MILESTONE, yang diekspor ke tahap
#   (scripts/e2e-karat.sh dan e2e/scripts/run-tagged.sh membacanya). >= M4 (apply_milestone_env): KARAT_STUB_REPORT
#   dihapus dari env (aturan registri 7-9 tegas), DIFFTEST_KARAT_LOG yang terwaris dihapus supaya scripts/difftest.sh
#   selalu mengisinya dengan log `karat serve` (H5 `GAGAL D4-LOG` tidak bisa dimatikan diam-diam lewat
#   DIFFTEST_KARAT_LOG=0; review G4 C-2), KARAT_CI_DB_TESTS=0 ditolak (exit 2) kecuali KARAT_CI_ALLOW_NO_DB_TESTS=1,
#   yang dicatat di history.tsv. H5 dan H9 tegas, semua spec (termasuk `@M4`) bergerbang di kedua target. Mode H5 di
#   history.tsv diambil dari keadaan run yang sebenarnya (d4_mode), bukan dari nomor milestone. Tahap rust juga
#   menjalankan scripts/check-m4-docs.sh (M4-D23 b). < M4 (hanya untuk mengulang run lama): KARAT_STUB_REPORT=1
#   diekspor; cabang mode laporan `@M4` (`difftest:m4`, `e2e-karat:m4`, run-tagged.sh `--grep @M4` dengan exit
#   diabaikan) sudah dihapus S18, jadi spec dan skenario tetap dinilai seperti biasa. Baris `gerbang` di history.tsv
#   mencatat milestone setiap run.
# - Tahap yang menulis atau memulihkan oracle hidup (e2e-oracle, difftest, difftest-self) berjalan di jendela
#   eksklusif oracle (scripts/harness.sh oracle_window_begin; dibuka sendiri bila belum di dalam jendela, ditutup di
#   akhir). Langkah terakhirnya (M4-D4 a): restore_oracle (DB snapshot + berkas fixtures/files.tar), verify-v<n>.sql
#   "JUMLAH BEDA" = 0, counter oracle = DB pristine snapshot, dan berkas site = fixtures/files-v4.sha256. stage_difftest
#   menutup dirinya dengan langkah itu; tahap lain yang menulis oracle ditutup tahap `oracle-final` otomatis.
# - e2e-oracle dan e2e-karat mengekspor E2E_SUBMITTABLE="KT Submittable" (M4-D4 c); e2e-oracle memakai CI=1 (penjaga
#   counter globalSetup mati karena oracle dipulihkan di akhir) dan, bila dari `full`, memanggil restore_oracle dulu.
# - Waktu per tahap ditulis ke history.tsv; tahap difftest juga mencatat waktu bagiannya dan durasi per direktori
#   skenario ($logdir/difftest-summary.tsv, G9).
# - Disk (M4-D24): scripts/prune-target.sh hanya bila CI_PRUNE=1 (ORCH di gerbang, saat tidak ada build lain).
# - Waktu (K-G2-10, M4-D3): bila `difftest` langsung diikuti `e2e-karat` (urutan `full`), e2e-karat berjalan paralel
#   dengan difftest (run_pair). e2e-karat tidak menyentuh oracle (DB karat_dev, port 8021/8023, prefix Redis karat_dev)
#   dan difftest memakai oracle, karat_difftest, dan port 8022, jadi sumber bersamanya hanya CPU dan MariaDB. Sumber
#   bersama lain disiapkan serial lebih dulu: biner karat-cli dan karat-difftest dibangun sekali (lalu
#   KARAT_NO_BUILD=1), dan `karat-env.sh` untuk karat_dev (menyalin ulang var/assets dan var/apps yang juga dibaca
#   Karat difftest hanya bila penanda tag berubah, juga dengan FORCE=1 sejak G2-fix-c) dijalankan sebelum difftest
#   mulai, sehingga e2e-karat cukup memulihkan DB-nya
#   (E2E_KARAT_FORCE=0). Log dan status kedua tahap tetap terpisah ($logdir/<tahap>.log, baris history.tsv masing-masing),
#   dan kegagalan salah satunya menggagalkan CI. CI_SERIAL=1 kembali serial (mis. bila jitter membuat langkah realtime
#   flake).
# - Waktu (K-G3-6, M4-D3): `full` berurutan oracle, rust, e2e-oracle, audit, difftest, e2e-karat, dan e2e-oracle
#   berjalan paralel dengan rust (run_pair; pasangan ditentukan pair_of). Keduanya tidak berbagi DB site: rust memakai
#   DB karat_citest (dipulihkan dari snapshot), Redis Karat berprefiks uji, dan port smoke 18021, sedangkan e2e-oracle
#   memakai oracle hidup di jendela (restore_oracle lalu Playwright TARGET=oracle); sumber bersamanya hanya CPU,
#   MariaDB, dan pembacaan container oracle (karat-env.sh, gen-mimetypes.sh). Log dan status tetap terpisah, kegagalan
#   salah satunya menggagalkan CI, CI_SERIAL=1 tetap serial penuh. Diuji scripts/ci-parallel-test.sh.
# - Sinyal (review G3 E-2): setiap tahap (latar depan dan latar belakang) berjalan di process group sendiri
#   (start_group), stdin /dev/null. Saat ci.sh keluar (EXIT, juga INT/TERM lewat trap) close_window mengirim SIGTERM ke
#   seluruh process group tahap yang masih hidup (e2e-karat.sh, Playwright, karat serve, difftest), menunggu paling
#   lama CI_KILL_GRACE detik (bawaan 10), lalu SIGKILL; tidak ada tahap yang menjadi yatim.
#
# M5 (docs/m5/plan.md tahap S3, M5-D3, M5-D4 O7/O8/W7, M5-D5 k):
# - O7: prepare_pair e2e-karat memanggil karat-env.sh tanpa FORCE (aset dan source app hanya disalin bila penanda
#   tag berubah; DB dibuat bila belum ada); karat_dev dipulihkan sekali oleh e2e-karat.sh (restore_karat_db, cepat
#   sesudah O1 S2). Durasi persiapan dicatat `prepare:e2e-karat`.
# - O8: pair_of memberi satu atau lebih tahap latar belakang (difftest: e2e-karat dan backup-rt bila ada di daftar
#   tahap); run_pair menjalankan satu tahap latar depan + N tahap latar belakang, log dan status terpisah.
# - W7: difftest.sh menulis waktu pemulihan (DIFFTEST_TIMING_OUT) -> `difftest:restore-oracle`/`restore-karat`; ringkasan
#   TSV juga untuk self-check ($logdir/difftest-self-summary.tsv) dan kunci tunggu job -> `difftest:jobs-wait`.
# - M5-D3: spec `@M5` TARGET=karat dulu dalam mode laporan selama gerbang < M5 (e2e/scripts/run-tagged.sh, baris
#   `e2e-karat:m5 laporan rc=<n>`). S26b (penutupan M5) menaikkan bawaan gerbang ke M5 dan menghapus cabang itu beserta
#   batas log H9 `@M5` scripts/e2e-karat.sh: semua spec bergerbang di kedua target untuk semua KARAT_MILESTONE.
# - Baris acceptance (data laporan M5 bagian 11): e2e-oracle/e2e-karat menulis laporan JSON Playwright
#   (E2E_JSON_REPORT) dan tahap rust/backup-rt mencetak baris `acceptance:<n>`; acceptance_history memetakan keduanya
#   lewat scripts/ci-acceptance-map.tsv ke baris `acceptance:<n> <ok|GAGAL|belum ada> <metrik>`. Baris `total` mencatat
#   durasi dinding run (scripts/report/ci-stats.py).
# - M5-D5 k: finalize_oracle menghapus penanda kotor oracle (`oracle_dirty_clear`, scripts/harness.sh S2) hanya bila
#   semua langkah akhirnya lulus.
#
# M5 tahap S3b (docs/m5/plan.md bagian 3.2 S3b, M5-D4 O4/O8, K-M5-23; docs/m5/handoff-s03b.md):
# - O4: karat-difftest menjalankan sisi oracle dan Karat serentak di oracle vs Karat (DIFFTEST_SERIAL_SIDES=1 kembali
#   berurutan); mode yang benar-benar berjalan dicatat `difftest:sisi` dari ringkasan (sides_history).
# - O8 (M5-D4, G1: tahap rust lebih lama dari e2e-oracle): uji DB berat CI_HEAVY_DB_TESTS berjalan di tahap latar
#   `rust-db` yang berpasangan dengan difftest bila tahap itu ada di daftar tahap (`full`); tanpanya (tahap cepat, `ci.sh
#   rust`) tahap rust tetap menjalankan semuanya. Tidak ada uji yang dilewati (heavy_test_plan).
# - Tahap latar mencatat durasinya sendiri `latar:<tahap>` (history.tsv baris tahap latar memuat durasi pasangan).
# - G1B-5 (review G1): ROUNDTRIP_SCHEMA_BASE dari env ditolak kecuali KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1, yang
#   dicatat `difftest:roundtrip-base` (check_roundtrip_base).
# - Tahap rust menjalankan self-test pagar target E2E e2e/scripts/target-kind-selftest.ts (K-M5-20).
#
# M5 tahap S22 (docs/m5/plan.md bagian 3.2 S22, M5-D2 butir 5, O8; docs/m5/handoff-s22.md):
# - Tahap latar `backup-rt` (bagian `full`, berpasangan dengan difftest): scripts/acceptance5.sh --ci, acceptance 5 dua
#   arah di OE tahap `ci` (port tetap M5-D6: Karat 8024, OE 8025, Redis OE 16398; DB karat_citest_a5{k,o,b}). Tidak
#   memegang jendela oracle dan tidak menyentuh oracle hidup, karat_citest, karat_difftest, atau karat_dev; memegang
#   satu slot OE scripts/res-lock.sh. Log run di $logdir/a5, baris `acceptance:5` dari log tahap.
#
# M5 tahap G2-fix-c (M5-D4 O2b, K-M5-38, K-M5-40; docs/m5/ci.md 7.3, handoff-wave2 bagian 6):
# - O2b: bagian oracle vs Karat tahap difftest memakai binary Karat profil Cargo `ciopt` (KARAT_CI_PROFILE, bawaan
#   `ciopt` untuk `full`, `dev` untuk lainnya; ci_profile_init). Binary dibangun di latar selama self-check
#   (`scripts/difftest.sh --ciopt-build`, nice -n 19, log $logdir/ciopt-build.log) dan dicek segar oleh difftest.sh
#   (stamp rev/sha256/dep-info; binary basi ditolak). Gagal build = gagal tahap. Baris `difftest:profil <profil> ...`
#   mencatat lama build dan tunggu sesudah self-check (ciopt_history). e2e-karat tetap target/debug/karat (latar,
#   mulai bersamaan dengan self-check sebelum build ciopt selesai, tidak di jalur kritis).
#
# M5 tahap G4-fix-h (K-M5-74, K-M5-77; review G4 G4E-3, G4E-5, G4A-5; docs/m5/handoff-g4fixh.md):
# - Penjaga tengah malam bentuk TOLAK-MULAI (midnight_guard, proyeksi `scripts/report/ci-stats.py tengah-malam`):
#   `ci.sh full` menolak mulai (sebelum jendela oracle dan tahap apa pun) bila interval proyeksi self-check atau oracle
#   vs Karat (mulai minimum dan selesai p95 offset dari history.tsv, margin 300 dtk) memuat 00.00 WIB, dan bagian
#   self-check serta oracle vs Karat tahap difftest (juga difftest-self) memeriksa lagi saat mulai. Ditolak = pesan
#   `HARUS-DIULANG`, baris `penjaga:tengah-malam harus diulang ...`, baris `total harus diulang`, exit 75 (bukan lulus,
#   bukan GAGAL biasa). Offset tiap bagian dicatat `difftest:offset <bagian> mulai <n> selesai <n>`.
#   KARAT_CI_MIDNIGHT_GUARD=off hanya untuk pengembangan: dicatat `penjaga:tengah-malam override ...` dan baris
#   `total` run itu `tidak-sah` (bukan `ok`), jadi tidak sah sebagai run gerbang.
# - Pembersih cache worker oracle (oracle/scripts/oracle_cache_clear.sh) dipanggil scripts/difftest.sh sebelum
#   self-check dan sebelum oracle vs Karat di jendela; waktunya baris W7 `difftest:oracle-cache`.
# - G4A-5: di gerbang >= M5 stage_e2e-karat gagal bila laporan JSON Playwright Karat tidak ada atau kosong
#   (`e2e-karat:laporan tidak ada`), dan acceptance_history target karat bergerbang gagal dengan baris
#   `acceptance:karat GAGAL ...` alih-alih diam.
# - Isolasi opt-in dbdiff penuh (K-M5-73 b) ikut baris `difftest:rincian` (`isolasi=<n>x/<dtk>s/<gagal>gagal`) bila
#   ringkasan memuat kunci full_dbdiff_isolation*.
# - Gelombang 5b (K-M5-82 c; handoff-wave4 13.14 butir 6): setiap tahap latar run_pair punya batas waktu keras
#   (bg_limit: p95 durasi `latar:<tahap>` ok gerbang ini x2, minimal 600 dtk; riwayat < 3 sampel: tetap 1200 dtk;
#   `scripts/report/ci-stats.py batas-waktu`), dijaga stage_watchdog di process group sendiri. Lewat batas: process
#   group tahap dimatikan (TERM, CI_KILL_GRACE, KILL) dan tahap `GAGAL batas-waktu` di history.tsv (baris tahap dan
#   baris `latar:<tahap>` yang memuat batas dan sumbernya). DIFFTEST_ORACLE_CACHE_CLEAR=0 (pembersih cache worker
#   oracle K-M5-74 dilewati) di run bertahap difftest/difftest-self dicatat `pembersih:oracle-cache override ...` dan
#   membuat baris `total` run `tidak-sah` (pola KARAT_CI_MIDNIGHT_GUARD=off).
#
# Env untuk agen tahap (DB/port pribadi, M4-D5): KARAT_CI_DB (bawaan karat_citest) dan KARAT_CI_SITES_DIR (bawaan
# var/sites-citest) untuk uji integrasi DB; KARAT_CI_SMOKE_PORT (bawaan 18021) dan KARAT_CI_SMOKE_SITES (bawaan
# var/sites) untuk smoke `karat serve`.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

stages=("$@")
[ ${#stages[@]} -eq 0 ] && stages=(rust audit)
# oracle lebih dulu supaya uji integrasi DB di tahap rust selalu punya MariaDB (oracle-up idempoten).
# K-G3-6: e2e-oracle langsung sesudah rust supaya keduanya berpasangan (run_stages, pair_of).
# O8 (S3b): rust-db (uji DB berat) berpasangan dengan difftest sesudah e2e-karat (pair_of).
# O8 (S22): backup-rt (acceptance 5) berpasangan dengan difftest di antara e2e-karat dan rust-db (urutan pair_of).
[ "${stages[*]}" = full ] && stages=(oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db)
# Milestone gerbang: skenario difftest di atasnya dilaporkan, tetapi tidak menentukan hasil tahap. Bawaan M5 sejak
# penutupan M5 (S26b, docs/m5/plan.md M5-D3 dan bagian 3.2 S26; sebelumnya M4 sejak penutupan M4, S18, H8, M4-D3,
# docs/m4/decisions.md K-G4-7; M3 sejak penutupan M3, K23 docs/m3/handoff-keputusan.md; M2 sejak plan M2-D14); naikkan
# saat acceptance milestone berikutnya menjadi gerbang. Diekspor supaya scripts/e2e-karat.sh (H9) dan
# e2e/scripts/run-tagged.sh memakai gerbang yang sama: keduanya punya bawaan sendiri, jadi tanpa ekspor H9 bisa
# berjalan dengan milestone lain (catatan Persiapan ORCH sesudah G4).
MILESTONE="${KARAT_MILESTONE:-M5}"
export KARAT_MILESTONE="$MILESTONE"
# Nomor milestone gerbang (M3 -> 3).
milestone_num() { local m="${MILESTONE#M}"; [[ "$m" =~ ^[0-9]+$ ]] && echo "$m" || echo 0; }
# apply_milestone_env: env yang ketegasannya mengikuti gerbang (M4-D3). Status 2 bila env meminta pelonggaran yang
# tidak sah di gerbang ini. Diuji scripts/ci-parallel-test.sh kasus 7.
#  - Aturan registri stub 7-9 (stub_registry, S14) hanya dicetak di bawah gerbang M4 (KARAT_STUB_REPORT=1), tegas
#    sejak M4.
#  - H5 (review G4 C-2): scripts/difftest.sh mematikan atribusi log D-4 bila DIFFTEST_KARAT_LOG=0 dan memakai path
#    lain bila diisi; di gerbang >= M4 variabel itu dihapus sehingga difftest.sh selalu memakai log `karat serve` run
#    itu.
#  - Uji integrasi DB (termasuk crates/karat-realtime/tests/two_process.rs, acceptance 2): KARAT_CI_DB_TESTS=0 di
#    gerbang >= M4 hanya sah dengan KARAT_CI_ALLOW_NO_DB_TESTS=1 (dicatat di history.tsv oleh stage_rust).
apply_milestone_env() {
  if [ "$(milestone_num)" -lt 4 ]; then
    export KARAT_STUB_REPORT=1
    return 0
  fi
  unset KARAT_STUB_REPORT DIFFTEST_KARAT_LOG
  if [ "${KARAT_CI_DB_TESTS:-1}" != 1 ] && [ "${KARAT_CI_ALLOW_NO_DB_TESTS:-0}" != 1 ]; then
    echo "ci: KARAT_CI_DB_TESTS=${KARAT_CI_DB_TESTS} ditolak di gerbang $MILESTONE (uji integrasi DB bagian acceptance;" \
      "KARAT_CI_ALLOW_NO_DB_TESTS=1 untuk sengaja melewatinya, dicatat di target/ci/history.tsv)" >&2
    return 2
  fi
  return 0
}
apply_milestone_env || exit 2
# ci_profile_init ARGS: CI_PROFILE (O2b, G2-fix-c) dari KARAT_CI_PROFILE (`dev` atau `ciopt`), bawaan `ciopt` bila ARGS
# = `full` dan `dev` selain itu. KARAT_CI_PROFILE dihapus dari env supaya hanya bagian oracle vs Karat stage_difftest
# yang menerimanya (self-check, e2e-karat, dan tahap lain tetap seperti sebelumnya). Status 2 bila nilai tidak dikenal.
# Diuji scripts/ci-parallel-test.sh kasus 10.
ci_profile_init() {
  CI_PROFILE="${KARAT_CI_PROFILE:-}"
  unset KARAT_CI_PROFILE
  if [ -z "$CI_PROFILE" ]; then
    if [ "$1" = full ]; then CI_PROFILE=ciopt; else CI_PROFILE=dev; fi
  fi
  case "$CI_PROFILE" in dev | ciopt) return 0 ;; esac
  echo "ci: KARAT_CI_PROFILE='$CI_PROFILE' tidak dikenal (dev, ciopt)" >&2
  return 2
}
ci_profile_init "$*" || exit 2
# check_roundtrip_base (G1B-5 review G1, K-M5-23; S3b): ROUNDTRIP_SCHEMA_BASE (scripts/roundtrip.sh: DB pembanding skema
# `bench migrate`) tidak diteruskan diam-diam ke tahap difftest. Bawaan tanpa env = DB site oracle sesudah suite yang
# sama (H-C5, keputusan G1 docs/m5/handoff-wave1.md bagian 6); `pristine` meloloskan DDL oracle yang tidak dibuat Karat
# (S2 R3b). Nilai apa pun dari env ditolak (status 2) kecuali KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 (kenop darurat atas
# keputusan ORCH/gerbang), yang dicatat `difftest:roundtrip-base` di history.tsv oleh stage_difftest; nilai kosong
# dibuang. Diuji scripts/ci-parallel-test.sh kasus 9.
check_roundtrip_base() {
  if [ -z "${ROUNDTRIP_SCHEMA_BASE:-}" ]; then
    unset ROUNDTRIP_SCHEMA_BASE
    return 0
  fi
  if [ "${KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE:-0}" != 1 ]; then
    echo "ci: ROUNDTRIP_SCHEMA_BASE=${ROUNDTRIP_SCHEMA_BASE} ditolak (G1B-5: pembanding skema roundtrip bawaan = DB oracle" \
      "sesudah suite, H-C5; KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 untuk kenop darurat, dicatat di target/ci/history.tsv)" >&2
    return 2
  fi
  export ROUNDTRIP_SCHEMA_BASE
  return 0
}
check_roundtrip_base || exit 2
# roundtrip_base_history: basis skema roundtrip bukan bawaan (hanya lewat izin check_roundtrip_base) selalu tercatat
# `difftest:roundtrip-base` di history.tsv sebelum scripts/roundtrip.sh (stage_difftest).
roundtrip_base_history() {
  [ -z "${ROUNDTRIP_SCHEMA_BASE:-}" ] ||
    history_line difftest:roundtrip-base "$ROUNDTRIP_SCHEMA_BASE (KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1, G1B-5)"
}
# Property test filter (M2-D15, `karat-difftest --property N`): jumlah kasus sah untuk self-check (oracle vs oracle)
# dan oracle vs Karat; 0 mematikan. Jalan di proses karat-difftest yang sama tepat setelah pemulihan DB, sebelum
# skenario. Gerbangnya mengikuti MILESTONE (property = acceptance M2): selama gerbang M1 kegagalan Karat hanya
# dilaporkan, kegagalan self-check selalu menggagalkan tahap.
PROPERTY_SELF_CASES="${KARAT_PROPERTY_SELF_CASES:-200}"
PROPERTY_CASES="${KARAT_PROPERTY_CASES:-1000}"
# O8 (M5-D4, S3b): uji DB berat `<crate>:<target uji>` yang dipindah dari tahap rust ke tahap latar rust-db (berpasangan
# dengan difftest) karena tahap rust lebih lama dari e2e-oracle di G1 (167-206 vs +-113-122 dtk, docs/m5/handoff-s03b.md).
# Hanya target yang ada di workspace (cargo metadata) yang dipindah; penundaan hanya bila rust-db ikut run ini.
# karat-cli:admin (S22, admin_db backup + restore +-47 dtk) ikut sejak G4 (K-M5-61 f): di gladi M5 20261219T155714Z
# tahap rust 370 dtk vs latar e2e-oracle 322 dtk, rust-db latar 210 dtk vs difftest +-2.700 dtk.
CI_HEAVY_DB_TESTS="karat-db:schema_db karat-cli:scheduler_two_procs karat-cli:backup_restore karat-cli:admin"
CI_HEAVY_DEFER=0
for s in "${stages[@]}"; do [ "$s" = rust-db ] && CI_HEAVY_DEFER=1; done

if [ -n "$(git status --porcelain)" ] && [ "${CI_ALLOW_DIRTY:-0}" != 1 ]; then
  echo "ci: working tree tidak bersih; commit dulu atau CI_ALLOW_DIRTY=1" >&2
  git status --short >&2
  exit 2
fi

rev="$(git rev-parse --short HEAD)"
[ -n "$(git status --porcelain)" ] && rev="$rev-dirty"

# Penjaga disk (M4-D24): pemangkasan target/ hanya oleh ORCH di gerbang (CI_PRUNE=1), karena prune-target.sh menghapus
# target/debug/incremental tanpa kunci cargo saat agen lain sedang membangun. Selain itu sisa disk hanya dilaporkan.
if [ "${CI_PRUNE:-0}" = 1 ]; then
  scripts/prune-target.sh || true
else
  free_gb="$(df -BG --output=avail / | tail -1 | tr -dc '0-9')"
  [ "${free_gb:-0}" -ge 8 ] ||
    echo "ci: PERINGATAN: sisa disk root ${free_gb} GB (< 8 GB, M4-D24); pangkas di gerbang: CI_PRUNE=1" >&2
fi
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
logdir="target/ci/$stamp"
mkdir -p "$logdir"
# O1 (S2): restore_oracle/restore_karat_db yang jatuh ke impor penuh menulis `restore:cadangan<TAB>db<TAB>alasan` ke
# berkas ini; disalin ke history.tsv di akhir run (restore_history).
export KARAT_RESTORE_LOG="$PWD/$logdir/restore.tsv"
# Milestone gerbang dan tahap run ini di history.tsv (S18): stempel penutupan milestone harus bisa dicocokkan dengan
# gerbangnya, bukan hanya dengan hasil per tahap.
printf '%s\t%s\t%s\t%s\t%s\n' "$stamp" "$rev" gerbang "$MILESTONE ${stages[*]}" - >>target/ci/history.tsv

# ci_db_test_env TAHAP: env uji integrasi Redis dan DB tahap rust dan rust-db (dipisah dari stage_rust oleh S3b, isi
# sama): KARAT_SITES, KARAT_TEST_REDIS, DB karat_citest dipulihkan dari snapshot dan KARAT_TEST_SITES. Uji DB yang
# dilewati dicatat `<TAHAP>:uji-db dilewati (<alasan>)` di history.tsv dan menggagalkan run full gerbang >= M4.
ci_db_test_env() {
  local stage="$1"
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
  local ci_db="${KARAT_CI_DB:-karat_citest}" ci_sites="${KARAT_CI_SITES_DIR:-var/sites-citest}" why=
  [ "${KARAT_CI_DB_TESTS:-1}" = 1 ] || why="KARAT_CI_DB_TESTS=${KARAT_CI_DB_TESTS}"
  [ -n "$why" ] || [ -n "${KARAT_TEST_REDIS:-}" ] || why="Redis Karat tidak jalan"
  [ -n "$why" ] || oracle_running || why="MariaDB oracle tidak jalan"
  if [ -z "$why" ]; then
    restore_karat_db "$ci_db" "$ci_sites"
    export KARAT_TEST_SITES="$PWD/$ci_sites"
    # Uji bolak-balik backup/restore (S21, karat-cli tests/backup_restore.rs:bolak_balik_db) butuh login root MariaDB
    # untuk membuat DB tujuan seperti bench `_new_site`/`setup_database`; tanpa ini uji itu dilewati diam-diam (G3).
    export KARAT_TEST_DB_ROOT_PASSWORD="$ORACLE_DB_ROOT_PASSWORD"
  else
    echo "PERINGATAN: uji integrasi DB dilewati ($why)"
    # Review G4 C-2: lewatnya uji DB (termasuk two_process.rs, acceptance 2) tidak lagi hanya peringatan di log.
    # Di gerbang >= M4 run `full` (oracle dan Redis Karat dinyalakan tahap oracle) gagal; tahap cepat (hook
    # pre-push) dan KARAT_CI_ALLOW_NO_DB_TESTS=1 hanya mencatatnya di history.tsv.
    history_line "$stage:uji-db" "dilewati ($why)"
    if [ "$(milestone_num)" -ge 4 ] && [ "${CI_FULL:-0}" = 1 ] && [ "${KARAT_CI_ALLOW_NO_DB_TESTS:-0}" != 1 ]; then
      echo "GAGAL: uji integrasi DB wajib di run full gerbang $MILESTONE ($why)" >&2
      return 1
    fi
  fi
  return 0
}
# heavy_test_plan: rencana `cargo test` tahap rust dan rust-db dari `cargo metadata --no-deps` (O8 M5-D4, S3b). Baris:
#   heavy <crate>:<target>  uji DB berat CI_HEAVY_DB_TESTS yang ada di workspace (dijalankan tahap rust-db);
#   tests <target>...       semua target uji integrasi lain (tahap rust: `--lib --bins --test ...` lalu `--doc`).
# Semua pemanggilan tetap `--workspace`, jadi fitur dependency sama dengan `cargo test --workspace` (tanpa kompilasi
# ulang). Rencana gagal (status 1) bila pemilihan per target tidak lagi setara cakupan bawaan `cargo test`: target lain
# bernama sama dengan uji berat, target ber-`test = false`, atau example/bench ber-`test = true`. Diuji
# scripts/ci-parallel-test.sh kasus 9.
heavy_test_plan() {
  local meta
  meta="$(cargo metadata --no-deps --format-version 1)" || return 1
  python3 -I -c '
import json, sys
want = {}
for e in sys.argv[1].split():
    c, _, t = e.partition(":")
    want.setdefault(t, set()).add(c)
meta = json.load(sys.stdin)
heavy, tests, bad = [], [], []
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    for t in p["targets"]:
        kind, name, tested = t["kind"], t["name"], t.get("test", True)
        where = "%s:%s" % (p["name"], name)
        if "test" in kind:
            if name not in want:
                if name not in tests:
                    tests.append(name)
            elif p["name"] in want[name]:
                heavy.append(where)
            else:
                bad.append(where + " (nama sama dengan uji DB berat)")
        elif "custom-build" in kind:
            continue
        elif "example" in kind or "bench" in kind:
            if tested:
                bad.append(where + " (example/bench test = true)")
        elif not tested:
            bad.append(where + " (test = false)")
if bad:
    sys.exit("heavy_test_plan: pemilihan per target tidak setara cargo test --workspace: " + ", ".join(bad))
for h in heavy:
    print("heavy " + h)
print("tests " + " ".join(tests))
' "$CI_HEAVY_DB_TESTS" <<<"$meta"
}
# rust_cargo_test: `cargo test --workspace` tahap rust (tanpa token jendela, lihat stage_rust). Bila rust-db ikut run ini
# (CI_HEAVY_DEFER=1) dan ada uji DB berat di workspace, tahap ini menjalankan `cargo test --workspace --lib --bins
# --test <semua uji lain>` lalu `--doc` (heavy_test_plan); uji beratnya dijalankan stage_rust-db.
rust_cargo_test() {
  local plan heavy tests
  if [ "${CI_HEAVY_DEFER:-0}" = 1 ]; then
    plan="$(heavy_test_plan)" || { echo "GAGAL: rencana uji DB berat (heavy_test_plan) tidak bisa dibuat" >&2; return 1; }
    heavy="$(awk '$1 == "heavy" { printf "%s%s", s, $2; s = " " }' <<<"$plan")"
  fi
  if [ -z "${heavy:-}" ]; then
    env -u KARAT_ORACLE_WINDOW cargo test --workspace
    return 0
  fi
  read -r -a tests <<<"$(awk '$1 == "tests" { $1 = ""; print }' <<<"$plan")"
  local targs=()
  for t in "${tests[@]}"; do targs+=(--test "$t"); done
  env -u KARAT_ORACLE_WINDOW cargo test --workspace --lib --bins "${targs[@]}"
  env -u KARAT_ORACLE_WINDOW cargo test --workspace --doc
  echo "uji DB berat ditunda ke tahap rust-db (O8): $heavy"
  history_line rust:uji-berat "ditunda ke rust-db: $heavy"
}
stage_rust() {
  ci_db_test_env rust
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  # Gerbang registri stub (K8, errata E-15): crates/karat-cli/tests/stub_registry.rs gagal bila ada baris
  # docs/stubs.md yang kolom "Dihapus di"-nya memuat milestone <= gerbang. Bawaannya sama dengan MILESTONE.
  export KARAT_STUB_GATE="${KARAT_STUB_GATE:-$MILESTONE}"
  echo "gerbang registri stub: KARAT_STUB_GATE=$KARAT_STUB_GATE${KARAT_STUB_REPORT:+ (KARAT_STUB_REPORT=1: aturan 7-9 laporan)}"
  # G1 M5: uji Rust tidak membawa token jendela oracle. `ci.sh full` berjalan di dalam jendela (KARAT_ORACLE_WINDOW
  # diekspor oracle_window_begin), padahal uji pagar oracle hidup (mis. dbdiff_db.rs
  # `reset_schema_aware_rebuild_and_mutation`: `reset_db` ke DB bukan `karat_*` wajib TIDAK-DIJALANKAN) mengandaikan
  # proses di luar jendela; uji DB hanya memakai karat_citest, jadi wewenang jendela tidak diperlukan di sini.
  # O8 (S3b): uji DB berat ditunda ke tahap rust-db bila tahap itu ikut run ini (rust_cargo_test, heavy_test_plan).
  rust_cargo_test
  # Validasi skema skenario saja; perbandingan dengan server ada di tahap difftest.
  cargo run -q -p karat-difftest -- --check scenarios
  # Skenario matriks scenarios/read/filter/ wajib sama dengan hasil generator (docs/m2/plan.md S10).
  cargo run -q -p karat-difftest -- gen --check
  # Uji drift tabel `mimetypes` Python oracle (S11 `scripts/gen-mimetypes.sh`, K-W3-7): hanya membaca container
  # backend oracle; tanpa oracle dilewati dengan peringatan, seperti uji integrasi DB.
  if oracle_running; then
    scripts/gen-mimetypes.sh --check
  else
    echo "PERINGATAN: uji drift mimetypes dilewati (oracle tidak jalan)"
  fi
  # Uji runner tahap ci.sh sendiri (K-G2-10 paralel e2e-karat/difftest, difftest_bin) dan ringkasan e2e-karat (review
  # G1 B-7); tanpa oracle, Karat, atau Playwright.
  scripts/ci-parallel-test.sh
  scripts/ci-e2e-report-test.sh
  # Keputusan salin aset/source app karat-env.sh (FORCE=1 tidak mengganti var/assets bila tag sama; G2-fix-c).
  scripts/karat-env.sh --self-test
  # Pagar target E2E (review G1 G1B-2/G1B-4, K-M5-20; permintaan ORCH pra-gelombang 2): tanpa jaringan dan DB.
  node e2e/scripts/target-kind-selftest.ts
  # Dokumen penutupan M4 (M4-D23 b): uji negatif pemeriksa (dokumen palsu ditolak), lalu dokumen repo dengan mode yang
  # dinyatakan baris "Status dokumen" docs/m4/report.md (draf: isian "diisi S18b" hanya dihitung; pra-stempel: hanya
  # isian stempel yang boleh tersisa; final: tanpa isian). Hasilnya dicatat di history.tsv.
  if [ "$(milestone_num)" -ge 4 ]; then
    local docs_out
    scripts/check-m4-docs.sh --self-test
    docs_out="$(scripts/check-m4-docs.sh 2>&1)" || { printf '%s\n' "$docs_out"; history_line rust:m4-docs GAGAL; return 1; }
    printf '%s\n' "$docs_out"
    history_line rust:m4-docs "$(printf '%s\n' "$docs_out" | tail -n 1)"
  fi
  # Dokumen penutupan M5 (M5-D23 a, M5-D3; S24): uji negatif pemeriksa, lalu dokumen repo. Selama docs/m5/report.md
  # belum ada (gladi G4) pemeriksa berjalan dalam mode kerangka (`--final` dan S26b menolaknya); sesudahnya mode dari
  # baris "Status dokumen" laporan (draf, pra-stempel, final; final mencocokkan tiga stempel run penutupan dengan
  # history.tsv, anggaran 55 menit K-M5-60). Baris history: `rust:check-m5-docs <mode>, ...`.
  if [ "$(milestone_num)" -ge 5 ]; then
    local m5_out
    scripts/check-m5-docs.sh --self-test
    m5_out="$(scripts/check-m5-docs.sh 2>&1)" || {
      printf '%s\n' "$m5_out"
      history_line rust:check-m5-docs GAGAL
      return 1
    }
    printf '%s\n' "$m5_out"
    history_line rust:check-m5-docs "$(printf '%s\n' "$m5_out" | tail -n 1 | sed 's/^check-m5-docs: mode //')"
  fi
  cargo build -q -p karat-cli
  # Smoke: karat serve menjawab ping lalu berhenti rapi saat SIGTERM. Site dipilih dari Host
  # (FR-SITE-2), jadi ping memakai site karat.localhost dari var/sites; tanpa var/sites (belum
  # make karat-env) hanya dicek bahwa server menjawab HTTP.
  local port="${KARAT_CI_SMOKE_PORT:-18021}" host=karat.localhost smoke_sites="${KARAT_CI_SMOKE_SITES:-var/sites}"
  KARAT_BIND="127.0.0.1:$port" KARAT_SITES="$smoke_sites" target/debug/karat serve &
  local pid=$!
  local body expect
  local curl_retry=(--retry 30 --retry-delay 1 --retry-connrefused --retry-all-errors)
  if [ -f "$smoke_sites/$host/site_config.json" ]; then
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
  # Acceptance 3 (S20, scheduler_two_procs) mencetak baris `acceptance:3` di log tahap ini, kecuali uji itu ditunda ke
  # tahap rust-db (O8, S3b), yang lalu mencatatnya dari lognya sendiri.
  [ "${CI_HEAVY_DEFER:-0}" = 1 ] || ACCEPTANCE_ONLY=3 acceptance_history karat "" bergerbang "$logdir/rust.log"
}
# Tahap latar O8 (M5-D4, S3b): uji DB berat CI_HEAVY_DB_TESTS, berpasangan dengan difftest (pair_of). Env uji DB sama
# dengan tahap rust (DB karat_citest dipulihkan lagi; tahap rust sudah selesai sebelum pasangan difftest mulai). Uji ini
# berjalan bersamaan dengan difftest dan e2e-karat, jadi wajib memakai DB, port, dan prefix Redis sendiri (bukan
# karat_dev/karat_difftest, 8021-8023). Kompilasi `nice` dengan CARGO_BUILD_JOBS bawaan 4 supaya tidak merebut CPU
# difftest; uji sendiri berjalan tanpa nice (acceptance 3 berbasis waktu). Tanpa uji berat di HEAD: ok dengan catatan.
# Acceptance 3 (S20, scheduler_two_procs) dicatat dari log tahap ini.
stage_rust-db() {
  local plan heavy=() item targs=()
  plan="$(heavy_test_plan)" || { echo "GAGAL: rencana uji DB berat (heavy_test_plan) tidak bisa dibuat" >&2; return 1; }
  mapfile -t heavy < <(awk '$1 == "heavy" { print $2 }' <<<"$plan")
  if [ ${#heavy[@]} -eq 0 ]; then
    echo "rust-db: tidak ada uji DB berat di workspace (CI_HEAVY_DB_TESTS: $CI_HEAVY_DB_TESTS)"
    history_line rust-db:uji "tidak ada di HEAD"
  else
    ci_db_test_env rust-db
    export KARAT_STUB_GATE="${KARAT_STUB_GATE:-$MILESTONE}"
    for item in "${heavy[@]}"; do targs+=(--test "${item#*:}"); done
    CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" nice -n 10 cargo test -q --workspace "${targs[@]}" --no-run </dev/null
    env -u KARAT_ORACLE_WINDOW cargo test --workspace "${targs[@]}" </dev/null
    history_line rust-db:uji "${heavy[*]}"
  fi
  ACCEPTANCE_ONLY=3 acceptance_history karat "" bergerbang "$logdir/rust-db.log"
}
# Tahap latar O8 (M5-D4, S22): acceptance 5 (scripts/acceptance5.sh --ci), berpasangan dengan difftest (pair_of).
# Biner karat-cli dan karat-difftest dibangun prepare_pair (KARAT_NO_BUILD=1); OE `ci`, port 8024/8025/16398, DB
# karat_citest_a5{k,o,b} dibersihkan skrip itu sendiri (juga sisa run terputus). Baris `acceptance:5` dicatat dari log
# tahap ini.
stage_backup-rt() {
  local rc=0
  KARAT_NO_BUILD=1 A5_LOG_DIR="$logdir/a5" scripts/acceptance5.sh --ci </dev/null || rc=$?
  ACCEPTANCE_ONLY=5 acceptance_history karat "" bergerbang "$logdir/backup-rt.log"
  return "$rc"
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
# Spec wajib lulus di oracle, jadi semua spec (termasuk @M4) bergerbang (M4-D3). Bunyi acceptance 1 dibuktikan dengan
# KT Submittable (seri KTS-, M4-D4 c); penjaga counter globalSetup dimatikan (CI=1) karena tahap ini berjalan di
# jendela dan oracle dipulihkan sesudahnya (stage_difftest atau oracle-final). Dari `full`: oracle dipulihkan dulu,
# supaya hasilnya tidak bergantung pada data agen.
stage_e2e-oracle() {
  if [ "${CI_FULL:-0}" = 1 ]; then
    restore_oracle
  fi
  local rc=0 json
  json="$(cd "$logdir" && pwd)/e2e-oracle.json"
  E2E_JSON_REPORT="$json" E2E_SUBMITTABLE="KT Submittable" CI=1 make e2e TARGET=oracle || rc=$?
  acceptance_history oracle "$json" bergerbang
  return "$rc"
}
# acceptance_history TARGET LAPORAN MODE [LOG...]: baris `acceptance:<n>` history.tsv dari laporan JSON Playwright dan
# baris `acceptance:<n>` di LOG (scripts/report/ci-stats.py acceptance, peta scripts/ci-acceptance-map.tsv). Data
# laporan, tidak menentukan hasil tahap (spec dan uji sendiri bergerbang). ACCEPTANCE_ONLY="3" membatasi nomor
# acceptance (tahap rust: 3; backup-rt S22: 5).
acceptance_history() {
  local target="$1" report="$2" mode="$3" args=() n res metric
  shift 3
  [ -f scripts/ci-acceptance-map.tsv ] || return 0
  # G4A-5 (review G4, K-M5-77): laporan JSON Karat bergerbang yang disebut tetapi tidak ada atau kosong di gerbang >= M5
  # bukan "tanpa baris" diam-diam (pemanggil berbasis log saja memberi REPORT kosong: tahap rust, rust-db, backup-rt).
  if [ "$target" = karat ] && [ "$mode" = bergerbang ] && [ -n "$report" ] && [ ! -s "$report" ] &&
    [ "$(milestone_num)" -ge 5 ]; then
    history_line acceptance:karat "GAGAL laporan JSON Playwright tidak ada atau kosong"
    return 1
  fi
  [ -s "$report" ] && args+=(--report "$report" --target "$target" --mode "$mode")
  for l in "$@"; do args+=(--log "$l"); done
  for n in ${ACCEPTANCE_ONLY:-}; do args+=(--only "$n"); done
  [ ${#args[@]} -gt 0 ] || return 0
  python3 -I scripts/report/ci-stats.py acceptance --map scripts/ci-acceptance-map.tsv "${args[@]}" |
    while IFS=$'\t' read -r n res metric; do
      history_line "$n" "$res $metric"
    done || true
}
# Skenario wajib lulus terhadap oracle (self-check) dan dipakai menilai Karat (oracle vs Karat).
# Self-check memulihkan oracle dan menyiapkan DB pristine lebih dulu (DIFFTEST_RESTORE=all): skenario
# `isolation: reset` (H8) berjalan berurutan dengan reset; tanpa pemulihan hasilnya TIDAK-DIJALANKAN (gagal).
stage_difftest-self() {
  # K-M5-74: penjaga tengah malam saat self-check mulai (harus diulang = status 75).
  local mg=0
  midnight_guard self-check || mg=$?
  [ "$mg" = 0 ] || return "$([ "$mg" = 3 ] && echo 75 || echo 1)"
  DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --property "$PROPERTY_SELF_CASES"
}
# history_line NAMA HASIL [DURASI]: baris tambahan target/ci/history.tsv untuk bagian tahap (uji paralel, bolak-balik,
# laporan M4, waktu bagian tahap).
history_line() { printf '%s\t%s\t%s\t%s\t%s\n' "$stamp" "$rev" "$1" "$2" "${3:--}" >>target/ci/history.tsv; }
# summary_get FILE KUNCI: nilai baris `kunci<TAB>nilai` (ringkasan DIFFTEST_SUMMARY_OUT dan m4-report.txt e2e-karat).
summary_get() { awk -F'\t' -v k="$2" '$1 == k { print $2; exit }' "$1" 2>/dev/null || true; }
# ci_now: jam penjaga tengah malam (epoch detik); uji mengganti fungsi ini (scripts/ci-parallel-test.sh kasus 12).
ci_now() { date +%s; }
# midnight_guard BAGIAN (K-M5-74; review G4 G4E-3, G4E-5): penjaga tengah malam bentuk tolak-mulai. BAGIAN `full` (awal
# `ci.sh full`), `self-check`, atau `oracle-vs-karat` (saat bagian itu mulai). Proyeksi dan putusan dari
# `scripts/report/ci-stats.py tengah-malam` (history.tsv, gerbang MILESTONE). Status 0 lolos (baris
# `penjaga:tengah-malam ok ...`), 3 harus diulang (pesan HARUS-DIULANG, baris `penjaga:tengah-malam harus diulang ...`,
# penanda $logdir/harus-diulang), 1 proyeksi gagal dihitung atau nilai KARAT_CI_MIDNIGHT_GUARD tidak dikenal.
# KARAT_CI_MIDNIGHT_GUARD=off (pengembangan saja): tanpa pemeriksaan, baris `penjaga:tengah-malam override ...` dan
# penanda $logdir/override-tengah-malam (baris `total` run menjadi `tidak-sah`). Diuji scripts/ci-parallel-test.sh kasus 12.
midnight_guard() {
  local part="$1" out rc=0 why
  case "${KARAT_CI_MIDNIGHT_GUARD:-on}" in
    on) ;;
    off)
      history_line penjaga:tengah-malam "override $part (KARAT_CI_MIDNIGHT_GUARD=off; run tidak sah untuk gerbang)"
      : >"$logdir/override-tengah-malam"
      echo "ci: PERINGATAN: penjaga tengah malam $part dimatikan (KARAT_CI_MIDNIGHT_GUARD=off): run tidak sah untuk gerbang" >&2
      return 0
      ;;
    *)
      echo "ci: KARAT_CI_MIDNIGHT_GUARD='${KARAT_CI_MIDNIGHT_GUARD}' tidak dikenal (on, off)" >&2
      return 1
      ;;
  esac
  out="$(python3 -I scripts/report/ci-stats.py tengah-malam --history target/ci/history.tsv --bagian "$part" \
    --now "$(ci_now)" --milestone "$MILESTONE")" || rc=$?
  why="$(cut -f3 <<<"$out")"
  case "$rc" in
    0)
      echo "ci: penjaga tengah malam lolos: $why"
      history_line penjaga:tengah-malam "ok $why"
      ;;
    3)
      echo "HARUS-DIULANG: penjaga tengah malam (K-M5-74): $why" >&2
      history_line penjaga:tengah-malam "harus diulang $why"
      : >"$logdir/harus-diulang"
      return 3
      ;;
    *)
      echo "GAGAL: penjaga tengah malam tidak bisa menghitung proyeksi $part (rc=$rc)" >&2
      return 1
      ;;
  esac
}
# oracle_cache_override TAHAP... (K-M5-82 c): DIFFTEST_ORACLE_CACHE_CLEAR=0 membuat oracle_cache_step
# scripts/difftest.sh melewati pembersih cache worker oracle K-M5-74 (G4-B) sebelum self-check dan oracle vs Karat. Bila
# run memuat tahap difftest atau difftest-self (satu-satunya pemakai env itu), override dicatat baris
# `pembersih:oracle-cache override ...` dan penanda $logdir/override-cache-oracle, sehingga baris `total` run menjadi
# `tidak-sah` (pola KARAT_CI_MIDNIGHT_GUARD=off; check-m5-docs.sh --final menuntut `total ok`). Diuji
# scripts/ci-parallel-test.sh kasus 13.
oracle_cache_override() {
  local s
  [ "${DIFFTEST_ORACLE_CACHE_CLEAR:-1}" = 0 ] || return 0
  for s in "$@"; do
    case "$s" in
      difftest | difftest-self)
        history_line pembersih:oracle-cache \
          "override DIFFTEST_ORACLE_CACHE_CLEAR=0 (pembersih cache worker oracle K-M5-74 dilewati; run tidak sah untuk gerbang)"
        : >"$logdir/override-cache-oracle"
        echo "ci: PERINGATAN: DIFFTEST_ORACLE_CACHE_CLEAR=0: pembersih cache worker oracle dilewati: run tidak sah untuk gerbang" >&2
        return 0
        ;;
    esac
  done
}
# difftest_bin ARG...: karat-difftest dari HEAD (dibangun difftest.sh atau di sini). Gagal build dicek eksplisit:
# pemanggil memakainya dalam konteks `||` (finalize_oracle), tempat `set -e` mati, sehingga dulu build yang gagal
# diabaikan dan biner lama dijalankan (catatan review G1 bagian 6, B8; diuji scripts/ci-parallel-test.sh).
difftest_bin() {
  cargo build -q -p karat-difftest || { echo "ci: build karat-difftest gagal" >&2; return 1; }
  target/debug/karat-difftest "$@"
}

# Langkah terakhir setiap jendela oracle (M4-D4 a): pulihkan snapshot DB dan berkas site (restore_oracle), lalu
#  1. fixtures/verify-v<n>.sql terbaru: baris "JUMLAH BEDA" = 0;
#  2. counter oracle (tabSeries, counter Document Naming Rule, sequence autoincrement; `karat-difftest counters`)
#     sama dengan DB pristine yang dibangun dari snapshot yang sama (ensure_pristine_db);
#  3. berkas site oracle = fixtures/files-v4.sha256 (verify_files; tanpa berkas itu: site tanpa berkas).
# Penanda $logdir/oracle-restored ditulis setelah restore_oracle berhasil (dibaca loop tahap).
finalize_oracle() {
  local rc=0 db sql out pristine base
  restore_oracle
  : >"$logdir/oracle-restored"
  db="$(oracle_db_name)"
  _check_db_name "$db"
  sql="$(ls fixtures/verify-v*.sql | sort -V | tail -n 1)"
  out="$(_mariadb_root -N "$db" <"$sql")" || { echo "GAGAL: $sql tidak bisa dijalankan" >&2; return 1; }
  printf '%s\n' "$out" | awk -F'\t' '$4 != "ok" { print "  BEDA: " $0 }'
  if printf '%s\n' "$out" | grep -qx $'JUMLAH BEDA\t0\t0\tok'; then
    echo "verify oracle: $sql JUMLAH BEDA 0"
  else
    echo "GAGAL: verify oracle $sql: $(printf '%s\n' "$out" | grep '^JUMLAH BEDA')" >&2
    rc=1
  fi
  pristine="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
  ensure_pristine_db "$pristine"
  base="$logdir/counters-snapshot.tsv"
  difftest_bin counters --oracle-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$pristine" \
    --out "$base" || rc=1
  difftest_bin counters --oracle-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db" \
    --compare "$base" || rc=1
  verify_files oracle || rc=1
  # O1 (S2, docs/m5/ci.md 7.2): checksum dan sidik skema DB oracle = DB pristine, dan DB pristine = manifest
  # fixtures/pristine-v<n>.sums (pristine_manifest_file; kosong bila manifest untuk snapshot lain, mis. sebelum G1 v5).
  local manifest margs=()
  manifest="$(pristine_manifest_file 2>/dev/null || true)"
  [ -n "$manifest" ] && margs=(--manifest "$manifest")
  difftest_bin reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --target "$db" --pristine "$pristine" --verify-only "${margs[@]}" || rc=1
  # M5-D5 k: penanda kotor `<kunci>.dirty` (ditulis oracle_window_begin) hanya dihapus bila semua langkah akhir lulus;
  # tanpa itu pemakai kunci bersama ditolak sampai jendela berikutnya memulihkan oracle.
  if [ "$rc" = 0 ] && declare -F oracle_dirty_clear >/dev/null; then
    oracle_dirty_clear || rc=1
  fi
  return "$rc"
}
stage_oracle-final() { finalize_oracle; }
# Tahap difftest (docs/m3/plan.md S4). Sejak gerbang M3:
#  1. restore_oracle + ensure_pristine_db, 2. self-check, 3. pulihkan lagi oracle dan DB Karat, 4. oracle vs Karat
#  + dbdiff penuh, 5. uji paralel P1-P4 oracle dan Karat (P1 bergerbang), 6. Karat dihentikan (difftest.sh),
#  7. uji bolak-balik DB karat_difftest. Sebelum M3: langkah 1-4 tanpa dbdiff penuh. Sejak M4 (M4-D4 a): 8. langkah
#  akhir jendela (finalize_oracle), dan ringkasan oracle vs Karat (DIFFTEST_SUMMARY_OUT: skenario di atas gerbang,
#  baris D-4 H5, 5xx H11, durasi per direktori) masuk history.tsv.
# timing_history FILE BAGIAN: baris W7 dari DIFFTEST_TIMING_OUT scripts/difftest.sh (`<langkah><TAB><detik><TAB><cara>`):
# `difftest:<langkah>` dengan cara pemulihan (reset/cadangan/penuh) dan durasinya, ditandai bagian run (self-check,
# oracle-vs-karat). Diuji scripts/ci-parallel-test.sh kasus 8.
timing_history() {
  local f="$1" part="$2" step secs how
  [ -s "$f" ] || return 0
  while IFS=$'\t' read -r step secs how; do
    [ -n "$step" ] || continue
    history_line "difftest:$step" "${how:--} $part" "${secs}s"
  done <"$f"
}
# jobs_history SUM BAGIAN: baris W7 `difftest:jobs-wait` dari kunci jobs_* ringkasan karat-difftest.
jobs_history() {
  local sum="$1" part="$2"
  [ -s "$sum" ] || return 0
  [ -n "$(summary_get "$sum" jobs_wait_count)" ] || return 0
  history_line difftest:jobs-wait \
    "$part $(summary_get "$sum" jobs_wait_count) tunggu, memo $(summary_get "$sum" jobs_memo_hits), probe lama $(summary_get "$sum" jobs_fallback_reads)" \
    "$(summary_get "$sum" jobs_wait_seconds)s"
  # W4 (S2): mode DIFFTEST_MYISAM run (`gate` bawaan sejak S9: selisih bergerbang di dbdiff skenario; `report`: jalan
  # kembali dbdiff::compare_report) dan selisih tabel non-transaksional yang hanya dilaporkan (handoff-wave2 bagian 9
  # butir 6, G2-fix-c: dulu selalu dicetak "laporan" walau mode gate). Ringkasan tanpa kunci myisam_mode = `?`.
  if [ -n "$(summary_get "$sum" myisam_report_lines)" ]; then
    local myisam_mode
    myisam_mode="$(summary_get "$sum" myisam_mode)"
    history_line difftest:myisam \
      "${myisam_mode:-?} $part $(summary_get "$sum" myisam_report_scenarios) skenario, $(summary_get "$sum" myisam_report_lines) baris laporan"
  fi
  # Rincian waktu harness lain (W7): reset, END_PAUSE, dbdiff penuh, property (detik), dan penghalang log O5
  # (`log_barrier=<n>x/<detik>s/<gagal>gagal`, hanya bila ringkasan memuat kunci log_barrier_*; G3-fix-h 3ca8ca3,
  # K-M5-61 e). Data laporan, tidak menentukan hasil tahap.
  [ -n "$(summary_get "$sum" reset_count)" ] || return 0
  local barrier=""
  [ -z "$(summary_get "$sum" log_barrier_count)" ] ||
    barrier=" log_barrier=$(summary_get "$sum" log_barrier_count)x/$(summary_get "$sum" log_barrier_seconds)s/$(summary_get "$sum" log_barrier_failures)gagal"
  # K-M5-73 b (G4-fix-h): isolasi opt-in dbdiff penuh, hanya bila ringkasan memuat kuncinya.
  [ -z "$(summary_get "$sum" full_dbdiff_isolations)" ] ||
    barrier="$barrier isolasi=$(summary_get "$sum" full_dbdiff_isolations)x/$(summary_get "$sum" full_dbdiff_isolation_seconds)s/$(summary_get "$sum" full_dbdiff_isolation_failures)gagal"
  history_line difftest:rincian \
    "$part reset=$(summary_get "$sum" reset_count)x/$(summary_get "$sum" reset_seconds)s end_pause=$(summary_get "$sum" end_pause_seconds)s full_dbdiff=$(summary_get "$sum" full_dbdiff_seconds)s property=$(summary_get "$sum" property_seconds)s$barrier"
}
# sides_history SUM: baris `difftest:sisi <serentak|berurutan> <n> langkah serentak` dari kunci sides_mode dan
# concurrent_steps ringkasan oracle vs Karat (O4, S3b), ditandai bila DIFFTEST_SERIAL_SIDES datang dari env (jalan
# kembali O4). Data laporan, tidak menentukan hasil tahap. Diuji scripts/ci-parallel-test.sh kasus 9.
sides_history() {
  local sum="$1" mode
  [ -s "$sum" ] || return 0
  mode="$(summary_get "$sum" sides_mode)"
  [ -n "$mode" ] || return 0
  history_line difftest:sisi \
    "$mode $(summary_get "$sum" concurrent_steps) langkah serentak${DIFFTEST_SERIAL_SIDES:+ (DIFFTEST_SERIAL_SIDES=$DIFFTEST_SERIAL_SIDES)}"
}
# ciopt_history RC TUNGGU [LOG]: baris `difftest:profil` (O2b, G2-fix-c). ciopt: `ciopt <ok|GAGAL> tunggu <n>s` dengan
# durasi = detik build dari baris `ciopt: ... dalam <n>s` log build (`-` bila gagal); tunggu = detik sesudah self-check
# selesai sampai build selesai (biaya jalur kritis). dev: `dev` saja. Diuji scripts/ci-parallel-test.sh kasus 10.
ciopt_history() {
  local rc="$1" waited="$2" log="${3:-}" secs
  if [ "$CI_PROFILE" != ciopt ]; then
    history_line difftest:profil dev
    return 0
  fi
  secs="$(sed -n 's/^ciopt: .* dalam \([0-9][0-9]*\)s$/\1/p' "$log" 2>/dev/null | tail -n 1)"
  history_line difftest:profil "ciopt $([ "$rc" = 0 ] && echo ok || echo GAGAL) tunggu ${waited}s" "${secs:+${secs}s}"
}
stage_difftest() {
  local rc=0 t0 sum="$logdir/difftest-summary.tsv" res prof_pid= prof_rc=0 wait_t0 mg=0
  # K-M5-74: penjaga tengah malam saat self-check mulai, sebelum build ciopt (harus diulang = tahap berhenti, status 75).
  midnight_guard self-check || mg=$?
  if [ "$mg" != 0 ]; then
    history_line difftest:self-check "$([ "$mg" = 3 ] && echo 'harus diulang' || echo GAGAL) (penjaga tengah malam)"
    return "$([ "$mg" = 3 ] && echo 75 || echo 1)"
  fi
  ensure_karat_redis
  # O2b (G2-fix-c): binary ciopt dibangun di latar selama self-check (self-check tidak memakai Karat); process group
  # tahap ini ikut menghentikannya bila ci.sh keluar (kill_groups).
  if [ "$CI_PROFILE" = ciopt ]; then
    scripts/difftest.sh --ciopt-build >"$logdir/ciopt-build.log" 2>&1 &
    prof_pid=$!
    echo "difftest: build profil ciopt di latar (pid $prof_pid, log $logdir/ciopt-build.log)"
  fi
  t0=$SECONDS
  local off0=$((SECONDS - ${ci_t0:-0}))
  DIFFTEST_RESTORE=all DIFFTEST_SUMMARY_OUT="$logdir/difftest-self-summary.tsv" \
    DIFFTEST_TIMING_OUT="$logdir/difftest-self-timing.tsv" \
    scripts/difftest.sh --self-check --property "$PROPERTY_SELF_CASES" || rc=1
  history_line difftest:self-check "$([ "$rc" = 0 ] && echo ok || echo GAGAL)" "$((SECONDS - t0))s"
  history_line difftest:offset "self-check mulai $off0 selesai $((SECONDS - ${ci_t0:-0}))"
  timing_history "$logdir/difftest-self-timing.tsv" self-check
  jobs_history "$logdir/difftest-self-summary.tsv" self-check
  wait_t0=$SECONDS
  if [ -n "$prof_pid" ]; then
    wait "$prof_pid" || prof_rc=$?
    if [ "$prof_rc" != 0 ]; then
      echo "GAGAL: build profil ciopt (rc=$prof_rc); oracle vs Karat menolak binary basi" >&2
      tail -n 30 "$logdir/ciopt-build.log" >&2 || true
      rc=1
    fi
  fi
  ciopt_history "$prof_rc" "$((SECONDS - wait_t0))" "$logdir/ciopt-build.log"
  # K-M5-74: penjaga tengah malam saat oracle vs Karat mulai.
  midnight_guard oracle-vs-karat || mg=$?
  if [ "$mg" != 0 ]; then
    history_line difftest:oracle-vs-karat "$([ "$mg" = 3 ] && echo 'harus diulang' || echo GAGAL) (penjaga tengah malam)"
    # Self-check atau build ciopt yang sudah gagal tetap GAGAL (status 1), tidak tertutup `harus diulang`.
    return "$([ "$mg" = 3 ] && [ "$rc" = 0 ] && echo 75 || echo 1)"
  fi
  t0=$SECONDS
  off0=$((SECONDS - ${ci_t0:-0}))
  res=ok
  if [ "$(milestone_num)" -ge 3 ]; then
    local par="$logdir/parallel.tsv" r
    : >"$par"
    KARAT_CI_PROFILE="$CI_PROFILE" DIFFTEST_RESTORE=all DIFFTEST_FULL_DBDIFF=1 DIFFTEST_PARALLEL="p1 p2 p3 p4" \
      DIFFTEST_PARALLEL_OUT="$par" DIFFTEST_SUMMARY_OUT="$sum" DIFFTEST_TIMING_OUT="$logdir/difftest-timing.tsv" \
      scripts/difftest.sh --milestone "$MILESTONE" --property "$PROPERTY_CASES" ||
      { rc=1; res=GAGAL; }
    history_line difftest:oracle-vs-karat "$res" "$((SECONDS - t0))s"
    history_line difftest:offset "oracle-vs-karat mulai $off0 selesai $((SECONDS - ${ci_t0:-0}))"
    timing_history "$logdir/difftest-timing.tsv" oracle-vs-karat
    jobs_history "$sum" oracle-vs-karat
    sides_history "$sum"
    while IFS=$'\t' read -r v t r; do
      history_line "difftest:parallel-$v-$t" "$([ "$r" = LULUS ] && echo ok || echo GAGAL)"
    done <"$par"
    t0=$SECONDS
    roundtrip_base_history
    if ROUNDTRIP_LOG_DIR="$logdir/roundtrip" scripts/roundtrip.sh "${DIFFTEST_DB:-karat_difftest}"; then
      history_line difftest:roundtrip ok "$((SECONDS - t0))s"
    else
      history_line difftest:roundtrip GAGAL "$((SECONDS - t0))s"
      rc=1
    fi
  else
    KARAT_CI_PROFILE="$CI_PROFILE" DIFFTEST_SUMMARY_OUT="$sum" \
      scripts/difftest.sh --milestone "$MILESTONE" --property "$PROPERTY_CASES" || { rc=1; res=GAGAL; }
    history_line difftest:oracle-vs-karat "$res" "$((SECONDS - t0))s"
  fi
  difftest_history "$sum" "$logdir/difftest.log" || rc=1
  # Subshell di luar kondisi supaya `set -e` berlaku di finalize_oracle dan restore_oracle (lihat run_stage).
  local frc
  t0=$SECONDS
  set +e
  ( set -euo pipefail; finalize_oracle )
  frc=$?
  set -e
  if [ "$frc" = 0 ]; then
    history_line difftest:oracle-final ok "$((SECONDS - t0))s"
  else
    history_line difftest:oracle-final GAGAL "$((SECONDS - t0))s"
    rc=1
  fi
  return "$rc"
}
# d4_mode SUM LOG: `on` bila atribusi log D-4 (H5, `--karat-log`) aktif di run oracle vs Karat, selain itu `off`.
# Sumber utama kunci `d4_mode` ringkasan DIFFTEST_SUMMARY_OUT (bila karat-difftest menulisnya); cadangannya baris
# `log Karat: <path> (atribusi D-4 ...)` yang dicetak karat-difftest saat --karat-log aktif (main.rs, sisi Karat saja;
# self-check oracle tidak mencetaknya), dibaca dari log tahap LOG.
d4_mode() {
  local m
  m="$(summary_get "$1" d4_mode)"
  if [ -n "$m" ]; then
    echo "$m"
  elif [ -n "${2:-}" ] && grep -q '^log Karat: .*(atribusi D-4 ' "$2" 2>/dev/null; then
    echo on
  else
    echo off
  fi
}
# difftest_history SUM [LOG]: baris history.tsv dari ringkasan run oracle vs Karat (M4-D3, H5, H11). Status 1 bila di
# gerbang >= M4 ringkasan tidak ada, gerbang ringkasan bukan gerbang run ini, atau H5 mati (review G4 C-2: mode di
# history.tsv dulu diturunkan dari nomor milestone, sehingga run dengan DIFFTEST_KARAT_LOG=0 tetap tercatat
# `tegas 0 baris`). Diuji scripts/ci-parallel-test.sh kasus 7.
difftest_history() {
  local sum="$1" log="${2:-}" mode rc=0
  if [ ! -s "$sum" ]; then
    history_line difftest:ringkasan "tidak ada"
    [ "$(milestone_num)" -lt 4 ]
    return
  fi
  history_line difftest:di-atas-gerbang \
    "$(summary_get "$sum" above_gate_passed)/$(summary_get "$sum" above_gate) lulus (tidak bergerbang)"
  if [ "$(milestone_num)" -ge 4 ] && [ "$(summary_get "$sum" gate)" != "$MILESTONE" ]; then
    echo "GAGAL: ringkasan difftest bergerbang '$(summary_get "$sum" gate)', bukan $MILESTONE" >&2
    rc=1
  fi
  if [ "$(d4_mode "$sum" "$log")" = on ]; then
    mode="$([ "$(milestone_num)" -ge 4 ] && echo tegas || echo laporan)"
    history_line difftest:d4-log "$mode $(summary_get "$sum" d4_lines) baris"
  elif [ "$(milestone_num)" -ge 4 ]; then
    echo "GAGAL: atribusi log D-4 (H5) mati di run oracle vs Karat gerbang $MILESTONE (review G4 C-2)" >&2
    history_line difftest:d4-log "GAGAL H5 mati"
    rc=1
  else
    history_line difftest:d4-log "mati"
  fi
  local h5="501=$(summary_get "$sum" karat_501)"
  h5="$h5 khusus-karat=$(summary_get "$sum" karat_only_5xx) tiruan-oracle=$(summary_get "$sum" mimic_5xx)"
  history_line difftest:5xx "$h5"
  return "$rc"
}
stage_e2e-karat() {
  # Ringkasan dari direktori log yang dipakai e2e-karat.sh, dan dihapus dulu supaya keluar dini tidak membaca laporan
  # run lama (review G1 B-7; diuji scripts/ci-e2e-report-test.sh).
  local rc=0 rep="${E2E_KARAT_LOG_DIR:-target/e2e-karat}/m4-report.txt" json
  json="$(cd "$logdir" && pwd)/e2e-karat.json"
  rm -f "$rep" "$json"
  ensure_karat_redis
  E2E_JSON_REPORT="$json" E2E_SUBMITTABLE="KT Submittable" scripts/e2e-karat.sh || rc=$?
  # G4A-5 (review G4, K-M5-77): tanpa laporan JSON Karat tidak ada baris acceptance 1, 2, 4 sisi Karat sama sekali.
  # Di bawah M5 tetap diam seperti dulu; kode keluar bukan nol dari e2e-karat.sh tidak ditimpa.
  if [ ! -s "$json" ] && [ "$(milestone_num)" -ge 5 ]; then
    history_line e2e-karat:laporan "tidak ada atau kosong"
    echo "GAGAL: laporan JSON e2e-karat tidak ada atau kosong (G4A-5, gerbang $MILESTONE)" >&2
    if [ "$rc" = 0 ]; then
      rc=1
    fi
  fi
  acceptance_history karat "$json" bergerbang || rc=1
  # H9 (ringkasan ditulis e2e-karat.sh dan run-tagged.sh). Cabang mode laporan `@M4` (`e2e-karat:m4`) dihapus S18 dan
  # cabang `@M5` (`e2e-karat:m5`) dihapus S26b (M5-D3): semua spec selalu bergerbang. Di gerbang >= M4 ringkasan wajib
  # ada dan menyatakan spec bergerbang serta H9 tegas; selain itu e2e-karat.sh atau run-tagged.sh berjalan dengan
  # milestone lain (env tidak terwaris) dan tahap gagal.
  if [ -s "$rep" ]; then
    cp "$rep" "$logdir/e2e-karat-m4-report.txt"
    history_line e2e-karat:h9 "$(summary_get "$rep" h9_mode) $(summary_get "$rep" h9_issues) isu"
    if [ "$(milestone_num)" -ge 4 ]; then
      if [ "$(summary_get "$rep" mode)" != bergerbang ]; then
        echo "GAGAL: ringkasan e2e-karat mode '$(summary_get "$rep" mode)', bukan bergerbang (gerbang $MILESTONE)" >&2
        rc=1
      fi
      if [ "$(summary_get "$rep" h9_mode)" != tegas ]; then
        echo "GAGAL: ringkasan e2e-karat H9 '$(summary_get "$rep" h9_mode)', bukan tegas (gerbang $MILESTONE)" >&2
        rc=1
      fi
    fi
  else
    history_line e2e-karat:ringkasan "tidak ada"
    if [ "$(milestone_num)" -ge 4 ] && [ "$rc" = 0 ]; then
      echo "GAGAL: e2e-karat.sh lulus tanpa ringkasan H9 (gerbang $MILESTONE)" >&2
      rc=1
    fi
  fi
  return "$rc"
}

for s in "${stages[@]}"; do
  if ! declare -F "stage_$s" >/dev/null; then echo "ci: tahap tidak dikenal: $s" >&2; exit 2; fi
done

# M4-D4 a, M4-D21 a: tahap yang menulis atau memulihkan oracle hidup memegang jendela eksklusif oracle.
writes_oracle() { case "$1" in e2e-oracle | difftest | difftest-self | oracle-final) return 0 ;; esac; return 1; }
need_window=0
for s in "${stages[@]}"; do writes_oracle "$s" && need_window=1; done
opened_window=0
# --- Process group tahap (review G3 E-2) -----------------------------------------------------------------------------
# Dulu tahap latar depan berjalan di process group ci.sh dan close_window hanya mengirim SIGTERM ke PID subshell
# run_pair, sehingga `kill <pid ci.sh>` membiarkan e2e-karat.sh (Playwright, dua karat serve di 8021/8023), difftest,
# dan anak-anaknya hidup sebagai yatim; run berikutnya bisa bertabrakan port atau pemulihan karat_dev.
stage_groups=()
# start_group LOG new|append FN ARG...: `FN ARG...` di subshell ber-`set -euo pipefail` di latar belakang, dengan
# process group sendiri (`set -m` sesaat; PGID = PID subshell) dan stdin /dev/null. Subshell sengaja tidak ditulis di
# kondisi `if`/`||` (lihat run_stage). PID di $group_pid, dicatat di stage_groups sampai wait_group.
start_group() {
  local log="$1" mode="$2"
  shift 2
  set -m
  if [ "$mode" = append ]; then
    ( set -euo pipefail; "$@" ) </dev/null >>"$log" 2>&1 &
  else
    ( set -euo pipefail; "$@" ) </dev/null >"$log" 2>&1 &
  fi
  group_pid=$!
  set +m
  stage_groups+=("$group_pid")
}
# wait_group PID: tunggu tahap PID tanpa memicu `set -e`; status keluarnya di $group_status. Sinyal yang di-trap
# (INT/TERM) memutus `wait` seketika, lalu trap keluar dan close_window menghentikan group yang masih tercatat.
wait_group() {
  local g keep=()
  set +e
  wait "$1"
  group_status=$?
  set -e
  for g in "${stage_groups[@]}"; do
    [ "$g" = "$1" ] || keep+=("$g")
  done
  stage_groups=("${keep[@]}")
}
# group_alive PGID: masih ada proses (bukan zombie) di process group itu?
group_alive() { ps -e -o pgid=,stat= | awk -v g="$1" '$1 == g && $2 !~ /^Z/ { f = 1 } END { exit !f }'; }
# kill_groups: SIGTERM ke setiap process group tahap yang masih tercatat (trap EXIT anak, mis. stop_both di
# e2e-karat.sh, sempat berjalan), tunggu paling lama CI_KILL_GRACE detik, lalu SIGKILL dan reap.
kill_groups() {
  local g i alive
  [ ${#stage_groups[@]} -gt 0 ] || return 0
  for g in "${stage_groups[@]}"; do
    kill -TERM -- "-$g" 2>/dev/null || true
  done
  for ((i = 0; i < ${CI_KILL_GRACE:-10} * 5; i++)); do
    alive=0
    for g in "${stage_groups[@]}"; do
      if group_alive "$g"; then alive=1; fi
    done
    [ "$alive" = 1 ] || break
    sleep 0.2
  done
  for g in "${stage_groups[@]}"; do
    # PID pemimpin juga dikirimi SIGKILL: bila subshell ternyata tidak menjadi pemimpin group (job control gagal),
    # `wait` di bawah tidak boleh menggantung.
    kill -KILL -- "-$g" 2>/dev/null || true
    kill -KILL "$g" 2>/dev/null || true
    wait "$g" 2>/dev/null || true
  done
  stage_groups=()
}
close_window() {
  # Tahap latar depan dan latar belakang yang masih hidup saat ci.sh keluar dihentikan beserta seluruh process
  # group-nya (review G3 E-2), sebelum jendela oracle dilepas.
  kill_groups
  if [ "$opened_window" = 1 ]; then
    oracle_window_end || true
    opened_window=0
  fi
}
# install_traps: EXIT -> close_window; INT/TERM -> keluar 130/143 (EXIT ikut berjalan). Dengan trap, `wait` di
# wait_group terputus seketika saat sinyal datang, bukan menunggu tahap selesai.
install_traps() {
  trap close_window EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
}
# K-M5-74 (G4-B): penjaga tengah malam tolak-mulai untuk `full`, sebelum jendela oracle dan tahap apa pun.
if [ "$*" = full ]; then
  mg=0
  midnight_guard full || mg=$?
  if [ "$mg" != 0 ]; then
    history_line total "$([ "$mg" = 3 ] && echo 'harus diulang' || echo GAGAL)" 0s
    exit "$([ "$mg" = 3 ] && echo 75 || echo 2)"
  fi
fi
oracle_cache_override "${stages[@]}"
install_traps
if [ "$need_window" = 1 ]; then
  if inside_oracle_window; then
    echo "ci: di dalam jendela oracle $(oracle_window_token)"
  else
    oracle_window_begin "ci-$stamp" >/dev/null || { echo "ci: jendela oracle tidak didapat (M4-D21 a)" >&2; exit 2; }
    opened_window=1
  fi
fi
# Dari `full`: e2e-oracle memulihkan oracle lebih dulu.
CI_FULL=0
[ "$*" = full ] && CI_FULL=1
export CI_FULL

failed=0
hard_failed=0
oracle_dirty=0
# report_stage TAHAP STATUS DURASI: hasil tahap ke layar dan history.tsv, `failed`, dan penanda oracle kotor. Status 75
# dengan penanda $logdir/harus-diulang (penjaga tengah malam K-M5-74) = `harus diulang`; selain itu `GAGAL` (juga
# `hard_failed`, yang membuat baris total tetap GAGAL walau penanda ada). Penanda $logdir/TAHAP.batas-waktu
# (stage_watchdog, K-M5-82 c) = `GAGAL batas-waktu` apa pun statusnya (tahap yang menangkap SIGTERM lalu keluar 0
# tetap gagal).
report_stage() {
  local s="$1" st="$2" dur="$3" result
  if [ -e "$logdir/$s.batas-waktu" ]; then
    result="GAGAL batas-waktu"
    failed=1
    hard_failed=1
  elif [ "$st" = 0 ]; then
    result=ok
  elif [ "$st" = 75 ] && [ -e "$logdir/harus-diulang" ]; then
    result="harus diulang"
    failed=1
  else
    result=GAGAL
    failed=1
    hard_failed=1
  fi
  echo "$result (${dur}s, log $logdir/$s.log)"
  printf '%s\t%s\t%s\t%s\t%ss\n' "$stamp" "$rev" "$s" "$result" "$dur" >>target/ci/history.tsv
  [ "${result%% *}" = GAGAL ] && tail -n 30 "$logdir/$s.log" | sed 's/^/    /'
  # Oracle ditulis tahap ini dan belum dipulihkan langkah akhir (finalize_oracle)?
  if [ -e "$logdir/oracle-restored" ]; then
    oracle_dirty=0
  elif writes_oracle "$s"; then
    oracle_dirty=1
  fi
  return 0
}
# run_stage TAHAP: jalankan stage_<TAHAP> di subshell ber-`set -euo pipefail` (start_group, process group sendiri) lalu
# tunggu. Subshell itu sengaja tidak ditulis di kondisi `if`/`||`: bash mengabaikan `set -e` di seluruh perintah yang
# dievaluasi sebagai kondisi (termasuk di dalam subshell), sehingga dulu tahap hanya gagal bila perintah TERAKHIRNYA
# gagal (mis. `cargo test` yang gagal di tengah stage_rust tetap `ok` selama smoke ping lulus).
run_stage() {
  local s="$1" start
  start=$SECONDS
  printf 'ci: %-12s ... ' "$s"
  rm -f "$logdir/oracle-restored"
  start_group "$logdir/$s.log" new "stage_$s"
  wait_group "$group_pid"
  report_stage "$s" "$group_status" "$((SECONDS - start))"
}
# pair_of A: tahap latar belakang calon pasangan A, berurutan (K-G2-10: e2e-karat dengan difftest; K-G3-6: e2e-oracle
# dengan rust; O8 M5-D4: backup-rt dengan difftest, tahap S22). run_stages hanya memasangkan tahap yang langsung
# mengikuti A di daftar tahap dengan urutan ini. Status 1 bila A tidak punya pasangan.
pair_of() {
  case "$1" in
    difftest) echo e2e-karat backup-rt rust-db ;;
    rust) echo e2e-oracle ;;
    *) return 1 ;;
  esac
}
# prepare_pair B: persiapan serial sebelum tahap latar belakang B. e2e-karat (K-G2-10, lihat kepala berkas): Redis
# Karat, biner karat-cli dan karat-difftest dari HEAD, lalu aset, source app, dan DB karat_dev lewat karat-env.sh
# TANPA FORCE (O7: aset dan source app disalin ulang hanya bila penanda tag berubah, DB dibuat bila belum ada;
# pemulihan karat_dev satu kali oleh e2e-karat.sh). backup-rt (S22): Redis Karat dan kedua biner yang sama (no-op bila
# e2e-karat sudah membangunnya). e2e-oracle tidak butuh persiapan.
prepare_pair() {
  case "$1" in
    e2e-karat)
      ensure_karat_redis
      cargo build -q -p karat-cli -p karat-difftest
      FORCE=0 KARAT_DB="${E2E_KARAT_DB:-karat_dev}" KARAT_SITES_DIR="${E2E_KARAT_SITES_DIR:-var/sites}" scripts/karat-env.sh
      ;;
    backup-rt)
      ensure_karat_redis
      cargo build -q -p karat-cli -p karat-difftest
      ;;
    *) : ;;
  esac
}
# pair_stage B: badan tahap latar belakang B dengan env pasangannya. e2e-karat: ALLOW_KARAT_DEV=1 karena dengan
# E2E_KARAT_FORCE=0 scripts/e2e-karat.sh memulihkan DB-nya lewat restore_karat_db, yang menolak karat_dev tanpa izin
# itu (temuan G3: run paralel pertama gagal "menolak memulihkan karat_dev"); jalur serial memulihkan karat_dev lewat
# `FORCE=1 karat-env.sh` tanpa penjaga yang sama.
# timed_pair_stage B: pair_stage B, lalu durasi sendiri tahap latar ke $logdir/B.secs lewat trap EXIT subshell
# start_group (juga saat gagal); run_pair mencatatnya `latar:<B>` (S3b: baris tahap latar memuat durasi pasangan).
timed_pair_stage() {
  pair_t0=$SECONDS
  pair_name="$1"
  trap 'echo "$((SECONDS - pair_t0))" >"$logdir/$pair_name.secs"' EXIT
  pair_stage "$1"
}
pair_stage() {
  case "$1" in
    e2e-karat) ALLOW_KARAT_DEV=1 KARAT_NO_BUILD=1 E2E_KARAT_FORCE=0 "stage_$1" ;;
    *) "stage_$1" ;;
  esac
}
# bg_limit B (K-M5-82 c; handoff-wave4 13.14 butir 6): batas waktu keras tahap latar B, dicetak `<detik><TAB><sumber>`
# dari `scripts/report/ci-stats.py batas-waktu` (p95 durasi `latar:B` ok gerbang MILESTONE x2, minimal 600 dtk; riwayat
# < 3 sampel: tetap 1200 dtk). Bila ci-stats.py gagal atau keluarannya bukan angka: tetap 1200 dtk dengan catatan.
bg_limit() {
  local out n
  out="$(python3 -I scripts/report/ci-stats.py batas-waktu --history target/ci/history.tsv --tahap "$1" \
    --milestone "$MILESTONE" 2>&1)" || true
  n="$(cut -f2 <<<"$out" | head -n 1)"
  if [ "$(cut -f1 <<<"$out" | head -n 1)" = batas-waktu ] && [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -gt 0 ]; then
    cut -f2,3 <<<"$out" | head -n 1
  else
    printf '1200\ttetap 1200 dtk: ci-stats.py batas-waktu gagal (%s)\n' "$(head -c 200 <<<"$out" | tr '\t\n' '  ')"
  fi
}
# stage_watchdog B PGID BATAS (K-M5-82 c): penjaga batas waktu tahap latar B (process group PGID), dijalankan run_pair
# lewat start_group di process group sendiri. Sesudah BATAS detik, bila pemimpin group B masih berjalan (bukan zombie:
# tahap yang sudah selesai tetapi belum di-reap run_pair tidak disentuh), tulis penanda $logdir/B.batas-waktu, SIGTERM
# ke seluruh group B (trap EXIT anak sempat berjalan), tunggu paling lama CI_KILL_GRACE detik, lalu SIGKILL. Durasi
# tahap ke $logdir/B.secs bila trap EXIT timed_pair_stage tidak sempat menulisnya (SIGKILL).
stage_watchdog() {
  local b="$1" g="$2" limit="$3" t0=$SECONDS st i
  sleep "$limit"
  st="$(ps -o stat= -p "$g" 2>/dev/null || true)"
  st="${st//[[:space:]]/}"
  case "$st" in "" | Z*) return 0 ;; esac
  : >"$logdir/$b.batas-waktu"
  echo "ci: GAGAL batas-waktu: $b masih berjalan sesudah ${limit}s; process group $g dimatikan (K-M5-82 c)"
  kill -TERM -- "-$g" 2>/dev/null || true
  for ((i = 0; i < ${CI_KILL_GRACE:-10} * 5; i++)); do
    group_alive "$g" || break
    sleep 0.2
  done
  kill -KILL -- "-$g" 2>/dev/null || true
  [ -s "$logdir/$b.secs" ] || echo "$((SECONDS - t0))" >"$logdir/$b.secs"
}
# run_pair A B...: tahap B... di latar belakang paralel dengan tahap A di latar depan (O8: satu tahap depan + N tahap
# latar), log dan status masing-masing terpisah (masing-masing process group sendiri). Persiapan setiap B
# (prepare_pair, di log B) serial lebih dulu, durasinya dicatat `prepare:<B>` untuk e2e-karat (W7); bila gagal, B
# gagal tanpa dijalankan dan tahap lain tetap berjalan seperti biasa. difftest memakai biner yang dibangun prepare_pair
# (KARAT_NO_BUILD=1). K-M5-82 c: setiap B yang dijalankan dijaga stage_watchdog dengan batas bg_limit; B yang lewat
# batas dimatikan dan dicatat `GAGAL batas-waktu` (baris tahap) serta `latar:<B> GAGAL batas-waktu <batas>s
# (<sumber>)`.
run_pair() {
  local a="$1" start st b i t0 lim
  shift
  local bs=("$@") pids=() sts=() wpids=() limits=()
  start=$SECONDS
  for ((i = 0; i < ${#bs[@]}; i++)); do
    b="${bs[$i]}"
    echo "ci: $b paralel dengan $a (K-G2-10, K-G3-6, O8; log $logdir/$b.log)"
    t0=$SECONDS
    start_group "$logdir/$b.log" new prepare_pair "$b"
    wait_group "$group_pid"
    st=$group_status
    [ "$b" = e2e-karat ] && history_line "prepare:$b" "$([ "$st" = 0 ] && echo ok || echo GAGAL)" "$((SECONDS - t0))s"
    if [ "$st" = 0 ]; then
      lim="$(bg_limit "$b")"
      limits[i]="$lim"
      echo "ci: batas waktu $b ${lim%%$'\t'*}s (${lim#*$'\t'}; K-M5-82 c)"
      start_group "$logdir/$b.log" append timed_pair_stage "$b"
      pids[i]=$group_pid
      start_group "$logdir/$b.log" append stage_watchdog "$b" "$group_pid" "${lim%%$'\t'*}"
      wpids[i]=$group_pid
    else
      echo "ci: persiapan $b gagal; $b tidak dijalankan" >>"$logdir/$b.log"
      pids[i]=
    fi
    sts[i]=$st
  done
  if [ "$a" = difftest ]; then
    KARAT_NO_BUILD=1 run_stage "$a"
  else
    run_stage "$a"
  fi
  for ((i = 0; i < ${#bs[@]}; i++)); do
    if [ -n "${pids[$i]}" ]; then
      wait_group "${pids[$i]}"
      sts[i]=$group_status
      # Penjaga yang sudah menembak dibiarkan selesai (SIGKILL sisa group sesudah CI_KILL_GRACE); selain itu
      # dihentikan.
      [ -e "$logdir/${bs[$i]}.batas-waktu" ] || kill -TERM -- "-${wpids[$i]}" 2>/dev/null || true
      wait_group "${wpids[$i]}"
    fi
  done
  for ((i = 0; i < ${#bs[@]}; i++)); do
    b="${bs[$i]}"
    if [ -s "$logdir/$b.secs" ]; then
      if [ -e "$logdir/$b.batas-waktu" ]; then
        lim="${limits[$i]}"
        history_line "latar:$b" "GAGAL batas-waktu ${lim%%$'\t'*}s (${lim#*$'\t'})" "$(cat "$logdir/$b.secs")s"
      else
        history_line "latar:$b" "$([ "${sts[$i]}" = 0 ] && echo ok || echo GAGAL)" "$(cat "$logdir/$b.secs")s"
      fi
    fi
    printf 'ci: %-12s ... ' "$b"
    report_stage "$b" "${sts[$i]}" "$((SECONDS - start))"
  done
}
# run_stages TAHAP...: tahap berurutan; tahap latar pair_of yang langsung mengikuti tahap depannya (urutan pair_of,
# boleh sebagian: `difftest e2e-karat`, `difftest e2e-karat backup-rt`, `rust e2e-oracle`) lewat run_pair kecuali
# CI_SERIAL=1.
run_stages() {
  local i=0 n=$# all=("$@") cands c j bg
  while [ "$i" -lt "$n" ]; do
    bg=()
    if [ "${CI_SERIAL:-0}" != 1 ] && cands="$(pair_of "${all[$i]}")"; then
      j=$((i + 1))
      for c in $cands; do
        if [ "${all[$j]:-}" = "$c" ]; then
          bg+=("$c")
          j=$((j + 1))
        fi
      done
    fi
    if [ ${#bg[@]} -gt 0 ]; then
      run_pair "${all[$i]}" "${bg[@]}"
      i=$((i + 1 + ${#bg[@]}))
    else
      run_stage "${all[$i]}"
      i=$((i + 1))
    fi
  done
}
# restore_history FILE: baris `restore:cadangan <db> <alasan>` (S2, KARAT_RESTORE_LOG) ke history.tsv.
restore_history() {
  local kind db why
  [ -s "$1" ] || return 0
  while IFS=$'\t' read -r kind db why; do
    [ -n "$kind" ] && history_line "$kind" "$db $why"
  done <"$1"
}
ci_t0=$SECONDS
run_stages "${stages[@]}"
# Langkah akhir jendela (M4-D4 a) bila tahap terakhir yang menulis oracle tidak menutup dirinya.
[ "$oracle_dirty" = 1 ] && run_stage oracle-final
close_window
restore_history "$KARAT_RESTORE_LOG"
# Durasi dinding run (W7, anggaran 45 menit; 55 menit untuk gerbang M5, K-M5-60; scripts/report/ci-stats.py).
# K-M5-74: penjaga tengah malam yang menolak bagian tahap = `harus diulang` (exit 75); override penjaga = `tidak-sah`.
if [ -e "$logdir/harus-diulang" ] && [ "$hard_failed" = 0 ]; then
  history_line total "harus diulang" "$((SECONDS - ci_t0))s"
  echo "ci: HARUS-DIULANG untuk $rev (penjaga tengah malam K-M5-74; bukan lulus)"
  exit 75
fi
total_res="$([ "$failed" = 0 ] && echo ok || echo GAGAL)"
[ "$total_res" = ok ] && [ -e "$logdir/override-tengah-malam" ] && total_res=tidak-sah
# K-M5-82 c: DIFFTEST_ORACLE_CACHE_CLEAR=0 (oracle_cache_override) juga membuat run tidak sah untuk gerbang.
[ "$total_res" = ok ] && [ -e "$logdir/override-cache-oracle" ] && total_res=tidak-sah
history_line total "$total_res" "$((SECONDS - ci_t0))s"

if [ "$total_res" = tidak-sah ]; then
  why=()
  [ -e "$logdir/override-tengah-malam" ] && why+=(KARAT_CI_MIDNIGHT_GUARD=off)
  [ -e "$logdir/override-cache-oracle" ] && why+=(DIFFTEST_ORACLE_CACHE_CLEAR=0)
  echo "ci: LULUS untuk $rev, TIDAK SAH untuk gerbang (${why[*]})"
elif [ "$failed" = 0 ]; then
  echo "ci: LULUS untuk $rev"
else
  echo "ci: GAGAL untuk $rev"
fi
exit "$failed"
