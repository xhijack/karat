# Serah terima gelombang 4 M4 (gerbang G4)

Agen gerbang G4, 12 Desember 2026. Port 18540 (proses kedua 18640), DB `karat_m4g4` (dibersihkan di akhir). Acuan:
[plan.md](plan.md) bagian 3.3 baris G4, M4-D3 (gerbang flake, gladi resik), M4-D4 (a), M4-D13, M4-D20, M4-D22, serta
keputusan orchestrator K-G3-1..12 ([decisions.md](decisions.md)). G4 satu-satunya agen yang berjalan. Review
adversarial gelombang 4 tidak dijalankan G4 (orchestrator yang menjalankannya).

Dokumen ini merangkum gelombang 4 (Persiapan ORCH, S16, G3-fix, G3-fix-h, B12; tidak ada tahap G12-port karena daftar
tunggu audit G12 kosong) dan hasil G4. Rincian per tahap tetap di `handoff-<tahap>.md`.

## 1. Syarat lanjut G4

| Syarat (plan 3.3 G4 dan tugas) | Hasil |
| --- | --- |
| `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus dengan aturan 7–9, H5, H9, dan spec `@M4` tegas (M4-D3) | **Lulus**, `65affbf`, stempel `20261212T195456Z`, "ci: LULUS untuk 65affbf", 2.488 dtk (41,5 menit). Run 1–4 gagal karena nondeterminisme lingkungan/harness dan satu celah deterministik (DEV-37 di dbdiff penuh), semuanya diberi pemilik G4 dan diperbaiki (bagian 3.5). Commit sesudah `65affbf` hanya dokumen (`handoff-wave4.md`); tahap cepat `KARAT_MILESTONE=M4 scripts/ci.sh` di HEAD akhir: dijalankan G4 sesudah commit dokumen ini (baris `target/ci/history.tsv` untuk HEAD akhir; hasilnya di laporan akhir G4) |
| Daftar 5xx tiruan lengkap (E-18) | **Lengkap**, bagian 6: 534 langkah di 143 skenario, sama persis di kelima run gladi resik (`difftest:5xx` `501=9 khusus-karat=0 tiruan-oracle=534`); suite `desk/` hanya 33 langkah warisan M1–M3 |
| Uji audit G12 (`crates/karat-cli/tests/oracle_methods.rs`) hijau | **Hijau** di `KARAT_STUB_GATE=M4` (4/4), juga di tahap `rust` setiap gladi resik; rekaman diperbarui di jendela dengan tes i dan `KT Submittable` (29 method, semua terdaftar, daftar tunggu G12-port kosong) |
| Tidak ada hasil berbeda antar-ulangan yang belum punya pemilik | **Ya.** Gerbang flake (bagian 3.4): skenario M4 `--self-check --repeat 3` berpemulihan 459/459; spec `@M4` `--repeat-each=3` oracle 33/33 (ber-seri) dan 30/30 (+3 dilewati, hash), Karat 33/33. Gladi resik 1–4 memunculkan lima hasil berbeda antar-ulangan (transport socket.io oracle, tiga nama hash seluruhnya angka, urutan rencana MariaDB) dan satu celah deterministik (DEV-37 di dbdiff penuh); semuanya pemilik G4 dan diperbaiki di harness/skenario tanpa melonggarkan perbandingan (bagian 3.5) |
| Pemeriksaan awal (langkah 1) | `make check` (DB `karat_m4g4`, Redis 6320, `KARAT_STUB_GATE=M4`, `KARAT_STUB_REPORT=1`) 1.402 lulus, 0 gagal, 2 diabaikan; `cargo deny check` ok; `scripts/commit-own-test.sh` 196/0; `stub_registry` `KARAT_STUB_GATE=M4` 13/13; laporan aturan 7–9 0 pelanggaran (registri 67 baris: D-4 57, diam 6, D-4+diam 4; 13 pengecualian biaya bernama); `oracle_methods` 4/4; `karat-difftest --check` 533 skenario valid |

## 2. Commit G4

Semua lewat `scripts/commit-own.sh -s G4` (baris `G4 *` di `owners.tsv`).

| Commit | Isi |
| --- | --- |
| `8d1f288` | Permintaan S16 butir 4: 10 langkah 5xx asal dihapus dari `desk/desktop_page_errors` dan `desk/desktop_page_fixture_v4` (salinannya di `read/desk_5xx/*`) |
| `58f7fa7` | Permintaan S16 butir 5–6: `gen-data.spec.ts` logout, `gen-data.sh` `--project=www`, komentar `desk-workspace.spec.ts` |
| `abc0c12` | Verifikasi tulis review G3 B-5 (CONFIRMED) dan perbaikannya: `image.rs:pil_mode_not_jpeg_writable`, langkah 3 `write/file/image_strip_exif`, DEV-35 |
| `3995bc7` | Permintaan S16 butir 2: `oracle-methods.json` dari run oracle ber-seri dengan tes i (29 method) |
| `d1ee818` | Upstream map gelombang 4 (M4-D22 b) |
| `8b131be` | `interfaces.md` bagian 9 dan 14 (M4-D22 d) |
| `00d7d84` | `review-g3.md` bagian 5 (A-5, B-5) dan bagian 8 baru (verifikasi tulis G4) |
| `e3cd498` | Temuan gladi resik 1: aturan dbdiff `tabError Log` (DEV-37) |
| `0f27478` | Temuan gladi resik 1: CONNECT socket yang ditolak "TypeError: fetch failed" diulang (`sio.rs`) |
| `7eae85f` | Temuan gladi resik 1: nama File seluruhnya angka di `deleted_name` Deleted Document (`normalize.rs`) |
| `1682332` | Temuan gladi resik 2: bukti awalan waktu terhadap `creation` untuk nama hash seluruhnya angka di dbdiff penuh (`dbdiff.rs`) |
| `4fd162c` | Temuan gladi resik 3: nama File seluruhnya angka di parameter `?fid=` teks (`normalize.rs`) |
| `5169a46` | `interfaces.md` bagian 14: antarmuka harness temuan gladi resik |
| `65affbf` | Temuan gladi resik 4: `read/bench/points` dan `points_limited` `isolation: reset` (urutan list tanpa `order_by` mengikuti rencana MariaDB) |
| (commit ini) | `docs/m4/handoff-wave4.md` |

## 3. Jendela G4 (`G4-wave4`, lalu `G4-final`)

`G4-wave4` dibuka 15:54:56Z (token `w20261212T155456-3344299-1904931328`, penahan pid 3344311, batas 14.400 detik)
untuk langkah 2a–2d dan gladi resik 1–3; gladi resik 4 berjalan di jendela `ci-20261212T190627Z` yang dibuka `ci.sh`
sendiri, dan gladi resik 5 di jendela `G4-final` (bagian 3.5 dan 3.6). Setiap jendela diakhiri langkah akhir M4-D4 (a). Sebelum jendela: `karat-difftest counters` (biner HEAD, 51 entri termasuk
jenis `seed` G3-fix-h) **sama dengan `karat_pristine`** (`tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7;
DNR 0; Dashboard Settings 0; Notification Settings `user_nosettings` 0; User Permission 7; 350 dokumen seed), jadi
tidak ada tulisan seed agen yang tertinggal. `tabSessions` oracle saat dibuka: 5 baris (4 `user_limited` 21.17–21.43
WIB dari run tahap sebelum perbaikan `gen-data`/teardown, 1 Administrator 22.18 WIB yang tidak diklaim tahap mana
pun), semuanya hilang di pemulihan pertama.

### 3.1 Skenario `isolation: reset` gelombang 4 dan `forbid` realtime (langkah 2a)

Gelombang 4 tidak menambah skenario `isolation: reset` (handoff S16, G3-fix, G3-fix-h, B12), dan kedelapan langkah
`forbid` (K-G3-7) ada di 6 skenario shared. Run berpemulihan (`DIFFTEST_RESTORE=all`, DB pristine
`karat_m4g4_pristine`) atas 18 skenario yang disentuh gelombang 4 atau dirutekan ke G4: `desk/limited/*` (7, termasuk
`submit_cancel` reset), keempat `desk/realtime/*` ber-`forbid`, `write/file/{image_strip_exif, pdf}`,
`write/bulk/submit_error_log` (reset, A-2), `read/desk_5xx/*`, dan `desk/{desktop_page_errors, desktop_page_fixture_v4}`
sesudah langkah 5xx dihapus:

| Run | Hasil |
| --- | --- |
| Self-check oracle | **18/18 lulus**, 179 PASS, 0 FAIL, 0 DEV; 137 dtk; 5xx tiruan 14 (10 `read/desk_5xx`, 3 `image_strip_exif`, 1 bom `pdf#13`) |
| Oracle vs Karat (`karat_m4g4`, `--milestone M4`, H5 tegas) | **18/18 lulus**, 181 PASS; 501 Karat 0, 5xx khusus Karat 0, D-4 0 baris |

Tidak ada kegagalan yang dikembalikan ke pemilik.

### 3.2 Verifikasi tulis temuan review G3 (langkah 2b)

Rincian di [review-g3.md](review-g3.md) bagian 8.

| Temuan | Putusan | Tindakan |
| --- | --- | --- |
| B-5 (PNG gray 16-bit ber-EXIF bernama `.jpg`) | **CONFIRMED** | Oracle (dipulihkan, `upload_file` Administrator): 500 `OSError` "cannot write mode I;16 as JPEG", tanpa File dan tanpa `.temp-*`; Pillow 13.0.0 murni di container sama. Karat lama 200. Diperbaiki G4 `abc0c12` (`image.rs:pil_mode_not_jpeg_writable`, mode dari IHDR); langkah 3 `write/file/image_strip_exif` lulus kedua run, gagal [500/200] dengan cek dimatikan; DEV-35 dikoreksi |
| A-2 (opsional) | tidak dibandingkan per kolom | `write/bulk/submit_error_log` lulus kedua run berpemulihan; `metadata` tidak dibandingkan skenario |
| B-4 langkah 417 `/ObjStm` | terverifikasi | `write/file/pdf` 6–13 lulus kedua run berpemulihan |

### 3.3 E2E dua target dan workspace System (langkah 2c, M4-D4 b dan c)

| Target | Run | Hasil |
| --- | --- | --- |
| oracle berpemulihan, **ber-seri** (`restore_oracle`, lalu `E2E_RECORD_METHODS=… TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" npx playwright test --project=www --project=desk --grep @M4 --repeat-each=3`) | 11 tes × 3, termasuk tes i (workspace System ber-chart: `create_dashboard_settings`, `dashboard_chart.get`) | **33/33**, 3,6 menit. Rekaman method menjadi `oracle-methods.json` (29 method, `3995bc7`) |
| oracle berpemulihan, `scripts/e2e-oracle-local.sh --project=www --project=desk --grep @M4 --repeat-each=3` (bawaan `KT Sub Hash`, penjaga counter/seed aktif) | 10 tes × 3, tes i dilewati (bukan run berpemulihan) | **30 lulus, 3 dilewati**, 3,4 menit; "penjaga counter oracle: tidak ada counter yang bergeser" |
| Karat (`scripts/e2e-karat.sh`, `karat_m4g4`, 18540/18640, `KARAT_MILESTONE=M4`, `E2E_SUBMITTABLE="KT Submittable"`, `--grep @M4 --repeat-each=3`) | 11 tes × 3, termasuk tes i | **33/33**, 3,7 menit; H9: kedua log bersih dari `Karat M1:`, log B memuat `/socket.io` dan getdoc |

Oracle dipulihkan sebelum dan sesudah run ber-seri (seri `KTS-` dan Dashboard Settings bergeser hanya di dalam
jendela). Gladi resik (bagian 3.5) menjalankan semua spec lagi di kedua target dengan tes i.

### 3.4 Gerbang flake (langkah 2d, M4-D3)

Skenario berlabel M4 (153 skenario, 20 di antaranya `isolation: reset`; `DIFFTEST_RESTORE=all scripts/difftest.sh
--self-check --repeat 3 --only-exact …`, HEAD `00d7d84`): **459/459 lulus, 4.371 PASS, 0 FAIL, 0 DEV**, 1.324 dtk
(22,1 menit; G3: 447 dalam 20,9 menit). `tabSessions` oracle sesudahnya 0. Spec `@M4` `--repeat-each=3`: bagian 3.3
(oracle 33/33 ber-seri dan 30/30 hash, Karat 33/33). **Tidak ada hasil berbeda antar-ulangan di gerbang flake.**
Sesudah gerbang flake, `read/bench/points` dan `points_limited` menjadi `isolation: reset` (bagian 3.5, run 4);
keduanya lulus self-check berpemulihan `--repeat 2` (6/6) dan oracle vs Karat (3/3 bersama `points_perm`) di jendela
`G4-final`, lalu di gladi resik 5.

Dua hasil berbeda antar-ulangan muncul di gladi resik pertama (bagian 3.5) dan diberi pemilik G4, lalu diperbaiki di
harness tanpa melonggarkan perbandingan (pola K29/K31).

### 3.5 Gladi resik `KARAT_MILESTONE=M4 scripts/ci.sh full` (langkah 2e, M4-D3, K-G3-6)

Urutan baru G3-fix-h: `oracle`, `rust ‖ e2e-oracle`, `audit`, `difftest ‖ e2e-karat`. Ketegasan M4: aturan 7–9
`stub_registry` (tanpa `KARAT_STUB_REPORT`), H5 `GAGAL D4-LOG` untuk skenario bergerbang, H9 kedua log, spec `@M4`
bergerbang di kedua target, `oracle_methods` di gerbang M4.

| Run | Stempel | HEAD | Hasil |
| --- | --- | --- | --- |
| 1 | `20261212T164134Z` | `00d7d84` | GAGAL hanya di `difftest:oracle-vs-karat`: (a) `desk/realtime/doc_list_update` langkah 7 sisi oracle "CONNECT ... ditolak: Unauthorized: TypeError: fetch failed" (galat transport loopback socket.io oracle; diperbaiki `0f27478`); (b) dbdiff penuh segmen sebelum `write/desk/dashboard_settings_create`: dua baris `tabError Log` `write/bulk/submit_error_log` beda di `error`/`fingerprint` (DEV-37, baru terlihat karena skenario M4 kini masuk segmen dbdiff; aturan dbdiff `e3cd498`); (c) dbdiff penuh segmen sebelum `write/lifecycle/review_shadow_single_submit`: nama File Karat seluruhnya angka (`6084204046`) di `tabDeleted Document` (diperbaiki `7eae85f`). Semua tahap lain ok: self-check 533/533, `e2e-oracle` 16/16, `e2e-karat` 16/16 dan H9 bersih, P1–P4 ok, d4-log 9 baris (semuanya skenario M5 di luar gerbang) |
| 2 | `20261212T173313Z` | `7eae85f` | GAGAL hanya di dbdiff penuh segmen sebelum `write/naming/series_default`: nama hash oracle `tabActivity Log` seluruhnya angka (`3902533522`), tanpa bukti di dbdiff penuh (diperbaiki `1682332`). Oracle vs Karat 527 lulus, 0 gagal bergerbang; semua tahap lain ok |
| 3 | `20261212T182029Z` | `1682332` | GAGAL hanya di `write/file/text_editor_dataurl` langkah 3/5/7/dbdiff: nama File oracle seluruhnya angka di `?fid=3943672559` teks HTML sebelum objek File terlihat (diperbaiki `4fd162c`). Segmen dbdiff penuh 29/29 LULUS; semua tahap lain ok |
| 4 | `20261212T190627Z` | `5169a46` | (jendela `ci-…` sendiri; jendela G4-wave4 sudah ditutup sesudah langkah akhir, bagian 3.6) GAGAL hanya di `read/bench/points` langkah 6 (T6): Karat menaruh 6 dokumen hash `i…` di depan, oracle `kt-m2-001..020`. Kedua sisi mengirim SQL yang sama tanpa `ORDER BY` (``SELECT `name` FROM `tabKT Simple` LIMIT 20``, dicek `debug=1` di kedua sisi), jadi urutannya rencana optimizer MariaDB (PRIMARY atau indeks `creation`) yang bergantung statistik InnoDB yang dihitung ulang asinkron sesudah `desk/savedocs_*` menyisip; bukan perilaku Karat. `read/bench/points` dan `points_limited` dijadikan `isolation: reset` (`65affbf`; dari data pristine kedua urutan sama). Segmen dbdiff penuh 29/29, semua tahap lain ok |
| 5 | `20261212T195456Z` | `65affbf` | **LULUS** ("ci: LULUS untuk 65affbf"), jendela `G4-final`. Rincian di bawah |

Kegagalan nama acak (run 1 (c), run 2, run 3) satu kelas: nama `generate_hash`/`make_autoname("hash")` yang kebetulan
seluruhnya angka (File ±0,9% per File; nama ber-awalan waktu ±8,9e-6 per nama) dan muncul di tempat yang belum punya
bukti normalizer. Sejak M4 bergerbang, skenario M4 (banyak File dan Activity Log) ikut segmen dbdiff penuh dan
perbandingan bergerbang, jadi kelas ini lebih sering terlihat daripada di CI M3. Ketiganya diperbaiki dengan bukti
struktural yang setara ketatnya dengan aturan K29 (bukan pelonggaran): pasangan tetap wajib berhuruf di sisi lain dan
dua angka tidak pernah dipasangkan. Uji unit masing-masing gagal dengan perbaikan dimatikan. Kegagalan lain (run 1 (a)
transport socket.io oracle, run 1 (b) DEV-37 yang baru masuk dbdiff penuh, run 4 urutan rencana MariaDB) juga
lingkungan/harness, bukan perilaku Karat. Tidak ada skenario yang dilewati atau dilonggarkan; semua spec dan semua
skenario M1–M4 tetap bergerbang.

Baris `target/ci/history.tsv` run 5 (HEAD `65affbf`, gerbang `KARAT_MILESTONE=M4`):

| Tahap | Hasil | Durasi |
| --- | --- | --- |
| `oracle` | ok | 7 dtk |
| `rust` | ok (1.407 uji lulus, 0 gagal, 2 diabaikan; `KARAT_STUB_GATE=M4` tegas: `stub_registry` aturan 7–9 tanpa `KARAT_STUB_REPORT`, `oracle_methods` 4/4; uji DB `karat_citest`) | 173 dtk (dinding pasangan) |
| `e2e-oracle` | ok (paralel dengan `rust`; 16 tes semua spec `reach`/`www`/`desk` termasuk `@M4` dan tes i, `KT Submittable`, `CI=1`, 1,6 menit) | 173 dtk (dinding pasangan) |
| `audit` | ok | 4 dtk |
| `difftest:self-check` | ok (533 skenario lulus, 5.293 PASS) | 973 dtk |
| `difftest:oracle-vs-karat` | ok (527 lulus, 0 gagal bergerbang, 6 gagal di luar gerbang berlabel M5; segmen dbdiff penuh sebelum reset 31/31 LULUS; dbdiff penuh LULUS) | 1.245 dtk |
| `difftest:parallel-p1..p4` (oracle, Karat) | ok (8/8) | – |
| `difftest:roundtrip` | ok | 14 dtk |
| `difftest:d4-log` | tegas 9 baris (semuanya 6 skenario M5 di luar gerbang; 0 di skenario bergerbang, H5) | – |
| `difftest:5xx` | 501=9 (semuanya M5), khusus-karat=0, tiruan-oracle=534 | – |
| `difftest:oracle-final` | ok | 35 dtk |
| `difftest` | ok | 2.267 dtk |
| `e2e-karat` | ok (paralel dengan `difftest`; 16 tes, H9 tegas: kedua log bersih dari `Karat M1:`, log B memuat `/socket.io` dan getdoc) | 2.304 dtk (dinding pasangan) |

Durasi (detik; total = jumlah dinding tahap `oracle`, pasangan `rust ‖ e2e-oracle`, `audit`, pasangan
`difftest ‖ e2e-karat`):

| Run | oracle | rust | e2e-oracle | audit | difftest (self-check + oracle vs Karat) | e2e-karat | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| G3 `20261212T120745Z` (M3, rust dan e2e-oracle serial) | 8 | 121 | 127 | 2 | 1.950 (834 + 1.069) | paralel (dinding 1.984) | **2.242 (37,4 menit)** |
| G4 run 5 `20261212T195456Z` (M4, K-G3-6) | 7 | 173 (paralel) | 173 (paralel) | 4 | 2.267 (973 + 1.245) | paralel (dinding 2.304) | **2.488 (41,5 menit)** |
| G4 run 1–4 (gagal, untuk pembanding) | 8 | 187–212 (paralel) | idem | 3 | 2.218–2.265 | paralel (2.256–2.304) | 2.462–2.527 |

K-G3-6 berjalan seperti dirancang: pasangan `rust ‖ e2e-oracle` 173–212 dtk dibanding 248 dtk serial G3 (hemat ±35–75
dtk; `rust` sendiri melambat dari 121 ke 170–210 dtk karena berbagi CPU dengan Playwright). `e2e-oracle` tidak flake
dalam lima run paralel (16/16 setiap run). Kenaikan total dari G3 (+246 dtk) hampir seluruhnya `difftest` (+317 dtk):
dengan gerbang M4, skenario M4 kini masuk segmen dbdiff penuh sebelum reset (31 segmen, G3: 11), dan
`read/bench/points`/`points_limited` menjadi reset. **Gladi resik M4 > 35 menit (41,5 menit)**: butir laporan Gate 2
(S18) menurut K-G3-6, tanpa memotong suite.

### 3.6 Langkah akhir M4-D4 (a) (langkah 2f)

Tiga jendela (dua milik G4, satu dibuka `ci.sh`), masing-masing diakhiri langkah akhir. Kedua jendela G4 memakai
`final-step.sh` scratch: `restore_oracle` beserta `fixtures/files.tar`, `fixtures/verify-v4.sql`, `karat-difftest
counters --compare` terhadap `karat_pristine` dan terhadap rekaman sebelum jendela, `verify_files oracle`, sha256
manifest, dan `tabSessions`.

| Jendela | Langkah akhir | Hasil |
| --- | --- | --- |
| `G4-wave4` (15:54:56Z, token `w20261212T155456-3344299-1904931328`) | 19:05Z, sesudah gladi resik 3; `oracle_window_end` 19:06:22Z rc 0 | `JUMLAH BEDA 0`; counter 51 entri sama dengan `karat_pristine` dan rekaman sebelum jendela; berkas cocok `files-v4.sha256`, manifest sha256 `dd91a9f7…` = sha256 `fixtures/files-v4.sha256`; `tabSessions` 0 |
| `ci-20261212T190627Z` (dibuka `ci.sh` gladi resik 4) | `difftest:oracle-final` ok (34 dtk), jendela ditutup `ci.sh` | ok |
| `G4-final` (19:52:28Z, token `w20261212T195228-349319-1862626310`; verifikasi reset `read/bench/*` lalu gladi resik 5) | 20:37Z, sesudah gladi resik 5 (yang juga diakhiri `difftest:oracle-final` ok); `oracle_window_end` 20:37:28Z rc 0 | `JUMLAH BEDA 0`; counter 51 entri sama dengan `karat_pristine` dan rekaman sebelum jendela G4-wave4; berkas cocok, manifest sha256 `dd91a9f7…` = sha256 `fixtures/files-v4.sha256`; `tabSessions` 0 |

Counter sesudah pemulihan terakhir: `tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming` dan
ketujuh `kt4-dnr-*` 0; Dashboard Settings 0; Notification Settings `user_nosettings` 0.

## 4. Perbaikan integrasi G4 dan permintaan tahap

| Butir | Tindakan G4 |
| --- | --- |
| S16 "Untuk G4" 1 (spec ber-seri dan tes i ke oracle) | Bagian 3.3: `KT Submittable`, `CI=1`, `--repeat-each=3` **33/33** |
| S16 "Untuk G4" 2 (regenerasi audit G12 dengan tes i) | `3995bc7`: `oracle-methods.json` 29 method (sebelumnya 26: `frappe.client.get`, `dashboard_chart.get`, `create_dashboard_settings` baru); semuanya terdaftar, daftar tunggu G12-port kosong, `oracle_methods` 4/4 di `KARAT_STUB_GATE=M4` |
| S16 "Untuk G4" 3 (`desk/limited/*` termasuk `submit_cancel` reset) | Bagian 3.1: self-check dan oracle vs Karat berpemulihan lulus |
| S16 "Untuk G4" 4 (hapus 10 langkah 5xx asal) | `8d1f288`: 4 langkah `desk/desktop_page_errors` dan 6 langkah `desk/desktop_page_fixture_v4` dihapus sesudah dicek sama persis dengan salinan `read/desk_5xx/*`; komentar kepala merujuk salinannya. `--check`: 533 skenario, 5.262 langkah |
| S16 "Untuk G4" 5 (`gen-data`) | `58f7fa7`: `gen-data.spec.ts` afterEach `logout(page)`; `gen-data.sh` merekam `--project=desk --project=www` |
| S16 "Untuk G4" 6 (komentar `desk-workspace.spec.ts`) | `58f7fa7`: komentar afterEach tidak lagi menyebut `helpers.ts:logout` GET |
| G3-fix: `make check` ulang sesudah G3-fix-h commit | `make check` G4 hijau (bagian 1) |
| G3-fix-h "Untuk G4" 1 (ukur `ci.sh full` urutan baru, flake e2e-oracle karena beban CPU) | Bagian 3.5 |
| G3-fix-h "Untuk G4" 2 (rekaman counter sebelum jendela memuat `seed`) | Rekaman sebelum jendela dibuat dengan biner HEAD (51 entri, termasuk `seed`), sama dengan `karat_pristine` |
| Review G3 B-5 (verifikasi tulis) | `abc0c12`, bagian 3.2 |
| Registri multi-pemilik (M4-D22 a) | Tidak ada perubahan yang diminta: S16, G3-fix-h, dan B12 tidak mengubah baris stub; G3-fix menerapkan sendiri baris yang dirutekan kepadanya (S-DESK-03, S-QUERY-03/08, DEV-22/29/35/36/37). Kolom S-HTTP-02 tidak berubah (audit G12 tidak menemukan method yang jatuh ke S-HTTP-02) |
| Upstream map (M4-D22 b) | `d1ee818`: dua baris baru (perbaikan review G3, integrasi acceptance dan audit G12) dan kalimat B12 serta G3-fix-h di baris yang ada |
| `interfaces.md` (M4-D22 d) | `8b131be`, `5169a46`: bagian 9 dilengkapi field aditif `RealtimeStep`, bagian 14 baru (antarmuka gelombang 4 dan harness G4) |
| Temuan gladi resik (pemilik G4) | `e3cd498` (DEV-37 di dbdiff), `0f27478` (CONNECT transport oracle), `7eae85f`, `1682332`, `4fd162c` (nama hash seluruhnya angka), `65affbf` (`read/bench/*` reset); bagian 3.5 |

## 5. Ringkasan per tahap

### Persiapan ORCH sesudah G3

- `ec46f40` `owners.tsv` gelombang 4 (nama tahap `G<n>-fix-<huruf>` sah di `scripts/commit-own.sh`); `2e167c5`,
  `4689a92` K-G3-1..12 di `decisions.md`; `3436daa` DEV-43 (ambang Custom Icon) dan DEV-44 (berkas yatim rollback
  unggahan); `8bb695b` entri `flate2` di `docs/deps.md`.
- Cara uji: `scripts/commit-own-test.sh` (196 lulus di G4). Kasus 9 membaca salinan `owners.tsv`, jadi diperbarui
  bersama regenerasi tabel gelombang 5.

### S16: integrasi acceptance ([handoff-s16.md](handoff-s16.md))

- Antarmuka: `crates/karat-cli/tests/oracle_methods.rs` (`registry`, `registered`, `audit`; uji drift
  `registri_sama_dengan_karat_serve`), `e2e/tests/data/oracle-methods.json` (29 method sejak G4),
  `oracle-methods-anchored.tsv` (kosong), `desk-user-limited.spec.ts:RESTORED_RUN` (tes i).
- Cara uji: `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test oracle_methods -- --nocapture`; spec dua target
  (bagian 3.3); regenerasi rekaman method dengan `npm run gen-data` (kini `--project=desk --project=www`) atau perintah
  bagian 3.3.
- Skenario: `desk/limited/{desk_boot, not_permitted}`, `read/desk_5xx/{desktop_page_errors, number_card_errors}`
  (shared). Tidak ada skenario `isolation: reset` baru.
- Stub/DEV: tidak berubah. Produksi Rust 0 baris (plan 300–800).

### G3-fix: perbaikan review G3 ([handoff-g3fix.md](handoff-g3fix.md))

- Antarmuka (interfaces.md bagian 14): `pdf_contains_js -> FrappeResult<bool>`, `ExcType::{PyPdfError,
  LimitReachedError}`, `EpochMap::len`, `MetaCache::set_form` tanpa doctype, `nginx::{CLIENT_MAX_BODY_SIZE,
  too_large}`, `static_files::serve_typed`, `error_log::sanitized_dict`, `soup` iteratif.
- Cara uji: `cargo test -p karat-doc --lib -- file::pdf file::image error_log`, `cargo test -p karat-desk --lib --
  soup web_block export`, `cargo test -p karat-http --test router -- body_`, `cargo test -p karat-http --lib --
  files:: nginx`; skenario `read/reportview/export_query`, `write/file/pdf`, `read/file/private_serve`,
  `read/file/node_modules`.
- Temuan: A-1, A-2, A-3, A-8, B-1, B-3, B-4 (+K-G3-1), C-1, D-1 diperbaiki; A-6 paritas (bug upstream yang ditiru,
  GHSA); A-7, B-5 kalimat registri (B-5 kodenya diperbaiki G4); K-G3-2 S-DESK-03 bertingkat; K-G3-8 413 nginx.
- Stub/DEV: S-DESK-03 dipecah (1) U4b / (2) M7; S-QUERY-03/08 kalimat; DEV-22/29/35/36/37 diperbarui; bagian baru
  "Bug upstream yang ditiru (bukan deviasi)" di `docs/deviations.md`. Registri tetap 67 baris, 13 pengecualian biaya
  bernama.

### G3-fix-h: harness dan CI ([handoff-g3fixh.md](handoff-g3fixh.md))

- Antarmuka: `RealtimeStep.forbid` (K-G3-7, 8 langkah R2 di 6 skenario shared), teardown logout semua `sid` (E-1),
  penanda aset di `var/.assets-*tag` (B-2), H9 log B hanya bila spec dua proses terpilih (E-4), `ci.sh` paralel
  `rust ‖ e2e-oracle` dan tahap ber-process group (K-G3-6, E-2), penjaga seed (A-5, `seed-docs.txt`, CLI
  `karat-difftest seed-docs`).
- Cara uji: `cargo test -p karat-difftest`, `scripts/ci-parallel-test.sh`, `scripts/ci-e2e-report-test.sh`,
  `karat-difftest seed-docs --db <db baru dari snapshot> --check`.
- Stub/DEV: tidak berubah.

### B12: profil token T6 ([handoff-b12.md](handoff-b12.md))

- Tidak ada perubahan kode (batas K-G3-9 ±300 baris; ±26 menit dari 2 jam). Tidak ada hotspot CPU ≥ 15% yang bisa
  diperbaiki tanpa mengubah perilaku: T6 terikat latensi COMMIT/fsync MariaDB × pool 8 (pool 16 2,96×, pool 32 5,27×);
  dekripsi Fernet 6,5 µs per request.
- Data: `docs/bench/b12-*.tsv`, `docs/bench.md` bagian 7.1 dan usulan E-20 bagian 8.
- Catatan: build berinstrumen wajib `CARGO_TARGET_DIR` sendiri (hash unit crate workspace tidak bergantung path source).

### G12-port

Tidak dijalankan: audit G12 S16 dan regenerasi G4 (tes i, `KT Submittable`) tidak menemukan method FR-DESK-1..6 yang
jatuh ke S-HTTP-02. Tidak ada `handoff-g12port.md`.

## 6. Daftar 5xx tiruan oracle (E-18, langkah 3)

Sumber: ringkasan H11 oracle vs Karat gladi resik (`difftest:5xx` di `target/ci/history.tsv`). Kelima run gladi resik
G4 memberi daftar yang **sama persis** (dibandingkan per skenario dan nomor langkah): **501 Karat 9, 5xx khusus Karat
0, 5xx tiruan oracle 534** di 143 skenario. Kesembilan 501 Karat semuanya skenario berlabel M5 di luar gerbang (sama
dengan G3 dan handoff-s16.md): `read/filter_shape/between_non_ascii#1-#4` (S-QUERY-05), `read/perm/if_owner_shared#3`
dan `read/perm/website_shared#2` (G5/K-G2-8), `write/guard/review_global_search_child#1` (S-DOC-08),
`write/naming/review_dnr_sanitize_column_upper#1` (S-META-09), `write/www/login_footer_topbar#1` (S-DOC-12).

Selisih dari daftar S16 (CI G3 `20261212T124529Z`, 531 langkah di 142 skenario):

| Perubahan | Langkah | Sebab |
| --- | --- | --- |
| `desk/desktop_page_errors` #1, #2, #4, #5 dan `desk/desktop_page_fixture_v4` #20, #23, #24, #25, #31, #32 dihapus | −10 | G4 `8d1f288` (permintaan S16) |
| `read/desk_5xx/desktop_page_errors` #1–#4 dan `read/desk_5xx/number_card_errors` #1–#6 | +10 | salinan S16 `6e6ec6a` |
| `read/reportview/export_query` #11 (`KeyError 'fields'`) | +1 | review G3 A-3, G3-fix `bd14205` |
| `write/file/pdf` #13 (bom `LimitReachedError` pypdf) | +1 | review G3 B-4, G3-fix `df5b7ec` |
| `write/file/image_strip_exif` #3 (`OSError` mode `I;16`) | +1 | review G3 B-5, G4 `abc0c12` |

Suite `desk/` (syarat 4 E-15): **33 langkah tiruan di 7 skenario, semuanya warisan M1–M3** (`route_history` 11,
`savedocs_shadow_keys` 7, `savedocs_errors` 4, `savedocs_link_types` 4, `savedocs_numbers` 4, `savedocs_db_errors` 2,
`savedocs_datetime_types` 1), diterima E-18 (acceptance.md 2.7). E2E: nol respons ≥ 500 di kedua target.

Per direktori: `auth` 2, `desk` 33, `read (akar)` 41, `read/agg` 7, `read/child` 6, `read/client` 8, `read/desk_5xx` 10, `read/fields` 23, `read/file` 1, `read/filter_shape` 32, `read/guest` 2, `read/link` 1, `read/list` 6, `read/naming` 2, `read/order` 3, `read/perm` 1, `read/reportview` 40, `read/rest_v1` 14, `read/rest_v2` 19, `read/search` 7, `write/api` 70, `write/bulk` 5, `write/child` 30, `write/client` 43, `write/delete` 16, `write/errors` 1, `write/file` 19, `write/lifecycle` 11, `write/linked` 10, `write/list` 3, `write/naming` 17, `write/report` 1, `write/validate` 50.

Batas yang diketahui tetap seperti handoff-s16.md (bagian "Batas yang diketahui"), kecuali butir 1 (tes i kini lulus di
oracle, bagian 3.3), butir 2 (run ber-seri `KT Submittable` kini lulus di jendela dan di CI), dan butir 6 (`gen-data`
kini me-logout, `58f7fa7`).

<details>
<summary>143 skenario, 534 langkah (gladi resik G4)</summary>

| Skenario | Langkah | Nomor |
| --- | --- | --- |
| `auth/login_user_failures` | 2 | #5, #6 |
| `desk/route_history` | 11 | #6, #7, #8, #9, #10, #11, #12, #13, #14, #15, #16 |
| `desk/savedocs_datetime_types` | 1 | #4 |
| `desk/savedocs_db_errors` | 2 | #1, #2 |
| `desk/savedocs_errors` | 4 | #12, #13, #14, #15 |
| `desk/savedocs_link_types` | 4 | #1, #2, #3, #6 |
| `desk/savedocs_numbers` | 4 | #5, #6, #7, #8 |
| `desk/savedocs_shadow_keys` | 7 | #1, #2, #3, #5, #7, #8, #12 |
| `read/agg/aggregate_function` | 2 | #6, #7 |
| `read/agg/child_and_link` | 1 | #3 |
| `read/agg/get_count` | 1 | #7 |
| `read/agg/group_by_errors` | 3 | #1, #6, #9 |
| `read/child/child_query_errors` | 4 | #3, #4, #5, #6 |
| `read/child/link_fields` | 1 | #7 |
| `read/child/parent_doctype` | 1 | #3 |
| `read/client/get` | 1 | #11 |
| `read/client/get_count` | 4 | #3, #4, #5, #8 |
| `read/client/get_list` | 1 | #10 |
| `read/client/get_single_value` | 1 | #9 |
| `read/client/get_value` | 1 | #5 |
| `read/desk_5xx/desktop_page_errors` | 4 | #1, #2, #3, #4 |
| `read/desk_5xx/number_card_errors` | 6 | #1, #2, #3, #4, #5, #6 |
| `read/fields/edge_keywords` | 4 | #15, #16, #17, #23 |
| `read/fields/edge_keywords_irregular` | 7 | #1, #2, #4, #6, #7, #8, #9 |
| `read/fields/forms` | 3 | #5, #6, #10 |
| `read/fields/function_errors` | 9 | #19, #20, #21, #22, #25, #26, #27, #28, #29 |
| `read/file/perm_list` | 1 | #23 |
| `read/filter_shape/ifnull_values` | 1 | #7 |
| `read/filter_shape/link_child` | 3 | #8, #9, #10 |
| `read/filter_shape/nested_set` | 1 | #8 |
| `read/filter_shape/nested_v2` | 2 | #4, #13 |
| `read/filter_shape/operator_errors` | 18 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #12, #13, #14, #15, #22, #24, #25 |
| `read/filter_shape/tier_b` | 7 | #1, #2, #4, #5, #6, #7, #9 |
| `read/getdoc_doctype_case` | 4 | #1, #2, #3, #4 |
| `read/getdoc_name_types` | 2 | #4, #6 |
| `read/getdoc_variants` | 3 | #3, #4, #5 |
| `read/getdoctype_variants` | 1 | #13 |
| `read/getpage_variants` | 1 | #18 |
| `read/guest/rest_v1` | 2 | #5, #6 |
| `read/lifecycle_type_errors` | 1 | #1 |
| `read/link/report_view_link_titles` | 1 | #8 |
| `read/list/group_by_count` | 1 | #6 |
| `read/list/sidebar_stats` | 5 | #7, #8, #9, #10, #11 |
| `read/naming/uuid_int_name_read` | 2 | #2, #3 |
| `read/order/aliases` | 1 | #5 |
| `read/order/errors` | 2 | #1, #6 |
| `read/perm/doc_permissions_unknown_doctype` | 1 | #2 |
| `read/query_exec_options` | 5 | #4, #7, #8, #10, #11 |
| `read/query_mysqldb_errors` | 10 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10 |
| `read/reportview/compress_non_str` | 5 | #1, #2, #5, #6, #7 |
| `read/reportview/doctype_non_str` | 3 | #3, #4, #5 |
| `read/reportview/execute_kwargs` | 4 | #12, #13, #14, #15 |
| `read/reportview/export_query` | 4 | #7, #8, #9, #11 |
| `read/reportview/get_count_variants` | 2 | #5, #10 |
| `read/reportview/non_str_filters` | 22 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #11, #15, #16, #17, #18, #19, #20, #22, #23, #24, #25, #26, #28 |
| `read/reportview_errors` | 9 | #5, #6, #7, #8, #9, #13, #14, #15, #16 |
| `read/rest_v1/list_debug` | 1 | #5 |
| `read/rest_v1/list_expand` | 1 | #5 |
| `read/rest_v1/list_fields` | 3 | #10, #11, #12 |
| `read/rest_v1/list_filters` | 2 | #9, #11 |
| `read/rest_v1/list_limits` | 2 | #9, #10 |
| `read/rest_v1/list_order` | 1 | #5 |
| `read/rest_v1/list_special` | 1 | #3 |
| `read/rest_v1/read_doc` | 1 | #6 |
| `read/rest_v1/routing` | 2 | #4, #8 |
| `read/rest_v2/count` | 2 | #5, #7 |
| `read/rest_v2/list_big_limits` | 6 | #1, #2, #3, #4, #5, #8 |
| `read/rest_v2/list_doctype_case` | 4 | #1, #2, #3, #7 |
| `read/rest_v2/list_limits` | 2 | #5, #6 |
| `read/rest_v2/list_params` | 2 | #9, #10 |
| `read/rest_v2/list_special` | 1 | #2 |
| `read/rest_v2/method` | 1 | #13 |
| `read/rest_v2/read_doc` | 1 | #7 |
| `read/search/search_link_errors` | 4 | #3, #4, #8, #10 |
| `read/search/search_link_query` | 1 | #6 |
| `read/search/search_widget` | 2 | #11, #12 |
| `read/user_settings` | 5 | #10, #11, #12, #13, #14 |
| `write/api/doc_method` | 23 | #17, #18, #19, #27, #28, #29, #30, #31, #32, #33, #34, #35, #37, #38, #39, #40, #41, #42, #43, #44, #52, #53, #54 |
| `write/api/rest_child` | 1 | #7 |
| `write/api/rest_v1_create` | 9 | #9, #10, #11, #14, #15, #17, #18, #19, #20 |
| `write/api/rest_v1_update` | 4 | #12, #13, #14, #16 |
| `write/api/rest_v2_crud` | 2 | #6, #8 |
| `write/api/review_doc_method_self` | 7 | #2, #3, #4, #5, #6, #7, #8 |
| `write/api/review_shadow_json_key` | 3 | #1, #2, #3 |
| `write/api/review_v2_as_dict_name` | 7 | #1, #2, #3, #4, #5, #6, #7 |
| `write/api/run_doc_method` | 14 | #15, #16, #17, #18, #20, #21, #22, #26, #35, #36, #37, #39, #40, #41 |
| `write/bulk/delete_items_edge` | 3 | #14, #18, #20 |
| `write/bulk/submit_cancel` | 2 | #16, #17 |
| `write/child/client_insert_child` | 1 | #6 |
| `write/child/errors` | 20 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #13, #14, #15, #16, #17, #18, #19, #20, #21 |
| `write/child/review_default_ref_non_str` | 5 | #3, #4, #8, #9, #10 |
| `write/child/review_default_ref_perm_order` | 1 | #1 |
| `write/child/review_default_ref_single` | 1 | #3 |
| `write/child/review_default_ref_timedelta` | 2 | #2, #3 |
| `write/client/delete_bulk_update` | 1 | #11 |
| `write/client/desk_cancel_discard` | 2 | #7, #8 |
| `write/client/insert` | 5 | #6, #8, #9, #10, #13 |
| `write/client/insert_many` | 3 | #6, #7, #9 |
| `write/client/review_insert_parentfield` | 6 | #2, #3, #4, #5, #6, #7 |
| `write/client/review_shadow_insert_order` | 1 | #4 |
| `write/client/review_shadow_paths` | 10 | #2, #3, #8, #10, #12, #13, #14, #15, #18, #19 |
| `write/client/review_shadow_shapes` | 7 | #3, #4, #5, #7, #8, #10, #12 |
| `write/client/save_submit` | 1 | #8 |
| `write/client/savedocs_actions` | 5 | #6, #7, #8, #9, #10 |
| `write/client/set_value` | 2 | #7, #11 |
| `write/delete/review_ignore_linked` | 2 | #11, #12 |
| `write/delete/review_items_int_join` | 2 | #5, #6 |
| `write/delete/review_items_sort_type` | 12 | #1, #2, #3, #4, #5, #6, #7, #8, #9, #10, #11, #12 |
| `write/errors/modified_v2` | 1 | #14 |
| `write/file/image_strip_exif` | 3 | #1, #2, #3 |
| `write/file/is_private_toggle` | 1 | #9 |
| `write/file/multipart_shape` | 7 | #9, #10, #11, #12, #13, #17, #19 |
| `write/file/pdf` | 1 | #13 |
| `write/file/text_editor_dataurl` | 1 | #4 |
| `write/file/upload_errors` | 5 | #5, #6, #7, #9, #11 |
| `write/file/zip_unzip` | 1 | #7 |
| `write/lifecycle/docstatus_errors` | 3 | #2, #5, #6 |
| `write/lifecycle/review_docstatus_unicode` | 2 | #6, #7 |
| `write/lifecycle/review_iso_basic_time` | 2 | #7, #8 |
| `write/lifecycle/review_load_name_type` | 3 | #3, #4, #5 |
| `write/lifecycle/review_shadow_single_submit` | 1 | #4 |
| `write/linked/linked_errors` | 10 | #5, #6, #7, #13, #14, #15, #17, #20, #25, #29 |
| `write/list/set_list_settings` | 3 | #2, #3, #4 |
| `write/naming/autoinc_uuid` | 1 | #5 |
| `write/naming/review_autoname_json` | 1 | #7 |
| `write/naming/review_dnr_docstatus_typeerror` | 4 | #1, #2, #3, #4 |
| `write/naming/review_dnr_json_repr` | 1 | #3 |
| `write/naming/review_link_uuid` | 1 | #3 |
| `write/naming/review_name_u64` | 1 | #5 |
| `write/naming/review_uuid_int_name` | 6 | #1, #2, #3, #4, #5, #6 |
| `write/naming/review_uuid_unicode_digits` | 1 | #3 |
| `write/naming/series_custom` | 1 | #5 |
| `write/report/save_report_admin` | 1 | #4 |
| `write/validate/coercion` | 3 | #6, #7, #8 |
| `write/validate/data_options` | 3 | #8, #11, #12 |
| `write/validate/dynamic_link` | 1 | #6 |
| `write/validate/list_dict` | 20 | #2, #3, #4, #5, #6, #8, #9, #10, #11, #12, #13, #14, #15, #16, #17, #18, #19, #20, #21, #22 |
| `write/validate/password` | 1 | #7 |
| `write/validate/review_email_recursion` | 8 | #3, #5, #8, #10, #12, #14, #16, #18 |
| `write/validate/review_email_recursion_paths` | 10 | #4, #6, #8, #10, #12, #14, #16, #18, #20, #22 |
| `write/validate/review_fetch_from_single` | 2 | #3, #4 |
| `write/validate/review_text_packet` | 1 | #1 |
| `write/validate/select_link` | 1 | #6 |

</details>

## 7. Pemantauan ambang 3× (langkah 6)

Cara hitung sama dengan handoff-wave3.md bagian 7 (skrip G3 `loc.py`, diperluas supaya tag `G<n>-fix-<huruf>` dan
`(G3-fix, B12)` tidak tercampur dengan G3-fix): baris `crates/**/*.rs` tanpa `tests/`, `data/`, `benches/`, per tahap
dari tag judul commit `2104d06..HEAD`; "produksi" di luar modul `#[cfg(test)]`; harness = `crates/karat-difftest`.

| Tahap | Produksi (+/−) | Uji di src | Harness | Plan bagian 8 | Rasio | Tanda |
| --- | --- | --- | --- | --- | --- | --- |
| S16 | +0 / −0 (uji `oracle_methods.rs` 521 baris di `tests/`, skenario 390 baris YAML, spec +96/−18 TS) | 0 | 0 | 300–800 (uji 100–200) | 0× (uji ±2,6× batas atas) | uji di atas perkiraan, bukan produksi |
| G3-fix | +1.260 / −156 (terbesar `karat-doc/src/file/pdf.rs` ±930) | +397 / −16 | 0 | – (perbaikan review; K-G3-1 semula hanya Flate, B-4 memperluas ke semua filter pypdf) | – | |
| B12 | +0 / −0 | 0 | 0 | batas K-G3-9 ±300 | 0 | |
| G3-fix-h | 0 | 0 | +440 / −28 produksi, +217 / −1 uji di src | – (perbaikan gerbang) | – | |
| G4 | +26 / −2 (`image.rs` B-5) | +67 | +233 / −18 produksi (`sio.rs` retry CONNECT, `normalize.rs` nama File di `deleted_name`/`?fid=`, `dbdiff.rs` bukti awalan waktu), +186 uji di src | – (integrasi dan temuan gladi resik) | – | |

Tidak ada tahap gelombang 4 yang > 2× atau > 3× perkiraan produksinya. Satu-satunya yang melampaui perkiraan adalah uji
S16 (`oracle_methods.rs` ±2,6× batas atas 200, sebagian besar uji registri palsu dan dokumentasi aturan audit).

Kumulatif M4 sampai G4: produksi tahap rencana (S1–S17, S16 = 0) tetap **+31.828** baris, dibanding plan S1–S17
19.450–24.900 (G3 19.150–24.100 ditambah S16 300–800): **1,28× batas atas, 1,64× batas bawah**, di dalam faktor
koreksi galat M3 (1,22–1,44× terhadap batas atas). Perbaikan gerbang/review: +649 sampai G3 ditambah G3-fix +1.260 dan
G4 +26 = **+1.935**. Harness (semua baris `crates/karat-difftest/src` seperti G3): +6.831 sampai G3 ditambah G3-fix-h
+657 dan G4 +419 = **+7.907**. Sisa rencana: S18 ±100.

## 8. Isu terbuka

1. **GHSA (menunggu user, K-G3-12)**: DEV-25, DEV-42, dan A-6 review G3 (mask bocor lewat alias, paritas
   dipertahankan; opsi fail-safe butuh nomor DEV baru dari ORCH/user).
2. **Waktu CI** (M4-D3, K-G3-6): gladi resik M4 lulus dalam 2.488 dtk (41,5 menit) > 35 menit (G3 37,4 menit); angka
   dan rinciannya (bagian 3.5) butir laporan Gate 2 (S18), bukan alasan memotong suite.
3. **E-20 (U7)**: T3 1,73×, T6 1,54–1,57× (terikat COMMIT/fsync MariaDB × pool 8, B12), T1 c=1 rentang; keputusan Gate 2.
4. **K-G2-8**: `active_sessions`/My Settings (G5, S-DOC-16), butir keputusan laporan Gate 2.
5. **Kandidat daftar periksa review gelombang 4** (dari handoff G3-fix, belum diperiksa G4):
   - pemindai PDF linear (`file/pdf.rs`): sampah di antara objek (`(` tak seimbang, kata `stream` di luar objek) bisa
     menyembunyikan objek ber-`/JS` dari Karat, sedangkan pypdf membacanya lewat xref; perbaikan menyeluruh = pemindai
     per objek dari header `n g obj` (M7 atau G4-fix);
   - cache L1 lain berkunci nama yang diminta (kelas D-1): `karat-db/src/singles.rs` menyimpan `SingleDoc` dengan
     nama doctype yang diminta (entri kecil, tumbuh per varian huruf);
   - butir C5 review G3 (port BeautifulSoup `soup` dan web block footer) yang dibawa ke G4 (M4-D20).
6. **Batas harness yang tersisa** (dicatat, tidak menghalangi):
   - Kegagalan transport loopback socket.io oracle saat `doc_subscribe`/`doctype_subscribe` (bukan CONNECT) tidak
     terlihat klien (oracle tidak membalas galat), jadi langkah ber-`require` bisa gagal dengan penyebab yang sama
     seperti flake CONNECT (realtime.md 3.2 "Catatan flake"). Tidak teramati di run G4.
   - Dua nama hash seluruhnya angka di posisi yang sama tetap literal (peluang ≈ 9e-8 per pasangan, docs/difftest.md).
   - Bukti awalan waktu terhadap `creation` (`1682332`) hanya di dbdiff penuh dan butuh ≥ 3 nama berhuruf baris baru di
     tabel yang sama; nama hash seluruhnya angka di dbdiff **skenario** (mis. satu Activity Log per login) atau di teks
     sebelum nilai utuhnya terlihat tetap literal (peluang ±8,9e-6 per nama ber-awalan waktu). Kelas File (±0,9%)
     kini tercakup untuk nilai utuh, `deleted_name`, dan `?fid=`.
   - `read/bench/points` dan `points_limited` kini `isolation: reset`, jadi di oracle hidup tanpa pemulihan keduanya
     TIDAK-DIJALANKAN (bench.sh tidak bergantung padanya; kesetaraan body titik T1/T4/T6 tetap diperiksa `bench.sh`
     lewat md5).
7. **M7 (K-G3-11)**: B-4 review G2, kode B-1 (`Lookup::Other`), P4 S13 `parse_json`, `json_loads` posisi (S9
   permintaan 5), A-4 dan A-7 kode review G3; kandidat kecil B12 (`authz.rs:validate_auth` memakai `get_user_info`
   tanpa cache, ±3,6% sampel T6).
8. **Lingkungan untuk ORCH** (penghapusan di luar tugas G4, ditolak izin bagi tahap):
   - scratch tahap lain di disk root: `m4-s16` (±280 MB), `m4-b12` (±398 MB), `m4-review-g3` (±170 MB),
     `m4-g3fixh` (±13 MB), `m4-orch` (±11 MB), `m4-g3fix` (±2 MB) di `/tmp/claude-1001/s/655688306844/scratchpad/`;
   - container `karat-m4-s02-fx-redis` masih berjalan (dari S2, ±31 jam).
   `var/sites-karat_m4g3f`, `var/sites-karat_m4r05`, dan `var/sites-karat_m4r50` sudah dihapus G4 di awal.

## 9. Untuk gelombang 5 (S18)

**CI bawaan M4 (S18, M4-D3, H8)**: gladi resik G4 membuktikan `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus tegas
(aturan 7–9, H5 `GAGAL D4-LOG`, H9 kedua log, spec `@M4` bergerbang; bagian 3.5). S18 cukup mengganti nilai bawaan
`MILESTONE="${KARAT_MILESTONE:-M3}"` di `scripts/ci.sh` dan menghapus cabang mode laporan `@M4` (`run-tagged.sh`,
`difftest:m4`, `e2e-karat:m4`); uji runner `scripts/ci-e2e-report-test.sh` dan `scripts/ci-parallel-test.sh` ikut
disesuaikan. `scripts/check-m4-docs.sh` (M4-D23 b) dipasang di tahap `rust`.

**Tiga run berturut-turut (K31)**: urutan `full` sekarang `oracle, rust ‖ e2e-oracle, audit, difftest ‖ e2e-karat`
(K-G3-6). `CI_SERIAL=1` tetap tersedia bila run paralel flake; di G4 tidak ada flake.

**Bench resmi**: slot tanpa agen lain, `scripts/bench.sh --points all` (`BENCH_BUILD=1` aman; target release
`/mnt/01DBBA1D2B3C1F60/karat-release` milik tree utama, dipulihkan B12). T6 peka beban fsync disk root (docker dan
layanan produksi): catat load dan kondisi disk. T1 c=1 dilaporkan sebagai rentang (K-G3-10).

**Laporan Gate 2 (butir yang menunggu user/ORCH)**:

- GHSA (K-G3-12): DEV-25 (`update_child_table`, M3), DEV-42 (berkas privat lewat varian huruf `file_url`), dan A-6
  review G3 (nilai ber-mask bocor lewat alias; paritas dipertahankan, dicatat di `docs/deviations.md` "Bug upstream
  yang ditiru"; opsi fail-safe butuh nomor DEV baru).
- E-20 (U7): T3 (payload ±745 KB, 1,73×), T6 (token, 1,54–1,57×, terikat COMMIT/fsync MariaDB × pool 8; usulan B12
  di `docs/bench.md` bagian 8), T1 c=1 (rentang).
- K-G2-8: `active_sessions`/My Settings (G5, S-DOC-16).
- Waktu CI (M4-D3, K-G3-6): bagian 3.5.
- U4a (footer dan top bar di-port; pemilih bahasa ditunda bersama terjemahan, S-WWW-02), U4b 13 pengecualian biaya
  bernama (S-DESK-03 kini hanya Excel/latar belakang, K-G3-2), U6 risiko realtime diterima, C-2 review G3 opsional.
- Dari M3: E-14, E-15, pengecualian S-DOC-13/15/20, push ke remote.

**Dokumen S18**: `docs/spec-errata.md` (E-16..E-19, E-21, E-20 bila perlu), `CHANGELOG.md` bagian M4, `CLAUDE.md`
(status M4, port 8023, fixture v4, registri 67 baris dan 13 pengecualian, DEV-1..44 dengan DEV-26 tidak dipakai),
`docs/upstream-map.md` (gelombang 5), pemeriksaan `TODO`, `docs/stubs.md`, `docs/deviations.md`. `owners.tsv`
gelombang 5 diregenerasi ORCH bersama kasus 9 `scripts/commit-own-test.sh`. `crates/karat-difftest/data/seed-docs.txt`
dan `counter-doctypes.txt` dibangkitkan ulang bila fixture atau snapshot berubah.

## 10. Lingkungan dan pembersihan

- Proses: tidak ada `karat serve`, `oha`, Playwright, atau `karat-difftest` yang tersisa (Karat pribadi 18540/18640
  dimatikan skrip dan G4; proses CI berhenti sendiri).
- DB `karat_m4g4` dan `karat_m4g4_pristine` di-DROP, user `karat_m4g4`@`%` di-DROP; `var/sites-karat_m4g4` dihapus.
  Sisa gelombang 4 lain: `var/sites-karat_m4g3f`, `var/sites-karat_m4r05`, `var/sites-karat_m4r50` dihapus G4 di awal;
  tidak ada DB/user `karat_m4*` lain. `karat_dev`, `karat_difftest`, `karat_citest`, `karat_pristine` hanya dipakai CI.
- Redis Karat: 14 kunci `karat_m4g4|*` dihapus; tidak ada kunci `karat_m4*` lain; `socketio_auth_secret` di-`DEL`
  (K-G2-9) sesudah semua proses Karat berhenti.
- Oracle: dipulihkan ke snapshot v4 di akhir jendela `G4-final` (bagian 3.6), `tabSessions` 0, tanpa dokumen/berkas
  `e2e-` atau `research-m4-`. Tidak ada jendela oracle yang masih terbuka.
- MariaDB `Max_used_connections` 51 (< 120; `max_connections` 151).
- Disk: `/` sisa 8,9 GB (di atas batas lapor 8 GB, di bawah anjuran 15 GB), `/home` 82 GB; `target/` 6,8 GB sesudah
  `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh` di awal G4 (21 GB → 6,8 GB). Target release
  `/mnt/01DBBA1D2B3C1F60/karat-release` tidak disentuh G4 (dibiarkan untuk S18).
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-gate4/` (±96 MB: salinan biner `karat`, artefak Playwright
  `pw-*`, log): penghapusan **ditolak izin** (classifier), jadi tetap ada; mohon dihapus ORCH bersama scratch tahap lain
  (bagian 8 butir 8).

