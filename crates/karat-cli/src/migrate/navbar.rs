//! `frappe/core/doctype/navbar_settings/navbar_settings.py:sync_standard_items`: the standard items of Navbar Settings
//! are synced with the app hooks, without touching items made on the site or a `hidden` that the site changed.

use karat_core::{Ctx, FrappeResult, Value};
use karat_doc::{DocState, child, lifecycle, load, pyval};
use serde_json::Value as Json;
use std::collections::HashSet;

const NAVBAR_SETTINGS: &str = "Navbar Settings";
/// `(table field, hook)`. The document is saved once per table, even if nothing changed.
const TABLES: [(&str, &str); 2] = [
    ("settings_dropdown", "standard_navbar_items"),
    ("help_dropdown", "standard_help_items"),
];

pub async fn sync_standard_items(ctx: &mut Ctx) -> FrappeResult<()> {
    let hooks = karat_sdk::hooks::site_hooks(&ctx.site, &mut ctx.db).await?;
    for (field, hook) in TABLES {
        let Some(loaded) = load::get_doc(ctx, NAVBAR_SETTINGS, NAVBAR_SETTINGS, false).await?
        else {
            return Err(load::not_found(ctx, NAVBAR_SETTINGS, NAVBAR_SETTINGS));
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        sync_table(&mut st, field, hooks.list(hook))?;
        lifecycle::save(ctx, &mut st).await?;
    }
    Ok(())
}

/// `sync_table(key, hook)` without loading and `save()`. New items are inserted at their position in the hook.
fn sync_table(st: &mut DocState, field: &str, items: &[Json]) -> FrappeResult<()> {
    let label = |item: &Json| item.get("item_label").map_or(Value::Null, pyval::from_json);
    let existing: HashSet<String> = st
        .doc
        .children
        .get(field)
        .into_iter()
        .flatten()
        .map(|row| key(row.get("item_label")))
        .collect();
    for (position, item) in items.iter().enumerate() {
        if existing.contains(&key(Some(&label(item)))) {
            continue;
        }
        let metas = st.metas.clone();
        let row = child::init_child(&st.doc, &metas, field, Value::Json(item.clone()))?;
        let table = st.doc.children.entry(field.to_owned()).or_default();
        table.insert(position.min(table.len()), row);
        for (idx, row) in (1..).zip(table.iter_mut()) {
            row.set("idx", Value::Int(idx));
        }
    }
    let standard: HashSet<String> = items.iter().map(|i| key(Some(&label(i)))).collect();
    if let Some(table) = st.doc.children.get_mut(field) {
        table.retain(|row| {
            !row.get("is_standard").is_some_and(pyval::truthy)
                || standard.contains(&key(row.get("item_label")))
        });
    }
    Ok(())
}

/// Python dict key for `item_label`; `None` is not equal to empty text.
fn key(label: Option<&Value>) -> String {
    match label {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => format!("={}", pyval::cstr(v)),
    }
}
