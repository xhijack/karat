# Serah terima M5 tahap S7 (gelombang 1): infrastruktur dokumen dan cache

S7 mengerjakan infrastruktur dokumen dan cache M5 ([plan.md](plan.md) bagian 3.2 S7, M5-D1 c/d, M5-D11, M5-D12,
K-G2-8, U5 K11, gaps G2): kait `DocController::{init, db_insert, perm_log_options}`, dispatch `onload` lewat registri
di `getdoc`, child/field virtual (`User.active_sessions`), `add_seen`/`add_viewed`, pagar `doc_events` DocType M5,
Permission Log umum, cache dan invalidasi, uji dua `AppState`, dan `frappe.desk.notifications.get_open_count`. Port
19307 (proses kedua 19407), DB `karat_m5s07`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; badan kait di atas kerangka S1: `controller::{controller_of, run_init}`, `DocState::from_loaded` memanggil `__setup__` (`DocController::init`), `lifecycle.rs:insert` memanggil `DocController::db_insert` untuk induk bukan Single | selesai | (commit ini) |
| Dispatch `onload` lewat registri di `getdoc`, izin sebelum D-4 child virtual, registri child virtual (`User.active_sessions`), baris klien child virtual diabaikan saat simpan | belum | |
| `add_seen`/`add_viewed` (View Log `Plain`), pagar `doc_events` (ToDo notification count, Google Contacts, Flow Session) | belum | |
| Permission Log umum (`perm_log.rs`, dipindah dari `report.rs`) | belum | |
| Cache dan invalidasi (`clear_user_cache_all`, `clear_global_cache`, `SiteCache::clear_site`, `Invalidate::{UserCache, DoctypeCache}`, L1 TTL/batas, subscriber tersambung ulang), uji dua `AppState` | belum | |
| `get_open_count` dan skenario | belum | |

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
