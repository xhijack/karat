//! Tabel DocType (FR-DB-8): port `frappe/database/schema.py:DBTable` (24-178, `DbColumn.build_for_alter_table`
//! 261-321) dan `frappe/database/mariadb/schema.py:MariaDBTable` (`alter` 78-203, `run_alter` 205-238,
//! `alter_primary_key` 281-294), ditambah `Database.drop_columns` (`database/database.py:1523-1526`) dan
//! `rename_column` (`mariadb/mysqlclient.py:314-326`). `MariaDBTable.create` (tabel baru) D-4 S-META-10 di
//! `karat_meta::schema::updatedb` (FR-DESK-10 M6).
//!
//! Urutan statement sama dengan upstream karena setiap DDL meng-commit di tengah request (M5-D10 b): kumpulan
//! perubahan dibangun dulu (baca `information_schema`), lalu `UPDATE` nullability, lalu empat `ALTER TABLE` berurutan
//! (`ADD COLUMN`, `DROP INDEX`, `MODIFY`/`ADD UNIQUE INDEX`/kunci primer, `ADD INDEX`), masing-masing lewat
//! [`super::ddl::sql_ddl`]. Upstream menyusun klausa `MODIFY` dan `DROP INDEX` dari `set` objek Python (urutan
//! acak per proses); Karat memakai urutan kolom meta, lalu kolom DB untuk unique yang dibuang. Skema akhirnya sama;
//! hanya teks DDL yang bisa berbeda urutan klausanya.

use super::column::{ColumnSpec, bold, is_text_type, validate_column_name};
use super::ddl::sql_ddl_raw;
use super::describe::{self, CurrentColumn};
use super::type_map::{
    CHILD_TABLE_COLUMNS, DEFAULT_COLUMNS, DEFAULT_SHORTCUTS, NotNullDefault, OPTIONAL_COLUMNS,
    STANDARD_VARCHAR_COLUMNS, VARCHAR_LEN, base_type, get_not_null_defaults, is_not_null_type,
};
use crate::DbError;
use indexmap::IndexMap;
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use std::collections::HashMap;

/// Bahan [`DbTable`] dari meta efektif (`DBTable.__init__`: `self.meta`), disusun pemanggil yang punya meta
/// (`karat_meta::schema::table_spec`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableSpec {
    /// Nama DocType seperti diminta pemanggil (`tab<doctype>`, bukan `meta.name`).
    pub doctype: String,
    /// `meta.get("istable")`.
    pub istable: bool,
    /// `meta.get("track_seen")`.
    pub track_seen: bool,
    /// `meta.get("is_virtual")`: tanpa skema (`DBTable.sync`).
    pub is_virtual: bool,
    /// `meta.sort_field`.
    pub sort_field: Option<String>,
    /// `meta.autoname`.
    pub autoname: Option<String>,
    /// `meta.get_fieldnames_with_value(with_field_meta=True)` (field ber-nilai bukan virtual) dalam urutan meta.
    pub fields: Vec<ColumnSpec>,
}

/// `DBTable`/`MariaDBTable`: kolom yang diinginkan meta (`self.columns`), kolom DB terbaca (`self.current_columns`),
/// dan daftar perubahan.
#[derive(Debug, Clone, Default)]
pub struct DbTable {
    pub doctype: String,
    /// `tab<doctype>`.
    pub table_name: String,
    pub spec: TableSpec,
    /// `DBTable.is_new()`: tabel tidak ada di `frappe.db.get_tables()` (diisi pemanggil dari cache daftar tabel).
    pub is_new: bool,
    /// `self.columns` (fieldname -> kolom; fieldname ganda menimpa nilai di posisi pertama seperti `dict`).
    pub columns: IndexMap<String, ColumnSpec>,
    /// `self.current_columns`: `get_table_columns_description` berkunci `name.lower()`, urutan ordinal.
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

/// `frappe.utils.get_table_name(name)`: `tab<name>` kecuali nama berawalan `__`.
pub fn get_table_name(name: &str) -> String {
    if name.starts_with("__") {
        name.to_owned()
    } else {
        crate::table_name(name)
    }
}

/// Nomor error MariaDB dari galat DB (None untuk galat bukan server).
fn mysql_errno(e: &DbError) -> Option<(u16, String)> {
    match e {
        DbError::Sqlx(sqlx::Error::Database(db)) => db
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| (m.number(), m.message().to_owned())),
        _ => None,
    }
}

/// `{"fieldname": f, "fieldtype": "Text"}` (kolom opsional dan `_seen`).
fn text_column(fieldname: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: fieldname.to_owned(),
        fieldtype: "Text".to_owned(),
        ..ColumnSpec::default()
    }
}

/// `{"fieldname": f, "fieldtype": "Data"}` (kolom varchar standar di `DBTable.validate`).
fn data_column(fieldname: &str) -> ColumnSpec {
    ColumnSpec {
        fieldname: fieldname.to_owned(),
        fieldtype: "Data".to_owned(),
        ..ColumnSpec::default()
    }
}

/// `col not in list` dengan identitas objek Python diganti fieldname: tambah bila fieldname belum ada.
fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

impl DbTable {
    /// `DBTable.__init__` + `get_columns_from_docfields` (`schema.py:24-44, 83-117`): field ber-nilai, lalu untuk
    /// DocType bukan child `OPTIONAL_COLUMNS` (Text) dan `_seen` bila `track_seen`.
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

    /// `DBTable.setup_table_columns`.
    async fn setup_table_columns(&mut self, ctx: &mut Ctx) -> FrappeResult<()> {
        for c in describe::table_columns_description(&mut ctx.db, &self.table_name).await? {
            self.current_columns.insert(c.name.to_lowercase(), c);
        }
        Ok(())
    }

    /// `DBTable.validate` (`schema.py:119-174`): fieldname `>= 64` karakter ditolak, panjang varchar 1..1000, dan
    /// varchar yang mengecil dikembalikan ke panjang lama (msgprint, tanpa galat) bila data terpanjang melebihi
    /// panjang baru. Tabel baru dilewati.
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
            // `self.current_columns.get(col.fieldname, {})`: kunci huruf kecil, dicari dengan fieldname apa adanya.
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
        // MariaDB JSON = longtext di information_schema.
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

    /// `MariaDBTable.alter` (`mariadb/schema.py:78-203`); `self.current_columns` diisi [`DbTable::validate`].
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
                    "ADD COLUMN `{}` {}",
                    c.fieldname,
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
                    "MODIFY `{}` {}",
                    c.fieldname,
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
                add_index_query.push(format!("ADD INDEX `{0}_index`(`{0}`)", c.fieldname));
            }
        }
        if self.spec.sort_field.as_deref() == Some("modified")
            && describe::column_index(&mut ctx.db, &self.table_name, "modified", false)
                .await?
                .is_none()
        {
            add_index_query.push("ADD INDEX `modified`(`modified`)".to_owned());
        }

        // Unique kolom yang hilang dari meta ikut dibuang.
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
                push_unique(
                    &mut drop_index_query,
                    format!("DROP INDEX `{}`", ix.key_name), // ddl: lewat sql_ddl
                );
            }
            if current.index != col.search_index
                && !col.search_index
                && let Some(ix) =
                    describe::column_index(&mut ctx.db, &self.table_name, &col.fieldname, false)
                        .await?
            {
                push_unique(
                    &mut drop_index_query,
                    format!("DROP INDEX `{}`", ix.key_name), // ddl: lewat sql_ddl
                );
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
            match plain_indexes.get(&f.to_lowercase()) {
                Some(clash)
                    if !drop_index_query.contains(&format!(
                        "DROP INDEX `{clash}`" /* ddl: lewat sql_ddl */
                    )) =>
                {
                    modify_column_query.push(format!(
                        "DROP INDEX `{clash}`, ADD UNIQUE INDEX `{f}` (`{f}`)" // ddl: lewat sql_ddl
                    ));
                }
                _ => modify_column_query
                    .push(format!("ADD UNIQUE INDEX IF NOT EXISTS `{f}` (`{f}`)")),
            }
        }

        let nullable_updates: Vec<ColumnSpec> = self
            .change_nullability
            .iter()
            .filter(|c| c.not_nullable == Some(true))
            .cloned()
            .collect();
        for col in nullable_updates {
            // `col.default or get_not_null_defaults(col.fieldtype)`.
            let value = match col.default.as_deref() {
                Some(d) if !d.is_empty() => Value::from(d),
                _ => match get_not_null_defaults(&col.fieldtype) {
                    NotNullDefault::EmptyStr => Value::from(""),
                    NotNullDefault::Zero => Value::Int(0),
                    NotNullDefault::None => Value::Null,
                },
            };
            let field = crate::quote_ident(&col.fieldname);
            let sql = format!(
                "UPDATE {} SET {field} = ? WHERE {field} IS NULL",
                crate::quote_ident(&self.table_name)
            );
            if let Err(e) = crate::execute(&mut ctx.db, &sql, &[value]).await {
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

    /// `MariaDBTable.run_alter(query_parts)` (`mariadb/schema.py:205-238`, di luar migrate): satu `ALTER TABLE` lewat
    /// `sql_ddl`; 1062 -> "{fieldname} field cannot be set as unique in {table}, as there are non-unique existing
    /// values" (fieldname = `str(e).split("'")[-2]`), 1292 (`ER.TRUNCATED_WRONG_VALUE`) -> "Cannot change field type
    /// in {doctype}: some existing values cannot be converted to the new type" berjudul "Incompatible Values", galat
    /// lain diteruskan.
    pub async fn run_alter(&self, ctx: &mut Ctx, query_parts: &[String]) -> FrappeResult<()> {
        if query_parts.is_empty() {
            return Ok(());
        }
        let query = format!(
            "ALTER TABLE `{}` {}", // ddl: lewat sql_ddl
            self.table_name,
            query_parts.join(", ")
        );
        let Err(e) = sql_ddl_raw(ctx, &query).await else {
            return Ok(());
        };
        tracing::warn!(%query, "Failed to alter schema using query");
        match mysql_errno(&e) {
            Some((1062, msg)) => {
                // `str(e)` MySQLdb = `(errno, repr(pesan))`.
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

/// `VARCHAR_CAST_PATTERN.findall(current_type)[0]` (`varchar\(([\d]+)\)`): digit panjang varchar pertama.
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

/// `frappe.db.drop_columns(doctype, columns)` (`database/database.py:1523-1526`): satu `ALTER TABLE ... DROP `a`,
/// DROP `b`` lewat `sql_ddl` (daftar kosong menjadi galat sintaks seperti upstream).
pub async fn drop_columns(ctx: &mut Ctx, doctype: &str, columns: &[String]) -> FrappeResult<()> {
    let drops: Vec<String> = columns.iter().map(|c| format!("DROP `{c}`")).collect();
    super::sql_ddl(
        ctx,
        &format!(
            "ALTER TABLE `{}` {}", // ddl: lewat sql_ddl
            get_table_name(doctype),
            drops.join(", ")
        ),
    )
    .await
}

/// `frappe.db.rename_column(doctype, old, new)` (`mariadb/mysqlclient.py:314-326`): `CHANGE COLUMN` dengan tipe kolom
/// lama saja (NOT NULL, DEFAULT, dan atribut lain hilang seperti upstream). Kolom lama tidak ada -> `IndexError`
/// (`get_column_type` `[0]`). Fieldname baru tidak divalidasi di sini (DEV-49 di pemanggil S16).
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
            "ALTER TABLE `{}` CHANGE COLUMN `{old_column_name}` `{new_column_name}` {current_data_type}", // ddl: lewat sql_ddl
            get_table_name(doctype)
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn panjang_varchar_dari_tipe() {
        assert_eq!(varchar_length("varchar(140)"), Some("140"));
        assert_eq!(varchar_length("text"), None);
        assert_eq!(varchar_length("varchar()"), None);
        assert_eq!(varchar_length("varchar(x) varchar(12)"), Some("12"));
    }

    #[test]
    fn kolom_opsional_dan_seen() {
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
