# Serah terima S15: sisa review L1 (K32), L5-02, dan asersi realtime K-G2-6 (gelombang 3)

Tahap S15 (docs/m4/plan.md bagian 3.2 S15 dan bagian 7; M4-D17; keputusan K-G2-6, K-G2-12). Port 18315, DB
`karat_m4s15` (+ `karat_m4s15_pristine` untuk run Karat vs Karat berpemulihan). Mulai 12 Des 2026 ±14.45 WIB dari HEAD
`b32005c`, tree bersih (tidak ada percobaan S15 sebelumnya).

## Progres

Sudah (semuanya lewat `scripts/commit-own.sh -s S15`):

| Commit | Isi |
| --- | --- |
| `db75bc6` | K-G2-6: `require`/`expect_none` untuk 37 langkah realtime; `if_owner_share` langkah 3 diperbaiki (`Cookie: ""`) |
| `c328c77` | M4-D17 (L5-02): `karat_db::singles::get` tidak membaca/mengisi L1 dari transaksi yang sudah menulis; uji DB |
| `a9f5dec` | Skenario kunci L1c-1, L1c-2, L1b-03, L1b-04, L1d-21 (UUID dan fixture v4 F9) |
| `ae77ab2` | Skenario L1d-42 (F8 Time timedelta) dan L1a-21 (F11 global search child, M5) |
| `e667651` | Skenario reset L1c-4, L1c-31, L1c-41 (+ `_upper` M5), L1c-43, L1c-44 (penamaan JSON dan DNR) |
| `651710f` | Skenario reset L1e-02 (KT Single V4 tanpa baris `name`) |
| `138a8b7` | Skenario reset L1d-2 (tulis `user_limited` atas field ber-mask/permlevel, hampir semua fieldtype) |
| `4371be4` | L1b-2: dua langkah offset `+05:30:xx`/`+05:30:15` di `review_iso_basic_time` |
| `1f32da2` | L1a-1: skenario urutan galat validasi |
| `0684117` | L1b-1: kalibrasi ambang `RecursionError` email per jalur, `EmailFrames::RunDocMethod{,V2}`; uji DB L1a-4 dan L1a-21 |
| `42a2f1e` | L1d-4: `review_orjson_fallback` membandingkan `body` dan `raw` sesudah H6 |
| (commit ini) | Dokumen ini |

Belum / bergantung pada tahap lain:

- **L1b-1, titik panggil `run_doc_method`** (permintaan R1 di bawah): `write/validate/review_email_recursion_paths`
  lulus self-check oracle 25/25, tetapi oracle vs Karat 21/25 (langkah 4, 6, 8, 10: oracle 500 `RecursionError`,
  Karat 417) sampai `crates/karat-desk/src/handler.rs` (milik S9 gelombang ini) memasang `st.email_frames`. Logika
  sisi S15 dibuktikan uji DB `validate::tests::email_rekursi_run_doc_method_db` lewat jalur submit Karat yang sama.
- **Skenario `isolation: reset`** (daftar di bagian "Skenario") hanya diuji Karat vs Karat berpemulihan dan dicocokkan
  dengan probe konsol oracle dalam transaksi yang di-rollback; self-check oracle dan oracle vs Karat-nya untuk G3.
- **K-G2-12** (`--check` fatal untuk langkah realtime tanpa asersi) milik G3; prasyaratnya terpenuhi (0 langkah).

## K-G2-6: asersi realtime per sisi

`karat-difftest --check scenarios`: **"realtime tanpa asersi per sisi ...: 0 langkah"** (sebelumnya 37). Nilai
diturunkan dari self-check oracle hidup berdump (`--self-check --dump`, 12 skenario `isolation: shared`) dan, untuk dua
skenario `reset` (`desk/limited/submit_cancel#9`, `write/linked/cancel_all_submittable#11`), dari run Karat vs Karat
berpemulihan yang sama dengan oracle di CI G2 (`20261212T061211Z`, langkah itu sudah `expect_same: realtime`).
Dibuktikan di Karat pribadi: oracle vs Karat 12/12 skenario (92 langkah), Karat vs Karat reset 2/2.

| Asersi | Langkah |
| --- | --- |
| `require: [doc_update, list_update]` | doc_list_update#3, #6, #7, #8; guest_public#2, #6; kt_admin_only#3; submit_cancel#2, #3, #4; limited/realtime_list#5, #6; if_owner_share#4 |
| `require: [list_update]` | connect#2, #3; doc_list_update#1, #4; if_owner_share#2; internal_inserts#2, #3; limited/realtime_list#2 |
| `require: [doc_update]` | limited/realtime_doc#2, #4, #7; no_event#5 |
| `require: [docinfo_update]` | attachment_docinfo#2, #3 |
| `require: [progress]` | write/linked/cancel_all_hash#14, write/linked/cancel_all_submittable#11, desk/limited/submit_cancel#9 |
| `expect_none: true` | connect#5; doc_list_update#5; guest_public#4; internal_inserts#1; kt_admin_only#2; no_event#2, #3 |

Temuan saat menurunkan nilai: `desk/realtime/if_owner_share` langkah 3 ("insert KT Owned milik user_limited (token)")
sebelumnya menghasilkan dokumen milik **Administrator** di kedua sisi, karena jar sesi Administrator ikut terkirim dan
sesi cookie mengalahkan token (`auth.py:validate_api_key_secret` hanya `set_user` bila `login_manager.user` Guest).
Langkah 4 karenanya hanya menerima `list_update`. Sesudah `Cookie: ""` (K-G1-5) pemiliknya `user_limited` di kedua sisi
dan langkah 4 menerima `doc_update` lalu `list_update` (self-check oracle dan oracle vs Karat lulus).

**Permintaan harness R2 (untuk G2-fix/G3; tidak dikerjakan S15, harness bukan milik S15):** skema sekarang tidak bisa
mengungkapkan "wajib X dan tidak boleh Y" dalam satu langkah (`expect_none` tidak boleh digabung `require`, dan
`expect_none` berlaku untuk semua event yang lolos saringan). Langkah berikut punya bagian negatif yang kini hanya
dijaga perbandingan antarsisi: doc_list_update#4 (`doc_update` tidak boleh untuk `user_perm`), if_owner_share#2
(`doc_update` dokumen Administrator), limited/realtime_doc#2 dan #4 (`doc_viewers` untuk penonton tunggal),
no_event#5 (`list_update` KT Read Only), attachment_docinfo#2 (`doc_update` saat unggah), limited/realtime_list#2 dan
doc_list_update#1 (`doc_update` tanpa `doc_subscribe`). Usul: `forbid: [nama…]` (boleh bersama `require`, himpunan
bagian `expect_events`, dicek seperti `expect_none` hanya untuk nama itu).

Catatan untuk K-G2-10 (G2-fix memendekkan jendela tunggu): bila berhenti dini dipicu `require` (bukan seluruh
`expect_events`), langkah di daftar R2 kehilangan sebagian jendela deteksi event terlarang yang terlambat. Uji negatif
K-G2-10 sebaiknya memakai salah satu langkah itu.

## Antarmuka nyata

```rust
// crates/karat-db/src/singles.rs (M4-D17, L5-02)
/// Transaksi yang sudah menulis (Tx::has_writes) memuat Single lewat tx sendiri, tanpa membaca/mengisi L1 bersama.
pub async fn get(site: &Site, tx: &mut Tx, doctype: &str) -> Result<Arc<SingleDoc>>;

// crates/karat-doc/src/validators.rs (K32 L1b-1)
pub enum EmailFrames { Save, SaveNew, Submit, SubmitNew, RestCreate, RestUpdate,
    RunDocMethod,   // frappe/handler.py:run_doc_method docs + submit: EMAIL_PARSER_MAX_FRAMES - 6 (483/483)
    RunDocMethodV2, // frappe/api/v2.py:run_doc_method document + submit: EMAIL_PARSER_MAX_FRAMES - 4 (484/484)
}
```

Tidak ada perubahan signature `interfaces.md`. Penanda tulis `Tx::has_writes` lebih kasar dari "menulis tabSingles":
request yang menulis tabel lain juga melewati L1 Single sampai commit (satu `select` per bacaan Single di request tulis;
jalur baca murni dan bench GET tidak terdampak).

### Permintaan R1 (untuk S9 pemilik `karat-desk/src/handler.rs`, atau G3)

Dua baris, sesudah `check_if_latest` di cabang `docs` v1 dan di v2 (`ops::run_method_on` -> `lifecycle::submit` membaca
`st.email_frames`; cabang dt/dn memuat dari DB sehingga tidak perlu):

```diff
@@ fn run_doc_method_v1
             check_if_latest(ctx, &mut st).await?;
+            // K32 L1b-1: kedalaman `doc.run_method` -> `Document.hook` -> `submit` (oracle 483/483).
+            st.email_frames = karat_doc::validators::EmailFrames::RunDocMethod;
             st
@@ fn run_doc_method_v2_bound
         check_if_latest(ctx, &mut st).await?;
+        // K32 L1b-1: `api/v2.py:run_doc_method` (oracle 484/484).
+        st.email_frames = karat_doc::validators::EmailFrames::RunDocMethodV2;
         let method = whitelisted_method(ctx, &st, &arg(&args, "method"))?;
```

Sesudah itu `write/validate/review_email_recursion_paths` diharapkan 25/25 terhadap Karat (uji DB di atas memberi
ambang yang sama lewat jalur yang sama).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-db --lib singles          # L5-02
KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-doc --lib validate::tests  # L1b-1, L1a-21, L1a-4 (DB)
cargo test -p karat-doc --lib validators:: format::tests::datetime_fromisoformat_seperti_cpython naming::rule::tests
karat-difftest --check scenarios        # "realtime tanpa asersi per sisi ...: 0 langkah"
```

Difftest tanpa pemulihan oracle: karat serve pribadi + `karat-difftest --karat-url ... --karat-sites var/sites-<db>`
dengan `DIFFTEST_ORACLE_DB` dan penjaga counter (`counters --out/--compare`), seperti `scripts/difftest.sh`. Skenario
reset Karat vs Karat: `DIFFTEST_RESET=karat DIFFTEST_PRISTINE_DB=<db>_pristine ... --self-check --self-check-target karat`.

Catatan run di oracle hidup: dbdiff skenario `write/**` kadang gagal hanya di `tabActivity Log`/`tabSessions`/`tabUser`
karena login Administrator agen lain bersamaan (bukan dari skenario); run ulang saat sepi lulus. `settle` di `db_check`
juga bisa gagal "antrean job oracle belum idle" karena job agen lain; skenario S15 tidak memakai `settle` untuk tabel
yang dihapus sinkron.

## Skenario

Baru `isolation: shared` (self-check oracle hidup lulus, oracle vs Karat pribadi lulus kecuali R1):

| Skenario | Butir | Milestone | Catatan |
| --- | --- | --- | --- |
| `read/naming/uuid_int_name_read` | L1c-1 (tutup) | M4 | 6 langkah, tanpa tulisan |
| `write/naming/review_link_uuid` | L1c-2 | M4 | `SHOW COLUMNS`: `tabKT V4 Misc.uuid_ref` = `uuid`, `tabKT UUID.name` = `uuid` di oracle (`_3e181f3821d6dfc2`) dan `karat_m4s15` |
| `write/validate/review_label_null` | L1b-03 | M4 | |
| `write/validate/review_fetch_from_single` | L1b-04 | M4 | termasuk `validate_link_and_fetch` ke Single (500 kedua sisi) |
| `write/child/review_default_ref_single` | L1d-21 | M4 | |
| `write/child/review_default_ref_timedelta` | L1d-42 | M4 | |
| `write/guard/review_global_search_child` | L1a-21 | **M5** | Karat D-4 S-DOC-08; bukti M4 = uji DB `global_search_child_fail_closed_db` |
| `write/validate/review_error_order_nonneg_select` | L1a-1 | M4 | |
| `write/validate/review_email_recursion_paths` | L1b-1 | M4 | 21/25 terhadap Karat sampai R1 |

Diubah: 13 file realtime (K-G2-6), `write/lifecycle/review_iso_basic_time` (+2 langkah L1b-2),
`write/api/review_orjson_fallback` (L1d-4: `body`, `raw`, capture langsung).

**`isolation: reset` untuk jendela G3** (Karat vs Karat berpemulihan lulus semua; self-check oracle belum):

- `write/naming/review_autoname_json` (L1c-4; nama `KTJ-` tetap, bentrok antarsisi di oracle hidup)
- `write/naming/review_dnr_table_condition` (L1c-31)
- `write/naming/review_dnr_json_repr` (L1c-44)
- `write/naming/review_dnr_docstatus_typeerror` (L1c-43)
- `write/naming/review_dnr_sanitize_column` (L1c-41, M4)
- `write/naming/review_dnr_sanitize_column_upper` (L1c-41, **M5**: oracle 200 hash, Karat D-4 S-META-09)
- `write/lifecycle/review_single_without_name` (L1e-02)
- `write/perm/review_mask_all_fieldtypes` (L1d-2)
- dan dua skenario reset lama yang langkah realtime-nya diberi `require: [progress]`: `desk/limited/submit_cancel`,
  `write/linked/cancel_all_submittable`.

Probe oracle untuk skenario reset (bench console, transaksi di-rollback, diverifikasi kembali: counter DNR
`kt4-dnr-*` 0, `tabKT Json Name` kosong, `KT Single V4` count 7/title "Single V4", `ktt-shared-1` utuh): nama DNR
`KT4T-0001/0002`, `KT4J-0001`, `KT4R-0001/0002`, MandatoryError `[KT Rule V4, KT4R-0001]`/`[KT Rule V4, KT4T-0001]`,
TypeError `DocStatus`, DataError `a,b`, KT Rule Col hash; `KTJ-`, `KTJ-{"k": "v"}`, `KTJ-42`, `KTJ-True`, float
`KTJ-`, list ValidationError, teks bukan JSON 4025, as_dict payload `'{"k":"v"}'`; KT Single V4 savedocs/set_value
(owner/creation None, idx `"0"`); `user_limited` v1/v2/set_value atas `ktt-shared-1` (himpunan key dan nilai sama
dengan respons Karat). Semua cocok dengan hasil Karat.

L1b-3 (M7): korpus `format::tests::datetime_fromisoformat_seperti_cpython` (`crates/karat-doc/src/format.rs`) dan
`naming::rule::tests` (5 uji) masih ada dan lulus; tanpa skenario DNR Datetime (plan bagian 7).

Generator `review_email_recursion_paths`: bentuk 1 `'a' + '(' * n + ')' * n + '@b.co'`, bentuk 2
`'(' * n + ')' * n + 'a@b.co'`; pasangan (n-1, n) per jalur: run_doc_method v1 docs (482, 483) kedua bentuk, v2
(483, 484), UAS v1 PUT/v2 PATCH (487, 488) dan (488, 489), savedocs Update (483, 484) dan (484, 485). Skrip
pembangkit dan probe ambang (`recprobe.py`, mode `scan`/`check`) ada di scratch S15 dan tidak di-commit; isinya cukup
diturunkan ulang dari daftar ini.

## Registri

Tidak ada ID stub baru, tidak ada baris dihapus, tidak ada DEV baru. Komentar `STUB` tidak berubah. Baris yang disentuh
bukti S15 (tanpa perubahan teks yang diusulkan): S-DOC-08 (uji DB `global_search_child_fail_closed_db`), S-HTTP-21
(uji DB `client_insert_child_key_method_fail_closed_db`, L1a-4 M7), S-META-09 (`review_dnr_sanitize_column_upper` M5).

## Upstream map

Usul baris/tambahan untuk `docs/upstream-map.md` (digabung gerbang):

- Baris "Siklus hidup dokumen dan controller", kalimat invalidasi L1 Single: tambahkan "M4 S15 (M4-D17): transaksi yang
  sudah menulis membaca Single lewat transaksinya sendiri tanpa L1 (`database/database.py::Database.get_singles_dict`;
  jendela Redis `model/document.py::clear_document_cache` tidak ditiru; `karat_db::singles::get`)".
- Baris validasi (`karat-doc::validators`), parser email: tambahkan "kedalaman pemanggil per jalur M4 S15 (K32 L1b-1):
  `handler.py::run_doc_method` (`docs`, `submit` lewat `model/document.py::Document.run_method`/`hook`),
  `api/v2.py::run_doc_method`, UAS `api/v1.py::update_doc`/`api/v2.py::update_doc`, `desk/form/save.py::savedocs`
  Update; cancel tidak memanggil `_validate` (`model/document.py::_save` 835)".

## Baris produksi

Produksi Rust (di luar `#[cfg(test)]`, termasuk komentar): `crates/karat-db/src/singles.rs` +16/−4 (3 baris kode),
`crates/karat-doc/src/validators.rs` +19/−1 (6 baris kode). Jumlah **±+35/−5**, dibanding plan bagian 8 S15 150–500
(0,07–0,23×). Uji di `src`: `singles.rs` +80, `validators.rs` +3, `validate.rs` +162. Skenario: 17 file baru (plan ±17),
16 file diubah.

## Pemeriksaan akhir

- `cargo clippy --workspace --all-targets -- -D warnings` hijau; `cargo fmt --check` untuk file S15 hijau. `make check`
  penuh merah **bukan karena S15**: `cargo fmt --check` gagal di `crates/karat-doc/src/delete.rs` (S9, belum commit) dan
  sempat di `karat-perm/src/hooks/mod.rs` (S11, sudah diperbaiki `e35903d`); `cargo test --workspace --no-fail-fast`
  hanya gagal `karat-cli --test stub_registry::registri_dan_kode_sinkron_dua_arah` karena perubahan S9 yang belum
  di-commit (`S-DESK-01`/`S-DESK-06` di `delete_items.rs`/`delete.rs`). Semua uji lain lulus.
- `cargo deny check`: advisories, bans, licenses, sources ok.
- Biner Karat dibangun ulang dengan L5-02: subset regresi oracle vs Karat (13 skenario `desk/savedocs_*`,
  `desk/docinfo_single`, `write/file/{upload_admin,upload_errors,zip_limits,multipart_shape}`,
  `write/lifecycle/review_load_name_type`, `write/validate/defaults_dynamic`, `desk/realtime/{doc_list_update,no_event}`,
  `write/validate/review_label_null`) 119/119 langkah lulus, 0 baris D-4; 10 skenario reset Karat vs Karat lulus.

## Lingkungan dan pembersihan

- Proses `karat serve` 18315 (biner salinan scratch) dimatikan; tidak ada proses S15 tersisa.
- DB `karat_m4s15` dan `karat_m4s15_pristine` di-DROP, user MariaDB `karat_m4s15` di-DROP, `var/sites-karat_m4s15`
  dihapus, 6 kunci `karat_m4s15|*` di Redis Karat dihapus.
- Oracle: dokumen `e2e-`/`research-m4-s15-` buatan skenario dan probe dihapus (diverifikasi 0 tersisa di DocType yang
  dipakai; dua KT Types `e2e-…-dm-types` milik agen lain dibiarkan), probe konsol di-rollback, counter tetap
  (`tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming` dan `kt4-dnr-*` 0), 0 sesi user uji.
  Tidak ada login browser; skrip probe ambang login/logout Administrator sendiri.
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-s15/`: dump dan biner dihapus; tersisa log, pesan commit, dan
  skrip probe (±360 KB).
- Disk: `/` 8,6 GB (di atas batas lapor 8 GB, di bawah anjuran 15 GB), `/home` 79 GB.
