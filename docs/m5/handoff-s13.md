# Serah terima M5 tahap S13 (gelombang 2): Customize II, validasi DocType, predikat Unicode, manifest atribut

S13 mengerjakan validasi meta DocType dan prasyaratnya ([plan.md](plan.md) bagian 3.2 S13, FR-DESK-8 prasyarat, dipakai
ulang M6 FR-DESK-10): `crates/karat-doc/src/doctype_validate.rs` (port `core/doctype/doctype/doctype.py`:
`validate_fields_for_doctype`, `validate_fields` 31 pemeriksaan yang dipanggil upstream (plan: 30) dengan pesan
persis, `validate_links_table_fieldnames`, `validate_series`, `validate_autoincrement_autoname`,
`validate_decimal_length`, `check_email_append_to`,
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
| Manifest `dir()` lengkap: `gen_core_controllers.py` mengisi `frappe.local.conf` kosong sebelum meng-import modul controller (Connected App membaca `frappe.conf.developer_mode` saat di-import, `integrations/doctype/connected_app/connected_app.py`); manifest dibangkitkan ulang (beda hanya Connected App: `dir_error` `import: RuntimeError` -> null, `dir_delta` 10 callable), kini 0 `dir_error`; `tests/core_controllers.rs` 12 lulus, `karat-doc --lib` 272 lulus | selesai | `c9968f3` |
| `doctype_validate.rs`: 31 pemeriksaan `validate_fields` yang dipanggil upstream (`check_width`/`check_precision` tidak pernah dipanggil, tidak di-port) dalam urutan dan mutasi upstream, `validate_links_table_fieldnames`, `validate_fields_for_doctype`, `validate_series` (+ `validate_empty_name`), `validate_autoincrement_autoname`, `validate_decimal_length`, `check_email_append_to`, `get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts` (manifest `dir()`); delapan kelas exception `doctype.py` di `ExcType` (baris owners `65a073a`); uji murni per pemeriksaan (pesan, kelas, judul persis) 28 lulus | selesai (uji DB vs oracle: baris berikut) | `1143416` |
| Uji DB vs oracle (OE): `kasus_sama_dengan_oracle_db` (116 kasus `CASES`: 72 mutasi meta/field/links untuk `validate_links_table_fieldnames` + `validate_fields`, 10 `validate_series`, 7 `validate_autoincrement_autoname` (2 lewat dokumen Customize Form), 19 `check_fieldname_conflicts` termasuk Connected App, 3 `validate_decimal_length`, 5 `check_email_append_to`; hasil oracle: 41 lulus, 47 `ValidationError`, 10 `InvalidFieldNameError`, 18 kelas lain termasuk `IndexError`/`TypeError`/`AttributeError` Python) dan `semua_doctype_sama_dengan_oracle_db` (`validate_fields_for_doctype` atas 383 DocType snapshot v5; di oracle hanya Automation Action memberi toast `Invalid Data Field`, Data Import Value Mapping `HiddenAndMandatoryWithoutDefaultError`, Flow Provider `NonUniqueError`); kelas, `str(e)`, dan `message_log` sama persis dengan konstanta `ORACLE` (keluaran OE 15 Des 13.19-13.31 WIB, frappe 16.63.1, dua run identik); mutasi satu pesan dan satu nama DocType di `ORACLE` membuat kedua uji gagal | selesai | `16db027` |
| Handoff bagian Antarmuka nyata, Cara uji, Skenario, Registri, Notice, Upstream map, Beda kecil, Ukuran, Lingkungan | selesai | `6abe36a`, `ab79de1`, `16db027`, (commit ini) |
| Cek akhir di HEAD `16db027` (worktree bersih tanpa perubahan belum di-commit tahap lain): `make check` hijau (1734 lulus, 0 gagal, 3 ignored; 8 menit), `cargo deny check` ok (advisories, bans, licenses, sources), `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13 lulus, `KARAT_TEST_SITES` (`karat_m5s13`, snapshot v5) `cargo test -p karat-doc --lib doctype_validate` 30 lulus dan `karat-core --lib pystr` 9 lulus; syarat selesai plan 3.2 S13 terpenuhi (uji per pemeriksaan dengan pesan persis, tabel Unicode = CPython, manifest baru lolos `tests/core_controllers.rs`); pembersihan (bagian Lingkungan) | selesai | (commit ini) |

## Permintaan ke tahap lain, ORCH, dan G2

1. **G2 (path S12, permintaan S12 nomor 3)**: ganti `crates/karat-db/src/schema/column.rs:is_word_char_ascii` dengan
   `karat_core::pystr::py_word_char` (ada sejak `f4c3139`) dan jadikan `golden_validate_column_name` perbandingan persis
   untuk semua nama. `doctype_validate::check_illegal_characters` memanggil `karat_db::schema::validate_column_name`,
   jadi ikut benar tanpa perubahan S13.
2. **G2 (K-M5-27, konsolidasi tabel Unicode)**: tabel S13 (`crates/karat-core/data/unicode_tables.rs`: ALPHA, DECIMAL,
   DIGIT, NUMERIC; Python 3.14.8, Unicode 16.0.0) hanya predikat `str.is*` (himpunan code point, tanpa nilai).
   Keadaan `karat-zxcvbn` sesudah G1-fix `c881f0f`: `data/unicode.json` berkunci `decimal` dan `space` (`assigned`
   dibuang), `data/unicode_case.json` berkunci `lower`, `upper`, `case_ignorable`, `cased`, `lower_map` (dibangkitkan
   `scripts/gen-zxcvbn-data.sh` dari CPython image oracle). Diperiksa 15 Des: himpunan `decimal` zxcvbn (76 entri
   `[awal, akhir, nilai_awal]`) sama persis dengan DECIMAL S13 (71 rentang tergabung; keduanya 760 code point), tetapi
   zxcvbn butuh nilai digit (`int(c)`) yang tidak dimuat tabel S13; `space` sudah dipenuhi
   `karat_core::pystr::is_py_space`; tabel casing tidak punya padanan di S13. Jadi tabel S13 **tidak bisa langsung
   menggantikan** tabel G1-fix. Usul untuk G2 bila ingin satu sumber: generator S13 (`oracle/scripts/
   gen_unicode_tables.py`, path S13) diperluas dengan nilai digit dan tabel casing, lalu `karat-zxcvbn` memakai
   `karat_core::pystr`; bukan sebaliknya. S13 tidak menyentuh `crates/karat-zxcvbn`.
3. **ORCH (interfaces.md bagian 11)**: catat nama aditif S13 dari bagian 1 di bawah (signature terkunci tidak berubah).
4. **ORCH/G2 (THIRD_PARTY_NOTICES.md)**: lihat bagian Notice.
5. **S16**: pemakaian per pemanggil upstream di bagian 1; `Fail::into_error(ctx)` untuk fungsi murni
   (`validate_decimal_length`, `check_email_append_to`).

## 1. Antarmuka nyata

Signature terkunci `docs/m5/interfaces.md` bagian 10 ada di kode tanpa perubahan:
`karat_doc::doctype_validate::validate_fields_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()>`
(`get_meta_uncached`, salinan meta, lalu `validate_links_table_fieldnames` dan `validate_fields`).

Tambahan aditif untuk S16 dan M6 (semua di `crates/karat-doc/src/doctype_validate.rs`; ORCH: catat di interfaces.md
bagian 11 sebagai aditif S13):

```text
pub type Row = IndexMap<String, Value>;                       // atribut satu field/dokumen (__dict__)
pub enum Fail { Throw { exc, message, title: Option<&'static str> }, Raise { exc, message } }
impl Fail { pub fn exc_type(&self); pub fn message(&self) -> &str; pub fn into_error(self, ctx: &mut Ctx) -> FrappeError }
pub trait FieldRow { fn values(&self) -> &Row; fn values_mut(&mut self) -> &mut Row; }        // MetaRow, Document
pub trait FieldsHost { type Row: FieldRow; fn host_name; fn attr; fn rows; fn rows_mut; fn links; } // DocMeta, Document
pub async fn validate_fields<H: FieldsHost>(ctx, meta: &mut H) -> FrappeResult<()>             // doctype.py:validate_fields
pub async fn validate_links_table_fieldnames<H: FieldsHost>(ctx, meta: &H) -> FrappeResult<()>
pub fn validate_decimal_length(df: &Row, old_df: Option<&Row>) -> Result<(), Fail>
pub async fn validate_series(ctx, dt: &mut Document, autoname: Option<&str>, name: Option<&str>) -> FrappeResult<()>
pub async fn validate_autoincrement_autoname(ctx, dt: &Document, doc_before_save: Option<&Document>) -> FrappeResult<bool>
pub fn check_email_append_to(doc: &mut Document) -> Result<(), Fail>
pub fn get_fields_not_allowed_in_list_view<H: FieldsHost + ?Sized>(meta: &H) -> Vec<&'static str>
pub async fn check_fieldname_conflicts(ctx, dt: &str, fieldname: Option<&str>, is_virtual: bool) -> FrappeResult<()>
```

Cara pakai S16 (padanan upstream):

- Custom Field `validate`: `check_fieldname_conflicts(ctx, dt, fieldname, is_virtual)` lalu
  `validate_decimal_length(&doc.fields, before.map(|b| &b.fields)).map_err(|f| f.into_error(ctx))?`
  (`custom_field.py:213-214`); `on_update`: `validate_fields_for_doctype(ctx, dt)` (`:219-221`).
- Property Setter `validate`: `validate_decimal_length` atas salinan atribut field dengan `length` = nilai setter
  (`property_setter.py:57-67`); `on_update`: `validate_fields_for_doctype` (`:69-76`).
- Customize Form `save_customization`: `validate_series(ctx, &mut doc, autoname, Some(doc_type))`,
  `validate_autoincrement_autoname(ctx, &doc, None)`, ..., `validate_fields_for_doctype`, `check_email_append_to`
  (`customize_form.py:237-250`); `get_fields_not_allowed_in_list_view(&meta)` (`:383`), `validate_decimal_length`
  (`:339`, `:527`). `dt` = dokumen `Customize Form` (child `fields`), `dt.doctype` menentukan cabang.
- Exception kelas `doctype.py` tersedia sebagai `ExcType::{InvalidFieldNameError, UniqueFieldnameError,
  IllegalMandatoryError, DoctypeLinkError, WrongOptionsDoctypeLinkError, HiddenAndMandatoryWithoutDefaultError,
  NonUniqueError, CannotIndexedError}` (modul `frappe.core.doctype.doctype.doctype`, induk `ValidationError` 417).

Predikat Unicode (`f4c3139`): `karat_core::pystr::{py_isalpha, py_isdecimal, py_isdigit, py_isnumeric, py_isalnum,
py_word_char, py_str_isalpha, py_str_isdigit, py_str_isalnum}`, konstanta `karat_core::pystr::{PY_VERSION,
PY_UNIDATA_VERSION}`.

## 2. Cara uji

```text
cargo test -p karat-doc --lib doctype_validate      # 28 uji murni per pemeriksaan + 2 uji DB (dilewati tanpa DB)
KARAT_DB=karat_m5s13 KARAT_SITES_DIR=var/sites-karat_m5s13 scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s13 cargo test -p karat-doc --lib doctype_validate   # 30, uji DB vs oracle
cargo test -p karat-core --lib pystr                # tabel Unicode = digest CPython
cargo test -p karat-doc --test core_controllers     # manifest dir()
```

Uji DB `kasus_sama_dengan_oracle_db` menjalankan 116 kasus `CASES` (blok `// CASES-BEGIN` .. `// CASES-END` di modul
uji; jenis `fields` bawaan, `series`, `autoinc`, `autoinc_cf`, `conflict`, `decimal`, `email`) dan membandingkan kelas
exception, `str(e)`, entri `message_log` (tanpa `__frappe_exc_id`), dan nilai kembali
`validate_autoincrement_autoname` dengan konstanta `ORACLE`; `semua_doctype_sama_dengan_oracle_db` menjalankan
`validate_fields_for_doctype` untuk 383 DocType snapshot v5 dan membandingkan DocType yang gagal atau memberi pesan.
Hanya baca: rollback sesudah tiap kasus; meta yang dimutasi berupa salinan dan tidak masuk cache, cache meta L1 hanya
diisi meta DB yang sudah commit, tidak ada tulisan Redis (aturan A9). `S13_DUMP=1` mencetak hasil Karat (JSON). Di CI
(`karat_citest`, snapshot v5 yang sama) kedua uji ikut berjalan lewat `KARAT_TEST_SITES`.

`ORACLE` dibangkitkan di OE (prosedur `handoff-s02.md` "Prosedur OE terbukti"; terakhir 15 Des 13.19-13.30 WIB, `serve`
55 detik, skrip 2 menit 26 detik, dua run identik). Langkah:

1. `export SANDBOX_STAGE=s13 SANDBOX_DB=karat_m5s13_oe SANDBOX_HTTP_PORT=19713 SANDBOX_REDIS_PORT=19813
   SANDBOX_SOCKETIO_PORT=19913; scripts/oracle-sandbox.sh serve > <scratch>/oe.env` (slot `oe`).
2. Isi blok `CASES` (teks di antara `r#"` dan `"#;`) menggantikan `__CASES__` di skrip di bawah.
3. `scripts/oracle-sandbox.sh exec env/bin/python -I - < skrip > hasil.json` (cwd `frappe-bench`, bukan `sites`;
   `heartbeat` tiap <= 5 menit).
4. Sisipkan `hasil.json` ke `const ORACLE` (satu kasus per baris, urutan `CASES`; `all_doctypes` urut nama), lalu
   `scripts/oracle-sandbox.sh down --drop`.

Skrip (Python bench oracle):

```python
"""Verifikasi oracle doctype_validate (S13): kasus tersisip, lalu semua DocType tanpa mutasi. Hanya baca (rollback)."""
import json
import sys

import frappe

OUT = sys.stdout
sys.stdout = sys.stderr
frappe.init(site="oracle.localhost", sites_path="sites")
frappe.connect()
frappe.set_user("Administrator")

from frappe.core.doctype.doctype.doctype import (  # noqa: E402
	check_email_append_to,
	check_fieldname_conflicts,
	validate_autoincrement_autoname,
	validate_decimal_length,
	validate_fields,
	validate_fields_for_doctype,
	validate_links_table_fieldnames,
	validate_series,
)

LOG_KEYS = ("message", "as_table", "title", "indicator", "alert", "raise_exception")


def outcome(fn):
	frappe.local.message_log = []
	try:
		ret = fn()
		out = {"ok": True} if ret is None else {"ok": True, "ret": ret}
	except Exception as e:
		out = {"exc": type(e).__name__, "message": str(e)}
	out["log"] = [{k: m.get(k) for k in LOG_KEYS if k in m} for m in frappe.local.message_log]
	frappe.db.rollback()
	frappe.clear_cache()
	return out


EMAIL_FIELDS = [
	{"fieldname": "judul", "fieldtype": "Data"},
	{"fieldname": "surel", "fieldtype": "Data", "options": "Email"},
	{"fieldname": "angka", "fieldtype": "Int"},
]


def run(c):
	kind = c.get("kind", "fields")
	if kind == "fields":
		meta = frappe.get_meta(c["dt"], cached=False)
		for k, v in c.get("attrs", {}).items():
			meta.set(k, v)
		for fn, ch in c.get("fields", {}).items():
			df = [d for d in meta.fields if d.fieldname == fn][0]
			for k, v in ch.items():
				df.set(k, v)
		for link in c.get("links", []):
			meta.append("links", dict(link))
		validate_links_table_fieldnames(meta)
		validate_fields(meta)
		return None
	if kind in ("series", "autoinc"):
		doc = frappe.get_doc("DocType", c["dt"])
		doc._doc_before_save = frappe.get_doc("DocType", c["dt"])
		for k, v in c.get("set", {}).items():
			doc.set(k, v)
		if kind == "series":
			validate_series(doc)
			return None
		return validate_autoincrement_autoname(doc)
	if kind == "autoinc_cf":
		doc = frappe.get_doc({"doctype": "Customize Form", **c["doc"]})
		return validate_autoincrement_autoname(doc)
	if kind == "conflict":
		check_fieldname_conflicts(
			frappe._dict(dt=c["dt"], fieldname=c["fieldname"], is_virtual=c.get("is_virtual", 0))
		)
		return None
	if kind == "decimal":
		old = c.get("old")
		validate_decimal_length(frappe._dict(c["df"]), frappe._dict(old) if old else None)
		return None
	if kind == "email":
		doc = frappe.get_doc({"doctype": "Customize Form", **c["doc"], "fields": [dict(f) for f in EMAIL_FIELDS]})
		check_email_append_to(doc)
		return None
	raise ValueError(kind)


cases = json.loads(r"""__CASES__""")
results = {c["id"]: outcome(lambda c=c: run(c)) for c in cases}

alldt = {}
for (dt,) in frappe.db.sql("select name from tabDocType order by name"):
	o = outcome(lambda dt=dt: validate_fields_for_doctype(dt))
	if not o.get("ok") or o["log"]:
		alldt[dt] = o

json.dump({"frappe": frappe.__version__, "cases": results, "all_doctypes": alldt}, OUT, indent=1, ensure_ascii=False,
	default=str)
OUT.write("\n")
```

## 3. Skenario

Tidak ada skenario difftest baru (plan bagian 8: 0 skenario untuk S13): `validate_fields` dan pendampingnya tidak
punya endpoint sendiri sampai S16 (Custom Field, Property Setter, Customize Form; skenario `write/customize/*` milik
S16, `isolation: reset`). Bukti paritas S13 = uji murni per pemeriksaan + uji DB yang membandingkan hasil Karat dengan
keluaran oracle (OE) untuk kasus yang sama dan untuk semua DocType snapshot (bagian 2), + digest CPython tabel Unicode
dan manifest `dir()` dari image oracle.

## Registri

- Tidak ada baris stub baru atau berubah dan tidak ada DEV baru (S13 tanpa alokasi DEV di plan bagian 6). Kerangka
  D-4 commit pertama (`5019818`, `validate_fields_for_doctype` tanpa pemakai) sudah diganti badan nyata.
- Jalur yang tidak bisa dievaluasi dijawab error internal 500 (bukan D-4, bukan tebakan): `check_fieldname_conflicts`
  untuk DocType yang kelas controller-nya tidak dikenal manifest `dir()` (modul gagal di-import saat manifest
  dibangkitkan, atau DocType app selain frappe/`karat_fixtures`), dan klasifikasi `"?"`. Sejak manifest dibangkitkan
  ulang dengan `frappe.local.conf` kosong tidak ada lagi `dir_error` di DocType frappe (Connected App kini ter-import). Gerbang boleh menilai apakah
  ini masuk S-DOC-12 (baris multi-tahap) bila S16 membutuhkannya terlihat sebagai D-4.

## Notice

Tidak ada pustaka baru. Data baru: `crates/karat-core/data/unicode_tables.rs` (rentang predikat `str.isalpha`/
`isdecimal`/`isdigit`/`isnumeric` CPython 3.14.8, data Unicode 16.0.0, Unicode License v3) dan kunci `dir_*`
`crates/karat-doc/data/core_controllers.v16.63.1.json` (nama atribut kelas Frappe, MIT). Permintaan ke ORCH/G2:
`THIRD_PARTY_NOTICES.md` bagian CPython sudah menyebut `unicodedata` di `pystr.rs` dan data Unicode 16.0.0 di
`karat-zxcvbn/data/unicode.json`; tambahkan `crates/karat-core/data/unicode_tables.rs` di kalimat yang sama (S13
tidak punya hunk berkas itu).

## Upstream map

| Upstream (`frappe/core/doctype/doctype/doctype.py` kecuali disebut) | Karat (`karat_doc::doctype_validate`) |
| --- | --- |
| `validate_fields_for_doctype` (1349) | `validate_fields_for_doctype` |
| `validate_fields` (1375) dan 31 fungsi bersarang yang dipanggil | `validate_fields` + `check_*`/`*_pre`/`*_post` privat |
| `validate_links_table_fieldnames` (1290), `_test_connection_query` (1326) | `validate_links_table_fieldnames`, `test_connection_query` |
| `validate_decimal_length` (1355) | `validate_decimal_length` |
| `validate_series` (1172), `validate_empty_name` (1223) | `validate_series`, `validate_empty_name` |
| `validate_autoincrement_autoname` (1237) | `validate_autoincrement_autoname` |
| `get_fields_not_allowed_in_list_view` (1941) | `get_fields_not_allowed_in_list_view` |
| `check_fieldname_conflicts` (2140) | `check_fieldname_conflicts` (+ manifest `dir()`, `fieldname_conflicts`) |
| `check_email_append_to` (2156), `get_field` (2187) | `check_email_append_to`, `get_field` |
| `InvalidFieldNameError` .. `CannotIndexedError` (55-84) | `karat_core::ExcType` |
| `database/schema.py:validate_column_length` (412) | `check_fieldname_length` |
| `utils/island.py:get_ui_islands` | `get_islands_on_site` |
| `model/document.py:_filter` (`meta.get("fields", filters)`) | `filter_by_fieldname` |

## Beda kecil yang perlu diketahui gerbang

1. **`check_illegal_characters` memakai `karat_db::schema::validate_column_name` (S12, versi ASCII)**: fieldname
   berhuruf/berdigit non-ASCII yang diterima Frappe ditolak `InvalidColumnName`. Satu implementasi sengaja: begitu
   G2 mengganti `column.rs:is_word_char_ascii` dengan `karat_core::pystr::py_word_char` (permintaan S12 nomor 3),
   `validate_fields` ikut benar tanpa perubahan di S13.
2. **Mutasi meta tidak bocor ke cache**: upstream memutasi objek `Meta` yang juga disimpan `client_cache` proses
   (terlihat oleh `get_meta` berikutnya di proses itu sampai cache dibuang; semua pemanggil upstream membuang cache
   DocType sesudahnya); Karat memutasi salinan.
3. **`json.loads` di `validate_link_filters`**: parser bentuk sendiri (NaN/Infinity/surrogate tunggal/angka besar
   diterima seperti CPython). Ambang `RecursionError` (bersarang > 1000, tidak ditangkap upstream) hanya didekati:
   CPython 3.14 memakai batas stack C.
4. **`get_islands_on_site`** membaca `assets.json`/`assets-rtl.json` setiap pemanggilan `validate_fields` yang
   bertemu field Vue Component (upstream: `client_cache` `assets_json`); logika sama dengan
   `karat_desk::boot::keys::ui_islands` (karat-desk tidak bisa dipakai dari karat-doc; kandidat pindah ke karat-core).
5. **`check_fieldname_conflicts`**: atribut instans `__init__`/`__setup__` (`dir_init_attrs`) dianggap tidak
   callable; hook `override_doctype_class`/`extend_doctype_class` tidak dibaca (frappe dan `karat_fixtures` tidak
   mendefinisikannya). DocType kustom memakai `Document`/`NestedSet`, DocType fixture `Document` (kelas `pass`).
6. **`validate_empty_name`** (M6) memakai manifest untuk `hasattr(controller, "autoname")`; DocType di luar manifest
   dianggap `Document` (tanpa `autoname`), termasuk DocType yang belum ada (upstream `ImportError` -> toast juga).
7. **Teks `str(e)` `_test_connection_query`** mengikuti pesan mesin query Karat (FR-DB-4); diverifikasi OE untuk
   kolom dan DocType tidak dikenal (kasus `links_kolom_salah`, `links_doctype_salah`). Teks kolom tidak dikenal memuat
   pesan MariaDB apa adanya (`(1054, "Unknown column 'kolom_tidak_ada' in 'WHERE'")`), jadi bergantung versi server
   MariaDB; oracle dan Karat memakai server yang sama (127.0.0.1:3320).

## Ukuran dibanding plan bagian 8

`doctype_validate.rs` sesudah `rustfmt`: produksi 2.451 baris (2.100 tanpa komentar/baris kosong), uji 1.639
baris (termasuk data `CASES` 119 baris dan `ORACLE` 123 baris); di atas plan (produksi 1.100-1.500, uji 750-950) karena pemeriksaan yang butuh DB/meta dipecah menjadi bagian
murni dan bagian `Ctx` supaya pesan bisa diuji per pemeriksaan, trait `FieldsHost` untuk pemakaian ulang M6, parser
bentuk `json.loads`, dan manifest `dir()` untuk `check_fieldname_conflicts`. Tambahan gelombang ini: `error.rs` 18
baris, generator `gen_core_controllers.py` ±6 baris. Commit sebelumnya: `pystr.rs` predikat ±80 baris, tabel
terbangkit 229 baris, generator Unicode 99 baris.

## Lingkungan

- DB pribadi `karat_m5s13` + `var/sites-karat_m5s13` dari snapshot v5 (`scripts/karat-env.sh`, 15 Des ±08.55 WIB).
  Tidak ada `karat serve` (port 19313 tidak dipakai): semua bukti lewat uji crate.
- Percobaan container sekali pakai langsung (`docker run` image oracle terhadap DB pribadi, pola S12) ditolak
  pengaman sesi (alasan: melewati pengawasan); tidak diulang. Verifikasi oracle lewat OE resmi
  (`scripts/oracle-sandbox.sh`, slot `oe` res-lock).
- OE: percobaan 1 `serve` (15 Des 08.54-09.09 WIB) kode 3, kedua slot dipegang `OE-s09` (sejak 08.51) dan `OE-s14`
  (sejak 08.24); percobaan 2 (09.12-09.27) kode 3, slot dipegang `OE-s09` dan `OE-g1` (sejak 09.22); percobaan 3
  (mulai ±09.25, kode 3 pada 09.40 sesudah 900 detik) slot dipegang `OE-s09` dan `OE-g1`; run terpotong batas pemakaian sesudahnya. Sesudah resume
  kedua: percobaan 4 `serve` 15 Des 13.19 WIB berhasil (slot `oe` 2, impor snapshot ke `karat_m5s13_oe`), dua run skrip
  verifikasi (bagian 2), lalu `down --drop` ±13.34 WIB (DB OE dan user-nya dihapus, slot dilepas).
- Manifest `dir()` dibangkitkan ulang 15 Des 13.27 WIB dengan `docker run --rm --network none` image
  `karat-oracle:v16.63.1` (tanpa DB, 17 detik), seperti docstring generator.
- Worktree tahap `target/wt-s13` (target dir sendiri ±7,5 GB) dipakai untuk build dan uji tanpa perubahan belum
  di-commit tahap lain; working tree utama dan worktree diselaraskan dengan menyalin berkas S13.
- Pembersihan 15 Des ±13.55 WIB: `DROP DATABASE karat_m5s13`, `DROP USER 'karat_m5s13'@'%'` dan `@'10.0.2.1'`,
  `rm -rf var/sites-karat_m5s13`, `flush_karat_redis karat_m5s13` (8 kunci), OE `down --drop` (DB `karat_m5s13_oe`,
  user-nya, dan `target/oe/s13` terhapus; slot `oe` dilepas), `git worktree remove --force target/wt-s13` (beserta
  target dir ±7,5 GB; `/home` bebas 25 GB sesudahnya). Tidak ada `karat serve`, worker, atau salinan binary S13 yang
  tersisa; tidak ada dokumen e2e-/research-m5- di oracle hidup (oracle hidup tidak dipakai S13). Berkas kecil di scratch
  `m5-s13/` (skrip verifikasi, keluaran OE `oracle_vf2.json`) dibiarkan untuk G2.
- Pengamatan (bukan milik S13, tidak disentuh): container `jolly_goldwasser` (image oracle, `--network none`, `bash -c
  'cd sites && ../env/bin/python -I -'`, dibuat 15 Des 09.32 WIB, bersamaan dengan berkas scratch G1-fix
  `json_fixtures.cur.json`) masih hidup 13.20 WIB dengan proses python 99% CPU selama ±3 jam 44 menit; dilaporkan ke
  ORCH.
