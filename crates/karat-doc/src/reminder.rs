//! Reminder controller (`frappe/automation/doctype/reminder/reminder.py`) and sending the reminders.

use crate::controller::{ControllerRegistry, DocController, Event};
use crate::error_log::{LogErrorArgs, log_error_with};
use crate::lifecycle::{self, DbSetOpts};
use crate::validate::{PyDatetime, get_datetime_env};
use crate::{DocState, load, notification_log, pyval};
use karat_core::dateutil::ParseEnv;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;
use time::Duration;

pub const DOCTYPE: &str = "Reminder";

pub fn register(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(ReminderController));
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ReminderController;

impl DocController for ReminderController {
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
}

/// `Reminder.validate()`.
fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    st.doc.set("user", Value::from(ctx.user.as_str()));
    let remind_at = st.doc.get("remind_at").cloned().unwrap_or(Value::Null);
    let type_error = |msg: &str| Err(FrappeError::new(ExcType::TypeError, msg));
    let env = ParseEnv::from_clock(ctx.clock.as_ref());
    let past = match get_datetime_env(&remind_at, &env)? {
        // `get_datetime(None)` is now, just before the value it is compared with.
        None if remind_at.is_null() => true,
        None => {
            return type_error(
                "'<' not supported between instances of 'NoneType' and 'datetime.datetime'",
            );
        }
        Some(PyDatetime::Aware(..)) => {
            return type_error("can't compare offset-naive and offset-aware datetimes");
        }
        Some(PyDatetime::Naive(at)) => at < ctx.now()?,
    };
    if past {
        let msg = "Reminder cannot be created in past.";
        return Err(ctx.throw(ExcType::ValidationError, msg));
    }
    Ok(())
}

/// `send_reminders()`: reminders due from one hour ago until the next job (in 15 minutes).
pub async fn send_reminders(ctx: &mut Ctx) -> FrappeResult<()> {
    let now = ctx.now()?;
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabReminder` WHERE `remind_at`<=? AND `remind_at`>=? AND `notified`=0 \
         ORDER BY `creation` DESC",
        &[
            Value::Datetime(now.saturating_add(Duration::minutes(15))),
            Value::Datetime(now.saturating_sub(Duration::hours(1))),
        ],
    )
    .await?;
    for name in rows.iter().filter_map(|r| r.get("name")) {
        let Some(found) = load::get_doc_by(ctx, DOCTYPE, name, false).await? else {
            return Err(load::not_found(ctx, DOCTYPE, &pyval::cstr(name)));
        };
        send_reminder(ctx, &mut DocState::from_loaded(found.doc, found.metas)).await?;
    }
    Ok(())
}

/// `Reminder.send_reminder()`: a notification in Desk; its error is logged and the other reminders are still sent.
async fn send_reminder(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.doc.get("notified").is_some_and(pyval::truthy) {
        return Ok(());
    }
    let opts = DbSetOpts {
        update_modified: false,
        ..DbSetOpts::default()
    };
    lifecycle::db_set(ctx, st, &[("notified", Value::Int(1))], opts).await?;
    if let Err(e) = notify(ctx, st).await {
        // Deadlock: the server has already rolled back the transaction. A D-4 (docs/stubs.md) is not swallowed either:
        // the job is aborted, `notified` stays 0, and the reminder is tried again.
        if matches!(
            e.exc,
            ExcType::QueryDeadlockError | ExcType::NotImplementedError
        ) {
            return Err(e);
        }
        let name = st.doc.get("name").map(pyval::cstr);
        let args = LogErrorArgs {
            title: Some("Failed to send reminder"),
            reference_doctype: Some(DOCTYPE),
            reference_name: name.as_deref(),
            exc: Some(&e),
            ..LogErrorArgs::default()
        };
        log_error_with(ctx, args).await?;
    }
    Ok(())
}

async fn notify(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let mut log = DocState::new_doc(ctx, notification_log::DOCTYPE).await?;
    log.doc.set("type", Value::from("Alert"));
    for (field, source) in [
        ("for_user", "user"),
        ("document_type", "reminder_doctype"),
        ("document_name", "reminder_docname"),
        ("subject", "description"),
    ] {
        let value = st.doc.get(source).cloned().unwrap_or(Value::Null);
        log.doc.set(field, value);
    }
    lifecycle::insert(ctx, &mut log).await
}
