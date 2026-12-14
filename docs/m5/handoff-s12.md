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
| Uji grep syarat selesai: `karat_db::schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` (pola `ALTER/CREATE/DROP/RENAME TABLE|INDEX|SEQUENCE|...` dan `` truncate ` `` di `crates/*/src` sebelum `#[cfg(test)]`, kecuali modul `karat_db::schema` dan `karat-difftest`) dan uji negatif pola; satu pengecualian sementara baris persis S9 (bagian Permintaan) | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **S9 (atau G2)**: `crates/karat-desk/src/misc/error_log.rs:clear_error_logs` (belum ter-commit saat S12 menulis
   uji grep) menjalankan `truncate` lewat `commit_and_chain` + `flush_after_commit` + `karat_db::execute`. Ganti dengan
   `karat_db::schema::sql_ddl(ctx, "truncate `tabError Log`")` (`database/database.py:truncate` -> `sql_ddl`; M5-D10 b
   "semua DDL lewat satu `sql_ddl`"): selain satu pintu, `sql_ddl` mengirim `BEGIN` lagi sesudah DDL sehingga statement
   sesudahnya tetap transaksional seperti mysqlclient `autocommit=False` (sesudah `TRUNCATE`, koneksi sqlx tanpa
   `BEGIN` ulang berjalan autocommit). Sesudah itu hapus entri `pending` di
   `crates/karat-db/src/schema/ddl.rs:tidak_ada_ddl_di_luar_sql_ddl` (path S12; boleh lewat G2).
