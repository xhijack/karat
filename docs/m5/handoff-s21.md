# Serah terima M5 tahap S21 (gelombang 3): CLI I, backup, restore, partial-restore, enkripsi, mode baca-saja

S21 mengerjakan CLI I M5 ([plan.md](plan.md) bagian 3.2 S21, M5-D15, U6 a, U8 c, FR-CLI-9, FR-CLI-10 bagian
maintenance, K-M5-35): `karat backup` (`crates/karat-cli/src/backup/`), `karat restore` dan `karat partial-restore`
(`crates/karat-cli/src/restore.rs`), pemanggilan biner client MariaDB (`crates/karat-cli/src/mariadb.rs`, DEV-51), mode
baca-saja `Tx` (`crates/karat-core/src/tx.rs`) dan mode maintenance di pipeline (`crates/karat-http/src/pipeline.rs`,
S-HTTP-05 bagian M5), uji `crates/karat-cli/tests/backup_restore.rs` dan `crates/karat-http/tests/maintenance.rs`.
Port 19321 (proses kedua 19421), DB `karat_m5s21` dan `karat_m5s21_a5*`, OE 19721/19821/19921 (DB OE
`karat_m5s21_oe`). Tanpa skenario difftest baru (plan bagian 8: 0); acceptance 5 otomatis milik S22 (gelombang 4).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; mode baca-saja `Tx` (`set_read_only`, `START TRANSACTION READ ONLY` di setiap transaksi berikutnya, juga sesudah commit/rollback tengah request; `database.py:Database.begin`) dan catatan B5 review G2 4.4 (`commit_and_chain` mengembalikan koneksi ke pool, K-M5-35) di dokumen modul `tx.rs` | selesai | 4482af0 |
| Mode maintenance di pipeline (`app.py:init_request` 203-207, `setup_read_only_mode` 224-239): `allow_reads_during_maintenance` bawaan True, `flags.read_only` + `Tx` baca-saja, falsy -> `SessionStopped`; uji `maintenance.rs` (golden cli.md 3.8) | selesai | 3c7fb8a |
| Jalur turunan request dalam mode baca-saja: `Ctx` after-commit/job Inline, lookup identitas Socket.IO (baris owners.tsv 9482bdd) | selesai | 3c7fb8a |
| `mariadb.rs`: resolusi biner, berkas opsi 0600 lewat `--defaults-file` yang meng-`!include` berkas opsi bawaan lalu menaruh password di akhir (DEV-51; `--defaults-extra-file` kalah oleh `password=` di `~/.my.cnf` host ini), argumen `get_command`, tampilan `--verbose` bertopeng, SQL lewat stdin client | selesai | (commit ini) |
| `karat backup` (cli 2.1, C2; lebar kolom ringkasan dari jalur bentuk upstream sejak commit bukti OE): semua opsi bench, `delete_temp_backups`, nama berkas zona System Settings, header member pertama + dump `flate2` member kedua, salinan config, tar (`--compress` gzip `flate2`), enkripsi `gpg` (passphrase lewat stdin) + `backup_encryption_key`, rollback per langkah, ringkasan; unit test nama berkas, tabel, header, versi, `MultiGzDecoder`, ukuran, `delete_temp_backups`; asap di `karat_m5s21` | selesai (bukti OE belum) | (commit ini) |
| `karat restore` dan `karat partial-restore` (cli 2.2, C3/C4): jalur alternatif, deteksi paket OpenPGP + dekripsi `gpg`, `is_partial`, `is_downgrade` + konfirmasi, `validate_database_sql`, kunci `site_restore`/`bench_new_site`, `_is_scheduler_enabled`, `setup_database` lewat client root (host `select user()`), impor `MultiGzDecoder` + filter sandbox/`DEFINER` + stdin client, `delete_keys("")` + invalidasi semua proses, cek `tabDefaultValue`, tabel bantu, `remove_missing_apps`, `install_app` (D-4 S-CLI-01), `toggle_scheduler`, `clear_site_cache`, tar `--strip 2`; asap ke `karat_m5s21_a5b`: keluaran sama dengan [C] cli.md 3.3, `CHECKSUM TABLE` 341 tabel sama kecuali `tabSingles` | selesai | (commit ini) |
| Uji integrasi `backup_restore.rs`: `validasi_restore_golden` (tanpa DB; [C] 3.7, `--force`, `partial-restore`) dan `bolak_balik_db` (backup -> restore `CHECKSUM TABLE` kecuali `tabSingles`, enkripsi `gpg` + `--compress`, partial) lulus di `karat_m5s21` (79 detik) | selesai | (commit ini) |
| Bukti manual dua arah di OE (`CHECKSUM TABLE` 341 tabel sama kecuali `tabSingles`): backup Karat -> `bench restore` OE tanpa `--force`/prompt (stdin `/dev/null`); `bench backup` OE -> `karat restore`; keduanya juga terenkripsi `gpg` (kunci OE lewat `FRAPPE_BACKUP_ENCRYPTION_KEY`, kunci Karat lewat `--encryption-key`); Karat atas DB hasil restore: login, token API (`api_secret` Fernet), `getdoc`, unduh berkas privat sha256 = `fixtures/files-v4.sha256` (bagian 2) | selesai | (commit ini) |
| S-HTTP-05 bagian M5 (baris diperbarui, Lokasi `pipeline.rs:setup_maintenance`) | selesai | 3c7fb8a |
| DEV-51 (`docs/deviations.md`), baris S-CLI-01 (`docs/stubs.md`, komentar `STUB S-CLI-01` di `restore.rs:post_import`); AREA CLI di kepala `docs/stubs.md` lewat bagian Registri untuk G3 | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S21: commit terakhirmu `3c7fb8a` (mode maintenance di pipeline). Tidak ada
perubahan S21 yang belum di-commit. Sisa butir menurut Progres: `mariadb.rs`, `karat backup`, `karat
restore`/`partial-restore`, `backup_restore.rs`, bukti OE dua arah, DEV-51, S-CLI-01. Lingkungan: DB `karat_m5s21`,
target `target/wt-s21-target`.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Tidak ada skenario difftest baru (plan bagian 8). Perintah CLI dan mode maintenance tidak bisa diuji di oracle hidup
(config, DDL, user DB baru; cli.md 7.2); diuji di Karat dengan golden [C] cli.md 3.7 dan 3.8 dan dibuktikan manual di
OE.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi di akhir tahap.

## Lingkungan

Diisi selama tahap.
