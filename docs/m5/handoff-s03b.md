# Serah terima M5 tahap S3b (gelombang 2): CI O4, konkurensi sisi A/B oracle vs Karat

S3b mengerjakan O4 ([plan.md](plan.md) bagian 3.2 S3b, M5-D4, K-GATE2-12, [ci.md](ci.md) 6.1 butir 9 dan 7.5):
request, login, reset, snapshot dbdiff, langkah realtime, dan logout teardown sisi oracle dan sisi Karat dijalankan
serentak di run oracle vs Karat; self-check tetap berurutan karena satu oracle melayani kedua sisinya.
`DIFFTEST_SERIAL_SIDES=1` (`--serial-sides`) adalah jalan kembali. Ditambah pengukuran tahap `rust` vs `e2e-oracle` dan
pemindahan uji DB berat ke tahap latar O8 (bersyarat, M5-D4), serta permintaan lintas tahap K-M5-23 (G1B-5:
`ROUNDTRIP_SCHEMA_BASE` di `scripts/ci.sh`). Port 19327, DB `karat_m5s27`, OE 19727/19827/19927.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; pengukuran `rust` vs `e2e-oracle` dari `history.tsv` G1 (syarat pemindahan uji DB berat terpenuhi) | selesai | `2bd0f4d` |
| O4 di runner: request dan langkah realtime, login, reset (koneksi admin per sisi), snapshot dbdiff, `dbdiff_end`, logout teardown, sesi property serentak; `Options::serial_sides`, `--serial-sides`/`DIFFTEST_SERIAL_SIDES`; ringkasan `sides_mode`/`concurrent_steps`; uji unit runner (`o4_*`) dan `tests/runner_o4.rs` (`cargo test -p karat-difftest` 273+6+5+... lulus di worktree HEAD `92b41d4` + berkas S3b) | selesai | `6c7dc14` |
| Baris `owners.tsv` S3b `scripts/ci-parallel-test.sh` (ORCH atas izin prompt; berkas tanpa pemilik gel. 2) | selesai | `0160f74` |
| `scripts/ci.sh`: `difftest:sisi` (`sides_history`), G1B-5 (`check_roundtrip_base`, `roundtrip_base_history`), tahap latar `rust-db` O8 (`heavy_test_plan`, `rust_cargo_test`, `stage_rust-db`, `ci_db_test_env`), durasi sendiri tahap latar `latar:<tahap>` (`timed_pair_stage`), self-test pagar E2E `target-kind-selftest.ts` di tahap rust (permintaan ORCH); hunk `DIFFTEST_SERIAL_SIDES` di `scripts/difftest.sh`; `scripts/ci-parallel-test.sh` kasus 9 dan 5f (125 lulus); `docs/difftest.md` bagian "Konkurensi sisi A/B (O4, M5 tahap S3b)" | selesai | `0378f44` |
| Resume 15 Des: uji O4 diulang di HEAD `f943eed` (worktree `target/wt-s3b`): `runner_o4` 5/0, `runner::tests::o4_` 4/0, `scripts/ci-parallel-test.sh` 125/0; rencana run bagian 4 (206 skenario, `--property 1000`, backend antrean Karat `redis` + `karat worker` sesuai peralihan S10 `658f1a7`) | selesai | `3a186c0` |
| **Perbaikan jalan kembali**: `DIFFTEST_SERIAL_SIDES=1` ditolak biner `karat-difftest` (`invalid value '1' for '--serial-sides'`, kode 2, juga di `--fence-check` `scripts/difftest.sh`) karena `serial_sides: bool` memakai parser `bool` bawaan clap (hanya `true`/`false`); kini `FalseyValueParser` seperti `runner::env_flag`. Uji regresi biner `tests/runner_o4.rs::env_serial_sides_diterima_biner` (12 kombinasi env/flag lewat `--fence-check`; gagal sebelum perbaikan, lulus sesudahnya); `cargo test -p karat-difftest` lulus, clippy bersih. Ditemukan saat run `serial` pertama (bagian 4) | selesai | `5cfec00` |
| Pelengkap oracle hidup `read/` `--repeat 3` O4 vs berurutan (bagian 4a): O4 stabil, 0 beda antarputaran, D-4 identik; satu beda antarmode dijelaskan (jejak login oracle hidup); hemat ±10% di `read/` | selesai | `f661992` |
| OE + Karat pribadi `--repeat 3` dengan O4 dan dengan `DIFFTEST_SERIAL_SIDES=1`; penghematan per skenario (bagian 4): resume ketiga 15 Des sesudah host reboot, binary HEAD `9338f76`, 210 skenario, OE `s27`; O4 dua kali (16.46 di load 10-20, 17.40 di load 3-6) dan berurutan sekali (17.15), masing-masing `--repeat 3` + `--property 1000`. 207 skenario identik di 9 putaran; 3 beda antarputaran semuanya kelas antrean job OE belum idle (`oracle_jobs_idle`), muncul juga di mode berurutan; hemat O4 per skenario ±12% (minimum) / ±7% (median) | selesai | `5f0722e` |
| Bagian Ukuran (plan bagian 8) dan permintaan G2 butir 5 (kelas antrean job OE) | selesai | `5f0722e` |
| Cek akhir di worktree bersih HEAD `5f0722e` (kode terakhir di dalamnya S10 `0c38f81`): `make check` hijau (fmt, clippy `-D warnings`, `cargo test --workspace` 1.757 lulus, 0 gagal, 3 diabaikan; 3 menit 40 dtk), `cargo deny check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `runner_o4` 6/6, `runner::tests::o4_` 4/4, `scripts/ci-parallel-test.sh` 125/0, `node e2e/scripts/target-kind-selftest.ts` 43/0 (working tree utama; worktree tanpa `e2e/node_modules` gagal impor `@playwright/test`, bukan galat uji); pembersihan (Lingkungan) | selesai | `98fe063` |

## Pengukuran tahap `rust` vs `e2e-oracle` (G1, `target/ci/history.tsv`)

Tahap latar (`e2e-oracle`) di `history.tsv` mencatat durasi pasangan (`report_stage` dengan waktu mulai pasangan),
bukan durasinya sendiri, jadi durasi `e2e-oracle` diambil dari log tahapnya (Playwright) seperti handoff-wave1 bagian 6.

| Run | HEAD | `rust` | `e2e-oracle` (log Playwright) | Pasangan |
| --- | --- | --- | --- | --- |
| `20261214T040911Z` (G1 run 2) | `9173af7` | 174 dtk | ±113 dtk | 174 dtk |
| `20261214T041653Z` (G1 run 3) | `45fb3c6` | 168 dtk | ±113 dtk | 168 dtk |
| `20261214T042332Z` (G1 run 4) | `3d91405` | 167 dtk | ±113 dtk | 167 dtk |
| `20261214T112128Z` (G1 run 5, lulus) | `226dcdf` | 206 dtk (205 di log; kompilasi uji 36 dtk) | ±122 dtk (2,0 menit) | 206 dtk |

`rust` lebih lama dari `e2e-oracle` di semua run G1 (selisih 54-84 dtk), jadi syarat M5-D4 "bila `rust` >
`e2e-oracle`" terpenuhi: uji DB berat (`backup_restore`, `scheduler_two_procs`, `schema_db`) dijalankan di tahap latar
O8 yang berpasangan dengan `difftest`, tanpa melewatkan uji mana pun. Ketiganya belum ada di HEAD (pemilik S12
`crates/karat-db/tests/schema_db.rs` gel. 2, S20 `crates/karat-cli/tests/scheduler_two_procs.rs` gel. 3, S22
`crates/karat-cli/tests/backup_restore.rs` gel. 4); mekanismenya dipasang S3b dan berlaku begitu berkasnya masuk.
Run `rust` saja sesudah G1 (tanpa pasangan): `20261214T125057Z` 172 dtk, `20261214T132706Z` 169 dtk.

`schema_db` (S12) sudah ada di working tree sejak 14 Des malam tetapi belum di HEAD `19171ec`; `heavy_test_plan` hanya
memindah target yang ada di `cargo metadata`, jadi begitu `crates/karat-db/tests/schema_db.rs` di-commit, run `full`
menjalankannya di `rust-db`.

## 1. Antarmuka nyata

Tidak ada signature terkunci `interfaces.md` yang berubah (O4 tidak punya kontrak di interfaces.md). Tambahan publik
di `crates/karat-difftest`:

- `runner::Options::serial_sides: bool` (bawaan dari env `DIFFTEST_SERIAL_SIDES` lewat `runner::env_flag`, aturan
  `FalseyValueParser` clap: kosong/`0`/`false`/`no`/`off`/`n`/`f` = salah, selain itu benar; `main.rs`
  `--serial-sides` dengan env yang sama menimpa, parser env `clap::builder::FalseyValueParser` sejak perbaikan 15 Des).
- `pub enum runner::SidesMode { Concurrent, Serial, SelfCheck }` + `key() -> &'static str` (`serentak`, `berurutan`,
  `self-check`); `Runner::sides_mode()`, `Runner::concurrent_sides() -> bool` (bukan self-check, bukan
  `serial_sides`, bukan saat membandingkan rekaman self-check).
- `runner::HarnessStats::concurrent_steps: u64` (langkah yang request kedua sisinya dikirim serentak).
- Ringkasan `DIFFTEST_SUMMARY_OUT`: kunci baru `sides_mode` dan `concurrent_steps` (`main.rs:summary_tsv`, lewat
  `RunTimes`); baris log `sisi A/B: ...` di awal run dan `sisi A/B (O4): <mode>, <n> langkah serentak` di akhir.
- Privat (`runner.rs`): `Runner::{reset_pair, reset_pair_concurrent, ensure_pristine, side_label, dbdiff_end_pair}`,
  `dbdiff_begin(&self, ..)` (dulu `&mut self`), `admin: [Option<MySqlConnection>; 2]`, fungsi bebas `open_conn`,
  `open_admin`, `reset_exec` (badan reset satu sisi, dipakai jalur berurutan dan O4), `finish_plain`, `login_sides`,
  `teardown_sides`.
- `scripts/ci.sh`: `check_roundtrip_base`, `roundtrip_base_history`, `sides_history`, `ci_db_test_env TAHAP`,
  `heavy_test_plan`, `rust_cargo_test`, `stage_rust-db`, `timed_pair_stage`; variabel `CI_HEAVY_DB_TESTS`,
  `CI_HEAVY_DEFER`; tahap `rust-db` di `full` dan `pair_of difftest`; baris history baru `difftest:sisi`,
  `difftest:roundtrip-base`, `rust:uji-berat`, `rust-db:uji`, `rust-db:uji-db` (bila dilewati), `latar:<tahap>`.
- `scripts/difftest.sh`: dokumentasi `DIFFTEST_SERIAL_SIDES` dan baris log `difftest: DIFFTEST_SERIAL_SIDES=...` saat
  jalan kembali dipakai (pemilik berkas S10; hunk S3b).

Semantik O4 yang perlu diketahui tahap lain:

- Urutan per sisi tetap; urutan antarsisi di dalam satu tahap bebas. Server tiruan uji yang berbagi keadaan antarsisi
  (mis. counter bersama `runner::tests::counter_server`) hanya pasti berselang-seling di jalur berurutan; uji yang
  bergantung padanya memasang `serial_sides = true`.
- Galat bangun request di salah satu sisi: O4 tidak mengirim request mana pun di langkah itu (jalur lama sudah mengirim
  sisi A bila galatnya di sisi B). Galat kirim satu sisi: sisi lain tetap dikirim (O4) dan kedua galat dilaporkan.
- Reset O4: pemeriksaan tanpa efek (konfigurasi, pagar oracle hidup) kedua sisi dulu, lalu satu tunggu antrean (oracle
  dan Karat, `reset_jobs_settle`), lalu `reset_exec` serentak. Jalur lama menunggu di reset sisi A lalu mereset A dan B
  berurutan; isi yang ditunggu sama.
- `dbdiff_end_pair` O4: satu tunggu antrean bila ada sisi yang punya snapshot (jalur lama: hanya bila sisi A punya
  snapshot), lalu `Snapshot::finish` serentak; galat tunggu menjadi galat sisi A seperti jalur lama.

## 2. Cara uji

- `cargo test -p karat-difftest --test runner_o4` dan `cargo test -p karat-difftest --lib runner::tests::o4_`
  (tanpa DB, oracle, atau Karat).
- `cargo test -p karat-difftest` (seluruh crate; uji DB `dbdiff_db.rs`/`ddl_snapshot_dan_skema_terhadap_db_nyata`
  butuh `KARAT_TEST_SITES`, selain itu dilewati).
- `scripts/ci-parallel-test.sh` (kasus 9: rust-db bertiga dengan difftest dan e2e-karat, `latar:` juga saat gagal,
  CI_SERIAL; G1B-5; `sides_history`; `heavy_test_plan`/`rust_cargo_test`/`stage_rust-db` dengan `cargo` tiruan, termasuk
  rencana yang ditolak; kasus 5f urutan `full` baru).
- Build selama WIP tahap lain merah di working tree utama: worktree `target/wt-s3b` (HEAD) dengan
  `CARGO_TARGET_DIR=target/wt-s3b-target`; berkas S3b disalin dari working tree utama ke worktree, tidak sebaliknya.
- Run OE + Karat pribadi: bagian 4.

## 3. Skenario

S3b tidak menambah skenario (harness; plan bagian 3.2 S3b). Tidak ada skenario `reset`/`ddl` milik S3b untuk jendela G2.
Permintaan jendela G2 (plan bagian 3.3 G2 "O4 (S3b) diukur dan diuji flake di jendela"): bagian 5.

## 4. Gerbang flake tahap: OE + Karat pribadi `--repeat 3`

Syarat selesai plan bagian 3.2 S3b: oracle vs Karat terhadap OE + Karat pribadi `--repeat 3` stabil, dengan O4 aktif
dan dengan `DIFFTEST_SERIAL_SIDES=1`. Rencana (dijalankan 15 Des 16.46-18.00 WIB dengan HEAD `9338f76`; rencana awal
`f943eed` lalu `54f65f5`, lihat Lingkungan):

- Binary `karat` dan `karat-difftest` dari worktree bersih `target/wt-s3b-head` (HEAD `9338f76`,
  `CARGO_TARGET_DIR=target/wt-s3b-target`), disalin ke scratch; skenario dan `docs/deviations.md` dari worktree yang
  sama.
- OE `s27` (`SANDBOX_DB=karat_m5s27_oe`, 19727/19827/19927) lewat prosedur handoff-s02 "Prosedur OE terbukti", `worker`
  (job oracle), penjaga detak tiap 4 menit. Karat pribadi 19327 (`KARAT_DB_MAX_CONNECTIONS=4`, `KARAT_JOBS_BACKEND=redis`
  + `karat worker`, log keduanya satu berkas `O_APPEND` untuk H5 seperti `scripts/difftest.sh`).
- Sebelum setiap mode: `reset-db` kedua DB dari `karat_m5s27_pristine` (cocok `fixtures/pristine-v5.sums`), cache OE dan
  prefix Redis Karat dikosongkan, Karat dinyalakan ulang.
- Pilihan: 210 skenario `--only-exact` dari `auth/`, `desk/*.yaml`, `desk/limited/`, `read/perm/`, `write/{delete,file,
  harness,jobs,lifecycle,naming,validate}/` tanpa 5 skenario ber-langkah `realtime` (OE tidak menyajikan `/socket.io` di
  port HTTP-nya, jadi sisi oracle selalu gagal; bagian 5), ditambah `--property 1000` (sesi property), `--milestone M4`,
  `--karat-log` (atribusi H5 per sisi). Pilihan ini memuat semua jalur O4 kecuali realtime: request, login setup,
  reset `isolation: reset` (termasuk `ddl: true` `write/harness/ddl_*`), snapshot/akhir dbdiff, tunggu antrean kedua
  sisi (OE `LLEN`/`ZCARD`, Karat `<db>|karat:jobs:*`), logout teardown, sesi property.
- Stabil = setiap skenario memberi status dan langkah gagal yang sama di ketiga putaran dan di kedua mode.
- Penjaga aset OE: `assets.json` di container OE diperiksa sebelum run dan tiap 30 detik; run yang menemukannya basi
  tidak sah (Lingkungan, insiden 13.25 WIB).

### Hasil OE (15 Des 16.46-18.00 WIB, binary `9338f76`, OE `s27` + Karat pribadi 19327)

Skrip run di scratch (`oe-run.sh <mode>`, `analyze.py`; tidak di-commit, isinya bagian 4 di atas). Tiga run berurutan
terhadap OE yang sama, masing-masing diawali `reset-db` kedua DB, cache OE dan prefix Redis Karat kosong, serta Karat
serve + worker baru. Penjaga aset OE tidak pernah memicu (tidak ada `TIDAK SAH`), detak OE tidak pernah gagal.

| Run | Mode | Waktu (load host) | Dinding | Badan skenario per putaran | Lulus / gagal bergerbang / gagal di atas gerbang per putaran | Langkah serentak |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | O4 (`serentak`) | 16.46-17.15 (10-20, agen lain membangun) | 1.740 dtk | 836,2 / 342,5 / 462,2 dtk | 199/5/6, 200/5/5, 198/6/6 | 8.349 |
| 2 | `DIFFTEST_SERIAL_SIDES=1` (`berurutan`) | 17.15-17.39 (3-8) | 1.429 dtk | 611,6 / 357,8 / 356,5 dtk | 199/6/5, 200/5/5, 200/5/5 | 0 |
| 3 | O4 (`serentak`) | 17.40-18.00 (3-6) | 1.207 dtk | 332,1 / 431,8 / 400,9 dtk | 200/5/5, 199/5/6, 200/5/5 | 8.349 |

Sama di ketiga run: property `--property 1000` lulus 1.000/1.000 dengan 13 kasus tidak sah identik (417 x 8, 500 x 5) di
setiap putaran; H5 `Log D-4 Karat` 8 baris di 5 skenario (`read/perm/website_shared`, `write/harness/ddl_{index,modify,
reset}`, `write/naming/review_dnr_sanitize_column_upper`); H11 501 Karat 8, 5xx khusus Karat 0, 5xx tiruan oracle 150.

**Stabilitas.** 207 dari 210 skenario memberi status dan langkah gagal yang sama di kesembilan putaran (6 O4, 3
berurutan). Sepuluh di antaranya gagal identik di semua putaran, tidak terkait O4:

- `desk/boot_fixture_v4_misc`, `desk/boot_user_limited`, `desk/boot_user_perm` (M4): `boot.socketio_port` oracle
  19927, Karat 9000. `oracle-sandbox.sh serve` menulis `socketio_port` = `SANDBOX_SOCKETIO_PORT` ke
  `common_site_config.json` OE, sedangkan oracle hidup dan config Karat pribadi 9000: beda lingkungan OE.
- `write/validate/review_email_recursion` dan `review_email_recursion_paths` (M3): oracle `RecursionError` (500) pada
  n = 483-489, Karat `CharacterLengthExceededError` (417). Dugaan: pembungkus WSGI OE
  (`frappe.app.application_with_statics`, middleware statis) menambah frame Python, jadi batas rekursi tercapai pada n
  lebih kecil daripada oracle hidup tempat skenario dikalibrasi: beda lingkungan OE.
- Di atas gerbang (M5, belum diimplementasikan tahap pemiliknya): `write/harness/ddl_index`, `ddl_modify`, `ddl_reset`
  (simpan Custom Field D-4), `write/naming/review_dnr_sanitize_column_upper`, `read/perm/website_shared`.

Tiga skenario berbeda antarputaran, semuanya kelas yang sama: antrean job OE belum idle dalam batas tunggu `settle`
5.000 ms (`oracle_jobs_idle: antrean job oracle belum idle saat batas waktu habis`), karena job
`frappe.model.delete_doc.delete_dynamic_links` di satu `bench worker` OE kadang butuh 5-65 dtk (biasanya ±0,4 dtk;
`oe-worker.log` di direktori kerja OE, ikut terhapus `down --drop` saat pembersihan):

| Skenario | Gagal di | Catatan |
| --- | --- | --- |
| `write/delete/review_ignore_linked` (M3) | run 1 putaran 3, langkah 23-24 | job KT Submittable 65,2 dtk |
| `write/delete/submit_cancel_amend_delete` (M3) | run 2 (berurutan) putaran 1, langkah 23 | tiga job 5,0 / 1,8 / 10,4 dtk |
| `write/harness/settle_job_karat` (M5, S10) | run 1 putaran 1 dan 3, run 3 putaran 2, langkah 13 | rantai `delete_bulk` + 11 `delete_dynamic_links`; S10 mencatat rantai ini 5,4-12 dtk di self-check OE (berurutan) dan merancang ulang skenarionya di `bc60cdc` (sesudah binary dan skenario run ini, `9338f76`) |

Kelas ini muncul juga di mode berurutan, jadi bukan akibat O4. Di bawah O4 sisi oracle tidak lagi menunggu jawaban Karat
di antara langkah, sehingga job oracle yang lambat lebih sering masih berjalan saat `db_check` berikutnya (anggaran
tunggu sama di kedua mode); penghematan O4 tidak bisa menyembunyikan waktu job oracle. Selain itu kedua mode menunjukkan
jeda OE 5-30 dtk pada skenario yang biasanya < 2 dtk (`auth/login_get_rollback` 32 dtk dan `auth/login_users` 24,7 dtk
di run 2; `write/lifecycle/single` 31,7 dtk dan `read/perm/mask` 21,6 dtk di run 3), tanpa mengubah status. Keduanya
sifat OE (satu worker RQ, gunicorn 2 x 4 tanpa nginx, host bersama), diteruskan ke G2 (bagian 5 butir 5). Tidak ada
skenario yang hasilnya berbeda hanya karena O4 di luar kelas antrean job itu.

**Penghematan per skenario.** Perbandingan adil: run 3 (O4, load rendah) vs run 2 (berurutan), masing-masing tiga
putaran. Total putaran didominasi pencilan OE di atas, jadi dipakai minimum dan median per skenario dari tiga putaran:

| Ukuran | O4 (run 3) | Berurutan (run 2) | Hemat |
| --- | --- | --- | --- |
| Jumlah minimum per skenario | 307,6 dtk | 349,4 dtk | 41,8 dtk (12,0%) |
| Jumlah median per skenario | 335,2 dtk | 361,2 dtk | 26,0 dtk (7,2%) |
| Run 1 (O4, load tinggi): minimum / median | 321,2 / 421,2 dtk | 349,4 / 361,2 dtk | 8,1% / -16,6% |

| Direktori (minimum per skenario) | Skenario | O4 (run 3) | Berurutan | Hemat |
| --- | --- | --- | --- | --- |
| `auth` | 19 | 10,7 dtk | 13,9 dtk | 23,0% |
| `desk` (tingkat atas) | 38 | 22,1 dtk | 28,3 dtk | 21,9% |
| `desk/limited` | 4 | 2,6 dtk | 3,5 dtk | 25,7% |
| `read/perm` | 40 | 15,7 dtk | 20,1 dtk | 21,9% |
| `write/delete` | 13 | 79,3 dtk | 80,2 dtk | 1,1% |
| `write/file` | 18 | 39,3 dtk | 44,7 dtk | 12,1% |
| `write/harness` | 10 | 21,3 dtk | 24,2 dtk | 12,0% |
| `write/jobs` | 3 | 4,5 dtk | 5,2 dtk | 13,5% |
| `write/lifecycle` | 16 | 24,9 dtk | 30,4 dtk | 18,1% |
| `write/naming` | 26 | 41,1 dtk | 48,6 dtk | 15,4% |
| `write/validate` | 23 | 46,1 dtk | 50,3 dtk | 8,3% |

- Hemat terbesar di skenario banyak langkah pendek (`auth`, `desk`, `read/perm`: ±22%), tempat waktu jawab Karat debug
  tersembunyi di balik waktu jawab oracle. Hemat terkecil di `write/delete` (±1%): didominasi tunggu job oracle
  (`delete_dynamic_links`) yang tetap berurutan di sisi oracle.
- Rincian W7: reset 162 kali O4 88,5 dtk (run 3) / 139,1 dtk (run 1) vs berurutan 72,5 dtk; tunggu antrean job 568
  tunggu 278,3 dtk (run 3) vs 569 tunggu 258,0 dtk. Waktu reset O4 mencakup satu tunggu antrean kedua sisi
  (`reset_pair_concurrent`) yang di bawah O4 lebih sering menemukan job oracle skenario sebelumnya masih berjalan (sisi
  oracle tiba lebih cepat di reset); per reset tidak dirinci log, jadi angka ini dicatat tanpa disimpulkan. Property
  1.000 kasus: 40,3 dtk (run 3) vs 97,7 dtk.
- Dinding run (termasuk property dan reset): 1.207 dtk (run 3) vs 1.429 dtk, hemat 15,5%. Angka tahap ini informatif
  (host bersama, satu sampel per mode); angka otoritatif diukur G2 dengan `ci.sh full` (bagian 5 butir 2).

### 4a. Pelengkap: oracle hidup `read/` vs Karat pribadi `--repeat 3` (15 Des)

Selama slot OE penuh, jalur O4 yang boleh terhadap oracle hidup di luar jendela (M5-D21: hanya `read/`, tanpa
pemulihan, kunci bersama, penjaga counter/seed runner) diuji dengan binary yang sama: `karat-difftest --milestone M4
--karat-log <log serve+worker> --repeat 3 --only read/` (274 skenario per putaran; tanpa `--property`, karena data
oracle hidup bisa bergeser oleh agen lain). Karat pribadi 19327 dipulihkan `reset-db` dan dinyalakan baru per mode.
Ini membuktikan request, login setup, logout teardown, dan atribusi H5 di bawah O4 terhadap oracle sungguhan (nginx,
gunicorn 2x4), tetapi tidak reset, dbdiff, tunggu antrean, atau sesi property (bagian OE).

| Mode | Waktu dinding | Putaran (badan skenario) | Hasil per putaran | Penjaga counter |
| --- | --- | --- | --- | --- |
| O4 (`serentak`, 8.916 langkah serentak), 09.12-09.25 WIB | 776 dtk | 273,9 / 340,1 / 156,1 dtk | 270 lulus, 2 gagal bergerbang, 2 gagal di atas gerbang | 86 entri tetap |
| `DIFFTEST_SERIAL_SIDES=1` (`berurutan`, 0 langkah serentak), 09.29-09.38 WIB | 584 dtk | 228,1 / 178,5 / 174,3 dtk | sama, kecuali putaran 1: +1 gagal (`read/perm/limited_select_only`) | 86 entri tetap |

- **Stabilitas O4**: 0 skenario berbeda antarputaran; empat kegagalan sama di ketiga putaran dan sama dengan mode
  berurutan: `read/bench/points` dan `read/bench/points_limited` (`isolation: reset`, `TIDAK-DIJALANKAN` di luar
  jendela), `read/filter_shape/between_non_ascii` (M5, S23) dan `read/perm/website_shared` langkah 2 (M5, S17). Baris
  D-4 H5 (5 per putaran) identik antarputaran dan antarmode.
- **Satu beda antarmode, bukan O4**: `read/perm/limited_select_only` langkah 4 (`reportview.get` User `order_by:
  last_login desc`) gagal di putaran 1 mode berurutan saja: `user_nonotif` sudah punya `last_login` di oracle hidup
  (login run O4 sebelumnya, jejak K-M5-11 yang tidak dipulihkan) sedangkan DB Karat baru dipulihkan dari pristine
  (`last_login` kosong sampai skenario yang login sebagai `user_nonotif` berjalan). Putaran 2-3 lulus. Hanya terjadi di
  run berurutan terhadap oracle hidup tanpa pemulihan; CI memulihkan oracle.
- **Waktu (informatif, host bersama)**: run O4 jatuh di jendela beban tinggi (load ±17 saat agen lain membangun;
  putaran 2 340 dtk), jadi median per skenario tidak bersih (O4 181,6 vs berurutan 177,0 dtk). Minimum per skenario
  dari tiga putaran (menyaring derau positif): O4 150,5 vs berurutan 166,8 dtk, **hemat ±9,8%**; putaran 3 O4
  (beban turun) 156,1 vs putaran 3 berurutan 174,3 dtk (±10,4%). Penghematan kecil di `read/` wajar: O4 hanya
  menyembunyikan waktu jawab sisi Karat (debug, puluhan ms) di balik sisi oracle (ratusan ms per langkah); jalur yang
  berat di kedua sisi (reset, snapshot dbdiff, login) ada di run OE.

## 5. Permintaan jendela G2 (plan bagian 3.3 G2: "O4 (S3b) diukur dan diuji flake di jendela")

Butir yang tidak bisa dibuktikan tahap di luar jendela, diserahkan ke agen gerbang G2 (bukan syarat selesai S3b):

1. **Langkah realtime di bawah O4.** Lima skenario ber-langkah `realtime` di pilihan bagian 4 tidak bisa dijalankan
   terhadap OE (gunicorn OE di `197NN` tidak menyajikan `/socket.io`; socket.io OE di `199NN` tanpa nginx penggabung,
   dan runner memakai URL sisi yang sama untuk socket.io, `sio.rs:HANDSHAKE_PATH`): `desk/limited/realtime_doc`,
   `desk/limited/realtime_list`, `desk/limited/submit_cancel`, `write/file/upload_admin`,
   `write/harness/realtime_poll`. Di jendela G2 (oracle hidup dipulihkan): `scripts/difftest.sh --milestone M4
   --repeat 3 --only-exact <lima skenario>` sekali bawaan (O4) dan sekali dengan `DIFFTEST_SERIAL_SIDES=1`; stabil =
   status dan langkah gagal sama di ketiga putaran dan kedua mode (latensi realtime di bawah perebutan CPU K-G2-10).
2. **Angka otoritatif O4.** `KARAT_MILESTONE=M4 scripts/ci.sh full` (O4 bawaan) mencatat `difftest:sisi serentak <n>
   langkah serentak` di `target/ci/history.tsv`; `scripts/report/ci-stats.py` membandingkan durasi tahap `difftest`
   dan per direktori dengan run G1 (berurutan, sebelum O4) untuk proyeksi M5-D4 dengan O4. Bila perlu pembanding
   langsung di HEAD yang sama: satu `DIFFTEST_SERIAL_SIDES=1 scripts/difftest.sh --milestone M4` di jendela (baris
   history ditandai `(DIFFTEST_SERIAL_SIDES=1)`).
3. **Gerbang flake O4 penuh.** Suite oracle vs Karat `--repeat 3` dengan O4 (gerbang flake M5-D3 G2), termasuk
   `read/` dengan pemulihan oracle (bagian 4a hanya tanpa pemulihan) dan sesi property `--property 1000`.
4. Bila O4 menunjukkan beda antarputaran yang hilang dengan `DIFFTEST_SERIAL_SIDES=1`: jalan kembali dipakai di
   `ci.sh` (env) sampai pemilik `runner.rs` gel. 3 memperbaikinya; catat di history.
5. **Kelas antrean job oracle di OE** (bagian 4, Hasil OE). Di OE, `delete_dynamic_links` di satu `bench worker`
   kadang 5-65 dtk sehingga `db_check` ber-`settle` 5.000 ms gagal `oracle_jobs_idle` di kedua mode (3 skenario di 9
   putaran), dan request OE kadang tertahan 5-30 dtk. Di jendela G2 (oracle hidup: worker container `queue`, nginx):
   periksa apakah kelas ini muncul juga; bila ya, pemilik harness tunggu job (S10, `jobs_karat.rs`/runner gel. 3)
   menilainya, tanpa memperbesar `settle` diam-diam (M3-D12 `MAX_SETTLE_MS`). Skenario yang hanya gagal di OE karena
   lingkungan (`desk/boot_*` `socketio_port`, `review_email_recursion*` kedalaman rekursi) dicatat untuk pemilik
   `oracle-sandbox.sh` (S2, gel. 1) bila OE ingin dipakai untuk suite penuh.

## Registri

Tidak ada baris `docs/stubs.md` atau `docs/deviations.md` yang berubah (harness; perilaku Karat tidak berubah).

## Notice

Tidak ada pustaka pihak ketiga baru.

## Upstream map

Tidak ada port perilaku Frappe (harness). Rujukan perilaku yang membatasi O4: `frappe/auth.py:LoginManager.post_login`
-> `frappe/sessions.py:Session.start` (login paralel Administrator ke oracle yang sama di self-check bisa 500, jadi
self-check tetap berurutan; ci.md 6.1 butir 9) dan `realtime/index.js` (socket.io oracle per proses; latensi langkah
realtime di bawah perebutan CPU dinilai gerbang flake, K-G2-10).

## Ukuran dibanding plan bagian 8

`python3 -I scripts/report/loc.py stages 02b67c7..HEAD` (15 Des): S3b harness produksi Rust +482/-114, harness uji di
`src` +232/-0 (berkas `tests/` tidak dihitung alat itu). Ditambah: `crates/karat-difftest/tests/runner_o4.rs` +540
(uji), `scripts/ci.sh` +180/-11 dan `scripts/difftest.sh` +9 (produksi shell), `scripts/ci-parallel-test.sh` +151/-6
(uji shell). Total produksi ±671 baris bertambah (bersih ±546) terhadap plan 350-550 (1,2 x batas atas); uji ±923
terhadap 250-400 (2,3 x batas atas, di bawah rasio harness M4 2,4 x; plan bagian 8 "Pemantauan"). Skenario baru 0
(sesuai plan). Penyebab uji besar: uji biner `runner_o4.rs` (server tiruan dua sisi, urutan per sisi, galat satu sisi,
beda yang disuntik, 12 kombinasi env/flag `DIFFTEST_SERIAL_SIDES`) dan kasus 9 `ci-parallel-test.sh` (tahap latar
`rust-db`, G1B-5, `sides_history`) dengan `cargo` tiruan.

## Lingkungan

- 14 Des malam (agen S3b sebelumnya): tiga percobaan `oracle-sandbox.sh serve` (±21.00-21.41 WIB) gagal kode 3, kedua
  slot `oe` dipegang OE S9 dan S14; run terputus batas pemakaian sebelum OE didapat.
- 15 Des (resume): `ensure_pristine_db karat_m5s27_pristine` cocok `pristine-v5.sums`; `FORCE=1 karat-env.sh` untuk
  `karat_m5s27`. Percobaan `serve` 1 (08.25-08.40 WIB) kode 3: slot dipegang OE S15 dan S14 (sejak 08.23/08.24);
  percobaan 2 (08.40-08.55) dan 3 (08.56-09.11) kode 3: slot dipegang OE S14 dan S9 (S9 mengambil slot S15 pukul
  08.51); percobaan 4 (09.40-09.55) kode 3: slot dipegang OE S9 dan G1-fix, dan pada akhir tunggu `MemAvailable`
  3.013 MiB di bawah ambang 3.072 MiB. Ambang tidak dilonggarkan; dicatat untuk ORCH (plan bagian 9 "Sumber daya
  host"). Selama menunggu: pelengkap oracle hidup `read/` (bagian 4a, kunci bersama, penjaga counter 86 entri tetap di
  kedua run). Disk root 8,6 GB, `/home` 39 GB bebas; worktree dan target `target/wt-s3b{,-target}` dipakai ulang
  (tanpa target dir baru), worktree dimajukan ke HEAD `f943eed` sebelum build.
- 15 Des (resume pertama, lanjutan): percobaan 5 (09.55 WIB) mendapat slot; OE `s27` siap 10.03 WIB, tetapi run
  terputus batas pemakaian sebelum `oe-run.sh` jalan. Penahan slotnya menjadi yatim dan dilepas ORCH; container OE
  keluar sendiri oleh penjaga detak.
- 15 Des (resume kedua, 13.17 WIB): tidak ada proses atau container S3b yang tersisa; `oracle-sandbox.sh down`
  membersihkan berkas keadaan `target/oe/s27` (token slot lama sudah lepas). `ensure_pristine_db karat_m5s27_pristine`
  cocok `pristine-v5.sums` (dengan `KARAT_DIFFTEST_BIN` salinan scratch, karena `ensure_pristine_db` tanpa itu
  memanggil `cargo build` di working tree utama yang memuat WIP tahap lain). Percobaan 6 `serve` 13.18 WIB kode 0
  (slot `oe` 1, `MemAvailable` ±6,3 GiB, load ±2), `worker` hidup.
- 15 Des 13.20-13.47 WIB, **run O4 pertama tidak sah, dibuang** (log disimpan di scratch `run-o4-rusak1.log`): mulai
  putaran 2 (13.32) `/desk` OE 500 (`frappe/utils/jinja_globals.py:bundled_asset`, `AttributeError: 'NoneType' object
  has no attribute 'get'`), login Administrator OE 500 sesudah 158 dtk, dan skenario berikutnya 36-100 dtk (tunggu
  kunci baris `tabUser` 50 dtk: `innodb_lock_wait_timeout`). Penyebab di luar O4: pukul 13.25 WIB agen lain menjalankan
  `scripts/karat-env.sh` dengan `FORCE=1` (`var/sites-karat_m5g1b`/`-g1f` 13.26), yang mengganti `var/assets` lewat
  `rm -rf var/assets && mv var/assets.tmp var/assets` (`karat-env.sh` baris 74-83, juga saat tag sama). Bind mount
  `var/assets:sites/assets:ro` container OE (`oracle-sandbox.sh` baris 252/342) tetap menunjuk direktori lama yang
  sudah terhapus, jadi `sites/assets/assets.json` hilang di dalam OE; begitu reset skenario membuang cache OE,
  `get_assets_json` (`frappe.read_file` -> `None`) membuat setiap halaman web 500. Thread gunicorn yang galatnya lolos
  ke gunicorn (`Error handling request`) meninggalkan transaksi terbuka (update `last_active` `tabUser` dari
  `Session.update`) sehingga request user yang sama menunggu kunci. Semua OE yang hidup saat itu (agen mana pun)
  terkena. Permintaan ke ORCH (berkas tanpa pemilik gel. 2): `karat-env.sh` tidak mengganti `var/assets` bila tag
  sama meski `FORCE=1`, atau `oracle-sandbox.sh` mengikat salinan aset per OE. Selama itu `oe-run2.sh` S3b memeriksa
  `assets.json` di container OE sebelum run dan tiap 30 dtk (run ditandai TIDAK SAH bila basi).
- 15 Des 13.48 WIB: binary dibangun ulang dari HEAD `54f65f5` (worktree baru `target/wt-s3b-head`, target dir sama
  `target/wt-s3b-target`, 5 menit 7 dtk), karena binary `f943eed` belum memuat perbaikan izin direktori berkas OE S9
  (`57e6024`, `fsrestore.rs` `RESET_SCRIPT` `chmod a+rwx`) sehingga 17 skenario `write/file/` gagal `PermissionError`
  di sisi OE. Pilihan skenario dibangkitkan ulang dengan aturan yang sama dari HEAD: 210 skenario (+`desk/todo_form`,
  `read/perm/mask_filter`, `write/file/settings_reset`, `write/harness/settle_job_karat`; 5 ber-`realtime` tetap
  dikecualikan). OE `down` lalu `serve` ulang (percobaan 7, kode 0, bind aset baru), `worker` hidup.
- 15 Des (resume ketiga, 16.38 WIB): host baru reboot (uptime 11 menit), container oracle hidup sudah dinyalakan pihak
  lain ±16.34 WIB; scratch agen sebelumnya ikut terhapus reboot (skrip `oe-run2.sh` dan log run O4 kedua hilang; run
  itu terputus sebelum selesai, tanpa hasil). Tidak ada proses, container, atau holder res-lock S3b yang tersisa;
  `oracle-sandbox.sh down` untuk keadaan `target/oe/s27` lama (kendali sudah `stop`). Skrip run ditulis ulang di scratch
  (`oe-run.sh <mode>`: `reset-db` kedua DB dari `karat_m5s27_pristine`, cache OE dikosongkan dengan Lua yang sama dengan
  `oracle_jobs::OE_FLUSH_LUA`, `flush_karat_redis karat_m5s27`, Karat serve + worker baru per mode, detak OE tiap 4
  menit, penjaga `assets.json` OE tiap 30 detik; `analyze.py` meringkas status per putaran dan waktu per skenario).
  `var/sites-karat_m5s27` dipulihkan lewat `reset-db`, bukan `karat-env.sh FORCE=1` (yang mengganti `var/assets`
  bersama, insiden 13.25 WIB). Binary dibangun dari HEAD `9338f76` di `target/wt-s3b-head` (4 menit 2 dtk, target dir
  `target/wt-s3b-target` dipakai ulang). `ensure_pristine_db karat_m5s27_pristine` cocok `pristine-v5.sums`. `serve`
  16.42 WIB kode 0 (DB OE dipakai ulang), `worker` hidup.
- 15 Des 16.46-18.00 WIB: tiga run bagian 4 (slot `oe` 1 dipegang 16.42-18.02 WIB). Tidak ada `TIDAK SAH` aset OE dan
  detak OE tidak pernah gagal (penjaga `assets.json` tidak pernah memicu, jadi tidak ada penggantian `var/assets` yang
  mengenai OE selama run). Load host 10-20
  selama run 1 (rustc agen lain), 3-8 selama run 2 dan 3.
- Pembersihan 18.01-18.11 WIB: `oracle-sandbox.sh down --drop` (DB `karat_m5s27_oe` dan user-nya, `target/oe/s27`,
  slot `oe` dilepas); `DROP DATABASE karat_m5s27`, `karat_m5s27_pristine`, `DROP USER karat_m5s27@'%'` (tidak ada
  `@'10.0.2.1'`); `flush_karat_redis karat_m5s27` (4 kunci); `rm -rf var/sites-karat_m5s27`; worktree `target/wt-s3b`
  (hanya salinan berkas S3b yang sama dengan `5cfec00`, dihapus `--force`) dan `target/wt-s3b-head` dihapus, target dir
  `target/wt-s3b-target` dihapus (`/home` 87 GB bebas); salinan binary scratch dihapus. Tidak ada proses Karat, worker,
  container, atau holder res-lock S3b yang tersisa. Dokumen `e2e-`/`research-m5-` di oracle hidup: tidak ada (run hanya
  terhadap OE). Log run (±15 MB) tetap di scratch sesi.
