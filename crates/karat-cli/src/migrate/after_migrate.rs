//! The `after_migrate` hooks of frappe (`frappe/hooks.py` 379-391) and
//! `frappe/core/doctype/language/language.py:sync_languages`.

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_doc::controller::Use;
use karat_doc::doctype::index_hooks::on_doctype_update;
use karat_doc::{DocState, lifecycle};

/// `notification_type.py:BUILTIN_NOTIFICATION_TYPES`.
const NOTIFICATION_TYPES: [&str; 5] = ["Mention", "Energy Point", "Assignment", "Share", "Alert"];

pub async fn run(ctx: &mut Ctx, path: &str) -> FrappeResult<()> {
    match path {
        "frappe.website.doctype.website_theme.website_theme.after_migrate" => {
            check_website_theme(ctx).await
        }
        "frappe.desk.doctype.notification_type.notification_type.install_notification_types" => {
            install_notification_types(ctx).await
        }
        "frappe.automation.doctype.automation_trigger_queue.automation_trigger_queue.ensure_dedup_indexes" => {
            on_doctype_update(ctx, "Automation Trigger Queue").await
        }
        // Frappe itself has no search class, and the `sqlite_search` hook of apps is rejected at start.
        "frappe.search.sqlite_search.build_index_in_background" => Ok(()),
        // DEV-75: Flow and Studio are not ported (SPEC.md:73).
        _ if path.starts_with("frappe.flow.") || path.starts_with("frappe.studio.") => Ok(()),
        _ => Err(ctx.not_implemented(format!("hook after_migrate {path}"))),
    }
}

/// `website_theme.py:after_migrate`: themes made on the site are saved again so that their CSS is rebuilt from SCSS.
/// Also used before migrate changes anything.
pub async fn check_website_theme(ctx: &mut Ctx) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `value` from `tabSingles` where `doctype` = 'Website Settings' and `field` = 'website_theme'",
        &[],
    )
    .await?;
    let theme = rows.first().and_then(|r| r.get("value")?.as_str());
    match theme {
        None | Some("" | "Standard") => Ok(()),
        // STUB S-CLI-05
        Some(theme) => Err(ctx.not_implemented(format!(
            "rebuilding the CSS of Website Theme {theme} (S-CLI-05)"
        ))),
    }
}

/// `notification_type.py:install_notification_types`; existing rows are not touched.
async fn install_notification_types(ctx: &mut Ctx) -> FrappeResult<()> {
    for name in NOTIFICATION_TYPES {
        if !exists(ctx, "Notification Type", name).await? {
            insert(ctx, "Notification Type", &[("type_name", name)], true).await?;
        }
    }
    Ok(())
}

/// `language.py:sync_languages`: languages in `frappe/geo/languages.csv` that are not on the site yet.
pub async fn sync_languages(ctx: &mut Ctx, files: &karat_core::AppFiles) -> FrappeResult<()> {
    let text = files
        .read_to_string("frappe", "geo/languages.csv")
        .map_err(FrappeError::internal)?
        .ok_or_else(|| FrappeError::new(ExcType::FileNotFoundError, "frappe/geo/languages.csv"))?;
    for row in language_rows(&text)? {
        if !exists(ctx, "Language", row[0].1).await? {
            insert(ctx, "Language", &row, false).await?;
        }
    }
    Ok(())
}

const LANGUAGE_FIELDS: [&str; 3] = ["language_code", "language_name", "enabled"];

/// The upstream file uses no quotes; anything else is rejected rather than split wrongly.
fn language_rows(text: &str) -> FrappeResult<Vec<[(&'static str, &str); 3]>> {
    let bad = |line: &str| FrappeError::internal(format!("languages.csv: unknown line {line:?}"));
    let mut lines = text.lines().filter(|l| !l.is_empty());
    match lines.next() {
        Some(header) if header.split(',').eq(LANGUAGE_FIELDS) && !text.contains('"') => {}
        header => return Err(bad(header.unwrap_or_default())),
    }
    lines
        .map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            match cells[..] {
                [code, name, enabled] => Ok([
                    (LANGUAGE_FIELDS[0], code),
                    (LANGUAGE_FIELDS[1], name),
                    (LANGUAGE_FIELDS[2], enabled),
                ]),
                _ => Err(bad(line)),
            }
        })
        .collect()
}

/// `frappe.db.exists(doctype, name)`: by the column collation, so a `pt-br` made on the site equals `pt-BR`.
async fn exists(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<bool> {
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    let sql = format!("select `name` from {table} where `name` = ? limit 1");
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(!rows.is_empty())
}

async fn insert(
    ctx: &mut Ctx,
    doctype: &str,
    values: &[(&str, &str)],
    ignore_permissions: bool,
) -> FrappeResult<()> {
    let mut st = DocState::new_doc(ctx, doctype).await?;
    for &(field, value) in values {
        st.doc.set(field, Value::from(value));
    }
    st.flags.ignore_permissions = ignore_permissions;
    st.flags.internal_use = Some(Use::InternalInsert);
    lifecycle::insert(ctx, &mut st).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn frappe_language_file() {
        let files = karat_core::AppFiles::layered(
            "/tidak/ada",
            vec![("frappe".to_owned(), karat_upstream::frappe_app())],
        );
        let text = files
            .read_to_string("frappe", "geo/languages.csv")
            .unwrap()
            .unwrap();
        let rows = language_rows(&text).unwrap();
        assert_eq!(rows.len(), 82);
        assert_eq!(
            rows[0],
            [
                ("language_code", "af"),
                ("language_name", "Afrikaans"),
                ("enabled", "0")
            ]
        );
    }

    #[test]
    fn language_file_of_other_shape_rejected() {
        for text in [
            "",
            "code,language_name,enabled\naf,A,0\n",
            "language_code,language_name,enabled\naf,\"A, B\",0\n",
            "language_code,language_name,enabled\naf,A,0,x\n",
        ] {
            assert!(language_rows(text).is_err(), "{text:?}");
        }
    }
}
