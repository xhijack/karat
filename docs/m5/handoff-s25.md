# Serah terima M5 tahap S25 (gelombang 4): persiapan bench M5 (T11, T12, memori M5a-M5d)

S25 menyiapkan bench NFR-2 M5 ([plan.md](plan.md) bagian 3.2 S25, `SPEC.md:461`, `SPEC.md:592`, M5-D24, K-M5-56):
titik T11 (`getdoc` KT Customized, c = 1 dan 8) dan T12 (`GET /api/resource/KT Customized` dengan kolom Custom Field di
`fields`) di `scripts/bench.sh`, mode memori `--mem` M5a (`karat worker` idle), M5b (`karat schedule` idle + CPU 60
detik), M5c (`karat dev` idle), M5d (50 siklus tambah/hapus Custom Field, VmRSS proses web sebelum/sesudah), ringkasan
`scripts/bench_summary.py`, skenario kesetaraan `scenarios/read/bench/`, bagian M5 (draf) `docs/bench.md`, dan baris
`bench` di `Makefile`. Gladi pengukuran memakai build release di `/mnt/01DBBA1D2B3C1F60/karat-release` (bukan angka
resmi; bench resmi milik S26b). Port 19325 (proses kedua 19425), DB `karat_m5s25`. Path pemilik: baris `S25` di
`docs/m5/owners.tsv`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff; build release HEAD di worktree `target/wt-s25` (slot `res-lock release`, `scripts/heavy.sh`) | berjalan | (commit ini) |
| 1. Skenario `read/bench/points_m5` (T11, T12): self-check oracle hidup (baca saja), oracle vs Karat | belum | |
| 2. `scripts/bench.sh` titik T11, T12; `--mem` M3, M4, M5a-M5d; `--points none` untuk run memori saja | belum | |
| 3. `scripts/bench_summary.py`: kolom CPU jendela, putusan < 150 MB per proses, selftest | belum | |
| 4. Baris `bench` `Makefile` | belum | |
| 5. Gladi Karat release (semua titik + M5a-M5d) dan sisi oracle (`oracle_lock_shared`, c <= 8, <= 10 menit) | belum | |
| 6. `docs/bench.md` bagian M5 (draf), catatan DEV-50 (K-M5-56) dan kandidat B12 | belum | |
| 7. Handoff lengkap, cek akhir, pembersihan | belum | |

## 1. Antarmuka nyata

(diisi saat butir selesai)

## 2. Cara uji

(diisi saat butir selesai)

## 3. Skenario

(diisi saat butir selesai)

## Registri

(diisi saat butir selesai)

## Notice

(diisi saat butir selesai)

## Upstream map

(diisi saat butir selesai)

## Ukuran

(diisi saat butir selesai)

## Lingkungan

(diisi saat butir selesai)
