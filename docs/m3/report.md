# M3: laporan penutupan (Gerbang 4, dimutakhirkan Gerbang 5 dan Gerbang 6)

Tanggal: 10 Desember 2026 (Gerbang 4); dimutakhirkan 11 Desember 2026 oleh Gerbang 5 (K26, penutupan gelombang 5) dan
Gerbang 6 (K31, penutupan gelombang 6). Penulis: Gerbang 4 (S16 penutupan, K23), Gerbang 5 (K26), dan Gerbang 6 (K31),
masing-masing satu-satunya agen berjalan. Upstream: frappe v16.63.1. Rentang commit M3: `git log 5cca9ae..HEAD`.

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
cakupan review L1 (35 butir daftar periksa yang belum diperiksa setelah putaran 2) dicatat sebagai isu terbuka dan
pertanyaan, lalu diputuskan orchestrator (K28) untuk diperiksa di gelombang 6. Run CI akhir commit dokumen Gerbang 5
`d0b2e03` LULUS (`20261210T220120Z`).

**Gelombang 6 (Adendum orchestrator 5, K28–K31).**
- Review: sisa 35 butir daftar periksa L1 diperiksa dalam putaran 3 dan 4 per sub-lensa (bagian 7, subbagian
  "Gelombang 6"). Hasilnya 24 temuan (putaran 3: 11, putaran 4: 13), semuanya terkonfirmasi (0 dibantah, 0
  uncertain) dan semuanya diperbaiki S24 dalam 10 commit (`48edf2a`, `ef421cf`, `783871a`, `f92923b`, `e9ecfa3`,
  `d82772a`, `8128af7`, `d2071b5`, `472edd9`, `7844168`) dengan 10 skenario `review_*.yaml` baru dan langkah 15–20 di
  `write/validate/list_dict`.
- Registri: tanpa ID stub baru atau dependency baru. Satu deviasi baru (DEV-30: ukuran statement teks mysqlclient dan
  alokasi `bytes % mapping`), DEV-28 diperluas. Isi S-DOC-15, S-DOC-20, S-META-09, dan S-HTTP-21 diperbarui.
- Setelah putaran 4 masih ada 22 butir daftar periksa yang belum diperiksa, kebanyakan karena butuh request tulis ke
  oracle hidup atau server Karat (bagian 7, 11, dan 12).
- Nondeterminisme normalizer nama hash (temuan integrasi Gerbang 5 G5-INT-2) diperbaiki S23 (K29: `4d50959`,
  `bccbed5`, `d3804eb`). Nama yang seluruhnya angka atau tanpa angka kini dikenali hanya dengan bukti di kedua sisi,
  sedangkan angka 10 digit dan kata biasa tetap dibandingkan literal (bagian 7).
- Integrasi Gerbang 6 tidak membutuhkan perbaikan kode, harness, atau skenario:
  - HEAD kode `7844168` LULUS `KARAT_MILESTONE=M3 scripts/ci.sh full` (`20261211T003031Z`).
  - Suite `scenarios/write/**` (121 file, 120 bergerbang M3) berpemulihan lulus dua kali dengan hasil identik.
  - Self-check `write/ --repeat 2` berpemulihan lulus (242/242).
- Tiga run CI berturut-turut untuk commit dokumen ini (K31): bagian 10.

Ketujuh butir acceptance tetap lulus di HEAD kode `7844168`, jadi status "M3 selesai" dipertahankan (K27, K31).

## 2. Acceptance M3

| # | Butir acceptance | Status | Bukti |
| --- | --- | --- | --- |
| 1 | Suite difftest `write/` lulus 100%: respons sama, selisih isi DB kosong setelah normalisasi | LULUS | **Gerbang 6, HEAD kode `7844168`** (S23 + S24): dua run berpemulihan `--milestone M3` (`DIFFTEST_RESTORE=all`, DB `karat_m3g6`, port 18290, run `1796950469` dan `1796950871`): 121 skenario, 120 bergerbang M3 lulus, 0 gagal; 1 di luar gerbang (`write/api/csrf_user_desk`); langkah 1297 PASS / 8 FAIL / 2 DEV di kedua run (8 FAIL semua di `csrf_user_desk`, 2 DEV = DEV-25 `write/child/move_row`); status per langkah dan kode HTTP identik antar run (diff kosong); dbdiff skenario 120 PASS (satu-satunya FAIL di `csrf_user_desk`); dbdiff penuh LULUS; segmen sebelum reset 11 diambil, 11 LULUS (termasuk segmen baru sebelum `write/lifecycle/review_shadow_single_submit`); 0 "timestamp bergeser". Self-check `write/ --repeat 2` berpemulihan (run `1796951250`): 242/242 skenario, 2394 PASS, 0 FAIL. CI `20261211T003031Z 7844168 difftest ok 1140s` (oracle vs Karat 381 skenario: 374 bergerbang lulus, 0 gagal, 7 di atas gerbang; self-check 381/381). **Gerbang 5, HEAD kode `ab56efe`** (setelah skenario `mask_restore` dipatok): dua run berpemulihan `--milestone M3` (DB `karat_m3g5`, run `1796937434` dan `1796937799`) dengan angka sama persis dengan run `38fc557` di bawah (110/110 bergerbang, 1184 PASS / 8 FAIL / 2 DEV, dbdiff skenario 110 PASS, dbdiff penuh dan 10/10 segmen LULUS, 0 "timestamp bergeser"); status per langkah dan kode HTTP identik antara kedua run dan juga dengan run `38fc557`. Self-check `write/ --repeat 2` berpemulihan (run `1796938124`): 222/222, 2186 PASS. CI `20261210T205459Z ab56efe difftest ok 1082s` (oracle vs Karat 364 bergerbang lulus, 0 gagal; self-check 371/371). **Gerbang 5, HEAD kode `38fc557`**: dua run berpemulihan `--milestone M3` (`DIFFTEST_RESTORE=all`, DB `karat_m3g5`, port 18290, run `1796933177` dan `1796933563`): 111 skenario, 110 bergerbang M3 lulus, 0 gagal; 1 di luar gerbang (`write/api/csrf_user_desk`); langkah 1184 PASS / 8 FAIL / 2 DEV di kedua run (8 FAIL semua di `csrf_user_desk`, 2 DEV = DEV-25 `write/child/move_row`); status per langkah dan kode HTTP identik antar run (diff kosong); dbdiff skenario 110 PASS (satu-satunya FAIL di `csrf_user_desk`); dbdiff penuh LULUS; segmen sebelum reset 10 diambil, 10 LULUS; 0 "timestamp bergeser". Self-check `write/ --repeat 2` berpemulihan (run `1796933902`): 222/222 skenario, 2186 PASS, 0 FAIL. CI: `20261210T194304Z 38fc557 difftest ok 1105s` (oracle vs Karat 371 skenario: 364 bergerbang lulus, 0 gagal, 7 di atas gerbang; self-check 371/371). **Gerbang 4**: dua run berpemulihan `--milestone M3` (DB `karat_m3g4`, run `1796888579` dan `1796888910`): 98 skenario, 97 bergerbang M3 lulus, 0 gagal; 1 di luar gerbang (`write/api/csrf_user_desk` berlabel M4, `/desk` non-Administrator S-BOOT-01); langkah 1088 PASS / 8 FAIL / 2 DEV di kedua run (8 FAIL semua di `csrf_user_desk`, 2 DEV = DEV-25 `write/child/move_row`); status per langkah identik antar run (diff kosong). dbdiff skenario 97 PASS (satu-satunya FAIL di `csrf_user_desk`); dbdiff penuh LULUS; segmen sebelum reset 10 diambil, 10 LULUS; 0 "timestamp bergeser". Self-check `write/ --repeat 2` berpemulihan: 196/196 skenario, 2020 PASS. CI: `20261210T072122Z 0e4b029 difftest ok 1016s` |
| 2 | Jalur error: mandatory, Link tidak valid, duplikat, konflik `modified`, transisi `docstatus` ilegal, izin ditolak | LULUS | Skenario bergerbang dalam run butir 1 (Gerbang 4, Gerbang 5, dan Gerbang 6), ditambah skenario gelombang 6 `write/client/review_shadow_insert_order` (MandatoryError dan error insert lain tidak lagi tertutup TypeError key klien, L1a-32) dan skenario gelombang 5 `write/lifecycle/review_docstatus_big`, `review_docstatus_big_perm` (`docstatus` di luar i64: izin, `modified` usang, nama tidak ada), `write/perm/review_no_perm_falsy_name`, `write/validate/review_link_value_type`, `write/naming/review_name_u64`: `write/validate/mandatory`, `write/errors/link_client`, `write/validate/select_link`, `dynamic_link`, `write/errors/duplicate_v2`, `write/validate/unique_duplicate`, `write/errors/modified_{client,v1,v2}`, `write/errors/docstatus_{client,v2}`, `write/lifecycle/docstatus_errors`, `write/perm/{perm_write,perm_create,permlevel,permlevel_no_read,share_write}`, `write/lifecycle/limited_token` (K20 `write/errors/` per pintu masuk) |
| 3 | 50 insert paralel ke `KT Series` tanpa nama ganda | LULUS | Gerbang 6: CI `20261211T003031Z 7844168` `difftest:parallel-p1-oracle ok -` dan `...parallel-p1-karat ok -` (2xx 50/50 kedua sisi, `tabSeries.current` 3 -> 53, 50 baris); kedua run suite `write/` Gerbang 6 juga 50/50 kedua sisi. Gerbang 5: CI `20261210T205459Z ab56efe` dan `20261210T194304Z 38fc557` `difftest:parallel-p1-oracle ok -` dan `...parallel-p1-karat ok -` (2xx 50/50 kedua sisi, `tabSeries.current` 3 -> 53, 50 baris); keempat run suite `write/` Gerbang 5 juga 50/50 kedua sisi. Gerbang 4: P1 (`KT-.####`, sesi Administrator, n=50, pool Karat 8 = `workers × threads` oracle, K18): CI `20261210T072122Z 0e4b029 difftest:parallel-p1-oracle ok -` dan `...parallel-p1-karat ok -`: 2xx 50/50 kedua sisi, `tabSeries.current` 3 -> 53, 50 baris; dua run suite butir 1 juga 50/50 kedua sisi |
| 4 | Uji bolak-balik: DB hasil Karat lolos `bench migrate` di oracle tanpa perubahan skema | LULUS | Gerbang 6: `20261211T003031Z 7844168 difftest:roundtrip ok -`: `bench migrate` atas `karat_difftest` (17 tabel berubah dari pristine) rc=0, `get_doc` 463 dokumen tanpa yang buruk, skema sebelum = sesudah. Gerbang 5: `20261210T205459Z ab56efe difftest:roundtrip ok -` dan `20261210T194304Z 38fc557 difftest:roundtrip ok -`, keduanya: `bench migrate` atas `karat_difftest` (17 tabel berubah dari pristine) rc=0, `get_doc` 455 dokumen tanpa yang buruk, skema sebelum = sesudah (6989 baris). Gerbang 4: `20261210T072122Z 0e4b029 difftest:roundtrip ok -`: `bench migrate` atas `karat_difftest` (15 tabel berubah dari pristine) rc=0, `get_doc` 413 dokumen tanpa yang buruk, skema sebelum = sesudah (6989 baris) |
| 5 | Tidak ada stub ber-"Dihapus di" M3 | LULUS | Gerbang 6 di `7844168`: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 5/5 (juga tahap `rust` CI `20261211T003031Z 7844168 rust ok 90s`); registri tetap 82 baris, S24 hanya mengubah isi S-DOC-15, S-DOC-20, S-META-09, S-HTTP-21 (bagian 7). Gerbang 5 di `38fc557`: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 5/5 (juga tahap `rust` CI `20261210T194304Z 38fc557 rust ok 88s` dan `20261210T205459Z ab56efe rust ok 87s`); registri tetap 82 baris, S22 hanya mengubah isi S-DOC-08, S-DOC-12, S-DOC-20 (bagian 7). Gerbang 4: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` lulus (juga diekspor tahap `rust` CI, `20261210T072122Z 0e4b029 rust ok 99s`); skrip ADR 0003 di `0e4b029`: 82 baris, 0 memuat M3 |
| 6 | ADR 0004 diterima | LULUS | `docs/adr/0004-strategi-controller.md` Status "diterima (opsi D, varian D+)", 8 Desember 2026 |
| 7 | `scripts/ci.sh full` hijau dengan gerbang M3 | LULUS | Gerbang 6: HEAD kode `7844168` `20261211T003031Z` semua tahap `ok` ("ci: LULUS untuk 7844168"); run akhir Gerbang 5 `d0b2e03` `20261210T220120Z` LULUS; tiga run berturut-turut untuk commit dokumen Gerbang 6 (K31): bagian 10. Gerbang 5: HEAD kode `ab56efe` `20261210T205459Z` semua tahap `ok` ("ci: LULUS untuk ab56efe"); sebelumnya `38fc557` `20261210T194304Z` LULUS dan commit dokumen `c6a2beb` `20261210T203002Z` serta `8e7d349` `20261210T213833Z` GAGAL di `difftest` (nondeterminisme skenario dan normalizer nama hash, bagian 7); run akhir untuk commit dokumen Gerbang 5: bagian 10. Gerbang 4: `20261210T072122Z 0e4b029` semua tahap `ok` ("ci: LULUS untuk 0e4b029"); run akhir untuk commit dokumen `9f4ee45`: `20261210T080252Z 9f4ee45` semua tahap `ok` ("ci: LULUS untuk 9f4ee45", bagian 10) |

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
Run akhir Gerbang 5 (`d0b2e03`) dan run gelombang 6 (`7844168`, 381 skenario): bagian 10.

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

- **Penundaan tepi FR M3** (label jujur U2, fail-closed D-4): S-DOC-13 (fieldtype Phone, `phonenumbers`), S-DOC-15 (teks
  tanggal/waktu non-ISO, timedelta, datetime ber-zona di jalur tulis; sejak gelombang 6 semua teks yang ditolak
  `datetime.fromisoformat`), S-DOC-20 (angka di luar i64; sejak gelombang 6 juga NaN/Infinity/1e400, surrogate tunggal,
  dan nesting 1025..52145 di `json.loads` stdlib), dan bagian `as_csv` S-HTTP-21. S-DOC-13/15/20 adalah pengecualian
  biaya bernama ADR 0003 yang diputuskan user di Gate 2 SPEC (penutupan M4).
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
- **DEV-28**: batas rekursi `is_json` tetap (52145) vs batas stack CPython; sejak gelombang 6 juga untuk `json.loads`
  stdlib di jalur tulis M3 (L1d-31, `ef421cf`).
- **DEV-29**: job `enqueue_after_commit` dijalankan sinkron setelah commit akhir, sebelum respons.
- **DEV-30** (gelombang 6, L1e-33/L1e-41/L1e-42, `f92923b`): batas `max_allowed_packet` ditegakkan dari panjang
  statement teks mysqlclient yang dihitung (Karat mengikat parameter), dengan teks SQL Karat sebagai perkiraan; statement
  teks 1–32 GiB diperlakukan seperti paket terlalu besar, mulai 32 GiB `MemoryError`.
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
Suite `scenarios/write/**`: 121 file (tanpa `dbdiff.yaml`; 98 di Gerbang 4, 111 di Gerbang 5), termasuk `write/errors/`
(K20), 9 `review_*` gelombang 4 (K22), 13 `review_*` gelombang 5 (K25/K26), dan 10 `review_*` gelombang 6 (K28/K30).

## 7. Review adversarial (K22 gelombang 4, K25 gelombang 5, K28 gelombang 6)

Kode M3 (`git diff 5cca9ae HEAD -- crates/`) direview dalam 7 lensa (urutan K22: L1 lifecycle/validasi/penamaan, L2
hapus/backlinks/Version/format, L3 handler tulis, L4 keamanan izin tulis, L5 transaksi/konkurensi/pemetaan error, L6
aturan repo dan kesetiaan port, L7 mutu skenario). Setiap temuan diverifikasi skeptis terhadap upstream/oracle. Hasil
L1 gelombang 4 (0 temuan tanpa daftar yang diperiksa) tidak dihitung (K25); baris L1 di bawah adalah hasil ulang
gelombang 5 dalam lima sub-lensa (L1a..L1e), masing-masing dua putaran (p1, p2), ditambah putaran 3 dan 4 (p3, p4)
gelombang 6 atas sisa daftar periksa (K28). Kolom Uncertain baru dipakai di gelombang 5.

| Lensa | Temuan | Terkonfirmasi | Dibantah | Uncertain | Diperbaiki (commit) | Ditunda / catatan |
| --- | --- | --- | --- | --- | --- | --- |
| L1a lifecycle dan transisi `docstatus` (gel. 5) | 4 (p1 1, p2 3) | 4 | 0 | 0 | L1a-01 `63fa8b4` (dispatch tipe nama `load_from_db`); L1a-21 `29f66d9` (pagar global search DocType child); L1a-22 `93969b4` (`docstatus` di luar i64 baru gagal di `check_docstatus_transition`); L1a-23 `6bc7bb1` (`raise_no_permission_to` nama falsy) | — (8 butir sisa setelah p2 diperiksa gel. 6) |
| L1b validasi (gel. 5) | 6 (p1 4, p2 2) | 6 | 0 | 0 | L1b-01, L1b-02, L1b-04 `6178ce8` (`_get_link_values` lewat port `get_value`); L1b-03 `ca9bb2d` (label NULL dicetak `None`); L1b-21, L1b-22 `ece49b1` (UAS `cast_fieldtype` dan `str()` Python) | — (7 butir sisa diperiksa gel. 6) |
| L1c penamaan (gel. 5) | 4 (p1 2, p2 2) | 4 | 0 | 0 | L1c-01 `723bcba` (`\w` Python); L1c-02 `9f31f32` (digit Unicode UUID); L1c-21 `f1bbb5d` (nama u64 = int Python, `NameError`); L1c-22 `c71fd74` (atribut instance `_action`, `_doc_before_save`, `_original_modified`) | — (7 butir sisa diperiksa gel. 6) |
| L1d default, koersi, serialisasi (gel. 5) | 7 (p1 4, p2 3) | 7 | 0 | 0 | L1d-01 `ece49b1` (duplikat L1b-21); L1d-02, L1d-23 `38fc557` (integer di luar 64-bit, `-0`); L1d-03, L1d-04, L1d-21, L1d-22 `e7ee8af` (default `:DocType` lewat port `get_value`, template child setiap tabel) | — (7 butir sisa diperiksa gel. 6) |
| L1e child table dan SQL tulis (gel. 5) | 3 (p1 2, p2 1) | 3 | 0 | 0 | L1e-01 `38fc557` (u64 `BIGINT UNSIGNED`; duplikat sebagian L1d-02); L1e-02 `63fa8b4` (Single tanpa baris `name`); L1e-21 `e7ee8af` (duplikat L1d-03 + L1d-04) | — (6 butir sisa diperiksa gel. 6) |
| L1a (gel. 6) | 5 (p3 3, p4 2) | 5 | 0 | 0 | L1a-32 `48edf2a` (`get_valid_dict` shadow INSERT sesudah `_sanitize_content`); L1a-33 `ef421cf` (NaN/Infinity `frappe.client.*` D-4); L1a-31, L1a-41, L1a-42 `7844168` (shadow per jalur masuk dan bentuk dokumen) | Sebagian fail-closed D-4: key baris child (S-HTTP-21), NaN/Infinity (S-DOC-20); 5 butir belum diperiksa setelah p4 |
| L1b (gel. 6) | 4 (p3 2, p4 2) | 4 | 0 | 0 | L1b-31 `472edd9` (batas RecursionError email per jalur); L1b-32, L1b-41, L1b-42 `d82772a` (port `fromisoformat` CPython 3.14) | Teks yang ditolak `fromisoformat` D-4 S-DOC-15; 4 butir belum diperiksa |
| L1c (gel. 6) | 5 (p3 1, p4 4) | 5 | 0 | 0 | L1c-31, L1c-41, L1c-43, L1c-44 `e9ecfa3` (kondisi DNR `__dict__`, `repr`, `sanitize_column`); L1c-42 `d2071b5` (int kecil diikat LONG) | `sqlparse.format` D-4 S-META-09; L1c-31/41/43/44 tanpa skenario (fixture v4); 5 butir belum diperiksa |
| L1d (gel. 6) | 5 (p3 2, p4 3) | 5 | 0 | 0 | L1d-31, L1d-41, L1d-43 `ef421cf` (`json.loads` stdlib); L1d-32 `8128af7` (cadangan `json.dumps`); L1d-42 `783871a` (`ValueError` filter date/datetime/timedelta) | Nesting 1025..52145 dan NaN/1e400/surrogate D-4 S-DOC-20; L1d-42 tanpa skenario; 4 butir belum diperiksa |
| L1e (gel. 6) | 5 (p3 3, p4 2) | 5 | 0 | 0 | L1e-31, L1e-32, L1e-33, L1e-41, L1e-42 `f92923b` (format bytes CPython, ukuran statement teks mysqlclient) | DEV-30 baru; 4 butir belum diperiksa |
| L2 | 2 | 2 | 0 | — | L2-01 `f66b711` (`ignore_linked_doctypes` atribut dokumen saat cancel); L2-02 `bf7a47c` (`delete_items` urutan `sorted` CPython) | — |
| L3 | 6 | 6 | 0 | — | L3-01 `40e854b`, `8faf19c`; L3-02 `4ca2254` (mask numerik di respons create/update); L3-03, L3-04 `bf7a47c`; L3-05 `d1c05dd` (kwarg `self` = TypeError binding); L3-06 `d2a68f4` (v2 `as_dict` + `name`) | — |
| L4 | 1 | 1 | 0 | — | L4-01 `966de1b` (update after submit membandingkan baris child induk lain dengan isi DB, DEV-25 diperluas) | Catatan keamanan: `UpdateAfterSubmitError` memuat nilai DB baris asing, sama dengan oracle (ditiru, terlihat dari luar) |
| L5 | 2 | 2 | 0 | — | L5-01 `40e854b` (bulk_update tidak menelan D-4); L5-02 `b3d4665` (L1 Single dibuang juga setelah rollback) | Sisa L5-02 di `karat-db`: `singles::get` lewat transaksi yang sudah menulis `tabSingles` mengisi L1 bersama dengan nilai belum commit sampai invalidasi after-commit/after-rollback (jendela setara cache Redis upstream; hanya Single fixture yang bisa ditulis di M3). Ditunda ke M4/M5 (pemilik `karat-db`), dicatat di `crates/karat-db/src/singles.rs` |
| L6 | 7 | 7 | 0 | — | L6-01 `40e854b`; L6-02 `bf7a47c`; L6-03 `a95f4c8` (`frappe.client.insert` child `parentfield` list/dict); L6-04 `9d396c7` (kondisi Naming Rule Time `get_timedelta`); L6-05 `1aeb78c`; L6-06 `766ddab` (autoname `field:` repr Python non-ASCII); L6-07 `1ef49bd` (`docstatus` digit Unicode) | — |
| L7 | 6 | 4 | 2 | — | L7-01, L7-03 `9ee875e` (skenario diperketat ke `body`); L7-04, L7-05 `4113bca` (harness) | L7-02, L7-06 dibantah |
| **Jumlah** | **72** (gel. 4 L2–L7: 24; gel. 5 L1: 24; gel. 6 L1: 24) | **70** | **2** | **0** | 70 diperbaiki. Gel. 4: 22 (S20: 8 commit perbaikan + `7f700c8` rapikan `check_if_latest`; S21: 5 commit perbaikan + `8faf19c` komentar; Gerbang 4: 2 commit). Gel. 5: 24 dalam 13 commit S22 (`ece49b1`..`38fc557`). Gel. 6: 24 dalam 10 commit S24 (`48edf2a`..`7844168`) | 1 sisa ditunda (L5-02 karat-db); 0 temuan gel. 5 dan gel. 6 ditunda; sisa cakupan L1 setelah p4: 22 butir (subbagian Gelombang 6) |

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
  L1c 7, L1d 7, L1e 6 (total 35). Hasil gelombang 5 karena itu bukan klaim bahwa wilayah L1 sudah bersih. Butir sisa ini
  diperiksa gelombang 6 (K28, subbagian berikut).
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

### Gelombang 6 (K28–K31)

- **Keputusan (K28)**: pertanyaan bagian 12 butir 7 diputuskan orchestrator atas delegasi user 8 Desember: putaran 3
  sebelum M4, dibatasi pada 35 butir sisa (L1a 8, L1b 7, L1c 7, L1d 7, L1e 6). Setiap sub-lensa wajib mengembalikan
  daftar `checked`/`unchecked`, dan setiap temuan diverifikasi skeptis seperti K25. Putaran 4 dijalankan di kelima
  sub-lensa, karena putaran 3 di setiap sub-lensa menghasilkan temuan terkonfirmasi dan masih menyisakan butir.
- **Hasil review**: 24 temuan (putaran 3: 11, putaran 4: 13), semuanya terkonfirmasi: 0 dibantah, 0 uncertain, 0
  ditunda. Tingkat: 3 medium (L1a-41, L1d-41, L1d-43), sisanya low. Kolom "Entri diperiksa" adalah jumlah entri
  `checked` yang dikembalikan sub-lensa; satu butir bisa dipecah menjadi beberapa entri.

  | Sub-lensa | Putaran | Butir ditugaskan | Entri diperiksa | Temuan | Terkonfirmasi | Dibantah | Uncertain | Belum diperiksa |
  | --- | --- | --- | --- | --- | --- | --- | --- | --- |
  | L1a | p3 | 8 | 15 | 3 (L1a-31, L1a-32, L1a-33) | 3 | 0 | 0 | 4 |
  | L1a | p4 | 4 | 11 | 2 (L1a-41, L1a-42) | 2 | 0 | 0 | 5 |
  | L1b | p3 | 7 | 7 | 2 (L1b-31, L1b-32) | 2 | 0 | 0 | 3 |
  | L1b | p4 | 3 | 6 | 2 (L1b-41, L1b-42) | 2 | 0 | 0 | 4 |
  | L1c | p3 | 7 | 8 | 1 (L1c-31) | 1 | 0 | 0 | 4 |
  | L1c | p4 | 4 | 8 | 4 (L1c-41..L1c-44) | 4 | 0 | 0 | 5 |
  | L1d | p3 | 7 | 18 | 2 (L1d-31, L1d-32) | 2 | 0 | 0 | 5 |
  | L1d | p4 | 5 | 6 | 3 (L1d-41, L1d-42, L1d-43) | 3 | 0 | 0 | 4 |
  | L1e | p3 | 6 | 7 | 3 (L1e-31, L1e-32, L1e-33) | 3 | 0 | 0 | 4 |
  | L1e | p4 | 4 | 6 | 2 (L1e-41, L1e-42) | 2 | 0 | 0 | 4 |
  | **Jumlah** | p3 + p4 | 55 (p3 35, p4 20) | 92 | 24 | 24 | 0 | 0 | 22 setelah p4 |

- **Perbaikan (K30, S24)**: 10 commit `48edf2a`..`7844168` lewat `scripts/commit-own.sh -s S24`, satu commit per temuan
  atau kelompok sejenis, dengan path:fungsi upstream di pesan:
  - L1a-32 `48edf2a`: `get_valid_dict` di urutan shadow INSERT sesudah `_sanitize_content`
    (`frappe/model/document.py:_set_defaults` tidak memanggilnya pada dokumen klien baru; panggilan pertama di
    `_validate`), jadi TypeError key klien tidak lagi mendahului MandatoryError dan error insert lain.
  - L1d-31, L1d-41, L1a-33, L1d-43 `ef421cf`: `json.loads` stdlib di jalur tulis (`savedocs`, `frappe.client.*`
    termasuk `set_value`, `delete_items`) memakai port pemindai Python (`karat_meta::user_settings::json_loads_stdlib`).
    Nesting 128..1024 diterima nyata. NaN/Infinity/1e400/surrogate tunggal, integer di luar 64-bit, dan nesting
    1025..52145 dijawab D-4 S-DOC-20. Cadangan `set_value` `{fieldname: ""}` hanya untuk JSONDecodeError
    (`frappe/client.py:set_value`).
  - L1d-42 `783871a`: default `:DocType` dengan `reference_name` date/datetime/timedelta melempar `ValueError
    'Unsupported filters type'` (`frappe/model/create_new.py:get_default_based_on_another_field` lewat
    `frappe/database/query.py:Engine.apply_filters`).
  - L1e-31, L1e-32, L1e-33, L1e-41, L1e-42 `f92923b`: format `bytes % mapping` CPython (`CHARMASK`, batas presisi
    `INT_MAX`, `MemoryError`) dan ukuran statement teks mysqlclient terhadap `max_allowed_packet` (DEV-30 baru).
  - L1c-31, L1c-41, L1c-43, L1c-44 `e9ecfa3`: kondisi Document Naming Rule membaca `__dict__` (list baris child,
    `DocStatus`, `_dict`, `Meta`), cast teks memakai `repr`, dan `sanitize_column` ditiru
    (`frappe/core/doctype/document_naming_rule/document_naming_rule.py:apply`, `frappe/utils/data.py:evaluate_filters`,
    `_sanitize_column`).
    Field kondisi yang bisa diubah `sqlparse.format` (huruf besar, spasi, komentar, non-ASCII) dijawab D-4 S-META-09.
  - L1b-32, L1b-41, L1b-42 `d82772a`: `get_datetime` memakai port `datetime.fromisoformat` CPython 3.14
    (`frappe/utils/data.py:get_datetime`). Bentuk dasar `HHMM[SS]` nyata; teks yang ditolak `fromisoformat` dijawab D-4
    S-DOC-15.
  - L1d-32 `8128af7`: `orjson_dumps` jatuh ke `json.dumps` untuk nilai lebih dalam dari 254 kontainer
    (`frappe/utils/data.py:orjson_dumps` menangkap `orjson.JSONEncodeError`; body `frappe/utils/response.py:as_json`).
  - L1c-42 `d2071b5`: int kecil diikat LONG sehingga pesan MariaDB 4078 menyebut `int` seperti literal mysqlclient
    (`MySQLdb/connections.py:Connection.literal`; `frappe/model/naming.py:set_new_name`).
  - L1b-31 `472edd9`: batas RecursionError parser alamat email (`email/_parseaddr.py:AddrlistClass.getcomment`, dari
    `frappe/model/base_document.py:_validate_data_fields`) mengikuti kedalaman jalur pemanggil, diukur di oracle untuk
    savedocs Save/Submit, `frappe.client.insert/insert_many/save/set_value/submit`, dan REST v1/v2 create/update.
  - L1a-41, L1a-42, L1a-31 `7844168`: key klien yang menutupi method `Document` diperiksa per jalur masuk
    (`frappe.client.insert`, REST create/update, `set_value`) dan per bentuk dokumen (Table, Single, Attach, Password,
    Prompt + `__newname`, `__temporary_name`, `get_formatted`), termasuk ekor respons `copy_with`/`apply` + `as_dict`.
    Key baris child yang menutupi method dijawab D-4 (S-HTTP-21 diperluas), karena urutan panggilan per baris belum
    direkam.
- **Skenario baru** (11 file, `scenarios/write/**` kini 121 file, 120 bergerbang M3): `write/client/
  review_shadow_insert_order`, `review_json_loads_depth`, `review_shadow_paths`, `review_shadow_shapes`,
  `write/validate/review_text_packet` (body ±9 MB), `review_email_recursion`, `write/lifecycle/review_iso_basic_time`,
  `write/api/review_orjson_fallback`, `write/naming/review_uuid_int_name`, dan
  `write/lifecycle/review_shadow_single_submit` (`isolation: reset`, KT Submittable + KT Single), ditambah langkah
  15–20 di `write/validate/list_dict`. Sepuluh skenario baru `isolation: shared` hanya menyisipkan DocType yang
  penamaannya tidak menyentuh `tabSeries` atau sequence (K30). Kegagalan sebelum perbaikan dibuktikan S24 terhadap
  Karat pribadi untuk `review_shadow_insert_order`, `list_dict` langkah 15–19, `review_text_packet`,
  `review_iso_basic_time`, `review_orjson_fallback`, dan `review_uuid_int_name`; untuk sisanya buktinya dari
  verifikator. `review_shadow_single_submit` hanya diverifikasi Karat vs Karat oleh S24; Gerbang 6 menjalankannya
  terhadap oracle berpemulihan (hasil di bawah).
- **Tanpa skenario end-to-end**: L1c-31, L1c-41, L1c-43, L1c-44 (butuh Document Naming Rule uji, yang tidak boleh
  dibuat di oracle hidup) dan L1d-42 (butuh DocType induk dengan field Time dan child berdefault `:DocType`). Kelimanya
  punya uji unit atau uji DB; usul fixture v4 (bagian 11).
- **Registri**: tidak ada ID stub baru. Baris yang isinya berubah: S-DOC-20 (lokasi pindah ke `json_loads_stdlib`,
  cakupan NaN/Infinity, surrogate, nesting 1025..52145, int > 4300 digit), S-DOC-15 (`fromisoformat` CPython 3.14),
  S-META-09 (`rule.rs:sanitize_column`), S-HTTP-21 (key baris child yang menutupi method, `shadow.rs:reach`). Deviasi:
  DEV-30 baru (ukuran statement teks mysqlclient dan alokasi `bytes % mapping`), DEV-28 diperluas ke `json.loads` stdlib
  jalur tulis. Tidak ada dependency baru.
- **Perbaikan sebagian (fail-closed D-4, terdaftar)**: L1a-31 (key baris child), L1a-33/L1d-41 (penerimaan nyata
  NaN/Infinity/1e400/surrogate), L1d-31 (nesting 1025..52145), L1c-41 (`sqlparse.format` belum di-port), L1b-32/L1b-42
  (teks yang ditolak `fromisoformat` menjadi D-4, bukan 417/200 seperti oracle). Rinciannya bagian 11.
- **Normalizer nama hash (K29, S23, temuan integrasi Gerbang 5 G5-INT-2)**: 3 commit `4d50959` (`normalize.rs`:
  `ReqWindow`, `HashRule::timed`, `paired_hashes`/`pair_walk`), `bccbed5` (runner memasang jendela request per sisi),
  `d3804eb` (`docs/difftest.md` bagian Token, butir nama hash).
  - Bentuk nama v16 (`frappe/model/naming.py:make_autoname("hash")` = `(_get_timestamp_prefix() +
    _generate_random_string(7))[:10]`): `request_part` kosong (monitor oracle mati; Karat tanpa monitor, S-HTTP-13),
    tiga karakter awalan waktu = 15 bit terbawah desidetik dalam base32hex, tujuh karakter acak.
  - Aturan baru: dua token 10 karakter berbeda di posisi yang sama (path dan jumlah token sama) dikenali bersama
    sebagai hash hanya bila **masing-masing** punya bukti di sisinya sendiri (berangka-berhuruf, nilai utuh, sudah
    dipetakan, atau awalan waktunya jatuh di jendela request langkah itu yang diukur runner sendiri, kelonggaran 2
    desidetik modulo 32768) dan paling sedikit satu memuat huruf. Dua angka 10 digit tidak pernah dipasangkan; aturan
    lama (tanpa angka vs berangka-berhuruf) tetap.
  - Bukti tidak melonggar (`crates/karat-difftest/src/normalize.rs`):
    - regresi `regresi_c6a2beb_nama_hash_seluruhnya_angka_di_teks` (`4818540434` vs `481gk7vrfm`) dan
      `regresi_8e7d349_nama_hash_tanpa_angka_di_teks_kedua_sisi` (`gkmvcetbic` vs `gkmcksvobd`). S23 memasang normalizer
      lama dengan uji baru: 5 uji gagal, termasuk kedua regresi dan property; dengan kode baru lulus;
    - uji negatif yang tetap mendeteksi beda: `angka_10_digit_berbeda_tetap_terlihat` (termasuk saat jendela sengaja
      memuat awalannya), `kata_biasa_tanpa_angka_tetap_terlihat` (`navigation` vs `revalidate`, kata biasa vs nama sah),
      `pemetaan_tidak_konsisten_antarlangkah_tetap_gagal`, beda urutan nama;
    - `jendela_request_dan_awalan_waktu` (melewati batas putaran, jendela terbalik, selebar satu putaran);
    - property berseed `property_nama_hash_v16_hanya_beda_nama_selalu_sama` (4000 kasus, nama dibangkitkan dengan
      algoritme v16, sebagai nilai utuh dan di teks) dan `property_angka_dan_kata_acak_yang_berbeda_tetap_terlihat`;
    - uji runner `window_request_bukti_awalan_waktu_nama_hash` dengan server tiruan, plus kontrol negatif (awalan jauh
      dari jendela tetap gagal).
  - Batas yang diketahui dan diuji (tetap literal, bukan pelonggaran): dua nama seluruhnya angka di posisi yang sama
    (≈ 9e-8 per pasangan saat awalan angka semua); nama tanpa bukti komposisi yang pertama muncul di teks pada langkah
    sesudah pembuatannya; dua kata biasa berawalan tiga huruf sama yang kebetulan cocok jendela kedua sisi (≈ 2e-4 per
    langkah) tersamarkan. Bukti waktu mengandalkan jam host yang sama untuk runner, oracle, dan Karat; bila jamnya
    bergeser aturan jatuh ke perilaku lama (literal).
  - Pesan commit `4d50959` merujuk "M3-D13 H2"; rujukan yang lebih tepat `docs/m3/suite.md` bagian normalisasi (H2 =
    masker per sisi). Dicatat di sini tanpa `--amend`.
- **Sisa cakupan setelah putaran 4** (22 butir: L1a 5, L1b 4, L1c 5, L1d 4, L1e 4). Hasil gelombang 6 karena itu juga
  bukan klaim bahwa wilayah L1 bersih. Sebagian besar butir sisa tidak diperiksa karena butuh request tulis ke oracle
  hidup atau server Karat, yang dilarang bagi agen review (K24, K30); sisanya kasus rekaan atau di luar jalur tulis M3:
  - L1a: urutan `set` vs `_validate_non_negative` di UPDATE KT Types; jalur SUBMIT/SUBMIT_INSERT/UPDATE_AFTER_SUBMIT
    untuk bentuk Attach dan `track_changes` dengan nilai berubah; key klien `__json__` di REST v1; `frappe.client.insert`
    cabang DocType child (kelas L1a-31); `frappe.client.bulk_update` (D-4 fail-closed L3-01).
  - L1b: ambang absolut RecursionError per jalur HTTP di oracle (butuh POST); offset dengan komponen ketiga atau sampah
    (`+05:30:xx`); `naming/rule.rs:327` (`get_datetime` untuk penamaan berbasis tanggal) untuk teks L1b-41/L1b-42;
    diff Version untuk nilai kelas L1b-32 (`10:30.5`) yang bergantung pada mode strict MariaDB.
  - L1c: akar L1c-42 di jalur baca M2 (`get_value`/`get_doc`/REST GET dengan nama int pada DocType UUID); field Link ke
    DocType UUID (tidak ada fixture); konfirmasi protokol biner sqlx dengan skenario (kini dicakup
    `write/naming/review_uuid_int_name`, lulus di run Gerbang 6); `_field_autoname`/`format:{field}` dengan nilai
    list/dict untuk field JSON ber-autoname (tidak ada fixture); `sqlparse.strip_comments` pada field kondisi DNR
    (kini D-4 S-META-09 lewat L1c-41).
  - L1d: `delete_items` `json_loads_arg` untuk nama integer di luar u64 (kini lewat `json_loads_stdlib`, L1d-43);
    `copy_with_fieldlevel_read_permissions_masked` vs `get_valid_dict` dua kali (lensa izin/mask); field Babel selain
    y/M/d/H/m/s (tidak terjangkau klien M3, locale lain S-MISC-05); gema `__run_link_triggers` terhadap server Karat
    (kini dijalankan `write/api/review_orjson_fallback`, lulus di run Gerbang 6).
  - L1e: paket terikat Karat sendiri di atas 16 MiB (body 16–25 MiB); data Version ber-`track_changes` yang melewati
    16 MiB pada nilai lebih kecil (bagian L1e-42, DEV-30); lebar format ratusan MB sampai GB di oracle (membebani host
    bersama, DEV-30); sisi Karat L1e-41/L1e-42 hanya dari kode dan uji unit (kini dicakup `write/validate/list_dict`
    langkah 15–20 dan `review_text_packet`).
- **Integrasi Gerbang 6 (K31)**: tree bersih di `7844168` (tidak ada perubahan S23/S24 yang belum di-commit). Kode
  S23 dan S24 tidak membutuhkan perbaikan integrasi:
  - `make check` hijau: 71 blok `test result: ok`, 988 lulus, 0 gagal.
  - `cargo deny check`: advisories, bans, licenses, dan sources ok.
  - `KARAT_STUB_GATE=M3` stub_registry: 5/5; registri tetap 82 baris.
  - CI penuh HEAD kode `7844168` LULUS: `20261211T003031Z` (bagian 10).
  - Suite `write/` berpemulihan lulus dua kali dengan hasil identik (run `1796950469`, `1796950871`), dan self-check
    `write/ --repeat 2` lulus (242/242, run `1796951250`; bagian 2, butir 1). Skenario reset baru
    `write/lifecycle/review_shadow_single_submit` lulus terhadap oracle berpemulihan di CI (self-check dan oracle vs
    Karat) dan di kedua run suite.
  - Property test normalizer diulang dengan 5 seed acak `KARAT_NORMALIZE_SEED` (`652d4afe`, `fb45906f`, `4220e3e2`,
    `84d492d2`, `a731c9d1`): semuanya lulus; 37 uji `normalize::tests` lulus.
  - Tidak ada perubahan kode, harness, atau skenario oleh Gerbang 6.

## 8. Keputusan yang diambil orchestrator atas delegasi user

User mendelegasikan semua keputusan terbuka M3 dengan kalimat "yang M3 pilihkan yang terbaik" (8 Desember 2026).
Ringkasan dari `docs/m3/decisions.md` bagian "Catatan keputusan 8 Desember 2026" dan Adendum orchestrator 1–5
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
- **Adendum 5** (11 Desember, gelombang 6): K28 sisa cakupan review L1 diperiksa sebelum M4 dalam putaran 3, dan putaran
  4 per sub-lensa bila putaran 3 menemukan cacat dan masih ada butir sisa (menjawab bagian 12 butir 7). K29 normalizer
  nama hash diperbaiki S23 sebelum M4. K30 S24 satu-satunya agen penulis; skenario baru yang dijalankan terhadap oracle
  hidup hanya boleh menyisipkan DocType yang penamaannya tidak menyentuh `tabSeries` atau sequence. K31 Gerbang 6: CI
  penuh untuk HEAD akhir tiga kali berturut-turut, ketiganya wajib lulus.
- **Keputusan Gerbang 6 sendiri** (dalam wewenang K31, integrasi):
  - Kode Rust, harness, dan skenario tidak diubah; tidak ada perubahan S23/S24 yang belum di-commit.
  - G5-INT-2 ditutup di bagian 11 dengan syarat ketiga run CI K31 lulus; hasil ketiganya dilaporkan ke orchestrator
    karena commit tidak bisa memuat stempel CI-nya sendiri.
  - Sisa 22 butir daftar periksa setelah putaran 4 tidak diperiksa di gerbang. K28 hanya mengatur putaran 3 dan 4, jadi
    putaran berikutnya di luar wewenang Gerbang 6 (bagian 12, pertanyaan baru).
  - Run berpemulihan memakai DB pristine pribadi `karat_m3g6_pristine`, dan DB itu di-drop saat pembersihan.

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

Gerbang 6 (pool 8), HEAD kode `7844168`; kolom "Suite" adalah run `write/` berpemulihan dengan DB `karat_m3g6`. Semua
kegagalan tetap `500 QueryDeadlockError`, dan jumlah baris DB = kenaikan `tabSeries.current` (tanpa nama ganda):

| Varian | CI `7844168` (`20261211T003031Z`) | Suite run 1 (`1796950469`) | Suite run 2 (`1796950871`) | Status |
| --- | --- | --- | --- | --- |
| P1 `KT-.####` sesi Administrator (bergerbang) | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | LULUS |
| P2 kunci baru `E2E-PAR-…` | 48/50 / 43/50 | 50/50 / 43/50 | 50/50 / 41/50 | dicatat (LULUS) |
| P3 `KTS-` token `user_limited` | 16/50 / 7/50 | 13/50 / 7/50 | 10/50 / 7/50 | dicatat (LULUS) |
| P4 `KTS-` sesi `user_limited` | 50/50 / 50/50 | 50/50 / 50/50 | 50/50 / 50/50 | dicatat (LULUS) |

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

Run akhir Gerbang 5 untuk commit dokumen Gerbang 5 (`CHANGELOG.md`, `CLAUDE.md`, `docs/m3/report.md`) dijalankan
sesudah commit, dengan tree bersih. Sebuah commit tidak bisa memuat stempel CI-nya sendiri, jadi baris
`target/ci/history.tsv` run itu dilaporkan Gerbang 5 ke orchestrator. Syarat K27: run itu wajib LULUS.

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

Run akhir Gerbang 5 untuk commit dokumen `d0b2e03` (sesudah `8e7d349`): **LULUS** ("ci: LULUS untuk d0b2e03",
`20261210T220120Z`), dilaporkan Gerbang 5 ke orchestrator dan dicatat di sini.

Gelombang 6 (Gerbang 6, K31), semua run dengan tree bersih:
- HEAD kode `7844168` (S24 terakhir; memuat S23 `4d50959`, `bccbed5`): **LULUS** ("ci: LULUS untuk 7844168",
  `20261211T003031Z`).
- Tiga run berturut-turut untuk HEAD akhir gelombang 6 `774ece3` (commit dokumen Gerbang 6) dijalankan sesudah commit
  dengan tree bersih: `20261211T012120Z`, `20261211T014313Z`, `20261211T020147Z`, ketiganya **LULUS** ("ci: LULUS untuk
  774ece3"). Sebuah commit tidak bisa memuat stempel CI-nya sendiri, jadi barisnya dilaporkan Gerbang 6 ke orchestrator
  dan dicatat di sini oleh orchestrator (Adendum 6). Syarat K31 terpenuhi.

| Tahap | `d0b2e03` (`20261210T220120Z`, HEAD akhir G5) | `7844168` (`20261211T003031Z`, HEAD kode G6) | `774ece3` (`20261211T012120Z`, K31 run 1) | `774ece3` (`20261211T014313Z`, K31 run 2) | `774ece3` (`20261211T020147Z`, K31 run 3) |
| --- | --- | --- | --- | --- | --- |
| oracle | 8s ok | 8s ok | 8s ok | 8s ok | 8s ok |
| rust | 85s ok | 90s ok | 90s ok | 90s ok | 90s ok |
| audit | 2s ok | 2s ok | 2s ok | 2s ok | 4s ok |
| e2e-oracle | 22s ok | 23s ok | 23s ok | 23s ok | 22s ok |
| difftest | 1061s ok | 1140s ok | 1133s ok | 935s ok | 936s ok |
| e2e-karat | 58s ok | 59s ok | 57s ok | 56s ok | 55s ok |
| Total tahap | 1236s | 1322s | 1313s | 1114s | 1115s |

Di dalam `difftest` `7844168` (Gerbang 6), oracle / Karat, semua `ok`:

- Self-check: 381/381 skenario (3809 PASS, 0 FAIL), property 200/200.
- Oracle vs Karat: 381 skenario, 374 bergerbang lulus, 0 gagal, 7 di atas gerbang; langkah 3867 PASS / 36 FAIL / 16 DEV.
  Semua FAIL ada di skenario di atas gerbang.
- Property 1000/1000.
- Segmen L7-04 11/11 LULUS (segmen baru sebelum `write/lifecycle/review_shadow_single_submit`); dbdiff penuh LULUS.
- Paralel: P1 50/50 / 50/50, P2 48/50 / 43/50, P3 16/50 / 7/50, P4 50/50 / 50/50.
- Roundtrip LULUS: 17 tabel berubah, `get_doc` 463 dokumen, `bench migrate` rc=0.
- Kenaikan waktu `difftest` (1140s vs 1061s) berasal dari 10 skenario baru dan langkah tambahan `list_dict`, terutama
  body ±9 MB `review_text_packet` dan query 17 MB `list_dict` langkah 19, yang dijalankan di self-check dan di oracle vs
  Karat.

Di dalam `difftest` ketiga run K31 untuk `774ece3`, semua `ok` (oracle / Karat):

- Oracle vs Karat 374 bergerbang lulus, 0 gagal, 7 di atas gerbang; segmen L7-04 11/11 dan dbdiff penuh LULUS.
- P1 50/50 / 50/50 dan P4 50/50 / 50/50 di ketiga run. P2 43/50 / 44/50, 50/50 / 42/50, 50/50 / 47/50. P3 14/50 /
  7/50, 11/50 / 7/50, 16/50 / 7/50.
- Roundtrip LULUS; `get_doc` 464, 462, dan 467 dokumen.
- Waktu `difftest` run 2 dan 3 (935–936s) lebih rendah dari run 1 (1133s) dengan kode dan suite yang sama. Penyebab
  selisihnya tidak diukur (host dipakai bersama layanan lain).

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
- **Sisa cakupan review L1 setelah gelombang 6** (K25, K28): 35 butir sisa gelombang 5 diperiksa dalam putaran 3 dan 4.
  Setelah putaran 4 masih ada 22 butir yang belum diperiksa: L1a 5, L1b 4, L1c 5, L1d 4, L1e 4 (rincian bagian 7).
  - Sebagian besar butuh request tulis ke oracle hidup atau server Karat (dilarang bagi agen review), sisanya kasus
    rekaan atau di luar jalur tulis M3. Tiga butir kini dicakup skenario S24 yang lulus di run Gerbang 6
    (`review_uuid_int_name`; `review_orjson_fallback`; `list_dict` langkah 15–20 bersama `review_text_packet`), dan dua
    butir kini fail-closed atau lewat jalur baru S24 (`sqlparse.strip_comments` D-4 S-META-09; `delete_items` lewat
    `json_loads_stdlib`), tetapi belum dibandingkan dengan oracle.
  - Putaran 1–4 menghasilkan 13, 11, 11, lalu 13 temuan nyata, jadi review L1 belum konvergen.
  - Putaran berikutnya di luar K28: bagian 12 butir 9.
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
- **Temuan gelombang 5 dan 6 tanpa skenario difftest**, karena fixture v3 tidak memuat kasusnya: L1a-21 (child
  ber-global search), L1b-03 (field data tanpa label), L1b-04 (`fetch_from` dari Single), L1d-21 (default `:<Single>`),
  L1e-02 (Single tanpa baris `name`); gelombang 6: L1c-31, L1c-41, L1c-43, L1c-44 (kondisi Document Naming Rule; DNR uji
  tidak boleh dibuat di oracle hidup) dan L1d-42 (induk dengan field Time dan child berdefault `:DocType`). Semuanya
  punya uji unit atau DB. Usul: fixture v4 (M4/M5) yang memuat kasus-kasus itu.
- **Jejak data skenario gelombang 5 di oracle hidup**:
  - Skenario naming baru (`review_series_instance_attrs`, `review_series_pattern_unicode`) meninggalkan kunci
    `tabSeries` baru berawalan `e2e-<uniq>`; sebagian bernilai 0 setelah `revert_series_if_last`.
  - `review_link_value_type` membuat KT Simple bernama tetap `kt simple` dan KT Tree `1-e2e-<uniq>-rlvt`, lalu
    menghapusnya di akhir. Bila run terputus di tengah, sisanya perlu dibersihkan. Sisa `1-…` juga membuat langkah
    `parent_kt_tree: true` (name = 1 numerik, tanpa `ORDER BY`) tidak deterministik terhadap oracle hidup.
  - Pemulihan menghapus semuanya.
- **G5-INT-2 ditutup (K29, S23)**: nama hash yang seluruhnya angka, atau tanpa angka di dalam teks, dulu tidak
  ditokenkan normalizer difftest (temuan integrasi Gerbang 5, bagian 7). Pola itu ikut menggagalkan dua dari empat run
  CI Gerbang 5 sebelum `d0b2e03`: `c6a2beb` (bersama `mask_restore`) dan `8e7d349`.
  - Penyebab lama: `normalize.rs:is_hash_like` mewajibkan huruf (`4818540434`, `desk/savedocs_errors`), dan
    `is_hash_like_embedded`/`paired_hashes` tidak memasangkan dua token tanpa angka (`gkmvcetbic` / `gkmcksvobd`,
    `write/validate/mandatory` langkah 8).
  - Perbaikan S23 (`4d50959`, `bccbed5`, `d3804eb`) mengikuti usul Gerbang 5: token tanpa huruf atau tanpa angka
    dikenali hanya dengan bukti struktur di kedua sisi, termasuk awalan waktu `_get_timestamp_prefix` yang cocok
    dengan jendela request yang diukur runner. Dua angka 10 digit tidak pernah dipasangkan, dan kata biasa tanpa bukti
    waktu tetap literal. Uji regresi kedua kegagalan, uji negatif, dan property test: bagian 7.
  - Gerbang 6 menjalankan ulang property test normalizer dengan 5 seed acak (semuanya lulus).
  - Bukti integrasi: CI penuh `7844168` (`20261211T003031Z`) LULUS, dua run suite `write/` identik, dan self-check
    `write/ --repeat 2` lulus.
  - Syarat penutupan K31: tiga run CI berturut-turut untuk commit dokumen Gerbang 6 lulus. **Terpenuhi**: `774ece3`
    `20261211T012120Z`, `20261211T014313Z`, `20261211T020147Z`, ketiganya LULUS (bagian 10, Adendum 6).
  - Batas yang diketahui dan diuji. Dua yang pertama tetap literal, jadi bisa memberi kegagalan palsu yang sangat
    jarang. Yang ketiga tersamarkan, jadi merupakan pelonggaran yang sangat kecil:
    - dua nama seluruhnya angka di posisi yang sama: ≈ 9e-8 per pasangan;
    - nama tanpa bukti komposisi yang pertama muncul di teks sesudah langkah pembuatannya;
    - dua kata biasa berawalan tiga huruf sama yang cocok dengan jendela kedua sisi: ≈ 2e-4 per langkah.

    Bukti waktu bergantung pada jam host yang sama; bila oracle kelak dipindah ke host lain dengan jam bergeser, aturan
    jatuh kembali ke perilaku lama.
- **Pemulihan dan pembersihan Gerbang 5**: pelanggaran counter `''` oleh S22 (12 -> 22, bagian 7) dipulihkan.
  - Setelah run berpemulihan atas `38fc557` dan sebelum commit dokumen pertama (`c6a2beb`), `restore_oracle` memberi:
    `kto-admin-4` "Owned admin 4", `ktt-shared-1` "Types shared 1", counter `''` 12, `KT-` 2, `KTS-` 7, `tabSeries` 4
    baris, ping 200.
  - Tidak ada dokumen `research-*` di 27 tabel yang diperiksa (tabel `tabKT*`, `tabSeries`, `tabDeleted Document`,
    `tabComment`, `tabVersion`, `tabToDo`, `tabNote`).
  - Pemulihan ulang setelah run CI akhir dan pembersihan (DB `karat_m3g5`/`_pristine`, `var/sites-karat_m3g5`, prefix
    Redis, user MariaDB `karat_m3%`) dilakukan sesudah commit Gerbang 5 dan dilaporkan ke orchestrator.
- **Sisa perbaikan gelombang 6 yang fail-closed D-4** (terdaftar, catatan S24):
  - L1a-31: key baris child yang menutupi method `Document` dijawab D-4 (S-HTTP-21 bagian b, M6), bukan TypeError
    seperti oracle, karena urutan panggilan method per baris belum direkam. Usul: rekam dengan
    `oracle/scripts/record_shadow.sh` berfilter per instance baris saat M6.
  - L1a-33/L1d-41: penerimaan nyata NaN/Infinity/1e400 (float non-finit sampai `cint`/`flt` dan ProgrammingError MySQL)
    dan surrogate tunggal belum dilakukan; masih D-4 S-DOC-20 (M7). Klien Python yang mengirim NaN (mis. dari pandas)
    menerima 501.
  - L1d-31: nesting `json.loads` 1025..52145 dijawab D-4, karena nilai sedalam itu belum aman diproses rekursif di
    pipeline Karat (stack).
  - L1c-41: `sqlparse.format` belum di-port (lexer dan tabel KEYWORDS untuk `keyword_case=lower`); field kondisi DNR
    berhuruf besar atau berkomentar dijawab D-4 S-META-09 (M5).
  - L1b-32/L1b-42: teks yang ditolak `datetime.fromisoformat` dijawab D-4 S-DOC-15, sedangkan oracle memberi 417 atau
    200 lewat `dateutil` (M5).
- **Sisa shadow key klien** (catatan S24):
  - `frappe.client.insert` dengan `docstatus=1` (submit saat insert) masih memakai urutan insert polos, jadi
    `before_submit`/`on_submit` belum ada di urutan; celah ini sudah ada sebelum gelombang 6.
  - Update after submit lewat REST PUT memakai urutan LoadedUpdate, sehingga nama method khusus UAS hanya diperkirakan.
  - Bentuk Single dibuktikan dari kode dan skenario reset `write/lifecycle/review_shadow_single_submit`, yang lulus
    terhadap oracle berpemulihan di run Gerbang 6.
- **Batas RecursionError email per jalur** (L1b-31): jalur `run_doc_method`, desk cancel, dan update after submit lewat
  REST memakai kedalaman acuan Save (974) dan belum diukur di oracle.
- **DEV-30**: rentang statement 1–32 GiB tidak diuji di oracle karena membebani host bersama. Batas paket juga
  diperkirakan dari teks SQL Karat, yang bisa berbeda beberapa byte dari pypika/mysqlclient.
- **Harness: body respons lebih dalam dari 128 tingkat**: runner difftest mem-parse body respons dengan serde_json
  (batas rekursi 128), jadi capture dari body yang lebih dalam gagal. `write/api/review_orjson_fallback` mengakalinya
  dengan list. Usul perbaikan harness di M4.
- **Skenario berat gelombang 6**: `write/validate/review_text_packet` mengirim body ±9 MB dua kali, dan
  `write/validate/list_dict` langkah 19 membuat oracle mengirim query 17 MB sehingga MariaDB memutus koneksi worker itu
  (1153/2006, 500 HTML, perilaku yang diuji). Keduanya deterministik di self-check `--repeat 2`, dua run suite, dan CI;
  waktu tahap `difftest` naik ±80 detik (bagian 10).
- **Jejak data gelombang 6 di oracle hidup**: run S23/S24 terhadap oracle hidup tanpa pemulihan menambah dokumen di
  DocType hash/Prompt (KT Simple, KT Validate dan barisnya, KT Ref Doc, KT Types, KT Public, KT Owned) beserta
  Version/Comment/Deleted Document. Seed, counter seri, sequence, Single, User Permission, dan DocType tidak tersentuh
  (diperiksa S23 dan S24, baca saja). `restore_oracle` Gerbang 6 menghapus semuanya.
- **Pemulihan dan pembersihan Gerbang 6**: pemulihan oracle setelah run CI terakhir dan pembersihan (DB `karat_m3g6` dan
  `_pristine`, DB/site/prefix Redis tahap S23/S24 yang tersisa, user MariaDB `karat_m3%`, serta user MariaDB lama
  `karat_m2*`/`karat_r*`/`karat_s*`/`karat_fx` yang tidak punya database bernama sama, K31) dilakukan sesudah commit ini
  dan dilaporkan ke orchestrator.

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
7. **Sisa cakupan review L1 gelombang 5** (K25, bagian 7 dan 11): **diputuskan orchestrator K28, dikerjakan gelombang
   6.** Opsi pertama dipilih: putaran ketiga atas 35 butir sisa sebelum M4, ditambah putaran keempat per sub-lensa.
   Hasilnya 24 temuan, semuanya diperbaiki S24 (bagian 7, subbagian "Gelombang 6"). Teks pertanyaan asal: masih ada 35
   butir daftar periksa yang belum diperiksa setelah dua putaran (L1a 8, L1b 7, L1c 7, L1d 7, L1e 6); pilihannya putaran
   ketiga sebelum M4, atau menerima hasil dua putaran dan memeriksa butir sisa di review M4.
8. **S-DOC-20 diperluas di gelombang 5** (literal integer di luar 64-bit di `json.loads` stdlib, `docstatus` Single dan
   nama autoincrement di luar i64): ikut keputusan pengecualian biaya di Gate 2 (pertanyaan 2). Bila diputuskan untuk
   di-port, dibutuhkan parser angka presisi tepat. Pilihannya fitur `arbitrary_precision` serde_json (perubahan
   dependency, lewat orchestrator dan `docs/deps.md`) atau parser sendiri. Mana yang Anda pilih?
9. **Sisa cakupan review L1 setelah putaran 4** (K28, bagian 7 dan 11): masih ada 22 butir daftar periksa yang belum
   diperiksa: L1a 5, L1b 4, L1c 5, L1d 4, L1e 4. Sebagian besar butuh request tulis ke oracle hidup atau ke server
   Karat, jadi tidak bisa diperiksa agen review baca-saja. Putaran 1–4 menghasilkan 13, 11, 11, lalu 13 temuan nyata,
   jadi review belum konvergen. Pilihannya:
   - putaran kelima sebelum M4, dijalankan agen yang boleh memakai oracle berpemulihan dan server Karat pribadi, supaya
     butir yang butuh request tulis bisa diperiksa;
   - menerima hasil empat putaran dan memasukkan 22 butir itu ke daftar periksa review M4.

   K28 hanya mengatur putaran 3 dan 4, jadi Gerbang 6 tidak memutuskan. Saran Gerbang 6 sebagai pilihan konservatif:
   opsi pertama. Tidak memblokir status M3, karena acceptance tetap lulus (K27, K31).

   **Diputuskan orchestrator K32 (Adendum 6)**: opsi kedua dengan pemilahan. Putaran kelima tidak dijalankan sebagai
   gelombang tersendiri. Ke-22 butir dibawa ke rencana M4 dan dipilah butir demi butir: butir di jalur M4, butir yang
   butuh fixture v4, dan butir yang butuh oracle berpemulihan masuk M4; butir masukan eksotis yang sudah fail-closed
   (D-4) atau tercatat sebagai deviasi masuk jalur hardening M7. Alasannya: temuan per putaran tidak turun karena daftar
   `unchecked` lahir dari perbaikan putaran sebelumnya, hampir semua temuan ada di kelas masukan yang tidak dikirim
   Desk, dan sebagian besar butir terhalang lingkungan review baca-saja, bukan oleh kurangnya putaran. Data konvergensi
   masuk laporan Gate 2.
