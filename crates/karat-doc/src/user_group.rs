//! `Ported` User Group controller (G3C-3, K-M5-50; ADR 0004 variant D+): `frappe/core/doctype/user_group/user_group.py`
//! (class `UserGroup`, v16.63.1). Manifest: the only class hooks are `after_insert` and `on_trash`, both
//! `frappe.cache.delete_key("user_groups")` (24/27), i.e. the `get_user_groups` cache of
//! `desk/search.py:get_names_for_mentions` (`karat-desk` `search/mentions.rs`). An ordinary save (there is no
//! `on_update`) does not drop the cache, the same as upstream.
//!
//! The drop runs at the upstream point and is repeated after commit and after rollback (M5-D11 a): a reader in another
//! process that refills it from the old committed data between the first drop and the commit does not leave a stale
//! value without a TTL.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

/// DocType name.
pub const DOCTYPE: &str = "User Group";

/// `frappe.cache` key of the User Group mention list (`desk/search.py:571`).
pub const USER_GROUPS_KEY: &str = "user_groups";

/// Events claimed (User Group manifest: `after_insert`, `on_trash`).
pub const EVENTS: &[Event] = &[Event::AfterInsert, Event::OnTrash];

/// The `UserGroup` class.
#[derive(Debug, Default)]
pub struct UserGroupController;

/// Register User Group as `Ported` in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(UserGroupController));
}

impl DocController for UserGroupController {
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
            match ev {
                Event::AfterInsert | Event::OnTrash => {
                    delete_cache_key(ctx, USER_GROUPS_KEY).await?
                }
                _ => {
                    return Err(FrappeError::internal(format!(
                        "UserGroupController does not claim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `frappe.cache.delete_key(key)` for a site key, repeated after commit and after rollback (M5-D11 a). Redis
/// unreachable: the error is passed on, as for the cache drops of other controllers (`user/update.rs`).
pub async fn delete_cache_key(ctx: &mut Ctx, key: &str) -> FrappeResult<()> {
    crate::cache_keys::delete(ctx, &[key]).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn ported_is_registered() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Pins the fingerprint of the ported logic (ADR 0004 variant D+ item 2): when the upstream body changes at a tag
    /// bump -> the test fails, check this module again.
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("User Group in the manifest");
        assert_eq!(
            c.hooks,
            vec!["after_insert".to_owned(), "on_trash".to_owned()]
        );
        for (key, want) in [
            ("hook:after_insert", "77094954f8a0dc2f"),
            ("hook:on_trash", "9e8e4e1d1714b31b"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
