//! `DbTable::alter` during `flags.in_migrate` (M6 S10, FR-CLI-3, FR-DB-8): `frappe/database/mariadb/schema.py:alter` (a
//! plain index is kept if its content has duplicates) and `run_alter`/`set_blank_values_to_default` (empty text becomes
//! the default before its column becomes a number). Outside migrate both are still errors.
//!
//! Needs a private DB (`KARAT_TEST_SITES`); skipped without that env. The `tabS10T *` tables are dropped at the start
//! and end.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_db::schema::{ColumnSpec, DbTable, TableSpec, sql_ddl};
use std::path::PathBuf;
use std::sync::Arc;

async fn ctx() -> Option<Ctx> {
    let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    Some(Ctx::new(site, head, Arc::new(SystemClock), ss))
}

fn column(fieldtype: &str, default: Option<&str>) -> ColumnSpec {
    ColumnSpec {
        fieldname: "isi".to_owned(),
        fieldtype: fieldtype.to_owned(),
        default: default.map(str::to_owned),
        ..ColumnSpec::default()
    }
}

fn table(doctype: &str, column: ColumnSpec, is_new: bool) -> DbTable {
    let spec = TableSpec {
        doctype: doctype.to_owned(),
        fields: vec![column],
        ..TableSpec::default()
    };
    DbTable::new(spec, is_new)
}

async fn drop_table(ctx: &mut Ctx, doctype: &str) {
    sql_ddl(ctx, &format!("drop table if exists `tab{doctype}`"))
        .await
        .unwrap();
}

/// New table with a column `isi` and rows `values`, named `a`, `b`, and so on.
async fn create(ctx: &mut Ctx, doctype: &str, column: ColumnSpec, values: &[&str]) {
    drop_table(ctx, doctype).await;
    table(doctype, column, true).create(ctx).await.unwrap();
    for (name, value) in ('a'..).zip(values) {
        let row = [Value::from(name.to_string()), Value::from(*value)];
        let sql = format!("insert into `tab{doctype}` (`name`, `isi`) values (?, ?)");
        karat_db::execute(&mut ctx.db, &sql, &row).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn alter(
    ctx: &mut Ctx,
    doctype: &str,
    column: ColumnSpec,
    in_migrate: bool,
) -> FrappeResult<()> {
    ctx.flags.in_migrate = in_migrate;
    let mut table = table(doctype, column, false);
    table.validate(ctx).await?;
    let result = table.alter(ctx).await;
    ctx.flags.in_migrate = false;
    result
}

async fn text(ctx: &mut Ctx, sql: &str) -> Vec<String> {
    karat_db::sql(&mut ctx.db, sql, &[])
        .await
        .unwrap()
        .iter()
        .map(|r| r.values().next().unwrap().as_str().unwrap().to_owned())
        .collect()
}

async fn values(ctx: &mut Ctx, doctype: &str) -> Vec<String> {
    let sql = format!("select cast(`isi` as char) from `tab{doctype}` order by `name`");
    text(ctx, &sql).await
}

async fn column_type(ctx: &mut Ctx, doctype: &str) -> String {
    let sql = format!(
        "select `column_type` from information_schema.columns \
         where `table_schema` = database() and `table_name` = 'tab{doctype}' and `column_name` = 'isi'"
    );
    text(ctx, &sql).await.remove(0)
}

/// `(name, non_unique)` of the indexes of column `isi`.
async fn indexes(ctx: &mut Ctx, doctype: &str) -> Vec<String> {
    let sql = format!(
        "select concat(`index_name`, ' ', `non_unique`) from information_schema.statistics \
         where `table_schema` = database() and `table_name` = 'tab{doctype}' and `column_name` = 'isi'"
    );
    text(ctx, &sql).await
}

/// `frappe/tests/test_db_update.py:test_blank_values_are_coerced_so_the_conversion_can_proceed`, both directions.
#[tokio::test]
async fn empty_text_becomes_number() {
    let Some(mut ctx) = ctx().await else { return };
    let ctx = &mut ctx;
    let dt = "S10T Kosong";
    let content = ["", "  ", "99.5"];
    create(ctx, dt, column("Data", None), &content).await;
    let e = alter(ctx, dt, column("Currency", None), false)
        .await
        .unwrap_err();
    let message = "Cannot change field type in S10T Kosong: some existing values cannot be converted to the new type";
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::ValidationError, message)
    );
    assert_eq!(values(ctx, dt).await, content);
    assert_eq!(column_type(ctx, dt).await, "varchar(140)");

    alter(ctx, dt, column("Currency", None), true)
        .await
        .unwrap();
    assert_eq!(column_type(ctx, dt).await, "decimal(21,9)");
    let zero = "0.000000000";
    assert_eq!(values(ctx, dt).await, [zero, zero, "99.500000000"]);

    // The column default is used, not zero.
    create(ctx, dt, column("Data", None), &content).await;
    alter(ctx, dt, column("Float", Some("7")), true)
        .await
        .unwrap();
    assert_eq!(values(ctx, dt).await[0], "7.000000000");
    drop_table(ctx, dt).await;
}

/// Text that is not a number is still rejected, with or without an empty row next to it, and the `ALTER` is retried
/// only once.
#[tokio::test]
async fn non_numeric_text_still_rejected() {
    let Some(mut ctx) = ctx().await else { return };
    let ctx = &mut ctx;
    let dt = "S10T Teks";
    for (content, remaining) in [
        (["abc", "abc"], ["abc", "abc"]),
        (["", "abc"], ["0", "abc"]),
    ] {
        create(ctx, dt, column("Data", None), &content).await;
        let e = alter(ctx, dt, column("Currency", None), true)
            .await
            .unwrap_err();
        assert!(e.message.starts_with("Cannot change field type in "), "{e}");
        assert_eq!(values(ctx, dt).await, remaining);
    }
    drop_table(ctx, dt).await;
}

/// A column with a plain index that becomes unique although its content has duplicates.
#[tokio::test]
async fn plain_index_kept_when_duplicates_exist() {
    let Some(mut ctx) = ctx().await else { return };
    let ctx = &mut ctx;
    let dt = "S10T Ganda";
    let plain = ColumnSpec {
        search_index: true,
        ..column("Data", None)
    };
    let unique = ColumnSpec {
        unique: true,
        ..plain.clone()
    };
    create(ctx, dt, plain.clone(), &["x", "x"]).await;
    let e = alter(ctx, dt, unique.clone(), false).await.unwrap_err();
    let message = "isi field cannot be set as unique in tabS10T Ganda, as there are non-unique existing values";
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::ValidationError, message)
    );
    assert_eq!(indexes(ctx, dt).await, ["isi 1"]);

    alter(ctx, dt, unique.clone(), true).await.unwrap();
    assert_eq!(indexes(ctx, dt).await, ["isi 1"]);
    assert_eq!(values(ctx, dt).await, ["x", "x"]);

    // Without duplicate values migrate still creates the unique index.
    create(ctx, dt, plain, &["x", "y"]).await;
    alter(ctx, dt, unique, true).await.unwrap();
    assert_eq!(indexes(ctx, dt).await, ["isi 0"]);
    drop_table(ctx, dt).await;
}
