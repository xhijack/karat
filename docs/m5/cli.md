# M5 riset: CLI admin, backup dan restore (FR-CLI-9, FR-CLI-10, FR-CLI-5 bersama topik jobs; acceptance 5)

Status dokumen: riset selesai (13 Des 2026), bahan `docs/m5/plan.md`. Penanda bukti:

- **[O]** diverifikasi ke oracle hidup: hanya baca, atau `bench backup` ke direktori sementara di container yang dihapus
  lagi (catatan di bagian 3.1);
- **[C]** diverifikasi di container sekali pakai dari image oracle `karat-oracle:v16.63.1` dengan direktori sites
  sendiri, DB pribadi `karat_m5r6_rt`, dan Redis sementara (pola `scripts/roundtrip.sh`; oracle hidup, volumenya, dan
  Redis-nya tidak disentuh);
- **[H]** diverifikasi di host terhadap DB pribadi `karat_m5r6` dan Karat pribadi (binary `ede91dd`, port 18796);
- **[S]** hanya dari membaca source `reference/frappe` (v16.63.1);
- **[G]** perlu verifikasi di jendela gerbang.

## 1. Sumber upstream

| Berkas | Fungsi (baris) | Untuk |
| --- | --- | --- |
| `frappe/utils/backups.py` | `base_tables` (33), `BACKUP_ENCRYPTION_CONFIG_KEY` (35), `BackupGenerator.__init__` (65-115), `setup_backup_directory` (117-142), `setup_backup_tables` (149-157), `set_backup_tables_from_config` (159-173), `get_backup` (185-230), `set_backup_file_name` (232-252), `backup_encryption` (254-278), `get_recent_backup` (280-322), `get_summary`/`print_summary` (332-369), `backup_files` (371-395), `copy_site_config` (397-402), `get_dump_header` (404-438), `take_dump` (446-507), `delete_if_step_fails` (545-561), `_get_tables` (564-573), `fetch_latest_backups` (576-597), `scheduled_backup` (600-638), `new_backup` (641-683), `delete_temp_backups` (686-697), `is_file_old` (700-718), `get_backup_path` (721-722), `get_backup_encryption_key` (725-728), `get_or_generate_backup_encryption_key` (731-741), `decrypt_backup` (744-771), `backup` (774-794) | FR-CLI-9 backup |
| `frappe/database/__init__.py` | `setup_database` (12), `bootstrap_database` (29), `drop_user_and_database` (46), `get_command` (129-200) | argumen `mariadb-dump`/`mariadb` |
| `frappe/database/mariadb/setup_db.py` | `setup_database` (22-55), `drop_user_and_database` (58-66), `bootstrap_database` (69-85), `import_db_from_sql` (88-97), `check_compatible_versions` (100-118), `get_root_connection` (121-149) | restore, drop-site |
| `frappe/database/mariadb/database.py` | `create_auth_table` (306-316), `create_global_search_table` (318-333), `create_user_settings_table` (335-343) | restore |
| `frappe/database/db_manager.py` | `get_current_host`, `create_user`, `delete_user`, `create_database` (utf8mb4_unicode_ci), `drop_database`, `grant_all_privileges`, `flush_privileges`, `restore_database` (pipa `gzip -cd \| sed \| sed \| mariadb`, lalu `frappe.cache.delete_keys("")`) | restore |
| `frappe/database/database.py` | `sql` (cabang `is_read_only_mode_error` 301-312), `_get_update_dict` (848-859), `set_single_value` (861-893), `begin(read_only=...)` (1187-1191) | scheduler enable/disable, restore, maintenance |
| `frappe/commands/__init__.py` | `pass_context` (17-49), `get_site` (52-58) | semua perintah |
| `frappe/utils/bench_helper.py` | `app_group` (101-109: `--site`, `--profile`, `--verbose`, `--force` global), `get_sites` (112-133) | resolusi site |
| `frappe/utils/__init__.py` | `execute_in_shell` (548-591), `get_sites` (772-788), `get_file_size` (1025-1038), `CallbackManager` (1203-) | backup |
| `frappe/commands/site.py` | `restore` (160-231), `_restore` (234-330), `restore_backup` (333-384), `partial_restore` (387-447), `_is_encrypted` (450-455), `_get_encryption_key` (458-476), `add_system_manager` (678-698), `backup` (857-971), `drop_site` (1024-1050), `_drop_site` (1053-1100), `move` (1103-1121), `set_password`/`set_admin_password` (1124-1148), `set_user_password` (1151-1169) | FR-CLI-9, FR-CLI-10 |
| `frappe/installer.py` | `_is_scheduler_enabled` (26-37), `_new_site` (40-119), `install_db` (122-184), `install_app` (296-399, cabang "already installed" 320-322), `make_conf`/`make_site_config` (648-710), `update_site_config` (721-734), `_update_config_file` (737-766), `clear_site_locks` (787), `make_site_dirs` (795), `remove_missing_apps` (1021-1033), `convert_archive_content` (1036-1066), `extract_files` (1083-1112), `is_downgrade` (1115-1136), `get_old_backup_version` (1139-1147), `get_backup_version` (1150-1163), `is_partial` (1166-1177), `partial_restore` (1180-1198), `validate_database_sql` (1201-1232), `get_db_dump_header` (1235-1250) | restore, set-config |
| `frappe/commands/scheduler.py` | `enable_scheduler`/`disable_scheduler` (37-72), `scheduler` (75-108), `set_maintenance_mode` (111-127) | FR-CLI-10 |
| `frappe/utils/scheduler.py` | `is_scheduler_inactive` (153-167), `is_scheduler_disabled` (170-180), `toggle_scheduler`/`enable_scheduler`/`disable_scheduler` (183-192) | FR-CLI-10, restore |
| `frappe/commands/utils.py` | `clear_cache` (148-164), `set_config` (947-972), `get_version` (975-1023) | FR-CLI-10 |
| `frappe/cache_manager.py` | `global_cache_keys` (23-56), `user_cache_keys` (59-77), `clear_cache` (297-339), `reset_metadata_version` (342-346) | clear-cache |
| `frappe/hooks.py` | `scheduler_events` hourly_maintenance `delete_downloadable_backups` (327), `persistent_cache_keys` (621-631) | clear-cache, job backup |
| `frappe/utils/password.py` | `update_password` (137-177) | set-admin-password |
| `frappe/sessions.py` | `clear_sessions` (52-65), `get_sessions_to_clear` (68-95), `delete_session` (98-) | `--logout-all-sessions` |
| `frappe/utils/user.py` | `add_system_manager` (379-415) | add-system-manager |
| `frappe/permissions.py` | `AUTOMATIC_ROLES` (40) | add-system-manager |
| `frappe/app.py` | `application` dispatch `/backups` (136-137), `init_request` maintenance (203-207), `setup_read_only_mode` (224-239) | S-HTTP-05, S-HTTP-06 |
| `frappe/utils/response.py` | `download_backup` (275-291), `send_private_file` (327-358) | S-HTTP-06 |
| `frappe/core/doctype/file/utils.py` | `check_path_safety` (505-515, `frappe.log_error` "Attempted Unauthorized File Access") | S-HTTP-06 |
| `frappe/core/doctype/access_log/access_log.py` | `make_access_log` (49-77, `deferred_insert`) | S-HTTP-06 |
| `frappe/utils/error.py` | `log_error` (cabang `deferred_insert` saat `flags.read_only`, 87-90) | S-HTTP-06, maintenance |
| `frappe/exceptions.py` | `SessionStopped` (65-66, 503), `InReadOnlyMode` (264-266, 503) | maintenance |
| `frappe/desk/page/backups/backups.py`, `.js`, `.json` | `get_backup_files`, `cleanup_old_backups`, `delete_downloadable_backups`, `schedule_files_backup`, `backup_files_and_notify_user`, `get_downloadable_links`; Page `backups` (role System Manager) | Desk page "Download Backups", job hourly |

Sumber Karat yang dibaca: `crates/karat-cli/src/main.rs`, `crates/karat-cli/tests/oracle_methods.rs`,
`crates/karat-core/src/{config,ctx,error,json,cache}.rs`, `crates/karat-db/src/sites.rs`,
`crates/karat-http/src/{pipeline,files}.rs`, `crates/karat-auth/src/{user,session,password}.rs`,
`crates/karat-meta/src/{lib,cache}.rs`, `crates/karat-desk/src/boot/versions.rs`, `scripts/{karat-env,roundtrip,harness}.sh`,
`docs/stubs.md` (S-HTTP-02/05/06), `docs/adr/0004-strategi-controller.md`, `docs/m5/jobs.md` (W4, W9), `docs/m5/users.md`
(W1, W5, W9, W17).

## 2. Perilaku presisi

### 2.0 Kerangka perintah bench

- Opsi global `bench --site <s|all> [--verbose] [--force] [--profile] <perintah>` (`bench_helper.py:app_group`).
  `get_sites`: `all` = semua direktori di `sites/` yang punya `site_config.json` (bukan symlink), terurut; nama site
  eksplisit; env `FRAPPE_SITE`; `default_site` dari config; `currentsite.txt` hanya memberi peringatan merah. [S]
- Perintah ber-`pass_context` tanpa site melempar `SiteNotSpecifiedError`, `IncorrectSitePath`, atau
  `CommandFailedError` yang diubah menjadi `click.UsageError` (exit 2). Perintah per site berulang untuk setiap site
  di `context.sites` (backup, clear-cache, add-system-manager, set-admin-password, set-config, scheduler
  enable/disable lama); `restore`, `scheduler`, `set-maintenance-mode` hanya site pertama (`get_site`). [S]
- Setiap perintah: `frappe.init(site)`, `frappe.connect()` (user sesi `Administrator`), kerja, `frappe.db.commit()`,
  `frappe.destroy()`. [S]
- Config site di-cache per proses 60 detik (`site_cache(ttl=60)`); perintah CLI menulis berkas, proses web/worker
  melihatnya paling lambat 60 detik kemudian. [S] (Karat sama: `karat_db::Sites` `CONFIG_TTL`.)

### 2.1 `bench backup` (FR-CLI-9)

Opsi: `--with-files`, `--include/--only/-i`, `--exclude/-e` (DocType dipisah koma), `--backup-path`,
`--backup-path-db`, `--backup-path-files`, `--backup-path-private-files`, `--backup-path-conf`,
`--ignore-backup-conf`, `--verbose`, `--compress`, `--old-backup-metadata`, `--for-mariadb`. Urutan untuk setiap site
(`commands/site.py:backup` 895-971):

1. `frappe.init`, `frappe.connect`, `CallbackManager` rollback.
2. `scheduled_backup(ignore_files=not with_files, ..., force=True)` -> `new_backup`:
   1. `delete_temp_backups()`: **efek disk tersembunyi**: setiap berkas di `get_backup_path()` (selalu jalur bawaan
      `conf.backup_path` atau `private/backups`, bukan `--backup-path`) yang `st_ctime`-nya lebih tua dari
      `cint(conf.keep_backups_for_hours) or 23` jam dihapus, termasuk berkas yang bukan backup. [S]
   2. `BackupGenerator(conf.db_name, conf.db_user, conf.db_password, db_socket, db_host, db_port, db_type, ...)`:
      `site_slug = site.replace(".", "_")`; `setup_backup_directory` membuat `private/backups` atau `--backup-path`,
      atau direktori induk tiap `--backup-path-*`. `setup_backup_tables`: tiap DocType -> `tab<DocType>` dan hanya yang
      ada di `frappe.db.get_tables()`; DocType yang tidak ada **dibuang diam-diam** [O]. Tanpa flag dan tanpa
      `--ignore-backup-conf`, `conf.backup.includes` (ditambah `base_tables` `__Auth`, `__global_search`,
      `__UserSettings`) atau `conf.backup.excludes` dipakai. `partial = bool(includes or excludes)`. `--include` dari
      CLI **tidak** ditambah `base_tables` [O]: dump partial oracle hanya memuat `tabKT Simple` dan `tabToDo`.
   3. `get_backup(older_than=6, ignore_files, force=True)`: `force` melewati `get_recent_backup`.
3. `set_backup_file_name` (232-252): `todays_date = now_datetime().strftime("%Y%m%d_%H%M%S")` dalam **zona waktu System
   Settings** (oracle `Asia/Jakarta`: berkas `20261213_222848-...` untuk 15:28:48 UTC) [O]. Nama:
   - `<ts>-<slug>-site_config_backup<enc>.json`
   - `<ts>-<slug>[-partial]-database<enc>.sql.gz` (`-mariadb` hanya untuk site SQLite dengan `--for-mariadb`)
   - `<ts>-<slug>-files<enc>.<tar|tgz>` dan `<ts>-<slug>-private-files<enc>.<tar|tgz>` (`tgz` bila `--compress`)
   - `<enc>` = `-enc` bila System Settings `encrypt_backup`.
4. `take_dump` (446-507) [O]:
   1. Tanpa `gzip` di PATH: `frappe.throw("gzip not found in PATH! ...", ExecutableNotFound)`. Site MariaDB dengan
      `--for-mariadb`: hanya mencetak `Site already uses MariaDB; ignoring --for-mariadb.`
   2. `gzip.open(path, "wt")` menulis header lalu menutup berkas: **member gzip pertama** (Python `gzip`, FNAME = nama
      berkas tanpa `.gz`, XFL=2, OS=255). Header (`get_dump_header` 404-438), tiap baris berawalan `-- `, diakhiri baris
      `-- ` (dengan spasi):
      ```text
      -- begin frappe metadata
      -- [frappe]
      -- version = 16.63.1
      -- branch = N/A
      -- end frappe metadata
      -- 
      ```
      Partial menambah `-- Partial Backup of Frappe Site <site>`, `-- Backup contains: tabA, tabB` (atau
      `-- Backup excludes: ...`), `-- ` [O]. `--old-backup-metadata` memakai satu baris
      `-- Backup generated by Frappe <ver> on branch <branch>` lalu `-- `.
   3. `get_command(..., dump=True)` (`database/__init__.py` 129-200): biner `mariadb-dump` atau `mysqldump`;
      argumen `--user=<db_user>`, lalu `--socket=` bila `db_socket`, selain itu `--host`/`--port` **hanya bila
      keduanya terisi**, lalu `--password=<db_password>` (di baris perintah, terlihat di `ps`), lalu
      `--single-transaction --quick --lock-tables=false <db_name>`, lalu daftar tabel `includes` atau
      `--ignore-table=<db>.<tabel>` per `excludes`.
   4. `set -o pipefail; <bin> <args> | gzip >> <path>` lewat `bash` dengan `nice 10`: dump ditambahkan sebagai **member
      gzip kedua** (gzip CLI, OS=3, tanpa FNAME). Berkas oracle: member 0 = 144 byte (header 101 byte), member 1 =
      354.448 byte (SQL 3.065.497 byte). `--verbose` mencetak perintahnya dengan password diganti `**********`. [O]
   5. Isi dump = keluaran `mariadb-dump` apa adanya [O]: baris sandbox `/*M!999999\- enable the sandbox mode */`,
      `SET` sesi `/*!40101 ...*/`, untuk sequence (`flow_knowledge_chunk_id_seq`, `kt_autoinc_id_seq`,
      `web_form_list_column_id_seq`) `DROP SEQUENCE IF EXISTS`/`CREATE SEQUENCE ...`/`DO SETVAL(...)`, untuk 334 tabel
      `DROP TABLE IF EXISTS`/`CREATE TABLE`/`LOCK TABLES ... WRITE`/`ALTER TABLE ... DISABLE KEYS`/`INSERT INTO ... VALUES
      (...),(...)`/`ENABLE KEYS`/`UNLOCK TABLES`, lalu `-- Dump completed on <UTC>`. Tanpa `DEFINER`.
5. `copy_site_config`: salinan byte demi byte `site_config.json` ke `*-site_config_backup.json` (memuat `db_password`,
   `encryption_key`, dan secret lain) [O]. Berkas ini tidak dibaca `bench restore`.
6. `backup_files` (bila `--with-files`): untuk `public` lalu `private`, `tar -cf <path> ./<site>/<folder>/files`
   (atau `set -o pipefail; tar cf - ... | gzip > <path>` bila `--compress`) dengan cwd `sites/` (jalur relatif
   `frappe.get_site_path`), `nice 10`. Anggota tar oracle [O]:
   ```text
   ./oracle.localhost/public/files/
   ./oracle.localhost/public/files/kt4-public.txt
   ./oracle.localhost/public/files/kt4-pixel.png
   ./oracle.localhost/private/files/
   ./oracle.localhost/private/files/kt4-admin-only.txt   (dan tiga berkas lain)
   ```
   GNU tar, pemilik/mode/mtime asli (mtime 1970-01-01 karena berkas fixture dipulihkan deterministik). Galat
   `tar: file changed as we read it` diabaikan (pesan merah). Berkas lain di `private/` (mis. `private/flow` oracle)
   tidak ikut.
7. Bila System Settings `encrypt_backup` (`get_backup` 223-224, `backup_encryption` 254-278): untuk db, files, dan
   private-files (bukan config) yang ada: `gpg --yes --passphrase <key> --pinentry-mode loopback -c <file>` lalu
   `rename(<file>.gpg, <file>)`. Kunci = `conf.backup_encryption_key`, dibangkitkan `Fernet.generate_key()` dan
   **ditulis ke `site_config.json`** bila belum ada. Galat: pesan merah `Error occurred during encryption. Files are
   stored without encryption.`; tanpa `gpg` di PATH: `sys.exit(1)`. [S]. Berkas hasil `gpg -c` dikenali `file` sebagai
   `GPG symmetrically encrypted data (AES256 cipher)` (paket OpenPGP tag 3, byte pertama `0x8c`) [H].
8. Langkah gagal: `delete_if_step_fails` menghapus berkas langkah itu lalu melempar; perintah mencetak `Backup failed
   for Site <site>. Database or site_config.json may be corrupted` (merah), menjalankan rollback callback (menghapus
   berkas langkah sebelumnya), `exit_code = 1`, lanjut ke site berikutnya. [S]
9. Sukses [O]: bila `encrypt_backup` dan `encryption_key` ada, pesan kuning `Backup encryption is turned on. Please note
   the backup encryption key.`; `print_summary`:
   ```text
   Backup Summary for oracle.localhost at 2026-12-13 22:28:49.435008
   Config  : /tmp/research-m5-cli/20261213_222848-oracle_localhost-site_config_backup.json 347.0B
   Database: /tmp/research-m5-cli/20261213_222848-oracle_localhost-database.sql.gz         346.3KiB
   Public  : /tmp/research-m5-cli/20261213_222848-oracle_localhost-files.tar               10.0KiB
   Private : /tmp/research-m5-cli/20261213_222848-oracle_localhost-private-files.tar       10.0KiB
   Backup for Site oracle.localhost has been successfully completed with files
   ```
   Kolom judul selebar judul terpanjang (`Database`), kolom jalur selebar jalur terpanjang (jalur absolut), ukuran
   `get_file_size(format=True)` (`{:3.1f}` + `B`/`KiB`/`MiB`...). Baris Public/Private hanya bila kedua berkas ada.
   Exit 0 bila semua site sukses. Durasi oracle (346 KiB + berkas): 1,27 detik.
10. Efek DB/Redis: tidak ada tulisan DB. `frappe.get_system_settings("encrypt_backup")` membaca (dan bisa mengisi)
    cache `system_settings`. `--single-transaction` tanpa kunci tabel, aman untuk site hidup. [S]

### 2.2 `bench restore` (FR-CLI-9)

Opsi: `SQL_FILE_PATH`, `--db-root-username/--mariadb-root-username`, `--db-root-password/--mariadb-root-password`,
`--db-name` (diterima tetapi **tidak dipakai**: `restore_backup` memakai `frappe.conf.db_name`), `--admin-password`,
`--install-app` (berulang), `--with-public-files`, `--with-private-files`, `--force`, `--encryption-key` (env
`FRAPPE_BACKUP_ENCRYPTION_KEY`), `--non-interactive`. Tidak ada `--verbose` lokal: verbose lewat `bench --verbose`
(`No such option '--verbose'` bila diberikan sesudah `restore`) [C].

1. `get_site(context)`, `frappe.init(site)`, `filelock("site_restore", timeout=1)` (restore serentak ke site yang sama
   gagal cepat). [S]
2. `_restore`: bila berkas tidak ada, coba `<site>/private/backups/<path>` lalu `../<path>`; pesan kuning `File <p> not
   found. Trying to check in alternative directories.`, lalu `File <p> not found.` (merah) dan exit 1 [C].
3. `_is_encrypted`: `file <path>`, terenkripsi bila bagian sesudah `:` terakhir memuat `encrypted data`. Kunci:
   `--encryption-key`/env, lalu `conf.backup_encryption_key`, lalu prompt `getpass` bila TTY dan bukan
   `--non-interactive`/`CI`, selain itu `Encryption key is required to decrypt the backup file.` dan exit 1.
   `decrypt_backup`: `rename(f, f + ".gpg")`, `gpg ... -o f -d f.gpg`, `yield`, lalu hapus `f` (dan `f` tanpa akhiran
   `.gz`) dan kembalikan `f.gpg` ke `f`. Dekripsi gagal: `Decryption failed. Please provide a valid key and try
   again.` exit 1. [S]
4. `restore_backup` (333-384), validasi sebelum DB disentuh [C]:
   1. `is_partial` (256 byte pertama hasil dekompresi memuat `Partial Backup`): `Partial Backup file detected. You
      cannot use a partial file to restore a Frappe site.` + `Use \`bench partial-restore\` to restore a partial backup
      to an existing site.`, exit 1.
   2. `is_downgrade`: versi header (format baru `begin frappe metadata` lewat `configparser`, atau format lama
      `Frappe X.Y.Z` di baris pertama) dibandingkan `semantic_version.Version(frappe.__version__)`. Versi backup **lebih
      baru**: `Your site is currently on Frappe 16.63.1 and your backup is 16.99.0.` lalu `click.confirm(..., abort=True)`
      (tanpa TTY: `Aborted!`, exit 1), kecuali `--force`. Versi lebih lama atau tidak terbaca: lanjut tanpa pesan.
   3. `validate_database_sql(path, _raise=not force)`: berkas kosong -> `<path> is an empty file!`; `zgrep -m1 __Auth`
      (substring di mana saja) gagal -> ``Table `__Auth` not found in file.``; keduanya `InvalidDatabaseFile` (traceback,
      exit 1) kecuali `--force`.
5. `_new_site(conf.db_name, site, ..., source_sql=path, force=True, db_type=conf.db_type)`; galat apa pun dicetak lalu
   `sys.exit(1)`:
   1. `_is_scheduler_enabled(site)`: `System Settings.enable_scheduler` **DB site sebelum restore** (DB belum ada atau
      galat -> False). [C: site baru -> `*** Scheduler is disabled ***`; site lama ber-`enable_scheduler=1` + backup
      ber-0 -> tetap 1]
   2. `clear_site_locks()` (hapus `locks/`), `make_site_dirs()` (`public/files`, `private/backups`, `private/files`,
      `locks`, `logs`), `filelock("bench_new_site", timeout=1)`.
   3. `install_db` -> `make_conf` (tidak menimpa `site_config.json` yang ada), `setup_database(force=True)` dengan
      koneksi root (`--db-root-*`, lalu `conf.mariadb_root_login`/`root_login`, prompt bila TTY, bawaan `root`; password
      `conf.mariadb_root_password`/`root_password` atau `getpass`): `CREATE USER IF NOT EXISTS '<db_user>'@'<host>'
      IDENTIFIED BY '<db_password>'` dengan `<host>` = bagian host `select user()` koneksi root (di host Karat lewat
      docker-proxy: `10.0.2.1`) [C], `DROP DATABASE IF EXISTS`, `CREATE DATABASE ... CHARACTER SET utf8mb4 COLLATE
      utf8mb4_unicode_ci`, `GRANT ALL PRIVILEGES ON <db>.* TO <user>@<host>` (`rds_db`: daftar hak terbatas), `FLUSH
      PRIVILEGES`. Verbose: `Created or updated user <u>`, `Created database <db>`, `Granted privileges to user <u> and
      database <db>` [C].
   4. `bootstrap_database`: `check_compatible_versions` (peringatan bila MariaDB < 10.6 atau > 11.8), lalu
      `import_db_from_sql` -> `DbManager.restore_database`: `set -o pipefail; gzip -cd <f> | sed
      '/\/\*M\{0,1\}!999999\\- enable the sandbox mode \*\//d' | sed '/\/\*![0-9]* DEFINER=[^ ]* SQL SECURITY DEFINER
      \*\//d' | mariadb --user=<db_user> --host --port --password <db>` (bukan `.gz`: `cat`), lalu
      `frappe.cache.delete_keys("")`: **semua** kunci Redis site, termasuk `persistent_cache_keys` (antrean
      `insert_queue_for_*`, penghitung rate limit) [C]. Verbose: `Starting database import...`, `Imported from database
      <f>`. Sesudahnya `tabDefaultValue` wajib ada (selain itu pesan merah dan exit 1).
   5. `conf.admin_password = conf.admin_password or admin_password` (hanya config proses), `remove_missing_apps`
      (`frappe_subscription`, `shopping_cart` dibuang dari `installed_apps` bila tidak bisa di-import),
      `create_auth_table`/`create_global_search_table`/`create_user_settings_table`/`create_sequence_table` (`IF NOT
      EXISTS`).
   6. `install_app(app)` untuk `frappe` + `conf.install_apps` + `--install-app`: `frappe` sudah ada di
      `installed_apps` hasil import, jadi `App frappe already installed` dan kembali [C]. Akibatnya
      **`--admin-password` tidak berpengaruh** untuk backup Frappe mana pun (password Administrator dari backup).
   7. `scheduler.toggle_scheduler(enable_scheduler)` = `set_single_value("System Settings", "enable_scheduler", v)`:
      baris `tabSingles` `enable_scheduler`, `modified` (sekarang, zona System Settings), `modified_by`
      (`Administrator`) ditulis ulang, lalu commit. Ini **satu-satunya perubahan** DB hasil restore terhadap isi backup
      [C: CHECKSUM semua tabel sama kecuali `tabSingles`].
   8. `*** Scheduler is disabled|enabled ***`.
6. Berkas: `extract_files(site, tar)`: salin tar ke direktori site, `tar xvf <tar> --strip 2` (`.tgz`: `zxvf`) dengan cwd
   direktori site, lalu `os.remove` salinan. `--strip 2` membuang `.` dan `<site lama>`, jadi nama site asal tidak
   penting (`./karat.localhost/...` ke `rt2.localhost`) [C]. Tar gagal: salinan tar tertinggal dan restore exit 1
   (DB sudah terganti).
7. `Site <site> has been restored[ with files]` (hijau), exit 0 [C].
8. Tidak ada `migrate` sesudah restore; backup versi lama harus di-`bench migrate` manual. [S]
9. Durasi [C]/[H]: impor 3 MB SQL (337 tabel) lewat client `mariadb` TCP: 27-50 detik (dominan DDL dan fsync per
   tabel), container `bench restore` total 27-41 detik.

`bench partial-restore SQL_FILE_PATH [--verbose] [--encryption-key] [--non-interactive]`: berkas wajib ada, site
SQLite ditolak, berkas penuh ditolak (`Full backup file detected. Use \`bench restore\` to restore a Frappe Site.`),
lalu `import_db_from_sql` ke DB yang ada **tanpa** drop/create DB, tanpa validasi `__Auth`, tanpa toggle scheduler,
tetapi tetap `frappe.cache.delete_keys("")`. [S]

### 2.3 Perintah admin (FR-CLI-10)

| Perintah | Perilaku presisi | Efek DB/config/Redis | Bukti |
| --- | --- | --- | --- |
| `set-admin-password [PASSWORD] [--logout-all-sessions]` | Untuk setiap site: prompt `getpass("Administrator's password for <site>: ")` berulang selama kosong (sebelum connect); user tidak ada: `User Administrator does not exist`, exit 1; `update_password` (hash passlib `pbkdf2_sha256` 29000 putaran, upsert `__Auth`, `encrypted=0`); bila `--logout-all-sessions`: `clear_sessions(user, keep_current=True, force=True)`; `frappe.db.set_value("User", user, "last_password_reset_date", today())`; commit | `__Auth`; `tabUser.last_password_reset_date` = tanggal hari ini (zona System Settings), `modified`, `modified_by=Administrator` (set_value memperbarui `modified`); dengan logout: baris `tabSessions` user dihapus, satu `tabActivity Log` per sesi (`subject` `Administrator logged out: <strong>Force Logged out by the user</strong>`, `operation` Logout, `status` Success), field hash Redis `session` dibuang | [C] tabel berubah: `__Auth`, `tabActivity Log`, `tabSessions`, `tabUser` |
| `add-system-manager EMAIL [--first-name] [--last-name] [--password] [--send-welcome-email]` | Untuk setiap site: `frappe.new_doc("User")` `name=email, email, enabled=1, first_name=first_name or email, last_name, user_type="System User", send_welcome_email` lalu `insert()` (controller User penuh, sebagai Administrator); `add_roles(*roles)` dengan semua Role kecuali `AUTOMATIC_ROLES` (`Guest`, `All`, `Desk User`, `Administrator`) urut `frappe.get_all` (bawaan `creation desc`); `update_password` bila `--password`; commit. User sudah ada: `DuplicateEntryError` (traceback) [S] | [C] 11 tabel: `__Auth`, `tabUser` (username diturunkan dari first_name, `time_zone` dan `language` diisi), `tabHas Role` (26 role di fixture), `tabDocShare` (share ke diri sendiri) + `tabComment` `Shared`, `tabDefaultValue` (`time_zone`), `tabNotification Settings`, `tabNotification Type Preference`, `tabPermission Log`, `tabUser Social Login` (provider `frappe`), `tabVersion`; job `create_contact` di-enqueue | [C] |
| `set-config KEY VALUE [-g/--global] [-p/--parse]` | `-p`: `ast.literal_eval(value)`. `-g`: tulis `common_site_config.json` di cwd (`sites/`), tanpa butuh site. Selain itu untuk setiap site: `update_site_config(key, value, validate=False)`: kunci berkas `locks/site_config.lock` (global: kunci bench), baca JSON, nilai `"0"`/`"1"` -> int, `"false"`/`"true"` -> bool, `"None"` -> hapus kunci (tidak ada: no-op), selain itu string apa adanya (`"2"` tetap string); tulis `<f>.<pid>.tmp` dengan `json.dumps(indent=1, sort_keys=True)` tanpa newline akhir, `copymode`, `os.replace`; `clear_site_config_cache()` | Hanya berkas config | [C] contoh di 3.4 |
| `clear-cache` | Untuk setiap site: `frappe.clear_cache()` lalu `clear_website_cache()`. `clear_cache()` tanpa argumen: hapus semua kunci `<db>|*` kecuali yang cocok `persistent_cache_keys` (`changelog-*`, `insert_queue_for_*`, `recorder-*`, `global_search_queue`, `monitor-transactions`, `rate-limit-counter-*`, `rl:*`, `concurrency:*`, `pulse-client:*`), hapus kunci bersama `assets_json` (tanpa prefix site), `reset_metadata_version` (hash baru), kosongkan cache lokal, jalankan hook `clear_cache`, `client_cache.clear_cache()` | Redis saja; sesudahnya beberapa kunci terisi lagi oleh hook (meta beberapa DocType, `metadata_version`, `notification_config`, `db_tables`) | [C] 3.5 |
| `scheduler enable\|disable\|pause\|resume\|status [--site] [-f text\|json] [-v]` | `status`: `is_scheduler_inactive` (maintenance_mode, pause_scheduler, disable_scheduler, `enable_scheduler`) -> `Scheduler is enabled\|disabled for site <s>` atau `{"status": "...", "site": "..."}`; `pause`/`resume`: `update_site_config("pause_scheduler", state == "pause")` (bool `true`/`false`, kunci tetap ada sesudah resume); `enable`/`disable`: `toggle_scheduler` + commit (selalu menulis, juga bila nilainya sama). Keluaran `Scheduler is {state}d for site <s>` (`paused`, `resumed`, `enabled`, `disabled`) | `tabSingles` `enable_scheduler`/`modified`/`modified_by` atau berkas config | [C] |
| `enable-scheduler`, `disable-scheduler` (lama) | Untuk setiap site: `enable_scheduler()`/`disable_scheduler()` + commit, cetak `Enabled for <s>`/`Disabled for <s>` | `tabSingles` | [C] |
| `set-maintenance-mode on\|off [--site]` | `update_site_config("maintenance_mode", 1 if on else 0)` (int; kunci tetap ada sesudah `off`) | Berkas config | [C] |
| `drop-site SITE [--db-root-username/--mariadb-root-username/--root-login] [--db-root-password/...] [--archived-sites-path] [--no-backup] [--force]` | Tanpa `--no-backup`: `scheduled_backup(ignore_files=False, ignore_conf=True, force=True, verbose=True)` ke `private/backups` site itu (dengan berkas) + ringkasan; backup gagal tanpa `--force`: pesan `Error: The operation has stopped because backup of <site>'s database failed.` ... exit 1. Lalu `Dropping site database and user`, `drop_user_and_database`: `DROP DATABASE IF EXISTS`, `DROP USER IF EXISTS '<u>'@'%'`, `DROP USER IF EXISTS '<u>'@'<host root>'`; `Moving site to archive under <path>` (bawaan `<bench>/archived/sites`), `shutil.move` ke `<path>/<site>`, `<site>1`, `<site>2`, ... bila sudah ada | DB dan user MariaDB hilang, direktori site pindah (membawa backup terakhir) | [C] 8,3 detik |
| `version [-f plain\|table\|json\|legacy]` | Tanpa site; untuk setiap app di `apps.txt` terurut: `commit` = 7 karakter HEAD git source app (`""` bila bukan repo), `branch` = `get_app_branch` (`""`), `version` = `<branch>_version` hooks atau `__version__` | Tidak ada | [C] 3.6 |

### 2.4 Mode maintenance di HTTP (S-HTTP-05, pasangan `set-maintenance-mode`)

`app.py:init_request` (203-207) [C kecuali disebut]:

1. `conf.maintenance_mode` truthy dan `conf.get("allow_reads_during_maintenance", True)` truthy (**bawaan v16: kunci
   tidak ada = boleh baca**): `setup_read_only_mode()`: `frappe.flags.read_only = True`, lalu `connect_replica()` bila
   `conf.read_from_replica`, selain itu `frappe.db.begin(read_only=True)` (`START TRANSACTION READ ONLY`).
   - Baca jalan: `GET /api/method/ping` 200 `{"message":"pong"}`, `GET /api/resource/KT Simple` (token) 200.
   - Tulis: MariaDB 1792 -> `frappe.throw(..., InReadOnlyMode, title="In Read Only Mode")`: 503 JSON `{"exception":
     "frappe.exceptions.InReadOnlyMode: Site is running in read only mode for maintenance or site update, this action can
     not be performed right now. Please try again later.", "exc_type": "InReadOnlyMode", "exc": "[...]",
     "_server_messages": "[{... \"title\":\"In Read Only Mode\",\"indicator\":\"red\",\"raise_exception\":1,
     \"__frappe_exc_id\":...}]"}`.
   - `POST /api/method/login`: 503 `InReadOnlyMode` yang sama (menulis `tabSessions`).
   - Efek lain `flags.read_only` [S]: `delete_session` tidak menghapus, sesi tidak di-update (`sessions.py:466`),
     `bootinfo.read_only = True`, `log_error` memakai `deferred_insert`, `track_seen` dilewati, Notification
     Settings/Log tidak ditulis, dashboard tidak di-cache.
2. `allow_reads_during_maintenance` ada dan falsy (0, `false`, `null`): `raise SessionStopped("Session Stopped")`:
   API 503 `{"exc_type": "SessionStopped"}` [C]; halaman web: `handle_session_stopped` (`respond_as_web_page("Updating",
   "The system is being updated. Please refresh again after a few moments.", http_status_code=503)`) [S, G: halaman
   HTML tidak bisa dirender di container tanpa aset].

### 2.5 `/backups` dan Desk page "Download Backups" (S-HTTP-06)

`app.py` 136-137: path berawalan `/backups` (juga `/backupsx`) setelah `/api/` dan sebelum `/private/files/` ->
`download_backup(path)` [O]:

1. `frappe.only_for(("System Manager", "Administrator"))` gagal -> `werkzeug.exceptions.Forbidden` 403 HTML Werkzeug:
   `<title>403 Forbidden</title> <h1>Forbidden</h1> <p>You need to be logged in and have System Manager Role to be able to
   access backups.</p>` (Guest, `user_limited` token) [O].
2. `make_access_log(report_name="Backup")` -> `deferred_insert` (antrean Redis `insert_queue_for_Access Log`, tanpa
   tulisan DB). [S]
3. `filename = path.split("/backups/", 1)[1]`: `/backups` dan `/backupsx` -> `IndexError` -> 500 halaman `Error`
   "Server Error" (Administrator) [O]. Bug upstream yang terlihat.
4. `check_path_safety(private/backups, private/backups/<filename>)` dengan `realpath`: di luar -> `frappe.log_error(
   title="Attempted Unauthorized File Access", message="Blocked access to: <realpath>")` (**menulis Error Log ke DB**)
   lalu `frappe.throw("Invalid backup path", PermissionError)` -> 403 halaman `Error` "Not Permitted" (`/backups/../
   site_config.json` dan `/backups/%2e%2e/site_config.json`; nginx meneruskan URI mentah) [O].
5. `send_private_file(path)`: jalur `private/backups/<filename>`; nginx oracle mengirim `X-Use-X-Accel-Redirect`, jadi
   `X-Accel-Redirect: /protected/private/backups/<filename>` + `Cache-Control private,max-age=3600,...`, `Content-Type`
   dari `mimetypes.guess_type` (`.sql.gz` -> `application/sql`, `.tar` -> `application/x-tar`, `.json` ->
   `application/json`); nginx menyajikan berkas, atau halaman 404 nginx bila tidak ada (Administrator,
   `/backups/20990101_000000-x-database.sql.gz` -> 404 `nginx`) [O].

Method page (`desk/page/backups/backups.py`) [O kecuali disebut]:

- `get_backup_files` (System Manager): berkas `private/backups/*sql.gz` sebagai `["/backups/<nama>", "<Sun Dec 13
  22:28 2026>" (mtime, zona System Settings), <bool -enc>, "<x.yK>/<x.yM>"]`, urut **string waktu** turun (bukan
  waktu sebenarnya), dipotong `backup_limit` (oracle 3). Oracle: `{"message":[]}`; `user_limited`: 403
  `PermissionError`.
- `fetch_latest_backups(partial=False)` (`utils/backups.py`, System Manager): `get_recent_backup(older_than=720)` ->
  `{"database": null, "public": null, "private": null, "config": null}` di oracle; `user_limited` 403.
- `get_backup_encryption_key` (System Manager): **membangkitkan dan menulis `backup_encryption_key` ke
  `site_config.json` bila belum ada** (efek samping lewat GET). Tidak diuji di oracle (mengubah config). [S]
- `schedule_files_backup(user_email)`: enqueue `backup_files_and_notify_user` (antrean `long`) bila belum ada di
  `get_jobs`, `msgprint("Queued for backup. You will receive an email with the download link")`; job membuat backup
  dengan berkas lalu `frappe.sendmail` template `file_backup_notification`. [S]
- Job `hourly_maintenance` `delete_downloadable_backups`: kelompokkan berkas `private/backups` per awalan sebelum
  `-<site_slug>`, simpan `backup_limit` kelompok terbaru (`max st_ctime`), hapus sisanya. [S]

## 3. Contoh nyata

### 3.1 `bench backup` di oracle hidup (direktori sementara, sudah dihapus) [O]

Dijalankan 13 Des 2026 15:28:48-15:29:23 UTC dengan `oracle_lock_shared`, di container `backend`:
`bench --site oracle.localhost backup --with-files --backup-path /tmp/research-m5-cli --verbose` dan
`bench --site oracle.localhost backup --include "KT Simple,ToDo,Nonexistent DT" --backup-path /tmp/research-m5-cli/p
--compress --with-files --verbose`. Berkas db dan tar pertama disalin ke scratch riset untuk uji restore, lalu
`rm -rf /tmp/research-m5-cli` di container; `private/backups` oracle tetap kosong (diperiksa). Keluaran verbose
(password disamarkan):

```text
set -o pipefail; /usr/bin/mariadb-dump --user=_3e181f3821d6dfc2 --host=db --port=3306 --password=<SAMAR> \
  --single-transaction --quick --lock-tables=false _3e181f3821d6dfc2 | /usr/bin/gzip >> \
  /tmp/research-m5-cli/20261213_222848-oracle_localhost-database.sql.gz
...
Backing Up Tables: tabKT Simple, tabToDo
set -o pipefail; /usr/bin/mariadb-dump ... _3e181f3821d6dfc2 'tabKT Simple' tabToDo | /usr/bin/gzip >> \
  /tmp/research-m5-cli/p/20261213_222917-oracle_localhost-partial-database.sql.gz
Database: /tmp/research-m5-cli/p/20261213_222917-oracle_localhost-partial-database.sql.gz 3.2KiB
Public  : /tmp/research-m5-cli/p/20261213_222917-oracle_localhost-files.tgz               303.0B
```

`file`: `gzip compressed data, was "20261213_222848-oracle_localhost-database.sql", ... max compression` untuk db,
`POSIX tar archive (GNU)` untuk tar, `gzip compressed data, from Unix` untuk tgz. Biner container: `mariadb-dump from
11.8.6-MariaDB, client 10.19`; server MariaDB 11.8.9. `site_config_backup.json` identik byte demi byte dengan
`site_config.json`.

### 3.2 Backup oracle -> restore ke DB pribadi -> Karat [H]

Pipa upstream dari host (client `mariadb` 10.6.23 ke server 11.8.9; DB `karat_m5r6` di-drop/create dulu seperti
`setup_database`): `gzip -cd <db.sql.gz> | sed <sandbox> | sed <definer> | mariadb --user=karat_m5r6 --host=127.0.0.1
--port=3320 ... karat_m5r6`: rc 0, 45,3 detik, 337 tabel. `CHECKSUM TABLE` semua tabel dan skema
`information_schema` (TABLES/COLUMNS/STATISTICS, 7.325 baris) **identik** dengan DB oracle. Lalu Karat (`ede91dd`,
Redis `karat_m5r6|*` dikosongkan) di atas DB itu:

```text
POST /api/method/login {"usr":"Administrator","pwd":"admin"}
  -> {"message":"Logged In","home_page":"desk","full_name":"Administrator"}
GET /api/resource/KT Simple/kt-simple-seed-1 -> {"data":{"name":"kt-simple-seed-1",...,"title":"Alpha",...}}
GET /api/method/frappe.auth.get_logged_user (token ktlimitedkey001:<SAMAR>) -> {"message":"user_limited@example.com"}
```

Hash password dan `api_secret` terenkripsi Fernet terbaca karena `encryption_key` site Karat = milik oracle.

### 3.3 Backup bentuk Karat -> `bench restore` di container image oracle [C]

Simulasi `karat backup` dari DB `karat_m5r6` sesudah Karat menulis dokumen `KT Sub Hash` `iurmkj70qh` (judul
`research-m5-cli-1 dari Karat`): member 0 header Python `gzip` (versi `16.63.1`, `branch = N/A`), member 1
`mariadb-dump` host 10.6.23 (`--single-transaction --quick --lock-tables=false`, 0,63 detik; client 10.6.23 juga
menulis baris sandbox), tar `./karat.localhost/public/files` dan `./karat.localhost/private/files` dari cwd sites
Karat. Di container: `bench --verbose --site rt2.localhost restore /bk/<db> --with-public-files /bk/<files.tar>
--with-private-files /bk/<private-files.tar> --db-root-username root --db-root-password <SAMAR>` (40,9 detik):

```text
Created or updated user karat_m5r6_rt
Created database karat_m5r6_rt
Granted privileges to user karat_m5r6_rt and database karat_m5r6_rt
Starting database import...
Imported from database /bk/20261213_223337-karat_localhost-database.sql.gz
App frappe already installed
*** Scheduler is disabled ***
Site rt2.localhost has been restored with files
```

Sesudahnya `frappe.get_doc("KT Sub Hash", "iurmkj70qh")` terbaca, berkas `public/files/kt4-pixel.png` dan
`private/files/kt4-private.txt` ada, `check_password("Administrator", "admin")` lulus. Beda DB sumber vs hasil:
hanya `tabSingles` (System Settings `modified` = waktu restore). User MariaDB baru: `'karat_m5r6_rt'@'10.0.2.1'`.

Catatan harness: percobaan pertama ke `rt.localhost` gagal di langkah tar (`tar: public/files: Cannot utime:
Operation not permitted`, exit 2) karena direktori `public/files` dibuat host (uid berbeda dari `frappe` container),
DB sudah terganti dan salinan tar tertinggal di direktori site. Harness acceptance 5 tidak boleh membuat
`public/`/`private/` dari host (lihat 5.4).

### 3.4 Perintah admin di container [C]

```text
$ bench --site rt2.localhost set-config research_a 1          -> "research_a": 1
$ bench --site rt2.localhost set-config research_b true       -> "research_b": true
$ bench --site rt2.localhost set-config research_c 2          -> "research_c": "2"
$ bench --site rt2.localhost set-config -p research_d '{"x": [1, 2]}'  -> objek, indent 1
$ bench --site rt2.localhost set-config research_a None       -> kunci dihapus
$ bench --site rt2.localhost set-config -p research_g 1.5     -> 1.5
$ bench set-config -g research_glob 0                         -> common_site_config.json "research_glob": 0
$ bench --site rt2.localhost scheduler status                 -> Scheduler is disabled for site rt2.localhost
$ bench --site rt2.localhost scheduler enable                 -> Scheduler is enabled for site rt2.localhost
     tabSingles: enable_scheduler 1, modified 2026-12-13 22:38:36.323370, modified_by Administrator
$ bench --site rt2.localhost scheduler status -f json         -> {"status": "enabled", "site": "rt2.localhost"}
$ bench --site rt2.localhost scheduler pause                  -> Scheduler is paused for site ...; "pause_scheduler": true
$ bench --site rt2.localhost scheduler status --verbose       -> Scheduler is disabled for site rt2.localhost
$ bench --site rt2.localhost scheduler resume                 -> Scheduler is resumed ...; "pause_scheduler": false
$ bench --site rt2.localhost disable-scheduler                -> Disabled for rt2.localhost
$ bench --site rt2.localhost enable-scheduler                 -> Enabled for rt2.localhost
$ bench --site rt2.localhost scheduler disable -f json        -> {"status": "disabled", "site": "rt2.localhost"}
$ bench --site rt2.localhost set-maintenance-mode on          -> "maintenance_mode": 1 (off -> 0)
$ bench --site rt2.localhost set-admin-password <SAMAR> --logout-all-sessions
     __Auth $pbkdf2-sha256$29000$...; tabUser Administrator modified 2026-12-13 22:37:39.995938,
     last_password_reset_date 2026-12-13; 7 sesi Administrator dihapus, 7 Activity Log Logout
$ bench --site rt2.localhost add-system-manager research-m5-sm@example.com --first-name Riset --password <SAMAR>
     tabUser username riset, time_zone Asia/Jakarta, language en; 26 Has Role (KT User, Flow User, ..., System Manager)
$ bench drop-site rt2.localhost --db-root-password <SAMAR> --archived-sites-path .../sites/archived
     Taking backup of rt2.localhost / ... / Dropping site database and user / Moving site to archive under ...
```

Berkas config ditulis ulang (pemilik = penulis, mode disalin `copymode`), kunci terurut, indent 1, tanpa newline akhir.

### 3.5 `clear-cache` [C]

Redis sementara sebelum: 168 kunci (`karat_m5r6_rt|doctype_meta::*`, `bootinfo`, `defaults::*`, `changelog-research`,
`rl:research`, `assets_json` tanpa prefix, ...). Sesudah `bench --site rt2.localhost clear-cache`: tersisa
`changelog-research`, `rl:research`, `global_search_queue` (persisten) ditambah kunci yang diisi ulang hook
(`all_apps`, `app_hooks`, `db_tables`, `metadata_version`, `notification_config`, beberapa `doctype_meta::`,
`table_columns::`, `estimate_count::`); `assets_json` hilang. Restore (3.3) sebaliknya menghapus juga kunci persisten.

### 3.6 `version` [C]

```text
$ bench version            frappe 16.63.1  ()  /  karat_fixtures 0.0.1  ()
$ bench version -f legacy  frappe 16.63.1  /  karat_fixtures 0.0.1
$ bench version -f json    [{"commit": "", "app": "frappe", "branch": "", "version": "16.63.1"}, ...] (indent 4)
$ bench version -f table   +----------------+---------+--------+--------+ | App | Version | Branch | Commit | ...
```

### 3.7 Validasi restore [C]

| Berkas uji | Keluaran | Exit |
| --- | --- | --- |
| header `version = 16.99.0` | `Your site is currently on Frappe 16.63.1 and your backup is 16.99.0.` + `... Do you want to continue anyway? [y/N]: Aborted!` | 1 |
| header lama `Backup generated by Frappe 17.0.0 on branch version-17` | sama, `your backup is 17.0.0` | 1 |
| tanpa `__Auth` | ``Table `__Auth` not found in file.`` + `frappe.exceptions.InvalidDatabaseFile` | 1 |
| header partial | `Partial Backup file detected. ...` + ``Use `bench partial-restore` ...`` | 1 |
| berkas kosong | `/val/empty.sql is an empty file!` + `InvalidDatabaseFile` | 1 |
| tidak ada | `File /val/nope.sql.gz not found. Trying to check in alternative directories.` + `File ... not found.` | 1 |

### 3.8 Maintenance mode lewat WSGI in-process [C]

`werkzeug.test.Client(frappe.app.application)` di container (tanpa jaringan), site `rt3.localhost` hasil restore
backup oracle, `set-config maintenance_mode 1`: `GET /api/method/ping` 200, `GET /api/resource/KT Simple` (token
`user_limited`) 200, `POST /api/resource/KT Simple` 503 `InReadOnlyMode` (bentuk di 2.4), `POST /api/method/login`
503 `InReadOnlyMode`. Dengan `allow_reads_during_maintenance 0`: `POST` 503 `{"exc_type": "SessionStopped"}`.
Halaman HTML (`/login`) tidak terender di container tanpa `assets.json` (artefak harness, bukan perilaku).

### 3.9 `/backups` dan method page di oracle hidup [O]

| Request | Status | Isi |
| --- | --- | --- |
| Guest/`user_limited` `GET /backups/20990101_000000-x-database.sql.gz`, `/backups`, `/backups/../site_config.json` | 403 | Werkzeug `403 Forbidden` + pesan System Manager (2.5 butir 1) |
| Administrator `GET /backups/20990101_000000-x-database.sql.gz` | 404 | halaman 404 `nginx` (X-Accel ke berkas yang tidak ada) |
| Administrator `GET /backups`, `GET /backupsx` | 500 | halaman `Error` "Server Error" (`IndexError`) |
| Administrator `GET /backups/../site_config.json`, `/backups/%2e%2e/site_config.json` (`--path-as-is`) | 403 | halaman `Error` "Not Permitted" + **baris Error Log** |
| Administrator `frappe.desk.page.backups.backups.get_backup_files` | 200 | `{"message":[]}` |
| Administrator `frappe.utils.backups.fetch_latest_backups` | 200 | `{"message":{"database":null,"public":null,"private":null,"config":null}}` |
| `user_limited` kedua method | 403 | `{"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError",...}` |

**Insiden probe**: dua request penelusuran jalur Administrator membuat tiga Error Log
(`p0h3edj68j`, `p40hose6cq`, `p40hvcr2ec`, judul `Attempted Unauthorized File Access`, nama hash, tanpa counter atau
sequence) di DB oracle. Ketiganya dihapus dengan `DELETE ... WHERE name IN (...)` langsung (tanpa Comment/Deleted
Document); `CHECKSUM TABLE tabError Log` kembali sama dengan sebelum probe (0, tabel kosong). Perubahan lain di oracle
selama riset hanya akibat login Administrator (`tabSessions`, `tabActivity Log`, `tabUser`), sesinya di-logout di
akhir. Skenario difftest penelusuran jalur wajib `isolation: reset`.

## 4. Keadaan Karat sekarang

Nyata:

- `karat-cli` (`src/main.rs`, 362 baris) hanya `karat serve` (clap, `--bind`, `--sites`, `--assets`, `--apps`,
  `--db-max-connections`); tidak ada `lib.rs`, jadi logika CLI belum bisa diuji sebagai library.
- Blok bangunan yang bisa dipakai ulang:
  - config: `karat_core::config::site_config` (baca, default DB, env override) dan `karat_db::Sites` (TTL 60 detik);
    penulis config belum ada. `karat_core::json::as_json` = `json.dumps(indent=1, sort_keys=True, ensure_ascii)`.
  - auth: `karat_auth::user::update_password(ctx, user, hash)`, `password::hash_default`/`new_salt`,
    `session::clear_sessions(ctx, user, keep_current, force)` (menghormati `flags.read_only`), Activity Log logout.
  - cache: `SiteCache::get_keys`/`delete_pattern`/`delete`, bus invalidasi epoch (`CacheHub::bump_all`),
    `karat_meta::reset_metadata_version`, `clear_doctype_cache`.
  - versi: `karat_desk::boot::versions::parse_version` (`__version__` dari `var/apps/<app>/__init__.py`, 16.63.1).
  - error: `FrappeError::from_db_error` sudah memetakan MariaDB 1792 ke `InReadOnlyMode` (judul, indikator, 503)
    walau Karat belum pernah membuka transaksi baca-saja; `Ctx.flags.read_only` sudah ada dan dihormati
    `delete_session_hash`, update sesi, dan `get_session_data`.
  - berkas: `karat_http::files::send_private_file` (X-Accel `/protected/...`, `FORCE_DOWNLOAD_EXTENSIONS`,
    `Cache-Control` privat) dan emulasi nginx `try_files`.
  - `flate2` (zlib-rs) sudah ada di workspace (dependency `karat-doc`).
- Harness: `scripts/roundtrip.sh` sudah punya pola container sekali pakai image oracle + Redis sementara (H10).

Stub dan salah:

| ID | Keadaan | Catatan |
| --- | --- | --- |
| S-HTTP-05 | `maintenance_mode` truthy: semua request 503 `SessionStopped` | **Salah untuk bawaan v16**: tanpa `allow_reads_during_maintenance`, oracle masuk mode baca-saja (baca 200, tulis 503 `InReadOnlyMode`) [C]. Karat hanya benar untuk `allow_reads_during_maintenance` falsy |
| S-HTTP-06 | `/backups*` dan `GET /.well-known/*` D-4 | `/backups*` M5 (FR-CLI-9), `.well-known` M7 |
| S-HTTP-02 | `frappe.desk.page.backups.backups.*`, `frappe.utils.backups.fetch_latest_backups`/`get_backup_encryption_key` jatuh ke method D-4 (501) | Page `backups` terbuka di Desk Administrator dan langsung memanggil `get_backup_files` |
| (jobs.md tabel SJT) | `delete_downloadable_backups` Unported, "diputuskan riset backup" | Usul: Ported M5 (5.1 C9) |
| (tidak ada baris) | `karat backup/restore/partial-restore/drop-site/set-config/clear-cache/set-admin-password/add-system-manager/scheduler/set-maintenance-mode/version` belum ada | FR-CLI-9/10 |

`Tx` (`karat-core/src/tx.rs`) belum bisa `START TRANSACTION READ ONLY`. Tidak ada uji CLI kotak hitam.

Respons Karat pribadi sekarang [H]: `frappe.desk.desk_page.getpage?name=backups` sudah nyata (sama dengan oracle:
`docs[0].name = backups`, `script` 2.582 karakter); `get_backup_files` dan `fetch_latest_backups` 501
`NotImplementedError: Karat M1: method ...`; `GET /backups/x.sql.gz` dan `GET /backups` 501 HTML Werkzeug
`Karat M1: route /backups...` (oracle: 403/404/500 menurut user, 3.9). Jadi page "Download Backups" Administrator di
Karat terbuka lalu gagal di `on_page_show`.

## 5. Kebutuhan M5

### 5.1 Wajib nyata

| ID | Isi | Acuan |
| --- | --- | --- |
| C1 | Kerangka CLI: `karat-cli` jadi lib + bin; opsi global `--site <s\|all>` (resolusi `get_sites`: `all`, nama, env `FRAPPE_SITE`, `default_site`; `currentsite.txt` hanya peringatan), `--sites DIR` (`KARAT_SITES`), `--apps` (versi app), `--verbose`, `--force`; pesan `SiteNotSpecifiedError`/`IncorrectSitePath` sebagai galat pemakaian (exit 2); `SiteRunner`: buka site lewat `karat_db::Sites`, bangun `Ctx` latar (user Administrator, `RequestHead` sintetis, jam sistem, System Settings) dengan komposisi registri yang sama dengan `karat serve` (controller, hook, jembatan auth/perm), commit/rollback per site. Dipakai bersama `karat worker`/`karat schedule`/`karat dev` (jobs W9, FR-CLI-5) | FR-CLI-9/10 `SPEC.md:396-397`, FR-CLI-5 `:392` |
| C2 | `karat backup`: semua opsi bench (2.1), nama berkas zona System Settings, `delete_temp_backups`, header member gzip pertama (versi frappe dari `var/apps`, `branch = N/A`), dump lewat biner `mariadb-dump`/`mysqldump` (argumen sama, password lewat `--defaults-extra-file` 0600, bukan argv; `--verbose` mencetak bentuk upstream dengan `**********`), dikompres sebagai member kedua (flate2), salinan config, tar lewat biner `tar` dari cwd sites (`./<site>/<folder>/files`, `--compress` = gzip), enkripsi `gpg` (+ penulisan `backup_encryption_key`), rollback per langkah, ringkasan dan pesan persis, exit code | FR-CLI-9 `SPEC.md:396`, acceptance 5 `:562` |
| C3 | `karat restore`: opsi bench (2.2; `--db-name` dan `--admin-password` diterima dan diabaikan seperti upstream; `--install-app` D-4 M6), resolusi jalur alternatif, deteksi enkripsi (paket OpenPGP, atau `file`), dekripsi `gpg`, `is_partial`, `is_downgrade` (semver), `validate_database_sql`, kunci `locks/site_restore.lock`, `_is_scheduler_enabled` sebelum drop, koneksi root (`--db-root-*`, `root_login`/`mariadb_root_login`/`root_password`/`mariadb_root_password`, prompt TTY), `setup_database` (host = host `select user()`), impor (dekode gzip **multi-member**, buang baris sandbox dan `DEFINER`, alirkan ke biner `mariadb`), cek `tabDefaultValue`, `CREATE TABLE IF NOT EXISTS` empat tabel bantu, `remove_missing_apps`, `frappe` wajib sudah di `installed_apps` (selain itu D-4 M6), `toggle_scheduler` + commit, hapus semua kunci Redis `<db>\|*` + siarkan invalidasi ke proses lain, ekstraksi tar `--strip 2`, pesan persis | FR-CLI-9, acceptance 5 |
| C4 | `karat partial-restore` (2.2 paragraf akhir) | FR-CLI-9 ("restore") |
| C5 | Perintah admin 2.3: `set-admin-password` (+ `--logout-all-sessions`, prompt TTY), `add-system-manager` (memakai controller User topik users W1/W5/W9/W17), `set-config` (`-g`, `-p` subset `ast.literal_eval`, koersi nilai, kunci berkas, tulis atomik format `as_json`), `clear-cache`, `scheduler enable/disable/pause/resume/status` + `enable-scheduler`/`disable-scheduler` (pemilik permukaan CLI: topik ini; semantik scheduler: jobs W4/W9), `set-maintenance-mode`, `drop-site`, `version` (empat format; app dari registri Karat + `__version__` `var/apps`; `branch`/`commit` `""` seperti oracle) | FR-CLI-10 `SPEC.md:397` |
| C6 | Mode baca-saja maintenance (S-HTTP-05): `allow_reads_during_maintenance` bawaan True; `Tx` membuka `START TRANSACTION READ ONLY` bila `flags.read_only`; tulisan -> 1792 -> `InReadOnlyMode` (sudah ada); efek `flags.read_only` lain (boot `read_only`, `log_error` ditunda, `track_seen`, Notification Settings/Log, sesi); `read_from_replica` diabaikan (pakai primer baca-saja; usul DEV kecil) | S-HTTP-05 "Dihapus di" M5 FR-CLI-10 |
| C7 | `/backups*` (S-HTTP-06 bagian backups): 2.5 butir 1-5 termasuk 500 `IndexError`, Error Log penelusuran jalur, X-Accel `private/backups` | S-HTTP-06, FR-CLI-9 |
| C8 | Method page backups: `get_backup_files`, `fetch_latest_backups`, `get_backup_encryption_key`; `schedule_files_backup` (enqueue nyata, email M6 lewat stub) | S-HTTP-02, Desk page `backups` |
| C9 | Job `delete_downloadable_backups` (hourly_maintenance) Ported di registri job | jobs.md tabel SJT, FR-JOB-3 `SPEC.md:369` |
| C10 | Uji acceptance 5 dua arah otomatis (`scripts/acceptance5.sh`, 7.4) di CI | acceptance 5 `SPEC.md:562`, DoD |

### 5.2 Boleh ditunda (D-4 berjangkar)

| Hal | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| Restore backup yang `installed_apps`-nya tanpa `frappe` (install app dari nol) dan `--install-app` | M6 | FR-CLI-2 `SPEC.md:389`, FR-CLI-8 `:395` | Butuh sinkron DocType JSON dan `install_app`; backup Frappe nyata selalu memuat frappe |
| Email `backup_files_and_notify_user` (`frappe.sendmail`) | M6 | FR-JOB-4 email `SPEC.md:370` | Email Queue M6; backup berkasnya tetap dibuat |
| Migrate sesudah restore backup versi lama | M6 | FR-CLI-3 `SPEC.md:390`, FR-CLI-12 `:399` | Upstream juga tidak migrate otomatis; Karat cukup memperingatkan bila versi header beda |
| Postgres (`--table=public."..."`, `pg_dump`) dan SQLite (`--for-mariadb`, `sqlite3`) | M7 / tidak | `SPEC.md` M7 Postgres; D3 `SPEC.md:28` | D3: MariaDB saja. `--for-mariadb` di site MariaDB cukup pesan `Site already uses MariaDB; ignoring --for-mariadb.` |
| `convert_archive_content` (ROW_FORMAT=COMPRESSED untuk MariaDB 10.6.0-10.6.5) | tidak perlu | D3 `SPEC.md:28` | Server 11.8+ tidak pernah memicunya |
| Perintah bench lain (`add-user`, `set-password`, `disable-user`, `destroy-all-sessions`, `show-config`, `trim-*`, `clear-log-table`, `use`) | M6 | `SPEC.md:416`, `:566` | Bukan daftar FR-CLI-10; `set-password` boleh ikut murah karena fungsi sama dengan `set-admin-password` |

### 5.3 Baris stub

- **S-HTTP-05**: dihapus di M5 (C6). Bila `read_from_replica` dibiarkan tidak didukung sebagai D-4, baris baru sempit
  berjangkar M7; usul lebih murah: perlakukan sebagai primer baca-saja (DEV, tidak terlihat dari HTTP).
- **S-HTTP-06**: dipecah: bagian `/backups*` dihapus M5 (C7); bagian `GET /.well-known/*` tetap baris sendiri ber-
  "Dihapus di" M7 (`SPEC.md:81`).
- **S-HTTP-02**: method backups keluar dari daftar method D-4 (C8).
- Baris baru (usul): **S-CLI-01** restore/`--install-app` yang butuh `install_app` (D-4, M6 `SPEC.md:389`, `:395`);
  **S-CLI-02** email notifikasi backup berkas (D-4, M6 `SPEC.md:370`); keduanya kelas D-4 fail-closed dengan pesan
  `NotImplementedError` yang jelas di CLI.

### 5.4 Kebutuhan fixture v5 dan harness

Fixture v5: **tidak ada yang wajib**. Opsi (tidak diusulkan): satu set berkas backup tiruan di `private/backups`
oracle untuk difftest jalur sukses `/backups/<berkas>` dan `get_backup_files` tidak kosong. Bahayanya: setiap
`bench backup` di oracle hidup memanggil `delete_temp_backups()` yang menghapus berkas di `private/backups` yang
`ctime`-nya > 23 jam, jadi fixture itu akan hilang diam-diam. Jalur sukses cukup diuji di Karat (uji integrasi) dan
di acceptance 5.

Harness:

1. **Sandbox oracle** (`scripts/oracle-sandbox.sh`, faktor bersama `scripts/roundtrip.sh`): container sekali pakai
   image oracle + Redis sementara (port 16380-16399), direktori sites sementara berisi `apps.txt`,
   `common_site_config.json` (DB 127.0.0.1:3320, Redis sementara) dan hanya `site_config.json` per site; **jangan**
   membuat `public/`/`private/` dari host (3.3); container mengakhiri dengan `chmod -R a+rwX` supaya host bisa
   membersihkan; berhenti sendiri lewat berkas penjaga (container `--rm`). Pembersihan wajib: `DROP DATABASE` dan
   `DROP USER '<db>'@'<host gateway>'` (dibuat `setup_database`, mis. `10.0.2.1`) selain `@'%'`.
2. **Kredensial root DB** untuk `karat restore`/`drop-site` di CI: dari `ORACLE_DB_ROOT_PASSWORD` lewat
   `--db-root-password` atau `root_password` di `common_site_config.json` salinan uji (bukan config oracle).
3. **Isolasi**: restore dan drop-site hanya ke DB uji baru (`karat_a5_*`), tidak pernah ke `karat_difftest`,
   `karat_dev`, DB pristine, atau DB oracle; `karat backup` di uji selalu `--backup-path` sementara (bukan
   `private/backups` site difftest, karena `get_backup_files` dibandingkan dengan oracle yang kosong).
4. **Multi-proses**: `clear-cache` dan restore menyiarkan invalidasi; uji dua proses `karat serve` + CLI memeriksa L1
   proses lain terbuang (pola H9).
5. **Biaya**: impor ±45 detik per arah; acceptance 5 penuh ±3 menit. Jalankan di tahap `difftest ‖ e2e-karat` sebagai
   sub-langkah paralel (DB berbeda) atau tahap baru; anggaran CI 45 menit.
6. **E2E admin**: tidak wajib untuk acceptance 5 (CLI). Opsional `@M5`: page `/desk/backups` Administrator (daftar
   kosong) di oracle dan Karat.

## 6. Jebakan, kasus tepi, bug upstream

1. **Gzip multi-member**: berkas db = dua member (header + dump). `flate2::read::GzDecoder` berhenti di member pertama
   (hanya 101 byte header); wajib `MultiGzDecoder` untuk restore, validasi `__Auth`, dan header 256 byte (header
   bisa menyeberang member). [O]
2. `get_db_dump_header` membaca 256 byte lalu `.decode()`: karakter UTF-8 terpotong di byte 256 membuat
   `UnicodeDecodeError` (upstream crash, praktis tidak terjadi karena baris awal ASCII). Karat: dekode lossy cukup.
3. Validasi `__Auth` = substring di mana saja (komentar pun lolos). Tiru.
4. **Versi header** harus versi frappe yang dipatok (`16.63.1` dari `var/apps`), bukan versi crate Karat: `bench
   restore` oracle meminta konfirmasi (dan gagal tanpa TTY) bila versi backup lebih baru. [C]
5. **Restore menulis ulang `enable_scheduler`** dari site target sebelum restore (site baru: 0) dan `modified` System
   Settings. Uji kesetaraan isi DB wajib mengecualikan `tabSingles` (atau tiga baris itu). [C]
6. Restore menghapus **semua** kunci Redis site termasuk persisten (antrean deferred insert, rate limit); clear-cache
   tidak. [C]
7. `--admin-password` dan `--db-name` restore diterima tetapi tidak berpengaruh. Tiru (diam), catat di bantuan.
8. `/backups` dan `/backupsx` -> 500 untuk System Manager (`IndexError`). Bug terlihat: tiru.
9. Penelusuran jalur `/backups/..` menulis Error Log ke DB lalu 403. Tiru; skenario `isolation: reset`.
10. `get_backup_encryption_key` menulis `site_config.json` dari request (bisa GET). Tiru (System Manager saja).
11. `/backups/<ts>-site_config_backup.json` bisa diunduh System Manager: memuat `db_password` dan `encryption_key`.
    Ini fitur upstream (backup penuh DB juga terbuka untuk System Manager), bukan bug jelas: usul **tiru**, catat di
    laporan M5 sebagai catatan keamanan; bila user ingin fail-safe, kandidat DEV dengan preseden DEV-25/42/45/46.
12. Password DB di argv `mariadb-dump`/`mariadb` (upstream terlihat di `ps`). Karat memakai `--defaults-extra-file`
    sementara 0600 (NFR-1); tidak terlihat dari HTTP, keluaran `--verbose` tetap bentuk upstream bertopeng. Catat
    sebagai DEV CLI kecil.
13. `delete_if_step_fails` mendaftarkan `lambda: os.remove(path)` dalam loop (late binding): untuk langkah berkas,
    kedua callback menghapus berkas private, lalu `FileNotFoundError` saat rollback. Hanya terlihat pada kegagalan
    sesudah langkah berkas sukses (praktis tidak ada). Karat menghapus tiap berkas sekali (perilaku yang dimaksud);
    tidak terlihat dari HTTP/DB, tanpa DEV.
14. `delete_temp_backups` menghapus berkas apa pun (bukan hanya backup) di `private/backups` yang lebih tua dari
    23 jam (`keep_backups_for_hours`), dihitung dari `ctime`. Tiru.
15. `get_backup_files` mengurutkan menurut string waktu `"%a %b %d %H:%M %Y"` (abjad hari), bukan waktu. Tiru.
16. Nama berkas memakai zona System Settings, `get_recent_backup` mem-parse-nya sebagai UTC (`timegm`); hanya
    memengaruhi pemilihan "terbaru" lintas zona. Tiru.
17. `set-config`: `"1"`/`"0"` jadi int tetapi `"2"` tetap string; `"None"` menghapus; `-p` = `ast.literal_eval`
    (subset: angka, string, `True/False/None`, list, tuple, dict, set). Tulis atomik dengan berkas sementara
    `<f>.<pid>.tmp`. [C]
18. `pause_scheduler: false` dan `maintenance_mode: 0` tetap tertulis sesudah resume/off. [C]
19. `scheduler enable` selalu menulis `tabSingles` (juga bila sudah aktif). [C]
20. `get_command` hanya meneruskan `--host`/`--port` bila keduanya ada; config Karat selalu mengisi bawaan
    (`127.0.0.1`, 3306), jadi setara untuk site Karat. Socket didahulukan.
21. `bench restore` membuat user MariaDB `'<db_user>'@'<host select user()>'` (bukan `%`), user lama `%` dibiarkan.
    Di server bersama ini host = gateway docker `10.0.2.1`. `drop-site` menghapus `@'%'` dan `@<host>`.
22. Ekstraksi tar memakai GNU tar (menolak `..` dan jalur absolut). Bila Karat memakai crate `tar`, wajib
    `unpack_in` dengan pemeriksaan setara; usul tetap biner `tar` (parity, tanpa crate baru).
23. Impor lambat (DDL + fsync per tabel). Jangan memasukkan restore ke jalur panas CI lebih dari dua kali.
24. `restore` saat `karat serve` hidup: pool memegang koneksi ke DB yang di-drop; `DROP DATABASE` menunggu kunci
    metadata transaksi terbuka. Upstream tidak mencegah; Karat menyarankan `set-maintenance-mode on` dulu, dan
    menyiarkan invalidasi supaya L1 proses lain dibuang.
25. Mode maintenance bawaan v16 adalah baca-saja, bukan `SessionStopped` (S-HTTP-05 saat ini salah). `login` juga
    gagal 503 dalam mode baca-saja. [C]

## 7. Usulan desain Rust dan daftar uji

### 7.1 Struktur

```text
crates/karat-cli/
  src/main.rs          parse clap, init tracing, panggil lib
  src/lib.rs           Cli, Command, GlobalOpts (--site, --sites, --apps, --verbose, --force)
  src/sites.rs         get_sites (all/nama/FRAPPE_SITE/default_site), SiteRunner (Ctx latar, commit/rollback)
  src/mariadb.rs       resolve biner (mariadb-dump|mysqldump, mariadb|mysql), defaults-extra-file 0600,
                       argumen get_command, tampilan verbose bertopeng, root connection (sqlx) untuk setup_database
  src/backup/mod.rs    BackupGenerator: tabel include/exclude, nama berkas, header, take_dump, copy_site_config,
                       backup_files (tar), encryption (gpg), delete_temp_backups, summary, rollback
  src/backup/header.rs format/parse header (configparser subset), is_partial, versi (semver subset)
  src/restore.rs       _restore, restore_backup, partial_restore, validate, setup_database, import (MultiGzDecoder
                       -> filter baris -> stdin mariadb), extract_files, toggle_scheduler, clear redis + invalidasi
  src/admin/*.rs       set_admin_password, add_system_manager, set_config (+ literal_eval), clear_cache,
                       scheduler, maintenance, drop_site, version
crates/karat-core/src/config.rs   + update_site_config (kunci berkas locks/site_config.lock, koersi nilai, tulis atomik
                                    `as_json`, `<f>.<pid>.tmp`, copymode)
crates/karat-core/src/tx.rs       + begin read-only (START TRANSACTION READ ONLY) bila flags.read_only
crates/karat-http/src/pipeline.rs + setup_read_only_mode (allow_reads_during_maintenance bawaan True), /backups
crates/karat-desk/src/backups.rs  get_backup_files, fetch_latest_backups, get_backup_encryption_key,
                                  schedule_files_backup; job delete_downloadable_backups (registri karat-jobs)
crates/karat-db/src/cache         + clear_site_cache(persistent patterns) dipakai clear-cache, restore (semua)
```

Keputusan desain yang diusulkan (untuk `docs/m5/plan.md`):

- **D-CLI-1** Backup/restore memanggil biner client MariaDB (`mariadb-dump`, `mariadb`), `tar`, dan `gpg` seperti
  bench, bukan dump/impor SQL sendiri. Alasan: format dump identik dengan bench (acceptance 5 dua arah terbukti
  [H]/[C] dengan client host 10.6.23 ke server 11.8.9), FR-CLI-13 `db-console` juga butuh client, dump Rust sendiri
  berisiko di escape biner/JSON/float, sequence, view, trigger, dan `DELIMITER`. Tidak ada crate baru: `flate2` sudah
  ada (tambah entri pemakai `karat-cli` di `docs/deps.md`); biner eksternal didokumentasikan di `docs/deps.md` bagian
  baru "Biner eksternal" dan diperiksa `karat doctor` (M6). Pesan `<bin> not found in PATH! This is required to take a
  backup.` (`ExecutableNotFound`) seperti upstream.
- **D-CLI-2** Header ditulis Rust (member gzip pertama), dump dialirkan dari stdout `mariadb-dump` ke `GzEncoder`
  sebagai member kedua (byte header gzip berbeda dari Python/gzip CLI, tidak terlihat oleh pembaca gzip). Pembaca
  selalu `MultiGzDecoder`.
- **D-CLI-3** Filter impor = dua `sed` upstream sebagai filter baris Rust (regex `^.*/\*M?!999999\\- enable the sandbox
  mode \*/.*$` dan `/\*![0-9]* DEFINER=[^ ]* SQL SECURITY DEFINER \*/`; `sed /.../d` menghapus baris yang memuatnya).
- **D-CLI-4** Prompt password tanpa echo: crate `rpassword` (MIT/Apache-2.0, entri `docs/deps.md`) atau, bila
  dependency ditolak, `set-admin-password` tanpa argumen di TTY ditolak dengan pesan (DEV kecil). Usul: `rpassword`.
- **D-CLI-5** `karat version` = keluaran bench (app `frappe` dan app terdaftar dengan `__version__` `var/apps`,
  `branch`/`commit` kosong); versi binary Karat lewat `karat --version` (clap) supaya `version` tetap identik.
- **D-CLI-6** Acceptance 5 "restore ke oracle" dijalankan di **container sekali pakai dari image oracle** (Frappe
  asli, tag dan app sama), bukan ke oracle hidup: tanpa jendela eksklusif, tanpa `restore_oracle`, deterministik.
  Alternatif (restore ke DB oracle hidup di jendela gerbang lalu `restore_oracle`) menambah ±2-3 menit jendela
  eksklusif per run dan risiko oracle rusak; usul hanya dipakai sekali di gladi gerbang M5 sebagai bukti tambahan
  [G].

### 7.2 Skenario difftest (oracle vs Karat)

| Berkas | Isi | Isolation |
| --- | --- | --- |
| `scenarios/read/backups/route_forbidden.yaml` | Guest dan `user_limited` (token): `GET /backups/<x>`, `/backups`, `/backups/../site_config.json` -> 403 Werkzeug | shared |
| `scenarios/read/backups/route_admin_missing.yaml` | Administrator `GET /backups/20990101_000000-x-database.sql.gz` -> 404 nginx (Access Log hanya antrean Redis) | shared |
| `scenarios/read/backups/route_admin_indexerror.yaml` | Administrator `GET /backups`, `/backupsx` -> 500 halaman Error | shared |
| `scenarios/write/backups/route_traversal.yaml` | Administrator `/backups/../site_config.json` dan `%2e%2e` -> 403 "Not Permitted" + `db_check` `tabError Log` (`method`; `error` dinormalkan jalur absolut site) | reset |
| `scenarios/desk/backups/page_admin.yaml` | `get_backup_files` -> `{"message":[]}`, `fetch_latest_backups` -> null semua, `fetch_latest_backups?partial=1` | shared |
| `scenarios/desk/backups/page_limited.yaml` | dua method di atas sebagai `user_limited` -> 403 `PermissionError` | shared |
| `scenarios/desk/backups/page_load.yaml` | `frappe.desk.desk_page.getpage?name=backups` Administrator (page JS/HTML dari app) | shared |

Tidak bisa di oracle hidup (config, DDL, user baru): maintenance mode, `get_backup_encryption_key`,
`schedule_files_backup`, semua perintah CLI. Diuji di Karat dengan golden dari [C] (3.4, 3.5, 3.7, 3.8) dan di
acceptance 5.

### 7.3 Uji Karat (unit dan integrasi)

Unit (`cargo nextest`, tanpa DB):

- nama berkas (partial, `-enc`, `tgz`, slug titik ke garis bawah, zona waktu), `_get_tables` (DocType hilang dibuang);
- header: format persis (baris `-- ` akhir, partial, `--old-backup-metadata`), parse versi format baru dan lama,
  `is_partial` dalam 256 byte, perbandingan semver (16.63.1 vs 16.99.0, 17.0.0, prarilis);
- `MultiGzDecoder` atas berkas oracle nyata (golden kecil buatan Python `gzip` + gzip CLI);
- filter baris sandbox/DEFINER (termasuk `/*!50013 DEFINER=`...` SQL SECURITY DEFINER */`);
- `get_file_size` (`347.0B`, `346.3KiB`, `10.0KiB`) dan tata letak ringkasan;
- `set-config`: koersi (`"0"`, `"1"`, `"2"`, `"true"`, `"false"`, `"None"`), `literal_eval` (dict, list, tuple,
  float, `True`, string berkutip, galat), format tulis = golden [C];
- pola `persistent_cache_keys` (glob Redis), `get_sites` (`all`, env, default, symlink dilewati), `move` (akhiran
  angka), deteksi paket OpenPGP;
- `allow_reads_during_maintenance` (tidak ada -> baca-saja; 0/null/false -> SessionStopped).

Integrasi (`crates/karat-cli/tests/`, biner `env!("CARGO_BIN_EXE_karat")`, DB pribadi dari `KARAT_TEST_SITES`):

- `backup_restore.rs`: backup DB uji -> restore ke DB kedua -> `CHECKSUM TABLE` sama kecuali `tabSingles`; berkas
  tar `./<site>/...`; `--include` partial lalu `partial-restore`; restore menolak partial/kosong/tanpa `__Auth`/versi
  lebih baru (pesan dan exit [C] 3.7); `--force`; enkripsi (`encrypt_backup` 1 di DB uji, `gpg` host) bolak-balik.
- `admin.rs`: `set-admin-password` (`__Auth` hash baru terverifikasi, `last_password_reset_date`, sesi + Activity
  Log dengan `--logout-all-sessions`), `scheduler *` (baris `tabSingles` dan teks/JSON keluaran), `set-config`,
  `set-maintenance-mode`, `clear-cache` (kunci persisten tersisa, `metadata_version` berubah, epoch proses lain naik),
  `version` (empat format = golden [C]), `drop-site` (DB dan user hilang, direktori pindah), `add-system-manager`
  (bergantung users W1; 11 tabel [C]).
- `maintenance.rs` (karat-http): GET 200, POST 503 `InReadOnlyMode` (body golden 3.8), login 503, `SessionStopped`
  bila `allow_reads_during_maintenance` 0.

### 7.4 Acceptance 5 (`scripts/acceptance5.sh`, dipanggil `scripts/ci.sh full`)

1. Siapkan DB `karat_a5_src` dari snapshot (`ensure_pristine_db` + salin) dan sandbox oracle (5.4) dengan site
   `a5o.localhost` menunjuk DB itu.
2. **Oracle -> Karat**: `bench --site a5o.localhost backup --with-files --backup-path /work/obk` di sandbox (backup
   buatan Frappe asli); `karat --site karat.localhost --sites <dir uji> restore <db> --with-public-files
   <files.tar> --with-private-files <private-files.tar> --db-root-password ...` ke DB `karat_a5_k`; periksa
   `CHECKSUM TABLE` `karat_a5_src` = `karat_a5_k` kecuali `tabSingles`; nyalakan `karat serve` (port uji) dan
   periksa login Administrator, dokumen seed (`kt-simple-seed-1`), token `user_limited`, unduh
   `/private/files/kt4-private.txt` (sha256 = `fixtures/files-v4.sha256`).
3. Karat menulis (insert dokumen ber-nama hash, unggah berkas), lalu `karat backup --with-files --backup-path <tmp>`.
4. **Karat -> oracle**: di sandbox, `bench --site a5k.localhost restore <karat db> --with-public-files ...
   --with-private-files ... --db-root-username root --db-root-password ...` ke DB `karat_a5_o`; `get_doc` dokumen
   yang ditulis Karat dan semua dokumen tabel yang berubah (skrip `rt_check.py` roundtrip), berkas unggahan ada;
   `CHECKSUM TABLE` `karat_a5_k` = `karat_a5_o` kecuali `tabSingles`.
5. Bersihkan: DB `karat_a5_*`, user `karat_a5_*@%`/`@<gateway>`, Redis `<db>|*`, direktori kerja.

Perkiraan ±3 menit (2 impor ±45 detik, salin pristine ±30 detik, sisanya detik). E2E Playwright tidak diperlukan.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi (baris) | Uji (baris) | Skenario |
| --- | --- | --- | --- |
| C1 kerangka CLI + SiteRunner (bersama jobs W9) | 350 | 200 | - |
| C2 backup (+ enkripsi, tar, mariadb) | 750 | 450 | - |
| C3/C4 restore + partial-restore | 650 | 450 | - |
| C5 admin (set-config + literal_eval 250, clear-cache 120, scheduler 120, set-admin-password 80, add-system-manager 80, drop-site 150, version 100, maintenance 40) | 950 | 600 | - |
| C6 mode baca-saja (Tx, pipeline, efek flags) | 300 | 250 | - |
| C7/C8/C9 `/backups`, method page, job | 350 | 250 | 7 |
| C10 acceptance 5 + sandbox oracle (shell) | 350 | - | - |
| **Total** | **±3.700** | **±2.200** | **7** |

Urutan kerja (bergantung topik lain di kurung):

1. C1 kerangka + `version` + `set-config` (writer config di karat-core) + `set-maintenance-mode` CLI. Koordinasi
   bentuk `SiteRunner` dengan jobs W9 sebelum keduanya menulis kode.
2. C2 backup tanpa enkripsi, C3 restore, lalu C10 acceptance 5 sebagai gerbang kelayakan awal (dua arah sudah
   terbukti secara manual di riset ini; otomatisasinya membuka risiko waktu CI lebih dini).
3. C6 mode baca-saja (S-HTTP-05) dan uji maintenance.
4. C5 `clear-cache`, `scheduler *` (dengan jobs W4/W9), `set-admin-password`, `drop-site`; C4 partial-restore;
   enkripsi `gpg`.
5. C7/C8 `/backups` dan method page + skenario; C9 job sesudah registri job (jobs W4).
6. C5 `add-system-manager` sesudah controller User (users W1/W5/W9/W17).

Pertanyaan untuk user/orchestrator (default bila tidak dijawab):

1. Biner eksternal `mariadb`/`mariadb-dump`/`tar`/`gpg` sebagai prasyarat runtime `karat backup/restore` (default:
   ya, D-CLI-1).
2. Acceptance 5 "restore ke oracle" lewat container sekali pakai image oracle (default: ya, D-CLI-6; restore ke
   oracle hidup hanya opsional di gladi gerbang).
3. Crate `rpassword` untuk prompt password (default: ya, D-CLI-4).
4. Unduhan `site_config_backup.json` lewat `/backups` oleh System Manager ditiru (default: tiru, catatan keamanan di
   laporan; 6 butir 11).
5. Q2 (pilot) tetap default SPEC (`SPEC.md:705`): tidak ada pilot, uji memakai DocType fixture generik.
