# Serah terima M5 tahap S24 (gelombang 4): integrasi acceptance M5, sapuan A7, aturan 7b, `check-m5-docs.sh`, audit method

S24 adalah tahap terakhir gelombang 4 ([plan.md](plan.md) bagian 3.2 S24, M5-D19 a, M5-D23 a dan b, K-M5-8, K-M5-37,
K-M5-52, K-M5-60): spec `@M5` di dua target (OE dan Karat dua proses), sapuan A7 `e2e/tests/desk-sweep-m5.spec.ts`,
aturan 7b registri stub, pemeriksaan jangkar dan kelas semua baris, audit method Desk admin M5
(`crates/karat-cli/tests/oracle_methods.rs`), `scripts/check-m5-docs.sh` (mode kerangka, `--final`, `--self-test`) di
tahap `rust`, perluasan `todo_registry.rs`, aturan umum K-M5-52 di ADR 0003, dan penanda status empat pengecualian
yang dihapus S23. Port 19324 (proses kedua 19424), DB `karat_m5s24`, OE `SANDBOX_STAGE=s24` 19724/19824/19924 (DB OE
`karat_m5s24_oe`). Path pemilik: baris `S24` di `docs/m5/owners.tsv`. Run oracle berpemulihan semua spec `@M5` dan
rekaman audit method adalah langkah jendela G4 (bagian "Jendela G4").

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff; uji merah warisan: `oracle_methods` `REGISTER` memuat `admin` (patch handoff-s22 butir 12), penanda "baris dihapus" S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 di kedua tabel ADR 0003 (permintaan handoff-s23); aturan umum K-M5-52 di ADR 0003 | selesai | `b4a7f4d` |
| 1. Aturan 7b `stub_registry.rs` (M5-D19 a): `MILESTONE_BUTIR` per baris rentang sah, `butir_rujukan` (milestone terkecil butir yang dicakup rujukan), `langgar_7b` tegas sejak gerbang >= M5; uji `milestone_butir_sesuai_spec` (penanda SPEC per baris) dan `aturan_7b_registri_uji` (16 kasus x 6 gerbang, "M6 (`SPEC.md:411`)" gagal di M5) | selesai; `KARAT_STUB_GATE=M4` 15/15 lulus (gerbang M4 tidak berubah); `KARAT_STUB_GATE=M5` gagal di 9 baris aturan 6 dan 4 baris aturan 7b, semuanya baris tahap lain (bagian "Registri") | `6db504c` |
| 2. K-M5-37: kalimat bahasa subjek Notification Log penugasan di baris S-MISC-05 `docs/stubs.md` (`assign_to.py:notify_assignment` `_(..., lang=assigned_user.language)`; Karat `karat-doc/src/todo.rs` merangkai teks Inggris, diam, risiko diterima sampai M7); kelas D-4+diam dan jangkar M7 `SPEC.md:80` tetap | selesai | `436fa4c` |
| 3. `scripts/check-m5-docs.sh` (M5-D23 a, M5-D3, K-M5-60): mode kerangka (laporan belum ada; `--final` dan `--mode` lain menolaknya), draf, pra-stempel, final; `--self-test` 61 kasus; aturan 6 dan 7b dihitung dari tabel `MILESTONE_BUTIR`/`SPEC_SAH` yang diurai dari `stub_registry.rs` (hitungan sama dengan uji gerbang: 9 baris bertoken, 4 baris 7b); `--final` mencocokkan tiga stempel bagian 13 dengan `history.tsv` (run full M5 berturut-turut, rev sama = `rev_ci`, `total ok` <= 3.300 dtk, tanpa `rust:uji-db dilewati`, `acceptance:1..5` semua ok, `rust:check-m5-docs` bukan kerangka). Hunk `stage_rust` `scripts/ci.sh` bila `MILESTONE >= M5`: `--self-test`, lalu pemeriksa, baris `rust:check-m5-docs kerangka, ...` (disunting baca-ubah-`mv` di bawah `flock target/locks/ci.sh.lock`, M5-D22 f) | selesai; mode kerangka repo LULUS dengan 11 peringatan (bagian "Isu terbuka") | `4284b0d` |
| 4. `todo_registry.rs` (M5-D23 b): pindai juga `oracle/scripts/`, `oracle/apps/karat_fixtures/`, `e2e/scripts/` (`DIR_DIPINDAI`, setiap direktori wajib tidak kosong); uji baru `cakupan_direktori_m5` (pohon sementara: satu pelanggaran per direktori terlapor, `oracle/compose.yaml` dan `docs/` di luar cakupan). Tidak ada pelanggaran di direktori baru | selesai; 3/3 lulus, clippy bersih | `bc358b7` |
| 5. `e2e/playwright.config.ts`: proyek `desk` memuat `error-log.spec.ts` (`testMatch: /(desk-.*\|error-log)\.spec\.ts/`), jadi ikut `make e2e`, `scripts/e2e-karat.sh` (`--project=desk`), dan CI tanpa mengubah skrip pemanggil; `--list` 30 test di 22 berkas | selesai | `2759dc8` |
| 6. Uji integrasi `@M5` di OE: `desk-password.spec.ts` gagal di OE hanya karena galat konsol "Error connecting to socket.io" (socket.io OE di port terpisah tanpa nginx; pola `error-log.spec.ts`), kelonggaran khusus `E2E_TARGET_KIND=oe` ditambah, oracle hidup dan Karat tetap tanpa kelonggaran. `scripts/ci-acceptance-map.tsv` (hunk S24): acceptance 1 `desk-custom-field.spec.ts` (1b lewat form) dan acceptance 3 `desk-jobs-scheduler.spec.ts` (Execute dan indikator; slot tepat sekali tetap `scheduler_two_procs`); `ci-stats.py --self-test` 0 gagal | selesai | (commit ini) |
