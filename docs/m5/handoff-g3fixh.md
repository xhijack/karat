# Serah terima M5 tahap G3-fix-h (gelombang 4): harness dan CI

G3-fix-h memperbaiki temuan review G3 lajur harness dan CI (M5-D20, K-M5-47, K-M5-51, K-M5-54, K-M5-58;
[review-g3.md](review-g3.md) bagian 2-4), paralel dengan gelombang 4. Port 19534 (proses kedua 19539; OE
19796/19896/19996), DB `karat_m5g34` (DB OE `karat_m5g34_oe`, pristine `karat_m5g34_pristine`). Path pemilik: baris
`G3-fix-h` di `docs/m5/owners.tsv` (ORCH pasca-G3 `9917a61`).

Butir (urut prioritas, prompt tahap):

1. G3A-2 (K-M5-51): langkah `write/customize/validation_errors` dipecah sehingga setiap `save_customization` menghapus
   paling banyak satu Custom Field non-standar (`customize_form.py:CustomizeForm.delete_custom_fields` mengiterasi
   `set`, urutan hash per interpreter). Bukti lulus self-check dan OE vs Karat terhadap >= 3 OE segar.
2. O5 (K-M5-58, ADR 0009 "Usulan O5"): penghalang log pengganti jeda `END_PAUSE` H5; uji negatif atribusi baris D-4
   yang ditulis terlambat dan skenario tanpa penghalang yang gagal tegas; ukur penghematan.
3. K-M5-45 (d): `DdlSnapshot` membaca isi "sebelum" dari pristine untuk tabel yang kembali ke skema pristine (P3
   handoff-s16); `write/customize/unique_orphan` boleh membandingkan langkah yang dulu dilewati.
4. Usulan G3-fix-b (A9, K-M5-9): penjaga `Drop` supaya uji DB `karat_test_*` membuang kunci Redis-nya di jalur gagal.
5. Catatan E11: `ciopt_stale_reason` ikut memeriksa `rust-toolchain.toml` dan `.cargo/config(.toml)`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `93d1c70` |
| 1. G3A-2 (K-M5-51) | selesai. Akar dipastikan di OE: langkah 11 `dua Custom Field bernama sama` menjawab 417 `UniqueFieldnameError`, tetapi Custom Field `custom_e2e_dup` baris pertama tetap ter-commit (`CustomField.on_update` -> `frappe.db.updatedb` = DDL, commit implisit MariaDB sebelum `validate_fields_for_doctype` melempar), sehingga langkah `Custom Field bernama name (restricted)` menghapus `custom_code` dan `custom_e2e_dup` dalam satu `save_customization` (`customize_form.py:CustomizeForm.delete_custom_fields` mengiterasi `set`). Langkah baru 12 `baris ganda dibuang lalu disimpan ulang (custom_code dihapus sendiri)` = payload langkah 11 tanpa baris `E2E Dup 2` (idx sesudahnya digeser); kini setiap `save_customization` skenario menghapus paling banyak satu Custom Field (tabDeleted Document OE: `custom_code`, `custom_e2e_dup`, `custom_e2e_name` di tiga request berbeda). Urutan hapus Karat tidak diubah; tanpa aturan dbdiff baru, tanpa DEV. Bukti terhadap 5 OE (OE awal + 4 kali `down`/`serve` dengan seed gunicorn baru), Karat pribadi `karat_m5g34` biner HEAD `93d1c70`: skenario lama (dari `HEAD`, akar skenario scratch) OE vs Karat lulus di putaran 1, 2, 3, 5 dan **GAGAL di putaran 4** (`FAIL 18. dbdiff (isi DB)`: `tabComment.added[1].subject` oracle `custom_code` vs Karat `custom_e2e_dup`, `tabDeleted Document.added[1].deleted_name` tertukar, sama dengan G3A-2); skenario baru lulus self-check OE 5/5 (20/20 langkah) dan OE vs Karat 5/5 (20/20), termasuk OE putaran 4 | `6a04263` |
| 2. O5 | selesai. Karat: `crates/karat-http/src/log_barrier.rs` (baru) dan hunk `pipeline::handle`: dengan env `KARAT_LOG_BARRIER=1`, request ber-header `X-Karat-Log-Barrier: <id>` menunggu task terdaftar `karat_http::tasks` lain selesai (≤ `DRAIN_TIMEOUT` 30 dtk) lalu menulis baris JSON `penghalang log` (`log_barrier`, `idle`, `pending`) sebelum siklusnya sendiri didaftarkan; tanpa env header diabaikan. Harness: `KaratLog::barrier` (`--log-barrier`, env `DIFFTEST_LOG_BARRIER`), `Runner::log_barrier` (penanda `GET /api/method/ping` ke sisi Karat, cari baris penanda di ekor log, satu pembacaan antrean job Karat; tunggu idle biasa hanya bila tidak nol; memo O3 dihormati), penanda gagal = `GAGAL D4-LOG [sesudah langkah]: penghalang log … (O5, K-M5-58)` di langkah terakhir (juga DEV) lalu jatuh ke `END_PAUSE`; skenario realtime tetap ditambah `END_PAUSE`. W7: kunci TSV `log_barrier_count`, `log_barrier_seconds`, `log_barrier_failures`. `scripts/difftest.sh`: `karat serve` ber-`KARAT_LOG_BARRIER=1`, `DIFFTEST_LOG_BARRIER` bawaan 1 (`0` = jalan kembali). Worker tidak disentuh (penanda lewat antrean tidak perlu, lihat ADR 0009 "Pengukuran O5"). Uji: `karat-http` `log_barrier::tests` (2), `karat-difftest` `logattr::tests::baris_penanda_o5`, `kontrak_penanda_dengan_karat_http`, `runner::tests::o5_baris_d4_terlambat_milik_skenario_pemicu` (baris D-4 500 ms sesudah respons dari task terdaftar dan 400 ms dari worker: milik skenario pemicu dengan penghalang, jatuh ke skenario berikutnya dengan `END_PAUSE`), `o5_tanpa_penanda_gagal_tegas` (tanpa penanda, `idle=false`, server mati; tegas di gerbang M4 skenario bergerbang, laporan selain itu; langkah DEV ikut gagal), uji ringkasan TSV `main.rs`. Ukuran OE vs Karat `--milestone M5 --only read/` (298 skenario, status identik): badan 192,8 -> 130,1 dtk dan 194,6 -> 129,2 dtk (hemat 62,7 dan 65,4 dtk; `END_PAUSE` 59,6 dtk diganti penghalang 1,2-1,3 dtk); angka di ADR 0009 "Pengukuran O5" dan `docs/m5/ci.md` 7.5b | `3ca8ca3` |
| 3. K-M5-45 (d) | selesai. `crates/karat-difftest/src/runner.rs:DdlSnapshot::finish`: "sebelum" setiap tabel yang isinya saat `begin` terbukti sama dengan pristine (`CHECKSUM TABLE` saat `begin` = checksum pristine, ukuran kesamaan yang sama dengan deteksi tabel berubah dbdiff) dibaca dari DB pristine, bukan dari snapshot; tabel lain (mis. ditulis login persiapan) tetap lewat snapshot. Probe MariaDB 11.8 (DB sementara `karat_m5g34_k45*`, dihapus): sesudah ALTER yang membangun ulang tabel atau indeks (`ALGORITHM=COPY`, `ADD UNIQUE INDEX`, `FORCE`) snapshot menjawab ERROR 1412 (transaksi tetap hidup), tetapi 1 dari 6 putaran ADD/DROP COLUMN `ALGORITHM=COPY` mengembalikan isi **sekarang** tanpa galat (isi "sebelum" salah secara diam); ALTER INSTANT tidak terkena. Karena itu tidak dipakai jalur "coba snapshot lalu pristine bila 1412". Uji DB baru `runner::tests::ddl_snapshot_tabel_kembali_ke_skema_pristine` (`KARAT_TEST_SITES`; 3 putaran COPY, tabNote tidak-pristine lewat snapshot, tabKT Customize tidak-pristine lewat snapshot INSTANT): gagal dengan jalur lama (`1412` di `finish`), lulus 2/2 dengan jalur baru; `ddl_snapshot_dan_skema_terhadap_db_nyata` tetap lulus. `scenarios/write/customize/unique_orphan.yaml`: langkah 12 diberi nama `Custom Field akhir lewat REST` (tetap), ditambah `hapus Custom Field akhir (kolom yatim tetap)`, `trim_table kedua (skema kembali ke pristine)`, dan `get_orphaned_columns sesudah trim kedua`; tabKT Customize di OE kembali sama dengan pristine (`SHOW CREATE TABLE` identik), jadi dbdiff isi tabel itu lewat jalur baru. Varian HEAD tanpa langkah 12 (P3) self-check OE: harness lama `FAIL dbdiff (isi DB)` 1412 kedua fase, harness baru lulus 13/13. Skenario baru: self-check OE 17/17 (harness lama juga lulus, kemungkinan lewat isi snapshot diam di atas), OE vs Karat 17/17. Seluruh 22 skenario `ddl: true` dengan harness baru: self-check OE 22/22 (244 langkah), OE vs Karat 22/22 (238 PASS, 6 DEV) | `a9519bf` |
| 4. G3-fix-b | selesai. Penjaga `Drop` `A9Keys` (pola penjaga `Work` di `crates/karat-cli/tests/backup_restore.rs`) per crate, karena modul `tests` tidak bisa dipakai lintas crate: `karat-auth` `tracker::tests`, `karat-http` `rate_limit::tests`, `karat-desk` `misc::scheduler::tests` (dipakai juga `nav/desktop_page.rs`, `nav/onboarding.rs`), `karat-doc` `error_log::tests` (dipakai juga `global_search.rs`, `scheduled_job_type.rs`), `karat-jobs` `queue::tests` (dipakai juga `scheduler.rs` `redis_nyata::Sim`), `karat-db` `tests/cache_redis.rs`, `karat-difftest` `jobs_karat::tests` (lewat `resp::Conn` + `EVAL` sendiri, crate itu tidak memakai `karat_db::cache`). Saat di-drop, juga ketika uji panik sebelum pembersihan biasa, penjaga menghapus `<prefix>\|*` lewat klien Redis baru di thread dan runtime `current_thread` sendiri (klien uji terikat ke runtime uji yang sedang tertahan di drop); gagal hapus hanya dicetak `A9: kunci Redis ... tidak terhapus` (drop tidak boleh panik). Uji yang membangun `Ctx` menaruh penjaga di `ctx.ext` (di-drop bersama `Ctx`); uji lain `let _a9 = A9Keys::new(..)` sesudah prefix dibuat. Uji negatif baru `a9_penjaga_membuang_kunci_saat_uji_panik` di ketujuh tempat (`KARAT_TEST_REDIS`): thread uji menulis satu kunci lalu panik, dengan penjaga jumlah `<prefix>\|*` = 0, tanpa penjaga = 1 (bukti penjagalah yang membuang), lalu dibersihkan. `crates/karat-doc/src/user/update.rs` tidak disentuh: ujinya memakai `SiteCache::memory`, tanpa kunci Redis. Bukti (`KARAT_TEST_REDIS=redis://127.0.0.1:6320`, `KARAT_TEST_SITES` = `var/sites-karat_m5g34` segar): `--lib` `karat-auth` 66, `karat-desk` 276, `karat-difftest` 288, `karat-doc` 342, `karat-http` 120, `karat-jobs` 65, `karat-db --test cache_redis` 9, semua lulus; kunci `karat_test_*` di Redis Karat 0 sebelum dan sesudah | `29a1b77` |
| 5. E11 | selesai. `scripts/difftest.sh`: fungsi baru `ciopt_cfg_sig ROOT` (sidik `<berkas>=<sha256 isi atau ->` untuk `rust-toolchain.toml`, `rust-toolchain`, `.cargo/config.toml`, `.cargo/config`); `ciopt_build` mencatatnya sebagai `cfg=` di `karat.stamp` (dibaca sebelum build, seperti `rev=`), dan `ciopt_stale_reason` menolak stamp tanpa `cfg=` (dibangun sebelum E11) atau yang sidiknya beda dengan sekarang. Isi, bukan mtime: berkas yang berubah dengan mtime lebih tua, berkas baru, dan berkas terhapus tertangkap; berkas yang hanya di-`touch` tidak memaksa build ulang (Cargo/rustup membaca isi). `scripts/ci-parallel-test.sh` kasus 10c (11 cek baru: sidik menyebut keempat berkas, stamp lama tanpa `cfg=`, `rust-toolchain.toml` berubah ber-mtime tua, terhapus, `.cargo/config.toml`/`.cargo/config`/`rust-toolchain` baru, touch saja diterima); `fx_ciopt` kini menulis `rust-toolchain.toml` dan `cfg=`. `scripts/ci-parallel-test.sh`: 167 lulus, 0 gagal. Kedua skrip disunting baca-ubah-`mv` di bawah `flock target/locks/<nama>.lock` (M5-D22 f) | `771bb52` |

## Antarmuka nyata

- `karat_http::log_barrier` (O5): `HEADER` = `x-karat-log-barrier`, `ENV` = `KARAT_LOG_BARRIER`, `MESSAGE` =
  `penghalang log`, `WAIT` = `tasks::DRAIN_TIMEOUT` (30 dtk), `MAX_ID` 128; `enabled()` (env bernilai `1`, dibaca
  sekali), `requested(&HeaderMap) -> Option<String>` (id sah hanya bila aktif: 1-128 karakter `[A-Za-z0-9._:-]`),
  `mark(&str)` (tunggu `tasks::drain`, lalu `tracing::info!(log_barrier, idle, pending, "penghalang log")`).
  Dipanggil di awal `pipeline::handle`; tanpa env tidak ada perubahan perilaku.
- `karat-difftest`: `logattr::{BARRIER_PATH, BARRIER_HEADER, BARRIER_MESSAGE, BARRIER_TIMEOUT}`,
  `logattr::KaratLog::barrier` dan `KaratLog::end_mode()`, `logattr::barrier_mark(line, id) -> Option<BarrierMark>`,
  `logattr::barrier_failure(strict, why)`; `HarnessStats::{log_barrier_count, log_barrier_seconds,
  log_barrier_failures}`. CLI `--log-barrier` / env `DIFFTEST_LOG_BARRIER` (falsey `0`); kunci TSV W7
  `log_barrier_count`, `log_barrier_seconds`, `log_barrier_failures`. `scripts/difftest.sh`: `karat serve` dengan
  `KARAT_LOG_BARRIER=1`, `DIFFTEST_LOG_BARRIER` bawaan `1` (`0` = jalan `END_PAUSE` lama).
- `scripts/difftest.sh` (E11): `ciopt_cfg_sig ROOT`, baris stamp `cfg=`; stamp tanpa `cfg=` basi (dibangun ulang
  sekali sesudah commit ini).
- Penjaga A9 (G3-fix-b, kode uji saja): `A9Keys::new(url, prefix)` per crate (`pub(crate)` di modul `tests`;
  `karat-desk`/`karat-doc` juga `A9Keys::for_site(config, prefix)` dari `redis_cache` config site), dan varian
  `karat-difftest` `jobs_karat::tests::A9Keys{addr, db}`.
- `runner::DdlSnapshot::finish` (K-M5-45 d): tabel ber-isi pristine saat `begin` dibaca dari DB pristine.

## Registri

Tidak ada baris `docs/stubs.md` atau `docs/deviations.md` yang ditambah, diubah, atau dihapus: penanda O5 hanya aktif
dengan env harness `KARAT_LOG_BARRIER=1` (alat uji, bukan respons Frappe; `ping` tetap `frappe/handler.py:ping`),
penjaga A9 kode uji, perubahan lain di harness dan skenario. `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test
stub_registry` lulus (lihat bagian Lingkungan).

## Skenario untuk jendela G4

Skenario `write/` dan `ddl: true` tidak pernah dijalankan ke oracle hidup oleh tahap ini (hanya OE `g3-fix-h`).
Untuk jendela G4 (oracle hidup, jendela eksklusif):

1. Self-check `--repeat 2` oracle hidup: `write/customize/validation_errors` (G3A-2, langkah 12 baru) dan
   `write/customize/unique_orphan` (K-M5-45 d, 3 langkah baru); perkiraan 2 menit.
2. Seluruh 22 skenario `ddl: true` dengan harness baru (`DdlSnapshot` pristine): self-check dan oracle vs Karat;
   di OE 22/22 lulus kedua mode; perkiraan 6-8 menit.
3. Angka O5 otoritatif: run `KARAT_MILESTONE=M5 scripts/ci.sh full` biasa (penghalang aktif bawaan); bandingkan
   `log_barrier_seconds` dan `end_pause` baris W7 dengan run G3 (`END_PAUSE` 131,8 dtk). Proyeksi hemat ±120-128 dtk
   (ADR 0009 "Pengukuran O5"). Bila perlu pembanding di jendela yang sama, satu run dengan `DIFFTEST_LOG_BARRIER=0`.
   `log_barrier_failures` harus 0; penanda gagal tampil sebagai `GAGAL D4-LOG [sesudah langkah]: penghalang log ...`.

## Isu terbuka

- Penjaga A9 terduplikasi per crate (7 salinan, karena modul `tests` tidak bisa dipakai lintas crate). Usulan untuk
  ORCH: crate `dev-dependency` uji bersama (mis. `karat-testsupport`) atau fitur `test-support` di `karat-db`; butuh
  entri `docs/deps.md` dan kepemilikan baru, jadi tidak dikerjakan di sini.
- `scripts/ci.sh` (bukan milik G3-fix-h) belum menyalin kunci `log_barrier_*` dari TSV harness ke baris riwayat W7
  `target/ci/history.tsv`; angka tetap ada di TSV difftest dan keluaran W7. Usulan untuk pemilik `ci.sh`.
- Skenario ber-langkah realtime tetap memakai `END_PAUSE` (handler socket.io `karat-realtime` bukan task terdaftar);
  porsinya ±4 dtk per run penuh.
- Uji DB `karat-doc` `scheduled_job_type::tests::*_db` gagal bila DB uji pernah dilayani `karat worker` (scheduler
  menulis `last_execution`); bukan regresi (lulus 342/342 terhadap DB segar), dicatat supaya agen lain memulihkan DB
  sebelum `cargo test` sesudah menjalankan worker.

## Lingkungan

Pemeriksaan penutup terhadap HEAD kode `29a1b77` (commit sesudahnya hanya handoff), di worktree terpisah
`target/wt-g3-fix-h` (`CARGO_TARGET_DIR` sendiri), DB `karat_m5g34`, OE `g3-fix-h`:

- `scripts/heavy.sh make check`: lulus (fmt, clippy `-D warnings`, `cargo test --workspace` 1.997 lulus, 0 gagal).
- `CI_ALLOW_DIRTY=1 KARAT_CI_DB=karat_m5g34 KARAT_CI_SITES_DIR=var/sites-karat_m5g34 KARAT_CI_SMOKE_PORT=19539
  scripts/heavy.sh scripts/ci.sh rust`: **GAGAL** (339 dtk, `20261219T075841Z`) hanya di
  `karat-cli --test stub_registry` `aturan_7_8_9_registri`: S-DOC-15, S-META-09, S-QUERY-05 ada di tabel ADR 0003
  tetapi barisnya sudah dihapus dari `docs/stubs.md` oleh S23 (`66ba740`, `2d166a1`) tanpa penanda "baris dihapus"
  (menurut pesan `2d166a1` penanda itu milik S24). Bukan path G3-fix-h; gagal sejak `66ba740`, sebelum commit kode
  pertama tahap ini. `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` gagal sama (12 lulus, 1 gagal).
  Sisa `stage_rust` dijalankan setara dengan env uji DB ci.sh: `cargo test --workspace --no-fail-fast` 1.996 lulus,
  1 gagal (uji registri di atas), `--check scenarios`, `gen --check`, `gen-mimetypes.sh --check`,
  `ci-parallel-test.sh` (167 lulus), `ci-e2e-report-test.sh`, `karat-env.sh --self-test`, `check-m4-docs.sh
  --self-test` (50 lulus) dan mode final, semua lulus; `e2e/scripts/target-kind-selftest.ts` 43/43 lulus di pohon
  utama (worktree tanpa `e2e/node_modules`).
- `cargo deny check`: lulus.
- Uji `karat-difftest` (lib 288, bin 7, uji integrasi) lulus.
- Self-check harness OE `--self-check --repeat 2 --milestone M5 --only write/customize/`: 24 run skenario lulus,
  254 PASS, 0 FAIL (264,5 dtk).
- OE vs Karat HEAD (penghalang aktif) `--repeat 2 --milestone M5 --only write/customize/ --only write/jobs/`:
  36 run skenario lulus, 390 PASS, 2 DEV, 0 FAIL; penghalang 36 kali 0,1 dtk, 0 gagal, `END_PAUSE` 0,0 dtk.

Pembersihan selesai: Karat serve/worker dihentikan; OE `g3-fix-h` `oracle-sandbox.sh down --drop` (slot OE
dilepas, DB `karat_m5g34_oe` dan user-nya dihapus); DROP DATABASE `karat_m5g34`, `karat_m5g34_pristine` (DB uji
`karat_m5g34_k45*` sudah dihapus saat probe), DROP USER `karat_m5g34`@'%' dan @'10.0.2.1'; kunci Redis
`karat_m5g34|*` dikosongkan, kunci `karat_test_*` 0; `var/sites-karat_m5g34`, salinan biner
`target/run-g3-fix-h`, worktree `target/wt-g3-fix-h` (symlink dilepas dulu) beserta `target/wt-g3-fix-h-target`
dihapus. Oracle hidup tidak disentuh (tanpa dokumen `e2e-`/`research-m5-`, tanpa sesi). Disk root 11 GB bebas.
