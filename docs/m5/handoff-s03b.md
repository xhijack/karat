# Serah terima M5 tahap S3b (gelombang 2): CI O4, konkurensi sisi A/B oracle vs Karat

S3b mengerjakan O4 ([plan.md](plan.md) bagian 3.2 S3b, M5-D4, K-GATE2-12, [ci.md](ci.md) 6.1 butir 9 dan 7.5):
request, login, reset, snapshot dbdiff, langkah realtime, dan logout teardown sisi oracle dan sisi Karat dijalankan
serentak di run oracle vs Karat; self-check tetap berurutan karena satu oracle melayani kedua sisinya.
`DIFFTEST_SERIAL_SIDES=1` (`--serial-sides`) adalah jalan kembali. Ditambah pengukuran tahap `rust` vs `e2e-oracle` dan
pemindahan uji DB berat ke tahap latar O8 (bersyarat, M5-D4), serta permintaan lintas tahap K-M5-23 (G1B-5:
`ROUNDTRIP_SCHEMA_BASE` di `scripts/ci.sh`). Port 19327, DB `karat_m5s27`, OE 19727/19827/19927.

## Progres

> **Catatan resume ORCH ketiga (15 Des 2026 15.15 WIB, untuk agen S3b berikutnya; hapus sesudah ditindaklanjuti).** Sesi
> orchestrator berakhir sekitar 14.15 WIB sehingga agen S3b berhenti di tengah run O4 kedua di OE `s27` (mulai 13.53
> WIB, binary `54f65f5`). Tidak ada perubahan belum di-commit milik S3b. Tidak ada OE, proses karat, atau holder
> res-lock yang tersisa; slot `oe` bebas. ORCH memangkas `target/debug/incremental` dan direktori `incremental` di
> `target/wt-*-target` (disk `/home` kini sekitar 63 GB bebas; build pertama sedikit lebih lama). Ulangi run OE + Karat
> pribadi `--repeat 3` dengan O4 dan dengan `DIFFTEST_SERIAL_SIDES=1` dari awal (binary HEAD terbaru), catat
> penghematan per skenario, panggil `target-kind-selftest.ts` di `ci.sh` bila belum, cek akhir, laporkan `done`. Run
> lanjutan di jendela G2 cukup dicatat sebagai permintaan.

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; pengukuran `rust` vs `e2e-oracle` dari `history.tsv` G1 (syarat pemindahan uji DB berat terpenuhi) | selesai | `2bd0f4d` |
| O4 di runner: request dan langkah realtime, login, reset (koneksi admin per sisi), snapshot dbdiff, `dbdiff_end`, logout teardown, sesi property serentak; `Options::serial_sides`, `--serial-sides`/`DIFFTEST_SERIAL_SIDES`; ringkasan `sides_mode`/`concurrent_steps`; uji unit runner (`o4_*`) dan `tests/runner_o4.rs` (`cargo test -p karat-difftest` 273+6+5+... lulus di worktree HEAD `92b41d4` + berkas S3b) | selesai | `6c7dc14` |
| Baris `owners.tsv` S3b `scripts/ci-parallel-test.sh` (ORCH atas izin prompt; berkas tanpa pemilik gel. 2) | selesai | `0160f74` |
| `scripts/ci.sh`: `difftest:sisi` (`sides_history`), G1B-5 (`check_roundtrip_base`, `roundtrip_base_history`), tahap latar `rust-db` O8 (`heavy_test_plan`, `rust_cargo_test`, `stage_rust-db`, `ci_db_test_env`), durasi sendiri tahap latar `latar:<tahap>` (`timed_pair_stage`), self-test pagar E2E `target-kind-selftest.ts` di tahap rust (permintaan ORCH); hunk `DIFFTEST_SERIAL_SIDES` di `scripts/difftest.sh`; `scripts/ci-parallel-test.sh` kasus 9 dan 5f (125 lulus); `docs/difftest.md` bagian "Konkurensi sisi A/B (O4, M5 tahap S3b)" | selesai | `0378f44` |
| Resume 15 Des: uji O4 diulang di HEAD `f943eed` (worktree `target/wt-s3b`): `runner_o4` 5/0, `runner::tests::o4_` 4/0, `scripts/ci-parallel-test.sh` 125/0; rencana run bagian 4 (206 skenario, `--property 1000`, backend antrean Karat `redis` + `karat worker` sesuai peralihan S10 `658f1a7`) | selesai | `3a186c0` |
| **Perbaikan jalan kembali**: `DIFFTEST_SERIAL_SIDES=1` ditolak biner `karat-difftest` (`invalid value '1' for '--serial-sides'`, kode 2, juga di `--fence-check` `scripts/difftest.sh`) karena `serial_sides: bool` memakai parser `bool` bawaan clap (hanya `true`/`false`); kini `FalseyValueParser` seperti `runner::env_flag`. Uji regresi biner `tests/runner_o4.rs::env_serial_sides_diterima_biner` (12 kombinasi env/flag lewat `--fence-check`; gagal sebelum perbaikan, lulus sesudahnya); `cargo test -p karat-difftest` lulus, clippy bersih. Ditemukan saat run `serial` pertama (bagian 4) | selesai | (commit ini) |
| Pelengkap oracle hidup `read/` `--repeat 3` O4 vs berurutan (bagian 4a): O4 stabil, 0 beda antarputaran, D-4 identik; satu beda antarmode dijelaskan (jejak login oracle hidup); hemat ±10% di `read/` | selesai | (commit ini) |
| OE + Karat pribadi `--repeat 3` dengan O4 dan dengan `DIFFTEST_SERIAL_SIDES=1`; penghematan per skenario | berjalan: resume ketiga 15 Des sesudah host reboot (±16.27 WIB); binary HEAD `9338f76` (worktree `target/wt-s3b-head`), 210 skenario (aturan bagian 4, 5 ber-`realtime` dikecualikan), OE `s27` serve 16.42 WIB (slot `oe` 1); asap 4 skenario lulus jalannya skrip; run O4 mulai 16.47 WIB | |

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
dan dengan `DIFFTEST_SERIAL_SIDES=1`. Rencana (15 Des, HEAD `54f65f5`; semula `f943eed`, lihat Lingkungan):

- Binary `karat` dan `karat-difftest` dari worktree bersih `target/wt-s3b-head` (HEAD `54f65f5`,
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

Hasil OE (resume ketiga, binary `9338f76`; sementara, mode berurutan berjalan): run O4 16.46-17.15 WIB, dinding 1.740 dtk, 8.349 langkah serentak, property 3 x 1.000 kasus lulus; badan skenario per putaran 836,2 / 342,5 / 462,2 dtk (load host 15-20 di putaran 1). 208 dari 210 skenario memberi status dan langkah gagal yang sama di ketiga putaran; dua berbeda, keduanya karena antrean job OE belum idle dalam batas tunggu (`oracle_jobs_idle`): `write/harness/settle_job_karat` (M5, putaran 1 dan 3 langkah 13) dan `write/delete/review_ignore_linked` (M3, putaran 3 langkah 23-24; job `delete_dynamic_links` KT Submittable 65 dtk di `oe-worker.log`). Penilaian menunggu mode berurutan.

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

## Registri

Tidak ada baris `docs/stubs.md` atau `docs/deviations.md` yang berubah (harness; perilaku Karat tidak berubah).

## Notice

Tidak ada pustaka pihak ketiga baru.

## Upstream map

Tidak ada port perilaku Frappe (harness). Rujukan perilaku yang membatasi O4: `frappe/auth.py:LoginManager.post_login`
-> `frappe/sessions.py:Session.start` (login paralel Administrator ke oracle yang sama di self-check bisa 500, jadi
self-check tetap berurutan; ci.md 6.1 butir 9) dan `realtime/index.js` (socket.io oracle per proses; latensi langkah
realtime di bawah perebutan CPU dinilai gerbang flake, K-G2-10).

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
