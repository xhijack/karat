//! Email Queue methods for Desk (`email_queue.py`: `retry_sending`, `send_now`, `toggle_sending`).

use crate::queue_send::{self, DOCTYPE};
use karat_core::{BoxFuture, Ctx, Value};
use karat_doc::DocState;
use karat_doc::pyval::cstr;
use karat_http::{Args, Atom, AuthLog, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, has_permission_or_throw};
use serde_json::Value as Json;

pub fn register(reg: &mut Registry) {
    const QUEUES: ParamType = ParamType::Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);
    const NAME: ParamType = ParamType::StrOrInt;
    const ENABLE: ParamType = ParamType::Union(&[Atom::Bool, Atom::Int, Atom::Str]);
    let path = |name: &str| format!("frappe.email.doctype.email_queue.email_queue.{name}");
    reg.method(
        MethodSpec::new(&path("retry_sending"), retry_sending)
            .params(&[Param::required("queues", QUEUES)]),
    );
    reg.method(MethodSpec::new(&path("send_now"), send_now).params(&[
        Param::required("name", NAME),
        Param::with_default("force_send", ParamType::Bool),
    ]));
    reg.method(
        MethodSpec::new(&path("toggle_sending"), toggle_sending)
            .params(&[Param::required("enable", ENABLE)]),
    );
}

/// An `Error` entry goes back to `Not Sent`; `retry` does not change, so the next attempt is the last one.
fn retry_sending<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "read")).await?;
        let queues = karat_core::json::parse_json(args.get("queues").unwrap_or(&Json::Null))?;
        let names: Vec<Value> = match &queues {
            Json::Array(names) => names.iter().map(karat_doc::pyval::from_json).collect(),
            _ => Vec::new(),
        };
        for names in names.chunks(1000) {
            let sql = format!(
                "UPDATE `tabEmail Queue` SET `status` = 'Not Sent', `modified` = ?, `modified_by` = ? \
                 WHERE `name` IN ({}) AND `status` = 'Error'",
                vec!["?"; names.len()].join(", ")
            );
            let now = karat_doc::defaults::now_str(ctx)?;
            let mut params = vec![Value::from(now), Value::from(ctx.user.as_str())];
            params.extend_from_slice(names);
            karat_db::execute(&mut ctx.db, &sql, &params).await?;
        }
        Ok(None)
    })
}

fn send_now<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.get("name").map(karat_doc::pyval::from_json);
        let name = name.unwrap_or(Value::Null);
        let queue = karat_doc::load::get_doc_by(ctx, DOCTYPE, &name, false).await?;
        let Some(queue) = queue else {
            return Err(karat_doc::load::not_found(ctx, DOCTYPE, &cstr(&name)));
        };
        let queue = DocState::from_loaded(queue.doc, queue.metas);
        karat_doc::lifecycle::check_permission(ctx, &queue, "read").await?;
        let name = queue.doc.name().unwrap_or_default().to_owned();
        queue_send::send_one(ctx, &name, args.truthy("force_send")).await?;
        Ok(None)
    })
}

/// `suspend_email_queue` for the whole site, recorded in the Activity Log.
fn toggle_sending<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let enable = args.get("enable").is_some_and(karat_db::query::py::sbool);
        let suspend = Value::Int(i64::from(!enable));
        karat_doc::defaults::set_default(ctx, "suspend_email_queue", &suspend, "__default", None)
            .await?;
        let action = if enable { "resumed" } else { "suspended" };
        let user = ctx.user.clone();
        let log = AuthLog {
            user: &user,
            subject: &format!("Email Queue sending {action}"),
            operation: "",
            status: "Success",
        };
        karat_doc::activity_log::add_authentication_log(ctx, log).await?;
        Ok(None)
    })
}
