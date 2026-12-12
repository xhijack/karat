# Serah terima S5a: Boot I (hook izin Desk, NavCtx, workspace, halaman desktop)

Tahap S5a gelombang 1 rencana M4 ([plan.md](plan.md) bagian 3.2). FR-DESK-2, FR-DESK-6, bagian S5a FR-PERM-6.
Port 18305, DB `karat_m4s05` (dibersihkan di akhir tahap).

## 1. Status

| Butir | Status | Commit |
| --- | --- | --- |
| N1: tujuh hook `has_permission`/PQC Desk, `NavCtx`, DeskViews | selesai (commit pertama tahap) | `5308f63` |
| N2: `get_workspaces` (overlay Custom Workspace), `get_desktop_page`, `get_installed_apps`, registrasi hook Desk | selesai | `d0d6ece` |
| N0: korpus oracle v3 lewat API (`scripts/record-nav-corpus.sh`), uji DB `nav_db` | selesai | `ddf0b97` |
| N6: Jinja `desktop` (S-MISC-02 dihapus), S-MISC-03 dipecah, Desktop Icons, S-DESK-05 (d)/(e) | selesai | `a025a7c` (skenario), `1f9a4fe` (kode) |
| Skenario `desk/workspace_navigation` | selesai | `6c48a22` |
| S-PERM-01 (tujuh DocType Desk) | lewat bagian "Registri" di bawah, diterapkan G1 | — |

## 2. Antarmuka nyata

Kontrak `NavCtx` di [interfaces.md](interfaces.md) bagian 4 cocok dengan HEAD (tidak diubah S5a setelah N1).

### `karat_perm::hooks::desk` (`crates/karat-perm/src/hooks/desk.rs`)

- `has_permission_hook(path) -> Option<HasPermissionHook>`, `query_conditions_hook(path) -> Option<QueryConditionHook>`,
  `PORTED_HAS_PERMISSION` (6 path), `PORTED_QUERY` (7 path); didaftarkan di `hooks/mod.rs:SUBMODULES` (`name: "desk"`).
  Upstream: `desk/doctype/{workspace,dock,custom_sidebar,dashboard,dashboard_chart,number_card,dashboard_settings}/*.py`
  (`has_permission`, `get_permission_query_conditions`). Number Card tanpa report diizinkan meniru MariaDB 1064 `IN ()`
  (DEV-23).
- `WORKSPACE_MANAGER`, `is_workspace_manager(ctx, user)`, `workspace_allows(doc, user, wm)`, `workspace_condition(user)`,
  `own_layer_condition(doctype, user)`, `number_card_condition`, `dashboard_chart_condition`, `dashboard_condition`,
  `dashboard_settings_condition`.
- Data Desk: `blocked_modules(ctx, user)` (`User.get_blocked_modules`), `modules_from_all_apps(ctx)`,
  `modules_from_all_apps_for_user(ctx, user)`, `doctypes_with_read(ctx, user)` dan `cached_doctypes_with_read`
  (`permissions.py:get_doctypes_with_read`), `user_pages_or_reports(ctx, PageOrReport, user)`
  (`desk_views.py:_build_user_pages_or_reports`), `allowed_report_names`/`cached_allowed_report_names`,
  `is_permission_error(err)`.

### `karat_desk::nav` (`crates/karat-desk/src/nav/`)

- `mod.rs`: `NavCtx` (kontrak interfaces.md bagian 4), `PageInfo`, `register(reg)` (method `get_desktop_page`,
  `get_installed_apps`).
- `desk_views.rs`: `DeskViews` (`build_entities`/`add_to_boot`: `page_info`, `allowed_reports`, `workspaces`,
  `dashboards`), `AllowedDashboard`, `allowed_dashboards(ctx)`, `domain_restricted(ctx, doctype)`,
  `report_disabled(ctx, name)`, `page_info_json(info)`.
- `workspaces.rs`: `get_workspaces` lewat `NavCtx::workspaces`, `Workspaces { pages, has_access, has_create_access }`,
  `Customization`, `shown_customization`, `effective_roles`, `custom_allowed_roles`, `is_module_visible(ctx, module)`,
  `is_permitted` (`Workspace.is_permitted`), `module_placement`, `load_workspace`, `doc_roles`, `apply_customization`.
- `desktop_page.rs`: `GET_DESKTOP_PAGE`, `GET_INSTALLED_APPS`, `desktop_page(ctx, &page_json) -> FrappeResult<Json>`
  (`desk/desktop.py:get_desktop_page` setelah `loads`).
- `desktop_icons.rs` (N6, baru):
  - `get_desktop_page(ctx) -> FrappeResult<String>`, `is_desktop_icons_page(ctx) -> FrappeResult<bool>`, `APPS`,
    `DESKTOP_ICONS` (`desktop_settings.py:get_desktop_page`/`is_desktop_icons_page`);
  - `get_desktop_icons(ctx, &mut NavCtx, bootinfo: Option<&Map<String, Json>>) -> FrappeResult<Vec<Map<String, Json>>>`
    (`desktop_icon.py:get_desktop_icons(bootinfo=...)`; `bootinfo["module_sidebars"]` dibaca `is_icon_permitted`,
    `None`/kosong -> `[]` seperti upstream);
  - fungsi murni yang bisa dipakai ulang: `visible_rows`, `permitted_icons`, `sidebar_for_module(payload, module)`,
    tipe `IconRow`, `PermData`, `AppEntry`, `AppPermission`.

### `karat_desk::misc::desk_page` (`crates/karat-desk/src/misc/desk_page.rs`)

`getpage` merender template bertanda `<!-- jinja -->` page `desktop` frappe: `jinja_input` (`desktop.py:get_context`
dan `translate.py:get_user_translations` untuk `en`), `render_template` (`utils/jinja.py:render_template`, `.__` ->
"Illegal template"), modul privat `jinja` (minijinja dengan semantik `_get_jenv`: tanpa autoescape, `DebugUndefined`,
`str()` Python, `|e` MarkupSafe, `_`). Page dengan modul tanpa app kini `DoesNotExistError` "Module {} not found" (404),
diperiksa terhadap oracle dalam transaksi yang di-rollback.

## 3. Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-desk --lib -- misc::desk_page nav::     # render Jinja vs korpus oracle + Jinja2, Desktop Icons
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --test nav_db   # DeskViews/get_desktop_page vs korpus v3
cargo test -p karat-perm hooks                               # hook Desk (unit)
# oracle vs Karat pribadi (tanpa pemulihan oracle, docs/difftest.md):
karat-difftest --only desk/desktop_page_admin --only desk/desktop_page_limited --only desk/desktop_page_perm \
  --only desk/desktop_page_errors --only desk/desktop_installed_apps --only desk/getpage_desktop_users \
  --only desk/getpage_workspace_routes --only desk/workspace_navigation --only read/perm \
  --only read/getpage_desktop --only read/getpage_variants \
  --oracle-db mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 --karat-url http://127.0.0.1:183NN \
  --karat-sites var/sites-<db> --db-diff off
```

Rekam ulang korpus (hanya membaca oracle, memegang kunci bersama `oracle_lock_shared`):

- `scripts/record-nav-corpus.sh` -> `crates/karat-desk/tests/data/{perm_deskviews,desktop_page}_<user>.json`
  (Administrator, user_limited, user_perm; `GET /desk` dan `get_desktop_page` per workspace). Dibaca `nav_db.rs`.
- `scripts/record-page-desktop.sh` -> `crates/karat-desk/tests/data/desktop_page_jinja.json` (source dua template,
  `getpage desktop` tiga user, dan 7 kasus sintetis yang dirender Jinja2 di container backend oracle lewat
  `docker exec -i karat-oracle-backend-1`, tanpa menulis). **Berubah dari M1**: keluaran bukan lagi
  `crates/karat-desk/data/page-desktop.json` (dihapus) dan tidak di-include kode produksi; G1 langkah 3 cukup
  menjalankannya ulang setelah fixture v4 dan memeriksa `cargo test -p karat-desk --lib misc::desk_page` tetap hijau.

## 4. Skenario

| Skenario | Langkah | Hasil terhadap Karat pribadi |
| --- | --- | --- |
| `read/perm/desk_doctypes_{list,count,doc,admin}` | 45 | lulus (5 langkah Number Card kini 200 biasa tanpa DEV-23, koreksi review G1 A-3/D-1: daftar report fixture v4 tidak pernah kosong; cabang `IN ()` 1064 diuji `perm_db.rs: number_card_tanpa_report_diizinkan_1064`) |
| `desk/desktop_page_{admin,limited,perm,errors}`, `desk/desktop_installed_apps` | 32 | lulus |
| `desk/getpage_desktop_users` (Administrator, user_limited, user_perm GET/POST, Guest 403) | 5 | lulus (render Jinja nyata) |
| `desk/getpage_workspace_routes` (users, karat-fixtures, build: 404 Administrator, 403 user terbatas) | 6 | lulus |
| `desk/workspace_navigation` (`get_desktop_page Build` + `get_count` shortcut `stats_filter`) | 6 | lulus |

Semua lulus self-check oracle. `read/getpage_desktop` dan `read/getpage_variants` (M1) tetap lulus dengan render nyata.
Skenario `desk/desktop_page_fixture_v4` dan skenario tulis widget (`write/desk/*`) milik S5b setelah G1.

## 5. Registri

Perubahan baris milik banyak tahap, untuk diterapkan agen gerbang G1 (M4-D22 a):

- **S-PERM-01** (gabungkan dengan usulan S1 di [handoff-s01.md](handoff-s01.md) bagian "Registri"):
  - Perilaku, bagian "Di-port": tambahkan "Workspace, Dock, Custom Sidebar, Dashboard (hanya
    `permission_query_conditions`; upstream tanpa `has_permission`), Dashboard Chart, Number Card (PQC `IN ()` untuk user
    tanpa report diizinkan: MariaDB 1064 ditiru, DEV-23), Dashboard Settings (`karat_perm::hooks::desk`, M4 S5a)".
  - Perilaku, bagian "Belum": hapus "Dashboard/Dashboard Chart/Number Card/Dashboard Settings" serta "Custom Sidebar,
    Dock, Workspace". Sisanya tetap: Comment, Communication (`User Email`), File, Contact/Address, Notification Settings,
    Workflow Action, Prepared Report, User Invitation, Tag Link, Attachment Queue, Document Follow, Event.
  - Kolom "Dihapus di": hapus "Dashboard/Number Card/Workspace/Dock M4"; sisanya tetap.
  - Lokasi tidak berubah (hook didaftarkan lewat `hooks/mod.rs:SUBMODULES`, yang sudah ada di sel Lokasi).
- **S-AUTH-14** (pemilik S14): `crates/karat-desk/src/nav/desktop_icons.rs:app_entries` menjalankan
  `frappe.permissions.check_app_permission` sendiri dan menandai method `has_permission` `add_to_apps_screen` lain
  sebagai `AppPermission::Unported`, dijawab D-4 di bawah **S-DESK-05 (e)** hanya bila ikon App mencapainya. S14 boleh
  menggabungkan bagian ini ke S-AUTH-14 (keduanya "Saat app") atau membiarkannya di S-DESK-05.

Baris milik S5a yang sudah diubah langsung (commit `d0d6ece`, `1f9a4fe`):

- **S-MISC-02** dihapus: render Jinja nyata (`misc/desk_page.rs`), guard sha256/konteks/`tabTranslation` hilang.
- **S-MISC-03** dipecah: sisa "Saat app" (D-12, `get_context` page Jinja app lain) dan M7 `SPEC.md:83` (field virtual);
  module Page tanpa app di-port.
- **S-DESK-05** baru (`d0d6ece`) lalu diperluas (`1f9a4fe`): (d) kini juga `_()` template Jinja `desktop` untuk bahasa
  selain `en` (M7 `SPEC.md:80`), (e) baru: `has_permission` `add_to_apps_screen` app lain di `get_desktop_icons`
  ("Saat app", D-12). Lokasi ditambah `nav/desktop_icons.rs:get_desktop_icons` dan `misc/desk_page.rs:jinja_input`,
  `render_template`.

Kelas: S-MISC-03 dan S-DESK-05 tetap `D-4` (semua cabang fail-closed). Tidak ada DEV baru; DEV-23 dipakai ulang.

## 6. Upstream map

Baris untuk [docs/upstream-map.md](../upstream-map.md), digabung gerbang:

- Ganti catatan baris "Endpoint pendukung Desk (`karat-desk::misc`)": "Render Jinja page `desktop` rekaman oracle
  (S-MISC-02)" menjadi "Render Jinja page `desktop` di-port M4 S5a: `desk/page/desktop/desktop.py::get_context`,
  `utils/jinja.py::render_template`/`_get_jenv` (minijinja: `DebugUndefined`, `markupsafe.escape`, `str()` Python),
  `utils/translations.py::_`, `translate.py::get_user_translations`/`get_parent_language`,
  `modules/utils.py::get_module_app`".
- Ganti baris "Workspace Desk (belum di-port)" menjadi:

  | Navigasi Desk (`karat-desk::nav`, `karat-perm::hooks::desk`, tahap S5a M4) | `desk/desk_views.py`, `desk/desktop.py`, `desk/utils.py`, `desk/doctype/{workspace,dock,custom_sidebar,dashboard,dashboard_chart,number_card,dashboard_settings,desktop_icon,desktop_settings}/*.py` | ada. `desk_views.py::DeskViews` (`build_entities`, `add_to_boot`, `_build_user_pages_or_reports`, `get_allowed_dashboards`, `get_cached_allowed_report_names`), `desktop.py` (`get_workspaces` dengan `_overlay_customization_properties`, `get_desktop_page`, `Workspace.__init__`/`build_workspace`/`get_links`/`get_charts`/`get_shortcuts`/`get_onboardings`/`get_quick_lists`/`get_number_cards`/`get_custom_blocks`/`_prepare_item`/`_doctype_contains_a_record`/`is_custom_block_permitted`, `handle_not_exist`, `get_custom_reports_and_doctypes`, `get_table_with_counts`, `get_installed_apps`), `desk/utils.py::is_item_allowed`, `workspace.py` (`has_permission`, `get_permission_query_conditions`, `Workspace.is_permitted`, `get_link_groups`), `custom_workspace.py::get_customization`, hook izin `dock.py`, `custom_sidebar.py`, `dashboard.py` (`get_permission_query_conditions`, `get_permitted_charts`, `get_permitted_cards`), `dashboard_chart.py`, `number_card.py` (pypika `isin([])` -> `IN ()`, DEV-23), `dashboard_settings.py`, `permissions.py::get_doctypes_with_read`/`get_cached_doctypes_with_read`, `utils/modules.py` (`get_modules_from_all_apps_for_user`, `get_blocked_modules`, `is_module_visible`), `desktop_icon.py::get_desktop_icons` (`is_icon_permitted`, `_has_app_permission`, `get_roles_by_icon`, `get_linked_workspace_modules`, `is_shared_icon`, `get_private_workspaces`), `desktop_settings.py::get_desktop_page`/`is_desktop_icons_page`, `sidebar.py::sidebar_for_module`. Sisa: S-DESK-05, S-PERM-01 (DocType lain). Sidebar, dock, shell, dan boot navigasi: S6a/S6b |

## 7. Untuk tahap berikutnya

- **S6b (N5/N6 bagian S6b)**: pasang `nav::desktop_icons::get_desktop_icons(ctx, &mut nav, Some(&bootinfo))` di
  `boot::get_bootinfo` bila `nav::desktop_icons::is_desktop_icons_page(ctx)` (`boot.py:281-283`), sesudah
  `module_sidebars` diisi (fungsi membaca `bootinfo["module_sidebars"]`). Itu bagian Desktop Icons dari S-BOOT-22.
  `nav::desktop_icons::sidebar_for_module` sama dengan `sidebar.py:sidebar_for_module` dan bisa dipakai dock/sidebar.
  Pakai satu `NavCtx` per boot (`NavCtx::new(ctx).with_perm_lists(...)`).
- **S5b**: widget K-a di `nav/widgets.rs`; `desktop_page.rs` memanggil hook izin chart/card lewat
  `karat_perm::has_permission` senyap. Korpus v4 lewat `scripts/record-nav-corpus.sh` (pemiliknya pindah ke S5b).
  `desk/desktop_page_fixture_v4` dan `desk-workspace.spec.ts` belum ada.
- **G1**: jalankan `scripts/record-nav-corpus.sh` dan `scripts/record-page-desktop.sh` setelah fixture v4 (keduanya hanya
  membaca), lalu `cargo test -p karat-desk --lib misc::desk_page` dan
  `KARAT_TEST_SITES=... cargo test -p karat-desk --test nav_db`. Bila korpus v4 berbeda karena data (workspace baru),
  uji `nav_db` membandingkan seluruh korpus sehingga perbedaan langsung terlihat.
- **Bahasa**: `get_desktop_page` dan render Jinja menolak bahasa selain `en` (S-DESK-05 d). Label `_()` di
  `get_desktop_page` untuk `en` tetap identitas: baris `tabTranslation` `en` dan nama negara CLDR tidak diterapkan di
  sana (sama dengan S-MISC-05, kelas `diam`, M7). Render Jinja `desktop` sudah menerapkan terjemahan user `en`.

## 8. Catatan lingkungan

- `read/perm/limited_select_only` langkah 4 (`order_by last_login desc`) gagal di Karat pribadi tanpa pemulihan
  karena urutan `last_login` di DB oracle dan DB tahap berbeda setelah login berulang. Ini efek data, bukan kode; di
  `ci.sh` dengan pemulihan kedua sisi skenario itu lulus. `read/perm/if_owner_shared` dan `read/perm/website_shared`
  berlabel M5 (S-DOC-10, child table virtual) dan memang belum lulus.
- Run penuh `scenarios/read/**` terhadap Karat pribadi tanpa pemulihan menghasilkan 221 skenario: 213 lulus, 8 gagal.
  Ringkasannya: 501 Karat 28, 5xx khusus Karat 0. Delapan yang gagal tidak berkaitan dengan kode S5a:
  - `read/getdoctype` (M1) langkah 1-2 dan `read/meta/getdoctype_all_2` (M2) langkah 63 dan 67 gagal di
    `user_settings`. Oracle mengembalikan setelan list Administrator untuk `KT Simple` (`updated_on` 7 Desember) dan
    `KT Ref Doc` (11 Desember 10:03). Keduanya ada di cache Redis oracle, belum tersinkron ke `__UserSettings`
    (tabel itu kosong untuk keduanya), jadi asalnya pembukaan list di browser oracle. DB tahap mengembalikan `{}`.
    Ini drift oracle; pemulihan di `ci.sh` menghapusnya.
  - Langkah 60 `KT Owned` (`__kanban_column_fields` `null` lawan `[]`) mengikuti cache form meta per proses (DEV-22):
    cache dibangun user tanpa izin Kanban Board di proses yang sama. Setelah `karat serve` dimulai ulang, langkah itu
    lulus.
  - `read/fields/edge_keywords_irregular`, `read/reportview/doctype_non_str`, dan `read/reportview/update_non_str_keys`
    berlabel M4 dan masih menjawab 501 dari stub D-4 milik tahap query (S-QUERY-03, S-QUERY-09).
  - Dua skenario M5 di atas.
- Pemeriksaan module Page tanpa app di oracle memakai `INSERT` ke `tabPage` di dalam transaksi Python yang di-rollback
  (`frappe.db.rollback()`), dengan baris `research-m4-s5a-nomod`; jumlah baris setelahnya 0.
