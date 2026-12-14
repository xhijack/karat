//! Controller Custom DocPerm `Ported` (M5 S15, FR-DESK-9, M5-D12; ADR 0004 varian D+):
//! `frappe/core/doctype/custom_docperm/custom_docperm.py`.
//!
//! - `on_update` (37-38): `frappe.clear_cache(doctype=self.parent)` = [`karat_meta::cache::clear_doctype_cache`]
//!   (meta Redis, L1 semua proses lewat pesan invalidasi, `reset_metadata_version`; pengulangan sesudah commit dan
//!   rollback sudah diantre fungsi itu, M5-D11 a). `Meta.set_custom_permissions` membuat Custom DocPerm menggantikan
//!   DocPerm, jadi proses lain memakai aturan baru begitu meta-nya dibuang.
//! - `get_permission_log_options` (40-41): `{"for_doctype": "DocType", "for_document": self.parent}` (Permission
//!   Log semua field, `reference_type` Custom DocPerm, `reference` nama aturan; [`crate::perm_log`]).
//! - `update_custom_docperm(docperm, values)` (44-47): [`update_custom_docperm`].

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use crate::perm_log::PermLogOptions;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Custom DocPerm";

/// Event yang diklaim (manifest Custom DocPerm: `on_update`).
pub const EVENTS: &[Event] = &[Event::OnUpdate];

/// Controller Custom DocPerm.
pub struct CustomDocPermController;

/// Daftarkan Custom DocPerm `Ported` di registri bawaan.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(CustomDocPermController));
}

/// `self.parent` sebagai teks (`None` bila kosong atau bukan str).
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
                        "CustomDocPermController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `on_update`: `frappe.clear_cache(doctype=self.parent)`.
async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    match parent_of(st) {
        Some(parent) => {
            karat_meta::cache::clear_doctype_cache(ctx, &parent).await?;
            Ok(())
        }
        // `frappe.clear_cache(doctype=None)` dengan `user=None` = `frappe.clear_cache()` penuh. Custom DocPerm tanpa
        // `parent` hanya bisa dibuat lewat API langsung; tidak ditiru.
        // STUB S-DOC-12: Custom DocPerm tanpa parent (clear_cache penuh).
        None => Err(FrappeError::not_implemented(
            "Custom DocPerm.on_update tanpa parent (frappe.clear_cache penuh)",
        )),
    }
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
    fn terdaftar_sebagai_ported_on_update() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Pin sidik jari logika yang di-port (ADR 0004 varian D+ butir 2): badan upstream berubah saat naik tag ->
    /// uji gagal, periksa ulang modul ini.
    #[test]
    fn sidik_jari_upstream_dipin() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("Custom DocPerm di manifest");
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
