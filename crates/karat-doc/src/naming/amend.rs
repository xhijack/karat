//! Amendment names (FR-DOC-7): port of `model/naming.py:_set_amended_name` (561–578).
//!
//! The per-DocType rule in the child table `Amended Document Naming Settings` (`frappe.db.get_value(..., cache=True)`:
//! per-request cache, so it is read in the transaction as upstream), then `default_amend_naming` of the Single
//! `Document Naming Settings` (`frappe.get_single_value`: per-request `value_cache`, then `tabSingles`). Oracle:
//! `Amend Counter`, no per-DocType rules.

use crate::pyval;
use karat_core::pystr::cint_str_big;
use karat_core::{Ctx, Document, FrappeResult, Value};

/// `_set_amended_name(doc)`: `"Default Naming"` -> no name (normal naming continues); otherwise
/// `amended_from + "-1"`, or `prefix + "-" + (suffix + 1)` when the original document is itself an amendment.
pub async fn set_amended_name(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let doctype = doc.doctype.clone();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `action` FROM `tabAmended Document Naming Settings` WHERE `document_type` = ? ORDER BY `creation` DESC LIMIT 1",
        &[Value::from(doctype.as_str())],
    )
    .await?;
    let mut rule = rows
        .first()
        .and_then(|r| r.get("action"))
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    if rule.is_none() {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'Document Naming Settings' AND `field` = 'default_amend_naming'",
            &[],
        )
        .await?;
        rule = rows.first().and_then(|r| r.get("value")).map(pyval::cstr);
    }
    if rule.as_deref() == Some("Default Naming") {
        return Ok(());
    }
    let amended_from = pyval::cstr(doc.get("amended_from").unwrap_or(&Value::Null));
    // `frappe.db.get_value(doc.doctype, doc.amended_from, "amended_from")`: a DocType without an `amended_from` column
    // gets 1054 from MariaDB (500 OperationalError, naming.md 2.3 step 5), exactly like the oracle.
    let query = format!(
        "SELECT `amended_from` FROM {} WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(&doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &query, &[Value::from(amended_from.as_str())]).await?;
    let source_is_amendment = rows
        .first()
        .and_then(|r| r.get("amended_from"))
        .is_some_and(pyval::truthy);
    doc.set(
        "name",
        Value::Str(amended_name(&amended_from, source_is_amendment)),
    );
    Ok(())
}

/// Pure amendment name: `am_id = cint(split("-")[-1]) + 1`, `am_prefix = "-".join(split[:-1])` when the original
/// document is itself an amendment; otherwise `amended_from + "-1"`.
pub fn amended_name(amended_from: &str, source_is_amendment: bool) -> String {
    if !source_is_amendment {
        return format!("{amended_from}-1");
    }
    let parts: Vec<&str> = amended_from.split('-').collect();
    let last = parts.last().copied().unwrap_or_default();
    // Python int has no limit: a name suffix may be larger than i64.
    let am_id = cint_str_big(last).plus_one();
    let prefix = parts[..parts.len().saturating_sub(1)].join("-");
    format!("{prefix}-{}", am_id.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// naming.md 2.8 [K]: `KTS-00008` -> `KTS-00008-1` -> `KTS-00008-2`; `KTS-X-Y` without `amended_from` ->
    /// `KTS-X-Y-1`.
    #[test]
    fn amend_chain() {
        assert_eq!(amended_name("KTS-00008", false), "KTS-00008-1");
        assert_eq!(amended_name("KTS-00008-1", true), "KTS-00008-2");
        assert_eq!(amended_name("KTS-00008-9", true), "KTS-00008-10");
        assert_eq!(amended_name("KTS-X-Y", false), "KTS-X-Y-1");
        // The suffix is not a number: cint -> 0, so `-1` replaces the suffix.
        assert_eq!(amended_name("KTS-X-abc", true), "KTS-X-1");
        // Suffix outside i64: Python int.
        assert_eq!(
            amended_name("KTS-9223372036854775807", true),
            "KTS-9223372036854775808"
        );
        assert_eq!(
            amended_name("KTS-99999999999999999999", true),
            "KTS-100000000000000000000"
        );
        // No hyphen: empty prefix.
        assert_eq!(amended_name("abc", true), "-1");
    }
}
