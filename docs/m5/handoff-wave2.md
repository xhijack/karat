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
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty` | selesai 18.13: HEAD `06a6872` bersih, tanpa proses tahap atau container `karat-m5-*`, tanpa `.dirty`/`.window`; 24 kunci Redis bocor `karat_test_s11mm_*`/`karat_test_s11sjt_*` (`defaults::*`, uji DB S11) dihapus; prune awal: target 8,3 GB tetap, `/` 10 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, `test-cost.sh`, self-test harness `--repeat 2`, permintaan handoff ke G2 | sebagian: `make check` rc 0 (1757 lulus, 0 gagal, 3 diabaikan, 5m43s), `cargo deny` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `res-lock --self-test` 40/0, `commit-own-test` 495/0, `test-cost.sh` 66/0, `ci-stats --self-test` 0 gagal, `check-m4-docs` LULUS; `scripts/ci.sh rust` `20261215T113448Z` (`d80d718`) GAGAL di `stub_registry` (penanda STUB di komentar uji G2), diperbaiki `b99a3d1`; run ulang `20261215T113903Z` (`b99a3d1`) LULUS (`rust` ok 252 dtk, `check-m4-docs` final LULUS); self-test harness `--repeat 2` di jendela | `d2446cc`, `f66dcc9`, `d80d718`, `b99a3d1` |
| (2) Jendela `G2-wave2` | berjalan (bagian "Progres jendela") | |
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
| W1 Buka jendela `G2-wave2`, pemulihan dan verifikasi pembuka | 18.44 | 18.46 | `oracle_window_begin G2-wave2`: pid 1000340, token di scratch `m5-g2/window.env`, `.dirty` ditulis (`prev=` kosong); jam DB `2026-12-15 11:44:11`. `restore_oracle` jatuh ke impor penuh 44,5 dtk (skrip cek G2 tanpa `cargo` di PATH, biner `karat-difftest` tidak dibangun; bukan cacat harness), lalu `verify-v5` `JUMLAH BEDA 0`, counter 94 entri sama dengan `karat_pristine` (`tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0), berkas oracle cocok `files-v4.sha256`, `karat_pristine` cocok `pristine-v5.sums`, `reset-db --verify-only` sama, `tabSessions` 0 |
| W2 Self-test harness `--repeat 2` | 18.47 | 18.48 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2`: 22/22 (11 skenario x 2, termasuk `ddl_*` dan `settle_job_karat` terhadap oracle hidup), 94 PASS, 0 FAIL, 0 DEV, 0 5xx, 72 dtk |
| W3 Self-check semua skenario `milestone: M5` (64) `--repeat 3` berpemulihan (gerbang flake M5-D3; memuat daftar reset/ddl gelombang 2 S9, S10, S11, S14, S15, G1-fix-b) | 18.47 | 19.02 | `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only-exact <64 skenario M5> --repeat 3`: **191/192**, 1.973 PASS, 1 FAIL, 0 DEV, 877 dtk (reset 132 kali 97,5 dtk; tunggu job 420 kali 190 dtk). Satu-satunya gagal: `write/perm_manager/add_update_remove` (S15) putaran 3/3 langkah 4, urutan dua baris Custom DocPerm level 0 (System Manager vs KT Manager) bertukar antara oracle sisi A dan B: upstream `get_permissions` `order_by="permlevel"` dan nama baris hash acak, jadi urutan seri tidak ditentukan. Semua skenario reset/ddl gelombang 2 lainnya lulus 3/3. `write/jobs` paling mahal (367 dtk/18 run; `scheduled_job_type_stop` ±105 dtk per run, langkah croniter `CroniterBadDateError`) |
| W3b Perbaikan harness skenario S15 | 19.02 | 19.05 | langkah 4 `add_update_remove` kini `unordered: ["body.message", ...]` (isi tiap baris tetap dibandingkan; pola K29/K31, tanpa melonggarkan isi); self-check `--repeat 5` 5/5, 110 PASS |
| W4 Oracle vs Karat penuh `--milestone M4 --repeat 3 --property 1000` (O4, gerbang flake; memuat daftar oracle vs Karat gelombang 2 dan skenario yang dimigrasi ke worker) | | | belum |
