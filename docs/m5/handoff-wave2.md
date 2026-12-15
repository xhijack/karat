# Serah terima gelombang 2 M5 (gerbang G2)

Agen gerbang G2 (workflow `wf_fdc86ea9-766`), 15 Desember 2026, mulai 18.13 WIB. Port 19520 (proses kedua 19525; OE
19792/19892/19992), DB `karat_m5g2`. Acuan: [plan.md](plan.md) bagian 3.3 baris G2, M5-D3, M5-D4, M5-D5 (a, k),
M5-D7 d, M5-D22, keputusan K-M5-1..K-M5-29 ([decisions.md](decisions.md)), dan handoff tahap gelombang 2
(`handoff-s03b.md`, `handoff-s09.md`..`handoff-s15.md`, `handoff-g1fix.md`, `handoff-g1fixb.md`).

Dokumen ini merangkum gelombang 2 (S3b, S9-S15, G1-fix, G1-fix-b, ORCH pra-gelombang 2) dan hasil G2. Review
adversarial G2 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty` | berjalan | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh`, self-test harness `--repeat 2`, permintaan handoff ke G2 | belum | |
| (2) Jendela `G2-wave2` | belum | |
| (3) Notice dan baris registri multi-tahap, "Upstream map" | belum | |
| (4) `interfaces.md` dicocokkan dengan HEAD | belum | |
| (5) Butir unchecked review G1 (review-g1.md 4.3) | belum | |
| (6) Pemantauan ambang 3x dan proyeksi milestone | belum | |
| (7) Handoff gelombang 2 lengkap | belum | |
| (8) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| (belum dibuka) | | | |
