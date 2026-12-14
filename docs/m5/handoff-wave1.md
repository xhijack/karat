# Serah terima gelombang 1 M5 (gerbang G1)

Agen gerbang G1 (workflow `wf_af18f0f5-f41`), 14 Desember 2026, mulai 10.21 WIB. Port 19510 (proses kedua
19511/19610; OE 19791/19891/19991 dengan DB `karat_m5g01_oe`), DB `karat_m5g1`. Acuan: [plan.md](plan.md) bagian 3.3
baris G1, prosedur jendela [handoff-s04.md](handoff-s04.md) bagian 4, M5-D5 (a, h, k), M5-D7 d, M5-D22, dan keputusan
K-M5-1..K-M5-14 ([decisions.md](decisions.md)).

Dokumen ini merangkum gelombang 1 (S1-S8, penutupan 14 Des, ORCH pasca-gelombang 1) dan hasil G1. Rincian per tahap
ada di `handoff-sNN.md`. Review adversarial G1 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini
(tidak dikerjakan agen gerbang).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, cek "Mulai dari tree bersih" | selesai (bagian 1) | (commit ini) |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh` | berjalan | |
| (2) Jendela `G1-fixture-v5` | belum | |
| (3) Notice dan baris registri multi-tahap, "Upstream map" | belum | |
| (4) `interfaces.md` dicocokkan dengan HEAD | belum | |
| (5) Pemantauan ambang 3x dan proyeksi | belum | |
| (6) Handoff gelombang 1 lengkap | belum | |
| (7) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3).

| Langkah (handoff-s04 4.1) | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| 0 Prasyarat | 10.21 | | tree bersih, `.dirty` tidak ada, `df -h /` 11 GB, `res-lock mem` memenuhi |

## 1. Pemeriksaan awal (langkah 0)

- `git status --short` kosong di HEAD `ea969cd`; tidak ada proses `karat serve`/`worker`/Playwright, tidak ada OE
  (`docker ps` hanya container oracle, `karat-redis-cache-1`, dan sisa lama yang tercatat di bagian Lingkungan).
- `SHOW DATABASES LIKE 'karat%'`: `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`; tidak ada user
  MariaDB `karat_m5*`; tidak ada `var/sites-karat_m5*`; Redis Karat hanya prefix `karat_dev`, `karat_citest`,
  `karat_difftest`, ditambah `socketio_auth_secret`.
- Tidak ada `/tmp/karat-oracle.lock.dirty` atau `.window`; semua slot `res-lock.sh` bebas; `res-lock.sh mem` 10.25:
  MemAvailable 7.384 MiB, laju swap-in 0 halaman/detik, swap terpakai 8.177 MiB (informasi).
- Port `193xx`-`199xx`, `8021`-`8025`, `16398` bebas (hanya oracle 8020).
- `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/` 43 GB -> 7,2 GB (disk `/home`); `df -h /` 11 GB.
