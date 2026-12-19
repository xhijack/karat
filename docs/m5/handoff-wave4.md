# Serah terima gelombang 4 M5 (gerbang G4)

Agen gerbang G4, 19 Desember 2026, mulai 20.47 WIB. Port 19540 (proses kedua 19545; OE `SANDBOX_STAGE=g4`
19797/19897/19997), DB `karat_m5g40` (DB OE `karat_m5g40_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G4, 4.3,
M5-D3, M5-D4, M5-D5 (a, k), M5-D7 d, M5-D19, M5-D22, keputusan K-M5-1..K-M5-65 ([decisions.md](decisions.md); K-M5-60
anggaran 55 menit; K-M5-61..K-M5-65 rute butir gelombang 4 ke G4), dan handoff tahap gelombang 4 (`handoff-s22.md`..
`handoff-s25.md`, `handoff-g3fixu.md`, `handoff-g3fixj.md`, `handoff-g3fixh.md`).

Dokumen ini merangkum gelombang 4 (S22-S25, G3-fix-u, G3-fix-j, G3-fix-h) dan hasil G4. Review adversarial G4 dan
regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan agen gerbang).

**Status G4: berjalan.**

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 20.52: HEAD `948e296` bersih; tidak ada proses tahap atau container `karat-m5-*`; tidak ada `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot `res-lock` bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, kunci Redis `karat_m5*`/`karat_test_*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 35 GB -> 7,4 GB, `/` 11 GB bebas, `/home` 69 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `KARAT_STUB_GATE=M5 stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G4 (K-M5-61 a-f, K-M5-65 a/d) | belum | |
| (2) Di luar kunci: uji acceptance 3 x3, spec `@M5` `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, acceptance 5 x2 | belum | |
| (3) Jendela G4 | belum | |
| (4) Notice, registri multi-tahap, Upstream map | belum | |
| (5) `interfaces.md` dicocokkan dengan HEAD | belum | |
| (6) Butir unchecked review G3 (review-g3.md 4.4) | belum | |
| (7) Pemantauan ambang 3x dan proyeksi milestone | belum | |
| (8) Handoff gelombang 4 lengkap | belum | |
| (9) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| (belum dibuka) | | | |
