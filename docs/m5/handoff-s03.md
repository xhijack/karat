# Serah terima M5 tahap S3 (gelombang 1): harness II (runner, CI, helper E2E)

S3 mengerjakan rincian tahap S3 di [plan.md](plan.md) bagian 3.2: pagar oracle hidup dan target OE di runner (M5-D18
h butir 1-3), field skenario `ddl` dan validasi `--check` (M5-D5 c, H-C3), hook `SchemaDiffer` untuk S2, O3 (probe
antrean oracle persisten dan memo idle), hook `KaratJobsProbe` (`jobs_karat.rs`, diisi S10), O7, O8 (kerangka), W7,
mode laporan `@M5` di `run-tagged.sh` (M5-D3), helper E2E, `scripts/report/ci-stats.py`, dan baris acceptance di
`history.tsv`. Port 19303, DB `karat_m5s03` (M5-D6).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | (commit ini) |
| Commit pertama: `ddl`, `--check`, `SchemaDiffer`, pagar runner, target OE, `requireRestoredRun()` token jendela | berjalan | |
| O3: `JobsProbe::Persistent` + memo `jobs_idle_valid`, hook `KaratJobsProbe` | belum | |
| O7, O8, W7: `prepare_pair`, `run_pair` N latar, ringkasan TSV self-check, baris `history.tsv` | belum | |
| Mode laporan `@M5` dan `ci-e2e-report-test.sh` | belum | |
| Helper E2E (`secondBrowser`, `eventually`, `waitListLoaded`, `allowSocketIo404`, `dbQuery`) | belum | |
| `scripts/report/ci-stats.py`, `scripts/ci-acceptance-map.tsv`, baris acceptance | belum | |
| Pengukuran `jobs_wait_seconds`/`prepare:e2e-karat` (OE + DB pribadi) | belum | |
| Pembersihan | belum | |

## 1. Antarmuka nyata

(diisi per commit)

## 2. Cara uji

(diisi per commit)

## 3. Skenario

(diisi per commit; daftar reset/ddl untuk jendela gerbang)

## Registri

Tidak ada baris `docs/stubs.md` milik S3 (harness bukan respons Karat).

## Notice

(belum ada)

## Upstream map

(belum ada)

## Lingkungan

(diisi saat pembersihan)
