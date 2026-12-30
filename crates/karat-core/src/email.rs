//! `frappe.sendmail` (`frappe/email/__init__.py`) as a contract between crates (M6-D15): callers in `karat-auth`,
//! `karat-doc`, `karat-desk`, and `karat-cli` use this module; `karat_cli::registry()` installs the implementation
//! (`karat-email`, a top-level crate) through [`install`].

use crate::BoxFuture;
use crate::ctx::Ctx;
use crate::error::{ExcType, FrappeResult};
use serde_json::{Map, Value as Json};
use std::sync::{Arc, OnceLock};

/// `OutgoingEmailError` message if there is no outgoing account (`EmailAccount.find_outgoing(_raise_error=True)`).
pub const NO_OUTGOING: &str =
    "Please setup default outgoing Email Account from Tools > Email Account";

/// Arguments of `frappe.sendmail`. The defaults are the same as upstream: `delayed` and `add_css` on, `send_priority`
/// and `add_unsubscribe_link` 1. `print_letterhead`, `inline_images`, `email_read_tracker_url`, `auto_submitted`,
/// `x_priority`, and `email_headers` do not exist yet: nothing calls with them.
#[derive(Debug, Clone)]
pub struct SendMail {
    pub recipients: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    /// Empty, `Administrator`, or `Guest`: the default sender of the account.
    pub sender: Option<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    /// `content or message`.
    pub message: Option<String>,
    /// Name of a template in `templates/emails/` (without `.html`), rendered with `args`.
    pub template: Option<String>,
    /// Name of an Email Template. Its subject and body, rendered with `args`, replace `subject`, `message`, and
    /// `template`.
    pub email_template: Option<String>,
    pub args: Map<String, Json>,
    /// `"Title"` or `["Title", "colour"]`.
    pub header: Option<Json>,
    pub with_container: bool,
    /// The message is a complete HTML file, without `wrapper`.
    pub raw_html: bool,
    pub add_css: bool,
    /// Path of the wrapper template; default `templates/emails/standard.html`.
    pub wrapper: Option<String>,
    /// `false` = send now (also for `delayed=None`, e.g. `User.send_login_mail`).
    pub delayed: bool,
    pub now: bool,
    pub reference_doctype: Option<String>,
    pub reference_name: Option<String>,
    pub add_unsubscribe_link: bool,
    pub unsubscribe_message: Option<String>,
    pub unsubscribe_method: Option<String>,
    pub unsubscribe_params: Option<Json>,
    /// A descriptor (`fid`, `file_url`, or `print_format_attachment`: 1) is stored in the Email Queue and read when
    /// sending; `{fname, fcontent}` with text becomes part of the message directly.
    pub attachments: Vec<Json>,
    /// `header` or `footer`.
    pub expose_recipients: Option<String>,
    pub send_priority: i64,
    pub communication: Option<String>,
    pub is_notification: bool,
    pub queue_separately: bool,
    pub redact_message_after_send: bool,
    /// `Message-Id` header without `<>`; `None` = a new one is made and the email is marked as a notification.
    pub message_id: Option<String>,
    /// Name of the Communication being replied to; its `message_id` becomes `In-Reply-To`.
    pub in_reply_to: Option<String>,
    /// Request a read receipt for the sender (`Disposition-Notification-To`).
    pub read_receipt: bool,
    /// Not sent before this time.
    pub send_after: Option<String>,
}

impl Default for SendMail {
    fn default() -> Self {
        Self {
            recipients: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            sender: None,
            reply_to: None,
            subject: String::new(),
            message: None,
            template: None,
            email_template: None,
            args: Map::new(),
            header: None,
            with_container: false,
            raw_html: false,
            add_css: true,
            wrapper: None,
            delayed: true,
            now: false,
            reference_doctype: None,
            reference_name: None,
            add_unsubscribe_link: true,
            unsubscribe_message: None,
            unsubscribe_method: None,
            unsubscribe_params: None,
            attachments: Vec::new(),
            expose_recipients: None,
            send_priority: 1,
            communication: None,
            is_notification: false,
            queue_separately: false,
            redact_message_after_send: false,
            message_id: None,
            in_reply_to: None,
            read_receipt: false,
            send_after: None,
        }
    }
}

pub trait EmailSender: Send + Sync + 'static {
    /// Write the Email Queue (and send after commit if `now` or not `delayed`). `None` = no recipients.
    /// Without an outgoing account: `OutgoingEmailError`.
    fn sendmail<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        mail: SendMail,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>>;

    /// `EmailAccount.find_outgoing(_raise_error=False)` without matching arguments.
    fn has_outgoing<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<bool>>;
}

static SENDER: OnceLock<Arc<dyn EmailSender>> = OnceLock::new();

/// Install the implementation, once per process.
pub fn install(sender: Arc<dyn EmailSender>) -> Result<(), Arc<dyn EmailSender>> {
    SENDER.set(sender)
}

/// Only tests without `karat_cli::registry()` may reach `None`; it behaves like a site without an outgoing account.
fn sender() -> Option<&'static Arc<dyn EmailSender>> {
    let sender = SENDER.get();
    if sender.is_none() {
        tracing::error!("the email sender is not installed (karat_core::email::install)");
    }
    sender
}

/// `frappe.sendmail(...)`: name of the Email Queue.
pub async fn sendmail(ctx: &mut Ctx, mail: SendMail) -> FrappeResult<Option<String>> {
    match sender() {
        Some(sender) => sender.sendmail(ctx, mail).await,
        None => Err(ctx.throw(ExcType::OutgoingEmailError, NO_OUTGOING)),
    }
}

pub async fn has_outgoing(ctx: &mut Ctx) -> FrappeResult<bool> {
    match sender() {
        Some(sender) => sender.has_outgoing(ctx).await,
        None => Ok(false),
    }
}
