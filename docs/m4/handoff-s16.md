# Serah terima S16: integrasi acceptance M4 (gelombang 4)

Tahap S16 ([plan.md](plan.md) bagian 3.2 S16, bagian 4.3 syarat 4 dan 4b, bagian 5.2 dan 5.3; M4-D2, M4-D3, M4-D4,
M4-D13; keputusan K-G1-6, K-G2-2, K-G3-*; [handoff-wave3.md](handoff-wave3.md) bagian 9). Port 18316 (proses kedua
18416), DB `karat_m4s16`. Mulai 12 Des 2026 ±21.35 WIB dari HEAD `4689a92`, tree bersih (tidak ada percobaan S16
sebelumnya). Berjalan paralel dengan G3-fix (perbaikan review G3, lalu B12 dan G12-port) dan G3-fix-h (harness/CI).

## Progres

Sudah (semuanya lewat `scripts/commit-own.sh -s S16`):

| Commit | Isi |
| --- | --- |
| `36f5a9b` | Skenario `desk/limited/desk_boot` dan `desk/limited/not_permitted` (acceptance 1a) |
| `f29cc58` | Spec `@M4`: daftar izin `watchErrors` eksplisit, tes i workspace System di run berpemulihan, rekaman method di spec `www-*` |
| `64ce4b7` | Audit G12: `crates/karat-cli/tests/oracle_methods.rs`, `e2e/tests/data/oracle-methods.json` (26 method dari oracle v4), `oracle-methods-anchored.tsv` (kosong) |
| `6e6ec6a` | `scenarios/read/desk_5xx/{desktop_page_errors,number_card_errors}`: salinan 10 langkah 5xx tiruan dari dua skenario `desk/` M4 (E-18, plan 5.1) |
| `9166da3` | Dokumen ini (draf) |
| `5fbf22d` | Audit G12: baris `g12-port` hanya FR-DESK-1..6; uji mutasi |
| (commit ini) | Dokumen ini: pemeriksaan akhir dan pembersihan |

Belum / untuk G4 (bagian "Untuk G4"):

- run `TARGET=oracle` ber-seri (`E2E_SUBMITTABLE="KT Submittable"`) dan tes i (workspace System) ke oracle, keduanya
  hanya di jendela;
- `desk/limited/submit_cancel` (`isolation: reset`) oracle vs Karat;
- penghapusan 10 langkah 5xx asal dari `desk/desktop_page_errors` dan `desk/desktop_page_fixture_v4` (bukan berkas S16);
- regenerasi `oracle-methods.json` di jendela supaya method tes i ikut terekam.

## Hasil

### Spec di kedua target

| Target | Run | Hasil |
| --- | --- | --- |
| Karat pribadi (`scripts/e2e-karat.sh`, `karat_m4s16`, 18316/18416, `KARAT_MILESTONE=M4`, biner HEAD `4689a92`) | semua spec (`reach`, `www`, `desk`) | **16/16 lulus** (1,9 menit), H9: kedua log bersih dari `Karat M1:`, log B memuat `/socket.io` dan `getdoc` |
| Karat pribadi | `--grep @M4 --repeat-each=3` | **33/33 lulus** (4,0 menit). Langkah H9 skrip tidak berjalan karena `scripts/e2e-karat.sh` diubah G3-fix-h di tengah run (bash membaca skrip bertahap: "berjalan: command not found", exit 127 sesudah Playwright selesai); H9 diperiksa manual atas kedua log: 0 `Karat M1:`, 0 status 5xx, log B 41 baris `/socket.io` dan 3 `getdoc` |
| oracle hidup (`scripts/e2e-oracle-local.sh`, bawaan `KT Sub Hash`, `E2E_RECORD_METHODS`) | `--project=desk --project=www --grep @M4` | **10 lulus, 1 dilewati** (tes i, M4-D4 b), counter oracle tidak bergeser, dokumen `e2e-` dan berkas terhapus, tidak ada sesi tertinggal |
| oracle hidup | idem `--repeat-each=3` | **30 lulus, 3 dilewati** (3,6 menit), counter tetap, nol sesi tertinggal |

Biner HEAD dipakai lewat direktori symlink di scratch (`target/debug/karat` di sana = salinan biner HEAD; semua path
lain menunjuk ke repo), karena `scripts/e2e-karat.sh` selalu memakai `target/debug/karat` bersama, yang sudah dibangun
ulang agen lain dengan perubahan belum di-commit.

### Skenario `desk/limited/*` dan `desk/` (H5 tegas)

Oracle vs Karat pribadi (HEAD, `--milestone M4`, `--karat-log`, oracle tanpa pemulihan, penjaga counter):

| Run | Hasil |
| --- | --- |
| `desk/limited/*` (7 skenario) | 6 lulus (`desk_boot`, `not_permitted`, `link_search`, `upload_attach`, `realtime_list`, `realtime_doc`), 60 PASS; `submit_cancel` TIDAK-DIJALANKAN (`isolation: reset`, untuk jendela G4). H5: **0 baris** |
| semua skenario `desk/` berlabel M4 selain `limited/` (31 skenario, termasuk `desk/realtime/*`) | **31/31 lulus**, 277 PASS; H5: **0 baris**; 5xx: 501 Karat 0, khusus Karat 0, tiruan oracle 10 (`desktop_page_errors` 4, `desktop_page_fixture_v4` 6) |
| `read/desk_5xx/*` | 2/2 lulus, 10 PASS, 0 baris D-4 |
| Self-check oracle hidup `desk/limited/{desk_boot,not_permitted}` `--repeat 3` | 6/6, 84 PASS, counter tetap |
| Self-check `read/desk_5xx/*` `--repeat 2` | 4/4, 20 PASS, counter tetap |

Skenario `desk/` M1-M3 (savedocs, `route_history`, login) tidak dijalankan ke oracle hidup (menulis dokumen tanpa
awalan `e2e-` atau warisan ber-counter); di CI G3 (`20261212T124529Z`) `difftest:d4-log` 9 baris, semuanya dari
skenario M5, nol dari `desk/`. Gladi `KARAT_MILESTONE=M4 scripts/ci.sh full` G4 menegaskan H5 untuk seluruh `desk/`.

## Antarmuka nyata

- `crates/karat-cli/tests/oracle_methods.rs`:
  - `registry()`: registri seperti `crates/karat-cli/src/main.rs:registry` (fungsi itu privat di biner);
    `registri_sama_dengan_karat_serve` memastikan urutan `<crate>::register(&mut reg)` di `main.rs` sama dengan
    konstanta `REGISTER` dan `main.rs:registry` tidak memanggil `.method(`, `.alias(`, atau
    `override_whitelisted_method(` langsung. Bila `main.rs` menambah crate, uji ini gagal sampai `REGISTER` dan
    `registry()` diperbarui (pemilik berkas: S16, lalu G4).
  - `registered(reg, method)`: `login` = lapisan sesi ada (`frappe/handler.py:handle`, `cmd == "login"`); selain itu
    `reg.get(reg.resolve_override(method))` (`handler.py:execute_cmd`, alias `globals()` seperti `upload_file`).
  - `audit(...)`: pelanggaran (method tak terdaftar tanpa baris TSV, baris TSV basi, method terdaftar yang masih
    dikecualikan, jangkar tidak sah) selalu gagal; daftar tunggu `g12-port` gagal hanya bila `KARAT_STUB_GATE` >= M4.
  - `method_oracle_terdaftar_di_registri_karat`: uji atas data nyata; mencetak catatan dan "menunggu G12-port".
- `e2e/tests/data/oracle-methods-anchored.tsv`: kolom `method`, `jenis` (`spec`/`u4b`/`g12-port`), `jangkar`
  (`SPEC.md:<n>` / ID stub ADR 0003 / bebas), `FR` (untuk `spec`: teks yang wajib ada di baris SPEC itu, mis.
  `**FR-SDK-3**`; untuk `g12-port`: `FR-DESK-<n>`), `catatan`. Sekarang tanpa baris.
- `e2e/tests/desk-user-limited.spec.ts`: `RESTORED_RUN` (`TARGET=karat` atau `CI=1`) mengatur tes i;
  `formParam(r, name)` dan `desktopPageName(r)` lokal.
- Spec `www-*`: fungsi `watch` lokal memanggil `helpers.ts:recordMethods`.

## Audit G12

`oracle-methods.json` dibangkitkan dari run oracle hidup (spec `@M4` project `desk` dan `www`, `E2E_RECORD_METHODS`,
lalu `node e2e/scripts/aggregate-methods.mjs`): **26 method** (G1: 20). Baru: `frappe.desk.desktop.get_desktop_page`
(Administrator, `desk-workspace`), `frappe.desk.form.utils.remove_attach` (`desk-attach`),
`frappe.model.utils.user_settings.save`, `frappe.sessions.clear` dan `logout` (`www-user-limited`),
`frappe.auth.get_logged_user` (401, `www-session-expired`). **Semua 26 terdaftar di registri Karat HEAD**, jadi:

- `oracle-methods-anchored.tsv` tanpa baris (tidak ada method FR > M4 maupun U4b di jalur spec);
- **daftar tunggu G12-port kosong**: tidak ada method FR-DESK-1..6 yang masih jatuh ke S-HTTP-02 (laporan field
  `g12_ports` kosong). Agen G12-port tidak punya pekerjaan dari audit ini, kecuali bila regenerasi di jendela G4
  (tes i) menemukan method baru;
- tidak ada teks yang diteruskan ke kolom S-HTTP-02;
- uji lulus dengan `KARAT_STUB_GATE` kosong, M3, dan M4.

Batas rekaman: hanya respons yang dimulai halaman (`page.on("response")`) dicatat; panggilan `context.request` spec
(pembersihan, `apiAs`, unggahan langsung di `desk-realtime-two`) tidak, karena bukan panggilan Desk. Tes i (workspace
System) tidak berjalan di oracle hidup, jadi `dashboard_chart.get`, `create_dashboard_settings`, dan
`get_desktop_page` sebagai `user_limited` belum masuk rekaman (ketiganya terdaftar di Karat, `nav/widgets.rs`,
`nav/desktop_page.rs`). `e2e/scripts/gen-data.sh` (bukan milik S16) hanya merekam project `desk`; rekaman S16
memakai perintah di "Cara uji".

## Daftar 5xx tiruan oracle (E-18) dan batas yang diketahui

Sumber: ringkasan H11 run oracle vs Karat CI G3 `20261212T124529Z` (HEAD `185344f`, `target/ci/20261212T124529Z/difftest.log`
baris 13624), dan run S16 di atas. **501 Karat 9, 5xx khusus Karat 0, 5xx tiruan oracle 531** (semuanya 500/500) di
142 skenario. Kesembilan 501 Karat semuanya skenario berlabel M5 di luar gerbang:
`read/filter_shape/between_non_ascii#1-#4` (S-QUERY-05 `dateutil`), `read/perm/if_owner_shared#3` dan
`read/perm/website_shared#2` (form User, G5/K-G2-8), `write/guard/review_global_search_child#1` (S-DOC-08),
`write/naming/review_dnr_sanitize_column_upper#1` (S-META-09), `write/www/login_footer_topbar#1` (simpan Website
Settings, S-DOC-12). Run S16 menambah `read/desk_5xx/*` (10 tiruan, salinan langkah `desk/` di bawah).

Per direktori: `auth` 2, `desk` 43, `read` (akar) 41, `read/agg` 7, `read/child` 6, `read/client` 8, `read/fields` 23,
`read/file` 1, `read/filter_shape` 32, `read/guest` 2, `read/link` 1, `read/list` 6, `read/naming` 2, `read/order` 3,
`read/perm` 1, `read/reportview` 39, `read/rest_v1` 14, `read/rest_v2` 19, `read/search` 7, `write/api` 70,
`write/bulk` 5, `write/child` 30, `write/client` 43, `write/delete` 16, `write/errors` 1, `write/file` 17,
`write/lifecycle` 11, `write/linked` 10, `write/list` 3, `write/naming` 17, `write/report` 1, `write/validate` 50.

Suite `desk/` (syarat 4 E-15): 43 langkah tiruan di 9 skenario. Tujuh skenario M1-M3 (`route_history` 11,
`savedocs_shadow_keys` 7, `savedocs_errors` 4, `savedocs_link_types` 4, `savedocs_numbers` 4, `savedocs_db_errors` 2,
`savedocs_datetime_types` 1) diterima E-18 (acceptance.md 2.7). Dua skenario M4 melanggar plan 5.1
(`desk/desktop_page_errors` #1, #2, #4, #5; `desk/desktop_page_fixture_v4` #20, #23, #24, #25, #31, #32): langkahnya
disalin S16 ke `read/desk_5xx/*`, asalnya dihapus G4. Sesudah itu suite `desk/` memuat 33 langkah tiruan, semuanya
warisan M1-M3. E2E: nol respons >= 500 di kedua target (watchErrors tidak pernah mengizinkan 5xx).

Daftar lengkap per skenario (nomor langkah; satu baris per skenario):

<details>
<summary>142 skenario, 531 langkah</summary>

| Skenario | Langkah | Nomor |
| --- | --- | --- |
| `auth/login_user_failures` | 2 | #5, #6 |
| `desk/desktop_page_errors` | 4 | #1, #2, #4, #5 |
| `desk/desktop_page_fixture_v4` | 6 | #20, #23, #24, #25, #31, #32 |
| `desk/route_history` | 11 | #6, #7, #8, #9, #10, #11, #12, #13, #14, #15, #16 |
| `desk/savedocs_datetime_types` | 1 | #4 |
| `desk/savedocs_db_errors` | 2 | #1, #2 |
| `desk/savedocs_errors` | 4 | #12, #13, #14, #15 |
| `desk/savedocs_link_types` | 4 | #1, #2, #3, #6 |
| `desk/savedocs_numbers` | 4 | #5, #6, #7, #8 |
| `desk/savedocs_shadow_keys` | 7 | #1, #2, #3, #5, #7, #8, #12 |
| `read/agg/aggregate_function` | 2 | #6, #7 |
| `read/agg/child_and_link` | 1 | #3 |
| `read/agg/get_count` | 1 | #7 |
| `read/agg/group_by_errors` | 3 | #1, #6, #9 |
| `read/child/child_query_errors` | 4 | #3, #4, #5, #6 |
| `read/child/link_fields` | 1 | #7 |
| `read/child/parent_doctype` | 1 | #3 |
| `read/client/get` | 1 | #11 |
| `read/client/get_count` | 4 | #3, #4, #5, #8 |
| `read/client/get_list` | 1 | #10 |
| `read/client/get_single_value` | 1 | #9 |
| `read/client/get_value` | 1 | #5 |
| `read/fields/edge_keywords` | 4 | #15, #16, #17, #23 |
| `read/fields/edge_keywords_irregular` | 7 | #1, #2, #4, #6, #7, #8, #9 |
| `read/fields/forms` | 3 | #5, #6, #10 |
| `read/fields/function_errors` | 9 | #19, #20, #21, #22, #25, #26, #27, #28, #29 |
| `read/file/perm_list` | 1 | #23 |
| `read/filter_shape/ifnull_values` | 1 | #7 |
| `read/filter_shape/link_child` | 3 | #8, #9, #10 |
| `read/filter_shape/nested_set` | 1 | #8 |
| `read/filter_shape/nested_v2` | 2 | #4, #13 |
| `read/filter_shape/operator_errors` | 18 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #12, #13, #14, #15, #22, #24, #25 |
| `read/filter_shape/tier_b` | 7 | #1, #2, #4, #5, #6, #7, #9 |
| `read/getdoc_doctype_case` | 4 | #1, #2, #3, #4 |
| `read/getdoc_name_types` | 2 | #4, #6 |
| `read/getdoc_variants` | 3 | #3, #4, #5 |
| `read/getdoctype_variants` | 1 | #13 |
| `read/getpage_variants` | 1 | #18 |
| `read/guest/rest_v1` | 2 | #5, #6 |
| `read/lifecycle_type_errors` | 1 | #1 |
| `read/link/report_view_link_titles` | 1 | #8 |
| `read/list/group_by_count` | 1 | #6 |
| `read/list/sidebar_stats` | 5 | #7, #8, #9, #10, #11 |
| `read/naming/uuid_int_name_read` | 2 | #2, #3 |
| `read/order/aliases` | 1 | #5 |
| `read/order/errors` | 2 | #1, #6 |
| `read/perm/doc_permissions_unknown_doctype` | 1 | #2 |
| `read/query_exec_options` | 5 | #4, #7, #8, #10, #11 |
| `read/query_mysqldb_errors` | 10 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10 |
| `read/reportview/compress_non_str` | 5 | #1, #2, #5, #6, #7 |
| `read/reportview/doctype_non_str` | 3 | #3, #4, #5 |
| `read/reportview/execute_kwargs` | 4 | #12, #13, #14, #15 |
| `read/reportview/export_query` | 3 | #7, #8, #9 |
| `read/reportview/get_count_variants` | 2 | #5, #10 |
| `read/reportview/non_str_filters` | 22 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #11, #15, #16, #17, #18, #19, #20, #22, #23, #24, #25, #26, #28 |
| `read/reportview_errors` | 9 | #5, #6, #7, #8, #9, #13, #14, #15, #16 |
| `read/rest_v1/list_debug` | 1 | #5 |
| `read/rest_v1/list_expand` | 1 | #5 |
| `read/rest_v1/list_fields` | 3 | #10, #11, #12 |
| `read/rest_v1/list_filters` | 2 | #9, #11 |
| `read/rest_v1/list_limits` | 2 | #9, #10 |
| `read/rest_v1/list_order` | 1 | #5 |
| `read/rest_v1/list_special` | 1 | #3 |
| `read/rest_v1/read_doc` | 1 | #6 |
| `read/rest_v1/routing` | 2 | #4, #8 |
| `read/rest_v2/count` | 2 | #5, #7 |
| `read/rest_v2/list_big_limits` | 6 | #1, #2, #3, #4, #5, #8 |
| `read/rest_v2/list_doctype_case` | 4 | #1, #2, #3, #7 |
| `read/rest_v2/list_limits` | 2 | #5, #6 |
| `read/rest_v2/list_params` | 2 | #9, #10 |
| `read/rest_v2/list_special` | 1 | #2 |
| `read/rest_v2/method` | 1 | #13 |
| `read/rest_v2/read_doc` | 1 | #7 |
| `read/search/search_link_errors` | 4 | #3, #4, #8, #10 |
| `read/search/search_link_query` | 1 | #6 |
| `read/search/search_widget` | 2 | #11, #12 |
| `read/user_settings` | 5 | #10, #11, #12, #13, #14 |
| `write/api/doc_method` | 23 | #17, #18, #19, #27, #28, #29, #30, #31, #32, #33, #34, #35, #37, #38, #39, #40, #41, #42, #43, #44, #52, #53, #54 |
| `write/api/rest_child` | 1 | #7 |
| `write/api/rest_v1_create` | 9 | #9, #10, #11, #14, #15, #17, #18, #19, #20 |
| `write/api/rest_v1_update` | 4 | #12, #13, #14, #16 |
| `write/api/rest_v2_crud` | 2 | #6, #8 |
| `write/api/review_doc_method_self` | 7 | #2, #3, #4, #5, #6, #7, #8 |
| `write/api/review_shadow_json_key` | 3 | #1, #2, #3 |
| `write/api/review_v2_as_dict_name` | 7 | #1, #2, #3, #4, #5, #6, #7 |
| `write/api/run_doc_method` | 14 | #15, #16, #17, #18, #20, #21, #22, #26, #35, #36, #37, #39, #40, #41 |
| `write/bulk/delete_items_edge` | 3 | #14, #18, #20 |
| `write/bulk/submit_cancel` | 2 | #16, #17 |
| `write/child/client_insert_child` | 1 | #6 |
| `write/child/errors` | 20 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #13, #14, #15, #16, #17, #18, #19, #20, #21 |
| `write/child/review_default_ref_non_str` | 5 | #3, #4, #8, #9, #10 |
| `write/child/review_default_ref_perm_order` | 1 | #1 |
| `write/child/review_default_ref_single` | 1 | #3 |
| `write/child/review_default_ref_timedelta` | 2 | #2, #3 |
| `write/client/delete_bulk_update` | 1 | #11 |
| `write/client/desk_cancel_discard` | 2 | #7, #8 |
| `write/client/insert` | 5 | #6, #8, #9, #10, #13 |
| `write/client/insert_many` | 3 | #6, #7, #9 |
| `write/client/review_insert_parentfield` | 6 | #2, #3, #4, #5, #6, #7 |
| `write/client/review_shadow_insert_order` | 1 | #4 |
| `write/client/review_shadow_paths` | 10 | #2, #3, #8, #10, #12, #13, #14, #15, #18, #19 |
| `write/client/review_shadow_shapes` | 7 | #3, #4, #5, #7, #8, #10, #12 |
| `write/client/save_submit` | 1 | #8 |
| `write/client/savedocs_actions` | 5 | #6, #7, #8, #9, #10 |
| `write/client/set_value` | 2 | #7, #11 |
| `write/delete/review_ignore_linked` | 2 | #11, #12 |
| `write/delete/review_items_int_join` | 2 | #5, #6 |
| `write/delete/review_items_sort_type` | 12 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #12 |
| `write/errors/modified_v2` | 1 | #14 |
| `write/file/image_strip_exif` | 2 | #1, #2 |
| `write/file/is_private_toggle` | 1 | #9 |
| `write/file/multipart_shape` | 7 | #9, #10, #11, #12, #13, #17, #19 |
| `write/file/text_editor_dataurl` | 1 | #4 |
| `write/file/upload_errors` | 5 | #5, #6, #7, #9, #11 |
| `write/file/zip_unzip` | 1 | #7 |
| `write/lifecycle/docstatus_errors` | 3 | #2, #5, #6 |
| `write/lifecycle/review_docstatus_unicode` | 2 | #6, #7 |
| `write/lifecycle/review_iso_basic_time` | 2 | #7, #8 |
| `write/lifecycle/review_load_name_type` | 3 | #3, #4, #5 |
| `write/lifecycle/review_shadow_single_submit` | 1 | #4 |
| `write/linked/linked_errors` | 10 | #5, #6, #7, #13, #14, #15, #17, #20, #25, #29 |
| `write/list/set_list_settings` | 3 | #2, #3, #4 |
| `write/naming/autoinc_uuid` | 1 | #5 |
| `write/naming/review_autoname_json` | 1 | #7 |
| `write/naming/review_dnr_docstatus_typeerror` | 4 | #1, #2, #3, #4 |
| `write/naming/review_dnr_json_repr` | 1 | #3 |
| `write/naming/review_link_uuid` | 1 | #3 |
| `write/naming/review_name_u64` | 1 | #5 |
| `write/naming/review_uuid_int_name` | 6 | #1, #2, #3, #4, #5, #6 |
| `write/naming/review_uuid_unicode_digits` | 1 | #3 |
| `write/naming/series_custom` | 1 | #5 |
| `write/report/save_report_admin` | 1 | #4 |
| `write/validate/coercion` | 3 | #6, #7, #8 |
| `write/validate/data_options` | 3 | #8, #11, #12 |
| `write/validate/dynamic_link` | 1 | #6 |
| `write/validate/list_dict` | 20 | #2, #3, #4, #5, #6, #8, #9, #10, #11, #12, #13, #14, #15, #16, #17, #18, #19, #20, #21, #22 |
| `write/validate/password` | 1 | #7 |
| `write/validate/review_email_recursion` | 8 | #3, #5, #8, #10, #12, #14, #16, #18 |
| `write/validate/review_email_recursion_paths` | 10 | #4, #6, #8, #10, #12, #14, #16, #18, #20, #22 |
| `write/validate/review_fetch_from_single` | 2 | #3, #4 |
| `write/validate/review_text_packet` | 1 | #1 |
| `write/validate/select_link` | 1 | #6 |

</details>

Batas yang diketahui (untuk laporan Gate 2):

1. Tes i (workspace System ber-chart) belum pernah dijalankan ke oracle: ekspektasinya (`charts.items` =
   "Notifications By Type", `dashboard_chart.get` 200) diturunkan dari skenario `write/desk/workspace_system_limited`
   (lulus oracle vs Karat di CI G3) dan run Karat. G4 menjalankannya di jendela.
2. Run ber-seri `KT Submittable` (acceptance 1c dengan bunyi literal) hanya di CI/jendela; S16 memakai `KT Sub Hash`.
3. `www-session-expired` mengizinkan paling banyak satu error console 401 (`toBeLessThanOrEqual(1)`, jebakan 20):
   jumlahnya tergantung waktu render di oracle, jadi tidak ditegaskan tepat satu.
4. Spec hanya menangkap error console halaman; error di worker atau iframe tidak diamati.
5. Rekaman method G12 (bagian "Audit G12") tidak mencakup panggilan non-halaman dan tes i.
6. `e2e/scripts/gen-data.spec.ts` (bukan milik S16) login sebagai `user_limited` tanpa logout: setiap
   `npm run gen-data` meninggalkan satu sesi oracle. Run S16 12 Des 21.43 WIB meninggalkan satu sesi `user_limited`
   (sid tersimpan ter-hash, jadi tidak bisa di-logout dari luar); hilang di pemulihan G4.

## Flake `user_limited` (K-G1-6)

Tidak tereproduksi. Karat pribadi `--repeat-each=3`: 33/33 (semua spec `@M4`, termasuk `www-user-limited` 3/3 dan
`desk-user-limited` a-d, e-h, i masing-masing 3/3). Oracle hidup `--repeat-each=3`: 30/30 (+3 dilewati), sementara
agen lain aktif. Akar yang terkonfirmasi: race spec `www-user-limited` (`waitForURL` atas URL utuh cocok dengan query
`redirect-to` sebelum POST login, sehingga `/me` dibuka sebagai Guest 403), diperbaiki G3 `0aae4ba` (pathname);
gejala "/me 403" tidak muncul lagi di 9 ulangan S16. Dugaan `simultaneous_sessions=2` sudah dibantah review G1 C-5
(`deny_multiple_sessions=0`). Gejala lama lain ("500 di /desk", "Something went wrong" saat login, handoff-s07.md
bagian 8) tidak muncul; kandidat sisanya adalah pemulihan oracle atau `kill_idle_trx` agen gerbang yang berjalan
bersamaan dengan run tanpa kunci (sebelum kunci oracle M4-D21 ada); sejak kunci bersama dipakai semua run, kondisi
itu tidak bisa terjadi. `LoginAttemptTracker` hanya menghitung login gagal, dan spec tidak gagal login.

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
# audit G12 (tahap rust; tegas sejak M4)
KARAT_STUB_GATE=M4 cargo test -p karat-cli --test oracle_methods -- --nocapture
# rekam ulang method dari oracle hidup (DocType hash, di luar jendela boleh)
E2E_RECORD_METHODS=/tmp/rec.jsonl scripts/e2e-oracle-local.sh --project=desk --project=www --grep @M4
(cd e2e && node scripts/aggregate-methods.mjs /tmp/rec.jsonl tests/data/oracle-methods.json)
# spec ke Karat pribadi
E2E_KARAT_PORT=18316 E2E_KARAT_PORT_B=18416 E2E_KARAT_DB=karat_m4s16 E2E_KARAT_SITES_DIR=var/sites-karat_m4s16 \
  E2E_KARAT_FORCE=0 E2E_KARAT_LOG_DIR=<scratch> KARAT_MILESTONE=M4 scripts/e2e-karat.sh --grep @M4 --repeat-each=3
# skenario desk/limited ke Karat pribadi (oracle hidup, H5 tegas)
DIFFTEST_RESTORE=karat DIFFTEST_PORT=18316 DIFFTEST_DB=karat_m4s16 DIFFTEST_SITES_DIR=var/sites-karat_m4s16 \
  KARAT_DB_MAX_CONNECTIONS=4 scripts/difftest.sh --milestone M4 --only-exact desk/limited/desk_boot \
  --only-exact desk/limited/not_permitted --only-exact desk/limited/link_search --only-exact desk/limited/upload_attach \
  --only-exact desk/limited/realtime_list --only-exact desk/limited/realtime_doc
```

## Skenario

Baru (shared, berlabel M4, lulus self-check oracle hidup dan oracle vs Karat pribadi):

- `desk/limited/desk_boot`: `GET /desk` user_limited (himpunan `boot.user.can_*`, token CSRF ditangkap), XHR sesudah
  load (`get_session_default_values`, `getpage desktop`, `get_notification_logs`), list KT Simple seed
  (`getdoctype`, `get_list_settings`, `reportview.get`, `get_count`), POST bertoken CSRF dialog lampiran
  (`get_file_picker_settings`, `get_max_file_size`), dan XHR yang sama untuk user_perm lewat token API;
- `desk/limited/not_permitted`: 403 `getpage` (error-log, permission-manager), `getdoctype` tanpa cek izin (200),
  `getdoc` 403, `get_list_settings` tanpa cek izin, `reportview.get`/`get_list`/`get_count`, `search_link`,
  `frappe.client.get_list`, REST 403 untuk Error Log, DocType, KT Restricted. Catatan: acceptance.md 7.2 menduga
  `getdoctype` Error Log 403; oracle menjawab 200 (`desk/form/load.py:getdoctype` tidak memeriksa izin baca), dan
  skenario mengikuti oracle;
- `read/desk_5xx/desktop_page_errors`, `read/desk_5xx/number_card_errors` (lihat E-18 di atas).

Skenario `isolation: reset` untuk jendela G4: tidak ada yang baru dari S16. `desk/limited/submit_cancel` (milik S12,
sudah lulus di jendela G3) tetap dijalankan G4 bersama suite `desk/limited/*`.

## Untuk G4

Semua di jendela eksklusif (`oracle_window_begin`, `export KARAT_ORACLE_WINDOW=...`), diakhiri langkah M4-D4 (a).

1. Spec ber-seri dan tes i ke oracle (gerbang flake):
   `cd e2e && TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=www --project=desk --grep @M4 --repeat-each=3`
   (diharapkan 33/33; `CI=1` mematikan penjaga counter dan mengaktifkan tes i; seri `KTS-` dan Dashboard Settings
   bergeser, dipulihkan langkah M4-D4 a). Karat: `KARAT_MILESTONE=M4 E2E_SUBMITTABLE="KT Submittable"
   scripts/e2e-karat.sh --grep @M4 --repeat-each=3` (DB `karat_m4g4`, port gerbang).
2. Regenerasi audit G12 dengan tes i:
   `cd e2e && E2E_RECORD_METHODS=/tmp/rec.jsonl TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=www --project=desk --grep @M4`,
   lalu `node scripts/aggregate-methods.mjs /tmp/rec.jsonl tests/data/oracle-methods.json` dan
   `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test oracle_methods -- --nocapture`. Method baru yang tidak terdaftar:
   FR-DESK-1..6 ke baris `g12-port` (agen G12-port), FR > M4 ke baris `spec` dengan jangkar.
3. Skenario: `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only desk/limited/` dan oracle vs Karat
   `--milestone M4 --only desk/limited/` (7 skenario, termasuk `submit_cancel` reset).
4. Hapus langkah 5xx asal yang sudah disalin ke `read/desk_5xx/*` (M4-D22, berkas bukan milik S16):
   `desk/desktop_page_errors` langkah 1 "tanpa page", 2 "page bukan JSON", 4 "page list JSON", 5 "page string JSON";
   `desk/desktop_page_fixture_v4` langkah 20 "get_result tanpa filters", 23 "get_result function tidak dikenal",
   24 "get_result filters dict dengan to_date", 25 "get_result filters teks dict dengan to_date", 31
   "get_percentage_difference result teks JSON", 32 "get_percentage_difference doc teks JSON". Perbarui komentar
   kepala kedua berkas (rujukan ke `read/desk_5xx/*`). Sesudahnya `desk/` hanya memuat 5xx tiruan warisan M1-M3.
5. `e2e/scripts/gen-data.spec.ts`: tambah `logout(page)` sesudah tes (sesi oracle tertinggal, batas 6);
   `e2e/scripts/gen-data.sh`: rekam `--project=desk --project=www` (spec `www-*` kini merekam method).
6. Komentar `e2e/tests/desk-workspace.spec.ts` afterEach masih menyebut `helpers.ts:logout` "GET, dijawab 403"; sejak
   K-G2-2 helper itu POST bertoken CSRF. Tidak mengubah perilaku; S16 membiarkannya (bisa dirapikan G4).

## Registri

Tidak ada perubahan baris stub, deviasi, maupun kolom S-HTTP-02 dari S16 (audit G12 tidak menemukan method yang
jatuh ke S-HTTP-02 di jalur spec). Tidak ada nomor DEV baru.

## Upstream map

| Karat | Upstream |
| --- | --- |
| `crates/karat-cli/tests/oracle_methods.rs:registered` | `frappe/handler.py:handle` (`cmd == "login"`), `execute_cmd`, `frappe/__init__.py:override_whitelisted_method` |
| `scenarios/desk/limited/desk_boot.yaml` | `frappe/www/desk.py:get_context`, `frappe/boot.py:get_bootinfo`, `frappe/sessions.py:get_csrf_token`, `session_default_settings.py:get_session_default_values`, `desk/desk_page.py:getpage`, `notification_log.py:get_notification_logs`, `desk/listview.py:get_list_settings`, `desk/reportview.py:get`/`get_count`, `google_settings.py:get_file_picker_settings`, `core/api/file.py:get_max_file_size` |
| `scenarios/desk/limited/not_permitted.yaml` | `desk/desk_page.py:getpage`, `desk/form/load.py:getdoctype`/`getdoc`, `desk/reportview.py:get`/`get_list`/`get_count`, `desk/search.py:search_link`, `client.py:get_list`, `api/v1.py:get_list` |
| `scenarios/read/desk_5xx/*.yaml` | `desk/desktop.py:get_desktop_page`, `desk/doctype/number_card/number_card.py:get_result`/`get_percentage_difference`, `app.py:handle_exception`, `utils/error.py:log_error_snapshot` |
| `e2e/tests/desk-user-limited.spec.ts` tes i | `desk/desktop.py:get_desktop_page` (`Workspace.get_charts`), `desk/doctype/dashboard_chart/dashboard_chart.py:get`, `utils/dashboard.py:cache_source`, `dashboard_settings.py:create_dashboard_settings` |

## Baris produksi

S16 tidak menambah baris produksi Rust (plan bagian 8: 300-800 "perbaikan, uji `oracle_methods`"): tidak ada
perbaikan yang dibutuhkan, karena semua spec dan skenario lulus terhadap Karat HEAD. Uji: `oracle_methods.rs` 521
baris (plan 100-200; ±2,6× batas atas, sebagian besar uji registri palsu dan dokumentasi aturan), skenario 4 berkas
(390 baris YAML), spec +96/-18 baris TS.

## Pemeriksaan akhir

- `make check` (HEAD `aa19c45` ditambah perubahan belum di-commit G3-fix-h di `scripts/`, `KARAT_TEST_SITES`
  `var/sites-karat_m4s16`, `KARAT_TEST_REDIS` 6320, `KARAT_STUB_GATE=M3`, `KARAT_STUB_REPORT=1`): **1.399 lulus, 0
  gagal, 2 diabaikan**; laporan aturan 7-9: 0 pelanggaran, registri 67 baris, 13 pengecualian biaya bernama.
- `cargo deny check`: advisories, bans, licenses, sources ok (peringatan "unmatched license allowance" `Zlib` di
  `deny.toml` bukan dari S16).
- `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry`: 13 lulus; `todo_registry` 1, `deps_registry` 2.
- `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test oracle_methods`: 4 lulus; uji mutasi (method tak terdaftar
  disisipkan ke `oracle-methods.json`): gagal tanpa baris TSV di semua gerbang; sebagai `g12-port` dicetak "menunggu
  G12-port" di M3 dan gagal di M4. Berkas data dipulihkan sesudahnya (tidak ada di commit).
- `karat-difftest --check scenarios`: 533 skenario valid.
- `cargo fmt -p karat-cli --check` dan `cargo clippy -p karat-cli --tests -- -D warnings` bersih.

## Lingkungan dan pembersihan

- Proses: kedua `karat serve` (18316, 18416) dimatikan skrip/S16; tidak ada Playwright atau `karat-difftest` S16 yang
  tersisa.
- DB `karat_m4s16` di-DROP dan user `karat_m4s16`@`%` di-DROP (tidak pernah ada `karat_m4s16_pristine`);
  `var/sites-karat_m4s16` dihapus; Redis Karat: 21 kunci `karat_m4s16|*` dihapus. `socketio_auth_secret` tidak
  di-`DEL` (K-G2-9: hanya di pembersihan gerbang, agen lain masih memakai Redis 6320).
- MariaDB `Max_used_connections` 51 (< 120).
- Oracle: tidak ada dokumen `e2e-` atau berkas `e2e-` tertinggal (KT Sub Hash, KT Attach, KT Ref Doc, KT Simple,
  File diperiksa); counter tidak bergeser di semua run (penjaga `globalSetup` dan `karat-difftest counters`). Sesi:
  satu sesi `user_limited` dari `npm run gen-data` (21.43 WIB) tidak bisa di-logout (batas 6); tiga sesi
  `user_limited` 21.17 WIB bukan dari S16 (S16 mulai ±21.35).
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-s16/` (±280 MB di disk root): penghapusan artefak
  Playwright (`pw-*`), salinan biner (`karat-head`, `karat-difftest-*`), dan direktori symlink `farm/` **ditolak
  izin** (`rm`), jadi masih ada; mohon dihapus ORCH. Log teks tetap.
- Disk: `/` sisa 9,1 GB (di atas batas lapor 8 GB, di bawah anjuran 15 GB), `/home` 78 GB.
