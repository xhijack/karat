//! Sending one Email Queue entry: `email_queue.py:EmailQueue.send` and `SendMailContext`.
//!
//! The order, and the state left behind if the process dies (K-M6-74):
//!
//! 1. [`claim`]: `Not Sent`/`Partially Sent` becomes `Sending`, committed. Only one worker gets the row.
//!    Dies after this: `retry_sending_emails` puts it back after 15 minutes.
//! 2. SMTP per recipient, without an open transaction. After the server accepts, the recipient's `Sent` is committed.
//!    Dies between the two: that recipient gets the email once more, with the same Message-Id (same as upstream).
//! 3. [`finish`]: the final status. Recipients the server accepted but that could not be recorded are written here too.

use crate::account::{self, Outgoing};
use crate::account_smtp::{SendError, Session, SmtpConfig, connect};
use crate::mime::{self, Attachment, Placeholders};
use karat_core::limits::EMAIL_ATTACHMENT_BYTES;
use karat_core::urls::get_mail_url;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::Row;
use karat_doc::DocState;
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_doc::num::cint;
use karat_doc::pyval::{cstr, from_json, truthy};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::{Instant, timeout_at};

pub const DOCTYPE: &str = "Email Queue";
pub const UNSUBSCRIBE_METHOD: &str = "/api/method/frappe.email.queue.unsubscribe";

/// The amount of attachment content that may still be added to one email ([`EMAIL_ATTACHMENT_BYTES`]).
pub struct AttachmentRoom {
    max: u64,
    left: u64,
}

impl AttachmentRoom {
    pub async fn new(ctx: &mut Ctx) -> FrappeResult<Self> {
        let max = karat_doc::file::ops::get_max_file_size(ctx).await?;
        let max = u64::try_from(max).unwrap_or(0).max(EMAIL_ATTACHMENT_BYTES);
        Ok(Self { max, left: max })
    }

    pub fn take(&mut self, ctx: &mut Ctx, size: u64) -> FrappeResult<()> {
        let Some(left) = self.left.checked_sub(size) else {
            let limit = self.max / (1024 * 1024);
            let message =
                format!("The attachments are too large for one email: the limit is {limit} MB");
            return Err(ctx.throw(ExcType::ValidationError, message));
        };
        self.left = left;
        Ok(())
    }
}

/// Attempts to write the final status; the pauses are 1, 2, 4, 8 seconds.
const FINISH_ATTEMPTS: u32 = 5;
const QUIT_TIMEOUT: Duration = Duration::from_secs(5);

/// The send deadline inside a job. A job that exceeds its time limit is dropped midway, so the entry being sent
/// would be left `Sending` without a reason. This deadline falls earlier and becomes a normal error for [`finish`]
/// (upstream: `JobTimeoutException` inside `SendMailContext`).
#[derive(Clone, Copy)]
struct Deadline {
    limit: Duration,
    cut: Instant,
}

impl Deadline {
    fn new(limit: Duration) -> Self {
        Self {
            limit,
            cut: Instant::now() + limit - Self::reserve(limit),
        }
    }

    /// The time kept for writing the status, including the pauses of [`FINISH_ATTEMPTS`].
    fn reserve(limit: Duration) -> Duration {
        (limit / 10).min(Duration::from_secs(20))
    }

    fn error(self) -> FrappeError {
        karat_jobs::execute::job_timeout(self.limit.as_secs())
    }
}

/// SMTP sessions per account, reused between queue entries in one job.
#[derive(Default)]
pub struct Sessions {
    open: HashMap<String, Session>,
    deadline: Option<Deadline>,
}

/// The time limit of the running job; `None` in a request and the CLI. Taken from the default of its queue: an email
/// job enqueued with another timeout must carry its own limit.
pub fn job_limit(ctx: &Ctx) -> Option<Duration> {
    let job = ctx.job()?;
    Some(Duration::from_secs(job.queue.default_timeout()))
}

impl Sessions {
    /// Called at the start of a job: `limit` counts from now.
    pub fn within(limit: Option<Duration>) -> Self {
        Self {
            open: HashMap::new(),
            deadline: limit.map(Deadline::new),
        }
    }

    /// Enough time left for one more queue entry. The others wait for the next `flush`, not counted as failed.
    pub fn has_time(&self) -> bool {
        self.deadline.is_none_or(|d| {
            let left = d.cut.saturating_duration_since(Instant::now());
            left >= (d.limit / 5).min(Duration::from_secs(60))
        })
    }

    async fn get(&mut self, ctx: &mut Ctx, config: &SmtpConfig) -> FrappeResult<&mut Session> {
        let mut session = self.open.remove(&config.account);
        if let Some(s) = &mut session
            && !s.is_alive().await
        {
            session = None;
        }
        let session = match session {
            Some(s) => s,
            None => connect(ctx, config).await?,
        };
        Ok(self.open.entry(config.account.clone()).or_insert(session))
    }

    /// A server that does not answer QUIT is only awaited briefly.
    pub async fn quit(self) {
        let quit = async {
            for session in self.open.into_values() {
                session.quit().await;
            }
        };
        let _ = timeout_at(Instant::now() + QUIT_TIMEOUT, quit).await;
    }
}

struct Recipient {
    /// The name of the Email Queue Recipient row.
    row: String,
    email: String,
    sent: bool,
}

/// The Email Queue row after the claim.
struct Queue {
    name: String,
    fields: Row,
    recipients: Vec<Recipient>,
}

impl Queue {
    async fn load(ctx: &mut Ctx, name: &str) -> FrappeResult<Self> {
        let key = [Value::from(name)];
        let sql = "SELECT * FROM `tabEmail Queue` WHERE `name` = ?";
        let fields = karat_db::sql(&mut ctx.db, sql, &key).await?;
        let sql = "SELECT `name`, `recipient`, `status` FROM `tabEmail Queue Recipient` WHERE `parent` = ? \
                   AND `parenttype` = 'Email Queue' AND `parentfield` = 'recipients' ORDER BY `idx`";
        let recipients = karat_db::sql(&mut ctx.db, sql, &key).await?;
        let text = |row: &Row, f: &str| row.get(f).map(cstr).unwrap_or_default();
        Ok(Self {
            name: name.to_owned(),
            fields: fields.into_iter().next().unwrap_or_default(),
            recipients: recipients
                .iter()
                .map(|r| Recipient {
                    row: text(r, "name"),
                    email: text(r, "recipient"),
                    sent: text(r, "status") == "Sent",
                })
                .collect(),
        })
    }

    fn text(&self, field: &str) -> String {
        self.fields.get(field).map(cstr).unwrap_or_default()
    }

    /// A value that is not empty.
    fn opt(&self, field: &str) -> Option<String> {
        Some(self.text(field)).filter(|s| !s.is_empty())
    }

    fn truthy(&self, field: &str) -> bool {
        self.fields.get(field).is_some_and(truthy)
    }

    /// `get_email_account(raise_error=True)`.
    async fn outgoing(&self, ctx: &mut Ctx) -> FrappeResult<Outgoing> {
        match self.opt("email_account") {
            Some(name) => account::outgoing_by_name(ctx, &name).await,
            None => {
                let (doctype, sender) = (self.opt("reference_doctype"), self.opt("sender"));
                account::outgoing(ctx, doctype.as_deref(), sender.as_deref()).await
            }
        }
    }

    /// `get_receivers_str()`.
    fn receivers(&self) -> String {
        if self.text("expose_recipients") != "footer" {
            return String::new();
        }
        let cc = self.text("show_as_cc");
        let cc: Vec<&str> = cc.split(',').filter(|c| !c.is_empty()).collect();
        let emails = self.recipients.iter().map(|r| r.email.as_str());
        let to: Vec<&str> = emails.filter(|e| !cc.contains(e)).collect();
        let to = format!("This email was sent to {}", to.join(", "));
        if cc.is_empty() {
            to
        } else {
            format!("{to} and copied to {}", cc.join(", "))
        }
    }

    /// `get_tracker_url(recipient_email)`.
    async fn tracker_url(
        &self,
        ctx: &mut Ctx,
        outgoing: &Outgoing,
        recipient: &str,
    ) -> FrappeResult<String> {
        if let Some(url) = self.opt("email_read_tracker_url") {
            let (name, doctype) = (self.text("reference_name"), self.text("reference_doctype"));
            let params = [
                ("recipient_email", recipient),
                ("reference_name", &name),
                ("reference_doctype", &doctype),
            ];
            let params = karat_auth::verified_command::get_signed_params(ctx, &params).await?;
            return Ok(get_mail_url(ctx, Some(&format!("{url}?{params}"))));
        }
        Ok(match self.opt("communication") {
            Some(name) if outgoing.track_email_status => format!(
                "{}/api/method/frappe.core.doctype.communication.email.mark_email_as_seen?name={name}",
                get_mail_url(ctx, None)
            ),
            _ => String::new(),
        })
    }

    /// `get_unsubscribe_str(recipient_email)` without quoted-printable.
    async fn unsubscribe_url(&self, ctx: &mut Ctx, recipient: &str) -> FrappeResult<String> {
        let Some(doctype) = self.opt("reference_doctype") else {
            return Ok(String::new());
        };
        if !self.truthy("add_unsubscribe_link") {
            return Ok(String::new());
        }
        let method = self.text("unsubscribe_method");
        let mut params = Map::new();
        if method == UNSUBSCRIBE_METHOD {
            params.insert("token".into(), encrypt(ctx, recipient).await?.into());
        } else {
            params.insert("email".into(), recipient.into());
        }
        params.insert("doctype".into(), doctype.into());
        params.insert("name".into(), self.text("reference_name").into());
        if let Some(extra) = self.opt("unsubscribe_params") {
            let extra: Map<String, Json> =
                serde_json::from_str(&extra).map_err(FrappeError::internal)?;
            params.extend(extra);
        }
        let params: Vec<(String, String)> = params
            .iter()
            .map(|(k, v)| (k.clone(), cstr(&karat_doc::pyval::from_json(v))))
            .collect();
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let params = karat_auth::verified_command::get_signed_params(ctx, &params).await?;
        Ok(get_mail_url(ctx, Some(&format!("{method}?{params}"))))
    }

    /// `SendMailContext.attachments`: the file content is read at send time. A missing file becomes an error of this
    /// queue entry.
    async fn attachments(&self, ctx: &mut Ctx) -> FrappeResult<Vec<Attachment>> {
        let list = attachment_list(&self.text("attachments"))?;
        if list.is_empty() {
            return Ok(Vec::new());
        }
        let mut room = AttachmentRoom::new(ctx).await?;
        let mut out = Vec::new();
        for item in list {
            let Some(mut file) = attached_file(ctx, &item).await? else {
                continue;
            };
            let content = karat_doc::file::ops::get_content(ctx, &mut file).await?;
            room.take(ctx, content.as_bytes().len() as u64)?;
            out.push(Attachment {
                name: file.doc.get("file_name").map(cstr).unwrap_or_default(),
                content: content.to_bytes(),
                content_id: None,
            });
        }
        Ok(out)
    }

    /// `build_message(recipient_email)`.
    async fn message(
        &self,
        ctx: &mut Ctx,
        outgoing: &Outgoing,
        attachments: &[Attachment],
        recipient: &str,
    ) -> FrappeResult<Vec<u8>> {
        let stored = self.text("message");
        if stored.is_empty() {
            return Ok(Vec::new());
        }
        let expose_header = self.text("expose_recipients") == "header";
        let values = Placeholders {
            recipient: if expose_header { "" } else { recipient },
            unsubscribe_url: &self.unsubscribe_url(ctx, recipient).await?,
            tracker_url: &self.tracker_url(ctx, outgoing, recipient).await?,
            cc_message: &self.receivers(),
        };
        let size: usize = attachments.iter().map(|a| a.content.len()).sum();
        Ok(karat_core::busy::in_place(
            size + stored.len() > 256 * 1024,
            || {
                let message = mime::replace_placeholders(&stored, &values);
                mime::outgoing(&message, attachments, recipient)
            },
        ))
    }
}

async fn encrypt(ctx: &mut Ctx, text: &str) -> FrappeResult<String> {
    let key = karat_auth::crypto::get_encryption_key(ctx).await?;
    let now = u64::try_from(ctx.clock.now_utc().unix_timestamp()).unwrap_or(0);
    karat_auth::crypto::fernet_encrypt(text.as_bytes(), &key, now)
        .map_err(|e| ctx.throw(ExcType::ValidationError, e.to_string()))
}

fn attachment_list(text: &str) -> FrappeResult<Vec<Map<String, Json>>> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(text).map_err(FrappeError::internal)
}

/// The File document that `fid` or `file_url` points to; `None` if the content is already in the message (`fcontent`).
pub async fn attached_file(
    ctx: &mut Ctx,
    item: &Map<String, Json>,
) -> FrappeResult<Option<DocState>> {
    if item.get("fcontent").is_some_and(karat_core::pystr::truthy) {
        return Ok(None);
    }
    let value = |k: &str| item.get(k).and_then(Json::as_str).filter(|v| !v.is_empty());
    let (field, value) = match (value("fid"), value("file_url")) {
        (Some(v), _) => ("name", v),
        (None, Some(v)) => ("file_url", v),
        // STUB S-DESK-10: the attachment `print_format_attachment` (`frappe.attach_print`).
        (None, None) if item.get("print_format_attachment") == Some(&Json::from(1)) => {
            return Err(
                ctx.not_implemented("email attachment from a print format (frappe.attach_print)")
            );
        }
        (None, None) => return Ok(None),
    };
    let sql = format!(
        "SELECT `name` FROM `tabFile` WHERE `{field}` = ? ORDER BY `creation` DESC LIMIT 1"
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(value)]).await?;
    let name = rows.first().and_then(|r| r.get("name")).map(cstr);
    let name = name.unwrap_or_else(|| value.to_owned());
    match karat_doc::load::get_doc(ctx, "File", &name, false).await? {
        Some(file) => Ok(Some(DocState::from_loaded(file.doc, file.metas))),
        None => Err(karat_doc::load::not_found(ctx, "File", value)),
    }
}

/// `frappe.are_emails_muted()`: `cint`, so the texts `"0"` and `"False"` do not mute.
pub fn are_emails_muted(ctx: &Ctx) -> bool {
    let value = ctx.site.config.get("mute_emails");
    value.is_some_and(|v| cint(&from_json(v)) != 0)
}

/// `cint(frappe.db.get_default("suspend_email_queue")) == 1`.
pub async fn is_suspended(ctx: &mut Ctx) -> FrappeResult<bool> {
    let value = karat_doc::defaults::get_default(ctx, "suspend_email_queue").await?;
    Ok(karat_doc::defaults::as_text(value.as_ref()).as_deref() == Some("1"))
}

pub async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// A rollback error only means that the connection is dead; its transaction is gone too.
pub async fn rollback(ctx: &mut Ctx) {
    if let Err(e) = ctx.db.rollback_and_chain().await {
        tracing::warn!(error = %e, "email queue rollback");
    }
}

/// `EmailQueue.send(force_send=force)`. The error is already stored in the queue row when it is returned.
pub async fn send(
    ctx: &mut Ctx,
    name: &str,
    force: bool,
    sessions: &mut Sessions,
) -> FrappeResult<()> {
    if !force && (are_emails_muted(ctx) || is_suspended(ctx).await?) {
        return Ok(());
    }
    let queue = match claim(ctx, name).await {
        Ok(Some(queue)) => queue,
        Ok(None) => return Ok(()),
        Err(e) => {
            rollback(ctx).await;
            return Err(e);
        }
    };
    let mut progress = Progress {
        any_sent: queue.recipients.iter().any(|r| r.sent),
        unrecorded: None,
    };
    let deadline = sessions.deadline;
    let delivery = deliver(ctx, &queue, sessions, &mut progress);
    let result = match deadline {
        None => delivery.await,
        Some(d) => match timeout_at(d.cut, delivery).await {
            Ok(result) => result,
            Err(_) => {
                // A cut off SMTP dialog cannot be continued.
                sessions.open.clear();
                Err(d.error())
            }
        },
    };
    if result.is_err() {
        rollback(ctx).await;
    }
    finish(ctx, &queue, &progress, result.as_ref().err()).await?;
    result
}

/// [`send`] for one queue entry.
pub async fn send_one(ctx: &mut Ctx, name: &str, force: bool) -> FrappeResult<()> {
    let mut sessions = Sessions::within(job_limit(ctx));
    let result = send(ctx, name, force, &mut sessions).await;
    sessions.quit().await;
    result
}

/// `claim()`: `None` if the status is not `Not Sent`/`Partially Sent` or another worker has taken it.
async fn claim(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<Queue>> {
    commit(ctx).await?;
    let sql = "UPDATE `tabEmail Queue` SET `status` = 'Sending', `modified` = ? WHERE `name` = ? \
               AND `status` IN ('Not Sent', 'Partially Sent')";
    let now = karat_doc::defaults::now_str(ctx)?;
    if karat_db::execute(&mut ctx.db, sql, &[now.into(), Value::from(name)]).await? != 1 {
        return Ok(None);
    }
    let queue = Queue::load(ctx, name).await?;
    set_delivery_status(ctx, queue.opt("communication")).await?;
    commit(ctx).await?;
    Ok(Some(queue))
}

struct Progress {
    any_sent: bool,
    /// Recipient rows the server accepted but that are not committed as `Sent` yet.
    unrecorded: Option<String>,
}

async fn deliver(
    ctx: &mut Ctx,
    queue: &Queue,
    sessions: &mut Sessions,
    progress: &mut Progress,
) -> FrappeResult<()> {
    let pending: Vec<_> = queue.recipients.iter().filter(|r| !r.sent).collect();
    if pending.is_empty() {
        return Ok(());
    }
    let outgoing = queue.outgoing(ctx).await?;
    let config = outgoing.smtp_config(ctx).await?;
    let attachments = queue.attachments(ctx).await?;
    let sender = queue.text("sender");
    let mut refused = None;
    for recipient in pending {
        let email = &recipient.email;
        let message = queue.message(ctx, &outgoing, &attachments, email).await?;
        // There is no open transaction during SMTP.
        commit(ctx).await?;
        let session = sessions.get(ctx, &config).await?;
        match session.send(&sender, email, &message, &queue.name).await {
            Ok(()) => {}
            Err(e @ SendError::RecipientRefused(_)) => {
                refused = Some(e);
                continue;
            }
            Err(e) => {
                // A session that broke in the middle of an SMTP transaction is not used again.
                sessions.open.remove(&config.account);
                return Err(smtp_error(ctx, &e));
            }
        }
        progress.any_sent = true;
        progress.unrecorded = Some(recipient.row.clone());
        record_sent(ctx, queue, &recipient.row).await?;
        commit(ctx).await?;
        progress.unrecorded = None;
    }
    if let Some(e) = refused {
        return Err(smtp_error(ctx, &e));
    }
    if outgoing.append_to_sent_folder {
        // STUB S-DOC-25: `append_email_to_sent_folder` (IMAP). The email has been sent, so this is only logged like the
        // upstream failure path.
        let args = LogErrorArgs {
            title: Some("Unable to add to Sent folder"),
            message: Some(
                "Karat does not support copying email to the Sent folder over IMAP yet.".into(),
            ),
            ..LogErrorArgs::default()
        };
        if let Err(e) = log_error_with(ctx, args).await {
            rollback(ctx).await;
            tracing::warn!(queue = %queue.name, error = %e, "Error Log for the Sent folder not saved");
        }
    }
    Ok(())
}

/// The `smtplib` error that escapes from `EmailQueue.send`; the SIZE limit is thrown through `frappe.throw`.
fn smtp_error(ctx: &mut Ctx, e: &SendError) -> FrappeError {
    let line = e.to_string();
    let (class, text) = line.split_once(": ").unwrap_or(("", &line));
    match ExcType::from_name(class.rsplit('.').next().unwrap_or_default()) {
        Some(ExcType::ValidationError) => ctx.throw(ExcType::ValidationError, text),
        Some(exc) => FrappeError::new(exc, text),
        None => FrappeError::new(ExcType::Exception, line),
    }
}

/// One recipient `Sent`. The parent's `modified` advances too, so that `retry_sending_emails` does not take an entry
/// that is still running.
async fn record_sent(ctx: &mut Ctx, queue: &Queue, row: &str) -> FrappeResult<()> {
    let now = Value::from(karat_doc::defaults::now_str(ctx)?);
    let user = Value::from(ctx.user.as_str());
    let sql = "UPDATE `tabEmail Queue Recipient` SET `status` = 'Sent', `modified` = ?, `modified_by` = ? \
               WHERE `name` = ?";
    karat_db::execute(&mut ctx.db, sql, &[now.clone(), user, row.into()]).await?;
    let sql = "UPDATE `tabEmail Queue` SET `modified` = ? WHERE `name` = ?";
    karat_db::execute(&mut ctx.db, sql, &[now, queue.name.as_str().into()]).await?;
    Ok(())
}

/// `SendMailContext.__exit__`. Retried if the DB rejects it: without a final status, an email that was already sent
/// would be sent again.
async fn finish(
    ctx: &mut Ctx,
    queue: &Queue,
    progress: &Progress,
    error: Option<&FrappeError>,
) -> FrappeResult<()> {
    let limit = retry_limit(ctx);
    let retry = queue.fields.get("retry").map(cstr).unwrap_or_default();
    let retry = retry.parse::<i64>().unwrap_or(0);
    let mut sets: Vec<(&str, Value)> = Vec::new();
    match error {
        None => {
            sets.push(("status", "Sent".into()));
            if queue.truthy("redact_message_after_send") {
                sets.push(("message", mime::redacted(&queue.text("message")).into()));
            }
        }
        Some(e) => {
            sets.push(("error", e.to_string().into()));
            sets.push((
                "status",
                failed_status(retry, limit, progress.any_sent).into(),
            ));
            if retry < limit {
                sets.push(("retry", Value::Int(retry + 1)));
            }
        }
    }
    let mut attempt = 0;
    while let Err(e) = write_finish(ctx, queue, progress, &sets).await {
        rollback(ctx).await;
        attempt += 1;
        if attempt == FINISH_ATTEMPTS {
            tracing::error!(queue = %queue.name, error = %e, "final email queue status not saved");
            return Err(e);
        }
        tokio::time::sleep(Duration::from_secs(1 << (attempt - 1))).await;
    }
    if error.is_some() && retry >= limit {
        notify_failed_email(ctx, queue).await;
    }
    Ok(())
}

/// The status after a failed attempt.
pub fn failed_status(retry: i64, limit: i64, any_sent: bool) -> &'static str {
    match (retry < limit, any_sent) {
        (true, true) => "Partially Sent",
        (true, false) => "Not Sent",
        (false, _) => "Error",
    }
}

/// `get_email_retry_limit()`.
pub fn retry_limit(ctx: &Ctx) -> i64 {
    match ctx.system_settings.get_int("email_retry_limit") {
        0 => 3,
        n => n,
    }
}

async fn write_finish(
    ctx: &mut Ctx,
    queue: &Queue,
    progress: &Progress,
    sets: &[(&str, Value)],
) -> FrappeResult<()> {
    if let Some(row) = &progress.unrecorded {
        record_sent(ctx, queue, row).await?;
    }
    let mut sql = String::from("UPDATE `tabEmail Queue` SET `modified` = ?, `modified_by` = ?");
    let mut params = vec![
        Value::from(karat_doc::defaults::now_str(ctx)?),
        Value::from(ctx.user.as_str()),
    ];
    for (field, value) in sets {
        sql.push_str(&format!(", `{field}` = ?"));
        params.push(value.clone());
    }
    sql.push_str(" WHERE `name` = ?");
    params.push(queue.name.as_str().into());
    karat_db::execute(&mut ctx.db, &sql, &params).await?;
    set_delivery_status(ctx, queue.opt("communication")).await?;
    commit(ctx).await
}

/// `Communication.set_delivery_status()`.
pub async fn set_delivery_status(ctx: &mut Ctx, communication: Option<String>) -> FrappeResult<()> {
    let Some(name) = communication else {
        return Ok(());
    };
    let sql = "SELECT CASE WHEN SUM(`status` IN ('Not Sent', 'Sending')) > 0 THEN 'Sending' \
               WHEN SUM(`status` = 'Error') > 0 THEN 'Error' WHEN SUM(`status` = 'Sent') > 0 THEN 'Sent' END \
               AS `status` FROM `tabEmail Queue` WHERE `communication` = ?";
    let rows = karat_db::sql(&mut ctx.db, sql, &[name.as_str().into()]).await?;
    let status = rows.first().and_then(|r| r.get("status")).cloned();
    let Some(status) = status.filter(truthy) else {
        return Ok(());
    };
    let sql = "UPDATE `tabCommunication` SET `delivery_status` = ?, `modified` = ?, `modified_by` = ? \
               WHERE `name` = ? AND COALESCE(`sent_or_received`, '') != 'Received'";
    let now = karat_doc::defaults::now_str(ctx)?;
    let user = Value::from(ctx.user.as_str());
    let params = [status, now.into(), user, name.as_str().into()];
    if karat_db::execute(&mut ctx.db, sql, &params).await? == 1 {
        publish_delivery_status(ctx, &name).await?;
    }
    Ok(())
}

/// `notify_change("update")` and `notify_update()` after the commit: the status label in the timeline and in the list.
async fn publish_delivery_status(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let Some(found) = karat_doc::load::get_doc(ctx, "Communication", name, false).await? else {
        return Ok(());
    };
    let st = DocState::from_loaded(found.doc, found.metas);
    karat_doc::communication::notify_change(ctx, &st, "update").await?;
    karat_doc::lifecycle::notify_update(ctx, &st);
    Ok(())
}

/// `notify_failed_email()`: a Notification Log for the owner of the queue entry. Its failure does not change the send
/// result.
async fn notify_failed_email(ctx: &mut Ctx, queue: &Queue) {
    let subject = mime::header(&queue.text("message"), "Subject").unwrap_or_else(|| "None".into());
    let owner = queue.text("owner");
    let values = json!({
        "type": "Alert",
        "for_user": owner,
        "from_user": owner,
        "document_type": DOCTYPE,
        "document_name": queue.name,
        "subject": format!("Failed to send email with subject: {subject}"),
    });
    let insert = async {
        let mut st = DocState::new_doc(ctx, "Notification Log").await?;
        for (field, value) in values.as_object().into_iter().flatten() {
            st.doc
                .set(field.as_str(), karat_doc::pyval::from_json(value));
        }
        karat_doc::lifecycle::insert(ctx, &mut st).await?;
        commit(ctx).await
    };
    if let Err(e) = insert.await {
        rollback(ctx).await;
        tracing::warn!(queue = %queue.name, error = %e, "Notification Log for the failed email not saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::jobs::QueueName;

    /// The dialog is cut off before the time limit of the job. In every queue the rest is long enough for all
    /// attempts to write the status.
    #[test]
    fn cut_leaves_time_for_the_status() {
        for (limit, reserve) in [(3_000, 300), (300_000, 20_000), (1_500_000, 20_000)] {
            let limit = Duration::from_millis(limit);
            let start = Instant::now();
            let deadline = Deadline::new(limit);
            let latest = Instant::now() + limit - Duration::from_millis(reserve);
            assert!(deadline.cut >= start + limit - Duration::from_millis(reserve));
            assert!(deadline.cut <= latest, "{limit:?}");
        }
        let pauses = (1..FINISH_ATTEMPTS).map(|n| 1 << (n - 1)).sum::<u64>();
        for queue in QueueName::ALL {
            let limit = Duration::from_secs(queue.default_timeout());
            assert!(Deadline::reserve(limit) > Duration::from_secs(pauses));
        }
    }
}
