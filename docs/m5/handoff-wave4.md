# Serah terima gelombang 4 M5 (gerbang G4)

Agen gerbang G4, 19 Desember 2026, mulai 20.47 WIB. Port 19540 (proses kedua 19545; OE `SANDBOX_STAGE=g4`
19797/19897/19997), DB `karat_m5g40` (DB OE `karat_m5g40_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G4, 4.3,
M5-D3, M5-D4, M5-D5 (a, k), M5-D7 d, M5-D19, M5-D22, keputusan K-M5-1..K-M5-65 ([decisions.md](decisions.md); K-M5-60
anggaran 55 menit; K-M5-61..K-M5-65 rute butir gelombang 4 ke G4), dan handoff tahap gelombang 4 (`handoff-s22.md`..
`handoff-s25.md`, `handoff-g3fixu.md`, `handoff-g3fixj.md`, `handoff-g3fixh.md`).

Dokumen ini merangkum gelombang 4 (S22-S25, G3-fix-u, G3-fix-j, G3-fix-h) dan hasil G4. Review adversarial G4 dan
regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

**Status G4: selesai dengan satu syarat lanjut tidak terpenuhi (partial).** Langkah 0-9 dikerjakan. Gladi resik
`KARAT_MILESTONE=M5 scripts/ci.sh full` `20261219T163102Z` (`99f4537`) **GAGAL** di oracle vs Karat oleh temuan gerbang
M5 (bagian 6: tiga segmen dbdiff penuh skenario M5 ber-DEV, deterministik; `telemetry_site_age` lewat tengah malam; satu
langkah `self_settings` tidak berulang), meskipun waktunya 2.693 dtk (44,9 menit) di dalam anggaran 55 menit (K-M5-60).
Syarat lain lulus: registri `KARAT_STUB_GATE=M5` hijau, E-18 lengkap, audit method 5/5, gerbang flake M5 141/141 x3,
acceptance 3 tiga kali berturut-turut, acceptance 5 dua kali (+ dua kali di gladi), spec `@M5` Karat dua proses 57/57
dan oracle berpemulihan enam run, self-check Karat-vs-Karat 675/675. K-M5-61 a-f selesai (f: `karat-cli:admin` ke
`CI_HEAVY_DB_TESTS`, `99f4537`). Usulan G4-fix baru: bagian 10 butir 7-8 (wajib sebelum S26b). Gladi ulang sesudah
gelombang 5 (K-M5-67): bagian 13.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 20.52: HEAD `948e296` bersih; tidak ada proses tahap atau container `karat-m5-*`; tidak ada `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot `res-lock` bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, kunci Redis `karat_m5*`/`karat_test_*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 35 GB -> 7,4 GB, `/` 11 GB bebas, `/home` 69 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `KARAT_STUB_GATE=M5 stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G4 (K-M5-61 a-f, K-M5-65 a/d) | selesai 22.40: `scripts/heavy.sh make check` rc 0 (2023 lulus, 0 gagal, 4 diabaikan, 8 mnt 9 dtk); `cargo deny check` advisories/bans/licenses/sources ok; `commit-own-test.sh` 810 lulus 0 gagal; `res-lock.sh --self-test` 40 lulus 0 gagal; `KARAT_STUB_GATE=M5 ... stub_registry` 15 lulus sesudah teks 10 baris (K-M5-61 b, butir 4). Patch `admin_db` (K-M5-61 a) dan `perm_two_appstate` sebagai himpunan (K-M5-61 c), `log_barrier` di riwayat `ci.sh` dan `rt_check` lewati `DefaultValue` (K-M5-61 e), DEV-57 (K-M5-65 a), catatan uji `scheduled_job_type` (K-M5-65 d) ditulis. Self-test harness `--repeat 2` 22/22 (W2); tahap `rust` `KARAT_MILESTONE=M5` lulus utuh tiga kali (W6a-c, termasuk `admin_db` dan `perm_two_appstate`; K-M5-61 a dan c terbukti); K-M5-61 f diputuskan dari angka gladi (W7, bagian 6) | `3354f02`, `274c046`, `53cd920` |
| (2) Di luar kunci: uji acceptance 3 x3, spec `@M5` `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, acceptance 5 x2 | selesai 22.57. Spec `@M5` Karat dua proses selesai 21.12-21.23: `scripts/e2e-karat.sh --grep @M5 --repeat-each=3` (A 19540, B 19545, worker, `KARAT_MILESTONE=M5`, DB `karat_m5g40`, `res-lock run playwright`) **57/57 lulus** (19 test x 3, 10,1 menit); acceptance 1/2/3/4 karat 9 test masing-masing, 0 dilewati, latensi `eventually` p50 110/19/-/97 ms, maks 113/68/-/246 ms; log A, B, worker 0 `Karat M1:`, 0 respons 5xx. Self-check Karat-vs-Karat (`--self-check-target karat --milestone M5`, 19540, `DIFFTEST_RESTORE=karat`) 21.23-21.45: **675/675 lulus**, 6.849 PASS, 0 FAIL, 0 DEV, 1.157 dtk badan (21,6 menit dinding); D-4 4 baris di 2 skenario M6 (`write/user/change_password_outgoing`, `reset_password_outgoing`: insert Email Account D-4 S-DOC-12, diharapkan), 501 Karat 2, 5xx khusus Karat 0, tiruan oracle 605; reset 212 kali 109 dtk; penghalang log O5 675 kali 9,7 dtk (0 gagal), `END_PAUSE` 4,2 dtk. Acceptance 5 (`scripts/acceptance5.sh`, `A5_STAGE=g4`, OE 19797/19897) 21.45-21.53 dua kali berturut-turut **LULUS** (209 dan 210 dtk; `acceptance:5 ok ... dua arah, 344 tabel, negatif 3x2`; pembersihan OE, DB `karat_m5g40_a5*`, dan Redis sendiri). Uji acceptance 3 x3 dijalankan di jendela sebagai `ci.sh rust e2e-oracle` (tahap `e2e-oracle` menulis oracle, pola G3): W6a/W6b/W6c **lulus tiga kali berturut-turut** (I0 9,7/9,5/9,7 dtk, 13/12/13 slot grid, `percobaan 1`) | `2ce8cce`, `1386692`, `95f94ce`, `e4e83ae` |
| (3) Jendela G4 | selesai 21.46-00.21 (W1-W10): semua langkah jendela lulus kecuali gladi resik (W7 gagal oleh commit agen sendiri, W7b gagal oleh temuan gerbang M5, bagian 6); jendela ditutup bersih | `4be282e`, `087003f`, `99f4537` |
| (4) Notice, registri multi-tahap, Upstream map | selesai 21.10 (satu commit, M5-D22 a): `THIRD_PARTY_NOTICES.md` (python-dateutil 2.9.0.post0, sqlparse 0.6.0, Pygments 2.21.0 atribusi asal, tambahan CPython gelombang 4; teks lisensi dari image oracle, alamat email dibuang, K-M5-2); `docs/deps.md` (fancy-regex, data dan pustaka Python yang ditiru: pytz, python-dateutil, sqlparse, K-M5-61 d); `docs/stubs.md` 10 baris (S-DESK-05, S-DESK-09 jujur K-M5-63 a, S-DOC-08, S-DOC-10, S-DOC-12, S-DOC-21, S-HTTP-02, S-HTTP-21, S-HTTP-24 tanpa (d), S-PERM-01); DEV-57 `docs/deviations.md`; komentar dua skenario `write/`; `docs/upstream-map.md` baris S22, S23, G3-fix-u/G3-fix-j; `check-m5-docs.sh` kerangka LULUS (7 peringatan milik S26) | (commit ini) |
| (5) `interfaces.md` dicocokkan dengan HEAD | selesai 21.11: bagian 14 baru `docs/m5/interfaces.md` (perubahan tanda tangan lintas tahap `run_method_on` kwargs, `cast::cast` `FrappeResult`, `DefaultsFile::create`/`run_sql`, `match_rules` -> `Resolved`; nama publik per tahap G3-fix-j, G3-fix-u, G3-fix-h, S22, S23; S24/S25 tanpa API Rust); 112 nama diperiksa ada di HEAD (skrip pencocok di scratch) | (commit ini) |
| (6) Butir unchecked review G3 (review-g3.md 4.4) | selesai: A6, A13, B8, B13, D1, E1, E3, E6 semuanya checked (bagian 8) | commit dokumen ini |
| (7) Pemantauan ambang 3x dan proyeksi milestone | selesai: tidak ada tahap > 3x; gelombang 4 1,47x, kumulatif 1,36x; proyeksi ±10,9-12,3 H; U3 tetap informasi (bagian 7) | commit dokumen ini |
| (8) Handoff gelombang 4 lengkap | selesai 00.30 (bagian 1-12) | commit dokumen ini |
| (9) Pembersihan | selesai 00.22 (bagian 12) | commit dokumen ini |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G4-m5`, pemulihan dan verifikasi pembuka | 21.46 | 21.47 | `oracle_window_begin G4-m5`: pid penahan 714043, token di scratch `m5-g4/win/window.env`, `.dirty` ditulis (`prev=` kosong). Sebelum pemulihan `tabSessions` 0; `restore_oracle` cepat 5,5 dtk (`reset-db` 2 DML: sisa `last_active`/`last_ip` review G3, `user_limited` dan `user_sysmgr`), `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_m5g40_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, pristine cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 21.53 | 21.54 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: **22/22** (11 skenario x 2, termasuk `ddl_*`, `settle_job`, `settle_job_karat`), 94 PASS, 0 FAIL, 0 DEV, 74 dtk |
| W3 Spec `@M5` oracle berpemulihan dengan rekaman method (prosedur handoff-s24 "Jendela G4") | 21.54 | 22.03 | `restore_oracle` 1,5 dtk + verifikasi (verify-v5 0, counter 94 sama, berkas, verify-only, `tabSessions` 0), lalu `E2E_RECORD_METHODS=... TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=desk --grep @M5` (`res-lock run playwright`): **17 lulus, 2 dilewati** (3,1 menit); yang dilewati dua test tulis `desk-jobs-scheduler.spec.ts` (Execute, Enable Scheduler) yang oleh rancangan dilewati di oracle hidup juga di jendela gerbang (plan 5.2: `activate_scheduler` membangunkan container scheduler oracle). Ringkasan rekaman 62 method; dibanding rekaman OE S24 (63) hilang `scheduled_job_type.execute_event` dan `frappe.utils.scheduler.activate_scheduler` (hanya dari dua test itu) dan bertambah `frappe.desk.doctype.route_history.route_history.deferred_insert`. Audit pertama `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test oracle_methods` GAGAL 4/5 (`rekaman_m5_memuat_method_desk_admin`: `execute_event` tidak ada). Perbaikan integrasi: `e2e/tests/data/oracle-methods-m5.json` = rekaman oracle berpemulihan + dua entri OE S24 itu, `source` menyebut keduanya (64 method); audit ulang **5/5 lulus** di gerbang M5 (biner uji yang sama, data dibaca saat jalan) |
| W4 Gerbang flake: self-check berpemulihan 141 skenario `milestone: M5` + 2 skenario M6 G3-fix-u `--repeat 3` | 21.57 | 22.28 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --milestone M5 --only-exact <143> --repeat 3`: **428/429**, 4.496 PASS, 1 FAIL, 0 DEV, 1.826 dtk badan (30,5 menit; reset 432 kali 330 dtk; tunggu job 1.158 kali 578 dtk, 297 dari memo O3; 5xx tiruan oracle 60, 501/5xx khusus Karat 0). **Semua 141 skenario M5 lulus 3/3**, termasuk 22 skenario `ddl: true` (harness `DdlSnapshot` pristine G3-fix-h), `write/customize/validation_errors` dan `unique_orphan` (G3A-2, K-M5-45 d), dan 21 skenario M5 gelombang 4. Satu-satunya gagal: `write/user/change_password_outgoing` (M6, G3-fix-u) putaran 1/3 dbdiff akhir: Notification Log "Your password was changed by" (job `enqueue_create_notification` sesudah commit) baru ada di sisi A (dan Version/`modified` Notification Settings ikut bergeser); putaran 2 dan 3 lulus. Direktori terberat (badan 3 putaran, dtk): `write/customize` 320, `write/user` 279, `write/timeline` 271, `desk/realtime` 138 |
| W4b Perbaikan harness `write/user/change_password_outgoing` | 22.10 | 22.31 | langkah 3 dan 9 mendapat db_check `tabNotification Log` (`type`, `for_user`, `subject`, `from_user`, `read`) ber-`settle` 5000 (pola `write/harness/settle_job`, `5d682f0`); isi perbandingan tidak dilonggarkan (dbdiff akhir tetap utuh, db_check menambah perbandingan). Self-check berpemulihan `--repeat 5` **5/5**, 60 PASS, 0 FAIL (54 dtk) |
| W5 Oracle vs Karat (19540, `karat_m5g40`) 23 skenario gelombang 4 + 22 skenario `ddl: true` (42 unik) | 22.28 | 22.30 | `DIFFTEST_RESTORE=all DIFFTEST_PORT=19540 DIFFTEST_DB=karat_m5g40 scripts/difftest.sh --milestone M5 --only-exact <42>` (O4 serentak, worker Karat, penghalang log O5): **40 lulus, 0 gagal bergerbang**, 2 gagal di luar milestone gerbang (`write/user/reset_password_outgoing` dan `change_password_outgoing`, M6: insert Email Account D-4 S-DOC-12 di Karat, diharapkan handoff-g3fixu); 431 PASS, 6 FAIL (keenamnya di dua skenario M6 itu), 8 DEV; 171 dtk. H5: 2 baris D-4 di dua skenario M6 itu; 501 Karat 2, 5xx khusus Karat 0, tiruan oracle 27; penghalang log 42 kali 0,1 dtk (0 gagal). Semua skenario S22 (`desk/backups/*`, `read/backups/*`, `write/backups/route_traversal`), S23 (`between_non_ascii`, `review_dnr_sanitize_column_upper`, `redirect_regex`), S25 (`read/bench/*`), G3-fix-u (`replicate_role`, `mentions_cache`, `docinfo_comments`, `get_next`), G3-fix-j (`limit_digits_4301`, `int_default_4301`, `int_digits_4301`), G3-fix-h (`validation_errors`, `unique_orphan`), dan 22 skenario `ddl: true` lulus |
| W6 `ci.sh rust e2e-oracle` x3 (acceptance 3 berpasangan dengan e2e-oracle, `KARAT_MILESTONE=M5`) | 22.32 | 22.57 | percobaan pertama 22.31 ditolak `ci.sh` (tree belum bersih: perbaikan W4b belum di-commit); dijalankan ulang sesudah commit. W6a `20261219T153247Z` (`087003f`) **LULUS** 487 dtk: `rust` 483 dtk (termasuk `admin_db` berpatch, `perm_two_appstate`, uji DB review G3, `oracle_methods` gerbang M5, `check-m5-docs` kerangka LULUS) ‖ `e2e-oracle` (latar 298 dtk; acceptance 1/2/4 oracle ok, acceptance 3 spec 3 test 2 dilewati oleh rancangan), `oracle-final` ok 4 dtk; acceptance 3 ok I0 9,7 dtk. W6b `20261219T154054Z` (`087003f`) **LULUS** 495 dtk (`rust` 491, latar `e2e-oracle` 296), acceptance 3 ok I0 9,5 dtk. W6c `20261219T154909Z` (`95f94ce`) **LULUS** 485 dtk (`rust` 481, latar `e2e-oracle` 295), acceptance 3 ok I0 9,7 dtk, 13 slot grid 13 dieksekusi. Ketiganya `percobaan 1`, enqueue 16 = SJL 16, acceptance 1/2/4 oracle ok. `.dirty` ditulis ulang (`m5-g4/mark-dirty.sh`) sebelum tiap run |
| W7 Gladi resik `KARAT_MILESTONE=M5 scripts/heavy.sh scripts/ci.sh full` (`e4e83ae`) | 22.57 | 23.28 | `20261219T155714Z` **GAGAL** 1.882 dtk oleh agen gerbang sendiri: commit progres `0fba74c` (23.05, hanya handoff) di tengah run mengganti HEAD, lalu `difftest` menolak binary `ciopt` sebagai basi tepat sebelum oracle vs Karat (`stamp untuk rev e4e83ae…, tree sekarang 0fba74c…`, penjaga O2b `ciopt_stale_reason` membandingkan rev stamp dengan HEAD; `difftest:oracle-vs-karat GAGAL 1s`). Penjaga bekerja sesuai rancangan; bukan regresi Karat atau harness. Bagian yang lulus: `oracle` 8; `rust` 370 (uji berat ditunda, tanpa kompilasi) ‖ `e2e-oracle` latar 322 (acceptance 1/2/4 oracle ok); `audit` 3; self-check ok 1.472 dtk (675/675, 6.849 PASS, reset 212 kali 199 dtk, tunggu job 625 kali 337 dtk, `END_PAUSE` 0); `ciopt` dibangun di latar 653 dtk; roundtrip ok 23; `oracle-final` ok 3 (`.dirty` dihapus); `e2e-karat` latar 385 (35 lulus, acceptance 1-4 Karat ok, H9 tegas 0 isu); `backup-rt` latar 307 (acceptance 5 ok 274 dtk); `rust-db` latar 210 (acceptance 3 ok I0 9,5 dtk, 12 slot, enqueue 17 = SJL 17). Angka pasangan pertama dipakai untuk K-M5-61 f (bagian 4). Pelajaran: tidak ada commit selama `ci.sh full` |
| W7b Gladi resik ulang (`KARAT_MILESTONE=M5 scripts/heavy.sh scripts/ci.sh full`, HEAD `99f4537`) | 23.31 | 00.16 | `20261219T163102Z` **GAGAL** 2.693 dtk (44,9 menit, di dalam anggaran 3.300 dtk, sisa 607): `oracle` ok 7; `rust` ok 317 (uji berat termasuk `karat-cli:admin` ditunda) ‖ `e2e-oracle` latar 314 (acceptance 1/2/4 oracle ok); `audit` ok 2; `difftest` GAGAL 2.365 ‖ `e2e-karat` ok (latar 331; acceptance 1-4 Karat ok, H9 tegas 0 isu) ‖ `backup-rt` ok (latar 308; acceptance 5 ok 274 dtk) ‖ `rust-db` ok (latar 285; acceptance 3 ok I0 9,5 dtk, 13 slot, enqueue 15 = SJL 15). Self-check ok 1.401 dtk (675/675); `ciopt` hangat 1 dtk; oracle vs Karat GAGAL 940 dtk: 669 lulus, **4 gagal bergerbang** (`desk/boot_fixture_v4_misc`, `desk/boot_user_limited`, `desk/boot_user_perm`: `boot.telemetry_site_age` oracle 13 Karat 14 karena run melewati tengah malam Asia/Jakarta dan `site_age` upstream `@site_cache(ttl=12 jam)`; `write/user/self_settings` langkah 8 oracle mengembalikan default global `kt-simple-seed-2`), 2 M6 di luar gerbang, dan **3 segmen dbdiff penuh GAGAL** (skenario M5 ber-DEV yang meninggalkan selisih DB: DEV-54 `login_fail_cold_cache`, DEV-49 `rename_fieldname`, DEV-46 `remove_attach_non_str`); P1-P4 kedua target ok, roundtrip ok 20, `d4-log` tegas 2, 5xx 501=2 khusus Karat 0 tiruan 605, `oracle-final` ok 4. Bagian 6 |
| W8 Repro temuan W7b (oracle vs Karat 8 skenario, `DIFFTEST_FULL_DBDIFF=1`, 19540/`karat_m5g40`) | 00.19 | 00.20 | `.dirty` ditulis ulang; ketiga segmen dbdiff penuh GAGAL lagi (deterministik); `desk/boot_user_limited` dan `self_settings` lulus (cache `site_age` oracle sudah segar; `self_settings` tidak berulang); `login_lockout` langkah 20 gagal `ip_address` `10.0.2.1`/`127.0.0.1` hanya di subset ini (lulus di W7b penuh). Bagian 6 |
| W9 Langkah akhir M5-D5 a | 00.21 | 00.21 | `restore_oracle` 1,6 dtk (10 DML), verify-v5 `JUMLAH BEDA 0`, counter 94 sama (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, pristine cocok manifest, `reset-db --verify-only` sama, `tabSessions` 0 sebelum dan sesudah; `oracle_dirty_clear` |
| W10 Tutup jendela | 00.21 | 00.21 | `oracle_window_end` (pid 714043); tidak ada `/tmp/karat-oracle.lock.dirty` atau `.window`. Lama jendela 2 jam 35 menit (batas 4 jam) |

## 1. Pemeriksaan awal (langkah 0)

- 20.47-20.52: `git status --short` kosong di HEAD `948e296`; tidak ada proses tahap (`karat serve`/`worker`/Playwright/
  `karat-difftest`), container `karat-m5-*`, `/tmp/karat-oracle.lock.dirty` atau `.window`; semua slot `res-lock` bebas
  (`MemAvailable` ±8 GB); tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, kunci Redis `karat_m5*`/`karat_test_*`
  (Redis Karat 81 kunci, semuanya milik `karat_dev`/`karat_citest`/`karat_difftest`), worktree tambahan, atau
  `target/wip/`. Satu proses `du` baca-saja atas `/mnt` milik sesi lain (bukan agen Karat) dibiarkan.
- Prune awal yang diizinkan untuk gerbang: `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`, `target/debug` 35 GB ->
  7,4 GB; `df -h /` 11 GB bebas, `/home` 69 GB bebas.

## 2. Syarat lanjut G4 (plan bagian 3.3) dan bukti Karat-saja (langkah 2)

| Syarat (plan 3.3 baris G4; anggaran K-M5-60) | Hasil |
| --- | --- |
| Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` lulus <= 55 menit, tahap `rust` lulus termasuk `check-m5-docs.sh` mode kerangka | **Tidak terpenuhi.** Waktu di dalam anggaran (W7b 2.693 dtk = 44,9 menit <= 55; tahap `rust` lulus termasuk `check-m5-docs.sh` kerangka di W6a-c, W7, W7b), tetapi `ci.sh full` GAGAL di oracle vs Karat oleh temuan gerbang M5 (bagian 6): tiga segmen dbdiff penuh skenario ber-DEV (deterministik, G4-A), `telemetry_site_age` lewat tengah malam (G4-B), satu langkah `self_settings` yang tidak berulang (G4-C). W7 gagal oleh commit agen gerbang di tengah run. Butuh G4-fix (bagian 10 butir 7-8) lalu gladi ulang sebelum S26b |
| Registri tanpa token <= M5 (kecuali butir yang menunggu keputusan user, dicatat) | **Lulus.** `KARAT_STUB_GATE=M5 stub_registry` 15/0 sesudah `3354f02` (aturan 6, 7, 7b, 8, 9 tegas); `check-m5-docs` "gerbang M5 0 bertoken <= M5 dan 0 aturan 7b". Tidak ada baris yang menunggu keputusan user: K-M5-39..42 sudah diputuskan (`d920828`), K-M5-63 a membuat S-DESK-09 berjangkar M7 untuk sisa eksotis dan port tautan/gambar di G4-fix sebelum penutupan |
| Daftar 5xx tiruan M5 (E-18) lengkap | **Lengkap.** Bagian 9: oracle vs Karat gladi W7b 605 langkah di 175 skenario, berlabel M5 60 langkah di 30 skenario; 501 Karat 2 (M6, di luar gerbang), 5xx khusus Karat 0; `desk/` tanpa tiruan baru |
| Audit method hijau | **Lulus.** Rekaman oracle berpemulihan semua spec `@M5` (W3) + dua entri OE untuk test yang dilewati oleh rancangan; `KARAT_STUB_GATE=M5 oracle_methods` 5/5 (W3) dan di tahap `rust` setiap run `ci.sh` G4 |
| Gerbang flake (M5-D3) | **Lulus untuk M5.** Skenario M5 `--self-check --repeat 3` berpemulihan: 141/141 lulus 3/3 (W4); satu skenario M6 flaky diperbaiki di harness tanpa melonggarkan (W4b, 5/5). Spec `@M5` `--repeat-each=3` Karat dua proses 57/57; sisi oracle: run berpemulihan W3 dan tahap `e2e-oracle` di W6a-c dan gladi (enam run berpemulihan: W3, W6a-c, W7, W7b run berpemulihan) |
| Uji acceptance 3 lulus tiga kali dengan I0 terbukti | **Lulus.** Tiga kali berturut-turut di jendela (W6a/b/c `ci.sh rust e2e-oracle`, I0 9,7/9,5/9,7 dtk, 13/12/13 slot grid semuanya dieksekusi, `percobaan 1`, enqueue = SJL 16), ditambah tahap `rust-db` gladi W7 (I0 9,5 dtk, enqueue 17 = SJL 17) dan W7b (I0 9,5 dtk, enqueue 15 = SJL 15) |
| Acceptance 5 dua kali (`scripts/acceptance5.sh`) | **Lulus dua kali berturut-turut** (209 dan 210 dtk, dua arah, 344 tabel, negatif 3x2), ditambah tahap `backup-rt` gladi (W7 dan W7b `acceptance:5 ok 274 dtk`) |

**Spec `@M5` Karat dua proses** (skrip scratch `m5-g4/karat-pw.sh` -> `scripts/e2e-karat.sh --grep @M5
--repeat-each=3`; DB `karat_m5g40` dipulihkan dari pristine pribadi `karat_m5g40_pristine`; A 127.0.0.1/[::1]:19540, B
19545, `karat worker`; `KARAT_MILESTONE=M5`; `res-lock run playwright`), 21.12-21.23: **57/57 lulus** (19 test x 3, 10,1
menit).

| Acceptance | Hasil `ci-stats.py acceptance` (Karat) |
| --- | --- |
| 1 (`desk-customize`, `desk-custom-field`) | ok 9 test, 0 dilewati, latensi `eventually` p50 110 ms, maks 113 ms |
| 2 (`desk-user-role`, `desk-my-settings`) | ok 9 test, 0 dilewati, p50 19 ms, maks 68 ms |
| 3 (`desk-jobs-scheduler`, sisi Desk) | ok 9 test, 0 dilewati |
| 4 (`desk-timeline`, `desk-timeline-two`) | ok 9 test, 0 dilewati, p50 97 ms, maks 246 ms |

Log A, B, dan worker: 0 baris `Karat M1:`, 0 respons 5xx (A: 5.938 x 200, 525 x 206, 270 x 101, 39 x 403, 24 x 202, 9 x
401). H9 log B dilewati karena `desk-realtime-two` tidak terpilih `--grep @M5` (bukti dua proses `desk-realtime-two` ada
di tahap `e2e-karat` gladi).

**Self-check Karat-vs-Karat** (`m5-g4/kk.sh`: `scripts/difftest.sh --self-check --self-check-target karat --milestone
M5`, 19540, `DIFFTEST_RESTORE=karat`), 21.23-21.45: **675/675 lulus**, 6.849 PASS, 0 FAIL, 0 DEV, 0 gagal bergerbang,
1.157 dtk badan (21,6 menit dinding). H5: 4 baris D-4 di 2 skenario M6 (`write/user/change_password_outgoing`,
`reset_password_outgoing`: insert Email Account D-4 S-DOC-12); 501 Karat 2 (keduanya itu), 5xx khusus Karat 0, tiruan
605; reset 212 kali 109 dtk; tunggu job 621 kali 169 dtk (217 memo O3); penghalang log O5 675 kali 9,7 dtk, 0 gagal;
`END_PAUSE` 4,2 dtk (langkah realtime). Direktori terberat: `desk/realtime` 181 dtk, `write/customize` 127, `write/user`
64, `write/timeline` 59.

**Acceptance 5 mandiri** (`m5-g4/a5.sh`: `A5_STAGE=g4 A5_DB=karat_m5g40 A5_KARAT_PORT=19540 A5_OE_HTTP_PORT=19797
A5_OE_REDIS_PORT=19897 scripts/acceptance5.sh`, satu slot OE), 21.45-21.53: run 1 **LULUS** 209 dtk (238 dtk dinding),
run 2 **LULUS** 210 dtk (241 dtk dinding); keduanya `acceptance:5 ok ... dua arah, 344 tabel, negatif 3x2`, dbdiff penuh
oracle->Karat dan Karat->bench sama, pembersihan OE `g4`, DB `karat_m5g40_a5{k,o,b}` dan user-nya, Redis
`karat_m5g40_a5k|*`, direktori kerja. Percobaan pertama (21.12) keluar 127 sebelum mulai: `cargo` tidak ada di PATH
scope `heavy.sh` skrip scratch (diperbaiki di `m5-g4/env.sh`; bukan isu repo).

## 3. Hasil skenario dan spec di jendela `G4-m5` (langkah 3)

Jendela tunggal `G4-m5` (pid penahan 714043, 21.46-00.21, 2 jam 35 menit dari batas 4 jam); langkah dan angka di tabel
"Progres jendela". Ringkasan:

- **Pemulihan**: setiap langkah yang menulis didahului `restore_oracle` cepat dari `karat_m5g40_pristine` (W1, W3,
  `DIFFTEST_RESTORE=all` W2/W4/W4b/W5, tahap `oracle`/`e2e-oracle` ci) dan ditutup `oracle-final`/langkah akhir;
  `.dirty` ditulis ulang sebelum setiap run `ci.sh` (yang `oracle-final`-nya menghapus penanda bila lulus). Counter 94
  entri, verify-v5, berkas, dan `reset-db --verify-only` hijau di setiap titik periksa.
- **Spec `@M5` oracle** (W3, `CI=1`, `requireRestoredRun` aktif lewat token jendela): 17 lulus, 2 dilewati oleh
  rancangan (`desk-jobs-scheduler` Execute dan Enable Scheduler, plan 5.2). Tahap `e2e-oracle` ci (W6a-c, gladi)
  menjalankan semua spec termasuk `@M5` di oracle berpemulihan: lihat baris acceptance 1/2/4 oracle per run.
- **Audit method** (W3): rekaman 62 method oracle + 2 OE = 64; `oracle_methods` gerbang M5 5/5. Method baru dibanding OE
  S24: `frappe.desk.doctype.route_history.route_history.deferred_insert` (terdaftar). OE S24 (63 method) tetap acuan
  pembanding.
- **Gerbang flake** (W4): 141 skenario M5 x 3 lulus; skenario reset/ddl gelombang 4 dan G3-fix-u/j/h termasuk di
  dalamnya. Skenario M6 G3-fix-u `change_password_outgoing` flaky (job Notification Log) diperbaiki W4b.
- **Oracle vs Karat terarah** (W5): 42 skenario gelombang 4 + `ddl: true`, 0 gagal bergerbang; dua M6 gagal di luar
  gerbang seperti diharapkan.
- **Verifikasi tulis temuan review G3 yang sudah diperbaiki**: G3A-1 (`int_*_4301`), G3A-2 (`validation_errors`),
  K-M5-45 d (`unique_orphan`, `DdlSnapshot`), G3B-1/G3B-2 sisi oracle (`*_password_outgoing` self-check), G3C-1
  (`get_next`), G3C-3 (`mentions_cache`), K-M5-45 a/c (`replicate_role`): semua lulus di W4 dan (kecuali M6) W5; sisi
  Karat G3B-1/G3B-2, G3D-1, G3E-1..3 lewat uji Rust tahap `rust` (bagian 8).
- **Bench S25**: tidak ada gladi sisi oracle bench yang dipindah ke G4 (handoff-s25: tidak butuh menit jendela).

## 4. Perbaikan integrasi G4 (langkah 1 dan jendela)

| Commit | Isi | Bukti |
| --- | --- | --- |
| `274c046` | K-M5-61 a: `crates/karat-cli/tests/admin.rs` `admin_db` menghitung sesi Administrator di DB sumber (>= 2) sebelum `set-admin-password --logout-all-sessions`, menegaskan selisih logout = hitungan itu dan `tabSessions` Administrator 0 sesudahnya (`frappe/sessions.py:clear_sessions` tanpa batas jumlah; patch handoff-s24 Isu terbuka 1). K-M5-61 c: `crates/karat-http/tests/perm_two_appstate.rs` membandingkan nama list `/api/resource/<dt>?limit_page_length=0` sebagai himpunan terurut (SQL tanpa ORDER BY seperti `frappe/model/db_query.py:DatabaseQuery.execute`) | tahap `rust` `KARAT_MILESTONE=M5` W6a-c (`admin_db` dan `perm_two_appstate` ok, tanpa uji DB yang dilewati) dan W7/W7b (bagian 6) |
| `53cd920` | K-M5-61 e: `scripts/ci.sh` `jobs_history` menambah `log_barrier=<n>x/<dtk>s/<gagal>gagal` ke baris `difftest:rincian` (uji `scripts/ci-parallel-test.sh` kasus 8h, 183 lulus 0 gagal); `scripts/roundtrip.sh` `rt_check.py` melewati baris anak berinduk bukan DocType (`DefaultValue` `__default`) dan mencatatnya `skipped`, sama dengan `a5_check.py`; `docs/m5/ci.md` 7.11 (kunci `log_barrier`, uji `scheduled_job_type::*_db` butuh DB segar, K-M5-65 d); `docs/difftest.md` (helper E2E OE dan `E2E_OE_SOCKETIO_PORT`, K-M5-65 e) | `bash -n`; ci-parallel-test; gladi (bagian 6) |
| `3354f02` | Langkah 4 (M5-D22 a), satu commit: Notice, 10 baris registri (K-M5-61 b), DEV-57 (K-M5-65 a), `docs/deps.md` (K-M5-61 d), Upstream map gelombang 4, komentar dua skenario `write/` | `KARAT_STUB_GATE=M5 stub_registry` 15/0; `check-m5-docs.sh` kerangka LULUS |
| `4be282e` | `e2e/tests/data/oracle-methods-m5.json` dari rekaman oracle berpemulihan W3 + dua entri OE S24 untuk test tulis `desk-jobs-scheduler` yang dilewati di oracle hidup (bagian 3) | `oracle_methods` gerbang M5 5/5 |
| `571625e` | S-DOC-10 (`3354f02` lanjutan): contoh DocType ber-`track_views` di baris registri diganti Event (`desk/doctype/event/event.json`) atau DocType yang dinyalakan lewat Customize Form (sebelumnya salah ToDo) | dicek di `reference/frappe` |
| `087003f` | Harness `scenarios/write/user/change_password_outgoing.yaml` (M6, G3-fix-u): langkah 3 dan 9 mendapat db_check `tabNotification Log` (`for_user = 'user_lockout@example.com'`; `type`, `for_user`, `subject`, `from_user`, `read`) ber-`settle` 5000, karena Notification Log dibuat job sesudah commit (pola `write/harness/settle_job`); isi pembanding tidak dilonggarkan | W4 menangkapnya (1 gagal dari 429); W4b `--repeat 5` 5/5, 60 PASS |
| `99f4537` | K-M5-61 f: `karat-cli:admin` ke `CI_HEAVY_DB_TESTS` `scripts/ci.sh` (lihat di bawah), `docs/difftest.md`, `docs/m5/ci.md` 7.11 | `heavy_test_plan` dengan `cargo metadata` nyata (empat uji berat, tanpa target bentrok); ci-parallel-test 183/0; gladi W7b |

**K-M5-61 f (`karat-cli:admin` ke `CI_HEAVY_DB_TESTS`)**: **dipindah** (`99f4537`). Angka gladi W7 `20261219T155714Z`
(pasangan pertama lulus utuh): `rust` 370 dtk (tanpa kompilasi; uji berat sudah ditunda) ‖ latar `e2e-oracle` 322 dtk,
jadi `rust` jalur kritis 48 dtk; `admin` 47,3 dtk (`test result ... finished in 47.30s`, dua uji: `admin_db` backup lalu
restore ke `<db>_a5ad`); uji terberat lain di `rust` `perm_two_appstate` 70,0 dtk. `rust-db` latar 210 dtk berpasangan
dengan `difftest` (±2.700 dtk), jadi tambahan ±47 dtk di sana tidak menambah dinding. Perkiraan: pasangan pertama turun
ke ±323 dtk (setara `e2e-oracle`), hemat ±45 dtk per run `full`; risiko kecil perebutan MariaDB dengan `difftest` (pola
sama dengan `backup_restore` yang sudah di `rust-db`). `perm_two_appstate` tidak dipindah: sesudah `admin` keluar,
`rust` tidak lagi jalur kritis. `ci.sh rust` (tanpa `rust-db`, mis. commit stempel) tetap menjalankan `admin` di tahap
`rust`. Hasil terukur: gladi W7b (bagian 6).

## 5. Notice, registri, Upstream map, dan interfaces (langkah 4-5)

- `3354f02` (satu commit, M5-D22 a):
  - `THIRD_PARTY_NOTICES.md`: python-dateutil 2.9.0.post0 (`dateutil/parser/_parser.py` di `karat_core::dateutil`),
    sqlparse 0.6.0 (`sqlparse.format(sql, strip_comments=True, keyword_case="lower")` dari
    `frappe/utils/data.py:_sanitize_column`, `keywords.py:SQL_REGEX` ditulis tangan), Pygments 2.21.0 (atribusi asal
    lexer sqlparse), tambahan CPython gelombang 4 (`re/_parser.py` di `pyre.rs`, `datetime.fromisoformat` di
    `dateutil/iso.rs`, batas `int()` 4.300 digit `PY_INT_MAX_STR_DIGITS`). Teks lisensi dibaca dari image oracle
    `karat-oracle:v16.63.1` lewat container sekali pakai (`docker run --rm --network none`); alamat email dibuang
    (K-M5-2).
  - `docs/stubs.md` 10 baris (K-M5-61 b): S-DESK-05 dan S-PERM-01 ("tabel controller inti"), S-DESK-09 ditulis jujur
    (tautan inline dan gambar belum di-port, lajur G4-fix, K-M5-63 a), S-DOC-08 (jangkar `SPEC.md:412`, `:359`, `:34`,
    `:45`, "Saat app"), S-DOC-10 (`view_log.deferred_insert()` di mode baca-saja: usulan G4-fix, bagian 10), S-DOC-12
    (14 DocType tabel controller M5 berstatus Ported 13 atau Plain Tag, dicek G4; tidak ada Unported), S-DOC-21,
    S-HTTP-02 (K-M5-8: Manage Dock, Edit Sidebar, `query_report.get_script` FR-DESK-12 M6), S-HTTP-21 (method kelas
    whitelisted tabel M5 semuanya nyata), S-HTTP-24 (bagian (d) di-port S23 lewat `karat_core::pyre`, dihapus). Gerbang
    `KARAT_STUB_GATE=M5` 15 lulus; sebelum teks baru 9 baris gagal aturan 6 dan 4 baris aturan 7b.
  - `docs/deviations.md` DEV-57 (`karat set-config -p` selalu `ValueError: malformed node or string`; upstream
    `ast.literal_eval` membedakan `SyntaxError`; exit 1 dan tanpa tulisan config sama).
  - `docs/deps.md`: baris fancy-regex (dipakai `karat_desk::www::redirect` lewat `karat_core::pyre`, K-M5-54) dan bagian
    data/pustaka Python yang perilakunya ditiru (pytz `common_timezones` 433 nama, zxcvbn, python-dateutil, sqlparse,
    RQ/croniter/markdown2).
  - `docs/upstream-map.md`: baris S22 (CLI II admin dan `/backups`), S23 (dateutil, sqlparse, regex redirect), dan
    perbaikan review G3 (G3-fix-u, G3-fix-j; disusun dari pesan commit karena kedua lajur tanpa bagian "Upstream map");
    S24, S25, G3-fix-h tanpa port (rujukan bench S25 di `docs/bench.md`).
- `55ed06b`: `docs/m5/interfaces.md` bagian 14 (aditif gelombang 4). Perubahan tanda tangan lintas tahap:
  `karat_doc::ops::run_method_on` dengan kwargs (`frappe/handler.py:run_doc_method`), `karat_core::cast::cast` ->
  `FrappeResult`, `karat_cli::mariadb::DefaultsFile::create`/`run_sql` tanpa argumen direktori, `match_rules` ->
  `Resolved`. 112 nama yang disebut dicek ada di HEAD (skrip scratch `m5-g4/chk_names.py`; sisa yang tidak ketemu grep
  sederhana dicek manual: varian makro `ExcType`, medan `Resolved::broken`, `sha2::Sha224` eksternal).
- `owners.tsv` tidak diregenerasi (wewenang orchestrator). Bagian M5 `CHANGELOG.md` dan angka registri/DEV di
  `CLAUDE.md` milik S26a (K-M5-61); `check-m5-docs.sh` kerangka mencatatnya sebagai 7 peringatan (E-22, putusan bench
  M5, `CLAUDE.md` 66 baris dan DEV-1..57, CHANGELOG M5).

## 6. Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full`, waktu CI, dan proyeksi tiga run penutupan

**Status: GAGAL (syarat lanjut G4 tidak terpenuhi); waktu di dalam anggaran.** Baris `target/ci/history.tsv`:

```text
20261219T155714Z	e4e83ae	total	GAGAL	1882s
20261219T163102Z	99f4537	total	GAGAL	2693s
```

W7 (`e4e83ae`) gagal oleh agen gerbang sendiri: commit progres `0fba74c` (hanya handoff) di tengah run mengganti HEAD,
lalu `scripts/difftest.sh` menolak binary `ciopt` sebagai basi tepat sebelum oracle vs Karat (`ciopt_stale_reason`
membandingkan `rev=` stamp dengan `git rev-parse HEAD`; `difftest:oracle-vs-karat GAGAL 1s`). Penjaga O2b bekerja sesuai
rancangan. W7b (`99f4537`, sesudah K-M5-61 f) adalah gladi otoritatif; tidak ada commit selama run.

| Tahap / bagian | W7 `20261219T155714Z` | W7b `20261219T163102Z` | G3 (gerbang M4) `20261218T182316Z` |
| --- | --- | --- | --- |
| `oracle` | ok 8 | ok 7 | ok 8 |
| `rust` ‖ `e2e-oracle` | ok 370 (uji berat ditunda; `admin` 47,3 dtk, `perm_two_appstate` 70,0 dtk) ‖ latar 322 | ok 317 (`karat-cli:admin` ikut ditunda) ‖ latar 314 | 367 (dengan kompilasi 126) ‖ latar 241 |
| acceptance oracle 1/2/4 | ok, p50 13/32/158 ms, maks 13/82/668 ms | ok, p50 16/30/129 ms, maks 16/74/665 ms | ok |
| `audit` | ok 3 | ok 2 | ok 3 |
| `difftest` ‖ `e2e-karat` ‖ `backup-rt` ‖ `rust-db` | GAGAL 1.500 (dipotong) ‖ latar 385 ‖ latar 307 ‖ latar 210 | **GAGAL 2.365** ‖ latar 331 ‖ latar 308 ‖ latar 285 (`admin` 68,2 dtk di sini) | 2.721 ‖ 249 ‖ - ‖ 145 |
| `difftest:self-check` | ok 1.472 (675/675; build `ciopt` dingin 653 dtk di latar) | ok 1.401 (675/675, 6.849 PASS; `ciopt` hangat 1 dtk) | 1.538 (659/659) |
| `difftest:oracle-vs-karat` | GAGAL 1 (binary basi) | **GAGAL 940** (669 lulus, 4 gagal bergerbang, 2 M6 di luar gerbang; 6.925 PASS, 13 FAIL, 78 DEV) | ok 1.156 |
| rincian oracle vs Karat (W7) | - | reset 212 kali 66,9 dtk; `END_PAUSE` 4,2 dtk; penghalang log O5 675 kali 5,4 dtk, 0 gagal; dbdiff penuh 54,7 dtk; property 15,6 dtk; tunggu job 489 kali 218,9 dtk (memo 312); 7.746 langkah serentak (O4) | `END_PAUSE` ±131,8 dtk (sebelum O5) |
| rincian self-check | reset 212 kali 199,1 dtk; tunggu job 625 kali 336,9 dtk | reset 212 kali 173,2 dtk; tunggu job 625 kali 332,3 dtk (memo 217) | - |
| P1-P4 oracle dan Karat | - | ok semua | ok |
| roundtrip, `d4-log`, 5xx | roundtrip ok 23 | roundtrip ok 20; `d4-log` tegas 2 baris (dua M6); 5xx 501=2 khusus Karat 0 tiruan 605 | 501=7, tiruan 584 |
| `oracle-final` | ok 3 (`.dirty` dihapus) | ok 4 | ok 4 |
| acceptance 3 / 5 (latar) | ok I0 9,5 dtk, 12 slot, enqueue 17 = SJL 17 / ok 274 dtk | ok I0 9,5 dtk, 13 slot, enqueue 15 = SJL 15 / ok 274 dtk | 3 ok / - |
| acceptance Karat 1-4, H9 | ok, p50 127/23/-/128 ms; `e2e-karat:h9 tegas 0 isu` | ok, p50 104/20/-/105 ms; H9 tegas 0 isu | ok |

**Temuan gladi W7b (oracle vs Karat, gerbang M5)** - di gerbang M4 (G3) semua skenario M5 masih di atas gerbang, jadi
tulisannya tidak ikut dbdiff penuh (`crates/karat-difftest/src/suite.rs`, K17/L7-04); gladi ini run `full` pertama
dengan gerbang M5:

- **G4-A (deterministik, wajib sebelum S26b): tiga segmen dbdiff penuh GAGAL** dari skenario M5 yang memang
  meninggalkan selisih DB berlabel DEV, dicek ulang W8 (3/3 lagi):
  - `write/auth/login_fail_cold_cache` (`db_diff: { mode: off, deviation: DEV-54 }`): `tabActivity Log` baris login
    gagal `owner`/`modified_by` oracle `Administrator`, Karat `Guest`; terbawa ke segmen sebelum
    `write/auth/login_lockout`.
  - `write/custom_field/rename_fieldname` (langkah 10-11 DEV-49 fail-safe): skema `tabKT Customize`.`custom_e2e_ikut`
    oracle `int(11) NULL default NULL`, Karat `int(11) NOT NULL default 0` (dbdiff skema skenario lulus, dbdiff skema
    penuh lebih ketat); segmen sebelum `write/customize/add_field_desk`.
  - `write/file/remove_attach_non_str` (langkah 4-5 DEV-46: oracle menghapus File berawalan huruf, Karat tidak):
    `tabFile` 7 vs 24 baris, `tabDeleted Document` 1 vs 0, dua tabel lain; segmen sebelum `write/file/settings_reset`.
  Aturan tabel `scenarios/write/dbdiff.yaml` (pola S18b DEV-35) tidak cukup sempit untuk selisih berbaris ini tanpa
  melonggarkan, jadi G4 tidak memperbaikinya (bagian 10 usulan G4-fix butir 7).
- **G4-B (bergantung jam): `boot.telemetry_site_age`** di `desk/boot_fixture_v4_misc`, `desk/boot_user_limited`,
  `desk/boot_user_perm` (M4) oracle 13, Karat 14. Oracle vs Karat mulai ±00.00 WIB (time zone System Settings
  `Asia/Jakarta`; Administrator dibuat 2026-12-07). `frappe/utils/telemetry/__init__.py:site_age` dibungkus
  `@site_cache(ttl=60 * 60 * 12)` (`frappe/utils/caching.py:site_cache`: cache per proses gunicorn, kedaluwarsa
  monotonic 12 jam sejak hitungan terakhir, dibersihkan `_SITE_CACHE.clear()` hanya oleh `frappe.clear_cache()` penuh
  atau `doctype="DocType"`, `cache_manager.py:327`, termasuk lewat pesan invalidasi persisten
  `redis_wrapper.py:_handle_persistent_cache_invalidation`). Worker oracle menghitungnya sebelum tengah malam lalu
  menyajikan nilai kemarin; Karat menghitung segar. Di W8 (00.20) nilainya sudah segar dan skenario lulus. Laten sejak
  M4 (run G3 `20261218T165509Z` juga melewati tengah malam dan lulus karena waktu segar cache berbeda).
- **G4-C (tidak berulang): `write/user/self_settings` langkah 8** `get_session_default_values` sesudah
  `set_session_default_values` (`kt_simple` = `kt-simple-seed-1`): oracle mengembalikan default global
  `kt-simple-seed-2`, Karat `kt-simple-seed-1` (isi DB benar di kedua sisi: db_check langkah 7 dan dbdiff akhir lulus).
  Lulus di W4 (self-check 3x), W7/W7b self-check, Karat-vs-Karat, dan W8. Dugaan: race cache `defaults` upstream
  (`frappe/defaults.py:set_default` -> `_clear_cache` menghapus hash `defaults` user sebelum commit, pembaca serentak
  mengisinya lagi dengan isi lama); tidak dibuktikan.
- Catatan subset W8: `write/auth/login_lockout` langkah 20 gagal `ip_address` (`10.0.2.1`/`127.0.0.1`) hanya bila
  dijalankan dalam subset 8 skenario; lulus di W7b penuh. Tidak diteliti lebih jauh.

**Waktu dan proyeksi.** `python3 -I scripts/report/ci-stats.py --milestone M5 --full-only --since 20261219T163102Z`:
"2693 dtk (44.9 menit): di dalam anggaran, sisa 607 dtk (di atas ambang 42 menit M5-D4)". Dibanding G3 (gerbang M4,
3.100 dtk): self-check -137 dtk (O5 tidak berlaku di self-check; derau host), oracle vs Karat -216 dtk (O5:
`END_PAUSE` 131,8 -> 4,2 dtk, penghalang log 5,4 dtk), pasangan pertama -53 dtk dari K-M5-61 f (370 -> 317), skenario
+16 (659 -> 675). Kegagalan W7b tidak memendekkan run (oracle vs Karat berjalan utuh 940 dtk), jadi angkanya berlaku
untuk run lulus. **Proyeksi tiga run penutupan S26b**: dasar 2.693 dtk; + 0-70 dtk bila `ciopt` dibangun dingin di
latar self-check (W7 1.472 vs W7b 1.401 dtk); + 10-40 dtk G4-fix (skenario K-M5-45 b, kasus markdown2 tautan/gambar,
titik dbdiff/reset tambahan G4-A); derau host ±70 dtk: **±2.700-2.850 dtk (45-47,5 menit)**, di dalam anggaran 55 menit
(sisa ±450-600 dtk), di atas ambang informasi 42 menit M5-D4. Direktori terberat (self/ovk dtk): `desk/realtime`
200,0/98,7, `write/customize` 107,7/58,1, `write/timeline` 90,6/54,7, `write/user` 93,4/45,8, `write/delete` 72,3/75,7,
`write/file` 66,2/56,3, `write/naming` 62,5/33,5.

**K-M5-61 f terbukti**: `rust:uji-berat ditunda ke rust-db: karat-cli:admin karat-cli:backup_restore
karat-cli:scheduler_two_procs karat-db:schema_db`; `admin_db` lulus di `rust-db` (68,2 dtk karena berbagi MariaDB dengan
difftest), pasangan pertama 317 ‖ 314 dtk (seimbang).

## 7. Pemantauan ambang 3x (plan bagian 8) dan proyeksi milestone

`python3 -I scripts/report/loc.py stages e26a542..948e296` (gelombang 4: semua commit sesudah commit handoff G3
`e26a542` sampai rute ORCH `948e296`; produksi = sebelum `#[cfg(test)]` pertama, berkas `tests/`/`data/` tidak
dihitung), ditambah `git log --numstat` per tahap untuk uji integrasi, skrip, spec, dan skenario (skrip scratch
`m5-g4/numstat.py`). Rasio = baris produksi bertambah terhadap batas atas tabel bagian 8.

| Tahap | Commit | Produksi Rust nyata (+/-) | Skrip (+/-) | Batas atas plan | Rasio | Uji (src + `tests/`) | Catatan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| S22 | 12 | 2.169 (-20) | 865 (-5) | 2.000 + 350 shell | 1,08x Rust; 1,29x dengan shell | 449 + 554 | skenario 295, `acceptance5.sh` |
| S23 | 7 | 4.938 (-1.026) | 974 (generator korpus, tidak dihitung) | 2.800 | **1,76x** kotor, 1,40x bersih | 2.873 + 34.328 (korpus JSONL) | hitungan S23 sendiri (baris berkas termasuk dokumen) ±6.700 kotor = 2,4x (K-M5-62); keduanya < 3x |
| S24 | 15 | 0 | 1.152 (-7) | 700 | **1,65x** (skrip) | spec 1.824 (-58) + 583 | spec di batas 1.100-1.600 TS (1,14x) |
| S25 | 7 | 0 | 330 (-67) | 600 | 0,55x | - | `bench.sh`, skenario 38 |
| **Gelombang 4 (S22-S25)** | 41 | **7.107** Rust + 2.347 skrip produksi = **9.454** | | 6.450 | **1,47x** | | |
| G3-fix-u / G3-fix-j / G3-fix-h (di luar tabel bagian 8) | 14 / 10 / 8 | 1.243 (-300) / 752 (-315) / 81 + harness 265 (-25) | 130 / 0 / 100 | - | - | 548 + 1.426 / 484 + 863 / 614 + harness 627 + 105 | sisa review G3 (K-M5-47) |
| ORCH (gelombang 4) | 17 | 0 | 434 (-361) | - | - | - | `heavy.sh`, owners, keputusan |

Tidak ada tahap > 3x; > 2x hanya S23 menurut hitungan S23 sendiri (sudah dilaporkan ke user, K-M5-62), menurut `loc.py`
S23 1,76x kotor (1,40x bersih). Di atas 1,5x: S23 dan S24 (skrip 1,65x; S24 tidak menulis Rust). **U3**: S23 sudah
selesai dan ter-commit; batas internal 1,5x terlampaui (1,76x `loc.py`, 2,4x hitungan S23), di bawah 3x; status U3 tetap
"dilaporkan ke user sebagai informasi" (K-M5-62), tanpa keputusan baru. **Kumulatif M5**: gelombang 1-3 ±50,8 ribu
terhadap 37.900 (handoff-wave3 bagian 7), gelombang 4 ±9,5 ribu terhadap 6.450: **±60,3 ribu terhadap 44.350 = 1,36x**
(kalibrasi M4 1,37x). Perbaikan gerbang/review (G1-fix* sampai G3-fix-*, ORCH) ±4,6 ribu di luar hitungan itu (±1,6 ribu
sampai G3 + ±3,0 ribu gelombang 4: G3-fix-u 1.373, G3-fix-j 752, G3-fix-h 446, ORCH 434 skrip).

**Proyeksi milestone.** (a) Rasio kumulatif terhadap batas atas plan: kode M5 ±44,4 ribu x 1,36 = ±60,4 ribu / 5,8 ribu
per H = ±10,4 H, ditambah ±0,5-0,8 H jendela/CI = **±10,9-11,2 H**. (b) Dari realisasi: ±60,3 ribu + ±4,6 ribu perbaikan
+ sisa S26 dan G4-fix (±0,1 ribu + perkiraan G4-fix ±1,0-1,5 ribu: port tautan/gambar markdown2, dua D-4 sebelum
commit, `cint` panjang, skenario K-M5-45 b) = ±66,0-66,5 ribu / 5,8 = ±11,4-11,5 H + ±0,5-0,8 H = **±11,9-12,3 H**.
Keduanya di atas 9 H (G3: ±10,4-11,3 H); kenaikan terutama S23 dan lajur perbaikan review G3.

## 8. Butir unchecked review G3 (review-g3.md 4.4, langkah 6)

Semua delapan butir yang dibawa ke G4 (review-g3.md 4.4) diperiksa satu per satu terhadap kode HEAD, uji, dan run G4.
Uji DB di bawah berjalan sungguhan di tahap `rust` `ci.sh` (DB `karat_citest`, `KARAT_TEST_SITES` diisi; log
`target/ci/20261219T153247Z/rust.log` tanpa baris "dilewati" untuk uji DB), bukan hanya di `make check` (yang melewati
uji DB tanpa `KARAT_TEST_SITES`).

| Butir | Status | Bukti |
| --- | --- | --- |
| A6 (G3A-1) | **checked** | `ee036e2`: `karat_core::pystr` `PY_INT_MAX_STR_DIGITS` 4.300 (nol di depan ikut dihitung) di `cint`/`cint_big`; `DbColumn.get_definition` default Int/Check 4.301 digit -> `DEFAULT 0`, 4.300 digit tetap literal 1067 (uji golden G2B-1); `get_valid_dict` insert/as_dict Int 4.301 digit -> 0. Uji `karat-doc --test g3fixj_int_digits` (`insert_int_lebih_dari_4300_digit`, `as_dict_...`, `insert_int_4300_digit_tetap_d4`) lulus di tahap `rust`; skenario `write/customize/int_default_4301` (ddl), `write/validate/int_digits_4301`, `read/limit_digits_4301` self-check oracle hidup 3/3 (W4) dan oracle vs Karat lulus (W5). Sisa jalur `cint` i64 teks 310-4.300 digit: usulan G4-fix (K-M5-63 c) |
| A13 (G3A-2) | **checked** | `write/customize/validation_errors` (langkah 12 baru G3-fix-h: baris ganda dibuang lalu disimpan ulang; isi tidak dilonggarkan) self-check oracle hidup berpemulihan 3/3 (W4) dan oracle vs Karat lulus (W5); OE yang dinyalakan ulang beberapa kali dibuktikan G3-fix-h (handoff-g3fixh butir 1) |
| B8 (G3B-1) | **checked** | `9c608b7`: syarat D-4 S-AUTH-13 (template atau Email Account keluar) diperiksa di awal `reset_password` sesudah rate limit, sebelum `get_user_doc`. Uji `karat-desk --test g3fixu_account_db` `g3fixu_reset_password_tanpa_enumerasi`: user aktif, tidak ada, nonaktif, dan Administrator mendapat `NotImplementedError` dengan pesan sama, `reset_password_key` tidak disentuh; kontrol tanpa akun keluar 200 generik; lulus di tahap `rust`. Sisi oracle: `write/user/reset_password_outgoing` (M6) self-check oracle hidup 3/3 (W4) |
| B13 (G3B-2) | **checked** | Uji `karat-doc` `user::db_tests::g3fixu_security_alert_d4_sebelum_commit_tengah_db` (simpan User oleh Administrator ber-`new_password` + `logout_all_sessions`, simpan gabungan `enabled=0` + `new_password`, simpan diri sendiri): D-4 Security Alert sebelum commit tengah apa pun, `__Auth` dan `tabSessions` tidak berubah, penanda commit 0; kontrol tanpa akun keluar lulus. `change_password` dan `frappe.client.set_value` diri sendiri berakhir di jalur simpan User yang sama; `g3fixu_update_password_user_type_d4_sebelum_commit` lulus. Sisi oracle: `write/user/change_password_outgoing` (M6) ketiga jalur 200 (W4 3/3 sesudah perbaikan harness W4b, 5/5) |
| D1 (G3D-1) | **checked** | `f9a9bc9`: pagar slot hanya untuk pandangan `last_execution` basi (`<db>\|karat:sched:ended`, `SiteSnapshot::ended_seq`); uji `karat-jobs` `scheduler::tests::redis_nyata::slot_gagal_sebelum_start_dienqueue_ulang_tick_berikutnya`, `last_execution_mundur_sesudah_restore`, `slot_atomik_dedup_dan_pagar` (FixedClock, Redis nyata) lulus di tahap `rust`; `backup_restore` restore/partial-restore membuang `<db>\|karat:sched:slot:*` saja (lulus); acceptance 3 tetap tepat sekali per slot (bagian 2) |
| E1 (G3E-2) | **checked** | `f211c97`: `restore::extract_files` meniru `shutil.copy2` `SameFileError` sebelum menyentuh berkas; unit `restore::tests::extract_files_berkas_sama` (juga jalur ber-`..`) lulus, tar masukan tidak terpotong |
| E3 (G3E-1, G3E-3) | **checked** | `mariadb::defaults_content` meng-escape `"` (parser berkas opsi MariaDB); unit `mariadb::tests::password_kutip_dan_pagar_utuh` membandingkan dengan `my_print_defaults` nyata (ada di host, jadi tidak dilewati) untuk `"#`, `'#`, backslash; `g3fixj_signals` `backup_dan_partial_restore_sinyal` dan `restore_terenkripsi_sinyal` (berkas opsi di direktori 0700 terhapus saat SIGINT/TERM/HUP) lulus |
| E6 (G3E-3) | **checked** | `g3fixj_signals::restore_terenkripsi_sinyal` (gpg ada di host): SIGINT keluar 1 dengan `Aborted!`, TERM 143, HUP 129; child mariadb mati, plaintext dihapus, berkas `.gpg` asli dikembalikan, TMPDIR bersih; lulus di `make check` dan tahap `rust` |

Tidak ada butir unchecked yang tersisa. Butir checked-bertemuan C2, C8, C15 diperiksa lewat rute temuannya: G3C-1
(`get_next` `sort_field` ber-mask, `read/timeline/get_next` lulus W5), G3C-2 (subset markdown2 teks polos `6bf6d31`:
korpus emas 447 kasus 0 beda di `make check`; sisa tautan/gambar ke G4-fix, K-M5-63 a), G3C-3 (`mentions_cache`,
`write/timeline/mentions_cache` self-check 3/3 dan vs Karat lulus).

## 9. Daftar 5xx tiruan M5 (E-18) dan audit method

**E-18** dari oracle vs Karat gladi W7b (`target/ci/20261219T163102Z/difftest.log`, skrip scratch `m5-g4/e18.py`): 501
Karat 2 (`write/user/change_password_outgoing#1`, `write/user/reset_password_outgoing#1`: insert Email Account keluar
D-4 S-DOC-12, M6 di luar gerbang), **5xx khusus Karat 0**, **5xx tiruan oracle 605 langkah di 175 skenario** (G3 gerbang
M4: 584). Suite `desk/` tetap 33 langkah di 7 skenario, semuanya warisan M1-M3 (`route_history` 11,
`savedocs_shadow_keys` 7, `savedocs_errors` 4, `savedocs_link_types` 4, `savedocs_numbers` 4, `savedocs_db_errors` 2,
`savedocs_datetime_types` 1); tidak ada tiruan baru di `desk/` (E-18). Skenario berlabel `milestone: M5` dengan langkah
5xx tiruan: **60 langkah di 30 skenario** (sama dengan Karat-vs-Karat dan W4):

| Skenario M5 | Langkah | Nomor |
| --- | --- | --- |
| `read/backups/route_admin_indexerror` | 5 | #1, #2, #3, #4, #5 |
| `read/customize/fetch_errors` | 1 | #12 |
| `read/customize/helpers` | 4 | #5, #14, #15, #17 |
| `read/filter_shape/between_non_ascii` | 2 | #3, #4 |
| `read/limit_digits_4301` | 3 | #4, #5, #6 |
| `read/misc/get_open_count` | 3 | #11, #12, #14 |
| `read/perm_manager/misc` | 1 | #11 |
| `read/timeline/communications` | 1 | #8 |
| `read/timeline/get_next` | 2 | #16, #17 |
| `read/timeline/mentions_search` | 1 | #11 |
| `read/timeline/tags` | 1 | #4 |
| `read/user/user_methods` | 1 | #12 |
| `write/auth/login_lockout` | 1 | #17 |
| `write/auth/send_login_link_rate` | 5 | #2, #3, #4, #5, #6 |
| `write/auth/update_password_old` | 2 | #3, #4 |
| `write/customize/doctype_properties` | 1 | #5 |
| `write/customize/fieldtype_change` | 1 | #4 |
| `write/customize/int_default_4301` | 1 | #3 |
| `write/customize/precision_quirk` | 1 | #6 |
| `write/jobs/error_log_insert_limited` | 1 | #4 |
| `write/jobs/execute_event` | 3 | #7, #9, #10 |
| `write/jobs/scheduled_job_type_stop` | 1 | #8 |
| `write/jobs/skip_next_execution` | 2 | #10, #11 |
| `write/role/replicate_role` | 10 | #3, #5, #8, #10, #11, #12, #13, #16, #21, #25 |
| `write/timeline/assign_bulk` | 1 | #5 |
| `write/timeline/comment` | 1 | #16 |
| `write/timeline/comment_mention` | 1 | #7 |
| `write/timeline/like` | 1 | #13 |
| `write/timeline/notification_read` | 1 | #7 |
| `write/timeline/share` | 1 | #8 |

**Audit method** (W3, bagian 3): `e2e/tests/data/oracle-methods-m5.json` (`4be282e`) = rekaman oracle berpemulihan semua
spec `@M5` (62 method) + dua entri OE S24 (`frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event`,
`frappe.utils.scheduler.activate_scheduler`) untuk test tulis `desk-jobs-scheduler` yang dilewati di oracle hidup (plan
5.2) = 64 method; baru dibanding OE S24: `frappe.desk.doctype.route_history.route_history.deferred_insert`.
`KARAT_STUB_GATE=M5 cargo test -p karat-cli --test oracle_methods` 5/5 (`method_oracle_terdaftar_di_registri_karat`,
`rekaman_m5_memuat_method_desk_admin`, `registri_sama_dengan_karat_serve`, `override_diselesaikan_sebelum_registri`,
`audit_registri_palsu`) di W3 dan di tahap `rust` W6a-c, W7, W7b.

## 10. Isu terbuka dan usulan G4-fix

Usulan lajur **G4-fix** gelombang 5 (K-M5-63, ditambah temuan G4; G4 tidak mengerjakannya):

1. **S-DESK-09 tautan inline dan gambar markdown2** (K-M5-63 a, FR-DESK-7): komentar teks polos dengan `[teks](url)`
   atau `![alt](src)` masih D-4 untuk seluruh form (`get_docinfo`). Port `_do_links`/`_do_images` markdown2 2.5.5
   (korpus emas `oracle/scripts/gen_markdown2_corpus.py` diperluas). Baris S-DESK-09 sudah ditulis jujur (`3354f02`).
2. **D-4 S-AUTH-14 sesudah commit `start_session`** (K-M5-63 b, handoff-g3fixu Permintaan 1): `update_password`
   memanggil `get_default_path`/`get_home_page` sesudah `login_as`; usulan fungsi syarat murni di `karat-auth`
   (mis. `apps::hooks_d4_precheck`) dipanggil `account.rs:update_password` sebelum `_update_password`.
3. **`getdoc` Error Log meng-commit `seen=1` sebelum D-4 S-DESK-09** (K-M5-63 b, Permintaan 2): syarat D-4 markdown
   Comment diperiksa sebelum `onload`.
4. **`cint` i64 teks 310-4.300 digit** (K-M5-63 c): jalur `cint` i64 memberi 0 diam, upstream int besar; jawab D-4 di
   bawah S-DOC-20 (jalur `cint_big` sudah benar, `ee036e2`).
5. **Skenario `write/naming/*` K-M5-45 b** (K-M5-63 d): Document Naming Rule bersyarat untuk Property Setter lalu
   Property Setter yang cocok dan yang tidak; tidak sempat ditulis di jendela G4. Sisi Karat dibuktikan
   `karat-doc --test g3fixu_autoname_db`.
6. **Baru (G4)**: `view_log.deferred_insert()` di maintenance mode (S-DOC-10). Mode baca-saja nyata sejak S21/S22
   (S-HTTP-05), jadi `getdoc` DocType ber-`track_views` (Event, atau DocType yang dinyalakan lewat Customize Form) saat
   maintenance menjawab D-4 (`crates/karat-desk/src/form/load.rs:add_viewed`). Port `Document.deferred_insert` sudah
   ada (`karat_doc::error_log::deferred_insert`, antrean `karat_desk::deferred_insert`), jadi cabang itu bisa
   memakainya (`model/document.py:Document.add_viewed` 2106-2132). Fail-closed tanpa tulisan sampai di-port.

7. **Baru (gladi G4-A, wajib sebelum S26b)**: dbdiff penuh segmen (L7-04) di gerbang M5 menggagalkan tiga skenario
   M5 yang selisih DB-nya sudah berlabel DEV (`login_fail_cold_cache` DEV-54, `rename_fieldname` DEV-49,
   `remove_attach_non_str` DEV-46; bagian 6). Pilihan untuk ORCH/review: (a) `crates/karat-difftest/src/suite.rs`
   memperlakukan skenario yang selisih DB-nya dinyatakan DEV (`db_diff: { mode: off, deviation }` atau langkah
   ber-`deviation` dengan selisih db) seperti skenario di atas gerbang untuk dbdiff penuh: titik dbdiff penuh tepat
   sebelumnya dan pemulihan kedua DB tepat sesudahnya, tanpa mengubah asersi skenario itu sendiri (±60-100 baris Rust +
   uji suite, harness milik pemilik `suite.rs`); (b) aturan sempit `scenarios/write/dbdiff.yaml` ber-`deviation` per
   kasus (pola S18b DEV-35), hanya bila bisa dibatasi pada baris yang terdampak tanpa melonggarkan tabel; (c) skenario
   ber-DEV dipecah supaya langkah DEV berada di skenario `isolation: reset` terakhir sebelum reset berikutnya, ditambah
   (a) untuk bagian yang tetap berbeda. Rekomendasi G4: (a), karena (b) tidak bisa sempit untuk `tabFile`/skema dan
   (c) tetap menyisakan selisih. Bukti ulang: subset W8 (`m5-g4/w8.sh`) lalu gladi M5.
8. **Baru (gladi G4-B)**: `boot.telemetry_site_age` sesudah tengah malam Asia/Jakarta (oracle `site_age`
   `@site_cache(ttl=12 jam)` per proses, bagian 6). Pilihan: (a) harness: sebelum oracle vs Karat (dan setiap
   `restore_oracle` penuh) memicu `frappe.clear_cache()` penuh di oracle supaya `_SITE_CACHE` semua worker kosong lewat
   pesan invalidasi persisten (sekali `bench execute`, ±3-5 dtk; hanya di jendela, tanpa tulisan DB); (b) Karat meniru
   `site_cache` 12 jam per proses (tidak menyamakan isi cache worker oracle, jadi tidak cukup sendirian); (c) aturan
   operasional saja: run oracle vs Karat tidak dimulai antara 00.00 WIB dan penyegaran cache oracle. Rekomendasi G4:
   (a), dan sampai itu ada (c) untuk S26b.

Isu terbuka lain:

9. **Celah harness langkah persiapan SQL per sisi** (K-M5-64): bukti difftest sisi Karat G3B-1/G3B-2 butuh Email
   Account keluar yang tidak bisa dibuat lewat HTTP di Karat sampai M6; dicatat S26a di `docs/m5/gaps.md` (M6).
10. **Rekaman method `@M5` campuran** (bagian 3 W3): dua entri (`execute_event`, `activate_scheduler`) berasal dari OE
    S24 karena test tulis `desk-jobs-scheduler` dilewati di oracle hidup juga di jendela (plan 5.2). Bila spec itu
    berubah, rekam ulang keduanya di OE berproksi (prosedur handoff-s24).
11. **K-M5-65 b, c, f** tetap seperti keputusan: `SiteQueue::started_ids` M6, refaktor penjaga A9 M7, calon laporan
    bug upstream (grup bernama `route_redirects` dirusak `sanitize_html`) ke daftar laporan upstream laporan M5 (S26a).
12. **Catatan review G3 4.5 yang menyebut G4**: Version User berformat string (lensa B) dan butir runtime Submission
    Queue (lensa D) tidak diperiksa G4 (di luar langkah 1-9); dibawa ke review G4/M7.
13. **Gladi G4-C**: `write/user/self_settings` langkah 8 oracle sekali mengembalikan default global (bagian 6);
    pantau di gladi ulang dan S26b. Bila berulang, cari pembaca serentak `defaults` user di log worker oracle
    (`karat-oracle-queue-1`) pada jam langkah itu.
14. **Pelajaran W7**: tidak ada commit selama `ci.sh full` (stamp `ciopt` dibandingkan dengan HEAD saat oracle vs Karat
    mulai); handoff ditulis di scratch selama run dan di-commit sesudahnya.
15. **Pasangan pertama sesudah K-M5-61 f**: `rust` 317 dtk ‖ `e2e-oracle` 314 dtk (seimbang). Uji DB terberat yang
    tersisa di `rust` adalah `karat-http` `perm_two_appstate` (70 dtk); memindahkannya baru berguna bila
    `e2e-oracle` turun.

## 11. Catatan untuk S26 dan gelombang 5

1. **S26a (dokumen)**: `check-m5-docs.sh` kerangka mencatat 7 peringatan yang menjadi isian S26a: errata E-22
   (acceptance 4, U8 a), tiga putusan M5 `docs/bench.md` (throughput, p99 getdoc, memori), `CLAUDE.md` Status (registri
   66 baris: D-4 62, diam 1, D-4+diam 3; 14 pengecualian biaya bernama; DEV-1..57 = 55 baris), dan bagian M5
   `CHANGELOG.md`. Celah harness langkah persiapan SQL per sisi (K-M5-64) ke `docs/m5/gaps.md`. Calon laporan bug
   upstream `route_redirects` (K-M5-65 f) ke laporan M5. Daftar 5xx tiruan M5 (bagian 9) untuk laporan.
2. **S26b (tiga run penutupan)**: bawaan `KARAT_MILESTONE`/`KARAT_STUB_GATE` M5 dan penghapusan cabang mode laporan
   `@M5` `e2e/scripts/run-tagged.sh`; anggaran 55 menit (K-M5-60) dinilai terhadap run terlama; proyeksi di bagian 6.
   `ci.sh rust` untuk commit stempel ikut menjalankan acceptance 3 di tahap `rust` (catatan G3 butir 8).
3. **G4-fix**: bagian 10 butir 1-6. Skenario yang menulis hanya di jendela gerbang atau OE; perubahan
   `oracle-methods-m5.json` hanya bila spec `@M5` berubah (bagian 10 butir 8).
4. **Skenario ber-job sesudah commit**: setiap langkah yang hasilnya dibuat job (Notification Log, Contact, Version
   hapus) wajib db_check ber-`settle` di langkah pemicunya; W4 menangkap satu yang terlewat (`change_password_outgoing`,
   bagian 3 W4b). Gerbang flake berikutnya sebaiknya juga mengikutkan skenario M6 yang menulis.
5. **Rekaman method oracle**: test tulis `desk-jobs-scheduler` tetap dilewati di oracle hidup (plan 5.2); rekaman
   gabungan oracle berpemulihan + OE adalah bentuk yang sah untuk audit G12 M5 (bagian 3 W3).
6. **Prasyarat S26b dari gladi G4**: usulan G4-fix butir 7 (G4-A) selesai dan dibuktikan dengan subset `m5-g4/w8.sh`
   (atau padanannya) lalu gladi `KARAT_MILESTONE=M5 scripts/ci.sh full` ulang di jendela gerbang; butir 8 (G4-B) (a)
   atau, sementara, aturan operasional (c); tidak ada commit selama run `full` (stamp `ciopt`, bagian 6). K-M5-61 f
   berlaku: run `full` menunda `karat-cli:admin` ke `rust-db`, `ci.sh rust` untuk commit stempel menjalankannya di
   `rust`.
7. **Waktu S26b**: proyeksi tiga run penutupan ±2.700-2.850 dtk (45-47,5 menit, bagian 6), di dalam anggaran 55 menit;
   run pertama sesudah perubahan kode membangun `ciopt` dingin di latar self-check (W7: 653 dtk, self-check +70 dtk).

## 12. Lingkungan dan pembersihan

- Proses: tidak ada proses G4 yang tersisa. `karat serve`/`karat worker` 19540/19545 dimatikan skrip pemanggilnya
  (`e2e-karat.sh`, `difftest.sh`), Playwright dan `karat-difftest` selesai, OE `g4` (19797/19897) diturunkan
  `acceptance5.sh` sendiri; `res-lock.sh status` semua slot bebas.
- Memori (K-M5-59): semua perintah berat lewat `scripts/heavy.sh` (`make check`, `e2e-karat.sh`, `difftest.sh`,
  `acceptance5.sh`, setiap `ci.sh`); tidak ada exit 137. `MemAvailable` 6,6-8,4 GB selama gladi, swap terpakai 7,4-8,4
  dari 24 GB, laju swap-in 0; sesi agen tidak dimatikan systemd-oomd.
- Disk: `/` 11 GB bebas sesudah prune awal (`target/debug` 35 -> 7,4 GB) dan tetap 11 GB di akhir; `/home` 59 GB; `/mnt`
  186 GB.
- Pembersihan (langkah 9, 00.22): DB `karat_m5g40` dan `karat_m5g40_pristine` serta user `karat_m5g40@'%'` di-drop
  (sisa 0 DB dan 0 user `karat_m5g4*`; DB `karat_m5g40_a5*` dan `karat_citest_a5*` sudah dibersihkan
  `acceptance5.sh`); `var/sites-karat_m5g40` dihapus; Redis Karat `karat_m5g40|*` 21 kunci dihapus lewat
  `flush_karat_redis`; tidak ada container `karat-m5-*`, worktree tambahan, `target/wt-*`, atau isi `target/oe`; tidak
  ada `/tmp/karat-oracle.lock.dirty`/`.window`. Oracle tetap jalan (tidak di-restart), counter dan verify-v5 hijau (W9).
- Sisa milik pihak lain (dilaporkan, tidak disentuh): `target/a5/s22-*` (S22); `/mnt/01DBBA1D2B3C1F60/karat-review-g4-
  {A,B,C,D}` dan `karat-m4-s04-spike-target` (M4); `/mnt/01DBBA1D2B3C1F60/karat-g3fixu-target` sudah tidak ada;
  direktori scratch sesi lain (`m5-review-g3`, `m5-s21`, `m5-verify-g3`, `orch`).
- Scratch G4 `m5-g4/` (skrip jendela `win-*.sh`, `oracle-check.sh`, `mark-dirty.sh`, `w8.sh`, log W1-W10, `e18.py`,
  `numstat.py`, `reflow.py`) dibiarkan untuk review G4.
- Tidak ada permission denied (rm, docker). Jam: `date` di host berlocale 12 jam; jam di dokumen ini dari
  `date +%H:%M` (WIB) dan stempel UTC `target/ci`.

## 13. Gladi ulang (gelombang 5)

Agen gerbang G4 (gladi ulang, K-M5-66 butir 6 sebagaimana direvisi K-M5-67; commit `-s G4`, baris owners `G4 *`),
20 Desember 2026, mulai 06.33 WIB, satu-satunya agen yang berjalan. Port 19540 (proses kedua 19545; OE
`SANDBOX_STAGE=g4` 19797/19897/19997), DB `karat_m5g40`. Acuan: K-M5-60, K-M5-66..K-M5-81
([decisions.md](decisions.md)), [review-g4.md](review-g4.md) bagian 3-4, handoff lajur gelombang 5
([handoff-g4fixh.md](handoff-g4fixh.md), [handoff-g4fixu.md](handoff-g4fixu.md), [handoff-g4fixj.md](handoff-g4fixj.md),
[handoff-s26.md](handoff-s26.md)). Skrip dan log di scratch `m5-g4/ulang/`. Handoff ini ditulis di scratch selama
`ci.sh full` berjalan dan di-commit sesudah run (pelajaran W7, bagian 10 butir 14).

### 13.1 Progres

| Langkah | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim, disk | selesai 06.40 (13.3) | commit ini |
| (1) `make check`, `KARAT_STUB_GATE=M5 stub_registry`, `commit-own-test`, self-test harness `--repeat 2`, handoff lajur | selesai 06.50 (13.4) | |
| (2) Jendela: pemulihan pembuka, skenario gelombang 5 (self-check lalu oracle vs Karat), gladi resik `ci.sh full` | berjalan: W1-W4b, R1 LULUS (`bd652b4`), W5-W5b, R2 GAGAL (tick scheduler oracle), W6-W6b; perbaikan integrasi opt-in DEV-58, pemulihan sandi P4, penjaga tick scheduler (13.5); R3 (run gladi terakhir yang diizinkan) untuk HEAD sesudah perbaikan (K-M5-67) | `bd652b4`, `a5d10a5`, `c555da8`, commit ini |
| (3) Langkah akhir M5-D5 a, `oracle_window_end` | belum | |
| (4) Bagian 13 lengkap (history, rincian, selisih W7b, isolasi, pembersih cache, penjaga tengah malam, proyeksi, syarat lanjut, review-g4 4.4) | belum | |
| (5) Pembersihan | belum | |

### 13.2 Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d).

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G4-ulang-m5`, pemulihan dan verifikasi pembuka | 06.46 | 06.48 | `oracle_window_begin G4-ulang-m5` (pid penahan 2692940, `ORACLE_WINDOW_MAX` 14400, `.dirty` ditulis, `prev=` kosong). Sebelum pemulihan `tabSessions` 0; jejak `last_active`/`last_ip` 02.44 (`10.0.2.1`) pada Administrator, `user_limited`, `user_sysmgr` (pemakai baca-saja oracle hidup sesudah G4; K-M5-81). `restore_oracle` 105,9 dtk (termasuk membangun `karat_m5g40_pristine` dari snapshot, cocok `pristine-v5.sums`; `reset-db` 2 DML 0,67 dtk), verify-v5 `JUMLAH BEDA 0`, counter 94 entri sama dengan pristine (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, `reset-db --verify-only` sama (checksum dan sidik skema), `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 06.48 | 06.49 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: **22/22**, 94 PASS, 0 FAIL, 0 DEV, 84 dtk. Pembersih cache oracle target `live` pertama kali terhadap oracle hidup: `worker gunicorn sebelum siaran: pid 11 pelanggan, pid 12 pelanggan`, `clear_global_cache selesai (0.58 dtk, tanpa commit)`, sesudah jeda 3 dtk keduanya pelanggan, `LULUS` |
| W3 Gerbang flake skenario baru/berubah gelombang 5 (self-check berpemulihan `--repeat 3`) | 06.50 | 06.52 | 13 skenario (`auth/sign_up_disabled`, `read/timeline/docinfo_comments`, `read/timeline/get_next`, `write/auth/login_fail_cold_cache`, `write/auth/login_lockout`, `write/custom_field/rename_fieldname`, `write/file/remove_attach_non_str`, `write/naming/dnr_property_setter` M6, `write/timeline/add_comment_dev58`, `write/user/reset_password_guard_s_doc_08` M6, `write/user/update_password_guard_s_doc_08` M6, `write/website_settings/redirect_subset_g4fixj`, `write/www/redirect_regex`) `--milestone M5 --repeat 3`: **39/39**, 495 PASS, 0 FAIL, 0 DEV, 162 dtk; pembersih cache LULUS |
| W4 Oracle vs Karat (19540, `karat_m5g40`) 13 skenario W3 + subset W8 G4-A/B/C (`desk/boot_fixture_v4_misc`, `desk/boot_user_limited`, `desk/boot_user_perm`, `write/customize/add_field_desk`, `write/file/settings_reset`, `write/user/self_settings`), `DIFFTEST_FULL_DBDIFF=1` | 06.52 | 06.54 | **GAGAL** (exit 1), 69 dtk: 16/16 skenario bergerbang lulus, 3 M6 di luar gerbang (insert Document Naming Rule/Notification D-4 S-DOC-12, diharapkan handoff-g4fixu); isolasi opt-in 2/2 LULUS; segmen dbdiff penuh 9 diambil, 8 LULUS, **1 GAGAL**: segmen sesudah skenario baru `write/timeline/add_comment_dev58` (G4-fix-u, `db_diff: {mode: off, deviation: DEV-58}` tanpa opt-in) berbeda 4 tabel (`tabComment` 52 vs 48 baris, penulis/tipe; `_comments` KT Series dan KT Timeline; penomoran `<TSn>` `tabUser.last_active`/`last_login` `user_limited`). Pola G4-A yang sama dengan W7b: residu langkah DEV di skenario baru yang dibuktikan lajur hanya tanpa `--full-dbdiff`. Bagian 13.5 |
| W4b Ulang W4 sesudah opt-in `full_dbdiff: {isolate: DEV-58}` (13.5) | 06.55 | 06.56 | **LULUS** 69 dtk: 16/16 bergerbang, 3 M6 di luar gerbang; segmen dbdiff penuh 8/8 LULUS; isolasi opt-in **3 kali, 3 LULUS** (DEV-54, DEV-46, DEV-58; 2,9 dtk); dbdiff penuh akhir LULUS; `desk/boot_*` (G4-B) dan `self_settings` (G4-C) lulus; `login_lockout` lulus di subset dengan `probe <CLIENT_IP> (K-M5-66 butir 5, login Administrator sebelum reset): oracle=10.0.2.1, karat=127.0.0.1` (perilaku G4-fix-h butir 7 pertama kali terhadap oracle hidup); reset 34 kali 11,1 dtk; H5 3 baris D-4 di tiga skenario M6 (laporan) |
| R1 Gladi resik `KARAT_MILESTONE=M5 scripts/heavy.sh scripts/ci.sh full` (HEAD `bd652b4`) | 06.57 | 07.42 | `20261219T235716Z` **LULUS** 2.713 dtk (45,2 menit, sisa 587 dtk terhadap 3.300); rincian 13.6. Satu temuan non-gerbang: uji paralel P4 (dicatat, bukan penentu exit) GAGAL di kedua target, `login user_limited@example.com: status 401` (W7b: P1-P4 ok) |
| W5 Kontrol P4 (oracle vs Karat `--only-exact write/user/update_password_guard_s_doc_08`, `DIFFTEST_PARALLEL=p4`) | 07.45 | 07.45 | `.dirty` ditulis ulang dulu (`oracle-final` R1 menghapusnya). Reproduksi: P4 oracle dan Karat GAGAL login 401. Penyebab: skenario M6 baru G4-fix-u `update_password_guard_s_doc_08` (langkah 2 mengganti sandi `user_limited` di kedua sisi) kini skenario terakhir sebelum uji paralel, dan runner tidak me-reset sesudah skenario `isolation: reset` |
| W5s Self-check oracle berpemulihan skenario itu sesudah langkah 3 pemulihan sandi (13.5) `--repeat 3` | 07.45 | 07.46 | **3/3**, 12 PASS, 0 FAIL |
| W5b Ulang W5 dengan skenario yang diperbaiki | 07.46 | 07.46 | skenario tetap "gagal di luar milestone gerbang" (langkah 1 insert Notification D-4 S-DOC-12, diharapkan), langkah 2-3 PASS; **P4 oracle LULUS** (47/50 2xx, 3x 500 `QueryDeadlockError` seperti catatan P3/P4 oracle `docs/difftest.md`, dicatat) dan **P4 Karat LULUS** (50/50) |
| R2 Gladi resik (HEAD `c555da8`, sesudah dua perbaikan 13.5) | 07.47 | 08.32 | `20261220T004710Z` **GAGAL** 2.697 dtk (44,9 menit): satu-satunya kegagalan self-check `write/jobs/scheduled_job_type_stop` langkah 21 `dbdiff di oracle#2: oracle_jobs_idle: antrean job oracle belum idle saat batas waktu habis (30 job)` (self-check 680/681, 6.898 PASS, 1 FAIL). Oracle vs Karat **ok** 907 dtk (676 lulus, 0 gagal, 5 di luar gerbang; isolasi 3/3), P1-P4 **ok** di kedua target (perbaikan P4 terbukti di run penuh), roundtrip ok, `oracle-final` ok (verify 0, counter 94 sama, berkas cocok, `.dirty` dihapus). Penyebab (log `karat-oracle-queue-1`): tick `bench schedule` oracle 01:08:00 UTC (kelipatan 240 dtk, `frappe/utils/scheduler.py: sleep_duration`) jatuh saat `enable_scheduler` 1 dari langkah 18 skenario itu (bertahan sampai reset `skip_next_execution` sesudahnya), lalu ±40 `run_scheduled_job` di-enqueue 01:08:01-01:08:15 di antrean `default` dan `long`. Ras lama (skenario S11/G2-fix-c, lulus di G2, G3, W7, W7b, R1), peluang ±2-3% per run (jendela ±4 dtk self-check + ±2 dtk oracle vs Karat per 240 dtk). Bagian 13.5 |
| W6 Uji langsung penjaga tick (versi pertama: tunda sebelum reset) self-check `--repeat 12` melintasi tick, lalu oracle vs Karat `--repeat 3` | 08.35 | 08.40 | **LULUS** 12/12 dan 3/3; putaran 9 ditunda 36,1 dtk. Log antrean: ±39 `run_scheduled_job` 01:40:00-01:40:15, karena aktivasi putaran 8 masih ter-commit selama tunda (reset putaran 9 baru sesudah tunda); putaran 9 tetap lulus (reset menunggu antrean idle). Tunda dipindah ke sesudah reset |
| W6b Ulang W6 dengan tunda sesudah reset (13.5) | 08.43 | 08.49 | **LULUS** 12/12 (252 PASS) dan oracle vs Karat 3/3 (60 PASS, 3 DEV-56); putaran 1 ditunda 37,3 dtk (`jeda tick scheduler oracle sebelum write/jobs/scheduled_job_type_stop … 37.3 dtk`, ringkasan `1 kali 37.3 dtk`); **tidak ada** `run_scheduled_job` di tick 01:48:00 (log antrean 01:46-01:50 kosong) |

### 13.3 Pemeriksaan awal (langkah 0)

- 06.33: `git status --short` kosong di HEAD `168083c`; tidak ada proses tahap (`karat serve`/`worker`, Playwright,
  `karat-difftest`, cargo/rustc); tidak ada `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot `res-lock` bebas
  (`MemAvailable` ±9,2 GB, swap terpakai ±9,4 GB); hanya worktree utama.
- Sisa lajur G4-fix-j yang pembersihannya ditolak pemeriksa mode otomatis di sesi lajur (handoff-g4fixj Permintaan 4)
  dibersihkan di sini (wewenang langkah 5 gladi ulang atas `karat_m5g4*` dan `target/wt-*`): `target/wt-g4-fix-j-target`
  (21 GB, tanpa symlink; worktree-nya sudah dilepas), DB `karat_m5g42`, `karat_m5g42_pristine`, user `karat_m5g42@'%'`,
  `var/sites-karat_m5g42` (tanpa symlink), Redis `karat_m5g42|*` (14 kunci). `/home` 31 GB -> 52 GB bebas, `/` 11 GB,
  `/mnt` 174 GB; prune awal tidak diperlukan (`/home` >= 30 GB).
- Container `youthful_noyce` (image `karat-oracle:v16.63.1`, `--rm`, generator korpus scratch G4-fix-j yang macet,
  `python -I - 1 3000`, ±100% satu inti sejak 04.53) masih hidup. `docker stop/kill/rm` terlarang bagi agen (aturan
  mode otomatis), jadi dibiarkan dan dicatat: satu dari delapan inti terpakai selama gladi (derau waktu, bagian 13.6).
  Volume-nya anonim (bukan volume oracle hidup).
- Sisa milik pihak lain yang tidak disentuh: scratch `m5-g4-fix-j` (±414 MB biner salinan, disk `/`), direktori target
  `/mnt/01DBBA1D2B3C1F60/karat-g4fixu-target` dan `karat-review-g4-{A,B,C,D}`.

### 13.4 Langkah 1 (di luar jendela, HEAD `168083c`/`65bf5d4`)

- `scripts/heavy.sh make check` 06.35-06.43: rc 0, 499 dtk; fmt, clippy `-D warnings`, `cargo test --workspace`
  **2.054 lulus, 0 gagal, 4 diabaikan** (115 biner uji). Uji DB tanpa `KARAT_TEST_SITES` dilewati oleh rancangan
  (dijalankan sungguhan di tahap `rust`/`rust-db` gladi).
- `KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test stub_registry`: **15 lulus, 0 gagal** (41 dtk).
- `scripts/heavy.sh cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- `scripts/commit-own-test.sh`: **815 lulus, 0 gagal** (36 dtk).
- Self-test harness `--repeat 2` di jendela (W2): 22/22.
- Handoff lajur dibaca: G4-fix-h (skenario berubah `rename_fieldname`, opt-in DEV-54/DEV-46, probe `<CLIENT_IP>`,
  pembersih cache, penjaga tengah malam; perkiraan +11 dtk per run), G4-fix-u (skenario baru `add_comment_dev58`,
  `sign_up_disabled`, tiga M6; `get_next` +6 langkah; perkiraan difftest +35 dtk, `rust` +30-60 dtk), G4-fix-j
  (`redirect_subset_g4fixj`, hunk `docinfo_comments`; perkiraan +25-35 dtk), S26a (`check-m5-docs.sh` mode draf,
  daftar periksa review-g4 4.4 di laporan 7.1). Perkiraan gabungan +70-140 dtk terhadap W7b 2.693 dtk.
- Proyeksi penjaga tengah malam pukul 06.45: `ci-stats.py tengah-malam --bagian full`: `ok` (self-check 06.46-07.22,
  oracle vs Karat 07.10-07.35 WIB; p95 2 run full, margin 300 dtk).

### 13.5 Perbaikan integrasi gladi ulang

| Commit | Isi | Bukti |
| --- | --- | --- |
| `bd652b4` | `scenarios/write/timeline/add_comment_dev58.yaml` (skenario baru G4-fix-u, DEV-58) mendapat opt-in `full_dbdiff: {isolate: DEV-58, reason}` beserta komentar alasan (K-M5-73 b, pola `login_fail_cold_cache`/`remove_attach_non_str`); daftar opt-in di `docs/difftest.md` (bagian dbdiff penuh) dan `docs/m5/ci.md` 7.12 diperbarui. Asersi, `db_check`, langkah kontrol, dan `db_diff` skenario tidak berubah; loader (`karat-difftest --check`, 681 skenario valid) menerima DEV-58 karena ada di `docs/deviations.md` dan dinyatakan langkah 3-8 serta `db_diff` skenario | W4 tanpa opt-in: segmen sesudahnya GAGAL 4 tabel (kontrol negatif nyata untuk E13: skenario ber-DEV tanpa opt-in tetap menggagalkan dbdiff penuh); W4b dengan opt-in: segmen 8/8, isolasi 3/3 LULUS |
| `a5d10a5` | `scenarios/write/user/update_password_guard_s_doc_08.yaml` (skenario M6 baru G4-fix-u) mendapat langkah 3 yang mengembalikan sandi `user_limited` ke sandi fixture (`update_password` dengan `old_password` sandi langkah 2), seperti langkah pemulihan `redirect_subset_g4fixj`; komentar alasan. Langkah 1-2 dan isi pembandingnya tidak berubah | R1: P4 GAGAL 401 kedua target; W5 kontrol GAGAL; W5s self-check 3/3; W5b P4 LULUS kedua target |
| (commit ini) | Penjaga tick scheduler oracle di runner (`crates/karat-difftest`): `scenario::activates_scheduler` (langkah yang memanggil `frappe.utils.scheduler.activate_scheduler`, v1/v2), `runner::scheduler_tick_wait` (tick `ORACLE_SCHEDULER_TICK_SECS` 240 selaras jam dinding; tunda bila tick berikut < 30 dtk lagi atau tick terakhir < 8 dtk lalu, sampai 8 dtk sesudah tick, paling lama 38 dtk), dipanggil sesudah reset skenario (oracle vs Karat sesudah `reset_pair`, self-check sesudah reset fase A); catatan per tunda dan baris ringkasan `jeda tick scheduler oracle (activate_scheduler, gladi ulang G4): N kali X dtk` (`HarnessStats.scheduler_tick_*`); dua uji unit; `docs/difftest.md` bagian `settle`. Skenario, asersi, dbdiff, dan batas tunggu antrean tidak berubah | R2 (penyebab di atas); W6 (tunda sebelum reset: lulus tetapi burst di tick); W6b (tunda sesudah reset: 12/12 + 3/3, tick 01:48 tanpa job); `cargo clippy -p karat-difftest --all-targets -D warnings` bersih, `cargo test -p karat-difftest` lulus (lib 296, bin 7, integrasi 33) |
