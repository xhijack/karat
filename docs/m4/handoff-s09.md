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
| W8 `save_report`/`delete_report` (controller Report sempit, K-1) | **belum** (lihat "Sisa W8") | |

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
```

## Skenario

Baru (gelombang 3, semua M4): `read/list/{group_by_count,group_by_count_limited,sidebar_stats,sidebar_stats_limited,
contact_address,contact_address_admin}`, `read/reportview/{export_query,non_str_filters,compress_non_str}`,
`write/list/{set_list_settings,set_list_settings_limited}`, `write/bulk/{submit_cancel,submit_error_log,
delete_items_edge}`, `desk/realtime/delete_items_progress`. Bergerbang lagi: `read/fields/edge_keywords_irregular`,
`read/reportview/{doctype_non_str,update_non_str_keys}`. Semua lulus self-check oracle hidup dan oracle vs Karat
pribadi (12 Des 2026), kecuali:

- `isolation: reset` untuk jendela G3: **`write/bulk/submit_error_log`** (Error Log MyISAM bertahan lintas rollback).
  Terhadap Karat masih gagal: `clear_doctype_notifications` untuk Error Log D-4 S-DOC-12 di
  `crates/karat-doc/src/doc_events.rs` (milik G2-fix, lihat Permintaan 1).
- Dbdiff skenario tulis (`write/list/*`, `write/bulk/*`) di oracle hidup kadang gagal karena Activity Log/`tabSessions`/
  `last_known_versions` dari login agen lain yang berjalan bersamaan; respons semua langkah sama. Di CI berpemulihan
  bersih.
- `current_filters` bukan JSON di `get_group_by_count` tidak diuji: pesan orjson `parse_json` beda (P4 S13, M7,
  K-G2-13).
- Suite `read/` penuh terhadap Karat S9: 250/253 lulus; 3 gagal bukan dari S9 (`read/filter_shape/between_non_ascii`
  M5 S-QUERY-05; `read/perm/if_owner_shared`, `website_shared`: D-4 `child table virtual User.active_sessions` dari
  working tree bersama).

## Sisa W8 (belum dikerjakan)

`frappe.desk.reportview.save_report`/`delete_report` (`desk/reportview.py` 395-455) masih S-HTTP-02 (method tidak
terdaftar). Rencana yang sudah diperiksa ke source:

1. Controller Report sempit `Ported` di `crates/karat-doc/src/report.rs` (K-1, ADR 0004 D+): `validate` (`module`
   dari DocType, `is_standard` "No" kecuali Administrator + `developer_mode` (oracle 0), `only_for("Script
   Manager")` untuk tipe selain Report Builder/Custom Report, larangan edit report standar, `update_report_json`),
   `before_insert` (`set_doctype_roles`: DocPerm permlevel 0 DocType rujukan bila bukan tabel), `on_update`
   (`export_doc` no-op untuk non-standar), `on_trash` (standar: throw tanpa developer_mode; `delete_custom_role`),
   efek `clear_cache` (`update_report_cache` hapus `bootinfo`, `sidebar.py:clear_computed_base_for` modul sebelum dan
   sesudah). Pin sidik jari `hook:validate/before_insert/on_update/on_trash`, `method:clear_cache`,
   `method:set_doctype_roles`, `method:update_report_json` di `tests/core_controllers.rs`; registrasi di
   `ControllerRegistry::builtin` (hunk S9).
2. **Bergantung pada path milik G2-fix**: `doc_events.rs:make_perm_log` saat ini D-4 untuk semua DocType ber-`perm_log`
   (Report: `get_permission_log_options` -> `{"fields": ["roles"]}`), dipanggil di `on_update` dan `after_delete`.
   Insert report baru menulis Permission Log "Added" (`roles` dari `set_doctype_roles`), hapus menulis "Removed".
   Lihat Permintaan 2.
3. Method: `save_report(name: str | int, doctype: str, report_settings: str)` POST/PUT, `delete_report(name: str |
   int)` POST/DELETE; cabang izin/validasi (`is_standard`, `report_type`, pemilik vs `has_permission(write/delete)`,
   create + read DocType rujukan) bisa diuji tanpa menulis; `_validate_group_by_args` (`reportview.py` 239-269) untuk
   `group_by` dict; `msgprint` alert hijau.
4. Skenario: jalur tolak (shared, fixture `Document Share Report` standar, `kt4-report-limited`,
   `kt4-report-admin`, `kt4-report-norole`); jalur tulis `isolation: reset` (Report dan Permission Log, cache
   `bootinfo`/sidebar oracle).

## Permintaan ke tahap/gerbang lain

1. **G2-fix atau G3** (`crates/karat-doc/src/doc_events.rs:clear_doctype_notifications`): Error Log ada di
   `notification_config.for_doctype` frappe, jadi `on_update` insert Error Log menjawab D-4. Port
   `delete_notification_count_for("Error Log")` (= `frappe.cache.delete_key("notification_count:Error Log")`; Karat
   tidak menyimpan kunci itu, jadi cukup hapus kunci site di Redis Karat) supaya `write/bulk/submit_error_log` lulus.
2. **G2-fix atau G3** (`doc_events.rs:make_perm_log`): titik panggil untuk Permission Log DocType inti (minimal Report,
   `permission_log.py:make_perm_log`/`insert_perm_log`/`get_changes`; `db_insert` Permission Log), prasyarat W8.
3. **ORCH/karat-core**: kelas `ExcType` `_csv.Error` (modul `_csv`, induk `Exception`) supaya bagian (d) S-DESK-03
   menjadi nyata.

## Registri (baris multi-pemilik, diterapkan gerbang, M4-D22)

- **S-PERM-01**: Contact dan Address di-port (`karat_perm::hooks::contact`, S9 M4); hapus "Contact/Address" dari
  daftar "Belum" dan tambahkan `contact` ke daftar submodul yang di-port.
- **S-HTTP-21**: bagian (b) `as_csv` v1 (`build_csv_response`) di-port (`crates/karat-desk/src/export.rs:to_csv`,
  `handler.rs:run_doc_method_v1`); sel list/dict dan `_csv.Error` pindah ke S-DESK-03. Cabang ini baru terjangkau
  bila method yang mengembalikan nilai di-port.
- **S-HTTP-02**: keluar dari jalur method tak terdaftar: `frappe.desk.listview.set_list_settings`,
  `get_group_by_count`, `frappe.desk.reportview.get_sidebar_stats`, `get_stats`, `export_query`,
  `frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs`. Masih tak terdaftar: `save_report`,
  `delete_report` (W8), `get_filter_dashboard_data`.
- **S-DOC-12**: Error Log `Internal(InternalInsert)` dengan controller sempit `validate` (K-2, `db9dc96`); `onload`
  Error Log tetap D-4; List View Settings `Plain`. Report belum (W8).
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
| `frappe/desk/reportview.py:delete_items`, `delete_bulk` | `crates/karat-desk/src/delete_items.rs`, `crates/karat-doc/src/delete.rs` |

## Ukuran

Baris `crates/**/src` yang ditambah commit S9 gelombang 3 (`23e644e`..`5a8dad7`, tanpa `tests/` dan data): 3.528
tambah, 272 hapus, termasuk modul `#[cfg(test)]` inline (±450 baris), jadi ±3.050 baris produksi. Perkiraan plan
bagian 8: 2.100-2.500 untuk seluruh S9 (W8 belum): ±1,3x batas atas, di bawah ambang 3x.

## Hunk di luar tahap yang disentuh

- `crates/karat-doc/src/controller.rs` uji `status_bawaan_sama_dengan_m2` (`5a8dad7`): satu baris filter Error Log,
  akibat langsung registrasi S9 `db9dc96` yang membuat `make check` merah.

## Catatan sementara

- Dbdiff skenario token `user_limited` di oracle hidup gagal karena `tabUser.last_known_versions` user_limited di
  oracle diisi agen lain (kunjungan `/desk`), Karat null; skenario M3 `write/perm/permlevel` gagal dengan cara yang
  sama. Di CI berpemulihan bersih.
- `read/perm/if_owner`, `up_user_permissions`, `website_rest` gagal terhadap biner S9 yang dibangun dari working tree
  bersama (D-4 `child table virtual User.active_sessions`), bukan dari perubahan S9 (jalur `getdoc User`).
