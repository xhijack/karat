# Handoff S11 — Penyajian berkas, hook izin File, aset `node_modules` (M4 gelombang 3)

Rencana mengikat: `docs/m4/plan.md` bagian 3.2 S11; butir S11 `docs/m4/handoff-wave2.md` bagian 9; riset
`docs/m4/files.md` 2.5, 2.6, J7, J9, J14, J17. Port pribadi 18311 (proses kedua 18411), DB `karat_m4s11`.

## Progres

Mulai 12 Des 2026 dari tree bersih (HEAD `b32005c`), tanpa pekerjaan S11 sebelumnya. Urutan mengikuti tugas.

| Butir | Status | Commit |
| --- | --- | --- |
| (1) Hook `has_permission` File (`karat_doc::file::perm::has_permission`, port S10) didaftarkan ke `karat_sdk::perm_hooks`; PQC File `karat_perm::hooks::file` (klausa EXISTS per DocType `if_owner`/User Permission, DocShare) | selesai | `fd146e7` |
| (1) Jalankan ulang `write/file/upload_limited_private`, `desk/limited/upload_attach`, `desk/attach_sidebar` (oracle vs Karat pribadi) | lulus semua langkah respons (30/30); dbdiff lihat "Isu terbuka" 3 | — |
| (1) `scripts/e2e-karat.sh --grep "e-h: submittable\|sidebar FileUploader"` (DB/port pribadi) | `desk-attach.spec.ts` dan `desk-user-limited.spec.ts` e–h lulus (2/2); H9 proses B "tanpa handshake/getdoc" hanya karena `--grep` tidak memilih spec realtime | — |
| (2) Rute `/private/files/**` (hunk `pipeline.rs`), X-Accel nginx (`karat_http::files`), `download_private_file` + `find_file_by_url` + Access Log `deferred_insert` (`karat_desk::file_read`); `/backups` tetap D-4 | selesai | `fd146e7` |
| (2) `/files/**`: `try_files` publik sudah nyata (`nginx.rs`); berkas hilang = NotFoundPage S7 | diverifikasi skenario | `0ae70f2` |
| (3) `download_file` (+ alias `download_file`, override `frappe.utils.file_manager`/`frappe.core.doctype.file.file`), `get_attached_images`, `get_files_in_folder`, `get_files_by_search_text`; `get_max_file_size`/`get_file_picker_settings` sudah S10 (path lama lewat override manifest, dicek) | selesai | `fd146e7` |
| Skenario `read/file/private_serve`, `traversal` | lulus self-check + oracle vs Karat 40/40 | `0ae70f2` |
| Skenario `read/file/perm_list`, `perm_list_website` | lulus self-check + oracle vs Karat 28/28 | `a0d4918` |
| S-HTTP-06 dipecah (`/backups*` M5 `SPEC.md:396`, `/.well-known/*` M7 `SPEC.md:81`) | selesai | `18d4d52` |
| (4) DEV-39, uji drift daftar izin `node_modules`, skenario `read/file/node_modules` | selesai (10 PASS + 2 DEV) | `c1dc5f3` |
| `scripts/gen-mimetypes.sh` (`--check` = uji drift tabel `mimetypes` Python oracle) | selesai, `--check` lulus | `af37d44` |
| Urutan `pub mod file`/`pub mod misc` (fmt) | selesai | `e35903d` |
| Uji DB `find_file_by_url` (varian huruf/spasi akhir/`fid`, usulan DEV keamanan) | selesai | `455eec1` |
| Lapisan X-Accel hanya untuk respons ber-penanda (tanpa alokasi path di jalur panas, S17) | selesai | `bec157b` |
| Handoff ini | selesai | `8861e9a`, commit penutup |

## Antarmuka nyata (path:fungsi)

- `crates/karat-http/src/files.rs` (baru):
  - `PRIVATE_FILES_PREFIX`, `FORBIDDEN_DESCRIPTION`, `PRIVATE_CACHE_CONTROL`, `FORCE_DOWNLOAD_EXTENSIONS`;
  - `struct HttpException` (penanda extensions respons: `werkzeug.exceptions.HTTPException` dari handler web,
    pipeline menjawab `Failure::Http` + rollback), `fn forbidden(description) -> Response`;
  - `struct AccelRedirect { uri, serve }` (padanan `X-Accel-Redirect`, tidak pernah dikirim ke klien);
  - `fn send_private_file(private_path, path, filename, mimetype, serve) -> Response`
    (`utils/response.py:send_private_file` cabang X-Accel);
  - `async fn accel_redirect(site_dir, method, req_headers, res) -> Response` (lapisan nginx sesudah
    `process_response`: header ber-`redirect`, `ngx_http_parse_unsafe_uri`, internal redirect POST→GET, `try_files`,
    `static_files::serve`);
  - `fn parse_unsafe_uri(&[u8]) -> Option<Vec<u8>>`, `fn splitext_ext(&str) -> &str`.
- `crates/karat-http/src/pipeline.rs` (hunk S11): `run` — `/backups` D-4 S-HTTP-06; `/private/files/` →
  `state.registry.web_handler(path)` (`WebMatch::Prefix`), penanda `HttpException` → `Failure::Http`; `respond` —
  `files::accel_redirect` sesudah `process_response`/`set_cors_headers`.
- `crates/karat-perm/src/hooks/file.rs` (baru): `FILE_HAS_PERMISSION`, `PORTED_HAS_PERMISSION` (kosong),
  `PORTED_QUERY`, `has_permission_hook`, `query_conditions_hook`, `split_readable(ctx, user) -> ReadableSplit`,
  `desk_user_condition(ctx, user) -> Condition`, `user_permission_field_conditions(up, doctype, link_fields)`,
  `FieldCondition`, `ReadableSplit`. Didaftarkan di `hooks/mod.rs` (`pub mod file`, entri `SUBMODULES`).
- `crates/karat-desk/src/file_read.rs` (baru): `register(reg)` (hook izin File ke `karat_sdk::perm_hooks`,
  `WebMatch::Prefix("/private/files/")`, method `frappe.handler.download_file` + alias `download_file`,
  `frappe.core.api.file.{get_attached_images, get_files_in_folder, get_files_by_search_text}`); privat:
  `find_file_by_url`, `make_access_log`, `download_private_file`. Dipanggil `karat_desk::register` (baris
  `lib.rs`).
- `scripts/gen-mimetypes.sh [--check]` (baru).
- `scripts/karat-env.sh` langkah 1b: hanya komentar (array `node_modules_paths` tidak berubah).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-http --lib files::            # X-Accel, parse_unsafe_uri, traversal, symlink, drift node_modules
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-perm --lib hooks::   # PQC File seed v4 per user (DB)
cargo test -p karat-desk --lib file_read
scripts/gen-mimetypes.sh --check                    # butuh container backend oracle (hanya baca)
# skenario (Karat pribadi di :18311, lihat docs/difftest.md)
bash -c "source scripts/harness.sh; oracle_lock_shared && target/debug/karat-difftest scenarios --self-check \
  --only read/file/ --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2'"
bash -c "source scripts/harness.sh; oracle_lock_shared && target/debug/karat-difftest scenarios --only read/file/ \
  --oracle-db 'mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2' --karat-url http://127.0.0.1:18311 \
  --karat-sites var/sites-<db>"
E2E_KARAT_PORT=18311 E2E_KARAT_PORT_B=18411 E2E_KARAT_DB=<db> E2E_KARAT_SITES_DIR=var/sites-<db> E2E_KARAT_FORCE=0 \
  E2E_KARAT_LOG_DIR=<scratch> KARAT_MILESTONE=M4 scripts/e2e-karat.sh --grep "e-h: submittable|sidebar FileUploader"
```

Hasil (12 Des 2026, Karat pribadi `karat_m4s11`):

- `read/file/*` (5 skenario): self-check oracle lulus; oracle vs Karat 78 PASS, 0 FAIL, 2 DEV (DEV-39).
- Regresi oracle vs Karat (`DIFFTEST_DBDIFF=off`): `read/` + `www/` 262/267 lulus; 5 gagal bukan dari S11
  (`read/perm/hooks_misc*` milik S14 yang sedang berjalan, `read/filter_shape/between_non_ascii`,
  `read/perm/if_owner_shared`, `read/perm/website_shared` ber-milestone M5). `write/file/`, `desk/limited/`,
  `desk/attach_sidebar`, `desk/docinfo_attachment`, `desk/realtime/attachment_docinfo`,
  `write/lifecycle/review_shadow_attach_submit`: 235 PASS, 0 FAIL; dua skenario `isolation: reset`
  (`desk/limited/submit_cancel`, `write/file/orphan_shared_hash`) tidak dijalankan (butuh jendela).
- E2E `desk-attach.spec.ts` dan `desk-user-limited.spec.ts` e–h `TARGET=karat`: 2/2 lulus.

## Skenario

Semua `isolation: shared`, milestone M4, hanya baca seed v4 (tanpa dokumen baru; Access Log masuk antrean Redis
`insert_queue_for_Access Log` masing-masing sisi). **Tidak ada skenario `isolation: reset` S11** untuk jendela G3.

- `read/file/private_serve` (23): pemilik 200 (header Frappe + nginx, dua `Accept-Ranges`), HEAD, POST/DELETE,
  Range 206/416, 304 `If-Modified-Since` persis, 412 `If-Match`, `fid` benar/salah, privat Administrator 403
  (`no-store`, `WWW-Authenticate`), lampiran KT Attach 200 / KT Restricted 403, berkas privat user lain 403, user_perm
  lewat User Permission 200, Guest 403 (GET/HEAD), tanpa File 403, publik lewat `/private` 403, varian huruf dan
  spasi akhir 404 nginx, `/files` publik 200 dan hilang 404 NotFoundPage.
- `read/file/traversal` (17): `%2e%2e`, `..%2f`, encode ganda, `%5c`, path absolut, `..` mentah, `fid` berisi path,
  Guest; `/files` dengan `..` (404 website), melewati root (400 nginx), encode ganda, `//etc/passwd`;
  `download_file` dengan `..`/path absolut 403.
- `read/file/perm_list` (23) dan `read/file/perm_list_website` (5): lihat pesan commit `a0d4918`.
- `read/file/node_modules` (12): aset daftar izin sama byte/ETag; 2 langkah `deviation: DEV-39`.

Keamanan yang diuji di unit (`karat_http::files::tests`): traversal lewat nama berkas (`..`, `%2e%2e`, `%2f`, `%252e`,
byte nol) ditolak sebelum menyentuh disk; path absolut di nama tetap di bawah site; symlink di dalam
`private/files` diikuti seperti nginx `disable_symlinks off`; berkas hilang 404 dengan `Cache-Control`/cookie;
penolakan Karat (`serve: false`) = 404.

## Temuan keamanan upstream dan usulan DEV (butuh nomor dari ORCH)

**Oracle membocorkan berkas privat user lain lewat varian huruf `file_url`** (diamati 12 Des 2026, File
`e2e-s11-*` milik `user_perm` dan `user_limited`, sudah dihapus lewat API). `find_file_by_url`
(`core/doctype/file/utils.py:485-499`) memfilter `file_url = path` dengan collation `utf8mb4_unicode_ci` (tanpa peka
huruf, spasi akhir diabaikan), lalu `download_private_file` memanggil `send_private_file(path...)` dengan **path
request**, bukan `file_url` File yang lolos izin. Jadi bila `user_limited` memiliki File `/private/files/e2e-s11-CASE.txt`,
request `GET /private/files/e2e-s11-case.txt` lolos izin lewat File miliknya, dan nginx menyajikan berkas disk
`e2e-s11-case.txt` milik `user_perm` (200, isi rahasia). Karat tidak meniru ini:

> Usulan DEV-<n>: `download_private_file` menyajikan berkas disk hanya bila ada File yang lolos izin dengan
> `file_url` persis sama (byte) dengan path request; selain itu nginx menjawab 404 seperti berkas yang tidak ada.
> File pertama yang lolos izin (urutan `get_all`) tetap dipakai untuk `Content-Type` dan Access Log seperti upstream.
> Terlihat hanya bila dua berkas privat berbeda huruf/spasi akhir ada di disk dan user hanya berhak atas salah
> satunya (oracle 200 isi berkas lain, Karat 404). Varian huruf File milik sendiri tanpa berkas disk berhuruf itu
> tetap 404 di kedua sisi (`read/file/private_serve` langkah 20-21). Kode: `karat_desk::file_read::find_file_by_url`
> (`Found::exact`), `karat_http::files::AccelRedirect::serve`; uji `files::tests::layanan_x_accel_seperti_nginx`.

Precedent: DEV-25 (bug keamanan upstream `update_child_table`). Usul juga: laporkan ke Frappe (GHSA) bersama DEV-25.
Sampai nomor diberikan, komentar kode merujuk "usulan DEV di handoff-s11.md"; `docs/deviations.md` belum memuat baris
ini (nomor hanya dari ORCH).

## Registri

Baris milik S11 (diedit langsung): **S-HTTP-06** dipecah di `18d4d52` (`/private/files` nyata; sisa `/backups*`
M5 `SPEC.md:396` dan `/.well-known/*` M7 `SPEC.md:81`, Lokasi tetap `pipeline.rs:run`, komentar `STUB S-HTTP-06` di
dua cabang itu). **DEV-39** ditulis di `c1dc5f3`.

Untuk agen gerbang G3 (baris milik banyak tahap, M4-D22 a):

- **S-PERM-01**: pindahkan File dari daftar "Belum" ke "Di-port": "File (`file.py:get_permission_query_conditions`,
  `_scoped_attachment_condition` dkk.: `karat_perm::hooks::file`; `has_permission` port `karat_doc::file::perm`
  didaftarkan ke `karat_sdk::perm_hooks` oleh `karat_desk::file_read::register`, M4 S11)". Lokasi tidak berubah.
- **S-HTTP-02**: `handler.py:download_file` (+ `download_file`, override `frappe.utils.file_manager.download_file`
  dan `frappe.core.doctype.file.file.download_file`), `frappe.core.api.file.get_attached_images`,
  `get_files_in_folder`, `get_files_by_search_text` (+ path lama `frappe.core.doctype.file.file.*` lewat override)
  kini terdaftar di `karat_desk::file_read` dan keluar dari jalur ini (S10 mencatatnya masih di jalur sampai S11).
  Lokasi tidak berubah.
- **S-MISC-04**: tambahkan ke Perilaku: "`/private/files` (`download_private_file` → `access_log.py:make_access_log`
  → `Document.deferred_insert`, `karat_desk::file_read`) mengantrekan Access Log (`get_valid_dict` Access Log) ke
  `insert_queue_for_Access Log` lewat `deferred_insert`; seperti oracle (scheduler mati) tidak pernah sampai ke DB".
  Tidak ada komentar `STUB S-MISC-04` baru (guard tetap di `deferred_insert.rs`).

## Upstream map

Baris untuk `docs/upstream-map.md` (digabung gerbang):

- Penyajian berkas privat (`karat-http::files`, `karat-desk::file_read`, tahap S11 M4) | `app.py`,
  `utils/response.py`, `core/doctype/file/utils.py`, `core/doctype/file/file.py`, `core/doctype/access_log/access_log.py`,
  `model/document.py`, `handler.py`, `core/api/file.py`, nginx `conf.d/frappe.conf` | ada. `app.py:application`
  (cabang `/backups` D-4, `/private/files/`), `utils/response.py:download_private_file` (294-307),
  `send_private_file` (327-345, cabang X-Accel; `FORCE_DOWNLOAD_EXTENSIONS`), `core/doctype/file/utils.py:find_file_by_url`
  (485-499), `File.is_downloadable` (1017), `access_log.py:make_access_log` (49-87) → `Document.deferred_insert`
  (2310-2325), `handler.py:download_file` (262-279), `core/api/file.py:get_attached_images` (16-38),
  `get_files_in_folder` (41-60), `get_files_by_search_text` (63-80); nginx: `ngx_http_upstream_process_headers`
  (header `redirect`), `ngx_http_parse_unsafe_uri`, location `^/protected/(.*)`.
- Hook izin File (`karat-perm::hooks::file`, tahap S11 M4) | `core/doctype/file/file.py`, `hooks.py` | ada.
  `get_permission_query_conditions` (1169-1219), `_scoped_attachment_condition` (1222-1238),
  `_split_doctypes_by_owner_constraint` (1241-1258), `_split_doctypes_by_user_permissions` (1261-1290),
  `_get_user_permission_field_conditions` (1293-1322); `has_permission` (1129-1166) port S10, pendaftaran S11.
- Aset `node_modules` runtime (DEV-39) | `bundler.py` (448-461), `public/js/frappe/form/controls/code.js`,
  `views/gantt/gantt_view.js`, `scanner/index.js`, `form/print_utils.js`, `form/controls/attachment_gallery.js`,
  `views/image/image_view.js` | ada; daftar izin `scripts/karat-env.sh` langkah 1b, uji drift
  `karat_http::files::tests::daftar_izin_node_modules_sama_dengan_rujukan_public`.
- Tabel `mimetypes` | Python 3.14 `mimetypes` + `/etc/mime.types` image oracle | `scripts/gen-mimetypes.sh --check`.

## Permintaan ke ORCH dan tahap lain

1. **Nomor DEV** untuk temuan keamanan di atas (dan keputusan apakah dilaporkan ke upstream).
2. **interfaces.md** (milik ORCH): tambahkan antarmuka bagian "Antarmuka nyata" di atas; `karat-http/src/mimetypes.rs`
   (rencana S11) sengaja **tidak** dibuat: penyaji berkas memakai `karat_doc::file::mime` (interfaces.md bagian 12,
   "jangan tabel kedua"); `docs/m4/owners.tsv` boleh menghapus path itu.
3. **CI** (`scripts/ci.sh`, milik G2-fix/G3): pertimbangkan `scripts/gen-mimetypes.sh --check` di tahap yang
   menyalakan oracle (uji drift tabel; detik-an, hanya baca). Uji drift `node_modules` sudah jalan di `make check`
   (tahap `rust`) selama `reference/frappe` ada.
4. **Kebijakan symlink** (keputusan konservatif S11): `/private/files` mengikuti symlink seperti nginx
   `disable_symlinks off` (paritas oracle, dan menjaga deployment yang men-symlink `private/files` ke disk lain).
   Symlink hanya bisa dibuat lewat akses filesystem (unzip Karat tidak membuat symlink). Bila ORCH ingin menolak
   symlink yang keluar dari site, itu DEV baru.
5. **G2-fix** (pemilik `crates/karat-desk/src/file_api.rs` sesudah S10): komentar kepala `file_api.rs` (baris 4-5)
   masih menyebut `get_attached_images`, `get_files_in_folder`, `get_files_by_search_text` di jalur S-HTTP-02; kini
   ketiganya ada di `karat_desk::file_read` (S11). Komentar `karat-doc/src/file/perm.rs` sudah benar.
6. `WebMatch::Prefix("/private/files/")`: bila komposisi tidak mendaftarkannya, `Registry::web_handler` jatuh ke
   renderer `WebMatch::Any` (404 website, bukan 403). `karat-cli` selalu memanggil `karat_desk::register`; uji
   `file_read::tests::route_dan_method_terdaftar` menjaganya. Registry tidak punya cara membedakan prefix dari `Any`
   tanpa mengubah `registry.rs` (bukan milik S11).

## Isu terbuka

1. Usulan DEV keamanan menunggu nomor (lihat atas).
2. `/backups*` tetap D-4 (M5, FR-CLI-9); `/.well-known/*` tetap D-4 (M7, OAuth provider).
3. dbdiff `write/file/upload_limited_private` (S10) terhadap **oracle hidup**: `tabUser` `user_limited`
   (`last_ip` tanpa `<CLIENT_IP>` karena skenario token tanpa login setup, `last_known_versions` dari sesi browser
   agen lain di oracle) berbeda; respons 11/11 sama. Sesuai docs/difftest.md "dbdiff", gerbangnya run berpemulihan CI
   (G3). Bukan perubahan S11.
4. Status cek workspace saat serah terima (tree berisi pekerjaan tahap lain yang belum di-commit):
   `cargo clippy --workspace --all-targets -- -D warnings` hijau; `cargo deny check` hijau; `cargo test --workspace
   --no-fail-fast` hanya gagal di `stub_registry` karena S-DESK-01/S-DESK-06 (kode S9 setengah jadi, bukan S11);
   `cargo fmt --check` gagal hanya di `karat-doc/src/delete.rs` (S9, belum di-commit). Baris `pub mod` S11/S14
   dirapikan S11 (`e35903d`). Uji crate S11 (`karat-http` 96, `karat-perm` hooks, `karat-desk file_read` dengan DB)
   hijau.
5. Access Log diantrekan tetapi tidak pernah ditulis ke DB (S-MISC-04, M5), sama dengan oracle.

## Jumlah baris produksi

Perkiraan plan bagian 8 untuk S11: 1.100–1.400 baris. Realisasi (tanpa blok `#[cfg(test)]`): `files.rs` 303,
`hooks/file.rs` 280, `file_read.rs` 415, hunk `pipeline.rs` ±30, baris `lib.rs`/`mod.rs` ±10: **±1.040 baris Rust
produksi** (sedikit di bawah perkiraan, karena tabel `mimetypes` dan `mime.rs` sudah dibuat S10), ditambah
`scripts/gen-mimetypes.sh` 47 baris dan 5 skenario (±560 baris YAML).

## Lingkungan dan pembersihan

- Proses `karat serve` 18311/18411 (termasuk dua proses `e2e-karat.sh`) sudah berhenti; tidak ada listener di port itu.
- DB `karat_m4s11` (tanpa `_pristine`) dan user MariaDB `karat_m4s11` di-DROP; `var/sites-karat_m4s11` dihapus;
  `flush_karat_redis karat_m4s11` (108 kunci). `socketio_auth_secret` tidak disentuh (K-G2-9).
- Oracle: File probe `e2e-s11-case-*`/`e2e-s11-CASE-*` dihapus lewat `DELETE /api/resource/File` (berkas disk ikut
  terhapus `on_trash`); dokumen `e2e-` skenario S10 yang dijalankan ulang dihapus skenarionya sendiri (dicek: tidak ada
  File/KT Attach `e2e-` tersisa dari run S11). Sesi login: hanya login/logout harness `perm_list_website` dan skenario
  `as:`; akses lain lewat token. Counter tidak disentuh (skenario S11 hanya baca).
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-s11/`: biner salinan dan log Playwright dihapus; tersisa log
  teks kecil dan skrip probe (±0,5 MB).
