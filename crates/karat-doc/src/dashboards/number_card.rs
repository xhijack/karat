//! Controller Number Card `Ported` (`frappe/desk/doctype/number_card/number_card.py`, v16.63.1; M6 S34).

use super::{invalid, on, refuse_export, text};
use crate::DocState;
use crate::contact::append_number_if_name_exists;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Number Card";

/// Claimed events (Number Card manifest).
pub const EVENTS: &[Event] = &[Event::Autoname, Event::Validate, Event::OnUpdate];

/// Controller Number Card.
pub struct NumberCardController;

/// Register Number Card as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NumberCardController));
}

impl DocController for NumberCardController {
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
                Event::Autoname => autoname(ctx, st).await?,
                Event::Validate => validate(ctx, st).await?,
                Event::OnUpdate => refuse_export(ctx, st)?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "NumberCardController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// An empty label gives no name; the save rejects the mandatory field after naming.
async fn autoname(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !on(st, "name") {
        let label = st.doc.get("label").cloned().unwrap_or(Value::Null);
        st.doc.set("name", label);
    }
    if on(st, "name") {
        let name = append_number_if_name_exists(ctx, DOCTYPE, &text(st, "name")).await?;
        st.doc.set("name", Value::Str(name));
    }
    Ok(())
}

async fn validate(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let missing = match text(st, "type").as_str() {
        "Document Type" => {
            if !(on(st, "document_type") && on(st, "function")) {
                Some("Document Type and Function are required to create a number card")
            } else if text(st, "function") != "Count" && !on(st, "aggregate_function_based_on") {
                Some("Aggregate Field is required to create a number card")
            } else {
                let meta = karat_meta::get_meta(ctx, &text(st, "document_type")).await?;
                (meta.istable() && !on(st, "parent_document_type"))
                    .then_some("Parent Document Type is required to create a number card")
            }
        }
        // The typo "Fucntion" comes from upstream.
        "Report" => ["report_name", "report_field", "function"]
            .iter()
            .any(|f| !on(st, f))
            .then_some(
                "Report Name, Report Field and Fucntion are required to create a number card",
            ),
        "Custom" => (!on(st, "method")).then_some("Method is required to create a number card"),
        _ => None,
    };
    if let Some(message) = missing {
        return Err(invalid(ctx, message));
    }
    refuse_export(ctx, st)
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
            &["autoname", "on_update", "validate"],
            &[
                ("hook:autoname", "c666d40cb85f645e"),
                ("hook:on_update", "c39ba771091bf86c"),
                ("hook:validate", "75c9b8bbec67b386"),
                ("module:add_card_to_dashboard", "38d8aa3a24a7a87f"),
                ("module:create_number_card", "adadc14a3babd8d2"),
                ("module:create_report_number_card", "1c7bda6000d9913f"),
                ("module:get_cards_for_user", "6d694692fcf0e02e"),
            ],
        );
    }
}
