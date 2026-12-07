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

| chrono | karat-core, karat-db | Date, Datetime, Time (TimeDelta) dengan presisi mikrodetik seperti oracle |
| indexmap | karat-core, karat-db | Urutan field dokumen dan kolom hasil query tetap stabil |
| sqlx (mysql, runtime-tokio, chrono) | karat-core, karat-db | Akses MariaDB tanpa macro compile-time (D5) |

Direncanakan (belum ditambah): sea-query, redis, minijinja, socketioxide, ammonia, pbkdf2, argon2, fernet.
