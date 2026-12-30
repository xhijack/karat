//! Custom Role (`core/doctype/custom_role/custom_role.py`): replacement roles for one Page or Report.

use super::dbapi::{self, field};
use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event, PermLogOptions};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom Role";

struct CustomRole;

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomRole));
}

impl DocController for CustomRole {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn perm_log_options(&self, st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        let (doctype, target) = if field(st, "report").is_empty() {
            ("Page", "page")
        } else {
            ("Report", "report")
        };
        Some(PermLogOptions {
            for_doctype: Some(doctype),
            for_document: Some(field(st, target)).filter(|n| !n.is_empty()),
            fields: Some(&["roles"]),
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            if ev != Event::Validate {
                return Err(dbapi::unclaimed(DOCTYPE, ev));
            }
            let report = field(st, "report");
            if !report.is_empty() && field(st, "ref_doctype").is_empty() {
                let found = dbapi::get_value(ctx, "Report", &json!(report), "ref_doctype").await?;
                st.doc.set("ref_doctype", found.unwrap_or(Value::Null));
            }
            Ok(None)
        })
    }
}
