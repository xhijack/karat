# Dependency

Setiap dependency baru wajib punya baris di sini. Timbang terhadap NFR-6 (waktu build).

| Crate | Dipakai di | Alasan |
| --- | --- | --- |
| tokio | karat-http, karat-cli | Runtime async (D4), sinyal SIGINT/SIGTERM (NFR-3) |
| axum | karat-http | HTTP server (D4) |
| tower | karat-http (dev) | `ServiceExt::oneshot` untuk test router |
| serde, serde_json | karat-http, karat-difftest | JSON API |
| serde_yaml_ng | karat-difftest | Format skenario YAML. `serde_yaml` sudah tidak dirawat |
| walkdir | karat-difftest | Menelusuri `scenarios/` |
| clap | karat-cli | CLI (FR-CLI) |
| anyhow | karat-cli, bin karat-difftest | Error di binary saja (NFR-5) |
| thiserror | karat-difftest (lib) | Error bertipe di library (NFR-5) |
| tracing | karat-http, karat-cli | Span per request (NFR-4) |
| tracing-subscriber | karat-cli | Log JSON (NFR-4) |

| time | karat-core, karat-db | Date, Datetime, Time (Duration) presisi mikrodetik. `chrono` ditolak: unmaintained (RUSTSEC-2026-0543), dan sqlx tidak mendukung jiff |
| indexmap | karat-core, karat-db | Urutan field dokumen dan kolom hasil query tetap stabil |
| sqlx (mysql, runtime-tokio, time) | karat-core, karat-db | Akses MariaDB tanpa macro compile-time (D5) |

| pbkdf2 (hmac, sha2), sha2 | karat-auth | Verifikasi hash `pbkdf2_sha256` passlib dari `__Auth` (D13, FR-AUTH-5) |
| argon2 | karat-auth | Verifikasi hash `argon2` passlib (format PHC) |
| base64 | karat-auth | Decode varian "ab64" passlib |

Direncanakan (belum ditambah): sea-query, redis, minijinja, socketioxide, ammonia, fernet.
