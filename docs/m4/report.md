# M4: laporan penutupan dan laporan Gate 2

Status dokumen: pra-stempel

Tanggal: 13 Desember 2026 (draf S18a). Penulis: S18a (draf, paralel dengan G4-fix) dan S18b (bench resmi, tiga run CI,
commit stempel, laporan final), menurut K-G4-7 ([decisions.md](decisions.md)). Upstream: frappe v16.63.1. Rentang
commit M4: `git log 2db826c..HEAD` (rencana diterima di `988e013`). Kerangka: [bench.md](bench.md) 7.6 dan
[plan.md](plan.md) bagian 11. Isian yang hanya bisa diisi S18b ditandai "diisi S18b" dengan kategori `bench`, `gelombang5`, atau
`stempel` di dalam kurung kurawal ganda; baris
`Status dokumen` di atas menentukan mode `scripts/check-m4-docs.sh` (draf, pra-stempel, final). Path upstream di
dokumen ini ditulis dengan awalan `frappe/`.

## 1. Ringkasan dan rekomendasi

M4 ("Desk untuk user biasa", `SPEC.md:540-550`) dikerjakan dalam lima gelombang dengan empat gerbang integrasi
(G1–G4), 11–13 Desember 2026: 20 tahap rencana (S1–S17, S5/S6 dipecah a/b), empat agen perbaikan review (G1-fix,
G2-fix, G3-fix, G3-fix-h), B0 dan B12 (bench), lalu gelombang 5 (G4-fix, S18a, S18b).

- **Acceptance 1–2 (E2E user terbatas dan dua browser realtime)** lulus di kedua target dalam gladi resik gerbang M4
  G4 (`KARAT_MILESTONE=M4 scripts/ci.sh full`, `20261212T195456Z`, `65affbf`): spec `desk-user-limited`,
  `desk-user-perm`, `desk-attach`, dan `desk-realtime-two` (browser B di proses kedua port 8023) bergerbang, H9 bersih
  di kedua log, uji dua proses `crates/karat-realtime/tests/two_process.rs` hijau.
- **Acceptance 3 (registri stub)**: 67 baris, tidak ada yang ber-"Dihapus di" ≤ M4, aturan 7–9 tegas tanpa pelanggaran.
  Status: **lulus bersyarat** pada keputusan user E-15, E-21, dan U4a/U4b (bagian 2, K-G4-5).
- **Acceptance 4 (bench NFR-2)**: bench resmi S18b (`s18-20261212T225000Z`, bagian 5): throughput list baca-saja
  ≥ 3× oracle (T1 c = 8 6,01×, c = 32 11,86×, T2/T4/T5 5,8–6,8×), p99 getdoc lebih cepat dari oracle di semua titik
  (T7 c = 1 18,56 vs 43,78 ms), memori idle 103,3 MB < 150 MB. Di bawah 3×: T3 payload besar 1,71× dan T6 token 1,52×
  (terikat `COMMIT`/fsync MariaDB), keduanya memenuhi sasaran sementara usulan E-20 (≥ 1,5× dengan p99 < oracle,
  K-G4-3); T1 c = 1 1,07× dilaporkan sebagai rentang 1,01–2,44×.
- **Acceptance 5 (laporan Gate 2)**: dokumen ini.
- **Kecepatan**: 25,50 jam aktif sampai titik potong sementara (4,47 H; H = 5,7 jam), di dalam perkiraan mentah rencana
  (4,1–5,4 H) dan di bawah perkiraan terkoreksi (5,0–7,6 H). Terhadap revisi Gate 1 M4 (2,5–3 H): 1,49–1,79×, di bawah
  ambang 3×. Tidak ada tahap yang melewati 3× batas atas perkiraan produksinya.
- **Biaya**: ±$1.410 setara API sampai titik potong sementara (rencana ±$1.500–2.250); angka sampai commit stempel:
  {{diisi S18b:stempel: biaya M4 sampai titik potong commit stempel dan perkiraan ekor}}.
- **Waktu CI** gerbang M4 41,5 menit, di atas anggaran 35 menit (M4-D3); diterima untuk penutupan tanpa memotong suite
  (K-G4-2), usulan di bagian 8.

### Rekomendasi

**Lanjut ke M5**, dengan syarat di bawah. Kriteria ditulis eksplisit (plan bagian 11 butir 9):

| Kriteria | Keadaan | Penilaian |
| --- | --- | --- |
| Acceptance 1–3 lulus di CI: tiga run `ci.sh full` gerbang M4 berturut-turut untuk HEAD kode akhir (K31, M4-D2 DoD) | Gladi resik G4 lulus (run 5 dari 5; run 1–4 gagal karena nondeterminisme lingkungan/harness yang sudah diperbaiki, bagian 7). Tiga run penutupan: {{diisi S18b:stempel: hasil tiga run untuk HEAD kode akhir}} | Syarat lanjut: ketiganya lulus. Bila ada yang gagal, laporan menyebut tahap dan penyebabnya, dan rekomendasi berubah menjadi "lanjut sesudah perbaikan" |
| Rasio realisasi terhadap perkiraan terkoreksi plan bagian 8 | Waktu 4,47 H / 5,0–7,6 H = 0,59–0,89×; produksi +36.559 baris bersih / 26–39 ribu = 0,94–1,41×; biaya $1.410 / $1.500–2.250 = 0,63–0,94× | Di dalam perkiraan terkoreksi |
| Ambang 3× (CLAUDE.md) di tingkat FR/tahap dan milestone | Tahap terbesar terhadap batas atas: S3 2,40× (harness, termasuk uji di src), S8 1,93×, S5b 1,65×, S10 1,64×; milestone 1,49–1,79× revisi Gate 1 | Tidak terlampaui |
| Putusan NFR-2 | Resmi S18b (`s18-20261212T225000Z`): 3× untuk list baca-saja lulus (T1 c = 8 6,01×); p99 getdoc dan memori idle lulus; T3 1,71× dan T6 1,52× di bawah 3× tetapi memenuhi sasaran E-20 (p99 < oracle) | Meleset sebagian dengan usulan revisi angka (bukan penghalang Gate 2, K-G1-1) |
| Proyeksi M5–M7 dari rasio M4 | Bagian 3.4: M5 ±4,5–7,2 H, M6 ±7,5–10,8 H | Layak dilanjutkan; rasio realisasi terhadap revisi Gate 1 stabil sejak M3 |

Syarat lanjut yang menunggu user (bagian 11): keputusan E-15, E-21, U4a, U4b (status acceptance 3), laporan GHSA
DEV-25/DEV-42/DEV-45, E-20, dan anggaran waktu CI. **Kriteria berhenti** yang diusulkan: tiga run penutupan tidak bisa
dibuat lulus tanpa melonggarkan suite; atau user menolak cukup banyak pengecualian U4b sehingga biaya port (plan U4b:
`dateutil` ±1.500–2.500 baris, Excel ±800, dan lain-lain) melebihi ±1 H; atau proyeksi M5–M6 melewati 3× revisi Gate 1.

## 2. Acceptance M4 dan DoD

| # | Acceptance (`SPEC.md:546-550`) | Bukti | Status |
| --- | --- | --- | --- |
| 1 | E2E user terbatas: hanya DocType yang diizinkan terlihat, Link autocomplete, submit dan cancel `KT Submittable`, upload lampiran | `desk-user-limited.spec.ts` langkah a–i (termasuk tes i workspace System di run berpemulihan), `desk-user-perm.spec.ts`, `desk-attach.spec.ts`, `desk-perm-nav.spec.ts`; `TARGET=oracle` dan `TARGET=karat` di gladi resik G4 (16 tes per target) dan gerbang flake G4 (`--repeat-each=3`: oracle 33/33, Karat 33/33); skenario `desk/limited`; nol respons ≥ 500, nol error console di luar daftar izin, nol `Karat M1:` di log kedua proses (H9) | Lulus (gladi resik G4); tiga run: {{diisi S18b:stempel: tiga run}} |
| 2 | Dua browser: perubahan dokumen di satu sisi muncul di sisi lain lewat realtime | `desk-realtime-two.spec.ts` (browser B di proses kedua port 8023, `requireSecondProcess`), uji dua proses `crates/karat-realtime/tests/two_process.rs` (R12/R13), skenario `desk/realtime` | Lulus (gladi resik G4); tiga run: {{diisi S18b:stempel: tiga run}} |
| 3 | `docs/stubs.md` tidak lagi memuat stub dari M1 (tafsir E-15) | `stub_registry` `KARAT_STUB_GATE=M4` aturan 1–9 tegas; H5, H9, H11 (E-18); audit G12 `crates/karat-cli/tests/oracle_methods.rs` (29 method, semua terdaftar) | Lulus bersyarat (subbagian di bawah) |
| 4 | `docs/bench.md` berisi hasil NFR-2 terhadap oracle | `docs/bench.md` bagian 5–10, `scripts/bench.sh`, data mentah `target/bench/<stamp>/`, ringkasan `docs/bench/*.tsv` | Lulus untuk kriteria dokumen; putusan per kriteria di bagian 5 |
| 5 | Laporan Gate 2: kecepatan aktual, biaya, daftar deviasi, rekomendasi lanjut atau berhenti | Dokumen ini; diperiksa `scripts/check-m4-docs.sh` (M4-D23 b) | Draf S18a; final S18b |

DoD milestone (CLAUDE.md): acceptance lulus di CI ({{diisi S18b:stempel: tiga stempel}}); `docs/stubs.md`,
`docs/deviations.md`, dan `docs/upstream-map.md` mutakhir (pemeriksaan S18, bagian 6 dan
[upstream-map.md](../upstream-map.md) "Pemeriksaan G13"); `CHANGELOG.md` bagian M4; tanpa `TODO` tanpa issue
(`crates/karat-cli/tests/todo_registry.rs` hijau di tahap `rust`); laporan singkat = dokumen ini.

Peta acceptance butir 1–2 (plan bagian 5.3, dikoreksi review G4 D-4):

| Klaim | E2E | Difftest dan uji |
| --- | --- | --- |
| 1a. Hanya DocType yang diizinkan terlihat | `desk-user-limited` a–d, `desk-perm-nav` | `desk/boot_user_limited`, `desk/boot_user_perm`, `desk/limited/not_permitted`, skenario `read/perm/desk_doctypes_*` |
| 1b. Link autocomplete | `desk-user-limited` g, `desk-user-perm` | `desk/limited/link_search`, `read/search/search_link_user_perm`, `read/link/validate_link_and_fetch` |
| 1c. Submit dan cancel `KT Submittable` | `desk-user-limited` f, h | `desk/limited/submit_cancel` (`isolation: reset`), `write/linked/linked_errors` |
| 1d. Upload lampiran | `desk-user-limited` e, `desk-attach` | `desk/limited/upload_attach`, `desk/attach_sidebar`, `write/file/upload_errors` |
| 2a. Perubahan list lintas browser dan proses | `desk-realtime-two` a (browser B di proses B port 8023) | `desk/limited/realtime_list`, `desk/realtime/doc_list_update`, uji cargo `two_process.rs` |
| 2b. Perubahan form lintas browser dan proses | `desk-realtime-two` b (`getdoc` di proses B) | `desk/limited/realtime_doc` |
| 2c. Viewer bersama (satu proses, DEV-33) | `desk-realtime-two` c (`doc_viewers`, `get_user_info_for_viewers` 200) | `desk/viewers_info`, `desk/limited/realtime_doc` (langkah `doc_viewers` expect/forbid, K-G3-7), uji cargo `two_process.rs`. Skenario doc_viewers khusus di direktori `desk/realtime` yang disebut plan 5.3 tidak pernah dibuat (handoff-wave2 bagian 8 butir 3) |
| 2d. Lampiran di browser lain | `desk-realtime-two` d (dua `docinfo_update`) | `desk/realtime/attachment_docinfo` |

### Status acceptance 3

Status acceptance 3: **lulus bersyarat E-15, E-21, dan U4a/U4b**

Syarat E-15 (1)–(4) dipenuhi menurut pemeriksa mesin (bagian 6 dan ADR 0003 "Keadaan akhir M4"), tetapi bunyi E-15,
perluasan jangkar E-21, port U4a, dan pengecualian U4b belum diputuskan user sendiri: U1–U7 diterapkan ORCH atas
delegasi ("pilihkan yang terbaik"), menunggu konfirmasi user (K-G4-5). Baris yang bergantung pada setiap keputusan
(dicek `scripts/check-m4-docs.sh` terhadap `docs/stubs.md` dan ADR 0003):

| Keputusan | Status | Baris yang bergantung |
| --- | --- | --- |
| E-15 | menunggu user (diterapkan ORCH atas delegasi sejak M3, 8 Des 2026) | semua 67 baris registri: tafsir "tidak memuat stub dari M1" menjadi aturan 1–9 `stub_registry` |
| E-21 | menunggu user (U2, diterapkan ORCH atas delegasi, K-G4-5) | S-WWW-02, S-WWW-12, S-QUERY-07, S-QUERY-08, S-DOC-08, S-PERM-01 (bagian `Permanen (SPEC.md:73\|74\|460)`) |
| U4a | menunggu user (port, diterapkan ORCH atas delegasi, K-G4-5) | S-WWW-02 (footer/web block di-port S14), S-WWW-04 (top bar di-port, baris dihapus G3 K-W3-5); bila ditolak keduanya kembali sebagai pengecualian biaya bernama |
| U4b | menunggu user (usulan M4, menunggu Gate 2) | S-META-09, S-QUERY-05, S-QUERY-08, S-WWW-09, S-HTTP-13, S-HTTP-19, S-HTTP-21, S-DESK-03, S-DESK-06, S-BOOT-29 |

## 3. Kecepatan aktual

Metode: jam aktif = gabungan interval [timestamp pertama, terakhir] per agen di transkrip workflow (plan bagian 11
butir 1, bench.md 7.7); agen-jam = jumlah durasi agen; H = 5,7 jam dinding (M1). Skrip biaya dan waktu di luar repo
(`docs/m4/handoff-s18.md` bagian "Skrip biaya dan waktu"). Titik potong sementara S18a: commit `feddd39`
(2026-12-12T21:48:50Z). Angka sampai titik potong commit stempel: {{diisi S18b:stempel: tabel ulang sampai commit stempel, dengan ekor S18b berlabel "perkiraan ekor"}}.

### 3.1 Per milestone

| Milestone | Kalender | Workflow | Agen | Jam aktif | Agen-jam | H | Commit | Produksi (akhir) | Uji (akhir) | Skenario | Run CI penuh (lulus) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| M0 (review) | 7 Des | 1 | 25 | 0,27 | 0,96 | 0,05 | 7 | – | – | – | – |
| M1 | 7 Des | 3 | 19 | 5,61 | 9,77 | 1,0 | 50 | 29.432 | 10.133 | 53 | 4 (2) |
| M2 (+ review M1) | 7–8 Des | 4 | 51 | 8,08 | 19,70 | 1,4 | 123 (+21 review M2) | 53.776 | 21.536 | 248 | 11 (10) |
| M3 (+ review M2) | 8–11 Des (2,9 hari) | 9 | 171 | 24,17 (gabungan seluruh milestone 22,93) | 51,40 | 4,2 | 222 | 77.661 | 38.899 | 383 | 25 (19) |
| M4 (sampai titik potong) | 11 Des 09.32 – 13 Des 04.48 WIB (±1,8 hari) | 7 | 117 | 25,50 | 57,98 | 4,47 | 354 (`2db826c..feddd39`) | 114.220 | 57.786 | 535 | 11 (4) |

Angka M0–M3 dari [bench.md](bench.md) 3.2 dan [handoff-keputusan.md](handoff-keputusan.md) bagian 2, dihitung ulang
dengan skrip yang sama (selisih ≤ 0,01 jam). Jam aktif M3 24,17 adalah jumlah per workflow seperti dasar laju plan
bagian 8; workflow M3 sebagian tumpang tindih, jadi gabungan seluruh milestone 22,93. Workflow M4 berurutan, jadi
keduanya sama. Ukuran kode dihitung di `2db826c` dan `feddd39` (produksi = baris sebelum `#[cfg(test)]` pertama di
`src/`, termasuk harness `karat-difftest`). Uji Rust (`#[test]`/`#[tokio::test]`): 989 → 1.411. Spec Playwright:
5 → 14.

Keluaran M4: produksi +36.559 baris bersih, uji +18.887, skenario +152 (desk +38, read +40, write +60, www +14), spec
+9. Laju: ±8,2 ribu baris produksi per H (M3 ±5,5 ribu).

### 3.2 Per gelombang

| Workflow | Isi | Agen | Jam aktif | Agen-jam | Biaya agen | Hasil |
| --- | --- | --- | --- | --- | --- | --- |
| `wf_9e5086f3-939` | Riset tujuh area, kritik, rencana, review tiga lensa, revisi | 18 | 2,68 | 5,69 | $172 | Rencana `988e013` |
| `wf_c5a54edf-c8a` | Peluncuran pertama gelombang 1 | 1 | 0,00 | 0,00 | $0 | – |
| `wf_42a51043-8cf` | Bootstrap ORCH, B0, gelombang 1, G1 | 16 | 4,04 | 9,95 | $216 | G1 `20261211T134747Z` |
| `wf_800efa49-24f` | Review G1, gelombang 2, G2 | 28 | 4,71 | 14,73 | $355 | G2 `20261212T061211Z` |
| `wf_17e62f81-b76` | Review G2, gelombang 3, G3 | 25 | 6,56 | 14,92 | $365 | G3 `20261212T120745Z` |
| `wf_eec14750-c71` | Review G3, gelombang 4, G4 | 17 | 6,53 | 9,88 | $202 | Gladi resik `20261212T195456Z` |
| `wf_0636d90d-b18` | Persiapan, review G4, G4-fix, S18a (sampai titik potong) | 12 | 0,98 | 2,81 | $58 | {{diisi S18b:stempel: angka akhir gelombang 5 dan hasil tiga run}} |

Empat workflow terputus batas pemakaian 5 jam (handoff-keputusan.md bagian 4); token percobaan pertama ikut terhitung.

### 3.3 Per tahap terhadap perkiraan plan bagian 8

Produksi dari tabel pemantauan ambang 3× handoff gelombang (handoff-wave2 bagian 6, handoff-wave3 bagian 7,
handoff-wave4 bagian 7); agen-jam dan biaya dari skrip biaya (semua percobaan tahap, termasuk lanjutan sesudah
terputus).

| Tahap | Plan produksi | Realisasi produksi (+) | Rasio thd batas atas | Agen-jam | Biaya |
| --- | --- | --- | --- | --- | --- |
| S1 | 350–550 | 583 | 1,06× | 1,05 | $27 |
| S2 | 400–600 Rust/shell | 436 (harness) | ±1× | 1,48 | $32 |
| S3 | 1.250–1.600 | 3.835 (harness, termasuk uji di src) | 2,40× | 1,11 | $29 |
| S4 | 750–950 | 982 (harness) | 1,03× | 1,10 | $21 |
| S5a | 1.950–2.300 | 3.589 | 1,56× | 1,09 | $30 |
| S6a | 1.300–1.500 | 2.095 | 1,40× | 0,56 | $16 |
| S7 | 1.700–2.000 | 2.343 | 1,17× | 1,14 | $29 |
| S5b | 1.000–1.200 | 1.976 | 1,65× | 1,77 | $47 |
| S6b | 1.600–1.800 | 2.701 | 1,50× | 1,61 | $39 |
| S8 | 1.700–2.000 | 3.855 | 1,93× | 1,83 | $49 |
| S10 | 2.800–3.300 | 5.416 | 1,64× | 2,38 | $56 |
| S12 | 1.600–1.950 | 1.374 | 0,70× | 1,53 | $33 |
| S13 | 600–900 | 582 | 0,65× | 0,80 | $22 |
| S9 | 2.100–2.500 | 3.922 | 1,57× | 2,38 | $78 |
| S11 | 1.100–1.400 | 1.059 | 0,76× | 0,86 | $28 |
| S14 | 1.200–1.600 | 1.546 | 0,97× | 1,38 | $46 |
| S15 | 150–500 | 35 | 0,07× | 0,84 | $21 |
| S17 | 450–800 skrip + 0–600 Rust | 819 skrip + 516 Rust | 1,02× (skrip) | 2,16 | $31 |
| S16 | 300–800 | 0 (uji `oracle_methods.rs` 521 baris) | 0× | 0,68 | $15 |
| S18 | ±100 | {{diisi S18b:stempel: baris skrip S18 (ci.sh, check-m4-docs.sh) dan agen-jam S18a dan S18b}} | – | 0,23 (S18a sampai titik potong) | $7 |

Di luar tahap rencana: perencanaan 18 agen 5,70 agen-jam $173; review dan verifikasi gerbang 41 agen 7,40 agen-jam $173
(G1 $41, G2 $46, G3 $47, G4 $38, review rencana $23); agen gerbang G1–G4 12,16 agen-jam $205 (G3 $72 dan G4 $78
terbesar: jendela, gerbang flake, lima gladi resik); perbaikan G1-fix, G2-fix, G3-fix, G3-fix-h 4,49 agen-jam $115
(produksi +1.935, harness ±2.000); B0 dan B12 1,03 agen-jam $13; Persiapan dan bootstrap ORCH 1,00 agen-jam $28.

### 3.4 Perbandingan perkiraan dan proyeksi M5–M7

| Perkiraan M4 | Angka | Realisasi (sampai titik potong) | Rasio |
| --- | --- | --- | --- |
| SPEC | 2–3 minggu | ±1,8 hari kalender, 25,50 jam aktif | – |
| Gate 1 bagian 9 (revisi) | 2,5–3 H (14,3–17,1 jam aktif) | 4,47 H | 1,49–1,79× |
| Laporan M3 | tidak merevisi M4 secara terpisah (plan memakai revisi Gate 1) | – | – |
| Plan bagian 8 mentah | 4,1–5,4 H (23,4–30,8 jam); produksi ±21–27 ribu | 4,47 H; +36.559 | 0,83–1,09× waktu; 1,35–1,74× baris |
| Plan bagian 8 terkoreksi (galat M3 1,22–1,44×) | 5,0–7,6 H (28–43 jam); produksi ±26–39 ribu; ±$1.500–2.250 | 4,47 H; +36.559; $1.410 | 0,59–0,89× waktu; 0,94–1,41× baris; 0,63–0,94× biaya |
| Skenario dan spec | ±135–155 skenario + 9 spec | +152 skenario, +9 spec | sesuai |

Rasio realisasi terhadap revisi Gate 1: M3 1,7–2,1× (4,2 H vs 2–2,5 H), M4 1,49–1,79×. Proyeksi dengan faktor
1,5–1,8× atas revisi Gate 1 bagian 9, dan biaya ±$55 per jam aktif (M4: $1.410 / 25,50):

| Milestone | Revisi Gate 1 | Proyeksi | Jam aktif | Biaya setara API |
| --- | --- | --- | --- | --- |
| M5 Kustomisasi dan kolaborasi | 3–4 H | 4,5–7,2 H | ±26–41 | ±$1.400–2.300 |
| M6 Mandiri tanpa oracle | 5–6 H | 7,5–10,8 H | ±43–62 | ±$2.400–3.400 |
| M7 Hardening | berkelanjutan | per butir (daftar M7 di review G1–G4 dan K-G3-11) | – | – |

Catatan proyeksi: M6 memuat port controller dan `after_install` inti (`new-site` tanpa oracle), yang belum punya
pembanding laju; ujung atas lebih mungkin. Waktu CI yang naik per milestone (bagian 8) menambah waktu serial gerbang.

## 4. Biaya

Metode bench.md 7.7: `usage` dibaca sekali per `message.id` (kompaksi per `requestId`); harga setara API resmi dari
skill `claude-api` (cache 3 Nov 2026), Claude Opus 5.5: input $4, output $20, cache read $0,20, cache write 5 menit $5
dan 1 jam $8 per MTok; semua panggilan bermodel `claude-opus-5-5`, tanpa fast mode. Titik potong sementara
2026-12-12T21:48:50Z (`feddd39`).

| Komponen | Panggilan API | Tool call | Input | Cache write 5m | Cache write 1j | Cache read | Output | Biaya |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Workflow M4 (117 agen) | 16.645 | 17.178 | 0,03 jt | 66,63 jt | 0 | 3.805,87 jt | 13,64 jt | $1.367 |
| Orchestrator M4 (sesi utama sejak 11 Des 02.32Z) | 200 | – | 0,00 jt | 0 | 2,06 jt | 31,32 jt | 0,34 jt | $30 |
| Panggilan kompaksi M4 (`subagents/model-calls`) | 42 | – | 0,14 jt | 0,05 jt | 0 | 14,79 jt | 0,47 jt | $13 |
| **Total M4 sampai titik potong** | 16.887 | | | | | | | **$1.410** |
| M0–M3 (workflow, orchestrator, kompaksi, subagen lepas) | | | | | | | | $2.340 |

- Per milestone: M0 $27, M1 $303, M2 $635, M3 $1.265 (workflow saja, sama dengan bench.md 3.2), M4 $1.367 (workflow)
  ditambah $43 (orchestrator dan kompaksi). Subagen lepas: tidak ada di M4.
- Komposisi biaya M4: cache read ±$770 (55%), cache write ±$350 (25%), output ±$289 (20%), input ±$1.
- Angka "token subagen" orchestrator (konteks panggilan terakhir, **bukan konsumsi**): Σ per workflow M4 ±25,4 jt
  (perencanaan 5,27, gelombang 1 2,02, gelombang 2 4,12, gelombang 3 6,56, gelombang 4 4,66, gelombang 5 sampai titik
  potong 2,71), sedangkan token yang benar-benar diproses ±3.886 jt.
- Waktu mesin CI M4: 11 run penuh, ±23.766 detik (±6,6 jam mesin) ditambah 6 run tahap cepat.
- Jam review manusia: {{diisi S18b:stempel: diisi user, atau "tidak dicatat"}}.
- Tagihan langganan per akun bisa berbeda dari harga API; akun berganti dua kali pada 12 Des (handoff-keputusan.md
  bagian 4).
- Perkiraan ekor sesudah commit stempel: {{diisi S18b:stempel: perkiraan ekor S18b berlabel "perkiraan ekor"}}.

## 5. Performa (NFR-2)

Ringkasan [docs/bench.md](../bench.md); protokol `scripts/bench.sh` (`oha` 1.17.0 sha256 terpatok, O/K/O/K/O/K,
topologi a, pool 8). Angka resmi S18b: stempel `s18-20261212T225000Z`, git `af7961c` (binary HEAD kode akhir; commit
sesudahnya sampai tiga run CI hanya dokumen), sha256 binary release
`9c0a7ca3493f386552205e5d3a1df3ee5798154e226ece539e52350ce5746937`, ringkasan `docs/bench/s18-20261212T225000Z.tsv`,
data mentah `target/bench/s18-20261212T225000Z/`. Tanpa agen lain, penjaga beban 2,5 aktif (13 penundaan), body semua
titik identik, log Karat 0 respons 5xx.

| Titik | c | Oracle rps | Karat rps | K/O | p99 O / K ms |
| --- | --- | --- | --- | --- | --- |
| T1 | 1 | 292,1 | 313,6 | 1,07× | 8,14 / 6,38 |
| T1 | 8 | 725,7 | 4.360,7 | **6,01×** | 21,01 / 3,00 |
| T1 | 32 | 467,5 | 5.545,0 | 11,86× | 133,00 / 8,15 |
| T2 | 8 | 473,0 | 2.900,5 | 6,13× | 30,08 / 4,35 |
| T3 | 8 | 131,3 | 224,0 | **1,71×** | 112,43 / 51,28 |
| T4 | 8 | 669,6 | 3.876,2 | 5,79× | 21,33 / 3,33 |
| T5 | 8 | 476,4 | 3.247,7 | 6,82× | 30,98 / 3,94 |
| T6 | 8 | 250,9 | 382,0 | **1,52×** | 68,61 / 29,10 |
| T7 | 1 (n = 2.000) | 48,4 | 110,3 | 2,28× | 43,78 / **18,56** |
| T7 | 8 | 266,9 | 1.242,9 | 4,66× | 55,12 / 9,28 |
| T8 | 1 / 8 | 46,6 / 271,0 | 106,6 / 1.183,5 | 2,29× / 4,37× | 43,64 / 19,19; 53,28 / 9,67 |
| T9 | 1 / 8 | 44,6 / 256,0 | 102,0 / 1.130,8 | 2,29× / 4,42× | 45,75 / 21,15; 56,53 / 9,95 |
| T10 | 8 | 967,2 | 16.136,9 | 16,68× | 24,25 / 0,94 |

Memori Karat (VmRSS): M1 18,3 MB; M2 103,3 MB; **idle 103,3 MB**; M3 (sesudah E2E `desk-user-limited` `TARGET=karat`,
pertama kali diukur) 133,8 MB; M4 (sesudah M3 lalu `getdoctype` 246 DocType non-child) 186,5 MB.

| Kriteria `SPEC.md:461` | S18b resmi | Putusan ([bench.md](../bench.md) bagian 10) |
| --- | --- | --- |
| Throughput `GET /api/resource` ≥ 3× | T1 c = 8 6,01×, c = 32 11,86×; T2/T4/T5 5,79–6,82×; T3 1,71×; T6 1,52×; T1 c = 1 1,07× (rentang B0/S17/G3/S18b 1,01–2,44×) | Lulus untuk list baca-saja; T3 dan T6 meleset dari 3× tetapi memenuhi sasaran usulan E-20 (≥ 1,5× dengan p99 < oracle) |
| p99 `getdoc` tidak lebih lambat | T7–T9 c = 1 18,6–21,2 ms vs 43,6–45,8 ms; c = 8 9,3–10,0 ms vs 53,3–56,5 ms | Lulus |
| Memori idle < 150 MB | 103,3 MB (M3 133,8 MB; M4 kasus terburuk 186,5 MB, bukan definisi idle) | Lulus |

Angka G3 (`20261212T133213Z`, pembanding; sejalan dengan S18b):

| Kriteria `SPEC.md:461` | G3 | Putusan sementara |
| --- | --- | --- |
| Throughput `GET /api/resource` ≥ 3× | T1 c = 8 5,94×, c = 32 11,60×; T2/T4/T5 5,8–6,8×; T3 1,73×; T6 1,54× (B12 1,57×); T1 c = 1 1,01× (rentang B0/S17/G3 1,01–2,3×) | Lulus untuk list baca-saja; T3 dan T6 meleset, usulan E-20 (≥ 1,5× dengan p99 < oracle) |
| p99 `getdoc` tidak lebih lambat | T7–T9 c = 1 18–20 ms vs 44–45 ms; c = 8 9–10 ms vs 54–56 ms | Lulus |
| Memori idle < 150 MB | 99,8 MB (M4 kasus terburuk 152,1 MB, bukan definisi idle) | Lulus |

Usulan E-20 ([spec-errata.md](../spec-errata.md), usulan menunggu Gate 2, K-G4-3): kriteria 3× tetap untuk T1, T2, T4,
T5; T3 dan T6 ≥ 1,5× dengan p99 < oracle; T1 c = 1 sebagai rentang. Kandidat optimasi kecil T6 (`authz.rs:validate_auth`
tanpa cache `get_user_info`, ±3,6% sampel) dibawa ke M7 (K-G4-4).

## 6. Deviasi, errata, dan stub

Angka registri: 67 baris stub (D-4 57, diam 6, D-4+diam 4); 13 pengecualian biaya bernama (3 asal M3, 10 U4b); 43 baris DEV (DEV-1..DEV-45; DEV-26 tidak dipakai, DEV-38 cadangan U6 yang tidak dipakai).

- **Registri** ([stubs.md](../stubs.md), ADR 0003 "Keadaan akhir M4"): penutupan M3 82 baris → 67. Dihapus 28 (rekaman
  boot S-BOOT-01..13, S-BOOT-22, S-BOOT-26, S-DESK-01, S-DOC-09, S-HTTP-03/04/08/20, S-MISC-02, S-RT-01/02,
  S-WWW-01/04/07/10); baru 13 (S-AUTH-15, S-BOOT-27..30, S-DESK-02..07, S-HTTP-23, S-WWW-12). Tabel E-15 akhir (plan
  4.3): syarat (1) aturan 6 `KARAT_STUB_GATE=M4`, (1b) aturan 5, (2) aturan 7, (3) aturan 8, (3b) aturan 9 tegas;
  (4) H5/H9/H11 tegas di gerbang M4; (4b) audit G12 hijau.
- **Pengecualian biaya bernama** (ADR 0003, semuanya fail-closed D-4, diputuskan user di Gate 2): asal M3 S-DOC-13
  (Phone), S-DOC-15 (`dateutil` jalur tulis), S-DOC-20 (angka di luar i64); usulan U4b M4 S-META-09, S-QUERY-05
  (keluarga `dateutil`, `sqlparse.format`), S-QUERY-08 bagian (1), S-WWW-09 (regex Python), S-HTTP-13 (`monitor`,
  logger, replica), S-HTTP-19 (MCP), S-HTTP-21 bagian (c), S-DESK-03 bagian (1) (Excel, K-G3-2), S-DESK-06 (timsort
  campuran), S-BOOT-29 (Frappe Cloud/Pulse). U4a (S-WWW-02/04) di-port, bukan pengecualian.
- **Baris permanen E-21**: S-WWW-02 (sebagian), S-WWW-12, S-QUERY-07, S-QUERY-08 (bagian 2), S-DOC-08 (Flow), S-PERM-01
  (hook Flow*).
- **Deviasi baru M4** ([deviations.md](../deviations.md)): website DEV-31 (path di luar M4-D7 D-4 permanen, merujuk
  S-WWW-12), DEV-32 (HTML website tidak di-cache); realtime DEV-33 (`doc_viewers` per proses), DEV-34 (Flow/esbuild
  socket), DEV-41 (`get_user_info` tanpa secret); berkas DEV-35 (crate `image`), DEV-36 (PDF/ZIP), DEV-39 (`node_modules`
  daftar izin), DEV-42 (berkas privat hanya `file_url` persis, keamanan), DEV-44 (rollback unggahan); aksi massal DEV-37
  (Error Log gaya Karat); pipeline DEV-40 (transaksi oracle yang bocor tidak ditiru); boot DEV-43 (ambang kedalaman
  Custom Icon); query DEV-45 (masker menurut kolom sumber untuk alias, keamanan, K-G4-1). Diperluas: DEV-13, DEV-29,
  DEV-35, DEV-36. DEV-38 (cadangan U6) tidak dipakai karena U6 menerima tiruan.
- **Errata** ([spec-errata.md](../spec-errata.md)): E-1..E-21. Baru M4: E-16 (FR-DESK-5 `validate_link_and_fetch`),
  E-17 (FR-DESK-6 Sidebar/Custom Sidebar/Dock), E-18 (tafsir syarat 4 E-15), E-19 (himpunan FR-API-8), E-21 (jangkar
  permanen), semuanya usulan menunggu Gate 2 (U2); E-20 (NFR-2) usulan menunggu Gate 2 (K-G4-3). Catatan E-15: kelas
  guard di kolom "Kelas" `docs/stubs.md`, tabel ADR 0003 hanya merujuk (R14).
- **5xx tiruan oracle (E-18)**: 534 langkah di 143 skenario, daftar per skenario dan nomor langkah di
  [handoff-wave4.md](handoff-wave4.md) bagian 6, identik di lima gladi resik G4. Suite `desk/`: 33 langkah tiruan di 7
  dari 55 skenario (warisan M1–M3: `desk/route_history` 11, `desk/savedocs_shadow_keys` 7, `desk/savedocs_errors` 4,
  `desk/savedocs_link_types` 4, `desk/savedocs_numbers` 4, `desk/savedocs_db_errors` 2, `desk/savedocs_datetime_types`
  1); langkah 5xx asal M4 dipindah ke `read/desk_5xx`. 501 Karat 9, semuanya skenario berlabel M5 di luar gerbang
  (`read/filter_shape/between_non_ascii`, `read/perm/if_owner_shared`, `read/perm/website_shared`,
  `write/guard/review_global_search_child`, `write/naming/review_dnr_sanitize_column_upper`,
  `write/www/login_footer_topbar#1`); 5xx khusus Karat 0. Konfirmasi dari tiga run penutupan: {{diisi S18b:stempel: daftar 5xx tiga run penutupan sama atau berbeda}}.
- **Bug upstream yang ditiru**: entri keamanan A-6 review G3 dipindah menjadi DEV-45 (K-G4-1, G4-fix).

## 7. Mutu

### 7.1 Review adversarial (M4-D20)

| Gerbang | Daftar periksa (checked) | Temuan | Putusan | Severity | Milestone | Unchecked dibawa |
| --- | --- | --- | --- | --- | --- | --- |
| G1 | 58 (58) | 26 | 25 CONFIRMED, 1 REJECTED | 2 major (harness lulus palsu), 24 minor | 20 M4, 6 M7 | – |
| G2 | 67 (66) | 21 | 20 CONFIRMED, 1 REJECTED | 6 major (abort, bom dekompresi, zip, PDF, gambar, batas body), 15 minor | 12 M4, 9 M7 | C13 → G3 |
| G3 | 63 (62) | 20 | 18 CONFIRMED, 2 REJECTED | 4 major (A-6 mask alias, B-4 PDF, C-1 soup abort, D-1 L1 meta), 16 minor | 16 M4, 4 M7 | C5 → G4 |
| G4 | 41 (35) | 22 | 22 CONFIRMED | 4 major (A-1 "Optimize" File 501, B-1/B-2 pemindai PDF, D-1 jalur DEV-45), 18 minor | 16 M4, 6 M7 | 6 → review pembuka M5 |

Tidak ada temuan blocker di keempat gerbang; temuan M4 diperbaiki agen `G<n>-fix` paralel (status per temuan di
`docs/m4/review-g1..g4.md` bagian "Status perbaikan"; G4-fix ([handoff-g4fix.md](handoff-g4fix.md), [review-g4.md](review-g4.md) bagian 5): keempat temuan major diperbaiki, yaitu A-1 (`File.optimize_file` di-port, `b750766`, `2a2392c`), B-1 dan B-2 (pemindai PDF fail-closed dan linear, `feddd39`), D-1 (jalur DEV-45 lewat satu titik `exec.rs:mask`, `f55e7d7`); C-1 (`forbid` realtime sejak ack CONNECT, `ba628e5`), A-2 (S-WWW-12 per bagian), D-2, D-3, dan D-7 diperbaiki; D-8 sebagian (data mimetypes di `THIRD_PARTY_NOTICES.md`, kebijakan notice lewat draf ADR 0006); C-2 dan C-5 bersama S18a (`c1165e2`, `b08492a`); D-4, D-5, D-6, D-9 oleh S18 (anotasi D-4 plan 5.3 dan `realtime.md` oleh G5 `af7961c`); B-3..B-6, C-3, C-4 tetap M7. Skenario baru/berubah G4-fix diverifikasi di jendela S18b `S18-final` (bagian 13): self-check oracle berpemulihan `write/file/optimize_file` `--repeat 2` 2/2, oracle vs Karat berpemulihan 11 skenario 11/11 lulus (87 PASS, 10 DEV-45).)
Jumlah temuan per gerbang 26/21/20/22 tidak turun (M3 L1 13/11/11/13), karena setiap gerbang meninjau kode gelombang
baru, bukan kode yang sama; aturan berhenti berbasis cakupan (satu putaran per lensa) membatasi biaya review menjadi
±$38–47 per gerbang. Temuan berulang: pemindai PDF (G2 C-3, G3 B-4, G4 B-1/B-2) dan port BeautifulSoup (G3 C-1, G4
B-4/B-5) adalah area masukan eksotis yang paling sering kembali; keduanya punya butir M7.

K32 (sisa 22 butir review L1 M3): 12 butir M4 (5 tutup administratif) dikerjakan S15 dan tahap terkait dengan ±17
skenario `review_*`, 10 butir M7 (M4-D16).

### 7.2 Run CI gagal per penyebab

11 run penuh di M4, 4 lulus (G1, G2, G3, gladi resik G4 run 5). Tujuh yang gagal:

| Run | Tahap | Penyebab | Perbaikan |
| --- | --- | --- | --- |
| `20261211T131807Z` (G1) | difftest | Normalizer nama hash di dbdiff penuh (G1-INT-1) | G1-fix (K-G1-4) |
| `20261212T112930Z` (G3) | e2e-karat | Bug runner paralel (`ALLOW_KARAT_DEV`) | G3 |
| `20261212T124529Z` (G3, pembanding serial) | rust | `ci-parallel-test.sh` mewarisi `CI_SERIAL=1` | G3 `74562d8` |
| `20261212T164134Z` (G4 run 1) | difftest | Transport socket.io oracle, DEV-37 di dbdiff penuh, nama File seluruhnya angka | G4 `0f27478`, `e3cd498`, `7eae85f` |
| `20261212T173313Z` (G4 run 2) | difftest | Nama hash Activity Log seluruhnya angka di dbdiff penuh | G4 `1682332` |
| `20261212T182029Z` (G4 run 3) | difftest | Nama File seluruhnya angka di `?fid=` teks | G4 `4fd162c` |
| `20261212T190627Z` (G4 run 4) | difftest | Urutan rencana MariaDB tanpa `ORDER BY` (`read/bench/points`) | G4 `65affbf` (`isolation: reset`) |

Semua kegagalan adalah nondeterminisme lingkungan/harness atau bug runner, bukan perilaku Karat; tidak ada skenario
yang dilewati atau dilonggarkan (perbaikan dengan bukti struktural setara K29).

### 7.3 Nondeterminisme yang ditemukan

Nama hash acak yang kebetulan seluruhnya angka (File ±0,9% per berkas, nama ber-awalan waktu ±8,9e-6), urutan rencana
optimizer MariaDB untuk query tanpa `ORDER BY`, galat transport loopback socket.io oracle saat CONNECT, flake login
paralel Playwright di oracle (dikunci `flock`), dan sesi oracle yang tertinggal dari skenario Guest yang login (E-1
review G3). Batas yang tersisa dicatat di handoff-wave4.md bagian 8 butir 6.

## 8. Waktu CI

Anggaran M4-D3: `ci.sh full` ≤ 35 menit. Durasi dinding (detik):

| Run | oracle | rust | e2e-oracle | audit | difftest (self-check + oracle vs Karat) | e2e-karat | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| G1 `20261211T134747Z` (M3) | 8 | 104 | 94 | 3 | 1.356 (512 + 795) | 195 | 1.760 (29,3 menit) |
| G2 `20261212T061211Z` (M3) | 9 | 125 | 128 | 3 | 1.677 (674 + 954) | 133 | 2.075 (34,6 menit) |
| G3 `20261212T120745Z` (M3, e2e-karat paralel) | 8 | 121 | 127 | 2 | 1.950 (834 + 1.069) | paralel | 2.242 (37,4 menit) |
| G4 run 5 `20261212T195456Z` (M4, rust ‖ e2e-oracle, difftest ‖ e2e-karat) | 7 | 173 | paralel | 4 | 2.267 (973 + 1.245) | paralel | **2.488 (41,5 menit)** |

Kenaikan G3 → G4 (+246 detik) hampir seluruhnya `difftest`: skenario M4 masuk segmen dbdiff penuh sebelum reset (31
segmen, G3 11) dan `read/bench/points`/`points_limited` menjadi `isolation: reset`. Paralelisasi K-G2-10 dan K-G3-6
sudah dipakai. **Diterima untuk penutupan M4 tanpa memotong suite (K-G4-2).** Usulan untuk keputusan Gate 2:

1. Anggaran baru 45 menit untuk gerbang M4/M5 (realistis dengan suite sekarang plus pertumbuhan M5), dievaluasi ulang
   di setiap penutupan milestone; atau
2. optimasi di awal M5 tanpa mengurangi cakupan, misalnya pemulihan DB pristine sekali per segmen dbdiff (bukan per
   skenario `reset`) dan pembagian sisi Karat oracle vs Karat ke dua proses/DB. Perkiraan hemat ±5–8 menit; butuh ADR
   karena menyentuh harness bersama dan jendela oracle.

Tiga run penutupan S18b memakai suite penuh yang sama: {{diisi S18b:stempel: durasi tiga run per tahap}}.

## 9. Beda dari SPEC

- **Promosi controller lebih awal dari jadwal SPEC** (M4-D18, ADR 0004 D+): Report `Ported` sempit untuk Report
  Builder non-standar (SPEC M6 `SPEC.md:412`); controller Comment sempit diperluas ke Attachment/Attachment Removed
  (SPEC M5 `SPEC.md:411`); Number Card dan Dashboard Chart `Internal(Load)`, Dashboard Settings (buat), List View
  Settings `Plain`, Error Log `Internal` (sisip dari aksi massal), Notification Settings (sisip saat boot user baru).
  File `Ported` sesuai jadwal (`SPEC.md:410`).
- **Teks SPEC yang dikoreksi lewat errata**: E-16 (`validate_link_and_fetch`), E-17 (Sidebar, bukan Workspace Sidebar),
  E-18 (5xx tiruan), E-19 (himpunan endpoint wajib-POST), E-20 (angka NFR-2), E-21 (jangkar permanen).
- **Website** (U3): hanya halaman minimum (`SPEC.md:74`); path website lain dijawab D-4 (S-WWW-12, DEV-31). Review G4
  A-2 mencatat bahwa S-WWW-12 dulu mencap `/update-password`, `/printview`, dan `/qrcode` sebagai permanen walaupun
  riset menempatkannya di M5–M7. G4-fix (`b750766`) memecah S-WWW-12 per bagian: (a) `/update-password` M5
  (`SPEC.md:357`); (b) PrintPage, `/printview`, `/printpreview` M6 (`SPEC.md:361`) dan `/confirm_workflow_action` M6
  (`SPEC.md:359`); (c) `/qrcode`, `/third_party_apps`, `/complete_signup` M7 (`SPEC.md:81`); (d) sisanya
  `Permanen (SPEC.md:74)`. Halaman ber-FR (ganti password, print view, 2FA/OAuth) kini ber-milestone, bukan non-goal;
  `/me` (M4) menautkan `/update-password` (M5) dan `/third_party_apps` (M7) yang sementara menjawab D-4. Ini menyimpang
  dari tabel ID stub ORCH (S-WWW-12 seluruhnya permanen); bila ORCH/user tetap ingin permanen, U3 diperluas (bagian 11).
- **NFR-2**: pembanding oracle apa adanya (U7); Karat build release, pool 8 (K18).
- **Widget workspace (K-a)** masuk M4 walaupun SPEC tidak menyebutnya, karena workspace user biasa memuatnya (FR-DESK-2).

## 10. Risiko dan batas yang diketahui

- **Risiko realtime yang diterima (U6)**: `list_update` membocorkan nama dokumen ke subscriber yang hanya punya read
  level DocType; socket tetap di room lama setelah logout sampai terputus. Ditiru dari upstream; DEV-38 cadangan bila
  user menolak.
- **Keamanan upstream yang tidak ditiru** (kandidat GHSA): DEV-25 (`update_child_table`), DEV-42 (berkas privat lewat
  varian huruf `file_url`), DEV-45 (nilai ber-mask lewat alias, termasuk jalur `frappe.client.get_value` v1/v2,
  `/api/v2/document`, dan `reportview.get_list` menurut review G4 D-1).
- **My Settings / `active_sessions`** (K-G2-8): child table virtual tidak di-port; spec tidak membukanya (S-DOC-16).
- **K-b editor navigasi** tetap S-HTTP-02 (M6); `doc_viewers` per proses (DEV-33).
- **Batas harness** (handoff-wave4.md bagian 8 butir 6): galat transport socket.io oracle di luar CONNECT tidak terlihat
  klien; dua nama hash seluruhnya angka di posisi sama tetap literal; `read/bench/points` dan `read/bench/points_limited`
  TIDAK-DIJALANKAN di oracle hidup tanpa pemulihan.
- **Ketidakstabilan baseline oracle dan T1 c = 1** (governor CPU, beban host); T6 peka fsync disk root yang dipakai
  layanan produksi.
- **Disk root** ±11–12 GB bersama layanan produksi; build release hanya di `/mnt`.
- **Area masukan eksotis** (pemindai PDF, port BeautifulSoup) kembali muncul di setiap review; sisa M7.

## 11. Keputusan user yang menunggu

| Butir | Isi | Usulan / status |
| --- | --- | --- |
| U1–U7 | Fixture v4, errata U2, lingkup website, U4a, U4b, dependency berkas (U5), risiko realtime (U6), pembanding NFR-2 (U7) | Diputuskan ORCH atas delegasi ("pilihkan yang terbaik"), menunggu konfirmasi user (K-G4-5) |
| E-14, E-15 | Enkripsi Password di M3; tafsir acceptance 3 (ADR 0003 B+) | Menunggu user sejak M3; E-15 menentukan status acceptance 3 |
| E-16..E-19, E-21 | Errata U2 | Usulan, menunggu Gate 2 |
| E-20 | Angka NFR-2 untuk T3 dan T6 (≥ 1,5× dengan p99 < oracle), T1 c = 1 sebagai rentang | Usulan, menunggu Gate 2 (K-G4-3) |
| Pengecualian S-DOC-13/15/20 | Pengecualian biaya bernama asal M3 | Menunggu Gate 2 |
| U4a | Footer dan top bar di-port (S-WWW-02/04) | Menunggu konfirmasi |
| U4b | 10 pengecualian biaya bernama usulan M4 (bagian 6), sehingga total 13 dengan asal M3 | Menunggu Gate 2; yang ditolak di-port |
| U6 | Risiko realtime diterima | Menunggu konfirmasi |
| K-G2-8 | `active_sessions`/My Settings tidak di-port | Butir keputusan: port di M5 atau tetap batas diketahui |
| GHSA | Laporan ke upstream untuk DEV-25 (`update_child_table`), DEV-42 (berkas privat lewat varian huruf `file_url`), DEV-45 (nilai ber-mask lewat alias; jalur paling langsung `frappe.client.get_value` v1 dan v2 dengan `fieldname=["masked_note as m"]`, satu dokumen per panggilan lewat `filters`; juga `get_list`, `/api/resource`, `/api/v2/document`, `reportview.get`/`get_list`/`export_query` termasuk baris total, `get_group_by_count`, dan agregat `{"MAX": field}`). B-1/B-2 review G4 (pemindai PDF) adalah bug Karat, bukan kandidat GHSA (handoff-g4fix.md "Registri") | Menunggu user (K-G3-12, K-G4-1) |
| Waktu CI | 41,5 menit > anggaran 35 menit | Diterima untuk M4 (K-G4-2); pilihan anggaran baru atau optimasi M5 (bagian 8) |
| Review G4 A-2 | Perluasan U3 bila semua TemplatePage ingin permanen | Keputusan ORCH/user; G4-fix memperbaiki jangkar sesuai riset |
| Review G4 D-8 | Kebijakan notice untuk port kode non-Frappe (bs4, CPython, pypdf) di `THIRD_PARTY_NOTICES.md` | Keputusan ORCH |
| Push | Push ke remote | Menunggu user |
| Tindakan manual | Pembersihan artefak yang ditolak izin sesi agen (bagian 12) | Menunggu user (K-G4-6) |

## 12. Tindakan manual user

Penghapusan berikut ditolak izin sesi agen; agen tidak mencari jalan pintas (K-G4-6):

- container `karat-m4-s02-fx-redis` (dari S2, masih berjalan);
- `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target` (target spike S4);
- `/tmp/commit-own-test.02292V` dan direktori kerja `/tmp/commit-own-test.*` lain (11–13 Des, 15 direktori saat S18a,
  termasuk `Hf0WGB` dari run S18a; `scripts/commit-own-test.sh` sengaja tidak menghapus direktori kerjanya);
- scratch tahap di `/tmp/claude-1001/s/655688306844/scratchpad/`: `m4-s16`, `m4-b12`, `m4-review-g3`, `m4-g3fixh`,
  `m4-orch` (termasuk repo uji `cot*`), `m4-g3fix`, `m4-gate4`, `m4-g4rc`, `m4-s18/mut` (salinan skrip uji mutasi
  S18a), dan sisa tahap gelombang 5
  ({{diisi S18b:stempel: daftar akhir scratch gelombang 5 yang tidak bisa dihapus}});
- target release `/mnt/01DBBA1D2B3C1F60/karat-release` **disimpan** sampai Gate 2 diputuskan (plan 3.2 S18).

## 13. Stempel penutupan

Diisi S18b (M4-D23 c):

- HEAD kode akhir (`rev_ci`): {{diisi S18b:stempel: hash}}
- Tiga run `KARAT_MILESTONE=M4 scripts/ci.sh full` berturut-turut (baris `gerbang` dan tahap di
  `target/ci/history.tsv`): {{diisi S18b:stempel: tiga stempel dan hasil}}
- Bench resmi: {{diisi S18b:stempel: stempel s18-<stamp> dan sha256 binary}}
- Commit stempel: {{diisi S18b:stempel: hash commit stempel}}; `git diff --name-only <rev_ci>..HEAD` (hanya `docs/`,
  `CHANGELOG.md`, `CLAUDE.md`): {{diisi S18b:stempel: daftar path}}
- `scripts/ci.sh rust` untuk HEAD akhir (termasuk `scripts/check-m4-docs.sh` mode final): {{diisi S18b:stempel: stempel}}
- Titik potong biaya: stempel UTC commit stempel {{diisi S18b:stempel: waktu UTC}}
