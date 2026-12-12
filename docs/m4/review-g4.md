# Review G4 (M4-D20): catatan lengkap

Review integrasi satu putaran per lensa atas HEAD `39ba4b0` (sesudah gerbang G4, fixture v4; gladi resik
`KARAT_MILESTONE=M4 scripts/ci.sh full` lulus `20261212T195456Z` untuk `65affbf`), dijalankan 13 Des 2026. Selama review
HEAD maju ke `a974f67`, tetapi commit sesudah `39ba4b0` hanya dokumen ORCH (`6a0820b` owners.tsv gelombang 5,
`3f11b42` K-G4-1..8 dan DEV-45, `a974f67` handoff-keputusan.md); `crates/` tidak berubah, jadi kode dibaca lewat
`git show 39ba4b0:<path>` atau `git archive 39ba4b0`. Empat lensa (A acceptance M4 ujung ke ujung dan sapuan
eksploratif keamanan Desk, B kode gelombang 4 (G3-fix, G4) dan kandidat G4, C integritas harness dan CI sesudah
gelombang 4 dan G4, D dokumen, registri, DEV, dan kesiapan laporan Gate 2), masing-masing dengan daftar periksa
10–11 butir dari orchestrator. Setiap temuan diverifikasi skeptis oleh agen verifikasi (baca saja ke oracle, fungsi
murni upstream di container backend oracle lewat `python -I`, atau Karat pribadi `karat_m4rNN` port `186NN`) dan diberi
putusan CONFIRMED, PLAUSIBLE, atau REJECTED. Pemilahan memakai aturan K32 (sama dengan G2 dan G3): jalur Desk user biasa
atau keamanan masuk M4; masukan eksotis yang sudah fail-closed masuk M7. Perutean mengikuti K-G4-8: temuan di dokumen
penutupan (path S18 di [owners.tsv](owners.tsv)) ke S18 (S18a/S18b), sisanya ke G4-fix. Catatan ini ditulis tahap G4-fix
dari data review yang diserahkan orchestrator; status perbaikan ada di bagian 5.

## 1. Ringkasan

- Daftar periksa: 41 butir (A 10, B 10, C 11, D 10). **35 checked, 6 unchecked**: A7 (syarat E-15 pada sapuan penuh,
  gagal karena A-1), B1 (dekoder PDF, gagal karena B-2), B2 (pemindai PDF linear, gagal karena B-1), B3 (port soup,
  gagal karena B-4 dan B-5), B4 (413 nginx, jalur chunked B-3), B8 (mode PIL, B-6). Butir unchecked **dibawa ke M5
  (review pembuka)** (bagian 6), terlepas dari perbaikan G4-fix atas temuannya.
- Temuan: 22. Putusan: **22 CONFIRMED, 0 PLAUSIBLE, 0 REJECTED**.
- Severity sesudah verifikasi: **4 major** (A-1 tombol Desk "Optimize" form File 501 `Karat M1:`; B-1 pemindai PDF linear
  meloloskan PDF ber-`/JS` yang ditolak pypdf; B-2 DoS CPU kuadratik di `pdf_contains_js`, regresi gelombang 4; D-1
  daftar jalur DEV-45 melewatkan `frappe.client.get_value` v1/v2, `/api/v2/document`, dan `reportview.get_list`), 18
  minor. **Tidak ada blocker** yang ditetapkan verifikator; B-1 dan B-2 diberi catatan "ORCH bisa menaikkannya ke
  blocker" (keamanan dan ketersediaan), jadi G4-fix mengerjakannya lebih dulu.
- Milestone: 16 M4 (A-1, A-2, B-1, B-2, C-1, C-2, C-5, D-1..D-9), 6 M7 (B-3, B-4, B-5, B-6, C-3, C-4).
- Perutean:
  - **G4-fix (gelombang 5a, paralel dengan S18a)**: A-1, A-2, B-1, B-2, C-1, D-1 (bersama K-G4-1), D-2, D-3, D-7, D-8
    (10 temuan M4).
  - **M7 hardening** (pemilik data review G4-fix, milestone M7; dicatat saja, K-G3-11 berlaku sama): B-3, B-4, B-5,
    B-6, C-3, C-4.
  - **S18 (S18a/S18b, K-G4-8)**: C-2 (`ci.sh` milestone M4 men-`unset DIFFTEST_KARAT_LOG`), C-5 (uji ketegasan H9;
    ekstraksi fungsi di `scripts/e2e-karat.sh` boleh lewat G5 atau G4-fix), D-4 (peta acceptance 2c), D-5 (angka E-18),
    D-6 (`docs/bench.md` bagian 8), D-9 (Status dan Perintah `CLAUDE.md`).
  - **Laporan Gate 2 (S18)**: D-1 memperluas daftar GHSA DEV-45 (`frappe.client.get_value` v1/v2 sebagai jalur paling
    langsung); B-1 kandidat GHSA menurut verifikator (keputusan ORCH); A-2 butir keputusan bila ORCH/user tetap ingin
    semua TemplatePage permanen (memperluas U3); D-8 keputusan kebijakan notice port kode non-Frappe.
- Ringkasan per lensa:
  - A: paritas keamanan Desk sangat baik. 296/300 GET baca lintas lima user identik (4 sisanya stub M7 terdaftar
    S-QUERY-03 (b)); sapuan Playwright `user_limited`, `user_perm`, `user_perm2` identik dengan oracle; 17 kasus sesi,
    CSRF, dan campuran token+cookie identik; alur tulis dua proses (lampiran, submit/cancel/amend,
    `cancel_all_linked_docs`) berfungsi; Karat release 0,39–0,62× latensi oracle di semua titik Desk.
  - B: dekoder PDF tahan fuzz 1,25 juta iterasi, batas pypdf ditegakkan sebelum alokasi, pesan `LimitReachedError`
    identik; multi-range, L1 berkunci kanonik, `sanitized_dict`, ExcType pypdf, dan diff produksi bersih. Tetapi
    pemindai linear punya negatif palsu (B-1) dan kuadratik (B-2).
  - C: ulangan CONNECT, bukti nama hash dbdiff, `read/bench` reset, process group `ci.sh`, pemilihan H9, audit G12,
    salinan `read/desk_5xx`, dan kebersihan sesi lulus. Celah: `forbid [doc_viewers]` buta fase subscribe (C-1), H5
    bisa dimatikan diam-diam (C-2), penjaga seed buta kolom tanpa `modified` (C-3), `CI=1` tanpa bukti jendela (C-4),
    blok tegas H9 tanpa uji (C-5).
  - D: registri 67 baris dan 13 pengecualian biaya sinkron dengan ADR 0003; DEV-31..44, upstream-map, dan interfaces
    cocok dengan HEAD. Celah dokumen: D-1..D-9.
- Pengamatan untuk ORCH: `tabSessions` oracle 0 di akhir lensa A dan C; lensa D sempat melihat 1 baris yang bukan
  miliknya lalu kembali 0. `socketio_auth_secret` (K-G2-9) tidak di-`DEL` reviewer karena reviewer lain masih memakai
  Redis 6320.

## 2. Daftar periksa per lensa

Kolom "Temuan" merujuk bagian 3. Status `checked` kecuali ditulis lain.

### Lensa A: acceptance M4 ujung ke ujung dan sapuan eksploratif keamanan Desk

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| A1 | Acceptance `SPEC.md:540-550` butir 1–3 vs `acceptance.md` dan plan 5.3; jalankan sendiri terhadap Karat pribadi dua proses | Butir 1–2 dipetakan ke spec nyata (`desk-user-limited` a–d dan e–h, `desk-realtime-two`, `desk-attach`, `desk-user-perm`, `desk-perm-nav`). Semua spec reach+www+desk (16 tes) terhadap Karat pribadi HEAD `39ba4b0` dua proses (18601/18701, `karat_m4r01`, `E2E_SUBMITTABLE="KT Submittable"`, `KARAT_MILESTONE=M4`): 16/16 lulus dalam 1,9 menit. Log B: 0 `Karat M1:`, 12 `/socket.io`, 2 getdoc; 12 baris `Karat M1:` log A semuanya dari probe reviewer. Butir 3 bergantung pada kebenaran registri: baris S-HTTP-21 (a) memuat pemicu yang salah untuk controller File (M4). Status "lulus bersyarat" (K-G4-5) tidak diubah | A-1 |
| A2 | Sapuan eksploratif Desk `user_limited` (Playwright, dua proses, skrip di scratch); rekam 501, 5xx khusus Karat, `Karat M1:`, galat konsol; oracle hanya aksi baca | `bin/sweep.cjs` 21 langkah di kedua sisi (oracle di bawah `oracle_lock_shared`, logout POST ber-CSRF): desktop, redirect `/app`, list, sidebar, menu list, report view (22 baris), form KT Simple/KT Types/KT Attach/KT Owned share, list File dan folder, KT Restricted, awesomebar, Link `ref_sub`. Identik (jumlah baris, lampiran, opsi Link, galat konsol 403 `getpage kt-restricted` ×2); beda hanya urutan awesomebar (upstream `utils/user.py:189` `list(set(...))`, nondeterministik di oracle sendiri). 501 = 0, 5xx = 0. Ekspor UI tidak di oracle (Access Log); selector toggle group-by/tags/notifikasi/menu user tidak cocok di kedua sisi, method-nya dibandingkan lewat API (`get_group_by_count`, `get_sidebar_stats`, `get_stats`, `get_notification_logs`: sama) | - |
| A3 | `user_perm` dan `user_perm2`: tidak ada dokumen bocor di list/count/group-by/sidebar stats/`search_link`/report view/export | `bin/cmp.py` 60 GET per user (limited, perm, perm2, website, Guest): 296 SAME, 4 DIFF, semuanya `rv_get_subquery` (field subquery `tabKT Restricted`: oracle 403, Karat 501; S-QUERY-03 (b) M7, fail-closed). SAME mencakup list/count/reportview/group-by, `get_sidebar_stats`, `get_stats`, `search_link` (termasuk `reference_doctype`, `ignore_user_permissions=1`, `query`), `search_widget`, `get_link_title`, getdoc/`get_docinfo` dokumen terlarang, API File, REST v1/v2. Sapuan Playwright `user_perm`/`user_perm2` identik. Ekspor CSV Karat `user_perm` KT Simple hanya `kt-simple-seed-1` dan `kt-m2-002`. Tanpa kebocoran | - |
| A4 | Website User dan Guest: `/desk`, `/app`, method `allow_guest` (E-19), `/files`, `/private/files`, halaman www | Guest (`/desk`, `/app`, `/login`, `/me`, `/message`, `/404`, `/files`, traversal `..`, `%2e%2e`, `%00`) SAME. Karat 501 untuk `/update-password`, `/contact`, `/about`, `/robots.txt`, `/sitemap.xml`, `/printview`, `/qrcode` (S-WWW-12) dan `login_via_token` (S-HTTP-02 M6). Website User: `/desk` 403, `/app` 301, `/me`, `/message`, `/private/files` 403, getdoctype/resource KT Public, getpage SAME, kecuali `/update-password` (oracle 200, Karat 501) yang ditautkan `/me` (`me.html:46`). E-19 GET Guest ke `logout`, `web_logout`, `send_login_link`, `get_logged_user`, `download_file` privat: 403 SAME. 11 method `allow_guest` tak terdaftar → Karat 501 S-HTTP-02 (M6), di luar alur Desk | A-2 |
| A5 | Lampiran ujung ke ujung `user_limited` (privat/publik, hapus, pratinjau) dengan `docinfo_update` ke browser kedua (proses kedua) | `bin/a5.cjs`/`a5b.cjs`: A `user_limited` 18601, B Administrator 18701. PNG privat dan PDF publik 200; B menerima `docinfo_update` add/update dan timeline 2 entri attached (sidebar B tidak berubah, sesuai `form.js:2448`). Pratinjau PNG `img`, PDF `object`/`iframe`; pemilik 200 dengan Content-Type benar; Guest privat 403, publik 200. `remove_attachment` 200; B menerima `docinfo_update` "Attachment Removed". Log bersih | - |
| A6 | Submit/cancel/amend KT Sub Hash `user_limited` dengan dokumen tertaut; `list_update`/`doc_update` di browser kedua | `bin/a6.cjs`: B menerima `list_update` dan `reportview.get`; submit → `doc_update`, B getdoc ulang, docstatus 1; cancel → 2; amend `ak7tidpja6-1` dengan `amended_from` benar. Dokumen tertaut: KT Submittable `KTS-00008` dan KT Ref Doc ber-`ref_sub`; cancel induk memanggil `get_submitted_linked_docs`, dialog "Cancel All Documents", `cancel_all_linked_docs` 200, keduanya docstatus 2, B menerima `doc_update`. `doc_viewers` tidak lintas proses (DEV-33, U6) | - |
| A7 | Syarat E-15 pada sapuan penuh di luar suite: nol 501, nol `Karat M1:`, nol 5xx khusus Karat | **unchecked**. Sapuan A2/A3/A5/A6 dan E2E: nol 501, nol 5xx khusus Karat, nol `Karat M1:`. Tetapi tombol Desk "Optimize" di form File (gambar raster milik `user_limited`) memberi 501 dan `Karat M1: execute_doc_method File.optimize_file (controller)` (A-1). 501 lain memakai masukan rekayasa atau path di luar Desk dan terdaftar: S-QUERY-03 (b) M7, S-HTTP-21 (`File.unzip` lewat `run_doc_method`: oracle 403, Karat 501), S-WWW-12, S-HTTP-02. 5xx tiruan oracle (E-18): `get_list` filter child KT Restricted 500 MySQLdb 1054 di kedua sisi; File `file_url` `...?x` 500 FileNotFoundError (oracle tidak diuji, tulisan) | A-1 |
| A8 | Tepi izin: DocShare (`kto-admin-4`, `ktt-shared-1`), `if_owner`, permlevel 1/2 di form, field mask (A-6 sudah diputuskan DEV-45, tidak dilaporkan ulang) | `cmp2.txt`: 235 SAME; 13 DIFF semuanya dokumen E2E `5c93271bvf` dari `desk-slice` di DB Karat (count 47 vs 46) dan urutan seri ber-count sama di `get_group_by_count`. getdoc, `frappe.client.get`, REST untuk `kto-admin-1..4`, `kto-limited/perm`, `ktt-shared-1`, `ktt-001`, `kt4-validate-1`, `ktv-seed-1` SAME untuk keempat user. Permlevel 1/2 (KT Simple `secret_note`, KT Validate level1/level2, KT Validate Row) di reportview/get_list/get_value/filter/order_by/group-by/searchfield SAME; `hidden_amount` pl2 tersembunyi di form kedua sisi | - |
| A9 | Siklus sesi: login/logout/kedaluwarsa, campuran API key dan cookie, CSRF POST Desk, socket sesudah logout (U6 diketahui) | `sess.txt`, `csrf_form.py`: 17 kasus SAME (login API, boot `/desk` membuat CSRF, POST tanpa/salah CSRF 400, CSRF benar lewat header/form/multipart/query 200, cookie + token tanpa CSRF 400, cookie + token user lain GET → user cookie, token salah/user nonaktif 401, Authorization rusak diabaikan, GET logout 403, POST logout 200, sid lama 401 SessionExpired, sid palsu 401). Socket sesudah logout tidak diuji (U6). Kedaluwarsa: `www-session-expired.spec` lulus | - |
| A10 | Kewajaran performa jalur Desk `user_limited` vs oracle (catat bila Karat > 2× lebih lambat) | `perf.txt`, c=1, 20 sampel sesudah 3 pemanasan, biner release `/mnt/.../karat-release`: p50 boot `/desk` 11,4 vs 22,3 ms; getdoctype 2,5 vs 5,2–5,8; `reportview.get` 3,0 vs 7,0; `get_count` 2,6 vs 5,8; getdoc 6,7–7,4 vs 15,0–16,9; `search_link` 4,9 vs 7,9; `group_by_count` 2,6 vs 6,6. Rasio 0,39–0,62×; debug ±0,8–1,2×. Tidak ada titik > 2×. Load ±6 | - |

### Lensa B: kode gelombang 4 (G3-fix, G4) dan kandidat G4

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| B1 | `file/pdf.rs` dekoder (Flate+predictor, AHx, A85, RL, LZW, rantai ≤ 16, batas pypdf `Configuration`): tanpa panic/overflow, batas sebelum alokasi, `LimitReachedError` setara pypdf, 417 fail-closed | **unchecked**. Fuzz mutasi 90 dtk, 1,25 juta iterasi (overflow-checks): 0 panic, iterasi terlama 5 ms. Batas `cols`, `colors`, `rowlen`, `rl_bomb`, `lzw_bomb`, `a85z_work`, rantai > 16: pesan `LimitReachedError` identik byte demi byte dengan pypdf 6.21.4. Batas keluaran Flate/RL/LZW sebelum alokasi (RSS puncak 75,6/77,7 MB); A85 `z` baru dihentikan pemeriksaan kerja sesudah alokasi (RSS 412 MB untuk 68 KB, pypdf sama). Tidak lulus karena B-2 (regresi `df5b7ec`) | B-2 |
| B2 | Pemindai PDF linear: sampah di antara objek, `(` tak seimbang, `stream` di luar objek menyembunyikan objek ber-`/JS` (negatif palsu keamanan); bukti PDF buatan terhadap pypdf container | **unchecked**. Tujuh PDF buatan: pypdf True, Karat false (`(` tak seimbang, `stream` lepas, objek `/JS` di dalam data stream lain lewat xref, object stream ber-`/Type` tak langsung, `(` dan `stream` di isi object stream). Unggah end-to-end ke Karat pribadi: c4/c5/c7 diterima 200 (c1 ditolak 417). DEV-36 tidak menyebut negatif palsu; klaim fail-closed `/ObjStm` bisa dilewati | B-1 |
| B3 | Port soup iteratif (perbaikan C-1) dan butir C5 review G3: paritas bs4 html.parser untuk HTML bersarang/rusak, tanpa ledakan kuadratik (20.000 tingkat), tanpa panic | **unchecked**. Tanpa panic: 20.000 kasus acak dan sarang 80.000 tingkat. Diferensial 600 kasus vs bs4 4.13.5: 93 beda, semuanya DOCTYPE (sufiks `\n`) atau `<![CDATA[` (B-5); script/style hasil ekstraksi tidak pernah beda. Kuadratik vs bs4 linear (B-4): `<div>x`×80.000 39 dtk (bs4 1,8 dtk); `<div>`×80.000 tanpa teks 7,7 ms (perbaikan C-1 benar) | B-4, B-5 |
| B4 | 413 nginx `client_max_body_size`: Content-Length dan chunked, batas tepat 50 MiB, header/body sama, `Connection: close` | **unchecked**. Content-Length 52428801 → 413 body 176 B identik nginx dengan `Connection: close`; 52428800 tidak kena (batas tepat benar); 51 MiB dengan/tanpa `Expect: 100-continue` 413/176 di kedua sisi. Jalur chunked tidak setara: chunked 51 MiB dengan `max_file_size` bawaan → oracle 413 nginx, Karat 413 werkzeug (B-3). Beda keep-alive/close jalur werkzeug pra-ada | B-3 |
| B5 | `serve_typed` multi-range `multipart/byteranges` (B-1 G3): boundary, Content-Type/Content-Range per bagian, range tunggal/tumpang tindih, HEAD | 8 spesifikasi Range (multi, tumpang tindih, tunggal, `0-0,-1`, jumlah > ukuran, tak sah, kosong) dengan GET dan HEAD di `/files/kt4-public.txt` dan `/private/files/kt4-limited.txt`: sama sesudah boundary dinormalisasi; sisa beda urutan header, `Connection`, reason 416 (pra-ada) | - |
| B6 | L1 form meta berkunci kanonik (D-1 G3, DEV-22) dan `singles.rs` berkunci nama yang diminta; cache lain berkunci nama dari klien | getdoctype 2×10.240 varian `kt simple`: RSS +0,9 lalu +0,3 MB (tidak tumbuh); `/api/resource` 10.240 varian +0,06 MB. `singles.rs` berkunci nama yang diminta, tetapi semua pemanggil memakai nama konstan/internal; `get_single_value` klien lewat `value_cache` per transaksi. `estimate_count` dan kolom skema tanpa pertumbuhan | - |
| B7 | `sanitized_dict` (A-2 G3), metadata Error Log; `csv_decimal_sep` kosong; `export_query` tanpa `fields` | `sanitized_dict` = `utils/logger.py:sanitized_dict` (peka huruf, top-level, urutan terjaga), `get_error_metadata` `http_request`; `csv_decimal_sep` kosong = `get_csv_bytes` (`if decimal_sep:`); escape formula sebelum decimal sep; tanpa `fields` → `KeyError 'fields'` (`reportview.py:_export_query` 516) | - |
| B8 | `image.rs:pil_mode_not_jpeg_writable` (G4): paritas mode PIL (I;16, I;16B, LA, P transparan, CMYK, 1-bit), IHDR rusak tanpa panic | **unchecked**. Vs Pillow 13.0.0 (strip_exif_data upstream in-memory) dan crate `image` 0.25.10: sama untuk I;16 (OSError), P+tRNS, LA, 1-bit; IHDR rusak aman (`get()`). Beda: PNG L/RGB ber-tRNS dikomposit ke putih oleh Karat, PIL membukanya L/RGB tanpa alfa (B-6). JPEG CMYK disimpan RGB (DEV-35) | B-6 |
| B9 | ExcType `PyPdfError`/`LimitReachedError` dan pesan; `interfaces.md` bagian 14 sesuai HEAD | `PyPdfError(Exception)` dan `LimitReachedError(PyPdfError)` modul `pypdf.errors`; tujuh pesan sama persis dengan `filters.py:99/223/257/263/491/958/977` dan `_codecs.py:263` (diferensial 8 PDF). 34 path/fungsi bagian 14 ada di `39ba4b0`; `oracle-methods.json` 29 method | - |
| B10 | Diff produksi `2104d06..HEAD`: unwrap/expect/unsafe, TODO tanpa issue, hardcode tak terdaftar | `scanprod.py` atas baris tambahan `crates/` (di luar `#[cfg(test)]`/`tests/`): tanpa `unwrap()`/`expect()`/`unsafe`/`TODO`/`todo!`/`unimplemented!`/`panic!`/`unreachable!`; tanpa hardcode baru; komentar STUB hanya label ulang S-DESK-03 (1)/(2), S-WWW-02 terdaftar | - |

### Lensa C: integritas harness dan CI sesudah gelombang 4 dan G4

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| C1 | `sio.rs` CONNECT diulang untuk galat transport oracle: hanya `TypeError: fetch failed`, tidak menyamarkan kegagalan Karat atau penolakan sah; percobaan terbatas dan tercatat | Lulus. `sio.rs:732-733` hanya mengulang `ConnectRejected` ber-"TypeError: fetch failed", yang hanya keluar dari catch `authenticate.js:authenticate_with_frappe`. Teks penolakan Karat tetap (`server.rs:89` `LOOKUP_REJECTED`, `auth.rs:19-29`). Maks 3 percobaan, jeda 300 ms, tercatat di stderr; uji `sio_client.rs:693` | - |
| C2 | dbdiff bukti nama hash seluruhnya angka (`full_timed_digit_evidence`, `add_timed_digit_evidence`) dan aturan tabError Log (DEV-37): uji mutasi | Lulus. M1 (`TIMED_NAME_MIN_VOTES=1`), M2 (`SLACK=20000`), M5, M6 menggagalkan uji; M3 (pengurangan token literal sisi lain dihapus) lolos, tetapi hanya menimbulkan gagal palsu (catatan). Peluang kebetulan 5/32768 (`TS_PREFIX_PERIOD=32^3`). Aturan tabError Log hanya memasker isi error dan fingerprint (DEV-37) | - |
| C3 | `read/bench/points` dan `points_limited` menjadi reset: cakupan tetap di CI berpemulihan; tanpa flake tersembunyi | Lulus. Log CI run 5 menunjukkan keduanya jalan dengan reset dan segmen dbdiff sebelum reset. Urutan 20 baris pertama KT Simple di `karat_pristine` identik untuk name/creation/modified; langkah shared lain tanpa `order_by` tidak berkelas flake sama | - |
| C4 | Opsi `forbid` (G3-fix-h): tanpa berhenti dini, `check_arrivals` per sisi, validasi bentuk; 8 langkah benar-benar menguji ketiadaan event | Validasi bentuk (`scenario.rs:1210-1244`) dan tanpa berhenti dini (`sio.rs:815-821`) benar. Enam langkah sahih (event terlarang dipicu pemicu). Dua langkah `forbid [doc_viewers]` `desk/limited/realtime_doc` #2/#4 tidak menguji apa-apa: `doc_viewers` lahir di fase subscribe, sebelum jendela pengamatan (uji mock scratch) | C-1 |
| C5 | Penjaga seed (`KIND_SEED`, `seed-docs.txt`, `global-setup.ts`): mendeteksi tulisan seed, tanpa positif palsu, regenerasi terdokumentasi, tidak bisa dilewati | Tulisan `name\|modified` 32 tabel seed terdeteksi; tanpa positif palsu; prosedur regenerasi di `docs/difftest.md:53` (tidak dijalankan CI). Bisa dilewati tulisan seed tanpa `modified` (`_liked_by`, `_comments`, `_user_tags`) dan tabel fixture/konfigurasi di luar daftar (C-3); `CI=1` mematikan penjaga Playwright tanpa bukti jendela (C-4) | C-3, C-4 |
| C6 | `ci.sh` process group dan trap, pasangan `rust‖e2e-oracle` dan `difftest‖e2e-karat`: propagasi gagal, log, pembersihan SIGTERM/INT, `history.tsv`, `CI_SERIAL` | Lulus. `ci-parallel-test.sh` di salinan: 55/0 (paralel, propagasi tanpa menular, `CI_SERIAL`, `kill -TERM` seluruh group, trap EXIT anak, exit 143); mutasi tanpa `set -m` gagal 4. Penanda `oracle-restored`/`oracle_dirty` benar; satu baris `history.tsv` per tahap | - |
| C7 | `e2e-karat.sh` pemilihan H9 (`h9_two_process_selected` lewat `--list`): run penuh tidak pernah melewati H9 | Lulus. Tanpa argumen langsung return 0 (log B wajib); `--list` gagal dianggap terpilih; `stage_e2e-karat` memanggil skrip tanpa argumen; `ci-e2e-report-test.sh` 26/0 | - |
| C8 | `oracle_methods.rs` (audit G12): `registry()` mengikuti `main.rs`, tidak bisa lulus palsu, 29 method | Lulus. `KARAT_STUB_GATE=M4` 4/4; suntikan negatif (methods kosong, method tak terdaftar) gagal; uji drift mencocokkan 5 register `main.rs:91-107` (batas: hanya baris berakhiran `::register(&mut reg);`, catatan) | - |
| C9 | Perubahan spec S16: daftar izin `watchErrors` tepat, tes i hanya di run berpemulihan, `recordMethods`, salinan `read/desk_5xx` mempertahankan asersi asal | Lulus. 10 langkah yang dihapus `8d1f288` sama persis dengan `read/desk_5xx/*`; tes i hanya bila `RESTORED_RUN`; `recordMethods` terpasang; daftar izin tepat kecuali `www-session-expired` ≤ 1 (tercatat) | - |
| C10 | Ketegasan `KARAT_MILESTONE=M4`: H5, H9, aturan 7–9, spec `@M4` menggagalkan tahap (suntikan negatif di salinan) | Aturan 7 tegas di M4 (gagal), laporan di M3; blok H9 asli: M4 rc=1, M3 rc=0, log bersih rc=0; `run-tagged.sh` satu run bergerbang; H5 dicakup uji. Celah: H5 bisa dimatikan diam-diam lewat env (C-2); blok tegas H9 tanpa uji otomatis (C-5) | C-2, C-5 |
| C11 | Kebersihan sesi: `Side.sessions` me-logout semua sid; `gen-data.spec.ts`; `tabSessions` 0 sesudah suite | Lulus. `Side.sessions`/`teardown_logout` me-logout semua sid non-Guest (termasuk skenario Guest, `51d845e`); `gen-data.spec.ts` kini `afterEach` logout (`58f7fa7`); `tabSessions` oracle 0 | - |

### Lensa D: dokumen, registri, DEV, kesiapan laporan Gate 2

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| D1 | `docs/stubs.md` 67 baris: STUB di kode cocok dengan Lokasi; Kelas; jangkar sah; 13 pengecualian biaya = ADR 0003; tanpa baris basi | D-4 57, diam 6, D-4+diam 4; 13 pengecualian (S-HTTP-13/19/21, S-WWW-09, S-BOOT-29, S-META-09, S-QUERY-05/08, S-DOC-13/15/20, S-DESK-03/06) sama persis dengan ADR 0003. `stub_registry` `KARAT_STUB_GATE=M4` 13/13. Setiap path/fungsi Lokasi ada di HEAD; setiap `STUB <ID>` di `src/` di berkas Lokasi. Satu teks salah (S-HTTP-02) | D-2 |
| D2 | `docs/deviations.md` DEV-31..44: teks cocok dengan perilaku (cek acak); celah nomor (DEV-26, DEV-38) terdokumentasi; "Bug upstream yang ditiru" | Semua identifier DEV-31..44 ada di HEAD; cek langsung DEV-32, DEV-39, DEV-41, DEV-42 sesuai teks. Celah DEV-26 terdokumentasi, DEV-38 tidak (D-3). Bagian "Bug upstream yang ditiru" digantikan K-G4-1 (DEV-45); daftar jalurnya kurang (D-1) | D-1, D-3 |
| D3 | `docs/upstream-map.md` baris M4: path Karat ada, fungsi upstream ada di reference | 41 baris M4, 542 token path: semua path Karat ada; semua path upstream ada (rujukan pihak ketiga bs4/pypdf memang di luar frappe). Perubahan gelombang 4 tercatat | - |
| D4 | `docs/m4/interfaces.md` bagian 11–14 vs signature HEAD | Nama bagian 11.1–11.4 diperiksa skrip; bagian 12–14 manual (`pdf_contains_js`, `MetaCache::set_form`, `EpochMap::len`, `CLIENT_MAX_BODY_SIZE`, `serve_typed`, ExcType pypdf, `CONNECT_TRANSIENT_ATTEMPTS`, `full_timed_digit_evidence`, `KIND_SEED`, `RealtimeStep.forbid`, `logout_session`, fungsi grup `ci.sh`, `h9_*`, `seedDigests`, `RESTORED_RUN`, `oracle_methods`): sesuai | - |
| D5 | `docs/m4/acceptance.md` dan plan 5.3: setiap butir terpetakan ke skenario/spec yang lulus di CI G4 | Semua skenario plan 5.3 ada dan berlabel M4, kecuali `desk/realtime/doc_viewers` yang tidak pernah dibuat (D-4). Spec E2E `@M4` ada; CI G4 run 5 e2e 16/16 dua target, difftest 527 lulus; tahap cepat `39ba4b0` `20261212T204022Z` lulus. Acceptance 3 lulus bersyarat (K-G4-5); 4 angka indikatif G3; 5 milik S18 | D-4 |
| D6 | Tabel E-15 (plan 4.3) keadaan akhir; teks E-16..E-19 dan E-21; data E-20 | Tabel E-15 konsisten (4b tegas sejak G4; 2/3/4 bawaan M4 sesudah S18a). E-16/E-17/E-19/E-21 ada di U2; E-17 dan E-19 diverifikasi langsung (GET `logout`, `web_logout`, `upload_file`, `send_login_link`, `reset_password`, `update_password`, `oauth2.get_token` 403 di kedua sisi). Data E-20 cocok dengan K-G4-3. Basi: angka E-18 di U2 (D-5) dan `bench.md` bagian 8 (D-6). Daftar 5xx tiruan dihitung ulang: 534/143 | D-5, D-6 |
| D7 | Kesiapan `CHANGELOG.md`: FR M4 vs SPEC; FR lingkup M4 yang belum diimplementasi atau tidak tercatat | Belum ada bagian M4 (tugas S18). FR M4: FR-DESK-1..6, FR-API-6..8, FR-RT-1..4, controller File (`SPEC.md:410`); tidak ditemukan FR M4 yang belum diimplementasi. FR-API-8 diverifikasi; FR-API-6 sebagian dengan DEV-39; rename controller File M7 (S-DOC-12). `get_filter_dashboard_data` tidak dipanggil JS Desk | - |
| D8 | `docs/m4/decisions.md`: K-* tidak saling bertentangan; riwayat revisi plan | K-G4-1..8 memperluas K-G3-12 tanpa bertentangan; DEV-45 di tabel alokasi; riwayat revisi 13 Des ada. Riwayat revisi tidak punya entri K-G2-1..9 dan K-W3-1..9 padahal teks plan bertentangan (D-7). Catatan kebijakan Gate 2: DEV-25/42/45 fail-safe, U6 meniru kebocoran nama lewat `list_update` (DEV-38 cadangan) | D-7 |
| D9 | `todo_registry`, `docs/deps.md` vs `Cargo.lock`, `THIRD_PARTY_NOTICES.md` | `todo_registry` 2/2, `deps_registry` 1/1, `cargo deny --offline check licenses bans sources` ok; `Cargo.lock` gelombang 4 hanya +1 (`flate2` langsung, `deps.md:29`); LICENSE Frappe verbatim. Port kode non-Frappe M4 belum tercatat (D-8) | D-8 |
| D10 | Fakta untuk pembaruan Status `CLAUDE.md`: yang salah atau basi | Status masih M3 (82 baris stub, DEV-1..25/27..30, E-1..E-15, gerbang bawaan M3, port tanpa 8023, aturan paralel M3-D18). Fakta fixture v4 benar (`verify-v4.sql` 92 cek). Arahan handoff-wave4 bagian 9 untuk `CLAUDE.md` tidak menyebut DEV-38 cadangan dan DEV-45 | D-9 |

## 3. Temuan

Kolom: putusan verifikasi, severity, milestone, pemilik, perutean. Bukti lengkap diringkas; data mentah reviewer ada di
`/tmp/claude-1001/s/655688306844/scratchpad/m4-review-g4/{A,B,C,D}/` (progress.md, korpus, alat).

| ID | Judul | Butir | Putusan | Severity | Milestone | Pemilik | Perutean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A-1 | Tombol Desk "Optimize" form File (controller File, M4) dijawab 501 `Karat M1:`; pemicu S-HTTP-21 (a) salah untuk `File.optimize_file` | A7 | CONFIRMED | **major** | M4 | G4-fix | G4-fix |
| A-2 | S-WWW-12 mencap `/update-password`, `/printview`, `/qrcode` "Permanen (`SPEC.md:74`)", bertentangan dengan riset (M5/M6/M7); `/me` menautkan `/update-password` yang 501 | A4 | CONFIRMED | minor | M4 | G4-fix | G4-fix (+ S18 butir Gate 2 bila U3 diperluas) |
| B-1 | Pemindai PDF linear meloloskan PDF ber-`/JS` yang ditolak pypdf (negatif palsu keamanan; fail-closed `/ObjStm` bisa dilewati) | B2 | CONFIRMED | **major** | M4 | G4-fix | G4-fix |
| B-2 | DoS CPU kuadratik di `pdf_contains_js`: `StreamDict::parse` diulang untuk setiap `stream` dari `obj_start` tetap | B1 | CONFIRMED | **major** | M4 | G4-fix | G4-fix |
| B-3 | Body chunked > 50 MiB dengan `max_file_size` bawaan dijawab 413 werkzeug, bukan 413 nginx | B4 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| B-4 | Port soup kuadratik terhadap kedalaman (`end_data`, `soup_endtag`), bs4 linear | B3 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| B-5 | Paritas soup: Doctype tanpa sufiks `\n` bs4 dan `<![CDATA[...]]>` menjadi komentar | B3 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| B-6 | `strip_exif_data` mengomposit PNG L/RGB ber-tRNS ke putih, PIL membukanya L/RGB tanpa alfa | B8 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| C-1 | `forbid [doc_viewers]` `desk/limited/realtime_doc` #2/#4 tidak bisa melihat `doc_viewers` (lahir di fase subscribe) | C4 | CONFIRMED | minor | M4 | G4-fix | G4-fix |
| C-2 | H5 bisa dimatikan diam-diam di gerbang M4 lewat `DIFFTEST_KARAT_LOG=0`, `history.tsv` tetap "tegas" | C10 | CONFIRMED | minor | M4 | S18 | S18 (`ci.sh`); bagian `karat-difftest` opsional G5/G4-fix |
| C-3 | Penjaga seed buta terhadap tulisan seed tanpa `modified` dan tabel fixture/konfigurasi di luar daftar | C5 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| C-4 | `CI=1` mematikan penjaga Playwright dan menyalakan tes i tanpa bukti jendela/pemulihan | C5 | CONFIRMED | minor | M7 | G4-fix | M7 hardening |
| C-5 | Ketegasan H9 di gerbang M4 tidak dicakup uji otomatis | C10 | CONFIRMED | minor | M4 | S18 | S18 (`ci-e2e-report-test.sh`); ekstraksi `h9_verdict` di `e2e-karat.sh` lewat G5/G4-fix |
| D-1 | Daftar jalur DEV-45 melewatkan `frappe.client.get_value` (v1/v2), `/api/v2/document`, `reportview.get_list`: nilai ber-mask bocor lewat alias | D2 | CONFIRMED | **major** | M4 | G4-fix | G4-fix (bersama K-G4-1) + S18 (GHSA) |
| D-2 | S-HTTP-02 menyebut `frappe.desk.listview.get_filter_dashboard_data` (tidak ada); yang benar `frappe.desk.reportview.get_filter_dashboard_data` | D1 | CONFIRMED | minor | M4 | G4-fix | G4-fix |
| D-3 | Celah DEV-38 (cadangan U6) tidak didokumentasikan; arahan `CLAUDE.md` handoff-wave4 melewatkan DEV-38 dan DEV-45 | D2 | CONFIRMED | minor | M4 | G4-fix | G4-fix (`deviations.md`) + S18 (`CLAUDE.md`, laporan) |
| D-4 | Plan 5.3 baris 2c merujuk `desk/realtime/doc_viewers` yang tidak pernah ada | D5 | CONFIRMED | minor | M4 | S18 | S18 |
| D-5 | Teks sumber E-18 di U2 memakai angka lama ("7 dari 17 file `desk/`") | D6 | CONFIRMED | minor | M4 | S18 | S18 |
| D-6 | `docs/bench.md` bagian 8 bertentangan dengan hasil G3 bagian 7 (T1 c=1, p99 getdoc) | D6 | CONFIRMED | minor | M4 | S18 | S18 (S18b) |
| D-7 | Riwayat revisi plan tidak memuat K-G2-1..9 dan K-W3-1..9 | D8 | CONFIRMED | minor | M4 | G4-fix | G4-fix |
| D-8 | `THIRD_PARTY_NOTICES.md` tidak mencatat port M4 dari kode non-Frappe (bs4, CPython, pypdf/PDFsharp) dan tabel `py_mimetypes.json` | D9 | CONFIRMED | minor | M4 | G4-fix | G4-fix (minimal data) + keputusan ORCH (port kode) |
| D-9 | Status dan Perintah `CLAUDE.md` basi untuk penutupan M4 | D10 | CONFIRMED | minor | M4 | S18 | S18 (S18b) |

### Rincian per temuan

**A-1 (major).** `crates/karat-desk/src/rest/mod.rs:doc_attr` menjawab `NotImplementedError` "execute_doc_method
{dt}.{method} (controller)" untuk setiap atribut DocType berstatus bukan Plain; File berstatus Ported, tetapi tidak ada
controller yang mengisi `DocController::methods()` (`controller.rs` default `&[]`). Upstream
`frappe/core/doctype/file/file.py:File.optimize_file` (1058-1089) di-whitelist; `file.js:24-28` menampilkan tombol
"Optimize" untuk berkas raster `file_size > 0` dan `:119-121` memanggil `frm.call('optimize_file')` (POST
`run_doc_method`), satu-satunya `run_doc_method` dari form File. `SPEC.md:410` menjadwalkan controller File di M4, dan
`optimize_image` sudah ada (`image.rs`, DEV-35), jadi pemicu S-HTTP-21 (a) ("Desk dan DocType fixture tidak memakai
method itu", jangkar M6 `SPEC.md:404-412`) salah untuk File. Verifikasi (Karat pribadi `karat_m4r20`): GET
`run_doc_method dt=File dn=kt4-file-pixel method=optimize_file` token `user_limited`: oracle 403 PermissionError "Not
allowed via controller permission check", Karat 501; `unzip`/`get_content`: oracle 403 "Function
frappe.core.doctype.file.file.<x> is not whitelisted", Karat 501; atribut tak ada: oracle 500 AttributeError, Karat 501;
`save`: 403 identik. Unggah PNG milik `user_limited` lalu POST `docs=<doc>` seperti `frm.call`: 501. Fail-closed, bukan
bug keamanan, tetapi beda nyata di jalur Desk user biasa (syarat E-15 pada sapuan penuh). Saran: port
`File.optimize_file` (urutan upstream: `has_permission(write, throw)` → folder TypeError → `validate_file_url_matches_record`
→ hanya gambar lokal non-SVG → `optimize_image` → `save_file(overwrite)` → `save`), atribut kelas File yang tidak
di-whitelist dijawab 403 seperti `is_whitelisted`, skenario baca/tulis, E2E, dan teks S-HTTP-21 (a).

**A-2.** `docs/stubs.md` S-WWW-12 memasukkan "TemplatePage lain (mis. `/about`, `/printview`, `/studio`, `/flow`,
`/robots.txt`)" ke "Permanen (`SPEC.md:74`)"; DEV-31 juga mencontohkan `/printview`. Riset `www.md` 5.2/5.3 memetakan
`/printview` dan `/printpreview` ke M6 `SPEC.md:361` (FR-DESK-13), `/update-password` ke M5 `SPEC.md:357` (FR-DESK-9),
`/qrcode`, `/third_party_apps`, `/complete_signup` ke M7 `SPEC.md:81`. Daftar permanen U3 tidak memuat TemplatePage itu.
Bantahan terkuat (tabel ID stub ORCH decisions.md menulis S-WWW-12 "Path website di luar daftar M4-D7" → Permanen) tidak
menutup temuan karena `SPEC.md:74` ("Modul website: web page, web form, portal") tidak mencakup print view HTML
(`SPEC.md:66`, FR-DESK-13) dan 2FA/OAuth ("Ditunda ke M7, bukan ditolak"). Baris Permanen tidak pernah ditahan
`stub_registry` (aturan 5), jadi fitur ber-FR tidak terjadwal. Verifikasi (GET, token `user_limited`, tanpa sesi):
`/update-password` oracle 200, Karat 501; `/printview` 200/501; `/printpreview` 500/501; `/qrcode` 403/501;
`/third_party_apps` Guest 403 token 200/501; `/complete_signup` 200/501; `/about` 301/501. Saran: pecah S-WWW-12 per
bagian seperti `www.md` 5.3 dan sisakan Permanen hanya untuk daftar U3; ganti contoh DEV-31.

**B-1 (major).** `crates/karat-doc/src/file/pdf.rs:scan` memindai linear, bukan lewat xref: `skip_string` berjalan sampai
EOF bila `(` tak seimbang; kata kunci `stream` di mana pun dilompati sampai `endstream` berikutnya; data stream non-ObjStm
tidak dipindai; `StreamDict::is_objstm` hanya mengenali `/Type` nama langsung; di pemindaian bersarang `(` atau `stream`
sampah menyembunyikan sisa isi object stream. Korpus reviewer (pypdf 6.21.4 = `frappe/utils/pdf.py:pdf_contains_js` di
container oracle, `python -I`): c0 bersih False/false; c1 `/JS` langsung True/true; c2 `junk ( unbalanced` di antara objek,
c3 `stream` lepas sebelum objek JS, c4 objek 6 `/JS` di dalam data stream objek 5 (xref menunjuk ke dalamnya), c5 object
stream ber-`/Type 9 0 R` (objek 9 `/ObjStm` di object stream lain), c6 `( ` di isi ObjStm Flate, c7 `stream ` di isi
ObjStm: pypdf True, Karat false. Unggah ke Karat pribadi: c1 417, c4/c5/c7 200. Kelas c2/c3 ada di handoff-wave4 bagian 8
butir 5 sebagai kandidat; c4–c7 teknik baru, dan c5 mematahkan invarian DEV-36. Severity disamakan dengan review G2 C-3
dan review G3 B-4 (major M4). Saran minimum fail-closed untuk M4: string mencapai EOF, `stream` di luar objek atau dengan
kamus tak terbaca, `stream`/`endstream`/`obj`/`/ObjStm` di isi object stream, `/Type` tak langsung, dan pola `n g obj` di
data stream non-ObjStm (kelas overlap c4) dijawab `Fail::Unsupported`; golden c2–c7 dari pypdf; perbarui DEV-36.
Pemindai per objek dari xref tetap M7 (`interfaces.md` bagian 14).

**B-2 (major).** `pdf.rs:scan` hanya memperbarui `obj_start` pada kata kunci `obj`, tetapi cabang `stream` memanggil
`StreamDict::parse(&b[obj_start..i])` untuk setiap `stream`; dengan kamus tak tertutup (`[`, `<<`) `skip_value` memindai
seluruh region, total O(n²). Sebelum `df5b7ec` (G3-fix) cabang `stream` hanya `find("endstream")`, jadi regresi gelombang
4. Berkas `1 0 obj << /K [ ` + `stream\nendstream\n`×n (release): n=8000 0,29 dtk, 16000 1,14, 32000 4,60, 64000 18,4
(empat kali per penggandaan); ekstrapolasi 25 MB ±2,7 jam. pypdf menolak dalam ≤ 0,5 dtk ("startxref not found").
Unggah 1,09 MB lewat HTTP ke Karat debug: 200 sesudah 117,9 dtk sambil menahan thread blocking; `save_file` sudah
membuka transaksi lewat `ctx.db` (lookup `content_hash`), jadi satu koneksi pool ikut tertahan (pembacaan kode). Sekelas
dengan bom dekompresi review G2 C-1. Saran: `obj_start` menjadi `Option` yang diambil pada `stream` pertama dan dihapus
pada `endobj`; uji waktu 2 MB.

**B-3 (M7).** `crates/karat-http/src/pipeline.rs:run` menetapkan `read_limit = min(limit, 50 MiB)` dan `nginx_first =
limit > 50 MiB`; dengan `max_file_size` bawaan 25 MiB body chunked 51 MiB gagal di 25 MiB dan dijawab
`werkzeug::too_large`, padahal tabel di `nginx.rs:14` menjanjikan 413 nginx. Oracle: chunked 53.477.376 byte → 413 nginx
176 byte `Connection: close`; 31.457.280 → 413 werkzeug (sama dengan Karat). Desk mengunggah dengan Content-Length; kedua
sisi menolak. Saran M7: teruskan menghitung sampai 50 MiB/EOF tanpa menyimpan, lalu pilih 413 nginx atau werkzeug.

**B-4 (M7).** `crates/karat-desk/src/www/env.rs` `soup::end_data` menjalankan `stack.iter().any(pre|textarea)` per simpul
teks dan `soup_endtag` `stack.iter().any(name)` per tag penutup: kuadratik terhadap kedalaman; bs4 memakai
`preserve_whitespace_tag_stack` dan `open_tag_counter` (O(1)). `<div>x`×40000 6,52 dtk vs bs4 0,87; `<div>`×n+`</p>`×n
n=40000 3,31 vs 0,61. Masukan dari Website Settings (hak tulis Website/System Manager), dirender di `/login` Guest. Saran
M7: penghitung `preserve_depth` dan `open_count`.

**B-5 (M7).** `soup` menulis `Kind::Doctype` tanpa sufiks `\n` milik bs4 `Doctype.SUFFIX` dan menjadikan
`<![CDATA[...]]>` komentar palsu (bs4 di Python 3.14.8: `CData`). `'<!DOCTYPE html><p>x</p>'` bs4 menambah `\n`;
`'&nbsp</script>&<![CDATA[x]]>'` bs4 `<![CDATA[x]]>`, Karat `<!--[CDATA[x]]-->`. Diferensial 600 kasus: 93 beda, semuanya
dua kelas ini. Eksotis (HTML footer Website Settings ber-DOCTYPE/CDATA). Saran M7: sufiks dan simpul CData, golden dari
oracle.

**B-6 (M7).** `crates/karat-doc/src/file/image.rs:strip_exif_data` mengomposit semua `DynamicImage` yang `has_alpha()`;
crate `image` memasang `png::Transformations::EXPAND`, sehingga PNG gray/RGB ber-tRNS menjadi LumaA8/Rgba8 lalu putih.
Upstream `frappe/utils/image.py:strip_exif_data` hanya mengomposit mode PIL RGBA/LA/P; PIL membuka gray+tRNS sebagai L dan
RGB+tRNS sebagai RGB. `gray8_trns.png`: PIL JPEG L px (11,194), Karat Rgb8 [239,...]; `rgb8_trns.png`: PIL (31,20,18),
Karat [255,246,229]. DEV-35 hanya menulis "mode beralfa dikomposit ke putih". Pemicu eksotis (PNG ber-eXIf dan tRNS
bernama `.jpg`). Saran M7: tentukan komposit dari mode PIL (IHDR), atau cantumkan di DEV-35.

**C-1.** `crates/karat-difftest/src/sio.rs:observe` (785-792) meng-emit setiap subscribe (termasuk `doc_open`/`doc_close`)
lalu tidur `subscribe_gap`, baru `let start = socket.event_count();`; `check_arrivals` dan perbandingan antarsisi hanya
membaca `events[start..]`. Upstream `realtime/handlers.js` mengirim `doc_viewers` hanya dari `doc_open`, `doc_close`, dan
disconnect (`notify_subscribed_doc_users`), jadi pemicu PUT #2/#4 `desk/limited/realtime_doc` tidak pernah menghasilkannya:
`forbid: [doc_viewers]` hanya bisa melihat event itu bila loopback `has_permission` lebih lama dari jeda subscribe (balapan
waktu). Bukti: mock `tests/sio_client.rs` yang menjawab `doc_open` dengan `doc_viewers` sebelum pemicu; langkah `forbid
[doc_viewers]`, `require [list_update]` LULUS. Koreksi verifikator: regresi skip-self tidak lolos CI seluruhnya karena
`karat-realtime/tests/two_process.rs:440-442`; tetapi asersi skenario berlabel K-G3-7 tidak menangkap apa pun. Saran:
`forbid` (dan `expect_none` bila perlu) diperiksa sejak sebelum emit subscribe pertama; `require` dan perbandingan tetap
dari `start`; uji mock negatif dan positif.

**C-2.** `scripts/difftest.sh:180-182` men-`unset DIFFTEST_KARAT_LOG` bila nilainya `0`; `karat-difftest` (`main.rs:625-636`)
lalu tanpa `--karat-log`, tanpa galat di `--milestone M4`, ringkasan D-4 tidak dicetak, `d4_lines=0`; `ci.sh:301-314`
`difftest_history` menurunkan mode dari `milestone_num` sehingga menulis `difftest:d4-log tegas 0 baris`. `ci.sh` tidak
menyentuh `DIFFTEST_KARAT_LOG`, padahal di M4 men-`unset KARAT_STUB_REPORT` (`ci.sh:75-80`). Pola serupa
`KARAT_CI_DB_TESTS=0`. Pemicunya env terwaris (minor), tetapi DoD tiga run M4-D3 bergantung pada ketegasan `ci.sh`.
Saran (S18): `unset DIFFTEST_KARAT_LOG` dan tolak `KARAT_CI_DB_TESTS=0` di M4; opsional `karat-difftest` gagal bila
`--milestone ≥ M4` terhadap Karat tanpa `--karat-log` dan menulis `d4_mode` ke ringkasan.

**C-3 (M7).** `guard.rs:read_seed_digests` dan `global-setup.ts:seedDigests` hanya meringkas `CRC32(CONCAT_WS('|', name,
modified))` dan jumlah baris. Tulisan upstream dengan `update_modified=False` (`desk/like.py:_toggle_like` `_liked_by`,
`comment.py:update_comments_in_parent` `_comments`, `tag.py:115` `_user_tags`) mengubah seed oracle hidup tanpa mengubah
digest. Singles, `tabDocType`, DefaultValue, dan Custom DocPerm juga tidak diamati (Dashboard Chart sebagian diamati
`ROW_PROBE MAX(last_synced_on)`; pengecualian Workspace/Dashboard Chart terdokumentasi `guard.rs:55-57`). `seed-docs
--check` dan `counter-doctypes --check` tidak dijalankan `ci.sh`. Tidak ada skenario shared yang saat ini melakukan
tulisan itu; jendela gerbang memulihkan oracle, jadi celah hanya soal atribusi (M7).

**C-4 (M7).** `global-setup.ts:23-28` `guardEnabled` mengembalikan `env.CI !== "1"`, dan `desk-user-limited.spec.ts:28`
`RESTORED_RUN = TARGET === "karat" || CI === "1"` menyalakan tes i (workspace System, `create_dashboard_settings`,
`dashboard_chart.get`). Tidak ada pemeriksaan `KARAT_ORACLE_WINDOW` di `e2e/`. Dampak lebih sempit dari klaim: jalur agen
yang disetujui (`scripts/e2e-oracle-local.sh`) memaksa `E2E_COUNTER_GUARD=1`; hanya `CI=1 make e2e TARGET=oracle` mentah
yang mematikan penjaga dan kunci bersama (sudah di luar protokol M4-D21 (a)). Saran M7: `restoredRun()` memeriksa token
jendela; globalSetup gagal bila `CI=1` tanpa jendela.

**C-5.** `scripts/ci-e2e-report-test.sh` kasus 4 hanya mengekstrak `h9_two_process_selected` dan `h9_scan`; blok tegas
`if [ "$mnum" -ge 4 ]; then ... rc=1` di badan `e2e-karat.sh` tidak diuji. Mutasi `-ge 4` → `-ge 99` tetap memberi 26/0.
Perilaku HEAD benar (M4 rc=1, M3 rc=0, log bersih rc=0); gladi resik hanya membuktikan jalur lulus. Saran: fungsi
`h9_verdict` di `e2e-karat.sh` (G5 atau G4-fix) dan kasus uji di `ci-e2e-report-test.sh` (S18).

**D-1 (major).** Upstream `frappe/client.py:get_value` (non-Single) memanggil `get_list(as_dict=True)`, lalu
`frappe/model/utils/mask.py:mask_dict_results` hanya mencari `field.fieldname` di key baris; untuk `as_list`
`query_builder/utils.py:mask_fields` membangun `field_index_map` dari alias. Di Karat `exec.rs:mask` cabang Dicts mencari
`m.fieldname` di key baris dan cabang Lists mendahulukan alias; `get_value` v1/v2 (`client.rs` lewat `call_method
frappe.client.get_list`), `/api/v2/document`, dan `reportview.get_list` memakai engine yang sama. Token `user_limited`,
KT Types `ktt-003` (`masked_note` = "catatan rahasia"): `get_value fieldname=["name","masked_note"]` → `XXXXXXXX`;
`fieldname=["name","masked_note as m"]` → `"m": "catatan rahasia"`; sama untuk `/api/v2/method/frappe.client.get_value`,
`/api/v2/document/KT Types?fields=[...]`, `frappe.desk.reportview.get_list` (oracle dan Karat identik). K-G4-1 menyebut
"di semua jalur" tetapi daftarnya kurang, dan belum ada skenario atau uji alias field ber-mask. Saran: perbaikan di
`exec.rs:mask` sendiri (kolom sumber setiap select field, gabungan dengan aturan nama upstream), uji DB, langkah
`read/perm/mask.yaml` untuk semua jalur dengan `deviation: DEV-45`, baris DEV-45 menyebut semua jalur; S18: GHSA DEV-45
menyebut `get_value` v1/v2 sebagai jalur paling langsung.

**D-2.** `docs/stubs.md` S-HTTP-02 "Sisa D-4 di jalur ini sesudah gelombang 3: `frappe.desk.listview.get_filter_dashboard_data`".
Fungsi itu hanya ada di `frappe/desk/reportview.py:940` (`@frappe.whitelist`, `@frappe.read_only`). Oracle dan Karat sama
untuk `listview.*` (ValidationError "module ... has no attribute"); `reportview.get_filter_dashboard_data` oracle 500
TypeError, Karat 501 `Karat M1:`. Desk JS tidak memanggilnya; dampak hanya kebenaran registri (DoD M4).

**D-3.** Pembuka `docs/deviations.md` hanya menjelaskan DEV-26; tabel melompat DEV-37 → DEV-39. DEV-38 hanya di
plan.md/decisions.md (cadangan S12 "Hanya bila U6 ditolak") dan handoff S12/wave2; U6 masih menunggu konfirmasi user
(K-G4-5), jadi nomor itu bisa terpakai. `handoff-wave4.md:525` mengarahkan S18 menulis "DEV-1..44 dengan DEV-26 tidak
dipakai". Saran: kalimat DEV-38 dan catatan penutupan M4 di pembuka `deviations.md` (G4-fix); S18 menulis "DEV-1..45
(DEV-26 tidak dipakai, DEV-38 cadangan U6)".

**D-4.** `docs/m4/plan.md` 5.3 baris 2c memetakan acceptance ke `desk/realtime/doc_viewers` yang tidak ada (`realtime.md:708`
juga); `handoff-wave2.md` bagian 8 butir 3 mencatatnya tidak dibuat (tercakup `two_process.rs` dan spec dua proses).
Cakupan nyata: `desk/viewers_info`, `desk/limited/realtime_doc` (expect/forbid `doc_viewers`), `two_process.rs`,
`desk-realtime-two` langkah c. Saran (S18a): peta acceptance laporan memakai cakupan nyata; anotasi plan oleh ORCH.

**D-5.** U2 (`decisions.md:42`, plan) berbunyi "5xx yang meniru oracle (7 dari 17 file `desk/`)"; keadaan akhir 33
langkah tiruan di 7 dari 55 skenario `desk/`, total 534 langkah di 143 skenario, 501 Karat 9 (semuanya M5 di luar
gerbang), langkah S16 dipindah ke `read/desk_5xx`. Saran (S18): E-18 memakai angka akhir handoff-wave4 bagian 6.

**D-6.** `docs/bench.md` bagian 8 menulis T1 c=1 "1,2–2,3×" dan p99 getdoc "8,9–16,6 vs 18,7–27,2 ms", padahal tabel G3
bagian 7 (`20261212T133213Z`) memberi T1 c=1 1,01× dan T7 c=1 p99 18,25 vs 43,64 ms. Saran (S18b): tulis ulang dari
angka resmi; T1 c=1 sebagai rentang (K-G4-3).

**D-7.** `decisions.md:14` "Bila dokumen ini berbeda dengan plan.md, plan.md yang menang"; K-G1 menjadikan entri "Riwayat
revisi" mekanisme agar keputusan ORCH menang. Riwayat revisi plan punya entri sesudah G1, G2 (K-G2-10..13), G3, G4, tetapi
tidak untuk K-G2-1..9 dan K-W3-1..9. Teks plan yang tergantikan masih ada: S10 `settings_reset` (K-G2-7, ditunda M5), S11
`crates/karat-http/src/mimetypes.rs` (K-W3-2, tidak dibuat). Saran: entri "12 Des 2026, di G2 dan sesudah gelombang 3".

**D-8.** `THIRD_PARTY_NOTICES.md` hanya memuat lisensi Frappe, allowlist html5lib, dan bleach-allowlist, ditambah satu
paragraf data yang dibangkitkan dari interpreter (`entities.tsv`, isprintable). Kode M4 menyatakan diri port:
`env.rs:782` (BeautifulSoup 4.13.5, `html/parser.py`), `export.rs:1` (`Modules/_csv.c`), `pdf.rs` `lzw_decode` (pypdf
`LzwCodec`, port PDFsharp). `py_mimetypes.json` (113 KB) adalah salinan state modul mimetypes Python 3.14.8 ditambah
`/etc/mime.types` image oracle. Bobot diturunkan verifikator: port CPython/werkzeug M1–M3 (`urlparse.rs`, `json_py.rs`,
`b64.rs`, `query/py.rs`, `naming/uuid.rs`) juga tanpa notice dan lolos gerbang; preseden M3 hanya mencatat data yang
disalin. Celah jelas menurut preseden: `py_mimetypes.json` di paragraf data. Port perilaku kode adalah keputusan
kebijakan ORCH/user untuk seluruh proyek.

**D-9.** `CLAUDE.md` Status masih M3 (`ci.sh:72` bawaan M3 sampai S18a), stub "82 baris" (kini 67), "DEV-1..25,
DEV-27..30", "E-1..E-15", port tanpa 8023 (`e2e-karat.sh:70` `port_b=8023`), aturan paralel M3-D18, baris
`KARAT_STUB_GATE` tanpa aturan 7–9, perintah M4 belum ada, daftar "Menunggu user" tanpa GHSA DEV-42/45, U1–U7, K-G2-8,
dan waktu CI 41,5 menit. Sebagian besar memang deliverable S18; yang baru: arahan handoff-wave4 bagian 9 salah soal
DEV-38/DEV-45 dan tidak menyebut M4-D5, aturan 7–9, perintah baru, serta daftar "Menunggu user".

## 4. Tindakan reviewer yang menyentuh oracle (untuk ORCH)

- Lensa A: oracle hanya dibaca di bawah `oracle_lock_shared`; semua sesi login (Playwright dan API) di-logout,
  `tabSessions` di akhir 0. Tidak ada upload, simpan, submit, atau hapus; tidak membuka workspace ber-chart dan tidak
  memanggil `dashboard_chart.get`. Ekspor UI tidak dijalankan di oracle (Access Log).
- Lensa B: pypdf 6.21.4, bs4 4.13.5, dan Pillow 13.0.0 sebagai fungsi murni lewat `docker exec -i ... python -I` dengan
  data dari stdin, tanpa menulis berkas ke container. POST `ping` body besar tanpa sesi (uji 413, preseden review G3 C3).
  GET range berkas publik/privat (token `user_limited`). Tanpa sesi login, tanpa upload ke oracle.
- Lensa C: `SELECT tabSessions` (0 baris) dan baca `karat_pristine`; tanpa login, Redis, atau `karat serve`.
- Lensa D: GET dengan token `user_limited` atau Guest, SELECT MariaDB. Tanpa login, tulisan, unggahan, workspace ber-chart,
  maupun `dashboard_chart.get`. `tabSessions` sempat 1 baris bukan milik D, lalu 0.
- Verifikator: GET `run_doc_method` File (token), GET halaman www (token/Guest, ErrorPage oracle tidak menulis Error Log),
  fungsi murni pypdf/bs4/Pillow di container, baca DB oracle. Jalur sukses `optimize_file` di oracle tidak dijalankan
  (menulis); diserahkan ke jendela S18b lewat handoff G4-fix.

## 5. Status perbaikan G4-fix

Diisi di akhir tahap G4-fix (13 Des 2026). Rincian antarmuka, cara uji, skenario untuk jendela S18b, registri, dan
upstream map ada di [handoff-g4fix.md](handoff-g4fix.md). Semua temuan M4 milik G4-fix diperbaiki (D-8 sebagian:
bagian data diperbaiki, kebijakan notice port kode lewat draf ADR 0006); temuan M7 tetap M7; status S18 diambil dari
`git log` dan handoff-s18.md saat tahap ini selesai.

| Temuan | Status | Commit | Bukti |
| --- | --- | --- | --- |
| A-1 (major) | diperbaiki | `b750766`, `2a2392c` | `File.optimize_file` di-port (`karat_doc::file::ops::optimize_file`, `run_method_on`); atribut kelas File dari manifest controller inti (`rest/mod.rs:controller_attr`); `read/file/run_doc_method_file` 15/15 dan `_admin` 4/4 oracle hidup vs Karat (dulu 501), `write/file/optimize_file` (reset; oracle vs Karat lulus dalam mode shared, self-check Karat reset lulus, self-check oracle untuk S18b); E2E `desk-attach` langkah f (tombol Optimize, alert "Image optimized") lulus di kedua target |
| A-2 | diperbaiki (registri) | `b750766` | S-WWW-12 per bagian: `/update-password` M5 `SPEC.md:357`; PrintPage, `/printview`, `/printpreview` M6 `:361`, `/confirm_workflow_action` M6 `:359`; `/qrcode`, `/third_party_apps`, `/complete_signup` M7 `:81`; sisanya Permanen `:74`; DEV-31. Menyimpang dari tabel ORCH (catatan di handoff-g4fix.md "Untuk ORCH") |
| B-1 (major) | diperbaiki | `feddd39` | Fail-closed untuk string tak tertutup, `stream` di luar objek/kedua/kamus tak utuh/tanpa `endstream`, kepala `n g obj` di data stream/komentar/string, `/Type` tak langsung, isi object stream bersarang; golden pypdf `g4b1_c0..c7`; `write/file/pdf` langkah 14-19 (417 kedua sisi); DEV-36 |
| B-2 (major) | diperbaiki | `feddd39` | Kamus objek di-parse paling banyak sekali; berkas 2,1 MB reviewer 417 dalam 0,13 dtk (dulu 117,9 dtk); uji `biaya_pindai_linear` |
| B-3 (M7) | tetap M7 | - | Fail-closed di kedua sisi (413); tidak dikerjakan (K-G3-11 berlaku sama) |
| B-4 (M7) | tetap M7 | - | Butuh hak tulis Website Settings; tidak dikerjakan |
| B-5 (M7) | tetap M7 | - | Eksotis; tidak dikerjakan |
| B-6 (M7) | tetap M7 | - | Eksotis; byte sudah berbeda karena DEV-35 |
| C-1 | diperbaiki | `ba628e5` | `sio::check_forbidden_before_trigger` (forbid sejak ack CONNECT); uji mock `forbid_menangkap_event_fase_subscribe`; mutasi skip-self `karat-realtime/src/handlers.rs` menggagalkan `desk/limited/realtime_doc` #2/#4 |
| C-2 | diperbaiki | `c1165e2` (S18), `b08492a` (G4-fix) | `ci.sh:apply_milestone_env`/`d4_mode` (S18a); `karat-difftest` menulis `d4_mode` dan menolak `--milestone` ≥ M4 tanpa `--karat-log` (exit 2) |
| C-3 (M7) | tetap M7 | - | Celah atribusi; jendela gerbang memulihkan oracle |
| C-4 (M7) | tetap M7 | - | Jalur agen yang disetujui (`e2e-oracle-local.sh`) memaksa penjaga |
| C-5 | diperbaiki | `c1165e2` (S18), `b08492a` (G4-fix) | `ci-e2e-report-test.sh` kasus 5 (S18a); `h9_verdict` dan bawaan M4 di `scripts/e2e-karat.sh` (68/0) |
| D-1 (major) | diperbaiki (bersama K-G4-1) | `f55e7d7` | `exec.rs:mask` menurut kolom sumber (satu titik untuk `get_value` v1/v2, `get_list`, `/api/resource`, `/api/v2/document`, `reportview.get`/`get_list`/`export_query`, `get_group_by_count`); `read/perm/mask_alias` 4 kontrol identik + 10 langkah DEV-45; baris DEV-45; uji `mask_kolom_sumber_dev45` |
| D-2 | diperbaiki | `b750766` | S-HTTP-02: `frappe.desk.reportview.get_filter_dashboard_data` (`reportview.py:940`) |
| D-3 | diperbaiki | `f55e7d7` | Pembuka `deviations.md`: DEV-38 cadangan U6, DEV-46 nomor berikutnya, daftar DEV per langkah saat penutupan M4; `CLAUDE.md` oleh S18a |
| D-4 | diperbaiki S18a (laporan), G5 (anotasi) | `d5d982c`, `af7961c` | Peta acceptance laporan bagian 2 memakai cakupan nyata (S18a); anotasi plan.md 5.3 baris 2c dan `realtime.md` (doc_viewers, after_logout tidak dibuat) oleh G5 di S18b |
| D-5 | diperbaiki S18a | `d5d982c` | Angka akhir E-18 di draf errata/laporan; tambahan 11 langkah tiruan G4-fix dicatat di handoff-g4fix.md |
| D-6 | diperbaiki S18a/S18b | `d5d982c` (draf), commit pra-stempel S18b | Bagian 8 `docs/bench.md` konsisten dengan G3 (S18a) dan merujuk putusan resmi; bench resmi S18b `s18-20261212T225000Z` di bagian 9, putusan per kriteria di bagian 10 (T1 c = 1 sebagai rentang 1,01–2,44×) |
| D-7 | diperbaiki | `63012a2` | Entri riwayat revisi plan "12 Des 2026, di G2 dan sesudah gelombang 3" |
| D-8 | sebagian | `63012a2` | `py_mimetypes.json` di paragraf data `THIRD_PARTY_NOTICES.md`; draf ADR 0006 (notice port perilaku pihak ketiga, rekomendasi B) menunggu ORCH/user |
| D-9 | S18a/S18b | `d5d982c` | Status dan Perintah `CLAUDE.md` (stempel diisi S18b) |

## 6. Catatan untuk daftar periksa M5 (review pembuka)

**Butir unchecked yang dibawa ke M5 (review pembuka)** (M4-D20; diperiksa ulang terhadap kriteria butirnya sesudah
perbaikan G4-fix dan M7):

- **A7** syarat E-15 pada sapuan Desk penuh di luar suite (nol 501, nol `Karat M1:`, nol 5xx khusus Karat), termasuk
  tombol custom form DocType inti yang memanggil `run_doc_method` (File "Optimize", "Unzip") dan halaman www yang
  ditautkan halaman M4 (`/me` → `/update-password`, `/third_party_apps`): **dibawa ke M5 (review pembuka)**.
- **B1** dekoder PDF dan biaya pemindai (waktu linear terhadap ukuran berkas untuk struktur tak tertutup apa pun):
  **dibawa ke M5 (review pembuka)**.
- **B2** pemindai PDF terhadap PDF buatan (sampah di antara objek, overlap xref, object stream bertingkat/tak langsung;
  pembanding pypdf container): **dibawa ke M5 (review pembuka)**.
- **B3** port soup (paritas bs4, waktu linear terhadap kedalaman; B-4/B-5 M7): **dibawa ke M5 (review pembuka)**.
- **B4** 413 nginx jalur chunked (B-3 M7): **dibawa ke M5 (review pembuka)**.
- **B8** paritas mode PIL di `strip_exif_data` (B-6 M7): **dibawa ke M5 (review pembuka)**.

**Catatan tanpa temuan yang layak dilihat lagi:**

- Urutan `can_read`/awesomebar berbeda, tetapi upstream sendiri nondeterministik (`list(set())`); spec membandingkan
  dengan sort (A2).
- Karat memakai lebih banyak request polling socket.io per koneksi (63/36 vs 47/18 GET/POST, jumlah koneksi sama 18);
  bukan galat (A).
- Guest bisa memicu baris log `Karat M1:` lewat method `allow_guest` tak terdaftar (S-HTTP-02 M6) dan path www S-WWW-12;
  bila H9/E-15 kelak diterapkan ke log produksi, kebisingan ini perlu diperhitungkan (A).
- Bom A85 `z` mencapai RSS puncak 412 MB sebelum batas kerja 300 juta (paritas pypdf) (B1).
- Predictor TIFF dengan `BitsPerComponent 1` membuat bpp = 0: pypdf `PdfReadError` (500), Karat menerima (klausul "PDF
  rusak" DEV-36) (B1).
- Sesudah 413 nginx, Karat langsung menutup koneksi, nginx lingering close; klien tetap menerima 413/176 (B4).
- JPEG CMYK ber-EXIF: PIL tetap CMYK, Karat RGB (DEV-35) (B8).
- Mutasi M3 `full_timed_digit_evidence` tidak tertangkap uji; efek hanya gagal palsu (C2).
- Uji drift `registri_sama_dengan_karat_serve` hanya mengenali baris berakhiran `::register(&mut reg);` (C8).
- Nilai `KARAT_MILESTONE` tak sah (mis. `4`) menjadi 0 dan longgar di `e2e-karat.sh`/`run-tagged.sh`/`ci.sh` (C10).
- `get_group_by_count` KT Types `masked_note` dengan count sama memberi urutan baris berbeda (ORDER BY count pada tie
  tidak terdefinisi di kedua sisi) (D).

## 7. Pembersihan reviewer yang tertunda (tindakan manual user, K-G4-6)

Penghapusan berikut ditolak izin sesi (classifier); sesuai aturan tidak dicari jalan pintas:

- `/mnt/01DBBA1D2B3C1F60/karat-review-g4-A` (±1,4 GB), `/mnt/01DBBA1D2B3C1F60/karat-review-g4-B`,
  `/mnt/01DBBA1D2B3C1F60/karat-review-g4-C` (±2,8 GB), `/mnt/01DBBA1D2B3C1F60/karat-review-g4-D` (±1,5 GB): salinan
  source dan target build per lensa (disk `/mnt`);
- `/home/erpnext/karat-verify-g4B-target` (±70 MB, harness verifikator B);
- scratch disk root `/tmp/claude-1001/s/655688306844/scratchpad/m4-review-g4/A/run/karat` dan `run/karat-rel` (±160 MB
  salinan biner), isi `m4-review-g4/C/` kecuali `progress.md` (±604 KB), dan `/tmp/claude-1001/s/655688306844/scratchpad/m4-g4rc`
  (±440 KB salinan skrip verifikator C-5).
- `/home/erpnext/karat/var/sites-karat_m4r50` (config site verifikator D-1; DB `karat_m4r50` sudah tidak ada), terlihat
  saat G4-fix selesai; tidak disentuh G4-fix.
