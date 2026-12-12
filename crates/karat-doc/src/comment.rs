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
//! - Tipe `Attachment`/`Attachment Removed` (M4-D18, S10; dibuat `File.add_comment_in_reference_doc` lewat
//!   [`add_attachment_comment`]): `notify_mentions` tidak bertindak bila isi tanpa penanda `mention`, lalu
//!   `notify_change("add")` di `after_insert` dan `notify_change("update")` di `on_update` (`is_new()` selalu False
//!   setelah `db_insert`) menerbitkan `docinfo_update` setelah commit.
//!   Selain itu D-4 (STUB S-DOC-12).
//!
//! Event lain yang hook-nya tidak kosong di manifest (`on_trash`) tetap D-4 lewat dispatcher.

use crate::DocState;
use crate::controller::{DocController, Event, Use};
use crate::pyval;
use indexmap::IndexMap;
use karat_core::html::{COMMENT_DISALLOWED_TAGS, DisallowedTags, SanitizeOpts, sanitize_html_with};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};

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

/// Tipe Comment lampiran yang dibuat controller File.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentComment {
    Attachment,
    AttachmentRemoved,
}

impl AttachmentComment {
    pub fn as_str(self) -> &'static str {
        match self {
            AttachmentComment::Attachment => "Attachment",
            AttachmentComment::AttachmentRemoved => "Attachment Removed",
        }
    }
}

/// `file.py:File.add_comment_in_reference_doc(comment_type, text)` (1034-1040) -> `Document.add_comment`
/// (`model/document.py` 2066-2087): dokumen yang tidak ada ditelan (`frappe.clear_messages()`); `reference_doctype`/
/// `reference_name` diambil dari dokumen yang dimuat.
pub async fn add_attachment_comment(
    ctx: &mut Ctx,
    attached_to_doctype: &str,
    attached_to_name: &str,
    kind: AttachmentComment,
    text: &str,
) -> FrappeResult<()> {
    let loaded = match crate::load::get_doc(ctx, attached_to_doctype, attached_to_name, false).await
    {
        Ok(Some(l)) => l,
        Ok(None) => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) if e.exc == ExcType::DoesNotExistError => {
            ctx.clear_messages();
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from(kind.as_str()));
    values.insert("comment_email".to_owned(), Value::from(ctx.user.as_str()));
    values.insert("comment_by".to_owned(), Value::Null);
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(loaded.doc.doctype.as_str()),
    );
    values.insert(
        "reference_name".to_owned(),
        loaded.doc.get("name").cloned().unwrap_or(Value::Null),
    );
    let content = if text.is_empty() { kind.as_str() } else { text };
    values.insert("content".to_owned(), Value::from(content));
    let mut st = DocState::from_values(ctx, "Comment", values).await?;
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    crate::lifecycle::insert(ctx, &mut st).await
}

/// Comment lampiran yang `after_insert`/`on_update`-nya di-port: `notify_mentions` tidak bertindak (tanpa penanda
/// `mention` di isi; `extract_mentions` mencari `span.mention`).
fn is_attachment_notify(st: &DocState) -> bool {
    let typ = st
        .doc
        .get("comment_type")
        .map(pyval::cstr)
        .unwrap_or_default();
    let content = st.doc.get("content").map(pyval::cstr).unwrap_or_default();
    matches!(typ.as_str(), "Attachment" | "Attachment Removed") && !content.contains("mention")
}

/// `Comment.notify_change(action)` (91-113) untuk tipe lampiran: `docinfo_update` `{"doc": as_dict(), "key":
/// "attachment_logs", "action": action}` ke room dokumen rujukan, `after_commit=True`.
async fn notify_change(ctx: &mut Ctx, st: &DocState, action: &str) -> FrappeResult<()> {
    let mut doc = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    // `__islocal` sudah False setelah `db_insert` (`as_dict` hanya menyalin properti privat yang truthy).
    doc.shift_remove("__islocal");
    let msg = RealtimeMsg::new(
        "docinfo_update",
        json!({"doc": doc, "key": "attachment_logs", "action": action}),
    )
    .doc(
        st.doc
            .get("reference_doctype")
            .map(pyval::cstr)
            .unwrap_or_default(),
        st.doc
            .get("reference_name")
            .map(pyval::cstr)
            .unwrap_or_default(),
    );
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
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
                Event::AfterInsert if is_attachment_notify(st) => {
                    notify_change(ctx, st, "add").await?;
                }
                Event::OnUpdate if is_attachment_notify(st) => {
                    notify_change(ctx, st, "update").await?;
                }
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
