# Serah terima gelombang 1 M5 (gerbang G1)

Agen gerbang G1 (workflow `wf_af18f0f5-f41`), 14 Desember 2026, mulai 10.21 WIB; agen G1 pertama terputus batas
pemakaian ±12.01, agen G1 pengganti mulai 18.04 WIB. Port 19510 (proses kedua
19511/19610; OE 19791/19891/19991 dengan DB `karat_m5g01_oe`), DB `karat_m5g1`. Acuan: [plan.md](plan.md) bagian 3.3
baris G1, prosedur jendela [handoff-s04.md](handoff-s04.md) bagian 4, M5-D5 (a, h, k), M5-D7 d, M5-D22, dan keputusan
K-M5-1..K-M5-14 ([decisions.md](decisions.md)).

Dokumen ini merangkum gelombang 1 (S1-S8, penutupan 14 Des, ORCH pasca-gelombang 1) dan hasil G1. Rincian per tahap
ada di `handoff-sNN.md`. Review adversarial G1 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini
(tidak dikerjakan agen gerbang).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, cek "Mulai dari tree bersih" | selesai (bagian 1) | `f80e59b` |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh` | selesai; sidik kasus 9 `commit-own-test` diperbaiki. Diulang sekali di HEAD akhir `fe9d9eb` (sesudahnya hanya dokumen handoff): `make check` 1.569 lulus / 0 gagal / 2 diabaikan, `cargo deny check` ok (di `226dcdf`, tanpa perubahan Cargo sesudahnya), `commit-own-test` 267/0, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `res-lock --self-test` 40/0, `test-cost.sh` 66/0, `karat-difftest --check` 552 skenario valid; self-test harness `--repeat 2` 20/20 (19e) | `f60e2b2` |
| (2) Jendela `G1-fixture-v5`: fixture v5, rekaman, data uji v5, `ci.sh full` | selesai: langkah 1-17; run 4 gagal `difftest` (2 sebab, diperbaiki agen pengganti 19b-19c); jendela kedua `G1-fixture-v5-2` 18.14-19.01, `ci.sh full` run 5 LULUS, langkah akhir M5-D5 (a) lulus (bagian "Progres jendela") | `d6d54ba`, `78f5b41`, `80a13cb`, `d702512`, `aa209ea`, `05eb310` |
| (3) Notice dan baris registri multi-tahap, "Upstream map" | selesai | `9173af7` |
| (4) `interfaces.md` dicocokkan dengan HEAD | selesai (K-M5-10, bagian 9, bagian 11 tambahan) | `d47e71b` |
| (5) Pemantauan ambang 3x dan proyeksi | selesai (bagian 7; proyeksi CI M5-D4 bagian 6) | `a1218d7`, commit ini |
| (6) Handoff gelombang 1 lengkap | selesai (bagian 2-10) | `fe9d9eb`, commit ini |
| (7) Pembersihan | selesai (bagian 10); `docker rm romantic_pasteur` ditolak izin (tindakan manual) | commit ini |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3).

| Langkah (handoff-s04 4.1) | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| 0 Prasyarat | 10.21 | 10.27 | tree bersih, `.dirty` tidak ada, `df -h /` 11 GB, `res-lock mem` memenuhi; `make check` 1.567/0/2, `cargo deny` ok, `commit-own-test` 267/0 (sesudah perbaikan sidik kasus 9), `stub_registry` M4 13/0, `res-lock --self-test` 40/0, `test-cost.sh` 66/0; jam DB mulai `2026-12-14 03:27:09` |
| 1 Buka jendela | 10.27 | 10.27 | `oracle_window_begin G1-fixture-v5`: pid 3197610, token di scratch `m5-g1/window.env`, `.dirty` ditulis (`prev=` kosong) |
| 2 Simpan v4 | 10.27 | 10.28 | `karat-oracle:v16.63.1-v4` = `sha256:a5e0c81e96d6…` label `32b8cad38f699454`; salinan `snapshot-v4.sql.gz` (`876a249b…`) di scratch |
| 3 Pemulihan awal v4 | 10.28 | 10.29 | antrean kosong; sisa insiden S7 sebelum pemulihan: `tabSessions` 10, Deleted Document 56, Comment 84, Activity Log 1.771, Redis cache 1.257 kunci termasuk `_user_settings`. `restore_oracle` cepat (O1): 5 DML, 0 rebuild, `reset-db` 0,68 dtk, total **1,61 dtk**; sesudahnya `tabSessions` 0, Deleted Document 0, Comment 30 (seed), Redis cache 0 kunci; `verify-v4.sql` 0. Pembanding lama `KARAT_RESTORE_FULL=1 restore_oracle` (impor penuh): **37,4 dtk**, `verify-v4.sql` 0. `reset-db --verify-only --manifest fixtures/pristine-v4.sums` kode 0 |
| 4 Rebuild lapis fixture | 10.29 | 10.30 | `DOCKER_BUILDKIT=0 oracle/build.sh` 130 dtk: `karat-oracle:v16.63.1` = `sha256:0af22573ca67…`, label `karat.fixture-hash` **`4787cfecbdb580c0`** |
| 5 Nyala ulang | 10.30 | 10.31 | `make oracle-up` 33 dtk tanpa build ulang, semua container image baru, `ping` pong |
| 6 Migrate | 10.31 | 10.31 | 13 dtk, `Executing karat_fixtures.patches.seed_v5`, tanpa traceback; scheduler tetap *disabled*; jam DB `2026-12-14 03:31:25` |
| 7 Antrean kosong | 10.31 | 10.31 | `show-pending-jobs` kosong pada cek pertama (worker `queue` sudah memproses); Error Log baru sejak 03:27:09 = 0 |
| 8 Verifikasi | 10.31 | 10.32 | `verify-v5.sql` 132 cek, `JUMLAH BEDA 0 0 ok` |
| 9 Snapshot v5 | 10.32 | 10.33 | `FORCE=1 scripts/snapshot.sh` 2 dtk: `snapshot.sql.gz` 352K sha256 `44ce63ff9e64…`; `files.tar` 6 berkas sha256 `c972d331…` = v4 (tidak berubah di git); `verify_files oracle` OK. Uji pemulihan: `restore_oracle` membangun `karat_pristine` v5 (38 dtk total), `reset-db` 0 DML; `verify-v5` 0; `verify_files` OK; `restore_oracle` cepat berikutnya 0,91 dtk. `fixtures/pristine-v5.sums` (344 tabel, 0 objek) ditulis `reset-db --write-manifest --label snapshot:44ce63ff…`; `reset-db --verify-only --manifest fixtures/pristine-v5.sums` DB oracle kode 0 |
| 10 Login pertama user v5 | 10.33 | 10.33 | `CHECKSUM TABLE` semua tabel sebelum/sesudah tiap user (`user_limited`, `user_sysmgr`, `user_follow`, `user_nonotif`): login 200, `get_logged_user` benar, `/desk` 200, logout CSRF 200; tabel berubah hanya `tabActivity Log`, `tabUser` untuk keempatnya (sama dengan `user_limited`, K-M5-11); Notification Settings keempat user v5 tetap (`creation` = `modified` = seed). Token `ktsysmgrkey0001:…` -> `user_sysmgr@example.com`; `get_password` `kt5-badtoken` 417 |
| 11 DB dan site Karat G1 | 10.33 | 10.34 | `FORCE=1 KARAT_DB=karat_m5g1 … scripts/karat-env.sh` 38 dtk (`var/apps` disalin ulang `v16.63.1+4787cfecbdb580c0`, 6 berkas); `verify-v5.sql` di `karat_m5g1` 0 |
| 12 Rekam ulang | 10.34 | 10.35 | `record-boot.sh`: `boot-administrator.json` tidak berubah; `record-page-desktop.sh`: tidak berubah; `record-nav-corpus.sh`: `desktop_page_*.json` berubah (shortcut Workspace Flow dibuat ulang migrate, derau sama dengan v4). `misc::desk_page` 6/0, `nav_db` (karat_m5g1) 5/0 |
| 13 Matrix dan `gen` | 10.35 | 10.52 (`--repeat 2` read/meta) | 7 DocType v5 ditambah ke `read-meta.yaml` (383 = `tabDocType` `karat_m5g1`; `tabDocType Link` 17 parent tetap); `gen` 6 berkas `read/meta` diubah, `gen --check` lulus. `--self-check --only read/meta/ --repeat 2`: 22/22, 1.582 PASS, counter oracle tetap (86 entri) |
| 14 Daftar tolak counter | 10.36 | 10.36 | `counter-doctypes --check` sama (19 DocType) |
| 15 Seed dan pristine | 10.36 | 10.36 | `seed-docs`: 371 dokumen dari 39 tabel (+21 baris); `--check` lulus di `karat_m5g1` dan DB oracle. Manifest pristine di langkah 9 |
| 16 Data E2E | 10.37 | 10.43 | `npm run gen-data` (jendela terekspor): `limited-can-read.json` +4 DocType (88). Run pertama 2 spec @M4 gagal karena data v5 (oracle = kebenaran): modul `Karat Fixtures V5` di `module_sidebars`/menu Modules `user_perm2` (`desk-perm-nav.spec.ts`), dan `Search for KT` hilang dari awesomebar `user_limited` karena opsi KT berskor fuzzy > 100 melebihi `maxItems: 99` (`desk-user-limited.spec.ts`). Spec disesuaikan tanpa melonggarkan isi (bagian 4); run ketiga 10 lulus, 1 dilewati (tes i berpemulihan). `oracle-methods.json` dikembalikan ke HEAD (rekaman G4 `3995bc7` lebih lengkap: 29 method) |
| 17 Website | 10.44 | 10.45 | `DIFFTEST_DB=karat_m5g1 … scripts/difftest.sh --only www/ --milestone M4`: 22/22 bergerbang lulus; `write/www/login_footer_topbar` (M5) gagal 501 S-DOC-12 seperti diharapkan. Run pertama tanpa `--milestone` gagal 5 skenario `www/` karena urutan path: skenario reset `write/www/login_footer_topbar` mengubah Website Settings oracle dan skenario shared sesudahnya membaca footer (bukan regresi; isu terbuka bagian 8) |
| Tambahan [GERBANG] | 10.45 | 10.50 | Harness `DIFFTEST_RESTORE=all … --self-check --only write/harness/ --repeat 2`: 20/20, 86 PASS, 0 FAIL (termasuk `ddl_*` terhadap oracle hidup). Meta oracle sesudah reset skema: 12 kali `getdoctype KT V4 Misc` tanpa `custom_e2e_ddl`/`company_name_index`, meta v2 hanya field dasar. Self-check 15 skenario gelombang 1 (M5 + DEV-46): 15/15, 153 PASS. Oracle vs Karat G1: bagian 3 |
| 18a `ci.sh full` M4 run 1 | 10.53 | 10.59 | `20261214T035312Z` GAGAL di `rust` (uji DB `misc::session_defaults` membaca `karat_citest` v5 dengan harapan v4); dihentikan G1 (TERM) di tengah `difftest` sesudah `e2e-oracle` ok dan `audit` ok, untuk memperbaiki semua uji DB v5 sekaligus. Jendela tetap dipegang G1 (`ci.sh` tidak membuka jendela sendiri) |
| 18b Perbaikan data uji v5 | 10.59 | 11.09 | Uji DB penuh terhadap `karat_m5g1` menemukan 11 gagal karena rekaman/harapan v4: perekam `boot-nav-record.sh`, `boot-nav-variants-record.sh` (berubah), `boot-custom_icon-record.sh` (tetap), `gen_perm_oracle.py`, `gen_perm_write_oracle.py`, `gen_dbutil_oracle.py` dijalankan ulang di oracle v5 (nol tulis/rollback); harapan `boot_db` (KT Queued Submit), `misc_db` dan `misc::session_defaults` (Session Default v5) diperbarui; `nav::widgets` dan `custom_icons_dari_db` hanya gagal karena DB uji tercemar run serentak (lulus di DB yang dipulihkan). Satu-satunya gagal tersisa: `dbdiff_db.rs:reset_schema_aware_rebuild_and_mutation` gagal bila token jendela terekspor (uji pagar oracle hidup); `ci.sh` tahap rust kini `env -u KARAT_ORACLE_WINDOW cargo test --workspace` (bagian 4) |
| 18c `ci.sh full` M4 run 2 | 11.09 | 11.15 | `20261214T040911Z`: `oracle` ok 9 dtk, `rust` ok 174 dtk (1.567 lulus, 0 gagal, 2 diabaikan), `e2e-oracle` ok (17 passed, termasuk `desk-password.spec.ts` @M5), `audit` ok; `e2e-karat` bergerbang 16 passed tetapi H9 GAGAL oleh satu baris `Karat M1: method frappe.geo.country_info.get_country_timezone_info` dari spec @M5 mode laporan `desk-password.spec.ts` (form KT Types). Dihentikan G1 (TERM) di tengah self-check `difftest` (94 skenario) |
| 18d Perbaikan H9 | 11.15 | 11.16 | H9 gerbang < M5 hanya memindai bagian log sebelum run laporan `@M5` (M5-D3): `e2e/scripts/run-tagged.sh` menulis batas ukuran log (`E2E_H9_MARK`/`E2E_H9_LOGS`), `scripts/e2e-karat.sh` memutus H9 atas bagian sebelum batas dan mencetak bagian sesudahnya sebagai `H9 (laporan @M5, M5-D3)` (baris `h9_m5_issues` di ringkasan). Diuji dengan log tiruan (baris sebelum batas = isu gerbang, sesudah = laporan); `ci-e2e-report-test.sh` 105/0 |
| 18e `ci.sh full` M4 run 3 | 11.17 | 11.24 | `20261214T041653Z`: `oracle` ok 9 dtk, `rust` ok 168 dtk, `e2e-oracle` ok (Playwright 111 dtk, 17/17), `audit` ok; `e2e-karat` bergerbang 16 passed tetapi H9 GAGAL karena perbaikan 18d menghitung path log absolut sesudah `cd e2e` (batas tercatat `/karat-serve.log 0`, log gerbang kosong: "tanpa handshake /socket.io"). Dihentikan G1 di tengah `difftest` |
| 18f Perbaikan H9 kedua | 11.24 | 11.27 | path absolut dihitung sebelum `cd e2e`; batas hanya dipakai bila path persis sama dan ukuran > 0, selain itu seluruh log dipindai (tegas). Diuji dengan `npx` tiruan atas `run-tagged.sh` asli dari akar repo tiruan: D-4 di run @M5 = laporan (rc 0), D-4 di run bergerbang = `H9 GAGAL` (rc 1) |
| 18g `ci.sh full` M4 run 4 | 11.23 | ±11.56 | `20261214T042332Z` (HEAD `3d91405`): `oracle`, `rust`, `e2e-oracle`, `audit`, `e2e-karat` ok; `difftest` GAGAL (`failed_gating` 1, total 1.982 dtk): (a) `write/delete/review_items_int_join` langkah 5, 6, 10 dan dbdiff (oracle 500 `TypeError` join, Karat 200) karena DEV-46, ikutannya dbdiff penuh segmen sebelum reset `write/desk/dashboard_settings_create` (10 tabel); (b) dbdiff penuh segmen sebelum reset `write/perm/share_write`: `__Auth: decrypt password baris 1: InvalidToken` (2 kali) dari token kunci lain fixture v5 `kt5-badtoken`. `finalize_oracle` LULUS (reset-db 9 DML, `verify-v5` 0, counter 86 sama, berkas cocok, `--verify-only` sama, `.dirty` dihapus). Agen G1 pertama terputus batas pemakaian ±12.01; pid penahan jendela 3197610 mati, kunci bebas |
| 19a Jendela kedua dibuka (agen G1 pengganti) | 18.14 | 18.15 | `oracle_window_begin G1-fixture-v5-2`: pid 146937, token di scratch `m5-g1b/window.env`, `.dirty` ditulis. Pembuka: `restore_oracle` cepat 1,87 dtk (reset-db 0 DML), `verify-v5` `JUMLAH BEDA 0`, counter 86 entri sama dengan `karat_pristine`, berkas oracle cocok `files-v4.sha256`, `reset-db --verify-only --manifest fixtures/pristine-v5.sums` sama, `tabSessions` 0 |
| 19b Perbaikan (b) dbdiff `__Auth` | 18.05 | 18.12 | aturan sempit `decrypt_invalid` (hanya token persis `seed.py:BADTOKEN` literal; token gagal lain tetap dilaporkan; token terdaftar yang bisa didekripsi = aturan basi). Alternatif G1 pertama ("lapor hanya bila semua token kolom gagal") ditolak karena lebih longgar (`d702512`) |
| 19c K-M5-16 dan K-M5-15 diterapkan | 18.12 | 18.20 | `review_items_int_join` di KT AutoInc + langkah KT Simple DEV-46 (`aa209ea`); ADR 0008 B2, DEV-54, pemanasan `login_lockout`, skenario baru `login_fail_cold_cache` (`05eb310`). Self-check oracle berpemulihan 3/3, 45 PASS. Oracle vs Karat (`karat_m5g1`, 19510): `login_lockout` 20/20, `login_fail_cold_cache` 3 PASS + 1 DEV-54, `review_items_int_join` 18 PASS + 3 DEV-46, dbdiff skenario PASS. Dua run subset pertama gagal hanya `ip_address` 10.0.2.1 vs 127.0.0.1 di dbdiff `login_lockout` karena belum ada skenario ber-login dengan `db_check` sebelumnya (isu runner bagian 8 butir 5); dengan `write/api/commit_rollback` di depan lulus |
| 19d `ci.sh full` M4 run 5 | 18.21 | 18.58 | `20261214T112128Z` HEAD `226dcdf`: **LULUS**, `total ok 2222s`; semua tahap ok, `finalize_oracle` ok (verify-v5 0, counter sama, berkas cocok, `--verify-only` sama, `.dirty` dihapus). Rincian bagian 6 |
| 19e Self-test harness `--repeat 2` ulang | 18.58 | 19.00 | `dbdiff.rs` berubah sejak 10.45, jadi diulang: `DIFFTEST_RESTORE=all … --self-check --only write/harness/ --repeat 2` 20/20, 86 PASS, 0 FAIL, 0 5xx, 73 dtk. Menulis oracle sesudah `finalize_oracle`, jadi langkah akhir diulang (19f) |
| 19f Langkah akhir M5-D5 (a) dan tutup jendela | 19.01 | 19.01 | `KARAT_MILESTONE=M4 scripts/ci.sh oracle-final` `20261214T120131Z` LULUS untuk `fe9d9eb`: reset-db oracle <- `karat_pristine` 8 DML, `verify-v5` `JUMLAH BEDA 0`, counter 86 entri sama dengan pristine snapshot (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0), berkas oracle cocok `files-v4.sha256`, `reset-db --verify-only --manifest fixtures/pristine-v5.sums` sama; diperiksa ulang: `tabSessions` 0, Redis cache oracle `DBSIZE` 0 (tidak ada `_user_settings`). `oracle_window_end` (pid 146937), tidak ada `.dirty`/`.window`; berkas token jendela kedua dan sisa token jendela pertama di scratch dihapus |

## 1. Pemeriksaan awal (langkah 0)

- `git status --short` kosong di HEAD `ea969cd`; tidak ada proses `karat serve`/`worker`/Playwright, tidak ada OE
  (`docker ps` hanya container oracle, `karat-redis-cache-1`, dan sisa lama yang tercatat di bagian Lingkungan).
- `SHOW DATABASES LIKE 'karat%'`: `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`; tidak ada user
  MariaDB `karat_m5*`; tidak ada `var/sites-karat_m5*`; Redis Karat hanya prefix `karat_dev`, `karat_citest`,
  `karat_difftest`, ditambah `socketio_auth_secret`.
- Tidak ada `/tmp/karat-oracle.lock.dirty` atau `.window`; semua slot `res-lock.sh` bebas; `res-lock.sh mem` 10.25:
  MemAvailable 7.384 MiB, laju swap-in 0 halaman/detik, swap terpakai 8.177 MiB (informasi).
- Port `193xx`-`199xx`, `8021`-`8025`, `16398` bebas (hanya oracle 8020).
- `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/` 43 GB -> 7,2 GB (disk `/home`); `df -h /` 11 GB.
- Semua langkah "(1)" diulang di HEAD akhir sebelum serah terima (bagian 2).

## 2. Syarat lanjut G1 (plan bagian 3.3)

| Syarat | Hasil |
| --- | --- |
| `ci.sh full` M4 lulus di v5 | **Lulus.** Run 5 `20261214T112128Z` untuk HEAD kode akhir `226dcdf`: `total ok 2222s` (bagian 6) |
| `verify-v5.sql` = 0 | **Lulus.** 132 cek `JUMLAH BEDA 0` di DB oracle sesudah migrate (langkah 8), sesudah uji pemulihan (langkah 9), di `karat_m5g1` (langkah 11), di pembuka jendela kedua (19a), di `finalize_oracle` run 4 dan run 5, dan di langkah akhir (bagian "Progres jendela") |
| Self-test harness `--repeat 2` stabil | **Stabil.** `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2` di jendela: 20/20 (10 skenario x 2, termasuk `ddl_index`, `ddl_modify`, `ddl_reset`, `ddl_reset_after` terhadap oracle hidup), 86 PASS, 0 FAIL, 0 DEV, 0 5xx; jendela pertama 64 dtk (10.45), diulang di jendela kedua sesudah `dbdiff.rs` berubah (19.00, 73 dtk, hasil sama) |
| `reset-db --verify-only` lulus di DB oracle | **Lulus.** Kode 0 di DB oracle v4 terhadap `pristine-v4.sums` (langkah 3) dan di DB oracle v5 terhadap `pristine-v5.sums` (langkah 9, 19a); juga di `finalize_oracle` run 4 dan run 5 dan di langkah akhir |
| Signature M5-D1 cocok dengan HEAD | **Cocok** dengan dua perubahan tercatat: `zxcvbn -> Result` (K-M5-10) dan bentuk nyata harness bagian 9 (teks lama indikatif); bagian 11 tambahan aditif (`docs/m5/interfaces.md`, commit `d47e71b`) |

## 3. Skenario `reset`/`ddl` gelombang 1 terhadap oracle hidup (jendela G1)

Self-check terhadap oracle hidup v5 berpemulihan (`DIFFTEST_RESTORE=all`, 10.47): 15 skenario gelombang 1 (semua M5
ditambah `write/bulk/delete_items_bool_name` DEV-46) **15/15, 153 PASS, 0 FAIL**, dan `write/harness/` `--repeat 2`
20/20 (bagian 2). Oracle hidup vs Karat G1 (`karat_m5g1`, 19510, `--milestone M4`, 10.49):

| Skenario | Hasil | Catatan |
| --- | --- | --- |
| `read/fixture/v5_users` (S4) | LULUS | user v5 login/`/desk`/logout dan token `user_sysmgr` sama di kedua sisi |
| `read/auth/get_password`, `read/auth/password_strength` (S8, S6) | LULUS | `kt5-badtoken` 417 di kedua sisi |
| `read/misc/get_open_count` (S7), `read/perm/if_owner_shared`, `read/user/getdoc_user_forbidden` | LULUS | |
| `write/delete/non_str_name` (S1, DEV-46) | LULUS (langkah DEV dilaporkan DEV) | |
| `write/timeline/getdoc_seen` (S7) | LULUS | `_seen` sama |
| `write/auth/send_login_link_rate` (S8) | LULUS | Retry-After bertoleransi |
| `write/harness/ddl_reset_after` (S2) | LULUS | meta oracle segar sesudah reset skema |
| `write/harness/ddl_index`, `ddl_modify`, `ddl_reset` (S2) | gagal di luar gerbang | Karat 501 tulis Custom Field/Property Setter (S12/S16), seperti diharapkan |
| `write/auth/login_lockout` (S8) | jendela pertama: **16 PASS / 3 FAIL persis** seperti handoff-s08 (langkah 1 raw `exception`/`exc`, langkah 16 owner Activity Log, dbdiff owner/modified_by). Sesudah K-M5-15 (ADR 0008 B2, jendela kedua 18.19): **LULUS 20/20** termasuk dbdiff dan `db_check` owner | run subset tanpa skenario ber-login dengan `db_check` sebelumnya menunjukkan `ip_address` 10.0.2.1 vs 127.0.0.1 (masker `<CLIENT_IP>` belum dipelajari, bagian 8 butir 5) |
| `write/auth/login_fail_cold_cache` (baru, K-M5-15) | LULUS: 3 PASS + 1 DEV-54 (langkah 1: `raw` 138 vs 72 karakter karena `exception`/`exc`, owner/modified_by Activity Log Administrator vs Guest); self-check 4/4 | |
| `write/delete/review_items_int_join` (M3, K-M5-16) | LULUS: 18 PASS + 3 DEV-46 (500/200, 500/200, 404/202), dbdiff skenario PASS; self-check 21/21 | bagian KT AutoInc tegas (500 `TypeError` join, item sukses tetap ter-commit) |
| `read/filter_shape/between_non_ascii` (S23), `read/perm/website_shared` langkah 2 (S17), `write/guard/review_global_search_child` (S9), `write/naming/review_dnr_sanitize_column_upper` | gagal di luar gerbang | pemilik gelombang berikutnya, tidak berubah oleh G1 |
| `write/bulk/delete_items_bool_name` (M4, DEV-46) | gagal di run subset: dbdiff `tabUser.last_ip` 10.0.2.1 vs 127.0.0.1 | artefak run subset (skenario token/Guest tanpa IP klien yang sudah dipelajari runner); di run penuh lulus (bagian 6) |

Website: `www/` 22/22 bergerbang lulus (langkah 17). Meta oracle sesudah reset skema: lihat langkah "Tambahan".

## 4. Perbaikan integrasi G1

1. `scripts/commit-own-test.sh` kasus 9: sidik baris S3 24 (ab9feb8 menambah 2 baris tanpa memperbarui uji) (`f60e2b2`).
2. Data E2E dan dua spec @M4 mengikuti oracle v5 (`d6d54ba`): `desk-perm-nav.spec.ts` modul `Karat Fixtures V5`
   (module_sidebars dan menu Modules `user_perm2`); `desk-user-limited.spec.ts` awesomebar "KT" menunggu `KT Simple
   List` karena `Search for KT` (index 100) terdorong keluar `maxItems: 99` oleh opsi KT berskor fuzzy > 100. Isi yang
   diperiksa tidak dilonggarkan; yang berubah hanya item penanda tunggu untuk satu kueri.
3. Rekaman oracle uji DB dibangkitkan ulang terhadap v5 dan harapan v4 diperbarui (`80a13cb`, langkah 18b).
4. `scripts/ci.sh` tahap rust: `env -u KARAT_ORACLE_WINDOW cargo test --workspace` (`80a13cb`). Tanpa ini setiap
   `ci.sh full` (yang selalu berjalan di jendela) gagal di uji pagar `dbdiff_db.rs`, karena uji mewarisi token jendela.
   Belum pernah terlihat karena `ci.sh full` belum dijalankan sejak pagar S2 masuk.
5. Registri multi-tahap, notice, upstream-map (`9173af7`) dan `interfaces.md` (`d47e71b`).
6. H9 `scripts/e2e-karat.sh` + `e2e/scripts/run-tagged.sh` (langkah 18d, `45fb3c6`): baris `Karat M1:` dari spec `@M5`
   mode laporan tidak lagi menggagalkan H9 gerbang < M5. Tanpa ini setiap spec `@M5` yang menyentuh D-4 di Karat
   (pasti terjadi sepanjang M5) menggagalkan `e2e-karat` gerbang M4, bertentangan dengan M5-D3 ("mode laporan").
7. dbdiff `__Auth` (agen pengganti, `d702512`): aturan `decrypt_invalid` di `scenarios/write/dbdiff.yaml` berisi persis
   token `seed.py:BADTOKEN` (KT Types `kt5-badtoken`, F7). Hanya token itu dibandingkan literal; token lain yang gagal
   didekripsi tetap `InvalidToken` (termasuk satu token salah di antara token benar), token terdaftar yang bisa
   didekripsi = aturan basi, `--check` menolak `decrypt_invalid` tanpa `decrypt`. Alternatif agen G1 pertama (laporkan
   hanya bila semua token kolom satu sisi gagal; diff tersimpan di scratch `m5-g1b/dbdiff-alt-allfail.diff`) ditolak
   karena lebih longgar. Catatan: uji unit draf pertama gagal karena token "lain" hanya mengubah karakter terakhir
   sebelum `==`, yang bit rendahnya dibuang dekoder base64 (token tetap valid).
8. K-M5-16 (`aa209ea`): `write/delete/review_items_int_join` tujuan M3 diuji tegas di KT AutoInc (`isolation: reset`),
   langkah KT Simple bernama angka ber-`deviation: DEV-46` diikuti langkah baca tegas; DEV-46 mencantumkan skenario.
   Pemindahan selesai dalam ±15 menit (bukan butir G1-fix).
9. K-M5-15 (`05eb310`): ADR 0008 (diterima, B2), DEV-54, pemanasan `login_lockout`, skenario baru
   `write/auth/login_fail_cold_cache`, K-M5-15..K-M5-19 di `decisions.md`.

## 5. Ringkasan per tahap gelombang 1

Rincian di `handoff-sNN.md`; laporan agen di scratch workflow `wf_85420bf3-f50` (dirender ORCH).

| Tahap | Hasil utama | Syarat selesai |
| --- | --- | --- |
| S1 kontrak, DEV-46, O2 ([handoff-s01.md](handoff-s01.md)) | kerangka lintas tahap (`d71f456`), DEV-46 `name_comparable` (`7d23230`), inventaris notice, verifikasi review pembuka (R0A-1 diperbaiki; R0A-3/R0A-4 CONFIRMED di OE; B12 checked) | terpenuhi (penutupan 14 Des: DEV-46 OE dan oracle hidup G1 lulus) |
| S2 harness I ([handoff-s02.md](handoff-s02.md)) | pagar oracle hidup, `.dirty`, reset sadar-skema, `reset-db`/`schema`, W4 MyISAM, O1, penjaga M5-D21, `oracle-sandbox.sh` (OE terbukti), `roundtrip.sh`, skenario `ddl_*` | terpenuhi |
| S3 harness II ([handoff-s03.md](handoff-s03.md)) | runner OE, O3 `EVAL_RO`, O7, O8 kerangka, W7, `ci-stats.py`, helper E2E, pagar cakupan oracle hidup (`--fence-check`), toleransi Retry-After, rumus seed `global-setup.ts` | terpenuhi |
| S4 fixture v5 ([handoff-s04.md](handoff-s04.md)) | modul `Karat Fixtures V5`, `seed_v5`, `verify-v5.sql`, uji kering 3 run, prosedur jendela | terpenuhi; snapshot dibuat G1 |
| S5 jobs I ([handoff-s05.md](handoff-s05.md)) | kontrak J0, antrean Inline, `KARAT_JOBS_BACKEND`, kerangka CLI, `update_site_config` | terpenuhi |
| S6 zxcvbn ([handoff-s06.md](handoff-s06.md)) | `karat-zxcvbn` (vektor emas 164/164, property 900/900), `test_password_strength`, spec `desk-password.spec.ts` | spec lulus di oracle (`ci.sh full` e2e-oracle G1); di Karat gagal mode laporan (`get_country_timezone_info` D-4, bagian 8) |
| S7 dokumen dan cache ([handoff-s07.md](handoff-s07.md)) | `run_onload_dispatch`, `add_seen`/`add_viewed`, virtual `active_sessions`, perm_log, pembersihan cache after-commit/rollback, `get_open_count` (+ timeout `{"count": []}`) | terpenuhi; `getdoc_seen` lulus oracle hidup G1 |
| S8 auth II ([handoff-s08.md](handoff-s08.md)) | tracker login, `@rate_limit`, Password field, `get_password` | `send_login_link_rate` lulus oracle hidup G1; `login_lockout` 16/3 menunggu keputusan draft ADR 0008 |

## 6. `ci.sh full` M4 di v5, waktu CI, dan proyeksi M5-D4

**Run lulus**: `KARAT_MILESTONE=M4 scripts/ci.sh full` run 5 `20261214T112128Z` untuk HEAD `226dcdf` (kode akhir G1;
commit sesudahnya hanya dokumen), di jendela `G1-fixture-v5-2`: `total ok 2222s` (37,0 menit, di bawah anggaran 45
menit M5-D4). Run sebelumnya: run 1-3 dihentikan G1 pertama untuk perbaikan (langkah 18a-18f), run 4
`20261214T042332Z` (HEAD `3d91405`) gagal hanya `difftest` (dua sebab, diperbaiki 19b-19c), total 1.982 dtk.

| Tahap / bagian (run 5) | Hasil | Durasi |
| --- | --- | --- |
| `oracle` | ok | 8 dtk |
| `rust` ‖ `e2e-oracle` | ok / ok | pasangan 206 dtk: `rust` ±205 dtk (1.569 lulus, 0 gagal, 2 diabaikan; kompilasi uji 36 dtk karena `dbdiff.rs` berubah; `check-m4-docs` final LULUS), `e2e-oracle` ±122 dtk (Playwright 17 passed 2,0 menit, termasuk `desk-password.spec.ts` @M5) |
| `audit` | ok | 4 dtk |
| `difftest` ‖ `e2e-karat` | ok / ok | 2.003 / 2.004 dtk; `e2e-karat:h9` tegas 0 isu, `e2e-karat:m5` laporan rc=1 (`desk-password.spec.ts` di Karat, bagian 8 butir 7) |
| `difftest:self-check` | 552/552 lulus, 5.527 PASS | 861 dtk (reset 90x/75,5 dtk, property 4,2 dtk, tunggu job 297/memo 134/153,6 dtk) |
| `difftest:oracle-vs-karat` | ok (bergerbang lulus; 12/20 di atas gerbang lulus, tidak bergerbang) | 1.117 dtk (reset 90x/42,3 dtk, `end_pause` 110,4 dtk, dbdiff penuh 24,5 dtk, property 16,8 dtk, tunggu job 300/memo 174/104,3 dtk) |
| pemulihan O1 | `restore-oracle` 1,5/1,4 dtk, `restore-karat` **1,9 dtk** (run 4: 36,6 dtk impor penuh karena pristine `karat_difftest` belum v5) | |
| paralel P1-P4, roundtrip, `oracle-final` | semua ok | roundtrip 20 dtk; `oracle-final` 4 dtk |
| `d4-log` / 5xx | tegas 14 baris (semua dari skenario M5 di atas gerbang, laporan) / 501=14, khusus Karat 0, tiruan oracle 551 | |
| `restore:cadangan` | `karat_citest` (tabel probe uji, K-M5-17, bagian 8 butir 2) | tahap tetap ok lewat impor penuh |

**`ci-stats.py`** (`python3 -I scripts/report/ci-stats.py --full-only --last 1`): direktori terberat self/ovk (dtk)
`desk/realtime` 142/139, `write/delete` 73/91, `write/naming` 64/62, `write/validate` 43/60, `write/file` 45/56,
`desk/limited` 43/43, `write/lifecycle` 36/40, `write/harness` 32/32, `read/meta` 23/39, `desk` 22/38.

**W7 per skenario** (badan skenario dari `difftest.log` run 5; run 4 dalam kurung):

| Jenis | n | self rerata (median) | ovk rerata (median) |
| --- | --- | --- | --- |
| shared | 496 | 0,94 (0,50) dtk [0,86] | 1,43 (0,90) dtk [1,15] |
| `isolation: reset` | 45 | 5,45 (4,50) dtk [5,03] | 4,89 (3,50) dtk [4,48] |
| realtime (`desk/realtime`) | 11 | 12,91 (11,00) dtk [12,67] | 12,59 (11,20) dtk [12,11] |

Biaya tambahan per skenario baru: shared ±2,4 dtk (self + ovk); reset ±11-13,5 dtk (badan + reset kedua sisi
±2,6 dtk + segmen dbdiff penuh ±0,5 dtk); realtime ±25,5 dtk. **Proyeksi gerbang M5** (dasar run 5 2.222 dtk; dasar run 4
1.982 dtk dalam kurung, selisih keduanya derau host): ±55 skenario reset baru (ci.md 5.5) +616-743 dtk; ±65-80 skenario
shared/realtime baru +154-190 dtk bila semuanya shared, ditambah 0-347 dtk bila sampai 15 di antaranya realtime;
property password ±75 dtk; spec E2E admin ±9 menaikkan `e2e-oracle` ke ±257 dtk sehingga pasangan `rust ‖ e2e-oracle`
naik ≤ 51 dtk; `backup-rt` (O8, berpasangan dengan `difftest`) dan `karat_jobs_idle` (W5 serentak) di luar jalur kritis.
Jumlah: **±51-60 menit (±47-56)** tanpa O4; dengan O4 (ci.md 7.1: hemat 250-330 dtk) **±46-56 menit (±42-52)**.
Penyumbang terbesar adalah skenario reset (±10-12 menit). Menurut M5-D4 ini memicu jalur bersyarat bila proyeksi G2
dengan O4 tetap > 42 menit (G2-fix-c O2b dan draft ADR O6 oleh ORCH di G2); angka G2 harus diukur ulang dengan suite
nyata gelombang 2. Penghematan O1-O3/O7 yang sudah terealisasi: run M4-suite 33,0-37,0 menit vs rerata tiga run
penutupan M4 41,4 menit.

**`rust` vs `e2e-oracle` (untuk S3b)**: `rust` lebih lama di semua run G1 (run 2-4: 174/168/167 dtk vs Playwright ±113
dtk; run 5: 205 vs ±122 dtk). Menurut M5-D4, S3b memindah uji DB berat (`backup_restore`, `scheduler_two_procs`,
`schema_db`) ke tahap latar O8 yang berpasangan dengan `difftest` begitu uji itu masuk.

**Biaya nyata probe `EVAL_RO`** (`INFO commandstats` `redis-queue` oracle sebelum/sesudah run 5): `eval_ro` +1.868
panggilan, +459.938 µs (±246 µs per panggilan, ±0,46 dtk CPU Redis per run); `llen` +1.280, `zcard` +659. Tidak
terukur dampaknya di waktu dinding (`jobs-wait` self-check 153,6 dtk untuk 297 tunggu, 134 memo; probe lama 0).

**Sampler `Threads_connected`** MariaDB oracle 3320 per 10 dtk selama run 5 (scratch `m5-g1b/threads.log`, 223 sampel):
min 1, median 9, maks 14; selama run 3-4 (G1 pertama, `m5-g1/threads.log`, 294 sampel) min 1, median 5, maks 17.
`Max_used_connections` 54 (kumulatif sejak server oracle mulai 3 hari lalu, bukan run ini). Gelombang 1 berjalan tanpa
agen gerbang, jadi tidak ada sampler selama gelombang 1 sendiri.

**`ROUNDTRIP_SCHEMA_BASE` diputuskan G1: bawaan tanpa env** (DB site oracle sesudah suite yang sama), sesuai usulan S2.
Bukti: S2 R1-R4 (handoff-s02 "Usulan `ROUNDTRIP_SCHEMA_BASE`": R3a gagal seperti seharusnya, R3b `pristine` lulus
padahal DDL oracle tidak dibuat Karat, jadi `pristine` melonggarkan H-C5), dan tahap `difftest:roundtrip` run 4 dan 5
ok dengan bawaan (22 dan 20 dtk). `pristine` hanya kenop darurat atas keputusan ORCH/gerbang, tidak dipakai `ci.sh`.

**Biaya sementara** (`scripts/report/cost.py --focus M5`, harga `scripts/report/prices-20261103.json`, titik potong 14
Des 11.21 UTC; keluaran di scratch `m5-g1b/cost2/`): M5 3 workflow, 53 agen, 6.583 panggilan, jam aktif 10,20,
agen-jam 26,13, **$618** setara API (cache read 62%, output 20%, cache write 18%). Per workflow: perencanaan
`wf_ce175b7a-ff8` 28 agen $236; gelombang 1 `wf_85420bf3-f50` 16 agen, jam aktif 3,76, agen-jam 12,96, **$294**;
`wf_af18f0f5-f41` sampai titik potong 9 agen $88 (berjalan). Sesi orchestrator, kompaksi, dan subagen lepas dihitung
sekali per sesi sejak awal ($187 periode "awal"), tidak dipecah per milestone. S26 menghitung ulang semuanya.

## 7. Pemantauan ambang 3x (plan bagian 8) dan proyeksi

Baris Rust per tahap dari `python3 -I scripts/report/loc.py stages 9f123c9..ea969cd` (gelombang 1 sampai penutupan;
produksi = sebelum `#[cfg(test)]` pertama), ditambah shell/Python dari `git diff --numstat` untuk tahap harness. Rasio =
baris bertambah terhadap batas atas tabel bagian 8.

| Tahap | Produksi nyata | Batas atas plan | Rasio | Uji nyata | Uji plan | Catatan |
| --- | --- | --- | --- | --- | --- | --- |
| S1 | 600 (bersih 587) | 300 | **2,0x** | 219 | 300 | kerangka lintas tahap lebih besar dari perkiraan; di bawah 3x |
| S2 | 1.644 Rust harness + 992 shell (`oracle-sandbox.sh` 672, `harness.sh` 228, `roundtrip.sh` 92) = 2.636 | 2.150 | 1,23x | 438 | 850 | di bawah rasio harness M4 (2,4x) |
| S3 | 1.908 Rust harness + ±273 shell + `ci-stats.py` 443 + helper E2E 261 = ±2.885 | 1.550 | 1,86x | 1.053 Rust + 164 shell | 700 | harness; di bawah 2,4x |
| S4 | shell 0; Python/JSON ±1,2 ribu; SQL 237 cek baru (736 dengan salinan v1-v4) | 200 / 1,2 ribu / 350 | 1,0x | - | - | |
| S5 | 1.814 (bersih 1.546) | 1.350 | 1,34x | 1.508 | 500 | uji 3,0x (bukan pemicu: ambang untuk FR/produksi) |
| S6 | 3.325 + harness difftest 638 | 1.900 | 1,75x (2,08x dengan harness) | 463 + 81 | 650 | emulasi `decimal`/bigint dan encoder Python sendiri; di atas 2x bila harness dihitung: **dibahas ORCH** |
| S7 | 1.997 (bersih 1.589) | 2.150 | 0,93x | 821 | 1.200 | |
| S8 | 1.336 | 1.050 | 1,27x | 1.306 | 1.100 | |
| **Gelombang 1** | ±14,4 ribu (Rust 13,3 ribu + shell/Python ±1,1 ribu tanpa alat laporan ORCH) | 10.650 | **1,35x** | | | sama dengan faktor kalibrasi M4 (1,37x) |

Tidak ada FR > 3x. Di atas 2x: S1 (2,0x) dan S6 bila harness difftest-nya dihitung (2,08x). Proyeksi milestone dengan
rasio gelombang 1 (1,35x terhadap batas atas): kode M5 ±43 ribu x 1,35 = ±58 ribu baris, / 5,8 ribu per H = ±10,0 H,
ditambah ±0,5-0,8 H jendela/CI = **±10,5-10,8 H**, di atas 9 H: **ORCH membawa U3 (jadwal ulang S23) ke user di G2**
(K-M5-1, plan bagian 8). Jam aktif gelombang 1 3,76 dengan agen-jam 12,96 (`handoff-keputusan.md`, wf_85420bf3-f50).

## 8. Isu terbuka

1. **ADR 0008 diputuskan (K-M5-15), tidak terbuka lagi**: opsi B2 diterapkan G1 (`05eb310`), DEV-54; `login_lockout`
   20/20 dan `login_fail_cold_cache` 3 PASS + 1 DEV terhadap oracle hidup (bagian 3). Kandidat GHSA upstream (traceback
   ke klien tanpa login, atribusi audit salah sesudah `clear_cache`) disiapkan ORCH di luar repo. Penulis skenario
   `reset` berikutnya: request pertama yang gagal sebelum `LoginManager` (login gagal, OPTIONS) terkena DEV-54; pakai
   pemanasan `GET /api/method/ping` atau skenario khusus.
2. **Butir G1-fix** (workflow berikut; tidak dikerjakan G1):
   - K-M5-6: R0A-2 fail-safe (filter LIKE dan `order_by` atas field ber-mask tidak boleh memulihkan nilai), DEV-45
     diperluas; semantik meniru perlakuan upstream terhadap field permlevel yang tidak boleh dibaca bila jalur itu ada,
     selain itu `PermissionError`.
   - K-M5-8: `Atom::Tuple` di `crates/karat-http/src/registry.rs` (param `user_data: tuple | None`, handoff-s06
     Registri). Paritas timeout `get_open_count` `{"count": []}` sudah selesai di `424677b` (S7 penutupan); errno
     bertipe di `FrappeError` opsional.
   - K-M5-17: uji pemilik tabel probe (`crates/karat-http/tests/{db_pipeline,after_commit}.rs`,
     `crates/karat-db/tests/{lock_db,detached_db}.rs`) membuang `karat_probe`, `karat_lock_probe`,
     `karat_detached_probe` di akhir, bukan pengecualian di `plan_reset`. Sampai itu `restore:cadangan karat_citest`
     tetap muncul di `history.tsv` (tahap ok lewat impor penuh; O1 tidak berlaku untuk `karat_citest`).
   - K-M5-19: port `frappe/geo/country_info.py:get_country_timezone_info` (form KT Types, spec `@M5`
     `desk-password.spec.ts` di Karat; D-4 S-HTTP-02).
3. **Lisensi data zxcvbn (K-M5-18, dibawa ORCH ke user di G2)**: data tetap dipakai; usulan ORCH: folder
   `crates/karat-zxcvbn/data/` dinyatakan berlisensi terpisah dengan atribusi, kode tetap MIT. G1 memeriksa atribusi:
   `LICENSE.txt` repo Dropbox hanya memuat MIT kode (kalimat lama G1 pertama "berkas lisensi Dropbox menyebut lisensi
   data" tidak benar); `THIRD_PARTY_NOTICES.md` kini menyebut sumber per daftar sesuai README Dropbox "Acknowledgments"
   (Wiktionary TV/film 2006 dengan URL, korpus Mark Burnett, sensus AS, frekuensi Wikipedia), lisensi CC BY-SA teks
   Wiktionary/Wikipedia menurut catatan kaki halaman sumber, dan perubahan oleh Karat (Python -> JSON). Berkas
   keterangan di folder data menunggu keputusan user (tidak dibuat G1).
4. **`restore:cadangan karat_citest`**: lihat butir 2 (K-M5-17).
5. **Runner: masker `<CLIENT_IP>` di run subset** (S3/S10): skenario Guest/token yang berjalan sebelum skenario ber-login
   (mis. `--only-exact write/bulk/delete_items_bool_name`, atau `login_lockout`) membandingkan `tabUser.last_ip`/
   `tabActivity Log.ip_address` oracle `10.0.2.1` dengan Karat `127.0.0.1` tanpa masker, karena IP sisi hanya dipelajari
   dari login skenario (`runner.rs:learn_client_ip`). Run penuh tidak terdampak. Usulan: pelajari IP kedua sisi di awal
   run (login setup), atau dari `tabUser.last_ip` sesudah langkah login dalam skenario reset.
6. **Runner: urutan path tanpa `--milestone`**: skenario reset `write/www/login_footer_topbar` (M5) mengubah Website
   Settings oracle (Karat 501), lalu skenario shared `www/*` sesudahnya membaca footer berbeda (5 gagal palsu di
   `--only www/` tanpa `--milestone`). `ci.sh` oracle vs Karat memakai `--milestone M4` (bergerbang dulu) dan self-check
   konsisten di kedua fase, jadi CI tidak terdampak; run manual perlu `--milestone` atau `--only-exact`.
7. **Spec @M5 `desk-password.spec.ts` di Karat** (S6, mode laporan): form KT Types memanggil
   `frappe.geo.country_info.get_country_timezone_info` (D-4 S-HTTP-02 di Karat), sehingga spec gagal di Karat; port
   method itu butir G1-fix (K-M5-19, butir 2). Sisi oracle lulus (B14 review pembuka).
8. **`e2e/tests/data/oracle-methods.json`** tidak dibangkitkan ulang di v5: butuh run berpemulihan dengan tes i dan
   `E2E_SUBMITTABLE="KT Submittable"` (pola G4 `3995bc7`); kandidat jendela G2.
9. Dari penutupan gelombang 1: pemilik skenario tulis R0A-3 dan konfirmasi severity major R0A-4 (S1); `read/perm/
   website_shared` langkah 2 menunggu S17; peringatan manifest `unused dependency` `rpassword` (karat-cli) dan
   `fancy-regex` (karat-desk).
10. Image `karat-oracle:v16.63.1-v4` sengaja disimpan sampai review G1 tidak butuh jalan kembali (handoff-s04 langkah 23);
    hapus dengan `docker rmi karat-oracle:v16.63.1-v4` sesudah review G1.

## 9. Untuk gelombang 2

- Fixture v5 aktif: `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` untuk DB dan berkas site
  v5 (snapshot `44ce63ff…`). DB pristine tahap dibangun ulang otomatis dari snapshot baru dan dicek terhadap
  `fixtures/pristine-v5.sums`. `user_sysmgr`, `user_follow`, `user_nonotif` boleh dipakai di oracle hidup (baca dan login);
  `user_lockout` hanya `reset`/jendela.
- OE: prosedur handoff-s02 "Prosedur OE terbukti" tetap; OE kini mengimpor snapshot v5 (image tag sama, label fixture
  baru).
- Uji DB yang membandingkan dengan rekaman oracle (`perm.oracle.json`, `perm_write.oracle.json`, `dbutil.oracle.json`,
  `boot-nav*.json`) sudah v5; perubahan fixture berikutnya wajib membangkitkan ulang perekamnya di jendela.
- Uji Rust di `ci.sh` tidak lagi membawa token jendela; uji yang butuh wewenang jendela tidak boleh ada.
- Spec `@M5` TARGET=karat yang memicu D-4 kini hanya dilaporkan `H9 (laporan @M5, M5-D3)`; gerbang M5 (S26b) membuat
  semuanya tegas kembali.
- Penulis skenario: run manual oracle vs Karat pakai `--milestone M4` (urutan bergerbang dulu) atau `--only-exact`
  (isu 6), dan perhatikan masker IP di run subset (isu 5).
- Pemilik tambahan dari ORCH (K-M5-8): R0B-1 `get_events` S19, R0B-2 `get_notification_info` S14, R0B-3 S24, savedocs ke
  `run_onload_dispatch` S17; S14 meniru `docinfo_update` (K-M5-7); aturan A9 (K-M5-9).

## 10. Lingkungan dan pembersihan

- Jendela `G1-fixture-v5` dibuka 10.27 (pid penahan 3197610, token di scratch G1); `.dirty` ditulis saat buka. Dua run
  `ci.sh full` yang dihentikan G1 (`20261214T035312Z`, `20261214T040911Z`) tidak membuka jendela sendiri, jadi jendela
  tidak terlepas; sesudah setiap penghentian tidak ada proses Karat/Playwright/port CI tersisa (diperiksa `ss`, `pgrep`).
- Image: `karat-oracle:v16.63.1` kini label `4787cfecbdb580c0` (`sha256:0af22573ca67…`); `karat-oracle:v16.63.1-v4`
  disimpan (bagian 8 butir 10); `oracle/build.sh` menjalankan `docker builder prune -af` di akhir.
- Container sandbox sementara (`docker run --rm --network none`, image oracle) hanya untuk membaca lisensi `*.dist-info`;
  tidak ada container `karat-m5-*` yang dibuat G1.
- Redis oracle hanya disentuh `restore_oracle` (FLUSHALL redis-cache di jendela) dan `INFO commandstats` redis-queue
  (baca). Perekam uji DB berjalan di backend oracle lewat stdin Python (nol tulis, rollback), di dalam jendela.
- Sampler `Threads_connected` MariaDB 3320 per 10 dtk selama `ci.sh full` run 3-4 (scratch `m5-g1/threads.log`) dan
  run 5 (scratch `m5-g1b/threads.log`); ringkasan di bagian 6. Gelombang 1 sendiri berjalan tanpa agen gerbang, jadi
  tidak ada sampler gelombang 1.
- **Agen G1 pengganti (18.04-19.05)**: jendela kedua `G1-fixture-v5-2` 18.14-19.01 (pid penahan 146937, token di
  scratch `m5-g1b/window.env`, dihapus sesudah `oracle_window_end`); pembuka dan penutup jendela memulihkan dan
  memverifikasi oracle (19a, 19f). Karat G1 di 19510 hanya lewat `scripts/difftest.sh` (dimatikan skrip). Tidak ada
  OE, tidak ada container baru, tidak ada slot `res-lock` yang dipegang; Redis oracle hanya `restore_oracle` (FLUSHALL
  redis-cache di jendela) dan `INFO commandstats`/`DBSIZE` (baca).
- **Pembersihan akhir (19.05)**: tidak ada proses `karat`/`karat-difftest`/Playwright atau port 193xx-199xx dan
  8021-8025 tersisa; DB `karat_m5g1` dan user `karat_m5g1`@`'%'` di-DROP (`@'10.0.2.1'` tidak ada), tidak ada DB/user
  `karat_m5s*`/`karat_m5r*`; `var/sites-karat_m5g1` dihapus; `flush_karat_redis karat_m5g1` (4 kunci), tidak ada kunci
  `karat_m5*` di Redis Karat; `DEL socketio_auth_secret` (1). Tidak ada container `karat-m5-*`. `df -h /` 11 GB bebas
  (90% terpakai), `/home` 79 GB bebas; `target/` 16 GB. `Max_used_connections` MariaDB oracle 54 (kumulatif sejak
  server mulai). DB dan berkas yang tersisa milik CI bersama: `karat_citest`, `karat_dev`, `karat_difftest`,
  `karat_pristine`, `var/sites-citest`, `var/sites-difftest`.
- **Tindakan manual** (izin sesi ditolak): `docker rm romantic_pasteur` (container `Created` sisa S2, image oracle,
  tidak pernah start; sudah tercatat di handoff-s02); sisa lama di `handoff-keputusan.md` bagian 7 tetap. Scratch G1
  (`m5-g1/`, `m5-g1b/`) hanya log, pesan commit, skrip kecil, keluaran `cost.py`, dan `snapshot-v4.sql.gz` (salinan
  snapshot v4 untuk jalan kembali sampai review G1); tanpa rahasia dan tanpa salinan biner.
- **Image `karat-oracle:v16.63.1-v4`** tetap disimpan sampai review G1 (bagian 8 butir 10).
