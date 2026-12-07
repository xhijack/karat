# Stub

Respons hardcode atau setengah jadi. Yang tidak terdaftar di sini dilarang.

Format D-5 ([docs/m1/decisions.md](m1/decisions.md)): satu baris per stub, ID `S-<AREA>-NN` (AREA: HTTP, AUTH,
WWW, BOOT, META, DESK, DOC, QUERY, RT, MISC). Kode diberi komentar `// STUB S-<AREA>-NN`. Fitur yang belum
didukung menjawab D-4: 501, `exc_type` `NotImplementedError`, pesan `Karat M1: <fitur>`.

| ID | Lokasi kode | Perilaku | Guard | Dihapus di |
| --- | --- | --- | --- | --- |
| S-HTTP-01 | `crates/karat-http/src/session.rs:GuestSession` | Lapisan sesi bawaan: semua request Guest, tanpa `Set-Cookie`; login (`/api/method/login` atau `cmd=login`) dijawab D-4 | Hanya aktif bila tidak ada crate yang memasang `SessionLayer` lewat `Registry::session_layer` | M1 (karat-auth, tahap S2) |
| S-HTTP-02 | `crates/karat-http/src/pymodule.rs`, `crates/karat-http/src/pipeline.rs:get_attr`, `unported` | Method yang tidak ada di registry: struktur modul Python dibaca heuristik dari source app (`KARAT_APPS`) untuk meniru pesan 417/403 oracle. Fungsi whitelisted upstream yang belum di-port: cek Guest dan method HTTP dari teks dekorator, lalu D-4. Nama hasil import, kelas, variabel, submodul, dan modul ber-`import *`: D-4 (oracle bisa 403 dengan nama modul asli, atau 500 `AttributeError`) | Hanya path yang tidak terdaftar | Bertahap sampai M6 (setiap method yang di-port keluar dari jalur ini) |
| S-HTTP-03 | `crates/karat-http/src/form.rs:make_form_dict` | Body `multipart/form-data` dijawab D-4 | `Content-Type` multipart dengan body tidak kosong; Desk slice memakai form-urlencoded | M4 (FR-API-7) |
| S-HTTP-04 | `crates/karat-http/src/response.rs:error_page` | Error non-JSON (`respond_as_json` palsu, mis. `Accept: text/html` di `/api`) dijawab halaman HTML minimal dengan status sama; oracle merender `ErrorPage` website (template, `X-Page-Name`, `Link`) | Desk selalu mengirim `Accept: application/json` dan `X-Requested-With` | M4 (renderer website) |
| S-HTTP-05 | `crates/karat-http/src/pipeline.rs:run` | `maintenance_mode` truthy: semua request 503 `SessionStopped`; mode baca-saja (`allow_reads_during_maintenance`) belum ada | Config site/common memuat `maintenance_mode` (tidak ada di oracle maupun `var/sites`) | M5 (FR-CLI-10/12) |
| S-HTTP-06 | `crates/karat-http/src/pipeline.rs:run` | `/backups*`, `/private/files/*`, dan `GET /.well-known/*` (kecuali `security.txt` yang 404 seperti oracle lewat http) dijawab D-4 | Tidak dipakai slice | M4 (FR-API-6) |
| S-HTTP-07 | `crates/karat-http/src/pipeline.rs:run` | GET/HEAD/POST di luar `/api` tanpa handler `Registry::web` yang cocok dijawab D-4 (renderer website `website.serve.get_response` belum ada) | Route tidak cocok handler web terdaftar | M1 untuk `/login`, `/desk`, `/website_script.js` (tahap www); renderer umum M4 |
| S-HTTP-08 | `crates/karat-http/src/pipeline.rs:api_handle` | System Settings `log_api_requests` diabaikan (tidak menulis API Request Log) | Nilai fixture 0 | M5 |
| S-HTTP-09 | `crates/karat-http/src/pipeline.rs:api_handle` | `/api/v2/*` dijawab D-4 dalam format error v2 (`{"errors":[...]}`) | Desk slice memakai v1 | M2 (FR-API-2) |
| S-HTTP-10 | `crates/karat-http/src/pipeline.rs:api_handle` | `/api/resource/*` (v1) dijawab D-4 | Desk slice tidak memakainya | M2/M3 (FR-API-1) |
| S-HTTP-11 | `crates/karat-http/src/pipeline.rs:is_whitelisted` | Guest memanggil method `allow_guest` non-`xss_safe` dengan nilai string bertag HTML (`sanitize_html`): D-4 | Nilai `form_dict` cocok `<[a-zA-Z][^>]*>` dan bukan JSON | M3 (ammonia) |
| S-HTTP-12 | `crates/karat-http/src/pipeline.rs:handle_exception` | Error status >= 500 tidak menulis Error Log/snapshot (`log_error_snapshot`), hanya log proses | Respons 5xx menggagalkan acceptance | M5 |
| S-HTTP-13 | `crates/karat-http/src/response.rs:process_response` | CORS (`allow_cors`), header rate limiter (`rate_limit`), `X-Frappe-Request-Id` (`monitor`), `enable_frappe_logger`, `read_from_replica` diabaikan | Key itu tidak ada di config oracle maupun `var/sites` | M2–M5 sesuai fitur |
| S-HTTP-14 | `crates/karat-db/src/singles.rs`, `crates/karat-db/src/globals.rs`, `crates/karat-db/src/sites.rs` | System Settings, OAuth Settings, `installed_apps`, dan config site di-cache seumur proses (D-1); upstream: cache Redis yang dibersihkan saat disimpan, config TTL 60 detik | M1 tidak mengubah Single, app, atau config saat berjalan; harness me-restart Karat setelah restore DB (G7). Penyimpan Single wajib memanggil `singles::invalidate` | M2 (Redis milik Karat) |
| S-HTTP-15 | `crates/karat-core/src/messages.rs:clean_html` | `clean_html` untuk pesan `msgprint`: teks biasa dan tag daftar izin tanpa atribut sama dengan nh3; tag lain (mis. `<script>`) di-escape, bukan dibuang beserta isinya | Pesan bertag HTML selain daftar izin | M3 (ammonia) |
