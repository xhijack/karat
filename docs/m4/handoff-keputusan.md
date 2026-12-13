# M4: catatan workflow orchestrator (data laporan Gate 2)

Catatan orchestrator untuk [plan.md](plan.md) bagian 11 butir 1: "orchestrator mencatat workflow ID, mulai, dan selesai
setiap gelombang dan gerbang di `docs/m4/handoff-keputusan.md`". Ditulis tahap Persiapan ORCH sesudah G4 (13 Des 2026,
HEAD `3f11b42`). Baris gelombang 5 dan angka akhir diisi S18b (K-G4-7). Bahan laporan Gate 2 (`docs/m4/report.md`,
S18) ada di bagian 1 sampai 4; keputusan orchestrator sendiri ada di [decisions.md](decisions.md).

Sumber dan cara baca:

- **Data orchestrator**: ID task, jeda, resume, dan hasil gerbang, dari catatan orchestrator. Setiap jam yang bisa
  dicek sudah dicocokkan dengan transkrip. Bila keduanya berbeda beberapa menit, yang ditulis adalah jam transkrip,
  dengan jam orchestrator di dalam kurung.
- **Mulai dan selesai (dari transkrip)**: timestamp baris pertama paling awal dan baris terakhir paling akhir di antara
  `agent-*.jsonl` di `~/.claude/projects/-home-erpnext/<sesi>/subagents/workflows/<id>/`, dengan sesi orchestrator
  `29f46c08-90ff-4805-979d-54bdb854c2a3`. Jam ditulis dalam WIB (UTC+7), UTC di dalam kurung.
- **Agen**: jumlah entri `started` di `journal.jsonl`, dengan jumlah entri `result` di dalam kurung. Agen yang di-resume
  sesudah batas pemakaian tercatat sebagai entri `started` baru, jadi selisih kedua angka adalah agen yang terputus.
- **Jam aktif** = gabungan interval [timestamp pertama, terakhir] per agen; **agen-jam** = jumlah durasi agen (plan
  bagian 11 butir 1, [bench.md](bench.md) 7.7 langkah 3). Rentang workflow tidak dipakai sebagai kecepatan. Angka di
  dokumen ini indikatif (dihitung Persiapan ORCH dengan skrip di scratch, tanpa token dan biaya). S18 menghitung
  ulang semuanya dengan skrip biaya sampai titik potong (plan bagian 11 butir 8).
- Isi transkrip tidak disalin ke repo (bench.md 7.7). Yang dibaca hanya timestamp, label `started`, dan jumlah entri.

## 1. Workflow M4

| Workflow | Isi | Task, jeda, dan resume (data orchestrator, dicek ke transkrip) | Mulai (dari transkrip) | Selesai (dari transkrip) | Agen | Jam aktif | Agen-jam | Hasil |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `wf_9e5086f3-939` | Perencanaan M4: riset tujuh area (`riset4:*`), kritik, rencana, review tiga lensa, revisi | Terkena batas 5 jam: agen `rencana M4` dan empat agen sesudahnya berhenti 11 Des 10.58; di-resume, `rencana M4` percobaan kedua mulai 13.11 | 11 Des 09.32 (02:32Z) | 11 Des 14.26 (07:26Z) | 18 (13) | 2,68 | 5,69 | Rencana diterima ORCH, `988e013` (11 Des 14.27) |
| `wf_c5a54edf-c8a` | Peluncuran pertama script gelombang 1 (`workflows/scripts/karat-m4-wave1-wf_c5a54edf-c8a.js`) | Hanya agen `Bootstrap ORCH` selama 6 detik, tanpa hasil; script yang sama langsung diluncurkan ulang sebagai `wf_42a51043-8cf` | 11 Des 14.30 (07:30Z) | 11 Des 14.30 (07:30Z) | 1 (0) | 0,00 | 0,00 | – |
| `wf_42a51043-8cf` | Bootstrap ORCH, B0, gelombang 1 (S1, S2, S3, S4, S5a, S7, lalu S6a), G1 | Task `w0qawbntg`: enam agen gelombang 1 berhenti karena batas 5 jam pukul 15.57; di-resume 18.45 (orchestrator: 18.46) sebagai task `w3v92a171` | 11 Des 14.31 (07:31Z) | 11 Des 21.22 (14:22Z) | 16 (10) | 4,04 | 9,95 | G1 lulus `ci.sh full` M3 `20261211T134747Z` (run untuk `060f712`), HEAD akhir `b0e9e4e` |
| `wf_800efa49-24f` | Review G1 (empat lensa dan verifikasi), gelombang 2 (S5b, S6b, S8, S10, S12, S13, G1-fix), G2 | Task `wz7x24iu8`: tujuh agen gelombang 2 berhenti karena batas 5 jam 11 Des 22.14; resume task `worg9u2hy` 12 Des 10.05; G2 percobaan pertama mati 12.52; resume task `ww8kmhziy` 13.05 (orchestrator: 13.10) dengan adendum `G2_RESUME` | 11 Des 21.31 (14:31Z) | 12 Des 14.17 (07:17Z) | 28 (20) | 4,71 | 14,73 | G2 lulus `ci.sh full` M3 `20261212T061211Z` (`23909e3`), HEAD akhir `6b84ef1` |
| `wf_17e62f81-b76` | Review G2 (lima lensa dan verifikasi), gelombang 3 (S9, S11, S14, S15, S17, G2-fix), G3 | Task `wfvp4jza1`: empat agen (S9, S17, G2-fix, lanjutan 2 S14) mati karena batas 5 jam pukul 16.00; resume task `wdlbjegi8` 16.06 (orchestrator: 16.08) dengan adendum `G3_ORCH` | 12 Des 14.25 (07:25Z) | 12 Des 21.04 (14:04Z) | 25 (21) | 6,56 | 14,92 | G3 lulus `ci.sh full` M3 `20261212T120745Z` (`185344f`), HEAD akhir `2104d06` |
| `wf_eec14750-c71` | Review G3 (lima lensa dan verifikasi), gelombang 4 (S16, G3-fix, G3-fix-h, lalu B12), G4 | Task `w0rekx3ag`, tanpa jeda | 12 Des 21.12 (14:12Z) | 13 Des 03.43 (20:43Z) | 17 (17) | 6,53 | 9,88 | G4 gladi resik M4 `20261212T195456Z` (`65affbf`), HEAD akhir `39ba4b0` |
| `wf_0636d90d-b18` (gelombang 5) | Persiapan ORCH, review G4 (lensa A–D) dan verifikasi, G4-fix dan S18a paralel, S18b (bench resmi, tiga run CI, perbaikan integrasi G5, commit stempel) | Dari transkrip: tanpa terputus batas pemakaian; S18b mulai 13 Des 05.32 WIB (22:32Z) sesudah G4-fix dan S18a selesai | 13 Des 03.49 (20:49Z) | 13 Des 15.26 (08:26Z, titik potong commit stempel; S18b masih menjalankan `scripts/ci.sh rust` dan pembersihan) | 13 (12; S18b belum ber-hasil saat titik potong) | 11,61 | 13,81 | G4-fix dan S18a selesai; bench resmi `s18-20261212T225000Z`; tiga run `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus untuk `ede91dd` (`20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`); commit stempel |
| Gate 2 (keputusan user, sesudah `wf_0636d90d-b18`) | Orchestrator menyajikan laporan Gate 2 final (`docs/m4/report.md`, commit stempel `9f123c9`) dan tabel usulan bagian 11; user menjawab "ya" atas semua usulan dan meminta lanjut ke M5. Orchestrator mem-push `main` `9f123c9` ke remote (hook `pre-push` `make ci` lulus) | Data orchestrator. Pencatatan keputusan oleh agen `catat Gate 2` (fase "Gate 2") di workflow pertama M5 `wf_ce175b7a-ff8`, paralel dengan riset M5 (`riset5:*`); tidak dihitung ke angka M4. Percobaan pertama terputus batas pemakaian akun sesudah enam commit (terakhir `56f6f30`, 16.22; entri transkrip terakhir 16.23 (09:23Z)); di-resume 22.00 (15:00Z) sebagai agen `catat Gate 2` kedua yang memeriksa keenam commit, melengkapi notice Werkzeug, dan menulis draf GHSA di luar repo | 13 Des 2026, sesudah titik potong commit stempel (08:26Z); pencatatan mulai 13 Des 16.03 (09:03Z) | 13 Des 2026 (commit pencatatan berjudul `(ORCH Gate 2)`) | – | – | – | Gate 2 diputuskan user: lanjut ke M5, semua usulan disetujui ([report.md](report.md) bagian 14; [decisions.md](decisions.md) bagian "Keputusan Gate 2 (13 Des 2026)", K-GATE2-1..16) |

**ID workflow gelombang 5.** Aturannya: direktori terbaru di `subagents/workflows/` yang `journal.jsonl`-nya memuat
label `S18`. Saat Persiapan ditulis, label `S18` belum muncul. Kandidatnya `wf_0636d90d-b18`: direktori terbaru,
nama script `workflows/scripts/karat-m4-wave5-wf_0636d90d-b18.js`, dan journal yang memuat `Persiapan ORCH` serta
`review G4 lensa A` sampai `D` (mulai 13 Des 03.49 WIB). S18b memastikan label `S18` ada di journal itu, lalu
mengisi baris di atas. *Dicek S18a (13 Des 2026, 05.03 WIB): journal `wf_0636d90d-b18` memuat label `S18a dokumen dan CI`
(fase "Gelombang 5a") di samping `G4-fix`, jadi ID gelombang 5 adalah `wf_0636d90d-b18`; angka sementara sampai titik
potong `feddd39` (2026-12-12T21:48:50Z): 12 agen, jam aktif 0,98, agen-jam 2,81 (skrip biaya, `docs/m4/handoff-s18.md`).*

**Jumlah akhir M4 sampai titik potong commit stempel 2026-12-13T08:26:31Z** (skrip biaya S18b, termasuk gelombang 5): 118 entri agen, jam aktif 36,13, agen-jam 68,98, biaya setara API $1.644 (laporan bagian 3–4).

**Jumlah sementara M4 sampai G4** (enam workflow pertama tabel di atas, tanpa gelombang 5):

- 105 entri agen, 81 di antaranya dengan hasil;
- jam aktif 24,52 jam dan agen-jam 55,17 jam;
- rentang kalender 11 Des 09.32 sampai 13 Des 03.43 WIB (±42,2 jam, ±1,76 hari).

Sebagai pembanding, jam aktif yang dihitung dengan cara sama untuk milestone sebelumnya (bagian 2) sama dengan
[bench.md](bench.md) bagian 3: M0 (review) 0,27, M1 5,61, M2 8,09, dan M3 24,17.

## 2. Klasifikasi direktori workflow lain (M0–M3)

Diklasifikasi dari label dan fase `journal.jsonl` beserta waktunya, lalu dicocokkan dengan nama script
`karat-<milestone>-…-<id>.js` di direktori
`~/.claude/projects/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/workflows/scripts/`.
Tiga direktori tidak punya script atas namanya sendiri, karena merupakan peluncuran ulang script lain setelah
peluncuran pertamanya berhenti: `wf_4b2f3d4c-348`, `wf_90197e32-532`, dan `wf_c2d999f3-532`. Jumlah workflow dan agen
per milestone sama dengan bench.md bagian 3: M0 (review) 1 workflow dengan 25 agen, M1 3/19, M2 4/51, dan M3 9/171.
Direktori tanpa agen tidak dihitung.

| Workflow | Milestone | Isi (fase dan label journal) | Script | Mulai (dari transkrip) | Selesai (dari transkrip) | Agen | Jam aktif |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `wf_8bbf82cf-738` | M0 (review) | Review scaffold: `review:fixture-app`, `review:oracle-infra`, `review:rust-and-docs`, dan verifikasinya | `karat-m0-scaffold-review-…` | 7 Des 08.30 (01:30Z) | 7 Des 08.47 (01:47Z) | 25 (25) | 0,27 |
| `wf_99ff1b9a-a00` | M1 | Riset M1 (`riset:lifecycle`, `auth`, `www`, `boot`, `meta`, `document`, `reportview`, `misc-realtime`) dan kritik | `karat-m1-research-…` | 7 Des 10.48 (03:48Z) | 7 Des 11.50 (04:50Z) | 9 (9) | 1,03 |
| `wf_b4483d58-591` | M1 | Gelombang 1: S0 harness, S1 fondasi, S2 auth, S3 www, S4 meta | `karat-m1-wave1-…` | 7 Des 11.56 (04:56Z) | 7 Des 14.37 (07:37Z) | 5 (5) | 2,69 |
| `wf_cf219d88-447` | M1 | Peluncuran pertama script gelombang 2: journal hanya berisi `launched`, tanpa agen | `karat-m1-wave2-…` | – | – | 0 | 0 |
| `wf_4b2f3d4c-348` | M1 | Gelombang 2 (peluncuran ulang `karat-m1-wave2-wf_cf219d88-447.js`): S5 boot, S6 realtime+misc, S7 reportview, S8 dokumen, S9 integrasi | – | 7 Des 14.40 (07:40Z) | 7 Des 16.34 (09:34Z) | 5 (5) | 1,89 |
| `wf_a5f6ef82-0ff` | M2 (dengan review M1) | Review M1 (`review:SEC`, `CORE`, `QM`, `DOC`, `RULE`) dan verifikasinya, riset M2, sintesis M2, `fix:batch1..4` | `karat-m1review-m2research-…` | 7 Des 18.49 (11:49Z) | 7 Des 20.54 (13:54Z) | 26 (23) | 2,08 |
| `wf_525c060c-83e` | M2 | Gelombang 1–2: `fix:review-m1-sisa`, S1 kontrak, S2 fixture v2, S3 redis, S4 harness, S5 query fondasi, S8 perm | `karat-m2-wave1-2-…` | 7 Des 23.27 (16:27Z) | 8 Des 01.58 (18:58Z) | 7 (7) | 2,52 |
| `wf_c873b9cf-9d7` | M2 | Peluncuran pertama gelombang 3–6 (S6, S7, S9–S15): sembilan agen terputus tanpa hasil | `karat-m2-wave3-6-…` | 8 Des 02.02 (19:02Z) | 8 Des 02.34 (19:34Z) | 9 (0) | 0,53 |
| `wf_90197e32-532` | M2 | Gelombang 3–6 (peluncuran ulang `karat-m2-wave3-6-wf_c873b9cf-9d7.js`): S6 query fields, S7 query filter, S9 integrasi perm, S10 property, S11 REST, S12 auth, S13 state redis, S14 suite, S15 penutupan | – | 8 Des 05.26 (22:26Z) | 8 Des 08.23 (01:23Z) | 9 (9) | 2,96 |
| `wf_f4f28e95-b3e` | M3 (dengan review M2) | Review M2 (`review:SEC2`, `QRY2`, `PERM2`, `ST2`, `RULE2`) dan verifikasinya, riset M3 (`riset3:*`), `fix2:batch1..3`, sintesis M3 | `karat-m2review-m3research-…` | 8 Des 08.39 (01:39Z) | 8 Des 11.06 (04:06Z) | 39 (25) | 2,45 |
| `wf_03ea0e02-6cc` | M3 | Peluncuran pertama gelombang 1–2: satu agen `S2 fixture v3` selama 10 detik, tanpa hasil | `karat-m3-wave1-2-…` | 8 Des 11.15 (04:15Z) | 8 Des 11.15 (04:15Z) | 1 (0) | 0,00 |
| `wf_c2d999f3-532` | M3 | Gelombang 1–2 (peluncuran ulang `karat-m3-wave1-2-wf_03ea0e02-6cc.js`): fixture v3, fondasi, Gerbang 1, inti dokumen, Gerbang 2 | – | 8 Des 11.23 (04:23Z) | 8 Des 18.32 (11:32Z) | 18 (12) | 4,53 |
| `wf_48da2967-d68` | M3 | Penilaian keputusan: `adr3`/`adr4`/`adr5` (kesetaraan, biaya, keamanan), `u45`, sintesis | `karat-m3-keputusan-…` | 8 Des 16.16 (09:16Z) | 8 Des 17.22 (10:22Z) | 19 (10) | 0,56 |
| `wf_cca8a142-79b` | M3 | Penerapan keputusan final: `terapkan-keputusan`, verifikasi kesetiaan dan fakta, `perbaiki-commit` | `karat-m3-keputusan-final-…` | 8 Des 17.25 (10:25Z) | 8 Des 18.11 (11:11Z) | 4 (4) | 0,77 |
| `wf_8480f32a-a08` | M3 | Gelombang 3 dan Gerbang 3 | `karat-m3-wave3-…` | 8 Des 18.34 (11:34Z) | 10 Des 11.34 (04:34Z) | 15 (8) | 3,82 |
| `wf_96b7b86f-50c` | M3 | Gelombang 4 (kerja, review L1–L7, perbaikan S20/S21) dan Gerbang 4 | `karat-m3-wave4-…` | 10 Des 11.42 (04:42Z) | 10 Des 15.25 (08:25Z) | 19 (19) | 3,72 |
| `wf_f4387ad5-289` | M3 | Gelombang 5: review L1 (L1a–L1e, verifikasi, kelengkapan), S22, Gerbang 5 | `karat-m3-wave5-l1-…` | 10 Des 15.30 (08:30Z) | 11 Des 05.24 (22:24Z) | 33 (22) | 4,43 |
| `wf_23322fe5-925` | M3 | Gelombang 6: S23 normalizer, review L1 putaran 3–4, S24, Gerbang 6 | `karat-m3-wave6-…` | 11 Des 05.30 (22:30Z) | 11 Des 09.23 (02:23Z) | 23 (23) | 3,89 |

Workflow M4 di bagian 1 juga punya script atas namanya, kecuali `wf_42a51043-8cf` (peluncuran ulang
`karat-m4-wave1-wf_c5a54edf-c8a.js`). Nama-nama script itu adalah `karat-m4-plan-wf_9e5086f3-939.js`,
`karat-m4-wave2-wf_800efa49-24f.js`, `karat-m4-wave3-wf_17e62f81-b76.js`, `karat-m4-wave4-wf_eec14750-c71.js`, dan
`karat-m4-wave5-wf_0636d90d-b18.js`.

## 3. Transkrip orchestrator dan subagen lepas

- **Sesi orchestrator**: `~/.claude/projects/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3.jsonl`. Baris pertama
  bertanggal 7 Des 08.18 WIB (01:18Z), dan sesi ini masih berjalan. Isinya mencakup M0 sampai M4, termasuk akhir M3.
  Sebagai batas M3/M4 di sesi ini, S18 dapat memakai baris pertama yang menyebut `wf_9e5086f3-939`, yaitu peluncuran
  perencanaan M4 pada 11 Des 09.32 WIB (02:32Z). Workflow terakhir M3 (`wf_23322fe5-925`) selesai 09.23 WIB.
- **Sesi lain** di `~/.claude/projects/-home-erpnext/*.jsonl`: ada empat berkas lain (`30413b2f…`, `5ec3b3c1…`,
  `7bb1e7b7…`, `b6fc1540…`). Tidak satu pun berada di rentang M4 dengan direktori kerja `karat`: dua bertanggal
  Okt–Nov 2026, satu bertanggal 7–8 Des untuk proyek lain (dtamu, frappe-bench), dan satu sesi 3 menit pada 8 Des
  (rentang M3) dengan direktori kerja `/home/erpnext`. Direktori proyek lain di `~/.claude/projects/` (dtamu,
  frappe-bench, frappe-docker-v16, aisquad) bukan Karat. Untuk biaya M4, sesi orchestrator yang dihitung hanya
  `29f46c08…`.
- **Subagen lepas**: `29f46c08…/subagents/agent-*.jsonl` berisi tiga transkrip, semuanya 8 Des 14.13–15.00 WIB
  (rentang M3; dua di antaranya bermeta tahap S5 M3, sanitasi HTML, dan satu tanpa meta). **Tidak ada subagen lepas di
  M4.**

## 4. Kejadian yang memengaruhi kecepatan dan biaya

- **Batas pemakaian 5 jam** memutus empat workflow M4: perencanaan (11 Des 10.58), gelombang 1 (11 Des 15.57),
  gelombang 2 (11 Des 22.14, dilanjutkan esok paginya), dan gelombang 3 (12 Des 16.00). Selain itu G2 percobaan pertama
  mati 12 Des 12.52. Agen yang terputus dijalankan ulang dari commit dan handoff-nya (pola K-W3-9), sehingga token
  percobaan pertama ikut terhitung di biaya. Jeda tanpa agen tidak masuk jam aktif.
- **Akun berganti dua kali** di tengah M4, keduanya pada 12 Des (dicatat orchestrator; identitas akun tidak
  dicatat). Biaya setara API S18 dihitung dari `usage` transkrip, jadi tidak bergantung akun. Tagihan langganan per
  akun bisa berbeda dari angka itu (bench.md 7.6 butir 4).
- Gelombang 4 (`wf_eec14750-c71`) tidak terputus. G4 memakai lima run gladi resik, dan hanya run kelima yang lulus
  ([handoff-wave4.md](handoff-wave4.md) bagian 3.5).
