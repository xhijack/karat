# M5: catatan workflow orchestrator (data laporan M5)

Catatan orchestrator untuk [plan.md](plan.md) bagian 11 butir 1: orchestrator mencatat ID workflow, ID task, mulai,
selesai, jeda, dan resume setiap gelombang dan gerbang di sini, dengan peta workflow → milestone di
[workflows.tsv](workflows.tsv). Dokumen ini ditulis Bootstrap ORCH bagian A pada 14 Des 2026; baris berikutnya
ditambahkan ORCH di setiap gerbang. Keputusan orchestrator ada di "Riwayat revisi" [plan.md](plan.md) dan, sesudah S1,
di `decisions.md`. Penulisnya hanya ORCH (plan bagian 9 "Satu penulis per file bersama").

Sumber dan cara baca mengikuti [docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian "Sumber dan cara
baca":

- **Data orchestrator** mencakup ID task, jeda, resume, dan hasil gerbang. Jam yang bisa dicek dicocokkan dengan
  transkrip.
- **Mulai dan selesai**: timestamp baris pertama paling awal dan baris terakhir paling akhir di antara
  `agent-*.jsonl` di `~/.claude/projects/-home-erpnext/<sesi>/subagents/workflows/<id>/`. Sesi orchestrator:
  `29f46c08-90ff-4805-979d-54bdb854c2a3`. Jam ditulis WIB (UTC+7), UTC dalam kurung.
- **Agen**: jumlah entri `started` di `journal.jsonl`, dengan jumlah entri `result` dalam kurung.
- **Jam aktif** adalah gabungan interval [timestamp pertama, terakhir] per agen. **Agen-jam** adalah jumlah durasi
  agen.
- Angka di sini indikatif: dihitung Bootstrap ORCH dengan skrip kecil di scratch dari timestamp dan label saja, tanpa
  token dan biaya. S26 menghitung ulang semuanya dengan `scripts/report/cost.py` sampai titik potong (plan bagian 11
  butir 2 dan 8).
- Isi transkrip tidak disalin ke repo. Repo ini publik (K-M5-2): tidak ada data pribadi atau identitas akun.

## 1. Workflow M5

| Workflow | Isi | Task, jeda, dan resume | Mulai (dari transkrip) | Selesai (dari transkrip) | Agen | Jam aktif | Agen-jam | Hasil |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `wf_ce175b7a-ff8` (script `karat-gate2-m5-plan-wf_ce175b7a-ff8.js`) | Fase "Gate 2": pencatatan keputusan Gate 2 oleh agen `catat Gate 2`, tidak dihitung ke M4 maupun M5. Perencanaan M5: riset delapan area (`riset5:timeline`, `customize`, `users`, `jobs`, `auth`, `cli`, `acceptance`, `ci`), `kritik M5`, `rencana M5`, review tiga lensa (`review:acceptance`, `review:feasibility`, `review:fidelity`), dan `revisi M5` | **Percobaan pertama**: 15 agen mulai 13 Des 16.03 (09:03Z). Terputus batas pemakaian mingguan akun (data orchestrator) pukul 16.23–16.24 (09:23–09:24Z). `catat Gate 2` berhenti sesudah enam commit (terakhir `56f6f30`, 16.22), dan lima agen riset pertama berhenti tanpa hasil. Sembilan entri sesudahnya (`riset5:cli`, `acceptance`, `ci`, kritik, rencana, tiga review, revisi) tercatat `started` pada 16.23–16.24 tanpa kerja (16 baris transkrip per agen, durasi < 1 menit). **Resume** 22.00 (15:00Z), dengan script yang sama diperbarui pukul 22.00, sebagai 15 entri baru. Sesudah resume tanpa jeda: riset 22.00–23.03, kritik 23.03–23.24, rencana 23.24–00.03, review 00.03–00.24, revisi 00.24–00.54 | 13 Des 16.03 (09:03Z) | 14 Des 00.54 (13 Des 17:54Z) | 30 (15); tanpa `catat Gate 2`: 28 (14) | 3,25 (tanpa `catat Gate 2`: 3,25) | 9,17 (tanpa `catat Gate 2`: 8,45; `catat Gate 2` sendiri 0,73) | Pencatatan Gate 2 selesai (`10a376d`, `8ebe1aa`, 13 Des 22.04). Draft rencana revisi 1. ORCH meng-commit riset, kritik, dan rencana sebagai `481c844` dan ADR 0007 sebagai `60c4855` (14 Des 04.45), lalu menerima rencana (K-M5-1) sesudah user menjawab U9 (K-M5-2) |
| `wf_85420bf3-f50` (script `karat-m5-wave1-wf_85420bf3-f50.js`) | Menurut label script: fase "Bootstrap" (`bootstrap M5 A`, `bootstrap M5 B`), "Review pembuka" (`review pembuka A`, `B`), gelombang 1 (S1–S8), dan "Gerbang 1". Bootstrap ORCH bagian A berjalan sendirian; agen lain menunggu. Fase "Gerbang 1" tidak sempat jalan dan dipindah ke `wf_af18f0f5-f41` | Bootstrap A sendirian 04.51–05.07. Lalu paralel: bootstrap B 05.07–05.31, review pembuka A 05.07–05.23 dan B 05.07–05.26, S4 05.07–05.47. S1 05.31–06.21, lanjutan 2 06.21–06.38. S2, S3, S5, S6, S7, S8 mulai 06.38: S3 dan S5 selesai 07.59, S7 08.32; S8 berhenti 07.55 (lanjutan 2 07.55–08.18), S6 08.02 (lanjutan 2 08.02–08.21), S2 08.02 (lanjutan 2 08.02–±08.36). **S2 lanjutan 2 terputus** ±08.36 (01:36Z) karena batas pemakaian 5 jam akun (data orchestrator), tanpa hasil; progresnya ada di commit dan `handoff-s02.md`. Sepanjang gelombang slot OE/Playwright `res-lock.sh` ditolak karena swap terpakai > 6 GiB (diganti K-M5-4) | 14 Des 04.51 (13 Des 21:51Z) | 14 Des 08.36 (01:36Z) | 16 (15) | 3,76 | 12,96 | Bootstrap A (`f26b598`, `37e3857`, `921087c`, `ea88a55`) dan B (`8a8840b` `res-lock.sh`, `scripts/report/`, pembersihan G11) selesai; review pembuka lensa A dan B (`review-g0.md`, diverifikasi S1 `7a79a99`). S3, S4, S5, S7 `done`; S1, S2, S6, S8 `partial` (kode selesai, verifikasi OE dan Playwright tertahan semafor swap, diserahkan ke G1 dan penutupan gelombang 1). G1 belum jalan |
| `wf_af18f0f5-f41` (script `karat-m5-g1-wf_af18f0f5-f41.js`) | Menurut label dan fase di `journal.jsonl`: "ORCH" (`ORCH pasca-gelombang 1`, sendirian; agen lain menunggu), "Penutupan gelombang 1" (`S1`, `S2`, `S3`, `S7`, `S8 penutupan`, `S8 penutupan lanjutan 2`), "Gerbang 1" (dua agen `Gerbang 1`), "Review G1" (`ORCH owners gelombang 2` dan lima reviewer `review G1 A`..`E`), "Verifikasi" (`verifikasi G1 A`..`E`), dan "Catat" (`catat review G1`) | ORCH pasca-gelombang 1 09.06–09.22. Penutupan: S2 09.22–09.47, S3 09.22–09.59, S1 09.47–10.09, S8 09.47–10.08 (lanjutan 2 10.08–10.21), S7 09.47–10.20. Gerbang 1: agen pertama 10.21–±12.01 **terputus batas pemakaian** tanpa hasil (data `handoff-wave1.md`); jeda tanpa agen ±6,0 jam; agen pengganti 18.04–19.05 (jendela kedua `G1-fixture-v5-2` 18.14–19.01). Review G1: `ORCH owners gelombang 2` 19.05–19.17 paralel dengan lima reviewer 19.05–19.28 (baca saja); verifikator per lensa mulai begitu reviewernya selesai, 19.17–19.34; `catat review G1` 19.34–19.50 | 14 Des 09.06 (02:06Z) | 14 Des 19.50 (12:49Z), `catat review G1` | 21 (20); tanpa hasil hanya `Gerbang 1` pertama (terputus). Data orchestrator menyebut 28 agen; `journal.jsonl` dan `agent-*.jsonl` direktori ini hanya memuat 21 entri `started` dan 21 transkrip (selisih tidak terjelaskan dari berkas, dicatat apa adanya) | 4,67 (jeda tanpa agen 12.01–18.04 tidak dihitung) | 7,88 | ORCH pasca-gelombang 1 (bagian 8): `2755d73` (K-M5-4 `res-lock.sh`), `fedfae9` (K-M5-5 `check-m4-docs.sh`), `337e19b` (`decisions.md` K-M5-4..14), `061daa5`, `8c34d7f`. Penutupan gelombang 1: `04e5f89`..`ea969cd` (termasuk `ab9feb8` ORCH atas permintaan S3). G1: `f80e59b`..`906cabc` (fixture v5 `d6d54ba`, `ci.sh full` M4 di v5 lulus `fe9d9eb`, `handoff-wave1.md`). ORCH owners gelombang 2 (bagian 9): `0fbf922`. **Review G1** (`review-g1.md`, commit `catat review G1`): 75 butir (58 checked, 17 unchecked dibawa ke G2), 19 temuan semuanya CONFIRMED: 0 blocker, 2 major (G1E-1 DocType fixture v5 `Unported`; G1B-2 `requireRestoredRun` lolos ke oracle hidup), 17 minor, semua M5. Rute diputuskan ORCH sesudahnya (K-M5-20..29, `decisions.md`). Commit `catat review G1`: `e5c39e2`; push `main` `e5c39e2` ke origin dilakukan orchestrator sesudah workflow ini |
| `wf_fdc86ea9-766` (script `karat-m5-w2-wf_fdc86ea9-766.js`) | Menurut label dan fase di `journal.jsonl`: "ORCH pra-gelombang 2" (sendirian; agen lain menunggu), "Gelombang 2" (S3b, S9..S15, `G1-fix`, `G1-fix-b`, `S10`/`S14 ... lanjutan 2`), "Gerbang 2", "Review G2" (`ORCH owners gelombang 3` dan lima reviewer `review G2 A`..`E`), "Verifikasi" (`verifikasi G2 A`..`E`), dan "Catat" (`catat review G2`) | ORCH pra-gelombang 2 19.59–20.31. **Run 1** gelombang 2, 14 Des 20.31–21.51: S12 selesai 21.32, lalu S13 mulai; G1-fix, S11, dan G1-fix-b mulai 21.45 tanpa kerja (17 baris transkrip per agen); **terputus batas pemakaian** ±21.50 (catatan resume ORCH `effcd34`); jeda tanpa agen ±10,4 jam. **Run 2**, 15 Des 08.18–10.04: S15 selesai 08.54, S14 09.24, S10 09.38; G1-fix (08.54), S11 (09.24), dan G1-fix-b (09.38) mengisi slot yang kosong; `S14`/`S10 lanjutan 2` mulai 10.00 tanpa kerja; **terputus batas pemakaian** (transkrip terakhir 10.04, `3722e56` menyebut ±11.10); jeda ±3,2 jam. **Run 3** 13.17–14.21: S13 selesai 13.55, S9 14.01; **sesi orchestrator berakhir** ±14.15 (`52c08b7`); jeda ±0,7 jam. **Run 4** 15.04–15.08: enam agen berhenti tanpa hasil; jeda ±1,5 jam (**reboot host** ±16.27 menurut `uptime` 15 Des 22.25 "up 5:58"; `handoff-wave2.md` bagian 1 menyebut ±2 jam sebelum 18.13). **Run 5** 16.38–18.12: G1-fix selesai 17.05, S14 lanjutan 2 17.52, S11 17.53, G1-fix-b 17.57, S10 lanjutan 2 18.00, S3b 18.12. Gerbang 2 18.12–21.07 (jendela `G2-wave2` 18.44–21.06). Review G2: `ORCH owners gelombang 3` 21.07–21.21 paralel dengan lima reviewer 21.07–21.29 (baca saja); verifikator per lensa mulai begitu reviewernya selesai, 21.23–21.49; `catat review G2` 21.49–22.09. **Selesai** 15 Des 22.09 (15:09Z) | 14 Des 19.59 (12:59Z) | 15 Des 22.09 (15:09Z), `catat review G2` | 55 (26); tanpa hasil 29 entri gelombang 2 yang terputus (lima di antaranya tanpa kerja) | 10,31 (jeda tanpa agen ±15,9 jam tidak dihitung) | 38,10 | ORCH pra-gelombang 2 (bagian 10): `412758c`..`02b67c7` (K-M5-20..29 di `decisions.md`; integrasi kecil `1011826`, `7d40cef`, `5aec491`, `7cec330`). Gelombang 2: commit tahap `b988c9e`..`06a6872`, termasuk commit ORCH atas permintaan tahap dan catatan resume `effcd34`, `3722e56`, `52c08b7`. G2: `93a664e`..`c9ad4c9` ([handoff-wave2.md](handoff-wave2.md); `ci.sh full` M4 lulus `20261215T130939Z`, `oracle-final` lulus `20261215T140534Z`; proyeksi CI di atas 42 menit, jadi `G2-fix-c` O2b diusulkan dengan draft ADR 0009; proyeksi milestone ±10,3–10,6 H, U3 ke user). ORCH owners gelombang 3 (bagian 11): `d441cc4`. **Review G2** ([review-g2.md](review-g2.md), commit `catat review G2`): 75 butir (62 checked, 13 unchecked dibawa ke G3), 13 temuan reviewer: 12 CONFIRMED dan 1 PLAUSIBLE (G2A-2), tidak ada yang ditolak, ditambah temuan samping verifikator G2A-4 (belum dinilai). Severity: 0 blocker, 2 major (G2D-1 revoke izin lintas proses basi sampai TTL L1 di bawah beban serentak; G2E-1 pagar `disable_user_pass_login` dan Google indexing fail-open karena Check `'0'` truthy), 11 minor, semua M5. Rute diputuskan ORCH sesudahnya (K-M5-30..38, `decisions.md`; dicatat di `wf_a27a395f-ba5`). Commit `catat review G2`: `bfa4c8b`; push `main` `bfa4c8b` ke origin dilakukan orchestrator 15 Des sesudah workflow ini (hook `pre-push` `make ci` lulus) |
| `wf_a27a395f-ba5` (script `karat-m5-w3-wf_a27a395f-ba5.js`) | Menurut label dan fase di `journal.jsonl`: "Gelombang 3" (`ORCH pra-gelombang 3`, `G2-fix keamanan dan paritas`, `G2-fix-b schema dan antrean`, `S16 Customize III`, `S17 Users II`, `S20 Jobs IV` mulai serentak; `S19 Timeline II`, `S18 Users III`, `S21 CLI I`, dan `G2-fix-c CI dan harness` mengambil slot kosong, maksimal 6 serentak; tiap tahap boleh lanjutan sampai ke-3), "ORCH pra-G3" (sendirian), "Gerbang 3" (jendela `G3-wave3` dan `G3-wave3b`), "Review G3" (`ORCH owners gelombang 4` dan lima reviewer `review G3 lensa A`..`E`), "Verifikasi" (`verifikasi G3 lensa A`..`E`), dan "Catat" (`catat review G3`) | **Run 1** 15 Des 22.21–16 Des 00.14: enam agen pertama mulai 22.21 (ORCH pra-gelombang 3 bersamaan dengan G2-fix, G2-fix-b, S16, S17, dan S20, tanpa fase ORCH sendirian); ORCH pra-gelombang 3 selesai 22.43, lalu S19 mulai; G2-fix-b selesai 23.39, lalu S18 mulai. **Terputus systemd-oomd** 16 Des 00.14 (jurnal: scope VS Code 325 proses, termasuk sesi orchestrator); enam agen tanpa hasil; jeda tanpa agen ±9,1 jam. **Run 2** 16 Des 09.17–10.38: G2-fix selesai 09.57, lalu S21 mulai; S19 selesai 10.25, lalu G2-fix-c mulai. **Terputus batas pemakaian mingguan** akun 10.32–10.38 (pesan batas di transkrip); enam agen tanpa hasil; jeda ±47,3 jam. **Run 3** 18 Des 09.57–10.03: enam agen (S16, S17, S18, S20, S21, G2-fix-c) berhenti tanpa hasil, **systemd-oomd** 10.04 (VS Code 175 proses, Chrome 142); jeda ±3,6 jam. **Run 4** 13.39–17.39: enam entri (ORCH pra-gelombang 3, S20, S16, S17, G2-fix-b, G2-fix) berhenti ±1 menit tanpa hasil (13.39–13.40; sebabnya tidak tercatat di berkas); lalu S16 13.41–14.19, S17 13.41–14.25, S20 13.41–14.28, S18 14.26–15.09 (lanjutan 2 15.09–15.11), S21 14.28–15.07, G2-fix-c 15.07–16.26 (paling banyak tiga serentak di awal, sesudahnya dua); ORCH pra-G3 16.29–17.13 sendirian; Gerbang 3 mulai 17.13 dan **terputus systemd-oomd** 17.39 (VS Code 135 proses, tanpa hasil; [handoff-wave3.md](handoff-wave3.md) bagian 11); jeda ±3,1 jam. **Run 5** mulai 20.48: Gerbang 3 lanjutan 20.48–19 Des 01.06 (jendela `G3-wave3` 21.32–01.00), lanjutan 2 01.06–02.22 (jendela `G3-wave3b` 01.22–02.19). Review G3 19 Des, paling banyak dua agen serentak (permintaan user 18 Des): reviewer A dan B 02.22–02.34, C 02.39–02.48, D 02.44–02.56, E 02.56–03.09; verifikator per lensa mulai begitu reviewernya selesai, 02.34–03.18; `ORCH owners gelombang 4` 03.04–03.16; `catat review G3` 03.18–03.42. Run 5 adalah resume ke-6 task `wlm85mtls`; workflow selesai sesudah `catat review G3`. Push gerbang G3 oleh orchestrator 19 Des: hook `pre-push` (`scripts/ci.sh` lewat `scripts/heavy.sh`) lulus `20261218T204758Z` (rust 377 dtk), tetapi koneksi ke GitHub ditutup remote (exit 141, tanpa push); ulangan lulus `20261218T205746Z` (rust 365 dtk, acceptance 3 ok) dan push `bfa4c8b..4c51c33` ±04.03 | 15 Des 22.21 (15:21Z) | **SELESAI** 19 Des ±03.42 (20:42Z, `catat review G3`) | 51 (26); tanpa hasil 24 entri gelombang 3 yang terputus (enam di antaranya berhenti ±1 menit 18 Des 13.39) dan agen Gerbang 3 pertama (oomd) | ±14,2 (jeda tanpa agen ±63,2 jam tidak dihitung) | ±33,3 | ORCH pra-gelombang 3 (bagian 12): `753026a` (owners G2-fix*), `fd1761f` (K-M5-30..38, plan, dokumen kecil), `ed61979` (baris workflow), `34c61ea`, `8c717fa`. Gelombang 3: commit tahap `320708f`..`6a5d56b`, termasuk commit ORCH atas permintaan tahap (mis. `dbad63b`, `4618a89`, `5231483`); kesembilan tahap (S16..S21, G2-fix, G2-fix-b, G2-fix-c) mengembalikan hasil. Di antara run, orchestrator meng-commit `d920828` (K-M5-39..42, keputusan user atas pertanyaan G2) dan catatan lanjutan `3655fed`, `a80f104`. ORCH pra-G3 (bagian 13): `1ca9353`, `849aa3e`, `ba2f14f`, `5f9c3ec` (K-M5-43..46). G3: `1efd4be`..`e26a542` ([handoff-wave3.md](handoff-wave3.md); `ci.sh full` M4 lulus `20261218T182316Z` untuk kode akhir `0862187`, termasuk G3-fix-d). ORCH owners gelombang 4 (bagian 14): `cb22615`. **Review G3** ([review-g3.md](review-g3.md), commit `catat review G3`): 75 butir (67 checked, 8 unchecked dibawa ke G4), 11 temuan reviewer, semuanya CONFIRMED, tidak ada yang ditolak. Severity: 0 blocker, 4 major (G3B-1 `reset_password` membocorkan keberadaan user aktif bila ada Email Account keluar; G3B-2 D-4 Security Alert jatuh sesudah commit tengah `clear_sessions`, sandi berganti tanpa Version; G3C-2 satu komentar teks polos membuat `getdoc`/`savedocs` dokumen 501 untuk semua user; G3D-1 pagar slot scheduler ber-TTL 24 jam membuat job terjadwal macet sesudah job gagal sebelum Start atau sesudah restore), 7 minor, semua M5. Rute, termasuk K-M5-45 (a)-(e) dan usulan G3-fix-a..c handoff-wave3, diputuskan ORCH pasca-G3 (K-M5-47..59, workflow `wf_d6bd5f78-f07`, bagian 15). Commit orchestrator sesudah push: `395579e` (`scripts/heavy.sh`, K-M5-59) |
| `wf_d6bd5f78-f07` (script `karat-m5-w4-wf_d6bd5f78-f07.js`) | Menurut fase script: "ORCH pasca-G3" (sendirian; agen lain menunggu), "Gelombang 4" (G3-fix-u, G3-fix-j, S23, G3-fix-h, S22 sesudah G3-fix-j, S25, S24 terakhir; paling banyak 2 serentak, tiap tahap boleh lanjutan sampai ke-3), "Gerbang 4", "Review G4" (lima reviewer `review G4 lensa A`..`E` dan `ORCH owners gelombang 5`), "Verifikasi", dan "Catat" (`catat review G4`) | **Run 1** 19 Des 04.04–05.05: `ORCH pasca-G3` 04.04–04.21 sendirian (bagian 15); G3-fix-u dan G3-fix-j 04.21–05.05. **Terputus batas pemakaian 5 jam** 05.05 (kata orchestrator di transkrip): kedua agen tanpa hasil, dan lima entri antrean (S23, G3-fix-h, S22, S25, S24) tercatat mulai lalu berhenti 05.05 tanpa kerja; jeda tanpa agen ±6,1 jam. **Run 2** mulai 11.09 (resume task `wu9ftaqbe`; hasil `ORCH pasca-G3` diambil dari journal): G3-fix-u 11.09–13.25, G3-fix-j 11.09–12.18, S23 12.18–16.22, G3-fix-h 13.25–15.27, S22 15.27–18.00 (lanjutan 2 18.00–18.11), S25 16.22–17.51, S24 18.11–19.39 (lanjutan 2 19.39–20.42), paling banyak dua serentak. Gerbang 4 20.47–20 Des 00.26 (jendela G4 21.46–00.21). Review G4 20 Des, paling banyak dua agen serentak: reviewer A 00.29–00.43, B 00.29–00.41, C 00.50–01.05, D 00.52–01.06, E 01.12–01.25; verifikator per lensa mulai begitu reviewernya selesai, 00.41–01.37; `ORCH owners gelombang 5` 01.13–01.25; `catat review G4` 01.37–01.58. Resume menurut data orchestrator (ID task): 19 Des ±11.20 task `wu9ftaqbe` sesudah batas pemakaian, 19 Des ±20.58 task `wbushxpca` untuk Gerbang 4, dan 20 Des ±00.38 task `w2mqv3k9i` untuk review G4; transkrip agen pertama sesudah ketiganya mulai 11.09, 20.47, dan 00.29 (selisih ±10 menit tidak dijelaskan berkas). Workflow selesai sesudah `catat review G4`. Push gerbang G4 oleh orchestrator 20 Des ±02.10 (HEAD `b35a611`) | 19 Des 04.04 (18 Des 21:04Z) | **SELESAI** 20 Des ±01.58 (18:58Z, `catat review G4`) | 30 (23); tanpa hasil tujuh entri run 1 yang terputus (G3-fix-u, G3-fix-j, dan lima entri antrean) | ±15,7 (jeda tanpa agen ±6,1 jam tidak dihitung) | ±24,1 | ORCH pasca-G3 (bagian 15): `9917a61`, `6e17c8a`, `a9d7faa`, `32d86bb`, `86f97df` (baris workflow ini). Gelombang 4: commit tahap `d9c11d9`..`e05005d`, termasuk commit G3-fix-u dan G3-fix-j run 1 sebelum terputus (`9c608b7`, `f9a9bc9`, `6bf6d31`, `f211c97`) dan commit ORCH atas permintaan tahap (`86d805e`, `bb097bc`, `e59604d`, `5904da4`, `0995b11`, `fb7be55`, `ee76b51`); ketujuh tahap mengembalikan hasil di run 2. Di antara run orchestrator meng-commit `a2dd5ea` (K-M5-60, anggaran CI gerbang M5 55 menit, opsi C ADR 0009 diputuskan user); sebelum Gerbang 4 `948e296` (K-M5-61..65). G4: `b7525bb`..`f351af9` ([handoff-wave4.md](handoff-wave4.md)). Gerbang 4 **partial**: gladi W7b `20261219T163102Z` 2.693 dtk (di dalam anggaran 55 menit) gagal di oracle vs Karat oleh G4-A, G4-B, G4-C; K-M5-66 `0cfb1b0` (G4-fix, gladi ulang G4 sebelum S26b). ORCH owners gelombang 5 (bagian 16): `f8f89f0`. **Review G4** ([review-g4.md](review-g4.md), commit `catat review G4`): 75 butir (65 checked, 10 unchecked dibawa ke laporan M5), 23 temuan reviewer, semuanya CONFIRMED, tidak ada yang ditolak; G4A-1 dan G4D-1 cacat yang sama. Severity: 0 blocker, 8 major (G4A-1/G4D-1 satu aturan `route_redirects` di luar subset terjemahan yang diterima saat simpan membuat semua halaman web selain `/desk`, termasuk `/login`, 501 untuk semua user; G4B-1 `reset_password` membuka lagi enumerasi user lewat pagar S-DOC-08; G4B-2 endpoint `update_password` menjawab 501 sesudah commit `clear_sessions`, padahal sandi sudah berganti; G4B-3 fail-safe DEV-45 `get_next` dilewati lewat huruf besar atau lipatan Unicode; G4B-4 `add_comment` lewat `run_doc_method` memalsukan penulis Comment tanpa putusan U5; G4E-1 rute G4-A (a) melepas pembanding definisi kolom `rename_fieldname`; G4E-3 rute G4-B (a) memakai `frappe.clear_cache()` yang tidak menyiarkan ke worker lain), 15 minor, semua M5. `catat review G4`: `b35a611`. Rute diputuskan orchestrator 20 Des ±02.30 dan dicatat ORCH pasca-G4 (K-M5-67..K-M5-81, workflow `wf_abcae2f0-6ad`, bagian 17) |
| `wf_abcae2f0-6ad` (script `karat-m5-w5`, salinan orchestrator; belum ada di `workflows/scripts/` saat ditulis) | Menurut fase script dan label `journal.jsonl`: "ORCH pasca-G4" (sendirian; agen lain menunggu), "Gelombang 5a" (`G4-fix-h harness dan CI`, `G4-fix-u aplikasi`, `G4-fix-j website, core, CLI`, `S26a dokumen penutupan`; paling banyak 2 serentak, urutan antrean K-M5-79), "Gladi ulang G4" (`Gladi ulang G4`), dan "S26b". Fase S26b tidak jalan karena gladi ulang G4 partial (K-M5-66 butir 6) | Satu run tanpa jeda, terputus, atau resume (task `wt118xzh4` menurut metadata workflow). `ORCH pasca-G4` 02.08–02.33 sendirian (bagian 17). Gelombang 5a: G4-fix-u 02.33–04.43 dan G4-fix-h 02.33–04.58; G4-fix-j 04.43–06.33 mengisi slot G4-fix-u, S26a 04.58–05.27 mengisi slot G4-fix-h. `Gladi ulang G4` 06.33–10.00 sendirian (jendela `G4-ulang-m5` 06.46–09.50, tiga run gladi R1–R3; [handoff-wave4.md](handoff-wave4.md) bagian 13). Workflow selesai sesudah gladi ulang partial; gelombang 5b diluncurkan sebagai workflow baru `wf_16c9fdbc-076` | 20 Des 02.08 (19 Des 19:08Z) | **SELESAI** 20 Des 10.00 (03:00Z, `Gladi ulang G4`) | 6 (6) | 7,86 | 10,75 | ORCH pasca-G4 (bagian 17): `637e8cb`, `d263012`, `b6a6c9c`, `47f1b11`. Gelombang 5a: G4-fix-u `8e2933d`..`6e15d90` (termasuk `3bf847b`, hunk `bridge.rs` lewat baris G4 `*` yang disahkan K-M5-82 e), G4-fix-h `19772fb`..`8717d0f`, S26a `cd340a6`..`6273c68` (termasuk `8d58df0` ORCH atas permintaan S26a), G4-fix-j `3a34979`, `c1f1dec`..`168083c`; keempatnya `done`. **Gladi ulang G4 PARTIAL** (`65bf5d4`, `bd652b4`, `a5d10a5`, `c555da8`, `7b7fdac`, `416f838`): R1 `20261219T235716Z` lulus 2.713 dtk untuk `bd652b4`, tetapi dua perbaikan integrasi sesudahnya mewajibkan gladi diulang (K-M5-67); R2 `20261220T004710Z` GAGAL 2.697 dtk (ras tick scheduler oracle, diperbaiki `7b7fdac`); R3 `20261220T015018Z` GAGAL 3.581 dtk (G4-C berulang di oracle vs Karat dan `backup-rt` macet 45 menit, diperbaiki `416f838`). Jendela ditutup 09.50 dengan oracle pristine (verify-v5 0). Rute sesudahnya: K-M5-82 dan K-M5-83 (ORCH pasca-gladi, bagian 18) |
| `wf_16c9fdbc-076` (script `karat-m5-w5b`, salinan orchestrator; belum ada di `workflows/scripts/` saat ditulis) | Menurut fase script: "Verifikasi" (`ORCH pasca-gladi` bersama verifikator baca-saja `Verifikasi P (akun, Desk, keamanan)`, lalu verifikator W dan skeptis per lensa; paling banyak 2 serentak), "Catat verifikasi" (review-g4 bagian 6, K-M5-84 dan seterusnya, owners), "Gelombang 5b" (G4-fix-h, G4-fix-j, dan G4-fix-u bila dirutekan), "Gladi ulang ke-2", dan "S26b" | Run 1 mulai 20 Des 10.10: `ORCH pasca-gladi` dan `Verifikasi P (akun, Desk, keamanan)` serentak (bagian 18) | 20 Des 10.10 (03:10Z) | berjalan (saat ditulis, 20 Des ±10.25, `ORCH pasca-gladi`) | 2 (0) saat ditulis | - | - | ORCH pasca-gladi (bagian 18): `85681fb` (K-M5-82, K-M5-83), `e9e125d` (owners hunk G4-C dan `cint`, kasus 9), `649d274` (notice CPython `pyre`, deps fancy-regex, interfaces bagian 15), dan commit baris workflow ini |

**ID workflow ini.** Aturannya: direktori terbaru di `subagents/workflows/` yang `journal.jsonl`-nya memuat label
"bootstrap M5". Saat dokumen ini ditulis, direktori itu adalah `wf_85420bf3-f50`, satu-satunya yang memuat label
`bootstrap M5 A` (fase "Bootstrap"); direktori itu juga yang terbaru (14 Des 04.51). Baris `wf_af18f0f5-f41` memakai
aturan yang sama dengan label "ORCH pasca-gelombang 1": direktori terbaru (14 Des 09.06) dan satu-satunya yang
memuatnya. Angka `wf_85420bf3-f50` dihitung agen ORCH pasca-gelombang 1 dengan skrip kecil di scratch dari timestamp
`agent-*.jsonl` dan entri `journal.jsonl` (indikatif; S26 menghitung ulang). Baris `wf_fdc86ea9-766` memakai aturan yang
sama dengan label "ORCH pra-gelombang 2": direktori terbaru (14 Des 19.59) dan satu-satunya yang memuatnya. Angka akhir
`wf_af18f0f5-f41` dihitung agen ORCH pra-gelombang 2 dengan skrip yang sama (gabungan interval per transkrip; agen-jam =
jumlah durasi).
Angka "saat ditulis" baris `wf_fdc86ea9-766` dihitung agen `catat review G2` dengan skrip yang sama, termasuk
transkrip dirinya yang masih berjalan; angka akhirnya (selesai 22.09, 55 agen dengan 26 hasil, jam aktif 10,31, agen-jam
38,10) dihitung ulang agen ORCH pra-gelombang 3 dengan skrip yang sama dari 55 transkrip. Baris `wf_a27a395f-ba5`
memakai aturan yang sama dengan label "ORCH pra-gelombang 3": direktori terbaru (15 Des 22.21) dan satu-satunya yang
memuatnya. Angka "saat ditulis" baris `wf_a27a395f-ba5` dihitung agen `catat review G3` (19 Des ±03.40) dengan skrip
yang sama, termasuk transkrip dirinya yang masih berjalan, tetapi mulai dan selesai tiap agen diambil dari timestamp
pesan assistant pertama dan terakhir: transkrip agen lanjutan membawa lampiran warisan bertimestamp sebelum agennya
mulai (mis. 15 Des 20.15), yang akan menggelembungkan durasi bila baris pertama dipakai. Jeda tanpa agen adalah celah
di antara gabungan interval. Angka akhir baris `wf_a27a395f-ba5` (selesai 03.42, 51 agen dengan 26 hasil, jam aktif
14,18, agen-jam 33,26) dihitung ulang agen ORCH pasca-G3 dengan skrip yang sama dari 51 transkrip. Baris
`wf_d6bd5f78-f07` memakai aturan yang sama dengan label "ORCH pasca-G3": direktori terbaru (19 Des 04.04) dan
satu-satunya yang memuatnya. Angka "saat ditulis" baris itu (20 Des ±01.56) dihitung `catat review G4` dengan aturan yang sama
dari 30 transkrip; angka akhir (selesai 01.58, 30 agen dengan 23 hasil, jam aktif 15,71, agen-jam 24,07, jeda tanpa
agen 6,07 jam antara 19 Des 05.05 dan 11.09) dihitung ulang agen ORCH pasca-G4 dengan skrip yang sama dari 30
transkrip. Baris `wf_abcae2f0-6ad` memakai aturan yang sama dengan label "ORCH pasca-G4": direktori terbaru (20 Des
02.08) dan satu-satunya yang memuatnya. Saat ditulis script-nya belum tersimpan di `workflows/scripts/` sesi
orchestrator, jadi kolom Isi mengikuti nama fase di salinan script orchestrator.
Angka akhir baris `wf_abcae2f0-6ad` (selesai 10.00, 6 agen dengan 6 hasil, jam aktif 7,86, agen-jam 10,75, tanpa
jeda tanpa agen) dihitung agen ORCH pasca-gladi dengan aturan yang sama (timestamp pesan assistant pertama dan terakhir
per transkrip) dari 6 transkrip. Baris `wf_16c9fdbc-076` memakai aturan yang sama dengan label "ORCH pasca-gladi":
direktori terbaru (20 Des 10.10) dan satu-satunya yang memuatnya. Saat ditulis, script kedua workflow itu (`karat-m5-w5`
dan `karat-m5-w5b`) belum tersimpan di `workflows/scripts/` sesi orchestrator, jadi kolom Isi mengikuti nama fase di
salinan script orchestrator.

## 2. Peta workflow → milestone

Peta lengkap M0–M5 ada di [workflows.tsv](workflows.tsv). Baris M0–M4 berasal dari
[docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian 1–2. Jumlah direktori per milestone: M0 1, M1 4
(satu tanpa agen), M2 4, M3 9, M4 7, dan M5 8 sampai titik ini (`wf_a27a395f-ba5` ditambahkan ORCH pra-gelombang 3, `wf_d6bd5f78-f07` ORCH pasca-G3, `wf_abcae2f0-6ad` ORCH pasca-G4, `wf_16c9fdbc-076` ORCH pasca-gladi). Satu baris berlabel menimpa milestone workflow:
agen `catat Gate 2` di `wf_ce175b7a-ff8` diberi `Gate2`. Pencatatan Gate 2 berlangsung sesudah titik potong biaya M4
(2026-12-13T08:26:31Z) dan menurut plan bagian 11 butir 1 tidak masuk M5, jadi dilaporkan terpisah.

## 3. Transkrip orchestrator dan subagen lepas

- **Sesi orchestrator**: `~/.claude/projects/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3.jsonl` masih sesi
  yang sama sejak M0 dan masih berjalan. Usulan pembagian untuk S26 (alat biaya menerima batas lewat argumen, U9):
  - M4 sampai titik potong 2026-12-13T08:26:31Z (commit stempel M4);
  - rentang sesudahnya sampai peluncuran `wf_ce175b7a-ff8` (entri agen pertama 2026-12-13T09:03:52Z) adalah penyajian
    dan keputusan Gate 2, sehingga masuk `Gate2`;
  - M5 dimulai sejak entri itu.
  Batas M3/M4 tetap 2026-12-11T02:32Z ([docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian 3).
- **Subagen lepas** (`29f46c08…/subagents/agent-*.jsonl`): tetap tiga transkrip bertanggal 8 Des (rentang M3), jadi
  belum ada subagen lepas di M5. Panggilan kompaksi `subagents/model-calls/calls.jsonl.record` terakhir berubah 12 Des
  (rentang M4).
- **Sesi lain** di `~/.claude/projects/-home-erpnext/*.jsonl` tidak bertambah sejak catatan M4 (empat berkas lain,
  semuanya sebelum 9 Des).

## 4. Kejadian yang memengaruhi kecepatan dan biaya

- **Batas pemakaian mingguan** memutus `wf_ce175b7a-ff8` pada 13 Des 16.23–16.24. Jeda tanpa agen berlangsung ±5,6 jam
  (resume 22.00). Token percobaan pertama ikut terhitung di biaya, sedangkan jeda tidak masuk jam aktif.
- **Batas pemakaian 5 jam** memutus agen terakhir `wf_85420bf3-f50` (S2 lanjutan 2) ±14 Des 08.36 tanpa hasil, sebelum
  fase "Gerbang 1". Jeda tanpa agen ±0,5 jam sampai `wf_af18f0f5-f41` (09.06).
- **Semafor memori `res-lock.sh`** menolak slot OE dan Playwright sepanjang gelombang 1 karena swap host terpakai
  7,9–8,2 GiB (ambang lama < 6 GiB) tanpa thrash. Verifikasi OE dan spec Playwright S1, S2, S6, S8 tertunda ke G1;
  agen tahap menghabiskan waktu menunggu slot (kode 3 sesudah 15 menit). Kriteria diganti K-M5-4.
- **Batas pemakaian** memutus agen G1 pertama `wf_af18f0f5-f41` ±14 Des 12.01, tanpa hasil, sesudah run 4 `ci.sh full`
  dan `finalize_oracle` jendela pertama (pid penahan mati, kunci bebas; `handoff-wave1.md`). Jeda tanpa agen ±6,0 jam
  sampai agen G1 pengganti mulai 18.04, yang membuka jendela kedua `G1-fixture-v5-2`.
- **Gelombang 2 `wf_fdc86ea9-766` terputus empat kali**: batas pemakaian 14 Des ±21.50 (catatan resume `effcd34`;
  jeda tanpa agen ±10,4 jam); batas pemakaian 15 Des pagi (transkrip terakhir 10.04, `3722e56` menyebut ±11.10; jeda
  ±3,2 jam); sesi orchestrator berakhir ±14.15 (`52c08b7`; jeda ±0,7 jam); lalu run 15.04–15.08 berhenti tanpa hasil
  dan disusul jeda ±1,5 jam (reboot host ±2 jam sebelum 18.13, `handoff-wave2.md` bagian 1). Setiap resume membuat
  entri agen baru yang membaca ulang handoff, sehingga token ikut bertambah: 29 entri gelombang 2 berakhir tanpa hasil
  (lima tanpa kerja). Slot `oe` `res-lock.sh` sempat dipegang holder yatim dari agen yang mati sampai dilepas ORCH
  (`3722e56`).
- **Gelombang 3 `wf_a27a395f-ba5` terputus empat kali**: systemd-oomd mematikan scope VS Code (beserta sesi
  orchestrator dan semua agennya) 16 Des 00.14 (jeda tanpa agen ±9,1 jam); batas pemakaian mingguan akun 16 Des
  10.32–10.38 (jeda ±47,3 jam); systemd-oomd lagi 18 Des 10.04 (jeda ±3,6 jam) dan 17.39 saat Gerbang 3 (jeda ±3,1
  jam). oomd memantau tekanan memori (PSI) `user@1001.service` dan membunuh seluruh scope VS Code walau swap masih
  longgar; pemicu 17.39 adalah kompilasi uji `make check` di atas beban tetap MariaDB dan gunicorn
  ([handoff-wave3.md](handoff-wave3.md) bagian 11). Mitigasi sejak 18 Des: paling banyak dua agen serentak
  (permintaan user), dan setiap perintah berat lewat pembungkus scope systemd `heavy.sh`, satu per satu. Sejak itu tidak
  ada pembunuhan oomd lagi sampai 19 Des ±03.40 (jurnal host, dicek `catat review G3`). Akibatnya 24 entri gelombang 3
  dan agen Gerbang 3 pertama berakhir tanpa hasil; setiap resume membaca ulang handoff.
- **Gelombang 4 `wf_d6bd5f78-f07` terputus batas pemakaian 5 jam** 19 Des 05.05: G3-fix-u dan G3-fix-j berhenti
  tanpa hasil sesudah beberapa commit, dan lima entri antrean (S23, G3-fix-h, S22, S25, S24) tercatat mulai lalu
  berhenti 05.05 tanpa kerja. Jeda tanpa agen ±6,1 jam sampai resume 11.09 (task `wu9ftaqbe`). Selama gelombang 4,
  systemd-oomd sekali membunuh 19 Des 17.52 (scope Chrome 214 proses dan satu scope `run-*` 27 proses, yaitu kompilasi
  `make check` S22 lewat `heavy.sh`, exit 137, diulang dengan `CARGO_BUILD_JOBS=1`; handoff-s22). Scope VS Code tidak
  terkena, dan tidak ada pembunuhan lagi sampai 20 Des ±01.40 (jurnal host, dicek `catat review G4`).

## 5. Progres Bootstrap ORCH bagian A (14 Des 2026)

Butir dari prompt ORCH (plan bagian 3.2 "Pra-gelombang: bootstrap ORCH"). Bootstrap bagian B mengerjakan sisanya:
`scripts/report/`, `scripts/res-lock.sh`, pembersihan G11, dan cek tree bersih.

- [x] **1. Rencana diterima** (`f26b598`): status dokumen "diterima", entri "Riwayat revisi" K-M5-1..3, dan kolom
  "Status putusan (14 Des 2026)" di bagian 1 untuk U1–U9.
- [x] **2. Kepemilikan** (`37e3857`): `docs/m5/owners.tsv` (baris `*`, ORCH, S1..S8 dari butir "Pemilik" plan bagian
  3.2 ditambah `handoff-sNN.md`, G1), bawaan `scripts/commit-own.sh` ke tabel M5, dan `scripts/commit-own-test.sh`
  (267 lulus, 0 gagal; kasus 9 terikat tabel M5, kasus S3b).
- [x] **3. Kepala `docs/m5/review-g0.md`** (`921087c`): daftar periksa lensa A (15 butir) dan lensa B (15 butir),
  aturan reviewer, serta bagian kosong "Temuan mentah" dan "Verifikasi".
- [x] **4. Dokumen ini dan `docs/m5/workflows.tsv`** (commit yang sama dengan butir ini).
- Syarat selesai: `make check` hijau (14 Des, sesudah `37e3857`), `scripts/commit-own-test.sh` hijau, dan
  `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` hijau. Tree bersih untuk path yang disentuh.

**Lingkungan.** Run pertama `scripts/commit-own-test.sh` dengan dua ekspektasi uji yang salah (sudah diperbaiki
sebelum commit) meninggalkan direktori kerja bawaan `/tmp/commit-own-test.jR3ySn`. Skrip hanya menghapusnya sendiri
bila semua kasus lulus, dan perintah `rm -rf` agen untuk direktori itu ditolak izin, jadi direktori itu masuk daftar
tindakan manual (pola K-G4-6). Run berikutnya memakai `TMPDIR` scratch, dan direktorinya terhapus sendiri.

## 6. Progres Bootstrap ORCH bagian B (14 Des 2026)

Butir dari prompt ORCH (plan bagian 3.2 "Pra-gelombang: bootstrap ORCH"), berjalan paralel dengan dua reviewer review
pembuka (baca saja, port 19601/19602, DB `karat_m5r01`/`karat_m5r02`) dan S4. Mulai 05.08 WIB (13 Des 22:08Z).

- [x] **2. `scripts/res-lock.sh`** (commit yang sama dengan butir ini): semafor `flock` di `target/locks/`
  (`res-<kelas>-<n>.lock`): `oe` 2 slot, `playwright` 2 slot, `release` 1 slot. Sebelum memberi slot (semua kelas)
  skrip memeriksa `MemAvailable` ≥ 3 GiB dan swap terpakai < 6 GiB dari `/proc/meminfo`, menunggu ≤ 900 detik
  (`RES_LOCK_WAIT`), lalu gagal kode 3 dengan penyebab terakhir (pemegang slot atau angka memori). Mode `run` (slot
  selama perintah; fd tidak diwariskan), `hold`/`release <token>` (penahan `setsid` di latar untuk slot lintas
  panggilan shell, umur maksimum bawaan 4 jam), `status`, `mem`, dan `source` (`res_lock_acquire`/`res_lock_release`).
  Ambang tidak bisa diubah lewat env. Mode `source` aman di skrip `set -euo pipefail` (perbaikan commit kedua).
  `--self-test` 33 lulus, 0 gagal (meminfo palsu dan direktori kunci sementara). Baris tabel Perintah di `CLAUDE.md`.
- [x] **1. `scripts/report/`** (commit yang sama dengan butir ini). Dipindah dari skrip S18 M4 dan gerbang M4 di scratch
  (`m4-s18/cost.py`, `m4-s18/loc.py`, `m4-gate4/loc2.py`), tanpa nilai lokal tertanam:
  - `cost.py`: path transkrip lewat `--session-jsonl` (atau env `KARAT_COST_SESSION_JSONL`), harga lewat `--prices`
    (berkas JSON bertanggal, `scripts/report/prices-20261103.json` dari skill `claude-api` cache 3 Nov 2026), peta
    workflow dari `docs/m5/workflows.tsv` (label override), batas sesi orchestrator lewat `--orch-period ISO=LABEL`.
    Keluaran: Markdown, TSV per tahap, dan `--json`. Kode 2 untuk model tanpa harga atau workflow aktif tanpa peta.
  - `loc.py snapshot [REV]` dan `loc.py stages RANGE`. `--repo` bawaannya repo skrip. Tahap dibaca dari judul commit,
    dan `stages` membandingkan tanpa deteksi rename.
  - `test-cost.sh` (66 lulus): JSONL sintetis (dedupe `message.id` dan `tool_use.id`, kompaksi per `requestId`, titik
    potong, gabungan interval, `<synthetic>`, harga fast, label override, periode orchestrator, kegagalan bertipe),
    repo git sintetis untuk `loc.py`, dan grep tanpa path home, UUID sesi, alamat email, atau nama pengguna host.
  - Verifikasi atas data nyata (baca saja, keluaran di scratch): angka laporan M4 bagian 3–4 terulang persis.
    - Workflow M4: 118 agen, 17.316 panggilan, 17.859 tool call, jam aktif 36,13, agen-jam 68,98, $1.591.
    - Orchestrator M4: 219 panggilan, $40. Kompaksi M4: 42 panggilan, $13. M0–M3: $2.340.
    - `loc.py snapshot ede91dd`: produksi 114.719, uji 58.297, uji Rust 1.420, skenario 540, spec 14 (sama dengan
      skrip S18). `loc.py stages 2db826c..9f123c9` sama per tahap dengan `m4-gate4/loc2.py`.
    - Perintah M4: `--cutoff 2026-12-13T08:26:31Z --orch-first M0-M3 --orch-period 2026-12-11T02:32:00Z=M4`.
  - Usulan argumen untuk S26 (batas bagian 3): `--orch-first M0-M3 --orch-period 2026-12-11T02:32:00Z=M4
    --orch-period 2026-12-13T08:26:31Z=Gate2 --orch-period 2026-12-13T09:03:52Z=M5 --focus M5`.
- [x] **3. Pembersihan sisa riset G11** (M5-D8; 14 Des 05.12–05.16 WIB). Hanya sisa riset; DB, `var/sites`, kunci
  Redis, dan proses reviewer review pembuka (`karat_m5r01`, `karat_m5r02`) yang sedang berjalan tidak disentuh.
  - Dihapus: `var/sites-karat_m5r5`, `var/sites-karat_m5r6`, `var/sites-m5orchci` (masing-masing 60 KB), dan
    `target/m5r8-pbk` (65 MB).
  - Redis Karat DB 2: tiga kunci probe riset (`rq:job:karat.localhost||dcd2cc20-…` bertanggal 13 Des 15:17Z,
    `rq:queue:home-frappe-frappe-bench:default`, `rq:queues`) dihapus dengan `DEL` per kunci. DB 2 kini kosong.
  - Tidak ada sisa lain: DB dan user MariaDB `karat_m5r[1-9]*`/`karat_m5orch*` (termasuk `@'10.0.2.1'`), kunci Redis
    `karat_m5r[1-9]*|*`/`karat_m5orch*|*`, dan DB situs `rt*.localhost` di MariaDB oracle semuanya tidak ada.
  - Container `karat-m5r6-rt`, `karat-m5r6-rt-redis`, `karat-m5r7-oe`, dan `karat-m5r7-oe-redis` sudah tidak ada
    (`docker ps -a`). Port 18798/18799 tidak lagi mendengar, jadi salinan oracle di `0.0.0.0:18798` tidak perlu
    dilaporkan sebagai tindakan segera.
  - Ditolak izin (bagian 7): `docker stop karat-m4-s02-fx-redis` (dicoba sekali), dan penghapusan scratch riset
    `m5-plan/cli/rt/`.
- Syarat selesai (14 Des, sesudah `562c30c`): `make check` hijau (1.419 lulus, 0 gagal, 2 diabaikan), `cargo deny
  check` ok, `scripts/report/test-cost.sh` 66/0, `scripts/res-lock.sh --self-test` 33/0. Tree bersih untuk path yang
  disentuh (sisa working tree milik S4).
- [x] **4. Cek bersih plan bagian 9** ("Mulai dari tree bersih"), 14 Des 05.18 WIB, sesudah butir 3:
  - `SHOW DATABASES LIKE 'karat%'`: `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`, ditambah
    `karat_m5r01`/`karat_m5r02` milik reviewer yang berjalan. User MariaDB `karat_m5*` hanya `karat_m5r01@'%'` dan
    `karat_m5r02@'%'` (reviewer); tidak ada `@'10.0.2.1'`.
  - `var/sites-*`: `citest`, `difftest`, `karat_m5r01`, `karat_m5r02` (reviewer). Kunci Redis `karat_m5*|*` hanya
    milik `karat_m5r01` dan `karat_m5r02`.
  - Counter oracle (kueri baca saja ke `_3e181f3821d6dfc2`): `tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`,
    `KTS- 7`; DNR `kt-rule-naming` dan tujuh `kt4-dnr-*` 0; Dashboard Settings 0 (cocok dengan snapshot). Tidak ada
    penanda `/tmp/karat-oracle.lock.dirty` atau `.window`.
  - Proses: tidak ada `karat (worker|schedule|dev)`. Yang berjalan hanya `karat serve` dua reviewer (port 19601,
    19602). Port 8024, 8025, dan 16398 bebas.
  - Container: `docker ps --filter name=karat-m` masih memuat `karat-m4-s02-fx-redis` (Up 2 hari, tindakan manual
    bagian 7). Tidak ada `karat-m5-*`.
  - `free -m`: available 6.370 MiB (≥ 3 GiB), swap terpakai 5.617 MiB (< 6 GiB, sisa ±0,5 GiB). `df -h /` 11 GB
    (≥ 8 GB). `git worktree list` hanya worktree utama.

## 7. Tindakan manual user (ditolak izin agen, pola K-G4-6)

Daftar ini ditambah ORCH dan agen gerbang. Pembersihan yang ditolak izin sesi agen tidak dicarikan jalan pintas
(M5-D8).

| Sisa | Asal | Isi dan risiko | Status |
| --- | --- | --- | --- |
| Container `karat-m4-s02-fx-redis` | S2 M4 (laporan M4 bagian 12) | Redis sementara, masih berjalan sejak 11 Des. Tidak ada port host. Membuat cek `docker ps --filter name=karat-m` tidak kosong | `docker stop` ditolak izin (Bootstrap B, 14 Des); masih `Up` 14 Des ±09.15 (dicek ORCH pasca-gelombang 1, tidak dicoba ulang). Tidak ada lagi di `docker ps -a` (dicek ORCH pra-gelombang 3 15 Des ±22.38; penghapusnya tidak tercatat) |
| `/tmp/commit-own-test.jR3ySn` | Bootstrap ORCH A | Repo uji `commit-own-test.sh` dari run dengan ekspektasi salah | `rm -rf` ditolak izin (Bootstrap A); masih ada 14 Des ±09.15; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| `/tmp/commit-own-test.jeM0Bg` | S8 lanjutan 2 (gelombang 1) | Repo uji `commit-own-test.sh` dari run yang gagal di kasus 5 karena balapan waktu saat host sibuk (run kedua 267/0); tanpa rahasia | `rm -rf` ditolak izin (S8, 14 Des); masih ada 14 Des ±09.15; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| `/tmp/res-lock-test.GLsyL1` | Bootstrap ORCH B | Direktori uji `res-lock.sh --self-test` dari run pertama yang gagal (berkas kunci dan meminfo palsu, tanpa proses) | `rm -rf` ditolak izin (Bootstrap B); masih ada 14 Des ±09.15; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| Scratch `m5-plan/cli/rt/` (semula 732 KB, kini 652 KB) | Riset `riset5:cli` (gaps G11) | Semula `site_config.json` situs sandbox `rt*.localhost` yang sudah dihapus (`db_password` DB sandbox dan `encryption_key` yang sama dengan kunci fixture publik di `CLAUDE.md`). Sisa: log, berkas lock, berkas fixture `kt4-*`, dan backup `archived/rt2.localhost/private/backups/` (dump DB fixture dan `site_config_backup.json` dengan `db_password` sandbox yang sama). Tidak ada rahasia produksi | `rm -rf` ditolak izin (Bootstrap B). ORCH pasca-gelombang 1 (14 Des) mencoba sekali: berkas milik uid agen terhapus (termasuk `site_config.json`), sisanya milik uid container frappe dan ditolak sistem berkas (`Permission denied`). Perlu root atau `docker run --rm` ber-uid sama. Scratch `m5-plan` tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target` (±429 MB, bukan disk root) | S4 M4 (spike socket.io; laporan M4 bagian 12, K-G4-6) | Target dir build spike; tanpa rahasia | Masih ada 14 Des ±09.15; disebut ulang di sini karena masih terbuka di M5. Masih ada (dicek ORCH pra-gelombang 3 15 Des ±22.38). **Dihapus orchestrator** 20 Des ±10.20 (K-M5-82 j); tidak ada lagi (dicek ORCH pasca-gladi 20 Des ±10.20) |
| Scratch tahap M4 dan sisa lain laporan M4 bagian 12 | M4 | Lihat `docs/m4/report.md` bagian 12 | Masih terbuka (keputusan Gate 2 butir 16) |
| `target/r13-copy` (±630 MB, di `/home`, bukan disk root) dan `target/r14-copy` (±21 MB) | Reviewer lensa C dan D review G1 (`r13-copy` dipakai ulang verifikator C) | Artefak build uji karat-jobs dari salinan `git archive` dan program pembanding Unicode; tanpa rahasia. Target dir hanya dihapus gerbang atau user | `rm -rf` ditolak izin sesi reviewer (14 Des); masih ada ±19.45 (dicek `catat review G1`, tidak dicoba ulang); [review-g1.md](review-g1.md) bagian 5. **Dihapus orchestrator** 15 Des sebelum gelombang 3 (tidak ada lagi, dicek ORCH pra-gelombang 3 15 Des ±22.38) |
| Scratch `m5-review-g1/C/{src,bin}` (±28 MB dan ±105 MB) dan `m5-review-g1/D/bin` (±161 MB), disk root | Reviewer lensa C dan D review G1 | Salinan `git archive` HEAD dan binary `karat`/`karat-difftest`; tanpa rahasia | `rm -rf` ditolak izin sesi reviewer; masih ada ±19.45 (tidak dicoba ulang); tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| Scratch `m5-verify-g1/B/home` (kosong) | Verifikator lensa B review G1 | HOME alternatif probe `dbQuery` | `rm` ditolak izin; dibiarkan; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| Image `karat-oracle:v16.63.1-v4` (`a5e0c81e96d6`, 6,92 GB; berbagi lapisan dengan `karat-oracle:v16.63.1`) | G1 (handoff-s04 langkah 23, handoff-wave1 bagian 8 butir 10): disimpan sampai review G1 selesai | Tidak lagi dibutuhkan sesudah review G1. `docker rmi` ditolak daemon (konflik, bukan izin): container `romantic_pasteur` (`0d01999d65a6`, status `Created`, dibuat 14 Des 08.07, tidak pernah jalan, bukan milik ORCH) memakai image itu | ORCH pra-gelombang 2 mencoba sekali 14 Des ±20.23; container tidak dihapus karena bukan milik agen. Tindakan user: `docker rm 0d01999d65a6 && docker rmi karat-oracle:v16.63.1-v4`. Container `0d01999d65a6` tidak ada lagi di `docker ps -a`, image `v16.63.1-v4` (`a5e0c81e96d6`) masih ada (dicek ORCH pra-gelombang 3 15 Des ±22.38); tindakan user tinggal `docker rmi karat-oracle:v16.63.1-v4` |
| `/tmp/commit-own-test.J7LXQL` | ORCH pra-gelombang 2 (run pertama `commit-own-test.sh` 494/1 sebelum contoh negatif diganti) | Repo uji sintetis, tanpa rahasia | `rm -rf` ditolak izin (14 Des ±20.11); dibiarkan; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| Scratch `m5-orch-pw2/bin` (±161 MB, disk root) dan `m5-orch-pw2/smoke` (72 KB) | ORCH pra-gelombang 2 | Salinan binary `karat`/`karat-difftest` HEAD `1011826` dan respons getdoc smoke (data fixture publik, tanpa rahasia) | `rm -rf` ditolak izin sesi (14 Des ±20.32); dibiarkan; tidak ada lagi (dicek ORCH pra-gelombang 3 15 Des ±22.38; `/tmp` dibersihkan saat boot sesudah reboot host ±16.27, `/tmp/claude-1001` dibuat ulang 16.35) |
| Scratch `m5-orch-o3/cot/commit-own-test.eIvM3x` | ORCH owners gelombang 3 (run pertama `commit-own-test.sh` 607/6 sebelum contoh negatif `lib.rs` diganti) | Repo uji sintetis, tanpa rahasia | `rm -rf` ditolak izin sesi (15 Des ±21.20); dibiarkan; masih ada (dicek ORCH pra-gelombang 3 15 Des ±22.38) |
| Scratch `m5-orch-pra-g3` (±496 KB, disk root) | ORCH pra-gelombang 3 | Salinan `commit-own-test.sh` yang diuji, salinan pohon uji kecil (`commit-own.sh`, `owners.tsv`), pesan commit, dan log uji/build; tanpa rahasia | `rm -rf` ditolak izin sesi (15 Des ±22.45); dibiarkan |
| `target/r22-copy` (±3,7 GB, di `/home`, bukan disk root) | Reviewer lensa B review G2 (dipakai ulang verifikator B) | Artefak build uji dari salinan `git archive` HEAD; tanpa rahasia. Target dir hanya dihapus gerbang atau user | `rm -rf` ditolak izin sesi reviewer B (15 Des); masih ada ±22.10 (dicek `catat review G2`, tidak dicoba ulang); [review-g2.md](review-g2.md) bagian 5. **Dihapus orchestrator** 15 Des sebelum gelombang 3 (tidak ada lagi, dicek ORCH pra-gelombang 3 15 Des ±22.38) |
| Scratch `m5-review-g2/B/src` (±29 MB, disk root) | Reviewer lensa B review G2 | Salinan `git archive` HEAD dengan **symlink `var` ke `var/` repo**. Lepas symlink lebih dulu (`unlink`), lalu hapus direktorinya; jangan memakai alat yang mengikuti symlink (misalnya `rm -rf src/var/` dengan garis miring akhir), karena bisa menghapus isi `var/` repo | `rm -rf` ditolak izin sesi reviewer B; masih ada (tidak dicoba ulang). **Dihapus orchestrator** 15 Des sebelum gelombang 3 |
| Scratch `m5-verify-g2/B/src` (±31 MB, disk root) | Verifikator lensa B review G2 | Salinan `git archive` HEAD dan probe uji, tanpa symlink; tanpa rahasia | `rm -rf` ditolak izin sesi verifikator B (15 Des); masih ada (tidak dicoba ulang). **Dihapus orchestrator** 15 Des sebelum gelombang 3 |
| `var/sites-karat_m5r84` (±72 KB, di `/home`; `var/` di-gitignore) | Verifikator lensa D review G3 | `site_config.json` dan encryption_key uji dari snapshot fixture (kunci fixture publik yang sama dengan `CLAUDE.md`); DB dan user `karat_m5r84` sudah di-DROP | `rm -rf` ditolak izin sesi verifikator D (19 Des); masih ada ±03.40 (dicek `catat review G3`, tidak dicoba ulang); [review-g3.md](review-g3.md) bagian 5. **Dihapus orchestrator** 19 Des sesudah review G3 (tidak ada lagi, dicek ORCH pasca-G3 ±04.20) |
| `var/sites-karat_m5r85` (±448 KB, di `/home`; `var/` di-gitignore) | Verifikator lensa E review G3 | `site_config.json` (db_password user `karat_m5r85` yang sudah di-DROP), `kept-files.tar` 0 byte (bukti G3E-2), `locks/`, `logs/`, `private/`, `public/`, dan `.karat-my-<acak>.cnf` 0600 (bukti G3E-3) berisi **password root MariaDB :3320** (yang tercatat di `CLAUDE.md`; bukan rahasia produksi). Sebaiknya dihapus sebelum gelombang 4 | `rm -rf` ditolak izin sesi verifikator E (19 Des); masih ada ±03.40 (dicek `catat review G3`, tidak dicoba ulang); [review-g3.md](review-g3.md) bagian 5. **Dihapus orchestrator** 19 Des sesudah review G3 (tidak ada lagi, dicek ORCH pasca-G3 ±04.20) |
| Scratch `m5-review-g3` (±272 KB), `m5-verify-g3` (±548 KB), `m5-orch-preg3` (±2,9 MB), `m5-g2fixb` (±764 KB), dan `m5-orch-pra-g3` (±500 KB), disk root | Reviewer dan verifikator review G3, ORCH pra-G3, G2-fix-b, ORCH pra-gelombang 3 | `progress.md`, log, skrip repro, pesan commit; tanpa biner. Beberapa skrip memuat kredensial dev yang sudah tercatat di `CLAUDE.md` (API key fixture, password root MariaDB dev) | Dibiarkan untuk user/orchestrator (dicek ORCH pasca-G3 19 Des ±04.20: semuanya masih ada, ukuran di kolom pertama); skrip repro `m5-review-g3`/`m5-verify-g3` dibaca lajur G3-fix gelombang 4, jadi sebaiknya dihapus sesudah G4. Dicek ORCH pasca-G4 20 Des ±02.40: `m5-review-g3` dan `m5-verify-g3` masih ada (ukuran sama), tiga lainnya tidak ada lagi. Masih ada `m5-review-g3` (±272 KB) dan `m5-verify-g3` (±548 KB) (dicek ORCH pasca-gladi 20 Des ±10.20) |
| Scratch tahap gelombang 4, `var/sites-karat_m5s23`, dan target dir build G3-fix-u di `/mnt/01DBBA1D2B3C1F60` | Tahap gelombang 4 (S22..S25, G3-fix-u, G3-fix-j, G3-fix-h) | Scratch kerja tahap, berkas site pribadi S23, dan artefak build lajur G3-fix-u; tanpa rahasia produksi | **Dihapus orchestrator** 20 Des sesudah review G4 (data orchestrator). Dicek ORCH pasca-G4 ±02.40: `var/` hanya berisi `apps`, `assets`, `sites`, `sites-citest`, dan `sites-difftest`; tidak ada target G3-fix-u di `/mnt/01DBBA1D2B3C1F60`; tidak ada scratch tahap gelombang 4 |
| Scratch `m5-review-g4` (±696 KB) dan `m5-verify-g4` (±532 KB), disk root | Reviewer dan verifikator review G4 | `progress.md`, log, data perbandingan, dan skrip probe/repro; tanpa biner. Sebagian skrip memuat kredensial dev yang sudah tercatat di `CLAUDE.md` (API key fixture, password root MariaDB dev) | Sengaja dibiarkan orchestrator (20 Des) sampai lajur G4-fix-h/u/j selesai membaca skrip repro (review-g4 bagian 5, K-M5-79); sesudah itu dihapus orchestrator atau user. Masih ada, ukuran sama (dicek ORCH pasca-gladi 20 Des ±10.20); verifikasi K-M5-83 boleh membacanya, jadi dihapus sesudah gelombang 5b |
| `/mnt/01DBBA1D2B3C1F60/karat-review-g4-{A,B,C,D}` (±1,4 GB, ±102 MB, ±2,8 GB, ±1,5 GB; bukan disk root) | Menurut namanya reviewer/verifikator review G4 lensa A-D | Target dir build uji; tanpa rahasia. Target dir hanya dihapus gerbang atau user | Masih ada (dicek ORCH pasca-G4 20 Des ±02.40); tidak disebut di [review-g4.md](review-g4.md) bagian 5; tidak dicoba dihapus (bukan milik agen ini). **Dihapus orchestrator** 20 Des ±10.20 (K-M5-82 j); tidak ada lagi (dicek ORCH pasca-gladi 20 Des ±10.20) |
| Scratch `m5-g4` (±8,8 MB), `m5-catat-g4` (±20 KB), dan `m5-orch-o5` (±5,8 MB, termasuk direktori kerja dua run negatif `commit-own-test.sh`), disk root | Agen Gerbang 4, `catat review G4`, ORCH owners gelombang 5 (bagian 16) | Skrip dan log gerbang (dirujuk [handoff-wave4.md](handoff-wave4.md) sebagai skrip bukti), pesan commit, repo uji sintetis; tanpa biner | Masih ada (dicek ORCH pasca-G4 20 Des ±02.40); sebaiknya dihapus sesudah S26b. Masih ada: `m5-g4` ±12 MB (ditambah skrip dan log gladi ulang G4, `m5-g4/ulang`), `m5-catat-g4` ±20 KB, `m5-orch-o5` ±5,8 MB (dicek ORCH pasca-gladi 20 Des ±10.20) |
| Scratch `m5-orch-pascag4` (±4,4 MB), disk root | ORCH pasca-G4 (bagian 17) | Salinan `commit-own-test.sh` dan `owners.tsv`, pohon uji kecil, direktori kerja run negatif (repo uji sintetis), pesan commit, dan log; tanpa biner atau rahasia | `rm -rf` ditolak izin agen (20 Des ±02.36); dibiarkan untuk orchestrator atau user. **Dihapus orchestrator** 20 Des ±10.20 (K-M5-82 j); tidak ada lagi (dicek ORCH pasca-gladi 20 Des ±10.20) |
| `/mnt/01DBBA1D2B3C1F60/karat-g4fixu-target` (bukan disk root) | Lajur G4-fix-u (gelombang 5a) | Target dir build lajur; tanpa rahasia | Dibiarkan lajur dan gladi ulang G4 (handoff-wave4 13.3, 13.15: milik pihak lain). **Dihapus orchestrator** 20 Des ±10.20 (K-M5-82 j); tidak ada lagi (dicek ORCH pasca-gladi 20 Des ±10.20) |
| Sisa lajur G4-fix-j: DB `karat_m5g42` dan `karat_m5g42_pristine`, user `karat_m5g42@'%'`, `var/sites-karat_m5g42` (440 KB), Redis `karat_m5g42\|*`, `target/wt-g4-fix-j-target` (21 GB, `/home`), dan biner salinan di scratch `m5-g4-fix-j` (±414 MB, disk root) | G4-fix-j ([handoff-g4fixj.md](handoff-g4fixj.md) Permintaan 4) | DB dan berkas uji dari snapshot fixture; tanpa rahasia produksi | Perintah hapus lajur ditolak pemeriksa mode otomatis sesi lajur. DB, user, `var/`, Redis, dan target dir dibersihkan agen gladi ulang G4 20 Des 06.33-06.40 (wewenang pembersihan `karat_m5g4*` dan `target/wt-*`, handoff-wave4 13.3); biner scratch dihapus orchestrator ±10.20 (K-M5-82 j). dicek ORCH pasca-gladi 20 Des ±10.20: tidak ada DB `karat_m5g4*` atau user `karat_m5g4*`, 0 kunci Redis `karat_m5g42\|*`, tidak ada `target/wt-*` atau `var/sites-karat_m5g42`; `m5-g4-fix-j` tinggal ±13 MB (korpus, log, skrip; tanpa biner) |
| Container `youthful_noyce` (image `karat-oracle:v16.63.1`, `--rm --network none`, volume anonim) | G4-fix-j (generator korpus pengulangan `sre` yang macet di backtracking eksponensial Python; handoff-g4fixj Permintaan 2) | Memakan ±100% satu inti sejak 20 Des 04.53, termasuk selama tiga run gladi ulang G4 (derau waktu); tidak menyentuh DB, jaringan, atau berkas repo | `docker stop/kill/rm` terlarang bagi agen. Orchestrator memintanya dihentikan user (K-M5-82 i). Tidak ada lagi di `docker ps -a` (dicek ORCH pasca-gladi 20 Des ±10.20; penghentinya tidak tercatat di berkas repo) |
| Scratch lajur gelombang 5a: `m5-g4-fix-h` (±104 MB: dua salinan `git archive` `arch-lama`/`arch-baru` ±41 MB, log `karat serve` ±8 MB, skenario uji), `m5-g4-fix-u` (±2,3 MB), dan `m5-g4-fix-j` (±13 MB), disk root | Lajur G4-fix-h, G4-fix-u, G4-fix-j | Salinan kode, korpus, log, dan skrip; tanpa biner atau symlink (dicek `find -type l`). Salinan `git archive` memuat `CLAUDE.md` dengan kredensial dev yang sudah publik di repo | Masih ada (dicek ORCH pasca-gladi 20 Des ±10.20); lajur gelombang 5b boleh memakainya lagi, jadi dihapus orchestrator atau user sesudah S26b |
| Scratch `m5-orch-pascagladi` (±4,3 MB), disk root | ORCH pasca-gladi (bagian 18) | Skrip statistik workflow, skrip suntingan, pesan commit, log, dan direktori kerja uji negatif `commit-own-test.sh` (repo sintetis); tanpa biner atau rahasia | `rm -rf` direktori kerja uji negatif ditolak izin agen (20 Des ±10.22); dibiarkan untuk orchestrator atau user |

Sisa gelombang 1 lain yang dilaporkan agen sebagai ditolak izin berhasil dihapus ORCH pasca-gelombang 1 dengan satu
percobaan `rm -rf` (14 Des ±09.10 WIB), jadi tidak masuk tabel: `var/sites-karat_m5r02` (reviewer lensa B; DB dan user
DB-nya tidak ada lagi), scratch `m5-s06/{bin,self,zx}` (±260 MB salinan binary debug dan sumber zxcvbn-python),
`m5-s04/run1`–`run3` (dump uji kering fixture), dan `m5-s02` (log dan pesan commit).

Sebelum gelombang 3 (15 Des malam, sesudah review G2) orchestrator menghapus `target/r22-copy`, `target/r13-copy`,
`target/r14-copy`, serta scratch `m5-review-g2`, `m5-verify-g2`, `m5-s10`, `m5-s11`, `m5-s14`, `m5-g1b`, dan `m5-s3b`
(data orchestrator; ketiga target dir tidak ada lagi, dicek ORCH pra-gelombang 3 15 Des ±22.38). Baris yang statusnya
"hilang bersama `/tmp`" tidak dihapus agen atau orchestrator: berkas di `/tmp` (termasuk scratch sebelum reboot) lenyap
saat host boot ulang ±16.27. Yang masih terbuka sesudah pengecekan itu: `/mnt/.../karat-m4-s04-spike-target`, image
`karat-oracle:v16.63.1-v4`, scratch `m5-orch-o3/cot/commit-own-test.eIvM3x`, dan sisa M4 laporan bagian 12.

## 8. Progres ORCH pasca-gelombang 1 (14 Des 2026)

Agen "ORCH pasca-gelombang 1" (workflow `wf_af18f0f5-f41`, mulai 09.06 WIB), berjalan sendirian sebelum penutupan
gelombang 1 dan G1. Keputusan yang diterapkan: `decisions.md` bagian "Keputusan ORCH sesudah gelombang 1 (14 Des
2026)" (K-M5-4..K-M5-14).

- [x] **1. K-M5-4 `scripts/res-lock.sh`** (commit yang sama dengan butir ini): kriteria memori kini `MemAvailable`
  ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik (selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik, dibandingkan
  sebagai selisih ≤ 1.024 supaya 512,5 ditolak). Swap terpakai hanya dicetak. Env uji `RES_LOCK_VMSTAT` dan
  `RES_LOCK_VMSTAT2` hanya mengganti berkas sumber; ambang dan jarak sampel tetap. Vmstat tak terbaca, tanpa `pswpin`,
  atau `pswpin` menurun = galat kode 1. Skrip ditulis ke berkas baru lalu `mv` atomik di bawah `flock
  target/locks/res-lock.sh.lock` (plan bagian 9). `--self-test` 40 lulus, 0 gagal (kasus baru: avail 3071/3072, laju
  512/513 dan 512,5, swap penuh laju 0 lulus, vmstat tak terbaca, tanpa RES_LOCK_VMSTAT2 tidur 2 detik, ambang kebal
  env, swap thrash menolak `hold`). Host nyata 14 Des 09.11 WIB: `scripts/res-lock.sh mem` kode 0, "MemAvailable 8331
  MiB (ambang >= 3072), laju swap-in 7 halaman/detik (sampel 2 detik, ambang <= 512), swap terpakai 7691 MiB
  (informasi, tidak menahan slot)"; `status` semua slot bebas. Teks diperbarui: plan bagian 9 ("Sumber daya host",
  "Mulai dari tree bersih", butir baru A9 K-M5-9), M5-D24 (plan dan `decisions.md`), butir bootstrap bagian 3.2, baris
  risiko RAM bagian 10, "Riwayat revisi" (K-M5-4..K-M5-14), dan baris `res-lock.sh` tabel Perintah `CLAUDE.md`.
- [x] **2. K-M5-5 `scripts/check-m4-docs.sh`** (commit yang sama dengan butir ini): bila laporan M4 punya "## 14.
  Keputusan Gate 2", butir 3 (angka registri: baris stub per kelas, pengecualian ADR 0003, jumlah dan nomor tertinggi
  DEV) dan cek bagian Status `CLAUDE.md` (butir M4, port 8023, tanpa M3-D18, `DEV-1..N`, `N baris`) dibaca pada commit
  stempel M4 `9f123c9` lewat `git show`. Stempel tak terbaca = galat. Cek Gate 2 butir 9 (errata, ADR 0003 tanpa
  "menunggu Gate 2", `CLAUDE.md` tanpa "menunggu keputusan Gate 2") tetap atas working tree, karena keputusan Gate 2
  di-commit sesudah stempel. Sebelum bagian 14 perilaku lama (working tree). Argumen `--stamp-rev` hanya untuk
  `--self-test`, yang kini membuat repo git sementara per kasus dengan commit stempel. Ditulis ke berkas baru lalu `mv`
  atomik di bawah `flock target/locks/check-m4-docs.sh.lock`. Bukti di HEAD `2755d73` + perubahan ini: `--self-test`
  49 lulus, 0 gagal (10 kasus baru: registri HEAD bertambah baris M5 dengan stempel cocok lulus; stempel = HEAD, baris
  stub atau DEV stempel tidak cocok, `CLAUDE.md` stempel tanpa `DEV-1..3`/butir M4/8023, stempel tak terbaca,
  `CLAUDE.md` HEAD masih "menunggu keputusan Gate 2", dan registri working tree sebelum bagian 14 tetap ditolak);
  `--final` LULUS (sebelumnya 6 galat: baris 67 vs 66, diam 6 vs 5, dev 43 vs 44, devmax 45 vs 46, `CLAUDE.md`
  tanpa `DEV-1..46` dan `66 baris`). Baris tabel Perintah `CLAUDE.md` menyebut K-M5-5.
- [x] **3. `decisions.md`** (commit yang sama dengan butir ini): bagian baru "Keputusan ORCH sesudah gelombang 1 (14
  Des 2026)" memuat K-M5-4..K-M5-14 (tabel ID, keputusan, rujukan R0A-2/R0A-5/R0B-1..3/A9 dan handoff, terdampak),
  ditambah dua entri "Perubahan keputusan" (K-M5-4 atas M5-D24, K-M5-9 atas plan bagian 9).
- [x] **4. Catatan workflow** (commit yang sama dengan butir ini): baris `wf_85420bf3-f50` bagian 1 diselesaikan (mulai
  04.51, selesai ±08.36 saat S2 lanjutan 2 terputus batas pemakaian 5 jam; 16 agen, 15 berhasil; jam aktif 3,76,
  agen-jam 12,96 dari timestamp `agent-*.jsonl`; G1 belum jalan); baris baru `wf_af18f0f5-f41` (berjalan); dua baris
  `workflows.tsv` (M5); jumlah direktori M5 menjadi 3; dua kejadian baru di bagian 4. Bagian 7: baris baru
  `/tmp/commit-own-test.jeM0Bg` dan `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target`, status baris lama dicek ulang
  14 Des ±09.15. Satu percobaan `rm -rf` untuk sisa di scratch dan `var/`: `var/sites-karat_m5r02`,
  `m5-s06/{bin,self,zx}`, `m5-s04/run1`–`run3`, dan `m5-s02` terhapus; `m5-plan/cli/rt` hanya sebagian (sisa milik uid
  container). Cek bersih: DB `karat%` hanya empat DB CI, tanpa user DB `karat_m5*` dan kunci Redis `karat_m5*|*`.
- [x] **5. Kesehatan HEAD** (14 Des, sesudah `337e19b`): `make check` hijau (1.560 lulus, 0 gagal, 2 diabaikan; hanya
  peringatan manifest `unused dependency` `rpassword`/`fancy-regex` yang sudah diketahui S1); `cargo deny check`
  advisories/bans/licenses/sources ok; `scripts/commit-own-test.sh` 267 lulus, 0 gagal; `KARAT_STUB_GATE=M4 cargo test
  -p karat-cli --test stub_registry` 13 lulus; `scripts/report/test-cost.sh` 66/0; `scripts/ci.sh rust` LULUS untuk
  `337e19b` (`20261214T021718Z`, 161 detik; `check-m4-docs` self-test 49/0 dan mode final LULUS). Satu-satunya
  kegagalan mekanis sisa gelombang 1 adalah `check-m4-docs.sh` (diperbaiki K-M5-5, butir 2); fmt, `docs/deps.md`, teks
  registri, dan tabel ADR 0003 S-AUTH-03 ("baris dihapus", `ab5659d` S8) sudah benar, jadi tidak ada perbaikan lain.
  Catatan untuk G1 (perilaku, tidak diperbaiki): `history.tsv` run itu mencatat `restore:cadangan karat_citest GAGAL`
  karena `reset-db` S2 menolak reset dari `karat_pristine` bila ada tabel di luar pristine (`karat_probe`,
  `karat_lock_probe`, `karat_detached_probe`, dibuat `karat-http/tests/{db_pipeline,after_commit}.rs` dan
  `karat-db/tests/{lock_db,detached_db}.rs`), lalu jatuh ke pemulihan penuh. Hasil tahap tetap ok, tetapi optimasi O1
  tidak berlaku untuk `karat_citest` sampai tabel probe itu dihapus uji atau dikecualikan `plan_reset`.
- Syarat selesai: `res-lock.sh --self-test` 40/0, `check-m4-docs.sh --self-test` 49/0 dan `--final` LULUS, `make check`
  hijau, `commit-own-test.sh` 267/0; tree bersih untuk path yang disentuh.

**Lingkungan (ORCH pasca-gelombang 1).** Tidak ada proses, container, OE, slot `res-lock`, DB, atau kunci Redis yang
ditinggalkan; oracle hidup tidak disentuh (hanya kueri baca `SHOW DATABASES`/`mysql.user` di MariaDB 3320 untuk cek
bersih). Berkas kunci `target/locks/res-lock.sh.lock` dan `check-m4-docs.sh.lock` (flock `mv` atomik) dibiarkan,
sesuai pola `target/locks/`. Penghapusan scratch sendiri `m5-orch-pw1/` (salinan dua skrip, log `make check` dan
`ci.sh rust`, pesan commit, skrip hitung jam; tanpa rahasia dan tanpa binary) ditolak izin sesi; dibiarkan.

## 9. Progres ORCH owners gelombang 2 (14 Des 2026)

Agen "ORCH owners gelombang 2" (workflow `wf_af18f0f5-f41`, sesudah G1, paralel dengan reviewer G1 yang baca saja).
Keputusan yang diterapkan: M5-D22 c, K-M5-12, K-M5-8.

- [x] **1. `docs/m5/owners.tsv` gelombang 2** (commit yang sama dengan butir ini): baris S1..S8 dan G1 dihapus
  (terakhir dimuat `906cabc`). S3b dan S9..S15 dari butir "Pemilik" plan bagian 3.2 (kurung kurawal dipecah, `**`
  menjadi `*`, "skenario di atas"/"spec di atas" diurai menjadi berkas bernama, hunk bercatatan "hunk"), ditambah
  handoff (S3b: `handoff-s03b.md`), hunk K-M5-8 S14 (`get_notification_info`), dan G2 `*`. Baris tambahan bercatatan
  "plan bagian 9"/"5.1"/"6": S3b `karat-difftest/src/{main.rs,scenario.rs}`; S10 `after_commit_jobs.rs`, hunk runner
  `after_commit.rs` (core dan http), hunk registrasi `karat-cli/src/main.rs`, hunk metadata job
  `scenarios/write/dbdiff.yaml`, hunk penanda DEV-29 skenario lama; S14 hunk DEV-46; S15 hunk `perm_two_appstate.rs`
  dan generator `oracle/scripts/gen_common_timezones*` (nama tidak disebut plan). Baris `*` baru: baris registrasi di
  `karat-doc/src/{controller.rs,virtuals.rs,doc_events.rs}`. Baris G1-fix belum ditambahkan. Jumlah baris: `*` 7, ORCH
  1, S3b 8, S9 24, S10 28, S11 19, S12 7, S13 7, S14 25, S15 23, G2 1. Konflik pemilik (path dua tahap tanpa catatan
  hunk): tidak ada.
- [x] **2. `scripts/commit-own-test.sh` kasus 9** (commit yang sama): terikat ke tabel gelombang 2, termasuk cek
  konflik pemilik (uji negatif baris suntikan S11 `queue.rs` terdeteksi). Ditulis ke berkas baru lalu `mv` atomik di
  bawah `flock target/locks/commit-own-test.sh.lock`. Hasil: 349 lulus, 0 gagal.
- Celah yang kemungkinan diminta lewat ORCH di tengah gelombang (tidak disebut plan, sengaja tidak diberikan):
  - S10: `crates/karat-jobs/src/lib.rs` di luar baris `mod`, `crates/karat-cli/src/serve.rs` (WARN heartbeat), dan
    `crates/karat-http/src/registry.rs` atau `bridge.rs` untuk peralihan `KARAT_JOBS_BACKEND` (M5-D9 g);
    `crates/karat-jobs/tests/*` untuk uji antrean di luar modul.
  - S9, S11, S14, S15: pin sidik jari `crates/karat-doc/tests/core_controllers.rs` untuk controller yang dipromosikan
    (pola M4 S9); berkas uji DB di `crates/*/tests/` (S14 alur assign, S15 `setup_custom_perms`).
  - Dependency baru: lewat ORCH (M5-D22 e).

## 10. Progres ORCH pra-gelombang 2 (14 Des 2026 malam)

Agen "ORCH pra-gelombang 2" (workflow `wf_fdc86ea9-766`, mulai 19.59 WIB), berjalan sendirian sebelum gelombang 2;
port 19500 (proses kedua 19505, OE 19790/19890/19990), DB `karat_m5g1o`. Keputusan yang diterapkan: `decisions.md`
bagian "Keputusan ORCH sesudah review G1 (14 Des 2026 malam)" (K-M5-20..K-M5-29), atas [review-g1.md](review-g1.md).

- [x] **1. `decisions.md` dan `plan.md`** (commit yang sama dengan butir ini): bagian baru K-M5-20..K-M5-29 dengan
  rujukan temuan review-g1; tiga entri "Perubahan keputusan" (K-M5-23, K-M5-24, K-M5-29); M5-D11 (d) di kedua dokumen
  (pemanggil pertama `clear_doctype_cache` di jalur tulis: S16, K-M5-24); plan tabel U5 K1 menyebut `remove_attach`
  (K-M5-23), syarat selesai S16 memuat kewajiban M5-D11 (d), dan entri "Riwayat revisi" K-M5-20..29.
- [x] **2. `owners.tsv` G1-fix dan G1-fix-b, `commit-own-test.sh` kasus 9** (commit yang sama dengan butir ini; K-M5-21):
  baris G1-fix (21: mesin query mask `crates/karat-db/src/query/*` + uji DB, hunk DEV-45, skenario `mask_filter*`,
  `crates/karat-zxcvbn/*`, `gen-zxcvbn-data.sh`, `password_policy.rs`, `password_strength*`, `karat-core`
  `json.rs`/`pyrepr.rs` + hunk uji JSON, hunk `handlers.rs` realtime, hunk `find_by_credentials` di
  `crates/karat-auth/src/user.rs` + `auth_db.rs`, hunk notice zxcvbn, `handoff-g1fix.md`) dan G1-fix-b (30:
  `Atom::Tuple` hunk `registry.rs`, empat uji tabel probe, modul baru `country_info.rs` + data + generator + skenario,
  hunk `get_open_count`/`get_external_links` `notifications.rs`, `get_open_count.yaml`, `remove_attach_non_str.yaml`,
  `ci-stats.py`, hunk notice/ADR 0006/handoff-s05 filelock, hunk `CliError` `karat-cli` lib/main, `login_fail_cold_cache`,
  hunk DEV-54 dan S-META-09, `guard.rs` + `seed-docs.txt` + hunk penjaga `difftest.md`, `check-m4-docs.sh`, hunk
  `CLAUDE.md` fixture v5, hunk dok kepala `perm_two_appstate.rs`, `handoff-g1fixb.md`). Konflik dengan S3b/S9..S15:
  tidak ada path bersama tanpa catatan hunk; berkas bersama dengan tahap gelombang 2 hanya sebagai hunk
  (`notifications.rs` bersama S14 `get_notification_info`, `perm_two_appstate.rs` bersama S15, `docs/difftest.md`
  bersama S3b/S10, `karat-cli/src/main.rs` bersama S10). `crates/karat-core/src/pystr.rs` dan `data/unicode_*` tetap
  S13 (K-M5-27: tabel zxcvbn terpisah di `crates/karat-zxcvbn/data/`). `inline.rs`/`testing.rs` (G1C-1) dan
  `interfaces.md` dikerjakan ORCH, tidak diberikan. Kasus 9 `commit-own-test.sh` (berkas baru lalu `mv` atomik di bawah
  `flock target/locks/commit-own-test.sh.lock`): sidik tabel (tahap, jumlah baris per tahap 21/30), G1-fix/G1-fix-b
  diterima di path-nya (49 kasus), ditolak di 35 path S3b/S9..S15/ORCH masing-masing dan di path satu sama lain,
  tahap gelombang 2 ditolak di path baru G1-fix, normalisasi `G01-FIX-B`, baris hunk wajib bercatatan hunk, cek konflik
  kini mencakup G1-fix/G1-fix-b. Hasil: 495 lulus, 0 gagal (run pertama 494/1 karena `crates/*/src/lib.rs` adalah
  baris bersama; contoh negatif diganti `pystr.rs`, direktori uji run gagal `/tmp/commit-own-test.J7LXQL` tertinggal,
  `rm -rf` ditolak izin, lihat bagian 7).
- [x] **3a. G1E-1** (commit yang sama dengan butir ini; review-g1 G1E-1, major): `ControllerRegistry::status`
  (`crates/karat-doc/src/controller.rs`) memberi `Plain` untuk modul `Karat Fixtures V5` (ketujuh kelas fixture v5
  hanya `pass`; `frappe/desk/form/load.py:getdoc` -> `run_method("onload")`, `frappe/model/document.py:insert` tanpa
  hook). Uji unit `status_modul_fixture_v5_plain` (positif tujuh DocType untuk Load/Save/Submit/Cancel/Delete, negatif
  `Karat Fixtures V6`, `karat fixtures v5`, spasi depan/belakang/ganda, `V50`; kontrol `Karat Fixtures`), uji V4
  memakai `V6` sebagai nama mirip. Skenario baru `scenarios/read/fixture/v5_getdoc.yaml` (`milestone: M5`, token
  `user_sysmgr`, enam langkah `expect_same: [status, raw]`): self-check oracle hidup lulus (kunci bersama), oracle vs
  Karat pribadi `karat_m5g1o` :19500 `--milestone M4 --karat-log` 6 PASS, 0 FAIL, H5 0 baris. Smoke getdoc ketujuh
  DocType (KT Customize, KT Customize Row, KT Customized, KT Customized Row, KT Perm Target, KT Queued Submit, KT
  Timeline): enam pertama raw identik byte demi byte; KT Timeline `kt5-timeline-1/-2` oracle 200, Karat 501 D-4
  S-DOC-10 "docinfo.communications berisi baris" (milik S19, terdokumentasi; tidak dimasukkan ke skenario). Insert REST
  di Karat pribadi: KT Customize, KT Perm Target, KT Queued Submit, KT Timeline 200; KT Customized 417 `MandatoryError`
  `category` (Property Setter `reqd` seed, perilaku `Plain` yang benar). Sebelum perbaikan semuanya 501 S-DOC-12
  (bukti review-g1 E11). Guard S-DOC-12 kini benar tanpa perubahan teks.
- [x] **3b. G1B-2 + G1B-4 + G1B-3** (commit yang sama dengan butir ini; review-g1 G1B-2 major, G1B-3, G1B-4):
  modul baru `e2e/tests/target-kind.ts` tanpa impor Playwright: oracle hidup dinilai dari URL lebih dulu (port 8020,
  host apa pun, juga untuk `TARGET=karat` atau `E2E_TARGET_KIND=oe`; URL tidak sah = oracle hidup);
  `E2E_TARGET_KIND=oe` wajib `TARGET=oracle` dan `ORACLE_URL` eksplisit berport 19700-19999 (teks K-M5-20 "197NN-199NN";
  `oracle_kind` Rust tetap 19700-19799), selain itu galat di `isLiveOracle`/`requireRestoredRun` dan di awal
  `globalSetup` (sebelum tes apa pun). `dbQuery`: satu SELECT (`;` selain satu di akhir, `INTO OUTFILE/DUMPFILE`, nama
  ber-kualifikasi DB oracle `_<hex>`/`karat_*` lain/skema sistem ditolak), klien `mariadb --no-defaults` dengan
  `--init-command=SET SESSION TRANSACTION READ ONLY` (DML/DDL ditolak server ERROR 1792, dicek di DB pribadi). Dipakai
  `helpers.ts` (`isLiveOracle`, `baseUrlFor`, `dbQuery`) dan `global-setup.ts`. Self-test baru `node
  e2e/scripts/target-kind-selftest.ts` 43 lulus, 0 gagal (termasuk `requireRestoredRun` di proses node anak:
  `E2E_TARGET_KIND=oe` tanpa `ORACLE_URL` galat, OE 19701 lolos, `TARGET=karat` URL 8020 `CI=1` galat, Karat pribadi
  lolos, `dbQuery` multi-statement ditolak sebelum klien dipanggil). `dbQuery` positif terhadap `karat_m5g1o`
  (`[["12"]]`, kini tidak lagi ERROR 1045 karena `~/.my.cnf`). `scripts/oracle-sandbox.sh` (berkas baru lalu `mv`
  atomik di bawah `flock target/locks/oracle-sandbox.sh.lock`): `serve` mencetak juga `export E2E_TARGET_KIND=oe` dan
  `export ORACLE_URL=http://oracle.localhost:<HPORT>`; `SANDBOX_HEARTBEAT_MAX` wajib bilangan bulat 1-900 dan
  `SANDBOX_HEARTBEAT_POLL` 1-60 (selain itu kode 2 sebelum perintah apa pun; nilai disisipkan ke sh container hanya
  sesudah lolos pola angka). `--self-test` 54 lulus, 0 gagal (kasus baru: 900/5, 1/1, 900/60 sah; 901, 999999, 0,
  0900, -1, bukan angka, poll 61/3600/0 ditolak; `SANDBOX_HEARTBEAT_MAX=999999` dan `POLL=3600` kode 2). Bukti OE
  (stage `g1`, DB `karat_m5g10_oe`, HTTP 19790, Redis 19890, slot `res-lock oe` lewat `serve` dan slot `playwright`
  lewat `res-lock.sh run playwright`): `serve` 14 Des ±20.16-20.18 mencetak kedua env; `eval` lalu `TARGET=oracle
  E2E_COUNTER_GUARD=0 npx playwright test --project=reach` 1 lulus (1,8 detik); negatif `env -u ORACLE_URL
  E2E_TARGET_KIND=oe` rc 1 di `globalSetup` dengan pesan pagar, tanpa tes jalan; `down --drop` (DB dan user OE dihapus,
  slot dilepas). Self-test TS belum dipanggil `ci.sh` (berkas S3b di gelombang 2): permintaan untuk S3b atau G2.
- [x] **3c. G1C-1** (commit yang sama dengan butir ini; review-g1 G1C-1): upstream dibaca dulu
  (`frappe/utils/background_jobs.py:enqueue` 164-180 dedup hanya lewat `get_job` atas job di Redis, `queued`/`started`
  menahan, job lain dihapus lalu di-enqueue ulang; 250-253 `enqueue_after_commit` menunda `enqueue_call` ke
  `frappe.db.after_commit`; `frappe/database/database.py:rollback` -> `after_commit.reset()`). `InlinePending`
  (`crates/karat-jobs/src/inline.rs`) kini multiset id ber-`Arc<Mutex>` yang setiap catatannya dimiliki `PendingMark`
  yang dibawa item `AfterCommit::Job`: lepas saat item dibuang rollback (`AfterCommitQueue::on_rollback` men-drop item)
  dan saat job mulai berjalan (`run_job` sesudah `mark_started`; `mark_done` membuang entri bersama). Hanya enqueue
  langsung (`push_now`) yang dicatat "menunggu commit"; `enqueue_after_commit` (`defer_after_commit`) tidak dihitung
  `queued` sebelum commit. `testing::drain` tidak lagi mengosongkan `InlinePending` (dulu menyamarkan bug). Uji baru:
  `dedup_sesudah_rollback_diterima_after_commit`, `dedup_sesudah_rollback_diterima_langsung` (dedup di dalam request
  tetap ditahan, sesudah rollback diterima, jalan sekali), `sesudah_selesai_job_id_sama_bisa_lagi` (termasuk sesudah
  job gagal dan varian after-commit), `dua_after_commit_satu_transaksi_keduanya_ditunda` (dua `enqueue_call` seperti
  upstream; jumlah eksekusi worker RQ untuk id ganda diverifikasi S10 di OE, K-M5-22); dok `rollback_membuang_job`
  dikoreksi. `cargo test -p karat-jobs` 12 lulus; clippy `-D warnings` bersih. Sisa beda waktu yang didokumentasikan di
  modul (sama dengan antrean Redis S10, runner di akhir request): job `enqueue_after_commit` yang sudah di-commit
  tengah handler belum terlihat `queued` sampai runner mendorongnya; tidak terjangkau di HEAD (belum ada pemanggil
  `ctx.enqueue` produksi, `CommitFlush` menunda Job ke akhir request).
- [x] **4. `interfaces.md` cocok HEAD** (commit yang sama dengan butir ini; review-g1 G1A-3, G1D-4): paragraf
  pencocokan ulang di kepala dokumen (HEAD `5aec491`); bagian 2: pemanggil cukup memanggil `clear_user_cache`/
  `clear_doctype_cache` di titik upstream, pengulangan sesudah commit/rollback sudah diantre `queue_repeat` (antrean
  manual mengulang kerja karena `AfterCommitQueue::push` tidak men-dedup); bagian 5: pemanggil pertama
  `clear_doctype_cache` di jalur tulis S16 (K-M5-24); bagian 6: `ZxcvbnError::Internal(String)`; bagian 11:
  `NOTIFICATION_COUNT_PORTED`, `timeout_as_empty_count`, `is_statement_timeout` ditandai privat. Cek grep semua `pub
  fn`/`struct`/`enum`/`trait` di blok kode terhadap `crates/`: yang belum ada hanya 12 nama bagian 10 [teks gel. 2]
  (penyedia gelombang 2), sesuai penanda.
- [x] **5. Catatan workflow** (commit yang sama dengan butir ini): baris `wf_af18f0f5-f41` bagian 1 diselesaikan
  (selesai 14 Des 19.50 dengan `catat review G1`; 21 entri `started`, 20 `result`, satu-satunya tanpa hasil `Gerbang 1`
  pertama; jam aktif 4,67 dan agen-jam 7,88 dari gabungan interval 21 transkrip `agent-*.jsonl`, jeda tanpa agen
  12.01-18.04 tidak dihitung; data orchestrator menyebut 28 agen, berkas direktori hanya memuat 21, selisih dicatat apa
  adanya; commit `catat review G1` `e5c39e2`, push `main` `e5c39e2` ke origin oleh orchestrator); baris baru
  `wf_fdc86ea9-766` (script `karat-m5-w2-wf_fdc86ea9-766.js`, label "ORCH pra-gelombang 2", mulai 19.59, berjalan);
  `workflows.tsv` satu baris M5 baru; jumlah direktori M5 menjadi 4.
- [x] **6. `docker rmi karat-oracle:v16.63.1-v4`** dicoba sekali (±20.23): ditolak daemon karena container `Created`
  `romantic_pasteur` (`0d01999d65a6`, 14 Des 08.07) memakai image itu; container bukan milik ORCH, tidak dihapus.
  Dicatat di bagian 7 sebagai tindakan user.
- [x] **7. Pemulihan oracle hidup** (jendela `ORCH-pra-w2`, 14 Des 20.24.30-20.25.10 WIB, skrip di scratch yang meniru
  `scripts/ci.sh:finalize_oracle`): sebelum jendela tidak ada agen lain (`pgrep` hanya serve Karat pribadi milik ORCH,
  dimatikan dulu), tanpa `.dirty`/`.window`, `docker ps` tanpa `karat-m5-*`. Sebelum: tabSessions 0, redis-cache oracle
  349 kunci (termasuk antrean Error Log tertunda dari review G1). `oracle_window_begin ORCH-pra-w2` (penanda kotor
  ditulis), `restore_oracle` cepat 37 detik (DB pristine `karat_m5g1o_pristine` dibangun dari snapshot `44ce63ff…` dan
  cocok `fixtures/pristine-v5.sums`; `reset-db` 2 DML, 0 rebuild, 0 sequence, yaitu tabActivity Log dan tabUser sisa
  review G1; berkas site 6 dipulihkan; FLUSHALL redis-cache oracle di dalam jendela); `verify-v5.sql` JUMLAH BEDA 0
  (133 baris); counter 86 entri sama dengan DB pristine; berkas oracle cocok `fixtures/files-v4.sha256`; `reset-db
  --verify-only --manifest fixtures/pristine-v5.sums` kode 0 (checksum dan sidik skema = pristine); tabSeries `'' 12`,
  `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; tabSessions 0; redis-cache DBSIZE 0;
  Error Log 0, Activity Log 0. Langkah akhir M5-D5 a lulus, lalu `oracle_dirty_clear` dan `oracle_window_end`; sesudahnya
  hanya `/tmp/karat-oracle.lock` (tanpa `.dirty`/`.window`). DB pristine `karat_m5g1o_pristine` di-DROP di pembersihan.
  Sesudah jendela ORCH tidak mengirim request apa pun ke oracle hidup.
- [x] **8. Kesehatan HEAD** (HEAD kode dan dokumen `386d66f`): `make check` hijau (1.574 lulus, 0 gagal, 2 diabaikan;
  hanya peringatan manifest `unused dependency` `rpassword`/`fancy-regex` yang sudah diketahui); `cargo deny check`
  advisories/bans/licenses/sources ok; `scripts/commit-own-test.sh` 495 lulus, 0 gagal; `KARAT_STUB_GATE=M4 cargo test
  -p karat-cli --test stub_registry` 13 lulus; `node e2e/scripts/target-kind-selftest.ts` 43/0; `scripts/oracle-sandbox.sh
  --self-test` 54/0 (butir 3b); `scripts/ci.sh rust` LULUS untuk `386d66f` (`20261214T132706Z`, 169 detik;
  `check-m4-docs` mode final LULUS). Baris `restore:cadangan karat_citest` di `history.tsv` masih muncul (tabel probe
  uji, K-M5-17, butir G1-fix-b); tahap tetap ok lewat impor penuh. Commit sesudahnya hanya bagian ini.
- Syarat selesai: semua butir 1-8 dengan bukti di atas; tree bersih; tidak ada proses, OE, slot `res-lock`, DB, user
  DB, atau kunci Redis milik ORCH pra-gelombang 2 yang tersisa.

**Untuk gelombang 2 (ORCH pra-gelombang 2).**

- DocType fixture v5 kini `Plain`: getdoc/insert KT Customize, KT Customized (+ Row), KT Perm Target, KT Queued Submit,
  KT Timeline tidak lagi D-4 S-DOC-12. getdoc KT Timeline masih D-4 S-DOC-10 (docinfo communications, S19).
- Spec terhadap OE: `eval "$(grep '^export ' <scratch>/oe.env)"` dari `oracle-sandbox.sh serve` kini memuat
  `E2E_TARGET_KIND=oe` dan `ORACLE_URL=http://oracle.localhost:<197NN>`; `E2E_TARGET_KIND=oe` tanpa `ORACLE_URL` OE
  gagal di `globalSetup`, dan `TARGET=karat` dengan `E2E_TARGET_KIND=oe` juga ditolak (unset dulu). `dbQuery` bekerja di
  host ini (`--no-defaults`).
- Permintaan ke S3b (atau G2): panggil `node e2e/scripts/target-kind-selftest.ts` di tahap `rust` `scripts/ci.sh`
  (hunk tahap milik S3b), seperti self-test skrip lain.
- `SANDBOX_HEARTBEAT_MAX` > 900 atau `SANDBOX_HEARTBEAT_POLL` > 60 kini kode 2.
- Antrean Inline: dedup sesudah rollback dan sesudah job selesai diterima; `enqueue_after_commit` tidak dihitung
  `queued` sebelum commit. S10 meniru semantik ini untuk `RedisJobQueue` (K-M5-22).

**Lingkungan (ORCH pra-gelombang 2).** Port 19500 (Karat pribadi `karat_m5g1o`), OE stage `g1` 19790/19890 DB
`karat_m5g10_oe` (nama `karat_m5g1o_oe` tidak lolos pola `sandbox_check_db`), DB pristine `karat_m5g1o_pristine` untuk
jendela. Semua dimatikan atau di-DROP (DB dan user `karat_m5g1o@'%'`; OE `down --drop`), `var/sites-karat_m5g1o` dan
`target/oe/g1` dihapus, `flush_karat_redis` untuk ketiga prefix (14 kunci `karat_m5g1o|*`). Oracle hidup: hanya baca di
bawah kunci bersama sebelum jendela (self-check dan smoke getdoc token `user_sysmgr`, yang menulis
`tabUser.last_active/last_ip`), lalu dipulihkan di jendela `ORCH-pra-w2` (butir 7); sesudahnya tidak disentuh. Sisa yang
`rm -rf`-nya ditolak izin sesi: salinan binary dan berkas smoke di scratch `m5-orch-pw2` (±161 MB, disk root) dan
`/tmp/commit-own-test.J7LXQL`; ditambah image v4 (butir 6); ketiganya di bagian 7. `df -h /` akhir 9,8 GB. Berkas kunci
`target/locks/{commit-own-test.sh,oracle-sandbox.sh}.lock` dibiarkan sesuai pola.

## 11. Progres ORCH owners gelombang 3 (15 Des 2026 malam)

Agen "ORCH owners gelombang 3" (workflow `wf_fdc86ea9-766`, sesudah G2, paralel dengan reviewer G2 yang baca saja;
tanpa oracle, OE, DB, port, atau Redis). Keputusan yang diterapkan: M5-D22 c, M5-D11 d (K-M5-24), M5-D19 b.

- [x] **1. `docs/m5/owners.tsv` gelombang 3** (commit yang sama dengan butir ini): baris S3b, S9..S15, G1-fix,
  G1-fix-b, dan G2 dihapus (terakhir dimuat `c9ad4c9`). S16..S21 dari butir "Pemilik" plan bagian 3.2 (kurung kurawal
  dipecah, `**` menjadi `*`, "skenario dan spec di atas" diurai menjadi berkas bernama, hunk bercatatan "hunk", "baris
  <ID>" menjadi baris hunk `docs/stubs.md`/`docs/deviations.md`), ditambah handoff-sNN.md dan G3 `*`. Kewajiban M5-D11
  d S16 (K-M5-24): hunk kasus invalidasi meta lintas proses di `crates/karat-http/tests/perm_two_appstate.rs` dan
  alternatif "uji S16 sendiri" `crates/karat-http/tests/customize_two_appstate*` (nama tidak disebut plan). Baris
  tambahan dari tabel plan: bagian 9 (S19 `crates/karat-core/src/html/*`; S20 dan S21 hunk registrasi perintah
  `crates/karat-cli/src/main.rs`), bagian 4.1 (S18 bagian (a) S-WWW-12; S19 bagian docinfo S-DOC-10; S20 baris yang
  dihapus S-BOOT-18, S-META-02, S-AUTH-10, S-MISC-04, S-DOC-18; S21 bagian M5 S-HTTP-05), bagian 5.1 (S18
  `write/auth/*` `reset`). Template `/update-password` S18 sebagai `crates/karat-desk/templates/*update?password*`
  (plan "+ template" tanpa nama). Baris `*` tetap tujuh, contoh di catatannya diganti contoh gelombang 3. Baris G2-fix
  belum ditambahkan (ORCH menambahkannya saat rute temuan review G2 diputuskan); G2-fix dan G2-fix-c kini ditolak
  `commit-own.sh` sampai barisnya ada. Handoff gelombang 2 tidak mencatat permintaan path untuk S16..S21 di luar yang
  sudah disebut plan. Jumlah baris: `*` 7, ORCH 1, S16 20, S17 25, S18 23, S19 37, S20 23, S21 11, G3 1. Konflik
  pemilik (path dua tahap tanpa catatan hunk): tidak ada. Path yang diklaim lebih dari satu tahap, semuanya hunk:
  `crates/karat-auth/src/login.rs` dan `session.rs` (S17 `logout_other`/`impersonate`, S20 S-AUTH-10),
  `crates/karat-cli/src/main.rs` (S20, S21), `crates/karat-http/tests/perm_two_appstate.rs` (S16, S17, S18),
  `scenarios/write/dbdiff.yaml` (S16 customize, S17 User), `docs/deviations.md` (S16, S19, S20, S21), `docs/stubs.md`
  (S16..S21). `crates/karat-desk/src/boot/mod.rs` (S20) dan `rest/mod.rs` (S19) adalah hunk di berkas yang juga
  tercakup baris `*` `crates/*/src/*/mod.rs` (hanya baris registrasi tahap lain).
- [x] **2. `scripts/commit-own-test.sh` kasus 9** (commit yang sama): terikat ke tabel gelombang 3. Contoh wajib: S16
  diterima untuk `crates/karat-doc/src/custom/custom_field.rs`, S9 ditolak (tanpa baris), G3 dan ORCH diterima untuk 11
  path apa pun. Juga: S1..S15, S3b, G1, G2, G1-fix, G1-fix-b, G2-fix, G2-fix-c, tahap M4, G4/G4-fix/G5, dan S22..S26
  ditolak; G3-fix dan G3-fix-c memakai baris G3; normalisasi `S016`, `s21`, `G03`, `G02-FIX-C`; 95 kasus kepemilikan
  S16..S21; 45 penolakan silang antartahap; 28 path tahap gelombang 2/ORCH/tanpa pemilik ditolak untuk keenam tahap
  (termasuk `runner.rs` dan `crates/karat-doc/tests/hook_order.rs`); `owners.tsv` hanya ORCH dan G3; file bersama `*`
  untuk keenam tahap; handoff sendiri diterima, handoff tahap lain/S15/S22 ditolak; sidik tabel (tahap, jumlah baris
  per tahap, satu handoff per tahap, baris hunk wajib bercatatan hunk); cek konflik pemilik kini fungsi dengan uji
  negatif di dalam skrip (baris suntikan S17 `comment.rs` tertangkap sebagai konflik dengan pemilik berkas S19; baris
  suntikan bercatatan hunk di `session.rs` bukan konflik). Ditulis ke berkas baru lalu `mv` atomik di bawah `flock
  target/locks/commit-own-test.sh.lock`; `owners.tsv` juga dipasang lewat `mv` di bawah `flock
  target/locks/owners.tsv.lock`. Hasil: 613 lulus, 0 gagal. Run pertama 607/6 karena contoh negatif
  `crates/karat-zxcvbn/src/lib.rs` cocok baris bersama `crates/*/src/lib.rs` (kesalahan contoh yang sama dengan run
  pertama ORCH pra-gelombang 2); diganti `matching.rs`. Direktori uji run itu tertinggal (bagian 7).
- [x] **3. Kesehatan**: tidak ada berkas Rust yang berubah (`make check` tidak terpengaruh: hanya `owners.tsv`,
  `commit-own-test.sh`, dan dokumen ini); `scripts/check-m4-docs.sh` mode final LULUS; `bash -n` bersih.
- Celah yang kemungkinan diminta lewat ORCH di tengah gelombang 3 (tidak disebut plan, sengaja tidak diberikan):
  - S17: `crates/karat-doc/tests/hook_order.rs` (syarat selesai: urutan hook insert User dibandingkan rekaman OE;
    pemilik hunk gelombang 2: S10) dan berkas uji DB di `crates/*/tests/` untuk retry username, disable bersesi, J20,
    J21.
  - S16: pin sidik jari `crates/karat-doc/tests/core_controllers.rs` untuk controller yang dipromosikan (pola M4 S9),
    dan `crates/karat-meta/*` bila penggabungan meta Custom Field/Property Setter (`read/customize/meta_merged`) perlu
    berubah.
  - S18: registrasi override template di `crates/karat-desk/src/www/env.rs` (berkas yang sama dengan hunk pemindahan
    `soup` S19) bila template `/update-password` perlu override Karat.
  - S20 dan S21: `crates/karat-jobs/src/lib.rs`/`crates/karat-cli/src/lib.rs` di luar baris `mod`/registrasi,
    `Cargo.toml` crate dan dependency baru (`Cargo.toml`/`Cargo.lock`/`docs/deps.md` lewat ORCH, M5-D22 e). Spec
    `e2e/tests/jobs-scheduler.spec.ts` (nama plan bagian 5.2) tidak cocok proyek `desk-*`/`www-*` di
    `e2e/playwright.config.ts`, sama seperti `error-log.spec.ts`; penambahan proyek milik S24 (handoff-wave2 bagian 10
    butir 3).
  - Tanpa pemilik gelombang 3 di plan, menunggu rute ORCH (G2-fix atau penugasan tahap): runner
    `DIFFTEST_ORACLE_SOCKETIO` dan langkah `redis_check` (`crates/karat-difftest/src/runner.rs`, handoff-wave2 bagian 9
    butir 2), `write/jobs/scheduled_job_type_stop` (S11 ditutup, bagian 9 butir 5), uji DB A4 pagar DEV-46
    `get_open_count`.

**Lingkungan (ORCH owners gelombang 3).** Tidak memakai oracle, OE, DB, port, Redis, atau slot `res-lock`. Berkas
sementara di scratch `m5-orch-o3`. `rm -rf` direktori uji run pertama `commit-own-test.sh`
(`m5-orch-o3/cot/commit-own-test.eIvM3x`, repo uji sintetis, tanpa rahasia) ditolak izin sesi; dibiarkan (bagian 7).
Berkas kunci `target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai pola. `df -h /` 9,8 GB.

## 12. Progres ORCH pra-gelombang 3 (15 Des 2026 malam)

Agen "ORCH pra-gelombang 3" (workflow `wf_a27a395f-ba5`, sesudah review G2; berjalan bersamaan dengan G2-fix,
G2-fix-b, S16, S17, dan S20; tanpa oracle, OE, DB, port, Redis, atau slot `res-lock`). Keputusan yang diterapkan:
K-M5-30..K-M5-38 (keputusan ORCH sesudah review G2, [review-g2.md](review-g2.md) bagian 4), M5-D22 c dan d.

- [x] **1. `docs/m5/owners.tsv` baris G2-fix, G2-fix-b, G2-fix-c** (commit yang sama dengan butir ini; K-M5-30). Sumber
  path: `review-g2.md` bagian 4.2 dan 4.4, K-M5-30..K-M5-35, dicocokkan dengan path nyata (`ls`/`grep`). Jumlah baris:
  G2-fix 25, G2-fix-b 20, G2-fix-c 21 (S16..S21, `*`, ORCH, G3 tidak berubah jumlahnya). Tidak ada path milik S16..S21
  yang diberikan utuh: `crates/karat-http/tests/perm_two_appstate.rs` (G2-fix, kasus revoke serentak) dan
  `docs/deviations.md` (G2-fix DEV-45/46/55, G2-fix-b DEV-29/47/57, G2-fix-c DEV-56) hanya hunk; `tx.rs` (S21) tidak
  diberikan (K-M5-31). Berkas yang dipegang dua agen G2-fix* hanya `crates/karat-core/src/pystr.rs` (G2-fix `py_strip`,
  G2-fix-b `cint_str_big`) dan `docs/deviations.md`, keduanya hunk; `Cargo.toml` (ORCH, M5-D22 e) diberikan ke
  G2-fix-c hanya hunk `[profile.ciopt]`. Penyesuaian dari daftar prompt menurut path nyata: `find_by_credentials` ada di
  `crates/karat-auth/src/user.rs` (bukan `login.rs` S17/S20; `login.rs` tidak memangkas nama user), jadi G2-fix
  mendapat hunk `user.rs`; `unfollow_document` punya dua lapis (`crates/karat-desk/src/timeline/follow.rs` method dan
  `crates/karat-doc/src/collab/follow.rs` hunk); pembaca Check Single lain yang setara tidak ditemukan selain
  `system_settings.rs` dan `website_settings.rs` (`karat-auth/src/home.rs` membaca field Data, `file/private.rs` URL;
  verifikator G2E juga menyatakan kelas bug berhenti di dua berkas itu), jadi baris lain diminta lewat ORCH bila G2-fix
  menemukannya; titik mask diberikan sebagai `crates/karat-db/src/query/*` (tanpa pemilik gelombang 3) ditambah
  `crates/karat-desk/src/search/widget.rs` dan hunk `pyfn.rs`; lokasi uji A4 sebagai hunk
  `crates/karat-desk/src/misc/notifications.rs` dan `crates/karat-desk/tests/misc_db.rs`; G2D-1 juga mendapat hunk
  `crates/karat-db/src/detached.rs` dan `crates/karat-core/src/cache.rs` (helper epoch ganda yang dipakai S17,
  K-M5-35); G2-fix-b mendapat `crates/karat-jobs/src/queue.rs` (G2A-4), `crates/karat-http/src/jobs_bridge.rs`
  (G2A-1/G2A-2), hunk `crates/karat-core/src/after_commit.rs`, `crates/karat-db/src/schema/table.rs`,
  `crates/karat-doc/src/error_log.rs`, dan `crates/karat-http/tests/after_commit.rs`; G2-fix-c mendapat seluruh
  `crates/karat-difftest/src/*` dan `tests/*` (runner, scenario, main/`oracle_kind`, `sio.rs` untuk G2C-2),
  `e2e/tests/target-kind.ts` dan `e2e/scripts/target-kind-selftest.ts` (pagar TS rentang port),
  `scripts/ci-parallel-test.sh` (uji teks `difftest:myisam`), dan hunk controller Scheduled Job Type
  (`crates/karat-doc/src/scheduled_job_type.rs`, `crates/karat-jobs/src/sjt.rs`). Baris S20
  `e2e/tests/jobs-scheduler.spec.ts` diganti `e2e/tests/desk-jobs-scheduler.spec.ts` (K-M5-35). Konflik pemilik (path
  dua tahap tanpa catatan hunk): tidak ada. `owners.tsv` disunting di tempat (Edit dan tulis ulang Python, bukan `mv`
  di bawah `flock target/locks/owners.tsv.lock` seperti ORCH sebelumnya): jendela baca setengah tulis sangat kecil,
  tetapi bukan pola M5-D22 f; dicatat apa adanya.
  **`scripts/commit-own-test.sh` kasus 9** (commit yang sama): G2-fix, G2-fix-b, G2-fix-c diterima di 70 kasus path
  miliknya (G2-fix 28, G2-fix-b 19, G2-fix-c 23, termasuk hunk) dan masing-masing ditolak di 41 path S16..S21 bukan
  hunk-nya dan path ORCH (termasuk `tx.rs`, `login.rs`,
  `session.rs`, `main.rs` karat-cli, `scenarios/write/dbdiff.yaml`, `decisions.md`, `owners.tsv`), serta di 20 path
  agen G2-fix* lain (tidak saling mewarisi baris); normalisasi `G02-FIX`, `g2-fix-B`, `G02-FIX-C`; huruf tanpa baris
  (`G2-fix-a`, `G2-fix-d`, `G1-fix-c`) ditolak; file bersama `*` dan handoff sendiri; sidik tabel diperbarui (tahap
  `* G2-fix G2-fix-b G2-fix-c G3 ORCH S16..S21`, jumlah baris `20 25 23 37 23 11 25 20 21 7`, satu handoff per agen,
  baris `Cargo.toml`/`pystr.rs`/`karat-meta/src/lib.rs` wajib bercatatan hunk); uji negatif pemeriksa konflik
  ditambah baris suntikan G2-fix `tx.rs` tanpa hunk (tertangkap sebagai konflik dengan pemilik berkas S21); S20 ditolak
  untuk nama spec lama. Ditulis ke berkas baru di scratch, diuji di salinan pohon (874 lulus; terhadap `owners.tsv`
  HEAD lama 263 gagal, jadi uji mengikat), lalu `mv` atomik di bawah `flock target/locks/commit-own-test.sh.lock`
  dengan cek sha256 berkas lama. Hasil di repo: **874 lulus, 0 gagal**. Koreksi: pesan commit `753026a` menyebut "76
  path" dan "43 path"; hitungan dari keluaran uji adalah 70 kasus diterima dan 41 penolakan per agen (ditambah 20
  penolakan silang antar-agen, `owners.tsv`, dan handoff).
- [x] **2. `decisions.md` K-M5-30..K-M5-38 dan `plan.md`** (commit yang sama dengan butir ini). `decisions.md`: bagian
  baru "Keputusan ORCH sesudah review G2 (15 Des 2026 malam)" (tabel K-M5-30..K-M5-38 dengan rujukan `review-g2.md`
  bagian 4.1-4.5, butir 4.5 nomor 1-14 terjawab, butir 14 dicatat selesai oleh orchestrator), baris DEV-55, DEV-56,
  DEV-57, dan DEV-45 (diperluas) di "Alokasi deviasi", serta empat entri "Perubahan keputusan" (K-M5-30 komposisi
  gelombang 3, K-M5-33 memperhalus K-M5-6, K-M5-35 nama spec S20, alokasi DEV-55..57). `plan.md`: entri "Riwayat
  revisi" 15 Des 2026 malam (K-M5-30..38); bagian 3.1 gelombang 3 = S16–S21 ditambah G2-fix, G2-fix-b, G2-fix-c,
  maksimal 6 agen serentak di workflow; rincian S20 butir "Spec", bagian 5.2 dan 5.3 memakai
  `desk-jobs-scheduler.spec.ts`; bagian 6 baris DEV-55 (G2-fix), DEV-56 (G2-fix-c, bila dipakai), DEV-57 (G2-fix-b,
  cadangan). Isi teks keputusan dirapikan dari prompt orchestrator tanpa mengubah maknanya.
- [x] **3. Dokumen kecil review-g2 4.4** (commit yang sama): `interfaces.md:453` "30 pemeriksaan" menjadi 31 (cocok
  `crates/karat-doc/src/doctype_validate.rs:validate_fields`, M5-D22 d); alasan DEV-37 diperhalus (judul eksplisit
  snapshot 5xx memuat `str(exception)`, jadi galat sejenis dengan pesan berbeda masuk kelompok "Show Similar Errors"
  terpisah), di-commit lewat `--patch` hanya hunk itu.
- [x] **4. Baris workflow** (commit yang sama dengan butir ini). Bagian 1: baris `wf_fdc86ea9-766` ditutup (selesai 15
  Des 22.09 WIB/15:09Z dengan `catat review G2` 21.49–22.09; lima run dengan jeda batas pemakaian, sesi berakhir, dan
  reboot host ±16.27 menurut `uptime`; 55 agen dengan 26 hasil, jam aktif 10,31, agen-jam 38,10, dihitung ulang dari
  55 transkrip `agent-*.jsonl` dan `journal.jsonl` dengan skrip kecil di scratch; push `main` `bfa4c8b` ke origin oleh
  orchestrator 15 Des, hook `pre-push` `make ci` lulus, menurut data orchestrator; rute review G2 = K-M5-30..38).
  Baris baru `wf_a27a395f-ba5` (script `karat-m5-w3-wf_a27a395f-ba5.js`, berjalan; direktori terbaru dan satu-satunya
  yang `journal.jsonl`-nya memuat "ORCH pra-gelombang 3"; enam agen pertama 22.21). Bagian 2: M5 kini 5 direktori.
  `docs/m5/workflows.tsv`: baris `wf_a27a395f-ba5` (M5, `*`). Bagian 7: `target/r22-copy`, `target/r13-copy`,
  `target/r14-copy` dan scratch `m5-review-g2`, `m5-verify-g2` ditandai dihapus orchestrator (ketiga target dir dan
  kedua scratch tidak ada lagi, dicek ±22.38); scratch `m5-s10`, `m5-s11`, `m5-s14`, `m5-g1b`, `m5-s3b` dicatat di
  paragraf penutup bagian 7 (data orchestrator). Sekalian dicek ulang baris lain bagian 7: berkas `/tmp/commit-own-test.*`,
  `/tmp/res-lock-test.*`, scratch `m5-plan`, `m5-review-g1`, `m5-verify-g1`, dan `m5-orch-pw2` tidak ada lagi
  (`/tmp` dibersihkan saat boot sesudah reboot ±16.27, bukan dihapus agen); container `karat-m4-s02-fx-redis` dan
  `0d01999d65a6` tidak ada lagi di `docker ps -a` (penghapusnya tidak tercatat); image `karat-oracle:v16.63.1-v4`,
  `/mnt/.../karat-m4-s04-spike-target`, dan scratch `m5-orch-o3/cot/commit-own-test.eIvM3x` masih ada.
- [x] **5. Kesehatan** (commit yang sama dengan butir ini). Tidak ada berkas Rust yang diubah tahap ini (hanya
  `owners.tsv`, `commit-own-test.sh`, `decisions.md`, `plan.md`, `interfaces.md`, satu hunk `docs/deviations.md`,
  `workflows.tsv`, dan dokumen ini), jadi `make check` penuh tidak dijalankan. `scripts/commit-own-test.sh`: 874 lulus,
  0 gagal (juga sesudah baris S16 `rest/mod.rs` dari commit ORCH lain `dbad63b`). `scripts/check-m4-docs.sh` dan
  `--final`: LULUS (mode final, 0 peringatan). `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry`: run
  pertama di working tree utama gagal kompilasi karena perubahan belum di-commit milik agen lain
  (`crates/karat-meta/src/schema.rs:279` `tracing::error!` tanpa dependency `tracing` di karat-meta, kerja G2-fix-b yang
  sedang berjalan; tidak disentuh), jadi diulang di worktree bersih `target/wt-orch-pg3` pada HEAD `dbad63b` (memuat
  `753026a` dan `fd1761f`) dengan `CARGO_TARGET_DIR=target/wt-orch-pg3-target`: **13 lulus, 0 gagal** (2 menit 27
  detik). Worktree dan target dir-nya (1,7 GB) dihapus sesudahnya.

**Lingkungan (ORCH pra-gelombang 3).** Tidak memakai oracle, OE, DB, port, Redis, atau slot `res-lock`. Berkas
sementara di scratch `m5-orch-pra-g3` (salinan uji `commit-own-test.sh`, pesan commit, log uji, ±496 KB); `rm -rf` di
akhir tahap ditolak izin sesi, jadi dibiarkan (bagian 7).
Berkas kunci `target/locks/commit-own-test.sh.lock` dibiarkan sesuai pola. Selama tahap ini agen lain meng-commit
`dbad63b` (`-s ORCH` "atas kebutuhan S16": baris hunk S16 `crates/karat-desk/src/rest/mod.rs` dan jumlah baris S16 21
di `commit-own-test.sh`); tidak diubah tahap ini. `df -h /` 11 GB, `/home` ±69 GB bebas.

## 13. Progres ORCH pra-G3 (18 Des 2026)

Agen "ORCH pra-G3" (workflow `wf_a27a395f-ba5`, sesudah gelombang 3 dan sebelum Gerbang 3; satu-satunya agen yang
berjalan; 16.29-±17.25 WIB). Lingkungan: Karat pribadi 19531 (DB `karat_m5g31`), OE `g3` 19791/19891/19991 (DB
`karat_m5g31_oe`, pristine `karat_m5g31_pristine`); oracle hidup hanya baca (skenario `read/`, kunci bersama dipegang
runner). Keputusan yang dicatat: K-M5-43..K-M5-46 ([decisions.md](decisions.md), tabel "Keputusan ORCH sesudah review
G2").

- [x] **1. K-M5-43** (`1ca9353`): `savedocs` memanggil `load::run_onload_dispatch` (permintaan 2 handoff-s17 =
  permintaan 4 handoff-s18). OE vs Karat 78 skenario `savedocs`: HEAD awal `6a5d56b` 75/78, sesudah 76/78; satu-satunya
  beda `write/user/savedocs_onload` langkah 1 FAIL -> PASS; self-check OE `savedocs_onload` `--repeat 2` 2/2. Dampak D-4
  nihil (rincian di K-M5-43).
- [x] **2. K-M5-44** (`849aa3e`): `make_new_doc` memasang `__unsaved` juga untuk Single (P1 handoff-s16).
  `read/customize/meta_merged` langkah 3 dan `desk/customize_form_open` langkah 2 lulus OE vs Karat; 34 skenario `read/`
  Single terhadap oracle hidup tidak memburuk (beda satu-satunya `meta_merged` langkah 3 FAIL -> PASS). Uji DB
  `defaults::tests::template_single_ber_unsaved`.
- [x] **3. K-M5-46**: baris owners `5231483` (hunk `set_new_name` S17) disahkan apa adanya; hanya dicatat.
- [x] **4. Catatan** (commit yang sama dengan butir ini): baris K-M5-43..K-M5-46 di `decisions.md` (K-M5-45 rute
  (a)-(e) persis teks ORCH); status permintaan di handoff-s16 (P1 masuk, P2/P3 K-M5-45 c/d), handoff-s17 (1: K-M5-45 b;
  2: masuk `1ca9353`; 4: K-M5-45 a; 5: K-M5-46), handoff-s18 (permintaan 4 dan baris Progres), handoff-s19
  (permintaan 2: K-M5-45 a), handoff-s20 (sha2: K-M5-45 e).
- [x] **5. Kesehatan perubahan sendiri**: `rustfmt --check` berkas yang disentuh bersih; `cargo clippy -p karat-desk
  --all-targets -- -D warnings` dan `-p karat-doc` bersih. `cargo test -p karat-desk` (DB `karat_m5g31`, Redis 6320):
  302 lulus sebelum dan sesudah. `cargo test -p karat-doc`: sebelum lib 338 lulus dan `d4_paths` 27/29 (gagal
  `comment_bertindak`, `controller_internal_onload`); sesudah lib 339 lulus (uji baru) dan `d4_paths` gagal yang sama.
  Merah `make check` lain (stub_registry, oracle_methods, d4_paths, dbutil_db, fmt berkas tahap lain) tidak disentuh:
  langkah (1) G3.

**Isu terbuka untuk G3** (bukan regresi tahap ini): (a) oracle hidup tidak pristine di `__UserSettings` Administrator
(KT Simple, ditulis 16 Des 09.55; RQ Job, 18 Des 13.56), sehingga `read/getdoctype`, `read/meta/getdoctype_all_2`
langkah 81, dan `getdoctype_all_3` langkah 69 gagal `body.user_settings` terhadap oracle hidup di biner mana pun;
pulih lewat pemulihan oracle di jendela G3. (b) `write/customize/validation_errors` langkah 18 dbdiff gagal OE vs Karat
di biner sebelum dan sesudah: urutan baris `tabComment`/`tabDeleted Document` dua Custom Field yang dihapus mengikuti
urutan `set` Python di `customize_form.py:delete_custom_fields` (hash per proses), Karat memakai urutan meta; perlu
keputusan G3 (DEV baru pola DEV-14/DEV-18 dan pembanding tak berurut, atau data skenario satu field per penghapusan),
bukan pelonggaran diam-diam. (c) Acceptance 2 Karat dua proses sesudah K-M5-43: G3 langkah (2). (d) K-M5-45 (a)-(e)
sudah dirute.

**Lingkungan (ORCH pra-G3).** Biner uji di `target/orch-preg3/{before,after1,after2}` (di `/home`, dihapus di akhir
tahap); scratch `m5-orch-preg3` (log, pesan commit, skrip bantu). OE `g3` `down --drop` (slot dilepas), DB
`karat_m5g31`, `karat_m5g31_pristine`, dan usernya di-DROP, `var/sites-karat_m5g31` dihapus, `flush_karat_redis
karat_m5g31`; hasil pembersihan akhir di laporan tahap.
Hasil pembersihan (±17.25): Karat dan worker mati; OE `g3` turun dengan `--drop` dan slot `oe` dilepas; DB
`karat_m5g31` dan `karat_m5g31_pristine` serta user `karat_m5g31@'%'` di-DROP (`@'10.0.2.1'` tidak ada); 17 kunci Redis
`karat_m5g31|*` dibuang; `var/sites-karat_m5g31` dan `target/orch-preg3` (salinan biner) dihapus; `target/debug`
dibangun ulang pada HEAD `ba2f14f`. `rm -rf` scratch `m5-orch-preg3` (±2,9 MB log, skrip bantu, pesan commit; tanpa
biner dan rahasia) ditolak izin sesi, jadi dibiarkan untuk user (bagian 7). Berkas kunci kosong
`target/locks/pristine-karat_m5g31_pristine.lock` dibiarkan sesuai pola.

## 14. Progres ORCH owners gelombang 4 (19 Des 2026)

Agen "ORCH owners gelombang 4" (workflow `wf_a27a395f-ba5` menurut `workflows.tsv`, sesudah G3, paralel dengan reviewer
G3 yang baca saja; tanpa oracle, OE, DB, port, Redis, slot `res-lock`, atau perintah berat). Keputusan yang diterapkan:
M5-D22 c, M5-D19 b, K-M5-37, K-M5-42.

- [x] **1. `docs/m5/owners.tsv` gelombang 4** (commit yang sama dengan butir ini): baris S16..S21, G2-fix, G2-fix-b,
  G2-fix-c, dan G3 dihapus (terakhir dimuat `e26a542`). S22..S25 dari butir "Pemilik" plan bagian 3.2 (kurung kurawal
  dipecah, `**` menjadi `*`, "skenario di atas" diurai menjadi tujuh berkas `read/`/`write/`/`desk/backups` S22, hunk
  bercatatan "hunk", "baris <ID>" menjadi baris hunk `docs/stubs.md`), ditambah handoff-sNN.md dan G4 `*`. Baris
  tambahan dari tabel plan: bagian 9 (S22 hunk registrasi perintah `crates/karat-cli/src/main.rs`; spec Playwright M5
  milik S24 di gel. 4), bagian 4.1 dan 4.2 (S22 S-HTTP-06, bagian `set-maintenance-mode` S-HTTP-05, S-JOB-03; S23
  S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09), bagian 5.1 (S23 `read/filter_shape/between_non_ascii` dan
  `write/naming/review_dnr_sanitize_column_upper` yang sudah ada), bagian 5.2 (S24 sembilan spec M5 tahap lain dan
  `e2e/tests/*.spec.ts` untuk "Spec M4 (16)", tanpa nama di plan), dan K-M5-37 (S24 S-MISC-05). Permintaan path dari
  handoff yang disebut plan: S24 `e2e/playwright.config.ts` (handoff-s09, handoff-wave2 bagian 10 butir 3,
  handoff-wave3 bagian 9 butir 7; proyek `desk-*` disebut plan bagian 5.2). Tafsir yang perlu dinilai ORCH: S23 hunk
  `crates/karat-desk/src/misc/notification_log.rs` untuk penanda `STUB S-DOC-15` di `getdate_arg`. Penanda itu ada di
  kolom Lokasi baris S-DOC-15 dan ditambah S19 sesudah plan ditulis, jadi masuk "hunk penanda STUB keempat baris"
  walau berkasnya tidak ada di daftar plan. Tanpa hunk itu S23 tidak bisa menghapus S-DOC-15 (aturan 2
  `stub_registry`: setiap ID di komentar `STUB` ada di registri). Baris `*` tetap tujuh, contoh di catatannya diganti
  contoh gelombang 4. Baris G3-fix belum ditambahkan, jadi G3-fix dan G3-fix-<huruf> kini ditolak `commit-own.sh`
  sampai ORCH memutuskan rute temuan review G3. Jumlah baris: `*` 7, ORCH 1, S22 18, S23 23, S24 23, S25 6, G4 1.
  Konflik pemilik (path dua tahap tanpa catatan hunk): tidak ada. Path yang diklaim lebih dari satu tahap semuanya
  hunk: `docs/stubs.md` (S22, S23, S24), `scripts/ci.sh` (S22 `backup-rt`, S24 `rust`), dan
  `scripts/ci-acceptance-map.tsv` (S22, S24).
- [x] **2. `scripts/commit-own-test.sh` kasus 9** (commit yang sama): terikat ke tabel gelombang 4. Contoh wajib: S22
  diterima untuk `crates/karat-cli/src/admin/set_config.rs`, S16 ditolak (tanpa baris), G4 dan ORCH diterima untuk 12
  path apa pun. Juga diuji:
  - penolakan tanpa baris untuk S1..S21, S3b, S5a, S6b, B0, G1..G3, G1-fix, G1-fix-b, G2-fix*, G3-fix, G3-fix-a/c/d
    (termasuk normalisasi `G03-FIX-D`), G5, G5-fix, dan S26;
  - G4-fix dan G4-fix-a memakai baris G4; normalisasi `S022`, `s23`, `G04`, `G04-FIX`, `g4-fix-A`;
  - 67 kasus kepemilikan S22..S25 dan 47 penolakan silang antartahap;
  - 41 path ditolak untuk keempat tahap: path gelombang 3 dan G2-fix* yang ditutup, path ORCH/G4/S26, dan celah di
    bawah;
  - `owners.tsv` hanya ORCH dan G4; file bersama `*` untuk keempat tahap; handoff sendiri diterima, handoff tahap lain,
    S21, dan S26 ditolak;
  - sidik tabel (tahap, jumlah baris per tahap, satu handoff per tahap, 21 berkas hunk wajib bercatatan hunk);
  - pemeriksa konflik pemilik dengan tiga uji suntikan: S22 `scripts/check-m5-docs.sh` tertangkap sebagai konflik
    dengan pemilik berkas S24; S25 `scripts/ci.sh` bercatatan hunk bukan konflik; pola glob S23 `e2e/tests/*`
    tertangkap.
  Ditulis ke berkas baru lalu `mv` atomik di bawah `flock target/locks/commit-own-test.sh.lock`; `owners.tsv` dipasang
  lewat `mv` di bawah `flock target/locks/owners.tsv.lock`. Hasil di repo: **568 lulus, 0 gagal** (kasus 9 = 426
  pemeriksaan; direktori kerja bawaan terhapus sendiri). Uji negatif: skrip baru terhadap tabel gelombang 3 = 188
  lulus, 380 gagal.
- [x] **3. Kesehatan**: tidak ada berkas Rust yang berubah. Commit ini hanya menyentuh `owners.tsv`,
  `commit-own-test.sh`, dan dokumen ini, dan selain `commit-own.sh` beserta ujinya tidak ada kode yang membaca
  `owners.tsv`, jadi `make check` tidak terpengaruh. `bash -n` dan `git diff --check` bersih.
- Celah yang kemungkinan diminta lewat ORCH di tengah gelombang 4. Plan hanya menyebutnya di rincian atau syarat
  selesai, atau tidak menyebutnya sama sekali, jadi sengaja tidak diberikan (pola `hook_order.rs` gelombang 3):
  - S22: `crates/karat-jobs/src/manifest.rs` (rincian: status manifest `delete_downloadable_backups` diubah ke Ported;
    kini `m6(...)`, jadi `register_unported` dan scheduler melewatinya) dan `scripts/ci-parallel-test.sh` (syarat
    selesai: `backup-rt` lulus dengan tahap latar lain dan beban tiruan).
  - S23:
    - `crates/karat-db/src/query/filters/tests.rs`: uji `creation between ["Dec 7 2026", ...]` mengharapkan
      `Unsupported` (S-QUERY-05), jadi merah begitu `dateutil` di-port.
    - `crates/karat-doc/src/website_settings.rs`: S-HTTP-24 (d) `validate_redirects` subset pola (permintaan
      handoff-s09 bagian 1, tidak disebut plan).
    - Hunk `docs/adr/0003-stub-m1-melewati-m4.md`: penanda status "baris dihapus S23" untuk empat pengecualian
      ber-"Dihapus di" M5 (aturan 7, pola S20 `afb438d`; berkas milik S24 di gel. 4).
    - Komentar dokumen `crates/karat-desk/src/nav/widgets.rs` yang menyebut "D-4 S-DOC-15": bukan penanda `STUB`,
      tidak menggagalkan uji, tetapi usang sesudah port.
  - S24: `scripts/report/ci-stats.py` jenis `log` (handoff-s18; M5-D18 memberinya ke S3), kode D-4 Manage Dock/Edit
    Sidebar R0B-3 (K-M5-8; teksnya di S-HTTP-02 oleh G4), `e2e/tests/global-setup.ts`, dan `docs/upstream-map.md`
    (handoff-s16/s18 menyebut "G3/S24"; plan bagian 9 memberinya ke agen gerbang dan S26).
  - Tanpa tahap gelombang 4 menurut plan: K-M5-45 (b) `autoname` sesudah DNR di `crates/karat-doc/src/lifecycle.rs`,
    (c) saran "Did you mean" di `crates/karat-desk/src/rest/mod.rs`, (e) `sha2` di `crates/karat-doc/Cargo.toml`, serta
    usulan G3-fix-a/b/c handoff-wave3. Semuanya dirute ORCH bersama temuan review G3.

**Lingkungan (ORCH owners gelombang 4).** Tidak memakai oracle, OE, DB, port, Redis, atau slot `res-lock`; tidak ada
perintah berat (`commit-own-test.sh` hanya git dan bash di repo sintetis). Berkas sementara ada di scratch
`m5-orch-o4`: generator tabel, salinan uji, dan log (±200 KB, tanpa biner atau rahasia). Direktori kerja run negatif
(tabel lama) dihapus. Berkas kunci `target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai pola. Awal
tahap: `df -h /` 11 GB, `/home` 61 GB bebas; `MemAvailable` ±6,9 GB.

## 15. Progres ORCH pasca-G3 (19 Des 2026)

Agen "ORCH pasca-G3" (workflow `wf_d6bd5f78-f07`, sendirian sebelum gelombang 4; tanpa jendela oracle, OE, DB, port,
Redis, atau slot `res-lock`). Keputusan yang diterapkan: K-M5-47..K-M5-59 ([decisions.md](decisions.md) bagian
"Keputusan ORCH sesudah Gerbang 3 dan review G3"), M5-D20, M5-D22 c dan d.

- [x] **1. `docs/m5/owners.tsv` lajur G3-fix dan celah gelombang 4** (`9917a61`, `6e17c8a`): baris G3-fix-u (43),
  G3-fix-j (33), dan G3-fix-h (28) dari [review-g3.md](review-g3.md) bagian 4.2 dan 4.3 serta K-M5-47 dan K-M5-54; path
  dicek dengan `ls`/`grep` di HEAD (antara lain `crates/karat-doc/src/user/*`, `crates/karat-core/src/markdown/*`,
  korpus `crates/karat-core/tests/data/markdown2_corpus.jsonl`, pemanggil `ops::run_method_on` di REST v1/v2, pemanggil
  `cint_str_big`/`cint_big`, modul uji `karat_test_*` untuk penjaga Drop, `scenarios/write/customize/unique_orphan.yaml`
  untuk K-M5-45 d). Controller User Group belum ada di Karat, jadi `crates/karat-doc/src/user_group.rs` diberikan sebagai
  berkas baru; `clear_cache` penuh (`karat-core/src/cache.rs`) sudah menghapus seluruh keyspace site, jadi tidak perlu
  hunk. Path yang juga dimiliki S22..S25 atau lajur lain bercatatan "hunk"; berkas uji baru lajur berpola
  `g3fix<u|j|h>_*.rs`. Port/OE/DB di kepala bagian disamakan dengan prompt workflow (G3-fix-u 19532, OE 19794,
  `karat_m5g32`; G3-fix-j 19533, 19795, `karat_m5g33`; G3-fix-h 19534, 19796, `karat_m5g34`). Celah `cb22615` (bagian
  14): S22 `manifest.rs` dan `ci-parallel-test.sh` (hunk), S23 `filters/tests.rs`, `website_settings.rs`, `nav/widgets.rs`,
  `crates/karat-desk/Cargo.toml` (hunk), tafsir `notification_log.rs` disahkan, S24 `ci-stats.py` (hunk),
  `e2e/tests/global-setup.ts`, dan hunk D-4 Manage Dock/Edit Sidebar R0B-3 di `nav/dock.rs` dan `nav/sidebar.rs`
  (kode 501-nya kini generik; registrasi di `nav/mod.rs` lewat baris `*`). `scripts/commit-own-test.sh` kasus 9: sidik
  tabel (tahap `* G3-fix-h G3-fix-j G3-fix-u G4 ORCH S22..S25`, jumlah baris 20 27 27 6 7 43 33 28), lajur diterima di
  path-nya dan ditolak di path lajur/tahap lain yang bukan hunk-nya, celah hanya untuk penerimanya, tanpa konflik pemilik;
  **802 lulus, 0 gagal**; uji baru terhadap tabel lama 184 gagal. Kedua berkas dipasang baca-ubah-`mv` di bawah `flock`
  (M5-D22 f).
- [x] **2. Keputusan dan rencana** (`a9d7faa`): `decisions.md` K-M5-47..K-M5-59 dengan rujukan review-g3; `plan.md`
  "Riwayat revisi" 19 Des, bagian 3.1 gelombang 4 (S22..S25 ditambah tiga lajur, maks 2 serentak, urutan antrean), bagian 6
  DEV-45 (diperluas) dan DEV-51 (teks), tanpa DEV baru; `review-g3.md` bagian 4.6 butir 1-13 diberi catatan
  "Diputuskan ..." tanpa mengubah teks temuan.
- [x] **3. Koreksi teks** (`32d86bb`): baris DEV-50 (C5: uji unit `timeline::tag::tests` hanya `filter_tags`/`parse_list`;
  penyaringan izin diuji `read/timeline/tags`) dan langkah DEV-56 di `handoff-g2fixc.md` (E13: `deviation` memaafkan
  seluruh selisih langkah termasuk status; commit salah tetap tertangkap `db_check` langkah berikutnya).
- [x] **4. Draf GHSA di luar repo** (K-M5-36, K-M5-57; tanpa commit, isi tidak disalin ke repo): direktori draf pribadi
  orchestrator (0700, berkas 0600) sudah memuat 01..07; draf K-M5-36 belum ada, jadi ditulis `08` (G2D-1 sisi upstream:
  meta basi di Redis tanpa TTL sesudah revoke di bawah beban) dan `09` (adendum draf 05: DISTINCT sebagai oracle
  kesamaan dan `sort_field` bawaan ber-mask, G2D-2/G2D-3), lalu `10` (G3C-1: `get_next` membocorkan urutan nilai field
  ber-mask dan field permlevel tak terbaca). Bahasa Inggris, format GHSA, PoC generik (DocType dengan field ber-mask dan
  field permlevel 2), v16.63.1; sumber upstream dibaca ulang (`frappe/desk/form/utils.py:get_next` 82-145,
  `frappe/model/meta.py:get_meta` 77-88, `frappe/utils/redis_wrapper.py:ClientCache.set_value`,
  `frappe/cache_manager.py:clear_doctype_cache` 132-144). Pengiriman oleh user.
- [x] **5. Workflow** (commit butir ini): baris `wf_a27a395f-ba5` SELESAI (19 Des ±03.42, resume ke-6 task `wlm85mtls`;
  51 agen dengan 26 hasil, jam aktif ±14,2, agen-jam ±33,3 dari skrip pencatat G3 atas 51 transkrip), push gerbang G3
  oleh orchestrator (`bfa4c8b..4c51c33`, hook `pre-push` lewat `scripts/heavy.sh` lulus `20261218T205746Z` sesudah
  percobaan pertama `20261218T204758Z` lulus tetapi koneksi GitHub ditutup), baris `wf_d6bd5f78-f07` (berjalan), baris
  `workflows.tsv`, dan bagian 7 (`var/sites-karat_m5r84`/`r85` sudah dihapus orchestrator; scratch `m5-review-g3`,
  `m5-verify-g3`, `m5-orch-pra-g3`, `m5-orch-preg3`, `m5-g2fixb` tetap untuk user/orchestrator).
- [x] **6. Kesehatan**: `scripts/commit-own-test.sh` 802/0; `scripts/check-m4-docs.sh` mode final LULUS (0 peringatan);
  `scripts/heavy.sh env KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13 lulus, 0 gagal. Tidak ada berkas
  Rust yang berubah, jadi `make check` penuh tidak dijalankan.

**Catatan untuk gelombang 4.** Lajur G3-fix yang butuh path di luar barisnya (temuan sapuan G3B-2, mis. controller M5 lain
dengan commit tengah) meminta lewat ORCH. S22 mulai sesudah G3-fix-j (K-M5-47) dan mengambil bukti acceptance 5 sesudah
perubahan `restore.rs`/`mariadb.rs` masuk. S24 menulis aturan umum K-M5-52 di ADR 0003 dan memeriksa teks baris
S-DESK-09, S-AUTH-13, S-DOC-20 sesudah lajur selesai. Opsi B/C ADR 0009 (K-M5-58) dan U3 (bila S23 > 1,5x) tetap
pertanyaan user.

**Lingkungan (ORCH pasca-G3).** Tidak memakai oracle hidup (draf GHSA memakai bukti review G2/G3 yang sudah tercatat), OE,
DB, port, Redis, atau slot `res-lock`. Satu perintah berat (`stub_registry`) lewat `scripts/heavy.sh`. Berkas sementara di
scratch `m5-orch-pascag3` (generator tabel, salinan uji, pesan commit, log; tanpa biner atau rahasia); direktori kerja
`commit-own-test` run negatif dan run lulus terhapus sendiri atau dihapus. Berkas kunci
`target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai pola. `df -h /home` 61 GB bebas.

## 16. Progres ORCH owners gelombang 5 (20 Des 2026)

Agen "ORCH owners gelombang 5" (workflow `wf_d6bd5f78-f07` menurut `workflows.tsv`, sesudah G4 partial, paralel dengan
reviewer G4 yang baca saja; tanpa oracle, OE, DB, port, Redis, slot `res-lock`, atau perintah berat). Keputusan yang
diterapkan: M5-D22 c, K-M5-66 butir 6, plan bagian 3.2 S26 dan 3.3 G5.

- [x] **1. `docs/m5/owners.tsv` gelombang 5** (commit yang sama dengan butir ini): baris S22..S25, G3-fix-u, G3-fix-j,
  dan G3-fix-h dihapus (terakhir dimuat `0cfb1b0`). S26 persis dari butir "Pemilik" plan bagian 3.2 S26 (11 path,
  `docs/bench/**` ditulis `docs/bench/*`), ditambah `docs/m5/handoff-s26.md` dan dua baris yang tabel plan bagian 9
  berikan ke S26 di luar butir Pemilik, keduanya bercatatan "plan bagian 9": `THIRD_PARTY_NOTICES.md` (penulis S26,
  K-GATE2-14 "periksa") dan hunk pemeriksaan akhir `docs/stubs.md` ("Akhir: S26"; plan bagian 4 "S26 memeriksa
  keseluruhan"). S26a dan S26b commit dengan `-s S26` (pola S18a/S18b M4, K-G4-7). Alasannya: `commit-own.sh`
  menormalkan S26a/S26b menjadi tahap tersendiri yang tidak punya baris, sehingga nama itu ditolak; plan tidak membagi
  path antara S26a dan S26b, dan baris ganda S26a/S26b akan menjadi konflik pemilik. Baris G4 `*` dipertahankan
  (K-M5-66 butir 6). Baris G5 `*` dari plan bagian 3.3 (tag perbaikan integrasi kecil S26b, pola G5 M4). Baris G4-fix
  belum ditambahkan. Baris `*` tetap tujuh, dengan catatan berisi contoh gelombang 5. Jumlah baris: `*` 7, ORCH 1, S26 14,
  G4 1, G5 1. Konflik pemilik (path dua tahap tanpa catatan hunk): tidak ada. S26 satu-satunya tahap di luar gerbang,
  dan baris `docs/stubs.md` S26 bercatatan hunk.
- **Konflik yang tidak terlihat pemeriksa (untuk ORCH saat rute review G4)**: karena baris G4 `*` dipertahankan,
  `commit-own.sh` menerima G4-fix dan G4-fix-<huruf> untuk path apa pun lewat baris G4, termasuk ke-14 path S26 (mis.
  `scripts/ci.sh`). Kasus 9 menegaskan keadaan ini apa adanya. M5-D22 c tidak memberikan path tahap gelombang aktif ke
  G<n>-fix. Saat menambah baris G4-fix, sertakan satu pengecualian `!` per pola S26 untuk SETIAP tahap G4-fix dan
  G4-fix-<huruf> (pola G4-fix M4). Pengecualian di baris G4-fix tidak berlaku untuk G4-fix-a, karena G4-fix-<huruf>
  membaca barisnya sendiri ditambah baris G4, bukan baris G4-fix. Sesudah itu kasus 9 perlu diperbarui: pemeriksaan
  "tanpa pengecualian !", "G4-fix masih diterima untuk path S26 scripts/ci.sh", dan pemeriksa konflik, yang belum
  memahami `!` (uji suntikan `G4-fix scripts/ci.sh` tanpa `!` kini sengaja tertangkap). Satu titik temu lagi: penjaga
  tengah malam G4-B (K-M5-66 butir 3, bentuk "tolak-mulai `ci.sh full`") menyentuh `scripts/ci.sh`, yang di gelombang 5
  milik berkas S26. Pilihannya hunk G4-fix bercatatan hunk di kedua baris (baca-ubah-`mv` di bawah `flock`, M5-D22 f),
  atau penjaga di `scripts/difftest.sh` (tanpa pemilik gelombang 5).
- [x] **2. `scripts/commit-own-test.sh` kasus 9** (commit yang sama): terikat ke tabel gelombang 5. Contoh wajib: S26
  diterima untuk `docs/m5/report.md`, S22 ditolak (tanpa baris), dan ORCH diterima untuk 84 path berbeda, begitu juga
  G4 dan G5. Juga diuji:
  - penolakan tanpa baris untuk S1..S25, S3b, S5a, S6b, B0, G1..G3, G1-fix, G1-fix-b, G2-fix*, G3-fix, G3-fix-a/c/d,
    G3-fix-u/j/h (termasuk normalisasi `G03-FIX-U`), S26a, S26b (termasuk `S26A` dan `s026b`), S27, G6, dan G6-fix;
  - normalisasi `S026`, `s26`, `G04`, `g05`, `G04-FIX`, `g4-fix-A`;
  - G4-fix dan G4-fix-a memakai baris G4, G5-fix memakai baris G5;
  - S26 diterima untuk 15 contoh path miliknya dan 9 file bersama `*`, serta ditolak untuk 61 path lain: berkas
    S22..S25 dan lajur G3-fix yang sudah ditutup, path ORCH (`decisions.md`, `interfaces.md`, `handoff-keputusan.md`,
    `workflows.tsv`, `plan.md`, `Cargo.toml`, `Cargo.lock`, `deny.toml`, `docs/deps.md`, `res-lock.sh`), handoff tahap
    lain, `review-g4.md`, `handoff-g4fix.md`, path harness G4-fix (`suite.rs`, `runner.rs`, `difftest.sh`), dan celah
    di bawah;
  - `owners.tsv` ditolak untuk S26, diterima untuk ORCH, G4, G4-fix, dan G5;
  - sidik tabel: tahap, jumlah baris per tahap, himpunan pola S26 persis, dua baris plan bagian 9 bercatatan, satu
    handoff, G4/G5/ORCH hanya `*`, dan baris hunk `docs/stubs.md`/`docs/deviations.md` bercatatan hunk;
  - pemeriksa konflik pemilik dengan empat uji suntikan: S25 `scripts/check-m5-docs.sh` tertangkap sebagai konflik
    dengan pemilik berkas S26; S25 `scripts/ci.sh` bercatatan hunk bukan konflik; pola glob S25 `docs/*` tertangkap;
    G4-fix `scripts/ci.sh` tanpa `!` tertangkap.
  Kedua berkas ditulis ke berkas baru lalu dipasang dengan `mv` atomik di bawah `flock`
  (`target/locks/commit-own-test.sh.lock`, `target/locks/owners.tsv.lock`). Hasil di repo: **567 lulus, 0 gagal**
  (kasus 9 = 424 pemeriksaan; direktori kerja bawaan terhapus sendiri). Uji negatif: skrip baru terhadap tabel
  gelombang 4 = 372 lulus, 195 gagal; skrip lama terhadap tabel baru = 219 lulus, 591 gagal.
- [x] **3. Kesehatan**: tidak ada berkas Rust yang berubah. Selain `commit-own.sh` dan ujinya, tidak ada kode yang
  membaca `owners.tsv`, jadi `make check` tidak terpengaruh. `bash -n` dan `git diff --check` bersih.
- **Celah yang kemungkinan diminta lewat ORCH di gelombang 5.** Plan hanya menyebutnya di rincian tahap, syarat
  selesai, atau keputusan, jadi sengaja tidak diberikan (pola `cb22615`):
  - S26b:
    - `scripts/ci-parallel-test.sh`: kasus 7 "7 bawaan MILESTONE" menegaskan `MILESTONE="${KARAT_MILESTONE:-M4}"` di
      `scripts/ci.sh`, jadi merah begitu bawaannya M5.
    - `scripts/ci-e2e-report-test.sh`: "uji runner" di rincian S26b. `FAKE_MILESTONE` bawaannya M4 "sama dengan
      bawaan ci.sh", dan kasus 3 menguji `run-tagged.sh` dengan mode laporan `@M5`.
    - `scripts/e2e-karat.sh`: punya bawaan sendiri `KARAT_MILESTONE:-M4` (baris 93). `ci.sh` mengekspor nilainya,
      jadi bawaan ini hanya berlaku untuk pemanggilan langsung.
    - Berkas harga bertanggal `scripts/report/prices-<tanggal>.json` untuk `cost.py --prices` (plan bagian 11 butir
      2; preseden `prices-20261103.json`).
    - Bagian "Helper E2E dan mode laporan `@M5`" di `docs/difftest.md` (bagian S3, baris 1413-1416): teks mode
      laporan usang sesudah S26b. handoff-s24 butir 11 menyebut "untuk G4/S26".
  - S26a: `docs/m5/gaps.md` (K-M5-64: celah harness langkah persiapan SQL per sisi, M6; handoff-wave4 bagian 10
    butir 9 dan bagian 11 butir 1).
  - Tetap ORCH: `docs/deps.md` ("diperiksa" S26a; perubahan lewat permintaan handoff, M5-D22 e) dan
    `handoff-keputusan.md`/`workflows.tsv` (plan bagian 11 butir 1).

**Lingkungan (ORCH owners gelombang 5).** Tidak memakai oracle, OE, DB, port, Redis, atau slot `res-lock`. Tidak ada
perintah berat (`commit-own-test.sh` hanya menjalankan git dan bash di repo sintetis). Berkas sementara ada di scratch
`m5-orch-o5`: generator tabel, potongan kasus 9, salinan uji, pesan commit, dan log (tanpa biner atau rahasia).
Direktori kerja run lulus terhapus sendiri. Direktori kerja dua run negatif (`tmp/commit-own-test.*` di scratch itu,
±5 MB) tertinggal karena `rm -rf` berpath absolut ditolak izin agen, untuk dihapus user atau orchestrator (bagian 7).
Berkas kunci `target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai pola. Awal tahap: `df -h /` 11 GB
dan `/home` 59 GB bebas; `MemAvailable` ±6,8 GB.

## 17. Progres ORCH pasca-G4 (20 Des 2026)

Agen "ORCH pasca-G4" (workflow `wf_abcae2f0-6ad`, mulai 02.08, sendirian sebelum gelombang 5a; tanpa jendela oracle,
OE, DB, port, Redis, atau slot `res-lock`; selain git dan penyunting hanya menjalankan `scripts/commit-own-test.sh` dan
`scripts/check-m5-docs.sh`). Tugasnya mencatat keputusan orchestrator D1-D15 (20 Des ±02.30, sesudah
[review-g4.md](review-g4.md) bagian 4.1-4.6) tanpa memutuskan ulang. D1-D15 berurutan menjadi K-M5-67..K-M5-81.

- [x] **1. Keputusan dan dokumen** (`637e8cb`, 02.27):
  - `decisions.md` bagian baru "Keputusan ORCH sesudah review G4": K-M5-67..K-M5-81 dengan ID temuan G4, lajur, dan
    path. Revisi ditulis sebagai baris baru: K-M5-67 (K-M5-66 butir 6), K-M5-73 dan K-M5-74 (K-M5-66 butir 2 dan 3),
    K-M5-76 (K-M5-65 a dan b), K-M5-69 (K-M5-49), K-M5-70 (K-M5-52), K-M5-71 (K-M5-45 a), K-M5-77 (K-M5-55), dan
    K-M5-80 (K-M5-57). Baris lama hanya diberi "(direvisi K-M5-<n>)". Tabel alokasi deviasi, rincian U5 (K12), dan
    "Perubahan keputusan" ikut diperbarui.
  - `plan.md`: baris U5 K12, baris deviasi bagian 6, butir "Gelombang 5" bagian 3.1, dan riwayat revisi.
  - `docs/deviations.md`: DEV-58 baru (status rencana G4-fix-u; lokasi diisi lajur), catatan DEV-45 (G4B-3, K-M5-69),
    koreksi teks DEV-49 (G4E-1, K-M5-73; teks final oleh G4-fix-h), dan perluasan DEV-57 (G4C-2, K-M5-76; kode oleh
    G4-fix-j). Ketiganya ditulis langsung, bukan diserahkan sebagai hunk.
  - `review-g4.md` bagian 4.2 dan 4.6: setiap baris temuan dan butir rute diberi "Diputuskan K-M5-<n>"; teks temuan
    tidak diubah.
  - `interfaces.md` tidak diubah karena tidak ada tanda tangan lintas lajur yang berubah. `add_comment` tetap satu titik
    `ops::add_comment_method` di bawah `ops::run_method_on` (G4-fix-u). API `karat_core::markdown` tetap; G4-fix-j
    hanya mengubah isinya. `fancy-regex` masuk lewat hunk Cargo milik G4-fix-j.
  - `scripts/check-m5-docs.sh` (mode kerangka) LULUS: registri 66 baris, DEV-1..58 (56 baris), 7 peringatan isian S26.
- [x] **2. `owners.tsv` dan kasus 9** (`d263012`, 02.27):
  - Baris baru: G4-fix-h 39 (19 positif, 20 `!`), G4-fix-u 50 (30 dan 20), G4-fix-j 55 (35 dan 20), dan G4-fix polos 21
    (hanya `!`). Path dicek ada di HEAD `b35a611`, kecuali tiga handoff lajur dan glob berkas uji baru
    `g4fix<h|u|j>_*.rs`.
  - `!` per pola S26 kecuali hunk lajur sendiri (`scripts/ci.sh` untuk h, `docs/stubs.md` untuk u dan j). Ditambah `!`
    untuk tujuh dokumen kendali ORCH: decisions, plan, interfaces, handoff-keputusan, workflows.tsv, owners.tsv, dan
    review-g4. File bersama bercatatan hunk.
  - Kasus 9 memeriksa sidik tabel baru, penerimaan dan penolakan per lajur, konflik pemilik (pemeriksanya kini paham
    `!`), dan baris mati (`self_excluded`), ditambah uji suntikan.
  - Hasil: **815 lulus, 0 gagal**. Uji negatif skrip baru terhadap tabel `b35a611`: 713 lulus, 102 gagal.
  - Dipasang dengan `mv` atomik di bawah `flock` (`target/locks/{owners.tsv,commit-own-test.sh}.lock`).
  - Celah yang disadari: G4-fix-<huruf> selain h/u/j (mis. G4-fix-a) tetap diterima untuk path apa pun lewat baris G4
    `*` (K-M5-66 butir 6). Kasus 9 menegaskannya apa adanya. Lajur wajib commit dengan `-s G4-fix-h`, `-s G4-fix-u`,
    atau `-s G4-fix-j`.
- [x] **3. GHSA** (di luar repo, tanpa commit; K-M5-80): draf 10 (`get_next`) dikoreksi. Klaim bahwa Karat sudah aman
  diganti keterangan bahwa fail-safe Karat sempat bisa dilewati lewat lipatan huruf identifier dan diperbaiki di
  G4-fix-u, tanpa detail eksploit Karat. Saran perbaikan upstream ditambah syarat nama kolom kanonik. Draf 11 baru
  ditulis untuk sisi upstream G4B-4 (`Document.add_comment` lewat `run_doc_method` dengan izin read; bukti paritas OE
  `v92`). Keduanya disimpan di direktori draf orchestrator (0700, berkas 0600), berbahasa Inggris, tanpa data pribadi,
  dan diberi catatan internal "kirim sesudah perbaikan G4-fix-u mendarat". Isinya tidak disalin ke repo.
- [x] **4. Catatan workflow** (commit yang sama dengan bagian ini):
  - Bagian 1: baris `wf_d6bd5f78-f07` jadi SELESAI dengan angka akhir, resume, dan push G4; baris
    `wf_abcae2f0-6ad` (berjalan) ditambahkan, juga di `workflows.tsv`.
  - Bagian 2: jumlah direktori M5 jadi 7.
  - Bagian 7: penghapusan oleh orchestrator, scratch review G4 yang sengaja disimpan, dan sisa lain.
- [x] **5. Kesehatan**:
  - `commit-own-test.sh`: 815/0.
  - `docs/stubs.md` tidak berubah, jadi `stub_registry` tidak dijalankan.
  - `git diff --check` bersih, dan `check-m5-docs.sh` LULUS.

**Tafsir yang perlu dilihat ORCH.**

- **K-M5-68**: residu S-WWW-13 yang tetap di registri dijangkarkan ke M7 hardening `SPEC.md:577`. Alasannya, gerbang
  stub M5 menolak baris yang masih ada dengan "Dihapus di" ≤ M5.
- **K-M5-71**: `comment_by` ditafsir sebagai nama lengkap user sesi, seperti `get_fullname()` di upstream
  `frappe/desk/form/utils.py:add_comment`.
- **Pintu REST**: `execute_doc_method` v1/v2 ada di `crates/karat-desk/src/rest/`, bukan `karat-http`, dan `owners.tsv`
  memakai path nyata itu.

**Lingkungan (ORCH pasca-G4).**

- Sumber daya: tidak memakai oracle hidup, OE, DB, port, Redis, atau slot `res-lock`, dan tidak ada perintah berat.
  Sekitar 02.32: `df -h /` 11 GB dan `/home` 59 GB bebas, `MemAvailable` ±6,8 GB.
- Berkas sementara ada di scratch `m5-orch-pascag4` (±4,4 MB): salinan uji, pohon uji kecil, direktori kerja run
  negatif `commit-own-test.sh`, pesan commit, dan log, tanpa biner atau rahasia. Direktori kerja run lulus terhapus
  sendiri. `rm -rf` atas scratch itu ditolak izin agen 20 Des ±02.36, tidak dicarikan jalan lain, dan dicatat di
  bagian 7.
- Berkas kunci `target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai pola.

## 18. Progres ORCH pasca-gladi (20 Des 2026)

Agen "ORCH pasca-gladi" (workflow `wf_16c9fdbc-076`, mulai 10.10, awal gelombang 5b; tanpa jendela oracle, OE, DB,
port, Redis, atau slot `res-lock`). Satu agen lain berjalan bersamaan: verifikator baca-saja "Verifikasi P (akun, Desk,
keamanan)", yang tidak commit. Tugasnya mencatat keputusan orchestrator E1-E11 (20 Des ±10.30, sesudah gladi ulang G4
partial, [handoff-wave4.md](handoff-wave4.md) bagian 13) tanpa memutuskan ulang. E1-E8, E10, dan E11 menjadi K-M5-82
(a)-(j); E9 menjadi K-M5-83.

- [x] **1. Keputusan dan riwayat revisi** (commit pertama tahap ini):
  - `decisions.md` bagian baru "Keputusan ORCH sesudah gladi ulang G4 (20 Des 2026)": K-M5-82 (a)-(j) dan K-M5-83.
    K-M5-66 butir 4 diberi "(direvisi K-M5-82 b)", dan "Perubahan keputusan" mendapat satu entri.
  - `plan.md`: entri riwayat revisi dan kalimat gelombang 5b di bagian 3.1 butir "Gelombang 5".
- [x] **2. `owners.tsv` dan kasus 9** (commit kedua tahap ini):
  - Baris baru (path dicek ada di HEAD `85681fb`): G4-fix-h `scenarios/write/user/self_settings.yaml` (hunk langkah 6,
    G4-C opsi a, K-M5-82 b), G4-fix-j `crates/karat-doc/src/validate.rs` (hunk `cast_fieldtype`) dan
    `crates/karat-desk/src/www/settings.rs` (hunk `cint_or`) (K-M5-82 d). Jumlah baris: G4-fix-h 40, G4-fix-j 57.
  - Catatan baris yang ada: G4-fix-h `scripts/ci.sh`, `ci-parallel-test.sh`, `ci-stats.py`, `difftest.sh`, dan
    `docs/m5/ci.md` mendapat batas waktu tahap latar dan `DIFFTEST_ORACLE_CACHE_CLEAR=0` tidak sah (K-M5-82 c); catatan
    G4-fix-u `scenarios/write/user/*` kini menyebut hunk G4-fix-h di `self_settings.yaml`; G4-fix-j `docs/stubs.md`
    mendapat kalimat S-DOC-20 (K-M5-82 d). Komentar kepala tabel mencatat pengesahan hunk `bridge.rs` `3bf847b`
    (K-M5-82 e) dan aturan baris owners hasil verifikasi K-M5-83.
  - Pengecualian `!` lajur tidak berubah. Hunk G4-fix-h di bawah baris polos G4-fix-u `scenarios/write/user/*` bukan
    konflik pemilik (pemeriksa kasus 9 menghitung baris bercatatan hunk).
  - Kasus 9: contoh path lajur (`h_ok` + `self_settings.yaml`, `j_ok` + `validate.rs`, `settings.rs`), jumlah baris
    per tahap, dan cek baru "hunk K-M5-82 bercatatan hunk". Hasil: **825 lulus, 0 gagal**. Uji negatif skrip baru
    terhadap tabel HEAD `85681fb`: 823 lulus, 2 gagal (cek hunk K-M5-82 dan jumlah baris).
  - Kedua berkas dipasang dengan `mv` atomik di bawah `flock` (`target/locks/{owners.tsv,commit-own-test.sh}.lock`).
- [x] **3. E8 (deps dan notice) dan E5** (commit ketiga tahap ini):
  - `docs/deps.md` baris fancy-regex: kolom "Dipakai di" sudah `karat-core` sejak G4-fix-j (`c1f1dec`; permintaan S26a
    butir 1 terpenuhi). Alasannya kini menyebut pemakai di karat-core (`pyre_regex.rs` membangun dan mencocokkan atas
    terjemahan `pyre.rs`), dan bahwa karat-desk tidak lagi memakainya (`grep fancy_regex` hanya di
    `crates/karat-core/src/pyre_regex.rs` dan karat-difftest bukan pemakai; `Cargo.toml` crate hanya karat-core).
  - Asal kode. `pyre_case.rs` adalah tabel data bangkitan (`oracle/scripts/gen_redirect_regex_corpus.py case-table`
    di image oracle, Python 3.14.8, Unicode 16.0.0). Isinya: pasangan `_sre.unicode_tolower` dan
    `_PyUnicode_ToUppercase` (data Unicode, Unicode-3.0) serta salinan `re/_casefix.py:_EXTRA_CASES` (berkas CPython
    yang dibangkitkan `Tools/build/generate_re_casefix.py` dari data Unicode; PSF-2.0 dan Unicode-3.0). Nama-nama itu
    dicek di image oracle (`docker run --rm --network none`, `timeout -s KILL 30` di dalam container). `pyre_regex.rs`
    menulis ulang semantik `sre` (`MAX_UNTIL`/`MIN_UNTIL`, `must_advance`, `_MAXCACHE`) di atas `fancy-regex`, tanpa
    kode `Modules/_sre`.
  - `THIRD_PARTY_NOTICES.md` bagian CPython mendapat butir "tambahan gelombang 5 M5" untuk `pyre.rs`, `pyre_case.rs`,
    dan `pyre_regex.rs`, ditambah satu kalimat di ringkasan perubahan (tabel data adalah keluaran CPython atas data
    Unicode). Teks PSF-2.0 sudah ada di bagian CPython, dan teks Unicode License V3 di bagian Babel. Hunk kecil di
    berkas S26 (ORCH `*`); S26b tetap memeriksa ulang notice di akhir (K-GATE2-14).
  - E5: `interfaces.md` bagian 15 mencatat `AuthEvents::precheck_authentication_log` (`3bf847b`) yang disahkan.
  - `scripts/check-m5-docs.sh` (mode draf): LULUS, 0 peringatan.
- [x] **4. Catatan workflow** (commit keempat tahap ini):
  - Bagian 1: baris `wf_abcae2f0-6ad` jadi SELESAI dengan angka akhir (6 agen dengan 6 hasil, jam aktif 7,86,
    agen-jam 10,75, satu run tanpa jeda) dan hasil gladi ulang partial; baris `wf_16c9fdbc-076` (berjalan)
    ditambahkan, juga di `workflows.tsv`. Angka dihitung dengan skrip kecil di scratch (aturan bagian 1).
  - Bagian 2: jumlah direktori M5 jadi 8.
  - Bagian 7 (E10, E11): penghapusan orchestrator ±10.20 dicek dan dicatat (target `karat-m4-s04-spike-target`,
    `karat-review-g4-{A..D}`, dan `karat-g4fixu-target` di `/mnt/01DBBA1D2B3C1F60`; scratch `m5-orch-pascag4`; biner
    scratch lajur). Sisa G4-fix-j Permintaan 4 sudah bersih (dibersihkan agen gladi ulang G4). Container
    `youthful_noyce` tidak ada lagi di `docker ps -a`. Scratch lajur gelombang 5a, review G3/G4, dan gerbang G4 masih ada
    dan dicatat ukurannya.
- [x] **5. Kesehatan:**
  - `scripts/commit-own-test.sh`: **825 lulus, 0 gagal** (butir 2).
  - `docs/stubs.md` tidak berubah, jadi `stub_registry` tidak dijalankan.
  - `git diff --check` bersih di setiap commit; `scripts/check-m5-docs.sh` (mode draf) LULUS sesudah butir 3 dan 4.
  - Tidak ada perintah berat (tanpa cargo, `make check`, atau `ci.sh`): hanya berkas dokumen, `owners.tsv`, dan skrip
    uji `commit-own-test.sh` yang berubah.

**Catatan untuk tahap berikutnya.**

- **ORCH catat verifikasi** (K-M5-83): baris owners untuk temuan di luar path lajur. Pola hunk K-M5-82 b dan d (baris
  bercatatan `hunk:` di bawah baris polos lajur lain bukan konflik) dan kasus 9 (`h_ok`/`u_ok`/`j_ok`, jumlah baris
  per tahap) perlu diperbarui bersama.
- **G4-fix-h**: K-M5-82 b (skenario `self_settings` langkah 6, bukti OE `--repeat` >= 5) dan K-M5-82 c (batas waktu
  tahap latar, baris `batas-waktu`, `DIFFTEST_ORACLE_CACHE_CLEAR=0` membuat total `tidak-sah`). `check-m5-docs.sh
  --final` sudah menolak total selain `ok`, jadi pola `tidak-sah` tidak butuh hunk S26.
- **G4-fix-j**: K-M5-82 d (hunk `cint` `validate.rs` dan `settings.rs`, kalimat S-DOC-20).
- **S26b**: `CLAUDE.md` menyebut "K-M5-1..81"; menjadi K-M5-1..83 atau lebih sesudah catat verifikasi (milik S26).
  Daftar calon laporan bug upstream di laporan M5 ditambah ras `create_contact` (K-M5-82 b). Baris `docs/m5/gaps.md`
  Document Naming Rule M6 (K-M5-82 f). Bench resmi dengan aturan beban E10 (K-M5-82 i). Pemeriksaan akhir notice
  (K-GATE2-14) melihat butir 3 di atas, termasuk catatan baris copyright Unicode di bawah.
- **Notice Unicode** (bukan cacat baru gelombang 5): sejak S6/G1 bagian CPython menyebut "Unicode License v3" untuk
  tabel turunan data UCD, sedangkan teks yang disalin di bagian Babel adalah salinan CLDR (`Copyright © 2004-2025
  Unicode, Inc.`). Teks lisensinya sama; hanya baris copyright UCD yang berbeda tahunnya. S26b boleh menambah salinan
  khusus UCD bila pemeriksaan akhir menilainya perlu.

**Lingkungan (ORCH pasca-gladi).**

- Sumber daya: tidak memakai oracle hidup, OE, DB, port, Redis Karat (selain satu `--scan` baca-saja prefix
  `karat_m5g42|` untuk mengecek pembersihan), atau slot `res-lock`, dan tidak ada perintah berat. Satu container
  sekali pakai baca-saja: `docker run --rm --network none --entrypoint timeout karat-oracle:v16.63.1 -s KILL 30 sh -c
  'grep ...'` untuk mengecek nama `re/_casefix.py`, `re/_compiler.py`, dan `re/__init__.py` CPython 3.14.8 (selesai,
  terhapus sendiri). Sekitar 10.21: `df -h /` 11 GB dan `/home` 39 GB bebas; `MemAvailable` ±8,0 GB.
- Milik verifikator P yang sedang berjalan (bukan sisa): `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-P`,
  `var/sites-karat_m5r61`, dan scratch `m5-verify-g5`.
- Berkas sementara di scratch `m5-orch-pascagladi`: skrip statistik workflow, skrip suntingan, pesan commit, log
  `commit-own-test.sh`, dan direktori kerja uji negatif (repo sintetis), tanpa biner atau rahasia. Direktori kerja run
  lulus terhapus sendiri. `rm -rf` atas direktori kerja uji negatif ditolak izin agen 20 Des ±10.22; tidak dicarikan
  jalan lain dan dicatat di bagian 7. Berkas kunci `target/locks/{owners.tsv,commit-own-test.sh}.lock` dibiarkan sesuai
  pola.

## 19. Progres ORCH catat verifikasi (20 Des 2026)

Agen "ORCH catat verifikasi" (workflow `wf_16c9fdbc-076`, gelombang 5b) mulai ±11.05 WIB sebagai satu-satunya agen
yang berjalan. Tahap ini tidak memakai jendela oracle, OE, DB, port, Redis, atau slot `res-lock`. Tugasnya mencatat
hasil verifikasi adversarial K-M5-83 (lensa P dan W, masing-masing dengan skeptis) dan merutekannya menurut aturan tetap
K-M5-83, tanpa keputusan di luar aturan itu.

- [x] **1. Catatan verifikasi, rute, dan riwayat revisi** (commit pertama tahap ini):
  - `review-g4.md` bagian baru 6 "Verifikasi perbaikan gelombang 5 (gelombang 5b, K-M5-83)", berpola bagian 1-5:
    peran, waktu, HEAD, port, dan DB; daftar periksa 32 butir; temuan VP-1, VP-2, dan VW-1..VW-6; verdict skeptis
    beserta koreksinya dan temuan samping VP-SK-1; rute; serta sentuhan oracle dan pembersihan. Bagian 1-5 tidak
    berubah.
  - `decisions.md` bagian baru "Rute verifikasi gelombang 5 (20 Des 2026)" dengan K-M5-84..K-M5-89. Penanda
    "(diperluas/diperhalus/dilengkapi K-M5-8x)" ditambahkan di K-M5-69 G4B-2 (a), K-M5-70, K-M5-76 (a), K-M5-77 G4E-6,
    dan K-M5-82 (d) serta (g). "Perubahan keputusan" mendapat satu entri.
  - `plan.md`: entri riwayat revisi.
- [x] **2. `owners.tsv` dan kasus 9** (commit kedua tahap ini):
  - Path temuan dicek dengan `ls`/`grep` di HEAD `88f14d2`. Path yang belum dimiliki lajurnya mendapat baris hunk baru:
    - G4-fix-u: `crates/karat-doc/src/lifecycle.rs`, `share.rs`, `docshare.rs`, dan
      `docs/adr/0003-stub-m1-melewati-m4.md` bagian "Perluasan K-M5-70" (K-M5-84). Pengecualian `!` G4-fix-u untuk
      ADR 0003 dicabut, mengikuti pola hunk G4-fix-h `scripts/ci.sh`; pemilik berkas tetap S26.
    - G4-fix-j: `crates/karat-core/src/cast.rs`, `crates/karat-doc/src/load.rs`, `crates/karat-doc/src/defaults.rs`
      (pemanggil `fix_numeric_types`), dan `crates/karat-meta/src/loader.rs` (Property Setter lewat `cast`) (K-M5-86).
  - Path temuan lain sudah dimiliki lajurnya: `user_admin/*`, `user/*`, `guard.rs`, `pyre*`, `redirect.rs`, korpus
    redirect, `admin/*`, `bench_summary.py`, `bench.sh`, serta hunk `docs/stubs.md` dan `docs/deviations.md`. Catatannya
    ditambah rujukan K-M5-84..K-M5-88. `docs/bench.md` (VW-6) tetap milik S26 tanpa hunk lajur (K-M5-88).
  - Jumlah baris: G4-fix-u 50 → 53, G4-fix-j 57 → 61; lainnya tetap. Komentar kepala tabel mencatat tambahan ini.
  - Kasus 9 diperbarui:
    - contoh path `u_ok` dan `j_ok` ditambah;
    - G4-fix-u tidak lagi ditolak untuk ADR 0003, sedangkan G4-fix-h dan G4-fix-j tetap ditolak (cek eksplisit baru);
    - himpunan pengecualian `!` G4-fix-u = pola S26 kecuali `docs/stubs.md` dan ADR 0003, ditambah dokumen kendali ORCH;
    - hunk lajur di path S26 berjumlah 4;
    - cek baru: delapan baris hunk K-M5-84/K-M5-86 bercatatan hunk;
    - jumlah baris per tahap disesuaikan.
  - Hasil: **865 lulus, 0 gagal**. Uji negatif (skrip baru terhadap tabel HEAD `88f14d2`): 860 lulus, 5 gagal (ADR 0003
    G4-fix-u, himpunan `!`, hunk path S26, hunk K-M5-84/86, jumlah baris).
  - Kedua berkas dipasang dengan `mv` atomik di bawah `flock` (`target/locks/{commit-own-test.sh,owners.tsv}.lock`).
- [x] **3. Kesehatan:**
  - `scripts/commit-own-test.sh`: 865 lulus, 0 gagal (butir 2).
  - `scripts/check-m5-docs.sh` (mode draf): LULUS, 0 peringatan.
  - `git diff --check` bersih. `docs/stubs.md` dan `docs/deviations.md` tidak berubah, jadi `stub_registry` tidak
    dijalankan.
  - Tidak ada perintah berat (tanpa cargo, `make check`, atau `ci.sh`).
  - Tidak memakai oracle, OE, DB, port, Redis, atau slot `res-lock`.
  - Sisa tahap ini: direktori kerja run negatif `/tmp/commit-own-test.TofSz3` (4,2 MB; skrip uji sengaja
    membiarkannya bila ada yang gagal). Tidak dihapus, karena `rm -rf` di luar working tree termasuk pola yang ditolak
    aturan mode auto; dicatat sebagai tindakan manual user bersama sisa verifikator (K-M5-89 d). Run positif memakai
    `TMPDIR` di scratch dan menghapus direktori kerjanya sendiri. Scratch tahap ini `m5-orch-catat-verif` (±200 KB,
    tanpa biner atau rahasia).

**Catatan untuk tahap berikutnya.**

- **G4-fix-u** (aktif karena K-M5-84): satu prapemeriksaan tulisan sampingan simpan User sebelum titik commit pertama
  (empat titik, dua jalur endpoint). Ikuti koreksi skeptis VP-2 butir (4): pakai field ber-track seperti `bio`, karena
  fixture sudah `logout_all_sessions=1`. Lalu hunk ADR 0003 "Perluasan K-M5-70" dan klaim S-DOC-08, serta baris sapuan
  `handoff-g4fixu.md`. Repro ada di review-g4 bagian 6.3-6.4.
- **G4-fix-j**: K-M5-82 d ditambah K-M5-85 (VW-1 regresi, VW-2, VW-3), K-M5-86 (VW-4; periksa radius Property
  Setter), dan K-M5-87 (VW-5; pilih tiru atau fail-closed menurut perkiraan waktu).
- **G4-fix-h**: K-M5-82 b dan c ditambah K-M5-88 (VW-6).
- **G4 (gladi ulang ke-2)**: butir periksa B8 review-g4 bagian 4.4 diperluas dengan VP-1, VP-2, dan VP-SK-1.
- **S26b**: catatan laporan K-M5-89 (b); `CLAUDE.md` K-M5-1..89; pemeriksaan akhir ADR 0003 sesudah hunk G4-fix-u.
- **User**: tindakan manual pembersihan K-M5-89 (d), ditambah `/tmp/commit-own-test.TofSz3`.
