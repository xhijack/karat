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
| Bukti OE spec acceptance 1: `watchErrors` di `desk-customize.spec.ts` dan `desk-custom-field.spec.ts` mengizinkan galat console `Error connecting to socket.io: xhr poll error` hanya bila `E2E_TARGET_KIND=oe` (Desk OE mencoba socket.io satu origin; pola `desk-user-role.spec.ts`, `error-log.spec.ts`). OE s16 (`serve` + `worker` + `socketio`, DB `karat_m5s16_oe` dipulihkan ke pristine, `TARGET=oracle E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:19716`): 3/3 lulus dua kali (36 dan 35 detik), penjaga counter oracle hidup tidak bergeser. Karat dua proses (biner HEAD `cd999cd`, A 19316, B 19416, worker redis, `karat_m5s16` dipulihkan): 3/3 lulus dua kali, log A/B/worker tanpa `Karat M1:`, B melayani 8 `getdoctype` | selesai | (commit ini) |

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

## 1. Antarmuka nyata

(diisi selama tahap)

## 2. Cara uji

(diisi selama tahap)

## 3. Skenario

(diisi selama tahap)

## Registri

(diisi selama tahap)

## Notice

(diisi selama tahap)

## Upstream map

(diisi selama tahap)

## Ukuran dibanding plan bagian 8

(diisi selama tahap)

## Lingkungan

- Mulai 15 Des 2026 malam dari HEAD `bfa4c8b`, tree bersih; `res-lock.sh status` semua slot bebas, MemAvailable ±9,5
  GiB, swap-in 0; `df -h /` 11 GB bebas, `/home` 79 GB bebas.
