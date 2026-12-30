//! MariaDB sequences for `autoincrement` DocTypes (FR-DOC-7): port of `database/sequence.py:create_sequence`,
//! `get_next_val`, and `set_next_val`, the last two called through
//! `Database.get_next_sequence_val`/`set_next_sequence_val` (`database/database.py` 1605–1615).
//!
//! The sequence name is `scrub(doctype + "_id_seq")` (e.g. `kt_autoinc_id_seq`), created by `create_sequence` when the
//! DocType is created (`CREATE SEQUENCE ... nocache nocycle`). MariaDB sequences are not transactional: a `nextval`
//! whose transaction is rolled back stays used (a gap in the numbers), the same as the oracle.

use crate::{Result, Tx, execute, quote_ident, sql};
use karat_core::{Ctx, FrappeResult, Value};

/// Default suffix of the sequence name (`slug="_id_seq"`).
pub const SLUG: &str = "_id_seq";

/// `frappe.scrub(doctype + slug)`: spaces and `-` become `_`, lower case.
pub fn sequence_name(doctype: &str) -> String {
    format!("{doctype}{SLUG}")
        .replace([' ', '-'], "_")
        .to_lowercase()
}

/// Arguments of [`create_sequence`]; 0 = not written (upstream's `increment_by`, `min_value`, `max_value`, `cycle`, and
/// `temporary` are not used by any caller in frappe for MariaDB).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SequenceOpts {
    pub check_not_exists: bool,
    pub start_value: i64,
    /// Upstream `SEQUENCE_CACHE` = 0 (`nocache`): cached values are lost on backup and restore.
    pub cache: i64,
}

/// The MariaDB branch of `create_sequence(doctype, ...)` (`database/sequence.py:33-101`) through `sql_ddl`; returns the
/// sequence name.
pub async fn create_sequence(
    ctx: &mut Ctx,
    doctype: &str,
    opts: SequenceOpts,
) -> FrappeResult<String> {
    let name = sequence_name(doctype);
    crate::schema::sql_ddl(ctx, &create_query(&name, opts)).await?;
    Ok(name)
}

fn create_query(name: &str, opts: SequenceOpts) -> String {
    let mut query = String::from("create sequence"); // ddl: via sql_ddl
    if opts.check_not_exists {
        query.push_str(" if not exists");
    }
    query.push_str(&format!(" {}", quote_ident(name)));
    if opts.start_value != 0 {
        query.push_str(&format!(" start {}", opts.start_value));
    }
    if opts.cache != 0 {
        query.push_str(&format!(" cache {}", opts.cache));
    } else {
        query.push_str(" nocache");
    }
    query.push_str(" nocycle");
    query
}

/// `get_next_val(doctype)`: `SELECT nextval(\`<seq>\`)` in the request transaction, an int value.
pub async fn get_next_val(tx: &mut Tx, doctype: &str) -> Result<Option<i64>> {
    let query = format!("SELECT nextval({})", quote_ident(&sequence_name(doctype)));
    let rows = sql(tx, &query, &[]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.values().next())
        .and_then(|v| match v {
            Value::Int(i) => Some(*i),
            Value::Str(s) => s.parse().ok(),
            _ => None,
        }))
}

/// `set_next_val(doctype, next_val, is_val_used=...)`: `SELECT SETVAL(\`<seq>\`, n, true|false)`. The value and
/// the flag are inserted into the SQL text as upstream (`SETVAL` does not accept a placeholder for its first argument).
pub async fn set_next_val(
    tx: &mut Tx,
    doctype: &str,
    next_val: i64,
    is_val_used: bool,
) -> Result<()> {
    let query = format!(
        "SELECT SETVAL({}, {next_val}, {})",
        quote_ident(&sequence_name(doctype)),
        if is_val_used { "true" } else { "false" }
    );
    // `db.multisql` runs the SELECT; its result is not used.
    execute(tx, &query, &[]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_name_like_scrub() {
        assert_eq!(sequence_name("KT AutoInc"), "kt_autoinc_id_seq");
        assert_eq!(
            sequence_name("Web Form List Column"),
            "web_form_list_column_id_seq"
        );
        assert_eq!(sequence_name("A-B C"), "a_b_c_id_seq");
    }

    #[test]
    fn create_sequence_text() {
        let opts = SequenceOpts::default();
        assert_eq!(
            create_query("a_id_seq", opts),
            "create sequence `a_id_seq` nocache nocycle" // ddl: test text
        );
        let opts = SequenceOpts {
            check_not_exists: true,
            start_value: 7,
            cache: 5,
        };
        assert_eq!(
            create_query("a_id_seq", opts),
            "create sequence if not exists `a_id_seq` start 7 cache 5 nocycle"
        );
    }
}
