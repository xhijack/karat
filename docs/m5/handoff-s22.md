# Serah terima M5 tahap S22 (gelombang 4): CLI II, perintah admin, `/backups`, acceptance 5

S22 mengerjakan CLI II M5 ([plan.md](plan.md) bagian 3.2 S22, M5-D4 tahap `backup-rt`, M5-D18, FR-CLI-9, FR-CLI-10,
acceptance 5; [cli.md](cli.md) 2.3, 2.5, 3.4-3.6, 3.9, 7.2-7.4; K-M5-47, K-M5-52, K-M5-53, K7): perintah admin
`karat set-admin-password`, `add-system-manager`, `set-config`, `clear-cache`, `set-maintenance-mode`, `drop-site`,
`version` (`crates/karat-cli/src/admin/`), rute `/backups*` dan metode page backups (`crates/karat-desk/src/backups.rs`,
hunk rute di `crates/karat-http/src/pipeline.rs`), job `delete_downloadable_backups` (status manifest Ported),
`scripts/acceptance5.sh` dan tahap `backup-rt` (`scripts/ci.sh`, `scripts/ci-parallel-test.sh`), uji
`crates/karat-cli/tests/admin.rs` (golden [C] cli.md 3.4-3.6), dan tujuh skenario `read/`, `write/`, `desk/backups`.
Port 19322 (proses kedua 19422), DB `karat_m5s22` dan `karat_m5s22_a5*`, OE `SANDBOX_STAGE=s22` 19722/19822/19922
(DB OE `karat_m5s22_oe`). Path pemilik: baris `S22` di `docs/m5/owners.tsv`.

Mulai sesudah G3-fix-j (K-M5-47): perubahan `restore.rs`/`mariadb.rs`/pagar slot scheduler (G3D-1, G3E-1..3) sudah di
HEAD; bukti acceptance 5 diambil atas HEAD itu. K-M5-52: perintah admin yang menyentuh User dan sesi
(`set-admin-password --logout-all-sessions`, `add-system-manager`) memeriksa D-4 apa pun sebelum commit tengah pertama.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | bf19bff |
| 1. Skenario `read/backups/*`, `write/backups/route_traversal`, `desk/backups/*` (self-check oracle hidup untuk `read/`, OE untuk `desk/`/`write/`; gagal di Karat HEAD) | `read/backups/*` (3 skenario, 25 langkah): self-check oracle hidup lulus; oracle hidup vs Karat HEAD `bf19bff` 23 FAIL (501), sesudah butir 2 25/25 PASS. `desk/backups/*` (14 langkah) dan `write/backups/route_traversal` (reset, 3 langkah + dbdiff): self-check OE s22 lulus. Langkah `..` yang naik melewati akar dipindah dari `write/` ke `read/backups/route_admin_missing`: nginx oracle hidup menjawab 400 sebelum Frappe (OE tanpa nginx: 403 + Error Log), bagian Skenario | selesai (8125ae6, 45ef2d7) |
| 2. `/backups*` (`utils/response.py:download_backup`) dan metode page backups (`desk/page/backups/backups.py`, `utils/backups.py:fetch_latest_backups`, `get_backup_encryption_key`), job `delete_downloadable_backups` Ported | `crates/karat-desk/src/backups.rs`: rute `/backups*` (hunk `pipeline.rs`: dispatch ke handler `WebMatch::Prefix("/backups")` seperti `/private/files/`), `get_backup_files`, `fetch_latest_backups`, job `delete_downloadable_backups` (manifest Ported, hunk `manifest.rs`); unit `backups::tests` 7. `get_backup_encryption_key`/`schedule_files_backup` belum (butir 4b) | selesai (8125ae6) |
| 4b. `get_backup_encryption_key`, `schedule_files_backup` + job `backup_files_and_notify_user` (email D-4 S-JOB-03) di `crates/karat-cli/src/admin/` (butuh `BackupGenerator`/pembangkit kunci karat-cli dan antrean Redis karat-jobs) | `admin/backups_page.rs` (closure: karat-cli tanpa dependensi langsung `serde_json`). OE s22 vs Karat: `desk/backups/*` + `write/backups/route_traversal` 18/18 PASS, 0 baris D-4. Asap Karat-saja (Bagian Cara uji): kunci sama dua kali dan tertulis sekali, `schedule_files_backup` "Queued..." lalu "already queued", job membuat 4 berkas lalu gagal `OutgoingEmailError` | selesai (45ef2d7, 959a5e9) |
| 3. Perintah admin `set-config`, `set-maintenance-mode`, `version`, `clear-cache` | `admin/{config_cmd,literal,version,mod}.rs` + unit (literal_eval subset, golden version 3.6) | selesai (45ef2d7) |
| 4. Perintah admin `set-admin-password`, `add-system-manager` (K-M5-52), `drop-site` | `admin/{user,drop_site,scheduled}.rs` + unit argumen; K-M5-52 diperiksa: tidak ada D-4 di jalur `set-admin-password` (tanpa controller User), `add-system-manager` tanpa commit tengah (bagian Notice) | selesai (45ef2d7) |
| 5. Uji `crates/karat-cli/tests/admin.rs` (golden [C] cli.md 3.4-3.6) | `golden_tanpa_db` dan `admin_db` (restore ke `karat_m5s22_a5ad`, 49 detik) lulus | selesai (959a5e9) |
| 6. `scripts/acceptance5.sh` (dua arah, uji negatif) lulus dua kali berturut-turut | lulus dua kali berturut-turut di OE s22 atas skrip `9b54d52`: 239 detik (`target/a5/s22-lulus-a`) dan 236 detik (`target/a5/s22-lulus-b`), `acceptance:5 ok ... 344 tabel, negatif 3x2`, pembersihan lengkap (bagian Cara uji) | selesai (9b54d52) |
| 7. Tahap `backup-rt` di `scripts/ci.sh` dan `scripts/ci-parallel-test.sh`, baris peta acceptance | `stage_backup-rt` (`acceptance5.sh --ci`), `prepare_pair backup-rt`, urutan `full` `... difftest e2e-karat backup-rt rust-db`; `ci-parallel-test.sh` kasus 11 (stage asli + `acceptance5.sh` tiruan, tahap latar berbeban CPU) dan 5f: 182 lulus. Baris peta acceptance 5 sudah ada sejak S3 (tidak diubah). Bukti `CI_PARALLEL_A5_REAL=1`: run 2 175 lulus 0 gagal, acceptance 5 239 detik di bawah beban tiga tahap tiruan berbeban CPU (bagian Cara uji); bukti `ci.sh full` di gladi resik G4 | selesai (817266a, eca8b28, commit ini) |
| 8. Registri (S-HTTP-06, S-HTTP-05 bagian `set-maintenance-mode`, S-JOB-03), `docs/difftest.md` bagian acceptance 5 | S-HTTP-06 kini hanya `.well-known` (M7), S-HTTP-05 hanya FR-CLI-12 (M6; komentar STUB `pipeline.rs:setup_maintenance` diselaraskan), S-JOB-03 Lokasi + `admin/backups_page.rs:backup_files_and_notify_user` (memperbaiki aturan 3 `stub_registry` yang patah sejak `45ef2d7`); bagian "Acceptance 5" `docs/difftest.md` (`817266a`). S-BOOT-19 Lokasi + `admin/version.rs:app_infos` (aturan 3, cbbfc94) | selesai (817266a, cbbfc94) |
| 9. Handoff lengkap, cek akhir, pembersihan | handoff lengkap; `cargo fmt --all -- --check` lulus, `cargo clippy --workspace --all-targets -- -D warnings` lulus (`make check`), `cargo deny check` lulus (advisories, bans, licenses, sources ok); `cargo test --workspace --no-fail-fast` 2017 lulus, **2 gagal akibat S22 `45ef2d7` di file milik tahap lain** (`oracle_methods.rs` S24, `ddl.rs` ORCH/G4): patch teruji ada di Notice 12, menunggu pemilik; `stub_registry` M4 aturan 7-9 gagal karena baris S23 (Notice 13). Pembersihan: DB/user `karat_m5s22*`, `var/sites-karat_m5s22`, Redis, OE (bagian Lingkungan) | sebagian (435316b, commit ini) |

## 1. Antarmuka nyata

Perintah CLI (varian `Command` di `crates/karat-cli/src/lib.rs`, dispatch ke `crates/karat-cli/src/admin/`; opsi
global `--site`, `--sites`, `--apps`, `--verbose`, `--force` seperti `bench`):

| Perintah | Fungsi Karat | Upstream |
| --- | --- | --- |
| `set-admin-password [PASSWORD] [--logout-all-sessions]` | `admin::user::{set_admin_password, set_user_password}` | `commands/site.py:set_admin_password`, `set_user_password`; `utils/password.py:update_password` |
| `add-system-manager EMAIL [--first-name] [--last-name] [--password] [--send-welcome-email]` | `admin::user::{add_system_manager_cmd, add_system_manager}` | `commands/site.py:add_system_manager`, `utils/user.py:add_system_manager` |
| `set-config KEY VALUE [-g] [-p]` | `admin::config_cmd::{set_config, config_value_json}`, `admin::literal::literal_eval` (JSON teks) | `commands/site.py:set_config`, `installer.py:update_site_config`, `ast.literal_eval` |
| `clear-cache` | `admin::clear_cache` (`karat_meta::cache::clear_site_cache`) | `commands/utils.py:clear_cache`, `frappe.clear_cache` |
| `set-maintenance-mode on\|off` | `admin::config_cmd::set_maintenance_mode` | `commands/site.py:set_maintenance_mode` |
| `drop-site SITE [--db-root-username] [--db-root-password] [--archived-sites-path] [--no-backup]` (+ `--force` global) | `admin::drop_site::{drop_site, drop_user_and_database, archive_target}`, backup lewat `admin::scheduled::{Job, run_blocking}` | `commands/site.py:drop_site`, `_drop_site`, `move`; `database/mariadb/setup_db.py:drop_user_and_database` |
| `version [-f plain\|table\|json\|legacy]` | `admin::version::{app_infos, render, version}` | `commands/utils.py:get_version` |

Method dan job (registri komposisi karat-cli, sama untuk `serve` dan `worker`):

| Nama | Pemilik | Catatan |
| --- | --- | --- |
| rute `/backups*` (`WebMatch::Prefix("/backups")`, dispatch `pipeline.rs` seperti `/private/files/`) | `karat_desk::backups::download_backup` | `utils/response.py:download_backup`, `check_path_safety`, `send_private_file` (X-Accel) |
| `frappe.desk.page.backups.backups.get_backup_files` | `karat_desk::backups` | `only_for` System Manager |
| `frappe.utils.backups.fetch_latest_backups(partial=False)` | `karat_desk::backups` | `get_recent_backup(older_than=720)` |
| `frappe.utils.backups.get_backup_encryption_key` | `karat_cli::admin::backups_page` | U5 K7: kunci dibaca ulang dari disk, dibangkitkan (`fernet_key`) dan ditulis sekali bila belum ada |
| `frappe.desk.page.backups.backups.schedule_files_backup(user_email)` | `karat_cli::admin::backups_page` | enqueue antrean `long` kecuali job yang sama antre/berjalan |
| job `frappe.desk.page.backups.backups.backup_files_and_notify_user` | `karat_cli::admin::backups_page` | backup dengan berkas, lalu email D-4 S-JOB-03 / `OutgoingEmailError` |
| job `frappe.desk.page.backups.backups.delete_downloadable_backups` (`hourly_maintenance`) | `karat_desk::backups` | manifest `karat-jobs` Ported |

Skrip: `scripts/acceptance5.sh [--ci]` (env `A5_STAGE`, `A5_DB`, `A5_KARAT_PORT`, `A5_OE_HTTP_PORT`,
`A5_OE_REDIS_PORT`, `A5_LOG_DIR`, `A5_KARAT_SITES`, `A5_KEEP`, `KARAT_NO_BUILD`; rincian `docs/difftest.md` bagian
"Acceptance 5"); `scripts/ci.sh` `stage_backup-rt`, arm `prepare_pair backup-rt`, urutan `full`;
`scripts/ci-parallel-test.sh` kasus 11 (`CI_PARALLEL_A5_REAL=1`, `CI_PARALLEL_A5_LOAD_SECS`).

## 2. Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
# Unit
scripts/heavy.sh cargo test -p karat-cli --lib            # 58 lulus (admin 9: literal_eval, version, drop-site)
scripts/heavy.sh cargo test -p karat-desk --lib backups   # 7 lulus
scripts/heavy.sh cargo test -p karat-jobs --lib manifest  # status delete_downloadable_backups Ported
# Integrasi (golden [C] cli.md 3.4-3.6; admin_db memulihkan <db>_a5ad dari backup DB tahap lalu membuangnya)
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s22 KARAT_TEST_DB_ROOT_PASSWORD=karat-oracle \
  scripts/heavy.sh cargo test -p karat-cli --test admin   # 2 lulus, ±49 detik
# Acceptance 5 (OE tahap; port/DB tahap S22)
KARAT_NO_BUILD=1 A5_STAGE=s22 A5_DB=karat_m5s22 A5_KARAT_PORT=19322 A5_OE_HTTP_PORT=19722 A5_OE_REDIS_PORT=19822 \
  scripts/heavy.sh scripts/acceptance5.sh                  # ±4 menit, baris terakhir acceptance:5 ok
scripts/acceptance5.sh --ci                                # port dan DB CI (8024/8025/16398, karat_citest_a5*)
# Tahap CI
scripts/ci-parallel-test.sh                                # kasus 1-11, tiruan
scripts/heavy.sh cargo build -q -p karat-cli -p karat-difftest  # mode asli memakai biner yang ada
CI_PARALLEL_A5_REAL=1 A5_STAGE=s22 A5_DB=karat_m5s22 A5_KARAT_PORT=19322 A5_OE_HTTP_PORT=19722 \
  A5_OE_REDIS_PORT=19822 scripts/heavy.sh scripts/ci-parallel-test.sh   # kasus 1-10 + 11r (acceptance5.sh asli)
```

`KARAT_NO_BUILD=1` jangan diekspor ke `ci-parallel-test.sh`: kasus 3a dan 5 memeriksa bahwa `ci.sh` tidak menyuntik
variabel itu ke tahap `rust`/`e2e-oracle`, jadi env yang bocor dari pemanggil membuat keduanya GAGAL;
`stage_backup-rt` sendiri sudah memasang `KARAT_NO_BUILD=1` untuk `acceptance5.sh`.

Bukti acceptance 5 (19 Des 2026, skrip `9b54d52`, OE s22): dua run berturut-turut lulus, 239 dan 236 detik:

| Langkah | Hasil run b |
| --- | --- |
| 1. OE serve + impor snapshot + `bench backup --with-files` | 50 detik |
| 2. `karat restore` ‖ `bench restore` | CHECKSUM 344 tabel sama kecuali `tabSingles`, `tabSingles` sama menurut aturan, skema sama, dbdiff penuh 344 tabel berbeda 0, manifest = `fixtures/files-v4.sha256` (6 berkas); 90 detik |
| 2b. `karat serve` | login Administrator `admin`, `getdoc kt5-customized-1` (`custom_note` "catatan kustom 1", `custom_score` 10, `custom_grade` "A"), `get_password ktt-001` sama dengan OE, token `user_limited`, sha256 `kt4-private.txt` cocok |
| 3. tulisan Karat | Custom Field `KT Customize-custom_a5_catatan_<n>`, KT Customize ber-nama hash, User `a5-<n>@example.com` (login), File privat; 14 tabel berubah (`__Auth`, Activity Log, Comment, Custom Field, DefaultValue, DocShare, File, KT Customize, Notification Settings, Notification Type Preference, Permission Log, Sessions, User, User Social Login); 0 baris `Karat M1:` |
| 4. backup + `bench restore` ‖ `bench restore` | header metadata Karat = bench = OE (`version = 16.63.1`, `branch = N/A`); `_a5o` = `_a5b` dan `_a5k` = `_a5o` (CHECKSUM + aturan), skema dan dbdiff sama, 7 berkas termasuk unggahan; 76 detik |
| 4b. `bench migrate` + `get_doc` | skema 7.408 baris sama sebelum/sesudah; `get_doc` 131 dokumen tanpa gagal, `check_password` User baru, nilai field kustom, isi berkas; dilewati `__Auth`, `Sessions`, `DefaultValue:__default` |
| 5. negatif | partial, versi 16.99.0, tanpa `__Auth`: Karat dan bench exit 1 dengan pesan yang sama; `_a5k`/`_a5b` tidak berubah |

Asap method page Karat-saja (19 Des 2026, `karat serve` 19322 + `karat worker`, `KARAT_JOBS_BACKEND=redis`, DB
`karat_m5s22`, token `user_sysmgr`): `get_backup_encryption_key` dua kali (GET dan POST) memberi kunci yang sama dan
`site_config.json` memuat `backup_encryption_key` sekali; `schedule_files_backup` pertama "Queued for backup. ...",
kedua "Backup job is already queued. ..."; tanpa `user_email` 500; worker menjalankan job: 4 berkas di
`private/backups`, lalu job gagal `OutgoingEmailError: Please setup default outgoing Email Account from Settings >
Email Account` (fixture tanpa Email Account, sama dengan `frappe.sendmail` upstream); sesudah job selesai
`schedule_files_backup` kembali "Queued..."; 0 baris `Karat M1:` di log serve/worker. Berkas backup, config, dan Redis
dikembalikan sesudahnya.

Bukti tahap `backup-rt` berbeban (`CI_PARALLEL_A5_REAL=1`, 19 Des 2026, biner dari working tree bersama sesudah `cbbfc94`): kasus 11r menjalankan
`difftest`, `e2e-karat`, `backup-rt`, `rust-db` lewat `run_pair`/`stage_backup-rt` asli `scripts/ci.sh`; tiga tahap
tiruan masing-masing memakai dua inti sibuk selama 150 detik (`FAKE_LOAD=1`), `backup-rt` menjalankan
`scripts/acceptance5.sh` asli (OE s22). Run 1: semua cek 11r lulus (`failed` 0, `backup-rt` tumpang tindih dengan
ketiga tahap lain, riwayat `difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok`, `acceptance:5 ok`), acceptance 5 lulus
223 detik di bawah beban (dinding 253 detik); total 172 lulus, 3 gagal, ketiganya kasus 3a/5 karena run itu dipanggil
dengan `KARAT_NO_BUILD=1` terekspor (kesalahan pemanggilan, lihat catatan di atas). Run 2 (perintah di atas, tanpa
`KARAT_NO_BUILD` terekspor): **175 lulus, 0 gagal** (kasus 1-10 dan 11r; 11a-11c tiruan hanya di mode bawaan, 182
lulus), acceptance 5 lulus 239 detik di bawah beban (dinding 11r 266 detik), DB `karat_m5s22_a5*`, OE, dan direktori
kerja bersih sesudahnya. Bukti konkurensi `ci.sh full` dengan tahap asli: gladi resik G4.

## 3. Skenario

Tujuh skenario, semua `milestone: M5`:

| Skenario | Langkah | Bukti |
| --- | --- | --- |
| `read/backups/route_forbidden`, `route_admin_missing`, `route_admin_indexerror` | 25 | self-check oracle hidup lulus (penjaga counter 94 entri sama); oracle hidup vs Karat HEAD `bf19bff` 23 FAIL (501 D-4), sesudah `8125ae6` 25/25 PASS |
| `desk/backups/page_admin`, `page_limited`, `page_load` | 14 | self-check OE s22 lulus; OE vs Karat 14 PASS |
| `write/backups/route_traversal` (`isolation: reset`, Error Log MyISAM) | 3 + dbdiff | self-check OE s22 (`DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s22_pristine`) lulus; OE vs Karat (`DIFFTEST_RESTORE=all`) PASS |

Langkah `..` yang naik melewati akar site (`/backups/../../../site_config.json`) ada di `read/backups/route_admin_missing`,
bukan `write/`: nginx oracle hidup menolaknya 400 (`ngx_http_parse_complex_uri`) sebelum Frappe, sehingga tidak ada
Error Log; OE tanpa nginx menjawab 403 + Error Log. Konsekuensinya `read/backups/route_admin_missing` hanya cocok
terhadap oracle hidup (header skenario menyebutnya), dan Karat meniru jawaban nginx di depan dispatch.

**Prosedur jendela G4** (oracle hidup; `desk/` dan `write/` tidak pernah dijalankan ke oracle hidup di luar jendela):

```bash
# di dalam jendela G4 (oracle_window_begin), sesudah pemulihan oracle
DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only desk/backups/ --only write/backups/
DIFFTEST_RESTORE=all scripts/difftest.sh --only desk/backups/ --only write/backups/   # oracle vs Karat
```

Perkiraan 3 menit di dalam jendela (14 langkah `desk/` tanpa tulisan DB; satu skenario reset dengan pemulihan cepat
O1). Efek ke oracle hidup: `fetch_latest_backups` membuat direktori kosong `private/backups` (tidak masuk manifest
berkas `public/files`/`private/files`), `route_traversal` menulis Error Log (dipulihkan reset). Metode yang menulis
config/antrean oracle (`get_backup_encryption_key` sukses, `schedule_files_backup` sukses) sengaja tidak ada di
skenario; diuji asap Karat-saja (bagian 2) dan acceptance 5.

## Registri

- **S-HTTP-06** (`docs/stubs.md`, `817266a`): `/backups*` dihapus dari baris (nyata, `karat_desk::backups`); baris
  tinggal `GET /.well-known/*`, "Dihapus di" M7 (`SPEC.md:81`). Komentar `// STUB S-HTTP-06.` `pipeline.rs:run` tetap
  di cabang `.well-known`.
- **S-HTTP-05**: bagian `set-maintenance-mode` dihapus (perintah nyata); baris tinggal FR-CLI-12, "Dihapus di" M6
  (`SPEC.md:399`); komentar STUB `pipeline.rs:setup_maintenance` diselaraskan.
- **S-JOB-03**: Lokasi kini juga `crates/karat-cli/src/admin/backups_page.rs:backup_files_and_notify_user` (email "File
  backup is ready", D-4 bila Email Account keluar ada). Komentar STUB itu sudah ada sejak `45ef2d7` tanpa Lokasi, jadi
  aturan 3 `stub_registry` patah di `45ef2d7`..`9b54d52` dan diperbaiki `817266a` (bagian Notice).
- **S-BOOT-19**: Lokasi ditambah `crates/karat-cli/src/admin/version.rs:app_infos` (`commit`/`branch` `karat version`
  selalu `""`, git tidak dijalankan; sama dengan oracle karena source app D-3 tanpa `.git`). Komentar doc `version.rs`
  sejak `45ef2d7` memuat token `STUB S-BOOT-19` tanpa Lokasi (aturan 3 patah); kini komentar STUB ada di titik kode dan
  terdaftar.
- `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` sesudah perbaikan: sinkron dua arah lulus;
  `aturan_7_8_9_registri` masih gagal untuk S-DOC-15, S-META-09, S-QUERY-05, S-WWW-09 (baris yang dihapus tahap lain
  tetapi masih di tabel ADR 0003 "Pengecualian biaya bernama"/"Registri yang bertahan melewati M4" tanpa tanda "baris
  dihapus"); bukan baris S22, milik pemilik ADR 0003 (S24/ORCH).
- Metode baru terdaftar (untuk audit method G4 dan S-HTTP-02): `frappe.desk.page.backups.backups.get_backup_files`,
  `frappe.utils.backups.fetch_latest_backups`, `frappe.utils.backups.get_backup_encryption_key`,
  `frappe.desk.page.backups.backups.schedule_files_backup`; job `backup_files_and_notify_user` (antrean long) dan
  `delete_downloadable_backups` (manifest Ported). Tidak ada baris registri baru, tidak ada DEV baru dari S22.

## Notice

1. **K-M5-52** (aturan umum ADR 0003): `set-admin-password --logout-all-sessions` memanggil `update_password` langsung
   (bukan controller User): tidak ada email Security Alert, tidak ada D-4 di jalurnya; `clear_sessions` commit per sesi
   seperti upstream. `add-system-manager` lewat controller User (`insert`, `add_roles`, `update_password` tanpa
   `logout_all_sessions`) tanpa commit tengah; D-4 S-AUTH-13 (email selamat datang dengan Email Account keluar) jatuh
   sebelum commit apa pun dan `SiteRunner` me-rollback seluruh perintah.
2. **`set-config -p` dengan teks bukan literal**: `ast.literal_eval` upstream membedakan `SyntaxError` (teks tidak
   terurai, mis. `abc def`) dan `ValueError: malformed node or string` (ekspresi bukan literal, mis. `abc`); Karat
   (`admin::literal`) melaporkan keduanya sebagai `ValueError: malformed node or string`, exit 1 sama. Calon DEV kecil
   untuk ORCH/G4 (keluaran galat CLI, tidak terlihat lewat HTTP); belum dicatat di `docs/deviations.md` (milik ORCH).
3. **Penanda job berjalan `schedule_files_backup`**: upstream `get_jobs(site, queue="long")` membaca antrean dan
   registri started RQ. `karat_jobs::queue::SiteQueue` belum punya daftar id `started:<antrean>` publik, jadi job
   `backup_files_and_notify_user` menulis penanda cache `<db>|karat:backups:files_job` (TTL batas waktu antrean long,
   status job diperiksa ulang sehingga penanda basi tidak memblokir). **Permintaan ke pemilik karat-jobs**:
   `SiteQueue::started_ids(queue)` supaya penanda bisa diganti pembacaan registri.
4. `version` membaca `__version__` dari `<apps>/<app>/<app>/__init__.py` di `var/apps` (D-CLI-5), urut nama seperti
   `sorted(get_all_apps())`; branch dan commit kosong seperti image oracle (tanpa `.git`).
5. `drop-site` tanpa `--archived-sites-path` memindahkan ke `<sites>/../archived/sites` (upstream
   `../archived/sites` relatif cwd bench = direktori sites), nama ganda diberi akhiran 1, 2, ... (`move`).
6. `scripts/karat-env.sh` tidak membuat `private/backups`; `fetch_latest_backups` membuatnya seperti
   `BackupGenerator.__init__`, jadi skenario `desk/backups/page_admin` memanggilnya lebih dulu.
7. `acceptance5.sh` memakai `rt_check.py` dengan satu perbaikan: baris anak yang `parenttype`-nya bukan DocType
   (DefaultValue `__default`, ditulis Frappe sendiri lewat `frappe/defaults.py:set_default`) dilewati dan dicatat
   `skipped`. `scripts/roundtrip.sh` (bukan milik S22) masih akan gagal `ImportError ... __default` bila suite mengubah
   `tabDefaultValue` (mis. User baru); **saran ke pemilik roundtrip.sh**: perbaikan yang sama.
8. `karat-difftest dbdiff` selalu mengambil kunci bersama oracle hidup; acceptance 5 mengarahkan `KARAT_ORACLE_LOCK` ke
   berkas di direktori kerjanya karena hanya membandingkan dua DB uji. Bila pemilik karat-difftest lebih suka, dbdiff
   bisa melewati kunci saat kedua DB bukan DB oracle hidup.
9. Waktu: restore serentak dua arah masing-masing ±75-90 detik (impor MariaDB bersaing); serial tidak lebih cepat
   (±35 + ±40 detik). Run berada di ±4 menit, di atas perkiraan ±3 menit plan; tahap latar, tidak di jalur kritis
   difftest (±20 menit).
10. **Saran ke S24/ORCH (pemilik hunk `CI_HEAVY_DB_TESTS` `scripts/ci.sh`)**: `karat-cli:admin` (`admin_db`, ±49
    detik: backup + restore ke `<db>_a5ad`) berjalan di tahap `rust` (jalur kritis). Kandidat dipindah ke
    `CI_HEAVY_DB_TESTS` (tahap latar `rust-db`) seperti `karat-cli:backup_restore`; S22 tidak mengubah hunk itu.
11. **Memori `ci.sh full`**: `backup-rt` menyalakan satu OE (gunicorn 1×2, slot `oe` `res-lock.sh`, gerbang
    `MemAvailable` ≥ 3 GiB) dan satu `karat serve` bersamaan dengan `difftest` (oracle hidup + Karat), `e2e-karat` (dua
    proses Karat + Playwright) dan `rust-db`. Bukti `CI_PARALLEL_A5_REAL=1` memakai beban CPU tiruan, bukan memori
    difftest/e2e asli; bukti konkurensi penuh di gladi resik G4 (`ci.sh full`). Bila systemd-oomd bereaksi,
    `backup-rt` bisa dikeluarkan dari `pair_of difftest` dan dijalankan serial sesudahnya (+±4 menit dinding) tanpa
    mengubah `stage_backup-rt`.
12. **Uji workspace merah karena S22, perbaikan di file tahap lain (permintaan path ke ORCH/G4 dan S24)**:
    `cargo test --workspace` (`make check`, tahap `rust` `ci.sh`) di HEAD gagal di dua uji, keduanya akibat
    `45ef2d7` dan baru terlihat di cek akhir (S22 sebelumnya hanya menjalankan uji `-p karat-cli` lib/`admin` dan
    `-p karat-desk`):
    - `karat-cli --test oracle_methods` `registri_sama_dengan_karat_serve`: cermin `registry()` uji belum memuat
      `admin::register` yang ditambahkan ke `crates/karat-cli/src/lib.rs:registry` (uji itu sendiri meminta "perbarui
      uji ini"). Pemilik `crates/karat-cli/tests/oracle_methods.rs`: S24.
    - `karat-db --lib` `schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl`: `admin/drop_site.rs:drop_user_and_database`
      mengirim `DROP DATABASE`/`DROP USER` ke biner klien `mariadb` sebagai root (`mariadb::run_sql`), kelas yang sama
      dengan `karat-cli/src/restore.rs` (`CLIENT_DDL_FILES`; upstream `setup_db.py:drop_user_and_database` juga di
      koneksi root, bukan `Database.sql_ddl`); `drop_site.rs` tidak memakai `karat_db::sql`/`execute`/`sql_ddl`.
      Pemilik `crates/karat-db/src/schema/ddl.rs`: bukan S22 (baris G3-fix-j; ORCH/G4).

    `scripts/commit-own.sh -s S22 --dry-run` menolak kedua path ("di luar kepemilikan S22"), jadi S22 tidak
    meng-commit-nya. Kedua patch di bawah diperiksa dengan diterapkan sementara di working tree lalu dibalik
    (`git apply -R`, working tree bersih): `cargo fmt --check` lulus, `cargo test -p karat-db --lib schema::ddl` 3
    lulus, `cargo test -p karat-cli --test oracle_methods` 4 lulus (juga dengan `KARAT_STUB_GATE=M4`). Tanpa patch:
    `cargo test --workspace --no-fail-fast` 2017 lulus, 2 gagal (dua uji di atas), 4 diabaikan.

    Patch `crates/karat-cli/tests/oracle_methods.rs` (S24):

    ```diff
    diff --git a/crates/karat-cli/tests/oracle_methods.rs b/crates/karat-cli/tests/oracle_methods.rs
    index 9c2481d..f6f61d9 100644
    --- a/crates/karat-cli/tests/oracle_methods.rs
    +++ b/crates/karat-cli/tests/oracle_methods.rs
    @@ -37,12 +37,13 @@ fn root() -> PathBuf {

     /// Crate fitur yang `register`-nya dipanggil `crates/karat-cli/src/lib.rs:registry`, urut. Disinkronkan dengan
     /// source oleh [`registri_sama_dengan_karat_serve`].
    -const REGISTER: [&str; 6] = [
    +const REGISTER: [&str; 7] = [
         "karat_sdk",
         "karat_auth",
         "karat_meta",
         "karat_desk",
         "karat_realtime",
    +    "admin",
         "karat_jobs::manifest",
     ];

    @@ -58,6 +59,8 @@ fn registry() -> Registry {
         karat_doc::submission_queue::register_http(&mut reg);
         karat_desk::register(&mut reg);
         karat_realtime::register(&mut reg);
    +    // M5 S22: method page backups dan job `backup_files_and_notify_user` (sebelum `register_unported`, seperti lib.rs).
    +    karat_cli::admin::register(&mut reg);
         // M5 S20: job NoOp terjaga `scheduler_events` (S-JOB-02) lalu handler D-4 Unported (S-JOB-01), seperti lib.rs.
         karat_jobs::manifest::register(&mut reg);
         karat_jobs::manifest::register_unported(&mut reg);
    ```

    Patch `crates/karat-db/src/schema/ddl.rs` (ORCH/G4):

    ```diff
    diff --git a/crates/karat-db/src/schema/ddl.rs b/crates/karat-db/src/schema/ddl.rs
    index 4205f3c..99ba5d2 100644
    --- a/crates/karat-db/src/schema/ddl.rs
    +++ b/crates/karat-db/src/schema/ddl.rs
    @@ -68,13 +68,17 @@ mod tests {
         const MARKER: &str = "ddl: lewat sql_ddl";

         /// Berkas yang DDL-nya dikirim ke biner klien `mariadb` (stdin, `karat_cli::mariadb::run_sql`) sebagai root, di
    -    /// luar `Tx` Karat dan pipeline request: `karat restore` (S21 M5; dicatat G3). Padanan upstream juga tidak lewat
    +    /// luar `Tx` Karat dan pipeline request: `karat restore` (S21 M5; dicatat G3) dan `karat drop-site` (S22 M5,
    +    /// `frappe/database/mariadb/setup_db.py:drop_user_and_database` di koneksi root). Padanan upstream juga tidak lewat
         /// `Database.sql_ddl`: `frappe/database/mariadb/setup_db.py:setup_database` (`DbManager.create_user`,
         /// `drop_database`, `create_database`, `grant_all_privileges` di koneksi root) dan `install_db` ->
         /// `frappe/database/mariadb/database.py:create_auth_table`, `create_global_search_table`,
         /// `create_user_settings_table`. Berkas ini tidak dipindai, tetapi tidak boleh menjalankan SQL tulis atau DDL lewat
         /// `Tx` Karat (dicek [`tidak_ada_ddl_di_luar_sql_ddl`]: tanpa `karat_db::sql`, `karat_db::execute`, `sql_ddl`).
    -    const CLIENT_DDL_FILES: [&str; 1] = ["karat-cli/src/restore.rs"];
    +    const CLIENT_DDL_FILES: [&str; 2] = [
    +        "karat-cli/src/restore.rs",
    +        "karat-cli/src/admin/drop_site.rs",
    +    ];

         /// Pemisah antarkata DDL: spasi/baris baru, escape `\n`/`\r`/`\t` di dalam string, sambungan `\` di akhir baris,
         /// dan batas potongan string `"..", ".."` (`concat!`).
    ```
13. Di luar S22: `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` gagal di `aturan_7_8_9_registri`
    karena S-DOC-15, S-META-09, S-QUERY-05, S-WWW-09 (baris S23) masih ada di dua tabel ADR 0003 padahal barisnya sudah
    tidak ada di `docs/stubs.md`; 12 uji lain lulus, aturan 3/4 untuk baris S22 lulus.

## Upstream map

| Upstream (v16.63.1) | Karat |
| --- | --- |
| `frappe/commands/site.py`: `set_admin_password`, `set_user_password`, `add_system_manager`, `set_config`, `set_maintenance_mode`, `drop_site`, `_drop_site`, `move` | `crates/karat-cli/src/admin/{user,config_cmd,drop_site}.rs` |
| `frappe/commands/utils.py`: `clear_cache`, `get_version` | `crates/karat-cli/src/admin/{mod,version}.rs` |
| `frappe/utils/user.py:add_system_manager` | `admin/user.rs:add_system_manager` |
| `frappe/utils/password.py:update_password`; `frappe/sessions.py:clear_sessions` | `karat_auth::password::update_password`, `karat_auth::session::clear_sessions` (dipakai) |
| `frappe/installer.py:update_site_config` | `karat_core::config::{update_site_config, update_common_site_config}` (dipakai) |
| `ast.literal_eval` (subset literal) | `admin/literal.rs:literal_eval` |
| `frappe/database/mariadb/setup_db.py:drop_user_and_database` | `admin/drop_site.rs:drop_user_and_database` |
| `frappe/utils/response.py:download_backup`; `frappe/core/doctype/file/utils.py:check_path_safety` | `crates/karat-desk/src/backups.rs:download_backup` |
| `frappe/desk/page/backups/backups.py`: `get_backup_files`, `delete_downloadable_backups`, `cleanup_old_backups`, `schedule_files_backup`, `backup_files_and_notify_user` | `karat-desk/src/backups.rs`, `karat-cli/src/admin/backups_page.rs` |
| `frappe/utils/backups.py`: `fetch_latest_backups`, `get_recent_backup`, `get_backup_encryption_key`, `get_or_generate_backup_encryption_key` | `karat-desk/src/backups.rs`, `admin/backups_page.rs` |

## Ukuran

| Bagian | Produksi | Uji | Plan (bagian 8) |
| --- | --- | --- | --- |
| `crates/karat-cli/src/admin/*` | 1.592 | 263 unit | - |
| `crates/karat-desk/src/backups.rs` | 533 | 167 unit | - |
| hunk `lib.rs` (cli, desk), `pipeline.rs`, `manifest.rs` | ±60 | - | - |
| `crates/karat-cli/tests/admin.rs` | - | 554 | - |
| **Rust** | **±2.185** | **984** | 1.500-2.000 / 800-900 |
| `scripts/acceptance5.sh` (±200 baris Python tertanam) | 740 | - | ±350 |
| hunk `ci.sh`, `ci-parallel-test.sh` | 26 | 104 | - |
| Skenario | 7 (42 langkah) | | 7 |

Produksi Rust ±9% di atas batas atas perkiraan, acceptance5.sh ±2x perkiraan (dua arah penuh + uji negatif + klien
HTTP dan pemeriksa get_doc tertanam); tidak lewat 3x (aturan berhenti CLAUDE.md).

## Lingkungan

- **Insiden probe oracle hidup (19 Des 15.32 WIB)**: saat memeriksa bentuk respons `/backups` untuk skenario `read/`,
  satu `curl` Administrator ke `/backups/../site_config.json` (yang menurut cli.md 3.9 menulis Error Log) ikut
  dijalankan. Akibatnya satu baris `tabError Log` (`2se3su8k63`, `Attempted Unauthorized File Access`, nama hash, tanpa
  counter atau sequence) tertulis di DB oracle. Baris itu dihapus dengan `DELETE ... WHERE name='2se3su8k63'` langsung,
  dan `CHECKSUM TABLE tabError Log` kembali 0 (tabel kosong, sama dengan sebelum probe dan catatan riset). Sesi login
  probe di-logout (`tabSessions` 0); antrean Redis oracle hanya bertambah Access Log/snapshot 5xx seperti skenario
  `read/` lain. Penjaga counter/seed sesudahnya: 94 entri sama.
- Mulai 19 Des 2026 ±15.20 WIB. Working tree bersama memuat WIP tahap lain yang belum di-commit (S23:
  `crates/karat-core/src/{lib.rs,pyre.rs}`, `crates/karat-desk/src/www/redirect.rs`, `crates/karat-doc/src/website_settings.rs`,
  `docs/stubs.md`); tidak disentuh S22.
- OE: OE s22 (`karat_m5s22_oe`, HTTP 19722, Redis 19822) untuk self-check `desk/backups/*` dan
  `write/backups/route_traversal`, diturunkan `down --drop` sebelum run acceptance; tiap run `acceptance5.sh`
  memegang satu slot `oe` (`res-lock.sh`) lewat `oracle-sandbox.sh serve` dan melepasnya di trap. Tujuh run asli
  (tiga gagal karena bug skrip, dua lulus berturut-turut, dua di kasus 11r): semua dibersihkan trap (DB dan user
  `karat_m5s22_a5k/_a5o/_a5b`, `target/oe/s22`, kunci Redis `karat_m5s22_a5k|*`), diperiksa sesudah run. Log tetap di
  `target/a5/s22-*` (5,7 MB, tidak di-commit).
- `scripts/heavy.sh` banyak menunggu build/bench release dan `make check` S25 (pertama ±20 menit untuk
  `stub_registry`). Satu exit 137: kompilasi `cargo test --workspace` dari `make check` S22 dibunuh systemd-oomd
  (19 Des ±17.52 WIB, bersamaan dengan unit Chrome), diulang dengan `CARGO_BUILD_JOBS=1` (K-M5-59); `fmt` dan `clippy`
  `make check` itu sudah lulus sebelum terbunuh.
- Akhir tahap: DB `karat_m5s22`, `karat_m5s22_pristine`, user `karat_m5s22`, `var/sites-karat_m5s22`, kunci Redis
  `karat_m5s22|*` dibuang (scratch sesi di luar repo tidak terhapus: `rm -rf` ditolak pemeriksa izin); tidak ada container, slot `res-lock`, sesi, atau dokumen oracle `e2e-` milik
  S22 yang tersisa (dokumen probe di butir insiden di atas sudah dihapus).
