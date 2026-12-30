//! `frappe/installer.py:sync_module_defs`: Module Def rows for modules that an app added after it was installed.
//! No row is deleted.

use super::orphans::Apps;
use super::output::Output;
use crate::install::insert_module_def;
use crate::install::sync::module_list;
use karat_core::{Ctx, FrappeResult, Value};
use karat_doc::pyval::truthy;
use std::collections::HashMap;

/// A Module Def row that already exists.
struct Row {
    custom: bool,
    placed: bool,
}

/// Names of the modules whose rows were added.
pub async fn sync_module_defs(
    ctx: &mut Ctx,
    apps: Apps<'_>,
    out: &Output,
) -> FrappeResult<Vec<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name`, `app_name`, `custom` from `tabModule Def`",
        &[],
    )
    .await?;
    let mut existing: HashMap<String, Row> = rows
        .iter()
        .filter_map(|r| {
            let set = |key: &str| r.get(key).is_some_and(truthy);
            let row = Row {
                custom: set("custom"),
                placed: set("app_name"),
            };
            Some((r.get("name")?.as_str()?.to_owned(), row))
        })
        .collect();
    let (mut added, mut repaired) = (Vec::new(), Vec::new());
    for app in apps.installed {
        for module in module_list(apps.files, app)? {
            if let Some(row) = existing.get_mut(&module).filter(|row| !row.custom) {
                if !row.placed {
                    karat_db::execute(
                        &mut ctx.db,
                        "update `tabModule Def` set `app_name` = ? where `name` = ?",
                        &[Value::from(app.as_str()), Value::from(module.as_str())],
                    )
                    .await?;
                    row.placed = true;
                    repaired.push(module);
                }
                continue;
            }
            insert_module_def(ctx, app, &module, true).await?;
            let row = Row {
                custom: false,
                placed: true,
            };
            existing.insert(module.clone(), row);
            added.push(module);
        }
    }
    if !repaired.is_empty() {
        out.line(format!(
            "Placed modules that had no app: {}",
            super::comma_and(&repaired)
        ));
    }
    Ok(added)
}
