//! Controllers of Email Queue, Email Unsubscribe, and Email Template, the `onload` of Communication, and the email
//! content from an Email Template.

use crate::builder::Recipients;
use karat_core::email::SendMail;
use karat_core::render::syntax::{self, SyntaxError};
use karat_core::{AppFiles, BoxFuture, Ctx, ExcType, FrappeResult, Value};
use karat_desk::print::{render_failed, render_texts};
use karat_doc::DocState;
use karat_doc::controller::{ControllerRegistry, DocController, Event};
use karat_doc::pyval::{cstr, truthy};
use karat_http::ServerPaths;
use serde_json::{Map, Value as Json};
use std::sync::Arc;

const UNSUBSCRIBE: &str = "Email Unsubscribe";
const TEMPLATE: &str = "Email Template";
/// The class is empty upstream (`pass`).
const FLAG_QUEUE: &str = "Email Flag Queue";

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(crate::queue_send::DOCTYPE, Arc::new(EmailQueue));
    reg.port(UNSUBSCRIBE, Arc::new(EmailUnsubscribe));
    reg.port(TEMPLATE, Arc::new(EmailTemplate));
    reg.port(karat_doc::communication::DOCTYPE, Arc::new(Communication));
    reg.plain(FLAG_QUEUE).plain("Email Rule");
}

type Run<'a> = BoxFuture<'a, FrappeResult<Option<Json>>>;

struct EmailQueue;

impl DocController for EmailQueue {
    fn events(&self) -> &'static [Event] {
        &[Event::Onload, Event::OnTrash]
    }

    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Run<'a> {
        Box::pin(async move {
            if ev == Event::Onload {
                let mut onload = match st.doc.get("__onload") {
                    Some(Value::Json(Json::Object(m))) => m.clone(),
                    _ => Map::new(),
                };
                let muted = crate::queue_send::are_emails_muted(ctx);
                onload.insert("mute_emails".into(), muted.into());
                st.doc.set("__onload", Value::Json(onload.into()));
            } else if ctx.user != "Administrator" {
                let msg = "Only Administrator can delete Email Queue";
                return Err(ctx.throw(ExcType::ValidationError, msg));
            }
            Ok(None)
        })
    }
}

/// [`karat_doc::communication`] plus `onload`, which commits.
struct Communication;

impl DocController for Communication {
    fn events(&self) -> &'static [Event] {
        karat_doc::communication::EVENTS
    }

    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Run<'a> {
        Box::pin(async move {
            if ev == Event::Onload {
                mark_as_read(ctx, st).await?;
            } else {
                karat_doc::communication::run(ctx, st, ev).await?;
            }
            Ok(None)
        })
    }
}

/// `Communication.onload()`: a received email that is opened is queued to be marked as read on the IMAP server.
async fn mark_as_read(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if !karat_doc::communication::onload_commits(&st.doc) {
        return Ok(());
    }
    let (name, uid) = (text(st, "name"), text(st, "uid"));
    let sql = "SELECT `name` FROM `tabEmail Flag Queue` WHERE `communication` = ? AND `is_completed` = 0 LIMIT 1";
    let pending = karat_db::sql(&mut ctx.db, sql, &[Value::from(name.as_str())]).await?;
    if !pending.is_empty() {
        return Ok(());
    }
    let mut flag = DocState::new_doc(ctx, FLAG_QUEUE).await?;
    flag.doc.set("action", "Read");
    flag.doc.set("communication", name);
    flag.doc.set("uid", uid);
    let account = st.doc.get("email_account").cloned();
    flag.doc
        .set("email_account", account.unwrap_or(Value::Null));
    flag.flags.ignore_permissions = true;
    karat_doc::lifecycle::insert(ctx, &mut flag).await?;
    crate::queue_send::commit(ctx).await
}

struct EmailUnsubscribe;

impl DocController for EmailUnsubscribe {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate, Event::OnUpdate]
    }

    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event) -> Run<'a> {
        Box::pin(async move {
            if ev == Event::Validate {
                validate_unsubscribe(ctx, st).await?;
            } else {
                left_conversation(ctx, st).await?;
            }
            Ok(None)
        })
    }
}

fn text(st: &DocState, field: &str) -> String {
    st.doc.get(field).map(cstr).unwrap_or_default()
}

/// `EmailUnsubscribe.validate()`.
async fn validate_unsubscribe(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    // `extract_email_id(self.email)`.
    let mail = SendMail {
        recipients: vec![text(st, "email")],
        ..SendMail::default()
    };
    let email = Recipients::new(&mail).email_ids().into_iter().next();
    let email = email.unwrap_or_default();
    st.doc.set("email", email.as_str());
    let global = st.doc.get("global_unsubscribe").is_some_and(truthy);
    let (doctype, reference) = (text(st, "reference_doctype"), text(st, "reference_name"));
    let name = Value::from(text(st, "name"));
    if !global {
        if doctype.is_empty() || reference.is_empty() {
            let msg = "Reference DocType and Reference Name are required";
            return Err(ctx.throw(ExcType::MandatoryError, msg));
        }
        let sql = "SELECT `name` FROM `tabEmail Unsubscribe` WHERE `name` = ? AND `global_unsubscribe` = 1";
        if !karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(&name))
            .await?
            .is_empty()
        {
            let msg = "Delete this record to allow sending to this email address";
            return Err(ctx.throw(ExcType::ValidationError, msg));
        }
    }
    let mut sql = String::from(
        "SELECT `name` FROM `tabEmail Unsubscribe` WHERE `email` = ? AND `name` != ? AND ",
    );
    let mut params = vec![email.as_str().into(), name];
    let msg = if global {
        sql.push_str("`global_unsubscribe` = 1 LIMIT 1");
        format!("{email} already unsubscribed")
    } else {
        sql.push_str("`reference_doctype` = ? AND `reference_name` = ? LIMIT 1");
        params.extend([doctype.as_str().into(), reference.as_str().into()]);
        format!("{email} already unsubscribed for {doctype} {reference}")
    };
    if karat_db::sql(&mut ctx.db, &sql, &params).await?.is_empty() {
        return Ok(());
    }
    Err(ctx.throw(ExcType::DuplicateEntryError, msg))
}

/// `EmailUnsubscribe.on_update()`: a comment on the document that was unsubscribed from.
async fn left_conversation(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let (doctype, name) = (text(st, "reference_doctype"), text(st, "reference_name"));
    if doctype.is_empty() || name.is_empty() {
        return Ok(());
    }
    if karat_doc::load::get_doc(ctx, &doctype, &name, false)
        .await?
        .is_none()
    {
        return Err(karat_doc::load::not_found(ctx, &doctype, &name));
    }
    let email = text(st, "email");
    let note = Some("Left this conversation");
    karat_doc::comment::add_comment(
        ctx,
        &doctype,
        &Value::from(name),
        "Label",
        note,
        Some(&email),
        None,
    )
    .await?;
    Ok(())
}

struct EmailTemplate;

impl DocController for EmailTemplate {
    fn events(&self) -> &'static [Event] {
        &[Event::Validate]
    }

    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, _: Event) -> Run<'a> {
        Box::pin(async move {
            let sources = [text(st, "subject"), response(st)];
            let Some(error) = check_syntax(ctx, sources).await? else {
                return Ok(None);
            };
            let SyntaxError { line, message, .. } = error;
            if error.is_certain {
                let message = format!("Syntax error in template as line {line}: {message}");
                return Err(ctx.throw(ExcType::ValidationError, message));
            }
            match ctx.flags.in_import {
                // App fixtures are still stored, like Print Format; rejected when used ([`apply_template`]).
                true => Ok(None),
                // STUB S-DOC-26: syntax that minijinja rejects but that may be valid in Jinja2.
                false => Err(ctx.not_implemented(format!(
                    "Email Template Jinja syntax, line {line}: {message}"
                ))),
            }
        })
    }
}

async fn check_syntax(ctx: &Ctx, sources: [String; 2]) -> FrappeResult<Option<SyntaxError>> {
    let files = ServerPaths::of(ctx).map_or_else(|| AppFiles::new(""), |p| p.apps.clone());
    let checked = syntax::check(&files, sources.into()).await;
    checked.map_err(|e| e.into_frappe(render_failed))
}

/// `EmailTemplate.response_`.
fn response(st: &DocState) -> String {
    let html = st.doc.get("use_html").is_some_and(truthy);
    text(st, if html { "response_html" } else { "response" })
}

/// `EmailTemplate.get_formatted_email(args)`: the subject and content of `mail` from the Email Template
/// `mail.email_template`.
pub async fn apply_template(ctx: &mut Ctx, mail: &mut SendMail) -> FrappeResult<()> {
    let Some(name) = mail.email_template.take() else {
        return Ok(());
    };
    let Some(doc) = karat_doc::load::get_doc(ctx, TEMPLATE, &name, false).await? else {
        return Err(karat_doc::load::not_found(ctx, TEMPLATE, &name));
    };
    let st = DocState::from_loaded(doc.doc, doc.metas);
    let [subject, message] = format_template(ctx, &st, mail.args.clone(), None).await?;
    mail.subject = subject;
    // `sendmail` uses `content or message`: empty content becomes its default message, "No Message".
    mail.message = Some(message).filter(|m| !m.is_empty());
    mail.template = None;
    Ok(())
}

/// `get_formatted_email(doc, sender)`: the subject and content, rendered in a child process. An HTML template also gets
/// the `email_signature` and `email_footer` of the sending account (`inject_email_account`).
pub async fn format_template(
    ctx: &mut Ctx,
    st: &DocState,
    mut args: Map<String, Json>,
    sender: Option<&str>,
) -> FrappeResult<[String; 2]> {
    if st.doc.get("use_html").is_some_and(truthy) {
        let sender = sender.filter(|s| !["", "Administrator", "Guest"].contains(s));
        let doctype = args
            .get("doctype")
            .and_then(Json::as_str)
            .map(str::to_owned);
        let doctype = doctype.filter(|_| sender.is_none());
        let found = crate::account::find_outgoing(ctx, doctype.as_deref(), sender).await?;
        if let Some(found) = found {
            let footer = crate::queue::account_footer(ctx, &found.account).await?;
            args.insert("email_signature".into(), found.signature.into());
            args.insert("email_footer".into(), footer.into());
        }
    }
    let name = format!("{TEMPLATE} {}", text(st, "name"));
    render_texts(ctx, &name, [text(st, "subject"), response(st)], args).await
}
