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
| Kerangka: signature `karat_doc::doctype_validate::validate_fields_for_doctype` (badan sementara D-4 tanpa pemakai, diganti di commit S13 berikutnya), baris `mod`, handoff | selesai | (commit ini) |
| Predikat Unicode CPython: generator, tabel, `py_isalpha`/`py_isdigit`/`py_isalnum`/`py_word_char`, uji semua code point | berjalan | |
| Manifest `dir()` per controller: generator diperluas, JSON dibangkitkan ulang, `tests/core_controllers.rs` | belum | |
| `doctype_validate.rs`: 30 pemeriksaan `validate_fields` dan fungsi pendamping, uji per pemeriksaan (pesan persis) | belum | |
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
