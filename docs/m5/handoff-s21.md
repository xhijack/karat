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
| Mode maintenance di pipeline (`app.py:init_request` 203-207, `setup_read_only_mode` 224-239): `allow_reads_during_maintenance` bawaan True, `flags.read_only` + `Tx` baca-saja, falsy -> `SessionStopped`; uji `maintenance.rs` (golden cli.md 3.8) | selesai | (commit ini) |
| Jalur turunan request dalam mode baca-saja: `Ctx` after-commit/job Inline, lookup identitas Socket.IO (baris owners.tsv 9482bdd) | selesai | (commit ini) |
| `mariadb.rs`: resolusi biner, `--defaults-extra-file` 0600 (DEV-51), argumen `get_command`, tampilan `--verbose` bertopeng | belum | |
| `karat backup` (cli 2.1, C2) | belum | |
| `karat restore` dan `karat partial-restore` (cli 2.2, C3/C4) | belum | |
| Uji integrasi `backup_restore.rs` | belum | |
| Bukti manual dua arah di OE (`CHECKSUM TABLE` sama kecuali `tabSingles`) | belum | |
| S-HTTP-05 bagian M5 (baris diperbarui, Lokasi `pipeline.rs:setup_maintenance`) | selesai | (commit ini) |
| DEV-51, S-CLI-01 | belum | |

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
