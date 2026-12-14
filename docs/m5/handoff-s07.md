# Serah terima M5 tahap S7 (gelombang 1): infrastruktur dokumen dan cache

S7 mengerjakan infrastruktur dokumen dan cache M5 ([plan.md](plan.md) bagian 3.2 S7, M5-D1 c/d, M5-D11, M5-D12,
K-G2-8, U5 K11, gaps G2): kait `DocController::{init, db_insert, perm_log_options}`, dispatch `onload` lewat registri
di `getdoc`, child/field virtual (`User.active_sessions`), `add_seen`/`add_viewed`, pagar `doc_events` DocType M5,
Permission Log umum, cache dan invalidasi, uji dua `AppState`, dan `frappe.desk.notifications.get_open_count`. Port
19307 (proses kedua 19407), DB `karat_m5s07`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; badan kait di atas kerangka S1: `controller::{controller_of, run_init}`, `DocState::from_loaded` memanggil `__setup__` (`DocController::init`), `lifecycle.rs:insert` memanggil `DocController::db_insert` untuk induk bukan Single | selesai | `7ab5c6d` |
| Dispatch `onload` lewat registri di `getdoc` (`run_onload_dispatch`; `Internal` tanpa `Load` tetap D-4), izin sebelum D-4 child virtual (`LoadOpts::defer_virtual_stub`, `Loaded::virtual_stub`), registri child/field virtual global (`virtuals::{install, registry}`) dengan `User.active_sessions`, baris klien child virtual terdaftar diabaikan saat simpan, `as_dict` menserialkan child/field virtual terdaftar; `add_seen`/`add_viewed` lewat padanan `commit_after_response`, View Log `Plain`; skenario `read/user/getdoc_user_forbidden` (oracle vs Karat lulus 6/6) dan `write/timeline/getdoc_seen` (`reset`, self-check Karat vs Karat lulus 6/6 termasuk dbdiff; sisi oracle G1) | selesai | `bb3091e` |
| Pagar `doc_events` DocType M5 (`doc_events.rs`: `NOTIFICATION_COUNT_PORTED` += ToDo; `DOCTYPE_HANDLERS` Google Contacts insert/update dan Flow Session `on_share_removed`, no-op bersyarat, selain itu D-4), uji DB per handler; Permission Log umum `perm_log.rs` (dipindah dari `report.rs`; `make_perm_log` lewat `DocController::perm_log_options`, `insert_perm_log(ctx, st, before, opts)` dengan `for_doctype`/`for_document`/`fields: None`), Report memakai jalur yang sama | selesai | `4852188`, `f159374` |
| Cache dan invalidasi (M5-D11): `PERSISTENT_CACHE_KEYS`, `KARAT_RESERVED_KEYS`, `USER_CACHE_KEYS` (satu sumber), `SiteCache::{clear_site, delete_pattern_keep}`, `EpochMap::bounded` (TTL 600 detik, 1.024 kunci FIFO) untuk L1 meta/form meta; `karat_meta::cache::{clear_doctype_cache (+ ulang after-commit/after-rollback), clear_doctype_cache_all, clear_doctype_cache_from_redis, clear_global_cache, clear_site_cache, register_hooks}`; `karat_auth::session::{clear_user_cache (+ ulang), clear_user_cache_all}`; badan `karat_http::after_commit_cache` lewat jembatan `register_{user,doctype,global}_cache`; wildcard `*{dt}*` melewati antrean job/scheduler; subscriber tersambung ulang sudah membuang L1 (bus.rs `bump_all(All)`, tanpa perubahan); uji unit/DB | selesai | `1306bd0` |
| Uji dua `AppState` `crates/karat-http/tests/perm_two_appstate.rs` (registri produksi `karat_cli::registry()`, tulis tingkat rendah di A; request pertama B benar untuk role dan User Permission, meta segar sesudah pesan invalidasi; latensi meta 42 ms di host bersama, informatif); dev-dependency path karat-auth/karat-cli/karat-meta | selesai | `edd898d` |
| `dispatch.rs:after_hooks` tidak memeriksa konfigurasi untuk `onload` (keempat runner upstream no-op untuk `onload`; tanpa ini getdoc DocType `Plain` ber-Webhook/Server Script aktif akan D-4 sejak dispatch onload); handoff bagian 1-3, Registri, Upstream map, beda kecil, ukuran | selesai | `d03c7b1` (rustfmt `fd45785`) |
| Bukti suite M2-M4 (oracle hidup `read/`+`www/` 278/287, Karat vs Karat `write/`+`desk/`+`auth/` 265/267, sisa bukan dari S7), `make check` (1.558/0/2), `cargo deny`, uji DB crate tersentuh; insiden oracle hidup dan pembersihan (bagian Lingkungan) | selesai | `f88b095` |
| `frappe.desk.notifications.get_open_count` (`misc/notifications.rs`; DEV-46 `name_comparable` sebelum muat, U5 K11 ditiru, `execution_timeout(1)`), helper `karat_doc::doc_events::notification_filters_for` dan `karat_doc::controller::check_module_function`; skenario `read/misc/get_open_count` (oracle vs Karat lulus 10/10) | selesai | `0ec7594` |
| Penutupan 14 Des (bagian di bawah): (1) sisi OE `write/timeline/getdoc_seen` lulus, `_seen` OE = Karat; (2) paritas timeout `get_open_count` `{"count": []}` di `notifications.rs` dengan uji unit dan uji DB; (3) cek akhir dan pembersihan | selesai | `69aa2f8`, `424677b`, (commit ini) |

## Penutupan 14 Des

Agen penutupan S7 (workflow `wf_af18f0f5-f41`, mulai 14 Des 09.47 WIB) menutup syarat selesai yang tertahan semafor
swap, tanpa memperluas lingkup. Pemeriksaan pertama `scripts/res-lock.sh mem` 09.48 WIB kode 0: `MemAvailable` 8.191
MiB, laju swap-in 231,5 halaman/detik, swap terpakai 7.758 MiB (informasi, K-M5-4). OE memakai prosedur
`handoff-s02.md` bagian "Prosedur OE terbukti" (skrip HEAD >= `bcab93c`): port 19707/19807/19907, DB OE
`karat_m5s07_oe`, Karat pribadi 19307 (`karat_m5s07`). Slot `oe` baru didapat sesudah menunggu ±10 menit (09.52-10.02
WIB; kedua slot dipegang OE S8 dan S1, bukan kriteria memori); `serve` lalu ±1 menit (impor snapshot v4).

| Butir penutupan | Status | Commit |
| --- | --- | --- |
| (1) Sisi oracle `write/timeline/getdoc_seen` (`reset`) di OE (image `karat-oracle:v16.63.1`, snapshot v4, biner tree `f186790` di scratch (kode sama dengan `b247207`), pristine `karat_m5s07_pristine` cocok `fixtures/pristine-v4.sums`). Self-check OE (`DIFFTEST_RESET=all`, `--only-exact`): **lulus 6/6** termasuk dbdiff, reset 2 kali 1,2 detik. OE vs Karat pribadi 19307: **lulus 6/6** termasuk dbdiff, 0 respons 5xx, 0 baris `Karat M1:` di log Karat. Perbandingan `_seen` sesudah run (OE vs Karat vs pristine): `kt4-todo-1` dan `kt4-todo-2` sama-sama `["Administrator"]` di OE dan Karat (pristine `NULL`), `modified`/`modified_by` tetap nilai seed (`update_modified=False`, `model/document.py:add_seen`), `tabView Log` 0 di kedua sisi (ToDo tanpa `track_views`). Oracle tidak berbeda dari skenario, jadi skenario tidak diubah. Run ulang dengan biner berisi butir (2) bersama `read/misc/get_open_count`: 2 lulus, 16 PASS 0 FAIL. Regresi skenario baca S7 lain terhadap OE: `read/user/getdoc_user_forbidden` 6/6 dan `read/perm/if_owner_shared` 3/3 lulus; `read/perm/website_shared` langkah 2 tetap FAIL 200/501 (`controller User.onload`, menunggu S17, tidak dilonggarkan) | selesai | `69aa2f8` |
| (2) Paritas timeout `get_open_count` (`desk/notifications.py:get_open_count`: `except Exception as e: if frappe.db.is_statement_timeout(e): return {"count": []}`), seluruhnya di `crates/karat-desk/src/misc/notifications.rs` (path S7). Kode 1969 ternyata tidak hilang: semua jalur DB ke `FrappeError` (`From<DbError>`, `From<MetaError>`, `From<QueryError>`, `FrappeError::from_db_error`/`mysqldb`) menghasilkan `OperationalError` berpesan `(1969, '...')`; yang kurang hanya penangkapnya di tingkat method. Kini `timeout_as_empty_count` + `is_statement_timeout(&FrappeError)` (`exc == OperationalError` dan pesan berawalan `(1969, `; exception Frappe berteks sama bukan timeout, seperti `e.args[0] == 1969`); `get_external_links_in_child_tables` memakai penggolong yang sama (dulu `message.contains("(1969,")`). Bukti oracle (OE, metadata lock `LOCK TABLES ... WRITE` atas `tabKT V4 Misc` di koneksi lain, `get_open_count` KT V4 Misc `s7-tidak-ada` token `user_limited`): OE 200 `{"message":{"count":[]}}` 1,01 detik; Karat sebelum 500 `MySQLdb.OperationalError: (1969, 'Query execution was interrupted (max_statement_time exceeded)')`; Karat sesudah 200 `{"message":{"count":[]}}` 1,03 detik; tanpa kunci keduanya 404 `DoesNotExistError`. Pembanding jalur hitungan yang sudah ada (kunci `tabToDo`, User `user_perm` `items=["ToDo"]`): OE dan Karat sama `count: "?"`, `open_count: 0`. Skenario difftest tidak mungkin (kunci tabel tidak bisa dibuat lewat HTTP), jadi bukti mesin = uji unit `timeout_pernyataan_menjadi_count_kosong` dan uji DB `timeout_muat_dokumen_menjadi_count_kosong_db` (kunci diambil koneksi lepas dari pool dengan `lock_wait_timeout` 10 detik sebelum transaksi uji membaca tabel; uji negatif: penggolong dimatikan -> uji DB gagal di `locked.unwrap()`). `read/misc/get_open_count` OE vs Karat tetap 10/10. Atom::Tuple `registry.rs` tetap G1-fix (K-M5-8) | selesai | `424677b` |
| (3) Cek akhir di tree sesudah `424677b` (14 Des ±10.17-10.20 WIB, host bersama): `make check` hijau (fmt, clippy `-D warnings`, `cargo test --workspace` 1.567 lulus, 0 gagal, 2 diabaikan; peringatan manifest `unused dependency` `rpassword` karat-cli dan `fancy-regex` karat-desk bukan dari S7 dan tidak menggagalkan), `cargo deny check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `KARAT_TEST_SITES=... cargo test -p karat-desk --lib` 231/0 (DB pribadi dipulihkan `reset-db` dari pristine dulu). Tidak ada baris `docs/stubs.md`/`docs/deviations.md` yang berubah (paritas, bukan deviasi). Pembersihan di bagian Lingkungan | selesai | (commit ini) |

## 1. Antarmuka nyata

Semua aditif terhadap [interfaces.md](interfaces.md) bagian 2, 4, 5, dan 7 (tidak ada signature terkunci yang berubah).
Permintaan ke ORCH: catat tambahan di bawah di `interfaces.md` saat G1 mencocokkan HEAD.

| Antarmuka | Path:fungsi | Upstream |
| --- | --- | --- |
| `controller_of(meta) -> Option<Arc<dyn DocController>>`, `run_init(&mut DocState)`, `check_module_function(doctype, function) -> FrappeResult<()>` | `crates/karat-doc/src/controller.rs` | `get_controller`, `Document.__setup__` (`init_from_dict` 477, `load_from_db` 545), `get_meta_module` + `hasattr` |
| `DocState::from_loaded` memanggil `run_init` (jadi juga `from_values`, `from_dict`, `new_doc`) | `crates/karat-doc/src/lib.rs` | `model/document.py:Document.__init__` |
| `DocController::db_insert` dipanggil `insert` untuk induk bukan Single | `crates/karat-doc/src/lifecycle.rs:insert` | `Document.insert` -> `self.db_insert()` |
| `LoadOpts { for_update, defer_virtual_stub }`, `get_doc_by_opts(ctx, doctype, &Value, LoadOpts)`, `Loaded::virtual_stub: Option<FrappeError>` | `crates/karat-doc/src/load.rs` | `load_children_from_db`, `_update_computed_ct_prop` |
| `virtuals::{install, registry}`, penyedia `User.active_sessions` di `VirtualRegistry::builtin` (S11 menambah `Scheduled Job Type.next_execution` di sana) | `crates/karat-doc/src/virtuals.rs` | `core/doctype/user/user.py:User.active_sessions` 160-195 |
| `as_dict`/`get_valid_dict`: child/field virtual terdaftar diserialkan dari nilai yang dihitung saat muat; tanpa nilai D-4 (S-DOC-16) | `crates/karat-doc/src/serialize.rs` | `BaseDocument.get_valid_dict` 2627-2640, `as_dict` |
| `update_values`: baris klien child virtual terdaftar diabaikan | `crates/karat-doc/src/child.rs` | `update_child_table` (`df.is_virtual`) |
| `run_onload_dispatch(ctx, &mut DocState)` (getdoc); `run_onload(&mut Document)` lama tetap untuk `savedocs` | `crates/karat-desk/src/form/load.rs` | `desk/form/load.py:run_onload` 413-415 |
| `add_viewed`, `add_seen`, `commit_after_response` (privat) | `crates/karat-desk/src/form/load.rs` | `model/document.py:add_seen` 2089-2104, `add_viewed` 2106-2132, `database/utils.py:commit_after_response` 202-222 |
| `DOCTYPE_HANDLERS` (Google Contacts insert/update, Flow Session `on_share_removed`), `NOTIFICATION_COUNT_PORTED` += ToDo, `notification_filters_for(ctx, doctype)` | `crates/karat-doc/src/doc_events.rs` | `hooks.py:doc_events`, `google_contacts.py` 213/256, `flow_session.py` 466, `desk/notifications.py:get_filters_for` |
| `perm_log::{make_perm_log(ctx, &DocState, Event) -> FrappeResult<bool>, insert_perm_log(ctx, &DocState, Option<&Document>, &PermLogOptions), as_json_indent0, PermLogOptions}` | `crates/karat-doc/src/perm_log.rs` (dipindah dari `report.rs`) | `permission_log.py` 34-150 |
| `ReportController::perm_log_options` = `{"fields": ["roles"]}` | `crates/karat-doc/src/report.rs` | `report.py:get_permission_log_options` |
| `PERSISTENT_CACHE_KEYS`, `KARAT_RESERVED_KEYS`, `USER_CACHE_KEYS`, `L1Limits`, `CLIENT_CACHE_LIMITS`, `EpochMap::{bounded, get_at, insert_at}`, `SiteCache::{clear_site, delete_pattern_keep}` | `crates/karat-core/src/cache.rs` | `hooks.py:persistent_cache_keys`, `cache_manager.py:user_cache_keys`, `utils/redis_wrapper.py:ClientCache`, `cache_manager.py:clear_cache` |
| `karat_meta::cache` kini `pub mod`: `clear_doctype_cache` (+ ulang after-commit/after-rollback), `clear_doctype_cache_all`, `clear_doctype_cache_from_redis(ctx, Option<&str>)`, `clear_global_cache`, `clear_site_cache -> Result<u64, MetaError>`, `register_hooks` (juga dari `karat_meta::register`) | `crates/karat-meta/src/cache.rs` | `cache_manager.py:clear_doctype_cache` 132-144, `_clear_doctype_cache_from_redis` 146-195, `clear_global_cache` 114-120, `clear_cache` 297-339 |
| `clear_user_cache` (+ ulang), `clear_user_cache_all`; `USER_CACHE_KEYS` di-re-export dari karat-core | `crates/karat-auth/src/session.rs` | `cache_manager.py:clear_user_cache` 92-106 |
| `CacheClearFn`, `GlobalClearFn`, `register_{user,doctype,global}_cache`, `clear_global_cache`, badan `clear_{user,doctype}_cache` | `crates/karat-http/src/after_commit_cache.rs` | runner `database.py:run_after_transaction_callbacks` |
| method `frappe.desk.notifications.get_open_count`, `register` | `crates/karat-desk/src/misc/notifications.rs` | `desk/notifications.py` 241-438 |

Pemakaian untuk tahap berikutnya:

- **S17 (User)**: controller User harus meng-override `init` (`flags.ignore_save_passwords = Fields(["new_password"])`),
  `perm_log_options` (`fields: Some(&["role_profile_name", "roles", "module_profile", "block_modules"])`), klaim
  `Event::Onload` (`all_modules`, `has_permlevel_access_to("block_modules", "write")`), dan `db_insert` bila memakai
  savepoint `user_username`. **`savedocs` (`crates/karat-desk/src/form/save.rs`, tanpa pemilik) masih memanggil
  `run_onload` lama tanpa dispatch**: upstream `savedocs` memanggil `run_onload(doc)` penuh, jadi begitu User (atau
  DocType `Ported` lain ber-`onload`) disimpan lewat `savedocs`, `save.rs` perlu memakai `run_onload_dispatch`
  (permintaan ke ORCH: pemilik `save.rs`). `read/perm/website_shared#2` (getdoc User sendiri) baru lulus sesudah
  S17 mem-port `User.onload` (D-4 `controller User.onload` sampai itu).
- **Controller yang di-port untuk kelas ber-`get_permission_log_options`** (manifest `perm_log`: User, Custom DocPerm,
  User Permission, Role Profile, Module Profile, Custom Role, Custom Field, Property Setter, Page, DocType) **wajib**
  meng-override `perm_log_options`: kontrak `None` = tidak ada log, jadi lupa override berarti log hilang diam-diam
  (kelas tanpa controller Rust tetap D-4 di `doc_events.rs:make_perm_log`). User Permission:
  `Some(PermLogOptions::default())`; Custom DocPerm: `for_doctype: Some("DocType"), for_document: Some(parent)`.
  Filter child berbentuk dict (`DocType`: `("permissions", {"fields": (...)})`) belum didukung `fields`.
- **S15/S17/S18 (write path User/Role/User Permission/Custom DocPerm)**: panggil `karat_auth::session::clear_user_cache`
  dan `karat_meta::cache::clear_doctype_cache` di titik upstream; pengulangan sesudah commit/rollback sudah otomatis.
  Kasus jalur controller nyata ditambahkan ke `crates/karat-http/tests/perm_two_appstate.rs` lewat hunk.
- **S11**: `VirtualRegistry::builtin` (virtuals.rs, milik S7 sesudah kerangka S1) menerima baris
  `reg.field("Scheduled Job Type", "next_execution", ...)`; nilai dihitung saat muat (`get_doc_by_opts`), dokumen
  tanpa muat (insert dari dict) D-4 di serializer. `Permission Log.changed_at` juga field virtual (tidak terdaftar:
  getdoc Permission Log D-4 S-DOC-16).
- **S22 (`karat clear-cache`)**: `karat_meta::cache::clear_site_cache` (pola persisten `PERSISTENT_CACHE_KEYS`).

## 2. Cara uji

DB pribadi `karat_m5s07` (`KARAT_DB=karat_m5s07 KARAT_SITES_DIR=var/sites-karat_m5s07 scripts/karat-env.sh`), lalu:

- `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s07 cargo test -p karat-doc` (termasuk `tests/core_controllers.rs`,
  `tests/hook_order.rs`, `tests/d4_paths.rs` `muat_child_table_virtual`/`baris_child_table_virtual`,
  `doc_events::tests::{todo_notification_count_dihapus, google_contacts_no_op_bersyarat, flow_session_share_removed}`,
  `perm_log::tests::insert_perm_log_for_doctype_semua_field`, `report::tests::perm_log_report_db`).
- `cargo test -p karat-core --lib cache` (`epoch_map_berbatas_ttl_dan_fifo`, `clear_site_tidak_menghapus_antrean`).
- `KARAT_TEST_SITES=... cargo test -p karat-meta --lib cache` (`clear_doctype_cache_diulang_sesudah_commit_dan_rollback`,
  `clear_global_dan_site_tidak_menghapus_antrean`; prefix Redis acak per uji, aturan A9).
- `KARAT_TEST_SITES=... cargo test -p karat-auth --lib clear_user_cache` (`clear_user_cache_diulang_dan_semua_user`).
- `KARAT_TEST_SITES=... cargo test -p karat-http --test perm_two_appstate -- --nocapture` (latensi meta dicetak; 14 Des
  2026 ±07.50 WIB di host bersama: 42 ms, informatif).
- `KARAT_TEST_SITES=... cargo test -p karat-desk --lib misc::notifications` (termasuk uji DB
  `timeout_muat_dokumen_menjadi_count_kosong_db`: `LOCK TABLES ... WRITE` atas `tabKT V4 Misc` ±1 detik lewat koneksi
  lepas dari pool; tanpa `KARAT_TEST_SITES` dilewati).
- Skenario: lihat bagian 3.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `read/user/getdoc_user_forbidden` (baru, M5, 6 langkah: getdoc/`frappe.client.get`/REST v1/v2 User orang lain 403, User tidak ada 403) | shared, baca saja | oracle vs Karat (oracle hidup, `karat_m5s07` :19307) **lulus 6/6**; HEAD sebelum S7: 501 (D-4 child virtual sebelum izin, users.md 4.3 butir 1, review G0 B2) |
| `write/timeline/getdoc_seen` (baru, M5, 5 langkah + dbdiff: getdoc ToDo `_seen`, ulang tanpa tulis, ToDo user lain, user_limited 403 tanpa tulis, Notification Log tidak ada) | **reset** | self-check Karat vs Karat (`DIFFTEST_RESTORE=karat`, pristine `karat_m5s07_pristine`) **lulus 6/6** termasuk dbdiff; penutupan 14 Des: self-check OE **lulus 6/6** dan OE vs Karat **lulus 6/6** (bagian "Penutupan 14 Des" butir 1); oracle hidup hanya di jendela gerbang; HEAD sebelum S7: 501 (`getdoc ToDo (onload controller Python)`, timeline.md 760) |
| `read/misc/get_open_count` (baru, M5, 10 langkah: User user_nosettings semua links, `items` list/string JSON, ToDo tanpa links, tidak ada 404, nama int 1, user_limited 403 x2, user_perm U5 K11 + `reportview.get_count` 403) | shared, baca saja | oracle vs Karat **lulus 10/10**; HEAD sebelum S7: 501 S-HTTP-02 |
| `read/perm/if_owner_shared` (sudah ada, M5) | shared | **lulus 3/3** oracle vs Karat |
| `read/perm/website_shared` (sudah ada, M5) | shared | langkah 1 PASS, **langkah 2 FAIL** (Karat 501 `controller User.onload`, oracle 200): menunggu S17 (`User.onload`, `__setup__`). Tidak dilonggarkan |

Daftar `reset` untuk jendela gerbang (oracle hidup vs Karat; sisi OE sudah lulus di penutupan 14 Des):
`write/timeline/getdoc_seen`.

## Registri

Baris multi-tahap (agen gerbang menerapkan, M5-D22 a):

- **S-DOC-12**: Lokasi tambah `crates/karat-doc/src/doc_events.rs:insert_contacts_to_google_contacts`,
  `update_contacts_to_google_contacts`, `notification_filters_for`, `crates/karat-doc/src/controller.rs:check_module_function`.
  Teks: (a) `getdoc` mendispatch `onload` lewat registri (`run_onload_dispatch`): DocType `Unported` tanpa hook `onload`
  di manifest (dan tanpa `__setup__`/kelas dasar lain), mis. ToDo, Notification Log, Event, kini nyata di `getdoc`;
  `Internal` tanpa `Use::Load` tetap D-4; (b) "child table virtual" di `load.rs:get_doc_by` hanya untuk child virtual
  tanpa penyedia (`User.active_sessions` keluar); `getdoc` memeriksa izin sebelum D-4 itu; (c) `clear_doctype_notifications`
  di-port juga untuk ToDo (selain Error Log); (d) `make_perm_log` lewat `DocController::perm_log_options` untuk kelas
  ber-controller Rust (Report memakai jalur umum `perm_log.rs`); (e) handler `doc_events` Contact (Google Contacts) dan
  DocShare (`on_share_removed`) no-op bersyarat, D-4 hanya bila sinkron Google Contacts aktif; (f) `get_filters_for` dengan
  hook `notification_config` app lain dan fungsi modul `get_timeline_data` D-4.
- **S-DOC-08**: Lokasi tambah `crates/karat-doc/src/doc_events.rs:flow_session_on_share_removed`; teks: hapus DocShare atas
  `Flow Session` (`recheck_live_access`) D-4, Permanen (SPEC.md:73).
- **S-DOC-16**: teks: pengecualian `User.active_sessions` nyata (K-G2-8; registri `karat_doc::virtuals`, dihitung saat
  dimuat, diabaikan saat simpan); child virtual terdaftar pada dokumen yang tidak dimuat (insert dari dict) tetap D-4 di
  `as_dict`; sisa field/child virtual M7 `SPEC.md:83`.
- **S-HTTP-02**: `frappe.desk.notifications.get_open_count` keluar dari daftar method 501 (bila disebut).
- **DEV-46** (baris S1/S14): tambah `get_open_count` (`crates/karat-desk/src/misc/notifications.rs:linked_document_counts`:
  `name_comparable` sebelum `get_lazy_doc`; nama bukan str pada DocType ber-`name` teks -> `DoesNotExistError` "<DocType>
  <name> not found", upstream memuat dokumen pertama yang cocok secara numerik lalu menghitung tautan dengan int mentah,
  review pembuka R0A-3).

Baris milik S7 yang sudah diubah langsung: **S-DOC-10** (`add_viewed`/`add_seen` di-port; sisa D-4 `_seen` bukan list dan
`deferred_insert` View Log saat maintenance mode), commit `bb3091e`.

## Notice

Tidak ada pustaka pihak ketiga baru; semua logika port dari frappe (MIT, sudah tercantum di `THIRD_PARTY_NOTICES.md`).

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/model/document.py:Document.__setup__` (via `init_from_dict`, `load_from_db`) | `karat_doc::controller::run_init` dari `DocState::from_loaded` |
| `frappe/model/document.py:Document.insert` -> `db_insert` | `karat_doc::lifecycle::insert` -> `DocController::db_insert` |
| `frappe/model/document.py:_update_computed_ct_prop`, `load_children_from_db` (child virtual) | `karat_doc::load::get_doc_by_opts`, `karat_doc::virtuals` |
| `frappe/core/doctype/user/user.py:User.active_sessions` | `karat_doc::virtuals::active_sessions` |
| `frappe/desk/form/load.py:getdoc`, `run_onload` | `karat_desk::form::load::{getdoc, run_onload_dispatch}` |
| `frappe/model/document.py:add_seen`, `add_viewed`; `frappe/database/utils.py:commit_after_response` | `karat_desk::form::load::{add_seen, add_viewed, commit_after_response}` |
| `frappe/desk/notifications.py:clear_doctype_notifications` (ToDo), `get_filters_for` | `karat_doc::doc_events::{clear_doctype_notifications, notification_filters_for}` |
| `frappe/integrations/doctype/google_contacts/google_contacts.py:{insert,update}_contacts_to_google_contacts` | `karat_doc::doc_events::{insert,update}_contacts_to_google_contacts` |
| `frappe/flow/doctype/flow_session/flow_session.py:on_share_removed` | `karat_doc::doc_events::flow_session_on_share_removed` |
| `frappe/core/doctype/permission_log/permission_log.py` | `karat_doc::perm_log` |
| `frappe/cache_manager.py:clear_user_cache`, `clear_global_cache`, `clear_doctype_cache`, `_clear_doctype_cache_from_redis`, `clear_cache` | `karat_auth::session::{clear_user_cache, clear_user_cache_all}`, `karat_meta::cache::{clear_global_cache, clear_doctype_cache, clear_doctype_cache_all, clear_doctype_cache_from_redis, clear_site_cache}` |
| `frappe/hooks.py:persistent_cache_keys` | `karat_core::cache::PERSISTENT_CACHE_KEYS` |
| `frappe/utils/redis_wrapper.py:ClientCache` (ttl 600, maxsize 1024, FIFO) | `karat_core::cache::{EpochMap::bounded, CLIENT_CACHE_LIMITS}` |
| `frappe/desk/notifications.py:get_open_count` dan helpernya | `karat_desk::misc::notifications` |

## Beda kecil yang perlu diketahui gerbang

- `commit_after_response` (add_seen/add_viewed): upstream menjalankan callback **sesudah** respons dikirim; Karat
  menjalankannya sebagai job after-commit sesudah commit request (request ditandai `flags.commit`) dan **sebelum**
  respons dikirim (preseden DEV-29). Isi respons sama (dokumen di respons belum memuat user itu). Bila handler gagal
  sesudah `add_viewed`/`add_seen` (`get_docinfo`/`set_link_titles` melempar), upstream tetap menulis (after_response
  selalu jalan), Karat tidak (rollback membuang antrean). Galat callback upstream masuk Error Log
  ("Error executing commit_after_response callback"), Karat hanya log tracing. Usulan: catat di DEV-29 (perluasan)
  oleh gerbang bila dianggap terlihat.
- `get_open_count` di bawah `execution_timeout(1)`: timeout pernyataan pada hitungan (`get_doc_count`, `get_list`
  child) menjadi `"?"` seperti upstream; sejak penutupan 14 Des timeout di luar hitungan (muat dokumen, izin, meta) juga
  `{"count": []}` seperti upstream (dulu 500; bagian "Penutupan 14 Des" butir 2). Penggolong memakai pesan
  `(1969, ...)` `OperationalError` karena `FrappeError` tidak membawa errno bertipe; bila G1-fix menambah errno bertipe
  di `karat-core` (K-M5-8 "kode MariaDB 1969 tidak hilang"), `notifications.rs:is_statement_timeout` cukup diganti.

## Ukuran dibanding plan bagian 8

`python3 -I scripts/report/loc.py stages 481c844..HEAD` (14 Des 2026 ±08.00 WIB): S7 produksi +1.962/-398 (termasuk ±300
baris Permission Log yang dipindah dari `report.rs`), uji +725/-72; plan: produksi 1.600–2.150, uji 900–1.200 (di bawah
batas bawah uji karena uji skenario difftest tidak dihitung).

## Bukti suite M2-M4 (dispatch onload tidak mengubah DocType `Plain`/`Internal`)

Binary dari worktree bersih `target/wt-s07` (HEAD `fd45785`, target `target/s07-copy`, symlink `var`), DB pribadi
`karat_m5s07` dipulihkan `reset-db` dari pristine, port 19307 (14 Des 2026, host bersama, swap 8,0/8,0 GB; informatif):

- `make check` (working tree utama sesudah `fd45785`, tanpa `KARAT_TEST_SITES`): fmt, clippy workspace, `cargo test
  --workspace` 1.558 lulus, 0 gagal, 2 diabaikan; `cargo deny check` ok; `KARAT_STUB_GATE=M4 stub_registry` 13/13.
- `KARAT_TEST_SITES=... cargo test -p karat-doc` (termasuk `core_controllers.rs`, `hook_order.rs`, `d4_paths.rs`):
  semua biner lulus kecuali `links::tests::nilai_link_lewat_get_values` yang gagal **hanya karena DB pribadi tercemar
  dokumen KT Simple bernama `1j3q...`** dari run desk/ (nama hash berawalan digit cocok dengan `name = 1`); lulus lagi
  sesudah DB dipulihkan (lihat di bawah).
- oracle hidup (tanpa pemulihan, kunci bersama, penjaga counter) vs Karat: `scripts/difftest.sh --only read/ --only www/
  --milestone M4`: 287 skenario, **278 lulus**, 5 gagal bergerbang, 4 gagal di luar gerbang (M5), counter oracle tetap
  (73 entri). Bergerbang: `read/bench/points` dan `read/bench/points_limited` (`reset`, `TIDAK-DIJALANKAN` di luar
  jendela), `www/desk_boot` (`boot.telemetry_site_age` oracle 7 vs Karat 8: `bootinfo` oracle dari cache Redis 13 Des,
  sama dengan temuan S5), `read/getdoctype` dan `read/meta/getdoctype_all_2` (`user_settings` KT Simple Administrator
  oracle 142 karakter vs `{}`: **cemaran oracle hidup akibat run S7 pertama**, lihat Lingkungan). Di luar gerbang:
  `read/filter_shape/between_non_ascii` (S23), `read/fixture/v5_users` (G1), `read/perm/website_shared` langkah 2
  (S17), `write/www/login_footer_topbar` (U4a). Tidak ada yang berasal dari perubahan S7.
- Karat vs Karat `--self-check --self-check-target karat --only write/ --only desk/ --only auth/ --milestone M4` (reset
  dengan pristine pribadi): 267 skenario, **265 lulus**, 2 gagal, keduanya milestone M5 milik tahap lain
  (`write/guard/review_global_search_child`: global search S9; `write/harness/ddl_modify`: simpan Property Setter S16),
  termasuk `write/timeline/getdoc_seen` (S7) lulus.
- Sesudah DB pribadi dipulihkan (`karat-difftest reset-db`): `KARAT_TEST_SITES=... cargo test -p karat-doc -p karat-meta
  -p karat-auth -p karat-desk -p karat-http --no-fail-fast` tanpa kegagalan (termasuk `links::tests::nilai_link_lewat_get_values`,
  `core_controllers.rs`, `hook_order.rs`, `perm_two_appstate.rs`).

## Lingkungan

- **Insiden oracle hidup (S7, 14 Des ±08.01-08.12 WIB)**: run pertama bukti suite memakai `scripts/difftest.sh
  --milestone M4` tanpa `--only`, sehingga skenario `auth/` dan `desk/` (74 skenario, isolasi `shared`) ikut dijalankan
  terhadap oracle hidup sebelum run dihentikan di `read/rest_v2/routing` (sebelum `write/`). Ini melanggar M5-D21
  (`write/`, `desk/`, `auth/` tidak dijalankan terhadap oracle hidup). Akibat yang diperiksa: counter oracle tetap
  (`tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; DNR 0; Dashboard Settings 0; penjaga run "73 entri sama");
  enam dokumen KT Simple `e2e-difftest-*` (savedocs) dihapus lewat API oracle sebagai Administrator (Deleted Document
  `4i9o8p3jt6`..`4ibhns9paj` dan Comment `Deleted`-nya tertinggal); jejak lain yang tertinggal sampai pemulihan G1:
  Activity Log login/logout, Deleted Document dan Comment dari skenario hapus (`desk/realtime/delete_items_progress`
  dsb.), Version, satu sesi `user_limited` (penjaga: `Sessions` 3 -> 4) dan **satu sesi Administrator** dari login
  pembersihan (logout GET ditolak 403 `Not permitted`, cookie jar sudah terhapus), serta **cache Redis oracle
  `_user_settings` KT Simple Administrator** dari `desk/list_view` (`user_settings.save`), yang membuat
  `read/getdoctype` dan `read/meta/getdoctype_all_2` gagal terhadap oracle hidup sampai Redis oracle dipulihkan G1.
  Tindakan G1: pemulihan oracle (sudah direncanakan) membersihkan semuanya; agen lain yang menjalankan `read/` terhadap
  oracle hidup sebelum G1 akan melihat dua kegagalan `user_settings` itu.
- Pembersihan (14 Des ±08.30 WIB): proses Karat 19307 (serve pribadi dan serve `scripts/difftest.sh`) berhenti; `DROP
  DATABASE karat_m5s07` dan `karat_m5s07_pristine`, `DROP USER IF EXISTS 'karat_m5s07'@'%'`/`@'10.0.2.1'`;
  `rm -rf var/sites-karat_m5s07`; `flush_karat_redis karat_m5s07` (48 kunci) dan kunci uji berprefiks acak
  `karat_m5s07_t*` (sisa uji yang gagal di tengah) dihapus per kunci; worktree `target/wt-s07` (`git worktree remove`)
  dan `target/s07-copy` (2,5 GB, /home) dihapus; binary dan cookie jar di scratch dihapus. Tanpa OE, tanpa slot
  `res-lock.sh` (OE tidak dipakai: `scripts/oracle-sandbox.sh` belum ada saat kerja S7 dan swap 8,0/8,0 GB di atas
  ambang), tanpa container. Uji DB `perm_two_appstate.rs` meninggalkan satu user `s7two7c6aadb4@example.com` dari run
  yang gagal di tengah; dihapus sebelum DB di-drop (uji kini membersihkan sisa run gagal > 1 jam).
- Disk root 11 GB (> 8 GB) sepanjang tahap; target hanya di `/home`.
- **Penutupan 14 Des (09.47-±10.22 WIB)**: oracle hidup tidak disentuh (tidak ada request, kunci bersama, atau query
  ke DB oracle hidup); semua sisi oracle lewat OE `s07`. Versi pertama uji DB butir (2) macet ±10 menit di DB
  pribadi `karat_m5s07`: `LOCK TABLES` menunggu metadata lock bersama yang dipegang transaksi uji yang sudah membaca
  tabel itu (urutan: panggilan tanpa kunci dulu); proses uji milik sendiri dihentikan (`kill`), lalu urutan dibalik
  dan `lock_wait_timeout` 10 detik ditambahkan supaya kegagalan serupa tidak macet. Pembersihan: proses Karat 19307
  berhenti; OE `down --drop` (DB `karat_m5s07_oe` dan user-nya, `target/oe/s07`; container tidak tersisa, slot `oe`
  dilepas); `DROP DATABASE karat_m5s07` dan `karat_m5s07_pristine`, `DROP USER IF EXISTS 'karat_m5s07'@'%'`/
  `@'10.0.2.1'`; `rm -rf var/sites-karat_m5s07`; `flush_karat_redis karat_m5s07` (tanpa kunci tersisa di 6320);
  salinan biner di scratch dihapus; tanpa cookie jar (probe memakai token API). Scratch
  `/tmp/claude-1001/s/655688306844/scratchpad/m5-s07` tinggal log dan pesan commit (±1 MB). Container
  `romantic_pasteur` (S2) bukan milik S7, tidak disentuh.
