//! Email queue jobs: `frappe/email/queue.py:flush` and `retry_sending_emails`.

use crate::queue_send::{
    self, DOCTYPE, Sessions, commit, failed_status, job_limit, retry_limit, rollback,
};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, MsgPrint, Value};
use karat_db::Row;
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_doc::pyval::cstr;
use karat_http::Registry;
use karat_http::registry::JobSpec;
use serde_json::{Map, Value as Json};
use time::Duration;

pub const FLUSH: &str = "frappe.email.queue.flush";
pub const RETRY_SENDING_EMAILS: &str = "frappe.email.queue.retry_sending_emails";

/// A queue entry that is still `Sending` after this long counts as abandoned by its worker.
const ABANDONED: Duration = Duration::minutes(15);
/// The time to undo an email from Desk (`undo_email_send`).
const UNDO_WINDOW: Duration = Duration::seconds(10);

pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(FLUSH, |ctx, _: Map<String, Json>| {
        Box::pin(async move {
            let limit = job_limit(ctx);
            flush(ctx, limit).await.map(|()| None)
        }) as BoxFuture<'_, _>
    }));
    reg.job(JobSpec::new(
        RETRY_SENDING_EMAILS,
        |ctx, _: Map<String, Json>| {
            Box::pin(async move { retry_sending_emails(ctx).await.map(|()| None) })
                as BoxFuture<'_, _>
        },
    ));
}

/// `flush()`: the queue entries that are ready to send, one SMTP session per account. More than a third of the entries
/// failing (and more than 10) means a general outage: the rest wait for the next turn. `limit`: the time limit of this
/// job.
pub async fn flush(ctx: &mut Ctx, limit: Option<std::time::Duration>) -> FrappeResult<()> {
    let mut sessions = Sessions::within(limit);
    if queue_send::are_emails_muted(ctx) {
        ctx.msgprint(MsgPrint::new("Emails are muted"))?;
    }
    if queue_send::is_suspended(ctx).await? {
        return Ok(());
    }
    let names = due(ctx).await?;
    let mut failed = 0;
    let mut result = Ok(());
    for name in &names {
        if !sessions.has_time() {
            break;
        }
        let Err(e) = queue_send::send(ctx, name, false, &mut sessions).await else {
            continue;
        };
        rollback(ctx).await;
        let args = LogErrorArgs {
            reference_doctype: Some(DOCTYPE),
            reference_name: Some(name),
            exc: Some(&e),
            ..LogErrorArgs::default()
        };
        log_error_with(ctx, args).await?;
        commit(ctx).await?;
        failed += 1;
        if failed > 10 && failed * 100 > names.len() * 33 {
            result = Err(ctx.throw(
                ExcType::ValidationError,
                "Email Queue flushing aborted due to too many failures.",
            ));
            break;
        }
    }
    sessions.quit().await;
    result
}

/// `get_queue()`.
async fn due(ctx: &mut Ctx) -> FrappeResult<Vec<String>> {
    let batch = ctx.site.config.int("email_queue_batch_size").unwrap_or(0);
    let batch = if batch == 0 { 500 } else { batch };
    let now = ctx.now()?;
    let sql = "SELECT `name` FROM `tabEmail Queue` WHERE `status` IN ('Not Sent', 'Partially Sent') \
               AND (`send_after` IS NULL OR `send_after` < ?) AND `creation` < ? \
               ORDER BY `priority` DESC, `retry` ASC, `creation` ASC LIMIT ?";
    let params = [
        Value::Datetime(now),
        Value::Datetime(now - UNDO_WINDOW),
        Value::Int(batch),
    ];
    let rows = karat_db::sql(&mut ctx.db, sql, &params).await?;
    Ok(rows
        .iter()
        .filter_map(|r| r.get("name"))
        .map(cstr)
        .collect())
}

/// `retry_sending_emails()`: entries abandoned by their worker go back to `Not Sent`/`Partially Sent`, or `Error`
/// after the attempt limit. Each row is only changed if it is still abandoned at that moment.
pub async fn retry_sending_emails(ctx: &mut Ctx) -> FrappeResult<()> {
    let cutoff = Value::Datetime(ctx.now()? - ABANDONED);
    let limit = retry_limit(ctx);
    let sql = "SELECT `name`, `retry`, `communication`, EXISTS(SELECT 1 FROM `tabEmail Queue Recipient` r \
               WHERE r.`parent` = q.`name` AND r.`status` = 'Sent') AS `any_sent` \
               FROM `tabEmail Queue` q WHERE `status` = 'Sending' AND `modified` < ?";
    let rows = karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(&cutoff)).await?;
    commit(ctx).await?;
    let int = |row: &Row, field: &str| match row.get(field) {
        Some(Value::Int(i)) => *i,
        _ => 0,
    };
    for row in &rows {
        let retry = int(row, "retry");
        let status = failed_status(retry, limit, int(row, "any_sent") != 0);
        let sql = "UPDATE `tabEmail Queue` SET `status` = ?, `retry` = ?, `error` = COALESCE(?, `error`), \
                   `modified` = ?, `modified_by` = ? WHERE `name` = ? AND `status` = 'Sending' AND `modified` < ?";
        let error = (status == "Error").then_some("Retry Limit Exceeded");
        let params = [
            status.into(),
            Value::Int(if status == "Error" { retry } else { retry + 1 }),
            error.map_or(Value::Null, Value::from),
            karat_doc::defaults::now_str(ctx)?.into(),
            ctx.user.as_str().into(),
            row.get("name").cloned().unwrap_or(Value::Null),
            cutoff.clone(),
        ];
        karat_db::execute(&mut ctx.db, sql, &params).await?;
        let communication = row.get("communication").map(cstr).filter(|c| !c.is_empty());
        queue_send::set_delivery_status(ctx, communication).await?;
        commit(ctx).await?;
    }
    Ok(())
}
