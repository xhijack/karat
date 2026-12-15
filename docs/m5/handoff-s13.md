# Serah terima M5 tahap S13 (gelombang 2): Customize II, validasi DocType, predikat Unicode, manifest atribut

S13 mengerjakan validasi meta DocType dan prasyaratnya ([plan.md](plan.md) bagian 3.2 S13, FR-DESK-8 prasyarat, dipakai
ulang M6 FR-DESK-10): `crates/karat-doc/src/doctype_validate.rs` (port `core/doctype/doctype/doctype.py`:
`validate_fields_for_doctype`, `validate_fields` 30 pemeriksaan dengan pesan persis, `validate_links_table_fieldnames`,
`validate_series`, `validate_autoincrement_autoname`, `validate_decimal_length`, `check_email_append_to`,
`get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts`), predikat Unicode CPython di
`crates/karat-core/src/pystr.rs` (`py_isalpha`, `py_isdigit`, `py_isalnum`, `py_word_char`) dari tabel yang
dibangkitkan `oracle/scripts/gen_unicode_tables.py` ke `crates/karat-core/data/`, dan manifest atribut kelas `dir()`
per controller di `crates/karat-doc/data/core_controllers.v16.63.1.json` (generator
`oracle/scripts/gen_core_controllers.py`). Port 19313, DB `karat_m5s13`. Pemakai: S16 (Custom Field, Property Setter,
Customize Form; `interfaces.md` bagian 10), S12 (`validate_column_name` versi Unicode, permintaan S12 nomor 3).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka: signature `karat_doc::doctype_validate::validate_fields_for_doctype` (badan sementara D-4 tanpa pemakai, diganti di commit S13 berikutnya), baris `mod`, handoff | selesai | `5019818` |
| Predikat Unicode CPython: generator `oracle/scripts/gen_unicode_tables.py` (container sandbox `--network none`, Python 3.14.8, Unicode 16.0.0), tabel `crates/karat-core/data/unicode_tables.rs` (rentang ALPHA 677, DECIMAL 71, DIGIT 90, NUMERIC 226; digest sha256 per predikat dihitung CPython per code point, `\w` lewat `re.fullmatch`), `karat_core::pystr::{py_isalpha, py_isdecimal, py_isdigit, py_isnumeric, py_isalnum, py_word_char, py_str_isalpha, py_str_isdigit, py_str_isalnum, PY_VERSION, PY_UNIDATA_VERSION}`; uji `tabel_unicode_sama_dengan_cpython` (0x110000 code point x 6 predikat sama dengan digest CPython; mutasi satu rentang `(0x41, 0x5A)` -> `(0x41, 0x59)` membuatnya gagal) dan `predikat_unicode_beda_dari_rust`; pembangkitan ulang identik byte demi byte | selesai | `f4c3139` |
| Manifest `dir()` per controller: `oracle/scripts/gen_core_controllers.py` diperluas (kunci `dir_base` Document lengkap 9 property + 183 callable dan delta NestedSet; per DocType `dir_delta`, `dir_init_attrs`, `dir_error`) dan kini dijalankan di container sandbox `--network none` (meng-import modul controller tanpa DB); `crates/karat-doc/data/core_controllers.v16.63.1.json` dibangkitkan ulang (kunci lama per DocType identik dengan manifest sebelumnya; 1 `dir_error`: Connected App `import: RuntimeError`); `tests/core_controllers.rs` 12 lulus | selesai | `2252879` |
| `doctype_validate.rs`: 31 pemeriksaan `validate_fields` yang dipanggil upstream (`check_width`/`check_precision` tidak pernah dipanggil, tidak di-port) dalam urutan dan mutasi upstream, `validate_links_table_fieldnames`, `validate_fields_for_doctype`, `validate_series` (+ `validate_empty_name`), `validate_autoincrement_autoname`, `validate_decimal_length`, `check_email_append_to`, `get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts` (manifest `dir()`); delapan kelas exception `doctype.py` di `ExcType` (baris owners `65a073a`); uji murni per pemeriksaan (pesan, kelas, judul persis) 28 lulus | sebagian (uji DB dan verifikasi OE menyusul) | (commit ini) |
| Handoff bagian Antarmuka nyata, Cara uji, Skenario, Registri, Notice, Upstream map, Ukuran, Lingkungan | belum | |

## 1. Antarmuka nyata

(diisi menjelang selesai)

## 2. Cara uji

(diisi menjelang selesai)

## 3. Skenario

(diisi menjelang selesai)

## Registri

(diisi menjelang selesai)

## Notice

(diisi menjelang selesai)

## Upstream map

(diisi menjelang selesai)

## Ukuran dibanding plan bagian 8

(diisi menjelang selesai)

## Lingkungan

(diisi menjelang selesai)
