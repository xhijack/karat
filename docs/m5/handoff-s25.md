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
| 0. Kerangka handoff; build release HEAD `5a79c0d` di worktree `target/wt-s25` (slot `res-lock release`, `scripts/heavy.sh`): `karat` 8 menit 9 detik (sha256 `a5cddb67…`), `karat-difftest` 3 menit 26 detik | selesai | b24562f |
| 1. Skenario `read/bench/getdoc_customized` (T11) dan `read/bench/list_custom_fields` (T12), `milestone: M5`, baca saja tanpa `isolation`: self-check oracle hidup 2/2 lulus; oracle hidup vs Karat release HEAD `5a79c0d` 2/2 lulus (bersama `read/fixture/v5_getdoc` dan `read/customize/meta_merged`, 13/13 langkah); `karat-difftest --check` lulus | selesai | (commit ini) |
| 2. `scripts/bench.sh` titik T11, T12 (set `m5`, `all` = T1..T12); `--mem` M3, M4, M5a-M5d (`m5`); `--points none` untuk run memori saja; bawaan DB/port M5 (`karat_m5s25`, 19325, `BENCH_PORT_B` 19425); `KARAT_JOBS_BACKEND` bawaan `redis` | selesai (gladi belum) | (commit ini) |
| 3. `scripts/bench_summary.py`: kolom `cpu_ms`/`window_s` memori, putusan `lt_150mb` (idle, M5a-M5d), selftest ujung ke ujung | selesai | (commit ini) |
| 4. Baris `bench` `Makefile`: `scripts/res-lock.sh run release -- scripts/heavy.sh scripts/bench.sh` (urutan kunci release -> heavy) | selesai | (commit ini) |
| 5. Gladi Karat release (semua titik + M5a-M5d) dan sisi oracle (`oracle_lock_shared`, c <= 8, <= 10 menit) | memori saja `s25mem-20261219T094326Z` dan M5d 200 siklus `s25m5d-*` selesai; sisi oracle `s25-20261219T095343Z` selesai (beban oracle ±4 menit, counter tetap); Karat penuh berjalan | (commit ini) |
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
