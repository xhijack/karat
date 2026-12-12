# Handoff S10 — Upload, multipart, controller File, Comment lampiran (M4 gelombang 2)

Rencana mengikat: `docs/m4/plan.md` bagian 3.2 S10; riset: `docs/m4/files.md`. Port pribadi 18310, DB `karat_m4s10`.

## Progres

Urutan kerja mengikuti files.md: multipart, upload_file v1/v2, controller File Ported (FsUndo tiga cabang, M4-D9),
S-DOC-17, Comment lampiran, PIL/PDF/ZIP (U5, DEV-35/36). Status per butir (commit terbaru di atas tiap butir):

| Butir | Status | Commit |
| --- | --- | --- |
| A-5 (review G1): panic di siklus request membuang `AfterRollback::Fs` | selesai | `5000383` |
| Multipart Werkzeug, `request.files`, key `None` (S-HTTP-03 dihapus) | selesai | `b02d76c` |
| `mimetypes` Python 3.14 (`file/mime.rs`, tabel `py_mimetypes.json`) | selesai | `2c6280a` |
| Controller File Ported (`karat-doc/src/file/*`, FsUndo Remove/Restore/Move) | selesai | `c25ef9f` |
| upload_file v1/v2 (`karat-desk/src/file_api.rs`, S-HTTP-20 dihapus) | selesai | `c25ef9f` |
| Comment Attachment / Attachment Removed, dua `docinfo_update` (add, update) (`comment.rs`) | selesai | `c25ef9f` |
| S-DOC-17 (attach.rs: Text Editor data URL, amend copy, relink, hapus doc berlampiran) | belum | |
| PIL: `strip_exif_data`, `optimize_image` (DEV-35) | sebagian (kode ada, DEV-35 belum ditulis) | `c25ef9f` |
| PDF: `pdf_contains_js` pemindai token minimal (DEV-36) | sebagian (kode ada, DEV-36 belum ditulis) | `c25ef9f` |
| ZIP: `core.api.file.unzip_file`, `zip_files` | belum | |
| `frappe.client.attach_file`, `remove_attach`, `core.api.file.*` | belum | |
| Skenario `write/file/*`, `desk/limited/upload_attach`, `review_shadow_attach_submit`, `desk-attach.spec.ts` | sebagian (`multipart_shape`, `upload_admin`) | `a08b680` |

Catatan lingkungan: config site pribadi yang dibuat sebelum `karat-env.sh` menulis `redis_queue` (S12, M4-D10) tidak
punya key itu; pub/sub realtime lalu mencoba redis://127.0.0.1:11311 dan event `docinfo_update` tidak pernah sampai.
Tambahkan `"redis_queue": "redis://127.0.0.1:6320"` ke `common_site_config.json` pribadi (tanpa `FORCE=1`).

## Antarmuka nyata (path:fn)

- `karat-http/src/multipart.rs`: `parse(params, body, max_parts) -> Result<FormData, MultipartError>`,
  `parse_options_header`, `MAX_FORM_PARTS` (1000; lebih dari itu 413 seperti Werkzeug `max_form_parts`).
- `karat-http/src/form.rs`: `RequestFiles` (di `ctx.ext`, `request.files`), `FormNoneKey` (penanda part multipart
  tanpa `name`), `make_form_dict_with_files`, `splat_form_dict(ctx)` (TypeError "keywords must be strings" bila ada
  key `None`, dipanggil tepat di titik `**frappe.form_dict` upstream: `execute_cmd`, `call_whitelisted`,
  `rest/v1.rs:execute_doc_method`, `rest/v2.rs:doc_method`).
- `karat-doc/src/file/mime.rs`: `guess_type(url)`, `guess_mimetype(url)`, `guess_extension(type)`, `splitext(p)`
  (port `mimetypes` Python 3.14 + `urllib.parse.urlparse`). Tabel dibangkitkan dari container oracle:
  `docker exec -i karat-oracle-backend-1 python3 -I - < crates/karat-doc/src/file/gen_py_mimetypes.py >
  crates/karat-doc/src/file/py_mimetypes.json`. S11 (gelombang 3, `/files` dan `/private/files`) dapat memakai modul
  ini dari karat-desk alih-alih membuat tabel kedua.

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-http --lib multipart
cargo test -p karat-doc --lib file::
# skenario (oracle self-check lalu Karat pribadi di 18310)
bash -c "source scripts/harness.sh; oracle_lock_shared && target/debug/karat-difftest scenarios --self-check \
  --only write/file/multipart_shape --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2'"
```

## Skenario

- `write/file/multipart_shape` (22 langkah; bentuk form multipart, key `None` per endpoint, 1000/1001 part).
- `write/file/upload_admin` (11 langkah + dbdiff): v1 privat terlampir + realtime + fs_check, v2 publik fieldname,
  unggahan duplikat isi sama, getdoc, hapus File berurutan (berkas tetap/hilang), Attachment Removed.

## Registri

(diisi saat stub dipecah/dihapus; baris multi-pemilik diedit agen gerbang, M4-D22)

- S-HTTP-03: dihapus (`b02d76c`).

## Upstream map

- `werkzeug/formparser.py:MultiPartParser`, `werkzeug/sansio/multipart.py:MultipartDecoder`,
  `werkzeug/http.py:parse_options_header` → `karat-http/src/multipart.rs`.
- `frappe/app.py:make_form_dict` (request.files) → `karat-http/src/form.rs:make_form_dict_with_files`.
- `mimetypes.guess_type`/`guess_extension` (Python 3.14) → `karat-doc/src/file/mime.rs`.

## Temuan review G1

- A-5 (CONFIRMED, minor): panic di siklus request membuang `AfterRollback::Fs`. Diperbaiki `5000383`:
  `pipeline.rs:cycle` membungkus `respond` dengan `CatchUnwind` lalu rollback penuh (termasuk aksi berkas); uji unit
  `pipeline::tests::panic_handler_rollback_dan_aksi_berkas`.

## Jumlah baris produksi

Perkiraan plan S10: 2.800–3.300 baris Rust produksi. Realisasi diisi di akhir tahap.
