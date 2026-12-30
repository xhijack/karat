//! Controller module functions `on_doctype_update` and `after_doctype_insert` of frappe DocTypes
//! (`core/doctype/doctype/doctype.py:DocType.run_module_method` 690-695): indexes and generated columns that do not
//! come from meta. The tables [`ON_UPDATE`]/[`AFTER_INSERT`] copy the 23 module functions of v16.63.1; the test
//! `karat-meta/tests/m6s05_create_table_db.rs:after_create_follows_controller` guards the list of DocTypes.
//!
//! A Rust app has no controller module functions; its indexes are created through the app's `after_install`
//! hook/patch.

use crate::custom::property_setter::{MakePs, make_property_setter};
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::schema::sql_ddl;

/// One step of a module function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `frappe.db.commit()`.
    Commit,
    /// `frappe.db.add_index(doctype, fields, index_name)`; `None` = the default name of `get_index_name`.
    Index(&'static [&'static str], Option<&'static str>),
    /// `frappe.db.add_unique(doctype, fields, constraint_name)`; `None` = `unique_<field>_...`.
    Unique(&'static [&'static str], Option<&'static str>),
    /// `automation_trigger_queue.py:_ensure_dedup_column` and the unique index `unique_dedup_key`.
    DedupKey,
}

const REFERENCE: Op = Op::Index(&["reference_doctype", "reference_name"], None);

/// `on_doctype_update()` per DocType, in upstream call order.
pub const ON_UPDATE: [(&str, &[Op]); 23] = [
    (
        "Activity Log",
        &[
            REFERENCE,
            Op::Index(&["timeline_doctype", "timeline_name"], None),
        ],
    ),
    (
        "Automation Event Subscription",
        &[
            Op::Index(
                &["event_name", "correlation_key", "status"],
                Some("event_correlation_status"),
            ),
            Op::Index(&["status", "expires_at"], Some("event_expiry_status")),
        ],
    ),
    (
        "Automation Run",
        &[Op::Index(&["automation", "creation"], None), REFERENCE],
    ),
    (
        "Automation Trigger Queue",
        &[
            Op::DedupKey,
            Op::Index(&["status", "run_after", "triggered_at"], Some("drain_scan")),
            Op::Index(
                &["automation", "ref_doctype", "ref_name"],
                Some("pending_lookup"),
            ),
        ],
    ),
    ("Comment", &[REFERENCE]),
    (
        "Communication",
        &[
            Op::Index(&["status", "communication_type"], None),
            Op::Index(&["message_id(140)"], None),
            Op::Index(
                &[
                    "reference_doctype",
                    "reference_name",
                    "communication_date",
                    "communication_type",
                ],
                Some("comm_ref_type_date_idx"),
            ),
        ],
    ),
    (
        "Communication Link",
        &[
            Op::Index(&["link_doctype", "link_name"], None),
            Op::Index(
                &["link_doctype", "link_name", "communication_date", "parent"],
                None,
            ),
        ],
    ),
    (
        "Custom Sidebar",
        &[
            Op::Unique(&["sidebar", "user"], Some("unique_sidebar_layer")),
            Op::Index(&["module", "user"], None),
        ],
    ),
    (
        "DefaultValue",
        &[
            Op::Commit,
            Op::Index(
                &["parent", "defkey"],
                Some("defaultvalue_parent_defkey_index"),
            ),
            Op::Index(
                &["parent", "parenttype"],
                Some("defaultvalue_parent_parenttype_index"),
            ),
        ],
    ),
    (
        "DocShare",
        &[
            Op::Index(&["user", "share_doctype"], None),
            Op::Index(&["share_doctype", "share_name"], None),
        ],
    ),
    (
        "Dock",
        &[Op::Unique(
            &["app", "user", "standard"],
            Some("unique_layer_address"),
        )],
    ),
    (
        "Dynamic Link",
        &[Op::Index(&["link_doctype", "link_name"], None)],
    ),
    (
        "Email Account",
        &[Op::Unique(
            &["email_id", "enable_incoming", "enable_outgoing"],
            Some("unique_email_account_type"),
        )],
    ),
    (
        "Email Queue",
        &[
            Op::Index(
                &["status", "send_after", "priority", "creation"],
                Some("index_bulk_flush"),
            ),
            Op::Index(&["message_id(140)"], None),
        ],
    ),
    ("Email Queue Recipient", &[Op::Index(&["modified"], None)]),
    (
        "File",
        &[
            Op::Index(&["attached_to_doctype", "attached_to_name"], None),
            Op::Index(&["file_url(100)"], None),
        ],
    ),
    (
        "Milestone",
        &[Op::Index(&["reference_type", "reference_name"], None)],
    ),
    (
        "Scheduled Job Type",
        &[Op::Unique(
            &["frequency", "cron_format", "method"],
            Some("unique_scheduled_job"),
        )],
    ),
    (
        "Studio App File",
        &[Op::Unique(
            &["studio_app", "file_path"],
            Some("unique_app_file_path"),
        )],
    ),
    (
        "Tag Link",
        &[Op::Index(&["document_type", "document_name"], None)],
    ),
    (
        "ToDo",
        &[Op::Index(&["reference_type", "reference_name"], None)],
    ),
    ("Version", &[Op::Index(&["ref_doctype", "docname"], None)]),
    (
        "Workflow Action",
        &[Op::Index(
            &["reference_name", "reference_doctype", "status"],
            None,
        )],
    ),
];

/// `after_doctype_insert()` per DocType (only when the DocType is inserted).
pub const AFTER_INSERT: [(&str, &[Op]); 1] = [(
    "Email Group Member",
    &[Op::Unique(&["email_group", "email"], None)],
)];

fn ops(table: &'static [(&'static str, &'static [Op])], doctype: &str) -> &'static [Op] {
    table
        .iter()
        .find(|(d, _)| *d == doctype)
        .map_or(&[], |(_, ops)| ops)
}

/// `run_module_method("on_doctype_update")`.
pub async fn on_doctype_update(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    run(ctx, doctype, ops(&ON_UPDATE, doctype)).await
}

/// `run_module_method("after_doctype_insert")`.
pub async fn after_doctype_insert(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    run(ctx, doctype, ops(&AFTER_INSERT, doctype)).await
}

async fn run(ctx: &mut Ctx, doctype: &str, ops: &[Op]) -> FrappeResult<()> {
    for op in ops {
        match op {
            Op::Commit => crate::custom::commit(ctx).await?,
            Op::Index(fields, name) => add_index(ctx, doctype, fields, *name).await?,
            Op::Unique(fields, name) => add_unique(ctx, doctype, fields, *name).await?,
            Op::DedupKey => ensure_dedup_key(ctx).await?,
        }
    }
    Ok(())
}

/// `Database.get_index_name(fields)` (`database/database.py` 1453-1456): `<f1>_<f2>_index` without the length
/// `(140)`.
pub fn get_index_name(fields: &[&str]) -> String {
    let joined = format!("{}_index", fields.join("_"));
    // `INDEX_PATTERN = \s*\([^)]+\)\s*`.
    let mut out = String::with_capacity(joined.len());
    let mut rest = joined.as_str();
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').filter(|c| *c > 1) else {
            break;
        };
        out.push_str(rest[..open].trim_end());
        rest = rest[open + close + 1..].trim_start();
    }
    out.push_str(rest);
    out
}

/// `quote_index_columns(fields)` (`database/mariadb/database.py` 14-15): the leading name gets backticks, the rest
/// (e.g. `(140)`) stays as is.
pub fn quote_index_columns(fields: &[&str]) -> String {
    let quoted: Vec<String> = fields
        .iter()
        .map(|f| {
            let f = f.trim();
            let bare = f.strip_prefix('`').unwrap_or(f);
            let end = bare
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(bare.len());
            if end == 0 {
                return f.to_owned();
            }
            let rest = &bare[end..];
            format!(
                "`{}`{}",
                &bare[..end],
                rest.strip_prefix('`').unwrap_or(rest)
            )
        })
        .collect();
    quoted.join(", ")
}

/// `Database.has_index(table_name, index_name)`.
async fn has_index(ctx: &mut Ctx, table: &str, index: &str) -> FrappeResult<bool> {
    let sql = format!(
        "SHOW INDEX FROM {} WHERE Key_name = ?",
        karat_db::quote_ident(table)
    );
    Ok(!karat_db::sql(&mut ctx.db, &sql, &[Value::from(index)])
        .await?
        .is_empty())
}

/// `MariaDBDatabase.add_index` (`database/mariadb/database.py` 428-453): commit, then `ADD INDEX IF NOT EXISTS`. A
/// single-column index outside app installation and migration is recorded as a Property Setter `search_index` so
/// that the next migration does not drop it.
pub async fn add_index(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &[&str],
    index_name: Option<&str>,
) -> FrappeResult<()> {
    let name = index_name.map_or_else(|| get_index_name(fields), str::to_owned);
    let table = karat_db::table_name(doctype);
    if has_index(ctx, &table, &name).await? {
        return Ok(());
    }
    let (table, index) = (karat_db::quote_ident(&table), karat_db::quote_ident(&name));
    let columns = quote_index_columns(fields);
    let sql = format!("ALTER TABLE {table} ADD INDEX IF NOT EXISTS {index}({columns})"); // ddl: via sql_ddl
    sql_ddl(ctx, &sql).await?;
    if let [field] = fields
        && ctx.flags.in_install.is_none()
        && !ctx.flags.in_migrate
    {
        let mut args = MakePs::new(doctype, "search_index", Value::from("1"));
        args.doctype_or_field = Some("DocField".to_owned());
        args.fieldname = Some((*field).to_owned());
        args.property_type = Some("Check".to_owned());
        make_property_setter(ctx, args).await?;
    }
    Ok(())
}

/// `MariaDBDatabase.add_unique` (455-470).
pub async fn add_unique(
    ctx: &mut Ctx,
    doctype: &str,
    fields: &[&str],
    constraint_name: Option<&str>,
) -> FrappeResult<()> {
    let name =
        constraint_name.map_or_else(|| format!("unique_{}", fields.join("_")), str::to_owned);
    let table = karat_db::table_name(doctype);
    // Upstream does not filter on `TABLE_SCHEMA` because the site's DB user sees only the tables of its own database;
    // this filter gives the same result for a user with rights on other databases.
    let found = karat_db::sql(
        &mut ctx.db,
        "SELECT `CONSTRAINT_NAME` FROM `information_schema`.`TABLE_CONSTRAINTS` WHERE `TABLE_SCHEMA` = DATABASE() \
         AND `TABLE_NAME` = ? AND `CONSTRAINT_TYPE` = 'UNIQUE' AND `CONSTRAINT_NAME` = ?",
        &[Value::from(table.as_str()), Value::from(name.as_str())],
    )
    .await?;
    if !found.is_empty() {
        return Ok(());
    }
    let (table, constraint) = (karat_db::quote_ident(&table), karat_db::quote_ident(&name));
    let columns = quote_index_columns(fields);
    let sql = format!("ALTER TABLE {table} ADD UNIQUE {constraint}({columns})"); // ddl: via sql_ddl
    sql_ddl(ctx, &sql).await
}

const QUEUE: &str = "Automation Trigger Queue";
const DEDUP_INDEX: &str = "unique_dedup_key";
/// `automation_engine/queue.py:WAITING_STATES`.
const WAITING_STATES: [&str; 2] = ["Pending", "Scheduled"];

/// `automation_trigger_queue.py:_ensure_dedup_column` (90-121) and the unique index in `ensure_dedup_indexes`
/// (58-61): the generated column is rebuilt when its expression no longer contains [`WAITING_STATES`].
async fn ensure_dedup_key(ctx: &mut Ctx) -> FrappeResult<()> {
    let table = karat_db::table_name(QUEUE);
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `GENERATION_EXPRESSION` AS `e` FROM `information_schema`.`COLUMNS` \
         WHERE `TABLE_SCHEMA` = DATABASE() AND `TABLE_NAME` = ? AND `COLUMN_NAME` = 'dedup_key'",
        &[Value::from(table.as_str())],
    )
    .await?;
    let current = rows
        .first()
        .and_then(|r| r.get("e"))
        .map(crate::pyval::cstr);
    if !current.is_some_and(|e| WAITING_STATES.iter().all(|s| e.contains(s))) {
        if has_index(ctx, &table, DEDUP_INDEX).await? {
            let sql = "ALTER TABLE `tabAutomation Trigger Queue` DROP INDEX `unique_dedup_key`"; // ddl: via sql_ddl
            sql_ddl(ctx, sql).await?;
        }
        karat_meta::schema::delete_table_columns(ctx, QUEUE);
        let columns = karat_meta::schema::table_columns(ctx, QUEUE).await?;
        if columns.iter().any(|c| c == "dedup_key") {
            let sql = "ALTER TABLE `tabAutomation Trigger Queue` DROP COLUMN `dedup_key`"; // ddl: via sql_ddl
            sql_ddl(ctx, sql).await?;
        }
        let sql = concat!(
            "ALTER TABLE `tabAutomation Trigger Queue` ADD COLUMN `dedup_key` VARCHAR(420) AS (", // ddl: via sql_ddl
            "CASE WHEN `status` IN ('Pending', 'Scheduled') AND `resume_run` IS NULL ",
            "THEN CONCAT_WS(':', `automation`, `ref_doctype`, `ref_name`) END) VIRTUAL",
        );
        sql_ddl(ctx, sql).await?;
        karat_meta::schema::delete_table_columns(ctx, QUEUE);
    }
    if !has_index(ctx, &table, DEDUP_INDEX).await? {
        let sql = "ALTER TABLE `tabAutomation Trigger Queue` ADD UNIQUE INDEX `unique_dedup_key` (`dedup_key`)"; // ddl: via sql_ddl
        sql_ddl(ctx, sql).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_names_and_columns() {
        assert_eq!(get_index_name(&["a", "b"]), "a_b_index");
        assert_eq!(get_index_name(&["message_id(140)"]), "message_id_index");
        assert_eq!(get_index_name(&["a (10)", "b"]), "a_b_index");
        assert_eq!(quote_index_columns(&["a", " b "]), "`a`, `b`");
        assert_eq!(
            quote_index_columns(&["message_id(140)"]),
            "`message_id`(140)"
        );
        assert_eq!(quote_index_columns(&["`a`(10)"]), "`a`(10)");
    }

    #[test]
    fn hook_list_unique_and_sorted() {
        let names: Vec<&str> = ON_UPDATE.iter().map(|(d, _)| *d).collect();
        assert!(names.is_sorted());
        assert!(ops(&ON_UPDATE, "Email Group Member").is_empty());
        assert_eq!(ops(&AFTER_INSERT, "Email Group Member").len(), 1);
        assert!(ops(&ON_UPDATE, "User").is_empty());
    }
}
