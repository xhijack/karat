//! Note controller (`frappe/desk/doctype/note/note.py`). Its permissions are in `karat_perm::hooks::misc`,
//! `before_print` in `karat_desk::print`, the list of unseen notes in `karat_auth::hooks` (at login) and the Desk boot.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::validate::{PyDatetime, get_datetime_env};
use crate::{DocState, cache_keys, child, pyval};
use karat_core::dateutil::ParseEnv;
use karat_core::html::{SanitizeOpts, sanitize_html_with};
use karat_core::{BoxFuture, Ctx, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Note";
const SEEN_BY: &str = "seen_by";

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(NoteController));
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoteController;

impl DocController for NoteController {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        _ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            validate(ctx, st)?;
            Ok(None)
        })
    }

    /// `Note.clear_cache()`: the note list of all users is dropped, and filled again by
    /// `karat_auth::hooks::unseen_notes`.
    fn clear_cache<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            // `get_keys` returns full keys (`<db>|key`), `cache_keys` takes keys without that prefix.
            let keys = ctx.site.cache.get_keys(karat_auth::hooks::UNSEEN_NOTES_KEY);
            let keys = keys.await?;
            let keys: Vec<&str> = keys
                .iter()
                .filter_map(|k| k.split_once('|'))
                .map(|(_, k)| k)
                .collect();
            if !keys.is_empty() {
                cache_keys::delete(ctx, &keys).await?;
            }
            Ok(())
        })
    }
}

/// `Note.validate()`.
fn validate(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    let on = |st: &DocState, f: &str| st.doc.get(f).is_some_and(pyval::truthy);
    if on(st, "notify_on_login") && !on(st, "expire_notification_on") {
        let env = ParseEnv::from_clock(ctx.clock.as_ref());
        let creation = st.doc.get("creation").cloned().unwrap_or(Value::Null);
        let expire = match get_datetime_env(&creation, &env)? {
            Some(PyDatetime::Naive(t) | PyDatetime::Aware(t, _)) => t,
            None => ctx.now()?,
        }
        .checked_add(time::Duration::days(7));
        st.doc.set(
            "expire_notification_on",
            expire.map_or(Value::Null, Value::Datetime),
        );
    }
    if !on(st, "public") && on(st, "notify_on_login") {
        st.doc.set("notify_on_login", Value::Int(0));
    }
    let content = match st.doc.get("content") {
        Some(v) if pyval::truthy(v) => pyval::cstr(v),
        _ => "<span></span>".to_owned(),
    };
    let opts = SanitizeOpts {
        always_sanitize: true,
        disallowed_tags: None,
    };
    st.doc
        .set("content", Value::from(sanitize_html_with(&content, opts)?));
    Ok(())
}

/// `mark_seen_by(user)`: `false` when the user is already recorded.
pub fn mark_seen_by(st: &mut DocState, user: &str) -> FrappeResult<bool> {
    let seen = st.doc.children.get(SEEN_BY).into_iter().flatten();
    if seen
        .filter_map(|r| r.get("user"))
        .any(|u| pyval::cstr(u) == user)
    {
        return Ok(false);
    }
    let row = Value::Json(json!({"user": user}));
    child::append(&mut st.doc, &st.metas, SEEN_BY, row)?;
    Ok(true)
}
