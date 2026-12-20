# M5: laporan penutupan

Status dokumen: final

Tanggal: 20 Desember 2026 (draf S26a, final S26b). Penulis: S26a (draf, paralel dengan lajur G4-fix gelombang 5) dan S26b (bench
resmi, tiga run CI, biaya akhir, commit stempel, laporan final), menurut M5-D23 dan K-M5-79
([decisions.md](decisions.md)). Upstream: frappe v16.63.1. Rentang commit M5: `git log 9f123c9..HEAD` (commit stempel
M4 `9f123c9`; rencana M5 revisi 1 diterima K-M5-1). Kerangka mengikuti [docs/m4/report.md](../m4/report.md) dan
[plan.md](plan.md) bagian 11 butir 1-9. Isian yang hanya bisa diisi S26b ditandai "diisi S26b" dengan kategori `bench`,
`gelombang5`, atau `stempel` di dalam kurung kurawal ganda; baris `Status dokumen` di atas menentukan mode
`scripts/check-m5-docs.sh` (draf, pra-stempel, final). Path upstream ditulis dengan awalan `frappe/`. Data diambil dari
`docs/m5/handoff-wave1.md` sampai `handoff-wave4.md`, `docs/m5/review-g0.md` sampai `review-g4.md`,
[handoff-keputusan.md](handoff-keputusan.md), `scripts/report/ci-stats.py`, `scripts/report/loc.py`, dan
`target/ci/history.tsv`. Transkrip tidak disalin; yang masuk hanya angka agregat, label, dan ID workflow.

## 1. Ringkasan dan rekomendasi

M5 ("kustomisasi dan kolaborasi", `SPEC.md:552-562`) dikerjakan dalam lima gelombang dengan empat gerbang integrasi,
13-20 Desember 2026 (draf S26a ditulis sebelum gladi ulang G4; bagian bertanda S26b diisi sesudah tiga run penutupan): tahap rencana S1-S26 (ditambah S3b; S26
dipecah a/b), lajur perbaikan review G1-fix, G1-fix-b, G2-fix, G2-fix-b, G2-fix-c, G3-fix-u, G3-fix-j, G3-fix-h, dan
gelombang 5 (G4-fix-h, G4-fix-u, G4-fix-j, S26a, gladi ulang G4, S26b). Commit per tahap: `git log 9f123c9..HEAD`
dengan tag tahap di judul.

- **Tiga run penutupan LULUS** (M5-D23 a): `KARAT_MILESTONE=M5 scripts/ci.sh full` (gerbang bawaan M5) tiga kali
  berturut-turut untuk HEAD kode akhir `98db3a4`: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`; acceptance 1-5 `ok` di ketiganya (bagian 13).
- **Acceptance 1 (Custom Field lewat Customize Form)**: spec `desk-customize` dan `desk-custom-field` lulus di kedua
  target pada gladi G4 W7b (`20261219T163102Z`, baris `acceptance:1` oracle dan Karat `ok`), di spec `@M5` Karat dua
  proses 57/57 (G4), dan di OE S16.
- **Acceptance 2 (user dan role lewat Desk, izin langsung berlaku)**: spec `desk-user-role`, `desk-my-settings`, uji
  dua AppState `perm_two_appstate`; lulus menurut tafsir U8 d (grant dan revoke terlihat di proses lain ≤ 2 detik),
  menunggu putusan final user.
- **Acceptance 3 (dua proses scheduler, tepat sekali per jadwal)**: uji `scheduler_two_procs` lulus tiga kali
  berturut-turut di jendela G4 (I0 9,7/9,5/9,7 dtk) dan di gladi W7 dan W7b (13 slot grid dieksekusi, enqueue 15 =
  Scheduled Job Log 15); lulus menurut tafsir U8 b, menunggu user.
- **Acceptance 4 (Comment, assignment, tag di timeline)**: spec `desk-timeline` dan `desk-timeline-two` lulus di kedua
  target; tag diuji di sidebar form dan list view menurut E-22 (U8 a), karena upstream tidak pernah menaruh tag di
  timeline.
- **Acceptance 5 (backup dua arah)**: `scripts/acceptance5.sh` lulus dua kali mandiri (209 dan 210 dtk) dan di tahap
  `backup-rt` W7 dan W7b (274 dtk, dua arah, 344 tabel, negatif 3x2); lulus menurut tafsir U8 c (restore ke oracle =
  container sekali pakai dari image oracle terpatok), menunggu user.
- **Gerbang 4 PARTIAL** (`f351af9`, K-M5-66): gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` W7b 2.693 dtk (44,9
  menit, di dalam anggaran 55 menit K-M5-60) GAGAL di oracle vs Karat oleh tiga temuan di luar acceptance: G4-A
  (dbdiff penuh segmen skenario ber-DEV), G4-B (`boot.telemetry_site_age` lewat tengah malam), G4-C (`self_settings`
  sekali). Perbaikannya dikerjakan gelombang 5 (G4-fix-h K-M5-73/74, bagian 7.2); status gladi ulang:
  gladi ulang pertama (K-M5-67, handoff-wave4 bagian 13) PARTIAL: R1 `20261219T235716Z` lulus 2.713 dtk tetapi untuk `bd652b4` sebelum dua perbaikan integrasi, R2 `20261220T004710Z` GAGAL (ras tick scheduler oracle, `7b7fdac`), R3 `20261220T015018Z` GAGAL (G4-C berulang; `backup-rt` macet 45 menit). Sesudah gelombang 5b (G4-fix-h K-M5-82 b/c dan K-M5-88, G4-fix-u K-M5-84, G4-fix-j K-M5-82 d dan K-M5-85..87; verifikasi adversarial K-M5-83) **gladi ulang ke-2 LULUS** dengan satu run: `20261220T070046Z` 2.915 dtk (48,6 menit) untuk HEAD `45f6c0f` (kode `e5b9377`), dbdiff penuh 105/105, tepat tiga isolasi opt-in, pembersih cache oracle dan penjaga tengah malam `ok`, G4-C tidak muncul (handoff-wave4 bagian 14).
- **Kecepatan**: sampai workflow gelombang 4 dan review G4 (`wf_d6bd5f78-f07`, selesai 20 Des 01.58) jam aktif ±51,9
  (±9,1 H; H = 5,7 jam), agen-jam ±124,7, 201 entri agen di enam workflow. Angka akhir sampai titik potong commit
  stempel 2026-12-20T11:52:01Z: jam aktif **68,39** (**12,00 H**), agen-jam 146,30, 218 entri agen (140 dengan hasil) di delapan workflow; 3,00-4,00x revisi Gate 1 (3-4 H), 1,15-1,62x plan bagian 8 terkalibrasi (7,4-10,4 H), 0,98-1,10x proyeksi G4 (10,9-12,3 H); bagian 3.
- **Biaya**: sementara G1 $618 setara API (titik potong 14 Des 11.21 UTC); akhir sampai titik potong 2026-12-20T11:52:01Z:
  **$2.641** setara API untuk M5 (workflow $2.530, orchestrator $84,09, kompaksi $26,33), M0-M5 bersama Gate 2 $6.654; per gelombang di bagian 4; perkiraan ekor ±$5-10 (`ci.sh rust` commit stempel, pembersihan, laporan akhir S26b).
- **Ukuran**: tidak ada tahap > 3x batas atas perkiraan produksinya; kumulatif M5 sampai gelombang 4 1,36x batas atas
  plan (kalibrasi M4 1,37x); di atas 2x hanya S1 (2,0x) dan S23 menurut hitungan S23 sendiri (2,4x; `loc.py` 1,76x
  kotor), dilaporkan ke user sebagai informasi (K-M5-62).
- **Waktu CI** gerbang M5: anggaran 55 menit (K-M5-60, ADR 0009 opsi C); gladi W7b 44,9 menit, gladi ulang ke-2
  48,6 menit; tiga run penutupan `20261220T092501Z` 2.873 dtk (47,9 menit); `20261220T101419Z` 2.829 dtk (47,1 menit); `20261220T110252Z` 2.837 dtk (47,3 menit); terlama 47,9 menit, sisa 427 dtk (bagian 8).
- **NFR-2**: bench resmi S26b `s26-20261220T083204Z` (git `68f9440`, bagian 5): throughput list baca-saja **lulus**
  (T1 c = 8 5,86x, T2/T4/T5/T12 5,55-6,16x terhadap kriteria 3x); T3 1,70x dan T6 1,54x memenuhi E-20 (margin T6
  tipis, 2,7 %, struktural sejak G3); p99 getdoc **lulus** di semua titik (T7 c = 1 9,76 vs 18,84 ms, T11 c = 1 10,12
  vs 22,27 ms); memori **lulus** (idle 95,1 MB, M5a 18,8, M5b 19,8, M5c 25,5, M5d 129,0 MB dengan siklus sah 50/50).

### Rekomendasi

**Lanjut ke M6**, dengan empat keputusan user sebelum M6 dimulai: tafsir acceptance U8 b-d (acceptance 2, 3, 5), E-22 (acceptance 4), Q1 (Runtime Server Script, lingkup M6), dan perkiraan M6 (rasio M5 terhadap revisi Gate 1 3,00-4,00x; proyeksi M6 10,5-24,0 H (faktor 2,11-4,00x atas revisi Gate 1 5-6 H), ujung atasnya melewati kriteria berhenti yang diusulkan). Dasar: tiga run penutupan lulus berturut-turut untuk HEAD kode akhir `98db3a4` dengan acceptance 1-5 `ok` di setiap run, NFR-2 M5 lulus menurut E-20 (margin T6 2,7 %), registri bersih (0 baris ber-"Dihapus di" <= M5, 0 pelanggaran aturan 7b), dan semua temuan review G4 serta verifikasi adversarial gelombang 5 tertutup atau dirutekan ke M6/M7 ([gaps.md](gaps.md)). Kriteria ditulis eksplisit (plan bagian 11 butir 9):

| Kriteria | Keadaan akhir | Penilaian |
| --- | --- | --- |
| Acceptance 1-5 lulus di CI: tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` berturut-turut untuk HEAD kode akhir (M5-D23 a) | Baris acceptance 1-5 `ok` di gladi W7 dan W7b; run gagal oleh G4-A/B/C di luar acceptance. Tiga run penutupan untuk `98db3a4`: `20261220T092501Z` 2.873 dtk (47,9 menit); `20261220T101419Z` 2.829 dtk (47,1 menit); `20261220T110252Z` 2.837 dtk (47,3 menit), semuanya `total ok`, acceptance 1-5 `ok` | Terpenuhi |
| Rasio realisasi terhadap perkiraan (plan bagian 8) | Akhir: 12,00 H terhadap plan 7,4-10,4 H (1,15-1,62x) dan revisi Gate 1 3-4 H (3,00-4,00x); baris produksi 1,36x batas atas plan (gelombang 1-4) | Di dalam perkiraan plan bagian 8 (1,15-1,62x) dan proyeksi G4 (0,98-1,10x); terhadap revisi Gate 1 3,00-4,00x, yaitu di atas 3x batas bawahnya (9 H) dan setara dengan 3x batas atasnya (12 H). Ini diantisipasi plan bagian 8 dan dilaporkan ke user lewat U3 di G2; ambang 3x tidak terlampaui di tingkat tahap/FR (baris berikut) |
| Ambang 3x (CLAUDE.md) di tingkat FR/tahap dan milestone | Tahap terbesar terhadap batas atas: S1 2,0x, S6 2,08x dengan harness, S14 1,82x, S3b 1,76x, S23 1,76x (`loc.py`; 2,4x hitungan S23) | Tidak terlampaui di tingkat tahap; milestone: lihat baris sebelumnya |
| Putusan NFR-2 M5 | Bench resmi `s26-20261220T083204Z`: list baca-saja 5,55-6,16x (T1 c = 8, T2, T4, T5, T12), T1 c = 32 11,04x, T10 15,99x; T3 1,70x dan T6 1,54x dengan p99 di bawah oracle (E-20); p99 getdoc T7-T9, T11 di bawah oracle; memori idle 95,1 MB, M5a-M5d 18,8-129,0 MB, M5d sah (`m5d_cycles` 50, `m5d_non2xx` 0) | Lulus menurut E-20; satu risiko: margin T6 2,7 % di atas 1,5x (struktural, `COMMIT`/fsync; S18b 1,52x, G3 1,54x), bukan penghalang M6 |
| Proyeksi M6-M7 | Bagian 3.4: M6 10,5-24,0 H (faktor 2,11-4,00x atas revisi Gate 1 5-6 H) | Ujung atas proyeksi melewati 3x revisi Gate 1 M6 (15-18 H), yaitu kriteria berhenti yang diusulkan; keputusan lanjut dan perkiraan M6 ada di user (bagian 11). Ujung bawah (faktor M4) di bawah ambang |

**Kriteria berhenti** yang diusulkan: tiga run penutupan tidak bisa dibuat lulus tanpa melonggarkan suite; atau user
menolak tafsir U8 b-d sehingga acceptance 2/3/5 butuh pekerjaan ulang di atas ±1 H; atau proyeksi M6 melewati 3x revisi
Gate 1 (5-6 H) sebelum M6 dimulai.

## 2. Acceptance M5 dan DoD

Pemetaan acceptance ke bukti CI ada di `scripts/ci-acceptance-map.tsv` (S3): acceptance ber-spec wajib punya baris
`ok oracle` dan `ok karat` bergerbang, acceptance ber-log wajib punya baris uji (`check-m5-docs.sh` mode final, G4A-5).

| No | Acceptance (`SPEC.md:556-562`) | Bukti CI | Gladi W7b `20261219T163102Z` |
| --- | --- | --- | --- |
| 1 | Admin menambah Custom Field lewat Customize Form; field muncul di form dan nilainya tersimpan | spec `desk-customize.spec.ts` (S16, a-e, dua proses), `desk-custom-field.spec.ts` (S24) | oracle ok p50 16 ms; Karat ok p50 104 ms |
| 2 | Admin membuat user dan role lewat Desk; permission langsung berlaku | spec `desk-user-role.spec.ts` (S18, `eventually` 2 detik), `desk-my-settings.spec.ts` (K-G2-8); uji `perm_two_appstate` | oracle ok p50 30 ms maks 74 ms; Karat ok p50 20 ms maks 80 ms |
| 3 | Dua proses scheduler: job terjadwal jalan tepat sekali per jadwal | uji `crates/karat-cli/tests/scheduler_two_procs.rs` (I0-I4, slot I2), spec `desk-jobs-scheduler.spec.ts` (S24) | I0 pengalihan 9,5 dtk, 13 slot dieksekusi, 0 digabung, enqueue 15 = SJL 15; spec oracle ok (2 test dilewati oleh rancangan, plan 5.2), Karat ok |
| 4 | Comment, assignment, dan tag muncul di timeline (E-22: tag di sidebar dan list view) | spec `desk-timeline.spec.ts` (S19, a-e), `desk-timeline-two.spec.ts` (dua proses) | oracle ok p50 129 ms maks 665 ms; Karat ok p50 105 ms maks 274 ms |
| 5 | Backup oracle bisa di-restore ke Karat dan sebaliknya | `scripts/acceptance5.sh` (S22), tahap `backup-rt` | ok 274 dtk, dua arah, 344 tabel, negatif 3x2 |

### Status acceptance M5

| No | Status | Catatan |
| --- | --- | --- |
| 1 | lulus (baris acceptance di gladi W7 dan W7b; spec `@M5` Karat dua proses 57/57 di G4; tiga run penutupan: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`) | Tidak bergantung tafsir |
| 2 | lulus menurut tafsir U8 b–d, menunggu user (tafsir d: grant dan revoke terlihat di proses Karat lain ≤ 2 detik tanpa login ulang, benar di request pertama untuk cache Redis; gladi W7 dan W7b; tiga run penutupan: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`) | Revoke lintas proses di bawah beban diperbaiki G2-fix (G2D-1, DEV-55) |
| 3 | lulus menurut tafsir U8 b–d, menunggu user (tafsir b: per Scheduled Job Type dan slot paling banyak satu enqueue dan satu Scheduled Job Log, slot gabungan seperti upstream; tiga kali di jendela G4 dan dua kali di gladi; tiga run penutupan: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`) | Pengulangan at-least-once (DEV-47) diuji terpisah sebagai FR-JOB-2 |
| 4 | lulus dengan E-22 (comment dan assignment di timeline form, tag di sidebar form dan list view; U8 a; tiga run penutupan: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`) | E-22 usulan, menunggu putusan final user |
| 5 | lulus menurut tafsir U8 b–d, menunggu user (tafsir c: restore ke oracle = `bench restore` di container sekali pakai dari image oracle terpatok, `encryption_key` sama sebagai prasyarat; tiga run penutupan: `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`) | Dua run mandiri G4 dan tahap `backup-rt` gladi |

DoD milestone (CLAUDE.md):

- [x] Semua acceptance lulus di CI (tiga run penutupan, `target/ci/history.tsv`): `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z` untuk `98db3a4`, acceptance 1-5 `ok` (1, 2, 4 `ok oracle` dan `ok karat` bergerbang; 3 dan 5 baris uji). `ci.sh rust` untuk
  commit stempel dijalankan sesudah commit itu (bagian 13).
- [x] `docs/stubs.md`, `docs/deviations.md`, `docs/upstream-map.md` mutakhir untuk HEAD draf (gelombang 5 G4-fix-u dan
  G4-fix-h digabung S26a; G4-fix-j dan bagian gelombang 5b ketiga lajur digabung S26b: teks S-WWW-13, S-DESK-09, S-DOC-20, dan DEV-57 diperbarui lajurnya tanpa baris stub atau DEV baru, `docs/upstream-map.md` baris "Perbaikan review G4 (G4-fix-j M5, gelombang 5 dan 5b)" baru dan baris G4-fix-u/G4-fix-h dilengkapi gelombang 5b).
- [x] `CHANGELOG.md` bagian M5 (draf S26a, final S26b).
- [x] Tidak ada `TODO` tanpa nomor issue: dijaga uji `todo_registry` di tahap `rust`; tahap `rust` ketiga run
  penutupan `ok` (392/378/380 dtk).
- [x] Laporan singkat: dokumen ini (final S26b).

## 3. Kecepatan aktual

Metode sama dengan M4 (plan bagian 11 butir 1): jam aktif = gabungan interval [timestamp pertama, terakhir] per agen
di transkrip workflow; agen-jam = jumlah durasi agen; H = 5,7 jam. Angka per workflow dihitung ORCH dan agen `catat`
dengan skrip yang sama ([handoff-keputusan.md](handoff-keputusan.md) bagian 1); S26b menghitung ulang semuanya sampai
titik potong commit stempel.

### 3.1 Per milestone

| Milestone | Kalender | Workflow | Agen | Jam aktif | Agen-jam | H | Commit | Produksi (akhir) | Uji (akhir) | Skenario | Spec E2E |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| M4 (laporan M4) | 11 Des 09.32 - 13 Des 15.26 WIB | 7 | 118 | 36,13 | 68,98 | 6,34 | 377 | 114.719 | 58.297 | 540 | 14 |
| M5 sampai gelombang 4 dan review G4 | 13 Des 16.03 - 20 Des 01.58 WIB | 6 | 201 | ±51,9 | ±124,7 | ±9,1 | - | - | - | - | - |
| M5 HEAD draf `bb2830f` (ukuran saja) | - | - | - | - | - | - | 627 (`9f123c9..`) | 171.245 (harness 22.583) | 97.531 | 682 | 24 |
| M5 sampai titik potong commit stempel | 13 Des 16.03 - 20 Des 18.52 WIB | 8 | 218 (140) | 68,39 | 146,30 | 12,00 | 680 (`9f123c9..` commit stempel) | 173.001 (harness 22.671) | 99.786 | 684 | 24 |

Keluaran M5 sampai HEAD draf (`python3 -I scripts/report/loc.py snapshot`, produksi = baris sebelum `#[cfg(test)]`
pertama di `src/`, termasuk harness): produksi +56.526 (harness +5.941), uji +39.234, uji Rust 1.420 -> 2.052,
skenario +142 (auth +1, desk +11, read +44, write +84, www +2), spec E2E +10.

### 3.2 Per gelombang

| Workflow | Isi | Agen (hasil) | Jam aktif | Agen-jam | Hasil |
| --- | --- | --- | --- | --- | --- |
| `wf_ce175b7a-ff8` | Riset delapan area, kritik, rencana, review tiga lensa, revisi (tanpa `catat Gate 2`) | 28 (14) | 3,25 | 8,45 | Rencana revisi 1 (K-M5-1) |
| `wf_85420bf3-f50` | Bootstrap ORCH A/B, review pembuka, gelombang 1 (S1-S8) | 16 (15) | 3,76 | 12,96 | Gelombang 1 |
| `wf_af18f0f5-f41` | ORCH pasca-gelombang 1, penutupan gelombang 1, Gerbang 1, review G1 | 21 (20) | 4,67 | 7,88 | G1 `20261214T112128Z` (2.222 dtk, gerbang M4) |
| `wf_fdc86ea9-766` | Gelombang 2 (S3b, S9-S15, G1-fix, G1-fix-b), Gerbang 2, review G2 | 55 (26) | 10,31 | 38,10 | G2 `20261215T130939Z` (2.138 dtk, gerbang M4) |
| `wf_a27a395f-ba5` | Gelombang 3 (S16-S21, G2-fix, G2-fix-b, G2-fix-c), Gerbang 3, review G3 | 51 (26) | ±14,2 | ±33,3 | G3 `20261218T182316Z` (3.100 dtk, gerbang M4) |
| `wf_d6bd5f78-f07` | Gelombang 4 (S22-S25, G3-fix-u/j/h), Gerbang 4, review G4 | 30 (23) | ±15,7 | ±24,1 | G4 PARTIAL, gladi W7b `20261219T163102Z` GAGAL (2.693 dtk, gerbang M5) |
| `wf_abcae2f0-6ad` | ORCH pasca-G4, gelombang 5a (G4-fix-h/u/j, S26a), gladi ulang G4 | 6 (6) | 7,86 | 10,75 | Gelombang 5a; gladi ulang G4 PARTIAL (R1 `20261219T235716Z` lulus untuk `bd652b4`, R2/R3 GAGAL; K-M5-82) |
| `wf_16c9fdbc-076` | ORCH pasca-gladi, verifikasi adversarial P/W (K-M5-83), gelombang 5b, gladi ulang ke-2, S26b | 11 (10) | 8,69 | 10,95 | Gladi ulang ke-2 LULUS `20261220T070046Z`; tiga run penutupan `20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z` LULUS untuk `98db3a4`; bench resmi `s26-20261220T083204Z` |

Jeda tanpa agen tidak dihitung (±5,6 jam di `wf_ce175b7a-ff8`, ±6,1 jam di `wf_af18f0f5-f41`, ±15,9 jam di
`wf_fdc86ea9-766`, ±63,2 jam di `wf_a27a395f-ba5`, ±6,2 jam di `wf_d6bd5f78-f07`). Angka 3.1 dan 3.2 dihitung S26b
ulang dari transkrip dengan aturan handoff-keputusan bagian 1 (pesan assistant pertama dan terakhir per transkrip)
sampai titik potong 2026-12-20T11:52:01Z; `cost.py` memakai baris pertama transkrip, sehingga jam aktifnya untuk
workflow ber-agen lanjutan lebih besar (bagian 4). Kejadian yang memperlambat (oomd membunuh agen, batas pemakaian, reboot host, swap) dicatat di
handoff-keputusan bagian 4.

### 3.3 Per tahap terhadap perkiraan plan bagian 8

Rasio = baris produksi bertambah terhadap batas atas tabel plan bagian 8 (`loc.py stages` per gelombang, ditambah
`git diff --numstat` untuk skrip; rincian per tahap di handoff gelombang bagian 7).

| Gelombang | Produksi nyata | Batas atas plan | Rasio | Tahap > 1,5x |
| --- | --- | --- | --- | --- |
| 1 (S1-S8) | ±14,4 ribu | 10.650 | 1,35x | S1 2,0x, S3 1,86x (harness), S6 1,75x (2,08x dengan harness) |
| 2 (S3b, S9-S15) | 18.111 | 14.050 | 1,29x | S3b 1,76x (harness), S13 1,70x, S14 1,82x |
| 3 (S16-S21) | 18.307 | 13.200 | 1,39x | S17 1,66x, S19 1,63x kotor, S20 1,55x |
| 4 (S22-S25) | 9.454 | 6.450 | 1,47x | S23 1,76x kotor (2,4x hitungan S23, K-M5-62), S24 1,65x (skrip) |
| Kumulatif gelombang 1-4 | ±60,3 ribu | 44.350 | **1,36x** | tidak ada tahap > 3x |
| 5 (G4-fix-h/u/j, S26) | G4-fix-j +1.892/-475 (uji +794/-55), G4-fix-u +771/-69 (uji DB di `tests/`), G4-fix-h harness +463/-41 (uji +528/-10) dan skrip +1.137/-84, gladi ulang G4 harness +89/-1; S26 hanya skrip dan dokumen (S26a skrip +201/-20, S26b +154/-173) | tanpa baris plan (perbaikan review G4, K-M5-79) | - | tidak ada (perbaikan, bukan tahap rencana) |

Perbaikan gerbang dan review (G1-fix* sampai G3-fix-*, ORCH) ±4,6 ribu baris di luar hitungan rasio. Tidak ada FR atau
tahap yang melewati 3x; tahap di atas 2x dibahas ORCH (S1, S6) atau dilaporkan ke user (S23, K-M5-62).

### 3.4 Perbandingan perkiraan dan proyeksi M6-M7

| Perkiraan M5 | Angka | Realisasi sampai gelombang 4 | Rasio |
| --- | --- | --- | --- |
| Revisi Gate 1 | 3-4 H | ±9,1 H | 2,3-3,0x |
| Proyeksi laporan M4 (faktor 1,70-2,54x) | 5,1-10,1 H | ±9,1 H | 0,90-1,78x |
| Plan bagian 8 mentah | 5,3-7,4 H (produksi ±31-43 ribu) | ±9,1 H; +56,5 ribu (snapshot) | 1,23-1,72x waktu |
| Plan bagian 8 terkoreksi | 6,9-9,6 H | ±9,1 H | 0,95-1,32x |
| Plan bagian 8 total terkalibrasi M4 (+0,5-0,8 H jendela/CI) | 7,4-10,4 H | ±9,1 H | 0,88-1,23x |
| Proyeksi gerbang G4 (handoff-wave4 bagian 7) | ±10,9-12,3 H | - | - |

Angka akhir sampai titik potong 2026-12-20T11:52:01Z (218 entri agen, 140 dengan hasil, delapan workflow): jam aktif 68,39 (12,00 H), agen-jam 146,30. Rasio: revisi Gate 1 3-4 H 3,00-4,00x; proyeksi laporan M4 5,1-10,1 H 1,19-2,35x; plan bagian 8 mentah 5,3-7,4 H 1,62-2,26x; terkoreksi 6,9-9,6 H 1,25-1,74x; total terkalibrasi M4 7,4-10,4 H 1,15-1,62x; proyeksi gerbang G4 10,9-12,3 H 0,98-1,10x. Gelombang 5 (G4-fix, gladi ulang, verifikasi, gelombang 5b, S26b) menambah ±16,6 jam aktif di atas gelombang 1-4.

Proyeksi M6-M7 dari rasio realisasi terhadap revisi Gate 1 (M3 1,7-2,1x, M4 2,11-2,54x, M5 3,00-4,00x) dan biaya ±$39 per jam aktif (M5: $2.641 / 68,39):

| Milestone | Revisi Gate 1 | Proyeksi | Jam aktif | Biaya setara API |
| --- | --- | --- | --- | --- |
| M6 Mandiri tanpa oracle | 5-6 H | 10,5-24,0 H (faktor 2,11-4,00x) | ±60-137 | ±$2.300-5.300 |
| M7 Hardening | berkelanjutan | per butir (daftar M7 di review G1-G4, gaps.md C-M5-1/C-M5-2) | - | - |

Catatan: M6 memuat port controller dan `after_install` inti (`new-site` tanpa oracle) tanpa pembanding laju, jadi ujung atas lebih mungkin; faktor M5 memuat biaya gerbang dan gladi berulang (gelombang 5) yang sebagian bisa dihindari bila gladi resik dijalankan lebih awal. Usulan: perkiraan M6 di plan M6 dikalibrasi dengan rasio plan M5 (1,15-1,62x terhadap plan bagian 8 terkalibrasi), bukan hanya revisi Gate 1.

## 4. Biaya

Alat: `scripts/report/cost.py` (algoritma `docs/m4/bench.md` 7.7), harga dibaca ulang dari skill `claude-api` saat
laporan (berkas `--prices` bertanggal). Biaya sementara G1 (`--focus M5`, harga `scripts/report/prices-20261103.json`,
titik potong 14 Des 11.21 UTC): M5 3 workflow, 53 agen, 6.583 panggilan, jam aktif 10,20, agen-jam 26,13, **$618**
setara API (cache read 62%, output 20%, cache write 18%); perencanaan `wf_ce175b7a-ff8` $236, gelombang 1
`wf_85420bf3-f50` $294. Gerbang 2-4 tidak mencatat biaya sementara.

Biaya akhir per milestone (M0-M5) dan per gelombang M5 sampai titik potong commit stempel, termasuk sesi orchestrator,
kompaksi, dan subagen lepas (label "konteks panggilan terakhir, bukan konsumsi" untuk angka token subagen
orchestrator):

Titik potong 2026-12-20T11:52:01Z (= tanggal author dan committer commit stempel). Perintah: `python3 -I scripts/report/cost.py --prices scripts/report/prices-20261103.json --session-jsonl <sesi orchestrator> --workflows docs/m5/workflows.tsv --orch-first M0-M3 --orch-period 2026-12-11T02:32:00Z=M4 --orch-period 2026-12-13T08:26:31Z=Gate2 --orch-period 2026-12-13T09:03:52Z=M5 --focus M5 --cutoff 2026-12-20T11:52:01Z` (periode orchestrator dari handoff-keputusan bagian 3). Harga: berkas `prices-20261103.json`; orchestrator membaca ulang skill `claude-api` 20 Des 2026, tabel harganya masih bertanggal cache 2026-11-03 dan sama dengan berkas ini untuk semua model yang dipakai M5 (termasuk cache write 1,25x/2x dan cache read Opus 5.5 0,05x), jadi tidak ada berkas harga baru. Semua panggilan M5 bermodel `claude-opus-5-5`, tanpa fast mode. Perkiraan sebelum stempel (titik potong 2026-12-20T09:17:43Z): M5 $2.609, semua $6.622.

| Label | Workflow | Orchestrator | Kompaksi | Subagen lepas | Total |
| --- | --- | --- | --- | --- | --- |
| M0 | $26,93 | $0,00 | $0,00 | $0,00 | $26,93 |
| M1 | $303 | $0,00 | $0,00 | $0,00 | $303 |
| M2 | $635 | $0,00 | $0,00 | $0,00 | $635 |
| M3 | $1.265 | $0,00 | $0,00 | $0,00 | $1.265 |
| Sesi orchestrator, kompaksi, dan subagen lepas M0-M3 (tidak dibagi per milestone) | $0,00 | $84,67 | $4,51 | $21,06 | $110 |
| M4 | $1.594 | $39,67 | $13,24 | $0,00 | $1.647 |
| Gate 2 (pencatatan dan penyajian, bukan milestone) | $21,65 | $5,11 | $0,00 | $0,00 | $26,75 |
| **M5** | $2.530 | $84,09 | $26,33 | $0,00 | $2.641 |
| **Semua** | | | | | **$6.654** |

M5: 8 workflow, 218 entri agen, 30.484 panggilan API agen, 31.438 tool call; orchestrator 530 panggilan, kompaksi 76 panggilan. Komposisi biaya M5: cache read $1.421 (54 %), cache write 5 menit $640 (24 %), output $533 (20 %), cache write 1 jam $45,85 (2 %), input $1,06. Terhadap perkiraan: proyeksi laporan M4 untuk M5 ±$1.300-2.600, realisasi $2.641 (1,02-2,03x); M4 $1.647.

Per gelombang (workflow) M5. Jam aktif dan agen-jam dengan aturan bagian 3 (`cost.py` menghitung jam aktif dari baris pertama transkrip: M5 131,81 jam, agen-jam 1.520,14, digelembungkan lampiran warisan agen lanjutan `wf_a27a395f-ba5`). Kolom terakhir adalah token konteks panggilan terakhir subagen orchestrator per workflow (gaya orchestrator), **bukan konsumsi** dan tidak masuk biaya:

| Workflow | Isi | Agen (hasil) | Panggilan | Jam aktif | Agen-jam | Biaya agen | Biaya orchestrator | Konteks panggilan terakhir (bukan konsumsi) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `wf_ce175b7a-ff8` | Perencanaan (tanpa `catat Gate 2`) | 28 (14) | 2.597 | 3,24 | 8,43 | $236 | $11,96 | 8,16 jt |
| `wf_85420bf3-f50` | Bootstrap, gelombang 1 | 16 (15) | 2.819 | 3,76 | 12,95 | $294 | $3,07 | 6,79 jt |
| `wf_af18f0f5-f41` | Penutupan gelombang 1, Gerbang 1, review G1 | 21 (20) | 2.125 | 4,66 | 7,86 | $156 | $7,15 | 5,27 jt |
| `wf_fdc86ea9-766` | Gelombang 2, Gerbang 2, review G2 | 55 (26) | 6.978 | 10,29 | 38,03 | $600 | $9,90 | 14,70 jt |
| `wf_a27a395f-ba5` | Gelombang 3, Gerbang 3, review G3 | 51 (26) | 7.473 | 14,18 | 33,26 | $533 | $33,43 | 10,07 jt |
| `wf_d6bd5f78-f07` | Gelombang 4, Gerbang 4, review G4 | 30 (23) | 4.791 | 15,71 | 24,07 | $371 | $13,84 | 6,22 jt |
| `wf_abcae2f0-6ad` | Gelombang 5a, gladi ulang G4 | 6 (6) | 1.870 | 7,86 | 10,75 | $163 | $4,34 | 1,50 jt |
| `wf_16c9fdbc-076` | Verifikasi, gelombang 5b, gladi ulang ke-2, S26b | 11 (10) | 1.831 | 8,69 | 10,95 | $178 | $0,38 | 2,82 jt |

Perkiraan ekor sesudah titik potong: `ci.sh rust` untuk commit stempel (±10 menit mesin, tanpa panggilan model selama menunggu), pembersihan, dan laporan akhir S26b, ±$5-10.

## 5. Performa (NFR-2)

Protokol `scripts/bench.sh` (T1-T10, T11 getdoc ber-Meta kustom, T12 list ber-Custom Field, memori M1-M4 dan M5a-M5d;
kriteria E-20; S25, `docs/bench.md` bagian 11). Bench resmi dijalankan S26b di slot tanpa agen lain, dengan stempel,
git rev, dan sha256 binary release; data mentah di `target/bench/<stamp>/`, ringkasan di `docs/bench/<stamp>.tsv`.

Bench resmi: stempel `s26-20261220T083204Z` (data mentah `target/bench/s26-20261220T083204Z/`, ringkasan
[docs/bench/s26-20261220T083204Z.tsv](../bench/s26-20261220T083204Z.tsv)), git
`68f9440074567bf2730cddccc4294f9065204c9b`, binary release sha256
`715f7592a426938234439960d514b226e8cb8935714f638e9896617251f87be8`; topologi a, pool 8, tiga putaran 10 detik,
semua titik di kedua sisi. S26b satu-satunya agen; container `youthful_noyce` tidak ada (K-M5-82 i). Semua titik 0
non-2xx dan 0 error, `karat_5xx` 0, badan oracle dan Karat identik di 12 titik. Rincian dan riwayat: `docs/bench.md`
bagian 11.8.

- Putusan throughput: **lulus untuk list baca-saja** (3x): T1 c = 8 5,86x (4.024,6 vs 686,9 rps), c = 32 11,04x, T2
  6,03x, T4 5,55x, T5 6,16x, T12 (list ber-Custom Field, M5) 6,07x, T10 15,99x. **E-20** (>= 1,5x dengan p99 <
  oracle): T3 1,70x (p99 52,69 vs 123,42 ms), T6 1,54x (p99 31,48 vs 77,74 ms). Margin T6 hanya 2,7 % di atas 1,5x;
  angkanya sama dengan riwayat (S18b 1,52x, G3 1,54x, B12 1,57x) dan terikat `COMMIT`/fsync MariaDB x pool 8
  (`docs/bench.md` bagian 7.1). K-M5-82 i meminta bench ulang bila margin < 10 % untuk bench yang dijalankan saat
  container `youthful_noyce` hidup; container itu tidak ada saat bench ini, jadi run ini sudah bench bersih dan tidak
  diulang (dilaporkan ke orchestrator). T1 c = 1 2,27x dilaporkan sebagai rentang (K-G3-10; B0-S26b 1,01-2,44x).
- Putusan p99 getdoc: **lulus**, p99 Karat di bawah oracle di semua titik: T7 c = 1 9,76 vs 18,84 ms, c = 8 10,51 vs
  55,72 ms; T8 c = 1 9,92 vs 18,95 ms; T9 (`user_limited`) c = 1 11,04 vs 19,57 ms; T11 (getdoc ber-Meta kustom, M5)
  c = 1 10,12 vs 22,27 ms, c = 8 10,83 vs 55,26 ms.
- Putusan memori: **lulus** (< 150 MB per proses): idle 95,1 MB (S18b 103,3 MB); M5a `karat worker` 18,8 MB; M5b
  `karat schedule` 19,8 MB; M5c `karat dev` 25,5 MB; M5d `karat serve` sesudah 50 siklus tambah/hapus Custom Field
  129,0 MB (VmHWM 133,4 MB). Siklus M5d sah: `m5d_cycles` 50 (K-M5-88) dan `m5d_non2xx` 0, 201/201 respons 2xx
  (G4E-6, K-M5-77); jejak RSS mendatar sesudah siklus 30 (134,4 lalu 129,2 dan 129,0 MB). Informasi: M3 145,3 MB, M4
  (251 `getdoctype`) 186,3 MB, seperti S18b.

Prasyarat dari review G4: putusan memori M5d bergantung keabsahan siklus `m5d_non2xx` (`scripts/bench_summary.py:mem_verdict`,
G4E-6, K-M5-77) dan pemanasan P1 tidak menyembunyikan kegagalan sisi Karat (G4E-4).

## 6. Deviasi, errata, dan stub

Angka registri: 66 baris stub (D-4 62, diam 1, D-4+diam 3); 10 pengecualian biaya bernama (aktif, 4 baris lain di tabel ADR 0003 bertanda "baris dihapus" sesudah di-port S23); 56 baris DEV (DEV-1..DEV-58, DEV-26 tidak dipakai, DEV-38 cadangan U6 tidak dipakai).

Gerbang registri M5: 0 baris bertoken <= M5, 0 baris aturan 7b (`KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry`, M5-D19 a).

Angka di atas juga berlaku untuk HEAD kode akhir: G4-fix-j (gelombang 5 dan 5b) dan gladi ulang G4 tidak menambah atau menghapus baris stub maupun DEV (hanya teks S-WWW-13, S-DESK-09, S-DOC-20, DEV-57; G4-fix-u gelombang 5b hanya teks S-DOC-08 dan ADR 0003). Dihitung ulang S26b dengan `check-m5-docs.sh` di tahap `rust` (`20261220T082159Z`: 66 baris, 10 pengecualian aktif, DEV-1..58 56 baris, gerbang M5 0 bertoken <= M5 dan 0 aturan 7b).

**Stub M5** (`docs/stubs.md` `9f123c9` vs HEAD; tidak ada baris yang lahir dan hilang di dalam M5):

- Dihapus 12: S-AUTH-03 (LoginAttemptTracker, S8), S-AUTH-10, S-BOOT-18, S-MISC-04 (S20), S-DOC-15, S-META-09,
  S-QUERY-05, S-WWW-09 (pengecualian biaya bernama yang di-port S23, U3/K-M5-39), S-DOC-18, S-DOC-19, S-HTTP-12,
  S-META-02.
- Baru 11: S-CLI-01 (M6), S-DESK-08 (M7), S-DESK-09 (M7 hardening, sisa sintaks markdown eksotis; tautan inline dan
  gambar di-port G4-fix-j), S-DOC-21 (M6, hapus User, pengecualian biaya bernama disetujui user K-M5-42), S-DOC-22 (M7
  hardening), S-HTTP-24, S-JOB-01, S-JOB-02, S-JOB-03 (M6), S-META-10 (M6), S-WWW-13 (M7 hardening, residu regex
  redirect di luar subset terjemahan, K-M5-68).
- Milestone terkecil di kolom "Dihapus di" untuk 66 baris: M6 30, M7 31, D-12 (saat app di-port) 4, permanen 1.
- Pengecualian biaya bernama (ADR 0003): 10 aktif termasuk S-DOC-21; 4 di-port S23 (S-DOC-15, S-META-09, S-QUERY-05,
  S-WWW-09). Aturan umum D-4 sebelum commit tengah (K-M5-52, diperluas K-M5-70): ADR 0003.

**Deviasi baru M5** (`docs/deviations.md`): DEV-46 (nama bukan str diperlakukan tidak ada, fail-safe U5 K1), DEV-47
(worker at-least-once dengan lease), DEV-48 (Customize Form menulis menuntut write, U5 K3), DEV-49 (`rename_fieldname`
divalidasi, U5 K4), DEV-50 (`get_tagged_docs` tersaring izin, U5 K2), DEV-51 (backup tanpa rahasia di argv, gzip
`flate2`), DEV-52 (`CroniterBadDateError` satu SJT dilewati), DEV-53 (scheduler kedua sebagai cadangan, lease pemimpin
Redis), DEV-54 (request pertama sesudah cache kosong sebagai Guest, ADR 0008), DEV-55 (meta L1 tidak dari read view
lama), DEV-56 (PUT Scheduled Job Type cron tanpa tanggal berikutnya: 500 JSON dan rollback), DEV-57 (`set-config -p`
teks tak terurai: `ValueError` bukan `SyntaxError`, K-M5-76), DEV-58 (`add_comment` lewat `run_doc_method` fail-safe,
U5 K12). Berubah: DEV-14, DEV-29 (menyempit ke callback `after_commit` in-process, M5-D9 a), DEV-37, DEV-45 (diperluas
`get_next`, lipatan huruf identifier diperbaiki G4-fix-u).

**Errata**: E-22 (acceptance 4: tag di sidebar form dan list view, U8 a) usulan, diterapkan ORCH atas delegasi user
(K-M5-1), menunggu putusan final user; E-23 dicadangkan bila user ingin tafsir U8 b-d sebagai errata.

**Putusan keamanan U5** (tiru atau fail-safe): K1-K4 fail-safe (DEV-46, DEV-50, DEV-48, DEV-49), K12 fail-safe (DEV-58);
K5-K11 ditiru dan dicatat (K5 `get_perm_info`/`get_all_roles`, K6 RQ Worker tidak di-port, K7 unduh
`site_config_backup.json` oleh System Manager, K8 `notify_mentions` tanpa cek izin baca penerima, K9 metadata
`get_fields_label` dan kawan-kawan, K10 pembatas login, K11 `get_open_count`); kandidat GHSA di bagian 11.

## 7. Mutu

### 7.1 Review adversarial (M5-D20)

| Review | Butir checked / unchecked | Temuan | Putusan verifikator | Severity | Rute |
| --- | --- | --- | --- | --- | --- |
| G0 (pembuka) | dua lensa | 12 (R0A-1..5, R0B-1..7) | 12 CONFIRMED | minor, rute M5/M6/M7 | S1, S6, S7, S14, S24; M6/M7 untuk R0B-3, R0B-5, R0B-6 |
| G1 | 58 / 17 | 19 | 19 CONFIRMED | 0 blocker, 2 major (G1E-1, G1B-2), 17 minor | G1-fix, G1-fix-b |
| G2 | 62 / 13 | 13 (+ G2A-4 samping) | 12 CONFIRMED, 1 PLAUSIBLE | 0 blocker, 2 major (G2D-1, G2E-1), 11 minor | G2-fix, G2-fix-b, G2-fix-c |
| G3 | 67 / 8 | 11 | 11 CONFIRMED | 0 blocker, 4 major (G3B-1, G3B-2, G3C-2, G3D-1), 7 minor | G3-fix-u, G3-fix-j, G3-fix-h (perbaikan integrasi P1 G3 `0862187`) |
| G4 | 65 / 10 | 23 (G4A-1 = G4D-1) | 23 CONFIRMED | 0 blocker, 8 major (7 cacat berbeda), 15 minor | G4-fix-h, G4-fix-u, G4-fix-j, S26a (K-M5-67..81) |

Status perbaikan temuan G4: G4-fix-h selesai (`8717d0f`), G4-fix-u selesai (`6e15d90`), S26a selesai untuk G4A-3,
G4A-4, G4A-5 (`29ad1b7`, `check-m5-docs.sh`), G4-fix-j selesai (`fd96564`): G4A-1 = G4D-1 dan G4D-2 (regex redirect
satu build untuk simpan dan request, subset `(?i)` dan pengulangan kosong, K-M5-68), G4C-1 (penanda job backup dari
registri antrean, K-M5-76 b), G4C-2 (`set-config -p` fail-closed, DEV-57, K-M5-76 a), G4C-3 dan G4C-4 (sandi per site,
prompt jatuh ke stdin), serta K-M5-63 a dan c (tautan dan gambar inline markdown2, `cint` 310-4.300 digit). Sesudah
gladi ulang pertama dan verifikasi adversarial K-M5-83 (gelombang 5b): G4-fix-j K-M5-82 d dan VW-1..VW-5 (`e5b9377`),
G4-fix-u VP-1, VP-2, VP-SK-1 (`8b7f3f0`), G4-fix-h K-M5-82 b/c dan VW-6 (`bc38873`); semuanya tertutup di HEAD kode
akhir (handoff-wave4 14.11).

**Daftar periksa untuk agen gladi ulang G4 dan S26b** (review-g4 4.4: butir unchecked yang dibawa sekali ke laporan;
kolom status diisi pemeriksa sesudah perbaikan):

| Butir | Diperiksa ulang | Status |
| --- | --- | --- |
| B6 | `reset_password` memberi status dan badan yang sama untuk user ada, tidak ada, nonaktif, dan Administrator dengan Notification atas User, Notification standar "Error Log" yang di-enable, dan User Type non-standar (G4B-1); jalur Email Account keluar tetap benar | **checked** (gladi ulang ke-2, handoff-wave4 14.10, menggantikan 13.11): sisi Karat uji DB `g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08` dan `g3fixu_reset_password_tanpa_enumerasi` sungguhan di tahap `rust`; sisi oracle `write/user/reset_password_guard_s_doc_08` dan `reset_password_outgoing` (M6) lulus self-check. Jalur Email Account keluar Karat tetap D-4 M6 (S-AUTH-13) |
| B8 | `update_password` dengan pagar S-DOC-08 atas User: D-4 sebelum commit tengah, `__Auth` dan `tabSessions` tidak berubah; ADR 0003 memuat pagar lifecycle (K-M5-70); keputusan `login`/`login_as` (G4B-2) | **checked**, diperluas K-M5-84 (VP-1, VP-2, VP-SK-1): uji DB `g4fixu_user_save_side_writes_db` (T1-T4, jalur `old_password` dan `key` termasuk pemakaian ulang kunci) dan `g4fixu_update_password_pagar_s_doc_08_sebelum_commit` sungguhan di tahap `rust`; skenario `write/user/save_side_writes_guard_s_doc_08` (M6) lulus self-check, oracle vs Karat tepat langkah 2-4 501 (insert Notification D-4 S-DOC-12); ADR 0003 "Perluasan K-M5-70" memuat jalur simpan User T1-T4; `login`/`login_as` lewat K-M5-75 |
| B9 | Putusan U5 K12 untuk `add_comment` lewat `run_doc_method` terimplementasi dan bertanda `deviation: DEV-58` (G4B-4) | **checked** (fail-safe bertanda `deviation: DEV-58`): uji DB `g4fixu_add_comment_semua_pintu_dev58` dan `g4fixu_add_comment_administrator_paritas`; `write/timeline/add_comment_dev58` lulus self-check dan oracle vs Karat dengan isolasi opt-in DEV-58 LULUS |
| B11 | `get_next` dengan `sort_field` huruf besar dan lipatan Unicode diganti `creation` seperti nama persis; langkah `deviation: DEV-45` di `read/timeline/get_next` (G4B-3) | **checked**: `read/timeline/get_next` (langkah `deviation: DEV-45`) lulus self-check dan oracle vs Karat; uji DB `g4fixu_get_next_ejaan_identifier_mariadb` |
| E7 | Pemanasan P1 tidak menyembunyikan kegagalan sisi Karat (G4E-4) | **checked**: P1 Karat menilai pemanasan (`pemanasan (dinilai, gerbang Karat): 200 KT-0003`, `pemanasan serentak (dinilai, gerbang Karat): ronde 1 16/16, ronde 2 16/16 2xx`); oracle tetap `tidak dihitung` |
| E9 | Proyeksi tiga run penutupan memasukkan bentuk penjaga tengah malam yang dipilih (G4E-5) | **checked**: bentuk tolak-mulai (K-M5-74); baris `penjaga:tengah-malam ok` untuk `full`, `self-check`, dan `oracle-vs-karat`; proyeksi S26b memakai rentang tolak-mulai ±23.07-23.59 WIB (handoff-wave4 14.8) dan `check-m5-docs.sh --final` menolak `harus diulang` dan override |
| E10 | Putusan memori M5d bergantung keabsahan siklus `m5d_non2xx` (G4E-6) | **checked** (bench resmi S26b `s26-20261220T083204Z`): `env.txt` memuat `m5d_non2xx: 0` dan baris tersendiri `m5d_cycles: 50` (K-M5-88, G4-fix-h `9aaadb1`), 201/201 respons 2xx; `scripts/bench_summary.py:mem_verdict` memberi M5d `ya` (129,0 MB < 150 MB) |
| E13 | Isolasi G4-A tidak melonggarkan: dbdiff skema skenario membandingkan definisi kolom, isolasi opt-in eksplisit, skenario yang kini lulus segmen tetap ikut dbdiff penuh (G4E-1, G4E-2) | **checked**: tepat tiga opt-in eksplisit (DEV-54, DEV-46, DEV-58) divalidasi loader, `isolasi dbdiff penuh opt-in (K-M5-73 b): 3 kali, 3 LULUS`; `rename_fieldname` (DEV-49) dan `optimize_file` (DEV-35) ikut dbdiff penuh dan lulus segmennya; dbdiff penuh tetap melihat residu yang tidak diisolasi (W4a) |
| E14 | Penyegaran cache oracle G4-B menyegarkan semua worker; self-check dan oracle vs Karat tidak melewati tengah malam dengan cache basi (G4E-3) | **checked**: blok pembersih cache oracle sebelum self-check dan sebelum oracle vs Karat LULUS (pelanggan pid 11 dan 12 sebelum dan sesudah jeda 3 dtk, `clear_global_cache` tanpa commit); `desk/boot_*` lulus; penjaga tengah malam `ok` |
| E15 | `docs/m5/ci.md` memakai 55 menit untuk M5 (G4E-7) | **checked**: `docs/m5/ci.md` memakai 55 menit untuk M5 (K-M5-60); sebutan 45 menit yang tersisa adalah riwayat anggaran M4 dan ambang cadangan O6 |

**Catatan review G4 4.5 tanpa temuan** (dicatat di laporan, tanpa tindakan M5 kecuali disebut):

- Teks registri kecil (lensa A): sel S-DOC-20 memuat `|x|` tanpa escape (tabel GFM rusak saat dirender, pengurai Rust
  aman; warisan K26); kalimat S-AUTH-13 tentang `OutgoingEmailError`; tabel E-18 handoff-s24 berjumlah 41 langkah,
  bukan 40. Pemeriksaan akhir registri S26b: sel S-DOC-20 kini `\|x\|` (G4-fix-j `38ee11a`) dan dua titik kalimat
yang hilang di depan "Sejak K26" ditambahkan; pipa tanpa escape di dalam code span sel tabel registri lain juga
di-escape (S-HTTP-05 `on\|off`, DEV-29 `<db>\|karat:jobs:*`, DEV-46 `str \| int` dua kali), sehingga setiap baris
`docs/stubs.md` dan `docs/deviations.md` punya jumlah kolom GFM yang sama dengan kepalanya. Kalimat S-AUTH-13 kini
menyebut `reset_password` menangkap `OutgoingEmailError`, menulis Error Log "Password reset email could not be sent",
lalu menjawab msgprint generik 200 (G4-fix-u). Angka E-18 di laporan ini dihitung ulang dari log (bagian 7.4), bukan
dari tabel handoff-s24.
- A10: method di balik `run_doc_method` tidak diaudit per nama di audit method (sesuai rancangan).
- B3: DEV-48 tanpa penanda skenario (fixture tanpa role ber-read tanpa write Customize Form); celah C-M5-2
  `docs/m5/gaps.md`, bukan syarat M5.
- B5, B12: K7/K10 dan G3-fix-a tidak diuji ulang hidup (lensa C menutup K7; G3-fix-a punya uji deterministik).
- B15: span kode dua backtick di Comment tetap 501 S-DESK-09 sebagai sintaks eksotis (K-M5-63 a).
- Lensa C: komentar `config_cmd.rs:7-8` tentang config per request (perilaku benar); `check_path_safety`
  (`crates/karat-desk/src/backups.rs`) berbeda dari `posixpath.realpath` hanya bila ada symlink di `private/backups`
  yang diikuti `..` (kasus dibuat-buat); `/backups` 200 dengan berkas nyata (C8) tidak dibandingkan ke oracle karena
  oracle tanpa backup.
- Lensa D: backtracking fancy-regex lebih aman dari sre untuk `(a|aa)+$`; batas backtrack sebagai D-4 per request tidak
  teramati di pola uji.
- E1: memo O3 sesudah penanda O5 aman selama tidak ada after-response task yang meng-enqueue (benar di HEAD); usulan
  asumsi ditulis di `docs/difftest.md` bagian O5 atau dijaga uji sebelum port M6 menambah enqueue after-response.
- E4: `DdlSnapshot` (tabel tidak pristine saat begin lalu dibangun ulang `ALGORITHM=COPY`): catatan M6
  (`docs/m5/gaps.md` C-M5-2).
- E5: A9 di luar jangkauan Drop (SIGKILL/OOM); refaktor K-M5-65 c (M7).
- E6: sidik `ciopt` tidak mencakup config Cargo induk, `$CARGO_HOME`, dan `RUSTFLAGS` (saat ini tidak ada).
- E11: `heavy.sh`: proses anak yatim ikut memegang kunci, dan sesudah `HEAVY_LOCK_WAIT` perintah berjalan tanpa giliran
  (dengan peringatan); catatan operasional orchestrator.
- Review G3 4.5 yang belum diperiksa siapa pun: runtime Submission Queue (`queue_in_background`), dibawa ke M7.

Status daftar periksa di atas diambil dari gladi ulang ke-2 (handoff-wave4 14.10, menggantikan 13.11 gladi ulang
pertama) dan diperiksa ulang S26b atas HEAD kode akhir lewat tiga run penutupan (bagian 13); E10 dari bench resmi S26b.

**Verifikasi adversarial perbaikan gelombang 5** (review-g4 bagian 6, K-M5-83; workflow `wf_16c9fdbc-076`): dua lensa
baca-saja (P akun/Desk/keamanan, W website/core/CLI/harness), masing-masing diikuti skeptis. 32 butir periksa (P 8,
W 24), 25 checked tanpa temuan, 0 unchecked. Temuan 9 (8 verifikator + VP-SK-1 samping skeptis), semuanya
CONFIRMED: 0 blocker, 3 major keamanan (VP-1, VP-2, VP-SK-1: tulisan sampingan simpan User jatuh sesudah titik commit
tengah, satu cacat bersama), 6 minor (VW-1 regresi `c1f1dec` regex redirect, VW-2 dan VW-5 pre-existing, VW-3, VW-4,
VW-6 laten). Rute: semuanya ke lajur gelombang 5b sebelum gladi ulang ke-2 (G4-fix-u K-M5-84, G4-fix-j K-M5-85..87,
G4-fix-h K-M5-88), tidak ada yang ke M6/M7; semuanya tertutup di HEAD kode akhir (handoff-wave4 14.11). Residu yang
dicatat jujur ke M6/M7 ada di [gaps.md](gaps.md) C-M5-2 baris 13-18.

**Catatan verifikasi untuk laporan (K-M5-89 b, bukan temuan)**:

- W2c: korpus markdown tanpa `vbscript:`/`data:`; tertutup korpus adversarial verifikasi (86 masukan XSS, 0 beda).
- W6b: heuristik "tanpa-cache" pembersih cache oracle bila Redis oracle restart di tengah run belum punya bukti run
  nyata (gaps C-M5-2 baris 16).
- P7: paritas antrean View Log baca-saja hanya dari kode, karena gunicorn OE meng-cache site config (gaps C-M5-2 baris
  17, bersama C-M5-1).
- P8: `boot.socketio_port` OE vs Karat adalah beda lingkungan subset OE (port OE per tahap), bukan beda perilaku.
- VW-2: quirk CPython, bukan bug Frappe; calon catatan upstream CPython di bagian 7.5, terpisah dari calon laporan bug
  Frappe.
- Verifikator P sekali menjalankan `FLUSHALL` pada Redis privat OE miliknya; larangan FLUSHALL berlaku untuk semua
  Redis termasuk Redis OE (K-M5-89 c).

### 7.2 Run CI gagal per penyebab

Sejak commit stempel M4 sampai draf: 37 run di `target/ci/history.tsv` (`ci-stats.py --since 20261213T090000Z`):
gerbang M4 29 run (9 full; 22 lulus, 7 gagal), gerbang M5 8 run (2 full; 3 lulus, 5 gagal). Penyebab run gerbang M5
yang gagal:

| Stempel | Rev | Penyebab | Perbaikan |
| --- | --- | --- | --- |
| `20261219T122009Z`, `20261219T122400Z` (`ci.sh rust`) | `b4b5e9f` | uji `admin_db` menghitung sesi Administrator berbagi DB (9 vs 2); run kedua juga menolak `KARAT_CI_DB_TESTS=0` di gerbang M5 (seperti rancangan) | G4 `274c046` (K-M5-61 a): `admin_db` menghitung sesi Administrator, `perm_two_appstate` sebagai himpunan |
| `20261219T132459Z` (`ci.sh rust`) | `28390e7` | sama (`admin.rs` `left: 9 right: 2`) | sama |
| `20261219T155714Z` (W7) | `e4e83ae` | commit progres agen gerbang di tengah run mengganti HEAD, `difftest.sh` menolak binary `ciopt` basi | aturan: tidak ada commit selama `ci.sh full` (handoff-wave4 bagian 10 butir 14) |
| `20261219T163102Z` (W7b) | `99f4537` | G4-A, G4-B, G4-C (bagian 1) | G4-fix-h K-M5-73/74 (`8717d0f`), gladi ulang |

Run gagal gerbang M4 selama gelombang 1-3 dan perbaikannya ada di handoff gelombang (bagian 6). Tiga run penutupan dan
run gagal sesudah draf:

| Stempel | Rev | Gerbang | Hasil | Penyebab / isi | Perbaikan |
| --- | --- | --- | --- | --- | --- |
| `20261219T190039Z` (`ci.sh rust audit`, hook push G4) | `b35a611` | M4 | ok 448 dtk | push gerbang G4 | - |
| `20261219T232042Z` (`ci.sh rust`) | `fd96564` | M4 | ok 654 dtk | G4-fix-j gelombang 5a | - |
| `20261219T235716Z` (gladi ulang R1) | `bd652b4` | M5 | ok 2.713 dtk | lulus, tetapi sebelum dua perbaikan integrasi (K-M5-67) | - |
| `20261220T004710Z` (gladi ulang R2) | `c555da8` | M5 | GAGAL 2.697 dtk | ras tick scheduler oracle (handoff-wave4 13) | `7b7fdac` |
| `20261220T015018Z` (gladi ulang R3) | `7b7fdac` | M5 | GAGAL 3.581 dtk | G4-C berulang di oracle vs Karat (ras upstream, bagian 7.5 butir 8); `backup-rt` macet 45 menit | `416f838`; K-M5-82 b (G4-fix-h `0a589a1`, `settle`) dan c (batas waktu tahap latar) |
| `20261220T053319Z`, `20261220T062628Z` (`ci.sh rust`) | `bf0ea83`, `a91718c` | M5 | ok 526/580 dtk | pemeriksaan akhir G4-fix-u dan G4-fix-j gelombang 5b | - |
| `20261220T070046Z` (gladi ulang ke-2) | `45f6c0f` | M5 | ok 2.915 dtk | LULUS (handoff-wave4 bagian 14) | - |
| `20261220T075414Z`, `20261220T080247Z` (`rust-db backup-rt`, `rust-db`) | `cff51ec` | M5 | ok 425/186 dtk | run tambahan gladi ulang ke-2 | - |
| `20261220T082159Z` (`ci.sh rust`, gerbang bawaan) | `68f9440` | M5 | ok 559 dtk | S26b: bawaan M5 tanpa `KARAT_MILESTONE` | - |
| `20261220T092501Z` (run penutupan 1) | `98db3a4` | M5 | ok 2.873 dtk | lulus | - |
| `20261220T101419Z` (run penutupan 2) | `98db3a4` | M5 | ok 2.829 dtk | lulus | - |
| `20261220T110252Z` (run penutupan 3) | `98db3a4` | M5 | ok 2.837 dtk | lulus | - |

Tidak ada run gagal sesudah gladi ulang ke-2; ketiga run penutupan lulus tanpa diulang.

### 7.3 Nondeterminisme yang ditemukan

- G4-B `boot.telemetry_site_age`: `frappe/utils/telemetry/__init__.py:site_age` dibungkus `@site_cache(ttl=12 jam)`
  per proses oracle; lewat tengah malam Asia/Jakarta oracle menyajikan nilai kemarin (`desk/boot_fixture_v4_misc`,
  `desk/boot_user_limited`, `desk/boot_user_perm`). Laten sejak M4. Perbaikan: pembersih cache oracle dan penjaga
  tengah malam (K-M5-74).
- G4-C `write/user/self_settings` langkah 8: oracle sekali mengembalikan default global; dugaan race cache `defaults`
  upstream (`frappe/defaults.py:set_default` -> `_clear_cache` sebelum commit), tidak dibuktikan; dipantau di gladi
  ulang dan S26b: berulang di R3 gladi ulang pertama (`20261220T015018Z`), lalu terbukti sebagai ras upstream lewat log
worker RQ oracle (job `create_contact` berjalan tepat selama langkah 6-8; handoff-wave4 13.10). Perbaikan K-M5-82 b
(G4-fix-h `0a589a1`): langkah 6 mendapat `db_check` ber-`settle` atas Contact `user_limited`, bukan pelonggaran.
Sesudahnya tidak berulang: oracle vs Karat 10/10 di jendela gladi ulang ke-2 (W4a, W4a1), R1 `20261220T070046Z`, dan
tiga run penutupan S26b (bagian 13). Ras upstream masuk calon laporan bug (bagian 7.5 butir 8).
- `write/auth/login_lockout` langkah 20 gagal `ip_address` hanya bila dijalankan dalam subset 8 skenario (lulus di
  gladi penuh); tidak diteliti lebih jauh.
- `write/user/change_password_outgoing` (M6) flaky oleh job Notification Log sesudah commit; diperbaiki dengan
  db_check ber-`settle` (G4 W4b).
- `write/customize/validation_errors` langkah 18 bergantung hash seed proses oracle (G3A-2), diperbaiki G3-fix-j.
- Uji `scheduled_job_type::tests::*_db` gagal pada DB yang pernah dilayani `karat worker` (K-M5-65 d; bukan regresi).

### 7.4 Daftar 5xx tiruan M5 (E-18)

Dari oracle vs Karat gladi W7b (`target/ci/20261219T163102Z/difftest.log`): 501 Karat 2
(`write/user/change_password_outgoing#1`, `write/user/reset_password_outgoing#1`: insert Email Account keluar D-4
S-DOC-12, M6 di luar gerbang), **5xx khusus Karat 0**, **5xx tiruan oracle 605 langkah di 175 skenario** (G3 gerbang
M4: 584). Suite `desk/` tetap 33 langkah di 7 skenario warisan M1-M3; tidak ada tiruan baru di `desk/`. Skenario
berlabel `milestone: M5` dengan langkah 5xx tiruan: **60 langkah di 30 skenario**:

| Skenario M5 | Langkah | Nomor |
| --- | --- | --- |
| `read/backups/route_admin_indexerror` | 5 | #1, #2, #3, #4, #5 |
| `read/customize/fetch_errors` | 1 | #12 |
| `read/customize/helpers` | 4 | #5, #14, #15, #17 |
| `read/filter_shape/between_non_ascii` | 2 | #3, #4 |
| `read/limit_digits_4301` | 3 | #4, #5, #6 |
| `read/misc/get_open_count` | 3 | #11, #12, #14 |
| `read/perm_manager/misc` | 1 | #11 |
| `read/timeline/communications` | 1 | #8 |
| `read/timeline/get_next` | 2 | #16, #17 |
| `read/timeline/mentions_search` | 1 | #11 |
| `read/timeline/tags` | 1 | #4 |
| `read/user/user_methods` | 1 | #12 |
| `write/auth/login_lockout` | 1 | #17 |
| `write/auth/send_login_link_rate` | 5 | #2, #3, #4, #5, #6 |
| `write/auth/update_password_old` | 2 | #3, #4 |
| `write/customize/doctype_properties` | 1 | #5 |
| `write/customize/fieldtype_change` | 1 | #4 |
| `write/customize/int_default_4301` | 1 | #3 |
| `write/customize/precision_quirk` | 1 | #6 |
| `write/jobs/error_log_insert_limited` | 1 | #4 |
| `write/jobs/execute_event` | 3 | #7, #9, #10 |
| `write/jobs/scheduled_job_type_stop` | 1 | #8 |
| `write/jobs/skip_next_execution` | 2 | #10, #11 |
| `write/role/replicate_role` | 10 | #3, #5, #8, #10, #11, #12, #13, #16, #21, #25 |
| `write/timeline/assign_bulk` | 1 | #5 |
| `write/timeline/comment` | 1 | #16 |
| `write/timeline/comment_mention` | 1 | #7 |
| `write/timeline/like` | 1 | #13 |
| `write/timeline/notification_read` | 1 | #7 |
| `write/timeline/share` | 1 | #8 |

Catatan review G4 4.5: tabel E-18 di handoff-s24 berjumlah 41 langkah, bukan 40 (koreksi teks, bukan daftar ini). Daftar
akhir untuk HEAD kode akhir: `difftest:5xx` sama di ketiga run penutupan (`20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`): `501=8 khusus-karat=0 tiruan-oracle=606`. 501 Karat delapan langkah, semuanya di skenario `milestone: M6` di atas gerbang (`write/naming/dnr_property_setter#1`, `write/user/change_password_outgoing#1`, `write/user/reset_password_guard_s_doc_08#1`, `write/user/reset_password_outgoing#1`, `write/user/save_side_writes_guard_s_doc_08#2..#4`, `write/user/update_password_guard_s_doc_08#1`; D-4 S-DOC-12/S-AUTH-13, M6). **5xx khusus Karat 0.** Skenario `milestone: M5` dengan langkah 5xx tiruan: **61 langkah di 31 skenario**, yaitu tabel di atas ditambah `auth/sign_up_disabled` #3 (G4-fix-u K-M5-72, `c559942`); daftar per skenario identik dengan gladi ulang ke-2 `20261220T070046Z` (handoff-wave4 bagian 14).

### 7.5 Calon laporan bug upstream (bukan keamanan)

Perilaku upstream yang terlihat dari luar dan ditiru (atau dideviasikan bila meniru tidak masuk akal). Pengiriman ke
Frappe oleh user atau ORCH; teks laporan tidak disalin ke repo.

| No | Perilaku upstream | Lokasi | Di Karat |
| --- | --- | --- | --- |
| 1 | Grup bernama `(?P<nama>..)` di `route_redirects` lolos validasi lalu dirusak `sanitize_html` sebelum disimpan, sehingga setiap request yang melewati aturan itu menulis Error Log "Broken Redirect" (sekali per path karena cache) (K-M5-65 f, handoff-s23) | `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings.validate_redirects`, `frappe/model/document.py:Document._sanitize_content` (`sanitize_html`), `frappe/website/path_resolver.py:resolve_redirect` | ditiru, skenario `write/www/redirect_regex` |
| 2 | `PUT` Scheduled Job Type dengan `cron_format` tanpa tanggal berikutnya (mis. `0 0 31 2 *`): dokumen tersimpan, serialisasi respons gagal `TypeError` (properti `next_execution` -> `CroniterBadDateError`), respons 500 tanpa `exc_type`, transaksi tidak di-commit maupun di-rollback, kunci baris tertahan sampai `innodb_lock_wait_timeout` | `frappe/utils/response.py:json_handler`, `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py` | DEV-56 (500 JSON dan rollback), skenario `write/jobs/scheduled_job_type_stop` |
| 3 | `CroniterBadDateError` satu Scheduled Job Type bukan turunan `CroniterBadCronError`, sehingga naik dan menghentikan sisa job site itu pada tick tersebut (urutan acak) | `frappe/utils/scheduler.py:enqueue_events` | DEV-52 (dilewati, lanjut) |
| 4 | Default Data yang memuat `'` atau `%` membuat setiap `updatedb` berikutnya menjalankan `MODIFY` lagi | `frappe/database/schema.py:DbColumn.default_changed` | ditiru (golden S12) |
| 5 | `/backups` dan `/backupsx` -> `IndexError` -> 500 "Server Error" untuk Administrator | `frappe/utils/response.py:download_backup` (`path.split("/backups/", 1)[1]`) | ditiru, skenario `read/backups/route_admin_indexerror` |
| 6 | Permission Manager: validasi DocPerm standar bukan Custom DocPerm yang diubah (J9), larangan Report + If Owner dibandingkan string (J10), hapus aturan terakhir 417 lalu rollback (J11), `get_applicable_for_doctype_list` `[start:page_len]` (J13) | `frappe/core/page/permission_manager/permission_manager.py`, `frappe/core/doctype/doctype/doctype.py:validate_permissions_for_doctype` | ditiru (S15) |
| 7 | Custom Field Int/Check unique pada tabel berisi: commit di tengah request meninggalkan Custom Field yatim tanpa kolom (417), simpan dokumen sesudahnya 1054 | `frappe/custom/doctype/custom_field/custom_field.py` (commit lalu `ALTER`) | ditiru (customize.md 6.2) |
| 8 | Ras cache default (G4-C, K-M5-82 b): `set_default` mengosongkan cache `defaults::<user>` sebelum request commit; job `create_contact` yang di-enqueue `User.on_update` dan berjalan di jendela itu mengisi ulang cache dengan nilai lama, sehingga `get_session_default_values` sesudahnya membaca default global (non-deterministik, terlihat sekali di W7b dan R3 gladi ulang pertama) | `frappe/defaults.py:set_default` -> `add_default` -> `_clear_cache`, `frappe/app.py:sync_database`; `frappe/core/doctype/user/user.py:User.on_update`, `create_contact`; `frappe/model/document.py:Document._set_defaults`, `frappe/model/create_new.py:set_user_and_static_default_values` -> `frappe/defaults.py:get_defaults` | tidak ditiru (Karat membaca DB segar); skenario `write/user/self_settings` menunggu job lewat `settle` (`0a589a1`) |

Kandidat keamanan (GHSA) tidak ada di tabel ini; lihat bagian 11.

Calon catatan upstream CPython (bukan Frappe; K-M5-89 b, VW-2): prefix charset `re/_compiler.py:_compile_info`
(`_get_charset_prefix`) dihitung dengan flag global, sedangkan kelasnya diturunkan dengan flag lokal, sehingga
`re.match` dan `re.search`/`re.sub` tidak sepakat untuk pola yang sama. Python 3.14.8 (image oracle):
`re.match(r'(?a:\W)x', 'éx')` cocok, `re.search` dengan pola dan teks yang sama `None`, dan `re.sub` tidak mengganti;
sama untuk `(?a)(?u:\w)x` dan `(?a:\D)x` pada `'٣x'` (handoff-g4fixj "Upstream map (gelombang 5b)"). Karat meniru
kelas sempit itu sebagai D-4 S-WWW-13 saat simpan (`crates/karat-core/src/pyre.rs:leading_charset_quirk`).

## 8. Waktu CI

Anggaran gerbang M5: **55 menit** (3.300 dtk) per run `ci.sh full` (K-M5-60, ADR 0009 opsi C; M4 45 menit sesudah Gate
2, ambang informasi 42 menit M5-D4). `check-m5-docs.sh` mode final menolak run penutupan yang melebihi anggaran.

| Run | Rev | Gerbang | Total | Catatan |
| --- | --- | --- | --- | --- |
| G1 `20261214T112128Z` | `226dcdf` | M4 | 2.222 dtk (37,0 menit) | fixture v5 |
| G2 `20261215T130939Z` | `6e2d6c3` | M4 | 2.138 dtk (35,6 menit) | O4 langkah serentak |
| G3 `20261218T182316Z` | `6105dda` | M4 | 3.100 dtk (51,7 menit) | skenario M5 belum bergerbang |
| G4 W7b `20261219T163102Z` | `99f4537` | M5 | 2.693 dtk (44,9 menit), GAGAL | O5 penghalang log (`END_PAUSE` 131,8 -> 4,2 dtk), K-M5-61 f |

Rincian W7b: `rust` 317 dtk ‖ `e2e-oracle` 314 dtk; `difftest` 2.365 dtk (self-check 1.401, 675/675; oracle vs Karat
940); latar `e2e-karat` 331, `backup-rt` 308, `rust-db` 285. Direktori terberat (self/ovk dtk): `desk/realtime`
200,0/98,7, `write/customize` 107,7/58,1, `write/timeline` 90,6/54,7, `write/user` 93,4/45,8, `write/delete`
72,3/75,7, `write/file` 66,2/56,3, `write/naming` 62,5/33,5.

**Proyeksi tiga run penutupan** (handoff-wave4 bagian 6): dasar 2.693 dtk; + 0-70 dtk bila `ciopt` dibangun dingin;
+ 10-40 dtk perkiraan G4-fix; derau host ±70 dtk: ±2.700-2.850 dtk (45-47,5 menit). Ukuran nyata yang dilaporkan lajur:
G4-fix-h ±11 dtk, G4-fix-u ±35 dtk difftest (G4-fix-j belum), jadi ujung atas ±2.900 dtk (48,3 menit), di dalam 55
menit.
Bentuk penjaga tengah malam (K-M5-74) dan pembersih cache oracle menambah waktu tunggu yang dicatat terpisah (E9).
Hasil:

| Run | Rev | Gerbang | Total | Tahap (dtk) |
| --- | --- | --- | --- | --- |
| Gladi ulang ke-2 `20261220T070046Z` | `45f6c0f` | M5 | 2.915 dtk (48,6 menit) | rust 378 ‖ e2e-oracle 325; self-check 1529, oracle vs Karat 970; latar e2e-karat 394, backup-rt 353, rust-db 338 |
| `20261220T092501Z` | `98db3a4` | M5 | 2.873 dtk (47,9 menit) | rust 392 ‖ e2e-oracle 319; self-check 1488, oracle vs Karat 954; latar e2e-karat 335, backup-rt 345, rust-db 328 |
| `20261220T101419Z` | `98db3a4` | M5 | 2.829 dtk (47,1 menit) | rust 378 ‖ e2e-oracle 319; self-check 1456, oracle vs Karat 958; latar e2e-karat 334, backup-rt 339, rust-db 318 |
| `20261220T110252Z` | `98db3a4` | M5 | 2.837 dtk (47,3 menit) | rust 380 ‖ e2e-oracle 317; self-check 1452, oracle vs Karat 969; latar e2e-karat 336, backup-rt 324, rust-db 305 |

Run terlama 47,9 menit, sisa 427 dtk terhadap anggaran 55 menit (3.300 dtk, K-M5-60); di dalam proyeksi gladi ulang ke-2 (±2.850-2.950 dtk, handoff-wave4 14.8). Penjaga tengah malam `ok` di ketiga bagian setiap run (mulai run 16.25, 17.14, dan 18.02 WIB, jauh dari rentang tolak-mulai ±23.07-23.59 WIB); pembersih cache oracle (`clear_global_cache`) berjalan sebelum self-check dan oracle vs Karat.

Optimasi CI M5 (M5-D4, `docs/m5/ci.md`): O1 (S2), O2 opt-level kripto dev (S1), O2b binary `ciopt`, O3/O7 memo tunggu job
(S3), O4 langkah serentak (S3b), O5 penghalang log (G3-fix-h), K-M5-61 f (uji DB berat ke `rust-db`); O6 (oracle kedua)
tidak diambil (ADR 0009). Angka sebelum/sesudah per optimasi ada di handoff gerbang; ringkasan akhir:
dari baris `history.tsv` ketiga run penutupan: O1 pemulihan cepat (self-check 224 reset ±190 dtk, oracle vs Karat 230 reset ±73 dtk); O2/O2b binary `ciopt` (`difftest:profil ciopt ok`); O3/O7 memo tunggu job (self-check 649 tunggu dengan memo 217 ±345 dtk, oracle vs Karat 504 tunggu dengan memo 315 ±227 dtk, probe lama 0); O4 langkah serentak (7.812 langkah); O5 penghalang log (682 penghalang ±3-4 dtk, `END_PAUSE` 4,2 dtk, sebelum O5 131,8 dtk); K-M5-61 f uji DB berat di `rust-db` latar (±330 dtk, sejajar difftest); O8 `rust ‖ e2e-oracle`. Biaya tambahan gelombang 5 terhadap W7b (2.693 dtk): dbdiff penuh (±55 dtk), tiga isolasi opt-in (±3 dtk), pembersih cache oracle (±9 dtk), skenario dan uji gelombang 5, dan derau host. O6 (oracle kedua) tetap tidak diambil (ADR 0009).

## 9. Beda dari SPEC

- **FR-CLI-1 ditarik ke M5** (U7): `karat worker` dan `karat schedule` (SPEC menaruhnya di M6, `SPEC.md:381`/`:388`),
  karena acceptance 3 butuh dua proses scheduler dan harness butuh worker terpisah seperti `bench worker`.
- **Controller tersembunyi dan promosi** (M5-D17): selain 14 controller `SPEC.md:411`, M5 mempromosikan Contact
  (`Ported` sempit), Notification Log, Tag Link, Document Follow, View Log, Scheduled Job Log (`Plain`), Permission Log
  (`Internal`), User Session Display, Customize Form Field, System Settings dan Website Settings (bagian M5), Submission
  Queue (S-DOC-18), Access Log (lewat `/backups`), masing-masing karena acceptance atau jalur Desk M5 membutuhkannya.
- **Tafsir acceptance** (U8 b-d, M5-D2): acceptance 3 "tepat sekali per jadwal" per (Scheduled Job Type, slot) dengan
  slot gabungan seperti upstream; acceptance 5 "restore ke oracle" di container sekali pakai dari image oracle
  terpatok; acceptance 2 "langsung berlaku" = ≤ 2 detik lintas proses tanpa login ulang. E-23 dicadangkan.
- **Acceptance 4** lewat E-22 (U8 a): tag di sidebar form dan list view, bukan timeline.
- **Lock scheduler Redis** (FR-JOB-3): lease pemimpin per site di Redis `redis_queue`; scheduler kedua tetap hidup
  sebagai cadangan (DEV-53), bukan proses yang menolak start.
- **Worker at-least-once** (FR-JOB-2): lease visibility timeout bertoken (DEV-47); upstream RQ tidak at-least-once.
- **Anggaran CI** 55 menit untuk gerbang M5 (K-M5-60), bukan 45 menit keputusan Gate 2.
- Site tetap dibuat oracle (`bench new-site`, `SPEC.md:133`) sampai M6.

## 10. Risiko dan batas yang diketahui

- Celah harness langkah persiapan per sisi (K-M5-64): lima skenario M6 (`write/user/change_password_outgoing`,
  `write/user/reset_password_outgoing`, `write/user/reset_password_guard_s_doc_08`,
  `write/user/update_password_guard_s_doc_08`, `write/naming/dnr_property_setter`) dan bukti sisi Karat lewat uji DB
  `g3fixu_*`/`g4fixu_*` ([gaps.md](gaps.md) C-M5-1).
- Delapan belas baris celah harness/CI dan sisa di [gaps.md](gaps.md) C-M5-2, dua di antaranya ditutup di M5
  (`DIFFTEST_ORACLE_CACHE_CLEAR=0` kini baris history dan run `tidak-sah`; pembersih cache oracle terbukti di oracle
  hidup); sisanya antara lain `DdlSnapshot` E4 M6, A9 M7, rekaman method `@M5` campuran oracle + OE, biaya per baris
  DEV-50 M7, controller Document Naming Rule M6 (K-M5-82 f), Property Setter Int/Check di luar i64, `savedocs` jalur
  DDL, dan artefak `--repeat` dengan skenario M6.
- D-4 fail-closed yang tersisa (66 baris; bagian 6): residu regex redirect di luar subset terjemahan (S-WWW-13 M7,
  K-M5-68), sintaks markdown eksotis di Comment (S-DESK-09 M7), hapus User (S-DOC-21 M6), Email Account keluar dan
  email (M6).
- Keamanan yang ditiru (U5 K5-K11): metadata izin terbaca semua user login, `notify_mentions` tanpa cek izin baca,
  unduhan `site_config_backup.json` oleh System Manager; kandidat GHSA di bagian 11.
- DEV-54 (ADR 0008): request pertama sesudah cache dikosongkan berjalan sebagai Guest, berbeda dari upstream yang
  (secara kebetulan) Administrator; selisih `owner` Activity Log login gagal dingin.
- Runtime Submission Queue (`queue_in_background`) tidak masuk daftar periksa review mana pun (M7).
- Waktu CI 45-48 menit per run, naik tiap milestone; sisa anggaran 55 menit ±7-10 menit.
- NFR-2 T6 (token, tulis): 1,54x di bench resmi `s26-20261220T083204Z`, 2,7 % di atas ambang E-20 1,5x. Batasnya
  `COMMIT`/fsync MariaDB x pool 8, bukan CPU Karat (`docs/bench.md` bagian 7.1); perubahan jalur tulis di M6 bisa
  menjatuhkannya di bawah 1,5x. Kandidat B12 (`validate_auth` tanpa cache) tetap M7.
- Gelombang 5 dan gladi ulang: residu S-DOC-20 jalur meta (Property Setter Int/Check di luar i64 membuat meta DocType
  sasaran D-4, radius seluruh DocType, tidak diam; penolakan saat simpan menunggu putusan ORCH, [gaps.md](gaps.md)
  C-M5-2 baris 13); batas backtrack regex redirect sebagai D-4 per path bisa dipicu request Guest pada pola sah
  (S-WWW-13, K-M5-85), lebih aman daripada sre yang eksponensial; `savedocs` jalur DDL `get_docinfo` sesudah commit DDL
  (baris 14, putusan ORCH); tahap depan `ci.sh` tanpa batas waktu keras (baris 15). Margin waktu CI menyempit: gladi
  ulang ke-2 2.915 dtk, sisa 385 dtk terhadap 3.300 dtk, dengan perlambatan merata ±5-7% yang tidak teratribusi
  (beban host bersama layanan produksi; handoff-wave4 14.6).

## 11. Keputusan user yang menunggu

| Butir | Isi | Default sementara |
| --- | --- | --- |
| U8 a / E-22 | Acceptance 4 menjadi "Comment dan assignment muncul di timeline form; tag muncul di sidebar form (bagian Tags) dan list view" | Diterapkan ORCH atas delegasi (K-M5-1), menunggu putusan final |
| U8 b-d | Tafsir acceptance 3 (tepat sekali per slot), 5 (restore ke oracle di container sekali pakai), 2 (≤ 2 detik lintas proses); E-23 bila ingin dijadikan errata | Status acceptance 2/3/5 "lulus menurut tafsir U8 b–d, menunggu user" (M5-D23 a) |
| U3 (informasi, K-M5-62) | S23 melampaui 2x batas atas perkiraannya (hitungan S23 2,4x; `loc.py` 1,76x kotor), di bawah 3x; sudah selesai | Tanpa keputusan baru; dicatat bila user mengubah U3 |
| Perkiraan M6 (rasio M5) | M5 selesai di 12,00 H, 3,00-4,00x revisi Gate 1 (3-4 H; setara dengan 3x batas atasnya 12 H); proyeksi M6 10,5-24,0 H (faktor 2,11-4,00x atas revisi Gate 1 5-6 H), ujung atasnya melewati 3x revisi Gate 1 M6 (15-18 H), kriteria berhenti yang diusulkan bagian 1 | Usulan: perkiraan plan M6 dikalibrasi dengan rasio plan M5 (1,15-1,62x terhadap plan bagian 8 terkalibrasi); keputusan lanjut di user |
| NFR-2 T6 (K-M5-82 i) | T6 1,54x, 2,7 % di atas ambang E-20 1,5x di bench resmi bersih `s26-20261220T083204Z` (container `youthful_noyce` tidak hidup, S26b satu-satunya agen); K-M5-82 i meminta bench ulang bila margin < 10 % untuk bench yang dijalankan saat container itu hidup | Tidak diulang S26b (riwayat T6 1,52-1,57x sejak S18b, struktural `COMMIT`/fsync); orchestrator atau user memutuskan bila ingin bench ulang atau sasaran T6 baru |
| GHSA | Draf 01..11 di direktori draf orchestrator (di luar repo, berbahasa Inggris, tanpa data pribadi): termasuk warisan M4 (DEV-25, DEV-42, DEV-45, `delete_items` item `true`/DEV-46), 08 (G2D-1 meta basi tanpa TTL sesudah revoke), 09 (adendum DEV-45 G2D-2/G2D-3), 10 (`get_next`, G3C-1; dikoreksi K-M5-80), 11 (`Document.add_comment` lewat `run_doc_method`, G4B-4, K-M5-80); kandidat U5 K5, K6, K11 | Pengiriman ke Frappe oleh user; draf 10 dan 11 sebaiknya dikirim sesudah perbaikan G4-fix-u mendarat |
| Calon laporan bug upstream | Bagian 7.5 (delapan butir Frappe, bukan keamanan; satu catatan CPython terpisah) | Dikirim user atau ORCH bila disetujui |
| E-1..E-13 | Errata M1-M3 yang belum dijawab | Menunggu user |
| Q1 (Runtime Server Script) | Lingkup M6 (`SPEC.md:566`); perlu dijawab sebelum M6 dimulai | Default SPEC |
| Q2 (pilot) | Default SPEC (`SPEC.md:705`): tanpa pilot (U2) | Default |
| Push | Repo publik MIT (ADR 0007); push `main` sesudah penutupan M5 hanya oleh orchestrator di titik gerbang dan sesudah konfirmasi user (U9) | Tidak di-push oleh S26b (agen tidak pernah push, K-M5-2); commit stempel dan `rev_ci` menunggu push orchestrator |
| Tindakan manual | Bagian 12 | - |

## 12. Tindakan manual user

Pembersihan yang ditolak izin sesi agen tidak dicarikan jalan pintas (M5-D8). Daftar lengkap dan statusnya:
[handoff-keputusan.md](handoff-keputusan.md) bagian 7 (pola K-G4-6). Yang masih terbuka saat draf:

- `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target` (±429 MB, sisa M4) dan sisa lain laporan M4 bagian 12.
- Image `karat-oracle:v16.63.1-v4` (6,92 GB, berbagi lapisan dengan `karat-oracle:v16.63.1`; `docker rmi` ditolak
  daemon karena container `Created` yang memakainya).
- Scratch `m5-orch-o3/cot/commit-own-test.eIvM3x`, `m5-orch-pra-g3`, `m5-review-g3`, `m5-verify-g3`, `m5-orch-preg3`,
  `m5-g2fixb`, `m5-review-g4`, `m5-verify-g4`, `m5-g4`, `m5-catat-g4`, `m5-orch-o5`, `m5-orch-pascag4` (disk root;
  sebagian skrip memuat kredensial dev yang sudah tercatat di `CLAUDE.md`, bukan rahasia produksi).
- `var/sites-karat_m5r84` dan `var/sites-karat_m5r85` (yang kedua memuat berkas opsi `.karat-my-*.cnf` berisi password
  root MariaDB dev :3320 yang tercatat di `CLAUDE.md`).
- `/mnt/01DBBA1D2B3C1F60/karat-review-g4-{A,B,C,D}` (target dir build uji review G4, ±5,8 GB, bukan disk root).
- S26b: tidak ada izin yang ditolak sampai commit stempel. Scratch S26b dan pembersihan DB/site/Redis `karat_m5s26*` sesudah `ci.sh rust` commit stempel dicatat di laporan akhir S26b ke orchestrator; target build release `/mnt/01DBBA1D2B3C1F60/karat-release` (8,0 GB (7,6 GB sebelum build ulang S26b), bukan disk root) sengaja dibiarkan untuk bench berikutnya.

## 13. Stempel penutupan

Diisi S26b (M5-D23 c):

- HEAD kode akhir (`rev_ci`): `98db3a4e7390daa234bca4c3b6f1fdd6f4dccc8e` (commit pra-stempel; HEAD bersih saat ketiga run, tanpa commit selama run)
- Tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` berturut-turut: `20261220T092501Z` 2.873 dtk (`total ok`; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `difftest:d4-log` tegas 8 baris; `e2e-karat:h9` tegas 0 isu; `penjaga:tengah-malam` ok); `20261220T101419Z` 2.829 dtk (`total ok`; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `difftest:d4-log` tegas 8 baris; `e2e-karat:h9` tegas 0 isu; `penjaga:tengah-malam` ok); `20261220T110252Z` 2.837 dtk (`total ok`; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `difftest:d4-log` tegas 8 baris; `e2e-karat:h9` tegas 0 isu; `penjaga:tengah-malam` ok). Ketiganya untuk `rev_ci`, gerbang `M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db` (bawaan `scripts/ci.sh`, tanpa `KARAT_MILESTONE` di lingkungan), acceptance 1-5 `ok` (1, 2, 4 oracle dan Karat; 3 dan 5 baris uji), tanpa `rust:uji-db dilewati`, `pembersih:oracle-cache`, atau `GAGAL batas-waktu`; `rust:check-m5-docs` pra-stempel LULUS; dijalankan di jendela eksklusif `S26b-m5` dengan pemulihan pembuka
- Bench resmi: `s26-20261220T083204Z` (`target/bench/s26-20261220T083204Z/`, `docs/bench/s26-20261220T083204Z.tsv`), git
  `68f9440074567bf2730cddccc4294f9065204c9b`, binary release sha256
  `715f7592a426938234439960d514b226e8cb8935714f638e9896617251f87be8`
- Commit stempel: commit yang memuat baris ini (judul berawalan `M5-D23 c` dan bertag `(S26b)`; hash dicatat di laporan
  akhir S26b ke orchestrator)
- `git diff --name-only <rev_ci>..HEAD`: `CHANGELOG.md`, `CLAUDE.md`, `docs/m5/handoff-s26.md`, `docs/m5/report.md`
- `scripts/ci.sh rust` untuk HEAD akhir (termasuk `scripts/check-m5-docs.sh` mode final): dijalankan sesudah commit
  stempel; hasilnya di `target/ci/history.tsv` dan laporan akhir S26b
- Titik potong biaya: stempel UTC commit stempel 2026-12-20T11:52:01Z (tanggal author dan committer commit stempel di-set
  ke titik potong saat angka dihitung, seperti M4; kerja sesudahnya, termasuk menulis commit itu dan `ci.sh rust`,
  masuk perkiraan ekor)
