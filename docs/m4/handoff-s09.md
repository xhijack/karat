# Serah terima S9: list, Report Builder, aksi massal (gelombang 3)

Lingkup: plan.md bagian 3.2 "S9" (MENGIKAT), handoff-wave2.md bagian 9 butir S9, M4-D8, M4-D10, K-1, K-2, K-4,
K-6. FR-DESK-3/4. Port pribadi 18309, DB `karat_m4s09`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| W14 sisa S-QUERY-03/S-QUERY-09 (tabel kata kunci `sql_metadata`, doctype/field/DocType filter bukan str, `_assign`, `pluck` float, `parenttype`, key `update` bukan str) | selesai | `23e644e` |
| W10 `delete_items` > 10 (job sinkron, DEV-29), `progress`/`list_update`/msgprint realtime `delete_bulk`, tepi <= 10 item; S-DESK-01 dihapus, S-DESK-06 baru | selesai | `b605267` |
| W9 `submit_cancel_or_update_docs` (< 20 sinkron, 20..500 job sinkron DEV-29, > 500 ValidationError, `publish_progress`) | selesai | `db9dc96` |
| K-2 Error Log internal (DEV-37) | selesai (skenario `write/bulk/submit_error_log` menunggu G3 dan port `clear_doctype_notifications` Error Log, lihat Permintaan) | `db9dc96` |
| W5 `get_group_by_count` (termasuk `assigned_to`), `get_sidebar_stats`/`get_stats` (`scrub_user_tags`) | selesai | `40dccee` |
| W6 `set_list_settings` (List View Settings `Plain`) | selesai | `40dccee` |
| W13 hook Contact/Address (`hooks/contact.rs`) | selesai | `bbb7a96` |
| S-HTTP-21 bagian `as_csv` (penulis CSV `export.rs`, S-DESK-03 baru untuk `_csv.Error`) | selesai (diuji unit; belum terjangkau HTTP) | `77b43bf` |
| W7 `export_query` CSV + Access Log (`Filters`, `can_export`, totals, Duration, respons binary); Excel, `export_in_background`, `html2text`, pesan `Filters`, `_csv.Error` D-4 S-DESK-03 | selesai | `7d60e72` |
| Perbaikan uji `controller::tests::status_bawaan_sama_dengan_m2` (rusak sejak `db9dc96`, Error Log `Internal`) | selesai | `5a8dad7` |
| W8 `save_report`/`delete_report`, `_validate_group_by_args`, controller Report sempit `Ported` (K-1), Permission Log report; cabang di luar K-1 D-4 S-DESK-04 baru | selesai di sisi S9; jalur tulis menunggu dua patch G3 (Permintaan 2 dan 4) | `3311e1a` |

Kepemilikan tambahan: `crates/karat-desk/data/sql_metadata_*` (ORCH `eca21a8`, dengan pengecualian G2-fix).

## Antarmuka nyata (path:fungsi)

- `crates/karat-desk/src/listview.rs`: `get_list_settings`, `set_list_settings` (W6), `get_group_by_count` +
  `assigned_to_counts` (W5), `get_sidebar_stats`/`get_stats`/`stats_of`/`stats_column`/`scrub_user_tags` (W5;
  terdaftar sebagai `frappe.desk.reportview.get_sidebar_stats` dan `.get_stats`).
- `crates/karat-desk/src/export.rs`: `CsvWriter`/`Quoting`/`Field`/`escape_formula_injection`/`to_csv` (penulis
  `csv.writer` CPython; `pub`), `export_query`/`export_csv` (W7), `Filters`/`FilterTuple`/`restrict_to_names`
  (`types/filter.py`), `make_access_log` (versi `report_name`/`filters`; S11 punya versi `file_read.rs` sendiri),
  `can_export`, `export_field_info`, `register`.
- `crates/karat-desk/src/handler.rs:run_doc_method_v1`: cabang `as_csv` -> `export::to_csv` +
  `ResponseType::Csv`.
- `crates/karat-desk/src/reportview.rs`: `guard_virtual`, `get_form_params`, `parse_field` kini `pub(crate)`.
- `crates/karat-perm/src/hooks/contact.rs`: submodul `contact` (`has_permission_hook`, `query_conditions_hook`,
  `split_links`, `link_condition`), didaftarkan di `karat_perm::hooks::SUBMODULES`.
- `crates/karat-doc/src/controller.rs:ControllerRegistry::builtin`: `.plain("List View Settings")`; Error Log
  `Internal` (`crates/karat-doc/src/error_log.rs:register`, `log_error`).
- `crates/karat-desk/src/reportview.rs` (W8): `save_report`, `delete_report` (terdaftar `frappe.desk.reportview.*`,
  `methods` POST/PUT dan POST/DELETE, `name: str | int`), `validate_group_by_args`, `validate_group_by_field`,
  `fieldname_re_match`, `report_exists` (`dbutil::exists`), `get_report` (`load::get_doc_by`).
- `crates/karat-doc/src/report.rs` (W8, K-1): `ReportController` (`EVENTS` = before_insert, validate, on_update,
  on_trash), `register` (dipanggil `ControllerRegistry::builtin`), `make_perm_log(ctx, &DocState)` (titik panggil
  untuk `doc_events.rs:make_perm_log`), `insert_perm_log(ctx, &DocState, fields)` (generik untuk opsi
  `{"fields": [...]}` tanpa dict child), `PERMISSION_LOG_FIELDS`, `as_json_indent0`, `DOCTYPE`.
- `crates/karat-desk/src/bulk.rs` (W9) dan `crates/karat-doc/src/delete.rs:delete_bulk_items` (W10): lihat pesan
  commit `db9dc96`, `b605267`.

## Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=karat_m4s09 KARAT_SITES_DIR=var/sites-karat_m4s09 scripts/karat-env.sh
cargo build -p karat-cli -p karat-difftest
KARAT_DB_MAX_CONNECTIONS=4 target/debug/karat serve --bind 127.0.0.1:18309 --sites var/sites-karat_m4s09 \
  --assets var/assets --apps var/apps &
# oracle hidup vs Karat pribadi (kunci bersama diambil karat-difftest):
target/debug/karat-difftest scenarios --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2' \
  --karat-url http://127.0.0.1:18309 --karat-sites var/sites-karat_m4s09 --only read/list/group_by_count
cargo test -p karat-desk --lib listview export; cargo test -p karat-perm --lib hooks::contact
cargo test -p karat-doc --test core_controllers
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s09 cargo test -p karat-doc --lib report::   # termasuk perm_log_report_db
cargo test -p karat-desk --lib reportview::fieldname_re
```

W8 jalur tulis (sebelum Permintaan 2 dan 4 diterapkan, Karat HEAD menjawab simpan/hapus Report dengan D-4 `simpan
Report (global search)`): S9 menguji dengan salinan source terpisah (`git archive HEAD` + berkas kerja S9 + dua patch
di bagian Permintaan, `CARGO_TARGET_DIR` bersama), lalu:

```bash
# Karat vs Karat dengan reset (pristine pribadi):
bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m4s09_pristine'
DIFFTEST_RESET=karat DIFFTEST_PRISTINE_DB=karat_m4s09_pristine \
  DIFFTEST_ADMIN_DB='mysql://root:karat-oracle@127.0.0.1:3320/karat_m4s09_pristine' \
  target/debug/karat-difftest scenarios --self-check --self-check-target karat --karat-url http://127.0.0.1:18309 \
  --karat-sites var/sites-karat_m4s09 --only-exact write/report/save_report_limited --only-exact write/report/save_report_admin
```

Kesetaraan dengan oracle untuk jalur tulis diperiksa lewat probe bench console ber-rollback (cache Redis dimatikan,
`frappe.db.commit` dilarang) yang menjalankan langkah yang sama dengan kedua skenario reset, dibandingkan dengan dump
DB Karat pribadi sesudah langkah yang sama lewat HTTP: Report, Has Role, Permission Log (`changes` byte demi byte),
Version, Deleted Document (`data`), Comment `Deleted` sama setelah timestamp dan nama hash disamarkan; selisih hanya
Version yang dihapus job `delete_dynamic_links` (oracle sesudah commit, Karat sinkron DEV-29; skenario memakai
`settle`).

## Skenario

Baru (gelombang 3, semua M4): `read/list/{group_by_count,group_by_count_limited,sidebar_stats,sidebar_stats_limited,
contact_address,contact_address_admin}`, `read/reportview/{export_query,non_str_filters,compress_non_str}`,
`write/list/{set_list_settings,set_list_settings_limited}`, `write/bulk/{submit_cancel,submit_error_log,
delete_items_edge}`, `desk/realtime/delete_items_progress`, W8: `read/reportview/report_doc`,
`write/report/{save_report_limited_reject,delete_report_limited_reject,save_report_admin_reject,
save_report_admin_guard,save_report_limited,save_report_admin}`. Bergerbang lagi: `read/fields/edge_keywords_irregular`,
`read/reportview/{doctype_non_str,update_non_str_keys}`. Semua lulus self-check oracle hidup dan oracle vs Karat
pribadi (12 Des 2026), kecuali:

- `isolation: reset` untuk jendela G3 (daftar lengkap S9):
  - **`write/bulk/submit_error_log`** (Error Log MyISAM bertahan lintas rollback). Terhadap Karat masih gagal:
    `clear_doctype_notifications` untuk Error Log D-4 S-DOC-12 di `crates/karat-doc/src/doc_events.rs` (milik G2-fix,
    lihat Permintaan 1).
  - **`write/report/save_report_limited`** dan **`write/report/save_report_admin`** (W8: Report bernama field,
    seed `kt4-report-limited`/`kt4-report-admin` diubah dan dihapus, Permission Log, `bootinfo` oracle). Terhadap Karat
    HEAD gagal (D-4 `simpan Report (global search)` dan `make_perm_log Report`) sampai Permintaan 2 dan 4 diterapkan;
    dengan kedua patch lulus Karat vs Karat ber-reset dan setara probe oracle ber-rollback (lihat "Cara uji").
    Self-check oracle-nya hanya di jendela G3.
- W8 shared (`read/reportview/report_doc`, `write/report/*_reject`): lulus self-check oracle hidup dan oracle vs Karat
  pribadi (Karat HEAD). **`write/report/save_report_admin_guard`** (shared, 2 langkah: `doctype` tidak ada dan
  `insert` Report standar) lulus self-check oracle, tetapi terhadap Karat HEAD menjawab D-4 `simpan Report (global
  search)` (pagar `guard.rs:check_global_search` sebelum `_validate_links`/`validate`) sampai Permintaan 4 diterapkan;
  dengan patch itu lulus oracle vs Karat. Langkah `report_settings`
  kosong ber-`deviation: DEV-23` (posisi decoder `line 1 column 0` vs `1`, `user_settings.rs:json_loads`; kasus umum
  `abc` identik tanpa deviasi).
- Seed `kt4-report-norole` punya Custom Role `kt4-custom-role`, jadi menghapusnya (Administrator) memanggil
  `delete_doc("Custom Role")` yang D-4 S-DOC-12 (`guard::check_status`, controller Custom Role belum di-port dan juga
  ber-`perm_log`); tidak diskenariokan.
- Dbdiff skenario tulis (`write/list/*`, `write/bulk/*`) di oracle hidup kadang gagal karena Activity Log/`tabSessions`/
  `last_known_versions` dari login agen lain yang berjalan bersamaan; respons semua langkah sama. Di CI berpemulihan
  bersih.
- `current_filters` bukan JSON di `get_group_by_count` tidak diuji: pesan orjson `parse_json` beda (P4 S13, M7,
  K-G2-13).
- Suite `read/` penuh terhadap Karat S9: 250/253 lulus; 3 gagal bukan dari S9 (`read/filter_shape/between_non_ascii`
  M5 S-QUERY-05; `read/perm/if_owner_shared`, `website_shared`: D-4 `child table virtual User.active_sessions` dari
  working tree bersama).

## Sisa W8

Tidak ada pekerjaan S9 yang tersisa untuk W8. Yang tersisa ada di luar path S9: Permintaan 2 dan 4 (dua patch kecil di
`doc_events.rs` dan `guard.rs`), lalu G3 menjalankan `write/report/save_report_{limited,admin}` di jendela.

## Insiden oracle hidup (12 Des 2026 ±16:56 WIB)

Saat self-check pertama `write/report/save_report_limited_reject`, langkah terakhir versi awal (`aggregate_on`
`` `tabKT Child`.`qty` ``) ternyata **valid** (KT Child punya kolom `qty`), sehingga `save_report` sebagai user_limited
menyimpan seed `kt4-report-limited` di oracle hidup (sisi A; sisi B tanpa diff). Akibatnya di oracle:
`tabReport.kt4-report-limited` `json` = `{"group_by": {"group_by": "x.title", "aggregate_function": "avg",
"aggregate_on": "`tabKT Child`.`qty`"}}` dan `modified` = `2026-12-12 16:56:00.458958` (snapshot: json kolom bawaan,
`2026-12-01 21:00:22.000022`), satu baris `tabVersion` `1f4278ol48` (Report/kt4-report-limited), dan hash `bootinfo`
Redis oracle terhapus. Tidak ada Permission Log (roles sama). Langkah itu sudah diganti kolom `nope` (ditolak) dan
diberi `db_check` seed `kt4-report-%`; semua langkah lain diverifikasi menolak sebelum `report.save`. S9 tidak menulis
apa pun lagi ke DB oracle (tidak ada perbaikan SQL langsung). **Pemulihan: jendela G3** (`restore_oracle`), atau ORCH
bila ingin lebih cepat:

```sql
UPDATE `tabReport` SET `json` = '{"columns": [["name", "KT Simple"], ["title", "KT Simple"], ["qty", "KT Simple"]], "filters": [], "order_by": "`tabKT Simple`.`creation` desc", "add_totals_row": 0}', `modified` = '2026-12-01 21:00:22.000022' WHERE `name` = 'kt4-report-limited';
DELETE FROM `tabVersion` WHERE `name` = '1f4278ol48';
```

Sampai dipulihkan, oracle vs Karat untuk langkah yang membaca `json`/`modified` seed itu berbeda dari snapshot (S9
menyamakan DB pribadinya untuk verifikasi; `read/reportview/report_doc` tidak membaca seed itu).

## Permintaan ke tahap/gerbang lain

1. **G2-fix atau G3** (`crates/karat-doc/src/doc_events.rs:clear_doctype_notifications`): Error Log ada di
   `notification_config.for_doctype` frappe, jadi `on_update` insert Error Log menjawab D-4. Port
   `delete_notification_count_for("Error Log")` (= `frappe.cache.delete_key("notification_count:Error Log")`; Karat
   tidak menyimpan kunci itu, jadi cukup hapus kunci site di Redis Karat) supaya `write/bulk/submit_error_log` lulus.
2. **G3** (`crates/karat-doc/src/doc_events.rs:make_perm_log`, milik G2-fix/G3): panggil port S9 untuk Report.
   Port lengkapnya sudah ada di `crates/karat-doc/src/report.rs:make_perm_log`/`insert_perm_log` (diuji
   `report::tests::perm_log_report_db`); tanpa patch ini setiap simpan/hapus Report menjawab D-4 `make_perm_log Report`.
   Patch yang dipakai S9 untuk verifikasi (setelah cek `get_permission_log_options` klien, sebelum cek manifest):

   ```diff
   -fn make_perm_log<'a>(_ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
   +fn make_perm_log<'a>(ctx: &'a mut Ctx, st: &'a mut DocState, _ev: Event) -> Out<'a> {
   ...
   +        // Report (controller sempit `Ported`, K-1, S9 W8): `get_permission_log_options` -> `{"fields": ["roles"]}`.
   +        if st.doc.doctype == crate::report::DOCTYPE {
   +            crate::report::make_perm_log(ctx, st).await?;
   +            return Ok(None);
   +        }
   ```

   Sesudahnya titik `doc_events.rs:make_perm_log` di inventaris S14 (handoff-s14 "Tak terjangkau") menjadi terjangkau
   untuk Report dan sudah ditutup port ini; DocType `perm_log` lain tetap D-4.
3. **ORCH/karat-core**: kelas `ExcType` `_csv.Error` (modul `_csv`, induk `Exception`) supaya bagian (d) S-DESK-03
   menjadi nyata.
4. **G3** (`crates/karat-doc/src/guard.rs:check_global_search`, milik G2-fix/G3): Report ber-`show_name_in_global_search`
   (`report.json`), jadi pagar S-DOC-08 menolak setiap simpan Report (juga jalur tolak yang di oracle gagal lebih dulu
   di `_validate_links`/`validate`). Upstream `utils/global_search.py:update_global_search` hanya `lpush` nama report ke
   Redis `global_search_queue` (scheduler oracle mati, `SiteCache` Karat belum punya `lpush`). Patch yang dipakai S9
   (sama dengan perlakuan File S10, bagian "diam" S-DOC-08):

   ```diff
   -    if meta.name == "File" {
   +    if meta.name == "File" || meta.name == crate::report::DOCTYPE {
   ```

   (sesuaikan komentar STUB S-DOC-08 di sana: File dan Report). Skenario penanda: `write/report/save_report_admin_guard`
   (shared) dan kedua skenario reset `write/report/save_report_{limited,admin}`. Alternatif bila ORCH tidak mau menambah "diam": port
   `update_global_search` + `sync_value_in_queue` untuk DocType yang hanya `show_name_in_global_search`.
5. **G3/M7** (`crates/karat-meta/src/user_settings.rs:json_loads`): `json.loads("")` memberi posisi `line 1 column 0`,
   Python `line 1 column 1 (char 0)` (Tier B DEV-23; skenario memakai `deviation`).

## Registri (baris multi-pemilik, diterapkan gerbang, M4-D22)

- **S-PERM-01**: Contact dan Address di-port (`karat_perm::hooks::contact`, S9 M4); hapus "Contact/Address" dari
  daftar "Belum" dan tambahkan `contact` ke daftar submodul yang di-port.
- **S-HTTP-21**: bagian (b) `as_csv` v1 (`build_csv_response`) di-port (`crates/karat-desk/src/export.rs:to_csv`,
  `handler.rs:run_doc_method_v1`); sel list/dict dan `_csv.Error` pindah ke S-DESK-03. Cabang ini baru terjangkau
  bila method yang mengembalikan nilai di-port.
- **S-HTTP-02**: keluar dari jalur method tak terdaftar: `frappe.desk.listview.set_list_settings`,
  `get_group_by_count`, `frappe.desk.reportview.get_sidebar_stats`, `get_stats`, `export_query`, `save_report`,
  `delete_report` (W8), `frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs`. Masih tak
  terdaftar dari daftar S9: `get_filter_dashboard_data`.
- **S-DOC-12**: Error Log `Internal(InternalInsert)` dengan controller sempit `validate` (K-2, `db9dc96`); `onload`
  Error Log tetap D-4; List View Settings `Plain`; Report `Ported` sempit (K-1, W8; cabang di luar Report Builder
  non-standar di S-DESK-04). Sesudah Permintaan 2: kalimat "`make_perm_log` untuk DocType inti ber-
  `get_permission_log_options`" menjadi "selain Report (`report.rs:make_perm_log`, S9 M4)".
- **S-DOC-08** (sesudah Permintaan 4): bagian "Diam (M4 S10)" menjadi File dan Report (Report:
  `show_name_in_global_search`, nama tidak masuk `global_search_queue`).
- **S-DESK-04** (baris S9, sudah ditulis di `docs/stubs.md`): cadangan decisions.md dipakai untuk cabang controller
  Report di luar K-1 (Query/Script/Custom Report, report standar developer_mode, `ref_doctype` bukan str), jangkar M6
  `SPEC.md:412`. Alasan tidak memakai S-DOC-12: sel Lokasi S-DOC-12 milik banyak tahap (gerbang), sedangkan uji
  `stub_registry` mewajibkan `report.rs` ada di Lokasi ID yang dirujuk komentar STUB-nya; ORCH boleh menggabungkannya
  ke S-DOC-12 di gerbang.
- **S-DESK-07** (baris S8): pemakai baru `Translator::load` di `listview.rs` (`_("No Tags")`), `export.rs` (label
  ekspor, `_(title)`), `handler.rs` (`_(doctype)` `as_csv`).
- **S-DESK-03** (baris S9, sudah ditulis di `docs/stubs.md`): cakupannya diperluas dari "Excel dan
  `export_in_background`" (plan 4.2) menjadi juga `html2text`, pesan `ValueError` `Filters`, `_csv.Error`, dan masukan
  eksotis `export_query`; ORCH memutuskan apakah bagian non-Excel tetap U4b atau dipindah ke jangkar M7 hardening.

## Upstream map (untuk docs/upstream-map.md)

| Upstream | Karat |
| --- | --- |
| `frappe/desk/listview.py:get_group_by_count`, `set_list_settings` | `crates/karat-desk/src/listview.rs` |
| `frappe/desk/reportview.py:get_sidebar_stats`, `get_stats`, `scrub_user_tags` | `crates/karat-desk/src/listview.rs` |
| `frappe/desk/reportview.py:export_query`, `_export_query`, `_restrict_to_names`, `_reorder_by_visible_names`, `append_totals_row`, `handle_duration_fieldtype_values` | `crates/karat-desk/src/export.rs` |
| `frappe/desk/utils.py:pop_csv_params`, `get_csv_bytes`, `apply_csv_decimal_sep`, `provide_binary_file` | `crates/karat-desk/src/export.rs` |
| `frappe/types/filter.py:Filters`, `FilterTuple` | `crates/karat-desk/src/export.rs` |
| `frappe/utils/csvutils.py:to_csv`, `build_csv_response`, `UnicodeWriter`, `escape_formula_injection` | `crates/karat-desk/src/export.rs`, `handler.rs` |
| `frappe/permissions.py:can_export` | `crates/karat-desk/src/export.rs:can_export` |
| `frappe/contacts/address_and_contact.py:has_permission`, `get_permission_query_conditions*`, `get_permitted_and_not_permitted_links` | `crates/karat-perm/src/hooks/contact.rs` |
| `frappe/desk/doctype/bulk_update/bulk_update.py:submit_cancel_or_update_docs`, `_bulk_action` | `crates/karat-desk/src/bulk.rs` |
| `frappe/utils/error.py:log_error`, `core/doctype/error_log/error_log.py:ErrorLog.validate` | `crates/karat-doc/src/error_log.rs` |
| `frappe/desk/reportview.py:save_report`, `delete_report`, `_validate_group_by_args`, `_validate_group_by_field` | `crates/karat-desk/src/reportview.rs` |
| `frappe/core/doctype/report/report.py:Report.validate`, `before_insert`, `set_doctype_roles`, `on_update`, `export_doc`, `on_trash`, `clear_cache`, `update_report_cache`, `update_report_json`, `validate_standard_report`, `validate_default_print_format` | `crates/karat-doc/src/report.rs` |
| `frappe/core/doctype/permission_log/permission_log.py:make_perm_log`, `insert_perm_log`, `get_changes`, `get_changes_diff`, `get_filtered_changes` | `crates/karat-doc/src/report.rs` (Report; titik panggil `doc_events.rs:make_perm_log`) |
| `frappe/core/doctype/page/page.py:delete_custom_role` | `crates/karat-doc/src/report.rs:on_trash` |
| `frappe/desk/reportview.py:delete_items`, `delete_bulk` | `crates/karat-desk/src/delete_items.rs`, `crates/karat-doc/src/delete.rs` |

## Ukuran

Baris `crates/**/src` yang ditambah commit S9 gelombang 3 (`23e644e`..`5a8dad7`, tanpa `tests/` dan data): 3.528
tambah, 272 hapus, termasuk modul `#[cfg(test)]` inline (±450 baris), jadi ±3.050 baris produksi. Perkiraan plan
bagian 8: 2.100-2.500 untuk seluruh S9 (W8 belum): ±1,3x batas atas, di bawah ambang 3x.

W8 (agen lanjutan ke-2): `crates/karat-doc/src/report.rs` 563 baris produksi (+±170 baris uji inline),
`crates/karat-desk/src/reportview.rs` +271 produksi (+12 uji), `controller.rs` +3, `lib.rs` +1: ±840 baris produksi
(list.md P5 memperkirakan 250 untuk jalur tulis sempit; selisihnya Permission Log, `validate_default_print_format`,
`validate_standard_report`, `delete_custom_role`, dan `_validate_group_by_args` yang ditambahkan upstream sesudah
riset). Total S9 ±3.890 baris produksi = ±1,6x batas atas plan bagian 8 (2.500), di bawah ambang 3x.

## Hunk di luar tahap yang disentuh

- `crates/karat-doc/src/controller.rs` uji `status_bawaan_sama_dengan_m2` (`5a8dad7`): satu baris filter Error Log,
  akibat langsung registrasi S9 `db9dc96` yang membuat `make check` merah.

## Catatan sementara

- Dbdiff skenario token `user_limited` di oracle hidup gagal karena `tabUser.last_known_versions` user_limited di
  oracle diisi agen lain (kunjungan `/desk`), Karat null; skenario M3 `write/perm/permlevel` gagal dengan cara yang
  sama. Di CI berpemulihan bersih.
- `read/perm/if_owner`, `up_user_permissions`, `website_rest` gagal terhadap biner S9 yang dibangun dari working tree
  bersama (D-4 `child table virtual User.active_sessions`), bukan dari perubahan S9 (jalur `getdoc User`).
- W8 (agen lanjutan ke-2, 12 Des 2026): hasil akhir `make check` hijau (1383 lulus, 0 gagal, 2 diabaikan, dengan
  `KARAT_TEST_SITES` DB pribadi), `cargo deny check` hijau, `KARAT_STUB_GATE=M3 stub_registry` 13 lulus. Regresi oracle
  vs Karat HEAD (`read/reportview/`, `read/list/`, `read/perm/desk_doctypes_*`, `read/meta/meta_v2_all`,
  `write/report/*_reject`): 24/25 lulus, satu-satunya gagal `write/report/save_report_admin_guard` (menunggu
  Permintaan 4). Uji DB `boot_db` gagal bila DB pribadi masih berisi sisa skenario reset W8 (seed `kt4-report-*`
  terhapus); pulihkan DB (DROP lalu `karat-env.sh`) sebelum `make check`.
- Verifikasi jalur tulis memakai salinan source di scratch dengan `CARGO_TARGET_DIR` bersama: build itu menimpa biner
  `target/debug/karat` sementara (fingerprint `karat-cli` utama tetap "fresh"); S9 memulihkannya dengan `touch`
  `doc_events.rs`/`guard.rs` (tanpa perubahan isi) lalu `cargo build` dari pohon utama, dan `target/debug/karat.d` kini
  merujuk pohon utama. Agen lain yang meniru cara ini wajib membangun ulang dari pohon utama sesudahnya.
