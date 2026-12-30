//! Dashboard Chart Source controller `Ported`
//! (`frappe/desk/doctype/dashboard_chart_source/dashboard_chart_source.py`, v16.63.1; M6 S34). A chart source is an
//! app file: outside `developer_mode` it can be created and deleted only from the CLI.

use super::invalid;
use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Dashboard Chart Source";

/// Claimed events (Dashboard Chart Source manifest).
pub const EVENTS: &[Event] = &[Event::OnUpdate, Event::OnTrash];

/// Controller Dashboard Chart Source.
pub struct ChartSourceController;

/// Register Dashboard Chart Source as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ChartSourceController));
}

impl DocController for ChartSourceController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            let (allowed, refused) = match ev {
                Event::OnUpdate => (
                    ctx.request.is_none(),
                    "Creation of this document is only permitted in developer mode.",
                ),
                Event::OnTrash => (
                    ctx.flags.in_migrate,
                    "Deletion of this document is only permitted in developer mode.",
                ),
                _ => {
                    return Err(FrappeError::internal(format!(
                        "ChartSourceController does not claim {}",
                        ev.as_str()
                    )));
                }
            };
            if allowed {
                return Ok(None);
            }
            if ctx.site.config.truthy("developer_mode") {
                // STUB S-DESK-13: `export_to_files` and `delete_folder` of a chart source in app files.
                return Err(
                    ctx.not_implemented("changing a Dashboard Chart Source (developer_mode)")
                );
            }
            Err(invalid(ctx, refused))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_and_fingerprint_is_pinned() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
        super::super::assert_pinned(
            DOCTYPE,
            &["on_trash", "on_update"],
            &[
                ("hook:on_trash", "66c248189e563d6a"),
                ("hook:on_update", "3c3754b34c041d34"),
                ("method:read_config", "fac0b9ce230b2b99"),
                ("module:get_config", "9eaa6beb26878779"),
            ],
        );
    }
}
