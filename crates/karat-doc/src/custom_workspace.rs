//! Custom Workspace controller `Ported` and its writes (`frappe/desk/doctype/custom_workspace/custom_workspace.py`,
//! v16.63.1; M6 s35, FR-DESK-10): site edits on top of a standard page owned by an app. The read path is
//! `karat-desk` `nav/workspaces.rs`.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::delete::{DeleteOpts, delete_doc};
use crate::workspace::{is_workspace_manager, sanitize_content};
use crate::{DocState, cache_keys, child, lifecycle, load, pyval};
use indexmap::{IndexMap, IndexSet};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom Workspace";

/// Keys of `WIDGET_PARENTFIELD`: block types that point to a row of a child table of the page.
const WIDGET_TYPES: [&str; 6] = [
    "card",
    "shortcut",
    "chart",
    "quick_list",
    "number_card",
    "custom_block",
];

const EVENTS: &[Event] = &[
    Event::BeforeValidate,
    Event::Validate,
    Event::OnUpdate,
    Event::OnTrash,
];

/// Controller Custom Workspace.
pub struct CustomWorkspaceController;

/// Register Custom Workspace as `Ported`.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomWorkspaceController));
}

impl DocController for CustomWorkspaceController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::BeforeValidate => {
                    for field in ["content", "widgets"] {
                        if let Some(text) = st.doc.get(field).and_then(pyval::as_str) {
                            let clean = sanitize_content(text)?;
                            st.doc.set(field, Value::Str(clean));
                        }
                    }
                }
                Event::Validate => {
                    let page = st.doc.get("workspace").cloned().unwrap_or(Value::Null);
                    if !is_standard(ctx, page).await? {
                        return Err(ctx.throw(
                            ExcType::ValidationError,
                            "Only standard (app-shipped) workspaces can be customized.",
                        ));
                    }
                }
                Event::OnUpdate | Event::OnTrash => {
                    cache_keys::delete(ctx, &["bootinfo", "customized_workspace_names"]).await?;
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "CustomWorkspaceController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `frappe.db.get_value("Workspace", workspace, "standard")`.
async fn is_standard(ctx: &mut Ctx, page: Value) -> FrappeResult<bool> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `standard` FROM `tabWorkspace` WHERE `name` = ? LIMIT 1",
        &[page],
    )
    .await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("standard"))
        .is_some_and(pyval::truthy))
}

/// `_get_or_new(workspace)`.
async fn get_or_new(ctx: &mut Ctx, workspace: &str) -> FrappeResult<DocState> {
    let mut st = match load::get_doc(ctx, DOCTYPE, workspace, false).await? {
        Some(found) => DocState::from_loaded(found.doc, found.metas),
        None => {
            let values = IndexMap::from([("workspace".to_owned(), Value::from(workspace))]);
            DocState::from_values(ctx, DOCTYPE, values).await?
        }
    };
    st.flags.ignore_permissions = true;
    Ok(st)
}

/// `upsert_content_customization(workspace, edited_content, new_widgets)`.
pub async fn upsert_content_customization(
    ctx: &mut Ctx,
    workspace: &str,
    edited_content: &Json,
    new_widgets: &Json,
) -> FrappeResult<()> {
    let mut st = get_or_new(ctx, workspace).await?;
    let stored = st.doc.get("widgets").filter(|v| pyval::truthy(v));
    let stored = stored.map_or_else(|| "{}".to_owned(), pyval::cstr);
    let Json::Object(mut widgets) = karat_meta::user_settings::json_loads_stdlib(&stored)? else {
        return Err(no_attribute("setdefault"));
    };
    // `(new_widgets or {}).items()`.
    match new_widgets {
        Json::Object(added) => {
            for (kind, items) in added {
                if !karat_core::pystr::truthy(items) {
                    continue;
                }
                let kept = widgets.entry(kind.clone()).or_insert_with(|| json!([]));
                let (Json::Array(kept), Json::Array(items)) = (kept, items) else {
                    return Err(no_attribute("extend"));
                };
                kept.extend(items.iter().cloned());
            }
        }
        other if karat_core::pystr::truthy(other) => return Err(no_attribute("items")),
        _ => {}
    }
    let widgets = prune_widgets(widgets, edited_content)?;
    let content = karat_core::json::py_json_dumps(edited_content);
    st.doc.set("content", Value::Str(content));
    let widgets = karat_core::json::py_json_dumps(&Json::Object(widgets));
    st.doc.set("widgets", Value::Str(widgets));
    Box::pin(lifecycle::save(ctx, &mut st)).await
}

fn no_attribute(name: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("object has no attribute '{name}'"),
    )
}

/// `_prune_widgets(widgets, content)`: only widgets that a block still refers to, one per label (the last value at
/// the position of the first).
fn prune_widgets(widgets: Map<String, Json>, content: &Json) -> FrappeResult<Map<String, Json>> {
    let mut referenced: HashMap<&str, HashSet<Json>> = HashMap::new();
    let blocks = pyval::json_iter(content)?;
    for block in blocks.iter() {
        let block = block.as_object().ok_or_else(|| no_attribute("get"))?;
        let Some(kind) = block
            .get("type")
            .and_then(Json::as_str)
            .filter(|t| WIDGET_TYPES.contains(t))
        else {
            continue;
        };
        let data = block.get("data").and_then(Json::as_object);
        let label = data.and_then(|d| d.get(&format!("{kind}_name")));
        referenced
            .entry(kind)
            .or_default()
            .insert(label.cloned().unwrap_or(Json::Null));
    }
    let mut pruned = Map::new();
    for (kind, items) in widgets {
        let labels = referenced.get(kind.as_str());
        let Json::Array(items) = items else {
            return Err(no_attribute("get"));
        };
        let mut kept: IndexMap<Json, Json> = IndexMap::new();
        for item in items {
            let label = item
                .as_object()
                .ok_or_else(|| no_attribute("get"))?
                .get("label")
                .cloned()
                .unwrap_or(Json::Null);
            if labels.is_some_and(|l| l.contains(&label)) {
                kept.insert(label, item);
            }
        }
        if !kept.is_empty() {
            pruned.insert(kind, kept.into_values().collect());
        }
    }
    Ok(pruned)
}

/// `upsert_property_customization` and `upsert_settings_customization`: appearance, and roles as a difference from
/// the roles of the base page. `None` = not touched. The arguments `visibility`, `override_sequence`, and
/// `sequence_id` have no caller in v16.63.1.
pub async fn upsert_settings_customization(
    ctx: &mut Ctx,
    workspace: &str,
    icon: Option<&str>,
    indicator_color: Option<&str>,
    roles: Option<&BTreeSet<String>>,
) -> FrappeResult<()> {
    let mut st = get_or_new(ctx, workspace).await?;
    for (field, value) in [("icon", icon), ("indicator_color", indicator_color)] {
        if let Some(value) = value {
            st.doc.set(field, Value::from(value));
        }
    }
    if let Some(desired) = roles {
        let base: BTreeSet<String> = karat_db::sql(
            &mut ctx.db,
            "SELECT `role` FROM `tabHas Role` WHERE `parenttype` = 'Workspace' AND `parentfield` = 'roles' \
             AND `parent` = ?",
            &[Value::from(workspace)],
        )
        .await?
        .iter()
        .filter_map(|r| r.get("role").map(pyval::cstr))
        .collect();
        for (field, diff) in [
            ("added_roles", desired.difference(&base)),
            ("removed_roles", base.difference(desired)),
        ] {
            let rows = diff.map(|r| json!({"role": r})).collect();
            child::set_table(&mut st.doc, &st.metas, field, Value::Json(rows))?;
        }
    }
    Box::pin(lifecycle::save(ctx, &mut st)).await
}

/// `reset_workspace_customization(workspace)`. The deletion still checks permission on Custom Workspace.
pub async fn reset_workspace_customization(ctx: &mut Ctx, workspace: &str) -> FrappeResult<()> {
    if !is_workspace_manager(ctx).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You need to be Workspace Manager to reset a workspace.",
        ));
    }
    let name = Value::from(workspace);
    delete_doc(ctx, DOCTYPE, &name, &DeleteOpts::default()).await?;
    Ok(())
}

/// Labels of the `kind` blocks in `content`, in order of appearance (`clean_up`).
pub(crate) fn block_labels(blocks: &Json) -> FrappeResult<HashMap<&'static str, IndexSet<Json>>> {
    let key_error = |k: &str| FrappeError::new(ExcType::KeyError, format!("'{k}'"));
    let not_dict = || FrappeError::new(ExcType::TypeError, "block is not a dict");
    let mut out: HashMap<&'static str, IndexSet<Json>> = HashMap::new();
    for block in pyval::json_iter(blocks)?.iter() {
        let block = block.as_object().ok_or_else(not_dict)?;
        let kind = block.get("type").ok_or_else(|| key_error("type"))?;
        let Some(kind) = WIDGET_TYPES.into_iter().find(|k| Some(*k) == kind.as_str()) else {
            continue;
        };
        let field = format!("{kind}_name");
        let data = block.get("data").ok_or_else(|| key_error("data"))?;
        let label = data.get(&field).ok_or_else(|| key_error(&field))?;
        out.entry(kind).or_default().insert(label.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// `_prune_widgets`: those without a reference are dropped, a duplicate label leaves the last one at the first
    /// position.
    #[test]
    fn widgets_without_block_are_dropped() {
        let Json::Object(widgets) = json!({
            "shortcut": [
                {"label": "A", "v": 1}, {"label": "B"}, {"label": "C"}, {"label": "A", "v": 2}
            ],
            "chart": [{"label": "A"}],
            "tak_dikenal": [{"label": "A"}],
        }) else {
            unreachable!()
        };
        let content = json!([
            {"type": "shortcut", "data": {"shortcut_name": "C"}},
            {"type": "shortcut", "data": {"shortcut_name": "A"}},
            {"type": "header", "data": {"text": "A"}},
            {"type": "chart"},
        ]);
        let pruned = Json::Object(prune_widgets(widgets, &content).unwrap());
        assert_eq!(
            pruned,
            json!({"shortcut": [{"label": "A", "v": 2}, {"label": "C"}]})
        );
    }
}
