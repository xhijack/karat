# Serah terima gelombang 1 M5 (gerbang G1)

Agen gerbang G1 (workflow `wf_af18f0f5-f41`), 14 Desember 2026, mulai 10.21 WIB. Port 19510 (proses kedua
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
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh` | selesai; sidik kasus 9 `commit-own-test` diperbaiki | `f60e2b2` |
| (2) Jendela `G1-fixture-v5`: fixture v5, rekaman, data uji v5, `ci.sh full` | langkah 1-17 selesai, `ci.sh full` run kedua berjalan (bagian "Progres jendela") | `d6d54ba`, `78f5b41`, `80a13cb` |
| (3) Notice dan baris registri multi-tahap, "Upstream map" | selesai | `9173af7` |
| (4) `interfaces.md` dicocokkan dengan HEAD | selesai (K-M5-10, bagian 9, bagian 11 tambahan) | (commit ini) |
| (5) Pemantauan ambang 3x dan proyeksi | belum | |
| (6) Handoff gelombang 1 lengkap | belum | |
| (7) Pembersihan | belum | |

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
| 18c `ci.sh full` M4 run 2 | 11.09 | | `20261214T040911Z`: `oracle` ok 9 dtk, `rust` ok 174 dtk (1.567 lulus, 0 gagal, 2 diabaikan), `e2e-oracle` ok (17 passed), `audit` ok; `difftest` ‖ `e2e-karat` berjalan |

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
