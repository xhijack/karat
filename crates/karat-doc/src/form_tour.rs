//! Controller Form Tour `Ported` (`frappe/desk/doctype/form_tour/form_tour.py`, v16.63.1; M6 S34, K-M6-115).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::dashboards::{on, refuse_export, text};
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value,
};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Form Tour";

/// Claimed events (Form Tour manifest).
pub const EVENTS: &[Event] = &[Event::BeforeSave, Event::OnUpdate, Event::OnTrash];

/// Controller Form Tour.
pub struct FormTourController;

/// Register Form Tour as `Ported` and its rows as `Plain` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(FormTourController));
    reg.plain("Form Tour Step");
}

impl DocController for FormTourController {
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
                Event::BeforeSave => before_save(ctx, st).await?,
                Event::OnUpdate | Event::OnTrash => {
                    crate::cache_keys::delete(ctx, &["bootinfo"]).await?;
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "FormTourController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

async fn before_save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if on(st, "is_standard") && !on(st, "module") {
        let module = standard_module(ctx, st).await?;
        st.doc.set("module", module);
    }
    if !on(st, "ui_tour") {
        describe_steps(ctx, st).await?;
    }
    refuse_export(ctx, st)
}

/// For Dashboard, upstream looks up a DocType with the name of its module; usually there is none, so the result is
/// None.
async fn standard_module(ctx: &mut Ctx, st: &DocState) -> FrappeResult<Value> {
    if on(st, "workspace_name") {
        return module_of(ctx, "Workspace", &text(st, "workspace_name")).await;
    }
    if on(st, "dashboard_name") {
        let module = module_of(ctx, "Dashboard", &text(st, "dashboard_name")).await?;
        return module_of(ctx, "DocType", &crate::pyval::cstr(&module)).await;
    }
    Ok(Value::from("Desk"))
}

async fn module_of(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<Value> {
    let sql = format!(
        "SELECT `module` FROM {} WHERE `name` = ? LIMIT 1",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(name)]).await?;
    Ok(rows
        .first()
        .and_then(|r| r.get("module"))
        .cloned()
        .unwrap_or(Value::Null))
}

/// The label and fieldtype of every step are copied from the meta. A missing field fails like upstream (attribute
/// of None).
async fn describe_steps(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `frappe.get_meta(None)` looks up a DocType named "None".
    let reference = match text(st, "reference_doctype") {
        name if name.is_empty() => "None".to_owned(),
        name => name,
    };
    let meta = karat_meta::get_meta(ctx, &reference).await?;
    for step in st.doc.children.get_mut("steps").into_iter().flatten() {
        let flag = |f: &str| step.get(f).is_some_and(crate::pyval::truthy);
        if flag("is_table_field") && flag("parent_fieldname") {
            let parent = field(&meta, step, "parent_fieldname", "options")?;
            let child = parent.get_str("options").unwrap_or("None").to_owned();
            step.set("child_doctype", copied(parent, "options"));
            let child = karat_meta::get_meta(ctx, &child).await?;
            let df = field(&child, step, "fieldname", "label")?;
            describe(step, df);
        } else {
            let df = field(&meta, step, "fieldname", "label")?;
            describe(step, df);
        }
    }
    Ok(())
}

fn copied(df: &MetaRow, attr: &str) -> Value {
    df.get_str(attr).map_or(Value::Null, Value::from)
}

fn describe(step: &mut Document, df: &MetaRow) {
    step.set("label", copied(df, "label"));
    step.set("fieldtype", copied(df, "fieldtype"));
}

/// `meta.get_field(step.<key>).<attr>`.
fn field<'m>(
    meta: &'m DocMeta,
    step: &Document,
    key: &str,
    attr: &str,
) -> FrappeResult<&'m MetaRow> {
    step.get(key)
        .and_then(crate::pyval::as_str)
        .and_then(|f| meta.get_field(f))
        .ok_or_else(|| {
            FrappeError::new(
                ExcType::AttributeError,
                format!("'NoneType' object has no attribute '{attr}'"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_and_fingerprint_is_pinned() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
        crate::dashboards::assert_pinned(
            DOCTYPE,
            &["before_save", "on_trash", "on_update"],
            &[
                ("hook:before_save", "5c2f13be7ff3fafb"),
                ("hook:on_trash", "0fe8b19482d010b2"),
                ("hook:on_update", "9ef2a579d344f9e8"),
                ("module:reset_tour", "8792731fbca25074"),
                ("module:update_user_status", "479aa3fc3a514a08"),
            ],
        );
    }
}
