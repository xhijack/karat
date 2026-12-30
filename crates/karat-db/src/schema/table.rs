//! DocType tables (FR-DB-8): port of `frappe/database/schema.py:DBTable` (24-178, `DbColumn.build_for_alter_table`
//! 261-321) and `frappe/database/mariadb/schema.py:MariaDBTable` (`alter` 78-203, `run_alter` 205-238,
//! `has_duplicate_values`, `set_blank_values_to_default`, `alter_primary_key` 240-294), plus
//! `Database.drop_columns` (`database/database.py:1523-1526`) and `rename_column` (`mariadb/mysqlclient.py:314-326`).
//! New tables: `MariaDBTable.create` (11-76) with `DBTable.get_column_definitions`/`get_index_definitions`
//! (`database/schema.py:60-80`).
//!
//! The statement order is the same as upstream because every DDL commits in the middle of the request (M5-D10 b): the
//! set of changes is built first (reads `information_schema`), then the nullability `UPDATE`s, then four `ALTER TABLE`s
//! in order (`ADD COLUMN`, `DROP INDEX`, `MODIFY`/`ADD UNIQUE INDEX`/primary key, `ADD INDEX`), each through
//! [`super::ddl::sql_ddl`]. Upstream builds the `MODIFY` and `DROP INDEX` clauses from a `set` of Python objects
//! (random order per process); Karat uses the meta column order, then the DB column order for dropped uniques. The
//! final schema is the same; only the clause order of the DDL text can differ.

use super::column::{ColumnSpec, bold, is_text_type, validate_column_name};
use super::ddl::sql_ddl_raw;
use super::describe::{self, CurrentColumn};
use super::type_map::{
    CHILD_TABLE_COLUMNS, DEFAULT_COLUMNS, DEFAULT_SHORTCUTS, NotNullDefault, OPTIONAL_COLUMNS,
    STANDARD_VARCHAR_COLUMNS, VARCHAR_LEN, base_type, get_not_null_defaults, is_not_null_type,
};
use crate::DbError;
use crate::sequence::SequenceOpts;
use indexmap::IndexMap;
use karat_core::messages::MsgPrint;
use karat_core::model::is_numeric_fieldtype;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use std::collections::HashMap;

/// Input of [`DbTable`] from the effective meta (`DBTable.__init__`: `self.meta`), built by the caller that has the
/// meta (`karat_meta::schema::table_spec`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableSpec {
    /// DocType name as the caller requested it (`tab<doctype>`, not `meta.name`).
    pub doctype: String,
    /// `meta.get("istable")`.
    pub istable: bool,
    /// `meta.get("track_seen")`.
    pub track_seen: bool,
    /// `meta.get("is_virtual")`: no schema (`DBTable.sync`).
    pub is_virtual: bool,
    /// `meta.sort_field`.
    pub sort_field: Option<String>,
    /// `meta.autoname`.
    pub autoname: Option<String>,
    /// `meta.engine` as it is; empty = `InnoDB` (`mariadb/schema.py:MariaDBTable.create`).
    pub engine: Option<String>,
    /// `meta.row_format` as it is; empty = `Dynamic`.
    pub row_format: Option<String>,
    /// `meta.get_fieldnames_with_value(with_field_meta=True)` (fields with a value that are not virtual) in meta order.
    pub fields: Vec<ColumnSpec>,
}

/// `DBTable`/`MariaDBTable`: the columns that the meta wants (`self.columns`), the DB columns as read
/// (`self.current_columns`), and the list of changes.
#[derive(Debug, Clone, Default)]
pub struct DbTable {
    pub doctype: String,
    /// `tab<doctype>`.
    pub table_name: String,
    pub spec: TableSpec,
    /// `DBTable.is_new()`: the table is not in `frappe.db.get_tables()` (set by the caller from the table list cache).
    pub is_new: bool,
    /// `self.columns` (fieldname -> column; a duplicate fieldname overwrites the value at the first position, like
    /// `dict`).
    pub columns: IndexMap<String, ColumnSpec>,
    /// `self.current_columns`: `get_table_columns_description` keyed by `name.lower()`, ordinal order.
    pub current_columns: IndexMap<String, CurrentColumn>,
    pub add_column: Vec<ColumnSpec>,
    pub change_type: Vec<ColumnSpec>,
    pub change_nullability: Vec<ColumnSpec>,
    pub add_unique: Vec<ColumnSpec>,
    pub add_index: Vec<ColumnSpec>,
    pub drop_unique: Vec<ColumnSpec>,
    pub drop_index: Vec<ColumnSpec>,
    pub set_default: Vec<ColumnSpec>,
}

/// `frappe.utils.get_table_name(name)`: `tab<name>` except for names that start with `__`.
pub fn get_table_name(name: &str) -> String {
    if name.starts_with("__") {
        name.to_owned()
    } else {
        crate::table_name(name)
    }
}

/// MariaDB error number of a DB error (None for an error that is not from the server).
fn mysql_errno(e: &DbError) -> Option<(u16, String)> {
    match e {
        DbError::Sqlx(sqlx::Error::Database(db)) => db
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| (m.number(), m.message().to_owned())),
        _ => None,
    }
}

/// `{"fieldname": f, "fieldtype": "Text"}` (optional columns and `_seen`).
fn text_column(fieldname: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: fieldname.to_owned(),
        fieldtype: "Text".to_owned(),
        ..ColumnSpec::default()
    }
}

/// `{"fieldname": f, "fieldtype": "Data"}` (standard varchar columns in `DBTable.validate`).
fn data_column(fieldname: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: fieldname.to_owned(),
        fieldtype: "Data".to_owned(),
        ..ColumnSpec::default()
    }
}

/// `col.default or get_not_null_defaults(col.fieldtype)`: fills rows whose value cannot be kept.
fn fill_value(col: &ColumnSpec) -> Value {
    match col.default.as_deref() {
        Some(d) if !d.is_empty() => Value::from(d),
        _ => match get_not_null_defaults(&col.fieldtype) {
            NotNullDefault::EmptyStr => Value::from(""),
            NotNullDefault::Zero => Value::Int(0),
            NotNullDefault::None => Value::Null,
        },
    }
}

/// `col not in list` by Python object identity becomes a check by fieldname: add if the fieldname is not there yet.
fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

impl DbTable {
    /// `DBTable.__init__` + `get_columns_from_docfields` (`schema.py:24-44, 83-117`): fields with a value, then for a
    /// DocType that is not a child `OPTIONAL_COLUMNS` (Text) and `_seen` if `track_seen`.
    pub fn new(spec: TableSpec, is_new: bool) -> Self {
        let mut fields: Vec<ColumnSpec> = spec.fields.clone();
        if !spec.istable {
            fields.extend(OPTIONAL_COLUMNS.iter().map(|f| text_column(f)));
            if spec.track_seen {
                fields.push(text_column("_seen"));
            }
        }
        let mut columns = IndexMap::new();
        for col in fields {
            columns.insert(col.fieldname.clone(), col);
        }
        Self {
            doctype: spec.doctype.clone(),
            table_name: crate::table_name(&spec.doctype),
            spec,
            is_new,
            columns,
            ..Self::default()
        }
    }

    /// `MariaDBTable.create` (`mariadb/schema.py:11-76`): `CREATE TABLE` through `sql_ddl` (commit first), preceded by
    /// `create_sequence(check_not_exists=True)` for `autoincrement`. The `name` column: `bigint` (`autoincrement`),
    /// `uuid` (`UUID`), otherwise `varchar(140)`. Upstream's `issingle` branch does not exist here: a [`TableSpec`] is
    /// only made for a DocType that is not Single (`updatedb`).
    pub async fn create(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let query = self.create_query()?;
        if self.spec.autoname.as_deref() == Some("autoincrement") {
            let opts = SequenceOpts {
                check_not_exists: true,
                ..SequenceOpts::default()
            };
            super::create_sequence(ctx, &self.doctype, opts).await?;
        }
        super::sql_ddl(ctx, &query).await
    }

    /// `CREATE TABLE` text of [`DbTable::create`]. Column names pass [`validate_column_name`].
    fn create_query(&self) -> FrappeResult<String> {
        for (name, col) in &self.columns {
            if col.base_type().is_some() {
                validate_column_name(name)?;
            }
        }
        let name = match self.spec.autoname.as_deref() {
            Some("autoincrement") => "bigint".to_owned(),
            Some("UUID") => "uuid".to_owned(),
            _ => format!("varchar({VARCHAR_LEN})"),
        };
        let mut defs = vec![
            format!("name {name} primary key"),
            "creation datetime(6)".to_owned(),
            "modified datetime(6)".to_owned(),
            format!("modified_by varchar({VARCHAR_LEN})"),
            format!("owner varchar({VARCHAR_LEN})"),
            "docstatus tinyint not null default '0'".to_owned(),
            "idx int not null default '0'".to_owned(),
        ];
        // `get_column_definitions`: standard columns are skipped.
        let columns = || {
            self.columns
                .iter()
                .filter(|(k, _)| !DEFAULT_COLUMNS.contains(&k.as_str()))
        };
        defs.extend(columns().filter_map(|(k, c)| {
            Some(format!(
                "{} {}",
                crate::quote_ident(k),
                c.definition(false)?
            ))
        }));
        // `get_index_definitions`: `search_index` without `unique` (UNIQUE is already an index) and not a text type.
        defs.extend(
            self.columns
                .iter()
                .filter(|(_, c)| {
                    c.search_index && !c.unique && c.base_type().is_some_and(|t| !is_text_type(t))
                })
                .map(|(k, _)| format!("index {0}({0})", crate::quote_ident(k))),
        );
        if self.spec.istable {
            defs.extend(
                ["parent", "parentfield", "parenttype"]
                    .map(|c| format!("{c} varchar({VARCHAR_LEN})")),
            );
            defs.push("index parent(parent)".to_owned());
        } else {
            defs.push("index creation(creation)".to_owned());
            if self.spec.sort_field.as_deref() == Some("modified") {
                defs.push("index modified(modified)".to_owned());
            }
        }
        let engine = allowed(
            &self.spec.engine,
            "InnoDB",
            &["InnoDB", "MyISAM"],
            "Database Engine",
        )?;
        let row_format = allowed(
            &self.spec.row_format,
            "Dynamic",
            &["Dynamic", "Compressed"],
            "Row Format",
        )?;
        Ok(format!(
            "create table {} ({}) ENGINE={engine} ROW_FORMAT={} CHARACTER SET=utf8mb4 COLLATE=utf8mb4_unicode_ci", // ddl: via sql_ddl
            crate::quote_ident(&self.table_name),
            defs.join(", "),
            row_format.to_uppercase(),
        ))
    }

    /// `DBTable.setup_table_columns`.
    async fn setup_table_columns(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        for c in describe::table_columns_description(&mut ctx.db, &self.table_name).await? {
            self.current_columns.insert(c.name.to_lowercase(), c);
        }
        Ok(())
    }

    /// `DBTable.validate` (`schema.py:119-174`): a fieldname of `>= 64` characters is rejected, varchar length 1..1000,
    /// and a shrinking varchar goes back to its old length (msgprint, no error) if the longest data exceeds the new
    /// length. New tables are skipped.
    pub async fn validate(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        if self.is_new {
            return Ok(());
        }
        self.setup_table_columns(ctx).await?;
        let mut columns: Vec<ColumnSpec> = STANDARD_VARCHAR_COLUMNS
            .iter()
            .map(|f| data_column(f))
            .collect();
        if self.spec.istable {
            columns.extend(CHILD_TABLE_COLUMNS.iter().map(|f| data_column(f)));
        }
        columns.extend(self.columns.values().cloned());
        for col in columns {
            if col.fieldname.chars().count() >= 64 {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!(
                        "Fieldname is limited to 64 characters ({})",
                        bold(&col.fieldname)
                    ),
                ));
            }
            if base_type(&col.fieldtype) != Some("varchar") {
                continue;
            }
            let new_length = match col.length.unwrap_or(0) {
                0 => VARCHAR_LEN,
                l => l,
            };
            if !(1..=1000).contains(&new_length) {
                return Err(ctx.throw(
                    ExcType::ValidationError,
                    format!("Length of {} should be between 1 and 1000", col.fieldname),
                ));
            }
            // `self.current_columns.get(col.fieldname, {})`: lower-case keys, looked up with the fieldname as it is.
            let Some(current) = self.current_columns.get(&col.fieldname) else {
                continue;
            };
            let Some(current_length) = varchar_length(&current.column_type) else {
                continue;
            };
            if karat_core::pystr::cint_str(current_length) <= new_length {
                continue;
            }
            let current_length = current_length.to_owned();
            let sql = format!(
                "SELECT MAX(CHAR_LENGTH({})) FROM {}",
                crate::quote_ident(&col.fieldname),
                crate::quote_ident(&self.table_name)
            );
            let rows = match crate::sql(&mut ctx.db, &sql, &[]).await {
                Ok(rows) => rows,
                Err(e) if mysql_errno(&e).is_some_and(|(n, _)| n == 1054) => continue,
                Err(e) => return Err(e.into()),
            };
            let max_length = rows
                .first()
                .and_then(|r| r.values().next())
                .map_or(0, |v| karat_core::meta::value_cint(Some(v)));
            if max_length != 0 && max_length > new_length {
                if let Some(c) = self.columns.get_mut(&col.fieldname) {
                    c.length = Some(karat_core::pystr::cint_str(&current_length));
                }
                ctx.msgprint(MsgPrint::new(format!(
                    "Reverting length to {current_length} for '{}' in '{}'. Setting the length as {new_length} will cause truncation of data.",
                    col.fieldname, self.doctype
                )))?;
            }
        }
        Ok(())
    }

    /// `DbColumn.build_for_alter_table(current_def)` (`schema.py:261-321`).
    fn build_for_alter_table(&mut self, col: &ColumnSpec) -> FrappeResult<()> {
        let Some(column_type) = col.column_type() else {
            return Ok(());
        };
        // The name of an existing column is kept unless it holds an identifier delimiter.
        if col.fieldname.contains(['`', '\0']) {
            validate_column_name(&col.fieldname)?;
        }
        let text = is_text_type(&column_type);
        let Some(current) = self
            .current_columns
            .get(&col.fieldname.to_lowercase())
            .cloned()
        else {
            validate_column_name(&col.fieldname)?;
            self.add_column.push(col.clone());
            if !text {
                if col.unique {
                    self.add_unique.push(col.clone());
                }
                if col.search_index {
                    self.add_index.push(col.clone());
                }
            }
            return Ok(());
        };
        // MariaDB JSON = longtext in information_schema.
        if current.column_type != column_type
            && !(current.column_type == "longtext" && column_type == "json")
        {
            self.change_type.push(col.clone());
        }
        if col.unique && !current.unique && !text {
            self.add_unique.push(col.clone());
        } else if current.unique && !col.unique && !text {
            self.drop_unique.push(col.clone());
        }
        let default = col.default.as_deref();
        if col.default_changed(&current)?
            && !default.is_some_and(|d| DEFAULT_SHORTCUTS.contains(&d))
            && !default.unwrap_or_default().starts_with(':')
        {
            self.set_default.push(col.clone());
        }
        if let Some(nn) = col.not_nullable
            && nn != current.not_nullable
            && !is_not_null_type(&col.fieldtype)
        {
            self.change_nullability.push(col.clone());
        }
        if current.index && !col.search_index && !text {
            self.drop_index.push(col.clone());
        } else if !current.index && col.search_index && !text {
            self.add_index.push(col.clone());
        }
        Ok(())
    }

    /// `MariaDBTable.alter_primary_key` (`mariadb/schema.py:281-294`).
    async fn alter_primary_key(&self, ctx: &mut Ctx) -> FrappeResult<Option<String>> {
        let name_type = describe::column_type(&mut ctx.db, &self.doctype, "name")
            .await?
            .ok_or_else(|| FrappeError::new(ExcType::IndexError, "list index out of range"))?;
        let uuid = self.spec.autoname.as_deref() == Some("UUID");
        if uuid && name_type != "uuid" {
            let sql = format!(
                "SELECT `name` FROM {} LIMIT 1",
                crate::quote_ident(&self.table_name)
            );
            let rows = crate::sql(&mut ctx.db, &sql, &[]).await?;
            let has_value = rows
                .first()
                .is_some_and(|r| karat_core::meta::value_truthy(r.get("name")));
            if !has_value {
                return Ok(Some("modify name uuid".to_owned()));
            }
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "Primary key of doctype {} can not be changed as there are existing values.",
                    self.doctype
                ),
            ));
        }
        if !uuid && name_type == "uuid" {
            return Ok(Some(format!("modify name varchar({VARCHAR_LEN})")));
        }
        Ok(None)
    }

    /// `MariaDBTable.alter` (`mariadb/schema.py:78-203`); [`DbTable::validate`] fills `self.current_columns`.
    pub async fn alter(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        let cols: Vec<ColumnSpec> = self.columns.values().cloned().collect();
        for col in &cols {
            self.build_for_alter_table(col)?;
        }

        let add_column_query: Vec<String> = self
            .add_column
            .iter()
            .map(|c| {
                format!(
                    "ADD COLUMN {} {}",
                    crate::quote_ident(&c.fieldname),
                    c.definition(false).unwrap_or_default()
                )
            })
            .collect();

        // `set(self.change_type + self.set_default + self.change_nullability)`.
        let mut modify_names: Vec<String> = Vec::new();
        let mut columns_to_modify: Vec<&ColumnSpec> = Vec::new();
        for c in self
            .change_type
            .iter()
            .chain(&self.set_default)
            .chain(&self.change_nullability)
        {
            if !modify_names.contains(&c.fieldname) {
                modify_names.push(c.fieldname.clone());
                columns_to_modify.push(c);
            }
        }
        let mut modify_column_query: Vec<String> = columns_to_modify
            .iter()
            .map(|c| {
                format!(
                    "MODIFY {} {}",
                    crate::quote_ident(&c.fieldname),
                    c.definition(true).unwrap_or_default()
                )
            })
            .collect();
        if let Some(pk) = self.alter_primary_key(ctx).await? {
            modify_column_query.push(pk);
        }

        let mut add_index_query = Vec::new();
        for c in &self.add_index {
            if describe::column_index(&mut ctx.db, &self.table_name, &c.fieldname, false)
                .await?
                .is_none()
            {
                add_index_query.push(format!(
                    "ADD INDEX {}({})",
                    crate::quote_ident(&format!("{}_index", c.fieldname)),
                    crate::quote_ident(&c.fieldname)
                ));
            }
        }
        if self.spec.sort_field.as_deref() == Some("modified")
            && describe::column_index(&mut ctx.db, &self.table_name, "modified", false)
                .await?
                .is_none()
        {
            add_index_query.push("ADD INDEX `modified`(`modified`)".to_owned());
        }

        // The unique of a column that is gone from the meta is dropped too.
        let db_columns: Vec<(String, CurrentColumn)> = self
            .current_columns
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (col, current) in db_columns {
            if self.columns.contains_key(&col)
                || DEFAULT_COLUMNS.contains(&col.as_str())
                || OPTIONAL_COLUMNS.contains(&col.as_str())
                || current.is_generated
            {
                continue;
            }
            if describe::column_index(&mut ctx.db, &self.table_name, &col, true)
                .await?
                .is_none()
            {
                continue;
            }
            self.drop_unique.push(ColumnSpec {
                fieldname: current.name.clone(),
                fieldtype: current.column_type.clone(),
                search_index: current.index,
                unique: false,
                not_nullable: Some(current.not_nullable),
                ..ColumnSpec::default()
            });
        }

        let mut drop_index_query: Vec<String> = Vec::new();
        let drops: Vec<ColumnSpec> = self
            .drop_index
            .iter()
            .chain(&self.drop_unique)
            .cloned()
            .collect();
        for col in drops {
            if col.fieldname == "name" {
                continue;
            }
            let Some(current) = self
                .current_columns
                .get(&col.fieldname.to_lowercase())
                .cloned()
            else {
                continue;
            };
            if current.unique != col.unique
                && !col.unique
                && let Some(ix) =
                    describe::column_index(&mut ctx.db, &self.table_name, &col.fieldname, true)
                        .await?
            {
                push_unique(&mut drop_index_query, drop_index(&ix.key_name));
            }
            if current.index != col.search_index
                && !col.search_index
                && let Some(ix) =
                    describe::column_index(&mut ctx.db, &self.table_name, &col.fieldname, false)
                        .await?
            {
                push_unique(&mut drop_index_query, drop_index(&ix.key_name));
            }
        }

        let mut plain_indexes: HashMap<String, String> = HashMap::new();
        if !self.add_unique.is_empty() {
            for name in describe::plain_index_names(&mut ctx.db, &self.table_name).await? {
                plain_indexes.insert(name.to_lowercase(), name);
            }
        }
        for col in &self.add_unique {
            let f = &col.fieldname;
            let field = crate::quote_ident(f);
            match plain_indexes.get(&f.to_lowercase()) {
                Some(clash) if !drop_index_query.contains(&drop_index(clash)) => {
                    if ctx.flags.in_migrate
                        && self.current_columns.contains_key(&f.to_lowercase())
                        && self.has_duplicate_values(ctx, f).await?
                    {
                        println!(
                            "Kept plain index {clash} on {}: {f} has duplicate values, so it cannot be set as unique",
                            self.table_name
                        );
                        continue;
                    }
                    modify_column_query.push(format!(
                        "{}, ADD UNIQUE INDEX {field} ({field})",
                        drop_index(clash)
                    ));
                }
                _ => modify_column_query
                    .push(format!("ADD UNIQUE INDEX IF NOT EXISTS {field} ({field})")),
            }
        }

        let nullable_updates: Vec<ColumnSpec> = self
            .change_nullability
            .iter()
            .filter(|c| c.not_nullable == Some(true))
            .cloned()
            .collect();
        for col in nullable_updates {
            let field = crate::quote_ident(&col.fieldname);
            let sql = format!(
                "UPDATE {} SET {field} = ? WHERE {field} IS NULL",
                crate::quote_ident(&self.table_name)
            );
            if let Err(e) = crate::execute(&mut ctx.db, &sql, &[fill_value(&col)]).await {
                tracing::warn!(table = %self.table_name, field = %col.fieldname, "Failed to update data");
                return Err(e.into());
            }
        }

        self.run_alter(ctx, &add_column_query).await?;
        self.run_alter(ctx, &drop_index_query).await?;
        self.run_alter(ctx, &modify_column_query).await?;
        self.run_alter(ctx, &add_index_query).await?;
        Ok(())
    }

    /// `MariaDBTable.has_duplicate_values(fieldname)` (`mariadb/schema.py:240-251`).
    async fn has_duplicate_values(&self, ctx: &mut Ctx, fieldname: &str) -> FrappeResult<bool> {
        let field = crate::quote_ident(fieldname);
        let sql = format!(
            "SELECT {field} FROM {} WHERE {field} IS NOT NULL GROUP BY {field} HAVING COUNT(*) > 1 LIMIT 1",
            crate::quote_ident(&self.table_name)
        );
        Ok(!crate::sql(&mut ctx.db, &sql, &[]).await?.is_empty())
    }

    /// `MariaDBTable.set_blank_values_to_default()` (`mariadb/schema.py:253-279`): empty text in a column that becomes
    /// a number is set to the default. `true` if any row changed.
    async fn set_blank_values_to_default(&self, ctx: &mut Ctx) -> FrappeResult<bool> {
        let mut updated = false;
        let table = crate::quote_ident(&self.table_name);
        for col in &self.change_type {
            let from_text = self
                .current_columns
                .get(&col.fieldname.to_lowercase())
                .is_some_and(|c| {
                    ["varchar", "char", "text"]
                        .iter()
                        .any(|t| c.column_type.starts_with(t))
                });
            if !is_numeric_fieldtype(&col.fieldtype) || !from_text {
                continue;
            }
            let field = crate::quote_ident(&col.fieldname);
            let sql = format!("SELECT {field} FROM {table} WHERE TRIM({field}) = '' LIMIT 1");
            if crate::sql(&mut ctx.db, &sql, &[]).await?.is_empty() {
                continue;
            }
            let sql = format!("UPDATE {table} SET {field} = ? WHERE TRIM({field}) = ''");
            crate::execute(&mut ctx.db, &sql, &[fill_value(col)]).await?;
            updated = true;
        }
        Ok(updated)
    }

    /// `MariaDBTable.run_alter(query_parts)` (`mariadb/schema.py:205-238`): one `ALTER TABLE` through `sql_ddl`; 1062
    /// -> "{fieldname} field cannot be set as unique in {table}, as there are non-unique existing values" (fieldname =
    /// `str(e).split("'")[-2]`), 1292 (`ER.TRUNCATED_WRONG_VALUE`) -> "Cannot change field type in {doctype}: some
    /// existing values cannot be converted to the new type" titled "Incompatible Values", other errors are passed on.
    /// During migrate, empty text that causes 1292 is set to the default ([`Self::set_blank_values_to_default`]), then
    /// the same `ALTER TABLE` is retried once.
    pub async fn run_alter(&self, ctx: &mut Ctx, query_parts: &[String]) -> FrappeResult<()> {
        if query_parts.is_empty() {
            return Ok(());
        }
        let query = format!(
            "ALTER TABLE {} {}", // ddl: via sql_ddl
            crate::quote_ident(&self.table_name),
            query_parts.join(", ")
        );
        let in_migrate = ctx.flags.in_migrate;
        let mut coerce_blanks = in_migrate;
        let e = loop {
            let Err(e) = sql_ddl_raw(ctx, &query).await else {
                return Ok(());
            };
            if in_migrate {
                println!("Failed to alter schema using query: {query}");
            } else {
                tracing::warn!(%query, "Failed to alter schema using query");
            }
            let truncated = mysql_errno(&e).is_some_and(|(n, _)| n == 1292);
            if !(truncated && coerce_blanks && self.set_blank_values_to_default(ctx).await?) {
                break e;
            }
            coerce_blanks = false;
        };
        match mysql_errno(&e) {
            Some((1062, msg)) => {
                // MySQLdb's `str(e)` = `(errno, repr(message))`.
                let s = format!("(1062, {})", karat_core::pystr::repr_str(&msg));
                let parts: Vec<&str> = s.split('\'').collect();
                let Some(fieldname) = parts.len().checked_sub(2).and_then(|i| parts.get(i)) else {
                    return Err(FrappeError::new(ExcType::IndexError, "list index out of range"));
                };
                Err(ctx.throw(
                    ExcType::ValidationError,
                    format!(
                        "{fieldname} field cannot be set as unique in {}, as there are non-unique existing values",
                        self.table_name
                    ),
                ))
            }
            Some((1292, _)) => Err(ctx.throw_with(
                MsgPrint::new(format!(
                    "Cannot change field type in {}: some existing values cannot be converted to the new type",
                    self.doctype
                ))
                .raise(ExcType::ValidationError)
                .indicator("red")
                .title("Incompatible Values"),
            )),
            _ => Err(e.into()),
        }
    }
}

fn drop_index(name: &str) -> String {
    format!("DROP INDEX {}", crate::quote_ident(name)) // ddl: via sql_ddl
}

/// `engine` and `row_format`: `meta.get(key) or default`, limited to the DocType Select options
/// (`core/doctype/doctype/doctype.json`).
fn allowed(
    value: &Option<String>,
    default: &'static str,
    options: &[&'static str],
    label: &str,
) -> FrappeResult<&'static str> {
    let Some(value) = value.as_deref().filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    options
        .iter()
        .find(|o| o.eq_ignore_ascii_case(value))
        .copied()
        .ok_or_else(|| {
            FrappeError::throw(
                ExcType::ValidationError,
                format!(
                    "{label} cannot be \"{value}\". It should be one of {}",
                    options.join(", ")
                ),
            )
        })
}

/// `VARCHAR_CAST_PATTERN.findall(current_type)[0]` (`varchar\(([\d]+)\)`): the first varchar length digits.
fn varchar_length(column_type: &str) -> Option<&str> {
    let mut rest = column_type;
    while let Some(i) = rest.find("varchar(") {
        let after = &rest[i + "varchar(".len()..];
        let digits = after
            .char_indices()
            .find(|(_, c)| !c.is_ascii_digit())
            .map_or(after.len(), |(j, _)| j);
        if digits > 0 && after[digits..].starts_with(')') {
            return Some(&after[..digits]);
        }
        rest = after;
    }
    None
}

/// `frappe.db.drop_columns(doctype, columns)` (`database/database.py:1523-1526`): one `ALTER TABLE ... DROP `a`,
/// DROP `b`` through `sql_ddl` (an empty list becomes a syntax error like upstream).
pub async fn drop_columns(ctx: &mut Ctx, doctype: &str, columns: &[String]) -> FrappeResult<()> {
    let drops: Vec<String> = columns
        .iter()
        .map(|c| format!("DROP {}", crate::quote_ident(c)))
        .collect();
    super::sql_ddl(
        ctx,
        &format!(
            "ALTER TABLE {} {}", // ddl: via sql_ddl
            crate::quote_ident(&get_table_name(doctype)),
            drops.join(", ")
        ),
    )
    .await
}

/// `frappe.db.rename_column(doctype, old, new)` (`mariadb/mysqlclient.py:314-326`): `CHANGE COLUMN` with only the type
/// of the old column (NOT NULL, DEFAULT, and other attributes are lost, as upstream). Missing old column ->
/// `IndexError` (`get_column_type` `[0]`). The new fieldname is not validated here (DEV-49 in the caller, S16).
pub async fn rename_column(
    ctx: &mut Ctx,
    doctype: &str,
    old_column_name: &str,
    new_column_name: &str,
) -> FrappeResult<()> {
    let current_data_type = describe::column_type(&mut ctx.db, doctype, old_column_name)
        .await?
        .ok_or_else(|| FrappeError::new(ExcType::IndexError, "list index out of range"))?;
    super::sql_ddl(
        ctx,
        &format!(
            "ALTER TABLE {} CHANGE COLUMN {} {} {current_data_type}", // ddl: via sql_ddl
            crate::quote_ident(&get_table_name(doctype)),
            crate::quote_ident(old_column_name),
            crate::quote_ident(new_column_name)
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn varchar_length_from_type() {
        assert_eq!(varchar_length("varchar(140)"), Some("140"));
        assert_eq!(varchar_length("text"), None);
        assert_eq!(varchar_length("varchar()"), None);
        assert_eq!(varchar_length("varchar(x) varchar(12)"), Some("12"));
    }

    fn field(fieldname: &str, fieldtype: &str) -> ColumnSpec {
        ColumnSpec {
            fieldname: fieldname.into(),
            fieldtype: fieldtype.into(),
            ..ColumnSpec::default()
        }
    }

    /// Definition order of `MariaDBTable.create`: standard columns, fields, field indexes, then the
    /// `creation`/`modified` indexes.
    #[test]
    fn create_plain_table() {
        let spec = TableSpec {
            doctype: "KT X".into(),
            sort_field: Some("modified".into()),
            fields: vec![
                ColumnSpec {
                    search_index: true,
                    ..field("kode", "Data")
                },
                ColumnSpec {
                    search_index: true,
                    unique: true,
                    ..field("unik", "Data")
                },
                ColumnSpec {
                    search_index: true,
                    ..field("isi", "Small Text")
                },
                field("n", "Int"),
                field("owner", "Data"),
                field("table", "Table"),
            ],
            ..TableSpec::default()
        };
        assert_eq!(
            DbTable::new(spec, true).create_query().unwrap(),
            "create table `tabKT X` (name varchar(140) primary key, creation datetime(6), modified datetime(6), \
             modified_by varchar(140), owner varchar(140), docstatus tinyint not null default '0', \
             idx int not null default '0', `kode` varchar(140), `unik` varchar(140) UNIQUE, `isi` text, \
             `n` int(11) NOT NULL DEFAULT 0, `_user_tags` text, `_comments` text, `_assign` text, `_liked_by` text, \
             index `kode`(`kode`), index creation(creation), index modified(modified)) \
             ENGINE=InnoDB ROW_FORMAT=DYNAMIC CHARACTER SET=utf8mb4 COLLATE=utf8mb4_unicode_ci"
        );
    }

    #[test]
    fn create_child_autoincrement_and_uuid_tables() {
        let spec = |autoname: &str, istable| TableSpec {
            doctype: "KT Y".into(),
            istable,
            autoname: Some(autoname.into()),
            sort_field: Some("modified".into()),
            ..TableSpec::default()
        };
        let q = DbTable::new(spec("autoincrement", true), true)
            .create_query()
            .unwrap();
        assert!(q.contains("(name bigint primary key, "), "{q}");
        assert!(
            q.contains(
                "parent varchar(140), parentfield varchar(140), parenttype varchar(140), index parent(parent)) ENGINE"
            ),
            "{q}"
        );
        assert!(!q.contains("index creation"), "{q}");
        let q = DbTable::new(spec("UUID", false), true)
            .create_query()
            .unwrap();
        assert!(q.contains("(name uuid primary key, "), "{q}");
    }

    /// Column names are validated; fields without a column are skipped.
    #[test]
    fn column_names_are_validated() {
        let table = |name: &str, fieldtype: &str, is_new| {
            let spec = TableSpec {
                doctype: "KT X".into(),
                fields: vec![field(name, fieldtype)],
                ..TableSpec::default()
            };
            DbTable::new(spec, is_new)
        };
        let e = table("a b", "Data", true).create_query().unwrap_err();
        assert_eq!(e.exc, ExcType::InvalidColumnName);
        assert!(table("a b", "Section Break", true).create_query().is_ok());

        let mut t = table("a b", "Data", false);
        let current = CurrentColumn {
            name: "a b".into(),
            column_type: "varchar(140)".into(),
            ..CurrentColumn::default()
        };
        t.current_columns.insert("a b".into(), current);
        assert!(t.build_for_alter_table(&field("a b", "Data")).is_ok());
    }

    #[test]
    fn create_engine_and_row_format() {
        let make = |engine: &str, row_format: &str| {
            DbTable::new(
                TableSpec {
                    doctype: "KT Z".into(),
                    engine: Some(engine.into()),
                    row_format: Some(row_format.into()),
                    ..TableSpec::default()
                },
                true,
            )
            .create_query()
        };
        assert!(
            make("MyISAM", "Compressed")
                .unwrap()
                .contains("ENGINE=MyISAM ROW_FORMAT=COMPRESSED ")
        );
        assert!(
            make("", "")
                .unwrap()
                .contains("ENGINE=InnoDB ROW_FORMAT=DYNAMIC ")
        );
        assert_eq!(make("Aria", "").unwrap_err().exc, ExcType::ValidationError);
    }

    #[test]
    fn optional_and_seen_columns() {
        let spec = TableSpec {
            doctype: "KT X".into(),
            track_seen: true,
            fields: vec![ColumnSpec {
                fieldname: "a".into(),
                fieldtype: "Data".into(),
                ..ColumnSpec::default()
            }],
            ..TableSpec::default()
        };
        let t = DbTable::new(spec.clone(), false);
        let names: Vec<&str> = t.columns.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "a",
                "_user_tags",
                "_comments",
                "_assign",
                "_liked_by",
                "_seen"
            ]
        );
        assert_eq!(t.table_name, "tabKT X");
        let child = DbTable::new(
            TableSpec {
                istable: true,
                ..spec
            },
            false,
        );
        assert_eq!(child.columns.len(), 1);
        assert_eq!(get_table_name("__Auth"), "__Auth");
        assert_eq!(get_table_name("User"), "tabUser");
    }
}
