# Serah terima M5 tahap S12 (gelombang 2): Customize I, schema sync dan DDL

S12 mengerjakan schema sync MariaDB ([plan.md](plan.md) bagian 3.2 S12, M5-D10 a-c, FR-DB-8): `karat-db/src/schema/`
(`type_map`, `get_definition`, `DbColumn.get_definition`, `default_changed*`, `validate_column_name`, `escape_default`,
`describe`, `DBTable.validate`, `MariaDBTable.alter`, `run_alter`, `drop_columns`, `rename_column`, `sql_ddl`) dan
`karat_meta::schema::{table_spec, updatedb, trim_table}`. Port 19312, DB `karat_m5s12`, OE 19712/19812/19912 (DB
`karat_m5s12_oe`). Pemakai: S16 (Custom Field, Property Setter, Customize Form; interfaces.md bagian 10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka: modul `karat_db::schema` (`type_map`, `column`: `ColumnSpec`/`DbColumn`, `get_definition`, `get_definition_resolved`, `DbColumn::definition`, `escape_default`, `validate_column_name` versi ASCII; `ddl::sql_ddl`; `table::{TableSpec, DbTable::new}`), signature `karat_meta::schema::updatedb` (badan sementara galat bertipe), handoff | selesai | `d864b3c` |
| Badan: `describe` (`get_table_columns_description`, `get_column_index` termasuk index gabungan, `has_index`, `get_column_type`, `get_row_size` tanpa filter skema), `DbColumn::default_changed*` dan `default_changed_for_time`, `table` (`DBTable.validate`, `build_for_alter_table`, `MariaDBTable.alter` empat ALTER, `alter_primary_key`, `run_alter` 1062/1292, `drop_columns`, `rename_column`); `karat_meta::schema::{column_spec, table_spec, updatedb, trim_table, delete_table_columns}`; baris S-META-10 (`DbTable.create` D-4) | selesai | (commit ini) |
| Uji DB `karat_meta::schema::tests` (`updatedb_kt_customize_db`: Custom Field setiap fieldtype bernilai di KT Customize, tiga ALTER masing-masing didahului Commit+Begin, Commit di akhir, panggilan kedua tanpa DDL, Int unique 1062 dengan Custom Field yatim ter-commit, Single dilewati, `Wrong doctype`; `trim_table_kolom_yatim_db`), prefix Redis dan epoch sendiri (A9), serial; alias kolom `information_schema` di `describe` (MariaDB mengembalikan nama kolom huruf besar); generator golden `oracle/scripts/gen_get_definition.py` (mode `unit` dan `ddl`) | selesai | `d678503` |
| Uji grep syarat selesai: `karat_db::schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` (pola `ALTER/CREATE/DROP/RENAME TABLE|INDEX|SEQUENCE|...` dan `` truncate ` `` di `crates/*/src` sebelum `#[cfg(test)]`, kecuali modul `karat_db::schema` dan `karat-difftest`) dan uji negatif pola; satu pengecualian sementara baris persis S9 (bagian Permintaan) | selesai | `19171ec` |
| schema-noop (syarat selesai) atas skema buatan Karat: `schema::tests::sisakan_skema_untuk_schema_noop` (manual, `--ignored`) menyisakan 34 kolom Custom Field `custom_s12_*` (setiap fieldtype `type_map`, termasuk Link UUID, Int length 15, Currency precision 2, Check default 1, Data unique, Select ber-index, JSON) di `tabKT Customize`, lalu `ROUNDTRIP_STAGE=S12 scripts/roundtrip.sh karat_m5s12 --copy` (14 Des 21.09-21.15 WIB, log `target/roundtrip/s12-noop/`): `schema-noop.json` = `noop_checked` 335, `ddl` 0, `errors` 0 (**lulus**); migrate di salinan juga tanpa perubahan skema (7.493 baris). Status keseluruhan skrip GAGAL hanya karena langkah 1 membandingkan dengan skema DB oracle hidup yang tidak memuat kolom uji (beda = tepat 34 kolom `custom_s12_*`, `schema-base.diff`), bukan bagian syarat ini. Sesudahnya DB pribadi dibersihkan (`updatedb_kt_customize_db`), skema `tabKT Customize`/`tabCustom Field` = pristine (md5 information_schema sama) | selesai | `7e1f7d3` |
| Golden Frappe dan uji `crates/karat-db/tests/schema_db.rs`: `get_definition.v16.63.1.json` (matriks 1.480 kasus, 12 kasus Link ber-`options` termasuk `kt uuid`, 71 `DbColumn.get_definition`, 15 `escape`, 32 `default_changed`, 11 `validate_column_name`) dan `get_definition.ddl.v16.63.1.json` (create dua tabel probe; fase p1 tambah 49 field setiap fieldtype + virtual + break, p2 ubah tipe/default/unique/index/nullability/panjang + `sort_field` modified, p3 unique kolom yang hilang dari meta + index plain bernama sama + index gabungan, p4 idempoten (tetap `MODIFY` default ber-kutip dan `%`, bug upstream ditiru), e0-e7 galat 1062, 1292 "Incompatible Values", revert panjang varchar, fieldname 64, panjang 1001, `InvalidColumnName`, Int unique pada tabel berisi). Dibangkitkan di container sekali pakai dari image oracle atas DB pribadi `karat_m5s12` + Redis sementara 19812 (kedua slot OE dipegang S9/S14 selama >30 menit; dua kali `serve` menunggu, satu kode 3). Semua 9 uji lulus percobaan pertama kecuali satu (pesan `throw` tanpa Ctx dibandingkan lewat `pending_message`); uji mutasi (escape `%` tidak digandakan) membuat `ddl_fase_sama_dengan_frappe` gagal 8 beda | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **S9 (atau G2)**: `crates/karat-desk/src/misc/error_log.rs:clear_error_logs` (belum ter-commit saat S12 menulis
   uji grep) menjalankan `truncate` lewat `commit_and_chain` + `flush_after_commit` + `karat_db::execute`. Ganti dengan
   `karat_db::schema::sql_ddl(ctx, "truncate `tabError Log`")` (`database/database.py:truncate` -> `sql_ddl`; M5-D10 b
   "semua DDL lewat satu `sql_ddl`"): selain satu pintu, `sql_ddl` mengirim `BEGIN` lagi sesudah DDL sehingga statement
   sesudahnya tetap transaksional seperti mysqlclient `autocommit=False` (sesudah `TRUNCATE`, koneksi sqlx tanpa
   `BEGIN` ulang berjalan autocommit). Sesudah itu hapus entri `pending` di
   `crates/karat-db/src/schema/ddl.rs:tidak_ada_ddl_di_luar_sql_ddl` (path S12; boleh lewat G2).

## 1. Antarmuka nyata

Signature terkunci interfaces.md bagian 10 ada di kode dengan nama, urutan argumen, dan tipe kembali yang sama:
`karat_db::schema::get_definition(fieldtype, precision: Option<&str>, length: Option<i64>, options: Option<&str>) ->
Option<String>`, `karat_db::schema::DbTable`, `karat_db::schema::sql_ddl(ctx, sql) -> FrappeResult<()>`,
`karat_meta::schema::updatedb(ctx, doctype) -> FrappeResult<()>`. Catatan untuk ORCH (interfaces.md bagian 10):
`get_definition` tidak meresolusi Link ke DocType UUID karena `karat-db` tanpa meta (M5-D10 a); `options` diterima
tetapi tidak mengubah hasil. Jalur skema memakai `ColumnSpec::link_is_uuid` yang diisi `karat_meta::schema::table_spec`
(`get_definition_resolved`). Tambahan aditif yang boleh dipakai S16:

| Antarmuka | Path | Upstream |
| --- | --- | --- |
| `type_map::{TYPE_MAP, type_of, base_type, VARCHAR_LEN, MAX_COLUMN_LENGTH, OPTIONAL_COLUMNS, DEFAULT_SHORTCUTS, STANDARD_VARCHAR_COLUMNS, DEFAULT_COLUMNS, CHILD_TABLE_COLUMNS, CONFIGURABLE_DECIMAL_TYPES, DEFAULT_DECIMAL_LENGTH, DEFAULT_DECIMAL_PRECISION, MAX_DECIMAL_LENGTH, NOT_NULL_TYPES, MAX_ROW_SIZE_LIMIT, get_not_null_defaults, NotNullDefault}` | `crates/karat-db/src/schema/type_map.rs` | `mariadb/mysqlclient.py:setup_type_map`, `database/database.py:Database` 92-99, `database/schema.py` 11-14/179, `utils/defaults.py:get_not_null_defaults` |
| `ColumnSpec` (= `DbColumn`) `{fieldname, fieldtype, length, default, search_index, options, unique, precision, not_nullable, link_is_uuid}`, `column_type()`, `definition(for_modification)`, `default_changed(&CurrentColumn) -> FrappeResult<bool>`, `default_changed_for_decimal`; `get_definition_resolved(fieldtype, precision, length, link_is_uuid)`, `default_changed_for_time(cur, new)`, `escape_default(s)`, `validate_column_name(n) -> Result<&str, FrappeError>` (versi ASCII, lihat bagian "Beda kecil") | `crates/karat-db/src/schema/column.rs` | `database/schema.py:get_definition`, `DbColumn`, `validate_column_name`; `mariadb/mysqlclient.py:MariaDBDatabase.escape` |
| `sql_ddl_raw(ctx, sql) -> Result<(), DbError>` (nomor error MariaDB tetap terbaca) | `crates/karat-db/src/schema/ddl.rs` | `database/database.py:sql_ddl` |
| `describe::{CurrentColumn, IndexRow, table_columns_description, column_type, has_index, column_index, plain_index_names, row_size}` (semua atas `&mut Tx`) | `crates/karat-db/src/schema/describe.rs` | `mariadb/mysqlclient.py:get_table_columns_description`, `get_column_type`, `has_index`, `get_column_index`, `get_row_size` |
| `TableSpec {doctype, istable, track_seen, is_virtual, sort_field, autoname, fields}`, `DbTable::new(spec, is_new)`, `DbTable::{validate, alter, run_alter}`, field daftar perubahan publik (`add_column`, `change_type`, ...), `drop_columns(ctx, doctype, &[String])`, `rename_column(ctx, doctype, old, new)`, `get_table_name` | `crates/karat-db/src/schema/table.rs` | `database/schema.py:DBTable`, `mariadb/schema.py:MariaDBTable`, `database/database.py:drop_columns`, `mariadb/mysqlclient.py:rename_column`, `utils/__init__.py:get_table_name` |
| `column_spec(&MetaRow, link_is_uuid) -> ColumnSpec`, `table_spec(ctx, &DocMeta) -> Result<TableSpec, MetaError>`, `updatedb`, `trim_table(ctx, doctype, dry_run) -> FrappeResult<Vec<String>>`, `delete_table_columns(ctx, doctype)` | `crates/karat-meta/src/schema.rs` | `database/schema.py:DBTable.get_columns_from_docfields`, `mariadb/mysqlclient.py:updatedb`, `model/meta.py:trim_table` |

Pemakaian oleh S16:

- Custom Field `on_update`: `karat_meta::clear_doctype_cache(ctx, dt)` lalu `karat_meta::schema::updatedb(ctx, dt)`.
  `updatedb` meng-commit di tengah request (tulisan Custom Field sebelumnya ikut ter-commit, Custom Field yatim
  upstream tertiru) dan menjalankan antrean after-commit (`flush_after_commit`) di setiap commit.
- `rename_fieldname` (DEV-49): `validate_column_name(new)?` lalu `karat_db::schema::rename_column`.
- `trim_table`/`get_orphaned_columns`: `karat_meta::schema::trim_table(ctx, dt, dry_run)`; urutan daftar = urutan kolom
  tabel (upstream urutan `set` Python, tidak deterministik).
- `get_row_size_utilization`: `karat_db::schema::describe::row_size(&mut ctx.db, dt)` (None = `int(None)` `TypeError`
  upstream, ditangkap menjadi `0.0`), lalu `flt(size / MAX_ROW_SIZE_LIMIT * 100, 2)`.
- `validate_fieldtype_length` memakai `type_map::type_of(fieldtype)` (panjang `type_map`, bukan `length` baru).

## 2. Cara uji

```text
KARAT_DB=karat_m5s12 KARAT_SITES_DIR=var/sites-karat_m5s12 scripts/karat-env.sh
cargo test -p karat-db --lib schema                       # unit: get_definition, escape, definition, uji grep DDL
cargo test -p karat-db --test schema_db golden            # golden Frappe tanpa DB
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-db --test schema_db      # + fase DDL, sql_ddl
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema        # updatedb, trim_table
```

Golden dibangkitkan ulang di OE (image oracle yang sama; prosedur handoff-s02 "Prosedur OE terbukti"):

```text
export SANDBOX_STAGE=s12 SANDBOX_DB=karat_m5s12_oe SANDBOX_HTTP_PORT=19712 SANDBOX_REDIS_PORT=19812
scripts/oracle-sandbox.sh serve
scripts/oracle-sandbox.sh exec env/bin/python -I - unit < oracle/scripts/gen_get_definition.py \
  > crates/karat-db/tests/data/get_definition.v16.63.1.json
scripts/oracle-sandbox.sh exec env/bin/python -I - ddl < oracle/scripts/gen_get_definition.py \
  > crates/karat-db/tests/data/get_definition.ddl.v16.63.1.json
scripts/oracle-sandbox.sh down
```

schema-noop (syarat selesai): skema buatan `updatedb` Karat dibiarkan di DB pribadi lalu `scripts/roundtrip.sh`
(--copy) menjalankan `MariaDBTable(dt).validate(); alter()` Frappe atas semua DocType dengan `sql_ddl` direkam:

```text
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema::tests::sisakan -- --ignored
ROUNDTRIP_STAGE=S12 ROUNDTRIP_SITES=$PWD/var/sites-karat_m5s12 scripts/roundtrip.sh karat_m5s12 --copy
# baca target/roundtrip/<log>/schema-noop.json: noop_checked > 0, ddl [], errors []
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema::tests::updatedb   # membersihkan
```

## 3. Skenario

Tidak ada skenario difftest baru: `updatedb`/`sql_ddl` tidak punya endpoint HTTP sendiri sampai S16 (Custom Field,
Property Setter, Customize Form; skenario `write/customize/*` milik S16, `isolation: reset`). Bukti paritas S12 =
golden Python Frappe (OE) + uji DB + schema-noop (plan bagian 3.2 S12 "Syarat selesai").
