# Serah terima M5 tahap S5 (gelombang 1): Jobs I, kontrak antrean, kerangka CLI, `update_site_config`

S5 mengisi badan kontrak antrean M5 (J0, jobs.md 7.1; M5-D1 a, M5-D9 b dan g), antrean bawaan
`KARAT_JOBS_BACKEND=inline`, kerangka CLI (`GlobalOpts`, `get_sites`, `SiteRunner`; cli C1, M5-D15), dan
`karat_core::config::update_site_config` ([plan.md](plan.md) bagian 3.2 S5). Port 19305, DB `karat_m5s05`.
Kontrak signature: [interfaces.md](interfaces.md) bagian 1, 2, 3, dan 8.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; `RequestHead::none()`/`is_none()` (`frappe.request` = None untuk `Ctx` job/CLI) | selesai | (commit ini) |
| `update_site_config` (`installer.py:update_site_config`/`_update_config_file`) dan varian global | berjalan | |
| J0: langkah 1-13 `enqueue` di `karat_core::jobs` (dedup, `create_job_id`, `now`, `validate_queue`, `_check_queue_size`, `enqueue_after_commit`) | belum | |
| Antrean Inline (`KARAT_JOBS_BACKEND=inline`), `karat_jobs::testing::drain`, `Registry::job_queue` | belum | |
| Kerangka CLI: `karat-cli` lib + bin, `GlobalOpts`, `get_sites`, `SiteRunner`, `karat --version` | belum | |
| Uji suite M4 terhadap DB pribadi (`karat serve` tidak berubah perilaku) | belum | |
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
