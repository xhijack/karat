//! Schema sync MariaDB (FR-DB-8, M5-D10 a-b): port `frappe/database/schema.py`, `frappe/database/mariadb/schema.py`,
//! helper skema `frappe/database/mariadb/mysqlclient.py`, dan `Database.sql_ddl` (`frappe/database/database.py`).
//!
//! Tanpa ketergantungan ke `karat-meta` (M5-D10 a): pemanggil (`karat_meta::schema::table_spec`) menyusun
//! [`TableSpec`] dari meta efektif, termasuk resolusi Link ke DocType ber-`autoname` UUID
//! ([`ColumnSpec::link_is_uuid`]). Semua DDL lewat satu [`sql_ddl`] (M5-D10 b).
//!
//! - Modul [`type_map`]: konstanta `type_map` MariaDB dan kolom standar.
//! - Modul [`column`]: [`ColumnSpec`] (`DbColumn`), [`get_definition`], `DbColumn.get_definition`,
//!   `default_changed*`, [`validate_column_name`], [`escape_default`] (`frappe.db.escape` konektor mysqlclient).
//! - Modul [`ddl`]: [`sql_ddl`].
//! - Modul [`describe`]: `get_table_columns_description`, `get_column_index`, `has_index`, `get_column_type`,
//!   `get_row_size` (baca `information_schema` dengan parameter binding).
//! - Modul [`table`]: [`TableSpec`], [`DbTable`] (`DBTable.validate`, `MariaDBTable.alter`, `run_alter`),
//!   [`drop_columns`], [`rename_column`].

pub mod column;
pub mod ddl;
pub mod describe;
pub mod table;
pub mod type_map;

pub use column::{
    ColumnSpec, DbColumn, default_changed_for_time, escape_default, get_definition,
    get_definition_resolved, validate_column_name,
};
pub use ddl::{sql_ddl, sql_ddl_raw};
pub use describe::{CurrentColumn, IndexRow};
pub use table::{DbTable, TableSpec, drop_columns, get_table_name, rename_column};
