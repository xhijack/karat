# Serah terima M5 tahap S16 (gelombang 3): Customize III (Custom Field, Property Setter, Customize Form)

S16 mengerjakan Customize Form dan kontroler kustomisasi ([plan.md](plan.md) bagian 3.2 S16, M5-D10 e, M5-D11 d,
K-M5-24, K-M5-35, U5 K3/DEV-48, U5 K4/DEV-49, U5 K9 tiru, FR-DESK-8, acceptance 1): controller Custom Field, Property
Setter, dan Customize Form `Ported` (`crates/karat-doc/src/custom/`), endpoint bantu
(`crates/karat-desk/src/customize.rs`: `get_row_size_utilization`, `get_fields_label`, `get_orphaned_columns`,
`get_link_filters_from_doc_without_customisations`, `rename_fieldname`), pemanggil pertama `clear_doctype_cache` di
jalur tulis (C14) dengan uji dua `AppState`, skenario `read/customize/*`, `desk/customize_form_open`,
`write/customize/*`, `write/custom_field/*`, `write/property_setter/rest`, serta spec acceptance 1
`e2e/tests/desk-customize.spec.ts` dan `desk-custom-field.spec.ts`. Port 19316 (proses kedua 19416), DB `karat_m5s16`,
OE 19716/19816/19916 (DB `karat_m5s16_oe`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff (bagian Progres) | selesai | 320708f |
| Skenario `read/customize/helpers` (shared; self-check oracle hidup 24/24 lulus, Karat 501 S-HTTP-02) | selesai | c4022aa |
| Baris owners.tsv hunk `CONTROLLER_ATTRS` di `crates/karat-desk/src/rest/mod.rs` (ORCH atas kebutuhan S16) | selesai | dbad63b |
| Endpoint bantu `crates/karat-desk/src/customize.rs` (5 method termasuk `rename_fieldname` DEV-49); controller `crates/karat-doc/src/custom/` (Custom Field, Property Setter, Customize Form `Ported`; DocType Link/Action/State `Plain`); `read/customize/helpers` oracle hidup vs Karat 24/24 lulus | kode masuk; skenario tulis menyusul | 753b969 |
| Hunk `CONTROLLER_ATTRS` (`Customize Form`, `no_value_attr`) di `rest/mod.rs`; skenario `read/customize/{fetch_doctypes,fetch_errors,perm_limited,meta_merged}` (self-check OE 5/5; OE vs Karat 4/5, `meta_merged` langkah 3 menunggu permintaan P1) | selesai | 6847edc |
| Skenario `write/customize/add_field_desk` dan `add_field_types` (37 fieldtype, default Data `10%` tersimpan `10%%` seperti upstream, Int `Big Int`); OE vs Karat lulus dengan dbdiff dan skema | selesai | 32a0c97 |
| Baris owners.tsv hunk `crates/karat-meta/src/sort.rs` (berkas tanpa pemilik, izin orchestrator) | selesai | 4618a89 |
| `sort.rs`: `idx` fieldname ganda di `field_order` mengikuti kemunculan terakhir (objek yang sama di upstream `_update_fields_based_on_order`) | selesai | 9e17618 |
| Skenario `write/customize/{unique_orphan,property_setters,doctype_properties,fieldtype_change,precision_quirk,validation_errors,remove_reset_trim}`; `add_field_types` dibangkitkan ulang dari payload pristine (sebelumnya memuat dua Custom Field `add_field_desk`); OE vs Karat 9/9 lulus (dbdiff, skema) | selesai | 7e6b4c0 |
| Skenario `write/customize/{links_actions_states,child_table}` (11 berkas lengkap, OE vs Karat 11/11 lulus); bagian customize `scenarios/write/dbdiff.yaml` (komentar: tanpa aturan, Permission Log dibandingkan utuh) | selesai | e1ab2c7 |
| Skenario `write/custom_field/{form,rename_fieldname}`, `write/property_setter/rest`, `desk/customize_form_open`; baris DEV-48 dan DEV-49 `docs/deviations.md`; `unique_orphan` diberi langkah akhir (P3). OE vs Karat 24 skenario S16+harness DDL: 22 lulus, `desk/customize_form_open` dan `read/customize/meta_merged` menunggu P1 | selesai | 881234e |
| `write/customize/{doctype_properties,property_setters}` dibangkitkan ulang dengan payload kumulatif (tidak lagi kembali ke pristine sekaligus, yang menghapus banyak Property Setter dan membanjiri antrean `delete_dynamic_links` OE); self-check OE dan OE vs Karat lulus | selesai | 470c0ae |
| Uji dua `AppState` `crates/karat-http/tests/customize_two_appstate.rs` (M5-D11 d, K-M5-24, K-M5-35): `save_customization`, Property Setter `on_update`/`on_trash`, Custom Field `on_update`/`on_trash` lewat HTTP proses A, proses B melihat meta baru tanpa restart; `trim_table` dan `updatedb` gagal 1059 sesudah ADD COLUMN membuat L1 `table_columns` B segar (G2B-3). Lulus di `karat_m5s16`, latensi B 56-147 ms (meta) dan 0-3 ms (skema) | selesai | 4615f78 |
| Agen lanjutan (16 Des 2026): baris S-DESK-08 `docs/stubs.md` (hanya label/Translation); cabang STUB autoincrement di `save_customization` dibuang karena tak tercapai (upstream `customize_form.py:save_customization` 238 mengabaikan nilai balik `doctype.py:validate_autoincrement_autoname`, yang untuk Customize Form melempar atau False); uji `tabel_properti_sesuai_upstream` 54 kunci (`customize_form.py` 791-846). `karat-doc --lib custom::` 12/12, `KARAT_STUB_GATE=M4 stub_registry` tanpa galat S-DESK-08 (sisa galat milik S17/S19/S20) | selesai | feb95fa |
| Spec `e2e/tests/desk-customize.spec.ts` (acceptance 1 a-e, `@M5`; a-d `requireRestoredRun`, e selalu) dan `e2e/tests/desk-custom-field.spec.ts` (form Custom Field, Rename Fieldname W9, `@M5`). Karat dua proses (A 19316, B 19416, worker redis, DB `karat_m5s16` dipulihkan): 3/3 lulus dua kali, log A/B/worker tanpa `Karat M1:`. Negatif e dibandingkan dengan oracle hidup (probe baca, kunci bersama): `getpage customize-form` 403 + dialog "Not permitted", `run_doc_method fetch_to_customize` 403 sama. Bug upstream `custom_field.js` `frm.reload()` (tidak ada di Form v16) diizinkan sebagai satu pageerror. Bukti OE menyusul (slot `oe` penuh) | Karat lulus; OE menyusul | e2022e1 |
| schema-noop atas DB E2E Karat sesudah spec (syarat selesai): `ROUNDTRIP_STAGE=S16 scripts/roundtrip.sh karat_m5s16 --copy` (log `target/roundtrip/s16-noop/`): `schema-noop.json` = `noop_checked` 335, `ddl` [], `errors` [] (**lulus**, termasuk enam kolom Custom Field buatan spec dan satu kolom hasil `rename_column`); migrate tanpa perubahan skema (7.463 baris), `get_doc` 99 tanpa galat. Status skrip GAGAL hanya di langkah 1 (skema dibanding oracle hidup yang tidak memuat kolom spec: tepat enam kolom `custom_e2e_*`), sama dengan S12. Hunk `CONTROLLER_ATTRS` `rest/mod.rs` dirapikan rustfmt (`cargo fmt --all --check` gagal di hunk S16 6847edc) | selesai | 8c80816 |
| Agen lanjutan kedua (18 Des 2026): uji dua `AppState` DEV-48 `crates/karat-http/tests/customize_two_appstate_perm.rs` (K-M5-35, U5 K3): System Manager di A memberi KT User `read` Customize Form lewat `permission_manager.add` (`permissions.py:add_permission` -> `setup_custom_perms`), B melihat izin baru (`fetch_to_customize` 403 -> 200); `save_customization` (A dan B), `reset_to_defaults`, `reset_layout`, `trim_table` oleh `user_limited` 403 `PermissionError` sebelum langkah pertama dengan keadaan yang membuat upstream menulis (Property Setter label `code` kembali ke nilai DocField, Property Setter `field_order`, kolom yatim tetap ada); `permission_manager.reset` di A -> B kembali 403. Lulus di `karat_m5s16` (HEAD `f06ef77` + berkas ini, latensi izin A -> B 177-322 ms dan 80-130 ms). Uji negatif: `require_write` dikosongkan sementara -> gagal di `save_customization di B` (200 "KT Customize updated", perilaku upstream). Pembersihan kini juga membuang Comment `Deleted` Custom DocPerm dari `permission_manager.reset`; sisa sesudah uji hanya `tabUser.last_active`/`last_ip` (auth token) | selesai | cd999cd |
| Bukti OE spec acceptance 1: `watchErrors` di `desk-customize.spec.ts` dan `desk-custom-field.spec.ts` mengizinkan galat console `Error connecting to socket.io: xhr poll error` hanya bila `E2E_TARGET_KIND=oe` (Desk OE mencoba socket.io satu origin; pola `desk-user-role.spec.ts`, `error-log.spec.ts`). OE s16 (`serve` + `worker` + `socketio`, DB `karat_m5s16_oe` dipulihkan ke pristine, `TARGET=oracle E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:19716`): 3/3 lulus dua kali (36 dan 35 detik), penjaga counter oracle hidup tidak bergeser. Karat dua proses (biner HEAD `cd999cd`, A 19316, B 19416, worker redis, `karat_m5s16` dipulihkan): 3/3 lulus dua kali, log A/B/worker tanpa `Karat M1:`, B melayani 8 `getdoctype` | selesai | 1dd339d |
| Bukti ulang dengan biner HEAD `cd999cd`: self-check OE 24 skenario S16 + harness DDL 24/24 (260 PASS); OE vs Karat 22/24 (256 PASS, 2 DEV-49, 2 FAIL = P1 `__unsaved` Single, permintaan ke S17 belum masuk); `write/harness/ddl_index`, `ddl_modify`, `ddl_reset`, `ddl_reset_after` lulus. schema-noop ulang atas `karat_m5s16` sesudah dua run spec (`target/roundtrip/s16-noop-2/`): `noop_checked` 335, `ddl` [], `errors` [], migrate tanpa perubahan skema (7.463 baris), `get_doc` 99 tanpa galat; langkah 1 beda hanya enam kolom `custom_e2e_*` buatan spec. Baris DEV-48 menyebut uji integrasi `customize_two_appstate_perm.rs`. Handoff bagian 1-3 (termasuk daftar dan prosedur jendela G3), Registri, Notice, Upstream map, Ukuran, Lingkungan (probe dan catatan B3/B5 review G2 4.4) | selesai | 802e6a4 |
| Cek akhir di worktree `target/wt-s16` pada HEAD `802e6a4`: `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo deny check` "advisories ok, bans ok, licenses ok, sources ok"; `karat-difftest --check` 0; `cargo fmt --all --check` gagal hanya di `crates/karat-difftest/src/main.rs:1032` dan `:2054` (`myisam_line`, G2-fix-c `f06ef77`, bukan S16). `cargo test --workspace --no-fail-fast` dengan `KARAT_TEST_SITES`/`KARAT_SITES` `var/sites-karat_m5s16` (dipulihkan) dan `KARAT_TEST_REDIS` 6320: 93 target lulus (termasuk `customize_two_appstate`, `customize_two_appstate_perm`, `custom::` 12, `tidak_ada_ddl_di_luar_sql_ddl`), 4 gagal di luar S16 yang sama dengan cek akhir G2-fix: `karat-cli --test oracle_methods` (urutan register `karat_jobs::manifest`, S20), `stub_registry` `registri_dan_kode_sinkron_dua_arah` (lokasi S17/S19/S20, tanpa S-DESK-08), `karat-doc --test d4_paths` (`comment_bertindak`, `controller_internal_onload`: Comment Ported S19), `karat-meta --test dbutil_db` (`System Settings.modified`/urutan `enable_scheduler` sesudah uji S20 `dev_smoke` di DB yang sama). Koreksi teks jendela G3 (`fetch_doctypes` hanya `isolation: reset`) | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S16: commit terakhirmu `8c80816`. Perubahan belum di-commit milik pendahulumu di
tree utama: `e2e/tests/desk-customize.spec.ts`, `e2e/tests/desk-custom-field.spec.ts` (diubah), dan berkas baru
`crates/karat-http/tests/customize_two_appstate_perm.rs`. Periksa, uji, lalu commit. Lingkungan: worktree
`target/wt-s16`, DB `karat_m5s16`, `karat_m5s16_oe`, `karat_m5s16_pristine`, direktori OE `target/oe/s16` (OE sudah berhenti).

## Permintaan ke tahap lain dan ORCH

- **P1 (S17, pemilik `crates/karat-doc/src/defaults.rs`)**: `make_new_doc` memasang `__unsaved: 1` hanya bila bukan
  Single (`if !meta.issingle()`), padahal upstream `frappe/model/create_new.py:make_new_doc` memeriksa
  `getattr(doc.meta, "issingle", False)` atas `doc = doc.get_valid_dict(...)` yang berupa `_dict`: `doc.meta` = None,
  jadi `__unsaved = 1` selalu dipasang, juga untuk Single. Terlihat di `getdoc` Single tanpa baris `tabSingles`
  (`model/document.py:load_from_db` -> `frappe.new_doc(as_dict=True)`), mis. `getdoc Customize Form` (OE: `__unsaved: 1`,
  Karat: tidak ada). Mohon hapus syarat itu; `read/customize/meta_merged` langkah 3 gagal di Karat sampai itu masuk.
- **P2 (pemilik `crates/karat-desk/src/rest/mod.rs` `getattr_whitelisted`)**: `AttributeError` atribut dokumen yang
  tidak ada belum memuat saran CPython `. Did you mean: '<kandidat>'?` atas `dir(doc)` (OE: `nope_method` ->
  `'run_method'`). Berlaku untuk semua kelas controller, bukan hanya Customize Form; skenario S16 memakai nama tanpa
  kandidat (`nope`, sama dengan `write/api/run_doc_method`).
- **P3 (G2-fix-c, pemilik `crates/karat-difftest/src/runner.rs`)**: `DdlSnapshot::finish` membaca isi "sebelum" dari
  pristine hanya untuk tabel di `SchemaReport.tables` (skema akhir beda pristine). Tabel yang di-ALTER lalu kembali
  ke skema pristine selama skenario (ADD COLUMN + `trim_table`, ADD/DROP UNIQUE) dibaca lewat snapshot lama dan dbdiff
  isi gagal `1412 Table definition has changed` di kedua sisi (deterministik di `write/customize/unique_orphan` tanpa
  langkah akhir). Usul: tabel yang `CREATE_TIME`/definisinya berubah sejak `begin`, atau yang membalas 1412, dibaca
  "sebelum"-nya dari pristine (sisi baru saja di-reset). Sampai itu masuk, `unique_orphan` menambah satu Custom Field
  di langkah akhir supaya `tabKT Customize` tercatat ber-DDL.

Status 18 Des 2026 (agen lanjutan kedua): P1 belum masuk (`defaults.rs:make_new_doc` masih `if !meta.issingle()`;
upstream `create_new.py:make_new_doc` 44-45 memeriksa `doc.meta` atas `_dict` hasil `get_valid_dict` yang selalu None);
dua langkah P1 tetap gagal di OE vs Karat. P2 dan P3 belum masuk (P3: `DdlSnapshot` di `runner.rs` belum membaca
"sebelum" dari pristine untuk tabel yang kembali ke skema pristine; `unique_orphan` tetap memakai langkah akhir). ORCH
(G3/S24): usulan baris `docs/upstream-map.md` di bagian "Upstream map", teks baris multi-tahap di bagian "Registri".

Status 18 Des 2026 (ORCH pra-G3, [decisions.md](decisions.md) K-M5-44 dan K-M5-45): **P1 masuk `849aa3e` (K-M5-44)**:
`make_new_doc` memasang `__unsaved: 1` juga untuk Single; `read/customize/meta_merged` langkah 3 dan
`desk/customize_form_open` langkah 2 kini lulus OE vs Karat, dan `meta_merged` juga lulus terhadap oracle hidup. P2 dan
P3 dirute K-M5-45 (c) dan (d) (G3-fix atau gelombang 4; G3 memperlakukannya sebagai isu terbuka yang sudah dirute).
Temuan ORCH pra-G3 untuk G3: `write/customize/validation_errors` langkah 18 (dbdiff isi) gagal OE vs Karat di biner
sebelum dan sesudah K-M5-44 karena urutan baris `tabComment`/`tabDeleted Document` dua Custom Field yang dihapus
(`customize_form.py:delete_custom_fields` mengiterasi `set` Python, urutan hash per proses; Karat urutan meta), jadi
hasil oracle tidak stabil antar-run.

## 1. Antarmuka nyata

Semua di HEAD `1dd339d` (nama, urutan argumen, tipe kembali). Padanan upstream di komentar dok tiap item.

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `karat_doc::custom::register(reg: &mut ControllerRegistry)` (Custom Field, Property Setter, Customize Form `Ported`; DocType Link/Action/State `Plain`) | `crates/karat-doc/src/custom/mod.rs` | dipanggil dari `ControllerRegistry::builtin` (baris registrasi S16 di `controller.rs`) |
| `custom_field::{DOCTYPE, EVENTS, RESTRICTED, CustomFieldController, register, supports_translation(fieldtype) -> bool, fieldname_from_label(label) -> String, normalize_fieldname(fieldname) -> String, set_fieldname(ctx, doc: &mut Document) -> FrappeResult<()>, allow_fieldtype_change(old, new) -> bool, scrub(txt) -> String, keep_alnum_underscore(s) -> String}` | `crates/karat-doc/src/custom/custom_field.rs` | `custom_field.py` `autoname`/`set_fieldname` (predikat Unicode S13, `restricted`), `before_insert`, `validate`, `on_update` (`validate_fields_for_doctype`, `clear_cache`, `updatedb`), `on_trash` (kolom tidak di-drop), `perm_log_options` |
| `custom_field::create_custom_field(ctx, doctype: &str, df: IndexMap<String, Value>, ignore_validate: bool, is_system_generated: bool) -> FrappeResult<Option<DocState>>` | idem | `custom_field.py:create_custom_field` 305-325 (None bila field sudah ada) |
| `custom_field::rename_fieldname(ctx, custom_field: &str, fieldname: &str) -> FrappeResult<()>` | idem | `custom_field.py:rename_fieldname` 405-437 + `_update_fieldname_references`; DEV-49 `validate_column_name` sebelum `rename_column` |
| `property_setter::{DOCTYPE, EVENTS, NOT_ALLOWED_FIELDTYPE_CHANGE, ValidateFieldsFlag(pub bool), PropertySetterController, register, ps_name(doc_type, field, row, prop: Option<&Value>) -> String, validate_fieldtype_change(ctx, doc: &Document) -> FrappeResult<()>}` | `crates/karat-doc/src/custom/property_setter.rs` | `property_setter.py` `autoname`, `validate`, `on_update` (validasi per setter, urutan `docfield_properties`), `on_trash`, `get_permission_log_options` (manifest `perm_log: true`) |
| `property_setter::PsFilters { doc_type, property, field_name, row_name, doctype_or_field }` + `PsFilters::doctype(dt)`, `delete_property_setter(ctx, &PsFilters) -> FrappeResult<()>` | idem | `property_setter.py:delete_property_setter` -> `_delete_property_setters` (hanya nilai truthy masuk filter, `delete(ignore_permissions, force)`) |
| `property_setter::MakePs { doctype, doctype_or_field, fieldname, row_name, property, value, property_type, ignore_validate, validate_fields_for_doctype, is_system_generated, module }` + `MakePs::new(doctype, property, value)`, `make_property_setter(ctx, MakePs) -> FrappeResult<()>` | idem | `frappe/__init__.py:make_property_setter` 1207-1260 (izin `create` Property Setter user sekarang, tanpa `ignore_permissions`) |
| `customize_form::{DOCTYPE, FIELD_DOCTYPE, EVENTS, REBUILD_FOR_DOCTYPE, DOCTYPE_PROPERTIES, DOCFIELD_PROPERTIES, DOCTYPE_LINK_PROPERTIES, DOCTYPE_ACTION_PROPERTIES, DOCTYPE_STATE_PROPERTIES, ALLOWED_FIELDTYPE_CHANGE, ALLOWED_OPTIONS_CHANGE, CustomizeFormController, register, py_json_dumps(&Json) -> String}` | `crates/karat-doc/src/custom/customize_form.rs` | tabel properti = `customize_form.py` 791-846 (uji `tabel_properti_sesuai_upstream`, 54 kunci) |
| `customize_form::fetch_to_customize(ctx, st: &mut DocState) -> FrappeResult<()>`, `save_customization(ctx, st: &mut DocState) -> FrappeResult<()>`; method dokumen `fetch_to_customize`, `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table` lewat `run_doc_method` | idem | DEV-48: empat method yang menulis `require_write` (`write` Customize Form) sebelum langkah pertama; `on_update` membuang `tabSingles`/`tabCustomize Form Field`; `rebuild_for_doctype` lewat antrean (S9) |
| `karat_desk::customize::{CUSTOM_FIELD, CUSTOMIZE_FORM, DOCTYPE, register(reg: &mut Registry)}`: `frappe.core.doctype.doctype.doctype.get_row_size_utilization`, `frappe.custom.doctype.custom_field.custom_field.{get_fields_label, rename_fieldname}`, `frappe.custom.doctype.customize_form.customize_form.{get_orphaned_columns, get_link_filters_from_doc_without_customisations}` | `crates/karat-desk/src/customize.rs` | `get_fields_label` dan `get_link_filters_from_doc_without_customisations` tanpa cek izin (U5 K9 tiru); `rename_fieldname` POST + `only_for` System Manager |
| `CONTROLLER_ATTRS` baris `("Customize Form", no_value_attr)` | `crates/karat-desk/src/rest/mod.rs` (hunk S16) | `run_doc_method`/`controller_attr` Customize Form (S-HTTP-21) |
| `idx` field ber-fieldname ganda di `field_order` mengikuti kemunculan terakhir | `crates/karat-meta/src/sort.rs` (hunk S16) | `_update_fields_based_on_order` (objek yang sama di upstream) |

Pemanggil pertama `karat_meta::cache::clear_doctype_cache` di jalur tulis (C14, M5-D11 d, K-M5-24): `on_update`/`on_trash`
Custom Field dan Property Setter serta `save_customization` (lewat `custom::clear_cache_for`, padanan
`frappe.clear_cache(doctype=dt)`). Jalur DDL S16 hanya lewat `karat_db::schema::sql_ddl`/fungsi schema yang memakainya
(`updatedb`, `trim_table`/`drop_columns`, `rename_column`); pemindai G2B-2 `tidak_ada_ddl_di_luar_sql_ddl` lulus.

## 2. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-doc --lib custom::        # 12 uji murni: fieldname/scrub, ps_name, tabel properti 54 kunci
# Uji DB (DB pribadi, KARAT_DB_MAX_CONNECTIONS=4): DB dari snapshot v5, lalu
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s16 cargo test -p karat-http --test customize_two_appstate      # M5-D11 d
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s16 cargo test -p karat-http --test customize_two_appstate_perm # DEV-48
```

Keduanya melakukan DDL atas `tabKT Customize` (hanya DB tahap atau CI) dan membersihkan jejaknya sendiri; sisa
`customize_two_appstate_perm` hanya `tabUser.last_active`/`last_ip` (auth token). Pulihkan DB lewat
`karat-difftest reset-db --admin-db mysql://root:karat-oracle@127.0.0.1:3320 --target karat_m5s16 --pristine
karat_m5s16_pristine` (pristine dari `ensure_pristine_db`, cocok `fixtures/pristine-v5.sums`).

Skenario terhadap OE (prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"): `serve` + `worker` +
`socketio` (`SANDBOX_STAGE=s16 SANDBOX_DB=karat_m5s16_oe SANDBOX_HTTP_PORT=19716 SANDBOX_REDIS_PORT=19816
SANDBOX_SOCKETIO_PORT=19916`), Karat pribadi `karat serve` 19316 + `karat worker` (`KARAT_JOBS_BACKEND=redis`,
`rebuild_for_doctype` dan `delete_dynamic_links` lewat antrean). Env runner: hasil `serve` (`DIFFTEST_ORACLE_*`),
`DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:19916`, `DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s16_pristine
DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 DIFFTEST_KARAT_SITES=var/sites-karat_m5s16
DIFFTEST_KARAT_URL=http://127.0.0.1:19316 DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s16`.

```sh
S16="--only write/customize/ --only read/customize/ --only write/custom_field/ --only write/property_setter/ \
  --only write/harness/ddl_ --only-exact desk/customize_form_open"
karat-difftest --self-check $S16      # OE vs OE: 24/24, 260 PASS (161 detik)
karat-difftest $S16                   # OE vs Karat: 22/24, 256 PASS, 2 DEV-49, 2 FAIL P1 (123 detik)
```

Spec acceptance 1:

```sh
# OE (Desk OE: socket.io satu origin 404, galat console itu diizinkan hanya untuk E2E_TARGET_KIND=oe):
cd e2e && ../scripts/res-lock.sh run playwright -- env TARGET=oracle E2E_TARGET_KIND=oe \
  ORACLE_URL=http://oracle.localhost:19716 npx playwright test --project=desk tests/desk-customize.spec.ts \
  tests/desk-custom-field.spec.ts
# Karat dua proses (A 19316, B 19416, worker), DB pribadi dipulihkan:
cd e2e && ../scripts/res-lock.sh run playwright -- env TARGET=karat KARAT_URL=http://karat.localhost:19316 \
  KARAT_URL_B=http://karat.localhost:19416 E2E_KARAT_DB=karat_m5s16 npx playwright test --project=desk \
  tests/desk-customize.spec.ts tests/desk-custom-field.spec.ts
# schema-noop atas DB E2E Karat sesudah spec:
ROUNDTRIP_STAGE=S16 ROUNDTRIP_SITES=var/sites-karat_m5s16 scripts/roundtrip.sh karat_m5s16 --copy
```

`roundtrip.sh` keluar 1 hanya di langkah 1 (skema dibanding oracle hidup yang tidak memuat kolom `custom_e2e_*` buatan
spec); syarat selesai dibaca dari `schema-noop.json` (`ddl` [] dan `errors` []), migrate tanpa perubahan skema, dan
`get_doc` tanpa galat.

## 3. Skenario

Bukti terakhir 18 Des 2026 dengan biner HEAD `cd999cd` (OE s16, worker dan socket.io OE hidup; kedua DB dipulihkan
runner per skenario `reset`). Kolom "OE vs Karat" = langkah lulus/total.

| Skenario | Self-check OE | OE vs Karat | Catatan |
| --- | --- | --- | --- |
| `read/customize/fetch_doctypes` | lulus | 8/8 | `fetch_to_customize` (`load_properties`: properti DocType, baris `fields`, links/actions/states) atas DocType fixture |
| `read/customize/fetch_errors` | lulus | 14/14 | DocType inti dan Single ditolak, tanpa `doc_type`, DocType tidak ada, method tulis tanpa `doc_type`, method tidak ada 500 (tiruan) |
| `read/customize/perm_limited` | lulus | 12/12 | user_limited tanpa `read`: `getdoc` dan method Customize Form 403 di kedua sisi; user_sysmgr boleh |
| `read/customize/helpers` | lulus (juga oracle hidup 24/24, c4022aa) | 24/24 | lima endpoint bantu; 500 tiruan `get_row_size_utilization` tanpa argumen, `get_orphaned_columns` Single/DocType tidak ada, IndexError link filter |
| `read/customize/meta_merged` | lulus | 4/5 | langkah 3 `getdoc Customize Form` (Single kosong): `__unsaved` hanya di oracle, **P1** (S17) |
| `desk/customize_form_open` | lulus | 7/8 | langkah 2 sama dengan di atas, **P1** |
| `write/customize/add_field_desk` | lulus | 8/8 | acceptance 1 lewat API: field baru, DDL, getdoctype, dokumen menyimpan nilai |
| `write/customize/add_field_types` | lulus | 7/7 | 37 fieldtype, default Data `10%` tersimpan `10%%`, Int `Big Int` |
| `write/customize/child_table` | lulus | 11/11 | Customize Form atas child DocType |
| `write/customize/doctype_properties` | lulus | 9/9 | properti DocType kumulatif; `email_append_to` tanpa field email 500 (tiruan) |
| `write/customize/fieldtype_change` | lulus | 10/10 | `allowed_fieldtype_change`; Small Text -> Data atas isi 175 karakter 500 (tiruan) |
| `write/customize/links_actions_states` | lulus | 9/9 | link/action/state custom |
| `write/customize/precision_quirk` | lulus | 11/11 | presisi tanpa DDL (ditiru); `length` turun ke 150 AttributeError 500 (tiruan) |
| `write/customize/property_setters` | lulus | 9/9 | Property Setter DocField kumulatif |
| `write/customize/remove_reset_trim` | lulus | 11/11 | hapus field custom, `reset_to_defaults`, `reset_layout`, `trim_table` |
| `write/customize/unique_orphan` | lulus | 14/14 | UNIQUE/1062, kolom yatim; langkah akhir menambah Custom Field (P3) |
| `write/customize/validation_errors` | lulus | 19/19 | `allow_property_change` (msgprint, properti dilewati), validasi Custom Field dan `validate_fields_for_doctype`, properti DocType; tanpa sisa (rollback) |
| `write/custom_field/form` | lulus | 14/14 | form Custom Field `savedocs` (W8), hapus (kolom tetap), `get_orphaned_columns` |
| `write/custom_field/rename_fieldname` | lulus | 13/13 + 2 DEV-49 | nama berspasi: oracle 200 + kolom `custom e2e ikut!`, Karat 417 |
| `write/property_setter/rest` | lulus | 17/17 | REST Property Setter insert/update/delete, Permission Log |
| `write/harness/ddl_index`, `ddl_modify`, `ddl_reset`, `ddl_reset_after` (S2) | lulus | 5/5, 6/6, 7/7, 5/5 | dulu D-4 501 di Karat, kini lulus |
| `e2e/tests/desk-customize.spec.ts` (a-d, e) | - | OE 2/2 dua kali; Karat dua proses 2/2 dua kali | oracle hidup: e saja (probe baca, e2022e1); a-d jendela G3 |
| `e2e/tests/desk-custom-field.spec.ts` | - | OE 1/1 dua kali; Karat 1/1 dua kali | oracle hidup: jendela G3 |

Semua skenario `write/`, `desk/`, dan `ddl: true` S16 tidak pernah dijalankan ke oracle hidup. Ringkasan run OE vs
Karat: 5xx tiruan oracle 8 (semua di sisi oracle juga), 501 Karat 0, 5xx khusus Karat 0.

### Untuk jendela G3 (skenario dan spec S16)

Daftar: `read/customize/{fetch_errors,perm_limited}` dan `desk/customize_form_open` (`isolation: reset` + `ddl: true`),
`read/customize/fetch_doctypes` (`isolation: reset`; `step_risks` menganggap setiap `run_doc_method` Customize Form
tulisan, walau tidak ada tulisan nyata), `read/customize/{helpers,meta_merged}` (shared, baca; boleh oracle hidup di bawah kunci bersama, `helpers`
sudah 24/24 di `c4022aa`, ikut dijalankan supaya bukti satu run), `write/customize/*` (11, `ddl: true`, `reset`),
`write/custom_field/{form,rename_fieldname}`, `write/property_setter/rest`, `write/harness/{ddl_index,ddl_modify,
ddl_reset,ddl_reset_after}`, dan tes a-d `desk-customize.spec.ts` serta `desk-custom-field.spec.ts` (DDL atas
`tabKT Customize` oracle: run berpemulihan). Perkiraan dari waktu OE: self-check oracle ±3 menit, oracle vs Karat ±2,5
menit (reset 44 kali), spec ±1 menit; total ±7 menit di luar pemulihan oracle gerbang.

```sh
source scripts/harness.sh
oracle_window_begin G3-wave3            # atau ambil alih jendela gerbang yang sedang berjalan
export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
S16="--only write/customize/ --only read/customize/ --only write/custom_field/ --only write/property_setter/ \
  --only write/harness/ddl_ --only-exact desk/customize_form_open"
# 1. Self-check oracle (worker oracle hidup; reset sadar-skema mengembalikan kolom tabKT Customize):
DIFFTEST_RESET=all karat-difftest --self-check $S16
# 2. Oracle vs Karat gerbang (+ `karat worker`, KARAT_JOBS_BACKEND=redis):
DIFFTEST_RESET=all karat-difftest $S16
# 3. Spec acceptance 1 di run berpemulihan (TARGET=oracle, token jendela aktif):
scripts/e2e-oracle-local.sh tests/desk-customize.spec.ts tests/desk-custom-field.spec.ts --project desk
# 4. Pemulihan oracle (Custom Field e2e- dan kolom custom_e2e_* di tabKT Customize, Property Setter, Permission Log,
#    Version, Deleted Document dari spec): restore_oracle + verify-v5 + counters --compare, lalu oracle_dirty_clear
#    dan oracle_window_end.
```

Yang diharapkan: semua lulus (langkah P1 `read/customize/meta_merged` langkah 3 dan `desk/customize_form_open` langkah
2 lulus sejak `849aa3e`, K-M5-44; `write/customize/validation_errors` langkah 18 bisa gagal karena urutan `set`
upstream, lihat status 18 Des di bagian permintaan); dua langkah DEV-49 `write/custom_field/rename_fieldname` bertanda
`deviation`. Bila self-check oracle gagal karena selisih nyata, skenario diperbaiki lewat `-s S16` atau G3, bukan
dilonggarkan.

## Registri

Baris milik S16 sendiri: S-DESK-08 (`feb95fa`; komentar `STUB S-DESK-08` di `customize_form.rs:fetch_to_customize`
dan `save_customization`, sinkron), DEV-48 dan DEV-49 (`881234e`, DEV-48 diperbarui dengan uji integrasi
`customize_two_appstate_perm.rs` di commit ini). `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry`
pada HEAD `1dd339d` tidak memuat galat S16 (sisa galat milik S17/S19/S20 dan aturan 7 ADR 0003).

Untuk agen gerbang G3 (baris multi-tahap M5-D19 b, M5-D22 a):

- **S-DOC-12**: Custom Field, Property Setter, Customize Form keluar dari daftar `Unported` (controller `Ported`,
  `753b969`); DocType Link, DocType Action, DocType State `Plain`. Hapus DocType `DocType` (yang menyeret Custom
  Field, `delete_controllers`, DDL) tetap D-4 dan bukan jalur S16.
- **S-HTTP-21**: method dokumen Customize Form lewat `run_doc_method` nyata (`fetch_to_customize`,
  `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table`), `controller_attr` atribut bukan method =
  `no_value_attr` (`CONTROLLER_ATTRS`).
- **S-HTTP-02** (sapuan method): kini ada `frappe.core.doctype.doctype.doctype.get_row_size_utilization`,
  `frappe.custom.doctype.custom_field.custom_field.{get_fields_label, rename_fieldname}`,
  `frappe.custom.doctype.customize_form.customize_form.{get_orphaned_columns,
  get_link_filters_from_doc_without_customisations}`.
- **S-META-10**: tidak berubah (Custom Field atas DocType yang tabelnya belum ada tetap D-4 di `updatedb`).

## Notice

Tidak ada dependency baru dan tidak ada kode pihak ketiga baru. Semua port berasal dari Frappe Framework (MIT, sudah
di `THIRD_PARTY_NOTICES.md`): `frappe/custom/doctype/{custom_field,property_setter,customize_form}/*.py`,
`frappe/__init__.py:make_property_setter`, `frappe/core/doctype/doctype/doctype.py:get_row_size_utilization`.

## Upstream map

Usulan baris `docs/upstream-map.md` (bukan path S16; untuk pemilik dokumen di G3/S24):

| Upstream | Karat |
| --- | --- |
| `frappe/custom/doctype/custom_field/custom_field.py` (`CustomField`, `create_custom_field`, `get_fields_label`, `rename_fieldname`, `_update_fieldname_references`) | `crates/karat-doc/src/custom/custom_field.rs`, `crates/karat-desk/src/customize.rs` |
| `frappe/custom/doctype/property_setter/property_setter.py`, `frappe/__init__.py:make_property_setter` | `crates/karat-doc/src/custom/property_setter.rs` |
| `frappe/custom/doctype/customize_form/customize_form.py` (`CustomizeForm`, `get_orphaned_columns`, `get_link_filters_from_doc_without_customisations`, tabel properti) | `crates/karat-doc/src/custom/customize_form.rs`, `crates/karat-desk/src/customize.rs` |
| `frappe/core/doctype/doctype/doctype.py:get_row_size_utilization` | `crates/karat-desk/src/customize.rs` |
| `frappe/model/meta.py:Meta._update_fields_based_on_order` (fieldname ganda) | `crates/karat-meta/src/sort.rs` |

## Ukuran dibanding plan bagian 8

Plan: kode 1.800–2.400 baris, uji 900–1.200, ±19 skenario + 2 spec. Nyata: kode 2.586 baris (`custom/*.rs` 2.381 tanpa
modul uji, `customize.rs` 205; ditambah hunk `rest/mod.rs`, `sort.rs`, `controller.rs`), +8% di atas batas atas karena
tabel properti dan cabang `save_customization` per properti ditiru apa adanya. Uji 1.166 baris (modul uji 212, uji dua
`AppState` 954). Skenario 20 berkas (2.943 baris YAML) + 4 skenario harness S2 yang kini lulus; spec 2 berkas (454
baris).

## Lingkungan

- Mulai 15 Des 2026 malam dari HEAD `bfa4c8b`, tree bersih; `res-lock.sh status` semua slot bebas, MemAvailable ±9,5
  GiB, swap-in 0; `df -h /` 11 GB bebas, `/home` 79 GB bebas.
- Agen lanjutan kedua (18 Des 2026 13.41 WIB, HEAD `f06ef77`, host up 2 hari 21 jam: bukan reboot): tidak ada proses,
  container, atau penahan res-lock milik S16; worktree `target/wt-s16` dimajukan ke HEAD (`git checkout --detach`),
  DB `karat_m5s16` dan `karat_m5s16_oe` dipulihkan dari `karat_m5s16_pristine` (cocok `pristine-v5.sums`). OE s16 lewat
  `oracle-sandbox.sh` (slot `oe` 1), Karat 19316/19416 + worker dari salinan biner di scratch. `df -h /` 9,9 GB bebas
  (di bawah ±11 GB awal gelombang, di atas ambang 8 GB), `/home` 57 GB bebas, MemAvailable ±9 GiB.
- Probe B3 (review G2 4.4) di DB `karat_m5s16` (tabel sementara `tmp_s16_b3`, di-DROP): galat yang terjadi **sebelum**
  commit implisit DDL (baris transaksi terbuka hilang saat sesi putus) hanya 1064 (sintaks) dan 1059 nama kolom > 64;
  1059 nama index, 1067, 1060, 1054 terjadi sesudah commit implisit. Jalur DDL S16 tidak mencapai keduanya: fieldname
  lewat `validate_column_name` dan `check_fieldname_length` (`validate_fields_for_doctype` sebelum `updatedb`), tipe
  dari `type_map`, default ter-escape; `rename_fieldname` dengan nama > 64 karakter memang mencapai 1059 parse, tetapi
  method itu belum menulis apa pun dan belum mengantrekan item after-commit sebelum `rename_column`. Antrean after-commit di jalur DDL
  S16 hanya berisi invalidasi Redis, enqueue (`rebuild_for_doctype`, `delete_dynamic_links`), dan realtime, tanpa
  tulisan DB, sehingga `BEGIN` sesudah DDL gagal tidak meng-commit apa pun yang di upstream di-rollback. B5: jalur S16
  tidak memakai state sesi (tanpa `SET SESSION`, tabel sementara, `GET_LOCK`, `FOR UPDATE`), jadi DDL di koneksi pool
  lain tidak terlihat. Catatan untuk S21 (pemilik `tx.rs`): pemanggil DDL baru dengan callback after-commit yang menulis
  DB perlu dinilai ulang.
