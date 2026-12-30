//! Controller Custom HTML Block `Ported` (`frappe/desk/doctype/custom_html_block/custom_html_block.py`, v16.63.1; M6
//! S34).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom HTML Block";

/// Claimed events (Custom HTML Block manifest).
pub const EVENTS: &[Event] = &[Event::Validate];

/// Roles that may create a public block.
const PUBLISHERS: [&str; 3] = ["Administrator", "System Manager", "Workspace Manager"];

/// Controller Custom HTML Block.
pub struct HtmlBlockController;

/// Register Custom HTML Block as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(HtmlBlockController));
}

impl DocController for HtmlBlockController {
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
            if ev != Event::Validate {
                return Err(FrappeError::internal(format!(
                    "HtmlBlockController does not claim {}",
                    ev.as_str()
                )));
            }
            let roles = karat_perm::roles::session_roles(ctx).await?;
            if !roles.iter().any(|r| PUBLISHERS.contains(&r.as_str())) {
                st.doc.set("private", Value::Int(1));
            }
            Ok(None)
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
            &["validate"],
            &[
                ("hook:validate", "0c9cb1a406e13968"),
                ("method:validate_private", "0a6613014fba41c1"),
                ("module:get_custom_blocks_for_user", "16bdead74e7a76c7"),
            ],
        );
    }
}
