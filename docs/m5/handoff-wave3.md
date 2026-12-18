# Serah terima gelombang 3 M5 (gerbang G3)

Agen gerbang G3 (workflow `wf_a27a395f-ba5`), 18 Desember 2026, mulai 17.13 WIB. Port 19530 (proses kedua 19535; OE
19793/19893/19993), DB `karat_m5g30` (DB OE `karat_m5g30_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G3, M5-D3,
M5-D4, M5-D5 (a, k), M5-D7 d, M5-D22, keputusan K-M5-1..K-M5-46 ([decisions.md](decisions.md)), dan handoff tahap
gelombang 3 (`handoff-s16.md`..`handoff-s21.md`, `handoff-g2fix.md`, `handoff-g2fixb.md`, `handoff-g2fixc.md`,
`handoff-keputusan.md` bagian 12-13 untuk ORCH pra-gelombang 3 dan ORCH pra-G3).

Dokumen ini merangkum gelombang 3 (S16-S21, G2-fix, G2-fix-b, G2-fix-c, ORCH pra-gelombang 3, ORCH pra-G3) dan hasil
G3. Review adversarial G3 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan
agen gerbang).

Agen pertama terbunuh systemd-oomd pukul 17.39 WIB di butir (1) (kompilasi uji `make check`, bersama seluruh sesi VS
Code). Agen lanjutan G3 mulai 20.48 WIB: HEAD `ae62422`, satu perubahan belum di-commit milik G3 (`interfaces.md`, butir
5), DB `karat_m5g30` dan `var/sites-karat_m5g30` pendahulu masih ada (dipakai ulang lewat `karat-env.sh`), tanpa proses,
container, penanda `.dirty`/`.window`, atau penahan res-lock. Sejak catatan ORCH 20.50 setiap perintah berat dijalankan
lewat pembungkus scope systemd `heavy.sh` (MemoryHigh 7G, MemoryMax 9G, `CARGO_BUILD_JOBS=2`).

Memori host (catatan ORCH 18 Des): `CARGO_BUILD_JOBS=2`, satu build besar atau satu `cargo test --workspace` pada satu
waktu, Karat/worker/Playwright/OE dimatikan segera sesudah dipakai, `free -m` diperiksa sebelum build besar.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 17.15: HEAD `5f9c3ec` bersih, tanpa proses tahap atau container `karat-m5-*`, tanpa `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot res-lock bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 15 GB -> 6,4 GB, `/` 11 GB bebas, `/home` 72 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G3 | lanjutan 20.50-21.10 (pendahulu terbunuh oomd di sini 17.39): `heavy.sh make check` rc 0 (1.938 lulus, 0 gagal, 3 diabaikan; satu peringatan manifest `unused dependency fancy-regex` karat-desk, bukan galat), `cargo deny` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `oracle_methods` 4/0, `commit-own-test` 874/0, `res-lock --self-test` 40/0, `check-m4-docs` dan `--final` LULUS, `ci-parallel-test.sh` 156/0; 7 kunci Redis bocor uji (`karat_test_s11mm_*` dari uji DB `karat-desk misc::scheduler` yang gagal di tengah sebelum pembersihan, `karat_test_jobs_*` 2,9 hari) dihapus per kunci; permintaan S21 ke pemilik `ci.sh`: `ci_db_test_env` mengekspor `KARAT_TEST_DB_ROOT_PASSWORD` sehingga `backup_restore::bolak_balik_db` tidak lagi dilewati di CI (commit ini); permintaan registri/Notice/uji integrasi pendahulu di `fd8b171`, `ae62422`; self-test harness `--repeat 2` di jendela (W2) | `fd8b171`, `ae62422`, commit ini |
| (2) Di luar kunci: uji acceptance 3 x3, spec 1/2/4 `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, penutup S18 | Karat-saja selesai 21.31 (bagian 2): spec acceptance 1, 2, 4 `TARGET=karat` dua proses (A 19530, B 19535, worker; `KARAT_MILESTONE=M5`) `--repeat-each=3` **27/27 lulus** (5,7 menit), spec `@M5` lain (`desk-password`, `desk-jobs-scheduler`, `error-log`) **15/15**, 0 `Karat M1:`/0 5xx di log A, B, worker; penutup S18 (`desk-user-role` + `desk-my-settings` 9/9); self-check Karat-vs-Karat penuh `--milestone M4` **659/659 lulus**, 6.671 PASS, 0 FAIL (1.567 dtk badan, 26 menit). Uji acceptance 3 x3 dijalankan berpasangan dengan e2e-oracle di jendela (W5) karena tahap e2e-oracle menulis oracle | commit ini |
| (3) Jendela `G3-wave3` | belum | |
| (4) Notice, registri multi-tahap (termasuk AREA CLI), Upstream map | selesai 17.55 (bagian 5): `THIRD_PARTY_NOTICES.md` (BeautifulSoup pindah ke `karat-core/src/html/soup.rs`, bagian markdown2 2.5.5 diperiksa ulang dari image oracle), `docs/stubs.md` (AREA CLI; S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-21, S-HTTP-24, S-PERM-01), `docs/deviations.md` (DEV-37 S17, DEV-14 disegarkan), `docs/upstream-map.md` (enam baris S16-S21) | commit ini |
| (5) `interfaces.md` dicocokkan dengan HEAD | selesai 20.58 (bagian 13 baru `interfaces.md`): 165 nama aditif gelombang 3 (G2-fix, G2-fix-b, G2-fix-c, S16-S21, ORCH pra-G3) ada di `crates/` (skrip grep `pub`), 97 nama blok kode bagian 1-10 ada; satu-satunya signature lintas tahap yang berubah `SiteQueue::truncate_failed(limit, now_ms)` (G2-fix-b); `run_onload` dibuang (K-M5-43); `root_params`, `make_new_doc`, `FreshRead`/`Fill` privat sesuai teks | commit ini |
| (6) Butir unchecked review G2 (review-g2.md 4.3) | belum | |
| (7) Pemantauan ambang 3x dan proyeksi milestone | belum | |
| (8) Handoff gelombang 3 lengkap | belum | |
| (9) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| W1 Buka jendela `G3-wave3`, pemulihan dan verifikasi pembuka | 21.32 | 21.33 | `oracle_window_begin G3-wave3`: pid penahan 1113783, token di scratch `m5-g3b/window.env`, `.dirty` ditulis (`prev=` kosong). Sebelum pemulihan: `tabSessions` 1, `tabUser` Administrator `last_active` 16.49 (`10.0.2.1`), sesuai catatan sisa review G2 dan run ORCH/tahap. `restore_oracle` cepat 2,8 dtk (6 DML), `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, `karat_pristine` cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 21.32 | 21.34 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: **22/22** (11 skenario x 2, termasuk `ddl_*`, `settle_job`, `settle_job_karat`), 94 PASS, 0 FAIL, 0 DEV, 83 dtk |
| W3 Self-check semua skenario `milestone: M5` (127) `--repeat 3` berpemulihan (gerbang flake M5-D3; memuat skenario reset/ddl gelombang 3 S16-S21 dan G2-fix*) | 21.35 | 22.07 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only-exact <127 skenario M5> --repeat 3`: **380/381**, 3.962 PASS, 1 FAIL, 0 DEV, 1.934 dtk (reset 390 kali 325 dtk; tunggu job 1.026 kali 495 dtk, 291 dari memo O3; 5xx tiruan oracle 41, 501/5xx khusus Karat 0). Satu-satunya gagal: `read/perm/mask_filter` (G1-fix/G2-fix) putaran 1/3 langkah 20 (`group_by` alias LOCATE atas `masked_note`, `order_by: c desc`): grup p=1 dan p=null ber-COUNT sama bertukar tempat antara oracle sisi A dan B (urutan seri tidak ditentukan MariaDB). Semua 70 skenario gelombang 3 (S16-S21, G2-fix, G2-fix-b, G2-fix-c) dan skenario reset/ddl lainnya lulus 3/3. Direktori terberat (badan 3 putaran, dtk): `write/customize` 365, `write/timeline` 257, `write/user` 256, `desk/realtime` 150, `write/auth` 97, `write/jobs` 83 |
| W3b Perbaikan harness `read/perm/mask_filter` | 22.08 | 22.09 | langkah 20 kini `unordered: ["body.message"]` (isi tiap grup tetap dibandingkan; pola `5090466`, K29/K31); `karat-difftest --check` lulus; self-check `--repeat 5` **5/5**, 150 PASS |
| W4 Oracle vs Karat penuh `--milestone M4 --property 1000`, profil `dev` (pembanding O2b, memuat daftar oracle vs Karat gelombang 3 dan G2-fix*) | 22.09 | 22.29 | `DIFFTEST_RESTORE=all scripts/difftest.sh --milestone M4 --property 1000` (O4 bawaan, worker Karat menyala, MyISAM `gate`): **rc 0**, 1.178 dtk dinding (badan 1.162 dtk). 659 skenario: 655 lulus, **0 gagal bergerbang**, 4 gagal di atas gerbang: `read/filter_shape/between_non_ascii` dan `write/naming/review_dnr_sanitize_column_upper` (D-4 501 dateutil/sqlparse S23), `write/role/replicate_role` (D-4 501 S-HTTP-21 a, K-M5-45 a), `read/user/getdoc_user_admin` langkah 3, 4, 6 (`last_ip` oracle 10.0.2.1 vs Karat 127.0.0.1, masker `<CLIENT_IP>` tidak dipelajari skenario tanpa `db_check`; W4b); langkah 6.749 PASS, 12 FAIL, 76 DEV; 123/127 skenario M5 lulus; property 1000 lulus (seed `6b61726174`, tidak sah 13). H5: 7 baris D-4 di 3 skenario M5 (laporan); 501 Karat 7, 5xx khusus Karat 0, tiruan oracle 584; MyISAM 0 selisih; `sisi A/B (O4): serentak, 7575 langkah`; reset 198 kali 89 dtk; tunggu job 464 kali 185 dtk; `END_PAUSE` 132 dtk. Direktori terberat (dtk): `desk/realtime` 104, `write/customize` 89, `write/delete` 84, `write/file` 66, `write/timeline` 60 |
| W4b Perbaikan harness `read/user/getdoc_user_admin` (S17) | 22.30 | 22.36 | langkah 6 mendapat `db_check` `tabUser` lima user yang dibaca (`modified`, `modified_by`, `enabled`, `user_type`; baca saja tidak menulis User), yang membuat runner mempelajari IP klien tiap sisi dari login setup Administrator sehingga `last_ip` dibandingkan lewat `<CLIENT_IP>`. Bukti: subset berurutan `read/fixture/v5_users` + `read/perm/website_user` + skenario ini (kedua sisi `last_ip` terisi) oracle vs Karat versi lama **GAGAL** langkah 3, 4, 6 persis seperti W4, versi baru **LULUS** 3/3 skenario; self-check `--repeat 3` 9/9 |
