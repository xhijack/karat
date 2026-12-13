# Riset M5: acceptance, registri stub, fixture v5, harness, carry-over M4

Status dokumen: riset selesai 13 Des 2026 (topik ACCEPTANCE M5, DB pribadi `karat_m5r7`, port 18797). Bahan untuk
`docs/m5/plan.md`. Tidak mengubah file lain di repo.

Penanda verifikasi:

- **[O]** oracle hidup (`oracle.localhost:8020`), hanya baca. Riset ini **tidak menulis apa pun** ke oracle hidup:
  semua alur tulis acceptance diverifikasi di oracle efemeral.
- **[OE]** oracle efemeral: Frappe asli dari image oracle yang sama (`karat-oracle:v16.63.1`, `a5e0c81e96d6`), container
  sementara `--network host` terhadap DB pribadi `karat_m5r7_oe` (dipulihkan dari `fixtures/snapshot.sql.gz` v4), Redis
  sementara, `bench --site oe.localhost serve`, aset Desk dari `var/assets` (bind-mount baca saja). Preseden: M3
  `docs/m3/suite.md` [OE] dan `scripts/roundtrip.sh`. Oracle hidup tidak disentuh.
- **[K]** Karat HEAD (`10a376d`, kode = `ede91dd`) dengan DB pribadi `karat_m5r7` di :18797.
- **[DB]** eksperimen MariaDB 11.8.9 (server oracle 127.0.0.1:3320) di DB pribadi `karat_m5r7`.
- **[S]** hanya dari membaca source (`reference/frappe` v16.63.1, kode Karat, dokumen repo).
- **[R:x]** diverifikasi topik riset M5 lain (`docs/m5/x.md`), dikutip; tidak diulang.
- **[GERBANG]** perlu verifikasi di jendela gerbang (menulis DDL/User/Role/scheduler/backup di oracle hidup).

## 0. Ringkasan temuan

1. **Kelima acceptance bisa diuji mesin di Frappe asli tanpa menyentuh oracle hidup.** Prototipe Playwright
   acceptance 1 (Customize Form -> field baru -> muncul di form baru -> nilai tersimpan sesudah reload) lulus di
   oracle efemeral dalam 14,6 detik; prototipe API acceptance 2 (role baru, `permission_manager.add/update`, user baru
   ber-password, login, cabut, pasang lagi) lulus dan menunjukkan izin berlaku pada request berikutnya sesi yang sama
   [OE]. Oracle efemeral siap ±4 detik sesudah DB dipulihkan (impor snapshot ±41 detik) dan menyajikan Desk lengkap
   dengan aset; satu-satunya galat konsol adalah socket.io 404 (tidak ada proses socket.io) [OE].
2. **Mencabut role desk terakhir mengakhiri sesi user** (bukan sekadar 403): `user_type` berubah System User ->
   Website User, `clear_sessions(force)`, request berikutnya `403 {"session_expired":1,...}` lalu Guest [OE]. Uji
   "langsung berlaku" untuk pencabutan harus memakai user yang tetap memegang role desk lain (mis. `KT User`).
3. **Harness sekarang tidak tahan DDL.** `dbdiff::reset_db` hanya membandingkan himpunan tabel dan `CHECKSUM TABLE`
   [S]: (a) index yang ditambah DDL **tidak mengubah checksum** sehingga lolos reset dan dbdiff penuh tanpa terlihat;
   (b) kolom tambahan membuat `INSERT ... SELECT * FROM <pristine>` gagal `ERROR 1136`; (c) `MODIFY COLUMN` yang
   membangun ulang tabel membuat pembacaan "sebelum" dari transaksi `CONSISTENT SNAPSHOT` dbdiff gagal `ERROR 1412
   Table definition has changed`; `ADD COLUMN` instan tidak gagal tetapi baris "sebelum" ikut memuat kolom baru
   bernilai bawaan [DB]. `scripts/roundtrip.sh` langkah 1 menggagalkan setiap DB yang skemanya beda dari pristine
   [S]. Menghapus Custom Field tidak men-`DROP` kolomnya (`custom_field.py:on_trash`) [S], jadi skenario DDL selalu
   meninggalkan jejak skema: butuh reset sadar-skema, dbdiff skema, dan uji bolak-balik yang membandingkan skema
   Karat dengan skema oracle (bukan dengan pristine).
4. **Gerbang `KARAT_STUB_GATE=M5` hari ini gagal tepat untuk 25 baris** [K]; empat di antaranya pengecualian biaya
   bernama ber-"Dihapus di" M5 yang tidak dimiliki topik riset mana pun (keluarga `dateutil`/`sqlparse` S-META-09,
   S-QUERY-05, S-DOC-15, dan regex redirect S-WWW-09), ditambah dua bagian S-DOC-12 tanpa pemilik (controller System
   Settings `write/file/settings_reset` K-G2-7 dan Website Settings `write/www/login_footer_topbar` U4a). Enam skenario
   ber-`milestone: M5` sudah ada dan akan bergerbang di `KARAT_MILESTONE=M5`, termasuk dua yang hanya lulus bila
   `dateutil`/`sqlparse` di-port (5.2).
5. **Aturan 7 registri (jangkar) belum sadar milestone**: jangkar `SPEC.md:411` (controller M5) tetap "sah" untuk
   baris yang bertahan sesudah M5. Gerbang M5 perlu menolak jangkar yang menunjuk butir milestone <= gerbang (5.2.3).
6. **Fixture v5 dibutuhkan** (gabungan kebutuhan enam topik, 5.3): customisasi bawaan (Custom Field + Property
   Setter yang sudah ada supaya jalur baca meta gabungan bisa di-difftest di oracle hidup tanpa DDL), DocType khusus
   Customize Form, user `user_sysmgr`/`user_lockout`/`user_follow`, role `KT Manager`/`KT Custom Role`, dokumen
   timeline seed, Communication. Tag master baru tidak perlu (`kt4-tag-a/b` sudah ada [O]). **Jangan** menambah
   `scheduler_events` ke `karat_fixtures` [R:jobs].
7. **E2E dua target untuk alur tulis admin**: oracle hidup hanya di run berpemulihan (CI/jendela, pola `RESTORED_RUN`
   M4), oracle efemeral untuk pengembangan agen paralel (tanpa jendela), Karat dua proses 8021/8023 untuk "langsung
   berlaku". Upstream sendiri tidak menjamin invalidasi meta lintas proses sub-detik (`redis_wrapper.py:ClientCache`
   "Do not expect sub-second invalidation guarantees across processes") [S], jadi uji dua proses memakai batas waktu
   tegas (2 detik) untuk grant **dan** revoke, bukan "request pertama".
8. **Acceptance 5 diuji diferensial**: backup yang sama dipulihkan oleh `bench restore` (OE) dan `karat restore` ke
   dua DB, lalu dbdiff penuh + skema + manifest berkas harus sama; arah sebaliknya: backup Karat dan backup bench dari
   DB yang sama dipulihkan bench, lalu dibandingkan. Header backup Karat wajib `version = 16.63.1`: versi lebih tinggi
   memicu `click.confirm` downgrade yang membatalkan restore non-interaktif (`installer.py:is_downgrade`,
   `commands/site.py:restore_backup`) [S]. `bench restore` membuat ulang DB dan user DB situs (`setup_db.py:
   setup_database`): `db_user` OE tidak boleh `root` [S].
9. **Insiden riset (perlu tindakan ORCH, bagian 9)**: container OE riset ini memakai port 18798 yang ternyata dipakai
   agen riset lain (`karat-difftest ... --karat-url http://127.0.0.1:18798`, scratch `m5-plan/ci`), sehingga sebagian
   self-check agen itu menembak Frappe di OE ini. `docker stop` ditolak izin sesi; DB OE sudah di-`DROP` agar request
   salah alamat gagal keras, dan container berhenti sendiri paling lambat 2 jam sesudah start (penjaga waktu skrip).

## 1. Sumber upstream

| Path (`reference/frappe/frappe/`) | Fungsi (baris) | Untuk |
| --- | --- | --- |
| `custom/doctype/custom_field/custom_field.py` | `on_update` (216-226), `on_trash` (228-251: tanpa DROP COLUMN) | acceptance 1, harness DDL |
| `custom/doctype/customize_form/customize_form.py` | `fetch_to_customize`, `save_customization` (232-276) [R:customize] | acceptance 1 |
| `database/mariadb/database.py` | `updatedb` (472-488, commit sesudah sync) [R:customize] | DDL, isolasi |
| `core/page/permission_manager/permission_manager.py` | `add` (116-118), `update` (122-) | acceptance 2 |
| `permissions.py` | `add_permission` (708-), `setup_custom_perms` | acceptance 2 (Custom DocPerm menyalin semua DocPerm) |
| `core/doctype/user/user.py` | `on_update`, `clear_sessions` saat `user_type` berubah [R:users 2.9] | acceptance 2 |
| `utils/redis_wrapper.py` | `ClientCache` (483-511, kontrak invalidasi lintas proses) | "langsung berlaku" |
| `model/meta.py` | `get_meta` (81-88 `client_cache`), `clear_meta_cache` (92-97) | "langsung berlaku" |
| `utils/backups.py` | `BackupGenerator.get_backup` (185-230), `set_backup_file_name` (232-252), `backup_files` (371-395), `copy_site_config` (397-402), `get_dump_header` (404-438), `take_dump` (446-507) | acceptance 5 |
| `commands/site.py` | `restore` (160-231), `_restore` (234-330), `restore_backup` (333-400) | acceptance 5 |
| `installer.py` | `_new_site` (40-119), `install_db` (122-178), `make_site_config` (672-), `extract_files` (1083), `is_downgrade` (1115-1136), `get_backup_version` (1150-1163), `is_partial` (1166), `validate_database_sql` (1201-1233, `zgrep -m1 __Auth`) | acceptance 5 |
| `database/mariadb/setup_db.py` | `setup_database` (22-55), `drop_user_and_database`, `bootstrap_database` | acceptance 5 (restore membuat ulang DB dan user) |
| `database/db_manager.py` | `create_user` (16-19, `CREATE USER IF NOT EXISTS` host = host sesi root), `delete_user` | acceptance 5 |
| `utils/scheduler.py`, `core/doctype/scheduled_job_type/scheduled_job_type.py` | [R:jobs 1] | acceptance 3 |
| `desk/form/utils.py:add_comment`, `desk/form/assign_to.py:add`, `desk/doctype/tag/tag.py:add_tag`, `desk/form/load.py:get_docinfo` | [R:timeline 1] | acceptance 4 |

Kode dan dokumen Karat yang dibaca: `crates/karat-cli/tests/stub_registry.rs` (aturan 1-9, `SPEC_SAH`, `check_dihapus`),
`crates/karat-difftest/src/dbdiff.rs` (`reset_db` 1085-1150), `crates/karat-core/src/cache.rs` (M2-D4 L1 + pub/sub),
`scripts/ci.sh` (`stage_e2e-oracle`, `stage_difftest`, `finalize_oracle`), `scripts/roundtrip.sh`,
`e2e/scripts/run-tagged.sh`, `e2e/playwright.config.ts`, `docs/stubs.md`, ADR 0003 (pengecualian biaya bernama),
`docs/difftest.md` (dbdiff, isolation reset, data fixture v4), `docs/m4/handoff-s02.md` (prosedur jendela G1),
`docs/m4/report.md` (7.2, 7.3, 8, 10), `docs/m4/handoff-wave4.md` (8), `docs/m4/handoff-s18.md`, `docs/m4/review-g4.md`
(2, 5, 6), `docs/m4/decisions.md` (K-G3-11, Keputusan Gate 2), `docs/m3/suite.md` ([OE]), dan riset M5 lain
(`auth.md`, `customize.md` bagian 1-3, `jobs.md`, `timeline.md`, `users.md`; `cli.md` masih kerangka saat ini ditulis).

## 2. Perilaku presisi

Bagian ini merumuskan bunyi tiap acceptance (`SPEC.md:556-562`) menjadi perilaku teramati yang bisa diperiksa mesin.
Rincian controller ada di topik pemiliknya; di sini hanya urutan, efek samping, dan titik ukur.

### 2.1 Acceptance 1: Custom Field lewat Customize Form (`SPEC.md:558`, FR-DESK-8, FR-DB-8)

**Administrator, Desk** (direkam ulang tanpa pencegatan di [OE], cocok dengan rekaman pencegatan [R:customize 2.2]):

1. Login -> `GET /desk/customize-form` -> `getdoctype?doctype=Customize Form&with_parent=1` (196.875 byte) -> `getdoc
   Customize Form` (Single kosong `__unsaved`) -> `POST get_row_size_utilization doctype=Customize Form` (`0.0`).
2. `cur_frm.set_value("doc_type","KT Simple")` -> `GET frappe.client.validate_link_and_fetch` -> `POST run_doc_method
   method=fetch_to_customize` (200, 9.728 byte, `{"docs":[...]}`) -> `getdoctype KT Simple` dua kali ->
   `get_row_size_utilization doctype=KT Simple`.
3. Form builder: tombol `.add-new-field-btn button.add-field-btn` terakhir -> ketik fieldtype `Data` -> Enter ->
   label diisi lewat `frappe.form_builder.store.form.selected_field.label`.
4. Klik "Update" (`.page-actions .primary-action`) -> `POST run_doc_method method=save_customization` (200, 10.828
   byte; alert "KT Simple updated") -> Desk `clear_locals_and_refresh`: `fetch_to_customize` lagi, `getdoctype KT Simple`
   tiga kali, `get_row_size_utilization` dua kali.
5. Efek DB [OE]: baris `tabCustom Field` `KT Simple-custom_kt5_acc_note` (`fieldtype` Data, `insert_after`
   `secret_note`, `idx` 10, `owner` Administrator), **DDL** `ALTER TABLE \`tabKT Simple\` ADD COLUMN
   \`custom_kt5_acc_note\` varchar(140)` (kolom `YES NULL`), tanpa Property Setter (field ditambah di ujung, urutan
   tidak berubah), Permission Log `Added`, penghapusan baris `custom=1` DocType Link/Action/State; urutan statement dan
   commit di tengah request [R:customize 2.6].
6. "Field muncul di form": `GET /desk/kt-simple/new` -> `getdoctype KT Simple` memuat field baru;
   `[data-fieldname="custom_kt5_acc_note"] input` terlihat dan `frappe.meta.get_docfield` ada [OE].
7. "Nilainya tersimpan": isi `title` + field baru, Ctrl+S -> `POST frappe.desk.form.save.savedocs` (200) -> reload ->
   `getdoc` -> nilai input sama (`nilai acc1`); kolom DB `custom_kt5_acc_note` = `nilai acc1` [OE].

**User terbatas**: Customize Form dan `run_doc_method` Customize Form ditolak 403 (System Manager saja) [R:customize
2.1, 3.2]. Field kustom berlaku untuk semua user yang boleh membaca DocType-nya: `user_limited` (KT User; DocType uji
v5 `KT Customize` diberi DocPerm KT User read/write, 5.3) harus melihat dan bisa mengisi field baru (permlevel 0). Inilah sisi lintas proses acceptance 1: kustomisasi
di proses A, `user_limited` di proses B harus menerima meta baru sesudah reload tanpa restart (L1 meta B dibuang lewat
kanal `<db>|karat:invalidate`, M2-D4). Upstream: `clear_cache(doctype)` -> `clear_meta_cache` ->
`client_cache.delete_value` (invalidasi lintas worker asinkron, 2.2 butir E) [S].

**Yang tidak boleh terjadi** (diperiksa uji): 5xx, `Karat M1:`/501, kolom dengan tipe/collation/default berbeda dari
oracle, index tambahan/hilang, Custom Field tersimpan tanpa kolom (kecuali kasus ALTER gagal yang ditiru: baris
ter-commit sebelum DDL [R:customize 2.6]).

### 2.2 Acceptance 2: user dan role lewat Desk, izin langsung berlaku (`SPEC.md:559`, FR-DESK-9)

Urutan request Desk (A membuat user, B membuat role, C Role Permission Manager, D User Permission) ada di [R:users
2.1]. Prototipe API riset ini memakai endpoint yang sama dengan Desk di [OE]:

| Langkah | Request | Hasil [OE] |
| --- | --- | --- |
| 1 | `frappe.client.insert` Role `KT5 Acc Role` (`desk_access` 1) | 200 |
| 2 | `permission_manager.add parent=KT Restricted role=KT5 Acc Role permlevel=0` | 200 `{}`; `setup_custom_perms` menyalin DocPerm standar KT Restricted (System Manager r/w/c) ke Custom DocPerm, lalu baris baru `read` 1 |
| 3 | `frappe.client.insert` User `kt5acc@example.com`, `new_password`, `roles=[KT5 Acc Role]`, `send_welcome_email` 0 | 200; dua job `create_contact` masuk antrean RQ (tidak ada worker di OE: Contact belum ada) |
| 4 | login user baru, `GET /api/resource/KT Restricted` | 200 `{"data":[{"name":"kt4-restricted-1"}]}`; KT Simple 403 |
| 5-6 | `permission_manager.update ptype=read value=0`, lalu request user (sesi sama) | 403 `PermissionError` "Insufficient Permission for KT Restricted" |
| 7-8 | `update value=1`, lalu request user | 200 lagi |
| 9-10 | `frappe.client.save` User tanpa `roles`, lalu request user | 403 `{"session_expired":1,"exc_type":"PermissionError",...}`; `get_logged_user` sesudahnya 403 Guest; `user_type` menjadi `Website User` |

Arti "langsung berlaku" menurut upstream [S][R:users 2.1 E, 2.8, 2.9]:

- **Role** dibaca dari Redis `roles` (dibuang `frappe.clear_cache(user)` saat User disimpan): sinkron, request
  berikutnya di worker mana pun melihat role baru.
- **Custom DocPerm** masuk lewat meta (`get_meta` -> `client_cache`); dibuang `clear_cache(doctype)`. `ClientCache`
  menyatakan: "Local invalidation should be instant. Do not expect sub-second invalidation guarantees across processes"
  (`redis_wrapper.py:501-503`). Jadi oracle multi-worker sendiri hanya menjamin konvergensi cepat, bukan request
  pertama.
- **User Permission** dari Redis `user_permissions` (sinkron) plus realtime `update_user_permissions` ke tab yang
  terbuka.
- **Sesi**: perubahan `user_type`, `enabled` 0, dan ganti password (`logout_all_sessions`) memutus sesi user target
  (`clear_sessions`); Desk B lalu menampilkan dialog sesi kedaluwarsa.
- **Boot Desk** (sidebar, `can_read`) baru berubah sesudah reload; API langsung berubah.

Definisi uji (usulan): sesudah respons tulis admin di proses A diterima, request user target di proses B harus
menunjukkan izin baru **paling lambat 2 detik** (polling 50 ms), tanpa login ulang, tanpa restart, untuk grant
**dan** revoke; nilai yang diukur (latensi konvergensi) dicatat di laporan. Untuk cache yang di Redis (role, User
Permission) syaratnya lebih keras: request pertama sudah benar (uji integrasi, 7.4). Revoke yang terlambat melewati
batas adalah temuan keamanan, bukan flake.

### 2.3 Acceptance 3: dua proses scheduler, tepat sekali per jadwal (`SPEC.md:560`, FR-JOB-3)

Mekanisme upstream dan desain Karat ada di [R:jobs 2.4, 7.4]. Upstream menjalankan satu `bench schedule` per bench;
penjaga ganda hanya dedup `job_id` `scheduled_job||<name>` (`is_job_enqueued`) yang tidak atomik terhadap dua
penjadwal [R:jobs]. Acceptance ini milik Karat sepenuhnya (tidak ada pembanding oracle untuk dua penjadwal; oracle
hidup dilarang dinyalakan scheduler-nya), jadi buktinya uji hitam Karat ditambah difftest jalur baca/tulis SJT
terhadap oracle untuk semantik `next_execution` dan Scheduled Job Log [R:jobs 7.6].

Invarian yang diuji (rumusan mesin):

- **I1 (tidak ganda)**: untuk setiap (SJT, slot) paling banyak satu eksekusi. Slot = `next_execution` yang membuat
  job jatuh tempo; dibuktikan dari dua sumber: (a) log JSON worker (NFR-4: satu span per job yang memuat `job_id` dan
  `slot` yang dibawa payload enqueue, karena slot memang dibutuhkan kunci slot atomik [R:jobs 7.4]) dan (b) Scheduled
  Job Log `create_log` 1 (`Start` lalu `Complete`) yang dipetakan ke grid slot dari `creation`.
- **I2 (tidak hilang)**: setiap slot yang jatuh tempo selama ada minimal satu penjadwal hidup dieksekusi paling lambat
  `tick + L` (L = lease pemimpin) sesudah slot; slot yang terlewat saat semua penjadwal mati digabung (semantik
  upstream `last_execution`, bukan dikejar) [R:jobs 7.4 butir 5c].
- **I3 (pengalihan)**: `SIGSTOP` proses pemimpin di tengah run -> proses lain mengambil alih dalam <= L; `SIGCONT`
  pemimpin lama tidak menimbulkan eksekusi ganda untuk slot yang sudah diambil.
- **I4 (scheduler nonaktif)**: `enable_scheduler` 0 / `pause_scheduler` / `maintenance_mode` -> nol enqueue.

### 2.4 Acceptance 4: comment, assignment, tag di timeline (`SPEC.md:561`, FR-DESK-7)

Urutan dan efek ada di [R:timeline 2.1-2.9, 3.4]. Ringkasan untuk uji: comment (`add_comment`) dan assignment
(`assign_to.add` -> ToDo + Comment `Assigned` + Notification Log) muncul di timeline form (`docinfo.comments`,
`docinfo.assignment_logs`, sidebar "Assigned To"); tag (`add_tag` -> Tag + Tag Link + `_user_tags`) **tidak pernah**
muncul di timeline upstream, hanya di sidebar form bagian Tags dan list view [R:timeline 5.6, 3.4]. Errata diusulkan
topik timeline; uji E2E memeriksa ketiganya di tempat yang benar. User terbatas: `user_limited` bisa comment dan tag
dokumen yang boleh ia tulis, assign bila punya `share`/`write` sesuai `assign_to` [R:timeline 2.8]; browser kedua
(proses B) menerima `docinfo_update` [R:timeline 2.14].

Tag master `Prompt` (bukan hash): di oracle hidup tidak boleh membuat Tag baru, jadi spec E2E memakai Tag seed v4 yang
sudah ada (`kt4-tag-a`, `kt4-tag-b` [O 3.1]); `add_tag` dengan tag yang sudah ada hanya menambah Tag Link (hash) dan
`_user_tags` dokumen `e2e-` itu. Membuat Tag baru hanya di run berpemulihan atau di OE.

### 2.5 Acceptance 5: backup silang (`SPEC.md:562`, FR-CLI-9)

Format bench (`utils/backups.py`) [S]:

- Nama: `<YYYYMMDD_HHMMSS>-<site dengan . jadi _>-database.sql.gz`, `-site_config_backup.json`, `-files.tar`,
  `-private-files.tar` (`.tgz` bila `--compress`), sisipan `-partial` dan `-enc` bila relevan; direktori bawaan
  `<site>/private/backups`.
- Berkas DB: anggota gzip pertama header (`-- begin frappe metadata`, `-- [frappe]`, `-- version = 16.63.1`,
  `-- branch = ...`, `-- end frappe metadata`, `--`), lalu **anggota gzip kedua** keluaran `mariadb-dump` yang di-append
  (`gzip >> file`). Pembaca harus mendukung gzip multi-anggota.
- Tar berkas: `tar -cf <file> ./<site>/public/files` (path anggota diawali `./<site>/`); restore mengekstrak dengan
  `tar xvf --strip 2` di direktori site (`installer.py:extract_files`), jadi tar Karat wajib berlapis dua komponen
  sebelum `public/files`/`private/files`.

`bench restore` [S]: `filelock site_restore` -> berkas dicari juga di `<site>/private/backups` dan `..` -> dekripsi
bila `-enc` -> tolak partial -> `is_downgrade` (versi header > versi frappe terpasang -> `click.confirm(abort=True)`,
non-interaktif = batal) -> `validate_database_sql` (`zgrep -m1 __Auth`; tidak ada -> `InvalidDatabaseFile`) ->
`_new_site(force=True, source_sql)`: `make_site_config` (hanya bila site_config belum ada) -> `setup_database`
(`CREATE USER IF NOT EXISTS '<db_user>'@'<host sesi root>'`, `DROP DATABASE`, `CREATE DATABASE`, `GRANT`) ->
`bootstrap_database` (impor SQL) -> `remove_missing_apps`, buat `__Auth`/`__global_search`/`__UserSettings`/sequence
bila belum ada -> `install_app("frappe", set_as_patched=False)` (dilewati bila sudah terpasang) ->
`toggle_scheduler(enable_scheduler sebelum restore)` -> commit. Berkas `--with-public-files/--with-private-files`
diekstrak sesudahnya. Restore tidak menjalankan migrate.

Arti acceptance yang bisa diperiksa: (a) backup buatan oracle -> `karat restore` -> site Karat melayani data yang
sama (dbdiff penuh vs DB hasil `bench restore` atas backup yang sama = 0, skema sama, manifest berkas sama, login
dengan password lama berhasil, Password field terenkripsi terbaca dengan `encryption_key` dari site_config backup);
(b) backup buatan Karat -> `bench restore` di Frappe asli -> `bench migrate` tanpa perubahan skema, `get_doc` semua
dokumen tabel yang berubah lulus (pola `roundtrip.sh`), dan isi DB = hasil `bench restore` atas backup bench dari DB
sumber yang sama. Mekanisme rinci dan perilaku CLI milik topik cli (`cli.md`, sedang ditulis agen lain; agen itu juga
menjalankan OE sendiri untuk backup).

## 3. Contoh request/response nyata

Skrip dan keluaran mentah: `/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/acceptance/` (`oe-up.sh`,
`pw/acc1.js`, `pw/a1-log.json`, `acc2_api.sh`, `karat_probe.sh`, `oracle_ro.sql`/`.out`, `stubgate-m5.txt`).

### 3.1 Oracle hidup, baca saja (MariaDB, di bawah `oracle_lock_shared`) [O]

```text
series ''=12, KT-=2, KT-SER-2026-=3, KTS-=7; DNR kt-rule-naming dan kt4-dnr-* counter 0      (cocok dengan larangan)
tabCustom Field 3: Custom DocPerm-impersonate, DocPerm-impersonate, DocShare-impersonate (Check, is_system_generated 1)
tabProperty Setter 0; tabCustom DocPerm: KT Series 2 (t6jmlib31n System Manager, t6jo83rihn KT User)
tabRole 30 (is_custom 0, desk_access 29); tabUser 8 (Administrator, Guest, user_disabled/limited/nosettings/perm/perm2/website)
tabTag 2 (kt4-tag-a, kt4-tag-b); tabTag Link 3 (KT Simple kt4-simple-tag-1 a+b, kt4-simple-tag-2 a)
tabComment: Assigned 2, Attachment 17, Deleted 2, Shared 11 (tidak ada tipe Comment/Like); tabToDo Open 2
tabScheduled Job Type 42 (stopped 0, Cron 13); tabScheduled Job Log 0; tabError Log 0; tabCommunication 0
tabEmail Account 0; tabSessions 9 (sesi agen lain); 337 tabel
System Settings: enable_scheduler 0, encrypt_backup 0, backup_limit 3, allow_consecutive_login_attempts 10,
  allow_login_after_fail 60, enable_password_policy 1, minimum_password_score 2, time_zone Asia/Jakarta
```

Akibat untuk desain: snapshot v4 **tanpa kustomisasi pada DocType KT** (Property Setter 0, Custom Field hanya tiga
`impersonate` bawaan frappe), jadi jalur baca meta gabungan Custom Field/Property Setter untuk DocType uji belum punya
skenario di oracle hidup; Tag seed `kt4-tag-a/b` sudah ada (cukup untuk E2E acceptance 4 tanpa Tag baru); tanpa
Email Account (jalur email M6 tetap mati); `encrypt_backup` 0 (nama backup tanpa `-enc`).

Jalur baca meta gabungan yang sudah ada di Karat [O][K], `getdoctype?doctype=DocShare` sebagai `user_limited` (token):
oracle dan Karat sama-sama 10 field, field kustom `impersonate` dengan properti identik (`is_custom_field` 1,
`insert_after` `notify_by_email`, `idx` 10, `depends_on` `eval:[\n "User"\n].includes(doc.share_doctype)`,
`is_system_generated` 1).

### 3.2 Acceptance 1 di oracle efemeral (`pw/acc1.js`) [OE]

```text
$ oe-up.sh            # DB karat_m5r7_oe dari snapshot v4, Redis sementara, bench serve, aset var/assets (ro)
db_import=40.774355454 s, start_serve=3.873544108 s
{"message":"pong"}
login Administrator 200; GET /desk 200 186488 B 0,88 dtk; /assets/frappe/dist/js/*.bundle.*.js 200; dev_server = 0
$ node pw/acc1.js http://oe.localhost:18798 pw "Kt5 Acc Note"        # real 14,6 dtk
{"t":1257,"mark":"login"}  {"t":1755,"mark":"customize form terbuka"}  {"t":4792,"mark":"doc_type KT Simple, builder siap"}
{"t":4800,"mark":"tombol add","n":2}
{"t":8561,"mark":"save_customization","status":200,"body":"{\"docs\":[{\"name\":\"Customize Form\",\"doc_type\":\"KT Simple\",..."}
{"t":12559,"mark":"field di form baru","visible":true,"meta":true}
{"t":12826,"mark":"dokumen tersimpan","name":"llkfcrg734"}  {"t":13973,"mark":"sesudah reload","value":"nilai acc1"}
request /api: login, get_session_default_values, getpage desktop, getdoctype Customize Form (196875 B), getdoc
  Customize Form, get_row_size_utilization (15 B), validate_link_and_fetch, run_doc_method fetch_to_customize (9728 B),
  getdoctype KT Simple x2 (14713 B), get_row_size_utilization, run_doc_method save_customization (10828 B),
  fetch_to_customize (10674 B), getdoctype KT Simple x3 (15832 B), get_row_size_utilization x2, getdoc KT Simple new,
  savedocs (1295 B), getdoc llkfcrg734 (1050 B); semua 200
galat konsol: hanya "Failed to load resource: 404" + "Error connecting to socket.io: xhr poll error" (9 GET /socket.io 404)
MariaDB: SHOW COLUMNS tabKT Simple -> custom_kt5_acc_note varchar(140) YES NULL
         tabCustom Field: KT Simple-custom_kt5_acc_note Data insert_after=secret_note idx=10 owner=Administrator
         tabProperty Setter (KT Simple): kosong; tabKT Simple llkfcrg734 research-m5-acc1 custom_kt5_acc_note='nilai acc1'
```

### 3.3 Acceptance 2 di oracle efemeral (`acc2_api.sh`, sesi cookie + CSRF dari `/desk`) [OE]

```text
1 Role KT5 Acc Role                       200 {"message":{"name":"KT5 Acc Role",...}}
2 permission_manager.add KT Restricted    200 {}   -> Custom DocPerm: (KT5 Acc Role, 0, read 1), (System Manager, 0, r/w/c 1)
3 User kt5acc@example.com (+password, role) 200    -> 2 job create_contact di rq:queue:<bench>:default (tanpa worker)
4 kt5acc GET /api/resource/KT Restricted  200 {"data":[{"name":"kt4-restricted-1"}]};  KT Simple 403 PermissionError
5-6 update read=0 -> GET (sesi sama)      403 "Insufficient Permission for <strong>KT Restricted</strong>"
7-8 update read=1 -> GET                  200
9-10 save User tanpa roles -> GET         403 {"session_expired":1,"exc_type":"PermissionError","_server_messages":...}
10b get_logged_user                       403 "You are not permitted to access this resource. Login to access"
DB: tabUser kt5acc user_type=Website User enabled=1; tabContact 0 (job belum jalan)
Redis OE: <db>|insert_queue_for_Error Log berisi Error Log tertunda (deferred_insert, tidak pernah ke DB tanpa scheduler)
```

### 3.4 DDL terhadap harness (DB pribadi `karat_m5r7`, MariaDB 11.8.9) [DB]

```text
CHECKSUM tabKT Simple awal                                  3146504820
ADD COLUMN zz int NOT NULL DEFAULT 0 (instan)  checksum ->  1783419649; pembaca CONSISTENT SNAPSHOT yang dibuka
                                                            sebelum ALTER: COUNT berhasil, kolom baru terlihat (NULL/bawaan)
MODIFY COLUMN zz varchar(140) (bangun ulang)   checksum ->  3988724423; pembaca snapshot: ERROR 1412 (HY000) Table
                                                            definition has changed, please retry transaction
ADD INDEX zz_index (zz)                        checksum ->  3988724423 (TIDAK berubah); pembaca snapshot: berhasil
DROP INDEX + DROP COLUMN                       checksum ->  3146504820 (kembali)
Pembaca snapshot yang sudah membaca tabel lebih dulu: ALTER menunggu MDL sampai transaksi pembaca selesai
INSERT INTO <tabel+kolom baru> SELECT * FROM karat_pristine.`tabKT Simple` -> ERROR 1136 Column count doesn't match
```

### 3.5 Reset sadar-skema dan klon DB (DB pribadi) [DB]

```text
tabKT Simple + ADD COLUMN custom_zz + ADD INDEX custom_zz_index + UPDATE 3 baris   -> skema beda pristine (kolom 21, index)
SET FOREIGN_KEY_CHECKS=0; DROP TABLE t; CREATE TABLE t LIKE karat_pristine.t; INSERT INTO t SELECT * FROM karat_pristine.t
                                                                     -> 0,12 dtk; skema = pristine; CHECKSUM 3146504820 = pristine
Klon 337 tabel (334 BASE TABLE + 3 SEQUENCE) dengan CREATE TABLE LIKE + INSERT SELECT      -> 35,0 dtk (impor gunzip: 41-50 dtk)
SEQUENCE hasil CREATE TABLE LIKE mulai dari 1 (kt_autoinc_id_seq pristine next_not_cached_value 3): perlu
ALTER SEQUENCE ... RESTART WITH <pristine> seperti reset_db sekarang
```

### 3.6 Karat HEAD, titik masuk kelima acceptance (`karat_probe.sh`, Administrator, :18797) [K]

```text
A1 getdoc Customize Form                 501 NotImplementedError Karat M1: getdoc Customize Form (onload controller Python)
A1 run_doc_method fetch_to_customize     501 Karat M1: execute_doc_method Customize Form.fetch_to_customize (controller)
A1 insert Custom Field                   501 Karat M1: simpan Custom Field (controller Python)
A2 insert Role / insert User             501 Karat M1: simpan Role (controller Python) / simpan User (controller Python)
A2 permission_manager.add, get_roles_and_doctypes, user.test_password_strength   501 Karat M1: method ...
A4 add_comment, assign_to.add, tag.add_tag                                       501 Karat M1: method ...
A4 getdoc KT Simple kt-simple-seed-1     200 (docinfo nyata untuk dokumen tanpa Comment tipe Comment)
A5 GET /backups/x.sql.gz                 501 Karat M1: route /backups/x.sql.gz
karat --help                             Commands: serve, help   (tidak ada worker, schedule, dev, backup, restore,
                                         set-admin-password, scheduler, set-maintenance-mode, ...)
```

Semua jalur tulis acceptance fail-closed (D-4), tidak ada yang diam-diam salah.

### 3.7 Gerbang registri M5 hari ini [K]

```text
$ KARAT_STUB_GATE=M5 cargo test -q -p karat-cli --test stub_registry
kolom_dihapus_di_dan_gerbang_milestone --- FAILED   (12 passed; 1 failed)
25 baris "masih memuat M5": S-AUTH-03, S-AUTH-10, S-AUTH-15, S-BOOT-18, S-DESK-02, S-DESK-05, S-DOC-08, S-DOC-10,
S-DOC-12 (M5 x2), S-DOC-15, S-DOC-17, S-DOC-18, S-DOC-19, S-HTTP-05, S-HTTP-06, S-HTTP-12, S-HTTP-13, S-HTTP-21 (x2),
S-META-02, S-META-09, S-MISC-04, S-PERM-01 (x4), S-QUERY-05, S-WWW-09, S-WWW-12
```

## 4. Keadaan Karat sekarang

### 4.1 Yang sudah nyata dan dipakai acceptance M5

- Meta gabungan Custom Field (dan Property Setter) di jalur baca (`karat-meta/src/loader.rs`, `cache.rs`): sama dengan
  oracle untuk Custom Field bawaan frappe [O][K 3.1]; L1 meta per proses + invalidasi pub/sub `<db>|karat:invalidate`
  (M2-D4) dan pemanggil `clear_doctype_cache` jalur tulis (M3).
- Cache Redis `roles`, `user_permissions`, `defaults`, `bootinfo` per user (M3/M4), jadi invalidasi sinkron tinggal
  dipanggil dari controller User/User Permission [R:users 2.8].
- Desk user biasa penuh (M4): form, list, timeline baca (`docinfo` untuk tipe Comment non-`Comment`), realtime dua
  proses (`desk-realtime-two`, H9 8021/8023).
- Harness: dbdiff skenario/penuh, `isolation: reset` (`reset_db`), segmen sebelum reset, penjaga counter/seed,
  jendela eksklusif, `roundtrip.sh` (OE untuk `bench migrate`), E2E dua target, `RESTORED_RUN` untuk langkah yang
  menulis oracle (M4-D4 b), H5/H9 tegas di gerbang M4.
- Registri: `stub_registry` aturan 1-9 dengan `KARAT_STUB_GATE`; `check-m4-docs.sh` (pola untuk `check-m5-docs.sh`).

### 4.2 Yang stub di jalur acceptance (ID `docs/stubs.md`)

| Acceptance | Titik yang D-4 sekarang [K 3.6] | Baris |
| --- | --- | --- |
| 1 | `getdoc`/`run_doc_method` Customize Form, simpan Custom Field/Property Setter, `get_row_size_utilization`, `get_fields_label`; DDL tidak ada | S-DOC-12, S-HTTP-21 (a), S-HTTP-02 |
| 2 | simpan User/Role/Has Role/Custom DocPerm/User Permission, `permission_manager.*`, `test_password_strength`, query `role_query`/`get_applicable_for_doctype_list`, `active_sessions` | S-DOC-12, S-DOC-16, S-HTTP-02, S-DESK-02, S-AUTH-03 |
| 3 | tidak ada `karat worker`/`schedule`/`dev`; antrean `enqueue` tidak ada (DEV-29: after-commit sinkron in-process); SJT `Unported` | S-META-02, S-AUTH-10, S-MISC-04, S-BOOT-18, S-DOC-18 |
| 4 | `add_comment`, `assign_to.*`, `tag.*`, `toggle_like`, `share.add`, docinfo Comment tipe `Comment` | S-DOC-10, S-DOC-19, S-HTTP-21 (a), S-PERM-01 (Tag Link, Document Follow) |
| 5 | tidak ada `karat backup`/`restore`; `/backups/*` D-4 | S-HTTP-06 |

### 4.3 Yang salah atau berisiko untuk M5 (bukan stub)

1. `dbdiff::reset_db` tidak sadar skema (0 butir 3; 3.4): DDL membuat reset gagal (kolom) atau bocor diam-diam ke
   skenario berikutnya (index).
2. dbdiff skenario membaca "sebelum" dari `CONSISTENT SNAPSHOT`: `MODIFY COLUMN` (Property Setter `fieldtype`/
   `length`, Customize Form ubah tipe) memberi ERROR 1412 [DB].
3. `roundtrip.sh` langkah 1 menganggap skema != pristine sebagai kegagalan ("Karat menjalankan DDL?") [S].
4. `e2e/scripts/run-tagged.sh` tidak lagi punya mode laporan (S18 menghapusnya): spec `@M5` yang belum lulus di Karat
   akan menggagalkan `e2e-karat` selama M5 berjalan, kecuali mode laporan dikembalikan untuk `@M5` di gerbang M4.
5. `ci.sh` hanya mengenal tahap `rust`, `e2e-*`, `difftest`; acceptance 3 (multi-proses) dan 5 (backup silang)
   belum punya tempat. `check-m4-docs.sh` khusus M4.
6. Penjaga seed buta terhadap tulisan tanpa `modified` (`_liked_by`, `_comments`, `_user_tags`, `_assign`; review G4
   C-3, M7): justru kolom yang ditulis alur acceptance 4. Bila skenario M5 shared menyentuh dokumen seed, penjaga tidak
   melihatnya.
7. Karat CLI hanya `serve` [K 3.6]: FR-CLI-1 `worker`/`schedule` (M6 menurut `SPEC.md:387`) dibutuhkan acceptance 3
   [R:jobs P1].

## 5. Kebutuhan M5

### 5.1 Rancangan uji mesin kelima acceptance (wajib nyata)

Prinsip yang dipertahankan dari M4-D2: acceptance = spec Playwright yang lulus di **dua target** (oracle dan Karat)
plus skenario difftest yang lulus oracle vs Karat, semuanya di `ci.sh full` bergerbang `KARAT_MILESTONE=M5`, nol 5xx,
nol `Karat M1:` di log semua proses Karat (H5/H9). Yang baru di M5: alur tulis admin (DDL, User/Role) dan proses non-HTTP
(scheduler, backup).

**Tiga target** (usulan K-AC-1):

| Target | Dipakai untuk | Kapan |
| --- | --- | --- |
| Oracle hidup (8020) | spec dan skenario baca; alur tulis aman (`e2e-`/hash); alur DDL/User/Role/Tag baru hanya bila `RESTORED_RUN` (CI `e2e-oracle` dan difftest berpemulihan, jendela eksklusif) | CI dan jendela gerbang |
| Oracle efemeral (OE, image sama, DB pribadi) | alur tulis yang dilarang di oracle hidup selama pengembangan (agen paralel tanpa jendela), dan **pembanding wajib** acceptance 5 (`bench backup`/`restore`) | pengembangan; CI untuk acceptance 5 |
| Karat dua proses (A 8021, B 8023; agen `E2E_KARAT_PORT[_B]`) + `karat worker` + `karat schedule` | semua spec `TARGET=karat`; "langsung berlaku" lintas proses | CI dan pengembangan |

**Acceptance 1** (`SPEC.md:558`): spec `e2e/tests/desk-customize.spec.ts` (`@M5`):

- a. Administrator di proses A: Customize Form, `doc_type` = DocType khusus fixture v5 `KT Customize` (bukan KT Simple,
  supaya skenario lain tidak terpengaruh), tambah field Data dan Int (dua ALTER berurutan), Update, alert "<DocType>
  updated" (selector dan urutan dari prototipe `pw/acc1.js`, 3.2).
- b. Dokumen baru di proses A: field terlihat, isi, simpan, reload, nilai sama.
- c. `user_limited` di proses B (browser kedua): buka form dokumen `KT Customize` -> field baru terlihat (meta B
  terinvalidasi tanpa restart), isi dan simpan, reload di A -> nilai terlihat.
- d. Pemeriksaan DB di akhir spec (fixture Playwright `dbQuery` hanya di TARGET=karat; untuk oracle lewat
  `getdoctype` dan `get_value`): kolom dan tipe sesuai, nilai tersimpan.
- e. Negatif: `user_limited` membuka `/desk/customize-form` -> tidak diizinkan; `run_doc_method fetch_to_customize`
  403 (bentuk sama dengan oracle).
- Target oracle: langkah a-d hanya `RESTORED_RUN` (DDL); e selalu. Galat konsol socket.io diizinkan **hanya** untuk OE.

Difftest pendamping (milik topik customize): `write/customize/*` `isolation: reset` dengan dbdiff skema (5.4.2); baca
meta gabungan di oracle hidup lewat kustomisasi seed v5 (`read/customize/*`, shared).

**Acceptance 2** (`SPEC.md:559`): spec `e2e/tests/desk-user-role.spec.ts` (`@M5`), seluruhnya `RESTORED_RUN` untuk
oracle (membuat User/Role):

- a. Admin di A: Role baru lewat Quick Entry `/desk/role` (`frappe.client.save`), Role Permission Manager: tambah rule
  `KT Restricted` permlevel 0 untuk role itu (`get_roles_and_doctypes`, `add`, `update read`).
- b. Admin di A: User baru lewat `/desk/user/new` (email, nama, `KT User` + role baru, password lewat field
  `new_password` dengan kebijakan password oracle aktif: `Karat#Test1` lolos [OE 3.3 langkah 3]), simpan.
- c. Browser B (proses B): login user baru -> `/desk/kt-restricted` terbuka, sidebar memuat DocType yang diizinkan.
- d. "Langsung berlaku" dua arah, di B tanpa login ulang: admin mencabut `read` (A) -> request B ke `KT Restricted`
  403 paling lambat 2 detik; admin memasang lagi -> 200 paling lambat 2 detik; admin mencabut **role baru saja**
  (user tetap `KT User`, jadi sesi bertahan) -> 403 paling lambat 2 detik; admin menambah User Permission ->
  `update_user_permissions` realtime diterima tab B dan list B terfilter. Latensi konvergensi dicatat
  (`test.info().annotations`).
- e. Negatif keamanan: admin menonaktifkan user (atau mencabut semua role desk) -> sesi B putus (`session_expired`,
  dialog), sama dengan oracle [OE 3.3].
- f. `user_limited` membuka My Settings (K-G2-8, `active_sessions`, ubah satu setelan) -> tersimpan, tanpa 501.

Uji integrasi Karat (deterministik, tahap `rust`): dua `AppState` di satu proses uji (pola
`crates/karat-realtime/tests/two_process.rs`): simpan User/Custom DocPerm/User Permission lewat A, `has_permission` di B
**request pertama** benar untuk cache Redis (role, User Permission) dan benar sesudah `<db>|karat:invalidate` diterima
untuk meta (Custom DocPerm), dengan penanda bahwa B tidak melayani izin basi sesudah pesan invalidasi diproses.

**Acceptance 3** (`SPEC.md:560`): uji hitam `scripts/sched-twoproc.sh` (atau `crates/karat-jobs/tests/two_scheduler.rs`
yang men-spawn biner) di DB pribadi dari snapshot [R:jobs 5.5 butir 5, 7.4]:

1. DB `<db>_sched` dari pristine, `common_site_config` salinan dengan `scheduler_tick_interval: 1`, `karat scheduler
   enable` (bukan tulis langsung, jadi FR-CLI-10 ikut teruji).
2. Ubah satu SJT yang di-port menjadi Cron per 2 detik (`* * * * * */2`, `create_log` 1) dan matikan SJT lain
   (`stopped` 1) supaya log bersih; job yang dipakai harus nyata dan idempoten (usul: `frappe.deferred_insert.save_to_db`,
   [R:jobs W11]).
3. Nyalakan 2x `karat schedule` + 1x `karat worker`, jalan 30 detik; di detik 12 `SIGSTOP` pemimpin (dibaca dari
   `<db>|karat:sched:leader`), di detik 20 `SIGCONT` (**dikoreksi**, lihat "Catatan koreksi" K1).
4. Periksa: I1 (per slot <= 1 eksekusi menurut log JSON worker `job_id`+`slot`, dan Scheduled Job Log per grid slot
   2 detik dari `creation` <= 1; tanpa hook khusus uji di biner produksi), I2 (jumlah slot
   tereksekusi >= 30/2 - 2 - jeda pengalihan/2), I3 (tidak ada slot ganda sesudah `SIGCONT`), I4 (`karat scheduler
   disable` lalu 5 detik: nol log baru).
5. Uji `FixedClock` in-process di `karat-jobs` memikul determinisme (lease, slot atomik, `last_execution`).

Tidak ada pembanding oracle untuk dua penjadwal (oracle hidup dilarang menyalakan scheduler); semantik SJT
(`next_execution`, `cron_format`, log) dibandingkan dengan oracle lewat difftest [R:jobs 7.6]. **[GERBANG]** satu run
`execute_event` berpemulihan di oracle hidup (worker oracle menjalankan job) sebagai pembanding efek job.

**Acceptance 4** (`SPEC.md:561`): spec `e2e/tests/desk-timeline.spec.ts` (`@M5`), aman di oracle hidup (dokumen
`e2e-` bernama hash milik spec, Tag yang sudah ada `kt4-tag-a`):

- a. Admin di A: comment (editor Quill) -> muncul di timeline A dan, lewat `docinfo_update`, di browser B
  (`user_limited`, proses B) tanpa reload.
- b. Admin assign ke `user_limited` -> timeline "assigned", sidebar "Assigned To" A; B menerima notifikasi
  (`notification` realtime, lonceng) dan ToDo di `/desk/todo`.
- c. `user_limited` di B menambah tag `kt4-tag-a` -> sidebar Tags B dan A (sesudah reload) dan list view; **tidak** di
  timeline (sama dengan oracle; errata usulan timeline).
- d. `user_limited` comment + like; admin menghapus comment-nya sendiri.
- e. Pembersihan: hapus dokumen (Comment/ToDo/Tag Link ikut), tanpa Tag baru.

Difftest pendamping milik topik timeline (`write/timeline/*`, `read/timeline/*` dengan seed v5).

**Acceptance 5** (`SPEC.md:562`): `scripts/backup-cross.sh` (tahap CI baru `backup`, 5.4.4), dua arah, diferensial:

- **Oracle -> Karat**: DB sumber = `<db>_bsrc` (pristine + hasil suite write singkat yang memuat Custom Field, User
  ber-password, Password field terenkripsi, File publik/privat, sequence autoincrement, tabSeries). OE `bench --site
  <s> backup --with-files` -> berkas bench. (i) `karat restore <sql.gz> --with-public-files --with-private-files` ke
  DB `<db>_kr`; (ii) OE `bench restore` berkas yang sama ke DB `<db>_or`. Lulus bila `karat-difftest dbdiff` penuh
  `<db>_or` vs `<db>_kr` = 0 tabel berbeda, skema (`information_schema` TABLES/COLUMNS/STATISTICS) sama, manifest
  berkas site sama, `karat serve` atas `<db>_kr` lulus subset skenario baca (login password lama, getdoc dokumen
  ber-Custom Field, `get_password` field terenkripsi, unduh berkas privat).
- **Karat -> oracle**: DB sumber = DB `e2e-karat` sesudah spec (memuat DDL acceptance 1 dan User/Role acceptance 2
  yang ditulis Karat; atau `karat_difftest` akhir suite). (i) `karat backup --with-files`; (ii)
  OE `bench backup` atas DB yang sama. Keduanya di-`bench restore` di OE ke `<db>_rk` dan `<db>_rb`; lulus bila nama
  berkas mengikuti pola bench, `bench restore` tanpa prompt (header `version = 16.63.1`), dbdiff penuh `<db>_rb` vs
  `<db>_rk` = 0, skema sama, lalu `bench migrate` atas `<db>_rk` tanpa perubahan skema dan `get_doc` semua dokumen
  tabel yang berubah lulus (logika `roundtrip.sh`).
- Larangan: tidak pernah `bench backup/restore` di oracle hidup; `db_user` OE bukan `root` (restore menjalankan
  `CREATE USER IF NOT EXISTS`, `DROP DATABASE`).

### 5.2 Registri stub (`docs/stubs.md`) untuk M5

#### 5.2.1 25 baris yang ditahan gerbang M5 [K 3.7]

Kolom "Wajib": **hapus** = baris hilang; **pecah** = bagian M5 hilang, sisanya tetap dengan token > M5 dan jangkar sah;
**keputusan** = bagian M5 tidak dimiliki FR M5 manapun dan menunggu keputusan user/plan (default di kolom Tindakan).

| ID | Kelas | Bagian M5 | Pemilik | Wajib | Tindakan / catatan |
| --- | --- | --- | --- | --- | --- |
| S-HTTP-05 | D-4 | `set-maintenance-mode` (FR-CLI-10) dan perilaku `maintenance_mode` | cli | pecah | Upstream bawaan `allow_reads_during_maintenance` = **True** -> mode baca saja (`frappe.flags.read_only`, `db.begin(read_only=True)`), bukan 503 (`app.py:203-207, 224-239`) [S]; Karat kini 503 untuk semua. Port mode baca saja + CLI; sisa M6 FR-CLI-12 |
| S-HTTP-06 | D-4 | `/backups/*` (`download_backup`) | cli | pecah | Port (System Manager, Access Log `Backup`, `check_path_safety`, `send_private_file`); sisa `/.well-known` M7 |
| S-HTTP-12 | diam | Error Log snapshot respons >= 500 | jobs | hapus | [R:jobs W3]; 5xx tiruan oracle (E-18) lalu menulis Error Log lewat `deferred_insert` di kedua sisi: dbdiff butuh `save_to_db` + `settle` |
| S-HTTP-13 | D-4 | `conf.rate_limit` | auth | pecah | [R:auth W4]; sisa `monitor`/`enable_frappe_logger`/`read_from_replica` tetap pengecualian M7 (token M5 dihapus dari sel) |
| S-HTTP-21 | D-4 | (a) `add_comment`; method controller M5 lewat `run_doc_method` | timeline, customize, users, jobs | pecah | Teks (a) "M6 (method controller DocType M5/M6 ...)" salah untuk M5: `fetch_to_customize`, `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table` (Customize Form), method kelas User/SJT yang whitelisted harus nyata di M5. Sisa: `rename` M7, controller M6, (b) M6, (c) pengecualian |
| S-WWW-09 | D-4 | regex redirect Python (pengecualian, "Dihapus di" M5) | **tanpa pemilik** | keputusan | Default sesuai jadwal yang disetujui: port `fancy-regex` (+`docs/deps.md`) dengan peniruan `re.match` (jangkar awal) dan `$` Python (sebelum `\n` akhir) ±200-300 baris. Alternatif: user menjadwal ulang (M7 `SPEC.md:577` atau `Permanen (SPEC.md:74)`); stubs.md melarang menjadwal ulang hanya demi gerbang |
| S-WWW-12 | D-4 | (a) `/update-password` | users (+auth) | pecah | [R:users W19]; [R:auth 5.2] mengusulkan M6 (tautan email): bertentangan, putuskan di plan (lihat 9 Q-3). Tanpa email, `/me` tetap menautkannya (review G4 A4) |
| S-BOOT-18 | diam | `has_app_updates` (job `check_for_update`) | jobs | hapus atau jangkar ulang | [R:jobs P6] default: NoOp terjaga (nilai tetap `false` seperti oracle yang scheduler-nya mati), baris dihapus |
| S-META-02 | diam | `sync_user_settings` | jobs | hapus | [R:jobs W11] |
| S-META-09 | D-4 | keluarga `dateutil` + `sqlparse.format` (pengecualian, "M5 bersama") | **tanpa pemilik** | keputusan | Skenario `write/naming/review_dnr_sanitize_column_upper` (`milestone: M5`, reset) hanya lulus bila `sqlparse` di-port. Default sesuai jadwal: satu tahap "dateutil+sqlparse" ±1.500-2.500 baris (ADR 0003). Alternatif: user menjadwal ulang ke M7 dan skenario M5 ikut berlabel M7 |
| S-QUERY-05 | D-4 | `between` non-ISO (`dateutil`) | **tanpa pemilik** | keputusan | Skenario `read/filter_shape/between_non_ascii` (`milestone: M5`). Sama dengan S-META-09 |
| S-AUTH-03 | diam | `LoginAttemptTracker` | auth | hapus | [R:auth W2] |
| S-AUTH-10 | diam | `clear_expired_sessions`; `setup_boot_cache` | jobs | hapus | [R:jobs W11]; `setup_boot_cache` tanpa pembaca: buang kalimatnya (tidak ada perilaku teramati) atau baris baru M6 |
| S-AUTH-15 | D-4 | rate limit `send_login_link` | auth | pecah | [R:auth 5.3]; sisa email M6 |
| S-MISC-04 | D-4+diam | `deferred_insert.save_to_db`, `insert_record` | jobs | hapus | [R:jobs W11] |
| S-DOC-08 | D-4+diam | controller M5 (`SPEC.md:411`), global search (FR-JOB-1) | jobs (+users) | pecah | Antrean `global_search_queue` + `sync_global_search` (User, Contact, File, Report, KT Search Parent: skenario `write/guard/review_global_search_child` `milestone: M5`); sisa Notification/Webhook/Assignment Rule/Milestone Tracker/Workflow M6, Server Script Q1/D9, Flow Permanen |
| S-DOC-10 | D-4 | docinfo Comment tipe `Comment` (markdown), Communication, `track_views`/`track_seen` | timeline | pecah/hapus | [R:timeline 5.3]; sisa `additional_timeline_content` -> "Saat app (D-12)"; markdown2 di luar subset baris baru M6 |
| S-DOC-12 | D-4 | 14 controller `SPEC.md:411` + System Settings + Website Settings | users, customize, timeline, jobs; **System Settings dan Website Settings tanpa pemilik** | pecah | System Settings: skenario `write/file/settings_reset` belum ada (K-G2-7, harus ditulis M5); Website Settings: `write/www/login_footer_topbar` (`milestone: M5`, reset). Usul pemilik: auth (System Settings, karena FR-AUTH-7 membaca nilai itu) dan tahap kecil www (Website Settings). Sisa M6/M7 |
| S-DOC-15 | D-4 | `dateutil` jalur tulis (pengecualian, "M5 bersama") | **tanpa pemilik** | keputusan | Sama dengan S-META-09 |
| S-DOC-17 | D-4 | Attachment Queue (`SPEC.md:411`?) dan `log_error("Error Attaching File")` | jobs (Error Log) + **Attachment Queue tanpa pemilik** | pecah | Attachment Queue tidak ada di tabel controller M5 SPEC; jangkar `SPEC.md:411` di sel ini lemah. Default: port `log_error` (Error Log ber-traceback gaya Karat, DEV-37) di M5; Attachment Queue jangkar ulang M6 `SPEC.md:412` dengan alasan tertulis (keputusan plan) |
| S-DOC-18 | D-4+diam | `queue_in_background`/Submission Queue (FR-JOB-1) | jobs | pecah | [R:jobs 5.2] opsional; bila tidak: butuh keputusan (FR-JOB-1 M5 adalah jangkarnya) |
| S-DOC-19 | D-4 | `follow_created_documents` | timeline | hapus | [R:timeline 5.1 butir 7] |
| S-PERM-01 | D-4 | Tag Link, Document Follow, User Invitation, Attachment Queue | timeline (Tag Link, Document Follow); users (User Invitation); Attachment Queue = S-DOC-17 | pecah | User Invitation (FR-DESK-9 jangkar `SPEC.md:357`): tidak disebut users.md; default port hook-nya bila murah, selain itu keputusan. Sisa M6/M7/Permanen |
| S-DESK-02 | D-4 | query `role_query`, `get_applicable_for_doctype_list`, form User/Role/User Permission | users | pecah | [R:users 5.3]; sisa Report/email M6, Saat app, M7 B-1 |
| S-DESK-05 | D-4 | (a) `log_error` "Workspace Missing"/chart hilang; (b) Custom Workspace `widgets`; (c) onboarding `mark_as_completed` (enqueue) | jobs (a, c); **(b) tanpa pemilik** | pecah | (b) Custom Workspace tidak di tabel SPEC M5; default: jangkar ulang M6 `SPEC.md:412` (keputusan plan). Sisa terjemahan M7, Saat app |

Ringkas: 8 hapus (S-HTTP-12, S-BOOT-18, S-META-02, S-AUTH-03, S-AUTH-10, S-MISC-04, S-DOC-19, dan S-DOC-10 bila sisa
dipindah ke baris baru), 13 pecah, 4 keputusan (S-WWW-09, S-META-09, S-QUERY-05, S-DOC-15 = dua keputusan: regex dan
dateutil/sqlparse). Bagian tanpa pemilik yang harus diberi tahap di plan: System Settings, Website Settings, Custom
Workspace widgets, Attachment Queue, User Invitation hook, dan keluarga `dateutil`/`sqlparse`/regex.

#### 5.2.2 Baris di luar 25 yang berubah di M5

S-HTTP-02 (daftar method keluar bertambah dari semua topik), S-DOC-16 (`User.active_sessions` nyata, K-G2-8; sisa
virtual M7), S-AUTH-13 (diperluas cabang email M6 [R:auth 5.3]), S-QUERY-04 (RQ Job/RQ Worker virtual bila ditunda,
[R:jobs S-JOB-03]). Baris baru yang diusulkan topik lain wajib memenuhi aturan 5-9 dan aturan baru 5.2.3: `S-JOB-01..04`
[R:jobs 5.3], email notifikasi/markdown2/mention grup [R:timeline 5.3], hapus/rename User dan `impersonate`
[R:users 5.2]. Pengecualian biaya bernama baru (mis. `impersonate` [R:users P4]) butuh keputusan user (K-GATE2-6).

#### 5.2.3 Gerbang `KARAT_STUB_GATE=M5` dan perubahan `stub_registry`

Yang otomatis berubah saat `ci.sh` bawaan menjadi M5: aturan 6 menolak token `M5` (25 baris di atas). Yang perlu
ditambah (usulan K-AC-2):

1. **Jangkar sadar milestone (aturan 7b)**: `Rentang` di `SPEC_SAH` diberi milestone butir (`329-330` M5, `355-357`
   M5, `358-361` M6, `363-369` M5, `370` M6, `381-402` campuran per baris: `392`/`396`/`397` M5 sisanya M6, `404-409`
   kepala, `411` M5, `412` M6, `552-563` M5, `564-576` M6, `577-580` M7, `77-83` M7, `34`/`45` M6/Q1, `73-74`/`460`
   permanen). Di gerbang n, rujukan hanya sah bila milestone butirnya > n (atau permanen/D-12). Contoh yang lolos hari
   ini tetapi harus ditolak sesudah M5: "M6 (`SPEC.md:411`)".
2. Penanda `SPEC_SAH` tetap dikunci `rentang_spec_masih_memuat_penandanya` (SPEC tidak berubah di M5).
3. Uji negatif registri uji: baris "M6 (SPEC.md:411)" gagal di `KARAT_STUB_GATE=M5`, lolos di M4.
4. `check-m5-docs.sh` (pola `check-m4-docs.sh`): bagian wajib `docs/m5/report.md`, status acceptance 1-5, angka
   registri, `CLAUDE.md`, errata baru, pengecualian baru (bila ada) di ADR 0003.

### 5.3 Fixture v5

#### 5.3.1 Isi (gabungan kebutuhan topik; semua di modul baru `Karat Fixtures V5`, seed `kt5-*`, tanpa logika controller)

| # | Isi | Untuk | Sumber |
| --- | --- | --- | --- |
| F1 | DocType `KT Customize` (hash; Data, Int, Select, Link KT Simple, Check, Date; 3 baris seed `kt5-cust-*`) + child `KT Customize Row` | acceptance 1 (Customize Form tidak menyentuh DocType lain), ADD COLUMN pada tabel berisi, unique gagal pada data duplikat | topik ini, [R:customize] |
| F2 | Kustomisasi bawaan pada DocType v5 terpisah `KT Customized` (hash): Custom Field Data `in_list_view`, Custom Field Int `search_index`, Custom Field Select, Custom Field di child; Property Setter label, `hidden`, `reqd`, `options` Select, `default`, `field_order`, properti DocType (`search_fields`, `sort_field`, `title_field`) | jalur baca meta gabungan di oracle hidup tanpa DDL (`read/customize/*`), uji bolak-balik/backup memuat kolom kustom | topik ini (3.1: snapshot v4 tanpa kustomisasi KT) |
| F3 | User `user_sysmgr@example.com` (System Manager + KT User, API key) | cabang non-Administrator Role Permission Manager | [R:users 5.4] |
| F4 | Role `KT Manager` (desk_access 1, tanpa user/DocPerm), `KT Custom Role` (`is_custom` 1) | add/update/remove rule tanpa menyentuh `KT User` | [R:users 5.4] |
| F5 | DocType `KT Perm Target` (hash, permlevel 0/1, Link KT Simple) | skenario RPM `reset` | [R:users 5.4] |
| F6 | User `user_lockout@example.com` (KT User) | penguncian login, `change_password` (reset) | [R:auth 5.4] |
| F7 | KT Types `kt5-badtoken` (`__Auth` terenkripsi key lain) | `get_password` `InvalidToken` baca saja | [R:auth 5.4] |
| F8 | Dokumen timeline `kt5-timeline-1` (KT Simple: Comment tipe `Comment` HTML/markdown, published, milik `user_limited`, Like, ToDo Open/Closed/Cancelled, DocShare everyone, Version), `kt5-timeline-2` (Communication + Link + File) | timeline baca di oracle hidup | [R:timeline 5.4] |
| F9 | User `user_follow@example.com` (`document_follow_notify`, `follow_*`), user ber-Notification Settings `enabled` 0 | follow, notifikasi | [R:timeline 5.4] |
| F10 | DocType dengan field `assigned_to` (Link User) dan DocType tanpa `track_changes` | assign/remove, toast follow | [R:timeline 5.4] |
| F11 | Opsional: Role Profile `KT Profile`, Session Default `KT Simple`, User Group | `populate_role_profile_roles`, bug J2, mention grup | [R:users, timeline] |
| F12 | Opsional: DocType `KT Queued Submit` (`queue_in_background`) | hanya bila S-DOC-18 dibuka | [R:jobs 5.4] |

Larangan isi: **tidak ada `scheduler_events`** di `hooks.py` karat_fixtures (migrate oracle menyisipkan SJT baru tanpa
padanan Rust [R:jobs 5.4]); tidak ada Email Account; System Settings tidak berubah; Tag baru tidak perlu (`kt4-tag-a/b`
sudah ada); counter dan DNR v4 tidak bergeser (DocType v5 bernama hash, tanpa seri/DNR baru, supaya
`counter-doctypes.txt` tidak bertambah kecuali memang disengaja).

User baru di fixture menulis Notification Settings saat `/desk` pertama (preseden `user_nosettings`, M4-D4 g): seed v5
membuat Notification Settings untuk setiap user baru kecuali yang sengaja tanpa, supaya user itu boleh dipakai di
oracle hidup shared. **[GERBANG]** verifikasi bahwa login pertama `user_sysmgr`/`user_lockout`/`user_follow` tidak
menulis apa pun selain sesi/Activity Log.

#### 5.3.2 Prosedur (pola G1 M4, `docs/m4/handoff-s02.md` bagian 4)

1. **Uji kering tanpa oracle hidup** (agen fixture, kapan saja): image kandidat `karat-oracle:v16.63.1-fx5rc`, DB
   salinan v4, Redis sementara, container `--rm`, `bench migrate` + `worker --burst` dua kali independen, verify-v5,
   snapshot ke scratch (handoff-s02 4.4). Pola OE riset ini dipakai ulang (3.2).
2. **Jendela eksklusif G1-M5** (agen gerbang, 45-60 menit + `ci.sh full`, batal > 2 jam): `oracle_window_begin
   G1-fixture-v5`, simpan image v4 (`docker tag ...-v4`), `restore_oracle` (v4), rebuild lapis fixture
   (`oracle/build.sh`), `make oracle-up`, `bench migrate` (patch `seed_v5`), tunggu antrean kosong (job `create_contact`
   tiap user baru), Error Log baru = 0, `verify-v5.sql` = 0, `FORCE=1 scripts/snapshot.sh`, uji pemulihan sekali,
   DB Karat gerbang, rekam ulang boot/korpus Desk, matrix + `gen`, `counter-doctypes`, `seed-docs`, `gen-data` E2E,
   `ci.sh full`, `oracle-final`, `oracle_window_end`, commit satu tahap.
3. **Jalan kembali ke v4** sama dengan 4.3 handoff-s02 (tag image v4, snapshot v4 dari git, tanpa migrate).

#### 5.3.3 Dampak artefak

| Artefak | Perubahan |
| --- | --- |
| `fixtures/snapshot.sql.gz` | DocType v5, kolom kustom F2 (DDL di dalam snapshot, bukan di uji), user/role baru, dokumen seed; tabel baru = DocType baru |
| `fixtures/files.tar` + `files-v5.sha256` | bertambah berkas lampiran Communication F8 (bila ada); `finalize_oracle`/`karat-env.sh` memilih manifest terbaru (`sort -V`, sekarang hanya `verify-v*.sql`; `FILES_SHA` bawaan `files-v4.sha256` harus dijadikan pilihan terbaru) |
| `fixtures/verify-v5.sql` | 92 cek v1-v4 + cek v5 (meta DocType v5, kolom kustom ada beserta tipe dan index, Property Setter, user/role/Has Role, Notification Settings user baru, dokumen timeline, counter v4 tetap) + `JUMLAH BEDA` |
| `crates/karat-difftest/data/seed-docs.txt` | dokumen `kt5-*` dan tabel baru (Comment, ToDo, Communication, Custom Field, Property Setter, Role, User baru) masuk penjaga seed; **perluasan penjaga seed C-3** (5.5) supaya kolom `_liked_by`/`_comments`/`_user_tags`/`_assign` ikut ringkasan |
| `crates/karat-difftest/data/counter-doctypes.txt` | tetap bila v5 tanpa seri/DNR/autoincrement baru; bangkitkan ulang dan `--check` |
| `crates/karat-difftest/matrix/read-meta.yaml` | DocType v5 ditambah (urut code point), `gen` + `gen --check` |
| `crates/karat-desk/data/boot-administrator.json`, `tests/data/**` | rekam ulang (`record-boot.sh`, `record-page-desktop.sh`, `record-nav-corpus.sh`) |
| `e2e/tests/data/**` | `npm run gen-data` (DocType v5 yang terbaca KT User) |
| `docs/difftest.md`, `CLAUDE.md` | bagian "Data fixture (snapshot v5)", user dan aturan pakai baru |
| `scripts/harness.sh` | `FILES_SHA` bawaan, `flush_oracle_cache` tidak berubah |

### 5.4 Harness

#### 5.4.1 Isolasi DDL (usulan K-AC-3: reset sadar-skema per skenario, bukan snapshot skema terpisah)

Opsi yang ditimbang:

| Opsi | Cara | Biaya | Putusan |
| --- | --- | --- | --- |
| A. Pulihkan seluruh DB per skenario DDL | `restore_oracle` + impor Karat (±41 detik per sisi per skenario [OE 3.2]) | ±1,5 menit x jumlah skenario DDL (±15) = ±20 menit | ditolak (anggaran 45 menit) |
| B. Reset sadar-skema | `reset_db` membandingkan `information_schema` (TABLES, COLUMNS, STATISTICS) target vs pristine selain checksum; tabel yang skemanya beda: `DROP TABLE` + `CREATE TABLE t LIKE <pristine>.t` + `INSERT ... SELECT`; tabel yang tidak ada di pristine: `DROP`; yang hilang: `CREATE LIKE` + isi; SEQUENCE di-`RESTART WITH` | 0,12 detik untuk tabel KT Simple yang diubah kolom + index, hasil skema dan checksum = pristine [DB 3.5] | **dipilih** |
| C. DB terpisah per skenario DDL (`CREATE DATABASE ... ` dari pristine) | butuh oracle hidup menunjuk DB lain: tidak mungkin tanpa mengubah config oracle | - | ditolak |

Rincian B:

- Dipakai di **kedua** sisi (oracle saat `DIFFTEST_RESET=all`, Karat selalu). Sisi oracle sesudah reset: `FLUSHALL`
  cache oracle sudah dilakukan (meta Frappe di Redis dan `client_cache` terinvalidasi). **[GERBANG]** verifikasi bahwa
  sesudah reset skema, `getdoctype` oracle tidak lagi memuat field kustom (tidak ada meta basi di worker gunicorn).
- Skenario yang menjalankan DDL wajib `isolation: reset` dan ditandai `ddl: true` (validasi `--check`: skenario
  `shared` yang memanggil `save_customization`/insert Custom Field/Property Setter ubah kolom ditolak).
- dbdiff skenario untuk skenario `ddl: true`: "sebelum" tidak dibaca dari transaksi snapshot (ERROR 1412 untuk
  `MODIFY`) tetapi dari DB pristine (skenario reset selalu mulai dari pristine); baris dibandingkan per kolom gabungan
  (kolom yang tidak ada di sisi sebelum = kolom baru, dilaporkan lewat dbdiff skema, bukan sebagai baris berubah).
- Segmen dbdiff penuh sebelum reset juga membandingkan skema (5.4.2), karena index tidak mengubah checksum.

#### 5.4.2 dbdiff skema

- `karat-difftest dbdiff --schema` dan langkah `dbdiff (skema)` di skenario `ddl: true`: dump `information_schema`
  terurut (format `roundtrip.sh:schema_dump`: TABLES engine/row_format/collation/create_options/comment, COLUMNS
  posisi/tipe/nullable/default/charset/collation/key/extra/comment, STATISTICS index/urutan/kolom/unique/sub_part/
  type), nama DB dinormalisasi. Lulus bila sama persis oracle vs Karat (NFR-7 "nol selisih skema").
- Dipakai juga oleh dbdiff penuh (titik utama dan segmen sebelum reset), reset (5.4.1), backup (5.4.4), dan
  `roundtrip.sh` yang diubah: langkah 1 membandingkan skema `karat_difftest` dengan skema DB oracle sesudah suite
  yang sama (bukan pristine); langkah migrate tetap "tanpa perubahan skema".
- Uji unit: kolom beda tipe, beda default, index hilang, unique vs non-unique, urutan kolom (ALTER ADD COLUMN selalu
  di ujung: posisi harus sama), TABLE_COMMENT.

#### 5.4.3 Multi-proses scheduler dan worker

- `scripts/difftest.sh` dan `scripts/e2e-karat.sh` menyalakan `karat worker` untuk DB yang sama (log masuk atribusi
  H5 dan H9) [R:jobs 5.5 butir 1]; `karat_jobs_idle` sebelum `settle`/checksum/reset [R:jobs 5.5 butir 2].
- Uji acceptance 3 (5.1) di tahap baru `jobs` atau di tahap `rust` sebagai uji integrasi bertanda `#[ignore]` yang
  dijalankan `ci.sh` dengan biner build: ±40 detik, DB pribadi `<KARAT_CI_DB>_sched`, port tidak dipakai (scheduler
  tidak membuka port), Redis Karat prefix DB itu.
- Penjadwal **tidak boleh** jalan di harness difftest/E2E biasa (penjaga: `enable_scheduler` 0 di snapshot; uji
  memastikan `karat schedule` menolak site tanpa scheduler aktif kecuali `--force` uji).

#### 5.4.4 Uji backup (acceptance 5)

- Tahap CI baru `backup` sesudah `e2e-karat` (sumber Karat = DB E2E sesudah spec acceptance 1/2, yang memuat DDL dan
  User/Role tulisan Karat; alternatif `karat_difftest` akhir suite bila urutan serial dipilih): OE dari image oracle (pola
  `roundtrip.sh`: `--network host`, Redis sementara di port bebas, sites sementara, `--rm`, penjaga waktu), DB
  `<db>_bsrc/_kr/_or/_rk/_rb` di MariaDB oracle, user DB khusus per DB (bukan root), dibuang di trap.
- Waktu terukur: OE siap ±4 detik sesudah DB ada [OE]; tiap impor ±40 detik (snapshot 344 KB gz) -> ±4 impor +
  2 backup + 2 restore bench + migrate ±2-3 menit. Bisa paralel dengan `e2e-karat` (tidak menyentuh oracle hidup).
- Tidak pernah menyentuh oracle hidup: aman dijalankan agen pengembangan tanpa jendela.

#### 5.4.5 E2E admin

- `e2e/scripts/run-tagged.sh`: kembalikan mode laporan untuk `@M5` selama gerbang M4 (`--grep-invert @M5` bergerbang,
  `--grep @M5` laporan bila `TARGET=karat` dan `KARAT_MILESTONE` < M5); di oracle `@M5` selalu bergerbang.
- Helper baru: `requireRestoredRun()` (pengganti konstanta lokal `RESTORED_RUN` di `desk-user-limited.spec.ts`),
  `secondBrowser(user, url=KARAT_URL_B)`, `eventually(fn, {timeout: 2000, interval: 50})` yang mencatat latensi,
  `allowSocketIo404` hanya untuk OE (`E2E_TARGET_KIND=oe`).
- Spec yang menulis User/Role/DDL membersihkan sendiri bila target bukan run berpemulihan tidak mungkin (DDL tidak bisa
  dibatalkan), maka `test.skip(!restored)` untuk oracle; Karat selalu jalan (DB dipulihkan `e2e-karat.sh`).
- Target OE untuk agen: `E2E_TARGET_KIND=oe ORACLE_URL=http://oe.localhost:<port>` (pola `pw/acc1.js`).

#### 5.4.6 Waktu CI (anggaran 45 menit, K-GATE2-12)

| Tambahan M5 | Perkiraan | Catatan |
| --- | --- | --- |
| Skenario baru semua topik (±90-120, ±25-35 `reset`) | +6-9 menit di `difftest` | reset ±(2 checksum + pemulihan tabel) |
| dbdiff skema di segmen dan skenario DDL | +0,3-0,5 menit | dump `information_schema` 337 tabel (7.325 baris TABLES/COLUMNS/STATISTICS) 0,12 detik per DB [DB 3.5] |
| Spec E2E M5 (4 spec, dua target) | +2-3 menit | paralel dengan `rust`/`difftest` |
| Tahap `jobs` (acceptance 3) | +0,7 menit | DB sendiri, paralel dengan `difftest` |
| Tahap `backup` (acceptance 5) | +2-3 menit | sumber Karat = DB `e2e-karat` sesudah spec (memuat DDL acceptance 1 dan User/Role acceptance 2), jadi berjalan sesudah `e2e-karat` dan paralel dengan sisa `difftest`; tidak menyentuh oracle hidup |

Tanpa optimasi: 41,4 menit (rata-rata penutupan M4) + 9-14 menit = 50-55 menit, **melewati 45**. Optimasi CI M5
(K-GATE2-12) wajib di awal M5, bukan di akhir: (1) pemulihan pristine sekali per segmen dbdiff (report M4 bagian 8
butir 2); (2) sisi oracle self-check dan oracle-vs-Karat berbagi satu pemulihan bila urutan mengizinkan; (3) `jobs`
dan `backup` paralel dengan `difftest` (DB sendiri, tanpa oracle hidup); (4) DB uji tambahan (OE, `_sched`, backup) dipakai ulang lewat reset
sadar-skema (±0,1 detik per tabel berubah [DB 3.5]) alih-alih dibangun ulang: membangun DB dari pristine lewat `CREATE
TABLE LIKE` + `INSERT SELECT` untuk 337 tabel butuh 35 detik, hampir sama dengan `gunzip | mariadb` (±41-50 detik),
karena biayanya ada di DDL pembuatan tabel [DB 3.5]. Topik `ci` (agen lain) memegang rinciannya.

### 5.5 Carry-over M4 untuk review pembuka M5

| Butir | Asal | Status / tindakan M5 |
| --- | --- | --- |
| A7 sapuan E-15 Desk penuh (nol 501/`Karat M1:`/5xx khusus Karat), termasuk tombol custom form DocType inti (`run_doc_method`) dan halaman www yang ditautkan (`/me` -> `/update-password`, `/third_party_apps`) | review-g4 6 | Review pembuka M5 mengulang sapuan; M5 menambah banyak tombol custom (User: Reset Password, Change Password, Set User Permissions; Role; Customize Form: Reset/Trim Table; SJT: Execute/Skip). Daftar tombol ke spec sapuan |
| B1 dekoder PDF dan biaya pemindai | review-g4 6 | tetap; tidak terkait fitur M5; diperiksa ulang di review pembuka |
| B2 pemindai PDF vs pypdf (PDF buatan) | review-g4 6 | tetap; Communication (F8) bisa membawa lampiran PDF: pastikan lampiran seed bukan PDF eksotis |
| B3 port soup (B-4/B-5 M7) | review-g4 6 | M5: markdown Comment (timeline) dan `sanitize_html` Comment memakai jalur HTML: tambah korpus paritas untuk konten Quill |
| B4 413 chunked (B-3 M7) | review-g4 6 | tetap; backup `/backups/*` (S-HTTP-06) besar: pastikan unduh, bukan unggah |
| B8 paritas PIL `strip_exif_data` (B-6 M7) | review-g4 6 | tetap; foto `user_image` (My Settings) melewati jalur ini |
| Kelas flake "bool/int sebagai nama" (`delete_items` item `true`, MariaDB `'1abc' = 1`) | S18b, report 7.2/7.3 | DEV-46 tahap pertama M5 [R:auth W1]; review pembuka mencari jalur lain yang mengikat nilai bukan-str ke kolom teks `name` (filter `name = true`, `get_value` name bool, `frappe.client.get` name int) |
| Race antar-tes cache Redis di biner uji paralel (`boot_db.rs`) | S18b `2942af9` | M5 menambah banyak uji DB yang menyentuh `roles`/`bootinfo`/`user_permissions`: wajib prefix Redis per tes (site acak, pola `two_process.rs`) atau serial; masuk daftar periksa review |
| Race list view spec (`doctype_subscribe` sebelum muatan pertama) | S18b `ec8d148` | Pola "tunggu muatan list pertama" wajib di semua spec M5 yang menunggu `list_update`; helper `waitListLoaded()` |
| Galat transport socket.io oracle di luar CONNECT, dua nama hash seluruhnya angka, awalan waktu | handoff-wave4 8.6 | tetap batas diketahui; M5 menambah nama hash (Custom Field bukan hash, tetapi Comment/ToDo/Tag Link/Permission Log hash): peluang tetap |
| Penjaga seed buta tulisan tanpa `modified` (C-3) dan `CI=1` mematikan penjaga Playwright (C-4) | review-g4 C-3/C-4 (M7) | **Tarik C-3 ke M5**: alur timeline menulis `_liked_by`/`_comments`/`_user_tags`/`_assign` tanpa mengubah `modified` (`frappe.db.set_value(..., update_modified=False)`) di dokumen yang bisa saja seed; C-4 tetap M7 |
| K-G2-8 `active_sessions`/My Settings | K-GATE2-9 | M5 wajib (users W2); spec acceptance 2 langkah f |
| DEV-46 | K-GATE2-10 | tahap pertama M5 |
| GHSA (DEV-25/42/45/46) | K-GATE2-11 | di luar repo (ORCH/user); M5 menambah kandidat dari topik lain (mis. DEV-48 RQ Worker [R:jobs P4]) |
| Inventaris notice pustaka yang ditiru (gunicorn, nginx, MarkupSafe, PyPika, dll.) | K-GATE2-14 | butir terbuka M5; M5 menambah port zxcvbn, croniter, markdown2, daftar `pytz`, dan (bila diputuskan) dateutil/sqlparse: notice per ADR 0006 B |
| Visibilitas repo publik vs Q4 | K-GATE2-15 | tidak ada push sampai user konfirmasi: `ci.sh full` M5 tetap lokal (ADR 0001) |
| Waktu CI 45 menit + optimasi | K-GATE2-12 | 5.4.6 |
| Pembersihan manual K-G4-6 | report 12 | tindakan user |

Butir M7 yang menyentuh area M5 (dari K-G3-11 dan review G4):

- **B-1 review G2 (`Lookup::Other`)**: S-DESK-02 bagian M7; query M5 baru (`role_query`, `get_applicable_for_doctype_list`)
  masuk registri query Rust, tidak lewat `Lookup::Other`. Tetap M7.
- **P4 S13 `parse_json`, posisi galat `json_loads`**: `add_comment`/`assign_to.add` (`args` JSON) dan
  `save_customization` (dokumen JSON besar) memakai `parse_json`: pesan galat JSON rusak tampak di respons. Usul:
  skenario JSON rusak M5 membandingkan `exc_type` saja; perbaikan posisi tetap M7.
- **B-4 `karat_db::table_name` nama berawalan `__`**: backup/restore menyentuh `__Auth`, `__global_search`,
  `__UserSettings` sebagai tabel mentah: pastikan jalur backup Karat tidak lewat `table_name` DocType.
- **C-3** (di atas): ditarik ke M5. **B-3/B-5/B-6, C-4**: tetap M7.

### 5.6 Boleh ditunda

| Bagian | Ke | Jangkar | Alasan |
| --- | --- | --- | --- |
| E2E acceptance 1/2 di oracle hidup di luar run berpemulihan | tidak dijadwalkan | M4-D4 b | DDL/User/Role tidak bisa dibatalkan di oracle hidup; OE menggantikan untuk pengembangan |
| Proses socket.io di OE (`node socketio.js`, `DEV_SERVER`) | tidak dijadwalkan | - | Acceptance 1/2 tidak butuh realtime; acceptance 4 (realtime) aman di oracle hidup |
| Dua penjadwal pada oracle sebagai pembanding acceptance 3 | tidak dijadwalkan | - | Oracle hidup dilarang menyalakan scheduler; upstream hanya satu `bench schedule` |
| Backup terenkripsi (`encrypt_backup`, gpg) dan backup partial | M6 | FR-CLI-11 `SPEC.md:398` (backup sebelum migrate) | Fixture `encrypt_backup` 0; nama `-enc` dan `partial-restore` cukup D-4 berjangkar |
| `bench restore` dengan `--install-app` / app hilang (`remove_missing_apps`) | M6 | FR-CLI-8 `SPEC.md:395` | App di binary baru M6 |

## 6. Jebakan, kasus tepi, bug upstream

### 6.1 Harness dan DDL

1. **DDL meng-commit implisit** (dan `updatedb` meng-commit eksplisit sesudah sync [R:customize 2.6]): rollback
   request tidak membatalkan Custom Field/kolom. Skenario DDL tidak pernah `shared`, dan oracle hidup hanya menerima DDL
   di run berpemulihan.
2. **Index tidak mengubah `CHECKSUM TABLE`** [DB 3.4]: reset dan dbdiff penuh yang hanya berbasis checksum buta
   terhadap `search_index`/`unique`/`ADD UNIQUE INDEX IF NOT EXISTS`. Wajib dbdiff skema.
3. **`MODIFY COLUMN` membangun ulang tabel** -> pembaca `CONSISTENT SNAPSHOT` yang dibuka sebelum DDL mendapat ERROR
   1412 [DB 3.4]. `ADD COLUMN` instan lolos tetapi "sebelum" memuat kolom baru bernilai bawaan, sehingga perubahan
   skema tidak terlihat sebagai perubahan baris (benar secara isi, tetapi skema harus dibandingkan terpisah).
4. **MDL**: transaksi yang sudah membaca tabel menahan MDL bersama sampai selesai; `ALTER TABLE` menunggu
   (`@@lock_wait_timeout` server 86400 detik = 1 hari) [DB 3.4]. Koneksi snapshot dbdiff tidak boleh membaca tabel apa pun
   sebelum langkah skenario selesai; koneksi bocor yang `Sleep` dengan transaksi terbuka (pola `kill_idle_trx`
   `restore_oracle`) bisa membuat `save_customization` menggantung di kedua sisi. Upstream sama (tanpa timeout DDL);
   Karat meniru, tetapi harness wajib memutus koneksi idle-in-transaction miliknya sebelum skenario DDL.
5. **Custom Field dihapus, kolom tetap** (`custom_field.py:on_trash` tanpa DROP) [S]: "membersihkan" skenario DDL
   dengan menghapus Custom Field tidak memulihkan skema; hanya reset sadar-skema atau `trim_table`.
6. **Kolom ditambah di ujung tabel** (`ALTER ... ADD COLUMN` tanpa `AFTER`) [OE 3.2]: `ORDINAL_POSITION` ikut
   dibandingkan; urutan dua field yang ditambah sekaligus mengikuti urutan `updatedb` (urutan field meta) [R:customize].
7. **Meta basi di worker gunicorn oracle sesudah reset skema**: cache meta oracle di `client_cache` (TTL lokal 10
   menit) dibuang lewat invalidasi Redis; `FLUSHALL` reset seharusnya memicunya. **[GERBANG]** verifikasi sekali di
   jendela (getdoctype sesudah reset tidak memuat field kustom).

### 6.2 "Langsung berlaku"

8. Upstream tidak menjamin invalidasi meta lintas proses sub-detik (`ClientCache` docstring) [S]; uji yang menuntut
   "request pertama" untuk Custom DocPerm akan flaky **di oracle**. Batas 2 detik (2.2) berlaku untuk kedua target.
9. Mencabut role desk terakhir, menonaktifkan user, atau mengubah `user_type` mengakhiri sesi [OE 3.3]: uji
   pencabutan role harus mempertahankan `KT User` supaya yang diukur adalah izin, bukan sesi.
10. Boot Desk tab B tidak berubah tanpa reload (sidebar, `can_read`): uji Desk yang menunggu DocType baru muncul di
    sidebar harus `page.reload()`; yang "langsung" hanya API dan form/list yang dimuat ulang.
11. Revoke yang terlambat adalah kebocoran izin (keamanan). Bila Karat melampaui batas karena pub/sub tertunda,
    jangan longgarkan batas: tambah pemeriksaan epoch sinkron per request (mis. satu `GET <db>|karat:meta_epoch`) dan
    catat biaya NFR-2.

### 6.3 Acceptance 5

12. **Header versi**: `is_downgrade` membandingkan `version` header dengan `frappe.__version__`; versi lebih tinggi ->
    `click.confirm(abort=True)` -> restore non-interaktif batal (`commands/site.py:restore_backup`) [S]. Karat
    menulis `version = 16.63.1` (versi upstream yang dipatok, bukan versi Karat) dan `branch`.
13. **gzip multi-anggota** (header + dump di-append) dan **tar `--strip 2`** (`./<site>/public/files/...`) [S].
14. **`validate_database_sql`** hanya `zgrep -m1 __Auth`: dump Karat wajib memuat tabel `__Auth` (bukan hanya tabel
    `tab*`); `__global_search`, `__UserSettings`, sequence `*_id_seq` (KT AutoInc) ikut agar dbdiff = 0.
15. **Restore membuat user DB**: `CREATE USER IF NOT EXISTS '<db_user>'@'<host sesi root>'` lalu `GRANT`; dari host,
    sesi root terlihat sebagai `10.0.2.1` (gateway docker) [DB: klien host dengan password salah mendapat `ERROR 1045
    Access denied for user 'root'@'10.0.2.1'`].
    `db_user` = `root` di site_config OE akan membuat akun `root@10.0.2.1` baru dengan password site: dilarang.
16. **Restore menimpa `enable_scheduler`** dengan keadaan site sebelum restore (`_is_scheduler_enabled` lalu
    `toggle_scheduler`) [S]: `karat restore` harus meniru (dbdiff `tabSingles` akan menangkapnya).
17. **`site_config.json` tidak ditimpa** bila sudah ada (`make_site_config`); `encryption_key` sumber ada di
    `-site_config_backup.json`, bukan di DB. Restore ke site Karat baru harus memakai key sumber, kalau tidak
    `__Auth encrypted=1` dan field Password tidak terbaca (FR-AUTH-6).
18. `mariadb-dump --single-transaction --quick --lock-tables=false` (`database/__init__.py:get_command`) [S]; dump
    11.x diawali baris sandbox `/*M!999999\- enable the sandbox mode */` yang klien lama tolak; restore memakai klien
    di image oracle (sama versinya), jadi aman di uji, tetapi catat untuk restore ke MariaDB lama (M6/M7).

### 6.4 Acceptance 3 dan 4

19. Upstream dua `bench schedule` bisa meng-enqueue ganda (dedup `job_id` tidak atomik) [R:jobs]: ini bukan perilaku
    yang ditiru; acceptance 3 adalah syarat tambahan SPEC (FR-JOB-3 "lock Redis"), bukan paritas.
20. Uji berbasis waktu nyata di server bersama layanan produksi: invarian keras hanya I1/I3/I4; I2 bertoleransi
    (jeda pengalihan). Determinisme dipikul uji `FixedClock` [R:jobs 8.4].
21. Tag tidak di timeline upstream [R:timeline 5.6]: spec yang menunggu tag di timeline akan gagal di oracle; itu
    berarti spec salah, bukan oracle.
22. `assign_to.add` mengirim notifikasi lewat job (`make_notification_logs` enqueue) [R:timeline 5.2]: di oracle worker
    RQ menjalankannya asinkron; spec menunggu lonceng dengan `eventually`, bukan sekali cek.

### 6.5 Keamanan (usul tiru atau DEV)

- Tidak ada bug keamanan upstream baru yang ditemukan topik ini. Kandidat dari topik lain (RQ Worker DEV-48
  [R:jobs P4], `get_fields_label` kebocoran label [R:customize 2.1]) diputuskan di topiknya; preseden fail-safe DEV-25/
  42/45/46 berlaku.
- Celah harness yang menyentuh keamanan uji: penjaga seed C-3 (ditarik ke M5, 5.5).

## 7. Usulan desain, skenario difftest, E2E, unit test

### 7.1 Harness di atas crate dan skrip yang ada

| Komponen | Tempat | Isi |
| --- | --- | --- |
| Dump skema | `crates/karat-difftest/src/schema.rs` (baru) | `SchemaDump::load(pool, db)` dari `information_schema` (TABLES/COLUMNS/STATISTICS, urut, nama DB dinormalisasi), `diff(a, b) -> Vec<SchemaDelta>` (tabel +/-, kolom +/-/ubah per atribut, index +/-/ubah); dipakai dbdiff, reset, `roundtrip`, backup |
| Reset sadar-skema | `dbdiff.rs:reset_db` | sesudah checksum: `SchemaDump` target vs pristine; `DROP` + `CREATE TABLE LIKE` + `INSERT SELECT` untuk tabel yang skemanya beda, tabel ekstra di-`DROP`, tabel hilang dibuat; verifikasi akhir checksum **dan** skema; hapus galat "himpunan tabel berbeda (DDL?)" menjadi jalur pemulihan |
| Skenario DDL | `scenario.rs` (`ddl: bool`), `--check` | `ddl: true` wajib `isolation: reset`; pemeriksa statis menolak langkah `save_customization`/insert Custom Field/Property Setter (prop kolom) di skenario tanpa `ddl` |
| dbdiff skema | `runner.rs`, `suite.rs` | langkah `dbdiff (skema)` untuk `ddl: true`; dbdiff penuh (titik utama + segmen) ikut skema; "sebelum" dari pristine untuk `ddl: true` |
| Subperintah | `karat-difftest schema --oracle-db .. --karat-db .. [--pristine]` | dipakai `roundtrip.sh` dan `backup-cross.sh` |
| OE | `scripts/oe.sh` (`up`, `down`, `exec`, `url`) (baru, dari `oe-up.sh` riset + `roundtrip.sh`) | DB `<db>_oe` dibangun sekali dari snapshot (±35-50 detik) lalu dipakai ulang dengan reset sadar-skema, user DB khusus, Redis sementara di port bebas, `bench --site <s> serve --port <p> --noreload`, aset `var/assets` baca saja, penjaga waktu, `down` lewat berkas penjaga; port wajib dari env agen (**bukan** tebakan, lihat 9) |
| Backup silang | `scripts/backup-cross.sh` (baru) | 5.1 acceptance 5; memanggil `karat backup/restore`, `scripts/oe.sh exec bench ...`, `karat-difftest dbdiff` + `schema`, `files_manifest` |
| Dua penjadwal | `scripts/sched-twoproc.sh` atau `crates/karat-jobs/tests/two_scheduler.rs` | 5.1 acceptance 3 |
| Uji bolak-balik | `scripts/roundtrip.sh` | langkah 1: skema `karat_difftest` vs skema DB oracle sesudah suite (`DIFFTEST_ORACLE_DB`), bukan pristine |
| CI | `scripts/ci.sh` | gerbang bawaan M5 saat penutupan; tahap `jobs` (DB sendiri, paralel dengan `difftest`) dan `backup` (sesudah `e2e-karat`, paralel dengan sisa `difftest`); `check-m5-docs.sh` di tahap `rust`; optimasi K-GATE2-12 |
| E2E | `e2e/scripts/run-tagged.sh`, `e2e/tests/helpers.ts` | mode laporan `@M5` di gerbang < M5 (Karat); `requireRestoredRun`, `secondBrowser`, `eventually`, `waitListLoaded`, izin galat socket.io khusus OE |
| Registri | `crates/karat-cli/tests/stub_registry.rs` | aturan 7b jangkar sadar milestone (5.2.3) + uji registri |
| Penjaga seed | `crates/karat-difftest/src/guard.rs` | ringkasan seed memuat `_liked_by`, `_comments`, `_user_tags`, `_assign` (C-3) |

### 7.2 Skenario difftest milik topik acceptance/harness

Skenario fitur milik topik masing-masing ([R:customize], [R:users 7], [R:jobs 7.6], [R:timeline 7.2], [R:auth 7]).
Yang di bawah menguji harness dan fixture:

| Berkas | Isi singkat | Isolasi |
| --- | --- | --- |
| `write/harness/ddl_reset.yaml` | Administrator: insert Custom Field Data pada `KT Customize` (DDL), getdoctype memuat field, `dbdiff (skema)` sama oracle/Karat | reset, `ddl: true` |
| `write/harness/ddl_reset_after.yaml` | Skenario reset berikutnya: getdoctype `KT Customize` tanpa field tadi, skema = pristine (bukti reset sadar-skema di kedua sisi) | reset |
| `write/harness/ddl_index.yaml` | Custom Field Int `unique` (dua statement DDL [R:customize]) dan Property Setter `search_index` lewat `save_customization`: hanya index berubah; dbdiff skema menangkap, checksum tidak | reset, `ddl: true` |
| `write/harness/ddl_modify.yaml` | Customize Form ubah `length` Data 140 -> 200 dan Data -> Small Text (`MODIFY`, bangun ulang): dbdiff tanpa ERROR 1412 | reset, `ddl: true` |
| `read/customize/meta_merged.yaml` | Seed v5 F2: `getdoctype` `KT Customized` (Administrator, `user_limited`, `user_perm`), `reportview.get` dengan field kustom di `fields`/`filters`/`order_by`, `frappe.client.get_value`, `search_link` dengan `search_fields` kustom, `get_list_settings` | shared |
| `read/fixture/v5_users.yaml` | Login dan `get_logged_user` `user_sysmgr`, `user_follow`, `user_lockout` (cookie dan token), boot `/desk` tidak menulis Notification Settings (dbdiff) | shared (bila 5.3.1 terpenuhi; selain itu reset) |
| `write/harness/settle_job_karat.yaml` | Pasangan `write/harness/settle_job` untuk worker Karat (`karat_jobs_idle`) | shared |

Perkiraan: 7 skenario, ±35-45 langkah.

### 7.3 E2E Playwright (milik topik ini; spec fitur lain di topiknya)

| Spec | Langkah | Target |
| --- | --- | --- |
| `desk-customize.spec.ts` (`@M5`) | 5.1 acceptance 1 a-e | oracle (a-d `RESTORED_RUN`), OE, Karat dua proses |
| `desk-user-role.spec.ts` (`@M5`) | 5.1 acceptance 2 a-f | oracle `RESTORED_RUN`, OE, Karat dua proses |
| `desk-timeline.spec.ts` (`@M5`) | 5.1 acceptance 4 a-e | oracle hidup (aman), Karat dua proses |
| `jobs-scheduler.spec.ts` (`@M5`) | [R:jobs 7.7] | Karat (tulis), oracle (baca) |
| `desk-sweep-m5.spec.ts` (`@M5`, opsional) | A7: buka setiap form/list DocType M5 dan klik tombol custom yang aman (Administrator dan `user_limited`), nol 501/5xx/`Karat M1:` | oracle baca, Karat |

### 7.4 Unit dan integrasi

- `schema.rs`: delta tipe/default/nullable/collation/posisi/index/unique, normalisasi nama DB, urutan stabil.
- `reset_db` (uji DB, `KARAT_TEST_SITES`): kolom tambah, index tambah (checksum sama), `MODIFY`, tabel baru, tabel
  hilang -> sesudah reset checksum dan skema = pristine; transaksi gagal di tengah tidak meninggalkan tabel `DROP`
  tanpa `CREATE` (urutan `RENAME`/`CREATE LIKE` ke nama sementara lalu tukar).
- `scenario.rs --check`: `ddl: true` tanpa `reset` ditolak; langkah DDL di skenario tanpa `ddl` ditolak.
- `stub_registry`: aturan 7b (registri uji, 5.2.3 butir 3).
- Dua `AppState` (pola `two_process.rs`): role/User Permission benar di request pertama B; Custom DocPerm benar
  sesudah pesan invalidasi; revoke tidak pernah basi sesudah pesan diproses.
- Pemeriksa invarian acceptance 3 (pemetaan log -> slot, deteksi ganda) dengan data sintetis.
- `backup-cross.sh` self-test: berkas rusak (tanpa `__Auth`, header versi 99) ditolak `bench restore` seperti
  diharapkan (uji negatif harness).

## 8. Perkiraan ukuran dan urutan kerja

### 8.1 Ukuran (baris, sebelum faktor realisasi M4 1,0-1,9x batas atas)

| Bagian | Produksi | Uji | Skenario/spec |
| --- | --- | --- | --- |
| `schema.rs`, reset sadar-skema, `ddl:`, dbdiff skema, subperintah (`karat-difftest`) | 900-1.300 Rust | 500-700 | 4 skenario harness |
| `scripts/oe.sh`, `backup-cross.sh`, `sched-twoproc.sh`, `roundtrip.sh`, `ci.sh`, `run-tagged.sh`, `check-m5-docs.sh` | 900-1.300 bash | 150-250 (self-test, `ci-*-test.sh`) | - |
| `stub_registry` aturan 7b, penjaga seed C-3 | 100-150 | 150-250 | - |
| Fixture v5 (`seed_v5`, DocType JSON, patch) + `verify-v5.sql` | 800-1.200 Python/JSON + 250-350 SQL | - | - |
| E2E (4-5 spec + helper) | - | 1.100-1.600 TS | 4-5 spec |
| Skenario fixture/meta (7.2) | - | YAML ±400 | 3 skenario |
| **Jumlah** | **±2.950-4.300** | **±2.300-3.200** | **7 skenario + 4-5 spec** |

Waktu: ±7-11 jam aktif (±1,2-1,9 H dengan 1 H ≈ 5,7 jam aktif, laporan M4 3.4), ditambah jendela G1-M5 ±1-2 jam dan
tiga run penutupan. Risiko terbesar biaya: keputusan 5.2.1 "dateutil/sqlparse" (+1.500-2.500 baris bila di-port di
M5, tidak termasuk angka di atas) dan optimasi CI.

### 8.2 Urutan kerja

1. **Awal M5, paralel dengan DEV-46** [R:auth W1]: harness DDL (7.1 baris 1-5) dan `scripts/oe.sh`; mode laporan
   `@M5` di `run-tagged.sh`; mulai optimasi CI (topik ci). Harness DDL adalah prasyarat skenario topik customize.
2. **Fixture v5**: tiap topik menyerahkan permintaan fixture (5.3.1) paling lambat akhir gelombang 1; uji kering di
   container; jendela eksklusif **G1-M5** di gerbang gelombang 1 (semua topik bergantung pada snapshot v5).
3. **Sesudah G1-M5**: spec acceptance 1, 2, 4 ditulis dulu (lulus oracle/OE, gagal Karat: alur CLAUDE.md "Alur per
   fitur" butir 2), lalu topik fitur bekerja sampai lulus.
4. **Gelombang 2**: aturan 7b + `check-m5-docs.sh`; penjaga seed C-3; skenario 7.2.
5. **Gelombang 3**: `backup-cross.sh` (sesudah `karat backup/restore` topik cli) dan uji dua penjadwal (sesudah
   `karat schedule`/`worker` topik jobs); tahap CI `jobs` dan `backup`.
6. **Gerbang M5**: registri 0 baris ber-M5 (25 baris 5.2.1 selesai sesuai keputusan), `KARAT_MILESTONE=M5 scripts/ci.sh
   full` tiga kali berturut-turut <= 45 menit, laporan `docs/m5/report.md`.

## 9. Pertanyaan terbuka, insiden, dan pembersihan

### 9.1 Pertanyaan untuk plan/user (dengan default)

- **Q-1 Pengecualian biaya bernama ber-"Dihapus di" M5** (S-META-09, S-QUERY-05, S-DOC-15 keluarga `dateutil`/
  `sqlparse`; S-WWW-09 regex): default = port di M5 sesuai jadwal yang disetujui Gate 2 (stubs.md melarang menjadwal
  ulang hanya demi gerbang), dua skenario `milestone: M5` sudah menunggu. Alternatif yang butuh keputusan user: jadwal
  ulang ke M7 (`SPEC.md:577`) beserta skenarionya.
- **Q-2 Pemilik bagian tanpa topik**: System Settings save (usul: auth), Website Settings save (usul: tahap www kecil),
  Custom Workspace widgets dan Attachment Queue (usul: jangkar ulang M6 `SPEC.md:412` dengan alasan tertulis karena tidak
  di tabel controller M5 SPEC), hook User Invitation (usul: users).
- **Q-3 `/update-password`**: users.md W19 (M5) vs auth.md 5.2 (M6). Default: M5 halaman tanpa email (form
  `update_password` dengan `old_password` untuk user login), sesuai jangkar S-WWW-12 (a) `SPEC.md:357`.
- **Q-4 "oracle" di acceptance 5** = Frappe asli dari image oracle terpatok yang dijalankan efemeral (OE), bukan
  instance hidup (restore ke oracle hidup = mengganti DB acuan semua agen dan dilarang aturan kerja). Default: catat
  sebagai tafsir di rencana (bukan errata, karena image dan versinya identik); errata bila user meminta.
- **Q-5 Definisi "langsung berlaku"**: konvergensi <= 2 detik lintas proses untuk grant dan revoke, request pertama untuk
  cache Redis. Default: dipakai; angka dilaporkan.
- **Q-6 FR-CLI-1 (`worker`/`schedule`) ditarik ke M5** untuk acceptance 3 [R:jobs P1]. Default: ya.
- **Q-7 Errata acceptance 4** (tag di sidebar, bukan timeline) [R:timeline 5.6]. Default: errata E-22 diusulkan.
- **Q2 SPEC (pilot)** tetap default: tidak ada pilot, acceptance diuji dengan DocType fixture generik (`SPEC.md:705`).

### 9.2 Insiden port selama riset (untuk ORCH)

`oe-up.sh` riset ini memasang `bench serve` OE di 127.0.0.1:18798 (Redis sementara 18799), mengira port itu bebas.
Port 18798 ternyata dipakai agen riset lain: proses `karat-difftest --self-check --self-check-target karat --karat-url
http://127.0.0.1:18798` (biner di scratch `m5-plan/ci`) sempat menembak OE ini: log OE mencatat 3.494 request
(per menit UTC: 15:37 61, 15:38 653, 15:39 2.684, 15:40 93, 15:41 1; riset ini sendiri hanya ±100 request di 15:37-15:38),
sebagian besar login/logout, `/api/v2/document`, `savedocs`, `upload_file` dari skenario agen itu. Hasil self-check
"Karat" agen itu sekitar 22:37-22:41 WIB 13 Des sebenarnya hasil Frappe (lalu 500 sesudah DB OE di-drop) dan harus
diulang. Sesudah 22:41:03 WIB tidak ada request masuk lagi. Tindakan: DB OE `karat_m5r7_oe` dan user-nya
di-`DROP` (request salah alamat kini gagal keras, bukan lulus palsu); `docker stop karat-m5r7-oe karat-m5r7-oe-redis`
dan pemindahan berkas penjaga **ditolak izin sesi**, sehingga kedua container (keduanya `--rm`) masih hidup sampai
penjaga waktu skrip habis (7.200 detik sejak start 22:37 WIB, sekitar 00:37 WIB 14 Des) atau sampai ORCH/user menghentikannya
(`docker stop karat-m5r7-oe karat-m5r7-oe-redis`). Pelajaran untuk `scripts/oe.sh` (7.1): port OE wajib dari alokasi
agen (env), bukan tebakan berurutan; pemeriksaan "port bebas" saat start tidak cukup karena agen lain bisa menyalakan
servernya belakangan.

### 9.3 Pembersihan

Dicatat di laporan akhir agen (proses Karat :18797, DB `karat_m5r7` dan user-nya, `var/sites-karat_m5r7`, prefix Redis
`karat_m5r7|*`, biner di scratch). Oracle hidup tidak ditulis (tidak ada dokumen `research-m5-` dibuat di oracle
hidup; semua alur tulis di OE).

## Catatan koreksi (13 Des 2026, revisi 1 rencana M5)

Klaim di atas yang terbukti salah saat review independen rencana (`docs/m5/plan.md` bagian "Riwayat revisi", revisi 1).
Teks asli dibiarkan; penanda "dikoreksi" menunjuk ke butir di bawah.

- **K1 (bagian 5.1, uji hitam acceptance 3):** jeda `SIGSTOP` dari detik 12 sampai 20 (8 detik) lebih pendek dari lease
  pemimpin L = 10 detik (`scheduler_tick_interval: 1`). Lease yang terakhir diperpanjang sekitar detik 12 baru habis
  sekitar detik 22, jadi proses kedua tidak pernah mengambil alih, dan I3 lulus kosong atau gagal deterministik. I1 per
  grid slot 2 detik dari `creation` juga rawan ganda palsu atau slot hilang yang tertutup bila worker terlambat. I2
  (≥ 30/2 − 2 − jeda/2) membolehkan slot hilang di luar jendela pengalihan. Desain pengganti ada di `docs/m5/plan.md`
  M5-D2 (3): durasi 40 detik, `SIGSTOP` di detik 8, `SIGCONT` di detik 22, I0 pengalihan wajib, I1 dari pasangan
  `job_id`+`slot` di log worker, dan I2 per slot di jendela stabil dengan pengecualian slot gabung yang tercatat.
