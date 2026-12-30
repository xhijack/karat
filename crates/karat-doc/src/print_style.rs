//! Controller Print Style `Ported` (`frappe/printing/doctype/print_style/print_style.py`, v16.63.1; M6 S14,
//! FR-DESK-13).

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Print Style";

/// Events claimed (Print Style manifest).
pub const EVENTS: &[Event] = &[Event::Validate, Event::OnUpdate];

/// Controller Print Style.
pub struct PrintStyleController;

/// Register Print Style as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PrintStyleController));
}

impl DocController for PrintStyleController {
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
                Event::Validate => validate(ctx, st)?,
                // `export_doc` writes files only in developer_mode, which `validate` has already rejected.
                Event::OnUpdate => {}
                _ => {
                    return Err(FrappeError::internal(format!(
                        "PrintStyleController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let standard = st.doc.get("standard").is_some_and(pyval::truthy);
    if !standard || ctx.flags.in_import {
        return Ok(());
    }
    if ctx.site.config.truthy("developer_mode") {
        // STUB S-DESK-13: `export_module_json` writes app files.
        return Err(ctx.not_implemented("saving a standard Print Style (developer_mode)"));
    }
    Err(ctx.throw(
        ExcType::ValidationError,
        "Standard Print Style cannot be changed. Please duplicate to edit.",
    ))
}
