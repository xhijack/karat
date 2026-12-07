# Dependency

Setiap dependency baru wajib punya baris di sini. Timbang terhadap NFR-6 (waktu build).

| Crate | Dipakai di | Alasan |
| --- | --- | --- |
| tokio | karat-http, karat-db, karat-cli, karat-difftest, karat-auth, karat-meta (dev), karat-desk (dev), karat-doc (dev) | Runtime async (D4), sinyal SIGINT/SIGTERM (NFR-3). karat-difftest: fitur `time` untuk timeout request. karat-auth: `spawn_blocking` untuk PBKDF2; uji DB memakai fitur `sync` dan `time`. karat-http: fitur `fs` untuk file statis `/assets` (lapisan nginx) |
| axum | karat-http, karat-cli, karat-desk, karat-realtime, karat-auth (dev) | HTTP server (D4). Crate fitur memakai `axum::Router` untuk `routes()` (kontrak komposisi M1) |
| tower | karat-http (dev), karat-auth (dev) | `ServiceExt::oneshot` untuk test router |
| serde, serde_json | karat-core, karat-db, karat-http, karat-difftest, karat-auth, karat-meta, karat-doc | JSON API. Fitur `preserve_order` (urutan sisip dict Python, D-11) dan `float_roundtrip` (parse float dibulatkan benar seperti `orjson.loads`) aktif workspace-wide |
| serde_yaml_ng | karat-difftest | Format skenario YAML. `serde_yaml` sudah tidak dirawat |
| walkdir | karat-difftest | Menelusuri `scenarios/` |
| clap | karat-cli, karat-difftest | CLI (FR-CLI) |
| anyhow | karat-cli, bin karat-difftest | Error di binary saja (NFR-5) |
| thiserror | karat-core, karat-db, karat-http, karat-auth, karat-difftest (lib), karat-meta | Error bertipe di library (NFR-5) |
| tracing | karat-core, karat-db, karat-http, karat-cli, karat-auth | Span per request, log query lambat > 200 ms (NFR-4) |
| tracing-subscriber | karat-cli | Log JSON (NFR-4) |

| time | karat-core, karat-db, karat-http, karat-difftest, karat-auth, karat-meta, karat-doc | Date, Datetime, Time (Duration) presisi mikrodetik. `chrono` ditolak: unmaintained (RUSTSEC-2026-0543), dan sqlx tidak mendukung jiff |
| indexmap | karat-core, karat-db, karat-difftest, karat-desk, karat-meta, karat-doc | Urutan field dokumen dan kolom hasil query tetap stabil. karat-difftest: fitur `serde` untuk map skenario YAML berurutan. karat-desk: konteks template berurutan (urutan dict Python) untuk minijinja |
| sqlx (mysql, runtime-tokio, time) | karat-core, karat-db, karat-http, karat-difftest, karat-auth, karat-doc | Akses MariaDB tanpa macro compile-time (D5). `karat-core::Tx` membungkus transaksi request (D-13). karat-difftest: dump tabel `db_check` lewat protokol teks. karat-doc: klasifikasi error MariaDB 1062 `PRIMARY` (`is_primary_key_violation`) |
| jiff (std, tzdb-zoneinfo, tzdb-bundle-always) | karat-core | Konversi zona IANA untuk `Ctx::now()` (D-2). Hanya di modul `clock`; nilai tetap bertipe `time`. Database zona dari `/usr/share/zoneinfo` (sama dengan Python `zoneinfo`), cadangan bundel bila sistem tidak punya. Lisensi Unlicense OR MIT |
| getrandom (std) | karat-core | CSPRNG OS untuk `generate_hash` (`__frappe_exc_id`, sid, token CSRF). Sudah transitif lewat sqlx |
| http | karat-core | `HeaderMap` di `RequestHead` dan header respons kustom `Ctx` tanpa membuat karat-core bergantung pada axum. Sudah transitif lewat axum |

| pbkdf2 (hmac, sha2), sha2 | karat-auth, karat-desk (sha2) | Verifikasi hash `pbkdf2_sha256` passlib dari `__Auth` (D13, FR-AUTH-5). `sha2` juga untuk `hash_sid` (`tabSessions.sid` = sha256 hex sid). karat-desk: sidik jari guard stub boot S-BOOT-01..16 (sha256 keluaran `boot-guard.sql`, sama dengan `sha256sum` di `scripts/record-boot.sh`) |
| argon2 | karat-auth | Verifikasi hash `argon2` passlib (format PHC) |
| base64 | karat-auth | Decode varian "ab64" passlib |

| hyper (client, http1), hyper-util (tokio), http, http-body-util, bytes | karat-difftest | Klien HTTP/1.1 minimal ke oracle dan Karat: method bebas (`QUERY`), header `Host` eksplisit, tanpa redirect dan tanpa dekompresi. Semua sudah ada di pohon dependency lewat axum; tambahan transitif hanya `want` dan `try-lock` (MIT). `reqwest` tidak dipakai: fitur TLS bawaannya (rustls + aws-lc/webpki-roots) tidak dibutuhkan untuk localhost dan lisensinya di luar allowlist `deny.toml` |
| regex | karat-difftest, karat-desk, karat-meta, karat-db, karat-doc | Normalisasi token (timestamp, HTTP-date, nama hash) dan `capture` regex di skenario. `regex-automata`/`regex-syntax` sudah ada lewat tracing-subscriber. karat-desk: pola `website_redirects`/`route_redirects` (regex Python `re.match`/`re.sub`, `path_resolver.py:resolve_redirect`). karat-meta: `render_include`, `get_html_format`, `scrub_html_template` (`model/utils/__init__.py`, `utils/__init__.py`, `bundler.py`). karat-db: pola field mesin query (`database/query.py`: `ALLOWED_FIELD_PATTERN`, `FIELD_PARSE_REGEX`, `CHILD_TABLE_FIELD_PATTERN`, `SIMPLE_FIELD_PATTERN`; backreference ditulis sebagai alternasi). karat-doc: `strip_html` dan `has_html_tags` (`utils/data.py`, `utils/html_utils.py`) |
| minijinja (`json`, `preserve_order`, `serde`), minijinja-contrib (`pycompat`) | karat-desk | Render template Jinja upstream apa adanya (`www/login.html`, `www/desk.html`, `templates/base.html`, ...; D10 SPEC, www.md §5.4): HTML `/login` dan shell `/desk` identik byte demi byte dengan oracle (`tests/www_render.rs`). `preserve_order` untuk urutan meta tag dan `assets_json`, `pycompat` untuk method Python (`.lower()`, `.format()`, `.get()`). Lisensi Apache-2.0. Tanpa dependency transitif baru (indexmap dan serde sudah ada) |
| httpdate | karat-http | `Last-Modified`, `If-Modified-Since`/`If-Unmodified-Since`/`If-Range` file statis gaya nginx (RFC 1123, RFC 850, asctime). Sudah transitif lewat hyper |
| sea-query (`backend-mysql`, `thread-safe`, tanpa fitur default) | karat-db, karat-meta, karat-doc | SQL dinamis D-6 (D5 SPEC): nama tabel/kolom dari meta (`tab<child>` loader meta, `tab<DocType>` `check_if_large_table`, `IN (...)` Has Role print format) dibangun sea-query dan dieksekusi lewat `karat_db::qb`, nilai selalu bind. `thread-safe` memakai `Arc` agar statement boleh hidup melewati `.await` di future `Send`. Lisensi MIT OR Apache-2.0, tanpa dependency transitif. karat-doc: `INSERT`/`UPDATE` dokumen (`db_insert`, `db_update`) |

| socketioxide (`extensions`) | karat-realtime | Server Socket.IO v5 / engine.io v4 (polling + websocket) untuk client Desk tanpa modifikasi (D12 SPEC, docs/m1/misc-realtime.md §7.1): namespace dinamis `/<site>`, middleware CONNECT, room. Tanpa fitur `v4` (protokol lama engine.io v3). Lisensi MIT. Transitif baru: `engineioxide`, `engineioxide-core`, `socketioxide-core`, `socketioxide-parser-common`, `arbitrary`/`derive_arbitrary` (lewat `socketioxide-core`), `matchit` 0.9, `tokio-tungstenite`/`tungstenite`, `tokio-util`, `data-encoding` (semua MIT atau MIT/Apache-2.0, lolos `cargo deny`). karat-realtime juga memakai crate yang sudah ada: `http`, `tokio`, `tower` (fitur `util` untuk `ServiceExt::oneshot`), `thiserror`, `tracing` |

Direncanakan (belum ditambah): redis, ammonia, fernet.
