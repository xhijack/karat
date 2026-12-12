# Handoff G2-fix — perbaikan temuan review G2 (M4 gelombang 3)

Dasar: [review-g2.md](review-g2.md) (catatan review, ditulis tahap ini di `9125864`; status per temuan di bagian 5),
keputusan K-G2-10 dan K-G2-13 ([decisions.md](decisions.md)). Port pribadi 18512 (proses kedua 18612, tidak
dipakai), DB `karat_m4g2f`, prefix Redis `karat_m4g2f`. Mulai 12 Des 2026 14:52 WIB, selesai ±16:35 WIB (dua sesi
agen; sesi kedua melanjutkan dari `581699b`).

## Progres

Status: **selesai** (satu sisa tercatat: C-3 `/ObjStm` butuh dependency, lihat "Permintaan").

| Butir | Status | Commit |
| --- | --- | --- |
| Catatan lengkap review G2 (`docs/m4/review-g2.md`), bagian 5 diisi di akhir | selesai | `9125864`, commit akhir handoff |
| A-1 (major): `to_symbol` iteratif, pohon terlalu dalam `RecursionError` -> SessionBootFailed | selesai | `e8a2421` |
| E-1: pasangan nama File 10 angka hanya untuk objek File dan baris `tabFile` | selesai | `cf4f8e4` |
| C-1, C-3, C-4 (major): bom dekompresi, format gambar dari isi, nama PDF ber-escape; DEV-35/36 | selesai (C-3 `/ObjStm` sisa) | `96daf76` |
| C-2 (major): jumlah ukuran deklarasi ZIP tanpa overflow, baca anggota dibatasi deklarasi | selesai | `286be96` |
| A-5: memo `module_placement` per request | selesai | `b81ac89` |
| B-2: `get_doc` Single mempertahankan nama yang diminta | selesai | `8660ef2` |
| E-2: spec `www-website-user`, `www-session-expired` menutup sesi di `afterEach` | selesai | `f886a24` |
| K-G2-10: `e2e-karat` paralel dengan `difftest` di `scripts/ci.sh`; `difftest_bin` gagal bila build gagal | selesai (run pembanding: G3) | `84102ff` |
| K-G2-10: analisis waktu tunggu realtime `sio.rs` | selesai, bawaan **tidak diubah** | `74df30f` |
| B-3: kasus negatif izin `get_link_title`, `validate_link_and_fetch`, cancel tertaut | selesai | `eff0f40` |
| Catatan S6b/handoff-wave2 8.6: `get_image_field` tanpa `.quiet()` | selesai | `581699b` |
| Catatan G1 bagian 6: `--only` substring -> opsi baru `--only-exact` | selesai | `a5a61b9` |
| M7 kecil yang ikut dikerjakan: C-8, C-7, A-4, D-2, D-1, B-1 (kalimat registri) | selesai | `f7f03e2`, `8938ef7`, `06e7c50`, `3ab3dc4`, `97f1373`, `a018854` |
| Temuan sendiri saat pembersihan: teardown logout harness tanpa token CSRF meninggalkan sesi `/desk` di oracle | selesai | `13eb95d` |
| M7 yang tetap M7: B-4 (`table_name` `__`), C-6 (rollback berkas ber-`content_hash` bersama) | dicatat | - |

Baris produksi Rust yang ditambahkan (21 commit G2-fix, `crates/*/src`, tanpa modul `#[cfg(test)]`, `tests/`, dan
data): **±560 tambah, ±240 hapus** (ditambah ±675 baris uji inline, 330 baris `tests/`/e2e, 345 baris skenario, 243
baris skrip). Plan bagian 8 tidak punya perkiraan G2-fix (tahap ini lahir dari K-G2-13); tidak ada FR yang melewati
3x perkiraan wajar.

## Antarmuka nyata (path:fungsi)

- `crates/karat-desk/src/boot/custom_icon.rs`: `to_symbol` (serialisasi iteratif `Work::Open/Raw`),
  `depth_reaches` (iteratif), `MAX_DEPTH` = 990, `expat_namespace_error` (A-4), `SymbolError::Recursion`.
  `get_symbols` memetakan `Parse`/`Recursion` ke `FrappeError::internal` -> `www/desk.rs:session_boot`
  SessionBootFailed.
- `crates/karat-desk/src/nav/workspaces.rs:module_placement` dengan memo `ModuleAppMemo` di `ctx.ext` (per request);
  dipakai `get_workspaces` dan `nav/sidebar.rs`.
- `crates/karat-desk/src/rest/mod.rs:get_doc`: Single meneruskan nama string/int yang diminta ke
  `karat_doc::load::get_doc_by` (tanpa nama -> None; filter -> nama DocType). Dipakai `get_lazy_doc`,
  `form/docinfo.rs`, `/api/resource`, v2, `frappe.client.get`.
- `crates/karat-desk/src/search/link.rs:get_image_field` kini `HasPerm::...quiet()`; `boot/keys.rs:link_settings`
  memakainya (salinan dihapus).
- `crates/karat-doc/src/file/image.rs:strip_exif_data` (format dari isi, `DecompressionBombError`,
  `UnidentifiedImageError`), `optimize_image` (limits sama). `crates/karat-http/src/tasks.rs:blocking` (pub,
  `spawn_blocking` + pemetaan galat) dipanggil `file/ops.rs:save_file` dan `karat-desk/src/file_api.rs:upload_file`.
  `ExcType::DecompressionBombError`, `ExcType::UnidentifiedImageError` baru di `karat-core/src/error.rs`.
- `crates/karat-doc/src/file/pdf.rs:pdf_contains_js` (nama `#xx` didekode).
- `crates/karat-doc/src/file/zip.rs`: `list_members`, `declared_total` (`checked_add`), `read_member`
  (`Read::take(deklarasi + 1)`), `unzip`.
- `crates/karat-doc/src/file/ops.rs:special_char_in_fieldname` (`validators::is_py_word`, C-8).
- `crates/karat-doc/src/file/store.rs:io_error`: path ber-NUL -> `ValueError: embedded null byte` (C-7).
- `crates/karat-db/src/cache/backend.rs:RedisBackend::set_nx` (metode inheren, **di luar** trait
  `CacheBackend` yang terkunci; `SET key value NX` -> bool). `crates/karat-realtime/src/methods.rs:get_socketio_secret`
  memakainya (D-2).
- `crates/karat-realtime/src/server.rs`: `LOOKUP_REJECTED`; semua kegagalan lookup CONNECT -> `Unauthorized:
  TypeError: Cannot read properties of undefined (reading 'installed_apps')` (D-1), galat asli di log span
  `socketio_connect`.
- `crates/karat-difftest/src/normalize.rs`: `is_file_object`, `file_name_pair(file_ctx, ...)`; `pair_walk` membawa
  `file_ctx`; `dbdiff.rs:compare_paired` meneruskan konteks `tabFile`.
- `crates/karat-difftest/src/main.rs`: opsi `--only-exact NAMA` (`Selection`, `missing_exact`).
- `crates/karat-difftest/src/runner.rs`: `Side::csrf` (token `frappe.csrf_token = "..."` dari body respons sesi jar,
  dibuang saat `sid` berganti), `csrf_in_body`, `teardown_logout` (POST logout dengan `X-Frappe-CSRF-Token`; bila
  400 `CSRFTokenError`, token diambil dari `/desk` lalu dicoba sekali lagi).
- `e2e/tests/helpers.ts:closeSession` (logout lewat `/logout` lalu `logout(page)` bila perlu; sesi tak berlaku
  dilewati; galat pembersihan tidak menutupi tes gagal).
- `scripts/ci.sh`: `prepare_pair` (Redis, biner `karat-cli`/`karat-difftest`, `FORCE=1 karat-env.sh` untuk
  `karat_dev` secara serial), `run_pair` (`e2e-karat` di latar belakang paralel dengan `difftest` bila urutan tahap
  `difftest e2e-karat`), `report_stage` per tahap, `CI_SERIAL=1` kembali serial; `difftest_bin` memeriksa build
  secara eksplisit. Uji: `scripts/ci-parallel-test.sh` (dipanggil `stage_rust` bersama `ci-e2e-report-test.sh`).

API publik baru yang tidak tercantum di `docs/m4/interfaces.md` (aditif, tanpa mengubah signature terkunci; untuk
ORCH): `karat_http::tasks::blocking`, `karat_db::cache::RedisBackend::set_nx`, dua varian `ExcType`.

## K-G2-10: angka pengukuran waktu tunggu realtime (`sio.rs`)

Diukur 12 Des 2026 di kedua sisi: socket Administrator, pemicu dokumen KT Attach `e2e-g2f-*` ber-nama-hash yang
dihapus di akhir; oracle di bawah `oracle_lock_shared`, logout 200. n=20 per butir. Skrip:
`scratchpad/m4-g2fix/rt/{lat.py,burst.py,sioc.py}` (dihapus saat pembersihan; logika ada di pesan `74df30f`).

| Ukuran | Oracle | Karat pribadi |
| --- | --- | --- |
| `list_update` sesudah respons HTTP | median -0,45 ms, maks +3,3 ms | median -0,55 ms, maks +0,6 ms |
| `list_update` sesudah request dikirim | 16-32 ms | 20-76 ms |
| Sebaran burst `doc_update` + `list_update` satu update | maks 3 ms | maks 41 ms |
| Join `doc_subscribe` tanpa jeda lalu update | 20/20 | 20/20 |
| Burst 3 `doc_subscribe` berjeda G lalu 3 update (60 per G) | G=0 57/60 (ECONNRESET loopback, jebakan 15 realtime.md); G=50/100/150 60/60 | 60/60 untuk semua G |

Kesimpulan: `DEFAULT_QUIET_MS` 500 **tidak bisa** dipendekkan tanpa melonggarkan: event ekstra yang terlambat di
antara jendela baru dan 500 ms tidak lagi tertangkap. Uji
`crates/karat-difftest/tests/sio_client.rs:jendela_tenang_bawaan_menangkap_event_ganda_terlambat` (server tiruan
mengirim `doc_update` ganda 350 ms sesudah event yang diharapkan: `Pacing` bawaan menangkap 2 event, jendela 150 ms
hanya 1) gagal bila `DEFAULT_QUIET_MS` diturunkan di bawah ±400 ms. `DEFAULT_SUBSCRIBE_GAP_MS` 400 tidak memengaruhi
deteksi event terlambat, tetapi menjaga flake ECONNRESET oracle pada G=0; 0/60 kegagalan pada G≥50 belum cukup
sebagai bukti untuk run CI paralel yang lebih berat. **Usulan untuk jendela G3**: run pembanding dengan
`DIFFTEST_SIO_GAP_MS=150` (bila variabel itu dipasang G3) dan catat flake; bawaan tetap 400/500 ms.

Run pembanding CI serial vs paralel (`CI_SERIAL=1` vs bawaan) dilakukan G3 (K-G2-10). Lensa D review G2 juga
menyarankan batas bawah `within_ms` ≥ `DEFAULT_QUIET_MS` untuk `expect_none` saat G3 menjadikan `--check` fatal
(K-G2-12).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh      # DB pribadi dari snapshot v4
cargo test -p karat-difftest                                                  # normalize/dbdiff E-1, sio_client, --only-exact
cargo test -p karat-doc --lib file::                                          # image/pdf/zip/ops/store
cargo test -p karat-desk --lib boot::custom_icon                              # golden ElementTree + 100k tingkat
KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test boot_db --test nav_db --test misc_db
KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-realtime --test socketio_db
KARAT_TEST_REDIS=redis://127.0.0.1:6320 cargo test -p karat-db --test cache_redis set_nx
bash scripts/ci-parallel-test.sh                                              # K-G2-10 (24 kasus)
# oracle hidup vs Karat pribadi (karat-difftest mengambil oracle_lock_shared sendiri):
karat-difftest scenarios --only-exact <nama> ... --karat-url http://127.0.0.1:<port> \
  --karat-sites var/sites-karat_x --oracle-db mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 --db-diff off
```

Hasil akhir (12 Des 2026, binary sesudah `97f1373`): 15 skenario tersentuh oracle hidup vs Karat pribadi 15 lulus,
116 PASS, 0 FAIL (`desk/docinfo_single`, `write/file/{image_strip_exif,pdf,zip_limits}`,
`read/link/{get_link_title,get_link_title_user_perm,validate_link_and_fetch}`, `write/linked/cancel_linked_denied`,
`read/search/search_link_user_limited`, `desk/realtime/http_methods`, `desk/boot_{user_limited,user_perm}`,
`desk/boot_fixture_v4_{dock,misc,sidebar}`). `--db-diff off` karena dbdiff oracle hidup tercemar login agen lain
(Activity Log, Sessions, User).

Syarat selesai (12 Des 2026 ±16:25, working tree dengan perubahan agen lain yang belum di-commit):
`cargo fmt --check` dan `cargo clippy --workspace --all-targets -D warnings` hijau; `cargo test --workspace
--no-fail-fast` 1367 lulus, **1 gagal** (`karat-doc` `controller::tests::status_bawaan_sama_dengan_m2`, dari commit
S9, bukan path G2-fix; lihat "Permintaan" 2), 2 diabaikan; `cargo deny check` hijau (advisories, bans, licenses,
sources); `cargo test -p karat-difftest` 246 lulus; `karat-difftest scenarios --check` lulus;
`KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 13 lulus; `scripts/ci-parallel-test.sh` 24 lulus;
uji DB `boot_db` 10, `nav_db` 5, `misc_db` 5, `socketio_db` 1 lulus terhadap `karat_m4g2f`.

## Skenario

Baru: `desk/docinfo_single` (B-2), `write/file/image_strip_exif` (C-1, C-4), `write/file/zip_limits` (C-2),
`read/link/get_link_title_user_perm` (B-3 a), `write/linked/cancel_linked_denied` (B-3 c). Ditambah langkah:
`write/file/pdf` (+2, C-3), `read/link/get_link_title` (+1), `read/link/validate_link_and_fetch` (+2),
`read/search/search_link_user_limited` (#23, `get_image_field`). Semua `isolation: shared` (bawaan), milestone M4,
dokumen tulisan ber-nama-hash berawalan `e2e-` dan dihapus di akhir skenario.

**Skenario `isolation: reset` untuk jendela G3: tidak ada** dari G2-fix.

## Registri

Diubah langsung oleh G2-fix (baris tunggal-pemilik gelombang 1–2 yang diwarisi lewat K-G2-13):

- DEV-35 (`96daf76`): format dari isi, `DecompressionBombError`, batas alokasi crate.
- DEV-36 (`96daf76`, `286be96`): nama `#xx` didekode; `/ObjStm` dipertegas sebagai negatif palsu; ZIP.
- DEV-41 (`3ab3dc4`): kalimat balapan diganti (`SET NX` seperti upstream).
- S-DESK-02 (`a018854`): kalimat `Lookup::Other` (D-4) vs `def` tanpa whitelist (404 nyata); Dihapus di + M7.

Untuk agen gerbang (nomor DEV hanya dari plan bagian 6/tabel alokasi decisions.md; G2-fix tidak punya alokasi):

- **Kandidat DEV (A-1)**: "Custom Icon SVG bersarang dalam: Karat menolak kedalaman elemen ≥ 990 (`MAX_DEPTH`,
  `boot/custom_icon.rs`) sebagai `RecursionError` -> SessionBootFailed. Upstream `to_symbol` ->
  `ElementTree.tostring` gagal di kedalaman ≥ 996 sebagai fungsi murni (Python 3.14.8, recursionlimit 1000) dan lebih
  rendah di request nyata karena tumpukan frame, jadi pada kedalaman ±960–995 hasil bisa berbeda (Karat 200 atau 500
  tergantung tumpukan upstream). Tidak tercapai lewat `CustomIcon.validate` Karat (simpan Custom Icon D-4)." Kode:
  `crates/karat-desk/src/boot/custom_icon.rs:to_symbol`. Uji: golden `bersarang-900/1000/5000`.
- Tidak ada perubahan baris stub multi-pemilik (S-PERM-01, S-DOC-12, S-HTTP-02, S-HTTP-21, S-MISC-04).

## Upstream map

Baris untuk `docs/upstream-map.md` (digabung gerbang):

| Upstream | Karat |
| --- | --- |
| `frappe/core/doctype/custom_icon/custom_icon.py:to_symbol` (`ElementTree.fromstring` expat, `tostring` rekursif) | `karat-desk/src/boot/custom_icon.rs:to_symbol`, `depth_reaches`, `expat_namespace_error` |
| `frappe/utils/modules.py:get_module_placement` (`get_value(..., cache=True)`) | `karat-desk/src/nav/workspaces.rs:module_placement` (`ModuleAppMemo`) |
| `frappe/model/document.py:Document.__init__`/`load_from_db` (Single, `init_from_dict`) | `karat-desk/src/rest/mod.rs:get_doc` |
| `frappe/utils/image.py:strip_exif_data`, `PIL.Image._decompression_bomb_check` | `karat-doc/src/file/image.rs:strip_exif_data` |
| `frappe/utils/pdf.py:pdf_contains_js` (`pypdf.generic.NameObject.unnumber`) | `karat-doc/src/file/pdf.rs:pdf_contains_js` |
| `frappe/core/doctype/file/file.py:File.unzip` (declared total, `ZipExtFile`) | `karat-doc/src/file/zip.rs:declared_total`, `read_member`, `unzip` |
| `frappe/core/doctype/file/file.py:File.validate_attachment_references` (`database/schema.py:SPECIAL_CHAR_PATTERN`) | `karat-doc/src/file/ops.rs:special_char_in_fieldname` |
| `frappe/handler.py:upload_file` (`temp_path.open`, CPython `ValueError: embedded null byte`) | `karat-doc/src/file/store.rs:io_error` |
| `frappe/desk/search.py:get_image_field` (`frappe.has_permission` tanpa `print_logs`) | `karat-desk/src/search/link.rs:get_image_field` |
| `frappe/realtime/__init__.py:get_socketio_secret` (`set(..., nx=True)`) | `karat-realtime/src/methods.rs:get_socketio_secret`, `karat-db/src/cache/backend.rs:RedisBackend::set_nx` |
| `realtime/middlewares/authenticate.js:authenticate_with_frappe` (`catch` -> `Unauthorized: ${e}`) | `karat-realtime/src/server.rs:LOOKUP_REJECTED` |

## Permintaan ke ORCH dan tahap lain

1. **Dependency (ORCH)**: `flate2` sebagai dependency langsung `karat-doc` (sudah ada di `Cargo.lock` lewat `zip`,
   backend `zlib-rs`; tanpa crate baru di lock) untuk meng-inflate stream `/Type /ObjStm` di
   `file/pdf.rs:pdf_contains_js` (sisa C-3: `/JS` di object stream masih negatif palsu, DEV-36). Alternatif tanpa
   dependency: tolak fail-closed PDF yang memuat `/ObjStm` terkompresi (menyimpang dari oracle untuk PDF bersih,
   butuh DEV). Keputusan ORCH.
2. **S9 / G3**: `cargo test -p karat-doc --lib controller::tests::status_bawaan_sama_dengan_m2` gagal di HEAD sejak
   commit S9 (`db9dc96`/`40dccee`: Error Log ditambah ke daftar status bawaan, golden uji belum diperbarui). Bukan
   path G2-fix (`controller.rs` dikecualikan). `make check` merah karena uji ini saja.
3. **ORCH/G3**: empat sesi oracle tertinggal (bagian "Temuan saat pembersihan"); sesudah `13eb95d` skenario yang
   membuka `/desk` tidak lagi meninggalkan sesi, jadi cek "0 sesi" gerbang kini bermakna.
4. **G3**: verifikasi tulis oracle untuk B-2 (jalur tulis Single dengan nama selain nama DocType), C-5 (S14), C-6
   (M7); run pembanding CI serial vs paralel (K-G2-10); usulan `DIFFTEST_SIO_GAP_MS=150` di atas.
5. **M7**: B-4 (`karat_db::table_name` untuk nama berawalan `__`, 48 pemanggil), C-6 (FsUndo bersyarat
   `content_hash` atau DEV), B-1 kode (resolusi `Lookup::Other` di `karat-http/src/pymodule.rs`), P4 S13 (pesan
   `parse_json`, K-G2-13).

## Temuan saat pembersihan: sesi tertinggal di oracle (harness)

`runner.rs:teardown_logout` dulu mengirim POST logout **tanpa** token CSRF. Upstream `HTTPRequest.validate_csrf_token`
menolaknya (`CSRFTokenError` 400) bila sesi sudah punya `csrf_token`, yang dibuat `www/desk.py:get_context` saat
`/desk` dibuka. Akibatnya setiap skenario `as: <user>` yang membuka `/desk` (mis. `desk/boot_user_limited`,
`desk/boot_user_perm`, skenario boot/workspace lain) meninggalkan sesinya di `tabSessions` oracle hidup, di setiap run
agen mana pun. Diperbaiki di `13eb95d` (bukti: run ulang kedua skenario mencatat Login lalu Logout di Activity Log,
`tabSessions` tidak bertambah).

**Sisa yang tidak bisa dibersihkan tahap ini**: empat sesi oracle dari run G2-fix sebelum perbaikan,
`user_limited@example.com` (lastupdate 2026-12-12 15:59:32 dan 16:19:16) dan `user_perm@example.com` (15:59:34 dan
16:19:17). `tabSessions.sid` menyimpan hash sid (`sessions.py:get_session_data_from_db`, `sid_hash`), jadi sid mentah
untuk logout lewat HTTP tidak bisa diperoleh lagi, dan menghapus baris langsung di DB oracle di luar wewenang tahap.
Sesi itu kedaluwarsa sendiri (`session_expiry` 170:00) atau hilang di pemulihan gerbang; **ORCH/G3**: hapus bila
perlu. Dua sesi Administrator (lastupdate 15:32:04 dan 15:32:13) dan sesi lain di `tabSessions` bukan dari G2-fix
(kemungkinan bug teardown yang sama di run agen lain).

## Pembersihan

Proses `karat serve` 18512 dimatikan (proses kedua 18612 tidak pernah dinyalakan); `DROP DATABASE karat_m4g2f` dan
`DROP USER 'karat_m4g2f'@'%'`; `var/sites-karat_m4g2f` dihapus; `flush_karat_redis karat_m4g2f` (66 kunci); dokumen
`e2e-*` buatan G2-fix di oracle sudah dihapus skenario/skrip (diperiksa `SELECT`: tanpa File `e2e-%`, KT Attach, atau
KT Validate `-lcd` sisa); sesi login Karat pribadi dan sesi pengukuran oracle di-logout (POST + CSRF; pengecualian:
empat sesi di bagian sebelumnya); artefak Playwright, biner, dan berkas uji besar di scratch dihapus.
