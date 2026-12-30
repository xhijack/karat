//! Query Report over HTTP (FR-DESK-12): D-4 features are rejected before the report SQL runs, the time limit
//! (DEV-67), and the row filtering of `get_filtered_data` per guard. Needs `KARAT_TEST_SITES` (see `pool_db.rs`);
//! skipped without it.
//!
//! The reports made here are named `m6s13-*`; they and their traces are deleted after every test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::{AppFiles, Ctx, ExcType, RequestHead, SystemClock};
use karat_desk::boot::query::default_order;
use karat_desk::misc::desk_page;
use karat_desk::nav::workspaces::{CustomRoleField, custom_allowed_roles};
use karat_http::{AppConfig, AppState, Registry, ServerPaths};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const RUN: &str = "/api/method/frappe.desk.query_report.run";
const SCRIPT: &str = "/api/method/frappe.desk.query_report.get_script";
const EXPORT: &str = "/api/method/frappe.desk.query_report.export_query";
const LIMITED: &str = "token ktlimitedkey001:ktlimitedsec001";
const PERM: &str = "token ktpermkey000001:ktpermsec000001";
const SYSMGR: &str = "token ktsysmgrkey0001:ktsysmgrsec0001";

/// Certain to fail with 1054 when it runs, so any other answer means that the SQL never ran.
const BROKEN: &str = "select kolom_tidak_ada from `tabUser`";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct App {
    router: axum::Router,
    sites: karat_db::Sites,
    cookie: String,
}

impl App {
    async fn start(sites: &Path) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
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
            router: karat_http::app(state, vec![karat_desk::routes()]),
            sites: karat_db::Sites::new(sites),
            cookie: String::new(),
        };
        app.clean().await;
        let login = json!({ "usr": "Administrator", "pwd": "admin" });
        let res = app
            .router
            .clone()
            .oneshot(request("/api/method/login", "", &login))
            .await
            .unwrap();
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

    /// Empty `auth`: an Administrator session.
    async fn post(&self, path: &str, auth: &str, body: &Json) -> (u16, Json) {
        let auth = if auth.is_empty() { &self.cookie } else { auth };
        let res = self
            .router
            .clone()
            .oneshot(request(path, auth, body))
            .await
            .unwrap();
        let status = res.status().as_u16();
        let body = to_bytes(res.into_body(), 16 << 20).await.unwrap();
        let text = String::from_utf8_lossy(&body).into_owned();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Json::String(text)),
        )
    }

    async fn report(&self, name: &str, doctype: &str, query: &str, extra: Json) {
        let mut doc = json!({
            "report_name": name, "ref_doctype": doctype, "report_type": "Query Report", "is_standard": "No",
            "query": query, "roles": [{ "role": "KT User" }],
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (status, body) = self.post("/api/resource/Report", "", &doc).await;
        assert_eq!(status, 200, "{body}");
    }

    /// The value of the first column of every result row.
    async fn names(&self, name: &str, auth: &str) -> Vec<String> {
        let (status, body) = self.post(RUN, auth, &json!({ "report_name": name })).await;
        assert_eq!(status, 200, "{body}");
        let first = body["message"]["columns"][0]["fieldname"]
            .as_str()
            .unwrap()
            .to_owned();
        let rows = body["message"]["result"].as_array().unwrap();
        rows.iter()
            .map(|r| r[&first].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    async fn sql(&self, sql: &str) -> i64 {
        let site = self.sites.get(SITE).await.unwrap();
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

    async fn errors(&self) -> i64 {
        self.sql("select count(*) as n from `tabError Log` where `method` like '%m6s13-%'")
            .await
    }

    /// Waits first for the `Session.update` after the response, so that its write does not collide with the `DELETE`
    /// here or in the next test (K-M6-52). All rows made by this file are deleted here, also leftovers of a run that
    /// panicked midway.
    async fn clean(&self) {
        assert!(karat_http::tasks::drain(karat_http::tasks::DRAIN_TIMEOUT).await);
        for sql in [
            "delete from `tabReport` where `name` like 'm6s13-%'",
            "delete from `tabHas Role` where `parent` like 'm6s13-%'",
            "delete from `tabCustom Role` where `name` like 'm6s13-%'",
            "delete from `tabReport Column` where `parent` like 'm6s13-%'",
            "delete from `tabPermission Log` where `for_document` like 'm6s13-%'",
            "delete from `tabVersion` where `docname` like 'm6s13-%'",
            "delete from `tabError Log` where `method` like '%m6s13-%'",
            "delete from `tabDocShare` where `share_name` = 'kt-simple-seed-2' and `user` = 'user_perm@example.com'",
        ] {
            self.sql(sql).await;
        }
    }
}

fn request(path: &str, auth: &str, body: &Json) -> Request<Body> {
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

fn exception(body: &Json) -> String {
    let get = |k: &str| body[k].as_str().unwrap_or_default().to_owned();
    format!("{} {}", get("exc_type"), get("exception"))
}

#[tokio::test]
async fn d4_features_rejected_before_sql() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    app.report("m6s13-a", "KT Simple", BROKEN, json!({})).await;

    let column = json!([{ "fieldname": "x", "doctype": "User", "link_field": "name" }]);
    let refused = [
        json!({ "custom_columns": column }),
        json!({ "custom_columns": column.to_string() }),
    ];
    for path in [RUN, EXPORT] {
        for extra in &refused {
            let mut body = json!({ "report_name": "m6s13-a", "file_format_type": "CSV" });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let (status, res) = app.post(path, "", &body).await;
            assert_eq!(status, 501, "{path} {body}: {res}");
            assert!(exception(&res).contains("custom_columns"), "{res}");
        }
    }
    for format in ["CSV", "Excel"] {
        let body = json!({ "report_name": "m6s13-a", "file_format_type": format, "export_in_background": 1 });
        let (status, res) = app.post(EXPORT, "", &body).await;
        assert_eq!(status, 501, "{body}: {res}");
    }
    app.report(
        "m6s13-b",
        "KT Simple",
        BROKEN,
        json!({ "prepared_report": 1 }),
    )
    .await;
    let (status, res) = app
        .post(RUN, "", &json!({ "report_name": "m6s13-b" }))
        .await;
    assert_eq!(status, 501, "{res}");
    assert_eq!(app.errors().await, 0);

    // Empty `custom_columns`, the Excel format, and `ignore_prepared_report` still run the SQL.
    for extra in [
        json!({ "custom_columns": [] }),
        json!({ "custom_columns": "[]" }),
        json!({ "custom_columns": "" }),
        json!({ "custom_columns": null }),
        json!({ "file_format_type": "Excel" }),
    ] {
        for path in [RUN, EXPORT] {
            let mut body = json!({ "report_name": "m6s13-a", "file_format_type": "CSV" });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let (_, res) = app.post(path, "", &body).await;
            assert!(exception(&res).contains("(1054, "), "{path} {body}: {res}");
        }
    }
    let body = json!({ "report_name": "m6s13-b", "ignore_prepared_report": true });
    let (_, res) = app.post(RUN, "", &body).await;
    assert!(exception(&res).contains("(1054, "), "{res}");
    app.clean().await;
}

/// Cell text of `sheet1.xml`, per row.
fn excel_rows(bytes: &[u8]) -> Vec<Vec<String>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    let mut sheet = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    std::io::Read::read_to_string(&mut sheet, &mut xml).unwrap();
    let cells = |row: &str| {
        let texts = row.split("<t>").skip(1);
        texts
            .map(|t| t.split("</t>").next().unwrap().to_owned())
            .collect()
    };
    xml.split("<row ").skip(1).map(cells).collect()
}

#[tokio::test]
async fn excel_contains_readable_rows() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    let query = "select name from `tabKT Simple` where name like 'kt-simple-seed-%%' order by name";
    app.report("m6s13-x", "KT Simple", query, json!({})).await;
    for auth in ["", PERM, LIMITED] {
        let visible = app.names("m6s13-x", auth).await;
        assert!(!visible.is_empty());
        let body = json!({ "report_name": "m6s13-x", "file_format_type": "Excel" });
        let cred = if auth.is_empty() { &app.cookie } else { auth };
        let req = request(EXPORT, cred, &body);
        let res = app.router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 200);
        let bytes = to_bytes(res.into_body(), 16 << 20).await.unwrap();
        let rows = excel_rows(&bytes);
        assert_eq!(rows[0].len(), 1, "{rows:?}");
        let names: Vec<_> = rows[1..].iter().flatten().cloned().collect();
        assert_eq!(names, visible, "{auth}");
    }
    app.clean().await;
}

#[tokio::test]
async fn http_timeout_limits_sql_and_error_log_is_written() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let tmp = std::env::temp_dir().join(format!("karat-m6s13-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join(SITE)).unwrap();
    std::fs::copy(
        dir.join("common_site_config.json"),
        tmp.join("common_site_config.json"),
    )
    .unwrap();
    let conf = std::fs::read_to_string(dir.join(SITE).join("site_config.json")).unwrap();
    let mut conf: Json = serde_json::from_str(&conf).unwrap();
    conf["http_timeout"] = json!(1);
    std::fs::write(tmp.join(SITE).join("site_config.json"), conf.to_string()).unwrap();

    let app = App::start(&tmp).await;
    app.report("m6s13-lama", "KT Simple", "select sleep(20)", json!({}))
        .await;
    let started = std::time::Instant::now();
    let (status, res) = app
        .post(RUN, "", &json!({ "report_name": "m6s13-lama" }))
        .await;
    assert!(started.elapsed().as_secs() < 10);
    assert!(status >= 500, "{status} {res}");
    assert!(exception(&res).contains("(1969, "), "{res}");
    // Written on the same connection after its limit is restored.
    assert_eq!(app.errors().await, 1);
    app.clean().await;
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[tokio::test]
async fn viewable_rows_and_columns() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    let link = |fieldname: &str, options: &str| json!({ "fieldname": fieldname, "label": fieldname, "fieldtype": "Link", "options": options });

    // User Permission of user_perm on KT Simple: only kt-simple-seed-1 (and kt-m2-002).
    app.report(
        "m6s13-simple",
        "KT Simple",
        "select name, title from `tabKT Simple` where name like 'kt-simple-seed-_' order by name",
        json!({ "columns": [link("name", "KT Simple")] }),
    )
    .await;
    let all = app.names("m6s13-simple", "").await;
    assert!(all.len() > 1, "{all:?}");
    assert_eq!(app.names("m6s13-simple", LIMITED).await, all);
    assert_eq!(app.names("m6s13-simple", PERM).await, ["kt-simple-seed-1"]);

    // A shared row passes even though it is outside the User Permission.
    let share = json!({ "doctype": "KT Simple", "name": "kt-simple-seed-2", "user": "user_perm@example.com", "read": 1 });
    assert_eq!(
        app.post("/api/method/frappe.share.add", "", &share).await.0,
        200
    );
    assert_eq!(
        app.names("m6s13-simple", PERM).await,
        ["kt-simple-seed-1", "kt-simple-seed-2"]
    );

    // Columns with `mask` in the reference DocType are rewritten for a user without the `mask` right.
    app.report(
        "m6s13-types",
        "KT Types",
        "select name, masked_note from `tabKT Types` where ifnull(masked_note, '') <> '' order by name",
        json!({ "columns": [link("name", "KT Types"), { "fieldname": "masked_note", "label": "Note", "fieldtype": "Data" }] }),
    )
    .await;
    let notes = |body: &Json| -> Vec<String> {
        let rows = body["message"]["result"].as_array().unwrap();
        rows.iter()
            .map(|r| r["masked_note"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let body = json!({ "report_name": "m6s13-types" });
    let (_, full) = app.post(RUN, "", &body).await;
    let (_, masked) = app.post(RUN, LIMITED, &body).await;
    let (full, masked) = (notes(&full), notes(&masked));
    assert!(!masked.is_empty() && full.len() >= masked.len());
    for note in &masked {
        assert!(
            note.contains("XX") && !full.contains(note),
            "{note:?} {full:?}"
        );
    }
    app.clean().await;
}

/// `Report.is_permitted`: the roles of a Custom Role replace the report's Has Role. The rows are written directly
/// because saving a Custom Role is still D-4 (S-DOC-12).
#[tokio::test]
async fn custom_role_replaces_report_roles() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    app.report("m6s13-role", "KT Simple", "select 1 as a", json!({}))
        .await;
    let body = json!({ "report_name": "m6s13-role" });
    for auth in ["", LIMITED, SYSMGR] {
        let (status, res) = app.post(RUN, auth, &body).await;
        assert_eq!(status, 200, "{auth}: {res}");
    }
    app.sql(
        "insert into `tabCustom Role` (`name`, `creation`, `modified`, `owner`, `modified_by`, `report`) \
         values ('m6s13-cr', now(), now(), 'Administrator', 'Administrator', 'm6s13-role')",
    )
    .await;
    app.sql(
        "insert into `tabHas Role` (`name`, `creation`, `modified`, `owner`, `modified_by`, `parent`, `parenttype`, \
         `parentfield`, `idx`, `role`) values ('m6s13-hr', now(), now(), 'Administrator', 'Administrator', 'm6s13-cr', \
         'Custom Role', 'roles', 1, 'System Manager')",
    )
    .await;
    for path in [RUN, SCRIPT] {
        let (status, res) = app.post(path, LIMITED, &body).await;
        assert_eq!(status, 403, "{path}: {res}");
        assert!(res["message"].is_null(), "{res}");
        for auth in ["", SYSMGR] {
            let (status, res) = app.post(path, auth, &body).await;
            assert_eq!(status, 200, "{path} {auth}: {res}");
        }
    }
    app.clean().await;
}

/// Custom Role `m6s13-cr-<n>` with one role; a larger `n` means a larger `name`.
fn custom_role_rows(n: u8, field: &str, target: &str, role: &str, creation: &str) -> [String; 2] {
    let common = format!("'{creation}', '{creation}', 'Administrator', 'Administrator'");
    [
        format!(
            "insert into `tabCustom Role` (`name`, `creation`, `modified`, `owner`, `modified_by`, `{field}`) \
             values ('m6s13-cr-{n}', {common}, '{target}')"
        ),
        format!(
            "insert into `tabHas Role` (`name`, `creation`, `modified`, `owner`, `modified_by`, `parent`, `parenttype`, \
             `parentfield`, `idx`, `role`) values ('m6s13-hr-{n}', {common}, 'm6s13-cr-{n}', 'Custom Role', 'roles', 1, \
             '{role}')"
        ),
    ]
}

/// (role of `m6s13-cr-1`, role of `m6s13-cr-2`, number of the newer one): `name` does not decide which row is used.
/// The two roles always differ, so the reverse direction (`creation` ASC) fails in every case.
const TWO_CUSTOM_ROLES: [(&str, &str, u8); 3] = [
    ("KT User", "System Manager", 2),
    ("System Manager", "KT User", 2),
    ("KT User", "System Manager", 1),
];

/// The only role of the newer Custom Role.
fn newest_role(case: (&'static str, &'static str, u8)) -> &'static str {
    let (first, second, newest) = case;
    [first, second][usize::from(newest - 1)]
}

fn two_custom_roles(case: (&str, &str, u8), field: &str, target: &str) -> Vec<String> {
    let (first, second, newest) = case;
    let creation = |n| {
        if n == newest {
            "2026-01-02 10:00:00"
        } else {
            "2026-01-01 10:00:00"
        }
    };
    let rows = |n, role| custom_role_rows(n, field, target, role, creation(n));
    [rows(1, first), rows(2, second)].concat()
}

/// `get_custom_allowed_roles`: `report` is not unique, and `frappe.db.get_value` takes the newest Custom Role.
#[tokio::test]
async fn latest_custom_role_is_used() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    for case in TWO_CUSTOM_ROLES {
        app.report("m6s13-dua", "KT Simple", "select 1 as a", json!({}))
            .await;
        for sql in two_custom_roles(case, "report", "m6s13-dua") {
            app.sql(&sql).await;
        }
        let limited = if newest_role(case) == "KT User" {
            200
        } else {
            403
        };
        for path in [RUN, SCRIPT] {
            for (auth, expected) in [(LIMITED, limited), (SYSMGR, 200), ("", 200)] {
                let body = json!({ "report_name": "m6s13-dua" });
                let (status, res) = app.post(path, auth, &body).await;
                assert_eq!(status, expected, "{case:?} {path} {auth}: {res}");
            }
        }
        app.clean().await;
    }
}

/// The sort order of the DocType Custom Role is reversed through a Property Setter.
const REVERSED_SORT_ORDER: &str = "insert into `tabProperty Setter` (`name`, `creation`, `modified`, `owner`, `modified_by`, \
     `doctype_or_field`, `doc_type`, `property`, `property_type`, `value`) values ('m6s13-ps', now(), now(), \
     'Administrator', 'Administrator', 'DocType', 'Custom Role', 'sort_order', 'Select', 'ASC')";

async fn page_ctx(dir: &Path, user: &str) -> Ctx {
    let site = karat_db::Sites::new(dir).get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        std::sync::Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some("System User".into()));
    let var = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(std::sync::Arc::new(ServerPaths {
        apps: AppFiles::new(var.join("apps")),
        assets: var.join("assets").into(),
        sites: PathBuf::new(),
    }));
    ctx
}

/// Reverses the sort order of the DocType Custom Role in the transaction of `ctx`, then makes sure that the
/// transaction sees it.
async fn reverse_sort_order(ctx: &mut Ctx) {
    karat_db::execute(&mut ctx.db, REVERSED_SORT_ORDER, &[])
        .await
        .unwrap();
    let order = default_order(ctx, "Custom Role").await.unwrap();
    assert_eq!(order, "`creation` ASC");
}

/// The `page` branch of the same function guards workspace pages (`Workspace.is_permitted`). Its order stays
/// `creation` DESC even when the DocType's `sort_order` is reversed: `database.py:get_values` does not read it for
/// dict filters.
#[tokio::test]
async fn latest_page_custom_role_is_used() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let mut ctx = page_ctx(&dir, "Administrator").await;
    for case in TWO_CUSTOM_ROLES {
        for sql in two_custom_roles(case, "page", "m6s13-halaman") {
            karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
        }
        for reversed in [false, true] {
            if reversed {
                reverse_sort_order(&mut ctx).await;
            }
            let roles =
                custom_allowed_roles(&mut ctx, CustomRoleField::Page, "m6s13-halaman").await;
            assert_eq!(roles.unwrap(), [newest_role(case)], "{case:?} {reversed}");
        }
        ctx.db.rollback_and_chain().await.unwrap();
    }
}

/// `getpage` as the session user: `true` when the page is given, `false` when `Page.is_permitted` rejects it.
async fn may_open(ctx: &mut Ctx, page: &str) -> bool {
    match desk_page::get(ctx, page).await {
        Ok(doc) => {
            assert_eq!(doc["name"], page);
            true
        }
        Err(e) => {
            assert_eq!(e.exc, ExcType::PermissionError, "{}", e.message);
            false
        }
    }
}

/// `getpage` reads the roles of the newest Custom Role of the page.
#[tokio::test]
async fn getpage_uses_latest_custom_role() {
    const PAGE: &str = "permission-manager";
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let mut ctx = page_ctx(&dir, "user_limited@example.com").await;
    assert!(!may_open(&mut ctx, PAGE).await);
    for case in TWO_CUSTOM_ROLES {
        for sql in two_custom_roles(case, "page", PAGE) {
            karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
        }
        let allowed = newest_role(case) == "KT User";
        for reversed in [false, true] {
            if reversed {
                reverse_sort_order(&mut ctx).await;
            }
            assert_eq!(
                may_open(&mut ctx, PAGE).await,
                allowed,
                "{case:?} {reversed}"
            );
        }
        ctx.db.rollback_and_chain().await.unwrap();
    }
}

/// `translate_report_data` and the label of the total row. A language other than `en` without Translation: the
/// original text (S-DESK-07).
#[tokio::test]
async fn report_content_translation() {
    let Some(dir) = sites_dir() else { return };
    let _serial = SERIAL.lock().await;
    let app = App::start(&dir).await;
    let query = "select 'Czech Republic' as teks, 'Korea, Republic of' as uang, 3 as jumlah";
    let text = json!({ "fieldname": "teks", "label": "Teks", "fieldtype": "Data" });
    let money =
        json!({ "fieldname": "uang", "label": "Uang", "fieldtype": "Link", "options": "Currency" });
    let total = json!({ "fieldname": "jumlah", "label": "Jumlah", "fieldtype": "Int" });
    for (name, query, extra) in [
        ("m6s13-tanpa-total", query, json!({})),
        (
            "m6s13-total-teks",
            query,
            json!({ "add_total_row": 1, "columns": [text, money, total] }),
        ),
        (
            "m6s13-total-angka",
            "select 3 as jumlah, 'Czech Republic' as teks",
            json!({ "add_total_row": 1, "columns": [total, text] }),
        ),
    ] {
        app.report(name, "KT Simple", query, extra).await;
    }
    let translate = json!({ "translate_data": 1 });
    for (name, filters, expected) in [
        ("m6s13-tanpa-total", json!({}), "Czech Republic"),
        ("m6s13-tanpa-total", translate.clone(), "Czech Republic"),
        ("m6s13-total-angka", json!({}), "Czech Republic"),
        ("m6s13-total-teks", translate.clone(), "Czech Republic"),
    ] {
        let body = json!({ "report_name": name, "filters": filters, "_lang": "id" });
        let (status, res) = app.post(RUN, "", &body).await;
        assert_eq!(status, 200, "{body}: {res}");
        assert_eq!(
            res["message"]["result"][0]["teks"], expected,
            "{body}: {res}"
        );
    }
    assert_eq!(app.errors().await, 0);

    // `en`: country names are translated in data rows; the total row is added first and stays as is.
    let body = json!({ "report_name": "m6s13-total-teks", "filters": translate });
    let (status, res) = app.post(RUN, "", &body).await;
    assert_eq!(status, 200, "{res}");
    assert_eq!(
        res["message"]["result"],
        json!([
            { "teks": "Czechia", "uang": "South Korea", "jumlah": 3 },
            ["Total", "Korea, Republic of", 3.0],
        ])
    );
    app.clean().await;
}
