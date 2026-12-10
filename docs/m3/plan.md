# M3: rencana implementasi

Draft rencana untuk SPEC "M3: tulis lengkap", disusun 8 Des 2026 dari enam catatan riset `docs/m3/*.md` dan kritik
[gaps.md](gaps.md). Status: **diterima** 8 Des 2026 (bagian 1, default orchestrator), keputusan bagian 1 **final**
8 Des 2026 atas delegasi user ("yang M3 pilihkan yang terbaik"; `docs/m3/decisions.md` bagian "Catatan keputusan
8 Desember 2026"). Tahap S1 menyalin bagian 2 yang diterima ke `docs/m3/decisions.md` (format `docs/m2/decisions.md`)
dan menulis `docs/m3/interfaces.md`. Sejak saat itu dokumen ini menjadi acuan urutan kerja dan kepemilikan file.
Strategi controller ada di [ADR 0004](../adr/0004-strategi-controller.md) (diterima, opsi D varian D+). Tindak lanjut
keputusan final yang belum dikerjakan: [handoff-keputusan.md](handoff-keputusan.md).

Acceptance M3 yang dikejar (SPEC dan tugas orchestrator):

1. Suite `scenarios/write/` lulus 100%: respons sama **dan** selisih isi database kosong setelah normalisasi
   (definisi M3-D13).
2. Jalur error lulus: mandatory, Link tidak valid, duplikat, konflik `modified`, transisi `docstatus` ilegal,
   permission ditolak (peta bagian 5.2).
3. 50 insert paralel ke `KT Series` tanpa nama ganda (varian P1, M3-D13).
4. Uji bolak-balik: DB hasil Karat lolos `bench migrate` di oracle tanpa perubahan skema, dan dokumennya terbaca
   `frappe.get_doc`.
5. Tidak ada baris `docs/stubs.md` yang kolom "Dihapus di"-nya masih memuat M3. Sekarang ada 13 baris; caranya
   ditentukan U2. Sejak U2 final, butir ini dibaca sebagai empat cek (bagian 4).
6. Prasyarat Gate 1 keputusan 4: ADR strategi controller diterima sebelum kode M3 (U3).
7. DoD CLAUDE.md: `scripts/ci.sh full` lulus untuk HEAD lokal (push tetap ditunda, gate1 bagian 12), dan `docs/`
   mutakhir.

## 0. Ringkasan

- **16 tahap dalam 5 gelombang.**
  - Gelombang 1 (fondasi): kontrak dan refactor lifecycle, fixture v3, harness tulis, sanitasi HTML.
  - Gelombang 2 (inti dokumen, paralel): lifecycle dan dispatcher, penamaan, child table, permission tulis,
    validasi data, harness dbdiff.
  - Gelombang 3: Version, hapus dan cek link, API REST tulis, `frappe.client` tulis.
  - Gelombang 4: pengisian suite, uji paralel, dan bolak-balik.
  - Gelombang 5: penutupan.
- **Jalur kritis**: S1 → S6 → S12 → S13/S14 → S15 → S16. S6 (lifecycle) harus selesai lebih dulu, karena hampir
  semua tahap lain memanggil titik di dalamnya.
- **Perkiraan ukuran**: ±17–20 ribu baris produksi (termasuk ±1,1 ribu baris allowlist hasil pembangkitan), ±10–11
  ribu baris uji, dan ±75–85 file skenario `write/` (bagian 7). Dengan laju M2 (±19,6 ribu baris dalam ±1,8 H jam
  dinding), kodenya ±1,7 H. Ditambah jendela fixture, run CI yang lebih panjang, dan investigasi paritas byte,
  totalnya **±2,2–2,8 H**. Angka ini di batas bawah revisi laporan M2 (2,5–3 H). Perkiraan di catatan riset tidak
  bisa dijumlahkan langsung karena satuannya campuran (gaps.md C5).
- **Bentuk rencana ditentukan tiga keputusan user**:
  - U1 fixture v3: tanpa itu, sebagian FR-DOC-5/7/9/11 hanya teruji unit/DB.
  - U2 pemecahan stub: tanpa itu, acceptance butir 5 menarik pekerjaan M4–M7.
  - U3 ADR 0004: prasyarat Gate 1.

## 1. Keputusan yang ditunggu dari user

**Diputuskan 8 Des 2026, final.** Semula orchestrator memakai semua kolom "Usulan" sebagai default atas arahan user
("lanjutkan development", "yang penting selesai dulu developmentnya"). Pada hari yang sama user mendelegasikan semua
keputusan terbuka M3 ("yang M3 pilihkan yang terbaik"); setelah panel juri independen (9 evaluasi dan 1 sintesis)
keputusannya final: U1 setuju (fixture v3, selesai di S2); U2 setuju dengan transparansi (pemecahan stub bagian 4
dengan himpunan ID penerus tertutup, tabel ketertelusuran per klausa, label jujur penundaan tepi FR M3, S-DESK-01 ke
M4, S-AUTH-09 ke M6); U3 ADR 0004 opsi D diterima final, varian D+; U4 setuju dengan pengerasan (E-14, DEV-21 jalur
enkripsi); U5 deviasi DEV-25 diperluas (`__Auth` baris child asing, `move_row` konvergen, uji induk submitted); U6
ADR 0003 B+ (errata E-15, aturan untuk semua baris). Rincian dan alasan: `docs/m3/decisions.md` bagian "Catatan
keputusan 8 Desember 2026". Kolom "Usulan" di tabel adalah usulan awal; bunyi final U2, U3, dan U6 ditandai di
selnya. Status dokumen ini: **diterima**; S1 menyalin bagian 2 ke `docs/m3/decisions.md`. Sisa lingkungan riset
(bagian 8): DB dan `var/sites-*` pribadi lama sudah dihapus orchestrator; container `m3suite-eph-oracle` dan
`m3suite-rt-redis` menunggu `docker stop` oleh user (izin docker sesi orchestrator menolak), keduanya `--rm` dan tidak
dipakai tahap mana pun.

Butir ini mengubah oracle, menjadwal ulang registri yang dikunci acceptance, atau menyentuh keputusan keamanan. Agen
tidak boleh memutuskannya sendiri. Pola M2: orchestrator boleh memakai kolom "Usulan" sebagai default atas arahan
"lanjutkan", dan user dapat mengubahnya kapan saja.

| # | Pertanyaan | Usulan | Bila ditolak |
| --- | --- | --- | --- |
| U1 | **Fixture v3**: DocType uji tambahan di `karat_fixtures` (isi M3-D16), DocShare `write` untuk `user_limited`, satu Document Naming Rule, dan satu default global. Butuh satu jendela eksklusif oracle ±45 menit (rebuild image, `bench migrate`, snapshot v3, rekam ulang boot, pembangkitan ulang `read/meta/getdoctype_all_*`) | Setuju, di gelombang 1 (S2) | Rencana B: tidak ada perubahan oracle. Skenario yang butuh v3 ditulis dengan milestone M4/M5 (dilaporkan di luar gerbang). Cakupan FR-DOC-5 (`fetch_from`, default dinamis), FR-DOC-7 (autoincrement, UUID, DNR, `format:{field}`), FR-DOC-9 (format Datetime/Time/Duration/Currency ber-`options`), FR-DOC-11 (cancel ditahan link, pesan "disable"), share write, dan restore mask hanya lewat unit/DB test dan corpus golden konsol oracle |
| U2 | **Penjadwalan ulang stub M3.** 12 baris dihapus di M3. Bagian sisanya pindah ke 11 ID baru ber-milestone M4–M7 sesuai tempat FR-nya di SPEC (bagian 4). S-AUTH-09 (Notification saat login) tidak punya bagian M3, jadi ditulis ulang ke M6 seperti S-HTTP-13 di M2. Acceptance butir 5 dibaca "tidak ada baris ber-'Dihapus di' M3" | Setuju. **Final (8 Des)**: setuju dengan transparansi. Himpunan ID penerus tertutup (bagian 4), butir 5 dibaca sebagai empat cek (bagian 4), S-DOC-13/15/20 dan `as_csv` berlabel penundaan tepi FR M3, S-DESK-01 ke M4 | Seluruh isi 13 baris dikerjakan di M3: controller File (M4), Comment penuh dan `add_comment` (M5), Notification + Email Queue (M6), `rename` (M7), virtual (M7), Phone (metadata libphonenumber), dan Code Python (parser CPython). Perkiraan +2–4 H, dan bertentangan dengan jadwal SPEC "Controller inti yang di-port" |
| U3 | **[ADR 0004](../adr/0004-strategi-controller.md)** strategi port controller Python (Gate 1 keputusan 4) | Terima opsi D (registri Rust, port per kebutuhan, fail-closed per event, promosi eksplisit). **Final (8 Des)**: opsi D diterima (D+), ditambah empat pengaman aditif ADR 0004 bagian "Varian D+" (`Internal` dengan controller sempit, manifest `init`/`class_attrs`/`properties`/`fingerprints`, tripwire `override_doctype_class`/`extend_doctype_class`, kriteria promosi diperketat). E hanya daftar kandidat | M3 tidak dimulai sampai ada strategi lain (Gate 1 keputusan 4 menjadikannya prasyarat) |
| U4 | **Enkripsi Password di M3** (`_save_passwords`: Fernet ke `__Auth`, kolom diganti `*`). Ini bagian enkripsi FR-AUTH-6 (SPEC: M5), tetapi berjalan di `_validate` setiap simpan | Setuju. Dekripsi sudah nyata sejak M2 (`karat-auth/src/crypto.rs`), dan enkripsinya ±80 baris | Field Password terisi dijawab D-4 dengan stub baru (M5). KT Types dan DocType inti ber-Password tidak bisa disimpan di M3. Skenario `validate/password` ber-milestone M5 |
| U5 | **Bug upstream yang menyentuh keamanan**: baris child milik induk lain dipindah ke induk yang disimpan, karena `UPDATE … WHERE name` (naming.md 2.14) | Deviasi DEV-25: UPDATE baris child juga memfilter `parent`, `parenttype`, dan `parentfield`. Baris asing tidak dipindah; ia "hilang diam-diam" seperti baris ber-name tak dikenal di upstream. Skenario `write/child/move_row` ber-`deviation: DEV-25` | Tiru apa adanya (aturan bug terlihat di CLAUDE.md), dan catat risikonya di laporan M3 |
| U6 | **[ADR 0003](../adr/0003-stub-m1-melewati-m4.md)** (stub M1 yang melewati M4). Prasyarat yang disebut laporan M2 pertanyaan 2 | Opsi B (ubah bunyi acceptance M4). **Final (8 Des): B+ (E-15)**. Aturan acceptance M4 berlaku untuk semua baris registri apa pun asalnya, tanpa daftar silsilah, dengan empat syarat ADR 0003 bagian "Keputusan": bagian ≤ M4 hilang; setiap baris tersisa menyebut jangkar SPEC `path:baris` atau menjadi pengecualian biaya bernama (S-DOC-13, S-DOC-15, S-DOC-20; diputuskan user di Gate 2); setiap baris diberi kelas guard; E2E `user_limited` dan difftest `desk/` nol 5xx dan nol log `Karat M1:`. Pemecahan stub tidak menjadi jalan pintas karena syarat jangkar juga berlaku untuk baris penerus. SPEC.md tidak diubah agen; E-15 berstatus "menunggu keputusan user" | Opsi A: baris ber-milestone M5–M7 di bagian 4 harus maju ke M4, dan perkiraan M4 naik |

Temuan review M2 sedang diperbaiki agen lain (saat draft ini ditulis, HEAD `c3af727` sudah memuat sebagian, termasuk
stub baru S-QUERY-09). Semua perubahannya harus di-commit sebelum gelombang 1 (bagian 8).

## 2. Usulan keputusan M3

Format mengikuti `docs/m2/decisions.md`. Keputusan M1 D-2..D-14 dan M2-D1..M2-D20 tetap berlaku kecuali diubah di
sini. M2-D21 (kerja paralel) diganti M3-D18.

| ID | Keputusan |
| --- | --- |
| M3-D1 | **Kontrak.** S1 menulis `docs/m3/decisions.md` dan `docs/m3/interfaces.md` (signature semua antarmuka baru: antrean after-commit, `Event`, `DocController`, `ControllerRegistry`, `DocFlags`, `Action`, fungsi lintas tahap di `karat-doc`). Tahap lain tidak mengubah signature tanpa orchestrator |
| M3-D2 | **Controller Python: ADR 0004 opsi D** (U3 diterima final 8 Des 2026, varian D+: pengaman aditif `internal_with`, `DocFlags::internal_use`, kunci manifest `init`/`class_attrs`/`properties`/`fingerprints`, tripwire override; bunyi lengkap di `docs/m3/decisions.md`). Trait `DocController` dan `ControllerRegistry` ada di `karat-doc`. Status per DocType: `Plain`, `Ported`, `Internal(&[Use])`, `Unported`. Manifest hook controller inti dibangkitkan dari source v16.63.1. `Unported` dijawab D-4 hanya untuk event yang hook-nya tidak kosong, tetapi jalur simpan, submit, cancel, dan hapus `Unported` tetap D-4 di M3. Promosi status hanya eksplisit, lewat skenario. M3 tidak mem-port controller inti baru. Pemakaian `Internal`: Version (`save_version`), Deleted Document (`db_insert`), Comment (feed `Deleted`), Activity Log (sudah) |
| M3-D3 | **Dispatcher `run_method`** (`document.py:run_method` 1562–1583, `hook` 1937–1985). Urutannya: `shadow::reach`, status registri, controller, `doc_events[doctype][ev]`, `doc_events["*"][ev]`. Nilai kembali dikomposisi seperti `add_to_return_value`. Path `doc_events` dipetakan ke fungsi Rust terdaftar; path tanpa implementasi dijawab D-4 (pola `perm_hooks`). Handler `*` bawaan frappe berupa tabel no-op bersyarat: setiap baris menyebut `path:baris` upstream dan syarat pagar yang membuatnya no-op. `run_notifications`, `run_webhooks`, Server Script, dan automations tetap di bawah pagar S-DOC-08 (`GUARD_SQL`). Pagar Attach dipersempit ke syarat upstream `attach_files_to_document` (`file/utils.py` 339–): field Attach/Attach Image yang `has_value_changed` dan bernilai `/files…`, `/private/files…`, `http://…`, `https://…` dijawab D-4 (S-DOC-17); field kosong atau tidak berubah lolos. Urutan diuji terhadap rekaman `hook_order.oracle.txt` |
| M3-D4 | **Antrean after-commit** (gaps G7). Antrean hidup di `karat_core::Tx` sebagai `AfterCommit { Realtime, Job, Invalidate }` dan `AfterRollback`, tanpa mengubah signature `commit_and_chain`/`rollback_and_chain` yang sudah dipakai `karat-auth` dan `karat-desk`. `commit_and_chain()` memindahkan antrean tertunda ke daftar "siap"; `rollback_and_chain()` hanya membuang yang tertunda. Akibatnya commit dan rollback di tengah handler (`delete_bulk`, CSRF `/desk`, login) otomatis benar: job item yang sudah commit tetap jalan, job item yang di-rollback hilang. Pipeline menjalankan daftar siap (`Invalidate`, `Job`) setelah commit atau rollback akhir. Upstream menjalankannya tepat di setiap commit; isi DB akhirnya sama. `Job` jalan sinkron di transaksi baru **sebelum respons dikirim** (DEV-29). Job yang gagal hanya dicatat log dan tidak mengubah respons, sama dengan job RQ yang gagal di worker upstream. `Realtime` dibuang sampai M4 (S-DOC-09). GET/QUERY yang menjalankan method tulis (`run_method=submit`) di-rollback, jadi antreannya dibuang |
| M3-D5 | **Konkurensi seri (FR-DOC-8).** Transaksi request **tidak boleh** melakukan consistent read sebelum `getseries` untuk data yang upstream ambil dari cache: manifest hooks/`installed_apps`, `GUARD_SQL`, defaults, roles, user permissions, peta Document Naming Rule, `masked_fields`, dan meta. Data itu dibaca lewat cache ber-epoch (M3-D14); miss-nya dibaca lewat koneksi lepas autocommit (`karat_db::detached`, di luar `Tx`). Isolation level tidak diubah (`READ COMMITTED` akan mengubah visibilitas). Jalur token tetap membaca `tabUser` di transaksi seperti upstream (`validate_api_key_secret`), sehingga pola 1020-nya sama dengan oracle. Uji DB (S7) memastikan statement pertama insert KT Series oleh Administrator bersesi adalah `SELECT current FROM tabSeries … FOR UPDATE` |
| M3-D6 | **`docstatus` dan transisi.** `DocStatus(value or 0)` memakai semantik `int()` Python (`"abc"`/`"1.0"` → 500 `ValueError`; spasi, tanda, dan `_` diterima; float dipotong; bool → 0/1). Tabel transisi lifecycle.md 2.11. `('Invalid docstatus', N)` dan `('Only draft documents can be discarded', N)` berupa repr tuple tanpa `_server_messages`; `DocstatusTransitionError` dan "Cannot edit cancelled document" dilempar tanpa msgprint. Izin transisi dicek dua kali (nilai baru, lalu dokumen lama). DocType non-submittable dengan `docstatus=1` diterima sebagai submit bila user punya izin submit (bug terlihat, ditiru) |
| M3-D7 | **Child table.** `idx` klien disimpan apa adanya; baris tanpa `idx` mendapat `len(table)`; hanya `remove()`/`append(position)` yang menomori ulang (errata E-11). Baris baru mendapat `__unsaved: 1` di respons dan Version `added`, `creation` induk, serta `owner`/`creation` klien dipertahankan. Bug yang terlihat ditiru: baris ber-name tak dikenal hilang tetapi muncul di respons/Version, dict parsial mengosongkan kolom lain, `idx` ganda. Satu pengecualian (U5 final): baris induk lain tidak dipindah, dan `_save_passwords` baris child tidak menyentuh `__Auth` baris itu (DEV-25) |
| M3-D8 | **Sanitasi HTML.** Modul `karat_core::html` di atas `ammonia = "=4.1.9"` (rencana awal =4.1.4 seperti nh3 0.3.7 oracle; dinaikkan karena advisory RUSTSEC, DEV-27 dan [ADR 0005](../adr/0005-ammonia-advisory.md) diterima (B)), dengan `html5ever 0.39.0` dipatok di `Cargo.lock` (versi di nh3 0.3.7 oracle, validation.md 0.2). Allowlist dibangkitkan dari oracle dan diuji jumlahnya (168/161/142/728/26). Corpus golden ±200 masukan untuk `sanitize_html`, `clean_html`, dan `clean_email_html`. `is_json_py` meniru `json.loads` Python (`NaN`, `Infinity`, bilangan besar, batas rekursi). Teksnya Tier A ADR 0002 (wajib identik). Versi naik bila ada advisory baru atau nh3 di image oracle berubah (ADR 0005); saat nh3 oracle ≥ 0.3.8 pindah ke `=4.2.5` + html5ever 0.40.1 + cssparser 0.38.0 (transitif sesuai SBOM nh3 0.3.8) dengan url tetap ≥ 2.5.9 (RUSTSEC-2026-0592; SBOM nh3 0.3.8 memuat url 2.5.8), lalu DEV-27 menyempit ke kelas url (`^` menjadi `%5E` di `url()` CSS) dan baru ditutup penuh bila SBOM nh3 oracle memuat url ≥ 2.5.9 |
| M3-D9 | **Error DB jalur tulis.** Pelanggaran PK → `DuplicateEntryError` 409: msgprint "Duplicate Name" merah tanpa `raise_exception`, dan `exception` repr tuple `('<dt>', '<name>', IntegrityError(1062, "<pesan MariaDB>"))`. Unique lain → `UniqueValidationError` 417 ("`<label>` must be unique" dari `SHOW INDEX`). Update data terlalu panjang → "Value Too Long" 417; insert → `MySQLdb.DataError` 1406 500. Pesan MariaDB yang memuat nama DB (1146, 1292, 4025) tetap Tier A dan disamarkan harness (`<DB>`). Repr memakai `karat_core::pyrepr` |
| M3-D10 | **Respons dari dokumen di memori** (writeapi jebakan 15). Tidak ada baca ulang DB untuk membangun respons. `as_dict(no_nulls=True)` untuk v1 `data` dan objek `Document` di `docs`; `as_dict()` dengan null untuk v2 dan `frappe.client` |
| M3-D11 | **HTTP tulis.** Body mentah disimpan di `ctx.ext` (`RequestBody(Bytes)`, tanpa salinan) untuk `get_request_form_data` v1. Flag baru `MethodSpec::unchecked` meniru `handler.py:execute_cmd` 85 (`if method != run_doc_method`), lalu `run_doc_method` didaftarkan lewat `reg.alias`. Ini memperbaiki divergensi 403 M2 (gaps G5) dengan skenario regresi. Status 202 lewat `ctx.http_status_code`. `rename_doc`, `attach_file`, dan `frappe.share.add` tetap D-4 lewat S-HTTP-02; method `Document` `rename`/`add_comment` lewat S-HTTP-21 |
| M3-D12 | **Format suite `write/`.** Satu skenario per file di `scenarios/write/<area>/` (bagian 5), `milestone: M3`. Nama dan judul `e2e-${uniq}-…` berlaku untuk semua DocType KT; kunci seri `E2E-${uniq}-.####`; nama otomatis ditangkap dengan `capture`. `db_check` selalu difilter nama/judul tangkapan; dbdiff skenario `auto`; `settle` ≤ 5.000 ms setelah hapus; `volatile` untuk nama seri di self-check. Perilaku counter bersama (seri bawaan, counter `''`, revert seri terakhir), KT Single, hapus Single, dan `user_perm` dengan `is_default` memakai `isolation: reset`: dijalankan hanya di run berpemulihan, dan `TIDAK-DIJALANKAN` di self-check oracle hidup. Skenario tidak membuat User Permission, tidak menghapus Single, dan tidak menyentuh seed di oracle hidup |
| M3-D13 | **Definisi acceptance.** Butir 1: setiap skenario `write/**` lulus `expect_same`, `db_check`, **dbdiff skenario** (checksum awal/akhir per sisi, himpunan tabel berubah sama, isi sama setelah normalisasi, pengecualian hanya lewat `scenarios/write/dbdiff.yaml` yang merujuk DEV atau keputusan), dan **dbdiff penuh** setelah suite. Butir 3: P1 (sesi Administrator, `KT-.####`, 50 request serentak) terhadap oracle dan Karat; lulus bila 50/50 2xx, tanpa nama ganda, tanpa celah, `current` = awal + 50. P2 (kunci baru), P3 (token), dan P4 (sesi `user_limited` ke KT Submittable) dicatat tanpa gerbang. Butir 4: `scripts/roundtrip.sh` (container sementara dari image oracle, Redis sementara, `bench migrate`, diff skema `information_schema`, `get_doc` setiap dokumen DocType yang berubah) di `make ci-full` untuk setiap push sejak gerbang M3 (±1,5 menit). Isi data setelah migrate tidak dibandingkan |
| M3-D14 | **Cache sisi tulis (lanjutan M2-D4).** Roles, user permissions, defaults, `masked_fields`, `document_naming_rule_map::<dt>`, dan hasil `GUARD_SQL` per DocType disimpan di `SiteCache` (L1 + Redis Karat) dengan jenis `Invalidation` baru. Invalidasi terjadi saat Karat menulis DocType sumbernya (di M3 semuanya D-4 kecuali lewat SQL internal), lewat `PUBLISH All` dari harness, dan saat restore. Single: `singles::invalidate` saat ditulis dan `clear_cache` lewat antrean after-commit |
| M3-D15 | **Stub, deviasi, errata.** Alokasi stub di bagian 4, alokasi DEV di bagian 6. Errata E-11 (FR-DOC-6 `idx`), E-12 (bolak-balik "tiap malam" → per push CI lokal), E-13 (FR-DOC-4: dokumen baru memakai template default, field ber-mask selalu dari DB), dan E-14 (enkripsi Password FR-AUTH-6 sebagian di M3) dicatat di `docs/spec-errata.md` (S16). SPEC.md tidak diubah |
| M3-D16 | **Fixture v3** (U1): satu revisi `karat_fixtures`, prosedur 10 langkah `docs/m2/infra.md` 5.3, semua controller `pass`, seed lama tidak disentuh. Isinya: (a) `KT Validate` (submittable, `track_changes=1`, autoname `hash`) + child `KT Validate Row`. Field-nya: `fetch_from`/`fetch_if_empty` dari KT Simple (termasuk sumber Text Editor ke Data); default `Today`, `now`, `Now`, `__user`, `:KT Simple`; Select tanpa default; `set_only_once`; `non_negative`; `precision`; `ignore_xss_filter`; Data opsi Email/Name/Phone/URL/IBAN; Datetime, Time, Duration; Currency ber-`options`; Markdown Editor; Table MultiSelect; Int `length 12`; field `allow_on_submit` di induk dan child; satu field permlevel 1 yang bisa ditulis KT User; satu field permlevel 2 tanpa DocPerm KT User; satu field `mask=1` yang bisa ditulis KT User tanpa hak `mask`; Link ke DocType ber-`show_title_field_in_link` (`KT Titled`). (b) `KT Ref Doc` (submittable) dengan Link dan child Link ke KT Submittable, plus Link ke `KT Disable` (field `disabled`). (c) Penamaan: `KT AutoInc` (autoincrement), `KT UUID` (UUID), `KT Format` (`format:` ber-`{field}` dan `{YYYY}`), `KT Rule` (hash) + satu Document Naming Rule. (d) `kto-admin-4` (KT Owned milik Administrator) dan `ktt-shared-1` (KT Types dengan `masked_note`/`hidden_amount` terisi), keduanya dengan DocShare `write` ke `user_limited`. (e) DefaultValue global `kt_simple` |
| M3-D17 | **Password dan nilai acak.** `_save_passwords` memakai `karat_auth::crypto::fernet_encrypt` baru (IV dari `getrandom`, waktu dari `ctx`). SQL upsert/delete `__Auth` persis validation.md 2.7. DEV-2 diperluas: token Fernet di `__Auth` dan nilai `uuid7` berbeda per sisi. Harness mendekripsi kolom `__Auth.password` dengan `encryption_key` bersama |
| M3-D18 | **Kerja paralel.** Port dev `182NN` dan DB pribadi `karat_m3sNN` (NN = nomor tahap dua digit). Commit hanya lewat `scripts/commit-own.sh` (bagian 8). Kepemilikan file mengikuti bagian 3, disalin S1 ke `docs/m3/owners.tsv` yang dibaca skrip commit |
| M3-D19 | **Pergantian tahun.** Skenario bergerbang tidak menulis angka tahun dan tidak mengandalkan kunci `KT-SER-<tahun>-`. Yang dipakai `naming_series: "KT-.####"` atau nama tangkapan. Skenario seri default hanya berjalan di `isolation: reset` |
| M3-D20 | **Di luar M3, tetap D-4 dengan baris stub**: `rename` (M7), `attach_file` dan lampiran (M4), `add_comment` dan `frappe.share.add` (M5), `queue_in_background` (M5), `follow_created_documents` (M5), `delete_items` > 10 (M4, S-DESK-01; U2 final 8 Des 2026: upstream hanya `frappe.enqueue(delete_bulk)` di `desk/reportview.py:812-814`, bisa dibuat dengan runner M3-D4), Notification/Webhook/Server Script/Workflow/otomasi (S-DOC-08, M5/M6), dan pengiriman realtime (S-DOC-09, M4) |

## 3. Tahap

### 3.1 Ringkasan

Ukuran: **S** < 500 baris produksi, **M** 500–1.500, **L** 1.500–2.500, **XL** > 2.500 (uji dan YAML tidak dihitung).

| ID | Judul | Gelombang | Ukuran | Bergantung pada | Paralel dengan |
| --- | --- | --- | --- | --- | --- |
| S1 | Kontrak M3, refactor lifecycle tanpa perubahan perilaku, antrean after-commit, alat commit | 1 | M | keputusan bagian 1–2 | S2, S3, S5 |
| S2 | Fixture v3 dan snapshot v3 (jendela eksklusif oracle) | 1 | M | U1 | S1, S3, S5 |
| S3 | Harness I: normalisasi, urutan dump, `settle`, `${uniq}`, `volatile`, Fernet | 1 | M | — | S1, S2, S5 |
| S4 | Harness II: dbdiff, `isolation: reset`, uji paralel, bolak-balik, tahap CI | 2 | L | S3 | S6–S10 |
| S5 | Sanitasi HTML (ammonia) dan repr Python | 1 | L | — | S1, S2, S3 |
| S6 | Lifecycle inti, dispatcher, transisi, Single, pagar | 2 | XL | S1 | S4, S7–S10 |
| S7 | Penamaan, `db.rs` (error tulis), konkurensi seri | 2 | L | S1, S5 (repr) | S4, S6, S8–S10 |
| S8 | Child table | 2 | M | S1 | S4, S6, S7, S9, S10 |
| S9 | Permission tulis, default dokumen baru, Link dan `fetch_from`, cache sisi tulis | 2 | L | S1, S5 (`strip_html`) | S4, S6–S8, S10 |
| S10 | Validasi data, sanitasi konten, Password, koersi | 2–3 | L | S1, S5 | S4, S6–S9, S11–S14 |
| S11 | Version (FR-DOC-9) | 3 | M | S6, S8 | S10, S12–S14 |
| S12 | Hapus dan cek link (FR-DOC-11), Deleted Document, feed, job after-commit | 3 | L | S1, S5, S6, S7 | S10, S11, S13, S14 |
| S13 | REST tulis v1/v2, method dokumen, `run_doc_method` | 3 | L | S5, S6, S8, S9 (+ S12 untuk DELETE) | S10–S12, S14 |
| S14 | `frappe.client` tulis, aksi `savedocs`, Desk `cancel`/`discard`, `delete_items` | 3 | L | S6, S8, S9 (+ S12 untuk `delete`) | S10–S13 |
| S15 | Suite `write/`, uji paralel, bolak-balik, gerbang M3 | 4 | S | S4, S6–S14 | — |
| S16 | Integrasi dan penutupan M3 | 5 | S | S15 | — |

Kebutuhan agen per gelombang:

- **Gelombang 1: 4 agen.** S2 memakai oracle secara eksklusif. Selama jendela itu S1, S3, dan S5 hanya bekerja
  dengan unit test. Corpus golden S5 dan self-check S3 dijalankan setelah jendela ditutup.
- **Gelombang 2: 5–6 agen.** S10 mulai di gelombang 2 bila S5 selesai di gelombang 1.
- **Gelombang 3: 4–5 agen.** S13 mengerjakan create/update/method dokumen dulu, lalu DELETE setelah API
  `karat_doc::delete` dari S12 ada.
- **Gelombang 4–5: 1 agen.**

### 3.2 Rincian tahap

Setiap tahap mengikuti alur CLAUDE.md:

1. Skenario ditulis dulu. Skenario harus lulus self-check oracle dan gagal di Karat.
2. Lalu kode, lalu unit test.
3. Tahap berakhir dengan syarat berikut:
   - `make check` dan `cargo deny check` hijau;
   - skenario miliknya hijau oracle vs Karat dengan DB pribadi (`DIFFTEST_RESTORE=karat` atau `--karat-url` ke port
     tahap), termasuk dbdiff skenario setelah S4 ada;
   - baris stub dan DEV miliknya diperbarui;
   - commit per FR lewat `scripts/commit-own.sh`, menyebut ID FR dan `path:fungsi` upstream.

"Pemilik" berarti hanya tahap itu yang mengedit path tersebut selama gelombangnya. Tahap lain yang perlu perubahan di
sana meminta lewat orchestrator, kecuali baris registrasi dan baris `mod` (bagian 8).

#### S1 Kontrak M3, refactor lifecycle, antrean after-commit, alat commit (M)

- **Kontrak.** Tulis `docs/m3/decisions.md` (bagian 2 yang diterima) dan `docs/m3/interfaces.md`, yaitu signature
  untuk:
  - `Event`, `DocController`, `Status`, `ControllerRegistry`, `Use` (tambah `Submit`, `Cancel`, `Delete`);
  - `DocFlags`, `Action`;
  - fungsi lintas tahap: `child::*` (S8), `perm_write::*` (S9), `links::*` (S9), `validate::run_validate` (S10),
    `naming::*` (S7), `delete::*` (S12), `backlinks::check_no_back_links_exist` (S12), `version::*` (S11),
    `single::update_single` (S6).
- **Refactor tanpa perubahan perilaku** `karat-doc`:
  - pecah `save.rs` menjadi `lifecycle.rs` (orkestrasi insert/save) dan `links.rs` (`validate_links` apa adanya);
  - tambah field `DocState` (`flags: DocFlags`, `action: Option<Action>`).

  Setiap titik panggil yang nanti diisi tahap lain diberi komentar penanda sesuai pemiliknya. Skenario
  `desk/savedocs*` dan `read/**` tetap hijau.
- **Antrean after-commit** (M3-D4), implementasi penuh:
  - `karat-core/src/after_commit.rs`;
  - antrean tertunda dan daftar siap di `Tx`, tanpa mengubah signature `commit_and_chain`/`rollback_and_chain`;
  - `karat-http/src/after_commit.rs` menjalankan `Invalidate`/`Job` (dibangun dari `ctx`, transaksi baru) dan
    membuang `Realtime`;
  - satu panggilan di `pipeline.rs:sync_database`;
  - uji: flush saat commit di tengah handler, buang saat rollback, GET di-rollback.
- **Body mentah**: `RequestBody(Bytes)` di `ctx.ext` (disimpan `pipeline.rs:run`).
- **Perekam statement `Tx`** untuk uji (dinyalakan per transaksi, tanpa biaya bila mati), dipakai S7.
- **`karat_db::detached`**: query konfigurasi lewat koneksi pool autocommit (M3-D5).
- **Alat commit dan kepemilikan**: `scripts/commit-own.sh` dan `docs/m3/owners.tsv` (bagian 8).
- **Pemilik**:
  - `docs/m3/{decisions.md,interfaces.md,owners.tsv}`, `scripts/commit-own.sh`;
  - `crates/karat-core/src/{after_commit.rs,ctx.rs,tx.rs,lib.rs}`;
  - `crates/karat-db/src/{detached.rs,lib.rs}`;
  - `crates/karat-doc/src/{lib.rs,save.rs,lifecycle.rs,links.rs,controller.rs}` (hanya tipe);
  - `crates/karat-http/src/{after_commit.rs,pipeline.rs,lib.rs}` (hanya hunk `RequestBody` dan panggilan
    after-commit);
  - `docs/adr/0004-strategi-controller.md` (status setelah U3).
- **Port/DB**: 18201, `karat_m3s01`. FR: infrastruktur FR-DOC-1/2, FR-API.

#### S2 Fixture v3 dan snapshot v3 (M, jendela eksklusif oracle)

- Hanya setelah U1. Isinya sesuai M3-D16.
- Prosedur `docs/m2/infra.md` 5.3 langkah 1–10:
  1. commit fixture;
  2. `restore_oracle`;
  3. `make oracle-up` (lapis fixture);
  4. `bench migrate`;
  5. `fixtures/verify-v3.sql`;
  6. `FORCE=1 scripts/snapshot.sh`;
  7. `scripts/record-boot.sh` (sha guard S-BOOT-01 berubah karena `tabDocType` bertambah), dan
     `record-page-desktop.sh` bila perlu;
  8. `karat-difftest gen` (DocType baru menambah file `read/meta/getdoctype_all_*`);
  9. `FORCE=1 scripts/karat-env.sh`;
  10. `scripts/ci.sh full`, lalu satu commit.
- Seed idempoten (patch `seed_v3`), `creation` unik per baris, nama di luar pola seed lama.
- Orchestrator mengumumkan awal dan akhir jendela. Setelah jendela, semua agen menjalankan ulang
  `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=<dir> scripts/karat-env.sh`.
- **Pemilik**:
  - `oracle/apps/karat_fixtures/**`, `fixtures/snapshot.sql.gz`, `fixtures/verify-v3.sql`;
  - `crates/karat-desk/data/boot-*.json` dan data guard (hasil rekam);
  - file `read/meta/` hasil generator (hanya regenerasi);
  - `docs/difftest.md` (bagian "Data fixture"), `CLAUDE.md` (baris DocType uji).
- **Port/DB**: 18202, `karat_m3s02`. Bila U1 ditolak, S2 dibatalkan (bagian 1).

#### S3 Harness I: normalisasi dan `db_check` untuk tulis (M)

- H1 urutan dump: `creation`, lalu `parenttype, parentfield, idx` bila ada, lalu kunci tanpa hash, lalu `name`.
- H2/H3 masker per sisi:
  - `<CLIENT_IP>` (dipelajari dari `tabUser.last_ip` setelah login);
  - `<SID_HASH>` (`sha256(sid)`);
  - variabel bawaan `${uniq}`: literal di oracle vs Karat, `<UNIQ>` di self-check.
- H4 `volatile: [regex]` (hanya self-check).
- H5 `settle` per `db_check`, plus `oracle_jobs_idle` (`LLEN rq:queue:*`, `ZCARD rq:wip:*` di `redis-queue` oracle,
  hanya baca, berbatas waktu).
- H7 `decrypt: [kolom]` (Fernet, kunci dari config site).
- Normalizer nama DB di pesan MariaDB (`<DB>`).
- Skema skenario (`isolation`, `volatile`, `db_diff`, `settle`, `decrypt`) divalidasi `--check`. Penambahan
  `isolation`/`db_diff` di sini hanya validasi skema; perilakunya dibuat S4.
- `write/insert_simple_mandatory` diperbaiki: `db_check` difilter judul (gaps G9).
- `docs/difftest.md`: format, normalisasi, dan aturan data tulis (M3-D12, H14).
- Uji: unit `normalize.rs`/`db.rs`/`scenario.rs`, dan runner dengan server palsu (`settle`, `volatile`).
- **Pemilik**:
  - `crates/karat-difftest/src/{normalize.rs,db.rs,scenario.rs,runner.rs,template.rs,path.rs}`,
    `crates/karat-difftest/Cargo.toml` (path `karat-auth`);
  - `scenarios/write/insert_simple_mandatory.yaml`, `scenarios/write/harness/{uniq_names,settle_job}.yaml`;
  - `docs/difftest.md` (bagian format/normalisasi).
- **Port/DB**: 18203, `karat_m3s03`.

#### S4 Harness II: dbdiff, isolasi, paralel, bolak-balik (L)

- H6 dbdiff skenario dan dbdiff penuh, dengan `scenarios/write/dbdiff.yaml` (tabel →
  `exclude_columns`/`mask` + `reason`/`deviation`).
- H8 `isolation: reset`:
  - DB pristine `karat_pristine` di server MariaDB oracle, dengan komentar sha snapshot;
  - `reset_tables` untuk kedua DB, `SETVAL` sequence;
  - `FLUSHALL` `redis-cache` oracle **hanya** bila `DIFFTEST_RESTORE=all`;
  - flush prefix + `PUBLISH All` di Redis Karat;
  - self-check berurutan; tanpa pemulihan hasilnya `TIDAK-DIJALANKAN` (exit tidak hijau palsu).
- H9 `karat-difftest parallel --target oracle|karat --variant p1..p4 --n 50` (M3-D13).
- H10 `scripts/roundtrip.sh <db> [--copy]`:
  - container `karat-rt-<pid>` dengan `--rm` + `trap`;
  - folder `logs` dibuat, dan perintah container diakhiri `chmod -R a+rwX sites`;
  - Karat dihentikan dulu (`kill_idle_connections`).
- Tahap CI (`scripts/ci.sh difftest`, gerbang ≥ M3):
  1. `restore_oracle` + pristine;
  2. self-check;
  3. restore;
  4. oracle vs Karat + dbdiff penuh;
  5. paralel;
  6. stop Karat;
  7. bolak-balik.
- **Pemilik**:
  - `crates/karat-difftest/src/{dbdiff.rs,parallel.rs,oracle_jobs.rs,runner.rs,main.rs}`;
  - `scripts/{harness.sh,roundtrip.sh,ci.sh,difftest.sh}`;
  - `scenarios/write/dbdiff.yaml`, `scenarios/write/harness/reset_isolation.yaml`;
  - `docs/difftest.md` (bagian dbdiff, paralel, bolak-balik).
- **Port/DB**: 18204, `karat_m3s04` (+ `karat_m3s04_pristine` untuk uji lokal).

#### S5 Sanitasi HTML dan repr Python (L)

- **`karat_core::html`** (M3-D8): `has_html_tags`, `strip_html` (dipindah dari `karat-doc`), `unescape_html`,
  `is_json_py`, `sanitize_html`, `sanitize_html_with` (`always_sanitize`, `disallowed_tags` untuk Comment),
  `clean_html`, `clean_email_html`, `sanitize_svg`.
  - Allowlist dibangkitkan dari oracle lewat skrip konsol hanya-baca.
  - Corpus golden `tests/data/html.oracle.json`.
- `messages.rs:clean_html` diganti (S-HTTP-15). Semua pesan ber-`&`, `<`, atau `\r\n` berubah, jadi seluruh
  `read/**`, `desk/**`, dan `auth/**` dijalankan ulang oracle vs Karat sebelum commit.
- **`karat_core::pyrepr`**: `py_repr_str` (`str.isprintable` dari tabel Python 3.14), `py_repr_args`, dan format
  `IntegrityError(...)`.
- **Dependency M3 sekaligus**: `ammonia` dan pin `html5ever`. Ini satu-satunya pemilik `Cargo.toml` workspace,
  `Cargo.lock`, `deny.toml`, dan `docs/deps.md` di M3, ditambah teks lisensi `bleach_allowlist` (BSD) di
  `THIRD_PARTY_NOTICES.md`.
- **Pemilik**:
  - `crates/karat-core/src/{html/,pyrepr.rs,messages.rs,lib.rs}`, `crates/karat-core/Cargo.toml`,
    `crates/karat-core/tests/{html_oracle.rs,data/,gen_html_oracle.py}`;
  - `Cargo.toml`, `Cargo.lock`, `deny.toml`, `docs/deps.md`, `THIRD_PARTY_NOTICES.md`.
- **Port/DB**: 18205, `karat_m3s05`.
- **Stub**: S-HTTP-15 dihapus. Fungsi untuk S-HTTP-11 disiapkan; integrasinya oleh S13.

#### S6 Lifecycle inti, dispatcher, transisi, Single, pagar (XL)

- **Dispatcher dan registri** (M3-D2, M3-D3):
  - `dispatch.rs`, `doc_events.rs` (tabel `*` no-op bersyarat);
  - implementasi `ControllerRegistry`, registrasi di `karat-cli/src/main.rs`;
  - manifest `crates/karat-doc/data/core_controllers.v16.63.1.json` dari skrip `ast` yang dijalankan dengan Python
    container oracle, plus uji manifest.
- **Lifecycle per aksi** (lifecycle.md 2.3–2.9):
  - insert, save, submit, UAS, cancel, discard, `db_set`;
  - `check_if_latest` penuh dan `docstatus.rs` (M3-D6), izin transisi ganda lewat `karat_perm`;
  - `run_before_save_methods`/`run_post_save_methods` per aksi;
  - `validate_update_after_submit` (induk dan child, `Row #n:`, nilai `str()` Python);
  - `set_user_and_timestamp`/`set_docstatus` ke child;
  - `set_title_field` dengan template;
  - `validate_amended_from` setelah `after_insert`. Pesannya memakai `get_link_to_form` (`karat_core::urls`, S12).
    S6 menulis langkah skenarionya, dan langkah itu baru lulus setelah S12 masuk (tanpa D-4 sementara);
  - panggilan `check_no_back_links_exist` setelah `on_cancel`;
  - `notify_update` diantrekan (`Realtime`).
- **Single**: `single.rs:update_single` (`DELETE` + `INSERT` per field, urutan lifecycle.md 2.14), invalidasi
  `singles`.
- **`guard.rs`**:
  - pagar Attach dipersempit (M3-D3);
  - `Use::{Submit,Cancel,Delete}`;
  - status `Unported`;
  - `GUARD_SQL` dan hooks lewat cache/`detached` (M3-D5).
- Rekam ulang tabel `shadow.rs` untuk jalur submit/cancel/UAS/discard/delete.
- `tests/data/hook_order.oracle.txt` dari skrip konsol yang bisa diulang, plus uji DB pembanding urutan.
- Nama DocType kustom yang diminta beda huruf/spasi (sisa S-DOC-01 di `check_requested_name`): direkam dari oracle
  dan di-port bila deterministik; bila tidak, masuk S-DOC-12.
- **Pemilik**:
  - `crates/karat-doc/src/{lifecycle.rs,dispatch.rs,doc_events.rs,controller.rs,docstatus.rs,single.rs,guard.rs,shadow.rs}`;
  - `crates/karat-doc/data/`, `crates/karat-doc/tests/{hook_order.rs,core_controllers.rs,data/hook_order.oracle.txt}`;
  - skrip rekam di `oracle/scripts/`;
  - `crates/karat-cli/src/main.rs` (baris registrasi);
  - `scenarios/write/lifecycle/`.
- **Port/DB**: 18206, `karat_m3s06`.
- **Stub**:
  - dihapus: S-DOC-01 (sisa → S-DOC-12), S-DOC-04 bagian transisi dan `set_title_field`, S-DOC-07 bagian Single;
  - baru: S-DOC-12, S-DOC-18, S-DOC-19.
- FR: FR-DOC-1, FR-DOC-2, FR-DOC-3 (transisi, konflik `modified`).

#### S7 Penamaan, error tulis DB, konkurensi seri (L)

- **`karat-doc/src/naming/`** (mengganti `naming.rs`):
  - `set_new_name` urutan naming.md 2.3, `validate_name` (cabang int);
  - `series.rs` (`NamingSeries.validate`, `parse_naming_series`, `getseries` dengan SQL persis, `_format_autoname`
    termasuk bug kunci `''`, `field:`, `prompt`/`__newname`);
  - `revert_series_if_last` dan `update_naming_series` (dipanggil S12);
  - `amend.rs` (Amend Counter, Default Naming);
  - `rule.rs` (Document Naming Rule lewat cache M3-D14);
  - `uuid.rs` (`uuid7` CPython 3.14, `parse_py_uuid`).
- **`karat-db/src/sequence.rs`** (autoincrement, `SETVAL`).
- **`db.rs`** (M3-D9): DuplicateEntry/Unique/Value Too Long/1406, retry hash hanya untuk `autoname == "hash"`.
- **Konkurensi**:
  - uji DB "statement pertama" (perekam `Tx` dari S1);
  - uji 20 task `getseries` paralel;
  - koordinasi dengan S6/S9 untuk bacaan sebelum penamaan.
- **Pemilik**: `crates/karat-doc/src/{naming/,db.rs}`, `crates/karat-db/src/sequence.rs`,
  `crates/karat-doc/tests/naming_db.rs`, `scenarios/write/naming/`.
- **Port/DB**: 18207, `karat_m3s07`.
- **Stub**: S-DOC-03 dihapus, S-DOC-07 bagian nama ganda. FR: FR-DOC-7, FR-DOC-8, FR-DOC-3 (duplikat, unique).

#### S8 Child table (M)

- `child.rs` (naming.md 2.12–2.14):
  - `init_child`, `append`, `extend` (aturan `idx`, `__islocal`, `__temporary_name`, error `TypeError`/`ValueError`
    untuk bentuk salah);
  - `set_parent_in_children`, `set_name_in_children`, default child (template ber-`__unsaved`), timestamp, docstatus;
  - `update_child_table` (`DELETE … NOT IN`, lalu UPDATE/INSERT; varian U5).
- `DocState::from_values` dengan baris child, dan `doctype` bukan string.
- `load.rs`: muat child `ORDER BY idx`, `FOR UPDATE` per Table di `check_if_latest`.
- **Pemilik**: `crates/karat-doc/src/{child.rs,load.rs}`, `crates/karat-doc/src/lib.rs` (bagian `from_values` di
  gelombang 2), `crates/karat-doc/tests/child_db.rs`, `scenarios/write/child/`.
- **Port/DB**: 18208, `karat_m3s08`.
- **Stub dan DEV**: S-DOC-07 bagian child; DEV-25 (U5 final, cakupan diperluas: `__Auth` baris asing oleh S10,
  `move_row` konvergen, uji DB, dan teks DEV-25 oleh S8; `docs/m3/handoff-keputusan.md` K2-K4). FR: FR-DOC-6.

#### S9 Permission tulis, default, Link, cache sisi tulis (L)

- **`perm_write.rs`** (validation W3, writeapi W2): `validate_higher_perm_levels`,
  `reset_values_if_no_permlevel_access` (induk, child lama/baru), `restore_masked_fields_from_db`,
  `copy_with_fieldlevel_read_permissions`, `has_fieldlevel_read_restrictions`.
- **`karat-perm`**:
  - `has_user_permission` untuk create dengan nilai baru;
  - share hanya untuk `read/write/share/submit/email/print`;
  - pesan dan `disable_traceback` (writeapi 2.8.3);
  - cache roles/user permissions/`masked_fields` (M3-D14) dan bacaan `detached`.
- **`defaults.rs`**: default `:DocType` (`parent_doc` untuk child), default user berupa list, template child, cache
  defaults (M3-D14).
- **`links.rs`**:
  - `get_invalid_links` induk dan child (`Row #N:`);
  - Link ke Single persis (nilai lain di-SELECT ke tabel sehingga 1146 datang dari MariaDB);
  - null-kan saat gagal, Dynamic Link sesudah Link, `CancelledLinkError`;
  - `fetch_from`/`fetch_if_empty` dengan `unescape_html(strip_html)` (S5), `get_default_df`.
- Uji golden DB `crates/karat-perm/tests/perm_write_db.rs`: matriks user × DocType KT × ptype, dibandingkan dengan
  konsol oracle.
- **Pemilik**: `crates/karat-doc/src/{perm_write.rs,defaults.rs,links.rs}`, `crates/karat-perm/**`,
  `scenarios/write/perm/`, `scenarios/write/validate/{select_link,dynamic_link,fetch_from,defaults_dynamic}.yaml`.
- **Port/DB**: 18209, `karat_m3s09`.
- **Stub**: S-DOC-02 dihapus, S-DOC-04 bagian `fetch_from`. FR: FR-DOC-4, FR-DOC-5, FR-PERM jalur tulis, FR-DOC-3
  (Link).

#### S10 Validasi data, sanitasi konten, Password, koersi (L)

- **`validate.rs` + `validators.rs`** (validation 2.1–2.8, W1, W7, W10–W13):
  - urutan `_validate` induk lalu tiap child;
  - Email strict (`split_emails` + port `email.utils.getaddresses` Python 3.14), Name, opsi Data Phone, URL
    (`urlparse`), IBAN;
  - fieldtype Phone → D-4 (S-DOC-13), Code `Python`/`PythonExpression` → D-4 (S-DOC-14);
  - `_sanitize_content` (S5) induk dan child, dengan pengecualian persis;
  - `_save_passwords` (U4, M3-D17, `karat-auth/src/crypto.rs:fernet_encrypt`);
  - `set_only_once` Table;
  - panjang sesudah sanitasi.
- **`serialize.rs`**: JSON dict (`py_json_dumps` ringkas, `ensure_ascii`), Read Only dict (repr Python), list
  → `Value for X cannot be a list`. Angka di luar i64 → D-4 (S-DOC-20).
- **Pemilik**: `crates/karat-doc/src/{validate.rs,validators.rs,serialize.rs}`, `crates/karat-auth/src/crypto.rs`
  (hanya `fernet_encrypt`), `crates/karat-doc/tests/validators.rs` (+ corpus), `scenarios/write/validate/`.
- **Port/DB**: 18210, `karat_m3s10`.
- **Stub**:
  - dihapus: S-DOC-05 (sisa → S-DOC-17), S-DOC-04 bagian opsi Data/Password/`set_only_once` child/repr non-ASCII,
    S-DOC-07 bagian JSON/Read Only/list;
  - baru: S-DOC-13, -14, -15, -16, -20.
- FR: FR-DOC-3, FR-DOC-10.

#### S11 Version (M)

- `version.rs` (lifecycle.md 2.16):
  - diff child (`added`, `removed`, `row_changed` = `(fieldname, index_baru, name, changed)`);
  - amend (`get_doc(amended_from)`, `_amended_from`);
  - judul Link (`show_title_field_in_link`);
  - `for_insert`/`updater_reference`, `ensure_ascii`.
- `format.rs`: Datetime, Time, Duration, Markdown Editor, Table MultiSelect, Currency ber-`options`, pola babel,
  `number_format` di luar peta.
- Corpus golden `format_value` dari konsol oracle **wajib** (gaps G6), terlepas dari U1.
- **Pemilik**: `crates/karat-doc/src/{version.rs,format.rs}`, `crates/karat-doc/tests/format_oracle.rs` (+ data),
  `scenarios/write/version/`.
- **Port/DB**: 18211, `karat_m3s11`.
- **Stub**: S-DOC-06 dihapus (sisa `_()` → perluasan S-MISC-05), S-DOC-04 bagian Version. FR: FR-DOC-9.

#### S12 Hapus dan cek link (L)

- **`karat-core/src/urls.rs`**: `get_url`, `slug`, `get_url_to_form`, `get_link_to_form`.
- **`karat-core/src/json.rs`**: `as_json` (indent 1, `sort_keys`, `ensure_ascii`).
- **`backlinks.rs`** (delete.md 2.3–2.5, 6.2):
  - `get_link_fields` dengan SQL sama persis;
  - peta dinamis per request;
  - filter Delete (statis tanpa filter `docstatus`, dinamis `<>2`) dan Cancel (`=1`, lewati `amended_from`,
    `ignore_linked_doctypes`);
  - `ignore_links_on_delete` dari manifest, `limit`/overflow;
  - pesan beserta varian "disable".
- **`delete.rs`** (delete.md 2.2, 6.3):
  - urutan penuh, lock `FOR UPDATE NOWAIT` → `QueryTimeoutError`, Single;
  - Deleted Document (`Internal`, `db_insert`);
  - feed Comment `Deleted` (`Internal` dengan controller sempit `internal_with`, ADR 0004 varian D+; `validate` di-port
    penuh, `after_insert`/`on_update` no-op bersyarat dengan fallback D-4; insert lewat `lifecycle::insert`, dilewati
    bila `no_feed_on_delete` manifest benar; rincian `docs/m3/handoff-keputusan.md`);
  - `DELETE __Auth`/`__global_search`/`tabTag Link`;
  - cek `tabFile` terlampir sebelum efek apa pun (S-DOC-17);
  - `delete_dynamic_links` sebagai `Job` after-commit (DEV-29);
  - `delete_bulk` dengan commit per item;
  - `check_no_back_links_exist` untuk S6.
- **Pemilik**: `crates/karat-core/src/{urls.rs,json.rs}`, `crates/karat-doc/src/{delete.rs,backlinks.rs}`,
  `crates/karat-doc/tests/delete_db.rs`, `scenarios/write/delete/`.
- **Port/DB**: 18212, `karat_m3s12`.
- **Stub dan DEV**: S-DOC-01 bagian `Internal` hapus, S-DOC-17 (bagian hapus); DEV-29, DEV-26 (bersyarat).
  FR: FR-DOC-1 (delete, amend), FR-DOC-11.

#### S13 REST tulis, method dokumen, `run_doc_method` (L)

- **`karat-http`** (M3-D11):
  - hapus cabang S-HTTP-16 di `unported_endpoint`;
  - `MethodSpec::unchecked` + alias `run_doc_method`, `V2RunDocMethod`;
  - sanitasi `form_dict` Guest di `is_whitelisted` (S-HTTP-11, fungsi S5), lewat `spawn_blocking` dengan semaphore
    global bila nilai bertag HTML melebihi ambang (bagian 9);
  - status 202.
- **`karat-desk`**:
  - `rest/write.rs` (`get_request_form_data` persis, create/update/delete v1 dan v2, induk disimpan ulang setelah
    update child);
  - `rest/v1.rs`/`v2.rs`: `execute_doc_method` nyata untuk `submit`/`cancel`/`discard` (`PERMISSION_MAP`,
    `docs` + `data`), aturan atribut instance non-teks dan deskriptor;
  - `handler.rs`: `run_doc_method` v1 (`dt`/`dn`, `docs`, `args`).
- **`karat-doc/src/ops.rs`**: `new_doc_with(**kwargs)` (`as_dict`, `parent_doc`, `parentfield`), `get_doc_for_update`,
  `DocState::update`. Gerbang S-DOC-01/S-DOC-12 dipanggil konsisten di semua pintu.
- **Pemilik**:
  - `crates/karat-http/src/{pipeline.rs,registry.rs,api/,builtin.rs,lib.rs}` (mulai gelombang 3);
  - `crates/karat-desk/src/{rest/,handler.rs}`, `crates/karat-doc/src/ops.rs`;
  - `crates/karat-cli/src/main.rs` (baris registrasi);
  - `scenarios/write/api/`.
- **Port/DB**: 18213, `karat_m3s13`.
- **Stub**: S-HTTP-16, S-HTTP-17 (sisa → S-HTTP-21), dan S-HTTP-11 dihapus. FR: FR-API-1, FR-API-2, FR-API-3/4 (tulis).

#### S14 `frappe.client` tulis dan aksi Desk (L)

- **`client_write.rs`** (writeapi 2.5):
  - `insert`, `insert_many` (batas 200);
  - `save` (replace);
  - `set_value` (kuirk falsy, beda JSON vs form, gaps V3);
  - `submit`, `cancel`;
  - `delete` (child lewat `parent.remove` + `save`, `idx` dinomori ulang);
  - `bulk_update` (`failed_docs`, perluasan DEV-1);
  - `pub insert_doc`/`delete_doc` untuk v2.
- **`form/save.rs`**:
  - `savedocs` Submit/Update/Cancel: Cancel memuat ulang dari DB, membalas "Saved", dan `docs[0]` tanpa `localname`
    (gaps V13);
  - `doc` bukan objek;
  - `set_local_name` child;
  - `frappe.desk.form.save.cancel`/`discard`.
- **`delete_items.rs`**: ≤ 10 item dengan commit per item; > 10 → D-4 (S-DESK-01).
- **Pemilik**: `crates/karat-desk/src/{client_write.rs,form/save.rs,delete_items.rs,lib.rs}` (baris `mod`),
  `crates/karat-cli/src/main.rs` (baris registrasi), `scenarios/write/client/`.
- **Port/DB**: 18214, `karat_m3s14`.
- **Stub**:
  - dihapus: S-DOC-11 (sisa → S-DOC-18);
  - dipersempit: S-HTTP-02 (`frappe.client` tulis keluar dari jalur heuristik);
  - baru: S-DESK-01.
- FR: `frappe.client.*` tulis, FR-DOC-1 (endpoint Desk).

#### S15 Suite `write/`, uji paralel, bolak-balik, gerbang M3 (S, skenario)

- Hitung file per subdirektori (bagian 5). Isi kekurangan, terutama jalur error di setiap pintu masuk (v1, v2,
  `frappe.client`, `savedocs`).
- Self-check seluruh `write/` dengan `--repeat 2`.
- `make difftest` berpemulihan dengan `--milestone M3`, termasuk dbdiff penuh.
- P1 terhadap oracle dan Karat di jendela CI; P2–P4 dicatat.
- `scripts/roundtrip.sh` terhadap `karat_difftest`.
- Ukur waktu tahap CI (gaps G14). Setiap kegagalan menjadi skenario baru dan diserahkan ke pemilik kode lewat
  orchestrator.
- **Pemilik**: `scenarios/write/**` (hanya file baru pengisi celah), `docs/difftest.md` (bagian suite M3).
- **Port/DB**: 18215, `karat_m3s15`.

#### S16 Integrasi dan penutupan M3 (S)

- `docs/stubs.md`: tidak ada lagi "M3" di kolom "Dihapus di"; cek dua arah komentar `// STUB` ↔ tabel
  (`stub_registry.rs`).
- Dokumen yang dimutakhirkan:
  - `docs/deviations.md`;
  - `docs/upstream-map.md` (gaps G10);
  - `docs/spec-errata.md` (E-11..E-14);
  - `CHANGELOG.md` (tabel FR M3);
  - `CLAUDE.md` (status, perintah baru);
  - `docs/m3/interfaces.md` final;
  - `scripts/ci.sh` (`KARAT_MILESTONE=M3`).
- `scripts/ci.sh full` untuk HEAD.
- Draf laporan `docs/m3/report.md` (selesai, beda dari SPEC, pertanyaan), tanpa push.
- **Pemilik**: `docs/{stubs.md,deviations.md,upstream-map.md,spec-errata.md}`, `CHANGELOG.md`, `CLAUDE.md`,
  `scripts/ci.sh` (`KARAT_MILESTONE`), `docs/m3/report.md`.

## 4. Pemetaan stub M3 → tahap

13 baris `docs/stubs.md` ber-"Dihapus di" M3 (laporan M2 bagian 8). Kolom "Sisa" berlaku: U2 diterima final
8 Des 2026 dengan syarat transparansi berikut.

- **Himpunan ID penerus tertutup.** Sisa 13 baris asal hanya boleh pindah ke S-DOC-12..20, S-HTTP-21, S-DESK-01,
  ditambah perluasan S-DOC-08, S-DOC-09, S-HTTP-02, dan S-MISC-05 yang disebut di bawah. ID lain tidak boleh menampung
  sisa baris asal.
- **Butir 5 acceptance dibaca sebagai empat cek**: (1) nol token M3 di kolom "Dihapus di"; (2) 12 baris asal hilang
  beserta komentar `STUB`-nya di kode; (3) sisa hanya ke ID penerus tertutup; (4) tabel ketertelusuran per klausa
  lengkap di `docs/m3/report.md` (13 baris asal menuju skenario/commit atau ID penerus, termasuk klausa S-DOC-01
  "DocType tidak dikenal di `getdoc` → `ImportError` 500"), ditambah tabel "Dihapus di" lama ke baru dari
  `git diff c3af727 -- docs/stubs.md`.
- **Label jujur.** S-DOC-13, S-DOC-15, S-DOC-20, dan bagian `as_csv` S-HTTP-21 adalah penundaan proyek atas tepi FR
  yang SPEC tempatkan di M3 (FR-DOC-3/FR-DOC-10, FR-API-1), bukan penempatan SPEC. Ketiga S-DOC menjadi pengecualian
  biaya bernama di [ADR 0003](../adr/0003-stub-m1-melewati-m4.md) dan dilaporkan di "Beda dari SPEC" laporan M3.

| Stub | Tahap | Hasil | Sisa dan milestone baru |
| --- | --- | --- | --- |
| S-HTTP-11 sanitasi `form_dict` Guest | S5 (fungsi), S13 (integrasi) | Dihapus | — |
| S-HTTP-15 `clean_html` | S5 | Dihapus | — |
| S-HTTP-16 rute tulis REST | S13 (DELETE setelah S12) | Dihapus | — |
| S-HTTP-17 method dokumen, `run_doc_method` | S13 | Dihapus | S-HTTP-21 (`rename` M7, `add_comment` M5, method controller M6; `as_csv` = penundaan tepi FR-API-1) |
| S-AUTH-09 Notification saat login | S16 | Ditulis ulang | M6 (Notification butuh `safe_eval` Q1 dan Email Queue M6; tidak ada bagian M3) |
| S-DOC-01 controller Python | S6 (registri), S12 (`Internal` hapus) | Dihapus | S-DOC-12 |
| S-DOC-02 permlevel tulis, default `:`/list | S9 | Dihapus | — |
| S-DOC-03 mode autoname | S7 | Dihapus | Autoname "By script" dan `naming_series_variables` → S-DOC-12 |
| S-DOC-04 cabang lifecycle | S6 (transisi, `set_title_field`), S9 (`fetch_from`), S10 (opsi Data, Password, `set_only_once` child, repr non-ASCII), S11 (Version), S6 (pagar follow) | Dihapus | Phone → S-DOC-13; Code Python → S-DOC-14; teks tanggal non-ISO dan timedelta → S-DOC-15; Link ke DocType virtual → S-DOC-16; follow → S-DOC-19 |
| S-DOC-05 sanitasi konten | S10 | Dihapus | Data URL Text Editor → S-DOC-17 |
| S-DOC-06 `format_value` Version | S11 | Dihapus | `_()` terjemahan → perluasan S-MISC-05 (M7) |
| S-DOC-07 serializer/penulisan | S8 (child, `doctype` bukan str), S7 (nama ganda), S6 (Single), S10 (JSON/Read Only/list) | Dihapus | Field dan child table virtual → S-DOC-16 |
| S-DOC-11 aksi `savedocs` | S14 | Dihapus | `queue_in_background` → S-DOC-18 |

Baris non-M3 yang ikut berubah:

- S-DOC-08: bagian Attach pindah ke S-DOC-17; sisanya tetap M5/M6 (S6).
- S-DOC-09: antrean dibangun di M3, pengiriman tetap M4 (S1/S6).
- S-HTTP-02: delapan method `frappe.client` tulis keluar dari jalur heuristik (S14).
- S-MISC-05: diperluas dengan `_()` di `format_value` Version (S11).

Stub baru yang dialokasikan (nomor dicadangkan di sini supaya agen paralel tidak bertabrakan; D-5):

| ID | Tahap | Perilaku D-4 | Dihapus di |
| --- | --- | --- | --- |
| S-DOC-12 | S6 | Controller DocType inti berstatus `Unported` (ADR 0004) untuk event yang hook-nya tidak kosong di manifest, dan jalur simpan/submit/cancel/hapus DocType `Unported`. Juga `doc_events` khusus DocType tanpa implementasi Rust, autoname "By script" (`before_naming`/`autoname` controller), hook `naming_series_variables`, dan nama DocType kustom yang beda huruf/spasi bila tidak di-port | M4 (File), M5 (daftar SPEC M5), M6 (sisanya, SDK) |
| S-DOC-13 | S10 | Fieldtype Phone terisi (`phonenumbers`) | M7; label: penundaan proyek (tepi FR-DOC-3/FR-DOC-10 M3), fail-closed |
| S-DOC-14 | S10 | Code `Python`/`PythonExpression` terisi (`validate_python_code`, posisi error CPython) | M6 (spike Q1) |
| S-DOC-15 | S10 | Teks tanggal/waktu non-ISO (`dateutil`) dan timedelta di `get_datetime` jalur tulis | M5 (bersama S-QUERY-05, S-META-09); label: penundaan proyek (tepi FR-DOC-3/FR-DOC-10 M3), fail-closed |
| S-DOC-16 | S10 | Link ke DocType virtual; field dan child table virtual (`as_dict` tanpa `ignore_virtual`) | M7 (SPEC: Virtual DocType) |
| S-DOC-17 | S6, S10, S12 | Lampiran (butuh controller File): field Attach/Attach Image berubah dengan URL file (`attach_files_to_document`), data URL Text Editor (`_extract_images_from_text_editor`), baris `tabFile` terlampir saat hapus (`remove_all`), salin lampiran saat amend | M4 (controller File, FR-API-7) |
| S-DOC-18 | S6, S14 | `queue_in_background` (Submission Queue) dan lock file `check_if_locked` | M5 (FR-JOB) |
| S-DOC-19 | S6 | `follow_created_documents` truthy (`_follow_document`) | M5 (FR-DESK-7) |
| S-DOC-20 | S10 | Angka di luar i64 untuk Int/Check/Long Int (Python `int` tak terbatas) | M7; label: penundaan proyek (tepi FR-DOC-3/FR-DOC-10 M3), fail-closed |
| S-HTTP-21 | S13 | Method `Document` whitelisted `rename` dan `add_comment`, method whitelisted controller, `run_doc_method` `as_csv` | M7 (`rename`, `SPEC.md:82`), M5 (`add_comment`, Comment `SPEC.md:411`), M6 (method controller); `as_csv` = penundaan tepi FR-API-1 |
| S-DESK-01 | S14 | `frappe.desk.reportview.delete_items` lebih dari 10 item (enqueue `delete_bulk`) | M4 (aksi list Desk; runner M3-D4/DEV-29). Semula M5 (FR-JOB); U2 final 8 Des 2026 |

Hitungan setelah M3: 83 baris di HEAD `c3af727` (82 saat penutupan M2, ditambah S-QUERY-09 dari perbaikan review M2),
dikurangi 12, ditambah 11 = **82 baris**, dan tidak ada yang ber-"Dihapus di" M3. Agen perbaikan review yang menambah
baris baru sebelum gelombang 1 memakai nomor berikutnya di areanya; ID S-DOC-12..20, S-HTTP-21, dan S-DESK-01
dicadangkan untuk M3.

## 5. Tata letak suite `write/` dan pemilik skenario

### 5.1 Direktori

| Direktori | Isi | Pemilik | Target file (dengan v3) | Tanpa v3 |
| --- | --- | --- | --- | --- |
| `write/` (datar, ada) | `insert_simple_mandatory` (`db_check` difilter) | S3 | 1 | 1 |
| `write/harness/` | `uniq_names`, `settle_job`, `reset_isolation` | S3, S4 | 3 | 3 |
| `write/lifecycle/` | `submit_cancel`, `docstatus_errors` (gabungan lifecycle + validation), `limited_token`, `discard`, `single` (reset), `uas_allowed` (v3) | S6 | 6 | 5 |
| `write/naming/` | `series_explicit`, `series_default` (reset), `series_custom`, `series_rollback`, `series_perm`, `format_shared_counter` (reset), `field_autoname`, `prompt`, `v2_name_set`, `amend_names`, `delete_revert` (reset), `autoinc_uuid` (v3), `naming_rule` (v3) | S7 | 13 | 11 |
| `write/child/` | `insert_rows`, `update_rows`, `move_row` (U5), `client_insert_child`, `savedocs_rows`, `table_multiselect`, `errors` | S8 | 7 | 7 |
| `write/perm/` | `perm_create`, `perm_write`, `permlevel` (`secret_note`), `defaults_user_perm` (reset), `share_write` (v3), `mask_restore` (v3), `permlevel_no_read` (v3) | S9 | 7 | 4 |
| `write/validate/` | `mandatory`, `select_link`, `dynamic_link`, `length`, `unique_duplicate`, `sanitize`, `coercion`, `password` (U4), `email`, `set_only_once`, `guest_sanitize`, `fetch_from` (v3), `defaults_dynamic` (v3), `data_options` (v3) | S10 (S9 untuk `select_link`/`dynamic_link`/`fetch_from`/`defaults_dynamic`) | 14 | 11 |
| `write/version/` | `child_version`, `version_format` (KT Simple), `version_format_types` (v3), `amend_version` | S11 | 4 | 3 |
| `write/delete/` | `rest_basic`, `link_static`, `link_dynamic`, `child_rows`, `submit_cancel_amend_delete` (reset), `permission`, `items_bulk`, `cancel_linked` (v3), `disable_message` (v3) | S12 | 9 | 7 |
| `write/api/` | `rest_v1_create`, `rest_v1_update`, `rest_v2_crud`, `rest_child`, `doc_method`, `run_doc_method` (regresi G5), `commit_rollback`, `guest`, `csrf_user_cookie`, `csrf_user_desk` (milestone M4) | S13 | 10 | 10 |
| `write/client/` | `insert`, `insert_many`, `set_value` (JSON dan form), `save_submit`, `delete_bulk_update`, `savedocs_actions`, `desk_cancel_discard` | S14 | 7 | 7 |
| `write/errors/` (gelombang 4, K20) | `link_client`, `duplicate_v2`, `modified_v2`, `modified_v1`, `modified_client`, `docstatus_v2`, `docstatus_client` (celah jalur error per pintu masuk, handoff-wave3 bagian 9) | S19 | 7 | – |
| **Jumlah** | | | **±81** (penutupan M3: 98 file, termasuk 9 `review_*` K22 dan 7 `errors/` K20) | **±69** |

Duplikasi yang diputus (gaps C8–C10):

- amend: alur di `delete/submit_cancel_amend_delete`, rantai nama di `naming/amend_names`, bentuk Version di
  `version/amend_version`;
- `docstatus`: satu file `lifecycle/docstatus_errors`;
- revert seri: `naming/delete_revert`.

Skenario `desk/savedocs*` M1 tetap di `desk/` (dbdiff juga berlaku bila S4 mengaktifkannya untuk `desk/**`; S15
memutuskan berdasarkan biaya).

### 5.2 Peta acceptance butir 2 ("jalur error lulus")

Setiap jalur diuji lewat REST v1, REST v2, `frappe.client`, dan `savedocs`, sebagai Administrator dan minimal satu
user terbatas.

| Jalur error | Skenario |
| --- | --- |
| Mandatory | `write/insert_simple_mandatory`, `write/validate/mandatory`, `write/child/errors` |
| Link tidak valid | `write/validate/select_link`, `write/validate/dynamic_link`, `desk/savedocs_errors`, `write/errors/link_client` (gelombang 4, K20: `frappe.client` insert/save/set_value, Administrator dan user_limited) |
| Duplikat | `write/validate/unique_duplicate`, `write/naming/field_autoname`, `write/naming/prompt`, `write/delete/submit_cancel_amend_delete` (amend ganda 409), `write/errors/duplicate_v2` (K20: REST v2, Administrator dan user_limited) |
| Konflik `modified` | `write/lifecycle/submit_cancel`, `write/lifecycle/single`, `write/client/save_submit`, `desk/savedocs_errors`, `write/errors/modified_v2`, `modified_v1`, `modified_client` (K20: REST v2 PATCH/PUT basi, user_limited lewat v1, v2, `frappe.client`) |
| Transisi `docstatus` ilegal | `write/lifecycle/docstatus_errors`, `write/client/desk_cancel_discard`, `write/errors/docstatus_v2`, `docstatus_client` (K20: user_limited lewat v2 dan `frappe.client`) |
| Permission ditolak | `write/perm/*`, `write/delete/permission`, `write/naming/series_perm`, `write/api/guest` |

Butir 3 dan 4 bukan file skenario. Hasil `karat-difftest parallel` (P1) dan `scripts/roundtrip.sh` dicatat di
ringkasan run dan `target/ci/history.tsv`.

## 6. Alokasi deviasi

Nomor berikutnya setelah DEV-23. Koreksi orchestrator 8 Des 2026: DEV-24 sudah dipakai perbaikan review M2 (batas
waktu klien Redis, STATE-1), jadi job after-commit sinkron menjadi **DEV-29**; DEV-28 dialokasikan ke S5 (batas
rekursi `json.loads`).

| ID | Tahap | Isi | Syarat |
| --- | --- | --- | --- |
| DEV-29 | S12 (kebijakan M3-D4 dari S1) | Job yang upstream enqueue setelah commit (`delete_dynamic_links`) dijalankan Karat sinkron setelah commit, sebelum respons, di transaksi baru. Isi DB akhir sama; yang berbeda hanya waktu (oracle: worker RQ, ±0,1–3 detik setelah respons [gaps V12]) | Pasti |
| DEV-25 | S8 | Baris child milik induk lain tidak dipindah oleh `update_child_table` (UPDATE juga memfilter `parent`/`parenttype`/`parentfield`) | U5 final: deviasi, cakupan diperluas (`__Auth` baris child asing tidak disentuh, `move_row` konvergen, uji induk submitted) |
| DEV-26 | S12 | Peta link dinamis dihitung per request, bukan dari cache Redis `dynamic_link_map::*` ber-TTL. Beda hanya bila cache oracle basi | Hanya bila skenario menunjukkan beda |
| DEV-27 | S5 | Selisih serialisasi html5ever/ammonia yang tidak bisa dihilangkan dengan patok versi (mis. versi ditarik atau ada advisory) | Terjadi: ammonia 4.1.9 (advisory RUSTSEC pada 4.1.4), [ADR 0005](../adr/0005-ammonia-advisory.md) diterima (B); saat nh3 oracle ≥ 0.3.8 menyempit ke kelas url 2.5.9 (`^` menjadi `%5E`), ditutup penuh bila SBOM nh3 oracle memuat url ≥ 2.5.9 |
| DEV-28 | S5 | Batas rekursi `json.loads` di `is_json`/`sanitize_html` dibuat deterministik (lolos ≤ 52145, `RecursionError` ≥ 52146); di oracle 52146 tidak deterministik dan angka `used N kB` bervariasi | Pasti |
| DEV-1 (diperluas) | S14 | `bulk_update` `message.failed_docs[*].exc` (traceback Python) disamarkan seperti `exc` | Pasti |
| DEV-2 (diperluas) | S7, S10 | Token Fernet `__Auth.password` dan nilai `uuid7` berbeda per sisi (acak) | Pasti |

## 7. Perkiraan ukuran

| Tahap | Produksi (baris) | Uji (baris) | Skenario baru (file) |
| --- | --- | --- | --- |
| S1 | 700–900 (sebagian pemindahan) | 400 | 0 |
| S2 | ±450 Python + ±1.500 JSON + 120 SQL | — | 0 (regenerasi `read/meta`) |
| S3 | 800–1.000 | 500 | 3 |
| S4 | 1.400–1.700 Rust + 250 shell | 600 | 1 |
| S5 | 900–1.100 + ±1.100 data dibangkitkan | 500 + corpus | 0 (ulang suite lama) |
| S6 | 2.200–2.700 | 1.200 | 6 |
| S7 | 1.600–2.000 | 900 | 13 |
| S8 | 900–1.200 | 600 | 7 |
| S9 | 1.400–1.700 | 900 + golden | 11 (7 `perm/` + 4 `validate/`) |
| S10 | 1.500–1.900 | 900 + corpus | 10 |
| S11 | 700–900 | 500 + corpus | 4 |
| S12 | 1.500–1.800 | 900 | 9 |
| S13 | 1.300–1.600 | 700 | 10 |
| S14 | 1.200–1.500 | 600 | 7 |
| S15 | — | — | ±5 pengisi + perbaikan |
| S16 | dokumen | — | 0 |
| **Total** | **±17–20 ribu** (dikurangi tumpang tindih ±1 ribu) | **±10–11 ribu** | **±75–85 `write/`** |

Konversi ke waktu:

- Laju M2: ±19,6 ribu baris produksi dalam ±1,8 H jam dinding dengan 4–5 agen paralel (laporan M2 bagian 1 dan 11).
- Dengan laju itu, kode M3 ±1,6–1,9 H.
- Tambahan:
  - jendela fixture v3 (±0,1 H);
  - self-check dan dbdiff tulis yang lebih lambat dari baca;
  - uji paralel dan bolak-balik di CI;
  - investigasi paritas byte (ammonia, `getaddresses`, `format_value`).
- Total **±2,2–2,8 H**.

Satu FR yang ternyata lebih dari 3× perkiraan: berhenti dan tulis draft ADR (CLAUDE.md). Kandidat terbesar:

- S6 (lifecycle + rekaman ulang `shadow.rs`);
- S10 (port `getaddresses` strict);
- S5 (paritas html5ever);
- S9 bila ADR 0004 menarik DocType inti ber-hook `has_permission` ke M3.

## 8. Aturan kerja paralel

Pelajaran M2 (laporan bagian 9 butir 1): agen membuat commit lewat index sementara lalu `git update-ref` tanpa nilai
lama, dari tree yang dibaca dari HEAD yang sudah usang. Commit tahap lain yang masuk di antaranya tertimpa atau
terbalik. HEAD akhirnya konsisten, tetapi commit `aaad0ea..da7beda` dan `bd8db1d..080ddbf` tidak.

### Mulai dari tree bersih

- Gelombang 1 dimulai setelah semua perubahan agen perbaikan review M2 di-commit (`git status --short` hanya
  menyisakan `docs/m3/` dan ADR 0004 bila belum di-commit), supaya tabel kepemilikan berlaku terhadap HEAD yang sama.
- Sisa riset dibersihkan oleh pemegang izin docker sebelum gelombang 1 (gaps G12):
  - container `m3suite-eph-oracle` dan `m3suite-rt-redis`;
  - DB dan `var/sites-*` pribadi lama (`karat_m3wa`, `karat_m2s*`, `karat_rf*`, `karat_rv*`, `karat_rw*`).

### Commit hanya lewat `scripts/commit-own.sh` (dibuat S1)

```text
scripts/commit-own.sh -s S<NN> -m <file-pesan> -- <path>...
 1. flock .git/karat-commit.lock (tunggu ≤ 120 detik)
 2. OLD=$(git rev-parse HEAD); REF=$(git symbolic-ref HEAD)
 3. TMP=$(mktemp); GIT_INDEX_FILE=$TMP git read-tree $OLD
 4. GIT_INDEX_FILE=$TMP git add -A -- <path>...        # hanya path yang disebut (termasuk hapus)
 5. TREE=$(GIT_INDEX_FILE=$TMP git write-tree)
 6. git diff-tree -r --name-only $OLD $TREE harus ⊆ <path>... dan ⊆ kepemilikan S<NN> (docs/m3/owners.tsv);
    bila tidak, batal
 7. NEW=$(git commit-tree $TREE -p $OLD -F <file-pesan>)
 8. git update-ref -m commit-own $REF $NEW $OLD        # CAS: gagal bila HEAD bergeser → ulangi dari 2
 9. git reset -q -- <path>...                          # selaraskan index utama hanya untuk path itu
10. git show --stat $NEW
```

Dilarang:

- `git add -A`/`git add .` tanpa pathspec, `git commit -a`, `git stash`, `git checkout -- .`, `git restore` pada path
  tahap lain, `git reset --hard`, `git rebase`, dan `--amend` atas commit orang lain;
- `git update-ref` tanpa nilai lama, dan `commit-tree` dengan parent yang bukan basis `read-tree`.

Setelah commit, tahap memeriksa `git status --short`. Hunk tahap lain di working tree harus tetap ada.

### File bersama

- **Dependency**: `Cargo.toml` workspace, `Cargo.lock`, `deny.toml`, dan `docs/deps.md` hanya S5 (semua dependency
  M3 sekaligus). Crate lain hanya menambah `x.workspace = true` di manifestnya sendiri dan meng-commit hunk lock
  miliknya.
- **`docs/stubs.md` dan `docs/deviations.md`**: setiap tahap hanya mengedit baris ID miliknya (bagian 4 dan 6). S16
  memeriksa keseluruhan.
- **Dokumen lain**: `CHANGELOG.md`, `docs/spec-errata.md`, `docs/upstream-map.md` (pemeriksaan), dan `CLAUDE.md`
  hanya S16, kecuali baris fixture milik S2. `docs/difftest.md` per bagian: S2 (fixture), S3 (format/normalisasi),
  S4 (dbdiff/paralel/bolak-balik), S15 (suite).
- **`crates/karat-cli/src/main.rs`**: hanya baris registrasi (S6, S13, S14).
- **`lib.rs` crate**: hanya baris `mod`/`pub use` milik tahap. Bagian `DocState` di `karat-doc/src/lib.rs` milik S1
  (gelombang 1), lalu S8 (gelombang 2) untuk `from_values`.
- **`lifecycle.rs`** milik S6. Tahap lain hanya mengisi fungsi di modulnya sendiri yang dipanggil dari titik penanda
  S1. Bila signature perlu berubah, ajukan ke orchestrator.
- **`scenarios/write/dbdiff.yaml`** milik S4. Tahap lain mengajukan baris pengecualian ber-`deviation`/`reason` lewat
  orchestrator.

### Oracle, Redis, port, DB, disk, docker

- **Oracle** hanya untuk baca, ditambah dokumen tahap berjudul/bernama `e2e-${uniq}-…` atau `research-…`.
  - Seed, counter seri bawaan, User Permission, dan Single tidak disentuh.
  - Restart, rebuild, atau down hanya oleh S2 di jendelanya.
  - Uji yang memulihkan oracle (`scripts/ci.sh full`, `make difftest` berpemulihan, `scripts/e2e-karat.sh`, P1
    terhadap oracle, skenario `isolation: reset`) hanya oleh S2, S15, dan S16, saat tidak ada agen lain yang
    memakai oracle.
  - Login gagal tidak diperlukan di M3.
- **Redis**: hanya Redis Karat di 6320, hanya prefix DB sendiri (`flush_karat_redis <db>`). Jangan pernah
  `FLUSHALL`. Redis oracle hanya disentuh harness di jendela pemulihan.
- **Port dan DB**: tahap SNN memakai port `182NN` dan DB `karat_m3sNN` (M3-D18). Port 8020–8022, `karat_dev`,
  `karat_difftest`, dan `karat_citest` hanya untuk harness CI. Proses dimatikan, lalu DB dan `var/sites-*` pribadi
  dihapus di akhir tahap.
- **Disk**: `scripts/prune-target.sh` sebelum build, dan cek `df -h /` (sisa 14 GB, 87% saat kritik ini). Tidak ada
  target dir tambahan, `target/release`, atau salinan repo. Agen paralel berbagi `target/` dan menunggu kunci cargo.
- **Docker** (S4, S15): container sementara berprefiks `karat-rt-<tahap>-<pid>`, selalu `--rm` + `trap`, dan
  dihentikan sebelum tahap selesai.
- **Commit**: satu commit per FR atau kelompok skenario, menyebut ID FR dan `path:fungsi` upstream, tanpa baris
  atribusi alat, tanpa push (gate1 bagian 12).

## 9. Risiko rencana

| Risiko | Tanda | Respons |
| --- | --- | --- |
| U1 ditolak atau jendela oracle tertunda | S2 tidak jalan di gelombang 1 | Rencana B (bagian 1). Tabel bagian 5 kolom "Tanpa v3". S-DOC-06 hanya dihapus dengan corpus golden S11 |
| S6 terlambat (jalur kritis) | Gelombang 3 menunggu | S1 menyiapkan titik panggil dan signature. S7–S10 menguji modulnya lewat uji DB tanpa lifecycle penuh. S13 mengerjakan routing dan `get_request_form_data` dulu |
| Refactor S1 meregresi M1/M2 | `desk/savedocs*` atau `read/**` merah | Refactor tanpa perubahan perilaku di commit terpisah, lalu `make difftest ARGS=--only desk/` dan `read/` sebelum lanjut |
| `clean_html` ammonia mengubah pesan di skenario M2 | Selisih `_server_messages` di `read/`/`desk/` | S5 menjalankan ulang seluruh suite lama oracle vs Karat. Selisih karena Karat dulu meng-escape = perbaikan; selisih lain = bug S5 |
| P1 gagal karena 1020 | Uji paralel Karat < 50/50 | Uji "statement pertama" (S7) berjalan sejak gelombang 2, bukan di S15. Bacaan yang lolos ditelusuri lewat perekam `Tx` |
| Konflik hunk di `karat-doc` (banyak tahap memanggil lifecycle) | `git diff` memuat hunk tahap lain | Kepemilikan bagian 3, skrip commit dengan pemeriksaan path, titik penanda S1 |
| Job asinkron oracle membuat self-check flaky | `db_check` setelah hapus kadang beda | `settle` + `oracle_jobs_idle` wajib di setiap langkah setelah hapus (`--check` menolak skenario `write/delete/**` tanpa `settle`) |
| Waktu CI membengkak | Tahap difftest > 15 menit | Self-check `write/` tanpa `--repeat` di CI. dbdiff memakai checksum (±0,2 detik per skenario). Ukur di S15 |
| Satu FR lebih dari 3× perkiraan | Tahap melewati 2× baris bagian 7 | Berhenti, tulis draft ADR (CLAUDE.md), dan orchestrator memutuskan pemecahan |
| Oracle dipakai bersama agen perbaikan review | Counter, sesi, atau data berubah di tengah self-check | `${uniq}`, `volatile`, `isolation: reset` hanya di jendela CI, dan nama ditangkap dari respons |
| CPU kuadratik sanitasi HTML (html5ever/ammonia): masukan ±720 KB butuh ±4,5 detik, baik di ammonia 4.1.9 maupun di oracle (nh3 0.3.7) | Request Guest dengan body HTML besar (batas body 25 MiB, `crates/karat-http/src/pipeline.rs:42`) menahan thread runtime; sejak S13 menghapus S-HTTP-11 jalur ini terjangkau Guest | S13: `html::sanitize_guest_form_dict` dijalankan lewat `tokio::task::spawn_blocking` dengan semaphore global bila nilai bertag HTML melebihi ambang (64 KiB); keluaran tidak berubah. Jalur terautentikasi (`_sanitize_content` saat simpan) menjadi item M4. Perbaikan kuadratik 4.1.10 hanya untuk tabel, jadi bukan alasan naik versi ([ADR 0005](../adr/0005-ammonia-advisory.md), keputusan 8 Des 2026) |
