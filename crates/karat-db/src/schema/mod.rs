//! MariaDB schema sync (FR-DB-8, M5-D10 a-b): port of `frappe/database/schema.py`, `frappe/database/mariadb/schema.py`,
//! the schema helpers of `frappe/database/mariadb/mysqlclient.py`, and `Database.sql_ddl`
//! (`frappe/database/database.py`).
//!
//! No dependency on `karat-meta` (M5-D10 a): the caller (`karat_meta::schema::table_spec`) builds the
//! [`TableSpec`] from the effective meta, including the resolution of a Link to a DocType with a UUID `autoname`
//! ([`ColumnSpec::link_is_uuid`]). All DDL goes through one [`sql_ddl`] (M5-D10 b).
//!
//! - Module [`type_map`]: the MariaDB `type_map` constants and the standard columns.
//! - Module [`column`]: [`ColumnSpec`] (`DbColumn`), [`get_definition`], `DbColumn.get_definition`, `default_changed*`,
//!   [`validate_column_name`], [`escape_default`] (`frappe.db.escape` of the mysqlclient connector).
//! - Module [`ddl`]: [`sql_ddl`].
//! - Module [`describe`]: `get_table_columns_description`, `get_column_index`, `has_index`, `get_column_type`,
//!   `get_row_size` (reads `information_schema` with parameter binding).
//! - Module [`table`]: [`TableSpec`], [`DbTable`] (`DBTable.validate`, `MariaDBTable.create`, `alter`,
//!   `run_alter`), [`drop_columns`], [`rename_column`]. Sequences: [`create_sequence`] ([`crate::sequence`]).

pub mod column;
pub mod ddl;
pub mod describe;
pub mod table;
pub mod type_map;

pub use crate::sequence::{SequenceOpts, create_sequence};
pub use column::{
    ColumnSpec, DbColumn, default_changed_for_time, escape_default, get_definition,
    get_definition_resolved, validate_column_name,
};
pub use ddl::{sql_ddl, sql_ddl_raw, sql_ddl_single};
pub use describe::{CurrentColumn, IndexRow};
pub use table::{DbTable, TableSpec, drop_columns, get_table_name, rename_column};
