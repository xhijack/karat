//! Excel export of Report view and Query Report over HTTP: the file content equals the oracle
//! (`tests/data/gen_xlsx_export.py`). Needs `KARAT_TEST_SITES` (see `pool_db.rs`); skipped without it.
//!
//! The test data is named `m6s37-*` and is deleted afterwards.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, header};
use karat_http::{AppConfig, AppState, Registry};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct App {
    router: axum::Router,
    sites: karat_db::Sites,
    cookie: String,
}

struct Reply {
    status: u16,
    content_type: String,
    disposition: String,
    body: Bytes,
}

impl App {
    async fn start() -> Option<Self> {
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from) else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return None;
        };
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut reg = Registry::new();
        karat_sdk::register(&mut reg);
        karat_auth::register(&mut reg);
        karat_meta::register(&mut reg);
        karat_desk::register(&mut reg);
        reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
        karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
        let config = AppConfig {
            sites: sites.clone(),
            assets: root.join("var/assets").into(),
            apps: root.join("var/apps"),
            db_max_connections: 2,
            ..AppConfig::default()
        };
        let state = AppState::new(config, reg).unwrap();
        let mut app = App {
            router: karat_http::app(state, vec![karat_desk::routes()]),
            sites: karat_db::Sites::new(&sites),
            cookie: String::new(),
        };
        let login = json!({ "usr": "Administrator", "pwd": "admin" });
        let res = app.send("login", &login).await;
        app.cookie = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next())
            .find(|c| c.starts_with("sid="))
            .unwrap()
            .to_owned();
        Some(app)
    }

    async fn send(&self, method: &str, body: &Json) -> axum::response::Response {
        let mut req = Request::post(format!("/api/method/{method}"))
            .header(header::HOST, SITE)
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/json");
        if !self.cookie.is_empty() {
            req = req.header(header::COOKIE, &self.cookie);
        }
        let req = req.body(Body::from(body.to_string())).unwrap();
        self.router.clone().oneshot(req).await.unwrap()
    }

    async fn post(&self, method: &str, body: &Json) -> Reply {
        let res = self.send(method, body).await;
        let get = |name| {
            let value = res.headers().get(name);
            value.map_or("", |v| v.to_str().unwrap()).to_owned()
        };
        Reply {
            status: res.status().as_u16(),
            content_type: get(header::CONTENT_TYPE),
            disposition: get(header::CONTENT_DISPOSITION),
            body: to_bytes(res.into_body(), 16 << 20).await.unwrap(),
        }
    }

    async fn sql(&self, sql: &str) {
        let site = self.sites.get(SITE).await.unwrap();
        let mut tx = karat_core::Tx::new(site.pool.clone());
        karat_db::execute(&mut tx, sql, &[]).await.unwrap();
        tx.commit_and_chain().await.unwrap();
    }

    /// Run the `sql` of one case; cached defaults are read again afterwards.
    async fn change(&self, sql: &Json) {
        if let Some(sql) = sql.as_str() {
            self.sql(sql).await;
            let site = self.sites.get(SITE).await.unwrap();
            let keys = ["defaults::__default", "defaults::Administrator"];
            site.cache.delete(&keys).await.unwrap();
        }
    }

    async fn clean(&self, golden: &Json) {
        assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
        for sql in texts(&golden["setup"]["cleanup"]) {
            self.sql(sql).await;
        }
    }
}

fn golden() -> Json {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/xlsx_export.oracle.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn texts(list: &Json) -> impl Iterator<Item = &str> {
    list.as_array().unwrap().iter().map(|s| s.as_str().unwrap())
}

/// Archive content except the theme and the creation time.
fn parts(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        if !name.contains("theme") && !name.contains("core.xml") {
            let mut text = String::new();
            file.read_to_string(&mut text).unwrap();
            out.insert(name, text);
        }
    }
    out
}

/// One element per line, so that the difference is readable.
fn lines(xml: &str) -> Vec<String> {
    xml.replace("><", ">\n<")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn file_content_matches_oracle() {
    let _serial = SERIAL.lock().await;
    let Some(app) = App::start().await else {
        return;
    };
    let golden = golden();
    app.clean(&golden).await;
    for sql in texts(&golden["setup"]["sql"]) {
        app.sql(sql).await;
    }
    for doc in golden["setup"]["docs"].as_array().unwrap() {
        let res = app
            .post("frappe.client.insert", &json!({ "doc": doc }))
            .await;
        assert_eq!(res.status, 200, "{:?}", res.body);
    }
    let mut wrong = Vec::new();
    for case in golden["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        app.change(&case["sql"]).await;
        let mut form = case["form"].clone();
        form["file_format_type"] = json!("Excel");
        let res = app.post(case["method"].as_str().unwrap(), &form).await;
        app.change(&case["undo"]).await;
        assert_eq!(res.status, 200, "{name}: {:?}", res.body);
        assert_eq!(res.content_type, "application/octet-stream", "{name}");
        wrong.extend(differences(name, case, &res));
    }
    app.clean(&golden).await;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn differences(name: &str, case: &Json, res: &Reply) -> Vec<String> {
    let mut out = Vec::new();
    let filename = case["filename"].as_str().unwrap();
    let encoded = filename.replace(' ', "%20").replace(':', "%3A");
    if !res.disposition.contains(filename) && !res.disposition.contains(&encoded) {
        out.push(format!("{name}: {} is not {filename}", res.disposition));
    }
    let got = parts(&res.body);
    let want = case["parts"].as_object().unwrap();
    if got.len() != want.len() {
        out.push(format!("{name}: part {:?}", got.keys()));
    }
    for (part, xml) in want {
        let got = got.get(part).map(|x| lines(x)).unwrap_or_default();
        let want = lines(xml.as_str().unwrap());
        for i in 0..got.len().max(want.len()) {
            if got.get(i) != want.get(i) {
                out.push(format!(
                    "{name}, {part} line {i}:\n  oracle {:?}\n  Karat  {:?}",
                    want.get(i),
                    got.get(i)
                ));
            }
        }
    }
    out
}
