//! Custom DocPerm controller `Ported` (M5 S15, FR-DESK-9, M5-D12; ADR 0004 variant D+):
//! `frappe/core/doctype/custom_docperm/custom_docperm.py`.
//!
//! - `on_update` (37-38): `frappe.clear_cache(doctype=self.parent)` = [`karat_meta::cache::clear_doctype_cache`]
//!   (Redis meta, L1 of all processes through the invalidation message, `reset_metadata_version`; that function
//!   already queues the repeat after commit and rollback, M5-D11 a). `Meta.set_custom_permissions` makes Custom
//!   DocPerm replace DocPerm, so other processes use the new rules as soon as the meta is dropped. Empty `parent`:
//!   the full `frappe.clear_cache()` = [`crate::custom::clear_cache_for`].
//! - `get_permission_log_options` (40-41): `{"for_doctype": "DocType", "for_document": self.parent}` (Permission
//!   Log of all fields, `reference_type` Custom DocPerm, `reference` the rule name; [`crate::perm_log`]).
//! - `update_custom_docperm(docperm, values)` (44-47): [`update_custom_docperm`].

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::perm_log::PermLogOptions;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom DocPerm";

/// Claimed events (Custom DocPerm manifest: `on_update`).
pub const EVENTS: &[Event] = &[Event::OnUpdate];

/// Controller Custom DocPerm.
pub struct CustomDocPermController;

/// Register Custom DocPerm as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomDocPermController));
}

/// `self.parent` as text (`None` when None or not a str; "" stays `Some("")`, which its users tell apart).
fn parent_of(st: &DocState) -> Option<String> {
    match st.doc.get("parent") {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

impl DocController for CustomDocPermController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    /// `get_permission_log_options(event)`: `{"for_doctype": "DocType", "for_document": self.parent}`.
    fn perm_log_options(&self, st: &DocState, _ev: Event) -> Option<PermLogOptions> {
        Some(PermLogOptions {
            for_doctype: Some("DocType"),
            for_document: parent_of(st),
            fields: None,
        })
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::OnUpdate => on_update(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "CustomDocPermController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// The `doctype` argument of `frappe.clear_cache(doctype=self.parent)` that passes `if doctype:`: a non-empty str;
/// None, "" (and a value that is not a str, which is not stored in a Data field) mean the full site cache.
fn clear_cache_doctype(parent: Option<&Value>) -> Option<&str> {
    match parent {
        Some(Value::Str(s)) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    }
}

/// `on_update`: `frappe.clear_cache(doctype=self.parent)` (`frappe/cache_manager.py:clear_cache` 297: `if doctype:`
/// the cache of that DocType, otherwise with `user=None` all site caches).
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    match clear_cache_doctype(st.doc.get("parent")) {
        Some(parent) => {
            karat_meta::cache::clear_doctype_cache(ctx, parent).await?;
        }
        // `parent` None or "" (a Custom DocPerm through REST/`frappe.client.insert` without `parent`; the oracle
        // accepts it, checked on OE 15 Dec 2026): the full `frappe.clear_cache()` = `cache_manager.py:clear_cache`
        // 311-329.
        None => {
            crate::custom::clear_cache_for(ctx, None).await?;
        }
    }
    Ok(())
}

/// `update_custom_docperm(docperm, values)`: `frappe.get_doc("Custom DocPerm", docperm)`, `update(values)`,
/// `save(ignore_permissions=True)`.
pub async fn update_custom_docperm(
    ctx: &mut Ctx,
    docperm: &str,
    values: &Map<String, Json>,
) -> FrappeResult<()> {
    let Some(loaded) = crate::load::get_doc(ctx, DOCTYPE, docperm, false).await? else {
        return Err(crate::load::not_found(ctx, DOCTYPE, docperm));
    };
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.update(ctx, values).await?;
    st.flags.ignore_permissions = true;
    crate::lifecycle::save(ctx, &mut st).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_cache_empty_parent_means_full() {
        assert_eq!(
            clear_cache_doctype(Some(&Value::from("KT Simple"))),
            Some("KT Simple")
        );
        assert_eq!(clear_cache_doctype(Some(&Value::from(""))), None);
        assert_eq!(clear_cache_doctype(Some(&Value::Null)), None);
        assert_eq!(clear_cache_doctype(None), None);
    }

    #[test]
    fn registered_as_ported_on_update() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Fingerprint pin of the ported logic (ADR 0004 variant D+ item 2): the upstream body changes when the tag goes up
    /// -> the test fails, review this module again.
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("Custom DocPerm in the manifest");
        assert_eq!(c.hooks, vec!["on_update".to_owned()]);
        assert!(c.perm_log);
        for (key, want) in [
            ("hook:on_update", "14cff8639f80be2d"),
            ("method:get_permission_log_options", "5ea3a0451c055977"),
            ("module:update_custom_docperm", "10f091e23f2584d6"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
