//! Global Search Settings controller `Ported` (M6 S17): `frappe/desk/doctype/global_search_settings/
//! global_search_settings.py`. One hook, `validate`: DocTypes of the module Core and duplicate DocTypes are
//! rejected, then `frappe.cache.hdel("global_search", "search_priorities")`.
//!
//! The classes `GlobalSearchDocType`, `Gender`, and `Salutation` (filled by the setup wizard) are only `pass`, so
//! `Plain`.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::{DocState, pyval, share};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::collections::HashSet;
use std::sync::Arc;

pub const DOCTYPE: &str = "Global Search Settings";

/// Child table of the DocTypes that take part in Global Search.
pub const TABLE: &str = "allowed_in_global_search";

/// Claimed events (Global Search Settings manifest: `validate`).
pub const EVENTS: &[Event] = &[Event::Validate];

/// The class `GlobalSearchSettings`.
#[derive(Debug, Default)]
pub struct GlobalSearchSettingsController;

/// Register the DocTypes that `install_fixtures.py:install` writes.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(GlobalSearchSettingsController));
    reg.plain("Global Search DocType")
        .plain("Gender")
        .plain("Salutation");
}

impl DocController for GlobalSearchSettingsController {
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
                Event::Validate => validate(ctx, st).await?,
                _ => {
                    return Err(FrappeError::internal(format!(
                        "GlobalSearchSettingsController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let names: Vec<String> = st
        .doc
        .children
        .get(TABLE)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|r| r.get("document_type").map(pyval::cstr).unwrap_or_default())
        .collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let (mut core, mut repeated) = (Vec::new(), Vec::new());
    for dt in &names {
        if !seen.insert(dt) {
            repeated.push(share::bold(dt));
        }
        let meta = karat_meta::get_meta(ctx, dt).await?;
        if meta.module() == Some("Core") {
            core.push(share::bold(dt));
        }
    }
    if !core.is_empty() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!(
                "Core Modules {} cannot be searched in Global Search.",
                core.join(", ")
            ),
        ));
    }
    if !repeated.is_empty() {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Document Type {} has been repeated.", repeated.join(", ")),
        ));
    }
    crate::cache_keys::hdel(ctx, "global_search", "search_priorities").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }
}
