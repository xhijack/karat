# Serah terima M5 tahap S12 (gelombang 2): Customize I, schema sync dan DDL

S12 mengerjakan schema sync MariaDB ([plan.md](plan.md) bagian 3.2 S12, M5-D10 a-c, FR-DB-8): `karat-db/src/schema/`
(`type_map`, `get_definition`, `DbColumn.get_definition`, `default_changed*`, `validate_column_name`, `escape_default`,
`describe`, `DBTable.validate`, `MariaDBTable.alter`, `run_alter`, `drop_columns`, `rename_column`, `sql_ddl`) dan
`karat_meta::schema::{table_spec, updatedb, trim_table}`. Port 19312, DB `karat_m5s12`, OE 19712/19812/19912 (DB
`karat_m5s12_oe`). Pemakai: S16 (Custom Field, Property Setter, Customize Form; interfaces.md bagian 10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka: modul `karat_db::schema` (`type_map`, `column`: `ColumnSpec`/`DbColumn`, `get_definition`, `get_definition_resolved`, `DbColumn::definition`, `escape_default`, `validate_column_name` versi ASCII; `ddl::sql_ddl`; `table::{TableSpec, DbTable::new}`), signature `karat_meta::schema::updatedb` (badan sementara galat bertipe), handoff | selesai | (commit ini) |
