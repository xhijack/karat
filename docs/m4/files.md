# M4 riset: File, unggah, aset (FR-API-6, FR-API-7, controller File)

Riset perencanaan M4, 11 Desember 2026, terhadap HEAD `2db826c`. Cakupan: `handler.upload_file`, controller File
(`core/doctype/file`), penyajian `/assets/**`, `/files/**`, `/private/files/**` (juga `/backups`, `/.well-known`
karena satu baris stub S-HTTP-06), alur lampiran Desk, dan lampiran lintas dokumen (S-DOC-17). Baris stub:
S-HTTP-03, S-HTTP-06, S-HTTP-20, S-DOC-12 (bagian File), S-DOC-17, S-PERM-01 (bagian File).

Tanda bukti: **[O]** diverifikasi ke oracle v16.63.1 (curl, Playwright, mariadb, `ls` di container) dalam riset ini;
**[S]** hanya dari membaca source `reference/frappe`; **[K]** diamati di Karat HEAD (instans pribadi `karat_m4r4`).

## 0. Ringkasan temuan

1. **Lapisan nginx menentukan bentuk respons berkas.** `/files/**` yang ada di disk dilayani nginx langsung (sudah
   ditiru `karat-http/src/nginx.rs`). `/private/files/**` dan `/backups/**` lewat Frappe, yang memeriksa izin lalu
   menjawab `X-Accel-Redirect` karena nginx oracle mengirim `X-Use-X-Accel-Redirect: True`. nginx lalu menyajikan
   berkas dari lokasi `internal` `/protected/`: header statis nginx (ETag, Last-Modified, Range, 304) ditambah header
   Frappe (`Cache-Control: private,max-age=3600,stale-while-revalidate=86400`, `Set-Cookie`, `Accept-Ranges`). Berkas
   yang hilang di disk menghasilkan halaman 404 nginx, bukan 404 Werkzeug. [O]
2. **`Content-Type` berkas privat berasal dari `mimetypes` Python 3.14 (+ `/etc/mime.types` container) atas
   `File.file_name`**, sedangkan berkas publik memakai `mime.types` nginx. Contoh: `.csv` privat `text/csv`, publik
   `application/octet-stream`. `file_type` File juga dari tabel Python (`.exe` → `COM`). Karat butuh tabel `mimetypes`
   hasil generator dari container oracle. [O]
3. **Dedup `content_hash` (md5) per `is_private`.** Isi sama menghasilkan `file_url` lama tanpa menulis disk, tetapi
   `file_name` klien tetap disimpan. Nama sama dengan isi beda menghasilkan akhiran `content_hash[-6:]`. Unggah ulang
   ke dokumen yang sama tetap membuat baris File baru. [O]
4. **Bug upstream yang terlihat di disk:** `_delete_file_on_disk` mencari pemakai lain hanya berdasarkan
   `content_hash`, tanpa `is_private`. Bila salinan publik dan privat dari isi yang sama dihapus berurutan, satu
   berkas yatim tertinggal di disk. Mendaftarkan ulang berkas disk itu lewat `file_url` lalu menulis **salinan baru**
   berakhiran hash. [O]
5. **Upload lampiran Desk menyentuh lebih dari controller File.** Setiap File terlampir membuat Comment
   `Attachment`, dan setiap hapus membuat `Attachment Removed`. Akibatnya `docinfo_update` dikirim dua kali (`add`
   lalu `update`), `list_update` File dikirim, dan Desk memanggil `QUERY frappe.desk.form.load.get_docinfo`.
   Acceptance "upload lampiran" karena itu bergantung pada Comment `after_insert`/`on_update` (bagian S-DOC-12 milik
   Comment) dan pada docinfo yang memuat Comment (S-DOC-10, hook `has_permission` Comment S-PERM-01). Seed KT Types
   `ktt-*` sudah punya 12 Comment `Attachment`, jadi `getdoc` KT Types di Karat sekarang D-4. [O][K]
6. **Multipart mengikuti Werkzeug 3.1.9** dengan `max_form_memory_size=None` (dipatch Frappe) dan `max_form_parts=1000`
   (lebih dari itu 413). Key pertama yang menang. Byte bukan UTF-8 menjadi U+FFFD. Bagian terpotong dibuang. Bagian
   ber-`filename` masuk `request.files`, bukan `form_dict`. `csrf_token` boleh dikirim sebagai field form. Batas
   body untuk `/api/method/upload_file` memakai `get_max_file_size()` (System Settings), path lain memakai
   `conf.max_file_size`. Untuk `/api/v2/method/upload_file` berlaku batas path lain. [O][S]
7. **Kuirk upstream lain:** `is_private="0"` (string) bernilai truthy, sehingga berkas temp `.temp-<nama>` ditulis di
   `private/files` [O]. `form_dict.file_size` menimpa `File.file_size` di `validate` (`999` → 999, `abc` → 0) [O].
   Pesan "X not found" dari `check_write_permission` (dokumen `new-…`) bocor ke `_server_messages` saat validasi
   gagal [O]. `file_url` lokal yang tidak ada di disk menghasilkan 500 `FileNotFoundError` [O]. PDF rusak menghasilkan
   500 `PdfStreamError`/`PdfReadError` [O]. Berkas `.html` privat tidak bisa diunduh, karena rewrite nginx menjadi
   301 lalu 403 [O].
8. **Kondisi Karat sekarang:** `/assets/**` dan `/files/**` publik sudah nyata. Yang masih D-4: multipart,
   `upload_file` v1 dan v2, `/private/files`, `/backups`, `get_max_file_size`, `remove_attach`, `get_docinfo`,
   `getdoc File` (karena `__init__` File di manifest), list File untuk user terbatas, dan hapus dokumen berlampiran.
   Guest `POST upload_file` dijawab 501, sedangkan oracle 403. [K]

## 1. Sumber upstream yang dibaca

| Path (reference/frappe) | Fungsi (baris) |
| --- | --- |
| `frappe/handler.py` | `ALLOWED_MIMETYPES` (28–46), `upload_file` (131–241), `check_write_permission` (244–258), `download_file` (261–277), `execute_cmd`/`is_valid_http_method` (68–113) |
| `frappe/app.py` | `application` (108–170; `/backups` 136, `/private/files/` 139, `/.well-known/` 142–149), `init_request` (190–220; batas `upload_file` 209–214), `Request.max_form_memory_size = None` (49) |
| `frappe/utils/response.py` | `build_response`/`as_raw`/`as_json` (91–156), `download_backup` (275–291), `download_private_file` (294–306), `FORCE_DOWNLOAD_EXTENSIONS` (309–324), `send_private_file` (327–358) |
| `frappe/core/doctype/file/file.py` | `URL_PREFIXES`, `FILE_ENCODING_OPTIONS` (44–47); `File.__init__` (80–87), `is_remote_file` (89–92), `autoname` (94–103), `before_insert` (105–146), `after_insert` (148–150), `create_attachment_copy` (152–173), `before_validate` (175–177), `validate` (179–205), `validate_attachment_change` (207–221), `validate_attachment_references` (223–241), `enforce_public_file_restrictions` (243–250), `normalize_file_url` (252–278), `validate_private_file_access` (285–313), `on_trash` (319–326), `on_rollback` (328–360), `validate_file_path` (369–382), `validate_file_url` (384–393), `handle_is_private_changed` (395–470), `validate_attachment_limit` (483–509), `validate_remote_file` (511–515), `set_folder_name` (517–526), `set_file_type` (528–537), `validate_file_on_disk` (539–547), `validate_file_extension` (549–563), `check_content` (565–569), `validate_duplicate_entry` (571–599), `set_file_name` (601–611), `generate_content_hash` (613–622), `make_thumbnail` (624–665), `validate_empty_folder` (667–670), `validate_protected_file` (672–707), `_delete_file_on_disk` (709–724), `unzip` (726–799), `get_content` (804–840), `get_full_path` (842–875), `write_file` (877–893), `save_file` (895–975), `save_file_on_filesystem` (977–986), `check_max_file_size` (988–1000), `delete_file_from_filesystem` (1009–1015), `is_downloadable` (1017), `create_attachment_record` (1024–1032), `add_comment_in_reference_doc` (1034–1040), `set_is_private` (1042–1047), `optimize_file` (1058–1089), `unique_url` (1091–1099), `has_permission` (1129–1166), `get_permission_query_conditions` (1169–1219), `_scoped_attachment_condition` (1222–1238), `_split_doctypes_by_owner_constraint` (1241–1257), `_split_doctypes_by_user_permissions` (1260–1286), `_get_user_permission_field_conditions` (1289–1318) |
| `frappe/core/doctype/file/file.json` | field, `sort_field creation DESC`, `track_changes 1`, DocPerm System Manager + All (create/delete/read/write), tanpa `autoname` |
| `frappe/core/doctype/file/utils.py` | `make_home_folder` (26), `delete_file` (179–196), `get_content_hash` (213–216), `generate_file_name` (219–234), `get_file_name` (237–243), `extract_images_from_doc` (246–252), `extract_images_from_html` (255–312), `get_random_filename` (319–324), `update_existing_file_docs` (327–336), `attach_files_to_document` (339–406), `relink_files` (409–440), `relink_mismatched_files` (443–474), `decode_file_content` (477–482), `find_file_by_url` (485–498), `get_safe_file_name` (501–502), `check_path_safety` (505–515) |
| `frappe/core/api/file.py` | `unzip_file` (9–13), `get_attached_images` (16–38), `get_files_in_folder` (41–61), `get_files_by_search_text` (64–81), `get_max_file_size` (84–90), `get_max_extract_size`/`members` (93–102), `get_file_chunk_size` (105–106), `create_new_folder` (109–117), `move_file` (120–131), `zip_files` (134–139) |
| `frappe/utils/file_manager.py` | `remove_all` (250–268), `remove_file` (271–298), `is_safe_path` (440–449), `safe_b64decode` |
| `frappe/model/delete_doc.py` | `delete_doc` → `remove_all(..., from_delete=True)` (209) |
| `frappe/model/document.py` | `insert` (urutan `_validate_links` → `before_insert`, 698–760), `copy_attachments_from_amended_from` (866–885), `add_comment` (2066–2087), `deferred_insert` (2310–2325), `relink_mismatched_files` (751) |
| `frappe/desk/form/save.py` | `savedocs` `__temporary_name` (15–29) |
| `frappe/desk/form/utils.py` | `remove_attach` (20–24) |
| `frappe/desk/form/load.py` | `get_docinfo` (93–138), `add_comments` (141–175), `get_attachments` (191–205) |
| `frappe/core/doctype/comment/comment.py` | `after_insert` (59–67), `on_update` (76–88), `notify_change` (94–113), `get_document_comments` (181–220), `update_comment_in_doc` (222–239) |
| `frappe/integrations/doctype/google_settings/google_settings.py` | `get_file_picker_settings` (28–40) |
| `frappe/integrations/oauth2.py` | `handle_wellknown` (294–308) |
| `frappe/core/doctype/access_log/access_log.py` | `make_access_log` (49–77, `deferred_insert`) |
| `frappe/utils/image.py` | `strip_exif_data` (27–48), `optimize_image` (51–82) |
| `frappe/utils/pdf.py` | `pdf_contains_js` (486–540, pypdf) |
| `frappe/boot.py` | `max_file_size`, `file_chunk_size` (177–180) |
| `frappe/hooks.py` | `doc_events["*"]` `attach_files_to_document` (`on_update`, `on_update_after_submit`), `on_trash` `unlink_deleted_document` (221–262), `has_permission`/`permission_query_conditions` File (158, 187), `override_whitelisted_methods` File lama (478–488), `write_file_keys` (98), `ignore_links_on_delete` (499–) |
| `frappe/auth.py` | `validate_csrf_token` (86–102: header atau `form_dict.pop("csrf_token")`) |
| `frappe/permissions.py` | `SYSTEM_USER_ROLE = "Desk User"` (35), `get_doctypes_with_read` (503–504) |
| `frappe/core/doctype/user/user.py` | `has_desk_access` (473–482) |
| `frappe/public/js/frappe/file_uploader/FileUploader.vue` | preflight (338–356), `upload_files` (529–545), `upload_file` + chunk + `FormData` (585–767), default `private`/`optimize` (433, 442) |
| `frappe/public/js/frappe/form/sidebar/attachments.js` | `remove_attachment` (659–684), `new_attachment` (685–712), `attachment_uploaded` (720–728) |
| `frappe/public/js/frappe/form/controls/attach.js` | `clear_attachment`, `set_upload_options` (fieldname, `make_attachments_public`) |
| Lingkungan oracle | `/etc/nginx/conf.d/frappe.conf` (frontend), Werkzeug 3.1.9 (`max_form_parts` 1000), Python 3.14.8 `mimetypes` (`/etc/mime.types`, 1612 entri) |

## 2. Perilaku presisi

### 2.1 Urutan request Desk

**Lampiran lewat sidebar form** (user_limited, `KT Simple`, Playwright terhadap oracle) [O]:

1. Klik `.add-attachment-btn` akan membuka `frappe.ui.FileUploader` dengan `folder: "Home/Attachments"`, `doctype`,
   `docname`, dan tanpa `fieldname`.
2. `POST /api/method/frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings` (body
   kosong, header `X-Frappe-CSRF-Token` dan `X-Requested-With`) dijawab `{"message":{}}` (Google Settings mati).
3. `POST /api/method/frappe.core.api.file.get_max_file_size` dijawab `{"message":26214400}` (System Settings
   `max_file_size=0` → conf → 25 MiB).
4. Klik Upload: XHR `POST /api/method/upload_file`, `multipart/form-data` dengan field berurutan `file` (blob, nama
   asli), `is_private` (`1`: default privat kecuali `make_attachments_public`), `folder`, `total_file_size`, `doctype`,
   `docname`. `fieldname` hanya untuk field Attach; `optimize=true` hanya untuk gambar > 200 KB yang bukan SVG;
   `chunk_index`/`total_chunk_count`/`chunk_byte_offset` hanya bila berkas > `boot.file_chunk_size`. Header:
   `Accept: application/json`, `X-Frappe-CSRF-Token`, **tanpa** `X-Requested-With`.
5. Respons 200 `{"message": <File as_dict tanpa null>}`. Realtime ke room dokumen: `docinfo_update`
   `{"action":"add",...}` lalu `{"action":"update",...}` (Comment `Attachment`). Realtime ke room doctype File:
   `list_update {"doctype":"File","name":...,"user":...}`.
6. `on_success` memanggil `attachment_uploaded` lalu `frm.sidebar.reload_docinfo()`, yaitu
   `QUERY /api/method/frappe.desk.form.load.get_docinfo` (`application/x-www-form-urlencoded`,
   `doctype=KT+Simple&name=<dn>`), dijawab `{"docinfo": {...}}` (key `docinfo` di tingkat atas, tanpa `message`).
7. Hapus lewat pill sidebar dan konfirmasi:
   `DELETE /api/method/frappe.desk.form.utils.remove_attach` (`fid`, `dt`, `dn`, urlencoded) dijawab `{}`. Realtime
   `docinfo_update` `add` dan `update` (Comment `Attachment Removed`, `content` = `file_name`). Lalu `QUERY get_docinfo`.
8. Browser lain yang membuka form yang sama hanya menerima `docinfo_update` untuk `attachment_logs` (timeline).
   **Daftar lampiran di sidebar browser itu tidak bertambah** sampai muat ulang [O]. Demo realtime dua browser
   (acceptance 2) jangan memakai daftar lampiran.

**Field Attach** (`attach.js`): uploader membawa `fieldname = df.fieldname`. Setelah sukses, `frm.set_value(field,
file_url)`. Pada dokumen baru, `docname = "new-<doctype-slug>-<hash>"` sehingga File menempel ke nama sementara.
Saat simpan, `savedocs` memasang `doc.__temporary_name = doc.name` bila `__islocal` dan nama berawalan
`new-<doctype-slug>`, lalu `relink_mismatched_files` memindahkan File ke nama akhir (2.7). "Clear" memanggil
`remove_attachment_by_filename` → `remove_attach`, lalu `frm.save()` (atau `save("Update")` untuk dokumen submitted)
[S].

**Text Editor:** Desk v16 mengunggah gambar lewat `upload_file`. Data URL `<img src="data:...">` hanya datang dari
klien API atau tempel HTML, dan diekstrak saat validasi (2.7) [S][O].

**Boot:** `max_file_size` dan `file_chunk_size` sudah ada di boot Karat (`karat-desk/src/boot/keys.rs:71-82`) [K].

### 2.2 `init_request`: batas body, multipart, CSRF

1. `max_content_length`: bila `request.path.startswith("/api/method/upload_file")`, nilainya
   `get_max_file_size()` = `cint(SS.max_file_size)*1048576 or cint(conf.max_file_size) or 25 MiB`. Path lain:
   `cint(conf.max_file_size) or 25 MiB`. `/api/v2/method/upload_file` dan `/api/method/frappe.handler.upload_file`
   memakai cabang kedua [S]. Melewati batas menghasilkan 413 halaman Werkzeug "Request Entity Too Large" [O: body
   26.214.401 byte]. Sebelum itu nginx `client_max_body_size 50m` sudah memotong (halaman 413 nginx) [S, config]. Karat
   belum meniru batas nginx 50m [K].
2. Multipart (`werkzeug.formparser`, 3.1.9) [O]:
   - Lebih dari 1000 bagian dijawab 413 (`max_form_parts`). `max_form_memory_size=None` (`app.py:49`), jadi field
     besar tidak dibatasi selain `max_content_length`.
   - `Content-Type: multipart/form-data` tanpa `boundary`, atau body sampah, membuat form kosong tanpa error.
   - Bagian terakhir yang terpotong (tanpa boundary penutup) dibuang tanpa error.
   - Nilai field di-decode UTF-8 dengan `errors="replace"`. `charset` per bagian diabaikan.
   - Key duplikat: `args.update(request.form)` memakai nilai **pertama**. Field form menimpa key query yang sama
     (perilaku `update_first_wins` Karat yang sudah ada).
   - Bagian ber-`filename` masuk `request.files` dan tidak pernah masuk `form_dict`.
3. CSRF (`auth.py:validate_csrf_token`): token dari header atau `form_dict.pop("csrf_token")`. Field multipart
   `csrf_token` diterima [O]. Tanpa token dijawab 400 `CSRFTokenError` "Invalid Request" [O]. Sesi website user
   tidak punya `csrf_token`, jadi lolos tanpa token [O].

### 2.3 `upload_file` langkah demi langkah (`handler.py:131-241`)

Endpoint: `/api/method/upload_file` (cmd `upload_file` → `handler.globals()`), `/api/method/frappe.handler.upload_file`,
`/api/v2/method/upload_file` (aturan v2 `methods=["POST"]`, dipanggil langsung **tanpa** `is_whitelisted` dan
`is_valid_http_method`, hasilnya `{"data": ...}`). Dekorator: `allow_guest=True, methods=["POST"]` [S][O].

1. **Guest:** bila System Settings `allow_guests_to_upload_files` truthy, maka `ignore_permissions=True`. Bila juga
   `allowed_doctypes_for_guest_uploads` (baris), `form_dict.doctype` di luar daftar dijawab `PermissionError` "Guests
   are not allowed to upload files for {0} Doctype". Selain itu `raise frappe.PermissionError` polos: 403
   `{"exc_type":"PermissionError"}` tanpa `_server_messages` [O: setelan oracle 0].
2. **User login:** `user = frappe.get_lazy_doc("User", session.user)`, `ignore_permissions=False`.
3. Baca `form_dict`: `is_private` (**string**, apa adanya), `doctype`, `docname`, `fieldname`, `file_url`,
   `folder or "Home"`, `method`, `file_name`, `optimize`.
4. `library_file_name`: `frappe.has_permission("File", doc=<nama>, throw=True)` (403 "No permission for File X",
   pesan "Not allowed via controller permission check" [O]), lalu `is_private`, `file_url`, dan `file_name` diambil
   dari File itu.
5. `check_write_permission(doctype, docname)` bila tidak `ignore_permissions`:
   - Tanpa `doctype`: lewat.
   - Tanpa `docname`: `frappe.has_permission(doctype, "write", throw=True)`. Izin level DocType memperhitungkan
     DocShare. Contoh: user_limited lolos untuk `KT Types` karena punya DocShare `write` `ktt-shared-1` [O].
   - Dengan `docname`: `get_lazy_doc(doctype, docname, check_permission="write")`. Bila `DoesNotExistError` (nama
     `new-…`): `frappe.new_doc(doctype).check_permission("write")`. Pesan "X Y not found" dari `get_lazy_doc` **tetap
     di `message_log`** (2.4 langkah 9, jebakan J8) [O].
   - Ditolak: 403 `PermissionError`, `_server_messages` "User … does not have doctype access via role permission for
     document …", `_error_message` "No permission for KT Types" [O].
6. Bila ada `files["file"]`: `filename = file.filename`. Chunk bila `chunk_index` dikirim (`int()` atas
   `chunk_index`, `total_chunk_count`, `chunk_byte_offset`). Temp `get_files_path(".temp-" + safe(filename),
   is_private=is_private)`: string `"0"` truthy, jadi temp ditulis di `private/files` [O]. Mode `ab` untuk chunk > 0,
   selain itu `wb`, lalu `seek(offset)` dan tulis. Bila `tell() < int(total_file_size or 0)` atau bukan chunk
   terakhir, `return` (respons `{}` 200) [O]. Chunk terakhir: baca temp, `unlink`, `content_type =
   guess_type(filename)`. `optimize` truthy dan `image/*` menjalankan `optimize_image(content, content_type,
   max_width?, max_height?)` (PIL).
7. `frappe.local.uploaded_file(_url|name)` diisi, untuk `method`.
8. Bila ada `content` dan (Guest atau `not user.has_desk_access()`, yaitu tidak ada Has Role dengan `desk_access=1`):
   `guess_type(filename)[0]` di luar `ALLOWED_MIMETYPES` dijawab 417 `ValidationError` "You can only upload JPG, PNG,
   GIF, PDF, TXT, CSV or Microsoft documents." (user_website, `.html`) [O].
9. `method`: `frappe.get_attr(method)`, `is_whitelisted`, `is_valid_http_method`, lalu `method()` tanpa argumen. Di
   frappe tidak ada pemakai `uploaded_file` selain app [S].
10. Selain itu: `frappe.get_doc({"doctype":"File", attached_to_doctype, attached_to_name, attached_to_field, folder,
    file_name, file_url, is_private: cint(is_private), content}).save(ignore_permissions=...)`, lalu dikembalikan
    sebagai `message` (`as_dict(no_nulls)`: tanpa `content`/`decode`, key null dibuang, urutan meta) [O].

Varian dari klien yang diverifikasi [O]:

| Masukan | Hasil |
| --- | --- |
| `file_url=https://…` (urlencoded, tanpa multipart) | File remote, `file_size 0`, tanpa `content_hash`, `file_type` dari ekstensi |
| `file_url=http://oracle.localhost/files/x` | `normalize_file_url` membuang prefiks site → `/files/x` |
| `file_url=ftp://x/y` | 417 `ValidationError` "Cannot access file path ftp://x/y" (`get_full_path`) |
| `file_url=/files/../../site_config.json` | 417 "The File URL you've entered is incorrect", judul "Invalid File URL" |
| `file_url=/files/<tidak ada>` | **500** `FileNotFoundError: [Errno 2] No such file or directory: './oracle.localhost/public/files/<nama>'` |
| tanpa berkas dan tanpa `file_url` | 417 `MandatoryError` "Fields \`file_name\` or \`file_url\` must be set for File" |
| `file_url=/private/files/<milik dokumen yang tak terbaca>` oleh user_perm | 403 "You do not have permission to access this file"; `_server_messages[0]` "Not allowed for KT Simple: …" |
| `file_url=/private/files/./<sama>` | sama, `normalize_file_url` |
| user_limited `file_url` privat yang bisa ia baca | File baru menunjuk berkas yang sama |
| `file_size=999` / `file_size=abc` (form) | `file_size` 999 / 0 (menimpa nilai hitungan) |
| `folder=<tidak ada>` | 417 `LinkValidationError` "Could not find Folder: …" sebelum `before_insert`, jadi tidak ada tulis disk |
| `fieldname="bad field!"`, `docname=new-…` | 417 "The fieldname you've specified in Attached To Field is invalid", `_server_messages` diawali "KT Simple new-… not found"; berkas sempat ditulis lalu dihapus `on_rollback` (mtime direktori berubah, berkas tidak ada) |
| PDF valid | 200 |
| PDF dengan `/JS` | 417 "This PDF cannot be uploaded as it contains unsafe content." (sebelum tulis disk) |
| `.pdf` berisi teks | **500** `PdfStreamError` "Stream has ended unexpectedly" |
| PDF tanpa xref | **500** `PdfReadError` "startxref not found" |
| GET `/api/method/upload_file` | 403 "Not permitted" (`is_valid_http_method`; Administrator dapat `exc`) |
| GET `/api/v2/method/upload_file` | 417 `{"errors":[{"type":"ValidationError",…"App upload_file is not installed"}]}` (jatuh ke `/method/<method>`) |
| POST v2 Guest | 403 `{"errors":[{"type":"PermissionError"}]}` |
| POST `/api/resource/File` `{"file_name","content":<b64>,"decode":1}` dan `frappe.client.insert` dengan `content` teks | File dibuat dan berkas ditulis; respons tanpa `content` |

### 2.4 Controller File (insert)

Urutan `Document.insert` (`document.py:698-760`): `_set_defaults`, `set_user_and_timestamp`, `check_permission("create")`,
`_validate_links` (**sebelum** `before_insert`), `before_insert`, `set_new_name` (`autoname`), `before_validate`,
`validate`, `db_insert`, `after_insert`, `relink_mismatched_files`, `run_post_save_methods` (`on_update` dan
`doc_events["*"]`) [S].

`__init__`: `self.content = self.get("content") or b""`, `self.decode = self.get("decode", False)`. Karena manifest
mencatat `init`, `CoreController::has_hook` benar untuk semua event dan `getdoc File` di Karat sekarang D-4 [K].

`before_insert` [S, sebagian O]:

1. `attached_to_doctype` tanpa `attached_to_name` membuat `attached_to_doctype` dan `attached_to_field` menjadi None
   [O: user_limited `doctype=KT Types` tanpa `docname`].
2. `file_url = unquote(file_url)` atau `""`, lalu `normalize_file_url`: prefiks `get_url()` dibuang, segmen `..`
   ditolak, `.` dan `//` dirapikan dengan `posixpath.normpath` untuk `/private/files/` dan `/files/`. Nama kosong
   ditolak.
3. `set_folder_name`: bila folder kosong, ber-`attached_to_doctype` mendapat `get_value(File, {is_attachments_folder:1})`,
   bukan home mendapat `"Home"`. `upload_file` selalu mengirim folder (`or "Home"`), jadi lampiran tanpa `folder`
   tetap di `Home` [O].
4. `set_is_private`: bila belum privat dan `file_url` berawalan `/private`, maka `is_private=1`.
5. `set_file_name`: tanpa `file_name` dan `file_url` dijawab `MandatoryError`. Tanpa `file_name`: stem dan ekstensi
   dari segmen terakhir `file_url` sebelum `?`, dipotong ke `VARCHAR_LEN` (140). Selain itu `/` dibuang dari
   `file_name`; `%#?` tetap [O: `research-m4 sp+é%#?.txt`].
6. `validate_attachment_limit`: `max_attachments` DocType tujuan. Jumlah ≥ batas dijawab `AttachmentLimitReached`
   "Maximum Attachment Limit of **n** has been reached for DT DN.", judul "Attachment Limit Reached".
7. `set_file_type`: `guess_type(file_name)[0]`, lalu `guess_extension()` tanpa titik, huruf besar (`TXT`, `CSV`,
   `PNG`, `PDF`, `HTML`; `.exe` → `COM`).
8. `validate_file_extension`: hanya bila ada `frappe.request` dan System Settings `allowed_file_extensions` (baris,
   huruf besar) diisi. Di luar daftar: `FileTypeNotAllowed` "File type of {EXT} is not allowed".
9. `validate_private_file_access`: bila `file_url` dimiliki File privat lain dan user bukan Administrator, bukan
   owner salah satunya, dan tidak lolos `has_permission(read)` salah satunya: 403 "You do not have permission to
   access this file".
10. Folder: `file_url` terisi ditolak ("A folder cannot have a File URL"), lalu selesai.
11. `flags.copy_from_existing_file` (dari `create_attachment_copy`): wajib `file_url`, tanpa proses blob.
12. Remote (`file_url` berawalan `http://`, `https://`, `/api/method/`; atau tanpa `file_url` dan tanpa `content`):
    `content_hash=None`, `validate_remote_file` (buang prefiks site untuk URL site yang memuat `/files/`).
13. Lokal: `save_file(content=self.get_content())`, `flags.new_file=True`, daftarkan `on_rollback`, lalu
    `validate_duplicate_entry` (2.4b).

`get_content` [S]: folder ditolak. `validate_file_path` (`realpath` harus di dalam `public/files` atau
`private/files` sesuai `is_private`). Bila `content` ada, `_content = content`, lalu base64 bila `decode`
(`decode_file_content`: buang sampai koma pertama, `safe_b64decode`). Bila tidak, baca disk dari `get_full_path`:
berkas tanpa jenis `filetype` dan bukan OLE2 di-decode teks berurutan `utf-8-sig`, `utf-8`, `windows-1250`,
`windows-1252`. **Isi berkas yang dibaca ulang bisa berubah**: BOM dibuang dan cp125x menjadi UTF-8 saat
`save_file` menulis salinan (J10).

`save_file` (`file.py:895-975`) [S, dedup O]:

1. `flags.original_content = get_content()` bila bukan `new_file`.
2. `is_private = cint(is_private)`. `content_type = guess_type(file_name)`. JPEG ditambah System Settings
   `strip_exif_metadata_from_uploaded_images` (**oracle: 1**) menjalankan `strip_exif_data`: hanya bila ada EXIF,
   dengan `exif_transpose` dan simpan ulang PIL.
3. `file_size = check_max_file_size()` (`MaxFileSizeReachedError` "File size exceeded the maximum allowed size of
   {MB} MB", ditambah "<br>You can increase the limit from System Settings." bila boleh menulis System Settings).
4. `content_hash = md5(_content)`.
5. Duplikat `get_value(File, {content_hash, is_private}, [file_url, name])` (baris pertama). Bila berkasnya ada di
   disk: `file_url` duplikat dipakai bila berkas ini belum ada di disk atau belum ber-URL. `file_exists=True`.
6. Bila tidak ada duplikat: `file_name = generate_file_name(file_name, suffix=hash[-6:], is_private)`. Nama dipakai
   apa adanya bila path belum ada; selain itu `stem+suffix+ext`; bila itu pun ada, `stem+generate_hash(6)+ext`
   (rekursif). Lalu hook app `before_write_file(file_size)` dan `write_file` (bila ada hook app, hook itu yang
   menulis). Tanpa hook: `save_file_on_filesystem`, yaitu `file_url = /files/` atau `/private/files/` +
   `get_safe_file_name(file_name)` (`/\%?#` diganti `_`), lalu `write_file`: `check_content` (PDF `/JS`), tulis
   `wb+`, `fsync`, daftarkan `on_rollback`.

`validate_duplicate_entry` (b): baris lain dengan `content_hash`/`is_private` sama, plus `attached_to_*` bila
terlampir. Bila ditemukan dan ada di disk, `file_url` duplikat dipakai. Upload ulang isi yang sama ke dokumen yang
sama tetap menghasilkan **baris baru** [O].

`autoname`: folder bernama `folder/file_name` (atau `file_name` untuk home). Selain itu `generate_hash(10)` [O: nama
10 karakter].

`before_validate` → `validate_attachment_change` (hanya dokumen lama): bila dipindah (`attached_to_*` berubah),
dokumen lama harus lolos `check_permission("write")`. Bila dipindah atau `file_url` berubah, jalankan
`validate_protected_file` [S].

`validate` (`file.py:179-205`) [S, sebagian O]:

1. Folder dengan `file_url` ditolak.
2. Remote: `content_hash=None`.
3. `validate_attachment_references`: `attached_to_name` harus str atau int. `attached_to_field` yang cocok
   `SPECIAL_CHAR_PATTERN` ditolak [O]. Bila tidak `ignore_permissions`, `check_write_permission(dt, dn)` dijalankan
   lagi.
4. `enforce_public_file_restrictions`: publik dan System Settings `only_allow_system_managers_to_upload_public_files`
   menjalankan `only_for("System Manager")`, gagal dengan "Only System Managers can make this file public."
   (catatan: `except PermissionError` menangkap builtin Python, bukan `frappe.PermissionError`, jadi yang muncul
   adalah 403 dari `only_for`; J11).
5. Dokumen lama dengan `file_url` berubah: unquote, normalize, `validate_private_file_access`.
6. Dokumen lama dengan `is_private` berubah: `handle_is_private_changed` (2.4c).
7. `validate_file_path`, `validate_file_url` (lokal harus `/files/` atau `/private/files/`, selain itu "URL must start
   with http:// or https://"), `validate_file_on_disk` ("File {url} does not exist", `IOError`).
8. `file_size = frappe.form_dict.file_size or file_size` [O].

`after_insert`: bukan folder menjalankan `create_attachment_record`: `add_comment("Attachment", "<a href='{quote(url,
safe='/:')}' target='_blank'>{escape_html(file_name)}</a>" + lock icon bila privat)`. Comment `validate` melakukan
sanitasi menjadi `<a href="…" target="_blank" rel="noopener noreferrer">…</a> <i class="fa fa-lock
text-warning"></i>` [O]. Dokumen tujuan yang tidak ada menyebabkan `DoesNotExistError` ditelan dan
`frappe.clear_messages()` membersihkan **seluruh** `message_log` (J8) [S, efek O]. Tidak ada Version untuk insert
File [O].

`handle_is_private_changed` (c) [O]: berkas dipindah antara `public/files/<nama>` dan `private/files/<nama>` dengan
`shutil.move`. Sumber tidak ada: `FileNotFoundError` "Cannot find file {path} on disk". Target sudah ada:
`FileExistsError` "A file with same name {path} already exists". `flags.original_path` dan `on_rollback`
didaftarkan. `update_existing_file_docs` (UPDATE semua File ber-hash sama: `file_url`, `is_private`). Bila
terlampir dan field-nya ketemu (`fetch_attached_to_field` memuat dokumen induk dan mencari nilai sama), nilai field
induk diperbarui (`set_value`/`set_single_value`). Version File tercatat (`track_changes`):
`{"changed":[["is_private",1,0],["file_url","/private/files/x","/files/x"]]}` [O].

`on_trash` (`file.py:319-326`): folder Home/Attachments ditolak ("Cannot delete Home and Attachments folders"),
`validate_empty_folder` (`FolderNotEmpty`), `validate_protected_file` (induk submitted + `protect_attached_files`
ditolak "This file is attached to a protected document and cannot be changed or deleted.", judul "Protected File";
induk cancelled boleh bila punya izin delete), `after_commit.add(_delete_file_on_disk)`. Bukan folder:
`add_comment_in_reference_doc("Attachment Removed", file_name)` [O]. `no_feed_on_delete` (tanpa feed "Deleted"),
tetapi Deleted Document tetap ditulis [O].

`_delete_file_on_disk` (setelah commit): bila `content_hash` ada dan **tidak ada File lain dengan hash itu (tanpa
filter `is_private`)**, hapus `file_url` dan `thumbnail_url`. Selain itu hanya `thumbnail_url` (J1) [O].
`delete_file(path)`: `..` ditolak. `os.path.split(path.strip("/"))`: `parts[0] == "files"` berarti `public/files`,
selain itu `private/files`. Hapus bila ada.

`on_rollback`: `new_file` → hapus berkas. `original_content` → tulis ulang isi lama. `original_path` → pindahkan
balik [S; `new_file` O].

### 2.5 Permission File

`has_permission(doc, ptype, user)` (`file.py:1129-1166`) [S, keputusan O]:

1. Administrator: True.
2. Publik dan `ptype` `read` atau `select`: True.
3. Bukan Guest dan owner: True.
4. Bukan Guest, `ptype` di `read`/`write`/`share`/`submit`, dan DocShare File dengan right itu: True.
5. Terlampir: `get_lazy_doc(dt, dn)`. `ModuleNotFoundError`/`ImportError` menghasilkan False. `DoesNotExistError`
   menghasilkan `clear_last_message()` lalu False. `write`/`create`/`delete` memakai `ref.has_permission("write")`,
   ptype lain memakai `ref.has_permission("read")`.
6. Selain itu False ("Not allowed via controller permission check").

`get_permission_query_conditions(user)` (`file.py:1169-1219`) [S, hasil O]:

- Administrator: `""`.
- Tanpa role `Desk User` (website user): `` `tabFile`.`owner` = <user> ``. user_website hanya melihat miliknya [O].
- Lainnya: OR dari `is_private = 0`, `(attached_to_doctype IS NULL AND owner = user)`,
  `attached_to_doctype IN (<DocType terbaca terbuka>)`, ditambah per DocType `if_owner` (`requires_owner_constraint`)
  dan per DocType yang dibatasi User Permission (`EXISTS (SELECT 1 FROM tab<DT> WHERE name = attached_to_name AND
  <syarat>) OR attached_to_name IN (<shared>)`). DocType terbaca berasal dari `get_doctypes_with_read`, difilter ke
  DocType yang ada. Single selalu terbuka. User Permission tidak rekursif (`ifnull(f,'')='' OR f IN (...)`, atau
  `f IN (...)` bila `apply_strict_user_permissions`).
- [O] user_limited melihat semua File publik, File privat miliknya, dan File privat terlampir ke `KT Simple`
  (termasuk `attached_to_name` `new-…` yang tidak ada). user_perm (User Permission `KT Simple`=`kt-simple-seed-1`)
  tidak melihat File privat yang terlampir ke `KT Simple` lain. Tanpa `order_by`, REST v1 tidak memakai ORDER BY
  (urutan rencana MariaDB berbeda antar user, M2 `docs/m2/api.md:30`). Skenario wajib memberi `order_by`.

Izin role File: System Manager (semua) dan **All** (create/delete/read/write) (`file.json`). Insert File oleh user
login lolos `create` karena owner = user [S]. user_website dapat mengunggah tanpa lampiran [O].

### 2.6 Penyajian berkas

| Path | Siapa yang menjawab | Perilaku |
| --- | --- | --- |
| `/assets/**` | nginx `location /assets { try_files $uri =404; }` | statis dari `sites/assets`; tidak ada: 404 nginx. Karat: `nginx.rs:assets` [K] |
| `/files/**` ada di `public/` | nginx `try_files /<site>/public/$uri @webserver` | statis nginx (mime.types, ETag `"<mtime>-<size>"`, Range); `^/files/.*.(htm\|html\|svg\|xml)` (regex tanpa jangkar akhir) menambah `Content-disposition: attachment` [O]. Karat nyata [K] |
| `/files/**` tidak ada | `@webserver`, website `get_response` | 404 halaman website `NotFoundPage` (`<title>Not Found</title>`, `X-Page-Name: 404`, cookie Guest) [O]. Karat: D-4 S-WWW-01 (topik www) [K] |
| `.../x.html`, `/x/` | rewrite nginx `location /` | 301 lebih dulu, berlaku juga untuk `/private/files/x.html` (→ `/private/files/x` → 403). Karat nyata (`nginx.rs:rewrite_target`) |
| `/private/files/**` | `download_private_file` | Guest: 403 Werkzeug "You don't have permission to access this file". `find_file_by_url(path, name=form_dict.fid)`: semua File dengan `file_url` = path (`request.path` sudah di-decode), lalu yang pertama lolos `is_downloadable` (= `has_permission(read)`). Tidak ada: 403 yang sama. Lalu `make_access_log(doctype="File", document, file_type=ext)` (deferred insert Redis) dan `send_private_file` [O] |
| `/backups/**` | `download_backup` | bukan System Manager/Administrator: 403 "You need to be logged in and have System Manager Role to be able to access backups." `make_access_log(report_name="Backup")`, `check_path_safety`, `send_private_file`. Berkas tidak ada: 404 nginx [O] |
| `/.well-known/security.txt` | | http: 404 Werkzeug (sudah nyata di Karat) |
| `/.well-known/openid-configuration` dll. | `oauth2.handle_wellknown` | 200 JSON OAuth provider; path lain 404 Werkzeug [O] |
| `GET /api/method/download_file?file_url=` | `handler.download_file` (`allow_guest`) | File pertama yang `is_downloadable`, selain itu 403 polos. Respons `as_raw`: `Content-Type: text/plain; charset=utf-8` (mimetype dari nama, charset Werkzeug untuk `text/*`), `Content-Disposition: attachment; filename=<basename url>`, `Cache-Control: no-store,…` [O]. `filename.encode().decode("unicode-escape")` merusak nama non-ASCII (J12) [S] |

`send_private_file` dengan `X-Use-X-Accel-Redirect` (oracle selalu) [O]:

- Header Frappe: `X-Accel-Redirect: quote("/protected/private/files/<rel>")`, `Cache-Control:
  private,max-age=3600,stale-while-revalidate=86400`, `Accept-Ranges: bytes`, `Content-Type:
  guess_type(File.file_name)[0] or application/octet-stream`, ditambah `Content-Disposition: attachment;
  filename*=UTF-8''<quote(file_name)>` untuk ekstensi `FORCE_DOWNLOAD_EXTENSIONS`.
- nginx `location ~ ^/protected/(.*) { internal; try_files /oracle.localhost/$1 =404; }` menyajikan berkas statis:
  `Content-Length`, `Last-Modified`, `ETag`, `Accept-Ranges` kedua (pada 200, dua baris `Accept-Ranges`), Range 206 +
  `Content-Range`, `If-None-Match` → 304 (tetap membawa `Cache-Control` dan `Set-Cookie`). Header keamanan nginx
  tetap ada.
- Metode: `POST /private/files/x` juga 200 berisi berkas, karena redirect internal nginx berubah menjadi GET. HEAD
  dijawab 200 tanpa body.
- API key (`Authorization: token`) berlaku seperti sesi (user_limited 200) [O].
- Nama berkas aneh: `research-m4 sp+é%#?.txt` disimpan di disk sebagai `research-m4 sp+é___.txt`. Akses
  `/private/files/research-m4%20sp+%C3%A9___.txt` dan `%2B` sama-sama 200 [O].

### 2.7 Lampiran lintas dokumen (S-DOC-17)

- **`attach_files_to_document(doc, event)`** (`on_update`, `on_update_after_submit` semua DocType;
  `utils.py:339-406`): untuk setiap field `Attach`/`Attach Image` yang `has_value_changed` dan nilainya berawalan
  `/files`, `/private/files`, `http://`, `https://`:
  1. Sudah ada File (`file_url`, `attached_to_name/doctype/field`): lewat.
  2. Ada File milik user yang tidak terlampir (`attached_to_*` None, `owner` = session user): `set_value` empat
     kolom (`is_private` dari prefiks).
  3. Selain itu insert File baru `ignore_permissions` dengan `folder="Home/Attachments"`. Error ditelan
     (`message_log` dipotong, `doc.log_error("Error Attaching File")` = Error Log, M5 S-HTTP-12).

  [O] `attach_image=https://example.com/research-m4.png` menghasilkan File `file_size 0`, `file_type PNG`, dan Comment
  `Attachment`. Fixture v2 KT Types `ktt-*` dibuat lewat jalur ini (12 File remote + 12 Comment).
- **`relink_mismatched_files`** (setiap `insert`, setelah `after_insert`; `utils.py:443-474`): hanya bila ada
  `__temporary_name`. Field Attach induk yang terisi menjalankan `relink_files`: File dengan `file_url`,
  `attached_to_name` = nama sementara, `attached_to_field`, dan `creation` dalam 60 menit terakhir mendapat
  `set_value(attached_to_name=nama baru)` (`modified` ikut berubah [O]). Field Attach baris child: `set_value` dengan
  filter `{file_url, attached_to_name: temp}`, tanpa batas waktu dan tanpa doctype. Terakhir
  `delete_key("__temporary_name")`. [O] upload ke `new-kt-types-rm4a` lalu `savedocs` (`__newname`) memindahkan File
  ke `research-m4-ktt1`, dan Comment `Attachment` tidak pernah dibuat untuk File itu.
- **`extract_images_from_html`** (validasi Text Editor, `utils.py:255-312`): regex
  `<img[^>]*src\s*=\s*["'](?=data:)(.*?)["']`, `headers, content = data.split(",")` (lebih dari satu koma:
  `ValueError`, sudah nyata di Karat). Isi kosong: tag dibiarkan. Base64 rusak: `<img src="#broken-image"
  alt="Image: Corrupted Data Stream"`. Nama dari `filename=` di header data URL atau `random_string(7)+ext`. File
  privat (kecuali `make_attachments_public`), terlampir ke induk (child memakai `parenttype/parent`), lalu `src`
  diganti `unique_url` (`quote(url)?fid=<name>` untuk privat). [O] dua gambar sama menghasilkan dua File dengan URL
  dedup yang sama dan dua Comment.
- **`copy_attachments_from_amended_from`** (`document.py:866-885`): untuk setiap lampiran dokumen asal dijalankan
  `get_doc(File …).save()` dengan izin. Dedup membuat `file_url` sama tanpa tulis ulang [S].
- **Hapus dokumen** (`delete_doc` → `remove_all(dt, dn, from_delete=True)`): setiap File dihapus dengan
  `delete_doc(File, ignore_permissions=True)`, sehingga Deleted Document per File ditulis. Komentar "Attachment
  Removed" gagal karena induk sudah terhapus (ditelan). Berkas yang tidak dipakai bersama dihapus setelah commit.
  [O] menghapus `research-m4-ktt1` menghapus 4 File dan menulis 5 Deleted Document; berkas publik unik ikut terhapus
  dari disk.
- **`remove_attach`** (`methods=["DELETE","POST"]`): `frappe.delete_doc("File", form_dict.fid)` dengan izin File.
  `dt`/`dn` **tidak** dicek terhadap File. [O] user_limited menghapus File milik Administrator yang terlampir ke
  `KT Simple` (izin write induk). Hasilnya: Comment "Attachment Removed" owner user_limited, Deleted Document, dan
  berkas tetap ada karena hash dipakai File lain.
- **Attachment Queue** (`on_trash` semua DocType; `unlink_deleted_document`): hanya untuk DocType ber-
  `enable_upload_first_workflow` (properti yang diset lewat DocType/Customize Form). Tidak ada di fixture [S].

### 2.8 Efek samping per operasi

| Operasi | DB | Redis | Disk |
| --- | --- | --- | --- |
| upload (lokal, baru) | `tabFile` +1 (`modified=creation`); Comment `Attachment` bila dokumen tujuan ada | realtime `docinfo_update` ×2 (room dokumen), `list_update` File (setelah commit) | `<pub\|priv>/files/<safe name>` (0664); temp `.temp-*` sementara di `private/files` bila `is_private` string |
| upload dedup | `tabFile` +1 (`file_url` lama) | sama | tidak ada tulis |
| chunk tengah | – | – | `.temp-<nama>` bertahan antar request |
| upload gagal setelah tulis | rollback | – | berkas dihapus `on_rollback` |
| `/private/files` dibaca | – | `insert_queue_for_Access Log` (deferred insert; scheduler oracle mati sehingga tidak sampai ke DB) [S] | – |
| ubah `is_private` | `tabFile` (semua File ber-hash sama), Version, field induk | – | `move` |
| `remove_attach` / hapus File | `tabFile` −1, Deleted Document, Comment `Attachment Removed`; job `delete_dynamic_links` | realtime | hapus bila hash tak dipakai bersama |
| hapus induk | File −n, Deleted Document per File | – | sama |
| `attach_files_to_document` | `tabFile` +1 atau `set_value` | – | remote: tidak ada |
| relink | `tabFile.attached_to_name`, `modified` | – | – |

### 2.9 Matriks user (ringkas)

| Aksi | Administrator | user_limited (KT User) | user_perm (UP `kt-simple-seed-1`) | user_website | Guest |
| --- | --- | --- | --- | --- | --- |
| upload tanpa lampiran | 200 | 200 | 200 | 200 (mimetype dibatasi; `.html` 417) | 403 polos |
| upload ke `KT Simple` milik orang lain | 200 | 200 (write) | 403 bila bukan `seed-1` [S] | 403 [S] | – |
| upload ke `KT Types` ber-`docname` | 200 | 403 | 403 [S] | – | – |
| `/private/files` milik sendiri | 200 | 200 | 200 | 200 [S] | 403 |
| `/private/files` terlampir ke dokumen yang terbaca | 200 | 200 | 403 bila dokumen di luar UP | – | 403 |
| list File | semua | publik + miliknya + terlampir ke DocType terbaca | sama, tanpa yang di luar UP | hanya miliknya | – |

## 3. Contoh nyata dari oracle

Cookie, `sid`, dan token CSRF disamarkan. Nama dokumen acak dibiarkan karena sudah dihapus. Semua [O].

**Upload publik terlampir (Administrator):**

```text
POST /api/method/upload_file   Host: oracle.localhost
X-Frappe-CSRF-Token: <CSRF>   Cookie: sid=<SID>   Accept: application/json
multipart: file=@research-m4-a.txt (19 B), is_private=0, folder=Home/Attachments, doctype="KT Simple",
           docname=jq5hugb9k2, total_file_size=19

HTTP/1.1 200 OK
Content-Type: application/json
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
{"message":{"name":"f1e187b221","owner":"Administrator","creation":"2026-12-11 09:35:51.199496",
 "modified":"2026-12-11 09:35:51.199496","modified_by":"Administrator","docstatus":0,"idx":0,
 "file_name":"research-m4-a.txt","is_private":0,"file_type":"TXT","is_home_folder":0,"is_attachments_folder":0,
 "file_size":19,"file_url":"/files/research-m4-a.txt","folder":"Home/Attachments","is_folder":0,
 "attached_to_doctype":"KT Simple","attached_to_name":"jq5hugb9k2",
 "content_hash":"01cda901e34a539fb9af1b3f192f8097","uploaded_to_dropbox":0,"uploaded_to_google_drive":0,
 "doctype":"File"}}
```

DB: `tabFile` (kolom lain NULL/0), dan `tabComment` `{comment_type: Attachment, comment_email: Administrator,
comment_by: NULL, published: 0, content: <a href="/files/research-m4-a.txt" target="_blank" rel="noopener
noreferrer">research-m4-a.txt</a>}`. Disk: `public/files/research-m4-a.txt` `-rw-rw-r--`. Mtime `private/files`
ikut berubah karena berkas temp.

**Dedup dan nama unik:**

```text
isi sama, nama research-m4-a2.txt, publik  -> file_name "research-m4-a2.txt", file_url "/files/research-m4-a.txt"
nama research-m4-a.txt, isi beda           -> file_name "research-m4-a6bd156.txt", file_url "/files/research-m4-a6bd156.txt"
                                              (content_hash a75e53869b2e2d501a169933cd6bd156)
isi sama, terlampir lagi ke dokumen sama   -> baris File baru 28b7424d9b, file_url "/files/research-m4-a.txt"
isi sama, is_private=1                     -> berkas baru private/files/research-m4-a.txt
```

**Berkas publik dan privat:**

```text
GET /files/research-m4-a.txt (Guest)
HTTP/1.1 200 OK  Content-Type: text/plain  Content-Length: 19  Last-Modified: …  ETag: "6b1b6187-13"
(+ 5 header keamanan)  Accept-Ranges: bytes

GET /private/files/research-m4-a.txt (Administrator)
HTTP/1.1 200 OK
Content-Type: text/plain
Content-Length: 19
Last-Modified: Fri, 11 Dec 2026 02:36:15 GMT
Cache-Control: private,max-age=3600,stale-while-revalidate=86400
Accept-Ranges: bytes
Set-Cookie: sid=<SID>; …
ETag: "6b1b619f-13"
(+ 5 header keamanan)
Accept-Ranges: bytes

Range: bytes=0-3 -> 206, Content-Range: bytes 0-3/19, body "rese"
If-None-Match: "6b1b619f-13" -> 304 (Cache-Control dan Set-Cookie tetap)
CSV privat -> Content-Type: text/csv; CSV publik -> application/octet-stream

GET /private/files/research-m4-a.txt (user_limited, bukan owner, tidak terlampir) dan Guest
HTTP/1.1 403 FORBIDDEN
Content-Type: text/html; charset=utf-8   Content-Length: 136
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
<!doctype html>
<html lang=en>
<title>403 Forbidden</title>
<h1>Forbidden</h1>
<p>You don&#39;t have permission to access this file</p>

GET /private/files/research-m4-b.txt?fid=83a45827d1 (user_limited) -> 200; ?fid=bogus -> 403
GET /backups/nonexist.sql.gz: Administrator -> 404 halaman nginx; user_limited -> 403 "You need to be logged in and
have System Manager Role to be able to access backups."
```

**Error upload** (body dipotong):

```text
Guest POST  -> 403 {"exc_type":"PermissionError"}
tanpa CSRF  -> 400 {"exc_type":"CSRFTokenError","_server_messages":"[…\"Invalid Request\"…]"}
GET (Admin) -> 403 {"exception":"frappe.exceptions.PermissionError: Not permitted","exc_type":"PermissionError",
               "exc":"[…]","_server_messages":"[…\"Not permitted\"…]"}
website .html -> 417 {"exc_type":"ValidationError","_server_messages":"[…\"You can only upload JPG, PNG, GIF, PDF,
               TXT, CSV or Microsoft documents.\",…\"indicator\":\"red\",\"raise_exception\":1…]"}
limited -> KT Types/ktt-002 -> 403 {"exc_type":"PermissionError","_server_messages":"[…User <strong>user_limited@
               example.com</strong> does not have doctype access via role permission for document <strong>KT
               Types</strong>…]","_error_message":"No permission for KT Types"}
body 26.214.401 B -> 413 halaman Werkzeug "Request Entity Too Large"
multipart 1001 bagian ke frappe.ping -> 413; 1000 bagian -> 200 pong
```

**Chunk:**

```text
chunk_index=0,total_chunk_count=2,chunk_byte_offset=0,total_file_size=10 (5 B) -> 200 {}
  disk: private/files/.temp-research-m4-chunk.txt (5 B)   <- is_private="0"
chunk_index=1,offset=5 (5 B) -> 200 {"message":{…"file_size":10,"file_url":"/files/research-m4-chunk.txt",
  "content_hash":"a925576942e94b2ef57a066101b48876"…}}; temp dihapus
```

**Desk (HAR Playwright, user_limited):** lihat 2.1. Contoh payload realtime:

```text
docinfo_update {"action":"add","doc":{"__unsaved":1,"comment_by":null,"comment_email":"user_limited@example.com",
 "comment_type":"Attachment","content":"<a href=\"/private/files/research-m4-img.png\" target=\"_blank\"
 rel=\"noopener noreferrer\">research-m4-img.png</a> <i class=\"fa fa-lock text-warning\"></i>",
 "creation":"…","docstatus":0,"doctype":"Comment","idx":0,"ip_address":null,"modified":"…",
 "modified_by":"user_limited@example.com","name":"lmq7f5hofs","owner":"user_limited@example.com","published":0,
 "reference_doctype":"KT Simple","reference_name":"jq5hugb9k2","reference_owner":null,"seen":0,"subject":null},
 "key":"attachment_logs"}
docinfo_update {"action":"update", …sama…}
list_update {"doctype":"File","name":"dc5e98e2d1","user":"user_limited@example.com"}
```

**Orphan disk (J1):** File privat `f810f36087` (hash `01cd…`) dihapus lebih dulu (File publik ber-hash sama masih
ada), lalu semua File publik dihapus. Hasilnya `private/files/research-m4-a.txt` tetap di disk tanpa baris File.
Mendaftarkannya ulang dengan `file_url=/private/files/research-m4-a.txt` menghasilkan
`file_url=/private/files/research-m4-a2f8097.txt`, yaitu salinan baru, bukan pemakaian ulang.

## 4. Keadaan Karat sekarang

Nyata [K]:

- `/assets/**` dan `/files/**` publik beserta rewrite, `Content-disposition` markup, MIME nginx, ETag, Range, dan 304
  (`crates/karat-http/src/nginx.rs`, `static_files.rs`). `static_files::serve` dapat dipakai ulang untuk berkas privat.
- `/.well-known/security.txt` 404. `GET /api/method/upload_file` 403 "Not permitted" (deteksi dekorator S-HTTP-02).
  `GET /api/v2/method/upload_file` 417 seperti oracle.
- Batas body `conf.max_file_size` (25 MiB) dan 413 Werkzeug (`pipeline.rs:276-299`).
- docinfo `attachments` dari query `tabFile` (`karat-desk/src/form/docinfo.rs:178`). Boot `max_file_size` dan
  `file_chunk_size`.
- CSRF `form_dict.pop("csrf_token")` (`karat-auth/src/csrf.rs:31-37`), siap dipakai multipart.
- Pagar no-op `attach_files_to_document` untuk nilai non-URL (`doc_events.rs:197-238`) dan `ValueError` data URL.

Stub dan lokasinya [K]:

| ID | Lokasi | Perilaku sekarang |
| --- | --- | --- |
| S-HTTP-03 | `karat-http/src/form.rs:61-64` | multipart dengan body dijawab 501 "Karat M1: multipart/form-data" |
| S-HTTP-06 | `karat-http/src/pipeline.rs:338-351` | `/private/files/*`, `/backups*`, `/.well-known/*` dijawab 501 |
| S-HTTP-20 | `karat-http/src/pipeline.rs:464-467` | v2 `upload_file` dijawab 501 |
| S-HTTP-02 (jalur umum) | `pipeline.rs:582` | `upload_file` (urlencoded), `get_max_file_size`, `get_file_picker_settings`, `remove_attach`, `get_docinfo`, `download_file`, `core.api.file.*` dijawab 501. **Salah:** Guest `POST upload_file` 501, oracle 403 |
| S-DOC-12 (File) | `dispatch.rs:108` via manifest (`init:__init__`) | `getdoc File` 501 "getdoc File (onload controller Python)"; insert/hapus File 501 |
| S-DOC-17 | `doc_events.rs:229` (Attach), `doc_events.rs:307` (Attachment Queue), `lifecycle.rs:584` (amend), `lifecycle.rs:619` (relink), `validate.rs:549` (data URL), `delete.rs:213` (hapus berlampiran) | 501 |
| S-PERM-01 (File) | `karat-perm/src/hooks.rs:94,116` | list File user non-Admin 501 "permission_query_conditions …file.get_permission_query_conditions" |
| S-DOC-10 (terkait) | `karat-desk/src/form/docinfo.rs:169` | `getdoc` dokumen yang punya Comment (`ktt-002`) 501 |
| S-WWW-01 (terkait) | `karat-desk/src/www/mod.rs` | `/files/<tidak ada>` 501, oracle 404 website |

Salah atau kurang di luar stub [K]:

- Site dir Karat (`var/sites*/karat.localhost`) tidak punya `public/files` dan `private/files`. `karat-env.sh` tidak
  membuatnya, padahal `bench new-site` (`make_site_dirs`) membuatnya.
- Batas body `/api/method/upload_file` belum membaca System Settings `max_file_size`.
- nginx `client_max_body_size 50m` tidak ditiru.
- `AfterRollback` hanya punya `Invalidate`, belum ada aksi berkas (perlu untuk `on_rollback`).
- `DocState` belum punya tempat untuk atribut non-field biner (`content` bytes, `flags.new_file`, dan sejenisnya).

## 5. Kebutuhan M4

### 5.1 Wajib nyata di M4

| Kebutuhan | Acuan |
| --- | --- |
| Parser multipart gaya Werkzeug (`form_dict` + `RequestFiles`), batas 1000 bagian, decode replace, bagian terpotong dibuang, `csrf_token` field | FR-API-7, S-HTTP-03 |
| `upload_file` v1 (`upload_file`, `frappe.handler.upload_file`) dan v2, termasuk Guest (setelan System Settings), `library_file_name`, `check_write_permission`, chunk + temp, `ALLOWED_MIMETYPES`, `file_url` remote/lokal, respons `as_dict` | FR-API-7, FR-API-8, S-HTTP-20, acceptance 1 |
| Batas body upload dari `get_max_file_size()` untuk prefiks `/api/method/upload_file`; 413 nginx untuk body > 50 MiB | FR-API-7 |
| Controller File `Ported` (ADR 0004): `__init__`, `autoname`, `before_insert`, `before_validate`, `validate`, `after_insert`, `on_trash`, `on_rollback` (lewat after_rollback), `save_file`/dedup/`generate_file_name`/`write_file`, `handle_is_private_changed`, `get_full_path`/`is_safe_path`/`validate_file_path`, event lain no-op diklaim | SPEC.md:410, S-DOC-12 |
| Hook permission File (`has_permission`, `get_permission_query_conditions`) | FR-DESK-1..6 "permission penuh", S-PERM-01 |
| `/private/files/**` (izin, `fid`, Content-Type Python, header Frappe+nginx, `FORCE_DOWNLOAD_EXTENSIONS`, 404 nginx bila hilang, Access Log deferred) dan `/backups/**` | FR-API-6, S-HTTP-06 |
| `download_file` (dan alias `frappe.utils.file_manager.download_file`, `frappe.core.doctype.file.file.download_file`) | FR-API-6 |
| `frappe.core.api.file.get_max_file_size` (+ alias lama), `google_settings.get_file_picker_settings`, `frappe.desk.form.utils.remove_attach` | acceptance 1 (preflight FileUploader) |
| `frappe.core.api.file.get_files_in_folder`, `get_files_by_search_text`, `create_new_folder`, `move_file`, `get_attached_images` | FileUploader tab Library, list view File (FR-DESK-4). Murah, menutup jalur S-HTTP-02 |
| `attach_files_to_document`, `relink_mismatched_files`, `extract_images_from_html`, `copy_attachments_from_amended_from`, `remove_all` saat hapus | S-DOC-17, acceptance 1 (submit/cancel/amend KT Submittable berlampiran) |
| PDF `/JS` (`check_content`) | FR-API-7 (aman default) |
| Tabel `mimetypes` Python (generator dari container) untuk `file_type`, `ALLOWED_MIMETYPES`, Content-Type privat, `download_file` | FR-API-6/7 |
| Lintas topik, wajib untuk acceptance 1: Comment `after_insert`/`on_update` untuk `Attachment`/`Attachment Removed` (`notify_change` → realtime `docinfo_update` `add`+`update`), `get_docinfo` whitelisted, docinfo dengan Comment (S-DOC-10, hook Comment S-PERM-01), realtime `list_update`/`docinfo_update` (S-DOC-09/FR-RT), boot non-Admin | acceptance 1, 2 |

### 5.2 Boleh ditunda (dengan jangkar)

| Bagian | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| `File.after_rename` (`setup_folder_path` anak) dan `rename_doc` folder di `move_file` | M7 | `SPEC.md:82` (Rename dan merge) | rename belum ada di Karat; `move_file` untuk folder yang di-rename tetap D-4 |
| Attachment Queue (`unlink_deleted_document`, `enable_upload_first_workflow`) | M5/M6 atau Saat app | `SPEC.md:411` (Customize Form), `SPEC.md:412` (DocType) | flag hanya bisa diset lewat Customize Form/DocType atau JSON DocType app |
| Hook app `write_file`, `delete_file_data_content`, `before_write_file` | Saat app | D-12 | frappe tidak mendefinisikannya; app Rust lewat SDK |
| `upload_file` dengan `method` yang tidak terdaftar | (S-HTTP-02) | – | jalur `get_attr` umum; method Rust membaca `UploadedFile` dari `ctx.ext` |
| `/.well-known/*` selain `security.txt` (openid-configuration, oauth-*) | M7 | `SPEC.md:81` (OAuth provider) | OAuth provider ditunda SPEC |
| `make_thumbnail` | – | – | tidak dipanggil framework (hanya API Python app); `thumbnail_url` selalu NULL dari jalur framework [S] |
| `log_error("Error Attaching File")` | M5 | S-HTTP-12 | Error Log belum ada |

**Perlu keputusan user** (tidak ada jangkar SPEC; ADR 0003 B+ melarang stub M4 tanpa jangkar):

- **Pemrosesan gambar PIL** (`optimize=1` dari Desk untuk gambar > 200 KB; `strip_exif_metadata_from_uploaded_images=1`
  untuk JPEG ber-EXIF; `File.optimize_file`). Paritas byte dengan PIL tidak realistis.
  - Opsi A (rekomendasi): DEV baru. Karat memakai crate `image` dengan algoritma sama (`thumbnail` LANCZOS, batas
    `max(min(1024, w*0.8), 200)`, JPEG quality 85/75, `exif_transpose`). Byte, `content_hash`, dan `file_size`
    berbeda. Difftest memakai gambar kecil tanpa EXIF.
  - Opsi B: DEV "tanpa transformasi", berkas disimpan apa adanya. Murah, tetapi EXIF (lokasi GPS) tidak dibuang,
    yang berarti regresi privasi.
  - Opsi C: D-4 dengan pengecualian biaya bernama di ADR 0003.
- **PDF rusak:** pypdf menghasilkan 500 dengan kelas spesifik. Usul: parser minimal sendiri (trailer/xref, objek
  terindeks, `/JS` rekursif) yang menghasilkan 500 `PdfReadError`/`PdfStreamError` untuk kegagalan parse, plus DEV
  untuk teks pesan.
- **`unzip_file`/`zip_files`:** butuh crate `zip`. Byte ZIP keluaran `zip_files` (timestamp, level deflate) tidak
  sama dengan `zipfile`. Usul: port M4, ditambah DEV byte ZIP, atau tetap di S-HTTP-02 sampai M6.

### 5.3 Baris stub

| Baris | Nasib |
| --- | --- |
| S-HTTP-03 | **dihapus** |
| S-HTTP-06 | dipecah: `/private/files` dan `/backups` nyata; baris baru atau baris tersisa hanya `/.well-known/*` (kecuali `security.txt`), "Dihapus di" `M7 (SPEC.md:81)`, guard D-4 |
| S-HTTP-20 | **dihapus** |
| S-DOC-12 | bagian File dihapus (File `Ported`); `File.after_rename` tetap D-4 dengan jangkar M7 `SPEC.md:82` |
| S-DOC-17 | dipecah: data URL, Attach, amend, relink, dan hapus berlampiran nyata; sisa Attachment Queue + hook app berkas, "Dihapus di" `M5 (SPEC.md:411) / Saat app` |
| S-PERM-01 | baris File dicoret dari daftar "Belum" |
| S-HTTP-02 | `upload_file`, `download_file`, `remove_attach`, `get_docinfo`, `core.api.file.*`, `get_file_picker_settings` keluar dari jalur ini |
| baru (bila opsi C) | pemrosesan gambar PIL: hanya dengan pengecualian biaya ADR 0003 |

### 5.4 Fixture v4

1. **DocType `KT Attach`** (hash, submittable, `track_changes`): `title` Data reqd, `attach` Attach
   (`allow_on_submit`), `attach_image` Attach Image, `notes` Text Editor, `simple` Link → KT Simple (untuk syarat User
   Permission user_perm di query File), child `KT Attach Row` (`file` Attach). Properti: `max_attachments=3`,
   `protect_attached_files=1`. DocPerm KT User read/write/create/delete/submit/cancel/amend, System Manager penuh.
   Ini juga menutup butir sisa L1a "SUBMIT/SUBMIT_INSERT/UPDATE_AFTER_SUBMIT untuk bentuk Attach" (Adendum 6 K32).
2. **DocType `KT Attach Public`** (hash, `make_attachments_public=1`, satu field Text Editor dan satu Attach) untuk
   `extract_images_from_doc` publik dan default uploader.
3. **Seed tanpa berkas disk**: satu `KT Attach` draft dan satu submitted, dengan lampiran remote (`https://example.com/…`).
   Seed dengan berkas lokal baru boleh bila harness memulihkan isi `public/files`/`private/files` (5.5).
4. Tidak menulis System Settings di snapshot. Skenario Guest-upload (`allow_guests_to_upload_files`,
   `allowed_doctypes_for_guest_uploads`), `allowed_file_extensions`, dan
   `only_allow_system_managers_to_upload_public_files` memakai `isolation: reset` dan mengubah System Settings di
   dalam skenario sebagai Administrator.

### 5.5 Konsekuensi site dir terpisah untuk difftest

- **Wajib:** pemulihan oracle dan Karat ikut mengosongkan `sites/<site>/public/files/*` dan
  `private/files/*` (oracle: `docker compose -p karat-oracle exec backend` di harness CI; Karat:
  `var/sites-difftest/…`), lalu mengembalikan isi snapshot berkas (saat ini kosong) [O: direktori oracle kosong di
  awal riset]. Tanpa ini, berkas basi dari run sebelumnya membuat `generate_file_name` memberi akhiran hash, sehingga
  `file_url` berbeda antar run dan antar sisi (mekanismenya terverifikasi di 2.4).
- Isi berkas dibandingkan lewat HTTP, tanpa akses filesystem: publik `GET /files/<nama>` (Guest) dan privat
  `GET /private/files/<nama>` (Administrator), dengan body mentah dan header terpilih. Ketiadaan berkas setelah hapus
  dicek dengan publik → 404 (website NotFound, butuh topik www) dan privat → 403/404.
- Opsional: langkah `fs_check` (daftar `name size md5` di `public/files` dan `private/files` dengan pola
  `e2e-${uniq}*`). Oracle lewat `docker compose exec -T backend find … -printf` (baca saja), Karat lewat filesystem
  lokal. Perlu untuk J1 (orphan), temp chunk, dan `on_rollback`.
- Skenario `isolation: shared` memakai nama dan **isi** berkas yang memuat `${uniq}`, supaya dedup tidak menyeberang
  skenario. Setiap skenario menghapus File atau dokumennya di akhir.
- Uji bolak-balik `bench migrate` tidak terpengaruh, karena berkas tidak ikut DB. Hanya `tabFile` dari Karat yang
  harus lolos migrate (skema File sama).

## 6. Jebakan, kasus tepi, dan bug upstream yang ditiru

- **J1 Orphan lintas `is_private`** [O]: `_delete_file_on_disk` memfilter hanya `content_hash`. Tiru.
- **J2 Daftar ulang berkas disk menulis salinan** [O]: `save_file` untuk `file_url` lokal tanpa baris ber-hash sama
  memanggil `generate_file_name`, menulis `<stem><hash6><ext>`, dan memindahkan `file_url` ke salinan. Tiru.
- **J3 `is_private` string** [O]: temp chunk ditulis di `private/files` untuk `"0"`. `cint` hanya dipakai saat
  `get_doc`. Tiru, karena temp terlihat di disk antar chunk.
- **J4 `form_dict.file_size`** [O]: nilai klien menimpa ukuran di setiap `validate` File dalam request itu
  (termasuk insert File internal dari `attach_files_to_document` bila klien mengirim `file_size`).
- **J5 Pesan bocor `check_write_permission`** [O]: `DoesNotExistError` dari `get_lazy_doc` ditangkap, tetapi
  pesannya ("KT Simple new-… not found") tetap di `message_log`. Pada sukses, pesan itu hilang karena
  `add_comment_in_reference_doc` → `clear_messages()`. Pada gagal setelahnya, pesan muncul lebih dulu di
  `_server_messages`.
- **J6 500 yang ditiru**: `file_url` lokal tidak ada (`FileNotFoundError`, pesan memuat `./<site>/public/files/…`,
  normalisasi difftest `<HOST>` untuk nama site) [O]; PDF rusak (pypdf) [O]; `handle_is_private_changed` dengan
  berkas hilang (`FileNotFoundError` via `frappe.throw(exc=FileNotFoundError)`) [S].
- **J7 Rewrite `.html` privat** [O]: tidak bisa diunduh (301 lalu 403). Sudah benar di Karat bila nginx.rs dipakai di
  depan `/private`.
- **J8 `clear_messages()` menghapus semua `message_log`** saat dokumen tujuan tidak ada (`add_comment_in_reference_doc`)
  [S]. Pesan dari langkah sebelumnya dalam request ikut hilang.
- **J9 Dua `Accept-Ranges`** pada 200 privat (Frappe + nginx). Pada 206 hanya satu [O]. Putuskan apakah difftest
  membandingkan header ganda.
- **J10 Transcoding saat baca ulang** [S]: `get_content` men-decode teks dengan `utf-8-sig`/cp125x lalu
  `get_content_hash`/`write_file` meng-encode UTF-8. BOM hilang dan cp1250 berubah menjadi UTF-8 pada salinan dan hash.
- **J11 `except PermissionError` builtin** di `enforce_public_file_restrictions` [S]: pesan "Only System Managers can
  make this file public." tidak pernah muncul. Yang muncul adalah 403 `only_for`.
- **J12 `download_file`/`as_raw`**: `filename.encode().decode("unicode-escape")` menghasilkan mojibake untuk nama
  non-ASCII [S].
- **J13 Race `generate_file_name`** [S]: cek ada lalu `open("wb+")` dapat menimpa unggahan paralel bernama sama.
  Karat sebaiknya memakai `create_new` dengan coba ulang nama (beda hanya di race, catat DEV bila dipilih).
- **J14 `find_file_by_url` mengambil File pertama yang lolos** (urutan `get_all` default `creation desc`).
  Content-Type privat memakai `file_name` File itu, yang bisa berbeda ekstensinya dari URL (dedup lintas nama) [S].
- **J15 `remove_attach` tidak memeriksa `dt`/`dn`** [O]: `fid` mana pun yang boleh dihapus user ikut terhapus.
- **J16 Ukuran dan memori**: oracle menulis temp ke disk per chunk, sedangkan Karat membaca body penuh (≤ 25 MiB, atau
  System Settings) ke memori lalu parse multipart. Jangan menyalin isi berkas lagi (pakai `Bytes::slice`).
- **J17 `mimetypes` bergantung container**: tabel dari `/etc/mime.types` image oracle. Naik image (tag upstream)
  berarti membangkitkan ulang tabel. Uji `--check` seperti manifest controller.
- **J18 Folder Home/Attachments** harus ada (snapshot punya). Insert File ber-`folder` yang tidak ada ditolak link
  validation **sebelum** tulis disk [O].
- **J19 `has_permission` File tanpa `doc.owner`** saat insert: owner = session user, sehingga user login selalu lolos
  `create`.
- **J20 Website user** tidak punya `csrf_token` sesi, sehingga lolos CSRF [O], dan dibatasi `ALLOWED_MIMETYPES` [O].

## 7. Usulan desain Rust

### 7.1 Modul

1. **`karat-http/src/multipart.rs` (baru, ±300 baris):** `parse(content_type, body: &Bytes) -> Result<Multipart,
   TooManyParts>`, dengan `Multipart { form: Vec<(String,String)>, files: Vec<(String, UploadedFile)> }` dan
   `UploadedFile { filename: String, content_type: Option<String>, data: Bytes }` (slice tanpa salin). Parameter
   `boundary`, `filename`/`filename*` (RFC 2231), dan escape `%22`/`%0A` gaya browser mengikuti
   `werkzeug.http.parse_options_header`. Tanpa crate baru. `make_form_dict` (`form.rs`) memanggilnya di cabang
   multipart, menggabungkan `form` dengan `update_first_wins`, dan menaruh `RequestFiles(Vec<…>)` ke `ctx.ext`
   (`pipeline.rs:run` setelah `make_form_dict`). Lebih dari 1000 bagian: `Failure::Http(werkzeug::too_large())`.
2. **`karat-http/src/pipeline.rs`:**
   - Batas body: `path.starts_with("/api/method/upload_file")` → `get_max_file_size` (System Settings dibaca lewat
     `ctx.system_settings`). Tambah 413 nginx (`nginx::error_page(413)`) untuk `Content-Length` > 50 MiB di
     `nginx.rs:front`.
   - Cabang `/private/files/` dan `/backups` memanggil handler route yang didaftarkan `karat-desk`
     (`Registry::route_prefix(prefix, WebHandler)`; tanpa handler berarti kesalahan komposisi, seperti
     `MissingWebRenderer`).
   - `/.well-known/*` tetap D-4 (stub baru M7).
   - `unported_endpoint` untuk `V2UploadFile` digantikan handler v2 dari `karat-desk`.
3. **`karat-core/src/pymime.rs` (baru) + `karat-core/data/mimetypes.py314.json`:** `guess_type(url) -> (Option<&str>,
   Option<&str>)` (urlparse skema > 1 huruf, data URL, `suffix_map`, `encodings_map` peka huruf, `types_map` tanpa
   peka huruf), `guess_extension(type)` (urutan `types_map_inv`). Generator `oracle/scripts/gen_mimetypes.py`
   (dijalankan di container, pola manifest controller) dan uji `--check`.
4. **`karat-doc/src/file/` (baru; controller File, ±1.300 baris):**
   - `mod.rs`: `FileController: DocController` yang mengklaim semua event kecuali `AfterRename`/`BeforeRename`
     (D-4 M7). Daftarkan `ControllerRegistry::port("File", …)` di `karat-cli`. Fingerprint hook di
     `tests/core_controllers.rs` dipatok (uji mesin kriteria promosi ADR 0004, K-catatan handoff).
   - `state.rs`: `FileState` di ekstensi `DocState` (usul: `DocState.ext: http::Extensions`-like typemap) berisi
     `content: Option<FileContent>` (`Bytes` atau teks dari `content` klien), `decode`, `new_file`,
     `original_content`, `original_path`. `__init__` diisi `DocState::from_dict` untuk `File` (key `content`/`decode`
     dibuang dari field).
   - `store.rs`: `SiteFiles { root }` dengan `files_path(is_private)`, `full_path(file_url, file_name, is_private)`
     (`get_full_path` lengkap, termasuk pesan error), `is_safe_path`, `validate_file_path` (`realpath`),
     `generate_file_name`, `safe_name`, `write(path, bytes)` (fsync, mode 0664 lewat umask), `delete_file(url)`,
     `move`, temp chunk.
   - `content.rs`: md5 (crate `md-5` 0.11, ekosistem RustCrypto yang sama dengan `sha2`; entri `docs/deps.md`),
     `safe_b64decode`, decode teks `FILE_ENCODING_OPTIONS` (crate `encoding_rs` untuk cp1250/cp1252, atau tabel
     sendiri), dan deteksi `filetype` (signature magic, subset `filetype.guess`).
   - `pdf.rs`: `contains_js` (parser minimal, 5.2).
   - `lifecycle.rs`: `before_insert`, `validate`, `after_insert`, `on_trash`, `handle_is_private_changed`, `autoname`.
   - `perm.rs` (atau di `karat-perm/src/hooks.rs`): `file_has_permission`, `file_query_conditions` (`PermCond`
     dengan `EXISTS` subquery `sea_query`, nilai bind, bukan `repr`).
5. **`karat-core/src/after_commit.rs`:**
   - `AfterRollback::Fs(FsUndo)` dengan `FsUndo::{Remove(PathBuf), Restore{path, bytes}, Move{from, to}}`. Runner
     `karat-http/src/after_commit.rs` menjalankan aksi berkas (sinkron, sebelum respons).
   - `_delete_file_on_disk` sebagai `AfterCommit::Job` (butuh query DB), method
     `frappe.core.doctype.file.file._delete_file_on_disk`, dengan user = session user.
6. **`karat-doc/src/attach.rs` (baru, ±450 baris; mengganti titik S-DOC-17):** `attach_files_to_document`
   (`doc_events.rs:197`), `relink_mismatched_files` (`lifecycle.rs:594`), `extract_images_from_html`
   (`validate.rs:549`), `copy_attachments_from_amended_from` (`lifecycle.rs:584`), `remove_all` (`delete.rs:204`,
   menggantikan `check_attachments`).
7. **`karat-desk/src/file_api.rs` (baru, ±700 baris):** handler `upload_file` (v1 `MethodSpec` `allow_guest`, POST,
   tiga path; v2 `ApiHandler` `V2UploadFile`), `download_file` + dua alias, `remove_attach`, `get_max_file_size` +
   alias, `get_file_picker_settings`, `core.api.file.{get_files_in_folder, get_files_by_search_text,
   create_new_folder, move_file, get_attached_images}`, dan route `/private/files/`, `/backups/` (memakai
   `karat_http::static_files::serve` dengan header Frappe tambahan; `make_access_log` lewat
   `deferred_insert::push("Access Log", …)`).
8. **Comment (lintas topik, ±150 baris):** `CommentController` melepas D-4 untuk `Attachment`/`Attachment Removed`:
   `notify_change("add")` di `after_insert`, `notify_change("update")` di `on_update` (bentuk payload `as_dict` +
   `__unsaved`, 3), dan `notify_mentions` (tidak ada mention di HTML lampiran; `extract_mentions` minimal).
9. **`scripts/karat-env.sh`, harness:** buat `public/files` dan `private/files` (seperti `make_site_dirs`), dan
   kosongkan keduanya di oracle maupun Karat saat pemulihan.

### 7.2 Skenario difftest

Direktori baru `scenarios/write/file/` (M4, kecuali yang disebut lain). Butuh perluasan skema
`Request.multipart: [{name, value} | {name, file: {filename, content, content_type?, content_b64?}}]` (render ke
`multipart/form-data` dengan boundary tetap; nilai boleh `${var}`), dan opsional `fs_check`.

| File | Isi singkat |
| --- | --- |
| `write/file/upload_admin.yaml` | Administrator: buat KT Simple `e2e-${uniq}`; unggah publik terlampir; GET `/files/…` (body, Content-Type, `Content-disposition` untuk `.svg`); dedup nama lain; nama sama isi beda (akhiran hash); unggah ulang ke dokumen sama; `db_check` `tabFile` (kolom tanpa waktu) dan `tabComment`; hapus dokumen → GET 404 |
| `write/file/upload_limited_private.yaml` | user_limited (cookie dan token): privat terlampir; `/private/files` limited 200, `?fid=` benar/salah, user_perm 403, Guest 403; Range/304; `download_file` |
| `write/file/upload_errors.yaml` | Guest POST 403 polos; GET v1 403; GET v2 417; v2 Guest 403; tanpa CSRF 400; `csrf_token` field form; tanpa berkas/URL 417; `ftp://` 417; `..` 417; `file_url` lokal hilang 500; user_website `.html` 417; `library_file_name` tanpa izin 403; KT Types+docname 403; `fieldname` invalid dengan `new-…` (pesan bocor J5); folder tak ada 417 |
| `write/file/upload_v2.yaml` | `{"data": …}` v2; `frappe.handler.upload_file`; body urlencoded `file_url` |
| `write/file/chunked.yaml` | dua chunk: `{}` lalu dokumen; nama dan isi `${uniq}`; `fs_check` temp (opsional) |
| `write/file/remote_library.yaml` | URL remote, URL site penuh, `library_file_name`, `file_size` form 999/abc |
| `write/file/multipart_shape.yaml` | 1000 vs 1001 bagian (413), tanpa boundary, terpotong, key duplikat, bukan UTF-8, field ber-`filename` (lewat `frappe.client.get_count` sebagai gema, seperti riset) |
| `write/file/attach_field.yaml` | KT Attach (v4): unggah ke `new-kt-attach-…` dengan `fieldname`, `savedocs` → relink; Attach remote → `attach_files_to_document`; File tak terlampir milik user → `set_value`; baris child Attach |
| `write/file/text_editor_dataurl.yaml` | data URL ber-`filename`, tanpa `filename` (`volatile` nama acak), base64 rusak (`#broken-image`), KT Attach Public (publik) |
| `write/file/delete_attached.yaml` | hapus dokumen berlampiran: Deleted Document per File; berkas unik hilang, berkas bersama tetap |
| `write/file/remove_attach.yaml` | `remove_attach` (DELETE/POST, GET 403) oleh user_limited atas File Administrator; Comment `Attachment Removed`; berkas bersama tetap, terakhir hilang |
| `write/file/is_private_toggle.yaml` | PUT File `is_private` 1→0: URL baru, Version, berkas lama 403, baru 200; field induk ikut berubah |
| `write/file/protect_limit.yaml` | KT Attach `max_attachments=3` (`AttachmentLimitReached`), `protect_attached_files` (hapus lampiran dokumen submitted ditolak, cancelled boleh), amend menyalin lampiran (`copy_attachments_from_amended_from`) |
| `write/file/pdf.yaml` | PDF valid 200, `/JS` 417, rusak 500 |
| `write/file/settings_reset.yaml` (`isolation: reset`) | System Settings Guest upload + daftar DocType; `allowed_file_extensions`; `only_allow_system_managers_to_upload_public_files` (J11); `max_file_size` System Settings mengubah batas `/api/method/upload_file` dan tidak mengubah v2 |
| `write/file/orphan_shared_hash.yaml` (perlu `fs_check`) | J1 dan J2 |
| `read/file/perm_list.yaml` (M4) | `GET /api/resource/File` dengan `order_by` sebagai limited/perm/website; GET File per nama 200/403; `getdoc File` |
| `read/file/static.yaml` (M4) | `/backups/x` Admin 404 nginx dan limited 403; `/private/files/x.html` 301 lalu 403; `/.well-known/openid-configuration` (D-4 M7, `expect_same: [status]` dikecualikan sampai M7) |
| `desk/attach_sidebar.yaml` | urutan Desk 2.1: `get_file_picker_settings`, `get_max_file_size` (POST), `upload_file` multipart tanpa `X-Requested-With`, `QUERY get_docinfo`, `remove_attach` DELETE, `QUERY get_docinfo`; nol 5xx |

### 7.3 E2E Playwright

- `e2e/tests/desk-attach.spec.ts` (proyek `desk`, oracle dan Karat). Sebagai user_limited: buat KT Simple
  `e2e-${uniq}`, buka form, klik `.add-attachment-btn`, `setInputFiles` berkas teks/PNG kecil berisi `${uniq}`, klik
  Upload, tunggu pill `.attachment-row`. Klik tautan berkas (GET `/private/files/…` 200, isi sama). Hapus pill dan
  konfirmasi, pastikan pill hilang. Lalu field Attach `KT Attach` (unggah, simpan, Clear). Nol error console dan
  nol 5xx (`watchErrors`), nol log `Karat M1:`.
- Varian realtime (bersama topik FR-RT): browser kedua (Administrator) membuka form yang sama dan menerima timeline
  "attached" lewat `docinfo_update`, tanpa memeriksa daftar sidebar (2.1 butir 8).

### 7.4 Unit test

- `multipart`: boundary dengan kutip, CRLF dalam nilai, bagian terpotong, 1000/1001 bagian, `filename*=UTF-8''`,
  `filename` kosong, field tanpa `name`, byte bukan UTF-8, preamble/epilog.
- `pymime`: `X.PNG`, `a.tar.gz`, `x.gz`, `x.svgz`, `ab:cd.png`, `x.`, `noext`, `.exe` → `.com`, data URL.
- `store`: `generate_file_name` (ada, akhiran ada, rekursif), `safe_name`, `get_full_path` (URL site, tanpa `/`,
  `..`, `os.sep` di nama), `is_safe_path` simlink keluar, `delete_file` dengan `parts[0]`.
- `content`: md5, `decode_file_content` (prefiks `data:…,`), decode teks berurutan (BOM, cp1250), deteksi OLE2/magic.
- File perm: matriks `has_permission` (Admin, publik read/select, owner, share, terlampir read/write, induk hilang)
  dan SQL kondisi (Desk User vs bukan, `if_owner`, UP strict/non-strict, Single).
- `normalize_file_url`, `set_file_name` (potong 140), `set_file_type`, `validate_attachment_references`.
- `after_commit` FS: rollback menghapus berkas baru, memulihkan isi, membatalkan move.
- `pdf::contains_js`: `/JS` di OpenAction, di halaman, siklus referensi, terenkripsi → False, rusak → error.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi | Uji (unit+integrasi) |
| --- | --- | --- |
| multipart + `form_dict` + batas body/nginx 50m | 350 | 300 |
| `pymime` + generator + data | 200 (+ data) | 120 |
| controller File (`karat-doc/src/file/*`) | 1.300 | 650 |
| after-commit/rollback FS | 120 | 120 |
| permission File | 350 | 250 |
| `file_api.rs` (upload v1/v2, download, remove, core.api.file, preflight) | 700 | 300 |
| `/private/files`, `/backups`, Access Log | 250 | 150 |
| S-DOC-17 (`attach.rs`) | 450 | 250 |
| PDF `/JS` | 200 | 100 |
| Comment lampiran (lintas topik) | 150 | 100 |
| harness difftest (`multipart`, reset berkas, `fs_check` opsional) | 350 | 100 |
| **Jumlah** | **±4.400** | **±2.400** |

Skenario: 19 file (16 `write/file/`, 2 `read/file/`, 1 `desk/`) ±130 langkah. E2E: 1 spec (2 test) + varian
realtime bersama topik FR-RT. Fixture v4: 3 DocType (KT Attach, KT Attach Row, KT Attach Public) + 2 seed.

Urutan kerja (setiap langkah: skenario gagal di Karat dan lulus di oracle, lalu implementasi):

1. Harness: `multipart` di skema skenario, reset `public/files`/`private/files` saat pemulihan, `karat-env.sh`
   membuat direktori. Fixture v4 (bersama topik lain yang butuh v4).
2. S-HTTP-03: parser multipart + `RequestFiles` + `csrf_token` field (`write/file/multipart_shape`).
3. `pymime` + `md-5` (`docs/deps.md`).
4. Controller File `Ported` + `SiteFiles` + after-rollback FS, dengan insert File internal dan REST (`content`/`decode`).
5. `upload_file` v1/v2 + preflight + batas body (`upload_admin`, `upload_v2`, `upload_errors`, `chunked`,
   `remote_library`). Menghapus S-HTTP-20.
6. Permission File (`perm_list`, `upload_limited_private` bagian izin). Menghapus bagian File S-PERM-01.
7. `/private/files`, `/backups`, `download_file` (`static`, `upload_limited_private`). Memecah S-HTTP-06.
8. `on_trash`/`_delete_file_on_disk`, `remove_attach`, hapus berlampiran (`remove_attach`, `delete_attached`,
   `orphan_shared_hash`).
9. S-DOC-17 sisanya: Attach, relink, data URL, amend, protect/limit, toggle privat.
10. Comment lampiran + `get_docinfo` + docinfo Comment (bersama topik docinfo/Comment), lalu `desk/attach_sidebar`
    dan E2E `desk-attach.spec.ts`.
11. Keputusan user (PIL, PDF rusak, ZIP) lalu implementasi atau DEV. Perbarui `docs/stubs.md`,
    `docs/deviations.md`, `docs/upstream-map.md`.

Risiko utama: ketergantungan acceptance 1 pada boot non-Admin, docinfo+Comment, dan realtime (topik lain);
determinisme berkas antar run (5.5); keputusan PIL yang tanpa jangkar SPEC; tabel `mimetypes` yang terikat image
oracle.

## Lampiran: artefak riset dan pembersihan

- Skrip dan keluaran sementara: `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/files/` (`login.sh`,
  `pw_upload.js`, `pw_rt.js`, `upload.har`, log Playwright).
- Oracle: semua File `research-m4-*` (29 baris, termasuk yang dibuat untuk membersihkan orphan J1/J2) dihapus lewat
  penghapusan dokumen File. Dokumen `KT Simple` `jq5hugb9k2` dan `KT Types` `research-m4-ktt1` dihapus. Comment terkait
  terhapus oleh job `delete_dynamic_links`, dan Version File ikut terhapus. Direktori `public/files` dan
  `private/files` oracle kosong lagi (sama dengan awal riset). Sisa yang tidak bisa dihindari: baris `tabDeleted
  Document` (File dan dua dokumen KT, efek samping penghapusan), entri antrean Redis `insert_queue_for_Access Log`
  dari unduhan `/private/files` (Redis oracle tidak boleh disentuh), dan metadata login user uji.
- Karat: proses `karat serve` :18394 dimatikan, DB `karat_m4r4` dan user MariaDB `karat_m4r4` di-DROP,
  `var/sites-karat_m4r4` dihapus, prefiks Redis `karat_m4r4|*` dikosongkan (11 kunci). Tidak ada DB `_pristine`.
