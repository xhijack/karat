# Serah terima M5 tahap S7 (gelombang 1): infrastruktur dokumen dan cache

S7 mengerjakan infrastruktur dokumen dan cache M5 ([plan.md](plan.md) bagian 3.2 S7, M5-D1 c/d, M5-D11, M5-D12,
K-G2-8, U5 K11, gaps G2): kait `DocController::{init, db_insert, perm_log_options}`, dispatch `onload` lewat registri
di `getdoc`, child/field virtual (`User.active_sessions`), `add_seen`/`add_viewed`, pagar `doc_events` DocType M5,
Permission Log umum, cache dan invalidasi, uji dua `AppState`, dan `frappe.desk.notifications.get_open_count`. Port
19307 (proses kedua 19407), DB `karat_m5s07`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; badan kait di atas kerangka S1: `controller::{controller_of, run_init}`, `DocState::from_loaded` memanggil `__setup__` (`DocController::init`), `lifecycle.rs:insert` memanggil `DocController::db_insert` untuk induk bukan Single | selesai | `7ab5c6d` |
| Dispatch `onload` lewat registri di `getdoc` (`run_onload_dispatch`; `Internal` tanpa `Load` tetap D-4), izin sebelum D-4 child virtual (`LoadOpts::defer_virtual_stub`, `Loaded::virtual_stub`), registri child/field virtual global (`virtuals::{install, registry}`) dengan `User.active_sessions`, baris klien child virtual terdaftar diabaikan saat simpan, `as_dict` menserialkan child/field virtual terdaftar; `add_seen`/`add_viewed` lewat padanan `commit_after_response`, View Log `Plain`; skenario `read/user/getdoc_user_forbidden` (oracle vs Karat lulus 6/6) dan `write/timeline/getdoc_seen` (`reset`, self-check Karat vs Karat lulus 6/6 termasuk dbdiff; sisi oracle G1) | selesai | `bb3091e` |
| Pagar `doc_events` DocType M5 (`doc_events.rs`: `NOTIFICATION_COUNT_PORTED` += ToDo; `DOCTYPE_HANDLERS` Google Contacts insert/update dan Flow Session `on_share_removed`, no-op bersyarat, selain itu D-4), uji DB per handler; Permission Log umum `perm_log.rs` (dipindah dari `report.rs`; `make_perm_log` lewat `DocController::perm_log_options`, `insert_perm_log(ctx, st, before, opts)` dengan `for_doctype`/`for_document`/`fields: None`), Report memakai jalur yang sama | selesai | `4852188`, `f159374` |
| Cache dan invalidasi (M5-D11): `PERSISTENT_CACHE_KEYS`, `KARAT_RESERVED_KEYS`, `USER_CACHE_KEYS` (satu sumber), `SiteCache::{clear_site, delete_pattern_keep}`, `EpochMap::bounded` (TTL 600 detik, 1.024 kunci FIFO) untuk L1 meta/form meta; `karat_meta::cache::{clear_doctype_cache (+ ulang after-commit/after-rollback), clear_doctype_cache_all, clear_doctype_cache_from_redis, clear_global_cache, clear_site_cache, register_hooks}`; `karat_auth::session::{clear_user_cache (+ ulang), clear_user_cache_all}`; badan `karat_http::after_commit_cache` lewat jembatan `register_{user,doctype,global}_cache`; wildcard `*{dt}*` melewati antrean job/scheduler; subscriber tersambung ulang sudah membuang L1 (bus.rs `bump_all(All)`, tanpa perubahan); uji unit/DB | selesai | `1306bd0` |
| Uji dua `AppState` `crates/karat-http/tests/perm_two_appstate.rs` (registri produksi `karat_cli::registry()`, tulis tingkat rendah di A; request pertama B benar untuk role dan User Permission, meta segar sesudah pesan invalidasi; latensi meta 42 ms di host bersama, informatif); dev-dependency path karat-auth/karat-cli/karat-meta | selesai | (commit ini) |
| `frappe.desk.notifications.get_open_count` (`misc/notifications.rs`; DEV-46 `name_comparable` sebelum muat, U5 K11 ditiru, `execution_timeout(1)`), helper `karat_doc::doc_events::notification_filters_for` dan `karat_doc::controller::check_module_function`; skenario `read/misc/get_open_count` (oracle vs Karat lulus 10/10) | selesai | `0ec7594` |

## 1. Antarmuka nyata

Diisi bertahap.

## 2. Cara uji

Diisi bertahap.

## 3. Skenario

Diisi bertahap.

## Registri

Diisi bertahap.

## Notice

Diisi bertahap.

## Upstream map

Diisi bertahap.

## Lingkungan

Diisi bertahap.
