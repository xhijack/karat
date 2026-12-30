//! `karat-difftest smoke-site` (acceptance 1 M6, docs/m6/plan.md 2.1 item 1): one round of use of a site made by
//! `karat new-site` whose setup is not complete, over HTTP only and without a comparison. Used in the probe image
//! without Python, Node, and network (`scripts/probe/run.sh`); parity with upstream is tested by the `site: fresh`
//! scenarios and `e2e/tests/desk-newsite.spec.ts`.
//!
//! Every step prints `ok <step>`; the first step that fails prints `FAILED <step>` and ends the run.

use anyhow::{Context, bail, ensure};
use clap::Args;
use karat_difftest::encode::form_body;
use karat_difftest::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use karat_difftest::normalize::desk_boot;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

/// The first user that the wizard creates.
const OWNER: &str = "owner@example.com";
const OWNER_PASSWORD: &str = "Karat#Owner1";
const WIZARD: &str = "/api/method/frappe.desk.page.setup_wizard.setup_wizard.setup_complete";
const SETTINGS: &str = "/api/resource/System%20Settings/System%20Settings";
/// System Settings after the wizard for Indonesia (`geo/country_info.json`). All of them differ from a new site
/// (`number_format` `#,###.##`, the others empty), so a skipped stage is visible.
const REGION: [(&str, &str); 5] = [
    ("country", "Indonesia"),
    ("currency", "IDR"),
    ("time_zone", "Asia/Jakarta"),
    ("language", "en"),
    ("number_format", "#.###,##"),
];
const DESK_BUNDLE: &str = "/assets/frappe/dist/js/desk.bundle.";

#[derive(Args, Debug)]
pub struct SmokeSiteArgs {
    /// Server address, e.g. `http://127.0.0.1:8000`.
    #[arg(long, value_name = "URL")]
    url: String,
    /// Site name (`Host` header).
    #[arg(long, value_name = "SITE")]
    host: String,
    /// Administrator password.
    #[arg(long, env = "SMOKE_ADMIN_PASSWORD", hide_env_values = true)]
    admin_password: String,
    /// Timeout per request (seconds).
    #[arg(long, default_value_t = 120)]
    timeout: u64,
}

pub fn run(args: &SmokeSiteArgs) -> anyhow::Result<bool> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut client = Client {
        target: Target::new("site", &args.url, &args.host)?,
        jar: CookieJar::default(),
        csrf: None,
        timeout: Duration::from_secs(args.timeout),
        step: "start",
    };
    match rt.block_on(smoke(&mut client, &args.admin_password)) {
        Ok(()) => {
            println!("smoke-site: passed");
            Ok(true)
        }
        Err(e) => {
            println!("FAILED {}: {e:#}", client.step);
            Ok(false)
        }
    }
}

async fn smoke(c: &mut Client, admin_password: &str) -> anyhow::Result<()> {
    c.start("login Administrator");
    c.login("Administrator", admin_password).await?;

    c.start("Desk before setup");
    let (boot, page) = c.desk().await?;
    ensure!(
        boot["setup_complete"] == json!(false),
        "boot.setup_complete = {}, expected false",
        boot["setup_complete"]
    );

    c.start("Desk page assets");
    let assets = page_assets(&page)?;
    ensure!(
        assets
            .iter()
            .any(|a| a.starts_with(DESK_BUNDLE) && a.ends_with(".js")),
        "page does not reference {DESK_BUNDLE}*.js"
    );
    for path in &assets {
        let res = c.call("GET", path, None, 200).await?;
        ensure!(!res.body.is_empty(), "GET {path}: empty body");
    }

    c.start("setup wizard");
    let args = json!({
        "language": "English", "country": "Indonesia", "timezone": "Asia/Jakarta", "currency": "IDR",
        "full_name": "Site Owner", "email": OWNER, "password": OWNER_PASSWORD, "enable_telemetry": 0,
    });
    let mut form = Map::new();
    form.insert("args".to_owned(), args);
    let body = c.api("POST", WIZARD, Some(Body::Form(form)), 200).await?;
    ensure!(
        body["message"] == json!({"status": "ok"}),
        "message = {}",
        body["message"]
    );

    c.start("session moves to the first user");
    let body = c
        .api("GET", "/api/method/frappe.auth.get_logged_user", None, 200)
        .await?;
    ensure!(body["message"] == json!(OWNER), "user {}", body["message"]);
    let (boot, _) = c.desk().await?;
    ensure!(
        boot["setup_complete"] == json!(true) && boot["user"]["name"] == json!(OWNER),
        "boot.setup_complete = {}, boot.user.name = {}",
        boot["setup_complete"],
        boot["user"]["name"]
    );

    c.start("System Settings from the wizard");
    let settings = c.api("GET", SETTINGS, None, 200).await?;
    for (field, want) in REGION {
        let got = &settings["data"][field];
        ensure!(got == want, "{field} = {got}, expected \"{want}\"");
    }

    c.start("ToDo: create, read, update, list, delete");
    let new = Some(Body::Json(json!({"description": "Probe"})));
    let body = c.api("POST", "/api/resource/ToDo", new, 200).await?;
    let name = body["data"]["name"]
        .as_str()
        .context("ToDo without data.name")?
        .to_owned();
    let doc = format!("/api/resource/ToDo/{name}");
    let body = c.api("GET", &doc, None, 200).await?;
    ensure!(
        body["data"]["description"] == json!("Probe") && body["data"]["owner"] == json!(OWNER),
        "ToDo contents: {}",
        body["data"]
    );
    let change = Some(Body::Json(json!({"status": "Closed"})));
    let body = c.api("PUT", &doc, change, 200).await?;
    ensure!(
        body["data"]["status"] == json!("Closed"),
        "status after PUT: {}",
        body["data"]["status"]
    );
    let body = c.api("GET", "/api/resource/ToDo", None, 200).await?;
    ensure!(
        body["data"] == json!([{"name": name}]),
        "ToDo list: {}",
        body["data"]
    );
    c.api("DELETE", &doc, None, 202).await?;
    c.api("GET", &doc, None, 404).await?;

    c.start("login as the first user");
    c.jar = CookieJar::default();
    c.csrf = None;
    c.login(OWNER, OWNER_PASSWORD).await?;
    println!("ok {}", c.step);
    Ok(())
}

enum Body {
    Form(Map<String, Value>),
    Json(Value),
}

struct Client {
    target: Target,
    jar: CookieJar,
    csrf: Option<String>,
    timeout: Duration,
    step: &'static str,
}

impl Client {
    /// The previous step is done, start `step`.
    fn start(&mut self, step: &'static str) {
        if self.step != "start" {
            println!("ok {}", self.step);
        }
        self.step = step;
    }

    async fn login(&mut self, usr: &str, pwd: &str) -> anyhow::Result<()> {
        let mut form = Map::new();
        form.insert("usr".to_owned(), json!(usr));
        form.insert("pwd".to_owned(), json!(pwd));
        let form = Some(Body::Form(form));
        let body = self.api("POST", "/api/method/login", form, 200).await?;
        ensure!(
            body["message"] == json!("Logged In"),
            "message = {}",
            body["message"]
        );
        Ok(())
    }

    /// `GET /desk`: the boot data and its HTML; later requests use the CSRF token of that page.
    async fn desk(&mut self) -> anyhow::Result<(Value, String)> {
        let res = self.call("GET", "/desk", None, 200).await?;
        let html = String::from_utf8(res.body).context("/desk is not UTF-8")?;
        self.csrf = Some(csrf_token(&html)?);
        desk_boot(&html).context("/desk is not the Desk page")
    }

    async fn api(
        &mut self,
        method: &str,
        path: &str,
        body: Option<Body>,
        status: u16,
    ) -> anyhow::Result<Value> {
        let res = self.call(method, path, body, status).await?;
        serde_json::from_slice(&res.body).with_context(|| format!("{method} {path}: not JSON"))
    }

    async fn call(
        &mut self,
        method: &str,
        path: &str,
        body: Option<Body>,
        status: u16,
    ) -> anyhow::Result<HttpResponse> {
        let mut headers = Vec::new();
        let mut add = |k: &str, v: &str| headers.push((k.to_owned(), v.to_owned()));
        if path.starts_with("/api/") {
            add("Accept", "application/json");
            add("X-Requested-With", "XMLHttpRequest");
        }
        if let Some(cookie) = self.jar.header() {
            add("Cookie", &cookie);
        }
        if let Some(token) = self.csrf.as_deref().filter(|_| method != "GET") {
            add("X-Frappe-CSRF-Token", token);
        }
        let body = match body {
            Some(Body::Form(form)) => {
                add("Content-Type", "application/x-www-form-urlencoded");
                form_body(&form).into_bytes()
            }
            Some(Body::Json(v)) => {
                add("Content-Type", "application/json");
                serde_json::to_vec(&v)?
            }
            None => Vec::new(),
        };
        let req = HttpRequest {
            method: method.to_owned(),
            target: path.to_owned(),
            headers,
            body,
        };
        let res = send(&self.target, &req, self.timeout)
            .await
            .with_context(|| format!("{method} {path}"))?;
        for (k, v) in &res.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                self.jar.apply(v);
            }
        }
        if res.status != status {
            let text = String::from_utf8_lossy(&res.body);
            let text: String = text.chars().take(600).collect();
            bail!(
                "{method} {path}: status {}, expected {status}: {text}",
                res.status
            );
        }
        Ok(res)
    }
}

/// Token `frappe.csrf_token = "…"` (`www/desk.html`).
fn csrf_token(html: &str) -> anyhow::Result<String> {
    let re = Regex::new(r#"frappe\.csrf_token = "([0-9a-f]{56})""#)?;
    let found = re.captures(html).context("page without csrf_token")?;
    Ok(found[1].to_owned())
}

/// `/assets/` paths referenced by `src`/`href` in the page, without query, without duplicates.
fn page_assets(html: &str) -> anyhow::Result<BTreeSet<String>> {
    let re = Regex::new(r#"(?:src|href)="(/assets/[^"?#]+)"#)?;
    Ok(re.captures_iter(html).map(|c| c[1].to_owned()).collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn assets_and_token_from_desk_page() {
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef01234567";
        let html = format!(
            "<link rel=\"icon\"\n\t\t\thref=\"/assets/frappe/images/frappe-favicon.svg\" type=\"image/x-icon\">\
             <link href=\"/assets/frappe/dist/css/desk.bundle.AAAA.css?v=1\">\
             <script src=\"https://cdn.example.com/assets/x.js\"></script>\
             <script type=\"text/javascript\" src=\"/assets/frappe/dist/js/desk.bundle.BBBB.js\"></script>\
             <script type=\"text/javascript\" src=\"/assets/frappe/dist/js/desk.bundle.BBBB.js\"></script>\
             <script>frappe.csrf_token = \"{token}\";</script>"
        );
        assert_eq!(csrf_token(&html).unwrap(), token);
        assert_eq!(
            page_assets(&html).unwrap().into_iter().collect::<Vec<_>>(),
            [
                "/assets/frappe/dist/css/desk.bundle.AAAA.css",
                "/assets/frappe/dist/js/desk.bundle.BBBB.js",
                "/assets/frappe/images/frappe-favicon.svg",
            ]
        );
        assert!(csrf_token("<script>frappe.csrf_token = \"None\";</script>").is_err());
    }
}
