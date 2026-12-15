# Serah terima gelombang 2 M5 (gerbang G2)

Agen gerbang G2 (workflow `wf_fdc86ea9-766`), 15 Desember 2026, mulai 18.13 WIB. Port 19520 (proses kedua 19525; OE
19792/19892/19992), DB `karat_m5g2`. Acuan: [plan.md](plan.md) bagian 3.3 baris G2, M5-D3, M5-D4, M5-D5 (a, k),
M5-D7 d, M5-D22, keputusan K-M5-1..K-M5-29 ([decisions.md](decisions.md)), dan handoff tahap gelombang 2
(`handoff-s03b.md`, `handoff-s09.md`..`handoff-s15.md`, `handoff-g1fix.md`, `handoff-g1fixb.md`).

Dokumen ini merangkum gelombang 2 (S3b, S9-S15, G1-fix, G1-fix-b, ORCH pra-gelombang 2) dan hasil G2. Review
adversarial G2 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty` | selesai 18.13: HEAD `06a6872` bersih, tanpa proses tahap atau container `karat-m5-*`, tanpa `.dirty`/`.window`; 24 kunci Redis bocor `karat_test_s11mm_*`/`karat_test_s11sjt_*` (`defaults::*`, uji DB S11) dihapus; prune awal: target 8,3 GB tetap, `/` 10 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh`, self-test harness `--repeat 2`, permintaan handoff ke G2 | selesai (bagian 1 dan 4; self-test harness `--repeat 2` di jendela W2): `make check` rc 0 (1757 lulus, 0 gagal, 3 diabaikan, 5m43s), `cargo deny` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `res-lock --self-test` 40/0, `commit-own-test` 495/0, `test-cost.sh` 66/0, `ci-stats --self-test` 0 gagal, `check-m4-docs` LULUS; `scripts/ci.sh rust` `20261215T113448Z` (`d80d718`) GAGAL di `stub_registry` (penanda STUB di komentar uji G2), diperbaiki `b99a3d1`; run ulang `20261215T113903Z` (`b99a3d1`) LULUS (`rust` ok 252 dtk, `check-m4-docs` final LULUS); self-test harness `--repeat 2` di jendela | `d2446cc`, `f66dcc9`, `d80d718`, `b99a3d1` |
| (2) Jendela `G2-wave2` | selesai 21.06 (bagian "Progres jendela", 2-3 dan 6): `ci.sh full` M4 lulus `20261215T130939Z`, `oracle-final` lulus `20261215T140534Z`, jendela ditutup tanpa `.dirty` | `5090466`, `756550f`, `2ccae6b` |
| (3) Notice dan baris registri multi-tahap, "Upstream map" | selesai 18.51 (bagian 5) | `4eb86c7` |
| (4) `interfaces.md` dicocokkan dengan HEAD | selesai 18.52 (bagian 5) | `fcd0ac3` |
| (5) Butir unchecked review G1 (review-g1.md 4.3) | selesai (D1 di jendela W5b); A4 sisa ke ORCH (bagian 8) | |
| (6) Pemantauan ambang 3x dan proyeksi milestone | selesai (bagian 7): gelombang 2 1,29x, kumulatif 1,32x, proyeksi ±10,3-10,6 H > 9 H (U3 ke ORCH) | |
| (7) Handoff gelombang 2 lengkap | selesai 21.10 | commit ini |
| (8) Pembersihan | selesai 21.08 (bagian 11) | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G2-wave2`, pemulihan dan verifikasi pembuka | 18.44 | 18.46 | `oracle_window_begin G2-wave2`: pid 1000340, token di scratch `m5-g2/window.env`, `.dirty` ditulis (`prev=` kosong); jam DB `2026-12-15 11:44:11`. `restore_oracle` jatuh ke impor penuh 44,5 dtk (skrip cek G2 tanpa `cargo` di PATH, biner `karat-difftest` tidak dibangun; bukan cacat harness), lalu `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0), berkas oracle cocok `files-v4.sha256`, `karat_pristine` cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 18.45 | 18.47 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: 22/22 (11 skenario x 2, termasuk `ddl_*` dan `settle_job_karat` terhadap oracle hidup), 94 PASS, 0 FAIL, 0 DEV, 0 5xx, 72 dtk |
| W3 Self-check semua skenario `milestone: M5` (64) `--repeat 3` berpemulihan (gerbang flake M5-D3; memuat daftar reset/ddl gelombang 2 S9, S10, S11, S14, S15, G1-fix-b) | 18.47 | 19.01 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only-exact <64 skenario M5> --repeat 3`: **191/192**, 1.973 PASS, 1 FAIL, 0 DEV, 877 dtk (reset 132 kali 97,5 dtk; tunggu job 420 kali 190 dtk). Satu-satunya gagal: `write/perm_manager/add_update_remove` (S15) putaran 3/3 langkah 4, urutan dua baris Custom DocPerm level 0 (System Manager vs KT Manager) bertukar antara oracle sisi A dan B: upstream `get_permissions` `order_by="permlevel"` dan nama baris hash acak, jadi urutan seri tidak ditentukan. Semua skenario reset/ddl gelombang 2 lainnya lulus 3/3. `write/jobs` paling mahal (367 dtk/18 run; `scheduled_job_type_stop` ±105 dtk per run, dua tunggu kunci 50 dtk di oracle, bagian 9 butir 5) |
| W3b Perbaikan harness skenario S15 | 19.02 | 19.03 | langkah 4 `add_update_remove` kini `unordered: ["body.message", ...]` (isi tiap baris tetap dibandingkan; pola K29/K31, tanpa melonggarkan isi); self-check `--repeat 5` 5/5, 110 PASS |
| Karat saja (di luar kebutuhan kunci): kerangka berjalan acceptance 4b dan 2a, spec @M5 `TARGET=karat --repeat-each=3` | 19.03 | 19.05 | spec sementara `e2e/tests/g2-skeleton.spec.ts` (tidak di-commit, dihapus sesudah run) lewat konfigurasi Playwright scratch (proyek `g2-skeleton`, `g2-m5`), Karat pribadi 19520 `karat_m5g2` + worker: run pertama 4b gagal karena selektor spec (checkbox ganda di dialog), sesudah diperbaiki **2/2 lulus**, lalu `--repeat-each=3` kerangka + `desk-password.spec.ts` + `error-log.spec.ts`: **12/12 lulus** (1,0 menit), 0 baris `Karat M1:` di log serve/worker |
| W4 Oracle vs Karat penuh `--milestone M4 --repeat 3 --property 1000` (O4, gerbang flake; memuat daftar oracle vs Karat gelombang 2 dan skenario yang dimigrasi ke worker) | 19.05 | 19.47 | `DIFFTEST_RESTORE=all scripts/difftest.sh --milestone M4 --repeat 3 --property 1000` (O4 bawaan, worker Karat menyala, MyISAM `gate` bawaan S9): **rc 0**, 2.504 dtk. 596 skenario x 3 = 1.788: 1.767 lulus, **0 gagal bergerbang**, 21 gagal di atas gerbang (7 skenario M5 yang sama di ketiga putaran, bagian 3); langkah 18.228 PASS, 90 FAIL, 189 DEV. Daftar langkah FAIL dan DEV per putaran identik (30 FAIL dan 63 DEV per putaran, `diff` kosong), semua skenario lain lulus 3/3; property 3 x 1000 kasus lulus (seed `6b61726174`, tidak sah 13 identik). H5: 12 baris D-4 di 6 skenario M5 (laporan); 5xx khusus Karat 0, 501 Karat 12 (semua M5), tiruan oracle 565. MyISAM: 0 selisih. `sisi A/B (O4): serentak, 20907 langkah serentak`. Tunggu job 1.059 kali 451,6 dtk (522 memo O3); `oracle_jobs_idle` 0 (kelas antrean OE S3b tidak muncul di oracle hidup) |
| W5 Realtime di bawah O4 vs berurutan (permintaan handoff-s03b bagian 5 butir 1): 20 skenario ber-langkah `realtime` (5 S3b, `desk/realtime/*`, `write/bulk/submit_cancel`/`submit_error_log`, `write/linked/cancel_all_*`) `--repeat 3` dengan `DIFFTEST_SERIAL_SIDES=1`; pembanding O4 = W4 | 19.48 | 19.59 | `DIFFTEST_RESTORE=all DIFFTEST_SERIAL_SIDES=1 scripts/difftest.sh --milestone M4 --repeat 3 --only-exact <20>`: **60/60 lulus**, 612 PASS, 0 FAIL, 0 DEV, 0 D-4, 0 5xx khusus Karat, 684 dtk (`sisi A/B (O4): berurutan`). Di W4 (O4, suite penuh berjalan) ke-20 skenario yang sama juga 60/60 lulus dengan langkah identik. Badan skenario per putaran: O4 127,5 dtk vs berurutan 226,0 dtk (-44%; `desk/realtime` 80 vs 146 dtk). Stabil = status dan langkah sama di ketiga putaran dan kedua mode; jalan kembali `DIFFTEST_SERIAL_SIDES=1` tidak diperlukan (handoff-s03b 5 butir 4) |
| W5b Review G1 D1: property password seed BARU (baca saja) | 19.59 | 20.02 | `scripts/difftest.sh --property-password 600 --seed fb3bdc54e8` (seed baru G2): **600/600 lulus**, 11 kategori termasuk `unicode` 54/54 dan `user` 54/54, 52 dtk; ulang seed review G1 yang dulu gagal (sesudah G1-fix `shortest_digits`): `d14e5eed01` 300/300 dan `7e57c0de42` 600/600 lulus |
| W6 Playwright oracle: spec `@M5` (`desk-password`, `error-log`) dan kerangka 4b/2a `--repeat-each=3` | 20.02 | 20.04 | `CI=1 res-lock run playwright -- scripts/e2e-oracle-local.sh -c <scratch pw-g2.config.ts> --project=g2-m5 --project=g2-skeleton --repeat-each=3`: **12/12 lulus** (1,1 menit; `desk-password` 3, `error-log` 3, kerangka 4b 3 dan 2a 3). Penjaga counter globalSetup menolak run (rc 1) dengan satu selisih yang diharapkan: `rows Custom DocPerm` 2 -> 7, karena langkah 2a menjalankan `permissions.py:add_permission` -> `setup_custom_perms(KT Simple)` (salin DocPerm standar ke Custom DocPerm) plus aturan KT Manager; tidak ada counter `tabSeries`/DNR/sequence yang bergeser. Oracle dipulihkan di W7 dan `ci.sh full`. Karat (kerangka versi akhir, dokumen `e2e-`): `--repeat-each=3` 6/6 lulus, 0 baris `Karat M1:` |
| W7 Rekaman method oracle v5 (`e2e/tests/data/oracle-methods.json`, pola G4 `3995bc7`) dari run berpemulihan | 20.04 | 20.08 | pembukaan: `restore_oracle` 1,5 dtk (cepat), `verify-v5` 0, counter 94 entri sama, berkas cocok, `verify-only` sama, `tabSessions` 0; lalu `E2E_RECORD_METHODS=... TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=www --project=desk --grep @M4 --repeat-each=3`: **33/33 lulus** (3,8 menit), 656 rekaman; `aggregate-methods.mjs`: **30 method** (sebelumnya 29): baru `run_doc_method` POST `user_limited` dari `desk-attach.spec.ts` (tombol Optimize, G4-fix `2a2392c`); `user_settings.save` kali ini tanpa `www-user-limited.spec.ts` (simpan ber-debounce). `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test oracle_methods` 4/4. Spec kerangka sementara dihapus sesudahnya |
| W8 `KARAT_MILESTONE=M4 scripts/ci.sh full` untuk HEAD kode akhir | 20.09 | 20.45 | **LULUS** run `20261215T130939Z` untuk `6e2d6c3` (kode akhir `756550f`; sesudahnya hanya dokumen): `total ok 2138s` (35,6 menit); `difftest` 1.928 dtk (self-check 1.045, oracle vs Karat 857 dengan O4 6.969 langkah serentak, `oracle-final` ok 3 dtk), `rust` 196, `e2e-oracle` 196, `e2e-karat` 1.930 (H9 tegas 0 isu, `@M5` laporan rc 0), `rust-db` ok; rincian bagian 6 |
| W8b Pembanding O4 di HEAD yang sama: oracle vs Karat penuh berurutan `DIFFTEST_SERIAL_SIDES=1 --milestone M4 --property 1000` (permintaan handoff-s03b 5 butir 2) | 20.46 | 21.04 | penanda `.dirty` ditulis ulang (label `G2-wave2`, `since` 13.46Z) karena `finalize_oracle` `ci.sh full` sudah menghapusnya dan run ini menulis oracle lagi. Hasil: rc 0, **1.088 dtk** (satu putaran), 589 lulus, 0 gagal bergerbang, 7 gagal di atas gerbang dengan daftar langkah FAIL identik dengan W4; property 1000 lulus. Badan skenario berurutan 1.067 dtk vs O4 822,5 dtk per putaran W4 (-245 dtk, -23%): shared 1,06 vs 0,84, reset 5,43 vs 4,78, realtime 11,33 vs 6,38 dtk rerata |
| W9 Langkah akhir M5-D5 a: `KARAT_MILESTONE=M4 scripts/ci.sh oracle-final`, `tabSessions`, `oracle_window_end` | 21.05 | 21.06 | run pertama ditolak `ci.sh` (tree belum bersih: handoff dan draft ADR), dicommit `2ccae6b`; lalu `KARAT_MILESTONE=M4 scripts/ci.sh oracle-final` run `20261215T140534Z` untuk `2ccae6b` **LULUS** (3 dtk): pemulihan cepat (5 DML), `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama, berkas cocok `files-v4.sha256`, `karat_pristine` cocok `pristine-v5.sums`, `reset-db --verify-only` sama, penanda `.dirty` dihapus `finalize_oracle`. Cek G2 sesudahnya: counter sama dengan `karat_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0), `tabSessions` 0, tanpa dokumen `e2e-` di KT Simple, Custom DocPerm 2 (snapshot). `oracle_window_end` 21.05.52: "jendela oracle ditutup (pid 1000340)"; tidak ada `/tmp/karat-oracle.lock.dirty`, `.window`, atau `.window.hold`; jendela 2 jam 22 menit (batas 4 jam) |

## 1. Pemeriksaan awal (langkah 0)

- `git status --short` kosong di HEAD `06a6872` (15 Des 18.13 WIB); tidak ada proses `karat serve`/`worker`/
  Playwright/`karat-difftest`, tidak ada container `karat-m5-*` (sisa `jolly_goldwasser` yang dicatat sebelumnya hilang
  bersama reboot host ±2 jam sebelumnya).
- `SHOW DATABASES LIKE 'karat%'`: hanya `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`; tidak ada user
  MariaDB `karat_m5*`; tidak ada `var/sites-karat_m5*`.
- Tidak ada `/tmp/karat-oracle.lock.dirty` atau `.window` (hanya berkas kunci).
- Redis Karat (`karat-redis-cache-1`, 127.0.0.1:6320): 24 kunci bocor `karat_test_s11mm_*|defaults::*` dan
  `karat_test_s11sjt_*|defaults::*` dari uji DB S11 (aturan A9/K-M5-9 dilanggar); dihapus G2 per kunci, sumbernya
  diperbaiki `d2446cc`/`f66dcc9`.
- `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/` 8,3 GB tetap (sudah kecil); `df -h /` 10 GB bebas
  (90%), `/home` 87 GB bebas.

## 2. Syarat lanjut G2 (plan bagian 3.3)

| Syarat | Hasil |
| --- | --- |
| `ci.sh full` M4 lulus | **Lulus.** `KARAT_MILESTONE=M4 scripts/ci.sh full` run `20261215T130939Z` untuk HEAD `6e2d6c3` (kode akhir `756550f`): `total ok 2138s`, baris `history.tsv` `20261215T130939Z 6e2d6c3 total ok 2138s` (bagian 6) |
| Skenario M3/M4 yang dimigrasi ke worker stabil `--repeat 3` | **Stabil.** W4 (`--repeat 3`, O4, worker di kedua sisi): `write/delete/*` 13, `write/bulk/*` 5, `write/linked/*` 5, `desk/realtime/delete_items_progress`, `write/desk/workspace_widgets_admin`, `write/harness/settle_job`/`settle_job_karat`, `desk/boot_*` 5, semuanya lulus 3/3 dengan langkah identik; juga lulus di `ci.sh full` (bagian 3) |
| O4 stabil `--repeat 3` | **Stabil.** W4 suite penuh `--repeat 3` dengan sisi serentak: 0 gagal bergerbang, daftar langkah FAIL (30) dan DEV (63) per putaran identik; 20 skenario realtime 3/3 di O4 dan 3/3 berurutan (W5); `ci.sh full` dengan O4 lulus |
| Tidak ada hasil berbeda antar-ulangan tanpa pemilik | **Terpenuhi.** Satu-satunya beda antar-ulangan di semua run G2 adalah urutan baris `get_permissions` S15 (W3 putaran 3), akar upstream `order_by="permlevel"` + nama hash, diperbaiki di harness `5090466` (`unordered`, isi baris tetap dibandingkan; `--repeat 5` 5/5). Tujuh skenario M5 yang gagal oracle vs Karat gagal identik di ketiga putaran dan masing-masing punya pemilik (bagian 3) |
| `verify-v5.sql` = 0, counter sama, berkas cocok, `reset-db --verify-only` | **Lulus** di pembuka (W1), sebelum W7, di `finalize_oracle` `ci.sh full`, dan di langkah akhir `ci.sh oracle-final` (W9) |

## 3. Hasil skenario di jendela `G2-wave2`

Semua run di jendela memakai Karat pribadi 19520 (`karat_m5g2`, worker `karat worker` menyala, `KARAT_JOBS_BACKEND`
redis) dan oracle hidup (worker container `queue`) di kedua sisi; pemulihan cepat `restore_oracle` 1,4-1,6 dtk.

**Skenario `reset`/`ddl: true` gelombang 2 (S9, S10, S11, S14, S15, G1-fix-b) dan seluruh skenario `milestone: M5`
(64).** Self-check oracle `--repeat 3` berpemulihan (W3): 191/192, satu-satunya gagal adalah urutan baris
`get_permissions` S15 (diperbaiki `5090466`, `--repeat 5` 5/5). Oracle vs Karat `--repeat 3` (W4): 57 skenario lulus
3/3, 7 gagal 3/3 dengan langkah identik di ketiga putaran:

| Skenario | Isolasi | Sebab (pemilik) |
| --- | --- | --- |
| `write/harness/ddl_index`, `ddl_modify`, `ddl_reset` | reset, `ddl: true` | D-4 501 simpan Property Setter/Custom Field (S16, sama dengan G1) |
| `read/perm/website_shared` langkah 2 | shared | D-4 501 `getdoc` User lewat share (controller User S17) |
| `read/filter_shape/between_non_ascii` | shared | D-4 501 `getdate` dateutil (S23) |
| `write/naming/review_dnr_sanitize_column_upper` | reset | D-4 501 `sanitize_column` sqlparse S-META-09 (S23) |
| `write/jobs/scheduled_job_type_stop` langkah 7-10 dan dbdiff | reset | paritas: oracle gagal serialisasi respons dan menahan kunci baris (bagian 9 butir 5; pemilik S11) |

Skenario reset gelombang 2 yang lulus oracle vs Karat 3/3 antara lain: S9 `write/global_search/sync`,
`write/jobs/error_log_clear`, `write/file/settings_reset`; S10 `write/bulk/submit_missing_doc_error_log`,
`write/harness/settle_job_karat`; S11 `write/jobs/execute_event`, `write/jobs/skip_next_execution`,
`desk/jobs_scheduled_job_type_form`; S14 `write/www/login_footer_topbar` dan seluruh `write/timeline/*`; S15
`write/perm_manager/add_update_remove`, `custom_docperm_set_value`; G1-fix-b `write/file/remove_attach_non_str`;
G1 `write/auth/login_fail_cold_cache`; S8 `write/auth/login_lockout`, `send_login_link_rate`.

**`execute_event` dan `sync_global_search` dengan worker di kedua sisi** (pembanding efek job acceptance 3):
`write/jobs/execute_event` (S11; `scheduled_job_type.py:execute_event` untuk `sync_global_search` mengantre job
lalu `db_check` ber-`settle` menunggu worker kedua sisi) dan `write/global_search/sync` (S9; `sync_global_search`
lewat antrean, tabel MyISAM `__global_search` dibandingkan di mode `gate`) lulus self-check 3/3 dan oracle vs Karat
3/3; MyISAM 0 selisih di W4 (mode bergerbang sejak S9).

**Verifikasi tulis temuan review G1** (bagian 8): skenario tulis yang ditambah atau diubah untuk temuan G1 lulus oracle
vs Karat 3/3: `write/auth/login_fail_cold_cache` (G1), `write/file/remove_attach_non_str` (G1-fix-b),
`read/perm/mask_filter` (G1-fix), `read/misc/country_timezone_info` (G1-fix-b), `write/delete/non_str_name` (DEV-46),
`read/misc/get_open_count` (DEV-46 diperluas), `read/fixture/v5_getdoc`; property password seed baru 600/600 (D1, W5b).

**Skenario M3/M4 yang dimigrasi ke worker** (S10, M5-D9 a: `delete_dynamic_links`, `delete_bulk`, `_bulk_action`,
`update_last_synced_on`, `is_job_enqueued` boot): di W4 (`--repeat 3`, O4) semua lulus 3/3 dengan langkah identik:
`write/delete/*` 13 skenario, `write/bulk/*` 5, `write/linked/*` 5, `desk/realtime/delete_items_progress`,
`write/desk/workspace_widgets_admin`, `write/harness/settle_job` dan `settle_job_karat`, `desk/boot_*` 5. Tunggu job
1.059 kali (451,6 dtk, 522 dari memo idle O3); kelas `oracle_jobs_idle` OE (handoff-s03b 5 butir 5) tidak muncul.

**O4 (S3b)**: suite penuh `--repeat 3` dengan sisi serentak (W4, 20.907 langkah serentak) tanpa beda antarputaran;
20 skenario ber-langkah `realtime` (termasuk lima S3b yang tidak bisa diuji di OE) lulus 3/3 di O4 (W4) dan 3/3
berurutan (W5) dengan langkah identik. Jalan kembali `DIFFTEST_SERIAL_SIDES=1` tidak diperlukan. Angka waktu di
bagian 6.

**Kerangka berjalan (mode laporan)**: acceptance 4 langkah b (assign lewat sidebar form: `.add-assignment-btn` ->
dialog "Add to ToDo" -> "Assign to me" -> avatar di `.assignments` dan linimasa "self assigned this task";
upstream `public/js/frappe/form/sidebar/assign_to.js`, `desk/doctype/todo/todo.py:ToDo.validate`) dan acceptance 2
langkah a (Permission Manager `/desk/permission-manager/KT Simple` -> "Add A New Rule" -> role `KT Manager` -> baris
tabel; upstream `core/page/permission_manager/permission_manager.js`, `permissions.py:add_permission`).
`TARGET=karat`: 2/2 lalu `--repeat-each=3` 6/6 lulus (versi akhir), 0 baris `Karat M1:`; `TARGET=oracle` (W6)
`--repeat-each=3` 6/6 lulus. Spec sementara tidak di-commit; spec resmi milik S19 (`desk-timeline`) dan S18
(`desk-user-role`). Spec `@M5` yang ada (`desk-password.spec.ts`, `error-log.spec.ts`) `--repeat-each=3`: Karat 6/6,
oracle 6/6.

**W4 MyISAM**: `DIFFTEST_MYISAM` bawaan `gate` sejak S9 (`MyisamMode::Gate`); W4 dan `ci.sh full` bergerbang dengan 0
selisih tabel non-transaksional (baris laporan tetap bertuliskan "tidak bergerbang", bagian 9 butir 6).

## 4. Perbaikan integrasi G2

Semua kecil dan tertulis sebagai permintaan handoff tahap gelombang 2 (bagian "Untuk G2"/"Registri"/"Isu"):

| Commit | Isi | Asal permintaan |
| --- | --- | --- |
| `d2446cc` | Uji `client_write::tests::db::bulk_update_tidak_menelan_d4` gagal deterministik sejak S9 `9566f0d` (lampiran yang insert File-nya gagal kini `log_error`, bukan D-4): pemicu D-4 diganti Int float ≥ 2^63 di dokumen kedua (S-DOC-20, `serialize.rs:cint_exact`); sifat yang diuji tetap. Uji DB S11 (`scheduled_job_type.rs`, `misc/scheduler.rs`) membuang kunci Redis prefix acaknya (A9, K-M5-9). Pesan commit keliru menulis FR-API-2; yang benar FR-API-3 (`frappe.client.bulk_update`), dikoreksi di `b99a3d1` | handoff-g1fixb Isu 1; temuan langkah 0 |
| `f66dcc9` | `error_log.rs:metadata` membaca `job_type` dari kwargs method (`get_error_metadata`, S11); `clear_error_logs` lewat `sql_ddl` dan pengecualian `pending` di pemindai `tidak_ada_ddl_di_luar_sql_ddl` dibuang (S12 nomor 1); `validate_column_name` memakai `py_word_char` (`[\W]` `re.UNICODE`, S12 nomor 3, S13 nomor 1, K-M5-27) dengan golden persis; `clear_user_cache` membuang `notification_count:<grup>` (`clear_notifications`, S14) lewat konstanta baru `karat_core::cache::NOTIFICATION_COUNT_GROUPS`; repr float rate limiter satu implementasi (`py_float_repr`, G1-fix G1D-3) | handoff-s11, s12, s13, s14, g1fix |
| `d80d718` | Dok basi antrean Inline/DEV-29 (6 berkas + 3 komentar skenario, S10 Registri); property password meloloskan `${` sebagai `$${` (template runner; seed `615de12f0c` kasus ke-261) | handoff-s10, g1fix Isu 1 |
| `b99a3d1` | Komentar uji `d2446cc` memuat penanda `STUB S-DOC-20` di berkas di luar kolom Lokasi, `stub_registry` gagal di `ci.sh rust` `20261215T113448Z`; komentar diganti | temuan G2 |
| `4eb86c7` | Baris registri multi-tahap, notice, Upstream map (bagian 5) | semua handoff gelombang 2 |
| `fcd0ac3` | `interfaces.md` dicocokkan dengan HEAD (bagian 5, 10, 12 baru) | handoff-s12, s13, s15, g1fix; A1 |
| `5090466` | `write/perm_manager/add_update_remove` langkah 4 membandingkan `body.message` sebagai multiset (urutan seri `order_by="permlevel"` atas nama hash acak tidak ditentukan upstream); satu-satunya beda antar-ulangan gerbang flake | temuan W3 |

Tidak dikerjakan (bukan kecil atau butuh keputusan; bagian 8): runner membaca `DIFFTEST_ORACLE_SOCKETIO` (realtime OE),
langkah `redis_check` (S9), konsolidasi tabel Unicode (K-M5-27: tiga tabel terpisah), `karat-env.sh FORCE=1` mengganti
`var/assets` (ORCH), rentang port OE TS 19700-19999 vs Rust 19700-19799, pola nama DB `oracle-sandbox.sh` untuk
`G<n>-fix-<x>`.

## 5. Notice, registri, Upstream map, dan interfaces (langkah 3-4)

- `4eb86c7`: `docs/stubs.md` (kepala AREA JOB; S-DOC-08 kelas `D-4`, User Type non-standar M6 `SPEC.md:412`; S-DOC-12
  controller gelombang 2 keluar dari `Unported` dan frasa pagar System/Website Settings dibuang dari "Dihapus di";
  S-DOC-16 `next_execution`; S-DOC-17 Attachment Queue M6 (U4 b) dan Lokasi `attach.rs` dicabut; S-PERM-01 Tag Link dan
  Document Follow di-port, Attachment Queue M6; S-DESK-05 (a) dipersempit, (b) M6 (U4 b), (c) teks S10, Lokasi
  `desk_views.rs:linked_permitted` dicabut; S-HTTP-02 daftar method gelombang 2 dan `exclude_from_linked_with`);
  komentar tanda sinkron `STUB S-DOC-17`/`STUB S-DESK-05` dihapus; DEV-37 diperluas (S10 metadata job worker, S11
  `details` Scheduled Job Log); `THIRD_PARTY_NOTICES.md` RQ 2.6.1 BSD-2-Clause, croniter 6.0.0 MIT, pytz 2025.2 MIT
  (tanpa alamat email, K-M5-2; teks diperiksa ulang dari `*.dist-info` image oracle), tabel Unicode S13 dan
  `CASEFOLD_SPECIAL` S15 di kalimat CPython; `docs/upstream-map.md` satu baris per tahap S9-S15 dan G1-fix-b.
  `KARAT_STUB_GATE=M4 stub_registry` 13/0.
- `fcd0ac3`: `interfaces.md` bagian 10 cocok dengan HEAD (catatan S12 `get_definition` tanpa resolusi UUID), bagian 5
  pemanggil `clear_doctype_cache` di jalur tulis sejak S15, bagian 12 baru (nama aditif gelombang 2 per tahap).
- Jangkar ulang M6 (U4 b) diterapkan sesuai keputusan ORCH atas delegasi user (K-M5-1, "usulan diterima"); putusan
  final user sebelum penutupan M5 masih ditunggu (decisions.md bagian U).

## 6. `ci.sh full` M4, waktu CI dengan O4, dan proyeksi M5-D4

**Run lulus**: `KARAT_MILESTONE=M4 scripts/ci.sh full` run `20261215T130939Z` untuk HEAD `6e2d6c3` (kode akhir
`756550f`; commit sesudahnya hanya dokumen), di jendela `G2-wave2`: **`total ok 2138s` (35,6 menit)**, `ci: LULUS untuk
6e2d6c3`. Satu-satunya run `full` G2; tidak ada run gagal sebelumnya.

| Tahap / bagian | Hasil | Durasi |
| --- | --- | --- |
| `oracle` | ok | 8 dtk |
| `rust` ‖ `e2e-oracle` | ok / ok | pasangan 196 dtk: `rust` 196 dtk (`check-m4-docs` final LULUS; uji berat `karat-db:schema_db` ditunda ke `rust-db`), Playwright oracle latar 124 dtk |
| `audit` | ok | 4 dtk |
| `difftest` ‖ `e2e-karat` ‖ `rust-db` | ok / ok / ok | 1.928 / 1.930 / 1.930 dtk; `e2e-karat` latar 117 dtk, `e2e-karat:h9` tegas 0 isu, `e2e-karat:m5` laporan rc=0 (`desk-password.spec.ts` kini lulus di Karat; G1: rc=1); `rust-db` latar 5 dtk |
| `difftest:self-check` | 596/596 lulus, 6.008 PASS | 1.045 dtk (reset 112x/95,4 dtk, property 4,3 dtk, tunggu job 375/memo 165/201,8 dtk) |
| `difftest:oracle-vs-karat` | ok, bergerbang lulus; di atas gerbang 57/64 lulus (tidak bergerbang, 7 skenario bagian 3) | **857 dtk** dengan O4 (`difftest:sisi serentak 6969 langkah serentak`; reset 112x/38,7 dtk, `end_pause` 119,2 dtk, dbdiff penuh 21,2 dtk, property 9,1 dtk, tunggu job 354/memo 208/151,7 dtk) |
| pemulihan O1 | `restore-oracle` 1,9/1,5 dtk, `restore-karat` 2,3 dtk; tanpa baris `restore:cadangan` | |
| paralel P1-P4, roundtrip, `oracle-final` | semua ok | roundtrip 23 dtk; `oracle-final` 3 dtk |
| `d4-log` / 5xx | tegas 12 baris (semua dari skenario M5 di atas gerbang) / 501=12, khusus Karat 0, tiruan oracle 565 | |
| MyISAM | `gate`, 0 skenario/0 baris di kedua bagian | |

**`ci-stats.py`** (`python3 -I scripts/report/ci-stats.py --full-only --last 1`): 2.138 dtk, di dalam anggaran 2.700
dtk (sisa 562). Direktori terberat self/ovk (dtk): `desk/realtime` 151,2/79,9, `write/jobs` 123,2/64,4,
`write/delete` 70,8/77,6, `write/file` 65,1/61,7, `write/naming` 61,3/39,6, `write/validate` 35,7/41,4,
`write/timeline` 40,4/28,8, `desk/limited` 44,7/23,6.

**Dibanding G1 run 5** (`20261214T112128Z`, 552 skenario, sisi berurutan): total 2.222 -> 2.138 dtk (-84) walau suite
+44 skenario; self-check 861 -> 1.045 dtk (+184, skenario baru dan `write/jobs`), oracle vs Karat 1.117 -> 857 dtk
(-260, O4). Per skenario (badan, rerata; G1 dalam kurung):

| Jenis | n | self | ovk dengan O4 |
| --- | --- | --- | --- |
| shared | 523 | 0,81 dtk [0,94] | 0,85 dtk [1,43] |
| `isolation: reset` | 53 | 7,11 dtk [5,45]; tanpa `scheduled_job_type_stop` 5,22 | 4,63 dtk [4,89]; tanpa skenario itu 3,70 |
| realtime (ber-langkah `realtime`) | 20 | 11,80 dtk [12,91] | 6,34 dtk [12,59] |

**Pengukuran O4 (S3b)**: (a) di `ci.sh full` oracle vs Karat 857 dtk dengan O4 vs 1.117 dtk G1 (berurutan, suite
lebih kecil); (b) pembanding langsung di HEAD yang sama (W8b, satu putaran `DIFFTEST_SERIAL_SIDES=1 --milestone M4
--property 1000`, tanpa dbdiff penuh dan paralel, sama dengan konfigurasi W4): **1.088 dtk berurutan vs ±830 dtk per putaran O4 di W4 (-258 dtk dinding, badan skenario -245 dtk, -23%)**, langkah FAIL identik di kedua mode; (c) 20 skenario
realtime per putaran: O4 127,5 dtk vs berurutan 226,0 dtk (W4/W5). O4 stabil `--repeat 3` (bagian 3).

**Biaya `write/jobs/scheduled_job_type_stop`**: 105,4 dtk di self-check dan 53,1 dtk di oracle vs Karat per run
(158,5 dtk, 7,4% total), hampir seluruhnya dua tunggu kunci 50 dtk di oracle (bagian 9 butir 5).

**Proyeksi gerbang M5 (M5-D4, dengan O4)**. Dasar run G2 2.138 dtk; biaya per skenario baru dari tabel di atas:
shared ±1,7 dtk, reset ±11,7 dtk (badan 8,9 + reset kedua sisi ±2,4 + segmen dbdiff penuh ±0,4), realtime ±18 dtk.

| Tambahan sisa M5 (gelombang 3-4) | Perkiraan | Detik |
| --- | --- | --- |
| Skenario reset (`ci.md` 5.5 ±55 dikurangi 18 yang sudah masuk; customize ±19, users ±18, auth ±5, jobs/timeline ±2) | ±35-45 | +410-527 |
| Skenario shared (±65-80 dikurangi ±42 yang sudah masuk) | ±25-40 | +42-66 |
| Skenario realtime (S19 mention/notifikasi, S20) | 0-10 | +0-181 |
| Property password di CI (belum dijalankan `ci.sh`) | 200-600 kasus | +25-75 |
| Pasangan `rust ‖ e2e-oracle` (uji acceptance 3 ±40 dtk di `rust`; spec admin ±9 di `e2e-oracle`) | rust ±236, e2e-oracle ±214-259 | +0-64 |
| `backup-rt` (O8, berpasangan dengan `difftest`), `rust-db`, `e2e-karat` | latar | ±0 |
| **Jumlah** | | **+477-913** |

**Proyeksi: ±2.615-3.051 dtk (±43,6-50,9 menit)**, di atas ambang 42 menit M5-D4 (dan di atas anggaran 45 menit untuk
sebagian besar rentang). Penghematan yang belum dihitung: perbaikan `scheduled_job_type_stop` (pemilik S11) hingga
-150 dtk; O2b -70..-110 dtk; O5 -100..-120 dtk (`end_pause` terukur 119,2 dtk). Dengan perbaikan skenario dan O2b:
±40,0-46,6 menit; ditambah O5: ±38,0-44,6 menit.

**Jalur bersyarat M5-D4 dipicu** (agen gerbang tidak memutuskan):

- **Usulan `G2-fix-c` (gelombang 3): O2b profil Cargo `ciopt`**. Isi: profil `[profile.ciopt]` turunan `dev` dengan
  `opt-level = 2`, `debug-assertions = true`, `overflow-checks = true` (perilaku panik dan cek overflow sama dengan
  binary uji), `incremental = false`; `scripts/difftest.sh` dan `scripts/e2e-karat.sh` memakai `target/ciopt/karat`
  bila `KARAT_CI_PROFILE=ciopt` (bawaan di `ci.sh full`), dibangun di latar selama self-check (binary Karat baru
  dipakai mulai oracle vs Karat, jadi build tidak di jalur kritis bila ≤ durasi self-check ±1.045 dtk); uji negatif:
  run yang dipaksa memakai binary basi (mtime lebih tua dari HEAD) ditolak; baris `history.tsv`
  `difftest:profil ciopt <dtk build>`. Risiko: disk root (artefak profil kedua ±3-5 GB; `/` 9,9 GB bebas, ambang
  berhenti build 6 GB) sehingga `target/ciopt` sebaiknya di `/mnt` (`CARGO_TARGET_DIR` khusus profil) atau
  `prune-target` menyertakan profil itu; perebutan CPU dengan self-check (`CARGO_BUILD_JOBS=4`). Hemat ±70-110 dtk
  (`ci.md` 7.1). Pemilik: `scripts/ci.sh`/`Cargo.toml` (ORCH menentukan agen).
- **Draft ADR O6**: [`docs/adr/0009-oracle-kedua-self-check-o6.md`](../adr/0009-oracle-kedua-self-check-o6.md)
  (status draft; opsi A tanpa O6, B oracle kedua untuk self-check, C ubah anggaran; rekomendasi A lalu ukur di G3).
- Proyeksi milestone (bagian 7) dan U3 dibawa ORCH ke user.

**`rust` vs `e2e-oracle`**: `rust` 196 dtk vs Playwright oracle latar 124 dtk; `rust` tetap penentu pasangan, uji
berat `karat-db:schema_db` sudah di tahap latar `rust-db` (O8, S3b).

## 7. Pemantauan ambang 3x (plan bagian 8) dan proyeksi milestone

`python3 -I scripts/report/loc.py stages ea969cd..06a6872` (gelombang 2: semua commit sesudah penutupan gelombang 1
sampai sebelum G2; produksi = sebelum `#[cfg(test)]` pertama, data `crates/**/data/` tidak dihitung), ditambah
shell/Python dari `git show --numstat` commit bertanda tahap. Rasio = baris produksi bertambah terhadap batas atas tabel
bagian 8.

| Tahap | Produksi nyata (+/-) | Batas atas plan | Rasio | Uji nyata | Uji plan | Catatan |
| --- | --- | --- | --- | --- | --- | --- |
| S3b | 482 Rust harness (-114) + 485 shell (-91) = 967 | 550 | 1,76x (bersih 1,39x) | 232 | 400 | harness; di bawah rasio harness M4 2,4x |
| S9 | 1.842 (-145) + 14 harness | 1.800 | 1,03x | 713 + 51 | 800 | |
| S10 | 2.504 (-115) + harness 204 + shell 81 = 2.789 | 2.500 (termasuk harness) | 1,12x | 1.530 + 80 | 1.000 | uji 1,6x |
| S11 | 2.059 (-22) | 1.800 | 1,14x | 939 | 1.000 (+ korpus) | |
| S12 | 1.718 (-47) | 1.900 | 0,90x | 724 | 1.200 (+ golden) | |
| S13 | 2.557 (-18) | 1.500 (+ data Unicode) | **1,70x** | 1.703 | 950 | 31 pemeriksaan `validate_fields` dengan pesan persis; uji 1,8x |
| S14 | 3.643 (-63) | 2.000 | **1,82x** | 579 | 1.100 | tertinggi gelombang 2; DocShare/ToDo/assign/Notification Log/follow/Comment generik lebih besar dari perkiraan |
| S15 | 2.522 (-62) | 2.000 (+ data ±600) | 1,26x | 420 | 1.100 | |
| **Gelombang 2 (S3b, S9-S15)** | **18.111** | 14.050 | **1,29x** | 6.971 | 7.550 | |
| G1-fix / G1-fix-b (di luar tabel bagian 8) | 364 (-181) + 77 shell / 137 + 16 harness + 75 shell | - | - | 487 / 237 | - | sisa review G1 (K-M5-21) |
| ORCH (bootstrap gelombang 2) | 105 Rust + 480 shell/Python | - | - | 184 | - | baris owners, `ci.sh`/alat laporan |

Tidak ada tahap > 3x; di atas 1,5x: S3b (harness, 1,76x kotor), S13 (1,70x), S14 (1,82x). **Kumulatif M5** (gelombang 1
±14,4 ribu terhadap 10.650 + gelombang 2 ±18,1 ribu terhadap 14.050): ±32,5 ribu terhadap 24.700 = **1,32x** (gelombang
1: 1,35x; kalibrasi M4 1,37x). **Proyeksi milestone** dengan rasio kumulatif terhadap batas atas plan: kode M5 ±43 ribu
x 1,32 = ±56,8 ribu baris, / 5,8 ribu per H = ±9,8 H, ditambah ±0,5-0,8 H jendela/CI = **±10,3-10,6 H**, tetap di atas 9
H: ORCH membawa U3 (jadwal ulang S23) ke user (K-M5-1, plan bagian 8; sama dengan proyeksi G1 ±10,5-10,8 H).

## 8. Butir unchecked review G1 (review-g1.md 4.3, langkah 5)

| Butir | Status G2 | Bukti |
| --- | --- | --- |
| A1 | **checked** | `interfaces.md` dicocokkan dengan HEAD `4eb86c7` (`fcd0ac3`): bagian 6 memuat `ZxcvbnError::Internal` (G1D-4), bagian 7/11 (G1A-3) tetap, antarmuka gelombang 2 S9/S12/S13/S14 bagian 10 cocok, bagian 12 aditif |
| A4 | **sebagian** | DEV-46 mencakup `remove_attach` (K-M5-23, `file_api.rs:remove_attach`, skenario `write/file/remove_attach_non_str`) dan `assign_to` (`timeline/assign_to.rs:remove_one`, uji `dev46_remove_nama_int_tanpa_efek`): checked. Uji yang gagal bila pagar `get_open_count` (`notifications.rs:linked_document_counts` `name_comparable`) dicabut **belum ada**: langkah `nama int 1 pada User` di `read/misc/get_open_count` sama di kedua sisi juga tanpa pagar (Karat mengikat nama sebagai teks), jadi tidak menangkap pencabutan. Pemilik uji DB (R0A-3 "Sisa") diputuskan ORCH |
| A15 | **checked** | `read/misc/get_open_count` langkah G1A-1 (items tanpa fieldname, child table, DocType tidak ada `KT Nonexistent`, Single) lulus self-check 3/3 (W3) dan oracle vs Karat (W4, bagian 3) |
| B3 | **checked** | `node e2e/scripts/target-kind-selftest.ts` 43/0: `E2E_TARGET_KIND=oe` dengan URL 8020 gagal, `dbQuery` menolak multi-statement (dua kasus); dijalankan juga tahap `rust` `ci.sh` |
| B5 | **checked** | `SANDBOX_HEARTBEAT_MAX=99999 scripts/oracle-sandbox.sh heartbeat` ditolak "harus bilangan bulat 1-900" (`heartbeat_env_ok`) |
| B7 | **checked** | `ci.sh` `check_roundtrip_base`: `ROUNDTRIP_SCHEMA_BASE` dari env ditolak kecuali `KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1` dan dicatat `difftest:roundtrip-base` (S3b) |
| B8 | **checked** (risiko sisa tetap) | `ci-stats.py --self-test` 0 gagal (spec peta hilang = `belum ada`, semua dilewati = `dilewati`, G1B-1 G1-fix-b), `ci-e2e-report-test.sh` 105/0; baris `acceptance:<n>` `ci.sh full` G2 (bagian 6). Risiko sisa batas H9 per byte (`E2E_H9_MARK`) tetap seperti dicatat review |
| C7 | **checked** | siklus `InlinePending` (`inline.rs`, G1C-1) dengan uji `dedup_sesudah_rollback_diterima_{after_commit,langsung}`; uji dedup `RedisJobQueue` `queue.rs:dedup_seperti_test_auto_job_dedup` (S10); lulus di `make check` |
| C11 | **checked** | `karat-cli/src/lib.rs` (G1C-3): `main.rs` mencetak `Error: {e:#}`, galat dalam tercetak sekali (uji CLI di `make check`) |
| C15 | **checked** | `THIRD_PARTY_NOTICES.md` entri filelock 4.2.12 MIT (G1C-2, K-M5-26) |
| D1 | checked (W5b) | seed baru `fb3bdc54e8` 600/600; seed gagal review G1 `d14e5eed01` 300/300 dan `7e57c0de42` 600/600 sesudah G1-fix; catatan review D1 tetap: korpus property tidak mengirim `user_data` eksplisit dan membuang karakter kontrol (cakupan, bukan selisih; pemilik generator property S6 atau S24) |
| D2 | **checked** | `scripts/gen-zxcvbn-data.sh --check` (container sandbox `--rm --network none`): data, vektor emas, dan casing sama dengan image oracle; `unicode_exhaustive`: 1.112.064 code point, beda 0 |
| D3 | **checked** | `ZxcvbnError::Internal` di `interfaces.md` bagian 6; `password_policy.rs` menjadikannya 500 internal, dan sejak S9 status ≥ 500 menulis snapshot Error Log (`pipeline.rs:register_error_snapshot`, antrean `insert_queue_for_Error Log`). Tidak ada uji ujung-ke-ujung untuk Internal (tidak terjangkau tanpa data rusak) |
| D15 | **checked** | kepala `write/auth/login_fail_cold_cache.yaml` menjelaskan dbdiff `off` (DEV-54) dan tulisan yang tidak dibandingkan; 5 `db_check` menggantikannya; self-check 3/3 (W3) |
| E5 | **checked** | `crates/karat-difftest/src/guard.rs` menjaga seed v5 di luar `tabKT*` (K-M5-28, G1E-3); `seed-docs.txt` memuat 43 baris `kt5` |
| E11 | **checked** | `read/fixture/v5_getdoc` lulus self-check 3/3 (W3) dan oracle vs Karat (W4, bagian 3) |
| E13 | **checked** | guard S-DOC-12 menyebut DocType fixture `Karat Fixtures`, `V4`, `V5` Plain; guard S-META-09 menyebut 10 Property Setter v5 KT Customized tanpa Date/Datetime/Time [O DB, G1E-2] |

## 9. Isu terbuka

1. **Keputusan ORCH/user (bukan wewenang agen gerbang)**:
   - U3 (jadwal ulang S23): proyeksi milestone ±10,3-10,6 H > 9 H (bagian 7); ORCH membawa ke user.
   - U4 b: jangkar ulang Attachment Queue dan widget Custom Workspace ke M6 diterapkan di registri (`4eb86c7`) atas
     dasar "usulan diterima ORCH"; putusan final user sebelum penutupan M5.
   - G1-fix Isu 2: login `administrator` berpinggiran U+001C-U+001F (Karat fail-closed, oracle `str.strip`): baris DEV
     baru atau perbaikan paritas M7 (handoff-g1fix bagian "Registri").
   - A4 sisa (R0A-3 "Sisa"): uji DB yang gagal bila pagar DEV-46 `get_open_count` dicabut; pemilik ditentukan ORCH
     (bagian 8).
2. **Runner (pemilik `runner.rs` gelombang 3)**: realtime terhadap OE butuh runner membaca `DIFFTEST_ORACLE_SOCKETIO`
   (handoff-s10, s14, s03b): kini handshake socket.io diarahkan ke gunicorn OE (404/500), jadi langkah realtime
   (`write/bulk/submit_cancel`, `submit_error_log`, `desk/realtime/timeline_assign_events`, lima skenario S3b) hanya
   bisa dibandingkan terhadap oracle hidup di jendela gerbang (G2: bagian 3). Langkah `redis_check` (permintaan S9)
   belum ada.
3. **K-M5-27 konsolidasi tabel Unicode (dinilai G2, tidak dikerjakan)**: kini tiga sumber data CPython 3.14.8/Unicode
   16.0.0 yang dibangkitkan terpisah: `crates/karat-zxcvbn/data/unicode.json` + `unicode_case.json` (`gen-zxcvbn-data.sh`,
   S6/G1-fix, dicek eksaustif), `crates/karat-core/data/unicode_tables.rs` (S13, predikat `isalpha`/`isdecimal`/
   `isdigit`/`isnumeric`, tanpa nilai digit dan casing), dan `CASEFOLD_SPECIAL` di `permission_manager.rs` (S15).
   Usulan: satu generator dan satu modul data di `karat-core` (predikat, casing, casefold, nilai digit) dengan cek
   eksaustif seperti `gen-zxcvbn-data.sh --check`, dikerjakan di luar jalur kritis M5 (S24 atau M7); sampai itu ketiga
   tabel tetap konsisten karena versi Unicode sama dan masing-masing diuji terhadap CPython image oracle.
4. **ORCH (berkas tanpa pemilik gelombang 2)**: `scripts/karat-env.sh` dengan `FORCE=1` mengganti `var/assets` walau
   tag sama (`rm -rf` + `mv`), sehingga bind mount `var/assets` OE agen lain basi (insiden S3b 15 Des 13.25,
   handoff-s03b "Progres"); usulan: tidak mengganti bila tag sama, atau OE mengikat salinan aset sendiri. Rentang port
   OE: pagar TS `E2E_TARGET_KIND=oe` 19700-19999 vs `oracle_kind` Rust 19700-19799 (handoff-keputusan); pola nama DB
   `oracle-sandbox.sh` untuk tahap `G<n>-fix-<x>`.
5. **Paritas dan biaya `write/jobs/scheduled_job_type_stop` (S11, M5, tidak bergerbang di M4; pemilik S11 atau
   gelombang 3)**: diperiksa G2 di jendela (self-check OE tidak pernah dijalankan S11, handoff-s11 baris OE). Oracle hidup
   konsisten di semua run (W3 3/3 dan W4): langkah 7 (PUT `cron_format` `0 0 31 2 *`) menyimpan dokumen, lalu
   serialisasi respons `frappe.response.data` memanggil properti `next_execution` -> `croniter` `CroniterBadDateError`
   -> `TypeError: Type is not JSON serializable: ScheduledJobType` (`frappe/utils/response.py:json_handler`, log
   `karat-oracle-backend-1`), sehingga respons 500 tanpa `exc_type` dan transaksi request itu tidak di-commit maupun
   di-rollback; kunci baris `rcp9602nlc` tertahan, jadi langkah 8 oracle menunggu `innodb_lock_wait_timeout` 50 dtk lalu
   500 `QueryTimeoutError` (1205). Karat: langkah 7 500 JSON `CroniterBadDateError`, langkah 8 200, sehingga langkah
   7-10 dan dbdiff berbeda. Ini bug upstream yang terlihat dari luar; meniru kunci tertahan tidak masuk akal, jadi
   pemilik memilih: baris DEV baru (Karat 500 JSON dan transaksi dilepas) plus langkah 7-8 yang tidak bergantung pada
   kunci tertahan, atau meniru bentuk respons 500 tanpa `exc_type` saja. Biaya ±105 dtk per run self-check berasal dari
   dua kali tunggu kunci 50 dtk (bukan pencarian croniter).
6. **Kosmetik harness**: baris `difftest:myisam laporan ... (tidak bergerbang)` tetap dicetak dengan hitungan 0 walau
   mode W4 kini bergerbang (`MyisamMode::Gate` bawaan sejak S9); teksnya bisa menyebut mode (pemilik `main.rs`).

## 10. Catatan untuk gelombang 3

1. **Skenario M5 yang masih gagal oracle vs Karat (bergerbang mulai gerbang M5)**, semuanya D-4 501 milik tahap
   gelombang 3/4 kecuali satu (bagian 3 W4): `write/harness/ddl_index`, `ddl_modify`, `ddl_reset` (simpan Property
   Setter/Custom Field, S16); `read/perm/website_shared` langkah 2 (`getdoc` User lewat share, controller User S17);
   `read/filter_shape/between_non_ascii` (`getdate` dateutil, S23) dan `write/naming/review_dnr_sanitize_column_upper`
   (`sanitize_column` sqlparse S-META-09, S23); serta `write/jobs/scheduled_job_type_stop` (S11, paritas, bagian 9
   butir 5). Sisa 57 skenario M5 lulus oracle vs Karat di ketiga putaran W4.
2. **Pola urutan Permission Manager**: `get_permissions` tanpa role memakai `order_by="permlevel"`, jadi baris
   Custom DocPerm baru (nama hash) dengan permlevel sama berurutan acak di oracle. Skenario S16/S17/S18 yang menambah
   lebih dari satu baris pada permlevel yang sama memakai `unordered: ["body.message", ...]` (pola `5090466`);
   urutan baris snapshot tetap deterministik.
3. **Spec `@M5` di luar proyek Playwright**: `e2e/tests/error-log.spec.ts` (S9) tidak cocok dengan proyek mana pun di
   `e2e/playwright.config.ts` (`desk-*.spec.ts`, `www-*.spec.ts`), jadi tidak dijalankan `ci.sh`; G2 menjalankannya
   lewat konfigurasi scratch (bagian 3). Penambahan proyek tetap milik S24 (permintaan handoff-s09). Spec acceptance
   baru gelombang 3 sebaiknya bernama `desk-*.spec.ts` supaya langsung masuk proyek `desk`.
4. **Kerangka berjalan acceptance 4b dan 2a** (bagian 3, spec sementara G2 yang tidak di-commit): di Karat, sidebar
   form `.add-assignment-btn` -> dialog "Add to ToDo" -> "Assign to me" menghasilkan avatar di `.assignments` dan
   baris linimasa "self assigned this task"; Permission Manager `/desk/permission-manager/KT Simple` -> "Add A New
   Rule" -> role `KT Manager` -> baris tabel baru. Langkah ini bisa langsung dipakai S19 (`desk-timeline-*`) dan
   S18 (`desk-user-role`/Permission Manager); pembersihan memakai dokumen `e2e-` dan `remove` Custom DocPerm.
5. **Realtime terhadap OE**: sampai runner membaca `DIFFTEST_ORACLE_SOCKETIO` (bagian 9 butir 2), langkah realtime
   tahap gelombang 3 (S19 mention/notifikasi, S20 Submission Queue) hanya bisa dibandingkan terhadap oracle hidup di
   jendela gerbang G3.
6. **Penjaga oracle hidup**: `scheduled_job_type_stop` di oracle hidup meninggalkan transaksi tertahan sampai koneksi
   worker gunicorn itu dipakai lagi (bagian 9 butir 5). Skenario lain yang menyentuh properti Scheduled Job Type
   dengan cron tanpa tanggal berikut akan menahan kunci yang sama; jangan menambahnya sebelum pemilik S11 memutuskan.

## 11. Lingkungan dan pembersihan

- Jendela `G2-wave2` dibuka 18.44 (pid penahan 1000340, token di scratch `m5-g2/window.env`); `.dirty` ditulis saat
  buka (`prev=` kosong). Semua tulis oracle (W1-W8) terjadi di dalam jendela dan diakhiri `ci.sh oracle-final`.
- Karat G2 hanya di 19520 (`karat_m5g2`, `var/sites-karat_m5g2`), lewat `scripts/difftest.sh` (proses dimatikan
  skrip) dan skrip Playwright scratch `m5-g2/karat-pw.sh` (serve + worker, dimatikan `trap`). Port 19525 dan OE
  19792/19892/19992 tidak dipakai; tidak ada container `karat-m5-*` yang dibuat G2; slot `res-lock` hanya
  `playwright` lewat `res-lock run` (dilepas otomatis).
- Redis oracle hanya disentuh `restore_oracle` (FLUSHALL redis-cache di jendela). Redis Karat hanya prefix
  `karat_m5g2|*` dan, di langkah 0, 24 kunci bocor uji DB S11 (`karat_test_s11mm_*`/`karat_test_s11sjt_*`).
- Spec sementara `e2e/tests/g2-skeleton.spec.ts` dan konfigurasi Playwright scratch tidak pernah di-commit; spec
  dihapus sebelum `ci.sh full`.
- Scratch G2 (`/tmp/claude-1001/s/655688306844/scratchpad/m5-g2/`) hanya log, pesan commit, skrip kecil, rekaman
  method, dan konfigurasi Playwright; tanpa rahasia dan tanpa salinan biner.
- **Pembersihan akhir (21.08)**: tidak ada proses `karat`/`karat-difftest`/Playwright milik G2 atau port 19520-19529 dan OE G2 yang tersisa; slot `res-lock` bebas semua. DB `karat_m5g2` dan user `karat_m5g2`@`'%'` di-DROP (`@'10.0.2.1'` tidak ada), tidak ada DB/user `karat_m5*` lain; `var/sites-karat_m5g2` dan `target/difftest/karat-serve-19520.log` dihapus; `flush_karat_redis karat_m5g2` (4 kunci), tidak ada kunci `karat_m5*` atau `karat_test_s1*` di Redis Karat; `DEL socketio_auth_secret` (1). Dokumen `e2e-` di oracle hilang lewat pemulihan `oracle-final`; `tabSessions` 0. Token jendela di scratch dihapus. `df -h /` 9,9 GB bebas (90% terpakai), `/home` 79 GB bebas; `target/` 17 GB. DB dan berkas yang tersisa milik CI bersama: `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`, `var/sites-citest`, `var/sites-difftest`.
