# Serah terima M4 tahap S8 (gelombang 2): Link, pencarian, dokumen tertaut

Lingkup: plan.md bagian 3.2 "S8", M4-D8 (FR-DESK-3, FR-DESK-4, FR-DESK-5), W1–W4, W11, G12. Port pribadi 18308, DB
`karat_m4s08`. Semua sudah dibersihkan (bagian 10).

## 1. Commit

| Commit | Isi |
| --- | --- |
| `100a1fd` | `reportview.rs:add_user_info` menjadi `pub(crate)` untuk S13 (`get_user_info_for_viewers`, M4-D11) |
| `25082b6` | W1–W3: `search_link`, `search_widget`, `get_link_title`, `validate_link_and_fetch`, registri query kustom + `user_query`; S-DESK-02 dan S-DESK-07 baru, S-QUERY-03 dipecah; 6 skenario `read/search/` |
| `a9d5fc1` | Skenario `read/link/` untuk `validate_link_and_fetch` (E-16) dan `get_link_title` |
| `d3fd353` | W4: `_link_titles` Report View (`send_compressed_link_titles`, `desk/link_title.py`); bagian `with_link_titles` keluar dari S-QUERY-03 |
| `b9493a3` | W11: `get_submitted_linked_docs` dan `cancel_all_linked_docs`; S-DESK-07 diperluas (judul progress); skenario `write/linked/` dan `desk/limited/submit_cancel` |
| `c0bf525` | Skenario `desk/limited/link_search` dan pelengkap `submit_cancel` (`is_document_amended`, hapus, cek `tabSeries`) |
| `bd89f4f` | Skenario `read/link` dan `read/search` disaring ke nama seed supaya kebal dokumen e2e sisa run tahap lain |
| (commit ini) | Dokumen serah terima ini |

## 2. Progres

- **W1 selesai**: `search_link`/`search_widget` penuh untuk bahasa `en`, termasuk:
  - jalur `translated_doctype` (regex IGNORECASE setara `re` Python pada korpus non-ASCII; bahasa ≠ `en` D-4
    S-DESK-07);
  - relevansi `LOCATE` dengan needle `frappe.db.escape` (bug escape ditiru);
  - `or_filters` duplikat, `relevance_sorter`, `page_length`, `ignore_user_permissions` + `reference_doctype`;
  - method `QUERY` dan `@http_cache` `search_link`.
- **W2 selesai**: registri query kustom Rust (`search::queries::QUERIES`, isinya `user_query`); query whitelisted lain
  dipanggil lewat registri method Karat, sisanya D-4 S-DESK-02. Query tak valid dijawab HTML 404
  `respond_as_web_page` (S7).
- **W3 selesai**: `validate_link_and_fetch` (E-16, GET dan QUERY) dan `get_link_title`.
- **W4 selesai**: `_link_titles` Report View. Report View dengan kolom Link berjudul tidak lagi 501 (V13).
- **W11 selesai**: `get_submitted_linked_docs` (`SubmittableDocumentTree`, `MAX_LINKED_DOCUMENTS_LISTED`, `truncated`)
  dan `cancel_all_linked_docs` jalur sinkron. Cabang enqueue jatuh ke D-4 S-HTTP-02 (bagian 6).
- **G12 tidak di-port**: `e2e/tests/data/oracle-methods.json` hanya memuat `frappe.desk.search.search_link`,
  `frappe.client.validate_link_and_fetch`, dan `frappe.desk.form.linked_with.get_submitted_linked_docs` dari area S8.
  Tidak ada `awesomebar_search` maupun `frappe.utils.global_search.search`, jadi
  `crates/karat-desk/src/global_search.rs` tidak dibuat. Keduanya tetap di jalur S-HTTP-02.
- **Spec** `e2e/tests/desk-user-perm.spec.ts` (`@M4`, pemilik S8 sejak gelombang 2): tidak diubah.
  - Terhadap oracle (`scripts/e2e-oracle-local.sh tests/desk-user-perm.spec.ts --project=desk`): lulus, penjaga counter
    tidak bergeser.
  - Terhadap Karat pribadi (`TARGET=karat KARAT_URL=http://karat.localhost:18308`): semua langkah fungsional lulus.
    Spec gagal hanya di `watchErrors` karena `/assets/frappe/node_modules/ace-builds/...ace.js` 404. Ini celah
    lingkungan milik M4-D9/G2: `karat-env.sh` tidak menyalin `node_modules` (gaps V14).

## 3. Antarmuka nyata

Semua di `crates/karat-desk/src/`. `search/mod.rs:register` dipanggil dari `lib.rs`, dan `form/linked_with.rs:register`
dari `form/mod.rs`.

### `search::link` (handler whitelisted)

- `search_link`: `desk/search.py:search_link`, `add_images`, `get_image_field`, `@http_cache(max_age=60,
  stale_while_revalidate=300)`.
- `search_widget`: `desk/search.py:search_widget` (whitelisted), isinya di `search::widget`.
- `get_link_title`: `desk/search.py:get_link_title`.
- `validate_link_and_fetch`: `client.py:validate_link_and_fetch` (GET, QUERY; E-16). Cabang DocType virtual yang
  mendapat baris dari query kustom: D-4 S-QUERY-03.

### `search::widget`

- `search_widget(ctx, SearchArgs) -> FrappeResult<Outcome>`: jalur query kustom, jalur SQL, dan jalur
  `translated_doctype`.
- `SearchArgs`, `Outcome`, `Rows` (`len`, `is_empty`, `to_json`), `sanitize_searchfield`.

### `search::queries`

- `QUERIES` (`&[(&str, QueryFn)]`): registri query Rust. Tahap yang mem-port query whitelisted baru (M5 User/Role,
  M6 Report/email) menambah baris di sini.
- `QueryCall`, `QueryFn`, `Resolved`, `resolve`, `override_whitelisted_method`, `call_registered`,
  `make_dict_from_filter_list`.
- `user_query`: `core/doctype/user/user.py:user_query`; `sanitize_inputs` =
  `__init__.py:validate_and_sanitize_search_inputs`.

### `search::ignore_perm`

`validate_ignore_user_permissions`, `can_fill_form` (`desk/search.py`) dan `get_parent_doctypes`
(`desk/form/linked_with.py`).

### `search::translate`

- `Translator::{identity, load(ctx, what), from_pairs, tr, tr_cell}`: `_()` bahasa `en`, yaitu Translation `en` lalu
  43 nama negara CLDR (`COUNTRIES_EN`, `geo/country_info.py:get_translated_countries`).
- `load` untuk bahasa ≠ `en` adalah D-4 S-DESK-07.
- Dipakai juga oleh S5b (`nav/widgets.rs`).

### `search::pyfn` (fungsi murni)

- `relevance_key`, `sort_by_relevance` (`relevance_sorter`), `casefold`, `TranslatedMatcher` (`filter_translated`),
  `py_slice` (`page_translated`).
- `get_std_fields_list`, `build_for_autosuggest`, `to_string`, `Cell`.
- `mysqldb_escape_inner`, `relevance_needle`, `make_filter_tuple` (`utils/data.py`), `get_order_by`
  (`model/db_query.py`), `decimal_str`, `PAGE_LENGTH_FOR_LINK_VALIDATION`.

### `search::link_title`

- `get_link_title_field`, `get_link_titles` (`frappe.get_list` ber-permission), `send_link_titles`,
  `get_link_names_by_doctype`, `get_report_link_titles`.
- `LinkColumn`, `TITLE_BATCH_SIZE`.

### `reportview` (hunk W4)

- `send_compressed_link_titles`, `get_field_info` (`pub(crate)`, tanpa label), `get_result_key`, `parse_field`.
- `add_user_info` `pub(crate)` (`100a1fd`, untuk S13).

### `form::linked_with`

- `MAX_LINKED_DOCUMENTS_LISTED` (500), `MAX_SYNCHRONOUS_LINKED_DOCS` (50), `register`.
- Handler `get_submitted_linked_docs`, `cancel_all_linked_docs`, dan `collect_cancellation_blockers`.
- `SubmittableDocumentTree::{get_all_children, visit_current_level, get_next_level_children, get_doctype_references,
  get_link_sources}`.
- `get_references_across_doctypes`, `references_by_link_field`, `references_by_dynamic_link_field`,
  `get_child_tables_of_doctypes`, `get_referencing_documents`.
- `deduplicated`, `validate_linked_doc`, `keep_currently_linked`, `cancel_linked_doc` (`client_write::get_doc2` +
  `karat_doc::lifecycle::cancel`), `process_in_dependency_order` (savepoint `process_linked_doc`, message_log
  dipulihkan), `publish_progress` (event `progress`, room user, `PublishMode::Now`), `is_cancelled_in_background`,
  `get_exempted_doctypes` (hook `auto_cancel_exempted_doctypes`).
- Semantik Python yang ditiru untuk argumen `docs`/`ignore_doctypes_on_cancel_all`:
  - `py_key`/`py_eq`: kesamaan hash, `1 == 1.0 == True`;
  - `py_in`: operator `in` (substring str, elemen list, key dict, `TypeError` untuk tipe lain);
  - `parse_or_empty`: `parse_json(x) or []`.

## 4. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo clippy -p karat-desk --all-targets -- -D warnings
cargo fmt -p karat-desk -- --check
cargo test -p karat-desk --lib                     # 207 lulus, termasuk 4 uji linked_with
KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry
# Karat pribadi (tanpa FORCE; jalankan ulang bila common_site_config belum punya redis_queue):
KARAT_DB=karat_m4s08 KARAT_SITES_DIR=var/sites-karat_m4s08 scripts/karat-env.sh
KARAT_DB_MAX_CONNECTIONS=4 KARAT_SITES_DIR=var/sites-karat_m4s08 target/debug/karat serve --port 18308
# Skenario (oracle hidup, tanpa pemulihan, di bawah kunci bersama):
source scripts/harness.sh; oracle_lock_shared
ODB='mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2'
target/debug/karat-difftest scenarios --self-check --oracle-db "$ODB" \
  --only read/search --only read/link --only write/linked/cancel_all_hash \
  --only write/linked/linked_errors --only write/linked/linked_user_perm --only desk/limited/link_search
target/debug/karat-difftest scenarios --oracle-db "$ODB" --karat-url http://127.0.0.1:18308 \
  --karat-sites var/sites-karat_m4s08 (--only ... sama seperti di atas)
# E2E:
scripts/e2e-oracle-local.sh tests/desk-user-perm.spec.ts --project=desk
```

Dua skenario `isolation: reset` (bagian 5) tidak boleh dijalankan terhadap oracle hidup di luar jendela G2. Untuk
pengembangan, keduanya diuji Karat-vs-Karat (`--self-check-target karat`) dengan salinan scratch tanpa isolasi.

## 5. Skenario

17 skenario baru (perkiraan ±12). Semuanya valid `karat-difftest scenarios --check`.

| Skenario | Isi | Hasil |
| --- | --- | --- |
| `read/search/search_link_user_limited` (22 langkah) | GET/QUERY, relevansi, `or_filters`, filter dict/list, `enabled`/`disabled`, `show_title_field_in_link`, Currency, `page_length` | self-check oracle dan oracle vs Karat lulus |
| `read/search/search_link_query` (13) | Query kustom: hook `standard_queries` `user_query` + `validate_and_sanitize_search_inputs`, query eksplisit, method whitelisted lain lewat `frappe.call` (`frappe.client.get_list`), query tidak ada (HTML 404) | lulus |
| `read/search/search_link_translated` (9) | Jalur `translated_doctype` bahasa `en` (Country, Role): `filter_translated` IGNORECASE non-ASCII, nama negara CLDR, `relevance_sorter` dengan `_(name)`, query kustom atas DocType translated | lulus |
| `read/search/search_link_errors` (12) | Tipe pydantic 417, `start` negatif, `filters` bukan JSON, list datar, `sanitize_searchfield`, child table, Single, DocType tak dikenal; tanpa `Cache-Control` | lulus |
| `read/search/search_link_user_perm` (13) | `user_perm`: `reference_doctype` (applicable_for), `validate_ignore_user_permissions` (field tidak ada/tanpa flag/read_only, child Table dan Table MultiSelect), `can_fill_form` | lulus |
| `read/search/search_widget` (12) | `search_widget` langsung (`as_dict`, `for_link_validation`), `include_image` lewat `search_link`, filters skalar | lulus |
| `read/link/validate_link_and_fetch` (18) | E-16: `for_link_validation`, disabled/enabled, query kustom User, `fields_to_fetch` lewat `frappe.client.get_value` (field tak dikenal 417, select-only "Cannot Fetch Values"), `Cache-Control` hanya GET tanpa `fields_to_fetch`, `search_args` tak dikenal | lulus |
| `read/link/validate_link_user_perm` (4) | `user_perm`: nilai terlarang | lulus |
| `read/link/get_link_title` (5) | `show_title_field_in_link`, dokumen tidak ada (`clear_last_message`), DocType tanpa judul, `docname` int | lulus |
| `read/link/report_view_link_titles` (8) | `_link_titles` (alias, child table, agregat, owner, hasil kosong, `TypeError`) | lulus |
| `read/link/report_view_link_titles_user_perm2` (4) | `_link_titles` ber-permission `user_perm2` | lulus |
| `write/linked/cancel_all_hash` (28) | Root KT Simple/KT Disable; KT Validate/KT Attach/KT Sub Hash submitted; `ignore` bervariasi; Cancel All dengan root, entri basi/draft/duplikat, progress realtime; tanpa root | lulus |
| `write/linked/linked_errors` (31) | Error argumen dan jalur tanpa tulis | lulus |
| `write/linked/linked_user_perm` (4) | `user_perm`: permission `read` root | lulus |
| `write/linked/cancel_all_submittable` (26, **reset**) | KT Submittable (v2, nama eksplisit): penundaan `LinkExistsError`, rollback | Karat-vs-Karat lulus; oracle menunggu jendela G2 |
| `desk/limited/link_search` (8) | Alur Desk `search_link` dan `validate_link_and_fetch` (field anak, `user_perm` lewat token API) | lulus |
| `desk/limited/submit_cancel` (14, **reset**, `volatile: KTS-\d{5}`) | savedocs Save/Submit, `get_submitted_linked_docs`, cancel, `is_document_amended`, Cancel All, hapus, cek `tabSeries` | Karat-vs-Karat lulus; oracle menunggu jendela G2 |

**Daftar `isolation: reset` untuk jendela G2**: `write/linked/cancel_all_submittable` dan `desk/limited/submit_cancel`.
Keduanya menulis KT Submittable (counter `KTS-`), jadi ditolak deny-list counter M4-D21 (d) di oracle hidup.

Catatan skenario:

- Langkah progress realtime `cancel_all_hash` butuh `redis_queue` di `common_site_config.json` Karat.
  `karat-env.sh` kini menulisnya, tetapi direktori site lama perlu `karat-env.sh` dijalankan ulang (tanpa `FORCE`).
- Urutan dokumen dalam satu kedalaman di oracle berasal dari iterasi `set` Python (hash string ber-seed per proses),
  jadi tidak tetap. Karat memakai urutan temuan (urutan baris DB), dan skenario memakai
  `unordered: [body.message.docs]`.
- Regresi `--only read/` oracle vs Karat pribadi: 216/231 lulus. Lima belas yang gagal tidak disebabkan S8:
  - dokumen e2e sisa run tahap lain di oracle hidup, misalnya KT Validate `nepq5l0ddh` (`e2e-...-san-v`) dan KT Simple
    `e2e-...-css-2`;
  - `user_settings` Administrator yang ditulis sesi lain;
  - skenario M4/M5 tahap lain yang masih D-4.
  Tiga skenario S8 yang ikut tercemar sudah disaring ke nama seed (`bd89f4f`) dan lulus ulang.
- `desk/list_view` (M1) dan `write/errors/link_client` (M3) gagal karena hal yang sama: dokumen asing dan dbdiff
  `tabUser.last_known_versions` dari sesi Desk lain. Bukan regresi S8. `desk/limited/realtime_list`,
  `write/child/review_default_ref_non_str`, dan `write/validate/select_link` lulus.

## 6. Registri

Baris milik S8 (sudah di commit, untuk dicocokkan gerbang):

- **S-DESK-02** baru (`25082b6`): D-4 untuk `query` whitelisted yang tidak ada di `QUERIES` maupun di registri method
  Karat, hasil query lewat registri method yang bukan list baris seragam, dan `query_filters_as_dict` dengan nama field
  bukan str/list/dict. Dihapus di: M5, M6, Saat app.
- **S-DESK-07** baru (`25082b6`), diperluas `b9493a3`: `_()` bahasa ≠ `en` untuk pencarian Link,
  `validate_link_and_fetch`, dan judul progress `_("Cancelling documents")` `cancel_all_linked_docs`. Lokasi tetap
  `search/translate.rs:Translator::load`. `nav/widgets.rs` (S5b) memakai `Translator` tanpa komentar STUB, jadi Lokasi
  tidak perlu ditambah.
- **S-QUERY-03** dipecah (`25082b6`, `d3fd353`):
  - `with_link_titles` keluar dari baris (nyata, `get_field_info` tanpa label);
  - Lokasi bertambah `search/link.rs:validate_link_and_fetch` (DocType virtual dari query kustom, M7);
  - sisa reportview milik S9.

Baris milik banyak tahap, ditulis gerbang:

- **S-HTTP-02** (kolom "Kondisi diam" atau "Perilaku"), tambahkan: "Sejak S8 M4 `frappe.desk.search.{search_link,
  search_widget, get_link_title}`, `frappe.client.validate_link_and_fetch`, dan `frappe.desk.form.linked_with.
  {get_submitted_linked_docs, cancel_all_linked_docs}` keluar dari jalur ini. Cabang enqueue `cancel_all_linked_docs`
  (`docs` None, lebih dari 50 dokumen, `queue_in_background`, dan overflow `MAX_LINKED_DOCUMENTS_LISTED`) memanggil
  `frappe.call` ke `frappe.desk.form.linked_with.process_linked_docs_in_background` yang belum terdaftar, jadi
  dijawab D-4 lewat `Dispatcher::call`."
  - Tidak ada komentar `STUB S-HTTP-02` baru di `linked_with.rs`. Aturan 3 `stub_registry` akan menuntut perubahan
    Lokasi baris milik banyak tahap. Gerbang boleh menambah komentar dan Lokasi
    `crates/karat-desk/src/form/linked_with.rs:enqueue_linked_docs_processing` sekaligus.
  - Query kustom `search_widget` yang tidak terdaftar juga melewati jalur ini sebelum S-DESK-02.
- **S-HTTP-02** saat ini gagal `stub_registry` karena `crates/karat-desk/src/file_api.rs` (S10) memuat
  `STUB S-HTTP-02` tanpa Lokasi. Ini bukan milik S8.

Deviasi: tidak ada. Tidak ada nomor DEV/errata yang dialokasikan ke S8. Dependency baru: tidak ada.

## 7. Upstream map

Usulan baris [docs/upstream-map.md](../upstream-map.md), digabung gerbang:

- Baris baru "Pencarian Link dan dokumen tertaut (`karat-desk::search`, `karat-desk::form::linked_with`, tahap S8 M4)":
  - `desk/search.py` (`search_link`, `search_widget`, `get_link_title`, `relevance_sorter`, `build_for_autosuggest`,
    `to_string`, `get_std_fields_list`, `filter_translated`, `page_translated`, `validate_ignore_user_permissions`,
    `can_fill_form`, `add_images`, `get_image_field`, `sanitize_searchfield`, `make_dict_from_filter_list`);
  - `client.py::validate_link_and_fetch` (E-16);
  - `core/doctype/user/user.py::user_query` dan `__init__.py::validate_and_sanitize_search_inputs`;
  - `desk/link_title.py` (`get_link_title_field`, `get_link_titles`, `send_link_titles`, `get_report_link_titles`,
    `get_link_names_by_doctype`);
  - `desk/form/linked_with.py` (`get_submitted_linked_docs`, `collect_cancellation_blockers`,
    `SubmittableDocumentTree`, `get_references_across_doctypes*`, `get_referencing_documents`,
    `get_child_tables_of_doctypes`, `get_parent_doctypes`, `cancel_all_linked_docs`, `cancel_linked_doc`,
    `is_cancelled_in_background`, `keep_currently_linked`, `deduplicated`, `validate_linked_doc`,
    `get_exempted_doctypes`, `process_linked_docs_in_dependency_order`);
  - `utils/data.py::make_filter_tuple`, `model/db_query.py::get_order_by`, `utils/translations.py::_` (bahasa `en`),
    `translate.py::get_all_translations` (`en`), `geo/country_info.py::get_translated_countries`,
    `realtime/__init__.py::publish_progress`.
  - Sisa: S-DESK-02, S-DESK-07, `process_linked_docs_in_background` (S-HTTP-02), `awesomebar_search` dan
    `global_search.search` (tidak di-port, G12).
- Baris "List view (`karat-desk::reportview`)": tambahkan `desk/reportview.py::send_compressed_link_titles`,
  `get_field_info`, `get_result_key` (S8 W4).
- Baris "Boot dan Desk": `desk/search.py` kini nyata untuk pencarian Link (S8).

## 8. Ukuran

| Bagian | Produksi (baris, termasuk komentar) | Kode tanpa komentar/baris kosong | Uji |
| --- | --- | --- | --- |
| `search/` W1–W3 (`mod`, `ignore_perm`, `link`, `pyfn`, `queries`, `translate`, `widget`) | 2.493 | 2.143 | ±400 |
| `search/link_title.rs` + hunk `reportview.rs` (W4) | 165 + ±193 | ±330 | ±70 |
| `form/linked_with.rs` (W11) | 999 | 866 | 82 |
| **Total** | **±3.850** | **±3.340** | **±555** |

Perkiraan plan bagian 8: 1.700–2.000 baris produksi. Realisasi ±1,9–2,3× (kode tanpa komentar ±1,7–2,0×), di bawah
ambang 3× CLAUDE.md, jadi tidak ada draft ADR. Penyebab utama:

- `pyfn.rs` (±630 baris): semantik Python yang terlihat dari luar, yaitu `casefold`, `re.IGNORECASE`, irisan list,
  `cstr` angka Decimal/float, dan escape pymysql;
- `ignore_perm.rs` (±230 baris);
- `linked_with.rs` ±1.000 baris: kesamaan hash dan operator `in` Python untuk argumen JSON bebas, savepoint dan
  penundaan berulang, publish progress.

Skenario: 17 (perkiraan ±12).

## 9. Masalah terbuka dan catatan untuk tahap berikut

- **S9**: `get_stats` dan sisa S-QUERY-03 tetap D-4 sampai S9. `get_field_info` belum mengisi label kolom (tidak
  terlihat di `_link_titles`). Report Builder memakai `search::link_title::get_report_link_titles` lewat
  `reportview.rs:send_compressed_link_titles`.
- **S13**: `reportview.rs:add_user_info` sudah `pub(crate)` (`100a1fd`).
- **S12/G2**:
  - Cabang `is_cancelled_in_background` saat scheduler tidak aktif tidak dimodelkan; Karat menganggap scheduler aktif
    seperti oracle hidup.
  - Cabang enqueue `cancel_all_linked_docs` D-4 sampai `process_linked_docs_in_background` di-port.
- **Batas `discard_side_effects`** (catatan untuk pemilik karat-core/karat-doc):
  `capture_pending_side_effects`/`discard_side_effects_since` hanya memulihkan `message_log`. Ada dua sebab:
  - antrean after-commit dan after-rollback (`AfterCommitQueue`, termasuk realtime after-commit) belum punya API
    potong;
  - `frappe.flags.currently_saving` privat di karat-doc.

  Akibatnya, dokumen yang cancel-nya ditunda lalu di-rollback ke savepoint masih bisa meninggalkan entri antrean
  after-commit. Skenario S8 tidak menunjukkan selisih karena itu.
- **Truncation > 500** (`MAX_LINKED_DOCUMENTS_LISTED`) diuji unit, tetapi tidak di skenario. Fixture tidak punya 500
  dokumen submitted yang merujuk satu root, dan membuatnya di oracle hidup melanggar batas tulis.
- **Kedalaman > 1** tidak mungkin di fixture: di antara DocType submittable, hanya KT Submittable yang menjadi target
  Link. Jalur BFS bertingkat hanya teruji unit dan lewat kode yang mengikuti upstream baris per baris.
- **Pesan `json.loads` stdlib** (`filters`, `filter_fields`): dipakai `karat_meta::user_settings::json_loads_stdlib`.
  Posisi di pesan `JSONDecodeError` mengikuti serde_json (DEV-11/DEV-23 yang sudah ada). Tidak ada deviasi baru.
- **Anotasi `dict`/`list` polos belum ada di `karat_http::Atom`**: `filters` didaftarkan `ParamType::Any`, lalu
  divalidasi `search/link.rs:check_filters` dengan teks tipe upstream. Urutan error berbeda dari pydantic hanya bila
  `filters` dan parameter sesudahnya sama-sama salah tipe. Bila tahap lain menambah `Atom::Dict`, `check_filters`
  bisa diganti.
- **Urutan `set` `filter_fields`** (`list(set(...))`, bergantung `PYTHONHASHSEED`) ditiru dengan urutan sisip tanpa
  duplikat (`widget.rs:merge_filter_fields`).
- **Logika `user_translations` ganda** di `misc/desk_page.rs` dan `search/translate.rs`. Sebaiknya disatukan saat
  terjemahan M7.
- **ace-builds 404** di Karat (E2E `watchErrors`): milik G2/M4-D9.
- **Kontaminasi oracle hidup**: dokumen e2e sisa run tahap lain (KT Validate/KT Simple bernama hash) masih ada di
  oracle saat serah terima. Skenario yang mendaftar tabel tanpa filter (milik tahap lain, misalnya `desk/list_view`)
  akan gagal sampai jendela pemulihan.

## 10. Pembersihan

Proses `karat serve` 18308 dihentikan. DB dan user `karat_m4s08` di-drop, `var/sites-karat_m4s08` dihapus, dan prefix
Redis `karat_m4s08` di-flush. Sesi Administrator scratch di oracle dan Karat sudah logout. Dokumen `e2e-*-lw*`/
`e2e-*-dsc` S8 tidak tersisa di oracle (dicek read-only), dan artefak Playwright sudah dihapus.
