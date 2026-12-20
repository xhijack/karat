# Serah terima gelombang 4 M5 (gerbang G4)

Agen gerbang G4, 19 Desember 2026, mulai 20.47 WIB. Port 19540 (proses kedua 19545; OE `SANDBOX_STAGE=g4`
19797/19897/19997), DB `karat_m5g40` (DB OE `karat_m5g40_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G4, 4.3,
M5-D3, M5-D4, M5-D5 (a, k), M5-D7 d, M5-D19, M5-D22, keputusan K-M5-1..K-M5-65 ([decisions.md](decisions.md); K-M5-60
anggaran 55 menit; K-M5-61..K-M5-65 rute butir gelombang 4 ke G4), dan handoff tahap gelombang 4 (`handoff-s22.md`..
`handoff-s25.md`, `handoff-g3fixu.md`, `handoff-g3fixj.md`, `handoff-g3fixh.md`).

Dokumen ini merangkum gelombang 4 (S22-S25, G3-fix-u, G3-fix-j, G3-fix-h) dan hasil G4. Review adversarial G4 dan
regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

**Status G4: partial di gerbang (19 Des 2026); semua syarat lanjut terpenuhi sesudah gladi ulang ke-2 (20 Des 2026,
bagian 14).** Langkah 0-9 dikerjakan. Gladi resik
`KARAT_MILESTONE=M5 scripts/ci.sh full` `20261219T163102Z` (`99f4537`) **GAGAL** di oracle vs Karat oleh temuan gerbang
M5 (bagian 6: tiga segmen dbdiff penuh skenario M5 ber-DEV, deterministik; `telemetry_site_age` lewat tengah malam; satu
langkah `self_settings` tidak berulang), meskipun waktunya 2.693 dtk (44,9 menit) di dalam anggaran 55 menit (K-M5-60).
Syarat lain lulus: registri `KARAT_STUB_GATE=M5` hijau, E-18 lengkap, audit method 5/5, gerbang flake M5 141/141 x3,
acceptance 3 tiga kali berturut-turut, acceptance 5 dua kali (+ dua kali di gladi), spec `@M5` Karat dua proses 57/57
dan oracle berpemulihan enam run, self-check Karat-vs-Karat 675/675. K-M5-61 a-f selesai (f: `karat-cli:admin` ke
`CI_HEAVY_DB_TESTS`, `99f4537`). Usulan G4-fix baru: bagian 10 butir 7-8 (wajib sebelum S26b). Gladi ulang sesudah
gelombang 5 (K-M5-67): bagian 13, **PARTIAL** (20 Des 2026): tiga run gladi dipakai; R1 `20261219T235716Z` LULUS 2.713
dtk untuk `bd652b4`, lalu perbaikan integrasi mewajibkan ulang; R2 GAGAL (ras tick scheduler oracle, diperbaiki
`7b7fdac`); R3 GAGAL (G4-C berulang dengan bukti log worker oracle, dan acceptance 5 macet `docker exec`, diperbaiki
sesudahnya). Gladi ulang ke-2 sesudah gelombang 5b (K-M5-82 a): bagian 14, **LULUS** (20 Des 2026): R1
`20261220T070046Z` 2.915 dtk (48,6 menit) untuk HEAD kode akhir (`45f6c0f`, kode `e5b9377`), satu run; langkah akhir
M5-D5 a bersih; semua syarat lanjut G4 terpenuhi (14.9). S26b boleh mulai (14.14).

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
| (2) Jendela: pemulihan pembuka, skenario gelombang 5 (self-check lalu oracle vs Karat), gladi resik `ci.sh full` | selesai 09.50, **gladi tidak lulus**: W1-W4b, R1 LULUS (`bd652b4`), W5-W5b, R2 GAGAL (tick scheduler oracle), W6-W6b, R3 GAGAL (G4-C berulang; acceptance 5 macet `docker exec`); perbaikan integrasi 13.5 | `bd652b4`, `a5d10a5`, `c555da8`, `7b7fdac` |
| (3) Langkah akhir M5-D5 a, `oracle_window_end` | selesai 09.50 (W9, 13.13) | - |
| (4) Bagian 13 lengkap (history, rincian, selisih W7b, isolasi, pembersih cache, penjaga tengah malam, proyeksi, syarat lanjut, review-g4 4.4) | selesai 10.05 (13.6-13.14) | commit ini |
| (5) Pembersihan | selesai 10.00 (13.15) | commit ini |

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
| R3 Gladi resik (HEAD `7b7fdac`, run ketiga dan terakhir yang diizinkan) | 08.50 | 09.50 | `20261220T015018Z` **GAGAL** 3.581 dtk. Self-check **ok** 1.410 dtk (681/681, 6.899 PASS; penjaga tick 0 kali). Oracle vs Karat **GAGAL** 946 dtk: satu-satunya kegagalan bergerbang `write/user/self_settings` langkah 8 (**G4-C berulang**; bukti log worker oracle 13.10), 5 M6 di luar gerbang, isolasi 3/3, segmen 105/105 LULUS, P1-P4 ok kedua target, `oracle-final` ok. Tahap latar `backup-rt` **GAGAL**: `acceptance5.sh` uji negatif `versi` macet 45 menit di prompt `click.confirm` `bench restore` di OE (`docker exec -i` tidak meneruskan EOF `</dev/null`), sampai klien `docker exec` milik run ini dihentikan (`kill -TERM`, 09.49); `noauth` lalu gagal oleh kunci `site_restore`. Tanpa macet run ini berakhir ±2.885 dtk (`difftest` selesai di offset ±2.881) |
| W9 Langkah akhir M5-D5 a (pemulihan dan verifikasi) lalu tutup jendela | 09.50 | 09.50 | `.dirty` ditulis ulang, `restore_oracle` 1,7 dtk (`reset-db` 0 DML: oracle sudah pristine sesudah `oracle-final` R3), verify-v5 `JUMLAH BEDA 0`, counter 94 entri sama (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, `reset-db --verify-only` sama, `tabSessions` 0 sebelum dan sesudah, `.dirty` dihapus; `oracle_window_end` 09.50 (jendela 3 jam 4 menit, batas 4 jam), tanpa `.dirty`/`.window`, pid penahan 2692940 berakhir |
| A5 Acceptance 5 mandiri sesudah perbaikan `negatif` (13.5), di luar jendela (OE `g4`, `karat_m5g40`) | 09.51 | 09.54 | **LULUS** 197 dtk (226 dtk dinding): dua arah, 344 tabel, negatif 3x2; `neg-versi-bench.log` berakhir `Do you want to continue anyway? [y/N]: Aborted!` (EOF dari `</dev/null` di dalam container) |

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
| `7b7fdac` | Penjaga tick scheduler oracle di runner (`crates/karat-difftest`): `scenario::activates_scheduler` (langkah yang memanggil `frappe.utils.scheduler.activate_scheduler`, v1/v2), `runner::scheduler_tick_wait` (tick `ORACLE_SCHEDULER_TICK_SECS` 240 selaras jam dinding; tunda bila tick berikut < 30 dtk lagi atau tick terakhir < 8 dtk lalu, sampai 8 dtk sesudah tick, paling lama 38 dtk), dipanggil sesudah reset skenario (oracle vs Karat sesudah `reset_pair`, self-check sesudah reset fase A); catatan per tunda dan baris ringkasan `jeda tick scheduler oracle (activate_scheduler, gladi ulang G4): N kali X dtk` (`HarnessStats.scheduler_tick_*`); dua uji unit; `docs/difftest.md` bagian `settle`. Skenario, asersi, dbdiff, dan batas tunggu antrean tidak berubah | R2 (penyebab di atas); W6 (tunda sebelum reset: lulus tetapi burst di tick); W6b (tunda sesudah reset: 12/12 + 3/3, tick 01:48 tanpa job); `cargo clippy -p karat-difftest --all-targets -D warnings` bersih, `cargo test -p karat-difftest` lulus (lib 296, bin 7, integrasi 33); R3: self-check dan oracle vs Karat `0 kali 0.0 dtk` (tidak ada tick di jendela), `scheduled_job_type_stop` LULUS di keduanya |
| (commit ini) | `scripts/acceptance5.sh` `negatif`: `bench restore` di OE dijalankan lewat `sh -c 'exec "$@" </dev/null'`, jadi stdin ditutup di dalam container dan `click.confirm` uji `versi` selalu mendapat EOF (`Aborted!`, exit 1) tanpa bergantung pada `docker exec -i` meneruskan EOF host (Docker 29.10.2); komentar alasan. Pesan dan kode keluar yang diharapkan tidak berubah | R3 macet 45 menit (13.2); A5 mandiri sesudah perbaikan LULUS 197 dtk, `Aborted!` |

### 13.6 Gladi resik: baris `history.tsv` dan rincian per tahap

**Status: GAGAL (partial); tiga run gladi dipakai (batas tugas).** Baris `target/ci/history.tsv`:

```text
20261219T235716Z	bd652b4	total	ok	2713s
20261220T004710Z	c555da8	total	GAGAL	2697s
20261220T015018Z	7b7fdac	total	GAGAL	3581s
```

R1 lulus untuk `bd652b4`, tetapi dua perbaikan integrasi sesudahnya (13.5) mewajibkan gladi diulang (K-M5-67). Tidak ada
commit selama run mana pun; setiap run dimulai dari tree bersih di dalam jendela `G4-ulang-m5`, lingkungan CI biasa
(`scratch ulang/ci-run.sh`: tanpa `DIFFTEST_PRISTINE_DB`/`KARAT_DB_MAX_CONNECTIONS` tahap, `KARAT_MILESTONE=M5`).

| Tahap / bagian | R1 `20261219T235716Z` (`bd652b4`) | R2 `20261220T004710Z` (`c555da8`) | R3 `20261220T015018Z` (`7b7fdac`) | W7b `20261219T163102Z` |
| --- | --- | --- | --- | --- |
| `oracle` | ok 8 | ok 7 | ok 8 | ok 7 |
| `rust` ‖ `e2e-oracle` | ok 339 ‖ latar 315 | ok 336 ‖ latar 309 | ok 488 (kompilasi profil `test` `karat-difftest` 2 mnt 23 dtk sesudah `7b7fdac`) ‖ latar 337 | ok 317 ‖ latar 314 |
| `rust`: uji, registri, dokumen | `check-m5-docs` draf LULUS, `m4-docs` final LULUS, `stub_registry` M5 15/15, `oracle_methods` 5/5 | sama | sama; uji `cargo test` tahap `rust` 2.032 lulus, 0 gagal, 4 diabaikan, `rust-db` 24 lulus | `check-m5-docs` kerangka |
| acceptance oracle 1/2/4 | ok, p50 14/20/147 ms, maks 14/60/692 ms | ok, p50 15/24/146 ms, maks 15/62/751 ms | ok, p50 12/26/119 ms, maks 12/75/668 ms | ok, p50 16/30/129 ms |
| `audit` | ok 3 | ok 3 | ok 3 | ok 2 |
| `difftest` ‖ `e2e-karat` ‖ `backup-rt` ‖ `rust-db` | ok 2.361 ‖ latar 399 ‖ latar 356 ‖ latar 303 | **GAGAL 2.349** ‖ latar 326 ‖ latar 344 ‖ latar 301 | **GAGAL 2.382** ‖ latar 355 ‖ **GAGAL 3.081** (macet 13.2) ‖ latar 328 | GAGAL 2.365 ‖ 331 ‖ 308 ‖ 285 |
| `difftest:self-check` | ok 1.435 (681/681, 6.898 PASS; offset 352-1.787) | **GAGAL** 1.373 (680/681; `scheduled_job_type_stop` tick scheduler; offset 348-1.721) | ok 1.410 (681/681, 6.899 PASS; offset 501-1.911) | ok 1.401 (675/675) |
| rincian self-check | reset 222 kali 192,4 dtk; tunggu job 643 kali 332,2 dtk (memo 217); property 6,1 | reset 222 kali 203,8; tunggu job 643 kali 343,7 | reset 222 kali 182,1; tunggu job 643 kali 341,4; property 5,3 | reset 212 kali 173,2; tunggu job 625 kali 332,3 |
| `difftest:oracle-vs-karat` | ok 903 (676 lulus, 0 gagal, 5 M6 di luar gerbang; 6.963 PASS, 14 FAIL, 88 DEV) | ok 907 (676 lulus; 6.964 PASS, 14 FAIL, 88 DEV) | **GAGAL** 946 (675 lulus, 1 gagal `self_settings`, 5 M6; 6.963 PASS, 15 FAIL, 88 DEV) | GAGAL 940 (669 lulus, 4 gagal) |
| rincian oracle vs Karat (W7) | reset 228 kali 71,8 dtk; `END_PAUSE` 4,2; penghalang log O5 681 kali 3,7 dtk, 0 gagal; dbdiff penuh 50,7; isolasi 3 kali 2,6 dtk; property 8,1; tunggu job 501 kali 214,4 (memo 315); 7.791 langkah serentak | reset 228 kali 72,3; `END_PAUSE` 4,2; O5 681 kali 2,0; dbdiff penuh 50,3; isolasi 3 kali 2,6; property 7,9; tunggu job 501 kali 214,9; 7.792 serentak | reset 228 kali 75,1; `END_PAUSE` 4,2; O5 681 kali 2,9; dbdiff penuh 52,9; isolasi 3 kali 2,9; property 8,4; tunggu job 501 kali 224,1; 7.792 serentak | reset 212 kali 66,9; O5 675 kali 5,4; dbdiff penuh 54,7; property 15,6; tunggu job 489 kali 218,9 |
| dbdiff penuh | 105 titik (104 segmen + akhir), semua LULUS | 105/105 LULUS | 105/105 LULUS | 3 segmen GAGAL (G4-A) |
| `ciopt` | build dingin 639 dtk di latar, tunggu 0 | hangat, tunggu 0 | hangat, tunggu 0 | hangat 1 |
| P1-P4 oracle dan Karat | P1-P3 ok; **P4 GAGAL** kedua target (`login user_limited 401`, tidak bergerbang; 13.5) | ok semua (P4 oracle 50/50, Karat 50/50) | ok semua | ok semua |
| roundtrip, `d4-log`, 5xx | roundtrip ok 19; `d4-log` tegas 5 baris (lima M6); 501=5, khusus Karat 0, tiruan 606 | roundtrip ok 65; 5 baris; 501=5, 0, 606 | roundtrip ok 21; 5 baris; 501=5, 0, 606 | ok 20; 2 baris; 501=2, 0, 605 |
| `oracle-final` | ok 4 (`.dirty` dihapus) | ok 4 | ok 4 | ok 4 |
| acceptance 3 / 5 (latar) | ok I0 10,0 dtk, 12 slot, enqueue 16 = SJL 16 / ok 323 dtk | ok I0 9,2 dtk, 13 slot, enqueue 17 = SJL 17 / ok 311 dtk | ok I0 9,3 dtk, 13 slot, enqueue 16 = SJL 16 / **GAGAL** (macet) | ok I0 9,5 / ok 274 |
| acceptance Karat 1-4, H9 | ok, p50 125/38/-/138 ms; `e2e-karat:h9 tegas 0 isu` | ok, p50 95/19/-/101 ms; H9 0 isu | ok, p50 110/20/-/109 ms; H9 0 isu | ok; H9 0 isu |
| penjaga tengah malam | `ok` full, self-check, oracle-vs-karat | `ok` ketiganya | `ok` ketiganya | belum ada |
| total | **ok 2.713** | GAGAL 2.697 | GAGAL 3.581 (±2.885 tanpa macet) | GAGAL 2.693 |

E2E oracle 33 lulus + 2 dilewati oleh rancangan dan E2E Karat 35 lulus di ketiga run. `KARAT_STUB_GATE=M5 stub_registry`
15/15 dan `oracle_methods` 5/5 di tahap `rust` ketiga run. Uji DB lajur gelombang 5 (G4-fix-u, G4-fix-j) dan dua uji
penjaga tick (R3) lulus di tahap `rust`/`rust-db`.

### 13.7 Selisih terhadap W7b

- Total R1 +20 dtk dan R2 +4 dtk terhadap W7b 2.693 dtk, jauh di bawah perkiraan gabungan lajur +70-140 dtk (13.4):
  tambahan ada di jalur kritis `difftest` (self-check +34 dtk di R1: 681 vs 675 skenario, reset 222 vs 212 kali,
  tunggu job 643 vs 625 kali), tetapi oracle vs Karat -37 dtk di R1 (dbdiff penuh 50,7 vs 54,7; penghalang log 3,7 vs
  5,4; property 8,1 vs 15,6) dan tahap latar terserap paralel.
- Tahap `rust` +19-22 dtk tanpa kompilasi (R1/R2, uji lajur baru); R3 +171 dtk karena kompilasi ulang profil `test`
  sesudah perubahan `karat-difftest` (`7b7fdac`). Run pertama sesudah perubahan kode Rust selalu membayar kompilasi ini.
- `difftest` 2.349-2.382 dtk vs 2.365: datar. Tahap latar: `e2e-karat` 326-399 (W7b 331), `backup-rt` 344-356 (W7b 308;
  acceptance 5 311-323 dtk vs 274), `rust-db` 301-328 (W7b 285); semuanya selesai jauh sebelum `difftest`.
- Derau: container `youthful_noyce` (13.3) memakan satu inti penuh selama ketiga run.

### 13.8 Isolasi opt-in, pembersih cache oracle, penjaga tengah malam, penjaga tick scheduler

- **Isolasi opt-in dbdiff penuh (K-M5-73 b):** tepat tiga skenario di setiap run oracle vs Karat, semuanya LULUS:
  `write/auth/login_fail_cold_cache` (DEV-54), `write/file/remove_attach_non_str` (DEV-46), `write/timeline/
  add_comment_dev58` (DEV-58, 13.5). R1 3 kali 2,6 dtk; R2 3 kali 2,6 dtk; R3 3 kali 2,9 dtk; W4b 3 kali 2,9 dtk.
  Self-check: 0 (dbdiff penuh tidak berjalan di self-check). Kontrol negatif: W4 tanpa opt-in DEV-58 GAGAL segmen.
- **Pembersih cache oracle (K-M5-74):** dua blok per run (sebelum self-check, sebelum oracle vs Karat), semuanya `LULUS`
  dengan `worker gunicorn sebelum siaran: pid 11 pelanggan, pid 12 pelanggan` dan sesudah jeda 3 dtk sama:
  `clear_global_cache` R1 0,50/0,35 dtk (blok 4,4/4,1 dtk), R2 0,42/0,35 (4,3/4,1), R3 0,38/0,43 (4,4/4,2); W2 0,58,
  subset W3-W6b semuanya LULUS. `desk/boot_fixture_v4_misc`, `boot_user_limited`, `boot_user_perm` (G4-B) LULUS di
  self-check dan oracle vs Karat ketiga run.
- **Penjaga tengah malam (bentuk tolak-mulai, K-M5-74):** baris `penjaga:tengah-malam ok` untuk `full` (awal run),
  `self-check`, dan `oracle-vs-karat` di ketiga run (contoh R3: proyeksi oracle vs Karat 09.22-09.43 WIB, p95 4 run
  full, margin 300 dtk). Tidak ada override `KARAT_CI_MIDNIGHT_GUARD=off`. Proyeksi pukul 10.00 dengan `history.tsv`
  sesudah R3 (`ci-stats.py tengah-malam --bagian full --now <epoch>`): mulai pukul 23.10 WIB masih `ok` (oracle vs
  Karat berakhir 23.59.50), 23.12 sampai 23.58 `harus diulang` (exit 75), 00.00 `ok` lagi. Jadi rentang tolak-mulai
  `ci.sh full` ±23.11-23.59 WIB.
- **Penjaga tick scheduler (13.5):** R3 0 kali di self-check maupun oracle vs Karat (skenario tidak jatuh dekat tick);
  W6b 1 kali 37,3 dtk. Biaya harapan ±3 dtk per run (dua eksekusi skenario, zona 38 dtk dari 240), terburuk 76 dtk.

### 13.9 Proyeksi tiga run penutupan S26b

- Per run tanpa kompilasi tahap `rust`: R1 2.713 dtk, R2 2.697 dtk (gagal di self-check, tetapi semua tahap berjalan
  penuh): ±2.700-2.750 dtk. Run pertama sesudah perubahan kode Rust: +±145 dtk (R3: ±2.885 dtk tanpa macet).
- Penjaga tick: +0-76 dtk (harapan ±3 dtk). Derau satu inti (`youthful_noyce`) sudah termasuk angka di atas.
- Terburuk yang terukur: ±2.885 + 76 = ±2.960 dtk, sisa ±340 dtk terhadap 3.300 dtk (55 menit, K-M5-60). Perkiraan
  wajar tiga run berturut-turut: 2.700-2.900 dtk masing-masing (45-48 menit).
- Penjaga tengah malam: setiap run harus mulai sebelum ±23.10 WIB atau sesudah 00.00 WIB. Tiga run berturut-turut
  (±47 menit per run termasuk jeda) yang selesai sebelum tengah malam harus dimulai paling lambat ±21.35 WIB (run
  ketiga mulai ±23.09). Run yang ditolak penjaga dicatat `harus diulang`, bukan gagal, tetapi memutus rangkaian tiga
  run berturut-turut.
- Acceptance 5 kini tidak bisa macet di uji negatif `versi` (13.5). `ci.sh` belum punya batas waktu per tahap latar;
  macet lain sejenis akan terlihat sebagai run yang tidak selesai (13.14 butir 6).

### 13.10 Syarat lanjut G4 (bagian 2) dan butir K-M5-66, satu per satu

| Syarat (plan 3.3 baris G4; K-M5-60, K-M5-66, K-M5-67) | Hasil gladi ulang |
| --- | --- |
| Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` lulus <= 55 menit, tahap `rust` lulus termasuk `check-m5-docs.sh` | **Tidak terpenuhi.** R1 lulus 2.713 dtk (45,2 menit) tetapi untuk `bd652b4`, sebelum dua perbaikan integrasi yang mewajibkan ulang (K-M5-67). R2 GAGAL (ras tick scheduler oracle, diperbaiki `7b7fdac`), R3 GAGAL (G4-C berulang di oracle vs Karat; acceptance 5 macet, diperbaiki sesudah run). Waktu: R1 2.713, R2 2.697 dtk di dalam anggaran; R3 3.581 dtk hanya karena macet 45 menit (tanpa macet ±2.885). Tahap `rust` lulus di ketiga run termasuk `check-m5-docs` mode draf ("gerbang M5 0 bertoken <= M5 dan 0 aturan 7b", 69 isian S26b, 0 peringatan) dan `check-m4-docs` final |
| Registri tanpa token <= M5 | **Lulus.** `KARAT_STUB_GATE=M5 stub_registry` 15/0 (langkah 1) dan 15/15 di tahap `rust` R1-R3; `check-m5-docs` R1-R3: 66 baris, 10 pengecualian aktif, 0 bertoken <= M5, 0 aturan 7b |
| Daftar 5xx tiruan M5 (E-18) lengkap | **Lulus dengan satu tambahan** (13.12): oracle vs Karat R1-R3 identik, 606 langkah di 176 skenario (W7b 605/175); berlabel M5 61 langkah di 31 skenario (W7b 60/30): baru `auth/sign_up_disabled` #3 (G4-fix-u). 501 Karat 5 (semuanya M6 di luar gerbang), 5xx khusus Karat 0 |
| Audit method hijau | **Lulus.** `oracle_methods` 5/5 di tahap `rust` R1-R3; tidak ada spec `@M5` baru di gelombang 5 |
| Gerbang flake (M5-D3) | **Lulus untuk skenario baru/berubah gelombang 5** (W3 13 skenario x3 39/39; W5s 3/3; W6b `scheduled_job_type_stop` x12 12/12 melintasi tick). **G4-C**: `write/user/self_settings` (skenario lama S16) kini terbukti flaky di oracle vs Karat (gagal di W7b dan R3, lulus di W8, W4b, R1, R2; self-check selalu lulus), penyebab upstream di baris G4-C di bawah |
| Acceptance 3 tiga kali dengan I0 terbukti | **Lulus** di tahap `rust-db` ketiga run: I0 10,0 / 9,2 / 9,3 dtk; 12/13/13 slot grid semuanya dieksekusi; enqueue 16/17/16 = SJL 16/17/16; `percobaan 1` |
| Acceptance 5 dua kali | **Lulus dua kali di gladi** (R1 323 dtk, R2 311 dtk) dan sekali mandiri sesudah perbaikan (A5, 197 dtk). R3 GAGAL hanya oleh macet `docker exec` di uji negatif sisi `bench` (langkah 1-4b dan negatif `partial` lulus) |
| K-M5-66 (2)/K-M5-73: G4-A | **Selesai.** Dbdiff penuh 105/105 LULUS di ketiga run dengan tepat tiga isolasi opt-in (13.8); `rename_fieldname` (DEV-49) tidak diisolasi dan lulus segmennya |
| K-M5-66 (3)/K-M5-74: G4-B | **Selesai.** `desk/boot_*` lulus di semua run; pembersih cache LULUS di setiap blok; penjaga tengah malam `ok` (13.8) |
| K-M5-66 (4): G4-C dipantau | **Berulang di R3**; bukti di bawah. Tidak diubah (K-M5-66 butir 4: "tanpa perubahan"); usulan untuk ORCH di 13.14 |
| K-M5-66 (5): `login_lockout` langkah 20 | **Lulus** di W4b (subset, probe `<CLIENT_IP>`) dan di self-check serta oracle vs Karat R1-R3 |

**Bukti G4-C (R3, oracle vs Karat).** Langkah 8 `get_session_default_values sesudah`: oracle `"default":
"kt-simple-seed-2"` (default global), Karat `"kt-simple-seed-1"` (nilai yang baru di-set langkah 7); `db_check` langkah
7, dbdiff skenario, dan segmen dbdiff penuh sesudahnya LULUS (isi DB benar di kedua sisi). Waktu dari log Karat
(`target/difftest/karat-serve.log`, O4: kedua sisi dikirim serentak): langkah 6 `get_session_default_values`
02.36.19,462 UTC, langkah 7 `set_session_default_values` 02.36.19,499 (12,5 ms), langkah 8 02.36.19,515. Log worker RQ
oracle (`docker logs karat-oracle-queue-1`): job `frappe.core.doctype.user.user.create_contact` untuk `user_limited`
mulai 02.36.19,146 dan selesai 02.36.19,673 di antrean `default`, jadi berjalan tepat selama langkah 6-8. Job itu
di-enqueue `User.on_update` (`frappe/core/doctype/user/user.py: on_update` -> `frappe.enqueue(create_contact,
enqueue_after_commit=True)`) oleh langkah 1-3 skenario (`set_value`/PUT atas User). Log container `backend` oracle tidak
memuat galat apa pun antara 02.35.30 dan 02.36.43. Mekanisme menurut source upstream: job berjalan sebagai user
pengantre (`frappe/utils/background_jobs.py: execute_job` -> `frappe.set_user(user)`); `create_contact` ->
`contact.insert` -> `frappe/model/document.py: _set_defaults` -> `frappe.new_doc` -> `frappe/model/create_new.py:
set_user_and_static_default_values` -> `frappe.defaults.get_defaults()` -> `get_defaults_for("user_limited@...")`, yang
saat cache kosong membaca `tabDefaultValue` di transaksi job lalu `frappe.client_cache.set_value("defaults::<user>",
...)`. Langkah 7 (`frappe/defaults.py: set_default` -> `add_default` -> `_clear_cache(parent)`) mengosongkan cache itu
**sebelum** request-nya commit; bila job membaca di antara pengosongan dan commit (atau dengan snapshot sebelum commit),
nilai lama tanpa default user tersimpan lagi di cache, dan langkah 8 membaca default global dari cache. Ras upstream
non-deterministik (oracle), bukan cacat Karat; Karat membaca DB segar. Bukti log mentah di scratch `m5-g4/ulang/`
(perintah di atas dapat diulang selama log container belum berputar).

### 13.11 Butir unchecked review-g4 4.4 (diperiksa ulang sesudah perbaikan)

Untuk laporan M5 7.1 (S26b mengisi statusnya dari tabel ini). "Checked" berarti diperiksa ulang agen gladi ulang
dengan bukti yang disebut; "S26b" berarti hanya bisa diperiksa S26b.

| Butir | Status | Bukti gladi ulang |
| --- | --- | --- |
| B6 | **checked** (sisi Karat dan sisi oracle); jalur Email Account keluar Karat tetap D-4 M6 | Uji DB `g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08` (tiga konfigurasi x empat masukan: jawaban identik, `reset_password_key` dan Error Log tetap) dan `g3fixu_reset_password_tanpa_enumerasi` ok di tahap `rust` R1, R2, R3. Sisi oracle: `write/user/reset_password_guard_s_doc_08` (M6) self-check 3/3 (W3) dan self-check setiap gladi (keempat `reset_password` 200 body generik identik). Jalur Email Account keluar: `write/user/reset_password_outgoing` (M6) self-check LULUS di setiap gladi (Guest user aktif/tidak ada/nonaktif dan Administrator 200 generik, 429 sesudah kuota); oracle vs Karat tetap "gagal di luar milestone gerbang" hanya karena langkah 1 insert Email Account D-4 S-DOC-12 (Karat tanpa Email Account, `tabEmail Queue` tidak dibuat; langkah 3-5 dan 7 PASS), sama dengan W7b |
| B8 | **checked** | Uji DB `g4fixu_update_password_pagar_s_doc_08_sebelum_commit` (D-4 sebelum commit tengah: `__Auth`, `tabSessions`, Activity Log tetap), `g4fixu_getdoc_error_log_d4_sebelum_commit_seen`, dan `g4fixu_login_pagar_activity_log_tanpa_sesi_yatim` (K-M5-75, G4B-2 b dikerjakan, bukan M6) ok di tahap `rust` R1, R2, R3. Sisi oracle `write/user/update_password_guard_s_doc_08` (M6) self-check 3/3 (W3, W5s sesudah langkah pemulihan sandi). Tabel sapuan dan ADR 0003 "Perluasan K-M5-70" memuat pagar lifecycle (handoff-g4fixu butir 3 dan 8; baris S-DOC-08, S-AUTH-14) |
| B9 | **checked** (fail-safe bertanda `deviation: DEV-58`) | Putusan U5 untuk `add_comment` (K-M5-71): `ops.rs:add_comment_author` di satu titik semua pintu `run_doc_method`; uji DB `g4fixu_add_comment_semua_pintu_dev58` dan `g4fixu_add_comment_administrator_paritas` ok di R1, R2, R3; skenario `write/timeline/add_comment_dev58` (6 langkah `deviation: DEV-58`, 1 kontrol) self-check 3/3 (W3), oracle vs Karat LULUS di W4b, R1, R2, R3 dengan opt-in `full_dbdiff: {isolate: DEV-58}` (13.5) |
| B11 | **checked** | `read/timeline/get_next` (+6 langkah G4-fix-u: `MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount` ber-`deviation: DEV-45`, 2 kontrol `user_sysmgr`) self-check 3/3 (W3) dan oracle vs Karat LULUS di W4b, R1, R2, R3; uji DB `g4fixu_get_next_ejaan_identifier_mariadb` ok di R1, R2, R3 |
| E7 | **checked** | P1 Karat menilai pemanasan (K-M5-77): baris `pemanasan (dinilai, gerbang Karat): 200 KT-0003` dan `pemanasan serentak (dinilai, gerbang Karat): ronde 1 16/16, ronde 2 16/16 2xx` di R1, R2, R3; oracle tetap `tidak dihitung` (ronde 1 12/16 di oracle, K-M5-55). Uji unit `parallel.rs` (`Plan::warmup_gated`, `judge`) ikut tahap `rust` |
| E9 | **checked** | Bentuk penjaga yang dipilih: tolak-mulai (`ci.sh midnight_guard`, exit 75 "harus diulang", tanpa waktu tunggu). Baris `penjaga:tengah-malam ok` untuk `full`, `self-check`, dan `oracle-vs-karat` di setiap gladi; proyeksi tiga run S26b di 13.9 memasukkannya (rentang tolak-mulai 23.11-23.59 WIB) |
| E10 | **S26b** (kode dan uji: checked) | `scripts/bench_summary.py selftest`: `ok` (20 Des 08.55; `mem_verdict(point, vmrss_kb, m5d_non2xx)`: M5d "ya" hanya bila `m5d_non2xx` = 0). Putusan memori M5d sungguhan butuh bench resmi M5 (`scripts/bench.sh`, release), yang hanya dijalankan S26b |
| E13 | **checked** | Kontrol negatif nyata: W4 tanpa opt-in menggagalkan segmen dbdiff penuh sesudah `add_comment_dev58` (4 tabel); hanya tiga opt-in eksplisit (DEV-54 `login_fail_cold_cache`, DEV-46 `remove_attach_non_str`, DEV-58 `add_comment_dev58`), divalidasi loader (`--check` 681 skenario valid) dan dicetak `isolasi dbdiff penuh opt-in (K-M5-73 b): 3 kali, 3 LULUS, 0 GAGAL`; `rename_fieldname` (DEV-49) dan `optimize_file` (DEV-35) tetap ikut dbdiff penuh dan lulus segmennya; segmen 104/104 dan dbdiff penuh akhir LULUS di R1, R2, R3; dbdiff skema skenario definisi/posisi kolom (K-M5-73 a) dan uji suite K-M5-73 c ikut tahap `rust` dan self-test harness W2 (22/22) |
| E14 | **checked** | Blok `oracle-cache` di setiap gladi sebelum self-check dan sebelum oracle vs Karat: `worker gunicorn sebelum siaran: pid 11 pelanggan, pid 12 pelanggan`, `clear_global_cache selesai (0,35-0,58 dtk, tanpa commit)`, sesudah jeda 3 dtk keduanya pelanggan, `LULUS` (4,1-4,4 dtk per blok); `desk/boot_*` (G4-B) LULUS di R1, R2, R3; penjaga tengah malam `ok` untuk self-check dan oracle vs Karat. Kesegaran nilai `telemetry_site_age` sesudah siaran dibuktikan G4-fix-h di OE (handoff-g4fixh butir 2) |
| E15 | **checked** | `docs/m5/ci.md` baris 371 (W1), 441, 736, 838 memakai 55 menit untuk M5 (K-M5-60); sebutan 45 menit tersisa (baris 3, 387, 573, 836) adalah riwayat anggaran gerbang M4 dan ambang cadangan O6 sebelum K-M5-60, bukan anggaran M5 |

### 13.12 E-18 untuk laporan M5 7.4 (S26b)

Oracle vs Karat R1, R2, dan R3 identik: 501 Karat 5 (`write/naming/dnr_property_setter#1`,
`write/user/change_password_outgoing#1`, `write/user/reset_password_guard_s_doc_08#1`,
`write/user/reset_password_outgoing#1`, `write/user/update_password_guard_s_doc_08#1`; semuanya M6 di luar gerbang:
insert Document Naming Rule, Email Account, atau Notification D-4 S-DOC-12), **5xx khusus Karat 0**, **5xx tiruan oracle
606 langkah di 176 skenario** (W7b 605 di 175). Berlabel `milestone: M5`: **61 langkah di 31 skenario** (W7b 60 di 30):
tabel laporan 7.4 ditambah satu baris (`auth/sign_up_disabled`, 1 langkah, #3: `sign_up` tanpa `redirect_to`, 500
tiruan; G4-fix-u K-M5-72); baris lain tidak berubah. Daftar akhir tetap diisi S26b dari tiga run penutupan.

### 13.13 Langkah akhir M5-D5 a dan penutupan jendela

W9 09.50 (13.2): pemulihan dan verifikasi bersih (verify-v5 0, counter 94 sama, berkas cocok, `reset-db --verify-only`
sama, `tabSessions` 0), `.dirty` dihapus, `oracle_window_end` 09.50. Jendela `G4-ulang-m5` 06.46-09.50 (3 jam 4 menit,
di bawah `ORACLE_WINDOW_MAX` 4 jam). Sesudahnya `/tmp/karat-oracle.lock.dirty` dan `.window` tidak ada. Oracle hidup
kembali baca-saja untuk agen lain. Redis oracle hanya disentuh lewat harness di dalam jendela (pembersih cache,
pemulihan).

### 13.14 Catatan untuk ORCH dan S26b

1. **Gladi ulang belum lulus; S26b belum boleh mulai** (K-M5-66 butir 6). Batas tiga run tugas ini habis. HEAD sesudah
   gladi ulang memuat perubahan kode, harness, dan skrip CI (`7b7fdac`, perbaikan `acceptance5.sh` di commit penutup),
   jadi gladi baru tetap wajib (K-M5-67), sesudah putusan butir 2.
2. **Putusan G4-C (ORCH).** K-M5-66 butir 4 meminta G4-C dipantau tanpa perubahan; kini penyebabnya terbukti ras
   upstream antara job `create_contact` (dari langkah 1-3 yang menulis User) dan `set_session_default_values` (13.10).
   Usulan yang tidak melonggarkan asersi apa pun, pilih satu: (a) langkah 6 skenario mendapat `db_check` ber-`settle`
   atas Contact `user_limited` (dibuat `create_contact` di kedua sisi, pola `write/user/savedocs_onload` langkah 2),
   sehingga runner menunggu antrean job oracle idle sebelum langkah 7 (`docs/difftest.md` bagian `settle`); atau (b)
   langkah 6-8 dipindah sebelum langkah 1-3. Keduanya kecil (satu berkas skenario) dan bisa dibuktikan dengan self-check
   berpemulihan dan oracle vs Karat `--repeat` di jendela berikutnya. Alternatif: menerima flake ini (2 dari 6 eksekusi
   oracle vs Karat sejak W7b) dengan risiko tiga run penutupan S26b gagal.
3. **Penjaga tick scheduler** (`7b7fdac`): skenario lain yang kelak memanggil `activate_scheduler` otomatis ikut
   dijaga; jendelanya bergantung pada skenario berikut yang me-reset (`skip_next_execution` sekarang).
4. **P4 dan skenario terakhir sebelum uji paralel**: runner tidak me-reset sesudah skenario `isolation: reset`, jadi
   skenario terakhir urutan suite (kini `write/user/update_password_guard_s_doc_08`, M6) tidak boleh meninggalkan sandi,
   sesi, atau kunci `user_limited` berubah (13.5, `a5d10a5`). Skenario baru yang jatuh di akhir urutan perlu langkah
   pemulihan serupa.
5. **Acceptance 5**: perbaikan stdin `negatif` hanya untuk perintah OE yang bisa prompt; perintah `sb exec ...
   </dev/null` lain (restore positif, migrate, backup) tidak prompt dan tidak diubah.
6. **Tanpa batas waktu tahap latar**: `ci.sh` menunggu tahap latar tanpa batas, jadi macet seperti R3 menahan run 45
   menit. Batas waktu per tahap latar (mis. `timeout` di pemanggil `acceptance5.sh`) adalah kerja kecil di skrip CI yang
   tidak dikerjakan di sini (perubahan skrip CI = gladi ulang lagi); dicatat untuk ORCH.
7. **Derau host**: container `youthful_noyce` (sisa G4-fix-j, image oracle, satu inti 100% sejak 04.53) masih hidup;
   `docker stop/kill/rm` terlarang bagi agen. Mohon dihentikan user/ORCH sebelum S26b (bench resmi sensitif beban).
8. **Laporan M5**: 13.11 (status butir review-g4 4.4, laporan 7.1), 13.12 (E-18 7.4), proyeksi 13.9 (bagian waktu CI).

### 13.15 Pembersihan (langkah 5)

- Proses: tidak ada `karat serve`/`worker`, `karat-difftest`, Playwright, atau container `karat-m5-*` milik tahap yang
  tersisa (OE `karat-m5-ci-oe-*` R3 dan `karat-m5-g4-*` A5 dibersihkan skripnya sendiri); port 19540/19545/19797/19897
  bebas.
- DB `karat_m5g40`, `karat_m5g40_pristine` dan user `karat_m5g40@'%'` dihapus (`karat_m5g40_a5{k,o,b}` sudah dihapus
  `acceptance5.sh`); tidak ada DB `karat_m5g4*`, `karat_m5r*`, `karat_m5v*` lain. `var/sites-karat_m5g40` dihapus (tanpa
  symlink). Redis Karat `karat_m5g40|*` 10 kunci dihapus (prefix `_a5*` 0). Kunci berkas
  `target/locks/pristine-karat_m5g4{0,2,3}_pristine.lock` (tidak dipegang proses) dihapus. Tidak ada worktree
  `target/wt-*`.
- Disk sesudah pembersihan: `/` 11 GB bebas (90%), `/home` 39 GB bebas (69%). Tidak ada artefak besar di `/`; scratch
  `m5-g4/ulang` 2,8 MB.
- Tidak disentuh (milik pihak lain, 13.3): scratch `m5-g4-fix-j`, `/mnt/01DBBA1D2B3C1F60/karat-g4fixu-target`,
  `karat-review-g4-{A,B,C,D}`, container `youthful_noyce`.

## 14. Gladi ulang ke-2 (gelombang 5b)

Agen gerbang G4 (gladi ulang ke-2, K-M5-66 butir 6, K-M5-82 a, K-M5-89 a; commit `-s G4`, baris owners `G4 *`),
20 Desember 2026, mulai 13.44 WIB, satu-satunya agen yang berjalan. Port 19540 (proses kedua 19545; OE
`SANDBOX_STAGE=g4` 19797/19897/19997), DB `karat_m5g40`. Acuan: K-M5-60, K-M5-66..K-M5-89
([decisions.md](decisions.md)), [review-g4.md](review-g4.md) bagian 4.4 dan 6, bagian "Gelombang 5b" handoff lajur
([handoff-g4fixh.md](handoff-g4fixh.md), [handoff-g4fixu.md](handoff-g4fixu.md), [handoff-g4fixj.md](handoff-g4fixj.md)),
dan bagian 13 dokumen ini (gladi ulang pertama). Skrip dan log di scratch `m5-g4/ulang2/`. Selama `ci.sh full` berjalan
bagian ini ditulis di scratch dan di-commit sesudah run (pelajaran W7, bagian 10 butir 14). Paling banyak tiga run gladi
(K-M5-82 a).

### 14.1 Progres

| Langkah | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim, disk | selesai 13.46 (14.3) | `bfac486` |
| (1) `make check`, `KARAT_STUB_GATE=M5 stub_registry`, `commit-own-test`, self-test harness `--repeat 2`, handoff lajur 5b | selesai 13.52 di luar jendela (14.4); self-test harness di jendela (W2) | `45f6c0f` |
| (2) Jendela: pemulihan pembuka, skenario gelombang 5b (self-check berpemulihan, oracle vs Karat `--repeat` >= 3), gladi resik `ci.sh full` | selesai 14.49: W1-W4b, **R1 LULUS** 2.915 dtk (`20261220T070046Z`, HEAD `45f6c0f`, kode `e5b9377`); satu run gladi dipakai | `45f6c0f`, `cff51ec` |
| (3) Langkah akhir M5-D5 a, `oracle_window_end` | selesai 14.52 (W9, W10) | `cff51ec` |
| (4) Bagian 14 lengkap (history, rincian, selisih, isolasi, pembersih cache, penjaga, proyeksi, syarat lanjut, review-g4 4.4 dan bagian 6, E-18) | selesai 15.10 (14.5-14.14); run tambahan acceptance 3 x2 dan 5 x1 di luar jendela 14.54-15.06 | commit ini |
| (5) Pembersihan | selesai 15.08 (14.15) | commit ini |

### 14.2 Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d).

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G4-ulang2-m5`, pemulihan dan verifikasi pembuka | 13.52 | 13.53 | `oracle_window_begin G4-ulang2-m5` (pid penahan 92239, `ORACLE_WINDOW_MAX` 14400, `.dirty` ditulis, `prev=` kosong). Sebelum pemulihan `tabSessions` 0; jejak `last_active`/`last_ip` (`10.0.2.1`) pada `user_limited` (10.46) dan `user_sysmgr` (10.15), dari verifikator P yang membaca oracle hidup (review-g4 6.6; K-M5-81), Administrator kosong. `restore_oracle` 2,0 dtk (`reset-db` 1 DML 0,79 dtk; pristine pribadi `karat_m5g40_pristine` sudah dibangun di langkah 1), verify-v5 `JUMLAH BEDA 0`, counter 94 entri sama dengan pristine (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, pristine cocok `pristine-v5.sums`, `reset-db --verify-only` sama (checksum dan sidik skema), `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 13.53 | 13.53 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: **22/22**, 94 PASS, 0 FAIL, 0 DEV, 80 dtk; pembersih cache oracle `LULUS` (`pid 11 pelanggan, pid 12 pelanggan` sebelum dan sesudah jeda 3 dtk, `clear_global_cache` 0,63 dtk tanpa commit); penjaga tick 0 kali |
| W3 Gerbang flake skenario baru/berubah gelombang 5b (self-check berpemulihan `--repeat 3`) | 13.53 | 13.54 | `write/user/self_settings` (berubah, G4-fix-h K-M5-82 b) dan `write/user/save_side_writes_guard_s_doc_08` (M6 baru, G4-fix-u K-M5-84) `--milestone M5 --repeat 3`: **6/6**, 102 PASS, 0 FAIL, 0 DEV, 71 dtk; tunggu antrean job 30 kali 31,4 dtk (termasuk `settle` langkah 6 `self_settings`); pembersih cache LULUS |
| W4a Oracle vs Karat (19540, `karat_m5g40`, `DIFFTEST_FULL_DBDIFF=1`) kedua skenario W3 `--repeat 5` | 13.55 | 13.56 | exit 1 hanya oleh artefak `--repeat`: `self_settings` **5/5 LULUS**; `save_side_writes_guard_s_doc_08` 5/5 "gagal di luar milestone gerbang" (langkah 2-4 insert Notification D-4 S-DOC-12, 501 Karat 3 per putaran, diharapkan handoff-g4fixu); satu segmen dbdiff penuh GAGAL 8 tabel = segmen sebelum reset `self_settings` putaran 5 yang memuat residu skenario M6 putaran 4 (`suite.rs:drive`: dalam satu putaran skenario bergerbang lebih dulu, tetapi residu putaran sebelumnya ikut segmen putaran terakhir; di `ci.sh full` tanpa `--repeat` skenario M6 berjalan sesudah semua skenario bergerbang dan tidak masuk segmen mana pun). Dbdiff penuh akhir LULUS |
| W4a1 Ulang W4a hanya `self_settings` `--repeat 5` | 13.56 | 13.57 | **5/5 LULUS** (65 PASS), segmen 1/1 dan dbdiff penuh akhir LULUS, 35 dtk; tunggu antrean job 16 kali 8,6 dtk. Bersama W4a: `self_settings` oracle vs Karat **10/10** (tanda G4-C lama tidak muncul) |
| W4b Oracle vs Karat subset regresi gelombang 5b (81 skenario: `write/user/*`, `write/auth/*`, `write/validate/*`, `write/www/*`, `write/website_settings/*`, `desk/boot_*`, `desk/savedocs*`, skenario `cint`/4301/`get_single_value`), `DIFFTEST_FULL_DBDIFF=1` | 13.57 | 14.00 | **LULUS** (exit 0) 182 dtk: 76 lulus, 0 gagal, 5 M6 di luar gerbang (`change_password_outgoing`, `reset_password_outgoing`, `reset_password_guard_s_doc_08`, `update_password_guard_s_doc_08`, `save_side_writes_guard_s_doc_08`; D-4 S-DOC-12 diharapkan); 750 PASS, 14 FAIL (semuanya di lima skenario M6), 1 DEV; segmen dbdiff penuh 23/23 LULUS, isolasi opt-in 1/1 (DEV-54), dbdiff penuh akhir LULUS; H5 7 baris di 5 skenario M6; 501 Karat 7, 5xx khusus Karat 0, tiruan oracle 101; penjaga tick 0 kali |
| R1 Gladi resik `KARAT_MILESTONE=M5 scripts/heavy.sh scripts/ci.sh full` (HEAD `45f6c0f`, kode = `e5b9377`) | 14.00 | 14.49 | `20261220T070046Z` **LULUS** 2.915 dtk (48,6 menit, sisa 385 dtk terhadap 3.300 dtk, K-M5-60); rincian 14.5. Beban host di awal: load average 1,26/1,67/1,59, `MemAvailable` ±9,1 GB, swap terpakai ±9,6 GB, `docker ps` hanya oracle hidup, `karat-redis`, dan layanan produksi (Postiz, Temporal, n8n); `youthful_noyce` tidak ada |
| W9 Langkah akhir M5-D5 a (pemulihan dan verifikasi) | 14.52 | 14.52 | `.dirty` ditulis ulang (`oracle-final` R1 sudah menghapusnya), `tabSessions` 0 sebelum; `last_active`/`last_ip` ketiga user kosong; `restore_oracle` 1,7 dtk (`reset-db` 0 DML: oracle sudah pristine sesudah `oracle-final` R1), verify-v5 `JUMLAH BEDA 0`, counter 94 entri sama (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, pristine cocok manifest, `reset-db --verify-only` sama, `tabSessions` 0 sesudah; `.dirty` dihapus (`oracle_dirty_clear`) |
| W10 Tutup jendela | 14.52 | 14.52 | `oracle_window_end` (pid penahan 92239 berakhir); tidak ada `/tmp/karat-oracle.lock.dirty`, `.window`, atau `.window.hold`. Lama jendela 1 jam 0 menit (batas 4 jam) |

### 14.3 Pemeriksaan awal (langkah 0)

- 13.44: `git status --short` kosong di HEAD `e5b9377` (lajur gelombang 5b G4-fix-u `8b7f3f0`, G4-fix-h `bc38873`,
  G4-fix-j `e5b9377` selesai); tidak ada proses tahap (`karat serve`/`worker`, Playwright, `karat-difftest`,
  cargo/rustc); tidak ada `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot `res-lock` bebas (`MemAvailable` ±10,2
  GB, swap terpakai ±10,3 GB); hanya worktree utama; tidak ada DB/user `karat_m5*` dan kunci Redis Karat `karat_m5*`.
- Container `youthful_noyce` tidak ada lagi di `docker ps` (dihentikan sesudah gladi ulang pertama, K-M5-82 i); hanya
  container oracle hidup, `karat-redis`, dan layanan produksi. Beban 13.45: load average 1,85/1,34/1,58.
- Disk: `/` 11 GB bebas (90%), `/home` 36 GB bebas (72%), `/mnt` 169 GB bebas; prune awal tidak diperlukan (`/home` >=
  30 GB; `target/debug` 40 GB, hangat untuk HEAD lajur G4-fix-j).
- Sisa milik lajur gelombang 5b yang `rm -rf`-nya ditolak di sesi lajur: `var/sites-karat_m5g42` (60 KB) dan
  `var/sites-karat_m5r62` (816 KB), tanpa symlink; dibersihkan di langkah 5 (wewenang atas `karat_m5g4*`/`karat_m5r*`).

### 14.4 Langkah 1 (di luar jendela, HEAD `bfac486`; kode = `e5b9377`)

- `scripts/heavy.sh make check` 13.47-13.48: rc 0, 67 dtk (target hangat dari pemeriksaan akhir lajur G4-fix-j, tanpa
  kompilasi); fmt, clippy `-D warnings`, `cargo test --workspace` **2.069 lulus, 0 gagal, 4 diabaikan** (117 biner uji).
  Uji DB tanpa `KARAT_TEST_SITES` dilewati oleh rancangan (dijalankan sungguhan di tahap `rust`/`rust-db` gladi).
- `KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test stub_registry`: **15 lulus, 0 gagal**; gerbang M4
  juga 15/15.
- `scripts/heavy.sh cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- `scripts/commit-own-test.sh`: **869 lulus, 0 gagal** (34 dtk). `ci-stats.py --self-test` 0 gagal; `bench_summary.py
  selftest` ok.
- Persiapan Karat-saja sebelum jendela: `ensure_pristine_db karat_m5g40_pristine` 36 dtk (cocok
  `fixtures/pristine-v5.sums`); `KARAT_DB=karat_m5g40 KARAT_SITES_DIR=var/sites-karat_m5g40 scripts/karat-env.sh` 33
  dtk (6 berkas site).
- Handoff lajur gelombang 5b dibaca: G4-fix-h (skenario berubah `write/user/self_settings` langkah 6 `db_check`
  ber-`settle` Contact; batas waktu tahap latar dan baris `tidak-sah` override pembersih cache; `bench.sh`/
  `bench_summary.py` `m5d_cycles`; perkiraan +4 dtk per run), G4-fix-u (skenario M6 baru
  `write/user/save_side_writes_guard_s_doc_08`, `isolation: reset`, user uji `k84-sw`; biner uji DB baru
  `g4fixu_user_save_side_writes_db`; perkiraan `rust` +40 dtk, difftest +25 dtk), G4-fix-j (tanpa skenario baru atau
  berubah; korpus regex 71.467 baris di uji lib karat-desk, uji DB `g4fixj_single_int_db`; perkiraan +5 dtk). Perkiraan
  gabungan ±+75 dtk terhadap R1 2.713 dtk, ditambah kompilasi profil `test` dan `ciopt` di run pertama sesudah
  perubahan kode Rust (R3: +±145 dtk di tahap `rust`).
- Proyeksi penjaga tengah malam 13.52: `ci-stats.py tengah-malam --bagian full`: `ok` (self-check 13.52-14.28, oracle
  vs Karat 14.15-14.44 WIB; p95 5 run full, margin 300 dtk).

### 14.5 Gladi resik: baris `history.tsv` dan rincian per tahap

**Status: LULUS dengan satu run gladi** (batas tiga run, K-M5-82 a). Baris `target/ci/history.tsv`:

```text
20261220T070046Z	45f6c0f	total	ok	2915s
```

`45f6c0f` adalah HEAD kode akhir: commit sesudah `e5b9377` (lajur G4-fix-j terakhir) sampai `45f6c0f` hanya
menyentuh `docs/m5/handoff-wave4.md`, dan commit sesudah run ini juga hanya dokumen (K-M5-67: commit `docs/` saja tidak
memaksa gladi diulang). Tidak ada commit selama run; run dimulai dari tree bersih di dalam jendela `G4-ulang2-m5`,
lingkungan CI biasa (`scratch ulang2/ci-run.sh`: tanpa `DIFFTEST_PRISTINE_DB`/`KARAT_DB_MAX_CONNECTIONS` tahap,
`KARAT_MILESTONE=M5`, `DIFFTEST_ORACLE_CACHE_CLEAR` tidak diisi), lewat `scripts/heavy.sh`.

| Tahap / bagian | R1 ke-2 `20261220T070046Z` (`45f6c0f`) | R1 gladi ulang pertama `20261219T235716Z` (`bd652b4`) | W7b `20261219T163102Z` |
| --- | --- | --- | --- |
| `oracle` | ok 8 | ok 8 | ok 7 |
| `rust` ‖ `e2e-oracle` | ok 378 (tanpa kompilasi: target hangat dari `make check` langkah 1) ‖ latar 325 | ok 339 ‖ latar 315 | ok 317 ‖ latar 314 |
| `rust`: uji, registri, dokumen | `cargo test` 2.045 lulus, 0 gagal, 4 diabaikan (uji berat ditunda ke `rust-db`); uji DB baru gelombang 5b berjalan sungguhan (`g4fixu_user_save_side_writes_db` 3 uji 26,8 dtk, `g4fixj_single_int_db` 2, `g4fixj_cint_check`); `check-m5-docs` mode draf LULUS (66 baris, 10 pengecualian aktif, DEV-1..58, "gerbang M5 0 bertoken <= M5 dan 0 aturan 7b", 69 isian S26b, 0 peringatan); `check-m4-docs` final LULUS; `stub_registry` M5 15/15; `oracle_methods` 5/5; `ci-parallel-test` 260/0; `ci-e2e-report-test` 105/0 | `check-m5-docs` draf LULUS, `stub_registry` 15/15, `oracle_methods` 5/5 | `check-m5-docs` kerangka |
| acceptance oracle 1/2/4 | ok, p50 13/22/139 ms, maks 13/63/796 ms (acceptance 3 oracle: 3 test, 2 dilewati oleh rancangan) | ok, p50 14/20/147 ms | ok, p50 16/30/129 ms |
| `audit` | ok 4 | ok 3 | ok 2 |
| `difftest` ‖ `e2e-karat` ‖ `backup-rt` ‖ `rust-db` | ok 2.524 ‖ latar 394 ‖ latar 353 ‖ latar 338 | ok 2.361 ‖ 399 ‖ 356 ‖ 303 | GAGAL 2.365 ‖ 331 ‖ 308 ‖ 285 |
| batas waktu tahap latar (K-M5-82 c) | empat baris layar `ci: batas waktu <tahap>`: `e2e-oracle` 674, `e2e-karat` 798, `backup-rt` 712, `rust-db` 656 dtk (p95 x2 dari 8/5/4/5 sampel `latar:<tahap>` ok gerbang M5); tidak ada yang menembak (baris `latar:<tahap> ok`, tanpa `GAGAL batas-waktu`); tidak ada baris `pembersih:oracle-cache override` | belum ada | belum ada |
| `difftest:self-check` | ok 1.529 (682/682, 6.920 PASS, 0 FAIL; offset 392-1.921) | ok 1.435 (681/681) | ok 1.401 (675/675) |
| rincian self-check | reset 224 kali 188,4 dtk; tunggu job 649 kali 350,6 dtk (memo 217); property 6,5; penjaga tick 1 kali 8,6 dtk; 5xx tiruan oracle 608 | reset 222 kali 192,4; tunggu job 643 kali 332,2; property 6,1 | reset 212 kali 173,2; tunggu job 625 kali 332,3 |
| `difftest:oracle-vs-karat` | ok 970 (676 lulus, 0 gagal, 6 M6 di luar gerbang; 6.981 PASS, 18 FAIL, 88 DEV; offset 1.921-2.891) | ok 903 (676 lulus, 5 M6) | GAGAL 940 (669 lulus, 4 gagal) |
| rincian oracle vs Karat (W7) | reset 230 kali 75,0 dtk; `END_PAUSE` 4,2; penghalang log O5 682 kali 4,3 dtk, 0 gagal; dbdiff penuh 55,0; isolasi 3 kali 2,8 dtk; property 8,4; tunggu job 504 kali 225,4 (memo 315); 7.812 langkah serentak; penjaga tick 0 kali | reset 228 kali 71,8; O5 681 kali 3,7; dbdiff penuh 50,7; isolasi 3 kali 2,6; tunggu job 501 kali 214,4 | reset 212 kali 66,9; dbdiff penuh 54,7; tunggu job 489 kali 218,9 |
| dbdiff penuh | 105 titik (104 segmen + akhir), semua LULUS | 105/105 LULUS | 3 segmen GAGAL (G4-A) |
| `ciopt` | build dingin 654 dtk di latar (kode berubah sejak stamp `7b7fdac`), tunggu 0 | dingin 639 dtk, tunggu 0 | hangat 1 |
| P1-P4 oracle dan Karat | ok semua di kedua target; P1 Karat `pemanasan (dinilai, gerbang Karat): 200 KT-0003`, `pemanasan serentak (dinilai, gerbang Karat): ronde 1 16/16, ronde 2 16/16 2xx` | P4 GAGAL kedua target (diperbaiki `a5d10a5`) | ok semua |
| roundtrip, `d4-log`, 5xx | roundtrip ok 20; `d4-log` tegas 8 baris di 6 skenario M6; 501=8, khusus Karat 0, tiruan 606 | ok 19; 5 baris; 501=5, 0, 606 | ok 20; 2 baris; 501=2, 0, 605 |
| `oracle-final` | ok 4 (`.dirty` dihapus) | ok 4 | ok 4 |
| acceptance 3 / 5 (latar) | ok I0 9,5 dtk, 12 slot grid 12 dieksekusi, enqueue 17 = SJL 17, `percobaan 1` / ok 319 dtk (dua arah, 344 tabel, negatif 3x2) | ok I0 10,0 / ok 323 | ok I0 9,5 / ok 274 |
| acceptance Karat 1-4, H9 | ok, p50 111/23/-/153 ms, maks 111/122/-/280 ms; `e2e-karat:h9 tegas 0 isu` | ok; H9 0 isu | ok; H9 0 isu |
| E2E | oracle 33 lulus + 2 dilewati oleh rancangan (5,3 menit); Karat 35 lulus (6,5 menit) | sama | sama |
| penjaga tengah malam | `ok` full, self-check, oracle-vs-karat | `ok` ketiganya | belum ada |
| total | **ok 2.915** | ok 2.713 | GAGAL 2.693 |

Enam skenario di luar gerbang (semuanya `milestone: M6`, insert Document Naming Rule, Email Account, atau Notification
D-4 S-DOC-12 di sisi Karat, diharapkan handoff lajur): `write/naming/dnr_property_setter`,
`write/user/change_password_outgoing`, `write/user/reset_password_guard_s_doc_08`, `write/user/reset_password_outgoing`,
`write/user/save_side_writes_guard_s_doc_08` (baru, langkah 2-4), dan `write/user/update_password_guard_s_doc_08`.
Skenario M6 itu berjalan sesudah semua skenario bergerbang (`suite.rs:gating_first`), jadi tidak masuk segmen dbdiff
penuh mana pun. `write/user/self_settings` (G4-C) lulus di self-check dan oracle vs Karat (langkah 6-8 PASS).

**Run tambahan acceptance (Karat-saja, di luar jendela, HEAD `cff51ec`, kode sama).** Supaya syarat "acceptance 3
tiga kali" dan "acceptance 5 dua kali" terbukti untuk kode akhir (bukan hanya warisan G4 dan gladi ulang pertama):

```text
20261220T075414Z	cff51ec	acceptance:3	ok I0 pengalihan 9,7 dtk, ... 12 slot grid: 12 dieksekusi ...; enqueue 16, SJL 16; percobaan 1
20261220T075414Z	cff51ec	acceptance:5	ok 209 dtk, dua arah, 344 tabel, negatif 3x2
20261220T075414Z	cff51ec	total	ok	425s
20261220T080247Z	cff51ec	acceptance:3	ok I0 pengalihan 9,2 dtk, ... 13 slot grid: 13 dieksekusi ...; enqueue 17, SJL 17; percobaan 1
20261220T080247Z	cff51ec	total	ok	186s
```

(`KARAT_MILESTONE=M5 scripts/heavy.sh scripts/ci.sh rust-db backup-rt`, lalu `... ci.sh rust-db`; `rust-db` 186 dtk,
`backup-rt` 239 dtk.)

### 14.6 Selisih terhadap W7b dan gladi ulang pertama

- Total R1 ke-2 2.915 dtk: +222 dtk terhadap W7b (2.693) dan +202 dtk terhadap R1 gladi ulang pertama (2.713).
  Perkiraan lajur gelombang 5b hanya ±+75 dtk (G4-fix-h ±4, G4-fix-u ±65, G4-fix-j ±5; 14.4).
- Tahap `rust` +39 dtk (378 vs 339) tanpa kompilasi: biner uji DB baru `g4fixu_user_save_side_writes_db` 26,8 dtk dan
  uji lib karat-desk dengan korpus regex 71.467 baris (288 uji, 34,0 dtk). Sesuai perkiraan G4-fix-u (+40 dtk).
- Self-check +94 dtk (1.529 vs 1.435): jumlah badan skenario 1.419,5 -> 1.513,3 dtk. `write/user` +24,5 (skenario baru
  `save_side_writes_guard_s_doc_08` ±13 dtk dan `settle` langkah 6 `self_settings`), `write/customize` +14,5,
  `write/jobs` +11,1 (penjaga tick 8,6 dtk sebelum `scheduled_job_type_stop`); sisanya tersebar +3-7% di hampir semua
  direktori; tunggu job +18,4 dtk; reset -4,0 dtk. Kedua run sama-sama membangun `ciopt` dingin di latar selama
  self-check (654 vs 639 dtk), jadi itu bukan pembeda.
- Oracle vs Karat +67 dtk (970 vs 903): badan 827,5 -> 887,9 dtk; `write/user` +9,2 (skenario baru ±6,6 dtk),
  sisanya tersebar ±+5%; dbdiff penuh 55,0 vs 50,7 dtk dengan 104 segmen di keduanya.
- Sisa ±+120 dtk di luar perkiraan lajur adalah perlambatan merata ±5-7% di sisi difftest yang tidak teratribusi ke
  skenario tertentu (beban host bersama layanan produksi; load average awal 1,26; swap terpakai ±9,6 GB; container
  `youthful_noyce` sudah tidak ada). Dicatat untuk proyeksi S26b (14.8).
- Tahap latar (`e2e-karat` 394, `backup-rt` 353, `rust-db` 338 dtk) selesai jauh sebelum `difftest`; batas waktunya
  (656-798 dtk) tidak tersentuh.

### 14.7 Isolasi opt-in, pembersih cache oracle, penjaga tengah malam, penjaga tick, batas waktu tahap latar

- **Isolasi opt-in dbdiff penuh (K-M5-73 b):** R1 tepat tiga kali, 2,8 dtk, ketiganya LULUS:
  `write/auth/login_fail_cold_cache` (DEV-54), `write/file/remove_attach_non_str` (DEV-46),
  `write/timeline/add_comment_dev58` (DEV-58). W4b 1 kali (DEV-54, subset). Self-check: 0 (dbdiff penuh tidak berjalan
  di self-check). Kontrol bahwa dbdiff penuh tetap melihat residu: W4a (segmen sesudah residu skenario M6 putaran
  sebelumnya GAGAL 8 tabel, 14.2).
- **Pembersih cache oracle (K-M5-74):** dua blok di R1, keduanya `LULUS` dengan `worker gunicorn sebelum siaran: pid 11
  pelanggan, pid 12 pelanggan` dan sesudah jeda 3 dtk sama: sebelum self-check `clear_global_cache` 0,48 dtk (blok 4,4
  dtk), sebelum oracle vs Karat 0,37 dtk (blok 4,1 dtk); subset jendela W2 0,63, W3 0,36, W4b 0,35 dtk, semuanya
  LULUS. `desk/boot_fixture_v4_misc`, `boot_user_limited`, `boot_user_perm` (G4-B) lulus di self-check dan oracle vs
  Karat R1 dan di W4b.
- **Penjaga tengah malam (tolak-mulai, K-M5-74):** baris `penjaga:tengah-malam ok` untuk `full` (proyeksi self-check
  14.01-14.37, oracle vs Karat 14.24-14.53 WIB), `self-check` (14.07-14.36), dan `oracle-vs-karat` (14.32-14.53); p95 5
  run full, margin 300 dtk; tanpa override `KARAT_CI_MIDNIGHT_GUARD=off`.
- **Penjaga tick scheduler (`7b7fdac`):** self-check 1 kali 8,6 dtk (sebelum `write/jobs/scheduled_job_type_stop`),
  oracle vs Karat 0 kali; `scheduled_job_type_stop` lulus di keduanya.
- **Batas waktu tahap latar (K-M5-82 c, pertama kali di `ci.sh full` nyata):** empat baris batas tercetak (14.5);
  penjaga berhenti begitu tahapnya selesai; baris `latar:e2e-oracle ok 325s`, `latar:e2e-karat ok 394s`,
  `latar:backup-rt ok 353s`, `latar:rust-db ok 338s`; tidak ada `GAGAL batas-waktu`. Run gerbang tidak mengisi
  `DIFFTEST_ORACLE_CACHE_CLEAR=0` (tidak ada baris `pembersih:oracle-cache override`, total `ok`, bukan `tidak-sah`).

### 14.8 Proyeksi tiga run penutupan S26b

- Terukur di HEAD kode akhir: 2.915 dtk (dengan `ciopt` dingin 654 dtk di latar selama self-check; tahap `rust` tanpa
  kompilasi). Gladi ulang pertama: 2.697-2.713 dtk (run tanpa macet).
- Run S26b hanya mengubah dokumen (commit stempel) bila tidak ada perbaikan kode: `ciopt` hangat (W7b: 1 dtk) dan tahap
  `rust` tanpa kompilasi. Perkiraan wajar per run **±2.850-2.950 dtk** (47,5-49 menit). Terburuk terukur: 2.915 +
  penjaga tick terburuk 76 dtk (harapan ±3 dtk) = ±2.990 dtk, sisa ±310 dtk (±9%) terhadap 3.300 dtk (K-M5-60,
  dinilai terhadap run terlama dari tiga). Margin menyempit dibanding gladi ulang pertama (sisa 587 dtk); perlambatan
  merata ±5-7% di 14.6 adalah risiko utama bila beban host naik.
- Bila S26b mengubah kode Rust, run pertama sesudahnya membayar kompilasi profil `test` di tahap `rust` (R3 gladi ulang
  pertama: +±145 dtk) dan `ciopt` dingin; proyeksi run itu ±3.050-3.150 dtk.
- Penjaga tengah malam: dengan p95 6 run full yang kini memuat run 2.915 dtk (`ci-stats.py tengah-malam --bagian full
  --now <epoch>` sesudah R1), mulai 23.06 WIB masih `ok` (oracle vs Karat berakhir 23.59.11), 23.08 sampai 23.59
  `harus diulang`, 00.00 `ok` lagi; jadi rentang tolak-mulai ±23.07-23.59 WIB (dihitung ulang setiap run dari
  `history.tsv`). Tiga run berturut-turut (±50 menit per run termasuk jeda) yang selesai sebelum tengah malam harus
  dimulai paling lambat ±21.25 WIB (run ketiga mulai ±23.05), atau mulai sesudah 00.00 WIB.
- Batas waktu tahap latar sekarang memotong macet seperti R3 gladi ulang pertama (`backup-rt` dimatikan sesudah ±712
  dtk), jadi macet tahap latar menggagalkan run tanpa menahannya 45 menit.

### 14.9 Syarat lanjut G4 (bagian 2 dan 13.10) dan butir K-M5-66/K-M5-82, satu per satu

| Syarat (plan 3.3 baris G4; K-M5-60, K-M5-66, K-M5-67, K-M5-82) | Hasil gladi ulang ke-2 |
| --- | --- |
| Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` lulus <= 55 menit, tahap `rust` lulus termasuk `check-m5-docs.sh` | **Lulus.** R1 `20261220T070046Z` 2.915 dtk (48,6 menit) untuk HEAD kode akhir (`45f6c0f`, kode `e5b9377`); aturan 1-9 dan 7b, H5 (`d4-log` tegas 8 baris, semuanya M6), H9 (`e2e-karat:h9 tegas 0 isu`), spec `@M5` tegas (E2E oracle 33 + 2 dilewati oleh rancangan, Karat 35), `backup-rt` ok, acceptance 3 ok. Tahap `rust` lulus termasuk `check-m5-docs` mode draf LULUS dan `check-m4-docs` final |
| Registri tanpa token <= M5 | **Lulus.** `KARAT_STUB_GATE=M5 stub_registry` 15/15 (langkah 1 dan tahap `rust` R1; gerbang M4 juga 15/15); `check-m5-docs`: 66 baris, 10 pengecualian aktif, 0 bertoken <= M5, 0 aturan 7b |
| Daftar 5xx tiruan M5 (E-18) lengkap | **Lulus** (14.12): 606 langkah di 176 skenario; berlabel M5 61 langkah di 31 skenario, identik dengan gladi ulang pertama; 501 Karat 8 (semuanya M6 di luar gerbang), 5xx khusus Karat 0 |
| Audit method hijau | **Lulus.** `oracle_methods` 5/5 di tahap `rust` R1; gelombang 5b tidak menambah spec `@M5` |
| Gerbang flake (M5-D3) | **Lulus.** Skenario baru/berubah gelombang 5b: self-check berpemulihan W3 3/3 masing-masing; `write/user/self_settings` oracle vs Karat 10/10 (W4a 5 + W4a1 5) ditambah R1; self-test harness W2 22/22. Tidak ada skenario baru di G4-fix-j |
| Acceptance 3 tiga kali dengan I0 terbukti | **Lulus** untuk kode akhir: R1 `rust-db` I0 9,5 dtk (12 slot, enqueue 17 = SJL 17), run tambahan `20261220T075414Z` I0 9,7 dtk (12 slot, 16 = 16), `20261220T080247Z` I0 9,2 dtk (13 slot, 17 = 17); semuanya `percobaan 1` |
| Acceptance 5 dua kali | **Lulus** untuk kode akhir: R1 `backup-rt` 319 dtk dan `20261220T075414Z` 209 dtk (dua arah, 344 tabel, negatif 3x2) |
| K-M5-66 (2)/K-M5-73: G4-A | **Selesai.** Dbdiff penuh 105/105 LULUS dengan tepat tiga isolasi opt-in (14.7); `rename_fieldname` (DEV-49) tidak diisolasi dan lulus segmennya |
| K-M5-66 (3)/K-M5-74: G4-B | **Selesai.** `desk/boot_*` lulus; pembersih cache LULUS di setiap blok; penjaga tengah malam `ok` (14.7) |
| K-M5-66 (4)/K-M5-82 b: G4-C | **Selesai.** `write/user/self_settings` dengan `settle` Contact lulus self-check W3 3/3, oracle vs Karat 10/10 di jendela, dan R1 self-check serta oracle vs Karat; tanda G4-C lama (langkah 8 `kt-simple-seed-2` vs `kt-simple-seed-1`) tidak muncul, jadi bukti log worker oracle tidak perlu dikumpulkan |
| K-M5-66 (5): `login_lockout` langkah 20 | **Lulus** di W4b (subset) dan R1 |
| K-M5-82 c: batas waktu tahap latar, run tidak sah override pembersih | **Selesai.** Berjalan pertama kali di `ci.sh full` nyata tanpa menembak; tidak ada override (14.7) |
| K-M5-84..K-M5-88 (temuan verifikasi gelombang 5) | **Diperiksa ulang** (14.11) |

### 14.10 Butir unchecked review-g4 4.4 (diperiksa ulang sesudah gelombang 5b)

Untuk laporan M5 7.1. Memperbarui 13.11; "checked" berarti diperiksa ulang agen gladi ulang ke-2 dengan bukti di HEAD
kode akhir.

| Butir | Status | Bukti gladi ulang ke-2 |
| --- | --- | --- |
| B6 | **checked** (sisi Karat dan oracle); jalur Email Account keluar Karat tetap D-4 M6 | Uji DB `g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08` dan `g3fixu_reset_password_tanpa_enumerasi` ok di tahap `rust` R1 (DB sungguhan). Sisi oracle: `write/user/reset_password_guard_s_doc_08` dan `reset_password_outgoing` (M6) lulus self-check R1; oracle vs Karat keduanya "gagal di luar milestone gerbang" hanya oleh langkah 1 (insert Notification atau Email Account D-4 S-DOC-12), sama dengan 13.11 |
| B8 (diperluas K-M5-84: VP-1, VP-2, VP-SK-1) | **checked** | Uji DB `g4fixu_user_save_side_writes_db` berjalan sungguhan di tahap `rust` R1 (3 uji, 26,8 dtk): `g4fixu_simpan_user_tulisan_sampingan_sebelum_commit` (T1 `logout_user`, T2 `_update_password`/`clear_sessions`, T3 `user_type` berubah, T4 endpoint `update_password` jalur `old_password` dan `key` termasuk pemakaian ulang kunci, x Notification atas DocShare/Notification Settings/Version/File, Webhook, Server Script), `g4fixu_savedocs_user_docinfo_d4_sebelum_commit`, `g4fixu_simpan_user_tanpa_konfigurasi_tetap_berhasil` (kontrol 200); `g4fixu_update_password_pagar_s_doc_08_sebelum_commit`, `g4fixu_getdoc_error_log_d4_sebelum_commit_seen`, `g4fixu_login_pagar_activity_log_tanpa_sesi_yatim` ok. Sisi oracle: `write/user/save_side_writes_guard_s_doc_08` (M6) self-check W3 3/3 dan R1 (T1-T4 200 dengan Notification aktif, pemakaian ulang kunci 410); oracle vs Karat W4a 5/5, W4b, dan R1 tepat langkah 2-4 501 (insert Notification D-4 S-DOC-12), langkah lain PASS. ADR 0003 "Perluasan K-M5-70" memuat butir "Jalur simpan User (K-M5-84)" T1-T4 (`docs/adr/0003-stub-m1-melewati-m4.md` baris 279), dan baris S-DOC-08 `docs/stubs.md` memuat kalimat gelombang 5b |
| B9 | **checked** (fail-safe bertanda `deviation: DEV-58`) | Uji DB `g4fixu_add_comment_semua_pintu_dev58` dan `g4fixu_add_comment_administrator_paritas` ok di R1; `write/timeline/add_comment_dev58` lulus self-check dan oracle vs Karat R1 dengan opt-in `full_dbdiff: {isolate: DEV-58}` (isolasi LULUS) |
| B11 | **checked** | `read/timeline/get_next` (langkah `deviation: DEV-45`) lulus self-check dan oracle vs Karat R1; uji DB `g4fixu_get_next_ejaan_identifier_mariadb` ok di R1 |
| E7 | **checked** | P1 Karat menilai pemanasan di R1: `pemanasan (dinilai, gerbang Karat): 200 KT-0003` dan `pemanasan serentak (dinilai, gerbang Karat): ronde 1 16/16, ronde 2 16/16 2xx`; oracle tetap `tidak dihitung` |
| E9 | **checked** | Bentuk tolak-mulai; baris `penjaga:tengah-malam ok` untuk `full`, `self-check`, dan `oracle-vs-karat` di R1; proyeksi S26b di 14.8 memasukkannya (rentang tolak-mulai ±23.07-23.59 WIB) |
| E10 | **S26b** (kode dan uji: checked, termasuk K-M5-88) | `bench_summary.py selftest` ok (13.47); data satu siklus verifikator W (`m5-verify-g5/W/m5d`, `env.txt` dengan `m5d_cycles: 1` di baris gabungan) kini diberi putusan M5d `TIDAK (siklus M5d tidak sah: 1 siklus, definisi M5d 50 siklus)` di TSV dan Markdown (sebelum gelombang 5b: "ya"). Putusan memori M5d sungguhan butuh bench resmi M5 (`scripts/bench.sh` release, `BENCH_M5D_CYCLES` >= 50), hanya S26b |
| E13 | **checked** | Tepat tiga opt-in eksplisit (DEV-54, DEV-46, DEV-58), divalidasi loader; `isolasi dbdiff penuh opt-in (K-M5-73 b): 3 kali, 3 LULUS, 0 GAGAL`; `rename_fieldname` (DEV-49) dan `optimize_file` (DEV-35) ikut dbdiff penuh dan lulus segmennya; segmen 104/104 dan dbdiff penuh akhir LULUS di R1; dbdiff penuh tetap melihat residu yang tidak diisolasi (W4a, 14.2); uji suite K-M5-73 dan self-test harness W2 22/22 |
| E14 | **checked** | Blok `oracle-cache` sebelum self-check dan sebelum oracle vs Karat R1 LULUS (pelanggan pid 11 dan 12 sebelum dan sesudah jeda 3 dtk; `clear_global_cache` 0,48/0,37 dtk tanpa commit); `desk/boot_*` LULUS; penjaga tengah malam `ok` |
| E15 | **checked** | `docs/m5/ci.md` baris 371 (W1), 441, 736, 869 memakai 55 menit untuk M5 (K-M5-60); sebutan 45 menit tersisa (baris 3, 387, 573, 867) adalah riwayat anggaran M4 dan ambang cadangan O6 |

### 14.11 Temuan verifikasi gelombang 5 (review-g4 bagian 6) sesudah perbaikan

| Temuan (rute) | Status | Bukti di HEAD kode akhir |
| --- | --- | --- |
| VP-1, VP-2, VP-SK-1 (K-M5-84, G4-fix-u) | **tertutup** | B8 di 14.10: uji DB `g4fixu_user_save_side_writes_db` 3/3 sungguhan di R1; skenario OE/oracle `save_side_writes_guard_s_doc_08` |
| VW-1, VW-2 (K-M5-85, G4-fix-j) | **tertutup** (D-4 S-WWW-13 untuk kelas itu) | `pyre::tests::g5b_iterasi_wajib_kosong_flag_lokal_posesif` (repro `(?:(?=(.))|.)+$`, `(?a:\W)x`) dan `www::redirect::tests::korpus_regex_python_sama_dengan_oracle` (71.467 baris) ok di `make check` langkah 1 dan tahap `rust` R1; `write/www/redirect_regex` dan `write/website_settings/redirect_subset_g4fixj` lulus oracle vs Karat W4b dan R1 (tidak ada D-4 baru di 31 pola skenario) |
| VW-3 (K-M5-85) | **tertutup** | `www::redirect::tests::jangkauan_d4_aturan_dan_teks_warn` ok di R1 |
| VW-4 (K-M5-86) | **tertutup** | Uji DB `g4fixj_single_int_db` (`g4fixj_single_int_di_luar_i64_d4`, `g4fixj_property_setter_int_di_luar_i64_d4`) dan `g4fixj_cint_check` (`cast_fieldtype_int_check_di_luar_i64`) sungguhan di tahap `rust` R1; `read/limit_digits_4301`, `write/validate/int_digits_4301`, `write/customize/int_default_4301`, `read/client/get_single_value` lulus oracle vs Karat W4b dan R1 |
| VW-5 (K-M5-87) | **tertutup** (fail-closed) | Pemeriksaan ulang langsung `target/debug/karat set-config --sites <scratch> --site s1 -p kk <nilai>` (kode akhir): `{1: 2}`, `{"a": {True: 1}}`, `{"k": [{"x": {1.5: 0}}]}`, `"\ud800"`, `"\N{BULLET}"` semuanya exit 1 `NotImplementedError` dan `site_config.json` tidak berubah; kontrol `{"ok": 1}` exit 0 dan tertulis. Uji `admin::literal::tests::kunci_non_str_dan_surrogate_fail_closed` dan `g4fixj_set_config` ok |
| VW-6 (K-M5-88, G4-fix-h) | **tertutup** | E10 di 14.10 (data satu siklus verifikator kini `TIDAK`) |

### 14.12 E-18 untuk laporan M5 7.4 (S26b)

Oracle vs Karat R1 (skrip `m5-g4/ulang2/e18.py` atas bagian oracle vs Karat `difftest.log`, daftar 144 skenario
`milestone: M5`): **5xx tiruan oracle 606 langkah di 176 skenario**; berlabel M5 **61 langkah di 31 skenario**, identik
dengan gladi ulang pertama (13.12; W7b 60 di 30 ditambah `auth/sign_up_disabled` #3). 501 Karat 8:
`write/naming/dnr_property_setter#1`, `write/user/change_password_outgoing#1`,
`write/user/reset_password_guard_s_doc_08#1`, `write/user/reset_password_outgoing#1`,
`write/user/save_side_writes_guard_s_doc_08#2`, `#3`, `#4`, `write/user/update_password_guard_s_doc_08#1` (semuanya M6
di luar gerbang, insert D-4 S-DOC-12). **5xx khusus Karat 0.**
Langkah oracle vs Karat R1: 7.087 (6.981 PASS, 18 FAIL di enam skenario M6, 88 DEV), 7.812 langkah dikirim serentak
(O4); self-check 6.920 langkah. Daftar akhir tetap diisi S26b dari tiga run penutupan.

### 14.13 Langkah akhir M5-D5 a dan penutupan jendela

W9 14.52 (14.2): pemulihan dan verifikasi bersih (verify-v5 0, counter 94 sama, berkas cocok, `reset-db --verify-only`
sama, `tabSessions` 0 sebelum dan sesudah), `.dirty` dihapus, `oracle_window_end` 14.52. Jendela `G4-ulang2-m5`
13.52-14.52 (1 jam, di bawah `ORACLE_WINDOW_MAX` 4 jam). Sesudahnya `/tmp/karat-oracle.lock.dirty`, `.window`, dan
`.window.hold` tidak ada; oracle hidup kembali baca-saja untuk agen lain. Redis oracle hanya disentuh lewat harness di
dalam jendela (pembersih cache, pemulihan). Run tambahan acceptance (14.5) Karat-saja dan OE `ci`, di luar jendela.

### 14.14 Catatan untuk S26b dan ORCH

1. **Gladi ulang ke-2 LULUS; S26b boleh mulai** (K-M5-66 butir 6, K-M5-82 a, K-M5-89 a). HEAD kode akhir `e5b9377`
   (gladi di `45f6c0f`); commit G4 sesudahnya hanya `docs/m5/handoff-wave4.md`. Perubahan kode, harness, atau skrip CI
   oleh S26b memaksa run penutupan dihitung ulang dari HEAD baru (K-M5-67).
2. **Waktu CI**: sisa 385 dtk di run ini, ±310 dtk terburuk terproyeksi (14.8). Perlambatan merata ±5-7% di difftest
   tanpa atribusi skenario (14.6); S26b mencatat beban host di awal setiap run (seperti 14.2 R1) dan melapor bila run
   terlama mendekati 3.300 dtk.
3. **Artefak `--repeat` dengan skenario di atas gerbang** (W4a): segmen dbdiff penuh putaran terakhir ikut melihat
   residu skenario M6 putaran sebelumnya (`suite.rs:drive`, dalam satu putaran skenario bergerbang lebih dulu). Tidak
   mengenai `ci.sh full` (tanpa `--repeat`). Agen yang menjalankan subset `--repeat` dengan skenario M6 sebaiknya
   memisahkan skenario M6 atau membaca segmen itu sebagai residu di atas gerbang; catatan untuk `docs/difftest.md`
   (pemilik S26/ORCH), tidak dikerjakan di sini.
4. **Bukti untuk laporan M5**: 14.10 (laporan 7.1, menggantikan 13.11), 14.12 (7.4), 14.8 (bagian waktu CI), 14.11
   (status temuan verifikasi gelombang 5, K-M5-89).
5. **Catatan dari lajur yang masih terbuka (bukan syarat gerbang)**: putusan ORCH atas `savedocs` jalur DDL
   (`get_docinfo` sesudah commit DDL, handoff-g4fixu "Permintaan ke tahap lain"), penolakan saat simpan Property
   Setter Int/Check di luar i64 (handoff-g4fixj, permintaan ke ORCH), kalimat K-M5-82 (g) E7 di decisions.md,
   `CLAUDE.md` ke K-M5-1..89, dan sisa direktori `/mnt` lajur/verifikator yang menunggu user (K-M5-89 d).

### 14.15 Pembersihan (langkah 5)

- Proses: tidak ada `karat serve`/`worker`, `karat-difftest`, Playwright, atau container `karat-m5-*` yang tersisa (OE
  `ci` milik `acceptance5.sh --ci` dibersihkan skripnya sendiri); port 19540/19545/19797/19897/19997 dan 8022-8025/16398
  bebas; semua slot `res-lock` bebas; tidak ada worktree `target/wt-*`.
- DB `karat_m5g40` dan `karat_m5g40_pristine` serta user `karat_m5g40@'%'` dihapus (`@'10.0.2.1'` tidak ada); tidak ada
  DB/user `karat_m5*` lain. Redis Karat `karat_m5g40|*` 8 kunci dihapus (`flush_karat_redis`); tidak ada kunci
  `karat_m5*`. `var/sites-karat_m5g40` dihapus (tanpa symlink), juga sisa lajur `var/sites-karat_m5g42` (60 KB) dan
  `var/sites-karat_m5r62` (816 KB) yang `rm -rf`-nya ditolak di sesi lajur/verifikator (tanpa symlink; wewenang langkah
  5 atas `karat_m5g4*`/`karat_m5r*`). Kunci berkas `target/locks/pristine-karat_m5g40_pristine.lock` (tidak dipegang
  proses) dihapus.
- Disk sesudah pembersihan: `/` 11 GB bebas (90%), `/home` 36 GB bebas (72%), `/mnt` 169 GB. Tidak ada artefak besar
  di `/`; scratch `m5-g4/ulang2` 1,4 MB (log, skrip, salinan data uji VW-5/VW-6 kecil; tanpa salinan biner).
- Tidak disentuh (di luar repo, milik lajur/verifikator, menunggu user menurut K-M5-89 d dan handoff lajur):
  `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-{P,P-sk,W,W-sk}`, `karat-g4fixu5b-target`, `karat-g4fixj-probe`,
  `karat-g4fixu-target`, `karat-review-g4-{A,B,C,D}`; scratch lajur dan verifikator.
