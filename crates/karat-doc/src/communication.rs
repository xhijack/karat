//! Communication (`frappe/core/doctype/communication/communication.py`): emails and other messages that appear in
//! the document timeline.
//!
//! `onload` is in `karat_email::queue_controller`, which passes the other events on to [`run`]. Sending the email
//! (`mixins.py`, `email.py`) is in `karat_email::composer`.

mod parent;
mod timeline;

pub use parent::load_parent;
pub use timeline::add_link;

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::validators::{parse_addr, split_emails, validate_email_address};
use crate::{DocState, comment, lifecycle, load, pyval};
use karat_core::limits::EMAIL_ADDRESSES;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub const DOCTYPE: &str = "Communication";
const LINKS: &str = "timeline_links";

/// All events of the open, save, and delete paths. Those not in [`run`] have no hook in the `Communication` class
/// or its `CommunicationEmailMixin` (the manifest does not scan base classes, so an unclaimed event counts as not
/// ported yet).
pub const EVENTS: &[Event] = &[
    Event::Onload,
    Event::BeforeInsert,
    Event::BeforeNaming,
    Event::Autoname,
    Event::BeforeValidate,
    Event::Validate,
    Event::BeforeSave,
    Event::AfterInsert,
    Event::OnUpdate,
    Event::BeforeChange,
    Event::OnChange,
    Event::OnTrash,
    Event::AfterDelete,
];

struct Communication;

/// Registration without `onload`; `karat-email` replaces it with a controller that marks the email as read.
pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(Communication));
}

impl DocController for Communication {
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
            run(ctx, st, ev).await?;
            Ok(None)
        })
    }
}

/// Run one event from [`EVENTS`].
pub async fn run(ctx: &mut Ctx, st: &mut DocState, ev: Event) -> FrappeResult<()> {
    match ev {
        Event::Validate => validate(ctx, st).await,
        Event::BeforeSave if !st.flags.skip_add_signature => add_signature(ctx, st).await,
        Event::AfterInsert => after_insert(ctx, st).await,
        Event::OnUpdate => on_update(ctx, st).await,
        Event::OnTrash => notify_change(ctx, st, "delete").await,
        Event::Onload => Err(FrappeError::not_implemented("Communication.onload")),
        _ => Ok(()),
    }
}

fn fv(st: &DocState, field: &str) -> Value {
    st.doc.get(field).cloned().unwrap_or(Value::Null)
}

fn text(st: &DocState, field: &str) -> String {
    st.doc.get(field).map(pyval::cstr).unwrap_or_default()
}

/// Names of the Communications of event `event` that are linked to `[link_doctype, link_name]`.
pub async fn of_event_link(
    ctx: &mut Ctx,
    event: &Value,
    link: &[Value; 2],
) -> FrappeResult<Vec<Value>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT c.`name` FROM `tabCommunication` c \
         WHERE c.`reference_doctype`='Event' AND c.`reference_name`=? AND EXISTS (\
         SELECT 1 FROM `tabCommunication Link` l WHERE l.`parent`=c.`name` AND l.`parenttype`='Communication' \
         AND l.`link_doctype`=? AND l.`link_name`=?) ORDER BY c.`creation` DESC",
        &[event.clone(), link[0].clone(), link[1].clone()],
    )
    .await?;
    let name = |mut r: karat_db::Row| r.shift_remove("name");
    Ok(rows.into_iter().filter_map(name).collect())
}

/// `frappe.get_doc("Communication", name)`.
pub async fn load(ctx: &mut Ctx, name: &Value) -> FrappeResult<DocState> {
    match load::get_doc_by(ctx, DOCTYPE, name, false).await? {
        Some(found) => Ok(DocState::from_loaded(found.doc, found.metas)),
        None => Err(load::not_found(ctx, DOCTYPE, &pyval::cstr(name))),
    }
}

/// `communication.save(ignore_permissions=True)` from other controllers.
pub async fn save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.flags.ignore_permissions = true;
    lifecycle::save(ctx, st).await
}

/// Sender and recipient addresses, per column that is set.
fn email_strings(st: &DocState) -> Vec<String> {
    let texts = ["sender", "recipients", "cc", "bcc"].map(|f| text(st, f));
    texts.into_iter().filter(|t| !t.is_empty()).collect()
}

fn is_email(st: &DocState) -> bool {
    text(st, "communication_medium") == "Email"
}

/// At most [`EMAIL_ADDRESSES`] addresses per email.
fn check_address_count(ctx: &mut Ctx, count: usize) -> FrappeResult<()> {
    if count <= EMAIL_ADDRESSES {
        return Ok(());
    }
    let message = format!("An email can have at most {EMAIL_ADDRESSES} addresses");
    Err(ctx.throw(ExcType::ValidationError, message))
}

/// An incoming email that is marked as read on the server when opened: the condition for `Communication.onload` to
/// commit in the middle of a request. `getdoc` uses it to check for D-4 first, like
/// [`error_log::onload_commits`](crate::error_log).
pub fn onload_commits(doc: &Document) -> bool {
    let is = |field: &str, want: &str| doc.get(field).map(pyval::cstr).as_deref() == Some(want);
    let uid = doc.get("uid").map(pyval::cstr).unwrap_or_default();
    is("communication_type", "Communication")
        && is("communication_medium", "Email")
        && is("sent_or_received", "Received")
        && !["", "0", "-1"].contains(&uid.as_str())
}

/// `Communication.validate()`.
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    parent::validate(ctx, st).await?;
    if !pyval::truthy(&fv(st, "user")) {
        st.doc.set("user", Value::from(ctx.user.as_str()));
    }
    if !pyval::truthy(&fv(st, "subject")) {
        let head: String = text(st, "content").chars().take(141).collect();
        st.doc.set("subject", karat_core::html::strip_html(&head));
    }
    if !pyval::truthy(&fv(st, "sent_or_received")) {
        st.doc.set("seen", Value::Int(1));
        st.doc.set("sent_or_received", Value::from("Sent"));
    }
    if !pyval::truthy(&fv(st, "send_after")) {
        st.doc.set("send_after", Value::Null);
    }
    if is_email(st) {
        let emails = ["recipients", "cc", "bcc"].map(|f| split_emails(&text(st, f)));
        check_address_count(ctx, emails.iter().map(Vec::len).sum())?;
        // `validate_email()`.
        if text(st, "communication_type") == "Communication" {
            for email in emails.iter().flatten() {
                validate_email_address(email)?;
            }
        }
        timeline::set_links(ctx, st).await?;
    }
    timeline::deduplicate(ctx, st).await?;
    set_standard_user_sender(ctx, st).await?;
    set_sender_full_name(ctx, st).await?;
    if st.is_new() {
        let linked = ["reference_doctype", "reference_name"]
            .iter()
            .all(|f| pyval::truthy(&fv(st, f)));
        let status = if linked { "Linked" } else { "Open" };
        st.doc.set("status", Value::from(status));
        if pyval::truthy(&fv(st, "send_after")) {
            st.doc.set("delivery_status", Value::from("Scheduled"));
        }
        mark_as_spam(ctx, st).await?;
    }
    Ok(())
}

/// First column of the result of `sql`, if set.
async fn value_of(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    let value = rows.first().and_then(|r| r.values().next());
    Ok(value.filter(|v| pyval::truthy(v)).map(pyval::cstr))
}

/// `set_standard_user_sender()`: Administrator becomes its email address, Guest has no sender.
async fn set_standard_user_sender(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let full_name = match text(st, "sender").as_str() {
        "Administrator" => {
            let sql = "SELECT `email`, `full_name` FROM `tabUser` WHERE `name`='Administrator'";
            let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
            let part = |f: &str| rows.first().and_then(|r| r.get(f)).cloned();
            st.doc.set("sender", part("email").unwrap_or(Value::Null));
            part("full_name").unwrap_or(Value::Null)
        }
        "Guest" => {
            st.doc.set("sender", Value::Null);
            Value::from("Guest")
        }
        _ => return Ok(()),
    };
    if !pyval::truthy(&fv(st, "sender_full_name")) {
        st.doc.set("sender_full_name", full_name);
    }
    Ok(())
}

/// `set_sender_full_name()`: the name in the address, User, Contact, then the address itself.
async fn set_sender_full_name(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let sender = text(st, "sender");
    if sender.is_empty() || pyval::truthy(&fv(st, "sender_full_name")) {
        return Ok(());
    }
    if text(st, "sent_or_received") == "Sent" {
        validate_email_address(&sender)?;
    }
    let (name, email) = parse_addr(&sender);
    st.doc.set("sender", email.as_str());
    let mut name = name.filter(|name| !name.is_empty() && *name != email);
    for sql in [
        "SELECT `full_name` FROM `tabUser` WHERE `name`=?",
        "SELECT `full_name` FROM `tabContact` WHERE `email_id`=? ORDER BY `creation` DESC LIMIT 1",
    ] {
        if name.is_none() {
            name = value_of(ctx, sql, &[Value::from(email.as_str())]).await?;
        }
    }
    st.doc.set("sender_full_name", name.unwrap_or(email));
    Ok(())
}

/// `mark_email_as_spam()`: an email received from an address in Email Rule.
async fn mark_as_spam(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if text(st, "communication_type") != "Communication"
        || !is_email(st)
        || text(st, "sent_or_received") != "Received"
    {
        return Ok(());
    }
    let sql = "SELECT `name` FROM `tabEmail Rule` WHERE `email_id`=? AND `is_spam`=1 LIMIT 1";
    if value_of(ctx, sql, &[fv(st, "sender")]).await?.is_some() {
        st.doc.set("email_status", Value::from("Spam"));
    }
    Ok(())
}

/// `Communication.after_insert()`.
async fn after_insert(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let (doctype, name) = (text(st, "reference_doctype"), fv(st, "reference_name"));
    if doctype.is_empty() || !pyval::truthy(&name) {
        return Ok(());
    }
    if doctype == DOCTYPE && text(st, "sent_or_received") == "Sent" {
        let sql = "UPDATE `tabCommunication` SET `status`='Replied', `modified`=?, `modified_by`=? \
                   WHERE `name`=?";
        let now = Value::from(crate::defaults::now_str(ctx)?);
        let params = [now, Value::from(ctx.user.as_str()), name];
        karat_db::execute(&mut ctx.db, sql, &params).await?;
    }
    notify_change(ctx, st, "add").await
}

/// `set_signature_in_email_content()`: Text Editor content plus the signature of the sender or the default email
/// account.
async fn add_signature(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let content = text(st, "content");
    if !content.contains("ql-editor read-mode") {
        return Ok(());
    }
    let first = |rows: Vec<karat_db::Row>| {
        let v = rows.first().and_then(|r| r.get("v")).cloned();
        v.filter(pyval::truthy).map(|v| pyval::cstr(&v))
    };
    let sql = "SELECT `email_signature` AS `v` FROM `tabUser` WHERE `name`=?";
    let own = first(karat_db::sql(&mut ctx.db, sql, &[fv(st, "sender")]).await?);
    let signature = match own {
        Some(own) => Some(own),
        None => {
            let sql = "SELECT `signature` AS `v` FROM `tabEmail Account` \
                       WHERE `default_outgoing`=1 AND `add_signature`=1 ORDER BY `creation` DESC LIMIT 1";
            first(karat_db::sql(&mut ctx.db, sql, &[]).await?)
        }
    };
    if let Some(signature) = signature
        && !content.contains(signature_body(&signature))
    {
        let content = format!("{content}</p><br><p class=\"signature\">{signature}");
        st.doc.set("content", Value::from(content));
    }
    Ok(())
}

/// Contents of `<div class="ql-editor read-mode">` of the signature, or its whole text when not written in the Text
/// Editor.
fn signature_body(signature: &str) -> &str {
    signature
        .split_once("<div class=\"ql-editor read-mode\">")
        .and_then(|(_, rest)| rest.rsplit_once("</div>"))
        .map(|(body, _)| body)
        .filter(|body| !body.is_empty())
        .unwrap_or(signature)
}

/// `Communication.on_update()`: the comment count in the list view, then the referenced document.
async fn on_update(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    comment::update_comment_in_doc(ctx, st).await?;
    parent::update(ctx, st).await
}

/// `notify_change(action)`: `docinfo_update` to the room of the referenced document after the commit. Without a
/// reference there is no broadcast (DEV-117).
pub async fn notify_change(ctx: &mut Ctx, st: &DocState, action: &str) -> FrappeResult<()> {
    let (doctype, name) = (text(st, "reference_doctype"), text(st, "reference_name"));
    if doctype.is_empty() || name.is_empty() {
        return Ok(());
    }
    let mut doc = crate::as_dict(&st.doc, &st.metas, crate::AsDict::default())?;
    // Upstream `db_insert` has already cleared `__islocal`.
    doc.shift_remove("__islocal");
    let msg = json!({"doc": doc, "key": "communications", "action": action});
    let msg = RealtimeMsg::new("docinfo_update", msg).doc(doctype, name);
    karat_http::bridge::publish_realtime(ctx, msg, PublishMode::AfterCommit).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::signature_body;

    #[test]
    fn signature_content() {
        let quill = "<div class=\"ql-editor read-mode\"><p>Salam</p></div>";
        assert_eq!(signature_body(quill), "<p>Salam</p>");
        assert_eq!(signature_body("Salam"), "Salam");
        assert_eq!(
            signature_body("<div class=\"ql-editor read-mode\"></div>"),
            "<div class=\"ql-editor read-mode\"></div>"
        );
    }
}
