//! The Desk email writer (New Email, Reply, Forward): `frappe/core/doctype/communication/email.py` and the outgoing
//! email part of `mixins.py:CommunicationEmailMixin`.
//!
//! Print attachments (`print_format`, `print_html`) are answered with D-4 before the first write (S-DESK-10).

use crate::account::{self, Outgoing};
use crate::queue_send::AttachmentRoom;
use crate::{builder, header, mime};
use karat_core::email::SendMail;
use karat_core::limits::EMAIL_ATTACHMENTS;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_desk::form::load::commit_after_response;
use karat_doc::communication::DOCTYPE;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::error_log::{LogErrorArgs, log_error_with};
use karat_doc::lifecycle::{self, DbSetOpts};
use karat_doc::num::cint;
use karat_doc::pyval::{cstr, truthy};
use karat_doc::validate::{PyDatetime, get_datetime};
use karat_doc::validators::{parse_addr, split_emails};
use karat_doc::{DocState, defaults, share};
use karat_http::response::{Binary, ResponseType, set_response_type};
use karat_http::{Args, Atom, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::{HasPerm, has_permission_or_throw};
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};

/// `frappe.STANDARD_USERS`.
const STANDARD_USERS: [&str; 2] = ["Administrator", "Guest"];
const NO_ACCOUNT: &str = "Unable to send mail because of a missing email account. Please setup default Email Account \
                          from Settings > Email Account";
/// How long an email can still be undone (`undo_email_send`), equal to the delay of `flush`.
const UNDO_SECONDS: f64 = 10.0;

pub fn register(reg: &mut Registry) {
    use ParamType::{Str, StrOrInt, Union};
    const FLAG: ParamType = Union(&[Atom::Str, Atom::Bool, Atom::Int]);
    const INT_OR_BOOL: ParamType = ParamType::IntOrBool;
    const EMAILS: ParamType = Union(&[Atom::Str, Atom::ListOf(&[Atom::Str])]);
    const ATTACHMENTS: ParamType =
        Union(&[Atom::Str, Atom::ListOf(&[Atom::Str, Atom::DictStrAny])]);
    let path = |name: &str| format!("frappe.core.doctype.communication.email.{name}");
    let make = MethodSpec::new(&path("make"), make).params(&[
        Param::optional("doctype", Str),
        Param::optional("name", StrOrInt),
        Param::optional("content", Str),
        Param::optional("subject", Str),
        Param::with_default("sent_or_received", Str),
        Param::optional("sender", Str),
        Param::optional("sender_full_name", Str),
        Param::optional("recipients", EMAILS),
        Param::with_default("communication_medium", Str),
        Param::with_default("send_email", FLAG),
        Param::optional("print_html", Str),
        Param::optional("print_format", Str),
        Param::optional("attachments", ATTACHMENTS),
        Param::with_default("send_me_a_copy", FLAG),
        Param::optional("cc", EMAILS),
        Param::optional("bcc", EMAILS),
        Param::optional("read_receipt", FLAG),
        Param::with_default("print_letterhead", INT_OR_BOOL),
        Param::optional("letterhead", Str),
        Param::optional("email_template", Str),
        Param::optional("communication_type", Str),
        Param::optional("send_after", Str),
        Param::optional("print_language", Str),
        Param::with_default("now", INT_OR_BOOL),
        Param::with_default("raw_html", INT_OR_BOOL),
        Param::with_default("add_css", INT_OR_BOOL),
        Param::optional("in_reply_to", Str),
        Param::optional("print_style", Str),
        Param::optional("print_settings", Union(&[Atom::Str, Atom::Dict])),
    ]);
    reg.method(make.kwargs());
    reg.method(
        MethodSpec::new(&path("mark_email_as_seen"), mark_email_as_seen)
            .params(&[Param::optional("name", Str)])
            .allow_guest()
            .methods(&["GET"]),
    );
    reg.method(
        MethodSpec::new(&path("undo_email_send"), undo_email_send)
            .params(&[Param::required("communication_name", Str)]),
    );
}

fn text(st: &DocState, field: &str) -> String {
    st.doc.get(field).map(cstr).unwrap_or_default()
}

/// The first column of the result of `sql`, if it has a value.
async fn value_of(ctx: &mut Ctx, sql: &str, params: &[Value]) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await?;
    let value = rows.first().and_then(|r| r.values().next());
    Ok(value.filter(|v| truthy(v)).map(cstr))
}

/// `make()`: check the `email` permission on the document, then [`compose`].
fn make<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let user = ctx.user.clone();
        if !karat_perm::roles::is_system_user(ctx, &user).await? {
            return Err(ctx.throw(ExcType::PermissionError, "Not permitted"));
        }
        let doctype = args.str("doctype").unwrap_or_default();
        let name = args.get("name").filter(|n| karat_core::pystr::truthy(n));
        let name = name.map(|n| cstr(&karat_doc::pyval::from_json(n)));
        let request = match &name {
            Some(name) if !doctype.is_empty() => HasPerm::new(doctype, "email").name(name),
            _ => HasPerm::new(DOCTYPE, "create"),
        };
        has_permission_or_throw(ctx, request).await?;
        if let Some(letterhead) = args.str("letterhead").filter(|l| !l.is_empty()) {
            has_permission_or_throw(ctx, HasPerm::new("Letter Head", "read").name(letterhead))
                .await?;
        }
        if args.truthy("print_format") || args.truthy("print_html") {
            // STUB S-DESK-10: `frappe.attach_print`.
            return Err(
                ctx.not_implemented("email attachment from a print format (frappe.attach_print)")
            );
        }
        compose(ctx, &args, name).await.map(Some)
    })
}

/// `list_to_str(x) if isinstance(x, list) else x`.
fn addresses(args: &Args, field: &str) -> Option<String> {
    match args.get(field)? {
        Json::Array(list) => {
            let list = list.iter().filter_map(Json::as_str);
            let list: Vec<&str> = list.map(karat_core::pystr::py_strip).collect();
            Some(list.join(", "))
        }
        value => value.as_str().map(str::to_owned),
    }
}

/// Attachments of `make`: a File name, or `{fname, fcontent}`. Other shapes are skipped.
fn attachments(ctx: &mut Ctx, args: &Args) -> FrappeResult<Vec<Json>> {
    let list = match args.get("attachments") {
        Some(Json::String(text)) if !text.is_empty() => {
            karat_core::json::parse_json(&Json::from(text.as_str()))?
        }
        Some(Json::Array(list)) => Json::Array(list.clone()),
        _ => Json::Null,
    };
    let Json::Array(list) = list else {
        return Ok(Vec::new());
    };
    if list.len() > EMAIL_ATTACHMENTS {
        let message = format!("An email can have at most {EMAIL_ATTACHMENTS} attachments");
        return Err(ctx.throw(ExcType::ValidationError, message));
    }
    Ok(list)
}

/// `_make()`.
async fn compose(ctx: &mut Ctx, args: &Args, name: Option<String>) -> FrappeResult<Json> {
    let given = |field: &str| args.str(field).filter(|v| !v.is_empty());
    let flag = |field: &str| karat_core::pystr::cint(args.get(field).unwrap_or(&Json::Null)) != 0;
    let template = given("email_template");
    let mut raw_html = args.truthy("raw_html");
    if let (true, Some(template)) = (raw_html, template) {
        let sql = "SELECT `use_html` FROM `tabEmail Template` WHERE `name` = ?";
        raw_html = value_of(ctx, sql, &[Value::from(template)])
            .await?
            .is_some();
    }
    let attachments = attachments(ctx, args)?;
    let sender = match given("sender") {
        Some(sender) => Some(sender.to_owned()),
        None => mail_sender(ctx).await?,
    };
    let filled = |value: &String| !value.is_empty();
    let recipients = addresses(args, "recipients");
    let [cc, bcc] = ["cc", "bcc"].map(|f| addresses(args, f).filter(filled));
    let has_recipient = recipients.as_ref().is_some_and(filled) || cc.is_some() || bcc.is_some();
    if flag("send_email") && !has_recipient {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "At least one recipient is required",
        ));
    }
    let message_id = builder::message_id(&ctx.site.name, ctx.clock.now_utc())?;
    let values = json!({
        "doctype": DOCTYPE,
        "subject": args.get("subject"),
        "content": args.get("content"),
        "sender": sender,
        "sender_full_name": args.get("sender_full_name"),
        "recipients": recipients,
        "cc": cc,
        "bcc": bcc,
        "communication_medium": args.str("communication_medium").unwrap_or("Email"),
        "sent_or_received": args.str("sent_or_received").unwrap_or("Sent"),
        "reference_doctype": args.get("doctype"),
        "reference_name": name,
        "email_template": args.get("email_template"),
        "message_id": message_id,
        "read_receipt": i64::from(flag("read_receipt")),
        // The text `"[]"` also counts as filled, as upstream (B-2).
        "has_attachment": i64::from(args.truthy("attachments")),
        "communication_type": args.get("communication_type"),
        "send_after": args.get("send_after"),
        "in_reply_to": args.get("in_reply_to"),
    });
    let Json::Object(values) = values else {
        return Err(FrappeError::internal("compose"));
    };
    let mut st = DocState::from_dict(ctx, values).await?;
    // Content from the dialog already contains its own signature.
    st.flags.skip_add_signature = true;
    st.flags.ignore_permissions = true;
    lifecycle::insert(ctx, &mut st).await?;
    add_attachments(ctx, &text(&st, "name"), &attachments).await?;

    let include_sender = flag("send_me_a_copy");
    let people = People::of(ctx, &st, include_sender).await?;
    if flag("send_email") {
        let Some(account) = outgoing_account(ctx, &mut st).await? else {
            return Err(ctx.throw(ExcType::OutgoingEmailError, NO_ACCOUNT));
        };
        if !people.is_empty() {
            let mut mail = outgoing_mail(ctx, &st, &people, &account).await?;
            mail.now = args.truthy("now");
            mail.raw_html = raw_html;
            mail.add_css = args.get("add_css").is_none_or(karat_core::pystr::truthy);
            karat_core::email::sendmail(ctx, mail).await?;
        }
    }
    Ok(json!({
        "name": text(&st, "name"),
        "emails_not_sent_to": people.excluded(&st).join(", "),
    }))
}

/// `get_mail_sender()`: `Name <address>` of the session user; Administrator and Guest as they are.
async fn mail_sender(ctx: &mut Ctx) -> FrappeResult<Option<String>> {
    let user = ctx.user.clone();
    if STANDARD_USERS.contains(&user.as_str()) {
        return Ok(Some(user));
    }
    let sql = "SELECT `email` FROM `tabUser` WHERE `name` = ?";
    let email = match value_of(ctx, sql, &[Value::from(user.as_str())]).await? {
        Some(email) => email,
        None => karat_doc::validators::validate_email_address(&user).unwrap_or_default(),
    };
    if email.is_empty() {
        return Ok(None);
    }
    formatted_email(ctx, &user, &email).await.map(Some)
}

/// `get_formatted_email(user, mail)`.
async fn formatted_email(ctx: &mut Ctx, user: &str, email: &str) -> FrappeResult<String> {
    let name = share::fullname(ctx, Some(user)).await?;
    Ok(header::decode(&mime::formataddr(&name, email)))
}

/// `add_attachments(name, attachments)`: copies of the File that point to the same file, attached to the Communication.
/// A private file of someone else is rejected by the File controller (`validate_private_file_access`).
async fn add_attachments(ctx: &mut Ctx, name: &str, attachments: &[Json]) -> FrappeResult<()> {
    if attachments.is_empty() {
        return Ok(());
    }
    let mut room = AttachmentRoom::new(ctx).await?;
    for item in attachments {
        let mut values = match item {
            Json::String(file) => {
                let sql = "SELECT `file_url`, `is_private` FROM `tabFile` WHERE `name` = ?";
                let rows = karat_db::sql(&mut ctx.db, sql, &[Value::from(file.as_str())]).await?;
                let Some(row) = rows.first() else {
                    let message = "'NoneType' object has no attribute 'file_url'";
                    return Err(FrappeError::new(ExcType::AttributeError, message));
                };
                let part = |f: &str| row.get(f).map_or(Json::Null, Value::to_json);
                json!({"file_url": part("file_url"), "is_private": part("is_private")})
            }
            Json::Object(file) if file.contains_key("fname") && file.contains_key("fcontent") => {
                json!({"file_name": file["fname"], "content": file["fcontent"], "is_private": 1})
            }
            _ => continue,
        };
        values["doctype"] = "File".into();
        values["attached_to_doctype"] = DOCTYPE.into();
        values["attached_to_name"] = name.into();
        values["folder"] = "Home/Attachments".into();
        let Json::Object(values) = values else {
            continue;
        };
        let mut file = DocState::from_dict(ctx, values).await?;
        file.flags.ignore_permissions = true;
        lifecycle::insert(ctx, &mut file).await?;
        // After the insert: the permission on the file is already checked, and its size is computed from its content.
        let size = file.doc.get("file_size").map_or(0, cint);
        room.take(ctx, u64::try_from(size).unwrap_or(0))?;
    }
    Ok(())
}

/// `get_outgoing_email_account()`: the account `email_account`, or the one that matches the sender and the reference
/// DocType; the account that is found is recorded in the Communication.
async fn outgoing_account(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<Option<Outgoing>> {
    let account = text(st, "email_account");
    if !account.is_empty() {
        return account::outgoing_by_name(ctx, &account).await.map(Some);
    }
    let (doctype, sender) = (text(st, "reference_doctype"), text(st, "sender"));
    let found = account::find_outgoing(ctx, Some(&doctype), Some(&sender)).await?;
    if let Some(found) = &found
        && found.account.in_db
        && text(st, "sent_or_received") == "Sent"
    {
        let account = Value::from(found.account.name.as_str());
        lifecycle::db_set(ctx, st, &[("email_account", account)], DbSetOpts::default()).await?;
    }
    Ok(found)
}

/// The final recipients of one outgoing Communication (`mail_recipients`, `mail_cc`, `mail_bcc`): lowercase addresses
/// without names, in order of appearance (DEV-117).
struct People {
    to: Vec<String>,
    cc: Vec<String>,
    bcc: Vec<String>,
}

/// `_get_emails_list(emails, exclude_displayname=True)`.
fn email_ids(emails: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let ids = split_emails(emails).into_iter().map(|e| parse_addr(&e).1);
    ids.filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .map(|id| id.to_lowercase())
        .collect()
}

impl People {
    async fn of(ctx: &mut Ctx, st: &DocState, include_sender: bool) -> FrappeResult<Self> {
        let mut to = email_ids(&text(st, "recipients"));
        to.retain(|id| id != "Administrator");
        let mut cc = email_ids(&text(st, "cc"));
        if include_sender {
            let sender = match STANDARD_USERS.contains(&ctx.user.as_str()) {
                true => Some(sender_id(st)),
                false => {
                    let sql = "SELECT `email` FROM `tabUser` WHERE `name` = ?";
                    let user = Value::from(ctx.user.as_str());
                    value_of(ctx, sql, &[user]).await?
                }
            };
            cc.extend(sender);
        }
        let mut bcc = email_ids(&text(st, "bcc"));
        let muted = without_thread_notify(ctx, cc.iter().chain(&bcc)).await?;
        for list in [&mut cc, &mut bcc] {
            let mut seen: HashSet<String> = to.iter().cloned().collect();
            list.retain(|id| {
                !id.is_empty()
                    && !muted.contains(id)
                    && !STANDARD_USERS.contains(&id.as_str())
                    && seen.insert(id.clone())
            });
        }
        Ok(Self { to, cc, bcc })
    }

    fn is_empty(&self) -> bool {
        self.to.is_empty() && self.cc.is_empty() && self.bcc.is_empty()
    }

    /// `exclude_emails_list()`: addresses in the document that get no email.
    fn excluded(&self, st: &DocState) -> Vec<String> {
        let mut seen: HashSet<String> = [&self.to, &self.cc, &self.bcc]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let all = ["recipients", "cc", "bcc"].map(|f| email_ids(&text(st, f)));
        let all = all.into_iter().flatten();
        all.filter(|id| seen.insert(id.clone())).collect()
    }
}

/// `filter_thread_notification_disbled_users(emails)`.
async fn without_thread_notify(
    ctx: &mut Ctx,
    emails: impl Iterator<Item = &String>,
) -> FrappeResult<HashSet<String>> {
    let emails: Vec<Value> = emails.map(|e| Value::from(e.as_str())).collect();
    let mut out = HashSet::new();
    for emails in emails.chunks(1000) {
        let marks = vec!["?"; emails.len()].join(", ");
        let sql = format!(
            "SELECT `email` FROM `tabUser` WHERE `email` IN ({marks}) AND `thread_notify` = 0"
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, emails).await?;
        out.extend(rows.iter().filter_map(|r| r.get("email")).map(cstr));
    }
    Ok(out)
}

/// `sender_mailid`.
fn sender_id(st: &DocState) -> String {
    match text(st, "sender").as_str() {
        "" => String::new(),
        sender => parse_addr(sender).1,
    }
}

/// `sendmail_input_dict()` for outgoing email.
async fn outgoing_mail(
    ctx: &mut Ctx,
    st: &DocState,
    people: &People,
    account: &Outgoing,
) -> FrappeResult<SendMail> {
    let optional = |field: &str| Some(text(st, field)).filter(|v| !v.is_empty());
    let address = match sender_id(st) {
        id if id.is_empty() => account.account.email_id.clone(),
        id => id,
    };
    let sender_name = optional("sender_full_name").unwrap_or_else(|| account.account.name.clone());
    let sender = formatted_email(ctx, &sender_name, &address).await?;
    let doctype = optional("reference_doctype");
    let reply_to = match optional("in_reply_to") {
        Some(_) => Some(sender.clone()),
        None => account::find_incoming(ctx, doctype.as_deref(), &sender_id(st)).await?,
    };
    let names = display_names(st);
    let named = |list: &[String]| -> Vec<String> {
        let name = |id: &String| names.get(id).cloned().unwrap_or_else(|| id.clone());
        list.iter().map(name).collect()
    };
    let sql = "SELECT `name` FROM `tabFile` WHERE `attached_to_name` = ? AND `attached_to_doctype` = ? \
               ORDER BY `creation` DESC";
    let key = [Value::from(text(st, "name")), Value::from(DOCTYPE)];
    let files = karat_db::sql(&mut ctx.db, sql, &key).await?;
    let files = files.iter().filter_map(|r| r.get("name"));
    Ok(SendMail {
        recipients: named(&people.to),
        cc: named(&people.cc),
        bcc: named(&people.bcc),
        expose_recipients: Some("header".into()),
        sender: Some(sender),
        reply_to,
        subject: text(st, "subject"),
        message: optional("content"),
        reference_doctype: doctype,
        reference_name: optional("reference_name"),
        attachments: files.map(|f| json!({"fid": f.to_json()})).collect(),
        message_id: optional("message_id"),
        unsubscribe_message: account
            .send_unsubscribe_message
            .then(|| "Leave this conversation".to_owned()),
        communication: optional("name"),
        read_receipt: st.doc.get("read_receipt").is_some_and(truthy),
        is_notification: text(st, "sent_or_received") == "Received",
        send_after: optional("send_after"),
        in_reply_to: optional("in_reply_to"),
        ..SendMail::default()
    })
}

/// `get_email_with_displayname()`: from an address to the form the user wrote, with its name.
fn display_names(st: &DocState) -> HashMap<String, String> {
    let all = ["recipients", "cc", "bcc"].map(|f| split_emails(&text(st, f)));
    let all = all.into_iter().flatten();
    all.map(|email| (parse_addr(&email).1, email)).collect()
}

/// The 1x1 image inserted in the email; its read is recorded after the request has finished.
fn mark_email_as_seen<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\
        \x1f\x15\xc4\x89\x00\x00\x00\rIDATx\x9cc\xf8\xff\xff?\x03\x00\x08\xfc\x02\xfe\xa7\x9a\xa0\xa0\x00\x00\x00\x00\
        IEND\xaeB`\x82";
    Box::pin(async move {
        if let Some(name) = args.str("name").filter(|n| !n.is_empty()) {
            let name = name.to_owned();
            commit_after_response(ctx, move |ctx| Box::pin(mark_as_read(ctx, name)));
        }
        let pixel = Binary {
            filename: "imaginary_pixel.png".into(),
            content: PIXEL.into(),
        };
        set_response_type(ctx, ResponseType::Binary(pixel));
        Ok(None)
    })
}

/// `_mark_email_as_seen(name)`.
async fn mark_as_read(ctx: &mut Ctx, name: String) -> FrappeResult<()> {
    let sql = "UPDATE `tabCommunication` SET `read_by_recipient` = 1, `delivery_status` = 'Read', \
               `read_by_recipient_on` = ?, `modified` = ?, `modified_by` = ? \
               WHERE `name` = ? AND COALESCE(`read_by_recipient`, 0) = 0";
    let read_on = Value::from(defaults::now_str(ctx)?);
    let modified = Value::from(defaults::now_str(ctx)?);
    let user = Value::from(ctx.user.as_str());
    let params = [read_on, modified, user, Value::from(name.as_str())];
    if let Err(e) = karat_db::execute(&mut ctx.db, sql, &params).await {
        let e = FrappeError::from(e);
        let args = LogErrorArgs {
            title: Some("Unable to mark as seen"),
            reference_doctype: Some(DOCTYPE),
            reference_name: Some(&name),
            exc: Some(&e),
            ..LogErrorArgs::default()
        };
        log_error_with(ctx, args).await?;
    }
    Ok(())
}

/// `undo_email_send()`: an email that is not sent yet is deleted, and its content goes back to the dialog. The Email
/// Queue controller only allows Administrator (B-3).
fn undo_email_send<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = Value::from(args.str("communication_name").unwrap_or_default());
        let st = karat_doc::communication::load(ctx, &name).await?;
        if text(&st, "owner") != ctx.user {
            let message = "You are not authorized to undo this email";
            return Err(ctx.throw(ExcType::ValidationError, message));
        }
        if text(&st, "sent_or_received") != "Sent" || text(&st, "communication_medium") != "Email" {
            return Err(ctx.throw(ExcType::ValidationError, "Failed to delete communication"));
        }
        if age(ctx, &st)? > UNDO_SECONDS {
            return Err(too_late(
                ctx,
                "Email undo window is over. Cannot undo email.",
            ));
        }
        // Locked: a worker that is picking up the queue entry now waits, then does not find the row.
        let sql = "SELECT `name`, `status` FROM `tabEmail Queue` WHERE `communication` = ? \
                   ORDER BY `creation` DESC FOR UPDATE";
        let queues = karat_db::sql(&mut ctx.db, sql, std::slice::from_ref(&name)).await?;
        let is_waiting =
            |r: &karat_db::Row| r.get("status").map(cstr).as_deref() == Some("Not Sent");
        if !queues.iter().all(is_waiting) {
            let message = "It is too late to undo this email. It is already being sent.";
            return Err(too_late(ctx, message));
        }
        let opts = DeleteOpts {
            ignore_permissions: true,
            ..DeleteOpts::default()
        };
        for queue in queues.iter().filter_map(|r| r.get("name")) {
            delete_doc(ctx, crate::queue_send::DOCTYPE, queue, &opts).await?;
        }
        let sql = "SELECT `name` FROM `tabFile` WHERE `attached_to_doctype` = ? AND `attached_to_name` = ? \
                   ORDER BY `creation` DESC";
        let key = [Value::from(DOCTYPE), name.clone()];
        let files = karat_db::sql(&mut ctx.db, sql, &key).await?;
        let sql = "UPDATE `tabFile` SET `attached_to_doctype` = NULL, `attached_to_name` = NULL, `modified` = ?, \
                   `modified_by` = ? WHERE `attached_to_doctype` = ? AND `attached_to_name` = ?";
        let mut params = vec![
            Value::from(defaults::now_str(ctx)?),
            Value::from(ctx.user.as_str()),
        ];
        params.extend(key);
        karat_db::execute(&mut ctx.db, sql, &params).await?;

        let value = |field: &str| st.doc.get(field).map_or(Json::Null, Value::to_json);
        let mut data = Map::new();
        for field in ["subject", "content", "recipients", "cc", "bcc"] {
            data.insert(field.into(), value(field));
        }
        let doc = json!({"doctype": value("reference_doctype"), "name": value("reference_name")});
        data.insert("doc".into(), doc);
        data.insert("sender".into(), value("sender"));
        data.insert("send_read_receipt".into(), value("read_receipt"));
        let files = files
            .iter()
            .filter_map(|r| r.get("name"))
            .map(Value::to_json);
        data.insert("attachments".into(), files.collect());
        delete_doc(ctx, DOCTYPE, &name, &opts).await?;
        Ok(Some(data.into()))
    })
}

/// Seconds since the Communication was created.
fn age(ctx: &Ctx, st: &DocState) -> FrappeResult<f64> {
    let created = st.doc.get("creation").unwrap_or(&Value::Null);
    let now = get_datetime(&Value::from(defaults::now_str(ctx)?))?;
    match (now, get_datetime(created)?) {
        (Some(PyDatetime::Naive(now)), Some(PyDatetime::Naive(created))) => {
            Ok((now - created).as_seconds_f64())
        }
        _ => Err(FrappeError::internal(
            "Communication without a creation time",
        )),
    }
}

/// `msgprint(..., alert=True, indicator="red", raise_exception=1)`.
fn too_late(ctx: &mut Ctx, message: &str) -> FrappeError {
    let message = MsgPrint::new(message)
        .alert()
        .indicator("red")
        .raise(ExcType::ValidationError);
    ctx.throw_with(message)
}
