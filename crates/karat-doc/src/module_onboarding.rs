//! Controller Module Onboarding `Ported` (M5 S10, S-DESK-05 c; ADR 0004 varian D+):
//! `frappe/desk/doctype/module_onboarding/module_onboarding.py`.
//!
//! - `on_update` (30-35): `if frappe.conf.developer_mode: export_to_files(...)` untuk onboarding dan setiap
//!   langkahnya. Tanpa `developer_mode` (oracle dan dev Karat) tidak melakukan apa pun; dengan `developer_mode` D-4
//!   (ekspor berkas modul belum di-port).
//!
//! Dipakai job `ModuleOnboarding.mark_as_completed` (`self.is_complete = True; self.save(ignore_permissions=True)`)
//! yang di-enqueue `check_completion` dari `get_desktop_page` (`karat-desk/src/nav/onboarding.rs`). Logika baca
//! (`get_allowed_roles`, `required_steps_done`, `check_completion`) ada di modul itu.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

pub const DOCTYPE: &str = "Module Onboarding";

/// Event yang diklaim (manifest Module Onboarding: `on_update`).
pub const EVENTS: &[Event] = &[Event::OnUpdate];

/// Controller Module Onboarding.
pub struct ModuleOnboardingController;

/// Daftarkan Module Onboarding `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ModuleOnboardingController));
}

impl DocController for ModuleOnboardingController {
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
                Event::OnUpdate => on_update(ctx)?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "ModuleOnboardingController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `on_update`: `if frappe.conf.developer_mode:` ekspor berkas (kebenaran Python nilai config).
fn on_update(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.site.config.truthy("developer_mode") {
        // STUB S-DESK-05: `export_to_files` Module Onboarding dan Onboarding Step di developer_mode.
        return Err(
            ctx.not_implemented("Module Onboarding on_update export_to_files (developer_mode)")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terdaftar_sebagai_ported_on_update() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Pin sidik jari logika yang di-port (ADR 0004 varian D+ butir 2): badan upstream berubah saat naik tag ->
    /// uji gagal, periksa ulang modul ini dan `karat-desk/src/nav/onboarding.rs`.
    #[test]
    fn sidik_jari_upstream_dipin() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("Module Onboarding di manifest");
        assert_eq!(c.hooks, vec!["on_update".to_owned()]);
        for (key, want) in [
            ("hook:on_update", "ee071259d4b2b6ac"),
            ("method:check_completion", "fca1a3fc5f3961b5"),
            ("method:get_allowed_roles", "5240da7b60c10c71"),
            ("method:mark_as_completed", "9144c7a6c852f248"),
            ("method:required_steps_done", "7d6fa0dfb7c383ba"),
        ] {
            assert_eq!(
                c.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
        let s = m
            .get("Onboarding Step")
            .expect("Onboarding Step di manifest");
        for (key, want) in [
            ("method:is_done", "5c0f616ca78985e5"),
            ("method:is_work_done", "8cea4f383deafa17"),
            ("method:is_onboarding_done", "30e5400d1beef0e6"),
            ("method:get_record_filters", "b1985993ff21801d"),
            ("module:get_step_details", "03ed5643e1e2151d"),
            ("module:can_import", "4977ad41f7f38934"),
        ] {
            assert_eq!(
                s.fingerprints.get(key).map(String::as_str),
                Some(want),
                "{key}"
            );
        }
    }
}
