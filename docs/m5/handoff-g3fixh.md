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
| 2. O5 | selesai. Karat: `crates/karat-http/src/log_barrier.rs` (baru) dan hunk `pipeline::handle`: dengan env `KARAT_LOG_BARRIER=1`, request ber-header `X-Karat-Log-Barrier: <id>` menunggu task terdaftar `karat_http::tasks` lain selesai (≤ `DRAIN_TIMEOUT` 30 dtk) lalu menulis baris JSON `penghalang log` (`log_barrier`, `idle`, `pending`) sebelum siklusnya sendiri didaftarkan; tanpa env header diabaikan. Harness: `KaratLog::barrier` (`--log-barrier`, env `DIFFTEST_LOG_BARRIER`), `Runner::log_barrier` (penanda `GET /api/method/ping` ke sisi Karat, cari baris penanda di ekor log, satu pembacaan antrean job Karat; tunggu idle biasa hanya bila tidak nol; memo O3 dihormati), penanda gagal = `GAGAL D4-LOG [sesudah langkah]: penghalang log … (O5, K-M5-58)` di langkah terakhir (juga DEV) lalu jatuh ke `END_PAUSE`; skenario realtime tetap ditambah `END_PAUSE`. W7: kunci TSV `log_barrier_count`, `log_barrier_seconds`, `log_barrier_failures`. `scripts/difftest.sh`: `karat serve` ber-`KARAT_LOG_BARRIER=1`, `DIFFTEST_LOG_BARRIER` bawaan 1 (`0` = jalan kembali). Worker tidak disentuh (penanda lewat antrean tidak perlu, lihat ADR 0009 "Pengukuran O5"). Uji: `karat-http` `log_barrier::tests` (2), `karat-difftest` `logattr::tests::baris_penanda_o5`, `kontrak_penanda_dengan_karat_http`, `runner::tests::o5_baris_d4_terlambat_milik_skenario_pemicu` (baris D-4 500 ms sesudah respons dari task terdaftar dan 400 ms dari worker: milik skenario pemicu dengan penghalang, jatuh ke skenario berikutnya dengan `END_PAUSE`), `o5_tanpa_penanda_gagal_tegas` (tanpa penanda, `idle=false`, server mati; tegas di gerbang M4 skenario bergerbang, laporan selain itu; langkah DEV ikut gagal), uji ringkasan TSV `main.rs`. Ukuran OE vs Karat `--milestone M5 --only read/` (298 skenario, status identik): badan 192,8 -> 130,1 dtk dan 194,6 -> 129,2 dtk (hemat 62,7 dan 65,4 dtk; `END_PAUSE` 59,6 dtk diganti penghalang 1,2-1,3 dtk); angka di ADR 0009 "Pengukuran O5" dan `docs/m5/ci.md` 7.5b | (commit ini) |
| 3. K-M5-45 (d) | selesai. `crates/karat-difftest/src/runner.rs:DdlSnapshot::finish`: "sebelum" setiap tabel yang isinya saat `begin` terbukti sama dengan pristine (`CHECKSUM TABLE` saat `begin` = checksum pristine, ukuran kesamaan yang sama dengan deteksi tabel berubah dbdiff) dibaca dari DB pristine, bukan dari snapshot; tabel lain (mis. ditulis login persiapan) tetap lewat snapshot. Probe MariaDB 11.8 (DB sementara `karat_m5g34_k45*`, dihapus): sesudah ALTER yang membangun ulang tabel atau indeks (`ALGORITHM=COPY`, `ADD UNIQUE INDEX`, `FORCE`) snapshot menjawab ERROR 1412 (transaksi tetap hidup), tetapi 1 dari 6 putaran ADD/DROP COLUMN `ALGORITHM=COPY` mengembalikan isi **sekarang** tanpa galat (isi "sebelum" salah secara diam); ALTER INSTANT tidak terkena. Karena itu tidak dipakai jalur "coba snapshot lalu pristine bila 1412". Uji DB baru `runner::tests::ddl_snapshot_tabel_kembali_ke_skema_pristine` (`KARAT_TEST_SITES`; 3 putaran COPY, tabNote tidak-pristine lewat snapshot, tabKT Customize tidak-pristine lewat snapshot INSTANT): gagal dengan jalur lama (`1412` di `finish`), lulus 2/2 dengan jalur baru; `ddl_snapshot_dan_skema_terhadap_db_nyata` tetap lulus. `scenarios/write/customize/unique_orphan.yaml`: langkah 12 diberi nama `Custom Field akhir lewat REST` (tetap), ditambah `hapus Custom Field akhir (kolom yatim tetap)`, `trim_table kedua (skema kembali ke pristine)`, dan `get_orphaned_columns sesudah trim kedua`; tabKT Customize di OE kembali sama dengan pristine (`SHOW CREATE TABLE` identik), jadi dbdiff isi tabel itu lewat jalur baru. Varian HEAD tanpa langkah 12 (P3) self-check OE: harness lama `FAIL dbdiff (isi DB)` 1412 kedua fase, harness baru lulus 13/13. Skenario baru: self-check OE 17/17 (harness lama juga lulus, kemungkinan lewat isi snapshot diam di atas), OE vs Karat 17/17. Seluruh 22 skenario `ddl: true` dengan harness baru: self-check OE 22/22 (244 langkah), OE vs Karat 22/22 (238 PASS, 6 DEV) | `a9519bf` |
| 4. G3-fix-b | belum | – |
| 5. E11 | selesai. `scripts/difftest.sh`: fungsi baru `ciopt_cfg_sig ROOT` (sidik `<berkas>=<sha256 isi atau ->` untuk `rust-toolchain.toml`, `rust-toolchain`, `.cargo/config.toml`, `.cargo/config`); `ciopt_build` mencatatnya sebagai `cfg=` di `karat.stamp` (dibaca sebelum build, seperti `rev=`), dan `ciopt_stale_reason` menolak stamp tanpa `cfg=` (dibangun sebelum E11) atau yang sidiknya beda dengan sekarang. Isi, bukan mtime: berkas yang berubah dengan mtime lebih tua, berkas baru, dan berkas terhapus tertangkap; berkas yang hanya di-`touch` tidak memaksa build ulang (Cargo/rustup membaca isi). `scripts/ci-parallel-test.sh` kasus 10c (11 cek baru: sidik menyebut keempat berkas, stamp lama tanpa `cfg=`, `rust-toolchain.toml` berubah ber-mtime tua, terhapus, `.cargo/config.toml`/`.cargo/config`/`rust-toolchain` baru, touch saja diterima); `fx_ciopt` kini menulis `rust-toolchain.toml` dan `cfg=`. `scripts/ci-parallel-test.sh`: 167 lulus, 0 gagal. Kedua skrip disunting baca-ubah-`mv` di bawah `flock target/locks/<nama>.lock` (M5-D22 f) | `771bb52` |

## Antarmuka nyata

(diisi sesudah butir selesai)

## Registri

(diisi sesudah butir selesai)

## Skenario untuk jendela G4

(diisi sesudah butir selesai)

## Isu terbuka

(diisi sesudah butir selesai)

## Lingkungan

(diisi sesudah butir selesai)
