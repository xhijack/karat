//! `Ported` Module Onboarding controller (M5 S10, S-DESK-05 c; ADR 0004 variant D+):
//! `frappe/desk/doctype/module_onboarding/module_onboarding.py`.
//!
//! - `on_update` (30-35): `if frappe.conf.developer_mode: export_to_files(...)` for the onboarding and each of its
//!   steps. Without `developer_mode` (oracle and Karat dev) it does nothing; with `developer_mode` D-4
//!   (exporting module files is not ported yet).
//!
//! - Document method `reset_progress` (M6 S34): the status of the onboarding and all its steps goes back to not
//!   completed.
//!
//! Used by the job `ModuleOnboarding.mark_as_completed` (`self.is_complete = True; self.save(ignore_permissions=True)`)
//! that `check_completion` enqueues from `get_desktop_page` (`karat-desk/src/nav/onboarding.rs`). The read logic
//! (`get_allowed_roles`, `required_steps_done`, `check_completion`) is in that module.

use crate::controller::{ControllerRegistry, DocController, DocMethod, Event};
use crate::lifecycle::{DbSetOpts, db_set};
use crate::{DocState, load, pyval};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Module Onboarding";

/// Events claimed (Module Onboarding manifest: `on_update`).
pub const EVENTS: &[Event] = &[Event::OnUpdate];

/// Whitelisted methods of the `ModuleOnboarding` class.
pub const METHODS: &[(&str, DocMethod)] = &[("reset_progress", reset_progress)];

/// Onboarding DocTypes with a `Document` class without hooks. The read logic of Onboarding Step is in
/// `karat-desk/src/nav/onboarding.rs`.
const PLAIN: [&str; 3] = [
    "Onboarding Permission",
    "Onboarding Step",
    "Onboarding Step Map",
];

/// Controller Module Onboarding.
pub struct ModuleOnboardingController;

/// Register Module Onboarding as `Ported` and [`PLAIN`] in the built-in registry.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ModuleOnboardingController));
    for doctype in PLAIN {
        reg.plain(doctype);
    }
}

impl DocController for ModuleOnboardingController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        _st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::OnUpdate => on_update(ctx)?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ModuleOnboardingController does not claim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `on_update`: `if frappe.conf.developer_mode:` export the files (Python truthiness of the config value).
fn on_update(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.site.config.truthy("developer_mode") {
        // STUB S-DESK-05: `export_to_files` of Module Onboarding and Onboarding Step in developer_mode.
        return Err(
            ctx.not_implemented("Module Onboarding on_update export_to_files (developer_mode)")
        );
    }
    Ok(())
}

/// `reset_progress(self)`: needs write permission on the onboarding, its steps are written without their own permission
/// check.
fn reset_progress<'a>(
    ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let name = st.doc.get("name").map(pyval::cstr).unwrap_or_default();
        let perm = karat_perm::HasPerm::new(DOCTYPE, "write").name(&name);
        karat_perm::has_permission_or_throw(ctx, perm).await?;
        let zero = |field| [(field, Value::Int(0))];
        db_set(ctx, st, &zero("is_complete"), DbSetOpts::default()).await?;

        let rows = st.doc.children.get("steps").into_iter().flatten();
        let steps: Vec<String> = rows
            .map(|row| row.get("step").map(pyval::cstr).unwrap_or_default())
            .collect();
        for step in steps {
            let Some(loaded) = load::get_doc(ctx, "Onboarding Step", &step, false).await? else {
                return Err(load::not_found(ctx, "Onboarding Step", &step));
            };
            let mut step = DocState::from_loaded(loaded.doc, loaded.metas);
            for field in ["is_complete", "is_skipped"] {
                db_set(ctx, &mut step, &zero(field), DbSetOpts::default()).await?;
            }
        }
        ctx.msgprint(MsgPrint::new("Module onboarding progress reset").alert())?;
        Ok(None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_as_ported_on_update() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Pins the fingerprint of the ported logic (ADR 0004 variant D+ item 2): when the upstream body changes at a tag
    /// bump -> the test fails, check this module and `karat-desk/src/nav/onboarding.rs` again.
    #[test]
    fn upstream_fingerprint_is_pinned() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("Module Onboarding in the manifest");
        assert_eq!(c.hooks, vec!["on_update".to_owned()]);
        for (key, want) in [
            ("hook:on_update", "ee071259d4b2b6ac"),
            ("method:check_completion", "fca1a3fc5f3961b5"),
            ("method:get_allowed_roles", "5240da7b60c10c71"),
            ("method:mark_as_completed", "9144c7a6c852f248"),
            ("method:required_steps_done", "7d6fa0dfb7c383ba"),
            ("module:can_update_step", "992578c13c54c982"),
            ("module:capture_step_update", "15922d996b04fced"),
            ("module:update_completion", "10687ccf9e49c390"),
            ("whitelisted:reset_progress", "8a134251e3d788dc"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
        let s = m
            .get("Onboarding Step")
            .expect("Onboarding Step in the manifest");
        for (key, want) in [
            ("method:is_done", "5c0f616ca78985e5"),
            ("method:is_work_done", "8cea4f383deafa17"),
            ("method:is_onboarding_done", "30e5400d1beef0e6"),
            ("method:get_record_filters", "b1985993ff21801d"),
            ("module:get_step_details", "03ed5643e1e2151d"),
            ("module:can_import", "4977ad41f7f38934"),
            ("method:throw_if_unfinished", "3c5c4e3e72e082b2"),
            ("module:get_onboarding_steps", "f7b8274d3ac817d5"),
        ] {
            assert_eq!(
                s.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
