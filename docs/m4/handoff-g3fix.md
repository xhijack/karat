# Serah terima G3-fix (M4-D20, gelombang 4)

Perbaikan temuan review G3 ([review-g3.md](review-g3.md)) di kode produksi dan keputusan orchestrator K-G3-1,
K-G3-2, dan K-G3-8 ([decisions.md](decisions.md) bagian "Keputusan orchestrator sesudah G3"). Berjalan paralel dengan
S16 dan G3-fix-h di working tree yang sama; B12 dan port audit G12 memakai tag `G3-fix` sesudah tahap ini. Port
pribadi 18513, DB `karat_m4g3f` (dibersihkan di akhir).

## Progres

Semua butir tugas selesai (12 Des 2026). Commit (urutan waktu):

| Commit | Isi |
| --- | --- |
| `7bcc62e` | `docs/m4/review-g3.md`: catatan lengkap review G3 (daftar periksa, 20 temuan, perutean) |
| `bd14205` | A-1 `csv_decimal_sep` kosong no-op, A-3 `export_query` tanpa `fields` → `KeyError 'fields'` (+2 langkah skenario) |
| `687af89` | C-1 port BeautifulSoup `soup::decode`/`find_all`/`tag_string` iteratif (proses tidak lagi abort) |
| `eceac38` | D-1 L1 form meta berkunci `meta.name` kanonik; `EpochMap::len` (aditif); koreksi premis B5 |
| `6a6a5c6` | A-2 `sanitized_dict` di metadata Error Log; registri DEV-22/29/35/37 (A-2, A-8, B-3, B-5, D-1); komentar `image.rs:open` |
| `df5b7ec` | K-G3-1 + B-4 dekode `/ObjStm` semua filter pypdf dengan batas pypdf; `flate2`; ExcType `PyPdfError`/`LimitReachedError`; DEV-36; +8 langkah `write/file/pdf` |
| `892d264` | K-G3-8 413 nginx `client_max_body_size 50m` |
| `d41cee7` | B-1 multi-range `/private/files` `multipart/byteranges` (+2 langkah `read/file/private_serve`) |
| `57ba63a` | K-G3-2 S-DESK-03 dipecah; A-7 teks S-QUERY-03/08; A-6 dicatat sebagai bug upstream yang ditiru |
| `aa19c45` | B-2 langkah 404 penanda aset di `read/file/node_modules` (permintaan G3-fix-h) |
| (commit akhir) | handoff ini dan status perbaikan `review-g3.md` bagian 5 |

Baris produksi Rust yang ditambah (tanpa modul uji, `tests/`, dan data): ±1.240 baris tambah dan ±170 hapus, terbesar
`karat-doc/src/file/pdf.rs` (±930, dekoder Flate/AHx/A85/RL/LZW/predictor dan pengurai kamus stream). Plan bagian 8
tidak punya baris perkiraan G3-fix; K-G3-1 semula hanya Flate, B-4 memperluasnya ke semua filter pypdf.

Pemeriksaan akhir: `cargo fmt --check` dan `cargo clippy --workspace --all-targets -D warnings` hijau; `cargo test
--workspace` 1.398 lulus, 1 gagal (`karat-difftest guard::tests::jejak_baris_terlarang_ikut_pergeseran`, dari perubahan
G3-fix-h yang belum di-commit di `crates/karat-difftest/src/guard.rs`, bukan kode G3-fix; ulangi sesudah G3-fix-h
commit); uji DB `KARAT_TEST_SITES` untuk karat-core/meta/doc/desk/http 838 lulus; `cargo deny check` bersih;
`KARAT_STUB_GATE=M3` (dan M4) `stub_registry` 13/13, aturan 7-9 0 pelanggaran. Pembersihan: proses, DB, user DB, dan
kunci Redis `karat_m4g3f` dihapus; `rm -rf var/sites-karat_m4g3f` (60 KB) dan scratch `m4-g3fix/pypdf` ditolak izin,
perlu dihapus ORCH.

## Antarmuka nyata

- `karat_doc::file::pdf::pdf_contains_js(&[u8]) -> FrappeResult<bool>` (dulu `bool`): `Err` `LimitReachedError`
  bila dekode object stream melewati batas pypdf. Pemanggil tunggal `karat-doc/src/file/ops.rs:check_content` kini
  `async` dan menjalankan pemindai di `karat_http::tasks::blocking`; `write_file` ikut `async`.
- `karat_core::ExcType::{PyPdfError, LimitReachedError}` (modul `pypdf.errors`, status 500).
- `karat_core::cache::EpochMap::len(&self, &CacheEpochs) -> usize` (aditif; uji dan diagnosis). Catat di
  `interfaces.md` bagian aditif bila G4 mencocokkan kontrak.
- `karat_meta::cache::MetaCache::set_form(&self, &CacheEpochs, EpochStamp, Arc<FormMeta>)` (`pub(crate)`, parameter
  `doctype` dihapus; kunci = `form.meta.name`).
- `karat_http::nginx::{CLIENT_MAX_BODY_SIZE, too_large()}`; `karat_http::static_files::serve_typed(method, headers,
  path, ty, stamp)` (aditif; `serve` memanggilnya dengan MIME ekstensi URI).
- `karat_doc::error_log` `sanitized_dict` (privat).

## Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-doc --lib -- file::pdf file::image error_log      # B-4/K-G3-1 golden pypdf, B-3, A-2
cargo test -p karat-desk --lib -- soup web_block export               # C-1, A-1
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-meta --lib -- cache   # D-1 (uji DB varian)
cargo test -p karat-http --test router -- body_                       # K-G3-8
cargo test -p karat-http --lib -- files:: nginx                       # B-1, 413 nginx
KARAT_STUB_GATE=M3 KARAT_STUB_REPORT=1 cargo test -p karat-cli --test stub_registry   # K-G3-2 (0 pelanggaran)
# oracle hidup vs Karat pribadi (kunci bersama diambil karat-difftest sendiri):
karat-difftest scenarios --oracle-db mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 \
  --karat-url http://127.0.0.1:<port> --karat-sites var/sites-<db> \
  --only-exact read/reportview/export_query --only-exact write/file/pdf --only-exact read/file/private_serve \
  --only-exact read/file/node_modules
```

Golden PDF: `crates/karat-doc/tests/data/pdf_objstm.oracle.json` dibangkitkan `pdf_objstm_gen.py` di container backend
oracle (`docker exec -i karat-oracle-backend-1 /home/frappe/frappe-bench/env/bin/python -I - < ...`, fungsi murni).

Hasil di tahap ini (Karat pribadi `karat_m4g3f`, binary sesudah semua perbaikan):

- `read/reportview/export_query` 11/11, `write/file/pdf` 15/15 (termasuk dbdiff), `read/file/private_serve` 25/25,
  `read/file/node_modules` 14/14 (2 DEV-39), self-check oracle keempatnya lulus.
- Regresi 31 skenario `read/meta/*`, `read/reportview/*`, `read/file/*`, `www/{login,guest_pages,not_found,
  error_page,desk_guest}`: 994 PASS, 3 FAIL. Ketiganya `body.user_settings` getdoctype Administrator (DocType,
  KT Attach, Report) yang ditulis oracle pukul 21:49–21:50 oleh run Desk agen lain (S16), bukan perubahan ini.
- C-1 manual: Website Settings `address` = `'<div>'*20000` → `GET /login` 200 (dulu abort pada 5.000).
- D-1 manual: 1.200 varian huruf `Notification Settings` lewat getdoctype → RSS 42,9 → 47,7 MB (datar), body sama.
- K-G3-8 manual: 413 Karat vs oracle (POST `Content-Length: 52428801`) body dan header sama kecuali reason phrase
  hyper ("Payload Too Large", pra-ada) dan `Server: nginx` (DEV-10).

## Skenario

Ditambah (semua `shared`, tanpa skenario `isolation: reset` baru, jadi tidak ada daftar untuk jendela G4):

- `read/reportview/export_query` langkah 10 (`csv_decimal_sep` kosong) dan 11 (tanpa `fields`, 500 KeyError).
- `write/file/pdf` langkah 6–13: `/JS` hanya di `/ObjStm` tanpa filter, AHx, A85, Flate, LZW, RL, rantai AHx+Flate
  (417), bom `[/FlateDecode /FlateDecode]` (500 `pypdf.errors.LimitReachedError`). Ditolak sebelum menulis; bom
  menambah satu entri `insert_queue_for_Error Log` di Redis oracle (`log_error_snapshot` `defer_insert`, sama dengan
  langkah 500 lain).
- `read/file/private_serve` langkah 6–7 (multi-range GET/HEAD; boundary di-capture `secret`).
- `read/file/node_modules` langkah 13–14 (`/assets/.tag`, `/assets/.node_modules` 404).

Verifikasi tulis untuk jendela G4: tidak ada yang wajib. Opsional: metadata Error Log ter-sanitasi (A-2) lewat
`write/bulk/submit_error_log` (reset) bila ingin membandingkan `metadata` (kolom itu tidak dibandingkan skenario).

## Registri

Diterapkan langsung oleh G3-fix (baris yang dirutekan ke G3-fix oleh review G3 dan K-G3; tidak ada tahap lain
gelombang 4 yang memegangnya):

- `docs/stubs.md` S-DESK-03 (K-G3-2, bertingkat (1) U4b / (2) M7 `SPEC.md:577`), S-QUERY-03 dan S-QUERY-08 (kalimat
  A-7). Tabel ADR 0003 "Pengecualian biaya bernama" baris S-DESK-03 (bagian (1) saja).
- `docs/deviations.md` DEV-22 (D-1), DEV-29 (A-8), DEV-35 (B-3, B-5), DEV-36 (K-G3-1, B-4), DEV-37 (A-2), dan bagian
  baru "Bug upstream yang ditiru (bukan deviasi)" (A-6).
- Tidak ada nomor DEV baru. Bila ORCH memilih A-6 opsi (b) (masker menurut kolom sumber), perlu nomor DEV baru.

Untuk S18: jumlah stub tetap 67 baris, 13 pengecualian biaya bernama (S-DESK-03 kini hanya bagian Excel/latar
belakang); DEV tetap sampai DEV-44; butir laporan Gate 2 baru: A-6 (GHSA bersama DEV-25/DEV-42).

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/desk/utils.py:get_csv_bytes`, `apply_csv_decimal_sep` | `karat-desk/src/export.rs:csv_field` |
| `frappe/desk/reportview.py:_export_query` (`form_params["fields"]`) | `karat-desk/src/export.rs:export_csv` |
| `frappe/utils/logger.py:sanitized_dict`, `frappe/utils/error.py:get_error_metadata` | `karat-doc/src/error_log.rs:sanitized_dict`, `metadata` |
| `bs4/element.py:Tag._event_stream`, `Tag.descendants`, `Tag.string` (bs4 4.13.5) | `karat-desk/src/www/env.rs` `soup::decode`, `find_all`, `tag_string` |
| `frappe/desk/form/meta.py:get_meta`, `frappe/utils/redis_wrapper.py:ClientCache` | `karat-meta/src/lib.rs:get_form_meta`, `karat-meta/src/cache.rs:MetaCache::set_form` |
| `frappe/utils/pdf.py:pdf_contains_js`; pypdf 6.21.4 `_reader.py:_get_object_from_stream`, `filters.py:decode_stream_data`, `decompress`, `FlateDecode.decode`/`_get_parameters`/`_decode_png_prediction`, `ASCIIHexDecode`, `ASCII85Decode`, `RunLengthDecode`, `_codecs/_codecs.py:LzwCodec.decode`, `_configuration.py:Configuration`; CPython `base64.a85decode` | `karat-doc/src/file/pdf.rs` (`scan`, `StreamDict`, `decode_stream`, dekoder per filter) |
| `frappe/core/doctype/file/file.py:File.check_content` | `karat-doc/src/file/ops.rs:check_content` |
| nginx `client_max_body_size` (`ngx_http_core_find_config_phase`, `frappe.conf` oracle) | `karat-http/src/nginx.rs:front`, `too_large`; `pipeline.rs` (body chunked) |
| nginx `ngx_http_range_filter_module:ngx_http_range_multipart_header` | `karat-http/src/files.rs:accel_redirect`, `static_files.rs:serve_typed` |
| PIL `Image._decompression_bomb_check`; image 0.25 `ImageReader::decode`/`Limits::reserve` | `karat-doc/src/file/image.rs:open` (komentar) |

## Isu terbuka dan catatan untuk G4

1. **A-6 menunggu ORCH/user**: paritas dipertahankan (opsi konservatif). Opsi (b) fail-safe butuh nomor DEV.
2. **Pemindai PDF linear (pra-ada, bukan temuan G3)**: pemindai tidak mengikuti xref, jadi sampah di antara objek
   bisa menyembunyikan objek dari Karat sementara pypdf membacanya lewat xref: `(` tak seimbang di luar objek membuat
   `skip_string` melompati sisa berkas, dan kata kunci `stream` di luar objek melompati sampai `endstream` berikutnya.
   Kandidat butir daftar periksa G4 lensa berkas (perlu PDF uji dengan xref benar); perbaikan menyeluruh = pemindai
   per objek dari header `n g obj`.
3. **Cache L1 lain berkunci nama yang diminta (kelas D-1, belum diperiksa tuntas)**: `karat-db/src/singles.rs`
   menyimpan `SingleDoc` dengan `doctype` yang diminta (`load` → `SingleDoc::new(doctype)`), jadi varian huruf nama
   Single (dan mungkin nama yang tidak ada, bila pemanggil tidak memeriksa meta dulu) menambah entri tanpa batas
   (entri kecil). Kandidat butir daftar periksa G4 lensa cache.
4. Bom object stream yang tidak terjangkau dari `/Root`/halaman: Karat 500 `LimitReachedError`, oracle menerima
   (pypdf tidak me-resolve); dicatat DEV-36.
5. A-4, A-7 (kode), B-5 (kode) tetap M7 (K-G3-11 berlaku sama).
6. Disk saat tahap: `/` ±9,7 GB, `/home` ±84 GB.
