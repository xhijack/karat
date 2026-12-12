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
| Controller File Ported (`karat-doc/src/file/*`, FsUndo Remove/Restore/Move) | selesai | `c25ef9f`, `834f981` (autoname hex + DNR) |
| upload_file v1/v2 (`karat-desk/src/file_api.rs`, S-HTTP-20 dihapus) | selesai | `c25ef9f`, `be664b1` (ImportError DocType tak ada) |
| Comment Attachment / Attachment Removed, dua `docinfo_update` (add, update) (`comment.rs`) | selesai | `c25ef9f` |
| S-DOC-17 (`file/attach.rs`: data URL Text Editor, `attach_files_to_document`, salin lampiran amend, relink, `remove_all`) | selesai; sisa stub Attachment Queue + `log_error` (M5) | `cc4c589` |
| `frappe.client.attach_file`, `frappe.desk.form.utils.remove_attach` | selesai | `19e802d` |
| PIL: `strip_exif_data`, `optimize_image` (DEV-35) | selesai | `c25ef9f`, `36d1dee` |
| PDF: `pdf_contains_js` pemindai token minimal (DEV-36) | selesai (tanpa skenario `pdf`) | `c25ef9f`, `36d1dee` |
| `core.api.file.*`: `create_new_folder`, `move_file`, `unzip_file`, `zip_files` (crate `zip`, DEV-36) | **belum** (lihat "Sisa kerja") | |
| `core.api.file.get_attached_images`, `get_files_in_folder`, `get_files_by_search_text` | **belum**; butuh PQC File S11 | |
| K32 L1a-2 `write/lifecycle/review_shadow_attach_submit` | selesai | `834f981` |
| Skenario `write/file/*` | 12 dari ±16 (lihat "Skenario") | |
| `desk/limited/upload_attach`, `desk-attach.spec.ts` | **belum** | |

### Sisa kerja (untuk penerus)

1. `core/api/file.py`: `create_new_folder` (File folder, `autoname` folder sudah di-port di `ops::autoname`),
   `move_file`, `unzip_file` (`File.unzip`, batas `get_max_extract_size`/`get_max_extract_members`), `zip_files`
   (crate `zip` sudah di `karat-doc/Cargo.toml`, saat ini peringatan "unused dependency zip"). Sampai itu, method
   tersebut dijawab D-4 S-HTTP-02 (method belum terdaftar).
2. Skenario yang belum ada: `upload_limited_private` dan `desk/limited/upload_attach` (user_limited; File
   `has_permission` hook milik S11, jadi bisa jatuh ke D-4 S-PERM-01 sampai S11 selesai), `orphan_shared_hash`
   (publik/privat isi sama: `_delete_file_on_disk` tidak memfilter `is_private`; di oracle hidup akan meninggalkan
   berkas yatim, jadi hanya `isolation: reset`), `pdf` (PDF dengan dan tanpa `/JS`), `settings_reset`
   (`isolation: reset`: System Settings `max_file_size`, `allowed_file_extensions`,
   `only_allow_system_managers_to_upload_public_files`, `allow_guests_to_upload_files`), `upload_v2` (v2 sudah
   tercakup `upload_admin` langkah 3 dan `chunked` langkah 3), `delete_attached` (tercakup `attach_field` langkah
   10 dan `protect_limit` langkah 11).
3. `e2e/tests/desk-attach.spec.ts` (`@M4`; langkah Guest 403 `/private/files` baru lulus sesudah S11).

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
- `karat-doc/src/file/mod.rs`: `FileController` (Ported, semua event kecuali rename), `FileFlags` di
  `DocState.flags.file` (`content: Option<FileContent>`, `decode`, `original_content`, `original_path`, ...).
  Insert File dari Rust: `DocState::from_values(ctx, "File", values)`, isi `st.flags.file.content =
  Some(FileContent::Bytes(..))` (atau `Text` + `decode`), lalu `karat_doc::lifecycle::save`.
- `karat-doc/src/file/ops.rs`: `autoname` (DNR lalu `generate_hash(10)` hex, `flags.name_set`), `save_file`,
  `write_file` (FsUndo), `get_full_path`, `get_content`, `get_max_file_size`, `check_write_permission(ctx, dt, dn)`
  (`handler.py`), `validate_protected_file`, `delete_file_on_disk_job`.
- `karat-doc/src/file/store.rs`: `SiteFiles::of(ctx)` (butuh `karat_http::ServerPaths` di `ctx.ext`),
  `files_path`, `abspath`, `is_safe_path`, `generate_file_name`, `get_safe_file_name`, `pathlib_str`.
- `karat-doc/src/file/content.rs`: `FileContent`, `content_hash` (md5), `safe_b64decode` (binascii non-strict),
  `decode_file_content`, `filetype_known`.
- `karat-doc/src/file/private.rs`: `handle_is_private_changed` (FsUndo::Move, `update_existing_file_docs`, field
  dokumen terlampir).
- `karat-doc/src/file/attach.rs`: `attach_files_to_document(ctx, st)`, `copy_attachments_from_amended_from`,
  `relink_mismatched_files`, `remove_all(ctx, dt, dn, delete_permanently)`, `extract_images_from_html(ctx, content,
  (dt, dn), is_private) -> Option<String>`.
- `karat-doc/src/file/perm.rs`: `has_permission(ctx, doc, ptype, user)` (port hook `file.py:has_permission`;
  pendaftaran ke `karat_sdk::perm_hooks` milik S11).
- `karat-doc/src/comment.rs`: `add_attachment_comment(ctx, dt, dn, AttachmentComment::{Attachment,
  AttachmentRemoved}, text)`; `notify_change` menerbitkan `docinfo_update` (`add` di after_insert, `update` di
  on_update) ke room dokumen setelah commit.
- `karat-desk/src/file_api.rs`: `upload_file` (v1 `frappe.handler.upload_file` + alias `upload_file`, v2
  `Endpoint::V2UploadFile`), `frappe.core.api.file.get_max_file_size`, `frappe.client.attach_file`,
  `frappe.desk.form.utils.remove_attach`.
- Penyesuaian milik tahap lain (izin orchestrator, owners.tsv): `karat-core/src/error.rs` (kelas exception berkas),
  `karat-doc/src/flags.rs` (field `file`), `controller.rs` (File Ported; modul `Karat Fixtures V4` Plain),
  `guard.rs` (File dikecualikan dari antrean global search), `tests/core_controllers.rs` (pin File),
  `tests/delete_db.rs` (`attachments_removed`).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-http --lib multipart
cargo test -p karat-doc --lib file::
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s10 cargo test -p karat-doc --test core_controllers --test delete_db
# Karat pribadi: config site butuh "redis_queue" (lihat catatan lingkungan), lalu karat serve di 18310
bash -c "source scripts/harness.sh; oracle_lock_shared && target/debug/karat-difftest scenarios --self-check \
  --only write/file --only write/lifecycle/review_shadow_attach_submit \
  --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2'"
bash -c "source scripts/harness.sh; oracle_lock_shared && target/debug/karat-difftest scenarios \
  --only write/file --only write/lifecycle/review_shadow_attach_submit --only write/harness/fs_check \
  --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2' \
  --karat-url http://127.0.0.1:18310 --karat-sites var/sites-karat_m4s10"
```

Hasil terakhir (12 Des 2026): self-check oracle lulus semua; oracle vs Karat lulus semua langkah respons dan
`fs_check`. dbdiff terhadap oracle hidup sering gagal karena tulisan agen lain di jendela yang sama (Activity Log
login, `tabSessions`, `tabUser`, KT Attach milik `user_limited`); baris milik skenario sendiri dicek manual sama
(`--db-diff off` untuk iterasi). dbdiff bersih hanya bisa dipastikan di run berpemulihan gerbang.

## Skenario

Semua `isolation: shared`, milestone M4, data `e2e-${uniq}` di dokumen dan berkas sendiri, dihapus di akhir
(tidak ada skenario `isolation: reset` dari S10 sejauh ini).

- `write/file/multipart_shape` (22 langkah; bentuk form multipart, key `None` per endpoint, 1000/1001 part).
- `write/file/upload_admin` (11 + dbdiff): v1 privat terlampir + realtime `docinfo_update` + fs_check, v2 publik
  fieldname, unggahan duplikat isi sama, getdoc, hapus File berurutan, Attachment Removed.
- `write/file/upload_errors` (13): MandatoryError, `..`, path relatif, FileNotFoundError, berkas kosong (OSError),
  `max_attachments` `kt4-attach-1` (hanya dibaca), DocType tak ada (ImportError / LinkValidationError),
  `library_file_name` tak ada.
- `write/file/is_private_toggle` (12): publik->privat (FsUndo::Move), gagal `CharacterLengthExceededError` sesudah
  pindah (rollback memindah balik), FileExistsError.
- `write/file/attach_field` (12): `attach_files_to_document` (File tak terlampir, File kedua Home/Attachments, URL
  remote), `remove_all`.
- `write/file/text_editor_dataurl` (7): data URL Text Editor jadi File privat `?fid=`, base64 rusak, dua koma.
- `write/file/remove_attach` (10): `frappe.client.attach_file` (base64 + docfield, teks, dokumen tak ada 404),
  `remove_attach` POST/DELETE/tanpa fid.
- `write/file/chunked` (4), `write/file/remote_library` (7), `write/file/protect_limit` (11).
- `write/lifecycle/review_shadow_attach_submit` (14, K32 L1a-2): SUBMIT_INSERT savedocs + relink `__temporary_name`,
  UAS ganti Attach + Version, cancel, amend menyalin lampiran, hapus.

## Registri

(baris multi-pemilik diedit agen gerbang, M4-D22)

- S-HTTP-03: dihapus (`b02d76c`).
- S-HTTP-20: dihapus (`c25ef9f`).
- S-DOC-17 (milik S10): dipecah di `cc4c589`; Lokasi kini `doc_events.rs:unlink_deleted_document` (Attachment Queue)
  dan `file/attach.rs:attach_files_to_document` (gagal insert -> `log_error` Error Log, D-4); Dihapus di M5.
- **Untuk agen gerbang** S-HTTP-02 (multi-pemilik): tambahkan Lokasi `crates/karat-desk/src/file_api.rs:upload_file`
  (parameter `method` upload_file -> `frappe.get_attr(method)`, D-4). Sampai itu `KARAT_STUB_GATE=M3 cargo test -p
  karat-cli --test stub_registry` gagal dengan "S-HTTP-02: crates/karat-desk/src/file_api.rs memuat `STUB S-HTTP-02`
  tetapi tidak di kolom Lokasi" (satu-satunya kegagalan registri dari S10).
- **Untuk agen gerbang** S-DOC-12 (multi-pemilik): bagian controller File tidak lagi D-4 (File Ported), kecuali
  `before_rename`/`after_rename` File (M7 rename). Comment lampiran (`Attachment`, `Attachment Removed`) Ported
  sempit lewat `comment.rs`.
- **Untuk agen gerbang** S-DOC-08: `guard.rs:check_global_search` mengecualikan File (field `file_name`
  `in_global_search`): antrean Redis `global_search_queue` tidak di-port, jadi bagian "diam" (bukan D-4) untuk File.

## Upstream map

- `werkzeug/formparser.py:MultiPartParser`, `werkzeug/sansio/multipart.py:MultipartDecoder`,
  `werkzeug/http.py:parse_options_header` -> `karat-http/src/multipart.rs`.
- `frappe/app.py:make_form_dict` (request.files) -> `karat-http/src/form.rs:make_form_dict_with_files`.
- `mimetypes.guess_type`/`guess_extension` (Python 3.14) -> `karat-doc/src/file/mime.rs`.
- `frappe/core/doctype/file/file.py:File` -> `karat-doc/src/file/{mod,ops,private,perm}.rs`.
- `frappe/core/doctype/file/utils.py` -> `karat-doc/src/file/{content,store,attach}.rs`.
- `frappe/utils/image.py` -> `file/image.rs` (DEV-35); `frappe/utils/pdf.py:pdf_contains_js` -> `file/pdf.rs`
  (DEV-36).
- `frappe/handler.py:upload_file`, `check_write_permission`; `frappe/api/v2.py:upload_file`;
  `frappe/client.py:attach_file`; `frappe/desk/form/utils.py:remove_attach`;
  `frappe/core/api/file.py:get_max_file_size` -> `karat-desk/src/file_api.rs`.
- `frappe/model/document.py:copy_attachments_from_amended_from`, `_extract_images_from_text_editor`;
  `frappe/utils/file_manager.py:remove_all` -> `file/attach.rs` (dipanggil `lifecycle.rs`, `validate.rs`,
  `delete.rs`, `doc_events.rs`).
- `frappe/core/doctype/comment/comment.py:notify_change` (lampiran) -> `karat-doc/src/comment.rs`.

## Isu terbuka

- **Normalizer nama File (harness, bukan milik S10)**: `File.autoname` memakai `frappe.generate_hash(length=10)`
  (heksadesimal), bukan `make_autoname("hash")`. Nama yang kebetulan seluruhnya angka muncul (10/16)^10 ≈ 0,9% per
  File dan tidak disamarkan `normalize.rs` (aturan nama seluruhnya angka butuh bukti awalan waktu yang tidak dimiliki
  hash hex). Terlihat dua kali (oracle `1823050781`, `7790001543`; Karat `6907507687`) dan menggagalkan langkah
  secara acak. Usul: pemilik harness mengenali 10 hex utuh di `name`/`*.name` respons File, atau memasangkan nama
  10 digit di posisi yang sama bila sisi lain juga 10 hex. Sampai itu, rerun skenario `write/file/*` yang gagal hanya
  karena legenda nama 10 digit.
- Daftar REST File (`GET /api/resource/File`), `frappe.client.get_list("File")`, dan `core.api.file` berbasis
  `get_list` dijawab D-4 "hook permission_query_conditions ... file.get_permission_query_conditions" bahkan untuk
  Administrator sampai S11 memasang hook PQC File; skenario S10 membaca File per nama.
- Hapus dokumen berlampiran kini menghapus File (sebelumnya D-4 S-DOC-17); skenario M3 `write/delete/*` tetap lulus
  langkah respons terhadap Karat pribadi.

## Temuan review G1

- A-5 (CONFIRMED, minor): panic di siklus request membuang `AfterRollback::Fs`. Diperbaiki `5000383`:
  `pipeline.rs:cycle` membungkus `respond` dengan `CatchUnwind` lalu rollback penuh (termasuk aksi berkas); uji unit
  `pipeline::tests::panic_handler_rollback_dan_aksi_berkas`.

## Jumlah baris produksi

Perkiraan plan S10: 2.800–3.300 baris Rust produksi. Realisasi (12 Des 2026, tanpa blok `#[cfg(test)]`, tanpa
`py_mimetypes.json`/`gen_py_mimetypes.py`): berkas baru 4.291 (`file/*.rs` 3.214, `file_api.rs` 456,
`multipart.rs` 621) ditambah ±330 di berkas lain (`form.rs` ±170, `comment.rs` ±100, `pipeline.rs`, `error.rs`,
`flags.rs`, `controller.rs`, `guard.rs`) dikurangi ±180 baris stub yang dihapus: ±4.450, sekitar 1,4x batas atas
perkiraan (di bawah ambang 3x). Penyebab: `content.rs` (binascii, cp1250/cp1252, `filetype`), `mime.rs` (tabel
`mimetypes`), dan `ops.rs` mem-port seluruh `file.py` termasuk jalur error persis. Sisa `core.api.file.*` (zip,
folder) diperkirakan +300–400.
