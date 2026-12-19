//! Controller User Group `Ported` (G3C-3, K-M5-50; ADR 0004 varian D+): `frappe/core/doctype/user_group/user_group.py`
//! (kelas `UserGroup`, v16.63.1). Manifest: hook kelas hanya `after_insert` dan `on_trash`, keduanya
//! `frappe.cache.delete_key("user_groups")` (24/27), yaitu cache `get_user_groups` milik
//! `desk/search.py:get_names_for_mentions` (`karat-desk` `search/mentions.rs`). Simpan biasa (`on_update` tidak ada)
//! tidak membuang cache, sama dengan upstream.
//!
//! Pembuangan dijalankan di titik upstream dan diulang sesudah commit dan sesudah rollback (M5-D11 a): pembaca proses
//! lain yang mengisi ulang dari data ter-commit lama di antara pembuangan pertama dan commit tidak meninggalkan nilai
//! basi tanpa TTL.

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event};
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use serde_json::Value as Json;
use std::sync::Arc;

/// Nama DocType.
pub const DOCTYPE: &str = "User Group";

/// Kunci `frappe.cache` daftar User Group mention (`desk/search.py:571`).
pub const USER_GROUPS_KEY: &str = "user_groups";

/// Event yang diklaim (manifest User Group: `after_insert`, `on_trash`).
pub const EVENTS: &[Event] = &[Event::AfterInsert, Event::OnTrash];

/// Kelas `UserGroup`.
#[derive(Debug, Default)]
pub struct UserGroupController;

/// Daftarkan User Group `Ported` di registri bawaan.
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
                        "UserGroupController tidak mengklaim {}",
                        ev.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

/// `frappe.cache.delete_key(key)` untuk kunci site, diulang sesudah commit dan sesudah rollback (M5-D11 a). Redis
/// tidak terjangkau: galat diteruskan seperti pembuangan cache controller lain (`user/update.rs`).
pub async fn delete_cache_key(ctx: &mut Ctx, key: &str) -> FrappeResult<()> {
    ctx.site
        .cache
        .delete(&[key])
        .await
        .map_err(FrappeError::from)?;
    let inv = Invalidate::Keys(vec![key.to_owned()]);
    ctx.db.after_commit(AfterCommit::Invalidate(inv.clone()));
    ctx.db.after_rollback(AfterRollback::Invalidate(inv));
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn terdaftar_ported() {
        let mut reg = ControllerRegistry::default();
        register(&mut reg);
        assert_eq!(reg.ported_events(), vec![(DOCTYPE, EVENTS)]);
    }

    /// Pin sidik jari logika yang di-port (ADR 0004 varian D+ butir 2): badan upstream berubah saat naik tag ->
    /// uji gagal, periksa ulang modul ini.
    #[test]
    fn sidik_jari_upstream_dipin() {
        let m = crate::controller::core_manifest().expect("manifest");
        let c = m.get(DOCTYPE).expect("User Group di manifest");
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
