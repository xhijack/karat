# Serah terima S14: registri stub, pipeline, dan web block (gelombang 3)

Tahap S14 rencana M4 (`docs/m4/plan.md` bagian 3.2 "S14"), port 18314, DB `karat_m4s14`. Mulai 12 Des 2026 14:52 WIB
(07:52Z).

## Progres

Selesai dan di-commit (semua lewat `scripts/commit-own.sh -s S14`, kecuali disebut lain):

| Butir | Commit | Catatan |
| --- | --- | --- |
| Temuan review G2 A-3 (tabel ADR 0003 S-WWW-10, S-BOOT-26) | `fc096f2` | Status "baris dihapus S7 (`c4d1eb2`)" |
| Temuan review G2 C-5 (batas body `upload_file`) | `36bdcf5` | `pipeline.rs:max_content_length` |
| H10 `stub_registry` aturan 7–9, `KARAT_STUB_REPORT` | `27a3979` | Tegas bila gerbang ≥ M4 |
| Jangkar kolom "Dihapus di" 33 baris, kelas, pengecualian U4b, pembukaan registri, ADR 0003 | `d671709` | K-G1-6 diputuskan (bagian "Keputusan") |
| `todo_registry` (M4-D23 a) | `2283d2b` | Nol pelanggaran di HEAD |
| `owners.tsv` path skenario baru S14 | `11e7e95` (`-s ORCH`) | Lihat "Isu terbuka" butir 1 |
| S-HTTP-13 dipecah: CORS di-port, `monitor`/logger/replica D-4 | `519b1c1` | Skenario `www/cors_well_known` |
| S-HTTP-08 di-port (`log_api_requests`), baris dihapus | `0eba7fe` | Tanpa skenario (tidak teramati HTTP/DB) |
| Ekor S-MISC-01 (`ref_doctype` NULL) | `8cfc04a` | Uji DB Karat-only |
| S-PERM-01: hook Notification Settings dan Event (`hooks/misc.rs`) | `a944763` | Skenario `read/perm/hooks_misc{,_admin}` |
| Handoff (progres, keputusan, registri) | `0176466` | |
| U4a: `web_block` Standard Footer + port BeautifulSoup + `modify_header_footer_items` | `418143e` | Lihat bagian "U4a" |
| G4 `crates/karat-doc/tests/d4_paths.rs` (29 uji DB Karat-only fail-closed) | `dbf64e9` | Agen lanjutan S14; inventaris 57 titik di bagian "G4" |

Belum:

- **Titik panggil S-WWW-04** di `crates/karat-desk/src/www/settings.rs` (bukan path S14): patch di bagian "U4a", untuk
  G3/ORCH.

Waktu: 12 Des 2026 14:52–15:58 WIB (±66 menit dinding sampai commit U4a). Baris produksi Rust (tanpa modul
`#[cfg(test)]`, `tests/`, data): `pipeline.rs` ±128, `cors.rs` 144, `hooks/misc.rs` 222, `hooks/mod.rs` 9,
`session_defaults.rs` 7, `www/env.rs` 1.005 (web block ±165, port BeautifulSoup ±840) = **±1.515**; uji di `src` ±1.100;
`stub_registry.rs` +703, `todo_registry.rs` +154, dan `d4_paths.rs` +665 (berkas uji, agen lanjutan; tanpa baris
produksi). Plan bagian 8: 1.200–1.600 produksi (aturan 7–9 ±300–600 dihitung produksi di plan, di sini berkas uji),
800–1.000 uji: produksi ±1,0× batas atas, uji ±2,6×.

## G4 (`crates/karat-doc/tests/d4_paths.rs`)

Dikerjakan agen lanjutan S14 (12 Des 2026 ±15:55–16:45 WIB): berkas uji dimulai agen lanjutan pertama (tidak
di-commit, 7 dari 28 uji gagal), lalu diperbaiki dan dilengkapi. 29 uji (`#[tokio::test]` DB dan dua `#[test]`), semua
memeriksa `ExcType::NotImplementedError`, status 501, awalan pesan `Karat M1: ` (teks yang dicetak baris log pipeline
dan dihitung H5), teks D-4 spesifik jalurnya, dan bila jalurnya menulis, bahwa tidak ada efek tersisa sebelum galat.
Transaksi request di-rollback saat `Ctx` di-drop; hanya `konfigurasi_aktif` meng-commit baris Notification/Milestone
Tracker uji (dibaca koneksi lepas, M3-D5) lalu menghapusnya lagi (juga di awal uji dan saat panik). Tanpa
`KARAT_TEST_SITES` semua uji DB dilewati. Lulus 3x berturut-turut terhadap `karat_m4s14`, tanpa residu DB.

Perbaikan atas draf agen lanjutan pertama: KT Types ber-`autoname` Prompt butuh `name`; teks Time non-ISO dan Datetime
ber-zona tidak pernah dicapai insert (upstream dan Karat meneruskannya ke MariaDB 1292), jadi uji memakai
`validate_update_after_submit` pada `ktv-seed-2` (docstatus 1, `Document.get_value` -> `cast_fieldtype`,
`model/document.py` 3656-3663); nama sequence `kt_autoinc_id_seq`; `Version.onload` dari dokumen baru (snapshot tanpa
baris Version); Int float di atas 2^63 lewat insert dicapai `serialize.rs:cint_exact` (bukan `int_abs_exceeds`);
`validate_name_value` dipanggil langsung karena pemanggil upstream-nya (`Document.insert(set_name=...)`,
`rename_doc.py:validate_rename`) belum ada di Karat. Ditambah: `muat_nama_dict_list` (`load.rs:184`), varian
`{title.upper}`/`{title:>5}` (`lifecycle.rs:352`), dan `get_datetime` teks non-ISO (`validate.rs:1014`).

Inventaris 57 titik `not_implemented(` di `crates/karat-doc/src` (HEAD `581699b` + working tree, baris saat ini):

| Titik | Stub | Bukti |
| --- | --- | --- |
| `delete.rs:87`, `:389` | S-DOC-12 | `d4_paths::hapus_virtual_dan_doctype` |
| `dispatch.rs:109` | S-DOC-12 | `controller_internal_onload` (juga skenario lewat `guard::check_status`) |
| `dispatch.rs:165` (`after_hooks`) | S-DOC-08 | `konfigurasi_aktif` (`db_set` -> `before_change` dengan Notification) |
| `serialize.rs:130` | S-DOC-20 | `as_dict_int_teks_besar`, `int_float_besar` |
| `serialize.rs:159` | S-DOC-20 | `json_angka_besar` |
| `serialize.rs:239`, `:305` | S-DOC-16 | `as_dict_field_virtual`, `as_dict_child_table_virtual` |
| `guard.rs:186` (`config_not_implemented`), `:264` (`check_config`) | S-DOC-08 | `konfigurasi_aktif` (simpan dan hapus) |
| `guard.rs:202` | S-DOC-12 | `simpan_controller_python` |
| `ops.rs:43`, `lib.rs:327`, `controller.rs:614` | S-DOC-12 | `modul_di_luar_pipeline` |
| `ops.rs:140` | S-HTTP-21 | `get_doc_for_update_nama_bukan_str` |
| `ops.rs:229` | S-HTTP-21 | `run_method_lain` |
| `links.rs:262` | S-DOC-16 | `link_ke_doctype_virtual` |
| `lifecycle.rs:255` | S-DOC-20 | `docstatus_single_besar` |
| `lifecycle.rs:323`, `:352`, `:378` | S-DOC-12 | `format_title_field` |
| `lifecycle.rs:751` | S-DOC-19 | `follow_created_documents` |
| `lifecycle.rs:923` | S-DOC-12 | `db_set_single` |
| `load.rs:66`, `:118`, `:184` | S-DOC-12 | `muat_doctype_dan_virtual`, `muat_child_table_virtual`, `muat_nama_dict_list` |
| `child.rs:216` | S-DOC-16 | `baris_child_table_virtual` |
| `comment.rs:191` | S-DOC-12 | `comment_bertindak` |
| `validate.rs:199`, `:369` | S-DOC-13, S-DOC-14 | `validasi_phone_dan_kode_python` |
| `validate.rs:429`, `:466` | S-DOC-15 | `time_non_iso`, `datetime_berzona` |
| `validate.rs:1001`, `:1014` | S-DOC-15 | `get_datetime_timedelta` (`:1014` juga korpus `format_oracle.rs`) |
| `file/ops.rs:1172` | S-DOC-12 | `pindah_folder` |
| `file/attach.rs:147` | S-DOC-17 | `attach_gagal` |
| `doc_events.rs:137` (`guarded`) | S-DOC-08 | `konfigurasi_aktif` (Milestone Tracker, `*` `on_change`) |
| `naming/mod.rs:358` | S-DOC-20 | `nama_autoincrement_besar` (panggilan langsung, sequence tidak bergeser) |
| `format.rs:933`, `:1301`, `:1480` | S-DOC-15, S-MISC-05 | `tests/format_oracle.rs` (`D4_ALLOWED`, `D4_MAX`) |
| `guard.rs:247` | S-DOC-08 | `validate::tests::global_search_child_fail_closed_db` (S15) + skenario M5 `write/guard/review_global_search_child` |
| `shadow.rs:767` | S-HTTP-21 | `validate::tests::client_insert_child_key_method_fail_closed_db` (S15) |
| `naming/rule.rs:286`, `:366` | S-META-09 | uji unit `rule.rs` (`sanitize_column_field_kondisi`, kasus `get_timedelta`) + skenario M5 `write/naming/review_dnr_sanitize_column_upper` |
| `naming/series.rs:147` | S-DOC-12 | uji unit `series.rs:hook_naming_series_variables_d4` |
| `dispatch.rs:196`, `:227`, `ops.rs:254` | S-DOC-12, S-HTTP-21 | Tak terjangkau: semua handler `doc_events` frappe terdaftar kecuali Event/Contact (Google), DocType/Page (cache domain), DocShare `on_trash` (`flow_session.on_share_removed`); DocType itu ditolak `guard::check_status` lebih dulu (dicoba: hapus DocShare -> "hapus DocShare (controller Python)"); `karat_fixtures` tanpa `doc_events` (Saat app) |
| `ops.rs:276` | S-DOC-08 | Tak terjangkau terpisah: `submit`/`cancel`/`discard` dengan Notification aktif ditolak `guard::check_save`/`check_config` lebih dulu dengan pesan yang sama |
| `lib.rs:316`, `controller.rs:606` | S-DOC-12 | Tak terjangkau dengan fixture v4: tidak ada DocType `custom = 1`, dan menulis DocType dilarang (M4-D4) |
| `validate.rs:894` | S-DOC-20 | Tak terjangkau dengan fixture v4: cabang float `int_abs_exceeds` hanya untuk field Long Int (Int sudah `cint_exact`), fixture tanpa Long Int |
| `doc_events.rs:245` | S-DOC-12 | Tak terjangkau: DocType `perm_log`/basis non-`Document` di manifest semuanya controller belum di-port (ditolak `check_status` lebih dulu) |
| `doc_events.rs:259` | S-DOC-08 | Tak terjangkau: tidak ada app ber-hook `sqlite_search` (Saat app) |
| `doc_events.rs:272` | S-DOC-17 | Tak terjangkau: tidak ada DocType `enable_upload_first_workflow` |
| `doc_events.rs:183` | S-DOC-12 | **Terjangkau lewat `error_log::log_error` (S9, `db9dc96`)**: lihat "Isu terbuka" butir 5; sengaja tidak dikunci di `d4_paths` karena S9/G3 diharapkan mem-port `delete_notification_count_for` |

Ringkas: 37 titik diuji di `d4_paths.rs`, 9 sudah diuji di tempat lain, 11 tidak terjangkau dengan hooks `frappe` +
`karat_fixtures` dan fixture v4 (satu di antaranya ternyata terjangkau, temuan untuk S9). Jalur tak terjangkau tetap
fail-closed; kolom registri-nya tidak diubah.

## Keputusan S14

- **K-G1-6 (a) S-AUTH-14 vs S-DESK-05 (e)**: tidak digabung. Jalur ikon App Desktop
  (`nav/desktop_icons.rs:get_desktop_icons`, `AppPermission::Unported`) tetap di S-DESK-05 (e), dengan jangkar "Saat app"
  D-12 yang sama; S-AUTH-14 (jalur `karat-auth/src/apps.rs:app_permission`, hook login, `auth_hooks`) berjangkar M6
  `SPEC.md:383` dan D-12, dan sel Perilaku-nya merujuk S-DESK-05 (e). Alasan: titik kodenya berbeda (auth vs ikon
  Desk), `desktop_icons.rs` bukan path S14, dan kedua baris kini berjangkar setara, jadi penggabungan tidak mengubah
  acceptance.
- **K-G1-6 (b) kelas S-DOC-18**: `D-4+diam` (cabang `queue_in_background` menjawab D-4; lock tidak diperiksa tetap
  diam). S-MISC-05 juga dikoreksi ke `D-4+diam` (pola tanggal Babel locale lain dan direktif strftime lain D-4);
  ditemukan aturan 8 baru.
- **S-HTTP-23**: M7 hardening `SPEC.md:577`, jangkar sama dengan S-BOOT-30 (K-G2-5). Bagian milestone M5–M7
  (`SPEC.md:552-580`) dihitung rentang sah aturan 7 karena K-G2-5 sudah memakai `:577`; bila Gate 2 menolak `:577`
  sebagai jangkar, kedua baris pindah ke pengecualian bernama.
- **Rentang sah aturan 7** (`stub_registry.rs:SPEC_SAH`): `:34` (D9), `:45` (Q1), `:73-74` dan `:460` (E-21), `:77-83`,
  `:329-330` (FR-AUTH-6/7 M5), `:355-361`, `:363-370`, `:381-402`, `:404-409` dan `:411-412` (tabel controller tanpa
  baris M4 `:410`), `:552-580`; D-12 hanya `docs/m1/decisions.md:23`. Rentang `a-b` sah bila kedua ujungnya sah
  (`:404-412` sah). Baris pengecualian bernama tidak diperiksa rentangnya (label menyebut tepi FR M3 dengan sengaja).
- **S-HTTP-08**: port tanpa skenario difftest: antrean `deferred_insert` hanya di Redis, job `save_to_db` belum ada
  di Karat (S-MISC-04) dan scheduler oracle mati, jadi tidak ada beda HTTP maupun DB. Bentuk teks antrean diambil dari
  oracle (bench console, transaksi di-rollback).
- **Ekor S-MISC-01**: `frappe.scrub(None)` = `""` (`cstr`), bukan AttributeError seperti teks registri lama; label
  `"Default None"`. Diperiksa di oracle. Baris NULL tidak bisa dibuat lewat HTTP (Link `reqd`), jadi uji DB Karat-only.

## U4a (web block/footer dan top bar)

- **Footer di-port penuh** (`418143e`): `www/env.rs:web_block` merender Web Template "Standard Footer"
  (`standard_footer.html` → `footer/*.html`, `web_block.html`), lalu `mod soup` meniru BeautifulSoup 4.13.5
  `html.parser` di Python 3.14.8 (versi container oracle) dan `str(soup)`. Bukti: `www::env::tests::soup_golden_oracle`
  (25 kasus), `web_block_footer_golden_oracle` (5 konteks Website Settings, golden `jinja_globals.web_block` oracle
  tanpa tulis DB), `tests/www_render.rs` (footer kosong tetap 664 byte oracle). Ujung-ke-ujung di Karat pribadi dengan
  patch `settings.rs` di bawah (diterapkan sementara, lalu dikembalikan): `/login` 200, footer identik golden.
- **Top bar**: `www/env.rs:modify_header_footer_items` di-port; **titik panggil di `crates/karat-desk/src/www/settings.rs`
  (path G2-fix/ORCH, bukan S14)**. Mohon G3/ORCH menerapkan patch ini, lalu menghapus baris S-WWW-04 (kolomnya sudah
  `M4`) dan komentar `STUB S-WWW-04` hilang bersama patch:

```diff
-/// `modify_header_footer_items(settings.top_bar_items|footer_items)`: baris `tabTop Bar Item`. Bila ada baris,
-/// D-4: struktur `child_items` dan render navbar/footer belum di-port.
+/// `modify_header_footer_items(settings.top_bar_items|footer_items)`: baris `tabTop Bar Item` Website Settings urut
+/// `idx` (`Document._load_child_table_from_db`), lalu `child_items` per label induk
+/// ([`super::env::modify_header_footer_items`], U4a S14).
 async fn header_footer_items(ctx: &mut Ctx, parentfield: &str) -> FrappeResult<Vec<Json>> {
     let rows = karat_db::sql(
         &mut ctx.db,
-        "select `name` from `tabTop Bar Item` where `parent` = 'Website Settings' and `parenttype` = 'Website Settings' and `parentfield` = ? limit 1",
+        "select * from `tabTop Bar Item` where `parent` = 'Website Settings' and `parenttype` = 'Website Settings' and `parentfield` = ? order by `idx` asc",
         &[Value::from(parentfield)],
     )
     .await?;
-    if !rows.is_empty() {
-        // STUB S-WWW-04: Top Bar Item (navbar/footer Website Settings) belum di-port.
-        return Err(ctx.not_implemented(format!("Website Settings {parentfield}")));
-    }
-    Ok(Vec::new())
+    let rows: Vec<Map<String, Json>> = rows
+        .into_iter()
+        .map(|r| r.into_iter().map(|(k, v)| (k, v.to_json())).collect())
+        .collect();
+    Ok(super::env::modify_header_footer_items(&rows))
 }
```

- **S-WWW-02 dipersempit** (bukan dihapus): Standard Navbar (`/login` hanya saat `show_language_picker=1`; butuh
  `frappe.get_hooks` dan `frappe.utils.generate_hash` di namespace `frappe` template, `www/mod.rs` bukan path S14)
  berjangkar terjemahan M7 `SPEC.md:80`; Web Template kustom sebagai `navbar_template`/`footer_template` dan cabang
  `show_sidebar` `web.html` `Permanen (SPEC.md:74)` (website builder/portal). Laporan Gate 2: U4a "di-port" untuk footer
  dan top bar; navbar pemilih bahasa ditunda bersama terjemahan.
- **Skenario `write/www/login_footer_topbar`** (`isolation: reset`, jendela G3): `milestone: M5`, karena menyimpan
  Website Settings di Karat masih D-4 "simpan Website Settings (controller Python)" (S-DOC-12; padanan K-G2-7 System
  Settings), jadi langkah 1 gagal 501 di Karat sampai controller itu di-port. G3 menjalankan self-check oracle-nya;
  sisi Karat dilaporkan, tidak bergerbang. Render M4-nya dibuktikan golden di atas.

## Temuan review G2

| ID | Status | Bukti |
| --- | --- | --- |
| A-3 | Diperbaiki | `fc096f2`; aturan 7 kini memeriksa setiap ID tabel ADR 0003 ada di registri atau bertanda "baris dihapus" (`27a3979`, uji `aturan_7_8_9_registri_uji`) |
| C-5 | Diperbaiki (sisi Karat) | `36bdcf5`; uji `batas_body_upload_file_dari_system_settings`; Karat pribadi: SS `max_file_size=30` → unggah 27.262.976 byte 200 (dulu 413), SS=1 → 2 MiB 413 Werkzeug. **Verifikasi tulis oracle untuk G3**: set System Settings `max_file_size` di jendela, ulangi kedua unggahan di oracle. Batas nginx `client_max_body_size 50m` belum ditiru (path `nginx.rs` bukan milik S14; `files.md` 2.2) |

## Antarmuka nyata

- `crates/karat-http/src/pipeline.rs`: `max_content_length(ctx)`, `before_request(ctx)` (D-4 `monitor`, `rate_limit`,
  `enable_frappe_logger`, `read_from_replica`, lalu hook CORS), `log_api_request(ctx)` (di `api_handle`).
- `crates/karat-http/src/cors.rs`: `AllowCors`, `set_cors_for_privileged_requests(ctx)`, `set_cors_headers(ctx, res)`
  (dipanggil `pipeline.rs:respond` sesudah `process_response`).
- `crates/karat-perm/src/hooks/misc.rs`: `has_permission_hook`, `query_conditions_hook`, `PORTED_HAS_PERMISSION`,
  `PORTED_QUERY` (entri `SUBMODULES` "misc").
- `crates/karat-desk/src/misc/session_defaults.rs:field(Option<&str>, ..)`.
- `crates/karat-cli/tests/stub_registry.rs`: `SPEC_SAH`, `check_jangkar`, `check_kelas`, `check_dinilai`, `parse_adr`,
  `mode_e15`; `crates/karat-cli/tests/todo_registry.rs`.

## Cara uji

- `KARAT_STUB_REPORT=1 KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry -- --nocapture` (laporan aturan
  7–9 di stderr); `KARAT_STUB_GATE=M4 ...` tegas. Saat workspace setengah jadi: kompilasi berkas uji sendiri
  (`CARGO_MANIFEST_DIR=$PWD/crates/karat-cli rustc --edition 2024 --test crates/karat-cli/tests/stub_registry.rs`).
- `cargo test -p karat-http --lib` (`cors::tests`, `pipeline::tests::{batas_body_*, before_request_d4_per_key,
  log_api_requests_*}`).
- `KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-perm --lib hooks::misc` dan
  `... cargo test -p karat-desk --lib misc::session_defaults` (DB, transaksi di-rollback).
- Difftest oracle hidup baca saja (tanpa pemulihan): `karat-difftest --self-check --only www/cors_well_known --only
  read/perm/hooks_misc`, lalu `--karat-url http://127.0.0.1:<port> --karat-sites var/sites-<db>`.
- G4: `KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-doc --test d4_paths` (29 uji; tanpa env dilewati).

## Skenario

| Skenario | Jenis | Hasil |
| --- | --- | --- |
| `www/cors_well_known` | oracle hidup, baca saja | self-check 10/10; Karat lama 7/10; Karat baru 10/10 |
| `read/perm/hooks_misc` | oracle hidup, API key user_limited | self-check 10/10; Karat lama 1/10 (501); Karat baru 10/10 |
| `read/perm/hooks_misc_admin` | oracle hidup, login Administrator (logout teardown) | self-check 3/3; Karat lama 1/3; Karat baru 3/3 |

| `write/www/login_footer_topbar` | `isolation: reset`, M5 | Self-check oracle di jendela G3; sisi Karat 501 di langkah 1 (simpan Website Settings, S-DOC-12) |

Skenario `isolation: reset` untuk jendela G3: `write/www/login_footer_topbar` (self-check oracle; Karat-nya non-gerbang
M5). Regresi baca saja oracle hidup vs Karat pribadi (`read/perm/`, `read/rest_v1`, `read/ping`, `www/login`,
`www/website_script`, `www/not_found`, `www/assets`, `www/cors_well_known`, `www/redirects`,
`auth/authorization_errors`): 55/59 lulus; gagal hanya `read/perm/if_owner_shared` dan `read/perm/website_shared` (M5,
sudah gagal sebelum S14), `read/perm/limited_select_only` langkah `order_by last_login` (data `last_login` oracle hidup
berubah oleh login agen lain; lulus saat diulang), dan `write/www/login_footer_topbar` (`TIDAK-DIJALANKAN`, butuh
jendela).

## Registri (baris multi-pemilik, untuk G3; M4-D22 a)

- **S-PERM-01** (Perilaku): pindahkan "Notification Settings" dan "Event" dari daftar "Belum" ke daftar di-port:
  "Notification Settings, Event (`notification_settings.py`/`event.py` `has_permission` dan
  `get_permission_query_conditions`; `karat_perm::hooks::misc`, M4 S14)". Kolom "Dihapus di" ditulis per DocType
  dengan jangkar sah (plan bagian 4.1): Communication dan User Email M6 `SPEC.md:370`, `:412`; Tag Link M5
  `SPEC.md:411`; Document Follow M5 `SPEC.md:355`; User Invitation M5 `SPEC.md:357`; Attachment Queue M5 `SPEC.md:411`;
  Workflow Action M6 `SPEC.md:359`; Prepared Report M6 `SPEC.md:360`; DocType virtual M7 `SPEC.md:83`; hook Flow*
  `Permanen (SPEC.md:73)` (E-21). Hapus token M4 (File/Contact/Address oleh S11/S9).
- **S-MISC-04**: Perilaku ditambah "API Request Log dari `api/__init__.py:handle` (`log_api_requests`, S14) ikut
  antrean ini"; kolom "Dihapus di" `M5 (FR-JOB-3 scheduler `SPEC.md:369`; `insert_record` FR-JOB `SPEC.md:367`)`.
- **S-HTTP-02**: kolom "Dihapus di" `M6 (FR-SDK-3 registry method Rust `SPEC.md:385`; method controller
  `SPEC.md:404-412`)` (aturan 7: teks sekarang tanpa jangkar).
- **S-HTTP-21**: bagian (c) menjadi pengecualian biaya bernama (sudah di tabel ADR 0003 oleh S14): kolom "Dihapus di"
  wajib memuat frasa "pengecualian biaya bernama ADR 0003 (U4b), diputuskan user di Gate 2" untuk bagian (c), dan
  rujukan `SPEC.md:336` hanya di dalam label bagian itu.
- **S-DOC-12**: hapus "Bagian File M4 (SPEC.md:410) selesai di S10" (aturan 7: `:410` bukan jangkar > M4).
- **Komentar `STUB S-HTTP-13` di `crates/karat-http/src/response.rs:process_response`** (path ORCH sejak S7): teksnya
  basi sejak CORS di-port. Usulan pengganti: `// STUB S-HTTP-13: header X-RateLimit-* dan X-Frappe-Request-Id tidak
  pernah ditulis: pipeline::before_request menjawab D-4 bila rate_limit atau monitor truthy. CORS: cors::set_cors_headers
  sesudah fungsi ini.` Sel Lokasi S-HTTP-13 sudah menyebut keadaan ini.
- **S-DOC-18** (baris S14): S9 meng-commit komentar `STUB S-DOC-18` di `crates/karat-desk/src/bulk.rs:bulk_one`
  (`db9dc96`) tanpa memperbarui sel Lokasi, sehingga `make check` gagal di HEAD. Agen lanjutan S14 menambah
  `` `crates/karat-desk/src/bulk.rs:bulk_one` `` ke sel Lokasi dan cabang aksi massal `submit` ke Perilaku (`fdfa67b`);
  kelas `D-4+diam` dan kolom "Dihapus di" tidak berubah. Selesai, tidak perlu tindakan G3.
- **S-DESK-03, S-DESK-06** (S9): kolom "Dihapus di" wajib memuat frasa "pengecualian biaya bernama" (keduanya sudah di
  tabel ADR 0003); bila S9 tidak membuat salah satunya, tandai barisnya di tabel ADR "baris dihapus" atau hapus.

## Upstream map (untuk `docs/upstream-map.md`)

| Upstream | Karat |
| --- | --- |
| `frappe/app.py:init_request` (`max_content_length`, cabang `upload_file`) | `crates/karat-http/src/pipeline.rs:max_content_length` |
| `frappe/hooks.py:before_request` (`monitor.start`, `rate_limiter.apply`), `app.py:log_request`, `app.py:setup_read_only_mode` | `crates/karat-http/src/pipeline.rs:before_request` (D-4) |
| `frappe/app.py:set_cors_headers` | `crates/karat-http/src/cors.rs:set_cors_headers` |
| `frappe/integrations/oauth2.py:set_cors_for_privileged_requests`, `_set_allowed_cors` | `crates/karat-http/src/cors.rs:set_cors_for_privileged_requests`, `allowed_public_origins` |
| `frappe/api/__init__.py:handle` 47-56, `model/document.py:Document.deferred_insert` | `crates/karat-http/src/pipeline.rs:log_api_request` |
| `frappe/desk/doctype/notification_settings/notification_settings.py:has_permission`, `get_permission_query_conditions` | `crates/karat-perm/src/hooks/misc.rs:notification_settings_*` |
| `frappe/desk/doctype/event/event.py:has_permission`, `get_permission_query_conditions` | `crates/karat-perm/src/hooks/misc.rs:event_*` |
| `frappe/core/doctype/session_default_settings/session_default_settings.py:get_session_default_values` (ekor `ref_doctype` NULL) | `crates/karat-desk/src/misc/session_defaults.rs` |
| `frappe/utils/jinja_globals.py:web_block`, `web_blocks` | `crates/karat-desk/src/www/env.rs:web_block` |
| `frappe/website/doctype/web_page/web_page.py:get_web_blocks_html`, `extract_script_and_style_tags` | `crates/karat-desk/src/www/env.rs:web_block`, `soup::extract_script_and_style_tags` |
| `html/parser.py:HTMLParser` (Python 3.14), `bs4/builder/_htmlparser.py:BeautifulSoupHTMLParser`, `bs4/__init__.py:endData`, `_popToTag`, `bs4/element.py:Tag.decode` (formatter `minimal`) | `crates/karat-desk/src/www/env.rs` `mod soup` |
| `frappe/website/doctype/website_settings/website_settings.py:modify_header_footer_items` | `crates/karat-desk/src/www/env.rs:modify_header_footer_items` |

## Pembersihan

`karat serve` pribadi (18314) dimatikan; DB `karat_m4s14` di-DROP (user DB tidak tersisa); `var/sites-karat_m4s14`
dihapus; `flush_karat_redis karat_m4s14` (73 kunci); salinan binary dan berkas uji di scratch dihapus. Oracle tidak
ditulisi: semua pemeriksaan oracle baca saja (skenario baca, bench console dengan rollback, render `web_block` tanpa
DB tulis); login Administrator skenario `read/perm/hooks_misc_admin` di-logout teardown harness, user_limited lewat API
key. Tidak ada Playwright.

Agen lanjutan S14 (G4): DB `karat_m4s14` dipulihkan ulang dari snapshot v4 (15:55 WIB) untuk `d4_paths.rs`, lalu
di-DROP beserta user DB `karat_m4s14`@`%`; `var/sites-karat_m4s14` dihapus; `flush_karat_redis karat_m4s14` (2 kunci).
Tidak ada `karat serve` yang dinyalakan, oracle tidak disentuh (uji Karat-only), tidak ada login maupun Playwright.
Baris Error Log MyISAM dari uji sementara `log_error` ikut hilang bersama DB.

## Isu terbuka

1. **Baris `owners.tsv` yang saya tambahkan sendiri** (`11e7e95`, `-s ORCH`): empat pola skenario baru S14
   (`scenarios/www/cors_well_known.yaml`, `scenarios/read/perm/hooks_misc*.yaml`,
   `scenarios/write/api/log_api_requests*.yaml`, `scenarios/write/desk/session_default_no_ref*.yaml`) beserta
   pengecualian G2-fix. Path itu baru dan tercakup baris `*` G2-fix; saya memakai izin "file tanpa pemilik" di tugas,
   tetapi header `owners.tsv` menyebut path baru lewat orchestrator. Dua pola terakhir akhirnya tidak dipakai (tanpa
   skenario; lihat Keputusan). Mohon ORCH mengesahkan atau menghapus.
2. **Insiden `crates/karat-perm/src/hooks/mod.rs`**: skrip edit saya sempat mengosongkan berkas ini di working tree
   (pola Python `open(p,'w').write(edit(open(p).read()))`) sekitar 15:25 WIB. Saya memulihkannya dari HEAD
   (`fd146e7`, commit S11 15:19:36 yang memuat perubahan S11 di berkas itu) dalam ±1 menit, lalu menerapkan baris
   registrasi S14. `core.rs` tidak berubah sejak 11 Des (hunk B9 S17 belum dimulai), jadi kemungkinan ada perubahan
   belum di-commit tahap lain yang hilang kecil, tetapi tidak bisa dipastikan. S11 dan S17 perlu memeriksa.
3. Workspace sempat tidak terkompilasi karena pekerjaan setengah jadi tahap lain (karat-perm, karat-doc,
   `karat-desk/tests/nav_db.rs`). Pemeriksaan akhir agen lanjutan S14 (working tree bersama, HEAD `fdfa67b`, 12 Des
   ±16:40 WIB): `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, dan `cargo deny check` hijau;
   `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 13/13 dan `todo_registry` 2/2 lulus (sinkron
   S-DOC-18 diperbaiki `fdfa67b`). `cargo test --workspace --no-fail-fast`: 79 biner uji lulus, satu gagal di luar
   S14: `karat-doc` `controller::tests::status_bawaan_sama_dengan_m2` (`controller.rs:702`, daftar `Internal` kini
   memuat "Error Log" sejak S9 `db9dc96` mendaftarkan `error_log::register`, uji M2 belum diperbarui; hunk registrasi
   `controller.rs` milik S9). `make check` berhenti di sana; gerbang mengulang sesudah S9 memperbaikinya.
4. Disk sesudah pembersihan: `/` 8,9 GB (di atas batas lapor 8 GB, di bawah anjuran 15 GB), `/home` 79 GB.
5. **Temuan untuk S9/G3 (dari inventaris G4)**: `karat_doc::error_log::log_error` (S9, `db9dc96`, dipanggil
   `karat-desk/src/bulk.rs:255` dengan `?`) gagal D-4 `Karat M1: clear_doctype_notifications Error Log`
   (`doc_events.rs:183`, STUB S-DOC-12): insert Error Log menjalankan `doc_events["*"]["on_update"]`
   `frappe.desk.notifications.clear_doctype_notifications`, dan "Error Log" ada di `get_notification_config().for_doctype`.
   Akibatnya aksi massal yang satu itemnya gagal menjawab 501 alih-alih daftar gagal, sedangkan baris Error Log
   (MyISAM) sudah tersisip. Dibuktikan dengan uji sementara di `karat_m4s14` (dihapus lagi). Upstream
   (`desk/notifications.py:clear_doctype_notifications` 165-176 -> `delete_notification_count_for` 161-162) hanya
   `frappe.cache.delete_key("notification_count:" + doctype)`; port cabang `for_doctype` frappe (hapus kunci Redis
   `notification_count:<dt>` berprefiks site) menutupnya. `doc_events.rs` bukan path S14 (gelombang 3: G2-fix lewat
   `*`). `d4_paths.rs` sengaja tidak mengunci titik ini.
