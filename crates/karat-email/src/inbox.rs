//! Actions on the Communication form (`frappe/email/inbox.py`): open or close, move to another account, trash, and
//! spam. All of them are normal saves (`frappe.client.set_value`), so the `write` permission on the Communication
//! applies.
//!
//! STUB S-HTTP-02: `create_email_flag_queue` waits for IMAP (M7).

use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Value};
use karat_doc::{DocState, communication, lifecycle};
use karat_http::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use serde_json::{Value as Json, json};

pub fn register(reg: &mut Registry) {
    let path = |name: &str| format!("frappe.email.inbox.{name}");
    let required = |name: &'static str| Param::required(name, ParamType::Str);
    reg.method(
        MethodSpec::new(&path("mark_as_closed_open"), mark_as_closed_open)
            .params(&[required("communication"), required("status")]),
    );
    reg.method(
        MethodSpec::new(&path("move_email"), move_email)
            .params(&[required("communication"), required("email_account")]),
    );
    reg.method(
        MethodSpec::new(&path("mark_as_trash"), mark_as_trash).params(&[required("communication")]),
    );
    reg.method(
        MethodSpec::new(&path("mark_as_spam"), mark_as_spam)
            .params(&[required("communication"), required("sender")]),
    );
}

/// `set_value("Communication", communication, field, value)`.
async fn set_value(ctx: &mut Ctx, args: &Args, field: &str, value: &str) -> FrappeResult<()> {
    let name = Value::from(args.str("communication").unwrap_or_default());
    let mut st = communication::load(ctx, &name).await?;
    st.doc.set(field, value);
    lifecycle::save(ctx, &mut st).await
}

fn mark_as_closed_open<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let status = args.str("status").unwrap_or_default();
        set_value(ctx, &args, "status", status).await?;
        Ok(None)
    })
}

fn move_email<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let account = args.str("email_account").unwrap_or_default();
        set_value(ctx, &args, "email_account", account).await?;
        Ok(None)
    })
}

fn mark_as_trash<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        set_value(ctx, &args, "email_status", "Trash").await?;
        Ok(None)
    })
}

/// The sender goes into Email Rule, so the next emails from them count as spam too.
fn mark_as_spam<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let sender = args.str("sender").unwrap_or_default();
        let sql = "SELECT `name` FROM `tabEmail Rule` WHERE `email_id` = ? LIMIT 1";
        let rules = karat_db::sql(&mut ctx.db, sql, &[Value::from(sender)]).await?;
        if rules.is_empty() {
            let rule = json!({"doctype": "Email Rule", "email_id": sender, "is_spam": 1});
            let Json::Object(rule) = rule else {
                return Err(FrappeError::internal("mark_as_spam"));
            };
            let mut rule = DocState::from_dict(ctx, rule).await?;
            rule.flags.ignore_permissions = true;
            lifecycle::insert(ctx, &mut rule).await?;
        }
        set_value(ctx, &args, "email_status", "Spam").await?;
        Ok(None)
    })
}
