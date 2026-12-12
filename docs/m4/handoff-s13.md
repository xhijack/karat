# Serah terima S13: Form dan docinfo (gelombang 2)

Tahap S13 (docs/m4/plan.md bagian 3.2, M4-D11; FR-DESK-3, acceptance 1 dan 2 bagian docinfo; R8). Port 18313, DB
`karat_m4s13`.

## Progres

Sudah (commit, semuanya lewat `scripts/commit-own.sh -s S13`):

| Commit | Isi |
| --- | --- |
| `955b8ee` | Hook izin Comment `karat_perm::hooks::comment` (`comment.py:has_permission`, `get_permission_query_conditions`), baris registrasi `SUBMODULES` |
| `0e4f059` | `frappe.desk.form.load.get_docinfo` whitelisted, `add_comments`/`get_document_comments` tipe non-`Comment`, `update_user_info` dengan semua list log, S-DOC-10 dipecah, skenario `desk/docinfo_{shared,user_perm,attachment}` |
| `7860202` | `frappe.desk.form.load.get_user_info_for_viewers` (`form/viewers.rs`), skenario `desk/viewers_info` |
| `cd8dbe2` | Kerangka dokumen ini |
| `9d9118a` | Skenario `desk/attach_sidebar` (urutan sidebar lampiran Desk) |
| `7c0681c` | Uji DB rantai hook Comment (`hooks/comment.rs`) |
| `6afb2b3` | Uji DB `add_comments` per tipe Comment (`form/docinfo.rs`) |

Belum, dengan alasan:

- **`active_sessions` / form User "My Settings" (G5) tidak di-port**; dicatat sebagai batas yang diketahui untuk Gate 2
  sesuai cabang fallback M4-D11 ("bila lebih, dicatat sebagai batas diketahui di Gate 2 dan spec tidak membukanya").
  Rinciannya di bagian "Batas yang diketahui". S-DOC-16 tidak diubah.
- **Tiga langkah `desk/docinfo_attachment`** (`getdoc` KT Attach `kt4-attach-1`, KT Restricted `kt4-restricted-1`,
  KT Attach `kt4-attach-2`) masih 501 di Karat: `S-DOC-12` "getdoc KT Attach (onload controller Python)". Penyebabnya
  di luar path S13 (permintaan P1 di bawah). Isi docinfo dokumen yang sama lulus lewat `get_docinfo` (langkah 5-8).
- **`desk/attach_sidebar`** lulus self-check oracle, tetapi gagal terhadap Karat sampai S10 mendaftarkan
  `upload_file`, `frappe.desk.form.utils.remove_attach`, `frappe.core.api.file.get_max_file_size`, dan
  `google_settings.get_file_picker_settings` (S-HTTP-02).

## Antarmuka nyata

```rust
// crates/karat-desk/src/form/docinfo.rs
pub async fn get_docinfo(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<Json>;      // [interfaces 7]
pub async fn add_comments(ctx: &mut Ctx, doc: &Document, docinfo: &mut Map<String, Json>)
    -> FrappeResult<()>;                                                                          // [interfaces 7]
/// `comment.py:get_document_comments(dt, dn, fields)` untuk session user (probe per comment_type).
pub async fn get_document_comments(ctx: &mut Ctx, reference_doctype: &str, reference_name: &str)
    -> FrappeResult<Vec<karat_db::Row>>;
pub fn log_key(comment_type: &str) -> Option<&'static str>;   // `match c.comment_type` add_comments
pub fn register(reg: &mut Registry);                          // frappe.desk.form.load.get_docinfo

// crates/karat-desk/src/form/viewers.rs
pub async fn get_user_info_for_viewers(ctx: &mut Ctx, users: &Json) -> FrappeResult<Map<String, Json>>;
pub fn register(reg: &mut Registry);                          // frappe.desk.form.load.get_user_info_for_viewers

// crates/karat-perm/src/hooks/comment.rs (submodul `comment` di SUBMODULES)
pub const MAX_COMMENT_CHAIN_DEPTH: usize = 10;
pub async fn comment_allows(ctx: &mut Ctx, doc: &Document, ptype: &str, user: &str) -> FrappeResult<bool>;
pub fn comment_condition(readable: &[String]) -> PermCond;
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook>;
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook>;
```

- `get_user_info_for_viewers` memakai `reportview.rs:add_user_info` (pub(crate) dari S8 W4, `100a1fd`) untuk elemen
  str; elemen list/dict (string JSON) memakai satu `run_list("User", name in missing)` sendiri.
- `frappe.desk.form.load.getdoc` (`form/load.rs`) tidak diubah: ia sudah memanggil `get_docinfo`, yang kini menjawab
  dokumen ber-Comment tipe non-`Comment`.
- Hook Comment PQC memakai `karat_perm::hooks::desk::doctypes_with_read` (versi tanpa `request_cache`, seperti
  `comment.py` memanggil `get_doctypes_with_read`).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=karat_m4s13 KARAT_SITES_DIR=var/sites-karat_m4s13 scripts/karat-env.sh      # DB pribadi dari snapshot v4
cargo test -p karat-desk --lib form::                     # unit (tanpa DB: validasi tipe, log_key, iterasi Python)
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s13 cargo test -p karat-desk --lib form::      # + uji DB add_comments
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s13 cargo test -p karat-perm                   # + rantai Comment, perm_db
# difftest tanpa pemulihan oracle (kunci bersama dan penjaga counter: scripts/difftest.sh)
DIFFTEST_RESTORE=karat DIFFTEST_PORT=18313 DIFFTEST_DB=karat_m4s13 DIFFTEST_SITES_DIR=var/sites-karat_m4s13 \
  KARAT_DB_MAX_CONNECTIONS=4 scripts/difftest.sh --only desk/docinfo_ --only desk/viewers_info --only desk/attach_sidebar
scripts/difftest.sh --self-check --only desk/docinfo_ --only desk/viewers_info --only desk/attach_sidebar
```

`perm_db` (golden oracle v4) kini tanpa baris "D-4 (S-PERM-01)" untuk kedua hook Comment (dicek `--nocapture`).

## Skenario

Semua `isolation: shared`, `milestone: M4`; tidak ada skenario `isolation: reset` dari S13 untuk jendela G2.

| Skenario | Self-check oracle hidup | Oracle vs Karat S13 |
| --- | --- | --- |
| `desk/docinfo_shared` (user_limited token: Shared `kto-admin-4`, `ktt-shared-1`, `kt4-validate-1`, share everyone `kto-admin-2`; `get_docinfo` QUERY/GET/POST, `doc` kosong) | lulus | lulus |
| `desk/docinfo_user_perm` (user_perm token: User Permission, 403/404, DocType None, validasi tipe 417) | lulus | lulus |
| `desk/docinfo_attachment` (Attachment KT Types/KT Attach/KT Restricted, Assigned KT Simple; Administrator dan user_limited) | lulus | 9/12; langkah 2, 3, 10 501 (P1) |
| `desk/viewers_info` (13 langkah: urutan masukan, duplikat, null, list bersarang, dict, string per karakter, 417, Guest) | lulus | lulus |
| `desk/attach_sidebar` (user_limited token, KT Simple `e2e-${uniq}-attach`: picker, max size, `upload_file`, `get_docinfo`, `remove_attach`, `get_docinfo`, hapus) | lulus (2 run berturut; 1 run sebelumnya gagal karena temuan H2) | 2/8, menunggu S10 |

Regresi: `read/` (228 skenario) terhadap Karat S13 tanpa pemulihan oracle: 12 gagal, semuanya di luar S13 (drift data
oracle hidup: `user_settings` Administrator KT Simple, KT Public/KT Types `e2e-*` agen lain; skenario M4/M5 tahap lain:
`read/search/*`, `read/reportview/*`, `read/fields/edge_keywords_irregular`, `read/filter_shape/between_non_ascii`), dan
dua langkah M5 `read/perm/if_owner_shared#3` serta `read/perm/website_shared#2` yang menunggu form User (G5, di bawah).
`desk/form_new` dan `desk/list_view` gagal hanya karena drift yang sama. Skenario `desk/savedocs*` tidak dijalankan ke
oracle hidup (menulis KT Simple tanpa menghapus).

## Permintaan ke ORCH dan tahap lain

- **P1 (ORCH; `crates/karat-doc/src/controller.rs:ControllerRegistry::status`, milik hunk S5b/S6b/S10)**: aturan `Plain`
  bawaan hanya mengenal modul `Karat Fixtures`, jadi ke-21 DocType fixture v4 (modul `Karat Fixtures V4`, semua kelas
  `pass`, `oracle/apps/karat_fixtures/karat_fixtures/karat_fixtures_v4/doctype/*/*.py`) berstatus `Unported` dan
  `getdoc`-nya 501 S-DOC-12. Usulan: tambahkan `|| meta.module() == Some("Karat Fixtures V4")` beserta uji. Dampak di
  luar S13: semua `getdoc`/`savedocs` KT Attach, KT Sub Hash, KT Link V4, dan lainnya (E2E `desk-attach` field Attach,
  submit/cancel `KT Sub Hash`).
- **P2 (gerbang; `crates/karat-perm/tests/perm_db.rs:STUB_HOOKS`)**: dua entri hook Comment kini mati. Bila dibiarkan,
  regresi hook Comment ke D-4 lolos diam-diam. Hapus konstanta (atau kosongkan) dan cabang toleransinya.
- **P3 (G1-fix, harness normalizer)**: nama File `generate_hash(length=10)` berbentuk hex `[0-9a-f]`; nama yang
  seluruhnya angka (peluang ±0,9 % per nama, mis. `6411820350`) tidak dimasker `<Hn>` di body, sehingga penomoran
  `<Hn>` sisi lain bergeser dan langkah gagal (teramati sekali di self-check `desk/attach_sidebar` langkah 4, 5, 7).
- **P4 (ORCH, `crates/karat-core/src/json.rs:orjson_error`)**: `frappe.parse_json("not json")` oracle
  `orjson.JSONDecodeError: invalid literal: line 1 column 1 (char 0)`, Karat `unexpected character: line 1 column 2
  (char 1)` (literal tak dikenal yang diawali huruf `n`/`t`/`f`). Hanya terlihat di jalur 500; tidak ada skenario.

## Batas yang diketahui (Gate 2)

Form User "My Settings" (G5) tetap 501 untuk semua user. Port sempit yang membuatnya bisa dibuka butuh lebih dari
`active_sessions` saja, dan sebagian di path tahap lain:

1. `karat-doc/src/load.rs` (tanpa pemilik): `load_children_from_db` melewati child DocType virtual (sekarang D-4
   S-DOC-12 "child table virtual User.active_sessions" sebelum cek izin, sehingga `read/perm/if_owner_shared#3`
   menjawab 501, oracle 403).
2. `user.py:User.active_sessions` (`cached_property`, `tabSessions` milik session user, `hash_sid`, masker `id`) dibungkus
   `_update_computed_ct_prop` menjadi baris `User Session Display` (`_init_child`: `parent`, `parentfield`,
   `parenttype`, `idx`, `docstatus` 0) yang ikut `as_dict` (`serialize.rs:as_dict_with`, hunk S-DOC-16) dan juga REST
   GET `/api/resource/User/<diri sendiri>` (oracle memuat baris sesi; Karat 501).
3. `User.onload` (`set_onload("all_modules", get_blockable_module_names(...))` bila `has_permlevel_access_to(
   "block_modules", "write")`) lewat controller `Internal(Load)` yang harus didaftarkan di
   `ControllerRegistry::builtin` (milik hunk S5b/S6b/S10), plus dispatch `Event::Onload` di `getdoc`.
4. Panggilan form `user.js`: `frappe.core.doctype.user.user.get_timezones` (`sorted(pytz.common_timezones)`, data
   bergantung versi tzdata oracle) dan method `frappe.apps.get_apps` (port internal `karat_auth::apps` ada, belum
   didaftarkan sebagai method).
5. Nilai baris sesi bergantung sesi hidup tiap sisi (sid, IP, waktu), jadi difftest hanya bisa membandingkan bentuk.

Perkiraan ±350-450 baris produksi lintas 4-5 pemilik, di atas batas 300 baris M4-D11. E2E tidak membuka form itu.

## Registri

Baris milik S13 sudah di-commit: **S-DOC-10** dipecah (`0e4f059`): Comment tipe non-`Comment` dan `get_docinfo`
whitelisted nyata; sisa D-4 (Comment tipe `Comment`/markdown, Communication, `additional_timeline_content`, judul link
Single, `track_views`/`track_seen`) berjangkar M5 `SPEC.md:355`. S-DOC-16 tidak berubah (active_sessions tidak
di-port).

Baris milik banyak tahap, untuk diterapkan gerbang G2 (M4-D22):

- **S-PERM-01**: kolom Perilaku, kalimat "Di-port": tambahkan "Comment (`comment.py:has_permission` dan
  `get_permission_query_conditions`, rantai `MAX_COMMENT_CHAIN_DEPTH`; `karat_perm::hooks::comment`, M4 S13)"; hapus
  "Comment (`get_doctypes_with_read`)" dari daftar "Belum". Kolom Guard: ganti "`perm_db.rs` hanya membolehkan D-4
  untuk hook Comment" menjadi "`perm_db.rs` tanpa toleransi D-4" (setelah P2). Kolom "Dihapus di": bagian Comment M4
  selesai.
- **S-HTTP-02**: `frappe.desk.form.load.get_docinfo` dan `frappe.desk.form.load.get_user_info_for_viewers` keluar dari
  jalur method yang belum di-port (M4 S13). Teks baris tidak menyebut keduanya, jadi cukup dicatat bila gerbang
  memperbarui daftar "keluar dari jalur ini".

Deviasi: tidak ada DEV baru.

## Upstream map

Baris untuk `docs/upstream-map.md` (digabung gerbang):

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Form dan docinfo (`karat-desk::form::{docinfo, viewers}`, tahap S13 M4) | `desk/form/load.py`, `core/doctype/comment/comment.py`, `utils/__init__.py`, `utils/data.py` | ada. `load.py::get_docinfo` (93-138, whitelisted: `transform_parameter_types` `doc` lalu `doctype`/`name`, `frappe.get_lazy_doc(..., check_permission=True)`), `add_comments` (141-175), `update_user_info` (521-541), `get_user_info_for_viewers` (544-550); `comment.py::get_document_comments` (181-219, probe per `comment_type` ke `permissions.py::has_controller_permissions`); `utils/__init__.py::add_user_info` (1170-1194); `utils/data.py::parse_json` (orjson). Comment tipe `Comment` (`frappe.utils.markdown`) tetap D-4 S-DOC-10 |
| Hook izin Comment (`karat-perm::hooks::comment`, tahap S13 M4) | `core/doctype/comment/comment.py`, `hooks.py` | ada. `has_permission` (134-160, rantai Comment -> Comment `MAX_COMMENT_CHAIN_DEPTH`, `frappe.has_permission(reference_doctype, doc=reference_name)` tanpa log) dan `get_permission_query_conditions` (163-178, `permissions.py::get_doctypes_with_read`), terdaftar `hooks.py:has_permission`/`permission_query_conditions` `Comment` |

## Ukuran

Baris produksi Rust yang ditambah S13 (tanpa modul `#[cfg(test)]`, `tests/`, dan data):

| Berkas | Produksi | Uji |
| --- | --- | --- |
| `crates/karat-desk/src/form/docinfo.rs` | +202 neto (330 -> 532) | 206 |
| `crates/karat-desk/src/form/viewers.rs` | 169 | 65 |
| `crates/karat-perm/src/hooks/comment.rs` | 152 | 142 |
| `hooks/mod.rs`, `form/mod.rs` | 12 | 0 |
| Jumlah | ±535 | ±413 |

Perkiraan plan bagian 8: produksi 600-900, uji 400, skenario ±5. Realisasi di bawah perkiraan produksi karena
`active_sessions` tidak di-port; skenario 5 (`desk/docinfo_shared`, `desk/docinfo_user_perm`, `desk/docinfo_attachment`,
`desk/viewers_info`, `desk/attach_sidebar`).

## Lingkungan dan pembersihan

- Oracle hidup: semua uji di bawah kunci bersama, penjaga counter tetap (15 entri sama) di setiap run.
- `desk/attach_sidebar` versi awal (`total_file_size` 40, lebih besar dari isi) membuat `upload_file` menjawab `{}` dan
  meninggalkan empat `.temp-e2e-<uniq>-attach.txt` di `private/files` oracle. Keempatnya dibersihkan lewat API:
  unggah ulang nama yang sama (`total_file_size=0`, `temp_path.open("wb")` lalu `unlink`) sebagai user_limited, lalu
  `DELETE /api/resource/File/<nama>`. Sesudahnya tidak ada berkas `*attach.txt` tersisa.
- Proses, DB `karat_m4s13`, `var/sites-karat_m4s13`, dan kunci Redis `karat_m4s13|*` dibersihkan di akhir tahap
  (bagian laporan akhir).
