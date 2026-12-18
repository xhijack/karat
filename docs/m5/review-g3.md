# Review G3 M5 (M5-D20): daftar periksa, temuan mentah, verifikasi, usulan rute

Review adversarial satu putaran per lensa sesudah gerbang G3, dijalankan 19 Des 2026 dini hari di workflow
`wf_a27a395f-ba5` (fase "Review G3", "Verifikasi", dan "Catat"). Review dimulai sesudah jendela `G3-wave3b` ditutup
(`oracle_window_end` 02.19 WIB) dan sesudah `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus untuk kode akhir `0862187`
(`20261218T182316Z`; [plan.md](plan.md) bagian 3.3 baris G3, [handoff-wave3.md](handoff-wave3.md)). Ada lima lensa:

- **A**: Customize Form dan DDL (S16, bagian schema G2-fix-b): DEV-48, DEV-49, injeksi DDL, `sql_ddl`, invalidasi
  skema, dan meta gabungan;
- **B**: User dan sesi (S17, S18, G2D-1 dari G2-fix): J20/J21, commit tengah, impersonate, reset dan ganti sandi,
  revoke lintas proses;
- **C**: timeline (S19, G2C-2 dari G2-fix-c): Comment, markdown2, mention, tag, like, `get_next`, docinfo, realtime;
- **D**: scheduler dan job terjadwal (S20, bagian antrean G2-fix-b): lease, slot, manifest, CLI, Submission Queue,
  acceptance 3;
- **E**: backup, restore, maintenance (S21) serta CI dan harness (G2-fix-c): tar, gzip, kredensial client MariaDB,
  enkripsi, mode baca-saja, O2b `ciopt`, runner OE.

Peran, waktu (19 Des, WIB, dari timestamp pesan transkrip, indikatif), HEAD, port, dan DB:

| Peran | Agen | Waktu | HEAD | Port dan DB |
| --- | --- | --- | --- | --- |
| Reviewer | `review G3 lensa A`..`E` | 02.22–03.09 (A 02.22–02.34, B 02.22–02.34, C 02.39–02.48, D 02.44–02.56, E 02.56–03.09) | `e26a542`; kode akhir `0862187`. Biner `target/debug` dibangun G3 18 Des 17.36 (memuat `fd8b171`); commit `crates/` sesudahnya hanya menyentuh uji dan karat-difftest, jadi biner itu mewakili kode HEAD | A `karat_m5r31` :19631; B `karat_m5r32` :19632; C `karat_m5r33` :19633; D `karat_m5r34` (`karat schedule`/`worker`, tanpa serve); E `karat_m5r35` (CLI backup/restore, tanpa serve). Salinan biner di `target/r3N-copy` atau scratch |
| Verifikator | `verifikasi G3 lensa A`..`E` | 02.34–03.18 (B 02.34–02.39, A 02.34–02.44, C 02.48–02.56, D 02.56–03.03, E 03.09–03.18) | `e26a542`. `cb22615` (03.16, `ORCH owners gelombang 4`) hanya mengubah `docs/m5/owners.tsv`, `scripts/commit-own-test.sh`, dan `docs/m5/handoff-keputusan.md`, tanpa menyentuh berkas temuan | A `karat_m5r81` :19681 dan OE `v81` (`karat_m5v81_oe` :19781, pristine `karat_m5r81_pristine`); B `karat_m5r82` :19682; C `karat_m5r83` :19683 dan OE `v83` (`karat_m5v83_oe` :19783/19883); D `karat_m5r84` (tanpa serve); E `karat_m5r85` (tanpa serve) |
| Pencatat | `catat review G3` (commit `-s ORCH`) | mulai 03.18 | `cb22615` | – |

Agen review dan verifikasi berjalan paling banyak dua serentak (permintaan user 18 Des sesudah pembunuhan
systemd-oomd berulang; [handoff-wave3.md](handoff-wave3.md) bagian 11). Verifikator mulai begitu reviewernya selesai.
Setiap proses berat (`karat serve`/`worker`/`schedule`, `backup`/`restore`) dijalankan lewat pembungkus scope systemd
`heavy.sh`.

Aturan yang berlaku (M5-D20, M5-D5, M5-D6, M5-D21, plan bagian 9):

- Daftar periksa ≤ 15 butir per lensa ditulis ORCH sebelum review. Teks butir di bagian 1 berasal dari data review
  yang diserahkan orchestrator. Reviewer mengembalikan butir berstatus checked atau unchecked.
- Reviewer dan verifikator tidak menyunting repo dan tidak menulis ke oracle hidup, kecuali jejak request token yang
  diizinkan (K-M5-11, M5-D5 h; dicatat di bagian 5). Jalur tulis diverifikasi di OE (`scripts/oracle-sandbox.sh`) atau
  di Karat pribadi. Sejak G2-fix-c (`4d2b7bc`, K-M5-37) penjaga sandbox menerima kelas tahap `v`, jadi verifikator
  memakai nama OE `v81` dan `v83` (bukan `rNN` seperti di review G2).
- Setiap temuan diverifikasi skeptis oleh agen verifikasi terpisah per lensa dengan putusan CONFIRMED, PLAUSIBLE, atau
  ditolak. Pemilahan memakai aturan K32: jalur M5 atau keamanan masuk M5, masukan eksotis yang sudah fail-closed masuk
  M7.
- Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir gelombang berikutnya. Sisanya
  diperbaiki `G3-fix` paralel dengan gelombang 4, atau ditulis sebagai permintaan di handoff tahap pemilik bila path-nya
  dimiliki tahap gelombang aktif (M5-D22 c). Butir unchecked dibawa sekali ke G4, lalu ke laporan.
- Repo publik (K-M5-2): bukti diringkas tanpa rahasia. Token fixture disebut dengan nama usernya (API key ada di
  `CLAUDE.md`). Path scratch disingkat `m5-review-g3/<lensa>/` (reviewer) dan `m5-verify-g3/<lensa>/` (verifikator).
  Nama DB oracle tidak ditulis.

Dokumen ini ditulis agen `catat review G3` dari data review dan verifikasi yang diserahkan orchestrator. Pencatat tidak
mengulang bukti dan tidak memutuskan rute. Bagian 4 hanya berisi usulan untuk ORCH. Laporan lensa D ditulis dalam
bahasa Inggris dan diterjemahkan pencatat.

## Ringkasan

- **Daftar periksa**: 75 butir (A 15, B 15, C 15, D 15, E 15). 67 checked dan 8 unchecked: A6, A13; B8, B13; D1; E1,
  E3, E6. Semua butir lensa C checked, tetapi tiga di antaranya (C2, C8, C15) menghasilkan temuan. Butir unchecked
  dibawa ke G4 (bagian 4.4).
- **Temuan reviewer**: 11 (A 2, B 2, C 3, D 1, E 3). Verifikator memberi CONFIRMED untuk kesebelasnya; tidak ada
  PLAUSIBLE, tidak ada yang ditolak, dan tidak ada temuan samping bernomor. Verifikator A menemukan jalur kedua dengan
  akar yang sama dengan G3A-1 (insert dokumen Int 4.301 digit: Karat 501 S-DOC-20, OE 200 dengan nilai 0); jalur itu
  dicatat di bawah G3A-1.
- **Severity akhir**: 0 blocker, 4 major, 7 minor. Semuanya sama dengan usulan reviewer. Keempat major:
  - **G3B-1**: `reset_password` membocorkan keberadaan user aktif (501 D-4 vs 200 generik) bila site punya Email
    Account keluar. Upstream sengaja generik (CWE-204).
  - **G3B-2**: `change_password` dan simpan User dengan `new_password`: D-4 Security Alert jatuh sesudah commit tengah
    `clear_sessions`. Klien menerima 501, padahal sandi sudah berganti, sesi target terhapus, dan Version serta
    Notification Log ikut rollback (sandi berganti tanpa jejak audit).
  - **G3C-2**: satu komentar teks polos di luar subset markdown2, yang bisa ditambahkan pembaca mana pun lewat
    `add_comment`, membuat `getdoc`, `get_docinfo`, dan `savedocs` dokumen itu 501 untuk semua user (D-4 S-DESK-09).
  - **G3D-1**: pagar slot scheduler ber-TTL 24 jam membuat Scheduled Job Type macet sampai 24 jam bila job slotnya
    gagal sebelum Start (mis. maintenance) atau sesudah `karat restore`; upstream meng-enqueue ulang di tick berikutnya.

  Verifikator menilai keempatnya major, bukan blocker: G3B-1 dan G3B-2 bersyarat pada Email Account keluar (tidak ada
  di fixture v5), G3C-2 butuh komentar berpemicu, G3D-1 butuh pemicu operasional. G3B-1 kelas keamanan dan G3C-2 kelas
  ketersediaan. M5-D20 menyebut blocker = acceptance atau keamanan, jadi status blocking diputuskan ORCH (bagian 4.6
  butir 1).
- **Milestone**: semua M5 (K32: jalur M5 atau keamanan). Tidak ada yang diusulkan ke M6 atau M7.
- **Menyentuh keamanan produk**: G3B-1, G3B-2, G3C-1 (cakupan mask K-M5-33), G3C-2 (ketersediaan), dan G3E-3 (ringan:
  dump plaintext dan berkas opsi berpassword tertinggal sesudah Ctrl+C).
- **Kandidat GHSA**: G3C-1 sisi upstream. `get_next` membuka urutan nilai field ber-mask dan field permlevel yang tidak
  terbaca; diusulkan sebagai perluasan draf DEV-45 (pola K-M5-36).
- **Pagar harness atau uji**: G3A-2 (langkah 18 `write/customize/validation_errors` bergantung pada hash seed proses
  oracle; lulus di G3 karena seed master gunicorn yang kebetulan berjalan). Celah cakupan: G3B-1 dan G3B-2 hanya muncul
  dengan Email Account keluar, dan skenario acceptance 3 tidak memicu jalur G3D-1.
- **Tambahan penting verifikator**: sisi upstream G3A-1 terbukti di OE (200, `DEFAULT 0`), ditambah jalur kedua
  S-DOC-20. Untuk G3A-2, 1 dari 5 run dengan OE yang dinyalakan ulang gagal. Untuk G3B-2, Version,
  `last_password_reset_date`, dan Notification Log ikut rollback, dan jalur diri sendiri (`set_value` `new_password`)
  juga terkena. Untuk G3C-2 ada lima pemicu lain selain `[1]`. Sisi oracle G3C-3 yang basi terbukti di OE. G3D-1
  terbukti dengan `karat backup`/`restore` nyata, bukan hanya UPDATE. G3E-1 terpicu oleh `"` yang diikuti `#`. Repro
  G3E-3 verifikator mengenai fase `setup_database`, sehingga berkas yang tertinggal memuat password root MariaDB.
- **Juga dirute di bagian 4**: K-M5-45 (a)-(e) dari [decisions.md](decisions.md) dan usulan G3-fix-a/b/c dari
  [handoff-wave3.md](handoff-wave3.md) bagian 9 butir 3 (catatan ORCH), supaya ORCH memutuskan semuanya dalam satu set
  G3-fix dan gelombang 4.

## 1. Daftar periksa per lensa

Status dan catatan berasal dari reviewer dan diringkas pencatat. Kolom "Temuan" merujuk bagian 2 dan 3.

### Lensa A: Customize Form dan DDL (S16, G2-fix-b schema)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| A1 | DEV-48: `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table` menuntut write Customize Form sebelum langkah pertama di semua jalur `run_doc_method` (docs dan dt/dn, v2); `fetch_to_customize` tetap read | checked | `customize_form.rs:270-346`: `require_write` dipanggil pertama di dalam keempat method, jadi semua jalur pemanggil tertutup (upstream `customize_form.py` 232/652/660/678 tanpa cek write; `handler.py:run_doc_method` hanya read). Jalur auto_repeat di `fetch_to_customize` (`create_custom_field` → `lifecycle::insert`) tetap dijaga izin create Custom Field, sama dengan upstream. Uji `customize_two_appstate_perm.rs` (403 PermissionError, Property Setter dan kolom yatim tetap ada) lulus di run full terakhir (`customize_form_write_per_langkah ok`) | – |
| A2 | DEV-49: `rename_fieldname` menjalankan `validate_column_name` atas fieldname baru sesudah `set_fieldname` dan sebelum `rename_column`; urutan pemeriksaan dan pesan sama dengan upstream | checked | `custom_field.rs:399-457`: `only_for`, `set_fieldname`, `is_system_generated`, `has_column` (fieldname mentah), old == new, lalu `validate_column_name` dan `rename_column`; urutan dan teks sama dengan `custom_field.py:rename_fieldname` 408-437. Probe Karat pribadi: fieldname berisi backtick dan klausa `DROP` → 417 InvalidColumnName dengan pesan upstream, tanpa DDL, Custom Field tidak berubah; `CUSTOM_NOTE2` → 200, kolom menjadi `custom_note2` | – |
| A3 | Injeksi ke DDL lewat fieldname, options, default, length, dan precision | checked | Kolom baru divalidasi `validate_column_name` di `build_for_alter_table` (`karat-db schema/table.rs:236` = `schema.py:277`). `escape_default` (`column.rs:117`) = `mysqlclient.escape` (escape_string, backtick, `%%`, falsy → `''`). length lewat `value_cint` dan precision lewat `cint_str` menjadi integer. options tidak masuk teks DDL (hanya resolusi Link UUID); fieldtype di luar type_map dilewati. Catatan tanpa temuan di bagian 4.5 (`quote_ident` nama kolom lama) | – |
| A4 | Satu jalur `sql_ddl` (commit + after-commit, DDL, transaksi implisit), dan pemindai G2B-2 mencakup kode S16 | checked | `ddl.rs:24-46` = `database.py:sql_ddl` 471-478. Pemindai `tidak_ada_ddl_di_luar_sql_ddl` memindai `crates/*/src` kecuali karat-difftest, termasuk kode sesudah `#[cfg(test)]`. Penanda `ddl: lewat sql_ddl` di kode produksi hanya ada di `table.rs` (`run_alter`, `drop_columns`, `rename_column`). Grep independen hanya menemukan DDL lain di modul uji (`karat-cli/src/sites.rs:334` di dalam `mod tests`). Pemanggil DDL S16: `customize_form.rs:342/591`, `custom_field.rs:271/437`, `karat-desk customize.rs:99` (dry_run) | – |
| A5 | G2B-3: `updatedb` dan `trim_table` mengumumkan perubahan skema (L1 `table_columns` lintas proses), termasuk saat gagal sebagian | checked | `karat-meta/src/schema.rs:245-291`: `delete_table_columns` sebelum alter; alter gagal → `announce_schema_change` lalu galat diteruskan; sukses → commit, after-commit, lalu announce. `trim_table` (320-357) mengumumkan sesudah `drop_columns`; satu ALTER multi-DROP atomik. Uji `customize_two_appstate.rs:413-447` (trim_table, `updatedb` gagal 1059 sesudah ADD COLUMN) lulus di run full. Dry-run `get_orphaned_columns` hanya membuang L1 lokal (upstream global; dampaknya hanya muat ulang) | – |
| A6 | G2B-1: default Int/Check di luar i64 tidak diklem; DDL gagal 1067 persis seperti upstream (`cint` Python) | unchecked | Cocok sampai 4.300 digit. Di atas 4.300 digit `int()` Python 3.14 oracle melempar ValueError, `cint` jatuh ke `int(float(s))` = inf → OverflowError → 0. Karat menulis semua digit dan DDL gagal 1067 | G3A-1 |
| A7 | `clear_doctype_cache` di semua jalur tulis kustomisasi (Custom Field on_update/on_trash, Property Setter validate/on_trash, `save_customization`, `reset_layout`, `reset_to_defaults`, `rename_fieldname`), dan uji dua AppState M5-D11 d | checked | `custom/mod.rs:clear_cache_for` → `karat_meta::cache::clear_doctype_cache` (`cache.rs:402-410`: Redis + L1 + publish, diulang after_commit dan after_rollback, M5-D11 a). Invalidasi sebelum commit tidak meninggalkan meta basi di proses B. `rename_fieldname`: commit lalu `clear_site_cache` (publish All). Jalur upstream sama (`property_setter.py` validate 39-49 dan on_trash, `custom_field.py` on_update/on_trash, `customize_form.py` 268/673). `customize_lintas_proses` lulus di run full | – |
| A8 | Validasi Property Setter dan teks pesan persis (`validate_fieldtype_change`, `validate_decimal_length`, hapus PS lama saat baru, flag `validate_fields_for_doctype`) | checked | `property_setter.rs:133-200` setara `property_setter.py` 39-75: flag hanya dari `make_property_setter`, sehingga insert REST tidak menjalankan `validate_fields_for_doctype`. Pemindaian otomatis semua `_("...")` di `property_setter.py`: hanya pesan `bulk_delete_property_setters` (tidak whitelisted) yang tidak ada di Karat. `write/property_setter/rest` 17/17 (handoff-s16) | – |
| A9 | Validasi Custom Field (validate, on_update, on_trash, `set_fieldname`) dan teks pesan persis | checked | `custom_field.rs:194-292` setara `custom_field.py` 168-262. Pesan yang tidak ada hanya `validate_insert_after` (kode mati upstream) dan pesan `get_fields_label` (ada di `karat-desk/src/customize.rs`). Di Customize Form hanya "Value for field ... too long"/"Data Too Long" yang absen, karena tak tercapai (`check_length_for_fieldtypes` tidak pernah dipasang upstream → AttributeError, ditiru `customize_form.rs:880`) | – |
| A10 | Meta gabungan (Custom Field + Property Setter) sama dengan oracle | checked | `getdoctype` KT Customized: oracle hidup (token `user_sysmgr`, kunci bersama) vs Karat pribadi `karat_m5r31`, tanpa `modified`/`creation`: docs 2 = 2, tanpa beda kunci atau nilai di fields/links/actions/states/permissions maupun tingkat atas. `read/customize/meta_merged` juga lulus di G3 | – |
| A11 | Acceptance 1 (field baru lewat Desk, DDL, proses B melihatnya tanpa restart) | checked | `e2e/tests/desk-customize.spec.ts:128-248`: `secondBrowser` `KARAT_URL_B` untuk `user_limited` di B, nilai dari A, simpan di B, cek DB; tes e menolak `user_limited`. Bukti G3: acceptance 1 lulus di oracle berpemulihan dan Karat dua proses; OE dari tahap S16 (`1dd339d`) | – |
| A12 | `reset_to_defaults`, `reset_layout`, `trim_table` setara upstream (filter, `delete_doc` vs delete mentah, clear_cache) | checked | `reset_customization` (`customize_form.rs:1368-1403`) memakai IFNULL untuk `!=` seperti db_query, dan `delete_doc` ber-izin. `reset_layout` memakai DELETE mentah + clear_cache (`customize_form.py` 661-676). `trim_table` tanpa clear_cache (seperti 678-689) dengan announce skema. `remove_reset_trim` 11/11 | – |
| A13 | Determinisme skenario Customize Form terhadap oracle (urutan `set` Python di `delete_custom_fields`) | unchecked | Langkah 18 `write/customize/validation_errors` bergantung pada hash seed proses oracle | G3A-2 |
| A14 | `rename_fieldname`: commit di tengah request, referensi (`__Auth`, `insert_after`), dan cache sesudahnya | checked | `custom_field.rs:440-456` setara `custom_field.py` 431-437 (`db_set` notify, `_update_fieldname_references`, commit, clear_cache penuh). Bila galat terjadi sesudah `rename_column`, L1 `table_columns` tetap basi; upstream sama (`client_cache` table_columns tidak dibuang `rename_column`), jadi paritas | – |
| A15 | Semantik commit DDL di tengah `save_customization`/Custom Field (Custom Field yatim saat `updatedb` gagal ditiru; tidak ada tulisan after-commit yang di upstream di-rollback) | checked | `save_customization` (`customize_form.rs:554-616`) memakai urutan upstream 232-276; tulisan sebelum `updatedb` ter-commit oleh `sql_ddl`. Probe G3A-1 juga menunjukkan Custom Field tertinggal tanpa kolom sesudah 1067, perilaku yang memang ditiru untuk kegagalan sejati. Catatan B3/B5 review G2 ada di handoff-s16 bagian Lingkungan | – |

### Lensa B: User dan sesi (S17, S18, G2-fix G2D-1)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| B1 | J20: user terbatas tidak bisa menulis sendiri `user_type`, roles, `role_profile_name`/`role_profiles`, `block_modules`, `api_key`/`api_secret`, `restrict_ip`, `login_after` lewat semua jalur simpan (`frappe.client.save`, insert child Has Role, `set_value` child Has Role, REST v1 PUT, v2 PATCH) | checked | Karat pribadi :19632 (`karat_m5r32`), `user_limited`: semua jalur 200, tetapi DB sesudahnya tetap (Has Role hanya KT User, `api_key` lama, `role_profile_name`/`restrict_ip` NULL, `login_after` 0, `block_modules`/User Role Profile kosong). `simultaneous_sessions` 2 → 9 diterima, sama dengan upstream (permlevel 0 di `user.json`). Sesuai `document.py:1294-1322` (`validate_higher_perm_levels`) dan permlevel `user.json`; `module_profile` permlevel 0 juga bisa ditulis sendiri di upstream (paritas). POST `/api/resource/Has Role` → 403 | – |
| B2 | J21: `active_sessions` hanya untuk name == session.user; user terbatas tidak bisa membuka User lain | checked | `karat-doc/src/virtuals.rs:115-175` sama dengan `user.py:160-195` (mask `sid[:4]` + 10 `*`, `is_current` lewat `hash_sid`). Oracle hidup (kunci bersama, token `user_limited`, baca saja): getdoc User `user_perm` 403, diri sendiri `active_sessions` `[]` (tabSessions oracle 0). Karat :19632 sama: 403; diri sendiri 2 baris dengan kunci yang sama dan `is_current` `[1,0]`; Administrator getdoc `user_limited` → `[]` | – |
| B3 | Commit tengah `check_enable_disable` (`logout_user` → `clear_sessions` → `delete_session` commit) dan urutan hook User | checked | `validate.rs:543-562`: urutan `check_enable_disable` sama dengan `user.py:394-405`. D-4 S-DOC-08 (`validate.rs:463`) jatuh sebelum commit karena `set_system_user` berjalan lebih dulu, seperti upstream. `session.rs:697` `commit_and_chain` = `sessions.py:delete_session` `commit(chain=True)`. `hook_order_user_db` ikut `ci.sh full` G3. Commit tengah ini menjadi akar G3B-2 bila D-4 menyusul di request yang sama | (G3B-2) |
| B4 | impersonate: izin, Activity Log, Notification Log, sesi (`impersonated_by`, session_end/audit_user), validasi IP/jam | checked | Karat :19632: `user_sysmgr` (System Manager) 403, Administrator 200. sessiondata memuat `impersonated_by` dan full_name Administrator yang terbawa (paritas, dicatat handoff-s17). Activity Log Impersonate dan Notification Log Alert terbentuk; Version berikutnya membawa `impersonated_by` (`version.rs:246`). D-4 email Security Alert jatuh sebelum `login_as`, jadi ikut rollback. `post_login_with` (`login.rs:381-407`) menjalankan `validate_ip_address`/`validate_hour` seperti `auth.py:175-182` | – |
| B5 | User Permission: validasi duplikat/default dan izin endpoint add/clear/check | checked | Dibaca: `misc/user_permission.rs:46,104,194` `only_for` System Manager = `user_permission.py:235,292`. Duplikat (filter `''` = IS NULL OR `''`) dan `is_default` sesuai `validate_user_permission`/`validate_default_permission`. Kasus dua AppState S18 0/40 basi (handoff-s18) | – |
| B6 | Revoke lintas proses ≤ 2 detik: G2D-1 (L1 meta epoch ganda) dan cache roles/user_permissions (`refill_checked` S17) | checked | `karat-meta/src/cache.rs:90-215`: stamp diambil sebelum transaksi segar, `EpochMap::insert` memeriksa ulang, OwnWrites tidak mengisi L1. `karat-perm/src/cache.rs:103-139` dan `roles.rs:48-62`: HSET lalu baca ulang lewat koneksi lepas, HDEL bila berbeda; semua urutan interleaving berakhir aman. `user_type` sesi dibuang lewat `clear_sessions(force)` saat `user_type` berubah (`update.rs:93-95` = `user.py:388-389`). Sisa `masked_fields` sudah dicatat G3 (G3-fix-a), tidak diulang | – |
| B7 | `update_password` (cabang key/old_password, kedaluwarsa, pesan) dan `/update-password` | checked | `account.rs:470-517` vs `user.py:1254-1280`: sha256(key), pesan "used before or is invalid"/"expired", TypeError bila generated None dan expiry != 0, cabang old_password memakai user sesi (Guest selalu gagal). Upstream juga tanpa rate limit. `post_login` lewat `login_as` tetap memeriksa IP/jam. Skenario S18 OE vs Karat lulus | – |
| B8 | `reset_password`: rate limit dan respons generik anti-enumerasi (CWE-204) | unchecked | Rate limit benar: permintaan ke-4 Guest dibalas 429 (3/jam, `get_password_reset_limit`). Anti-enumerasi bocor bila Email Account keluar ada: user aktif 501, user tidak ada atau nonaktif 200 generik | G3B-1 |
| B9 | `generate_keys` hanya System Manager | checked | `account.rs:126-143` `only_for(System Manager)` = `user.py:1707`. api_key hanya dibuat bila kosong; save lewat lifecycle (Password terenkripsi) | – |
| B10 | Hapus User (U4 a, S-DOC-21): D-4 fail-closed di semua jalur tanpa efek samping | checked | Karat :19632 sebagai Administrator atas `user_follow`: `frappe.client.delete` 501, REST v1 DELETE 501, v2 DELETE 501 ("Karat M1: hapus User (User.on_trash)"), `reportview.delete_items` 501, `frappe.model.delete_doc.delete_doc` 403 (method tidak diizinkan). Sesudahnya tabUser tetap 12, Deleted Document 0, Has Role `user_follow` tetap | – |
| B11 | Paritas strip login (`94032ea`, `str.strip` Python) | checked | `pystr.rs:45-53`: `is_py_space` = `char::is_whitespace` + U+001C-U+001F, setara `str.isspace`. Kunci tracker memakai nama hasil resolusi (`login.rs:254-274` = `auth.py:279-300`), jadi variasi pinggiran tidak bisa dipakai melewati lockout | – |
| B12 | `bulk_add_roles`/`bulk_remove_roles`: izin dan user pelaksana job | checked | `user_limited` memanggil `bulk_add_roles` atas dirinya dengan System Manager → "Roles successfully added", tetapi role tetap KT User karena reset permlevel lewat `lifecycle::save` (sama dengan upstream `_assign_roles` → `add_roles` → save). Atas user lain → 403. Job berjalan sebagai user peng-enqueue (`karat-jobs/src/execute.rs:4-5`), bukan Administrator | – |
| B13 | `change_password`, `clear_session`, `set_first_password`, `switch_theme`, `set_session_default_values`: izin, rate limit, atomisitas | unchecked | Izin benar: `user_limited` `change_password` user lain 403; `clear_session` memeriksa kepemilikan sid dengan rate limit 10/jam POST; `set_first_password` 5/menit dan menolak header Authorization; `switch_theme` dan `set_session_default_values` sama dengan upstream. Atomisitas gagal: `change_password` dengan `logout_all_sessions=1` dan Email Account keluar dibalas 501 D-4, padahal sandi baru sudah ter-commit | G3B-2 |
| B14 | Role.disabled/desk_access → Has Role, `user_type`, sesi; menonaktifkan User memutus sesi proses lain | checked | Dibaca: `role.py` validate/`disable_role`/`update_user_type_on_change` diport (handoff-s17 `8065af2`, uji DB `role_*`). Kasus dua AppState `s17_role_*` 0/40 basi. Acceptance 2 "nonaktifkan user memutus sesi B" lulus di G3 dengan latensi 9-10 ms | – |
| B15 | Spec acceptance 2 (`desk-user-role`, `desk-my-settings`) tetap menuntut ≤ 2 detik, bukan pelonggaran | checked | `e2e/tests/desk-user-role.spec.ts:285-402`: semua `eventually` revoke/grant/cabut role/User Permission/`frappe.defaults`/nonaktifkan memakai timeout 2000 ms (timeout 15-30 dtk hanya untuk muat halaman/socket). G3: `TARGET=karat` dua proses `--repeat-each=3` 9/9; run oracle berpemulihan lulus | – |

### Lensa C: timeline (S19, G2-fix-c G2C-2)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| C1 | Comment.validate/sanitasi (`add_comment`, `update_comment`, REST insert/PUT) paritas upstream; XSS konten tersimpan | checked | `karat-doc/src/comment.rs:84-100` = `comment.py:Comment.validate` (`sanitize_html` always_sanitize, tag form/input/button dilarang; `COMMENT_DISALLOWED_TAGS` `karat-core/src/html/mod.rs:97`). `add_comment`/`update_comment`/`update_comment_publicity` (`karat-desk/src/timeline/form_utils.rs`) lewat lifecycle insert/save, jadi validate selalu jalan; cek izin (read pada dokumen rujukan, pemilik/Administrator, System Manager) sama dengan `desk/form/utils.py`. DocPerm Comment di oracle hanya Website/System Manager, jadi user biasa hanya bisa lewat `add_comment` | – |
| C2 | markdown2 subset + `frappe.utils.markdown`: is_html, escape, detektor D-4 tidak meloloskan HTML mentah atau URL berbahaya | checked | Aman dari sisi XSS: `markdown/mod.rs:markdown` = `utils/__init__.py:markdown` (is_html/penanda lalu `sanitize_html`), dan `check_chars` menolak `<`, `>`, `[`, `]`, `\|`, dan backslash sebelum diproses. Namun D-4 S-DESK-09 menggagalkan seluruh `getdoc`/`get_docinfo`/`savedocs` dokumen; pemicunya cukup satu komentar teks polos dari pembaca mana pun lewat `add_comment` | G3C-2 |
| C3 | `extract_mentions`/`notify_mentions` paritas (data-id, grup, diri sendiri, mention baru saja di update, U5 K8 tiru) | checked | `karat-doc/src/collab/mentions.rs` = `desk/notifications.py:notify_mentions`/`extract_mentions`: KeyError data-id, grup lewat User Group (grup tidak ada tetap mencatat pesan), `previous_content`, filter penerima enabled/System User/`allowed_in_mentions`, tanpa cek izin baca (K8 tiru). `enqueue_create_notification` tetap meng-enqueue walau daftar kosong, seperti upstream. `write/timeline/comment_mention` lulus OE vs Karat | – |
| C4 | Notification Log isi (subject/email_content) dan email notifikasi: sanitasi/escape paritas, D-4 S-JOB-03 | checked | Subject memakai `bold()` dan `get_title_html()` tanpa escape (`karat-doc/src/share.rs:89`, `:247`), sama dengan `frappe.bold` dan `notification_log.py:get_title_html`. email_content = isi Comment yang sudah disanitasi. Bug upstream ini ditiru; tidak ada beda paritas | – |
| C5 | DEV-50 `get_tagged_docs`/`get_documents_for_tag`: filter fail-safe lengkap (UP, if_owner, share, wildcard LIKE, child) | checked | `timeline/tag.rs`: `has_permission_or_throw` read tingkat DocType lalu `can_read` per baris (`has_permission` dengan name: UP, if_owner, share); Tag Link ber-`document_type` kosong dibuang. Tidak ditemukan jalan pintas. Catatan registri di bagian 4.5 (teks DEV-50 merujuk uji unit yang tidak menguji penyaringan izin) | – |
| C6 | Izin Tag: `add_tag`/`add_tags`/`remove_tag`/`get_tags`/`get_tags_list_for_awesomebar` paritas (cek izin, rollback) | checked | `karat-doc/src/tags.rs` meniru urutan efek `tag.py`: `set_value` `_user_tags` dan Tag master dibuat sebelum `update_tags` `check_permission('write')`, lalu 403 + rollback (K-7). Tag yang sudah ada no-op tanpa cek izin, seperti upstream. `get_tags`/awesomebar lewat get_list Tag (K-4 tiru) | – |
| C7 | Izin Like `toggle_like` paritas (read/write, `_liked_by`, Comment Like) | checked | `karat-doc/src/like.rs:54` `has_permission_or_throw` read dengan name = `like.py:_toggle_like`. Comment Like lewat `add_comment` generik, `notify_change` like_logs | – |
| C8 | `get_next`: izin (get_list), `sort_field`/`sort_order`/filters tervalidasi (injeksi), fallback | checked | Tanpa injeksi: identifier di-quote dan nilai terikat parameter. Filter lewat `get_query` `Access::Perm` (filter ber-mask tetap 403). Tetapi `sort_field` ber-mask (dan permlevel yang tak terbaca) dipakai langsung di WHERE/ORDER BY tanpa jalur DEV-45/K-M5-33, sehingga urutan nilai asli bocor | G3C-1 |
| C9 | docinfo: izin, comments/communications/attachments, `get_communications` start/limit, private file | checked | `form/docinfo.rs` memakai `get_document_comments` dengan hook has_permission Comment (`karat-perm/src/hooks/comment.rs`), sesuai `load.py:add_comments`/`_get_communications`. `get_communications` memakai `get_lazy_doc` + check_permission. Lampiran lewat get_all tanpa izin, seperti upstream. Masalah ketersediaan dari markdown dicatat di G3C-2 | (G3C-2) |
| C10 | `update_comment`/`update_comment_publicity`/hapus Comment: izin pemilik/Administrator, paritas | checked | `form_utils.rs:129-202` = `utils.py:update_comment` (403 PermissionError) dan `update_comment_publicity` (417 ValidationError, System Manager). Hapus lewat DocPerm Comment (`user_limited` 403), dicakup `write/timeline/comment_delete` | – |
| C11 | Realtime: `notify_change` docinfo_update ke room + after_commit, like_logs, room indicator_hide, room notification | checked | `comment.rs:197-225` docinfo_update ke room dokumen dengan `PublishMode::AfterCommit` (`comment.py:notify_change` after_commit=True); insert menerbitkan add lalu update, seperti upstream. `trigger_indicator_hide` `PublishMode::Now` ke room user (`notification_log.py`). Tanpa cek ulang keanggotaan room, sesuai K-M5-7 tiru | – |
| C12 | Skenario `desk/realtime/timeline_comment_events` memakai pola G2C-2 (forbid di socket yang benar; require tanpa match tidak dipenuhi event basi) | checked | Langkah mention tanpa match; require docinfo_update + notification (notifikasi dikonsumsi di langkahnya sendiri). Langkah forbid notification `user_perm` menunggu `within_ms` penuh (`sio.rs:819-824`, K-G3-7) dan disertai db_check settle 5000, jadi menguji routing dan tidak hampa. Lulus self-check oracle hidup 3/3 di W3 (handoff-wave3) | – |
| C13 | Spec acceptance 4 + E-22 (tag tidak di timeline), run oracle/Karat, mode laporan | checked | `e2e/tests/desk-timeline.spec.ts:129-157` menegaskan pill tag di sidebar, sesudah reload, dan di list view, serta jumlah item timeline tidak berubah (E-22). Gerbang: oracle 7 run berpemulihan dan Karat dua proses 3x lulus. Teks errata E-22 milik S26 (belum ditulis, bukan kewajiban S19). OE tidak terverifikasi (socket.io 404, sudah dicatat G3) | – |
| C14 | `mark_as_read`/`mark_all_as_read`/`trigger_indicator_hide`/`set_seen_value`/`get_events`: izin dan paritas | checked | `misc/notification_log.rs`: mark_read memakai filter for_user = sesi, read = 0, dan `flags.read_only` (`notification_log.py:_mark_as_read`). `set_seen_value` hanya baris user sesi (argumen user diabaikan), Param Int/Str. `get_events`: `only_for` System Manager bila user lain; filters tidak kosong D-4 S-HTTP-02; kondisi Public/owner/DocShare sama dengan `event.py` | – |
| C15 | `get_names_for_mentions`: filter user (enabled, System User), invalidasi cache, kebocoran data | checked | Filter dan bentuk respons sama dengan `search.py`. Karat membaca DB setiap request, sedangkan cache upstream `users_for_mentions` tidak dihapus saat full_name berubah (`user.py:374-377` hanya enabled/`allowed_in_mentions`/`user_type`), jadi hasilnya berbeda | G3C-3 |

### Lensa D: scheduler dan job terjadwal (S20, G2-fix-b antrean)

Teks butir dan catatan diterjemahkan dari laporan reviewer (bahasa Inggris).

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| D1 | Setiap slot di-enqueue paling banyak sekali: `ENQUEUE_SCHEDULED` memeriksa ulang token lease secara atomik, dedup `scheduled_job\|\|<name>` selama queued/started, lalu menerapkan pagar slot; envelope sama dengan `ScheduledJobType.enqueue` | unchecked | Keamanan terpenuhi. `scheduler.rs:111-134` memeriksa berurutan token/exp (-1), status hash job queued/started (-2; kunci = `create_job_id(site, scheduled_job\|\|name)` seperti `is_job_enqueued`), lalu pagar `stored >= slot` (-3). Envelope `run_scheduled_job`, antrean dari `get_queue_name`, user Administrator. Liveness tidak terpenuhi: pagar (TTL 86400, hanya ditulis saat enqueue) membuat SJT kelaparan bila job slotnya tidak pernah mencapai Start (direproduksi) | G3D-1 |
| D2 | Lease pemimpin: setara SET NX PX, L = max(3 × tick, 10 dtk), perpanjangan hanya dengan token sendiri, pemimpin lama yang bangun sesudah diambil alih tidak meng-enqueue, dilepas saat shutdown | checked | LEASE (`scheduler.rs:71-87`): perpanjang bila cur == tok, ambil alih bila kunci kosong atau exp < now, selain itu Held. RELEASE hanya menghapus token sendiri. `ENQUEUE_SCHEDULED` menolak cur ~= tok atau exp < now, jadi pemimpin basi tidak bisa enqueue; `now` basi dari pemanggil hanya berarti bila tidak ada yang mengambil alih (tidak berbahaya). lease_ms = max(tick × 3000, 10000). Uji FixedClock `pemimpin_lama_bangun_sesudah_lease_diambil`; G3 mencatat I0 9,2-10,0 dtk dalam 7 run | – |
| D3 | Slot terlambat digabung seperti upstream (`last_execution` diisi saat Start), `get_next_execution`/`is_event_due`/offset maintenance, frekuensi "All" mengikuti `scheduler_interval` | checked | `decide()` memakai base = `last_execution` atau creation atau now, lalu `sjt::get_next_execution` (CRON_MAP; offset Hourly Maintenance dikurangi sebelum dan ditambah sesudah, Daily Maintenance hanya ditambah) dan `is_event_due` <=, sama dengan `scheduled_job_type.py:90-147`. `update_scheduler_log` Karat mengisi `last_execution` saat Start (create_log 1), sama dengan baris 176-187. `scheduler_interval` dibaca dari config site gabungan (`config.rs:184` menggabung common) | – |
| D4 | Tidak aktif (`maintenance_mode`, `pause_scheduler`, `disable_scheduler`, `enable_scheduler`) dan SJT stopped | checked | `inactive_reason` mengikuti urutan `is_scheduler_inactive`/`is_scheduler_disabled` di `utils/scheduler.py`. Config dibaca ulang setiap tick; `enable_scheduler` dari tabSingles (baris tidak ada = nonaktif, sama dengan upstream). Snapshot memakai `stopped = 0` seperti get_all upstream. Dua implementasi lain (`karat-desk misc/scheduler.rs:39-53` dan `scheduler_cmd.rs:69-87`) setara. `run_scheduled_job` melempar InReadOnlyMode saat maintenance, sama dengan `scheduled_job_type.py:216` | – |
| D5 | Manifest `scheduler_events` cocok dengan `hooks.py` dan oracle | checked | `manifest.rs` MANIFEST memuat 42 method dalam urutan `hooks.py:279-359`; uji `schedule.rs` `manifest_cocok_dengan_hooks_scheduler_events` memeriksa dua arah. Oracle (baca, kunci bersama): 42 SJT, 0 stopped, frekuensi Cron 13 / All 4 / Hourly 1 / Hourly Maintenance 9 / Daily 4 / Daily Maintenance 8 / Weekly Long 2 / Monthly 1, cocok dengan hooks; `enable_scheduler` 0. Method yang belum di-port dilewati dengan WARN sekali (S-JOB-01) dan mendaftarkan handler D-4 untuk `execute_event` | – |
| D6 | CLI: `karat schedule`, `dev`, `scheduler enable/disable/pause/resume/status`, `enable-/disable-scheduler`, penolakan DB terlindung, daftar site di baris log pertama | checked | `scheduler_cmd.rs` sama dengan `commands/scheduler.py`: keluaran teks/json, pause/resume menulis bool `pause_scheduler`, enable/disable lewat `set_single_value` lalu commit + invalidasi L1, "Enabled for <site>". `schedule.rs`/`dev.rs`: `require_redis`, `check_sites` menolak PROTECTED_DBS kecuali `ALLOW_KARAT_DEV=1`, dan baris log "karat schedule mulai" memuat sites/tick/L/token sebelum pemeriksaan | – |
| D7 | Submission Queue: lock/unlock/`check_if_locked`, izin `get_latest_submissions` dan `unlock_document`, gerbang `queue_in_background` | checked | `get_signature` = sha224(`'doctype:name'`); lock_path `sites/<site>/locks/<sig.lower()>.lock` (`file_lock.get_lock_path`). `lock()`/`check_if_locked` sama dengan `document.py:2223-2249`; LockedDocuments dilepas saat Ctx job di-drop (after_job `release_document_locks`). `unlock_document` memeriksa write, `get_latest_submissions` read (`document.py:3826`, `submission_queue.py`). Gerbang `queue_in_background` dan not `is_scheduler_inactive` sama dengan `save.py:42/74` dan `bulk_update.py:93`. Hanya diperiksa statis (waktu terbatas); handoff-s20 mencatat `read/jobs/submission_queue_latest` 8/8 terhadap oracle | – |
| D8 | Uji acceptance 3 I0-I4: pemeriksa tidak lulus hampa | checked | `scheduler_two_procs.rs:400-560`. I1 menolak enqueue ganda per slot, start ganda per jendela enqueue, dan jumlah SJL ≠ eksekusi. I2 hanya memaafkan `Refusal::Dedup` slot sebelumnya (merged_ok); "slot sudah di-enqueue" (kind=slot) tidak diterima sebagai penggabungan, jadi slot hilang membuat uji gagal. Skenarionya tidak memicu G3D-1 karena setiap job mencapai Start. Tidak dijalankan ulang (tanpa biner uji siap pakai, dan build dilarang); G3 mencatat 7 run lulus | (G3D-1) |
| D9 | After-commit dijalankan sebelum ack (G2A-1) | checked | `worker.rs:141-215` menjalankan `jobs_bridge::run_after_commit` di dalam future `run` yang di-select bersama heartbeat, baru kemudian `finish`. CommitFlush di Ctx job (`after_commit.rs:286-300`) menjalankan item Job di setiap commit tengah. Jalur sukses, gagal, dan commit gagal di execute semuanya mengembalikan `after_commit: Some(ctx)`. Uji `worker_abort_saat_after_commit_belum_ack`, `worker_abort_commit_tengah_tidak_meninggalkan_berkas` | – |
| D10 | Jalur ulang: AfterRollback dijalankan dan DeferredJobs commit tengah tidak dibuang (G2A-2) | checked | Cabang retryable `execute.rs`: rollback, lalu `jobs_bridge::run_after_commit` (item after_rollback dan sisa item ready), lalu `drop(ctx)` (juga melepas LockedDocuments, seperti `frappe.destroy`), sleep (retry+1), ulang sampai MAX_RETRY 5, seperti `background_jobs.py:execute_job`. Uji `ulang_deadlock_menjalankan_after_rollback_dan_commit_tengah` | – |
| D11 | Error Log deferred "Failed to run after transaction callback" (G2A-3) dan enqueue gagal saat Redis OOM (G2A-4) | checked | `push_after_commit` (`after_commit_jobs.rs:36-41`) dan `apply_fs_logged` memanggil `callback_failed`, yang menulis `log_callback_error` ke `insert_queue_for_Error Log` deferred; judul sama dengan `database.py` `run_after_transaction_callbacks`. `enqueue.lua` HSET (denyoom) lebih dulu. Di `ENQUEUE_SCHEDULED` tulis pertama adalah SET (denyoom), jadi saat OOM skrip ditolak tanpa efek (Redis `scriptVerifyOOM` hanya memeriksa sebelum tulis kotor pertama). Lengan Job/Invalidate hanya mencatat log (DEV-29, butir terbuka handoff-g2fixb) | – |
| D12 | `truncate.lua` membersihkan entri kedaluwarsa (RQ `get_job_ids cleanup=True`) | checked | ZREMRANGEBYSCORE failed 0 now per antrean, lalu ZRANGE from = limit-1. Skor `finish.lua`/`reap.lua` berupa kedaluwarsa ms atau +inf, jadi job permanen tidak tersentuh. `truncate_failed` meneruskan `limit.saturating_sub(1)`, sama dengan `truncate_failed_registry` `(conf or RQ_FAILED_JOBS_LIMIT) - 1` | – |
| D13 | `deferred_insert` dan `save_to_db`/`insert_record` | checked | `karat-desk deferred_insert.rs:225-288` vs `deferred_insert.py`: prefix get_keys; llen > 0 dan count ≤ 10000; lpop/json; dict dibungkus list; commit tiap 100; deadlock/timeout → rollback, LPUSH record yang belum ter-commit beserta sisanya, raise ulang; galat lain dicatat dan return False. Redis tak terjangkau → `insert_record` per elemen. `insert_queue_for_*` kunci persisten. Duplikat di `karat_doc::error_log::deferred_insert` menulis kunci yang sama (tanpa tindakan, handoff-s20) | – |
| D14 | `write/jobs/scheduled_job_type_stop` (G2-fix-c, DEV-56): paritas dan biaya | checked | `4a40e0f`: langkah Cron sah dipindah sebelum `0 0 31 2 *`; langkah itu membandingkan status+exc_type dengan deviation DEV-56 (oracle 500 HTML meninggalkan transaksi terbuka, Karat 500 JSON dengan rollback, fail-safe). Langkah konsistensi baca berikutnya memeriksa db_check di kedua sisi. Alasan handoff-g2fixc cocok dengan upstream (json_handler orjson memanggil `next_execution` yang melempar CroniterBadDateError). DEV-52 mencakup sisi scheduler untuk SJT yang sama | – |
| D15 | `clear-cache`, `clear_doctype_cache`, dan restore tidak menghapus `karat:jobs:*`/`karat:sched:*` | checked | PERSISTENT_CACHE_KEYS memuat `karat:jobs:*` dan `karat:sched:*`. `clear_doctype_cache` memakai `delete_pattern_keep('*{dt}*', KARAT_RESERVED_KEYS)` (`karat-meta cache.rs:485`); restore memakai `delete_pattern_keep('*', KARAT_RESERVED_KEYS)` (`restore.rs:702`); prefix `delete_keys` lain tidak mencapai `karat:`. Efek samping: `karat:sched:slot:*` yang dipertahankan melewati restore memicu varian restore G3D-1 | (G3D-1) |

### Lensa E: backup, restore, maintenance (S21) dan CI/harness (G2-fix-c)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| E1 | Ekstraksi tar restore (`--with-public-files`/`--with-private-files`): traversal/symlink/`--strip 2` sama dengan upstream (GNU tar dari cwd site), salinan ke site dir, berkas masukan pengguna tidak dirusak | unchecked | Traversal dan symlink sama dengan upstream karena keduanya memanggil GNU tar 1.34 yang sama (`restore.rs:827-833` = `installer.py:extract_files` 1103-1106). Masalahnya di langkah salin: `std::fs::copy` ke `<site_dir>/<nama>` memotong tar masukan menjadi 0 byte bila tar sudah berada di path itu, sedangkan upstream `shutil.copy2` melempar SameFileError | G3E-2 |
| E2 | Dekompresi gzip/ukuran: header 256 byte, `contains_auth` streaming, impor per baris tanpa memuat dump utuh; filter sandbox/DEFINER sama dengan dua sed upstream | checked | `read_dump_header` membatasi 256 byte (sama dengan `get_db_dump_header`). `contains_auth` memindai per blok 64 KiB dengan carry. `feed` membaca `read_until` per baris (sed juga menyangga satu baris). `drop_line` ekuivalen pola sed `db_manager.py:83-86` (uji `filter_baris_seperti_sed`). Stdout/stderr client ditampung di memori, sama dengan `execute_in_shell`. Sandbox ikut dibuang seperti upstream (paritas) | – |
| E3 | Kredensial client MariaDB (DEV-51): password tidak di argv/env, berkas opsi 0600 `create_new` bernama acak, mengalahkan `~/.my.cnf`, topeng `--verbose`, pesan galat | unchecked | Password tidak di argv. Berkas opsi 0600, `create_new`, nama acak 16 hex. Grup client lengkap dan ditaruh sesudah `!include`. Topeng benar (`--password=**********` di keluaran verbose). Galat `run_sql` tanpa SQL. Kekurangan: `defaults_content` tidak meng-escape `"`, jadi password yang memuat `"` lalu `#` terpotong; berkas opsi juga tertinggal saat SIGINT | G3E-1, G3E-3 |
| E4 | Berkas backup dan salinan site_config: izin, isi rahasia, urutan langkah (dump, config, files, enkripsi), dan rollback per langkah vs BackupGenerator | checked | Urutan dan `delete_if_step_fails` sama dengan upstream. Salinan config dibuat dengan izin umask (0664 di uji E2E) dan memuat db_password/encryption_key, persis seperti `copy_site_config` upstream (open 'w'); tidak dienkripsi dan diambil sebelum `backup_encryption_key` dibangkitkan, juga sama dengan upstream. Catatan pengerasan di bagian 4.5 | – |
| E5 | Enkripsi backup: kunci Fernet dari CSPRNG ditulis ke site_config, passphrase gpg lewat stdin, gpg gagal = berkas tanpa enkripsi seperti upstream | checked | `fernet_key` memakai getrandom 32 byte lalu urlsafe b64 (44 karakter); `update_site_config` dan generated_key dipakai ulang. `gpg_run` memakai `--batch --passphrase-fd 0` (upstream menaruh passphrase di argv). Status keluar gpg tidak dicek, sama dengan `execute_in_shell` tanpa `check_exit_code`; rename `.gpg` yang gagal berujung "Files are stored without encryption", sama dengan upstream. E2E: backup ber-`encrypt_backup=1` menghasilkan paket 0x8c0d | – |
| E6 | Restore/partial-restore terenkripsi (`decrypt_backup`): deteksi paket OpenPGP, urutan kunci (argumen/env, site config, prompt), pembersihan plaintext dan pengembalian berkas asli di semua jalur keluar | unchecked | Deteksi tag 3 (0x8c-0x8f, 0xc3), urutan `_get_encryption_key`, dan cek "Decryption failed" sama dengan upstream. Jalur galat biasa dibersihkan Drop. Saat SIGINT/Ctrl+C, Drop tidak berjalan: dump plaintext tertinggal di path `-enc` dan berkas asli tetap bernama `.gpg`. Upstream (contextmanager try/finally) membersihkannya saat KeyboardInterrupt | G3E-3 |
| E7 | restore: `setup_database` (CREATE USER/DROP/CREATE/GRANT, host dari `select user()`, escape identifier/literal), validasi partial/downgrade/`__Auth` sebelum DB disentuh, kunci `site_restore`/`bench_new_site` | checked | `setup_database` sama dengan `setup_db.py:setup_database` dan DbManager; `sql_str`/`ident` meng-escape (upstream memakai f-string). Urutan validasi sama dengan `restore_backup`. `clear_site_locks` menghapus `locks/` saat `site_restore` dipegang, sama dengan upstream. E2E restore ke `karat_m5r35` berhasil dan membuat user dengan host hasil `select user()` seperti upstream | – |
| E8 | partial-restore: tanpa drop DB, tolak backup penuh, impor dengan user site, cache semua proses diinvalidasi; encryption_key site tidak diubah | checked | `partial_inner` (`restore.rs:987-1027`) sama dengan `site.py:partial_restore` dan `installer.partial_restore`. `purge_site_cache` menghapus `<db>\|*` kecuali kunci job/sched, lalu `epochs.bump(All)` dan `publish_invalidate(All)` (meta/kolom/singles L1 semua proses). site_config dan encryption_key tidak disentuh (paritas) | – |
| E9 | Mode maintenance pipeline: `maintenance_mode`/`allow_reads_during_maintenance` (truthiness Python, kunci tidak ada = True), dipasang sebelum query pertama, falsy = SessionStopped 503 | checked | `pipeline.rs:523-550` = `app.py:init_request` 203-207 dan `setup_read_only_mode`; dipanggil pertama di `run()` sebelum `make_form_dict`. Config dibaca ulang dengan TTL 60 dtk, sama dengan `site_cache(ttl=60)` (`sites.rs:28`). Uji `maintenance.rs` sesuai golden cli.md 3.8 | – |
| E10 | Jalur tulis turunan saat baca-saja: Tx lintas commit/rollback, after-commit dan job Inline, `commit_after_response`, sesi, Socket.IO, scheduler/`run_scheduled_job`, koneksi detached, DDL | checked | `Tx::conn` membuka BEGIN_READ_ONLY di setiap transaksi baru (`tx.rs:256-266`); `inherit_read_only` dipakai `after_commit.rs:64` dan `after_commit_jobs.rs:97`; `add_viewed` dan `add_seen` dilewati saat read_only; update/delete sesi dilewati (`session.rs:672,918,956`); lookup identitas realtime memanggil `setup_maintenance`, dan has_permission lewat loopback HTTP; scheduler/`run_scheduled_job`/`activate_scheduler` memeriksa `maintenance_mode`; pemakaian pool detached produksi hanya baca. DDL lolos di transaksi READ ONLY (diuji di DB pribadi MariaDB 11.8.9: CREATE/ALTER sukses, INSERT 1792), sama dengan upstream `sql_ddl`, jadi bukan temuan. Job antrean Redis berjalan tanpa read-only, sama dengan worker RQ upstream | – |
| E11 | O2b `ciopt`: profil (debug-assertions/overflow-checks, panic sama dengan dev), stamp rev/sha256/dep-info, biner basi ditolak exit 2 sebelum kunci, `ci.sh` menolak tree kotor, build gagal = tahap gagal | checked | `Cargo.toml:168-173` inherits dev (panic unwind dan override paket ikut), opt-level 2, debug-assertions dan overflow-checks true. `ciopt_stale_reason` (`difftest.sh:142-162`) memeriksa biner, stamp, rev, sha256, dep-info `karat.d`, dan manifest; stamp dihapus sebelum build. `resolve_karat_bin` dipanggil sebelum kunci dan pemulihan. `ci.sh:201` menolak tree kotor. `stage_difftest`: build gagal membuat rc=1. Celah kecil tanpa laporan di bagian 4.5 | – |
| E12 | Runner: `DIFFTEST_ORACLE_SOCKETIO` hanya untuk OE dan `redis_check` tidak melonggarkan (galat baca, sumber tidak ada, atau di luar jendela = beda) | checked | `main.rs:1574-1587` menolak `DIFFTEST_ORACLE_SOCKETIO`/`REDIS`/`FILES` untuk oracle hidup. `oe_socketio_addr` hanya menerima 127.0.0.1 port 19900-19999. `compare_redis`/`redis_count` (`runner.rs:231-263`, `2414-2437`): galat salah satu sisi, sumber yang tidak dikonfigurasi, dan `TIDAK-DIJALANKAN` di luar jendela semuanya menjadi baris beda, jadi langkah Fail | – |
| E13 | Skenario yang diubah G2-fix-c tidak dilonggarkan (`error_log_insert_limited`, `scheduled_job_type_stop` DEV-56, `timeline_assign_events`) | checked | Di `error_log_insert_limited`, `redis_check` delta 1 hanya ditambahkan. Di `scheduled_job_type_stop`, langkah DEV-56 ditambah langkah db_check "tanpa tulisan ter-commit" yang ketat. Ketidaktepatan kata di handoff-g2fixc dicatat di bagian 4.5 | – |
| E14 | `oracle-sandbox.sh` kelas `v` dan pola tahap `G<n>-fix`; `is_oe_db_name` Rust; rentang port OE | checked | `sandbox_check_db` `^karat_m5(s\|g\|r\|v)[0-9]{2}_(oe\|fx\|a5..)$` dan `sandbox_check_stage` menerima `g<n>-fix(-x)` serta `vNN`. `is_oe_db_name` (`main.rs:1543`) menerima 1-2 digit, sedikit lebih longgar daripada sandbox, tetapi tetap berawalan `karat_m5` dan berakhiran `_oe`, sehingga DB oracle hidup tidak pernah cocok. OE_HTTP_PORTS 19700-19999 menolak 8020 | – |
| E15 | Uji bolak-balik backup/restore benar-benar berjalan di CI sesudah `0589c43` (`KARAT_TEST_DB_ROOT_PASSWORD` diekspor), tidak lolos diam-diam | checked | `target/ci/20261218T182316Z/rust-db.log`: `bolak_balik_db` "has been running for over 60 seconds" lalu ok, dan `validasi_restore_golden` ok. Pesan lewati di uji tetap ada (konvensi uji DB) tetapi tidak terpicu di CI | – |

## 2. Temuan mentah per lensa

Ditulis dari laporan reviewer. Severity di sini usulan reviewer; putusan dan severity akhir ada di bagian 3. Bukti
lengkap ada di scratch reviewer (`progress.md` per lensa).

### Lensa A

**G3A-1** (butir A6; usulan minor, correctness; butuh verifikasi tulis). Default Int/Check lebih dari 4.300 digit:
Karat menulis semua digit ke DDL (gagal 1067), padahal `cint()` upstream mengembalikan 0 sehingga DDL berhasil dengan
`DEFAULT 0`. Path: `crates/karat-core/src/pystr.rs` (`cint_str_big` 298-308 → `py_int_digits` 325-),
`crates/karat-db/src/schema/column.rs` (`cint_opt` 171-173, `sql_default` 183-186). Upstream:
`frappe/utils/data.py:cint` 1183-1192 (`int(s)`; bila gagal `int(float(s))`; bila gagal default 0). Di Python 3.14
`int()` menolak teks yang lebih panjang dari `sys.int_info.default_max_str_digits` (4300) dengan ValueError, `float()`
mengembalikan inf, lalu `int(inf)` memicu OverflowError, sehingga hasilnya 0.
`frappe/database/schema.py:DbColumn.get_definition` 230-231 (`default = cint(self.default)`) lalu menghasilkan
`DEFAULT 0`. Bukti: interpreter oracle (`docker exec` di container backend, baca saja, di bawah `oracle_lock_shared`):
Python 3.14.8; `cint("1"*4300) > 0` True, `cint("1"*4301)` 0, `cint("0"*4300+"1")` 1. Di Karat `py_int_digits` tidak
membatasi jumlah digit (dok: "digit sebanyak apa pun"), padahal `karat-core/src/html/json_py.rs:33-34` sudah mengenal
`PY_INT_MAX_STR_DIGITS = 4300`. Probe Karat pribadi `karat_m5r31` :19631 (biner `target/debug` 18 Des 17.36; kode
produksi tidak berubah sesudahnya): POST Custom Field `{dt: KT Customize, fieldname: custom_r31_bigint, fieldtype: Int,
default: "1"×4301, insert_after: title}` → 500 `(1067, "Invalid default value for 'custom_r31_bigint'")`; baris Custom
Field ter-commit oleh `sql_ddl` (default 4.301 karakter) tanpa kolom di tabKT Customize. Batas 4.300 digit tetap 1067
di kedua sisi, jadi uji G2B-1 yang ada (9223372036854775808) tetap benar. Saran: di `py_int_digits`/`cint_str_big`,
bila jumlah digit (tanpa tanda dan `_`) melebihi 4300, perlakukan seperti ValueError `int()` lalu lanjut ke
`py_float_str` → `py_int_from_float` (teks sepanjang itu menjadi inf, jadi `PyInt::Small(0)`; nol di depan tetap
memberi nilai kecil seperti oracle). Pakai satu konstanta bersama dengan `json_py.rs`, tambah uji unit (4300 → Big,
4301 → 0, `"0"×4300+"1"` → 1) dan uji DDL di `schema.rs`, dan periksa pemanggil `cint_str_big`/`cint_big` lain
(RULE2-4 v2 start/limit) yang ikut berubah ke arah paritas.

**G3A-2** (butir A13; usulan minor, robustness; butuh verifikasi tulis). Langkah 18
`write/customize/validation_errors` (dbdiff isi) bergantung pada hash seed proses oracle, dan lulus di G3 hanya karena
seed master gunicorn yang kebetulan berjalan sekarang. Path: `scenarios/write/customize/validation_errors.yaml`,
`crates/karat-doc/src/custom/customize_form.rs` (800-833). Upstream:
`frappe/custom/doctype/customize_form/customize_form.py:delete_custom_fields` 552-560 (`fields_to_remove = {...} -
{...}` lalu `for fieldname in fields_to_remove`: iterasi set str, urutan hash acak per interpreter). Karat menghapus
dalam urutan meta (deterministik). Bukti: oracle (`docker exec`, baca saja): `PYTHONHASHSEED` tidak di-set; PID 1
gunicorn `--workers=2 --threads=4 --worker-class=gthread --preload`, sehingga worker hasil fork berbagi seed master
selama container hidup. Tiga interpreter berturut-turut mencetak set `{custom_a, custom_b, custom_c}` dengan urutan
berbeda. handoff-s16 (status ORCH pra-G3) dan [handoff-keputusan.md](handoff-keputusan.md) bagian 13 isu (b): langkah
18 gagal OE vs Karat di biner sebelum dan sesudah K-M5-44 karena urutan baris tabComment/tabDeleted Document dua Custom
Field yang dihapus. handoff-wave3 hanya mencatat langkah itu lulus di W4 dan run full, dengan container oracle "Up 3
days" (seed sama). Skenario tidak berubah sejak `7e6b4c0`. `crates/karat-difftest/src/dbdiff.rs:645` memasangkan baris
menurut urutan H1 yang diawali creation, jadi urutan penghapusan menentukan hasil. Akibatnya, sesudah backend oracle
dinyalakan ulang (mis. host reboot lalu `docker start`), peluang gagal permanen sekitar 50%, dan itu bisa memblokir tiga
run full berturut-turut M5-D23 tanpa perubahan kode. Saran: jadikan skenario deterministik tanpa melonggarkan isi: (a)
pecah langkah sehingga setiap `save_customization` hanya menghapus satu Custom Field non-standar, atau (b) aturan dbdiff
khusus skenario untuk tabDeleted Document/tabComment yang memasangkan baris menurut isi (`deleted_name`/
`reference_name`), bukan urutan creation, dengan komentar yang merujuk set upstream. Urutan Karat jangan diubah, karena
upstream tidak punya urutan tetap untuk ditiru. Bukti lulus sebaiknya diambil dari beberapa OE segar.

Catatan reviewer A tanpa nomor temuan (dirutekan di bagian 4.5): `drop_columns`/`rename_column` menyisipkan nama kolom
lama dari DB tanpa `quote_ident` (paritas upstream); dry-run `trim_table` hanya membuang L1 lokal. Lima belas butir
diperiksa terhadap HEAD `e26a542`; tidak ada temuan di DEV-48, DEV-49, jalur injeksi DDL, pemindai G2B-2, G2B-3, dan
meta gabungan.

### Lensa B

**G3B-1** (butir B8; usulan **major**, security; tanpa verifikasi tulis). `reset_password` membocorkan keberadaan user
aktif (501 D-4 vs 200 generik) bila Email Account keluar ada. Path:
`crates/karat-desk/src/user_admin/account.rs:166-197`, `:206-222`, `docs/stubs.md:88` (S-AUTH-13). Upstream:
`frappe/core/doctype/user/user.py:reset_password` 1415-1442 (komentar "Always return the same generic response
regardless of whether the user exists, is disabled, or is restricted ... (CWE-204)"; semua Exception ditelan lewat
`clear_messages` + `log_error`, lalu selalu msgprint generik 200). Bukti: Karat pribadi `karat_m5r32` :19632 dengan satu
baris tabEmail Account (`enable_outgoing=1`, `default_outgoing=1`), `reset_password` sebagai Guest: `user_limited` → 501
NotImplementedError "Karat M1: email reset password (Email Account keluar)"; user yang tidak ada → 200 "If this email
is registered with us..."; `user_disabled` → 200 generik; permintaan ke-4 → 429. Penyebab: `password_reset_mail`
(`account.rs:166-188`) melempar D-4 hanya di cabang user aktif (`reset_password_try` 191-199), dan `reset_password`
tidak menelan NotImplementedError (211). Kunci reset ikut rollback (`reset_password_key` tetap kosong). Baris S-AUTH-13
tidak mencatat efek enumerasi ini. Saran: tetap fail-closed tanpa oracle enumerasi. Periksa syarat D-4
(`reset_password_template` terisi, atau `has_outgoing_email_account`) di awal `reset_password` sebelum `get_user_doc`,
sehingga D-4 berlaku untuk setiap nilai user (termasuk user tidak ada, nonaktif, dan Administrator) dan respons tidak
bergantung pada keberadaan user. Tambah kalimat "tanpa enumerasi" di baris S-AUTH-13, dan uji yang membandingkan
status/badan untuk user ada vs tidak ada dengan Email Account keluar.

**G3B-2** (butir B13; usulan **major**, correctness; tanpa verifikasi tulis). `change_password` atau simpan User dengan
`new_password`: D-4 Security Alert dilempar sesudah commit tengah, jadi respons 501 padahal sandi baru sudah tersimpan
dan sesi terhapus. Path: `crates/karat-doc/src/user/update.rs:278-316`, `crates/karat-auth/src/session.rs:666-700`,
`crates/karat-desk/src/user_admin/account.rs:50-62`. Upstream: `frappe/core/doctype/user/user.py:set_new_password`
407-443 (`_update_password(logout_all_sessions)` lalu sendmail Security Alert bila Email Account keluar ada);
`frappe/utils/password.py:update_password` 137 → `clear_sessions(keep_current=True, force=True)` →
`sessions.py:delete_session` yang `commit(chain=True)`. Upstream mengirim email dan tidak gagal; di Karat langkah email
adalah D-4, sehingga D-4 jatuh sesudah commit tengah. Bukti: Karat :19632 dengan Email Account keluar (lihat G3B-1);
`user_perm` punya 1 sesi. Administrator memanggil `frappe.core.doctype.user.user.change_password`
(`logout_all_sessions` bawaan 1) → 501 "Karat M1: email Security Alert password diganti (Email Account keluar)".
Sesudahnya tabSessions `user_perm` 1 → 0, sesi lama 401 SessionExpired, login dengan sandi baru 200, sandi lama 401.
Simpan User sendiri rollback (tidak ada Version, `last_password_reset_date` tetap NULL). Kontrol `logout_all_sessions=0`
→ 501 dan sandi tidak berubah. Jadi penyebabnya commit tengah `delete_session_hash` (`session.rs:697`
`commit_and_chain`) di dalam `karat_auth::password::update_password` (`update.rs:291`), yang berjalan sebelum
pemeriksaan D-4 di `update.rs:309-314`. Jalur yang sama: dialog Change Password/My Settings user atas dirinya
(`clear_sessions` keep_current menghapus sesi lain lalu commit). Saran: naikkan pemeriksaan D-4 S-AUTH-13
(`outgoing_email_account_exists`) ke awal `set_new_password`, sebelum `karat_auth::password::update_password`. Lebih
aman lagi: periksa di User.validate sebelum `check_enable_disable`, karena commit tengah `logout_user` juga ada di sana.
Tambah uji DB: simpan User dengan `new_password` dan `logout_all_sessions=1`, target bersesi, Email Account keluar ada →
501, `__Auth` dan tabSessions tidak berubah. Pertimbangkan aturan umum di ADR 0003: D-4 di jalur yang memuat commit
tengah (J1, `clear_sessions`) wajib diperiksa sebelum commit pertama.

Catatan reviewer B tanpa nomor temuan (dirutekan di bagian 4.5): Version User menyimpan nilai Int berformat string
(`'2'`, `'9'`), kemungkinan paritas format `get_diff` v16, tidak diperiksa lebih jauh. Kedua temuan baru terpicu bila
site punya Email Account keluar (`default_outgoing=1`); fixture v5 tidak punya, jadi skenario dan CI tidak menangkapnya,
padahal kondisi itu umum di deployment nyata. Pola umumnya (D-4 yang menyusul commit tengah J1/`clear_sessions`
melanggar fail-closed) layak menjadi butir periksa untuk controller lain.

### Lensa C

**G3C-2** (butir C2; usulan **major**, robustness; tanpa verifikasi tulis). Satu komentar teks polos di luar subset
markdown2 membuat `getdoc`, `get_docinfo`, dan `savedocs` dokumen 501 untuk semua user; pemicunya pembaca mana pun lewat
`add_comment`. Path: `crates/karat-desk/src/form/docinfo.rs:482`, `crates/karat-core/src/markdown/mod.rs:85-101`,
`crates/karat-desk/src/timeline/form_utils.rs:61-107`, `docs/stubs.md:113` (S-DESK-09). Upstream:
`frappe/desk/form/load.py:add_comments` (`c.content = frappe.utils.markdown(c.content)`);
`frappe/utils/__init__.py:markdown` → `frappe/utils/data.py:md_to_html` (markdown2 tidak gagal untuk teks seperti `[1]`
atau `C:\data`); `frappe/desk/form/save.py:send_updated_docs` → `get_docinfo`; `frappe/desk/form/utils.py:add_comment`
(cukup izin read). Bukti: Karat pribadi `karat_m5r33` :19633 (biner G3). (1) Token `user_limited`: `add_comment`
`reference_doctype=KT Timeline`, `reference_name=kt5-timeline-1`, `content="Lihat lampiran [1] atau C:\data"` → 200;
Comment tersimpan apa adanya (teks tanpa tag lolos `sanitize_html`). (2) Administrator `getdoc` dokumen itu → 501
NotImplementedError "Karat M1: isi Comment dengan sintaks markdown2 di luar subset Karat (tautan atau gambar)". (3)
Administrator `savedocs` dokumen yang sama (action Save) → 501 dengan pesan sama, transaksi di-rollback (`modified`
tetap). Upstream merender teks itu sebagai `<p>...</p>`. Registri S-DESK-09 menilai jalur ini "masukan eksotis yang
sudah fail-closed" dengan alasan isi dari Desk (Quill) selalu ber-tag HTML. Padahal pemicunya cukup teks polos dengan
`[ ]`, backslash, `|`, indentasi 4 spasi, hr, atau daftar longgar dari API/integrasi, dan cakupan kegagalannya seluruh
form dokumen (buka dan simpan) untuk semua user sampai Comment dihapus lewat API. Saran: perlebar subset markdown2 untuk
teks polos yang sering muncul: `[ ]` yang tidak membentuk sintaks tautan/gambar/rujukan, backslash yang tidak mendahului
karakter escape markdown2, `|` tanpa baris pemisah tabel, dan baris berindentasi (blok kode sederhana); korpus emas
ditambah dari `oracle/scripts/gen_markdown2_corpus.py`. Bila tidak, ORCH memutuskan ulang S-DESK-09 (aturan K32) dengan
menyebut cakupan kegagalan seluruh `getdoc`/`savedocs` dan pemicu dari user read-only, lalu menambah kasus ini di
skenario (D-4 yang terlihat di `read/timeline/docinfo_comments`). Jangan mengganti dengan respons karangan.

**G3C-1** (butir C8; usulan minor, security; tanpa verifikasi tulis). `get_next` dengan `sort_field` ber-mask membuka
urutan nilai asli bagi user tanpa izin unmask (lolos dari fail-safe DEV-45/K-M5-33). Path:
`crates/karat-desk/src/timeline/form_utils.rs:266-341`, `docs/deviations.md:61` (DEV-45). Upstream:
`frappe/desk/form/utils.py:get_next` (`current_sort_value = frappe.db.get_value` tanpa izin; `composite_condition` dan
orderby atas `table[sort_field]` ditambahkan lewat pypika `.where`/`.orderby` di luar Engine, jadi
`frappe/database/query.py:Engine._check_field_permission` dan mask tidak berlaku). Bukti: oracle hidup (kunci bersama,
token `user_limited`, baca saja) dan Karat pribadi :19633 identik. `get_next` `doctype=KT Types sort_field=masked_note
sort_order=asc prev=0`: ktt-001 → ktt-002, ktt-004 → ktt-006, ktt-003 → ktt-005, ktt-shared-1 → "No further records"
(nilai terbesar). Rantai di Karat ktt-057 → ktt-058 → ktt-004 → ktt-006 → ktt-012 → ktt-014 → ktt-020, yaitu batas grup
NULL/`''` ke `'0812-...'` sesuai ORDER BY `masked_note` di DB oracle. Pembanding: `frappe.client.get_list` KT Types
`order_by='masked_note asc'` untuk `user_limited` di Karat diganti diam-diam menjadi creation desc sesuai K-M5-33, dan
filter `masked_note like '0812%'` 403 (oracle `get_count` 15). Jadi `get_next` satu-satunya jalur M5 yang masih
membuka "ORDER BY membuka urutan nilai" yang ditutup DEV-45. `sort_field=hidden_amount` (permlevel 2, tak terbaca
`user_limited`) juga bocor di kedua sisi (ktt-001 → ktt-008): bug upstream yang ditiru, kandidat GHSA. Dengan dokumen
pivot yang nilai field ber-mask-nya bisa ditulis user (role ber-write tanpa mask), perbandingan `sort_col > cur`
memulihkan nilai lewat pencarian biner; ini belum dibuktikan (butuh tulis). Saran: terapkan K-M5-33 di `get_next`.
`sort_field` ber-mask bagi user tanpa unmask dipakai di kondisi WHERE (pembanding), jadi semestinya PermissionError
seperti filter; alternatifnya ganti diam-diam ke creation seperti ORDER BY (ORCH memilih). Perluas baris DEV-45 (lokasi
`form_utils.rs:get_next`) dengan langkah ber-deviation di `read/timeline/get_next` (`user_limited`, KT Types,
`masked_note`) dan kontrol `user_sysmgr`. Kebocoran permlevel (`hidden_amount`) dibawa ORCH ke draf GHSA atau
diperlakukan fail-safe yang sama.

**G3C-3** (butir C15; usulan minor, correctness; butuh verifikasi tulis). `get_names_for_mentions` tanpa cache
menampilkan full_name terbaru, sedangkan oracle tetap memakai cache `users_for_mentions` yang basi; perbedaan ini tidak
tercatat di DEV. Path: `crates/karat-desk/src/search/mentions.rs:1-6`, `:20-35`. Upstream:
`frappe/desk/search.py:get_names_for_mentions` (`frappe.cache.get_value('users_for_mentions', get_users_for_mentions)`,
tanpa kedaluwarsa); `frappe/core/doctype/user/user.py:on_update` 374-377 (`users_for_mentions` hanya dihapus bila
enabled, `allowed_in_mentions`, atau `user_type` berubah; `frappe.clear_cache(user=)` → `clear_user_cache` tidak
menyentuh kunci global ini). Bukti: Karat pribadi, Administrator `get_names_for_mentions` `search_term=Terbatas` → value
"User Terbatas"; `set_value` User `user_limited` `first_name=Zeta` → 200; `search_term=Zeta` → value "Zeta";
`search_term=Terbatas` → `[]`. Menurut kode upstream, oracle dengan cache hangat tetap mengembalikan "User Terbatas"
(`search_term=Zeta` → `[]`) sampai enabled/`allowed_in_mentions`/`user_type` berubah atau cache dibersihkan. Dok modul
(`mentions.rs:3-6`) menyatakan "hasilnya sama selama invalidasi upstream lengkap", padahal invalidasi upstream tidak
mencakup full_name (juga email). Saran: tiru cache upstream (kunci `users_for_mentions`/`user_groups` di Redis Karat
dengan invalidasi di titik yang sama; `karat-doc/src/user/update.rs` sudah menghapus `users_for_mentions`, tambahkan
`user_groups` di controller User Group). Bila memilih tetap segar, catat DEV baru (perilaku tanpa basi) dan perbaiki
dok modul. Tambahkan langkah OE di `write/` (reset) yang mengubah first_name lalu mencari.

Catatan reviewer C tanpa nomor temuan (dirutekan di bagian 4.5): teks baris DEV-50 merujuk uji unit
`timeline::tag::tests` yang hanya menguji `filter_tags`/`parse_list`; DEV-50 memanggil has_permission per baris (N
query untuk tag `%` di DocType besar, soal performa); errata E-22 milik S26 belum ditulis.

### Lensa D

Diterjemahkan dari laporan reviewer (bahasa Inggris).

**G3D-1** (butir D1; usulan **major**, correctness; tanpa verifikasi tulis). Pagar slot `stored >= slot` dengan TTL
24 jam membuat Scheduled Job Type kelaparan sampai 24 jam bila job untuk slot itu tidak pernah mencapai Start atau
`last_execution` mundur (restore); upstream meng-enqueue ulang pada tick berikutnya. Path:
`crates/karat-jobs/src/scheduler.rs`, `crates/karat-cli/src/restore.rs`, `crates/karat-doc/src/scheduled_job_type.rs`.
Upstream: `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:ScheduledJobType.enqueue` 71-88 (hanya
`is_event_due()` dan `is_job_in_queue()`; tidak ada memori per slot) dan `get_next_execution` (base = `last_execution`
or creation); `run_scheduled_job` 216 (maintenance_mode melempar InReadOnlyMode sebelum execute, jadi `last_execution`
tidak diisi); `utils/scheduler.py:enqueue_events`. Tick upstream berikutnya sesudah job gagal atau sesudah restore
melihat `is_event_due()` True dan `is_job_in_queue()` False, jadi meng-enqueue. Bukti: `scheduler.rs:125-129`
(`ENQUEUE_SCHEDULED`): `stored = GET slot_key or -1; if stored >= slot then return -3; SET slot_key slot EX ttl`, dengan
`SLOT_TTL_SECS = 86_400` (`scheduler.rs:60`). Kunci hanya ditulis saat enqueue dan tidak pernah dibersihkan bila job
gagal atau ditinggalkan. `decide()` menghitung ulang slot yang sama dari `last_execution` yang sama, jadi setiap tick
mengembalikan SlotTaken. `restore.rs:702` mempertahankan `karat:sched:*` (KARAT_RESERVED_KEYS) sementara DB pulihan
memundurkan `last_execution`. Direproduksi di Karat pribadi `karat_m5r34` (tick 1, SJT `save_to_db` Cron
`* * * * * */2`, create_log 1): (A) fase 1 `schedule` tanpa worker meninggalkan job queued; fase 2 `maintenance_mode=1`
lalu `worker --burst` mencatat "InReadOnlyMode: Scheduled jobs can't run in maintenance mode." dan job failed,
`last_execution` tidak berubah; fase 3 maintenance dicabut, worker + schedule 10 dtk: slot di-enqueue 0, "slot sudah
di-enqueue" 9, job selesai 0, SJL kosong. (B) Varian restore: sesudah 3 run normal (SJL Complete 3, TTL kunci slot
86397), `last_execution` dimundurkan 5 menit (efek backup lama); 8 dtk berikutnya: enqueue 0, SlotTaken 7, job selesai
0, TTL kunci slot 86387 dtk. Uji FixedClock `slot_atomik_dedup_dan_pagar` hanya mencakup pandangan basi sesudah job
berjalan, bukan slot yang job-nya tidak pernah berjalan. Pemeriksa acceptance 3 akan menganggap slot hilang sebagai
kegagalan I2, tetapi skenarionya tidak memicu jalur ini. Pemicu lain di jalur yang sama: galat DB sementara (lock
wait/deadlock) di `log_status('Start')` yang galatnya ditelan `run_scheduled_job`, dan job yang ditinggalkan sesudah
`job_max_attempts` sebelum Start. Terdampak antara lain `save_to_db` tiap 15 menit (Error Log, Route History, dan
Access Log menumpuk di Redis), `clear_expired_sessions`, dan `sync_user_settings`. Saran: persempit pagar ke jendela
pandangan basi yang memang dituju (komentar `SLOT_TTL_SECS` sendiri: "Duplikat slot hanya mungkin selama pandangan
last_execution basi (beberapa tick)"). Opsinya: abaikan pagar di `ENQUEUE_SCHEDULED` bila hash job SJT ini failed,
hilang, atau tidak pernah mulai; atau segarkan TTL kunci slot ke ±L + 2 × tick saat job selesai
(`finish.lua`/`reap.lua`) dengan TTL pendek saat enqueue. Hapus juga `<db>|karat:sched:slot:*` di `karat restore`
dan partial-restore (`restore.rs` `purge_site_cache`), karena `last_execution` pulihan membuat slot lama basi. Tambah
uji FixedClock "slot yang job-nya gagal sebelum Start (InReadOnlyMode) di-enqueue ulang pada tick berikutnya" dan
"last_execution mundur sesudah restore" (keduanya gagal di HEAD). Tafsir U8 b ("di jendela stabil setiap slot grid
dieksekusi tepat sekali") dilanggar dalam situasi ini.

Catatan reviewer D tanpa nomor temuan (dirutekan di bagian 4.5): ambang QueueOverloaded di scheduler memakai
`self.sites.len()`, jadi dengan `karat schedule --site X` lebih kecil daripada `_site_count` upstream atas seluruh
bench (dampak rendah, tidak dilaporkan); tiga implementasi `is_scheduler_inactive` setara; Submission Queue hanya
diperiksa statis. Oracle hidup hanya dibaca sekali (SELECT DB di bawah kunci bersama); scheduler oracle mati dan tidak
boleh dinyalakan, dan sisi upstream G3D-1 terbukti dari kode.

### Lensa E

**G3E-1** (butir E3; usulan minor, correctness; tanpa verifikasi tulis). Berkas opsi DEV-51 tidak meng-escape `"`:
password yang memuat `"` lalu `#` terpotong dan login client gagal. Path: `crates/karat-cli/src/mariadb.rs:230-243`.
Upstream: `frappe/database/__init__.py:get_command` (`--password={password}` di argv) +
`frappe/utils/backups.py:BackupGenerator.take_dump` 501 (`shlex.join`) dan
`frappe/database/db_manager.py:DbManager.restore_database` (`shlex.join(args)`): password apa pun sampai ke client
utuh. Bukti: `defaults_content` hanya meng-escape backslash, `\n`, `\r`, dan `\t`, lalu menulis `password="<p>"`.
Parser berkas opsi MariaDB (`remove_end_comment`) menganggap `"` di dalam nilai sebagai penutup kutip, sehingga `#`
sesudahnya dibaca sebagai komentar. `my_print_defaults`: berkas `password="a"#b"` → `--password=a`, sedangkan
`password="a\"#b"` → `--password=a"#b`. E2E di DB pribadi `karat_m5r35`: password user diubah ke `kt"#pw35`; kontrol
argv `mysql '--password=kt"#pw35'` berhasil; `karat --site karat.localhost --verbose backup` gagal
`mariadb-dump: Got error: 1045: "Access denied ... (using password: YES)"`, exit 1. Jalur yang sama dipakai restore
(user site dan `--db-root-password` root), partial-restore, dan `run_sql`. Saran: di `defaults_content` escape `"`
menjadi `\"` sesudah escape backslash (parser mendukung `\"`, terbukti dengan `my_print_defaults`). Tambah uji unit
untuk password berisi `"#` dan `'#`, sebaiknya juga diverifikasi lewat `my_print_defaults` bila biner ada.

**G3E-2** (butir E1; usulan minor, correctness; tanpa verifikasi tulis). `karat restore --with-*-files` memotong tar
masukan menjadi 0 byte bila tar sudah berada di direktori site (upstream SameFileError). Path:
`crates/karat-cli/src/restore.rs:815-843`. Upstream: `frappe/installer.py:extract_files` 1096
`shutil.copy2(abspath(file_path), abs_site_path)` → `shutil.copyfile` melempar SameFileError sebelum menyentuh berkas.
Bukti: `extract_files` memanggil `std::fs::copy(tar, site_dir.join(nama))`; bila sumber dan tujuan berkas yang sama,
`std::fs::copy` membuka tujuan dengan truncate sehingga sumber terpotong lebih dulu (program rustc di scratch: "copy ok
0 bytes", 10240 → 0). Python `shutil.copy2` di kasus yang sama: SameFileError, berkas tetap 10240. E2E di DB pribadi:
tar files hasil backup disalin ke `var/sites-karat_m5r35/karat.localhost/kept-files.tar` (10240 byte); `karat restore
<db.sql.gz> --with-public-files <site>/kept-files.tar --db-root-password ...`: DB sudah dipulihkan, lalu `tar xvf ...
--strip 2` exit 2 "This does not look like a tar archive", exit 1, dan `kept-files.tar` kini 0 byte. Jalur ini
realistis: handoff-s21 bagian 2 mencatat bahwa langkah tar yang gagal meninggalkan salinan tar di direktori site, lalu
pengguna mengulang dengan salinan itu. Saran: sebelum copy, bandingkan (dev, ino) atau canonicalize sumber dan tujuan;
bila sama, kembalikan galat bergaya SameFileError (`'<p>' and '<p>' are the same file`, exit 1) tanpa menyalin, seperti
upstream. Tambah unit test `extract_files` untuk kasus berkas yang sama.

**G3E-3** (butir E6; usulan minor, security; tanpa verifikasi tulis). SIGINT (Ctrl+C) saat restore terenkripsi
meninggalkan dump plaintext, berkas asli bernama `.gpg`, dan berkas opsi berpassword DB. Path:
`crates/karat-cli/src/restore.rs:250-293`, `:937-1027`, `crates/karat-cli/src/mariadb.rs:244-275`. Upstream:
`frappe/utils/backups.py:decrypt_backup` (contextmanager try/yield/finally 763-771: KeyboardInterrupt tetap menghapus
plaintext dan mengembalikan `<f>.gpg` ke `<f>`); upstream tidak menulis berkas password (password di argv). Bukti:
pembersihan bergantung pada Drop (`Decrypted::drop`, `DefaultsFile::drop`), dan karat-cli tidak memasang penangan
sinyal untuk backup/restore/partial-restore (`tokio::signal` hanya di `worker.rs` dan `dev.rs`). E2E di DB pribadi:
backup ber-`encrypt_backup=1` ke scratch, lalu `env --default-signal=INT heavy.sh karat ... restore
<ts>-database-enc.sql.gz` (percobaan pertama tanpa `--default-signal` tidak sah karena bash latar mengabaikan SIGINT).
SIGINT dikirim ke pid karat saat child `mariadb` muncul. Sesudahnya `<ts>-database-enc.sql.gz` berawalan 1f8b (gzip
plaintext), `<ts>-database-enc.sql.gz.gpg` berawalan 8c0d (asli terenkripsi), dan `.karat-my-<acak>.cnf` (0600, berisi
password DB) tertinggal di direktori site. Tanpa interupsi, restore yang sama membersihkan semuanya. Backup yang
diinterupsi juga meninggalkan `.karat-my-*.cnf` di direktori backup. Saran: di backup/restore/partial-restore tangkap
SIGINT/SIGTERM/SIGHUP (mis. `tokio::signal` di-select dengan kerja blocking, atau penanda atomik yang diperiksa `feed`
dan loop impor). Saat sinyal datang, matikan child, lalu kembalikan Stop agar Decrypted dan DefaultsFile di-drop sebelum
exit 130. DefaultsFile juga bisa dibuat di direktori sementara pribadi 0700, bukan di direktori site/backup.

Catatan reviewer E tanpa nomor temuan (dirutekan di bagian 4.5): klaim handoff-g2fixc "status tetap dibandingkan" di
langkah DEV-56 tidak tepat; salinan site_config di backup 0664 memuat db_password/encryption_key (paritas
`copy_site_config`); `ciopt_stale_reason` tidak memeriksa `rust-toolchain.toml` dan `.cargo/config`; DDL di dalam
`START TRANSACTION READ ONLY` sukses di MariaDB 11.8.9 (paritas). Lensa ini (CLI backup/restore, config maintenance)
tidak bisa diuji di oracle hidup (cli.md 7.2, handoff-s21 bagian 3), jadi acuannya `reference/frappe` dan bukti OE S21.

## 3. Verifikasi

Verifikator per lensa bekerja skeptis terhadap HEAD `e26a542` dan mereproduksi setiap temuan sendiri: lewat Karat
pribadi, OE (G3A-1 sisi upstream, G3A-2, G3C-2 sisi upstream, G3C-3), oracle hidup baca saja (G3C-1, di bawah
`oracle_lock_shared`), `docker exec` baca saja di container backend oracle (G3A-1, G3A-2, G3B-1, G3B-2), atau
`reference/frappe`. Kolom "Usulan pemilik" adalah usulan verifikator; usulan rute pencatat ada di bagian 4.

| Temuan | Putusan | Bukti ringkas verifikator | Severity (usulan → akhir) | Milestone | Usulan pemilik (verifikator) | Cakupan perbaikan |
| --- | --- | --- | --- | --- | --- | --- |
| G3B-1 | **CONFIRMED** | Karat pribadi :19682 (`karat_m5r82`, biner `target/debug` 18 Des 17.36 = `fd8b171`; `git diff fd8b171..HEAD` di `crates/*/src` hanya `karat-difftest/parallel.rs`). Baseline tanpa Email Account: `reset_password` `user_limited` 200 generik. Sesudah INSERT tabEmail Account (`enable_outgoing=1`, `default_outgoing=1`, `awaiting_password=0`) dan DEL kunci rate limit, Guest: `user_limited` → 501 NotImplementedError "Karat M1: email reset password (Email Account keluar)"; user tidak ada → 200 "If this email is registered with us..."; `user_disabled` → 200 generik; permintaan ke-4 → 429. Sumber: `account.rs:191-199` hanya memanggil `password_reset_mail` (D-4) di cabang user aktif bukan Administrator, dan `account.rs:211` meneruskan NotImplementedError. `user.py:1417-1442` di `reference/frappe` identik dengan berkas di container oracle (grep baca saja: komentar CWE-204 baris 1420, `except Exception` 1433). `docs/m5/auth.md:170-174` juga mencatatnya sebagai "anti enumerasi". Dampak: siapa pun bisa mengenumerasi user aktif bila site punya Email Account keluar (atau conf `mail_server`/`mute_emails`, lihat `has_outgoing_email_account`), dibatasi 3 per jam per IP | major → **major** (bersyarat dan dibatasi laju, jadi bukan blocker; regresi keamanan terhadap jaminan eksplisit upstream) | M5 | G3-fix gelombang 4 (lajur keamanan user/akun, satu agen bersama G3B-2; `account.rs` wilayah S18), ditambah teks registri S-AUTH-13 | kecil |
| G3B-2 | **CONFIRMED** | Karat pribadi :19682 dengan Email Account keluar. (1) `user_perm` 1 sesi; Administrator `change_password` (`logout_all_sessions` bawaan) → 501 "Karat M1: email Security Alert password diganti (Email Account keluar)". Sesudahnya md5 `__Auth.password` berubah, tabSessions `user_perm` 1 → 0, Activity Log "logged out: Force Logged out by the user" ter-commit, sesi lama 401 SessionExpired, login sandi baru 200, sandi lama 401. Sebaliknya Version 0, `last_password_reset_date` NULL, dan Notification Log Alert "Your password was changed by" 0 ikut rollback: **sandi berganti tanpa jejak audit dan tanpa notifikasi ke target**. (2) Kontrol `logout_all_sessions=0` → 501, hash dan sesi tidak berubah: akarnya `commit_and_chain` di `delete_session_hash` (`session.rs:697`) lewat `password.rs:132-134`/`update.rs:291`, sebelum D-4 di `update.rs:309-314`. (3) Jalur diri sendiri: `user_perm` dengan 2 sesi memanggil `frappe.client.set_value` `{new_password, logout_all_sessions: 1}` → 501, hash berubah, sesi lain 401, sesi pemanggil tetap, login sandi baru 200. Upstream `user.py:407-443` (identik di container oracle) memakai `frappe.sendmail` tanpa `now`, jadi email hanya diantre dan request 200. Ini melanggar definisi D-4 ADR 0003:186 ("menolak permintaan tanpa menulis data"). Tambahan: `set_value` `enabled=0` atas user bersesi → 200 (commit tengah `check_enable_disable` sendiri aman), tetapi simpan gabungan `enabled=0` + `new_password` akan meng-commit logout sebelum D-4 | major → **major** | M5 | G3-fix gelombang 4 (lajur yang sama dengan G3B-1; `update.rs` wilayah S17), ditambah butir periksa ADR 0003/D-4 untuk jalur ber-commit tengah | kecil |
| G3C-2 | **CONFIRMED** | Karat pribadi :19683 (`karat_m5r83`). (1) `user_limited` `add_comment` KT Timeline `kt5-timeline-1` dengan `"Lihat lampiran [1] atau C:\data"` → 200. (2) `getdoc` Administrator 501, `getdoc` `user_limited` 501, `get_docinfo` 501; `/api/resource` tetap 200. (3) `savedocs` Save Administrator 501, `modified` tetap (rollback). (4) Sesudah Comment dihapus lewat DELETE `/api/resource/Comment`, `getdoc` kembali 200. Pemicu tunggal yang masing-masing memberi 501: `[1]`, `C:\data`, `a \| b`, baris berindentasi 4 spasi, hr `---`, daftar longgar; teks biasa, `>`, URL, email, `1. satu`, dan `*emphasis*` tetap 200. OE `v83` (`karat_m5v83_oe` :19783) langkah sama: `getdoc` 200 dengan content `<p>Lihat lampiran [1] atau C:\data</p>`, `savedocs` 200, pemicu lain 200 (`<p>harga a \| b</p>`, `<pre><code>`, `<hr>`, `<ul><li><p>...`). Registri `stubs.md:113` menyebut Quill selalu mengirim HTML, tetapi `add_comment` terbuka untuk API/integrasi bagi setiap pembaca; pemulihan hanya lewat hapus Comment oleh System Manager di luar form. Catatan: `add_comment` website (`templates/includes/comments`, Comment untuk Guest/website user) belum di-port (S-HTTP-02); bila nanti di-port, pemicunya melebar | major → **major** | M5 | Keputusan ORCH: pilah ulang S-DESK-09 menurut K32 (pemicu user read-only, kegagalan seluruh `getdoc`/`get_docinfo`/`savedocs`; jalur M5 dan ketersediaan, bukan masukan eksotis). Sesudah itu G3-fix memperlebar subset markdown2, menambah korpus emas dari `gen_markdown2_corpus.py`, dan menambah langkah di `read/timeline/docinfo_comments` atau `write/timeline`. Tanpa respons karangan | sedang |
| G3D-1 | **CONFIRMED** | Karat pribadi `karat_m5r84` (biner HEAD; DB lewat `karat-env.sh` tanpa FORCE; semua proses lewat `heavy.sh`). SJT `save_to_db` Cron `* * * * * */2`, create_log 1, SJT lain stopped=1, tick 1. (A) Jalur maintenance (`m5-verify-g3/D/bin/v-maint.sh`): p1 schedule tanpa worker 4 dtk → slot di-enqueue 1, job queued, TTL slot 86398; p2 `maintenance_mode=1` + `worker --burst` → InReadOnlyMode, job failed, `last_execution` tetap, SJL kosong; p3 maintenance dicabut, worker + schedule 10 dtk → enqueue 0, "slot sudah di-enqueue" 9, job selesai 0; p4 **kontrol**, hanya DEL kunci slot → enqueue 3, selesai 3, SJL Complete 3. (B) Varian restore **nyata** (`v-restore.sh`): `karat backup`; f1 6 dtk 3 enqueue/3 Complete; `karat restore <backup> --force` exit 0 "Site karat.localhost has been restored", "Scheduler is enabled"; kunci slot tetap (TTL 86354), `last_execution` mundur, SJL 0; f3 8 dtk → enqueue 0, SlotTaken 7 (slot terhitung 03:00:26 < slot tersimpan 03:00:30, dan `last_execution` tidak pernah maju); f4 kontrol DEL kunci slot → enqueue 3. Sumber: `scheduler.rs:125-129`, `SLOT_TTL_SECS` (`:60`); `slot_key` hanya ditulis `ENQUEUE_SCHEDULED` (`:350`) dan tidak pernah dihapus di crate mana pun (grep); `restore.rs:702` dan `KARAT_RESERVED_KEYS` memuat `karat:sched:*` (`karat-core cache.rs:55`). Upstream dari kode: `scheduled_job_type.py:71-88`, `background_jobs.py:743` (`is_job_enqueued` hanya QUEUED/STARTED), `:216`, `:176-187`. Tidak ada DEV yang menutupinya: DEV-53 dan jobs.md 5(a)-(c) mengklaim semantik gabung upstream. Pemicu lain (PLAUSIBLE dari sumber, mekanisme sama): galat DB sementara di `log_status('Start')` yang ditelan (`karat-doc scheduled_job_type.rs:450-530`), job ditinggalkan sebelum Start. Mitigasi manual: `execute_event` (force) melewati pagar (jobs.md:960), bukan pemulihan otomatis | major → **major** (sesudah `karat restore` di site yang sama, praktis semua SJT All/Cron/Hourly yang berjalan sejak waktu backup berhenti sekitar 24 jam; acceptance 3 tetap lulus dan perbaikannya kecil, jadi bukan blocker) | M5 | G3-fix gelombang 4: pagar slot di `scheduler.rs` dan dua uji FixedClock; hunk purge `<db>\|karat:sched:slot:*` di `restore.rs` `purge_site_cache` (restore dan partial-restore), dikoordinasikan dengan S22 (acceptance 5 di gelombang 4). Pilihan desain pagar (TTL pendek ±L + 2 × tick, hapus slot saat job slot itu gagal/ditinggalkan, atau keduanya) diserahkan ke G3-fix; keputusan ORCH hanya bila pagar ingin dipertahankan sebagai DEV | kecil |
| G3A-1 | **CONFIRMED** | (1) Oracle, baca saja (`docker exec` backend): Python 3.14.8, `sys.get_int_max_str_digits()` 4300; PID 1 gunicorn tanpa `-X` dan tanpa `PYTHONINTMAXSTRDIGITS`, tidak ada `set_int_max_str_digits` di apps. `cint('1'*4300) > 0` True, `cint('1'*4301)` 0, `cint('0'*4300+'1')` 1, `cint('-'+'1'*4301)` 0; `int('1'*4301)` ValueError "Exceeds the limit (4300 digits)", `int(float('1'*4301))` OverflowError. (2) Karat pribadi `karat_m5r81` :19681: POST Custom Field `custom_v81_bigint` default `'1'*4301` → 500 1067; tabCustom Field memuat baris itu tanpa kolom. (3) OE `v81` (`karat_m5v81_oe` :19781), POST sama → **200**, information_schema `custom_v81_bigint int(11) NO DEFAULT 0`. (4) Batas `'1'*4300`: OE dan Karat sama-sama 500 1067 (paritas; uji G2B-1 tetap benar). (5) **Jalur kedua, akar sama** (`cint_str_big` tanpa batas digit): POST `/api/resource/KT Simple` `{title, qty: '1'*4301}` → OE 200 dengan qty 0, Karat 501 "Karat M1: nilai Int di luar i64" (`serialize.rs:cint_exact`, STUB S-DOC-20); `validate.rs:913` juga menganggapnya Big sehingga "too long". Perbaikan di `py_int_digits` membawa jalur ini ke paritas, jadi uji G3-fix sebaiknya juga mencakup insert dokumen Int | minor → minor | M5 | G3-fix (gelombang 4), kelanjutan G2B-1/K-M5-34: hunk `crates/karat-core/src/pystr.rs` (`py_int_digits`/`cint_str_big`) dan uji di karat-db `schema/column.rs`; batas 4300 dari satu konstanta bersama dengan `html/json_py.rs` | kecil |
| G3A-2 | **CONFIRMED** | OE `v81` vs Karat pribadi r81, `DIFFTEST_RESET=all`, pristine `karat_m5r81_pristine`, `karat-difftest --only-exact write/customize/validation_errors`. OE dinyalakan ulang (`oracle-sandbox.sh down` lalu `serve` dan `worker`: gunicorn `--preload` baru, hash seed baru) sebelum run 2-5. Run 1-4: 19 PASS. Run 5: `FAIL 18. dbdiff (isi DB)`: `tabComment.added[1].subject` oracle "Custom Field KT Customize-custom_code" vs Karat "Custom Field KT Customize-custom_e2e_dup", added[2] terbalik, dan `tabDeleted Document.added[1].deleted_name` tertukar dengan cara yang sama; langkah 19 (skema) PASS. Mekanisme dicek di oracle (baca saja, `docker exec -e PYTHONHASHSEED=N` python atas `list(a - b)` dengan fieldname meta dan payload): seed 0, 3, 5, 6 memberi `custom_code` lebih dulu, seed 1, 2, 4, 7 `custom_e2e_dup` lebih dulu. PID 1 oracle tanpa PYTHONHASHSEED dengan `--preload`. Oracle hidup lulus karena seed master tetap selama container "Up 3 days". Sesudah backend dinyalakan ulang, peluang gagal permanen ±50% (2 elemen; 1 dari 5 di sampel ini), sehingga bisa memblokir M5-D23 tanpa perubahan kode | minor → minor | M5 | G3-fix (gelombang 4). S16 sudah tutup; usulan: pecah langkah sehingga setiap `save_customization` hanya menghapus satu Custom Field non-standar (opsi a), atau aturan dbdiff berpasangan isi (`deleted_name`/`reference_name`) dengan komentar rujukan set upstream. Urutan Karat tidak diubah | kecil |
| G3C-1 | **CONFIRMED** | Oracle hidup :8020 (GET saja, token `user_limited`, kunci bersama; skrip `m5-verify-g3/C/oracle_getnext.sh`) dan Karat pribadi :19683 memberi hasil identik untuk `get_next` KT Types `sort_field=masked_note` asc prev=0: ktt-001 → ktt-002, ktt-004 → ktt-006, ktt-003 → ktt-005, ktt-shared-1 → "No further records"; rantai ktt-057 → ktt-058 → ktt-004 → ktt-006 → ktt-012 → ktt-014 → ktt-020 cocok dengan urutan DB oracle (ktt-057 NULL, ktt-058 `''`, ktt-004.. `'0812...'`, ktt-shared-1 terbesar). Kontrol Karat: `get_value` `masked_note` `XXXXXXXX`; `get_list` `order_by='masked_note asc'` diganti creation desc; `get_count` filter `masked_note like '0812%'` 403; `get_next` dengan filters `masked_note` 403. Jadi hanya kolom sort `get_next` yang lolos. Di oracle, `get_list` `order_by masked_note` juga membuka urutan (bug upstream yang ditutup DEV-45). `sort_field=hidden_amount` (permlevel 2) memberi ktt-001 → ktt-008 di kedua sisi. `deviations.md` tidak menyebut `get_next` (grep 0). Kelas yang sama dengan G2D-2/G2D-3 | minor → minor | M5 | G3-fix: perluas fail-safe K-M5-33/DEV-45 ke `form_utils.rs:get_next`. ORCH memilih PermissionError (pembanding WHERE, sepola filter) atau ganti diam-diam ke creation (selaras list view). Lalu lokasi baru di baris DEV-45, langkah ber-deviation di `read/timeline/get_next` (`user_limited`, `masked_note`), dan kontrol `user_sysmgr`. Kebocoran permlevel (`hidden_amount`) lewat `get_next` adalah bug upstream yang ditiru: keputusan ORCH untuk draf GHSA (pola K-M5-36) atau fail-safe yang sama | kecil |
| G3C-3 | **CONFIRMED** | OE `v83` (`karat_m5v83_oe` :19783/19883, Administrator), Redis OE awalnya tanpa kunci mention: `get_names_for_mentions` `search_term=Terbatas` → value "User Terbatas" dan kunci `karat_m5v83_oe\|users_for_mentions` terbentuk; `set_value` User `user_limited` `first_name=Zeta` → 200 (DB: first_name/full_name "Zeta"); sesudahnya `search_term=Terbatas` masih 1 baris "User Terbatas" (basi), `search_term=Zeta` → `[]`, kunci cache tetap ada. Langkah sama di Karat pribadi :19683: Terbatas → `[]`, Zeta → 1 baris "Zeta" (segar). Sumber upstream: `search.py:570` `frappe.cache.get_value` tanpa TTL; `user.py` hanya `delete_key` pada after_insert/enabled/`allowed_in_mentions`/`user_type`/on_trash; `clear_user_cache` tidak menyentuh kunci itu. `deviations.md` dan `stubs.md` tidak mencatat beda ini | minor → minor (perilaku Karat lebih benar, tetapi beda terlihat dari luar tanpa DEV, dan komentar modul `mentions.rs` keliru) | M5 | Keputusan ORCH sesuai CLAUDE.md "tiru atau catat": (a) tiru cache `users_for_mentions`/`user_groups` di Redis Karat (invalidasi sudah ada di `karat-doc/src/user/update.rs`; tambah `user_groups` di controller User Group), atau (b) DEV baru "segar tanpa basi" dan koreksi dok modul `mentions.rs:3-6`. Lalu G3-fix menambah langkah OE `write/` ber-isolation reset | kecil |
| G3E-1 | **CONFIRMED** | Sumber HEAD: `mariadb.rs:230-243` hanya meng-escape backslash, `\n`, `\r`, `\t`, lalu `password="<p>"`. `my_print_defaults` (client 10.6.23): `password="kt"#pw85"` → `--password=kt`; `a"b#c` → `"a"b`; `ab "#` → `ab `; versi ter-escape `a\"#b` → `a"#b` (utuh). Kutip tanpa `#` aman (`kt"pw` utuh), jadi pemicunya `"` yang diikuti `#`. E2E `karat_m5r85` (salinan `target/debug` 18 Des 17.36; `crates/karat-cli/src/{mariadb.rs,restore.rs}` tidak berubah sejak `b4b12a4`): password user `kt"#pw85` di DB dan `site_config`; kontrol argv `mysql '--password=kt"#pw85'` → login; `karat --site karat.localhost --verbose backup` → exit 1, `mariadb-dump: Got error: 1045 ... (using password: YES)`. Kontras: password `kt"pw85` → backup exit 0. Bentuk upstream (`get_command --password=` lalu `shlex.join`, dijalankan bash seperti `execute_in_shell`) dengan `kt"#pw85` → exit 0. Ini menyalahi klaim DEV-51 bahwa perilakunya setara. Pemicu sempit: db_password buatan Frappe alfanumerik, tetapi password root dan password yang diatur operator bisa terkena | minor → minor | M5 | G3-fix (gelombang 4), satu paket dengan G3E-3 (keduanya menyentuh DefaultsFile di `mariadb.rs`) | kecil |
| G3E-2 | **CONFIRMED** | Sumber: `restore.rs:815-821` `std::fs::copy(tar, site_dir.join(nama))` tanpa cek berkas sama; upstream `installer.py:1096` `shutil.copy2` melempar SameFileError. Primitif: program rustc di scratch `std::fs::copy(p, p)` → before 10240, `Ok(0)`, after 0; python3 `shutil.copy2` → SameFileError, ukuran tetap 10240. E2E `karat_m5r85`: `backup --with-files`, tar files disalin ke `<site>/kept-files.tar` (10240 B); `karat restore <db.sql.gz> --with-public-files <site>/kept-files.tar --db-root-password ...` → exit 1 sesudah DB dipulihkan ("tar: This does not look like a tar archive"), `kept-files.tar` kini 0 byte. Kontrol dengan tar yang sama di `private/backups`: exit 0 "Site karat.localhost has been restored with files", tar tetap 10240 B. Upstream gagal di titik yang sama tetapi berkas pengguna tidak rusak; Karat menghancurkan tar masukan. Jalur bawaan (tar di `private/backups`) tidak terkena | minor → minor | M5 | G3-fix (gelombang 4) | kecil |
| G3E-3 | **CONFIRMED** | Sumber: pembersihan hanya lewat Drop (`restore.rs` `Decrypted::drop` 280-289, `mariadb.rs` `DefaultsFile::drop`); karat-cli memasang `tokio::signal` hanya di `schedule.rs`, `dev.rs`, dan `serve.rs`. E2E `karat_m5r85` (`encrypt_backup=1`, backup ke scratch, magic 8c0d): `sigint.sh` menjalankan `setsid env --default-signal=INT karat ... restore <f>-enc.sql.gz --db-root-password ...` (SIGINT tidak diabaikan), lalu SIGINT ke grup proses (meniru Ctrl+C) saat child `mariadb --defaults-file=<site>/.karat-my-<acak>.cnf --user=root` (`setup_database`) berjalan. Hasil: exit 130; `<f>-enc.sql.gz` magic 1f8b (dump plaintext); `<f>-enc.sql.gz.gpg` magic 8c0d (asli); `.karat-my-<acak>.cnf` 0600 tertinggal di direktori site berisi password **root** MariaDB (bukan hanya db_password yang memang sudah ada di `site_config.json`). Kontrol tanpa sinyal: exit 0, berkas kembali 8c0d, tanpa `.gpg`, tanpa cnf baru. Pembanding upstream: simulasi semantik `decrypt_backup` (contextmanager try/finally di sekitar `Popen(shell=True).wait()` seperti `execute_in_shell`) dengan SIGINT ke grup → KeyboardInterrupt, isi direktori hanya `x-database-enc.sql.gz` magic 8c0d (plaintext dihapus, asli dikembalikan). Dampak terbatas: butuh interupsi operator, berkas di direktori milik operator, cnf 0600; ditambah dump plaintext 0664 (umask) bernama `-enc` | minor → minor | M5 | G3-fix (gelombang 4), satu paket dengan G3E-1. Paritas cukup untuk SIGINT; SIGTERM/SIGHUP adalah pengerasan di luar upstream dan butuh keputusan ORCH bila ingin ikut | sedang |

Tambahan dari verifikator yang tidak berupa temuan baru:

- **Lensa A**: kedua temuan terbukti di OE. Jalur kedua G3A-1 (insert dokumen Int 4.301 digit: Karat 501 S-DOC-20, OE
  200 qty 0) ikut tertutup perbaikan `py_int_digits`. Satu `ensure_pristine_db` sempat gagal membangun karat-difftest
  karena PATH tanpa cargo; manifest kemudian dicek ulang dengan `KARAT_DIFFTEST_BIN` dan cocok (tanpa build).
- **Lensa B**: tanpa OE dan tanpa request HTTP ke oracle hidup; sisi upstream jelas dari source, dan `user.py` di
  container backend oracle dibaca lewat `docker exec grep`/`sed` (identik dengan `reference/frappe`). Butir periksa
  umum untuk ADR 0003 atau review G4: setiap D-4 yang jatuh sesudah commit tengah (`clear_sessions`/`delete_session`,
  `logout_user`) melanggar definisi fail-closed; contoh lain di jalur User adalah simpan gabungan `enabled=0` +
  `new_password`. Kedua perbaikan kecil dan bisa satu agen (`account.rs` wilayah S18, `update.rs` wilayah S17).
- **Lensa C**: ketiga temuan direproduksi di kedua sisi. Port `add_comment` website (S-HTTP-02) akan memperlebar
  pemicu G3C-2 bila dikerjakan sebelum perbaikannya.
- **Lensa D**: setiap repro punya fase kontrol (hapus kunci slot saja langsung memulihkan enqueue), jadi pagar slot
  satu-satunya penyebab. Oracle hidup tidak disentuh sama sekali.
- **Lensa E**: bentuk korupsi G3E-1 bervariasi (`a"b#c` terbaca `"a"b`, `ab "#` terbaca `ab `), dan escape `\"`
  terbukti berfungsi dengan client 10.6.23 di host. Child `mariadb` yatim di G3E-3 tetap menyelesaikan query-nya
  sesudah karat keluar, sama dengan upstream karena SIGINT mengenai seluruh grup. Pengerasan di luar paritas (SIGTERM/
  SIGHUP, berkas opsi di direktori pribadi 0700) opsional.

## 4. Usulan rute untuk ORCH

Bagian ini usulan pencatat, disusun dari usulan verifikator, M5-D20, M5-D22 c, plan bagian 3.1-3.2, dan
`docs/m5/owners.tsv` gelombang 4 (`cb22615`). Rute diputuskan ORCH. "Tanpa pemilik gel. 4" berarti path hanya cocok
dengan baris ORCH dan G4 di `owners.tsv` (tidak dimiliki S22..S25), sehingga bisa diberikan ke baris `G3-fix`. Baris itu
belum ada: menurut kepala `owners.tsv`, ORCH menambahkannya saat rute temuan review G3 diputuskan, dan sampai itu
`G3-fix*` ditolak `commit-own.sh`.

Kepemilikan gelombang 4 untuk semua path temuan diperiksa pencatat dengan pola `owners.tsv`. Hasilnya: semua path di
tabel bagian 4.2 dan 4.3 tanpa pemilik gel. 4, kecuali:

- `crates/karat-core/src/markdown/mod.rs` dan `crates/karat-desk/src/rest/mod.rs` cocok dengan baris `*`
  (`crates/*/src/*/mod.rs`), tetapi hanya untuk baris mod dan registrasi; badan fungsinya tanpa pemilik gel. 4;
- `docs/adr/0003-stub-m1-melewati-m4.md` milik S24 (gel. 4);
- `crates/karat-doc/src/validate.rs` hanya hunk penanda STUB S-DOC-15 milik S23;
- `docs/stubs.md`: S-AUTH-13 baris multi-tahap (agen gerbang G4 dari bagian "Registri" handoff, M5-D22 a); S-DESK-09
  dan S-DOC-20 tanpa pemilik gel. 4;
- `docs/deviations.md`: "DEV baru lewat ORCH dan handoff ke G4" (DEV-45, DEV-50, DEV-51, DEV baru G3C-3).

Tanda: **[K]** menyentuh keamanan produk; **[GHSA]** kandidat draf GHSA upstream yang disiapkan ORCH di luar repo;
**[H]** menyentuh pagar harness atau uji (lulus palsu, flake, celah cakupan).

### 4.1 Urutan terikat waktu yang disarankan

Verifikator tidak menilai satu pun temuan sebagai blocker. Namun dua major kelas keamanan/ketersediaan, dan beberapa
temuan terikat waktu terhadap tahap gelombang 4 atau gladi G4:

1. **G3B-1 dan G3B-2 (major) [K]**: satu lajur kecil. Tidak ada tahap gelombang 4 yang bergantung langsung, tetapi
   sebaiknya mendarat sebelum S22 menambah perintah admin yang menyentuh User dan sesi (`set-admin-password
   --logout-all-sessions`, `add-system-manager`), supaya pola "D-4 sesudah commit tengah" tidak tersalin, dan sebelum
   review G4.
2. **G3D-1 (major)** dan **G3E-1, G3E-2, G3E-3** (minor; G3E-3 [K] ringan): bagian scheduler G3D-1 berdiri sendiri.
   Bagian restore G3D-1 (purge `karat:sched:slot:*`) dan paket G3E menyentuh `crates/karat-cli/src/restore.rs` dan
   `mariadb.rs`, yang dijalankan `scripts/acceptance5.sh` S22 dan tahap `backup-rt`. Usulan: mendarat sebelum S22
   mengambil bukti syarat selesai (acceptance 5 lulus dua kali berturut-turut), atau S22 diberi tahu untuk mengulang
   bukti sesudahnya.
3. **G3C-2 (major) [K]**: perlu keputusan ORCH lebih dulu (pilah ulang S-DESK-09, bagian 4.6 butir 2); perbaikan
   sedang. Sebelum S24 memeriksa jangkar dan kelas semua baris registri (teks S-DESK-09 berubah) dan sebelum gladi G4.
4. **G3A-2 [H]**: sebelum gladi G4 `KARAT_MILESTONE=M5 scripts/ci.sh full` (skenario `milestone: M5` mulai bergerbang di
   M5), dan idealnya sebelum backend oracle dinyalakan ulang. Reboot host atau `docker start` memberi seed baru dengan
   peluang gagal ±50%.
5. **K-M5-45 (a) [K]**: `write/role/replicate_role` kini gagal di atas gerbang dan menjadi bergerbang di
   `KARAT_MILESTONE=M5` ([handoff-wave3.md](handoff-wave3.md) bagian 9 butir 6). Karena sensitif keamanan (K-M5-45),
   harus mendarat sebelum review G4 dan sebelum gladi G4.
6. **G3C-1 [K] [GHSA]** dan **G3-fix-a [K]**: sesudah keputusan ORCH (bentuk fail-safe), sebelum G4.
7. Sisanya (G3A-1, G3C-3 sesudah keputusan ORCH, K-M5-45 (b)-(e), G3-fix-b) cukup sebelum G4. G3-fix-c menunggu S23
   (bagian 4.3).

Kapasitas: plan bagian 3.1 memberi gelombang 4 lima agen (S22-S25 dan G3-fix). Sejak 18 Des user meminta paling banyak
dua agen serentak, jadi agen G3-fix bersaing slot dengan S22-S25. Bila ORCH memecah G3-fix, salah satu kemungkinan dua
lajur:

- **Lajur akun dan Desk** (`karat-desk`, `karat-doc`, `karat-perm`): G3B-1, G3B-2, G3C-2, G3C-1, G3C-3, G3-fix-a,
  K-M5-45 (a) dan (c);
- **Lajur CLI, scheduler, core, dan harness** (`karat-cli`, `karat-jobs`, `karat-core`, `karat-difftest`, skenario):
  G3D-1, G3E-1..3, G3A-1, G3A-2, K-M5-45 (d) dan (e), G3-fix-b.

K-M5-45 (b) (`lifecycle.rs`) bisa masuk lajur mana pun. Label "G3-fix-a/b/c/d" sudah dipakai
[handoff-wave3.md](handoff-wave3.md) untuk butir usulan (dan G3-fix-d sudah selesai di `0862187`), jadi nama agen dan
baris `owners.tsv` sebaiknya tidak memakai huruf yang sama untuk isi berbeda (bagian 4.6 butir 9).

### 4.2 Rute per temuan

| Temuan | Severity | Usulan rute | Path dan kepemilikan gelombang 4 | Tanda | Catatan |
| --- | --- | --- | --- | --- | --- |
| G3B-1 | major | Keputusan ORCH (status blocking), lalu G3-fix butir awal bersama G3B-2 | `crates/karat-desk/src/user_admin/account.rs`: tanpa pemilik gel. 4; baris S-AUTH-13 `docs/stubs.md`: multi-tahap (G4 dari handoff) atau hunk G3-fix bila ORCH memberi | [K] | Bug Karat, bukan GHSA (upstream sengaja generik). Fixture v5 tanpa Email Account keluar: bukti lewat uji DB atau skenario OE `isolation: reset` yang menyisipkan Email Account (bagian 4.5) |
| G3B-2 | major | G3-fix bersama G3B-1; keputusan ORCH soal aturan umum ADR 0003 | `crates/karat-doc/src/user/update.rs`, `crates/karat-auth/src/session.rs`, `account.rs`: tanpa pemilik gel. 4; ADR 0003: **S24** (gel. 4) | [K] | Melanggar definisi D-4 ADR 0003:186. Sandi berganti tanpa Version dan tanpa notifikasi ke target. Pola sama untuk S22 (perintah admin yang menyentuh User dan sesi) |
| G3C-2 | major | Keputusan ORCH (pilah ulang S-DESK-09, K32), lalu G3-fix (sedang) | `crates/karat-core/src/markdown/mod.rs` (badan: tanpa pemilik gel. 4), `crates/karat-desk/src/form/docinfo.rs`, `crates/karat-desk/src/timeline/form_utils.rs`, `oracle/scripts/gen_markdown2_corpus.py`, `scenarios/read/timeline/docinfo_comments.yaml`: tanpa pemilik gel. 4; baris S-DESK-09: tanpa pemilik gel. 4 | [K] (ketersediaan) | Pemicu user read-only; pemulihan hanya lewat hapus Comment di luar form. Port `add_comment` website memperlebar pemicu |
| G3D-1 | major | G3-fix; hunk restore dikoordinasikan dengan S22 | `crates/karat-jobs/src/scheduler.rs`, `crates/karat-jobs/src/lua/{finish,reap}.lua`, `crates/karat-cli/src/restore.rs`: tanpa pemilik gel. 4 (S22 memakai restore lewat `acceptance5.sh` tetapi tidak memiliki `restore.rs`) | – | Melanggar tafsir U8 b. Uji acceptance 3 tidak memicunya (celah cakupan [H] ringan) |
| G3A-2 | minor | G3-fix; keputusan ORCH opsi (a) pecah langkah atau (b) aturan dbdiff berpasangan isi | `scenarios/write/customize/validation_errors.yaml` (S16 sudah tutup), `crates/karat-difftest/src/dbdiff.rs` (opsi b): tanpa pemilik gel. 4 | [H] | Isu (b) [handoff-keputusan.md](handoff-keputusan.md) bagian 13 menyebut opsi lain: DEV baru pola DEV-14/DEV-18 dengan pembanding tak berurut. Bukti lulus dari beberapa OE segar |
| G3A-1 | minor | G3-fix | `crates/karat-core/src/pystr.rs`, `crates/karat-core/src/html/json_py.rs`, `crates/karat-db/src/schema/column.rs` (uji), `crates/karat-doc/src/serialize.rs` (S-DOC-20): tanpa pemilik gel. 4; `validate.rs:913` hanya bila perlu (S23 memegang hunk STUB S-DOC-15 di berkas itu) | – | Jalur kedua S-DOC-20 ikut berubah ke paritas; teks baris S-DOC-20 perlu dicek ulang sesudahnya |
| G3C-1 | minor | Keputusan ORCH (PermissionError atau ganti ke creation; cakupan GHSA), lalu G3-fix | `crates/karat-desk/src/timeline/form_utils.rs`, `scenarios/read/timeline/get_next.yaml` (S19 sudah tutup): tanpa pemilik gel. 4; baris DEV-45: lewat ORCH/handoff ke G4 | [K] [GHSA] | Satu-satunya jalur M5 yang lolos K-M5-33 menurut verifikator. GHSA: kebocoran urutan field permlevel dan ber-mask lewat `get_next` di upstream |
| G3C-3 | minor | Keputusan ORCH (tiru cache atau DEV baru), lalu G3-fix | `crates/karat-desk/src/search/mentions.rs`, `crates/karat-doc/src/user/update.rs`, controller User Group, skenario OE `write/` baru: tanpa pemilik gel. 4; DEV baru lewat ORCH | – | Perilaku Karat lebih benar; yang wajib adalah tiru atau catat (CLAUDE.md) |
| G3E-1 | minor | G3-fix, satu paket dengan G3E-3 | `crates/karat-cli/src/mariadb.rs`: tanpa pemilik gel. 4; teks DEV-51 bila perlu: lewat ORCH/handoff ke G4 | – | Klaim kesetaraan DEV-51 tidak berlaku untuk `"#` |
| G3E-2 | minor | G3-fix (paket restore) | `crates/karat-cli/src/restore.rs`: tanpa pemilik gel. 4 | – | Jalur bawaan (`private/backups`) tidak terkena |
| G3E-3 | minor | G3-fix, satu paket dengan G3E-1; keputusan ORCH untuk SIGTERM/SIGHUP | `crates/karat-cli/src/restore.rs`, `crates/karat-cli/src/mariadb.rs`: tanpa pemilik gel. 4 | [K] (ringan) | Berkas yang tertinggal bisa memuat password root MariaDB |

Tidak ada temuan yang diusulkan ke M6 atau M7, dan tidak ada path temuan yang dimiliki tahap gelombang 4 selain ADR 0003
(S24, hanya untuk aturan umum G3B-2) dan hunk STUB S23 di `validate.rs` (hanya bila G3A-1 menyentuhnya).

### 4.3 K-M5-45 (a)-(e) dan usulan G3-fix dari handoff-wave3

Atas catatan ORCH, butir K-M5-45 ([decisions.md](decisions.md); rute awal ORCH pra-G3) dan usulan G3-fix baru dari G3
([handoff-wave3.md](handoff-wave3.md) bagian 9 butir 3; menurut [handoff-keputusan.md](handoff-keputusan.md) bagian 14
dirute ORCH bersama temuan review G3) ikut didaftar di sini.

| Butir | Rute menurut sumber | Path dan kepemilikan gelombang 4 | Tanda | Catatan untuk keputusan |
| --- | --- | --- | --- | --- |
| K-M5-45 (a) `run_doc_method` meneruskan argumen ke method controller (`run_method_on` menerima kwargs, v1 meneruskan dict `args` seperti `frappe/handler.py:run_doc_method` `getfullargspec`, baris `CONTROLLER_ATTRS` Role dan User, cabang `add_comment` `model/document.py:Document.add_comment`; S-HTTP-21 (a)) | G3-fix dengan review G4 | `crates/karat-desk/src/handler.rs` (`run_doc_method_v1`/`_v2`), `crates/karat-doc/src/ops.rs` (`run_method_on`), `crates/karat-desk/src/rest/mod.rs` (`CONTROLLER_ATTRS`; badan tanpa pemilik gel. 4), `scenarios/write/role/replicate_role.yaml`: tanpa pemilik gel. 4; baris S-HTTP-21: multi-tahap (G4) | [K] | Terikat waktu (bagian 4.1 butir 5): skenario menjadi bergerbang di M5. Review G4 perlu lensa untuk `is_whitelisted`, izin baca, dan metode HTTP |
| K-M5-45 (b) `autoname` sesudah Document Naming Rule dan Single (`frappe/model/naming.py:set_new_name` 141-197; permintaan 1 handoff-s17) | Gelombang 4, "pemilik `lifecycle.rs`"; S16/S17 membuang `flags.name_set` sesudahnya | `crates/karat-doc/src/lifecycle.rs` (dan modul naming): tanpa pemilik gel. 4. `owners.tsv` gelombang 4 tidak memberi `lifecycle.rs` ke S22..S25 | – | Perlu penetapan pemilik oleh ORCH (G3-fix atau baris baru), karena "pemilik `lifecycle.rs`" tidak ada di gelombang 4 |
| K-M5-45 (c) saran CPython `. Did you mean: '<kandidat>'?` di AttributeError `getattr_whitelisted` (P2 handoff-s16) | G3-fix atau gelombang 4, pemilik `rest/mod.rs` | `crates/karat-desk/src/rest/mod.rs`: badan tanpa pemilik gel. 4 | – | Kecil; satu lajur dengan (a) bila berkas sama |
| K-M5-45 (d) `DdlSnapshot` membaca isi "sebelum" dari pristine untuk tabel yang kembali ke skema pristine (P3 handoff-s16) | G3-fix harness; sampai itu `write/customize/unique_orphan` tetap memakai langkah akhir | `crates/karat-difftest/src/runner.rs`: tanpa pemilik gel. 4 | [H] | Bisa satu lajur dengan G3A-2 (opsi b juga menyentuh karat-difftest) |
| K-M5-45 (e) `sha2.workspace` di `crates/karat-doc/Cargo.toml` menggantikan SHA-224 tulisan sendiri `submission_queue.rs` (opsional, tanpa dependency baru) | G3-fix atau gelombang 4 | `crates/karat-doc/Cargo.toml`: ORCH menurut M5-D22 e (dan baris ORCH `owners.tsv`); `crates/karat-doc/src/submission_queue.rs`: tanpa pemilik gel. 4 | – | Butuh persetujuan ORCH untuk hunk `Cargo.toml` (M5-D22 e) |
| G3-fix-a (handoff-wave3): race isi-sesudah-buang di `karat-perm/src/fields.rs:masked_fields` (kunci Redis `masked_fields::<doctype>::<parenttype>::<user>` tanpa TTL), pola `cache::refill_checked` S17 | Usulan G3, pemilik ditetapkan ORCH | `crates/karat-perm/src/fields.rs`, `crates/karat-http/tests/perm_two_appstate.rs` (varian `g2d1_revoke_serentak_di_bawah_beban` untuk field ber-mask): tanpa pemilik gel. 4 | [K] | Sisa D6 review G2 (handoff-wave3 bagian 8). Reviewer B (B6) tidak mengulangnya |
| G3-fix-b (handoff-wave3): uji DB `karat-desk misc::scheduler` dan uji `karat_test_*` lain hanya membuang kunci Redis di jalur lulus | Usulan G3, pemilik ditetapkan ORCH | Modul uji karat-desk (dan crate lain dengan prefiks `karat_test_*`): tanpa pemilik gel. 4 | [H] | Aturan A9 (K-M5-9) di jalur gagal; usulan penjaga `Drop` pola `Workdir` di `backup_restore.rs` |
| G3-fix-c (handoff-wave3): `crates/karat-desk/Cargo.toml` `fancy-regex.workspace` tidak dipakai lagi (peringatan `cargo::unused_dependencies`) | Usulan G3, pemilik ditetapkan ORCH | `crates/karat-desk/Cargo.toml`: ORCH (M5-D22 e) | – | **Bentrok dengan S23**: S23 memegang hunk `crates/karat-desk/src/www/redirect.rs` untuk S-WWW-09 dengan `fancy-regex` (`owners.tsv`), jadi dependency itu kemungkinan dipakai lagi di karat-desk. Usulan: tunda sampai S23 selesai, lalu hapus hanya bila masih tidak terpakai |

### 4.4 Butir unchecked yang dibawa ke G4

Dibawa sekali (M5-D20). Kolom kedua adalah yang perlu diperiksa ulang di G4 sesudah perbaikan.

| Butir | Diperiksa di G4 |
| --- | --- |
| A6 | Default Int/Check > 4.300 digit menjadi `DEFAULT 0` seperti `cint` Python 3.14; batas 4.300 tetap 1067; jalur insert dokumen Int (S-DOC-20) ikut paritas (G3A-1) |
| A13 | `write/customize/validation_errors` deterministik terhadap OE yang dinyalakan ulang beberapa kali (seed berbeda) tanpa melonggarkan isi (G3A-2) |
| B8 | `reset_password` memberi status dan badan yang sama untuk user ada, tidak ada, dan nonaktif dengan Email Account keluar; teks S-AUTH-13 (G3B-1) |
| B13 | `change_password`/simpan User `new_password`/`set_value` diri sendiri dengan Email Account keluar: D-4 sebelum commit tengah apa pun, `__Auth` dan tabSessions tidak berubah; simpan gabungan `enabled=0` + `new_password` (G3B-2) |
| D1 | Slot yang job-nya gagal sebelum Start, ditinggalkan, atau dimundurkan restore di-enqueue ulang pada tick berikutnya; kunci slot dibersihkan restore/partial-restore; uji FixedClock (G3D-1) |
| E1 | `extract_files` menolak sumber = tujuan tanpa merusak berkas (G3E-2) |
| E3 | Berkas opsi DEV-51 meng-escape `"`; password `"#`/`'#` lolos backup/restore/`run_sql` (G3E-1); berkas opsi dibersihkan saat interupsi (G3E-3) |
| E6 | Ctrl+C di restore/partial-restore terenkripsi membersihkan plaintext dan mengembalikan berkas `.gpg` (G3E-3) |

Butir C2, C8, dan C15 berstatus checked tetapi menghasilkan temuan (G3C-2, G3C-1, G3C-3); perbaikannya diperiksa G4
lewat rute temuan, bukan sebagai butir unchecked. Butir unchecked review G2 sudah diperiksa agen gerbang G3
([handoff-wave3.md](handoff-wave3.md) bagian 8), semuanya checked. Sisa yang dicatat G3 di sana: D6 (`masked_fields`,
G3-fix-a, bagian 4.3), A6 (lengan `AfterCommit::Job` dan `Invalidate` hanya tracing, DEV-29), dan D11 (langkah
ber-deviation tidak menegaskan sisi Karat, usulan harness M7). Menurut M5-D20, sisa yang tidak dirute masuk laporan M5.

### 4.5 Catatan tanpa temuan yang perlu pemilik

- **Nama kolom lama tanpa `quote_ident` (A3)**: `drop_columns`/`rename_column` menyisipkan nama kolom lama dari
  information_schema/DB tanpa quote, persis upstream. Hanya relevan bila DB hasil migrasi sudah memuat nama kolom aneh
  dari bug upstream K4. Usulan reviewer: opsi pengerasan M6.
- **`trim_table` dry-run (A5)**: hanya membuang L1 lokal, upstream global; dampak hanya muat ulang. Tanpa tindakan.
- **Version User berformat string (B)**: nilai Int disimpan `'2'`/`'9'`; kemungkinan paritas format `get_diff` v16,
  belum diperiksa. Usulan: satu butir periksa di G4 (lensa User) atau M7.
- **Cakupan Email Account keluar (B)**: fixture v5 tidak punya Email Account keluar, jadi G3B-1/G3B-2 tidak tertangkap
  skenario atau CI. Tanpa mengubah fixture: uji DB, atau skenario OE `isolation: reset` yang menyisipkan Email Account
  (oracle hidup tidak boleh ditulis). Penambahan ke fixture adalah keputusan ORCH (fixture v6).
- **Teks DEV-50 (C5)**: baris DEV-50 menyebut "Uji unit `timeline::tag::tests`", padahal uji itu hanya
  `filter_tags`/`parse_list`; penyaringan izin hanya diuji `read/timeline/tags`. DEV-50 milik S19 yang sudah tutup;
  usulan perbaikan teks lewat ORCH/handoff ke G4. Pemanggilan has_permission per baris (N query untuk tag `%` di
  DocType besar) adalah soal performa: catatan untuk bench S25/NFR-2 atau M7.
- **Errata E-22 (C13)**: teks errata milik S26.
- **Scheduler (D)**: ambang QueueOverloaded scheduler memakai `self.sites.len()` (lebih kecil dengan `--site X`
  daripada `_site_count` upstream atas bench; dampak rendah); tiga implementasi `is_scheduler_inactive` setara
  (konsolidasi opsional, M7); Submission Queue hanya diperiksa statis (G4 bisa menambah butir runtime).
- **Salinan site_config di backup (E4)**: berizin umask (0664) dan memuat db_password/encryption_key, paritas
  `copy_site_config`. Kandidat pengerasan di luar paritas (keputusan ORCH, DEV bila diambil).
- **`ciopt_stale_reason` (E11) [H]**: tidak memeriksa `rust-toolchain.toml` dan `.cargo/config`. Kecil; pemilik
  `scripts/difftest.sh` ditetapkan ORCH (G2-fix-c sudah tutup).
- **Teks handoff-g2fixc (E13)**: klaim "status tetap dibandingkan" di langkah DEV-56 tidak tepat, karena deviation
  memaafkan seluruh selisih langkah termasuk status (`scenario.rs:172`, `runner.rs:2393`). Commit yang salah tetap
  tertangkap db_check langkah berikutnya. Usulan: koreksi teks oleh ORCH (G2-fix-c sudah tutup).
- **DDL di transaksi READ ONLY (E10)**: `START TRANSACTION READ ONLY` di MariaDB 11.8.9 tidak menghalangi CREATE/ALTER;
  maintenance tidak menghalangi TRUNCATE/DDL yang tidak didahului tulisan. Paritas upstream; tanpa tindakan.
- **G3-fix-d (handoff-wave3 bagian 9 butir 1)**: G3 meminta ORCH/review G3 menilai ronde pemanasan serentak P1
  (`0862187`) sebagai penegasan "keadaan tunak", bukan pelonggaran gerbang. Tidak ada butir daftar periksa lensa mana
  pun yang mencakupnya (lensa E memeriksa O2b, runner OE, dan sandbox, bukan `karat-difftest parallel`), jadi penilaian
  itu tetap terbuka untuk ORCH.

### 4.6 Keputusan ORCH yang diminta

1. Status blocking keempat major (G3B-1, G3B-2, G3C-2, G3D-1) terhadap gelombang 4. Verifikator: semuanya bukan blocker.
   G3B-1 kelas keamanan, G3C-2 ketersediaan, G3B-2 melanggar definisi D-4.
   **Diputuskan K-M5-47 (keempat major tidak menahan gelombang 4, wajib mendarat sebelum G4 sebagai butir pertama
   lajurnya).**
2. G3C-2: pilah ulang S-DESK-09 (K32). Pilihan: (a) perlebar subset markdown2 di G3-fix (sedang) dengan korpus emas;
   (b) catatan pencatat, bukan usulan verifikator: sementara memindahkan detektor D-4 ke jalur tulis (`add_comment`
   dan insert Comment) supaya dokumen tidak terkunci. Opsi (b) tetap D-4 tanpa respons karangan, tetapi butuh baris
   registri baru dan tetap berbeda dari upstream yang menerima komentar itu.
   **Diputuskan K-M5-48 (opsi a; opsi detektor jalur tulis ditolak).**
3. G3C-1: PermissionError atau ganti diam-diam ke creation untuk `sort_field` ber-mask di `get_next`; cakupan draf GHSA
   (kebocoran urutan field permlevel dan ber-mask lewat `get_next` upstream, perluasan DEV-45, pola K-M5-36).
   **Diputuskan K-M5-49 (ganti diam-diam ke `creation`, DEV-45 diperluas) dan K-M5-57 (draf GHSA).**
4. G3C-3: tiru cache `users_for_mentions`/`user_groups` atau DEV baru.
   **Diputuskan K-M5-50 (tiru cache, tanpa DEV).**
5. G3A-2: opsi (a) pecah langkah, (b) aturan dbdiff berpasangan isi, atau DEV pola DEV-14/DEV-18 (isu (b) bagian 13
   handoff-keputusan).
   **Diputuskan K-M5-51 (opsi a).**
6. G3B-2: aturan umum "D-4 di jalur bercommit tengah diperiksa sebelum commit pertama" di ADR 0003 (S24 pemilik berkas
   di gel. 4) dan/atau sebagai butir daftar periksa review G4.
   **Diputuskan K-M5-52 (aturan umum di ADR 0003 oleh S24 dan butir periksa review G4).**
7. G3E-3: apakah pengerasan SIGTERM/SIGHUP dan berkas opsi di direktori pribadi 0700 ikut (di luar paritas upstream).
   **Diputuskan K-M5-53 (ikut; tanpa DEV kecuali terlihat dari API).**
8. G3D-1: pilihan desain pagar slot diserahkan ke G3-fix, kecuali ORCH ingin mempertahankan pagar sebagai DEV.
   **Diputuskan K-M5-53 (diserahkan ke G3-fix-j dengan syarat semantik upstream).**
9. Baris `G3-fix` di `owners.tsv` (path bagian 4.2 dan 4.3, hunk `docs/stubs.md` S-AUTH-13/S-DESK-09/S-DOC-20, hunk
   `docs/deviations.md` DEV-45/DEV-50/DEV-51/DEV baru), jumlah lajur dan nama agen dengan batas dua agen serentak, dan
   menghindari bentrok label dengan G3-fix-a..d handoff-wave3 (bagian 4.1).
   **Diputuskan K-M5-47 dan K-M5-54 (tiga lajur G3-fix-u, G3-fix-j, G3-fix-h; baris `owners.tsv` commit `9917a61`).**
10. K-M5-45 (b): penetapan pemilik `lifecycle.rs` di gelombang 4. K-M5-45 (e) dan G3-fix-c: hunk `Cargo.toml` (ORCH,
    M5-D22 e); G3-fix-c ditunda sampai S23.
    **Diputuskan K-M5-54 ((b) ke G3-fix-u; (e) ke G3-fix-j dengan hunk `Cargo.toml`; G3-fix-c ke S23).**
11. Permintaan lintas tahap (M5-D22 c):
    - S22: perubahan G3D-1 (restore) dan G3E-1..3 di `restore.rs`/`mariadb.rs` yang dijalankan `acceptance5.sh` dan
      `backup-rt`; pola G3B-2 (D-4 sebelum commit tengah) untuk perintah admin yang menyentuh User dan sesi.
    - S23: `fancy-regex` di karat-desk (G3-fix-c); hunk `validate.rs` bila G3A-1 menyentuhnya.
    - S24: teks registri S-DESK-09, S-AUTH-13, dan S-DOC-20 yang berubah sebelum pemeriksaan jangkar/kelas; ADR 0003
      (butir 6); sapuan A7 membuka form User (Change/Reset Password) di fixture tanpa Email Account keluar.
    - G4: lensa review untuk K-M5-45 (a); verifikasi butir unchecked bagian 4.4; pemulihan oracle hidup (jejak
      `last_active` di bagian 5).
    **Diputuskan K-M5-47 (S22 sesudah G3-fix-j), K-M5-52, K-M5-53, K-M5-54, dan K-M5-56.**
12. G3-fix-d: penilaian ronde pemanasan P1 (bagian 4.5).
    **Diputuskan K-M5-55 (diterima sebagai penegasan keadaan tunak).**
13. Sisa pembersihan verifikator D dan E (bagian 5): `rm -rf` ditolak izin.
    **Diputuskan ORCH pasca-G3 tanpa nomor K: sisa dicatat di tabel tindakan manual
    [handoff-keputusan.md](handoff-keputusan.md) bagian 7; `var/sites-karat_m5r84` dan `var/sites-karat_m5r85` sudah
    dihapus orchestrator.**

## 5. Lingkungan, sentuhan oracle, dan sisa pembersihan (untuk ORCH)

Sentuhan oracle hidup selama review dan verifikasi (dilaporkan agen). Tidak ada OE di oracle hidup, login Administrator
ke oracle hidup, Playwright, skenario `write/`/reset, atau dokumen `e2e-`/`research-m5-` di oracle hidup:

- **Reviewer A**: satu `getdoctype` dengan token `user_sysmgr` (jejak `last_active/last_ip`) dan `docker exec python`
  di container backend tanpa akses DB, keduanya di bawah kunci bersama. **Verifikator A**: `docker exec python` tanpa
  DB dan SELECT baca saja tabCustom Field/Deleted Document/Comment di DB oracle; tulisan hanya ke OE `v81` dan Karat
  pribadi.
- **Reviewer B**: satu getdoc User dengan token `user_limited` (jejak `last_active/last_ip`) di bawah kunci bersama dan
  SELECT tabVersion di DB oracle. **Verifikator B**: tanpa request HTTP ke oracle; hanya `docker exec grep`/`sed` atas
  `user.py` di container backend.
- **Reviewer C**: GET `get_next` dan `get_count` dengan token `user_limited` di bawah kunci bersama. **Verifikator C**:
  GET `get_value`/`get_list`/`get_next` dengan token `user_limited` di bawah kunci bersama dan SELECT baca saja ke DB
  oracle; tulisan hanya ke OE `v83` dan Karat pribadi.
- **Reviewer D**: satu SELECT DB di bawah kunci bersama. **Verifikator D**: tidak menyentuh oracle (server MariaDB
  :3320 hanya untuk DB pribadi).
- **Reviewer E** dan **verifikator E**: tidak menyentuh oracle.

Cek pencatat 19 Des ±03.25 (satu sesi `mysql --no-defaults` READ ONLY di bawah `oracle_lock_shared`): tabSeries `'' 12`,
`KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; counter Document Naming Rule tidak ada yang ≠ 0; Dashboard Settings 0; tabSessions
0; tabError Log 0; tabCustom Field tanpa nama `r3*`/`v8*`; tidak ada `/tmp/karat-oracle.lock.dirty` atau `.window`.
`tabUser.last_active` `user_limited` 19 Des 02.50 dan `user_sysmgr` 02.29 (beserta `last_ip`) adalah jejak request token
reviewer A, B, C dan verifikator C, sehingga `reset-db --verify-only` terhadap oracle hidup gagal sampai pemulihan
berikutnya (jendela G4). Itu bukan regresi. Container oracle masih "Up 3 days" (relevan untuk G3A-2: seed master
belum berubah).

OE dipakai verifikator A (`v81`, :19781, dinyalakan ulang empat kali untuk seed baru) dan C (`v83`, :19783/19883),
dengan slot `res-lock oe`; keduanya diakhiri `oracle-sandbox.sh down --drop` (DB OE dan user-nya dibuang, slot
dilepas). Port Karat pribadi reviewer `1963N` dan verifikator `1968N` (M5-D20 `196NN`).

Memori: semua proses berat lewat `heavy.sh`, satu per satu; agen melaporkan `MemAvailable` ±6,5-7 GB sepanjang kerja,
swap ±6,1/24 GB, tanpa exit 137. Jurnal host (dicek pencatat ±03.25): pembunuhan systemd-oomd terakhir adalah 18 Des
17.38.52 (`org.gnome.Shell@x11.service`, 9 proses) dan 17.39.14 (scope VS Code, 135 proses; agen Gerbang 3 pertama ikut
mati), dan tidak ada lagi sesudahnya sampai pemeriksaan ini. Pembunuhan oomd lain di workflow ini tercatat di baris
`wf_a27a395f-ba5` [handoff-keputusan.md](handoff-keputusan.md) bagian 1.

Pemeriksaan pencatat 19 Des ±03.25: tidak ada DB atau user MariaDB `karat_m5*`, tidak ada kunci Redis `karat_m5*` di
6320, tidak ada proses `karat serve`/`worker`/`schedule`, `karat-difftest`, atau Playwright, tidak ada port 19600-19999
yang listen, semua slot `res-lock` bebas, dan tidak ada `target/r3*-copy`, `target/r8*-copy`, atau `target/oe/*`. Disk
`/` 11 GB bebas, `/home` 61 GB bebas; `MemAvailable` ±6,9 GB.

Sisa pembersihan yang `rm -rf`-nya ditolak izin sesi verifikator (masing-masing mencoba sekali; tidak dihapus pencatat;
pola K-G4-6, tabel tindakan manual [handoff-keputusan.md](handoff-keputusan.md) bagian 7):

| Sisa | Asal | Ukuran dan isi |
| --- | --- | --- |
| `var/sites-karat_m5r84` | Verifikator lensa D | ±72 KB di `/home` (`var/` di-gitignore): `site_config.json` dan encryption_key uji dari snapshot fixture (kunci fixture yang sama dengan `CLAUDE.md`). DB dan user `karat_m5r84` sudah di-DROP |
| `var/sites-karat_m5r85` | Verifikator lensa E | ±448 KB di `/home` (`var/` di-gitignore): `site_config.json` (db_password user `karat_m5r85` yang sudah di-DROP), `kept-files.tar` 0 byte (bukti G3E-2), `locks/`, `logs/`, `private/`, `public/`, dan `.karat-my-<acak>.cnf` (0600, bukti G3E-3) yang memuat password root MariaDB :3320 (yang tercatat di `CLAUDE.md`). Hapus dengan `rm -rf var/sites-karat_m5r85` dari akar repo |

Scratch `m5-review-g3` (±272 KB) dan `m5-verify-g3` (±548 KB) di disk root hanya berisi `progress.md`, log, dan skrip
repro, tanpa biner. Beberapa skrip memuat kredensial dev yang sudah tercatat di `CLAUDE.md` (API key fixture, password
root MariaDB dev). Sisa lain milik lensa tidak ada: proses Karat, DB dan user DB `karat_m5r3*`/`karat_m5r8*`, OE,
kunci Redis prefix reviewer dan verifikator, salinan biner, dan worktree sudah dibersihkan agen masing-masing
(`cleanup_done` true, kecuali verifikator D dan E karena sisa di tabel ini).
