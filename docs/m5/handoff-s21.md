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
| Handoff lengkap (Antarmuka, Cara uji dengan bukti OE dan jebakan untuk S22, Registri untuk G3, Upstream map, Ukuran, Lingkungan); cek akhir: `cargo clippy --workspace --all-targets -D warnings` dan `cargo deny check` hijau, uji S21 hijau (merah tersisa milik tahap lain, bagian Lingkungan) | selesai | (commit ini) |
| Pembersihan: OE s21 `down --drop` (slot `oe` dilepas), DB `karat_m5s21`, `karat_m5s21_a5b`, `karat_m5s21_a5rt` dan user `@'%'`/`@'10.0.2.1'` dihapus, `var/sites-karat_m5s21*` dihapus, Redis `karat_m5s21*|*` dikosongkan, berkas scratch dihapus, tanpa proses/penahan res-lock. `target/wt-s21-target` (4,4 GB) **tidak** terhapus: `rm -rf` ditolak izin sesi (bagian Lingkungan) | selesai kecuali target dir | (commit ini) |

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

Perintah (opsi global `--site`, `--sites`, `--apps`, `--verbose`, `--force` boleh sebelum atau sesudah nama perintah;
`--verbose`/`--force` lokal bench = opsi global yang sama):

| Perintah | Upstream | Catatan |
| --- | --- | --- |
| `karat backup [--with-files] [--include/--only/-i D,..] [--exclude/-e D,..] [--backup-path P] [--backup-path-db/-files/-private-files/-conf P] [--ignore-backup-conf] [--compress] [--old-backup-metadata] [--for-mariadb]` | `commands/site.py:backup` | per site `context.sites`; tanpa site `SiteNotSpecifiedError` (exit 2); site gagal -> exit 1 di akhir |
| `karat restore SQL [--db-root-username/--mariadb-root-username U] [--db-root-password/--mariadb-root-password P] [--db-name] [--admin-password] [--install-app A]... [--with-public-files T] [--with-private-files T] [--encryption-key K / env FRAPPE_BACKUP_ENCRYPTION_KEY] [--non-interactive]` | `commands/site.py:restore` | site pertama; `--db-name`/`--admin-password` diterima dan tidak berpengaruh seperti upstream |
| `karat partial-restore SQL [--encryption-key K] [--non-interactive]` | `commands/site.py:partial_restore` | tanpa drop DB; cache site dibersihkan |

Library (`crates/karat-cli/src/`):

- `mariadb.rs`: `Tool::{Dump, Client}` (`resolve`, `name`), `which`, `DbParams` (`for_site`, `server`),
  `get_command_args` (bentuk `get_command`), `ClientCommand` (`new`, `argv`, `display`, `command(low_priority)`),
  `DefaultsFile`/`defaults_content` (DEV-51), `run_sql(params, db, sql, tmp_dir)` (SQL lewat stdin client, stdout
  `--batch --skip-column-names`), `shlex_quote`, `shlex_join`, `mask`, `sql_str`, `MariaDbError`.
- `backup/mod.rs`: `BackupArgs`, `backup`/`backup_sites` (kode keluar), `BackupGenerator` (`new`, `run`, `rollback`;
  blocking), `BackupDone` (`summary_lines`), `SiteInfo`, `file_names`, `backup_tables`, `get_tables`,
  `get_table_name` (B-4: `__` tanpa awalan `tab`), `backup_dir` (`get_backup_path`), `delete_temp_backups`,
  `frappe_version` (`var/apps/frappe/frappe/__init__.py`), `fernet_key`, `urlsafe_b64`, `gpg_run` (passphrase lewat
  stdin), `exit_now`, `Stamp`, `BASE_TABLES`, `BACKUP_ENCRYPTION_CONFIG_KEY`.
- `backup/header.rs`: `HeaderSpec`, `dump_header`, `read_dump_header` (256 byte, `MultiGzDecoder`), `is_partial`,
  `backup_version`, `Version` (subset semver), `format_file_size` (`get_file_size(format=True)`).
- `restore.rs`: `RestoreArgs`, `PartialRestoreArgs`, `restore`, `partial_restore`, `is_encrypted` (paket OpenPGP tag 3),
  `drop_line` (dua `sed`), `contains_auth` (`zgrep -m1 __Auth`). Resolusi login root `get_root_connection` ada di
  `restore.rs:root_params` (privat); S22 (`drop-site`) bisa memakai `mariadb::run_sql` dengan
  `DbParams { user, password, ..DbParams::server(conf) }` atau meminta fungsi itu dibuka.
- Dipakai S22: `/backups` dan method page memakai `backup::backup_dir`, pola nama `file_names`;
  `get_backup_encryption_key` = `backup::fernet_key` + `karat_core::config::update_site_config` (lihat
  `BackupGenerator::encryption_key`); `schedule_files_backup` dapat memanggil `BackupGenerator` di `spawn_blocking`.

Perilaku penting:

- Exit: pesan dicetak ke stdout persis bench lalu `exit_now(1)` (tanpa baris `Error:` dari `main.rs`); galat pemakaian
  site tetap `CliError` (exit 2).
- Restore membersihkan cache: semua kunci `<db>|*` kecuali `karat:jobs:*`/`karat:sched:*` (upstream
  `DbManager.restore_database` -> `frappe.cache.delete_keys("")`, termasuk kunci persisten; antrean RQ upstream di luar
  keyspace site), lalu `karat_meta::cache::clear_site_cache` (padanan `frappe.clear_cache()` di `install_app`) dan
  invalidasi `All` ke semua proses Karat. Plan bagian 3.2 hanya menyebut `clear_site_cache`; urutan upstream
  (`delete_keys("")` dulu) yang ditiru, jadi kunci persisten ikut terhapus seperti [C] cli.md 3.5.
- Biner: `mariadb-dump`/`mysqldump`, `mariadb`/`mysql`, `tar`, `gpg` (`docs/deps.md` bagian "Biner eksternal", S1).
  `gzip` dan `file` tidak dibutuhkan (kompresi `flate2`, deteksi enkripsi dari byte paket).

## 2. Cara uji

```text
export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=target/wt-s21-target CARGO_BUILD_JOBS=2
cargo test -p karat-cli --lib -- backup mariadb restore           # 23 unit
cargo test -p karat-cli --test backup_restore -- validasi_restore_golden   # tanpa DB
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s21 KARAT_TEST_DB_ROOT_PASSWORD=<root MariaDB 3320> \
  cargo test -p karat-cli --test backup_restore -- bolak_balik_db   # ±80 detik, DB <db>_a5rt
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s21 cargo test -p karat-http --test maintenance
```

`bolak_balik_db` dilewati dengan pesan bila `KARAT_TEST_SITES` atau password root (`KARAT_TEST_DB_ROOT_PASSWORD`, lalu
`ORACLE_DB_ROOT_PASSWORD`) tidak ada. Permintaan ke pemilik `scripts/ci.sh` (G3/S22): tahap `rust-db` mengekspor
`ORACLE_DB_ROOT_PASSWORD` (sekarang hanya variabel shell `scripts/harness.sh`) supaya uji ini berjalan di CI
(`backup_restore` sudah ada di `CI_HEAVY_DB_TESTS`).

Bukti manual dua arah di OE (18 Des 2026, HEAD `4984408` + perbaikan ringkasan; OE s21 port 19721/19821, DB
`karat_m5s21_oe`, dibongkar `down --drop`):

| Arah | Perintah | Hasil |
| --- | --- | --- |
| Karat -> bench | `karat backup --with-files --backup-path <kerja OE>/sites/kbk` atas `karat_m5s21`; `oracle-sandbox.sh exec bench --verbose --site oracle.localhost restore .../kbk/<ts>-karat_localhost-database.sql.gz --with-public-files ... --with-private-files ... --db-root-username root --db-root-password <root> </dev/null` (tanpa `--force`) | exit 0, keluaran = cli.md 3.3 (tanpa prompt), `CHECKSUM TABLE` 341 tabel sama kecuali `tabSingles`, 6 berkas terurai |
| bench -> Karat | `oracle-sandbox.sh backup --with-files`; `karat --site karat.localhost --verbose restore <ts>-oracle_localhost-database.sql.gz --with-public-files ... --with-private-files ... --db-root-password <root>` ke `karat_m5s21_a5b` | exit 0, keluaran sama, `CHECKSUM TABLE` sama kecuali `tabSingles`; `karat serve` atas DB itu: login Administrator, token `user_limited` (`get_logged_user`), `GET /api/resource/KT Simple/kt-simple-seed-1`, unduh `/private/files/kt4-private.txt` sha256 = `fixtures/files-v4.sha256` |
| bench `-enc` -> Karat | `encrypt_backup` 1 di DB OE, `bench backup --with-files` (kunci dibangkitkan ke config OE); `FRAPPE_BACKUP_ENCRYPTION_KEY=<kunci> karat restore ...-enc...` | `Encrypted backup file detected. Decrypting using provided key.`, sama kecuali `tabSingles`, berkas `-enc` asli dikembalikan |
| Karat `-enc` -> bench | `karat backup --with-files` atas DB ber-`encrypt_backup` 1 (`backup_encryption_key` dibangkitkan, `file`: `GPG symmetrically encrypted data (AES256 cipher)`); `bench restore ... --encryption-key <kunci>` | exit 0, sama kecuali `tabSingles` |

Jebakan harness untuk S22 (`acceptance5.sh`): `oracle-sandbox.sh serve` memulihkan `fixtures/files.tar` dari host,
sehingga `public/`/`private/` site OE dimiliki uid host dan `bench restore --with-*-files` gagal di `tar xvf --strip 2`
(`Cannot utime: Operation not permitted`, exit 2; DB sudah terganti, salinan tar tertinggal), persis catatan cli.md
3.3/5.4. Bukti di atas membuat ulang kedua direktori dari dalam container (`exec bash -c 'cd sites/oracle.localhost &&
for d in public private; do mv $d $d.h && mkdir -p $d && cp -r $d.h/. $d/ && rm -rf $d.h; done'`) sebelum restore.
`oracle-sandbox.sh restore` selalu memakai `--force`; untuk bukti "tanpa prompt" pakai `exec bench ... restore` tanpa
`--force` dengan stdin `/dev/null`. Host ini punya `~/.my.cnf` ber-`password=` (root lokal), alasan DEV-51 memakai
`--defaults-file` + `!include`, bukan `--defaults-extra-file`.

## 3. Skenario

Tidak ada skenario difftest baru (plan bagian 8). Perintah CLI dan mode maintenance tidak bisa diuji di oracle hidup
(config, DDL, user DB baru; cli.md 7.2); diuji di Karat dengan golden [C] cli.md 3.3, 3.7, dan 3.8 dan dibuktikan manual
di OE (bagian 2). Jendela G3: tidak ada skenario/spec S21 yang menulis oracle hidup (0 menit). Acceptance 5 otomatis
milik S22 (gelombang 4).

## Registri

- **S-CLI-01** (baris baru di `docs/stubs.md`, commit `b4b12a4`): restore yang butuh `install_app` (app belum ada di
  `installed_apps` hasil impor: backup tanpa `frappe`, `conf.install_apps`, atau `--install-app`), D-4 di
  `crates/karat-cli/src/restore.rs:post_import` sesudah impor dan sebelum `toggle_scheduler`/commit, "Dihapus di" M6
  (`SPEC.md:389`, `SPEC.md:395`). **Untuk G3** (plan bagian 4.2): tambahkan AREA CLI ke daftar AREA D-5 di kepala
  `docs/stubs.md` (baris 5-6: `...; JOB sejak M5, plan bagian 4.2` -> `...; JOB dan CLI sejak M5, plan bagian 4.2`).
- **S-HTTP-05**: bagian M5 (mode baca-saja) sudah diperbarui di `3c7fb8a`; sisa `set-maintenance-mode` (S22) dan
  FR-CLI-12 (M6).
- `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` di HEAD: tidak ada galat S-CLI/S-HTTP-05; yang
  tersisa adalah baris multi-tahap tahap lain (S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-24) yang
  menunggu penerapan gerbang.
- B-4 review G2 4.4 (`karat_db::table_name` dengan awalan `__`): jalur backup memakai `backup::get_table_name` sendiri
  (`frappe.utils.get_table_name`), jadi `__Auth`/`__global_search`/`__UserSettings` di `conf.backup.includes` benar.

## Notice

Tidak ada kode atau data pihak ketiga baru. `rpassword` (S1, sudah di `docs/deps.md`) kini dipakai untuk prompt kunci
enkripsi dan password root; peringatan `unused dependency rpassword` hilang. Biner eksternal sudah di `docs/deps.md`.

## Upstream map

| Upstream (v16.63.1) | Karat |
| --- | --- |
| `frappe/commands/site.py:backup` | `karat_cli::backup::backup_sites` |
| `frappe/utils/backups.py:new_backup`, `scheduled_backup`, `delete_temp_backups`, `is_file_old`, `get_backup_path` | `backup::backup_one`, `delete_temp_backups`, `backup_dir` |
| `frappe/utils/backups.py:BackupGenerator` (`setup_backup_directory`, `setup_backup_tables`, `set_backup_tables_from_config`, `set_backup_file_name`, `get_dump_header`, `take_dump`, `copy_site_config`, `backup_files`, `backup_encryption`, `get_summary`, `print_summary`, `delete_if_step_fails`), `_get_tables` | `backup::BackupGenerator`, `backup_tables`, `file_names`, `header::dump_header`, `BackupDone::summary_lines`, `get_tables` |
| `frappe/utils/backups.py:get_or_generate_backup_encryption_key`, `decrypt_backup` | `BackupGenerator::encryption_key` + `fernet_key`; `restore::Decrypted` |
| `frappe/utils/__init__.py:get_file_size`, `execute_in_shell`, `get_bench_relative_path` | `header::format_file_size`; `backup::{run_capture, pipe_to, low_priority}`; `restore::bench_relative` |
| `frappe/database/__init__.py:get_command` | `mariadb::get_command_args`, `ClientCommand` |
| `frappe/commands/site.py:restore`, `_restore`, `restore_backup`, `partial_restore`, `_is_encrypted`, `_get_encryption_key` | `restore::{restore_inner, resolve_path, validate, partial_inner, is_encrypted, get_encryption_key}` |
| `frappe/installer.py:_new_site`, `install_db`, `_is_scheduler_enabled`, `clear_site_locks`, `make_site_dirs`, `remove_missing_apps`, `install_app` (cabang "already installed"), `extract_files` | `restore::{new_site, scheduler_enabled_before, post_import, extract_files}` |
| `frappe/installer.py:is_downgrade`, `get_backup_version`, `get_old_backup_version`, `is_partial`, `validate_database_sql`, `get_db_dump_header` | `restore::validate`, `header::{backup_version, Version, is_partial, read_dump_header}`, `restore::contains_auth` |
| `frappe/database/mariadb/setup_db.py:setup_database`, `bootstrap_database`, `import_db_from_sql`, `check_compatible_versions`, `get_root_connection` | `restore::{setup_database, import_sql, check_compatible_versions, root_params}` |
| `frappe/database/db_manager.py:DbManager` (`get_current_host`, `create_user`, `drop_database`, `create_database`, `grant_all_privileges`, `flush_privileges`, `restore_database`) | `restore::setup_database`, `import_sql` + `drop_line` + `purge_site_cache` |
| `frappe/database/mariadb/database.py:create_auth_table`, `create_global_search_table`, `create_user_settings_table` | `restore::AUX_TABLES_SQL` |
| `frappe/utils/scheduler.py:toggle_scheduler`, `is_scheduler_disabled` | `scheduler_cmd::toggle_scheduler` (S20), `restore::new_site` |
| `frappe/app.py:init_request` 203-207, `setup_read_only_mode`; `frappe/database/database.py:begin(read_only)` | `karat_http::pipeline::{setup_maintenance, setup_read_only_mode}`, `karat_core::Tx::set_read_only` (`3c7fb8a`, `4482af0`) |

## Ukuran

| Bagian | Produksi (baris, termasuk dokumen) | Uji (baris) |
| --- | --- | --- |
| `mariadb.rs` | 432 | 125 |
| `backup/mod.rs` + `backup/header.rs` | 956 + 278 | 177 + 101 |
| `restore.rs` | 1.028 | 78 |
| `tests/backup_restore.rs` | - | 594 |
| mode baca-saja (`tx.rs`, `pipeline.rs`, jalur turunan, `tests/maintenance.rs`; `4482af0`, `3c7fb8a`) | ±300 | ±800 |
| **Total** | **±3.000** | **±1.880** |

Perkiraan plan bagian 8: 1.600-2.100 produksi, 1.000-1.200 uji (di bawah 3x; sebagian besar selisih adalah komentar
dokumen yang menyebut fungsi upstream dan peniruan pesan/opsi bench).

## Lingkungan

- DB `karat_m5s21` (site uji `var/sites-karat_m5s21`), DB restore manual `karat_m5s21_a5b` (`var/sites-karat_m5s21_a5b`,
  user `@'10.0.2.1'` dari `setup_database`), DB uji `karat_m5s21_a5rt` (dibuat dan dihapus uji), OE `karat_m5s21_oe`
  (port 19721/19821, slot `oe` dipegang dan dilepas oleh `serve`/`down --drop`). Port 19321 hanya untuk `karat serve`
  sesaat atas `karat_m5s21_a5b`. Target `target/wt-s21-target` (tanpa worktree; kerja di tree utama dengan
  `CARGO_TARGET_DIR` sendiri).
- `make check` di HEAD masih merah karena berkas tahap lain: `cargo fmt --check` (`crates/karat-difftest/src/main.rs`
  `myisam_line`, G2-fix-c), `oracle_methods` (`karat_jobs::manifest` di `lib.rs:registry`, S20), `stub_registry` (baris
  multi-tahap gerbang). `cargo clippy --workspace --all-targets -D warnings` hijau, `cargo deny check` hijau, uji
  `karat-cli` lain (`--lib`, `backup_restore`, `deps_registry`, `dev_smoke`) dan `karat-http --test maintenance` hijau.
- Pembersihan akhir: lihat Progres butir terakhir. Izin ditolak: `rm -rf target/wt-s21-target` (4,4 GB di /home) ditolak
  pemeriksa izin sesi agen 18 Des 2026; tidak dicari jalan pintas. ORCH/gerbang menghapusnya (tidak ada worktree S21;
  hanya direktori target).
