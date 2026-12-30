//! `Ported` Print Settings controller (`frappe/printing/doctype/print_settings/print_settings.py`, v16.63.1; M6 S14,
//! FR-DESK-13). Its methods are in `karat_desk::print`.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Print Settings";

/// Events claimed (Print Settings manifest).
pub const EVENTS: &[Event] = &[Event::Onload, Event::Validate, Event::OnUpdate];

/// Controller Print Settings.
pub struct PrintSettingsController;

/// Register Print Settings as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(PrintSettingsController));
}

impl DocController for PrintSettingsController {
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
                Event::Onload => {
                    let rows = karat_db::sql(
                        &mut ctx.db,
                        "SELECT COUNT(*) AS `n` FROM `tabPrint Format` WHERE `pdf_generator` = 'wkhtmltopdf'",
                        &[],
                    )
                    .await?;
                    let count = rows
                        .first()
                        .and_then(|r| r.get("n"))
                        .map_or(Json::from(0), Value::to_json);
                    crate::user::set_onload(st, "wkhtmltopdf_print_formats", count);
                }
                Event::Validate => {
                    let set = |field: &str| st.doc.get(field).is_some_and(pyval::truthy);
                    let custom =
                        matches!(st.doc.get("pdf_page_size"), Some(Value::Str(s)) if s == "Custom");
                    if custom && !(set("pdf_page_height") && set("pdf_page_width")) {
                        return Err(ctx.throw(
                            ExcType::ValidationError,
                            "Page height and width cannot be zero",
                        ));
                    }
                }
                Event::OnUpdate => crate::custom::clear_cache_for(ctx, None).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "PrintSettingsController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}
