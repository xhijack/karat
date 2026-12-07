# Changelog

## Unreleased

### M0
- Workspace Cargo 14 crate, `karat serve` menjawab `/api/method/ping` (FR-CLI-1, sebagian).
- Upstream dipatok ke frappe v16.63.1 (`scripts/fetch-upstream.sh`, UPSTREAM.md).
- Oracle docker compose + app `karat_fixtures`.
- Kerangka `karat-difftest`: memuat skenario YAML, melaporkan pending.
- `karat serve`: log JSON dengan satu span per request (NFR-4), berhenti rapi pada SIGINT/SIGTERM (NFR-3).
- Playwright: skenario slice Desk M1 dan perekam HAR; `scripts/har-to-contract.py`.
- Oracle hidup (`make oracle-up`, idempoten), `fixtures/snapshot.sql.gz`, `docs/desk-contract.md`
  dari HAR (208 request, 18 endpoint backend, socket.io). Slice Desk M1 lulus terhadap oracle.

### M1 (selesai teknis, menunggu keputusan Gate 1)

Acceptance M1 lulus di CI lokal (`scripts/ci.sh full`, ADR 0001): Playwright `desk-slice` terhadap Karat dan
oracle dengan nol error console dan nol 5xx, difftest `--milestone M1` dan self-check hijau. Laporan:
[docs/gate1.md](docs/gate1.md).

FR yang selesai untuk slice M1 (penuh atau sebatas slice; sisanya terdaftar sebagai stub per milestone):

| FR | Status M1 |
| --- | --- |
| FR-SITE-1, FR-SITE-2, FR-SITE-3, FR-SITE-4 | Selesai (config TTL 60 detik: S-HTTP-14) |
| FR-API-3, FR-API-4, FR-API-5 | Selesai untuk v1; v2 dan modul Python yang tidak di-port D-4 (S-HTTP-02, S-HTTP-09) |
| FR-API-6 | Bagian `/assets/**` dan file publik site; `/private/files` M4 (S-HTTP-06) |
| FR-AUTH-1, FR-AUTH-4, FR-AUTH-5 | Login, cookie, CSRF, verifikasi pbkdf2/argon2 (DEV-7); hook login dan Activity Log stub (S-AUTH-01..10) |
| FR-AUTH-2 | `tabSessions` + cache in-process (D-1, D-14); Redis di M2 |
| FR-META-1, FR-META-4 | Loader meta dan `getdoctype` identik dengan oracle (339 DocType); cache tanpa invalidasi lintas proses (S-META-01) |
| FR-DB-1, FR-DB-3, FR-DB-4, FR-DB-5 | Dasar mesin query satu tabel (compat/qb); join, child, operator lanjutan M2 (S-QUERY-02) |
| FR-DOC-1, FR-DOC-3, FR-DOC-7, FR-DOC-9, FR-DOC-10 | `get_doc`/`insert`/`save` dokumen tanpa controller, validasi dasar, autoname hash, Version, `flt`/`cint`/`rounded`; submit/cancel/delete dan autoname lain M3 (S-DOC-01..11) |
| FR-DESK-1, FR-DESK-2 | `/login`, `/desk`, boot (key DeskViews/sidebar/dock dari rekaman ber-guard S-BOOT-01..16) |
| FR-DESK-3 | `getdoctype`, `getdoc`, `savedocs` aksi Save; Submit/Cancel/Update M3 (S-DOC-11) |
| FR-DESK-4 | `reportview.get/get_list/get_count`, `get_list_settings`, `user_settings`; group-by sidebar dan Report Builder M4 |
| FR-RT-1 | `/socket.io` namespace per site dan autentikasi cookie; event M4 (S-RT-01) |
| FR-CLI-1 | `karat serve` (bind ganda, graceful shutdown); `worker`/`schedule` M5 |

Tahap S9 (integrasi dan penutupan):
- `frappe.desk.doctype.route_history.route_history.deferred_insert` (FR-DESK-1): Desk memanggilnya 10 detik setelah
  route list (`router_history.js`), jadi user yang diam di list atau form sebelumnya mendapat 501 dan error console.
  Port `route_history.py:deferred_insert` + `deferred_insert.py` (antrean in-process tanpa `save_to_db`, S-MISC-04),
  `karat_core::json::{orjson_loads, parse_json}` (`utils/data.py:parse_json`, DEV-16), `ExcType::OrjsonJSONDecodeError`,
  `ParamType::StrOrListOfDict`. Skenario `desk/route_history`.
- Stub ber-milestone M1 dihapus: S-HTTP-01 (`GuestSession`; `SessionLayer` kini wajib), S-HTTP-07 (fallback D-4
  halaman web; renderer `WebMatch::Any` kini wajib), S-BOOT-21 (boot memakai serializer `karat-doc`).
- Registri stub dan kode sinkron dua arah (komentar `STUB` untuk S-HTTP-13/14/15); DEV-3 dicabut (D-11);
  `docs/upstream-map.md` dikoreksi (C16); `docs/deps.md` dirapikan.

### M2 (berjalan): perbaikan temuan review M1, batch 1

- RF2-1 (FR-SITE-3): cache Single dan `installed_apps` yang dingin dibaca lewat transaksi request; satu request
  tidak lagi memegang dua koneksi pool (16 request bersamaan setelah restart dulu macet 30 detik lalu 500).
- SEC-2, SEC-1 (FR-API-5, FR-API-3): `clean_html`, `has_html_tags`, dan `make_form_dict` linear (DoS CPU Guest).
- DOC-3, DOC-1 (FR-DOC-10): `flt`/`cint` menerima digit dan spasi Unicode seperti `float()`/`int()` Python;
  float tak hingga/NaN ditolak 500 `MySQLdb.ProgrammingError` seperti `Float2Str`. Skenario `desk/savedocs_numbers`.
- QRY-2 (FR-DB-1, FR-PERM-5): child table dengan `parent_doctype` dijawab D-4 (S-QUERY-01), bukan kolom dibuang
  diam-diam. Skenario M2 `read/reportview_parent_doctype`.
- RF2-3 (FR-API-5): deadlock dan lock wait timeout menjadi `QueryDeadlockError`/`QueryTimeoutError`; error DB lain
  stub S-HTTP-16.
- RF2-2, SEC-5 (FR-SITE-3): siklus request di task sendiri (klien putus tidak me-rollback), server hyper dengan
  batas waktu header/body/respons seperti nginx oracle (DEV-17).
- SEC-4 (FR-DESK-1): `route_history.deferred_insert` mengiterasi malas; antrean `deferred_insert` dibatasi byte.
- Susulan batch 1 (ID dari putaran review yang sama, bukan temuan batch 2 yang bernomor serupa): span NFR-4 untuk
  semua request dan query di luar transaksi (DOC-8, NFR-4); `home_page` login menurut `creation DESC` Role (DOC-5,
  FR-AUTH-1); guard S-BOOT-01..16 dihitung ulang setiap boot (DOC-2/BOOT-1, FR-DESK-2); guard S-MISC-02 memeriksa
  baris Translation (DOC-1, FR-DESK-1); `getdoc` `name` divalidasi `str | int` seperti pydantic (DOC-10, FR-DESK-3).

### M2 (berjalan): perbaikan temuan review M1, batch 2

Sisa 17 temuan (`target/review-m1-remaining.json`); QRY-1, QRY-4, DOC-8 (kelas error MySQLdb) dibawa ke tahap S1/S5.

- RF2-5, RF2-6 (FR-API-3): body form urlencoded dengan UTF-8 rusak diabaikan seperti parser silent Werkzeug; body
  JSON diterima sampai 1024 tingkat seperti `orjson.loads` (`karat_core::json::loads_depth_limited`, thread
  ber-stack besar untuk teks dalam). Skenario `read/lifecycle_body_depth`.
- SEC-3 (FR-AUTH-2): lapisan nginx menimpa `X-Forwarded-For` dengan `$remote_addr` (realip hanya dari
  `127.0.0.1`), jadi `session_ip`/`last_ip` tidak bisa dipalsukan klien.
- SEC-6 (FR-API-6): file statis dialirkan per 64 KiB (Range dan GET penuh), memori tetap seperti `sendfile` nginx.
- RF2-4 (NFR-3): `serve` menunggu siklus request dan pekerjaan after-response (`Session.update`) sebelum keluar,
  paling lama 30 detik seperti `graceful_timeout` gunicorn (`karat_http::tasks`).
- RULE-DOC-4 (FR-SITE-3): `rate_limit` di config site dijawab D-4 (S-HTTP-13), bukan dilayani tanpa batas;
  `SiteConfig::truthy` mengikuti `bool()` Python.
- QRY-3, QRY-5 (FR-DB-1, FR-DESK-4): `cint` tanpa saturasi untuk LIMIT/OFFSET (di atas 2^64-1 D-4 S-QUERY-02, kelas
  MySQLdb milik S5); filter integer 2^63..2^64-1 diikat `BIGINT UNSIGNED`. Underscore dan digit Unicode sudah
  tertutup DOC-3. Skenario `read/reportview_big_ints`.
- DOC-4 (FR-DOC-6): `str.strip()` Python (`pystr::py_strip`, termasuk `\x1c`-`\x1f`) untuk mandatory, Select,
  unique, `validate_name`. Skenario `desk/savedocs_strip`.
- DOC-6 (FR-DOC-6): `get_datetime` nilai bukan teks seperti upstream (None, list `TypeError`), bukan D-4. Skenario
  `desk/savedocs_datetime_types`.
- DOC-9 (FR-DOC-1): key klien yang menutupi method `Document` atau event `run_method` dijawab `TypeError` di posisi
  panggilan upstream (`karat_doc::shadow`, urutan direkam dari oracle). Skenario `desk/savedocs_shadow_keys`.
- DOC-2 (FR-DESK-3): nama DocType beda huruf/spasi dijawab `ImportError` seperti `import_controller`. Skenario
  `read/getdoc_doctype_case`. Test `form::load::tests::name_dari_argumen` yang gagal sejak DOC-10 diperbaiki.
- DOC-7 (FR-DOC-6): nilai Link bukan `str | int` dijawab `AssertionError` dengan `str()` Python; urutan Link lalu
  Dynamic Link. Skenario `desk/savedocs_link_types`.
- DOC-5 (disputed, FR-API-5): pesan respons untuk bahasa selain `en` didaftarkan stub S-MISC-05 (M7, SPEC menunda
  terjemahan) dengan WARN; perilaku tidak berubah.
- RULE-DOC-7 (disputed, D-5): komentar `STUB` per ID untuk S-BOOT-01..16, Lokasi S-QUERY-01/02 dilengkapi, test
  `karat-cli/tests/stub_registry.rs` memeriksa registri dan kode dua arah.
- RULE-DOC-6: draft [ADR 0003](docs/adr/0003-stub-m1-melewati-m4.md) untuk 26 stub M1 yang dijadwalkan melewati
  acceptance M4 (menunggu keputusan user).
- RULE-SEC-1: sudah tertutup SEC-4 (antrean `deferred_insert` dibatasi 64 MiB per DocType; dicek ulang: 60 POST 5 MB
  membuat RSS mendatar di ±220-280 MB, tidak naik linear).

### M1 (riwayat tahap)
- Siklus request `frappe/app.py:application` di `karat-http` (FR-SITE-2, FR-SITE-3, FR-SITE-4, FR-API-3,
  FR-API-4, FR-API-5): resolusi site (`X-Frappe-Site-Name` lalu Host, 404 HTML Werkzeug), `form_dict` persis
  `make_form_dict`, cabang `cmd`, method registry (MethodSet dengan QUERY, `allow_guest`, binding argumen
  `get_newargs` + validasi tipe), amplop respons, body error v1/v2, `Cache-Control` default, flush cookie,
  OPTIONS, batas body 25 MiB, transaksi per request dengan `commit_and_chain` (D-13), titik pasang
  `SessionLayer` dan halaman web. Stub `S-HTTP-01..15`, deviasi DEV-6.
- `karat-core`: encoder `orjson_dumps`/`as_json_compact`/`as_json`/`py_json_dumps` (D-11) dan
  `format_timedelta` diuji terhadap fixture Python oracle; `ExcType` dari `frappe/exceptions.py`; `msgprint`/
  `throw`/`_server_messages`; `Ctx`; `Clock` dengan zona IANA (`jiff`, D-2); `CookieManager`; `AppFiles` (D-3).
- `karat serve --bind` berulang + `KARAT_BIND` (default `127.0.0.1:8021` dan `[::1]:8021`, D-10), `--sites`,
  `--assets`, `--apps`; composition root memanggil `register()`/`routes()` crate fitur.
- `karat-auth` (FR-AUTH-1, FR-AUTH-2, D-7, D-14, tahap S2): `SessionLayer` nyata menggantikan stub
  S-HTTP-01 di `karat serve`. Login `POST /api/method/login` (JSON, form, `cmd=login` di path mana pun, juga
  GET) dengan urutan `LoginManager` upstream, `find_by_credentials`, verifikasi passlib, 401 tanpa cookie;
  sesi `tabSessions` (sid sha256, `sessiondata` `as_json_compact`) + cache in-process, resume cache lalu DB,
  `session_expired`, `Session.update` setelah respons (ambang 600 detik, `_update_in_cache`); cookie
  `sid`/`system_user`/`full_name`/`user_id`/`user_image`/`user_lang` dengan dedup dan sliding `Max-Age`;
  CSRF (`validate_csrf_token`, `get_or_create_csrf_token` untuk `/desk`); logout nyata
  (`frappe.handler.logout`); `frappe.auth.get_logged_user`; `get_language`. Stub `S-AUTH-01..10`, deviasi
  DEV-7, DEV-8. Skenario `scenarios/auth/` (login, sesi kedaluwarsa, logout Guest, CSRF).
- Hooks app sebagai manifest statis (D-12, gaps G3, tahap S3): `karat-sdk::hooks` berisi port `hooks.py`
  frappe dan karat_fixtures, digabung seperti `frappe/__init__.py:_load_app_hooks`/`append_hook`, diuji sama
  persis (nilai, tipe, urutan key) dengan dump `frappe.get_hooks()` oracle. `override_whitelisted_methods`
  dipasang ke `Registry`.
- Lapisan nginx dan aset statis (FR-API-6 bagian `/assets`, www §2.13, tahap S3): `karat_http::nginx`
  (`/assets/**` dari `KARAT_ASSETS`, rewrite slash akhir/`.html`/`index.html` 301, `/protected/` 404, file
  publik site, `Content-disposition` `/files/*.html|svg|xml`, lima header keamanan) dan
  `karat_http::static_files` (MIME `mime.types`, `ETag`, `Last-Modified`, 304 exact, 412, Range 206/416 dan
  multipart, HEAD, 405). Deviasi DEV-10 (gzip, `Server`, reason phrase).
- Halaman web (FR-DESK-1, tahap S3): `karat_desk::www` merender template upstream dari `KARAT_APPS` dengan
  minijinja (override `templates/web.html`), `/login` (Guest: HTML identik byte demi byte dengan oracle, boot
  web, `Link` preload; sudah login: 301 `sanitize_redirect`), `/` Guest, `/website_script.js` (heuristik
  `Cache-Control: public` 10 menit), `/desk` dan `/desk/*` (Guest: 301 ke `/login?redirect-to=`; user:
  shell `www/desk.html` + CSRF dengan commit, boot menunggu tahap boot), redirect `website_redirects`
  `/app*` dan `route_redirects`. Stub `S-WWW-01..13`, deviasi DEV-9 (Flow launcher, D-9). Skenario
  `scenarios/www/` (7 skenario, 34 langkah) dan project Playwright `www`.

- Meta (FR-META-1, FR-META-4, sebagian FR-DESK-3, tahap S4): `karat-core::meta` (`DocMeta`, `MetaRow`,
  `_serialize`) dan `karat-meta` (loader `Meta.process`: lima child table, Custom Field, Property Setter + `cast`,
  `sort_fields`, Custom DocPerm, link/action/state custom + `*_order`, `is_large_table`; `FormMeta` dengan
  `__js`/`__css`/`__list_js`/... dari `KARAT_APPS`, regional, hook `doctype_js`, `render_include`, `__templates`,
  Client Script, Print Format, Workflow, `form_grid_templates`, `__dashboard`, Kanban; cache per site D-1).
  `get_meta_bundle` identik byte demi byte dengan oracle untuk 339 DocType. Method `getdoctype`,
  `get_list_settings`, `user_settings.get/save` (QUERY, `json.dumps` Python, merge dangkal). SQL dinamis lewat
  sea-query (`karat_db::qb`, D-6). Registry: `ParamType::IntOrBool`, `Param::with_default`. Stub
  `S-META-01..08`, `S-DESK-01`, deviasi DEV-11. Skenario `read/getdoctype_variants`, `read/user_settings`,
  `read/meta_guest`.
- Mesin query list dan list view Desk (FR-DESK-4 bagian list, dasar FR-DB-1, FR-DB-3, FR-DB-4, FR-DB-5, tahap
  S7): `karat_db::query` port `database/query.py:Engine.get_query` (mode compat dan qb, gaps C10; field kolom,
  alias, `` `tabX`.`f` ``; filter list/dict/skalar dengan `= != < > <= =< >= => like not like in not in is
  between`, IFNULL compat, `_assign` LIKE ber-ESCAPE, `or_filters`; ORDER BY default meta/eksplisit/kosong,
  GROUP BY kolom, LIMIT/OFFSET, DISTINCT) dan `model/qb_query.py:DatabaseQuery.execute` (argumen lama,
  `_comment_count`, `frappe.get_all`), SQL sea-query dengan nilai bind. Method `frappe.desk.reportview.get`
  (`compress`, `user_info`), `get_list`, `get_count` (`SET STATEMENT max_statement_time`, `Cache-Control`
  private) dengan `get_form_params` persis (`parse_json`, `validate_fields` dengan port bentuk kolom
  `sql_metadata`, `validate_filters`). Stub `S-QUERY-01..03`, deviasi DEV-12. Skenario
  `read/reportview_filters`, `read/reportview_options`, `read/reportview_errors`; `desk/list_view`,
  `read/reportview_get`, `read/get_list`, `read/get_count` lulus terhadap Karat.

- Boot payload dan shell `/desk` (FR-DESK-1, FR-DESK-2, tahap S5): `karat_desk::boot` port `sessions.py:get` dan
  `boot.py:get_bootinfo` (urutan key upstream, encoder `orjson_dumps`): `user` dengan `roles` dan 17 list
  `build_permissions`, `defaults`/`sysdefaults` (`get_defaults_for`, `is_setup_complete`), `user_info`, `docs`
  (Print Settings, meta Page + Has Role, Country, Currency), `navbar_settings`/`notification_settings`
  (`as_dict(no_nulls)`), config, hooks, `assets_json`/`ui_islands`, `versions`, cabang `last_known_versions`
  NULL (gaps C6, ter-commit bersama CSRF), dan key kondisional lain dihitung dari DB. Key DeskViews/sidebar/
  dock/workspace, `__messages`, `timezone_info`, `print_css` dari rekaman oracle ber-guard
  (`scripts/record-boot.sh`, S-BOOT-01..16). `/desk` Administrator identik dengan oracle setelah normalisasi
  boot (selisih hanya urutan list `set()`). Stub `S-BOOT-01..16`, `S-BOOT-18..26`; `S-WWW-12` dihapus.
  karat-difftest: akar `boot`/`shell` dan `db_check.columns`. Skenario `www/desk_boot`; `auth/csrf` kini lulus
  terhadap Karat.
- Realtime dan endpoint pendukung Desk (FR-DESK-1, D12 SPEC, tahap S6): `karat-realtime` memasang `/socket.io`
  (socketioxide 0.19.1: engine.io v4 polling + upgrade websocket, handshake seperti socket.io 4.8.4 oracle) dengan
  namespace dinamis `/<site>`, middleware CONNECT port `realtime/middlewares/authenticate.js` (teks penolakan
  persis, Origin gaya `frappe/realtime/auth.py`), identitas dari lapisan sesi `karat-auth`, room `user:`/`website`/
  `all`; event client diterima tanpa emit (S-RT-01). Method nyata `get_session_default_values` (string JSON),
  `frappe.desk.desk_page.getpage` (Page + `roles` + cek role + aset file page, `Frappe UI`, hook `page_js`; Jinja
  `desktop` dari rekaman ber-guard) dan `get_notification_logs` (`frappe.get_list` + `add_user_info`). Stub
  `S-RT-01..02`, `S-MISC-01..03`, deviasi DEV-13, DEV-14. Skenario `read/getpage_variants`, `read/misc_guest`,
  `read/notification_logs_variants`, `read/session_default_values_variants`, `read/getpage_guest_not_found` (M2);
  `desk/after_desk_load`, `desk/login` langkah 3 kini lulus terhadap Karat. Playwright `desk-realtime.spec.ts`.
- Dokumen dan form Desk (FR-DESK-3, dasar FR-DOC-1/3/6/7/9/10, tahap S8): crate `karat-doc` dengan serializer
  umum `get_valid_dict`/`as_dict` (urutan `valid_fields`, koersi per fieldtype, `no_nulls` untuk `getdoc`, null
  dipertahankan untuk `savedocs`, child table, Single), `load_from_db`, `Document.insert`/`_save` (template
  `new_doc`, `set_user_and_timestamp` zona sistem 6 digit mikrodetik, `check_if_latest` `FOR UPDATE`,
  `_validate_links` dengan kanonisasi, autoname hash persis, mandatory/Select/panjang/non-negative/set-once,
  D-8, `db_insert`/`db_update` sea-query dengan ulang tabrakan hash), Version (`get_diff` semantik Python,
  `format_value`/`fmt_money`/`format_date`, `as_json_compact`), `flt`/`cint`/`rounded`. Method
  `frappe.desk.form.load.getdoc` (docinfo 23 key dari query nyata, `_link_titles`, `name=new` -> `[]`) dan
  `frappe.desk.form.save.savedocs` (action Save, `localname`, pesan "Saved"). `get_list_settings` memakai
  serializer umum (`S-DESK-01` dihapus). Stub `S-DOC-01..11`, deviasi DEV-15. Skenario `desk/savedocs_values`,
  `desk/savedocs_errors`, `read/getdoc_variants`; `desk/savedocs`, `read/getdoc` lulus terhadap Karat termasuk
  `db_check` `tabKT Simple` dan `tabVersion`, dan Playwright `desk-slice` lulus terhadap Karat.
### Infrastruktur
- `serde_json` 1.0.156 -> 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, terbit 6 Des 2026; tahap CI `audit`
  gagal sejak advisory DB diperbarui).
- CI lokal menggantikan GitHub Actions (ADR 0001): `scripts/ci.sh`, `make ci`, `make ci-full`, hook
  `pre-push` lewat `make hooks`. `.github/workflows/ci.yml` dihapus.
- M1 S0: runner difftest nyata (`karat-difftest`: login per sisi, normalisasi SPEC + gaps §6, `db_check`,
  self-check, milestone gerbang), suite `scenarios/desk` dan `scenarios/read` untuk endpoint slice,
  `scripts/difftest.sh` (pulihkan snapshot, Karat :8022), `scripts/e2e-karat.sh` (Karat :8021 dual-stack,
  Playwright `reach` + `desk`), tahap CI `difftest` dan `e2e-karat`. Lihat `docs/difftest.md`.

### Catatan M0 untuk M1
- Desk v16.63 memanggil `frappe.desk.reportview.get` dan `frappe.model.utils.user_settings.save`
  dengan HTTP method `QUERY`, bukan GET/POST. Router Karat harus menerima method ini.
- Route form memuat prefix modul: `/desk/karat-fixtures/kt-simple/<name>`.
- Setup wizard harus selesai di site, kalau tidak Desk membelokkan semua rute ke setup-wizard.
