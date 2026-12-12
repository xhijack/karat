# Serah terima S6b: Boot II-b (layer, dock, shell, boot diganti)

Tahap S6b gelombang 2 rencana M4 ([plan.md](plan.md) bagian 3.2). FR-DESK-1/2/6. Port 18306 (proses kedua 18406), DB
`karat_m4s06`. Dasar: S6a ([handoff-s06a.md](handoff-s06a.md)), S5a, G1 ([handoff-wave1.md](handoff-wave1.md) bagian
10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| N4: `nav/layers.rs` (jalur baca Custom Sidebar termasuk mode anchor), `keys.rs` mode anchor, `nav/dock.rs`, `nav/apps.rs`; uji DB korpus v4 empat user; temuan review G1 D-3 | selesai | `a136fd1` |
| N5: boot diganti (`boot/mod.rs:load_desktop_data`), S-BOOT-01..13 dihapus, guard S-BOOT-14/16 dipersempit per key, guard keluar dari jalur cache, `record-boot.sh` menyusut; Letter Head/Web Form request untuk semua user (perlu untuk `desk/boot_user_*`); Desktop Icons dipasang | selesai | `7ac5474` |
| N6: bagian M4 S-BOOT-22 (home page Page, Notification Settings, Custom Icon, `get_link_settings`); S-BOOT-22 dipecah ke S-BOOT-27..30 | selesai | `5ddd310` |
| N8: skenario `desk/boot_fixture_v4_{sidebar,dock,misc}`, `e2e/tests/desk-perm-nav.spec.ts` (@M4) | selesai | `24d9cde` |

## Antarmuka nyata (path:fungsi)

Boot (`crates/karat-desk/src/boot/`):

- `mod.rs:sessions_get` (pintu masuk `www/desk` dan `getpage`), `get_bootinfo` (privat), `load_desktop_data`
  (privat; dock, `module_sidebars`, `entity_module`, `canonical_shell`, `home_shell`, `desktop_icons`, `app_data`,
  `studio_apps`). `pub use keys::link_settings` (`boot.py:get_link_settings`) untuk uji DB.
- `keys.rs`: `add_home_page` (lewat `misc/desk_page.rs:get`), `notification_settings` (buat bila belum ada, lalu
  `ctx.flags.commit`), `link_settings` dan `image_field` (`desk/search.py:get_image_field`, `has_permission` tanpa
  log), `letter_heads`, `web_form_request_forms`, `telemetry_add_bootinfo`.
- `custom_icon.rs`: `to_symbol(icon_name, svg) -> Result<String, SymbolError>`, `get_symbols(ctx)`,
  `SymbolError::{Parse, InternalDtd}`.
- `snapshot.rs`: `GUARDS` (dua key: `__messages`, `print_css`), `COMPARATOR_KEYS` (`timezone_info`), `snapshot`,
  `guard_sections`, `guard_statements`, `guard_fingerprint`, `recorded(ctx, key, versions, lang)`.

Navigasi (`crates/karat-desk/src/nav/`, N4):

- `layers.rs`: `load_layer`, `get_layers_for`, `apply_sidebar_layer`, `resolve_rows`, `resolve_for_viewer`,
  `merged_for_viewer`, `merged_arrangement`, `allowed_added_item`, `attach_added_reports` (port `desk/layers.py` dan
  `desk/doctype/custom_sidebar/*`).
- `dock.rs`: `DockCtx::{load, resolve_dock, resolve_app_dock, mounted_apps, docked_apps, get_app_dock, is_reachable}`
  (port `desk/doctype/dock/dock.py`).
- `apps.rs`: `get_app_data` (`boot.py:get_app_data`), `studio_apps`, `D4_APP_PERMISSION`.
- `sidebar.rs:code_only_module_heirs` (`utils/modules.py:get_code_only_module_heirs`), `visible` (aturan `Custom` =
  S-BOOT-28).

Dokumen (`crates/karat-doc/src/notification_settings.rs`, N6):

- `create_notification_settings(ctx, user)`, `default_email_notification_types(ctx)`, `NotificationSettingsController`
  (`on_update` = `desk/notifications.py:clear_notification_config`, `hdel notification_config <session user>`), dan
  `register(reg)` yang dipanggil `ControllerRegistry::builtin` (status `Ported`). `misc/desk_page.rs:get` kini `pub`.

## Cara uji

- Unit: `cargo test -p karat-desk --lib boot::` (golden `to_symbol` 43 kasus di `tests/data/boot-custom_icon.json`,
  direkam ulang lewat `tests/data/boot-custom_icon-record.sh` di container backend oracle, hanya baca) dan
  `cargo test -p karat-doc --lib notification_settings`.
- DB: `KARAT_TEST_SITES=$PWD/var/sites-karat_m4s06 cargo test -p karat-desk --test boot_db -- --test-threads=1`. Ada 10
  uji: boot Administrator, navigasi empat user = korpus oracle v4, guard per key, `custom_icons_dari_db`,
  `link_settings_seperti_oracle` (nilai `get_link_settings` upstream untuk lima user, dihitung di oracle read-only lalu
  rollback), `home_page_page_dan_desktop`, dan `notification_settings_dibuat_untuk_user_baru`. Juga `--test
  sidebar_db`.
- Difftest oracle vs Karat pribadi, di bawah `oracle_lock_shared`: `karat-difftest --karat-url http://127.0.0.1:18306
  ... --only desk/boot_fixture_v4 --only desk/boot_user --only www/desk_boot`. Jangan memakai `--only desk/` terhadap
  oracle hidup, karena filter itu juga memilih `write/desk/*`.
- Skenario reset hanya Karat vs Karat: `KARAT_NO_BUILD=1 DIFFTEST_RESTORE=karat DIFFTEST_DB=karat_m4s06
  DIFFTEST_SITES_DIR=var/sites-karat_m4s06 DIFFTEST_PORT=18406 DIFFTEST_PRISTINE_DB=karat_m4s06_pristine
  scripts/difftest.sh --self-check --self-check-target karat --only write/desk/notification_settings_boot`.
- E2E: `TARGET=karat KARAT_URL=http://karat.localhost:18306 npx playwright test --project=desk
  tests/desk-perm-nav.spec.ts` dan `scripts/e2e-oracle-local.sh --project=desk tests/desk-perm-nav.spec.ts`.
- Rekaman boot: `scripts/record-boot.sh` (dua key ditambah `timezone_info`, sha256 per bagian `boot-guard.sql`).

## Skenario

- `desk/boot_user_limited`, `desk/boot_user_perm` (N5): boot lengkap per user, segar dan dari cache, ditambah shell
  kanonik lewat deep link. Lulus oracle vs Karat.
- `desk/boot_fixture_v4_misc` (N8): boot lengkap `user_perm2`, termasuk key bagian M4 S-BOOT-22.
- `desk/boot_fixture_v4_sidebar` (N8): key navigasi `user_perm2`, dan route ke modul ter-block, DocType yang di-relabel,
  serta ToDo yang disembunyikan.
- `desk/boot_fixture_v4_dock` (N8): dock, app rail, `app_data`, dan ikon desktop `user_perm2`, segar dan dari cache.
- `write/desk/notification_settings_boot` (N6) memakai **`isolation: reset`**. Isinya: login `user_nosettings`, lalu
  `GET /desk` membuat Notification Settings (db_check `tabNotification Settings` dan `tabNotification Type
  Preference`), boot kedua membaca dokumen yang sudah ada, lalu logout ber-CSRF. Baru diuji Karat vs Karat dengan
  reset; sisi oracle menunggu jendela G2.
- `www/desk_boot` dan `write/api/csrf_user_desk` (label M4) tetap lulus. Langkah 8 `csrf_user_desk` (dbdiff) hanya
  gagal terhadap oracle hidup tanpa pemulihan, karena Activity Log dan Sessions agen lain; langkah HTTP-nya lulus.
- Spec `e2e/tests/desk-perm-nav.spec.ts` (@M4, N8): lulus di oracle (penjaga counter tetap) dan di Karat.

## Registri

Baris milik S6b sudah diubah langsung di `docs/stubs.md`:

- S-BOOT-01..13 dan S-BOOT-22 dihapus.
- S-BOOT-14/16 diberi jangkar (M7 `SPEC.md:80`, M6 `SPEC.md:361`).
- S-BOOT-27: setup wizard dan `desktop:home_page` kosong (M6 `SPEC.md:389`).
- S-BOOT-28: hook app lain, yaitu `extend_bootinfo`/`boot_session`/`filters_config`, `has_permission` app screen, dan
  aturan `Custom` (M6 `SPEC.md:383`).
- S-BOOT-29: Frappe Cloud `site_info`, Cloud Settings V2, Pulse (M7, pengecualian biaya U4b).
- S-BOOT-30 (baru di N6): Custom Icon dengan subset DTD internal (M7 `SPEC.md:577`). Tidak tercapai lewat
  `CustomIcon.validate`, karena `sanitize_svg` membuang DOCTYPE.

Baris multi-pemilik (untuk agen gerbang, M4-D22):

- S-DOC-12: teks tidak perlu diubah. Notification Settings kini `Ported` (event `on_update`), jadi keluar dari
  himpunan `Unported` yang dijawab D-4.
- S-PERM-01, S-HTTP-02, S-HTTP-21, S-MISC-04: tidak disentuh S6b.
- Tabel pengecualian biaya ADR 0003: S-BOOT-29 sudah tercantum di U4b. S-BOOT-30 baru (M7 hardening) dan belum ada di
  tabel.

## Upstream map

Usulan teks untuk `docs/upstream-map.md` (diterapkan pemilik berkas):

- Baris "Boot Desk (`karat-desk::boot`)": ganti kalimat "Key DeskViews/sidebar/dock ... masih rekaman oracle
  (S-BOOT-01..16)" dan kalimat G1 tentang `custom_icon.py::get_symbols` dengan: "Key DeskViews, sidebar, dan dock
  dihitung per user sejak S6b N5 (`boot.py::load_desktop_data`, `desk/desk_views.py`, `desk/doctype/sidebar/sidebar.py`,
  `desk/doctype/dock/dock.py`, `boot.py::get_app_data`). Yang masih rekaman hanya `translate.py::get_messages_for_boot`
  (S-BOOT-14) dan `www/printview.py::get_print_style` (S-BOOT-16), masing-masing dengan guard per key. S6b N6:
  `core/doctype/custom_icon/custom_icon.py::get_symbols`/`to_symbol` (roxmltree ditambah serializer
  `xml/etree/ElementTree.py::tostring`/`_namespaces`/`_escape_cdata`/`_escape_attrib`), `boot.py::add_home_page`
  (`desk/desk_page.py::get`), `boot.py::get_notification_settings`, `boot.py::get_link_settings`
  (`desk/search.py::get_image_field`), `boot.py::get_letter_heads`, dan
  `website/doctype/web_form_request/web_form_request.py::get_request_forms_by_doctype`."
- Baris "Sidebar dan shell Desk": tambahkan "S6b N4: `desk/layers.py`, `desk/doctype/custom_sidebar/*` (layer situs dan
  user, mode anchor), `desk/doctype/dock/dock.py` (`resolve_dock`, mounted apps),
  `utils/modules.py::get_code_only_module_heirs`".
- Baris "Fixture v4: Notification Settings": tambahkan "port
  `desk/doctype/notification_settings/notification_settings.py::create_notification_settings`/
  `get_default_email_notification_types` dan controller `on_update` di `karat-doc::notification_settings` (S6b N6)".

## Temuan review G1

- **D-3** (CONFIRMED, minor): diperbaiki di commit N4. `sidebar_db.rs:module_sidebars_sama_dengan_korpus` kini
  membandingkan `code_only_module_heirs` lebih dulu, lalu `module_sidebars`, `entity_module`, `canonical_shell`,
  `home_shell`, `app_rail_host`, `dock`, `app_data`, dan `studio_apps` secara penuh untuk keempat user (Administrator,
  user_limited, user_perm, user_perm2). Cabang `continue` D-4 dihapus, dan pencacah `compared` wajib sama dengan
  jumlah user. Catatan: di fixture v4 ketiga user lama terkena lapisan situs `kt4-layer-3` (user_limited juga lapisan
  user `kt4-layer-2`), jadi sebelum N4 tidak satu pun dibandingkan; sejak N4 semuanya dibandingkan penuh
  (`--nocapture` mencetak "dibandingkan penuh", bukan lagi "D-4 sampai S6b N4").

## Catatan untuk tahap lain

- Komentar basi di berkas milik tahap lain, masih menyebut guard S-BOOT-01 atau S-BOOT-22:
  `crates/karat-perm/src/boot.rs:7`, `crates/karat-desk/src/misc/user_permission.rs:4`,
  `crates/karat-desk/src/nav/desktop_icons.rs:3`, `scenarios/write/api/csrf_user_desk.yaml:2`, `docs/deps.md` baris
  `sha2` (S-BOOT-01..16), dan `docs/difftest.md:1512` (boot hanya Administrator).
- S8 `crates/karat-desk/src/search/link.rs:get_image_field` memanggil `has_permission` tanpa `.quiet()`. Upstream
  `frappe.has_permission` meneruskan `print_logs=throw` ke `permissions.has_permission`, jadi bawaannya diam. Boot
  memakai salinan sendiri yang diam (`keys.rs:image_field`).
- `--only desk/` di karat-difftest juga memilih `write/desk/*` (cocok substring). Skenario `isolation: reset` tetap
  `TIDAK-DIJALANKAN` tanpa konfigurasi reset, tetapi berkas tahap lain yang gagal validasi ikut membuat run fatal.

## Jumlah baris produksi

Perkiraan plan bagian 8 untuk S6b: 1.600–1.800 baris produksi, 800 baris uji, ±7 skenario + 1 spec.

Realisasi N4, N5, dan N6 (`git show --numstat`):

- `crates/*/src`: +3.407 −310, bersih ±3.100. Di dalamnya ada ±650–800 baris uji unit (modul `tests` di `layers.rs`,
  `dock.rs`, `nav/keys.rs`, `custom_icon.rs`, `notification_settings.rs`, `snapshot.rs`).
- Produksi: ±2.300–2.450 baris, ±1,3–1,5× perkiraan (di bawah ambang 3×). Penyebab utamanya mode anchor `layers.rs`,
  `dock.rs` yang lebih besar dari perkiraan S6a, dan serializer ElementTree.
- Uji di `tests/`: +3.467 −124, sebagian besar korpus JSON oracle.
- Skenario dan spec: 6 skenario + 1 spec.
