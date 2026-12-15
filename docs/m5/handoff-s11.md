# Serah terima M5 tahap S11 (gelombang 2): Jobs III, cron, Scheduled Job Type, metode scheduler

S11 mengerjakan cron dan Scheduled Job Type M5 ([plan.md](plan.md) bagian 3.2 S11, FR-JOB-3 bagian SJT, controller
Scheduled Job Type `SPEC.md:411`, U5 K9, M5-D17): port croniter 6.0.0 (`karat-jobs/src/cron.rs`) dengan korpus emas
dari image oracle, `karat-jobs/src/sjt.rs` (`CRON_MAP`, `maintenance_offset`, `get_next_execution`,
`get_queue_name`), controller Scheduled Job Type `Ported` dan Scheduled Job Log `Plain` (`karat-doc`), handler job
`run_scheduled_job`, method `execute_event`/`skip_next_execution`, dan metode `frappe.utils.scheduler.{get_scheduler_status,
activate_scheduler}` serta `frappe.core.doctype.rq_job.rq_job.get_custom_queues` (`karat-desk/src/misc/scheduler.rs`).
Port 19311 (proses kedua 19411), DB `karat_m5s11`, OE 19711/19811/19911.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | cd28def |
| Baris `owners.tsv` S11 untuk hunk `Cargo.toml` crate (`sha1` di karat-jobs, `karat-jobs` di karat-doc), `Cargo.lock`, `docs/deps.md`, `crates/karat-doc/tests/d4_paths.rs` (lewat `-s ORCH`) | selesai | 667f4bd |
| Port croniter 6.0.0 (`cron.rs`) + generator korpus (`oracle/scripts/gen_croniter_golden.py`) + uji `tests/cron_golden.rs` | selesai (407 ekspresi, 227 sah, 2.380 `get_next` cocok; korpus dibangkitkan ulang identik 15 Des) | fc0b2cf |
| `sjt.rs` + uji (offset `oracle.localhost` 38, `karat.localhost` 34, port `test_scheduled_job_type.py`) | selesai (12 uji unit) | fc0b2cf |
| Controller Scheduled Job Type `Ported`, Scheduled Job Log `Plain`, `next_execution` virtual, `run_scheduled_job` | selesai (8 uji, 4 ber-DB; kelas exception croniter di `karat-core` lewat baris owners ORCH) | (commit ini) |
| Metode scheduler (`misc/scheduler.rs`), `execute_event`, `skip_next_execution` | belum | |
| Skenario `read/jobs/*` (oracle hidup), `write/jobs/*` (OE), `desk/jobs_*` | belum | |
| Handoff bagian 1-3, Registri, Notice, Upstream map, Ukuran, Lingkungan | belum | |

## 1. Antarmuka nyata

(diisi)

## 2. Cara uji

(diisi)

## 3. Skenario

(diisi)

## Registri

(diisi)

## Notice

(diisi)

## Upstream map

(diisi)

## Ukuran dibanding plan bagian 8

(diisi)

## Lingkungan

(diisi)
