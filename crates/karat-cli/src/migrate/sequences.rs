//! `frappe/database/sequence.py:create_missing_sequences`: missing sequences of `autoincrement` DocTypes (e.g. a DB
//! restored from a dump without sequences) are created again before there is any new document.

use karat_core::{Ctx, FrappeResult, Value};
use karat_db::sequence::{SequenceOpts, create_sequence, sequence_name};
use karat_doc::{pyval, share::py_int};
use std::collections::HashSet;

/// Names of the DocTypes whose sequence was created. It starts one above the largest `name` in the table; an empty
/// table starts at 1. A `name` column that is still varchar (a DocType with rows that its file changed to
/// `autoincrement`) gives text.
pub async fn create_missing_sequences(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let doctypes = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabDocType` where `autoname` = 'autoincrement' and `issingle` = 0 and `is_virtual` = 0 \
         order by `creation` desc",
        &[],
    )
    .await?;
    if doctypes.is_empty() {
        return Ok(Vec::new());
    }
    let existing: HashSet<String> = karat_db::sql(
        &mut ctx.db,
        "select `TABLE_NAME` as `name` from information_schema.TABLES \
         where `TABLE_SCHEMA` = database() and `TABLE_TYPE` = 'SEQUENCE'",
        &[],
    )
    .await?
    .iter()
    .filter_map(name)
    .collect();
    let mut created = Vec::new();
    for doctype in doctypes.iter().filter_map(name) {
        if existing.contains(&sequence_name(&doctype)) {
            continue;
        }
        let table = karat_db::quote_ident(&karat_db::table_name(&doctype));
        let rows = karat_db::sql(
            &mut ctx.db,
            &format!("select max(`name`) as `name` from {table}"),
            &[],
        )
        .await?;
        let max = rows.first().and_then(|r| r.get("name"));
        let start_value = match max.filter(|v| pyval::truthy(v)) {
            Some(Value::Int(max)) => max + 1,
            Some(text) => py_int(&pyval::cstr(text).into())? + 1,
            None => 0,
        };
        let opts = SequenceOpts {
            check_not_exists: true,
            start_value,
            cache: 0,
        };
        create_sequence(ctx, &doctype, opts).await?;
        created.push(doctype);
    }
    Ok(created)
}

fn name(row: &karat_db::Row) -> Option<String> {
    row.get("name").and_then(Value::as_str).map(str::to_owned)
}
