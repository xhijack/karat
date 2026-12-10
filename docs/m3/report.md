# M3: laporan penutupan (Gerbang 4, dimutakhirkan Gerbang 5)

Tanggal: 10 Desember 2026 (Gerbang 4); dimutakhirkan 11 Desember 2026 oleh Gerbang 5 (K26, penutupan gelombang 5).
Penulis: Gerbang 4 (S16 penutupan, K23) dan Gerbang 5 (K26), masing-masing satu-satunya agen berjalan. Upstream: frappe
v16.63.1. Rentang commit M3: `git log 5cca9ae..HEAD`.

## 1. Ringkasan

M3 (tulis lengkap) selesai. Ketujuh butir acceptance (empat dari SPEC M3 ditambah tiga syarat rencana: registri
stub, ADR 0004, CI) lulus. HEAD kode penutupan `0e4b029`: `KARAT_MILESTONE=M3 scripts/ci.sh full` LULUS
(`20261210T072122Z`); commit dokumen `9f4ee45` juga LULUS CI penuh (`20261210T080252Z`, bagian 10). Gerbang 4 menemukan
satu divergensi nyata saat integrasi (jalur cepat `load_from_db` untuk nama int, bagian 7) dan memperbaikinya setia
upstream tanpa melonggarkan skenario. Commit Gerbang 4: `6bc1a82` (CI bergerbang M3), `4113bca` (L7-04, L7-05),
`9ee875e` (L7-01, L7-03), `e81ebc1` (dokumen penutupan), `0e4b029` (jalur cepat `load_from_db`), `9f4ee45` (status M3
selesai, CHANGELOG, angka acceptance).

**Gelombang 5 (Adendum orchestrator 4, K25–K27).** Lensa review L1 diulang dalam lima sub-lensa (bagian 7, subbagian
"Gelombang 5"): 24 temuan, semuanya terkonfirmasi (0 dibantah, 0 uncertain) dan semuanya diperbaiki S22 dalam 13 commit
(`ece49b1`, `6bc7bb1`, `723bcba`, `9f31f32`, `f1bbb5d`, `c71fd74`, `63fa8b4`, `6178ce8`, `e7ee8af`, `93969b4`,
`29f66d9`, `ca9bb2d`, `38fc557`) dengan 13 skenario `review_*.yaml` baru; tanpa DEV baru, ID stub baru, atau dependency
baru. Hasil integrasi Gerbang 5:
- Perbaikan S22 tidak membutuhkan perbaikan integrasi. HEAD kode `38fc557` LULUS `KARAT_MILESTONE=M3 scripts/ci.sh full`
  (`20261210T194304Z`); suite `scenarios/write/**` (111 file, 110 bergerbang M3) berpemulihan lulus dua kali dengan hasil
  identik; self-check `write/` berpemulihan `--repeat 2` lulus.
- CI penuh untuk commit dokumen pertama Gerbang 5 (`c6a2beb`, `20261210T203002Z`) **GAGAL** di tahap `difftest`, padahal
  kodenya sama dengan `38fc557`. Penyebabnya dua nondeterminisme skenario/harness, bukan perilaku Karat (bagian 7,
  "Temuan integrasi Gerbang 5"):
  - `write/perm/mask_restore` membandingkan `posting_dt` default `now` yang di Version diformat presisi detik. Diperbaiki
    `ab56efe` dengan mematok `posting_date`/`posting_dt` seperti `write/version/*`; asersi tidak berubah.
  - Nama hash oracle yang kebetulan seluruhnya angka tidak ditokenkan normalizer (`desk/savedocs_errors`, M1). Dicatat
    sebagai isu terbuka (bagian 11), tidak diubah di gerbang.
- HEAD kode baru `ab56efe` LULUS CI penuh (`20261210T205459Z`). Suite `write/**` berpemulihan lulus dua kali lagi dengan
  hasil identik (run `1796937434`, `1796937799`), dan self-check `write/ --repeat 2` lulus (222/222, run `1796938124`).
- CI commit dokumen kedua `8e7d349` (`20261210T213833Z`) juga **GAGAL** di `difftest`, dengan pola harness yang sama:
  `write/validate/mandatory` langkah 8 mencetak nama hash di teks exception, dan nama itu tidak memuat angka di kedua
  sisi (`gkmvcetbic` / `gkmcksvobd`). Kode tidak berubah sejak `ab56efe` (bagian 7 dan 11).
- Run akhir untuk commit dokumen ini: bagian 10.

Ketujuh butir acceptance tetap lulus di HEAD kode `ab56efe`, jadi status "M3 selesai" dipertahankan (K27). Sisa
cakupan review L1 (35 butir daftar periksa yang belum diperiksa setelah putaran 2) dicatat sebagai isu terbuka (bagian
11) dan pertanyaan (bagian 12).

## 2. Acceptance M3

| # | Butir acceptance | Status | Bukti |
| --- | --- | --- | --- |
| 1 | Suite difftest `write/` lulus 100%: respons sama, selisih isi DB kosong setelah normalisasi | LULUS | **Gerbang 5, HEAD kode `ab56efe`** (setelah skenario `mask_restore` dipatok): dua run berpemulihan `--milestone M3` (DB `karat_m3g5`, run `1796937434` dan `1796937799`) dengan angka sama persis dengan run `38fc557` di bawah (110/110 bergerbang, 1184 PASS / 8 FAIL / 2 DEV, dbdiff skenario 110 PASS, dbdiff penuh dan 10/10 segmen LULUS, 0 "timestamp bergeser"); status per langkah dan kode HTTP identik antara kedua run dan juga dengan run `38fc557`. Self-check `write/ --repeat 2` berpemulihan (run `1796938124`): 222/222, 2186 PASS. CI `20261210T205459Z ab56efe difftest ok 1082s` (oracle vs Karat 364 bergerbang lulus, 0 gagal; self-check 371/371). **Gerbang 5, HEAD kode `38fc557`**: dua run berpemulihan `--milestone M3` (`DIFFTEST_RESTORE=all`, DB `karat_m3g5`, port 18290, run `1796933177` dan `1796933563`): 111 skenario, 110 bergerbang M3 lulus, 0 gagal; 1 di luar gerbang (`write/api/csrf_user_desk`); langkah 1184 PASS / 8 FAIL / 2 DEV di kedua run (8 FAIL semua di `csrf_user_desk`, 2 DEV = DEV-25 `write/child/move_row`); status per langkah dan kode HTTP identik antar run (diff kosong); dbdiff skenario 110 PASS (satu-satunya FAIL di `csrf_user_desk`); dbdiff penuh LULUS; segmen sebelum reset 10 diambil, 10 LULUS; 0 "timestamp bergeser". Self-check `write/ --repeat 2` berpemulihan (run `1796933902`): 222/222 skenario, 2186 PASS, 0 FAIL. CI: `20261210T194304Z 38fc557 difftest ok 1105s` (oracle vs Karat 371 skenario: 364 bergerbang lulus, 0 gagal, 7 di atas gerbang; self-check 371/371). **Gerbang 4**: dua run berpemulihan `--milestone M3` (DB `karat_m3g4`, run `1796888579` dan `1796888910`): 98 skenario, 97 bergerbang M3 lulus, 0 gagal; 1 di luar gerbang (`write/api/csrf_user_desk` berlabel M4, `/desk` non-Administrator S-BOOT-01); langkah 1088 PASS / 8 FAIL / 2 DEV di kedua run (8 FAIL semua di `csrf_user_desk`, 2 DEV = DEV-25 `write/child/move_row`); status per langkah identik antar run (diff kosong). dbdiff skenario 97 PASS (satu-satunya FAIL di `csrf_user_desk`); dbdiff penuh LULUS; segmen sebelum reset 10 diambil, 10 LULUS; 0 "timestamp bergeser". Self-check `write/ --repeat 2` berpemulihan: 196/196 skenario, 2020 PASS. CI: `20261210T072122Z 0e4b029 difftest ok 1016s` |
| 2 | Jalur error: mandatory, Link tidak valid, duplikat, konflik `modified`, transisi `docstatus` ilegal, izin ditolak | LULUS | Skenario bergerbang dalam run butir 1 (Gerbang 4 dan Gerbang 5), ditambah skenario gelombang 5 `write/lifecycle/review_docstatus_big`, `review_docstatus_big_perm` (`docstatus` di luar i64: izin, `modified` usang, nama tidak ada), `write/perm/review_no_perm_falsy_name`, `write/validate/review_link_value_type`, `write/naming/review_name_u64`: `write/validate/mandatory`, `write/errors/link_client`, `write/validate/select_link`, `dynamic_link`, `write/errors/duplicate_v2`, `write/validate/unique_duplicate`, `write/errors/modified_{client,v1,v2}`, `write/errors/docstatus_{client,v2}`, `write/lifecycle/docstatus_errors`, `write/perm/{perm_write,perm_create,permlevel,permlevel_no_read,share_write}`, `write/lifecycle/limited_token` (K20 `write/errors/` per pintu masuk) |
| 3 | 50 insert paralel ke `KT Series` tanpa nama ganda | LULUS | Gerbang 5: CI `20261210T205459Z ab56efe` dan `20261210T194304Z 38fc557` `difftest:parallel-p1-oracle ok -` dan `...parallel-p1-karat ok -` (2xx 50/50 kedua sisi, `tabSeries.current` 3 -> 53, 50 baris); keempat run suite `write/` Gerbang 5 juga 50/50 kedua sisi. Gerbang 4: P1 (`KT-.####`, sesi Administrator, n=50, pool Karat 8 = `workers × threads` oracle, K18): CI `20261210T072122Z 0e4b029 difftest:parallel-p1-oracle ok -` dan `...parallel-p1-karat ok -`: 2xx 50/50 kedua sisi, `tabSeries.current` 3 -> 53, 50 baris; dua run suite butir 1 juga 50/50 kedua sisi |
| 4 | Uji bolak-balik: DB hasil Karat lolos `bench migrate` di oracle tanpa perubahan skema | LULUS | Gerbang 5: `20261210T205459Z ab56efe difftest:roundtrip ok -` dan `20261210T194304Z 38fc557 difftest:roundtrip ok -`, keduanya: `bench migrate` atas `karat_difftest` (17 tabel berubah dari pristine) rc=0, `get_doc` 455 dokumen tanpa yang buruk, skema sebelum = sesudah (6989 baris). Gerbang 4: `20261210T072122Z 0e4b029 difftest:roundtrip ok -`: `bench migrate` atas `karat_difftest` (15 tabel berubah dari pristine) rc=0, `get_doc` 413 dokumen tanpa yang buruk, skema sebelum = sesudah (6989 baris) |
| 5 | Tidak ada stub ber-"Dihapus di" M3 | LULUS | Gerbang 5 di `38fc557`: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 5/5 (juga tahap `rust` CI `20261210T194304Z 38fc557 rust ok 88s` dan `20261210T205459Z ab56efe rust ok 87s`); registri tetap 82 baris, S22 hanya mengubah isi S-DOC-08, S-DOC-12, S-DOC-20 (bagian 7). Gerbang 4: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` lulus (juga diekspor tahap `rust` CI, `20261210T072122Z 0e4b029 rust ok 99s`); skrip ADR 0003 di `0e4b029`: 82 baris, 0 memuat M3 |
| 6 | ADR 0004 diterima | LULUS | `docs/adr/0004-strategi-controller.md` Status "diterima (opsi D, varian D+)", 8 Desember 2026 |
| 7 | `scripts/ci.sh full` hijau dengan gerbang M3 | LULUS | Gerbang 5: HEAD kode `ab56efe` `20261210T205459Z` semua tahap `ok` ("ci: LULUS untuk ab56efe"); sebelumnya `38fc557` `20261210T194304Z` LULUS dan commit dokumen `c6a2beb` `20261210T203002Z` serta `8e7d349` `20261210T213833Z` GAGAL di `difftest` (nondeterminisme skenario dan normalizer nama hash, bagian 7); run akhir untuk commit dokumen Gerbang 5: bagian 10. Gerbang 4: `20261210T072122Z 0e4b029` semua tahap `ok` ("ci: LULUS untuk 0e4b029"); run akhir untuk commit dokumen `9f4ee45`: `20261210T080252Z 9f4ee45` semua tahap `ok` ("ci: LULUS untuk 9f4ee45", bagian 10) |

Waktu tahap CI (G14), dari `target/ci/history.tsv`:

| Tahap | `6bc1a82` (`20261210T062241Z`) | `e81ebc1` (`20261210T065245Z`) | `0e4b029` (`20261210T072122Z`) | `38fc557` (`20261210T194304Z`, G5) | `c6a2beb` (`20261210T203002Z`, G5) | `ab56efe` (`20261210T205459Z`, G5) |
| --- | --- | --- | --- | --- | --- | --- |
| oracle | 8s ok | 8s ok | 8s ok | 8s ok | 8s ok | 8s ok |
| rust | 85s ok | 138s ok | 99s ok | 88s ok | 86s ok | 87s ok |
| audit | 3s ok | 3s ok | 2s ok | 3s ok | 3s ok | 3s ok |
| e2e-oracle | 23s ok | 23s ok | 22s ok | 23s ok | 23s ok | 22s ok |
| difftest (termasuk P1–P4 dan roundtrip) | 793s ok | 828s **GAGAL** (bagian 7, temuan integrasi) | 1016s ok | 1105s ok | 1072s **GAGAL** (bagian 7, temuan integrasi G5) | 1082s ok |
| e2e-karat | 65s ok | 60s ok | 58s ok | 59s ok | 60s ok | 59s ok |

`6bc1a82` belum memuat segmen L7-04; kenaikan waktu `difftest` `0e4b029` berasal dari 10 dbdiff penuh segmen; kenaikan
`38fc557` dari 13 skenario `review_*.yaml` gelombang 5 (self-check dan oracle vs Karat 371 skenario, sebelumnya 358).

## 3. Ketertelusuran 13 baris stub asal ber-M3 (K9)

Setiap klausa baris lama (`git show c3af727:docs/stubs.md`) menuju commit/skenario yang menutupnya, atau ID penerus
tertutup (himpunan U2: S-DOC-12..20, S-HTTP-21, S-DESK-01, ditambah perluasan S-DOC-08/09, S-HTTP-02, S-MISC-05).

| Baris asal | Klausa | Ditutup oleh |
| --- | --- | --- |
| S-HTTP-11 | Guest memanggil method `allow_guest` non-`xss_safe` dengan string bertag HTML: D-4 | `2d8d021` (K7: `sanitize_html` atas `form_dict` lewat `spawn_blocking`); skenario `write/validate/guest_sanitize`, `write/api/guest`. Dihapus |
| S-HTTP-15 | `clean_html` pesan `msgprint`: tag di luar daftar izin di-escape | `1afb015` (ammonia, M3-D8; selisih advisory DEV-27), `99a8067` (corpus golden). Dihapus |
| S-HTTP-16 | Rute tulis REST v1 `POST/PUT/DELETE /api/resource`, v2 `POST/PATCH/PUT/DELETE /api/v2/document` D-4 setelah routing | `73a0281` (create/update v1, v2), `1a239fc` (DELETE v1/v2); skenario `write/api/rest_v1_create`, `rest_v1_update`, `rest_v2_crud`, `rest_child`. Dihapus |
| S-HTTP-17 | `execute_doc_method` v1/v2 dan `run_doc_method`: method whitelisted, atribut bukan teks, deskriptor D-4 | `ffb62fb` (execute_doc_method v1/v2, `PERMISSION_MAP`), `c1a992b` (`run_doc_method` atas dokumen di memori); skenario `write/api/doc_method`, `run_doc_method`. Sisa `rename` (M7), `add_comment` (M5), method controller (M6), `as_csv`: **S-HTTP-21**. Dihapus |
| S-AUTH-09 | `update_user_metadata(run_notifications=True)` saat login, Notification aktif untuk User: D-4 | Ditulis ulang ke **M6** (`e641409`): Notification `evaluate_alert` butuh `safe_eval` (Q1, `SPEC.md:45`) dan Email Queue (`SPEC.md:412`). Baris tetap, tanpa token M3 |
| S-DOC-01 | Controller Python tidak dijalankan; `getdoc`/`savedocs` hanya DocType ber-controller kosong | Registri controller ADR 0004 varian D+ (`fe9dad2`, `296bdd1` K6 `Internal`/controller Comment sempit); jalur simpan/submit/cancel/hapus DocType `Unported` dan sisanya pindah ke **S-DOC-12** (`dbb2351`) |
| S-DOC-01 | DocType tidak dikenal di `getdoc` (oracle `ImportError` 500), DocType/child table virtual, `DocType`, DocType kustom beda huruf/spasi | Dipindah ke **S-DOC-12** bersama sisa jalur baca S-DOC-01 (`dbb2351`); bagian virtual M7 (`SPEC.md:83`). Baris S-DOC-01 dihapus |
| S-DOC-02 | `validate_higher_perm_levels`/`_restore_masked_fields_from_db` non-Administrator; default `:doctype` dan default user ganda | `85ec471` (perm_write, defaults); skenario `write/perm/*` (`mask_restore`, `permlevel_no_read`, `perm_write`, `defaults_user_perm`). Dihapus |
| S-DOC-03 | Penamaan selain hash: autoincrement, UUID, `amended_from`, Document Naming Rule, `field:`, `naming_series:`, `prompt`, `format:`, `#`, nama int | `a5632d4` (modul `naming/`), `76551f4` (`InvalidNamingSeriesError`, `InvalidUUIDValue`); skenario `write/naming/*`. Autoname "By script" dan `naming_series_variables`: **S-DOC-12**; `request_part` `monitor`: tetap S-HTTP-13 (M5). Dihapus |
| S-DOC-04 | Transisi submit/cancel/update after submit, `set_title_field` | `fe9dad2`; skenario `write/lifecycle/*` |
| S-DOC-04 | `fetch_from`, Link/Dynamic Link, repr `AssertionError` Link | `83ca1c9`, `13583f8`; skenario `write/validate/select_link`, `dynamic_link`, `fetch_from` |
| S-DOC-04 | Opsi Data (Email/Name/Phone/URL/IBAN), repr non-ASCII | `29f6085` (validator dengan corpus golden interpreter oracle), `f2dd676`; skenario `write/validate/email`, `data_options` |
| S-DOC-04 | Fieldtype Phone terisi (`phonenumbers`) | **S-DOC-13** (M7, penundaan tepi, pengecualian biaya Gate 2) |
| S-DOC-04 | Simpan Password | `8e20a02`, `f2dd676` (`_save_passwords`, E-14, DEV-21 jalur enkripsi); skenario `write/validate/password` |
| S-DOC-04 | Code Python | **S-DOC-14** (M6, spike Q1) |
| S-DOC-04 | `get_datetime` teks non-ISO (`dateutil`) dan timedelta | **S-DOC-15** (M5, penundaan tepi, pengecualian biaya Gate 2) |
| S-DOC-04 | `set_only_once` child table | `f2dd676`; skenario `c058eba` (`write/validate/set_only_once`) |
| S-DOC-04 | Pagar `follow_created_documents` | **S-DOC-19** (M5, FR-DESK-7) |
| S-DOC-04 | Link ke DocType virtual | **S-DOC-16** (M7, Virtual DocType) (`e641409`). Baris S-DOC-04 dihapus |
| S-DOC-04 | Bagian Version | `eb919d6` (lihat S-DOC-06) |
| S-DOC-05 | Nilai yang diteruskan upstream ke `sanitize_html` saat simpan: D-4 | `f2dd676` (`_sanitize_content`), `99a8067` (`karat_core::html`); skenario `write/validate/sanitize` |
| S-DOC-05 | Gambar data URL di Text Editor | **S-DOC-17** (M4, controller File) |
| S-DOC-06 | `format_value` diff Version (Datetime, Time, Duration, Markdown, Table MultiSelect, Currency, babel, `number_format`, `__link_titles`) | `eb919d6` (corpus golden 2325 kasus); skenario `write/version/*`. `_()` terjemahan dan locale selain en: perluasan **S-MISC-05** (M7); `getdate` teks non-ISO: **S-DOC-15**. Dihapus |
| S-DOC-07 | Dict di JSON (`json.dumps` ringkas), dict di Read Only, list | `f2dd676` (serializer); skenario `write/validate/coercion`. Angka di luar i64 (`int` Python tak terbatas): **S-DOC-20** (M7, penundaan tepi, pengecualian biaya Gate 2) |
| S-DOC-07 | List/dict sebagai nilai kolom (escape MySQLdb) | `b6e682e` (K13), skenario `f507ca3` (`write/validate/list_dict`) |
| S-DOC-07 | Field dan child table virtual | **S-DOC-16** (M7, Virtual DocType) |
| S-DOC-07 | Simpan dengan baris child, `update_single`, nama ganda non-hash | `6661958`, `eb41fa4` (child), `fe9dad2` (`update_single`), `c1670c8` (`DuplicateEntryError` 409, `UniqueValidationError` 417, 1406); skenario `write/child/*`, `write/lifecycle/single`, `write/validate/unique_duplicate`. Dihapus |
| S-DOC-11 | `savedocs` Submit/Update/Cancel, `doc` JSON bukan objek | `5ec1b87`; skenario `write/client/savedocs_actions`, `write/client/desk_cancel_discard`. `queue_in_background` (Submission Queue, lock `check_if_locked`): **S-DOC-18** (M5, FR-JOB). Dihapus |

## 4. Tabel "Dihapus di" lama ke baru (`git diff c3af727 -- docs/stubs.md`)

Registri: 83 baris di `c3af727` (dasar rencana M3), 82 baris di HEAD; 12 dihapus, 11 baru, 0 baris memuat token M3
(`KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 5/5). Hitungan skrip lampiran ADR 0003 (`--rinci`)
di HEAD: 82 / 55 lewat M4 / 51 murni / 4 campuran (S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01) / 27 semua ≤ M4 /
0 memuat M3, sama dengan `e641409` dan proyeksi penutupan M3.

| ID | "Dihapus di" lama (`c3af727`) | "Dihapus di" baru (HEAD) |
| --- | --- | --- |
| S-HTTP-11 | M3 (ammonia) | dihapus |
| S-HTTP-15 | M3 (ammonia) | dihapus |
| S-HTTP-16 | M3 (FR-API-1/2 tulis) | dihapus |
| S-HTTP-17 | M3 (method `Document`), M6 (controller) | dihapus (sisa ke S-HTTP-21) |
| S-AUTH-09 | M3 (Notification) | M6 (Notification `evaluate_alert`: `safe_eval` Q1 `SPEC.md:45`; Email Queue `SPEC.md:412`) |
| S-DOC-01 | M3 (FR-DOC), M6 (SDK controller) | dihapus (sisa ke S-DOC-12) |
| S-DOC-02 | M3 (FR-PERM jalur tulis, FR-DOC-4) | dihapus |
| S-DOC-03 | M3 (FR-DOC-3) | dihapus |
| S-DOC-04 | M3 (FR-DOC-6/7/9/10) | dihapus (sisa ke S-DOC-13/14/15/16/19) |
| S-DOC-05 | M3 (port ammonia) | dihapus (sisa ke S-DOC-17) |
| S-DOC-06 | M3, M7 (terjemahan) | dihapus (terjemahan ke S-MISC-05) |
| S-DOC-07 | M3 (FR-DOC-1, FR-DOC-4) | dihapus (virtual ke S-DOC-16) |
| S-DOC-11 | M3 (FR-DOC-9) | dihapus (sisa ke S-DOC-18) |
| S-HTTP-21 (baru) | — | (a) M7 `rename` (`SPEC.md:82`), M5 `add_comment` (`SPEC.md:411`), M6 method controller (`SPEC.md:404-412`); (b) `as_csv` = penundaan tepi FR-API-1 (`SPEC.md:336`) |
| S-DOC-12 (baru) | — | M4 (File, `SPEC.md:410`), M5 (`SPEC.md:411`), M6 (sisanya, SDK, `SPEC.md:412`); M7 (Virtual DocType `SPEC.md:83`) |
| S-DOC-13 (baru) | — | M7; penundaan proyek (tepi FR-DOC-3/FR-DOC-10, `SPEC.md:298/305/529`), fail-closed; pengecualian biaya bernama ADR 0003, diputuskan user di Gate 2 |
| S-DOC-14 (baru) | — | M6 (spike Q1) |
| S-DOC-15 (baru) | — | M5 (bersama S-QUERY-05, S-META-09); penundaan proyek, pengecualian biaya bernama (Gate 2) |
| S-DOC-16 (baru) | — | M7 (SPEC: Virtual DocType) |
| S-DOC-17 (baru) | — | M4 (controller File, FR-API-7) |
| S-DOC-18 (baru) | — | M5 (FR-JOB) |
| S-DOC-19 (baru) | — | M5 (FR-DESK-7) |
| S-DOC-20 (baru) | — | M7; penundaan proyek, pengecualian biaya bernama (Gate 2) |
| S-DESK-01 (baru) | — | M4 (aksi list Desk; runner M3-D4/DEV-29) |

Baris yang isinya berubah tetapi "Dihapus di"-nya tetap: S-HTTP-02 (method `frappe.client` tulis dan `delete_items`
keluar dari jalur heuristik), S-META-09 (kondisi Document Naming Rule atas field Time, `naming/rule.rs:get_timedelta`,
L6-04), S-QUERY-03 (rincian tiruan `sql_metadata`), S-MISC-05 (perluasan dari S-DOC-06: `_()` dan locale CLDR selain
en di diff Version), S-DOC-08 (handler `doc_events["*"]` no-op bersyarat per event, pagar Attach pindah ke S-DOC-17),
S-DOC-09 (`AfterCommit::Realtime` diantrekan lalu dibuang runner after-commit, M3-D4).

## 5. Beda dari SPEC

- **Penundaan tepi FR M3** (label jujur U2, fail-closed D-4): S-DOC-13 (fieldtype Phone, `phonenumbers`), S-DOC-15
  (teks tanggal/waktu non-ISO, timedelta, datetime ber-zona di jalur tulis), S-DOC-20 (angka di luar i64), dan bagian
  `as_csv` S-HTTP-21. S-DOC-13/15/20 adalah pengecualian biaya bernama ADR 0003 yang diputuskan user di Gate 2 SPEC
  (penutupan M4).
- **Errata** ([docs/spec-errata.md](../spec-errata.md)): E-11 (`idx` child tidak dinomori ulang), E-12 (uji
  bolak-balik per CI lokal, bukan malam), E-13 (permlevel: "nilai lama" hanya untuk dokumen lama), E-14 (enkripsi
  Password `_save_passwords` masuk M3 karena bagian `_validate` setiap simpan; SPEC menaruh FR-AUTH-6 di M5), E-15
  (aturan registri stub melewati M4, ADR 0003 B+). E-14 dan E-15 berstatus menunggu persetujuan user.
- **DEV-25, deviasi keamanan**: bug upstream `Document.update_child_table` (`UPDATE ... WHERE name`) yang memindah
  baris child milik induk lain tidak ditiru, termasuk `_save_passwords` yang tidak menulis/menghapus `__Auth` baris
  asing; diperluas gelombang 4 (L4-01, `966de1b`): jalur update after submit membandingkan baris asing dengan isi
  DB-nya seperti `frappe.get_doc`, jadi respons sama dengan oracle dan baris yang lolos tidak dipindah.
- **DEV-27**: sanitasi HTML memakai ammonia 4.1.9 (advisory) bukan 4.1.4 di nh3 0.3.7 oracle; terhadap nh3 0.3.8
  tinggal kelas `^` menjadi `%5E` di `url()` CSS (url 2.5.9).
- **DEV-28**: batas rekursi `is_json` tetap (52145) vs batas stack CPython.
- **DEV-29**: job `enqueue_after_commit` dijalankan sinkron setelah commit akhir, sebelum respons.
- **Diperluas**: DEV-1 (`bulk_update` `failed_docs[*].exc`), DEV-2 (uuid7, token Fernet), DEV-21 (tanpa
  `encryption_key` di jalur enkripsi = 500). DEV-26 dicadangkan dan tidak dipakai.
- **Bukan deviasi**: kesetaraan pool DB difftest (K18, `KARAT_DB_MAX_CONNECTIONS` = workers × threads gunicorn) adalah
  setelan deployment. K19: bacaan meta dingin di transaksi request setara upstream (lihat bagian 9).
- **Fail-closed D-4 di operasi massal** (S21, `40e854b`): `frappe.client.bulk_update` tidak menelan D-4 ke
  `failed_docs` walau upstream `except Exception`; request di-rollback dan dijawab 501 (dicatat di `docs/stubs.md`).
- **Label stub** (catatan S16, K8): label penundaan memakai frasa "milestone tulis lengkap", bukan token "M3",
  supaya gerbang registri tidak membacanya sebagai milestone.

## 6. Yang selesai

Rincian per FR dengan commit: `CHANGELOG.md` bagian M3. Ringkasnya: siklus hidup dokumen penuh (FR-DOC-1/2,
ADR 0004 varian D+), validasi tulis (FR-DOC-3), permlevel dan mask tulis (FR-DOC-4), default (FR-DOC-5), child table
(FR-DOC-6, DEV-25), semua mode penamaan dan `getseries` dengan locking upstream (FR-DOC-7/8), Version dan
`format_value` (FR-DOC-9), koersi (FR-DOC-10), hapus dan link balik (FR-DOC-11), izin jalur tulis (FR-PERM), enkripsi
Password (FR-AUTH-6 sebagian, E-14), REST tulis v1/v2 dan method dokumen (FR-API-1/2), `frappe.client` tulis,
`savedocs`, `delete_items` ≤ 10 (FR-API-3), `msgprint` dan kelas error baru (FR-API-5). Harness: dbdiff skenario dan
penuh (K17, segmen sebelum reset L7-04, cek pergeseran L7-05, masker `secret`), `isolation: reset`, uji paralel
P1–P4 (`--in-flight`), uji bolak-balik `bench migrate`, gerbang registri stub (`KARAT_STUB_GATE`), CI bergerbang M3.
Suite `scenarios/write/**`: 111 file (tanpa `dbdiff.yaml`; 98 di Gerbang 4), termasuk `write/errors/` (K20), 9
`review_*` gelombang 4 (K22), dan 13 `review_*` gelombang 5 (K25/K26).

## 7. Review adversarial (K22 gelombang 4, K25 gelombang 5)

Kode M3 (`git diff 5cca9ae HEAD -- crates/`) direview dalam 7 lensa (urutan K22: L1 lifecycle/validasi/penamaan, L2
hapus/backlinks/Version/format, L3 handler tulis, L4 keamanan izin tulis, L5 transaksi/konkurensi/pemetaan error, L6
aturan repo dan kesetiaan port, L7 mutu skenario). Setiap temuan diverifikasi skeptis terhadap upstream/oracle. Hasil
L1 gelombang 4 (0 temuan tanpa daftar yang diperiksa) tidak dihitung (K25); baris L1 di bawah adalah hasil ulang
gelombang 5 dalam lima sub-lensa (L1a..L1e), masing-masing dua putaran (p1, p2). Kolom Uncertain baru dipakai di
gelombang 5.

| Lensa | Temuan | Terkonfirmasi | Dibantah | Uncertain | Diperbaiki (commit) | Ditunda / catatan |
| --- | --- | --- | --- | --- | --- | --- |
| L1a lifecycle dan transisi `docstatus` (gel. 5) | 4 (p1 1, p2 3) | 4 | 0 | 0 | L1a-01 `63fa8b4` (dispatch tipe nama `load_from_db`); L1a-21 `29f66d9` (pagar global search DocType child); L1a-22 `93969b4` (`docstatus` di luar i64 baru gagal di `check_docstatus_transition`); L1a-23 `6bc7bb1` (`raise_no_permission_to` nama falsy) | — (8 butir daftar periksa belum diperiksa setelah p2) |
| L1b validasi (gel. 5) | 6 (p1 4, p2 2) | 6 | 0 | 0 | L1b-01, L1b-02, L1b-04 `6178ce8` (`_get_link_values` lewat port `get_value`); L1b-03 `ca9bb2d` (label NULL dicetak `None`); L1b-21, L1b-22 `ece49b1` (UAS `cast_fieldtype` dan `str()` Python) | — (7 butir belum diperiksa) |
| L1c penamaan (gel. 5) | 4 (p1 2, p2 2) | 4 | 0 | 0 | L1c-01 `723bcba` (`\w` Python); L1c-02 `9f31f32` (digit Unicode UUID); L1c-21 `f1bbb5d` (nama u64 = int Python, `NameError`); L1c-22 `c71fd74` (atribut instance `_action`, `_doc_before_save`, `_original_modified`) | — (7 butir belum diperiksa) |
| L1d default, koersi, serialisasi (gel. 5) | 7 (p1 4, p2 3) | 7 | 0 | 0 | L1d-01 `ece49b1` (duplikat L1b-21); L1d-02, L1d-23 `38fc557` (integer di luar 64-bit, `-0`); L1d-03, L1d-04, L1d-21, L1d-22 `e7ee8af` (default `:DocType` lewat port `get_value`, template child setiap tabel) | — (7 butir belum diperiksa) |
| L1e child table dan SQL tulis (gel. 5) | 3 (p1 2, p2 1) | 3 | 0 | 0 | L1e-01 `38fc557` (u64 `BIGINT UNSIGNED`; duplikat sebagian L1d-02); L1e-02 `63fa8b4` (Single tanpa baris `name`); L1e-21 `e7ee8af` (duplikat L1d-03 + L1d-04) | — (6 butir belum diperiksa) |
| L2 | 2 | 2 | 0 | — | L2-01 `f66b711` (`ignore_linked_doctypes` atribut dokumen saat cancel); L2-02 `bf7a47c` (`delete_items` urutan `sorted` CPython) | — |
| L3 | 6 | 6 | 0 | — | L3-01 `40e854b`, `8faf19c`; L3-02 `4ca2254` (mask numerik di respons create/update); L3-03, L3-04 `bf7a47c`; L3-05 `d1c05dd` (kwarg `self` = TypeError binding); L3-06 `d2a68f4` (v2 `as_dict` + `name`) | — |
| L4 | 1 | 1 | 0 | — | L4-01 `966de1b` (update after submit membandingkan baris child induk lain dengan isi DB, DEV-25 diperluas) | Catatan keamanan: `UpdateAfterSubmitError` memuat nilai DB baris asing, sama dengan oracle (ditiru, terlihat dari luar) |
| L5 | 2 | 2 | 0 | — | L5-01 `40e854b` (bulk_update tidak menelan D-4); L5-02 `b3d4665` (L1 Single dibuang juga setelah rollback) | Sisa L5-02 di `karat-db`: `singles::get` lewat transaksi yang sudah menulis `tabSingles` mengisi L1 bersama dengan nilai belum commit sampai invalidasi after-commit/after-rollback (jendela setara cache Redis upstream; hanya Single fixture yang bisa ditulis di M3). Ditunda ke M4/M5 (pemilik `karat-db`), dicatat di `crates/karat-db/src/singles.rs` |
| L6 | 7 | 7 | 0 | — | L6-01 `40e854b`; L6-02 `bf7a47c`; L6-03 `a95f4c8` (`frappe.client.insert` child `parentfield` list/dict); L6-04 `9d396c7` (kondisi Naming Rule Time `get_timedelta`); L6-05 `1aeb78c`; L6-06 `766ddab` (autoname `field:` repr Python non-ASCII); L6-07 `1ef49bd` (`docstatus` digit Unicode) | — |
| L7 | 6 | 4 | 2 | — | L7-01, L7-03 `9ee875e` (skenario diperketat ke `body`); L7-04, L7-05 `4113bca` (harness) | L7-02, L7-06 dibantah |
| **Jumlah** | **48** (gel. 4 L2–L7: 24; gel. 5 L1: 24) | **46** | **2** | **0** | 46 diperbaiki. Gel. 4: 22 (S20: 8 commit perbaikan + `7f700c8` rapikan `check_if_latest`; S21: 5 commit perbaikan + `8faf19c` komentar; Gerbang 4: 2 commit). Gel. 5: 24 dalam 13 commit S22 (`ece49b1`..`38fc557`) | 1 sisa ditunda (L5-02 karat-db); 0 temuan gel. 5 ditunda; sisa cakupan L1 35 butir (subbagian Gelombang 5) |

Temuan Gerbang 4 (L7) dan cara penanganannya:

- **L7-01** (respons `savedocs` ber-mask/permlevel `user_limited` tidak dibandingkan): `expect_same: [status, body]` di
  `write/perm/mask_restore` langkah 1 dan 3, `write/perm/permlevel_no_read` langkah 1; komentar basi "tahap S14"
  diperbarui. Self-check oracle `--repeat 2` dan oracle vs Karat berpemulihan lulus.
- **L7-03** (langkah error Tier A v1 hanya `[status, error_shape]`): tujuh langkah `write/api/run_doc_method` dan satu
  `write/api/rest_child` kini `[status, error_shape, body]` (teks `body.exception` v1 wajib identik, ADR 0002).
- **L7-04** (dbdiff penuh hampir hampa karena reset): dbdiff penuh kini juga diambil sebagai segmen tepat sebelum
  setiap skenario `isolation: reset` bergerbang di putaran terakhir; segmen berbeda = run gagal. Run pertama dengan
  segmen menemukan 2 segmen GAGAL, keduanya hanya karena nilai yang skenarionya sendiri deklarasikan per sisi (`secret`
  US di `write/delete/review_items_int_join`, `secret` UUID di `write/naming/autoinc_uuid`), bukan perilaku Karat.
  Perbaikan harness: dbdiff penuh memasang masker `secret` skenario sejak reset terakhir, sama dengan dbdiff skenarionya.
  Sesudahnya 10/10 segmen LULUS (CI `20261210T072122Z` dan kedua run suite `write/`: "dbdiff penuh segmen sebelum
  reset (L7-04): 10 diambil, 10 LULUS, 0 GAGAL", tiap segmen 317 tabel, berbeda 0).
- **Temuan integrasi CI Gerbang 4 (bukan dari lensa review)**: CI `e81ebc1` (`20261210T065245Z`) gagal di tahap
  `difftest` pada langkah `write/api/run_doc_method` "v1 dn int tidak ada (404)" yang mengirim `dn: 5`. MariaDB
  membandingkan nama varchar dengan int secara numerik, jadi nama hash v16 berawalan "5" lalu huruf (awalan waktu
  `naming.py:_get_timestamp_prefix`, karakter pertamanya konstan ~102 detik tiap ~55 menit) ikut cocok. Dua masalah
  sekaligus: (a) langkahnya bergantung jam; (b) Karat tidak setia upstream: `Document.load_from_db` punya jalur cepat
  untuk `isinstance(self.name, str | int)` (`SELECT * ... WHERE name = %s` tanpa `ORDER BY`, lalu `d[0]`), sedangkan
  `karat-doc::load::get_doc_by` memakai bentuk `get_value` (`ORDER BY creation DESC LIMIT 1`). Oracle men-submit baris
  pertama urutan pindai (dokumen lama `5qea1m0o4c`), Karat baris terbaru. Perbaikan `0e4b029`: jalur cepat untuk
  `Value::Str`/`Value::Int` (EXPLAIN: `type ALL`, urutan pindai = urutan kunci primer di kedua sisi); langkah 404
  memakai `dn: 12345678901` (tidak bisa sama dengan nama hash 10 karakter; asersi tetap `[status, error_shape, body]`);
  empat langkah baru membuat dua KT Ref Doc bernama angka (`7<pid><US>a` lebih lama, `...b` lebih baru) lalu submit
  lewat `dn` int, plus `db_check` docstatus. Binary lama GAGAL di langkah itu (oracle `...a`, Karat `...b`), binary baru
  LULUS; self-check oracle `--repeat 2` lulus. Uji DB `karat-desk/tests/misc_db.rs::getdoc_name_int_dibandingkan_numerik`
  sebelumnya mengharapkan baris terbaru (salah baca `get_value`); kini mengharapkan urutan kunci primer dan gagal
  terhadap kode lama.
- **L7-05** (token `<TSn>` menyamakan datetime berbeda; dbdiff tanpa cek pergeseran): `dbdiff::compare_paired`
  menjalankan `diff::drift` (batas `ts_tolerance`, bawaan 300 detik) untuk dbdiff skenario dan penuh. Tidak ada
  pergeseran di suite (0 baris "timestamp bergeser").

### Gelombang 5 (K25–K27)

- **Alasan pengulangan (K25)**: di gelombang 4 lensa L1 (lifecycle, validasi, penamaan) mengembalikan 0 temuan setelah
  161 pemanggilan alat tanpa mencatat apa yang diperiksa, jadi hasilnya tidak bisa dibedakan dari agen yang kehabisan
  konteks. Wilayah L1 juga terbukti tidak bersih: Gerbang 4 menemukan divergensi `load_from_db` (`0e4b029`) lewat CI,
  bukan lewat review. L1 diulang dalam lima sub-lensa sempit, dua putaran per sub-lensa, dan setiap sub-lensa wajib
  mengembalikan daftar yang diperiksa:
  - L1a: lifecycle dan transisi `docstatus`;
  - L1b: validasi;
  - L1c: penamaan;
  - L1d: default, koersi, dan serialisasi;
  - L1e: child table dan SQL tulis.

  Setiap temuan diverifikasi skeptis terhadap upstream dan oracle.
- **Hasil review**: 24 temuan (putaran 1: 13, putaran 2: 11). Semuanya terkonfirmasi: 0 dibantah, 0 uncertain.
  - Tingkat: 4 medium (L1a-01, L1a-21, L1c-01, L1d-04), sisanya low.
  - Duplikat: dua penuh (L1d-01 = L1b-21; L1e-21 = L1d-03 + L1d-04) dan satu sebagian (L1e-01 bagian dari L1d-02).
  - Tidak ada temuan yang ditunda dan tidak ada yang dibantah.
- **Perbaikan (K26, S22)**: 13 commit `ece49b1`..`38fc557` lewat `scripts/commit-own.sh -s S22`, satu commit per
  temuan atau kelompok sejenis, dengan path:fungsi upstream di pesan.
  - Temuan yang teramati dari luar dimulai dari skenario: 13 file `review_*.yaml` baru, `isolation: shared`, self-check
    oracle `--repeat 2`. Kegagalan sebelum perbaikan dibuktikan terhadap Karat pribadi dengan membalik sementara diff
    kodenya.
  - Lima temuan tidak teramati di fixture, jadi mendapat uji unit atau uji DB yang gagal dulu: L1a-21, L1b-03, L1b-04,
    L1d-21, L1e-02.
  - Inti perbaikan:
    - `load_from_db`, `_get_link_values`, dan default `:DocType` kini lewat port `karat_db::query::dbutil::get_value`.
      Dispatch tipenya mengikuti `frappe/database/database.py:get_values` dan `frappe/database/query.py:
      Engine.apply_filters`: bool menjadi 0/1, float menjadi `ValueError`, list/dict menjadi filter, nama DocType non-Single
      menjadi None, dan nilai Single di-cast.
    - Template child `_set_defaults` dihitung untuk setiap tabel.
    - `docstatus` di luar i64 baru gagal di `check_docstatus_transition`.
    - UAS memakai `cast_fieldtype` (Datetime: hanya None menjadi waktu sekarang) dan `str()` Python.
    - Penamaan: `\w` Python, digit Unicode di UUID, u64 sebagai int Python, dan atribut instance `_action`,
      `_doc_before_save`, `_original_modified`.
    - u64 diikat `BIGINT UNSIGNED` dan literal `-0` menjadi int 0.
    - Pagar global search juga memeriksa DocType child.
    - Label NULL dicetak `None`.
    - Single tanpa baris `name` tetap bernama.
    - Nama falsy di `raise_no_permission_to` dicetak sebagai teks kosong.
- **Registri**: tidak ada ID stub baru, DEV baru, maupun dependency baru. Tiga baris yang dirujuk temuan diperbarui:
  - S-DOC-08: pagar global search kini juga memeriksa DocType child.
  - S-DOC-12: lokasi `docstatus.rs:validate_update_after_submit` dihapus; ditambah D-4 untuk nama dict/list di
    `load.rs:get_doc_by`.
  - S-DOC-20: lokasi ditambah `naming/mod.rs:validate_name_value`, `lifecycle.rs:check_if_latest`, dan
    `client_write.rs:reject_big_int`. Cakupannya kini termasuk nama autoincrement di luar i64, `docstatus` Single di luar
    i64, dan literal integer di luar 64-bit di `json.loads` stdlib.
- **Sisa cakupan**: setelah putaran 2, daftar periksa sub-lensa masih memuat butir yang belum diperiksa: L1a 8, L1b 7,
  L1c 7, L1d 7, L1e 6 (total 35). Hasil gelombang 5 karena itu bukan klaim bahwa wilayah L1 sudah bersih (bagian 11 dan
  12).
- **Integrasi Gerbang 5**: tidak ada perubahan S22 yang belum di-commit; tree bersih di `38fc557`. Kode S22 tidak
  membutuhkan perbaikan integrasi:
  - `make check` hijau: 70 blok `test result: ok`.
  - `cargo deny check`: advisories, bans, licenses, dan sources ok.
  - `KARAT_STUB_GATE=M3` stub_registry: 5/5.
  - CI penuh HEAD kode `38fc557` LULUS: `20261210T194304Z`.
  - Suite `write/` berpemulihan lulus dua kali dengan hasil identik, dan self-check `write/ --repeat 2` lulus (bagian 2,
    butir 1).
- **Temuan integrasi Gerbang 5** (bukan dari lensa review): CI penuh untuk commit dokumen pertama `c6a2beb`
  (`20261210T203002Z`) GAGAL di tahap `difftest`. Kodenya sama dengan `38fc557`, yang LULUS di `20261210T194304Z`. Ada dua
  penyebab, keduanya nondeterminisme yang sudah ada sebelum gelombang 5:
  - **`write/perm/mask_restore` langkah 3** (body `docinfo.versions[0].data`, dbdiff `tabVersion.data`, dan segmen L7-04
    sebelum reset `write/perm/share_write` yang ikut GAGAL):
    - Langkah 1 tidak mengirim `posting_dt`, jadi nilainya default `now` per sisi
      (`frappe/model/create_new.py:set_dynamic_default_values`). Langkah 3 juga tidak mengirimnya, sehingga Version
      (`frappe/core/doctype/version/version.py:get_diff`) mencatat nilai lama lewat `format_value` sebagai
      `dd-mm-yyyy HH:MM:SS`. Bentuk itu presisi detik dan tidak dinormalkan menjadi token `<TSn>`.
    - Runner mengirim request oracle lalu Karat berurutan. Insert kedua sisi melewati batas detik (`03:48:31` vs
      `03:48:32`).
    - Perbaikan `ab56efe`: langkah 1 mematok `posting_date`/`posting_dt`. Pola ini sudah dipakai `write/version/*`, dan
      `start_time` di skenario yang sama sudah dipatok. Asersi (`expect_same: [status, body]`, `db_check`, dbdiff) tidak
      berubah, dan langkah 3 tetap menguji jalur nilai menjadi null. Pesan commit `ab56efe` menyebut
      `get_static_default_value`; fungsi upstream yang benar `set_dynamic_default_values` (koreksi di sini, tanpa
      `--amend`).
    - Skenario `write/` lain yang memakai default `now` KT Validate tanpa dipatok hanya melakukan insert. Insert tidak
      membuat Version (`Document.save_version` tanpa `_doc_before_save`), jadi tidak terkena.
    - Verifikasi: self-check oracle berpemulihan `--repeat 2` dan oracle vs Karat lulus untuk skenario itu; CI penuh
      `ab56efe` LULUS (`20261210T205459Z`); suite `write/` dua kali identik dan self-check lulus lagi (bagian 2).
  - **`desk/savedocs_errors` langkah 5 dan 6** (M1, di luar `write/`):
    - Nama hash oracle `4818540434` (`naming.py:make_autoname`: awalan waktu ditambah base32hex acak) kebetulan seluruhnya
      angka. Normalizer (`crates/karat-difftest/src/normalize.rs:is_hash_like`) mewajibkan huruf supaya angka 10 digit
      (epoch, `_version_number`) tidak tersamarkan. Akibatnya nama itu dibandingkan literal, dan pemetaan `<Hn>` langkah
      berikutnya bergeser.
    - Peluangnya kecil: awalan 4 karakter dan 6 karakter acak semuanya digit, kira-kira (10/32)^6 dikali peluang awalan
      angka. Tidak diubah di gerbang, karena mengenali nama hash berangka saja butuh aturan pemasangan antar sisi yang
      salah rancang bisa melonggarkan perbandingan. Dicatat di bagian 11.
  - **`write/validate/mandatory` langkah 8** (CI commit dokumen kedua `8e7d349`, `20261210T213833Z`; 363 bergerbang
    lulus, 1 gagal; segmen L7-04 10/10 dan dbdiff penuh LULUS; P1–P4 dan roundtrip `ok`):
    - `frappe.client.insert` baris child tanpa `item` menjawab `MandatoryError: [KT Validate, <nama>]: item`. Nama hash
      dokumen yang gagal disimpan itu hanya muncul di dalam teks exception.
    - Kedua sisi kebetulan mendapat nama tanpa angka (`gkmvcetbic` / `gkmcksvobd`). `is_hash_like_embedded` mewajibkan
      angka untuk token di dalam teks, dan `paired_hashes` hanya memasangkan token tanpa angka dengan hash berangka di
      sisi lain. Akibatnya kedua nama dibandingkan literal.
    - Ini sisi lain dari pola yang sama dengan `desk/savedocs_errors`; kodenya tidak berubah sejak `ab56efe`. Memasangkan
      dua token tanpa angka secara buta akan menyamakan kata biasa sepuluh huruf `a-v` yang berbeda (misalnya
      `navigation`), jadi termasuk pelonggaran. Karena itu harness tidak diubah (bagian 11).
- **Pelanggaran tak sengaja S22 dan pemulihannya**:
  - Penyebab: versi awal `write/validate/review_link_value_type` menyisipkan KT Parent (autoname `format:KTP-{#####}`)
    ke oracle hidup. Lima run menaikkan counter seri kosong `''` dari 12 ke 22, padahal counter bawaan dilarang disentuh
    (Adendum 2).
  - Yang sudah dilakukan S22: dokumen `KTP-00013`..`KTP-00022` dihapus, dan skenario diganti ke KT Types (Prompt).
  - Akibat sampai pemulihan: `write/delete/link_static` dan `write/validate/unique_duplicate` gagal terhadap oracle hidup.
  - Pemulihan: `restore_oracle` di setiap run berpemulihan Gerbang 5 mengembalikan counter ke 12. Nilainya diverifikasi
    setelah run terakhir (bagian 11).

## 8. Keputusan yang diambil orchestrator atas delegasi user

User mendelegasikan semua keputusan terbuka M3 dengan kalimat "yang M3 pilihkan yang terbaik" (8 Desember 2026).
Ringkasan dari `docs/m3/decisions.md` bagian "Catatan keputusan 8 Desember 2026" dan Adendum orchestrator 1–4
(`docs/m3/handoff-keputusan.md`):

- **Panel 8 Desember** (9 evaluasi independen + 1 sintesis, lensa keamanan/kesetaraan/biaya): U1 fixture v3
  dipertahankan; U2 penjadwalan ulang 13 stub ber-M3 dengan himpunan ID penerus tertutup, tabel ketertelusuran per
  klausa, label jujur, S-DESK-01 ke M4 (**beda** dari default); U3/ADR 0004 opsi D varian D+ (empat pengaman aditif);
  U4 enkripsi Password di M3 dengan pengerasan (E-14, DEV-21); U5 DEV-25 diperluas (`__Auth` baris asing, `move_row`
  konvergen; **beda**); U6/ADR 0003 B+ (E-15, jangkar SPEC, kelas guard, pengecualian bernama S-DOC-13/15/20;
  **beda**); ADR 0005 ammonia `=4.1.9` (DEV-27); M3-D20 `delete_items` > 10 ke M4 (**beda**). Tidak ada keputusan
  yang menyentuh D1–D14 atau Q1–Q5.
- **Adendum 1** (gelombang 3, isu Gerbang 2): penugasan S11–S18; K12 urutan `os.listdir` dinormalisasi di harness
  (bukan DEV); K13 list/dict sebagai nilai kolom di-port (S-DOC-07 dihapus); K14 `tabSessions` dinormalisasi di dbdiff
  penuh; K15 bacaan meta dingin tidak diubah dengan syarat P1 dingin tidak lebih buruk dari oracle; K16
  `interfaces.md` mengejar HEAD.
- **Adendum 2** (9 Desember): seed oracle tercemar langkah `share_write` tanpa pemulihan; larangan menjalankan skenario
  reset atau mengubah seed terhadap oracle hidup; data uji hanya dokumen baru `e2e-`/`research-`.
- **Adendum 3** (10 Desember, gelombang 4): K17 dbdiff penuh tepat setelah kelompok bergerbang; K18 pool DB difftest =
  `workers × threads` gunicorn (8), bukan deviasi; K19 aturan penutupan K15 (P1 dingin kedua sisi, Karat ≥ oracle − 3
  atau bacaan setara upstream); K20 `write/errors/`; K21 anotasi `listdir_order`; K22 review adversarial dan
  perbaikan (S20/S21); K23 penutupan oleh Gerbang 4; K24 larangan gelombang 4 (hanya Gerbang 4 boleh uji
  berpemulihan dan paralel terhadap oracle).
- **Keputusan Gerbang 4 sendiri** (dalam wewenang K23): masker `secret` skenario dipasang di dbdiff penuh (bagian 7,
  L7-04), karena tanpa itu segmen membandingkan literal nilai yang skenarionya nyatakan berbeda per sisi; tidak ada
  skenario yang dilonggarkan. Gerbang segmen L7-04 menjadi bagian `ok()` run (segmen berbeda = CI gagal).
- **Adendum 4** (10 Desember, gelombang 5): K25 hasil kosong L1 gelombang 4 tidak dihitung sebagai review bersih; L1
  diulang dalam lima sub-lensa (L1a..L1e) yang wajib mengembalikan daftar yang diperiksa. K26 S22 satu-satunya agen
  penulis di fase perbaikan, Gerbang 5 satu-satunya agen yang boleh menjalankan uji berpemulihan dan paralel terhadap
  oracle. K27 status "M3 selesai" tetap berlaku selama ketujuh butir acceptance lulus di CI.
- **Keputusan Gerbang 5 sendiri** (dalam wewenang K26, integrasi):
  - Kode Rust dan harness tidak diubah.
  - Satu skenario dibuat deterministik (`ab56efe`, `write/perm/mask_restore`): input default waktu dipatok mengikuti pola
    `write/version/*`, sedangkan asersi tetap. Alasannya, kegagalan CI `c6a2beb` berasal dari nilai `now` per sisi,
    bukan dari perilaku Karat.
  - Normalizer nama hash yang seluruhnya angka sengaja tidak diubah di gerbang (risiko melonggarkan perbandingan) dan
    dicatat di bagian 11.
  - Run berpemulihan memakai DB pristine pribadi `karat_m3g5_pristine`, bukan `karat_pristine` bersama, dan DB itu di-drop
    saat pembersihan.

## 9. Uji paralel (H9, K18) dan keadaan dingin P1 (K19)

Pool DB Karat difftest = 8 (`workers × threads` gunicorn oracle, K18), dari `scripts/difftest.sh`.

| Varian | CI `20261210T072122Z` oracle / Karat | Suite run 1 oracle / Karat | Suite run 2 oracle / Karat | Status |
| --- | --- | --- | --- | --- |
| P1 `KT-.####` sesi Administrator (bergerbang) | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | LULUS |
| P2 kunci baru `E2E-PAR-…` | 49/50 / 43/50 | 50/50 / 43/50 | 50/50 / 43/50 | dicatat (LULUS) |
| P3 `KTS-` token `user_limited` | 14/50 / 7/50 | 13/50 / 7/50 | 9/50 / 7/50 | dicatat (LULUS) |
| P4 `KTS-` sesi `user_limited` | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | dicatat (LULUS) |

Semua kegagalan `500 QueryDeadlockError` (1020), jumlah baris DB = kenaikan `tabSeries.current` (tanpa nama ganda) di
semua run. P2 Karat dengan `--in-flight 8` (Gerbang 4, dua run): 50/50 dan 43/50, sama dengan sebaran oracle
(Gerbang 2/3: 43/50 dan 50/50). P3 rendah di kedua sisi karena jalur token membaca `tabUser` di transaksi sebelum
`getseries` (M3-D5, setara `validate_api_key_secret`, `docs/difftest.md`); Karat 7/50 konsisten, `--in-flight 8` 8/50
dua kali, oracle 9–14/50 di jendela ini. P2–P4 tidak menentukan exit (H9).

Gerbang 5 (pool 8). Kolom "Suite" adalah run `write/` berpemulihan dengan DB `karat_m3g5`: run 1–2 di HEAD kode
`38fc557`, run 3–4 di `ab56efe`. Semua kegagalan tetap `500 QueryDeadlockError`, dan jumlah baris DB = kenaikan
`tabSeries.current` (tanpa nama ganda):

| Varian | CI `38fc557` (`20261210T194304Z`) | Suite run 1 | Suite run 2 | CI `ab56efe` (`20261210T205459Z`) | Suite run 3 | Suite run 4 | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| P1 `KT-.####` sesi Administrator (bergerbang) | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | LULUS |
| P2 kunci baru `E2E-PAR-…` | 43/50 / 43/50 | 48/50 / 45/50 | 50/50 / 43/50 | 50/50 / 43/50 | 44/50 / 42/50 | 43/50 / 50/50 | dicatat (LULUS) |
| P3 `KTS-` token `user_limited` | 9/50 / 7/50 | 14/50 / 7/50 | 11/50 / 7/50 | 13/50 / 7/50 | 18/50 / 7/50 | 14/50 / 7/50 | dicatat (LULUS) |
| P4 `KTS-` sesi `user_limited` | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | dicatat (LULUS) |

Nilai sel: oracle / Karat.

**K19 (penutupan K15)**, diukur Gerbang 4 di jendela yang sama untuk kedua sisi, `DIFFTEST_PARALLEL_WARMUP=0`, P1 50
request; oracle: `flush_oracle_cache` sebelum tiap run (cache Redis dan ClientCache worker kosong); Karat: `karat
serve` dinyalakan ulang (L1 kosong) dan prefix Redis `karat_m3g4|*` dihapus sebelum tiap run, pool 8. Tiga run oracle
pertama tidak mengirim request (skrip ukur lupa `--oracle-db`, keluar rc 2 sebelum mulai) dan diulang ±10 menit
kemudian di HEAD yang sama (counter `KT-` oracle mulai dari 2, nilai seed).

| Keadaan | Run 1 | Run 2 | Run 3 | Rata-rata |
| --- | --- | --- | --- | --- |
| Oracle (setelah pemulihan, `flush_oracle_cache` tiap run) | 43 | 43 | 43 | 43 |
| Karat bawaan (semua 50 request sekaligus) | 21 | 19 | 24 | 21,33 |
| Karat `--in-flight 8` (antrean setara gunicorn 2 × 4) | 43 | 43 | 43 | 43 |

Semua kegagalan `500 QueryDeadlockError` (1020), tanpa nama ganda. Aturan K19: cabang angka (Karat ≥ oracle − 3 = 40)
**tidak** terpenuhi untuk Karat bawaan (21,33); cabang "bacaan setara upstream" terpenuhi: rekaman statement S15
(`naming_db.rs:statement_pertama_getseries_meta_dingin`, `#[ignore]`, 14 bacaan loader meta, semuanya juga dibaca
upstream `Meta.__init__`/`process` di transaksi request) tidak berubah sejak S15. Selisihnya konkurensi request, bukan
bacaan: dengan antrean request setara oracle Karat sama persis (43 = 43). **K15 ditutup** tanpa perubahan kode (M3-D5,
`docs/difftest.md` bagian K19 memuat angka ini). S15 (10 Des): Karat bawaan 25, 23, 26, 23; `--in-flight 8` 43 × 3.

## 10. Waktu CI per tahap (G14)

Gerbang 4, run akhir (langkah 7) untuk commit dokumen `9f4ee45` dengan tree bersih: **LULUS** ("ci: LULUS untuk
9f4ee45").

Gerbang 5, semua run dengan tree bersih:
- HEAD kode S22 `38fc557`: **LULUS** ("ci: LULUS untuk 38fc557").
- Commit dokumen pertama `c6a2beb`: **GAGAL** ("ci: GAGAL untuk c6a2beb"), tahap `difftest` karena nondeterminisme
  skenario (bagian 7, "Temuan integrasi Gerbang 5").
- HEAD kode `ab56efe` (skenario `mask_restore` dipatok): **LULUS** ("ci: LULUS untuk ab56efe").
- Commit dokumen kedua `8e7d349`: **GAGAL** ("ci: GAGAL untuk 8e7d349"), tahap `difftest`, nama hash tanpa angka di
  kedua sisi (`write/validate/mandatory`, bagian 7).

Run akhir Gerbang 5 untuk commit dokumen ini (`CHANGELOG.md`, `CLAUDE.md`, `docs/m3/report.md`) dijalankan sesudah
commit, dengan tree bersih. Sebuah commit tidak bisa memuat stempel CI-nya sendiri, jadi baris `target/ci/history.tsv`
run itu dilaporkan Gerbang 5 ke orchestrator. Syarat K27: run itu wajib LULUS.

| Tahap | `0e4b029` (`20261210T072122Z`, HEAD kode G4) | `9f4ee45` (`20261210T080252Z`, HEAD akhir G4) | `38fc557` (`20261210T194304Z`, G5) | `c6a2beb` (`20261210T203002Z`, G5) | `ab56efe` (`20261210T205459Z`, HEAD kode G5) | `8e7d349` (`20261210T213833Z`, G5) |
| --- | --- | --- | --- | --- | --- | --- |
| oracle | 8s ok | 8s ok | 8s ok | 8s ok | 8s ok | 8s ok |
| rust | 99s ok | 86s ok | 88s ok | 86s ok | 87s ok | 86s ok |
| audit | 2s ok | 3s ok | 3s ok | 3s ok | 3s ok | 3s ok |
| e2e-oracle | 22s ok | 22s ok | 23s ok | 23s ok | 22s ok | 22s ok |
| difftest | 1016s ok | 1003s ok | 1105s ok | 1072s **GAGAL** | 1082s ok | 1064s **GAGAL** |
| e2e-karat | 58s ok | 58s ok | 59s ok | 60s ok | 59s ok | 58s ok |
| Total tahap | 1205s | 1180s | 1286s | 1252s | 1261s | 1241s |

Di dalam `difftest` `9f4ee45`: self-check 358/358 (3622 PASS); oracle vs Karat 358 skenario, 351 bergerbang lulus, 0
gagal, 7 di atas gerbang; segmen L7-04 10/10 LULUS; dbdiff penuh LULUS; P1 50/50 / 50/50, P2 43/50 / 47/50, P3 10/50 /
7/50, P4 50/50 / 50/50 (oracle / Karat, semua `ok`); roundtrip LULUS.

Di dalam `difftest` `38fc557` (Gerbang 5), oracle / Karat, semua `ok`:

- Self-check: 371/371 skenario (3705 PASS), property 200/200.
- Oracle vs Karat: 371 skenario, 364 bergerbang lulus, 0 gagal, 7 di atas gerbang; langkah 3754 PASS / 36 FAIL / 16 DEV.
  Semua FAIL ada di skenario di atas gerbang.
- Property 1000/1000.
- Segmen L7-04 10/10 LULUS; dbdiff penuh LULUS.
- Paralel: P1 50/50 / 50/50, P2 43/50 / 43/50, P3 9/50 / 7/50, P4 50/50 / 50/50.
- Roundtrip LULUS: 17 tabel berubah, `get_doc` 455 dokumen.

Di dalam `difftest` `c6a2beb` (GAGAL):
- Self-check 371/371.
- Oracle vs Karat: 371 skenario, 362 bergerbang lulus, **2 gagal** (`desk/savedocs_errors` dan `write/perm/mask_restore`),
  7 di atas gerbang; langkah 3750 PASS / 40 FAIL / 16 DEV.
- Segmen L7-04 9/10 LULUS (segmen sebelum reset `write/perm/share_write` GAGAL karena `mask_restore`); dbdiff penuh
  akhir LULUS.
- P1–P4 `ok`; roundtrip LULUS.

Di dalam `difftest` `ab56efe` (LULUS):
- Self-check 371/371 (3705 PASS), property 200/200.
- Oracle vs Karat: 364 bergerbang lulus, 0 gagal, 7 di atas gerbang; langkah 3754 PASS / 36 FAIL / 16 DEV.
- Property 1000/1000.
- Segmen L7-04 10/10 LULUS; dbdiff penuh LULUS.
- Paralel (oracle / Karat): P1 50/50 / 50/50, P2 50/50 / 43/50, P3 13/50 / 7/50, P4 50/50 / 50/50.
- Roundtrip LULUS: 17 tabel, `get_doc` 455 dokumen.

## 11. Isu terbuka

- **Sisa L5-02 (`karat-db`)**: L1 Single bersama bisa memuat nilai belum commit dari transaksi yang menulis
  `tabSingles` sampai invalidasi after-commit/after-rollback (jendela setara cache Redis upstream). Hanya Single fixture
  yang bisa ditulis di M3. Pemilik `karat-db`, M4/M5.
- **Mask numerik jalur baca M2** (catatan S21): placeholder mask untuk field numerik di jalur baca belum punya fixture
  yang menunjukkannya; diperiksa saat M4 (jalur tulis sudah, `4ca2254`).
- **Perbandingan varchar vs int** (catatan S21, Gerbang 4): MariaDB membandingkan nama varchar dengan angka secara
  numerik. Diuji pada nama angka buatan skenario (`write/delete/review_items_int_join` untuk `frappe.db.exists`,
  `write/api/run_doc_method` untuk jalur cepat `load_from_db`, `0e4b029`). Jalur lain yang mengikat nama int (mis.
  `frappe.db.get_value` dengan filter int, `ORDER BY creation DESC`) belum punya skenario multi-cocok.
- **Catatan keamanan L4-01**: `UpdateAfterSubmitError` memuat nilai DB baris child milik induk lain (meniru oracle;
  terlihat dari luar). Dicatat untuk laporan GHSA bersama DEV-25.
- **Jalur `not_implemented` belum diperiksa** (catatan S20): sekitar 21 jalur D-4 di `karat-doc` belum punya
  skenario/uji yang mencapainya; semuanya fail-closed dan terdaftar di `docs/stubs.md`.
- **K19 konkurensi `karat serve`**: tanpa antrean request, Karat menerima semua request sekaligus dan hanya membatasi
  pool DB; pada P1 dingin hasilnya 21/19/24 (rata-rata 21,33) vs oracle 43/43/43. Apakah `karat serve` perlu batas
  request serentak sendiri (setara gunicorn `workers × threads`) adalah keputusan deployment untuk M4+.
- **Gate 2 SPEC (penutupan M4)**: syarat E-15 (nol 5xx `desk/` dan E2E `user_limited`, nol log `Karat M1:`), pecah
  S-BOOT-22/S-QUERY-03 di batas M4, baris tanpa jangkar (handoff-keputusan K11).
- **P3 (token `user_limited`) Karat sedikit di bawah oracle**: 7/50 (`--in-flight 8`: 8/50) vs oracle 9–14/50 di
  jendela Gerbang 4; keduanya rendah karena bacaan `tabUser` jalur token sebelum `getseries` (M3-D5). Tidak bergerbang
  (H9), tanpa nama ganda; layak ditelusuri bersama batas request serentak di M4+.
- **Sisa lingkungan**: container `m3suite-eph-oracle` dan `m3suite-rt-redis` (gaps G12) sudah tidak ada
  (`docker ps -a`, 10 Des 2026). Pembersihan Gerbang 4: tidak ada proses `karat serve` yatim; DB `karat_m3g4` dan
  `karat_m3g4_pristine` di-drop (tidak ada DB `karat_m3s*` tersisa); `var/sites-karat_m3g4` dihapus; prefix Redis
  `karat_m3g4|*` (9 kunci) dihapus lewat `flush_karat_redis`, tidak ada prefix `karat_m3*` lain; 22 user MariaDB
  `karat_m3%` (`karat_m3g1`, `karat_m3g4`, `karat_m3s01`..`karat_m3s77`, `karat_m3wa`) di-`DROP USER IF EXISTS`. User
  `karat_m2*`, `karat_r*`, `karat_s*`, `karat_fx` dari milestone sebelumnya tidak disentuh (di luar lingkup). Oracle
  dipulihkan (`restore_oracle`) dan seed/counter terverifikasi: `kto-admin-4` "Owned admin 4", `ktt-shared-1` "Types
  shared 1", counter `''` 12, `KT-` 2, `KTS-` 7. Disk `/`: 12 GB bebas (89%).
- **Sisa cakupan review L1 gelombang 5** (K25): setelah putaran 2, daftar periksa sub-lensa masih memuat 35 butir yang
  belum diperiksa: L1a 8, L1b 7, L1c 7, L1d 7, L1e 6. Kedua putaran menghasilkan temuan nyata (13 lalu 11), jadi
  kemungkinan temuan lain di butir sisa tidak kecil. Perlu putaran ketiga sebelum M4 atau diterima apa adanya? Ini
  keputusan orchestrator/user (bagian 12).
- **D-4 baru atau diperluas gelombang 5** (fail-closed, terdaftar):
  - S-DOC-12: nama dict/list di `load_from_db`. Oracle memuat dokumen lalu gagal TypeError/ValidationError di
    `db_update`. Usul: port lengkap di M7 bersama tepi FR-API-1.
  - S-DOC-20: literal integer di luar i64..u64 di `json.loads` stdlib (`frappe.client`, `savedocs`), `docstatus` di luar
    i64 pada Single, dan nama autoincrement di luar i64. Literal besar butuh parser angka presisi tepat: fitur
    `arbitrary_precision` serde_json atau parser sendiri. Fitur crate baru hanya lewat orchestrator (`docs/deps.md`).
- **`_get_link_values` tidak meniru `cache=True` dan `_prefetch_link_values`** (catatan S22, komentar `links.rs`):
  - `value_cache` Karat tidak dibuang per DocType saat simpan. Akibatnya hanya beda untuk nilai basi di dalam satu
    transaksi.
  - Prefetch hanya berbeda bila ada record yang namanya persis nama DocType target, dan record seperti itu tidak bisa
    dibuat lewat `validate_name`.
  - Usul M5: pop `value_cache` per DocType di karat-core, plus port prefetch.
- **Temuan gelombang 5 tanpa skenario difftest**, karena fixture v3 tidak memuat kasusnya: L1a-21 (child ber-global
  search), L1b-03 (field data tanpa label), L1b-04 (`fetch_from` dari Single), L1d-21 (default `:<Single>`), L1e-02
  (Single tanpa baris `name`). Kelimanya punya uji unit atau DB. Usul: fixture v4 (M4/M5) yang memuat kasus-kasus itu.
- **Jejak data skenario gelombang 5 di oracle hidup**:
  - Skenario naming baru (`review_series_instance_attrs`, `review_series_pattern_unicode`) meninggalkan kunci
    `tabSeries` baru berawalan `e2e-<uniq>`; sebagian bernilai 0 setelah `revert_series_if_last`.
  - `review_link_value_type` membuat KT Simple bernama tetap `kt simple` dan KT Tree `1-e2e-<uniq>-rlvt`, lalu
    menghapusnya di akhir. Bila run terputus di tengah, sisanya perlu dibersihkan. Sisa `1-…` juga membuat langkah
    `parent_kt_tree: true` (name = 1 numerik, tanpa `ORDER BY`) tidak deterministik terhadap oracle hidup.
  - Pemulihan menghapus semuanya.
- **Nama hash yang seluruhnya angka, atau tanpa angka di dalam teks, tidak ditokenkan normalizer difftest** (temuan
  integrasi Gerbang 5, bagian 7). Dari empat run CI Gerbang 5 sebelum commit ini, pola ini ikut menggagalkan dua:
  `c6a2beb` (bersama `mask_restore`) dan `8e7d349`.
  - Sisi angka: `normalize.rs:is_hash_like` mewajibkan huruf. Nama `make_autoname("hash")` yang kebetulan seluruhnya
    digit (contoh `4818540434`, `desk/savedocs_errors` di CI `c6a2beb`) dibandingkan literal, lalu pemetaan `<Hn>`
    langkah sesudahnya bergeser. Peluangnya naik saat awalan `_get_timestamp_prefix` berupa angka.
  - Sisi huruf: `is_hash_like_embedded` mewajibkan angka untuk token di dalam teks, dan `paired_hashes` hanya
    memasangkan token tanpa angka dengan hash berangka di sisi lain. Nama tanpa angka di kedua sisi yang hanya muncul di
    teks (contoh `write/validate/mandatory` langkah 8 di CI `8e7d349`) dibandingkan literal. Peluangnya naik saat awalan
    berupa huruf.
  - Skenario yang terkena: semua yang mencetak nama hash dokumen. Peluangnya kecil per nama, tetapi tidak nol per run CI,
    karena ada ratusan nama hash per run.
  - Usul untuk pemilik harness (M4): kenali token 10 karakter base32hex tanpa huruf atau tanpa angka sebagai hash hanya
    bila ada bukti struktur, bukan sekadar beda di posisi yang sama. Contoh bukti: posisi yang sama di sisi lain berisi
    nama hash yang sudah dikenali, atau token sama dengan `name`/`docs[0].name` dokumen yang dibuat atau ditolak di
    langkah itu. Perubahan ini butuh uji yang membuktikan dua hal: angka 10 digit asli (epoch, `_version_number`) dan
    kata biasa sepuluh huruf `a-v` (`navigation`) tetap dibandingkan literal. Gerbang 5 tidak mengubah harness.
  - Sampai diperbaiki, CI yang gagal hanya karena pola ini dicatat terbuka seperti di sini, dan bukti kodenya diambil
    dari run ulang dengan kode yang sama.
- **Pemulihan dan pembersihan Gerbang 5**: pelanggaran counter `''` oleh S22 (12 -> 22, bagian 7) dipulihkan.
  - Setelah run berpemulihan atas `38fc557` dan sebelum commit dokumen pertama (`c6a2beb`), `restore_oracle` memberi:
    `kto-admin-4` "Owned admin 4", `ktt-shared-1` "Types shared 1", counter `''` 12, `KT-` 2, `KTS-` 7, `tabSeries` 4
    baris, ping 200.
  - Tidak ada dokumen `research-*` di 27 tabel yang diperiksa (tabel `tabKT*`, `tabSeries`, `tabDeleted Document`,
    `tabComment`, `tabVersion`, `tabToDo`, `tabNote`).
  - Pemulihan ulang setelah run CI akhir dan pembersihan (DB `karat_m3g5`/`_pristine`, `var/sites-karat_m3g5`, prefix
    Redis, user MariaDB `karat_m3%`) dilakukan sesudah commit ini dan dilaporkan ke orchestrator.

## 12. Pertanyaan untuk user

1. **E-14 dan E-15** ([docs/spec-errata.md](../spec-errata.md)): setuju? E-14 memasukkan enkripsi Password
   (`_save_passwords`) ke M3 karena ia bagian `_validate` setiap simpan (SPEC menaruh FR-AUTH-6 di M5). E-15 mengganti
   bunyi acceptance M4 "tidak lagi memuat stub dari M1" dengan empat syarat ADR 0003 B+. Orchestrator menerapkan
   keduanya sebagai keputusan kerja atas delegasi 8 Desember; persetujuan akhir milik Anda.
2. **Pengecualian biaya bernama S-DOC-13, S-DOC-15, S-DOC-20** (ADR 0003): diputuskan di Gate 2 SPEC (penutupan M4):
   port, deviasi, atau tetap fail-closed D-4 sebagai pengecualian? Laporan Gate 2 akan memuat tabel ADR 0003.
3. **Laporan keamanan upstream**: apakah bug `Document.update_child_table` (`UPDATE ... WHERE name` memindah baris
   child milik induk lain, termasuk `__Auth` Password baris itu, melewati izin write dan imutabilitas `docstatus`
   induk asal; Karat tidak menirunya, DEV-25) ingin dilaporkan ke tim keamanan Frappe lewat GitHub Security Advisory
   atas nama Anda? Termasuk catatan L4-01 (pesan `UpdateAfterSubmitError` memuat nilai DB baris asing). Ini komunikasi
   eksternal, jadi hanya Anda yang memutuskan.
4. **Push ke remote**: repo remote belum ada. Buat dan push HEAD penutupan M3 sekarang, atau tetap lokal?
5. **Label penundaan stub** (S16, K8): label penundaan tepi memakai frasa "milestone tulis lengkap" alih-alih token
   "M3" (supaya gerbang `KARAT_STUB_GATE` tidak membacanya sebagai milestone). Setuju dengan bunyi ini?
6. **Batas request serentak `karat serve`** (K19): perlukah Karat punya antrean request setara gunicorn untuk
   deployment, atau cukup pool DB? Tidak memblokir M3.
7. **Sisa cakupan review L1 gelombang 5** (K25, bagian 7 dan 11): masih ada 35 butir daftar periksa yang belum
   diperiksa setelah dua putaran: L1a 8, L1b 7, L1c 7, L1d 7, L1e 6. Pilihannya:
   - putaran ketiga yang dibatasi pada butir sisa itu, dijalankan sebelum M4 dimulai;
   - menerima hasil dua putaran dan memeriksa butir sisa di review M4.

   Kedua putaran sama-sama menghasilkan temuan nyata (13 lalu 11). Karena itu Gerbang 5 menyarankan opsi pertama sebagai
   pilihan konservatif. Tidak memblokir status M3 (K27: acceptance tetap lulus).
8. **S-DOC-20 diperluas di gelombang 5** (literal integer di luar 64-bit di `json.loads` stdlib, `docstatus` Single dan
   nama autoincrement di luar i64): ikut keputusan pengecualian biaya di Gate 2 (pertanyaan 2). Bila diputuskan untuk
   di-port, dibutuhkan parser angka presisi tepat. Pilihannya fitur `arbitrary_precision` serde_json (perubahan
   dependency, lewat orchestrator dan `docs/deps.md`) atau parser sendiri. Mana yang Anda pilih?
