//! Controller Comment sempit untuk insert internal feed `Deleted` (ADR 0004 varian D+ butir 1, docs/m3/handoff-keputusan.md
//! K6). Didaftarkan [`crate::controller::ControllerRegistry::builtin`] lewat `internal_with("Comment",
//! [InternalInsert], ..)`, jadi hanya jalur insert internal (`delete::insert_feed`, `model/delete_doc.py:insert_feed`
//! 595–614) yang menjangkaunya; simpan/hapus Comment dari klien tetap D-4 (status `Internal`).
//!
//! Event yang diklaim (`core/doctype/comment/comment.py`, sidik jari di-pin `tests/core_controllers.rs`):
//!
//! - `validate` (69–74) di-port penuh: `comment_email` = user sesi bila kosong; `content` = `sanitize_html(content,
//!   always_sanitize=True, disallowed_tags=["form", "input", "button"])` (nilai bukan string apa adanya).
//! - `after_insert` (59–67) dan `on_update` (76–89): no-op hanya bila dicek saat runtime bahwa badannya tidak
//!   melakukan apa pun, yaitu `comment_type` bukan `Comment` dan tidak ada di `key_map` `notify_change` (94–104;
//!   `update_comment_in_doc` keluar di `:230` untuk tipe selain `Comment`), dan `notify_mentions`
//!   (`desk/notifications.py:468`) tidak bertindak karena `reference_doctype`, `reference_name`, atau `content` kosong.
//!   Selain itu D-4 (STUB S-DOC-12).
//!
//! Event lain yang hook-nya tidak kosong di manifest (`on_trash`) tetap D-4 lewat dispatcher.

use crate::DocState;
use crate::controller::{DocController, Event};
use crate::pyval;
use karat_core::html::{COMMENT_DISALLOWED_TAGS, DisallowedTags, SanitizeOpts, sanitize_html_with};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// Kunci `key_map` di `Comment.notify_change` (`comment.py` 95–102): tipe yang mengirim realtime `docinfo_update`.
pub const NOTIFY_CHANGE_TYPES: [&str; 6] = [
    "Like",
    "Assigned",
    "Assignment Completed",
    "Comment",
    "Attachment",
    "Attachment Removed",
];

/// Controller sempit `Comment` (lihat dokumentasi modul).
#[derive(Debug, Default, Clone, Copy)]
pub struct CommentController;

/// Event yang diklaim [`CommentController`].
pub const EVENTS: &[Event] = &[Event::Validate, Event::AfterInsert, Event::OnUpdate];

/// Badan `after_insert`/`on_update` tidak melakukan apa pun untuk nilai ini: tipe di luar `key_map` (termasuk
/// `Comment`, satu-satunya tipe yang ditulis `update_comment_in_doc`), dan `notify_mentions` keluar dini karena salah
/// satu dari `reference_doctype`, `reference_name`, `content` falsy.
pub fn post_insert_is_noop(
    comment_type: &Value,
    reference_doctype: &Value,
    reference_name: &Value,
    content: &Value,
) -> bool {
    let typ = pyval::cstr(comment_type);
    let notifies = NOTIFY_CHANGE_TYPES.contains(&typ.as_str());
    let mentions =
        pyval::truthy(reference_doctype) && pyval::truthy(reference_name) && pyval::truthy(content);
    !notifies && !mentions
}

/// `Comment.validate()`.
fn validate(ctx: &Ctx, st: &mut DocState) -> FrappeResult<()> {
    if !st.doc.get("comment_email").is_some_and(pyval::truthy) {
        st.doc.set("comment_email", Value::from(ctx.user.as_str()));
    }
    // `sanitize_html` mengembalikan nilai bukan string apa adanya.
    if let Some(Value::Str(content)) = st.doc.get("content") {
        let clean = sanitize_html_with(
            content,
            SanitizeOpts {
                always_sanitize: true,
                disallowed_tags: Some(DisallowedTags::Tags(COMMENT_DISALLOWED_TAGS)),
            },
        )?;
        st.doc.set("content", Value::Str(clean));
    }
    Ok(())
}

/// `after_insert`/`on_update`: no-op yang dicek saat runtime, selain itu D-4.
fn post_insert(st: &DocState, ev: Event) -> FrappeResult<()> {
    let get = |f: &str| st.doc.get(f).cloned().unwrap_or(Value::Null);
    if post_insert_is_noop(
        &get("comment_type"),
        &get("reference_doctype"),
        &get("reference_name"),
        &get("content"),
    ) {
        return Ok(());
    }
    // STUB S-DOC-12: Comment `after_insert`/`on_update` yang bertindak (notify_change, update_comment_in_doc,
    // notify_mentions) belum di-port (controller Comment penuh M5).
    Err(FrappeError::not_implemented(format!(
        "controller Comment.{} untuk comment_type {}",
        ev.as_str(),
        pyval::cstr(&get("comment_type"))
    )))
}

impl DocController for CommentController {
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
                Event::Validate => validate(ctx, st)?,
                Event::AfterInsert | Event::OnUpdate => post_insert(st, ev)?,
                other => {
                    return Err(FrappeError::internal(format!(
                        "CommentController tidak mengklaim {}",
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

    fn s(v: &str) -> Value {
        Value::from(v)
    }

    #[test]
    fn noop_hanya_untuk_tipe_di_luar_key_map_tanpa_mention() {
        let n = Value::Null;
        // Feed `Deleted` (`insert_feed`): reference_name dan content NULL.
        assert!(post_insert_is_noop(&s("Deleted"), &s("KT Simple"), &n, &n));
        assert!(post_insert_is_noop(&s("Info"), &n, &n, &s("<p>x</p>")));
        // `Comment` (update_comment_in_doc, notify_change) dan tipe key_map lain: D-4.
        for t in NOTIFY_CHANGE_TYPES {
            assert!(!post_insert_is_noop(&s(t), &n, &n, &n), "{t}");
        }
        // notify_mentions bertindak (extract_mentions tidak di-port): D-4.
        assert!(!post_insert_is_noop(
            &s("Info"),
            &s("KT Simple"),
            &s("x1"),
            &s("halo")
        ));
        assert!(post_insert_is_noop(
            &s("Info"),
            &s("KT Simple"),
            &s("x1"),
            &s("")
        ));
        // comment_type kosong/None: bukan key_map.
        assert!(post_insert_is_noop(&n, &n, &n, &n));
    }

    #[test]
    fn klaim_event() {
        let c = CommentController;
        assert_eq!(
            c.events(),
            &[Event::Validate, Event::AfterInsert, Event::OnUpdate]
        );
    }
}
