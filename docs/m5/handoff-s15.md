# Serah terima M5 tahap S15 (gelombang 2): Users I, Permission Manager, Custom DocPerm

S15 mengerjakan metode baca User, Role Permission Manager, controller Custom DocPerm, endpoint baca User Permission,
dan query `role_query`/`get_applicable_for_doctype_list` ([plan.md](plan.md) bagian 3.2 S15, M5-D11, M5-D12, U5 K5,
FR-DESK-9). Port 19315, DB `karat_m5s15`, OE 19715/19815/19915 (`karat_m5s15_oe`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; data `crates/karat-desk/data/common_timezones.txt` (433 zona, pytz 2025.2 di image `karat-oracle:v16.63.1`) dan generator `oracle/scripts/gen_common_timezones.py` | selesai | `b988c9e` |
| Metode baca User (`get_timezones`, `get_all_roles`, `get_current_user_roles`, `get_perm_info`, `get_module_profile`, `has_email_account`, `get_email_awaiting`, `frappe.apps.get_apps`; `karat-desk/src/user_admin/user_read.rs`) + skenario `read/user/user_methods` (22 langkah): self-check oracle hidup 22/22, oracle vs Karat 19315 22/22 (HEAD sebelum S15: 501 S-HTTP-02) | selesai | `92b41d4` |
| Permission Manager baca (`get_roles_and_doctypes`, `get_permissions`, `get_users_with_role`, `get_standard_permissions`; `karat-desk/src/user_admin/permission_manager.rs`) + `karat-perm/src/perm_list.rs` (`get_all_perms`, `get_linked_doctypes`, `get_doctypes_with_custom_docperms`, `get_users_with_role`) + skenario `read/perm_manager/{roles_and_doctypes,get_permissions,misc}` (4+14+11 langkah): self-check 29/29, oracle vs Karat 29/29 (`linked_doctypes` dan `get_users_with_role` `unordered`) | selesai | `92b41d4` |
| User Permission baca (`get_user_permission_list`, `check_applicable_doc_perm` di `misc/user_permission.rs`; `frappe.desk.form.linked_with.get_linked_doctypes` di `form/linked_with.rs`: `get_linked_fields`, `get_parent_doctypes`, `remove_excluded_doctypes`, `get_dynamic_linked_fields`, cache Redis `linked_doctypes`/`linked_doctypes_without_ignore_user_permissions_enabled`), query `role_query`/`get_applicable_for_doctype_list` di `search/queries.rs` (S-DESK-02 menyempit) + skenario `read/user_permission/{endpoints,search_applicable_for}` (18+10 langkah): self-check 28/28, oracle vs Karat 28/28 (urutan key `get_linked_doctypes` dan `check_applicable_doc_perm` dibandingkan ketat) | selesai | `97cd818` |
| Custom DocPerm `Ported` (`karat-doc/src/custom_docperm.rs`: `on_update` -> `clear_doctype_cache(parent)`, `perm_log_options` `for_doctype` DocType/`for_document` parent, `update_custom_docperm`, pin sidik jari manifest) + `karat-doc/src/perm_admin.rs` (`setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `remove_permission`, `reset_perms`, `clear_permissions_cache`, `validate_permissions_for_doctype` sempit + `validate_permissions` murni dengan 6 uji unit) + Permission Manager tulis (`add`, `update`, `remove`, `reset`); uji DB `setup_custom_perms_menyalin_kolom_db` dan `remove_aturan_terakhir_rollback_db` | selesai | `3d84124`, `503fb24` |
| Skenario `write/perm_manager/{add_update_remove,custom_docperm_set_value}` (`reset`) dan `desk/user/role_form_lists`: self-check OE dan OE vs Karat lulus (15 Des, bagian 3) | selesai | `261e5ae` |
| `read/user/getdoc_role_perm_docs` (10 langkah): self-check oracle hidup 10/10, oracle vs Karat 10/10 | selesai | `503fb24` |
| Kasus Custom DocPerm di `crates/karat-http/tests/perm_two_appstate.rs` (hunk `custom_docperm_permission_manager_lintas_proses`) | selesai | `503fb24` |
| `label.casefold()` persis CPython di `get_roles_and_doctypes`; rustfmt/clippy berkas S15 | selesai | `71cbdb9` |
| Custom DocPerm tanpa `parent` (15 Des, OE): `on_update` dengan `parent` None/"" = `frappe.clear_cache()` penuh (`karat_meta::cache::clear_site_cache`; dulu D-4 `STUB S-DOC-12`), `get_permissions(role=...)` memuat baris tanpa parent tanpa `linked_doctypes` (dulu D-4 tanpa baris registri); 4 langkah baru di `write/perm_manager/custom_docperm_set_value` (biner sebelum perubahan: langkah 9 501, langkah 10, 11 dan dbdiff beda) | selesai | `261e5ae` |
| Registri, deviasi, Upstream map, Notice (bagian di bawah); kolom Lokasi S-HTTP-02 += `linked_with.rs:exclude_from_linked_with` (`stub_registry` HEAD merah sejak `97cd818`, kini 13/13) | selesai | `261e5ae` |
| Cek akhir (bagian "Cek akhir") | selesai | (commit ini) |
| Pembersihan (bagian "Lingkungan") | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **Agen gerbang G2 (registri, M5-D22 a)**: terapkan bagian "Registri" ke `docs/stubs.md` (teks baris multi-tahap
   S-DOC-12 dan S-HTTP-02). Kolom Lokasi S-HTTP-02 sudah memuat `linked_with.rs:exclude_from_linked_with` (ditambah
   S15 supaya `stub_registry` HEAD hijau; bagian "Registri").
2. **ORCH (`interfaces.md` bagian 5)**: kalimat "Di HEAD pemanggil non-uji hanya definisi, jembatan internal
   (`repeat_doctype_cache`), dan lengan runner `after_commit.rs`" tidak lagi benar sejak `3d84124`:
   `karat_doc::custom_docperm::on_update` memanggil `karat_meta::cache::clear_doctype_cache(ctx, parent)` di jalur tulis
   (Permission Manager `add`/`update`/`remove`, `frappe.client.set_value`/REST Custom DocPerm), dan sejak `261e5ae`
   `karat_meta::cache::clear_site_cache` untuk Custom DocPerm tanpa `parent`. Kasus `perm_two_appstate.rs`
   `custom_docperm_permission_manager_lintas_proses` membuktikan proses B memakai aturan baru sesudah pesan
   invalidasi. Kewajiban C14 S16 (Custom Field/Property Setter/Customize Form, K-M5-24) tidak berubah.
3. **G2 (K-M5-27, konsolidasi tabel Unicode)**: `karat_desk::user_admin::permission_manager::CASEFOLD_SPECIAL`
   (±300 baris, titik kode yang `str.casefold()` CPython-nya beda dari `str.lower()`, dibangkitkan dari Python image
   oracle; sisanya `char::to_lowercase` Rust) adalah tabel Unicode ketiga di samping `karat-zxcvbn` (G1-fix) dan
   `karat_core::pystr`/`unicode_*` (S13). Versi Unicode Rust `to_lowercase` dan CPython 3.14 bisa berbeda untuk titik
   kode baru; label yang diurutkan di sini hanya nama Role/DocType/Module. Nilai dipindah ke `pystr` bila G2
   memutuskan konsolidasi (S15 tidak menyentuh path S13).
4. **Agen gerbang (Notice)**: bagian "Notice" (pytz, data turunan daftar nama zona).

## 1. Antarmuka nyata

Tidak ada signature [interfaces.md](interfaces.md) yang berubah; semua aditif.

| Antarmuka | Path:fungsi | Upstream |
| --- | --- | --- |
| `user_admin::register(&mut Registry)` (dipanggil `karat_desk::register`): `user_read::register` + `permission_manager::register` | `crates/karat-desk/src/user_admin/mod.rs` | `frappe/core/doctype/user/user.py`, `frappe/core/page/permission_manager/permission_manager.py` |
| `user_read::{common_timezones() -> Vec<&'static str>, all_roles(ctx) -> FrappeResult<Vec<String>>}`; method `frappe.core.doctype.user.user.{get_timezones,get_all_roles,get_current_user_roles,get_perm_info,has_email_account,get_email_awaiting,get_module_profile}`, `frappe.apps.get_apps` | `crates/karat-desk/src/user_admin/user_read.rs` | `user.py:get_timezones` 1075-1084, `get_all_roles` 1087-1108, `get_current_user_roles` 1111-1118, `get_perm_info` 1121-1126, `has_email_account` 1224-1226, `get_email_awaiting` 1229-1238, `get_module_profile` 1619-1623; `apps.py:get_apps` 36-73 |
| `permission_manager::{PM, NOT_ALLOWED_IN_PERMISSION_MANAGER, only_system_manager(ctx), casefold_key(&str) -> String, permissions_for(ctx, Option<&str>, Option<&str>) -> FrappeResult<Vec<Map>>}`; 8 method `…permission_manager.{get_roles_and_doctypes,get_permissions,get_users_with_role,get_standard_permissions,add,update,remove,reset}` | `crates/karat-desk/src/user_admin/permission_manager.rs` | `permission_manager.py` 29-201, `frappe.only_for`, `str.casefold` |
| `perm_list::{get_doctypes_with_custom_docperms, get_all_perms(ctx, role) -> Vec<Row>, get_linked_doctypes(ctx, dt) -> Vec<Option<String>>, get_users_with_role(ctx, role) -> Vec<String>, linked_doctypes_json}` | `crates/karat-perm/src/perm_list.rs` | `permissions.py:get_all_perms`, `get_linked_doctypes` 765-775, `get_doctypes_with_custom_docperms`; `utils/user.py:get_users_with_role` |
| `perm_admin::{setup_custom_perms(ctx, parent) -> FrappeResult<bool>, copy_perms(ctx, parent), add_permission(ctx, doctype, role: &Json, permlevel: &Json, ptype: Option<&str>) -> FrappeResult<Option<String>>, update_permission_property(ctx, doctype, role, permlevel, ptype: &str, value: &Json, validate: bool) -> FrappeResult<bool>, remove_permission(ctx, doctype, role, permlevel, if_owner: &Json), reset_perms(ctx, doctype), clear_permissions_cache(ctx, doctype), validate_permissions_for_doctype(ctx, doctype, for_remove, alert), validate_permissions(&DocTypeHeader, &mut [IndexMap<String, Value>], for_remove, alert, &ValidateEnv) -> Result<Validated, (String, Option<String>)>}`, `DocTypeHeader`, `ValidateEnv`, `Validated` (`role`/`permlevel` mentah `&Json` supaya filter dan pesan mengikuti tipe argumen Python) | `crates/karat-doc/src/perm_admin.rs` | `permissions.py:setup_custom_perms` 701-705, `add_permission` 708-745, `copy_perms` 748-753, `update_permission_property` 674-698, `reset_perms` 756-762; `core/doctype/doctype/doctype.py:validate_permissions_for_doctype` 1949-1958, `clear_permissions_cache` 1961-1967, `validate_permissions` 1970-2104 |
| `custom_docperm::{DOCTYPE, EVENTS, CustomDocPermController, register(&mut ControllerRegistry), update_custom_docperm(ctx, docperm, &Map)}` (registrasi di `controller.rs`) | `crates/karat-doc/src/custom_docperm.rs` | `core/doctype/custom_docperm/custom_docperm.py` (`on_update` 37-38, `get_permission_log_options` 40-41, `update_custom_docperm` 44-47); `cache_manager.py:clear_cache` 297-339 |
| method `frappe.core.doctype.user_permission.user_permission.{get_user_permission_list,check_applicable_doc_perm}` | `crates/karat-desk/src/misc/user_permission.rs` | `user_permission.py:get_user_permission_list`, `check_applicable_doc_perm` |
| `linked_with::get_linked_doctypes_map(ctx, doctype, without) -> FrappeResult<Map>`; method `frappe.desk.form.linked_with.get_linked_doctypes` | `crates/karat-desk/src/form/linked_with.rs` | `desk/form/linked_with.py:get_linked_doctypes`, `_get_linked_doctypes`, `get_linked_fields`, `get_parent_doctypes`, `get_dynamic_linked_fields`, `remove_excluded_doctypes`; `cache_manager.py:doctype_cache_keys` |
| `QUERIES` += `get_applicable_for_doctype_list`, `role_query`; `py_slice_bounds(len, start, stop) -> (usize, usize)` (irisan Python `[start:stop]`) | `crates/karat-desk/src/search/queries.rs` | `user_permission.py:get_applicable_for_doctype_list`, `core/doctype/role/role.py:role_query` |

Pemakaian untuk tahap berikutnya:

- **S17 (User)**: `user_read::all_roles` = `get_all_roles` (dipakai RoleEditor dan form User);
  `perm_list::get_all_perms` dipakai `get_perm_info` (tanpa cek izin, U5 K5 ditiru).
- **S18 (User Permission tulis)**: endpoint baca sudah ada di `misc/user_permission.rs` (hunk S15); hunk tulis S18 di
  berkas yang sama. `linked_with::get_linked_doctypes_map` menyimpan bagian statis di hash Redis `linked_doctypes`
  (dibuang `clear_doctype_cache(doctype)`) dan `linked_doctypes_without_ignore_user_permissions_enabled` (dibuang
  `frappe.clear_cache()` penuh / `clear_linked_doctype_cache`); S18 yang menulis User Permission tidak perlu
  membuangnya.
- **S16 (Customize Form)**: Custom Field ber-`fieldtype` Link mengubah hasil `get_linked_doctypes`; upstream membuang
  hash `linked_doctypes` lewat `clear_doctype_cache(dt)` (sudah lewat `karat_meta::cache::clear_doctype_cache`).

## 2. Cara uji

DB pribadi `karat_m5s15` dari snapshot v5 (`FORCE=1 KARAT_DB=karat_m5s15 KARAT_SITES_DIR=var/sites-karat_m5s15
scripts/karat-env.sh`), lalu:

```text
cargo test -p karat-desk --lib user_admin                 # common_timezones_jumlah_dan_sha256, casefold, klausa domain
cargo test -p karat-desk --lib form::linked_with           # kunci/kesamaan Python, operator in, dedup
cargo test -p karat-desk --lib search::queries             # irisan Python J13, filter list -> dict
cargo test -p karat-perm --lib perm_list
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s15 cargo test -p karat-doc --lib -- custom_docperm perm_admin
    # 10 uji: validate_permissions (6), clear_cache_parent_kosong_berarti_penuh, sidik jari manifest,
    # DB setup_custom_perms_menyalin_kolom_db dan remove_aturan_terakhir_rollback_db
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s15 cargo test -p karat-http --test perm_two_appstate -- --nocapture
    # custom_docperm_permission_manager_lintas_proses: latensi add/update/remove dicetak (informatif)
```

Skenario baca (oracle hidup, kunci bersama otomatis di runner; `--only-exact` wajib, M5-D21):

```text
KARAT_DB_MAX_CONNECTIONS=4 karat serve --bind 127.0.0.1:19315 --sites var/sites-karat_m5s15
DIFFTEST_KARAT_URL=http://127.0.0.1:19315 DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s15 \
DIFFTEST_KARAT_SITES=var/sites-karat_m5s15 karat-difftest --only-exact read/user/user_methods ...
```

Skenario `reset` dan `desk/` (OE, prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"):

```text
export SANDBOX_STAGE=s15 SANDBOX_DB=karat_m5s15_oe SANDBOX_HTTP_PORT=19715 SANDBOX_REDIS_PORT=19815 \
  SANDBOX_SOCKETIO_PORT=19915
scripts/oracle-sandbox.sh serve > oe.env; eval "$(grep '^export ' oe.env)"; scripts/oracle-sandbox.sh worker
bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m5s15_pristine'
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s15_pristine \
DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
DIFFTEST_KARAT_SITES=var/sites-karat_m5s15 karat-difftest --self-check \
  --only-exact write/perm_manager/add_update_remove --only-exact write/perm_manager/custom_docperm_set_value \
  --only-exact desk/user/role_form_lists
# OE vs Karat: tambah DIFFTEST_KARAT_URL dan DIFFTEST_KARAT_DB, tanpa --self-check
scripts/oracle-sandbox.sh down --drop
```

`desk/user/role_form_lists` (shared) membaca Custom DocPerm seed `t6jo83rihn`, yang diubah langkah 5
`write/perm_manager/custom_docperm_set_value` (`export` 1). Self-check reset meninggalkan DB OE dalam keadaan sisi B;
run OE vs Karat berikutnya atas DB Karat yang baru dipulihkan memberi beda palsu `body.message[0].export`
(15 Des: oracle=1 karat=0). Pulihkan kedua DB (`karat-difftest reset-db --target <db> --pristine
karat_m5s15_pristine`) dan buang cache OE (kunci selain `rq:*` di Redis 198NN) serta `flush_karat_redis` sebelum run
`desk/`/`read/` sesudah run `reset`. Dalam satu run OE vs Karat kedua sisi menerima tulisan yang sama, jadi tidak ada
beda.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `read/user/user_methods` (22 langkah) | shared, baca saja | self-check oracle hidup 22/22, oracle vs Karat 22/22 (`92b41d4`); HEAD sebelum S15: 501 S-HTTP-02 |
| `read/perm_manager/roles_and_doctypes` (4) | shared | self-check dan oracle vs Karat 4/4 |
| `read/perm_manager/get_permissions` (14) | shared | self-check dan oracle vs Karat 14/14 (`linked_doctypes` `unordered`) |
| `read/perm_manager/misc` (11) | shared | self-check dan oracle vs Karat 11/11 (`get_users_with_role` `unordered`) |
| `read/user_permission/endpoints` (18) | shared | self-check dan oracle vs Karat 18/18 (`97cd818`) |
| `read/user_permission/search_applicable_for` (10) | shared | self-check dan oracle vs Karat 10/10 |
| `read/user/getdoc_role_perm_docs` (10) | shared | self-check dan oracle vs Karat 10/10 (`503fb24`) |
| `desk/user/role_form_lists` (11) | shared, baca saja; `desk/` = oracle hidup hanya di jendela (M5-D21) | 15 Des: self-check OE 11/11, OE vs Karat 11/11 (lihat catatan keadaan DB di bagian 2) |
| `write/perm_manager/add_update_remove` (21 + dbdiff) | **reset** | 15 Des: self-check OE 22/22 (25,6 dtk), OE vs Karat 22/22 (11,2 dtk); HEAD sebelum S15: 501 S-HTTP-02 |
| `write/perm_manager/custom_docperm_set_value` (12 + dbdiff) | **reset** | 15 Des: self-check OE 13/13, OE vs Karat 13/13 (4,5 dtk); biner sebelum `261e5ae`: langkah 9 501 (D-4 Custom DocPerm tanpa parent), 10, 11, dbdiff beda; HEAD sebelum S15: 501 S-DOC-12 |

Run akhir OE vs Karat 15 Des ±08.33 WIB (biner worktree HEAD + perubahan `261e5ae`): 3 skenario, 46 PASS, 0 FAIL,
0 DEV.

Daftar untuk jendela G2 (oracle hidup vs Karat, sesudah pemulihan): `write/perm_manager/add_update_remove`,
`write/perm_manager/custom_docperm_set_value` (`reset`), `desk/user/role_form_lists` (pagar cakupan `desk/`).
`custom_docperm_set_value` langkah 9-10 memanggil `frappe.clear_cache()` penuh di oracle hidup (semua kunci
`redis-cache` situs oracle kecuali persisten, termasuk cache sesi; sesi tetap hidup dari `tabSessions`): aman di
jendela berpemulihan, tidak di luar jendela (dicegah pagar `write/`).

## Registri

Baris multi-tahap (agen gerbang menerapkan, M5-D22 a); tidak ada baris milik S15 sendiri selain S-DESK-02 (sudah
diubah langsung di `97cd818`: `role_query` dan `get_applicable_for_doctype_list` di-port, sisa D-4 tetap).

- **S-DOC-12**: teks: controller Custom DocPerm `Ported` (`crates/karat-doc/src/custom_docperm.rs`: `on_update`
  `frappe.clear_cache(doctype=parent)`, `parent` None/"" = `frappe.clear_cache()` penuh; `get_permission_log_options`;
  `update_custom_docperm`), keluar dari daftar controller `Unported` bila disebut. Tidak ada lokasi baru: komentar
  `STUB S-DOC-12` di `custom_docperm.rs` dihapus `261e5ae` (jalur itu di-port). `validate_permissions_for_doctype`
  sempit (`perm_admin.rs`) memakai header `tabDocType` + baris `tabDocPerm` tanpa memuat dokumen DocType, jadi tidak
  menjawab D-4 controller DocType.
- **S-HTTP-02**: (a) keluar dari jalur method tak terdaftar: `frappe.core.doctype.user.user.{get_timezones,
  get_all_roles, get_current_user_roles, get_perm_info, has_email_account, get_email_awaiting, get_module_profile}`,
  `frappe.apps.get_apps`, delapan method `frappe.core.page.permission_manager.permission_manager.*`,
  `frappe.core.doctype.user_permission.user_permission.{get_user_permission_list, check_applicable_doc_perm}`,
  `frappe.desk.form.linked_with.get_linked_doctypes` (bila disebut); (b) lokasi
  `crates/karat-desk/src/form/linked_with.rs:exclude_from_linked_with` (komentar `STUB S-HTTP-02` sejak `97cd818`;
  **kolom Lokasi sudah ditambah S15 di `261e5ae`**, lihat catatan di bawah):
  atribut modul `exclude_from_linked_with` (`getattr(load_doctype_module(dt), "exclude_from_linked_with", False)`)
  dibaca heuristik dari source app; nilai selain literal `True`/`False`/`1`/`0`/`None` (ekspresi Python) dijawab D-4.
  Frappe dan `karat_fixtures` hanya memakai `exclude_from_linked_with = True` (File, DocShare, Communication, ToDo).
  Masuk teks "struktur modul Python dibaca heuristik" yang sudah ada; jangkar tetap.

Catatan penyimpangan aturan M5-D19 b: komentar `STUB S-HTTP-02` di `linked_with.rs` (commit `97cd818`) tanpa lokasi
di registri membuat `registri_dan_kode_sinkron_dua_arah` (`stub_registry`) gagal di HEAD sejak `97cd818` ("S-HTTP-02:
crates/karat-desk/src/form/linked_with.rs memuat `STUB S-HTTP-02` tetapi tidak di kolom Lokasi"). Supaya HEAD hijau
sebelum G2, S15 menambah satu entri ke kolom **Lokasi** baris S-HTTP-02 lewat `--patch` (hunk satu baris, tanpa
mengubah kolom teks, kelas, atau jangkar); teks (a)/(b) di atas tetap diterapkan agen gerbang. Preseden: baris
S-DESK-02 (juga daftar multi-tahap `owners.tsv`) disunting langsung S15 di `97cd818`. ORCH boleh memindahkan atau
menulis ulang entri itu.

Pemeriksaan: `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13/13 lulus dengan registri `261e5ae`
(bagian "Cek akhir").

## Deviasi

Tidak ada DEV baru dan tidak ada baris DEV milik S15 (plan bagian 6). Bug upstream yang terlihat ditiru, bukan
deviasi: J9 (`validate_permissions_for_doctype` memvalidasi DocPerm standar, bukan Custom DocPerm yang baru diubah),
J10 (larangan Report + If Owner dibandingkan string, `if_owner` JSON angka lolos), J11 (hapus aturan terakhir 417
"There must be atleast one permission rule." lalu rollback), J13 (`get_applicable_for_doctype_list`
`[start:page_len]`), U5 K5 (`get_perm_info`/`get_all_roles` tanpa cek izin; kandidat GHSA milik ORCH, luar repo).

## Notice

- **pytz** 2025.2 (MIT, `pytz-2025.2.dist-info/LICENSE.txt` di image `karat-oracle:v16.63.1`; "Copyright (c)
  2003-2019 Stuart Bishop", alamat email di baris copyright asli tidak disalin ke repo, K-M5-2). Karat tidak membawa
  kode pytz; yang disalin hanya daftar nama `pytz.common_timezones` (433 nama zona, berasal dari basis data zona IANA
  yang berdomain publik) ke `crates/karat-desk/data/common_timezones.txt`. Usulan untuk agen gerbang: entri pendek di
  `THIRD_PARTY_NOTICES.md` (nama paket, versi, lisensi MIT, teks lisensi dari berkas di image) bila data turunan
  daftar nama dinilai perlu atribusi.
- Tabel `CASEFOLD_SPECIAL` (`permission_manager.rs`) dibangkitkan dari `str.casefold()`/`str.lower()` CPython di
  image oracle (data Unicode turunan, sama jenisnya dengan tabel Unicode S13 dan G1-fix); atribusi data Unicode
  diputuskan agen gerbang bersama tabel itu (K-M5-27). Tidak ada kode pihak ketiga.
- Selebihnya port dari frappe (MIT, sudah di `THIRD_PARTY_NOTICES.md`); tidak ada dependency baru.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/core/doctype/user/user.py:get_timezones`, `_get_timezones` (`pytz.common_timezones`) | `karat_desk::user_admin::user_read::{get_timezones, common_timezones}` + `crates/karat-desk/data/common_timezones.txt` (generator `oracle/scripts/gen_common_timezones.py`) |
| `user.py:get_all_roles`, `get_current_user_roles`, `get_perm_info`, `has_email_account`, `get_email_awaiting`, `get_module_profile` | `karat_desk::user_admin::user_read` |
| `frappe/apps.py:get_apps` | method `frappe.apps.get_apps` di `karat_desk::user_admin::user_read` -> `karat_auth::apps::get_apps` |
| `frappe/core/page/permission_manager/permission_manager.py` (8 method) | `karat_desk::user_admin::permission_manager` |
| `frappe/permissions.py:get_all_perms`, `get_linked_doctypes`, `get_doctypes_with_custom_docperms`; `frappe/utils/user.py:get_users_with_role` | `karat_perm::perm_list` |
| `frappe/permissions.py:setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `reset_perms` | `karat_doc::perm_admin` |
| `frappe/core/doctype/doctype/doctype.py:validate_permissions_for_doctype` (sempit), `clear_permissions_cache`, `validate_permissions` | `karat_doc::perm_admin::{validate_permissions_for_doctype, clear_permissions_cache, validate_permissions}` |
| `frappe/core/doctype/custom_docperm/custom_docperm.py:CustomDocPerm.on_update`, `get_permission_log_options`, `update_custom_docperm` | `karat_doc::custom_docperm` |
| `frappe/cache_manager.py:clear_cache` (tanpa doctype/user) | `karat_meta::cache::clear_site_cache` (dipanggil `custom_docperm::on_update`) |
| `frappe/core/doctype/user_permission/user_permission.py:get_user_permission_list`, `check_applicable_doc_perm` | `karat_desk::misc::user_permission` |
| `frappe/desk/form/linked_with.py:get_linked_doctypes`, `_get_linked_doctypes`, `get_linked_fields`, `get_parent_doctypes`, `get_dynamic_linked_fields`, `remove_excluded_doctypes` | `karat_desk::form::linked_with::{get_linked_doctypes_map, …}` |
| `frappe/core/doctype/user_permission/user_permission.py:get_applicable_for_doctype_list`; `frappe/core/doctype/role/role.py:role_query` | `karat_desk::search::queries::{get_applicable_for_doctype_list, role_query}` (registri `QUERIES`) |

## Beda kecil yang perlu diketahui gerbang

- `casefold_key`: titik kode di luar `CASEFOLD_SPECIAL` memakai `char::to_lowercase` Rust; untuk titik kode yang
  ditambah Unicode sesudah versi data salah satu pihak, urutan label bisa beda (nama Role/DocType/Module saja).
- `linked_with` membaca `exclude_from_linked_with` dari source app (D-3), bukan impor modul; modul yang tidak ada
  dilewati seperti `ImportError` upstream.
- `get_permissions` baris tanpa `parent`: upstream `frappe.get_meta(None)` melempar `DoesNotExistError` "DocType None
  not found" lalu `clear_last_message()`; Karat tidak membuat pesan itu sama sekali (hasil akhir `message_log` sama).

## Ukuran dibanding plan bagian 8

`python3 -I scripts/report/loc.py stages 02b67c7..HEAD` (15 Des ±08.30 WIB, sebelum `261e5ae`): S15 6 commit,
produksi +2.493/-43 (termasuk tabel `CASEFOLD_SPECIAL` ±300 baris; data `common_timezones.txt` 433 baris tidak
dihitung), uji-src +409/-9 (uji di `tests/` dan skenario tidak dihitung; `perm_two_appstate.rs` +258). Plan:
produksi 1.600–2.000 (+ data ±600), uji 900–1.100, skenario ±10. Realisasi produksi 1,25× batas atas (di bawah ambang
3×), 10 skenario (133 langkah).

## Cek akhir

Worktree build bersih `target/wt-s15` (HEAD utama + perubahan `261e5ae`, target `target/wt-s15-target`), 15 Des
2026 ±08.40-09.10 WIB, host bersama (informatif):

- `cargo fmt --check`: berkas S15 bersih; gagal hanya untuk berkas S9 yang sudah di-commit
  (`karat-doc/src/global_search.rs`, `system_settings.rs`, `website_settings.rs`, `tests/d4_paths.rs`), tidak disentuh.
- `cargo clippy --workspace --all-targets -- -D warnings`: gagal di HEAD hanya karena
  `karat-doc/src/system_settings.rs:169` (S9, `clippy::unnecessary_first_then_check`); dengan baris itu ditambal
  lokal di worktree (tidak di-commit) seluruh workspace lulus.
- `cargo test --workspace --no-fail-fast` (tanpa `KARAT_TEST_SITES`): 1.671 lulus, 0 gagal, 3 diabaikan.
- `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry`: 13/13 (sebelum `261e5ae`:
  `registri_dan_kode_sinkron_dua_arah` gagal, bagian "Registri").
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- Uji DB (`KARAT_TEST_SITES=var/sites-karat_m5s15`): `karat-doc --lib -- custom_docperm perm_admin` 10/10;
  `karat-http --test perm_two_appstate` 2/2 (latensi Custom DocPerm A -> B: add 54 ms, update read 0 29 ms, update read
  1 40 ms, remove 20 ms; meta 57 ms).
- Difftest biner HEAD `261e5ae`: oracle hidup vs Karat 19315 tujuh skenario `read/` S15 89 PASS 0 FAIL (501 Karat 0,
  5xx khusus Karat 0, 5xx tiruan oracle 2: `get_perm_info`/`get_users_with_role` tanpa `role`); OE vs Karat tiga
  skenario `reset`/`desk/` 46 PASS 0 FAIL (biner sebelum refaktor helper `clear_cache_doctype`, perilaku sama).

## Lingkungan

- 14 Des ±21.33-21.45 WIB: self-check OE gagal mendapat slot `oe` dalam 2.700 detik (dua slot dipegang OE S09 dan
  S14); run terpotong batas pemakaian ±21.50.
- 15 Des (lanjutan): worktree build `target/wt-s15` (HEAD utama + path S15, `sync.sh` di scratch) dengan target
  `target/wt-s15-target` (6,3 GB) dipakai ulang; biner disalin ke scratch. OE `karat-m5-s15-oe-*` (slot `oe` lewat
  `serve`, worker RQ, penjaga detak), DB `karat_m5s15_oe`, pristine `karat_m5s15_pristine` (cocok
  `fixtures/pristine-v5.sums`). Disk 15 Des 08.20: `/` 8,6 GB bebas, `/home` 39 GB bebas.
- Riset OE 15 Des ±08.28: `POST /api/resource/Custom DocPerm {"role": "KT Custom Role", "read": 1}` (tanpa parent)
  200 di oracle, Permission Log `for_document` = nama aturan, `reference` NULL; `get_permissions(role=...)` memuat
  baris itu tanpa `linked_doctypes`/`is_submittable`/`in_create`. Dokumen riset ada di DB OE saja (dibuang `down
  --drop`).
- Temuan lingkungan: `cargo fmt --check` di HEAD `d7b0612` gagal untuk berkas S9 (`karat-doc/src/global_search.rs`,
  `system_settings.rs`, `website_settings.rs`, `tests/d4_paths.rs`) dan `karat-doc/src/perm_admin.rs` (S15, satu
  baris; diperbaiki `261e5ae`); clippy gagal di `system_settings.rs:169` (S9). Berkas S9 tidak disentuh.
- Slot `oe` 15 Des: didapat langsung (08.23); kedua slot sesudah `down` dipegang OE S09 dan S14.
- **Pembersihan 15 Des ±09.15 WIB**: Karat 19315 dimatikan; penjaga detak dihentikan; `oracle-sandbox.sh down --drop`
  (container `karat-m5-s15-oe-*` berhenti, DB `karat_m5s15_oe` dan user-nya dihapus, slot `oe` dilepas); `DROP
  DATABASE` `karat_m5s15` dan `karat_m5s15_pristine`, `DROP USER` `karat_m5s15@'%'` (dan `@'10.0.2.1'` bila ada);
  `rm -rf var/sites-karat_m5s15`; `flush_karat_redis karat_m5s15`; worktree `target/wt-s15` dihapus (`git worktree
  remove`) dan `target/wt-s15-target` dihapus (`/home` 42 GB bebas); biner salinan di scratch dihapus. Tidak ada
  dokumen `e2e-`/`research-m5-` di oracle hidup (riset hanya di OE); sesi login curl hanya di OE (ikut terhapus).
