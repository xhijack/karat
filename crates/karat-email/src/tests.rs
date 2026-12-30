//! Golden of `tests/gen_email_oracle.py`: output of the oracle interpreter and the Frappe v16.63.1 code.

use crate::builder::{Account, Queued, Recipients, Site, Thread, build};
use crate::css::Budget;
use crate::header::{self, MAX_LINE};
use crate::html::{
    Templates, environment, expand_relative_urls, newlines, page, render, unsupported,
};
use crate::mime::{Attachment, Placeholders, outgoing, redacted, replace_placeholders, text_part};
use crate::{builder, css, inline_css, mime};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use karat_core::email::SendMail;
use karat_core::html::html_to_plain_text;
use karat_core::limits::{EMAIL_EMBED_BYTES, EMAIL_EMBED_PATHS};
use karat_core::{AppFiles, ExcType, FrappeError, FrappeResult};
use karat_http::ServerPaths;
use regex::Regex;
use serde_json::{Map, Value as Json, json};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use time::OffsetDateTime;

pub(crate) static GOLDEN: LazyLock<Json> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../tests/data/email.oracle.json")).unwrap()
});

/// Compare all cases of `key`, then print all that differ at once.
fn compare(key: &str, check: impl Fn(&Json) -> (Json, Json)) {
    let cases = GOLDEN[key].as_array().unwrap();
    assert!(!cases.is_empty());
    let mut wrong = 0;
    for case in cases {
        let (found, expected) = check(case);
        if found != expected {
            wrong += 1;
            let input = case.to_string().chars().take(300).collect::<String>();
            println!("--- {key}: {input}\n  got: {found}\n oracle: {expected}");
        }
    }
    assert_eq!(wrong, 0, "{wrong} of {} {key} cases differ", cases.len());
}

fn text(v: &Json) -> &str {
    v.as_str().unwrap()
}

fn files() -> AppFiles {
    AppFiles::layered(
        "/tidak-ada",
        vec![("frappe".into(), karat_upstream::frappe_app())],
    )
}

#[test]
fn scrub_urls() {
    compare("scrub_urls", |case| {
        let found = expand_relative_urls(text(&case[0]), "http://oracle.localhost");
        (json!(found), case[1].clone())
    });
}

#[test]
fn quoted_printable() {
    compare("qp", |case| {
        (json!(text_part("plain", text(&case[0]))), case[1].clone())
    });
    for case in GOLDEN["qp"].as_array().unwrap() {
        let url = text(&case[0]);
        if url.contains(['\n', '\r']) {
            continue;
        }
        let values = Placeholders {
            unsubscribe_url: url,
            ..Placeholders::default()
        };
        let found = replace_placeholders("<!--unsubscribe_url-->", &values);
        assert_eq!(found.replace("\r\n", "\n"), text(&case[2]), "{url:?}");
    }
}

#[test]
fn header_folding() {
    compare("headers", |case| {
        let found = match header::fold(text(&case[0]), text(&case[1]), MAX_LINE) {
            Ok(line) => json!(line),
            Err(_) => json!({"error": "ValueError"}),
        };
        (found, case[2].clone())
    });
}

#[test]
fn display_names() {
    compare("display_names", |case| {
        let name = text(&case[0]);
        let sender = builder::format_sender(&[name, "Cadangan"], "a@example.com");
        (
            json!([builder::display_name(name), sender]),
            json!([case[1], case[2]]),
        )
    });
}

#[test]
fn plain_text() {
    compare("plain", |case| {
        let found = html_to_plain_text(text(&case[0]), "email-unsubscribe", builder::is_web_url);
        let found = found
            .unwrap()
            .map_or(json!({"error": "ValueError"}), Json::String);
        (found, case[1].clone())
    });
}

#[test]
fn inline_style() {
    compare("styles", |case| {
        let found = css::declarations(text(&case[0]));
        let found: Vec<Json> = found.iter().map(|d| json!([d.name, d.text()])).collect();
        (json!(found), case[1].clone())
    });
}

#[test]
fn stylesheet() {
    compare("sheets", |case| {
        let (rules, leftover) =
            inline_css::sheet_rules(text(&case[0]), 0, &mut Budget::new(0)).unwrap();
        (
            json!([inline_css::golden(&rules), leftover.join("\n")]),
            case[1].clone(),
        )
    });
}

#[test]
fn premailer_inliner() {
    compare("premailer", |case| {
        let found = inline_css::inline(text(&case[0]), case[1] == true, "en").unwrap();
        (json!(found), case[2].clone())
    });
}

/// The random `boundary`, `Content-ID`, `Message-Id`, and `Date` are replaced with fixed names.
fn normalized(message: &str) -> String {
    static BOUNDARY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"={15}\d{19}==").unwrap());
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^Message-Id: <\d{12}\.\d+\.\d+@").unwrap());
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^Date: \w{3}, \d\d \w{3} \d{4} \d\d:\d\d:\d\d -0000\r$").unwrap()
    });
    static IMAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Content-ID: <(\w{10})>").unwrap());
    let mut message = message.to_owned();
    while let Some(id) = IMAGE.captures(&message).map(|found| found[1].to_owned()) {
        let at = message.matches("Content-ID: <IMAGE").count();
        message = message.replace(&id, &format!("IMAGE{at}"));
    }
    let mut seen: Vec<String> = Vec::new();
    let message = BOUNDARY.replace_all(&message, |found: &regex::Captures<'_>| {
        let at = seen.iter().position(|b| *b == found[0]).unwrap_or_else(|| {
            seen.push(found[0].to_owned());
            seen.len() - 1
        });
        format!("BOUNDARY{at}")
    });
    let message = ID.replace(&message, "Message-Id: <ID@");
    DATE.replace(&message, "Date: DATE\r").into_owned()
}

fn strings(v: &Json) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|v| text(v).to_owned())
        .collect()
}

fn optional(v: &Json) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// The `frappe.sendmail` arguments from a golden case.
fn sendmail(mail: &Json) -> SendMail {
    let default = SendMail::default();
    SendMail {
        recipients: strings(&mail["recipients"]),
        cc: strings(&mail["cc"]),
        bcc: strings(&mail["bcc"]),
        sender: optional(&mail["sender"]),
        reply_to: optional(&mail["reply_to"]),
        subject: text(&mail["subject"]).to_owned(),
        message: optional(&mail["message"]),
        template: optional(&mail["template"]),
        args: mail["args"].as_object().cloned().unwrap_or_default(),
        header: Some(mail["header"].clone()).filter(|h| !h.is_null()),
        with_container: mail["with_container"] == true,
        raw_html: mail["raw_html"] == true,
        add_css: mail["add_css"] != false,
        wrapper: optional(&mail["wrapper"]),
        reference_doctype: optional(&mail["reference_doctype"]),
        reference_name: optional(&mail["reference_name"]),
        add_unsubscribe_link: mail["add_unsubscribe_link"] != 0,
        unsubscribe_message: optional(&mail["unsubscribe_message"]),
        attachments: mail["attachments"].as_array().cloned().unwrap_or_default(),
        expose_recipients: optional(&mail["expose_recipients"]),
        communication: optional(&mail["communication"]),
        ..default
    }
}

fn account(v: &Json) -> Account {
    let reply_to = v["reply_to_addresses"].as_array().unwrap();
    Account {
        name: text(&v["name"]).to_owned(),
        email_id: text(&v["email_id"]).to_owned(),
        default_sender: text(&v["default_sender"]).to_owned(),
        in_db: true,
        always_bcc: optional(&v["always_bcc"]),
        add_reply_to_header: v["add_reply_to_header"] == 1,
        reply_to_addresses: reply_to
            .iter()
            .map(|r| (text(&r[0]).to_owned(), text(&r[1]).to_owned()))
            .collect(),
        add_x_original_from: v["add_x_original_from"] == 1,
        always_use_account_email_id_as_sender: v["always_use_account_email_id_as_sender"] == 1,
        always_use_account_name_as_sender_name: v["always_use_account_name_as_sender_name"] == 1,
        footer: optional(&v["footer"]),
        brand_logo: optional(&v["brand_logo"]),
    }
}

fn site(settings: &Json) -> Site {
    let is_footer_off = settings["disable_standard_email_footer"] == "1";
    Site {
        name: "oracle.localhost".to_owned(),
        url: "http://oracle.localhost".to_owned(),
        app_logo: optional(&settings["website_app_logo"]),
        app_name: optional(&settings["website_app_name"])
            .or(optional(&settings["system_app_name"])),
        footer_address: optional(&settings["email_footer_address"]),
        default_mail_footer: match is_footer_off {
            true => Vec::new(),
            false => strings(&settings["footers"]),
        },
    }
}

/// A test directory with the files that the golden case `inline_images` uses (`tests/gen_email_oracle.py`).
fn image_dir(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("karat-s11a-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, content) in [
        ("assets/frappe/images/a.png", "gambar aset"),
        (
            "sites/oracle.localhost/public/files/b & c.jpg",
            "gambar publik",
        ),
        ("sites/oracle.localhost/public/files/kosong.png", ""),
        ("sites/oracle.localhost/public/files/tanpa_ekstensi", "x"),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    root
}

fn paths_in(root: &Path) -> ServerPaths {
    ServerPaths {
        apps: files(),
        assets: root.join("assets").into(),
        sites: root.join("sites"),
    }
}

fn build_with(
    mail: &SendMail,
    account: &Account,
    site: &Site,
    paths: &ServerPaths,
    lang: &str,
    references: &str,
) -> FrappeResult<Queued> {
    let templates = Templates {
        paths,
        installed: &["frappe".to_owned()],
        lang,
    };
    // Thursday, 24 December 2026 12:15:08.56 UTC.
    let now = OffsetDateTime::from_unix_timestamp_nanos(1_798_114_508_560_000_000).unwrap();
    let mut message = templates.message(mail)?;
    if mail.raw_html {
        message.html = render_in(paths, &message.html, &page(mail, site))?;
    }
    build(
        mail,
        &Recipients::new(mail),
        account,
        site,
        &message,
        &Thread {
            references: references.to_owned(),
            ..Thread::default()
        },
        now,
    )
}

fn built(mail: &SendMail, account: &Account, site: &Site) -> FrappeResult<Queued> {
    let paths = paths_in(Path::new("/tidak-ada"));
    build_with(mail, account, site, &paths, "en", "")
}

/// The position of the content of the first `text/plain` part.
fn plain_part(message: &str) -> Range<usize> {
    let part = message.find("Content-Type: text/plain").unwrap();
    let start = part + message[part..].find("\r\n\r\n").unwrap() + 4;
    start..start + message[start..].find("\r\n--=").unwrap()
}

#[test]
fn whole_message() {
    let root = image_dir("golden");
    let paths = paths_in(&root);
    compare("mails", |case| {
        let mail = &case["mail"];
        let found = build_with(
            &sendmail(mail),
            &account(&case["account"]),
            &site(&case["settings"]),
            &paths,
            mail["lang"].as_str().unwrap_or("en"),
            mail["references"].as_str().unwrap_or_default(),
        );
        let mut expected = case["out"].clone();
        let found = match found {
            Ok(q) => {
                let id = format!("Message-Id: <{}>\r\n", q.message_id);
                assert!(q.message.contains(&id), "{id}");
                let mut message = text(&expected["message"]).to_owned();
                // DEV-69: content that is only an image has no plain text.
                if ["inline_images", "inline_image_missing"].contains(&text(&case["name"])) {
                    assert!(q.message[plain_part(&q.message)].is_empty());
                    message.replace_range(plain_part(&message), "");
                }
                expected["message"] = json!(normalized(&message));
                expected["message_id"] = Json::Null;
                json!({
                    "message": normalized(&q.message),
                    "message_id": null,
                    "sender": q.sender,
                    "show_as_cc": q.show_as_cc,
                    "attachments": q.attachments,
                    "recipients": q.recipients,
                })
            }
            Err(e) if e.exc == ExcType::InvalidEmailAddressError => {
                json!({"error": ["Invalid email address"]})
            }
            Err(e) if e.exc == ExcType::ValueError => json!({"error": e.message}),
            Err(e) => json!({"unexpected_error": format!("{e:?}")}),
        };
        (found, expected)
    });
    std::fs::remove_dir_all(root).unwrap();
}

/// The form of `Date` and of the time in `Message-Id` for one fixed moment.
#[test]
fn time_in_header() {
    let queued = built(&plain_mail(), &plain_account(), &Site::default()).unwrap();
    assert!(
        queued
            .message
            .contains("\r\nDate: Thu, 24 Dec 2026 12:15:08 -0000\r\n")
    );
    assert!(
        queued.message_id.starts_with("179811450856."),
        "{}",
        queued.message_id
    );
}

#[test]
fn sent_message() {
    let stored = |name: &Json| {
        let mails = GOLDEN["mails"].as_array().unwrap();
        let mail = mails.iter().find(|m| m["name"] == *name).unwrap();
        text(&mail["out"]["message"]).to_owned()
    };
    let files: Vec<Attachment> = GOLDEN["sent_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| Attachment {
            name: text(&f[0]).to_owned(),
            content: STANDARD.decode(text(&f[1])).unwrap(),
            content_id: None,
        })
        .collect();
    let unsubscribe_url = format!(
        "http://oracle.localhost/api/method/u?token=abc%3D&_signature={}",
        "0".repeat(60)
    );
    compare("sent", |case| {
        let recipient = text(&case["recipient"]);
        let is_exposed = case["expose"] == "header";
        let values = Placeholders {
            recipient: if is_exposed { "" } else { recipient },
            unsubscribe_url: &unsubscribe_url,
            tracker_url: "http://oracle.localhost/t?name=x",
            cc_message: "This email was sent to a@example.com",
        };
        let message = replace_placeholders(&stored(&case["stored"]), &values);
        let count = usize::try_from(case["files"].as_u64().unwrap()).unwrap();
        let sent = String::from_utf8(outgoing(&message, &files[..count], recipient)).unwrap();
        (json!(sent), case["out"].clone())
    });
    compare("redacted", |case| {
        (json!(redacted(&stored(&case[0]))), case[1].clone())
    });
    compare("subjects", |case| {
        let subject = mime::header(&stored(&case[0]), "subject");
        (
            json!(subject.unwrap_or_else(|| "None".to_owned())),
            case[1].clone(),
        )
    });
}

fn plain_account() -> Account {
    Account {
        name: "Akun".to_owned(),
        email_id: "akun@example.com".to_owned(),
        default_sender: "Akun <akun@example.com>".to_owned(),
        add_reply_to_header: true,
        add_x_original_from: true,
        ..Account::default()
    }
}

fn plain_mail() -> SendMail {
    SendMail {
        recipients: vec!["u@example.com".to_owned()],
        subject: "s".to_owned(),
        message: Some("<p>x</p>".to_owned()),
        raw_html: true,
        ..SendMail::default()
    }
}

/// Header names in the stored message and in the sent one, without the inserted `Bcc`.
fn assert_no_injection(what: &str, queued: FrappeResult<Queued>) {
    let Ok(queued) = queued else {
        return;
    };
    let values = Placeholders {
        recipient: "u@example.com\r\nBcc: z@example.com",
        tracker_url: "http://x\r\nBcc: z@example.com",
        ..Placeholders::default()
    };
    let sent = replace_placeholders(&queued.message, &values);
    let sent = String::from_utf8(outgoing(&sent, &[], "u@example.com")).unwrap();
    for message in [&queued.message, &sent, &redacted(&queued.message)] {
        for line in message.split(['\r', '\n']) {
            assert!(!line.to_lowercase().starts_with("bcc"), "{what}: {line:?}");
        }
        // There is no lone CR or LF that another SMTP server would interpret as a line ending.
        let bare = message.replace("\r\n", "");
        assert!(!bare.contains(['\r', '\n']), "{what}");
    }
}

/// Values from users cannot add a header. Frappe's behaviour for the same cases is in the golden `mails`
/// (`*_injected`, `subject_encoded`).
#[test]
fn crlf_does_not_add_header() {
    for newline in [
        "\r\n", "\n", "\r", "\u{b}", "\u{c}", "\u{1c}", "\u{85}", "\u{2028}", "=0D=0A",
    ] {
        let site = Site {
            name: "oracle.localhost".to_owned(),
            url: "http://oracle.localhost".to_owned(),
            ..Site::default()
        };
        let evil = format!("A{newline}Bcc: z@example.com");
        let word = format!("=?utf-8?q?A{newline}Bcc=3A_z=40example.com?=");
        for evil in [&evil, &word] {
            let address = format!("{evil} <x@example.com>");
            let quoted = format!("\"{evil}\" <x@example.com>");
            let with = |edit: &dyn Fn(&mut SendMail, &mut Account)| {
                let (mut mail, mut account) = (plain_mail(), plain_account());
                edit(&mut mail, &mut account);
                built(&mail, &account, &site)
            };
            let subject = with(&|mail, _| mail.subject = evil.clone());
            assert!(subject.is_ok(), "{evil:?}");
            assert_no_injection("subject", subject);
            for address in [&address, &quoted, evil] {
                assert_no_injection(
                    "sender",
                    with(&|mail, _| mail.sender = Some(address.clone())),
                );
                assert_no_injection(
                    "reply_to",
                    with(&|mail, _| mail.reply_to = Some(address.clone())),
                );
                assert_no_injection("cc", with(&|mail, _| mail.cc = vec![address.clone()]));
                let exposed = with(&|mail, _| {
                    mail.recipients = vec![address.clone()];
                    mail.expose_recipients = Some("header".to_owned());
                });
                assert_no_injection("recipient", exposed);
                let default = with(&|_, account| account.default_sender = address.clone());
                assert_no_injection("default_sender", default);
            }
            let account_name = with(&|mail, account| {
                mail.sender = Some("Budi <b@example.com>".to_owned());
                account.name = evil.clone();
                account.always_use_account_email_id_as_sender = true;
                account.always_use_account_name_as_sender_name = true;
            });
            assert_no_injection("account name", account_name);
            let reply_to = with(&|_, account| {
                account.reply_to_addresses = vec![(evil.clone(), "b@example.com".to_owned())];
            });
            assert_no_injection("reply_to_addresses", reply_to);
            let file = with(&|mail, _| {
                mail.attachments = vec![json!({"fname": format!("{evil}.txt"), "fcontent": "x"})];
            });
            assert!(file.is_ok(), "{evil:?}");
            assert_no_injection("attachment", file);
        }
    }
}

/// A new header through an attachment name is not possible in the send path (`outgoing`) either.
#[test]
fn crlf_in_sent_attachment_name() {
    let stored = built(&plain_mail(), &plain_account(), &Site::default())
        .unwrap()
        .message;
    for newline in ["\r\n", "\n", "\r", "\u{b}", "\u{85}", "\u{2028}"] {
        let file = Attachment {
            name: format!("a{newline}Bcc: z@example.com.bin"),
            content: b"x".to_vec(),
            content_id: None,
        };
        let sent = String::from_utf8(outgoing(&stored, &[file], "u@example.com")).unwrap();
        assert!(
            sent.contains("filename=\"aBcc: z@example.com.bin\"\r\n"),
            "{newline:?}"
        );
    }
}

/// An email that silently differs from upstream is worse than an error: what is not ported yet is rejected (D-4).
#[test]
fn unported_is_rejected() {
    let build = |message: &str| {
        let mail = SendMail {
            message: Some(message.to_owned()),
            ..plain_mail()
        };
        built(&mail, &plain_account(), &Site::default())
    };
    for message in [
        "{{ frappe.db.get_value('User', 'x') }}",
        "{{ get_dom_id() }}",
        "{{ 'a' | abs_url }}",
    ] {
        let error = build(message).unwrap_err();
        assert_eq!(
            error.exc,
            ExcType::NotImplementedError,
            "{message}: {error:?}"
        );
    }
    for message in ["{{ x.__class__ }}", "{% if %}", "{{ hilang.nama }}"] {
        let error = build(message).unwrap_err();
        assert_eq!(error.exc, ExcType::ValidationError, "{message}: {error:?}");
    }
}

/// Inline images from app assets and public site files; their total is limited.
#[test]
fn inline_image_sources() {
    let root = image_dir("sumber");
    let public = root.join("sites/oracle.localhost/public/files");
    std::fs::write(root.join("luar.png"), "outside").unwrap();
    std::fs::write(root.join("sites/oracle.localhost/luar.png"), "outside").unwrap();
    std::os::unix::fs::symlink(root.join("luar.png"), public.join("tautan.png")).unwrap();
    std::fs::create_dir(public.join("dir.png")).unwrap();
    for name in ["besar1.png", "besar2.png", "besar3.png"] {
        let file = std::fs::File::create(public.join(name)).unwrap();
        file.set_len(EMAIL_EMBED_BYTES / 2 - 100).unwrap();
    }
    let images = |paths: &[&str]| {
        let tags = paths.iter().map(|path| format!("<img embed=\"{path}\">"));
        let mail = SendMail {
            message: Some(tags.collect()),
            ..plain_mail()
        };
        let site = site(&json!({}));
        let sent = build_with(&mail, &plain_account(), &site, &paths_in(&root), "en", "");
        let sent = sent.unwrap().message;
        assert!(sent.contains("multipart/related") && !sent.contains("embed"));
        sent.matches("Content-ID: <").count()
    };
    assert_eq!(
        images(&["assets/frappe/images/a.png", "files/b & c.jpg"]),
        2
    );
    for path in [
        "",
        "luar.png",
        "b & c.jpg",
        "/luar.png",
        "../luar.png",
        "assets/../luar.png",
        "assets/../files/b & c.jpg",
        "files/../../luar.png",
        "files/../../../../luar.png",
        "files/tautan.png",
        "files/dir.png",
        "files/",
        "files/b & c.jpg/x",
    ] {
        assert_eq!(images(&[path]), 0, "{path}");
    }
    // `..` is resolved from the text, without looking at the file (`os.path.abspath`).
    for path in [
        "assets/frappe/hilang/../images/a.png",
        "files/hilang/../b & c.jpg",
    ] {
        assert_eq!(images(&[path]), 1, "{path}");
    }
    let large = ["files/besar1.png", "files/besar2.png", "files/besar3.png"];
    assert_eq!(images(&large), 2);
    // A directory does not use the allowance.
    assert_eq!(images(&["files/dir.png", large[0], large[1]]), 2);
    let asset = root.join("assets/frappe/images/besar.png");
    let file = std::fs::File::create(asset).unwrap();
    file.set_len(EMAIL_EMBED_BYTES / 2 - 100).unwrap();
    let asset = "assets/frappe/images/besar.png";
    assert_eq!(images(&[asset, large[0], large[1]]), 2);
    // The same path is read once and uses the allowance only once.
    assert_eq!(images(&[large[0], large[0], large[0]]), 1);
    assert_eq!(images(&[large[0], large[0], large[1]]), 2);

    let missing: Vec<String> = (0..EMAIL_EMBED_PATHS).map(|i| format!("{i}")).collect();
    let mut many: Vec<&str> = missing.iter().map(String::as_str).collect();
    let last = many.len() - 1;
    many[last] = "files/b & c.jpg";
    assert_eq!(images(&many), 1);
    many.insert(0, "x");
    assert_eq!(images(&many), 0);
    let dots = |bytes: usize| format!("files/{}b & c.jpg", "./".repeat((bytes - 15) / 2));
    assert_eq!((dots(4095).len(), images(&[&dots(4095)])), (4095, 1));
    assert_eq!((dots(4097).len(), images(&[&dots(4097)])), (4097, 0));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn recipients_unique_and_filtered() {
    let mail = SendMail {
        recipients: [
            "b@example.com",
            "",
            "A <a@example.com>",
            "b@example.com",
            "x@mati.invalid",
        ]
        .map(str::to_owned)
        .into(),
        cc: vec!["c@example.com".to_owned()],
        bcc: vec!["X <x@MATI.INVALID>".to_owned()],
        ..SendMail::default()
    };
    let recipients = Recipients::new(&mail);
    assert_eq!(
        recipients.to,
        ["b@example.com", "A <a@example.com>", "x@mati.invalid"]
    );
    let ids = [
        "b@example.com",
        "a@example.com",
        "x@mati.invalid",
        "c@example.com",
        "x@MATI.INVALID",
    ];
    assert_eq!(recipients.email_ids(), ids);
    let last = recipients.without(&["a@example.com".to_owned(), "c@example.com".to_owned()]);
    assert_eq!(last.to, ["b@example.com"]);
    assert!(last.cc.is_empty() && last.bcc.is_empty() && !last.is_empty());
    assert!(last.without(&["b@example.com".to_owned()]).is_empty());
}

/// The account's `always_bcc` is added once, unless its address was already filtered out of the recipients of this
/// email.
#[test]
fn always_bcc_is_filtered_too() {
    let bcc = |always: Option<&str>, unsubscribed: &[&str]| {
        let mail = SendMail {
            recipients: vec!["u@example.com".to_owned()],
            cc: vec!["A <a@example.com>".to_owned()],
            bcc: vec!["b@example.com".to_owned(), "x@mati.invalid".to_owned()],
            ..SendMail::default()
        };
        let account = Account {
            always_bcc: always.map(str::to_owned),
            ..Account::default()
        };
        let unsubscribed: Vec<String> = unsubscribed.iter().map(|m| m.to_string()).collect();
        let mut recipients = Recipients::new(&mail).without(&unsubscribed);
        recipients.add_always_bcc(&account);
        recipients.add_always_bcc(&account);
        recipients.bcc
    };
    assert_eq!(bcc(None, &[]), ["b@example.com"]);
    assert_eq!(
        bcc(Some("z@example.com"), &[]),
        ["b@example.com", "z@example.com"]
    );
    assert_eq!(bcc(Some("b@example.com"), &[]), ["b@example.com"]);
    assert_eq!(
        bcc(Some("Arsip <a@example.com>"), &["a@example.com"]),
        ["b@example.com"]
    );
    assert_eq!(bcc(Some("x@mati.invalid"), &[]), ["b@example.com"]);
    // Only addresses that were looked up in the list of this email are filtered.
    assert_eq!(
        bcc(Some("y@mati.invalid"), &["b@example.com"]),
        ["y@mati.invalid"]
    );
}

/// An encoded word with an unknown charset is left as is (DEV-69).
#[test]
fn charset_encoded_word() {
    for (value, expected) in [
        ("=?utf-8?q?=C3=A9?=", "é"),
        ("=?ISO-8859-1?q?=E9?=", "é"),
        ("=?us-ascii?q?e?=", "e"),
        ("=?iso-8859-2?q?=E9?=", "=?iso-8859-2?q?=E9?="),
        ("=?windows-1252?b?6Q==?=", "=?windows-1252?b?6Q==?="),
    ] {
        assert_eq!(header::decode(value), expected);
    }
}

#[test]
fn too_deep_comment_rejected() {
    let deep = "(".repeat(200_000);
    for (name, value) in [
        ("To", format!("{deep} a@example.com")),
        ("References", format!("<a@b> {deep}")),
        ("Message-Id", format!("<a@b>{deep}")),
    ] {
        assert!(header::fold(name, &value, MAX_LINE).is_err(), "{name}");
    }
    let shallow = "<a@b> (c (d)) <e@f>";
    assert!(header::fold("References", shallow, MAX_LINE).is_ok());
}

/// Text in the file template environment. Text written by users is rendered by the print engine (the tests
/// `print::jinja` in karat-desk).
fn render_in(paths: &ServerPaths, source: &str, args: &Map<String, Json>) -> FrappeResult<String> {
    let installed = ["frappe".to_owned(), "uji".to_owned()];
    let env = environment(paths.apps.clone(), &installed);
    let source = newlines(source);
    let template = env.template_from_str(&source);
    let rendered = template.and_then(|template| render(&template, args));
    let failed = |e| FrappeError::new(ExcType::ValidationError, format!("{e:#}"));
    rendered.map_err(|e| unsupported(&e).unwrap_or_else(|| failed(e)))
}

#[test]
fn render_template() {
    let args = GOLDEN["template_args"].as_object().unwrap();
    let paths = paths_in(Path::new("/tidak-ada"));
    compare("templates", |case| {
        let found = match render_in(&paths, text(&case[0]), args) {
            Ok(text) => json!(text),
            Err(e) if e.exc == ExcType::ValidationError => json!({"error": "UndefinedError"}),
            Err(e) => json!({"unexpected_error": format!("{e:?}")}),
        };
        (found, case[1].clone())
    });
}

/// Text templates use the same app loader as file templates, and a repeated `include` does not exhaust the stack.
#[test]
fn text_template_loader() {
    let root = std::env::temp_dir().join(format!("karat-s11a-templat-{}", std::process::id()));
    let dir = root.join("uji/uji/templates");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in [
        ("sapa.html", "Halo {{ nama }}"),
        ("dasar.html", "[{% block isi %}{% endblock %}]"),
        ("a.html", "{% include 'uji/templates/b.html' %}"),
        ("b.html", "{% include 'uji/templates/a.html' %}"),
    ] {
        std::fs::write(dir.join(name), source).unwrap();
    }
    let paths = ServerPaths {
        apps: AppFiles::layered(&root, vec![("frappe".into(), karat_upstream::frappe_app())]),
        ..paths_in(&root)
    };
    let args = json!({"nama": "Budi"}).as_object().cloned().unwrap();
    let render = |source: &str| render_in(&paths, source, &args);
    for source in [
        "{% include 'templates/sapa.html' %}",
        "{% include 'uji/templates/sapa.html' %}",
    ] {
        assert_eq!(render(source).unwrap(), "Halo Budi", "{source}");
    }
    let child = "{% extends 'templates/dasar.html' %}{% block isi %}{{ nama }}{% endblock %}";
    assert_eq!(render(child).unwrap(), "[Budi]");
    for source in [
        "{% include 'templates/a.html' %}",
        "{% include 'templates/hilang.html' %}",
    ] {
        let error = render(source).unwrap_err();
        assert_eq!(error.exc, ExcType::ValidationError, "{source}: {error:?}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
