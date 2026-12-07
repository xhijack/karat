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

### M1 (berjalan)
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

### Infrastruktur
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
