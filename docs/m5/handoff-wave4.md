# Serah terima gelombang 4 M5 (gerbang G4)

Agen gerbang G4, 19 Desember 2026, mulai 20.47 WIB. Port 19540 (proses kedua 19545; OE `SANDBOX_STAGE=g4`
19797/19897/19997), DB `karat_m5g40` (DB OE `karat_m5g40_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G4, 4.3,
M5-D3, M5-D4, M5-D5 (a, k), M5-D7 d, M5-D19, M5-D22, keputusan K-M5-1..K-M5-65 ([decisions.md](decisions.md); K-M5-60
anggaran 55 menit; K-M5-61..K-M5-65 rute butir gelombang 4 ke G4), dan handoff tahap gelombang 4 (`handoff-s22.md`..
`handoff-s25.md`, `handoff-g3fixu.md`, `handoff-g3fixj.md`, `handoff-g3fixh.md`).

Dokumen ini merangkum gelombang 4 (S22-S25, G3-fix-u, G3-fix-j, G3-fix-h) dan hasil G4. Review adversarial G4 dan
regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

**Status G4: berjalan.**

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 20.52: HEAD `948e296` bersih; tidak ada proses tahap atau container `karat-m5-*`; tidak ada `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot `res-lock` bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, kunci Redis `karat_m5*`/`karat_test_*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 35 GB -> 7,4 GB, `/` 11 GB bebas, `/home` 69 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `KARAT_STUB_GATE=M5 stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G4 (K-M5-61 a-f, K-M5-65 a/d) | sebagian (21.10): `scripts/heavy.sh make check` rc 0 (2023 lulus, 0 gagal, 4 diabaikan, 8 mnt 9 dtk); `cargo deny check` advisories/bans/licenses/sources ok; `commit-own-test.sh` 810 lulus 0 gagal; `res-lock.sh --self-test` 40 lulus 0 gagal; `KARAT_STUB_GATE=M5 ... stub_registry` 15 lulus sesudah teks 10 baris (K-M5-61 b, butir 4). Patch `admin_db` (K-M5-61 a) dan `perm_two_appstate` sebagai himpunan (K-M5-61 c), `log_barrier` di riwayat `ci.sh` dan `rt_check` lewati `DefaultValue` (K-M5-61 e), DEV-57 (K-M5-65 a), catatan uji `scheduled_job_type` (K-M5-65 d) ditulis; bukti tahap `rust` M5 dan self-test harness menyusul | lihat (4) |
| (2) Di luar kunci: uji acceptance 3 x3, spec `@M5` `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, acceptance 5 x2 | berjalan. Spec `@M5` Karat dua proses selesai 21.12-21.23: `scripts/e2e-karat.sh --grep @M5 --repeat-each=3` (A 19540, B 19545, worker, `KARAT_MILESTONE=M5`, DB `karat_m5g40`, `res-lock run playwright`) **57/57 lulus** (19 test x 3, 10,1 menit); acceptance 1/2/3/4 karat 9 test masing-masing, 0 dilewati, latensi `eventually` p50 110/19/-/97 ms, maks 113/68/-/246 ms; log A, B, worker 0 `Karat M1:`, 0 respons 5xx. Self-check Karat-vs-Karat (`--self-check-target karat --milestone M5`, 19540, `DIFFTEST_RESTORE=karat`) 21.23-21.45: **675/675 lulus**, 6.849 PASS, 0 FAIL, 0 DEV, 1.157 dtk badan (21,6 menit dinding); D-4 4 baris di 2 skenario M6 (`write/user/change_password_outgoing`, `reset_password_outgoing`: insert Email Account D-4 S-DOC-12, diharapkan), 501 Karat 2, 5xx khusus Karat 0, tiruan oracle 605; reset 212 kali 109 dtk; penghalang log O5 675 kali 9,7 dtk (0 gagal), `END_PAUSE` 4,2 dtk. Acceptance 5 (`scripts/acceptance5.sh`, `A5_STAGE=g4`, OE 19797/19897) 21.45-21.53 dua kali berturut-turut **LULUS** (209 dan 210 dtk; `acceptance:5 ok ... dua arah, 344 tabel, negatif 3x2`; pembersihan OE, DB `karat_m5g40_a5*`, dan Redis sendiri). Uji acceptance 3 x3 di jendela (tahap `e2e-oracle` menulis oracle, pola G3) | |
| (3) Jendela G4 | belum | |
| (4) Notice, registri multi-tahap, Upstream map | selesai 21.10 (satu commit, M5-D22 a): `THIRD_PARTY_NOTICES.md` (python-dateutil 2.9.0.post0, sqlparse 0.6.0, Pygments 2.21.0 atribusi asal, tambahan CPython gelombang 4; teks lisensi dari image oracle, alamat email dibuang, K-M5-2); `docs/deps.md` (fancy-regex, data dan pustaka Python yang ditiru: pytz, python-dateutil, sqlparse, K-M5-61 d); `docs/stubs.md` 10 baris (S-DESK-05, S-DESK-09 jujur K-M5-63 a, S-DOC-08, S-DOC-10, S-DOC-12, S-DOC-21, S-HTTP-02, S-HTTP-21, S-HTTP-24 tanpa (d), S-PERM-01); DEV-57 `docs/deviations.md`; komentar dua skenario `write/`; `docs/upstream-map.md` baris S22, S23, G3-fix-u/G3-fix-j; `check-m5-docs.sh` kerangka LULUS (7 peringatan milik S26) | (commit ini) |
| (5) `interfaces.md` dicocokkan dengan HEAD | selesai 21.11: bagian 14 baru `docs/m5/interfaces.md` (perubahan tanda tangan lintas tahap `run_method_on` kwargs, `cast::cast` `FrappeResult`, `DefaultsFile::create`/`run_sql`, `match_rules` -> `Resolved`; nama publik per tahap G3-fix-j, G3-fix-u, G3-fix-h, S22, S23; S24/S25 tanpa API Rust); 112 nama diperiksa ada di HEAD (skrip pencocok di scratch) | (commit ini) |
| (6) Butir unchecked review G3 (review-g3.md 4.4) | belum | |
| (7) Pemantauan ambang 3x dan proyeksi milestone | belum | |
| (8) Handoff gelombang 4 lengkap | belum | |
| (9) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G4-m5`, pemulihan dan verifikasi pembuka | 21.46 | 21.47 | `oracle_window_begin G4-m5`: pid penahan 714043, token di scratch `m5-g4/win/window.env`, `.dirty` ditulis (`prev=` kosong). Sebelum pemulihan `tabSessions` 0; `restore_oracle` cepat 5,5 dtk (`reset-db` 2 DML: sisa `last_active`/`last_ip` review G3, `user_limited` dan `user_sysmgr`), `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_m5g40_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, pristine cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 21.53 | 21.54 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: **22/22** (11 skenario x 2, termasuk `ddl_*`, `settle_job`, `settle_job_karat`), 94 PASS, 0 FAIL, 0 DEV, 74 dtk |
| W3 Spec `@M5` oracle berpemulihan dengan rekaman method (prosedur handoff-s24 "Jendela G4") | 21.54 | 22.03 | `restore_oracle` 1,5 dtk + verifikasi (verify-v5 0, counter 94 sama, berkas, verify-only, `tabSessions` 0), lalu `E2E_RECORD_METHODS=... TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=desk --grep @M5` (`res-lock run playwright`): **17 lulus, 2 dilewati** (3,1 menit); yang dilewati dua test tulis `desk-jobs-scheduler.spec.ts` (Execute, Enable Scheduler) yang oleh rancangan dilewati di oracle hidup juga di jendela gerbang (plan 5.2: `activate_scheduler` membangunkan container scheduler oracle). Ringkasan rekaman 62 method; dibanding rekaman OE S24 (63) hilang `scheduled_job_type.execute_event` dan `frappe.utils.scheduler.activate_scheduler` (hanya dari dua test itu) dan bertambah `frappe.desk.doctype.route_history.route_history.deferred_insert`. Audit pertama `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test oracle_methods` GAGAL 4/5 (`rekaman_m5_memuat_method_desk_admin`: `execute_event` tidak ada). Perbaikan integrasi: `e2e/tests/data/oracle-methods-m5.json` = rekaman oracle berpemulihan + dua entri OE S24 itu, `source` menyebut keduanya (64 method); audit ulang **5/5 lulus** di gerbang M5 (biner uji yang sama, data dibaca saat jalan) |
| W4 Gerbang flake: self-check berpemulihan 141 skenario `milestone: M5` + 2 skenario M6 G3-fix-u `--repeat 3` | 22.00 | | berjalan |
