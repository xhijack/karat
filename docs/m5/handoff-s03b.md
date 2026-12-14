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
| `scripts/ci.sh`: `difftest:sisi` (`sides_history`), G1B-5 (`check_roundtrip_base`, `roundtrip_base_history`), tahap latar `rust-db` O8 (`heavy_test_plan`, `rust_cargo_test`, `stage_rust-db`, `ci_db_test_env`), durasi sendiri tahap latar `latar:<tahap>` (`timed_pair_stage`), self-test pagar E2E `target-kind-selftest.ts` di tahap rust (permintaan ORCH); hunk `DIFFTEST_SERIAL_SIDES` di `scripts/difftest.sh`; `scripts/ci-parallel-test.sh` kasus 9 dan 5f (125 lulus); `docs/difftest.md` bagian "Konkurensi sisi A/B (O4, M5 tahap S3b)" | selesai | (commit ini) |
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
