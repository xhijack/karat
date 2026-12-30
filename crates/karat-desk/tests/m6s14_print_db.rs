//! Printing over HTTP (FR-DESK-13): permissions and share keys, the draft/cancelled guard, settings from the client
//! (DEV-66), and the Print Format controller. Needs `KARAT_TEST_SITES` (see `pool_db.rs`); skipped without it.
//!
//! The rows made here are named `m6s14-*`; all changes are undone before and after every test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_doc::controller::{self, ControllerRegistry};
use karat_http::{AppConfig, AppState, Registry};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const HTML: &str = "/api/method/frappe.www.printview.get_html_and_style";
const LIMITED: &str = "token ktlimitedkey001:ktlimitedsec001";
const PERM: &str = "token ktpermkey000001:ktpermsec000001";
const GUEST: &str = "sid=Guest";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct App {
    router: axum::Router,
    state: AppState,
    sites: PathBuf,
    cookie: String,
}

impl App {
    async fn start(sites: &Path) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut controllers = ControllerRegistry::builtin();
        karat_desk::register_controllers(&mut controllers);
        let _ = controller::install(controllers);
        let mut reg = Registry::new();
        karat_sdk::register(&mut reg);
        karat_auth::register(&mut reg);
        karat_meta::register(&mut reg);
        karat_desk::register(&mut reg);
        reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
        karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
        let config = AppConfig {
            sites: sites.to_owned(),
            assets: root.join("var/assets").into(),
            apps: root.join("var/apps"),
            db_max_connections: 2,
            ..AppConfig::default()
        };
        let state = AppState::new(config, reg).unwrap();
        let mut app = App {
            state: state.clone(),
            sites: sites.to_owned(),
            router: karat_http::app(state, vec![karat_desk::routes()]),
            cookie: String::new(),
        };
        app.clean().await;
        let login = json!({ "usr": "Administrator", "pwd": "admin" });
        let login = post("/api/method/login", "", &login);
        let res = app.router.clone().oneshot(login).await.unwrap();
        app.cookie = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next())
            .find(|c| c.starts_with("sid="))
            .unwrap()
            .to_owned();
        app
    }

    async fn send(&self, req: Request<Body>) -> (u16, String) {
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let body = to_bytes(res.into_body(), 32 << 20).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// Empty `auth`: an Administrator session.
    async fn post(&self, path: &str, auth: &str, body: &Json) -> (u16, Json) {
        let auth = if auth.is_empty() { &self.cookie } else { auth };
        let (status, text) = self.send(post(path, auth, body)).await;
        (
            status,
            serde_json::from_str(&text).unwrap_or(Json::String(text)),
        )
    }

    /// Status and HTML of the print (or the whole error answer).
    async fn print(&self, auth: &str, args: Json) -> (u16, String) {
        let (status, body) = self.post(HTML, auth, &args).await;
        match body["message"]["html"].as_str() {
            Some(html) => (status, html.to_owned()),
            None => (status, body.to_string()),
        }
    }

    /// `/printview`; empty `token`: Guest.
    async fn page_as(&self, token: &str, query: &str) -> (u16, String) {
        let mut req = Request::get(format!("/printview?{query}"))
            .header("host", SITE)
            .header("accept", "text/html");
        if !token.is_empty() {
            req = req.header("authorization", token);
        }
        self.send(req.body(Body::empty()).unwrap()).await
    }

    async fn page(&self, query: &str) -> (u16, String) {
        self.page_as("", query).await
    }

    async fn save_format(&self, name: &str, extra: Json) -> (u16, Json) {
        let mut doc = json!({ "name": name, "doc_type": "KT Types", "custom_format": 1, "print_format_type": "Jinja" });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        self.post("/api/resource/Print%20Format", "", &doc).await
    }

    async fn sql(&self, sql: &str) -> i64 {
        let site = self.state.sites.get(SITE).await.unwrap();
        let mut tx = karat_core::Tx::new(site.pool.clone());
        let n = if sql.starts_with("select") {
            let rows = karat_db::sql(&mut tx, sql, &[]).await.unwrap();
            rows[0].get("n").unwrap().to_json().as_i64().unwrap()
        } else {
            karat_db::execute(&mut tx, sql, &[]).await.unwrap();
            0
        };
        tx.commit_and_chain().await.unwrap();
        n
    }

    /// Changes through SQL, then the site cache is dropped.
    async fn change(&self, statements: &[&str]) {
        for sql in statements {
            self.sql(sql).await;
        }
        let site = self.state.sites.get(SITE).await.unwrap();
        site.cache.delete_pattern("*").await.unwrap();
        site.epochs.bump(karat_core::cache::CacheKind::All);
    }

    async fn clean(&self) {
        assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
        // Image of `save_print_format` that is left over when that test fails midway.
        let site = self.state.sites.get(SITE).await.unwrap();
        let mut tx = karat_core::Tx::new(site.pool.clone());
        let files = "select `file_url` from `tabFile` where `attached_to_name` like 'm6s14-%'";
        for row in karat_db::sql(&mut tx, files, &[]).await.unwrap() {
            let url = row.get("file_url").unwrap().to_json();
            let name = url.as_str().unwrap().rsplit('/').next().unwrap();
            assert!(name.starts_with("m6s14"), "{name}");
            let _ = std::fs::remove_file(self.sites.join(SITE).join("public/files").join(name));
        }
        drop(tx);
        self.change(&[
            "delete from `tabFile` where `attached_to_name` like 'm6s14-%'",
            "delete from `tabPrint Format` where `name` like 'm6s14-%'",
            "delete from `tabHas Role` where `parent` like 'm6s14-%'",
            "delete from `tabLetter Head` where `name` like 'm6s14-%'",
            "delete from `tabDocument Share Key` where `name` like 'm6s14-%'",
            "delete from `tabCustom DocPerm` where `name` like 'm6s14-%'",
            "delete from `tabVersion` where `docname` like 'm6s14-%'",
            "delete from `tabPermission Log` where `for_document` like 'm6s14-%'",
            "update `tabDocField` set `options` = null where `parent` = 'KT Child' and `fieldname` = 'amount'",
            "update `tabSingles` set `value` = '1' where `doctype` = 'Print Settings' and `field` = 'allow_print_for_draft'",
        ])
        .await;
    }
}

fn post(path: &str, auth: &str, body: &Json) -> Request<Body> {
    let mut b = Request::post(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("content-type", "application/json");
    if auth.starts_with("token ") {
        b = b.header("authorization", auth);
    } else if !auth.is_empty() {
        b = b.header("cookie", auth);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

fn sites_dir() -> Option<PathBuf> {
    let dir = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from);
    if dir.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
    }
    dir
}

/// `validate_print_permission`: without read and print permission, only the share key of the document itself opens
/// the print.
#[tokio::test]
async fn permission_and_share_key() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    let key = |id: &str, name: &str, expires: &str| {
        format!(
            "insert into `tabDocument Share Key` (`name`, `reference_doctype`, `reference_docname`, `key`, `expires_on`) \
             values ('m6s14-{id}', 'KT Simple', '{name}', 'm6s14-{id}', {expires})"
        )
    };
    app.sql(&key("ok", "kt-simple-seed-2", "null")).await;
    app.sql(&key(
        "hari-ini",
        "kt-simple-seed-2",
        "utc_date() + interval 1 day",
    ))
    .await;
    app.sql(&key("lama", "kt-simple-seed-2", "'2020-01-01'"))
        .await;
    app.sql(&key("lain", "kt-simple-seed-1", "null")).await;

    let (status, html) = app
        .print(
            "",
            json!({ "doc": "KT Simple", "name": "kt-simple-seed-2" }),
        )
        .await;
    assert_eq!(status, 200, "{html}");
    let target = json!({ "doc": "KT Simple", "name": "kt-simple-seed-2" });
    for auth in [PERM, GUEST] {
        let (status, body) = app.print(auth, target.clone()).await;
        assert_eq!(status, 403, "{auth}: {body}");
    }
    let page = "doctype=KT%20Simple&name=kt-simple-seed-2";
    for (key, expected) in [
        ("", 403),
        ("&key=", 403),
        ("&key=m6s14-ok", 200),
        ("&key=m6s14-hari-ini", 200),
        ("&key=m6s14-lain", 403),
        ("&key=m6s14-lama", 410),
        ("&key=tidak-ada", 403),
    ] {
        let (status, body) = app.page(&format!("{page}{key}")).await;
        assert_eq!(status, expected, "{key:?}: {body}");
        assert_eq!(body.contains("print-format"), expected == 200, "{key:?}");
        // `exceptions.py:LinkExpired`.
        for text in ["Link Expired", "The link has expired"] {
            assert_eq!(body.contains(text), expected == 410, "{key:?}: {body}");
        }
    }

    // Print Format roles: rejected, except for the opener of a keyed link, who gets the standard format.
    let (status, body) = app
        .save_format(
            "m6s14-role",
            json!({ "doc_type": "KT Simple", "html": "RAHASIA_FORMAT", "roles": [{ "role": "System Manager" }] }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let mut args = target;
    args["print_format"] = json!("m6s14-role");
    assert!(
        app.print("", args.clone())
            .await
            .1
            .contains("RAHASIA_FORMAT")
    );
    let (status, body) = app.print(LIMITED, args).await;
    assert_eq!(status, 403, "{body}");
    let (status, body) = app
        .page(&format!("{page}&format=m6s14-role&key=m6s14-ok"))
        .await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("RAHASIA_FORMAT") && body.contains("print-format"));

    // Print page: the `print` permission alone is enough; without `read` and `print` it is rejected. The method still
    // requires `read`.
    app.change(&["insert into `tabCustom DocPerm` (`name`, `parent`, `role`, `read`, `print`) values ('m6s14-izin', 'KT Simple', 'KT User', 0, 0)"])
        .await;
    let args = json!({ "doc": "KT Simple", "name": "kt-simple-seed-2" });
    let (status, body) = app.page_as(LIMITED, page).await;
    assert_eq!(status, 403, "{body}");
    app.change(&["update `tabCustom DocPerm` set `print` = 1 where `name` = 'm6s14-izin'"])
        .await;
    let (status, body) = app.page_as(LIMITED, page).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = app.print(LIMITED, args).await;
    assert_eq!(status, 403, "{body}");
    app.clean().await;
}

/// Values that a template looks up outside the document and its own rows. All results equal the OE.
#[tokio::test]
async fn values_from_outside_the_row() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    app.change(&[
        "update `tabDocField` set `options` = 'KT Simple:simple:title' where `parent` = 'KT Child' and `fieldname` = 'amount'",
        "insert into `tabLetter Head` (`name`, `letter_head_name`, `source`, `content`, `footer_source`, `footer`) values \
         ('m6s14-kosong', 'm6s14-kosong', 'HTML', '', 'HTML', null)",
    ])
    .await;
    // Currency of a child row from a Link of the parent.
    let (status, html) = app
        .print("", json!({ "doc": "KT Parent", "name": "KTP-00001" }))
        .await;
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("Alpha 50,00"), "{html}");
    // An empty letter head is not printed, a NULL letter head prints "None".
    let (status, body) = app
        .save_format(
            "m6s14-kosong",
            json!({ "html": "[{{ letter_head }}|{{ footer }}]" }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let args = json!({ "doc": "KT Types", "name": "ktt-004", "print_format": "m6s14-kosong", "letterhead": "m6s14-kosong" });
    assert_eq!(app.print("", args).await, (200, "[|None]".to_owned()));
    // Jinja examples in the help fields of core DocTypes: unknown names are printed back, while printing an attribute
    // that `doc` does not have is D-4 (`{{ doc.customer_name }}`, S-DESK-10).
    for (doctype, status, text) in [
        ("Email Template", 200, "- Customer: {{ customer }}"),
        (
            "Print Format",
            501,
            "Jinja Print Format: printing a missing value",
        ),
    ] {
        let doc = json!({ "doctype": doctype, "name": "m6s14-contoh" }).to_string();
        let (got, body) = app.print("", json!({ "doc": doc })).await;
        assert_eq!(got, status, "{doctype}: {body}");
        assert!(body.contains(text), "{doctype}: {body}");
    }
    app.clean().await;
}

/// DEV-66: Print Settings in the DB and settings from the client.
#[tokio::test]
async fn settings_from_client() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    let args = |name: &str, settings: Json| json!({ "doc": "KT Submittable", "name": name, "settings": settings });
    let open = json!({ "allow_print_for_draft": 1, "allow_print_for_cancelled": 1 });
    let (status, body) = app.print("", args("KTS-00007", open.clone())).await;
    assert_eq!(status, 403, "{body}");

    let closed =
        json!({ "allow_print_for_draft": 0, "add_draft_heading": 0, "repeat_header_footer": 0 });
    let (status, html) = app.print("", args("KTS-00001", closed)).await;
    assert_eq!(status, 200, "{html}");
    let (_, plain) = app.print("", args("KTS-00001", json!({}))).await;
    assert_eq!(html, plain);
    assert!(plain.contains("DRAFT"), "{plain}");

    // Allowed keys still take effect.
    let (_, body) = app
        .post(
            HTML,
            "",
            &args("KTS-00001", json!({ "pdf_page_size": "A5" })),
        )
        .await;
    let style = body["message"]["style"].as_str().unwrap();
    assert!(style.contains("page-width: 148mm"), "{style}");

    app.change(&["update `tabSingles` set `value` = '0' where `doctype` = 'Print Settings' and `field` = 'allow_print_for_draft'"])
        .await;
    for settings in [json!({}), open] {
        let (status, body) = app.print("", args("KTS-00001", settings)).await;
        assert_eq!(status, 403, "{body}");
    }
    app.clean().await;
}

/// `validate` of Print Format, and the print D-4 that names the template part that is not supported.
#[tokio::test]
async fn save_print_format() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    for (extra, status, text) in [
        (
            json!({ "html": "<p>\n{% if a %}\n</p>" }),
            417,
            "Syntax error in template as line 2: ",
        ),
        (
            json!({ "html": "{{ a[1, 2] }}" }),
            501,
            "Jinja Print Format syntax, line 1",
        ),
        (
            json!({ "print_format_builder_beta": 1, "custom_format": 0 }),
            501,
            "saving a Print Format Builder format",
        ),
        (
            json!({ "format_data": "{\"sections\": []}", "custom_format": 0 }),
            501,
            "saving a Print Format Builder format",
        ),
        (
            json!({ "html": "x", "pdf_generator": "Typst" }),
            417,
            "This format cannot use the Typst renderer: Custom HTML format",
        ),
        (
            json!({ "html": "x", "pdf_generator": "WeasyPrint" }),
            417,
            "WeasyPrint is deprecated",
        ),
    ] {
        let (got, body) = app.save_format("m6s14-tolak", extra.clone()).await;
        assert_eq!(got, status, "{extra}: {body}");
        assert!(body.to_string().contains(text), "{extra}: {body}");
    }
    let n = app
        .sql("select count(*) as n from `tabPrint Format` where `name` = 'm6s14-tolak'")
        .await;
    assert_eq!(n, 0);

    let (status, body) = app
        .save_format(
            "m6s14-saring",
            json!({ "html": "{{ doc.title | tidak_ada }}" }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let args = json!({ "doc": "KT Types", "name": "ktt-004", "print_format": "m6s14-saring" });
    let (status, body) = app.print("", args).await;
    assert_eq!(status, 501, "{body}");
    assert!(body.contains("tidak_ada"), "{body}");

    // App files bypass `validate`, and an app fixture is stored even when its syntax is not supported yet; printing it
    // is an error that names the line.
    for html in ["{% if doc.title %}", "{{ doc.title[1, 2] }}"] {
        app.sql(&format!(
            "update `tabPrint Format` set `html` = '<p>\\n{html}\\n</p>' where `name` = 'm6s14-saring'"
        ))
        .await;
        let args = json!({ "doc": "KT Types", "name": "ktt-004", "print_format": "m6s14-saring" });
        let (status, body) = app.print("", args).await;
        assert_eq!(status, 501, "{body}");
        assert!(
            body.contains("Jinja Print Format: ") && body.contains(":2)"),
            "{html}: {body}"
        );
    }

    app.sql(
        "insert into `tabLetter Head` (`name`, `letter_head_name`, `source`, `content`) values \
         ('m6s14-kop', 'm6s14-kop', 'HTML', '{% if doc.title %}')",
    )
    .await;
    let args = json!({ "doc": "KT Types", "name": "ktt-004", "letterhead": "m6s14-kop" });
    let (status, body) = app.print("", args).await;
    assert_eq!(status, 417, "{body}");
    assert!(
        body.contains("There was an error while rendering this template."),
        "{body}"
    );

    // Classic layout: data URL images become Files.
    let pixel = "data:image/png;filename=m6s14.png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let layout =
        json!([{ "fieldtype": "HTML", "options": format!("<img src=\"{pixel}\">") }]).to_string();
    let (status, body) = app
        .save_format(
            "m6s14-klasik",
            json!({ "custom_format": 0, "format_data": layout }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let saved = body["data"]["format_data"].as_str().unwrap();
    assert!(
        !saved.contains("base64") && saved.contains("/files/"),
        "{saved}"
    );
    let files = app
        .sql("select count(*) as n from `tabFile` where `attached_to_name` = 'm6s14-klasik'")
        .await;
    assert_eq!(files, 1);
    let (status, body) = app
        .send(
            Request::delete("/api/resource/Print%20Format/m6s14-klasik")
                .header("host", SITE)
                .header("accept", "application/json")
                .header("cookie", &app.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(status, 202, "{body}");
    app.clean().await;
}
