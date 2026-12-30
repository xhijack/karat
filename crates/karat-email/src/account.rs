//! The outgoing side of Email Account: `frappe/email/doctype/email_account/email_account.py` and
//! `frappe/core/doctype/user/user.py:ask_pass_update`.
//!
//! - The controller (`autoname`, `validate`, `before_save`, `on_update`, `on_trash`) and its methods.
//! - [`find_outgoing`]: the account that sends one email; [`Outgoing::smtp_config`] gives its session settings.
//! - Incoming accounts, OAuth, and Frappe Mail are answered with D-4 before the first write (S-DOC-25).

use crate::account_smtp::{SmtpConfig, TIMEOUT, VALIDATE_TIMEOUT, connect};
use crate::builder::Account;
use crate::mime::{formataddr, parse_addr};
use karat_core::email::NO_OUTGOING;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_doc::controller::{ControllerRegistry, DocController, DocMethod, Event};
use karat_doc::validators::{attribute_error, validate_email_address};
use karat_doc::{DocState, child, lifecycle, load, num, password, pyval};
use karat_http::registry::{Args, MethodResult, MethodSpec, Param, ParamType, Registry};
use karat_perm::check::HasPerm;
use karat_perm::errors::has_permission_or_throw;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;
use std::time::Duration;

const DOCTYPE: &str = "Email Account";
/// `email_oauth.py:FRAPPE_CLOUD_RELAY`.
const FRAPPE_CLOUD_RELAY: &str = "frappe-cloud-relay:";
/// `email_domain.py:EMAIL_DOMAIN_FIELDS`.
const EMAIL_DOMAIN_FIELDS: [&str; 11] = [
    "email_server",
    "use_imap",
    "use_ssl",
    "use_starttls",
    "use_tls",
    "attachment_limit",
    "smtp_server",
    "smtp_port",
    "use_ssl_for_outgoing",
    "append_emails_to_sent_folder",
    "incoming_port",
];

const EVENTS: &[Event] = &[
    Event::Autoname,
    Event::Validate,
    Event::BeforeSave,
    Event::OnUpdate,
    Event::OnTrash,
    Event::AfterDelete,
];
const METHODS: &[(&str, DocMethod)] = &[
    ("get_domain_values", get_domain_values),
    (
        "validate_frappe_mail_settings",
        validate_frappe_mail_settings,
    ),
];

struct EmailAccountController;

pub fn register_controller(reg: &mut ControllerRegistry) {
    reg.port(DOCTYPE, Arc::new(EmailAccountController));
}

pub fn register(reg: &mut Registry) {
    reg.method(
        MethodSpec::new(
            "frappe.email.doctype.email_account.email_account.set_email_password",
            set_email_password,
        )
        .params(&[
            Param::required("email_account", ParamType::Str),
            Param::required("password", ParamType::Str),
        ]),
    );
}

fn get(doc: &Document, field: &str) -> Value {
    doc.get(field).cloned().unwrap_or(Value::Null)
}

fn text(doc: &Document, field: &str) -> String {
    pyval::cstr(&get(doc, field))
}

fn on(doc: &Document, field: &str) -> bool {
    pyval::truthy(&get(doc, field))
}

/// `x or 0`.
fn or_zero(value: Value) -> Value {
    if pyval::truthy(&value) {
        value
    } else {
        Value::Int(0)
    }
}

impl DocController for EmailAccountController {
    fn events(&self) -> &'static [Event] {
        EVENTS
    }

    fn methods(&self) -> &'static [(&'static str, DocMethod)] {
        METHODS
    }

    fn method_params(&self, method: &str) -> Option<&'static [&'static str]> {
        match method {
            "get_domain_values" => Some(&["domain"]),
            "validate_frappe_mail_settings" => Some(&[]),
            _ => None,
        }
    }

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        st: &'a mut DocState,
        ev: Event,
    ) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async move {
            match ev {
                Event::Autoname => autoname(&mut st.doc)?,
                Event::Validate => validate(ctx, st).await?,
                Event::BeforeSave => before_save(ctx, st).await?,
                Event::OnUpdate => on_update(ctx, st).await?,
                Event::OnTrash => on_trash(ctx, st).await?,
                // `after_delete` is only `delete_relay_app`, which `on_trash` has already checked.
                _ => {}
            }
            Ok(None)
        })
    }
}

fn autoname(doc: &mut Document) -> FrappeResult<()> {
    if !on(doc, "email_account_name") {
        let email = get(doc, "email_id");
        if pyval::py_type_name(&email) != "str" {
            return Err(attribute_error(&email, "split"));
        }
        let email = pyval::cstr(&email);
        let local = email.split('@').next().unwrap_or_default();
        let name = title(&local.replace(['_', '.', '-'], " "));
        doc.set("email_account_name", Value::Str(name));
    }
    doc.set("name", get(doc, "email_account_name"));
    Ok(())
}

/// `str.title()`.
fn title(text: &str) -> String {
    let mut out = String::new();
    let mut in_word = false;
    for c in text.chars() {
        if in_word {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        in_word = c.is_alphabetic();
    }
    out
}

/// `validate` (147-228).
async fn validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let doc = &mut st.doc;
    if on(doc, "email_id") {
        validate_email_address(&text(doc, "email_id"))?;
    }
    if !on(doc, "login_id_is_different") {
        doc.set("login_id", Value::Null);
    } else if !on(doc, "login_id") {
        return Err(ctx.throw(ExcType::ValidationError, "Login Id is required"));
    }
    if text(doc, "service") == "Sendgrid" {
        doc.set("login_id", Value::from("apikey"));
    }
    refuse_unported(doc)?;
    if on(doc, "enable_incoming") {
        // STUB S-DOC-25: incoming Email Account (POP3/IMAP) (M7).
        return Err(FrappeError::not_implemented("Incoming Email Account"));
    }
    // `delete_relay_app` is called by `before_save`; rejected here so that the password is not sent to the SMTP server
    // first.
    if let Some(before) = st.get_doc_before_save().map(|d| get(d, "connected_app"))
        && !pyval::py_eq(&before, &get(&st.doc, "connected_app"))
    {
        refuse_relay_app(ctx, before, get(&st.doc, "name")).await?;
    }
    let doc = &mut st.doc;
    if ctx.flags.in_patch {
        return Ok(());
    }
    let starttls = on(doc, "use_imap") && on(doc, "use_starttls") && !on(doc, "use_ssl");
    doc.set("use_starttls", Value::Int(i64::from(starttls)));

    let outgoing = on(doc, "enable_outgoing");
    if ctx.flags.in_install.is_none() && !on(doc, "awaiting_password") {
        let local = ["127.0.0.1", "localhost"].contains(&text(doc, "smtp_server").as_str());
        if on(doc, "password") || local {
            if outgoing {
                validate_smtp_conn(ctx, doc).await?;
            }
        } else if outgoing && !on(doc, "no_smtp_authentication") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                "Password is required or select Awaiting Password",
            ));
        }
    }

    let doc = &mut st.doc;
    if on(doc, "notify_if_unreplied") {
        if !on(doc, "send_notification_to") {
            let label = st.metas.parent.label("send_notification_to");
            let label = label.unwrap_or_default();
            return Err(ctx.throw(ExcType::ValidationError, format!("{label} is mandatory")));
        }
        let emails = text(doc, "send_notification_to").replace(',', "\n");
        doc.set("send_notification_to", Value::Str(emails.clone()));
        for email in emails.split('\n').map(str::trim).filter(|e| !e.is_empty()) {
            validate_email_address(email)?;
        }
    }
    if outgoing {
        for row in doc.children.get("reply_to_addresses").into_iter().flatten() {
            if !on(row, "email") {
                return Err(ctx.throw(ExcType::ValidationError, "Reply To email is required"));
            }
            validate_email_address(&text(row, "email"))?;
        }
    }
    Ok(())
}

/// Login methods that are not ported yet.
fn refuse_unported(doc: &Document) -> FrappeResult<()> {
    if text(doc, "service") == "Frappe Mail" {
        // STUB S-DOC-25: Email Account Frappe Mail (`frappe/frappeclient.py:FrappeMail`) (M7).
        return Err(FrappeError::not_implemented("Email Account Frappe Mail"));
    }
    if text(doc, "auth_method") == "OAuth" {
        // STUB S-DOC-25: Email Account with OAuth (Connected App, Token Cache) (M7).
        return Err(FrappeError::not_implemented("Email Account OAuth"));
    }
    Ok(())
}

/// `validate_smtp_conn` and `validate_dsn`.
async fn validate_smtp_conn(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    if !on(doc, "smtp_server") {
        return Err(ctx.throw(ExcType::ValidationError, "SMTP Server is required"));
    }
    let config = smtp_config(ctx, doc, VALIDATE_TIMEOUT).await?;
    let session = connect(ctx, &config).await?;
    if on(doc, "dsn_notify_type") && session.extension("DSN").is_none() {
        doc.set("dsn_notify_type", Value::Null);
        ctx.msgprint(MsgPrint::new(
            "The configured SMTP server does not support DSN (Delivery Status Notification).",
        ))?;
    }
    session.quit().await;
    Ok(())
}

async fn before_save(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let mut messages = Vec::new();
    for (direction, defaults) in [
        ("Incoming", "default_incoming"),
        ("Outgoing", "default_outgoing"),
    ] {
        let enable = format!("enable_{}", direction.to_ascii_lowercase());
        if !on(&st.doc, &enable) && on(&st.doc, defaults) {
            st.doc.set(defaults, Value::Int(0));
            messages.push(Json::String(format!(
                "<strong>Default {direction}</strong> has been disabled. It can only be enabled if \
                 <strong>Enable {direction}</strong> is checked."
            )));
        }
    }
    let message = match messages.len() {
        0 => None,
        1 => messages.pop().map(MsgPrint::with_value),
        _ => Some(MsgPrint::with_value(Json::Array(messages)).as_list_value(json!(1))),
    };
    if let Some(message) = message {
        ctx.msgprint(message.indicator("orange").title("Defaults Updated"))?;
    }
    Ok(())
}

/// A `delete_relay_app` (`email_oauth.py:412-422`) that would delete a Connected App: rejected before the first write.
async fn refuse_relay_app(ctx: &mut Ctx, app: Value, account: Value) -> FrappeResult<()> {
    if !pyval::truthy(&app) {
        return Ok(());
    }
    let found = karat_db::sql(
        &mut ctx.db,
        "SELECT 1 AS x FROM `tabConnected App` a WHERE a.`name` = ? AND a.`token_uri` LIKE CONCAT(?, '%') \
         AND NOT EXISTS (SELECT 1 FROM `tabEmail Account` e WHERE e.`connected_app` = a.`name` AND e.`name` != ?)",
        &[app, Value::from(FRAPPE_CLOUD_RELAY), account],
    )
    .await?;
    if found.is_empty() {
        return Ok(());
    }
    // STUB S-DOC-25: deleting the Connected App created by Frappe Cloud and its Token Cache (`delete_relay_app`) (M7).
    Err(FrappeError::not_implemented(
        "delete the Frappe Cloud Connected App of an Email Account",
    ))
}

async fn on_update(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let doc = &st.doc;
    // `check_automatic_linking_email_account`: incoming accounts never get here.
    if on(doc, "enable_automatic_linking") {
        return Err(ctx.throw(
            ExcType::ValidationError,
            "Automatic Linking can be activated only if Incoming is enabled.",
        ));
    }
    for field in ["default_incoming", "default_outgoing"] {
        if on(doc, field) {
            let now = karat_doc::defaults::now_str(ctx)?;
            karat_db::execute(
                &mut ctx.db,
                &format!(
                    "UPDATE `tabEmail Account` SET `{field}` = 0, `modified` = ?, `modified_by` = ? \
                     WHERE `{field}` = 1 AND `name` != ?"
                ),
                &[Value::Str(now), Value::from(ctx.user.as_str()), get(doc, "name")],
            )
            .await?;
        }
    }
    setup_user_email_inbox(ctx, doc).await
}

/// `setup_user_email_inbox` (1078-1136) for Basic accounts (`used_oauth` 0).
async fn setup_user_email_inbox(ctx: &mut Ctx, account: &Document) -> FrappeResult<()> {
    let name = get(account, "name");
    let email = get(account, "email_id");
    if !pyval::truthy(&name) || !pyval::truthy(&email) {
        return Ok(());
    }
    let awaiting = or_zero(get(account, "awaiting_password"));
    let outgoing = or_zero(get(account, "enable_outgoing"));
    let users = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `email` = ? ORDER BY `creation` DESC",
        std::slice::from_ref(&email),
    )
    .await?;
    if users.is_empty() {
        return Ok(());
    }
    let mut existing = false;
    let mut names = Vec::new();
    for user in &users {
        let user = user.get("name").cloned().unwrap_or(Value::Null);
        names.push(format!("<strong>{}</strong>", pyval::cstr(&user)));
        let inbox = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabUser Email` WHERE `email_account` = ? AND `parent` = ? LIMIT 1",
            &[name.clone(), user.clone()],
        )
        .await?;
        if !inbox.is_empty() {
            existing = true;
            continue;
        }
        let mut user = load_user(ctx, &user).await?;
        let row = json!({
            "email_id": email.to_json(),
            "email_account": name.to_json(),
            "awaiting_password": awaiting.to_json(),
            "used_oauth": 0,
            "enable_outgoing": outgoing.to_json(),
        });
        let metas = user.metas.clone();
        child::append(&mut user.doc, &metas, "user_emails", Value::Json(row))?;
        Box::pin(lifecycle::save(ctx, &mut user)).await?;
    }
    if existing {
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabUser Email` SET `awaiting_password` = ?, `enable_outgoing` = ?, `used_oauth` = 0 \
             WHERE `email_account` = ?",
            &[awaiting, outgoing, name],
        )
        .await?;
    } else {
        ctx.msgprint(MsgPrint::new(format!(
            "Enabled email inbox for user {}",
            names.join(" and ")
        )))?;
    }
    karat_doc::user::validate::ask_pass_update(ctx).await
}

/// `frappe.get_doc("User", name)`, to be saved with `ignore_permissions=True`.
async fn load_user(ctx: &mut Ctx, name: &Value) -> FrappeResult<DocState> {
    let Some(loaded) = load::get_doc_by(ctx, "User", name, false).await? else {
        return Err(load::not_found(ctx, "User", &pyval::cstr(name)));
    };
    let mut user = DocState::from_loaded(loaded.doc, loaded.metas);
    user.flags.ignore_permissions = true;
    Ok(user)
}

async fn on_trash(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let name = get(&st.doc, "name");
    refuse_relay_app(ctx, get(&st.doc, "connected_app"), name.clone()).await?;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabCommunication` SET `email_account` = '' WHERE `email_account` = ?",
        std::slice::from_ref(&name),
    )
    .await?;
    // `remove_user_email_inbox` (1139-1157).
    let users = karat_db::sql(
        &mut ctx.db,
        "SELECT `parent` FROM `tabUser Email` WHERE `email_account` = ? ORDER BY `creation` DESC",
        std::slice::from_ref(&name),
    )
    .await?;
    for row in users {
        let parent = row.get("parent").cloned().unwrap_or(Value::Null);
        let mut user = load_user(ctx, &parent).await?;
        let rows = user.doc.children.get("user_emails").into_iter().flatten();
        let mine: Vec<String> = rows
            .filter(|r| pyval::py_eq(&get(r, "email_account"), &name))
            .map(|r| text(r, "name"))
            .collect();
        for row in mine {
            child::remove(&mut user.doc, "user_emails", &row);
        }
        Box::pin(lifecycle::save(ctx, &mut user)).await?;
    }
    Ok(())
}

/// `get_domain_values(domain: str)`.
fn get_domain_values<'a>(
    ctx: &'a mut Ctx,
    _st: &'a mut DocState,
    args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        let domain = match args.get("domain") {
            Some(Json::String(domain)) => domain,
            Some(other) => {
                return Err(FrappeError::new(
                    ExcType::FrappeTypeError,
                    format!(
                        "Argument 'domain' in 'frappe.email.doctype.email_account.email_account.EmailAccount.\
                         get_domain_values' should be of type 'str' but got '{}' instead.",
                        karat_db::query::py::type_name(other)
                    ),
                ));
            }
            None => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "EmailAccount.get_domain_values() missing 1 required positional argument: 'domain'",
                ));
            }
        };
        has_permission_or_throw(ctx, HasPerm::new("Email Domain", "read").name(domain)).await?;
        let columns = EMAIL_DOMAIN_FIELDS.map(|f| format!("`{f}`")).join(", ");
        let rows = karat_db::sql(
            &mut ctx.db,
            &format!("SELECT {columns} FROM `tabEmail Domain` WHERE `name` = ? LIMIT 1"),
            &[Value::from(domain.as_str())],
        )
        .await?;
        Ok(rows.first().map(|row| {
            let value = |f: &str| row.get(f).map_or(Json::Null, Value::to_json);
            EMAIL_DOMAIN_FIELDS
                .iter()
                .map(|f| ((*f).to_owned(), value(f)))
                .collect::<Map<_, _>>()
                .into()
        }))
    })
}

/// `validate_frappe_mail_settings()`: no effect for other services.
fn validate_frappe_mail_settings<'a>(
    _ctx: &'a mut Ctx,
    st: &'a mut DocState,
    _args: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        if text(&st.doc, "service") == "Frappe Mail" {
            refuse_unported(&st.doc)?;
        }
        Ok(None)
    })
}

/// `@frappe.whitelist() def set_email_password(email_account: str, password: str)`.
fn set_email_password<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let name = args.str("email_account").unwrap_or_default().to_owned();
        has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "write").name(&name)).await?;
        let Some(loaded) =
            load::get_doc_by(ctx, DOCTYPE, &Value::from(name.as_str()), false).await?
        else {
            return Err(load::not_found(ctx, DOCTYPE, &name));
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        if on(&st.doc, "awaiting_password") && text(&st.doc, "auth_method") != "OAuth" {
            st.doc.set("awaiting_password", Value::Int(0));
            let password = args.str("password").unwrap_or_default();
            st.doc.set("password", Value::from(password));
            st.flags.ignore_permissions = true;
            match lifecycle::save(ctx, &mut st).await {
                Ok(()) => {}
                Err(mut e) => {
                    ctx.absorb_pending_message(&mut e);
                    if e.exc == ExcType::NotImplementedError {
                        return Err(e);
                    }
                    ctx.db.rollback_and_chain().await?;
                    ctx.flush_after_commit().await;
                    return Ok(Some(Json::Bool(false)));
                }
            }
        }
        Ok(Some(Json::Bool(true)))
    })
}

/// The outgoing account that was found. Without `Debug`: an account from `site_config` carries its password in `doc`.
#[derive(Clone)]
pub struct Outgoing {
    /// The columns the message builder reads.
    pub account: Account,
    pub track_email_status: bool,
    /// `append_email_to_sent_folder` will copy the email to an IMAP folder: `append_emails_to_sent_folder` on an
    /// account that is also an incoming IMAP account.
    pub append_to_sent_folder: bool,
    /// Emails from the composer contain the link "Leave this conversation".
    pub send_unsubscribe_message: bool,
    /// `get_signature(email_account)`; empty when it is not used.
    pub signature: String,
    doc: Document,
}

impl Outgoing {
    /// `sendmail_config()`, for [`connect`]. Separate from the account lookup because it decrypts the password (its
    /// error only appears when sending, as upstream) and so that the DB transaction can be closed before the SMTP
    /// session is opened. Frappe Mail and OAuth: D-4 (S-DOC-25).
    pub async fn smtp_config(&self, ctx: &mut Ctx) -> FrappeResult<SmtpConfig> {
        refuse_unported(&self.doc)?;
        smtp_config(ctx, &self.doc, TIMEOUT).await
    }
}

async fn smtp_config(ctx: &mut Ctx, doc: &Document, timeout: Duration) -> FrappeResult<SmtpConfig> {
    let password =
        password::get_password(ctx, doc, "password", !on(doc, "no_smtp_authentication")).await?;
    let login = if on(doc, "login_id") {
        "login_id"
    } else {
        "email_id"
    };
    Ok(SmtpConfig {
        account: text(doc, "name"),
        server: text(doc, "smtp_server"),
        port: num::cint(&get(doc, "smtp_port")),
        login: text(doc, login),
        password,
        use_ssl: num::cint(&get(doc, "use_ssl_for_outgoing")) != 0,
        use_tls: num::cint(&get(doc, "use_tls")) != 0,
        ehlo_after_auth: !ctx.site.config.truthy("smtp_no_ehlo_after_auth"),
        dsn_notify: optional(doc, "dsn_notify_type"),
        timeout,
    })
}

/// `EmailAccount.find_outgoing(match_by_email, match_by_doctype)`.
pub async fn find_outgoing(
    ctx: &mut Ctx,
    match_by_doctype: Option<&str>,
    match_by_email: Option<&str>,
) -> FrappeResult<Option<Outgoing>> {
    // An empty (unreadable) address never matches an account with an empty `email_id`.
    let email = match_by_email.map(|e| parse_addr(e).1).unwrap_or_default();
    if !email.is_empty() {
        let filter = "`enable_outgoing` = 1 AND `email_id` = ?";
        if let Some(found) = find_one(ctx, filter, &[Value::Str(email)]).await? {
            return Ok(Some(found));
        }
    }
    if let Some(doctype) = match_by_doctype.filter(|d| !d.is_empty()) {
        let filter = "`enable_outgoing` = 1 AND `enable_incoming` = 1 AND `append_to` = ?";
        if let Some(found) = find_one(ctx, filter, &[Value::from(doctype)]).await? {
            return Ok(Some(found));
        }
    }
    if let Some(found) =
        find_one(ctx, "`enable_outgoing` = 1 AND `default_outgoing` = 1", &[]).await?
    {
        return Ok(Some(found));
    }
    let record = if ctx.site.config.truthy("mail_server") {
        site_config_record(ctx)
    } else if crate::queue_send::are_emails_muted(ctx) {
        vec![
            ("name", Value::from("Notifications")),
            ("email_id", Value::from("notifications@example.com")),
        ]
    } else {
        return Ok(None);
    };
    // `from_record`: `new_doc` then `update`.
    let mut doc = DocState::new_doc(ctx, DOCTYPE).await?.doc;
    for (field, value) in record {
        doc.set(field, value);
    }
    let in_db = find_name(ctx, "`name` = ?", &[get(&doc, "name")])
        .await?
        .is_some();
    Ok(Some(from_doc(doc, in_db)))
}

/// `EmailAccount.find_incoming(match_by_email, match_by_doctype)`: the address of the account that receives replies.
/// Incoming accounts only exist on sites that come from Frappe (S-DOC-25).
pub async fn find_incoming(
    ctx: &mut Ctx,
    match_by_doctype: Option<&str>,
    match_by_email: &str,
) -> FrappeResult<Option<String>> {
    for (filter, value) in [
        ("`default_incoming` = 1", None),
        ("`email_id` = ?", Some(match_by_email)),
        ("`append_to` = ?", match_by_doctype),
    ] {
        if value == Some("") || (value.is_none() && filter.contains('?')) {
            continue;
        }
        let params: Vec<Value> = value.map(Value::from).into_iter().collect();
        let sql = format!(
            "SELECT `email_id` FROM `tabEmail Account` WHERE `enable_incoming` = 1 AND {filter} \
             ORDER BY `creation` DESC LIMIT 1"
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, &params).await?;
        if let Some(row) = rows.first() {
            return Ok(row
                .get("email_id")
                .map(pyval::cstr)
                .filter(|e| !e.is_empty()));
        }
    }
    Ok(None)
}

/// `find_outgoing(..., _raise_error=True)`.
pub async fn outgoing(
    ctx: &mut Ctx,
    match_by_doctype: Option<&str>,
    match_by_email: Option<&str>,
) -> FrappeResult<Outgoing> {
    match find_outgoing(ctx, match_by_doctype, match_by_email).await? {
        Some(found) => Ok(found),
        None => Err(ctx.throw(ExcType::OutgoingEmailError, NO_OUTGOING)),
    }
}

/// `frappe.get_doc("Email Account", name)` (`Email Queue.email_account`).
pub async fn outgoing_by_name(ctx: &mut Ctx, name: &str) -> FrappeResult<Outgoing> {
    match load::get_doc_by(ctx, DOCTYPE, &Value::from(name), false).await? {
        Some(loaded) => Ok(from_doc(loaded.doc, true)),
        None => Err(load::not_found(ctx, DOCTYPE, name)),
    }
}

async fn find_name(ctx: &mut Ctx, filter: &str, params: &[Value]) -> FrappeResult<Option<String>> {
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!(
            "SELECT `name` FROM `tabEmail Account` WHERE {filter} ORDER BY `creation` DESC LIMIT 1"
        ),
        params,
    )
    .await?;
    Ok(rows.first().and_then(|r| r.get("name")).map(pyval::cstr))
}

async fn find_one(ctx: &mut Ctx, filter: &str, params: &[Value]) -> FrappeResult<Option<Outgoing>> {
    match find_name(ctx, filter, params).await? {
        Some(name) => outgoing_by_name(ctx, &name).await.map(Some),
        None => Ok(None),
    }
}

/// `get_account_details_from_site_config`.
fn site_config_record(ctx: &Ctx) -> Vec<(&'static str, Value)> {
    let config = &ctx.site.config;
    let first = |keys: &[&str]| {
        let key = keys.iter().find(|k| config.truthy(k));
        key.and_then(|k| config.get(k)).map(pyval::from_json)
    };
    let or = |keys: &[&str], default: Value| first(keys).unwrap_or(default);
    vec![
        ("smtp_server", or(&["mail_server"], Value::Null)),
        ("smtp_port", or(&["mail_port"], Value::Null)),
        ("use_tls", or(&["use_tls", "mail_login"], Value::Null)),
        ("use_ssl_for_outgoing", or(&["use_ssl"], Value::Null)),
        ("login_id", or(&["mail_login"], Value::Null)),
        (
            "email_id",
            or(
                &["auto_email_id", "mail_login"],
                Value::from("notifications@example.com"),
            ),
        ),
        ("password", or(&["mail_password"], Value::Null)),
        (
            "always_use_account_email_id_as_sender",
            or(&["always_use_account_email_id_as_sender"], Value::Int(0)),
        ),
        (
            "always_use_account_name_as_sender_name",
            or(&["always_use_account_name_as_sender_name"], Value::Int(0)),
        ),
        ("name", or(&["email_sender_name"], Value::from("Frappe"))),
        ("auth_method", Value::from("Basic")),
        (
            "no_smtp_authentication",
            or(&["disable_mail_smtp_authentication"], Value::Int(0)),
        ),
    ]
}

fn optional(doc: &Document, field: &str) -> Option<String> {
    Some(text(doc, field)).filter(|t| !t.is_empty())
}

fn from_doc(doc: Document, in_db: bool) -> Outgoing {
    let name = text(&doc, "name");
    let email_id = text(&doc, "email_id");
    let replies = doc.children.get("reply_to_addresses").into_iter().flatten();
    let account = Account {
        default_sender: formataddr(&name, &email_id),
        name,
        email_id,
        in_db,
        always_bcc: optional(&doc, "always_bcc"),
        add_reply_to_header: on(&doc, "add_reply_to_header"),
        reply_to_addresses: replies
            .map(|r| (text(r, "_name"), text(r, "email")))
            .collect(),
        add_x_original_from: on(&doc, "add_x_original_from"),
        always_use_account_email_id_as_sender: on(&doc, "always_use_account_email_id_as_sender"),
        always_use_account_name_as_sender_name: on(&doc, "always_use_account_name_as_sender_name"),
        footer: optional(&doc, "footer"),
        brand_logo: optional(&doc, "brand_logo"),
    };
    Outgoing {
        account,
        track_email_status: on(&doc, "track_email_status"),
        append_to_sent_folder: [
            "append_emails_to_sent_folder",
            "enable_incoming",
            "use_imap",
        ]
        .iter()
        .all(|f| on(&doc, f)),
        send_unsubscribe_message: on(&doc, "send_unsubscribe_message"),
        signature: match (on(&doc, "add_signature"), optional(&doc, "signature")) {
            (true, Some(signature)) => format!("<br>{signature}"),
            _ => String::new(),
        },
        doc,
    }
}
