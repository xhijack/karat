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
lewat pembungkus scope systemd `heavy.sh` (MemoryHigh 7G, MemoryMax 9G, `CARGO_BUILD_JOBS=2`). Agen lanjutan selesai
19 Desember 2026 ±01.10 WIB; HEAD kode akhir saat itu `89a67b8`. Agen lanjutan ke-2 (19 Des 01.06-±02.40 WIB) menutup
G3-fix-d dan menjalankan `ci.sh full`; HEAD kode akhir G3 kini `0862187`.

Agen lanjutan ke-2 G3 mulai 19 Desember 2026 01.06 WIB: HEAD `11f4b9a` bersih, tanpa proses, container `karat-m5-*`,
penahan res-lock, `.dirty`, atau `.window`; jurnal user tidak mencatat pembunuhan systemd-oomd sesudah 17.39 (18 Des).
Sisa kerja saat mulai: G3-fix-d (P1 oracle) lalu `ci.sh full` M4 untuk HEAD kode akhir; keduanya selesai (tabel
"Lanjutan ke-2" di bawah tabel Progres, W11-W13).

Memori host (catatan ORCH 18 Des): `CARGO_BUILD_JOBS=2`, satu build besar atau satu `cargo test --workspace` pada satu
waktu, Karat/worker/Playwright/OE dimatikan segera sesudah dipakai, `free -m` diperiksa sebelum build besar.

**Status G3: selesai (semua syarat lanjut terpenuhi).** `KARAT_MILESTONE=M4 scripts/ci.sh full` **LULUS** untuk HEAD
`6105dda` (kode akhir `0862187`, G3-fix-d): `20261218T182316Z total ok 3100s` (bagian 6). Dua run sebelumnya untuk
`811124a` gagal oleh P1 sisi oracle; penyebabnya ditemukan dan diperbaiki di harness (`0862187`: satu insert pemanasan
hanya menghangatkan satu dari dua worker gunicorn oracle; bagian 6 dan 9). Proyeksi CI ±48-51 menit > 45 menit (maks
terukur 3.100 dtk termasuk kompilasi satu kali 126 dtk; ADR 0009 diperbarui, usulan O5; keputusan B/C ke ORCH dan
user).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 17.15: HEAD `5f9c3ec` bersih, tanpa proses tahap atau container `karat-m5-*`, tanpa `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot res-lock bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 15 GB -> 6,4 GB, `/` 11 GB bebas, `/home` 72 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G3 | lanjutan 20.50-21.10 (pendahulu terbunuh oomd di sini 17.39): `heavy.sh make check` rc 0 (1.938 lulus, 0 gagal, 3 diabaikan; satu peringatan manifest `unused dependency fancy-regex` karat-desk, bukan galat), `cargo deny` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `oracle_methods` 4/0, `commit-own-test` 874/0, `res-lock --self-test` 40/0, `check-m4-docs` dan `--final` LULUS, `ci-parallel-test.sh` 156/0; 7 kunci Redis bocor uji (`karat_test_s11mm_*` dari uji DB `karat-desk misc::scheduler` yang gagal di tengah sebelum pembersihan, `karat_test_jobs_*` 2,9 hari) dihapus per kunci; permintaan S21 ke pemilik `ci.sh`: `ci_db_test_env` mengekspor `KARAT_TEST_DB_ROOT_PASSWORD` sehingga `backup_restore::bolak_balik_db` tidak lagi dilewati di CI (commit ini); permintaan registri/Notice/uji integrasi pendahulu di `fd8b171`, `ae62422`; self-test harness `--repeat 2` di jendela (W2) | `fd8b171`, `ae62422`, `0589c43` |
| (2) Di luar kunci: uji acceptance 3 x3, spec 1/2/4 `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, penutup S18 | Karat-saja selesai 21.31 (bagian 2): spec acceptance 1, 2, 4 `TARGET=karat` dua proses (A 19530, B 19535, worker; `KARAT_MILESTONE=M5`) `--repeat-each=3` **27/27 lulus** (5,7 menit), spec `@M5` lain (`desk-password`, `desk-jobs-scheduler`, `error-log`) **15/15**, 0 `Karat M1:`/0 5xx di log A, B, worker; penutup S18 (`desk-user-role` + `desk-my-settings` 9/9); self-check Karat-vs-Karat penuh `--milestone M4` **659/659 lulus**, 6.671 PASS, 0 FAIL (1.567 dtk badan, 26 menit). Uji acceptance 3 x3 dijalankan berpasangan dengan e2e-oracle di jendela (W5) karena tahap e2e-oracle menulis oracle | `4bb40a1` |
| (3) Jendela `G3-wave3` | selesai 21.32-01.00 (W1-W10, bagian 3 dan 6): self-test harness, gerbang flake 127 skenario M5 `--repeat 3`, oracle vs Karat penuh (dev, O2b pembanding), spec di oracle tujuh run berpemulihan, `error-log` 3/3, uji acceptance 3 (enam kali lulus), dua run `ci.sh full` M4 (**GAGAL**: P1 oracle; bagian 6), diagnosis P1, verifikasi perbaikan, langkah akhir M5-D5 a dan `oracle_window_end` | `8db96ba`, `04626c2`, `811124a`, `5d682f0`, `89a67b8` |
| (4) Notice, registri multi-tahap (termasuk AREA CLI), Upstream map | selesai 17.55 (bagian 5): `THIRD_PARTY_NOTICES.md` (BeautifulSoup pindah ke `karat-core/src/html/soup.rs`, bagian markdown2 2.5.5 diperiksa ulang dari image oracle), `docs/stubs.md` (AREA CLI; S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-21, S-HTTP-24, S-PERM-01), `docs/deviations.md` (DEV-37 S17, DEV-14 disegarkan), `docs/upstream-map.md` (enam baris S16-S21) | `ae62422` |
| (5) `interfaces.md` dicocokkan dengan HEAD | selesai 20.58 (bagian 13 baru `interfaces.md`): 165 nama aditif gelombang 3 (G2-fix, G2-fix-b, G2-fix-c, S16-S21, ORCH pra-G3) ada di `crates/` (skrip grep `pub`), 97 nama blok kode bagian 1-10 ada; satu-satunya signature lintas tahap yang berubah `SiteQueue::truncate_failed(limit, now_ms)` (G2-fix-b); `run_onload` dibuang (K-M5-43); `root_params`, `make_new_doc`, `FreshRead`/`Fill` privat sesuai teks | `d72d59e` |
| (6) Butir unchecked review G2 (review-g2.md 4.3) | selesai (bagian 8): 13 butir dan A4 sisa review G1 checked; sisa tercatat D6 (`masked_fields`, usulan G3-fix-a) dan A6 (lengan Job/Invalidate hanya tracing) | commit dokumen ini |
| (7) Pemantauan ambang 3x dan proyeksi milestone | selesai (bagian 7): gelombang 3 1,39x, kumulatif 1,34x, tidak ada tahap > 2x; proyeksi milestone ±10,4-11,3 H > 9 H (U3 ke user lewat ORCH) | commit dokumen ini |
| (8) Handoff gelombang 3 lengkap | selesai (dokumen ini, bagian 1-11; ADR 0009 bagian "Pengukuran G3" dan usulan O5) | commit dokumen ini |
| (9) Pembersihan | selesai 01.05 (bagian 11): DB/user/sites/Redis `karat_m5g30*` dibuang, tanpa proses, container, atau worktree sisa; `/` 11 GB bebas, `/home` 61 GB bebas | commit dokumen ini |

**Lanjutan ke-2 (19 Des 2026, dari 01.06 WIB)**

| Butir | Status | Commit |
| --- | --- | --- |
| L1 G3-fix-d diagnosis P1 oracle (OE `g3`, 19793/19893, DB `karat_m5g30_oe`, slot `oe`) | selesai 01.16-01.18: `karat-difftest parallel` kini mencetak `rincian gagal` (`exception` + tiga frame terdalam `exc`). OE segar: P1 46/50, 4x 500 1020 `Record has changed since last read in table 'tabSeries'` di `naming.py:421 getseries`; run kedua 50/50. OE hangat: P1 50/50, lalu `bench execute frappe.clear_cache --kwargs "{'doctype':'KT Series'}"` lalu P1 46/50 (4x 1020 yang sama). Penyebab: satu insert pemanasan hanya menghangatkan satu dari dua worker gunicorn; kelas controller per proses (`model/document.py: get_controller` -> `import_controller` -> `frappe.db.get_value("DocType", …)`) dikosongkan di semua worker oleh `clear_cache(doctype=…)` (`cache_manager.py: clear_doctype_cache` -> `erase_persistent_caches`), mis. `write/perm_manager/*` (Custom DocPerm KT Series, M5, di atas gerbang); request di worker dingin membuka read view sebelum `getseries … FOR UPDATE` (paling banyak 4 = jumlah thread, cocok dengan 3 dan 4 kegagalan run G3) | `0862187` |
| L2 G3-fix-d perbaikan harness | selesai 01.19-01.22: P1 menambah ronde pemanasan serentak (16 insert dilepas bersamaan, minimal 2, maksimal 6 ronde, berhenti di ronde semuanya 2xx; tidak dinilai; P2-P4 tidak berubah; n = 50 dan invarian P1 tetap). Bukti OE: lima siklus `clear_cache(doctype="KT Series")` lalu P1: 50/50 kelima-limanya (ronde 1 12/16, 13/16, 12/16, 15/16, 12/16; ronde 2 16/16). Uji unit `parallel` 9/9, clippy bersih, `docs/difftest.md` "Uji paralel". OE di-`down --drop`, slot dilepas | `0862187` |
| L3 `ci.sh full` M4 untuk HEAD kode akhir (jendela `G3-wave3b`, W11-W13) | selesai 01.23-02.19: **LULUS** `20261218T182316Z` 3.100 dtk; P1 oracle 50/50 dengan ronde pemanasan 1 12/16, 2 16/16 (tanpa ronde serentak run ini akan gagal seperti dua run sebelumnya), P1 Karat 50/50; acceptance 1/2/4 oracle dan Karat ok, acceptance 3 ok I0 9,7 dtk; langkah akhir M5-D5 a dan `oracle_window_end` (bagian 6) | `6105dda` (baris W11-W13 sebelum langkah) |
| L4 Handoff dan ADR 0009 (tabel "Pengukuran G3"), pembersihan | selesai ±02.40 (bagian 6, 9, 11) | commit dokumen ini |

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
| W5a `ci.sh rust e2e-oracle` (acceptance 3 berpasangan dengan e2e-oracle) untuk `04626c2` | 22.32 | 22.37 | `20261218T153211Z` **GAGAL** di `rust`: `karat-meta --test dbutil_db` `dbutil_sama_dengan_oracle` (`get_singles_dict` System Settings `modified` 22.34 vs snapshot) karena `scheduler_two_procs` (berjalan di `rust` sebelum `karat-meta` bila `rust-db` tidak ikut) menulis System Settings lewat `karat scheduler enable/disable` tanpa mengembalikannya; e2e-oracle ok (27 lulus, 2 dilewati), `oracle-final` ok. Diperbaiki `811124a` (bukti terarah di DB pribadi: acceptance 3 ok lalu `dbutil_db` 2/2) |
| W5b-W5d `ci.sh rust e2e-oracle` x3 untuk `811124a` | 22.42 | 23.01 | `20261218T154208Z`, `20261218T154846Z`, `20261218T155514Z`: **LULUS** ketiganya (384-390 dtk); acceptance 3 ok (I0 9,5/10,0/10,0 dtk), `bolak_balik_db` jalan (`0589c43`); acceptance 1/2/4 oracle ok; `.dirty` ditulis ulang (`mark_dirty.sh`) sebelum tiap run sesudah `oracle-final` |
| W6 `error-log.spec.ts` oracle `--repeat-each=3` (konfigurasi scratch, proyek `g3-m5`) | 23.01 | 23.02 | **3/3** lulus (21 dtk), penjaga counter: tidak ada yang bergeser |
| W7 `KARAT_MILESTONE=M4 scripts/ci.sh full` untuk `811124a` | 23.03 | 23.51 | `20261218T160317Z` **GAGAL** 2.869 dtk: hanya P1 oracle 47/50 (3x 500 `QueryDeadlockError` oracle; Karat 50/50); self-check 659/659, oracle vs Karat 0 gagal bergerbang (di atas gerbang 122/127), build `ciopt` dingin 752 dtk; bagian 6 |
| W7b `ci.sh full` ulang untuk `811124a` | 23.55 | 00.44 | `20261218T165509Z` **GAGAL** 2.960 dtk: `rust` merah (`dbdiff_db` `reset_kills_idle_transaction_holding_locks` 1205) dan P1 oracle 46/50; self-check 659/659, oracle vs Karat 0 gagal bergerbang (124/127 di atas gerbang); bagian 6 |
| W7c Diagnosis P1 oracle | 00.45 | 00.50 | `karat-difftest parallel --target oracle --variant p1 --n 50` (`DIFFTEST_RESTORE=all`, token jendela): 4/4 lulus sesudah pemulihan; self-check 12 skenario tulis shared gelombang 3 lalu P1 3/3; self-check `write/user_permission/*` + `www/update_password_*` lalu P1 3/3; tidak ada job worker oracle selama P1 run W7b. Pengukuran cache `INNODB_TRX` di DB scratch `karat_m5g30_trx` (di-DROP) |
| W8 Verifikasi `5d682f0` (empat skenario User, race job `create_contact`) | 00.49 | 00.52 | self-check `--repeat 3` **12/12** (105 PASS), oracle vs Karat `--repeat 3` **12/12** (105 PASS, Karat dev 19530) |
| W9 `ci.sh rust e2e-oracle` untuk HEAD kode akhir `89a67b8` | 00.53 | 01.00 | `20261218T175336Z` **LULUS** 394 dtk: `rust` 390 dtk (`dbdiff_db` 7/7), acceptance 3 ok (I0 10,0 dtk), acceptance 1/2/4 oracle ok |
| W10 Langkah akhir M5-D5 a, tutup jendela | 01.00 | 01.00 | `restore_oracle` 1,4 dtk, verify-v5 `JUMLAH BEDA 0`, counter 94 sama, berkas cocok, `karat_pristine` cocok manifest, `reset-db --verify-only` sama, `tabSessions` 0; `oracle_dirty_clear`; `oracle_window_end` (pid 1113783 selesai); tanpa `.dirty`/`.window` |
| W11 (lanjutan ke-2) Buka jendela `G3-wave3b`, pemulihan dan verifikasi pembuka | 01.22 | 01.23 | `oracle_window_begin G3-wave3b`: pid penahan 1726699, token di scratch `m5-g3c/window.env`, `.dirty` ditulis (`prev=` kosong). Sebelum pemulihan oracle masih pristine dari W10. `restore_oracle` 1,5 dtk (0 DML), `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, `karat_pristine` cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W12 `KARAT_MILESTONE=M4 scripts/ci.sh full` untuk HEAD `6105dda` (kode akhir `0862187`, G3-fix-d) | 01.23 | 02.19 | `20261218T182316Z` **LULUS** 3.100 dtk lewat `heavy.sh` (bagian 6): self-check 659/659, oracle vs Karat 0 gagal bergerbang (di atas gerbang 124/127: tiga D-4 yang sudah dirute), dbdiff penuh LULUS, **P1 oracle 50/50** (`pemanasan serentak` ronde 1 12/16, ronde 2 16/16), P1 Karat 50/50, P2-P4 ok, roundtrip ok, `oracle-final` ok (verify-v5 0, counter 94 sama, berkas, verify-only, `.dirty` dihapus) |
| W13 Langkah akhir M5-D5 a, tutup jendela | 02.19 | 02.19 | `.dirty` ditulis ulang (`m5-g3c/mark_dirty.sh`) lalu `restore_oracle` 1,4 dtk, verify-v5 `JUMLAH BEDA 0`, counter 94 sama, berkas cocok, `karat_pristine` cocok manifest, `reset-db --verify-only` sama, `tabSessions` 0; `oracle_dirty_clear`; `oracle_window_end` (pid 1726699 selesai); tanpa `.dirty`/`.window`. Lama jendela 57 menit |

## 1. Pemeriksaan awal (langkah 0)

- Agen pertama (17.13-17.15): `git status --short` kosong di HEAD `5f9c3ec`; tidak ada proses tahap (`karat
  serve`/`worker`/Playwright/`karat-difftest`), container `karat-m5-*`, `/tmp/karat-oracle.lock.dirty` atau `.window`;
  semua slot `res-lock` bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, worktree tambahan, atau
  `target/wip/`. Prune awal yang diizinkan untuk gerbang: `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`,
  `target/debug` 15 GB -> 6,4 GB; `df -h /` 11 GB bebas, `/home` 72 GB bebas.
- Agen lanjutan (20.48): HEAD `ae62422`, satu perubahan belum di-commit milik G3 (`docs/m5/interfaces.md`, butir 5); DB
  `karat_m5g30`, user `karat_m5g30@'%'`, dan `var/sites-karat_m5g30` pendahulu dipakai ulang lewat `FORCE=1
  KARAT_DB=karat_m5g30 KARAT_SITES_DIR=var/sites-karat_m5g30 scripts/karat-env.sh`; pristine pribadi
  `karat_m5g30_pristine` dibuat dan dicek cocok `fixtures/pristine-v5.sums`. Tidak ada penahan `res-lock` yatim. `df -h
  /` 11 GB bebas, `/home` 63 GB bebas; `target/debug` 16 GB (dibangun ulang oleh `make check` pendahulu).
- Redis Karat (127.0.0.1:6320): 7 kunci bocor uji, `karat_test_s11mm_*` (uji DB `karat-desk misc::scheduler` yang gagal
  di tengah sebelum pembersihan pada run agen lain; A9 hanya ditaati di jalur lulus) dan `karat_test_jobs_*` (umur 2,9
  hari); dihapus per kunci (`DEL`), tanpa `FLUSHALL`.

## 2. Syarat lanjut G3 (plan bagian 3.3) dan bukti Karat-saja (langkah 2)

| Syarat | Hasil |
| --- | --- |
| `ci.sh full` M4 lulus | **Lulus (lanjutan ke-2).** `KARAT_MILESTONE=M4 scripts/ci.sh full` `20261218T182316Z` untuk HEAD `6105dda` (kode akhir `0862187`): `total ok 3100s`. Dua run sebelumnya untuk `811124a` GAGAL: `20261218T160317Z` (`total GAGAL 2869s`) hanya oleh P1 sisi oracle 47/50 dan `20261218T165509Z` (`total GAGAL 2960s`) oleh P1 oracle 46/50 serta satu uji Rust harness yang berlomba dengan cache `INNODB_TRX` (diperbaiki `89a67b8`). Penyebab P1 oracle: worker gunicorn oracle yang dingin (G3-fix-d, `0862187`, bagian 6) |
| Spec acceptance 1/2/4 lulus di oracle (run berpemulihan) | **Lulus.** Tahap `e2e-oracle` `ci.sh` di jendela `G3-wave3` (oracle dipulihkan sebelum tahap, `requireRestoredRun()` aktif) lulus lima kali berturut-turut di jendela: W5a-W5d, kedua run `full`, dan W9 untuk `89a67b8` (bagian 3), tiap run `acceptance:1 ok oracle 2 test`, `acceptance:2 ok oracle 3 test`, `acceptance:4 ok oracle 3 test`, 0 dilewati (contoh `20261218T155514Z`: p50 17/25/108 ms, maks 17/75/552 ms) |
| Spec acceptance 1/2/4 lulus di Karat dua proses | **Lulus.** `TARGET=karat` A 19530 + B 19535 + worker, `--repeat-each=3`: 27/27 (di bawah); juga tahap `e2e-karat` run `full` di kedua run `full` (`acceptance:1/2/4 ok karat`, mode laporan M4, `e2e-karat:h9 tegas 0 isu`) |
| Spec acceptance 1/2/4 di OE bila mode `worker`/`socketio` OE tersedia | **Bukti tahap tetap berlaku, tidak diulang G3**: berkas spec tidak berubah sejak bukti OE tahapnya: `desk-customize.spec.ts` dan `desk-custom-field.spec.ts` OE 2/2 dan 1/1 dua kali (S16, `1dd339d`), `desk-user-role.spec.ts` + `desk-my-settings.spec.ts` OE 9/9 (S18, `2655311`). Acceptance 4 (`desk-timeline*.spec.ts`) **tidak terverifikasi OE**: OE satu origin tanpa nginx, handshake socket.io 404 (handoff-s19 bagian 2); diganti oracle hidup di jendela (5 run) |
| Uji acceptance 3 lulus tiga kali dengan I0 terbukti | **Lulus enam kali berturut-turut, I0 9,2-10,0 dtk tiap run.** Tiga run `ci.sh rust e2e-oracle` untuk `811124a` (tahap `rust` memuat uji berat karena `rust-db` tidak ikut, berpasangan dengan `e2e-oracle`), tahap `rust-db` kedua run `full`, dan `ci.sh rust e2e-oracle` untuk HEAD kode akhir `89a67b8` (bagian 3, 6) |

**Uji acceptance 3** (`karat-cli tests/scheduler_two_procs.rs:acceptance3_dua_scheduler_satu_worker`, baris
`history.tsv`):

| Run | Tahap | Baris `acceptance:3` |
| --- | --- | --- |
| `20261218T154208Z` (`811124a`) | `rust` ‖ `e2e-oracle` | ok I0 pengalihan 9,5 dtk, enqueue pengganti selama jeda 3; I1/I2 12 slot grid: 12 dieksekusi, 0 digabung (dedup 0); enqueue 17, SJL 17; percobaan 1 |
| `20261218T154846Z` (`811124a`) | `rust` ‖ `e2e-oracle` | ok I0 pengalihan 10,0 dtk, enqueue pengganti selama jeda 3; I1/I2 12 slot grid: 12 dieksekusi, 0 digabung (dedup 0); enqueue 16, SJL 16; percobaan 1 |
| `20261218T155514Z` (`811124a`) | `rust` ‖ `e2e-oracle` | ok I0 pengalihan 10,0 dtk, enqueue pengganti selama jeda 3; I1/I2 12 slot grid: 12 dieksekusi, 0 digabung (dedup 0); enqueue 16, SJL 16; percobaan 1 |
| `20261218T160317Z` (`811124a`, `full`) | `rust-db` ‖ `difftest` | ok I0 pengalihan 9,2 dtk, enqueue pengganti selama jeda 3; I1/I2 13 slot grid: 13 dieksekusi, 0 digabung (dedup 0); enqueue 16, SJL 16; percobaan 1 |
| `20261218T165509Z` (`811124a`, `full`) | `rust-db` ‖ `difftest` | ok I0 pengalihan 9,2 dtk, enqueue pengganti selama jeda 3; I1/I2 13 slot grid: 13 dieksekusi, 0 digabung (dedup 0); enqueue 17, SJL 17; percobaan 1 |
| `20261218T175336Z` (`89a67b8`, HEAD kode akhir) | `rust` ‖ `e2e-oracle` | ok I0 pengalihan 10,0 dtk, enqueue pengganti selama jeda 3; I1/I2 12 slot grid: 12 dieksekusi, 0 digabung (dedup 0); enqueue 16, SJL 16; percobaan 1 |

Semua lulus di percobaan pertama (tanpa catatan "terganggu host"). Run pertama W5a (`20261218T153211Z`, `04626c2`) merah
di tahap `rust` bukan karena acceptance 3 (barisnya tidak sampai ditulis karena tahap gagal di target lain): lihat
bagian 4 `811124a`.

**Spec Karat dua proses** (skrip scratch `m5-g3b/karat-pw.sh`: `karat_m5g30` dipulihkan dari pristine pribadi, `karat
serve` A 127.0.0.1/[::1]:19530 dan B 19535 + `karat worker`, `KARAT_MILESTONE=M5`, `res-lock run playwright`),
21.05-21.31:

| Spec | Hasil | Latensi `eventually` (`ci-stats.py acceptance`) |
| --- | --- | --- |
| acceptance 1 (`desk-customize`) | 3 test x 3 lulus | p50 85 ms, maks 94 ms |
| acceptance 2 (`desk-user-role`, `desk-my-settings`) | 3 test x 3 lulus | p50 18 ms, maks 95 ms |
| acceptance 4 (`desk-timeline`, `desk-timeline-two`) | 3 test x 3 lulus | p50 91 ms, maks 225 ms |
| total `--project=desk` spec acceptance (termasuk `desk-custom-field`) | **27/27** (5,7 menit) | |
| `@M5` lain: `desk-password`, `desk-jobs-scheduler` (3 test), `error-log` (proyek scratch `g3-m5`) | **15/15** (1,4 menit) | |

Log A, B, dan worker: 0 baris `Karat M1:`, 0 respons 5xx. **Penutup S18** (permintaan 4 `1ca9353`, K-M5-43):
`desk-user-role` + `desk-my-settings` 9/9 dari run di atas; latensi dua proses: revoke 34-38 ms, grant 53-61 ms, cabut
role 12-15 ms, User Permission REST 14-18 ms, defaults di B 72-95 ms, nonaktifkan 9-10 ms, realtime 0-1 ms
(`handoff-s18.md` baris Progres dan bagian 3 butir 5 diperbarui `4bb40a1`).

**Self-check Karat-vs-Karat** (`--self-check-target karat`, `--milestone M4`, Karat 19530, `DIFFTEST_RESTORE=karat`),
21.05-21.31: **659/659 lulus**, 6.671 PASS, 0 FAIL, 0 gagal bergerbang, 1.567 dtk badan (26 menit); D-4 14 baris di 3
skenario (`between_non_ascii`, `review_dnr_sanitize_column_upper`, `replicate_role`, semuanya D-4 501 yang sudah
dirute), 501 Karat 7, 5xx khusus Karat 0; reset 198 kali 118,6 dtk; direktori terberat `desk/realtime` 191 dtk.

## 3. Hasil skenario dan spec di jendela `G3-wave3`

Rincian langkah di tabel "Progres jendela". Ringkasan:

1. **Skenario reset/ddl gelombang 3 dan G2-fix\***: 70 skenario baru gelombang 3 (S16 `write/customize` 11,
   `read/customize` 5, `write/custom_field` 2, `write/property_setter` 1, `desk/customize_form_open`; S17/S18
   `write/user` 12, `write/role` 3, `write/user_permission` 2, `write/auth` 3, `read/user` 2, `read/auth` 2,
   `www/update_password_*`, `write/perm_manager`; S19 `write/timeline` 8, `read/timeline` 5, `desk/timeline_form`,
   `desk/realtime` 2; S20 `write/jobs` 2, `read/jobs`; G2-fix `write/file/settings_reset`,
   `write/www/login_footer_topbar`, `write/perm/mask_sort_field`, `write/timeline/follow`; G2-fix-c
   `write/jobs/scheduled_job_type_stop`, `write/jobs/error_log_insert_limited`, `desk/realtime/timeline_assign_events`)
   ikut 127 skenario M5 di W3: **self-check oracle hidup 3/3 semuanya**. Oracle vs Karat (W4, dev): 68/70 lulus; dua
   gagal di atas gerbang `write/role/replicate_role` (D-4 501 S-HTTP-21 a, K-M5-45 a, sudah dirute) dan
   `read/user/getdoc_user_admin` (harness, diperbaiki W4b `04626c2`). Dua run `full` (`ciopt`): run pertama juga
   `write/user/add_role_then_login` dan `clear_session_own` langkah 2 (GET Contact berlomba dengan job `create_contact`,
   diperbaiki `5d682f0`, W8: self-check dan oracle vs Karat `--repeat 3` 12/12), run kedua hanya `replicate_role`.
2. **Harapan handoff tahap terpenuhi**: `write/customize/validation_errors` langkah 18 (temuan ORCH pra-G3, handoff-s16)
   lulus oracle vs Karat di W4 dan run `full`; `scheduled_job_type_stop` lulus self-check 3/3 (W3) dan oracle vs Karat
   dengan DEV-56 di langkah 8 seperti harapan G2-fix-c; `error_log_insert_limited` (`redis_check` ke `redis-cache`
   oracle lewat token jendela) dan `timeline_assign_events` (oracle hidup lewat nginx 8020) lulus; G2-fix
   `mask_sort_field` (DEV-45 langkah 3, 7-9) dan `follow` (DEV-46 langkah 18-19) lulus dengan DEV sesuai harapan.
   `read/meta/getdoctype_all_2` langkah 63 (pengamatan OE G2-fix-c, debug vs ciopt) lulus di oracle hidup dengan profil
   `dev` (W4) dan di kedua run `full` profil `ciopt`, jadi beda itu khas OE.
3. **Spec di oracle (run berpemulihan)**: semua spec proyek `reach`/`www`/`desk` 27 lulus + 2 dilewati di tujuh run
   berturut-turut (W5a-W5d, kedua run `full`, W9); dua yang dilewati adalah `desk-jobs-scheduler` "Execute" dan "Enable
   Scheduler", yang sengaja `test.skip(isLiveOracle())` juga di jendela gerbang (`activate_scheduler` membangunkan
   container scheduler oracle hidup; plan 5.2) dan lulus di Karat. `error-log.spec.ts` (di luar proyek bawaan, S24)
   lewat konfigurasi scratch `--project=g3-m5 --repeat-each=3`: **3/3** (W6), penjaga counter "tidak ada counter yang
   bergeser". Spec `@M5` di oracle: `desk-customize` (2), `desk-custom-field`, `desk-user-role`, `desk-my-settings` (2),
   `desk-timeline`, `desk-timeline-two` (2, termasuk tes lonceng B yang di tahap S19 dilewati di oracle hidup),
   `desk-password`, `desk-jobs-scheduler` (1 dari 3) masing-masing lulus 7 kali (sekali per run berpemulihan; bukan
   `--repeat-each=3` dalam satu run karena spec penulis butuh pemulihan di antara ulangan).
4. **Gerbang flake (M5-D3)**: self-check 127 skenario M5 `--repeat 3` berpemulihan (W3) 380/381; satu-satunya beda
   antar-ulangan `read/perm/mask_filter` langkah 20 (urutan seri grup COUNT sama, MariaDB tidak menentukan) diperbaiki
   di harness `8db96ba` tanpa melonggarkan isi (multiset, pola `5090466`), `--repeat 5` 5/5. Spec `@M5`: Karat
   `--repeat-each=3` 42/42 (27 + 15), oracle tujuh run berpemulihan berturut-turut lulus dengan hasil identik. Satu beda
   antar-run lain di oracle vs Karat: `add_role_then_login`/`clear_session_own` langkah 2 (race job `create_contact`,
   run `full` pertama), diperbaiki `5d682f0` (bagian 4). Tidak ada hasil berbeda antar-ulangan tanpa pemilik, kecuali P1
   sisi oracle (bagian 6, G3-fix-d).
5. **Verifikasi tulis temuan review G2**: skenario G2-fix (4) dan G2-fix-c (3) di atas, `write/timeline/follow`
   (C8/DEV-46), `timeline_assign_events` (C14), `mask_sort_field` (D11), `settings_reset` (E11), `login_footer_topbar`
   (E12) lulus self-check 3/3 dan oracle vs Karat; butir lainnya lewat uji Rust di run `ci.sh` (bagian 8).

## 4. Perbaikan integrasi G3

| Commit | Isi | Asal |
| --- | --- | --- |
| `fd8b171` | Empat target uji merah di `5f9c3ec` karena berkas tahap gelombang 3 tanpa pemilik uji: `oracle_methods.rs` (registry S10/S20), `d4_paths.rs` (sisa D-4 S-DOC-12 sesudah S19), `dev_smoke.rs` mengembalikan baris System Settings sesudah `karat scheduler enable/disable`, pemindai DDL mengecualikan `karat-cli/src/restore.rs` (DDL root lewat klien `mariadb`, `setup_db.py:setup_database`) | `make check` pendahulu |
| `ae62422` | Notice, baris registri multi-tahap (AREA CLI S-CLI-01 dan delapan baris lain), DEV-37/DEV-14, Upstream map S16-S21 (bagian 5) | semua handoff gelombang 3 |
| `d72d59e` | `interfaces.md` bagian 13 (bagian 5) | handoff-g2fixb "ORCH (gerbang G3)", semua handoff |
| `0589c43` | `ci.sh:ci_db_test_env` mengekspor `KARAT_TEST_DB_ROOT_PASSWORD` (= `ORACLE_DB_ROOT_PASSWORD`) sehingga `backup_restore::bolak_balik_db` (S21, FR-CLI-9) berjalan di tahap `rust`/`rust-db` (sebelumnya dilewati diam-diam); terbukti jalan di W5b (`test bolak_balik_db ... ok`, ±87 dtk); `ci-parallel-test.sh` 156/0; ditulis lewat berkas baru + `mv` atomik di bawah `flock target/locks/ci.sh.lock` | permintaan handoff-s21 ke pemilik `ci.sh` |
| `4bb40a1` | Progres bukti Karat-saja dan penutup S18 (`handoff-s18.md`) | ORCH (penutup S18) |
| `8db96ba` | `read/perm/mask_filter` langkah 20 `unordered: ["body.message"]` (gerbang flake W3) | temuan W3 |
| `04626c2` | `read/user/getdoc_user_admin` langkah 6 `db_check` `tabUser` lima user yang dibaca (baca saja), supaya runner mempelajari `<CLIENT_IP>` dan `last_ip` (oracle 10.0.2.1, Karat 127.0.0.1) dibandingkan lewat masker (`runner.rs:learn_client_ip` hanya untuk skenario ber-`db_check`/dbdiff); bukti negatif dan positif di W4b | temuan W4 |
| `811124a` | `scheduler_two_procs.rs` (acceptance 3) menyimpan dan mengembalikan baris `tabSingles` System Settings dalam urutan semula: `karat scheduler enable/disable` menulis `modified` (`utils/scheduler.py:toggle_scheduler` -> `frappe.db.set_single_value`), dan bila `rust-db` tidak ikut run (`ci.sh rust`, `ci.sh rust e2e-oracle`) uji berat berjalan di tahap `rust` sebelum `karat-meta tests/dbutil_db.rs`, sehingga `dbutil_sama_dengan_oracle` (`get_singles_dict` System Settings) melihat `modified` 22.34 vs snapshot; merah di W5a `20261218T153211Z`. Bukti terarah: DB pribadi dari pristine, acceptance 3 ok lalu `dbutil_db` 2/2; tiga run W5b-W5d hijau | temuan W5a |
| `5d682f0` | `write/user/{add_role_then_login,clear_session_own,password_weak,insert_minimal}`: langkah insert User mendapat db_check `tabContact` ber-`settle` 5000 sehingga antrean job (`create_contact`, `user.py:User.on_update` `enqueue_after_commit=True`) idle sebelum langkah GET Contact; runner hanya menunggu antrean lewat `settle` sesudah request langkahnya (`runner.rs:wait_oracle_jobs`), jadi GET berikutnya berlomba dengan worker (run `full` pertama: oracle 0 baris, Karat 1). W8: self-check dan oracle vs Karat `--repeat 3` 12/12 | temuan run `full` 1 (gerbang flake) |
| `89a67b8` | `karat-difftest tests/dbdiff_db.rs:reset_kills_idle_transaction_holding_locks` menunggu 300 ms sesudah membuka transaksi idle: `information_schema.INNODB_TRX` dibaca dari cache InnoDB yang tidak diperbarui bila pembacaan sebelumnya baru ±100 ms lalu (terukur G3: transaksi berumur 48/79 ms tidak terlihat, 200 ms terlihat, 4/4), dan uji lain di berkas yang sama memanggil `kill_idle_trx` serentak; merah di run `full` kedua. Kode harness tidak berubah. `dbdiff_db` 7/7; W9 `ci.sh rust e2e-oracle` lulus untuk `89a67b8` | temuan run `full` 2 |

## 5. Notice, registri, Upstream map, dan interfaces (langkah 4-5)

- `ae62422` (pendahulu): `THIRD_PARTY_NOTICES.md` (judul BeautifulSoup pindah ke `karat-core/src/html/soup.rs`, bagian
  markdown2 2.5.5 MIT diperiksa ulang dari image oracle, tanpa alamat email, K-M5-2); `docs/stubs.md` AREA CLI di kepala
  (S-CLI-01, plan 4.2) dan baris multi-tahap S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-21, S-HTTP-24,
  S-PERM-01 dari bagian "Registri" handoff S16-S21; `docs/deviations.md` DEV-37 (S17) dan DEV-14 disegarkan;
  `docs/upstream-map.md` enam baris S16-S21. `KARAT_STUB_GATE=M4 stub_registry` 13/0 sesudahnya.
- `d72d59e`: `interfaces.md` bagian 13 (nama aditif gelombang 3 per tahap: G2-fix, G2-fix-b, G2-fix-c, S16-S21, ORCH
  pra-G3). 165 nama gelombang 3 dan 97 nama blok kode bagian 1-10 dicek ada di `crates/` (skrip grep scratch
  `m5-g3b/chk_names.sh`); satu-satunya signature lintas tahap yang berubah `SiteQueue::truncate_failed(limit, now_ms)`
  (G2-fix-b); `run_onload` dibuang (K-M5-43); `root_params`, `make_new_doc`, `FreshRead`/`Fill` privat sesuai teks.
- `owners.tsv` tidak diregenerasi (wewenang orchestrator).

## 6. `ci.sh full` M4, waktu CI dengan O2b, dan proyeksi M5-D4

**Status: lulus (lanjutan ke-2).** Dua run `KARAT_MILESTONE=M4 scripts/ci.sh full` untuk `811124a` di jendela
`G3-wave3` (`ciopt` bawaan O2b) GAGAL oleh hal yang bukan regresi Karat; agen lanjutan ke-2 menemukan penyebab P1 oracle
(G3-fix-d, di bawah), memperbaikinya di harness (`0862187`), lalu run ketiga di jendela `G3-wave3b` LULUS. Baris
`target/ci/history.tsv`:

```text
20261218T160317Z	811124a	total	GAGAL	2869s
20261218T165509Z	811124a	total	GAGAL	2960s
20261218T182316Z	6105dda	total	ok	3100s
```

**Run `20261218T182316Z`** (HEAD `6105dda`; satu-satunya commit sesudah kode akhir `0862187` hanya
`docs/m5/handoff-wave3.md`): `oracle` ok 8, `rust` ok 367 (termasuk kompilasi uji `karat-difftest` 2 menit 6 dtk
karena kode G3-fix-d; uji berat ditunda ke `rust-db`; `check-m4-docs` final LULUS) ‖ `e2e-oracle` ok 367 (latar 241;
acceptance 1/2/4 oracle ok, p50 16/33/119 ms, maks 16/85/643 ms), `audit` ok 3, `difftest` ok 2.721 ‖ `e2e-karat` ok
(latar 249; acceptance 1/2/4 Karat ok laporan, `e2e-karat:h9 tegas 0 isu`) ‖ `rust-db` ok (latar 145; acceptance 3 ok I0
pengalihan 9,7 dtk, 12 slot grid 12 dieksekusi 0 digabung, enqueue 16 = SJL 16, percobaan 1). `difftest`: self-check ok
1.538 dtk (659/659), oracle vs Karat ok 1.156 dtk (0 gagal bergerbang; di atas gerbang 124/127: `between_non_ascii`,
`review_dnr_sanitize_column_upper`, `replicate_role`, semuanya D-4 501 yang sudah dirute), dbdiff penuh LULUS, P1-P4
oracle dan Karat ok, roundtrip ok 23 dtk, `d4-log` tegas 7 baris, 5xx 501=7 khusus Karat 0 tiruan 584, MyISAM gate 0,
`oracle-final` ok 4 dtk.

**G3-fix-d (penyebab P1 oracle, `0862187`)**: di OE `g3` (gunicorn 2 worker x 4 thread seperti oracle hidup) P1 dengan
satu insert pemanasan 46/50 pada OE segar dan 46/50 sesudah `bench execute frappe.clear_cache --kwargs
"{'doctype':'KT Series'}"`, semua 500 1020 `Record has changed since last read in table 'tabSeries'` di
`frappe/model/naming.py:421 getseries` (rincian dari `exception`/`exc` respons, laporan baru `rincian gagal`). Satu
insert hanya menghangatkan satu worker; kelas controller per proses (`frappe/model/document.py: get_controller` ->
`import_controller` -> `frappe.db.get_value("DocType", …)`) dikosongkan di semua worker oleh `clear_cache(doctype=…)`
(`frappe/cache_manager.py: clear_doctype_cache` -> `ClientCache.erase_persistent_caches`, pesan
`clear_persistent_cache`), mis. oleh skenario M5 `write/perm_manager/*` (Custom DocPerm KT Series) yang berjalan di
kelompok di atas gerbang sebelum P1. Request di worker dingin membuka read view sebelum `getseries … FOR UPDATE`;
paling banyak 4 (jumlah thread) gagal, cocok dengan 3 dan 4 kegagalan dua run G3. Kenapa 39 run sebelumnya lulus
tidak dibuktikan (bergantung pada worker mana yang kebetulan melayani request KT Series sesudah pembersihan terakhir).
Perbaikan: P1 menambah ronde pemanasan serentak (16 insert dilepas bersamaan, minimal 2, maksimal 6 ronde, berhenti
di ronde semuanya 2xx; tidak dinilai). n = 50, gerbang N/N 2xx, dan invarian tidak berubah; P2-P4 tetap satu insert
pemanasan. Bukti: OE lima siklus `clear_cache` lalu P1 50/50 (ronde 1 12-15/16, ronde 2 16/16); run `full`
`20261218T182316Z` P1 oracle 50/50 dengan ronde 1 12/16 (tanpa ronde serentak run ini akan gagal seperti dua run
sebelumnya). Ini perbaikan harness, bukan pelonggaran: tujuan "keadaan tunak, oracle bercache hangat" sudah tertulis
di `docs/difftest.md` sejak Gerbang 2 dan kini juga berlaku per worker; ORCH/review G3 diminta menilai.

Dua run gagal `811124a` (untuk catatan):

| Tahap / bagian | `20261218T160317Z` | `20261218T165509Z` |
| --- | --- | --- |
| `oracle` | ok 8 dtk | ok 8 dtk |
| `rust` ‖ `e2e-oracle` | ok 242 / ok 242 (Playwright latar 237; 27 lulus, 2 dilewati) | **GAGAL 118** (`karat-difftest --test dbdiff_db` `reset_kills_idle_transaction_holding_locks`, 1205 sesudah 62 dtk; diperbaiki `89a67b8`) / ok 217 |
| `audit` | ok 4 | ok 4 |
| `difftest` ‖ `e2e-karat` ‖ `rust-db` | **GAGAL 2.613** / ok 2.615 (latar 277) / ok 2.615 (latar 131) | **GAGAL 2.731** / ok 2.732 (latar 260) / ok 2.732 (latar 134) |
| `difftest:self-check` | ok 1.445 dtk, 659/659, 6.671 PASS | ok 1.546 dtk, 659/659 |
| `difftest:profil` | `ciopt ok tunggu 0s 752s` (build dingin) | `ciopt ok tunggu 0s 1s` (segar) |
| `difftest:oracle-vs-karat` | GAGAL 1.142 dtk: 0 gagal bergerbang, di atas gerbang 122/127 (3 D-4 yang sudah dirute + `add_role_then_login`/`clear_session_own` langkah 2, race job, `5d682f0`), dbdiff penuh LULUS; **P1 oracle 47/50** (3x 500 `QueryDeadlockError`), P1 Karat 50/50, P2-P4 ok | GAGAL 1.157 dtk: 0 gagal bergerbang, di atas gerbang 124/127 (3 D-4), dbdiff penuh LULUS; **P1 oracle 46/50** (4x 500 `QueryDeadlockError`), P1 Karat 50/50 |
| roundtrip, `d4-log`, 5xx, MyISAM | ok 22 dtk; tegas 7 baris; 501=7, khusus Karat 0, tiruan 584; gate 0 | ok 23 dtk; sama |
| `oracle-final` | ok 4 dtk (verify-v5 0, counter 94 sama, berkas, verify-only, `.dirty` dihapus) | ok 5 dtk |
| acceptance | 1/2/4 oracle ok, karat ok (laporan); 3 ok (`rust-db`) | sama |

**P1 oracle** (M3-D13 butir 3: P1 bergerbang di kedua target, termasuk oracle sebagai pembanding): 39 run sebelumnya di
`history.tsv` lulus 50/50; dua run `full` G3 gagal 47/50 dan 46/50 dengan 500 `QueryDeadlockError` di oracle, Karat
50/50 (tanpa nama ganda, `tabSeries.current` = jumlah baris). Diagnosis W7c (bagian 3): P1 oracle berdiri sendiri lulus
4/4 sesudah pemulihan, 3/3 sesudah self-check 12 skenario tulis shared gelombang 3, dan 3/3 sesudah ekor M5
`write/user_permission/*` + `www/update_password_*`; tidak ada job worker oracle selama P1 run kedua (log
`karat-oracle-queue-1`); traceback P1 tidak tercatat di log backend (hanya satu 1020 `tabUser` dari
`sessions.py:update_user_metadata` yang ditelan `savepoint`, di bagian oracle vs Karat). Jadi kegagalan bergantung pada
keadaan atau beban sesudah suite penuh, bukan perilaku Karat; G3 tidak melonggarkan atau melewati P1.

**`ci-stats.py`** (`python3 -I scripts/report/ci-stats.py --full-only --since 20261218T160000Z`): tiga run 2.869,
2.960, dan 3.100 dtk, median 2.960, **proyeksi = maks 3.100 dtk (51,7 menit): MELEBIHI anggaran 2.700 dtk, sisa -400
dtk**, di atas ambang 42 menit M5-D4. Run ketiga memuat kompilasi satu kali 126 dtk di tahap `rust` (perubahan kode
`karat-difftest`); tanpa itu ±2.975 dtk. Angka median per bagian di bawah dari dua run pertama (run ketiga ada di
tabel ADR 0009). Median per tahap/bagian: self-check 1.495,5 dtk, oracle vs Karat
1.149,5, tunggu job (self + ovk) 251,8 per bagian, `rust` ‖ `e2e-oracle` 229,5, `e2e-karat` latar 268,5, `rust-db` latar
132,5. Direktori terberat self/ovk (median dtk): `desk/realtime` 191,7/102,8, `write/customize` 112,0/69,6,
`write/delete` 76,8/82,6, `write/timeline` 87,2/58,4, `write/file` 69,0/63,8, `write/user` 85,4/46,2, `write/naming`
74,7/45,9, `write/validate` 44,4/44,1, `desk` 46,2/35,9, `desk/limited` 46,1/25,7.

**Angka resmi O2b** (permintaan handoff-g2fixc baris 1b): W4 (oracle vs Karat penuh profil `dev`, kode Karat sama,
property 1000, tanpa dbdiff penuh) badan 1.161,8 dtk vs `ciopt` di run `full` badan 1.096,8 dan 1.112,5 dtk, dikurangi
dbdiff penuh 25,4 dan 24,7 dtk = 1.071,4 dan 1.087,8 dtk: **-74..-90 dtk (-6..-8%)**, di rentang proyeksi `ci.md` 7.1
(-70..-110) dan di bawah angka sementara G2-fix-c untuk sisi Karat saja (-27..-43%), karena sejak O4 sisi oracle
serentak menentukan dinding. Build `ciopt` dingin 752 dtk (latar, `-j 2`) tidak memperlambat self-check secara terukur
(run dengan build 1.445 dtk, run tanpa build 1.546 dtk; derau host ±100 dtk). Usulan G2-fix-c "ganti bawaan ke `dev`
bila selisih tidak berarti": selisih kecil tetapi nyata dan build tidak di jalur kritis, jadi **G3 tidak mengusulkan
mengganti bawaan**; keputusan tetap ORCH.

**Proyeksi gerbang M5 (M5-D4)**: dasar 2.869-2.960 dtk (dua run; `ci-stats.py` memakai maks); sisa gelombang 4 (S22
`backup-rt` di latar, skenario S23 ±10-20 shared ±20-40 dtk, proyek spec S24 ±5-10 dtk, gerbang `@M5`/H5/H9 tanpa
tambahan) -> **±2.890-3.040 dtk (±48-51 menit)**. Dengan O5 ±46-49 menit (masih > 45); dengan O6 ±29-32 menit; opsi C
butuh anggaran ±52 menit. **Jalur bersyarat dipicu** (agen gerbang tidak memutuskan): usulan O5 dan bagian "Pengukuran
G3" ditulis di [`docs/adr/0009-oracle-kedua-self-check-o6.md`](../adr/0009-oracle-kedua-self-check-o6.md) (commit
dokumen G3); ORCH bertanya lagi ke user atas opsi B (O6) atau C sesuai status ADR (K-M5-40).

**Pasangan `rust` ‖ `e2e-oracle`**: `rust` 242 dtk (dengan uji berat ditunda ke `rust-db`) vs Playwright oracle latar
237 dtk: kini hampir seimbang; di run `ci.sh rust e2e-oracle` (uji berat di tahap `rust`) `rust` 380-390 dtk vs
Playwright 217-225 dtk.

## 7. Pemantauan ambang 3x (plan bagian 8) dan proyeksi milestone

`python3 -I scripts/report/loc.py stages c9ad4c9..5f9c3ec` (gelombang 3: semua commit sesudah penutupan G2 `c9ad4c9`
sampai sebelum G3; produksi = sebelum `#[cfg(test)]` pertama, berkas `tests/`/`data/` tidak dihitung), ditambah uji
integrasi `crates/*/tests/`, shell/Python, spec, dan skenario dari `git log --numstat` commit bertanda tahap. Rasio =
baris produksi bertambah terhadap batas atas tabel bagian 8.

| Tahap | Commit | Produksi nyata (+/-) | Batas atas plan | Rasio | Uji nyata (src + `tests/`) | Uji plan | Catatan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| S16 | 18 | 2.622 (-15) | 2.400 | 1,09x | 228 + 954 = 1.182 | 1.200 | spec 458, skenario 3.053 |
| S17 | 17 | 3.976 (-47) | 2.400 | **1,66x** | 843 + 536 = 1.379 | 1.300 | tertinggi gelombang 3: controller User/Role/Has Role/Contact, `impersonate`, urutan hook direkam OE |
| S18 | 10 | 1.389 (-35) | 1.600 | 0,87x | 124 + 274 = 398 | 900 | spec 767, skenario 1.178 |
| S19 | 13 | 3.750 (-1.012) | 2.300 | **1,63x** (bersih 1,19x) | 1.352 + 348 = 1.700 | 1.200 | subset markdown2 di `karat-core`; pemindahan `soup.rs` (-1.012) |
| S20 | 13 | 3.727 (-107) | 2.400 | **1,55x** | 1.209 + 2.092 = 3.301 | 1.450 | uji hitam `scheduler_two_procs`, `dev_smoke`, FixedClock; uji 2,3x |
| S21 | 6 | 2.843 (-27) | 2.100 | 1,35x | 481 + 1.108 = 1.589 | 1.200 | backup/restore/enkripsi format bench |
| **Gelombang 3 (S16-S21)** | 77 | **18.307** | 13.200 | **1,39x** | 9.549 | 7.250 | |
| G2-fix / G2-fix-b / G2-fix-c (di luar tabel bagian 8) | 13 / 8 / 7 | 463 (-42) / 174 (-52) / harness 484 (-21) + shell 449 | - | - | 453 + 331 / 1.063 + 440 / 307 | - | sisa review G2 (K-M5-30) |
| ORCH (pra-gelombang 3, pra-G3) | 24 | 18 (-13) + shell 374 | - | - | 32 | - | baris owners, `commit-own-test.sh`, K-M5-43/44 |

Tidak ada tahap > 2x atau > 3x; di atas 1,5x: S17 (1,66x), S19 (1,63x kotor, 1,19x bersih), S20 (1,55x). **Kumulatif
M5** (gelombang 1 ±14,4 ribu terhadap 10.650, gelombang 2 ±18,1 ribu terhadap 14.050, gelombang 3 ±18,3 ribu terhadap
13.200): ±50,8 ribu terhadap 37.900 = **1,34x** (gelombang 1 1,35x, gelombang 2 1,29x, gelombang 3 1,39x; kalibrasi M4
1,37x). Perbaikan gerbang/review (G1-fix*, G2-fix*, ORCH) ±1,6 ribu di luar hitungan itu.

**Proyeksi milestone.** (a) Rasio kumulatif terhadap batas atas plan: kode M5 ±43 ribu x 1,34 = ±57,6 ribu baris / 5,8
ribu per H = ±9,9 H, ditambah ±0,5-0,8 H jendela/CI = **±10,4-10,7 H**. (b) Dari realisasi: sudah ±50,8 ribu (+±1,6 ribu
perbaikan gerbang), sisa S22-S26 batas atas ±6,2 ribu x 1,34 = ±8,3 ribu, total ±60,7 ribu / 5,8 = ±10,5 H + ±0,5-0,8 H
= **±11,0-11,3 H**. Keduanya tetap di atas 9 H (sama arah dengan G1 ±10,5-10,8 H dan G2 ±10,3-10,6 H): U3 (jadwal ulang
S23) tetap keputusan user lewat ORCH.

## 8. Butir unchecked review G2 (review-g2.md 4.3, langkah 6)

Uji Redis antrean memakai `redis-server` pribadi lewat soket unix (G2-fix-b) dan berjalan nyata di `make check`; uji DB
(`KARAT_TEST_SITES`) baru berjalan nyata di tahap `rust`/`rust-db` `ci.sh` (DB `karat_citest`), jadi buktinya diambil
dari run `ci.sh rust` gerbang W9 `20261218T175336Z` (`89a67b8`, uji berat di tahap `rust`) dan tahap `rust-db`
`20261218T165509Z`, bukan dari `make check` (di sana uji DB keluar dini dan tercetak `ok`). Semua uji yang disebut di
tabel tercetak `... ok` di log itu.

| Butir | Status G3 | Bukti |
| --- | --- | --- |
| A1 | **checked** | G2A-1 `c68737b`: `karat-jobs worker::tests::worker_abort_saat_after_commit_belum_ack` (item after-commit commit akhir dijalankan sebelum ack; job yang terputus sebelum ack diulang at-least-once) dan `worker_abort_commit_tengah_tidak_meninggalkan_berkas` (berkas `delete_bulk` tidak yatim) lulus di `make check` (Redis pribadi); teks DEV-47 dan DEV-29 diselaraskan G2-fix-b. Repro gdb verifikator (handoff-g2fixb "Skenario untuk jendela G3" butir 1) tidak diulang: kedua uji menyusun titik putus yang sama secara deterministik |
| A6 | **checked** (sisa tercatat) | G2A-3 `304ca53`: uji DB `karat-doc error_log::tests::callback_after_commit_gagal_ke_error_log_deferred_db` (Error Log deferred "Failed to run after transaction callback"); G2A-4: `karat-jobs queue::tests::enqueue_redis_oom_galat` (Redis pribadi `maxmemory` + `noeviction`, `enqueue.lua` menulis HSET lebih dulu). Sisa yang dicatat G2-fix-b: lengan `AfterCommit::Job` dan `Invalidate` hanya tracing/WARN (DEV-29), bukan Error Log upstream |
| A7 | **checked** | G2A-2: `worker::tests::ulang_deadlock_menjalankan_after_rollback_dan_commit_tengah` dan `karat-http after_commit::tests::commit_flush_di_ctx_job_menjalankan_job_saat_commit` |
| B4 | **checked** | G2B-2 `4cd71e9`: `karat-db schema::ddl::tests::pemindai_melihat_kode_sesudah_cfg_test` (uji negatif); jalur DDL S16 lewat `sql_ddl` (penanda `// ddl: lewat sql_ddl` di `table.rs`); satu pengecualian per berkas `karat-cli/src/restore.rs` (S21, DDL root ke biner klien `mariadb` di luar Tx Karat, `setup_db.py:setup_database`; G3 `fd8b171`, berkas itu tetap dicek tidak memakai `karat_db::sql`/`execute`/`sql_ddl`) |
| B6 | **checked** | K-M5-34 (tiru 1067): `karat-db tests/schema_db.rs::{golden_default_int_besar, ddl_default_int_besar_gagal_1067}` (uji DB berat, tahap `rust-db`) |
| B12 | **checked** | G2B-3 `17533ab`: `karat-meta schema::tests::updatedb_gagal_sebagian_tetap_mengumumkan_db`; kasus dua AppState S16 `karat-http tests/customize_two_appstate.rs` (trim_table dan updatedb gagal sebagian 1059, K-M5-35) |
| C8 | **checked** | G2C-1 `627765e` (DEV-46): `karat-desk timeline::follow::tests::doc_name_numerik_dev46`; `write/timeline/follow` langkah 18-19 DEV-46 lulus self-check 3/3 (W3) dan oracle vs Karat (W4) |
| C14 | **checked** | G2C-2 `4a40e0f`: `desk/realtime/timeline_assign_events` (socket user_limited `forbid: [notification]` untuk self-assign oleh user_limited, ASSIGN dikonsumsi di langkahnya) lulus self-check oracle hidup 3/3 (W3) dan oracle vs Karat (W4); pola yang sama di `desk/realtime/timeline_comment_events` S19 (langkah mention tanpa `match`, `require` `docinfo_update` + `notification`, `forbid` untuk user tanpa akses) lulus self-check oracle hidup 3/3 (W3, pertama kali di sisi oracle) |
| D5 | **checked** | G2D-1 `c9b90c1` (DEV-55): `karat-http tests/perm_two_appstate.rs::g2d1_revoke_tidak_basi_dari_read_view_lama` (uji DB, tahap `rust`) |
| D6 | **checked** (sisa G3-fix) | `g2d1_revoke_serentak_di_bawah_beban`; S17: cache role dan User Permission Karat adalah hash Redis bersama tanpa L1 per proses, miss dibaca lewat koneksi lepas autocommit, isi-sesudah-buang dicegah `cache::refill_checked` (handoff-s17 Progres); `s17_*`/`s18_*` di `perm_two_appstate.rs`; acceptance 2 `TARGET=karat` dua proses revoke 34-38 ms (bagian 2). Sisa: race isi-sesudah-buang yang sama di `karat-perm/src/fields.rs:masked_fields` (catatan handoff-s17 butir 5), usulan G3-fix |
| D11 | **checked** | G2D-2/G2D-3 `2e84fc5` (K-M5-33): `karat-db query::order::tests::{distinct_bermask_ditolak_g2d2, order_by_bermask_diganti_creation_desc_g2d3, sort_field_meta_bermask_diganti_g2d3}`; teks DEV-45 diselaraskan `a7c839f`; `write/perm/mask_sort_field` (4 langkah DEV-45) self-check 3/3 (W3) dan oracle vs Karat (W4). Catatan G2-fix tetap: langkah ber-deviation tidak menegaskan sisi Karat (usul asersi satu sisi, harness M7) |
| E11 | **checked** | G2E-1 `108f7cf`: `karat-desk system_settings::tests::check_single_di_cast`; `write/file/settings_reset` self-check 3/3 (W3) dan oracle vs Karat (W4) |
| E12 | **checked** | G2E-1/G2E-2: `website_settings::tests::{check_single_di_cast, parent_label_seperti_filter_document_get}`; `write/www/login_footer_topbar` self-check 3/3 (W3) dan oracle vs Karat (W4) |
| A4 sisa review G1 | **checked** | uji DB `karat-desk tests/misc_db.rs::get_open_count_nama_int_dev46` (`a741b48`, G2-fix; gagal bila pagar `name_comparable` dicabut menurut bukti G2-fix), tahap `rust` |

## 9. Isu terbuka

1. **Keputusan ORCH/user (bukan wewenang agen gerbang)**:
   - Syarat lanjut G3 `ci.sh full` M4 kini terpenuhi (lanjutan ke-2, `20261218T182316Z`). ORCH/review G3 diminta
     menilai perbaikan harness G3-fix-d (`0862187`, bagian 6): ronde pemanasan serentak P1 sebagai penegasan tujuan
     "keadaan tunak" yang sudah ada, bukan pelonggaran gerbang.
   - U3 (jadwal ulang S23): proyeksi milestone ±10,4-11,3 H > 9 H (bagian 7); ORCH membawa ke user.
   - O2b/O5/ADR 0009: bagian 6 (agen gerbang tidak memutuskan).
   - Putusan final user sebelum penutupan M5 atas U4 b dan U8 a-d (status acceptance 2/3/5 "lulus menurut tafsir U8 b-d,
     menunggu user", M5-D23 a).
2. **Rute K-M5-45 (sudah dirute ORCH pra-G3, bukan regresi)**: (a) `run_doc_method` meneruskan kwargs, S-HTTP-21 (a),
   `write/role/replicate_role` tetap D-4 501 (gagal di atas gerbang di W4 dan run `full`), sensitif keamanan, G3-fix
   dengan review G4; (b) `autoname` sesudah Document Naming Rule dan Single, gelombang 4; (c) saran CPython `. Did you
   mean: '<kandidat>'?` `getattr_whitelisted`, G3-fix atau gelombang 4; (d) `DdlSnapshot` membaca isi "sebelum" dari
   pristine (`write/customize/unique_orphan` tetap memakai langkah akhir), G3-fix harness; (e) `sha2.workspace`
   menggantikan SHA-224 tulisan sendiri `submission_queue.rs`, opsional.
3. **Usulan G3-fix baru dari G3** (pemilik ditetapkan ORCH bersama rute temuan review G3):
   - **G3-fix-a (D6 sisa, keamanan cache)**: race isi-sesudah-buang di `karat-perm/src/fields.rs:masked_fields` (kunci
     Redis `masked_fields::<doctype>::<parenttype>::<user>` tanpa TTL; nilai dari role/meta lama bisa ditulis sesudah
     pembuangan), pola `cache::refill_checked` S17 (handoff-s17 bagian isu butir 5). Uji: varian
     `perm_two_appstate.rs::g2d1_revoke_serentak_di_bawah_beban` untuk field ber-mask (DEV-45).
   - **G3-fix-b (A9 di jalur gagal)**: uji DB `karat-desk misc::scheduler` (dan uji DB lain berprefiks `karat_test_*`)
     membuang kunci Redis hanya di jalur lulus; uji yang gagal di tengah meninggalkan kunci (7 kunci di langkah 0).
     Usulan: penjaga `Drop` yang memanggil `delete_pattern` prefiks uji, pola `Workdir` di `backup_restore.rs`.
   - **G3-fix-c (kosmetik manifest)**: `crates/karat-desk/Cargo.toml` `fancy-regex.workspace` tidak dipakai lagi
     (peringatan `cargo::unused_dependencies` di setiap `cargo clippy`; pemakaian pindah ke `karat-core` bersama subset
     markdown2/`soup.rs` S19); hapus baris manifest dan sesuaikan `docs/deps.md` bila perlu.
   - **G3-fix-d (P1 oracle sesudah suite penuh)**: **selesai di lanjutan ke-2** (`0862187`, bagian 6): laporan
     `parallel` mencetak `rincian gagal` (`exception` + tiga frame terdalam `exc`); penyebab = worker gunicorn oracle
     yang dingin (kelas controller per proses dikosongkan `clear_cache(doctype=…)`), perbaikan = ronde pemanasan serentak
     P1. Sisa untuk ORCH (tidak dikerjakan): bila ingin bukti lebih kuat, run `full` tambahan berturut-turut di gerbang
     M5 (K31) akan menunjukkan ronde 1 < 16/16 bila keadaan dingin muncul lagi.
   - **Ketergantungan urutan uji DB** (diperbaiki `811124a`, dicatat untuk pemilik uji baru): uji berat
     `CI_HEAVY_DB_TESTS` berjalan di tahap `rust` (urutan crate: `karat-cli` sebelum `karat-meta`) bila `rust-db` tidak
     ikut run, dan di tahap `rust-db` sesudah `rust` pada `full`; setiap uji yang menulis Single atau tabel bersama di
     `karat_citest` wajib mengembalikan baris semula (pola `dev_smoke.rs`/`scheduler_two_procs.rs`), karena `karat-meta
     tests/dbutil_db.rs` membandingkan isi snapshot dengan keluaran oracle.
4. **Sisa review G2 yang tercatat (bagian 8)**: A6 lengan `AfterCommit::Job` dan `Invalidate` hanya tracing/WARN
   (DEV-29), bukan Error Log upstream; D11 langkah ber-`deviation` tidak menegaskan sisi Karat (usul asersi satu sisi,
   harness M7).
5. **Tidak diulang G3 (dengan alasan)**:
   - Repro gdb G2A-1 dan repro replika READONLY G2A-3 (handoff-g2fixb "Skenario untuk jendela G3" butir 1-2): titik
     putus yang sama disusun deterministik oleh uji `worker_abort_*` dan
     `callback_after_commit_gagal_ke_error_log_deferred_db` yang lulus di `make check`/`ci.sh rust`; tidak ada skenario
     difftest untuk keduanya. Butir 3 (skenario lama `write/delete/`, `write/bulk/`, `write/jobs/`, `settle_job*`) lulus
     oracle vs Karat dengan worker di W4 dan run `full`.
   - Ukur ulang NFR-2 (permintaan handoff-g2fix): butuh build release eksklusif (`res-lock release`) dan bench `oha`
     dengan Karat release, di luar anggaran memori sesi ini (oomd, bagian 11); diserahkan ke S25/G4 bersama bench
     penutupan M5. Uji Rust G2D-1 (`perm_two_appstate` `g2d1_*`) lulus di setiap run `ci.sh rust`.
   - OE untuk spec acceptance: bagian 2 (bukti tahap tetap berlaku; acceptance 4 tidak terverifikasi OE).
6. **Gagal di atas gerbang yang tetap (M5, bergerbang mulai `KARAT_MILESTONE=M5`)**:
   `read/filter_shape/between_non_ascii` (`getdate` dateutil, S-QUERY-05) dan
   `write/naming/review_dnr_sanitize_column_upper` (`sanitize_column` sqlparse, S-META-09), keduanya S23;
   `write/role/replicate_role` (butir 2a).
7. **Spec di luar proyek Playwright**: `error-log.spec.ts` tetap tidak dijalankan `ci.sh` (proyek `desk` hanya
   `desk-*.spec.ts`); G3 menjalankannya lewat konfigurasi scratch di kedua target. Penambahan proyek milik S24
   (permintaan handoff-s09).

## 10. Catatan untuk gelombang 4

1. **Uji DB berat dan Single bersama**: bagian 9 butir 3 terakhir. Uji `backup_restore::bolak_balik_db` kini benar-benar
   berjalan di CI (±87 dtk, `0589c43`): DB `<src>_a5rt` dan user-nya dibuat lalu di-DROP oleh uji; S22 (acceptance 5,
   tahap `backup-rt`) sebaiknya memakai pola pembersihan yang sama dan tidak menyentuh `karat_citest` selain baca.
2. **Pola masker IP klien**: skenario yang membaca `last_ip`/`ip_address` tanpa `db_check`/dbdiff tidak mempelajari
   `<CLIENT_IP>` (`runner.rs:learn_client_ip`); tambahkan `db_check` baca-saja seperti `04626c2`, atau pemilik
   `runner.rs` mempelajari IP sekali per run (usulan, bukan G3).
3. **Urutan seri ORDER BY**: setiap langkah yang mengurutkan berdasarkan agregat atau kolom yang bisa seri (COUNT,
   `permlevel`, nama hash) harus memakai `unordered` (pola `5090466`, `8db96ba`); gerbang flake hanya menangkapnya bila
   seri terjadi di salah satu ulangan.
4. **Spec `@M5` penulis di oracle hidup**: hanya di run berpemulihan (`requireRestoredRun()`); pembuktian
   `--repeat-each` di oracle praktis = beberapa run `ci.sh e2e-oracle`/`rust e2e-oracle` berpemulihan berturut-turut
   (G3: tujuh run).
5. **Memori host**: `ci.sh full` dengan O2b (build `ciopt` latar selama self-check) + `e2e-karat` + `rust-db` berjalan
   bersamaan; di G3 run ini dijalankan di scope `heavy.sh` (MemoryHigh 7G, MemoryMax 9G) tanpa pembunuhan oomd atau exit
   137; `MemAvailable` terendah yang terlihat ±4,9 GB (self-check + build `ciopt` + `e2e-karat` + `rust-db` bersamaan).
   Agen gelombang 4 sebaiknya tidak menjalankan build besar lain bersamaan dengan run `full` gerbang.
6. **Job sesudah commit dan langkah berikutnya**: runner hanya menunggu antrean job lewat `settle` db_check sesudah
   request langkahnya; request langkah berikut tidak menunggu sendiri. Langkah yang membaca hasil job (Contact dari
   `create_contact`, Version yang dihapus `delete_dynamic_links`, Notification Log) harus didahului db_check
   ber-`settle` di langkah pemicunya (pola `5d682f0`, `write/harness/settle_job`).
7. **`information_schema.INNODB_TRX` ter-cache ±100 ms** (bagian 4 `89a67b8`): uji yang memeriksa transaksi baru dibuka
   harus menunggu lebih dari itu, atau memakai sumber lain.
8. **Acceptance 3 berjalan juga di tahap `rust`** bila `rust-db` tidak ikut (mis. `ci.sh rust` untuk commit stempel
   S26b, M5-D23 c); barisnya tetap `acceptance:3` di `history.tsv`.

9. **Uji paralel dan cache per proses oracle** (G3-fix-d, `0862187`): oracle hidup punya dua worker gunicorn; cache yang
   hidup per proses (kelas controller, `@site_cache`) tidak dihangatkan lewat Redis. Langkah harness yang mengukur
   "keadaan tunak" oracle harus menghangatkan semua worker (ronde serentak), bukan satu request. Skenario yang
   menyimpan Custom DocPerm/Property Setter/Customize Form memicu `clear_cache(doctype=…)` di semua worker.

## 11. Lingkungan dan pembersihan

- **Kenapa VS Code mati (17.39)**: `systemd-oomd` host ini memantau `user@1001.service`
  (`ManagedOOMMemoryPressure=kill`, batas tekanan 50%, `DefaultMemoryPressureDurationSec=20s`) dan membunuh seluruh
  cgroup unit di bawahnya yang tekanan memorinya (PSI, waktu tunggu reclaim) di atas batas selama 20 dtk, walau swap 24
  GB masih longgar: yang diukur oomd adalah waktu tertahan menunggu memori, bukan sisa swap. Jurnal: 17.38.52
  `org.gnome.Shell@x11.service` (9 proses), 17.39.14 `app-com.microsoft.VSCode-*.scope` (135 proses: VS Code, sesi
  Claude, agen G3 pertama, dan semua anaknya); pola yang sama pukul 10.04 (VS Code 175 proses, Chrome 142 proses).
  Pemicunya kompilasi uji `make check` (`cargo test --workspace`, banyak `rustc` paralel dengan RSS ±1-1,5 GB) di atas
  beban tetap MariaDB oracle (±1,9 GB), MariaDB host (±1,4 GB), dan gunicorn. Mitigasi sejak catatan ORCH 20.50: setiap
  perintah berat lewat `heavy.sh` (`systemd-run --user --scope`, MemoryHigh 7G, MemoryMax 9G, `CARGO_BUILD_JOBS=2`)
  sehingga tekanan dan, bila perlu, pembunuhan jatuh ke scope perintah itu, bukan scope VS Code; satu perintah berat
  pada satu waktu; `free -m` sebelum build. Sejak 17.45 tidak ada pembunuhan oomd dan tidak ada exit 137 di G3.
- Jendela `G3-wave3` dibuka 21.32 (pid penahan 1113783, token di scratch `m5-g3b/window.env`); `.dirty` ditulis saat
  buka dan ditulis ulang (`mark_dirty.sh`, format `oracle_window_begin`) sebelum setiap run yang menulis oracle sesudah
  `finalize_oracle`/`oracle-final` menghapusnya. Semua tulis oracle (W1-W9) di dalam jendela; diakhiri W10 (01.00, 19
  Des): `restore_oracle` 1,4 dtk, verify-v5 `JUMLAH BEDA 0`, counter 94 entri sama (`tabSeries` '' 12, KT- 2,
  KT-SER-2026- 3, KTS- 7; DNR 0; Dashboard Settings 0), berkas cocok `files-v4.sha256`, `karat_pristine` cocok
  `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0, lalu `oracle_dirty_clear` dan `oracle_window_end`
  (penahan 1113783 selesai); tidak ada `.dirty`/`.window` tersisa. Lama jendela 3 jam 28 menit (batas 4 jam).
- Karat G3 hanya di 19530 dan 19535 (`karat_m5g30`, `var/sites-karat_m5g30`, pristine `karat_m5g30_pristine`); OE
  19793/19893/19993 dan DB `karat_m5g30_oe` tidak dipakai (tidak ada run OE; bagian 2). Tidak ada container `karat-m5-*`
  yang dibuat G3; slot `res-lock` hanya `playwright` lewat `res-lock run` (dilepas otomatis).
- Redis oracle hanya disentuh `restore_oracle`/`finalize_oracle` dan `redis_check` skenario di dalam jendela. Redis
  Karat hanya prefiks `karat_m5g30|*`, prefiks uji `karat_test_*` milik uji DB `ci.sh` (dibersihkan uji), dan 7 kunci
  bocor di langkah 0.
- Konfigurasi Playwright scratch (`m5-g3b/pw-g3.config.ts`) dan skrip scratch tidak di-commit; scratch hanya log, pesan
  commit, daftar skenario, dan skrip kecil, tanpa rahasia dan tanpa salinan biner.
- Tidak ada perintah yang ditolak izin (`rm`, `docker`) selama G3.
- **Pembersihan akhir (01.05, 19 Des)**: tidak ada proses `karat`/`karat-difftest`/Playwright milik G3 atau port
  19530-19539 dan OE G3 yang tersisa; slot `res-lock` bebas semua; tidak ada container `karat-m5-*`; tidak ada worktree
  selain utama (`target/wt-*` tidak ada). DB `karat_m5g30` dan `karat_m5g30_pristine` serta user `karat_m5g30@'%'`
  di-DROP (`@'10.0.2.1'` tidak ada); DB uji sementara `karat_m5g30_s2*` (`dbdiff_db`, di-DROP oleh uji) dan
  `karat_m5g30_trx` (pengukuran cache `INNODB_TRX`, di-DROP G3) tidak tersisa; `var/sites-karat_m5g30` dan
  `target/difftest/karat-serve-19530.log` dihapus; `flush_karat_redis karat_m5g30` (10 kunci), tidak ada kunci
  `karat_m5*` atau `karat_test_*` di Redis Karat. Dokumen `e2e-` di oracle hilang lewat pemulihan W10. Token jendela di
  scratch dihapus. `df -h /` 11 GB bebas (90% terpakai), `/home` 61 GB bebas; `target/` 19 GB (termasuk `target/ciopt`
  dari run `full`). DB dan berkas yang tersisa milik CI bersama: `karat_citest`, `karat_dev`, `karat_difftest`,
  `karat_pristine`, `var/sites-citest`, `var/sites-difftest`.
- **Lanjutan ke-2 (19 Des 01.06-±02.40 WIB)**: tidak ada pembunuhan systemd-oomd sejak 17.39 (18 Des) menurut jurnal
  user; semua perintah berat lewat `heavy.sh` (build/uji `karat-difftest`, `ci.sh full` 3.100 dtk) tanpa exit 137;
  `MemAvailable` selama `ci.sh full` 6,2-6,6 GB, swap 6,2/24 GB. OE `g3` (19793/19893, DB `karat_m5g30_oe`, slot `oe`
  token `oe-20261218T181558Z-…`) 01.16-01.22 lalu `down --drop` (DB dan user OE dihapus, slot dilepas, `target/oe/g3`
  dihapus). Jendela `G3-wave3b` 01.22-02.19 (pid penahan 1726699), ditutup dengan langkah akhir M5-D5 a; token di
  scratch dihapus. Tidak ada proses Karat/`karat-difftest`/Playwright, container `karat-m5-*`, DB/user `karat_m5*`,
  `var/sites-karat_m5*`, worktree `target/wt-*`, atau kunci Redis `karat_m5*`/`karat_test_*` yang tersisa; semua slot
  `res-lock` bebas. Scratch `m5-g3c` (±48 KB: log, pesan commit, skrip kecil; tanpa rahasia dan tanpa biner). `df -h /`
  11 GB bebas (90%), `/home` 61 GB bebas. Tidak ada perintah yang ditolak izin.
