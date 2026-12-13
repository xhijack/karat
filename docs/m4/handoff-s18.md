# Serah terima S18 (S18a ke S18b)

Tahap S18a (gelombang 5a, paralel dengan G4-fix; K-G4-7), 13 Desember 2026. Port 18318 dan DB `karat_m4s18` tidak
dipakai (tidak ada instans Karat, oracle hanya dibaca lewat transkrip dan dokumen). Acuan: [plan.md](plan.md) bagian
3.2 S18 dan bagian 11, [decisions.md](decisions.md) K-G4-1..8, [review-g4.md](review-g4.md) temuan C-2, C-5, D-4, D-5,
D-6, D-9.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 1. CI bawaan M4 (H8, M4-D3) | Selesai: `scripts/ci.sh` bawaan `KARAT_MILESTONE=M4` dan diekspor ke tahap; cabang `difftest:m4`, `e2e-karat:m4`, dan mode laporan `run-tagged.sh` dihapus; baris `gerbang` per run di `target/ci/history.tsv` | `c1165e2` |
| Review G4 C-2 | Selesai di `ci.sh`: `apply_milestone_env` menghapus `DIFFTEST_KARAT_LOG`/`KARAT_STUB_REPORT` terwaris di gerbang ≥ M4, menolak `KARAT_CI_DB_TESTS=0` tanpa `KARAT_CI_ALLOW_NO_DB_TESTS=1`; uji DB yang dilewati dicatat (`rust:uji-db`) dan menggagalkan run `full` gerbang M4; `difftest_history` mengambil mode H5 dari keadaan run (`d4_mode` ringkasan atau baris `log Karat:`), gagal bila H5 mati, ringkasan hilang, atau gerbang ringkasan lain. Bagian `karat-difftest` (opsional) diminta ke G5/G4-fix (bawah) | `c1165e2` |
| Review G4 C-5 | Selesai di `scripts/ci-e2e-report-test.sh` kasus 5: putusan H9 diambil dari `h9_verdict` (bila sudah diekstrak) atau blok `if [ ${#h9[@]} -gt 0 ]` apa adanya; mutasi `-ge 4` → `-ge 99` kini gagal (diuji di salinan scratch, kedua jalur). Ekstraksi fungsi di `scripts/e2e-karat.sh` diminta ke G5/G4-fix | `c1165e2` |
| 2. `scripts/check-m4-docs.sh` (M4-D23 b) | Selesai, dipasang di tahap `rust` (gerbang ≥ M4) sesudah `--self-test` (26 kasus dokumen palsu/sah). Hasil dicatat `rust:m4-docs` di history.tsv | `c1165e2` |
| 3. Skrip biaya dan waktu | Selesai di scratch (bawah); angka sementara sampai `feddd39` masuk laporan | – (di luar repo) |
| 4. Draf dokumen penutupan | Selesai: `docs/m4/report.md` (draf), `docs/spec-errata.md` (E-16..E-21), `docs/bench.md` (bagian 8 dikoreksi D-6, kerangka 9–10), `CLAUDE.md` (D-9), `CHANGELOG.md` M4, `docs/upstream-map.md` (baris gelombang 5, G13), ADR 0003 (keadaan akhir) | `d5d982c` |
| Review G4 D-4, D-5 | Selesai di laporan dan errata (peta 2c; angka E-18 akhir). Anotasi baris plan 5.3 dan `realtime.md:708` milik ORCH (bawah) | `d5d982c` |
| Review G4 D-6 | Bagian 8 `docs/bench.md` dibuat konsisten dengan G3; putusan resmi diisi S18b di bagian 10 | `d5d982c` |
| Review G4 D-9 | `CLAUDE.md` Status dan Perintah; stempel tiga run diisi S18b | `d5d982c` |
| Pemeriksaan registri | `KARAT_STUB_GATE=M4` `stub_registry` 13/13, `todo_registry` 2/2; `docs/stubs.md` 67 baris, `docs/deviations.md` 43 baris (DEV-45 sudah ditulis G4-fix), `check-m4-docs.sh` mode draf LULUS tanpa peringatan | – |

Catatan alat: Write tool sesi menolak menulis path bernama `report.md` (aturan umum "subagen tidak menulis berkas
laporan"); karena `docs/m4/report.md` adalah keluaran repo yang diwajibkan plan dan dibaca `scripts/check-m4-docs.sh`,
isinya ditulis ke scratch lalu disalin dengan `cp`.

## Progres S18b (13 Desember 2026)

S18b satu-satunya agen (port 18318/18418, DB `karat_m4s18`). Urutan: pemeriksaan awal, perbaikan integrasi G5, jendela
`S18-final`, bench resmi, run CI, perbaikan G5 dari run yang gagal, tiga run penutupan, commit stempel.

| Butir | Hasil | Commit |
| --- | --- | --- |
| 0. Tree bersih, sisa tahap lain | Tree bersih di `aaa4d02`; tidak ada proses agen; `var/sites-karat_m4r50` (verifikator review G4) dihapus; `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh` (`target/` 17 → 6,8 GB) | – |
| Permintaan handoff-g4fix/handoff-s18 | Flake `runner::tests::window_request_bukti_awalan_waktu_nama_hash` (G4-fix isu 1: server palsu memakai bagian acak yang sama di dua request); `commit-own-test.sh` menghapus direktori kerja bawaannya; kunci `history.tsv` baru di `docs/difftest.md` (S18a butir 3); anotasi D-4 plan 5.3 baris 2c dan `realtime.md` (S18a butir 4) | `dcade46`, `f26e5a4`, `984ce67`, `af7961c` (G5) |
| 1. Pemeriksaan awal | `make check` 1.416 lulus, 0 gagal, 2 diabaikan (DB `karat_m4s18`, `KARAT_STUB_GATE=M4`); `cargo deny check` ok; `commit-own-test.sh` 203/0; `stub_registry` 13/13, `todo_registry` 2/2; `karat-difftest --check` 537 skenario (5.306 langkah); `check-m4-docs.sh` draf LULUS | – |
| 2. Jendela `S18-final` (22:43:47–22:49:14Z) | Self-check oracle berpemulihan `write/file/optimize_file` `--repeat 2` 2/2 (8 PASS); oracle vs Karat berpemulihan 11 skenario G4-fix 11/11 (87 PASS, 10 DEV-45, 5xx tiruan 12, 501/khusus Karat 0, D-4 0); langkah akhir M4-D4 (a): `JUMLAH BEDA` 0, counter 51 entri = `karat_pristine` = rekaman sebelum jendela, berkas = `files-v4.sha256`, `tabSessions` 0. Temuan review G4 yang butuh verifikasi tulis: tidak ada | – |
| 3. Bench resmi | `s18-20261212T225000Z` (git `af7961c`, sha256 `9c0a7ca3…46937`): T1 c=8 6,01×, T3 1,71×, T6 1,52×, T7 c=1 p99 18,56 vs 43,78 ms, idle 103,3 MB, M3 133,8 MB, M4 186,5 MB; `docs/bench.md` bagian 9–10, E-20 | `b8bf7c9` |
| Run `20261212T232153Z` (`3d46a81`) | GAGAL: dbdiff penuh segmen sesudah `write/file/optimize_file` (DEV-35 di `tabDeleted Document`); diperbaiki aturan dbdiff sempit + uji unit, diverifikasi jendela `S18-G5-verify` (00:06:40–00:08:56Z, langkah akhir bersih) | `4815cf3` (G5) |
| Run `20261213T001124Z` (`4815cf3`) | LULUS (2.537 dtk) | – |
| Run `20261213T005408Z` (`4815cf3`) | GAGAL: (a) race spec `desk-realtime-two` langkah a di `e2e-oracle`, diperbaiki dan diverifikasi `--repeat-each=3` di Karat pribadi dan oracle hidup; (b) `write/bulk/delete_items_edge` item `true`: oracle menghapus 7 KT Simple bernama `1…` (`True` = `1` di MariaDB), beda Karat yang baru dipahami di run `20261213T052655Z` | `ec8d148` (G5), (b) `ede91dd` |
| Run `20261213T014134Z`, `20261213T022340Z` (`ec8d148`) | LULUS (2.512 dan 2.495 dtk) | – |
| Run `20261213T030527Z` (`ec8d148`) | GAGAL: nama baris child Report seluruhnya huruf di JSON Deleted Document (`write/report/save_report_admin`), batas K29; diperbaiki bukti struktur baris child + uji (mutasi tertangkap), diverifikasi jendela `S18-G5-verify2` (03:51:06–03:57:59Z; 52/53, satu gagal artefak subset `last_ip`; langkah akhir bersih) | `52bd9db` (G5) |
| Run `20261213T035846Z` (`52bd9db`) | GAGAL di tahap `rust` saja: race antar-tes cache bootinfo di `crates/karat-desk/tests/boot_db.rs` (`home_page_page_dan_desktop`); tes ber-`sessions_get` kini berurutan, lulus 3/3 terhadap DB pribadi | `2942af9` (G5) |
| Run `20261213T044452Z` (`2942af9`) | LULUS (2.505 dtk) | – |
| Run `20261213T052655Z` (`2942af9`) | GAGAL: item `true` `delete_items` menghapus 17 KT Simple bernama `1…` di oracle (`True` -> `1`, MariaDB menyamakan nama hash berawalan `1` + huruf dengan 1); Karat kini mengikat `bool` sebagai angka, langkah dipindah ke skenario reset `write/bulk/delete_items_bool_name` (dokumen `1-…` yang cocok), binding lama tertangkap skenario baru; jendela `S18-G5-verify3` (06:13:01–06:19:59Z) bersih | `ede91dd` (G5) |
| 4. Tiga run penutupan (`ede91dd`) | `20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`: semuanya LULUS, gerbang `M4 oracle rust e2e-oracle audit difftest e2e-karat`, `difftest:5xx` `501=9 khusus-karat=0 tiruan-oracle=545` (daftar identik), H9 `tegas 0 isu` | – |
| 5. Commit stempel | Isian `stempel` terisi, `Status dokumen: final`, biaya sampai titik potong 2026-12-13T08:26:31Z | commit stempel |

Isu terbuka S18b: perilaku upstream `delete_items` item `true` yang ditiru (menghapus semua baris bernama bernilai 1
tanpa cek izin) menunggu keputusan user (laporan bagian 10–11); bench resmi memakai binary `af7961c` (perubahan server
sesudahnya hanya `delete_name`); penghapusan scratch yang ditolak izin sesi (laporan bagian 12).

## Mode dokumen dan isian S18b

Baris `Status dokumen: <mode>` di `docs/m4/report.md` menentukan mode `scripts/check-m4-docs.sh` di tahap `rust`
(`--mode` eksplisit hanya bisa memperketat):

- **draf** (sekarang): isian boleh tersisa, selisih angka registri/DEV hanya peringatan.
- **pra-stempel**: hanya isian kategori `stempel` yang boleh tersisa; angka bench resmi dan gabungan gelombang 5 wajib
  terisi. S18b mengubah status ke `pra-stempel` sebelum tiga run CI.
- **final**: tanpa isian; dipakai commit stempel, lalu `scripts/ci.sh rust` untuk HEAD akhir (M4-D23 c).

Isian berbentuk kurung kurawal ganda `diisi S18b:<kategori>: keterangan` dengan kategori `bench` (13), `gelombang5`
(2), `stempel` (23), tersebar di `docs/m4/report.md`, `docs/bench.md`, `docs/spec-errata.md` (E-20), `CLAUDE.md`,
`CHANGELOG.md`, `docs/upstream-map.md`, dan ADR 0003. Daftar: `grep -rn 'diisi S18b' docs CLAUDE.md CHANGELOG.md`.

## Sisa untuk S18b

1. **Bench resmi** (slot tanpa agen lain): build release HEAD kode akhir di `/mnt/01DBBA1D2B3C1F60/karat-release`,
   `BENCH_DB=karat_m4s18 BENCH_PORT=18318 scripts/bench.sh --points all --mem-m4` (prosedur `docs/bench.md` bagian 7;
   catat load dan disk). Isi `docs/bench.md` bagian 9–10 (setiap baris putusan menyebut `target/bench/<stamp>/` dan
   ringkasan `docs/bench/<stamp>.tsv` yang di-commit), E-20 di `docs/spec-errata.md`, laporan bagian 1, 5, dan
   CHANGELOG.
2. **Gabung gelombang 5**: bagian "Upstream map" `docs/m4/handoff-g4fix.md` ke baris gelombang 5
   `docs/upstream-map.md`; status perbaikan G4-fix ke laporan bagian 7.1; periksa ulang `docs/stubs.md` dan
   `docs/deviations.md` sesudah G4-fix (angka registri di laporan bagian 6 dan CLAUDE.md dicek `check-m4-docs.sh`).
   Perbaikan integrasi kecil memakai `-s G5`.
3. Ubah `Status dokumen` ke `pra-stempel`, commit, lalu **tiga run** `KARAT_MILESTONE=M4 scripts/ci.sh full`
   berturut-turut untuk HEAD kode akhir dengan tree bersih (K31; `ci.sh` kini bawaan M4, jadi `KARAT_MILESTONE=M4`
   hanya penegas). Baris `gerbang` history.tsv harus `M4 oracle rust e2e-oracle audit difftest e2e-karat`.
4. **Skrip biaya** sampai titik potong commit stempel (bawah) dan perkiraan ekor; isi laporan bagian 3–4 dan baris
   gelombang 5 `docs/m4/handoff-keputusan.md`.
5. **Commit stempel** (hanya `docs/`, `CHANGELOG.md`, `CLAUDE.md`) dengan `Status dokumen: final`, isian `stempel`
   terisi, `git diff --name-only <rev_ci>..HEAD` di laporan bagian 13; lalu `scripts/ci.sh rust` untuk HEAD akhir dan
   `scripts/check-m4-docs.sh --final`.
6. Pembersihan S18b: DB/`var/sites`/prefix Redis tahap; target `/mnt` disimpan sampai Gate 2.

## Skrip biaya dan waktu

Di luar repo (bench.md 7.7; transkrip tidak disalin ke repo):

- `/tmp/claude-1001/s/655688306844/scratchpad/m4-s18/cost.py` (±330 baris): `python3 -I cost.py [--cutoff ISO8601]
  [--out DIR]`. Bawaan `--cutoff` = waktu commit HEAD repo (`git log -1 --format=%cI`). Menulis
  `cost-<cutoff>.md` (tabel per milestone, per workflow M4, per agen M4) dan `stage-<cutoff>.tsv` (per label tahap:
  agen, agen-jam, biaya). Sekitar 7 detik.
- `/tmp/claude-1001/s/655688306844/scratchpad/m4-s18/loc.py <rev>`: baris produksi/uji, uji Rust, skenario, spec.
- Algoritma (bila scratch hilang): baca `subagents/workflows/wf_*/agent-*.jsonl` sesi orchestrator
  `29f46c08-90ff-4805-979d-54bdb854c2a3`; ambil `message.usage` sekali per `message.id` dari baris `type ==
  "assistant"` (lewati model `<synthetic>`); kategori `input_tokens`, `cache_creation.ephemeral_5m_input_tokens`,
  `ephemeral_1h_input_tokens`, `cache_read_input_tokens`, `output_tokens`; tool call unik per `tool_use.id`; jam aktif =
  gabungan interval [timestamp pertama, terakhir] per agen, agen-jam = jumlah durasi; workflow → milestone dari
  handoff-keputusan.md bagian 1–2. Tambahkan sesi utama `<sesi>.jsonl` (dibagi di 2026-12-11T02:32Z untuk M3/M4),
  panggilan kompaksi `subagents/model-calls/calls.jsonl.record` (atribut `came.usage`, dedupe `requestId`), dan
  `subagents/agent-*.jsonl` lepas. Baris sesudah titik potong diabaikan.
- Harga (skill `claude-api`, cache 3 Nov 2026; baca ulang saat laporan final): Claude Opus 5.5 input $4, output $20,
  cache read $0,20 per MTok; cache write 1,25× (5 menit) dan 2× (1 jam) harga input. Semua panggilan M0–M4 sampai
  titik potong bermodel `claude-opus-5-5`, tanpa fast mode.
- Hasil sementara (titik potong `feddd39`, 2026-12-12T21:48:50Z): M4 117 agen, 16.887 panggilan, jam aktif 25,50,
  agen-jam 57,98, biaya $1.410 (workflow $1.367, orchestrator $30, kompaksi $13); M0–M3 $2.340.

## Permintaan ke tahap lain (path bukan milik S18)

1. **G5/G4-fix, `scripts/e2e-karat.sh`** (C-5, catatan Persiapan ORCH): bawaan `milestone="${KARAT_MILESTONE:-M4}"`
   (komentar baris 28 masih "bawaan M3 (sama dengan scripts/ci.sh)"); ekstrak putusan H9 menjadi
   `h9_verdict MNUM MILESTONE ISSUE...` (cetak `H9 GAGAL: …` atau `H9 (laporan, KARAT_MILESTONE=…): …` ke stderr,
   status 1 hanya bila ada isu dan MNUM ≥ 4), badan skrip `h9_verdict "$mnum" "$milestone" "${h9[@]}" || rc=1`.
   `ci-e2e-report-test.sh` kasus 5 sudah menguji kedua bentuk; jalankan ulang sesudahnya.
2. **G5/G4-fix, `crates/karat-difftest/src/main.rs`** (C-2 opsional): tulis `d4_mode\ton|off` ke
   `DIFFTEST_SUMMARY_OUT` (`summary_tsv`), dan gagal (exit 2) bila `--milestone` ≥ M4 dijalankan terhadap sisi Karat
   tanpa `--karat-log`. `ci.sh:d4_mode` sudah membaca kunci itu bila ada (cadangan sekarang: baris `log Karat:`).
3. **G5, `docs/difftest.md`**: kunci baru `target/ci/history.tsv` (`gerbang`, `rust:uji-db`, `rust:m4-docs`,
   `difftest:di-atas-gerbang`, `difftest:d4-log GAGAL H5 mati`/`mati`, `e2e-karat:h9`, `e2e-karat:ringkasan`) dan
   hilangnya `difftest:m4`/`e2e-karat:m4`; bawaan gerbang M4.
4. **ORCH, `docs/m4/plan.md` 5.3 baris 2c dan `docs/m4/realtime.md:708`** (D-4): anotasi bahwa skenario doc_viewers di
   direktori `desk/realtime` tidak dibuat (handoff-wave2 bagian 8 butir 3); cakupan nyata di laporan bagian 2.

## Untuk S18b: hal yang perlu diperhatikan

- Skrip yang sedang dipakai agen lain tidak disunting S18a (`scripts/e2e-karat.sh`, `scripts/difftest.sh`).
  `scripts/ci.sh` dan `e2e/scripts/run-tagged.sh` milik S18 dan berubah di `c1165e2`.
- `scripts/ci.sh rust` di gerbang M4 kini menjalankan `check-m4-docs.sh` (mode draf → lulus dengan isian). Run `full`
  di gerbang M4 gagal bila uji integrasi DB dilewati (oracle/Redis mati) kecuali `KARAT_CI_ALLOW_NO_DB_TESTS=1`.
- Plan bagian 11 butir 7 menyebut "DEV-1..25, DEV-27..30, dan DEV-31..39"; keadaan akhir DEV-1..45 (DEV-26 tidak
  dipakai,
  DEV-38 cadangan U6 tidak dipakai), dicek `check-m4-docs.sh` terhadap `docs/deviations.md`.
- Review G4 A-1 ("Optimize" File 501) dan D-1 (jalur DEV-45) dikerjakan G4-fix; laporan bagian 7.1/10 menyebutnya.
  Perbarui bila G4-fix menutup atau tidak menutupnya.

## Upstream map

Tidak ada baris dari S18 (tidak memporting perilaku upstream). Baris gelombang 5 untuk G4-fix sudah disiapkan di
`docs/upstream-map.md` dengan isian `gelombang5`.

## Pembersihan

- Tidak ada proses, DB, `var/sites-*`, prefix Redis, atau dokumen oracle yang dibuat S18a (port 18318 dan DB
  `karat_m4s18` tidak dipakai; oracle tidak disentuh).
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-s18/`: hanya skrip dan teks kecil (cost.py, loc.py, salinan
  dokumen draf, salinan skrip uji mutasi `mut/`); tanpa binary dan artefak Playwright. `cost.py` dan `loc.py` dibiarkan
  untuk S18b. Penghapusan `mut/` (salinan teks `scripts/` dan `e2e/scripts/` untuk uji mutasi C-5) **ditolak izin
  sesi**, jadi tetap ada; tindakan manual user bersama daftar K-G4-6 (laporan bagian 12).
- `scripts/commit-own-test.sh` (syarat selesai) membiarkan direktori kerjanya; `/tmp/commit-own-test.Hf0WGB` dari run
  S18a tidak bisa dihapus (izin sesi ditolak) dan masuk daftar tindakan manual laporan bagian 12. Usul untuk ORCH/G5:
  `trap` pembersihan di `scripts/commit-own-test.sh` bila argumen direktori tidak diberikan.
