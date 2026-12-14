# Serah terima M5 tahap S5 (gelombang 1): Jobs I, kontrak antrean, kerangka CLI, `update_site_config`

S5 mengisi badan kontrak antrean M5 (J0, jobs.md 7.1; M5-D1 a, M5-D9 b dan g), antrean bawaan
`KARAT_JOBS_BACKEND=inline`, kerangka CLI (`GlobalOpts`, `get_sites`, `SiteRunner`; cli C1, M5-D15), dan
`karat_core::config::update_site_config` ([plan.md](plan.md) bagian 3.2 S5). Port 19305, DB `karat_m5s05`.
Kontrak signature: [interfaces.md](interfaces.md) bagian 1, 2, 3, dan 8.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; `RequestHead::none()`/`is_none()` (`frappe.request` = None untuk `Ctx` job/CLI) | selesai | `a1862e9` |
| `update_site_config` (`installer.py:update_site_config`/`_update_config_file`) dan varian global `update_common_site_config` | selesai | `7ef6a11` |
| Baris `owners.tsv` S5 untuk hunk `bridge.rs`, `crates/karat-cli/Cargo.toml`, `Cargo.lock` (commit `-s ORCH` atas permintaan S5, pola S3/S8) | selesai | `6029200` |
| J0: langkah 1-13 `enqueue` di `karat_core::jobs::run_enqueue` (dedup, `create_job_id`, `now`, `validate_queue`, `_check_queue_size`, `enqueue_after_commit`) dan primitif aditif `JobQueue` | selesai | `76d6d30` |
| `Registry::job_queue`/`get_job_queue`/`jobs`, `bridge::install` memasang antrean, `push_after_commit`, `job_ctx_for`, `inherit_bridges` | selesai | `8348440` |
| Antrean Inline (`KARAT_JOBS_BACKEND=inline`), `JobsBackend`, `karat_jobs::install`, `testing::{install, drain}`, `as_job_ctx` | selesai | `8dd88c8` |
| Kerangka CLI: `karat-cli` lib + bin, `GlobalOpts`, `get_sites`, `get_site`, `SiteRunner`, `CliError`, `composed_registry`, `install_background`; `karat --version`/`--help` | selesai | (commit ini) |
| Uji suite M4 terhadap DB pribadi (`karat serve` tidak berubah perilaku) | berjalan | |
| Pembersihan | belum | |

## 1. Antarmuka nyata

Diisi sesudah commit antarmuka.

## 2. Cara uji

Diisi sesudah commit antarmuka.

## 3. Skenario

S5 tidak menambah skenario difftest (kontrak antrean dan CLI belum terlihat dari HTTP; `karat serve` tidak berubah
perilaku). Daftar reset/ddl untuk jendela gerbang: kosong.

## Registri

Diisi di akhir tahap.

## Notice

Diisi di akhir tahap.

## Upstream map

Diisi di akhir tahap.

## Lingkungan

Diisi di akhir tahap.
