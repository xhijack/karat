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
//! - M5 S14 (M5-D13, K-M5-7): `notify_change` dengan `key_map` penuh (`Like` -> `like_logs`, `Assigned`/`Assignment
//!   Completed` -> `assignment_logs`, `Attachment`/`Attachment Removed` -> `attachment_logs`; `Comment` -> `comments`
//!   tetap D-4 sampai `update_comment_in_doc` di-port S19) untuk semua tipe yang isinya tidak mungkin memuat mention
//!   ([`may_mention`]); `docinfo_update` membawa isi Comment ke room dokumen tanpa cek ulang keanggotaan, seperti
//!   upstream (K-M5-7, perluasan risiko K-GATE2-8). Tipe di luar `key_map` (`Shared`, `Unshared`, `Info`, ...) tanpa
//!   mention: no-op. [`add_comment`] generik = `Document.add_comment(comment_type, text, comment_email, comment_by)`
//!   (`model/document.py` 2065-2087), dipakai ToDo (`add_assign_comment`), DocShare (`Shared`/`Unshared`), dan
//!   lampiran.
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

/// `key_map.get(self.comment_type)` (`comment.py:notify_change` 95-102).
pub fn notify_change_key(comment_type: &str) -> Option<&'static str> {
    Some(match comment_type {
        "Like" => "like_logs",
        "Assigned" | "Assignment Completed" => "assignment_logs",
        "Comment" => "comments",
        "Attachment" | "Attachment Removed" => "attachment_logs",
        _ => return None,
    })
}

/// Isi yang mungkin memuat mention untuk `desk/notifications.py:extract_mentions` (BeautifulSoup `html.parser`,
/// `find_all(class_="mention")`): sesudah entitas HTML diurai, teks memuat `class` dan `mention` (tak peka huruf).
/// Penyaring konservatif: isi tanpa keduanya pasti tanpa elemen ber-kelas `mention`, jadi `notify_mentions` tidak
/// bertindak; selebihnya D-4 sampai mention di-port (S19).
pub fn may_mention(content: &str) -> bool {
    let text = karat_core::html::unescape_html(content).to_lowercase();
    text.contains("class") && text.contains("mention")
}

/// Controller sempit `Comment` (lihat dokumentasi modul).
#[derive(Debug, Default, Clone, Copy)]
pub struct CommentController;

/// Event yang diklaim [`CommentController`].
pub const EVENTS: &[Event] = &[Event::Validate, Event::AfterInsert, Event::OnUpdate];

/// Badan `after_insert`/`on_update` tidak melakukan apa pun untuk nilai ini: tipe di luar `key_map` (termasuk
/// `Comment`, satu-satunya tipe yang ditulis `update_comment_in_doc`), dan `notify_mentions` tidak bertindak karena
/// salah satu dari `reference_doctype`, `reference_name`, `content` falsy atau isinya tanpa mention
/// ([`may_mention`]).
pub fn post_insert_is_noop(
    comment_type: &Value,
    reference_doctype: &Value,
    reference_name: &Value,
    content: &Value,
) -> bool {
    let typ = pyval::cstr(comment_type);
    let notifies = NOTIFY_CHANGE_TYPES.contains(&typ.as_str());
    !notifies && !mentions_possible(reference_doctype, reference_name, content)
}

/// `notify_mentions` bisa bertindak: rujukan dan isi truthy dan isi [`may_mention`] (nilai bukan string: dianggap
/// mungkin).
fn mentions_possible(reference_doctype: &Value, reference_name: &Value, content: &Value) -> bool {
    pyval::truthy(reference_doctype)
        && pyval::truthy(reference_name)
        && pyval::truthy(content)
        && match content {
            Value::Str(c) => may_mention(c),
            _ => true,
        }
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
    let name = loaded.doc.get("name").cloned().unwrap_or(Value::Null);
    let text = (!text.is_empty()).then_some(text);
    add_comment(
        ctx,
        &loaded.doc.doctype,
        &name,
        kind.as_str(),
        text,
        None,
        None,
    )
    .await?;
    Ok(())
}

/// `Document.add_comment(comment_type="Comment", text=None, comment_email=None, comment_by=None)`
/// (`model/document.py` 2065-2087) untuk dokumen `reference_doctype`/`reference_name` yang sudah dimuat pemanggil:
/// `frappe.get_doc({"doctype": "Comment", "comment_type", "comment_email": comment_email or frappe.session.user,
/// "comment_by", "reference_doctype", "reference_name", "content": text or comment_type}).insert(
/// ignore_permissions=True)`. Insert lewat jalur internal Comment (`Use::InternalInsert`, controller sempit).
pub async fn add_comment(
    ctx: &mut Ctx,
    reference_doctype: &str,
    reference_name: &Value,
    comment_type: &str,
    text: Option<&str>,
    comment_email: Option<&str>,
    comment_by: Option<&str>,
) -> FrappeResult<DocState> {
    let mut values = IndexMap::new();
    values.insert("comment_type".to_owned(), Value::from(comment_type));
    let email = comment_email
        .filter(|e| !e.is_empty())
        .map_or_else(|| ctx.user.clone(), str::to_owned);
    values.insert("comment_email".to_owned(), Value::from(email.as_str()));
    values.insert(
        "comment_by".to_owned(),
        comment_by.map_or(Value::Null, Value::from),
    );
    values.insert(
        "reference_doctype".to_owned(),
        Value::from(reference_doctype),
    );
    values.insert("reference_name".to_owned(), reference_name.clone());
    let content = text.filter(|t| !t.is_empty()).unwrap_or(comment_type);
    values.insert("content".to_owned(), Value::from(content));
    let mut st = DocState::from_values(ctx, "Comment", values).await?;
    st.flags.ignore_permissions = true;
    st.flags.internal_use = Some(Use::InternalInsert);
    crate::lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// Comment yang `after_insert`/`on_update`-nya di-port (M4 S10 lampiran, M5 S14 `key_map` penuh): tipe di
/// `key_map` selain `Comment` (yang juga menulis `_comments` lewat `update_comment_in_doc`, S19) dan `notify_mentions`
/// tidak bertindak ([`mentions_possible`]).
fn is_ported_notify(st: &DocState) -> bool {
    let get = |f: &str| st.doc.get(f).cloned().unwrap_or(Value::Null);
    let typ = pyval::cstr(&get("comment_type"));
    notify_change_key(&typ).is_some_and(|k| k != "comments")
        && !mentions_possible(
            &get("reference_doctype"),
            &get("reference_name"),
            &get("content"),
        )
}

/// `Comment.notify_change(action)` (94-113): `docinfo_update` `{"doc": as_dict(), "key": key_map[comment_type],
/// "action": action}` ke room dokumen rujukan, `after_commit=True`; tipe di luar `key_map` tidak menerbitkan apa pun.
async fn notify_change(ctx: &mut Ctx, st: &DocState, action: &str) -> FrappeResult<()> {
    let typ = st
        .doc
        .get("comment_type")
        .map(pyval::cstr)
        .unwrap_or_default();
    let Some(key) = notify_change_key(&typ) else {
        return Ok(());
    };
    let mut doc = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    // `__islocal` sudah False setelah `db_insert` (`as_dict` hanya menyalin properti privat yang truthy).
    doc.shift_remove("__islocal");
    let msg = RealtimeMsg::new(
        "docinfo_update",
        json!({"doc": doc, "key": key, "action": action}),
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
                Event::AfterInsert if is_ported_notify(st) => {
                    notify_change(ctx, st, "add").await?;
                }
                Event::OnUpdate if is_ported_notify(st) => {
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
        // notify_mentions mungkin bertindak (extract_mentions tidak di-port): D-4.
        assert!(!post_insert_is_noop(
            &s("Info"),
            &s("KT Simple"),
            &s("x1"),
            &s("<span class=\"mention\" data-id=\"a@b.c\">@a</span>")
        ));
        // Isi tanpa kelas mention: notify_mentions tidak bertindak (M5 S14).
        assert!(post_insert_is_noop(
            &s("Shared"),
            &s("KT Simple"),
            &s("x1"),
            &s("Administrator shared this document with everyone")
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
    fn mention_konservatif() {
        assert!(may_mention("<span class=\"mention\">x</span>"));
        assert!(may_mention("<span CLASS='x MENTION'>x</span>"));
        // Entitas diurai sebelum diperiksa.
        assert!(may_mention("<span class=\"&#109;ention\">x</span>"));
        assert!(!may_mention("tolong mention ini"));
        assert!(!may_mention(
            "<div class=\"ql-editor read-mode\"><p>tugas</p></div>"
        ));
        assert_eq!(notify_change_key("Assigned"), Some("assignment_logs"));
        assert_eq!(
            notify_change_key("Assignment Completed"),
            Some("assignment_logs")
        );
        assert_eq!(notify_change_key("Like"), Some("like_logs"));
        assert_eq!(notify_change_key("Shared"), None);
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
