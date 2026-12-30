//! Outgoing SMTP session: `frappe/email/smtp.py:SMTPServer` and the `smtplib` dialog it uses, on top of lettre's TCP
//! and TLS connections ([`net`]).
//!
//! - Error texts equal smtplib's `str(e)` ([`SendError`]), except TLS errors (from rustls, DEV-70)
//!   and DEV-94. Server replies are kept as bytes.
//! - Every command and every reply has a timeout. After a connection error the session is dead and the caller opens a
//!   new session.
//! - The password is only in [`SmtpConfig`] (without `Debug`) and never gets into a log or an error.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint};
use lettre::transport::smtp::Error as LettreError;
use lettre::transport::smtp::client::TlsParameters;
use net::Stream;
use std::collections::HashMap;
use std::fmt;
use std::time::Duration;
use tokio::net::ToSocketAddrs;

/// `SMTPServer.__init__`: `timeout=2 * 60`.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// `EmailAccount.sendmail_config` when checking an account.
pub const VALIDATE_TIMEOUT: Duration = Duration::from_secs(15);
/// The lowest rate for sending the email content: the DATA timeout grows by one second per this many bytes.
const MIN_BYTES_PER_SECOND: u64 = 32 * 1024;
/// `smtplib._MAXLINE`.
const MAX_LINE: usize = 8192;
/// Limit of one multi-line reply; smtplib has none (DEV-94).
const MAX_REPLY: usize = 64 * 1024;
/// `smtplib._MAXCHALLENGE`.
const MAX_CHALLENGE: usize = 5;

/// The arguments of `SMTPServer(**EmailAccount.sendmail_config())`.
#[derive(Clone)]
pub struct SmtpConfig {
    /// The Email Account name, for error message titles.
    pub account: String,
    pub server: String,
    /// 0 = the default according to `use_ssl`/`use_tls` or `host:port`.
    pub port: i64,
    pub login: String,
    pub password: Option<String>,
    pub use_ssl: bool,
    pub use_tls: bool,
    /// `not frappe.conf.smtp_no_ehlo_after_auth`.
    pub ehlo_after_auth: bool,
    /// `EmailAccount.dsn_notify_type`; used when the server offers DSN.
    pub dsn_notify: Option<String>,
    pub timeout: Duration,
}

/// A session error. `Display` = the last line of the Python traceback: smtplib's `class: str(e)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// `smtplib.SMTPRecipientsRefused`: the server rejected the recipient; the session can still be used for other
    /// recipients.
    RecipientRefused(String),
    /// `smtplib.SMTPAuthenticationError`.
    Auth(String),
    /// Connection, server, or email content.
    Other { class: &'static str, text: String },
}

/// 503 to AUTH: `SMTPServer.session` rejects every code but 235, although smtplib treats it as a success.
const OUTGOING: &str = "frappe.exceptions.OutgoingEmailError";
const DISCONNECTED: &str = "smtplib.SMTPServerDisconnected";
const NOT_SUPPORTED: &str = "smtplib.SMTPNotSupportedError";
const CLOSED: &str = "Connection unexpectedly closed";

impl SendError {
    fn new(class: &'static str, text: impl Into<String>) -> Self {
        Self::Other {
            class,
            text: text.into(),
        }
    }

    /// `str(e)`.
    pub fn text(&self) -> &str {
        match self {
            Self::RecipientRefused(text) | Self::Auth(text) | Self::Other { text, .. } => text,
        }
    }
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let class = match self {
            Self::RecipientRefused(_) => "smtplib.SMTPRecipientsRefused",
            Self::Auth(_) => "smtplib.SMTPAuthenticationError",
            Self::Other { class, .. } => class,
        };
        write!(f, "{class}: {}", self.text())
    }
}

/// TCP and TLS from lettre. `AsyncNetworkStream` is marked deprecated since lettre 0.11.14 because it is not meant to
/// be public, without a replacement (K-M6-87); only this module names it.
#[allow(deprecated)]
mod net {
    use super::{LettreError, TlsParameters};
    use futures_util::io::{
        AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader,
    };
    use lettre::transport::smtp::client::AsyncNetworkStream;
    use std::io;
    use std::time::Duration;
    use tokio::net::ToSocketAddrs;

    pub(super) struct Stream(BufReader<AsyncNetworkStream>);

    impl Stream {
        /// `socket.create_connection`: the full `timeout` for each address.
        pub(super) async fn connect(
            address: impl ToSocketAddrs,
            timeout: Duration,
        ) -> Result<Self, LettreError> {
            let stream =
                AsyncNetworkStream::connect_tokio1(address, Some(timeout), None, None).await?;
            Ok(Self(BufReader::new(stream)))
        }

        pub(super) fn is_encrypted(&self) -> bool {
            self.0.get_ref().is_encrypted()
        }

        /// Upgrade to TLS. Bytes already read before encryption are discarded (`smtplib`: `self.file = None`): anyone
        /// on the network path could have injected them.
        pub(super) async fn upgrade(self, tls: TlsParameters) -> Result<Self, LettreError> {
            let mut stream = self.0.into_inner();
            stream.upgrade_tls(tls).await?;
            Ok(Self(BufReader::new(stream)))
        }

        /// `readline(limit)`: empty = the connection was closed, also when TLS was closed without a goodbye.
        pub(super) async fn read_line(&mut self, limit: usize) -> io::Result<Vec<u8>> {
            let mut line = Vec::new();
            let mut limited = (&mut self.0).take(limit as u64);
            match limited.read_until(b'\n', &mut line).await {
                Err(e) if e.kind() != io::ErrorKind::UnexpectedEof => Err(e),
                _ => Ok(line),
            }
        }

        pub(super) async fn write(&mut self, data: &[u8]) -> io::Result<()> {
            self.0.write_all(data).await?;
            self.0.flush().await
        }
    }
}

/// A connection that has passed EHLO, STARTTLS, and AUTH.
pub struct Session {
    stream: Option<Stream>,
    helo: String,
    /// `esmtp_features`: lowercase name -> parameters.
    extensions: HashMap<String, String>,
    dsn_notify: Option<String>,
    timeout: Duration,
}

/// The code and text of `SMTP.getreply`; -1 = the code is not a number.
type Reply = (i32, Vec<u8>);

impl Session {
    /// `SMTPServer.session` without messages to `ctx` ([`connect`]).
    pub async fn open(config: &SmtpConfig) -> Result<Self, SendError> {
        let (host, port) = address(config)?;
        let helo = tokio::time::timeout(config.timeout, local_hostname()).await;
        let tls = config.use_ssl.then(|| tls_parameters(&host)).transpose()?;
        let stream = dial((host.as_str(), port), config.timeout, tls).await?;
        let mut session = Self {
            stream: Some(stream),
            helo: helo.unwrap_or_else(|_| LOCAL.to_owned()),
            extensions: HashMap::new(),
            dsn_notify: config.dsn_notify.clone(),
            timeout: config.timeout,
        };
        let greeting = session.reply().await?;
        if greeting.0 != 220 {
            return Err(refused("smtplib.SMTPConnectError", &greeting));
        }
        session.hello().await?;
        if config.use_tls {
            session.starttls(&host).await?;
            // Capabilities sent without encryption are no longer used.
            session.hello().await?;
        }
        if let Some(password) = config.password.as_deref().filter(|p| !p.is_empty()) {
            session.login(&config.login, password).await?;
            if config.ehlo_after_auth {
                session.ehlo().await?;
            }
        }
        Ok(session)
    }

    /// `SMTP.send`.
    async fn write(&mut self, data: &[u8], timeout: Duration) -> Result<(), SendError> {
        let Some(stream) = &mut self.stream else {
            return Err(SendError::new(DISCONNECTED, "please run connect() first"));
        };
        let sent = tokio::time::timeout(timeout, stream.write(data)).await;
        if !matches!(sent, Ok(Ok(()))) {
            self.stream = None;
            return Err(SendError::new(DISCONNECTED, "Server not connected"));
        }
        Ok(())
    }

    /// `SMTP.getreply` with a timeout. A connection error kills the session; a rejection is not an error.
    async fn reply(&mut self) -> Result<Reply, SendError> {
        let Some(stream) = &mut self.stream else {
            return Err(SendError::new(DISCONNECTED, "please run connect() first"));
        };
        let silent = if stream.is_encrypted() {
            "The read operation timed out"
        } else {
            "timed out"
        };
        let reply = tokio::time::timeout(self.timeout, read_reply(stream)).await;
        let reply = reply.unwrap_or_else(|_| Err(closed(silent)));
        if reply.is_err() {
            self.stream = None;
        }
        reply
    }

    /// One command and its reply (`SMTP.docmd`).
    async fn command(&mut self, line: &str) -> Result<Reply, SendError> {
        self.write(format!("{line}\r\n").as_bytes(), self.timeout)
            .await?;
        self.reply().await
    }

    /// `SMTP.ehlo()`: a rejection only empties the extension list.
    async fn ehlo(&mut self) -> Result<Reply, SendError> {
        self.extensions.clear();
        let reply = self.command(&format!("EHLO {}", self.helo)).await?;
        if reply.0 == 250 {
            self.extensions = extensions(&reply.1);
        }
        Ok(reply)
    }

    /// The first EHLO. smtplib tries HELO when it is rejected; Karat does not (DEV-94).
    async fn hello(&mut self) -> Result<(), SendError> {
        match self.ehlo().await? {
            (250, _) => Ok(()),
            reply => Err(SendError::new(
                "smtplib.SMTPHeloError",
                format!("{} The server does not accept EHLO.", reply_text(&reply)),
            )),
        }
    }

    /// `SMTP.starttls`.
    async fn starttls(&mut self, host: &str) -> Result<(), SendError> {
        if self.extension("STARTTLS").is_none() {
            return Err(SendError::new(
                NOT_SUPPORTED,
                "STARTTLS extension not supported by server.",
            ));
        }
        let tls = tls_parameters(host)?;
        let reply = self.command("STARTTLS").await?;
        if reply.0 != 220 {
            return Err(refused("smtplib.SMTPResponseException", &reply));
        }
        if let Some(stream) = self.stream.take() {
            self.stream = Some(encrypt(stream, self.timeout, tls).await?);
        }
        Ok(())
    }

    /// `SMTP.login`: PLAIN then LOGIN; CRAM-MD5 is not supported (DEV-94).
    async fn login(&mut self, login: &str, password: &str) -> Result<(), SendError> {
        let Some(offered) = self.extension("AUTH").map(ToOwned::to_owned) else {
            return Err(SendError::new(
                NOT_SUPPORTED,
                "SMTP AUTH extension not supported by server.",
            ));
        };
        let plain = format!("\0{login}\0{password}");
        let mut last = None;
        for (mechanism, initial, next) in [
            ("PLAIN", plain.as_str(), plain.as_str()),
            ("LOGIN", login, password),
        ] {
            if !offered.split_whitespace().any(|m| m == mechanism) {
                continue;
            }
            let reply = self.auth(mechanism, initial, next, password).await?;
            match reply.0 {
                235 => return Ok(()),
                503 => return Err(SendError::new(OUTGOING, String::from_utf8_lossy(&reply.1))),
                _ => last = Some(SendError::Auth(reply_text(&reply))),
            }
        }
        Err(last.unwrap_or_else(|| {
            SendError::new(
                "smtplib.SMTPException",
                format!(
                    "No suitable authentication method found. The server offers {}; Karat supports PLAIN and LOGIN.",
                    offered.trim()
                ),
            )
        }))
    }

    /// `SMTP.auth` with an initial response: every 334 challenge is answered with `next` without reading its content.
    async fn auth(
        &mut self,
        mechanism: &str,
        initial: &str,
        next: &str,
        password: &str,
    ) -> Result<Reply, SendError> {
        let initial = STANDARD.encode(initial);
        let next = STANDARD.encode(next);
        // A server that quotes the command it rejects must not carry the password into the error text.
        let hide = |reply: &mut Reply| {
            let secrets = [password, &initial, &next].map(str::as_bytes);
            let mut secrets = secrets.iter().filter(|s| !s.is_empty());
            if secrets.any(|s| reply.1.windows(s.len()).any(|w| w == *s)) {
                reply.1 = b"***".to_vec();
            }
        };
        let mut reply = self.command(&format!("AUTH {mechanism} {initial}")).await?;
        hide(&mut reply);
        let mut answered = 0;
        while reply.0 == 334 {
            reply = self.command(&next).await?;
            hide(&mut reply);
            answered += 1;
            if answered == MAX_CHALLENGE {
                return Err(SendError::new(
                    "smtplib.SMTPException",
                    format!(
                        "Server AUTH mechanism infinite loop. Last response: {}",
                        reply_text(&reply)
                    ),
                ));
            }
        }
        Ok(reply)
    }

    /// `SMTP.has_extn(name)` with its parameters (`SIZE` -> byte limit).
    pub fn extension(&self, name: &str) -> Option<&str> {
        self.extensions
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// After a 421 rejection the server closes the connection; otherwise `SMTP._rset()`, whose error only shows at the
    /// next command.
    async fn refuse(&mut self, code: i32) {
        if code == 421 {
            self.stream = None;
        } else {
            let _ = self.command("RSET").await;
        }
    }

    /// `SMTP.sendmail` for one recipient, with the SIZE check and the DSN options of `email_queue.py:EmailQueue.send`.
    /// `queue_name` = the Email Queue name (`ENVID`).
    pub async fn send(
        &mut self,
        from: &str,
        to: &str,
        message: &[u8],
        queue_name: &str,
    ) -> Result<(), SendError> {
        let message = fix_eols(message);
        self.check_size(message.len())?;
        let mut mail = format!("MAIL FROM:<{}>", envelope_address(from)?);
        if self.extension("SIZE").is_some() {
            mail.push_str(&format!(" size={}", message.len()));
        }
        // A recipient that cannot be written in a command is the same as a recipient the server rejects: the other
        // recipients still get the email (`email_queue.py:294`).
        let address =
            envelope_address(to).map_err(|e| SendError::RecipientRefused(e.text().to_owned()))?;
        let mut rcpt = format!("RCPT TO:<{address}>");
        if let Some(notify) = &self.dsn_notify
            && self.extension("DSN").is_some()
        {
            mail.push_str(&format!(" RET=FULL ENVID={}", parameter(queue_name)?));
            rcpt.push_str(&format!(" NOTIFY={}", parameter(notify)?));
        }

        let reply = self.command(&mail).await?;
        if reply.0 != 250 {
            self.refuse(reply.0).await;
            return Err(SendError::new(
                "smtplib.SMTPSenderRefused",
                format!(
                    "({}, {}, {})",
                    reply.0,
                    py_bytes(&reply.1),
                    karat_core::pystr::repr_str(from)
                ),
            ));
        }
        let reply = self.command(&rcpt).await?;
        if !matches!(reply.0, 250 | 251) {
            self.refuse(reply.0).await;
            return Err(SendError::RecipientRefused(format!(
                "{{{}: {}}}",
                karat_core::pystr::repr_str(to),
                reply_text(&reply)
            )));
        }
        let mut reply = self.command("DATA").await?;
        if reply.0 == 354 {
            let upload = u64::try_from(message.len()).unwrap_or(u64::MAX) / MIN_BYTES_PER_SECOND;
            let timeout = self.timeout + Duration::from_secs(upload);
            self.write(&data(&message), timeout).await?;
            reply = self.reply().await?;
            if reply.0 == 250 {
                return Ok(());
            }
        }
        self.refuse(reply.0).await;
        Err(refused("smtplib.SMTPDataError", &reply))
    }

    /// `validate_and_prepare_message`.
    fn check_size(&self, size: usize) -> Result<(), SendError> {
        let limit = self.extension("SIZE").and_then(|s| s.parse().ok());
        match limit {
            Some(limit) if limit > 0 && size > limit => {
                let mb = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
                Err(SendError::new(
                    "frappe.exceptions.ValidationError",
                    format!(
                        "Email size {:.2} MB exceeds the maximum allowed size of {:.2} MB",
                        mb(size),
                        mb(limit)
                    ),
                ))
            }
            _ => Ok(()),
        }
    }

    /// `SMTPServer.is_session_active`.
    pub async fn is_alive(&mut self) -> bool {
        matches!(self.command("NOOP").await, Ok((250, _)))
    }

    pub async fn quit(mut self) {
        let _ = self.command("QUIT").await;
    }
}

/// `SMTP.getreply`.
async fn read_reply(stream: &mut Stream) -> Result<Reply, SendError> {
    let mut text = Vec::new();
    loop {
        let line = stream.read_line(MAX_LINE + 1).await;
        let line = line.map_err(|e| closed(&io_text(&e)))?;
        if line.is_empty() {
            return Err(SendError::new(DISCONNECTED, CLOSED));
        }
        if line.len() > MAX_LINE || text.len() + line.len() > MAX_REPLY {
            return Err(SendError::new(
                "smtplib.SMTPResponseException",
                "(500, 'Line too long.')",
            ));
        }
        text.extend_from_slice(line.get(4..).unwrap_or_default().trim_ascii());
        let code = std::str::from_utf8(line.get(..3).unwrap_or(&line)).ok();
        let code = code.and_then(|c| c.trim().parse::<u16>().ok());
        match code {
            Some(_) if line.get(3) == Some(&b'-') => text.push(b'\n'),
            code => return Ok((code.map_or(-1, i32::from), text)),
        }
    }
}

/// `SMTPServer(...).session`: open a session, its error is thrown as a Frappe message.
pub async fn connect(ctx: &mut Ctx, config: &SmtpConfig) -> FrappeResult<Session> {
    if config.server.is_empty() {
        return Err(ctx.throw_with(
            MsgPrint::new(
                "Email Account not setup. Please create a new Email Account from Settings > Email Account",
            )
            .raise(ExcType::OutgoingEmailError),
        ));
    }
    match Session::open(config).await {
        Ok(session) => Ok(session),
        Err(e) => Err(throw(ctx, &config.account, &e)),
    }
}

/// The `except` branch of `SMTPServer.session`.
fn throw(ctx: &mut Ctx, account: &str, e: &SendError) -> FrappeError {
    if let SendError::Other {
        class: OUTGOING,
        text,
    } = e
    {
        return ctx.throw_with(MsgPrint::new(text.as_str()).raise(ExcType::OutgoingEmailError));
    }
    let message = if matches!(e, SendError::Auth(_)) {
        let title = if account.is_empty() {
            "Invalid Credentials".to_owned()
        } else {
            format!("Invalid Credentials for Email Account: {account}")
        };
        MsgPrint::new(format!("Please check your email login credentials. {e}"))
            .title(title)
            .raise(ExcType::InvalidEmailCredentials)
    } else {
        MsgPrint::new(format!(
            "Invalid Outgoing Mail Server or Port: {}",
            e.text()
        ))
        .title("Incorrect Configuration")
        .raise(ExcType::ValidationError)
    };
    ctx.throw_with(message.indicator("red"))
}

/// Host and port: `SMTPServer.port`, then `SMTP.connect` (`host:port` only when the port is empty).
fn address(config: &SmtpConfig) -> Result<(String, u16), SendError> {
    let default = if config.use_ssl { 465 } else { 25 };
    let port = match config.port {
        0 if config.use_ssl => 465,
        0 if config.use_tls => 587,
        port => port,
    };
    let (host, port) = match config.server.split_once(':') {
        Some((host, text)) if port == 0 && !text.contains(':') => {
            let port = text
                .trim()
                .parse()
                .map_err(|_| SendError::new("OSError", "nonnumeric port"))?;
            (host, port)
        }
        _ => (config.server.as_str(), port),
    };
    let port = if port == 0 { default } else { port };
    // Python: `OverflowError`, not caught by `SMTPServer.session` (DEV-94).
    let port = u16::try_from(port)
        .map_err(|_| SendError::new("OverflowError", "connect(): port must be 0-65535."))?;
    Ok((host.to_owned(), port))
}

/// The server certificate is always checked against the system CAs (`SSL_CERT_FILE` is respected) (DEV-70).
fn tls_parameters(host: &str) -> Result<TlsParameters, SendError> {
    karat_core::busy::in_place(true, || TlsParameters::new_rustls(host.to_owned()))
        .map_err(|e| connection_error(&e))
}

/// `SMTP.local_hostname` when the host name is unknown.
const LOCAL: &str = "[127.0.0.1]";

/// `SMTP.local_hostname`: a host name with a dot, otherwise `[IP address]`.
async fn local_hostname() -> String {
    let read = async |path: &'static str| tokio::fs::read_to_string(path).await.unwrap_or_default();
    let name = read("/proc/sys/kernel/hostname").await;
    let name = name.trim();
    if let Some(name) = fqdn(name, &read("/etc/hosts").await) {
        return name;
    }
    let ip = tokio::net::lookup_host((name, 0)).await.ok();
    match ip.and_then(|mut all| all.find(std::net::SocketAddr::is_ipv4)) {
        Some(ip) => format!("[{}]", ip.ip()),
        None => LOCAL.to_owned(),
    }
}

/// `socket.getfqdn()` without DNS (DEV-94): the host name if it has a dot, otherwise the first name with a dot on the
/// `/etc/hosts` line that contains it.
fn fqdn(name: &str, hosts: &str) -> Option<String> {
    let known = hosts.lines().map(|line| {
        let names = line.split('#').next().unwrap_or_default();
        names.split_whitespace().skip(1).collect::<Vec<_>>()
    });
    let aliases = known.filter(|names| names.iter().any(|n| n.eq_ignore_ascii_case(name)));
    std::iter::once(name)
        .chain(aliases.flatten())
        .find(|n| n.contains('.') && parameter(n).is_ok())
        .map(ToOwned::to_owned)
}

/// `SMTP._get_socket` and `SMTP_SSL._get_socket`.
async fn dial(
    address: impl ToSocketAddrs,
    timeout: Duration,
    tls: Option<TlsParameters>,
) -> Result<Stream, SendError> {
    let stream = Stream::connect(address, timeout).await;
    let stream = stream.map_err(|e| connection_error(&e))?;
    match tls {
        Some(tls) => encrypt(stream, timeout, tls).await,
        None => Ok(stream),
    }
}

/// Upgrade to TLS, with its own timeout.
async fn encrypt(
    stream: Stream,
    timeout: Duration,
    tls: TlsParameters,
) -> Result<Stream, SendError> {
    match tokio::time::timeout(timeout, stream.upgrade(tls)).await {
        Ok(result) => result.map_err(|e| connection_error(&e)),
        Err(_) => Err(SendError::new("TimeoutError", "timed out")),
    }
}

/// `Connection unexpectedly closed: <cause>`.
fn closed(cause: &str) -> SendError {
    SendError::new(DISCONNECTED, format!("{CLOSED}: {cause}"))
}

/// A reply that rejects: `(code, b'text')`.
fn refused(class: &'static str, reply: &Reply) -> SendError {
    SendError::new(class, reply_text(reply))
}

fn reply_text((code, text): &Reply) -> String {
    format!("({code}, {})", py_bytes(text))
}

/// `str(e)` for a connect error. The text of TLS errors comes from rustls (DEV-70).
fn connection_error(e: &LettreError) -> SendError {
    let mut cause: &(dyn std::error::Error + 'static) = e;
    let mut io = None;
    while let Some(source) = cause.source() {
        cause = source;
        io = cause.downcast_ref::<std::io::Error>().or(io);
    }
    if e.is_tls() {
        return SendError::new("ssl.SSLError", cause.to_string());
    }
    if e.is_timeout() {
        return SendError::new("TimeoutError", "timed out");
    }
    let text = io.map(io_text).unwrap_or_default();
    if let Some(text) = text.strip_prefix("failed to lookup address information: ") {
        let errno = match text {
            "Name or service not known" => -2,
            "Temporary failure in name resolution" => -3,
            _ => -5,
        };
        return SendError::new("socket.gaierror", format!("[Errno {errno}] {text}"));
    }
    if text.starts_with("[Errno") {
        return SendError::new("OSError", text);
    }
    SendError::new("OSError", cause.to_string())
}

/// `str(e)` for `OSError`.
fn io_text(e: &std::io::Error) -> String {
    let text = e.to_string();
    match e.raw_os_error() {
        Some(errno) => {
            let text = text.split(" (os error").next().unwrap_or_default();
            format!("[Errno {errno}] {text}")
        }
        None => text,
    }
}

/// `SMTP.ehlo`: the lines after the first, `name parameter`. `AUTH=LOGIN PLAIN` (`OLDSTYLE_AUTH`) is added to `auth`.
fn extensions(text: &[u8]) -> HashMap<String, String> {
    let mut found = HashMap::<String, String>::new();
    for line in String::from_utf8_lossy(text).split('\n').skip(1) {
        let end = line.find(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        let (name, value) = line.split_at(end.unwrap_or(line.len()));
        let name = name.to_ascii_lowercase();
        if name == "auth" {
            let list = found.entry(name).or_default();
            list.push(' ');
            list.push_str(value.strip_prefix('=').unwrap_or(value).trim());
        } else if !name.is_empty() && !name.starts_with('-') {
            found.insert(name, value.trim().to_owned());
        }
    }
    found
}

/// `smtplib._fix_eols`. smtplib uses it only for `str` messages (DEV-94).
fn fix_eols(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len());
    let mut last = 0;
    for &b in message {
        match b {
            b'\n' if last == b'\r' => {}
            b'\r' | b'\n' => out.extend_from_slice(b"\r\n"),
            b => out.push(b),
        }
        last = b;
    }
    out
}

/// The content of `SMTP.data` from a CRLF message: a dot at the start of a line is doubled (`_quote_periods`), then the
/// terminator.
fn data(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + 8);
    for line in message.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b".") {
            out.push(b'.');
        }
        out.extend_from_slice(line);
    }
    if !out.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
    out
}

/// `smtplib.quoteaddr`: the address from `Name <address>`, or the whole text if it does not hold exactly one address.
/// Only ASCII without spaces, control characters, and `<>` may go into an SMTP command.
fn envelope_address(text: &str) -> Result<String, SendError> {
    let (name, address) = karat_doc::validators::parseaddr(text).unwrap_or_default();
    let whole = name.is_empty() && address.is_empty();
    parameter(if whole { text } else { &address }).map(ToOwned::to_owned)
}

fn parameter(text: &str) -> Result<&str, SendError> {
    let ok = |c: char| c.is_ascii_graphic() && !matches!(c, '<' | '>');
    if text.is_empty() || !text.chars().all(ok) {
        return Err(SendError::new(
            "ValueError",
            format!(
                "{} cannot be used in an SMTP command",
                karat_core::pystr::repr_str(text)
            ),
        ));
    }
    Ok(text)
}

/// `repr(bytes)`.
fn py_bytes(text: &[u8]) -> String {
    let quote = if text.contains(&b'\'') && !text.contains(&b'"') {
        b'"'
    } else {
        b'\''
    };
    let mut out = String::from("b");
    out.push(char::from(quote));
    for &b in text {
        match b {
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            b if b == quote || b == b'\\' => {
                out.push('\\');
                out.push(char::from(b));
            }
            b' '..=b'~' => out.push(char::from(b)),
            b => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push(char::from(quote));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(server: &str, port: i64, use_ssl: bool, use_tls: bool) -> SmtpConfig {
        SmtpConfig {
            account: String::new(),
            server: server.into(),
            port,
            login: String::new(),
            password: None,
            use_ssl,
            use_tls,
            ehlo_after_auth: true,
            dsn_notify: None,
            timeout: TIMEOUT,
        }
    }

    #[test]
    fn host_and_port() {
        for (server, port, ssl, tls, expected) in [
            ("a", 0, false, false, Ok(("a", 25))),
            ("a", 0, true, false, Ok(("a", 465))),
            ("a", 0, false, true, Ok(("a", 587))),
            ("a:26", 0, false, false, Ok(("a", 26))),
            // The default TLS port means `host:port` is not split.
            ("a:26", 0, false, true, Ok(("a:26", 587))),
            ("a:26", 27, false, false, Ok(("a:26", 27))),
            ("::1", 0, false, false, Ok(("::1", 25))),
            ("a:b", 0, false, false, Err("nonnumeric port")),
            (
                "a",
                70000,
                false,
                false,
                Err("connect(): port must be 0-65535."),
            ),
        ] {
            let got = address(&config(server, port, ssl, tls));
            let got = got.as_ref().map(|(h, p)| (h.as_str(), *p));
            assert_eq!(got.map_err(SendError::text), expected, "{server}:{port}");
        }
    }

    /// The result equals `smtplib.quoteaddr`, except that what cannot be written in a command is rejected.
    #[test]
    fn envelope_addresses() {
        for (text, expected) in [
            ("Nama <a@b.co>", Some("a@b.co")),
            ("a@b.co,", Some("a@b.co")),
            ("\"Nama, Uji\" <a@b.co>", Some("a@b.co")),
            // The whole text: the server is the one that rejects it.
            ("a@b.co,c@d.co", Some("a@b.co,c@d.co")),
            ("a@b.co, c@d.co", None),
            ("Nama, Uji <a@b.co>", None),
            ("", None),
            ("Nama <>", None),
            ("a@b.co\r\nRCPT TO:<c@d.co>", None),
            ("a@b.co>\r\nDATA", None),
            ("\"a b\"@c.co", None),
            ("a@b.co\nx", None),
            ("é@b.co", None),
        ] {
            assert_eq!(envelope_address(text).ok().as_deref(), expected, "{text:?}");
        }
        assert!(parameter("a\r\nb").is_err());
        assert!(parameter("a b").is_err());
    }

    /// The bytes sent after DATA. Expected = `_fix_eols`, `_quote_periods`, and the terminator of `SMTP.data` in
    /// smtplib 3.14 for a `str` message.
    #[test]
    fn data_content() {
        for (message, expected) in [
            ("", "\r\n.\r\n"),
            ("a", "a\r\n.\r\n"),
            ("a\r\n", "a\r\n.\r\n"),
            ("a\nb\rc\r\nd\n", "a\r\nb\r\nc\r\nd\r\n.\r\n"),
            (".\r\n", "..\r\n.\r\n"),
            ("a\r\n.\r\nQUIT\r\n", "a\r\n..\r\nQUIT\r\n.\r\n"),
            ("a\n.\nb\r.c", "a\r\n..\r\nb\r\n..c\r\n.\r\n"),
            ("a\n\r\n\rb.", "a\r\n\r\n\r\nb.\r\n.\r\n"),
        ] {
            let sent = data(&fix_eols(message.as_bytes()));
            assert_eq!(sent, expected.as_bytes(), "{message:?}");
        }
        assert_eq!(data(b"\xe9\x00"), b"\xe9\x00\r\n.\r\n");
    }

    #[test]
    fn server_capabilities() {
        let found = extensions(b"uji\nSIZE 20\nAUTH=LOGIN\nauth PLAIN\nDSN\n-x\n\nX-A=1");
        let get = |name: &str| found.get(name).map(String::as_str);
        assert_eq!(get("auth"), Some(" LOGIN PLAIN"));
        assert_eq!((get("size"), get("dsn")), (Some("20"), Some("")));
        assert_eq!((get("x-a"), found.len()), (Some("=1"), 4));
    }

    /// The timeout applies per address: two silent addresses do not use up the share of the third.
    #[tokio::test]
    async fn every_address_has_a_timeout() {
        use tokio::net::{TcpListener, TcpSocket, TcpStream};
        let limit = Duration::from_millis(200);
        // A full `listen` queue drops the next SYN, so this address does not answer.
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let full = socket.listen(0).unwrap();
        let silent = full.local_addr().unwrap();
        let mut held = Vec::new();
        while let Ok(stream) = tokio::time::timeout(limit, TcpStream::connect(silent)).await {
            held.push(stream.unwrap());
        }
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addresses = [silent, silent, server.local_addr().unwrap()];
        let stream = dial(&addresses[..], limit, None).await;
        assert!(stream.is_ok(), "{:?}", stream.err());
        let e = dial(&addresses[..2], limit, None).await.err().unwrap();
        assert_eq!(e.to_string(), "TimeoutError: timed out");
    }

    #[test]
    fn dotted_host_name() {
        let hosts = "127.0.0.1 localhost\n# 10.0.0.1 a.salah a\n10.0.0.2\tb A a.contoh.id a2.contoh.id # a.lain\n";
        assert_eq!(fqdn("a", hosts).as_deref(), Some("a.contoh.id"));
        assert_eq!(fqdn("x.y", hosts).as_deref(), Some("x.y"));
        for name in ["localhost", "c", ""] {
            assert_eq!(fqdn(name, hosts), None, "{name}");
        }
    }

    #[test]
    fn repr_bytes() {
        assert_eq!(py_bytes(b"a'b\n\\\xe9"), r#"b"a'b\n\\\xe9""#);
        assert_eq!(py_bytes(b"a'\"b"), r#"b'a\'"b'"#);
    }
}
