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
| OE + Karat pribadi `--repeat 3` dengan O4 dan dengan `DIFFTEST_SERIAL_SIDES=1`; penghematan per skenario | belum | |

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
  `--serial-sides` dengan env yang sama menimpa).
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
Permintaan jendela G2 (plan bagian 3.3 G2 "O4 (S3b) diukur dan diuji flake di jendela"): bagian 6.

## Registri

Tidak ada baris `docs/stubs.md` atau `docs/deviations.md` yang berubah (harness; perilaku Karat tidak berubah).

## Notice

Tidak ada pustaka pihak ketiga baru.

## Upstream map

Tidak ada port perilaku Frappe (harness). Rujukan perilaku yang membatasi O4: `frappe/auth.py:LoginManager.post_login`
-> `frappe/sessions.py:Session.start` (login paralel Administrator ke oracle yang sama di self-check bisa 500, jadi
self-check tetap berurutan; ci.md 6.1 butir 9) dan `realtime/index.js` (socket.io oracle per proses; latensi langkah
realtime di bawah perebutan CPU dinilai gerbang flake, K-G2-10).
