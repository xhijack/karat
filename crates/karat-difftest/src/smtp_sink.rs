//! `karat-difftest smtp-sink` (docs/m6/email.md 5.4, docs/m6/interfaces.md sections 11 and 14): a test SMTP server.
//! Every received message is recorded and never forwarded anywhere. Both sides use the same address
//! (`${smtp_host}`/`${smtp_port}`), so `scripts/difftest.sh` opens the sink on the gateway of the oracle container
//! network, which is reachable from the containers (live oracle and OE) and from Karat on the host.
//!
//! Rejections depend on the contents of the dialogue, not on a mode, so that one port is enough for all scenarios:
//! - `AUTH PLAIN` is accepted only with the password [`PASSWORD`], otherwise 535;
//! - `RCPT TO` with a local part that starts with [`REFUSED`] is answered with 550;
//! - a message above [`MAX_SIZE`] is answered with 552;
//! - a second `MAIL` without `RSET` is answered with 503.
//!
//! STARTTLS and DSN are not offered. The record is written as JSONL ([`Record`]): one line per message, one line
//! per session that ends. Passwords are never recorded.

use crate::logattr::LogTail;
use crate::mime_norm;
use crate::template::SmtpSink;
use anyhow::{Context, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// The only password that `AUTH PLAIN` accepts.
pub const PASSWORD: &str = "Karat#Sink1";
/// Prefix of the local part of a recipient address that is refused.
pub const REFUSED: &str = "refuse";
/// The offered `SIZE` limit (bytes).
pub const MAX_SIZE: usize = 1024 * 1024;
/// Longest line that is read. smtplib writes one AUTH parameter on one line.
const MAX_LINE: usize = 16 * 1024;

#[derive(Args, Debug)]
pub struct SmtpSinkArgs {
    /// Address to listen on (repeatable): loopback or a private network, port >= 1024.
    #[arg(long, required = true, value_name = "IP:PORT")]
    listen: Vec<SocketAddr>,
    /// JSONL record file; an existing file is emptied. Without it the record goes to stdout.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
}

/// One line of the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Record {
    /// One received message (answer 250 to the `DATA` contents).
    Mail {
        peer: String,
        user: Option<String>,
        from: String,
        /// `MAIL FROM` parameters, upper case.
        params: Vec<String>,
        rcpt: Vec<String>,
        /// Message contents after dot-stuffing is removed (RFC 5321 4.5.2), line endings as is.
        data: String,
    },
    /// A session that ended: the commands in order, upper case, without arguments.
    Session {
        peer: String,
        helo: String,
        user: Option<String>,
        verbs: Vec<String>,
    },
}

/// Run the sink until its process is stopped. The line `smtp-sink: ready <address>` is printed once all addresses
/// are open.
pub fn run(args: &SmtpSinkArgs) -> anyhow::Result<bool> {
    for addr in &args.listen {
        SmtpSink::parse(Some(&addr.ip().to_string()), Some(&addr.port().to_string()))
            .map_err(anyhow::Error::msg)?;
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let mut listeners = Vec::new();
        for addr in &args.listen {
            let listener = TcpListener::bind(addr)
                .await
                .with_context(|| format!("listen {addr}"))?;
            listeners.push(listener);
        }
        // After all ports are obtained: a second sink on the same port does not empty the record of the first sink.
        let out: Box<dyn Write + Send> = match &args.out {
            Some(path) => {
                Box::new(std::fs::File::create(path).with_context(|| path.display().to_string())?)
            }
            None => Box::new(io::stdout()),
        };
        let log = Log(Arc::new(Mutex::new(out)));
        let mut servers = tokio::task::JoinSet::new();
        for listener in listeners {
            servers.spawn(serve(listener, log.clone()));
        }
        for addr in &args.listen {
            println!("smtp-sink: ready {addr}");
        }
        let ended = servers.join_next().await;
        ensure!(ended.is_none(), "smtp-sink: stopped accepting: {ended:?}");
        Ok(true)
    })
}

#[derive(Clone)]
struct Log(Arc<Mutex<Box<dyn Write + Send>>>);

impl Log {
    fn write(&self, record: &Record) -> io::Result<()> {
        let mut line = serde_json::to_vec(record)?;
        line.push(b'\n');
        let mut out = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        out.write_all(&line)?;
        out.flush()
    }
}

async fn serve(listener: TcpListener, log: Log) -> io::Result<()> {
    loop {
        let (stream, peer) = listener.accept().await?;
        let log = log.clone();
        tokio::spawn(async move {
            let peer = peer.ip().to_string();
            if let Err(e) = session(stream, &peer, |r| log.write(&r)).await {
                eprintln!("smtp-sink: session {peer}: {e}");
            }
        });
    }
}

/// One SMTP session. `record` is called before the 250 answer to a message, so the record exists when the client
/// goes on.
pub async fn session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    peer: &str,
    mut record: impl FnMut(Record) -> io::Result<()>,
) -> io::Result<()> {
    let mut io = BufReader::new(stream);
    let mut helo = String::new();
    let mut user = None;
    let mut verbs = Vec::new();
    // The current envelope: sender, parameters, accepted recipients.
    let mut mail: Option<(String, Vec<String>)> = None;
    let mut rcpt: Vec<String> = Vec::new();
    reply(&mut io, "220 karat-sink ESMTP").await?;
    while let Some(line) = read_line(&mut io).await? {
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches(['\r', '\n']);
        let (verb, arg) = line.split_once(' ').unwrap_or((line, ""));
        let verb = verb.to_ascii_uppercase();
        verbs.push(verb.clone());
        let answer = match verb.as_str() {
            "EHLO" => {
                arg.clone_into(&mut helo);
                format!("250-karat-sink\r\n250-SIZE {MAX_SIZE}\r\n250-8BITMIME\r\n250 AUTH PLAIN")
            }
            "HELO" => {
                arg.clone_into(&mut helo);
                "250 karat-sink".into()
            }
            "AUTH" => match plain_credentials(arg) {
                Some((name, password)) if password == PASSWORD => {
                    user = Some(name);
                    "235 2.7.0 Authentication successful".into()
                }
                Some(_) => "535 5.7.8 Authentication failed".into(),
                None => "501 5.5.4 Syntax error".into(),
            },
            // Like a real server: an unfinished envelope must be dropped with RSET first.
            "MAIL" if mail.is_some() => "503 5.5.1 Error: nested MAIL command".into(),
            "MAIL" => match path(arg, "FROM:") {
                Some((_, params)) if declared_size(&params) > MAX_SIZE => TOO_BIG.into(),
                Some(sender) => {
                    mail = Some(sender);
                    rcpt.clear();
                    "250 2.1.0 Ok".into()
                }
                None => "501 5.5.4 Syntax error".into(),
            },
            "RCPT" => match path(arg, "TO:") {
                Some(_) if mail.is_none() => "503 5.5.1 Need MAIL command".into(),
                Some((to, _)) if to.starts_with(REFUSED) => {
                    format!("550 5.1.1 <{to}>: Recipient address rejected")
                }
                Some((to, _)) => {
                    rcpt.push(to);
                    "250 2.1.5 Ok".into()
                }
                None => "501 5.5.4 Syntax error".into(),
            },
            "DATA" if rcpt.is_empty() => "503 5.5.1 Need RCPT command".into(),
            "DATA" => {
                reply(&mut io, "354 End data with <CR><LF>.<CR><LF>").await?;
                let Some(data) = read_data(&mut io).await? else {
                    break;
                };
                let (from, params) = mail.take().unwrap_or_default();
                let rcpt = std::mem::take(&mut rcpt);
                if data.len() > MAX_SIZE {
                    TOO_BIG.into()
                } else {
                    record(Record::Mail {
                        peer: peer.to_owned(),
                        user: user.clone(),
                        from,
                        params,
                        rcpt,
                        data: String::from_utf8_lossy(&data).into_owned(),
                    })?;
                    "250 2.0.0 Ok".into()
                }
            }
            "RSET" => {
                mail = None;
                rcpt.clear();
                "250 2.0.0 Ok".into()
            }
            "NOOP" => "250 2.0.0 Ok".into(),
            "QUIT" => "221 2.0.0 Bye".into(),
            _ => "502 5.5.2 Command not recognized".into(),
        };
        reply(&mut io, &answer).await?;
        if verb == "QUIT" {
            break;
        }
    }
    record(Record::Session {
        peer: peer.to_owned(),
        helo,
        user,
        verbs,
    })
}

const TOO_BIG: &str = "552 5.3.4 Message size exceeds fixed limit";

async fn reply<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    text: &str,
) -> io::Result<()> {
    io.write_all(format!("{text}\r\n").as_bytes()).await?;
    io.flush().await
}

/// One line with its ending; `None` = connection closed.
async fn read_line<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    io.take(MAX_LINE as u64)
        .read_until(b'\n', &mut line)
        .await?;
    match line.last() {
        Some(b'\n') => Ok(Some(line)),
        Some(_) if line.len() == MAX_LINE => Err(io::Error::other("line too long")),
        _ => Ok(None),
    }
}

/// `DATA` contents up to the `.` line. Anything above [`MAX_SIZE`] is still read to the end but not stored.
async fn read_data<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
) -> io::Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    while let Some(line) = read_line(io).await? {
        if line == b".\r\n" {
            return Ok(Some(data));
        }
        if data.len() <= MAX_SIZE {
            data.extend_from_slice(line.strip_prefix(b".").unwrap_or(&line));
        }
    }
    Ok(None)
}

/// `AUTH PLAIN <base64>` with an initial response: `<identity>\0<user>\0<password>` (RFC 4616).
fn plain_credentials(arg: &str) -> Option<(String, String)> {
    let (mechanism, initial) = arg.split_once(' ')?;
    if !mechanism.eq_ignore_ascii_case("PLAIN") {
        return None;
    }
    let raw = karat_auth::b64::py_b64decode(initial.as_bytes()).ok()?;
    let raw = String::from_utf8(raw).ok()?;
    let mut parts = raw.splitn(3, '\0').skip(1);
    Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
}

/// `FROM:<address> PARAM...` or `TO:<address> PARAM...`: the address without angle brackets and the parameters in
/// upper case.
fn path(arg: &str, keyword: &str) -> Option<(String, Vec<String>)> {
    let head = arg.get(..keyword.len())?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let (address, params) = arg[keyword.len()..]
        .trim_start()
        .strip_prefix('<')?
        .split_once('>')?;
    Some((
        address.to_owned(),
        params
            .split_whitespace()
            .map(str::to_ascii_uppercase)
            .collect(),
    ))
}

fn declared_size(params: &[String]) -> usize {
    params
        .iter()
        .find_map(|p| p.strip_prefix("SIZE=")?.parse().ok())
        .unwrap_or(0)
}

/// Emails in the sink record since it was opened, split per side by the host in the `X-Frappe-Site` header (the
/// sender's `get_url()`). The request address and the site address of one side have the same host; the port is not
/// read.
#[derive(Debug)]
pub struct Mailbox {
    tail: LogTail,
    /// The host of each side that may send; `None` = that side is not running at the moment.
    hosts: [Option<String>; 2],
    mails: [Vec<Value>; 2],
}

impl Mailbox {
    pub fn open(log: &Path, hosts: [Option<&str>; 2]) -> Result<Self, String> {
        let hosts = hosts.map(|h| h.map(|h| host_of(h).to_owned()));
        if hosts[0] == hosts[1] {
            return Err(format!(
                "both sides have the same host ({hosts:?}): emails cannot be assigned to a side"
            ));
        }
        Ok(Self {
            tail: LogTail::at_end(log),
            hosts,
            mails: Default::default(),
        })
    }

    /// Read new emails. An email without `X-Frappe-Site` or from another host is an error, not an email to skip.
    pub fn read(&mut self) -> Result<(), String> {
        let lines = self.tail.read_new();
        if let Some(e) = &self.tail.error {
            return Err(format!("SMTP sink log: {e}"));
        }
        let mut stray = Vec::new();
        for line in lines {
            let record = serde_json::from_str(&line).map_err(|e| format!("SMTP sink log: {e}"))?;
            let Record::Mail {
                peer,
                user,
                from,
                params,
                rcpt,
                data,
            } = record
            else {
                continue;
            };
            let mut mail = mime_norm::parse(&data);
            mail["envelope"] = json!({"user": user, "from": from, "params": params, "rcpt": rcpt});
            let site = mail["headers"]["X-Frappe-Site"]
                .as_str()
                .unwrap_or_default();
            let host = Some(host_of(site));
            match self.hosts.iter().position(|h| h.as_deref() == host) {
                Some(side) => self.mails[side].push(mail),
                None if site.is_empty() => stray.push(format!(
                    "email from client {peer} without an X-Frappe-Site header: {}",
                    summary(&mail)
                )),
                None => stray.push(format!(
                    "email from client {peer} with X-Frappe-Site `{site}`, which is not the host of a running side: {}",
                    summary(&mail)
                )),
            }
        }
        if stray.is_empty() {
            Ok(())
        } else {
            Err(stray.join("; "))
        }
    }

    pub fn count(&self, side: usize) -> usize {
        self.mails[side].len()
    }

    /// Take the emails of one side, sorted by recipient, then subject (the order of arrival depends on timing).
    pub fn take(&mut self, side: usize) -> Vec<Value> {
        let mut mails = std::mem::take(&mut self.mails[side]);
        mails.sort_by_cached_key(summary);
        mails
    }
}

/// Recipient, subject, and sender: for email order and error messages. The contents are left out, because they can
/// hold links with a token.
pub fn summary(mail: &Value) -> String {
    let envelope = &mail["envelope"];
    format!(
        "{} {} from {}",
        envelope["rcpt"], mail["headers"]["Subject"], envelope["from"]
    )
}

/// Host without scheme, port, and path.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split([':', '/']).next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Run the client dialogue `sent` and return (server answers, record).
    async fn talk(sent: &str) -> (String, Vec<Record>) {
        let (client, server) = tokio::io::duplex(4 * MAX_SIZE);
        let (mut rd, mut wr) = tokio::io::split(client);
        wr.write_all(sent.as_bytes()).await.unwrap();
        wr.shutdown().await.unwrap();
        let mut records = Vec::new();
        session(server, "10.0.2.5", |r| {
            records.push(r);
            Ok(())
        })
        .await
        .unwrap();
        let mut answer = String::new();
        rd.read_to_string(&mut answer).await.unwrap();
        (answer, records)
    }

    fn codes(answer: &str) -> Vec<&str> {
        answer
            .lines()
            .filter(|l| l.as_bytes().get(3) == Some(&b' '))
            .map(|l| &l[..3])
            .collect()
    }

    #[tokio::test]
    async fn message_recorded_with_exact_envelope_and_content() {
        // The second Base64 = `\0kt\0Karat#Sink1`; the first is the same plus one `\n` at the end of the password.
        let (answer, records) = talk(
            "ehlo [127.0.1.1]\r\nAUTH PLAIN AGt0AEthcmF0I1NpbmsxCg==\r\nAUTH PLAIN AGt0AEthcmF0I1Npbmsx\r\n\
             mail FROM:<a@example.com> size=20\r\nrcpt TO:<b@example.com>\r\nrcpt TO:<refuse-c@example.com>\r\n\
             data\r\nSubject: x\r\n\r\n..titik\r\nakhir\r\n.\r\nNOOP\r\nquit\r\n",
        )
        .await;
        assert_eq!(
            codes(&answer),
            [
                "220", "250", "535", "235", "250", "250", "550", "354", "250", "250", "221"
            ],
            "{answer}"
        );
        let user = Some("kt".to_owned());
        assert_eq!(
            records,
            [
                Record::Mail {
                    peer: "10.0.2.5".into(),
                    user: user.clone(),
                    from: "a@example.com".into(),
                    params: vec!["SIZE=20".into()],
                    rcpt: vec!["b@example.com".into()],
                    data: "Subject: x\r\n\r\n.titik\r\nakhir\r\n".into(),
                },
                Record::Session {
                    peer: "10.0.2.5".into(),
                    helo: "[127.0.1.1]".into(),
                    user,
                    verbs: [
                        "EHLO", "AUTH", "AUTH", "MAIL", "RCPT", "RCPT", "DATA", "NOOP", "QUIT"
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                },
            ]
        );
    }

    #[tokio::test]
    async fn wrong_order_and_too_large_message_rejected() {
        let line = "x".repeat(MAX_LINE / 2);
        let big = vec![line.as_str(); 2 * MAX_SIZE / MAX_LINE].join("\r\n");
        let (answer, records) = talk(&format!(
            "HELO h\r\nRCPT TO:<b@example.com>\r\nMAIL FROM:<>\r\nDATA\r\nMAIL FROM:<a@example.com>\r\n\
             RCPT TO:<b@example.com>\r\nDATA\r\n{big}\r\n.\r\nMAIL FROM:<a@example.com> SIZE={}\r\nSTARTTLS\r\n",
            MAX_SIZE + 1,
        ))
        .await;
        assert_eq!(
            codes(&answer),
            [
                "220", "250", "503", "250", "503", "503", "250", "354", "552", "552", "502"
            ],
            "{answer}"
        );
        // A client that leaves without QUIT is still recorded as a session, without a message.
        assert!(matches!(
            records.as_slice(),
            [Record::Session { user: None, .. }]
        ));
    }

    #[test]
    fn public_address_and_privileged_port_rejected() {
        for listen in ["0.0.0.0:20461", "8.8.8.8:20461", "127.0.0.1:25"] {
            let args = SmtpSinkArgs {
                listen: vec![listen.parse().unwrap()],
                out: None,
            };
            assert!(run(&args).is_err(), "{listen}");
        }
    }

    /// A second sink on the same port fails without emptying the record of the first sink.
    #[test]
    fn port_in_use_does_not_delete_records() {
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let path = std::env::temp_dir().join(format!("karat-sink-{}.jsonl", std::process::id()));
        std::fs::write(&path, "isi").unwrap();
        let args = SmtpSinkArgs {
            listen: vec![taken.local_addr().unwrap()],
            out: Some(path.clone()),
        };
        assert!(run(&args).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "isi");
        std::fs::remove_file(&path).unwrap();
    }

    /// Emails are split by the `X-Frappe-Site` host; one without the header or from another host makes the read fail.
    #[test]
    fn emails_are_split_by_site() {
        let path = std::env::temp_dir().join(format!("karat-mailbox-{}.jsonl", std::process::id()));
        let write = |mails: &[(&str, &str, &str)]| {
            let mut file = std::fs::OpenOptions::new();
            let file = file.create(true).append(true).open(&path).unwrap();
            let log = Log(Arc::new(Mutex::new(Box::new(file))));
            for (site, to, subject) in mails {
                let record = Record::Mail {
                    peer: "p".into(),
                    user: Some("masuk".into()),
                    from: "a@contoh.id".into(),
                    params: vec![],
                    rcpt: vec![(*to).into()],
                    data: format!("{site}Subject: {subject}\r\n\r\nisi\r\n"),
                };
                log.write(&record).unwrap();
            }
        };
        write(&[("", "lama@contoh.id", "before open")]);
        let hosts = [Some("oracle.localhost"), Some("karat.localhost")];
        let mut mailbox = Mailbox::open(&path, hosts).unwrap();
        let (a, b) = (
            "X-Frappe-Site: http://oracle.localhost:20711\r\n",
            "X-Frappe-Site: http://karat.localhost\r\n",
        );
        write(&[
            (a, "z@contoh.id", "1"),
            (b, "c@contoh.id", "2"),
            (a, "c@contoh.id", "2"),
            (a, "c@contoh.id", "1"),
        ]);
        mailbox.read().unwrap();
        assert_eq!((mailbox.count(0), mailbox.count(1)), (3, 1));
        let mails = mailbox.take(0);
        let envelope =
            json!({"user": "masuk", "from": "a@contoh.id", "params": [], "rcpt": ["c@contoh.id"]});
        assert_eq!(mails[0]["envelope"], envelope);
        let fields = mails[0].as_object().unwrap().keys();
        assert!(
            fields
                .clone()
                .all(|k| mime_norm::FIELDS.contains(&k.as_str()))
        );
        // Except `bare_newlines`, which is present only when needed.
        assert_eq!(fields.len(), mime_norm::FIELDS.len() - 1);
        let order: Vec<String> = mails.iter().map(summary).collect();
        assert_eq!(
            order,
            [
                r#"["c@contoh.id"] "1" from "a@contoh.id""#,
                r#"["c@contoh.id"] "2" from "a@contoh.id""#,
                r#"["z@contoh.id"] "1" from "a@contoh.id""#
            ]
        );
        assert_eq!((mailbox.count(0), mailbox.count(1)), (0, 1));

        write(&[("", "d@contoh.id", "x")]);
        let e = mailbox.read().unwrap_err();
        assert!(
            e.contains("d@contoh.id") && e.contains("without an X-Frappe-Site header"),
            "{e}"
        );
        write(&[(
            "X-Frappe-Site: http://lain.localhost\r\n",
            "d@contoh.id",
            "x",
        )]);
        assert!(mailbox.read().unwrap_err().contains("lain.localhost"));
        // Phase of one side: an email from the other side does not belong to it.
        let mut single = Mailbox::open(&path, [None, hosts[1]]).unwrap();
        write(&[(a, "e@contoh.id", "x")]);
        assert!(single.read().is_err());
        assert!(Mailbox::open(&path, [hosts[0], Some("oracle.localhost:8020")]).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
