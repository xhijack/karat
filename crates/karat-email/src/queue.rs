//! `frappe.sendmail` ([`Sender`]): from [`SendMail`] to an Email Queue row, and when that row is sent
//! (`email_queue.py:QueueBuilder.process`, `EmailQueue.new`).

use crate::builder::{self, Account, Recipients, Site, Thread};
use crate::html::{Templates, page};
use crate::queue_send::{self, DOCTYPE, Sessions, UNSUBSCRIBE_METHOD, commit, job_limit};
use crate::{account, queue_controller, queue_job, queue_method, queue_unsubscribe};
use karat_core::after_commit::{AfterCommit, Job};
use karat_core::email::{EmailSender, SendMail};
use karat_core::jobs::{EnqueueRequest, QueueName};
use karat_core::limits::EMAIL_COPIES;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_desk::print::render_texts;
use karat_doc::DocState;
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_doc::pyval::{cstr, from_json, truthy};
use karat_http::registry::JobSpec;
use karat_http::{Registry, ServerPaths};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;
use std::sync::Arc;

pub use crate::queue_job::flush;

/// `send_mail` (`task(queue="short")`): sends one queue entry from a job.
const SEND_MAIL: &str = "frappe.email.doctype.email_queue.email_queue.send_mail";
/// `QueueBuilder.send_emails`: one queue entry per recipient.
const SEND_EMAILS: &str = "frappe.email.doctype.email_queue.email_queue.QueueBuilder.send_emails";
/// Recipients per [`SEND_EMAILS`] job (`create_batch(final_recipients, 1000)`).
const BATCH: usize = 1000;

pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(SEND_MAIL, send_mail_job));
    reg.job(JobSpec::new(SEND_EMAILS, send_emails_job));
    queue_job::register(reg);
    queue_method::register(reg);
    queue_unsubscribe::register(reg);
}

/// The implementation of `karat_core::email`.
#[derive(Debug, Clone, Copy)]
pub struct Sender;

impl EmailSender for Sender {
    fn sendmail<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        mail: SendMail,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>> {
        Box::pin(sendmail(ctx, mail))
    }

    fn has_outgoing<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async move { Ok(account::find_outgoing(ctx, None, None).await?.is_some()) })
    }
}

async fn sendmail(ctx: &mut Ctx, mut mail: SendMail) -> FrappeResult<Option<String>> {
    queue_controller::apply_template(ctx, &mut mail).await?;
    let recipients = Recipients::new(&mail);
    let unsubscribed = unsubscribed(ctx, &mail, &recipients.email_ids()).await?;
    let mut recipients = recipients.without(&unsubscribed);
    if recipients.is_empty() {
        return Ok(None);
    }
    for item in mail.attachments.iter().filter_map(Json::as_object) {
        // Permission and existence of the file are checked now; its content is only read at send time.
        if let Some(file) = queue_send::attached_file(ctx, item).await? {
            karat_doc::lifecycle::check_permission(ctx, &file, "read").await?;
        }
    }
    let (doctype, sender) = (mail.reference_doctype.as_deref(), mail.sender.as_deref());
    let account = account::outgoing(ctx, doctype, sender).await?.account;
    let Some(data) = queue_data(ctx, &mail, &recipients, &account).await? else {
        return Ok(None);
    };
    let people = recipients.to.len();
    if (mail.queue_separately && people > 0) || (people > 100 && !mail.is_notification) {
        recipients.add_always_bcc(&account);
        let mut others = [recipients.cc, recipients.bcc].concat();
        // `list(set([r, *cc, *bcc]))`: one address, one email.
        let mut seen = HashSet::new();
        others.retain(|email| seen.insert(email.clone()));
        if people.saturating_mul(others.len()) > EMAIL_COPIES {
            let message = format!(
                "{} CC and BCC addresses are too many for an email to {people} recipients",
                others.len()
            );
            return Err(ctx.throw(ExcType::ValidationError, message));
        }
        enqueue_separately(ctx, &mail, data.0, &recipients.to, &others).await?;
        return Ok(None);
    }
    let name = insert(ctx, None, &data.0, &data.1).await?;
    if mail.now || !mail.delayed {
        send_after_commit(ctx, &name).await?;
    }
    Ok(Some(name))
}

/// `get_unsubscribed_user_emails()`: addresses that unsubscribed from this document or from all emails.
async fn unsubscribed(
    ctx: &mut Ctx,
    mail: &SendMail,
    email_ids: &[String],
) -> FrappeResult<Vec<String>> {
    let opt = |v: &Option<String>| v.as_deref().map_or(Value::Null, Value::from);
    let mut out = Vec::new();
    // One query accepts at most 65,535 parameters.
    for email_ids in email_ids.chunks(BATCH) {
        let marks = vec!["?"; email_ids.len()].join(", ");
        let sql = format!(
            "SELECT DISTINCT `email` FROM `tabEmail Unsubscribe` WHERE `email` IN ({marks}) \
             AND ((`reference_doctype` = ? AND `reference_name` = ?) OR `global_unsubscribe` = 1)"
        );
        let mut params: Vec<Value> = email_ids.iter().map(|e| e.as_str().into()).collect();
        params.push(opt(&mail.reference_doctype));
        params.push(opt(&mail.reference_name));
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        out.extend(rows.iter().filter_map(|r| r.get("email")).map(cstr));
    }
    Ok(out)
}

/// The [`Templates`] source of this site.
pub async fn template_sources(ctx: &mut Ctx) -> FrappeResult<(Arc<ServerPaths>, Arc<Vec<String>>)> {
    let paths = ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths missing from ctx.ext (sendmail)"))?;
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    Ok((paths, installed))
}

/// `get_footer(email_account)`.
pub async fn account_footer(ctx: &mut Ctx, account: &Account) -> FrappeResult<String> {
    let site = site(ctx).await?;
    let (paths, installed) = template_sources(ctx).await?;
    let lang = ctx.lang.clone();
    let templates = Templates {
        paths: &paths,
        installed: &installed,
        lang: &lang,
    };
    templates.footer(account, &site)
}

/// `QueueBuilder.as_dict`: the Email Queue column values and its recipient list. `None` if an address is invalid; that
/// is recorded in the Error Log and does not fail the caller.
async fn queue_data(
    ctx: &mut Ctx,
    mail: &SendMail,
    recipients: &Recipients,
    account: &Account,
) -> FrappeResult<Option<(Map<String, Json>, Vec<String>)>> {
    let site = site(ctx).await?;
    let (paths, installed) = template_sources(ctx).await?;
    let thread = thread(ctx, mail).await?;
    let lang = ctx.lang.clone();
    let templates = Templates {
        paths: &paths,
        installed: &installed,
        lang: &lang,
    };
    let mut message = templates.message(mail)?;
    if mail.raw_html {
        let source = std::mem::take(&mut message.html);
        [message.html] = render_texts(ctx, "raw_html", [source], page(mail, &site)).await?;
    }
    let now = ctx.clock.now_utc();
    // Inserts CSS into every element: the time follows the size of the message.
    let queued = karat_core::busy::in_place(true, || {
        builder::build(mail, recipients, account, &site, &message, &thread, now)
    });
    let queued = match queued {
        Ok(queued) => queued,
        Err(e) if e.exc == ExcType::InvalidEmailAddressError => {
            let message = format!(
                "Invalid email address Sender: {}, Recipients: {}, \nTraceback: {e} ",
                mail.sender.as_deref().unwrap_or(&account.default_sender),
                recipients.to.join(", "),
            );
            let args = LogErrorArgs {
                title: Some("Invalid email address"),
                message: Some(message),
                reference_doctype: mail.reference_doctype.as_deref(),
                reference_name: mail.reference_name.as_deref(),
                ..LogErrorArgs::default()
            };
            log_error_with(ctx, args).await?;
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let unsubscribe_params = match &mail.unsubscribe_params {
        Some(params @ Json::Object(_)) => Some(karat_core::json::py_json_dumps(params)),
        _ => None,
    };
    let data = json!({
        "priority": mail.send_priority,
        "attachments": queued.attachments,
        "message_id": queued.message_id,
        "message": queued.message,
        "sender": queued.sender,
        "reference_doctype": mail.reference_doctype,
        "reference_name": mail.reference_name,
        "add_unsubscribe_link": i64::from(mail.add_unsubscribe_link),
        "unsubscribe_method": mail.unsubscribe_method.as_deref().unwrap_or(UNSUBSCRIBE_METHOD),
        "unsubscribe_params": unsubscribe_params,
        "expose_recipients": mail.expose_recipients,
        "communication": mail.communication,
        "send_after": mail.send_after,
        "show_as_cc": queued.show_as_cc,
        "email_account": account.in_db.then_some(&account.name),
        "raw_html": i64::from(mail.raw_html),
        "redact_message_after_send": i64::from(mail.redact_message_after_send),
    });
    let Json::Object(data) = data else {
        return Err(FrappeError::internal("queue_data"));
    };
    Ok(Some((data, queued.recipients)))
}

/// `set_thread_headers`: `In-Reply-To` to the Communication that is replied to, `References` to that Communication and
/// to the received email that is being copied.
async fn thread(ctx: &mut Ctx, mail: &SendMail) -> FrappeResult<Thread> {
    let parent = message_id_of(ctx, mail.in_reply_to.as_deref(), false).await?;
    let received = message_id_of(ctx, mail.communication.as_deref(), true).await?;
    let ids: Vec<&str> = parent.iter().chain(&received).map(String::as_str).collect();
    Ok(Thread {
        references: ids.join(" "),
        in_reply_to: parent.unwrap_or_default(),
    })
}

/// The `<message_id>` of Communication `name`, if it exists.
async fn message_id_of(
    ctx: &mut Ctx,
    name: Option<&str>,
    only_received: bool,
) -> FrappeResult<Option<String>> {
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    let sql = "SELECT `message_id` FROM `tabCommunication` WHERE `name` = ? \
               AND (`sent_or_received` = 'Received' OR NOT ?)";
    let params = [Value::from(name), Value::Int(only_received.into())];
    let rows = karat_db::sql(&mut ctx.db, sql, &params).await?;
    let id = rows.first().and_then(|r| r.get("message_id"));
    let id = id.filter(|v| truthy(v)).map(cstr);
    Ok(id.map(|id| format!("<{}>", id.trim_matches(['<', '>', ' ', '\t', '\n']))))
}

/// The site values that `get_formatted_html`, `get_footer`, and `make_msgid` read.
async fn site(ctx: &mut Ctx) -> FrappeResult<Site> {
    let sql = "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = 'Website Settings' \
               AND `field` IN ('app_logo', 'app_name')";
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await?;
    let website = |field: &str| {
        let row = rows
            .iter()
            .find(|r| r.get("field").map(cstr).as_deref() == Some(field));
        row.and_then(|r| r.get("value"))
            .filter(|v| truthy(v))
            .map(cstr)
    };
    let (app_logo, app_name) = (website("app_logo"), website("app_name"));
    let footer = karat_doc::defaults::get_default(ctx, "email_footer_address").await?;
    Ok(Site {
        name: ctx.site.name.clone(),
        url: karat_core::urls::get_mail_url(ctx, None),
        app_logo,
        app_name: app_name.or_else(|| ctx.system_settings.get_str("app_name").map(str::to_owned)),
        footer_address: karat_doc::defaults::as_text(footer.as_ref()).filter(|v| !v.is_empty()),
        // The hook `default_mail_footer` is not supported by `karat_sdk` and frappe does not set it.
        default_mail_footer: Vec::new(),
    })
}

/// `EmailQueue.new(data)`.
async fn insert(
    ctx: &mut Ctx,
    name: Option<&str>,
    data: &Map<String, Json>,
    recipients: &[String],
) -> FrappeResult<String> {
    let mut st = DocState::new_doc(ctx, DOCTYPE).await?;
    if let Some(name) = name {
        st.doc.set("name", name);
        st.flags.name_set = true;
    }
    for (field, value) in data {
        st.doc.set(field.as_str(), from_json(value));
    }
    for recipient in recipients {
        let row = json!({"recipient": recipient.trim(), "status": "Not Sent"});
        karat_doc::child::append(&mut st.doc, &st.metas, "recipients", Value::Json(row))?;
    }
    st.flags.ignore_permissions = true;
    karat_doc::lifecycle::insert(ctx, &mut st).await?;
    Ok(st.doc.name().unwrap_or_default().to_owned())
}

/// `frappe.db.after_commit.add(q.send)`. A request sends after its commit, before it responds. A job hands it over to
/// another job: the at-least-once worker (DEV-47) repeats a job that died during SMTP from the start, and that would
/// create a second queue entry.
async fn send_after_commit(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    if ctx.job().is_some() {
        let mut req = EnqueueRequest::new(SEND_MAIL);
        req.queue = QueueName::Short;
        req.enqueue_after_commit = true;
        req.kwargs.insert("email_queue_name".into(), name.into());
        ctx.enqueue(req).await?;
        return Ok(());
    }
    let (user, name) = (ctx.user.clone(), name.to_owned());
    let job = Job::new("EmailQueue.send", user, move |ctx| {
        Box::pin(async move {
            send_logged(ctx, &name).await;
            Ok(())
        })
    });
    ctx.db.after_commit(AfterCommit::Job(job));
    Ok(())
}

/// The error is already in the queue row, and here only becomes the Error Log "Failed to run after transaction
/// callback" like other `after_commit` callbacks.
async fn send_logged(ctx: &mut Ctx, name: &str) {
    if let Err(e) = queue_send::send_one(ctx, name, false).await {
        queue_send::rollback(ctx).await;
        karat_http::after_commit::callback_failed(ctx, &e).await;
    }
}

fn send_mail_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let name = kwargs.get("email_queue_name").and_then(Json::as_str);
        send_logged(ctx, name.unwrap_or_default()).await;
        Ok(None)
    })
}

/// The `queue_separately` branch of `process()`. The queue entry names are set here so that a repeated job does not
/// create a second row for the same recipient.
async fn enqueue_separately(
    ctx: &mut Ctx,
    mail: &SendMail,
    data: Map<String, Json>,
    to: &[String],
    others: &[String],
) -> FrappeResult<()> {
    let none = "None".to_owned();
    let job_name = format!(
        "send_bulk_emails_for_{}_{}",
        mail.reference_doctype.as_ref().unwrap_or(&none),
        mail.reference_name.as_ref().unwrap_or(&none)
    );
    for batch in to.chunks(BATCH) {
        let mut queues = Vec::with_capacity(batch.len());
        for recipient in batch {
            let mut recipients = vec![recipient];
            recipients.extend(others.iter().filter(|o| *o != recipient));
            let name = karat_core::random::generate_hash(10).map_err(FrappeError::internal)?;
            queues.push(json!({"name": name, "recipients": recipients}));
        }
        let mut req = EnqueueRequest::new(SEND_EMAILS);
        req.queue = QueueName::Long;
        req.enqueue_after_commit = true;
        req.job_name = Some(job_name.clone());
        req.kwargs.insert("queue_data".into(), data.clone().into());
        req.kwargs.insert("queues".into(), queues.into());
        ctx.enqueue(req).await?;
    }
    Ok(())
}

/// `QueueBuilder.send_emails`: all rows are created in one commit, then sent through one SMTP session. The failure of
/// one queue entry is stored in its row and does not stop the others.
fn send_emails_job<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let mut sessions = Sessions::within(job_limit(ctx));
        let data = kwargs.get("queue_data").and_then(Json::as_object);
        let data = data.cloned().unwrap_or_default();
        let queues = kwargs.get("queues").and_then(Json::as_array);
        let queues: Vec<(&str, Vec<String>)> = queues
            .into_iter()
            .flatten()
            .filter_map(|q| {
                let recipients = q.get("recipients")?.as_array()?.iter();
                let recipients = recipients.filter_map(Json::as_str).map(str::to_owned);
                Some((q.get("name")?.as_str()?, recipients.collect()))
            })
            .collect();
        let Some((first, _)) = queues.first() else {
            return Ok(None);
        };
        let sql = "SELECT `name` FROM `tabEmail Queue` WHERE `name` = ?";
        let made = karat_db::sql(&mut ctx.db, sql, &[Value::from(*first)]).await?;
        if made.is_empty() {
            for (name, recipients) in &queues {
                insert(ctx, Some(name), &data, recipients).await?;
            }
            commit(ctx).await?;
        }
        for (name, _) in &queues {
            // The rest stays `Not Sent` and is picked up by `flush`.
            if !sessions.has_time() {
                break;
            }
            if let Err(e) = queue_send::send(ctx, name, false, &mut sessions).await {
                tracing::warn!(queue = %name, error = %e, "email not sent");
            }
        }
        sessions.quit().await;
        Ok(None)
    })
}
