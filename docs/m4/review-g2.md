# Review G2 (M4-D20): catatan lengkap

Review adversarial satu putaran per lensa atas HEAD `6b84ef1` (sesudah gerbang G2, fixture v4), dijalankan
12 Des 2026. Lima lensa (A boot non-Administrator dan widget, B Link/pencarian/docinfo, C upload dan controller File,
D realtime dan otorisasi room, E harness/CI/alat), masing-masing dengan daftar periksa ≤ 14 butir dari orchestrator.
Setiap temuan diverifikasi skeptis oleh agen verifikasi (baca saja ke oracle, fungsi murni upstream di container
backend oracle tanpa DB, atau Karat pribadi `karat_m4rNN` port `186NN`) dan diberi putusan CONFIRMED, PLAUSIBLE, atau
REJECTED. Pemilahan memakai aturan K32: jalur Desk user biasa atau keamanan masuk M4; masukan eksotis yang sudah
fail-closed masuk M7. Catatan ini ditulis tahap G2-fix dari data review yang diserahkan orchestrator; status perbaikan
G2-fix ada di bagian 5.

## 1. Ringkasan

- Daftar periksa: 67 butir (A 13, B 13, C 14, D 13, E 14). **66 checked, 1 unchecked** (C13, jejak DB unggah/hapus di
  oracle; butuh unggahan ke oracle). C13 **dibawa ke daftar periksa G3** (M4-D20, bagian 6).
- Temuan: 21. Putusan: 20 CONFIRMED, 0 PLAUSIBLE, 1 REJECTED (A-2).
- Severity: 6 major (A-1 proses abort, C-1 bom dekompresi JPEG, C-2 overflow zip, C-3 negatif palsu pemindai PDF, C-4
  PNG/WebP bernama `.jpg` ditolak, C-5 batas body `upload_file`), 15 minor. **Tidak ada blocker** (acceptance atau
  kebocoran izin/traversal/XSS), jadi gelombang 3 tidak terblokir.
- Milestone: 12 M4 (A-1, A-3, A-5, B-2, B-3, C-1, C-2, C-3, C-4, C-5, E-1, E-2), 9 M7 (A-2 ditolak, A-4, B-1, B-4, C-6,
  C-7, C-8, D-1, D-2).
- Perutean:
  - **G2-fix (gelombang 3, paralel; K-G2-13)**: A-1, A-5, B-2, B-3, C-1, C-2, C-3, C-4, E-1, E-2 (10 temuan M4). Bagian
    (c) B-3 butuh verifikasi tulis sisi oracle → jendela G3.
  - **Tahap gelombang 3 lain**: A-3 → S14 (tabel ADR 0003, plan.md:906-908); C-5 → S14 (hunk `pipeline.rs` di luar
    rute berkas, `owners.tsv:75`, dikecualikan untuk G2-fix); verifikasi tulis sisi oracle C-5 → G3.
  - **M7 hardening** (pemilik data review G2-fix, milestone M7; dicatat saja kecuali disebut lain di bagian 5): A-4,
    B-1, B-4, C-6 (butuh verifikasi tulis → G3 bila diambil), C-7, C-8, D-1, D-2.
  - **Ditolak**: A-2 (tiruan bug izin upstream Heatmap sesuai `SPEC.md:654`; usulan butir laporan Gate 2 untuk S18).
- Pengamatan untuk ORCH (lensa B dan E): pukul 14:31:36 `tabSessions` oracle memuat satu sesi Administrator Active yang
  bukan dari reviewer (kemungkinan agen gelombang 3 atau reviewer lensa lain). Sebelumnya 0.

## 2. Daftar periksa per lensa

Kolom "Temuan" merujuk bagian 3. Status `checked` kecuali ditulis lain.

### Lensa A: boot non-Administrator, widget, Notification Settings (S6b, S5b)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| A1 | Boot non-Administrator setiap key vs oracle (`user_limited`, `user_perm`, `user_perm2`), fokus kebocoran | JSON `frappe.boot` utuh dari `GET /desk` oracle vs Karat pribadi (API key, `user_perm2` login lalu logout POST+CSRF, juga Administrator): 88 key identik, termasuk `user.can_*`, `allowed_workspaces`, `module_sidebars`, `dock`, `app_data`, `page_info`, `allowed_reports`, `dashboards`, `link_title_doctypes`. Selisih hanya `sitename` dan `desktop_icon_urls` (himpunan `os.listdir`). Tujuh deep link `/desk/*` `user_limited` identik; Guest 301 dan API key `user_disabled` 401 sama | - |
| A2 | Guard `snapshot.rs` (`__messages` S-BOOT-14, `print_css` S-BOOT-16) | Guard `__messages` = sha256 `"0\n"`, jadi baris Translation `en` apa pun langsung D-4; bahasa `id` → 501 S-BOOT-14. Guard `print_css` mencakup semua masukan `get_print_style(for_legacy=True)`. Website User bersesi ditolak sebelum boot; lewat API key `session.data.user_type` kosong di kedua sisi | - |
| A3 | `custom_icon.rs` paritas `ElementTree.tostring`, keamanan parser, `SymbolError` | 35 kasus tepi lewat `to_symbol` upstream (fungsi murni di container) dan Karat: 33 sama. Beda `xmlns:a=""` dan `xmlns:xmlns` (A-4); subset DTD internal ditolak sebelum parse (S-BOOT-30); bersarang dalam membuat proses abort (A-1). Galat Parse menjadi SessionBootFailed seperti upstream | A-1, A-4 |
| A4 | `create_notification_settings` saat `GET /desk` pertama: paralel, titik commit, Guest/Website User, user dihapus/nonaktif | Empat `GET /desk` paralel pertama `user_nosettings` di Karat pribadi: 1×200, 3×500 SessionBootFailed (1020 → QueryDeadlockError), 1 dokumen dan 4 baris anak; upstream setara (exists lalu insert). Titik commit setara `desk.py`; mode read_only DoesNotExistError; Guest dialihkan; `user_disabled` 401 | - |
| A5 | Layer Custom Sidebar/Dock per user, `block_modules`, `is_workspace_manager`, app tanpa izin | `layer_names_for` memakai filter dan `or_filters` yang sama dengan `custom_sidebar/address.py:get_layers_for`; `get_list` Custom Sidebar/Dock = oracle; Dock Item/Sidebar Item 403 di kedua sisi; `apps.rs` setia `boot.py:get_app_data` | - |
| A6 | Number Card `get_result`/`get_percentage_difference`: izin, injeksi `filters_json`/`aggregate_function_based_on`, bug 1064 | 11 variasi doc, 9 filter, 5 jalur galat, 4 kartu sebagai `user_limited` di kedua sisi (permlevel 2 403, `tabUser.api_key` 403, injeksi 417, KT Restricted 403, kartu tak ada 404): status dan body identik. Bug 1064 tercatat S-PERM-01/DEV-23 | - |
| A7 | Dashboard Chart `get`: izin, validasi field, `cache_source`, `update_last_synced_on` (hanya source dan Karat pribadi) | Struktur setara `utils/dashboard.py`; field divalidasi lewat `get_list`/`get_query`. Cabang Heatmap `Access::Ignore` seperti `frappe.qb.get_query` (`ignore_permissions=True`): `user_limited` membaca hitungan KT Restricted dan SUM field permlevel 2 (A-2, ditolak: tiruan bug upstream) | A-2 |
| A8 | `create_dashboard_settings` dan Dashboard Settings | Setara upstream (exists, insert `ignore_permissions`, commit, `as_dict` no_nulls; panggilan ulang `None`); penjaga `guard.rs` menghitung baris dan `MAX(last_synced_on)`; counter oracle akhir tetap | - |
| A9 | `get_workspaces` sesudah perbaikan D-2 G1-fix | Keluaran keempat user = oracle; query boot `user_limited` tetap 199 dengan +40 workspace ber-Has Role. +40 workspace modul kustom → 240 (`module_placement` tanpa memo) | A-5 |
| A10 | `desk_page.rs` `get` dan `getpage`: cek role Page | 7 halaman × 4 user, POST, tanpa `name` (500), `desk_page.get` langsung (403): status dan body identik | - |
| A11 | Registri boot S-BOOT-14/16/27..30 dan tabel ADR 0003 | Penanda STUB dan baris `stubs.md` sinkron; Guest 301 dan Website User sesuai W1. Tabel ADR 0003 masih memuat S-BOOT-26 dan S-WWW-10 sebagai D-4 | A-3 |
| A12 | Uji `boot_db`, `nav_db`, `core_controllers`, widgets: golden dari oracle | Golden `boot-nav_*.json` identik dengan boot oracle hidup; `boot-custom_icon.json` dari `to_symbol` upstream. `boot_db` 9/10 (satu gagal karena DB reviewer sudah ditulis uji race, bukan bug), `nav_db`/`sidebar_db`/`misc_db` 4/4. Uji DB widgets lib dan `core_controllers` tidak dijalankan (waktu) | - |
| A13 | Spec `desk-workspace.spec.ts` dan `desk-perm-nav.spec.ts` | Asersi literal (sidebar, dock, awesomebar, href); `afterEach` logout POST+CSRF; mengasersi `dashboard_chart.get` dan `create_dashboard_settings` tidak dipanggil. Komentar basi `desk-workspace` (logout "GET") tanpa dampak | - |

### Lensa B: Link, pencarian, dokumen tertaut, docinfo, viewers (S8, S13)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| B1 | `search_link`/`search_widget`: izin, User Permission, `ignore_user_permissions`, whitelist `query`, injeksi | Sama dengan oracle untuk DocType terlarang, User Permission `user_perm`, `ignore_user_permissions` (dihormati, read_only diabaikan, ToDo), injeksi lewat `txt`/`filter_fields`/`filters`, permlevel/mask, `query=` ke fungsi tanpa whitelist (404). Beda: nama impor/atribut bukan fungsi (`Lookup::Other`) dianggap whitelisted (B-1); field child-table `tab__Auth` (B-4) | B-1, B-4 |
| B2 | `queries.rs` QUERIES memeriksa izin seperti upstream | Hanya `user_query`; setara `user.py:user_query`; empat variasi sama dengan oracle. Flag `ignore_user_permissions_for_doctype` hanya ke `user_query` (Karat lebih ketat) | - |
| B3 | `get_link_title`, `send_compressed_link_titles`, `_link_titles` | Sama dengan oracle untuk KT Titled, dokumen tak ada, KT Restricted, Scheduled Job Type tanpa izin, Language, KT Types di luar UP, KT Link V4, DocType tak dikenal. Tidak ada skenario negatif `get_link_title` | B-3 |
| B4 | `validate_link_and_fetch` (E-16) | Sama dengan oracle (permlevel 2 dibuang, mask, KT Restricted 403, UP `{}`, `ignore_user_permissions` sah). Tidak ada skenario DocType terlarang | B-3 |
| B5 | `linked_with.rs` `get_submitted_linked_docs`/`cancel_all_linked_docs`: izin per dokumen, transaksi, cabang D-4 | Setara `linked_with.py`; `user_perm` membatalkan `ktv-seed-2` di luar UP → PermissionError tanpa tulisan; cabang enqueue D-4 sebelum tulisan; savepoint dan `message_log` setara. Penolakan cancel per dokumen belum dibandingkan dengan oracle (butuh tulis, B-3c) | B-3 |
| B6 | `docinfo.rs` `get_docinfo` per komponen untuk `user_limited`/`user_perm` | 2 user × 12 dokumen + child + ToDo + Single identik (403, shared, share_logs, attachment_logs, assignments, user_info). Beda: Single tanpa baris `name` dengan `name ≠ doctype` | B-2 |
| B7 | `get_document_comments`/`add_comments`: escape, `_comments`, batas | Isi Comment non-Comment diteruskan mentah seperti oracle; tipe Comment D-4 S-DOC-10 (fixture tanpa baris itu); batas jumlah sama | - |
| B8 | `get_user_info_for_viewers` | 7 masukan sama dengan oracle (termasuk string non-JSON, TypeError, user tak ada); Guest 403; `desk/viewers_info` lulus | - |
| B9 | `hooks/comment.rs` has_permission dan PQC Comment | Setara `comment.py` (rantai `MAX_COMMENT_CHAIN_DEPTH`, PQC Administrator/unreferenced/`IN doctypes_with_read`); `get_list` dan `/api/resource` Comment 403 di kedua sisi; cabang PQC hanya teruji unit/DB | - |
| B10 | `reportview.rs` `add_user_info`, `get_field_info` (`pub(crate)`) | Diff `b0e9e4e..6b84ef1` hanya visibilitas; jalur list lain tidak berubah; label tidak dikirim sehingga tidak bocor | - |
| B11 | Skenario lensa B kedua sisi dengan kasus negatif | 16 skenario terhadap oracle hidup (kunci bersama) vs Karat pribadi: 16/16 lulus, 175 PASS. `write/linked/*` dan `desk/limited/submit_cancel` tidak dijalankan (tulisan/reset). Celah kasus negatif | B-3 |
| B12 | Biaya query `search_link`/`get_docinfo` | `search_link` 18 query (konstan untuk `page_length` 10 dan 100), User 40, `get_docinfo` 28-29, `validate_link_and_fetch` 33, `get_submitted_linked_docs` 74. Tidak meledak | - |
| B13 | Stub/DEV gelombang 2 area ini | Penanda STUB S-DESK-02, S-DESK-07, S-QUERY-03, S-DOC-10 cocok dengan Lokasi; Kelas D-4 benar. Kalimat S-DESK-02 "tidak whitelisted ... nyata 404" salah untuk nama impor dan atribut bukan fungsi | B-1 |

### Lensa C: upload, controller File, berkas, keamanan berkas (S10)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| C1 | `multipart.rs` batas ukuran, boundary, filename aneh | `read_body` menegakkan batas bertahap dan Content-Length lebih dulu (tanpa DoS memori di luar batas); parser setara Werkzeug untuk path, backslash, `%2e`, RFC2231 CR/LF, unicode, header bukan UTF-8, filename kosong/`.`. Batas body `upload_file` mengabaikan System Settings; filename ber-NUL OSError | C-5, C-7 |
| C2 | Traversal di `save_file`, `setup_folder_path`, `SiteFiles` | `is_safe_path`, `normpath`, `get_safe_file_name`, `generate_file_name`, `delete_file`, path temp chunk sama dengan upstream; penulisan selalu lewat `files_path` dengan nama tanpa `/`; realpath dipakai. Tidak ada traversal | - |
| C3 | Controller File `validate`: `file_url` lokal di luar folder, `validate_url`, `is_private`, `attached_to_*` | Urutan `before_insert`/`validate` sama dengan `file.py`; 6 varian traversal/`file://` ditolak dengan pesan upstream; `perm.rs::has_permission` port langsung. Predikat `attached_to_field` beda | C-8 |
| C4 | `upload_file` v1/v2, `client.attach_file`: Guest, Website User, tanpa write, `max_attachments`, ekstensi | Guest 403 di kedua sisi; urutan sama dengan `handler.py`; `get_max_file_size`/`get_file_picker_settings` sama. Upload `user_limited`/Website User masih D-4 S-PERM-01 (handoff-wave2 bagian 8 butir 2); `allowed_file_extensions` dan `allow_guests=1` terhalang K-G2-7 | - |
| C5 | `zip.rs` zip slip, zip bomb, nama non-UTF8 | Crate `zip` 9.9 membatasi per anggota ke ukuran deklarasi; basename, anggota tersembunyi/`__MACOSX`/folder dilewati. Jumlah ukuran deklarasi u64 overflow | C-2 |
| C6 | Pemrosesan gambar (DEV-35): batas dekompresi, orientasi, gambar rusak | `optimize_image` memakai `load_from_memory` (Limits bawaan 512 MiB). `strip_exif_data` memakai `JpegDecoder::new` tanpa Limits; PNG/WebP bernama `.jpg` ditolak 500 | C-1, C-4 |
| C7 | Pemindai PDF (DEV-36): nama ter-escape, object stream, tanpa trailer | pypdf oracle (exec baca) vs unggahan Karat: `/J#53`, `/#4AS`, `/JS` di `/ObjStm` terdeteksi pypdf, diterima Karat | C-3 |
| C8 | `remove_attach` dan hapus File: izin, berkas fisik bersama, FsUndo, Comment/realtime | Port `remove_attach`, `on_trash`, `validate_empty_folder`, `validate_protected_file`, `_delete_file_on_disk` setara; cabang ImportError `protect_attached_files` tidak di-raise (sangat jarang); Comment isi `mention` D-4 | - |
| C9 | FsUndo di semua jalur gagal, Move lintas filesystem | Commit gagal → `on_rollback` → `run_ready_in`; Remove idempoten; Move EXDEV copy+remove. `FsUndo::Remove` selalu menghapus berkas baru walau `content_hash` dipakai File lain | C-6 |
| C10 | `get_max_file_size`, `get_file_picker_settings`, method `core.api.file` D-4 | Nilai sama dengan oracle (26214400, `{}`, Guest 403); `get_attached_images`, `get_files_in_folder`, `get_files_by_search_text` D-4 di dispatch sebelum tulisan (S-HTTP-02) | - |
| C11 | `mime.rs` dan `py_mimetypes.json`; unggahan `.html/.svg/.js` publik | 19 ekstensi sama dengan `mimetypes` Python 3.14 oracle. Risiko XSS unggahan publik ada di oracle sendiri (bukan temuan Karat) | - |
| C12 | Skenario `write/file/*`, `desk-attach.spec.ts`: `fs_check` dua sisi, kasus negatif | `fs_check` membandingkan kedua sisi; kasus negatif yang ada: KT Restricted, `user_perm`, `..`, `max_attachments`, PDF `/JS` polos. Tidak ada: upload Guest/Website User, JPEG berbahaya/salah nama, PDF ter-escape/ObjStm, ZIP64, batas body. Dicatat di saran C-1..C-5 | C-1..C-5 |
| C13 | Jejak DB unggah/hapus (Version, Comment Attachment, Activity/Access Log, `_comments`, `modified`) sama dengan oracle | **unchecked**: verifikasi di oracle butuh unggahan (dilarang bagi reviewer). Yang diperiksa hanya kode (teks Comment Attachment, sanitize, urutan `after_insert`/`on_trash`); dbdiff `write/file/*` lulus di CI G2 menurut handoff-wave2. **Dibawa ke daftar periksa G3** | - |
| C14 | Registri/DEV berkas: S-HTTP-20/03 dihapus, S-DOC-17 dipecah, DEV-35/36 | S-HTTP-03/20 hilang; S-DOC-17 cocok dengan penanda; DEV-35 (gambar tanpa EXIF "byte sama") dan DEV-36 (tanpa nama ter-escape) tidak akurat | C-3, C-4 |

### Lensa D: realtime, otorisasi room socket, after-commit (S12), keamanan

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| D1 | Handshake Socket.IO: sid cookie/token, Guest, Origin, sesi kedaluwarsa | Matriks CONNECT 13 kasus (klien websocket Python) ke Karat pribadi dan oracle (kunci bersama). Origin asing: Karat menolak, oracle menerima (nginx menimpa Origin; DEV-13, lebih aman). Teks `Unauthorized:` untuk token/Basic ditolak berbeda dan tidak tercatat (warisan M1) | D-1 |
| D2 | `doc_subscribe`, `doctype_subscribe`, `task_subscribe`, `open_doc`: izin | Matriks `frappe.realtime.has_permission` 30 kasus × 3 user identik dengan oracle kecuali File (501 D-4, S-PERM-01/S11, fail-closed); uji socket hidup: `user_limited`/Guest tidak menerima event KT Restricted | - |
| D3 | Isi payload `doc_update`/`list_update`/`docinfo_update` | Setara `document.py:notify_update` dan `comment.py:notify_change`; tanpa field tambahan; `list_update` bocor ke subscriber DocType termasuk U6 | - |
| D4 | Room `user:<name>`, `website`, `all` | Prefiks room tetap; PUBLISH sintetis ke `user:Administrator` tidak sampai ke Guest/`user_limited`; `all` sampai ke System User saja, sesuai upstream | - |
| D5 | `publish.rs` resolve/RedisSink, `after_commit.rs` dedup/flush | `resolve()` setara `publish_realtime` 51-90; rollback membuang tertunda; dedup per batch setara `_realtime_log`; GET berakhir rollback tanpa event. Isu tercatat (delete_bulk, discard_side_effects) tidak dilaporkan ulang | - |
| D6 | Bridge `*|events`, `psubscribe`: isolasi per site, reconnect | Kanal DB/namespace lain dibuang; CLIENT KILL → WARN lalu tersambung lagi ±200 ms, event berikutnya sampai; tanpa unwrap/panic | - |
| D7 | `get_user_info`/`has_permission`: header `X-Frappe-Socket-Secret` (DEV-41) | Tanpa/salah/kosong header → `{}` identik dengan oracle; secret benar → data benar; `compare_digest` setara. Teks DEV-41 soal balapan SET tanpa NX tidak tepat | D-2 |
| D8 | Disconnect/logout | Sesudah logout room lama tetap menerima `doc_update`, subscribe baru ditolak (U6, terdokumentasi); disconnect setara `notify_disconnected_documents` | - |
| D9 | Dua proses: event lintas proses, kegagalan Redis terlihat | Event sampai ke kedua proses (±30 ms); proses tanpa `redis_queue` kehilangan event tetapi WARN tercatat (tidak diam) | - |
| D10 | Batas sumber daya socket | `max_payload` dan ping sama dengan Node; burst 50 socket × 4 subscribe menaikkan latensi PUT 313-517 ms; tanpa batas socket/langganan/laju (upstream setara): risiko DoS M7, bukan temuan | - |
| D11 | Harness `sio.rs`: `require`/`expect_none` tidak lulus palsu; latensi untuk K-G2-10 | Uji Karat-vs-Karat `expect_none` within_ms 1 dan 1500 GAGAL dengan benar. Latensi join (proksi `has_permission`, n=30): oracle median 6,1 ms (maks 8,6), Karat 7,0 ms (maks 11,1). Event Karat 0-40 ms sesudah respons HTTP (≤ 2 ms di bawah burst). Latensi event oracle sesudah respons butuh tulis (G3). Masukan K-G2-10 di bagian 6 | - |
| D12 | Skenario `desk/realtime/*`, `desk/limited/realtime_*`: kasus negatif room | Hanya 3 langkah `require`; 37 lainnya sudah diketahui (K-G2-6). Langkah negatif memakai within_ms 1500-2500 sehingga kebocoran akan terdeteksi sesudah S15 menambah `expect_none`. `--check` menerima `expect_none` within_ms 1 | - |
| D13 | DEV-33/34/41, penghapusan S-RT-01/02, S-DOC-09 | DEV-33/34 cocok; DEV-41 tidak tepat (D-2); sisa komentar sejarah di `scenarios/desk/realtime/http_methods.yaml:1` tanpa dampak; tidak ada jalur realtime diam tanpa baris | D-2 |

### Lensa E: harness, CI, alat, perubahan integrasi sejak G1

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| E1 | `normalize.rs` `file_name_pair` (G2 `4c04f49`) | Dua angka 10 digit, key lain, elemen larik, huruf di luar a-f, teks tetap literal. Tetapi aturan berlaku untuk semua objek ber-key `name` dan baris dbdiff semua tabel; uji negatif tanpa kasus non-File/dbdiff | E-1 |
| E2 | `dbdiff.rs` `full_hash_evidence` (K-G1-4) | Bukti hanya dari `NAME_COLUMNS` baris baru, berbentuk hash dan berhuruf, dikurangi token literal sisi lain; uji K29 (a)-(d) mengasersi beda tetap muncul | - |
| E3 | Cookie jar (K-G1-5): skenario yang kini berjalan sebagai user lain | Pemindai semua skenario: user jar sebelum/sesudah perbaikan sama kecuali `doc_method` (perbaikan yang dimaksud); `if_owner_share#3` aman (`auth.py:HTTPRequest.__init__` memanggil `init_cookies` lebih dulu) | - |
| E4 | `reset_side` `reset_jobs_settle` 60 dtk | `wait_idle` mengembalikan Err saat batas habis (gagal jelas); job bocor tetap terlihat di dbdiff skenario berikutnya | - |
| E5 | Penjaga counter `KIND_ROWS` dan `counter_refuse` | `counter-doctypes.txt` cocok dengan query DB oracle; `ROW_PROBES` lengkap; `counter_refuse` terpasang. `direct_inserts` tidak mengenali `frappe.client.save/submit` dokumen baru (tanpa skenario terdampak) | - |
| E6 | `karat-env.sh` langkah 1b (K-G2-3) | Daftar path lengkap; 0 symlink di path yang disalin; penanda idempoten. Race dua run bersamaan (tanpa flock, `.tmp` bersama) mungkin, tidak didemonstrasikan; pola sama dengan langkah 1 | - |
| E7 | `helpers.ts` logout POST+CSRF, `afterEach`/`afterAll` spec @M4 | Spec desk @M4 benar. `www-website-user.spec.ts` dan `www-session-expired.spec.ts` tanpa `afterEach`/`afterAll` | E-2 |
| E8 | `scripts/ci.sh`: `difftest_bin` di `finalize_oracle` dalam `\|\|`, tahap terlewat diam, `m4-report.txt`, LogTail | Perbaikan B-7 G1 benar; `difftest_bin ... \|\| rc=1` tidak berubah (catatan G1 bagian 6; tanpa dampak baru karena biner dibangun `difftest.sh` di run yang sama); `stage_rust` melewati uji DB/Redis hanya dengan PERINGATAN (pre-existing) | - |
| E9 | `commit-own.sh`/`commit-own-test.sh` | 137 lulus (kasus 10 dan 11); `diff-tree -z` + `mapfile -d ''`; tidak ada jalan pintas baru | - |
| E10 | Registri multi-pemilik G2 | 8 baris (S-HTTP-02, S-DOC-12, S-PERM-01, S-DOC-08, S-DESK-01, S-DESK-07, S-DOC-15, S-AUTH-15) sesuai kode; S-DOC-15 juga punya penanda di `tests/format_oracle.rs` (file uji) | - |
| E11 | Spot-check perbaikan review G1 bagian 5 | A-1/A-2, A-3, B-1..B-5, C-4, D-2 benar-benar diperbaiki dengan uji | - |
| E12 | Diff produksi `b0e9e4e..6b84ef1`: unwrap/expect/unsafe/TODO/hardcode | 0 hit (selain string pesan "unsafe content" PDF); rekaman `__messages`/`print_css` ber-guard dan terdaftar | - |
| E13 | `upstream-map.md` gelombang 2 dan `interfaces.md` bagian 12 | 152 rujukan: path Karat ada di HEAD, fungsi upstream ada di `reference/frappe` | - |
| E14 | Dependency sejak `b0e9e4e` | Hanya `roxmltree` 0.21.2 (MIT OR Apache-2.0, fitur `std`), tercatat `docs/deps.md:29`; `cargo deny check licenses bans sources` ok (advisories butuh jaringan) | - |

## 3. Temuan

Kolom: putusan verifikasi, severity, milestone, pemilik, perutean. Bukti lengkap diringkas; data mentah reviewer ada di
catatan progres scratch reviewer (`m4-review-g2/{A,B,C,D,E}/progress.md`), berkas uji lensa C di
`m4-review-g2/C/{scripts,gen}/`.

| ID | Judul | Butir | Putusan | Severity | Milestone | Pemilik | Perutean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A-1 | Custom Icon SVG bersarang dalam membuat seluruh proses Karat abort (stack overflow) | A3 | CONFIRMED | **major** | M4 | G2-fix | G2-fix |
| A-2 | Heatmap `dashboard_chart.get` membaca tanpa izin (tiruan bug upstream) | A7 | REJECTED | minor | M7 | - | Ditolak; butir opsional laporan Gate 2 (S18) |
| A-3 | Tabel ADR 0003 masih mencatat S-BOOT-26 dan S-WWW-10 sebagai D-4 | A11 | CONFIRMED | minor | M4 | S14 | S14 |
| A-4 | `to_symbol` menerima `xmlns:a=""` dan `xmlns:xmlns` yang ditolak expat | A3 | CONFIRMED | minor | M7 | G2-fix | M7 hardening (boleh digabung A-1) |
| A-5 | `get_workspaces` N+1: `module_placement` satu query per workspace bermodul kustom | A9 | CONFIRMED | minor | M4 | G2-fix | G2-fix |
| B-1 | `query` `search_widget` ke nama impor/atribut bukan fungsi dijawab D-4, bukan 404/500 | B1 | CONFIRMED | minor | M7 | G2-fix | M7 hardening (kalimat S-DESK-02 diperbaiki di M4) |
| B-2 | `get_docinfo` Single tanpa baris `name` mengganti `name` dengan nama DocType | B6 | CONFIRMED | minor | M4 | G2-fix | G2-fix |
| B-3 | Skenario lensa B tanpa kasus negatif izin (`get_link_title`, `validate_link_and_fetch`, cancel per dokumen) | B11 | CONFIRMED | minor | M4 | G2-fix | G2-fix; sisi oracle (c) → G3 |
| B-4 | Field child-table berprefiks `__` (`tab__Auth`) memakai tabel salah (1146 vs 1054) | B1 | CONFIRMED | minor | M7 | G2-fix | M7 hardening |
| C-1 | `strip_exif_data` tanpa batas dekompresi (PIL menolak > 178.956.970 px) | C6 | CONFIRMED | **major** | M4 | G2-fix | G2-fix |
| C-2 | `unzip`: jumlah ukuran deklarasi u64 overflow (debug panic, release wrap) | C5 | CONFIRMED | **major** | M4 | G2-fix | G2-fix |
| C-3 | Pemindai PDF negatif palsu: `/J#53`, `/#4AS`, `/JS` di object stream | C7 | CONFIRMED | **major** | M4 | G2-fix | G2-fix |
| C-4 | PNG/WebP bernama `.jpg` ditolak 500 OSError; upstream menerima apa adanya | C6 | CONFIRMED | **major** | M4 | G2-fix | G2-fix |
| C-5 | Batas body `/api/method/upload_file` tidak memakai `get_max_file_size` (System Settings) | C1 | CONFIRMED | **major** | M4 | S14 | S14 (hunk `pipeline.rs`); verifikasi tulis oracle → G3 |
| C-6 | Rollback unggahan selalu menghapus berkas baru walau `content_hash` dipakai File lain | C9 | CONFIRMED | minor | M7 | G2-fix | M7 hardening (verifikasi tulis → G3) |
| C-7 | Filename multipart ber-NUL: Karat OSError dengan path, upstream ValueError | C1 | CONFIRMED | minor | M7 | G2-fix | M7 hardening |
| C-8 | `attached_to_field` memakai `char::is_alphanumeric`, bukan `\W` Python | C3 | CONFIRMED | minor | M7 | G2-fix | M7 hardening |
| D-1 | Teks CONNECT_ERROR `Unauthorized:` untuk kredensial ditolak beda dan tidak tercatat di DEV-13 | D1 | CONFIRMED | minor | M7 | G2-fix | M7 hardening |
| D-2 | DEV-41 salah menggambarkan balapan `socketio_auth_secret` (SET tanpa NX) | D7 | CONFIRMED | minor | M7 | G2-fix | M7 hardening |
| E-1 | `normalize.rs` `file_name_pair` berlaku untuk semua key `name`, bukan hanya File | E1 | CONFIRMED | minor | M4 | G2-fix | G2-fix |
| E-2 | Spec @M4 `www-website-user` dan `www-session-expired` tidak menutup sesi di jalur gagal | E7 | CONFIRMED | minor | M4 | G2-fix | G2-fix |

### Rincian per temuan

**A-1 (major).** `custom_icon.rs`: `content()`/`element()` (pembangunan pohon), `serialize()`, `namespaces()::walk`, dan
`Drop` untuk `Element` bersarang rekursif tanpa batas; `roxmltree` 0.21.2 hanya membatasi kedalaman entitas (10) dan
`nodes_limit`. Karat pribadi: baris Custom Icon `<svg>` + `<g>`×d: d=1000 → 200; d=2000/5000/100000 → koneksi putus,
log `thread 'tokio-rt-worker' has overflowed its stack` / `fatal runtime error: stack overflow, aborting`. Stack
overflow tidak bisa ditangkap, jadi seluruh proses (semua site) mati, dan karena bootinfo belum tersimpan setiap boot
Desk sesudah restart memicu abort lagi. Upstream `custom_icon.py:to_symbol` → `ElementTree.tostring`/`_serialize_xml`
rekursif → `RecursionError` (fungsi murni Python 3.14.8: d=985..995 ok, d≥996 RecursionError) yang dibungkus
`www/desk.py:get_context` → `get_session_boot_failed_error` (500 per request). `CustomIcon.validate` (`sanitize_svg` +
`is_single_svg`) menerima kedalaman berapa pun, jadi baris seperti ini bisa dibuat lewat Frappe asli (System Manager)
atau data migrasi; simpan lewat Karat D-4 (501). Beda kedua: d 996..±1500 Karat 200, upstream SessionBootFailed.
Saran: hitung kedalaman iteratif sesudah parse, tolak sebagai `SymbolError::Parse` (→ SessionBootFailed) sebelum pohon
dibangun; catat ambang sebagai deviasi; uji d=100.000 di thread ber-stack kecil.

**A-2 (REJECTED).** `widgets.rs:1612/1704` cabang Heatmap memakai `Access::Ignore`, meniru `frappe.qb.get_query`
(`database/query.py:264` `ignore_permissions=True`): `user_limited` dengan chart dict + `no_cache=1` membaca hitungan
KT Restricted dan SUM `hidden_amount` (permlevel 2). Verifikasi (python di container oracle, `frappe.set_user`, rollback,
tanpa memanggil `dashboard_chart.get`): `get_heatmap_chart_config` oracle memberi nilai identik. `SPEC.md:654`
mewajibkan meniru bug upstream yang terlihat dari luar; pencatatan hanya wajib bila berbeda. Opsional untuk S18: sebut
di laporan Gate 2 sebagai bug izin upstream yang ditiru; skenario Heatmap menunggu fixture (handoff-s05b.md:275).

**A-3.** `docs/adr/0003-stub-m1-melewati-m4.md:170` (S-WWW-10) dan `:181` (S-BOOT-26) tanpa status dihapus, padahal
kedua baris hilang dari `stubs.md` di `c4d1eb2` (S7) dan `www/desk.rs:session_boot` kini membungkus SessionBootFailed.
G2 `980ac67` menandai S-BOOT-22 tetapi melewatkan keduanya. Pemilik ADR 0003 di gelombang 3: S14 (plan.md:906-908
sudah menugasi sinkronisasi tabel). Saran: `*Status gel. 1: baris dihapus S7 (c4d1eb2)*`; cek otomatis di pengurai
tabel `stub_registry` (H10) bila dibangun.

**A-4 (M7).** `roxmltree` menerima pembatalan prefix (`xmlns:a=""`) dan deklarasi prefix `xmlns`; expat menolak
keduanya (`must not undeclare prefix`, `reserved prefix (xmlns) must not be declared or undeclared`), jadi Karat 200
dengan symbol, upstream SessionBootFailed. `sanitize_svg` upstream membuang kedua atribut, sehingga hanya tercapai
lewat baris DB tanpa validate (kelas S-BOOT-30). Keluaran tidak berbahaya. Saran: tolak kedua bentuk sebagai
`SymbolError::Parse` di penelusuran iteratif A-1, atau perluas S-BOOT-30; tambah ke golden `boot-custom_icon.json`.

**A-5.** `nav/workspaces.rs:module_placement` menjalankan `SELECT app_name FROM tabModule Def` setiap kali modul tidak
ada di `modules.txt`, tanpa memo; dipanggil per halaman di `get_workspaces` dan per modul di `sidebar.rs:395/1160`.
Upstream `utils/modules.py:get_module_placement` memakai `frappe.db.get_value(..., cache=True)` (value_cache per
request; komentar "boot asks it once per module"). Terukur: +1 query per workspace bermodul kustom (194 → 215 → 235
dengan +20/+20 workspace `ZZ Custom Mod`), 0 untuk modul di `modules.txt`. Keluaran boot sama; hanya biaya. Saran:
memo per request; perluas `nav_db.rs:get_workspaces_tanpa_query_per_halaman`.

**B-1 (M7).** `search/queries.rs:100` menyatukan `Lookup::Function { whitelist: Some(_) } | Lookup::Other`, sehingga
nama impor, konstanta, modul, dan atribut modul ber-`import *` diperlakukan whitelisted lalu jatuh ke D-4 S-DESK-02
(501). Upstream `search.py:202-221` `is_whitelisted(frappe.get_attr(query))`: fungsi impor tak ber-whitelist
(`frappe.desk.search.has_permission`, `bold`, `frappe.msgprint`) → PermissionError → 404 HTML "Invalid Method";
konstanta/modul → 500 AttributeError `__module__`; atribut tak ada → 500 AttributeError. Fail-closed (hanya method
terdaftar yang bisa dipanggil), Desk tidak mengirim query seperti ini. Kalimat S-DESK-02 (`stubs.md:105`) "tidak
whitelisted ... nyata 404" tidak akurat untuk kelas ini. Saran M4 minimal: perbaiki kalimat S-DESK-02; kode (resolusi
impor di `pymodule.rs`, AttributeError) di M7.

**B-2.** `form/docinfo.rs:513` → `rest::get_lazy_doc` → `rest/mod.rs` cabang `_ if meta.issingle()` memanggil
`karat_doc::load::get_doc_by` dengan `Value::from(doctype)`, bukan nama yang diminta. `load.rs` sudah benar (L1e-02:
tabSingles tanpa baris `name` mempertahankan nama yang diminta). Upstream `Document.__init__` memasang `self.name =
args[1]`, lalu `load_from_db` Single (`document.py:498-505`) hanya menimpa key yang ada. `get_docinfo?doctype=KT
Single V4&name=x` (`user_limited`): oracle `docinfo.name` `"x"`, Karat `"KT Single V4"`; semua query docinfo memakai
`doc.name`. Akar yang sama di `GET /api/resource/KT Single V4/x` dan `frappe.client.get`; `getdoc` (load.rs) sudah
benar. Desk normal mengirim `name=doctype`. Saran: teruskan nama yang diminta untuk `DocTarget::Name`; langkah difftest
baca untuk docinfo, `/api/resource`, `frappe.client.get`; uji DB.

**B-3.** Celah cakupan negatif izin: (a) `read/link/get_link_title.yaml` 5 langkah, semuanya `user_limited` atas
dokumen yang boleh dibaca; cek `permitted_fields`/`has_permission(select, doc)` di `link.rs:249-253` tidak dijaga uji;
(b) tidak ada skenario `validate_link_and_fetch` dengan DocType tanpa izin baca; (c) tidak ada langkah cancel dokumen
tertaut yang bisa ditemukan tetapi tidak boleh di-cancel (`linked_with.py:cancel_linked_doc` 462-466). Perilaku Karat
(a) dan (b) sama dengan oracle (cek manual); (c) Karat pribadi PermissionError tanpa tulisan, sisi oracle belum
dibandingkan (tulis). Saran: (a) skenario `read/link/get_link_title_user_perm` + Scheduled Job Type `user_limited`;
(b) KT Restricted `user_limited` 403 dengan dan tanpa `fields_to_fetch`; (c) gaya `cancel_all_hash` (dokumen
ber-nama-hash) atau skenario reset di jendela G3.

**B-4 (M7).** `karat-db/src/lib.rs:302` `table_name(doctype) = format!("tab{doctype}")` tanpa aturan `__`
(`utils/__init__.py:get_table_name` 1122-1123). `search_widget?doctype=DocType&filter_fields=["`tab__Auth`.`password`"]`
(`user_limited`, `ignore_permissions` karena doctype=DocType): oracle 500 OperationalError 1054 `Unknown column
'__Auth.parent' in 'ON'`, Karat 500 ProgrammingError 1146 `Table '...tab__Auth' doesn't exist`. Tabel `__*` tanpa kolom
`parent`, jadi tidak ada kebocoran di kedua sisi; jalur berizin 403 identik. Saran: tiru `get_table_name` dan audit
pemanggil `table_name`.

**C-1 (major).** `file/image.rs:strip_exif_data` memakai `image` 0.25.10 `JpegDecoder::new` (decoder.rs:36-37,64:
`Limits::no_limits()`), lalu `DynamicImage::from_decoder` mengalokasikan `vec![0; total_bytes]` sesuai header. JPEG
669 byte ber-EXIF dengan SOF ditambal 13500×13500: upload Administrator 200 dalam 105 dtk, VmRSS 48 MB → 1,10 GB;
8000×8000 38 dtk; 65535×65535 berarti ±12,9 GB per buffer (RAM host 15 GB). Jalur terbuka untuk `user_limited` lewat
data URL Text Editor (`attach.rs:416`, `File.save(ignore_permissions=True)`): 4000×4000 200 dalam 9,5 dtk. Upstream
`utils/image.py:strip_exif_data` → `Image.open` → `_decompression_bomb_check`: `DecompressionBombError Image size
(182250000 pixels) exceeds limit of 178956970 pixels, could be decompression bomb DOS attack.` Juga: dekode memblokir
worker tokio (tanpa `spawn_blocking`). Saran: cek `dimensions()` terhadap `2 * 89_478_485` sebelum dekode, Limits
`max_alloc`, `spawn_blocking`; uji unit dan langkah negatif; perbarui DEV-35.

**C-2 (major).** `file/zip.rs:142` `members.iter().map(|m| m.size).sum()` bertipe u64. ZIP64 rakitan (anggota
2^64-1000 dan 2000): Python `sum()` tak terbatas → upstream `file.py:unzip` 756-763 417 ValidationError `Zip file
extracts to more than the maximum allowed size of 25 MB`. Karat debug: panic `attempt to add with overflow` → 500.
Release (tanpa `[profile.release]`, overflow-checks mati): wrap ke 1000, lolos cek deklarasi; anggota lalu dibaca
dengan `size_limit` ≈ 2^64 (Crc32Reader memakai ukuran deklarasi) dan cek total (`zip.rs:200-202`) baru sesudah
`read_to_end`, sehingga deflate ±1032:1 dari zip 25 MB bisa mengembang ±25 GB (analisis kode; build release dilarang
bagi reviewer). Saran: jumlah `checked_add` (overflow = terlalu besar); baca anggota dengan `take(sisa_kuota + 1)`; uji
ZIP64.

**C-3 (major).** `file/pdf.rs:24` membandingkan byte nama mentah dengan `b"JS"` dan melompati semua stream. pypdf 6.21.4
(oracle, exec baca) mendekode `#xx` pada nama dan me-resolve objek dari `/ObjStm`: `js_escaped` (`/J#53`) True,
`js_escaped2` (`/#4AS`) True, `js_objstm` True; Karat menerima ketiganya (200, berkas publik), menolak `js_plain` 417.
DEV-36 mencatat ObjStm tetapi tidak escape `#xx`, dan menyatakan PDF biasa sama dengan oracle (terbantah). Severity
major (JS PDF berjalan di sandbox penampil, bukan origin situs). Saran: dekode `#xx` sebelum membandingkan; inflate
stream `/Type /ObjStm` (FlateDecode) dan pindai isinya, atau tolak fail-closed; uji unit dan langkah negatif
`write/file/pdf`; perbarui DEV-36.

**C-4 (major).** `ops.rs:651` memanggil `strip_exif_data` bila content type dari nama = `image/jpeg` (sama dengan
`file.py:922-930`), tetapi `image.rs:10` selalu memakai `JpegDecoder`, dan galat menjadi OSError 500. PNG/WebP bernama
`.jpg` (kasus umum: browser menyimpan WebP sebagai `.jpg`): Karat 500 `OSError: cannot identify image file (Format error
decoding Jpeg ...)`; PIL 13 oracle: format dideteksi dari isi, tanpa EXIF isi dikembalikan apa adanya. Teks bernama
`.jpg`: upstream `UnidentifiedImageError`, Karat `OSError`. Bertentangan dengan DEV-35 ("gambar tanpa EXIF disimpan
byte demi byte sama"). Saran: `ImageReader::with_guessed_format`, kembalikan isi apa adanya bila tanpa EXIF, exc_type
`UnidentifiedImageError` untuk isi tak dikenal; perbarui DEV-35.

**C-5 (major).** `karat-http/src/pipeline.rs:run` (362-365) selalu memakai conf `max_file_size` or 25 MiB. Upstream
`app.py:init_request` 209-214: path berawalan `/api/method/upload_file` memakai `get_max_file_size()` (System Settings
× 1 MiB or conf or 25 MiB). Karat pribadi System Settings `max_file_size=30`: `get_max_file_size` 31457280, tetapi
unggahan 27.262.976 byte → 413; kebalikannya (1): upstream 413, Karat 417 (dari kode). `files.md` 2.2 butir 1 dan
`files.md:776` menyebut cabang ini, tetapi belum diimplementasi dan tidak tercatat. Fixture oracle `max_file_size=0`
(konfigurasi bawaan identik). Pemilik S14 (`owners.tsv:75`, hunk `pipeline.rs` selain rute berkas; dikecualikan untuk
G2-fix). Skenario menunggu simpan System Settings (M5, K-G2-7); sisi oracle butuh tulis → G3.

**C-6 (M7).** `ops.rs:write_file` selalu mendaftarkan `FsUndo::Remove`, dan `after_commit.rs:180` menghapusnya tanpa
syarat. Upstream `file.py:on_rollback` (328-340, `flags.new_file`) memanggil `_delete_file_on_disk` (709-724) sesudah
rollback, yang hanya menghapus thumbnail bila File lain ber-`content_hash` sama, sehingga berkas baru tertinggal
yatim. Repro Karat: `attach_file` isi sama `is_private=1` ke KT Submittable submitted → 417 UpdateAfterSubmitError →
berkas `dupB` dihapus. Karat lebih bersih tetapi menyimpang tanpa DEV (yatim `on_trash` J1 ditiru). Saran: FsUndo
bersyarat, atau DEV baru; verifikasi tulis sisi oracle → G3.

**C-7 (M7).** `file_api.rs:232` → `store.rs:io_error` memetakan `ErrorKind::InvalidInput` (path ber-NUL) ke `OSError:
[Errno 0] file name contained an unexpected NUL byte: '<path>'`; upstream `handler.py:upload_file` 193-194
`temp_path.open('wb')` → `ValueError: embedded null byte` (Werkzeug meloloskan NUL, `get_safe_file_name` tidak
menghapusnya). Kedua sisi 500 tanpa berkas; path site hanya terlihat bila traceback diizinkan (setara gating upstream).
Saran: `ValueError("embedded null byte")` tanpa path.

**C-8 (M7).** `ops.rs:956` memakai `c.is_alphanumeric() || c == '_'`; upstream `SPECIAL_CHAR_PATTERN =
re.compile(r'[\W]', re.UNICODE)` (`database/schema.py:9`). Rust menerima 19.000 code point tambahan (Mn, Mc, So,
code point lebih baru dari Unicode 16); Python tidak menerima yang ditolak Rust. `fieldname='aा'` (U+093E), `'aͅb'`
(U+0345), `'aⒶ'` (U+24B6) → Karat 200, upstream ValidationError. Tanpa dampak keamanan (identifier lewat guard
`meta.get_field`). Saran: `crate::validators::is_py_word` (tabel `\w` dari oracle, sudah ada).

**D-1 (M7).** `karat-realtime/src/server.rs:224` memetakan `LookupError::Frappe` ke `Unauthorized: <exception_line>`
(`frappe.exceptions.AuthenticationError`); upstream `authenticate.js:authenticate_with_frappe` mendapat 401 tanpa
`message` lalu `TypeError: Cannot read properties of undefined (reading 'installed_apps')`. Kelima kasus kredensial
ditolak (token salah, `user_disabled`, Basic, key tak dikenal, Bearer) sama di Karat (tanpa enumerasi user). Desk tidak
mencapai jalur ini. Kode dari M1. Saran: satu kalimat di DEV-13 dan koreksi komentar `auth.rs:11-12`, atau teks tetap
tiruan oracle.

**D-2 (M7).** `karat-realtime/src/methods.rs:get_socketio_secret` GET → SET tanpa NX → GET; `CacheBackend`
(`karat-core/src/cache.rs:80`) tanpa varian NX. Upstream `realtime/__init__.py:get_socketio_secret` 137-147 dan
`realtime/auth.py` memakai `set(..., nx=True)` ("the first writer wins"). Urutan A:GET nil, B:GET nil, A:SET a, A:GET
a, B:SET b membuat A membandingkan dengan rahasia yang lalu ditimpa; SET Karat juga bisa menimpa rahasia NX server
realtime eksternal. Klaim DEV-41 "berakhir dengan nilai tulisan terakhir yang sama-sama dibaca ulang" (dan komentar
`methods.rs:52-55`) salah. Dampak kecil dan fail-closed (hanya saat kunci belum ada, hanya dengan header DEV-41).
Saran: `set_nx` di fasad cache, atau koreksi teks DEV-41.

**E-1.** `normalize.rs:1139-1147` `file_name_pair` hanya memeriksa `key == "name"` dan bentuk hex10/angka, tanpa ikatan
ke File (doctype, `file_url`/`file_name`, `tabFile`). `pair_walk` menjalankannya sebelum aturan bukti, hasilnya masuk
`whole` kedua sisi sehingga nilai menjadi `<Hn>` sepanjang skenario, di key apa pun; `dbdiff.rs:532` `compare_paired`
memakai `normalize_pair` untuk baris semua tabel. Repro server tiruan: oracle `{"name":"0812345678","doctype":"Kontak
Telepon"}` vs Karat `{"name":"0a1b2c3d4e",...}` → LULUS; kontrol key `title` saja → FAIL. Paparan praktis sempit (tidak
ada nama 10 digit di skenario), tetapi aturannya lebih luas dari dokumentasinya dan tanpa uji negatif non-File/dbdiff.
Saran: konteks objek induk (doctype File atau key `file_url`/`file_name`/`attached_to_doctype` sejajar) dan nama tabel
`tabFile` untuk dbdiff; uji negatif.

**E-2.** `e2e/tests/www-website-user.spec.ts` dan `www-session-expired.spec.ts` (@M4, project `www`, dijalankan ke
oracle hidup) tanpa `afterEach`/`afterAll`/`try-finally`: kegagalan `expect` sebelum langkah logout meninggalkan sesi
`user_website`/`user_limited` di `tabSessions`. K-G2-2 (decisions.md:228) mewajibkan penutupan sesi juga sesudah tes
gagal; bukti handoff-wave2 hanya untuk run lulus. Saran: `afterEach` pola `desk-workspace.spec.ts:51-59`; untuk
Website User token CSRF tanpa `/desk` atau `/logout`; bukti `tabSessions` 0 sesudah run yang sengaja gagal di DB
pribadi.

## 4. Tindakan reviewer yang menyentuh oracle (untuk ORCH)

- Lensa A: `GET /desk` dengan API key `user_limited`/`user_perm`; `user_perm2` dan Administrator login lalu logout
  POST+CSRF (`tabSessions` oracle 0 di akhir); `getpage`, `get_result`, `get_percentage_difference`, `get_list` baca;
  `to_symbol`/`sanitize_svg`/`is_single_svg` dengan `python -I` di container backend tanpa site/DB.
  `dashboard_chart.get` dan `create_dashboard_settings` tidak dipanggil. Counter akhir tetap (Dashboard Settings 0,
  Notification Settings `user_nosettings` 0, `last_synced_on` maksimum 2026-03-06 12:38:48, `tabSeries` dasar).
  Verifikasi A-2: python Frappe di container dengan `frappe.set_user` lalu rollback, di bawah `oracle_lock_shared`.
- Lensa B: token `user_limited`/`user_perm`, Guest, dan `mysql SELECT`; tanpa login. 16 skenario difftest di bawah
  `oracle_lock_shared` (teardown logout untuk login `user_perm2` di `report_view_link_titles_user_perm2`).
- Lensa C: tanpa login; GET/method baca dan satu POST `upload_file` Guest tanpa berkas (403 sebelum menulis);
  PIL/pypdf/Werkzeug di container lewat `docker exec -i` dengan byte dari stdin, tanpa tulis.
- Lensa D: CONNECT socket sebagai Guest atau API key tanpa subscribe yang menulis; GET `has_permission`/`get_user_info`
  di bawah `oracle_lock_shared`; SELECT DB; tanpa login password; `tabSessions` 0 di akhir.
- Lensa E: satu GET tanpa cookie ke `/assets/frappe/node_modules/highlight.js/styles/tomorrow.css`; `docker exec find
  -type l` (baca); SELECT DB. Tanpa login, tanpa tulis.
- Pengamatan: sesi Administrator Active di `tabSessions` oracle `lastupdate` 2026-12-12 14:31:36 bukan dari reviewer
  lensa B maupun E.

## 5. Status perbaikan G2-fix

Diisi di akhir tahap G2-fix (12 Des 2026). Rincian antarmuka, cara uji, angka pengukuran, dan permintaan ke tahap
lain ada di [handoff-g2fix.md](handoff-g2fix.md). Semua temuan M4 milik G2-fix diperbaiki; dari temuan M7 milik G2-fix,
enam ikut diperbaiki karena kecil (A-4, B-1 kalimat registri, C-7, C-8, D-1, D-2), dua tetap M7 (B-4, C-6).

| Temuan | Status | Commit | Bukti |
| --- | --- | --- | --- |
| A-1 (major) | diperbaiki | `e8a2421` | Pohon roxmltree diserialisasi iteratif; kedalaman ≥ `MAX_DEPTH` 990 → `RecursionError` → SessionBootFailed. Unit 100.000 tingkat di thread ber-stack 256 KiB; golden +3 dari `to_symbol` upstream; `boot_db` 5000 tingkat → 500, boot berikutnya jalan. Ambang 990 vs 996 upstream: kandidat DEV (handoff bagian "Registri") |
| A-3 | bukan G2-fix | - | S14 (tabel ADR 0003) |
| A-4 (M7) | diperbaiki | `06e7c50` | `expat_namespace_error`: `xmlns:a=""` dan prefix `xmlns` → ParseError; golden +3 direkam dari upstream (gagal sebelum perbaikan) |
| A-5 | diperbaiki | `b81ac89` | Memo `ModuleAppMemo` per request; `nav_db` `get_workspaces_modul_kustom_tanpa_query_per_halaman` (jumlah query sama untuk 1 vs semua workspace bermodul kustom) |
| B-1 (M7) | kalimat registri diperbaiki; kode tetap M7 | `a018854` | Baris S-DESK-02 memisahkan `def` tanpa whitelist (404 nyata) dari `Lookup::Other` (D-4 seperti S-HTTP-02); kolom Dihapus di + M7 |
| B-2 | diperbaiki | `8660ef2` | `rest::get_doc` Single meneruskan nama yang diminta; skenario baru `desk/docinfo_single` (8 langkah, self-check dan oracle vs Karat lulus); uji DB `misc_db`. Jalur tulis Single bernama lain: verifikasi G3 |
| B-3 | diperbaiki | `eff0f40` | `read/link/get_link_title_user_perm` baru, +1 langkah `get_link_title`, +2 langkah `validate_link_and_fetch` (KT Restricted 403), `write/linked/cancel_linked_denied` baru (KT Validate ber-nama-hash, user_perm 403, docstatus tetap 1). Sisi oracle (c) diverifikasi lewat dokumen e2e- di oracle hidup, tidak perlu jendela G3 |
| B-4 (M7) | tetap M7 | - | `table_name` tanpa aturan `__` (48 pemanggil); fail-closed di kedua sisi |
| C-1 (major) | diperbaiki | `96daf76` | Batas piksel PIL (`DecompressionBombError`), `Limits` decoder, dekode di `spawn_blocking`; skenario baru `write/file/image_strip_exif` langkah bom 13500×13500 (500 sama dengan oracle) |
| C-2 (major) | diperbaiki | `286be96` | `declared_total` `checked_add`; `read_member` `Read::take(deklarasi + 1)`; skenario baru `write/file/zip_limits` (ZIP64 reviewer 417); unit `jumlah_deklarasi_zip64_tidak_overflow`, `anggota_melebihi_deklarasi_ditolak` |
| C-3 (major) | sebagian | `96daf76` | Nama ber-escape `#xx` didekode (`/J#53`, `/#4AS` → 417 sama dengan oracle; `write/file/pdf` +2 langkah). `/JS` di dalam `/ObjStm` terkompresi **masih negatif palsu**: butuh `flate2` sebagai dependency langsung (permintaan ke ORCH; DEV-36 dipertegas) |
| C-4 (major) | diperbaiki | `96daf76` | Format dari isi; tanpa EXIF disimpan byte demi byte; isi bukan gambar `UnidentifiedImageError`; langkah PNG/WebP `.jpg` di `write/file/image_strip_exif` (200, hash sama dengan oracle); DEV-35 dimutakhirkan |
| C-5 (major) | bukan G2-fix | - | S14 (hunk `pipeline.rs`); verifikasi tulis oracle G3 |
| C-6 (M7) | tetap M7 | - | Butuh verifikasi tulis oracle (G3) sebelum memilih tiru atau DEV |
| C-7 (M7) | diperbaiki | `8938ef7` | `store::io_error`: path ber-NUL → `ValueError: embedded null byte` tanpa path; unit + manual Karat pribadi |
| C-8 (M7) | diperbaiki | `f7f03e2` | `attached_to_field` memakai `validators::is_py_word` (`\w` Python); unit dengan U+093E, U+0345, U+24B6 |
| D-1 (M7) | diperbaiki | `97f1373` | Teks `Unauthorized: TypeError: ... 'installed_apps'` sama dengan Node oracle untuk semua kegagalan lookup; uji DB `socketio_db` (3 kredensial ditolak); probe oracle hidup dan Karat pribadi identik. DEV-13 tidak perlu ditambah |
| D-2 (M7) | diperbaiki | `3ab3dc4` | `RedisBackend::set_nx` (di luar trait terkunci) dipakai `get_socketio_secret`; uji Redis `set_nx_penulis_pertama_menang` (16 penulis serentak); DEV-41 dikoreksi |
| E-1 | diperbaiki | `cf4f8e4` | `file_name_pair` hanya untuk objek File (doctype File atau `file_url`/`file_name` sejajar) dan baris `tabFile`; uji normalize + dbdiff negatif; repro server tiruan reviewer kini gagal |
| E-2 | diperbaiki | `f886a24` | `afterEach` `closeSession` di kedua spec; bukti Karat pribadi spec sengaja gagal: `tabSessions` 0 (kontrol tanpa `afterEach`: 1 sesi tertinggal) |

**Tugas orchestrator lain (K-G2-10, catatan G1 bagian 6, handoff-wave2 bagian 8):**

| Butir | Status | Commit | Bukti |
| --- | --- | --- | --- |
| K-G2-10 `scripts/ci.sh`: `e2e-karat` paralel dengan `difftest` | selesai; run pembanding G3 | `84102ff` | `scripts/ci-parallel-test.sh` 24 lulus (gagal terhadap ci.sh lama); `CI_SERIAL=1` kembali serial |
| K-G2-10 waktu tunggu realtime `sio.rs` | diukur, **tidak diubah** | `74df30f` | Latensi kedua sisi dan uji `jendela_tenang_bawaan_menangkap_event_ganda_terlambat`; angka di handoff |
| G1 bagian 6: `difftest_bin` dalam konteks `||` | diperbaiki | `84102ff` | Build dicek eksplisit; kasus di `ci-parallel-test.sh` |
| `get_image_field` tanpa `.quiet()` (S8, handoff-wave2 8.6) | diperbaiki | `581699b` | Langkah baru `read/search/search_link_user_limited#23` (oracle tanpa `_server_messages`) |
| `--only` substring | opsi baru `--only-exact` | `a5a61b9` | Bawaan `--only` tidak berubah; nama tak ada menggagalkan run; unit + self-check |
| (temuan G2-fix) teardown logout harness tanpa token CSRF | diperbaiki | `13eb95d` | Sesi skenario yang membuka `/desk` dulu tertinggal di `tabSessions` oracle (kemungkinan sumber sesi "bukan dari reviewer" di bagian 1 dan 4); uji `teardown_logout_membawa_token_csrf`; empat sesi lama G2-fix tidak bisa di-logout (sid tersimpan sebagai hash), lihat handoff |

## 6. Catatan untuk daftar periksa G3

**Butir unchecked yang dibawa ke G3 (M4-D20):**

- **C13** jejak DB unggah/hapus (Version, Comment Attachment, Activity/Access Log, `_comments`, `modified` dokumen
  lampiran, urutan dan `attached_to_field`) dibandingkan dengan oracle lewat dbdiff skenario `write/file/*` di jendela
  G3 (butuh unggahan ke oracle).

**Verifikasi tulis untuk jendela G3:** ~~B-3 (c) cancel per dokumen tertaut ditolak di oracle~~ (sudah diverifikasi
G2-fix lewat dokumen e2e- ber-nama-hash di oracle hidup, `write/linked/cancel_linked_denied`); B-2 jalur tulis Single
dengan nama selain nama DocType; C-5 batas body dengan
System Settings `max_file_size`; C-6 berkas yatim sesudah rollback; ~~masukan K-G2-10: latensi event oracle sesudah
respons HTTP (D11)~~ (diukur G2-fix dengan dokumen KT Attach `e2e-g2f-*` di oracle hidup, angka di handoff-g2fix.md;
G3 tetap menjalankan run pembanding CI serial vs paralel). Lensa C menyebut C-1, C-3, C-4, C-7, C-8 juga sebagai kandidat verifikasi unggahan ke oracle
(semuanya sudah dibuktikan lewat fungsi upstream murni di container).

**Masukan K-G2-10 dari lensa D (D11):** jeda subscribe 400 ms punya margin ±35× terhadap latensi join terukur;
event Karat tiba 0-40 ms sesudah respons (DEV-29: diterbitkan sebelum respons). Berhenti begitu event `require` tiba
(quiet 0) menghilangkan deteksi duplikat dalam burst yang sama; saran: pendekkan quiet (150-200 ms), jangan hapus.
`--check` menerima `expect_none` dengan `within_ms` 1; saran batas bawah `within_ms` ≥ `DEFAULT_QUIET_MS` untuk
langkah `expect_none` (pemilik `--check` fatal: G3, K-G2-12).

**Catatan tanpa temuan yang layak dilihat lagi:**

- Race Notification Settings: 3 dari 4 `GET /desk` paralel pertama 500 (1020); upstream setara, tidak diverifikasi di
  oracle (`user_nosettings` terlarang) (A4).
- Notification Settings `get_list` `user_limited` D-4 501 (PQC belum di-port; S-PERM-01) (A).
- `create_dashboard_settings` menerima nama user mana pun tanpa cek izin (tiruan upstream) (A8).
- Boot JSON disisipkan ke `<script>` tanpa penyaringan `</script>`, sama dengan upstream (A).
- Race `karat-env.sh` langkah 1/1b tanpa `flock` dan `.tmp` bersama (E6).
- `guard.rs:direct_inserts` tidak mengenali `frappe.client.save/submit` dokumen baru (E5).
- `scripts/ci-e2e-report-test.sh` belum dipasang di CI (E; sudah tercatat review G1 bagian 5).
- Penanda STUB S-DOC-15 juga di `crates/karat-doc/tests/format_oracle.rs` (E10).
- `stage_rust` melewati uji DB/Redis hanya dengan PERINGATAN (E8, pre-existing).
- Risiko DoS realtime: Guest dapat memicu loopback `has_permission` tanpa batas pada pool DB yang sama (D10; upstream
  setara; M7).
- Risiko oracle sendiri yang ditiru Karat (bukan temuan): unggahan publik `.html/.svg/.js` dari origin site;
  `update_existing_file_docs` mengubah File ber-`content_hash` sama milik user lain; dedup `content_hash` menunjuk
  berkas privat user lain; nama temp chunk bersama antar-user; Comment "Attachment Removed" dengan `file_name` mentah
  (C).
- Sisa catatan review G1 bagian 6 yang belum ditutup (uji commit DB gagal dan `FsUndo::Move` lintas filesystem,
  `LogTail` per skenario, manifest `files-v4.sha256` tanpa symlink) tetap berlaku; status `difftest_bin` dan
  `get_image_field` ada di bagian 5.

## 7. Verifikasi tulis di jendela G3

Dijalankan agen gerbang G3 di jendela eksklusif `G3-wave3` (12 Des 2026, oracle dipulihkan dari snapshot v4 sebelum
dan sesudahnya; Karat pribadi `karat_m4g3` port 18530). Probe memakai sesi Administrator yang di-logout di akhir;
semua tulisan ke oracle hilang di pemulihan akhir jendela (M4-D4 a).

| Temuan | Putusan | Bukti oracle | Tindakan G3 |
| --- | --- | --- | --- |
| B-2 jalur tulis Single bernama lain | **CONFIRMED** (sisa tulis) | `PUT /api/resource/KT Single V4/x` menyimpan baris tabSingles `name` = `x` (`Document.__init__` + `update_single`), bacaan sesudahnya `name` `x`; Karat menyimpan `KT Single V4` (`ops.rs:get_doc_for_update` memuat Single dengan nama DocType) | Diperbaiki `1f1cc07`: nama str/int yang diminta dipertahankan; skenario baru `write/lifecycle/single_named_write` (`isolation: reset`): self-check 6/6, oracle vs Karat 6/6, biner lama gagal 5/6 |
| B-3 (c) cancel tertaut ditolak | **CONFIRMED**, perbaikan G2-fix terverifikasi | `write/linked/cancel_linked_denied` (dan `read/link/get_link_title_user_perm`, langkah baru `validate_link_and_fetch`) lulus `--self-check --repeat 3` berpemulihan (gerbang flake G3, 447/447) dan oracle vs Karat di CI G3 | Tidak ada tindakan; ditutup |
| C-5 batas body `upload_file` | **CONFIRMED**, perbaikan S14 `36bdcf5` terverifikasi | System Settings `max_file_size` 30 (lewat `PUT /api/resource/System Settings`): unggah 26 MiB privat 200 (`file_size` 27.262.976); `max_file_size` 1: unggah 2 MiB (dan 1 MiB + overhead multipart) 413 HTML Werkzeug | Karat (`tabSingles` lewat SQL karena simpan System Settings D-4, K-G2-7; restart): 30 → 26 MiB 200, 1 → 2 MiB 413 HTML sama. Batas nginx `client_max_body_size 50m` (System Settings > 50) tetap K-W3-8 (G3-fix) |
| C-6 berkas yatim sesudah rollback unggahan | **CONFIRMED** | Unggah publik `g3-c6-pub.txt` (F1), lalu `frappe.client.attach_file` isi sama `is_private=1` ke `KTS-00004.title` → 417 UpdateAfterSubmitError; `private/files/g3-c6-dupB.txt` **tetap ada** di disk oracle (yatim; `_delete_file_on_disk` melihat F1 ber-`content_hash` sama) | Karat menghapus `dupB` (`FsUndo::Remove` tanpa syarat). Tidak diperbaiki G3: tiruan setia butuh varian `FsUndo` yang membaca DB sesudah rollback (kontrak `karat_core::after_commit` terkunci, interfaces.md bagian 2), bukan perubahan kecil. Tetap M7 hardening, pemilik G3-fix/M7; selama belum ditiru ini kandidat DEV (nomor dari ORCH), handoff-wave3.md |
| C13 jejak DB unggah/hapus (butir unchecked) | dicakup CI | dbdiff skenario dan dbdiff penuh `write/file/*` oracle vs Karat berpemulihan di `KARAT_MILESTONE=M3 scripts/ci.sh full` G3 (hasil di handoff-wave3.md bagian 3) | — |
