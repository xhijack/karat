//! The SMTP session of `account_smtp.rs` (M6 S11b) against a fake server on 127.0.0.1. No DB needed.
//!
//! - Error texts equal smtplib: `m6s11_smtp_golden.json`, made by `m6s11_smtp_golden.py` with the oracle's Python.
//! - The TLS certificate is always checked, with direct SSL as well as STARTTLS (DEV-70).
//! - An address or name with CR/LF never becomes an SMTP command, and the password does not appear in errors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_email::account_smtp::{SendError, Session, SmtpConfig};
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, BufReader,
};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::pem::PemObject as _;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

const TEST_PASSWORD: &str = "sandi-uji";
const GOLDEN: &str = include_str!("m6s11_smtp_golden.json");
const CERTS: &str = include_str!("m6s11_tls/certs.json");

type Lines = Arc<Mutex<Vec<String>>>;

/// How the server answers; the `script` keys are the same as in `m6s11_smtp_golden.py`.
#[derive(Clone, Default)]
struct Server {
    script: Json,
    /// The name of the certificate in `certs.json` for direct SSL or STARTTLS.
    cert: &'static str,
    starttls: bool,
    /// Send this reply in the same packet as the 220 of STARTTLS.
    injected: &'static str,
}

/// The state of the connection after one reply.
enum Io {
    Open,
    Closed,
    Reset,
}

/// A connection that ended, or one that the caller continues.
enum Ended<S> {
    Closed,
    Reset(S),
    Tls(S),
}

async fn reply<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    answer: &Json,
    latin1: bool,
    lines: &Lines,
) -> Io {
    if let Some(all) = answer.as_array() {
        for (i, one) in all.iter().enumerate() {
            // An empty line = the client stopped answering.
            if i > 0 && line(io, lines).await.is_none() {
                return Io::Closed;
            }
            Box::pin(reply(io, one, latin1, lines)).await;
        }
        return Io::Open;
    }
    let long = format!("250 {}", "x".repeat(9000));
    let text = match answer.as_str().unwrap() {
        "HANG" => {
            let _ = io.read_to_end(&mut Vec::new()).await;
            return Io::Closed;
        }
        "RESET" => {
            // An RST that arrives before the client has finished connecting fails its connect, not the read of the
            // reply.
            tokio::time::sleep(Duration::from_millis(200)).await;
            return Io::Reset;
        }
        "LONG" => long.as_str(),
        text => text,
    };
    let open = !text.ends_with("CLOSE");
    let text = match text.strip_suffix("CLOSE") {
        Some(text) => text.to_owned(),
        None => format!("{text}\r\n"),
    };
    let bytes: Vec<u8> = if latin1 {
        text.chars().map(|c| u8::try_from(c).unwrap()).collect()
    } else {
        text.into_bytes()
    };
    if io.write_all(&bytes).await.is_ok() && open {
        Io::Open
    } else {
        Io::Closed
    }
}

/// One line from the client, recorded in `lines`; `None` = the connection was closed.
async fn line<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut BufReader<S>,
    lines: &Lines,
) -> Option<String> {
    let mut line = String::new();
    if io.read_line(&mut line).await.ok()? == 0 {
        return None;
    }
    lines.lock().unwrap().push(line.clone());
    Some(line)
}

/// One connection until it breaks, or until STARTTLS is answered. After STARTTLS (`greet` = false) the keys
/// `TLS <command>` take precedence.
async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    server: &Server,
    lines: &Lines,
    greet: bool,
) -> Ended<S> {
    let mut io = BufReader::new(stream);
    let script = &server.script;
    let latin1 = script["latin1"].as_bool().unwrap_or(false);
    let answer = |key: &str, default: &str| {
        let tls = script.get(format!("TLS {key}")).filter(|_| !greet);
        let found = tls.or_else(|| script.get(key)).cloned();
        found.unwrap_or_else(|| default.into())
    };
    macro_rules! reply {
        ($answer:expr) => {
            match reply(&mut io, &$answer, latin1, lines).await {
                Io::Open => {}
                Io::Closed => return Ended::Closed,
                Io::Reset => return Ended::Reset(io.into_inner()),
            }
        };
    }
    if greet {
        reply!(answer("greeting", "220 uji"));
    }
    while let Some(text) = line(&mut io, lines).await {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut verb = words.first().unwrap_or(&"").to_ascii_uppercase();
        if verb == "AUTH" {
            verb = format!("AUTH {}", words.get(1).unwrap_or(&""));
        }
        if verb == "AUTH LOGIN" && !script[&verb].is_array() {
            if words.len() == 2 {
                reply!(Json::from("334 VXNlcm5hbWU6"));
                let _ = line(&mut io, lines).await;
            }
            reply!(Json::from("334 UGFzc3dvcmQ6"));
            let _ = line(&mut io, lines).await;
        }
        if verb == "STARTTLS" && server.starttls {
            let go = format!("220 lanjut{}", server.injected);
            reply!(Json::from(go));
            return Ended::Tls(io.into_inner());
        }
        let default = match verb.as_str() {
            "DATA" => "354 lanjut",
            "EHLO" if server.starttls => "250-uji\r\n250 STARTTLS",
            _ => "250 ok",
        };
        reply!(answer(&verb, default));
        if verb == "DATA" && script.get("DATA").is_none() {
            let body = Lines::default();
            loop {
                match line(&mut io, &body).await.as_deref() {
                    Some(".\r\n") => break,
                    Some(_) => {}
                    None => return Ended::Closed,
                }
            }
            reply!(answer(".", "250 ok"));
        }
    }
    Ended::Closed
}

// The provider `ring` is the one Karat uses (docs/deps.md). rustls marks it deprecated only because it has no
// post-quantum key exchange.
#[allow(deprecated)]
fn acceptor(cert: &str) -> TlsAcceptor {
    let certs: Json = serde_json::from_str(CERTS).unwrap();
    let pem = |key: &str| certs[key].as_str().unwrap().as_bytes().to_vec();
    let chain = vec![CertificateDer::from_pem_slice(&pem(cert)).unwrap()];
    let key = PrivateKeyDer::from_pem_slice(&pem("key")).unwrap();
    let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

/// A server for one connection; returns the port and all command lines it received.
async fn start(server: Server) -> (i64, Lines) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port().into();
    let lines = Lines::default();
    let seen = lines.clone();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut greet = true;
        let stream = if server.starttls || server.cert.is_empty() {
            greet = false;
            match serve(stream, &server, &seen, true).await {
                Ended::Tls(stream) => stream,
                Ended::Reset(stream) => return stream.set_zero_linger().unwrap(),
                Ended::Closed => return,
            }
        } else {
            stream
        };
        if let Ok(tls) = acceptor(server.cert).accept(stream).await {
            serve(tls, &server, &seen, greet).await;
        }
    });
    (port, lines)
}

fn config(host: &str, port: i64) -> SmtpConfig {
    SmtpConfig {
        account: "Uji".into(),
        server: host.into(),
        port,
        login: "user".into(),
        password: None,
        use_ssl: false,
        use_tls: false,
        ehlo_after_auth: true,
        dsn_notify: None,
        timeout: Duration::from_secs(1),
    }
}

/// The error text and the lines the client sent. Cases with TLS (`ssl`) run in a process that trusts the test CA.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn error_text_matches_smtplib() {
    let trusted = std::env::var_os("M6S11_TLS").is_some();
    let ssl = |case: &Json| case["script"]["ssl"].as_bool().unwrap_or(false);
    let mut cases: Vec<Json> = serde_json::from_str(GOLDEN).unwrap();
    cases.retain(|case| ssl(case) == trusted);
    assert!(cases.len() >= if trusted { 2 } else { 42 });
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let script = case["script"].clone();
        let mut config = config("127.0.0.1", 0);
        config.use_tls = script["tls"].as_bool().unwrap_or(false);
        config.password = script["auth"].as_bool().and(Some(TEST_PASSWORD.to_owned()));
        config.use_ssl = trusted;
        // The EHLO after AUTH comes from Frappe, not smtplib.
        config.ehlo_after_auth = false;
        let server = Server {
            script,
            cert: if trusted { "valid" } else { "" },
            ..Server::default()
        };
        let (port, lines) = start(server).await;
        config.port = port;
        let lines = || lines.lock().unwrap().clone();
        let sent_lines;
        let error = match Session::open(&config).await {
            Err(e) => {
                sent_lines = lines();
                Some(e)
            }
            Ok(mut session) => {
                let mail = b"Subject: x\r\n\r\nisi\r\n";
                let sent = session.send("a@contoh.id", "b@contoh.id", mail, "q1").await;
                sent_lines = lines();
                let alive = case["alive"].as_bool().unwrap();
                assert_eq!(session.is_alive().await, alive, "{name}: session alive");
                sent.err()
            }
        };
        let text = error.as_ref().map(ToString::to_string);
        assert_eq!(text.as_deref(), case["error"].as_str(), "{name}");
        assert!(!text.unwrap_or_default().contains(TEST_PASSWORD), "{name}");
        let sent_lines = sent_lines.iter().map(|l| match l.strip_suffix("\r\n") {
            Some(l) if l.starts_with("EHLO ") => "EHLO",
            l => l.unwrap(),
        });
        let expected = case["lines"].as_array().unwrap().iter();
        let mut expected: Vec<&str> = expected.map(|l| l.as_str().unwrap()).collect();
        if name == "DATA rejected" {
            // Karat also cancels the sender and recipient (DEV-94).
            expected.push("RSET");
        }
        assert_eq!(sent_lines.collect::<Vec<_>>(), expected, "{name}");
    }
    if !trusted {
        with_trusted_ca("error_text_matches_smtplib");
    }
}

/// The error of opening a session with a password against `script`, and all lines the server received.
async fn open_error(script: Json) -> (String, String) {
    let server = Server {
        script,
        ..Server::default()
    };
    let (port, lines) = start(server).await;
    let mut config = config("127.0.0.1", port);
    config.password = Some(TEST_PASSWORD.into());
    let e = Session::open(&config).await.err().unwrap().to_string();
    (e, lines.lock().unwrap().join(""))
}

/// A server that only offers CRAM-MD5 or rejects EHLO is answered with an error that names the cause (DEV-94). A 503 to
/// AUTH is a success according to smtplib, then `SMTPServer.session` rejects it (`res[0] != 235`).
#[tokio::test]
async fn unsupported_server() {
    let open = open_error;
    let (e, lines) = open(serde_json::json!({"EHLO": "250-uji\r\n250 AUTH CRAM-MD5"})).await;
    assert_eq!(
        e,
        "smtplib.SMTPException: No suitable authentication method found. The server offers CRAM-MD5; Karat supports \
         PLAIN and LOGIN."
    );
    assert!(!lines.contains("AUTH"), "{lines}");
    let (e, _) = open(serde_json::json!({"EHLO": "502 5.5.2 apa"})).await;
    assert_eq!(
        e,
        "smtplib.SMTPHeloError: (502, b'5.5.2 apa') The server does not accept EHLO."
    );
    let both = "250-uji\r\n250 AUTH PLAIN LOGIN";
    let (e, lines) = open(serde_json::json!({"EHLO": both, "AUTH PLAIN": "503 5.5.1 sudah"})).await;
    assert_eq!(e, "frappe.exceptions.OutgoingEmailError: 5.5.1 sudah");
    assert!(!lines.contains("AUTH LOGIN"), "{lines}");
}

/// A server that quotes the command it rejects does not carry the password into the error text, in any form.
#[tokio::test]
async fn password_quoted_by_server_is_hidden() {
    use base64::Engine as _;
    let encode = |text: String| base64::engine::general_purpose::STANDARD.encode(text);
    let (plain, login) = (
        encode(format!("\0user\0{TEST_PASSWORD}")),
        encode(TEST_PASSWORD.to_owned()),
    );
    for (mechanism, quoted) in [
        ("PLAIN", plain.as_str()),
        ("PLAIN", TEST_PASSWORD),
        ("LOGIN", login.as_str()),
        ("LOGIN", TEST_PASSWORD),
    ] {
        let (e, _) = open_error(serde_json::json!({
            "EHLO": format!("250-uji\r\n250 AUTH {mechanism}"),
            format!("AUTH {mechanism}"): format!("500 5.5.2 tidak dikenal: \"{quoted}\""),
        }))
        .await;
        let expected = "smtplib.SMTPAuthenticationError: (500, b'***')";
        assert_eq!(e, expected, "{mechanism} {quoted}");
    }
}

/// A connection that breaks while the content is sent, and a reply that never ends.
#[tokio::test]
async fn large_content_and_replies() {
    let line = format!("550-{}\r\n", "x".repeat(1000));
    for (script, size, expected) in [
        (
            serde_json::json!({"DATA": "354 lanjut\r\nCLOSE"}),
            16 << 20,
            "smtplib.SMTPServerDisconnected: Server not connected",
        ),
        (
            serde_json::json!({"RCPT": format!("{}550 akhir", line.repeat(70))}),
            1,
            "smtplib.SMTPResponseException: (500, 'Line too long.')",
        ),
    ] {
        let server = Server {
            script,
            ..Server::default()
        };
        let (port, _) = start(server).await;
        let mut session = Session::open(&config("127.0.0.1", port)).await.unwrap();
        let mail = vec![b'x'; size];
        let e = session
            .send("a@contoh.id", "b@contoh.id", &mail, "q1")
            .await;
        assert_eq!(e.unwrap_err().to_string(), expected);
        let e = session.send("a@contoh.id", "b@contoh.id", b"x", "q1").await;
        assert_eq!(
            e.unwrap_err().to_string(),
            "smtplib.SMTPServerDisconnected: please run connect() first"
        );
    }
}

/// `use_tls` against a server without STARTTLS stops before AUTH: the password is never sent without encryption.
#[tokio::test]
async fn password_not_sent_without_starttls() {
    let server = Server {
        script: serde_json::json!({"EHLO": "250-uji\r\n250 AUTH PLAIN LOGIN", "AUTH PLAIN": "235 ok"}),
        ..Server::default()
    };
    let (port, lines) = start(server).await;
    let mut config = config("127.0.0.1", port);
    config.use_tls = true;
    config.password = Some(TEST_PASSWORD.into());
    let e = Session::open(&config).await.err().unwrap().to_string();
    assert!(e.contains("STARTTLS extension not supported"), "{e}");
    let lines = lines.lock().unwrap().join("");
    assert!(
        !lines.contains("AUTH") && !e.contains(TEST_PASSWORD),
        "{lines}"
    );
}

/// A rejected recipient does not stop the next recipient in the same session, and the email content arrives intact with
/// CRLF.
#[tokio::test]
async fn second_recipient_still_sent() {
    use karat_difftest::smtp_sink::{REFUSED, Record, session};
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port().into();
    let sink = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut records = Vec::new();
        session(stream, "uji", |r| {
            records.push(r);
            Ok(())
        })
        .await
        .unwrap();
        records
    });
    let mut smtp = Session::open(&config("127.0.0.1", port)).await.unwrap();
    let refused = format!("{REFUSED}@contoh.id");
    let e = smtp.send("a@contoh.id", &refused, b"satu", "q1").await;
    assert!(matches!(e, Err(SendError::RecipientRefused(_))), "{e:?}");
    // Two addresses in one recipient (`always_bcc`) are not sent to the first one only.
    let two = "arsip@contoh.id, bos@contoh.id";
    let e = smtp.send("a@contoh.id", two, b"satu", "q1").await;
    assert_eq!(
        e.unwrap_err().to_string(),
        "smtplib.SMTPRecipientsRefused: 'arsip@contoh.id, bos@contoh.id' cannot be used in an SMTP command"
    );
    let sent = smtp
        .send("a@contoh.id", "b@contoh.id", b"dua\n.tiga", "q1")
        .await;
    sent.unwrap();
    smtp.quit().await;
    let mails: Vec<_> = sink
        .await
        .unwrap()
        .into_iter()
        .filter_map(|r| match r {
            Record::Mail { rcpt, data, .. } => Some((rcpt, data)),
            Record::Session { .. } => None,
        })
        .collect();
    assert_eq!(
        mails,
        [(vec!["b@contoh.id".into()], "dua\r\n.tiga\r\n".into())]
    );
}

/// SIZE and DSN: the parameters are only sent if the server offers them, and a message that is too large is not sent.
#[tokio::test]
async fn size_and_dsn() {
    for (ehlo, mail, rcpt) in [
        (
            "250-uji\r\n250-SIZE 20\r\n250 DSN",
            "MAIL FROM:<a@contoh.id> size=5 RET=FULL ENVID=q1\r\n",
            "RCPT TO:<b@contoh.id> NOTIFY=SUCCESS,FAILURE\r\n",
        ),
        (
            "250 uji",
            "MAIL FROM:<a@contoh.id>\r\n",
            "RCPT TO:<b@contoh.id>\r\n",
        ),
    ] {
        let server = Server {
            script: serde_json::json!({ "EHLO": ehlo }),
            ..Server::default()
        };
        let (port, lines) = start(server).await;
        let mut config = config("127.0.0.1", port);
        config.dsn_notify = Some("SUCCESS,FAILURE".into());
        let mut session = Session::open(&config).await.unwrap();
        let sent = session.send("Nama <a@contoh.id>", "b@contoh.id", b"x\r\n\r\n", "q1");
        sent.await.unwrap();
        {
            let lines = lines.lock().unwrap();
            assert_eq!(lines[lines.len() - 3..], [mail, rcpt, "DATA\r\n"]);
        }
        let large = session
            .send("a@contoh.id", "b@contoh.id", &[b'x'; 21], "q1")
            .await;
        assert_eq!(large.is_err(), ehlo.contains("SIZE"));
        if let Err(e) = large {
            assert_eq!(
                e.to_string(),
                "frappe.exceptions.ValidationError: Email size 0.00 MB exceeds the maximum allowed size of 0.00 MB"
            );
            assert!(session.is_alive().await);
        }
    }
}

/// CR/LF in the sender, recipient, queue name, DSN options, and login never becomes a command.
#[tokio::test]
async fn cr_lf_does_not_become_a_command() {
    const CR_LF: &str = "\r\nRCPT TO:<curi@contoh.id>\r\nX";
    let ehlo = "250-uji\r\n250-DSN\r\n250 AUTH PLAIN";
    let server = Server {
        script: serde_json::json!({"EHLO": ehlo, "AUTH PLAIN": "235 ok"}),
        ..Server::default()
    };
    let (port, lines) = start(server).await;
    let mut config = config("127.0.0.1", port);
    config.account = CR_LF.into();
    config.login = CR_LF.into();
    config.password = Some(format!("{TEST_PASSWORD}{CR_LF}"));
    config.dsn_notify = Some(format!("NEVER{CR_LF}"));
    let mut session = Session::open(&config).await.unwrap();
    let (a, b) = ("a@contoh.id", "b@contoh.id");
    let own = str::to_owned;
    let refused = "smtplib.SMTPRecipientsRefused";
    for (from, to, queue, class) in [
        (format!("{a}{CR_LF}"), own(b), own("q1"), "ValueError"),
        (format!("{CR_LF} <{a}>"), own(b), own("q1"), "ValueError"),
        (own(a), format!("{b}{CR_LF}"), own("q1"), refused),
        (own(a), format!("<{b}>{CR_LF}"), own("q1"), refused),
        (own(a), own(b), format!("q1{CR_LF}"), "ValueError"),
        (own(a), own(b), own("q1"), "ValueError"),
    ] {
        let e = session.send(&from, &to, b"x", &queue).await.unwrap_err();
        assert!(e.to_string().starts_with(&format!("{class}: ")), "{e}");
    }
    assert!(session.is_alive().await);
    let lines = lines.lock().unwrap();
    let verbs: Vec<&str> = lines.iter().filter_map(|l| l.split(' ').next()).collect();
    assert_eq!(verbs, ["EHLO", "AUTH", "EHLO", "NOOP\r\n"], "{lines:?}");
}

/// A host with CR/LF fails at name resolution, before there is a connection.
#[tokio::test]
async fn host_with_cr_lf_rejected() {
    let e = Session::open(&config("127.0.0.1\r\nEHLO x", 25)).await;
    assert!(e.is_err());
}

/// `localhost` with the test CA is only accepted if its CA is trusted. The CA is read through `SSL_CERT_FILE` as in
/// production, so the "trusted" part runs in a second process.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tls_certificate_is_verified() {
    let trusted = std::env::var_os("M6S11_TLS").is_some();
    for starttls in [false, true] {
        for (cert, host, expected) in [
            ("valid", "localhost", None),
            ("valid", "127.0.0.1", None),
            ("expired", "localhost", Some("certificate expired")),
            ("other_host", "localhost", Some("not valid for name")),
        ] {
            // The validity period is checked before the issuer.
            let expected = if trusted || cert == "expired" {
                expected
            } else {
                Some("UnknownIssuer")
            };
            let server = Server {
                cert,
                starttls,
                ..Server::default()
            };
            let (port, lines) = start(server).await;
            let mut config = config(host, port);
            config.use_ssl = !starttls;
            config.use_tls = starttls;
            config.password = expected.map(|_| TEST_PASSWORD.to_owned());
            let what = format!("{cert} {host} starttls={starttls} trusted={trusted}");
            match (Session::open(&config).await, expected) {
                (Ok(mut session), None) => {
                    let sent = session.send("a@contoh.id", "b@contoh.id", b"x", "q1").await;
                    sent.expect(&what);
                }
                (Err(e), Some(expected)) => {
                    assert!(e.to_string().contains(expected), "{what}: {e}");
                    let lines = lines.lock().unwrap().join("");
                    assert!(!lines.contains("AUTH"), "{what}: {lines}");
                }
                (Ok(_), Some(_)) => panic!("{what}: accepted"),
                (Err(e), None) => panic!("{what}: {e}"),
            }
        }
    }
    if trusted {
        // TLS closed without a goodbye is the same as a normal end of the connection.
        let server = Server {
            cert: "valid",
            script: serde_json::json!({"MAIL": "CLOSE"}),
            ..Server::default()
        };
        let mut config = config("localhost", start(server).await.0);
        config.use_ssl = true;
        let mut session = Session::open(&config).await.unwrap();
        let e = session.send("a@contoh.id", "b@contoh.id", b"x", "q1").await;
        assert_eq!(
            e.unwrap_err().to_string(),
            "smtplib.SMTPServerDisconnected: Connection unexpectedly closed"
        );
    } else {
        with_trusted_ca("tls_certificate_is_verified");
    }
}

/// Run the test `name` in a second process that trusts the test CA.
fn with_trusted_ca(name: &str) {
    let certs: Json = serde_json::from_str(CERTS).unwrap();
    let ca = std::env::temp_dir().join(format!("m6s11-ca-{}-{name}.pem", std::process::id()));
    std::fs::write(&ca, certs["ca"].as_str().unwrap()).unwrap();
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env("SSL_CERT_FILE", &ca)
        .env("M6S11_TLS", "1")
        .output()
        .unwrap();
    std::fs::remove_file(&ca).unwrap();
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && out.contains("1 passed"), "{out}");
}

/// What the server sends before encryption is not used after it: a reply that rides along in the packet of the STARTTLS
/// 220 is discarded, and the server capabilities are read again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starttls_discards_unencrypted_data() {
    if std::env::var_os("M6S11_TLS").is_none() {
        return with_trusted_ca("starttls_discards_unencrypted_data");
    }
    let auth = "250-uji\r\n250 AUTH PLAIN";
    for (injected, plain, tls, expected) in [
        ("\r\n250 palsu", "250-uji\r\n250 STARTTLS", auth, None),
        (
            "",
            "250-uji\r\n250-STARTTLS\r\n250 AUTH PLAIN",
            "250 uji",
            Some("smtplib.SMTPNotSupportedError: SMTP AUTH extension not supported by server."),
        ),
    ] {
        let server = Server {
            cert: "valid",
            starttls: true,
            injected,
            script: serde_json::json!({"EHLO": plain, "TLS EHLO": tls, "AUTH PLAIN": "235 ok"}),
        };
        let (port, lines) = start(server).await;
        let mut config = config("localhost", port);
        config.use_tls = true;
        config.password = Some(TEST_PASSWORD.into());
        let e = Session::open(&config).await.err().map(|e| e.to_string());
        assert_eq!(e.as_deref(), expected, "{:?}", lines.lock().unwrap());
    }
}
