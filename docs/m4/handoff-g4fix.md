# Serah terima G4-fix (M4-D20, gelombang 5a)

Perbaikan temuan review integrasi G4 ([review-g4.md](review-g4.md)) yang dirutekan ke G4-fix (K-G4-8) dan keputusan
orchestrator K-G4-1 (DEV-45, [decisions.md](decisions.md) bagian "Keputusan orchestrator sesudah G4"). Berjalan
paralel dengan S18a di working tree yang sama. Port pribadi 18517 (proses kedua 18617), DB `karat_m4g4f` (dibersihkan
di akhir). Commit lewat `scripts/commit-own.sh -s G4-fix`.

## Progres

Semua butir tugas selesai (13 Des 2026). Commit (urutan waktu):

| Commit | Isi |
| --- | --- |
| `fe2d1c6` | `docs/m4/review-g4.md`: catatan lengkap review G4 (41 butir daftar periksa, 22 temuan, perutean) |
| `feddd39` | B-1 pemindai PDF fail-closed untuk struktur penyembunyi objek, B-2 biaya pindai linear; golden pypdf `g4b1_*`; `write/file/pdf` +6 langkah (c2-c7); DEV-36 |
| `f55e7d7` | K-G4-1 + D-1: masker field ber-mask menurut kolom sumber di `exec.rs:mask` (semua jalur); `read/perm/mask_alias` (4 kontrol + 10 langkah DEV-45); baris DEV-45; D-3 DEV-38 cadangan di pembuka `deviations.md` |
| `b750766` | A-1 `File.optimize_file` + atribut kelas controller File dari manifest; `read/file/run_doc_method_file(_admin)`, `write/file/optimize_file` (reset); A-2 S-WWW-12 dipecah; D-2 S-HTTP-02; S-HTTP-21 (a); DEV-31 |
| `ba628e5` | C-1 `forbid` realtime sejak ack CONNECT (fase subscribe); uji mock; mutasi skip-self tertangkap |
| `63012a2` | D-7 entri riwayat revisi plan K-G2-1..9/K-W3-1..9; D-8 `py_mimetypes.json` di `THIRD_PARTY_NOTICES.md`, draf [ADR 0006](../adr/0006-notice-port-perilaku-pihak-ketiga.md) |
| `2a2392c` | A-1 E2E `@M4` `desk-attach.spec.ts` langkah f: tombol Optimize form File |
| `b08492a` | Permintaan S18a: C-2 `d4_mode` di ringkasan difftest dan `--karat-log` wajib di gerbang ≥ M4; C-5 `h9_verdict` dan bawaan M4 di `scripts/e2e-karat.sh`; `interfaces.md` bagian 15 |
| (commit akhir) | handoff ini dan status perbaikan `review-g4.md` bagian 5 |

Butir tugas 3 (catatan S16): `e2e/scripts/gen-data.spec.ts` sudah me-logout di `afterEach` (satu tes, jadi tanpa
`afterAll` terpisah) dan `e2e/scripts/gen-data.sh` sudah memakai `--project=desk --project=www` sejak G4 `58f7fa7`;
diverifikasi tanpa oracle: `bash -n e2e/scripts/gen-data.sh`, `npx playwright test --list --project=gen-data` (1 tes) dan
`--list --project=desk --project=www --grep @M4` (11 tes). Tidak ada perubahan.

## Temuan dan statusnya

| Temuan | Status | Bukti |
| --- | --- | --- |
| A-1 (major) | diperbaiki | `optimize_file` di-port (`karat_doc::file::ops::optimize_file`, didaftarkan `FileController::methods`, dijalankan `ops::run_method_on`); `rest/mod.rs:doc_attr` membaca atribut kelas File dari manifest (`controller_attr`, `file_value_attr`): `optimize_file` dijalankan, fungsi kelas lain 403 modul `frappe.core.doctype.file.file`, atribut non-fungsi dan nama tak ada 500 seperti oracle. `read/file/run_doc_method_file` 15/15 dan `_admin` 4/4 oracle hidup vs Karat dan self-check (dulu 501). `write/file/optimize_file` oracle vs Karat lulus (mode shared, sebelum diberi reset) dan self-check Karat vs Karat dengan reset. E2E `desk-attach` langkah f lulus kedua target. Manual: `user_limited` 17.571 → 11.158 byte (PIL 6.463, DEV-35) |
| A-2 | diperbaiki (registri) | S-WWW-12 per bagian: (a) `/update-password` M5 `SPEC.md:357`; (b) PrintPage, `/printview`, `/printpreview` M6 `SPEC.md:361`, `/confirm_workflow_action` M6 `SPEC.md:359`; (c) `/qrcode`, `/third_party_apps`, `/complete_signup` M7 `SPEC.md:81`; (d) sisanya `Permanen (SPEC.md:74)`. DEV-31 disesuaikan. **Menyimpang dari tabel ORCH `decisions.md` (S-WWW-12 → Permanen)**, lihat "Untuk ORCH" |
| B-1 (major) | diperbaiki | `pdf.rs:scan` fail-closed untuk string tak tertutup, `stream` di luar objek/kedua/kamus tak terbaca utuh/tanpa `endstream`, kepala `n g obj` di data stream biasa/komentar/string, `/Type` tak langsung, kata kunci objek/stream dan `/ObjStm`/`/JS` (komentar/string) di isi object stream. Golden pypdf `g4b1_c0..c7` (c0 False, c1-c7 True). `write/file/pdf` 21/21 oracle hidup vs Karat |
| B-2 (major) | diperbaiki | Kamus objek di-parse paling banyak sekali; berkas reviewer 2,1 MB 417 dalam 0,13 dtk (dulu 117,9 dtk debug). Uji `biaya_pindai_linear` (4 varian 1-3 MB < 10 dtk debug) |
| B-3, B-4, B-5, B-6, C-3, C-4 (M7) | tetap M7 | Tidak dikerjakan (K-G3-11 berlaku sama); rincian dan saran di review-g4.md bagian 3 |
| C-1 | diperbaiki | `sio::check_forbidden_before_trigger`; uji `forbid_menangkap_event_fase_subscribe`; mutasi skip-self `handlers.rs` menggagalkan `desk/limited/realtime_doc` #2/#4; enam skenario ber-`forbid` lulus tanpa mutasi |
| C-2 (S18) | bagian `ci.sh` S18a `c1165e2`; bagian `karat-difftest` G4-fix `b08492a` | `d4_mode` di `DIFFTEST_SUMMARY_OUT`; `--milestone` ≥ M4 tanpa `--karat-log` exit 2 |
| C-5 (S18) | uji S18a `c1165e2`; ekstraksi G4-fix `b08492a` | `h9_verdict`; `ci-e2e-report-test.sh` 68/0 |
| D-1 (major) | diperbaiki (bersama K-G4-1) | Satu titik `exec.rs:mask` menutup `get_value` v1/v2, `get_list`, `/api/resource`, `/api/v2/document`, `reportview.get`/`get_list`/`export_query` (baris total), `get_group_by_count`; uji unit `mask_kolom_sumber_dev45` |
| D-2 | diperbaiki | S-HTTP-02 menyebut `frappe.desk.reportview.get_filter_dashboard_data` (`reportview.py:940`) |
| D-3 | diperbaiki (`deviations.md`) | Pembuka mencatat DEV-38 cadangan U6 dan daftar DEV yang dirujuk langkah skenario; `CLAUDE.md` milik S18 (S18a sudah menulis "DEV-1..45; DEV-26 tidak dipakai, DEV-38 cadangan") |
| D-7 | diperbaiki | Entri riwayat revisi plan "12 Des 2026, di G2 dan sesudah gelombang 3" |
| D-8 | sebagian (data) + draf ADR | `py_mimetypes.json` di paragraf data `THIRD_PARTY_NOTICES.md`; kebijakan notice port perilaku pihak ketiga menunggu ORCH/user ([ADR 0006](../adr/0006-notice-port-perilaku-pihak-ketiga.md), rekomendasi B) |
| D-4, D-5, D-6, D-9 (S18) | S18a `d5d982c` | Lihat handoff-s18.md |

## Antarmuka nyata

Dicatat di [interfaces.md](interfaces.md) bagian 15. Ringkas:

- `DocController::methods()` kini dipakai `karat_doc::ops::run_method_on` (method whitelisted controller yang di-port;
  `karat_doc::file::METHODS` = `optimize_file`). Kwargs tak dikenal `TypeError "<Kelas>.<m>() got an unexpected
  keyword argument"`.
- `karat_desk::rest::DocAttr::{WhitelistedIn, NotWhitelistedIn}` dan `CONTROLLER_ATTRS` (`File` saja). DocType
  `Ported` lain (Report, Notification Settings, widget Desk) tetap D-4 S-HTTP-21 (a) untuk atribut kelas controller;
  menambah DocType berarti menambah penentu nilai atribut non-fungsinya (properti, atribut kelas, atribut `__init__`).
- `exec.rs:mask(q, out, labels)` (privat); `run` menyalin `Table.columns` hanya bila ada field ber-mask.
- `pdf.rs` (privat): `skip_string -> Option<usize>`, `StreamDict::{parse_whole, is_objstm -> Result}`,
  `has_object_header`, `hidden_region`.
- `sio::check_forbidden_before_trigger`; karat-difftest `require_karat_log`, kunci ringkasan `d4_mode`.
- `scripts/e2e-karat.sh`: `h9_verdict MNUM MILESTONE ISSUE...`, bawaan `KARAT_MILESTONE=M4`. Skrip ini diubah G4-fix
  (milik G4-fix/G5); tidak ada agen lain yang menjalankannya saat diubah (S18a sudah selesai).

## Cara uji

```text
# uji unit (tanpa DB)
cargo test -p karat-doc --lib file::pdf        # B-1, B-2 (golden g4b1_*, struktur_penyembunyi_fail_closed, biaya_pindai_linear)
cargo test -p karat-db --lib query::exec       # DEV-45 (mask_kolom_sumber_dev45, kolom_hasil_dengan_bintang)
cargo test -p karat-desk --lib rest::tests     # A-1 (atribut_kelas_controller_file)
cargo test -p karat-difftest --test sio_client # C-1 (forbid_menangkap_event_fase_subscribe)
cargo test -p karat-difftest --bin karat-difftest  # C-2 (gerbang_m4_wajib_karat_log, ringkasan_memuat_d4_mode)
KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry
bash scripts/ci-e2e-report-test.sh; bash scripts/ci-parallel-test.sh
# difftest oracle hidup vs Karat pribadi (karat-difftest --milestone M4 --karat-log <log> --only-exact ...)
write/file/pdf  read/perm/mask_alias  read/file/run_doc_method_file  read/file/run_doc_method_file_admin
desk/limited/realtime_doc  desk/limited/realtime_list  desk/realtime/{doc_list_update,no_event,attachment_docinfo,if_owner_share}
# E2E
E2E_KARAT_PORT=... E2E_KARAT_DB=... KARAT_MILESTONE=M4 scripts/e2e-karat.sh tests/desk-attach.spec.ts
scripts/e2e-oracle-local.sh tests/desk-attach.spec.ts
```

Hasil di G4-fix: semua di atas hijau. `make check` (fmt, clippy `-D warnings`, `cargo test --workspace`) lulus pada run
akhir (rc 0, 81 biner uji); run sebelumnya gagal satu kali di flake pra-ada `karat-difftest
runner::tests::window_request_bukti_awalan_waktu_nama_hash` (batas desidetik jam saat mesin terbebani; lulus 3/3 diulang
sendiri, lihat "Isu terbuka"). Uji integrasi DB `KARAT_TEST_SITES=… cargo test -p karat-db -p karat-doc -p karat-desk`
terhadap DB pribadi yang baru dipulihkan: lulus. `cargo deny check`: advisories, bans, licenses, sources ok.
`karat-difftest --check`: 537 skenario valid (5.306 langkah). `KARAT_STUB_GATE=M4 stub_registry` 13/13,
`todo_registry` 2/2.

## Skenario untuk jendela S18b

| Skenario | Jenis | Yang perlu dijalankan di jendela |
| --- | --- | --- |
| `write/file/optimize_file` | **baru, `isolation: reset`** | Self-check oracle berpemulihan (`DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only-exact write/file/optimize_file`) dan oracle vs Karat berpemulihan (ikut `ci.sh full`). Diberi reset karena pada self-check kedua sisi mengunggah isi yang sama ke satu oracle, sehingga dedup `content_hash` membuat `optimize_file` sisi A tidak menulis di tempat. Oracle vs Karat tanpa pemulihan sudah lulus di oracle hidup (berkas `e2e-` dihapus) |
| `read/perm/mask_alias`, `read/file/run_doc_method_file`, `read/file/run_doc_method_file_admin` | baru, shared (hanya baca) | Lulus oracle hidup vs Karat dan self-check; ikut CI biasa |
| `write/file/pdf` | berubah (+6 langkah 417), shared | Lulus oracle hidup vs Karat (21 PASS, dbdiff kosong) dan self-check |
| `desk/limited/realtime_doc` dkk. (`forbid`) | tidak berubah, harness berubah (C-1) | Lulus oracle hidup vs Karat |

Verifikasi tulis oracle yang tersisa untuk S18b: hanya self-check reset `write/file/optimize_file` di atas. Tidak ada
temuan PLAUSIBLE.

## Registri (untuk S18)

- `docs/stubs.md` tetap 67 baris; tidak ada baris baru/hapus. Berubah: S-HTTP-21 bagian (a) mengeluarkan controller
  File (M4 `SPEC.md:410`); S-WWW-12 kini bertingkat (a) M5 `SPEC.md:357`, (b) M6 `SPEC.md:361`/`:359`, (c) M7
  `SPEC.md:81`, (d) `Permanen (SPEC.md:74)`; S-HTTP-02 nama modul `get_filter_dashboard_data`. Kelas tetap: D-4 57,
  diam 6, D-4+diam 4; 13 pengecualian biaya bernama tidak berubah (ADR 0003 tidak perlu disentuh). Baris Permanen kini
  hanya bagian (d) S-WWW-12 dan baris Permanen lain yang sudah ada; laporan Gate 2 (U3/E-21) sebaiknya menyebut bahwa
  halaman ber-FR (`/update-password`, print view, 2FA/OAuth) kini ber-milestone, bukan non-goal.
- `docs/deviations.md`: DEV-45 baru (baris tabel), DEV-36 diperluas (B-1/B-2), DEV-31 contoh disesuaikan, pembuka
  memuat DEV-38 cadangan U6 dan catatan penutupan M4 (langkah ber-`deviation`: DEV-9, DEV-19, DEV-23, DEV-25, DEV-32,
  DEV-39, DEV-45; `ignore` DEV-1/22/29; aturan dbdiff DEV-37). Bagian "Bug upstream yang ditiru" kini kosong (entri
  dipindah ke DEV-45). Nomor berikutnya DEV-46.
- **Kandidat GHSA untuk laporan Gate 2 (K-G4-1)**: DEV-25 (`update_child_table`), DEV-42 (berkas privat lewat varian
  huruf `file_url`), DEV-45 (nilai field ber-mask lewat alias; jalur paling langsung `frappe.client.get_value` v1 dan
  v2: satu panggilan per dokumen lewat `filters`, mis. `fieldname=["masked_note as m"]`; juga `get_list`,
  `/api/resource`, `/api/v2/document`, `reportview.get`/`get_list`/`export_query` termasuk baris total, sidebar
  group-by `get_group_by_count`, dan fungsi agregat `{"MAX": field}`). B-1/B-2 adalah bug Karat (bukan upstream), jadi
  bukan kandidat GHSA.
- **E-18 (laporan)**: langkah 5xx tiruan oracle bertambah 11 (`read/file/run_doc_method_file` #8-#15,
  `read/file/run_doc_method_file_admin` #1-#3; AttributeError/NotImplementedError/TypeError builtin seperti oracle), jadi
  daftar gladi resik G4 534 langkah di 143 skenario menjadi ±545 di 145; angka resmi dari ringkasan `difftest:5xx` run
  S18b. 501 Karat dan 5xx khusus Karat tetap 0 di skenario yang tersentuh.

## Upstream map (untuk S18, gelombang 5)

| Upstream (path:fungsi) | Karat (path:fungsi) |
| --- | --- |
| `frappe/core/doctype/file/file.py:File.optimize_file` (1058-1089) | `crates/karat-doc/src/file/ops.rs:optimize_file` (`karat_doc::file::METHODS`) |
| `frappe/core/doctype/file/file.py:File.validate_file_url_matches_record` (1049-1056) | `crates/karat-doc/src/file/ops.rs:validate_file_url_matches_record` |
| `frappe/model/document.py:Document.run_method` (method controller) | `crates/karat-doc/src/ops.rs:run_method_on` |
| `frappe/__init__.py:is_whitelisted` + `frappe/handler.py:run_doc_method` (`getattr`) untuk kelas `File` | `crates/karat-desk/src/rest/mod.rs:{doc_attr, controller_attr, file_value_attr}` |
| `frappe/core/doctype/file/file.js:24-28, 119-121` (tombol Optimize) | E2E `e2e/tests/desk-attach.spec.ts` langkah f |
| `frappe/query_builder/utils.py:mask_fields`, `frappe/model/utils/mask.py:{mask_dict_results, mask_list_results, mask_pluck_results}` (DEV-45) | `crates/karat-db/src/query/exec.rs:{mask, source_masked, result_column}` |
| `frappe/client.py:get_value`, `frappe/desk/reportview.py:{get, get_list, export_query}`, `frappe/desk/listview.py:get_group_by_count` (jalur DEV-45) | `crates/karat-db/src/query/exec.rs:mask` (satu titik) |
| `frappe/utils/pdf.py:pdf_contains_js` (pypdf `_reader.py:PdfReader.get_object`, `read_object_header`, `_get_object_from_stream`) | `crates/karat-doc/src/file/pdf.rs:{scan, has_object_header, hidden_region, StreamDict::parse_whole, StreamDict::is_objstm, skip_string}` |
| `frappe/realtime/handlers.js:notify_subscribed_doc_users` (harness) | `crates/karat-difftest/src/sio.rs:check_forbidden_before_trigger` |

## Untuk ORCH

- **A-2 menyimpang dari tabel ID stub ORCH** (`decisions.md`: S-WWW-12 "Path website di luar daftar M4-D7" →
  `Permanen (SPEC.md:74)`). G4-fix memecahnya mengikuti riset `www.md` 5.2/5.3 karena `SPEC.md:74` tidak mencakup print
  view HTML (FR-DESK-13 M6) maupun 2FA/OAuth (`SPEC.md:81` "Ditunda ke M7, bukan ditolak"). Bila ORCH/user tetap ingin
  semuanya permanen, itu memperluas U3 dan perlu butir keputusan Gate 2; pembalikan cukup di kolom "Dihapus di"
  S-WWW-12 dan DEV-31.
- **D-8**: draf ADR 0006 (notice port perilaku pihak ketiga, rekomendasi B) menunggu keputusan; `THIRD_PARTY_NOTICES.md`
  bukan path S18, jadi bila diterima perlu baris kepemilikan.
- **D-4**: anotasi `plan.md` 5.3 baris 2c dan `realtime.md:708` (permintaan S18a butir 4) tidak dikerjakan G4-fix.
- Permintaan S18a butir 3 (`docs/difftest.md`, kunci `history.tsv` baru) tetap untuk G5; G4-fix hanya menambah
  dokumentasi `d4_mode` dan `--karat-log` wajib.

## Isu terbuka

1. **Flake pra-ada** `karat-difftest runner::tests::window_request_bukti_awalan_waktu_nama_hash`: gagal sekali di
   `make check` (langkah 2 mendapat awalan waktu desidetik berikutnya `o9l...` di satu sisi), lulus 3/3 diulang dan pada
   run ulang. Tidak disentuh G4-fix; kandidat perbaikan uji (awalan dari jendela request, bukan `now_ds()` di dua
   panggilan) untuk G5/M5.
2. `e2e/tests/data/oracle-methods.json` (audit G12) tidak dibangkitkan ulang: `run_doc_method` sudah terdaftar di
   registri Karat, jadi langkah Optimize tidak mengubah hasil audit; regenerasi bila S18b menjalankan `npm run gen-data`.
3. S-HTTP-21 (a) tersisa untuk DocType `Ported` selain File (M6) dan dunder; tidak dipanggil Desk user biasa.
4. Tindakan manual user (K-G4-6) dari review G4: lihat review-g4.md bagian 7. G4-fix sendiri: lihat "Lingkungan dan
   pembersihan".

## Lingkungan dan pembersihan

- Oracle: hanya baca, ditambah dokumen ber-nama hash milik skenario/spec (`e2e-` File dan KT Attach) yang dihapus
  skenario/spec itu sendiri; penjaga counter/seed 51 entri tetap di setiap run; sesi Administrator dari skenario
  `as: Administrator` di-logout teardown. Akhir tahap: `tabSessions` 0, tidak ada File `e2e-`/`research-m4-` maupun KT
  Attach `e2e-`. Tidak membuka workspace ber-chart, tidak memanggil `dashboard_chart.get`, tidak ada jendela eksklusif.
  Fungsi murni pypdf/PIL dijalankan di container backend lewat `python -I` dengan data dari stdin (tanpa tulis).
- Karat pribadi: proses `karat serve` 18517 dan proses E2E 18517/18617 dimatikan; DB `karat_m4g4f` dan
  `karat_m4g4f_pristine` di-DROP, user `karat_m4g4f`@`%` di-DROP, `var/sites-karat_m4g4f` dihapus, 44 kunci
  `karat_m4g4f|*` Redis Karat dihapus (`flush_karat_redis`). `socketio_auth_secret` tidak di-`DEL` (K-G2-9: hanya di
  pembersihan gerbang; S18b menyusul).
- Mutasi uji C-1 di `crates/karat-realtime/src/handlers.rs` dipulihkan sebelum commit (diff kosong) dan biner Karat
  dibangun ulang.
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-g4fix/` (±336 KB): hanya skrip kecil, log, pesan commit, dan
  `opt.jpg` uji; salinan biner, artefak Playwright, dan ekstrak `fixtures/files.tar` sudah dihapus.
- Sisa milik tahap lain yang terlihat: `var/sites-karat_m4r50` (verifikator review G4 D-1, 13 Des 04.08) masih ada;
  tidak disentuh G4-fix (bukan milik tahap ini), dicatat untuk ORCH/S18b di review-g4.md bagian 7.
- Disk `/` sisa 11 GB (di atas batas lapor 8 GB).
