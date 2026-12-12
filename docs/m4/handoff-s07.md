# Serah terima M4 tahap S7 (gelombang 1): mesin website minimum, FR-API-8, `SessionBootFailed`

Lingkup: plan.md bagian 3.2 "S7", M4-D7 (U3), www.md W1–W13. Port pribadi 18307 (proses kedua 18407), DB
`karat_m4s07`. Semua sudah dibersihkan (bagian 9).

## 1. Commit

| Commit | Isi |
| --- | --- |
| `ab6a83d` | Tipe respons `Binary`/`Download`/`Raw`/`Redirect` dan `respond_as_web_page` (`karat-http::response`, M4-D1) |
| `7fb9e1a` | ORCH atas nama S7: baris `docs/m4/owners.tsv` untuk `crates/karat-http/tests/router.rs` |
| `c4d1eb2` | Mesin website minimum: `TemplatePage` sempit, `NotFoundPage`, `NotPermittedPage`, `ErrorPage` HTML di `app.py:handle_exception`, `message`, `/me`, `/logout`, Website Route Meta, boot web user login, `SessionBootFailed`; registri S-HTTP-04/S-WWW-01/07/10/S-BOOT-26 dihapus, S-WWW-12 baru, S-WWW-05/09 ditulis ulang |
| `bdad223` | FR-API-8: `web_logout`, `send_login_link` (POST D-4, S-AUTH-15), `frappe.sessions.clear`, skenario wajib-POST |
| `97a0cb9` | Skenario halaman website dan `ErrorPage`; DEV-31, DEV-32 |
| `7e0a3ca` | Draf spec Playwright `www-user-limited`, `www-website-user`, `www-session-expired` (`@M4`) |

## 2. Antarmuka nyata

Signature `interfaces.md` bagian 5 cocok dengan HEAD (dicek ulang sebelum serah terima).

### `karat_http::response` (`crates/karat-http/src/response.rs`)

- `Binary`, `Download`, `Raw`, `Redirect`: tipe respons `frappe.response.type` (`utils/response.py:build_response`);
  dipakai S9, S10, S11.
- `respond_as_web_page(ctx, title, html, WebPageOpts)`: `__init__.py:respond_as_web_page`, mengisi `WebLocal`
  (`message_title`, `message`, `message_success`, `no_cache`, `context`) lalu `response.type = page` atau `redirect`.
- `PageRequest::{Route { route, http_status_code }, Error { http_status_code, title, message, traceback }}` dan
  `take_page_request(ctx)`: permintaan render dari pipeline ke renderer website.
- `not_implemented_page(&FrappeError) -> Response`: halaman HTML 501 minimal berisi pesan `Karat M1:` untuk D-4 di
  jalur HTML. Tidak dibungkus `ErrorPage`, supaya D-4 tetap terlihat sebagai 501.

### `karat_http::pipeline` (`crates/karat-http/src/pipeline.rs`)

- `handle_exception`: cabang non-JSON `app.py:handle_exception`. `NotImplementedError` ke `not_implemented_page`; selain
  itu `html_error_page`.
- `html_error_page`: status 401/403/404 dan judul/pesan ErrorPage per status, lainnya "Server Error"/"Uncaught
  Exception". `SessionStopped` ke halaman `message` 503 (`utils/response.py:handle_session_stopped`). 429 tetap uncaught.

### `karat_desk::www` (`crates/karat-desk/src/www/`)

- `mod.rs`:
  - `get_response(ctx, path, http_status_code)`: `website/serve.py:get_response`.
  - `handle_exception(ctx, err, endpoint)`: `website/serve.py:handle_exception` dengan
    `permissions.py:handle_does_not_exist_error`.
  - `resolve`, `resolve_from_map` (pencocok aturan werkzeug: `parse_rule`, `match_rule`, `merge_slashes`), dan probe
    `probe_before_template`/`probe_after_template` (D-4 S-WWW-12): `path_resolver.py:PathResolver.resolve`,
    `resolve_path`, `resolve_from_map`, `_is_frappe_test_fixture`.
  - `Prefetch`, `template_context_with`, `get_abbr` (`utils/data.py:get_abbr`). minijinja sinkron, jadi
    `frappe.db.get_single_value` dan `frappe.utils.get_user_info_for_avatar` diambil lebih dulu.
- `template_page.rs`:
  - `Ported` (endpoint M4-D7: `404`, `error`, `message`, `logout`, `me`), `TemplatePage`, `template_page`,
    `render` (`template_page.py:TemplatePage.render`/`get_html`/`update_context`/`set_missing_values`/`set_user_info`).
  - `not_found` (`not_found_page.py`), `not_permitted` (`not_permitted_page.py`), `error_page`, `ErrorInit`,
    `error_init_from`, `ExceptionAttrs` (`error_page.py`).
  - `metatags_for`, `website_route_meta` (`metatags.py:MetaTags`, `set_metatags_from_website_route_meta`).
  - `can_cache` (`website/utils.py:can_cache`; tanpa cache HTML, DEV-32), `user_info_for_avatar`.
  - `/error` tanpa `http_status_code` mencetak literal `{{ http_status_code }}`, meniru `DebugUndefined` Jinja oracle.
- `page.rs`: `not_found`, `not_permitted`, `error_page(ctx, ErrorPageArgs)`, `Page` (kontrak M4-D1 untuk tahap lain).
- `desk.rs`: `session_boot` membungkus error boot menjadi `SessionBootFailed` (`www/desk.py:get_session_boot_failed_error`,
  judul migrasi bila MariaDB 1146/1054); `is_schema_out_of_date` (`www/desk.py:is_schema_out_of_date`).
- `settings.rs`: `get_boot_data` untuk user login (`website/utils.py:get_boot_data`: `is_desk_apps`, `default_path`,
  `is_fc_site`); `is_fc_site`, `fc_site_conf` (`frappecloud_billing.py:is_fc_site`).
- `env.rs`: filter `e`/`escape` lewat `markup_escape`.

### `karat_auth::login` (`crates/karat-auth/src/login.rs`)

- `web_logout(ctx)`: `handler.py:web_logout` (logout, commit, `respond_as_web_page("Logged Out", ...)` hijau).
- `send_login_link(ctx) -> FrappeError`: STUB S-AUTH-15 (D-4 di kedua cabang `login_with_email_link`).
- `sessions_clear(ctx)`: `sessions.py:clear` (`update_session` paksa, `clear_user_cache`, pesan "Cache Cleared").
- `register_web_methods(reg)`: `frappe.handler.web_logout` (POST, `allow_guest`, alias `web_logout`),
  `frappe.www.login.send_login_link` (POST, `allow_guest`, `email: str`, `redirect_to: str | None`),
  `frappe.sessions.clear` (metode bawaan). `karat-auth/src/lib.rs` hanya menambah satu baris pemanggilan.

## 3. Cara uji

```sh
cargo clippy -p karat-desk -p karat-auth -p karat-http --all-targets -- -D warnings
cargo test -p karat-desk -p karat-auth -p karat-http
# Uji DB (DB pribadi dari snapshot):
KARAT_DB=karat_m4s07 KARAT_SITES_DIR=var/sites-karat_m4s07 scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s07 cargo test -p karat-desk -p karat-auth
KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry
# Skenario (oracle hidup, tanpa pemulihan, di bawah kunci bersama; Karat pribadi di 18307):
source scripts/harness.sh; oracle_lock_shared
target/debug/karat-difftest scenarios --self-check --only www/ \
  --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2'
target/debug/karat-difftest scenarios --only www/ \
  --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2' \
  --karat-url http://127.0.0.1:18307 --karat-sites var/sites-karat_m4s07
# E2E draf (oracle):
scripts/e2e-oracle-local.sh --project=www --grep @M4
```

## 4. Skenario

13 skenario baru di `scenarios/www/`. Semuanya lulus self-check oracle (13/13) dan oracle vs Karat pribadi (13/13,
satu langkah DEV-32). Delapan skenario `www/` lama tetap lulus.

| Skenario | Isi |
| --- | --- |
| `guest_pages` | Guest: `/me` dan `/profile` 403 NotPermittedPage, `/logout`, `/message` (`clean_html`), `/error` langsung (`DebugUndefined`), `/404`, fixture `_test` tanpa `developer_mode`, `/index`, HEAD, POST |
| `not_found` | Path tak dikenal 404 `NotFoundPage` per metode; langkah 2 `deviation: DEV-32` (oracle mengembalikan HTML 404 dari cache) |
| `website_user_pages` | `user_website`: `/` = `me`, `/me` (Website Route Meta di fixture v4), `/profile`, `/me.html`, `/logout`, `/message`, `/404`, `/error`, `/login` dialihkan ke `me` |
| `desk_website_user` | Website User `/desk` selalu HTML 403, termasuk Accept JSON dan XHR (W1, V15), POST, HEAD, `/app/x` |
| `error_page`, `error_page_user`, `error_page_admin` | `ErrorPage` HTML dari `app.py:handle_exception` (Accept `text/html`, HEAD): 400 CSRF, 401 Session Expired, 403, 404 dengan traceback, 417 |
| `post_only_get_guest`, `post_only_get_user` | FR-API-8 sisi tolak GET untuk keenam endpoint E-19 |
| `web_logout`, `web_logout_user`, `web_logout_csrf_admin` | Sisi POST `web_logout` dan `logout` (Guest, `user_perm`, CSRF Administrator, `/?cmd=web_logout`) |
| `sessions_clear` | `frappe.sessions.clear` (POST, GET, v2; sesi tetap hidup) |

Langkah yang membaca halaman yang mungkin di-cache oracle memakai query string (mis. POST di `not_found` memakai
`query: {x: "1"}`) supaya tidak membaca cache `website_page` request lain.

Draf E2E (`e2e/tests/www-*.spec.ts`, `@M4`, mandiri tanpa `helpers.ts`): lulus 3/3 terhadap oracle pada run tunggal
(dua kali). Penjaga counter selalu melaporkan counter tidak bergeser. Lihat bagian 8 untuk kegagalan sesekali.

## 5. Registri

Tidak ada baris milik banyak tahap yang diubah S7. Semua perubahan ada di baris milik S7 (commit `c4d1eb2`,
`bdad223`, `97a0cb9`), untuk dicocokkan G1:

- Dihapus: S-HTTP-04 (halaman error HTML), S-WWW-01 (routing statis, diteruskan S-WWW-12), S-WWW-07 (boot web user
  login), S-WWW-10 (Website Route Meta), S-BOOT-26 (`SessionBootFailed`).
- Baru: **S-WWW-12** `Permanen (SPEC.md:74)`, kelas D-4 (path website di luar M4-D7; probe superset kondisi upstream,
  jadi path yang bisa dirender tidak pernah diam menjadi 404). **S-AUTH-15** "M5, M6", kelas D-4 (POST
  `send_login_link` di kedua cabang).
- Ditulis ulang: **S-WWW-05** "Saat app" (D-12, `docs/m1/decisions.md:23`); **S-WWW-09** label usulan pengecualian
  biaya bernama U4b (dependency `fancy-regex` dan semantik `re.match`), keputusan user di Gate 2.
- Tidak disentuh: S-WWW-02/04 (milik S14, U4a), S-WWW-03, S-WWW-11.
- Deviasi baru: DEV-31 (hanya rujukan ke S-WWW-12) dan DEV-32 (HTML website tidak di-cache; dirujuk
  `www/not_found#2`).

## 6. Upstream map

Usulan baris [docs/upstream-map.md](../upstream-map.md), digabung gerbang:

- Baris "Halaman web dan aset (`karat-desk::www`, `karat-http::nginx`)": tambahkan "Website minimum M4 S7:
  `website/serve.py::get_response`/`handle_exception`, `path_resolver.py::resolve_from_map`/`_is_frappe_test_fixture`
  (aturan werkzeug `website_route_rules`), `page_renderers/template_page.py` (`render`, `get_html`, `update_context`,
  `set_missing_values`, `set_user_info`), `page_renderers/{not_found_page,not_permitted_page,error_page}.py`,
  `www/{404,error,message,logout,me}.py::get_context`, `website_components/metatags.py::MetaTags`
  (`set_metatags_from_website_route_meta`), `website/utils.py::can_cache` (tanpa `cache_html`, DEV-32),
  `utils/data.py::get_abbr`/`get_user_info_for_avatar`, `__init__.py::respond_as_web_page`, `app.py::handle_exception`
  (cabang HTML), `utils/response.py::handle_session_stopped`, `permissions.py::handle_does_not_exist_error`. Sisa:
  S-WWW-12 (Permanen), S-WWW-02..05/09/11".
- Baris "Boot Desk (`karat-desk::boot`)" atau "Boot dan Desk": tambahkan `www/desk.py::get_session_boot_failed_error`/
  `is_schema_out_of_date` dan `website/utils.py::get_boot_data` (user login),
  `integrations/frappe_providers/frappecloud_billing.py::is_fc_site`.
- Baris "Auth dan session": tambahkan `handler.py::web_logout`, `sessions.py::clear`, dan `www/login.py::send_login_link`
  (hanya registrasi dan validasi argumen; badan D-4 S-AUTH-15).
- Rujukan E2E (bukan port): `public/js/frappe/ui/toolbar/toolbar.js` (menu user, Reload memanggil
  `frappe.sessions.clear`), `desk.js` (logout), `request.js` (dialog sesi kedaluwarsa).

## 7. Untuk tahap berikutnya

- **G1**: jalankan `scenarios/www/**` terhadap fixture v4 (F-23). Route `me` baru punya Website Route Meta di v4
  (`description`, W12), jadi `website_user_pages` dan `guest_pages` baru menguji meta tag itu sesudah v4 ada di kedua
  sisi. Gabungkan juga baris upstream map bagian 6.
- **S6b**: boot user non-Administrator di `/desk` masih D-4 (S-BOOT-22..). `www-user-limited.spec.ts` dan
  `write/api/csrf_user_desk` baru bisa lulus terhadap Karat sesudahnya. `SessionBootFailed` sudah dibungkus di
  `www/desk.rs:session_boot`, jadi S6b cukup mengembalikan error boot apa adanya.
- **S9, S10, S11**: pakai `karat_http::response::{Binary, Download, Raw, Redirect}` dan
  `karat_desk::www::page::not_found` untuk `/files` yang hilang (`try_files`). Respons HTML 404 dari renderer lain
  lewat `respond_as_web_page` atau `PageRequest::Route { route: "404", .. }`.
- **S16**: verifikasi bagian W1 yang butuh boot.
- **`crates/karat-http/tests/router.rs`** (baris owners S7): `body_error_dan_traceback` kini mengharapkan 501 HTML
  "Karat M1: halaman web uji", karena renderer uji di sana D-4. Pemilik berikutnya menyesuaikan bila renderer uji
  berubah.

## 8. Catatan lingkungan

- E2E kadang gagal (403 di `/me`, 500 di `/desk`, "Something went wrong" saat login) pada `--repeat-each` dan saat
  agen lain aktif. Penyebabnya `user_limited` punya `simultaneous_sessions=2`: agen paralel login sebagai
  `user_limited` (36 sesi dalam 10 menit), sehingga sesi browser terusir. Error Log oracle kosong. Ini masalah
  lingkungan, bukan kode; di CI dengan oracle eksklusif dugaan ini perlu dikonfirmasi S16.
  *Koreksi review G1 C-5 (G1-fix): dugaan penyebab di atas tidak berlaku. `frappe/auth.py: LoginManager.clear_active_sessions` langsung kembali bila `deny_multiple_sessions` tidak aktif (conf maupun System Settings), dan oracle `deny_multiple_sessions=0`; Administrator tercatat 4 sesi saat review (101 sesi, `user_limited` 25, pada 12 Desember 2026) walau `simultaneous_sessions=2`, dan Activity Log tanpa "Logged In From Another Session". Jadi `simultaneous_sessions` tidak pernah memangkas sesi di oracle ini, dan sesi browser tidak terusir oleh login agen lain. Kandidat untuk S16: pemulihan oracle atau `kill_idle_trx` yang berjalan bersamaan, lockout `LoginAttemptTracker` (10 percobaan per 60 detik), baris Activity Log "logged out", dan `get_logged_user` sebelum langkah yang gagal. API key tetap mitigasi yang sah, dan logout sesi tetap wajib (K-G1-6) demi kebersihan.*
- Skenario `auth/` dan `desk/` lama terhadap Karat pribadi tanpa pemulihan: 37/43 lulus. Enam yang gagal adalah derau
  oracle hidup (riwayat Activity Log "Session Expired", `user_settings`), bukan regresi.
- Satu kali build `target/debug/karat` gagal karena WIP tahap lain di pohon kerja (`misc/desk_page.rs` merujuk
  `nav::desktop_icons` yang belum di-commit). Saat itu skrip restart memakai biner sebelumnya.

## 9. Pembersihan

Proses 18307/18407 dimatikan; DB `karat_m4s07` dan `karat_m4s07_pristine` serta user `karat_m4s07` di-drop;
`var/sites-karat_m4s07` dihapus; `flush_karat_redis karat_m4s07`; artefak Playwright scratch dan `e2e/test-results`
dihapus. Tidak ada dokumen `research-m4-s07-`/`e2e-` yang tertinggal di oracle.
