//! Controller DocShare `Ported` (M5 S14, C1 pemilik tunggal, M5-D13; `frappe/core/doctype/docshare/docshare.py`).
//!
//! - `validate` (34-39): `validate_user` (`everyone` -> `user = None`; tanpa user `MandatoryError: User is mandatory
//!   for Share`), `check_share_permission` (flag `ignore_share_permission`; `You need to have "Share" permission`),
//!   `check_is_submittable` (`submit` pada DocType tidak submittable -> `ValidationError`),
//!   `cascade_permissions_downwards` (`share`/`write`/`submit` -> `read=1`; `submit` -> `write=1`), lalu
//!   `get_doc().run_method("validate_share", self)` ([`run_validate_share`]).
//! - `after_insert` (72-81): Comment `Shared` `"{fullname(owner)} shared this document with {fullname(user)}"` atau
//!   `"... with everyone"`; teks memakai `owner` DocShare, bukan user sesi (T-2).
//! - `on_trash` (83-93): cek izin share (kecuali flag), Comment `Unshared` `"{fullname(owner)} un-shared this document
//!   with {fullname(user)}"`; `get_fullname(None)` = user sesi untuk share `everyone` (T-1).
//!
//! `no_feed_on_delete = True` (manifest `class_attrs`): tanpa Comment feed `Deleted`, Deleted Document tetap dibuat.
//! Tanpa realtime (`Shared`/`Unshared` di luar `key_map` Comment, DocShare `read_only` sehingga tanpa `list_update`).

use crate::DocState;
use crate::controller::{ControllerRegistry, DocController, Event, Use};
use crate::pyval;
use crate::share::{fullname, ignore_share_permission};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_perm::check::{HasPerm, has_permission};
use serde_json::Value as Json;
use std::sync::Arc;

/// Nama DocType.
pub const DOCTYPE: &str = "DocShare";

/// Event yang diklaim (manifest: `after_insert`, `on_trash`, `validate`).
pub const EVENTS: &[Event] = &[Event::Validate, Event::AfterInsert, Event::OnTrash];

/// Controller DocShare.
#[derive(Debug, Default, Clone, Copy)]
pub struct DocShareController;

/// Registrasi status `Ported` (dipanggil [`crate::collab::register`]).
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(DocShareController));
}

fn get(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

fn truthy(st: &DocState, field: &str) -> bool {
    st.doc.get(field).is_some_and(pyval::truthy)
}

/// Teks field (`None` untuk nilai kosong/None).
fn text(st: &DocState, field: &str) -> Option<String> {
    match st.doc.get(field) {
        None | Some(Value::Null) => None,
        Some(v) => Some(pyval::cstr(v)),
    }
}

/// `self.get_doc()` = `frappe.get_lazy_doc(self.share_doctype, self.share_name)`: dokumen yang tidak ada ->
/// `DoesNotExistError` (`<DocType> <name> not found`).
async fn shared_doc(ctx: &mut Ctx, st: &DocState) -> FrappeResult<karat_core::Document> {
    let dt = pyval::cstr(&get(st, "share_doctype"));
    let name = get(st, "share_name");
    match crate::load::get_doc_by(ctx, &dt, &name, false).await? {
        Some(l) => Ok(l.doc),
        None => Err(crate::load::not_found(ctx, &dt, &pyval::cstr(&name))),
    }
}

/// `DocShare.check_share_permission()` (58-62).
async fn check_share_permission(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if ignore_share_permission(ctx) {
        return Ok(());
    }
    let doc = shared_doc(ctx, st).await?;
    let dt = pyval::cstr(&get(st, "share_doctype"));
    if !has_permission(ctx, HasPerm::new(&dt, "share").doc(&doc).quiet()).await? {
        return Err(ctx.throw(
            ExcType::PermissionError,
            "You need to have \"Share\" permission",
        ));
    }
    Ok(())
}

/// `get_doc().run_method("validate_share", self)` (39): `getattr(doc, "validate_share", None)` hanya ada di kelas
/// `FlowSession` (`flow/doctype/flow_session/flow_session.py:validate_share`; manifest `method:validate_share`), yang
/// berstatus `Unported` (Flow: `Permanen (SPEC.md:73)`), jadi pagar status menjawab D-4 lewat
/// [`crate::guard::check_status`]. `Document.hook` (`doc_events[...]["validate_share"]`) kosong untuk app frappe dan
/// karat_fixtures (uji `tanpa_doc_events_validate_share`); `run_notifications("validate_share")` bisa cocok dengan
/// Notification ber-event `Method` sehingga Notification aktif untuk DocType itu dijawab D-4 seperti
/// `ops.rs:run_method_on`.
async fn run_validate_share(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let dt = pyval::cstr(&get(st, "share_doctype"));
    let manifest = crate::controller::core_manifest()?;
    if manifest.get(&dt).is_some_and(|c| {
        c.fingerprints.contains_key("method:validate_share")
            || c.fingerprints.contains_key("hook:validate_share")
    }) {
        let meta = karat_meta::get_meta(ctx, &dt).await?;
        crate::guard::check_status(&meta, Use::Save)?;
    }
    let config = crate::guard::active_config(ctx, &dt).await?;
    if config.has(crate::guard::Source::Notification) {
        return Err(crate::guard::config_not_implemented(
            &dt,
            crate::guard::Source::Notification,
        ));
    }
    Ok(())
}

/// `DocShare.validate()`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // validate_user
    if truthy(st, "everyone") {
        st.doc.set("user", Value::Null);
    } else if !truthy(st, "user") {
        return Err(ctx.throw(ExcType::MandatoryError, "User is mandatory for Share"));
    }
    check_share_permission(ctx, st).await?;
    // check_is_submittable
    if truthy(st, "submit") {
        let dt = pyval::cstr(&get(st, "share_doctype"));
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `is_submittable` FROM `tabDocType` WHERE `name` = ?",
            &[Value::from(dt.as_str())],
        )
        .await?;
        let submittable = rows
            .first()
            .and_then(|r| r.get("is_submittable"))
            .map_or(0, crate::num::cint);
        if submittable == 0 {
            let name = pyval::cstr(&get(st, "share_name"));
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "Cannot share <strong>{name}</strong> with submit permission as the doctype <strong>{dt}</strong> is not submittable"
                ),
            ));
        }
    }
    // cascade_permissions_downwards
    if truthy(st, "share") || truthy(st, "write") || truthy(st, "submit") {
        st.doc.set("read", Value::Int(1));
    }
    if truthy(st, "submit") {
        st.doc.set("write", Value::Int(1));
    }
    run_validate_share(ctx, st).await
}

/// `DocShare.after_insert()`.
async fn after_insert(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let doc = shared_doc(ctx, st).await?;
    let owner = fullname(ctx, text(st, "owner").as_deref()).await?;
    let text_ = if truthy(st, "everyone") {
        format!("{owner} shared this document with everyone")
    } else {
        let user = fullname(ctx, text(st, "user").as_deref()).await?;
        format!("{owner} shared this document with {user}")
    };
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    crate::comment::add_comment(ctx, &doc.doctype, &name, "Shared", Some(&text_), None, None)
        .await?;
    Ok(())
}

/// `DocShare.on_trash()`.
async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    check_share_permission(ctx, st).await?;
    let doc = shared_doc(ctx, st).await?;
    let owner = fullname(ctx, text(st, "owner").as_deref()).await?;
    // `get_fullname(self.user)`: user None (share `everyone`) -> user sesi (T-1).
    let user = fullname(ctx, text(st, "user").as_deref()).await?;
    let text_ = format!("{owner} un-shared this document with {user}");
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    crate::comment::add_comment(
        ctx,
        &doc.doctype,
        &name,
        "Unshared",
        Some(&text_),
        None,
        None,
    )
    .await?;
    Ok(())
}

impl DocController for DocShareController {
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
                Event::AfterInsert => after_insert(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "DocShareController tidak mengklaim {}",
                        other.as_str()
                    )));
                }
            }
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klaim_event() {
        assert_eq!(
            DocShareController.events(),
            &[Event::Validate, Event::AfterInsert, Event::OnTrash]
        );
    }

    /// `run_validate_share` mengandalkan `doc_events` frappe dan karat_fixtures tanpa `validate_share`.
    #[test]
    fn tanpa_doc_events_validate_share() {
        let hooks = karat_sdk::hooks::get_hooks(&karat_sdk::hooks::KNOWN_APPS)
            .unwrap_or_else(|e| panic!("{e}"));
        if let Some(Json::Object(events)) =
            hooks.dict("doc_events").map(|d| Json::Object(d.clone()))
        {
            for (dt, methods) in events {
                assert!(
                    methods.get("validate_share").is_none(),
                    "doc_events {dt}.validate_share"
                );
            }
        }
    }
}
