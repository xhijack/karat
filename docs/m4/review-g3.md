# Review G3 (M4-D20): catatan lengkap

Review adversarial satu putaran per lensa atas HEAD `2104d06` (sesudah gerbang G3, fixture v4), dijalankan
12 Des 2026. Selama review HEAD maju ke `4689a92`/`2e167c5`, tetapi commit sesudah `2104d06` hanya dokumen ORCH
(keputusan K-G3, DEV-43/44, entri `flate2`, `owners.tsv` gelombang 4); kode dibaca lewat `git show 2104d06:<path>` atau
`git archive 2104d06`. Lima lensa (A list/Report Builder/aksi massal/ekspor S9, B penyajian dan keamanan berkas S11 dan
perbaikan berkas G2-fix, C registri/pipeline/CORS/website/S15 S14, D jalur panas dan cache S17 B5/B7/B8/B9/B11,
E harness/CI/integrasi G2-fix dan G3), masing-masing dengan daftar periksa ≤ 13 butir dari orchestrator. Setiap temuan
diverifikasi skeptis oleh agen verifikasi (baca saja ke oracle, fungsi murni upstream di container backend oracle
tanpa DB, atau Karat pribadi `karat_m4rNN` port `186NN`) dan diberi putusan CONFIRMED, PLAUSIBLE, atau REJECTED.
Pemilahan memakai aturan K32: jalur Desk user biasa atau keamanan masuk M4; masukan eksotis yang sudah fail-closed
masuk M7. Catatan ini ditulis tahap G3-fix dari data review yang diserahkan orchestrator; status perbaikan ada di
bagian 5.

## 1. Ringkasan

- Daftar periksa: 63 butir (A 13, B 13, C 13, D 11, E 13). **62 checked, 1 unchecked** (C5, port BeautifulSoup
  `soup` dan web block footer: diperiksa sampai temuan C-1, tetapi status `checked` ditolak harness reviewer). C5
  **dibawa ke daftar periksa G4** (M4-D20, bagian 6).
- Temuan: 20. Putusan: **18 CONFIRMED, 0 PLAUSIBLE, 2 REJECTED** (C-2, E-3).
- Severity sesudah verifikasi: **4 major** (A-6 nilai ber-mask bocor lewat alias, tiruan bug upstream; B-4 pemindai PDF
  negatif palsu `/ObjStm` dengan filter selain Flate; C-1 stack overflow port BeautifulSoup membuat proses abort; D-1
  L1 meta form tumbuh tanpa batas per varian nama DocType), 16 minor. **Tidak ada blocker** (acceptance, kebocoran
  izin yang bukan tiruan upstream, traversal, XSS), jadi gelombang 4 tidak terblokir.
- Milestone: 16 M4 (A-1, A-2, A-3, A-5, A-6, A-8, B-1, B-2, B-3, B-4, C-1, D-1, E-1, E-2, E-3 ditolak, E-4), 4 M7 (A-4,
  A-7, B-5, C-2 ditolak).
- Perutean:
  - **G3-fix (gelombang 4, paralel dengan S16 dan G3-fix-h)**: A-1, A-2, A-3, A-6 (keputusan ORCH, lihat rincian), A-8,
    B-1, B-3, B-4 (diperluas dari K-G3-1), C-1, D-1 (10 temuan M4), ditambah langkah skenario `read/file/node_modules`
    untuk B-2.
  - **G3-fix-h (harness/CI, paralel)**: A-5 (penjaga seed `--check`), B-2 (penanda `karat-env.sh` di luar direktori
    aset yang disajikan), E-1 (teardown skenario Guest yang login), E-2 (sinyal `run_pair`), E-4 (H9 log B pada run
    `--grep`).
  - **M7 hardening** (pemilik data review G3-fix, milestone M7; dicatat saja kecuali disebut lain di bagian 5): A-4,
    A-7, B-5.
  - **S16**: tidak ada temuan yang dirutekan; E-4 relevan untuk run `scripts/e2e-karat.sh --grep` S16 (kegagalan
    palsu H9 sampai G3-fix-h memperbaikinya).
  - **S18 (laporan Gate 2)**: A-6 (bug keamanan upstream yang ditiru, kandidat GHSA bersama DEV-25/DEV-42, K-G3-12);
    C-2 opsional (jangkar semantis rate limit S-HTTP-13).
  - **Ditolak**: C-2 (jangkar `SPEC.md:330` rate limit sudah diwajibkan acceptance.md baris 8 dan ditahan aturan 1/6
    `stub_registry`), E-3 (penjaga seed di luar lingkup M4-D21 (c); usulan pengerasan opsional untuk G3-fix-h).
- Pengamatan untuk ORCH (lensa A, B, C, E): `tabSessions` oracle memuat 3 sesi `user_limited` (`lastupdate`
  21:17:05/21:17:50/21:17:54 WIB, `ipaddress` NULL) dan, menurut lensa E, 1 sesi Administrator yang bukan dari reviewer
  mana pun. Kemungkinan sumber sesi Administrator: E-1 (skenario Guest yang login tidak pernah di-logout).

## 2. Daftar periksa per lensa

Kolom "Temuan" merujuk bagian 3. Status `checked` kecuali ditulis lain.

### Lensa A: list, Report Builder, aksi massal, ekspor (S9)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| A1 | `export_query` (`karat-desk/src/export.rs`): `can_export`, baris yang boleh dibaca (User Permission, `if_owner`), Access Log, escape formula injection, nama berkas/Content-Disposition dari klien | `export_query.py` upstream vs `export.rs`, diuji oracle vs Karat pribadi (token `user_limited`/`user_perm`). Setara: `can_export` (KT Owned ditolak, `if_owner` KT Owned Export), baris User Permission `user_perm` dengan `selected_items`, mask/permlevel di CSV dan baris total, Access Log lewat `deferred_insert` sebelum `can_export` (isi `filters` dicek di antrean Redis Karat), `FORMULA_TRIGGER_CHARS` dan urutan escape-lalu-`decimal_sep`, Content-Disposition untuk title berisi kutip ganda, titik koma, tab, non-ASCII, backslash, escape `A`/`\x42`. Header tidak bisa disuntik. Dua beda: title ber-newline (A-4) dan `fields` yang hilang (A-3) | A-3, A-4 |
| A2 | `fields`/`filters`/`selected_items` dari klien pada `export_query` dan `get_list` ber-group: injeksi SQL, field permlevel tinggi/ber-mask ke CSV atau baris total | `fields` berisi subquery `__Auth`, `` `name`,`api_secret` ``, kolom `tabUser`, `if((select))`, `count(tabUser)`, filter DocType bukan str: semuanya 403/417 atau D-4 501, tanpa SQL mentah. `hidden_amount` (permlevel 2) dibuang dan field mask tampil `XXXXXXXX` di CSV dan baris total, sama dengan oracle. Field mask ber-alias (`masked_amount as m`) bocor di kedua sisi (A-6). Bentuk eksotis yang tidak fail-closed dengan galat yang benar: A-7 | A-6, A-7 |
| A3 | `save_report`/`delete_report` dan controller Report sempit: izin, `is_standard`, pemilik, `ref_doctype`, `_validate_group_by_args`, Permission Log, `delete_custom_role` | Dibandingkan baris demi baris dengan `reportview.py` dan `report.py`: urutan cek pemilik, izin write/delete/create, read `ref_doctype`, lalu `is_standard` dan `report_type` setara; `has_column` memakai parameter terikat. Jalur tulis tidak dijalankan di oracle (dilarang); isi Permission Log mengandalkan verifikasi jendela G3 | - |
| A4 | `submit_cancel_or_update_docs` (`bulk.rs`): izin per dokumen, transisi docstatus, field yang boleh ditulis, Error Log (DEV-37), ambang sinkron/enqueue (DEV-29), room event progress | Setara `bulk_update.py`: `get_doc` di luar try, izin per dokumen lewat lifecycle, commit per item, `publish_progress` ke room `task_progress`/user. Batas < 20 sinkron, 20..500 job, > 500 ValidationError. Metadata Error Log menyimpan `form_dict` tanpa `sanitized_dict` (A-2); jalur job menulis `form_dict` `{}`; DEV-29 tidak menyebut job ini (A-8). Error Log 403 untuk `user_limited` di kedua sisi | A-2, A-8 |
| A5 | `delete_items`/`delete_bulk_items`: izin per item, commit per item, progress/msgprint ke user peminta, > 10 item | Setara `reportview.py:delete_bulk`: commit per item, rollback item gagal, coba ulang sisanya sesudah `clear_messages`, progress (≥ 5 item) dan msgprint ke peminta, job bila > 10 item (DEV-29). Kasus tanpa tulisan di oracle (KT Restricted nama tak ada, item `[1,"a"]`, dict, str): sama | - |
| A6 | `get_group_by_count`, `get_sidebar_stats`, `get_stats`: izin, User Permission/`if_owner` pada hitungan, validasi field, parsing `_assign`/`_user_tags` | `get_group_by_count` (assigned_to untuk `user_perm`/`user_limited`/KT Restricted/ToDo, owner, `_assign` ValueError, `hidden_amount` 403, field mask) dan `get_sidebar_stats` (`_user_tags`/owner/`_assign`/qty, mask, permlevel, kolom ber-backtick): sama, kecuali urutan baris ber-count sama (urutan MariaDB per DB, bukan bug). Nilai mask bocor lewat alias `name` di `group_by_count`, juga di oracle (A-6) | A-6 |
| A7 | `set_list_settings`/`get_list_settings` (List View Settings) | Setara `listview.py`: `get_list_settings` tanpa cek izin seperti `get_cached_doc`; `set_list_settings` lewat izin create/write `save`; `values` bukan dict → AttributeError. Karat tanpa cache dokumen, jadi tanpa cache basi. Skenario limited (shared) menolak sebelum menulis | - |
| A8 | `karat-perm/src/hooks/contact.rs`: `has_permission` dan PQC Contact/Address | Setara `address_and_contact.py` (empat DocType Customer/Supplier/Company/Sales Partner, `get_doctypes_with_read` user sesi). Oracle v16 tanpa ERPNext tidak punya Link ke keempatnya, jadi hook no-op di kedua sisi; tanpa kebocoran | - |
| A9 | Jalur W14 (`exec.rs` cabang S-QUERY-03/09, tabel kata kunci `sql_metadata`) | Tabel kata kunci hanya meniru jenis galat; ekspresi lain D-4 501. Probe injeksi tidak membuka SQL. `doctype` list/dict/int dan filter dict-field sama. Dua bentuk eksotis memberi galat yang salah, bukan D-4: fungsi berliteral angka dan filter empat elemen dengan DocType list yang cocok plus field standar (A-7; pra-ada M2/M3, tetapi baris S-QUERY-03 menyebutnya fail-closed) | A-7 |
| A10 | Error Log internal (`error_log.rs`) dan `clear_doctype_notifications` Error Log (G3 `590e292`) | Error Log 403 untuk `user_limited` di kedua sisi (`/api/resource`, `reportview.get_list`). `clear_doctype_notifications` menghapus `notification_count:Error Log`. Tabel MyISAM ikut snapshot, baris bertahan sesudah rollback item. Isi metadata: A-2 | A-2 |
| A11 | `as_csv`/CsvWriter: paritas `csv.writer` CPython | KT Simple `kt-m2-*` (kutip, non-ASCII, emoji, titik koma, tab, backslash, angka negatif) dan KT Types (Float/Currency/Percent/Duration/Datetime/Check/Date, baris total), byte demi byte untuk `csv_quoting` 0..5, delimiter `,` `;` tab dan spasi, `decimal_sep` `.`, `,`, `ab`: identik, kecuali QUOTE_NONE (`_csv.Error`, S-DESK-03) dan `csv_decimal_sep` kosong (A-1). `as_csv` `run_doc_method` tidak terjangkau HTTP | A-1 |
| A12 | Skenario S9 (23 baru): kedua sisi, kasus negatif, reset, insiden `kt4-report-limited` vs daftar tolak `--check` | Dibaca: `export_query`, `submit_cancel`, `submit_error_log` (reset), `delete_items_edge`, `delete_items_progress`, `set_list_settings_limited`, `save_report_*`. Kasus negatif nyata ada. Suite S9 tidak dijalankan ulang lewat difftest. `--check` tidak mencegah insiden kelas `kt4-report-limited`: skenario shared buatan reviewer yang menyimpan dan menghapus seed lolos (A-5) | A-5 |
| A13 | Registri dan DEV area ini (S-DESK-01/03/04/06, S-QUERY-03/09, bagian S9 di S-HTTP-02/S-DOC-12/S-PERM-01/S-HTTP-21, DEV-29, DEV-37) | S-DESK-01 terhapus, S-DESK-06 terpisah, S-PERM-01 memuat contact, S-HTTP-21 memuat `as_csv`, S-DOC-12 memuat Error Log/Report/List View Settings, S-DOC-08 memuat Report diam. S-DESK-03 belum diatur ulang (tugas G3-fix, K-G3-2; tidak dilaporkan). Tidak akurat: DEV-37 (A-2), DEV-29 (A-8), S-DESK-03 (A-3), S-QUERY-03 (b)/(c) (A-7) | A-2, A-3, A-7, A-8 |

### Lensa B: penyajian berkas dan keamanan berkas (S11, perbaikan berkas G2-fix)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| B1 | `/private/files/*` (`files.rs` `send_private_file`/`accel_redirect`/`parse_unsafe_uri`): traversal semua bentuk, paritas `ngx_http_parse_unsafe_uri`, symlink (K-W3-2), DEV-42 | > 60 varian (`../`, `%2e%2e`, `..%2f`, `%5c`, `%252e`, overlong `%c0%ae`/`%c0%af`, `%00` 400 keduanya, `%2500`, `;param`, titik/spasi/TAB/NBSP di ujung, `//`, `/./`, slash di ujung 301, huruf, `é` dan fullwidth, `fid` salah/kosong/ganda): status dan body sama. DEV-42 terbukti (varian huruf, spasi, Unicode 404 di kedua sisi). Nuansa `unescape_uri` untuk `%` tanpa dua digit heksa tidak dilaporkan (butuh File ber-`%`; bagian 6) | - |
| B2 | Izin File: hook `has_permission` dan PQC untuk `user_limited`, `user_perm`, `user_perm2`, Website User, Guest | Port PQC `hooks/file.rs` dan `perm.rs` setara `file.py` baris per baris. Diuji hidup (token, login lalu logout untuk `user_perm2`/`user_website`, Guest) pada `/api/resource/File`, `get_files_*`, `/private/files`, `download_file`: sama. Tanpa seed File terlampir ke dokumen `if_owner`/DocShare, cabang EXISTS hanya teruji validitas SQL | - |
| B3 | Semantik HTTP berkas privat: Range/206/416/multi-range, conditional, HEAD, POST→GET, ETag, Cache-Control, Content-Disposition, nosniff | Sama: Range tunggal, sufiks, `bytes=0-`, 416, `items=`, If-Range, If-None-Match `*`, If-Modified-Since, If-Unmodified-Since, HEAD, PUT/POST/DELETE, ETag/Last-Modified, Cache-Control, Accept-Ranges, nosniff, sesi Administrator dengan/tanpa CSRF palsu. Multi-range berbeda (B-1). FORCE_DOWNLOAD tidak bisa diuji (tanpa seed privat `.html`/`.svg`) | B-1 |
| B4 | `/files/*` publik (`nginx.rs`): traversal, berkas privat, dotfile, daftar direktori, 404 | Status sama untuk semua varian; berkas privat tidak terjangkau lewat `/files`. Body 404 beda karena oracle menyajikan halaman 404 ter-cache dari request user lain (perilaku upstream, DEV-32) | - |
| B5 | `download_file` dan alias (`file_read.rs`) | Varian huruf/spasi akhir 200 dengan isi File sendiri di kedua sisi; berkas orang lain dan Guest privat 403; URL https 500 FileNotFoundError; tanpa `file_url` TypeError; POST; Content-Disposition: sama | - |
| B6 | `get_attached_images`, `get_files_in_folder`, `get_files_by_search_text` | 45 kasus (`%`, `_`, kutip, backslash, `İ`, folder injeksi, start/page_length negatif/0/bukan int, DocType string JSON/dict) dengan token limited/perm dan Guest: sama modulo traceback/`exc_id`. Raw `"` atau `[` di URL 400 di Karat (validasi URI hyper, di luar lensa) | - |
| B7 | Access Log unduhan privat (`deferred_insert`) | Isi antrean Karat sesuai `access_log.py:make_access_log` (user sesi, `export_from` File, `reference_document`, `file_type`, `timestamp` null), satu entri per unduhan termasuk 206/304/404 varian; 403 tidak dicatat. Antrean Redis oracle tidak dibaca (terlarang) | - |
| B8 | Aset `node_modules` (DEV-39), `gen-mimetypes.sh --check` | Daftar izin `karat-env.sh` 1b = semua rujukan `assets/frappe/node_modules` di reference; tanpa symlink di `var/assets`; traversal `/assets` sama; `--check` lulus di tahap rust `ci.sh:131-137`. Berkas penanda `/assets/.tag` dan `/assets/.node_modules` tersaji (B-2) | B-2 |
| B9 | 403/404 berkas tanpa kebocoran keberadaan lebih dari oracle | Tanpa File 403, berkas user lain 403, KT Restricted 403, File sendiri varian huruf 404; header no-store dan WWW-Authenticate di kedua sisi | - |
| B10 | DEV-44: `FsUndo::Remove` hanya menghapus berkas yang ditulis transaksi gagal | `save_file` dedupe `content_hash` kembali tanpa menulis dan tanpa FsUndo; nama sama/unggah ulang memilih path baru; `in_place` hanya lewat `overwrite=true` tanpa pemanggil. Race dua unggahan bernama sama setara upstream. DEV-44 (`3436daa`) sesuai | - |
| B11 | Perbaikan berkas G2-fix C-1/C-2/C-3/C-4/C-7/C-8 | C-1: batas 512 MiB yang diklaim tidak berlaku di jalur `strip_exif` (B-3). C-2: benar. C-3: `/ObjStm` tanpa filter, ASCIIHex, ASCII85 (dan RunLength, LZW, rantai) juga lolos, di luar lingkup K-G3-1 (B-4). C-4: benar, tetapi mode `I;16` beda (B-5). C-7, C-8: benar | B-3, B-4, B-5 |
| B12 | Skenario `read/file/*` dan `write/file/*` | Lima skenario `read/file/*` lulus oracle hidup vs Karat pribadi (rc 0). `private_serve` tanpa langkah multi-range (B-1 lolos). `write/file/*` tidak dijalankan ulang (tulis oracle); hanya kode `fs_check` direview | B-1 |
| B13 | Registri/DEV berkas: S-HTTP-06, S-PERM-01, S-MISC-04, DEV-35/36/39/42 | S-HTTP-06 dipecah benar; File di S-PERM-01 dan Access Log di S-MISC-04 akurat; DEV-39 dan DEV-42 akurat. DEV-35 salah soal batas 512 MiB (B-3); DEV-36 hanya menyebut `/ObjStm` "terkompresi" dan rencana Flate (B-4) | B-3, B-4 |

### Lensa C: registri, pipeline, CORS, website, S15 (S14, S15, titik panggil G3)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| C1 | `cors.rs`: `allow_cors`, pemantulan Origin, preflight, Vary, `/.well-known` | Setara `app.py:set_cors_headers` dan `oauth2.py:set_cors_for_privileged_requests`/`_set_allowed_cors`. Pemantulan Origin sembarang dengan Credentials di `/.well-known` juga terjadi di upstream (`allow_cors="*"`). Probe oracle vs Karat sama; `www/cors_well_known` 10/10 terhadap oracle hidup | - |
| C2 | `pipeline.rs` before_request: monitor, `enable_frappe_logger`, `read_from_replica` D-4 sebelum tulisan; urutan hook | Urutan `pipeline.rs:run` = `init_request`; hook mengikuti `hooks.py`; D-4 sebelum `validate_auth` dan dispatch; uji `before_request_d4_per_key` ada | - |
| C3 | `max_content_length` (C-5) dan batas unggah | Hanya `/api/method/upload_file` memakai SS `max_file_size`; path lain `cint(conf)` atau 25 MiB. Body 26 MiB ke `ping` dan `/api/v2/method/upload_file`: 413 di kedua sisi, body identik. Karat tanpa `100 Continue` dan reason phrase beda (pra-ada, tidak dilaporkan). Batas nginx 50m: K-G3-8 | - |
| C4 | `log_api_requests` (API Request Log) | Aktif hanya bila SS `log_api_requests`, path `/api/` sesudah cabang `cmd`, sama dengan `api/__init__.py:handle`. Isi path tanpa query, method, user: tanpa rahasia. Antrean RPUSH JSON; Redis tidak di-rollback seperti upstream | - |
| C5 | Web block Standard Footer dan port BeautifulSoup (`www/env.rs` `soup`): ketahanan, escape/XSS, golden | **unchecked** (status `checked` ditolak harness reviewer). Escape/XSS footer setara upstream (Jinja tanpa autoescape, formatter minimal, kutip atribut bs4, golden 25 kasus soup dan 5 konteks footer); slicing parser dijaga. `decode`/`find_all` rekursif: Website Settings `address` `'<div>'*5000` membuat `GET /login` Guest stack overflow dan proses abort (C-1). **Dibawa ke daftar periksa G4** | C-1 |
| C6 | `header_footer_items` (G3 `6918ef9`) dan `modify_header_footer_items` | Patch `6918ef9` = patch handoff-s14; setara `website_settings.py`. Top Bar Item tanpa field role. `/me`, `/404`, `/message`, `/logout` meng-override blok navbar/footer; navbar `/login` hanya dengan `show_language_picker` (D-4 S-WWW-02). `/error` sama (beda 1 byte nama host) | - |
| C7 | `session_defaults.rs` dan `hooks/misc.rs` (Notification Settings, Event) | Setara `event.py` dan `notification_settings.py`. Event SQL di Karat pribadi (priv/part/pub, `user_limited` peserta): priv 403, part 200, pub 200, list part+pub, PUT part ditolak. `read/perm/hooks_misc` lulus | - |
| C8 | `stub_registry` aturan 7-9 dan `todo_registry`: lulus palsu? Sinkron ADR 0003 | `KARAT_STUB_GATE=M4 KARAT_STUB_REPORT=1`: 13/13, mode tegas, 0 pelanggaran (67 baris; D-4 57, diam 6, D-4+diam 4; 13 U4b); `todo_registry` 2/2. Baris salah format menggagalkan uji; ADR dua arah. Keterbatasan: aturan 7 hanya rentang baris SPEC (C-2); `todo_registry` tidak mengenali FIXME (repo tanpa penanda) | C-2 |
| C9 | `karat-doc/tests/d4_paths.rs` (29 uji) dan inventaris 57 titik | Semua uji memakai `assert_d4` (NotImplementedError, 501, awalan `Karat M1: `, residu). 63 `not_implemented(` produksi = 57 inventaris + 5 `report.rs` S9 + 1 definisi. Tanpa jalur D-4 tanpa baris registri | - |
| C10 | S15 `singles.rs:get` dengan `Tx::has_writes` | Transaksi penulis membaca lewat tx tanpa membaca/mengisi L1; invalidasi sesudah commit. Ras REPEATABLE READ pembaca bersnapshot lama pra-ada dan setara upstream | - |
| C11 | S15 EmailFrames RunDocMethod/RunDocMethodV2 (G3 `44ee2ea`) | Hanya cabang docs v1/v2 bound sesudah `check_if_latest`. `write/validate/review_email_recursion_paths` 25 langkah PASS (dbdiff gagal hanya `tabUser` `user_limited` dari agen lain). Cabang dt/dn tidak terjangkau (Data 140) | - |
| C12 | Skenario S15 (17 baru) dan 37 langkah asersi realtime | Diperiksa sebagian: `desk/realtime/{if_owner_share,kt_admin_only,no_event}` lulus; counters tetap (18). `if_owner_share#3` `Cookie: ""` dan `#4` require. Celah `forbid` sudah K-G3-7. Skenario reset tidak dijalankan terhadap oracle (dilarang bagi reviewer; bagian 6) | - |
| C13 | Registri yang disentuh S14 (S-HTTP-08/13, S-WWW-02, S-QUERY-07/08, U4b, 33 jangkar) | `anchors.txt` memetakan setiap jangkar ke baris SPEC: hampir semua benar; S-WWW-04 bertanda dihapus G3 di ADR; tabel U4b 13 baris sinkron. Rate limiter dijangkarkan ke FR-AUTH-7 `SPEC.md:330` (C-2, ditolak) | C-2 |

### Lensa D: jalur panas dan cache (S17 B5/B7/B8/B9/B11, titik panggil B7 G3), keamanan cache

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| D1 | Keamanan B7 (`get_user_info_cached`, TTL 3600 dtk): semua jalur tulis yang mengubah field UserInfo memanggil `clear_user_info_cache` | Tidak ada jalur tulis Karat yang bisa mengubah kolom UserInfo: 12 jalur tulis User/Has Role (set_value `enabled`/`user_type`, PUT resource, `submit_cancel_or_update_docs`, savedocs, `bulk_update`, delete, `delete_items`, rename, insert/delete/set_value Has Role) dan Role.disabled semuanya D-4, tabel tetap. Tulisan `tabUser` Karat hanya `last_login`/`last_ip`/`last_active`/`last_known_versions`. Cache dibuang sebelum commit; rollback aman. Port M5 User.on_update wajib memanggil `clear_user_info_cache` | - |
| D2 | B7 login/resume, `find_by_credentials`, isolasi per site, Detached | `login.rs:96` resume memakai cache: hit tanpa event DB, miss satu baca Detached. Kunci ber-prefix `<db>\|`. User terhapus tidak disimpan. Perubahan hanya lewat SQL, dan upstream juga basi ≤ 3600 dtk. `find_by_credentials` membuang kunci saat login (upstream tidak; tak terlihat HTTP, diterima G3). Uji `user::` 4/4 | - |
| D3 | B5 `FormEntry::Shared`: invalidasi, `same_except_links`, kebocoran, getdoctype byte identik | `same_except_links` men-destructure semua field; mask per panggilan; konten per user hanya Kanban (DEV-22). Penulis yang menginvalidasi (DocType, Custom Field, Property Setter, Client Script, DocType Link, Server Script, Permission Type) D-4. `read/meta` 11 skenario lulus, uji `cache::` 6/6. Tetapi L1 form berkunci nama yang diminta dan `get_form_meta` mengganti L1 meta tiap miss (D-1) | D-1 |
| D4 | B8+B9 L1 per proses (`PtypeCache`, `PqScriptCache`): invalidasi lintas proses, keamanan | EpochMap `CacheKind::Meta`, invalidasi lewat bus; stempel diambil sebelum memuat; bypass tidak membaca/mengisi. Simpan Server Script/Permission Type D-4. Server Script Permission Query → fail-closed S-PERM-02. Script lewat SQL tanpa restart tak terlihat sampai epoch naik; upstream `server_script_map` setara | - |
| D5 | B11 `decode.rs`, `exec.rs` `to_json`, `response.rs`, `json.rs`, `client.rs`: paritas byte, masking | `into_json` = `to_json`; `write_str` = encoder lama (uji lengkap 0..0x100); `exceeds_depth` setara; `write_number` tidak berubah. KT Types list `fields=*`, Tag, KT V4 Misc, KT Time Parent byte identik (token limited/perm), termasuk mask/permlevel. `read/` difftest vs Karat pribadi 248/254 (3 M5 diketahui; 3 lain gagal hanya saat uji beban serentak reviewer, lulus 3/3 ulang) | - |
| D6 | Balapan isi-cache vs invalidasi untuk cache baru | B5/B8/B9 memakai `EpochStamp` sebelum memuat. B7 bisa diisi ulang sesudah clear, tetapi tanpa jalur pengubah UserInfo dan upstream punya jendela sama. Tidak lebih buruk dari upstream | - |
| D7 | Memori dan batas cache baru; idle 99,8 MB / M4 152,1 MB | B7 satu kunci per user (TTL 3600), B8/B9 satu kunci. RSS datar sesudah pemanasan untuk 450 T3, 600 getdoc token, 1000 getdoctype kanonik. Kecuali L1 meta form: ±135-196 KB per varian nama DocType, tanpa batas (D-1); premis B0/B5 "batas 1024 tidak tercapai" gugur | D-1 |
| D8 | Jalur token `validate_api_key_secret` (untuk B12): kebenaran | `authz.rs` tidak berubah sejak `6b84ef1`. Filter `enabled=1` pada `api_key`, query user lanjutan tanpa filter enabled seperti upstream; perbandingan `!=` (bukan constant-time, sama dengan Python `==`); `last_active` ditulis per request di kedua sisi | - |
| D9 | `scripts/bench.sh` dan `bench_summary.py`: metodologi, TSV, `make bench` | O/K selang-seling, pemanasan c=8 2 dtk, oha 1.17.0 dipatok sha256, cek md5 body, penjaga beban per ronde, TSV membawa git/sha/topologi; `make bench ARGS=--dry-run` lulus. Angka `docs/bench.md` bagian 7 = `docs/bench/20261212T133213Z.tsv`. Bench tidak diulang (release build untuk B12/G4) | - |
| D10 | Diff produksi `6b84ef1..HEAD`: unwrap/expect/unsafe/TODO/hardcode | Semua `allow(clippy::unwrap_used/expect_used)` baru di `#[cfg(test)]`/tests; `unsafe_code` forbid; tanpa TODO baru; STUB yang disentuh terdaftar | - |
| D11 | Dependency sejak `6b84ef1` dan `docs/deps.md` | `Cargo.lock`, `Cargo.toml`, `deps.md` tanpa diff `6b84ef1..2104d06`; `cargo deny --offline check` ok | - |

### Lensa E: harness, CI, integrasi G2-fix dan G3

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| E1 | `ci.sh` `run_pair` (K-G2-10): kegagalan per sisi, log terpisah, sumber bersama, `history.tsv`, pembersihan saat gagal/sinyal | Kegagalan salah satu sisi menggagalkan CI; log dan baris `history.tsv` terpisah; port 8022 vs 8021/8023, DB `karat_difftest` vs `karat_dev`, prefix Redis, `socketio_auth_secret` SET NX, `kill_idle_trx` per DB: aman. Pembersihan saat SIGTERM ke PID `ci.sh` meninggalkan proses yatim (E-2) | E-2 |
| E2 | `run-tagged.sh` (`b1fa017`) dan `KARAT_MILESTONE=M4`: H5, H9 | Mode bergerbang/laporan benar, diuji `ci-e2e-report-test.sh`. H9 tegas untuk mnum ≥ 4; H5 `GAGAL D4-LOG` tegas. H9 juga tegas pada run `--grep` (E-4) | E-4 |
| E3 | `teardown_logout` dengan CSRF (`13eb95d`) | Benar untuk sesi cookie; token/Basic dan sid Guest dilewati. Skenario Guest yang login di langkahnya tidak pernah di-teardown (`runner.rs:813, 1201, 1237`): 12 sesi Administrator tertinggal dari 5 skenario self-check di Karat pribadi (E-1) | E-1 |
| E4 | `--only-exact` dan `validate_realtime` fatal (`567e07c`) | `validate_realtime` (`scenario.rs:1165-1183`) untuk semua langkah; bawaan `within()` 2000; `expect_none` tanpa daftar = semua event dilarang per sisi. Uji negatif `--only-exact desk/realtime/connect --self-check` dengan require dihapus → rc 2 sebelum koneksi. Nama tak ada menggagalkan run | - |
| E5 | `normalize.rs` `file_name_pair` hanya untuk File (`cf4f8e4`) | Hanya bila kedua objek induk File (atau `file_url`/`file_name` sejajar, baris `tabFile`); uji repro dan kontrol ada; tanpa beda palsu/tersamar | - |
| E6 | Titik panggil G3: `clear_doctype_notifications` Error Log, `make_perm_log` Report, `check_global_search` Report, `get_doc_for_update` Single | Setara `notifications.py:delete_notification_count_for`, `permission_log.py`, K-G3-3 (Report diam), `single_named_write` (reset G3); uji DB ada | - |
| E7 | Perbaikan G2-fix non-berkas (A-1, A-4, A-5, B-2, B-3, D-1, D-2, E-2) | D-2 setara `get_socketio_secret`; teks D-1 cocok jalur `authenticate.js`; A-4 iteratif; A-5 memo per request; B-2 5 rute identik untuk `user_limited`/`user_perm`. B-3/A-1 tidak diulang (G3 CONFIRMED) | - |
| E8 | Perubahan spec E2E sejak `6b84ef1` | `0aae4ba` `waitForURL` atas pathname memperbaiki balapan di kedua target; `f886a24` `afterEach` `closeSession` tidak menutupi kegagalan. Spec M1 login Administrator tanpa logout hanya di CI berpemulihan (tidak dilaporkan) | - |
| E9 | `gen-mimetypes --check` di CI, `ci-parallel-test.sh` | Lewat hanya bila backend oracle mati; di `full` tahap oracle berjalan dulu, jadi drift tidak tersembunyi. `ci-parallel-test.sh` 24/0 dari arsip `2104d06`; tanpa kasus sinyal (E-2) | E-2 |
| E10 | `owners.tsv` dan `commit-own.sh` sesudah G3, kasus 9 | `449030a` benar; `commit-own-test.sh` 160/0 dari arsip `2104d06`. Regenerasi gelombang 4 (`ec46f40`, `2e167c5`) di luar cakupan | - |
| E11 | Konsistensi dokumen: `stubs.md` vs STUB, ADR 0003, DEV-35/36/41/42, `interfaces.md` bagian 13, upstream-map gelombang 3 | `stub_registry` M3 13/13, 0 pelanggaran, 67 baris, 13 U4b. Upstream-map: 30 rujukan ada di reference (rentang baris hook File meleset 1-4 baris). `interfaces.md` bagian 13: 16 identifier ada. DEV-35 ambang PIL benar; DEV-41/42 sesuai kode; DEV-36 sesuai HEAD (K-G3-1 untuk G3-fix) | - |
| E12 | Kebersihan oracle: skenario shared gelombang 3 yang bisa menulis seed/counter; daftar tolak; penjaga counter | Skenario tulis gelombang 3 memakai nama `e2e-*` atau jalur tolak dengan `db_check` seed `kt4-report-%`; aksi massal atas seed memakai aksi noop. Penjaga counter/daftar tolak tidak berubah dan tidak mendeteksi tulisan seed kelas insiden S9 (E-3, ditolak) | E-3 |
| E13 | Uji crate `karat-difftest` G2-fix/G3 kuat | `jendela_tenang_bawaan_...` gagal bila `DEFAULT_QUIET_MS` < ±400; `realtime_require_and_expect_none_rules` menolak 3 bentuk dan within_ms 1; `teardown_logout_membawa_token_csrf` menguji token dan fallback 400. Celah: skenario Guest yang login (E-1), pembersihan pair saat sinyal (E-2) | E-1, E-2 |

## 3. Temuan

Kolom: putusan verifikasi, severity, milestone, pemilik, perutean. Bukti lengkap diringkas; data mentah reviewer ada di
catatan progres scratch (`m4-review-g3/{A,B,C,D,E}/progress.md`), verifikasi di `m4-verA`, `m4-verB`, `m4-vC`,
`m4-r20`, `m4-r40`, `m4-r50`, `m4-verif-E`.

| ID | Judul | Butir | Putusan | Severity | Milestone | Pemilik | Perutean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A-1 | `csv_decimal_sep` kosong merusak angka di CSV `export_query` (1000.5 → `"10005"`) | A11 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| A-2 | Metadata Error Log aksi massal menyimpan rahasia di `form_dict` tanpa `sanitized_dict`; teks DEV-37 tidak akurat | A4 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| A-3 | `export_query` tanpa `fields`: oracle 500 `KeyError 'fields'`, Karat 200 CSV | A1 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| A-4 | Title export ber-newline: oracle 500 halaman gunicorn HTML, Karat 500 JSON ValueError | A1 | CONFIRMED | minor | M7 | G3-fix | M7 hardening |
| A-5 | Daftar tolak `--check` tidak mencegah insiden kelas `kt4-report-limited` | A12 | CONFIRMED | minor | M4 | G3-fix-h | G3-fix-h |
| A-6 | Nilai field ber-mask bocor lewat alias (bug upstream yang ditiru) di `export_query`, `reportview.get`, `client.get_list`, `get_group_by_count` | A2 | CONFIRMED | **major** | M4 | G3-fix | G3-fix (keputusan ORCH; registri) + S18 (GHSA) |
| A-7 | S-QUERY-03 (b)/(c) mengklaim fail-closed D-4, tetapi dua bentuk eksotis memberi galat yang salah | A9 | CONFIRMED | minor | M7 | G3-fix | M7 hardening |
| A-8 | DEV-29 tidak mencakup job `_bulk_action` `submit_cancel_or_update_docs` 20..500 nama | A13 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| B-1 | Multi-range `/private/files`: Content-Type `multipart/byteranges` ditimpa Content-Type upstream | B3 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| B-2 | Berkas penanda `/assets/.tag` dan `/assets/.node_modules` tersaji 200 (oracle 404) | B8 | CONFIRMED | minor | M4 | G3-fix-h | G3-fix-h (`karat-env.sh`); langkah skenario G3-fix |
| B-3 | Batas alokasi 512 MiB dekoder gambar (C-1, DEV-35) tidak berlaku di jalur `strip_exif` | B11 | CONFIRMED | minor | M4 | G3-fix | G3-fix |
| B-4 | Pemindai PDF masih lolos untuk `/JS` di `/ObjStm` tanpa filter, ASCIIHex, ASCII85 (dan RunLength, LZW, rantai); K-G3-1 hanya Flate | B11 | CONFIRMED | **major** | M4 | G3-fix | G3-fix (bersama K-G3-1) |
| B-5 | PNG 16-bit grayscale (`I;16`) ber-EXIF bernama `.jpg`: oracle OSError 500, Karat 200 | B11 | CONFIRMED | minor | M7 | G3-fix | M7 hardening (kalimat DEV-35 boleh sekarang) |
| C-1 | Port BeautifulSoup rekursif: footer Website Settings bersarang dalam membuat `GET /login` stack overflow, proses abort | C5 | CONFIRMED | **major** | M4 | G3-fix | G3-fix |
| C-2 | Jangkar "Dihapus di" rate limiter menunjuk FR-AUTH-7 (pembatasan percobaan login) | C13 | REJECTED | minor | M7 | - | Ditolak; opsional butir laporan Gate 2 (S18) |
| D-1 | L1 meta form tumbuh tanpa batas per varian huruf/spasi nama DocType; entri Shared B5 tidak berbagi | D7 | CONFIRMED | **major** | M4 | G3-fix | G3-fix |
| E-1 | Skenario Guest yang login di langkahnya tidak pernah di-logout | E3 | CONFIRMED | minor | M4 | G3-fix-h | G3-fix-h |
| E-2 | `run_pair`: e2e-karat latar belakang (dan tahap latar depan) menjadi yatim bila `ci.sh` di-SIGTERM | E1 | CONFIRMED | minor | M4 | G3-fix-h | G3-fix-h |
| E-3 | Penjaga oracle hidup tidak diperluas untuk tulisan seed gelombang 3 | E12 | REJECTED | minor | M4 | - | Ditolak; pengerasan opsional G3-fix-h |
| E-4 | H9 tegas di `KARAT_MILESTONE=M4` menggagalkan run `e2e-karat.sh --grep` yang lulus | E2 | CONFIRMED | minor | M4 | G3-fix-h | G3-fix-h |

### Rincian per temuan

**A-1.** `crates/karat-desk/src/export.rs:csv_field` memakai `if decimal_sep != "."`, sehingga `""` ikut diterapkan
(`replacen('.', "", 1)`) dan sel Float menjadi Str. Upstream `frappe/desk/utils.py:get_csv_bytes` menerapkan pemisah
hanya di bawah `if decimal_sep:` (string kosong falsy), dan `apply_csv_decimal_sep` kembali lebih dulu untuk `"."`.
Verifikasi (Karat pribadi `karat_m4r20`, token `user_limited`, KT Types name/amount/ratio, `add_totals_row=1`,
`csv_quoting=2`): sep `''` → `"10005"`, `"05"`, Total `"9995"`; `get_csv_bytes(rows, decimal_sep='')` murni di container
oracle → `1000.5`, `0.5`, identik dengan `'.'`. Bukan jalur Desk (`report_utils.js:287-290` mengembalikan `"."`), tetapi
beda diam tanpa stub. Saran: `if !decimal_sep.is_empty() && decimal_sep != "."`, uji unit, langkah `csv_decimal_sep=''`
di `read/reportview/export_query`.

**A-2.** `crates/karat-doc/src/error_log.rs:metadata` menyimpan `form_dict` apa adanya; upstream
`utils/error.py:get_error_metadata` memakai `utils/logger.py:sanitized_dict` (key top-level yang memuat
`password`/`passwd`/`secret`/`token`/`key`/`pwd` → `"********"`). Karat pribadi: `new_password=SuperSecret123` dan
`api_secret=apisecretXYZ` tersimpan mentah; `sanitized_dict` murni di container → `'********'`. Koreksi verifikator:
DEV-37 sudah menyebut "tanpa `sanitized_dict`", tetapi implikasi keamanannya tidak; dampak rendah (Error Log hanya
System Manager; Desk tidak mengirim key berahasia). Teks DEV-37 tidak akurat di dua hal: `cmd` tersimpan (seperti
upstream, `v1.handle_rpc_call`), dan metadata job 20..500 berisi `form_dict` `{}` (`after_commit.rs` membuat Ctx job
baru). Saran: port `sanitized_dict` dengan uji unit, perbaiki DEV-37.

**A-3.** `reportview.py:_export_query` baris 516 `form_params["fields"]` → `KeyError` bila key tidak ada (sebelum
`make_access_log`); `get_form_params`/`validate_fields` tidak pernah menambah key. Karat (`export.rs:914`) menyamakan
`None` dengan `Json::Null`, memakai `["name"]`, 200. Oracle hidup: 500 `KeyError: 'fields'` (tanpa Access Log). Tanpa
kebocoran (`can_export` tetap jalan; cabang `is_owner` fail-closed). Saran: `KeyError 'fields'` bila key hilang,
`["name"]` hanya untuk null; langkah "tanpa fields" di `read/reportview/export_query`.

**A-4 (M7).** Title ber-newline: upstream `response.py:as_binary` → werkzeug ValueError; `report_error` →
`build_response("json")` memakai tipe `binary` lagi → ValueError kedua lolos ke gunicorn → 500 HTML 141 byte.
Karat memetakan `DispositionError::Newline` ke FrappeError biasa → 500 JSON ValueError. Kedua sisi fail-closed tanpa
injeksi header; butuh backslash-n literal (unicode-escape). Saran M7: `FrappeError::uncaught` untuk Newline seperti
NotLatin1/Invalid (perhatikan semantik double fault oracle: DB tidak di-commit, antrean Redis tetap).

**A-5.** `guard.rs:deny_check` hanya menolak insert langsung ke DocType ber-counter (M4-D21 (d)). Skenario shared M4
buatan reviewer (`save_report name=kt4-report-limited`, `delete_items KT Simple ["kt4-simple-tag-1"]`) lolos
`--check` (exit 0, 530 skenario). Mitigasi S9 `db_check` seed hanya antarsisi. Celah harness dan risiko proses (S16
menambah skenario `desk/limited`). Saran: penjaga seed baca saja (pola M4-D21 (c)) di `difftest.sh` dan
`karat-difftest` sasaran oracle hidup; opsional peringatan `deny_check` untuk langkah tulis ber-nama literal.

**A-6 (major).** `db_query.py:DatabaseQuery.mask_fields`: `field_index_map` memakai alias, sedangkan
`mask.py:mask_list_results`/`mask_dict_results` mencari `field.fieldname`, jadi `masked_amount as m` tidak dimasker.
`listview.py:get_group_by_count` (`f"{field} as name"`) bocor dengan cara yang sama dan terjangkau Desk (sidebar
group-by). `exec.rs:mask` menyalin pemetaan yang sama, jadi paritas penuh: `client.get_list` KT Attach
`["name","masked_amount","masked_amount as m"]` → `"masked_amount":"XXXXXXXX","m":1234.5` di kedua sisi (body identik);
`get_group_by_count` KT Types `masked_note` → nilai asli di kedua sisi. Menurut aturan paritas ketat ini akan ditolak;
dipertahankan CONFIRMED karena kebocoran yang melewati kontrol keamanan v16 (izin mask/unmask), tidak tercatat di
mana pun, dan preseden K-W3-1/DEV-42. Bukan blocker (bukan regresi Karat). Keputusan ORCH dulu: (a) tetap paritas dan
dicatat sebagai bug keamanan upstream (kandidat GHSA bersama DEV-25/DEV-42, butir laporan Gate 2), atau (b) deviasi
fail-safe (nomor DEV baru) yang memasker menurut kolom sumber. Catatan sampingan: urutan grup ber-count sama
(`count=15`) berbeda antarsisi dan antar-run SQL mentah (MariaDB nondeterministik); tidak ada skenario yang
mencakupnya.

**A-7 (M7).** (1) `reportview.rs:function_column` mengambil argumen pertama sebagai kolom tanpa memeriksa literal:
`sleep(0)`, `abs(1)`, `count(1)`, `abs(1e3)`, `abs(0x1)` → Karat 417 DataError `Field not permitted in query: 0`,
oracle 500 IndexError (`sql_metadata` `columns` kosong → `extract_fieldnames(field)[0]`); `ifnull(0, name)` → oracle 417
ValidationError, Karat 417 DataError. Pra-ada `b7a135b` (M2). (2) `filters.rs:meta_of_non_str` untuk DocType list yang
cocok dengan `tabDocType` (`[[["KT Simple"],"owner","=","x"]]`): oracle 500 `AttributeError: 'list' object has no
attribute 'name'` tanpa `_server_messages`, Karat 500 TypeError + `_server_messages` "DocType ['KT Simple'] not found".
Pra-ada `5b1cf86` (M2). Fail-closed tanpa kebocoran; yang salah registri: S-QUERY-03 (b)/(c) "dijawab D-4" dan
S-QUERY-08 (1). Saran M7: tiru galat oracle atau D-4; bila kode tidak diubah, perbaiki kalimat registri (tetap M7
`SPEC.md:577`).

**A-8.** Upstream `bulk_update.py:submit_cancel_or_update_docs` 20..500 nama memanggil `frappe.enqueue(_bulk_action,
queue='short', timeout=1000)` (enqueue langsung). Karat (`bulk.rs`) mendaftarkan `AfterCommit::Job(BULK_ACTION)` yang
dijalankan sinkron sebelum respons. `decisions.md:129` merencanakan perluasan DEV-29, tetapi teks DEV-29
(`deviations.md:46`) hanya menyebut job `enqueue_after_commit`, `update_last_synced_on`, dan `delete_items` > 10.
Karat pribadi `karat_m4r21`: 20 nama KT Simple `submit` → respons "Bulk operation is enqueued in background." dan 20
Error Log `PermissionError` sudah tertulis saat respons diterima, metadata `form_dict` `{}`. Saran: kalimat M4 (S9, W9)
di DEV-29; selaraskan DEV-37.

**B-1.** `files.rs:accel_redirect` cabang `PARTIAL_CONTENT` memanggil `apply_carried(&mut out, &carried, true, true)`;
`with_type=true` menimpa `multipart/byteranges; boundary=...` buatan `static_files.rs:283` dengan Content-Type upstream.
Oracle (nginx range filter): `multipart/byteranges; boundary=...`, tiap part membawa Content-Type upstream (dari
`mimetypes.guess_type(file.file_name)`, `response.py:306, 340`). Karat: header `text/plain`, body multipart sama
panjang (198); part Content-Type dari MIME ekstensi path (beda untuk `.csv`). `private_serve.yaml` hanya single range.
Saran: jangan timpa Content-Type untuk multipart, teruskan tipe upstream sebagai Content-Type part, uji unit, langkah
multi-range.

**B-2.** `scripts/karat-env.sh:61` menulis `var/assets/.tag` dan `:83` `var/assets/.node_modules`, keduanya di dalam
`KARAT_ASSETS` yang disajikan `nginx.rs:354 assets()`. Guest `GET /assets/.tag`: oracle 404 (146 byte), Karat 200
`v16.63.1`; `/assets/.node_modules`: Karat 200 tag + daftar izin. Dotfile sah lain (`frappe/dist/island/.inputs.json`,
`frappe/studio/.vite`) ada di kedua sisi, jadi menolak dotfile di `nginx.rs` salah. Saran (G3-fix-h): penanda di luar
direktori yang disajikan, hapus penanda lama tanpa FORCE; langkah Guest 404 di `read/file/node_modules` (G3-fix).

**B-3.** image 0.25.10: `PngDecoder::set_limits`/`JpegDecoder::set_limits` hanya cek dimensi; `Limits::reserve` hanya
di `ImageReader::decode`; `DynamicImage::from_decoder` tidak mencadangkan. `image.rs:open` memanggil `no_limits()` lalu
`set_limits(Limits::default())`, jadi di jalur `strip_exif_data` batas 512 MiB yang diklaim komentar dan DEV-35 tidak
berlaku. Koreksi verifikator: jalur `optimize_image` (`load_from_memory` → `ImageReader::decode`) menegakkan 512 MiB.
Karat pribadi: PNG 9500×9500 16-bit RGB ber-eXIf (buffer 541.500.000 > 536.870.912) bernama `.jpg` → 200 dalam 33 dtk,
VmHWM 49 → 845 MB, tidak ditolak. Perilaku setara PIL (mendekode di bawah `2*MAX_IMAGE_PIXELS`); memori puncak setara.
Kategori akurasi komentar/registri. Saran (b): perbaiki komentar `image.rs:open` dan DEV-35.

**B-4 (major).** `pdf.rs:31-37` melompati seluruh isi stream, jadi objek di `/ObjStm` tidak pernah dipindai. Upstream
`utils/pdf.py:pdf_contains_js` (pypdf 6.21.4) me-resolve objek `/ObjStm` lewat `get_data()` dengan semua filter yang
didukung pypdf. K-G3-1 dan `docs/deps.md:29` hanya meminta Flate. Tujuh PDF (none, hex, a85, flate, rl, lzw,
hexflate; `/JS` hanya di objek 4 dalam ObjStm obj 5, dirujuk `/OpenAction`): fungsi upstream dengan pypdf oracle →
`True` untuk ketujuhnya (oracle 417); Karat pribadi `karat_m4r30` → 200 untuk ketujuhnya. Bypass kontrol keamanan
upstream setara C-3 G2. Saran: dekode isi `/ObjStm` untuk semua filter yang dibaca pypdf (tanpa filter, Flate dengan
predictor, AHx, A85, RL, LZW, rantai, singkatan), satu batas keluaran kumulatif dari pypdf, filter lain fail-closed
(anggap memuat JS) dan dicatat di DEV-36; uji unit per filter; langkah 417 untuk minimal none, hex, a85, flate.

**B-5 (M7).** PIL 13.0.0 membuka PNG 16-bit gray sebagai `I;16`, dan `JpegImagePlugin` tidak bisa menulisnya
(`OSError cannot write mode I;16 as JPEG`), jadi `File.save_file` (strip EXIF aktif) → 500. `image.rs:66`
`other => ImageRgb8(other.to_rgb8())` → 200. RGB16/LA16 sama di kedua sisi. Masukan eksotis, keluaran Karat tidak
berbahaya. Saran: M7 tiru OSError; sekarang cukup satu kalimat DEV-35.

**C-1 (major).** `www/env.rs` `soup::decode` dan `soup::find_all` (juga `tag_string`) rekursif satu frame per tingkat
elemen; tumpukan worker tokio 2 MiB. Upstream `web_page.py:extract_script_and_style_tags` memakai bs4 4.13.5 yang
iteratif (`_event_stream`, `descendants`). Website Settings `address` (Small Text, dicetak mentah lewat
`footer_info.html`) berisi `'<div>'*5000` → `GET /login` Guest: `thread 'tokio-rt-worker' has overflowed its stack`,
seluruh proses abort, dan setiap restart mati lagi pada request pertama; oracle 200 (bs4 hingga 200.000 tingkat ok;
`nh3.clean` mempertahankan sarang, jadi bisa disimpan lewat jalur save biasa oleh Website Manager). Masuk lewat range
review (S14 `418143e`, G3 `6918ef9`). Saran: `decode` iteratif Enter/Exit, `find_all` DFS dengan Vec, `tag_string`
loop; keluaran identik byte (golden tetap lulus); uji `'<div>'*200000` di thread ber-stack kecil dan render `/login`
footer bersarang.

**C-2 (REJECTED).** `SPEC.md:330` FR-AUTH-7 (pembatasan percobaan login) dipakai sebagai jangkar bagian rate limit
S-HTTP-13, padahal `rate_limiter.py:apply` membaca `conf.rate_limit` untuk semua request. Ditolak: jangkar itu
diwajibkan `acceptance.md:512` ("rate_limit M5 SPEC.md:330") dan sudah ada sejak ADR 0003 (M3, `8c180bd`),
`docs/m2/infra.md:423`, `decisions.md:102`; aturan 1 menahan baris selama STUB `pipeline.rs:517`/`response.rs:213` ada,
dan aturan 6 memaksa port atau jangkar ulang di penutupan M5. Bagian S-AUTH-15 keliru (rate limit tautan login memang
mengikuti System Settings). Opsional S18: catat di laporan Gate 2.

**D-1 (major).** `karat-meta/src/lib.rs:get_form_meta` mencari dan menyimpan L1 form dengan nama DocType yang
**diminta**, dan setiap miss memanggil `set_meta(Arc::new(meta.clone()))`, sehingga setiap varian memegang pohon
DocMeta sendiri ditambah links/aset. `EpochMap` (`karat-core/src/cache.rs`) HashMap tanpa batas/TTL. Upstream
`desk/form/meta.py:get_meta` juga berkunci nama yang diminta, tetapi L1 per worker `ClientCache`
(`redis_wrapper.py:513-520`, maxsize 1024 FIFO, `local_ttl` 600 dtk). Karat pribadi `karat_m4r50`: 1000 varian huruf
`Notification Settings` lewat getdoctype → RSS 45.848 → 267.568 kB, 1000 lagi → 484.652 kB (±220 KB/varian);
varian ter-cache datar; `/api/v2/doctype/<v>/meta` (kunci `meta.name`) datar. Varian spasi akhir (collation PAD
SPACE) juga 200, jadi ruang varian praktis tak terbatas; Website User juga bisa memicunya. Premis
`handoff-b0.md:28` (batas 1024 tak tercapai) salah. Bukan blocker (tanpa kebocoran). Saran: kunci form kanonik
`meta.name`, pakai ulang Arc meta yang `same_except_links`, jaring pengaman batas FIFO/TTL opsional; perbaiki premis
`handoff-b0.md` dan `bench.md` B5; uji unit dan DB varian.

**E-1.** `runner.rs` memanggil `teardown_logout` hanya di bawah `if sc.user() != "Guest"` (`run_scenario` ~813, jalur
rekam ~1201, `close_session` ~1237), padahal fungsinya sudah no-op untuk Guest. `desk/login`, `desk/login_json`,
`auth/session_expired` (1 sesi) dan `auth/login_variants` (3 sesi) login Administrator tanpa logout: 6 sesi per sisi.
Karat pribadi `karat_m4r60`: self-check 5 skenario → `Administrator 12`. Klaim "0 sesi tertinggal di semua run G3"
hanya berlaku untuk run berpemulihan. Severity diturunkan ke minor (tanpa skenario yang bergantung pada jumlah sesi).
Saran: teardown tanpa syarat Guest dan logout setiap sid non-Guest yang pernah diserap jar; uji runner server tiruan.

**E-2.** `close_window` (`ci.sh:336-341`, trap EXIT) hanya `kill -TERM "$pair_pid"` (PID subshell); cucu (`e2e-karat.sh`,
Playwright, dua `karat serve`) tidak menerima sinyal. Koreksi verifikator: `timeout` (sinyal ke process group) dan
SIGINT ke group tidak meninggalkan proses; yatim hanya bila SIGTERM ke PID `ci.sh` saja, dan tahap latar depan ikut
yatim. Saran: process group per tahap (`set -m`/`setsid`) dan `kill -TERM -- -$pgid`; kasus sinyal di
`ci-parallel-test.sh`; perbaiki komentar.

**E-3 (REJECTED).** `ROW_PROBES` tidak mencakup tabReport/tabVersion seed/Error Log. Ditolak: lingkup penjaga M4-D21 (c)
adalah counter; penjaga hanya berjalan di `scripts/difftest.sh`, sedangkan insiden S9 terjadi lewat
`karat-difftest scenarios --only-exact` langsung (penjaga tidak dipanggil), dan S9 sudah menambah `db_check` seed per
skenario. Probe `COUNT(*) tabError Log` berisiko alarm palsu. Opsional G3-fix-h: snapshot penjaga di `karat-difftest
scenarios` sasaran oracle hidup dengan probe `MAX(modified)` seed `kt4-*`.

**E-4.** `e2e-karat.sh:126-131` mewajibkan log proses B memuat `/socket.io/` dan getdoc, rc 1 bila mnum ≥ 4. Proses B
hanya dipakai `desk-realtime-two.spec.ts`; `KARAT_MILESTONE=M4 scripts/e2e-karat.sh --grep www-login` → 2 passed lalu
`H9 GAGAL` rc 1 (diverifikasi `karat_m4r60`). Kegagalan palsu, bukan lulus palsu; pernah dicatat S11. Saran: butir log
B hanya bila `desk-realtime-two` terpilih (`--list`), pesan "dilewati" bila tidak; `Karat M1:` tetap tegas.

## 4. Tindakan reviewer yang menyentuh oracle (untuk ORCH)

- Lensa A: semua akses lewat API key `user_limited`/`user_perm`, tanpa login. Method: `export_query`, `reportview.get`,
  `client.get_list`, `get_group_by_count`, `get_sidebar_stats`, resource Error Log; `save_report` tidak dipanggil ke
  oracle. ±40 `export_query` menambah entri `insert_queue_for_Access Log` di Redis oracle lewat `deferred_insert`
  (scheduler oracle mati; efek sama dengan skenario shared `read/reportview/export_query`, DB tidak tersentuh).
  `delete_items` KT Restricted dengan nama tak ada dan item eksotis: tanpa tulisan DB, hanya msgprint realtime ke room
  `user_limited`.
- Lensa B: token `user_limited`/`user_perm`; `user_perm2`, `user_website`, Administrator login lalu logout (POST CSRF,
  200) di kedua sisi. Lima skenario `read/file/*` lewat `--only-exact` di bawah `oracle_lock_shared`. pypdf/PIL di
  container lewat `docker exec -i` dengan byte dari stdin, tanpa tulis.
- Lensa C: skenario shared berawalan `e2e-` dengan `--only-exact` (`www/cors_well_known`, `read/perm/hooks_misc`,
  `desk/realtime/{if_owner_share,kt_admin_only,no_event}`, `write/validate/review_email_recursion_paths`); penjaga
  counter tetap 18 entri. bs4/nh3 murni di container. Tanpa login manual dan tanpa Playwright.
- Lensa D: GET baca dengan token (menulis `last_active` `user_limited` seperti biasa). Satu GET getdoctype varian
  `nOTIFICATION sETTINGS` meninggalkan satu kunci cache varian di redis-cache oracle (efek samping method baca).
  Satu login API Administrator di-logout (SessionExpired terkonfirmasi). Pemeriksaan `MEMORY USAGE` Redis oracle
  ditolak izin, tidak dicoba ulang.
- Lensa E: GET Guest, GET token, `SELECT tabSessions`; tanpa login atau tulisan.
- Verifikator: fungsi murni upstream di container (`get_csv_bytes`, `sanitized_dict`, `pdf_contains_js`, PIL,
  `build_response` tanpa DB); `export_query` tanpa `fields` ke oracle hidup (KeyError sebelum `make_access_log`, tanpa
  tulisan); satu getdoctype varian ke oracle (kunci cache varian di Redis oracle).
- Pengamatan: 3 sesi `user_limited` (21:17 WIB, `ipaddress` NULL) dan 1 sesi Administrator di `tabSessions` oracle
  bukan dari reviewer (tidak disentuh).

## 5. Status perbaikan G3-fix

Diisi di akhir tahap G3-fix (12 Des 2026). Rincian antarmuka, cara uji, dan catatan untuk G4 ada di
[handoff-g3fix.md](handoff-g3fix.md). Semua temuan M4 milik G3-fix diperbaiki atau (A-6) diputuskan konservatif;
temuan M7 milik G3-fix tetap M7 dengan kalimat registri diperbaiki (A-7, B-5). Status G3-fix-h dan S16 diambil dari
`git log` saat tahap ini selesai; sisanya ditulis G4.

| Temuan | Status | Commit | Bukti |
| --- | --- | --- | --- |
| A-1 | diperbaiki | `bd14205` | `csv_field`: pemisah hanya bila tidak kosong dan bukan `.` (`get_csv_bytes`); unit + langkah `read/reportview/export_query#10` (gagal di Karat lama, lulus oracle vs Karat) |
| A-2 | diperbaiki | `6a6a5c6` | `error_log.rs:sanitized_dict` (blocklist 6 kata, top-level, peka huruf); unit; DEV-37 dikoreksi (`cmd` ada, metadata job `form_dict` `{}`). Verifikasi tulis oracle opsional di G4 |
| A-3 | diperbaiki | `bd14205` | `KeyError 'fields'` sebelum `make_access_log`; langkah `export_query#11` (500/500) |
| A-4 (M7) | tetap M7 | - | Fail-closed di kedua sisi; tidak dikerjakan (K-G3-11 berlaku sama) |
| A-5 | diperbaiki G3-fix-h (status ditulis G4) | `e2bfae9` | Penjaga seed (`counters` jenis `seed`, `data/seed-docs.txt` 350 dokumen dari 32 tabel + jumlah User Permission) di `scripts/difftest.sh`, `karat-difftest` (`--oracle-db` tanpa `DIFFTEST_RESTORE=all`), dan `global-setup.ts`; repro reviewer kini gagal "seed tabKT Simple 46/46 -> 45/46". Di G4: rekaman sebelum jendela sama dengan `karat_pristine` (51 entri), dan `e2e-oracle-local.sh` `--repeat-each=3` "tidak ada counter yang bergeser" |
| A-6 (major) | keputusan konservatif: paritas dipertahankan, dicatat | `57ba63a` | Bagian baru `docs/deviations.md` "Bug upstream yang ditiru (bukan deviasi)"; kandidat GHSA bersama DEV-25/DEV-42 untuk laporan Gate 2 (S18). Opsi fail-safe (DEV baru) menunggu ORCH/user |
| A-7 (M7) | kalimat registri diperbaiki; kode tetap M7 | `57ba63a` | S-QUERY-03 (b)/(c) dan S-QUERY-08 (1) menyebut galat yang berbeda (tetap fail-closed, kelas D-4) |
| A-8 | diperbaiki (registri) | `6a6a5c6` | DEV-29 kalimat M4 `_bulk_action` 20..500 (`frappe.enqueue` langsung), DEV-37 diselaraskan |
| B-1 | diperbaiki | `d41cee7` | `accel_redirect` tidak menimpa `multipart/byteranges`; tipe upstream untuk tiap bagian (`serve_typed`); unit `.txt`/`.csv`; langkah `read/file/private_serve#6-7` (gagal di Karat lama, lulus) |
| B-2 | diperbaiki (G3-fix-h `karat-env.sh`) + langkah skenario G3-fix | `32ebc50`, `aa19c45` | Penanda di `var/.assets-*tag`; `read/file/node_modules#13-14` 404 kedua sisi |
| B-3 | diperbaiki (opsi b, dokumentasi) | `6a6a5c6` | Komentar `image.rs:open` dan DEV-35 dikoreksi (512 MiB hanya di `optimize_image`); uji `open_tidak_membatasi_buffer_di_bawah_ambang_pil` |
| B-4 (major) | diperbaiki (bersama K-G3-1) | `df5b7ec` | `/ObjStm` didekode untuk semua filter pypdf (none, Flate+predictor, AHx, A85, RL, LZW, Crypt identitas, DCT/JPX identitas, rantai ≤ 16) dengan batas `pypdf/_configuration.py`; filter lain fail-closed; golden 17 PDF dari pypdf oracle (termasuk pesan `LimitReachedError` bom); `write/file/pdf#6-13`; DEV-36 |
| B-5 (M7) | kalimat DEV-35 (`6a6a5c6`); **diperbaiki G4** sesudah verifikasi tulis (bagian 8) | `6a6a5c6`, `abc0c12` | Kini OSError 500 di kedua sisi; DEV-35 kalimatnya diganti |
| C-1 (major) | diperbaiki | `687af89` | `soup::decode`/`find_all`/`tag_string` iteratif; golden tetap lulus; uji 200.000 tingkat di thread 256 KiB dan web block 20.000 tingkat; manual `/login` 200 dengan `address` 20.000 tingkat |
| C-2 | ditolak | - | Tidak ada perubahan; opsional laporan Gate 2 |
| D-1 (major) | diperbaiki | `eceac38`, `6a6a5c6` (DEV-22) | Kunci L1 form `meta.name`; uji unit dan DB varian (jumlah entri tetap, Arc meta sama); manual 1.200 varian RSS datar; premis `handoff-b0.md`/`bench.md` B5 dikoreksi |
| E-1 | diperbaiki G3-fix-h | `51d845e` | Lihat handoff-g3fixh.md |
| E-2 | diperbaiki G3-fix-h | `d9fbc0f` | Lihat handoff-g3fixh.md |
| E-3 | ditolak | - | Pengerasan opsional G3-fix-h (A-5) |
| E-4 | diperbaiki G3-fix-h | `f3e2d66` | Lihat handoff-g3fixh.md |

**Keputusan orchestrator G3 untuk kode (G3-fix):**

| Butir | Status | Commit | Bukti |
| --- | --- | --- | --- |
| K-G3-1 `flate2` `/ObjStm` | selesai, diperluas B-4 | `df5b7ec` | `flate2` 1.1 `zlib-rs` di `Cargo.toml` workspace dan `karat-doc` (tanpa crate baru di lock); batas zlib 75.000.000 dari `pypdf/_configuration.py:Configuration.zlib_maximum_output_length`; `cargo deny` bersih |
| K-G3-2 S-DESK-03 | selesai | `57ba63a` | Bertingkat (1) U4b / (2) M7 `SPEC.md:577`; komentar STUB berlabel bagian; ADR 0003; `stub_registry` M3/M4 13/13, aturan 7-9 0 pelanggaran |
| K-G3-8 413 nginx 50m | selesai | `892d264` | `nginx.rs:front` dan `pipeline.rs`; uji router; body/header sama dengan oracle kecuali reason phrase (pra-ada) dan `Server` (DEV-10) |

**Status lain gelombang 4 yang terlihat di `git log`:** G3-fix-h K-G3-7 (`4a40fb6`, opsi `forbid`) dan K-G3-6
(`d9fbc0f`); S16 tidak menerima temuan review G3.

## 6. Catatan untuk daftar periksa G4

**Butir unchecked yang dibawa ke G4 (M4-D20):**

- **C5** port BeautifulSoup `soup` dan web block Standard Footer: ketahanan masukan Website Settings/Footer Item
  (sarang dalam, HTML rusak, script/style), escape/XSS setara upstream, golden dari oracle. Perbaikan C-1 (G3-fix)
  perlu diperiksa ulang di G4 terhadap kriteria butir ini.

**Yang tidak dikerjakan reviewer dan layak masuk daftar periksa G4:**

- Suite difftest S9 lengkap tidak dijalankan ulang terhadap Karat pribadi (lensa A memakai curl langsung).
- Jalur tulis Report/bulk/Error Log, isi Permission Log, dan metadata Error Log ter-sanitasi (A-2) tidak diverifikasi
  di oracle (butuh tulis; jendela gerbang).
- `write/file/*` tidak dijalankan ulang; verifikasi unggahan ke oracle untuk B-4 (langkah 417 ObjStm) dan B-5 (OSError
  `I;16`) diserahkan ke jendela G4.
- Skenario `isolation: reset` S15 tidak dijalankan terhadap oracle (lensa C).
- Bench tidak diulang (lensa D; release build untuk B12/G4).
- Cabang EXISTS PQC File untuk lampiran dokumen `if_owner`/DocShare hanya teruji validitas SQL (tanpa seed).
- FORCE_DOWNLOAD Content-Disposition `/private/files` `.html`/`.svg` tidak teruji di oracle (tanpa seed).

**Catatan tanpa temuan yang layak dilihat lagi:**

- `files.rs:unescape_uri` membiarkan `%` yang tidak diikuti dua digit heksa; menurut ingatan reviewer
  `ngx_unescape_uri` membuangnya. Double-decode X-Accel (ditiru) berarti File sah ber-`file_url`
  `/private/files/a%41.txt` menyajikan berkas disk `aA.txt` di kedua sisi. Hanya terjangkau dengan File ber-`%`
  (unggahan mengganti `%` dengan `_`); pembuktian butuh tulis ke oracle (B1).
- Oracle menyajikan halaman 404 website dari cache lintas user (body Guest memuat `frappe-session-status="logged-in"`
  dan `data-path` request `user_limited` sebelumnya); perilaku upstream, Karat tidak meng-cache (DEV-32) (B4).
- Login serentak dengan token untuk user yang sama bisa 500 `SAVEPOINT karat_user_metadata does not exist`
  (`update_user_metadata` kena 1020, rollback seluruh transaksi, lalu `ROLLBACK TO SAVEPOINT` 1305); upstream
  `with savepoint(QueryDeadlockError)` seharusnya setara. Relevan untuk profil token B12 (T6) (D).
- Urutan grup ber-count sama di `get_group_by_count` nondeterministik di MariaDB; skenario sebaiknya menghindari count
  kembar (A6).
- Antrean `deferred_insert` Karat ditulis JSON ringkas, `frappe.as_json` memakai `indent=1`; hanya Redis internal (A).
- Upstream `Report.clear_cache` memanggil `clear_computed_base_for`; Karat tidak meng-cache sidebar (M4-D6) (A).
- Ras REPEATABLE READ pembaca bersnapshot lama mengisi L1 Single sesudah invalidasi; pra-ada dan setara upstream (C10).
- Karat tidak mengirim `100 Continue` sebelum 413, reason phrase beda (C3).
- `todo_registry` tidak mengenali FIXME atau kata `issue` tanpa nomor; repo tanpa penanda (C8).
- S-WWW-02 menetapkan `footer_template` kustom di `/login` sebagai Permanen (`SPEC.md:74`), keputusan S14 (C).
- Spec M1 `desk-slice`/`desk-realtime`/`www-login` login Administrator tanpa logout; hanya di CI berpemulihan (E8).
- Rentang baris upstream-map hook File meleset 1-4 baris (E11).

## 7. Pembersihan reviewer yang tertunda (untuk ORCH)

Penghapusan berikut ditolak izin (classifier) bagi reviewer lensa E; sesuai aturan tidak dicari jalan pintas:

- `/home/erpnext/karat/var/sites-karat_m4r05` (60 KB);
- `/tmp/claude-1001/s/655688306844/scratchpad/m4-review-g3/E/{bin,crates,neg,scen,head,commit-own-test.sljZhA}`
  (bin 139 MB, crates 13 MB).

Persiapan ORCH juga melaporkan scratch `m4-orch/{cot,cot2,cot3,mut}` yang tidak bisa dihapus. Di working tree saat
G3-fix mulai masih ada `var/sites-karat_m4r50` (verifikator D-1).

## 8. Verifikasi tulis dan status G4

Ditulis agen gerbang G4 (12 Des 2026) di jendela `G4-wave4` (M4-D20: jalur yang butuh tulis diverifikasi agen gerbang;
rincian di [handoff-wave4.md](handoff-wave4.md)).

| Temuan | Putusan G4 | Tindakan |
| --- | --- | --- |
| B-5 (`needs_write_verification`) | **CONFIRMED** | Unggahan `upload_file` PNG 8x8 gray 16-bit dengan chunk `eXIf` (Orientation 6) bernama `.jpg` ke oracle (Administrator, oracle dipulihkan): 500 `OSError` "cannot write mode I;16 as JPEG", File dan `.temp-*` tidak tersimpan; fungsi murni Pillow 13.0.0 di container memberi galat yang sama. Karat lama 200 (JPEG RGB tersimpan). Kecil, jadi diperbaiki G4 `abc0c12` (opsi 1 tanpa menunggu M7): `image.rs:pil_mode_not_jpeg_writable` membaca mode PIL dari IHDR (gray 16-bit = `I;16`, juga dengan `tRNS`, karena crate `image` mendekodenya `Luma16`/`LumaA16`), `strip_exif_data` mengembalikan `OSError` dengan teks Pillow. Uji unit `png_gray16_ber_exif_oserror_seperti_pil`; langkah 3 `write/file/image_strip_exif` (`status`, `error_shape`, `body.exception`) lulus self-check berpemulihan dan oracle vs Karat, gagal [500/200] dengan cek dimatikan; DEV-35 dikoreksi |
| A-2 (verifikasi tulis opsional, handoff-g3fix.md) | tidak dibandingkan kolom per kolom | `write/bulk/submit_error_log` (`isolation: reset`) lulus self-check dan oracle vs Karat berpemulihan di jendela G4; kolom `metadata` Error Log tidak dibandingkan skenario (tetap catatan G3-fix) |
| B-4 (langkah 417 `/ObjStm`, bagian 6) | terverifikasi | `write/file/pdf` langkah 6-13 lulus self-check dan oracle vs Karat berpemulihan di jendela G4 |

Butir bagian 6 yang dicakup run G4: suite S9 dan `write/file/*` lengkap serta skenario `isolation: reset` S15 berjalan
terhadap oracle di gerbang flake (`--self-check --repeat 3` berpemulihan) dan gladi resik `ci.sh full` (handoff-wave4.md
bagian 3). Butir C5 (unchecked) dan butir daftar periksa lain di bagian 6 tetap untuk review gelombang 4 yang
dijalankan orchestrator.

