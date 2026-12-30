//! `email_queue.py:QueueBuilder` without a DB: from [`SendMail`] to the column values of Email Queue.

use crate::header;
use crate::html::{Message, expand_relative_urls};
use crate::mime::{Attachment, attachment_part, formataddr, multipart, parse_addr, text_part};
use karat_core::email::SendMail;
use karat_core::html::{html_to_plain_text, unescape_html};
use karat_core::json::py_json_dumps;
use karat_core::limits::{EMAIL_EMBED_BYTES, EMAIL_EMBED_PATHS};
use karat_core::pystr::{is_py_space, splitlines};
use karat_core::{ExcType, FrappeError, FrappeResult};
use karat_doc::file::store::{SiteFiles, normpath};
use karat_doc::validators::{
    escape_html, frappe_strip, parseaddr, urlparse, validate_email_address,
};
use karat_http::ServerPaths;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use time::{OffsetDateTime, UtcOffset};

/// `frappe.STANDARD_USERS`.
const STANDARD_USERS: [&str; 2] = ["Administrator", "Guest"];
/// `frappe.db.VARCHAR_LEN`.
const VARCHAR_LEN: usize = 140;
/// Linux `PATH_MAX`: a longer path cannot be opened.
const PATH_MAX: usize = 4096;

/// The Email Account columns that `QueueBuilder` and `EMail` read; filled by `find_outgoing`.
#[derive(Debug, Clone, Default)]
pub struct Account {
    pub name: String,
    pub email_id: String,
    /// `EmailAccount.default_sender` (`formataddr((name, email_id))`).
    pub default_sender: String,
    /// `is_exists_in_db()`: `false` for accounts from `site_config` and the `mute_emails` account.
    pub in_db: bool,
    pub always_bcc: Option<String>,
    pub add_reply_to_header: bool,
    /// The `reply_to_addresses` rows: (`_name`, `email`).
    pub reply_to_addresses: Vec<(String, String)>,
    pub add_x_original_from: bool,
    pub always_use_account_email_id_as_sender: bool,
    pub always_use_account_name_as_sender_name: bool,
    pub footer: Option<String>,
    pub brand_logo: Option<String>,
}

/// Site values read while the message is built.
#[derive(Debug, Clone, Default)]
pub struct Site {
    /// `frappe.local.site` (domain `Message-Id`).
    pub name: String,
    /// `get_url()`.
    pub url: String,
    /// Website Settings `app_logo`.
    pub app_logo: Option<String>,
    /// `get_brand_name()`: Website Settings, then System Settings `app_name`.
    pub app_name: Option<String>,
    /// Default `email_footer_address`.
    pub footer_address: Option<String>,
    /// `default_mail_footer` (app hook) unless the default `disable_standard_email_footer` is on.
    pub default_mail_footer: Vec<String>,
}

/// Unique recipients per list (`QueueBuilder.recipients`, `cc`, `bcc`), in order of appearance.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipients {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    /// Addresses that [`Self::without`] filtered out.
    excluded: HashSet<String>,
}

impl Recipients {
    pub fn new(mail: &SendMail) -> Self {
        Self {
            to: unique(&mail.recipients),
            cc: unique(&mail.cc),
            bcc: unique(&mail.bcc),
            excluded: HashSet::new(),
        }
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.to.iter().chain(&self.cc).chain(&self.bcc)
    }

    /// `extract_email_id` of all recipients, to look up in Email Unsubscribe.
    pub fn email_ids(&self) -> Vec<String> {
        unique(self.all().map(|mail| parse_addr(mail).1))
    }

    /// `final_recipients`/`final_cc`/`final_bcc`: without `unsubscribed` addresses and without the domain `.invalid`.
    pub fn without(mut self, unsubscribed: &[String]) -> Self {
        let mut invalid = self.email_ids();
        invalid.retain(|id| id.to_lowercase().ends_with(".invalid"));
        self.excluded.extend(invalid);
        self.excluded.extend(unsubscribed.iter().cloned());
        for list in [&mut self.to, &mut self.cc, &mut self.bcc] {
            list.retain(|mail| !self.excluded.contains(&parse_addr(mail).1));
        }
        self
    }

    /// Add the account's `always_bcc`, unless [`Self::without`] filtered out its address. [`build`] does this itself;
    /// otherwise it is only for `queue_separately`, which splits the recipients before their message is built.
    pub fn add_always_bcc(&mut self, account: &Account) {
        let bcc = account.always_bcc.iter();
        let bcc = bcc.filter(|mail| !self.excluded.contains(&parse_addr(mail).1));
        self.bcc = unique(self.bcc.iter().chain(bcc));
    }

    pub fn is_empty(&self) -> bool {
        self.to.is_empty() && self.cc.is_empty() && self.bcc.is_empty()
    }
}

/// `_get_emails_list`, in order of appearance (upstream: `set` order).
fn unique(emails: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    let mut seen = HashSet::new();
    let emails = emails.into_iter().map(|email| email.as_ref().to_owned());
    emails
        .filter(|email| !email.is_empty() && seen.insert(email.clone()))
        .collect()
}

/// The Email Queue column values that `QueueBuilder.as_dict` computes; other columns are copied from [`SendMail`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    /// The complete MIME message (CRLF) with placeholders per recipient.
    pub message: String,
    /// Without `<>`.
    pub message_id: String,
    pub sender: String,
    pub show_as_cc: String,
    /// JSON of the attachment descriptors.
    pub attachments: String,
    /// Email Queue Recipient when not `queue_separately`.
    pub recipients: Vec<String>,
}

/// Conversation headers from `set_thread_headers`; empty if there are none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Thread {
    pub in_reply_to: String,
    pub references: String,
}

/// `QueueBuilder.as_dict`. `recipients` is already filtered ([`Recipients::without`]). An invalid address:
/// `InvalidEmailAddressError` (upstream records it as an Error Log and creates no queue entry). A value that cannot
/// become a header: `ValueError`, also raised upstream.
pub fn build(
    mail: &SendMail,
    recipients: &Recipients,
    account: &Account,
    site: &Site,
    message: &Message<'_>,
    thread: &Thread,
    now: OffsetDateTime,
) -> FrappeResult<Queued> {
    let mut recipients = recipients.clone();
    recipients.add_always_bcc(account);
    let (html, text) = content(mail, account, site, message)?;
    let envelope = Envelope::new(mail, account, &recipients)?;
    let message_id = match mail.message_id.clone().filter(|id| !id.is_empty()) {
        Some(id) => id,
        None => message_id(&site.name, now)?,
    };
    let headers = headers(mail, &envelope, site, &message_id, thread, now)?;

    let html_part = html_part(&html, message.templates.paths, &site.name)?;
    let alternative = [text_part("plain", &text), html_part];
    let mut parts = vec![multipart("alternative", &boundary()?, "", &alternative)];
    for file in &mail.attachments {
        let content = match file.get("fcontent") {
            None | Some(Json::Null) => continue,
            Some(Json::String(content)) => content.clone().into_bytes(),
            Some(_) => {
                return Err(FrappeError::internal(
                    "email attachment: fcontent is not text",
                ));
            }
        };
        let name = file.get("fname").and_then(Json::as_str).unwrap_or_default();
        parts.push(attachment_part(&Attachment {
            name: name.to_owned(),
            content,
            content_id: None,
        }));
    }
    Ok(Queued {
        message: multipart("mixed", &boundary()?, &headers, &parts),
        message_id,
        sender: envelope.sender,
        show_as_cc: recipients.cc.join(","),
        attachments: py_json_dumps(&descriptors(&mail.attachments)),
        recipients: unique(recipients.all()),
    })
}

/// `email_html_content` and `email_text_content`.
fn content(
    mail: &SendMail,
    account: &Account,
    site: &Site,
    message: &Message<'_>,
) -> FrappeResult<(String, String)> {
    let unsubscribe = unsubscribe_message(mail);
    let link = unsubscribe.as_ref().map(|(html, _)| html.as_str());
    let html = message
        .templates
        .formatted(mail, &message.html, account, site, link)?;
    let mut text = match message.text.as_ref().filter(|text| !text.is_empty()) {
        Some(text) => text.clone(),
        None => html_to_plain_text(&html, "email-unsubscribe", is_web_url)?
            .unwrap_or_else(|| "See html attachment".to_owned()),
    };
    if let Some((_, link)) = &unsubscribe {
        text.push_str(link);
    }
    if html.contains("<!--email_open_check-->") {
        text.push_str("\n<!--email_open_check_text-->\n");
    }
    Ok((html, expand_relative_urls(&text, &site.url)))
}

/// `core/utils.py:_is_web_url` after empty values and `#...` are filtered out; `None` = `ValueError`.
pub(crate) fn is_web_url(url: &str) -> Option<bool> {
    let scheme = urlparse(url).ok()?.scheme;
    Some(!["cid", "data", "javascript", "mailto", "tel"].contains(&scheme.as_str()))
}

/// `QueueBuilder.unsubscribe_message` and `queue.py:get_unsubscribe_message`: HTML and text.
fn unsubscribe_message(mail: &SendMail) -> Option<(String, String)> {
    let doctype = mail
        .reference_doctype
        .as_deref()
        .filter(|d| !d.is_empty())?;
    let message = mail
        .unsubscribe_message
        .as_deref()
        .filter(|m| !m.is_empty());
    if !mail.add_unsubscribe_link || (message.is_none() && doctype != "Newsletter") {
        return None;
    }
    let message = message.unwrap_or("Unsubscribe");
    let link = format!("<a href=\"<!--unsubscribe_url-->\" target=\"_blank\">{message}</a>");
    let html = format!(
        "<div class=\"email-unsubscribe\">\n\t\t\t<!--cc_message-->\n\t\t\t<div>\n\t\t\t\t{link} to stop receiving \
         emails of this type\n\t\t\t</div>\n\t\t</div>"
    );
    let mut text = format!("\n\n{message}: <!--unsubscribe_url-->\n");
    if mail.expose_recipients.as_deref() == Some("footer") {
        text.insert_str(0, "\n<!--cc_message-->");
    }
    Some((html, text))
}

/// `EMail.set_part_html` and `replace_filename_with_cid`: `embed="<path>"` becomes `src="cid:<id>"` and its image goes
/// along in `multipart/related`. The same path uses one `Content-ID`; attributes whose image does not exist are
/// dropped.
fn html_part(html: &str, paths: &ServerPaths, site: &str) -> FrappeResult<String> {
    let mut sources = ImageSources::new(paths, site);
    let mut ids: HashMap<&str, Option<String>> = HashMap::new();
    let mut dropped = 0;
    let mut images = Vec::new();
    let mut out = String::new();
    let mut rest = html;
    while let Some((at, len, path)) = embed(rest) {
        out.push_str(&rest[..at]);
        rest = &rest[at + len..];
        let is_full = ids.len() >= EMAIL_EMBED_PATHS;
        let id = match ids.entry(path) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(_) if is_full => {
                dropped += 1;
                continue;
            }
            Entry::Vacant(new) => {
                let path = unescape_html(path);
                let id = match sources.read(&path) {
                    Some(content) => {
                        let id = content_id()?;
                        images.push(attachment_part(&Attachment {
                            name: format!("{id}{}", extension(&path)),
                            content,
                            content_id: Some(id.clone()),
                        }));
                        Some(id)
                    }
                    None => None,
                };
                new.insert(id)
            }
        };
        if let Some(id) = id {
            out.push_str("src=\"cid:");
            out.push_str(id);
            out.push('"');
        }
    }
    if ids.is_empty() {
        return Ok(text_part("html", html));
    }
    if dropped > 0 {
        tracing::warn!(dropped, "email images dropped: too many different paths");
    }
    out.push_str(rest);
    images.insert(0, text_part("html", &out));
    Ok(multipart("related", &boundary()?, "", &images))
}

/// The source of inline images of one email: app assets (`assets/`) and public site files (`files/`).
struct ImageSources<'a> {
    paths: &'a ServerPaths,
    files: SiteFiles,
    /// `public/files` after symlinks are resolved.
    public: Option<PathBuf>,
    /// What is left of [`EMAIL_EMBED_BYTES`].
    left: u64,
}

impl<'a> ImageSources<'a> {
    fn new(paths: &'a ServerPaths, site: &str) -> Self {
        let files = SiteFiles::new(&paths.sites, site);
        let public = files.real(&files.files_path(&[], false));
        Self {
            paths,
            files,
            public: public.canonicalize().ok(),
            left: EMAIL_EMBED_BYTES,
        }
    }

    /// `get_filecontent_from_path`. The path is checked after `..` and symlinks are resolved (DEV-69).
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        if path.len() > PATH_MAX {
            return None;
        }
        let path = path.strip_prefix('/').unwrap_or(path);
        let dir = ["assets/", "files/"]
            .into_iter()
            .find(|dir| path.starts_with(dir))?;
        let path = normpath(path);
        let rel = path.strip_prefix(dir)?;
        if dir == "assets/" {
            self.take(rel, self.paths.assets.stat(rel).ok()??.size)?;
            return self.paths.assets.read(rel).ok()?.map(Cow::into_owned);
        }
        let file = self.files.real(&self.files.files_path(&[rel], false));
        let file = file.canonicalize().ok()?;
        if !file.starts_with(self.public.as_deref()?) {
            return None;
        }
        let meta = file.metadata().ok().filter(|meta| meta.is_file())?;
        self.take(rel, meta.len())?;
        std::fs::read(file).ok()
    }

    /// Take `size` from the allowance of this email; `None` also for an empty file.
    fn take(&mut self, path: &str, size: u64) -> Option<()> {
        let Some(left) = self.left.checked_sub(size) else {
            tracing::warn!(path, size, "email image dropped: over the size limit");
            return None;
        };
        self.left = left;
        (size > 0).then_some(())
    }
}

/// `re.search(r"\.[a-zA-Z0-9]+$", <file name>)`.
fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let at = name.rfind('.').unwrap_or(name.len());
    let extension = name.get(at + 1..).unwrap_or_default();
    match !extension.is_empty() && extension.bytes().all(|b| b.is_ascii_alphanumeric()) {
        true => &name[at..],
        false => "",
    }
}

/// `random_string(10)`.
fn content_id() -> FrappeResult<String> {
    const CHARS: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut seed = random()?;
    let digits = (0..10).map(|_| {
        let digit = CHARS[(seed % 62) as usize];
        seed /= 62;
        char::from(digit)
    });
    Ok(digits.collect())
}

/// The first match of `EMBED_PATTERN` (`embed=["'](.*?)["']`): position, length, and path.
fn embed(html: &str) -> Option<(usize, usize, &str)> {
    const NAME: &str = "embed=";
    html.match_indices(NAME).find_map(|(at, _)| {
        let value = html[at + NAME.len()..].strip_prefix(['"', '\''])?;
        let len = value.find(['"', '\'', '\n'])?;
        let is_closed = !value[len..].starts_with('\n');
        is_closed.then(|| (at, NAME.len() + 1 + len + 1, &value[..len]))
    })
}

/// `QueueBuilder.get_attachments`: attachments that are read at send time. The caller has already filled in the `lang`
/// of prints.
fn descriptors(attachments: &[Json]) -> Json {
    let has = |file: &Json, key: &str| file[key].as_str().is_some_and(|v| !v.is_empty());
    let descriptor = |file: &Json| {
        if has(file, "fid") || has(file, "file_url") {
            return Some(file.clone());
        }
        let mut file = file.clone();
        if file["print_format_attachment"] != 1 {
            return None;
        }
        file["print_letterhead"] = Json::Bool(false);
        Some(file)
    };
    attachments.iter().filter_map(descriptor).collect()
}

// --- Header ---

/// `EMail` addresses after `validate()`.
struct Envelope {
    /// `QueueBuilder.sender`, before the account rules.
    requested_sender: String,
    sender: String,
    original_sender: Option<String>,
    reply_to: Option<String>,
    to: Vec<String>,
    cc: Vec<String>,
}

impl Envelope {
    fn new(mail: &SendMail, account: &Account, recipients: &Recipients) -> FrappeResult<Self> {
        let is_user = |sender: &&str| !sender.is_empty() && !STANDARD_USERS.contains(sender);
        let sender = mail.sender.as_deref().filter(is_user);
        let sender = sender.unwrap_or(&account.default_sender);
        validate_email_address(&frappe_strip(sender))?;
        let (name, email) = parseaddr(sender)?;
        if email.is_empty() {
            let message = format!("{} is not a valid Email Address", escape_html(sender));
            return Err(FrappeError::throw(
                ExcType::InvalidEmailAddressError,
                message,
            ));
        }
        let requested_sender = sender.to_owned();
        let original = format_sender(&[&name], &email);
        let given = mail
            .reply_to
            .as_deref()
            .filter(|reply_to| !reply_to.is_empty());
        let reply_to = reply_to(account, given.unwrap_or(sender), &original)?;
        let mut sender = original.clone();
        if account.always_use_account_email_id_as_sender {
            let (mut name, email) = parseaddr(&sender)?;
            if !name.is_empty() && email.to_lowercase() != account.email_id.to_lowercase() {
                name = format!("{name} via {}", account.name);
            }
            sender = format_sender(&[&name, &account.name], &account.email_id);
        }
        if account.always_use_account_name_as_sender_name {
            sender = format_sender(&[&account.name], &parse_addr(&sender).1);
        }
        let addresses = |list: &[String]| -> FrappeResult<Vec<String>> {
            let list = list
                .iter()
                .filter(|r| !STANDARD_USERS.contains(&r.as_str()));
            let list: Vec<String> = list.map(|r| frappe_strip(r)).collect();
            for address in &list {
                validate_email_address(address)?;
            }
            Ok(list)
        };
        let mut to = addresses(&recipients.to)?;
        to.retain(|r| !r.is_empty());
        let cc = addresses(&recipients.cc)?;
        addresses(&recipients.bcc)?;
        Ok(Self {
            requested_sender,
            sender,
            original_sender: account.add_x_original_from.then_some(original),
            reply_to,
            to,
            cc,
        })
    }
}

/// `EMail.validate_reply_to`.
fn reply_to(account: &Account, given: &str, sender: &str) -> FrappeResult<Option<String>> {
    if !account.add_reply_to_header {
        return Ok(None);
    }
    if !account.reply_to_addresses.is_empty() {
        let mut addresses = Vec::new();
        for (name, email) in &account.reply_to_addresses {
            if !email.is_empty() && !validate_email_address(email)?.is_empty() {
                addresses.push(formataddr(name, email));
            }
        }
        return Ok((!addresses.is_empty()).then(|| addresses.join(", ")));
    }
    let given = frappe_strip(given);
    let address = if given.is_empty() { sender } else { &given };
    Ok(Some(validate_email_address(address)?).filter(|a| !a.is_empty()))
}

/// `email_body.py:get_display_name`: the decoded name; empty if it contains an address or a nested encoded word.
pub(crate) fn display_name(name: &str) -> String {
    let name = header::decode(name);
    let name: Vec<&str> = name.split(is_py_space).filter(|w| !w.is_empty()).collect();
    let name = name.join(" ");
    match name.contains("=?") || crate::mime::first_address(&name).is_some() {
        true => String::new(),
        false => name,
    }
}

/// `email_body.py:format_sender`: the address without encoded words, with the first name that is valid and fits in
/// `Email Queue.sender`.
pub(crate) fn format_sender(names: &[&str], email: &str) -> String {
    let senders = names
        .iter()
        .map(|name| display_name(name))
        .filter(|name| !name.is_empty());
    let mut senders = senders.map(
        |name| match name.contains(|c| "()<>@,:;.\\\"[]".contains(c)) {
            true => {
                let name = name.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{name}\" <{email}>")
            }
            false => format!("{name} <{email}>"),
        },
    );
    let sender = senders.find(|sender| sender.chars().count() <= VARCHAR_LEN);
    sender.unwrap_or_else(|| email.to_owned())
}

/// The `msg_root` headers after `MIME-Version`, not folded (`as_string(maxheaderlen=0)`).
fn headers(
    mail: &SendMail,
    envelope: &Envelope,
    site: &Site,
    message_id: &str,
    thread: &Thread,
    now: OffsetDateTime,
) -> FrappeResult<String> {
    let to = match mail.expose_recipients.as_deref() {
        Some("header") => envelope.to.join(", "),
        _ => "<!--recipient-->".to_owned(),
    };
    let given_id = mail.message_id.as_deref().is_some_and(|id| !id.is_empty());
    let is_notification = mail.is_notification || !given_id;
    let notification = if is_notification {
        "<notification>"
    } else {
        ""
    };
    let receipt = if mail.read_receipt {
        envelope.requested_sender.as_str()
    } else {
        ""
    };
    let headers = [
        ("isnotification", notification.to_owned()),
        ("Message-Id", format!("<{message_id}>")),
        ("Disposition-Notification-To", receipt.to_owned()),
        ("In-Reply-To", thread.in_reply_to.clone()),
        ("References", thread.references.clone()),
        (
            "X-Original-From",
            envelope.original_sender.clone().unwrap_or_default(),
        ),
        ("Subject", frappe_strip(&mail.subject)),
        ("From", envelope.sender.clone()),
        ("To", to),
        ("Date", date(now)),
        ("Reply-To", envelope.reply_to.clone().unwrap_or_default()),
        ("CC", envelope.cc.join(", ")),
        ("X-Frappe-Site", site.url.clone()),
    ];
    let mut out = String::new();
    for (name, value) in headers.iter().filter(|(_, value)| !value.is_empty()) {
        // `sanitize_email_header`.
        let value = splitlines(value).concat();
        let line = header::fold(name, &value, usize::MAX);
        out.push_str(&line.map_err(|e| FrappeError::new(ExcType::ValueError, e.0))?);
    }
    Ok(out)
}

/// `email.utils.formatdate()`: UTC with the zone `-0000`.
fn date(now: OffsetDateTime) -> String {
    let now = now.to_offset(UtcOffset::UTC);
    let (weekday, month) = (now.weekday().to_string(), now.month().to_string());
    let (hour, minute, second) = now.to_hms();
    format!(
        "{weekday:.3}, {:02} {month:.3} {:04} {hour:02}:{minute:02}:{second:02} -0000",
        now.day(),
        now.year()
    )
}

fn random() -> FrappeResult<u64> {
    getrandom::u64().map_err(FrappeError::internal)
}

/// `email.utils.make_msgid(domain=site)` without `<>`.
pub fn message_id(site: &str, now: OffsetDateTime) -> FrappeResult<String> {
    let time = now.unix_timestamp_nanos() / 10_000_000;
    Ok(format!(
        "{time}.{}.{}@{site}",
        std::process::id(),
        random()?
    ))
}

/// `email.generator._make_boundary`.
fn boundary() -> FrappeResult<String> {
    Ok(format!("==============={:019}==", random()? >> 1))
}
